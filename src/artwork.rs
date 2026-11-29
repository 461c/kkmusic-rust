use directories::ProjectDirs;
use eframe::egui::{
    self,
    load::{Bytes, BytesLoadResult, BytesLoader, BytesPoll, LoadError},
};
use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

type Cached = Option<Result<Arc<[u8]>, String>>;
#[derive(Default)]
struct State {
    entries: HashMap<String, Cached>,
    failed: HashMap<String, Instant>,
    generation: u64,
}
struct Job {
    key: String,
    url: String,
    scope: u64,
    online: bool,
    generation: u64,
    ctx: egui::Context,
}
pub struct Artwork {
    state: Arc<Mutex<State>>,
    sender: mpsc::Sender<Job>,
}
fn root() -> Option<PathBuf> {
    Some(
        ProjectDirs::from("org", "kkmusic", "kkmusic-rust")?
            .cache_dir()
            .join("covers"),
    )
}
fn path(scope: u64, url: &str) -> Option<PathBuf> {
    let mut h = DefaultHasher::new();
    let mut parsed = reqwest::Url::parse(url).ok()?;
    if let Some(host) = parsed.host_str() {
        if host.ends_with(".music.126.net") {
            parsed.set_host(Some("music.126.net")).ok()?;
        }
    }
    parsed.as_str().hash(&mut h);
    Some(root()?.join(format!("{scope:016x}-{:016x}", h.finish())))
}
fn download(http: &reqwest::blocking::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut candidates = vec![url.to_owned()];
    if let Ok(mut parsed) = reqwest::Url::parse(url) {
        if parsed.host_str().is_some_and(|h| h.ends_with(".music.126.net")) {
            let _ = parsed.set_host(Some("music.126.net"));
            candidates.push(parsed.to_string());
        }
        if parsed.query().is_some() {
            parsed.set_query(None);
            candidates.push(parsed.to_string());
        }
        if parsed.scheme() == "https" {
            let mut fallback = parsed.clone();
            if fallback.set_scheme("http").is_ok() {
                candidates.push(fallback.to_string());
            }
        }
    }
    candidates.dedup();
    const LIMIT: u64 = 16 * 1024 * 1024;
    for url in candidates {
        let response = http
            .get(url)
            .header("Referer", "https://music.163.com/")
            .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
            .send()
            .and_then(|r| r.error_for_status());
        let Ok(response) = response else { continue };
        let mut bytes = vec![];
        if response.take(LIMIT + 1).read_to_end(&mut bytes).is_ok()
            && bytes.len() as u64 <= LIMIT
            && image::guess_format(&bytes).is_ok()
        {
            return Ok(bytes);
        }
    }
    Err("无法读取封面，请检查网络连接".into())
}
impl Artwork {
    pub fn new() -> Arc<Self> {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..3 {
            let (rx, state) = (rx.clone(), state.clone());
            std::thread::spawn(move || {
                let http = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(20))
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0 Safari/537.36")
                    .build();
                loop {
                    let job = match rx.lock().unwrap().recv() {
                        Ok(job) => job,
                        Err(_) => break,
                    };
                    if state.lock().unwrap().generation != job.generation {
                        continue;
                    }
                    let file = path(job.scope, &job.url);
                    let cached = file.as_ref().and_then(|p| fs::read(p).ok());
                    let hit = cached.is_some();
                    let data = match cached {
                        Some(bytes) => Ok(bytes),
                        None if !job.online => Err("封面尚未缓存".into()),
                        None => http
                            .as_ref()
                            .map_err(|e| e.to_string())
                            .and_then(|c| download(c, &job.url)),
                    };
                    let mut state = state.lock().unwrap();
                    if state.generation != job.generation || !state.entries.contains_key(&job.key) {
                        continue;
                    }
                    if data.is_ok() {
                        state.failed.remove(&job.key);
                    } else {
                        state.failed.insert(job.key.clone(), Instant::now());
                    }
                    if !hit {
                        if let (Ok(bytes), Some(p)) = (&data, file) {
                            if let Some(dir) = p.parent() {
                                if fs::create_dir_all(dir).is_ok() {
                                    if let Ok(mut f) = tempfile::NamedTempFile::new_in(dir) {
                                        if f.write_all(bytes).is_ok() {
                                            let _ = f.persist(p);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    state.entries.insert(job.key, Some(data.map(Arc::from)));
                    drop(state);
                    job.ctx.request_repaint();
                }
            });
        }
        Arc::new(Self { state, sender: tx })
    }
    pub fn clear(&self) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        s.entries.clear();
        s.failed.clear();
        s.generation += 1;
        if let Some(p) = root() {
            if p.exists() {
                fs::remove_dir_all(p).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}
impl BytesLoader for Artwork {
    fn id(&self) -> &str {
        "kkmusic.artwork"
    }
    fn load(&self, ctx: &egui::Context, uri: &str) -> BytesLoadResult {
        let mut parts = uri
            .strip_prefix("kkart://")
            .ok_or(LoadError::NotSupported)?
            .splitn(3, '/');
        let scope = parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or(LoadError::NotSupported)?;
        let online = parts.next() == Some("online");
        let url = parts.next().ok_or(LoadError::NotSupported)?;
        let mut s = self.state.lock().unwrap();
        if s.failed
            .get(uri)
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(30))
        {
            s.failed.remove(uri);
            s.entries.remove(uri);
        }
        match s.entries.get(uri) {
            Some(Some(Ok(data))) => Ok(BytesPoll::Ready {
                size: None,
                mime: None,
                bytes: Bytes::Shared(data.clone()),
            }),
            Some(Some(Err(e))) => Err(LoadError::Loading(e.clone())),
            Some(None) => Ok(BytesPoll::Pending { size: None }),
            None => {
                self.sender
                    .send(Job {
                        key: uri.into(),
                        url: url.into(),
                        scope,
                        online,
                        generation: s.generation,
                        ctx: ctx.clone(),
                    })
                    .map_err(|_| LoadError::Loading("封面加载已停止".into()))?;
                s.entries.insert(uri.into(), None);
                Ok(BytesPoll::Pending { size: None })
            }
        }
    }
    fn forget(&self, uri: &str) {
        let mut state = self.state.lock().unwrap();
        state.entries.remove(uri);
        state.failed.remove(uri);
    }
    fn forget_all(&self) {
        let mut s = self.state.lock().unwrap();
        s.generation += 1;
        s.entries.clear();
        s.failed.clear();
    }
    fn byte_size(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .entries
            .values()
            .filter_map(|e| e.as_ref()?.as_ref().ok())
            .map(|b| b.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};

    #[test]
    fn cover_download_retries_without_image_parameters() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let image = include_bytes!("../assets/icon.png").to_vec();
        let expected = image.clone();
        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = socket.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.to_ascii_lowercase().contains("referer: https://music.163.com/"));
                if attempt == 0 {
                    assert!(request.starts_with("GET /cover?param=1 "));
                    socket.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    assert!(request.starts_with("GET /cover "));
                    write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", image.len()).unwrap();
                    socket.write_all(&image).unwrap();
                }
            }
        });
        let client = reqwest::blocking::Client::new();
        let downloaded = download(&client, &format!("http://{addr}/cover?param=1")).unwrap();
        assert_eq!(downloaded, expected);
        server.join().unwrap();
    }
}

pub fn save_manual(
    scope: u64,
    url: &str,
    http: &reqwest::blocking::Client,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if url.is_empty() {
        return Ok(());
    }
    let url = url.replacen("http://", "https://", 1);
    let file = path(scope, &url).ok_or("封面地址无效")?;
    if file.is_file() {
        return Ok(());
    }
    let bytes = download(http, &url)?;
    if stop.load(Ordering::Acquire) {
        return Err("任务已取消".into());
    }
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    tmp.write_all(&bytes).map_err(|e| e.to_string())?;
    tmp.persist(file).map_err(|e| e.to_string())?;
    Ok(())
}
