# Hala Browser 1.0

Hala Browser is a standalone, double-clickable web browser for Windows 10/11 (x64)
built around the **Servo** browser engine. Everything the user needs is in
`dist\HalaBrowser\` and in the portable archive `dist\HalaBrowser-1.0.0-win64.zip`.

> Servo is an independent, experimental engine (not Chromium, not Firefox).
> Hala Browser cannot run every site Chrome can. See the honest compatibility
> notes in `src\README.txt` (shipped as `README.txt` in the distribution).

## Where things are

| Path | What it is |
| --- | --- |
| `dist\HalaBrowser\HalaBrowser.exe` | The launcher you double-click (Rust, x64, about 550 KB; the copy in the shipped 1.0 build is the older C# one) |
| `dist\HalaBrowser\engine\HalaEngine.exe` | Official Servo 0.9.0 `servoshell.exe`, renamed and resource-patched (engine code unmodified) |
| `dist\HalaBrowser\engine\*.dll`, `resources\` | Official Servo 0.9.0 Windows runtime, with Hala branding resources |
| `dist\HalaBrowser\README.txt` | User manual + honest compatibility notes |
| `dist\HalaBrowser\THIRD-PARTY-NOTICES.txt`, `LICENSE-MPL-2.0.txt` | Credits and Servo's MPL-2.0 licence |
| `dist\HalaBrowser-1.0.0-win64.zip` | Portable ZIP of the folder above (extract anywhere, run `HalaBrowser.exe`) |
| `dist\build-info.json` | Build timestamp, engine version line, SHA-256 hashes, distribution stats |
| `src\` | New Tab page and documents. The launcher source is in `..\crates\hala-browser` |
| `branding\` | Logo master (`brand-mark.svg`), rendered PNGs, `hala.ico`, icons |
| `tools\` | Build scripts (`build_dist.ts`, `patch_engine.ts`, `make_assets.ts`, `preview_newtab.ts`) |

A shortcut named **Hala Browser** was also placed on the Desktop
(`%USERPROFILE%\Desktop\Hala Browser.lnk`, OneDrive-redirected on this machine)
pointing at `dist\HalaBrowser\HalaBrowser.exe`.

## Engine source

The engine is the official **Servo 0.9.0 Windows x86_64 nightly build**
(`servoshell.exe --version` -> `Version: Servo 0.9.0-e6a7c8e27`), taken from
the official Servo download page (servo.org/download, nightly ZIP for Windows).
SHA-256 of the downloaded archive:

```
81EF2C3D2ABC9D6C74FAA9A43A37AAFB29D748B368466D2DD2E0B1394B0C5651
```

`tools\build_dist.ts --bundle <dir>` accepts an extracted copy of that archive.
The original bundle is not kept in this repository; re-download it from
servo.org/download if you need to rebuild.

## What the build does

`node tools\build_dist.ts` (Node.js 22.18+ after `npm ci`, and Rust; run on Windows).
It refuses to replace an earlier build unless you add `--force`:

1. Copies the official Servo runtime to `dist\HalaBrowser\engine\` and renames
   `servoshell.exe` to `HalaEngine.exe`.
2. Patches the engine binary's *resources only*:
   - the embedded 64x64 PNG window icon (`resources/servo_64.png`, compiled into
     the binary at file offset `0x4c5c1a0`, 1144 bytes) is swapped in place,
     byte-for-byte, for a 16-colour PNG of the Hala mark padded to 1144 bytes
     with a `tEXt` chunk;
   - the Win32 icon group and RT_ICON 1..7 are replaced with `branding\hala.ico`
     (16, 24, 32, 48, 64, 128, 256 px) with the `resedit` package;
   - the RT_VERSION resource is rebuilt (FileDescription/ProductName
     "Hala Browser", OriginalFilename `HalaEngine.exe`, FileVersion 0.9.0.0,
     ProductVersion "1.0.0 (Servo 0.9.0)", Servo MPL copyright note) and read
     back to verify it.
   No engine code or data sections are touched other than that embedded PNG.
3. Replaces bundled branding resources: `servo.ico` -> Hala icon, `servo_64.png`,
   `servo_1024.png`, `servo.svg` -> Hala mark; replaces the stock new-tab page in
   `resources\resource_protocol\` with the Hala New Tab page (`newtab.html`,
   `newtab.css`, `hala-logo.png`, `hala-32.png`, `search-icon*.png`) and removes
   the two Servo new-tab SVG files that are no longer referenced.
4. Builds `HalaBrowser.exe` from `..\crates\hala-browser` with Cargo, without this
   computer's folder names in it.
5. Converts the documents to UTF-8 with BOM + CRLF (so Notepad renders every
   character correctly) and copies them into the distribution.
6. Verifies metadata: runs `HalaEngine.exe --version`, reads both executables'
   version resources, checks icon resources exist.
7. Writes `dist\build-info.json` and, unless `--no-zip`, a portable ZIP.

### Launcher behaviour in this folder layout

- Starts `engine\HalaEngine.exe` with the working directory set to `engine\`.
- Passes `--config-dir %LOCALAPPDATA%\HalaBrowser\Profile` (stable profile that
  survives moving the app folder) unless the caller supplied a `--config-dir`
  argument of their own, which is then forwarded untouched.
- Adds `--window-size=WxH` when none was given: 86% of the screen size in both
  directions, capped at 1360x880, floor 800x600.
- Appends `servo:newtab` when the caller supplied no URL/file argument; all
  user arguments are forwarded and quoted with CommandLineToArgvW rules, so
  `HalaBrowser.exe https://example.com`, `HalaBrowser.exe file.html` and engine
  flags such as `--enable-experimental-web-platform-features` or `--user-agent`
  work.
