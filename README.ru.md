# AdaptiveMind

[![CI](https://github.com/RomaFka28/AdaptiveMind/actions/workflows/ci.yml/badge.svg)](https://github.com/RomaFka28/AdaptiveMind/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/RomaFka28/AdaptiveMind)](https://github.com/RomaFka28/AdaptiveMind/releases/latest)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-stable-orange.svg)](https://www.rust-lang.org/)

**Learn continuously. Think efficiently. Adapt intelligently.**

AdaptiveMind — локальная, независимая от поставщика LLM инфраструктура непрерывного обучения и символического моделирования мира для ИИ-агентов. Система позволяет агентам накапливать проверенный опыт, поддерживать символическую модель рабочего окружения, предсказывать ошибки до выполнения команд, валидировать декларативные навыки, автоматически находить устаревшие знания и измерять собственную эффективность **без изменения весов моделей** и без обязательных облачных сервисов.

> **Дисклеймер**: AdaptiveMind — независимый open-source проект, вдохновлённый концепцией *"Continual Learning is World Modeling"* (NeoCognition) и научными работами (Voyager, Reflexion, ExpeL, Generative Agents, A-MEM). Проект **не является** официальной реализацией NeoCognition или ApprenticeBench.

---

## Основные возможности

- **6 типов памяти**: `episodic`, `semantic`, `procedural`, `working`, `negative` (известные неудачные подходы и условия ошибок), `environmental` с поддержкой Unicode/кириллицы (`to_lowercase()`).
- **Символическая модель мира (`WorldModelEngine`)**: сущности, типизированные отношения, переходы состояний (с привязкой `action` к команде), предсказание `am_world(action="predict")` (`SwmPrediction`, `pass^4`, `known_pitfalls`, `exception_hints`, `reward_criteria`), автоизвлечение `reward_criteria` из `AGENTS.md` и `.github/workflows/*.{yml,yaml}`, быстрое транзакционное сканирование по BLAKE3, защита от циклов symlink/NTFS junction и пометка удалённых файлов (`status = 'removed'`).
- **Детерминированное непрерывное обучение (0 токенов LLM)**: классификация ошибок, поиск противоречий, майнинг 1-шаговых и 2-шаговых навыков (`workflow-*`), сжимающая консолидация (`episodes_compressed`); опционально поддерживаются `Ollama` и `OpenAI-compatible` API.
- **Жизненный цикл навыков**: `candidate → validation → approved → active → deprecated → archived`, `exception_handlers`, `postconditions`, метрики `pass@1` / `pass^k` / `skill_ratio` и команда `adaptivemind skills approve <id>`.
- **Гибридный поиск с операторами и бюджетом токенов**: SQLite FTS5 BM25 + экранированный SQLite `LIKE` для операторов/флагов (`&&`, `||`, `->`, `::`, `--all-targets`, `-D`) + локальные эмбеддинги + подсказки из `world_transitions` + строгое ограничение `max_tokens`.
- **Мультипроектный MCP-сервер (`rmcp 3.17.0`, STDIO)**: 8 объединённых инструментов (`am_context`, `am_observe`, `am_memory`, `am_world`, `am_skill`, `am_learn`, `am_verify`, `am_stats`) с `--global-db` / `--db-path` и параметром `workspace_path`. Логи строго в `stderr`.
- **Обслуживание и безопасность**: редактирование секретов до записи в SQLite и перед выдачей, обрамление `<untrusted_memory_data>`, изоляция проектов, защита от path traversal, command injection и рекурсивных hooks (`ADAPTIVEMIND_HOOK_ACTIVE=1`), очистка БД (`prune --vacuum`), управление проектами (`projects`), `reset --project-only`, аудит и откат версий (`knowledge_versions`).

---

## Быстрый старт

### Установка в 1 команду (без Rust)

Скрипт скачивает архив, проверяет SHA-256 и настраивает **Codex и Antigravity** для текущего пользователя. Rust не нужен.

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.ps1 | iex
```

**macOS / Linux:**

```bash
curl -fsSL https://raw.githubusercontent.com/RomaFka28/AdaptiveMind/main/scripts/install.sh | bash
```

Перезапустите оба клиента, проверьте разрешения MCP и подтвердите хуки Codex через `/hooks`, если потребуется. Команда `adaptivemind check-mcp` проверяет запуск сервера и список инструментов. В Linux и macOS при необходимости добавьте `~/.local/bin` в PATH.

Оба клиента используют абсолютный путь к программе и `mcp --global-db`. Передавайте абсолютный `workspace_path` активного проекта. База находится в `~/.adaptivemind/adaptivemind.db`. Локальные базы не переносятся. Настройки проекта могут переопределять глобальные.

Codex получает запись MCP, хуки и навык в `~/.agents/skills/adaptivemind`. Плагин Antigravity устанавливается в `~/.gemini/config/plugins/adaptivemind`. Если сервер уже задан в `~/.gemini/config/mcp_config.json`, установщик обновляет его без дублирования. Перед изменением существующих файлов создаются резервные копии.

Для сохранённого скрипта доступны `-SkipCodex` / `--skip-codex`, `-SkipPlugin` / `--skip-plugin` и `-OpenCode` / `--opencode`.

### Сборка из исходников

```bash
# Сборка release-версии
cargo build --release

# Инициализация и диагностика
adaptivemind init
adaptivemind doctor
adaptivemind status

# Запуск STDIO MCP-сервера (единая глобальная БД для всех проектов)
adaptivemind mcp --workspace . --global-db

# Основные команды
adaptivemind search "cargo fmt && cargo test" --max-tokens 600
adaptivemind learn --consolidate
adaptivemind verify
adaptivemind skills list
adaptivemind skills approve <skill-id>
adaptivemind stats --global-db
adaptivemind projects --global-db
adaptivemind prune --global-db --days 180 --vacuum
adaptivemind reset --global-db --project-only --yes
adaptivemind benchmark --json
adaptivemind backup --out backup.db
```

---

## Интеграция с агентами

### OpenAI Codex (CLI и Desktop)

```bash
adaptivemind install --target codex --scope project --dry-run
adaptivemind install --target codex --scope project --yes
```

Шаблоны и матрица совместимости Codex CLI vs. Desktop находятся в [adapters/codex/](adapters/codex/).

### OpenCode

```bash
adaptivemind install --target opencode --scope project --dry-run
adaptivemind install --target opencode --scope project --yes
```

TypeScript-плагин находится в [adapters/opencode/src/index.ts](adapters/opencode/src/index.ts).

### Antigravity

Шаблон MCP-конфигурации и правило `always_on` находятся в [adapters/antigravity/](adapters/antigravity/):
- [adapters/antigravity/mcp.json.template](adapters/antigravity/mcp.json.template)
- [adapters/antigravity/adaptivemind-rule.md](adapters/antigravity/adaptivemind-rule.md)

---

## Измеренные результаты бенчмарка

Вывод `target/release/adaptivemind.exe benchmark --json` на Windows 11 x86_64 (Rust `1.100.1`, release-сборка):

| Режим | Средние токены контекста | Токены обучения | Средняя задержка поиска (µs) | Моделируемые повторные ошибки | Моделируемые вызовы инструментов |
| :--- | ---: | ---: | ---: | ---: | ---: |
| A: Baseline (без памяти) | 0.0 | 0 | 0.0 | 3 | 30 |
| B: Плоская постоянная память (полный дамп) | 228.0 | 0 | 5.0 | 1 | 20 |
| C: AdaptiveMind Memory Engine (hybrid + budget) | 129.4 | 0 | 1181.4 | 0 | 15 |
| D: Полный AdaptiveMind (World Model + Learning + Skills) | 129.0 | 0 | 692.6 | 0 | 10 |

> **Методологическая оговорка**: бенчмарк выполняется детерминированно на изолированной in-memory SQLite без вызовов внешних LLM. Токены контекста, токены обучения и задержка поиска измерены напрямую; `estimated_repeated_errors` и `estimated_tool_calls` смоделированы по факту попадания/промаха поиска на 5 тестовых задачах.

### Результаты Criterion-микробенчмарков

`cargo bench -p adaptivemind-core --bench core_bench` (release, Windows 11 x86_64):

| Бенчмарк | Медиана | Доверительный интервал |
| :--- | ---: | :--- |
| `hybrid_retrieval_200_records` | **2.31 ms** | `[2.28 ms .. 2.35 ms]` |
| `hybrid_retrieval_1000_records` | **4.45 ms** | `[4.43 ms .. 4.48 ms]` |
| `hybrid_retrieval_10000_records` | **18.44 ms** | `[17.88 ms .. 19.06 ms]` |
| `symbol_retrieval_10000_records` (`"&&"`) | **16.87 ms** | `[16.72 ms .. 17.05 ms]` |

### Реальное сканирование Rust-репозитория

На многокрейтовом Rust-проекте (594 исходных файла без `target`/`.git`/`dist`, 56 зависимостей, 1 819 публичных символов, 13 CI `reward_criteria`):
- **Холодный скан**: **562 мс**
- **Повторный (инкрементальный) скан**: **265 мс** (594 без изменений, 0 перезаписей)

---

## Известные ограничения

- Формат OpenCode (`v0.0.0-dev-1608`) сверен напрямую через `opencode-cli.exe mcp add`: project-level конфиг пишется в `<workspace>/opencode.json` под ключом `mcp.servers.adaptivemind`; в данной dev-сборке `opencode-cli.exe mcp list --standalone` для локального файла всё ещё выводит `No MCP servers configured`.
- Обучение остаётся полностью детерминированным (0 токенов LLM): поддерживается классификация ошибок, майнинг 2-шаговых последовательностей (`workflow-*`), извлечение `reward_criteria` и публичных символов Rust/TS/JS.
- Режим `local-onnx` оставлен опциональным флагом Cargo; по умолчанию используются локальные hash n-gram эмбеддинги без скачивания моделей.

## Лицензия

Двойная лицензия: [MIT OR Apache-2.0](LICENSE).
