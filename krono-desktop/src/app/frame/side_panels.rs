use crate::app::KronoApp;
use crate::config::AppConfig;
use crate::i18n::Lang;
use crate::ui::{
    inspector::{render_inspector, render_inspector_drawer},
    sidebar::{render_sidebar, render_sidebar_drawer},
    theme::ThemePalette,
    CalendarUiState, LayoutClass, PagesTreeUiState, SidebarModulesState, SyncUiState, UiAction,
    ViewMode,
};
use eframe::egui;
use krono_core::daily::SimpleDate;

fn build_sidebar_modules_state(config: &AppConfig) -> SidebarModulesState {
    SidebarModulesState {
        show_block: config.show_sidebar_modules,
        show_media_library: config.show_module_media_library,
        show_english: config.show_module_english,
        show_storyboard: config.show_module_storyboard,
        study_language: config.study_language.clone(),
        nav_tasks: config.nav_show_tasks,
        nav_graph: config.nav_show_graph,
        nav_overview: config.nav_show_overview,
        custom_titlebar: config.custom_titlebar,
    }
}

fn inspector_full_md(app: &KronoApp) -> String {
    if app.history.active_tab == crate::ui::history_view::InspectorTab::History
        && app.history.selected_content.is_some()
    {
        app.note.current_doc.serialize()
    } else {
        String::new()
    }
}

impl KronoApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_desktop_sidebar_panel(
        &mut self,
        root_ui: &mut egui::Ui,
        palette: &ThemePalette,
        lang: Lang,
        layout: LayoutClass,
        desktop_sidebar_t: f32,
        today: SimpleDate,
        sync_ui: SyncUiState<'_>,
        due_tasks_badge: usize,
        actions: &mut Vec<UiAction>,
    ) {
        if self.zen_mode || !layout.is_desktop() || desktop_sidebar_t <= 0.02 {
            return;
        }
        let mut sb_w = self.config.sidebar_width;
        let modules = build_sidebar_modules_state(&self.config);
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
            palette,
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
            modules,
        ));
        if desktop_sidebar_t > 0.99 && (sb_w - self.config.sidebar_width).abs() > 1.0 {
            self.config.sidebar_width = sb_w;
        }
    }

    pub(super) fn render_desktop_inspector_panel(
        &mut self,
        root_ui: &mut egui::Ui,
        palette: &ThemePalette,
        lang: Lang,
        layout: LayoutClass,
        desktop_inspector_t: f32,
        actions: &mut Vec<UiAction>,
    ) {
        if self.zen_mode
            || !layout.is_desktop()
            || self.view_mode != ViewMode::Editor
            || desktop_inspector_t <= 0.02
        {
            return;
        }
        let current_full_md = inspector_full_md(self);
        actions.extend(render_inspector(
            root_ui,
            palette,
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_overlay_side_drawers(
        &mut self,
        ctx: &egui::Context,
        palette: &ThemePalette,
        lang: Lang,
        layout: LayoutClass,
        drawer_sidebar_t: f32,
        drawer_inspector_t: f32,
        today: SimpleDate,
        sync_ui: SyncUiState<'_>,
        due_tasks_badge: usize,
        actions: &mut Vec<UiAction>,
    ) {
        if layout == LayoutClass::Compact && drawer_sidebar_t > 0.02 {
            let modules = build_sidebar_modules_state(&self.config);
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
                palette,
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
                modules,
            );
            actions.extend(d_actions);
            if dismissed {
                self.responsive.drawer_sidebar_open = false;
            }
        }

        if !layout.is_desktop() && self.view_mode == ViewMode::Editor && drawer_inspector_t > 0.02 {
            let current_full_md = inspector_full_md(self);
            let (i_actions, dismissed) = render_inspector_drawer(
                ctx,
                palette,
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
    }
}
