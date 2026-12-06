use crate::config::AppConfig;
use crate::storage::index::VaultIndex;
use crate::storage::vault::{create_daily_note_with_template, read_note, save_note};
use chrono::{Datelike, Local};
use krono_core::capture::{append_timestamped_entry, parse_cli_args, CliCommand};
use krono_core::daily::{daily_legacy_rel_path, daily_note_rel_path, SimpleDate};

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    // SAFETY: `AttachConsole` is a thread-safe Win32 FFI call taking only a
    // constant process ID (`ATTACH_PARENT_PROCESS`) and no pointers; failing
    // when launched without a parent console is harmless and ignored.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_parent_console() {}

fn today_local_cli() -> SimpleDate {
    let now = Local::now().date_naive();
    SimpleDate::from_ymd(now.year(), now.month(), now.day()).unwrap_or(SimpleDate {
        year: 2026,
        month: 1,
        day: 1,
    })
}

pub fn try_handle_cli() -> Option<i32> {
    match parse_cli_args(std::env::args().skip(1)) {
        Ok(CliCommand::None) => None,
        Ok(CliCommand::Help) => {
            attach_parent_console();
            println!("Krono CLI");
            println!("  krono add \"<text>\"   Append a timestamped entry to today's daily note");
            println!("  krono --help         Show this help message");
            Some(0)
        }
        Err(err) => {
            attach_parent_console();
            eprintln!("krono: {err}");
            eprintln!("Usage: krono add \"<text>\"");
            Some(1)
        }
        Ok(CliCommand::Add(text)) => {
            attach_parent_console();
            match run_add(&text) {
                Ok(rel_path) => {
                    println!("Added to {rel_path}");
                    Some(0)
                }
                Err(err) => {
                    eprintln!("krono add error: {err}");
                    Some(1)
                }
            }
        }
    }
}

fn run_add(text: &str) -> Result<String, String> {
    let config = AppConfig::load();
    let today = today_local_cli();
    run_add_in_vault(
        &config.vault_dir,
        today,
        config.language,
        &config.daily_template,
        text,
    )
}

fn run_add_in_vault(
    vault_dir: &std::path::Path,
    today: krono_core::daily::SimpleDate,
    language: crate::i18n::Lang,
    daily_template: &str,
    text: &str,
) -> Result<String, String> {
    let nested = daily_note_rel_path(today);
    let legacy = daily_legacy_rel_path(today);
    let nested_enc = format!("{nested}.enc");
    let legacy_enc = format!("{legacy}.enc");
    if vault_dir.join(&nested_enc).exists() || vault_dir.join(&legacy_enc).exists() {
        return Err(
            "Today's daily note is encrypted (.md.enc); unlock and edit it in the app.".to_string(),
        );
    }

    let (rel_path, mut doc) = if vault_dir.join(&nested).exists() {
        let (doc, _, _) = read_note(vault_dir, &nested)?;
        (nested, doc)
    } else if vault_dir.join(&legacy).exists() {
        let (doc, _, _) = read_note(vault_dir, &legacy)?;
        (legacy, doc)
    } else {
        let created =
            create_daily_note_with_template(vault_dir, today, language, Some(daily_template))?;
        (created.day_path, created.day_doc)
    };

    let hh_mm = Local::now().format("%H:%M").to_string();
    doc.body = append_timestamped_entry(&doc.body, &hh_mm, text);
    let (modified, size) = save_note(vault_dir, &rel_path, &doc)?;

    if let Ok(mut idx) = VaultIndex::open_for_vault(vault_dir) {
        let _ = idx.upsert_note(&rel_path, &doc, modified, size);
    }

    Ok(rel_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_add_refuses_to_create_plaintext_when_encrypted_daily_exists() {
        let dir = std::env::temp_dir().join(format!("krono_cli_enc_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let today = krono_core::daily::SimpleDate::from_ymd(2026, 12, 6).unwrap();
        let enc_rel = format!("{}.enc", daily_note_rel_path(today));
        let enc_full = dir.join(&enc_rel);
        std::fs::create_dir_all(enc_full.parent().unwrap()).unwrap();
        std::fs::write(&enc_full, b"KRN1...").unwrap();

        let err = run_add_in_vault(&dir, today, crate::i18n::Lang::En, "", "hello").unwrap_err();
        assert!(err.contains(".md.enc"), "{err}");
        assert!(!dir.join(daily_note_rel_path(today)).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
