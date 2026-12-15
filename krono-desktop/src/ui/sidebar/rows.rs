use super::tree::{FolderDragState, ItemDragState, TreeEntry};
use crate::i18n::{format_relative_time, strings, Lang};
use crate::ui::components::{context_menu_row, hairline_h, sidebar_row};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, with_alpha};
use crate::ui::theme::{font_medium, font_mono, ThemePalette};
use crate::ui::{NoteAction, ShellAction, UiAction, VaultAction};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use krono_core::path::VaultFileKind;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_entry_row_with_menu(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    id_salt: (&str, &str),
    in_pinned: bool,
    is_selected: bool,
    indent: f32,
    compact_touch: bool,
    actions: &mut Vec<UiAction>,
) {
    render_entry_row_with_menu_kb(
        ui,
        p,
        lang,
        entry,
        id_salt,
        in_pinned,
        is_selected,
        None,
        indent,
        compact_touch,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_entry_row_with_menu_kb(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    id_salt: (&str, &str),
    in_pinned: bool,
    is_selected: bool,
    kb_moved: Option<bool>,
    indent: f32,
    compact_touch: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let resp = if compact_touch {
        touch_entry_row(ui, p, lang, entry, is_selected, indent)
    } else {
        sidebar_row(
            ui,
            p,
            id_salt,
            entry.icon(in_pinned),
            entry.title(),
            None,
            is_selected,
            indent,
        )
    };
    if !compact_touch && !in_pinned && resp.drag_started() {
        let folder_drag_active = ui
            .ctx()
            .data(|d| d.get_temp::<FolderDragState>(egui::Id::unique("krono_folder_drag")))
            .is_some();
        if !folder_drag_active {
            if let Some(pos) = ui
                .ctx()
                .pointer_interact_pos()
                .or_else(|| ui.ctx().pointer_hover_pos())
            {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::unique("krono_item_drag"),
                        ItemDragState {
                            path: entry.path().to_string(),
                            label: entry.title().to_string(),
                            icon: entry.icon(in_pinned),
                            start_pos: pos,
                            active: false,
                        },
                    );
                });
            }
        }
    }
    if let Some(moved) = kb_moved {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(6),
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
        if moved {
            resp.scroll_to_me(Some(egui::Align::Center));
        }
    }
    if resp.clicked() {
        entry.push_open(actions);
    }
    resp.context_menu(|ui| {
        ui.set_min_width(164.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        if context_menu_row(ui, p, entry.icon(false), s.open_btn, false).clicked() {
            entry.push_open(actions);
            ui.close();
        }
        let split_target = match entry {
            TreeEntry::Note(n) => Some(crate::ui::NavTarget::Note(n.path.clone())),
            TreeEntry::Collection(c) if c.kind != VaultFileKind::Canvas => {
                Some(crate::ui::NavTarget::Collection(c.path.clone()))
            }
            _ => None,
        };
        if let Some(st) = split_target {
            if context_menu_row(ui, p, Icon::Split, s.sidebar_ctx_open_right, false).clicked() {
                actions.push(ShellAction::OpenInSplit(st).into());
                ui.close();
            }
        }
        if matches!(entry, TreeEntry::Note(_))
            && context_menu_row(ui, p, Icon::ExternalLink, s.sidebar_ctx_open_float, false)
                .clicked()
        {
            actions.push(NoteAction::OpenFloatingNote(entry.path().to_string()).into());
            ui.close();
        }
        let pinned = entry.pinned();
        if context_menu_row(
            ui,
            p,
            if pinned { Icon::PinOff } else { Icon::Pin },
            if pinned {
                s.unpin_note_btn
            } else {
                s.pin_note_btn
            },
            false,
        )
        .clicked()
        {
            actions.push(VaultAction::TogglePin(entry.path().to_string()).into());
            ui.close();
        }
        if context_menu_row(ui, p, Icon::Edit, s.rename_btn, false).clicked() {
            actions.push(VaultAction::StartRename(entry.path().to_string()).into());
            ui.close();
        }
        if context_menu_row(ui, p, Icon::Copy, s.duplicate_btn, false).clicked() {
            actions.push(VaultAction::DuplicateNote(entry.path().to_string()).into());
            ui.close();
        }
        if matches!(entry, TreeEntry::Note(_)) {
            ui.add_space(2.0);
            hairline_h(ui, p);
            ui.add_space(2.0);
            let export_path = entry.path().to_string();
            if context_menu_row(ui, p, Icon::FileOutput, s.action_export_pdf, false).clicked() {
                actions.push(VaultAction::ExportNoteAsPdf(export_path.clone()).into());
                ui.close();
            }
            if context_menu_row(ui, p, Icon::FileOutput, s.action_export_md, false).clicked() {
                actions.push(VaultAction::ExportNoteAsMarkdown(export_path).into());
                ui.close();
            }
        }
        ui.add_space(2.0);
        hairline_h(ui, p);
        ui.add_space(2.0);
        if context_menu_row(ui, p, Icon::Trash, s.delete_btn, true).clicked() {
            actions.push(VaultAction::RequestDelete(entry.path().to_string()).into());
            ui.close();
        }
    });
}

pub(super) fn touch_entry_row(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    selected: bool,
    indent_px: f32,
) -> egui::Response {
    let w = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let id = ui.make_persistent_id(("touch_entry_row", entry.path()));
    let hov = anim_bool_eased(ui.ctx(), id.with("hov"), resp.hovered(), 0.10);

    let glass = crate::ui::empty_state::get_frame_bg_art(ui.ctx()).glass_ui;
    let bg = if selected {
        p.surface_selected(glass)
    } else if hov > 0.01 {
        with_alpha(p.surface_hover(glass), hov)
    } else {
        Color32::TRANSPARENT
    };
    if bg.a() > 0 {
        ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    }

    let icon_x = rect.left() + 8.0 + indent_px;
    let ir = Rect::from_center_size(pos2(icon_x + 7.5, rect.center().y), vec2(15.0, 15.0));
    draw_icon(
        ui.painter(),
        ir,
        entry.icon(false),
        if selected {
            p.accent_text
        } else {
            p.text_muted
        },
    );

    let time_str = format_relative_time(lang, entry.modified());
    let time_g = ui
        .painter()
        .layout_no_wrap(time_str, font_mono(11.0), p.text_muted);
    let right_reserve = time_g.size().x + 28.0;

    let text_left = icon_x + 22.0;
    let max_text_w = (rect.right() - right_reserve - text_left).max(40.0);

    let mut job = egui::text::LayoutJob::single_section(
        entry.title().to_string(),
        egui::TextFormat {
            font_id: font_medium(14.0),
            color: p.text_primary,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_text_w,
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let title_g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(
        pos2(text_left, rect.center().y - title_g.size().y * 0.5),
        title_g,
        p.text_primary,
    );

    match entry {
        TreeEntry::Note(note) => {
            if let Some(st) = note.status {
                let (_, dot_col, _) = p.status_colors(st);
                ui.painter().circle_filled(
                    pos2(rect.right() - 12.0, rect.center().y),
                    3.2,
                    dot_col,
                );
            }
        }
        TreeEntry::Collection(_) => {
            ui.painter()
                .circle_filled(pos2(rect.right() - 12.0, rect.center().y), 3.2, p.accent);
        }
    }
    ui.painter().galley(
        pos2(
            rect.right() - 22.0 - time_g.size().x,
            rect.center().y - time_g.size().y * 0.5,
        ),
        time_g,
        p.text_muted,
    );

    resp.on_hover_cursor(CursorIcon::PointingHand)
}
