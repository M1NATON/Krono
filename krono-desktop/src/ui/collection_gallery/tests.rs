use super::is_media_duplicate;
use super::media::record_matches_media_category;
use super::state::TmdbUiState;
use krono_core::collection::{CollectionDoc, FieldValue};

#[test]
fn filters_media_categories_and_other() {
    let mut doc = CollectionDoc::default();
    let m1 = doc.add_record("Dune", None, 1);
    let b1 = doc.add_record("Dune Book", None, 2);
    let g1 = doc.add_record("Elden Ring", None, 3);
    doc.records[0]
        .values
        .insert("media_type".into(), FieldValue::Text("movie".into()));
    doc.records[1]
        .values
        .insert("media_type".into(), FieldValue::Text("book".into()));
    doc.records[2]
        .values
        .insert("media_type".into(), FieldValue::Text("game".into()));
    let _ = (m1, b1, g1);

    assert!(record_matches_media_category(&doc.records[0], None));
    assert!(record_matches_media_category(
        &doc.records[0],
        Some("movie")
    ));
    assert!(!record_matches_media_category(
        &doc.records[0],
        Some("book")
    ));
    assert!(record_matches_media_category(&doc.records[1], Some("book")));
    assert!(record_matches_media_category(
        &doc.records[2],
        Some("other")
    ));
    assert!(!record_matches_media_category(
        &doc.records[0],
        Some("other")
    ));
}

#[test]
fn detects_media_duplicates_by_id_or_title_and_year() {
    let mut doc = CollectionDoc::default();
    let id = doc.add_record("Inception", None, 1);
    if let Some(rec) = doc.records.iter_mut().find(|r| r.id == id) {
        rec.values
            .insert("tmdb_id".into(), FieldValue::Text("27205".into()));
        rec.values.insert("year".into(), FieldValue::Number(2010.0));
    }
    assert!(is_media_duplicate(&doc, "27205", "Начало", Some(2010)));
    assert!(is_media_duplicate(&doc, "other", "inception", Some(2010)));
    assert!(!is_media_duplicate(&doc, "other", "inception", Some(1999)));
}

#[test]
fn open_search_fresh_clears_previous_query_and_results() {
    let mut st = TmdbUiState {
        search_query: "Нефть".into(),
        last_dispatched_query: "Нефть".into(),
        book_query: "Dune".into(),
        manual_title: "Test".into(),
        search_error: Some("err".into()),
        ..Default::default()
    };
    st.open_search_fresh();

    assert!(st.search_open);
    assert!(st.search_focus_requested);
    assert!(st.search_query.is_empty());
    assert!(st.last_dispatched_query.is_empty());
    assert!(st.book_query.is_empty());
    assert!(st.manual_title.is_empty());
    assert!(st.search_error.is_none());
}
