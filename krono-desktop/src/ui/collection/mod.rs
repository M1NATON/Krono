use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::CoverCache;
use crate::ui::collection_board::render_custom_board;
use crate::ui::collection_gallery::{render_custom_gallery, render_tmdb_modals, TmdbUiState};
use crate::ui::components::secondary_button;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_medium, ThemePalette};
use crate::ui::{CollectionAction, LayoutClass, UiAction};
use eframe::egui::{self, vec2, CornerRadius, Margin, Sense, Stroke, Ui};
use krono_core::{
    collection::{CollectionDoc, CollectionViewKind, ColorToken, ColumnType, DateFilterPreset},
    daily::SimpleDate,
    note::NoteMeta,
};
use std::time::Instant;

use header::render_collection_header;
use record_modal::render_record_detail_modal;
use schema_modals::render_add_field_modal;
use schema_modals::render_column_schema_modal;
use table::render_custom_table;
pub(crate) use widgets::{collect_available_tags, render_color_token_picker};

mod header;
mod record_modal;
mod schema_modals;
mod table;
mod widgets;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionSortDir {
    Asc,
    Desc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionSort {
    pub column_key: String,
    pub dir: CollectionSortDir,
}

pub struct CollectionEditorState {
    pub path: Option<String>,
    pub doc: CollectionDoc,
    pub modified: i64,
    pub dirty: bool,
    pub last_edit_at: Option<Instant>,
    pub external_conflict: bool,
    pub active_view: CollectionViewKind,

    pub filter_query: String,
    pub date_filter: DateFilterPreset,
    pub tag_filter: Option<String>,
    pub select_filter: Option<(String, String)>,
    pub min_number_filter: Option<(String, i32)>,
    pub genre_filter: Option<String>,
    pub media_category_filter: Option<String>,
    pub tag_search_query: String,
    pub kb_selected_record_id: Option<String>,
    pub last_random_pick_id: Option<String>,
    pub smart_filter_open: bool,
    pub active_saved_view_id: Option<String>,
    pub new_view_name: String,
    pub sort: Option<CollectionSort>,
    pub title_col_width: f32,
    pub mobile_active_opt_id: String,
    pub quick_add_col_opt: Option<String>,
    pub quick_add_at_top: bool,
    pub quick_add_title: String,
    pub quick_add_tags: Vec<String>,
    pub quick_add_tag_input: String,
    pub adding_board_stage: bool,
    pub new_stage_name: String,
    pub new_stage_color: ColorToken,

    pub editing_record_id: Option<String>,
    pub modal_editing_cover_url: bool,
    pub modal_new_tag: String,
    pub modal_new_check_item: String,
    pub modal_note_search: String,

    pub editing_column_id: Option<String>,
    pub new_option_label: String,
    pub new_option_color: ColorToken,
    pub adding_field_open: bool,
    pub new_field_name: String,
    pub new_field_type: ColumnType,
    pub tmdb_ui: TmdbUiState,
}

impl Default for CollectionEditorState {
    fn default() -> Self {
        Self {
            path: None,
            doc: CollectionDoc::default(),
            modified: 0,
            dirty: false,
            last_edit_at: None,
            external_conflict: false,
            active_view: CollectionViewKind::Board,
            filter_query: String::new(),
            date_filter: DateFilterPreset::All,
            tag_filter: None,
            select_filter: None,
            min_number_filter: None,
            genre_filter: None,
            media_category_filter: None,
            tag_search_query: String::new(),
            kb_selected_record_id: None,
            last_random_pick_id: None,
            smart_filter_open: false,
            active_saved_view_id: None,
            new_view_name: String::new(),
            sort: None,
            title_col_width: 240.0,
            mobile_active_opt_id: String::new(),
            quick_add_col_opt: None,
            quick_add_at_top: false,
            quick_add_title: String::new(),
            quick_add_tags: Vec::new(),
            quick_add_tag_input: String::new(),
            adding_board_stage: false,
            new_stage_name: String::new(),
            new_stage_color: ColorToken::Blue,
            editing_record_id: None,
            modal_editing_cover_url: false,
            modal_new_tag: String::new(),
            modal_new_check_item: String::new(),
            modal_note_search: String::new(),
            editing_column_id: None,
            new_option_label: String::new(),
            new_option_color: ColorToken::Blue,
            adding_field_open: false,
            new_field_name: String::new(),
            new_field_type: ColumnType::Text,
            tmdb_ui: TmdbUiState::default(),
        }
    }
}

impl CollectionEditorState {
    pub fn reset_transient(&mut self) {
        self.external_conflict = false;
        self.filter_query.clear();
        self.date_filter = DateFilterPreset::All;
        self.tag_filter = None;
        self.select_filter = None;
        self.min_number_filter = None;
        self.genre_filter = None;
        self.media_category_filter = None;
        self.tag_search_query.clear();
        self.kb_selected_record_id = None;
        self.last_random_pick_id = None;
        self.smart_filter_open = false;
        self.active_saved_view_id = None;
        self.new_view_name.clear();
        self.sort = None;
        self.mobile_active_opt_id.clear();
        self.quick_add_col_opt = None;
        self.quick_add_at_top = false;
        self.quick_add_title.clear();
        self.quick_add_tags.clear();
        self.quick_add_tag_input.clear();
        self.adding_board_stage = false;
        self.new_stage_name.clear();
        self.editing_record_id = None;
        self.modal_editing_cover_url = false;
        self.modal_new_tag.clear();
        self.modal_new_check_item.clear();
        self.modal_note_search.clear();
        self.editing_column_id = None;
        self.new_option_label.clear();
        self.adding_field_open = false;
        self.new_field_name.clear();
        self.tmdb_ui.reset();
    }

