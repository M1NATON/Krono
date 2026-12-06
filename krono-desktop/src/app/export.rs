use super::KronoApp;
use crate::config::write_file_atomic;
use crate::i18n::Lang;
use crate::storage::vault::{full_vault_path, read_note};
use eframe::egui;
use krono_core::{
    export::export_note_to_html,
    note::NoteDocument,
    path::{is_encrypted_note, slugify_title},
};
use std::{fs, path::Path, sync::mpsc};

fn mime_for_image(path: &str) -> &'static str {
    let lower = path.to_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else {
        "image/png"
    }
}

fn resolve_vault_image_bytes(
    vault_dir: &Path,
    note_rel: Option<&str>,
    raw_img: &str,
) -> Option<(String, Vec<u8>)> {
    let clean = raw_img.trim().replace('\\', "/");
    if clean.starts_with("http://") || clean.starts_with("https://") || clean.starts_with("data:") {
        return None;
    }
    let mut candidates = vec![clean.clone()];
    if let Some(rel) = note_rel {
        if let Some((dir, _)) = rel.rsplit_once('/') {
            candidates.push(format!("{dir}/{clean}"));
        }
    }
    for cand in candidates {
        if let Ok(full) = full_vault_path(vault_dir, &cand) {
            if let Ok(bytes) = fs::read(&full) {
                return Some((mime_for_image(&cand).to_string(), bytes));
            }
        }
    }
    None
}

fn resolve_wikilink_in_notes(notes: &[(String, String)], target: &str) -> Option<String> {
    let q = target.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    notes
        .iter()
        .find(|(path, title)| {
            title.to_lowercase() == q
                || path.to_lowercase() == q
                || path
                    .strip_suffix(".md")
                    .is_some_and(|p| p.to_lowercase() == q)
                || Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|st| st.to_lowercase() == q)
        })
        .map(|(path, _)| path.clone())
}

fn resolve_transcluded_note_in_vault(
    vault_dir: &Path,
    notes: &[(String, String)],
    target: &str,
) -> Option<String> {
    let rel = resolve_wikilink_in_notes(notes, target)?;
    if is_encrypted_note(&rel) {
        return None;
    }
    read_note(vault_dir, &rel).ok().map(|(doc, _, _)| doc.body)
}

impl KronoApp {
    fn note_pairs_for_export(&self) -> Vec<(String, String)> {
        self.vault
            .notes
            .iter()
            .map(|n| (n.path.clone(), n.title.clone()))
            .collect()
    }

    fn spawn_export_job(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce() -> Option<Result<String, String>> + Send + 'static,
    ) {
        if self.pending_export.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx_bg = ctx.clone();
        if std::thread::Builder::new()
            .name("krono-export".into())
            .spawn(move || {
                if let Some(res) = job() {
                    let _ = tx.send(res);
                }
                ctx_bg.request_repaint();
            })
            .is_ok()
        {
            self.pending_export = Some(rx);
        }
    }

    pub(crate) fn export_current_note_html(&mut self, ctx: &egui::Context) {
        if self.note.selected_path.is_none() || self.is_current_note_locked() {
            return;
        }
        let lang = self.config.language;
        let title = self.note.current_doc.frontmatter.title.clone();
        let body = self.note.current_doc.body.clone();
        let slug = slugify_title(&title);
        let vault_dir = self.config.vault_dir.clone();
        let cur_rel = self.note.selected_path.clone();
        let note_pairs = self.note_pairs_for_export();

        self.spawn_export_job(ctx, move || {
            let dest = rfd::FileDialog::new()
                .set_file_name(format!("{slug}.html"))
                .add_filter("HTML", &["html", "htm"])
                .save_file()?;
            let html = export_note_to_html(
                &title,
                &body,
                |target| resolve_transcluded_note_in_vault(&vault_dir, &note_pairs, target),
                |img| resolve_vault_image_bytes(&vault_dir, cur_rel.as_deref(), img),
            );
            Some(
                write_file_atomic(&dest, html.as_bytes()).map(|()| match lang {
                    Lang::Ru => format!("HTML сохранён: {}", dest.display()),
                    Lang::En => format!("HTML exported: {}", dest.display()),
                }),
            )
        });
    }

