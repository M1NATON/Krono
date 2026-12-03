<div align="center">

<img src="packaging/icons/krono.png" alt="Krono Logo" width="104" height="104" />

# Krono

**Fast, local-first Markdown knowledge workspace written in Rust.**  
Notes, Kanban boards, custom databases, an infinite Canvas, a Knowledge Graph, a Vault Overview map, Diary Calendar, Encrypted Notes, Local AI MCP Server, and private GitHub Sync — all stored as plain files you own.

<p>
  <img src="https://img.shields.io/badge/status-early%20alpha-E06C75?style=flat-square" alt="Early Alpha" />
  <a href="../../actions/workflows/ci.yml"><img src="https://img.shields.io/badge/CI-Windows%20%7C%20Linux%20%7C%20macOS-5A8BE0?style=flat-square&logo=githubactions&logoColor=white" alt="CI" /></a>
  <a href="../../releases"><img src="https://img.shields.io/badge/release-v0.3.6-4FA876?style=flat-square" alt="Release v0.3.6" /></a>
  <img src="https://img.shields.io/badge/Rust-eframe%200.37%20%2B%20SQLite%20FTS5-D99B43?style=flat-square&logo=rust&logoColor=white" alt="Rust eframe + SQLite FTS5" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-8C8980?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <strong>English</strong> &nbsp;·&nbsp; <a href="README.ru.md">Русский</a> &nbsp;·&nbsp; <a href="docs/mcp.md">Local AI MCP Server</a> &nbsp;·&nbsp; <a href="../../releases">Downloads</a>
</p>

<br />

<img src="docs/screenshots/editor-chronos.png" alt="Krono Split Markdown Editor in Chronos theme with Liquid Glass" width="100%" />

<sub><em>Split Markdown Editor &amp; Live Inspector in the <strong>Chronos</strong> theme with <strong>Liquid Glass</strong> enabled.</em></sub>

</div>

> [!WARNING]
> **Early Alpha:** Krono is currently in an early alpha stage of active development. Features, UI layouts, and configuration formats are still evolving and may contain bugs or breaking changes. Back up your vault regularly or enable GitHub Sync.

---

## Why Krono?

Most knowledge tools force a choice between heavyweight Electron apps or proprietary cloud silos. **Krono** is a native OpenGL desktop app built in Rust (`eframe`/`egui 0.37` with `skrifa` text rendering + SQLite FTS5) that launches instantaneously, keeps every note, board, and canvas as plain readable files on disk, and syncs privately through your own GitHub repository.

- **Zero lock-in:** Plain `.md` files with YAML frontmatter, JSON `.board.json` / `.table.json` collections, and `.canvas` boards.
- **Native performance:** Crisp typography, smooth 60–144 Hz animations, gliding caret, and instant full-text search via SQLite FTS5.
- **Private by default:** Offline-first storage, optional AES-GCM encrypted notes (`.md.enc`), OS keychain credential storage, and direct GitHub Git Data API sync.

---

## Visual Tour

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/canvas.png" alt="Krono Infinite Canvas in Everforest theme" width="100%" />
      <p align="center"><strong>Infinite Spatial Canvas · <em>Everforest</em></strong><br /><sub>Text cards, linked notes, groups, pasted images, labeled arrows, marquee multi-select, smart alignment guides, and mini-map.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/kanban.png" alt="Krono Kanban Board in Warm Espresso theme" width="100%" />
      <p align="center"><strong>Kanban Boards &amp; Collections · <em>Warm Espresso</em></strong><br /><sub>Drag-and-drop columns with FLIP animations, custom fields (<code>Select</code>, <code>Date</code>, <code>Checkbox</code>, <code>Number</code>, <code>NoteLink</code>), filters, and Saved Views.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/graph.png" alt="Krono Knowledge Graph in Obsidian OLED theme" width="100%" />
      <p align="center"><strong>Knowledge Graph · <em>Obsidian OLED</em></strong><br /><sub>Interactive force-directed global &amp; local graph with live link filtering, neighborhood depth, and instant note preview.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/overview.png" alt="Krono Vault Overview Map in Editorial Sand theme" width="100%" />
      <p align="center"><strong>Vault Overview Map · <em>Editorial Sand</em></strong><br /><sub>Spatial bird's-eye view grouping folders, boards, tables, and cross-folder connections into draggable clusters.</sub></p>
    </td>
  </tr>
</table>

---

## Themes & Liquid Glass

Krono ships with **7 curated dark and light themes** — `Chronos`, `Graphite`, `Obsidian OLED`, `Everforest`, `Warm Espresso`, `Paper`, and `Editorial Sand` — plus an optional **Liquid Glass** mode with real-time adjustable frosted blur and ambient copperplate artwork.

<div align="center">
  <img src="docs/screenshots/editor-paper.png" alt="Krono Light Paper Theme" width="92%" />
  <br />
  <sub><em>Clean editorial light mode in the <strong>Paper</strong> theme — switch themes and accents smoothly in Settings.</em></sub>
</div>

---

## Highlights

