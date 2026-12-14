# Krono — карта архитектуры

Rust workspace `v0.5.1` · **188 `.rs`-файлов (~111.2k строк)** (`187` в `src/` + `krono-desktop/build.rs`).
**400 активных тестов** (`140` в `krono-core`, `244` в `krono-desktop`, `16` в `krono-mcp`) + `2` перф-пробы `#[ignore]` в desktop. `clippy` — `0` предупреждений.

```text
krono-core      доменная логика без UI, диска и сети
krono-desktop   eframe / egui 0.37 (OpenGL/glow), хранилище, GitHub Sync → krono-core
krono-mcp       локальный сервер stdio JSON-RPC 2.0 → krono-core
```

## `krono-core` (`krono-core/src/`, 23 файла, ~13.2k строк)

`lib.rs` — модули и `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.

| Файл | Что внутри |
|---|---|
| `note.rs` | `NoteDocument`, `Frontmatter`, `NoteMeta`, `NoteStatus`, чтение и запись YAML без потерь |
| `markdown.rs` | Заголовки, подсчёт слов, извлечение и обновление вики-ссылок с пропуском блоков кода |
| `path.rs` | 8 вариантов `VaultFileKind` — `.md`, `.md.enc`, `.board.json`, `.table.json`, `.canvas`, `.storyboard.json`, `.english.json`, `Asset` |
| `path.rs` | `SYSTEM_DIR_NAMES`, `validate_vault_path`, `is_indexable`, `is_syncable`, `is_mcp_accessible`, `detect_case_collisions` |
| `index_schema.rs` | Общая схема SQLite (`SCHEMA_REV = "3"`), `NOTES_FTS_SELECT` с `encrypted = 0`, границы папок `DirScope` |
| `mcp_policy.rs` | `McpPolicy` закрывает доступ по умолчанию, ограничивает папки и отдельно проверяет право записи |
| `hash.rs`, `sync_plan.rs` | `git_blob_sha1`, `plan_sync(base, local, remote)`, `optimize_plan_transfers` для переименований и дедупликации |
| `daily.rs` | `SimpleDate`, сетка месяца, `daily_note_rel_path`, серии записей |
| `collection.rs` | `CollectionDoc`, `ColumnDef`, `ColumnType`, `FieldValue`, `SavedCollectionView`, умные фильтры |
| `canvas.rs` | JSON Canvas, `CanvasDoc`, узлы `CanvasNodeKind`, рёбра и точки привязки |
| `storyboard.rs` | Сценарии, сцены, кадры и расчёт длительности по темпу речи |
| `english.rs` | Словарные колоды, интервальные повторения SM-2, цели и серии занятий |
| `crypto.rs` | `.md.enc` (Argon2id + ChaCha20-Poly1305), `Zeroizing`, сессионный `DerivedNoteKey`, ротация `nonce` |
| `search.rs`, `tasks.rs` | Фильтры путей, тегов и статусов, `build_fts5_match_expr`, чек-листы и сроки задач |
| `smart_text.rs`, `bulk_edit.rs` | Типографика, HTML → Markdown, массовая замена и переименование тегов |
| `capture.rs`, `templates.rs`, `weekly_review.rs` | Быстрый захват, подстановки в шаблонах, еженедельный обзор |
| `diff.rs`, `export.rs` | Построчные различия и экспорт |

## `krono-mcp` (`krono-mcp/src/`, 3 файла, ~2.1k строк)

- `main.rs` — `deny` для `clippy::unwrap_used` и `clippy::expect_used`, CLI `krono-mcp [mcp] --vault <path> [--allow-dir <dir>]... [--allow-all] [--allow-write] [-h|--help]`. Лимит `stdin` — `4 MiB` на строку.
- `protocol.rs` — `initialize` (`protocolVersion: "2024-11-05"`), `ping`, `tools/list`, `tools/call`. Ответы идут в `stdout`, диагностика в `stderr`.
- `tools.rs` — `VaultSandbox` допускает только обычные `.md` в разрешённых папках. Четыре инструмента описаны в [руководстве MCP](docs/mcp.md).
  - `list_files` перечисляет файлы. `search` читает SQLite FTS5 в режиме read-only и дополняет результаты обходом диска (TTL `5s`).
  - `read` — файл до `2 MiB`, по умолчанию `400` строк, максимум `2000`, возврат до `64 KiB`.
  - `append` доступен только с `--allow-write`. Атомарная замена на Windows через `MoveFileExW` с 12 повторами.

## `krono-desktop` (`krono-desktop/src/`, 161 файл, ~95.8k строк)

### Верхний уровень (11 файлов)
- `main.rs` — окно, шрифты, VSync. `cli.rs` — CLI, `shot_runner.rs` — скриншоты, `perf_probe.rs` — перф-пробы (`#[cfg(test)]`).
- `config.rs` — `AppConfig` (12 тем, 8 акцентов, WebP-галерея `BgArtPreset`, `FrameRateMode`, язык, хранилище, GitHub, редактор). Атомарная запись JSON на Windows использует `MoveFileExW` с 12 повторами.
- `i18n.rs` — `Lang`, `Strings`, `RU`/`EN`. Рядом `keybindings.rs`, `spellcheck.rs`, `export_pdf.rs`, `notifications.rs`, `tray.rs`.

