use super::render::InlineFmt;
use super::selection::{current_selection_char_range, insert_standalone_block};
use crate::i18n::Lang;
use crate::spellcheck::SpellWordSpan;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::markdown_assist::{apply_wrap_or_insert, char_to_byte};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_medium, ThemePalette};
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, CursorIcon, Pos2, Rect, Sense, Ui};
use krono_core::daily::SimpleDate;
use krono_core::smart_text::{smart_markdown_cleanup, CleanupLang};

#[derive(Clone)]
pub(super) struct SpellAltPopupState {
    pub(super) pos: Pos2,
    pub(super) cs: usize,
    pub(super) ce: usize,
    pub(super) word: String,
    pub(super) sugs: Vec<String>,
    pub(super) selected: usize,
}

pub(super) fn step_popup_selection(cur: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len_i = len as isize;
    ((cur as isize + delta).rem_euclid(len_i)) as usize
}

pub(super) fn next_misspelled_span_index(spans: &[SpellWordSpan], caret: usize) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }
    spans
        .iter()
        .position(|sp| sp.char_start > caret)
        .or(Some(0))
}

pub(super) fn prev_misspelled_span_index(spans: &[SpellWordSpan], caret: usize) -> Option<usize> {
    if spans.is_empty() {
        return None;
    }
    spans
        .iter()
        .rposition(|sp| sp.char_end < caret)
        .or_else(|| Some(spans.len() - 1))
}

pub(super) fn apply_smart_cleanup(
    ui: &Ui,
    editor_id: egui::Id,
    body: &mut String,
    lang: CleanupLang,
) -> bool {
    let (a, b) = current_selection_char_range(ui, editor_id, body);
    if a < b {
        let bs = char_to_byte(body, a);
        let be = char_to_byte(body, b);
        let cleaned = smart_markdown_cleanup(&body[bs..be], lang);
        if cleaned == body[bs..be] {
            return false;
        }
        body.replace_range(bs..be, &cleaned);
        let new_b = a + cleaned.chars().count();
        let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(a),
                egui::text::CCursor::new(new_b),
            )));
        state.store(ui.ctx(), editor_id);
        true
    } else {
        let cleaned = smart_markdown_cleanup(body, lang);
        if cleaned == *body {
            return false;
        }
        *body = cleaned;
        let end_c = body.chars().count();
        let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        let cur = state
            .cursor
            .char_range()
            .map(|r| r.primary.index.0.min(end_c))
            .unwrap_or(end_c);
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(cur),
            )));
        state.store(ui.ctx(), editor_id);
        true
    }
}

pub(crate) fn compute_floating_bubble_pos(
    start: Rect,
    end: Rect,
    size: egui::Vec2,
    viewport: Rect,
) -> Pos2 {
    let center = if start.top() == end.top() {
        (start.left() + end.right()) * 0.5
    } else {
        start.left() + 60.0
    };
    let left = viewport.left() + 12.0;
    let x = (center - size.x * 0.5).clamp(left, (viewport.right() - size.x - 12.0).max(left));
    let above = start.top() - size.y - 4.0;
    let y = if above < viewport.top() + 52.0 {
        end.bottom() + 8.0
    } else {
        above
    };
    pos2(
        x,
        y.min(viewport.bottom() - size.y - 8.0).max(viewport.top()),
    )
}

#[allow(private_interfaces)]
pub(crate) enum FloatingBubbleAction {
    Format(InlineFmt),
    ExtractSelection,
    SmartCleanup,
    OpenHelp,
}

