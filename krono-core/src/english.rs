use crate::collection::CollectionDoc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

fn default_schema_version() -> u32 {
    1
}

fn default_ease() -> f32 {
    2.5
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordStatus {
    #[default]
    New,
    Learning,
    Known,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewRating {
    Again,
    Hard,
    Good,
    Easy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VocabEntry {
    pub id: String,
    pub en: String,
    pub ru: String,
    #[serde(default)]
    pub example_en: String,
    #[serde(default)]
    pub example_ru: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub status: WordStatus,
    #[serde(default)]
    pub interval_days: u32,
    #[serde(default = "default_ease")]
    pub ease: f32,
    #[serde(default)]
    pub reps: u32,
    #[serde(default)]
    pub next_review_epoch_day: i64,
}

fn default_daily_goal() -> u32 {
    15
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnglishVocabDoc {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub streak_days: u32,
    #[serde(default)]
    pub last_review_date: Option<i64>,
    #[serde(default = "default_daily_goal")]
    pub daily_goal: u32,
    #[serde(default)]
    pub reviews_today: u32,
    #[serde(default)]
    pub reviews_today_date: Option<i64>,
    #[serde(default)]
    pub entries: Vec<VocabEntry>,
}

impl Default for EnglishVocabDoc {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            streak_days: 0,
            last_review_date: None,
            daily_goal: default_daily_goal(),
            reviews_today: 0,
            reviews_today_date: None,
            entries: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRow {
    pub en: String,
    pub ru: String,
    pub example_en: String,
    pub example_ru: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypingCharStatus {
    Correct,
    Wrong,
    Missing,
    Extra,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypingCheck {
    pub is_exact: bool,
    pub normalized_expected: String,
    pub normalized_actual: String,
    pub diffs: Vec<(char, TypingCharStatus)>,
}

pub fn today_epoch_day() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}

pub fn apply_review(entry: &mut VocabEntry, rating: ReviewRating, today_day: i64) {
    if entry.ease < 1.3 || !entry.ease.is_finite() {
        entry.ease = default_ease();
    }
    match rating {
        ReviewRating::Again => {
            entry.reps = 0;
            entry.interval_days = 0;
            entry.ease = (entry.ease - 0.20).max(1.3);
            entry.status = WordStatus::Learning;
            entry.next_review_epoch_day = today_day;
        }
        ReviewRating::Hard => {
            entry.reps = entry.reps.saturating_add(1);
            let base = entry.interval_days.max(1) as f32;
            entry.interval_days = (base * 1.2).round().max(1.0) as u32;
            entry.ease = (entry.ease - 0.15).max(1.3);
            entry.status = WordStatus::Learning;
            entry.next_review_epoch_day = today_day + i64::from(entry.interval_days);
        }
        ReviewRating::Good => {
            entry.reps = entry.reps.saturating_add(1);
            entry.interval_days = match entry.interval_days {
                0 => 1,
                1 => 3,
                2..=3 => 7,
                4..=7 => 14,
                8..=14 => 30,
                days => ((days as f32) * entry.ease).round().max(30.0) as u32,
            };
            entry.status = if entry.interval_days >= 14 {
                WordStatus::Known
            } else {
                WordStatus::Learning
            };
            entry.next_review_epoch_day = today_day + i64::from(entry.interval_days);
        }
        ReviewRating::Easy => {
            entry.reps = entry.reps.saturating_add(1);
            entry.ease = (entry.ease + 0.15).min(3.0);
            entry.interval_days = match entry.interval_days {
                0..=1 => 4,
                2..=3 => 7,
                4..=7 => 14,
                8..=14 => 30,
                days => ((days as f32) * entry.ease * 1.3).round().max(30.0) as u32,
            };
            entry.status = WordStatus::Known;
            entry.next_review_epoch_day = today_day + i64::from(entry.interval_days);
        }
    }
}

pub fn preview_review_interval_days(entry: &VocabEntry, rating: ReviewRating) -> u32 {
    let mut copy = entry.clone();
    apply_review(&mut copy, rating, 0);
    copy.interval_days
}

pub fn reviews_done_today(doc: &EnglishVocabDoc, today_day: i64) -> u32 {
    if doc.reviews_today_date == Some(today_day) {
        doc.reviews_today
    } else {
        0
    }
}

pub fn record_review_streak(doc: &mut EnglishVocabDoc, today_day: i64) {
    if doc.reviews_today_date == Some(today_day) {
        doc.reviews_today = doc.reviews_today.saturating_add(1);
    } else {
        doc.reviews_today = 1;
        doc.reviews_today_date = Some(today_day);
    }
    match doc.last_review_date {
        Some(prev) if prev == today_day => {}
        Some(prev) if prev + 1 == today_day => {
            doc.streak_days = doc.streak_days.saturating_add(1).max(1);
            doc.last_review_date = Some(today_day);
        }
        _ => {
            doc.streak_days = 1;
            doc.last_review_date = Some(today_day);
        }
    }
}

fn clean_md_cell(s: &str) -> String {
    s.trim()
        .replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .to_string()
}

fn looks_like_transcription(cell: &str) -> bool {
    let t = cell.trim();
    (t.starts_with('[') && t.ends_with(']'))
        || (t.starts_with('/') && t.ends_with('/') && t.len() > 2)
}

fn is_vocab_table_header(cells: &[String]) -> (bool, bool) {
    let joined = cells
        .iter()
        .map(|c| c.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let has_word = joined.contains("слово") || joined.contains("word") || joined.contains("термин");
    let has_trans =
        joined.contains("перевод") || joined.contains("translation") || joined.contains("meaning");
    let has_ipa =
        joined.contains("транскрип") || joined.contains("transcription") || joined.contains("ipa");
    (has_word && has_trans, has_ipa)
}

/// Extracts vocabulary rows from Markdown tables (2-4 columns) and `- word | translation | example` lists.
pub fn extract_vocab_from_markdown(md: &str) -> Vec<ImportRow> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut table_has_transcription = false;

    for raw_line in md.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            table_has_transcription = false;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            if rest.contains('|') {
                let parts: Vec<String> = rest.split('|').map(clean_md_cell).collect();
                if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
                    let key = parts[0].to_lowercase();
                    if seen.insert(key) {
                        out.push(ImportRow {
                            en: parts[0].clone(),
                            ru: parts[1].clone(),
                            example_en: parts.get(2).cloned().unwrap_or_default(),
                            example_ru: parts.get(3).cloned().unwrap_or_default(),
                        });
                    }
                }
            }
            continue;
        }

        if !trimmed.contains('|') {
            table_has_transcription = false;
            continue;
        }
        let inner = trimmed.trim_matches('|');
        let cells: Vec<String> = inner.split('|').map(clean_md_cell).collect();
        if cells.len() < 2 {
            continue;
        }
        let is_divider = cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ' | '\t')));
        if is_divider {
            continue;
        }
        let (is_hdr, has_ipa) = is_vocab_table_header(&cells);
        if is_hdr {
            table_has_transcription = has_ipa;
            continue;
        }

        let (en, ru, example_en, example_ru) = if cells.len() >= 4
            && (table_has_transcription || looks_like_transcription(&cells[1]))
        {
            (
                cells[0].clone(),
                cells[2].clone(),
                cells.get(3).cloned().unwrap_or_default(),
                cells.get(4).cloned().unwrap_or_default(),
            )
        } else {
            (
                cells[0].clone(),
                cells[1].clone(),
                cells.get(2).cloned().unwrap_or_default(),
                cells.get(3).cloned().unwrap_or_default(),
            )
        };
        if en.is_empty() || ru.is_empty() {
            continue;
        }
        let key = en.to_lowercase();
        if seen.insert(key) {
            out.push(ImportRow {
                en,
                ru,
                example_en,
                example_ru,
            });
        }
    }
    out
}

pub fn is_entry_due(entry: &VocabEntry, today_day: i64) -> bool {
    entry.status == WordStatus::New || entry.next_review_epoch_day <= today_day
}

/// Returns indices of entries due today, prioritizing learning/overdue reviews before brand-new words.
pub fn due_entries(doc: &EnglishVocabDoc, today_day: i64) -> Vec<usize> {
    let mut due: Vec<usize> = doc
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| is_entry_due(e, today_day))
        .map(|(idx, _)| idx)
        .collect();
    due.sort_by_key(|&idx| {
        let e = &doc.entries[idx];
        let bucket = match e.status {
            WordStatus::Learning => 0,
            WordStatus::Known => 1,
            WordStatus::New => 2,
        };
        (bucket, e.next_review_epoch_day, idx)
    });
    due
}

pub fn parse_bulk_import(text: &str) -> Vec<ImportRow> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        let Some(&en_raw) = parts.first() else {
            continue;
        };
        let Some(&ru_raw) = parts.get(1) else {
            continue;
        };
        if en_raw.is_empty() || ru_raw.is_empty() {
            continue;
        }
        let key = en_raw.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let example_en = parts.get(2).copied().unwrap_or("").to_string();
        let example_ru = parts.get(3).copied().unwrap_or("").to_string();
        out.push(ImportRow {
            en: en_raw.to_string(),
            ru: ru_raw.to_string(),
            example_en,
            example_ru,
        });
    }
    out
}

