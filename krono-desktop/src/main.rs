#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use app::KronoApp;
use eframe::egui;
use std::io::Write;

mod app;
mod cli;
mod config;
mod export_pdf;
mod i18n;
mod keybindings;
mod notifications;
#[cfg(test)]
mod perf_probe;
#[cfg(debug_assertions)]
mod shot_runner;
mod spellcheck;
mod storage;
mod sync;
mod tray;
mod ui;

fn append_crash_log(kind: &str, details: &str) {
    const MAX_CRASH_LOG_BYTES: u64 = 1024 * 1024;
    let path = config::crash_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_CRASH_LOG_BYTES) {
        let rotated = path.with_extension("log.1");
        let _ = std::fs::remove_file(&rotated);
        let _ = std::fs::rename(&path, &rotated);
    }
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(&path) {
        let _ = writeln!(f, "[{ts}] {kind}: {details}");
    }
}

fn main() -> eframe::Result<()> {
    if let Some(exit_code) = cli::try_handle_cli() {
        std::process::exit(exit_code);
    }

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "unknown panic payload".to_string()
        };
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let bt = std::backtrace::Backtrace::force_capture();
        append_crash_log("PANIC", &format!("{msg} at {loc}\n{bt}"));
        prev_hook(info);
    }));

    let initial_cfg = config::AppConfig::load();
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([360.0, 560.0])
            .with_decorations(!initial_cfg.custom_titlebar)
            .with_icon(ui::icons::build_window_icon())
            .with_title("Krono"),
        ..Default::default()
    };
    options.glow_options.vsync = matches!(
        initial_cfg.frame_rate_mode,
        config::FrameRateMode::AutoVsync
    );

    let res = eframe::run_native(
        "Krono",
        options,
        Box::new(|cc| Ok(Box::new(KronoApp::new(cc).map_err(std::io::Error::other)?))),
    );
    if let Err(ref err) = res {
        append_crash_log("EFRAME_ERROR", &format!("{err:?}"));
    }
    res
}
