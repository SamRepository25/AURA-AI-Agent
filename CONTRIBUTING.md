# Contributing to AURA

Thanks for your interest in contributing. Bug reports, documentation improvements, thoughtful feature proposals, and code contributions are welcome.

## Before You Start

- Read the [README](README.md) to understand AURA's goals, architecture, and current limitations.
- Check existing issues and pull requests before starting substantial work.
- For major changes, open an issue or discussion first to align on the approach.
- Keep changes focused and explain the problem they solve.

## Development Setup

AURA is a Windows-first, local-first desktop application built with Tauri, React, TypeScript, and Rust. Follow the setup instructions in the README, including the required Rust, Node.js, Tauri, and Ollama components.

## Quality Checks

Before submitting a pull request, run the relevant checks:

```bash
npm ci
npm run typecheck
npm test
npm run build
```

For Rust changes, also run:

```bash
cd src-tauri
cargo fmt --check
cargo test
cargo check --locked
```

If a check cannot be run in your environment, state that clearly in the pull request.

## Security and Privacy Expectations

AURA is intended to operate locally and keep the user in control. Contributions must preserve these principles:

- Do not introduce cloud inference, telemetry, or external data transfer without explicit project discussion and approval.
- Keep filesystem and system access constrained to authorized operations and approved locations.
- Never give the language model unrestricted shell, filesystem, or process access.
- Preserve permission checks, approval gates, emergency-stop behavior, and action verification.
- Destructive, external, or sensitive actions must not silently bypass user approval.
- Do not log secrets, private file contents, or unnecessary personal data.
- Add or update tests for security-sensitive behavior.

Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md), not in public issues.

## Pull Requests

- Use a clear, descriptive title.
- Explain the motivation, implementation, and user-visible impact.
- Link related issues where applicable.
- Include tests and relevant screenshots or logs for UI changes.
- Document known limitations and follow-up work.
- Keep unrelated formatting or refactoring out of focused changes.

By submitting a contribution, you agree that it is provided under the project's [Apache License 2.0](LICENSE), unless a separate written agreement says otherwise.
