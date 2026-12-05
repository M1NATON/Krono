use krono_core::collection::{CollectionDoc, FieldValue};

mod card;
mod gallery;
mod media;
mod state;
mod tmdb_recs;
mod tmdb_rows;
mod tmdb_search;
mod widgets;

pub use gallery::render_custom_gallery;
pub(crate) use media::collect_normalized_genres;
pub(crate) use media::ensure_media_type_option;
pub(crate) use media::has_media_columns;
pub(crate) use media::media_creator_label;
pub(crate) use media::pick_random_watchlist_record;
pub(crate) use media::record_matches_media_category;
pub use state::TmdbUiState;
pub use tmdb_search::render_tmdb_modals;
pub(crate) use widgets::render_gallery_sort_picker;
pub(crate) use widgets::render_poster_box;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaAddTab {
    #[default]
    MoviesTv,
    Books,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TmdbRecsMode {
    #[default]
    Favorites8Plus,
    SimilarTo,
    ByGenres,
}

pub(crate) fn is_media_duplicate(
    doc: &CollectionDoc,
    external_id: &str,
    title: &str,
    year: Option<i32>,
) -> bool {
    let ext = external_id.trim();
    let title_low = title.trim().to_lowercase();
    doc.records.iter().any(|rec| {
        if !ext.is_empty()
            && rec
                .values
                .get("tmdb_id")
                .map(FieldValue::as_text)
                .is_some_and(|v| v.trim() == ext)
        {
            return true;
        }
        if !title_low.is_empty() && rec.title.trim().to_lowercase() == title_low {
            return match (
                year,
                rec.values
                    .get("year")
                    .and_then(FieldValue::as_number)
                    .map(|n| n.round() as i32),
            ) {
                (Some(a), Some(b)) => a == b,
                (None, _) | (_, None) => true,
            };
        }
        false
    })
}

#[cfg(test)]
mod tests;
