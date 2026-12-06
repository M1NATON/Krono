use crate::i18n::{status_label, Lang};
use crate::storage::vault::read_note;
use crate::ui::components::{hairline_h, primary_button, secondary_button, tag_chip};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::markdown_preview::EmbeddedNoteData;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{NavTarget, NoteAction, ShellAction, UiAction};
use eframe::egui::{self, pos2, vec2, Align, CornerRadius, Layout, Margin, Rect, Sense, Stroke};
use krono_core::{
    note::NoteMeta,
    path::{is_encrypted_note, vault_file_stem},
};
use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, Instant},
};

const HOVER_DELAY_SECS: f64 = 0.45;
const CLOSE_GRACE_SECS: f64 = 0.18;
const MAX_PEEK_LINES: usize = 9;
const MAX_LINE_CHARS: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeekLineKind {
    Heading,
    Task(bool),
    Bullet,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeekLine {
    pub kind: PeekLineKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PeekContent {
    Encrypted,
    Plain {
        lines: Vec<PeekLine>,
        truncated: bool,
    },
}

#[derive(Clone)]
struct FrameHoverReport {
    target: String,
    anchor: Rect,
}

#[derive(Clone, Default)]
struct PeekUiState {
    pending_target: Option<String>,
    pending_anchor: Option<Rect>,
    hover_started_at: Option<Instant>,
    open_target: Option<String>,
    open_anchor: Option<Rect>,
    popover_rect: Option<Rect>,
    close_grace_started: Option<Instant>,
    cached_content: Option<(String, i64, PeekContent)>,
}

struct PeekNoteIndex {
    vault_revision: u64,
    notes_len: usize,
    exact: HashMap<String, usize>,
    suffix_md: HashMap<String, usize>,
    suffix_enc: HashMap<String, usize>,
    stem: HashMap<String, usize>,
    title: HashMap<String, usize>,
}

impl PeekNoteIndex {
    fn build(vault_revision: u64, notes: &[NoteMeta]) -> Self {
        let mut exact = HashMap::with_capacity(notes.len());
        let mut suffix_md = HashMap::new();
        let mut suffix_enc = HashMap::new();
        let mut stem = HashMap::with_capacity(notes.len());
        let mut title = HashMap::with_capacity(notes.len());
        for (idx, n) in notes.iter().enumerate() {
            let low = n.path.to_lowercase();
            exact.entry(low.clone()).or_insert(idx);
            if low.ends_with(".md") {
                if let Some((_, file_part)) = low.rsplit_once('/') {
                    suffix_md.entry(file_part.to_string()).or_insert(idx);
                }
            } else if low.ends_with(".md.enc") {
                if let Some((_, file_part)) = low.rsplit_once('/') {
                    suffix_enc.entry(file_part.to_string()).or_insert(idx);
                }
            }
            let st = vault_file_stem(&low).to_lowercase();
            stem.entry(st).or_insert(idx);
            let t = n.title.trim().to_lowercase();
            if !t.is_empty() {
                title.entry(t).or_insert(idx);
            }
        }
        Self {
            vault_revision,
            notes_len: notes.len(),
            exact,
            suffix_md,
            suffix_enc,
            stem,
            title,
        }
    }

    fn resolve<'a>(&self, target: &str, notes: &'a [NoteMeta]) -> Option<&'a NoteMeta> {
        let base = target
            .split('|')
            .next()
            .unwrap_or("")
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .replace('\\', "/")
            .to_lowercase();
        if base.is_empty() {
            return None;
        }
        let with_md = if base.ends_with(".md") || base.ends_with(".md.enc") {
            base.clone()
        } else {
            format!("{base}.md")
        };
        let with_enc = if base.ends_with(".md.enc") {
            base.clone()
        } else {
            format!("{}.md.enc", base.trim_end_matches(".md"))
        };
        let idx = self
            .exact
            .get(&base)
            .or_else(|| self.exact.get(&with_md))
            .or_else(|| self.exact.get(&with_enc))
            .copied()
            .or_else(|| {
                let st = vault_file_stem(&base).to_lowercase();
                let mut best: Option<usize> = None;
                for cand in [
                    self.suffix_md.get(&with_md).copied(),
                    self.suffix_enc.get(&with_enc).copied(),
                    self.stem.get(&st).copied(),
                    self.title.get(&st).copied(),
                ]
                .into_iter()
                .flatten()
                {
                    best = Some(best.map_or(cand, |b| b.min(cand)));
                }
                best
            })?;
        notes.get(idx)
    }
}

