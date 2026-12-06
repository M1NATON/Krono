//! Floating note window shown above any view: read-only preview, no keyboard capture.

use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button};
use crate::ui::icons::Icon;
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::markdown_preview::{render_markdown_preview, EmbeddedNoteData, PreviewAction};
use crate::ui::theme::{font_body, font_mono, font_semibold, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke,
    Vec2,
};
use krono_core::collection::CollectionDoc;
use krono_core::daily::SimpleDate;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const FLOATING_DEFAULT_SIZE: egui::Vec2 = vec2(480.0, 420.0);
const MIN_SIZE: egui::Vec2 = vec2(320.0, 220.0);
const HEADER_H: f32 = 35.0;

#[derive(Clone)]
pub struct FloatingNoteState {
    pub path: Option<String>,
    pub title: String,
    /// Body read when the window opened; the app may substitute a live body.
    pub cached_body: String,
    pub pos: Option<egui::Pos2>,
    pub size: egui::Vec2,
    /// `true` — plain monospace text instead of the Markdown preview.
    pub raw: bool,
}

impl Default for FloatingNoteState {
    fn default() -> Self {
        Self {
            path: None,
            title: String::new(),
            cached_body: String::new(),
            pos: None,
            size: FLOATING_DEFAULT_SIZE,
            raw: false,
        }
    }
}

impl FloatingNoteState {
    pub fn is_open(&self) -> bool {
        self.path.is_some()
    }

    pub fn open(&mut self, path: String, title: String, body: String) {
        self.path = Some(path);
        self.title = title;
        self.cached_body = body;
    }

    pub fn close(&mut self) {
        self.path = None;
        self.title.clear();
        self.cached_body.clear();
    }

    /// Keeps the last geometry for the session so reopening lands where the user left it.
    pub fn remember_geometry(&mut self, rect: Rect) {
        self.pos = Some(rect.min);
        self.size = rect.size().max(MIN_SIZE);
    }

    pub fn toggle_raw(&mut self) {
        self.raw = !self.raw;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FloatingNoteAction {
    Close,
    OpenInMain(String),
    Navigate(String),
}

pub struct FloatingPreviewCtx<'a> {
    pub today: SimpleDate,
    pub heading_serif: bool,
    pub resolved_titles: &'a HashSet<String>,
    pub copied_code_hash: Option<u64>,
    pub vault_dir: &'a Path,
    pub image_cache: &'a mut ImageTextureCache,
    pub embedded_boards: &'a HashMap<String, CollectionDoc>,
    pub available_boards: &'a [(String, String)],
    pub embedded_notes: &'a HashMap<String, EmbeddedNoteData>,
}

pub fn render_floating_note(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    st: &mut FloatingNoteState,
    body: &str,
    md: FloatingPreviewCtx<'_>,
) -> Option<FloatingNoteAction> {
    let path = st.path.clone()?;
    let s = strings(lang);
    let mut action = None;
    let mut drag_delta = Vec2::ZERO;
    let title = if st.title.trim().is_empty() {
        path.trim_end_matches(".md").to_string()
    } else {
        st.title.clone()
    };

    let frame = egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(12))
        .shadow(p.shadow_floating)
        .inner_margin(Margin::same(0));

    let mut window = egui::Window::new(title.clone())
        .id(egui::Id::unique("krono_floating_note"))
        .title_bar(false)
        .resizable(true)
        .collapsible(false)
        .default_pos(st.pos.unwrap_or_else(|| pos2(180.0, 120.0)))
        .default_size(st.size)
        .min_size(MIN_SIZE)
        .frame(frame);
    let screen = ctx.viewport_rect();
    let st_size = st.size;
    let clamp_pos = |pos: Pos2| -> Pos2 {
        let max_x = (screen.right() - st_size.x.min(screen.width())).max(screen.left());
        let max_y = (screen.bottom() - st_size.y.min(screen.height())).max(screen.top());
        pos2(
            pos.x.clamp(screen.left(), max_x),
            pos.y.clamp(screen.top(), max_y),
        )
    };
    if let Some(pos) = st.pos {
        let clamped = clamp_pos(pos);
        st.pos = Some(clamped);
        window = window.current_pos(clamped);
    }

    let FloatingPreviewCtx {
        today,
        heading_serif,
        resolved_titles,
        copied_code_hash,
        vault_dir,
        image_cache,
        embedded_boards,
        available_boards,
        embedded_notes,
    } = md;
    let content_h = (st.size.y - HEADER_H - 24.0).max(80.0);

