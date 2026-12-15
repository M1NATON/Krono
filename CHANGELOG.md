# Changelog

## 0.6.0 (2026-12-15)

### Highlights
- **A/V Production Studio & Lossless Storyboard ↔ Markdown Sync (Wave 4.2)**: added the Shot List workflow, two-way lossless Markdown synchronization with SHA-256 conflict guards and draft protection, index recovery on upsert failures, and the clean-Markdown projection core in `krono-core`.
- **UI Overhaul, Surface Styles & Visual Polish (Wave 4.1 + Phase 1A)**: introduced the geometric `K` logo, 4 surface presets (Liquid Glass, Chronos, Ink, Warm Paper), unified glass wallpaper & scrims, raised text contrast, disabled egui scroll-edge fade clipping, aligned sidebar rows, updated Appearance previews, and refined Settings & floating selection toolbar.
- **Audit Hardening, 144Hz Performance & Sync Resilience (Waves 0–3)**: hardened storage, encryption, and GitHub Sync edge cases, improved frame-pacing and UI responsiveness, and refreshed `README`, `ARCHITECTURE`, and MCP documentation.

## 0.5.1 (2026-12-07)

### Fixes
- **Safe folder hierarchy & Diary protection**: disabled drag-and-drop nesting of folders into other folders (drag-and-drop now only reorders sibling folders), protected the system `daily` folder and its children from being moved or targeted, and added a right-click **Move to…** submenu (including **Vault root** for nested folders).
- **Linux packaging**: updated `appimagetool` 1.9.1 SHA-256 checksum in the release workflow.

## 0.5.0 (2026-12-06)

### Highlights
- **Seamless Obsidian-style auto-save**: made local auto-save unconditional across Notes, Split, Collection, Canvas, Storyboard, and English vocab, added window focus-loss (`Alt+Tab`) and close flush while preserving `external_conflict` (`C-07`) protection, kept silent `Ctrl+S`, removed manual Save buttons, dirty dots, and the auto-save toggle, and indexed `EnglishVocab` `blob_sha` so the bottom-left GitHub Sync indicator turns green after sync.
- **New workspaces & appearance**: added the English Learning Hub (vocab packs, SRS practice modes, sidebar integration), Storyboard / A-V Script workspace, 12 themes + 8 accent presets + WebP background gallery, floating note window, canvas split view, MRU `Ctrl+Tab` switcher, and Canvas FigCraft HUD with two-level LOD and group edges.
- **Security & reliability**: guarded `external_conflict` autosave/flush, encrypted conflict copies, added Windows `MoveFileExW` retries on `AccessDenied`/`SharingViolation`, Ed25519 release signature verification, TMDB secret redaction, `krono-mcp` atomic/bounded hardening, `deny.toml`, and dependency updates.
- **Performance**: eliminated full-vault/blob RAM buffering during GitHub Sync (streaming + truncated tree traversal + blob deduplication), virtualized sidebar/gallery/vocab/history/board/table rendering, added O(1) Canvas node lookup, off-UI-thread PDF/HTML/MD export, lazy spellcheck dictionary loading, event-driven tray handling, and bounded caches.
- **Architecture & quality**: modularized `KronoApp` sub-states, `app/frame/*`, `ui/markdown_editor/*`, `ui/markdown_preview/*`, `ui/sidebar/*`, `ui/collection_gallery/*`, and per-domain `UiAction` enums; centralized vault visibility rules in `krono-core`; optimized CI workflows; **400** passing workspace tests (`140` `krono-core`, `244` `krono-desktop`, `16` `krono-mcp`) and **0** `clippy` warnings.

## 0.4.1 (2026-12-04)

### Highlights
- **Frame-time hot path**: the caret's byte offset is now resolved through the segment map instead of scanning the whole document every frame (`144 µs → 0.55 µs` on a 256 KB table-heavy note, `254` workspace tests). A test walks every caret position and matches the result against a full scan.
- **Smaller CI cache**: dropped the `cargo check` step that ran after `cargo test` (the test build already compiles the workspace) and disabled incremental compilation on CI, which only inflates the cached `target` directory there.
- 0.4.0's single-pass per-chunk char offsets (`2 757 µs → 19 µs` per frame) ship in this release's binaries as well.

## 0.4.0 (2026-12-04)

