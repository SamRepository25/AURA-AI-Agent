# AURA — Autonomous Utility & Reasoning Assistant

<p align="center">
  <strong>A local-first AI agent for Windows 11.</strong><br/>
  Think locally. Act carefully. Keep control.
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2011-0078D4?logo=windows&logoColor=white" />
  <img alt="Tauri" src="https://img.shields.io/badge/Tauri-2-24C8D8?logo=tauri&logoColor=white" />
  <img alt="Frontend" src="https://img.shields.io/badge/frontend-React%2019%20%7C%20TypeScript-3178C6?logo=typescript&logoColor=white" />
  <img alt="Backend" src="https://img.shields.io/badge/backend-Rust-000000?logo=rust&logoColor=white" />
  <img alt="Inference" src="https://img.shields.io/badge/inference-local%20Ollama-white?logo=ollama&logoColor=black" />
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-Apache%202.0-blue.svg" /></a>
</p>

AURA is a **local-first desktop AI agent** designed to help with everyday computer and productivity tasks while keeping inference, application data, and tool execution on the user's Windows machine.

It combines a local Ollama model with a Rust-controlled agent runtime, a React desktop interface, and a local SQLite database. AURA is designed to do more than chat: it can plan work, use a limited set of registered tools, request approval when required, and verify supported results.

> **Project status:** Milestones 1–5 are implemented and merged into `main`. Milestone 6 (release hardening and v1.0 validation) remains. The project is still undergoing real-world Windows and Ollama runtime validation; it is not presented as a finished production release.

---

## Contents