| Module | What you get |
| --- | --- |
| **Markdown Vault & FTS5 Search** | Plain `.md` files with lossless YAML frontmatter (`title`, `status`, `tags`, `pinned`, `order`), instant SQLite FTS5 search (`Ctrl+K`), backlinks, automatic `[[wikilink]]` rewriting on rename, and soft-delete to `.trash/`. |
| **Interactive Editor** | **Edit / Split / Read** modes, side-by-side Split Panes, distraction-free **Zen Mode**, smooth gliding caret, cursor-anchored Slash (`/`) menu, custom snippets, `[[wikilink]]` autocomplete, interactive live tables, spellcheck, and inline task badges (`@YYYY-MM-DD`, `@today`, `!high`/`!med`/`!low`). |
| **Kanban, Tables & Media Gallery** | Built-in Task Board plus custom `.board.json` / `.table.json` collections with table, board, and visual gallery views (including poster cards & TMDB lookup for media libraries), smart filters, and persistent **Saved Views**. |
| **Infinite Canvas** | Spatial `.canvas` boards with text cards, linked files, groups, clipboard image paste (`Ctrl/Cmd+V`), styled labeled arrows, `Ctrl+F` search, Marquee select (`Shift+Drag` or `V`), Smart Alignment Guides, mini-map, undo/redo, and linear `.md` export. |
| **Graph & Vault Overview** | Force-directed global & local **Knowledge Graph**, plus a spatial **Vault Overview** grouping folders and cross-folder links into draggable clusters. |
| **Diary & Tasks** | Automatic `daily/YYYY/MM/` diary hierarchy, monthly calendar widget, writing streak counter, unified Tasks hub, and desktop reminders. |
| **Privacy, Sync & Export** | Optional per-note encryption (`.md.enc`), OS keychain token storage, direct GitHub Git Data API 3-way merge with LF normalization & conflict protection, **PDF export**, and an **Attachments Archive** (`assets/`) auditor. |
| **Local AI MCP Server** | Built-in `krono-mcp` stdio server for connecting local AI assistants (Claude Desktop, Cursor, etc.) safely to your vault with zero open network ports — see [docs/mcp.md](docs/mcp.md). |
| **Navigation & Localization** | Browser-style `Back` / `Forward` (`Alt+←` / `Alt+→`), pinned & recent tabs bar, quick floating Scratchpad, system tray & global hotkey, and full **EN / RU** localization. |

---

## Downloads & Installation

Pre-built packages are available on the **[GitHub Releases](../../releases)** page:

| Platform | Package | How to install |
| --- | --- | --- |
| **Windows (x86_64)** | `krono-<tag>-windows-x86_64-setup.exe` *(or `.zip`)* | Run the installer (no admin required) or extract the portable `.zip`. |
| **macOS (Apple Silicon — M1–M4)** | `krono-<tag>-macos-arm64.dmg` | Open the `.dmg` and drag **Krono.app** to **Applications**. |
| **macOS (Intel, 10.13+)** | `krono-<tag>-macos-x86_64.dmg` | Open the `.dmg` and drag **Krono.app** to **Applications**. |
| **Linux (x86_64)** | `krono-<tag>-linux-x86_64.AppImage` *(or `.tar.gz`)* | `chmod +x` and run the AppImage directly, or extract `.tar.gz` and run `./install.sh`. |

> **macOS Beta Note:** Beta builds use ad-hoc signing (`codesign -s -`). If macOS Gatekeeper blocks the first launch, run once in Terminal:
> ```sh
> xattr -cr /Applications/Krono.app
> ```

> **Linux Runtime Note:** Make sure standard graphics/windowing runtime libraries (`libxkbcommon`, `mesa`/`libGL`, `wayland` or `libX11`) are installed on your distribution.

---

## Keyboard Shortcuts

| Action | Windows / Linux | macOS |
| --- | --- | --- |
| Command Palette | `Ctrl+K` | `Cmd+K` |
| Create New Item | `Ctrl+N` | `Cmd+N` |
| Today's Daily Note | `Ctrl+D` | `Cmd+D` |
| Back / Forward | `Alt+←` / `Alt+→` | `Option+←` / `Option+→` |
| Save Active Document | `Ctrl+S` | `Cmd+S` |
| Sync with GitHub | `Ctrl+Shift+S` | `Cmd+Shift+S` |
| Knowledge Graph | `Ctrl+G` | `Cmd+G` |
| Canvas Marquee Select | `V` or `Shift+Drag` | `V` or `Shift+Drag` |
| Toggle Sidebar | `Ctrl+\` | `Cmd+\` |
| Toggle Inspector | `Ctrl+Shift+I` | `Cmd+Shift+I` |
| Settings | `Ctrl+,` | `Cmd+,` |

---

## Build From Source

Requires [Rust (`stable`)](https://rustup.rs/).

### Windows / macOS
```sh
cargo test --workspace --locked
cargo build --release --locked -p krono-desktop
```

### Linux (Ubuntu / Debian)
```sh
sudo apt-get install -y pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
  libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libgl1-mesa-dev libegl1-mesa-dev libdbus-1-dev
cargo test --workspace --locked
cargo build --release --locked -p krono-desktop
```

### Cross-Compile macOS Intel on Apple Silicon
```sh
rustup target add x86_64-apple-darwin
MACOSX_DEPLOYMENT_TARGET=10.13 cargo build --release --locked --target x86_64-apple-darwin -p krono-desktop
```

---

## Automated Releases (CI/CD)

Workflows in [.github/workflows](.github/workflows):
- **`ci.yml`** — runs workspace tests and build checks on every push/PR across Windows, Linux, macOS Apple Silicon, and macOS Intel.
- **`release.yml`** — builds and publishes Windows installer/ZIP, Linux AppImage/tar.gz, and macOS `.dmg` (`arm64` & `x86_64`) automatically on version tags:

```sh
git tag v0.3.6
git push origin v0.3.6
```

---

## License

Released under the [MIT License](LICENSE).