### Состояние и действия (`app/`, 24 файла)
- `app/mod.rs` — `KronoApp` (`eframe::App`), реактивная отрисовка, `DirtyCaches`. `app/state.rs` группирует состояние отдельных частей интерфейса.
- `app/frame/{mod,central,chrome,overlays,side_panels}.rs` — сборка кадра, центральная область по `ViewMode`, обрамление, оверлеи и боковые панели.
- `app/actions.rs` — `handle_actions`. `app/shortcuts.rs` — сочетания клавиш, `app/mru.rs` — переключение недавних вкладок, `app/history.rs` — история.
- `app/notes.rs`, `app/vault_ops.rs`, `app/vault_crypto.rs` — документы, операции с файлами и сессия шифрования.
- Автосохранение включено всегда (~1,4 с). При потере фокуса, закрытии и в `on_exit` приложение сбрасывает изменения на диск. `external_conflict` (C-07) защищает внешние правки от перезаписи.
- `app/collections.rs`, `app/canvas.rs`, `app/storyboard.rs`, `app/english.rs`, `app/tasks.rs` — обработчики по областям.
- `app/split.rs`, `app/bulk.rs`, `app/capture.rs`, `app/export.rs` — панели и операции. `app/sync.rs` — события файловой системы, синхронизации и обновлений.

### Интерфейс (`ui/`, 114 файлов)
`ui/mod.rs` — общие типы, 11 режимов `ViewMode`, включая `Storyboard` и `English`, и реэкспорты представлений.
`ui/actions.rs` — `UiAction` объединяет 10 доменных enum — `NoteAction`, `TaskAction`, `CollectionAction`, `CanvasAction`, `StoryboardAction`, `EnglishAction`, `VaultAction`, `SyncAction`, `CryptoAction`, `ShellAction`.

| Область | Файлы относительно `ui/` |
|---|---|
| Навигация | `sidebar/{tree,folder}.rs` — с `v0.5.1` перетаскивание меняет порядок только среди соседей, перенос в другую папку идёт через «Move to…», иерархия `daily/*` защищена |
| Каркас | `titlebar.rs`, `topbar.rs`, `mobile_nav.rs`, `inspector.rs`, `command_palette.rs`, `floating_note.rs`, `scratchpad.rs`, `dialogs.rs` |
| Редактор | `editor_view.rs`, `markdown_editor/` (кэш `Arc<Galley>`), `live_table.rs`, `markdown_assist.rs`, `markdown_preview/` (кэш на поток до 16 AST и 32 результатов подсветки), `code_highlight.rs` |
| Обзоры | `calendar_widget.rs`, `table_view.rs`, `board_view.rs`, `board_dnd.rs`, `tasks_view.rs` |
| Коллекции | `collection/{mod,header,table,widgets,record_modal,schema_modals}.rs`, `collection_board.rs`, `collection_gallery/`, `embedded_board.rs` |
| Сценарии и обучение | `storyboard/` — сцены, лента, суфлёр. `english/` — колоды и тренировки |
| Холст и граф | `canvas/{mod,state,geometry,panels,overlays}.rs`, `viewport_2d.rs`, `graph_view.rs`, `vault_map_view.rs`, `image_cache.rs` |
| Настройки и оформление | `settings/`, `theme.rs`, `bg_art.rs`, `empty_state.rs` (Liquid Glass), `components.rs`, `icons.rs`, `motion.rs` |

