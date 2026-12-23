# HalaBrowser v0.1.0-alpha

Small Windows wrapper around stock Servo 0.9.0. Adds launch profiles, hosts-based ad blocking, cookie-banner hiding, optional dark mode, and plain userscripts through config and CSS files. There's also a script that measures what Servo actually uses on Windows instead of guessing.

This is a paused alpha for experiments, not a daily driver. Don't use it for banking or sensitive accounts.

## Current limits

Measured 2026-12-23 on Windows 10.0.26300.0 (`Servo 0.9.0-e6a7c8e27`, 15 s warmup, 5 s sampling window, median values):

| Workload | Private RAM (pWS) | Commit | GPU committed | Threads |
|---|---:|---:|---:|---:|
| `about:blank`, baseline | 78.46 MiB | 121.67 MiB | 38.05 MiB | 67 |
| `about:blank`, lean | 78.63 MiB | 121.85 MiB | 38.05 MiB | 65 |
| `about:blank`, compat | 78.63 MiB | 123.77 MiB | 38.07 MiB | 67 |
| `newtab.html`, lean | 92.84 MiB | 176.12 MiB | 80.35 MiB | 66 |
| YouTube watch page | 754.15 MiB | 870.01 MiB | 142.74 MiB | 91 |

Private RAM, commit, and GPU memory are separate counters, don't add them together.

- The 2 MB idle target is a moonshot and nowhere near hit: `lean` sits about 41× over it (`41.22×` vs 2 MB, `39.31×` vs 2 MiB).
- YouTube shows the page and throws JS errors, but won't play video. Servo 0.9.0 has no MSE.
- No DRM/EME (Netflix etc.), no WebRTC calling, and no browser extensions.
- WebGL fell back to a software renderer on the test PC, and WebGL2 wasn't available.
- Canva's landing page loads; login and the editor are untested. Google Docs hasn't been checked locally.
- Servo prints a message saying its sandbox isn't supported on Windows. Treat pages as unsandboxed.

Goals, proof output, and leftover tasks are in `MOONSHOTS.md`, `FLOOR_PROOF.md`, and `ROADMAP.md`.

## Quick start

### Release zip

1. Unzip it and open the folder.
2. Fetch the block list (it's only bundled if the zip was built with `-IncludeFetchedHosts`):

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\shield\Fetch-Hosts.ps1
```

3. Double-click `HalaBrowser.bat`, or run it from PowerShell:

```powershell
.\HalaBrowser.bat -Profile lean
.\HalaBrowser.bat -Url "[https://example.com/?a=1&b=2](https://example.com/?a=1&b=2)"
.\HalaBrowser.bat -DryRun
```

### Cloned repo

The engine isn't in git. Put the engine files in `alpha-bundle\engine\` or `HalaBrowser\dist\HalaBrowser\engine\`, or pass `-EnginePath`.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\alpha-bundle\shield\Fetch-Hosts.ps1
.\alpha-bundle\HalaBrowser.bat
```

Quote any URL containing `&`. `-DryRun` prints the exact launch command without starting Servo.

## Features

| Feature | How it works | Limit |
|---|---|---|
| Ad shield | Hosts rules passed to the engine | Domains only; first-party ads stay |
| Cookie banners | CSS for OneTrust, Cookiebot, Quantcast, Didomi, and TrustArc | Just hides the banner, doesn't answer it. Some pages stay locked from scrolling |
| Dark mode | Optional default CSS | Best effort; contrast gets rough on some sites |
| Private session | Temporary engine storage | Can still touch disk while running |
| Firefox UA | Sent on every request | Not a real disguise; sites can still tell it's Servo |
| Userscripts | `.js` files in `userscripts\` | No extension APIs |
| Start page | Local HTML, no scripts or remote files | Edit `assets\newtab.html` |

## Config (`config\hala.config.json`)

Must be strict JSON (no comments, no trailing commas). Restart after editing.

If a key below is `null`, it falls back to the active profile. Setting an explicit value overrides both profiles, so switching profiles won't change that setting anymore.

| Key | `compat` | `lean` | What it does |
|---|---|---|---|
| `experimentalFeatures` | `true` | `false` | Turns on Servo's experimental web features |
| `firefoxUA` | `true` | `true` | Sends a Firefox user agent |
| `ephemeral` | `true` | `true` | Uses temporary storage |
| `layoutThreads` | engine default | `1` | Layout thread count, 1–64 |
| `zealousGc` | `false` | `true` | Passes `--zealous-gc` (did nothing to RAM on this release build) |

Use `compat` for normal browsing and `lean` for basic pages or memory checks. Passing `-Profile` overrides `profile` in the file.

| Key | Default | What it does |
|---|---|---|
| `profile` | `"compat"` | `"compat"` or `"lean"` |
| `userAgent` | `null` | Custom user agent; replaces `firefoxUA` |
| `adShield` | `true` | Load `shield\hosts.txt` and `shield\custom-hosts.txt` |
| `hidePopups` | `true` | Load `styles\clean.css` |
| `darkMode` | `false` | Load `styles\dark.css` |
| `borderless` | `false` | Hide the native title bar |
| `windowSize` | `null` | Example: `"1280x720"` |
| `proxyUri` | `""` | `http://` or `https://` proxy without a password |
| `proxyPrefKey` | `""` | Engine pref name that receives `proxyUri` |
| `devtools` | `null` | Port or `IPv4:port`. Use `"127.0.0.1:9222"` for local only |
| `useUserscripts` | `false` | Load `.js` files from `userscripts\` |
| `startPage` | `"assets/newtab.html"` | URL, `about:blank`, `file:///` URL, or relative file path |

Servo 0.9.0 proxy pref names aren't verified. The proxy only applies if both proxy keys are set and the pref name is right—check your visible IP before trusting it.

`config\prefs.json` gets passed straight to the engine once it has at least one entry. Custom CSS goes in `styles\custom.css`, extra blocked domains go in `shield\custom-hosts.txt`.

## Measure it

Opens browser windows and takes a couple minutes. Add `-DryRun` to preview.

```powershell
# Cloned repo
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Prove-Floor.ps1 -RunMatrix

# Unzipped release
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\Prove-Floor.ps1 -RunMatrix
```

## Build the zip

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Package-Alpha.ps1 -Force
```

Whatever is in `alpha-bundle\` gets packed into the zip, so check `config\` for anything private first.

## License

MPL-2.0 — same license as Servo (`HalaBrowser/src/LICENSE-MPL-2.0.txt`). Bundled third-party DLLs and notices are in `THIRD_PARTY_NOTICES.md`.
