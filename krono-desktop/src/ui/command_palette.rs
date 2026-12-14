use crate::i18n::{strings, Lang};
use crate::storage::index::SearchHit;
use crate::ui::components::{
    focus_once, hairline_h, keycap_badge, reset_focus_gate, section_heading,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::markdown_preview::EmbeddedNoteData;
use crate::ui::motion::{anim_bool_eased, anim_value_smooth, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::wikilink_peek::{extract_peek_preview_lines, resolve_peek_note_meta, PeekLineKind};
use crate::ui::{
    CanvasAction, CollectionAction, CreateItemKind, CryptoAction, NavTarget, NoteAction,
    SettingsTab, ShellAction, SyncAction, TaskAction, UiAction, VaultAction, ViewMode,
};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Margin, Rect, Sense, Stroke,
};
use krono_core::{
    markdown::Heading,
    note::NoteMeta,
    path::{is_encrypted_note, vault_file_stem, VaultFileKind},
};
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, OnceLock},
    thread,
};

#[derive(Clone, Debug)]
pub struct PendingHeadingJump {
    pub line: usize,
    pub text: String,
}

fn heading_jump_id() -> egui::Id {
    egui::Id::unique("krono_pending_heading_jump")
}

pub fn request_heading_jump(ctx: &egui::Context, line: usize, text: String) {
    ctx.data_mut(|d| {
        d.insert_temp(heading_jump_id(), PendingHeadingJump { line, text });
    });
}

pub fn peek_heading_jump(ctx: &egui::Context) -> Option<PendingHeadingJump> {
    ctx.data(|d| d.get_temp::<PendingHeadingJump>(heading_jump_id()))
}

pub fn clear_heading_jump(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<PendingHeadingJump>(heading_jump_id()));
}

