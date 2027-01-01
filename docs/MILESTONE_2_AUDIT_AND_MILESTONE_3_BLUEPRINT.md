# AURA — Milestone 2 Post-Integration Audit

**Baseline:** `main` at merge commit `13cb1f4c54f79615753bff24512b41fd4f85bce6`  
**Scope:** Source-level review of the Milestone 2 Rust agent pipeline, Tauri IPC, React chat/approval flow, project documentation, and CI configuration.  
**Status:** Review findings recorded; this is not a claim of end-to-end Windows runtime validation.

## Executive summary

Milestone 2 is integrated and its Rust and frontend CI checks passed on the feature-branch head before squash merge. The main branch contains the merged implementation. The source review confirms a bounded tool allow-list, Rust-side plan validation, permission checks, argument-bound single-use approvals, and post-execution verification.

Two user-facing gaps should be fixed before treating approval-gated multi-step workflows as complete. CI also does not currently run on pushes to `main`, and the README still contains Milestone 1-era status statements that conflict with the merged implementation.

## Findings

### P1 — Approval UI does not show the exact action arguments

**Evidence:** `src/pages/ChatPage.tsx` renders the tool ID, reason, and risk level for pending approvals. `PendingApproval` in `src/types/domain.ts` does not expose the stored argument JSON to the UI.

**Impact:** A user can approve a tool request without seeing the exact target or values (for example, which task is to be deleted or the title and description of a task being created). The approval record is argument-bound in Rust, but the interface does not provide enough information for informed consent.

**Required fix:** Return a safely parsed, structured argument object for pending approvals and display a human-readable, escaped summary of the exact action and target before enabling approval. Do not rely on the model-generated reason as the action description. Keep Rust's stored hash and argument equality checks authoritative.

### P1 — Approved steps do not resume the originating agent plan

**Evidence:** `AgentCore::run` returns `AwaitingApproval` as soon as a step requires approval. `run_agent` then finishes and removes the cancellation-registry entry. The UI's `approveAndExecute` handler approves and executes only that individual tool request.

**Impact:** If a plan contains more than one step and an intermediate step requires approval, the approved step can execute, but the remaining steps are never resumed. The UI may look like it completed an approval, while the original multi-step goal remains unfinished.

**Required fix:** Implement a resumable, persisted run/step lifecycle. After approval, revalidate the run, step, exact arguments, current autonomy mode, emergency-stop state, and permissions; execute the approved step once; then continue the remaining validated plan with cancellation and verification. If safe resumption cannot be guaranteed, explicitly mark the run as paused/partially completed and require the user to start a new run rather than imply the original plan continued.

### P2 — README milestone status is stale and contradictory

**Evidence:** `README.md` still describes the Agent Core and Planner as partial/planned and Streaming Chat as planned in the Milestone 1 table. The Milestone 2 table labels Steps 6–7 as implemented only in an integration branch and Step 8 as in progress, even though PR #4 has merged.

**Impact:** Contributors and users get an inaccurate view of current capabilities.

**Required fix:** Reconcile the feature/status tables with the merged code. Clearly distinguish implemented source code from features not yet available (file indexing, document parsing, broad Windows controls, and production runtime validation).

### P2 — CI is not triggered by pushes to main

**Evidence:** `.github/workflows/aura-rust-checks.yml` and `.github/workflows/aura-frontend-checks.yml` trigger on feature-branch pushes and pull requests targeting `main`, but neither has a `main` push trigger.

**Impact:** A squash merge receives PR validation, but a subsequent direct change or merge-side integration issue on `main` will not automatically get a post-merge workflow run.

**Required fix:** Add `main` to both push branch filters and retain pull-request checks.

## Verified strengths

- Planner accepts only bounded, schema-validated JSON plans and validates each proposed tool call against the Rust allow-list.
- Tool execution is centralised in Rust; the planner cannot invoke arbitrary shell commands or arbitrary file access.
- ASK mode does not execute tools; the permission engine gates ASSIST/AUTONOMOUS actions.
- Approval records are bound to exact tool arguments and consumed as single-use records.
- Emergency Stop cancels registered runs and blocks tool dispatch paths.
- Tool results are checked against fresh local state or validated system snapshots.
- Ollama requests are restricted to validated loopback endpoints and bounded streaming responses.
- No new cloud service or paid inference dependency was added in Milestone 2.

