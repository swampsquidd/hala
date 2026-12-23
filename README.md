# HalaBrowser `v0.1.0-alpha`

A small Windows wrapper around stock **Servo `0.9.0`**. It adds launch profiles, ad-domain blocking, cookie-banner hiding, optional dark mode and userscripts through plain config files. It also ships a script that measures what the engine really uses.

**This is a paused alpha for experiments, not a daily browser.** Don't use it for banking or other sensitive accounts.

## Honest limits

| Workload | Private RAM (pWS) | Commit | Threads |
|---|---:|---:|---:|
| `about:blank`, baseline | 80.42 MiB | 125.68 MiB | 65 |
| `about:blank`, tuned flags | 79.14 MiB | 123.56 MiB | 66 |
| YouTube watch page | 719.89 MiB | 836.78 MiB | 128 |

- The 2 MB idle goal is a moonshot and is **not** met: the tuned result is about 41× over it.
- **YouTube videos do not play.** The page shows, but Servo `0.9.0` has no MSE.
- There is no DRM/EME (Netflix and similar), no WebRTC calling and no browser extensions.
- WebGL used a software renderer on the test PC, and WebGL2 was unavailable.
- Canva's landing page loads; its editor and login are untested. Google Docs is unverified locally.
- The engine contains a message saying that its sandbox is not supported on Windows. Treat web pages as unsandboxed.

See [MOONSHOTS.md](MOONSHOTS.md) for all goals, [FLOOR_PROOF.md](FLOOR_PROOF.md) for the evidence and [ROADMAP.md](ROADMAP.md) for what is left.

## Quick start

### Release zip

1. Unzip it and open the folder.
2. Get the block list. It isn't included unless the zip was built with `-IncludeFetchedHosts`:

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\shield\Fetch-Hosts.ps1
   ```

3. Double-click `HalaBrowser.bat`, or run:

   ```powershell
   .\HalaBrowser.bat -Profile lean
   .\HalaBrowser.bat -Url "https://example.com/?a=1&b=2"
   .\HalaBrowser.bat -DryRun
   ```

### Cloned repo

The engine is not in Git. Put the engine files in `alpha-bundle\engine\` or `HalaBrowser\dist\HalaBrowser\engine\`, or pass `-EnginePath`.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\alpha-bundle\shield\Fetch-Hosts.ps1
.\alpha-bundle\HalaBrowser.bat
```

Always quote addresses that contain `&`. `-DryRun` prints the exact command without starting anything.

## Features

| Feature | How it works | Limit |
|---|---|---|
| Ad shield | Hosts rules passed to the engine | Domains only; ads from a site's own domain stay |
| Cookie banners | CSS for OneTrust, Cookiebot, Quantcast, Didomi and TrustArc | Hides the banner; doesn't answer it. Some pages may stay unscrollable |
| Dark mode | Optional CSS defaults | Best effort; contrast can be poor on some sites |
| Private session | Temporary engine storage | Data can still touch the disk while the browser runs |
| Firefox user agent | Sent to every site | It isn't a disguise: sites can still detect Servo |
| Userscripts | `.js` files in `userscripts\` | No extension APIs |
| Start page | Local HTML without scripts or remote files | Edit `assets\newtab.html` |

## Settings: `config\hala.config.json`

The file must be strict JSON: no comments and no trailing commas. Restart the browser after a change.

**Why some values are `null`:** `null` means "use the profile's value". If you set one of those keys, your value wins in *both* profiles, and switching profiles no longer changes it.

| Key | `compat` | `lean` | Meaning |
|---|---|---|---|
| `experimentalFeatures` | `true` | `false` | Turn on Servo's experimental web features |
| `firefoxUA` | `true` | `true` | Send a Firefox user agent |
| `ephemeral` | `true` | `true` | Use temporary storage |
| `layoutThreads` | engine default | `1` | Layout threads, 1–64 |
| `zealousGc` | `false` | `true` | Pass `--zealous-gc`. It may do nothing in release builds |

Use `compat` for real sites. Use `lean` for simple pages and memory tests. `-Profile` on the command line overrides `profile` in the file.

| Key | Default | Meaning |
|---|---|---|
| `profile` | `"compat"` | `"compat"` or `"lean"` |
| `userAgent` | `null` | Your own user agent; replaces `firefoxUA` |
| `adShield` | `true` | Use `shield\hosts.txt` and `shield\custom-hosts.txt` |
| `hidePopups` | `true` | Use `styles\clean.css` |
| `darkMode` | `false` | Use `styles\dark.css` |
| `borderless` | `false` | Hide the native title bar |
| `windowSize` | `null` | For example `"1280x720"` |
| `proxyUri` | `""` | Proxy address, `http://` or `https://`, without a password |
| `proxyPrefKey` | `""` | Engine preference that receives `proxyUri` |
| `devtools` | `null` | Port or `IPv4:port`. Use `"127.0.0.1:9222"` so only this PC can connect |
| `useUserscripts` | `false` | Load `.js` files from `userscripts\` |
| `startPage` | `"assets/newtab.html"` | Web address, `about:blank`, `file:///` address or a file in this folder |

**Proxy warning:** Servo `0.9.0` proxy preference names are unverified. The proxy is used only if both proxy keys are set and the name is right. Check your visible IP address before you rely on it.

`config\prefs.json` is passed to the engine as is once it has at least one entry. Your own CSS goes in `styles\custom.css`, and your own blocked domains go in `shield\custom-hosts.txt`.

## Measure it

These open browser windows and take a few minutes. Add `-DryRun` to preview.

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

Your edits in `alpha-bundle\` go into the zip, so check `config\` for private values first.

## License

`[CHOOSE LICENSE before public release]` for this project's own code and docs. Servo is MPL-2.0. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
