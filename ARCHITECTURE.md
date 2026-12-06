# Krono — Architecture (карта для быстрой навигации)

Rust workspace (`v0.4.1`), **120 `.rs`-файлов (~92.0k строк)**, **254 теста** (`0` предупреждений `clippy`). Нативный клиент на `eframe / egui 0.37` (OpenGL/glow, `144/240Hz+` реактивный фрейм-пейсер, Unified Liquid Glass), хранилище — папка Markdown/JSON-файлов + SQLite FTS5-кэш, синхронизация — GitHub Git Data API (без локального `git`), локальный MCP-сервер для ИИ-агентов (`krono-mcp`).

```text
krono-core      чистая доменная логика (serde, pulldown-cmark, sha1, argon2, chacha20poly1305) — НЕ зависит от UI/диска/сети
krono-desktop   UI + storage + sync + config  → зависит от krono-core
krono-mcp       локальный MCP-сервер (stdio JSON-RPC 2.0, McpPolicy) → зависит от krono-core
```
Правило зависимостей: `desktop / mcp → core`, обратно нельзя.

## `krono-core` (`krono-core/src/`, 20 файлов, ~10.5k строк)
| Файл | Что внутри |
|---|---|
| `note.rs` | `NoteDocument`, `Frontmatter` (title, status, tags, pinned), `NoteMeta`, `NoteStatus`; парсинг/сериализация YAML-frontmatter без потерь |
| `markdown.rs` | `extract_wikilinks`, `extract_headings`, `count_words`, `rewrite_wikilinks` (код-блоки пропускаются) |
| `path.rs` | `VaultFileKind` (md / encrypted `.md.enc` / board.json / table.json / canvas / images), `validate_vault_path`, `is_vault_file`, `is_indexable`, `is_syncable`, `is_mcp_accessible`, `vault_file_stem` |
| `index_schema.rs` | Единая схема SQLite (`notes`, `notes_fts`, `sync_state`, `meta`) и helper'ы фильтрации для `desktop` и `mcp` |
| `hash.rs` | `git_blob_sha1` — идентичен `git hash-object` |
| `sync_plan.rs` | `plan_sync(base, local, remote) → SyncPlan{ops, unchanged}`; `optimize_plan_transfers` (детекция переименований и дедупликация блобов) |
| `daily.rs` | `SimpleDate`, сетка месяца, `daily_note_rel_path`, streak, подсчёт записей |
| `collection.rs` | Доски/таблицы (`*.board.json`, `*.table.json`): `CollectionDoc`, `ColumnDef`, `ColumnType`, `FieldValue`, `SavedCollectionView`, `record_matches_smart_filter` |
| `canvas.rs` | JSON Canvas (`*.canvas`): `CanvasDoc{nodes, edges}`, `CanvasNodeKind` (Text/File/Link/Group), `CanvasSide`, `CanvasEnd` |
| `crypto.rs` | Шифрование заметок `.md.enc` (`Argon2id` + `ChaCha20Poly1305`, `Zeroizing`, сессионный `DerivedNoteKey` с ротацией `nonce`) |
| `search.rs` | Парсер поисковых запросов, единые предикаты (`matches_path_filters`, `matches_tag_filters`, `matches_status_filters`) и сборка `build_fts5_match_expr` |
| `tasks.rs` | Парсинг чек-листов/дедлайнов по Vault, фильтрация и агрегация задач |
| `smart_text.rs` | Типографика и очистка HTML/буфера обмена в Markdown (`html_to_clean_markdown`, умные кавычки/списки) |
| `bulk_edit.rs` | Массовая замена по хранилищу и переименование тегов с сохранением frontmatter |
| `capture.rs`, `templates.rs`, `weekly_review.rs` | Быстрый захват, шаблоны заметок (подстановки), еженедельный обзор |
| `diff.rs`, `export.rs`, `mcp_policy.rs` | Построчный diff, экспорт, политика доступа `McpPolicy` (запрет `.md.enc`, фильтрация `allow_dir` и прав записи) |

