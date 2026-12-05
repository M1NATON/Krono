use crate::ui::embedded_board::EmbeddedBoardAction;
use pulldown_cmark::Alignment;

#[derive(Clone, Debug)]
pub enum PreviewAction {
    NavigateWikilink(String),
    ToggleTask(usize),
    CopyCode(String),
    CopySecret(String),
    OpenImage(String),
    EmbeddedBoard(EmbeddedBoardAction),
    SendTaskToBoard {
        task_idx: usize,
        board_path: String,
        move_task: bool,
    },
}

#[derive(Clone)]
pub(super) enum Span {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        strike: bool,
        code: bool,
        url: Option<String>,
    },
    WikiLink {
        target: String,
        display: String,
    },
    LineBreak,
}

#[derive(Debug)]
pub(super) enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    Quote(Vec<Span>),
    ListItem {
        ordered_num: Option<u64>,
        task: Option<(usize, bool)>,
        depth: usize,
        spans: Vec<Span>,
    },
    Code {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<Span>>,
        alignments: Vec<Alignment>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Image {
        path: String,
        alt: String,
    },
    EmbeddedBoard {
        target: String,
    },
    EmbeddedNote {
        target: String,
        alias: Option<String>,
    },
    Rule,
}

#[derive(Clone, Debug)]
pub struct EmbeddedNoteData {
    pub path: String,
    pub title: String,
    pub body: String,
}

impl std::fmt::Debug for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, .. } => f.debug_tuple("Text").field(text).finish(),
            Self::WikiLink { target, display } => f
                .debug_tuple("WikiLink")
                .field(target)
                .field(display)
                .finish(),
            Self::LineBreak => write!(f, "LineBreak"),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct PreviewFindCtx {
    pub(super) query: String,
    pub(super) active_idx: usize,
    pub(super) scroll_pending: bool,
    pub(super) cur_idx: usize,
    pub(super) scrolled: bool,
}

pub fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}
