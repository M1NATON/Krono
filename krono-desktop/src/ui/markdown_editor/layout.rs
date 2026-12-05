use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_bold, font_medium, ThemePalette};
use eframe::egui;
use eframe::egui::{pos2, FontId, Rect, TextFormat};
use egui::text::LayoutJob;

pub(super) fn fast_text_hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub(super) fn editor_palette_hash(p: &ThemePalette) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.is_dark.hash(&mut h);
    p.text_primary.to_array().hash(&mut h);
    p.text_secondary.to_array().hash(&mut h);
    p.text_muted.to_array().hash(&mut h);
    p.accent_text.to_array().hash(&mut h);
    p.bg_code.to_array().hash(&mut h);
    p.bg_elevated.to_array().hash(&mut h);
    p.border_subtle.to_array().hash(&mut h);
    h.finish()
}

pub(super) fn word_galley_rects(
    galley: &egui::Galley,
    galley_pos: egui::Pos2,
    start_char: usize,
    end_char: usize,
) -> Vec<Rect> {
    if start_char >= end_char {
        return Vec::new();
    }
    let p0 = galley.pos_from_cursor(egui::text::CCursor::new(start_char));
    let p1 = galley.pos_from_cursor(egui::text::CCursor::new(end_char));
    if (p0.min.y - p1.min.y).abs() < 2.0 {
        let min_x = galley_pos.x + p0.min.x.min(p1.min.x);
        let max_x = galley_pos.x + p0.min.x.max(p1.min.x);
        if max_x > min_x + 1.0 {
            return vec![Rect::from_min_max(
                pos2(min_x, galley_pos.y + p0.min.y),
                pos2(max_x, galley_pos.y + p0.max.y),
            )];
        }
    }
    Vec::new()
}

pub(super) fn detect_heading(line: &str, base_size: f32) -> Option<(usize, f32, u8)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if !(1..=3).contains(&hashes) {
        return None;
    }
    if !line[hashes..].starts_with(' ') {
        return None;
    }
    let delta = base_size - 15.0;
    match hashes {
        1 => Some((2, 23.0 + delta, 1)),
        2 => Some((3, 19.0 + delta, 2)),
        3 => Some((4, 16.5 + delta, 3)),
        _ => None,
    }
}

pub(super) fn detect_task_line(line: &str) -> Option<(&str, &str, bool)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    for pat in ["- [ ] ", "* [ ] "] {
        if let Some(after) = trimmed.strip_prefix(pat) {
            return Some((&line[..indent + pat.len()], after, false));
        }
    }
    for pat in ["- [x] ", "- [X] ", "* [x] ", "* [X] "] {
        if let Some(after) = trimmed.strip_prefix(pat) {
            return Some((&line[..indent + pat.len()], after, true));
        }
    }
    None
}

pub(super) fn detect_bullet_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
        return Some((&line[..indent + 2], &trimmed[2..]));
    }
    None
}

pub(super) fn append_inline_markdown(
    job: &mut LayoutJob,
    line: &str,
    base: &TextFormat,
    p: &ThemePalette,
) {
    let mut i = 0usize;
    let mut plain_start = 0usize;

    while i < line.len() {
        let rest = &line[i..];

        if let Some(end_rel) = rest
            .strip_prefix("[[")
            .and_then(|s| s.find("]]"))
            .filter(|&e| !rest[2..2 + e].contains('\n'))
        {
            if i > plain_start {
                job.append(&line[plain_start..i], 0.0, base.clone());
            }
            let span_len = 2 + end_rel + 2;
            job.append(
                &line[i..i + span_len],
                0.0,
                TextFormat {
                    font_id: font_medium(base.font_id.size),
                    color: p.accent_text,
                    background: with_alpha(p.accent_soft, 0.45),
                    line_height: base.line_height,
                    ..Default::default()
                },
            );
            i += span_len;
            plain_start = i;
            continue;
        }

        if let Some(end_rel) = (!rest.starts_with("``"))
            .then(|| rest.strip_prefix('`'))
            .flatten()
            .and_then(|s| s.find('`'))
        {
            if i > plain_start {
                job.append(&line[plain_start..i], 0.0, base.clone());
            }
            let span_len = 1 + end_rel + 1;
            job.append(
                &line[i..i + span_len],
                0.0,
                TextFormat {
                    font_id: FontId::monospace((base.font_id.size - 1.5).max(12.0)),
                    color: p.accent_text,
                    background: with_alpha(p.bg_code, 0.55),
                    line_height: base.line_height,
                    ..Default::default()
                },
            );
            i += span_len;
            plain_start = i;
            continue;
        }

        if let Some(end_rel) = rest
            .strip_prefix("**")
            .and_then(|s| s.find("**"))
            .filter(|&e| e > 0)
        {
            if i > plain_start {
                job.append(&line[plain_start..i], 0.0, base.clone());
            }
            let span_len = 2 + end_rel + 2;
            let mut bold_fmt = base.clone();
            bold_fmt.font_id = font_bold(base.font_id.size);
            job.append(&line[i..i + 2], 0.0, muted_marker(base, p));
            job.append(&line[i + 2..i + 2 + end_rel], 0.0, bold_fmt);
            job.append(
                &line[i + 2 + end_rel..i + span_len],
                0.0,
                muted_marker(base, p),
            );
            i += span_len;
            plain_start = i;
            continue;
        }

        if let Some(end_rel) = (!rest.starts_with("**"))
            .then(|| rest.strip_prefix('*'))
            .flatten()
            .and_then(|s| s.find('*'))
            .filter(|&e| e > 0)
        {
            if i > plain_start {
                job.append(&line[plain_start..i], 0.0, base.clone());
            }
            let span_len = 1 + end_rel + 1;
            let mut it_fmt = base.clone();
            it_fmt.italics = true;
            job.append(&line[i..i + 1], 0.0, muted_marker(base, p));
            job.append(&line[i + 1..i + 1 + end_rel], 0.0, it_fmt);
            job.append(
                &line[i + 1 + end_rel..i + span_len],
                0.0,
                muted_marker(base, p),
            );
            i += span_len;
            plain_start = i;
            continue;
        }

        let ch_len = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += ch_len;
    }

    if plain_start < line.len() {
        job.append(&line[plain_start..], 0.0, base.clone());
    }
}

pub(super) fn muted_marker(base: &TextFormat, p: &ThemePalette) -> TextFormat {
    let mut f = base.clone();
    f.color = p.text_muted;
    f
}
