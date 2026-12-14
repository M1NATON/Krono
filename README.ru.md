<div align="center">

<img src="packaging/icons/krono.png" alt="Krono Logo" width="104" height="104" />

# Krono

**Быстрое локальное рабочее пространство для заметок и знаний на Rust.**  
Заметки в Markdown, канбан-доски, кастомные таблицы, бесконечный Canvas, граф связей, карта хранилища, календарь-дневник, раздел изучения английского, сториборды, шифрованные заметки, локальный AI MCP-сервер и приватная синхронизация с GitHub — всё хранится в обычных файлах у вас на диске.

<p>
  <img src="https://img.shields.io/badge/status-early%20alpha-E06C75?style=flat-square" alt="Ранняя альфа" />
  <a href="../../actions/workflows/ci.yml"><img src="https://img.shields.io/badge/CI-Windows%20%7C%20Linux%20%7C%20macOS-5A8BE0?style=flat-square&logo=githubactions&logoColor=white" alt="CI" /></a>
  <a href="../../releases"><img src="https://img.shields.io/badge/release-v0.5.1-4FA876?style=flat-square" alt="Release v0.5.1" /></a>
  <img src="https://img.shields.io/badge/Rust-eframe%200.37%20%2B%20SQLite%20FTS5-D99B43?style=flat-square&logo=rust&logoColor=white" alt="Rust eframe + SQLite FTS5" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-8C8980?style=flat-square" alt="Лицензия MIT" /></a>
</p>

<p>
  <a href="README.md">English</a> &nbsp;·&nbsp; <strong>Русский</strong> &nbsp;·&nbsp; <a href="docs/mcp.md">Локальный AI MCP-сервер</a> &nbsp;·&nbsp; <a href="ARCHITECTURE.md">Архитектура</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">История версий</a> &nbsp;·&nbsp; <a href="../../releases">Скачать</a>
</p>

<br />

<img src="docs/screenshots/editor-chronos.png" alt="Krono: сплит-редактор Markdown в теме Chronos с Liquid Glass" width="100%" />

<sub><em>Сплит-редактор Markdown и живой инспектор в теме <strong>Chronos</strong> с включённым эффектом <strong>Liquid Glass</strong>.</em></sub>

</div>

> [!WARNING]
> **Ранняя альфа-версия:** Krono находится на раннем этапе активной разработки. Функциональность, интерфейс и форматы настроек ещё меняются, возможны баги и несовместимые обновления. Регулярно делайте резервные копии хранилища, даже если используете синхронизацию с GitHub.

---

## Почему Krono?

**Krono** — нативное OpenGL-приложение на Rust (`eframe`/`egui 0.37` с рендерингом текста `skrifa` и SQLite FTS5). Заметки, доски и холсты хранятся локально. По желанию можно включить синхронизацию через свой приватный репозиторий GitHub.

- **Никакого vendor lock-in:** обычные `.md`-файлы с YAML frontmatter, коллекции `.board.json` / `.table.json`, холсты `.canvas`, сценарии `.storyboard.json` (A-V script) и словарные колоды `.english.json`.
- **Нативная скорость:** чёткая типографика, реактивный фрейм-пейсер **144/240 Гц+** (`AutoVsync` / `144 Hz` / `240 Hz` / `Uncapped`) со сниженной нагрузкой на процессор в простое, виртуализированный рендеринг списков/галерей/таблиц, экспорт в PDF и Markdown вне UI-потока, скользящая каретка и мгновенный полнотекстовый поиск через SQLite FTS5.
- **Приватность по умолчанию:** offline-first хранилище, опциональное шифрование отдельных заметок на основе **Argon2id + ChaCha20-Poly1305** (`.md.enc`), хранение токенов в системном keychain и прямая синхронизация через GitHub Git Data API.

---

## Визуальный обзор

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/canvas.png" alt="Krono: бесконечный Canvas в теме Everforest" width="100%" />
      <p align="center"><strong>Бесконечный Canvas · <em>Everforest</em></strong><br /><sub>Текстовые карточки, привязанные заметки, группы, вставка картинок из буфера, подписанные стрелки, рамка выделения, умные направляющие и мини-карта.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/kanban.png" alt="Krono: канбан-доска в теме Warm Espresso" width="100%" />
      <p align="center"><strong>Канбан-доски и коллекции · <em>Warm Espresso</em></strong><br /><sub>Перетаскивание карточек с FLIP-анимациями, кастомные поля (<code>Select</code>, <code>Date</code>, <code>Checkbox</code>, <code>Number</code>, <code>NoteLink</code>), умные фильтры и сохранённые виды.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/graph.png" alt="Krono: граф связей в теме Obsidian OLED" width="100%" />
      <p align="center"><strong>Граф связей · <em>Obsidian OLED</em></strong><br /><sub>Интерактивный глобальный и локальный граф с фильтрацией связей, глубиной окружения и мгновенным предпросмотром заметок.</sub></p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/overview.png" alt="Krono: карта хранилища в теме Editorial Sand" width="100%" />
      <p align="center"><strong>Карта хранилища · <em>Editorial Sand</em></strong><br /><sub>Пространственный обзор всех папок, досок, таблиц и межпапочных связей в виде перетаскиваемых кластеров.</sub></p>
    </td>
  </tr>