/// Extracts a `[[wikilink]]` target at `char_idx` (stripping `|alias` and `#heading`).
pub fn wikilink_at_char_index(text: &str, char_idx: usize) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let byte_pos = text
        .char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len());

    let before = &text[..byte_pos];
    let open_rel = before.rfind("[[")?;
    // Reject if a closing `]]` or newline sits between `[[` and cursor.
    let between_open_and_cursor = &before[open_rel + 2..];
    if between_open_and_cursor.contains("]]") || between_open_and_cursor.contains('\n') {
        return None;
    }

    let after_open = &text[open_rel + 2..];
    let close_rel = after_open.find("]]")?;
    let raw_inner = &after_open[..close_rel];
    if raw_inner.contains('\n') {
        return None;
    }

    let cleaned = raw_inner
        .split('|')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .trim();

    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

/// Resolves a wikilink target string to a matching `NoteMeta`.
pub fn resolve_peek_note_meta<'a>(target: &str, notes: &'a [NoteMeta]) -> Option<&'a NoteMeta> {
    let base = target
        .split('|')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .trim()
        .replace('\\', "/")
        .to_lowercase();
    if base.is_empty() {
        return None;
    }

    let with_md = if base.ends_with(".md") || base.ends_with(".md.enc") {
        base.clone()
    } else {
        format!("{base}.md")
    };
    let with_enc = if base.ends_with(".md.enc") {
        base.clone()
    } else {
        format!("{}.md.enc", base.trim_end_matches(".md"))
    };
    let stem = vault_file_stem(&base).to_lowercase();

    notes
        .iter()
        .find(|n| {
            let low = n.path.to_lowercase();
            low == base || low == with_md || low == with_enc
        })
        .or_else(|| {
            notes.iter().find(|n| {
                let low = n.path.to_lowercase();
                low.ends_with(&format!("/{with_md}"))
                    || low.ends_with(&format!("/{with_enc}"))
                    || vault_file_stem(&low).to_lowercase() == stem
                    || n.title.trim().to_lowercase() == stem
            })
        })
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}

/// Extracts up to `max_lines` formatted preview lines from markdown body.
pub fn extract_peek_preview_lines(body: &str, max_lines: usize) -> (Vec<PeekLine>, bool) {
    if max_lines == 0 {
        return (Vec::new(), !body.trim().is_empty());
    }
    let mut lines = Vec::with_capacity(max_lines.min(16));
    let mut truncated = false;

    for raw in body.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            continue;
        }
        if lines.len() >= max_lines {
            truncated = true;
            break;
        }

        let item = if let Some(rest) = trimmed.strip_prefix('#') {
            let text = rest.trim_start_matches('#').trim();
            if text.is_empty() {
                continue;
            }
            PeekLine {
                kind: PeekLineKind::Heading,
                text: truncate_chars(text, MAX_LINE_CHARS),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
            .or_else(|| trimmed.strip_prefix("* [x] "))
            .or_else(|| trimmed.strip_prefix("* [X] "))
        {
            PeekLine {
                kind: PeekLineKind::Task(true),
                text: truncate_chars(rest.trim(), MAX_LINE_CHARS),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
        {
            PeekLine {
                kind: PeekLineKind::Task(false),
                text: truncate_chars(rest.trim(), MAX_LINE_CHARS),
            }
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            PeekLine {
                kind: PeekLineKind::Bullet,
                text: truncate_chars(rest.trim(), MAX_LINE_CHARS),
            }
        } else {
            PeekLine {
                kind: PeekLineKind::Plain,
                text: truncate_chars(trimmed, MAX_LINE_CHARS),
            }
        };

        lines.push(item);
    }

    (lines, truncated)
}

fn load_peek_content(
    meta: &NoteMeta,
    vault_dir: &Path,
    cache: &mut HashMap<String, (i64, EmbeddedNoteData)>,
) -> PeekContent {
    if is_encrypted_note(&meta.path) {
        return PeekContent::Encrypted;
    }

    let key = meta.path.to_lowercase();
    let cached_body = if meta.modified > 0 {
        cache
            .get(&key)
            .filter(|(m, _)| *m == meta.modified)
            .map(|(_, d)| d.body.clone())
    } else {
        None
    };

    let body = if let Some(b) = cached_body {
        b
    } else if let Ok((doc, disk_mod, _)) = read_note(vault_dir, &meta.path) {
        let data = EmbeddedNoteData {
            path: meta.path.clone(),
            title: doc.frontmatter.title.clone(),
            body: doc.body.clone(),
        };
        cache.insert(key, (disk_mod, data));
        doc.body
    } else {
        meta.excerpt.clone()
    };

    let (lines, truncated) = extract_peek_preview_lines(&body, MAX_PEEK_LINES);
    PeekContent::Plain { lines, truncated }
}

fn frame_hover_id() -> egui::Id {
    egui::Id::unique("krono_wikilink_peek_frame_hover")
}

fn peek_state_id() -> egui::Id {
    egui::Id::unique("krono_wikilink_peek_ui_state")
}

/// Reports a hovered wikilink target and screen anchor rect for the current frame.
pub fn report_wikilink_hover(ctx: &egui::Context, target: &str, anchor: Rect) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            frame_hover_id(),
            FrameHoverReport {
                target: trimmed.to_string(),
                anchor,
            },
        );
    });
}

