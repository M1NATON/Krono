use crate::i18n::Lang;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Tab,
    Space,
    Enter,
    Backspace,
    Delete,
    Backslash,
    Comma,
    Period,
    Minus,
    Equals,
    Plus,
    Slash,
    Semicolon,
    OpenBracket,
    CloseBracket,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
}

impl KeyCode {
    pub fn from_egui(key: egui::Key) -> Option<Self> {
        Some(match key {
            egui::Key::A => Self::A,
            egui::Key::B => Self::B,
            egui::Key::C => Self::C,
            egui::Key::D => Self::D,
            egui::Key::E => Self::E,
            egui::Key::F => Self::F,
            egui::Key::G => Self::G,
            egui::Key::H => Self::H,
            egui::Key::I => Self::I,
            egui::Key::J => Self::J,
            egui::Key::K => Self::K,
            egui::Key::L => Self::L,
            egui::Key::M => Self::M,
            egui::Key::N => Self::N,
            egui::Key::O => Self::O,
            egui::Key::P => Self::P,
            egui::Key::Q => Self::Q,
            egui::Key::R => Self::R,
            egui::Key::S => Self::S,
            egui::Key::T => Self::T,
            egui::Key::U => Self::U,
            egui::Key::V => Self::V,
            egui::Key::W => Self::W,
            egui::Key::X => Self::X,
            egui::Key::Y => Self::Y,
            egui::Key::Z => Self::Z,
            egui::Key::Num0 => Self::Num0,
            egui::Key::Num1 => Self::Num1,
            egui::Key::Num2 => Self::Num2,
            egui::Key::Num3 => Self::Num3,
            egui::Key::Num4 => Self::Num4,
            egui::Key::Num5 => Self::Num5,
            egui::Key::Num6 => Self::Num6,
            egui::Key::Num7 => Self::Num7,
            egui::Key::Num8 => Self::Num8,
            egui::Key::Num9 => Self::Num9,
            egui::Key::F1 => Self::F1,
            egui::Key::F2 => Self::F2,
            egui::Key::F3 => Self::F3,
            egui::Key::F4 => Self::F4,
            egui::Key::F5 => Self::F5,
            egui::Key::F6 => Self::F6,
            egui::Key::F7 => Self::F7,
            egui::Key::F8 => Self::F8,
            egui::Key::F9 => Self::F9,
            egui::Key::F10 => Self::F10,
            egui::Key::F11 => Self::F11,
            egui::Key::F12 => Self::F12,
            egui::Key::Tab => Self::Tab,
            egui::Key::Space => Self::Space,
            egui::Key::Enter => Self::Enter,
            egui::Key::Backspace => Self::Backspace,
            egui::Key::Delete => Self::Delete,
            egui::Key::Backslash => Self::Backslash,
            egui::Key::Comma => Self::Comma,
            egui::Key::Period => Self::Period,
            egui::Key::Minus => Self::Minus,
            egui::Key::Equals => Self::Equals,
            egui::Key::Plus => Self::Plus,
            egui::Key::Slash => Self::Slash,
            egui::Key::Semicolon => Self::Semicolon,
            egui::Key::OpenBracket => Self::OpenBracket,
            egui::Key::CloseBracket => Self::CloseBracket,
            egui::Key::ArrowLeft => Self::ArrowLeft,
            egui::Key::ArrowRight => Self::ArrowRight,
            egui::Key::ArrowUp => Self::ArrowUp,
            egui::Key::ArrowDown => Self::ArrowDown,
            _ => return None,
        })
    }

