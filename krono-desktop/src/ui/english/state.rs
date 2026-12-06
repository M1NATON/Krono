use krono_core::english::{EnglishVocabDoc, ImportRow, TypingCheck, VocabEntry};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnglishTab {
    #[default]
    Practice,
    Vocab,
    Lessons,
    Map,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PracticeFilter {
    #[default]
    DueSrs,
    PhrasesOnly,
    HardWords,
    ByTag(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PracticeMode {
    #[default]
    Flashcards,
    Typing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PracticeDirection {
    #[default]
    EnToRu,
    RuToEn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VocabFilter {
    #[default]
    All,
    Due,
    New,
    Learning,
    Known,
    Phrases,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LessonsSort {
    #[default]
    ByDate,
    ByTitle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VocabSort {
    #[default]
    DueFirst,
    Newest,
    Alpha,
    Hardest,
}

#[derive(Clone, Debug)]
pub struct ReviewUndoSnapshot {
    pub entry: VocabEntry,
    pub streak_days: u32,
    pub last_review_date: Option<i64>,
    pub reviews_today: u32,
    pub reviews_today_date: Option<i64>,
    pub was_correct: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EnglishHubState {
    pub vocab_path: Option<String>,
    pub canvas_path: Option<String>,
    pub base_dir: String,
    pub doc: EnglishVocabDoc,
    pub dirty: bool,
    pub external_conflict: bool,
    pub tab: EnglishTab,
    pub practice_mode: PracticeMode,
    pub practice_dir: PracticeDirection,
    pub practice_filter: PracticeFilter,
    pub practice_cursor_id: Option<String>,
    pub practice_finished_early: bool,
    pub free_practice: bool,
    pub free_practice_pos: usize,
    pub card_revealed: bool,
    pub typing_input: String,
    pub typing_hint_chars: usize,
    pub typing_checked: Option<TypingCheck>,
    pub focus_typing_input: bool,
    pub last_rated_id: Option<String>,
    pub last_review_undo: Option<ReviewUndoSnapshot>,
    pub last_deleted_word: Option<(usize, VocabEntry)>,
    pub session_reviewed: u32,
    pub session_correct: u32,
    pub quick_en: String,
    pub quick_ru: String,
    pub quick_example: String,
    pub focus_quick_en: bool,
    pub vocab_query: String,
    pub vocab_filter: VocabFilter,
    pub vocab_sort: VocabSort,
    pub editing_id: Option<String>,
    pub edit_en: String,
    pub edit_ru: String,
    pub edit_example_en: String,
    pub edit_example_ru: String,
    pub edit_tag: String,
    pub packs_open: bool,
    pub expanded_pack_id: Option<String>,
    pub import_open: bool,
    pub import_text: String,
    pub lessons_query: String,
    pub lessons_sort: LessonsSort,
    pub lesson_vocab_cache: HashMap<String, (i64, Vec<ImportRow>)>,
    pub vocab_cache_key: u64,
    pub vocab_filtered_indices: Vec<usize>,
}

impl EnglishHubState {
    pub fn reset_practice_card(&mut self) {
        self.card_revealed = false;
        self.typing_input.clear();
        self.typing_hint_chars = 0;
        self.typing_checked = None;
        self.focus_typing_input = true;
    }
}