pub fn normalize_typing_text(s: &str) -> String {
    let replaced = s.replace(['’', '‘', '`'], "'");
    let collapsed = replaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    collapsed
        .trim_end_matches(['.', '?', '!'])
        .trim()
        .to_string()
}

pub fn check_typing_answer(expected: &str, actual: &str) -> TypingCheck {
    let norm_act = normalize_typing_text(actual);
    let variants: Vec<String> = expected
        .split([',', ';'])
        .map(normalize_typing_text)
        .filter(|v| !v.is_empty())
        .collect();
    let matched_variant = if !norm_act.is_empty() {
        variants.iter().find(|v| *v == &norm_act).cloned()
    } else {
        None
    };
    let norm_exp = matched_variant.unwrap_or_else(|| normalize_typing_text(expected));
    let exp_chars: Vec<char> = norm_exp.chars().collect();
    let act_chars: Vec<char> = norm_act.chars().collect();
    let max_len = exp_chars.len().max(act_chars.len());
    let mut diffs = Vec::with_capacity(max_len);

    for i in 0..max_len {
        match (exp_chars.get(i), act_chars.get(i)) {
            (Some(&ec), Some(&ac)) if ec == ac => diffs.push((ac, TypingCharStatus::Correct)),
            (Some(_), Some(&ac)) => diffs.push((ac, TypingCharStatus::Wrong)),
            (Some(&ec), None) => diffs.push((ec, TypingCharStatus::Missing)),
            (None, Some(&ac)) => diffs.push((ac, TypingCharStatus::Extra)),
            (None, None) => {}
        }
    }

    TypingCheck {
        is_exact: norm_exp == norm_act && !norm_exp.is_empty(),
        normalized_expected: norm_exp,
        normalized_actual: norm_act,
        diffs,
    }
}

