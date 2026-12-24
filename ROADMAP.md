# Roadmap

HalaBrowser is **paused at `v0.1.0-alpha`**. This is where to pick it up.

## Check on stock Servo 0.9.0

- [x] Run the full measurement matrix and fill in [FLOOR_PROOF.md](FLOOR_PROOF.md)
- [x] Replace the C#, PowerShell, batch and Python code with Rust and TypeScript
- [ ] Canva: test login and the editor (only the landing page has been seen to load)
- [ ] Google Docs: test locally with the `compat` profile
- [ ] Graphics: find out why the test PC (Intel UHD) used the software renderer (WARP) for WebGL
- [ ] Ad shield: confirm with a DNS or packet capture that blocked domains are not contacted
- [ ] `lean`: check whether `--zealous-gc` does anything in a release build. The engine contains a message saying it needs a `debug-mozjs` build.
- [ ] Find and verify the engine's proxy preference keys

## Needs a Servo fork

Only worth starting after the checks above. A fork needs a pinned upstream commit and a small patch series.

- [ ] Load media DLLs only when a page needs them
- [ ] Start fewer threads and subsystems for an empty tab
- [ ] Study whether MSE is feasible (needed for YouTube playback)
- [ ] Targeted compatibility fixes for sites that fail above

## Before a public release

- [ ] Choose a license for the wrapper code and docs: `[CHOOSE LICENSE before public release]`
- [ ] Complete the license review for the bundled media libraries ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md))
- [ ] Add the license texts of the Rust libraries inside `hala.exe` and `HalaBrowser.exe` to the zip
- [ ] Make the zip smaller, for example by removing debug data from the media DLLs
- [ ] Sign the release, or publish its SHA-256
