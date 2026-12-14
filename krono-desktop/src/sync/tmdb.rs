use crate::i18n::Lang;
use eframe::egui;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::io;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

const TMDB_API_BASE: &str = "https://api.themoviedb.org/3";
const TMDB_IMAGE_W342_BASE: &str = "https://image.tmdb.org/t/p/w342";
const MAX_TMDB_CONCURRENT: usize = 4;

static TMDB_ACTIVE_REQUESTS: AtomicUsize = AtomicUsize::new(0);
static TMDB_SEARCH_GEN: AtomicU64 = AtomicU64::new(0);
static BOOK_SEARCH_GEN: AtomicU64 = AtomicU64::new(0);

struct TmdbSlotGuard;

impl TmdbSlotGuard {
    fn try_acquire() -> Option<Self> {
        let mut cur = TMDB_ACTIVE_REQUESTS.load(Ordering::Relaxed);
        loop {
            if cur >= MAX_TMDB_CONCURRENT {
                return None;
            }
            match TMDB_ACTIVE_REQUESTS.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(next) => cur = next,
            }
        }
    }
}

impl Drop for TmdbSlotGuard {
    fn drop(&mut self) {
        TMDB_ACTIVE_REQUESTS.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TmdbMediaKind {
    Movie,
    Tv,
}

impl TmdbMediaKind {
    pub fn as_select_opt(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Tv => "tv",
        }
    }

    pub fn from_select_opt(s: &str) -> Option<Self> {
        match s.trim() {
            "movie" => Some(Self::Movie),
            "tv" => Some(Self::Tv),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TmdbSearchItem {
    pub tmdb_id: String,
    pub kind: TmdbMediaKind,
    pub title: String,
    pub year: Option<i32>,
    pub vote_average: Option<f64>,
    pub poster_path: Option<String>,
    pub overview: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TmdbMediaDetails {
    pub item: TmdbSearchItem,
    pub genres: Vec<String>,
    pub director: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BookSearchItem {
    pub external_id: String,
    pub title: String,
    pub author: String,
    pub year: Option<i32>,
    pub cover_url: Option<String>,
    pub summary: String,
}

pub enum TmdbEvent {
    Search {
        query: String,
        result: Result<Vec<TmdbSearchItem>, String>,
    },
    BookSearch {
        query: String,
        result: Result<Vec<BookSearchItem>, String>,
    },
    Details {
        target_collection_path: Option<String>,
        target_status: String,
        fallback: Box<TmdbSearchItem>,
        result: Result<Box<TmdbMediaDetails>, String>,
    },
    Recommendations(Result<Vec<TmdbSearchItem>, String>),
}

pub fn poster_w342_url(poster_path: &str) -> String {
    let trimmed = poster_path.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return trimmed.to_string();
    }
    let normalized = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    format!("{TMDB_IMAGE_W342_BASE}{normalized}")
}

pub fn is_v4_bearer_token(token: &str) -> bool {
    let trimmed = token.trim();
    trimmed.contains('.') && trimmed.len() > 60
}

pub fn encode_query_component(input: &str) -> String {
    super::percent_encode_query_component(input)
}

pub fn deduplicate_recommendations(
    items: Vec<TmdbSearchItem>,
    existing_tmdb_ids: &HashSet<String>,
) -> Vec<TmdbSearchItem> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut unique: HashMap<String, TmdbSearchItem> = HashMap::new();

    for item in items {
        if item.tmdb_id.trim().is_empty() || existing_tmdb_ids.contains(&item.tmdb_id) {
            continue;
        }
        *counts.entry(item.tmdb_id.clone()).or_insert(0) += 1;
        unique.entry(item.tmdb_id.clone()).or_insert(item);
    }

    let mut result: Vec<TmdbSearchItem> = unique.into_values().collect();
    result.sort_by(|a, b| {
        let ca = counts.get(&a.tmdb_id).copied().unwrap_or(0);
        let cb = counts.get(&b.tmdb_id).copied().unwrap_or(0);
        cb.cmp(&ca).then_with(|| {
            let va = a.vote_average.unwrap_or(0.0);
            let vb = b.vote_average.unwrap_or(0.0);
            vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    result.truncate(24);
    result
}

fn busy_tmdb_err(lang: Lang) -> String {
    if lang == Lang::Ru {
        "Слишком много одновременных запросов к TMDB, попробуйте ещё раз.".into()
    } else {
        "Too many concurrent TMDB requests, please try again.".into()
    }
}

pub fn spawn_search_multi(
    ctx: egui::Context,
    tx: mpsc::Sender<TmdbEvent>,
    token: Zeroizing<String>,
    query: String,
    lang: Lang,
    tmdb_lang: &'static str,
) {
    let gen = TMDB_SEARCH_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let Some(slot) = TmdbSlotGuard::try_acquire() else {
        let _ = tx.send(TmdbEvent::Search {
            query,
            result: Err(busy_tmdb_err(lang)),
        });
        ctx.request_repaint();
        return;
    };
    let (tx_err, ctx_err, query_err) = (tx.clone(), ctx.clone(), query.clone());
    if thread::Builder::new()
        .name("krono-tmdb-search".into())
        .spawn(move || {
            let _guard = slot;
            if TMDB_SEARCH_GEN.load(Ordering::Acquire) != gen {
                return;
            }
            let res = search_multi_sync(&token, &query, lang, tmdb_lang);
            if TMDB_SEARCH_GEN.load(Ordering::Acquire) == gen {
                let _ = tx.send(TmdbEvent::Search { query, result: res });
                ctx.request_repaint();
            }
        })
        .is_err()
    {
        let _ = tx_err.send(TmdbEvent::Search {
            query: query_err,
            result: Err(busy_tmdb_err(lang)),
        });
        ctx_err.request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_fetch_details(
    ctx: egui::Context,
    tx: mpsc::Sender<TmdbEvent>,
    token: Zeroizing<String>,
    item: TmdbSearchItem,
    target_collection_path: Option<String>,
    target_status: String,
    lang: Lang,
    tmdb_lang: &'static str,
) {
    let Some(slot) = TmdbSlotGuard::try_acquire() else {
        let _ = tx.send(TmdbEvent::Details {
            target_collection_path,
            target_status,
            fallback: Box::new(item),
            result: Err(busy_tmdb_err(lang)),
        });
        ctx.request_repaint();
        return;
    };
    let (tx_err, ctx_err) = (tx.clone(), ctx.clone());
    let (tcp_err, ts_err, item_err) = (
        target_collection_path.clone(),
        target_status.clone(),
        item.clone(),
    );
    if thread::Builder::new()
        .name("krono-tmdb-details".into())
        .spawn(move || {
            let _guard = slot;
            let res = fetch_details_sync(&token, &item, lang, tmdb_lang);
            let _ = tx.send(TmdbEvent::Details {
                target_collection_path,
                target_status,
                fallback: Box::new(item),
                result: res.map(Box::new),
            });
            ctx.request_repaint();
        })
        .is_err()
    {
        let _ = tx_err.send(TmdbEvent::Details {
            target_collection_path: tcp_err,
            target_status: ts_err,
            fallback: Box::new(item_err),
            result: Err(busy_tmdb_err(lang)),
        });
        ctx_err.request_repaint();
    }
}

pub fn spawn_fetch_recommendations(
    ctx: egui::Context,
    tx: mpsc::Sender<TmdbEvent>,
    token: Zeroizing<String>,
    seeds: Vec<(TmdbMediaKind, String)>,
    existing_ids: HashSet<String>,
    lang: Lang,
    tmdb_lang: &'static str,
) {
    let Some(slot) = TmdbSlotGuard::try_acquire() else {
        let _ = tx.send(TmdbEvent::Recommendations(Err(busy_tmdb_err(lang))));
        ctx.request_repaint();
        return;
    };
    let (tx_err, ctx_err) = (tx.clone(), ctx.clone());
    if thread::Builder::new()
        .name("krono-tmdb-recs".into())
        .spawn(move || {
            let _guard = slot;
            let res = fetch_recommendations_sync(&token, &seeds, &existing_ids, lang, tmdb_lang);
            let _ = tx.send(TmdbEvent::Recommendations(res));
            ctx.request_repaint();
        })
        .is_err()
    {
        let _ = tx_err.send(TmdbEvent::Recommendations(Err(busy_tmdb_err(lang))));
        ctx_err.request_repaint();
    }
}

pub fn spawn_search_books(
    ctx: egui::Context,
    tx: mpsc::Sender<TmdbEvent>,
    query: String,
    lang: Lang,
) {
    let gen = BOOK_SEARCH_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let Some(slot) = TmdbSlotGuard::try_acquire() else {
        let _ = tx.send(TmdbEvent::BookSearch {
            query,
            result: Err(busy_tmdb_err(lang)),
        });
        ctx.request_repaint();
        return;
    };
    let (tx_err, ctx_err, query_err) = (tx.clone(), ctx.clone(), query.clone());
    if thread::Builder::new()
        .name("krono-openlib-search".into())
        .spawn(move || {
            let _guard = slot;
            if BOOK_SEARCH_GEN.load(Ordering::Acquire) != gen {
                return;
            }
            let res = search_books_sync(&query, lang);
            if BOOK_SEARCH_GEN.load(Ordering::Acquire) == gen {
                let _ = tx.send(TmdbEvent::BookSearch { query, result: res });
                ctx.request_repaint();
            }
        })
        .is_err()
    {
        let _ = tx_err.send(TmdbEvent::BookSearch {
            query: query_err,
            result: Err(busy_tmdb_err(lang)),
        });
        ctx_err.request_repaint();
    }
}

fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build()
}

fn tmdb_get_json<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    path_and_query: &str,
    token: &str,
    lang: Lang,
) -> Result<T, String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(if lang == Lang::Ru {
            "TMDB ключ не настроен".into()
        } else {
            "TMDB API key is not configured".into()
        });
    }
    let sep = if path_and_query.contains('?') {
        '&'
    } else {
        '?'
    };
    let url = if is_v4_bearer_token(trimmed) {
        format!("{TMDB_API_BASE}{path_and_query}")
    } else {
        format!(
            "{TMDB_API_BASE}{path_and_query}{sep}api_key={}",
            encode_query_component(trimmed)
        )
    };
    let mut req = agent.get(&url).set("Accept", "application/json");
    if is_v4_bearer_token(trimmed) {
        req = req.set("Authorization", &format!("Bearer {trimmed}"));
    }
    let resp = req.call().map_err(|e| format_ureq_error(e, lang))?;
    resp.into_json::<T>().map_err(|e| {
        if e.kind() == io::ErrorKind::InvalidData {
            format!("TMDB parse error: {}", sanitize_url_secrets(&e.to_string()))
        } else {
            format!("TMDB — {}", network_error_message(e.kind(), lang))
        }
    })
}

fn sanitize_url_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for needle in ["api_key=", "token=", "Bearer "] {
        let mut search_from = 0usize;
        while let Some(rel_idx) = out[search_from..].find(needle) {
            let val_start = search_from + rel_idx + needle.len();
            let val_end = out[val_start..]
                .find(|c: char| {
                    matches!(c, '&' | ' ' | '\t' | '\r' | '\n' | ')' | '"' | '\'' | ',')
                })
                .map(|i| val_start + i)
                .unwrap_or(out.len());
            out.replace_range(val_start..val_end, "***");
            search_from = val_start + 3;
        }
    }
    out
}

fn format_ureq_error(err: ureq::Error, lang: Lang) -> String {
    match err {
        ureq::Error::Status(401, _) => {
            if lang == Lang::Ru {
                "Неверный ключ TMDB (401). Проверьте Настройки → Интеграции.".into()
            } else {
                "Invalid TMDB key (401). Check Settings → Integrations.".into()
            }
        }
        ureq::Error::Status(code, _) => {
            if lang == Lang::Ru {
                format!("Ошибка TMDB API (HTTP {code})")
            } else {
                format!("TMDB API error (HTTP {code})")
            }
        }
        ureq::Error::Transport(t) => format!("TMDB — {}", transport_error_message(&t, lang)),
    }
}

pub(super) fn transport_error_message(transport: &ureq::Transport, lang: Lang) -> &'static str {
    use io::ErrorKind::{HostUnreachable, NetworkDown, NetworkUnreachable, TimedOut, WouldBlock};

    let mut cause = transport.source();
    while let Some(err) = cause {
        if let Some(io_err) = err.downcast_ref::<io::Error>() {
            let kind = io_err.kind();
            if matches!(
                kind,
                TimedOut | WouldBlock | NetworkUnreachable | NetworkDown | HostUnreachable
            ) {
                return network_error_message(kind, lang);
            }
        }
        cause = err.source();
    }
    let kind = if transport.kind() == ureq::ErrorKind::Dns {
        NetworkUnreachable
    } else {
        io::ErrorKind::Other
    };
    network_error_message(kind, lang)
}

pub(super) fn network_error_message(kind: io::ErrorKind, lang: Lang) -> &'static str {
    use io::ErrorKind::{HostUnreachable, NetworkDown, NetworkUnreachable, TimedOut, WouldBlock};

    match (kind, lang) {
        (TimedOut | WouldBlock, Lang::Ru) => "Время ожидания ответа истекло",
        (TimedOut | WouldBlock, Lang::En) => "Request timed out",
        (NetworkUnreachable | NetworkDown | HostUnreachable, Lang::Ru) => "Сеть недоступна",
        (NetworkUnreachable | NetworkDown | HostUnreachable, Lang::En) => "Network unavailable",
        (_, Lang::Ru) => "Ошибка подключения",
        (_, Lang::En) => "Connection error",
    }
}

#[derive(Deserialize)]
struct SearchMultiResp {
    #[serde(default)]
    results: Vec<RawSearchResult>,
}

#[derive(Deserialize)]
struct RawSearchResult {
    id: i64,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    first_air_date: Option<String>,
    #[serde(default)]
    vote_average: Option<f64>,
    #[serde(default)]
    poster_path: Option<String>,
    #[serde(default)]
    overview: Option<String>,
}

impl RawSearchResult {
    fn into_item(self, forced_kind: Option<TmdbMediaKind>) -> Option<TmdbSearchItem> {
        let kind = match forced_kind {
            Some(k) => k,
            None => match self.media_type.as_deref() {
                Some("movie") => TmdbMediaKind::Movie,
                Some("tv") => TmdbMediaKind::Tv,
                _ => return None,
            },
        };
        let title = self
            .title
            .or(self.name)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())?;
        let date_str = self
            .release_date
            .or(self.first_air_date)
            .unwrap_or_default();
        let year = date_str
            .split('-')
            .next()
            .and_then(|y| y.parse::<i32>().ok());
        Some(TmdbSearchItem {
            tmdb_id: self.id.to_string(),
            kind,
            title,
            year,
            vote_average: self.vote_average.filter(|v| *v > 0.0),
            poster_path: self.poster_path.filter(|p| !p.trim().is_empty()),
            overview: self.overview.unwrap_or_default(),
        })
    }
}

#[derive(Deserialize)]
struct RawDetailsResp {
    #[serde(default)]
    genres: Vec<RawGenre>,
    #[serde(default)]
    created_by: Vec<RawPerson>,
    #[serde(default)]
    credits: Option<RawCredits>,
}

#[derive(Deserialize)]
struct RawGenre {
    name: String,
}

#[derive(Deserialize)]
struct RawCredits {
    #[serde(default)]
    crew: Vec<RawCrew>,
}

#[derive(Deserialize)]
struct RawCrew {
    name: String,
    #[serde(default)]
    job: String,
}

#[derive(Deserialize)]
struct RawPerson {
    name: String,
}

fn search_multi_sync(
    token: &str,
    query: &str,
    lang: Lang,
    tmdb_lang: &str,
) -> Result<Vec<TmdbSearchItem>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let agent = build_agent();
    let path = format!(
        "/search/multi?query={}&language={}&include_adult=false",
        encode_query_component(trimmed),
        tmdb_lang
    );
    let resp: SearchMultiResp = tmdb_get_json(&agent, &path, token, lang)?;
    Ok(resp
        .results
        .into_iter()
        .filter_map(|r| r.into_item(None))
        .take(20)
        .collect())
}

fn fetch_details_sync(
    token: &str,
    item: &TmdbSearchItem,
    lang: Lang,
    tmdb_lang: &str,
) -> Result<TmdbMediaDetails, String> {
    let agent = build_agent();
    let kind_seg = match item.kind {
        TmdbMediaKind::Movie => "movie",
        TmdbMediaKind::Tv => "tv",
    };
    let path = format!(
        "/{kind_seg}/{}?language={}&append_to_response=credits",
        encode_query_component(&item.tmdb_id),
        tmdb_lang
    );
    let details: RawDetailsResp = tmdb_get_json(&agent, &path, token, lang)?;
    let genres: Vec<String> = details
        .genres
        .into_iter()
        .map(|g| g.name.trim().to_string())
        .filter(|g| !g.is_empty())
        .collect();
    let director = match item.kind {
        TmdbMediaKind::Movie => details
            .credits
            .and_then(|c| {
                c.crew
                    .into_iter()
                    .find(|p| p.job.eq_ignore_ascii_case("Director"))
                    .map(|p| p.name)
            })
            .unwrap_or_default(),
        TmdbMediaKind::Tv => details
            .created_by
            .into_iter()
            .map(|p| p.name)
            .find(|n| !n.trim().is_empty())
            .unwrap_or_default(),
    };

    Ok(TmdbMediaDetails {
        item: item.clone(),
        genres,
        director,
    })
}

fn fetch_recommendations_sync(
    token: &str,
    seeds: &[(TmdbMediaKind, String)],
    existing_ids: &HashSet<String>,
    lang: Lang,
    tmdb_lang: &str,
) -> Result<Vec<TmdbSearchItem>, String> {
    if seeds.is_empty() {
        return Ok(Vec::new());
    }
    let agent = build_agent();
    let mut collected = Vec::new();
    let mut last_err: Option<String> = None;

    for (kind, id) in seeds.iter().take(5) {
        let kind_seg = match kind {
            TmdbMediaKind::Movie => "movie",
            TmdbMediaKind::Tv => "tv",
        };
        let path = format!(
            "/{kind_seg}/{}/recommendations?language={}",
            encode_query_component(id),
            tmdb_lang
        );
        match tmdb_get_json::<SearchMultiResp>(&agent, &path, token, lang) {
            Ok(resp) => {
                for r in resp.results.into_iter().take(10) {
                    if let Some(item) = r.into_item(Some(*kind)) {
                        collected.push(item);
                    }
                }
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    if collected.is_empty() {
        if let Some(err) = last_err {
            return Err(err);
        }
    }
    Ok(deduplicate_recommendations(collected, existing_ids))
}

pub struct TmdbGenre {
    pub id: u32,
    pub movie_id: u32,
    pub tv_id: u32,
    pub label_ru: &'static str,
    pub label_en: &'static str,
}

pub const TMDB_GENRES: &[TmdbGenre] = &[
    TmdbGenre {
        id: 1,
        movie_id: 878,
        tv_id: 10765,
        label_ru: "Фантастика",
        label_en: "Sci-Fi",
    },
    TmdbGenre {
        id: 2,
        movie_id: 53,
        tv_id: 9648,
        label_ru: "Триллер",
        label_en: "Thriller",
    },
    TmdbGenre {
        id: 3,
        movie_id: 18,
        tv_id: 18,
        label_ru: "Драма",
        label_en: "Drama",
    },
    TmdbGenre {
        id: 4,
        movie_id: 35,
        tv_id: 35,
        label_ru: "Комедия",
        label_en: "Comedy",
    },
    TmdbGenre {
        id: 5,
        movie_id: 28,
        tv_id: 10759,
        label_ru: "Боевик",
        label_en: "Action",
    },
    TmdbGenre {
        id: 6,
        movie_id: 80,
        tv_id: 80,
        label_ru: "Криминал",
        label_en: "Crime",
    },
    TmdbGenre {
        id: 7,
        movie_id: 16,
        tv_id: 16,
        label_ru: "Анимация / Аниме",
        label_en: "Animation / Anime",
    },
    TmdbGenre {
        id: 8,
        movie_id: 14,
        tv_id: 10765,
        label_ru: "Фэнтези",
        label_en: "Fantasy",
    },
    TmdbGenre {
        id: 9,
        movie_id: 9648,
        tv_id: 9648,
        label_ru: "Детектив",
        label_en: "Mystery",
    },
    TmdbGenre {
        id: 10,
        movie_id: 99,
        tv_id: 99,
        label_ru: "Документальное",
        label_en: "Documentary",
    },
];

pub fn resolve_tmdb_genre_ids(kind: TmdbMediaKind, selected_keys: &[u32]) -> Vec<u32> {
    let mut ids = Vec::new();
    for key in selected_keys {
        if let Some(g) = TMDB_GENRES.iter().find(|g| g.id == *key) {
            let gid = match kind {
                TmdbMediaKind::Movie => g.movie_id,
                TmdbMediaKind::Tv => g.tv_id,
            };
            if !ids.contains(&gid) {
                ids.push(gid);
            }
        }
    }
    ids
}

pub fn build_discover_path(kind: TmdbMediaKind, tmdb_genre_ids: &[u32], tmdb_lang: &str) -> String {
    let kind_seg = match kind {
        TmdbMediaKind::Movie => "movie",
        TmdbMediaKind::Tv => "tv",
    };
    let joined = tmdb_genre_ids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    if joined.is_empty() {
        format!(
            "/discover/{kind_seg}?sort_by=vote_average.desc&vote_count.gte=200&language={tmdb_lang}&include_adult=false"
        )
    } else {
        format!(
            "/discover/{kind_seg}?with_genres={joined}&sort_by=vote_average.desc&vote_count.gte=150&language={tmdb_lang}&include_adult=false"
        )
    }
}

pub struct DiscoverGenresReq {
    pub token: Zeroizing<String>,
    pub kind: TmdbMediaKind,
    pub selected_genre_keys: Vec<u32>,
    pub existing_ids: HashSet<String>,
    pub lang: Lang,
    pub tmdb_lang: &'static str,
}

pub fn spawn_discover_by_genres(
    ctx: egui::Context,
    tx: mpsc::Sender<TmdbEvent>,
    req: DiscoverGenresReq,
) {
    let lang = req.lang;
    let Some(slot) = TmdbSlotGuard::try_acquire() else {
        let _ = tx.send(TmdbEvent::Recommendations(Err(busy_tmdb_err(lang))));
        ctx.request_repaint();
        return;
    };
    let (tx_err, ctx_err) = (tx.clone(), ctx.clone());
    if thread::Builder::new()
        .name("krono-tmdb-discover".into())
        .spawn(move || {
            let _guard = slot;
            let res = discover_by_genres_sync(
                &req.token,
                req.kind,
                &req.selected_genre_keys,
                &req.existing_ids,
                req.lang,
                req.tmdb_lang,
            );
            let _ = tx.send(TmdbEvent::Recommendations(res));
            ctx.request_repaint();
        })
        .is_err()
    {
        let _ = tx_err.send(TmdbEvent::Recommendations(Err(busy_tmdb_err(lang))));
        ctx_err.request_repaint();
    }
}

fn discover_by_genres_sync(
    token: &str,
    kind: TmdbMediaKind,
    selected_genre_keys: &[u32],
    existing_ids: &HashSet<String>,
    lang: Lang,
    tmdb_lang: &str,
) -> Result<Vec<TmdbSearchItem>, String> {
    let agent = build_agent();
    let tmdb_ids = resolve_tmdb_genre_ids(kind, selected_genre_keys);
    let path = build_discover_path(kind, &tmdb_ids, tmdb_lang);
    let resp: SearchMultiResp = tmdb_get_json(&agent, &path, token, lang)?;
    let items: Vec<TmdbSearchItem> = resp
        .results
        .into_iter()
        .filter_map(|r| r.into_item(Some(kind)))
        .collect();
    Ok(deduplicate_recommendations(items, existing_ids))
}

#[derive(Deserialize)]
struct OpenLibrarySearchResp {
    #[serde(default)]
    docs: Vec<RawOpenLibraryDoc>,
}

#[derive(Deserialize)]
struct RawOpenLibraryDoc {
    #[serde(default)]
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    author_name: Vec<String>,
    #[serde(default)]
    first_publish_year: Option<i32>,
    #[serde(default)]
    cover_i: Option<i64>,
    #[serde(default)]
    subject: Vec<String>,
}

pub fn parse_openlibrary_json(raw: &str) -> Result<Vec<BookSearchItem>, String> {
    let parsed: OpenLibrarySearchResp =
        serde_json::from_str(raw).map_err(|e| format!("OpenLibrary parse error: {e}"))?;
    let mut out = Vec::new();
    for doc in parsed.docs {
        let Some(title) = doc
            .title
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let key = doc.key.trim();
        let external_id = if key.is_empty() {
            format!("ol:title:{}", title.to_lowercase())
        } else {
            format!("ol:{key}")
        };
        let author = doc
            .author_name
            .into_iter()
            .map(|a| a.trim().to_string())
            .find(|a| !a.is_empty())
            .unwrap_or_default();
        let cover_url = doc
            .cover_i
            .filter(|id| *id > 0)
            .map(|id| format!("https://covers.openlibrary.org/b/id/{id}-M.jpg"));
        let summary = doc
            .subject
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join(", ");
        out.push(BookSearchItem {
            external_id,
            title,
            author,
            year: doc.first_publish_year.filter(|y| *y > 0),
            cover_url,
            summary,
        });
    }
    Ok(out)
}

fn search_books_sync(query: &str, lang: Lang) -> Result<Vec<BookSearchItem>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let agent = build_agent();
    let url = format!(
        "https://openlibrary.org/search.json?q={}&limit=12&fields=key,title,author_name,first_publish_year,cover_i,subject",
        encode_query_component(trimmed)
    );
    let resp = agent
        .get(&url)
        .set("Accept", "application/json")
        .set(
            "User-Agent",
            concat!(
                "Krono/",
                env!("KRONO_APP_VERSION"),
                " (Desktop Knowledge App)"
            ),
        )
        .call()
        .map_err(|err| format_openlibrary_error(err, lang))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("OpenLibrary — {}", network_error_message(e.kind(), lang)))?;
    parse_openlibrary_json(&body)
}

fn format_openlibrary_error(err: ureq::Error, lang: Lang) -> String {
    match (err, lang) {
        (ureq::Error::Status(code, _), Lang::Ru) => format!("Ошибка OpenLibrary (HTTP {code})"),
        (ureq::Error::Status(code, _), Lang::En) => format!("OpenLibrary error (HTTP {code})"),
        (ureq::Error::Transport(t), _) => {
            format!("OpenLibrary — {}", transport_error_message(&t, lang))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_w342_poster_urls() {
        assert_eq!(
            poster_w342_url("/abc.jpg"),
            "https://image.tmdb.org/t/p/w342/abc.jpg"
        );
        assert_eq!(
            poster_w342_url("abc.jpg"),
            "https://image.tmdb.org/t/p/w342/abc.jpg"
        );
    }

    #[test]
    fn detects_v4_bearer_vs_v3_key() {
        assert!(!is_v4_bearer_token("a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6"));
        let jwt = format!("{}.{}.{}", "a".repeat(30), "b".repeat(30), "c".repeat(20));
        assert!(is_v4_bearer_token(&jwt));
    }

    #[test]
    fn encodes_query_utf8() {
        assert_eq!(
            encode_query_component("Дюна 2"),
            "%D0%94%D1%8E%D0%BD%D0%B0%202"
        );
    }

    #[test]
    fn deduplicates_recommendations_excluding_existing() {
        let mk = |id: &str, vote: f64| TmdbSearchItem {
            tmdb_id: id.into(),
            kind: TmdbMediaKind::Movie,
            title: format!("Movie {id}"),
            year: Some(2020),
            vote_average: Some(vote),
            poster_path: None,
            overview: String::new(),
        };
        let existing: HashSet<String> = ["10".to_string()].into_iter().collect();
        let res = deduplicate_recommendations(
            vec![mk("10", 9.0), mk("20", 7.5), mk("30", 8.0), mk("20", 7.5)],
            &existing,
        );
        assert_eq!(
            res.iter().map(|i| i.tmdb_id.as_str()).collect::<Vec<_>>(),
            vec!["20", "30"]
        );
    }

    #[test]
    fn builds_discover_path_with_mapped_genre_ids() {
        let movie_ids = resolve_tmdb_genre_ids(TmdbMediaKind::Movie, &[1, 3]);
        assert_eq!(movie_ids, vec![878, 18]);
        let tv_ids = resolve_tmdb_genre_ids(TmdbMediaKind::Tv, &[1, 5]);
        assert_eq!(tv_ids, vec![10765, 10759]);

        let p = build_discover_path(TmdbMediaKind::Movie, &movie_ids, "ru-RU");
        assert!(p.starts_with("/discover/movie?with_genres=878,18"));
        assert!(p.contains("language=ru-RU"));
    }

    #[test]
    fn parses_openlibrary_json_with_covers_and_fallbacks() {
        let raw = r#"{
            "docs": [
                {
                    "key": "/works/OL123W",
                    "title": "Dune",
                    "author_name": ["Frank Herbert"],
                    "first_publish_year": 1965,
                    "cover_i": 823456,
                    "subject": ["Science fiction", "Desert"]
                },
                {
                    "key": "/works/OL999W",
                    "title": "No Cover Book"
                }
            ]
        }"#;
        let items = parse_openlibrary_json(raw).expect("valid json");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].external_id, "ol:/works/OL123W");
        assert_eq!(items[0].author, "Frank Herbert");
        assert_eq!(items[0].year, Some(1965));
        assert_eq!(
            items[0].cover_url.as_deref(),
            Some("https://covers.openlibrary.org/b/id/823456-M.jpg")
        );
        assert_eq!(items[0].summary, "Science fiction, Desert");
        assert_eq!(items[1].cover_url, None);
        assert_eq!(items[1].author, "");
    }

    #[test]
    fn openlibrary_transport_error_omits_query_secrets_and_error_chain() {
        for (lang, expected) in [
            (Lang::En, "OpenLibrary — Connection error"),
            (Lang::Ru, "OpenLibrary — Ошибка подключения"),
        ] {
            let err = ureq::get("unsupported://openlibrary.org/?q=private-search&api_key=secret")
                .call()
                .unwrap_err();
            assert!(matches!(err, ureq::Error::Transport(_)));
            assert_eq!(format_openlibrary_error(err, lang), expected);
        }
    }

    #[test]
    fn sanitize_url_secrets_redacts_api_key_and_bearer() {
        let msg = "https://api.themoviedb.org/3/search/multi?query=dune&api_key=SECRET_KEY_123&language=ru";
        let clean = sanitize_url_secrets(msg);
        assert!(!clean.contains("SECRET_KEY_123"), "{clean}");
        assert!(clean.contains("api_key=***&language=ru"), "{clean}");

        let auth = "header Authorization: Bearer tok_super_secret failed";
        let clean_auth = sanitize_url_secrets(auth);
        assert!(!clean_auth.contains("tok_super_secret"), "{clean_auth}");
        assert!(clean_auth.contains("Bearer ***"), "{clean_auth}");
    }
}
