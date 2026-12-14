use crate::i18n::Lang;
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreset {
    #[default]
    #[serde(alias = "Dark")]
    Graphite,
    ObsidianOled,
    Everforest,
    WarmEspresso,
    Chronos,
    NordicNight,
    MonochromeInk,
    #[serde(alias = "Light")]
    Paper,
    EditorialSand,
    NordicMist,
    SagePaper,
    AthenaMarble,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 12] = [
        Self::Graphite,
        Self::ObsidianOled,
        Self::Everforest,
        Self::WarmEspresso,
        Self::Chronos,
        Self::NordicNight,
        Self::MonochromeInk,
        Self::Paper,
        Self::EditorialSand,
        Self::NordicMist,
        Self::SagePaper,
        Self::AthenaMarble,
    ];

    pub fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Graphite
                | Self::ObsidianOled
                | Self::Everforest
                | Self::WarmEspresso
                | Self::Chronos
                | Self::NordicNight
                | Self::MonochromeInk
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgArtScope {
    EmptyOnly,
    #[default]
    Everywhere,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgArtPreset {
    None,
    #[default]
    Chronos,
    Astrolabe,
    Alexandria,
    Atlas,
    Herbarium,
    Mountains,
    Nightsky,
    Custom,
}

impl BgArtPreset {
    pub const GALLERY: [BgArtPreset; 8] = [
        Self::None,
        Self::Chronos,
        Self::Astrolabe,
        Self::Alexandria,
        Self::Atlas,
        Self::Herbarium,
        Self::Mountains,
        Self::Nightsky,
    ];

    pub fn is_active(self) -> bool {
        self != Self::None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BgArtFit {
    #[default]
    Cover,
    Contain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BgArtSettings {
    pub enabled: bool,
    pub preset: BgArtPreset,
    pub scope: BgArtScope,
    pub opacity: f32,
    pub blur_enabled: bool,
    pub blur_radius: f32,
    pub glass_ui: bool,
    pub surface_style: SurfaceStyle,
    pub custom_path: Option<String>,
    pub custom_blur: f32,
    pub custom_fit: BgArtFit,
    pub custom_tint: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceStyle {
    #[default]
    LiquidGlass,
    MatteEditorial,
    Ink,
    WarmPaper,
}

impl SurfaceStyle {
    pub const ALL: [Self; 4] = [
        Self::LiquidGlass,
        Self::MatteEditorial,
        Self::Ink,
        Self::WarmPaper,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditorModeSwitcherStyle {
    #[default]
    CompactDropdown,
    IconOnly,
    FullLabels,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditorToolbarMode {
    #[default]
    FloatingOnSelection,
    QuietStatic,
    Hidden,
}

impl Default for BgArtSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            preset: BgArtPreset::Chronos,
            scope: BgArtScope::Everywhere,
            opacity: default_bg_art_opacity(),
            blur_enabled: false,
            blur_radius: default_bg_art_blur_radius(),
            glass_ui: true,
            surface_style: SurfaceStyle::LiquidGlass,
            custom_path: None,
            custom_blur: 0.0,
            custom_fit: BgArtFit::Cover,
            custom_tint: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentPreset {
    #[default]
    SteelBlue,
    Sage,
    Amber,
    Terracotta,
    GraphiteMono,
    WarmIvory,
    AntiqueBronze,
    SlateBlue,
    WarmClay,
}

impl AccentPreset {
    pub const ALL: [AccentPreset; 9] = [
        Self::SteelBlue,
        Self::Sage,
        Self::Amber,
        Self::Terracotta,
        Self::GraphiteMono,
        Self::WarmIvory,
        Self::AntiqueBronze,
        Self::SlateBlue,
        Self::WarmClay,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditorWidth {
    Compact,
    #[default]
    Normal,
    Wide,
}

impl EditorWidth {
    pub fn max_px(self) -> f32 {
        match self {
            Self::Compact => 640.0,
            Self::Normal => 720.0,
            Self::Wide => 860.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlashTrigger {
    #[default]
    Slash,
    Backslash,
}

impl SlashTrigger {
    pub fn as_char(self) -> char {
        match self {
            Self::Slash => '/',
            Self::Backslash => '\\',
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameRateMode {
    #[default]
    AutoVsync,
    Hz144,
    Hz240,
    Uncapped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupMode {
    #[default]
    EmptyScreen,
    RestoreTabs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSlashSnippet {
    pub trigger: String,
    pub label: String,
    pub content: String,
}

pub const STUDY_LANGUAGE_PRESETS: &[(&str, &str, &str)] = &[
    ("English", "Английский", "English"),
    ("Spanish", "Испанский", "Spanish"),
    ("German", "Немецкий", "German"),
    ("French", "Французский", "French"),
    ("Japanese", "Японский", "Japanese"),
    ("Armenian", "Армянский", "Armenian"),
];

fn default_study_language() -> String {
    "English".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub vault_dir: PathBuf,
    pub language: Lang,
    pub theme: ThemePreset,
    pub last_dark_theme: ThemePreset,
    pub last_light_theme: ThemePreset,
    pub accent: AccentPreset,
    pub editor_font_size: f32,
    pub heading_serif: bool,
    pub editor_width: EditorWidth,
    pub show_editor_footer: bool,
    #[serde(default = "default_true")]
    pub auto_save_enabled: bool,
    pub md_slash_menu: bool,
    pub md_wikilink_autocomplete: bool,
    pub md_auto_lists: bool,
    pub md_auto_pairs: bool,
    #[serde(default = "default_true")]
    pub editor_spellcheck: bool,
    pub md_show_toolbar: bool,
    #[serde(default)]
    pub editor_toolbar_mode: Option<EditorToolbarMode>,
    #[serde(default)]
    pub editor_mode_switcher_style: EditorModeSwitcherStyle,
    #[serde(default)]
    pub surface_style: Option<SurfaceStyle>,
    #[serde(default = "default_true")]
    pub md_show_minimap: bool,
    pub md_slash_trigger: SlashTrigger,
    pub custom_slash_snippets: Vec<CustomSlashSnippet>,
    pub calendar_open: bool,
    pub auto_sync_interval_mins: u32,
    pub github_repo: String,
    pub github_branch: String,
    #[serde(default, skip_serializing, rename = "github_token")]
    pub legacy_github_token: String,
    pub auto_sync_on_start: bool,
    #[serde(default)]
    pub auto_sync_after_save: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_true")]
    pub include_prerelease_updates: bool,
    #[serde(default = "default_true")]
    pub task_notifications: bool,
    #[serde(default)]
    pub daily_template: String,
    pub sidebar_open: bool,
    pub inspector_open: bool,
    pub sidebar_width: f32,
    #[serde(default = "default_true")]
    pub show_sidebar_modules: bool,
    #[serde(default = "default_true")]
    pub show_module_media_library: bool,
    #[serde(default = "default_true")]
    pub show_module_english: bool,
    #[serde(default)]
    pub show_module_storyboard: bool,
    #[serde(default)]
    pub tmdb_language: String,
    #[serde(default = "default_study_language")]
    pub study_language: String,
    #[serde(default = "default_ui_zoom")]
    pub ui_zoom: f32,
    #[serde(default = "default_zen_word_goal")]
    pub zen_daily_word_goal: usize,
    #[serde(default)]
    pub pinned_folders: Vec<String>,
    #[serde(default)]
    pub folder_order: Vec<String>,
    #[serde(default)]
    pub pinned_tabs: Vec<String>,
    #[serde(default = "default_true")]
    pub custom_titlebar: bool,
    #[serde(default = "default_true")]
    pub nav_show_tasks: bool,
    #[serde(default = "default_true")]
    pub nav_show_table: bool,
    #[serde(default = "default_true")]
    pub nav_show_board: bool,
    #[serde(default = "default_true")]
    pub nav_show_graph: bool,
    #[serde(default = "default_true")]
    pub nav_show_overview: bool,
    #[serde(default = "default_autolock_minutes")]
    pub vault_autolock_minutes: u32,
    #[serde(default)]
    pub sidebar_show_system_folders: bool,
    #[serde(default)]
    pub startup_mode: StartupMode,
    #[serde(default)]
    pub recent_history: Vec<String>,
    #[serde(default)]
    pub open_tab_keys: Vec<String>,
    #[serde(default)]
    pub last_active_tab_key: Option<String>,
    #[serde(default)]
    pub keybindings: crate::keybindings::KeybindingsConfig,
    #[serde(default = "default_true")]
    pub bg_art_enabled: bool,
    #[serde(default)]
    pub bg_art_preset: Option<BgArtPreset>,
    #[serde(default)]
    pub bg_art_custom_path: Option<String>,
    #[serde(default)]
    pub bg_art_custom_blur: f32,
    #[serde(default)]
    pub bg_art_custom_fit: BgArtFit,
    #[serde(default)]
    pub bg_art_custom_tint: bool,
    #[serde(default)]
    pub bg_art_scope: BgArtScope,
    #[serde(default = "default_bg_art_opacity")]
    pub bg_art_opacity: f32,
    #[serde(default)]
    pub bg_art_blur_enabled: bool,
    #[serde(default = "default_bg_art_blur_radius")]
    pub bg_art_blur_radius: f32,
    #[serde(default = "default_true")]
    pub glass_ui_enabled: bool,
    #[serde(default)]
    pub frame_rate_mode: FrameRateMode,
    #[serde(default)]
    pub show_fps_overlay: bool,
}

fn default_bg_art_opacity() -> f32 {
    0.28
}

fn default_bg_art_blur_radius() -> f32 {
    4.0
}

fn default_autolock_minutes() -> u32 {
    10
}

fn default_ui_zoom() -> f32 {
    1.0
}

fn default_zen_word_goal() -> usize {
    500
}

impl AppConfig {
    pub fn clamp_ui_zoom(z: f32) -> f32 {
        ((z.clamp(0.75, 1.50) * 100.0).round()) / 100.0
    }

    pub fn effective_bg_art_preset(&self) -> BgArtPreset {
        self.bg_art_preset.unwrap_or(if self.bg_art_enabled {
            BgArtPreset::Chronos
        } else {
            BgArtPreset::None
        })
    }

    pub fn set_bg_art_preset(&mut self, preset: BgArtPreset) {
        self.bg_art_preset = Some(preset);
        self.bg_art_enabled = preset.is_active();
    }

    pub fn effective_surface_style(&self) -> SurfaceStyle {
        self.surface_style.unwrap_or(if self.glass_ui_enabled {
            SurfaceStyle::LiquidGlass
        } else {
            SurfaceStyle::MatteEditorial
        })
    }

    pub fn set_surface_style(&mut self, style: SurfaceStyle) {
        self.surface_style = Some(style);
        self.glass_ui_enabled = style == SurfaceStyle::LiquidGlass;
    }

    pub fn effective_editor_toolbar_mode(&self) -> EditorToolbarMode {
        self.editor_toolbar_mode.unwrap_or(if self.md_show_toolbar {
            EditorToolbarMode::FloatingOnSelection
        } else {
            EditorToolbarMode::Hidden
        })
    }

    pub fn set_editor_toolbar_mode(&mut self, mode: EditorToolbarMode) {
        self.editor_toolbar_mode = Some(mode);
        self.md_show_toolbar = mode != EditorToolbarMode::Hidden;
    }

    pub fn bg_art_settings(&self) -> BgArtSettings {
        let preset = self.effective_bg_art_preset();
        BgArtSettings {
            enabled: preset.is_active(),
            preset,
            scope: self.bg_art_scope,
            opacity: self.bg_art_opacity.clamp(0.05, 1.00),
            blur_enabled: self.bg_art_blur_enabled,
            blur_radius: self.bg_art_blur_radius.clamp(0.0, 14.0),
            glass_ui: self.effective_surface_style() == SurfaceStyle::LiquidGlass,
            surface_style: self.effective_surface_style(),
            custom_path: self.bg_art_custom_path.clone(),
            custom_blur: self.bg_art_custom_blur.clamp(0.0, 20.0),
            custom_fit: self.bg_art_custom_fit,
            custom_tint: self.bg_art_custom_tint,
        }
    }

    pub fn effective_tmdb_language(&self) -> &'static str {
        match self.tmdb_language.trim() {
            "ru-RU" => "ru-RU",
            "en-US" => "en-US",
            _ => match self.language {
                Lang::Ru => "ru-RU",
                Lang::En => "en-US",
            },
        }
    }

    pub fn effective_study_language(&self) -> &str {
        let t = self.study_language.trim();
        if t.is_empty() {
            "English"
        } else {
            t
        }
    }

    pub fn localized_study_language(&self) -> String {
        let cur = self.effective_study_language();
        if let Some((_, ru, en)) = STUDY_LANGUAGE_PRESETS.iter().find(|(id, ru, en)| {
            id.eq_ignore_ascii_case(cur)
                || ru.eq_ignore_ascii_case(cur)
                || en.eq_ignore_ascii_case(cur)
        }) {
            return match self.language {
                Lang::Ru => (*ru).to_string(),
                Lang::En => (*en).to_string(),
            };
        }
        cur.to_string()
    }
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vault_dir: default_vault_dir(),
            language: Lang::Ru,
            theme: ThemePreset::Graphite,
            last_dark_theme: ThemePreset::Graphite,
            last_light_theme: ThemePreset::Paper,
            accent: AccentPreset::SteelBlue,
            editor_font_size: 15.0,
            heading_serif: true,
            editor_width: EditorWidth::Normal,
            show_editor_footer: true,
            auto_save_enabled: true,
            md_slash_menu: true,
            md_wikilink_autocomplete: true,
            md_auto_lists: true,
            md_auto_pairs: true,
            editor_spellcheck: true,
            md_show_toolbar: true,
            editor_toolbar_mode: Some(EditorToolbarMode::FloatingOnSelection),
            editor_mode_switcher_style: EditorModeSwitcherStyle::CompactDropdown,
            surface_style: Some(SurfaceStyle::LiquidGlass),
            md_show_minimap: true,
            md_slash_trigger: SlashTrigger::Slash,
            custom_slash_snippets: Vec::new(),
            calendar_open: false,
            auto_sync_interval_mins: 0,
            github_repo: String::new(),
            github_branch: "main".to_string(),
            legacy_github_token: String::new(),
            auto_sync_on_start: false,
            auto_sync_after_save: false,
            auto_check_updates: true,
            include_prerelease_updates: true,
            task_notifications: true,
            daily_template: String::new(),
            sidebar_open: true,
            inspector_open: false,
            sidebar_width: 244.0,
            show_sidebar_modules: true,
            show_module_media_library: true,
            show_module_english: true,
            show_module_storyboard: false,
            tmdb_language: String::new(),
            study_language: default_study_language(),
            ui_zoom: default_ui_zoom(),
            zen_daily_word_goal: default_zen_word_goal(),
            pinned_folders: Vec::new(),
            folder_order: Vec::new(),
            pinned_tabs: Vec::new(),
            custom_titlebar: true,
            nav_show_tasks: true,
            nav_show_table: true,
            nav_show_board: true,
            nav_show_graph: true,
            nav_show_overview: true,
            vault_autolock_minutes: default_autolock_minutes(),
            sidebar_show_system_folders: false,
            startup_mode: StartupMode::EmptyScreen,
            recent_history: Vec::new(),
            open_tab_keys: Vec::new(),
            last_active_tab_key: None,
            keybindings: crate::keybindings::KeybindingsConfig::default(),
            bg_art_enabled: true,
            bg_art_preset: Some(BgArtPreset::Chronos),
            bg_art_custom_path: None,
            bg_art_custom_blur: 0.0,
            bg_art_custom_fit: BgArtFit::Cover,
            bg_art_custom_tint: false,
            bg_art_scope: BgArtScope::Everywhere,
            bg_art_opacity: default_bg_art_opacity(),
            bg_art_blur_enabled: false,
            bg_art_blur_radius: default_bg_art_blur_radius(),
            glass_ui_enabled: true,
            frame_rate_mode: FrameRateMode::AutoVsync,
            show_fps_overlay: false,
        }
    }
}

pub fn default_documents_vault_dir() -> PathBuf {
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(docs) = user_dirs.document_dir() {
            return docs.join("Krono");
        }
    }
    if let Some(proj) = ProjectDirs::from("io", "krono", "Krono") {
        return proj.data_local_dir().join("vault");
    }
    PathBuf::from("./krono_vault")
}

pub fn default_vault_dir() -> PathBuf {
    let cwd_vault = PathBuf::from("./krono_vault");
    if cwd_vault.is_dir() {
        return cwd_vault.canonicalize().unwrap_or(cwd_vault);
    }
    default_documents_vault_dir()
}

pub fn config_file_path() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("krono_test_config_{}.json", std::process::id()))
    }
    #[cfg(not(test))]
    {
        if let Some(proj) = ProjectDirs::from("io", "krono", "Krono") {
            return proj.config_dir().join("config.json");
        }
        PathBuf::from("./krono_config.json")
    }
}

pub fn crash_log_path() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("io", "krono", "Krono") {
        return proj.config_dir().join("crash.log");
    }
    PathBuf::from("./krono_crash.log")
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_with_existed().0
    }

    pub fn load_with_existed() -> (Self, bool) {
        Self::load_from_path(&config_file_path())
    }

    pub(crate) fn load_from_path(path: &Path) -> (Self, bool) {
        if let Ok(raw) = fs::read_to_string(path) {
            match serde_json::from_str::<AppConfig>(&raw) {
                Ok(mut cfg) => {
                    let style = cfg.effective_surface_style();
                    cfg.set_surface_style(style);
                    let tb = cfg.effective_editor_toolbar_mode();
                    cfg.set_editor_toolbar_mode(tb);
                    if cfg.github_branch.trim().is_empty() {
                        cfg.github_branch = "main".to_string();
                    }
                    cfg.sidebar_width = cfg.sidebar_width.clamp(150.0, 380.0);
                    cfg.editor_font_size = cfg.editor_font_size.clamp(14.0, 18.0);
                    cfg.bg_art_opacity = cfg.bg_art_opacity.clamp(0.05, 1.00);
                    cfg.bg_art_blur_radius = cfg.bg_art_blur_radius.clamp(0.0, 14.0);
                    cfg.bg_art_custom_blur = cfg.bg_art_custom_blur.clamp(0.0, 20.0);
                    let preset = cfg.effective_bg_art_preset();
                    cfg.set_bg_art_preset(preset);
                    if !cfg.last_dark_theme.is_dark() {
                        cfg.last_dark_theme = ThemePreset::Graphite;
                    }
                    if cfg.last_light_theme.is_dark() {
                        cfg.last_light_theme = ThemePreset::Paper;
                    }
                    if cfg.theme.is_dark() {
                        cfg.last_dark_theme = cfg.theme;
                    } else {
                        cfg.last_light_theme = cfg.theme;
                    }
                    if !matches!(cfg.auto_sync_interval_mins, 0 | 5 | 15) {
                        cfg.auto_sync_interval_mins = 0;
                    }
                    return (cfg, true);
                }
                Err(_) => {
                    let bak_path = path.with_extension("json.bak");
                    let _ = fs::write(&bak_path, &raw);
                }
            }
        }
        (Self::default(), false)
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
        }
        let preset = self.effective_bg_art_preset();
        let json = if self.bg_art_preset.is_none() || self.bg_art_enabled != preset.is_active() {
            let mut normalized = self.clone();
            normalized.set_bg_art_preset(preset);
            serde_json::to_string_pretty(&normalized).map_err(|e| e.to_string())?
        } else {
            serde_json::to_string_pretty(self).map_err(|e| e.to_string())?
        };
        write_file_atomic(&path, json.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn select_theme(&mut self, preset: ThemePreset) {
        self.theme = preset;
        if preset.is_dark() {
            self.last_dark_theme = preset;
        } else {
            self.last_light_theme = preset;
        }
    }

    pub fn toggle_theme_polarity(&mut self) {
        if self.theme.is_dark() {
            let next = if !self.last_light_theme.is_dark() {
                self.last_light_theme
            } else {
                ThemePreset::Paper
            };
            self.theme = next;
        } else {
            let next = if self.last_dark_theme.is_dark() {
                self.last_dark_theme
            } else {
                ThemePreset::Graphite
            };
            self.theme = next;
        }
    }

    pub fn is_github_configured(&self, has_token: bool) -> bool {
        normalize_github_repo(&self.github_repo).is_some()
            && has_token
            && !self.github_branch.trim().is_empty()
    }
}

pub fn open_in_file_manager(path: &Path) -> Result<(), String> {
    if !path.exists() {
        fs::create_dir_all(path).map_err(|e| format!("create dir: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    let res = Command::new("explorer").arg(path).spawn();

    #[cfg(target_os = "macos")]
    let res = Command::new("open").arg(path).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let res = Command::new("xdg-open").arg(path).spawn();

    res.map(|_| ())
        .map_err(|e| format!("open folder failed: {e}"))
}

pub fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create parent dir: {e}"))?;
        }
    }

    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_name = format!(".{file_name}.{pid}.{seq}.krono.tmp");
    let tmp = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp file: {e}"));
    }

    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(target) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }

    if let Err(e) = replace_file_atomic(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename temp file: {e}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let mut src_w: Vec<u16> = tmp.as_os_str().encode_wide().collect();
    let mut dst_w: Vec<u16> = target.as_os_str().encode_wide().collect();
    if src_w.contains(&0) || dst_w.contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains interior NUL",
        ));
    }
    src_w.push(0);
    dst_w.push(0);

    const MAX_ATTEMPTS: u32 = 12;
    for attempt in 0..MAX_ATTEMPTS {
        // SAFETY: Both pointers refer to valid, NUL-terminated UTF-16 buffers with
        // no interior NULs that stay alive for the duration of `MoveFileExW`, and
        // Win32 `MoveFileExW` does not retain either pointer after returning.
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        let retryable = err.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(err.raw_os_error(), Some(5 | 32));
        if retryable && attempt + 1 < MAX_ATTEMPTS {
            let backoff_ms = 5 * (attempt + 1).min(5) as u64;
            std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
            continue;
        }
        return Err(err);
    }
    Err(std::io::Error::other("MoveFileExW retry exhausted"))
}

#[cfg(not(target_os = "windows"))]
fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(tmp, target)
}

/// Accepts `"owner/repo"` or `"https://github.com/owner/repo(.git)"`.
pub fn normalize_github_repo(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("git@github.com:"))
        .unwrap_or(trimmed);
    let stripped = stripped.strip_suffix(".git").unwrap_or(stripped);
    let mut parts = stripped.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return None;
    }
    if owner.contains(' ') || repo.contains(' ') {
        return None;
    }
    Some((owner.to_string(), repo.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_and_editor_preferences_roundtrip() {
        use EditorModeSwitcherStyle::*;
        use EditorToolbarMode::*;
        let mut cfg = AppConfig::default();
        assert!(!cfg.sidebar_show_system_folders);
        assert_eq!(cfg.editor_mode_switcher_style, CompactDropdown);
        cfg.accent = AccentPreset::WarmIvory;
        for surface in SurfaceStyle::ALL {
            cfg.set_surface_style(surface);
            for mode in [FloatingOnSelection, QuietStatic, Hidden] {
                cfg.set_editor_toolbar_mode(mode);
                for switcher in [CompactDropdown, IconOnly, FullLabels] {
                    cfg.editor_mode_switcher_style = switcher;
                    let copy: AppConfig =
                        serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
                    assert_eq!(copy.surface_style, Some(surface));
                    assert_eq!(copy.bg_art_settings().surface_style, surface);
                    assert_eq!(copy.glass_ui_enabled, surface == SurfaceStyle::LiquidGlass);
                    assert_eq!(copy.editor_toolbar_mode, Some(mode));
                    assert_eq!(copy.md_show_toolbar, mode != Hidden);
                    assert_eq!(copy.editor_mode_switcher_style, switcher);
                    assert_eq!(copy.accent, AccentPreset::WarmIvory);
                }
            }
        }
    }

    #[test]
    fn migrate_legacy_surface_and_toolbar() {
        let path =
            std::env::temp_dir().join(format!("krono_legacy_ui_{}.json", std::process::id()));
        for enabled in [false, true] {
            std::fs::write(
                &path,
                serde_json::json!({"glass_ui_enabled": enabled, "md_show_toolbar": enabled})
                    .to_string(),
            )
            .unwrap();
            let (cfg, existed) = AppConfig::load_from_path(&path);
            assert!(existed && !cfg.sidebar_show_system_folders);
            assert_eq!(
                cfg.surface_style,
                Some(if enabled {
                    SurfaceStyle::LiquidGlass
                } else {
                    SurfaceStyle::MatteEditorial
                })
            );
            assert_eq!(
                cfg.editor_toolbar_mode,
                Some(if enabled {
                    EditorToolbarMode::FloatingOnSelection
                } else {
                    EditorToolbarMode::Hidden
                })
            );
            assert_eq!(
                cfg.editor_mode_switcher_style,
                EditorModeSwitcherStyle::CompactDropdown
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn normalizes_github_repo_formats() {
        assert_eq!(
            normalize_github_repo("alice/krono-vault"),
            Some(("alice".into(), "krono-vault".into()))
        );
        assert_eq!(
            normalize_github_repo("https://github.com/alice/krono-vault.git/"),
            Some(("alice".into(), "krono-vault".into()))
        );
        assert_eq!(normalize_github_repo("invalid"), None);
        assert_eq!(normalize_github_repo("a/b/c"), None);
    }

    #[test]
    fn migrates_legacy_dark_light_config() {
        let dark_cfg: AppConfig = serde_json::from_str(r#"{"theme":"Dark"}"#).unwrap();
        assert_eq!(dark_cfg.theme, ThemePreset::Graphite);

        let light_cfg: AppConfig = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert_eq!(light_cfg.theme, ThemePreset::Paper);
        assert!(light_cfg.md_slash_menu);
        assert!(light_cfg.md_wikilink_autocomplete);
        assert!(light_cfg.md_auto_lists);
        assert!(light_cfg.md_auto_pairs);
        assert!(light_cfg.md_show_toolbar);
        assert_eq!(light_cfg.md_slash_trigger, SlashTrigger::Slash);
        assert!(!light_cfg.calendar_open);
        assert!(light_cfg.custom_slash_snippets.is_empty());
    }

    #[test]
    fn never_serializes_github_token_in_plaintext() {
        let mut cfg: AppConfig = serde_json::from_str(
            r#"{"github_repo":"alice/krono","github_token":"ghp_legacy_secret"}"#,
        )
        .unwrap();
        assert_eq!(cfg.legacy_github_token, "ghp_legacy_secret");
        let serialized = serde_json::to_string(&cfg).unwrap();
        assert!(!serialized.contains("ghp_legacy_secret"));
        assert!(!serialized.contains("github_token"));
        cfg.legacy_github_token.clear();
        assert!(!cfg.is_github_configured(false));
        assert!(cfg.is_github_configured(true));
    }

    #[test]
    fn chronos_theme_and_bg_art_defaults_clamp() {
        assert!(ThemePreset::Chronos.is_dark());
        let mut cfg = AppConfig::default();
        assert!(cfg.bg_art_enabled);
        assert_eq!(cfg.bg_art_scope, BgArtScope::Everywhere);
        assert!(!cfg.bg_art_blur_enabled);
        assert!(cfg.glass_ui_enabled);
        cfg.bg_art_opacity = 5.0;
        cfg.bg_art_blur_radius = 99.0;
        let bg = cfg.bg_art_settings();
        assert!(bg.glass_ui);
        assert!((bg.opacity - 1.00).abs() < 1e-5);
        assert!((bg.blur_radius - 14.0).abs() < 1e-5);

        cfg.bg_art_opacity = 0.0;
        cfg.bg_art_blur_radius = -2.0;
        let bg_min = cfg.bg_art_settings();
        assert!((bg_min.opacity - 0.05).abs() < 1e-5);
        assert!((bg_min.blur_radius - 0.0).abs() < 1e-5);
    }

    #[test]
    fn storyboard_space_disabled_by_default() {
        let cfg = AppConfig::default();
        assert!(!cfg.show_module_storyboard);
        let legacy: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(!legacy.show_module_storyboard);
    }

    #[test]
    fn migrates_legacy_bg_art_enabled_to_chronos_or_none() {
        let enabled_cfg: AppConfig = serde_json::from_str(r#"{"bg_art_enabled": true}"#).unwrap();
        assert_eq!(enabled_cfg.effective_bg_art_preset(), BgArtPreset::Chronos);

        let disabled_cfg: AppConfig = serde_json::from_str(r#"{"bg_art_enabled": false}"#).unwrap();
        assert_eq!(disabled_cfg.effective_bg_art_preset(), BgArtPreset::None);

        let explicit_cfg: AppConfig =
            serde_json::from_str(r#"{"bg_art_enabled": false, "bg_art_preset": "astrolabe"}"#)
                .unwrap();
        assert_eq!(
            explicit_cfg.effective_bg_art_preset(),
            BgArtPreset::Astrolabe
        );
    }

    #[test]
    fn vault_ui_state_roundtrip_and_missing_defaults() {
        let dir = std::env::temp_dir().join(format!("krono_ui_state_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert_eq!(VaultUiState::load(&dir), VaultUiState::default());

        let mut st = VaultUiState::default();
        st.sidebar.active_tags = vec!["krono".into(), "работа".into()];
        st.sidebar.tag_mode = crate::ui::TagFilterMode::All;
        st.table.filter_query = "задача".into();
        st.table.status_filter = Some("in_progress".into());
        st.board_sort = crate::ui::BoardSort::TitleAsc;
        st.collections.insert(
            "projects/roadmap.board.json".into(),
            CollectionFilterState {
                active_view: Some(krono_core::collection::CollectionViewKind::Table),
                filter_query: "релиз".into(),
                date_filter: krono_core::collection::DateFilterPreset::Next7Days,
                tag_filter: Some("v0.3".into()),
                select_filter: Some(("status".into(), "doing".into())),
                min_number_filter: Some(("score".into(), 5)),
                genre_filter: None,
                media_category_filter: Some("movie".into()),
                active_saved_view_id: Some("sv-1".into()),
                sort: Some(("title".into(), true)),
            },
        );

        st.save(&dir).unwrap();
        let loaded = VaultUiState::load(&dir);
        assert_eq!(loaded, st);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_file_atomic_creates_replaces_and_cleans_temp() {
        let dir = std::env::temp_dir().join(format!("krono_atomic_write_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let target = dir.join("note.md");
        write_file_atomic(&target, b"v1").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"v1");

        write_file_atomic(&target, b"v2-updated").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"v2-updated");

        let blocker_dir = dir.join("dir_target");
        std::fs::create_dir_all(&blocker_dir).unwrap();
        assert!(write_file_atomic(&blocker_dir, b"fail").is_err());

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".krono.tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_from_path_backs_up_corrupt_config_json() {
        let dir = std::env::temp_dir().join(format!("krono_cfg_bak_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");
        std::fs::write(&cfg_path, "{ broken").unwrap();

        let (_cfg, existed) = AppConfig::load_from_path(&cfg_path);
        assert!(!existed);
        let bak = std::fs::read_to_string(dir.join("config.json.bak"))
            .expect("corrupt config.json must be backed up to config.json.bak");
        assert_eq!(bak, "{ broken");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CollectionFilterState {
    pub active_view: Option<krono_core::collection::CollectionViewKind>,
    pub filter_query: String,
    pub date_filter: krono_core::collection::DateFilterPreset,
    pub tag_filter: Option<String>,
    pub select_filter: Option<(String, String)>,
    pub min_number_filter: Option<(String, i32)>,
    pub genre_filter: Option<String>,
    pub media_category_filter: Option<String>,
    pub active_saved_view_id: Option<String>,
    pub sort: Option<(String, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarFilterState {
    pub pages_filter: crate::ui::PagesKindFilter,
    pub pages_sort: crate::ui::PagesSortOrder,
    pub tree_tab: crate::ui::SidebarTreeTab,
    pub active_tags: Vec<String>,
    pub tag_mode: crate::ui::TagFilterMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableFilterState {
    pub filter_query: String,
    pub status_filter: Option<String>,
    pub sort: crate::ui::TableSort,
}

impl Default for TableFilterState {
    fn default() -> Self {
        Self {
            filter_query: String::new(),
            status_filter: None,
            sort: crate::ui::TableSort::ModifiedDesc,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultUiState {
    pub collections: std::collections::BTreeMap<String, CollectionFilterState>,
    pub sidebar: SidebarFilterState,
    pub table: TableFilterState,
    pub board_sort: crate::ui::BoardSort,
}

impl VaultUiState {
    fn state_path(vault_dir: &Path) -> PathBuf {
        vault_dir.join(".krono").join("ui_state.json")
    }

    pub fn load(vault_dir: &Path) -> Self {
        let path = Self::state_path(vault_dir);
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, vault_dir: &Path) -> Result<(), String> {
        let path = Self::state_path(vault_dir);
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize ui_state: {e}"))?;
        write_file_atomic(&path, json.as_bytes())
    }
}
