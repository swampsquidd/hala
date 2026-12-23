"""Render the custom new-tab page in headless Chrome for quick visual iteration.

This is only a design preview helper (Chrome is used as a fast HTML renderer);
the real verification is done in the packaged Servo-based browser.
"""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src" / "newtab"
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / "AppData/Local/Temp/opencode/newtab-preview"
OUT.mkdir(parents=True, exist_ok=True)
CHROME = Path(r"C:\Program Files\Google\Chrome\Application\chrome.exe")

file_base = SRC.as_uri().rstrip("/") + "/"
html = (SRC / "newtab.html").read_text(encoding="utf-8")
css = (SRC / "newtab.css").read_text(encoding="utf-8")

light_html = html.replace("resource:///", file_base)
# The OS is in dark mode, so neutralise the dark-mode block for the forced-light preview.
light_css = css.replace("@media (prefers-color-scheme: dark)", "@media (min-width: 99999px)")
(OUT / "preview-light.css").write_text(light_css, encoding="utf-8")
(OUT / "preview-light.html").write_text(
    light_html.replace('href="resource:///newtab.css"', 'href="preview-light.css"').replace(
        f'href="{file_base}newtab.css"', 'href="preview-light.css"'
    ),
    encoding="utf-8",
)

dark_css = css.replace("@media (prefers-color-scheme: dark)", "@media all")
(OUT / "preview-dark.css").write_text(dark_css, encoding="utf-8")
(OUT / "preview-dark.html").write_text(
    light_html.replace('href="resource:///newtab.css"', 'href="preview-dark.css"').replace(
        f'href="{file_base}newtab.css"', 'href="preview-dark.css"'
    ),
    encoding="utf-8",
)

profile = OUT / "chrome-profile"
for name, size in (("light", "1280,790"), ("dark", "1280,790")):
    shot = OUT / f"newtab-{name}.png"
    cmd = [
        str(CHROME), "--headless=new", "--disable-gpu", "--hide-scrollbars",
        "--no-first-run", "--no-default-browser-check",
        f"--user-data-dir={profile}", "--force-device-scale-factor=1",
        f"--window-size={size}", f"--screenshot={shot}",
        (OUT / f"preview-{name}.html").as_uri(),
    ]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    print(name, "rc", r.returncode, "->", shot, shot.exists())
