use crate::app::KronoApp;
use crate::i18n::Lang;
use crate::ui::{
    components::render_toasts,
    mobile_nav::render_mobile_bottom_bar,
    theme::ThemePalette,
    topbar::{render_recent_tabs_bar, render_topbar},
    LayoutClass, RecentTabItem, ShellAction, SyncUiState, TopbarDocContext, UiAction, ViewMode,
};
use eframe::egui::{self, Margin};

impl KronoApp {
    pub(super) fn render_titlebar_chrome(&self, root_ui: &mut egui::Ui) {
        let titlebar_sub = match self.view_mode {
            ViewMode::Editor => self.note.current_doc.frontmatter.title.clone(),
            ViewMode::Collection => self.active_collection.doc.title.clone(),
            ViewMode::Canvas => self.active_canvas.doc.title.clone(),
            ViewMode::Storyboard => self.active_storyboard.doc.title.clone(),
            ViewMode::English => self.config.localized_study_language(),
            _ => self
                .config
                .vault_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        crate::ui::titlebar::render_custom_titlebar(
            root_ui,
            &self.palette,
            self.config.language,
            &titlebar_sub,
            self.config.custom_titlebar,
        );
    }

    pub(super) fn render_mobile_bottom_bar_chrome(
        &self,
        root_ui: &mut egui::Ui,
        palette: &ThemePalette,
        lang: Lang,
        layout: LayoutClass,
        actions: &mut Vec<UiAction>,
    ) {
        if layout.is_mobile() {
            actions.extend(render_mobile_bottom_bar(
                root_ui,
                palette,
                lang,
                self.view_mode,
                self.responsive.mobile_showing_list,
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_topbar_chrome(
        &mut self,
        root_ui: &mut egui::Ui,
        palette: &ThemePalette,
        lang: Lang,
        layout: LayoutClass,
        sync_ui: SyncUiState<'_>,
        can_back: bool,
        can_forward: bool,
        recent_items: &[RecentTabItem],
        actions: &mut Vec<UiAction>,
    ) {
        if self.zen_mode {
            return;
        }
        let eff_sidebar_open = if layout.is_desktop() {
            self.config.sidebar_open
        } else {
            self.responsive.drawer_sidebar_open
        };
        let eff_inspector_open = if layout.is_desktop() {
            self.config.inspector_open
        } else {
            self.responsive.drawer_inspector_open
        };
        let topbar_doc = TopbarDocContext {
            selected_note_path: self.note.selected_path.as_deref(),
            note_title: &self.note.current_doc.frontmatter.title,
            note_dirty: self.note.dirty,
            active_collection_path: self.active_collection.path.as_deref(),
            collection_title: &self.active_collection.doc.title,
            collection_dirty: self.active_collection.dirty,
            collection_view: self.active_collection.active_view,
            active_canvas_path: self.active_canvas.path.as_deref(),
            canvas_title: &self.active_canvas.doc.title,
            canvas_dirty: self.active_canvas.dirty,
            notes: &self.vault.notes,
            collections: &self.vault.collections,
        };
        actions.extend(render_topbar(
            root_ui,
            palette,
            lang,
            layout,
            self.responsive.mobile_showing_list,
            eff_sidebar_open,
            eff_inspector_open,
            self.view_mode,
            &mut self.editor_mode,
            topbar_doc,
            sync_ui,
            can_back,
            can_forward,
        ));

        actions.extend(render_recent_tabs_bar(
            root_ui,
            palette,
            lang,
            layout,
            recent_items,
            self.view_mode,
        ));
    }

    pub(super) fn render_zen_footer_chrome(
        &self,
        root_ui: &mut egui::Ui,
        palette: &ThemePalette,
        lang: Lang,
        actions: &mut Vec<UiAction>,
    ) {
        if !self.zen_mode {
            return;
        }
        let (words, _) = krono_core::markdown::count_words(&self.note.current_doc.body);
        let goal = self.config.zen_daily_word_goal;
        egui::Panel::bottom("krono_zen_footer")
            .show_separator_line(false)
            .exact_size(32.0)
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_canvas)
                    .inner_margin(Margin::symmetric(20, 6)),
            )
            .show(root_ui, |ui| {
                ui.horizontal(|ui| {
                    let w_label = if lang == Lang::Ru {
                        format!("{words} слов")
                    } else {
                        format!("{words} words")
                    };
                    ui.label(
                        egui::RichText::new(w_label)
                            .font(crate::ui::theme::font_mono(11.5))
                            .color(palette.text_muted),
                    );
                    if goal > 0 {
                        ui.add_space(12.0);
                        let ratio = (words as f32 / goal as f32).clamp(0.0, 1.0);
                        let pct = ((words as f32 / goal as f32) * 100.0).round() as usize;
                        let (bar_r, _) =
                            ui.allocate_exact_size(egui::vec2(120.0, 6.0), egui::Sense::hover());
                        ui.painter().rect_filled(
                            bar_r,
                            egui::CornerRadius::same(3),
                            palette.bg_hover,
                        );
                        if ratio > 0.0 {
                            let fill_r = egui::Rect::from_min_size(
                                bar_r.min,
                                egui::vec2((bar_r.width() * ratio).max(4.0), bar_r.height()),
                            );
                            let bar_col = if words >= goal {
                                palette.success
                            } else {
                                palette.accent
                            };
                            ui.painter()
                                .rect_filled(fill_r, egui::CornerRadius::same(3), bar_col);
                        }
                        ui.add_space(8.0);
                        let s_i18n = crate::i18n::strings(lang);
                        ui.label(
                            egui::RichText::new(format!(
                                "{}: {words} / {goal} ({pct}%)",
                                s_i18n.zen_goal_label
                            ))
                            .font(crate::ui::theme::font_mono(11.0))
                            .color(if words >= goal {
                                palette.success
                            } else {
                                palette.text_muted
                            }),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let s_i18n = crate::i18n::strings(lang);
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(s_i18n.zen_exit_btn)
                                        .font(crate::ui::theme::font_medium(11.5))
                                        .color(palette.text_secondary),
                                )
                                .fill(palette.bg_elevated)
                                .corner_radius(egui::CornerRadius::same(6)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            actions.push(ShellAction::ToggleZenMode.into());
                        }
                    });
                });
            });
    }

    pub(super) fn render_toasts_chrome(&mut self, ctx: &egui::Context, palette: &ThemePalette) {
        crate::ui::clear_workspace_drag_frame(ctx);
        render_toasts(ctx, palette, &mut self.modals.toasts);
    }
}
