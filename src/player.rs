use crate::api::Api;
use directories::ProjectDirs;
use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
    Decoder, OutputStream, OutputStreamHandle, Sink, Source,
};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Cursor, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

pub struct Output {
    _device: OutputStream,
    handle: OutputStreamHandle,
    pub sink: Option<Sink>,
    bytes: Option<Arc<[u8]>>,
}
impl Output {
    pub fn devices() -> Vec<String> {
        cpal::default_host()
            .output_devices()
            .into_iter()
            .flatten()
            .filter_map(|d| d.name().ok())
            .collect()
    }
    pub fn new(name: &str) -> Result<Self, String> {
        let selected = cpal::default_host()
            .output_devices()
            .ok()
            .and_then(|mut it| {
                it.find(|d| !name.is_empty() && d.name().ok().as_deref() == Some(name))
            });
        let (device, handle) = match selected {
            Some(d) => OutputStream::try_from_device(&d),
            None => OutputStream::try_default(),
        }
        .map_err(|e| e.to_string())?;
        Ok(Self {
            _device: device,
            handle,
            sink: None,
            bytes: None,
        })
    }
    pub fn start(&mut self, bytes: Arc<[u8]>, volume: f32) -> Result<f32, String> {
        let stream = Decoder::new(Cursor::new(bytes.clone())).map_err(|e| e.to_string())?;
        let duration = stream.total_duration().map_or(0., |d| d.as_secs_f32());
        let sink = Sink::try_new(&self.handle).map_err(|e| e.to_string())?;
        sink.set_volume(volume);
        sink.append(stream);
        self.sink = Some(sink);
        self.bytes = Some(bytes);
        Ok(duration)
    }
    pub fn switch_device(&mut self, name: &str, volume: f32) -> Result<(), String> {
        let mut next = Self::new(name)?;
        if let (Some(sink), Some(bytes)) = (&self.sink, &self.bytes) {
            let paused = sink.is_paused();
            let time = sink.get_pos();
            next.start(bytes.clone(), 0.)?;
            if paused {
                next.sink.as_ref().unwrap().pause();
            }
            next.seek(time.as_secs_f32())?;
            next.sink.as_ref().unwrap().set_volume(volume);
        }
        *self = next;
        Ok(())
    }
    pub fn seek(&self, sec: f32) -> Result<(), String> {
        if let Some(s) = &self.sink {
            s.try_seek(Duration::from_secs_f32(sec.max(0.)))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
pub fn cache_root() -> Option<PathBuf> {
    Some(
        ProjectDirs::from("org", "kkmusic", "kkmusic-rust")?
            .cache_dir()
            .join("audio"),
    )
}
pub fn scope(base: &str, session: &str) -> u64 {
    let mut h = DefaultHasher::new();
    (base, session).hash(&mut h);
    h.finish()
}
static CACHE_EPOCH: Mutex<u64> = Mutex::new(0);
pub fn epoch() -> u64 {
    *CACHE_EPOCH.lock().unwrap()
}
pub fn cancel_writes() {
    *CACHE_EPOCH.lock().unwrap() += 1;
}
pub fn clear() -> Result<(), String> {
    let mut epoch = CACHE_EPOCH.lock().unwrap();
    *epoch += 1;
    if let Some(p) = cache_root() {
        if p.exists() {
            fs::remove_dir_all(p).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
pub fn usage() -> (usize, u64) {
    let entries = cache_root().and_then(|r| fs::read_dir(r).ok());
    let mut result = (0, 0);
    for item in entries.into_iter().flatten().flatten() {
        if item.path().extension().and_then(|v| v.to_str()) == Some("audio") {
            if let Ok(m) = item.metadata() {
                result.0 += 1;
                result.1 += m.len();
            }
        }
    }
    result
}
fn trim(dir: &std::path::Path, limit: u64, protected: &std::path::Path) {
    if limit == 0 {
        return;
    }
    let mut files = vec![];
    let mut total = 0;
    if let Ok(list) = fs::read_dir(dir) {
        for item in list.flatten() {
            let p = item.path();
            if p.extension().and_then(|v| v.to_str()) != Some("audio") {
                continue;
            }
            if let Ok(m) = item.metadata() {
                total += m.len();
                if p != protected && !p.with_extension("pinned").exists() {
                    files.push((m.modified().ok(), m.len(), p));
                }
            }
        }
    }
    files.sort_by_key(|f| f.0);
    for (_, size, p) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(p).is_ok() {
            total -= size;
        }
    }
}
pub fn pin(scope: u64, id: u64) {
    let prefix = format!("{scope:016x}-{id}-");
    if let Some(list) = cache_root().and_then(|p| fs::read_dir(p).ok()) {
        for f in list.flatten() {
            let p = f.path();
            if f.file_name().to_string_lossy().starts_with(&prefix)
                && p.extension().and_then(|e| e.to_str()) == Some("audio")
            {
                let _ = fs::write(p.with_extension("pinned"), []);
            }
        }
    }
}
pub fn load(
    api: &Api,
    scope: u64,
    id: u64,
    quality: &str,
    save: bool,
    offline: bool,
    epoch: u64,
    limit: u64,
) -> Result<Arc<[u8]>, String> {
    let path = cache_root().map(|r| r.join(format!("{scope:016x}-{id}-{quality}.audio")));
    if let Some(data) = path
        .as_ref()
        .and_then(|p| fs::read(p).ok().map(Arc::<[u8]>::from))
    {
        if Decoder::new(Cursor::new(data.clone())).is_ok() {
            return Ok(data);
        }
    }
    if let Some(list) = cache_root().and_then(|p| fs::read_dir(p).ok()) {
        let prefix = format!("{scope:016x}-{id}-");
        for entry in list.flatten() {
            let p = entry.path();
            if entry.file_name().to_string_lossy().starts_with(&prefix)
                && p.extension().and_then(|v| v.to_str()) == Some("pinned")
            {
                if let Ok(data) = fs::read(p.with_extension("audio")) {
                    let bytes: Arc<[u8]> = data.into();
                    if Decoder::new(Cursor::new(bytes.clone())).is_ok() {
                        return Ok(bytes);
                    }
                }
            }
        }
    }
    if offline {
        return Err("没有该音质的完整本地音频".into());
    }
    let data: Arc<[u8]> = api.audio(id, quality)?.into();
    Decoder::new(Cursor::new(data.clone())).map_err(|_| "无法解码音源".to_owned())?;
    let current = CACHE_EPOCH.lock().unwrap();
    if let Some(p) = path.filter(|_| save && *current == epoch) {
        if let Some(parent) = p.parent() {
            if fs::create_dir_all(parent).is_ok() {
                if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(parent) {
                    if tmp.write_all(&data).is_ok() {
                        if tmp.persist(&p).is_ok() {
                            trim(parent, limit, &p);
                        }
                    }
                }
            }
        }
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_limit_retains_current_and_pinned_files() {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path();
        for n in ["old.audio", "playing.audio", "saved.audio"] {
            fs::write(p.join(n), [1; 16]).unwrap();
        }
        fs::write(p.join("saved.pinned"), []).unwrap();
        trim(p, 20, &p.join("playing.audio"));
        assert!(!p.join("old.audio").exists());
        assert!(p.join("playing.audio").exists());
        assert!(p.join("saved.audio").exists());
    }
}

pub fn has_file(scope: u64, id: u64, quality: &str) -> bool {
    cache_root()
        .and_then(|root| {
            fs::File::open(root.join(format!("{scope:016x}-{id}-{quality}.audio"))).ok()
        })
        .is_some_and(|file| Decoder::new(std::io::BufReader::new(file)).is_ok())
}