    pub fn to_filter_state(&self) -> crate::config::CollectionFilterState {
        crate::config::CollectionFilterState {
            active_view: Some(self.active_view),
            filter_query: self.filter_query.clone(),
            date_filter: self.date_filter,
            tag_filter: self.tag_filter.clone(),
            select_filter: self.select_filter.clone(),
            min_number_filter: self.min_number_filter.clone(),
            genre_filter: self.genre_filter.clone(),
            media_category_filter: self.media_category_filter.clone(),
            active_saved_view_id: self.active_saved_view_id.clone(),
            sort: self
                .sort
                .as_ref()
                .map(|s| (s.column_key.clone(), s.dir == CollectionSortDir::Asc)),
        }
    }

    pub fn apply_filter_state(&mut self, st: &crate::config::CollectionFilterState) {
        if let Some(v) = st.active_view {
            self.active_view = v;
        }
        self.filter_query = st.filter_query.clone();
        self.date_filter = st.date_filter;
        self.tag_filter = st.tag_filter.clone();
        self.select_filter = st.select_filter.clone();
        self.min_number_filter = st.min_number_filter.clone();
        self.genre_filter = st.genre_filter.clone();
        self.media_category_filter = st.media_category_filter.clone();
        self.active_saved_view_id = st
            .active_saved_view_id
            .as_ref()
            .filter(|id| self.doc.saved_views.iter().any(|sv| &sv.id == *id))
            .cloned();
        self.sort = st.sort.as_ref().map(|(col, asc)| CollectionSort {
            column_key: col.clone(),
            dir: if *asc {
                CollectionSortDir::Asc
            } else {
                CollectionSortDir::Desc
            },
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_collection_view(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    state: &mut CollectionEditorState,
    all_notes: &[NoteMeta],
    cover_cache: &mut CoverCache,
    has_tmdb_token: bool,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let s = strings(lang);
    cover_cache.poll(ctx);

    let Some(rel_path) = state.path.clone() else {
        return actions;
    };

    if state.external_conflict {
        render_external_conflict_banner(ui, p, lang, &mut actions);
        ui.add_space(10.0);
    }

    // Header: Title + Pin + Item count + View Switcher + Filter + Add Field/Stage
    render_collection_header(ui, p, lang, layout, today, &rel_path, state, &mut actions);
    ui.add_space(10.0);

    let available_tags = collect_available_tags(&state.doc, all_notes);

    match state.active_view {
        CollectionViewKind::Board => {
            render_custom_board(
                ui,
                p,
                lang,
                layout,
                today,
                state,
                &available_tags,
                &mut actions,
            );
        }
        CollectionViewKind::Table => {
            render_custom_table(ui, p, lang, layout, today, state, all_notes, &mut actions);
        }
        CollectionViewKind::Gallery => {
            render_custom_gallery(
                ctx,
                ui,
                p,
                lang,
                today,
                state,
                cover_cache,
                has_tmdb_token,
                &mut actions,
            );
        }
    }

    // Modals (Card detail & Column schema)
    render_record_detail_modal(
        ctx,
        p,
        lang,
        state,
        all_notes,
        &available_tags,
        cover_cache,
        &mut actions,
    );
    render_column_schema_modal(ctx, p, lang, state, &mut actions);
    render_add_field_modal(ctx, p, lang, state, &mut actions);
    render_tmdb_modals(
        ctx,
        p,
        lang,
        state,
        cover_cache,
        has_tmdb_token,
        &mut actions,
    );

    let _ = s;
    actions
}

fn render_external_conflict_banner(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    egui::Frame::NONE
        .fill(p.warning_soft)
        .stroke(Stroke::new(1.0_f32, p.warning))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(15.0, 16.0), Sense::hover());
                draw_icon(ui.painter(), ir, Icon::Alert, p.warning);
                ui.label(
                    egui::RichText::new(s.ext_conflict_msg)
                        .font(font_medium(12.5))
                        .color(p.text_primary),
                );
                if secondary_button(ui, p, None, s.ext_conflict_reload).clicked() {
                    actions.push(CollectionAction::CollectionExternalReload.into());
                }
                if secondary_button(ui, p, None, s.ext_conflict_keep).clicked() {
                    actions.push(CollectionAction::CollectionExternalKeepMine.into());
                }
                if secondary_button(ui, p, None, s.ext_conflict_copy).clicked() {
                    actions.push(CollectionAction::CollectionExternalSaveConflictCopy.into());
                }
            });
        });
}