</table>

---

## Темы и Liquid Glass

В Krono встроены **12 проработанных тёмных и светлых тем**:

- **Тёмные (7):** `Graphite`, `Obsidian OLED`, `Everforest`, `Warm Espresso`, `Chronos`, `Nordic Night`, `Monochrome Ink`.
- **Светлые (5):** `Paper`, `Editorial Sand`, `Nordic Mist`, `Sage Paper`, `Athena Marble`.

К ним прилагаются **8 акцентных пресетов**, **галерея фоновых рисунков в WebP** (`Chronos`, `Astrolabe`, `Alexandria`, `Atlas`, `Herbarium`, `Mountains`, `Nightsky`) с возможностью загрузить свои изображения и опциональный режим **Liquid Glass** с регулируемым в реальном времени матовым размытием.

<div align="center">
  <img src="docs/screenshots/editor-paper.png" alt="Krono: светлая тема Paper" width="92%" />
  <br />
  <sub><em>Чистый светлый режим в теме <strong>Paper</strong> — темы и акцентные цвета плавно переключаются в Настройках.</em></sub>
</div>

---

## Основные возможности

| Раздел | Что внутри |
| --- | --- |
| **Markdown-хранилище и FTS5** | Обычные `.md`-файлы с сохранением YAML frontmatter без потерь (`title`, `status`, `tags`, `pinned`, `order`), мгновенный поиск SQLite FTS5 (`Ctrl+K`), обратные ссылки, автообновление `[[wikilinks]]` при переименовании и безопасное удаление в `.trash/`. |
| **Интерактивный редактор** | Режимы **Редактор / Сплит / Чтение**, боковые сплит-панели, **Zen-режим**, бесшовное автосохранение в стиле Obsidian (безусловное локальное сохранение с записью при потере фокуса и закрытии, защитой `external_conflict` и тихим принудительным `Ctrl+S`), живые картинки прямо в режиме редактирования, плавная скользящая каретка, слеш-меню (`/`) у курсора, свои сниппеты, автодополнение `[[ссылок]]`, живые таблицы, проверка орфографии и бейджи задач (`@YYYY-MM-DD`, `@today`, `!high`/`!med`/`!low`). |
| **Канбан, таблицы и медиатека** | Встроенная «Доска задач» и кастомные `.board.json` / `.table.json` в режимах таблицы, доски и галереи (с постерами и поиском в TMDB для кинотеки/библиотеки), умные фильтры и **сохранённые виды**. |
| **Бесконечный Canvas** | Пространственные холсты `.canvas`: карточки, привязанные файлы, группы, вставка картинок (`Ctrl/Cmd+V`), подписанные стрелки, поиск `Ctrl+F`, рамка выделения (`Shift+Drag` или `V`), умные направляющие, мини-карта, Undo/Redo, **Split View для Canvas**, **FigCraft HUD** (два уровня LOD и связи групп) и экспорт в `.md`. |
| **Сториборд (A-V Script)** | Сценарии `.storyboard.json` со сценами и кадрами **A-Roll / B-Roll / SFX / On-Screen**, авторасчётом длительности по WPM, картинками для кадров и режимами полосы (strip) и суфлёра (prompter) для съёмок. |
| **Изучение английского** | Колоды `.english.json` со встроенными наборами (100 / 300 / 500 / 800 базовых слов + 200 фраз), тренировкой по интервальному повторению SM-2 и режимом печати, целями на день и стриком, а также отдельным разделом **Spaces** в сайдбаре. |
| **Граф и карта хранилища** | Глобальный и локальный **граф связей** с силовой раскладкой и **карта хранилища**, где папки и связи между ними объединены в перетаскиваемые кластеры. |
| **Дневник и задачи** | Автоматическая иерархия дневника (`daily/YYYY/MM/`), виджет календаря со стриком, единый раздел «Задачи» и системные напоминания. |
| **Приватность, синк и экспорт** | Опциональное шифрование отдельных заметок (**Argon2id + ChaCha20-Poly1305**, `.md.enc`), хранение токенов в системном keychain, прямой 3-way merge через GitHub Git Data API с нормализацией LF и защитой от конфликтов, экспорт в **PDF** и **Markdown** через контекстное меню в сайдбаре (вне UI-потока) и проверка **архива вложений (`assets/`)**. |
| **Локальный AI MCP-сервер** | Встроенный `krono-mcp` (stdio) для безопасного подключения локальных AI-ассистентов (Claude Desktop, Cursor и др.) к вашему хранилищу без открытых сетевых портов — см. [docs/mcp.md](docs/mcp.md). |
| **Навигация и локализация** | История `Назад` / `Вперёд` (`Alt+←` / `Alt+→`), панель закреплённых и недавних вкладок с MRU-переключателем `Ctrl+Tab`, **плавающее окно заметки**, быстрый плавающий блокнот Scratchpad, безопасная иерархия папок с защитой дневника (перетаскивание только среди соседей и подменю **Move to…** в контекстном меню), системный трей с глобальным хоткеем и полный интерфейс на **EN / RU**. |