## `krono-mcp` (`krono-mcp/src/`, 3 файла, ~1.4k строк)
- `main.rs` — CLI (`--vault`, `--allow-dir`, `--allow-write`), цикл чтения JSON-RPC 2.0 из `stdin`/`stdout`.
- `protocol.rs` — диспетчер MCP (`initialize`, `tools/list`, `tools/call`).
- `tools.rs` — `VaultSandbox` в рамках `McpPolicy` (полная изоляция от `.md.enc`): `search` с SQL-фильтрацией директорий/статуса и инкрементальной проверкой свежести файлов с диска поверх `index.db`, `read_note`, `list_notes`, `append`, `create_note`.

## `krono-desktop` (`krono-desktop/src/`, 94 файла, ~68.3k строк)
### Точка входа, конфиг и системные модули
- `main.rs` — окно, `glow_options.vsync` из `FrameRateMode`, шрифты; `cli.rs` — CLI-режим; `shot_runner.rs` — автоскриншоты.
- `config.rs` — `AppConfig` (тема, акцент, `FrameRateMode`, `show_fps_overlay`, язык, `vault_dir`, GitHub, `md_*`, сниппеты), атомарный JSON в `ProjectDirs("io","krono","Krono")`.
- `i18n.rs` — `Lang{Ru,En}`, `Strings`, статики `RU`/`EN`, `strings(lang)`.
- `keybindings.rs`, `spellcheck.rs` (словарь + `revision`), `export_pdf.rs`, `notifications.rs`, `tray.rs`.

### Состояние и бизнес-потоки (`app/`, 17 модулей)
- `app/mod.rs` — **`KronoApp`** (единственный владелец состояния, `eframe::App`), `DirtyCaches` (гранулярная инвалидация кэшей), групповые sub-state структуры (`CommandPaletteState`, `SyncRuntimeState`, `SettingsUiState`, `NavHistoryState`, `TableFilterUiState`, `BoardQuickAddState`, `SnippetDraftState`, `ResponsiveDrawerState`), реактивный фрейм-пейсер (`0% CPU` в покое) и FPS-оверлей.
- `app/frame.rs` — `render_workspace_frame` (панели, `CentralPanel` по `ViewMode`, drawers, модалки, toasts).
- `app/actions.rs` — `handle_actions` (единый диспетчер `Vec<UiAction>`).
- `app/notes.rs`, `app/vault_ops.rs`, `app/collections.rs`, `app/canvas.rs`, `app/tasks.rs`, `app/split.rs`, `app/bulk.rs`, `app/capture.rs`, `app/english.rs`, `app/export.rs`, `app/history.rs`, `app/vault_crypto.rs` (сессия сейфа и `.md.enc`), `app/sync.rs` (вотчер + sync/updater events + безопасный релоад `.md.enc`), `app/shortcuts.rs`.

### Слой UI (`ui/`)
`ui/mod.rs` и `ui/actions.rs` — общие типы (`UiAction` из 8 доменных enum: `NoteAction`, `TaskAction`, `CollectionAction`, `CanvasAction`, `VaultAction`, `SyncAction`, `CryptoAction`, `ShellAction`; `ViewMode`, `SettingsTab`, `EditorPrefs`, `LayoutClass`, контексты `CalendarUiState`, `SyncUiState`, `EditorDocState`, `TopbarDocContext`) и реэкспорты `canvas_view`, `collection_view`.