### Highlights
- **Whole-note selection, copy & cut**: `Ctrl+A` now selects the entire note without yanking the caret to the bottom, `Ctrl+C` copies its raw Markdown (tables as `| … |` and photos as `![]()` instead of being skipped as widgets), and `Ctrl+X` cuts the whole note into the clipboard with a `Ctrl+Z` restore point. A light tint marks the active document selection; deleting a block no longer moves the caret.
- **Export straight from the sidebar**: right-click a note → **Export to PDF…** / **Export to Markdown…**, using the live buffer for the open note or the file on disk otherwise, atomic writes and a path toast.
- **Block removal cleanup**: deleting the last table/image in a note takes its `\n\n` separator with it instead of leaving stray blank lines at the end.
- **Performance**: PDF export downscales embedded photos to ~150 dpi and decodes JPEGs straight into the reduced size (`251 ms / 2071 KB → ~141 ms / 514 KB` for one 12 Mpx photo; JPEG decode `93 ms → 38 ms`), `MarkDirty` skips the outline/board rescans when their markers are absent (`606 µs → ~0` per keystroke on a 256 KB note), and per-chunk char offsets are computed in a single pass instead of once per chunk (`2 757 µs → 19 µs` per frame on a 256 KB note). A test-only `perf_probe` harness keeps these numbers reproducible (`cargo test --release -p krono-desktop perf_probe -- --ignored --nocapture`).

## 0.3.6 (2026-12-03)

### Highlights
- **Editor & Preview Polish**: added `Ctrl+F` find-in-note with pane-scoped preview highlights, minimap overlap fixes, chunked `Ctrl+Z` undo, Escape priority order, lightbox loading state, spellcheck popup clamping, debounced live-table undo, and modal autofocus.
- **Storage, Sync & Data Integrity**: hardened `.trash` soft-delete and atomic writes (`fsync` / `MoveFileExW`), guarded GitHub Sync against local edit races and dirty docs, synced split panes, added folder delete confirmation, and upgraded YAML frontmatter to lossless preservation (comments & nested blocks).
- **Collections, Canvas, Graph & UI**: fixed decimal input, board filters, TMDB search race, Canvas single-select and `Ctrl+F`, graph dragging, clickable inspector outline, sidebar drawer pins, tab scrolling, RU storage plurals, and vault map layout.
- **Performance & Dependencies**: switched `VaultWatcher` to event-driven `notify` (180 ms debounce + 60 s fallback), added hybrid sleep+spin frame pacing, upgraded `rusqlite` to `0.43`, `url` to `2.5.9`, migrated `printpdf` `0.7 -> 0.13`, and added CI `fmt` / `clippy` / `cargo-audit` checks (`249` passing workspace tests).

## 0.3.5 (2026-12-02)

### Highlights
- **OS Clipboard & External Links Fix (`eframe 0.37`)**: enabled `eframe` `"clipboard"` and `"links"` features so system `Ctrl+C` / `Ctrl+X` / `Ctrl+V` copy/cut/paste and clicking external URLs work reliably across Windows, Linux, and macOS.
- **Inline Live Images in Edit Mode**: local Markdown images (`![alt](assets/...)`) and embeds (`![[assets/...]]`) now render inline directly inside Edit mode with async loading, editable text before/between/after images, click-to-lightbox, `</> MD` raw toggle, 1-click Delete, and immediate `egui::Event::PasteImage` (`Ctrl+V`) handling.

## 0.3.4 (2026-12-02)

### Highlights
- **Security & Reliability**: hardened `.md.enc` handling (direct purge without `.trash/` copy, auto-save before vault lock, safe background sync/reload, fail-closed SHA-256 updater), `Argon2id` session key caching, reliable `krono-mcp` search/append, GitHub Sync checkpoints, and `VaultWatcher` guards.
- **144 / 240+ FPS Performance Engine**: `FrameRateMode` (`AutoVsync` / `Hz144` / `Hz240` / `Uncapped`) with reactive `0% CPU` idle pacer, `dt`-independent Graph physics, `Arc<Galley>` & Markdown AST/highlight LRU caching, granular `DirtyCaches`, virtualized tables/tasks, and async image decoding with a `192 MB` VRAM LRU budget.
- **UX 2.0 & Live Tables**: `[[Wikilink]]` Hover Peek popover (`.md.enc`-safe), two-column Command Palette 2.0 (`@` headings, `>` commands, `+ ` quick task, `Ctrl+Enter` Split View, `Shift+Enter` create note), floating selection mini-toolbar, `Alt+↑/↓` line move, Read-mode heading folding (`H1–H3`), interactive folder breadcrumbs, Drag-and-Drop to Split View & Canvas, Canvas Distribute H/V, Graph View folder filter & smooth alpha-dimming, and Live Table improvements (editable text slots before/after tables, 1-click delete, instant rendering).
- **Code Health**: zero `cargo clippy --workspace --all-targets -- -D warnings` warnings, modular `ui/settings/`, `ui/canvas/`, and `ui/collection/` packages, and `231` passing workspace tests.

