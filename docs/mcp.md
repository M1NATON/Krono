# Krono Local MCP Server (`krono-mcp` v0.5.1)

Локальный `stdio` MCP-сервер (JSON-RPC 2.0, protocol `2024-11-05`) поверх `krono-core` без сетевых портов и без доступа к зашифрованным заметкам.

Local `stdio` MCP server (JSON-RPC 2.0, protocol `2024-11-05`) built on `krono-core` with no open network ports and no access to encrypted notes.

## Сборка / Build

```bash
cargo build --release --locked -p krono-mcp
```

Бинарник / Binary:
- Windows: `target/release/krono-mcp.exe`
- macOS / Linux: `target/release/krono-mcp`

## Запуск / CLI

```text
krono-mcp [mcp] --vault <path> [--allow-dir <rel_dir>]... [--allow-all] [--allow-write] [-h|--help]
```

- Позиционный аргумент `mcp` опционален (режим запуска по умолчанию — MCP поверх `stdio`).
- `--vault <path>` — обязательный корень хранилища.
- `--allow-dir <rel_dir>` — разрешает одну подпапку хранилища, флаг можно повторять.
- `--allow-all` распространяет доступ на все допустимые `.md` в хранилище.
- `--allow-write` включает `append` в разрешённых папках.
- `-h` / `--help` выводит справку.

- The optional positional `mcp` selects the run mode (default: MCP over `stdio`).
- `--vault <path>` is the required vault root.
- `--allow-dir <rel_dir>` grants one sub-folder of the vault and is repeatable.
- `--allow-all` grants access to all eligible `.md` files in the vault.
- `--allow-write` enables `append` within the permitted folders.
- `-h` / `--help` shows usage.

## Протокол / Protocol

- `stdio` JSON-RPC 2.0, `protocolVersion: "2024-11-05"`.
- Методы / Methods: `initialize`, `ping`, `tools/list`, `tools/call`.
- Уведомления (сообщения без `id`) не получают ответа.
- Входящая строка ограничена `4 MiB` (`MAX_STDIN_LINE_BYTES`); при превышении сервер возвращает ошибку протокола.
- `stdout` используется строго для JSON-RPC 2.0 сообщений, вся диагностика пишется в `stderr`.

- Notifications (messages without `id`) receive no reply.
- Inbound lines are capped at `4 MiB` (`MAX_STDIN_LINE_BYTES`).
- `stdout` carries JSON-RPC 2.0 only; all diagnostics go to `stderr`.

## Безопасность / Security Model

- **Fail-closed по умолчанию:** без `--allow-dir <rel_dir>` (или явного `--allow-all`) доступ к файлам закрыт.
- **Read-Only по умолчанию:** инструмент `append` отключён и скрыт из `tools/list`, пока не передан `--allow-write`. В MCP-схеме `append` помечен `readOnlyHint: false`.
- **Только обычные `.md`:** проверка `is_mcp_accessible` скрывает `.md.enc`, `.krono/`, `.git/`, `.trash/`, скрытые сегменты пути, любые не-Markdown файлы (`.board.json`, `.table.json`, `.canvas`, `.storyboard.json`, `.english.json`, вложения) и симлинки за пределы разрешённых директорий.
- **Изоляция областей:** `DirScope` учитывает границы сегментов пути, поэтому разрешение `notes` никогда не открывает `notes-secret`.
- **Read-only индекс:** SQLite открывается с `SQLITE_OPEN_READ_ONLY` и таймаутом занятости `5s`, условие `encrypted = 0` ограничивает поиск незашифрованными записями.
- **Ограниченный I/O:** строка `stdin` ≤ `4 MiB`, читаемый `.md` ≤ `2 MiB` (`MAX_READ_FILE_BYTES`), `read` — 400 строк по умолчанию / 2000 строк максимум / `64 KiB` вывода (`MAX_READ_RETURN_BYTES`).

- **Access is denied by default.** Specify `--allow-dir` or `--allow-all` to grant file access.
- **Read-only by default.** Without `--allow-write`, the server omits `append` from `tools/list` and rejects calls to it. Its schema declares `readOnlyHint: false`.
- **Plain `.md` notes only:** `is_mcp_accessible` hides `.md.enc`, `.krono/`, `.git/`, `.trash/`, hidden path segments, every non-Markdown file (`.board.json`, `.table.json`, `.canvas`, `.storyboard.json`, `.english.json`, assets) and symlink escapes.
- **Scope isolation:** `DirScope` respects path segment boundaries, so allowing `notes` never leaks `notes-secret`.
- **Read-only SQLite:** the index is opened with `SQLITE_OPEN_READ_ONLY`, a `5s` busy timeout, and an `encrypted = 0` boundary.
- **Bounded I/O:** `4 MiB` stdin line cap, `2 MiB` max readable `.md` file (`MAX_READ_FILE_BYTES`), `read` capped at `400`/`2000` lines and `64 KiB` of output (`MAX_READ_RETURN_BYTES`).

## Инструменты / Tools

| Tool | Args | Mode | Description |
| :--- | :--- | :--- | :--- |
| `list_files` | `folder?` | Read-Only | Компактный список `.md`-файлов внутри разрешённых папок. |
| `search` | `query`, `limit?` (15 / max 50), `folder?` | Read-Only | Поиск (`tag:`, `status:`, `path:`, текст) через read-only `.krono/index.db` (FTS5) с учётом `DirScope` и fallback-обходом диска (`5s` TTL), чтобы находить только что изменённые заметки. |
| `read` | `path`, `max_lines?` (400 / max 2000) | Read-Only | Ограниченное чтение `.md`-файла: лимит файла `2 MiB`, лимит ответа `64 KiB`. |
| `append` | `path`, `content`, `heading?` | `--allow-write` | Атомарная дозапись в конец файла или под заголовок `## ...` (на Windows — 12 повторов `MoveFileExW`). |

- `list_files` lists eligible Markdown files within the permitted folders.
- `search` supports `tag:`, `status:`, `path:` and full text. It supplements the read-only FTS5 index with a disk scan (5-second cache TTL) to include recent changes.
- `read` accepts files up to `2 MiB` and returns up to `64 KiB` (400 lines by default, 2000 maximum).
- `append` atomically adds text at the end of a file or under a `##` heading. On Windows, it retries `MoveFileExW` up to 12 times.

## Конфигурация клиентов / Client Configs

Все примеры ограничивают доступ папкой `notes`. Claude Desktop и Antigravity получают доступ только для чтения. В примере Cursor включён `append`. Удалите `"--allow-write"` из `"args"`, чтобы оставить только чтение.

All examples restrict access to `notes`. Claude Desktop and Antigravity have read-only access. The Cursor example enables `append`. Remove `"--allow-write"` from `"args"` for read-only access.

### Claude Desktop (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "krono": {
      "command": "C:/path/to/krono-mcp.exe",
      "args": [
        "--vault",
        "C:/path/to/krono_vault",
        "--allow-dir",
        "notes"
      ]
    }
  }
}
```

### Cursor (`.cursor/mcp.json`)

```json
{
  "mcpServers": {
    "krono": {
      "command": "C:/path/to/krono-mcp.exe",
      "args": [
        "--vault",
        "C:/path/to/krono_vault",
        "--allow-dir",
        "notes",
        "--allow-write"
      ]
    }
  }
}
```

### Antigravity (`mcp_config.json`)

```json
{
  "mcpServers": {
    "krono": {
      "command": "C:/path/to/krono-mcp.exe",
      "args": [
        "--vault",
        "C:/path/to/krono_vault",
        "--allow-dir",
        "notes"
      ]
    }
  }
}
```
