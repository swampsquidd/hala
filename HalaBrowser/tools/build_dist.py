#!/usr/bin/env python3
"""Assemble the Hala Browser distribution folder and portable ZIP.

Usage:
    python tools/build_dist.py [--bundle <extracted servo nightly>] [--no-zip]

The Servo runtime is taken from the official Windows nightly archive; see
README.md in the project root for how it was obtained and verified.
"""
from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parent
sys.path.insert(0, str(TOOLS))
import patch_engine  # noqa: E402

DEFAULT_BUNDLE = Path(tempfile.gettempdir()) / "opencode" / "servo-nightly" / "extracted" / "servo"
DIST = ROOT / "dist"
APP = "HalaBrowser"
VERSION = "1.0.0"
ENGINE_VERSION = "0.9.0"
CSC = Path(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe")

ENGINE_VERSION_STRINGS = {
    "CompanyName": "Hala Browser",
    "FileDescription": "Hala Browser",
    "FileVersion": "0.9.0.0",
    "InternalName": "HalaEngine",
    "LegalCopyright": "© The Servo Project Developers. Servo is licensed under MPL-2.0.",
    "OriginalFilename": "HalaEngine.exe",
    "ProductName": "Hala Browser",
    "ProductVersion": "1.0.0 (Servo 0.9.0)",
    "Comments": "Powered by the Servo browser engine (servo.org). Unofficial build.",
}

DOCS = ("README.txt", "THIRD-PARTY-NOTICES.txt", "LICENSE-MPL-2.0.txt")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def step(msg: str) -> None:
    print("\n==> " + msg, flush=True)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--bundle", default=str(DEFAULT_BUNDLE), help="extracted official Servo Windows bundle")
    ap.add_argument("--no-zip", action="store_true", help="skip creating the portable ZIP")
    args = ap.parse_args()

    bundle = Path(args.bundle)
    required = [
        "servoshell.exe",
        "resources/servo_64.png",
        "resources/resource_protocol/newtab.html",
        "resources/resource_protocol/newtab.css",
    ]
    missing = [r for r in required if not (bundle / r).is_file()]
    if missing:
        sys.exit(f"Servo bundle at {bundle} is incomplete, missing: {missing}")

    DIST.mkdir(exist_ok=True)
    out = DIST / APP
    if out.exists():
        print("Removing previous", out)
        shutil.rmtree(out)
    out.mkdir(parents=True)

    # ---------------------------------------------------------------- 1. copy engine
    step("1/7 Copying the official Servo runtime into engine/")
    engine = out / "engine"
    shutil.copytree(bundle, engine)
    (engine / "servoshell.exe").rename(engine / "HalaEngine.exe")
    exe = engine / "HalaEngine.exe"

    # ---------------------------------------------------------------- 2. patch engine
    step("2/7 Patching engine icon, window icon and version resource")
    original_window_icon = (bundle / "resources" / "servo_64.png").read_bytes()
    new_window_icon = patch_engine.make_window_icon_png(ROOT / "branding" / "brand-1024.png", len(original_window_icon))
    icon_offset = patch_engine.patch_embedded_icon(exe, original_window_icon, new_window_icon)
    ico_entries = patch_engine.read_ico(ROOT / "branding" / "hala.ico")
    version_blob = patch_engine.build_version_info(ENGINE_VERSION_STRINGS)
    patch_engine.update_pe_resources(exe, ico_entries, version_blob)
    got_strings = patch_engine.query_file_version_strings(exe)
    if got_strings != ENGINE_VERSION_STRINGS:
        sys.exit(f"Version resource verification failed:\n{got_strings}")
    print(f"    embedded window icon replaced at {icon_offset:#x} ({len(new_window_icon)} bytes)")
    print(f"    application icons installed: {len(ico_entries)} sizes; version info verified via Win32")

    # ---------------------------------------------------------------- 3. brand resources
    step("3/7 Installing Hala branding resources and the New Tab page")
    res = engine / "resources"
    shutil.copyfile(ROOT / "branding" / "hala.ico", res / "servo.ico")
    shutil.copyfile(ROOT / "branding" / "brand-64.png", res / "servo_64.png")
    shutil.copyfile(ROOT / "branding" / "brand-1024.png", res / "servo_1024.png")
    shutil.copyfile(ROOT / "branding" / "brand-mark.svg", res / "servo.svg")
    rp = res / "resource_protocol"
    for f in ("servo-color-negative-no-container.svg", "servo-color-positive-no-container.svg"):
        # Servo's stock new-tab artwork is no longer referenced by the Hala New Tab page.
        if (rp / f).exists():
            (rp / f).unlink()
    for f in sorted((ROOT / "src" / "newtab").iterdir()):
        if f.is_file():
            shutil.copyfile(f, rp / f.name)
            print("    newtab resource:", f.name, f.stat().st_size, "bytes")

    # ---------------------------------------------------------------- 4. launcher
    step("4/7 Compiling the launcher (HalaBrowser.exe)")
    if not CSC.is_file():
        sys.exit(f"C# compiler not found at {CSC}")
    cmd = [
        str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/optimize+",
        "/win32icon:" + str(ROOT / "branding" / "hala.ico"),
        "/win32manifest:" + str(ROOT / "src" / "app.manifest"),
        "/out:" + str(out / "HalaBrowser.exe"),
        str(ROOT / "src" / "Launcher.cs"),
    ]
    subprocess.run(cmd, check=True)
    print("    HalaBrowser.exe:", (out / "HalaBrowser.exe").stat().st_size, "bytes")

    # ---------------------------------------------------------------- 5. docs
    step("5/7 Copying documentation")
    for doc in DOCS:
        text = (ROOT / "src" / doc).read_text(encoding="utf-8")
        text = text.replace("\r\n", "\n").replace("\n", "\r\n")
        (out / doc).write_bytes(b"\xef\xbb\xbf" + text.encode("utf-8"))
        print("   ", doc)

    # ---------------------------------------------------------------- 6. verification
    step("6/7 Verifying engine and launcher metadata")
    r = subprocess.run([str(exe), "--version"], cwd=str(engine), capture_output=True, text=True,
                       errors="replace", timeout=60)
    version_line = (r.stdout + r.stderr).strip().splitlines()[0] if (r.stdout + r.stderr).strip() else ""
    print("    HalaEngine.exe --version ->", repr(version_line), "rc", r.returncode)
    if r.returncode != 0 or "Servo 0.9.0" not in version_line:
        sys.exit("Engine self-check failed")

    import pefile
    launcher_strings = patch_engine.query_file_version_strings(out / "HalaBrowser.exe")
    print("    launcher version:", {k: launcher_strings.get(k) for k in ("ProductName", "FileDescription", "FileVersion")})
    for key in ("ProductName", "FileDescription"):
        if launcher_strings.get(key) != "Hala Browser":
            sys.exit(f"Launcher version resource is missing {key}: {launcher_strings}")
    pe = pefile.PE(str(out / "HalaBrowser.exe"), fast_load=False)
    icon_ids = []
    for t in pe.DIRECTORY_ENTRY_RESOURCE.entries:
        if t.id == 14:
            icon_ids = [str(e.id) for e in t.directory.entries]
    if not icon_ids:
        sys.exit("Launcher has no icon resource")
    pe.close()
    pe = pefile.PE(str(exe), fast_load=False)
    engine_icons = 0
    for t in pe.DIRECTORY_ENTRY_RESOURCE.entries:
        if t.id == 3:
            engine_icons = len(t.directory.entries)
    pe.close()
    print(f"    engine icon images: {engine_icons}; launcher icon groups: {icon_ids}")

    files = sorted(p for p in out.rglob("*") if p.is_file())
    total_bytes = sum(p.stat().st_size for p in files)
    print(f"    distribution: {len(files)} files, {total_bytes / (1024 * 1024):.1f} MB")

    # ---------------------------------------------------------------- 7. zip + manifest
    step("7/7 Writing build manifest" + ("" if args.no_zip else " and portable ZIP"))
    zip_path = DIST / f"{APP}-{VERSION}-win64.zip"
    if not args.no_zip:
        if zip_path.exists():
            zip_path.unlink()
        with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=6, allowZip64=True) as zf:
            for p in files:
                zf.write(p, arcname=APP + "/" + p.relative_to(out).as_posix())
        print(f"    ZIP: {zip_path} ({zip_path.stat().st_size / (1024 * 1024):.1f} MB)")

    info = {
        "app": "Hala Browser",
        "app_version": VERSION,
        "engine": "Servo " + ENGINE_VERSION,
        "engine_version_line": version_line,
        "built_utc": _dt.datetime.now(_dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "engine_source_bundle": str(bundle),
        "launcher_exe": str(out / "HalaBrowser.exe"),
        "launcher_sha256": sha256_file(out / "HalaBrowser.exe"),
        "engine_exe_sha256": sha256_file(exe),
        "distribution_files": len(files),
        "distribution_bytes": total_bytes,
        "zip": None if args.no_zip else {"path": str(zip_path), "sha256": sha256_file(zip_path),
                                         "bytes": zip_path.stat().st_size},
        "newtab_resources": sorted(f.name for f in (ROOT / "src" / "newtab").iterdir() if f.is_file()),
        "engine_version_strings": got_strings,
    }
    (DIST / "build-info.json").write_text(json.dumps(info, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print("\nBuild complete.")
    print("  Launcher :", out / "HalaBrowser.exe")
    print("  Folder   :", out)
    if not args.no_zip:
        print("  ZIP      :", zip_path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