---

## Скачивание и установка

Готовые сборки альфа-версии доступны на странице **[GitHub Releases](../../releases)**:

| Система | Пакет | Установка |
| --- | --- | --- |
| **Windows (x86_64)** | `krono-<tag>-windows-x86_64-setup.exe` *(или `.zip`)* | Запустите установщик (права админа не требуются) или распакуйте портативный `.zip`. |
| **macOS (Apple Silicon — M1–M4)** | `krono-<tag>-macos-arm64.dmg` | Откройте `.dmg` и перетащите **Krono.app** в **Программы (Applications)**. |
| **macOS (Intel, 10.13+)** | `krono-<tag>-macos-x86_64.dmg` | Откройте `.dmg` и перетащите **Krono.app** в **Программы (Applications)**. |
| **Linux (x86_64)** | `krono-<tag>-linux-x86_64.AppImage` *(или `.tar.gz`)* | Сделайте `chmod +x` и запускайте AppImage напрямую, либо распакуйте `.tar.gz` и выполните `./install.sh`. |

> **Заметка для macOS (альфа):** ранние сборки подписаны локальной ad-hoc подписью (`codesign -s -`). Если macOS Gatekeeper заблокирует первый запуск, выполните один раз в Терминале:
> ```sh
> xattr -cr /Applications/Krono.app
> ```

> **Заметка для Linux:** убедитесь, что в системе установлены базовые runtime-библиотеки (`libxkbcommon`, `mesa`/`libGL`, `wayland` или `libX11`).

---

## Горячие клавиши

| Действие | Windows / Linux | macOS |
| --- | --- | --- |
| Палитра команд | `Ctrl+K` | `Cmd+K` |
| Создать элемент | `Ctrl+N` | `Cmd+N` |
| Заметка на сегодня | `Ctrl+D` | `Cmd+D` |
| Назад / Вперёд | `Alt+←` / `Alt+→` | `Option+←` / `Option+→` |
| Поиск в заметке / Canvas | `Ctrl+F` | `Cmd+F` |
| Недавние вкладки (MRU) | `Ctrl+Tab` | `Cmd+Tab` |
| Сохранить документ *(тихое принудительное)* | `Ctrl+S` | `Cmd+S` |
| Синхронизация с GitHub | `Ctrl+Shift+S` | `Cmd+Shift+S` |
| Переключить Split View | `Ctrl+Shift+\` | `Cmd+Shift+\` |
| Zen-режим | `F11` | `F11` |
| Граф связей | `Ctrl+G` | `Cmd+G` |
| Рамка выделения в Canvas | `V` или `Shift+Drag` | `V` или `Shift+Drag` |
| Показать / скрыть сайдбар | `Ctrl+\` | `Cmd+\` |
| Показать / скрыть инспектор | `Ctrl+Shift+I` | `Cmd+Shift+I` |
| Настройки | `Ctrl+,` | `Cmd+,` |

---

## Сборка из исходников

Требуется установленный [Rust (`stable`)](https://rustup.rs/).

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

### Кросс-сборка macOS Intel на Apple Silicon
```sh
rustup target add x86_64-apple-darwin
MACOSX_DEPLOYMENT_TARGET=10.13 cargo build --release --locked --target x86_64-apple-darwin -p krono-desktop
```

---

## Автоматическая сборка релизов (CI/CD)

Workflow-файлы лежат в [.github/workflows](.github/workflows):
- **`ci.yml`** — при каждом пуше и PR в `main`/`master` запускает `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo deny check`, `cargo machete` и `cargo test --workspace --locked` на Windows (x86_64), Linux (x86_64), macOS Apple Silicon и macOS Intel.
- **`release.yml`** — при пуше тега `v*` собирает и публикует установщик/ZIP для Windows, AppImage/tar.gz для Linux и `.dmg` (`arm64` и `x86_64`) для macOS, генерирует `SHA256SUMS`, подписывает его **Ed25519** (`SHA256SUMS.sig`) и прикладывает **build provenance attestations**:

```sh
git tag v0.5.1
git push origin v0.5.1
```

---

## Лицензия

Проект распространяется под лицензией [MIT](LICENSE).
