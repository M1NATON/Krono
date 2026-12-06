//! Centered MRU switcher shown while `Ctrl` and `Tab` are held.

use crate::app::mru::{CtrlTabState, TabSwitchEntry};
use crate::i18n::{strings, Lang, Strings};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, ThemePalette};
use crate::ui::NavTarget;
use eframe::egui;
use eframe::egui::{
    pos2, vec2, Align2, CornerRadius, CursorIcon, Layout, Margin, RichText, Sense, Stroke,
};
use krono_core::path::VaultFileKind;
use std::time::Duration;

/// Overlay appears only after `Ctrl` is held this long, so a quick tap never flashes it.
const HOLD_DELAY: Duration = Duration::from_millis(130);
const WIDTH: f32 = 440.0;
const MAX_LIST_HEIGHT: f32 = 340.0;
const ROW_HEIGHT: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabSwitcherAction {
    /// Row chosen with `Enter` or a click.
    Commit(usize),
}

pub fn render_tab_switcher(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    st: &CtrlTabState,
) -> Option<TabSwitcherAction> {
    if !st.second_press && st.opened_at.elapsed() < HOLD_DELAY {
        ctx.request_repaint_after(Duration::from_millis(24));
        return None;
    }
    if st.entries.is_empty() {
        return None;
    }

    let s = strings(lang);
    let mut action = None;

    egui::Area::new(egui::Id::unique("krono_ctrl_tab_switcher"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(with_alpha(p.bg_elevated, 0.97))
                .stroke(Stroke::new(1.0_f32, with_alpha(p.border_subtle, 0.9)))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(WIDTH);

                    header(ui, p, s, st);
                    hairline(ui, p);

                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 8,
                            right: 8,
                            top: 6,
                            bottom: 6,
                        })
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(MAX_LIST_HEIGHT)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    for (idx, entry) in st.entries.iter().enumerate() {
                                        let selected = idx == st.selected;
                                        let resp = row(ui, p, s, entry, selected);
                                        if resp.clicked() {
                                            action = Some(TabSwitcherAction::Commit(idx));
                                        }
                                    }
                                });
                        });

                    hairline(ui, p);
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 14,
                            right: 14,
                            top: 8,
                            bottom: 9,
                        })
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(s.tabs_hint)
                                    .font(font_body(11.0))
                                    .color(p.text_muted),
                            );
                        });
                });
        });

    action
}

fn header(ui: &mut egui::Ui, p: &ThemePalette, s: &Strings, st: &CtrlTabState) {
    egui::Frame::NONE
        .inner_margin(Margin {
            left: 14,
            right: 14,
            top: 9,
            bottom: 9,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(s.tabs_title)
                        .font(font_body(11.5))
                        .color(p.text_muted),
                );
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} / {}", st.selected + 1, st.entries.len()))
                            .font(font_body(11.5))
                            .color(p.text_muted),
                    );
                });
            });
        });
}

fn hairline(ui: &mut egui::Ui, p: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, with_alpha(p.border_subtle, 0.9));
}

fn row(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    s: &Strings,
    entry: &TabSwitchEntry,
    selected: bool,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    // Request the scroll before culling, otherwise moving past the viewport stops following.
    if selected {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(7), p.accent_soft);
        let bar = egui::Rect::from_min_size(
            pos2(rect.left() + 1.5, rect.top() + 6.0),
            vec2(2.5, rect.height() - 12.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(7), with_alpha(p.bg_hover, 0.8));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let icon_rect = egui::Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    draw_icon(
        painter,
        icon_rect,
        icon_for(entry.kind),
        if selected { p.accent } else { p.text_muted },
    );

    let context = context_label(entry, s);
    let context_color = p.text_muted;
    let context_width = if context.is_empty() {
        0.0
    } else {
        let galley = painter.layout_no_wrap(context, font_body(11.0), context_color);
        let width = galley.size().x;
        painter.galley(
            pos2(
                rect.right() - 12.0 - width,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            context_color,
        );
        width + 10.0
    };

    let title_x = icon_rect.right() + 9.0;
    let title_clip = egui::Rect::from_min_max(
        pos2(title_x, rect.top()),
        pos2(rect.right() - 12.0 - context_width, rect.bottom()),
    );
    painter.with_clip_rect(title_clip).text(
        pos2(title_x, rect.center().y),
        Align2::LEFT_CENTER,
        &entry.title,
        if selected {
            font_medium(13.5)
        } else {
            font_body(13.5)
        },
        if selected {
            p.text_primary
        } else {
            p.text_secondary
        },
    );

    resp
}

/// Folder of the tab relative to the vault root, or the kind name when the tab sits in the root.
fn context_label(entry: &TabSwitchEntry, s: &Strings) -> String {
    let folder = match &entry.target {
        NavTarget::Note(path)
        | NavTarget::Collection(path)
        | NavTarget::Canvas(path)
        | NavTarget::Storyboard(path) => path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(""),
        NavTarget::View(_) => "",
    };
    if !folder.is_empty() {
        return folder.to_string();
    }
    match &entry.target {
        NavTarget::Collection(_) => s.kind_collection.to_string(),
        NavTarget::Canvas(_) => s.create_kind_canvas.to_string(),
        NavTarget::Storyboard(_) => s.kind_storyboard.to_string(),
        _ => kind_label(entry.kind, s).to_string(),
    }
}

fn kind_label(kind: VaultFileKind, s: &Strings) -> &'static str {
    match kind {
        VaultFileKind::Markdown | VaultFileKind::EncryptedMarkdown => s.create_kind_note,
        VaultFileKind::Board => s.create_kind_board,
        VaultFileKind::Table => s.create_kind_table,
        VaultFileKind::Canvas => s.create_kind_canvas,
        VaultFileKind::Storyboard => s.kind_storyboard,
        VaultFileKind::EnglishVocab => s.sb_module_english,
        VaultFileKind::Asset => "",
    }
}

fn icon_for(kind: VaultFileKind) -> Icon {
    match kind {
        VaultFileKind::Canvas => Icon::Canvas,
        VaultFileKind::Storyboard => Icon::Clapperboard,
        VaultFileKind::Board => Icon::Board,
        VaultFileKind::Table => Icon::Table,
        VaultFileKind::Asset => Icon::Image,
        _ => Icon::Document,
    }
}