- [Principles](#principles)
- [What AURA can do](#what-aura-can-do)
- [Safety and permission model](#safety-and-permission-model)
- [Architecture](#architecture)
- [Milestone progress](#milestone-progress)
- [Requirements](#requirements)
- [Getting started](#getting-started)
- [Development commands](#development-commands)
- [Project structure](#project-structure)
- [Current limitations](#current-limitations)

## Principles

- **Local-first:** model inference uses a local Ollama service; AURA does not require a hosted AI API or paid API key.
- **User-controlled access:** file search is limited to directories explicitly registered by the user.
- **Least privilege:** the model proposes plans, but the Rust backend validates tools, arguments, permissions, and execution.
- **Approval before risk:** destructive, external-communication, and system-sensitive actions cannot be silently authorised by the model.
- **Honest execution:** AURA should distinguish a plan from an executed action and report failures rather than claim success.
- **Recoverability:** supported paused runs and terminal outcomes are persisted for review.

Application data is stored locally in SQLite at:

`%LOCALAPPDATA%\AURA\aura.db`

## What AURA can do

| Area | Current capability |
| --- | --- |
| Local AI | Connect to a loopback Ollama endpoint, detect service health, list available models, and stream model responses. |
| Agent planning | Generate bounded structured plans and validate proposed tool calls against the Rust tool registry. |
| File search | Search filenames and supported plain-text contents inside user-authorised directories. |
| File indexing | Refresh bounded local file metadata for authorised roots. |
| Document research | Extract supported local document/PDF text through the user-initiated Research workflow, subject to size limits. |
| File organisation | Preview and request approval for supported single-file copy, move, and rename operations inside writable authorised roots. |
| Windows information | Read supported OS, memory, battery, and CPU-counter information. |
| Tasks | Create, update, delete, and list locally stored tasks and notes. |
| Memory | Store and manage user-controlled local memories; agent memory access is restricted to approved entries. |
| Run history | Persist agent run outcomes and show eligible paused runs for explicit recovery/resume. |
| Safety controls | Apply autonomy policies, approval gates, cancellation, emergency stop, and verification for supported operations. |

### Conversation and Plan & Act

AURA has two distinct interaction modes:

- **Conversation** is text-only. It does not execute computer tools. Use it for ordinary local-model conversation.
- **Plan & Act** asks the agent to create a plan and use registered tools under the selected autonomy policy. Tool access still depends on configuration, permissions, and approval requirements.

For example, to search for a file, use **Plan & Act** and make sure the directory containing the file has first been added to AURA's authorised directories. AURA does not silently scan the entire computer.

## Safety and permission model

AURA's permission engine runs in Rust, outside the language model.

| Mode | Behaviour |
| --- | --- |
| `ASK` | Plans only. Does not execute tools. |
| `ASSIST` | Executes permitted low-risk steps and pauses for approval when required. |
| `AUTONOMOUS` | Executes only actions allowed by the registered tool policy; it does not override locked approval requirements. |

Key safeguards:

- Tool IDs and arguments are validated against the registered tool catalogue.
- File operations are confined to explicitly authorised roots and revalidated before execution.
- High-risk categories such as destructive, external communication, and system-sensitive actions require explicit approval.
- Approval requests expose the exact action arguments. Approvals are single-use and tied to the pending action.
- Emergency Stop blocks future tool execution and signals active runs to cancel. The default shortcut is `Ctrl+Shift+X`.
- Supported operations are checked by the verification engine against fresh local state or validated system data.
- Failed, cancelled, and halted agent outcomes are retained for diagnostics.
- Resuming a paused run requires an explicit user action; remaining steps are checked again against current permissions and emergency-stop state.

AURA intentionally does **not** give the language model unrestricted shell or filesystem access.

## Architecture

| Layer | Technology | Responsibility |
| --- | --- | --- |
| Desktop shell | Tauri 2 | Native Windows desktop runtime and typed IPC boundary. |
| Frontend | React 19, TypeScript, Tailwind CSS v4 | Chat workspace, navigation, settings, task and research interfaces, approval controls, and run recovery. |
| Agent backend | Rust | Planning orchestration, tool registry, permission enforcement, execution, cancellation, and verification. |
| Local persistence | SQLite via `rusqlite` (bundled) | Conversations, tasks, memories, permissions, authorised paths, approvals, activity, and agent-run snapshots. |
| Local inference | Ollama | Runs the selected model through a loopback-only endpoint. |
| Tests | Vitest, Testing Library, Playwright, Rust tests | Frontend, backend, and desktop workflow checks. |

The model is not the security boundary. The Rust backend is responsible for validating and enforcing the operations the model proposes.

## Milestone progress

| Milestone | Scope | Status |
| --- | --- | --- |
| M1 — Foundation | Tauri desktop shell, React UI, Rust backend, SQLite persistence, settings, and core modules. | **Complete** |
| M2 — Intelligence Core | Ollama integration, structured planning, agent orchestration, streaming, cancellation, tool execution, and approval controls. | **Complete** |
| M3 — Tools & Computer Access | Authorised-root file search, indexing, document extraction, safe file operations, Windows snapshots, and saved-run recovery UI. | **Complete** |
| M4 — Memory & Autonomy | Persistent user-controlled memory, autonomy modes, permission-aware execution, and recoverable agent workflows. | **Complete** |
| M5 — Verification & Reliability | Independent result checks, persisted terminal outcomes, safer resume checks, and reliability tests. | **Complete** |
| M6 — Release | Final security and performance hardening, full Windows runtime validation, packaging, and v1.0 release readiness. | **Pending** |

Milestone completion refers to implementation and integration in the repository. It does not mean every supported workflow has passed end-to-end testing on every Windows configuration.

## Requirements

- Windows 11
- Node.js 20 or later
- npm 10 or later
- Rust toolchain (`rustup` and `cargo`)
- Visual Studio C++ Build Tools (MSVC)
- WebView2 Runtime (normally included with Windows 11)
- [Ollama](https://ollama.com/) for local model inference

AURA does not automatically download models. Install Ollama and pull a model that fits your machine. For example:

```powershell
ollama pull qwen3:4b
ollama list
```

Model speed and first-token latency depend on the model, available RAM/VRAM, and local Ollama configuration.

## Getting started

1. Clone the repository and enter the project directory.
2. Install the JavaScript dependencies.
3. Install and start Ollama.
4. Pull a local model and confirm it appears in `ollama list`.
5. Start AURA in the Tauri desktop runtime.
6. In AURA Settings, configure the local Ollama endpoint and select the installed model.
7. Add only the directories AURA is allowed to search to its authorised-path list.
8. Start in **ASK** mode to inspect a plan before allowing execution.

```powershell
git clone https://github.com/SamRepository25/AURA-AI-Agent.git
cd AURA-AI-Agent
npm install
ollama pull qwen3:4b
npm run tauri dev
```

The usual local Ollama endpoint is `http://127.0.0.1:11434`. AURA's model manager restricts inference endpoints to loopback addresses.

> **Important:** `npm run dev` starts the browser preview, not the native Tauri desktop runtime. Agent execution and computer tools require the Windows desktop app.

## Development commands

Run these from the repository root unless noted otherwise.

| Command | Purpose |
| --- | --- |
| `npm install` | Install frontend and Tauri CLI dependencies. |
| `npm run dev` | Start the Vite browser preview. |
| `npm run tauri dev` | Build and launch the native Tauri development app. |
| `npm run typecheck` | Type-check frontend and Node/Vite TypeScript. |
| `npm test` | Run Vitest unit and component tests. |
| `npm run build` | Type-check and create the production frontend build. |
| `npm run test:e2e` | Run Playwright end-to-end tests. |
| `cargo check --manifest-path src-tauri/Cargo.toml --locked` | Check the Rust backend against the committed lockfile. |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Run Rust backend tests. |

## Project structure

```text
AURA-AI-Agent/
├── .github/
│   └── workflows/          # Frontend and Rust CI workflows
├── docs/                   # Architecture audits and milestone documentation
├── e2e/                    # Playwright end-to-end tests
├── src/
│   ├── components/         # Layout and reusable UI components
│   ├── hooks/              # Frontend state and keyboard shortcuts
│   ├── pages/              # Dashboard, chat, tasks, research, memory, tools, settings
│   ├── services/           # Typed Tauri IPC and local service integration
│   ├── types/              # Domain types and validation schemas
│   └── test/               # Vitest tests
└── src-tauri/
    ├── capabilities/       # Tauri capability permissions
    └── src/
        ├── commands/       # Tauri IPC command handlers
        ├── db/             # SQLite schema and database access
        └── modules/        # Agent, model, tools, permissions, memory, files, verification
```

## Current limitations

- AURA is still in active development; a packaged, production v1.0 release is not yet declared.
- File search only covers directories explicitly registered by the user. It is not a full-disk search.
- File content search is bounded and supports plain-text files; it is not a universal search engine for every file format.
- Document/PDF extraction is size-bounded. Extracted document text is treated as untrusted input.
- File organisation is limited to supported single-file operations within writable authorised roots and requires explicit approval.
- Detailed process and GPU telemetry are not yet implemented.
- Arbitrary shell/command execution is intentionally not available as an unrestricted agent capability.
- Automatic unattended continuation of multi-step plans is not supported; approval and resume are explicit.
- Full packaged-installer, performance, and end-to-end Windows runtime validation remain part of M6.

---

**Repository:** [SamRepository25/AURA-AI-Agent](https://github.com/SamRepository25/AURA-AI-Agent)
