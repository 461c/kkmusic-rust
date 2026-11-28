use crate::api::Api;
use directories::ProjectDirs;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Cursor, Write},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

pub struct Output {
    _device: OutputStream,
    handle: OutputStreamHandle,
    pub sink: Option<Sink>,
}
impl Output {
    pub fn new() -> Result<Self, String> {
        let (device, handle) = OutputStream::try_default().map_err(|e| e.to_string())?;
        Ok(Self {
            _device: device,
            handle,
            sink: None,
        })
    }
    pub fn start(&mut self, bytes: Arc<[u8]>, volume: f32) -> Result<f32, String> {
        let stream = Decoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let duration = stream.total_duration().map_or(0., |d| d.as_secs_f32());
        let sink = Sink::try_new(&self.handle).map_err(|e| e.to_string())?;
        sink.set_volume(volume);
        sink.append(stream);
        self.sink = Some(sink);
        Ok(duration)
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
pub fn load(
    api: &Api,
    scope: u64,
    id: u64,
    quality: &str,
    save: bool,
    offline: bool,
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
    if offline {
        return Err("没有该音质的完整本地音频".into());
    }
    let data: Arc<[u8]> = api.audio(id, quality)?.into();
    Decoder::new(Cursor::new(data.clone())).map_err(|_| "无法解码音源".to_owned())?;
    if let Some(p) = path.filter(|_| save) {
        if let Some(parent) = p.parent() {
            if fs::create_dir_all(parent).is_ok() {
                if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(parent) {
                    if tmp.write_all(&data).is_ok() {
                        let _ = tmp.persist(p);
                    }
                }
            }
        }
    }
    Ok(data)
}
