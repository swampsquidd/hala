# HalaBrowser Workspace Rules

Follow `HalaBrowser/docs/PRODUCTION_RULES.md` on every task. Read only the relevant section of `HalaBrowser/docs/PHASE2_PLAN.md` on demand for the active task ID.

## Project Layout
- Rust workspace in `crates/`: `hala-core` (shared code), `hala` (`hala.exe`, console) and `hala-browser` (`HalaBrowser.exe`, no console).
- `alpha-bundle/` holds the config, styles, shield and start page that ship in the zip.
- Branding, docs, TypeScript tools, captures and dist live inside `HalaBrowser/`.
- Unrelated root files (`index.html`, `styles.css`, `app.js`, `PLAN.md`, `MRR-PLAN.md`, `webos/`) are out of scope; do not modify or package them.
- Immutable baseline package: `HalaBrowser/dist/HalaBrowser-1.0.0-win64.zip`. Do not overwrite files inside `HalaBrowser/dist/` during experiments; use `HalaBrowser/staging/<ID>-<run>/`.

## Environment
- Rust stable (edition 2024, MSVC). Check with `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
- TypeScript tools run directly: `node HalaBrowser/tools/<name>.ts --help`. Check with `npm run typecheck`. Use erasable syntax only and never commit emitted `.js`.
- Do not add C#, PowerShell, batch or Python files. For shell commands, use Windows PowerShell 5.1 syntax.
- Publish only binaries built by `hala package`: a plain `cargo build` puts the local user folder into them.
- Engine: Servo 0.9.0 (`HalaBrowser/dist/HalaBrowser/engine/HalaEngine.exe`).
- Local tools: `git`, `cargo`, `node` 22.18 or newer, `npm`; no `bun`.
- Existing Process Monitor binaries are in `SysinternalsSuite` under the parent directory (do not hardcode absolute user paths).

## OPSEC & Safety
- Never write personal names, Windows usernames, emails, API keys, or absolute local paths into repo files, scripts, logs, or manifests.
- Do not install packages, change OS/firewall/proxy/dump settings, or modify binaries/DLLs without explicit approval.
- Report CPU Private WS, CPU Private Bytes (commit), and GPU `TotalCommitted` separately; never mark a step done or passing without command output proving it.
- Keep verification read-only unless a task card explicitly authorizes staged outputs.

## Workflow
- Work one approved task ID at a time (`V01` -> `V02` -> `P01` -> ...).
- End each task with: files changed, commands run with exit codes, what passed, what did not run, and open issues.