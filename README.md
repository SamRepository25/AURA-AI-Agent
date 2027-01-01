# AURA — Autonomous Utility & Reasoning Assistant

AURA is a **local-first autonomous AI agent for Windows 11**, built with **Tauri 2**, **React + TypeScript**, **Tailwind CSS v4**, **Rust**, **SQLite (`rusqlite` bundled)**, and **Ollama**.

No cloud AI services or paid API keys are required. All application data stays locally under `%LOCALAPPDATA%\AURA\aura.db`.

---

## Milestone 1 — Foundation Status

| Area | Status | Notes |
| --- | --- | --- |
| Tauri 2 + React + TS + Tailwind v4 shell | **Implemented** | Dark obsidian UI with restrained emerald accents, 9-section nav, keyboard shortcuts (`Ctrl+1..9`, `Ctrl+Shift+X`). |
| Rust backend & SQLite database | **Implemented (source ready)** | WAL-mode SQLite schema (`settings`, `conversations`, `messages`, `memories`, `tasks`, `activity_log`, `tool_permissions`, `authorized_paths`). Requires Rust + MSVC Build Tools installed locally to compile. |
| Agent Core (`modules/agent_core.rs`) | **Partial** | Status reporting, module boundaries, emergency stop flag; LLM reasoning loop scheduled for Milestone 2. |
| Planner (`modules/planner.rs`) | **Planned** | Plan step & execution plan types defined; goal decomposition in Milestone 2. |
| Model Manager (`modules/model_manager.rs`) | **Implemented** | Loopback-only endpoint guard, Ollama health check (`/api/tags`, `/api/version`), model listing. Streaming chat in Milestone 2. |
| Tool Manager (`modules/tool_manager.rs`) | **Partial** | Static tool registry & SQLite-backed permission matrix; runtime tool dispatch in Milestone 2. |
| Permission Engine (`modules/permission_engine.rs`) | **Implemented** | `ASK` / `ASSIST` / `AUTONOMOUS` policy enforced in Rust outside the LLM. High-risk categories (`destructive`, `external_comm`, `system_sensitive`) always require approval. |
| Memory Manager (`modules/memory_manager.rs`) | **Implemented** | Full SQLite CRUD for user-controlled memories. |
| File Intelligence (`modules/file_intelligence.rs`) | **Partial** | Authorised-directory allow-list, absolute-path & traversal (`..`) guards. File/content/PDF search in Milestone 3. |
| Windows Agent (`modules/windows_agent.rs`) | **Partial** | Read-only OS/arch/data-path snapshot. Disk usage & approved command runner planned with explicit approval gate. |
| Task Engine (`modules/task_engine.rs`) | **Implemented** | Persistent SQLite task CRUD and status transitions. Multi-step execution in Milestone 2. |
| Verification Engine (`modules/verification_engine.rs`) | **Planned** | Outcome verification contract defined; concrete verifiers in Milestone 2. |
| Activity Logger (`modules/activity_logger.rs`) | **Implemented** | Persistent SQLite execution & security audit log. |
| Streaming Chat & Automations | **Planned** | Chat streaming in Milestone 2; Automations & Research indexing in Milestone 3. |

---

## Architecture & Security Decisions

1. **Local-only data & inference**: SQLite is bundled into the Rust binary (`rusqlite` with `bundled` feature). `ModelManager::validate_local_endpoint` rejects non-loopback endpoints (`http://127.0.0.1`, `http://localhost`, `http://[::1]` only).
2. **Permissions outside the LLM**: `PermissionEngine::evaluate` runs deterministically in Rust. Neither the frontend nor future LLM prompts can disable `locked_approval` on high-risk tools (`files.organize`, `files.read_document`, `memory.manage`, `windows.run_command`).
3. **Least-privilege Tauri 2 capabilities & CSP**: `capabilities/default.json` grants only `core:default`. `tauri.conf.json` restricts `connect-src` to `'self'`, loopback Ollama, and Tauri IPC.
4. **No silent full-disk scanning**: File Intelligence accepts only explicitly registered absolute directories without `..` traversal segments and checks canonicalized containment (`is_within_authorized_root`).
5. **Emergency Stop**: `AppState::emergency_stop` (`AtomicBool`) immediately blocks permission changes and future tool executions; shortcut `Ctrl+Shift+X`.
6. **Untrusted content**: Future document/PDF readers and external text inputs will be quarantined as untrusted data separated from system instructions.
7. **Honest preview mode**: When opened in a standard browser without the Tauri runtime (`npm run dev`), AURA displays an explicit preview banner instead of simulating backend data.

---

## Prerequisites (Windows 11)

- **Node.js** 20+ & **npm** 10+
- **WebView2 Runtime** (preinstalled on Windows 11)
- **Rust toolchain (`rustup` / `cargo`)** + **Visual Studio C++ Build Tools (MSVC)** — required to compile `src-tauri/`
- **Ollama** (optional for M1; required for local inference) — install manually; AURA never auto-downloads large models.

## Commands

```powershell
# Install dependencies
npm install

# Run frontend dev server (browser preview mode)
npm run dev

# Run full Tauri 2 desktop app (requires Rust + MSVC Build Tools)
npm run tauri dev

# TypeScript check + production frontend build
npm run build

# Unit & component tests (Vitest)
npm test

# End-to-end tests (Playwright)
npm run test:e2e

# Rust backend checks & unit tests
cargo test --manifest-path src-tauri/Cargo.toml
```

---

## Project Layout

```
D:\Projects\AURA\
├── src/                  # React + TypeScript + Tailwind CSS v4 frontend
│   ├── components/       # Layout shell & reusable UI primitives
│   ├── hooks/            # Central state & keyboard shortcut hooks
│   ├── pages/            # Home, Chat, Tasks, Automations, Research, Memory, Tools, Activity, Settings
│   ├── services/         # Typed Tauri IPC, Ollama probe, settings validation
│   ├── types/            # Domain types & Zod validation schemas
│   └── test/             # Vitest unit & component tests
├── e2e/                  # Playwright E2E smoke test
└── src-tauri/            # Tauri 2 Rust backend
    ├── capabilities/     # Least-privilege Tauri 2 permissions
    ├── icons/            # Generated PNG & ICO assets
    └── src/
        ├── commands/     # Typed IPC command handlers
        ├── db/           # SQLite schema & connection management
        └── modules/      # 11 independent core architecture modules
```


---

## Milestone 2 — Core Agent Integration

Milestone 2 connects the local Ollama planner to the Rust agent orchestration layer and the React chat workspace.

| Step | Scope | Status |
| --- | --- | --- |
| 1 | Versioned approvals migration and typed errors | Implemented |
| 2 | Hardened loopback Ollama manager and bounded streaming | Implemented |
| 3 | Conversation storage and single-use approval manager | Implemented |
| 4 | Safe Rust tool execution and outcome verification | Implemented |
| 5 | Validated planner, agent orchestration, and cancellation registry | Implemented |
| 6 | Tauri agent IPC, streaming events, cancellation, and approval commands | Implemented in integration branch |
| 7 | React local-agent chat and approval controls | Implemented in integration branch |
| 8 | CI, documentation, and release validation | In progress |

The agent UI uses Tauri IPC in the desktop runtime. Browser preview mode does not simulate model execution. Agent plans are validated in Rust, and tool execution remains constrained by the Rust allow-list, autonomy policy, approval records, and verification engine.

The first run requires Ollama to be installed and running locally, with a model selected in Settings. AURA does not automatically download models or use cloud inference.