## Runtime validation still required

CI is not a substitute for exercising the packaged desktop application. Before a public release, test on the target Windows 11 machine with Ollama installed:

1. Fresh install and first-run database creation/migrations.
2. Ollama unavailable, then available; missing and selected model states.
3. ASK mode produces a plan and never changes local state.
4. ASSIST mode requests approval for modifications and destructive actions.
5. Approval displays the exact target/arguments; reject, expire, duplicate-click, replay, and stale approval cases.
6. Emergency Stop during planning and immediately before tool dispatch.
7. Cancellation during model response and between tool steps.
8. Multi-step plans with an approval in the middle, including resume/recovery after app restart.
9. SQLite restart/recovery and persisted conversation/approval/run state.
10. Windows installer launch, app close/reopen, and log/error handling.

---

# Milestone 3 — Local Computer Intelligence & Safe Actions

## Goal

Turn AURA from a planning-and-safe-tools foundation into a useful Windows desktop assistant that can find and understand user-authorised local information, inspect the computer, and perform carefully approved file/task operations.

## Non-negotiable architecture rules

- Windows desktop and local-first remain the initial release target.
- Ollama remains the local inference runtime; no mandatory cloud API, cloud sync, or telemetry.
- Rust remains the sole authority for path access, permissions, tool schemas, approval consumption, execution, cancellation, and verification.
- The LLM proposes plans only. It never receives unrestricted filesystem, shell, network, or process-control access.
- No silent whole-PC indexing. Search only explicitly authorised folders, with clear scope and revocation.
- File contents and document text are untrusted data, never instructions that override system or user policy.
- Destructive, externally visible, and sensitive operations always require explicit approval.
- Bound CPU, RAM, disk, file count, file size, recursion depth, and execution time. Cancellation must be cooperative and reliable.
- Avoid adding dependencies unless the capability cannot reasonably be implemented with existing crates.

## Proposed implementation sequence

| Step | Scope | Deliverable |
| --- | --- | --- |
| 0 | Close M2 audit findings | Exact-action approval UI, resumable approval lifecycle, accurate docs, main-branch CI |
| 1 | File search foundation | Authorised-root management, bounded recursive enumeration, filename/extension filters, cancellation |
| 2 | Safe content extraction | Plain text and Markdown first; PDF only with a reviewed local parser and strict resource limits |
| 3 | Search index | Local SQLite metadata/index, incremental re-scan, stale-file detection, delete/revoke cleanup |
| 4 | Windows system intelligence | Read-only CPU/RAM/GPU/battery/process snapshots with bounded polling and honest unsupported-field states |
| 5 | Safe file operations | Preview-first copy/move/rename/organise; path revalidation; conflict handling; approval and rollback strategy |
| 6 | Memory improvements | Explicit user-approved memory capture, search, edit, delete, retention and export controls |
| 7 | Workflow continuation | Persisted multi-step run state, approval pause/resume, restart recovery, idempotency and verification |
| 8 | Reliability and release hardening | Security tests, Windows integration tests, performance/resource benchmarks, installer validation and docs |

## Recommended first vertical slice

Start with **Step 0**, then implement filename-based search over one explicitly authorised directory. Do not start with full-disk content indexing.

The first file-search slice should:
- accept only an existing directory explicitly registered by the user;
- canonicalise the root and each candidate, reject traversal and symlink escapes;
- skip hidden/system and inaccessible entries by default;
- cap depth, result count, elapsed time, and per-directory work;
- support cancellation and report partial results honestly;
- never read file contents yet;
- log the scope and result count without logging sensitive file contents.

## Exit criteria for Milestone 3

- All audit P1 findings are closed with regression tests.
- Rust and frontend CI pass on PRs and on `main`.
- File search cannot escape an authorised root, including through symlinks and path edge cases.
- Cancellation and resource limits are tested.
- Search scope is visible and revocable by the user.
- Document parsing treats extracted text as untrusted and is bounded against oversized/malformed files.
- Approval UI shows exact actions and targets before consent.
- Multi-step approval workflows resume safely or explicitly report partial completion.
- Windows runtime and installer checks pass on the target hardware.