### Хранилище (`storage/`, 5 файлов) и синхронизация (`sync/`, 7 файлов)
- `storage/vault.rs` — атомарные операции с файлами, обновление ссылок, дневник и аудит вложений. `storage/cover_cache.rs` — ограниченный кэш обложек.
- `storage/index.rs` — `VaultIndex` (SQLite FTS5, `sync_state`, `meta`), `sync_from_disk` по `(modified, size, blob_sha)`.
- `storage/watcher.rs` — `notify`, объединение частых событий, резервное сканирование и RAII-объект `scoped_write()`.
- `sync/github.rs` — потоковый GitHub Sync через Git Data API, обход усечённых деревьев в ширину, повторное использование SHA, дедупликация блобов и `sync_checkpoint.json`.
- `sync/worker.rs` — `SyncRequest`, `sync/history.rs` — история, `sync/secrets.rs` — `KeyringSlot`, `sync/tmdb.rs` — медиатека.
- `sync/updater.rs` — проверка размера, SHA-256 и подписи Ed25519 (`SHA256SUMS.sig`) перед установкой.

## Поток данных
```text
Ввод → ui::render_* → Vec<UiAction> → KronoApp::handle_actions → состояние документа
Сохранение → проверка external_conflict → storage::vault (scoped_write) → VaultIndex → DirtyCaches → кадр
Внешняя правка → storage::watcher → app/sync.rs → перезагрузка или external_conflict
SyncRequest → SyncWorker → github::sync_with_github → SyncEvent → poll_background_events
MCP → McpPolicy → VaultSandbox → SQLite / файлы разрешённых папок
```

## Как добавить…
- **Действие UI** — вариант доменного enum в `ui/actions.rs` → виджет → `handle_actions` в `app/actions.rs`.
- **Режим** — `ViewMode` → модуль в `ui/` → `app/frame/central.rs` → обработчики в `app/`.
- **Тип файла** — `VaultFileKind` и `from_path` в `krono-core/src/path.rs` → правила индексации, синхронизации и MCP → `storage/{vault,index}.rs`.
- **Тип столбца** — `ColumnType` и `FieldValue` в `krono-core/src/collection.rs` → `ui/collection/{table,widgets,record_modal}.rs` → `i18n::column_type_label`.
- **Настройку** — `AppConfig` (`#[serde(default)]`) → при необходимости `EditorPrefs` → `ui/settings/` → обе локали в `i18n.rs`.

## Инварианты
- `desktop / mcp → core`. Файлы хранилища — источник данных, SQLite — восстанавливаемый индекс. SQL параметризован.
- Пути нормализованы через `/`, хэшируемый текст — через LF. Записи атомарны. Содержимое `.md.enc` исключено из FTS и MCP.

## Известные слабые места
- Крупные файлы (тыс. строк) — `i18n.rs` ~2.9, `ui/editor_view.rs` ~2.8, `krono-core/src/collection.rs` ~2.75, `storage/index.rs` ~2.7, `storage/vault.rs` ~2.25, `app/vault_ops.rs` ~2.1, `ui/canvas/mod.rs` ~2.05, `ui/markdown_editor/render_chunk.rs` ~1.83.
- У `KronoApp` около 90 полей. При изменении документа приходится вручную инвалидировать кэши через `DirtyCaches` и следить за сбросом `external_conflict`.
