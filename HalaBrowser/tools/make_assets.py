"""Build PNG favicons and a multi-resolution Windows .ico from the master brand render."""
import tempfile
from pathlib import Path
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "branding"
src = Path(tempfile.gettempdir()) / "opencode" / "brand-1024.png"
if not src.exists():
    raise SystemExit("Master render missing: " + str(src))
im = Image.open(src).convert("RGBA")
assert im.size == (1024, 1024), im.size

for size in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
    resized = im.resize((size, size), Image.Resampling.LANCZOS)
    resized.save(BRAND / f"brand-{size}.png", optimize=True)

ico_sizes = [(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
im.save(BRAND / "hala.ico", format="ICO", sizes=ico_sizes)

# Contact sheet for visual review at real pixel sizes (16, 24, 32, 48, 64, 128) on light + dark.
sheet = Image.new("RGBA", (760, 240), (245, 247, 251, 255))
dark = Image.new("RGBA", (760, 120), (17, 19, 27, 255))
sheet.paste(dark, (0, 120))
x = 24
for sz in (16, 24, 32, 48, 64, 128):
    icon = im.resize((sz, sz), Image.Resampling.LANCZOS)
    for row_y in (60 - sz // 2, 180 - sz // 2):
        sheet.alpha_composite(icon, (x, row_y))
    x += sz + 28
sheet.convert("RGB").save(BRAND / "contact-sheet.png")
print("Assets written to", BRAND)