pub(crate) fn render_floating_fmt_bubble(
    ui: &Ui,
    p: &ThemePalette,
    lang: Lang,
    id: egui::Id,
    start: Rect,
    end: Rect,
) -> (Rect, Option<FloatingBubbleAction>) {
    use crate::ui::empty_state::{glass_frame, GlassTier};
    use FloatingBubbleAction::*;
    let s = crate::i18n::strings(lang);
    let pos = compute_floating_bubble_pos(start, end, vec2(239.0, 34.0), ui.ctx().viewport_rect());
    let mut action = None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .interactable(true)
        .show(ui.ctx(), |ui| {
            glass_frame(
                ui,
                p,
                GlassTier::Thick,
                CornerRadius::same(10),
                egui::Margin::symmetric(6, 4),
                1.0,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (icon, tip, fmt) in [
                            (Icon::Bold, "Bold (Ctrl+B)", InlineFmt::Bold),
                            (Icon::Italic, "Italic (Ctrl+I)", InlineFmt::Italic),
                            (Icon::Code, "Code (Ctrl+E)", InlineFmt::Code),
                            (Icon::Heading2, "H2", InlineFmt::Heading2),
                            (Icon::Link, "[[Wikilink]]", InlineFmt::WikiLink),
                        ] {
                            if toolbar_icon_chip(ui, p, icon, None, tip, false).clicked() {
                                action = Some(Format(fmt));
                            }
                        }
                        let (divider, _) = ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover());
                        ui.painter().rect_filled(divider, 0, p.border_hairline);
                        for (icon, tip, cmd) in [
                            (Icon::FileOutput, s.toolbar_extract_note, ExtractSelection),
                            (Icon::Sparkles, s.toolbar_smart_cleanup, SmartCleanup),
                            (Icon::CircleHelp, s.md_toolbar_help, OpenHelp),
                        ] {
                            if toolbar_icon_chip(ui, p, icon, None, tip, false).clicked() {
                                action = Some(cmd);
                            }
                        }
                    });
                },
            );
        });
    (area.response.rect, action)
}

impl super::DocSelection {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_bubble(
        self,
        ui: &Ui,
        p: &ThemePalette,
        lang: Lang,
        id: egui::Id,
        hits: &[super::SegHit],
        body: &mut String,
        actions: &mut Vec<crate::ui::UiAction>,
    ) -> Option<Rect> {
        use super::SegHit;
        use crate::ui::{NoteAction, ShellAction};
        let (a, b) = self.range();
        let anchor = |idx: usize| {
            hits.iter().find_map(|hit| match hit {
                SegHit::Text {
                    char_start,
                    char_end,
                    galley,
                    galley_pos,
                    ..
                } if (*char_start..=*char_end).contains(&idx) => Some(
                    galley
                        .pos_from_cursor(egui::text::CCursor::new(idx - char_start))
                        .translate(galley_pos.to_vec2()),
                ),
                SegHit::Block {
                    char_start,
                    char_end,
                    rect,
                } if (*char_start..=*char_end).contains(&idx) => Some(*rect),
                _ => None,
            })
        };
        let (rect, action) = render_floating_fmt_bubble(
            ui,
            p,
            lang,
            id.with("doc_floating_fmt_bubble"),
            anchor(a)?,
            anchor(b)?,
        );
        let ctx = ui.ctx();
        let Some(action) = action else {
            return Some(rect);
        };
        let cursor = match action {
            FloatingBubbleAction::Format(fmt) => {
                let (prefix, suffix, line) = format_markers(fmt, "", "");
                super::record_doc_undo_checkpoint(ctx, id, body, self.head);
                apply_wrap_or_insert(body, a, b, prefix, suffix, line).1
            }
            FloatingBubbleAction::SmartCleanup => {
                let range = char_to_byte(body, a)..char_to_byte(body, b);
                let cleaned = smart_markdown_cleanup(
                    &body[range.clone()],
                    match lang {
                        Lang::En => CleanupLang::En,
                        Lang::Ru => CleanupLang::Ru,
                    },
                );
                if cleaned == body[range.clone()] {
                    return Some(rect);
                }
                super::record_doc_undo_checkpoint(ctx, id, body, self.head);
                body.replace_range(range, &cleaned);
                a + cleaned.chars().count()
            }
            FloatingBubbleAction::ExtractSelection => {
                super::clear_doc_selection(ctx, id);
                actions.push(
                    NoteAction::ExtractSelectionToNote {
                        start_char: a,
                        end_char: b,
                    }
                    .into(),
                );
                return None;
            }
            FloatingBubbleAction::OpenHelp => {
                actions.push(ShellAction::OpenMarkdownHelp.into());
                return Some(rect);
            }
        };
        super::sync_doc_undo_after_mutation(ctx, id, body, cursor);
        super::clear_doc_selection(ctx, id);
        super::set_global_cursor_char(ctx, id, cursor);
        ui.data_mut(|d| d.insert_temp(id.with("pending_restore_cursor"), cursor));
        actions.push(ShellAction::MarkDirty.into());
        ctx.request_repaint();
        None
    }
}

