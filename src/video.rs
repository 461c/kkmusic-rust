use eframe::egui::{self, Rect};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    core::{w, Interface, HRESULT, HSTRING, PCWSTR, PROPVARIANT},
    Win32::{
        Foundation::HWND,
        Media::MediaFoundation::*,
        System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
        UI::WindowsAndMessaging::*,
    },
};

pub fn parent(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}
// All window, COM and Media Foundation objects belong to the UI thread.
struct MediaRuntime {
    _platform: libloading::Library,
    play: libloading::Library,
    shutdown: unsafe extern "system" fn() -> HRESULT,
}
impl MediaRuntime {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let load = |name: &str| {
                libloading::os::windows::Library::load_with_flags(name, 0x800)
                    .map(libloading::Library::from)
                    .map_err(|_| {
                        windows::core::Error::new(
                            windows::Win32::Foundation::E_FAIL,
                            "请安装 Windows 媒体功能包后播放 MV",
                        )
                    })
            };
            let platform = load("mfplat.dll")?;
            let play = load("mfplay.dll")?;
            let startup = *platform
                .get::<unsafe extern "system" fn(u32, u32) -> HRESULT>(b"MFStartup\0")
                .map_err(|_| windows::core::Error::from_win32())?;
            let shutdown = *platform
                .get::<unsafe extern "system" fn() -> HRESULT>(b"MFShutdown\0")
                .map_err(|_| windows::core::Error::from_win32())?;
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            if let Err(e) = startup(MF_VERSION, MFSTARTUP_FULL).ok() {
                CoUninitialize();
                return Err(e);
            }
            Ok(Self {
                _platform: platform,
                play,
                shutdown,
            })
        }
    }
}
impl Drop for MediaRuntime {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
            CoUninitialize();
        }
    }
}
pub struct Video {
    player: Option<IMFPMediaPlayer>,
    child: HWND,
    rect: [i32; 4],
    _runtime: MediaRuntime,
}
impl Video {
    pub fn open(parent: isize, url: &str, volume: f32) -> windows::core::Result<Self> {
        unsafe {
            let runtime = MediaRuntime::new()?;
            let child = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                HWND(parent as *mut _),
                None,
                None,
                None,
            )?;
            let mut video = Self {
                player: None,
                child,
                rect: [0; 4],
                _runtime: runtime,
            };
            // Resolve the optional Media Feature Pack only when opening a video.
            type Create = unsafe extern "system" fn(
                PCWSTR,
                i32,
                u32,
                *mut std::ffi::c_void,
                HWND,
                *mut *mut std::ffi::c_void,
            ) -> HRESULT;
            let create = video
                ._runtime
                .play
                .get::<Create>(b"MFPCreateMediaPlayer\0")
                .map_err(|_| windows::core::Error::from_win32())?;
            let mut player = std::ptr::null_mut();
            let wide = HSTRING::from(url);
            create(
                PCWSTR(wide.as_ptr()),
                1,
                0,
                std::ptr::null_mut(),
                child,
                &mut player,
            )
            .ok()?;
            video.player = Some(IMFPMediaPlayer::from_raw(player));
            if let Some(player) = &video.player {
                player.SetVolume(volume)?;
            }
            Ok(video)
        }
    }
    pub fn toggle(&self) -> windows::core::Result<()> {
        if let Some(player) = &self.player {
            unsafe {
                if player.GetState()? == MFP_MEDIAPLAYER_STATE_PLAYING {
                    player.Pause()?;
                } else {
                    player.Play()?;
                }
            }
        }
        Ok(())
    }
    pub fn draw(&mut self, ui: &mut egui::Ui, rect: Rect) -> windows::core::Result<()> {
        unsafe {
            let Some(player) = &self.player else {
                return Ok(());
            };
            let scale = ui.ctx().pixels_per_point();
            let bounds = [rect.left(), rect.top(), rect.width(), rect.height()]
                .map(|x| (x * scale).round() as i32);
            if self.rect != bounds {
                MoveWindow(self.child, bounds[0], bounds[1], bounds[2], bounds[3], true)?;
                player.UpdateVideo()?;
                self.rect = bounds;
            }
            let playing = player.GetState()? == MFP_MEDIAPLAYER_STATE_PLAYING;
            let duration = player
                .GetDuration(&MFP_POSITIONTYPE_100NS)
                .ok()
                .and_then(|v| u64::try_from(&v).ok())
                .unwrap_or(0);
            let pos = player
                .GetPosition(&MFP_POSITIONTYPE_100NS)
                .ok()
                .and_then(|v| u64::try_from(&v).ok())
                .unwrap_or(0);
            ui.horizontal(|ui| -> windows::core::Result<()> {
                if ui.button(if playing { "暂停" } else { "播放" }).clicked() {
                    if playing {
                        player.Pause()?;
                    } else {
                        player.Play()?;
                    }
                }
                let mut seconds = pos as f64 / 1e7;
                if duration > 0
                    && ui
                        .add(
                            egui::Slider::new(&mut seconds, 0.0..=duration as f64 / 1e7)
                                .show_value(false),
                        )
                        .changed()
                {
                    player.SetPosition(
                        &MFP_POSITIONTYPE_100NS,
                        &PROPVARIANT::from((seconds * 1e7) as i64),
                    )?;
                }
                ui.label(format!(
                    "{} / {}",
                    crate::model::time(seconds as f32),
                    crate::model::time(duration as f32 / 1e7)
                ));
                Ok(())
            })
            .inner
        }
    }
}
impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            if let Some(p) = self.player.take() {
                let _ = p.Shutdown();
            }
            let _ = DestroyWindow(self.child);
        }
    }
}