/// Immediately clears any pending or open wikilink peek popover.
pub fn dismiss_wikilink_peek(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<FrameHoverReport>(frame_hover_id());
        d.remove::<PeekUiState>(peek_state_id());
    });
}

/// Renders the interactive `[[Wikilink]]` hover peek popover when triggered.
pub fn render_wikilink_peek_popover(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    vault_revision: u64,
    notes: &[NoteMeta],
    vault_dir: &Path,
    embedded_notes_cache: &mut HashMap<String, (i64, EmbeddedNoteData)>,
) -> Vec<UiAction> {
    let report = ctx.data_mut(|d| {
        let r = d.get_temp::<FrameHoverReport>(frame_hover_id());
        d.remove::<FrameHoverReport>(frame_hover_id());
        r
    });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        dismiss_wikilink_peek(ctx);
        return Vec::new();
    }

    let now = Instant::now();
    let ctrl_held = ctx.input(|i| i.modifiers.command);
    let pointer_pos = ctx.pointer_hover_pos();
    let primary_clicked = ctx.input(|i| i.pointer.primary_clicked());

    let mut st = ctx
        .data(|d| d.get_temp::<PeekUiState>(peek_state_id()))
        .unwrap_or_default();

    let note_index: std::sync::Arc<PeekNoteIndex> = {
        let idx_id = egui::Id::unique("krono_wikilink_peek_note_index");
        match ctx.data(|d| d.get_temp::<std::sync::Arc<PeekNoteIndex>>(idx_id)) {
            Some(existing)
                if (vault_revision != 0 && existing.vault_revision == vault_revision)
                    || (vault_revision == 0
                        && existing.vault_revision == 0
                        && existing.notes_len == notes.len()) =>
            {
                existing
            }
            _ => {
                let built = std::sync::Arc::new(PeekNoteIndex::build(vault_revision, notes));
                ctx.data_mut(|d| d.insert_temp(idx_id, std::sync::Arc::clone(&built)));
                built
            }
        }
    };

    let resolved_hover = report
        .as_ref()
        .filter(|rep| note_index.resolve(&rep.target, notes).is_some());

    if let Some(rep) = resolved_hover {
        let same_open = st
            .open_target
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case(&rep.target));
        if same_open {
            st.open_anchor = Some(rep.anchor);
            st.close_grace_started = None;
            st.pending_target = None;
            st.pending_anchor = None;
            st.hover_started_at = None;
        } else if ctrl_held {
            st.open_target = Some(rep.target.clone());
            st.open_anchor = Some(rep.anchor);
            st.close_grace_started = None;
            st.pending_target = None;
            st.pending_anchor = None;
            st.hover_started_at = None;
        } else {
            let same_pending = st
                .pending_target
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case(&rep.target));
            if !same_pending {
                st.pending_target = Some(rep.target.clone());
                st.pending_anchor = Some(rep.anchor);
                st.hover_started_at = Some(now);
            } else {
                st.pending_anchor = Some(rep.anchor);
            }
            if let Some(started) = st.hover_started_at {
                let elapsed = now.duration_since(started).as_secs_f64();
                if elapsed >= HOVER_DELAY_SECS {
                    st.open_target = st.pending_target.take();
                    st.open_anchor = st.pending_anchor.take();
                    st.hover_started_at = None;
                    st.close_grace_started = None;
                } else {
                    let rem = (HOVER_DELAY_SECS - elapsed).max(0.016);
                    ctx.request_repaint_after(Duration::from_secs_f64(rem));
                }
            }
        }
    } else {
        st.pending_target = None;
        st.pending_anchor = None;
        st.hover_started_at = None;

        if st.open_target.is_some() {
            let over_popover = pointer_pos.is_some_and(|mp| {
                st.popover_rect.is_some_and(|r| r.expand(10.0).contains(mp))
                    || st.open_anchor.is_some_and(|r| r.expand(8.0).contains(mp))
            });
            if over_popover {
                st.close_grace_started = None;
            } else if primary_clicked {
                st.open_target = None;
                st.open_anchor = None;
                st.popover_rect = None;
                st.close_grace_started = None;
            } else {
                let started = *st.close_grace_started.get_or_insert(now);
                let elapsed = now.duration_since(started).as_secs_f64();
                if elapsed >= CLOSE_GRACE_SECS {
                    st.open_target = None;
                    st.open_anchor = None;
                    st.popover_rect = None;
                    st.close_grace_started = None;
                } else {
                    let rem = (CLOSE_GRACE_SECS - elapsed).max(0.016);
                    ctx.request_repaint_after(Duration::from_secs_f64(rem));
                }
            }
        }
    }

    let mut actions = Vec::new();
    let Some(open_target) = st.open_target.clone() else {
        ctx.data_mut(|d| d.insert_temp(peek_state_id(), st));
        return actions;
    };
    let Some(meta) = note_index.resolve(&open_target, notes) else {
        st.open_target = None;
        st.popover_rect = None;
        st.cached_content = None;
        ctx.data_mut(|d| d.insert_temp(peek_state_id(), st));
        return actions;
    };

    let anchor = st
        .open_anchor
        .unwrap_or_else(|| Rect::from_min_size(pos2(40.0, 40.0), vec2(40.0, 20.0)));
    let screen = ctx.viewport_rect();
    let pop_w = 344.0_f32.min((screen.width() - 24.0).max(220.0));
    let est_h = st.popover_rect.map(|r| r.height()).unwrap_or(220.0);

    let x = anchor.left().clamp(
        screen.left() + 8.0,
        (screen.right() - pop_w - 8.0).max(screen.left() + 8.0),
    );
    let mut y = anchor.bottom() + 6.0;
    if y + est_h > screen.bottom() - 10.0 && anchor.top() - est_h - 6.0 >= screen.top() + 8.0 {
        y = anchor.top() - est_h - 6.0;
    }
    y = y.clamp(
        screen.top() + 8.0,
        (screen.bottom() - 80.0).max(screen.top() + 8.0),
    );

    let content = match st.cached_content.as_ref() {
        Some((c_path, c_mod, cached)) if c_path == &meta.path && *c_mod == meta.modified => {
            cached.clone()
        }
        _ => {
            let loaded = load_peek_content(meta, vault_dir, embedded_notes_cache);
            st.cached_content = Some((meta.path.clone(), meta.modified, loaded.clone()));
            loaded
        }
    };
    let is_enc = matches!(content, PeekContent::Encrypted);
    let title_show = if meta.title.trim().is_empty() {
        vault_file_stem(&meta.path)
    } else {
        meta.title.trim()
    };

    let (open_lbl, split_lbl, enc_msg, empty_msg) = match lang {
        Lang::Ru => (
            "Открыть",
            "В Split View",
            "Зашифрованная заметка — содержимое скрыто",
            "Заметка пока пуста",
        ),
        Lang::En => (
            "Open",
            "Open in Split",
            "Encrypted note — content hidden",
            "Note is empty",
        ),
    };

    let mut close_after = false;
    let area_resp = egui::Area::new(egui::Id::unique("krono_wikilink_peek_popover"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            ui.set_width(pop_w);
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(10))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 24.0);

                    // Header: Icon + Title + Status badge
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(ir.center(), vec2(13.0, 13.0)),
                            if is_enc { Icon::Lock } else { Icon::Notes },
                            if is_enc { p.warning } else { p.accent_text },
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title_show)
                                    .font(font_semibold(13.5))
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        );
                        if let Some(status) = meta.status {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (bg, dot, fg) = p.status_colors(status);
                                egui::Frame::NONE
                                    .fill(bg)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let (dr, _) = ui.allocate_exact_size(
                                                vec2(6.0, 6.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dr.center(), 3.0, dot);
                                            ui.label(
                                                egui::RichText::new(status_label(lang, status))
                                                    .font(font_medium(10.5))
                                                    .color(fg),
                                            );
                                        });
                                    });
                            });
                        }
                    });

                    // Path + Tags row
                    let has_folder = meta.path.contains('/');
                    if has_folder || !meta.tags.is_empty() {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                            if has_folder {
                                ui.label(
                                    egui::RichText::new(&meta.path)
                                        .font(font_mono(10.5))
                                        .color(p.text_muted),
                                );
                            }
                            for tag in meta.tags.iter().take(4) {
                                let _ = tag_chip(ui, p, tag, false);
                            }
                        });
                    }

                    ui.add_space(6.0);
                    hairline_h(ui, p);
                    ui.add_space(6.0);

                    // Preview body
                    match &content {
                        PeekContent::Encrypted => {
                            ui.label(
                                egui::RichText::new(enc_msg)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            );
                        }
                        PeekContent::Plain { lines, truncated } => {
                            if lines.is_empty() {
                                ui.label(
                                    egui::RichText::new(empty_msg)
                                        .font(font_body(12.0))
                                        .color(p.text_muted),
                                );
                            } else {
                                for line in lines {
                                    match line.kind {
                                        PeekLineKind::Heading => {
                                            ui.label(
                                                egui::RichText::new(&line.text)
                                                    .font(font_semibold(12.5))
                                                    .color(p.text_primary),
                                            );
                                        }
                                        PeekLineKind::Task(done) => {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                ui.label(
                                                    egui::RichText::new(if done {
                                                        "☑"
                                                    } else {
                                                        "☐"
                                                    })
                                                    .font(font_mono(12.0))
                                                    .color(if done {
                                                        p.accent_text
                                                    } else {
                                                        p.text_muted
                                                    }),
                                                );
                                                let col = if done {
                                                    p.text_muted
                                                } else {
                                                    p.text_secondary
                                                };
                                                let mut rt = egui::RichText::new(&line.text)
                                                    .font(font_body(12.0))
                                                    .color(col);
                                                if done {
                                                    rt = rt.strikethrough();
                                                }
                                                ui.add(egui::Label::new(rt).wrap());
                                            });
                                        }
                                        PeekLineKind::Bullet => {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                ui.label(
                                                    egui::RichText::new("•")
                                                        .font(font_body(12.0))
                                                        .color(p.accent_text),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&line.text)
                                                            .font(font_body(12.0))
                                                            .color(p.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                        }
                                        PeekLineKind::Plain => {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&line.text)
                                                        .font(font_body(12.0))
                                                        .color(p.text_secondary),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    }
                                    ui.add_space(2.0);
                                }
                                if *truncated {
                                    ui.label(
                                        egui::RichText::new("…")
                                            .font(font_body(11.5))
                                            .color(p.text_muted),
                                    );
                                }
                            }
                        }
                    }

                    ui.add_space(8.0);
                    hairline_h(ui, p);
                    ui.add_space(8.0);

                    // Footer actions
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if primary_button(ui, p, Some(Icon::Notes), open_lbl, false).clicked() {
                            actions.push(NoteAction::OpenNote(meta.path.clone()).into());
                            close_after = true;
                        }
                        if secondary_button(ui, p, Some(Icon::Split), split_lbl).clicked() {
                            actions.push(
                                ShellAction::OpenInSplit(NavTarget::Note(meta.path.clone())).into(),
                            );
                            close_after = true;
                        }
                    });
                });
        });

    if close_after {
        st.open_target = None;
        st.open_anchor = None;
        st.popover_rect = None;
        st.close_grace_started = None;
    } else {
        st.popover_rect = Some(area_resp.response.rect.expand(4.0));
        // Keep hover highlight subtle on anchor link while popover is open
        let _ = with_alpha(p.accent_soft, 0.25);
    }

    ctx.data_mut(|d| d.insert_temp(peek_state_id(), st));
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use krono_core::note::NoteStatus;
    use std::fs;

    fn sample_meta(path: &str, title: &str, modified: i64) -> NoteMeta {
        NoteMeta {
            path: path.to_string(),
            title: title.to_string(),
            status: Some(NoteStatus::InProgress),
            tags: vec!["rust".to_string()],
            excerpt: "Fallback excerpt".to_string(),
            modified,
            word_count: 10,
            pinned: false,
            board_order: 0,
        }
    }

    #[test]
    fn wikilink_at_char_index_extracts_target_and_alias_and_ignores_outside() {
        let text = "См. [[Заметка Один|Алиас]] и [[work/Plan#Раздел]] дальше.";
        // Inside `[[Заметка Один|Алиас]]`
        assert_eq!(
            wikilink_at_char_index(text, 8),
            Some("Заметка Один".to_string())
        );
        // Inside `[[work/Plan#Раздел]]`
        assert_eq!(
            wikilink_at_char_index(text, 35),
            Some("work/Plan".to_string())
        );
        // Outside brackets
        assert_eq!(wikilink_at_char_index(text, 1), None);
        assert_eq!(wikilink_at_char_index(text, 27), None);
        // Newline inside broken brackets must be rejected
        assert_eq!(wikilink_at_char_index("[[broken\nlink]]", 4), None);
    }

    #[test]
    fn resolve_peek_note_meta_matches_path_stem_and_title_case_insensitively() {
        let notes = vec![
            sample_meta("work/Roadmap.md", "План релиза", 10),
            sample_meta("vault/Secret.md.enc", "Секрет", 20),
        ];

        assert_eq!(
            resolve_peek_note_meta("WORK/roadmap", &notes).map(|m| m.path.as_str()),
            Some("work/Roadmap.md")
        );
        assert_eq!(
            resolve_peek_note_meta("План релиза|ссылка", &notes).map(|m| m.path.as_str()),
            Some("work/Roadmap.md")
        );
        assert_eq!(
            resolve_peek_note_meta("Secret", &notes).map(|m| m.path.as_str()),
            Some("vault/Secret.md.enc")
        );
        assert_eq!(resolve_peek_note_meta("missing", &notes), None);
    }

    #[test]
    fn extract_peek_preview_lines_formats_markdown_and_caps_lines() {
        let md = "# Заголовок\n\n- [ ] Открытая задача\n- [x] Готовая задача\n- Пункт\n```rust\nlet x = 1;\n```\nСтрока 6\nСтрока 7\nСтрока 8\nСтрока 9\nСтрока 10";
        let (lines, truncated) = extract_peek_preview_lines(md, 9);
        assert!(truncated);
        assert_eq!(lines.len(), 9);
        assert_eq!(
            lines[0],
            PeekLine {
                kind: PeekLineKind::Heading,
                text: "Заголовок".into()
            }
        );
        assert_eq!(
            lines[1],
            PeekLine {
                kind: PeekLineKind::Task(false),
                text: "Открытая задача".into()
            }
        );
        assert_eq!(
            lines[2],
            PeekLine {
                kind: PeekLineKind::Task(true),
                text: "Готовая задача".into()
            }
        );
        assert_eq!(
            lines[3],
            PeekLine {
                kind: PeekLineKind::Bullet,
                text: "Пункт".into()
            }
        );
    }

    #[test]
    fn load_peek_content_never_reads_encrypted_note_from_disk() {
        let tmp = std::env::temp_dir().join("krono_test_wikilink_peek_enc");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("secret.md.enc"), b"PLAINTEXT_SHOULD_NOT_BE_READ").unwrap();

        let meta = sample_meta("secret.md.enc", "Secret", 100);
        let mut cache = HashMap::new();
        let content = load_peek_content(&meta, &tmp, &mut cache);
        assert_eq!(content, PeekContent::Encrypted);
        assert!(cache.is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn peek_note_index_matches_linear_resolve_parity() {
        let notes = vec![
            sample_meta("projects/Alpha.md", "Alpha Project", 10),
            sample_meta("work/Roadmap.md", "План релиза", 20),
            sample_meta("vault/Secret.md.enc", "Secret", 30),
        ];
        let idx = PeekNoteIndex::build(1, &notes);
        for query in [
            "Alpha",
            "WORK/roadmap",
            "План релиза|ссылка",
            "Secret",
            "missing",
        ] {
            assert_eq!(
                idx.resolve(query, &notes).map(|m| m.path.as_str()),
                resolve_peek_note_meta(query, &notes).map(|m| m.path.as_str()),
                "mismatch for query {query:?}"
            );
        }
    }
}