pub(super) fn toolbar_icon_chip(
    ui: &mut Ui,
    p: &ThemePalette,
    icon: Icon,
    label_opt: Option<&str>,
    tooltip: &str,
    accented: bool,
) -> egui::Response {
    let fg_rest = if accented {
        p.accent_text
    } else {
        p.text_muted
    };
    let label_galley = label_opt.map(|l| {
        ui.painter()
            .layout_no_wrap(l.to_string(), font_medium(11.5), fg_rest)
    });
    let w = match &label_galley {
        Some(g) => g.size().x + 30.0,
        None => 26.0,
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    let hov = anim_bool_eased(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.10);

    let bg = if accented {
        lerp_color(p.accent_soft, p.bg_hover, hov)
    } else {
        with_alpha(p.bg_hover, hov)
    };
    if bg.a() > 0 {
        ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    }

    let fg = if accented {
        p.accent_text
    } else {
        lerp_color(p.text_muted, p.text_primary, hov)
    };

    if let Some(g) = label_galley {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(12.5, 12.5)),
            icon,
            fg,
        );
        ui.painter().galley(
            pos2(rect.left() + 22.0, rect.center().y - g.size().y * 0.5),
            g,
            fg,
        );
    } else {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(13.5, 13.5)),
            icon,
            fg,
        );
    }

    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

pub(super) fn apply_toolbar_format(
    ui: &mut Ui,
    editor_id: egui::Id,
    body: &mut String,
    fmt: InlineFmt,
    lang: Lang,
    today: SimpleDate,
) {
    let table_tpl = match lang {
        Lang::Ru => "| Колонка 1 | Колонка 2 |\n| --- | --- |\n|  |  |",
        Lang::En => "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |",
    };
    let date_str = today.format_iso();
    let (prefix, suffix, line_prefix) = format_markers(fmt, table_tpl, &date_str);

    let (sel_start, sel_end) = current_selection_char_range(ui, editor_id, body);
    let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
    let (new_a, new_b) = if matches!(fmt, InlineFmt::Table) {
        let pos = insert_standalone_block(
            body,
            char_to_byte(body, sel_start.min(sel_end)),
            char_to_byte(body, sel_start.max(sel_end)),
            table_tpl,
        );
        (pos, pos)
    } else {
        apply_wrap_or_insert(body, sel_start, sel_end, prefix, suffix, line_prefix)
    };
    let range = egui::text::CCursorRange::two(
        egui::text::CCursor::new(new_a),
        egui::text::CCursor::new(new_b),
    );
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), editor_id);
    ui.memory_mut(|m| m.request_focus(editor_id));
}

fn format_markers<'a>(
    fmt: InlineFmt,
    table_tpl: &'a str,
    date_str: &'a str,
) -> (&'a str, &'a str, bool) {
    match fmt {
        InlineFmt::Heading1 => ("# ", "", true),
        InlineFmt::Heading2 => ("## ", "", true),
        InlineFmt::Heading3 => ("### ", "", true),
        InlineFmt::Bold => ("**", "**", false),
        InlineFmt::Italic => ("*", "*", false),
        InlineFmt::Code => ("`", "`", false),
        InlineFmt::CodeBlock => ("```\n", "\n```", true),
        InlineFmt::Task => ("- [ ] ", "", true),
        InlineFmt::List => ("- ", "", true),
        InlineFmt::Quote => ("> ", "", true),
        InlineFmt::Table => (table_tpl, "", true),
        InlineFmt::WikiLink => ("[[", "]]", false),
        InlineFmt::TodayDate => (date_str, "", false),
    }
}