    pub fn to_egui(self) -> egui::Key {
        match self {
            Self::A => egui::Key::A,
            Self::B => egui::Key::B,
            Self::C => egui::Key::C,
            Self::D => egui::Key::D,
            Self::E => egui::Key::E,
            Self::F => egui::Key::F,
            Self::G => egui::Key::G,
            Self::H => egui::Key::H,
            Self::I => egui::Key::I,
            Self::J => egui::Key::J,
            Self::K => egui::Key::K,
            Self::L => egui::Key::L,
            Self::M => egui::Key::M,
            Self::N => egui::Key::N,
            Self::O => egui::Key::O,
            Self::P => egui::Key::P,
            Self::Q => egui::Key::Q,
            Self::R => egui::Key::R,
            Self::S => egui::Key::S,
            Self::T => egui::Key::T,
            Self::U => egui::Key::U,
            Self::V => egui::Key::V,
            Self::W => egui::Key::W,
            Self::X => egui::Key::X,
            Self::Y => egui::Key::Y,
            Self::Z => egui::Key::Z,
            Self::Num0 => egui::Key::Num0,
            Self::Num1 => egui::Key::Num1,
            Self::Num2 => egui::Key::Num2,
            Self::Num3 => egui::Key::Num3,
            Self::Num4 => egui::Key::Num4,
            Self::Num5 => egui::Key::Num5,
            Self::Num6 => egui::Key::Num6,
            Self::Num7 => egui::Key::Num7,
            Self::Num8 => egui::Key::Num8,
            Self::Num9 => egui::Key::Num9,
            Self::F1 => egui::Key::F1,
            Self::F2 => egui::Key::F2,
            Self::F3 => egui::Key::F3,
            Self::F4 => egui::Key::F4,
            Self::F5 => egui::Key::F5,
            Self::F6 => egui::Key::F6,
            Self::F7 => egui::Key::F7,
            Self::F8 => egui::Key::F8,
            Self::F9 => egui::Key::F9,
            Self::F10 => egui::Key::F10,
            Self::F11 => egui::Key::F11,
            Self::F12 => egui::Key::F12,
            Self::Tab => egui::Key::Tab,
            Self::Space => egui::Key::Space,
            Self::Enter => egui::Key::Enter,
            Self::Backspace => egui::Key::Backspace,
            Self::Delete => egui::Key::Delete,
            Self::Backslash => egui::Key::Backslash,
            Self::Comma => egui::Key::Comma,
            Self::Period => egui::Key::Period,
            Self::Minus => egui::Key::Minus,
            Self::Equals => egui::Key::Equals,
            Self::Plus => egui::Key::Plus,
            Self::Slash => egui::Key::Slash,
            Self::Semicolon => egui::Key::Semicolon,
            Self::OpenBracket => egui::Key::OpenBracket,
            Self::CloseBracket => egui::Key::CloseBracket,
            Self::ArrowLeft => egui::Key::ArrowLeft,
            Self::ArrowRight => egui::Key::ArrowRight,
            Self::ArrowUp => egui::Key::ArrowUp,
            Self::ArrowDown => egui::Key::ArrowDown,
        }
    }

