use crate::app::KronoApp;
use crate::i18n::{format_relative_time, Lang};
use crate::storage::vault::list_custom_templates;
use crate::ui::{
    actions::ActionPane,
    board_view::render_board_view,
    canvas_view::render_canvas_view,
    collection_view::render_collection_view,
    editor_view::render_editor_view,
    graph_view::render_graph_view,
    markdown_preview::EmbeddedNoteData,
    mobile_nav::render_mobile_notes_list,
    motion::anim_since,
    settings::{render_settings_view, UpdateUiState},
    table_view::render_table_view,
    theme::ThemePalette,
    vault_map_view::render_vault_map_view,
    CalendarUiState, EditorDocState, EditorPrefs, LayoutClass, PagesTreeUiState, SettingsTab,
    ShellAction, UiAction, VaultAction, VaultCounts, ViewMode,
};
use eframe::egui::{self, Margin};
use krono_core::daily::SimpleDate;
use krono_core::path::VaultFileKind;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

pub(super) struct CentralWorkspaceCtx<'a> {
    pub(super) palette: ThemePalette,
    pub(super) lang: Lang,
    pub(super) layout: LayoutClass,
    pub(super) today: SimpleDate,
    pub(super) sync_busy: bool,
    pub(super) vault_counts: VaultCounts,
    pub(super) vault_dir_snap: &'a PathBuf,
    pub(super) embedded_notes: &'a HashMap<String, EmbeddedNoteData>,
    pub(super) available_boards: &'a [(String, String)],
}

impl KronoApp {
    fn central_panel_margin(&self, layout: LayoutClass) -> Margin {
        match layout {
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
        }
    }

    fn editor_prefs(&self) -> EditorPrefs {
        EditorPrefs {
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
            editor_toolbar_mode: self.config.effective_editor_toolbar_mode(),
            md_show_minimap: self.config.md_show_minimap && !self.zen_mode,
            md_slash_trigger: self.config.md_slash_trigger,
            zen_mode: self.zen_mode,
            pane_salt: "",
        }
    }