    let resp = window.show(ctx, |ui| {
        // Single compact Krono header: title drag handle + actions.
        egui::Frame::NONE
            .inner_margin(Margin {
                left: 12,
                right: 8,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_height(HEADER_H);
                    let buttons_w = 108.0;
                    let title_w = (ui.available_width() - buttons_w).max(60.0);
                    let (title_rect, title_resp) =
                        ui.allocate_exact_size(vec2(title_w, HEADER_H), Sense::click_and_drag());
                    if title_resp.dragged() {
                        drag_delta = ui.ctx().input(|i| i.pointer.delta());
                    }
                    if title_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    let mut job = egui::text::LayoutJob::single_section(
                        title.clone(),
                        egui::TextFormat {
                            font_id: font_semibold(13.5),
                            color: p.text_primary,
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: (title_rect.width() - 4.0).max(40.0),
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    ui.painter().with_clip_rect(title_rect).galley(
                        pos2(title_rect.left(), title_rect.center().y - g.size().y * 0.5),
                        g,
                        p.text_primary,
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                            action = Some(FloatingNoteAction::Close);
                        }
                        if icon_button(ui, p, Icon::OutLink, s.floating_open_main, false).clicked()
                        {
                            action = Some(FloatingNoteAction::OpenInMain(path.clone()));
                        }
                        let mode_label = if st.raw {
                            s.floating_mode_raw
                        } else {
                            s.floating_mode_preview
                        };
                        if ui
                            .selectable_label(
                                st.raw,
                                RichText::new(mode_label)
                                    .font(font_body(10.5))
                                    .color(p.text_secondary),
                            )
                            .clicked()
                        {
                            st.toggle_raw();
                        }
                    });
                });
            });
        hairline_h(ui, p);

        egui::Frame::NONE
            .inner_margin(Margin {
                left: 14,
                right: 14,
                top: 11,
                bottom: 12,
            })
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("krono_floating_note_scroll")
                    .max_height(content_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Never overflow the window width; long lines wrap instead.
                        let width = ui.available_width().max(40.0);
                        ui.set_max_width(width);
                        if st.raw {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(body)
                                        .font(font_mono(12.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        } else if let Some(pv) = render_markdown_preview(
                            ui,
                            p,
                            lang,
                            today,
                            body,
                            14.0,
                            heading_serif,
                            resolved_titles,
                            copied_code_hash,
                            vault_dir,
                            image_cache,
                            embedded_boards,
                            available_boards,
                            embedded_notes,
                            Some(&path),
                        ) {
                            match pv {
                                PreviewAction::NavigateWikilink(target) => {
                                    action = Some(FloatingNoteAction::Navigate(target));
                                }
                                PreviewAction::CopyCode(code) => ui.ctx().copy_text(code),
                                _ => {}
                            }
                        }
                    });
            });
    });

    if let Some(r) = resp {
        st.remember_geometry(r.response.rect);
    }
    if drag_delta != Vec2::ZERO {
        let next = st.pos.unwrap_or(Pos2::ZERO) + drag_delta;
        st.pos = Some(clamp_pos(next));
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_close_roundtrip() {
        let mut st = FloatingNoteState::default();
        assert!(!st.is_open());
        st.open("a.md".into(), "A".into(), "body".into());
        assert!(st.is_open());
        assert_eq!(st.path.as_deref(), Some("a.md"));
        st.close();
        assert!(!st.is_open());
        assert!(st.cached_body.is_empty());
    }

    #[test]
    fn geometry_is_remembered_for_the_session() {
        let mut st = FloatingNoteState::default();
        st.remember_geometry(Rect::from_min_size(
            egui::pos2(120.0, 80.0),
            vec2(600.0, 500.0),
        ));
        assert_eq!(st.pos, Some(egui::pos2(120.0, 80.0)));
        assert_eq!(st.size, vec2(600.0, 500.0));
    }

    #[test]
    fn remembered_size_never_goes_below_minimum() {
        let mut st = FloatingNoteState::default();
        st.remember_geometry(Rect::from_min_size(egui::Pos2::ZERO, vec2(10.0, 10.0)));
        assert!(st.size.x >= MIN_SIZE.x && st.size.y >= MIN_SIZE.y);
    }

    #[test]
    fn raw_mode_toggles() {
        let mut st = FloatingNoteState::default();
        assert!(!st.raw);
        st.toggle_raw();
        assert!(st.raw);
    }
}
