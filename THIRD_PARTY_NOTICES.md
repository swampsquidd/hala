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

The list is not stored in the repository. `hala fetch-hosts` downloads it, and a zip contains it only if it was built with `--include-fetched-hosts`. It combines lists from other authors, and **those lists carry their own licenses**. Check them before you redistribute the file.

## HalaBrowser wrapper code and documentation

`MPL-2.0`

This project's own source code, styles and documents are licensed under the Mozilla Public License 2.0 (see LICENSE).

## Rust crates (Cargo.lock)

External crates resolved for `x86_64-pc-windows-msvc` (includes build-time dependencies). All use permissive licenses; full copyright notices and license texts belong to their respective authors.

- anyhow 1.0.105 - MIT OR Apache-2.0
- base64 0.23.1 - MIT OR Apache-2.0
- base64ct 1.8.3 - Apache-2.0 OR MIT
- block-buffer 0.12.3 - MIT OR Apache-2.0
- bytes 1.12.2 - MIT
- cfg-if 1.0.5 - MIT OR Apache-2.0
- constant_time_eq 0.6.2 - CC0-1.0 OR MIT-0 OR Apache-2.0
- const-oid 0.10.3 - Apache-2.0 OR MIT
- cpufeatures 0.3.2 - MIT OR Apache-2.0
- crc32fast 1.5.6 - MIT OR Apache-2.0
- crypto-common 0.2.2 - MIT OR Apache-2.0
- der 0.8.3 - Apache-2.0 OR MIT
- digest 0.11.3 - MIT OR Apache-2.0
- equivalent 1.0.3 - Apache-2.0 OR MIT
- flate2 1.1.11 - MIT OR Apache-2.0
- foldhash 0.2.0 - Zlib
- getrandom 0.4.4 - MIT OR Apache-2.0
- hashbrown 0.17.2 - MIT OR Apache-2.0
- http 1.6.0 - MIT OR Apache-2.0
- httparse 1.10.1 - MIT OR Apache-2.0
- hybrid-array 0.4.16 - MIT OR Apache-2.0
- indexmap 2.15.0 - Apache-2.0 OR MIT
- itoa 1.0.19 - MIT OR Apache-2.0
- log 0.4.35 - MIT OR Apache-2.0
- memchr 2.8.4 - Unlicense OR MIT
- native-tls 0.2.18 - MIT OR Apache-2.0
- pem-rfc7468 1.0.0 - Apache-2.0 OR MIT
- percent-encoding 2.3.2 - MIT OR Apache-2.0
- proc-macro2 1.0.107 - MIT OR Apache-2.0
- quote 1.0.47 - MIT OR Apache-2.0
- rustls-pki-types 1.16.0 - MIT OR Apache-2.0
- rustversion 1.0.23 - MIT OR Apache-2.0
- schannel 0.1.31 - MIT
- serde_core 1.0.230 - MIT OR Apache-2.0
- serde_json 1.0.157 - MIT OR Apache-2.0
- serde_spanned 1.1.3 - MIT OR Apache-2.0
- sha2 0.11.3 - MIT OR Apache-2.0
- syn 2.0.119 - MIT OR Apache-2.0
- toml 1.2.3+spec-1.1.0 - MIT OR Apache-2.0
- toml_datetime 1.1.3+spec-1.1.0 - MIT OR Apache-2.0
- toml_parser 1.1.7+spec-1.1.0 - MIT OR Apache-2.0
- toml_writer 1.2.0+spec-1.1.0 - MIT OR Apache-2.0
- typed-path 0.13.0 - MIT OR Apache-2.0
- typenum 1.20.1 - MIT OR Apache-2.0
- unicode-ident 1.0.27 - (MIT OR Apache-2.0) AND Unicode-3.0
- ureq 3.6.0 - MIT OR Apache-2.0
- ureq-proto 0.7.2 - MIT OR Apache-2.0
- utf8-zero 0.8.1 - MIT OR Apache-2.0
- version_check 0.9.5 - MIT/Apache-2.0
- windows-link 0.101.0 - MIT OR Apache-2.0
- windows-sys 0.101.0 - MIT OR Apache-2.0
- winnow 1.0.5 - MIT
- winresource 0.1.34 - MIT
- zeroize 1.9.2 - Apache-2.0 OR MIT
- zeroize_derive 1.5.0 - Apache-2.0 OR MIT
- zip 9.10.1 - MIT
- zlib-rs 0.6.10 - Zlib
- zmij 1.0.23 - MIT