    pub(super) fn render_central_workspace(
        &mut self,
        root_ui: &mut egui::Ui,
        ctx: &egui::Context,
        cctx: &CentralWorkspaceCtx<'_>,
        actions: &mut Vec<UiAction>,
    ) {
        let palette = cctx.palette;
        let lang = cctx.lang;
        let layout = cctx.layout;
        let today = cctx.today;

        let inner_pad = self.central_panel_margin(layout);
        let prefs = self.editor_prefs();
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
        let available_boards = cctx.available_boards;

        let right_embedded_notes = match self.split.right {
            Some(crate::app::split::SplitContent::Note(ref sn))
                if sn.editor_mode != crate::ui::EditorMode::Edit =>
            {
                Self::collect_embedded_notes_from_parts(
                    &self.vault.notes,
                    &self.config.vault_dir,
                    &mut self.vault.embedded_notes_cache,
                    &sn.doc.body,
                )
            }
            _ => HashMap::new(),
        };

        let mut right_pane_actions: Vec<UiAction> = Vec::new();
        let split_active = !self.zen_mode
            && !layout.is_mobile()
            && self.split.right.is_some()
            && crate::app::split::split_capable(self.view_mode);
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

                let mut split_rects: Option<(egui::Rect, egui::Rect)> = None;
                if split_active {
                    split_rects = Some(self.render_split_divider(ui, ctx, &palette));
                }

                let is_left_active = self.split.active_pane == crate::app::split::SplitPane::Left;
                if let Some((l_rect, r_rect)) = split_rects {
                    let mut left_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(l_rect.shrink(4.0))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    left_ui.set_clip_rect(l_rect);
                    self.render_central_left_pane(
                        &mut left_ui,
                        ctx,
                        cctx,
                        prefs,
                        view_t,
                        note_t,
                        tab_anim_t,
                        last_sync_info.as_deref(),
                        available_boards,
                        actions,
                    );
                    paint_split_pane_border(ui, l_rect, is_left_active, &palette);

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
                    self.render_split_right_pane(
                        &mut right_ui,
                        ctx,
                        &palette,
                        lang,
                        today,
                        right_prefs,
                        available_boards,
                        &right_embedded_notes,
                        &mut right_pane_actions,
                    );
                    paint_split_pane_border(ui, r_rect, !is_left_active, &palette);
                } else {
                    self.render_central_left_pane(
                        ui,
                        ctx,
                        cctx,
                        prefs,
                        view_t,
                        note_t,
                        tab_anim_t,
                        last_sync_info.as_deref(),
                        available_boards,
                        actions,
                    );
                }

                if !layout.is_mobile()
                    && matches!(self.view_mode, ViewMode::Editor | ViewMode::Collection)
                {
                    self.render_split_drop_zone(ui, ctx, &palette, lang, actions);
                }
            });

        if !right_pane_actions.is_empty() {
            self.handle_right_pane_actions(ctx, right_pane_actions);
        }
    }

    fn render_split_divider(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        palette: &ThemePalette,
    ) -> (egui::Rect, egui::Rect) {
        let avail = ui.available_rect_before_wrap();
        let ratio = self.split.ratio.clamp(0.25, 0.75);
        let sep_w = 6.0;
        let left_w = ((avail.width() - sep_w) * ratio).max(200.0);
        let l_rect = egui::Rect::from_min_size(avail.min, egui::vec2(left_w, avail.height()));
        let s_rect = egui::Rect::from_min_size(
            egui::pos2(l_rect.right(), avail.top()),
            egui::vec2(sep_w, avail.height()),
        );
        let r_rect = egui::Rect::from_min_max(egui::pos2(s_rect.right(), avail.top()), avail.max);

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
                    self.split.active_pane = crate::app::split::SplitPane::Left;
                } else if r_rect.contains(pos) {
                    self.split.active_pane = crate::app::split::SplitPane::Right;
                }
            }
        }
        (l_rect, r_rect)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_central_left_pane(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        cctx: &CentralWorkspaceCtx<'_>,
        prefs: EditorPrefs,
        view_t: f32,
        note_t: f32,
        tab_anim_t: f32,
        last_sync_info: Option<&str>,
        available_boards: &[(String, String)],
        actions: &mut Vec<UiAction>,
    ) {
        match self.view_mode {
            ViewMode::Editor => {
                self.render_central_editor_mode(
                    ui,
                    ctx,
                    cctx,
                    prefs,
                    view_t,
                    note_t,
                    available_boards,
                    actions,
                );
            }
            ViewMode::Tasks
            | ViewMode::Table
            | ViewMode::Board
            | ViewMode::Collection
            | ViewMode::Canvas
            | ViewMode::Storyboard
            | ViewMode::English => {
                self.render_central_collection_modes(
                    ui,
                    ctx,
                    cctx,
                    view_t,
                    available_boards,
                    actions,
                );
            }
            ViewMode::Graph | ViewMode::Overview => {
                self.render_central_graph_overview_modes(ui, ctx, cctx, actions);
            }
            ViewMode::Settings => {
                self.render_central_settings_mode(ui, cctx, tab_anim_t, last_sync_info, actions);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_central_editor_mode(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        cctx: &CentralWorkspaceCtx<'_>,
        prefs: EditorPrefs,
        view_t: f32,
        note_t: f32,
        available_boards: &[(String, String)],
        actions: &mut Vec<UiAction>,
    ) {
        let palette = &cctx.palette;
        let lang = cctx.lang;
        let layout = cctx.layout;
        let today = cctx.today;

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
                palette,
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
                ui, palette, lang, &recent,
            ));
        } else if self.is_current_note_locked() {
            if let Some(ref lp) = self.note.selected_path {
                crate::ui::vault_modals::render_locked_note_overlay(ui, palette, lang, lp, actions);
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
                ctx.data_mut(|d| d.insert_temp(ed_id.with("pending_restore_cursor"), 0usize));
            }
            let edits = render_editor_view(
                ui,
                palette,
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
                available_boards,
                cctx.embedded_notes,
                &mut self.spellchecker,
                today,
            );
            actions.extend(UiAction::bind_all_to_document(
                edits,
                ActionPane::Main,
                self.note.selected_path.as_deref(),
            ));
        }
    }

    fn render_central_collection_modes(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        cctx: &CentralWorkspaceCtx<'_>,
        view_t: f32,
        available_boards: &[(String, String)],
        actions: &mut Vec<UiAction>,
    ) {
        let palette = &cctx.palette;
        let lang = cctx.lang;
        let layout = cctx.layout;
        let today = cctx.today;

        match self.view_mode {
            ViewMode::Tasks => {
                if view_t < 0.99 {
                    ui.add_space((1.0 - view_t) * 6.0);
                }
                actions.extend(crate::ui::tasks_view::render_tasks_view(
                    ui,
                    palette,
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
                    palette,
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
                    palette,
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
            ViewMode::Collection => {
                if self.active_collection.path.is_none() {
                    let recent = self.build_empty_recent_entries();
                    actions.extend(crate::ui::empty_state::render_empty_state(
                        ui, palette, lang, &recent,
                    ));
                } else {
                    if view_t < 0.99 {
                        ui.add_space((1.0 - view_t) * 6.0);
                    }
                    let edits = render_collection_view(
                        ctx,
                        ui,
                        palette,
                        lang,
                        layout,
                        today,
                        &mut self.active_collection,
                        &self.vault.notes,
                        &mut self.cover_cache,
                        self.settings_ui.has_saved_tmdb_token,
                    );
                    actions.extend(UiAction::bind_all_to_document(
                        edits,
                        ActionPane::Main,
                        self.active_collection.path.as_deref(),
                    ));
                }
            }
            ViewMode::Canvas => {
                if self.active_canvas.path.is_none() {
                    let recent = self.build_empty_recent_entries();
                    actions.extend(crate::ui::empty_state::render_empty_state(
                        ui, palette, lang, &recent,
                    ));
                } else {
                    let canvas_md_ctx = crate::ui::canvas_view::CanvasMarkdownCtx {
                        today,
                        heading_serif: self.config.heading_serif,
                        resolved_titles: &self.vault.resolved_titles,
                        copied_code_hash: self.note.copied_code_hash,
                        embedded_boards: &self.vault.embedded_boards,
                        available_boards,
                        embedded_notes: cctx.embedded_notes,
                    };
                    let edits = render_canvas_view(
                        ctx,
                        ui,
                        palette,
                        lang,
                        layout,
                        &mut self.active_canvas,
                        &self.vault.notes,
                        &self.vault.collections,
                        &self.config.vault_dir,
                        &mut self.image_cache,
                        &canvas_md_ctx,
                    );
                    actions.extend(UiAction::bind_all_to_document(
                        edits,
                        ActionPane::Main,
                        self.active_canvas.path.as_deref(),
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
                    .filter(|c| c.kind == VaultFileKind::Storyboard)
                    .collect();
                let edits = crate::ui::storyboard::render_storyboard_view(
                    ui,
                    palette,
                    lang,
                    &mut self.active_storyboard,
                    &storyboards,
                    &self.config.vault_dir,
                    &mut self.image_cache,
                );
                actions.extend(UiAction::bind_all_to_document(
                    edits,
                    ActionPane::Main,
                    self.active_storyboard.path.as_deref(),
                ));
            }
            ViewMode::English => {
                if self.active_english.tab == crate::ui::english::state::EnglishTab::Lessons {
                    self.ensure_english_lesson_vocab_cache();
                }
                let study_title = self.config.localized_study_language();
                let canvas_md_ctx = crate::ui::canvas_view::CanvasMarkdownCtx {
                    today,
                    heading_serif: self.config.heading_serif,
                    resolved_titles: &self.vault.resolved_titles,
                    copied_code_hash: self.note.copied_code_hash,
                    embedded_boards: &self.vault.embedded_boards,
                    available_boards,
                    embedded_notes: cctx.embedded_notes,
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
                    palette,
                    &hub_ctx,
                    &mut self.active_english,
                    &mut self.active_canvas,
                    &mut self.image_cache,
                ));
            }
            _ => {}
        }
    }

    fn render_central_graph_overview_modes(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        cctx: &CentralWorkspaceCtx<'_>,
        actions: &mut Vec<UiAction>,
    ) {
        let palette = &cctx.palette;
        let lang = cctx.lang;
        let layout = cctx.layout;
        match self.view_mode {
            ViewMode::Graph => {
                actions.extend(render_graph_view(
                    ctx,
                    ui,
                    palette,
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
                    let offsets =
                        crate::storage::vault::load_vault_map_layout(&self.config.vault_dir);
                    self.vault_map
                        .apply_loaded_layout(self.config.vault_dir.clone(), offsets);
                }
                actions.extend(render_vault_map_view(
                    ctx,
                    ui,
                    palette,
                    lang,
                    layout,
                    self.vault.vault_revision,
                    &mut self.vault_map,
                    &self.vault.notes,
                    &self.vault.collections,
                    &self.vault.all_links,
                ));
            }
            _ => {}
        }
    }

    fn render_central_settings_mode(
        &mut self,
        ui: &mut egui::Ui,
        cctx: &CentralWorkspaceCtx<'_>,
        tab_anim_t: f32,
        last_sync_info: Option<&str>,
        actions: &mut Vec<UiAction>,
    ) {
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
            &cctx.palette,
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
            last_sync_info,
            cctx.sync_busy,
            cctx.vault_counts,
            &mut self.settings_ui.snippet_draft.trigger,
            &mut self.settings_ui.snippet_draft.label,
            &mut self.settings_ui.snippet_draft.content,
            &self.asset_audit,
            &mut self.asset_audit_only_unused,
            cctx.vault_dir_snap,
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

    #[allow(clippy::too_many_arguments)]
    fn render_split_right_pane(
        &mut self,
        right_ui: &mut egui::Ui,
        ctx: &egui::Context,
        palette: &ThemePalette,
        lang: Lang,
        today: SimpleDate,
        right_prefs: EditorPrefs,
        available_boards: &[(String, String)],
        right_embedded_notes: &HashMap<String, EmbeddedNoteData>,
        right_pane_actions: &mut Vec<UiAction>,
    ) {
        let s_i18n = crate::i18n::strings(lang);
        right_ui.push_id("krono_split_right_pane", |ui| {
            let Some(ref mut right_content) = self.split.right else {
                return;
            };
            ui.horizontal(|ui| {
                ui.set_height(26.0);
                let (r_icon, r_title) = match right_content {
                    crate::app::split::SplitContent::Note(n) => (
                        crate::ui::icons::Icon::Document,
                        n.doc.frontmatter.title.clone(),
                    ),
                    crate::app::split::SplitContent::Collection(c) => (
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
                    ),
                };
                let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                crate::ui::icons::draw_icon(ui.painter(), ir, r_icon, palette.accent_text);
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

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ui::components::icon_button(
                        ui,
                        palette,
                        crate::ui::icons::Icon::Close,
                        s_i18n.split_close_btn,
                        false,
                    )
                    .clicked()
                    {
                        right_pane_actions.push(ShellAction::CloseSplit.into());
                    }
                    if let crate::app::split::SplitContent::Note(ref mut sn) = right_content {
                        for (m, lbl) in [
                            (crate::ui::EditorMode::Read, s_i18n.mode_read),
                            (crate::ui::EditorMode::Edit, s_i18n.mode_edit),
                        ] {
                            let active = sn.editor_mode == m;
                            if ui
                                .selectable_label(
                                    active,
                                    egui::RichText::new(lbl)
                                        .font(crate::ui::theme::font_medium(11.0)),
                                )
                                .clicked()
                            {
                                sn.editor_mode = m;
                            }
                        }
                    }
                });
            });
            crate::ui::components::hairline_h(ui, palette);
            ui.add_space(4.0);

            match right_content {
                crate::app::split::SplitContent::Note(ref mut sn) => {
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
                    let edits = render_editor_view(
                        ui,
                        palette,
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
                        available_boards,
                        right_embedded_notes,
                        &mut self.spellchecker,
                        today,
                    );
                    right_pane_actions.extend(UiAction::bind_all_to_document(
                        edits,
                        ActionPane::SplitRight,
                        Some(sn.path.as_str()),
                    ));
                }
                crate::app::split::SplitContent::Collection(ref mut sc) => {
                    let edits = render_collection_view(
                        ctx,
                        ui,
                        palette,
                        lang,
                        LayoutClass::Compact,
                        today,
                        sc,
                        &self.vault.notes,
                        &mut self.cover_cache,
                        self.settings_ui.has_saved_tmdb_token,
                    );
                    right_pane_actions.extend(UiAction::bind_all_to_document(
                        edits,
                        ActionPane::SplitRight,
                        sc.path.as_deref(),
                    ));
                }
            }
        });
    }

    fn render_split_drop_zone(
        &self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        palette: &ThemePalette,
        lang: Lang,
        actions: &mut Vec<UiAction>,
    ) {
        let central_rect = ui.max_rect();
        let split_drop_rect = egui::Rect::from_min_max(
            egui::pos2(central_rect.center().x, central_rect.top()),
            central_rect.max,
        );
        if let Some(drag) = crate::ui::active_workspace_drag(ctx) {
            if drag.kind != VaultFileKind::Canvas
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
                    Lang::Ru => "Открыть справа в Split View",
                    Lang::En => "Drop to open in Split View",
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
                lp.rect_filled(badge_r, egui::CornerRadius::same(8), palette.bg_elevated);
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
                VaultFileKind::Board | VaultFileKind::Table => {
                    actions.push(
                        ShellAction::OpenInSplit(crate::ui::NavTarget::Collection(
                            drop.payload.path,
                        ))
                        .into(),
                    );
                }
                VaultFileKind::Markdown | VaultFileKind::EncryptedMarkdown => {
                    actions.push(
                        ShellAction::OpenInSplit(crate::ui::NavTarget::Note(drop.payload.path))
                            .into(),
                    );
                }
                _ => {}
            }
        }
    }
}

fn paint_split_pane_border(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    is_active: bool,
    palette: &ThemePalette,
) {
    let stroke = if is_active {
        egui::Stroke::new(1.0_f32, crate::ui::motion::with_alpha(palette.accent, 0.45))
    } else {
        egui::Stroke::new(1.0_f32, palette.border_hairline)
    };
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(6),
        stroke,
        egui::StrokeKind::Inside,
    );
    if is_active {
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + 6.0, rect.top() + 1.0),
                egui::pos2(rect.right() - 6.0, rect.top() + 1.0),
            ],
            egui::Stroke::new(2.0_f32, palette.accent),
        );
    }
}
