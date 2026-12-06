use super::{today_local, KronoApp};
use crate::i18n::{format_relative_time, strings};
use crate::storage::vault::{create_vault_folder, list_custom_templates};
use crate::ui::{
    board_view::render_board_view,
    canvas_view::render_canvas_view,
    collection_view::render_collection_view,
    command_palette::render_command_palette,
    components::{render_toasts, ToastKind},
    dialogs::{
        render_create_item_modal, render_create_subfolder_modal, render_delete_modal,
        render_rename_modal,
    },
    editor_view::render_editor_view,
    graph_view::render_graph_view,
    image_cache::render_image_lightbox,
    inspector::{render_inspector, render_inspector_drawer},
    mobile_nav::{render_mobile_bottom_bar, render_mobile_notes_list},
    motion::{anim_bool_eased, anim_since},
    scratchpad::render_scratchpad_viewport,
    settings::{render_settings_view, UpdateUiState},
    sidebar::{render_sidebar, render_sidebar_drawer},
    table_view::render_table_view,
    topbar::{render_recent_tabs_bar, render_topbar},
    vault_map_view::render_vault_map_view,
    CalendarUiState, CryptoAction, EditorDocState, EditorPrefs, LayoutClass, PagesTreeUiState,
    SettingsTab, ShellAction, SidebarModulesState, SyncUiState, TopbarDocContext, UiAction,
    VaultAction, ViewMode,
};
use eframe::egui::{self, Margin};
use krono_core::path::VaultFileKind;
use std::time::Instant;