- Waits up to 25 seconds for the engine's first window; if Windows cascaded
  it partly off-screen or made it larger than the monitor's work area, it is
  centred/moved back inside the work area with `SetWindowPos`.
- Then exits, so it uses no memory while you browse. Shows a message box if the
  engine is missing or cannot start.

### New Tab page (`src\newtab\`)

- Loaded from `servo:newtab` (`resources\resource_protocol\newtab.html`).
- Title "New Tab — Hala Browser", favicon `resource:///hala-32.png`.
- Light/dark via `prefers-color-scheme` (follows the Windows app theme), soft
  radial-gradient glows, Hala logo, search pill posting to
  `https://html.duckduckgo.com/html/?q=...` (same engine as the address bar
  search, so both give identical result pages), eight quick-link tiles, footer.
- Written with flexbox and margins only, external CSS only, no filters or
  backdrop-filter required for layout; verified in Servo at 1280x790 (light)
  and 1174x660 (compact) in headless WebDriver and at 1174x660 headed in dark
  mode.

## Verification summary (20 Dec 2026)

- Launcher: builds clean; PE x64 GUI subsystem; version resource readable via
  `(Get-Item HalaBrowser.exe).VersionInfo`; Explorer-associated icon renders the
  Hala mark; same for `HalaEngine.exe`.
- Headed launch of `dist\HalaBrowser\HalaBrowser.exe` on a 1366x768 desktop:
  window title "New Tab — Hala Browser", Hala icon in title bar, taskbar and tab
  strip, dark-mode New Tab rendered, toolbar shows `servo:newtab`, window moved
  by the launcher from cascaded `(130,130)/(182,182)` positions to `(88,34)`
  fully on-screen.
- URL argument: `HalaBrowser.exe https://example.com` opens Example Domain.
- Two instances launched simultaneously with the same profile both open fine.
- New Tab search: typing `servo browser engine` + Enter in the New Tab search
  box navigates to `https://html.duckduckgo.com/html/?q=servo+browser+engine`
  and renders results (headless WebDriver keyboard test).
- ZIP: 127 entries, CRC test passes, SHA-256 of launcher and engine inside the
  ZIP match `dist\build-info.json`.
- Site compatibility: 50+ sites checked headlessly with WebDriver (default
  flags, experimental flags, and a Chrome user-agent subset); results are
  summarised honestly in `src\README.txt`. Highlights: Wikipedia, Reddit,
  Instagram, Discord, Facebook, LinkedIn/X/Claude sign-in pages, Booking.com,
  Internet Archive, BBC News, Hacker News, Twitch, Steam, PayPal, Bing,
  DuckDuckGo and Google home/Maps render; YouTube's feed, Netflix playback,
  Gmail/Docs, Airbnb, NYTimes, Canva, TikTok, Stack Overflow (default UA) and
  Google Drive do not work properly. Chrome parity is not achievable with
  Servo and is not claimed.

## Rebuilding

```powershell
# from the HalaBrowser folder
node tools\build_dist.ts --bundle "C:\path\to\extracted\servo-nightly\servo"
```

`--no-zip` skips the archive. The Desktop shortcut is not created by the build
script; recreate it manually if the distribution folder moves.
