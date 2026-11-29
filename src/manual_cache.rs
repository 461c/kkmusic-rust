use crate::{
    api::Api,
    artwork,
    model::{Collection, Song},
    player,
};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Mark {
    pub art: bool,
    pub audio: bool,
}
#[derive(Clone)]
pub struct Target {
    pub album: bool,
    pub item: Collection,
    pub mark: Mark,
}
impl Target {
    pub fn key(album: bool, id: u64) -> String {
        format!("{}-{id}", if album { "album" } else { "playlist" })
    }
}
pub enum Progress {
    Status(String),
    Collection(Target, Vec<Song>, Vec<u64>),
    Done(Result<(), String>),
}
pub struct Job {
    pub rx: Receiver<Progress>,
    stop: Arc<AtomicBool>,
}
impl Job {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn start(api: Api, scope: u64, quality: String, targets: Vec<Target>) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let epoch = player::epoch();
        std::thread::spawn(move || {
            let result = (|| {
                let mut budget = Governor::open(scope)?;
                let http = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(30))
                    .build()
                    .map_err(|e| e.to_string())?;
                for target in targets {
                    check(&cancel)?;
                    let _ = tx.send(Progress::Status(format!("读取 {}", target.item.title)));
                    let (mut tracks, ids) = if target.album {
                        (budget.call(&cancel, || api.album(target.item.id))?, vec![])
                    } else {
                        let (tracks, ids, _) =
                            budget.call(&cancel, || api.playlist(target.item.id))?;
                        (tracks, ids)
                    };
                    if !ids.is_empty() {
                        let mut map: HashMap<u64, Song> =
                            tracks.drain(..).map(|s| (s.id, s)).collect();
                        let missing: Vec<_> = ids
                            .iter()
                            .filter(|id| !map.contains_key(id))
                            .copied()
                            .collect();
                        for batch in missing.chunks(50) {
                            for s in budget.call(&cancel, || api.details(batch))? {
                                map.insert(s.id, s);
                            }
                        }
                        for id in &ids {
                            if !map.contains_key(id) {
                                player::pin(scope, *id);
                            }
                        }
                        tracks = ids.iter().filter_map(|id| map.remove(id)).collect();
                    }
                    check(&cancel)?;
                    let _ = tx.send(Progress::Collection(
                        target.clone(),
                        tracks.clone(),
                        ids.clone(),
                    ));
                    if target.mark.art {
                        artwork::save_manual(scope, &target.item.cover, &http, &cancel)?;
                    }
                    for (i, song) in tracks.iter().enumerate() {
                        check(&cancel)?;
                        let _ = tx.send(Progress::Status(format!(
                            "{} · {}/{} · {}",
                            target.item.title,
                            i + 1,
                            tracks.len(),
                            song.title
                        )));
                        if target.mark.art {
                            artwork::save_manual(scope, &song.cover, &http, &cancel)?;
                        }
                        if target.mark.audio && !player::has_file(scope, song.id, &quality) {
                            let audio = budget.call(&cancel, || {
                                player::load(&api, scope, song.id, &quality, true, false, epoch, 0)
                                    .map(|_| ())
                            });
                            if let Err(e) = audio {
                                if e.contains("没有可用音源") {
                                    player::pin(scope, song.id);
                                    continue;
                                }
                                return Err(e);
                            }
                            check(&cancel)?;
                            if !player::has_file(scope, song.id, &quality) {
                                return Err("音频未写入磁盘，更新已停止".into());
                            }
                        }
                    }
                }
                Ok(())
            })();
            let _ = tx.send(Progress::Done(result));
        });
        Self { rx, stop }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}
fn check(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("已取消更新".into())
    } else {
        Ok(())
    }
}
#[derive(Default, Deserialize, Serialize)]
struct Budget {
    since: u64,
    count: u32,
    last: u64,
    cooldown: u64,
}
impl Budget {
    fn wait(&mut self, now: u64) -> Result<u64, String> {
        if now < self.cooldown {
            return Err("服务要求冷却，请稍后手动继续".into());
        }
        if now.saturating_sub(self.since) >= 60000 {
            self.since = now;
            self.count = 0;
        }
        Ok((self.last.saturating_add(500))
            .max(if self.count >= 100 {
                self.since.saturating_add(60000)
            } else {
                0
            })
            .saturating_sub(now))
    }
}
struct Governor {
    path: PathBuf,
    data: Budget,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl Governor {
    fn open(scope: u64) -> Result<Self, String> {
        let root = ProjectDirs::from("org", "kkmusic", "kkmusic-rust")
            .ok_or("无法定位配置目录")?
            .data_local_dir()
            .join("manual-cache");
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let path = root.join(format!("{scope:016x}.json"));
        let data = match fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Budget::default(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(Self { path, data })
    }
    fn save(&self) -> Result<(), String> {
        let mut f = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut f, &self.data).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        f.persist(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }
    fn call<T>(
        &mut self,
        stop: &AtomicBool,
        request: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        loop {
            check(stop)?;
            let delay = self.data.wait(now())?;
            if delay == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(delay.min(200)));
        }
        self.data.count += 1;
        self.data.last = now();
        self.save()?;
        let r = request();
        if let Err(e) = &r {
            if ["401", "403", "429", "-460", "验证", "登录", "频繁", "限制"]
                .iter()
                .any(|needle| e.contains(needle))
            {
                self.data.cooldown = now() + 20 * 60000;
                self.save()?;
            }
        }
        r
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn budget_survives_restart() {
        let b = Budget {
            since: 10000,
            count: 100,
            last: 20000,
            cooldown: 0,
        };
        let mut b: Budget = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(b.wait(30000), Ok(40000));
        assert_eq!(b.wait(70000), Ok(0));
        assert_eq!(b.count, 0);
        b.cooldown = 90000;
        assert!(b.wait(75000).is_err());
    }
}