pub fn next_vocab_id(doc: &EnglishVocabDoc) -> String {
    let mut max_num = doc.entries.len() as u64;
    for entry in &doc.entries {
        if let Some(num) = entry
            .id
            .strip_prefix("v_")
            .and_then(|s| s.parse::<u64>().ok())
        {
            max_num = max_num.max(num);
        }
    }
    format!("v_{}", max_num + 1)
}

pub fn add_entry_if_new(
    doc: &mut EnglishVocabDoc,
    en: &str,
    ru: &str,
    example_en: &str,
    example_ru: &str,
    tag: &str,
    today_day: i64,
) -> bool {
    let en_trim = en.trim();
    let ru_trim = ru.trim();
    if en_trim.is_empty() || ru_trim.is_empty() {
        return false;
    }
    let key = en_trim.to_lowercase();
    if doc
        .entries
        .iter()
        .any(|e| e.en.trim().to_lowercase() == key)
    {
        return false;
    }
    let id = next_vocab_id(doc);
    doc.entries.push(VocabEntry {
        id,
        en: en_trim.to_string(),
        ru: ru_trim.to_string(),
        example_en: example_en.trim().to_string(),
        example_ru: example_ru.trim().to_string(),
        tag: tag.trim().to_string(),
        status: WordStatus::New,
        interval_days: 0,
        ease: default_ease(),
        reps: 0,
        next_review_epoch_day: today_day,
    });
    true
}

