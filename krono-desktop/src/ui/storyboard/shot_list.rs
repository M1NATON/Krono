use super::{
    pill, scene_card::media, shot_kind_label, shot_kind_token, StoryboardEditorState,
    StoryboardViewMode, Studio, KINDS,
};
use crate::ui::ShellAction;
use eframe::egui::{self, vec2, Margin, RichText, Sense, Ui};
use krono_core::storyboard::{
    collect_shot_list, format_timecode_compact, shot_completion_counts, ShotListItem,
};

fn scene_label(item: &ShotListItem) -> String {
    format!(
        "{} · {}",
        format_timecode_compact(item.timecode.0),
        item.scene_title
    )
}
fn checklist(items: &[ShotListItem], s: &crate::i18n::Strings) -> String {
    items
        .iter()
        .map(|item| {
            let shot = &item.shot;
            let details = [shot.camera.trim(), shot.audio.trim()]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" / ");
            let suffix = if details.is_empty() {
                String::new()
            } else {
                format!(" ({details})")
            };
            format!(
                "- [{}] **[{}]** {} — {}{}",
                if shot.done { "x" } else { " " },
                shot_kind_label(shot.kind, s),
                scene_label(item),
                shot.note.trim(),
                suffix
            )
            .replace(['\r', '\n'], " ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn render(
    ui: &mut Ui,
    state: &mut StoryboardEditorState,
    studio: &mut Studio<'_>,
) -> bool {
    let (p, s) = (studio.p, studio.s);
    let (done, total) = shot_completion_counts(&state.doc);
    let mut dirty = false;
    let mut copy = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("✓ {done} / {total}"));
        ui.add(
            egui::ProgressBar::new(done as f32 / total.max(1) as f32)
                .desired_height(5.)
                .desired_width(88.)
                .fill(p.success),
        );
        ui.selectable_value(&mut state.shot_list_filter, None, s.sb_all);
        for kind in KINDS {
            ui.selectable_value(
                &mut state.shot_list_filter,
                Some(kind),
                shot_kind_label(kind, s),
            );
        }
        ui.toggle_value(&mut state.shot_list_pending_only, s.sb_pending);
        copy = ui.button(s.sb_copy_shots).clicked();
    });
    let items = collect_shot_list(
        &state.doc,
        state.shot_list_filter,
        state.shot_list_pending_only,
    );
    if items.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(32.);
            ui.weak(s.media_no_results);
        });
        return false;
    }
    if copy {
        studio
            .actions
            .push(ShellAction::CopyText(checklist(&items, s)).into());
        studio
            .actions
            .push(ShellAction::ToastInfo(s.copied_btn.into()).into());
    }
    ui.add_space(6.);
    egui::ScrollArea::vertical()
        .id_salt("sb_shots_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in items {
                ui.push_id(&item.shot_id, |ui| {
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6., 4.);
                                let shot =
                                    &mut state.doc.scenes[item.scene_idx].shots[item.shot_idx];
                                let check = ui.checkbox(&mut shot.done, "");
                                #[cfg(test)]
                                if item.scene_idx == 0 && item.shot_idx == 0 {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::unique("test_first_shot"),
                                            check.rect,
                                        )
                                    });
                                }
                                dirty |= check.changed();
                                ui.add(
                                    pill(
                                        shot_kind_label(shot.kind, s),
                                        p.token_colors(shot_kind_token(shot.kind)).2,
                                    )
                                    .sense(Sense::hover()),
                                );
                                let note = RichText::new(&shot.note);
                                ui.label(if shot.done {
                                    note.strikethrough().color(p.text_muted)
                                } else {
                                    note.color(p.text_primary)
                                });
                                for value in [&shot.camera, &shot.audio] {
                                    if !value.trim().is_empty() {
                                        ui.add(
                                            pill(value, p.text_secondary)
                                                .sense(Sense::hover())
                                                .truncate(),
                                        );
                                    }
                                }
                                media(
                                    ui,
                                    studio,
                                    item.scene_idx,
                                    item.shot_idx,
                                    shot.image_path.as_deref(),
                                );
                                ui.add_space((ui.available_size_before_wrap().x - 154.).max(0.));
                                if ui
                                    .add(pill(scene_label(&item), p.accent_text).truncate())
                                    .clicked()
                                {
                                    state.mode = StoryboardViewMode::Board;
                                    state.scroll_to_scene = Some(item.scene_idx);
                                }
                            });
                        });
                });
            }
        });
    dirty
}
