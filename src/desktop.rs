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

#[derive(Clone, Copy)]
pub enum Action {
    Restore,
    Play,
    Previous,
    Next,
    Louder,
    Quieter,
    Minimize,
    Quit,
}
pub struct Desktop {
    _tray: TrayIcon,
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
        let items = [
            ("restore", "显示主窗口", Action::Restore),
            ("play", "播放 / 暂停", Action::Play),
            ("prev", "上一首", Action::Previous),
            ("next", "下一首", Action::Next),
            ("quit", "退出", Action::Quit),
        ];
        for (id, title, _) in items {
            menu.append(&MenuItem::with_id(id, title, true, None))
                .map_err(|e| e.to_string())?;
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
            _tray: tray,
            _hotkeys: manager,
            actions,
        })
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
