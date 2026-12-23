# HalaBrowser Workspace Rules

Follow `HalaBrowser/docs/PRODUCTION_RULES.md` on every task. Read only the relevant section of `HalaBrowser/docs/PHASE2_PLAN.md` on demand for the active task ID.

## Project Layout
- Browser source, tools, branding, docs, and dist live inside `HalaBrowser/`.
- Unrelated root files (`index.html`, `styles.css`, `app.js`, `PLAN.md`, `MRR-PLAN.md`, `webos/`) are out of scope; do not modify or package them.
- Immutable baseline package: `HalaBrowser/dist/HalaBrowser-1.0.0-win64.zip`. Do not overwrite files inside `HalaBrowser/dist/` during experiments; use `HalaBrowser/staging/<ID>-<run>/`.

## Environment
- Windows PowerShell 5.1 (avoid PS 7-only syntax such as `??`, `?.`, or ternary `? :`).
- Engine: Servo 0.9.0 (`HalaBrowser/dist/HalaBrowser/engine/HalaEngine.exe`).
- Local tools: `git`, `node` v22.15.0, `npm`, `python` (Python 3.13); no `bun`.
- Existing Process Monitor binaries are in `SysinternalsSuite` under the parent directory (do not hardcode absolute user paths).

## OPSEC & Safety
- Never write personal names, Windows usernames, emails, API keys, or absolute local paths into repo files, scripts, logs, or manifests.
- Do not install packages, change OS/firewall/proxy/dump settings, or modify binaries/DLLs without explicit approval.
- Report CPU Private WS, CPU Private Bytes (commit), and GPU `TotalCommitted` separately; never mark a step done or passing without command output proving it.
- Keep verification read-only unless a task card explicitly authorizes staged outputs.

## Workflow
- Work one approved task ID at a time (`V01` -> `V02` -> `P01` -> ...).
- End each task with: files changed, commands run with exit codes, what passed, what did not run, and open issues.