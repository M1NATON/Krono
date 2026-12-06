use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NoteStatus {
    #[default]
    Todo,
    InProgress,
    Done,
}

impl NoteStatus {
    pub const ALL: [NoteStatus; 3] = [NoteStatus::Todo, NoteStatus::InProgress, NoteStatus::Done];

    pub fn as_yaml_str(self) -> &'static str {
        match self {
            NoteStatus::Todo => "Todo",
            NoteStatus::InProgress => "In Progress",
            NoteStatus::Done => "Done",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        Self::parse_optional(raw).unwrap_or(NoteStatus::Todo)
    }

    pub fn parse_optional(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_lowercase();
        match norm.as_str() {
            "" | "none" | "null" | "-" | "нет" | "без этапа" => None,
            "in progress" | "in_progress" | "in-progress" | "progress" | "в работе" => {
                Some(NoteStatus::InProgress)
            }
            "done" | "completed" | "finished" | "готово" => Some(NoteStatus::Done),
            "todo" | "to do" | "to-do" | "к выполнению" => Some(NoteStatus::Todo),
            _ => Some(NoteStatus::Todo),
        }
    }

    pub fn sort_rank(self) -> u8 {
        match self {
            NoteStatus::Todo => 0,
            NoteStatus::InProgress => 1,
            NoteStatus::Done => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Frontmatter {
    pub title: String,
    pub status: Option<NoteStatus>,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub board_order: Option<i64>,
    pub extra_lines: Vec<(String, String)>,
    pub raw_yaml_extra: Vec<String>,
}

impl Frontmatter {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            status: None,
            tags: Vec::new(),
            pinned: false,
            board_order: None,
            extra_lines: Vec::new(),
            raw_yaml_extra: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NoteDocument {
    pub frontmatter: Frontmatter,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteMeta {
    pub path: String,
    pub title: String,
    pub status: Option<NoteStatus>,
    pub tags: Vec<String>,
    pub excerpt: String,
    pub modified: i64,
    pub word_count: usize,
    pub pinned: bool,
    pub board_order: i64,
}

impl NoteMeta {
    pub fn is_encrypted(&self) -> bool {
        crate::path::is_encrypted_note(&self.path)
    }
}

fn unescape_yaml_scalar(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push(' '),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        out
    } else if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        trimmed[1..trimmed.len() - 1].replace("''", "'")
    } else {
        trimmed.to_string()
    }
}

fn strip_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

/// Parses comma-separated or bracketed `[a, b]` YAML tag values into clean deduplicated tags.
pub fn parse_tags_value(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let inner = if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for part in inner.split(',') {
        let tag = strip_quotes(part).trim().trim_start_matches('#').trim();
        if !tag.is_empty() {
            let key = tag.to_lowercase();
            if seen.insert(key) {
                out.push(tag.to_string());
            }
        }
    }
    out
}

pub fn normalize_tags(tags: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in tags {
        let tag = raw.trim().trim_start_matches('#').trim();
        if !tag.is_empty() {
            let key = tag.to_lowercase();
            if seen.insert(key) {
                out.push(tag.to_string());
            }
        }
    }
    out
}

fn yaml_scalar(val: &str) -> String {
    let cleaned = val.trim().replace(['\r', '\n'], " ");
    let needs_quote = cleaned.contains(": ")
        || cleaned.contains(" #")
        || cleaned.ends_with(':')
        || cleaned.starts_with([
            '"', '\'', '[', '{', '*', '&', '!', '|', '>', '%', '@', '`', '?', '-',
        ]);
    if needs_quote {
        let escaped = cleaned.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        cleaned
    }
}

impl NoteDocument {
    /// Parses YAML frontmatter + Markdown body while normalizing CRLF -> LF
    /// and preserving all unknown frontmatter keys losslessly.
    pub fn parse(raw: &str, fallback_title: &str) -> Self {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut fm = Frontmatter::new(fallback_title);
        let mut body = normalized.as_str();

        if let Some(after_open) = normalized.strip_prefix("---\n") {
            let mut close_offset = None;
            let mut offset = 0usize;
            for segment in after_open.split_inclusive('\n') {
                let line = segment.trim_end_matches('\n');
                if line.trim() == "---" {
                    close_offset = Some((offset, offset + segment.len()));
                    break;
                }
                offset += segment.len();
            }
            if close_offset.is_none() && after_open[offset..].trim() == "---" {
                close_offset = Some((offset, after_open.len()));
            }

            if let Some((yaml_end, body_start)) = close_offset {
                let yaml_block = &after_open[..yaml_end];
                body = after_open[body_start..].trim_start_matches('\n');

                let mut in_tags_list = false;
                for raw_line in yaml_block.lines() {
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if trimmed.starts_with('#') {
                        fm.raw_yaml_extra.push(raw_line.to_string());
                        continue;
                    }
                    let indented = raw_line.starts_with(' ') || raw_line.starts_with('\t');
                    if in_tags_list {
                        if let Some(item) = trimmed.strip_prefix("- ") {
                            let tag = unescape_yaml_scalar(item);
                            let tag = tag.trim().trim_start_matches('#').trim();
                            let tag_lower = tag.to_lowercase();
                            if !tag.is_empty()
                                && !fm.tags.iter().any(|t| t.to_lowercase() == tag_lower)
                            {
                                fm.tags.push(tag.to_string());
                            }
                            continue;
                        } else {
                            in_tags_list = false;
                        }
                    }
                    if indented {
                        fm.raw_yaml_extra.push(raw_line.to_string());
                        continue;
                    }

                    if let Some((k, v)) = raw_line.split_once(':') {
                        let key_raw = k.trim();
                        let key_lower = key_raw.to_lowercase();
                        let val_raw = v.trim();
                        match key_lower.as_str() {
                            "title" => {
                                let t = unescape_yaml_scalar(val_raw);
                                if !t.is_empty() {
                                    fm.title = t;
                                }
                            }
                            "status" => {
                                let sv = unescape_yaml_scalar(val_raw);
                                fm.status = NoteStatus::parse_optional(&sv);
                            }
                            "tags" => {
                                if val_raw.is_empty() {
                                    in_tags_list = true;
                                } else {
                                    fm.tags = parse_tags_value(val_raw);
                                }
                            }
                            "pinned" => {
                                let pv = unescape_yaml_scalar(val_raw).trim().to_lowercase();
                                fm.pinned = matches!(pv.as_str(), "true" | "1" | "yes");
                            }
                            "order" | "board_order" => {
                                let ov = unescape_yaml_scalar(val_raw);
                                if let Ok(ord) = ov.trim().parse::<i64>() {
                                    fm.board_order = Some(ord);
                                }
                            }
                            _ => {
                                if val_raw.is_empty() {
                                    fm.raw_yaml_extra.push(raw_line.to_string());
                                } else {
                                    fm.extra_lines
                                        .push((key_raw.to_string(), unescape_yaml_scalar(val_raw)));
                                }
                            }
                        }
                    }
                }
            }
        }

        Self {
            frontmatter: fm,
            body: body.to_string(),
        }
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&format!(
            "title: {}\n",
            yaml_scalar(&self.frontmatter.title)
        ));
        if let Some(status) = self.frontmatter.status {
            out.push_str(&format!("status: {}\n", status.as_yaml_str()));
        }
        out.push_str(&format!("tags: {}\n", self.frontmatter.tags.join(", ")));
        if self.frontmatter.pinned {
            out.push_str("pinned: true\n");
        }
        if let Some(ord) = self.frontmatter.board_order {
            out.push_str(&format!("order: {ord}\n"));
        }
        for (k, v) in &self.frontmatter.extra_lines {
            let key = k.trim();
            if !key.is_empty() {
                if v.is_empty() {
                    out.push_str(&format!("{key}:\n"));
                } else {
                    out.push_str(&format!("{key}: {}\n", yaml_scalar(v)));
                }
            }
        }
        for raw_line in &self.frontmatter.raw_yaml_extra {
            out.push_str(raw_line);
            out.push('\n');
        }
        out.push_str("---\n\n");
        let body_lf = self.body.replace("\r\n", "\n").replace('\r', "\n");
        out.push_str(&body_lf);
        if !body_lf.is_empty() && !body_lf.ends_with('\n') {
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossless_frontmatter_roundtrip_and_crlf() {
        let raw = "---\r\ntitle: \"Roadmap 2026\"\r\nstatus: In Progress\r\ntags: [rust, ui, Rust]\r\nauthor: Alex\r\ncreated: 2026-01-10\r\n---\r\n\r\nHello **world**\r\nLine 2";
        let doc = NoteDocument::parse(raw, "fallback");
        assert_eq!(doc.frontmatter.title, "Roadmap 2026");
        assert_eq!(doc.frontmatter.status, Some(NoteStatus::InProgress));
        assert_eq!(doc.frontmatter.tags, vec!["rust", "ui"]);
        assert_eq!(
            doc.frontmatter.extra_lines,
            vec![
                ("author".to_string(), "Alex".to_string()),
                ("created".to_string(), "2026-01-10".to_string()),
            ]
        );
        assert_eq!(doc.body, "Hello **world**\nLine 2");

        let serialized = doc.serialize();
        assert!(!serialized.contains('\r'));
        let reparsed = NoteDocument::parse(&serialized, "fallback");
        assert_eq!(reparsed.frontmatter, doc.frontmatter);
        assert_eq!(reparsed.body.trim_end(), doc.body.trim_end());
    }

    #[test]
    fn parses_yaml_multiline_tag_list_and_missing_frontmatter() {
        let raw = "---\ntitle: List Tags\ntags:\n  - alpha\n  - beta\n---\nBody text";
        let doc = NoteDocument::parse(raw, "fallback");
        assert_eq!(doc.frontmatter.tags, vec!["alpha", "beta"]);
        assert_eq!(doc.body, "Body text");

        let plain = "# Heading\nJust markdown.";
        let doc2 = NoteDocument::parse(plain, "My Fallback");
        assert_eq!(doc2.frontmatter.title, "My Fallback");
        assert_eq!(doc2.frontmatter.status, None);
        assert_eq!(doc2.body, plain);
        assert!(!doc2.serialize().contains("status:"));
    }

    #[test]
    fn optional_status_parses_empty_and_none() {
        assert_eq!(NoteStatus::parse_optional(""), None);
        assert_eq!(NoteStatus::parse_optional("none"), None);
        assert_eq!(NoteStatus::parse_optional("Todo"), Some(NoteStatus::Todo));
        let raw = "---\ntitle: No Stage\nstatus:\ntags: a\n---\nText";
        let doc = NoteDocument::parse(raw, "fallback");
        assert_eq!(doc.frontmatter.status, None);
    }

    #[test]
    fn pinned_frontmatter_roundtrip() {
        let raw = "---\ntitle: Pinned Note\nstatus: Todo\ntags: daily\npinned: true\n---\nHello";
        let doc = NoteDocument::parse(raw, "fallback");
        assert!(doc.frontmatter.pinned);
        assert!(doc.frontmatter.extra_lines.is_empty());
        let out = doc.serialize();
        assert!(out.contains("pinned: true\n"));
        let reparsed = NoteDocument::parse(&out, "fallback");
        assert!(reparsed.frontmatter.pinned);

        let mut unpinned = doc;
        unpinned.frontmatter.pinned = false;
        assert!(!unpinned.serialize().contains("pinned:"));
    }

    #[test]
    fn board_order_frontmatter_roundtrip() {
        let raw = "---\ntitle: Board Task\nstatus: Todo\ntags: work\norder: 30\n---\nDetails";
        let doc = NoteDocument::parse(raw, "fallback");
        assert_eq!(doc.frontmatter.board_order, Some(30));
        assert!(doc.frontmatter.extra_lines.is_empty());
        let out = doc.serialize();
        assert!(out.contains("order: 30\n"));
        let reparsed = NoteDocument::parse(&out, "fallback");
        assert_eq!(reparsed.frontmatter.board_order, Some(30));

        let mut cleared = doc;
        cleared.frontmatter.board_order = None;
        assert!(!cleared.serialize().contains("order:"));
    }

    #[test]
    fn lossless_yaml_preserves_comments_nested_blocks_and_quoting() {
        let raw = "---\n# project metadata\ntitle: \"Plan: v1 #draft\"\nstatus: Todo\ntags: [core]\nmeta:\n  owner: Alice\n  items:\n    - one\n    - two\n---\nBody\n";
        let doc = NoteDocument::parse(raw, "fallback");
        assert_eq!(doc.frontmatter.title, "Plan: v1 #draft");

        let out = doc.serialize();
        assert!(out.contains("# project metadata\n"));
        assert!(out.contains("title: \"Plan: v1 #draft\"\n"));
        assert!(out.contains("meta:\n  owner: Alice\n  items:\n    - one\n    - two\n"));

        let reparsed = NoteDocument::parse(&out, "fallback");
        assert_eq!(reparsed.frontmatter, doc.frontmatter);
    }
}
