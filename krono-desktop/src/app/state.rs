use crate::storage::index::{BacklinkHit, CollectionMeta, RawLinkEdge, VaultTaskRow};
use crate::storage::vault::CustomTemplateInfo;
use crate::ui::bulk_modals::{GlobalReplaceState, TagRenameState};
use crate::ui::components::Toast;
use crate::ui::dialogs::CreateModalState;
use crate::ui::graph_view::LocalGraphData;
use crate::ui::inspector::OutgoingLinkInfo;
use crate::ui::markdown_preview::EmbeddedNoteData;
use crate::ui::theme::ThemePalette;
use crate::ui::{KeyboardNavState, PagesKindFilter, PagesSortOrder, SidebarTreeTab, TagFilterMode};
use krono_core::collection::CollectionDoc;
use krono_core::daily::SimpleDate;
use krono_core::markdown::Heading;
use krono_core::note::{NoteDocument, NoteMeta};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub(crate) struct VaultCaches {
    pub(crate) notes: Vec<NoteMeta>,
    pub(crate) collections: Vec<CollectionMeta>,
    pub(crate) vault_tasks: Vec<VaultTaskRow>,
    pub(crate) all_links: Vec<RawLinkEdge>,
    pub(crate) tag_counts: Vec<(String, usize)>,
    pub(crate) cached_link_count: usize,
    pub(crate) resolved_titles: HashSet<String>,
    pub(crate) vault_revision: u64,
    pub(crate) vault_folders: Vec<String>,
    pub(crate) daily_dates: HashSet<SimpleDate>,
    pub(crate) embedded_notes_cache: HashMap<String, (i64, EmbeddedNoteData)>,
    pub(crate) embedded_boards: HashMap<String, CollectionDoc>,
    pub(crate) cached_custom_templates: Option<Vec<CustomTemplateInfo>>,
    pub(crate) open_doc_saved_shas: HashMap<String, String>,
    pub(crate) conflict_disk_shas: HashMap<String, Option<String>>,
}

impl Default for VaultCaches {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            collections: Vec::new(),
            vault_tasks: Vec::new(),
            all_links: Vec::new(),
            tag_counts: Vec::new(),
            cached_link_count: 0,
            resolved_titles: HashSet::new(),
            vault_revision: 1,
            vault_folders: Vec::new(),
            daily_dates: HashSet::new(),
            embedded_notes_cache: HashMap::new(),
            embedded_boards: HashMap::new(),
            cached_custom_templates: None,
            open_doc_saved_shas: HashMap::new(),
            conflict_disk_shas: HashMap::new(),
        }
    }
}

pub(crate) struct ActiveNoteState {
    pub(crate) selected_path: Option<String>,
    pub(crate) current_doc: NoteDocument,
    pub(crate) current_modified: i64,
    pub(crate) dirty: bool,
    pub(crate) last_edit_at: Option<Instant>,
    pub(crate) external_conflict: bool,
    pub(crate) cached_headings: Vec<Heading>,
    pub(crate) cached_backlinks: Vec<BacklinkHit>,
    pub(crate) cached_outgoing: Vec<OutgoingLinkInfo>,
    pub(crate) local_graph_data: LocalGraphData,
    pub(crate) local_graph_depth: usize,
    pub(crate) new_tag_input: String,
    pub(crate) adding_tag: bool,
    pub(crate) focus_title_next: bool,
    pub(crate) focus_body_next: bool,
    pub(crate) start_at_top_next: bool,
    pub(crate) copied_code_hash: Option<u64>,
    pub(crate) copied_code_at: Option<Instant>,
}

impl Default for ActiveNoteState {
    fn default() -> Self {
        Self {
            selected_path: None,
            current_doc: NoteDocument::parse("", ""),
            current_modified: 0,
            dirty: false,
            last_edit_at: None,
            external_conflict: false,
            cached_headings: Vec::new(),
            cached_backlinks: Vec::new(),
            cached_outgoing: Vec::new(),
            local_graph_data: LocalGraphData::default(),
            local_graph_depth: 1,
            new_tag_input: String::new(),
            adding_tag: false,
            focus_title_next: false,
            focus_body_next: false,
            start_at_top_next: false,
            copied_code_hash: None,
            copied_code_at: Option::None,
        }
    }
}

