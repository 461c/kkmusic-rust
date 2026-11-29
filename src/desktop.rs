use eframe::egui::{Context, ViewportCommand};
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use std::sync::mpsc::{self, Receiver};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

pub fn select_audio_files() -> Result<Vec<std::path::PathBuf>, String> {
    use std::{mem::size_of, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows::{
        core::{PCWSTR, PWSTR},
        Win32::UI::Controls::Dialogs::{
            GetOpenFileNameW, OPENFILENAMEW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
            OFN_FILEMUSTEXIST,
        },
    };

    let filter: Vec<u16> = "音频文件\0*.mp3;*.flac;*.m4a;*.mp4;*.wav;*.aac;*.ogg;*.opus\0所有文件\0*.*\0\0"
        .encode_utf16()
        .collect();
    let mut buffer = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = PCWSTR(filter.as_ptr());
    dialog.lpstrFile = PWSTR(buffer.as_mut_ptr());
    dialog.nMaxFile = buffer.len() as u32;
    dialog.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_ALLOWMULTISELECT;
    if !unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
        return Ok(Vec::new());
    }
    let parts = buffer
        .split(|value| *value == 0)
        .take_while(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.is_empty() {
        return Ok(Vec::new());
    }
    let path = |part: &[u16]| PathBuf::from(std::ffi::OsString::from_wide(part));
    if parts.len() == 1 {
        return Ok(vec![path(parts[0])]);
    }
    let directory = path(parts[0]);
    Ok(parts[1..]
        .iter()
        .map(|name| directory.join(std::ffi::OsString::from_wide(name)))
        .collect())
}

#[derive(Clone, Copy)]
pub enum Action {
    Restore,
    Play,
    Previous,
    Next,
    Like,
    Repeat,
    Louder,
    Quieter,
    Minimize,
    Quit,
}
pub struct Desktop {
    tray: TrayIcon,
    play_item: MenuItem,
    like_item: MenuItem,
    tooltip: String,
    playing: bool,
    liked: Option<bool>,
    _hotkeys: Option<GlobalHotKeyManager>,
    actions: Receiver<Action>,
}
impl Desktop {
    pub fn new(ctx: &Context) -> Result<Self, String> {
        let (tx, actions) = mpsc::channel();
        let send = move |ctx: Context, tx: std::sync::mpsc::Sender<Action>| {
            move |a| {
                let _ = tx.send(a);
                ctx.request_repaint();
            }
        };
        let menu = Menu::new();
        let play_item = MenuItem::with_id("play", "播放", true, None);
        let like_item = MenuItem::with_id("like", "加入喜欢", false, None);
        let items = [
            ("restore", "显示主窗口", Action::Restore),
            ("play", "播放 / 暂停", Action::Play),
            ("prev", "上一首", Action::Previous),
            ("next", "下一首", Action::Next),
            ("repeat", "循环播放", Action::Repeat),
            ("like", "加入喜欢", Action::Like),
            ("quit", "退出", Action::Quit),
        ];
        for (id, title, _) in items {
            let item = match id {
                "play" => play_item.clone(),
                "like" => like_item.clone(),
                _ => MenuItem::with_id(id, title, true, None),
            };
            menu.append(&item).map_err(|e| e.to_string())?;
        }
        let emit = send(ctx.clone(), tx.clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if let Some((_, _, a)) = items.iter().find(|(id, _, _)| e.id.as_ref() == *id) {
                emit(*a);
            }
        }));
        let emit = send(ctx.clone(), tx.clone());
        TrayIconEvent::set_event_handler(Some(move |e| {
            if matches!(
                e,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                emit(Action::Restore);
            }
        }));
        let image = image::load_from_memory(include_bytes!("../assets/icon.png"))
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let icon =
            tray_icon::Icon::from_rgba(image.into_vec(), 256, 256).map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .with_tooltip("YesPlayMusic")
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        let manager = GlobalHotKeyManager::new().ok();
        if let Some(m) = &manager {
            let mut keys = Vec::new();
            for (key, a) in [
                (Code::KeyP, Action::Play),
                (Code::ArrowLeft, Action::Previous),
                (Code::ArrowRight, Action::Next),
                (Code::ArrowUp, Action::Louder),
                (Code::ArrowDown, Action::Quieter),
                (Code::KeyM, Action::Minimize),
                (Code::KeyL, Action::Like),
            ] {
                let key = HotKey::new(Some(Modifiers::ALT | Modifiers::CONTROL), key);
                if m.register(key).is_ok() {
                    keys.push((key.id(), a));
                }
            }
            let emit = send(ctx.clone(), tx);
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state == HotKeyState::Pressed {
                    if let Some((_, a)) = keys.iter().find(|(id, _)| *id == e.id) {
                        emit(*a);
                    }
                }
            }));
        }
        Ok(Self {
            tray,
            play_item,
            like_item,
            tooltip: "YesPlayMusic".into(),
            playing: false,
            liked: None,
            _hotkeys: manager,
            actions,
        })
    }
    pub fn update_track(&mut self, tooltip: &str, playing: bool, liked: Option<bool>) {
        if self.tooltip != tooltip && self.tray.set_tooltip(Some(tooltip)).is_ok() {
            self.tooltip = tooltip.into();
        }
        if self.playing != playing {
            self.play_item
                .set_text(if playing { "暂停" } else { "播放" });
            self.playing = playing;
        }
        if self.liked != liked {
            self.like_item.set_enabled(liked.is_some());
            self.like_item.set_text(if liked == Some(true) {
                "取消喜欢"
            } else {
                "加入喜欢"
            });
            self.liked = liked;
        }
    }
    pub fn next(&self) -> Option<Action> {
        self.actions.try_recv().ok()
    }
}
pub fn restore(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}
pub fn session(base: &str) -> String {
    keyring::Entry::new(
        "KKMusic Rust",
        if base.is_empty() {
            "music.163.com"
        } else {
            base
        },
    )
    .ok()
    .and_then(|k| k.get_password().ok())
    .unwrap_or_default()
}
pub fn persist(base: &str, value: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(
        "KKMusic Rust",
        if base.is_empty() {
            "music.163.com"
        } else {
            base
        },
    )
    .map_err(|e| e.to_string())?;
    if value.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        entry.set_password(value).map_err(|e| e.to_string())
    }
}
