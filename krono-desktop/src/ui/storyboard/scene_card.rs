use super::{icon_label, pill, shot_kind_label, shot_kind_token, status_color, Studio, KINDS};
use crate::ui::components::{hairline_h, icon_button};
use crate::ui::icons::Icon;
use crate::ui::image_cache::ImageProfile;
use crate::ui::theme::{font_body, font_medium, font_semibold};
use crate::ui::{NoteAction, ShellAction, StoryboardAction};
use eframe::egui::{self, pos2, vec2, CursorIcon, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use krono_core::storyboard::{
    effective_scene_duration, estimate_duration_sec, extract_scene_wikilinks,
    format_timecode_compact, Scene, SceneStatus, Shot,
};

pub(super) struct SceneDragStart {
    pub idx: usize,
    pub grab_offset: Vec2,
    pub card_size: Vec2,
}
pub(super) struct SceneCardCtx<'a> {
    pub idx: usize,
    pub total_scenes: usize,
    pub tc: (u32, u32),
    pub wpm: u32,
    pub next_shot_id: &'a str,
    pub est_size: Vec2,
    pub card_min: Pos2,
}
pub(super) struct SceneCardIo<'a> {
    pub drag_start: &'a mut Option<SceneDragStart>,
    pub swap_pair: &'a mut Option<(usize, usize)>,
    pub remove_scene: &'a mut Option<usize>,
    pub duplicate_scene: &'a mut Option<usize>,
}

pub(super) fn render_scene_card(
    ui: &mut Ui,
    studio: &mut Studio<'_>,
    scene: &mut Scene,
    card: &SceneCardCtx<'_>,
    io: &mut SceneCardIo<'_>,
) -> bool {
    let (p, s, idx) = (studio.p, studio.s, card.idx);
    let mut dirty = false;
    let header = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        let (rect, handle) = ui.allocate_exact_size(vec2(18., 22.), Sense::drag());
        for dx in [-2.5, 2.5] {
            for dy in [-4.5, 0., 4.5] {
                ui.painter().circle_filled(
                    rect.center() + vec2(dx, dy),
                    1.2,
                    if handle.hovered() {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                );
            }
        }
        if handle.on_hover_cursor(CursorIcon::Grab).drag_started() {
            let pointer = ui
                .ctx()
                .input(|i| i.pointer.interact_pos())
                .unwrap_or(rect.center());
            *io.drag_start = Some(SceneDragStart {
                idx,
                grab_offset: pointer - card.card_min,
                card_size: card.est_size,
            });
        }
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut scene.act)
                    .desired_width(78.)
                    .hint_text(s.sb_act)
                    .font(font_medium(11.))
                    .frame(
                        egui::Frame::NONE
                            .fill(p.bg_sidebar)
                            .corner_radius(7)
                            .inner_margin(4),
                    ),
            )
            .changed();
        let width = (ui.available_size_before_wrap().x - 405.).max(110.);
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut scene.title)
                    .desired_width(width)
                    .hint_text(s.sb_scene_title_hint)
                    .frame(egui::Frame::NONE)
                    .font(font_semibold(15.)),
            )
            .changed();
        let status = scene.status as usize;
        if ui
            .add(pill(s.sb_statuses[status], status_color(p, scene.status)))
            .clicked()
        {
            scene.status = SceneStatus::ALL[(status + 1) % SceneStatus::ALL.len()];
            dirty = true;
        }
        ui.add(
            pill(
                format!(
                    "{} – {}",
                    format_timecode_compact(card.tc.0),
                    format_timecode_compact(card.tc.1)
                ),
                p.text_secondary,
            )
            .sense(Sense::hover()),
        );
        let duration = effective_scene_duration(scene, card.wpm);
        if ui
            .selectable_label(scene.auto_duration, s.sb_auto_dur)
            .clicked()
        {
            if scene.auto_duration {
                scene.duration_sec = duration;
            }
            scene.auto_duration = !scene.auto_duration;
            dirty = true;
        }
        if scene.auto_duration {
            ui.small(format!("{duration}{}", s.sb_sec_suffix));
        } else {
            dirty |= ui
                .add(egui::DragValue::new(&mut scene.duration_sec).suffix(s.sb_sec_suffix))
                .changed();
        }
        if icon_button(ui, p, Icon::Copy, s.sb_ctx_duplicate, false).clicked() {
            *io.duplicate_scene = Some(idx);
        }
        if icon_button(ui, p, Icon::Trash, s.sb_delete_scene, false).clicked() {
            *io.remove_scene = Some(idx);
        }
    });
    header.response.context_menu(|ui| {
        if idx > 0 && ui.button(s.sb_move_up).clicked() {
            *io.swap_pair = Some((idx, idx - 1));
            ui.close();
        }
        if idx + 1 < card.total_scenes && ui.button(s.sb_move_down).clicked() {
            *io.swap_pair = Some((idx, idx + 1));
            ui.close();
        }
        if ui.button(s.sb_delete_scene).clicked() {
            *io.remove_scene = Some(idx);
            ui.close();
        }
    });
    hairline_h(ui, p);
    let width = ui.available_width();
    if width < 570. {
        dirty |= shots(ui, studio, scene, card);
        hairline_h(ui, p);
        dirty |= speech(ui, studio, scene, card.wpm);
    } else {
        let left = (width - 24.) * 0.4;
        let body = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.;
            ui.vertical(|ui| {
                ui.set_width(left);
                dirty |= shots(ui, studio, scene, card);
            });
            ui.vertical(|ui| {
                ui.set_width(width - left - 24.);
                dirty |= speech(ui, studio, scene, card.wpm);
            });
        });
        let rect = body.response.rect;
        ui.painter().vline(
            rect.left() + left + 12.,
            rect.y_range(),
            Stroke::new(1., p.border_subtle),
        );
    }
    dirty
}