| Область | Файлы |
|---|---|
| Каркас и Liquid Glass | `empty_state.rs` (`paint_chrome_glass_overlay`, 4-слотный GPU кэш блюра), `titlebar.rs`, `sidebar/`, `topbar.rs`, `mobile_nav.rs`, `inspector.rs`, `command_palette.rs`, `floating_note.rs`, `dialogs.rs`, `scratchpad.rs`, `bulk_modals.rs`, `vault_modals.rs`, `history_view.rs` |
| Заметки и редактор | `editor_view.rs`, `markdown_editor/` (кэш `Arc<Galley>` + орфография), `live_table.rs` (визуальные таблицы в Edit), `markdown_assist.rs`, `markdown_preview/` (LRU AST/подсветки), `code_highlight.rs`, `calendar_widget.rs` |
| Обзоры и задачи | `table_view.rs` (`show_rows`), `board_view.rs`, `board_dnd.rs`, `tasks_view.rs` (`show_viewport`) |
| Коллекции (`ui/collection/`) | `mod.rs`, `header.rs`, `table.rs` (`show_rows`), `widgets.rs`, `record_modal.rs`, `schema_modals.rs`; а также `collection_board.rs`, `collection_gallery/`, `embedded_board.rs` |
| Холст (`ui/canvas/`) и графика | `mod.rs`, `state.rs`, `geometry.rs`, `panels.rs`, `overlays.rs`; а также `viewport_2d.rs` (`unstable_dt`), `graph_view.rs` (`dt`-независимая физика + LOD), `vault_map_view.rs`, `image_cache.rs` (2-поточный `DecodePool`, `Thumb`/`Full`, 192 МБ LRU VRAM) |
| Настройки (`ui/settings/`) | `mod.rs`, `general.rs`, `appearance.rs`, `editor.rs`, `storage.rs`, `github.rs`, `shortcuts.rs`, `help.rs`, `widgets.rs` |
| Тема и анимации | `theme.rs` (`ThemePalette`, включая `Chronos`), `components.rs`, `icons.rs`, `motion.rs` |

### Хранилище (`storage/`) и Синхронизация (`sync/`)
- `storage/vault.rs` — атомарные операции с Vault (`read/save/create/rename/duplicate/delete/purge_vault_file`), `rewrite_vault_*`, daily-заметки, ассеты, `audit_vault_assets`.
- `storage/index.rs` — `VaultIndex` (SQLite + FTS5 + `sync_state` + `meta`), `sync_from_disk` по `(mtime, size)`.
- `storage/watcher.rs` — событийный watcher (`notify`) с дебаунсом и редким fallback-сканом, RAII-гард `scoped_write()`.
- `storage/cover_cache.rs` — кэш обложек медиатеки.
- `sync/github.rs` — `sync_with_github` с `sync_checkpoint.json`, BFS-обходом `truncated` git tree, переиспользованием SHA при переименованиях и дедупликацией блобов.
- `sync/worker.rs` (`SyncRequest`), `sync/history.rs`, `sync/secrets.rs` (`KeyringSlot`), `sync/tmdb.rs` (`DiscoverGenresReq`), `sync/updater.rs` (fail-closed проверка `SHA-256`, размера и Ed25519-подписи `SHA256SUMS.sig`, приватный каталог `cache_dir()/updates`).

## Поток данных
```text
Input → ui::render_* → Vec<UiAction> → KronoApp::handle_actions
      → storage::vault (scoped_write, атомарно) → VaultIndex (SQLite) → DirtyCaches → следующий кадр
Sync:  SyncWorker(SyncRequest) → github::sync_with_github (sync_checkpoint.json) → SyncEvent → poll_background_events
```

## Как добавить…
- **Действие UI:** вариант в `UiAction` (`ui/mod.rs`) → отправка из виджета → ветка в `handle_actions` (`app/actions.rs`).
- **Вкладку настроек:** вариант `SettingsTab` → навигация в `ui/settings/mod.rs` → новый модуль вкладки в `ui/settings/` → строки в `i18n.rs`.
- **Тип файла Vault:** `VaultFileKind` + `from_path` (`krono-core/src/path.rs`) → `storage/vault.rs` → `storage/index.rs`.
- **Тип столбца коллекции:** `ColumnType` + `FieldValue` (`krono-core/src/collection.rs`) → `ui/collection/{table,widgets,record_modal}.rs` → `i18n::column_type_label`.
- **Настройку:** поле в `AppConfig` (`#[serde(default)]`) → `EditorPrefs` (если влияет на редактор) → виджет в `ui/settings/` → `i18n.rs`.

## Инварианты
`unwrap/panic` только в тестах · параметризованный SQL · атомарные записи · LF для хэшируемого контента · все пути `/`-нормализованы · `core` без UI/IO · тексты через `Lang` · `0% CPU` в покое · сохранение Unified Liquid Glass.

## Известные слабые места
Крупные UI-файлы (`markdown_editor/render_chunk.rs` ~1.7k, `markdown_preview/render_inner.rs` ~1k строк) · широкие сигнатуры рендера (`render_settings_view`, `render_canvas_view`).