    pub fn is_function_key(self) -> bool {
        matches!(
            self,
            Self::F1
                | Self::F2
                | Self::F3
                | Self::F4
                | Self::F5
                | Self::F6
                | Self::F7
                | Self::F8
                | Self::F9
                | Self::F10
                | Self::F11
                | Self::F12
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::E => "E",
            Self::F => "F",
            Self::G => "G",
            Self::H => "H",
            Self::I => "I",
            Self::J => "J",
            Self::K => "K",
            Self::L => "L",
            Self::M => "M",
            Self::N => "N",
            Self::O => "O",
            Self::P => "P",
            Self::Q => "Q",
            Self::R => "R",
            Self::S => "S",
            Self::T => "T",
            Self::U => "U",
            Self::V => "V",
            Self::W => "W",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Num0 => "0",
            Self::Num1 => "1",
            Self::Num2 => "2",
            Self::Num3 => "3",
            Self::Num4 => "4",
            Self::Num5 => "5",
            Self::Num6 => "6",
            Self::Num7 => "7",
            Self::Num8 => "8",
            Self::Num9 => "9",
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::Tab => "Tab",
            Self::Space => "Space",
            Self::Enter => "Enter",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Backslash => "\\",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Minus => "-",
            Self::Equals => "=",
            Self::Plus => "+",
            Self::Slash => "/",
            Self::Semicolon => ";",
            Self::OpenBracket => "[",
            Self::CloseBracket => "]",
            Self::ArrowLeft => "←",
            Self::ArrowRight => "→",
            Self::ArrowUp => "↑",
            Self::ArrowDown => "↓",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: KeyCode,
}

pub fn is_ime_composing(i: &egui::InputState) -> bool {
    i.events
        .iter()
        .any(|ev| matches!(ev, egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if !text.is_empty()))
}

/// Tracks cross-frame IME composition from egui `ImeEvent` transitions.
/// Returns `(active_this_frame, active_next_frame)`:
/// - `active_this_frame` stays `true` when entering a frame mid-composition (even if this frame
///   ends with `Commit`, empty `Preedit`, or `Disabled`) so the Enter/Escape confirming or
///   cancelling IME composition cannot simultaneously trigger shortcuts or commit a title.
/// - `active_next_frame` is the state carried into the following frame.
pub fn update_ime_composing_state(prev_composing: bool, events: &[egui::Event]) -> (bool, bool) {
    let mut composing = prev_composing;
    let mut active_this_frame = prev_composing;
    for ev in events {
        if let egui::Event::Ime(ime) = ev {
            #[allow(deprecated)]
            match ime {
                egui::ImeEvent::Preedit { text, .. } => {
                    composing = !text.is_empty();
                    if composing {
                        active_this_frame = true;
                    }
                }
                egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled => {
                    composing = false;
                }
                egui::ImeEvent::Enabled | egui::ImeEvent::DeleteSurrounding { .. } => {}
            }
        }
    }
    (active_this_frame, composing)
}

const IME_COMPOSING_ID: &str = "krono_ime_composing_active";
const IME_COMPOSING_PASS_ID: &str = "krono_ime_composing_pass";

/// Updates (once per egui pass) and returns whether IME composition is active for this frame.
/// Call outside `input`/`input_mut` so accessing the cache never re-locks the context.
pub fn is_ime_composing_ctx(ctx: &egui::Context) -> bool {
    let pass_nr = ctx.cumulative_pass_nr();
    let state_id = egui::Id::unique(IME_COMPOSING_ID);
    let pass_id = egui::Id::unique(IME_COMPOSING_PASS_ID);
    if let Some((saved_pass, active_this_frame)) = ctx.data(|d| d.get_temp::<(u64, bool)>(pass_id))
    {
        if saved_pass == pass_nr {
            return active_this_frame;
        }
    }
    let prev = ctx.data(|d| d.get_temp::<bool>(state_id)).unwrap_or(false);
    let (active_this_frame, next_composing) =
        ctx.input(|i| update_ime_composing_state(prev, &i.events));
    ctx.data_mut(|d| {
        d.insert_temp(state_id, next_composing);
        d.insert_temp(pass_id, (pass_nr, active_this_frame));
    });
    active_this_frame
}

pub fn is_altgr_key_event(
    events: &[egui::Event],
    key_idx: usize,
    modifiers: egui::Modifiers,
) -> bool {
    use egui::Event::{Key, Text};
    if !(modifiers.ctrl || modifiers.command) || !modifiers.alt || modifiers.mac_cmd {
        return false;
    }
    let Some((Key { pressed: true, .. }, after)) =
        events.get(key_idx..).and_then(|s| s.split_first())
    else {
        return false;
    };
    let printable = |ev: &egui::Event| matches!(ev, Text(t) if t.chars().any(|c| !c.is_control()));
    if after
        .iter()
        .take_while(|ev| !matches!(ev, Key { pressed: true, .. }))
        .any(printable)
    {
        return true;
    }
    // Some backends emit text first. Text following a press belongs to that earlier press.
    let mut leading_text = false;
    for ev in events[..key_idx].iter().rev() {
        if let Key { pressed, .. } = ev {
            return !pressed && leading_text;
        }
        leading_text |= printable(ev);
    }
    leading_text
}

pub fn effective_event_key(key: egui::Key, physical_key: Option<egui::Key>) -> egui::Key {
    physical_key.unwrap_or(key)
}

pub fn event_matches_key(
    key: egui::Key,
    physical_key: Option<egui::Key>,
    target: egui::Key,
) -> bool {
    let effective = effective_event_key(key, physical_key);
    effective == target || (target == egui::Key::Equals && effective == egui::Key::Plus)
}

fn combo_index(
    i: &egui::InputState,
    ctrl: bool,
    shift: bool,
    alt: bool,
    target: egui::Key,
) -> Option<usize> {
    if is_ime_composing(i) {
        return None;
    }
    i.events.iter().enumerate().position(|(idx, ev)| {
        matches!(ev,
            egui::Event::Key { key, physical_key, pressed: true, modifiers, .. }
                if (modifiers.ctrl || modifiers.command) == ctrl && modifiers.shift == shift
                    && modifiers.alt == alt && event_matches_key(*key, *physical_key, target)
                    && !is_altgr_key_event(&i.events, idx, *modifiers)
        )
    })
}

pub fn pressed_physical_combo(
    i: &egui::InputState,
    ctrl: bool,
    shift: bool,
    alt: bool,
    target: egui::Key,
) -> bool {
    combo_index(i, ctrl, shift, alt, target).is_some()
}

pub fn consume_physical_combo(
    i: &mut egui::InputState,
    ctrl: bool,
    shift: bool,
    alt: bool,
    target: egui::Key,
) -> bool {
    let Some(index) = combo_index(i, ctrl, shift, alt, target) else {
        return false;
    };
    i.events.remove(index);
    true
}

impl KeyCombo {
    pub const fn new(ctrl: bool, shift: bool, alt: bool, key: KeyCode) -> Self {
        Self {
            ctrl,
            shift,
            alt,
            key,
        }
    }

    pub fn format_display(self) -> String {
        let mut parts: Vec<&'static str> = Vec::with_capacity(4);
        if self.ctrl {
            parts.push(if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            });
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push(if cfg!(target_os = "macos") {
                "⌥"
            } else {
                "Alt"
            });
        }
        parts.push(self.key.label());
        parts.join("+")
    }

    pub fn matches_input(self, i: &egui::InputState) -> bool {
        pressed_physical_combo(i, self.ctrl, self.shift, self.alt, self.key.to_egui())
    }

    pub fn consume_input(self, i: &mut egui::InputState) -> bool {
        consume_physical_combo(i, self.ctrl, self.shift, self.alt, self.key.to_egui())
    }

    pub fn is_safe_when_typing(self) -> bool {
        self.ctrl || self.alt || self.key.is_function_key()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutCategory {
    TabsNav,
    FocusZones,
    SearchCreate,
    EditorView,
}

impl ShortcutCategory {
    pub const ALL: &'static [Self] = &[
        Self::TabsNav,
        Self::FocusZones,
        Self::SearchCreate,
        Self::EditorView,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ShortcutAction {
    NextTab,
    PrevTab,
    CloseTab,
    NavBack,
    NavForward,
    FocusSidebar,
    FocusEditor,
    FocusInspector,
    CommandPalette,
    NewItem,
    DailyNote,
    FindInNote,
    GlobalReplace,
    QuickScratchpad,
    SaveDocument,
    SyncNow,
    ToggleSidebar,
    ToggleInspector,
    ToggleGraph,
    ToggleSplitView,
    ModeEdit,
    ModeSplit,
    ModeRead,
    ToggleZenMode,
    OpenSettings,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl ShortcutAction {
    pub const ALL: &'static [Self] = &[
        Self::NextTab,
        Self::PrevTab,
        Self::CloseTab,
        Self::NavBack,
        Self::NavForward,
        Self::FocusSidebar,
        Self::FocusEditor,
        Self::FocusInspector,
        Self::CommandPalette,
        Self::NewItem,
        Self::DailyNote,
        Self::FindInNote,
        Self::GlobalReplace,
        Self::QuickScratchpad,
        Self::SaveDocument,
        Self::SyncNow,
        Self::ToggleSidebar,
        Self::ToggleInspector,
        Self::ToggleGraph,
        Self::ToggleSplitView,
        Self::ModeEdit,
        Self::ModeSplit,
        Self::ModeRead,
        Self::ToggleZenMode,
        Self::OpenSettings,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
    ];

    pub fn category(self) -> ShortcutCategory {
        match self {
            Self::NextTab | Self::PrevTab | Self::CloseTab | Self::NavBack | Self::NavForward => {
                ShortcutCategory::TabsNav
            }
            Self::FocusSidebar | Self::FocusEditor | Self::FocusInspector => {
                ShortcutCategory::FocusZones
            }
            Self::CommandPalette
            | Self::NewItem
            | Self::DailyNote
            | Self::FindInNote
            | Self::GlobalReplace
            | Self::QuickScratchpad => ShortcutCategory::SearchCreate,
            Self::SaveDocument
            | Self::SyncNow
            | Self::ToggleSidebar
            | Self::ToggleInspector
            | Self::ToggleGraph
            | Self::ToggleSplitView
            | Self::ModeEdit
            | Self::ModeSplit
            | Self::ModeRead
            | Self::ToggleZenMode
            | Self::OpenSettings
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomReset => ShortcutCategory::EditorView,
        }
    }

    pub const fn default_combo(self) -> KeyCombo {
        match self {
            Self::NextTab => KeyCombo::new(true, false, false, KeyCode::Tab),
            Self::PrevTab => KeyCombo::new(true, true, false, KeyCode::Tab),
            Self::CloseTab => KeyCombo::new(true, false, false, KeyCode::W),
            Self::NavBack => KeyCombo::new(false, false, true, KeyCode::ArrowLeft),
            Self::NavForward => KeyCombo::new(false, false, true, KeyCode::ArrowRight),
            Self::FocusSidebar => KeyCombo::new(false, false, true, KeyCode::Num1),
            Self::FocusEditor => KeyCombo::new(false, false, true, KeyCode::Num2),
            Self::FocusInspector => KeyCombo::new(false, false, true, KeyCode::Num3),
            Self::CommandPalette => KeyCombo::new(true, false, false, KeyCode::K),
            Self::NewItem => KeyCombo::new(true, false, false, KeyCode::N),
            Self::DailyNote => KeyCombo::new(true, false, false, KeyCode::D),
            Self::FindInNote => KeyCombo::new(true, false, false, KeyCode::F),
            Self::GlobalReplace => KeyCombo::new(true, true, false, KeyCode::H),
            Self::QuickScratchpad => KeyCombo::new(false, false, true, KeyCode::N),
            Self::SaveDocument => KeyCombo::new(true, false, false, KeyCode::S),
            Self::SyncNow => KeyCombo::new(true, true, false, KeyCode::S),
            Self::ToggleSidebar => KeyCombo::new(true, false, false, KeyCode::Backslash),
            Self::ToggleInspector => KeyCombo::new(true, true, false, KeyCode::I),
            Self::ToggleGraph => KeyCombo::new(true, false, false, KeyCode::G),
            Self::ToggleSplitView => KeyCombo::new(true, true, false, KeyCode::Backslash),
            Self::ModeEdit => KeyCombo::new(true, true, false, KeyCode::Num1),
            Self::ModeSplit => KeyCombo::new(true, true, false, KeyCode::Num2),
            Self::ModeRead => KeyCombo::new(true, true, false, KeyCode::Num3),
            Self::ToggleZenMode => KeyCombo::new(false, false, false, KeyCode::F11),
            Self::OpenSettings => KeyCombo::new(true, false, false, KeyCode::Comma),
            Self::ZoomIn => KeyCombo::new(true, false, false, KeyCode::Equals),
            Self::ZoomOut => KeyCombo::new(true, false, false, KeyCode::Minus),
            Self::ZoomReset => KeyCombo::new(true, false, false, KeyCode::Num0),
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::NextTab, Lang::Ru) => "Следующая вкладка",
            (Self::NextTab, Lang::En) => "Next tab",
            (Self::PrevTab, Lang::Ru) => "Предыдущая вкладка",
            (Self::PrevTab, Lang::En) => "Previous tab",
            (Self::CloseTab, Lang::Ru) => "Закрыть активную вкладку",
            (Self::CloseTab, Lang::En) => "Close active tab",
            (Self::NavBack, Lang::Ru) => "Назад по истории",
            (Self::NavBack, Lang::En) => "Navigate back",
            (Self::NavForward, Lang::Ru) => "Вперёд по истории",
            (Self::NavForward, Lang::En) => "Navigate forward",
            (Self::FocusSidebar, Lang::Ru) => "Фокус на сайдбар",
            (Self::FocusSidebar, Lang::En) => "Focus sidebar",
            (Self::FocusEditor, Lang::Ru) => "Фокус на редактор",
            (Self::FocusEditor, Lang::En) => "Focus editor",
            (Self::FocusInspector, Lang::Ru) => "Фокус на инспектор",
            (Self::FocusInspector, Lang::En) => "Focus inspector",
            (Self::CommandPalette, Lang::Ru) => "Быстрый поиск и команды",
            (Self::CommandPalette, Lang::En) => "Quick search & commands",
            (Self::NewItem, Lang::Ru) => "Новая заметка / элемент",
            (Self::NewItem, Lang::En) => "New note / item",
            (Self::DailyNote, Lang::Ru) => "Заметка дня",
            (Self::DailyNote, Lang::En) => "Today's daily note",
            (Self::FindInNote, Lang::Ru) => "Поиск в текущей заметке",
            (Self::FindInNote, Lang::En) => "Find in current note",
            (Self::GlobalReplace, Lang::Ru) => "Глобальный поиск и замена",
            (Self::GlobalReplace, Lang::En) => "Global find & replace",
            (Self::QuickScratchpad, Lang::Ru) => "Быстрый черновик (Scratchpad)",
            (Self::QuickScratchpad, Lang::En) => "Quick Scratchpad",
            (Self::SaveDocument, Lang::Ru) => "Сохранить текущий файл",
            (Self::SaveDocument, Lang::En) => "Save current file",
            (Self::SyncNow, Lang::Ru) => "Синхронизация с GitHub",
            (Self::SyncNow, Lang::En) => "Sync with GitHub",
            (Self::ToggleSidebar, Lang::Ru) => "Показать / скрыть сайдбар",
            (Self::ToggleSidebar, Lang::En) => "Toggle sidebar",
            (Self::ToggleInspector, Lang::Ru) => "Показать / скрыть инспектор",
            (Self::ToggleInspector, Lang::En) => "Toggle inspector",
            (Self::ToggleGraph, Lang::Ru) => "Граф знаний",
            (Self::ToggleGraph, Lang::En) => "Knowledge graph",
            (Self::ToggleSplitView, Lang::Ru) => "Split View (вторая панель)",
            (Self::ToggleSplitView, Lang::En) => "Toggle Split View",
            (Self::ModeEdit, Lang::Ru) => "Режим: Редактор",
            (Self::ModeEdit, Lang::En) => "Mode: Editor",
            (Self::ModeSplit, Lang::Ru) => "Режим: Сплит",
            (Self::ModeSplit, Lang::En) => "Mode: Split",
            (Self::ModeRead, Lang::Ru) => "Режим: Чтение",
            (Self::ModeRead, Lang::En) => "Mode: Read",
            (Self::ToggleZenMode, Lang::Ru) => "Режим фокуса (Zen Mode)",
            (Self::ToggleZenMode, Lang::En) => "Toggle Zen Mode",
            (Self::OpenSettings, Lang::Ru) => "Открыть / закрыть настройки",
            (Self::OpenSettings, Lang::En) => "Open / close settings",
            (Self::ZoomIn, Lang::Ru) => "Увеличить масштаб",
            (Self::ZoomIn, Lang::En) => "Zoom in",
            (Self::ZoomOut, Lang::Ru) => "Уменьшить масштаб",
            (Self::ZoomOut, Lang::En) => "Zoom out",
            (Self::ZoomReset, Lang::Ru) => "Сбросить масштаб",
            (Self::ZoomReset, Lang::En) => "Reset zoom",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindingsConfig {
    pub overrides: BTreeMap<ShortcutAction, KeyCombo>,
}

impl KeybindingsConfig {
    pub fn combo_for(&self, action: ShortcutAction) -> KeyCombo {
        self.overrides
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.default_combo())
    }

    pub fn set(&mut self, action: ShortcutAction, combo: KeyCombo) {
        if combo == action.default_combo() {
            self.overrides.remove(&action);
        } else {
            self.overrides.insert(action, combo);
        }
    }

    pub fn reset(&mut self, action: ShortcutAction) {
        self.overrides.remove(&action);
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
    }

    pub fn is_customized(&self, action: ShortcutAction) -> bool {
        self.overrides.contains_key(&action)
    }

    pub fn has_any_overrides(&self) -> bool {
        !self.overrides.is_empty()
    }
}

/// Returns a map from each conflicting `ShortcutAction` to the list of other actions sharing its `KeyCombo`.
pub fn find_conflicts(cfg: &KeybindingsConfig) -> HashMap<ShortcutAction, Vec<ShortcutAction>> {
    let mut by_combo: HashMap<KeyCombo, Vec<ShortcutAction>> = HashMap::new();
    for &action in ShortcutAction::ALL {
        by_combo
            .entry(cfg.combo_for(action))
            .or_default()
            .push(action);
    }

    let mut conflicts: HashMap<ShortcutAction, Vec<ShortcutAction>> = HashMap::new();
    for group in by_combo.into_values() {
        if group.len() < 2 {
            continue;
        }
        for &action in &group {
            let others: Vec<ShortcutAction> = group
                .iter()
                .copied()
                .filter(|&other| other != action)
                .collect();
            conflicts.insert(action, others);
        }
    }
    conflicts
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixedShortcut {
    Bold,
    Italic,
    Code,
    WikiLink,
    Undo,
    Redo,
    RedoShift,
    SmartCleanup,
    CleanPaste,
    Today,
    Task,
    MoveUp,
    MoveDown,
    Copy,
    Paste,
    Cut,
    SelectAll,
    Tab(KeyCode),
}

impl FixedShortcut {
    pub const ALL: &'static [Self] = &[
        Self::Bold,
        Self::Italic,
        Self::Code,
        Self::WikiLink,
        Self::Undo,
        Self::Redo,
        Self::RedoShift,
        Self::SmartCleanup,
        Self::CleanPaste,
        Self::Today,
        Self::Task,
        Self::MoveUp,
        Self::MoveDown,
        Self::Copy,
        Self::Paste,
        Self::Cut,
        Self::SelectAll,
        Self::Tab(KeyCode::Num1),
        Self::Tab(KeyCode::Num2),
        Self::Tab(KeyCode::Num3),
        Self::Tab(KeyCode::Num4),
        Self::Tab(KeyCode::Num5),
        Self::Tab(KeyCode::Num6),
        Self::Tab(KeyCode::Num7),
        Self::Tab(KeyCode::Num8),
        Self::Tab(KeyCode::Num9),
    ];

    pub fn combo(self) -> KeyCombo {
        use KeyCode::*;
        let ctrl = |key| KeyCombo::new(true, false, false, key);
        let shifted = |key| KeyCombo::new(true, true, false, key);
        match self {
            Self::Bold => ctrl(B),
            Self::Italic => ctrl(I),
            Self::Code => ctrl(E),
            Self::WikiLink => ctrl(L),
            Self::Undo => ctrl(Z),
            Self::Redo => ctrl(Y),
            Self::RedoShift => shifted(Z),
            Self::SmartCleanup => shifted(M),
            Self::CleanPaste => shifted(V),
            Self::Today => shifted(D),
            Self::Task => shifted(L),
            Self::MoveUp => KeyCombo::new(false, false, true, ArrowUp),
            Self::MoveDown => KeyCombo::new(false, false, true, ArrowDown),
            Self::Copy => ctrl(C),
            Self::Paste => ctrl(V),
            Self::Cut => ctrl(X),
            Self::SelectAll => ctrl(A),
            Self::Tab(key) => ctrl(key),
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        let (ru, en) = match self {
            Self::Bold => ("Полужирный", "Bold"),
            Self::Italic => ("Курсив", "Italic"),
            Self::Code => ("Код", "Code"),
            Self::WikiLink => ("Вики-ссылка", "Wiki link"),
            Self::Undo => ("Отменить", "Undo"),
            Self::Redo | Self::RedoShift => ("Повторить", "Redo"),
            Self::SmartCleanup => ("Умная очистка", "Smart cleanup"),
            Self::CleanPaste => ("Вставка с очисткой HTML", "Clean HTML paste"),
            Self::Today => ("Вставить сегодняшнюю дату", "Insert today's date"),
            Self::Task => ("Список задач", "Task list"),
            Self::MoveUp => ("Переместить строку вверх", "Move line up"),
            Self::MoveDown => ("Переместить строку вниз", "Move line down"),
            Self::Copy => ("Копировать", "Copy"),
            Self::Paste => ("Вставить", "Paste"),
            Self::Cut => ("Вырезать", "Cut"),
            Self::SelectAll => ("Выделить всё", "Select all"),
            Self::Tab(_) => ("Перейти к вкладке", "Jump to tab"),
        };
        match lang {
            Lang::Ru => ru,
            Lang::En => en,
        }
    }
}

pub fn find_fixed_conflicts(
    cfg: &KeybindingsConfig,
) -> HashMap<ShortcutAction, Vec<FixedShortcut>> {
    let mut conflicts = HashMap::new();
    for &action in ShortcutAction::ALL {
        let combo = cfg.combo_for(action);
        for &fixed in FixedShortcut::ALL {
            if fixed.combo() == combo {
                conflicts.entry(action).or_insert_with(Vec::new).push(fixed);
            }
        }
    }
    conflicts
}

pub fn is_editor_reserved_combo(combo: KeyCombo) -> bool {
    use FixedShortcut::*;
    FixedShortcut::ALL.iter().any(|fixed| {
        !matches!(fixed, Copy | Paste | Cut | SelectAll | Tab(_)) && fixed.combo() == combo
    })
}

pub fn is_canvas_reserved_combo(combo: KeyCombo, has_selection: bool) -> bool {
    combo.ctrl
        && !combo.alt
        && (combo.key == KeyCode::Z
            || (!combo.shift
                && (matches!(combo.key, KeyCode::F | KeyCode::Y)
                    || (has_selection && combo.key == KeyCode::D))))
}

/// Captures a new key combination during Settings recording mode.
pub fn capture_pressed_combo(i: &egui::InputState) -> Option<KeyCombo> {
    if is_ime_composing(i) {
        return None;
    }
    for (idx, ev) in i.events.iter().enumerate() {
        if let egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } = ev
        {
            if effective_event_key(*key, *physical_key) == egui::Key::Escape
                || is_altgr_key_event(&i.events, idx, *modifiers)
            {
                continue;
            }
            let Some(code) = physical_key
                .and_then(KeyCode::from_egui)
                .or_else(|| KeyCode::from_egui(*key))
            else {
                continue;
            };
            let ctrl = modifiers.ctrl || modifiers.command;
            let shift = modifiers.shift;
            let alt = modifiers.alt;
            if ctrl || alt || code.is_function_key() {
                return Some(KeyCombo::new(ctrl, shift, alt, code));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(physical_key: Option<egui::Key>, modifiers: egui::Modifiers) -> egui::InputState {
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Q,
            physical_key,
            pressed: true,
            repeat: false,
            modifiers,
        });
        input
    }

    #[test]
    fn russian_positions_override_logical_keys() {
        use KeyCode::*;
        for key in [D, S, K, Comma, Period, Semicolon, OpenBracket, CloseBracket] {
            let mut input = press(Some(key.to_egui()), egui::Modifiers::CTRL);
            let combo = KeyCombo::new(true, false, false, key);
            assert!(combo.matches_input(&input));
            assert!(!KeyCombo::new(true, false, false, Q).matches_input(&input));
            assert_eq!(capture_pressed_combo(&input), Some(combo));
            assert!(combo.consume_input(&mut input));
            assert!(!combo.matches_input(&input));
        }
        let mut input = press(Some(egui::Key::Plus), egui::Modifiers::CTRL);
        input.events.push(input.events[0].clone());
        assert!(KeyCombo::new(true, false, false, Equals).consume_input(&mut input));
        assert_eq!(input.events.len(), 1);
    }

    #[test]
    fn altgr_and_active_preedit_preserve_input() {
        let combo = KeyCombo::new(true, false, true, KeyCode::Q);
        for text in ["@", "€", "ł"] {
            let mut input = press(None, egui::Modifiers::CTRL | egui::Modifiers::ALT);
            assert!(combo.matches_input(&input));
            input.events.push(egui::Event::Text(text.into()));
            assert!(!combo.matches_input(&input));
            assert!(!combo.consume_input(&mut input));
            assert_eq!(capture_pressed_combo(&input), None);
        }
        let combo = KeyCombo::new(true, false, false, KeyCode::Q);
        use egui::ImeEvent::*;
        for (ime, allowed) in [
            (
                Preedit {
                    text: "に".into(),
                    active_range_chars: None,
                },
                false,
            ),
            (
                Preedit {
                    text: String::new(),
                    active_range_chars: None,
                },
                true,
            ),
            (Commit("日".into()), true),
        ] {
            let mut input = press(None, egui::Modifiers::CTRL);
            input.events.push(egui::Event::Ime(ime));
            assert_eq!(combo.matches_input(&input), allowed);
            assert_eq!(capture_pressed_combo(&input), allowed.then_some(combo));
            assert_eq!(combo.consume_input(&mut input), allowed);
        }
    }

    #[test]
    #[allow(deprecated)]
    fn ime_composing_persists_across_frames_and_clears_after_commit_or_empty_preedit() {
        use egui::ImeEvent::*;
        let preedit = |text: &str| Preedit {
            text: text.into(),
            active_range_chars: None,
        };
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for end in [Commit("日".into()), preedit(""), Disabled] {
            let (active, prev) =
                update_ime_composing_state(false, &[egui::Event::Ime(preedit("に"))]);
            assert!(active && prev);
            let (active, prev) =
                update_ime_composing_state(prev, &[enter.clone(), egui::Event::Ime(end)]);
            assert!(active && !prev);
            assert_eq!(
                update_ime_composing_state(prev, std::slice::from_ref(&enter)),
                (false, false)
            );
        }
    }

    #[test]
    fn ime_context_tracks_composition_once_per_pass() {
        let ctx = egui::Context::default();
        let preedit = egui::ImeEvent::Preedit {
            text: "に".into(),
            active_range_chars: None,
        };
        for (events, expected) in [
            (vec![egui::Event::Ime(preedit)], true),
            (vec![], true),
            (
                vec![egui::Event::Ime(egui::ImeEvent::Commit("日".into()))],
                true,
            ),
            (vec![], false),
        ] {
            ctx.begin_pass(egui::RawInput {
                events,
                ..Default::default()
            });
            for _ in 0..2 {
                assert_eq!(is_ime_composing_ctx(&ctx), expected);
            }
            ctx.end_pass().textures_delta.clear();
        }
    }

    #[test]
    fn altgr_is_correlated_to_its_own_key_event_not_unrelated_text_in_same_frame() {
        let mods = egui::Modifiers::CTRL | egui::Modifiers::ALT;
        let mut input = press(Some(egui::Key::A), egui::Modifiers::NONE);
        input.events.push(egui::Event::Text("a".into()));
        input.events.extend(press(Some(egui::Key::S), mods).events);
        let save = KeyCombo::new(true, false, true, KeyCode::S);
        assert!(save.matches_input(&input));
        assert_eq!(capture_pressed_combo(&input), Some(save));
        for idx in [0, 1] {
            let mut input = press(None, mods);
            input.events.insert(idx, egui::Event::Text("@".into()));
            assert!(!KeyCombo::new(true, false, true, KeyCode::Q).matches_input(&input));
            assert_eq!(capture_pressed_combo(&input), None);
        }
    }

    #[test]
    fn fixed_conflicts_cover_editor_clipboard_and_tabs() {
        let mut cfg = KeybindingsConfig::default();
        for &fixed in FixedShortcut::ALL {
            cfg.set(ShortcutAction::NewItem, fixed.combo());
            assert_eq!(
                find_fixed_conflicts(&cfg)[&ShortcutAction::NewItem],
                vec![fixed]
            );
        }
    }

    #[test]
    fn default_keybindings_have_zero_conflicts() {
        let cfg = KeybindingsConfig::default();
        let conflicts = find_conflicts(&cfg);
        assert!(
            conflicts.is_empty(),
            "expected 0 conflicts, got: {conflicts:?}"
        );
    }

    #[test]
    fn find_conflicts_detects_two_and_three_way_collisions() {
        let mut cfg = KeybindingsConfig::default();
        let combo = KeyCombo::new(true, false, false, KeyCode::K);
        cfg.set(ShortcutAction::CloseTab, combo);
        let two = find_conflicts(&cfg);
        assert_eq!(two.len(), 2);
        assert_eq!(
            two[&ShortcutAction::CommandPalette],
            vec![ShortcutAction::CloseTab]
        );
        assert_eq!(
            two[&ShortcutAction::CloseTab],
            vec![ShortcutAction::CommandPalette]
        );

        cfg.set(ShortcutAction::NewItem, combo);
        let three = find_conflicts(&cfg);
        assert_eq!(three.len(), 3);
        assert_eq!(three[&ShortcutAction::NewItem].len(), 2);
    }

    #[test]
    fn key_combo_formats_and_roundtrips_json() {
        let c1 = KeyCombo::new(true, true, false, KeyCode::E);
        if cfg!(target_os = "macos") {
            assert_eq!(c1.format_display(), "⌘+Shift+E");
        } else {
            assert_eq!(c1.format_display(), "Ctrl+Shift+E");
        }
        let c2 = KeyCombo::new(false, false, true, KeyCode::Num1);
        if cfg!(target_os = "macos") {
            assert_eq!(c2.format_display(), "⌥+1");
        } else {
            assert_eq!(c2.format_display(), "Alt+1");
        }
        assert_eq!(
            KeyCombo::new(false, false, false, KeyCode::F11).format_display(),
            "F11"
        );

        let mut cfg = KeybindingsConfig::default();
        cfg.set(ShortcutAction::CloseTab, c1);
        let json = serde_json::to_string(&cfg).unwrap();
        let decoded: KeybindingsConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, cfg);
        assert_eq!(decoded.combo_for(ShortcutAction::CloseTab), c1);
    }

    #[test]
    fn capture_pressed_combo_ignores_bare_shift_letter() {
        let mut shift_a = egui::InputState::default();
        shift_a.events = vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        }];
        shift_a.modifiers = egui::Modifiers::SHIFT;
        assert_eq!(capture_pressed_combo(&shift_a), None);

        let mut ctrl_shift_a = egui::InputState::default();
        ctrl_shift_a.events = vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
        }];
        ctrl_shift_a.modifiers = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        assert_eq!(
            capture_pressed_combo(&ctrl_shift_a),
            Some(KeyCombo::new(true, true, false, KeyCode::A))
        );
    }
}
