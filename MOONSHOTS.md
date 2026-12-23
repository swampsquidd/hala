# Delusional / Moonshot Goals vs. Physical Stock Floor

**None of these moonshots has been reached.** They are deliberately extreme targets. The "Verified floor" column holds only figures measured on one Windows PC with stock Servo `0.9.0`. Everything else says `UNMEASURED`.

pWS means private working set: RAM used by the process alone. Commit is memory Windows has promised to it. `MB` is 1,000,000 bytes and `MiB` is 1,048,576 bytes. Ratios come from rounded MiB values, so they are approximate.

| # | Dimension | Moonshot | Verified floor | Reality / bottleneck |
|---:|---|---|---|---|
| 1 | Idle RAM (`about:blank`) | **≤ 2.00 MiB pWS / ≤ 5.00 MiB commit** (interim: 50 MB / 50 MiB pWS) | **79.14 MiB pWS / 123.56 MiB commit** (tuned) | ~39.57× over 2 MiB and ~41.49× over 2 MB. The interim bar is missed too. |
| 2 | Idle OS threads | **≤ 4** | **66** | 16.5× gap. The layout-thread flag did not bring the total down. |
| 3 | Heavy web app (YouTube watch page) | **≤ 25.00 MiB pWS, smooth playback, 0 ads** | **719.89 MiB pWS / 836.78 MiB commit / 128 threads** | ~28.8× gap. The page interface renders, but video fails: Servo `0.9.0` has no `MediaSource` (MSE). |
| 4 | Cold start (launch to first painted local frame) | **≤ 50 ms** | `UNMEASURED (run Prove-Floor.ps1 locally)` | The script records when the window appears. That is a proxy, not the first painted frame. |
| 5 | Idle background CPU | **0.0% steady state** | `UNMEASURED (run Prove-Floor.ps1 locally)` | Reported per system and per single core. |
| 6 | New-tab network requests / bytes | **0 / 0** | 0 / 0 **by design**, not measured | `assets/newtab.html` has no scripts or remote files. Confirm it offline or with a packet capture. |
| 7 | Ad and tracker domain leakage | **0 blocklist domains resolved** | `UNMEASURED` (run `Fetch-Hosts.ps1` first) | Needs a DNS or packet capture; `Prove-Floor.ps1` does not measure it. Hosts rules cannot block ads served from a site's own domain. |
| 8 | Portable zip size | **≤ 10.0 MiB** | `UNMEASURED (run Package-Alpha.ps1 locally)` | The packager prints the exact size and gap. The engine and media libraries dominate. |
| 9 | Unused media/codec DLLs loaded on `about:blank` | **0** | `UNMEASURED (run Prove-Floor.ps1 locally)` | The script lists loaded engine-folder and media DLL names. |
| 10 | Hardware GPU rendering | **100% hardware D3D11/WebRender, 0 WARP fallback** | Software fallback seen in `V01` (`Microsoft Basic Render Driver`) | WebGL used the software driver and WebGL2 was unavailable on the test PC. The cause is not known. |
| 11 | Web compatibility and media standards | **100%: Google Docs, Canva editor, MSE, DRM/EME, WebRTC, challenge widgets** | Canva landing page loads; **editor and login untested** | Google Docs is supported upstream behind the experimental flag but **unverified locally**. MSE, DRM/EME and WebRTC are missing in Servo `0.9.0`. |
| 12 | Zero-extension ergonomics | **0 extensions needed** for ad blocking, cookie banners, dark mode, user agent and userscripts | Settings for all five ship in `v0.1.0-alpha` | Scope is hosts rules, CSS and engine flags. How well each works on real sites is not measured. |

## Why stock Servo stops here

An idle browser engine is already running: a JavaScript runtime, the WebRender graphics pipeline, worker threads, networking and media libraries all start before a page needs them. The flags in this project trim around that baseline. They do not remove it.

Going much lower means changing the engine itself, for example starting fewer subsystems for an empty tab or loading media libraries only when needed. That is Rust fork work, listed in [ROADMAP.md](ROADMAP.md). Nobody has shown that a fork could reach 2 MiB.

## Prove it yourself

| Where | Command |
|---|---|
| Cloned repo | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Prove-Floor.ps1 -RunMatrix` |
| Unzipped release | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\Prove-Floor.ps1 -RunMatrix` |

This covers rows 1, 2, 4 (proxy), 5 and 9. Add `-HeavyUrl "<address>"` for row 3. Results and method are in [FLOOR_PROOF.md](FLOOR_PROOF.md).