    pub(crate) fn export_current_note_pdf(&mut self, ctx: &egui::Context) {
        if self.note.selected_path.is_none() || self.is_current_note_locked() {
            return;
        }
        let lang = self.config.language;
        let title = self.note.current_doc.frontmatter.title.clone();
        let body = self.note.current_doc.body.clone();
        let slug = slugify_title(&title);
        let vault_dir = self.config.vault_dir.clone();
        let cur_rel = self.note.selected_path.clone();
        let note_pairs = self.note_pairs_for_export();

        self.spawn_export_job(ctx, move || {
            let dest = rfd::FileDialog::new()
                .set_file_name(format!("{slug}.pdf"))
                .add_filter("PDF", &["pdf"])
                .save_file()?;
            let res = crate::export_pdf::render_markdown_to_pdf_bytes(
                &title,
                &body,
                |target| resolve_transcluded_note_in_vault(&vault_dir, &note_pairs, target),
                |img| {
                    resolve_vault_image_bytes(&vault_dir, cur_rel.as_deref(), img).map(|(_, b)| b)
                },
            );
            Some(
                res.and_then(|bytes| write_file_atomic(&dest, &bytes))
                    .map(|()| match lang {
                        Lang::Ru => format!("PDF сохранён: {}", dest.display()),
                        Lang::En => format!("PDF exported: {}", dest.display()),
                    }),
            )
        });
    }

    /// The note as it should be exported: the in-memory buffer when it is the open note, the
    /// file on disk otherwise.
    fn export_source_doc(&self, rel_path: &str) -> Option<NoteDocument> {
        if is_encrypted_note(rel_path) {
            return None;
        }
        if self.note.selected_path.as_deref() == Some(rel_path) && !self.is_current_note_locked() {
            return Some(self.note.current_doc.clone());
        }
        read_note(&self.config.vault_dir, rel_path)
            .ok()
            .map(|(doc, _, _)| doc)
    }

    pub(crate) fn export_note_markdown(&mut self, ctx: &egui::Context, rel_path: &str) {
        let lang = self.config.language;
        let Some(doc) = self.export_source_doc(rel_path) else {
            return;
        };
        let slug = slugify_title(&doc.frontmatter.title);
        self.spawn_export_job(ctx, move || {
            let dest = rfd::FileDialog::new()
                .set_file_name(format!("{slug}.md"))
                .add_filter("Markdown", &["md"])
                .save_file()?;
            Some(
                write_file_atomic(&dest, doc.serialize().as_bytes()).map(|()| match lang {
                    Lang::Ru => format!("Markdown сохранён: {}", dest.display()),
                    Lang::En => format!("Markdown exported: {}", dest.display()),
                }),
            )
        });
    }

    pub(crate) fn export_note_pdf(&mut self, ctx: &egui::Context, rel_path: &str) {
        let lang = self.config.language;
        let Some(doc) = self.export_source_doc(rel_path) else {
            return;
        };
        let title = doc.frontmatter.title.clone();
        let body = doc.body;
        let slug = slugify_title(&title);
        let vault_dir = self.config.vault_dir.clone();
        let note_rel = Some(rel_path.to_string());
        let note_pairs = self.note_pairs_for_export();

        self.spawn_export_job(ctx, move || {
            let dest = rfd::FileDialog::new()
                .set_file_name(format!("{slug}.pdf"))
                .add_filter("PDF", &["pdf"])
                .save_file()?;
            let res = crate::export_pdf::render_markdown_to_pdf_bytes(
                &title,
                &body,
                |target| resolve_transcluded_note_in_vault(&vault_dir, &note_pairs, target),
                |img| {
                    resolve_vault_image_bytes(&vault_dir, note_rel.as_deref(), img).map(|(_, b)| b)
                },
            );
            Some(
                res.and_then(|bytes| write_file_atomic(&dest, &bytes))
                    .map(|()| match lang {
                        Lang::Ru => format!("PDF сохранён: {}", dest.display()),
                        Lang::En => format!("PDF exported: {}", dest.display()),
                    }),
            )
        });
    }
}
