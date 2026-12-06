use crate::i18n::Lang;
use eframe::egui;
use std::sync::mpsc;

// The tray and hotkey backends only exist on Windows and macOS, so on Linux nothing constructs
// these variants and `-D warnings` would fail the build.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    OpenScratchpad,
    ToggleScratchpad,
    OpenTodayDaily,
    ShowMainWindow,
    Quit,
}

pub struct SystemTrayHandle {
    rx: mpsc::Receiver<TrayCommand>,
    hotkey_label: &'static str,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    _tray: Option<tray_icon::TrayIcon>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    _hotkey_mgr: Option<global_hotkey::GlobalHotKeyManager>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    native_handlers_installed: bool,
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
impl Drop for SystemTrayHandle {
    fn drop(&mut self) {
        if self.native_handlers_installed {
            tray_icon::menu::MenuEvent::set_event_handler::<fn(tray_icon::menu::MenuEvent)>(None);
            tray_icon::TrayIconEvent::set_event_handler::<fn(tray_icon::TrayIconEvent)>(None);
            global_hotkey::GlobalHotKeyEvent::set_event_handler::<
                fn(global_hotkey::GlobalHotKeyEvent),
            >(None);
        }
    }
}

impl SystemTrayHandle {
    pub fn hotkey_label(&self) -> &'static str {
        self.hotkey_label
    }

    pub fn start(ctx: egui::Context, lang: Lang) -> Self {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            Self::start_native(ctx, lang)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (ctx, lang);
            let (_tx, rx) = mpsc::channel();
            Self {
                rx,
                hotkey_label: "",
            }
        }
    }

    #[cfg(test)]
    pub fn noop() -> Self {
        let (_tx, rx) = mpsc::channel();
        Self {
            rx,
            hotkey_label: "",
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            _tray: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            _hotkey_mgr: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            native_handlers_installed: false,
        }
    }

    pub fn poll(&self) -> Vec<TrayCommand> {
        let mut out = Vec::new();
        while let Ok(cmd) = self.rx.try_recv() {
            out.push(cmd);
        }
        out
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    fn start_native(ctx: egui::Context, lang: Lang) -> Self {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
        use tray_icon::menu::{Menu, MenuEvent, MenuItem};
        use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let (tx, rx) = mpsc::channel();

        let mut hotkey_id: Option<u32> = None;
        let mut hotkey_label: &'static str = "";
        let hotkey_mgr = GlobalHotKeyManager::new().ok().and_then(|mgr| {
            let candidates = [
                (
                    HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space),
                    "Ctrl+Shift+Space",
                ),
                (
                    HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space),
                    "Ctrl+Alt+Space",
                ),
                (
                    HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space),
                    "Alt+Shift+Space",
                ),
            ];
            for (hk, lbl) in candidates {
                if mgr.register(hk).is_ok() {
                    hotkey_id = Some(hk.id());
                    hotkey_label = lbl;
                    return Some(mgr);
                }
            }
            None
        });

        let scratch_base = match lang {
            Lang::Ru => "Быстрый захват",
            Lang::En => "Scratchpad",
        };
        let label_scratch = if hotkey_label.is_empty() {
            scratch_base.to_string()
        } else {
            format!("{scratch_base} ({hotkey_label})")
        };
        let (label_daily, label_show, label_quit) = match lang {
            Lang::Ru => ("Сегодняшний дневник", "Открыть Krono", "Выход"),
            Lang::En => ("Today's Daily Note", "Show Krono", "Quit"),
        };

        let item_scratch = MenuItem::new(label_scratch, true, None);
        let item_daily = MenuItem::new(label_daily, true, None);
        let item_show = MenuItem::new(label_show, true, None);
        let item_quit = MenuItem::new(label_quit, true, None);

        let id_scratch = item_scratch.id().clone();
        let id_daily = item_daily.id().clone();
        let id_show = item_show.id().clone();
        let id_quit = item_quit.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&item_scratch);
        let _ = menu.append(&item_daily);
        let _ = menu.append(&item_show);
        let _ = menu.append(&item_quit);

        let tray_icon_img = load_tray_icon();
        let tray = tray_icon_img.and_then(|icon| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("Krono")
                .with_icon(icon)
                .build()
                .ok()
        });

        let notify_ui = |ctx: &egui::Context| {
            ctx.request_repaint();
            ctx.request_repaint_of(crate::ui::scratchpad::scratchpad_viewport_id());
        };

        let tx_menu = tx.clone();
        let ctx_menu = ctx.clone();
        MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
            let cmd = if ev.id == id_scratch {
                Some(TrayCommand::OpenScratchpad)
            } else if ev.id == id_daily {
                Some(TrayCommand::OpenTodayDaily)
            } else if ev.id == id_show {
                Some(TrayCommand::ShowMainWindow)
            } else if ev.id == id_quit {
                Some(TrayCommand::Quit)
            } else {
                None
            };
            if let Some(c) = cmd {
                if tx_menu.send(c).is_ok() {
                    notify_ui(&ctx_menu);
                }
            }
        }));

        let tx_tray = tx.clone();
        let ctx_tray = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            let clicked = matches!(
                ev,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if clicked && tx_tray.send(TrayCommand::ShowMainWindow).is_ok() {
                notify_ui(&ctx_tray);
            }
        }));

        let tx_hk = tx;
        let ctx_hk = ctx;
        GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
            if ev.state == HotKeyState::Pressed
                && hotkey_id.is_some_and(|id| ev.id == id)
                && tx_hk.send(TrayCommand::ToggleScratchpad).is_ok()
            {
                notify_ui(&ctx_hk);
            }
        }));

        Self {
            rx,
            hotkey_label,
            _tray: tray,
            _hotkey_mgr: hotkey_mgr,
            native_handlers_installed: true,
        }
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn load_tray_icon() -> Option<tray_icon::Icon> {
    let bytes = include_bytes!("../assets/tray_icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()
}