fn shots(ui: &mut Ui, studio: &mut Studio<'_>, scene: &mut Scene, card: &SceneCardCtx<'_>) -> bool {
    let (p, s) = (studio.p, studio.s);
    let mut dirty = false;
    let mut remove = None;
    ui.label(
        RichText::new(s.sb_col_shots)
            .font(font_medium(11.))
            .color(p.text_muted),
    );
    for (idx, shot) in scene.shots.iter_mut().enumerate() {
        ui.push_id(&shot.id, |ui| {
            ui.spacing_mut().item_spacing = vec2(4., 3.);
            ui.horizontal(|ui| {
                dirty |= ui.checkbox(&mut shot.done, "").changed();
                let color = p.token_colors(shot_kind_token(shot.kind)).2;
                if ui.add(pill(shot_kind_label(shot.kind, s), color)).clicked() {
                    shot.kind = KINDS[(shot.kind as usize + 1) % KINDS.len()];
                    dirty = true;
                }
                let width = (ui.available_width() - 32.).max(36.);
                dirty |= ui
                    .add(
                        egui::TextEdit::singleline(&mut shot.note)
                            .desired_width(width)
                            .frame(egui::Frame::NONE)
                            .hint_text(s.sb_shot_note_hint),
                    )
                    .changed();
                if ui
                    .small_button("×")
                    .on_hover_text(s.sb_delete_shot)
                    .clicked()
                {
                    remove = Some(idx);
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (value, hint, width) in [
                    (&mut shot.camera, s.sb_camera, 64.),
                    (&mut shot.audio, s.sb_audio, 76.),
                ] {
                    dirty |= ui
                        .add(
                            egui::TextEdit::singleline(value)
                                .font(font_body(11.5))
                                .text_color(p.text_secondary)
                                .hint_text(hint)
                                .desired_width(width),
                        )
                        .changed();
                }
                media(ui, studio, card.idx, idx, shot.image_path.as_deref());
            });
        });
    }
    if let Some(idx) = remove {
        scene.shots.remove(idx);
        dirty = true;
    }
    if ui.add(pill(s.sb_add_shot, p.accent_text)).clicked() {
        scene.shots.push(Shot {
            id: card.next_shot_id.into(),
            ..Default::default()
        });
        dirty = true;
    }
    dirty
}

fn speech(ui: &mut Ui, studio: &mut Studio<'_>, scene: &mut Scene, wpm: u32) -> bool {
    let (p, s) = (studio.p, studio.s);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(s.sb_col_speech)
                .font(font_medium(11.))
                .color(p.text_muted),
        );
        ui.add_space((ui.available_size_before_wrap().x - 122.).max(0.));
        ui.small(format!(
            "{} {} · ~{}{}",
            scene.speech.split_whitespace().count(),
            s.sb_words,
            estimate_duration_sec(&scene.speech, wpm),
            s.sb_sec_suffix
        ));
    });
    let dirty = ui
        .add(
            egui::TextEdit::multiline(&mut scene.speech)
                .font(font_body(14.))
                .desired_rows(4)
                .desired_width(f32::INFINITY)
                .hint_text(s.sb_speech_hint)
                .frame(egui::Frame::NONE),
        )
        .changed();
    let links = extract_scene_wikilinks(scene);
    if !links.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for link in links {
                if icon_label(ui, p, Icon::Link, &link).clicked() {
                    studio
                        .actions
                        .push(NoteAction::OpenOrCreateWikilink(link).into());
                }
            }
        });
    }
    dirty
}

pub(super) fn thumbnail(
    ui: &mut Ui,
    studio: &mut Studio<'_>,
    path: &str,
    sense: Sense,
) -> egui::Response {
    let size = vec2(48., 30.);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        if let Some((texture, original)) = studio.image_cache.get_or_load_with_profile(
            ui.ctx(),
            studio.vault_dir,
            path,
            ImageProfile::Thumb,
        ) {
            let scale = (size.x / original.x).max(size.y / original.y);
            let uv = egui::Rect::from_center_size(pos2(0.5, 0.5), size / (original * scale));
            egui::Image::new((texture, size))
                .uv(uv)
                .corner_radius(5)
                .paint_at(ui, rect);
        } else {
            ui.painter().rect_filled(rect, 5, studio.p.bg_sidebar);
            crate::ui::icons::draw_icon(
                ui.painter(),
                rect.shrink2(vec2(16., 7.)),
                Icon::Image,
                studio.p.text_muted,
            );
        }
    }
    response
}
pub(super) fn media(
    ui: &mut Ui,
    studio: &mut Studio<'_>,
    scene_idx: usize,
    shot_idx: usize,
    path: Option<&str>,
) {
    if let Some(path) = path {
        if thumbnail(ui, studio, path, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(path)
            .clicked()
        {
            studio
                .actions
                .push(ShellAction::OpenImageLightbox(path.into()).into());
        }
        if ui
            .small_button("×")
            .on_hover_text(studio.s.sb_clear_image)
            .clicked()
        {
            studio.actions.push(
                StoryboardAction::ClearShotImage {
                    scene_idx,
                    shot_idx,
                }
                .into(),
            );
        }
    } else if icon_button(ui, studio.p, Icon::Image, studio.s.sb_pick_image, false).clicked() {
        studio.actions.push(
            StoryboardAction::PickShotImage {
                scene_idx,
                shot_idx,
            }
            .into(),
        );
    }
}