pub(crate) struct SidebarFilterState {
    pub(crate) active_tag_filters: Vec<String>,
    pub(crate) tag_filter_mode: TagFilterMode,
    pub(crate) sidebar_tag_query: String,
    pub(crate) expanded_folders: HashSet<String>,
    pub(crate) pages_filter: PagesKindFilter,
    pub(crate) pages_sort: PagesSortOrder,
    pub(crate) pages_filter_open: bool,
    pub(crate) sidebar_tree_tab: SidebarTreeTab,
    pub(crate) kb_nav: KeyboardNavState,
    pub(crate) calendar_year: i32,
    pub(crate) calendar_month: u32,
}

impl Default for SidebarFilterState {
    fn default() -> Self {
        Self {
            active_tag_filters: Vec::new(),
            tag_filter_mode: TagFilterMode::Any,
            sidebar_tag_query: String::new(),
            expanded_folders: HashSet::new(),
            pages_filter: PagesKindFilter::All,
            pages_sort: PagesSortOrder::ModifiedDesc,
            pages_filter_open: false,
            sidebar_tree_tab: SidebarTreeTab::Files,
            kb_nav: KeyboardNavState::default(),
            calendar_year: 2026,
            calendar_month: 1,
        }
    }
}

#[derive(Default)]
pub(crate) struct ModalDialogsState {
    pub(crate) markdown_help_open: bool,
    pub(crate) create_modal: CreateModalState,
    pub(crate) rename_target: Option<String>,
    pub(crate) rename_draft: String,
    pub(crate) delete_target: Option<String>,
    pub(crate) first_run_open: bool,
    pub(crate) first_run_seed_examples: bool,
    pub(crate) create_subfolder_parent: Option<String>,
    pub(crate) create_subfolder_draft: String,
    pub(crate) lightbox_image: Option<String>,
    pub(crate) global_replace: GlobalReplaceState,
    pub(crate) tag_rename: TagRenameState,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) confirm_close_dirty: bool,
    pub(crate) force_close_confirmed: bool,
}

pub(crate) struct InputTelemetryState {
    last_local_save_at: Option<Instant>,
    pub(crate) save_revision: u64,
    pub(crate) last_window_focused: Option<bool>,
    pub(crate) last_cmd_modifier_at: Option<Instant>,
    pub(crate) v_key_pressed_unmodified: bool,
    pub(crate) insert_key_pressed_unmodified: bool,
    pub(crate) saw_text_paste_at: Option<Instant>,
    pub(crate) saw_press_paste_at: Option<Instant>,
    pub(crate) fps_last_frame_at: Option<Instant>,
    pub(crate) fps_ema_ms: f32,
    pub(crate) fps_last_cpu_ms: f32,
    pub(crate) view_anim_at: Option<Instant>,
    pub(crate) note_anim_at: Option<Instant>,
    pub(crate) settings_tab_anim_at: Option<Instant>,
    pub(crate) palette_from: ThemePalette,
    pub(crate) palette_target: ThemePalette,
    pub(crate) palette_anim_at: Option<Instant>,
}

impl InputTelemetryState {
    pub(super) fn last_local_save_at(&self) -> Option<Instant> {
        self.last_local_save_at
    }

    pub(super) fn record_local_save(&mut self) {
        self.last_local_save_at = Some(Instant::now());
    }

    pub(super) fn clear_last_local_save(&mut self) {
        self.last_local_save_at = None;
    }

    pub(crate) fn for_palette(palette: ThemePalette) -> Self {
        Self {
            last_local_save_at: None,
            save_revision: 0,
            last_window_focused: None,
            last_cmd_modifier_at: None,
            v_key_pressed_unmodified: false,
            insert_key_pressed_unmodified: false,
            saw_text_paste_at: None,
            saw_press_paste_at: None,
            fps_last_frame_at: None,
            fps_ema_ms: 0.0,
            fps_last_cpu_ms: 0.0,
            view_anim_at: None,
            note_anim_at: None,
            settings_tab_anim_at: None,
            palette_from: palette,
            palette_target: palette,
            palette_anim_at: None,
        }
    }
}