/// Imports entries from a legacy `"vocabulary"` `CollectionDoc` (`словарь.table.json`).
pub fn import_from_collection_doc(col: &CollectionDoc, today_day: i64) -> Vec<VocabEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for (idx, rec) in col.records.iter().enumerate() {
        let en = rec.title.trim();
        if en.is_empty() {
            continue;
        }
        let key = en.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        let ru = rec
            .values
            .get("translation")
            .map(crate::collection::FieldValue::as_text)
            .unwrap_or_default()
            .trim()
            .to_string();
        let example_en = rec
            .values
            .get("example")
            .map(crate::collection::FieldValue::as_text)
            .unwrap_or_default()
            .trim()
            .to_string();
        let level = rec
            .values
            .get("level")
            .map(crate::collection::FieldValue::as_text)
            .unwrap_or_default();
        let (status, interval_days, next_day) = match level.as_str() {
            "lvl_done" => (WordStatus::Known, 14, today_day + 14),
            "lvl_review" => (WordStatus::Learning, 1, today_day),
            _ => (WordStatus::New, 0, today_day),
        };
        entries.push(VocabEntry {
            id: format!("v_{}", idx + 1),
            en: en.to_string(),
            ru,
            example_en,
            example_ru: String::new(),
            tag: "imported".to_string(),
            status,
            interval_days,
            ease: default_ease(),
            reps: if status == WordStatus::New { 0 } else { 1 },
            next_review_epoch_day: next_day,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collection::{CollectionDoc, FieldValue, RecordItem};
    use std::collections::BTreeMap;

    fn sample_entry(en: &str) -> VocabEntry {
        VocabEntry {
            id: "v_1".into(),
            en: en.into(),
            ru: "тест".into(),
            example_en: "This is a test.".into(),
            example_ru: "Это тест.".into(),
            tag: "core".into(),
            status: WordStatus::New,
            interval_days: 0,
            ease: 2.5,
            reps: 0,
            next_review_epoch_day: 100,
        }
    }

    #[test]
    fn srs_good_follows_leitner_ladder() {
        let mut e = sample_entry("focus");
        apply_review(&mut e, ReviewRating::Good, 100);
        assert_eq!(e.interval_days, 1);
        assert_eq!(e.next_review_epoch_day, 101);
        assert_eq!(e.status, WordStatus::Learning);

        apply_review(&mut e, ReviewRating::Good, 101);
        assert_eq!(e.interval_days, 3);
        assert_eq!(e.next_review_epoch_day, 104);

        apply_review(&mut e, ReviewRating::Good, 104);
        assert_eq!(e.interval_days, 7);

        apply_review(&mut e, ReviewRating::Good, 111);
        assert_eq!(e.interval_days, 14);
        assert_eq!(e.status, WordStatus::Known);

        apply_review(&mut e, ReviewRating::Good, 125);
        assert_eq!(e.interval_days, 30);
    }

    #[test]
    fn srs_again_hard_easy_adjust_intervals_and_status() {
        let mut e = sample_entry("habit");
        apply_review(&mut e, ReviewRating::Easy, 200);
        assert_eq!(e.interval_days, 4);
        assert_eq!(e.status, WordStatus::Known);

        apply_review(&mut e, ReviewRating::Again, 204);
        assert_eq!(e.reps, 0);
        assert_eq!(e.interval_days, 0);
        assert_eq!(e.status, WordStatus::Learning);
        assert_eq!(e.next_review_epoch_day, 204);
        assert!(is_entry_due(&e, 204));

        apply_review(&mut e, ReviewRating::Hard, 204);
        assert_eq!(e.interval_days, 1);
        assert_eq!(e.next_review_epoch_day, 205);
    }

    #[test]
    fn preview_review_interval_matches_apply_review() {
        let e = sample_entry("focus");
        assert_eq!(preview_review_interval_days(&e, ReviewRating::Again), 0);
        assert_eq!(preview_review_interval_days(&e, ReviewRating::Hard), 1);
        assert_eq!(preview_review_interval_days(&e, ReviewRating::Good), 1);
        assert_eq!(preview_review_interval_days(&e, ReviewRating::Easy), 4);
    }

    #[test]
    fn streak_increments_and_resets() {
        let mut doc = EnglishVocabDoc::default();
        record_review_streak(&mut doc, 50);
        assert_eq!(doc.streak_days, 1);
        record_review_streak(&mut doc, 50);
        assert_eq!(doc.streak_days, 1);
        record_review_streak(&mut doc, 51);
        assert_eq!(doc.streak_days, 2);
        record_review_streak(&mut doc, 55);
        assert_eq!(doc.streak_days, 1);
    }

    #[test]
    fn due_entries_orders_learning_before_new() {
        let mut new_e = sample_entry("apple");
        new_e.id = "v_1".into();
        let mut learn_e = sample_entry("book");
        learn_e.id = "v_2".into();
        learn_e.status = WordStatus::Learning;
        learn_e.next_review_epoch_day = 99;
        let mut future_e = sample_entry("cat");
        future_e.id = "v_3".into();
        future_e.status = WordStatus::Known;
        future_e.next_review_epoch_day = 120;

        let doc = EnglishVocabDoc {
            entries: vec![new_e, learn_e, future_e],
            ..Default::default()
        };
        assert_eq!(due_entries(&doc, 100), vec![1, 0]);
    }

    #[test]
    fn bulk_import_parses_and_deduplicates() {
        let raw = "\n  apple | яблоко | An apple a day. | Яблоко в день.\n\
                   APPLE | дубль\n\
                   run | бежать\n\
                   invalid_line_without_pipe\n\
                   | пусто\n";
        let rows = parse_bulk_import(raw);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].en, "apple");
        assert_eq!(rows[0].ru, "яблоко");
        assert_eq!(rows[0].example_en, "An apple a day.");
        assert_eq!(rows[0].example_ru, "Яблоко в день.");
        assert_eq!(rows[1].en, "run");
        assert_eq!(rows[1].example_en, "");
    }

    #[test]
    fn typing_check_tolerates_punctuation_case_spaces_and_apostrophes() {
        let ok = check_typing_answer("How's it going?", "  how’s   it going ");
        assert!(ok.is_exact);

        let typo = check_typing_answer("hello", "hxllo");
        assert!(!typo.is_exact);
        assert_eq!(typo.diffs[1], ('x', TypingCharStatus::Wrong));
    }

    #[test]
    fn json_round_trip_and_collection_import() {
        let mut doc = EnglishVocabDoc::default();
        assert!(add_entry_if_new(
            &mut doc,
            "time",
            "время",
            "Time flies.",
            "Время летит.",
            "core",
            10
        ));
        assert!(!add_entry_if_new(
            &mut doc,
            "TIME",
            "время",
            "",
            "",
            "core",
            10
        ));
        let json = serde_json::to_string(&doc).unwrap();
        let parsed: EnglishVocabDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, doc);

        let mut col = CollectionDoc::new_table_preset("Словарь", "vocabulary", true);
        col.records.clear();
        let mut values = BTreeMap::new();
        values.insert("translation".into(), FieldValue::Text("мост".into()));
        values.insert(
            "example".into(),
            FieldValue::Text("Cross the bridge.".into()),
        );
        values.insert("level".into(), FieldValue::Text("lvl_done".into()));
        col.records.push(RecordItem {
            id: "r1".into(),
            title: "bridge".into(),
            values,
            ..Default::default()
        });
        let imported = import_from_collection_doc(&col, 42);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].en, "bridge");
        assert_eq!(imported[0].ru, "мост");
        assert_eq!(imported[0].status, WordStatus::Known);
    }

    #[test]
    fn daily_goal_and_reviews_today_reset_on_new_day() {
        let mut doc = EnglishVocabDoc::default();
        assert_eq!(doc.daily_goal, 15);
        assert_eq!(reviews_done_today(&doc, 100), 0);
        record_review_streak(&mut doc, 100);
        record_review_streak(&mut doc, 100);
        assert_eq!(reviews_done_today(&doc, 100), 2);
        assert_eq!(reviews_done_today(&doc, 101), 0);
        record_review_streak(&mut doc, 101);
        assert_eq!(reviews_done_today(&doc, 101), 1);
        assert_eq!(doc.streak_days, 2);
    }

    #[test]
    fn extract_vocab_from_markdown_handles_tables_and_lists() {
        let md = "\
# Урок 1
| Слово | Транскрипция | Перевод | Пример |
| --- | --- | --- | --- |
| **focus** | /ˈfəʊkəs/ | фокус | Keep focus. |
| | | | |

| Word | Translation | Example |
| --- | --- | --- |
| habit | привычка | Build a daily habit. |

- `steady` | устойчивый | Steady progress wins.
- focus | дубль | skipped
";
        let rows = extract_vocab_from_markdown(md);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].en, "focus");
        assert_eq!(rows[0].ru, "фокус");
        assert_eq!(rows[0].example_en, "Keep focus.");
        assert_eq!(rows[1].en, "habit");
        assert_eq!(rows[1].ru, "привычка");
        assert_eq!(rows[2].en, "steady");
        assert_eq!(rows[2].ru, "устойчивый");
    }

    #[test]
    fn check_typing_answer_accepts_comma_and_semicolon_synonyms() {
        assert!(check_typing_answer("приходить, приезжать", "приходить").is_exact);
        assert!(check_typing_answer("приходить; приезжать", "Приезжать!").is_exact);
        assert!(!check_typing_answer("приходить, приезжать", "получать").is_exact);
        assert!(check_typing_answer("Yes, please", "yes, please").is_exact);
    }
}
