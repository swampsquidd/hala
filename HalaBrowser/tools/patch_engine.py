"""Patch the official Servo engine binary with Hala Browser branding.

Only *resources* (application icon, version information) and one embedded
64x64 window-icon PNG are replaced. No engine code is modified.
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as wt
import io
import struct
import zlib
from pathlib import Path

from PIL import Image

RT_ICON = 3
RT_GROUP_ICON = 14
RT_VERSION = 16
LANG_EN_US = 0x0409
CODEPAGE_UNICODE = 1200


# --------------------------------------------------------------------------
# Window icon (embedded PNG inside the engine binary)
# --------------------------------------------------------------------------

def make_window_icon_png(master_png: Path, target_len: int) -> bytes:
    """Return a valid 64x64 PNG of exactly ``target_len`` bytes.

    The engine embeds ``resources/servo_64.png`` (1144 bytes) at compile time
    and uses it as the Win32 window icon. We build a compact palette PNG of
    our own mark and pad it to the same length with a harmless tEXt chunk so
    it can be swapped in place.
    """
    master = Image.open(master_png).convert("RGBA")
    icon = master.resize((64, 64), Image.Resampling.LANCZOS)
    png = None
    for colors in (16, 12, 8, 4):
        quant = icon.quantize(colors=colors, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE)
        buf = io.BytesIO()
        quant.save(buf, format="PNG", optimize=True, compress_level=9)
        candidate = buf.getvalue()
        if len(candidate) <= target_len:
            png = candidate
            break
    if png is None:
        raise RuntimeError("could not squeeze the window icon into the embedded PNG budget")

    pad = target_len - len(png)
    if pad:
        # tEXt chunk: 4 (length) + 4 (type) + data + 4 (crc); keyword "Comment" + NUL = 8 bytes
        extra = pad - 12 - 8
        if extra < 0:
            raise RuntimeError(f"embedded PNG needs {len(png)} bytes, only {target_len} available")
        data = b"Comment\x00" + b" " * extra
        chunk = struct.pack(">I", len(data)) + b"tEXt" + data + struct.pack(">I", zlib.crc32(b"tEXt" + data) & 0xFFFFFFFF)
        if not png.endswith(b"IEND\xaeB`\x82"):
            raise RuntimeError("unexpected PNG trailer")
        png = png[:-12] + chunk + png[-12:]

    if len(png) != target_len:
        raise RuntimeError(f"window icon is {len(png)} bytes, expected {target_len}")
    check = Image.open(io.BytesIO(png))
    check.load()
    if check.size != (64, 64):
        raise RuntimeError("patched window icon does not decode to 64x64")
    return png


def patch_embedded_icon(exe_path: Path, original_png: bytes, replacement_png: bytes) -> int:
    """Swap the embedded servo_64.png bytes in place; returns the file offset."""
    if len(original_png) != len(replacement_png):
        raise ValueError("replacement icon must have the same byte length")
    data = bytearray(exe_path.read_bytes())
    first = data.find(original_png)
    if first < 0:
        raise RuntimeError("embedded servo_64.png not found in engine binary")
    if data.find(original_png, first + 1) >= 0:
        raise RuntimeError("embedded servo_64.png occurs more than once; refusing to patch")
    data[first:first + len(original_png)] = replacement_png
    exe_path.write_bytes(bytes(data))
    return first


# --------------------------------------------------------------------------
# PE resources: icons + version information
# --------------------------------------------------------------------------

def read_ico(ico_path: Path) -> list[dict]:
    data = ico_path.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or kind != 1:
        raise ValueError("not an .ico file")
    entries = []
    for i in range(count):
        width, height, colors, res, planes, bpp, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        payload = data[offset:offset + size]
        if len(payload) != size:
            raise ValueError("truncated icon payload")
        entries.append({
            "width": width, "height": height, "colors": colors, "planes": planes,
            "bpp": bpp, "payload": payload,
        })
    return entries


def _build_group_icon(entries: list[dict]) -> bytes:
    out = bytearray(struct.pack("<HHH", 0, 1, len(entries)))
    for icon_id, e in enumerate(entries, start=1):
        out += struct.pack(
            "<BBBBHHIH", e["width"], e["height"], e["colors"], 0,
            e["planes"], e["bpp"], len(e["payload"]), icon_id,
        )
    return bytes(out)


def _align4(buf: bytes) -> bytes:
    return buf + b"\x00" * ((4 - len(buf) % 4) % 4)


def _wstr(text: str) -> bytes:
    return text.encode("utf-16-le") + b"\x00\x00"


def _node(key: str, value: bytes = b"", wtype: int = 0, wvalue_len: int = 0, children: bytes = b"") -> bytes:
    head = _align4(struct.pack("<HHH", 0, wvalue_len, wtype) + _wstr(key))
    value = _align4(value) if value else b""
    total = len(head) + len(value) + len(children)
    return struct.pack("<HHH", total, wvalue_len, wtype) + head[6:] + value + children


def _string_node(name: str, value: str) -> bytes:
    return _node(name, _wstr(value), wtype=1, wvalue_len=len(value) + 1)


def _version_strings_block(strings: dict[str, str], lang: int, codepage: int) -> bytes:
    table_key = f"{lang:04X}{codepage:04X}"
    items = b"".join(_string_node(k, v) for k, v in strings.items())
    table = _node(table_key, wtype=1, children=items)
    return _node("StringFileInfo", wtype=1, children=table)


def _var_block(lang: int, codepage: int) -> bytes:
    # An entry of the Translation table is two WORDs: language id, then code page.
    var = _node("Translation", struct.pack("<HH", lang, codepage), wtype=0, wvalue_len=4)
    return _node("VarFileInfo", wtype=1, children=var)


def build_version_info(strings: dict[str, str], file_version=(0, 9, 0, 0), product_version=(1, 0, 0, 0),
                       lang: int = LANG_EN_US, codepage: int = CODEPAGE_UNICODE) -> bytes:
    """Build a VS_VERSIONINFO resource blob (UTF-16 StringFileInfo + VarFileInfo)."""
    def ver_dwords(v):
        return ((v[0] << 16) | v[1], (v[2] << 16) | v[3])

    f_ms, f_ls = ver_dwords(file_version)
    p_ms, p_ls = ver_dwords(product_version)
    fixed = struct.pack(
        "<13I", 0xFEEF04BD, 0x00010000, f_ms, f_ls, p_ms, p_ls,
        0x3F, 0, 0x40004, 1, 0, 0, 0,
    )
    if len(fixed) != 52:
        raise AssertionError("VS_FIXEDFILEINFO must be 52 bytes")
    children = _version_strings_block(strings, lang, codepage) + _var_block(lang, codepage)
    return _node("VS_VERSION_INFO", fixed, wtype=0, wvalue_len=52, children=children)


def update_pe_resources(exe_path: Path, ico_entries: list[dict], version_blob: bytes,
                        lang: int = LANG_EN_US) -> None:
    """Replace the icon group, icons and version resource using the Win32 update API."""
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.BeginUpdateResourceW.argtypes = [wt.LPCWSTR, wt.BOOL]
    kernel32.BeginUpdateResourceW.restype = wt.HANDLE
    kernel32.UpdateResourceW.argtypes = [wt.HANDLE, wt.LPVOID, wt.LPVOID, wt.WORD, wt.LPVOID, wt.DWORD]
    kernel32.UpdateResourceW.restype = wt.BOOL
    kernel32.EndUpdateResourceW.argtypes = [wt.HANDLE, wt.BOOL]
    kernel32.EndUpdateResourceW.restype = wt.BOOL

    handle = kernel32.BeginUpdateResourceW(str(exe_path), False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())

    def put(rtype: int, name: int, data: bytes) -> None:
        buf = ctypes.create_string_buffer(data, len(data))
        ok = kernel32.UpdateResourceW(handle, ctypes.c_void_p(rtype), ctypes.c_void_p(name), lang, buf, len(data))
        if not ok:
            err = ctypes.get_last_error()
            kernel32.EndUpdateResourceW(handle, True)
            raise ctypes.WinError(err)

    try:
        for icon_id, entry in enumerate(ico_entries, start=1):
            put(RT_ICON, icon_id, entry["payload"])
        put(RT_GROUP_ICON, 1, _build_group_icon(ico_entries))
        put(RT_VERSION, 1, version_blob)
    except Exception:
        raise
    if not kernel32.EndUpdateResourceW(handle, False):
        raise ctypes.WinError(ctypes.get_last_error())


# --------------------------------------------------------------------------
# Verification helpers
# --------------------------------------------------------------------------

def query_file_version_strings(path: Path, lang: int | None = None, codepage: int | None = None) -> dict[str, str]:
    """Read back the version resource through the Win32 version API.

    When ``lang``/``codepage`` are omitted the first entry of the resource's
    VarFileInfo\\Translation table is used (different compilers pick different
    language IDs, e.g. 0x0000 for csc.exe and 0x0409 for rc.exe).
    """
    version = ctypes.WinDLL("version", use_last_error=True)
    version.GetFileVersionInfoSizeW.argtypes = [wt.LPCWSTR, ctypes.POINTER(wt.DWORD)]
    version.GetFileVersionInfoSizeW.restype = wt.DWORD
    version.GetFileVersionInfoW.argtypes = [wt.LPCWSTR, wt.DWORD, wt.DWORD, wt.LPVOID]
    version.GetFileVersionInfoW.restype = wt.BOOL
    version.VerQueryValueW.argtypes = [wt.LPVOID, wt.LPCWSTR, ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(wt.UINT)]
    version.VerQueryValueW.restype = wt.BOOL

    handle = wt.DWORD(0)
    size = version.GetFileVersionInfoSizeW(str(path), ctypes.byref(handle))
    if not size:
        raise ctypes.WinError(ctypes.get_last_error())
    buf = ctypes.create_string_buffer(size)
    if not version.GetFileVersionInfoW(str(path), 0, size, buf):
        raise ctypes.WinError(ctypes.get_last_error())

    if lang is None or codepage is None:
        lang, codepage = LANG_EN_US, CODEPAGE_UNICODE
        ptr = ctypes.c_void_p()
        length = wt.UINT(0)
        if version.VerQueryValueW(buf, "\\VarFileInfo\\Translation", ctypes.byref(ptr), ctypes.byref(length)) and ptr.value and length.value >= 4:
            first = ctypes.c_uint32.from_address(ptr.value).value
            lang, codepage = first & 0xFFFF, (first >> 16) & 0xFFFF

    result = {}
    for key in ("FileDescription", "FileVersion", "ProductName", "ProductVersion", "CompanyName",
                "LegalCopyright", "OriginalFilename", "InternalName", "Comments"):
        ptr = ctypes.c_void_p()
        length = wt.UINT(0)
        sub = f"\\StringFileInfo\\{lang:04X}{codepage:04X}\\{key}"
        if version.VerQueryValueW(buf, sub, ctypes.byref(ptr), ctypes.byref(length)) and ptr.value:
            result[key] = ctypes.wstring_at(ptr.value)
    return result
