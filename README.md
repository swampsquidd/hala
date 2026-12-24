# HalaBrowser `v0.1.0-alpha`

HalaBrowser is a small Windows wrapper around stock **Servo `0.9.0`**. Using plain config files, it adds launch profiles, ad-domain blocking, cookie-banner hiding, optional dark mode, and userscripts. The launcher and tools are written in Rust, nothing else needs to be installed, and it includes a built-in command to measure what the engine actually uses.

**This is a paused alpha for experiments, not a daily browser.** Don't use it for banking or other sensitive accounts.

## Honest limits

Measured on 23 December 2026 with Servo `0.9.0-e6a7c8e27`. Newer runs live in [FLOOR_PROOF.md](https://www.google.com/search?q=FLOOR_PROOF.md).

| Workload | Private RAM (pWS) | Commit | Threads |
| --- | --- | --- | --- |
| `about:blank`, baseline | 80.42 MiB | 125.68 MiB | 65 |
| `about:blank`, tuned flags | 79.14 MiB | 123.56 MiB | 66 |
| YouTube watch page | 719.89 MiB | 836.78 MiB | 128 |

* **YouTube videos won't play.** The page loads, but Servo `0.9.0` has no MSE support.
* There's no DRM/EME (Netflix and similar sites), no WebRTC calling, and no browser extensions.
* WebGL fell back to a software renderer on the test PC, and WebGL2 wasn't available.
* Canva's landing page loads, though its editor and login are untested. Google Docs hasn't been verified locally either.
* The engine logs that its sandbox isn't supported on Windows, so treat all web pages as unsandboxed.

See [ROADMAP.md](ROADMAP.md) for what's left.

## Quick start

### Release zip

1. Unzip the archive and open the folder.
2. Fetch the block list. It isn't included unless the zip was built with `--include-fetched-hosts`:
```powershell
.\hala.exe fetch-hosts

```


3. Double-click `HalaBrowser.exe`, or start it from the command line:
```powershell
.\hala.exe --profile lean
.\hala.exe --url "https://example.com/?a=1&b=2"
.\hala.exe --dry-run

```



### Cloned repo

The engine isn't stored in Git. Put the engine files in `alpha-bundle\engine\` or `HalaBrowser\dist\HalaBrowser\engine\`, or point to them with `--engine-path`.

You'll need [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
cargo build --release
.\target\release\hala.exe fetch-hosts
.\target\release\hala.exe

```

Always quote addresses that contain `&`. `--dry-run` prints the exact launch command without starting the browser, and `hala --help` lists every command.

`HalaBrowser.exe` and `hala.exe` launch the browser the same way. The only difference is how they report errors: `HalaBrowser.exe` shows a message box, while `hala.exe` prints them to the console. Both still accept the older flag style (`-Profile lean`, `-DryRun`).

## Features

| Feature | How it works | Limit |
| --- | --- | --- |
| Ad shield | Passes hosts rules to the engine | Domains only; ads served from a site's own domain still show |
| Cookie banners | CSS rules for OneTrust, Cookiebot, Quantcast, Didomi, and TrustArc | Hides the banner without answering it, which can leave some pages unscrollable |
| Dark mode | Optional CSS defaults | Best effort; contrast can be poor on some sites |
| Private session | Temporary engine storage | Data can still hit the disk while the browser runs |
| Firefox user agent | Sent to every site | Doesn't hide the engine; sites can still detect Servo |
| Userscripts | `.js` files in `userscripts\` | No extension APIs |
| Start page | Local HTML with no scripts or remote files | Edit `assets\newtab.html` |

## Settings: `config\hala.config.json`

This file must be strict JSON, with no comments or trailing commas. Restart the browser after making changes.

**Why some values are `null`:** `null` tells HalaBrowser to use the active profile's setting. If you set one of those keys yourself, your value wins in *both* profiles, and switching profiles won't change it anymore.

| Key | `compat` | `lean` | Meaning |
| --- | --- | --- | --- |
| `experimentalFeatures` | `true` | `false` | Turn on Servo's experimental web features |
| `firefoxUA` | `true` | `true` | Send a Firefox user agent |
| `ephemeral` | `true` | `true` | Use temporary storage |
| `layoutThreads` | engine default | `1` | Layout threads (1 to 64) |
| `zealousGc` | `false` | `true` | Pass `--zealous-gc` (may do nothing in release builds) |

Use `compat` for real sites and `lean` for simple pages or memory tests. Passing `--profile` on the command line overrides `profile` in the config file.

| Key | Default | Meaning |
| --- | --- | --- |
| `profile` | `"compat"` | `"compat"` or `"lean"` |
| `userAgent` | `null` | Custom user agent; replaces `firefoxUA` |
| `adShield` | `true` | Use `shield\hosts.txt` and `shield\custom-hosts.txt` |
| `hidePopups` | `true` | Use `styles\clean.css` |
| `darkMode` | `false` | Use `styles\dark.css` |
| `borderless` | `false` | Hide the native title bar |
| `windowSize` | `null` | Window size, such as `"1280x720"` |
| `proxyUri` | `""` | Proxy address (`http://` or `https://`), without a password |
| `proxyPrefKey` | `""` | Engine preference that receives `proxyUri` |
| `devtools` | `null` | Port or `IPv4:port`. Use `"127.0.0.1:9222"` so only this PC can connect |
| `useUserscripts` | `false` | Load `.js` files from `userscripts\` |
| `startPage` | `"assets/newtab.html"` | Web address, `about:blank`, `file:///` path, or a file in this folder |

**Proxy warning:** Servo `0.9.0` proxy preference names aren't verified. The proxy only applies if both proxy keys are set and the preference name is right, so check your visible IP address before relying on it.

Once `config\prefs.json` has at least one entry, it's passed straight to the engine as is. Put your own CSS in `styles\custom.css` and any custom blocked domains in `shield\custom-hosts.txt`.

## Measure it

These commands open browser windows and take a few minutes to finish. Add `--dry-run` to preview them first.

```powershell
# Cloned repo
.\target\release\hala.exe prove-floor --run-matrix
# Unzipped release
.\hala.exe prove-floor --run-matrix

```

## Build the zip

```powershell
.\hala.exe package --force

```

This rebuilds the binaries without your Windows username in them, then packs everything into `release\`.

Any edits you made in `alpha-bundle\` end up in the zip, so check `config\` for private values first.

## Working on the code

| Path | What it is |
| --- | --- |
| `crates\hala-core` | Config, launching, hosts and CSS merging, measuring, and packaging |
| `crates\hala` | `hala.exe`, the command-line tool |
| `crates\hala-browser` | `HalaBrowser.exe`, the launcher you double-click |
| `HalaBrowser\tools` | TypeScript tools for artwork and release builds (needs Node.js 22.18 or newer) |

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
npm ci
npm run typecheck
node HalaBrowser/tools/build_dist.ts --help

```

## License

`MPL-2.0` for this project's code and docs. Servo is also MPL-2.0. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
