# Third-party notices

HalaBrowser is an independent project. It is not affiliated with or endorsed by the Servo project or any other project named here.

## Servo 0.9.0

- License: Mozilla Public License 2.0 — <https://github.com/servo/servo/blob/master/LICENSE>
- Release and source code (released 2026-12-11): <https://github.com/servo/servo/releases/tag/v0.9.0>

`engine\HalaEngine.exe` is Servo's `servoshell.exe`, renamed. Its program code was not changed. These parts were replaced: the icons, the Windows version information, and the branding and new-tab files in `engine\resources\`. The scripts that do this are in `HalaBrowser/tools/` in the repository.

Before you publish or rely on a build:

- Run `HalaEngine.exe --version` and confirm that it reports `0.9.0`.
- Keep every license file that comes with the engine. The release zip has the MPL-2.0 text in `licenses\`. The engine's own list is at `servo:license` in the browser.

## Libraries bundled with the engine

The engine folder also contains libraries under their own licenses, including GStreamer, FFmpeg, OpenSSL and ANGLE. See `licenses\THIRD-PARTY-NOTICES.txt` in the release zip.

**Not yet reviewed:** the exact license terms of the bundled FFmpeg and GStreamer builds. Check them before you publish binaries.

## StevenBlack/hosts (optional download)

- MIT License — Copyright © 2026 Steven Black
- List: <https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts>

The list is not stored in the repository. `shield\Fetch-Hosts.ps1` downloads it, and a zip contains it only if it was built with `-IncludeFetchedHosts`. It combines lists from other authors, and **those lists carry their own licenses**. Check them before you redistribute the file.

## HalaBrowser wrapper code and documentation

`[CHOOSE LICENSE before public release]`

No license has been chosen, so no permission to reuse this project's own scripts, styles or documents is given yet.
