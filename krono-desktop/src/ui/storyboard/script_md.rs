use super::{
    format_scenes_count, link_actions, pill, StoryboardAction, StoryboardEditorState, Studio,
};
use crate::ui::theme::font_mono;
use eframe::egui::{self, vec2, Align, Layout, Margin, Sense, Ui};
use krono_core::storyboard::{
    apply_editable_markdown, format_duration_mmss, shot_completion_counts, total_duration_sec,
};

fn apply_draft(state: &mut StoryboardEditorState) -> bool {
    let mut candidate = state
        .md_base_doc
        .get_or_insert_with(|| state.doc.clone())
        .clone();
    state.md_draft_dirty = apply_editable_markdown(&mut candidate, &state.md_draft).is_err();
    if state.md_draft_dirty || candidate == state.doc {
        return false;
    }
    state.doc = candidate;
    true
}

pub(super) fn render(
    ui: &mut Ui,
    state: &mut StoryboardEditorState,
    studio: &mut Studio<'_>,
) -> bool {
    let (p, s) = (studio.p, studio.s);
    let mut dirty = false;
    egui::Frame::NONE
        .fill(p.bg_elevated)
        .corner_radius(8)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    pill(
                        format!("⇄ {}", s.sb_mode_board),
                        if state.md_draft_dirty {
                            p.warning
                        } else {
                            p.accent_text
                        },
                    )
                    .sense(Sense::hover()),
                );
                ui.small(format!(
                    "{} · {} {} · {}",
                    format_scenes_count(state.doc.scenes.len(), studio.lang),
                    s.sb_col_shots,
                    shot_completion_counts(&state.doc).1,
                    format_duration_mmss(total_duration_sec(&state.doc))
                ));
                ui.add_space((ui.available_size_before_wrap().x - 325.).max(0.));
                if ui.button(s.sb_link).clicked() {
                    studio
                        .actions
                        .push(StoryboardAction::SyncOrOpenLinkedMarkdown.into());
                }
                link_actions(ui, s, state.doc.linked_md_path.is_some(), studio.actions);
            });
        });
    if state.md_draft_dirty {
        ui.colored_label(p.warning, s.sb_conflict);
    }
    let height = (ui.available_height() - 30.).max(60.);
    egui::ScrollArea::vertical()
        .id_salt("sb_script_md_scroll")
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width().min(780.);
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(width, height),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(width);
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut state.md_draft)
                                .id(egui::Id::unique((
                                    "sb_script_editor",
                                    &state.path,
                                    state.md_sync_rev,
                                )))
                                .font(font_mono(13.5))
                                .desired_width(f32::INFINITY)
                                .min_size(vec2(width, height))
                                .frame(egui::Frame::NONE.inner_margin(16)),
                        );
                        if response.changed() {
                            dirty |= apply_draft(state);
                        }
                    },
                );
            });
        });
    ui.small(s.sb_md_hint);
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_shot_edits_preserve_original_metadata() {
        let mut state = StoryboardEditorState {
            doc: krono_core::storyboard::StoryboardDoc::new("Title", false),
            ..Default::default()
        };
        state.doc.scenes[0].shots[0].image_path = Some("frame.png".into());
        state.sync_md_draft_from_doc();
        let original = state.doc.clone();
        let md = state.md_draft.clone();
        for tag in [
            "**[A-roll]*",
            "**[A-roll]",
            "**[A-roll",
            "[A-roll]**",
            "ordinary prose",
        ] {
            state.md_draft = md.replace("**[A-roll]**", tag);
            assert!(!apply_draft(&mut state));
            assert!(state.md_draft_dirty);
            assert_eq!(state.doc, original);
        }
        // Deleting the shot line cleanly removes the shot; retyping it still restores metadata from md_base_doc.
        state.md_draft = md
            .lines()
            .filter(|l| !l.contains("sh_"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(apply_draft(&mut state));
        assert!(state.doc.scenes[0].shots.is_empty());
        state.md_draft = md;
        assert!(apply_draft(&mut state));
        assert!(!state.md_draft_dirty);
        assert_eq!(state.doc, original);
    }
}