## 0.3.3 (2026-12-01)

### Highlights
- **egui / eframe 0.37 Migration**: upgraded the desktop UI engine from `0.29` to `0.37` with the new `skrifa` + `vello_cpu` text renderer, updated `Panel`/`Popup`/`CornerRadius`/`ScrollSource` APIs, and cleaner high-DPI rendering.
- **Unified Liquid Glass UI**: seamless screen-space frosted glass across the sidebar, custom titlebar, topbar, inspector, main workspace background, cards, and modals, with a single Liquid Glass toggle + real-time blur-radius slider and 4-slot GPU texture caching (zero frame lag).
- **Refreshed Sidebar & Navigation**: clean evenly-spaced primary icon dock (removed duplicate settings gear), full-width theme-adaptive `+ Create` (`Ctrl+N`) CTA button, dedicated `Spaces` section for Media Library and Language study, and clicking the Notes icon opens the clean Start / Empty page.
- **Visual README**: updated English `README.md` with fresh `egui 0.37` Chronos & Paper screenshots.

## 0.3.1 (2026-11-22)

### Highlights
- **Media Library 2.0**: компактная 2-строчная шапка, Spotlight-модалка добавления (TMDB для кино/сериалов + OpenLibrary для книг + ручной ввод), защита от дублей, 2-колоночный просмотр карточки с постером и адаптивными полями, случайный подбор «Подобрать».
- **Standalone Floating Scratchpad**: независимый always-on-top viewport поверх всех окон без разворачивания главного окна Krono, перетаскивание за шапку, глобальный хоткей (`Ctrl+Shift+Space` с fallback).
- **Settings 2.0 & Customizable Keybindings**: 3 логические группы настроек, живой поиск по настройкам (RU/EN), настраиваемые горячие клавиши с детектором и подсветкой конфликтов.
- **UX & Navigation**: сохранение фильтров в `.krono/ui_state.json`, архив выполненных задач с датой (`✅ YYYY-MM-DD`), кириллический поиск/автодополнение тегов, полная клавиатурная навигация (`Ctrl+Tab`, `Ctrl+1..9`, `Alt+1..3`, стрелки в сайдбаре/доске/галерее).
- **Editor, Performance & Release Automation**: фикс выделения больших участков текста и автоскролла в редакторе, оптимизация SQLite FTS5 и графа (spatial hash grid), автоматическое определение версии приложения из Git-тега (`KRONO_APP_VERSION`).

## 0.2.0-beta.1 (2026-11-20)

First public cross-platform beta of Krono (`Windows`, `Linux`, `macOS Apple Silicon`, `macOS Intel`).

### Highlights
- **Markdown Vault & Index**: Local-first `.md` storage with lossless YAML frontmatter (`order`, `pinned`, `status`, `tags`), automatic `[[wikilink]]` rewriting on rename, soft delete to `.trash/`, and self-healing SQLite FTS5 index.
- **Interactive Markdown Editor**: Edit / Split / Read modes, slash (`/`) block menu, custom snippets, `[[wikilink]]` autocomplete, selection wrapping, inline task due-date/priority badges (`@YYYY-MM-DD`, `@today`, `!high`/`!med`/`!low`), and one-click send/move tasks to Kanban boards.
- **Navigation History & Quick Tabs**: `Back` / `Forward` (`Alt+ArrowLeft` / `Alt+ArrowRight`) and closable recent tabs strip.
- **Built-in Kanban, Custom Boards & Tables**: Drag-and-drop reordering with smooth slot and settle animations, customizable fields, smart filters (overdue/today/week/tags/select), and saved collection views.
- **Knowledge Graph, Infinite Canvas & Vault Overview Map**: Force-directed local & global graph, infinite Canvas (cards, notes, images via picker/Ctrl+V, groups, styled arrows, Marquee multi-select, Smart Alignment Guides, mini-map, Markdown export), and folder-grouped Vault Overview map.
- **Diary Hierarchy & Asset Audit**: Year/month diary and diary-board organization (`daily/YYYY/MM`, `daily/boards/YYYY/MM`), monthly calendar widget, orphan attachment scanner & cleanup under **Settings -> Storage**, and optional 3-way private GitHub Sync.
