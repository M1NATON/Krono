use super::{MediaAddTab, TmdbRecsMode};
use crate::sync::tmdb::{BookSearchItem, TmdbMediaKind, TmdbSearchItem};
use std::collections::HashSet;
use std::time::Instant;

pub struct TmdbUiState {
    pub search_open: bool,
    pub active_tab: MediaAddTab,
    pub search_focus_requested: bool,
    pub search_query: String,
    pub last_dispatched_query: String,
    pub last_input_at: Option<Instant>,
    pub search_busy: bool,
    pub search_error: Option<String>,
    pub search_results: Vec<TmdbSearchItem>,

    pub book_query: String,
    pub last_dispatched_book_query: String,
    pub book_last_input_at: Option<Instant>,
    pub book_search_busy: bool,
    pub book_search_error: Option<String>,
    pub book_search_results: Vec<BookSearchItem>,

    pub manual_type: String,
    pub manual_title: String,
    pub manual_year: String,
    pub manual_creator: String,
    pub manual_cover_url: String,

    pub pending_add_keys: HashSet<String>,

    pub recs_open: bool,
    pub recs_mode: TmdbRecsMode,
    pub recs_similar_record_id: Option<String>,
    pub recs_genre_kind: TmdbMediaKind,
    pub recs_selected_genres: Vec<u32>,
    pub recs_busy: bool,
    pub recs_error: Option<String>,
    pub recs_results: Vec<TmdbSearchItem>,
}

impl Default for TmdbUiState {
    fn default() -> Self {
        Self {
            search_open: false,
            active_tab: MediaAddTab::MoviesTv,
            search_focus_requested: false,
            search_query: String::new(),
            last_dispatched_query: String::new(),
            last_input_at: None,
            search_busy: false,
            search_error: None,
            search_results: Vec::new(),
            book_query: String::new(),
            last_dispatched_book_query: String::new(),
            book_last_input_at: None,
            book_search_busy: false,
            book_search_error: None,
            book_search_results: Vec::new(),
            manual_type: "movie".to_string(),
            manual_title: String::new(),
            manual_year: String::new(),
            manual_creator: String::new(),
            manual_cover_url: String::new(),
            pending_add_keys: HashSet::new(),
            recs_open: false,
            recs_mode: TmdbRecsMode::Favorites8Plus,
            recs_similar_record_id: None,
            recs_genre_kind: TmdbMediaKind::Movie,
            recs_selected_genres: vec![1, 2],
            recs_busy: false,
            recs_error: None,
            recs_results: Vec::new(),
        }
    }
}

impl TmdbUiState {
    pub fn reset(&mut self) {
        self.search_open = false;
        self.active_tab = MediaAddTab::MoviesTv;
        self.search_focus_requested = false;
        self.search_query.clear();
        self.last_dispatched_query.clear();
        self.last_input_at = None;
        self.search_busy = false;
        self.search_error = None;
        self.search_results.clear();
        self.book_query.clear();
        self.last_dispatched_book_query.clear();
        self.book_last_input_at = None;
        self.book_search_busy = false;
        self.book_search_error = None;
        self.book_search_results.clear();
        self.manual_type = "movie".to_string();
        self.manual_title.clear();
        self.manual_year.clear();
        self.manual_creator.clear();
        self.manual_cover_url.clear();
        self.pending_add_keys.clear();
        self.recs_open = false;
        self.recs_mode = TmdbRecsMode::Favorites8Plus;
        self.recs_similar_record_id = None;
        self.recs_busy = false;
        self.recs_error = None;
        self.recs_results.clear();
    }

    pub fn clear_search_inputs(&mut self) {
        self.search_query.clear();
        self.last_dispatched_query.clear();
        self.last_input_at = None;
        self.search_busy = false;
        self.search_error = None;
        self.search_results.clear();
        self.book_query.clear();
        self.last_dispatched_book_query.clear();
        self.book_last_input_at = None;
        self.book_search_busy = false;
        self.book_search_error = None;
        self.book_search_results.clear();
        self.manual_title.clear();
        self.manual_year.clear();
        self.manual_creator.clear();
        self.manual_cover_url.clear();
    }

    pub fn open_search_fresh(&mut self) {
        self.clear_search_inputs();
        self.search_open = true;
        self.search_focus_requested = true;
    }
}