/// Converts a 0-based line index into a character offset for `egui::TextEdit`.
pub fn char_offset_of_line(body: &str, target_line: usize) -> usize {
    if target_line == 0 {
        return 0;
    }
    let mut line_idx = 0usize;
    let mut char_idx = 0usize;
    for ch in body.chars() {
        char_idx += 1;
        if ch == '\n' {
            line_idx += 1;
            if line_idx == target_line {
                return char_idx;
            }
        }
    }
    char_idx
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode<'a> {
    All,
    Commands(&'a str),
    Headings(&'a str),
    QuickTask(&'a str),
}

pub fn parse_palette_mode(raw: &str) -> PaletteMode<'_> {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed
        .strip_prefix('>')
        .or_else(|| trimmed.strip_prefix(':'))
    {
        PaletteMode::Commands(rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix('@') {
        PaletteMode::Headings(rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("+ ") {
        PaletteMode::QuickTask(rest.trim())
    } else if trimmed == "+" {
        PaletteMode::QuickTask("")
    } else {
        PaletteMode::All
    }
}

#[cfg(test)]
pub fn filter_headings<'a>(headings: &'a [Heading], filter: &str) -> Vec<&'a Heading> {
    let f = filter.trim().to_lowercase();
    if f.is_empty() {
        return headings.iter().collect();
    }
    headings
        .iter()
        .filter(|h| h.text.to_lowercase().contains(&f))
        .collect()
}

#[derive(Clone)]
struct PaletteFilterCache {
    key: u64,
    command_indices: Vec<usize>,
    heading_indices: Vec<usize>,
}

struct PreviewRequest {
    gen: u64,
    vault_dir: PathBuf,
    path: String,
    meta_mod: i64,
}

enum PreviewResult {
    Loaded {
        gen: u64,
        vault_dir: PathBuf,
        key: String,
        expected_meta_mod: i64,
        disk_mod: i64,
        data: EmbeddedNoteData,
    },
    Failed {
        gen: u64,
        vault_dir: PathBuf,
        key: String,
        meta_mod: i64,
    },
}

struct PalettePreviewWorker {
    tx: mpsc::Sender<PreviewRequest>,
    rx: Mutex<mpsc::Receiver<PreviewResult>>,
    next_gen: u64,
    in_flight: Option<(PathBuf, String, i64)>,
    failed: HashSet<(String, String, i64)>,
    latest_gen: u64,
}

fn palette_preview_worker(ctx: &egui::Context) -> Arc<Mutex<PalettePreviewWorker>> {
    static WORKER: OnceLock<Arc<Mutex<PalettePreviewWorker>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let worker_ctx = ctx.clone();
            let (tx, requests) = mpsc::channel::<PreviewRequest>();
            let (results, rx) = mpsc::channel::<PreviewResult>();
            thread::Builder::new()
                .name("krono-palette-preview".into())
                .spawn(move || {
                    while let Ok(mut request) = requests.recv() {
                        while let Ok(latest) = requests.try_recv() {
                            request = latest;
                        }
                        let key = request.path.to_lowercase();
                        let result = match crate::storage::vault::read_note(
                            &request.vault_dir,
                            &request.path,
                        ) {
                            Ok((doc, disk_mod, _)) => PreviewResult::Loaded {
                                gen: request.gen,
                                vault_dir: request.vault_dir.clone(),
                                key,
                                expected_meta_mod: request.meta_mod,
                                disk_mod,
                                data: EmbeddedNoteData {
                                    path: request.path,
                                    title: doc.frontmatter.title,
                                    body: doc.body,
                                },
                            },
                            Err(_) => PreviewResult::Failed {
                                gen: request.gen,
                                vault_dir: request.vault_dir,
                                key,
                                meta_mod: request.meta_mod,
                            },
                        };
                        let _ = results.send(result);
                        worker_ctx.request_repaint();
                    }
                })
                .expect("palette preview worker");
            Arc::new(Mutex::new(PalettePreviewWorker {
                tx,
                rx: Mutex::new(rx),
                next_gen: 0,
                in_flight: None,
                failed: HashSet::new(),
                latest_gen: 0,
            }))
        })
        .clone()
}

fn cache_hash<T: Hash>(value: &T) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn drain_preview_worker(
    worker: &Arc<Mutex<PalettePreviewWorker>>,
    current_vault_dir: &Path,
    cache: &mut HashMap<String, (i64, EmbeddedNoteData)>,
) {
    let Ok(mut state) = worker.lock() else { return };
    let mut results = Vec::new();
    if let Ok(rx) = state.rx.lock() {
        while let Ok(result) = rx.try_recv() {
            results.push(result);
        }
    }
    for result in results {
        match result {
            PreviewResult::Loaded {
                gen,
                vault_dir,
                key,
                expected_meta_mod,
                disk_mod,
                data,
            } => {
                if state
                    .in_flight
                    .as_ref()
                    .is_some_and(|_| gen == state.next_gen)
                {
                    state.in_flight = None;
                }
                if vault_dir == current_vault_dir && gen == state.latest_gen {
                    cache.insert(key, (expected_meta_mod.max(disk_mod), data));
                }
            }
            PreviewResult::Failed {
                gen,
                vault_dir,
                key,
                meta_mod,
            } => {
                if state
                    .in_flight
                    .as_ref()
                    .is_some_and(|_| gen == state.next_gen)
                {
                    state.in_flight = None;
                }
                if vault_dir == current_vault_dir && gen == state.latest_gen {
                    let vault_key = vault_dir.to_string_lossy().into_owned();
                    if state.failed.len() >= 128 {
                        state.failed.clear();
                    }
                    state.failed.insert((vault_key, key, meta_mod));
                }
            }
        }
    }
    while cache.len() > 128 {
        if let Some(key) = cache.keys().next().cloned() {
            cache.remove(&key);
        }
    }
}

pub struct PaletteData<'a> {
    pub hits: &'a [SearchHit],
    pub all_tags: &'a [(String, usize)],
    pub notes: &'a [NoteMeta],
    pub current_note_title: &'a str,
    pub current_note_body: &'a str,
    pub current_headings: &'a [Heading],
    pub vault_dir: &'a Path,
}

#[derive(Clone)]
struct PaletteCommand {
    icon: Icon,
    label: &'static str,
    action: UiAction,
}

enum PaletteEntry {
    Note(SearchHit),
    Command(PaletteCommand),
    Heading(Heading),
    QuickTask(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteOutcome {
    /// Already closed, including the fade-out animation.
    Closed,
    /// Remains open at the end of the frame.
    StillOpen,
    /// Dismissed by Escape or a backdrop click.
    Cancelled,
    /// Closed by executing an entry or command.
    Executed,
}

#[derive(Debug)]
pub struct PaletteRenderResult {
    pub query_changed: bool,
    pub actions: Vec<UiAction>,
    pub outcome: PaletteOutcome,
}

#[allow(clippy::too_many_arguments)]
pub fn render_command_palette(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    open: &mut bool,
    query: &mut String,
    selected_idx: &mut usize,
    data: &PaletteData<'_>,
    embedded_notes_cache: &mut HashMap<String, (i64, EmbeddedNoteData)>,
) -> PaletteRenderResult {
    let was_open = *open;
    let mut outcome = if was_open {
        PaletteOutcome::StillOpen
    } else {
        PaletteOutcome::Closed
    };
    let anim_t = anim_bool_eased(ctx, egui::Id::unique("palette_open_anim"), *open, 0.14);
    if !*open && anim_t < 0.01 {
        reset_focus_gate(ctx, egui::Id::unique("palette_foc_gate"));
        return PaletteRenderResult {
            query_changed: false,
            actions: Vec::new(),
            outcome,
        };
    }

    let worker = palette_preview_worker(ctx);
    drain_preview_worker(&worker, data.vault_dir, embedded_notes_cache);
    let s = strings(lang);
    let mut actions = Vec::new();
    let mut query_changed = false;

    if *open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return PaletteRenderResult {
            query_changed,
            actions,
            outcome: PaletteOutcome::Cancelled,
        };
    }

    let screen = ctx.viewport_rect();
    let backdrop_alpha = if p.is_dark { 145.0 } else { 85.0 };
    egui::Area::new(egui::Id::unique("palette_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (backdrop_alpha * anim_t) as u8),
            );
            if was_open && resp.clicked() {
                *open = false;
                outcome = PaletteOutcome::Cancelled;
            }
        });

    if !*open {
        return PaletteRenderResult {
            query_changed,
            actions,
            outcome,
        };
    }

    let all_commands = [
        PaletteCommand {
            icon: Icon::Plus,
            label: s.action_new_note,
            action: ShellAction::OpenCreateModal(Some(CreateItemKind::Note)).into(),
        },
        PaletteCommand {
            icon: Icon::Board,
            label: s.action_new_custom_board,
            action: ShellAction::OpenCreateModal(Some(CreateItemKind::Board)).into(),
        },
        PaletteCommand {
            icon: Icon::Table,
            label: s.action_new_custom_table,
            action: ShellAction::OpenCreateModal(Some(CreateItemKind::Table)).into(),
        },
        PaletteCommand {
            icon: Icon::Canvas,
            label: s.action_new_canvas,
            action: ShellAction::OpenCreateModal(Some(CreateItemKind::Canvas)).into(),
        },
        PaletteCommand {
            icon: Icon::Sparkles,
            label: s.action_scratchpad,
            action: ShellAction::OpenScratchpad.into(),
        },
        PaletteCommand {
            icon: Icon::LayoutGrid,
            label: s.action_toggle_sb_modules,
            action: ShellAction::ToggleSidebarModules.into(),
        },
        PaletteCommand {
            icon: Icon::CalendarDays,
            label: s.action_daily_note,
            action: NoteAction::OpenTodayNote.into(),
        },
        PaletteCommand {
            icon: Icon::Task,
            label: s.tasks_title,
            action: ShellAction::SetViewMode(ViewMode::Tasks).into(),
        },
        PaletteCommand {
            icon: Icon::CalendarDays,
            label: s.tasks_carry_over_btn,
            action: TaskAction::CarryOverDailyTasks.into(),
        },
        PaletteCommand {
            icon: Icon::Notes,
            label: s.weekly_review_action,
            action: TaskAction::GenerateWeeklyReview.into(),
        },
        PaletteCommand {
            icon: Icon::CircleHelp,
            label: s.action_md_help,
            action: ShellAction::OpenSettings(SettingsTab::MarkdownHelp).into(),
        },
        PaletteCommand {
            icon: Icon::Sync,
            label: s.action_sync_github,
            action: SyncAction::SyncNow.into(),
        },
        PaletteCommand {
            icon: if p.is_dark { Icon::Sun } else { Icon::Moon },
            label: s.action_toggle_theme,
            action: ShellAction::ToggleTheme.into(),
        },
        PaletteCommand {
            icon: Icon::Globe,
            label: s.action_toggle_lang,
            action: ShellAction::ToggleLang.into(),
        },
        PaletteCommand {
            icon: Icon::SidebarToggle,
            label: s.action_toggle_sidebar,
            action: ShellAction::ToggleSidebar.into(),
        },
        PaletteCommand {
            icon: Icon::InspectorToggle,
            label: s.action_toggle_inspector,
            action: ShellAction::ToggleInspector.into(),
        },
        PaletteCommand {
            icon: Icon::Notes,
            label: s.action_view_editor,
            action: ShellAction::SetViewMode(ViewMode::Editor).into(),
        },
        PaletteCommand {
            icon: Icon::Table,
            label: s.action_view_table,
            action: ShellAction::SetViewMode(ViewMode::Table).into(),
        },
        PaletteCommand {
            icon: Icon::Board,
            label: s.action_view_board,
            action: ShellAction::SetViewMode(ViewMode::Board).into(),
        },
        PaletteCommand {
            icon: Icon::Graph,
            label: s.action_view_graph,
            action: ShellAction::SetViewMode(ViewMode::Graph).into(),
        },
        PaletteCommand {
            icon: Icon::Settings,
            label: s.action_open_settings,
            action: ShellAction::OpenSettings(SettingsTab::General).into(),
        },
        PaletteCommand {
            icon: Icon::Search,
            label: s.action_global_replace,
            action: VaultAction::OpenGlobalReplace.into(),
        },
        PaletteCommand {
            icon: Icon::Sparkles,
            label: s.action_rename_tag,
            action: VaultAction::OpenTagRename(None).into(),
        },
        PaletteCommand {
            icon: Icon::Maximize,
            label: s.action_toggle_zen,
            action: ShellAction::ToggleZenMode.into(),
        },
        PaletteCommand {
            icon: Icon::Split,
            label: s.action_toggle_split,
            action: ShellAction::ToggleSplitRight.into(),
        },
        PaletteCommand {
            icon: Icon::Lock,
            label: s.action_new_encrypted_note,
            action: CryptoAction::OpenCreateEncryptedNote.into(),
        },
        PaletteCommand {
            icon: Icon::Lock,
            label: s.action_encrypt_current_note,
            action: CryptoAction::OpenEncryptCurrentNote.into(),
        },
        PaletteCommand {
            icon: Icon::Lock,
            label: s.action_lock_vault_now,
            action: CryptoAction::LockVaultNow.into(),
        },
        PaletteCommand {
            icon: Icon::FileOutput,
            label: s.action_export_html,
            action: VaultAction::ExportNoteHtml.into(),
        },
        PaletteCommand {
            icon: Icon::FileOutput,
            label: s.action_export_pdf,
            action: VaultAction::ExportNotePdf.into(),
        },
    ];

    let mode = parse_palette_mode(query);
    let palette_input_id = egui::Id::unique("palette_search_input");
    let cursor_char_idx = egui::TextEdit::load_state(ctx, palette_input_id)
        .and_then(|st| st.cursor.char_range())
        .map(|r| r.primary.index.0)
        .unwrap_or_else(|| query.chars().count());
    let active_tag_tok = if mode == PaletteMode::All {
        krono_core::search::find_active_tag_token(query, cursor_char_idx)
    } else {
        None
    };
    let tag_suggestions = active_tag_tok
        .as_ref()
        .map(|tok| krono_core::search::suggest_tags(&tok.query, data.all_tags, 8))
        .unwrap_or_default();

    let mut tag_sel_idx = 0usize;
    let mut chosen_tag_to_apply: Option<String> = None;
    let tag_popup_active = !tag_suggestions.is_empty();
    if tag_popup_active {
        let cur_q = active_tag_tok
            .as_ref()
            .map(|t| t.query.clone())
            .unwrap_or_default();
        let q_mem_id = egui::Id::unique("palette_tag_last_q");
        let idx_mem_id = egui::Id::unique("palette_tag_sel_idx");
        let prev_q = ctx.data(|d| d.get_temp::<String>(q_mem_id));
        tag_sel_idx = if prev_q.as_deref() == Some(cur_q.as_str()) {
            ctx.data(|d| d.get_temp::<usize>(idx_mem_id)).unwrap_or(0)
        } else {
            0
        };
        if tag_sel_idx >= tag_suggestions.len() {
            tag_sel_idx = 0;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            tag_sel_idx = (tag_sel_idx + 1) % tag_suggestions.len();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            tag_sel_idx = (tag_sel_idx + tag_suggestions.len() - 1) % tag_suggestions.len();
        }
        let tab_or_enter = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        });
        if tab_or_enter {
            chosen_tag_to_apply = Some(tag_suggestions[tag_sel_idx].tag.clone());
        }
        ctx.data_mut(|d| {
            d.insert_temp(q_mem_id, cur_q);
            d.insert_temp(idx_mem_id, tag_sel_idx);
        });
    }

    let parsed_query = krono_core::search::parse_search_query(query);
    let hits_fingerprint = cache_hash(&data.hits.iter().map(|h| &h.path).collect::<Vec<_>>());
    let headings_fingerprint = cache_hash(
        &data
            .current_headings
            .iter()
            .map(|h| (&h.text, h.line))
            .collect::<Vec<_>>(),
    );
    let query_hash = cache_hash(&query.trim());
    let filter_key = cache_hash(&(
        query_hash,
        query.len(),
        lang as u8,
        hits_fingerprint,
        headings_fingerprint,
    ));
    let cached_filter = ctx
        .data(|d| d.get_temp::<PaletteFilterCache>(egui::Id::unique("krono_palette_filter_cache")));
    let filter = cached_filter
        .filter(|c| c.key == filter_key)
        .unwrap_or_else(|| {
            let command_filter = match mode {
                PaletteMode::Commands(f) => f,
                PaletteMode::All => query.trim(),
                _ => "",
            }
            .to_lowercase();
            let command_indices = all_commands
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    (command_filter.is_empty() || c.label.to_lowercase().contains(&command_filter))
                        .then_some(i)
                })
                .collect();
            let heading_filter = match mode {
                PaletteMode::Headings(f) => f,
                _ => "",
            }
            .to_lowercase();
            let heading_indices = data
                .current_headings
                .iter()
                .enumerate()
                .filter_map(|(i, h)| {
                    (heading_filter.is_empty() || h.text.to_lowercase().contains(&heading_filter))
                        .then_some(i)
                })
                .collect();
            let built = PaletteFilterCache {
                key: filter_key,
                command_indices,
                heading_indices,
            };
            ctx.data_mut(|d| {
                d.insert_temp(
                    egui::Id::unique("krono_palette_filter_cache"),
                    built.clone(),
                )
            });
            built
        });

    let mut entries: Vec<PaletteEntry> = Vec::new();
    match mode {
        PaletteMode::Commands(_) => {
            for &i in filter.command_indices.iter().take(16) {
                entries.push(PaletteEntry::Command(all_commands[i].clone()));
            }
        }
        PaletteMode::Headings(_) => {
            for &i in filter.heading_indices.iter().take(24) {
                entries.push(PaletteEntry::Heading(data.current_headings[i].clone()));
            }
        }
        PaletteMode::QuickTask(task_text) => {
            entries.push(PaletteEntry::QuickTask(task_text.to_string()));
        }
        PaletteMode::All => {
            let matching_cmds: Vec<PaletteCommand> = filter
                .command_indices
                .iter()
                .map(|&i| all_commands[i].clone())
                .collect();
            for hit in data.hits.iter().take(8) {
                entries.push(PaletteEntry::Note(hit.clone()));
            }
            for cmd in matching_cmds.into_iter().take(6) {
                entries.push(PaletteEntry::Command(cmd));
            }
        }
    }

    if entries.is_empty() {
        *selected_idx = 0;
    } else if *selected_idx >= entries.len() {
        *selected_idx = entries.len() - 1;
    }

    let mut nav_moved = false;
    if !tag_popup_active {
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !entries.is_empty() {
            *selected_idx = (*selected_idx + 1) % entries.len();
            nav_moved = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !entries.is_empty() {
            *selected_idx = (*selected_idx + entries.len() - 1) % entries.len();
            nav_moved = true;
        }
    }
    let sel_mem_id = egui::Id::unique("palette_prev_selected_idx");
    let prev_sel = ctx.data(|d| d.get_temp::<usize>(sel_mem_id));
    if prev_sel != Some(*selected_idx) {
        ctx.data_mut(|d| d.insert_temp(sel_mem_id, *selected_idx));
        nav_moved = true;
    }
    let ctrl_enter =
        !tag_popup_active && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
    let shift_enter = !tag_popup_active
        && ctx.input(|i| {
            i.modifiers.shift && !i.modifiers.command && i.key_pressed(egui::Key::Enter)
        });
    let enter_trigger = !tag_popup_active
        && !ctrl_enter
        && !shift_enter
        && ctx.input(|i| i.key_pressed(egui::Key::Enter));

    if shift_enter && mode == PaletteMode::All {
        let title = query.trim();
        if !title.is_empty() && !title.contains(':') && !title.starts_with('#') {
            actions.push(NoteAction::OpenOrCreateWikilink(title.to_string()).into());
            *open = false;
            return PaletteRenderResult {
                query_changed,
                actions,
                outcome: PaletteOutcome::Executed,
            };
        }
    }

    let two_col = screen.width() >= 760.0;
    let modal_w = if two_col {
        740.0_f32.min((screen.width() - 28.0).max(480.0))
    } else {
        540.0_f32.min((screen.width() - 24.0).max(280.0))
    };
    let glide_y = (if screen.width() < 600.0 { 44.0 } else { 86.0 }) - (1.0 - anim_t) * 12.0;

    egui::Area::new(egui::Id::unique("palette_modal"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, glide_y))
        .show(ctx, |ui| {
            crate::ui::empty_state::glass_frame(
                ui,
                p,
                crate::ui::empty_state::GlassTier::Thick,
                CornerRadius::same(12),
                Margin::same(0),
                anim_t,
                |ui| {
                    ui.set_width(modal_w);

                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(ir.center(), vec2(15.0, 15.0)),
                                    Icon::Search,
                                    p.accent_text,
                                );
                                let input_resp = ui.add(
                                    egui::TextEdit::singleline(query)
                                        .id(palette_input_id)
                                        .hint_text(s.palette_placeholder)
                                        .frame(egui::Frame::NONE)
                                        .font(font_body(15.0))
                                        .desired_width(ui.available_width() - 44.0),
                                );
                                focus_once(
                                    ui.ctx(),
                                    egui::Id::unique("palette_foc_gate"),
                                    *open,
                                    input_resp.id,
                                );
                                if input_resp.changed() {
                                    query_changed = true;
                                    *selected_idx = 0;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        keycap_badge(ui, p, "ESC");
                                    },
                                );
                            });

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(
                                    egui::RichText::new(s.palette_ops_hint)
                                        .font(font_body(11.0))
                                        .color(p.text_muted),
                                );
                                for op in ["tag:", "status:", "path:"] {
                                    let chip = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(op)
                                                .font(font_mono(11.0))
                                                .color(p.accent_text),
                                        )
                                        .fill(with_alpha(p.accent, 0.10))
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(vec2(0.0, 18.0)),
                                    );
                                    if chip.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        if !query.is_empty() && !query.ends_with(char::is_whitespace) {
                                            query.push(' ');
                                        }
                                        query.push_str(op);
                                        query_changed = true;
                                        *selected_idx = 0;
                                        ctx.memory_mut(|m| m.request_focus(palette_input_id));
                                    }
                                }
                                for (mode_prefix, mode_lbl) in [
                                    (">", match lang { Lang::Ru => "> команды", Lang::En => "> cmds" }),
                                    ("@", match lang { Lang::Ru => "@ заголовки", Lang::En => "@ headings" }),
                                    ("+ ", match lang { Lang::Ru => "+ задача", Lang::En => "+ task" }),
                                ] {
                                    let chip = ui.add(
                                        egui::Button::new(
                                            egui::RichText::new(mode_lbl)
                                                .font(font_mono(11.0))
                                                .color(p.text_secondary),
                                        )
                                        .fill(p.bg_hover)
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(vec2(0.0, 18.0)),
                                    );
                                    if chip.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        *query = mode_prefix.to_string();
                                        query_changed = true;
                                        *selected_idx = 0;
                                        ctx.memory_mut(|m| m.request_focus(palette_input_id));
                                    }
                                }
                            });

                            if tag_popup_active {
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                                    for (idx, sug) in tag_suggestions.iter().enumerate() {
                                        let is_sel = idx == tag_sel_idx;
                                        let label = format!("#{} · {}", sug.tag, sug.count);
                                        let fill = if is_sel {
                                            p.accent_soft
                                        } else {
                                            p.bg_sidebar
                                        };
                                        let stroke = if is_sel {
                                            Stroke::new(1.0_f32, p.accent)
                                        } else {
                                            Stroke::new(1.0_f32, p.border_hairline)
                                        };
                                        let col = if is_sel {
                                            p.accent_text
                                        } else {
                                            p.text_secondary
                                        };
                                        let btn = ui.add(
                                            egui::Button::new(
                                                egui::RichText::new(label)
                                                    .font(font_mono(11.5))
                                                    .color(col),
                                            )
                                            .fill(fill)
                                            .stroke(stroke)
                                            .corner_radius(CornerRadius::same(5))
                                            .min_size(vec2(0.0, 22.0)),
                                        );
                                        if btn.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                            chosen_tag_to_apply = Some(sug.tag.clone());
                                        }
                                    }
                                });
                            }

                            if let (Some(chosen), Some(tok)) =
                                (chosen_tag_to_apply.as_deref(), active_tag_tok.as_ref())
                            {
                                let (new_q, new_cur) =
                                    krono_core::search::replace_active_tag_token(query, tok, chosen);
                                *query = new_q;
                                query_changed = true;
                                *selected_idx = 0;
                                if let Some(mut st) = egui::TextEdit::load_state(ctx, palette_input_id)
                                {
                                    st.cursor.set_char_range(Some(
                                        egui::text::CCursorRange::one(egui::text::CCursor::new(
                                            new_cur,
                                        )),
                                    ));
                                    st.store(ctx, palette_input_id);
                                }
                                ctx.memory_mut(|m| m.request_focus(palette_input_id));
                            }
                        });

                    hairline_h(ui, p);

                    let left_w = if two_col { modal_w * 0.56 } else { modal_w };
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.vertical(|ui| {
                            ui.set_width(left_w);
                            egui::ScrollArea::vertical()
                                .id_salt("palette_list_scroll")
                                .max_height(356.0)
                                .show(ui, |ui| {
                                    egui::Frame::NONE
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            if entries.is_empty() {
                                                ui.add_space(18.0);
                                                ui.vertical_centered(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(s.palette_no_results)
                                                            .font(font_body(13.0))
                                                            .color(p.text_muted),
                                                    );
                                                });
                                                ui.add_space(18.0);
                                                return;
                                            }

                                            enum SlotKind<'a> {
                                                Note(&'a SearchHit),
                                                Command(&'a PaletteCommand),
                                                Heading(&'a Heading),
                                                QuickTask(&'a str),
                                            }
                                            struct PaletteSlot<'a> {
                                                is_sel: bool,
                                                rect: Rect,
                                                resp: egui::Response,
                                                kind: SlotKind<'a>,
                                            }

                                            let content_top = ui.cursor().top();
                                            let mut shown_notes_hdr = false;
                                            let mut shown_cmds_hdr = false;
                                            let mut shown_headings_hdr = false;
                                            let mut slots: Vec<PaletteSlot<'_>> =
                                                Vec::with_capacity(entries.len());
                                            let mut active_rect: Option<Rect> = None;

                                            for (idx, entry) in entries.iter().enumerate() {
                                                let is_sel = idx == *selected_idx;
                                                match entry {
                                                    PaletteEntry::Note(hit) => {
                                                        if !shown_notes_hdr {
                                                            shown_notes_hdr = true;
                                                            ui.add_space(2.0);
                                                            section_heading(ui, p, s.palette_notes_header);
                                                            ui.add_space(4.0);
                                                        }
                                                        let w = ui.available_width();
                                                        let row_h = if hit.snippet.is_empty() {
                                                            32.0
                                                        } else {
                                                            46.0
                                                        };
                                                        let (rect, resp) = ui.allocate_exact_size(
                                                            vec2(w, row_h),
                                                            Sense::click(),
                                                        );
                                                        if is_sel && nav_moved {
                                                            resp.scroll_to_me(Some(egui::Align::Center));
                                                        }
                                                        if is_sel {
                                                            active_rect = Some(rect);
                                                        }
                                                        slots.push(PaletteSlot {
                                                            is_sel,
                                                            rect,
                                                            resp,
                                                            kind: SlotKind::Note(hit),
                                                        });
                                                    }
                                                    PaletteEntry::Command(cmd) => {
                                                        if !shown_cmds_hdr {
                                                            shown_cmds_hdr = true;
                                                            if shown_notes_hdr {
                                                                ui.add_space(8.0);
                                                            }
                                                            section_heading(
                                                                ui,
                                                                p,
                                                                s.palette_actions_header,
                                                            );
                                                            ui.add_space(4.0);
                                                        }
                                                        let w = ui.available_width();
                                                        let (rect, resp) = ui.allocate_exact_size(
                                                            vec2(w, 30.0),
                                                            Sense::click(),
                                                        );
                                                        if is_sel && nav_moved {
                                                            resp.scroll_to_me(Some(egui::Align::Center));
                                                        }
                                                        if is_sel {
                                                            active_rect = Some(rect);
                                                        }
                                                        slots.push(PaletteSlot {
                                                            is_sel,
                                                            rect,
                                                            resp,
                                                            kind: SlotKind::Command(cmd),
                                                        });
                                                    }
                                                    PaletteEntry::Heading(h) => {
                                                        if !shown_headings_hdr {
                                                            shown_headings_hdr = true;
                                                            ui.add_space(2.0);
                                                            section_heading(
                                                                ui,
                                                                p,
                                                                match lang {
                                                                    Lang::Ru => "ЗАГОЛОВКИ ЗАМЕТКИ",
                                                                    Lang::En => "NOTE HEADINGS",
                                                                },
                                                            );
                                                            ui.add_space(4.0);
                                                        }
                                                        let w = ui.available_width();
                                                        let (rect, resp) = ui.allocate_exact_size(
                                                            vec2(w, 30.0),
                                                            Sense::click(),
                                                        );
                                                        if is_sel && nav_moved {
                                                            resp.scroll_to_me(Some(egui::Align::Center));
                                                        }
                                                        if is_sel {
                                                            active_rect = Some(rect);
                                                        }
                                                        slots.push(PaletteSlot {
                                                            is_sel,
                                                            rect,
                                                            resp,
                                                            kind: SlotKind::Heading(h),
                                                        });
                                                    }
                                                    PaletteEntry::QuickTask(text) => {
                                                        let w = ui.available_width();
                                                        let (rect, resp) = ui.allocate_exact_size(
                                                            vec2(w, 38.0),
                                                            Sense::click(),
                                                        );
                                                        if is_sel {
                                                            active_rect = Some(rect);
                                                        }
                                                        slots.push(PaletteSlot {
                                                            is_sel,
                                                            rect,
                                                            resp,
                                                            kind: SlotKind::QuickTask(text.as_str()),
                                                        });
                                                    }
                                                }
                                            }

                                    // Paint smoothly gliding active selection pill behind rows
                                    if let Some(target) = active_rect {
                                        let rel_y = target.top() - content_top;
                                        let pill_rel_y = anim_value_smooth(
                                            ctx,
                                            egui::Id::unique("palette_pill_rel_y"),
                                            rel_y,
                                            0.10,
                                        );
                                        let pill_h = anim_value_smooth(
                                            ctx,
                                            egui::Id::unique("palette_pill_h"),
                                            target.height(),
                                            0.10,
                                        );
                                        let pill_r = Rect::from_min_size(
                                            pos2(target.left(), content_top + pill_rel_y),
                                            vec2(target.width(), pill_h.max(24.0)),
                                        );
                                        ui.painter().rect_filled(
                                            pill_r,
                                            CornerRadius::same(7),
                                            p.bg_selected,
                                        );
                                    }

                                    for slot in slots {
                                        let hov_t = anim_bool_eased(
                                            ctx,
                                            slot.resp.id.with("hov"),
                                            slot.resp.hovered(),
                                            0.08,
                                        );
                                        if !slot.is_sel && hov_t > 0.01 {
                                            ui.painter().rect_filled(
                                                slot.rect,
                                                CornerRadius::same(7),
                                                with_alpha(p.bg_hover, hov_t),
                                            );
                                        }

                                        let rect = slot.rect;
                                        let is_sel = slot.is_sel;
                                        match slot.kind {
                                            SlotKind::Note(hit) => {
                                                let hit_icon = match hit.kind {
                                                    VaultFileKind::Board => Icon::Board,
                                                    VaultFileKind::Table => Icon::Table,
                                                    VaultFileKind::Canvas => Icon::Canvas,
                                                    VaultFileKind::Storyboard => Icon::Clapperboard,
                                                    _ => Icon::Document,
                                                };
                                                draw_icon(
                                                    ui.painter(),
                                                    Rect::from_center_size(
                                                        pos2(rect.left() + 16.0, rect.top() + 16.0),
                                                        vec2(14.0, 14.0),
                                                    ),
                                                    hit_icon,
                                                    if is_sel {
                                                        p.text_primary
                                                    } else {
                                                        p.text_muted
                                                    },
                                                );
                                                let path_hint = if rect.width() >= 390.0 {
                                                    Some(hit.path.clone())
                                                } else {
                                                    hit.path
                                                        .rsplit_once('/')
                                                        .map(|(folder, _)| format!("{folder}/"))
                                                };
                                                let path_g = path_hint.map(|ph| {
                                                    let mut pjob = egui::text::LayoutJob::single_section(
                                                        ph,
                                                        egui::TextFormat {
                                                            font_id: font_mono(10.5),
                                                            color: p.text_muted,
                                                            ..Default::default()
                                                        },
                                                    );
                                                    pjob.wrap = egui::text::TextWrapping {
                                                        max_width: (rect.width() * 0.36).max(60.0),
                                                        max_rows: 1,
                                                        break_anywhere: false,
                                                        overflow_character: Some('…'),
                                                    };
                                                    ui.fonts_mut(|f| f.layout_job(pjob))
                                                });
                                                let title_max_w = (rect.width()
                                                    - if let Some(ref pg) = path_g {
                                                        pg.size().x + 52.0
                                                    } else {
                                                        44.0
                                                    })
                                                .max(80.0);
                                                let mut tjob =
                                                    egui::text::LayoutJob::single_section(
                                                        hit.title.clone(),
                                                        egui::TextFormat {
                                                            font_id: font_medium(13.5),
                                                            color: p.text_primary,
                                                            ..Default::default()
                                                        },
                                                    );
                                                tjob.wrap = egui::text::TextWrapping {
                                                    max_width: title_max_w,
                                                    max_rows: 1,
                                                    break_anywhere: false,
                                                    overflow_character: Some('…'),
                                                };
                                                let title_g = ui.fonts_mut(|f| f.layout_job(tjob));
                                                ui.painter().galley(
                                                    pos2(rect.left() + 34.0, rect.top() + 7.0),
                                                    title_g,
                                                    p.text_primary,
                                                );
                                                if let Some(path_g) = path_g {
                                                    ui.painter().galley(
                                                        pos2(
                                                            rect.right() - 10.0 - path_g.size().x,
                                                            rect.top() + 9.0,
                                                        ),
                                                        path_g,
                                                        p.text_muted,
                                                    );
                                                }
                                                if !hit.snippet.is_empty() {
                                                    let mut sjob = egui::text::LayoutJob::default();
                                                    let normal_fmt = egui::TextFormat {
                                                        font_id: font_body(11.5),
                                                        color: p.text_secondary,
                                                        ..Default::default()
                                                    };
                                                    let hl_fmt = egui::TextFormat {
                                                        font_id: font_medium(11.5),
                                                        color: p.accent_text,
                                                        background: with_alpha(p.accent, 0.18),
                                                        ..Default::default()
                                                    };
                                                    for part in krono_core::search::highlight_snippet(
                                                        &hit.snippet,
                                                        &parsed_query.terms,
                                                    ) {
                                                        sjob.append(
                                                            &part.text,
                                                            0.0,
                                                            if part.highlighted {
                                                                hl_fmt.clone()
                                                            } else {
                                                                normal_fmt.clone()
                                                            },
                                                        );
                                                    }
                                                    sjob.wrap = egui::text::TextWrapping {
                                                        max_width: (rect.width() - 48.0).max(40.0),
                                                        max_rows: 1,
                                                        break_anywhere: true,
                                                        overflow_character: Some('…'),
                                                    };
                                                    let sg = ui.fonts_mut(|f| f.layout_job(sjob));
                                                    ui.painter().galley(
                                                        pos2(rect.left() + 34.0, rect.top() + 25.0),
                                                        sg,
                                                        p.text_secondary,
                                                    );
                                                }

                                                if is_sel && ctrl_enter {
                                                    match hit.kind {
                                                        VaultFileKind::Board | VaultFileKind::Table => {
                                                            actions.push(ShellAction::OpenInSplit(
                                                                NavTarget::Collection(hit.path.clone()),
                                                            ).into());
                                                            *open = false;
                                                            outcome = PaletteOutcome::Executed;
                                                        }
                                                        VaultFileKind::Canvas
                                                        | VaultFileKind::Storyboard => {}
                                                        _ => {
                                                            actions.push(ShellAction::OpenInSplit(
                                                                NavTarget::Note(hit.path.clone()),
                                                            ).into());
                                                            *open = false;
                                                            outcome = PaletteOutcome::Executed;
                                                        }
                                                    }
                                                } else if slot
                                                    .resp
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                    || (enter_trigger && is_sel)
                                                {
                                                    match hit.kind {
                                                        VaultFileKind::Board | VaultFileKind::Table => {
                                                            actions.push(CollectionAction::OpenCollection(
                                                                hit.path.clone(),
                                                            ).into());
                                                        }
                                                        VaultFileKind::Canvas => {
                                                            actions.push(CanvasAction::OpenCanvas(
                                                                hit.path.clone(),
                                                            ).into());
                                                        }
                                                        VaultFileKind::Storyboard => {
                                                            actions.push(
                                                                crate::ui::StoryboardAction::OpenStoryboard(
                                                                    hit.path.clone(),
                                                                )
                                                                .into(),
                                                            );
                                                        }
                                                        _ => {
                                                            actions.push(NoteAction::OpenNote(
                                                                hit.path.clone(),
                                                            ).into());
                                                            actions.push(ShellAction::SetViewMode(
                                                                ViewMode::Editor,
                                                            ).into());
                                                        }
                                                    }
                                                    *open = false;
                                                    outcome = PaletteOutcome::Executed;
                                                }
                                            }
                                            SlotKind::Command(cmd) => {
                                                draw_icon(
                                                    ui.painter(),
                                                    Rect::from_center_size(
                                                        pos2(rect.left() + 16.0, rect.center().y),
                                                        vec2(14.0, 14.0),
                                                    ),
                                                    cmd.icon,
                                                    if is_sel {
                                                        p.text_primary
                                                    } else {
                                                        p.text_secondary
                                                    },
                                                );
                                                let g = ui.painter().layout_no_wrap(
                                                    cmd.label.to_string(),
                                                    font_medium(13.0),
                                                    p.text_primary,
                                                );
                                                ui.painter().galley(
                                                    pos2(
                                                        rect.left() + 34.0,
                                                        rect.center().y - g.size().y * 0.5,
                                                    ),
                                                    g,
                                                    p.text_primary,
                                                );
                                                if slot
                                                    .resp
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                    || (enter_trigger && is_sel)
                                                {
                                                    actions.push(cmd.action.clone());
                                                    *open = false;
                                                    outcome = PaletteOutcome::Executed;
                                                }
                                            }
                                            SlotKind::Heading(h) => {
                                                let badge = format!("H{}", h.level.clamp(1, 6));
                                                let bg = ui.painter().layout_no_wrap(
                                                    badge,
                                                    font_mono(10.5),
                                                    p.accent_text,
                                                );
                                                let badge_r = Rect::from_min_size(
                                                    pos2(rect.left() + 8.0, rect.center().y - 9.0),
                                                    vec2(24.0, 18.0),
                                                );
                                                ui.painter().rect_filled(
                                                    badge_r,
                                                    CornerRadius::same(4),
                                                    p.accent_soft,
                                                );
                                                ui.painter().galley(
                                                    pos2(
                                                        badge_r.center().x - bg.size().x * 0.5,
                                                        badge_r.center().y - bg.size().y * 0.5,
                                                    ),
                                                    bg,
                                                    p.accent_text,
                                                );
                                                let g = ui.painter().layout_no_wrap(
                                                    h.text.clone(),
                                                    font_medium(13.0),
                                                    p.text_primary,
                                                );
                                                ui.painter().galley(
                                                    pos2(
                                                        rect.left() + 38.0,
                                                        rect.center().y - g.size().y * 0.5,
                                                    ),
                                                    g,
                                                    p.text_primary,
                                                );
                                                if slot
                                                    .resp
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                    || (enter_trigger && is_sel)
                                                {
                                                    actions.push(NoteAction::JumpToHeading {
                                                        path: None,
                                                        line: h.line,
                                                        text: h.text.clone(),
                                                    }.into());
                                                    *open = false;
                                                    outcome = PaletteOutcome::Executed;
                                                }
                                            }
                                            SlotKind::QuickTask(text) => {
                                                let empty = text.trim().is_empty();
                                                draw_icon(
                                                    ui.painter(),
                                                    Rect::from_center_size(
                                                        pos2(rect.left() + 16.0, rect.center().y),
                                                        vec2(14.0, 14.0),
                                                    ),
                                                    Icon::Task,
                                                    p.accent_text,
                                                );
                                                let lbl = if empty {
                                                    match lang {
                                                        Lang::Ru => "Введите текст задачи после «+ »…".to_string(),
                                                        Lang::En => "Type a task after \"+ \"…".to_string(),
                                                    }
                                                } else {
                                                    match lang {
                                                        Lang::Ru => format!("Добавить в сегодня: {text}"),
                                                        Lang::En => format!("Add to Today: {text}"),
                                                    }
                                                };
                                                let g = ui.painter().layout_no_wrap(
                                                    lbl,
                                                    font_medium(13.0),
                                                    if empty { p.text_muted } else { p.text_primary },
                                                );
                                                ui.painter().galley(
                                                    pos2(
                                                        rect.left() + 34.0,
                                                        rect.center().y - g.size().y * 0.5,
                                                    ),
                                                    g,
                                                    if empty { p.text_muted } else { p.text_primary },
                                                );
                                                if !empty
                                                    && (slot
                                                        .resp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                        || (enter_trigger && is_sel))
                                                {
                                                    actions.push(TaskAction::QuickAddDailyTask(
                                                        text.trim().to_string(),
                                                    ).into());
                                                    *open = false;
                                                    outcome = PaletteOutcome::Executed;
                                                }
                                            }
                                        }
                                    }
                                });
                        });
                        });

                        if two_col {
                            let sep_h = 356.0;
                            let (sep_r, _) = ui.allocate_exact_size(vec2(1.0, sep_h), Sense::hover());
                            ui.painter().line_segment(
                                [sep_r.center_top(), sep_r.center_bottom()],
                                Stroke::new(1.0_f32, p.border_hairline),
                            );
                            ui.vertical(|ui| {
                                let right_w = (modal_w - left_w - 1.0).max(200.0);
                                ui.set_width(right_w);
                                render_palette_preview_pane(
                                    ui,
                                    p,
                                    lang,
                                    entries.get(*selected_idx),
                                    &parsed_query.terms,
                                    data,
                                    embedded_notes_cache,
                                    &worker,
                                );
                            });
                        }
                    });

                    // Dedicated rounded footer bar BELOW ScrollArea so selected rows never bleed past 12px corners
                    hairline_h(ui, p);
                    let footer_alpha = if crate::ui::empty_state::get_frame_bg_art(ctx).glass_ui {
                        0.35 * anim_t
                    } else {
                        anim_t
                    };
                    egui::Frame::NONE
                        .fill(with_alpha(p.bg_sidebar, footer_alpha))
                        .corner_radius(CornerRadius {
                            nw: 0,
                            ne: 0,
                            sw: 12,
                            se: 12,
                        })
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                keycap_badge(ui, p, "↑↓");
                                ui.label(
                                    egui::RichText::new(s.palette_hint_nav)
                                        .font(font_body(11.5))
                                        .color(p.text_muted),
                                );
                                ui.add_space(8.0);
                                keycap_badge(ui, p, "↵");
                                ui.label(
                                    egui::RichText::new(s.palette_hint_open)
                                        .font(font_body(11.5))
                                        .color(p.text_muted),
                                );
                                ui.add_space(8.0);
                                keycap_badge(ui, p, "Ctrl+↵");
                                ui.label(
                                    egui::RichText::new("Split")
                                        .font(font_body(11.5))
                                        .color(p.text_muted),
                                );
                                ui.add_space(8.0);
                                keycap_badge(ui, p, "Shift+↵");
                                ui.label(
                                    egui::RichText::new(match lang {
                                        Lang::Ru => "Создать",
                                        Lang::En => "New",
                                    })
                                    .font(font_body(11.5))
                                    .color(p.text_muted),
                                );
                                ui.add_space(8.0);
                                keycap_badge(ui, p, "Esc");
                                ui.label(
                                    egui::RichText::new(s.palette_hint_close)
                                        .font(font_body(11.5))
                                        .color(p.text_muted),
                                );
                            });
                        });
                });
        });

    if *open {
        outcome = PaletteOutcome::StillOpen;
    } else if was_open && outcome == PaletteOutcome::StillOpen {
        outcome = if actions.is_empty() {
            PaletteOutcome::Cancelled
        } else {
            PaletteOutcome::Executed
        };
    }
    PaletteRenderResult {
        query_changed,
        actions,
        outcome,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_palette_preview_pane(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: Option<&PaletteEntry>,
    terms: &[String],
    data: &PaletteData<'_>,
    embedded_notes_cache: &mut HashMap<String, (i64, EmbeddedNoteData)>,
    worker: &Arc<Mutex<PalettePreviewWorker>>,
) {
    egui::ScrollArea::vertical()
        .id_salt("palette_preview_scroll")
        .max_height(356.0)
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let Some(entry) = entry else {
                        ui.label(
                            egui::RichText::new(match lang {
                                Lang::Ru => "Выберите элемент слева",
                                Lang::En => "Select an item on the left",
                            })
                            .font(font_body(12.5))
                            .color(p.text_muted),
                        );
                        return;
                    };

                    match entry {
                        PaletteEntry::Note(hit) => {
                            let title = if hit.title.trim().is_empty() {
                                vault_file_stem(&hit.path)
                            } else {
                                hit.title.trim()
                            };
                            ui.label(
                                egui::RichText::new(title)
                                    .font(font_semibold(14.0))
                                    .color(p.text_primary),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(&hit.path)
                                    .font(font_mono(11.0))
                                    .color(p.text_muted),
                            );
                            ui.add_space(8.0);
                            hairline_h(ui, p);
                            ui.add_space(8.0);

                            if is_encrypted_note(&hit.path) {
                                ui.label(
                                    egui::RichText::new(match lang {
                                        Lang::Ru => "Зашифрованная заметка — содержимое скрыто",
                                        Lang::En => "Encrypted note — content hidden",
                                    })
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                                );
                                return;
                            }

                            if hit.kind != VaultFileKind::Markdown {
                                if !hit.snippet.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&hit.snippet)
                                                .font(font_body(12.0))
                                                .color(p.text_secondary),
                                        )
                                        .wrap(),
                                    );
                                }
                                return;
                            }

                            let key = hit.path.to_lowercase();
                            let meta_mod = resolve_peek_note_meta(&hit.path, data.notes)
                                .map(|m| m.modified)
                                .unwrap_or(0);
                            let cached_body = embedded_notes_cache
                                .get(&key)
                                .filter(|(m, _)| meta_mod == 0 || *m == meta_mod)
                                .map(|(_, d)| d.body.clone());
                            let body = if let Some(b) = cached_body {
                                b
                            } else {
                                let request_key =
                                    (data.vault_dir.to_path_buf(), hit.path.clone(), meta_mod);
                                if let Ok(mut state) = worker.lock() {
                                    let vault_key = data.vault_dir.to_string_lossy().into_owned();
                                    let failed =
                                        state.failed.contains(&(vault_key, key.clone(), meta_mod));
                                    if !failed && state.in_flight.as_ref() != Some(&request_key) {
                                        state.next_gen = state.next_gen.wrapping_add(1);
                                        state.latest_gen = state.next_gen;
                                        state.in_flight = Some(request_key.clone());
                                        let _ = state.tx.send(PreviewRequest {
                                            gen: state.next_gen,
                                            vault_dir: request_key.0,
                                            path: request_key.1,
                                            meta_mod,
                                        });
                                    }
                                }
                                hit.snippet.clone()
                            };

                            let (lines, truncated) = extract_peek_preview_lines(&body, 12);
                            if lines.is_empty() {
                                ui.label(
                                    egui::RichText::new(match lang {
                                        Lang::Ru => "Пустая заметка",
                                        Lang::En => "Empty note",
                                    })
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                                );
                            } else {
                                for line in lines {
                                    let low = line.text.to_lowercase();
                                    let has_term = !terms.is_empty()
                                        && terms.iter().any(|t| low.contains(&t.to_lowercase()));
                                    let col = if has_term {
                                        p.accent_text
                                    } else if matches!(line.kind, PeekLineKind::Heading) {
                                        p.text_primary
                                    } else {
                                        p.text_secondary
                                    };
                                    let font = if matches!(line.kind, PeekLineKind::Heading) {
                                        font_semibold(12.5)
                                    } else {
                                        font_body(12.0)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&line.text).font(font).color(col),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(3.0);
                                }
                                if truncated {
                                    ui.label(
                                        egui::RichText::new("…")
                                            .font(font_body(11.5))
                                            .color(p.text_muted),
                                    );
                                }
                            }
                        }
                        PaletteEntry::Heading(h) => {
                            ui.label(
                                egui::RichText::new(format!("H{} · {}", h.level, h.text))
                                    .font(font_semibold(13.5))
                                    .color(p.text_primary),
                            );
                            if !data.current_note_title.trim().is_empty() {
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new(data.current_note_title.trim())
                                        .font(font_mono(11.0))
                                        .color(p.text_muted),
                                );
                            }
                            ui.add_space(8.0);
                            hairline_h(ui, p);
                            ui.add_space(8.0);
                            for line in data
                                .current_note_body
                                .lines()
                                .skip(h.line.saturating_add(1))
                                .filter(|l| !l.trim().is_empty())
                                .take(6)
                            {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(line.trim())
                                            .font(font_body(12.0))
                                            .color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(3.0);
                            }
                        }
                        PaletteEntry::Command(cmd) => {
                            ui.label(
                                egui::RichText::new(cmd.label)
                                    .font(font_semibold(13.5))
                                    .color(p.text_primary),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(match lang {
                                    Lang::Ru => "Нажмите ↵ чтобы выполнить команду",
                                    Lang::En => "Press ↵ to run command",
                                })
                                .font(font_body(12.0))
                                .color(p.text_muted),
                            );
                        }
                        PaletteEntry::QuickTask(text) => {
                            ui.label(
                                egui::RichText::new(match lang {
                                    Lang::Ru => "Быстрая задача в ежедневник",
                                    Lang::En => "Quick task to Today's daily note",
                                })
                                .font(font_semibold(13.5))
                                .color(p.text_primary),
                            );
                            ui.add_space(8.0);
                            let preview = if text.trim().is_empty() {
                                "☐ …".to_string()
                            } else {
                                format!("☐ {}", text.trim())
                            };
                            ui.label(
                                egui::RichText::new(preview)
                                    .font(font_body(12.5))
                                    .color(p.accent_text),
                            );
                        }
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette_frame(
        ctx: &egui::Context,
        mut open: bool,
        key: Option<egui::Key>,
    ) -> PaletteRenderResult {
        let mut raw = egui::RawInput::default();
        if let Some(key) = key {
            let modifiers = egui::Modifiers {
                shift: key == egui::Key::Enter,
                ..Default::default()
            };
            raw.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
        }
        ctx.begin_pass(raw);
        ctx.input_mut(|i| i.modifiers.shift = key == Some(egui::Key::Enter));
        let cfg = crate::config::AppConfig::default();
        let data = PaletteData {
            hits: &[],
            all_tags: &[],
            notes: &[],
            current_note_title: "",
            current_note_body: "",
            current_headings: &[],
            vault_dir: Path::new("."),
        };
        let result = render_command_palette(
            ctx,
            &ThemePalette::for_preset(cfg.theme, cfg.accent),
            Lang::En,
            &mut open,
            &mut "Fresh".to_owned(),
            &mut 0,
            &data,
            &mut HashMap::new(),
        );
        ctx.end_pass().textures_delta.clear();
        assert_eq!(open, result.outcome == PaletteOutcome::StillOpen);
        result
    }

    #[test]
    fn palette_outcome_closed_when_not_open() {
        let ctx = egui::Context::default();
        assert_eq!(
            palette_frame(&ctx, false, None).outcome,
            PaletteOutcome::Closed
        );
    }

    #[test]
    fn palette_outcome_cancelled_on_escape() {
        let ctx = egui::Context::default();
        let result = palette_frame(&ctx, true, Some(egui::Key::Escape));
        assert_eq!(result.outcome, PaletteOutcome::Cancelled);
        assert!(result.actions.is_empty());
        assert!(ctx
            .data(|d| d.get_temp::<bool>(egui::Id::unique("krono_palette_cancelled")))
            .is_none());
        assert_eq!(
            palette_frame(&ctx, false, None).outcome,
            PaletteOutcome::Closed
        );
    }

    #[test]
    fn palette_outcome_executed_on_shift_enter_create() {
        let result = palette_frame(&egui::Context::default(), true, Some(egui::Key::Enter));
        assert_eq!(result.outcome, PaletteOutcome::Executed);
        assert!(
            matches!(result.actions.as_slice(), [UiAction::Note(NoteAction::OpenOrCreateWikilink(title))] if title == "Fresh")
        );
    }

    #[test]
    fn parse_palette_mode_recognizes_commands_headings_quick_task_and_default() {
        assert_eq!(
            parse_palette_mode("> split"),
            PaletteMode::Commands("split")
        );
        assert_eq!(
            parse_palette_mode(" :theme"),
            PaletteMode::Commands("theme")
        );
        assert_eq!(parse_palette_mode("@Итоги"), PaletteMode::Headings("Итоги"));
        assert_eq!(
            parse_palette_mode("+ Купить молоко"),
            PaletteMode::QuickTask("Купить молоко")
        );
        assert_eq!(parse_palette_mode("+"), PaletteMode::QuickTask(""));
        assert_eq!(parse_palette_mode("#rust tag:work"), PaletteMode::All);
    }

    #[test]
    fn filter_headings_matches_cyrillic_and_ascii_case_insensitively() {
        let headings = vec![
            Heading {
                level: 1,
                text: "Архитектура Krono".into(),
                line: 0,
            },
            Heading {
                level: 2,
                text: "План релиза".into(),
                line: 5,
            },
        ];
        assert_eq!(filter_headings(&headings, "").len(), 2);
        let ru = filter_headings(&headings, "релиз");
        assert_eq!(ru.len(), 1);
        assert_eq!(ru[0].line, 5);
        let en = filter_headings(&headings, "krono");
        assert_eq!(en.len(), 1);
        assert_eq!(en[0].line, 0);
    }

    #[test]
    fn char_offset_of_line_handles_utf8_and_bounds_safely() {
        let body = "Привет\nМир\nТретья";
        assert_eq!(char_offset_of_line(body, 0), 0);
        assert_eq!(char_offset_of_line(body, 1), 7);
        assert_eq!(char_offset_of_line(body, 2), 11);
        assert_eq!(char_offset_of_line(body, 99), body.chars().count());
    }
}
