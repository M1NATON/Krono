use crate::ui::collection_view::CollectionEditorState;
use crate::ui::motion::lerp_color;
use crate::ui::theme::ThemePalette;
use eframe::egui::Color32;
use krono_core::collection::{
    record_matches_min_number, record_matches_smart_filter, CollectionDoc, ColorToken, FieldValue,
    RecordItem, SelectOption,
};
use krono_core::daily::SimpleDate;

pub(crate) fn has_media_columns(doc: &CollectionDoc) -> bool {
    doc.columns
        .iter()
        .any(|c| c.id == "tmdb_id" || c.id == "poster_path")
}

pub(crate) fn record_matches_media_category(rec: &RecordItem, category: Option<&str>) -> bool {
    let Some(cat) = category.map(str::trim).filter(|c| !c.is_empty()) else {
        return true;
    };
    let mt = rec
        .values
        .get("media_type")
        .map(FieldValue::as_text)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    match cat {
        "movie" | "tv" | "book" => mt == cat,
        "other" => mt != "movie" && mt != "tv" && mt != "book",
        _ => true,
    }
}

pub(crate) fn ensure_media_type_option(doc: &mut CollectionDoc, opt_id: &str, is_ru: bool) {
    let Some(col) = doc.columns.iter_mut().find(|c| c.id == "media_type") else {
        return;
    };
    if col.options.iter().any(|o| o.id == opt_id) {
        return;
    }
    let (label, color) = match opt_id {
        "book" => (if is_ru { "Книга" } else { "Book" }, ColorToken::Teal),
        "game" => (if is_ru { "Игра" } else { "Game" }, ColorToken::Amber),
        "course" => (if is_ru { "Курс" } else { "Course" }, ColorToken::Green),
        "other" => (if is_ru { "Другое" } else { "Other" }, ColorToken::Slate),
        _ => (opt_id, ColorToken::Slate),
    };
    col.options.push(SelectOption {
        id: opt_id.to_string(),
        label: label.to_string(),
        color,
    });
}

pub(crate) fn collect_normalized_genres(doc: &CollectionDoc, is_ru: bool) -> Vec<String> {
    let Some(gcol) = find_col_id(doc, &["genres", "genre", "жанр"]) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for rec in &doc.records {
        if let Some(val) = rec.values.get(&gcol) {
            for part in val.as_text().split([',', ';', '/']) {
                let g = krono_core::collection::normalize_genre_label(part, is_ru);
                if !g.is_empty() && !out.iter().any(|x| x.to_lowercase() == g.to_lowercase()) {
                    out.push(g);
                }
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub(crate) fn pick_random_watchlist_record(
    state: &CollectionEditorState,
    today: SimpleDate,
    is_ru: bool,
) -> Option<String> {
    let genres_col = find_col_id(&state.doc, &["genres", "genre", "жанр"]);
    let q_lower = state.filter_query.trim().to_lowercase();
    let min_num_f = state
        .min_number_filter
        .as_ref()
        .map(|(c, v)| (c.as_str(), *v));
    let genre_f = state.genre_filter.as_deref();
    let cat_f = state.media_category_filter.as_deref();
    let status_col = state.doc.effective_group_column_id().unwrap_or("status");

    let candidates: Vec<String> = state
        .doc
        .records
        .iter()
        .filter(|rec| {
            let is_watchlist = rec
                .values
                .get(status_col)
                .map(FieldValue::as_text)
                .is_some_and(|v| v.trim() == "watchlist");
            if !is_watchlist {
                return false;
            }
            if !record_matches_smart_filter(
                rec,
                &state.doc.columns,
                &q_lower,
                state.date_filter,
                state.tag_filter.as_deref(),
                None,
                today,
            ) || !record_matches_min_number(rec, min_num_f)
                || !record_matches_media_category(rec, cat_f)
            {
                return false;
            }
            if let Some(gf) = genre_f {
                let Some(gcol) = genres_col.as_deref() else {
                    return false;
                };
                let gf_low = gf.trim().to_lowercase();
                return rec.values.get(gcol).is_some_and(|v| {
                    v.as_text().split([',', ';', '/']).any(|part| {
                        krono_core::collection::normalize_genre_label(part, is_ru).to_lowercase()
                            == gf_low
                    })
                });
            }
            true
        })
        .map(|r| r.id.clone())
        .collect();

    if candidates.is_empty() {
        return None;
    }
    if candidates.len() == 1 {
        return Some(candidates[0].clone());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    let mut idx = nanos % candidates.len();
    if state.last_random_pick_id.as_deref() == Some(candidates[idx].as_str()) {
        idx = (idx + 1) % candidates.len();
    }
    Some(candidates[idx].clone())
}

pub(crate) fn media_creator_label(media_type: &str, s: &crate::i18n::Strings) -> &'static str {
    match media_type.trim() {
        "book" => s.media_creator_author,
        "movie" => s.media_creator_director,
        "game" => s.media_creator_studio,
        "course" => s.media_creator_course,
        _ => s.media_manual_creator,
    }
}

pub(super) fn find_col_id(doc: &CollectionDoc, candidates: &[&str]) -> Option<String> {
    for cand in candidates {
        if let Some(c) = doc.columns.iter().find(|col| col.id == *cand) {
            return Some(c.id.clone());
        }
    }
    for cand in candidates {
        if let Some(c) = doc
            .columns
            .iter()
            .find(|col| col.name.to_lowercase().contains(cand))
        {
            return Some(c.id.clone());
        }
    }
    None
}

pub(super) fn resolve_select_label(
    doc: &CollectionDoc,
    rec: &RecordItem,
    col_id: &str,
) -> Option<(String, ColorToken)> {
    let col = doc.columns.iter().find(|c| c.id == col_id)?;
    let opt_id = rec.values.get(col_id)?.as_text();
    let opt = col.options.iter().find(|o| o.id == opt_id)?;
    Some((opt.label.clone(), opt.color))
}

pub(super) fn token_pill_colors(p: &ThemePalette, token: ColorToken) -> (Color32, Color32) {
    let base = match token {
        ColorToken::Slate => Color32::from_rgb(100, 116, 139),
        ColorToken::Blue => Color32::from_rgb(59, 130, 246),
        ColorToken::Green => Color32::from_rgb(34, 197, 94),
        ColorToken::Amber => Color32::from_rgb(245, 158, 11),
        ColorToken::Coral => Color32::from_rgb(249, 115, 22),
        ColorToken::Violet => Color32::from_rgb(139, 92, 246),
        ColorToken::Teal => Color32::from_rgb(20, 184, 166),
        ColorToken::Rose => Color32::from_rgb(244, 63, 94),
    };
    let bg = Color32::from_rgba_unmultiplied(
        base.r(),
        base.g(),
        base.b(),
        if p.is_dark { 36 } else { 30 },
    );
    let fg = lerp_color(base, p.text_secondary, 0.25);
    (bg, fg)
}

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}