impl KronoApp {
    pub(super) fn render_workspace_frame(&mut self, root_ui: &mut egui::Ui) {
        let ctx = &root_ui.ctx().clone();
        self.poll_tmdb_events();
        if self.config.editor_spellcheck {
            self.spellchecker.ensure_loaded();
            self.spellchecker.poll_ready();
        }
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

        let embedded_notes = if self.view_mode == ViewMode::Editor
            && self.editor_mode != crate::ui::EditorMode::Edit
        {
            Self::collect_embedded_notes_from_parts(
                &self.vault.notes,
                &self.config.vault_dir,
                &mut self.vault.embedded_notes_cache,
                &self.note.current_doc.body,
            )
        } else if self.view_mode == ViewMode::Canvas {
            let md_paths: Vec<String> = self
                .active_canvas
                .doc
                .nodes
                .iter()
                .filter(|n| n.kind == krono_core::canvas::CanvasNodeKind::File)
                .filter_map(|n| n.file.clone())
                .filter(|fp| {
                    krono_core::path::VaultFileKind::from_path(fp)
                        == Some(krono_core::path::VaultFileKind::Markdown)
                })
                .collect();
            self.collect_embedded_notes_for_paths(&md_paths)
        } else {
            std::collections::HashMap::new()
        };
        let layout = LayoutClass::from_width(ctx.viewport_rect().width());
        if layout != self.responsive.last_layout_class {
            self.responsive.drawer_sidebar_open = false;
            self.responsive.drawer_inspector_open = false;
            self.responsive.last_layout_class = layout;
        }

        let desktop_sidebar_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_sidebar_anim"),
            layout.is_desktop() && self.config.sidebar_open,
            0.18,
        );
        let drawer_sidebar_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_sidebar_drawer_anim"),
            layout == LayoutClass::Compact && self.responsive.drawer_sidebar_open,
            0.18,
        );
        let desktop_inspector_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_inspector_anim"),
            layout.is_desktop() && self.view_mode == ViewMode::Editor && self.config.inspector_open,
            0.18,
        );
        let drawer_inspector_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_inspector_drawer_anim"),
            !layout.is_desktop()
                && self.view_mode == ViewMode::Editor
                && self.responsive.drawer_inspector_open,
            0.18,
        );

        let palette = self.palette;
        let lang = self.config.language;
        let s = strings(lang);
        let sync_busy = self.sync_worker.is_busy();
        let sync_configured = self
            .config
            .is_github_configured(self.settings_ui.has_saved_github_token);
        let sync_status_text = if sync_busy {
            s.syncing_label.to_string()
        } else if !sync_configured {
            s.sync_not_configured.to_string()
        } else if let Some(ts) = self.sync_ui.last_sync_ts {
            format_relative_time(lang, ts)
        } else {
            s.synced_label.to_string()
        };

        let sync_ui = SyncUiState {
            busy: sync_busy,
            angle: self.sync_ui.sync_angle,
            configured: sync_configured,
            pending_changes: self.sync_ui.pending_sync_changes,
            status_text: &sync_status_text,
        };
        let can_back = self.can_nav_back();
        let can_forward = self.can_nav_forward();
        let recent_items = self.build_recent_tab_items();
        let vault_dir_snap = self.config.vault_dir.clone();
        let vault_counts = self.vault_counts();
        let today = today_local();
        let due_tasks_badge = self.due_tasks_badge_count(today);

        let mut actions = Vec::new();
        crate::ui::empty_state::set_frame_bg_art(ctx, self.config.bg_art_settings());

        // 1. Desktop Left Sidebar (smoothly animated width)
        if !self.zen_mode && layout.is_desktop() && desktop_sidebar_t > 0.02 {
            let mut sb_w = self.config.sidebar_width;
            let mut pages_ui = PagesTreeUiState {
                vault_revision: self.vault.vault_revision,
                filter: &mut self.sidebar.pages_filter,
                sort: &mut self.sidebar.pages_sort,
                filter_open: &mut self.sidebar.pages_filter_open,
                tree_tab: &mut self.sidebar.sidebar_tree_tab,
                show_system_folders: &mut self.config.sidebar_show_system_folders,
                tag_query: &mut self.sidebar.sidebar_tag_query,
                tag_mode: &mut self.sidebar.tag_filter_mode,
                active_tags: &self.sidebar.active_tag_filters,
                kb_nav: &mut self.sidebar.kb_nav,
            };
            let mut cal_ui = CalendarUiState {
                open: self.config.calendar_open,
                year: &mut self.sidebar.calendar_year,
                month: &mut self.sidebar.calendar_month,
                today,
                daily_dates: &self.vault.daily_dates,
            };
            actions.extend(render_sidebar(
                root_ui,
                &palette,
                lang,
                &mut sb_w,
                desktop_sidebar_t,
                &self.vault.notes,
                &self.vault.collections,
                &self.vault.vault_folders,
                &self.vault.tag_counts,
                self.note.selected_path.as_deref(),
                self.active_collection.path.as_deref(),
                self.active_canvas.path.as_deref(),
                &self.sidebar.active_tag_filters,
                &self.sidebar.expanded_folders,
                &self.config.pinned_folders,
                &self.config.folder_order,
                self.view_mode,
                &mut pages_ui,
                &mut cal_ui,
                sync_ui,
                due_tasks_badge,
                SidebarModulesState {
                    show_block: self.config.show_sidebar_modules,
                    show_media_library: self.config.show_module_media_library,
                    show_english: self.config.show_module_english,
                    show_storyboard: self.config.show_module_storyboard,
                    study_language: self.config.study_language.clone(),
                    nav_tasks: self.config.nav_show_tasks,
                    nav_graph: self.config.nav_show_graph,
                    nav_overview: self.config.nav_show_overview,
                    custom_titlebar: self.config.custom_titlebar,
                },
            ));
            if desktop_sidebar_t > 0.99 && (sb_w - self.config.sidebar_width).abs() > 1.0 {
                self.config.sidebar_width = sb_w;
            }
        }

        // 2. Mobile Bottom Tab Bar (declared BEFORE CentralPanel so it reserves bottom inset)
        if layout.is_mobile() {
            actions.extend(render_mobile_bottom_bar(
                root_ui,
                &palette,
                lang,
                self.view_mode,
                self.responsive.mobile_showing_list,
            ));
        }

        // 3. Top Bar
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
        if !self.zen_mode {
            actions.extend(render_topbar(
                root_ui,
                &palette,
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
                &palette,
                lang,
                layout,
                &recent_items,
                self.view_mode,
            ));
        }

        let prev_lg_depth = self.note.local_graph_depth;

        // 4. Desktop Right Inspector (smoothly animated panel, hidden by default)
        if !self.zen_mode && layout.is_desktop() && desktop_inspector_t > 0.02 {
            let current_full_md = if self.history.active_tab
                == crate::ui::history_view::InspectorTab::History
                && self.history.selected_content.is_some()
            {
                self.note.current_doc.serialize()
            } else {
                String::new()
            };
            actions.extend(render_inspector(
                root_ui,
                &palette,
                lang,
                desktop_inspector_t,
                self.note.selected_path.as_deref(),
                &self.note.current_doc.body,
                &self.note.cached_headings,
                &self.note.cached_backlinks,
                &self.note.cached_outgoing,
                &self.note.local_graph_data,
                &mut self.note.local_graph_depth,
                &current_full_md,
                &mut self.history,
            ));
        }

        // 5. Central Panel
        let inner_pad = match layout {
            LayoutClass::Mobile => match self.view_mode {
                ViewMode::Editor if self.responsive.mobile_showing_list => {
                    Margin::symmetric(12, 10)
                }
                ViewMode::Editor => Margin::symmetric(14, 8),
                ViewMode::Graph | ViewMode::Canvas | ViewMode::Overview => Margin::same(0),
                ViewMode::Board | ViewMode::Collection => Margin {
                    left: 12,
                    right: 12,
                    top: 10,
                    bottom: 4,
                },
                ViewMode::Table | ViewMode::Tasks => Margin::symmetric(12, 10),
                ViewMode::Storyboard | ViewMode::English => Margin::symmetric(12, 10),
                ViewMode::Settings => Margin::symmetric(10, 10),
            },
            LayoutClass::Compact => match self.view_mode {
                ViewMode::Editor => Margin::symmetric(16, 12),
                ViewMode::Graph | ViewMode::Canvas | ViewMode::Overview => Margin::same(0),
                ViewMode::Board | ViewMode::Collection => Margin {
                    left: 16,
                    right: 16,
                    top: 14,
                    bottom: 6,
                },
                ViewMode::Table | ViewMode::Tasks => Margin::same(16),
                ViewMode::Storyboard | ViewMode::English => Margin::symmetric(16, 12),
                ViewMode::Settings => Margin::symmetric(16, 14),
            },
            LayoutClass::Desktop => match self.view_mode {
                ViewMode::Editor => Margin::symmetric(20, 14),
                ViewMode::Graph | ViewMode::Canvas | ViewMode::Overview => Margin::same(0),
                ViewMode::Board | ViewMode::Collection => Margin {
                    left: 22,
                    right: 22,
                    top: 18,
                    bottom: 6,
                },
                ViewMode::Table | ViewMode::Tasks => Margin::same(22),
                ViewMode::Storyboard | ViewMode::English => Margin::symmetric(20, 14),
                ViewMode::Settings => Margin::symmetric(24, 20),
            },
        };
        let prefs = EditorPrefs {
            font_size: self.config.editor_font_size,
            heading_serif: self.config.heading_serif,
            max_width: self.config.editor_width.max_px(),
            show_footer: self.config.show_editor_footer,
            md_slash_menu: self.config.md_slash_menu,
            md_wikilink_autocomplete: self.config.md_wikilink_autocomplete,
            md_auto_lists: self.config.md_auto_lists,
            md_auto_pairs: self.config.md_auto_pairs,
            spellcheck: self.config.editor_spellcheck,
            md_show_toolbar: self.config.md_show_toolbar && !self.zen_mode,
            md_show_minimap: self.config.md_show_minimap && !self.zen_mode,
            md_slash_trigger: self.config.md_slash_trigger,
            zen_mode: self.zen_mode,
            pane_salt: "",
        };
        let last_sync_info = self.sync_ui.last_sync_ts.map(|ts| {
            let rel = format_relative_time(lang, ts);
            match &self.sync_ui.last_sync_commit {
                Some(sha) if sha.len() >= 7 => format!("{rel} ({})", &sha[..7]),
                _ => rel,
            }
        });

        let view_t = anim_since(ctx, self.input.view_anim_at, 0.15);
        let note_t = anim_since(ctx, self.input.note_anim_at, 0.15);
        let tab_anim_t = anim_since(ctx, self.input.settings_tab_anim_at, 0.15);

        let today = today_local();
        let available_boards: Vec<(String, String)> = self
            .vault
            .collections
            .iter()
            .filter(|c| c.kind == VaultFileKind::Board)
            .map(|c| (c.path.clone(), c.title.clone()))
            .collect();

        if self.zen_mode {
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
                        let w_label = if lang == crate::i18n::Lang::Ru {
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
                            let (bar_r, _) = ui
                                .allocate_exact_size(egui::vec2(120.0, 6.0), egui::Sense::hover());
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
                                ui.painter().rect_filled(
                                    fill_r,
                                    egui::CornerRadius::same(3),
                                    bar_col,
                                );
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

        let right_embedded_notes = match self.split.right {
            Some(super::split::SplitContent::Note(ref sn))
                if sn.editor_mode != crate::ui::EditorMode::Edit =>
            {
                Self::collect_embedded_notes_from_parts(
                    &self.vault.notes,
                    &self.config.vault_dir,
                    &mut self.vault.embedded_notes_cache,
                    &sn.doc.body,
                )
            }
            _ => std::collections::HashMap::new(),
        };

        let mut right_pane_actions: Vec<UiAction> = Vec::new();
        let split_active = !self.zen_mode
            && !layout.is_mobile()
            && self.split.right.is_some()
            && super::split::split_capable(self.view_mode);
        let is_empty_state = !split_active
            && match self.view_mode {
                ViewMode::Editor => {
                    !(layout.is_mobile() && self.responsive.mobile_showing_list)
                        && self.note.selected_path.is_none()
                }
                ViewMode::Collection => self.active_collection.path.is_none(),
                ViewMode::Canvas => self.active_canvas.path.is_none(),
                _ => false,
            };

        let panel_margin = if split_active {
            Margin::same(6)
        } else if is_empty_state {
            Margin::same(0)
        } else {
            inner_pad
        };

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_canvas)
                    .inner_margin(panel_margin),
            )
            .show(root_ui, |ui| {
                let inner_rect = ui.max_rect();
                let panel_outer = egui::Rect::from_min_max(
                    egui::pos2(
                        inner_rect.left() - panel_margin.left as f32,
                        inner_rect.top() - panel_margin.top as f32,
                    ),
                    egui::pos2(
                        inner_rect.right() + panel_margin.right as f32,
                        inner_rect.bottom() + panel_margin.bottom as f32,
                    ),
                );
                let bg_scale = if is_empty_state { 1.0 } else { 0.52 };
                crate::ui::empty_state::paint_ambient_bg_if_everywhere(
                    ui,
                    &palette,
                    panel_outer,
                    bg_scale,
                );
                let mut left_rect_opt: Option<egui::Rect> = None;
                let mut right_rect_opt: Option<egui::Rect> = None;
                if split_active {
                    let avail = ui.available_rect_before_wrap();
                    let ratio = self.split.ratio.clamp(0.25, 0.75);
                    let sep_w = 6.0;
                    let left_w = ((avail.width() - sep_w) * ratio).max(200.0);
                    let l_rect =
                        egui::Rect::from_min_size(avail.min, egui::vec2(left_w, avail.height()));
                    let s_rect = egui::Rect::from_min_size(
                        egui::pos2(l_rect.right(), avail.top()),
                        egui::vec2(sep_w, avail.height()),
                    );
                    let r_rect = egui::Rect::from_min_max(
                        egui::pos2(s_rect.right(), avail.top()),
                        avail.max,
                    );

                    let sep_resp = ui
                        .interact(
                            s_rect,
                            egui::Id::unique("krono_split_divider"),
                            egui::Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if sep_resp.dragged() {
                        if let Some(pos) = ctx.pointer_interact_pos() {
                            let usable = (avail.width() - sep_w).max(1.0);
                            self.split.ratio = ((pos.x - avail.left()) / usable).clamp(0.25, 0.75);
                        }
                    }
                    let line_col = if sep_resp.hovered() || sep_resp.dragged() {
                        palette.accent
                    } else {
                        palette.border_hairline
                    };
                    let line_w = if sep_resp.hovered() || sep_resp.dragged() {
                        2.0_f32
                    } else {
                        1.0_f32
                    };
                    ui.painter().line_segment(
                        [
                            egui::pos2(s_rect.center().x, s_rect.top()),
                            egui::pos2(s_rect.center().x, s_rect.bottom()),
                        ],
                        egui::Stroke::new(line_w, line_col),
                    );

                    if ctx.input(|i| i.pointer.primary_pressed()) {
                        if let Some(pos) = ctx.pointer_interact_pos() {
                            if l_rect.contains(pos) {
                                self.split.active_pane = super::split::SplitPane::Left;
                            } else if r_rect.contains(pos) {
                                self.split.active_pane = super::split::SplitPane::Right;
                            }
                        }
                    }
                    left_rect_opt = Some(l_rect);
                    right_rect_opt = Some(r_rect);
                }

                let is_left_active = self.split.active_pane == super::split::SplitPane::Left;
                let mut render_left_pane = |ui: &mut egui::Ui| match self.view_mode {
                    ViewMode::Editor => {
                        if layout.is_mobile() && self.responsive.mobile_showing_list {
                            let mut pages_ui = PagesTreeUiState {
                                vault_revision: self.vault.vault_revision,
                                filter: &mut self.sidebar.pages_filter,
                                sort: &mut self.sidebar.pages_sort,
                                filter_open: &mut self.sidebar.pages_filter_open,
                                tree_tab: &mut self.sidebar.sidebar_tree_tab,
                                show_system_folders: &mut self.config.sidebar_show_system_folders,
                                tag_query: &mut self.sidebar.sidebar_tag_query,
                                tag_mode: &mut self.sidebar.tag_filter_mode,
                                active_tags: &self.sidebar.active_tag_filters,
                                kb_nav: &mut self.sidebar.kb_nav,
                            };
                            let mut cal_ui = CalendarUiState {
                                open: self.config.calendar_open,
                                year: &mut self.sidebar.calendar_year,
                                month: &mut self.sidebar.calendar_month,
                                today,
                                daily_dates: &self.vault.daily_dates,
                            };
                            actions.extend(render_mobile_notes_list(
                                ctx,
                                ui,
                                &palette,
                                lang,
                                &self.vault.notes,
                                &self.vault.collections,
                                &self.vault.vault_folders,
                                &self.vault.tag_counts,
                                self.note.selected_path.as_deref(),
                                self.active_collection.path.as_deref(),
                                self.active_canvas.path.as_deref(),
                                &self.sidebar.active_tag_filters,
                                &self.sidebar.expanded_folders,
                                &mut pages_ui,
                                &mut cal_ui,
                            ));
                        } else if self.note.selected_path.is_none() {
                            let recent = self.build_empty_recent_entries();
                            actions.extend(crate::ui::empty_state::render_empty_state(
                                ui, &palette, lang, &recent,
                            ));
                        } else if self.is_current_note_locked() {
                            if let Some(ref lp) = self.note.selected_path {
                                crate::ui::vault_modals::render_locked_note_overlay(
                                    ui,
                                    &palette,
                                    lang,
                                    lp,
                                    &mut actions,
                                );
                            }
                        } else {
                            let doc_state = EditorDocState {
                                selected_path: self.note.selected_path.as_deref(),
                                title: &mut self.note.current_doc.frontmatter.title,
                                status: &mut self.note.current_doc.frontmatter.status,
                                tags: &mut self.note.current_doc.frontmatter.tags,
                                pinned: &mut self.note.current_doc.frontmatter.pinned,
                                extra_lines: &mut self.note.current_doc.frontmatter.extra_lines,
                                body: &mut self.note.current_doc.body,
                                modified: self.note.current_modified,
                                external_conflict: self.note.external_conflict,
                            };
                            if self.note.start_at_top_next {
                                self.note.start_at_top_next = false;
                                self.note.focus_body_next = true;
                                let ed_id = crate::ui::editor_view::editor_pane_id(prefs.pane_salt);
                                ctx.data_mut(|d| {
                                    d.insert_temp(ed_id.with("pending_restore_cursor"), 0usize)
                                });
                            }
                            actions.extend(render_editor_view(
                                ui,
                                &palette,
                                lang,
                                layout,
                                doc_state,
                                &mut self.note.new_tag_input,
                                &mut self.note.adding_tag,
                                self.editor_mode,
                                prefs,
                                &self.config.custom_slash_snippets,
                                &self.vault.notes,
                                &mut self.note.focus_title_next,
                                &mut self.note.focus_body_next,
                                note_t.min(view_t),
                                &self.vault.resolved_titles,
                                self.note.copied_code_hash,
                                &self.config.vault_dir,
                                &mut self.image_cache,
                                &self.vault.embedded_boards,
                                &available_boards,
                                &embedded_notes,
                                &mut self.spellchecker,
                                today,
                            ));
                        }
                    }
                    ViewMode::Tasks => {
                        if view_t < 0.99 {
                            ui.add_space((1.0 - view_t) * 6.0);
                        }
                        actions.extend(crate::ui::tasks_view::render_tasks_view(
                            ui,
                            &palette,
                            lang,
                            layout,
                            today,
                            self.vault.vault_revision,
                            &self.vault.vault_tasks,
                            &mut self.tasks_view_state,
                        ));
                    }
                    ViewMode::Table => {
                        if view_t < 0.99 {
                            ui.add_space((1.0 - view_t) * 6.0);
                        }
                        actions.extend(render_table_view(
                            ui,
                            &palette,
                            lang,
                            layout,
                            &self.vault.notes,
                            &mut self.table_ui.filter_query,
                            &mut self.table_ui.status_filter,
                            &self.sidebar.active_tag_filters,
                            self.sidebar.tag_filter_mode,
                            &mut self.table_ui.sort,
                            &mut self.table_ui.col_widths,
                        ));
                    }
                    ViewMode::Board => {
                        if view_t < 0.99 {
                            ui.add_space((1.0 - view_t) * 6.0);
                        }
                        let mut board_tags: Vec<String> = self
                            .vault
                            .tag_counts
                            .iter()
                            .map(|(t, _)| t.clone())
                            .collect();
                        board_tags.sort_by_key(|a| a.to_lowercase());
                        actions.extend(render_board_view(
                            ui,
                            &palette,
                            lang,
                            layout,
                            &mut self.responsive.mobile_board_tab,
                            &self.vault.notes,
                            &self.sidebar.active_tag_filters,
                            self.sidebar.tag_filter_mode,
                            &mut self.board_ui.quick_add_status,
                            &mut self.board_ui.quick_add_title,
                            &mut self.board_ui.quick_add_tags,
                            &mut self.board_ui.quick_add_tag_input,
                            &board_tags,
                            &mut self.board_ui.sort,
                        ));
                    }
                    ViewMode::Graph => {
                        actions.extend(render_graph_view(
                            ctx,
                            ui,
                            &palette,
                            lang,
                            layout,
                            self.vault.vault_revision,
                            &self.vault.notes,
                            &self.vault.collections,
                            &self.vault.all_links,
                            &mut self.graph_state,
                        ));
                    }
                    ViewMode::Overview => {
                        if self.vault_map.layout_loaded_for.as_deref()
                            != Some(self.config.vault_dir.as_path())
                        {
                            let offsets = crate::storage::vault::load_vault_map_layout(
                                &self.config.vault_dir,
                            );
                            self.vault_map
                                .apply_loaded_layout(self.config.vault_dir.clone(), offsets);
                        }
                        actions.extend(render_vault_map_view(
                            ctx,
                            ui,
                            &palette,
                            lang,
                            layout,
                            self.vault.vault_revision,
                            &mut self.vault_map,
                            &self.vault.notes,
                            &self.vault.collections,
                            &self.vault.all_links,
                        ));
                    }
                    ViewMode::Collection => {
                        if self.active_collection.path.is_none() {
                            let recent = self.build_empty_recent_entries();
                            actions.extend(crate::ui::empty_state::render_empty_state(
                                ui, &palette, lang, &recent,
                            ));
                        } else {
                            if view_t < 0.99 {
                                ui.add_space((1.0 - view_t) * 6.0);
                            }
                            actions.extend(render_collection_view(
                                ctx,
                                ui,
                                &palette,
                                lang,
                                layout,
                                today,
                                &mut self.active_collection,
                                &self.vault.notes,
                                &mut self.cover_cache,
                                self.settings_ui.has_saved_tmdb_token,
                            ));
                        }
                    }
                    ViewMode::Canvas => {
                        if self.active_canvas.path.is_none() {
                            let recent = self.build_empty_recent_entries();
                            actions.extend(crate::ui::empty_state::render_empty_state(
                                ui, &palette, lang, &recent,
                            ));
                        } else {
                            let canvas_md_ctx = crate::ui::canvas_view::CanvasMarkdownCtx {
                                today,
                                heading_serif: self.config.heading_serif,
                                resolved_titles: &self.vault.resolved_titles,
                                copied_code_hash: self.note.copied_code_hash,
                                embedded_boards: &self.vault.embedded_boards,
                                available_boards: &available_boards,
                                embedded_notes: &embedded_notes,
                            };
                            actions.extend(render_canvas_view(
                                ctx,
                                ui,
                                &palette,
                                lang,
                                layout,
                                &mut self.active_canvas,
                                &self.vault.notes,
                                &self.vault.collections,
                                &self.config.vault_dir,
                                &mut self.image_cache,
                                &canvas_md_ctx,
                            ));
                        }
                    }
                    ViewMode::Storyboard => {
                        if self.active_storyboard.path.is_none() {
                            self.ensure_storyboard_library_summaries();
                        }
                        let storyboards: Vec<&crate::storage::index::CollectionMeta> = self
                            .vault
                            .collections
                            .iter()
                            .filter(|c| c.kind == krono_core::path::VaultFileKind::Storyboard)
                            .collect();
                        actions.extend(crate::ui::storyboard::render_storyboard_view(
                            ui,
                            &palette,
                            lang,
                            &mut self.active_storyboard,
                            &storyboards,
                        ));
                    }
                    ViewMode::English => {
                        if self.active_english.tab == crate::ui::english::state::EnglishTab::Lessons
                        {
                            self.ensure_english_lesson_vocab_cache();
                        }
                        let study_title = self.config.localized_study_language();
                        let canvas_md_ctx = crate::ui::canvas_view::CanvasMarkdownCtx {
                            today,
                            heading_serif: self.config.heading_serif,
                            resolved_titles: &self.vault.resolved_titles,
                            copied_code_hash: self.note.copied_code_hash,
                            embedded_boards: &self.vault.embedded_boards,
                            available_boards: &available_boards,
                            embedded_notes: &embedded_notes,
                        };
                        let hub_ctx = crate::ui::english::EnglishHubCtx {
                            lang,
                            layout,
                            study_title: &study_title,
                            notes: &self.vault.notes,
                            collections: &self.vault.collections,
                            vault_dir: &self.config.vault_dir,
                            canvas_md_ctx: &canvas_md_ctx,
                        };
                        actions.extend(crate::ui::english::render_english_hub(
                            ctx,
                            ui,
                            &palette,
                            &hub_ctx,
                            &mut self.active_english,
                            &mut self.active_canvas,
                            &mut self.image_cache,
                        ));
                    }
                    ViewMode::Settings => {
                        let prev_tab = self.settings_ui.tab;
                        let custom_templates: &[crate::storage::vault::CustomTemplateInfo] =
                            if self.settings_ui.tab == SettingsTab::Editor {
                                let vault_dir = &self.config.vault_dir;
                                self.vault
                                    .cached_custom_templates
                                    .get_or_insert_with(|| list_custom_templates(vault_dir))
                                    .as_slice()
                            } else {
                                &[]
                            };
                        actions.extend(render_settings_view(
                            ui,
                            &palette,
                            &mut self.config,
                            &mut self.settings_ui.tab,
                            tab_anim_t,
                            &mut self.settings_ui.vault_draft,
                            self.settings_ui.has_saved_github_token,
                            &mut self.settings_ui.token_replace_mode,
                            &mut self.settings_ui.token_draft,
                            self.settings_ui.has_saved_tmdb_token,
                            &mut self.settings_ui.tmdb_token_replace_mode,
                            &mut self.settings_ui.tmdb_token_draft,
                            &self.settings_ui.test_feedback,
                            last_sync_info.as_deref(),
                            sync_busy,
                            vault_counts,
                            &mut self.settings_ui.snippet_draft.trigger,
                            &mut self.settings_ui.snippet_draft.label,
                            &mut self.settings_ui.snippet_draft.content,
                            &self.asset_audit,
                            &mut self.asset_audit_only_unused,
                            &vault_dir_snap,
                            custom_templates,
                            &mut self.image_cache,
                            &mut self.settings_ui.recording_shortcut,
                            UpdateUiState {
                                checking: self.update_worker.is_checking(),
                                installing: self.update_worker.is_installing(),
                                available: self.available_update.as_ref(),
                                status_msg: self.update_status_msg.as_deref(),
                            },
                        ));
                        if self.settings_ui.tab != prev_tab {
                            self.input.settings_tab_anim_at = Some(Instant::now());
                            if self.settings_ui.tab == SettingsTab::Storage {
                                actions.push(VaultAction::RefreshAssetAudit.into());
                            }
                        }
                    }
                };

                if let (Some(l_rect), Some(r_rect)) = (left_rect_opt, right_rect_opt) {
                    let mut left_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(l_rect.shrink(4.0))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    left_ui.set_clip_rect(l_rect);
                    render_left_pane(&mut left_ui);

                    // Pane frame highlight (Left)
                    let l_stroke = if is_left_active {
                        egui::Stroke::new(
                            1.0_f32,
                            crate::ui::motion::with_alpha(palette.accent, 0.45),
                        )
                    } else {
                        egui::Stroke::new(1.0_f32, palette.border_hairline)
                    };
                    ui.painter().rect_stroke(
                        l_rect,
                        egui::CornerRadius::same(6),
                        l_stroke,
                        egui::StrokeKind::Inside,
                    );
                    if is_left_active {
                        ui.painter().line_segment(
                            [
                                egui::pos2(l_rect.left() + 6.0, l_rect.top() + 1.0),
                                egui::pos2(l_rect.right() - 6.0, l_rect.top() + 1.0),
                            ],
                            egui::Stroke::new(2.0_f32, palette.accent),
                        );
                    }

                    // Right pane
                    let right_prefs = EditorPrefs {
                        pane_salt: "right",
                        ..prefs
                    };
                    let mut right_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(r_rect.shrink(4.0))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    right_ui.set_clip_rect(r_rect);
                    let s_i18n = crate::i18n::strings(lang);
                    right_ui.push_id("krono_split_right_pane", |ui| {
                        if let Some(ref mut right_content) = self.split.right {
                            // Slim 28px right pane header
                            ui.horizontal(|ui| {
                                ui.set_height(26.0);
                                let (r_icon, r_title, r_dirty) = match right_content {
                                    super::split::SplitContent::Note(n) => (
                                        crate::ui::icons::Icon::Document,
                                        n.doc.frontmatter.title.clone(),
                                        n.dirty,
                                    ),
                                    super::split::SplitContent::Collection(c) => (
                                        match c.active_view {
                                            krono_core::collection::CollectionViewKind::Board => {
                                                crate::ui::icons::Icon::Board
                                            }
                                            krono_core::collection::CollectionViewKind::Table => {
                                                crate::ui::icons::Icon::Table
                                            }
                                            krono_core::collection::CollectionViewKind::Gallery => {
                                                crate::ui::icons::Icon::Image
                                            }
                                        },
                                        c.doc.title.clone(),
                                        c.dirty,
                                    ),
                                };
                                let (ir, _) = ui.allocate_exact_size(
                                    egui::vec2(14.0, 14.0),
                                    egui::Sense::hover(),
                                );
                                crate::ui::icons::draw_icon(
                                    ui.painter(),
                                    ir,
                                    r_icon,
                                    palette.accent_text,
                                );
                                let show_title = if r_title.trim().is_empty() {
                                    s_i18n.untitled_hint.to_string()
                                } else {
                                    r_title.trim().to_string()
                                };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(show_title)
                                            .font(crate::ui::theme::font_medium(12.5))
                                            .color(palette.text_primary),
                                    )
                                    .truncate(),
                                );
                                if r_dirty {
                                    crate::ui::components::paint_badge_dot(
                                        ui.painter(),
                                        ui.cursor().left_center() + egui::vec2(4.0, 0.0),
                                        palette.warning,
                                    );
                                }

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if crate::ui::components::icon_button(
                                            ui,
                                            &palette,
                                            crate::ui::icons::Icon::Close,
                                            s_i18n.split_close_btn,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            right_pane_actions.push(ShellAction::CloseSplit.into());
                                        }
                                        if let super::split::SplitContent::Note(ref mut sn) =
                                            right_content
                                        {
                                            for (m, lbl) in [
                                                (crate::ui::EditorMode::Read, s_i18n.mode_read),
                                                (crate::ui::EditorMode::Edit, s_i18n.mode_edit),
                                            ] {
                                                let active = sn.editor_mode == m;
                                                if ui
                                                    .selectable_label(
                                                        active,
                                                        egui::RichText::new(lbl).font(
                                                            crate::ui::theme::font_medium(11.0),
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    sn.editor_mode = m;
                                                }
                                            }
                                        }
                                    },
                                );
                            });
                            crate::ui::components::hairline_h(ui, &palette);
                            ui.add_space(4.0);

                            match right_content {
                                super::split::SplitContent::Note(ref mut sn) => {
                                    let doc_state = EditorDocState {
                                        selected_path: Some(sn.path.as_str()),
                                        title: &mut sn.doc.frontmatter.title,
                                        status: &mut sn.doc.frontmatter.status,
                                        tags: &mut sn.doc.frontmatter.tags,
                                        pinned: &mut sn.doc.frontmatter.pinned,
                                        extra_lines: &mut sn.doc.frontmatter.extra_lines,
                                        body: &mut sn.doc.body,
                                        modified: sn.modified,
                                        external_conflict: sn.external_conflict,
                                    };
                                    right_pane_actions.extend(render_editor_view(
                                        ui,
                                        &palette,
                                        lang,
                                        LayoutClass::Compact,
                                        doc_state,
                                        &mut sn.new_tag_input,
                                        &mut sn.adding_tag,
                                        sn.editor_mode,
                                        right_prefs,
                                        &self.config.custom_slash_snippets,
                                        &self.vault.notes,
                                        &mut sn.focus_title_next,
                                        &mut sn.focus_body_next,
                                        1.0,
                                        &self.vault.resolved_titles,
                                        self.note.copied_code_hash,
                                        &self.config.vault_dir,
                                        &mut self.image_cache,
                                        &self.vault.embedded_boards,
                                        &available_boards,
                                        &right_embedded_notes,
                                        &mut self.spellchecker,
                                        today,
                                    ));
                                }
                                super::split::SplitContent::Collection(ref mut sc) => {
                                    right_pane_actions.extend(render_collection_view(
                                        ctx,
                                        ui,
                                        &palette,
                                        lang,
                                        LayoutClass::Compact,
                                        today,
                                        sc,
                                        &self.vault.notes,
                                        &mut self.cover_cache,
                                        self.settings_ui.has_saved_tmdb_token,
                                    ));
                                }
                            }
                        }
                    });

                    // Pane frame highlight (Right)
                    let r_stroke = if !is_left_active {
                        egui::Stroke::new(
                            1.0_f32,
                            crate::ui::motion::with_alpha(palette.accent, 0.45),
                        )
                    } else {
                        egui::Stroke::new(1.0_f32, palette.border_hairline)
                    };
                    ui.painter().rect_stroke(
                        r_rect,
                        egui::CornerRadius::same(6),
                        r_stroke,
                        egui::StrokeKind::Inside,
                    );
                    if !is_left_active {
                        ui.painter().line_segment(
                            [
                                egui::pos2(r_rect.left() + 6.0, r_rect.top() + 1.0),
                                egui::pos2(r_rect.right() - 6.0, r_rect.top() + 1.0),
                            ],
                            egui::Stroke::new(2.0_f32, palette.accent),
                        );
                    }
                } else {
                    render_left_pane(ui);
                }

                if !layout.is_mobile()
                    && matches!(self.view_mode, ViewMode::Editor | ViewMode::Collection)
                {
                    let central_rect = ui.max_rect();
                    let split_drop_rect = egui::Rect::from_min_max(
                        egui::pos2(central_rect.center().x, central_rect.top()),
                        central_rect.max,
                    );
                    if let Some(drag) = crate::ui::active_workspace_drag(ctx) {
                        if drag.kind != krono_core::path::VaultFileKind::Canvas
                            && ctx
                                .pointer_hover_pos()
                                .is_some_and(|pos| split_drop_rect.contains(pos))
                        {
                            let lp = ctx.layer_painter(egui::LayerId::new(
                                egui::Order::Foreground,
                                egui::Id::unique("split_drop_zone_overlay"),
                            ));
                            let zone = split_drop_rect.shrink(8.0);
                            lp.rect_filled(
                                zone,
                                egui::CornerRadius::same(10),
                                crate::ui::motion::with_alpha(palette.accent, 0.12),
                            );
                            lp.rect_stroke(
                                zone,
                                egui::CornerRadius::same(10),
                                egui::Stroke::new(1.8_f32, palette.accent),
                                egui::StrokeKind::Inside,
                            );
                            let drop_lbl = match lang {
                                crate::i18n::Lang::Ru => "Открыть справа в Split View",
                                crate::i18n::Lang::En => "Drop to open in Split View",
                            };
                            let g = ctx.fonts_mut(|f| {
                                f.layout_no_wrap(
                                    drop_lbl.to_string(),
                                    crate::ui::theme::font_semibold(13.0),
                                    palette.accent_text,
                                )
                            });
                            let badge_r = egui::Rect::from_center_size(
                                zone.center(),
                                egui::vec2(g.size().x + 28.0, 34.0),
                            );
                            lp.rect_filled(
                                badge_r,
                                egui::CornerRadius::same(8),
                                palette.bg_elevated,
                            );
                            lp.rect_stroke(
                                badge_r,
                                egui::CornerRadius::same(8),
                                egui::Stroke::new(1.0_f32, palette.accent),
                                egui::StrokeKind::Inside,
                            );
                            lp.galley(
                                egui::pos2(
                                    badge_r.center().x - g.size().x * 0.5,
                                    badge_r.center().y - g.size().y * 0.5,
                                ),
                                g,
                                palette.accent_text,
                            );
                        }
                    }
                    if let Some(drop) = crate::ui::take_workspace_drop_in(ctx, split_drop_rect) {
                        match drop.payload.kind {
                            krono_core::path::VaultFileKind::Board
                            | krono_core::path::VaultFileKind::Table => {
                                actions.push(
                                    ShellAction::OpenInSplit(crate::ui::NavTarget::Collection(
                                        drop.payload.path,
                                    ))
                                    .into(),
                                );
                            }
                            krono_core::path::VaultFileKind::Markdown
                            | krono_core::path::VaultFileKind::EncryptedMarkdown => {
                                actions.push(
                                    ShellAction::OpenInSplit(crate::ui::NavTarget::Note(
                                        drop.payload.path,
                                    ))
                                    .into(),
                                );
                            }
                            _ => {}
                        }
                    }
                }
            });

        if !right_pane_actions.is_empty() {
            self.handle_right_pane_actions(ctx, right_pane_actions);
        }

        // 6. Overlay Drawers for Compact & Mobile viewports (AFTER CentralPanel)
        if layout == LayoutClass::Compact && drawer_sidebar_t > 0.02 {
            let mut pages_ui = PagesTreeUiState {
                vault_revision: self.vault.vault_revision,
                filter: &mut self.sidebar.pages_filter,
                sort: &mut self.sidebar.pages_sort,
                filter_open: &mut self.sidebar.pages_filter_open,
                tree_tab: &mut self.sidebar.sidebar_tree_tab,
                show_system_folders: &mut self.config.sidebar_show_system_folders,
                tag_query: &mut self.sidebar.sidebar_tag_query,
                tag_mode: &mut self.sidebar.tag_filter_mode,
                active_tags: &self.sidebar.active_tag_filters,
                kb_nav: &mut self.sidebar.kb_nav,
            };
            let mut cal_ui = CalendarUiState {
                open: self.config.calendar_open,
                year: &mut self.sidebar.calendar_year,
                month: &mut self.sidebar.calendar_month,
                today,
                daily_dates: &self.vault.daily_dates,
            };
            let (d_actions, dismissed) = render_sidebar_drawer(
                ctx,
                &palette,
                lang,
                drawer_sidebar_t,
                &self.vault.notes,
                &self.vault.collections,
                &self.vault.vault_folders,
                &self.vault.tag_counts,
                self.note.selected_path.as_deref(),
                self.active_collection.path.as_deref(),
                self.active_canvas.path.as_deref(),
                &self.sidebar.active_tag_filters,
                &self.sidebar.expanded_folders,
                &self.config.pinned_folders,
                &self.config.folder_order,
                self.view_mode,
                &mut pages_ui,
                &mut cal_ui,
                sync_ui,
                due_tasks_badge,
                SidebarModulesState {
                    show_block: self.config.show_sidebar_modules,
                    show_media_library: self.config.show_module_media_library,
                    show_english: self.config.show_module_english,
                    show_storyboard: self.config.show_module_storyboard,
                    study_language: self.config.study_language.clone(),
                    nav_tasks: self.config.nav_show_tasks,
                    nav_graph: self.config.nav_show_graph,
                    nav_overview: self.config.nav_show_overview,
                    custom_titlebar: self.config.custom_titlebar,
                },
            );
            actions.extend(d_actions);
            if dismissed {
                self.responsive.drawer_sidebar_open = false;
            }
        }

        if !layout.is_desktop() && self.view_mode == ViewMode::Editor && drawer_inspector_t > 0.02 {
            let current_full_md = if self.history.active_tab
                == crate::ui::history_view::InspectorTab::History
                && self.history.selected_content.is_some()
            {
                self.note.current_doc.serialize()
            } else {
                String::new()
            };
            let (i_actions, dismissed) = render_inspector_drawer(
                ctx,
                &palette,
                lang,
                drawer_inspector_t,
                self.note.selected_path.as_deref(),
                &self.note.current_doc.body,
                &self.note.cached_headings,
                &self.note.cached_backlinks,
                &self.note.cached_outgoing,
                &self.note.local_graph_data,
                &mut self.note.local_graph_depth,
                &current_full_md,
                &mut self.history,
            );
            actions.extend(i_actions);
            if dismissed {
                self.responsive.drawer_inspector_open = false;
            }
        }

        if self.note.local_graph_depth != prev_lg_depth {
            self.refresh_document_derivations();
        }

        // 5. Command Palette Modal
        let palette_was_open = self.cmd_palette.open;
        let palette_data = crate::ui::command_palette::PaletteData {
            hits: &self.cmd_palette.hits,
            all_tags: &self.vault.tag_counts,
            notes: &self.vault.notes,
            current_note_title: &self.note.current_doc.frontmatter.title,
            current_note_body: &self.note.current_doc.body,
            current_headings: &self.note.cached_headings,
            vault_dir: &self.config.vault_dir,
        };
        let (q_changed, pal_actions) = render_command_palette(
            ctx,
            &palette,
            lang,
            &mut self.cmd_palette.open,
            &mut self.cmd_palette.query,
            &mut self.cmd_palette.selected,
            &palette_data,
            &mut self.vault.embedded_notes_cache,
        );
        if q_changed {
            self.refresh_palette_hits();
        }
        actions.extend(pal_actions);
        if palette_was_open && !self.cmd_palette.open {
            self.finish_palette_close(ctx);
        }
        let ctrl_tab_action = self.nav.ctrl_tab.as_ref().and_then(|ctrl_tab| {
            crate::ui::tab_switcher::render_tab_switcher(
                ctx,
                &palette,
                self.config.language,
                ctrl_tab,
            )
        });
        if let Some(crate::ui::tab_switcher::TabSwitcherAction::Commit(idx)) = ctrl_tab_action {
            self.ctrl_tab_commit_selected(ctx, Some(idx));
        }

        // 6. Action Dialogs (Create Modal, Rename & Delete)
        let folders_for_modal = if self.modals.create_modal.open {
            self.existing_folders_list()
        } else {
            Vec::new()
        };
        if self.modals.create_modal.open {
            let vault_dir = &self.config.vault_dir;
            let custom_templates = self
                .vault
                .cached_custom_templates
                .get_or_insert_with(|| list_custom_templates(vault_dir));
            if let Some(act) = render_create_item_modal(
                ctx,
                &palette,
                lang,
                &mut self.modals.create_modal,
                &folders_for_modal,
                custom_templates,
            ) {
                actions.push(act);
            }
        }

        if let Some((parent, name)) = render_create_subfolder_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.create_subfolder_parent,
            &mut self.modals.create_subfolder_draft,
        ) {
            let _write_guard = self.watcher.scoped_write();
            match create_vault_folder(&self.config.vault_dir, &parent, &name) {
                Ok(rel) => {
                    self.expand_parents(&format!("{rel}/_"));
                    self.reload_index_caches();
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
        }

        if let Some((old_path, new_title)) = render_rename_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.rename_target,
            &mut self.modals.rename_draft,
        ) {
            self.perform_rename(&old_path, &new_title);
        }

        if let Some(del_path) =
            render_delete_modal(ctx, &palette, lang, &mut self.modals.delete_target)
        {
            if let Some(folder) = del_path.strip_suffix('/') {
                self.delete_folder(folder);
            } else {
                self.perform_delete(&del_path);
            }
        }

        // 6b. Fullscreen Image Lightbox
        render_image_lightbox(
            ctx,
            &palette,
            lang,
            &self.config.vault_dir,
            &mut self.image_cache,
            &mut self.modals.lightbox_image,
        );

        // 6c. Quick Capture Scratchpad (standalone always-on-top viewport)
        let sp_hotkey = self.tray.hotkey_label();
        if let Some(sp_action) =
            render_scratchpad_viewport(ctx, &palette, lang, &mut self.scratchpad, sp_hotkey)
        {
            self.handle_scratchpad_action(ctx, sp_action);
        }
        if self.scratchpad.draft_dirty && !self.scratchpad.open {
            self.persist_scratchpad_draft();
        }

        // 6c2. Floating note window (above any view, read-only preview)
        if self.floating_note.is_open() {
            let path = self.floating_note.path.clone().unwrap_or_default();
            let body = self
                .floating_live_body(&path)
                .unwrap_or_else(|| self.floating_note.cached_body.clone());
            let floating_notes = self.collect_embedded_notes_for_body(&body);
            let md = crate::ui::floating_note::FloatingPreviewCtx {
                today,
                heading_serif: self.config.heading_serif,
                resolved_titles: &self.vault.resolved_titles,
                copied_code_hash: self.note.copied_code_hash,
                vault_dir: &self.config.vault_dir,
                image_cache: &mut self.image_cache,
                embedded_boards: &self.vault.embedded_boards,
                available_boards: &available_boards,
                embedded_notes: &floating_notes,
            };
            if let Some(action) = crate::ui::floating_note::render_floating_note(
                ctx,
                &palette,
                lang,
                &mut self.floating_note,
                &body,
                md,
            ) {
                match action {
                    crate::ui::floating_note::FloatingNoteAction::Close => {
                        self.floating_note.close();
                    }
                    crate::ui::floating_note::FloatingNoteAction::OpenInMain(path) => {
                        self.floating_note.close();
                        self.handle_note_action(ctx, crate::ui::NoteAction::OpenNote(path));
                    }
                    crate::ui::floating_note::FloatingNoteAction::Navigate(target) => {
                        if let Some(path) = self.find_note_by_wikilink(&target) {
                            self.open_floating_note(&path);
                        }
                    }
                }
            }
        }

        // 6d. Stage 5.1 Bulk Modals (Global Replace & Tag Rename)
        match crate::ui::bulk_modals::render_global_replace_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.global_replace,
        ) {
            crate::ui::bulk_modals::BulkModalOutcome::Rescan => self.scan_global_replace(),
            crate::ui::bulk_modals::BulkModalOutcome::Apply => self.apply_global_replace(),
            crate::ui::bulk_modals::BulkModalOutcome::None => {}
        }
        if self.modals.tag_rename.open {
            let existing_tags: Vec<String> = self
                .vault
                .tag_counts
                .iter()
                .map(|(t, _)| t.clone())
                .collect();
            match crate::ui::bulk_modals::render_tag_rename_modal(
                ctx,
                &palette,
                lang,
                &mut self.modals.tag_rename,
                &existing_tags,
            ) {
                crate::ui::bulk_modals::BulkModalOutcome::Rescan => self.scan_tag_rename(),
                crate::ui::bulk_modals::BulkModalOutcome::Apply => self.apply_tag_rename(),
                crate::ui::bulk_modals::BulkModalOutcome::None => {}
            }
        }

        if crate::ui::vault_modals::render_vault_crypto_modal(
            ctx,
            &palette,
            lang,
            &mut self.vault_crypto,
        ) {
            self.submit_crypto_modal();
        }

        // Compact Vault Status / Clipboard Countdown Pill
        let clip_secs = self.vault_crypto.clipboard_seconds_left();
        if self.vault_crypto.is_unlocked() || clip_secs.is_some() {
            egui::Area::new(egui::Id::unique("vault_status_pill"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -14.0))
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(palette.bg_elevated)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if let Some(secs) = clip_secs {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}: {secs}s",
                                            strings(lang).clipboard_clears_in
                                        ))
                                        .font(crate::ui::theme::font_mono(11.5))
                                        .color(palette.warning),
                                    );
                                }
                                if self.vault_crypto.is_unlocked()
                                    && crate::ui::components::secondary_button(
                                        ui,
                                        &palette,
                                        Some(crate::ui::icons::Icon::Lock),
                                        strings(lang).vault_lock_now_btn,
                                    )
                                    .clicked()
                                {
                                    actions.push(CryptoAction::LockVaultNow.into());
                                }
                            });
                        });
                });
        }

        // 6b. Interactive [[Wikilink]] Hover Peek Popover
        let blocking_modal = self.cmd_palette.open
            || self.modals.create_modal.open
            || self.modals.rename_target.is_some()
            || self.modals.delete_target.is_some()
            || self.vault_crypto.modal.is_some();
        if blocking_modal {
            crate::ui::wikilink_peek::dismiss_wikilink_peek(ctx);
        } else {
            actions.extend(crate::ui::wikilink_peek::render_wikilink_peek_popover(
                ctx,
                &palette,
                lang,
                self.vault.vault_revision,
                &self.vault.notes,
                &self.config.vault_dir,
                &mut self.vault.embedded_notes_cache,
            ));
        }

        // 7. Animated Toasts
        crate::ui::clear_workspace_drag_frame(ctx);
        render_toasts(ctx, &palette, &mut self.modals.toasts);

        if self.view_mode != ViewMode::Settings {
            self.settings_ui.recording_shortcut = None;
        }
        if !actions.is_empty() {
            self.handle_actions(ctx, actions);
        }
        self.sync_and_save_vault_ui_state();
    }
}
