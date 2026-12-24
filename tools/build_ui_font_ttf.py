#!/usr/bin/env python3
"""Build a real TrueType font (`ReCodeUI.ttf`) traced from the game's original TNFO sprite font.

Extracts `Keep/GlobalKeepRes.res#0.0` (`TNFO v0x0101`, `7,359` glyphs on 7 `512x512` `A4`
Morton-tiled sheets) directly from the decrypted *Digimon World Re:Digitize Decode* ROM,
traces crisp vector contours for ASCII, Latin-1 symbols, arrows/shapes, and Kana using
exact native `(b_left, b_top, b_adv)` metrics, synthesizes accented PT-BR/ES Latin-1
letters from native base glyphs plus matching diacritics, and writes an installable
OpenType/TrueType `.ttf` file validated via `fontTools`.
"""
from __future__ import annotations

import argparse
import struct
import sys
from pathlib import Path
from typing import Any

import cv2
import numpy as np
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

REPO_ROOT = Path(__file__).resolve().parents[1]
TOOLS_DIR = REPO_ROOT / "tools"
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import arcv_3ds  # noqa: E402

DEFAULT_ROM_PATH = REPO_ROOT / "Digimon World Re-Digitize Decode (Japan).3ds"
DEFAULT_OUT_TTF = REPO_ROOT / "port" / "data" / "fonts" / "ReCodeUI.ttf"

TNFO_MAGIC = b"TNFO"
TNFO_MAIN_VERSION = 0x00000101
TNFO_MAIN_MIN_CP = 0x00000021
TNFO_MAIN_MAX_CP = 0x0000FFE5
TNFO_MAIN_GLYPHS = 7359
TNFO_REC_BASE_OFF = 0x0000006C
TNFO_CMAP_BASE_OFF = 0x0001CC3C
TNFO_SHEET_DIM = 512
TNFO_SHEET_STRIDE = 0x20000  # 512x512 A4 (4 bpp)

UPM = 1000
NATIVE_EM_PX = 14.0
UNITS_PER_PX = UPM / NATIVE_EM_PX  # ~71.43
UPSCALE = 12

# Latin-1 Supplement diacritic composition map (base_cp, diacritic_kind)
LATIN1_SPECS: dict[int, tuple[int, str]] = {
    0x00C0: (ord("A"), "grave"),
    0x00C1: (ord("A"), "acute"),
    0x00C2: (ord("A"), "circ"),
    0x00C3: (ord("A"), "tilde"),
    0x00C4: (ord("A"), "umlaut"),
    0x00C5: (ord("A"), "ring"),
    0x00C7: (ord("C"), "cedilla"),
    0x00C8: (ord("E"), "grave"),
    0x00C9: (ord("E"), "acute"),
    0x00CA: (ord("E"), "circ"),
    0x00CB: (ord("E"), "umlaut"),
    0x00CC: (ord("I"), "grave"),
    0x00CD: (ord("I"), "acute"),
    0x00CE: (ord("I"), "circ"),
    0x00CF: (ord("I"), "umlaut"),
    0x00D1: (ord("N"), "tilde"),
    0x00D2: (ord("O"), "grave"),
    0x00D3: (ord("O"), "acute"),
    0x00D4: (ord("O"), "circ"),
    0x00D5: (ord("O"), "tilde"),
    0x00D6: (ord("O"), "umlaut"),
    0x00D9: (ord("U"), "grave"),
    0x00DA: (ord("U"), "acute"),
    0x00DB: (ord("U"), "circ"),
    0x00DC: (ord("U"), "umlaut"),
    0x00DD: (ord("Y"), "acute"),
    0x00E0: (ord("a"), "grave"),
    0x00E1: (ord("a"), "acute"),
    0x00E2: (ord("a"), "circ"),
    0x00E3: (ord("a"), "tilde"),
    0x00E4: (ord("a"), "umlaut"),
    0x00E5: (ord("a"), "ring"),
    0x00E7: (ord("c"), "cedilla"),
    0x00E8: (ord("e"), "grave"),
    0x00E9: (ord("e"), "acute"),
    0x00EA: (ord("e"), "circ"),
    0x00EB: (ord("e"), "umlaut"),
    0x00EC: (ord("i"), "grave"),
    0x00ED: (ord("i"), "acute"),
    0x00EE: (ord("i"), "circ"),
    0x00EF: (ord("i"), "umlaut"),
    0x00F1: (ord("n"), "tilde"),
    0x00F2: (ord("o"), "grave"),
    0x00F3: (ord("o"), "acute"),
    0x00F4: (ord("o"), "circ"),
    0x00F5: (ord("o"), "tilde"),
    0x00F6: (ord("o"), "umlaut"),
    0x00F9: (ord("u"), "grave"),
    0x00FA: (ord("u"), "acute"),
    0x00FB: (ord("u"), "circ"),
    0x00FC: (ord("u"), "umlaut"),
    0x00FD: (ord("y"), "acute"),
    0x00FF: (ord("y"), "umlaut"),
    0x00AA: (ord("a"), "ordinal_a"),
    0x00BA: (ord("o"), "ordinal_o"),
    0x00A1: (ord("!"), "invert_180"),
    0x00BF: (ord("?"), "invert_180"),
}

EXTRA_CODEPOINTS: tuple[int, ...] = (
    0x00A1, 0x00A2, 0x00A3, 0x00A5, 0x00A7, 0x00A9, 0x00B0, 0x00B1, 0x00BF,
    0x00D7, 0x00F7, 0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2026,
    0x2190, 0x2191, 0x2192, 0x2193, 0x25A0, 0x25A1, 0x25B2, 0x25B3, 0x25BC,
    0x25BD, 0x25CB, 0x25CF, 0x2605, 0x2606, 0x30FC,
)


def _morton_index(x: int, y: int) -> int:
    def _part1(n: int) -> int:
        n &= 7
        n = (n | (n << 2)) & 0x13
        n = (n | (n << 1)) & 0x15
        return n
    return _part1(x) | (_part1(y) << 1)


def _decode_a4_sheet(sheet_bytes: bytes, dim: int = TNFO_SHEET_DIM) -> np.ndarray:
    """Decode a 512x512 PICA200 A4 Morton-tiled sheet into bottom-up uint8[dim, dim] (0..255)."""
    # Exact match to tnfo_get_a4(x, v): ry = (dim - 1) - v indexes the Morton tiles top-down.
    out_td = np.zeros((dim, dim), dtype=np.uint8)
    tiles_across = dim // 8
    raw = np.frombuffer(sheet_bytes, dtype=np.uint8)
    pos_x = np.zeros(64, dtype=np.int32)
    pos_y = np.zeros(64, dtype=np.int32)
    for y in range(8):
        for x in range(8):
            m = _morton_index(x, y)
            pos_x[m] = x
            pos_y[m] = y
    byte_idx = np.arange(32)
    lo_x, lo_y = pos_x[byte_idx * 2], pos_y[byte_idx * 2]
    hi_x, hi_y = pos_x[byte_idx * 2 + 1], pos_y[byte_idx * 2 + 1]

    for ty in range(tiles_across):
        y_base = ty * 8
        for tx in range(tiles_across):
            t_off = (ty * tiles_across + tx) * 32
            block = raw[t_off : t_off + 32]
            x_base = tx * 8
            out_td[y_base + lo_y, x_base + lo_x] = (block & 0x0F) * 17
            out_td[y_base + hi_y, x_base + hi_x] = (block >> 4) * 17
    return np.flipud(out_td).copy()


def load_tnfo_and_sheets(rom_path: Path) -> tuple[bytes, list[np.ndarray]]:
    """Extract Keep/GlobalKeepRes.res#0.0 TNFO header+tables and 7 A4 glyph sheets from the ROM."""
    with arcv_3ds.Arcv3DS.from_rom(rom_path) as arcv:
        payload = arcv.read("Keep/GlobalKeepRes.res")

    if payload[:4] != b"KCAP":
        raise ValueError("Keep/GlobalKeepRes.res did not decompress to KCAP")
    outer = arcv_3ds.parse_kcap(payload, recurse=True)
    if not outer.children or outer.children[0].kcap is None or not outer.children[0].kcap.children:
        raise ValueError("Keep/GlobalKeepRes.res#0.0 KCAP hierarchy missing")
    inner = outer.children[0].kcap
    tnfo_bytes = inner.child_bytes(inner.children[0])
    if tnfo_bytes[:4] != TNFO_MAGIC:
        raise ValueError(f"Expected TNFO magic at child 0.0, got {tnfo_bytes[:4]!r}")
    ver, _, _, _, min_cp, max_cp = struct.unpack_from("<IIIIII", tnfo_bytes, 4)
    n_glyphs = struct.unpack_from("<I", tnfo_bytes, 0x30)[0]
    if (ver, min_cp, max_cp, n_glyphs) != (TNFO_MAIN_VERSION, TNFO_MAIN_MIN_CP, TNFO_MAIN_MAX_CP, TNFO_MAIN_GLYPHS):
        raise ValueError(f"Unexpected TNFO header: ver={ver:#x} range={min_cp:#x}..{max_cp:#x} glyphs={n_glyphs}")

    # VRAM region starts 128-byte aligned right after root KCAP size (payload[8]).
    kcap_size = struct.unpack_from("<I", payload, 8)[0]
    vram_start = (kcap_size + 127) & ~127
    sheets: list[np.ndarray] = []
    for sh in range(7):
        off = vram_start + sh * TNFO_SHEET_STRIDE
        if off + TNFO_SHEET_STRIDE > len(payload):
            break
        sheets.append(_decode_a4_sheet(payload[off : off + TNFO_SHEET_STRIDE]))
    return tnfo_bytes, sheets


def _signed_area(pts: list[tuple[float, float]]) -> float:
    s = 0.0
    n = len(pts)
    for i in range(n):
        x0, y0 = pts[i]
        x1, y1 = pts[(i + 1) % n]
        s += x0 * y1 - x1 * y0
    return 0.5 * s


def _ensure_winding(pts: list[tuple[float, float]], clockwise: bool) -> list[tuple[float, float]]:
    # In y-up font coordinates, signed area < 0 is clockwise (outer contour in TrueType).
    area = _signed_area(pts)
    if (clockwise and area > 0) or (not clockwise and area < 0):
        return list(reversed(pts))
    return pts


def _bitmap_to_contours(
    bitmap_u8: np.ndarray,
    *,
    b_left: int,
    b_top: int,
    scale_x: float = 1.0,
    scale_y: float = 1.0,
    offset_x: float = 0.0,
    offset_y: float = 0.0,
) -> list[list[tuple[int, int]]]:
    """Trace smooth TrueType contours (y-up font units) from a top-down uint8 glyph bitmap."""
    h, w = bitmap_u8.shape
    if w == 0 or h == 0 or int(bitmap_u8.max()) < 40:
        return []
    pad = 2
    padded = np.pad(bitmap_u8, ((pad, pad), (pad, pad)), mode="constant", constant_values=0)
    up = cv2.resize(padded, (padded.shape[1] * UPSCALE, padded.shape[0] * UPSCALE), interpolation=cv2.INTER_CUBIC)
    up = cv2.GaussianBlur(up, (5, 5), 1.0)
    _, binary = cv2.threshold(up, 118, 255, cv2.THRESH_BINARY)

    raw_contours, hierarchy = cv2.findContours(binary, cv2.RETR_CCOMP, cv2.CHAIN_APPROX_NONE)
    if not raw_contours or hierarchy is None:
        return []

    out: list[list[tuple[int, int]]] = []
    hier = hierarchy[0]
    for idx, cnt in enumerate(raw_contours):
        if cv2.contourArea(cnt) < (UPSCALE * UPSCALE * 0.16):
            continue
        approx = cv2.approxPolyDP(cnt, epsilon=1.8, closed=True)
        if len(approx) < 3:
            continue
        is_hole = hier[idx][3] != -1
        pts: list[tuple[float, float]] = []
        for p in approx[:, 0, :]:
            gx = float(p[0]) / UPSCALE - pad
            gy = float(p[1]) / UPSCALE - pad
            # Map native pixel (gx, gy top-down) -> y-up TrueType units relative to baseline.
            fx = (b_left + gx) * scale_x * UNITS_PER_PX + offset_x
            fy = (b_top - gy) * scale_y * UNITS_PER_PX + offset_y
            pts.append((fx, fy))
        pts = _ensure_winding(pts, clockwise=not is_hole)
        out.append([(int(round(x)), int(round(y))) for x, y in pts])
    return out


def _poly_rect(x0: float, y0: float, x1: float, y1: float) -> list[tuple[int, int]]:
    return _ensure_winding([(int(x0), int(y0)), (int(x1), int(y0)), (int(x1), int(y1)), (int(x0), int(y1))], True)


def _diacritic_contours(kind: str, cx: float, top_y: float, bot_y: float, is_upper: bool) -> list[list[tuple[int, int]]]:
    """Generate clean bold geometric diacritics matching the native TNFO stroke weight (~95-115 units)."""
    sw = 78 if is_upper else 74
    dh = 148 if is_upper else 160
    base_y = top_y + (34 if is_upper else 44)
    if kind == "acute":
        pts = [(cx - 58, base_y), (cx + 22, base_y), (cx + 115, base_y + dh), (cx + 30, base_y + dh)]
        return [[(int(x), int(y)) for x, y in _ensure_winding(pts, True)]]
    if kind == "grave":
        pts = [(cx - 22, base_y), (cx + 58, base_y), (cx - 30, base_y + dh), (cx - 115, base_y + dh)]
        return [[(int(x), int(y)) for x, y in _ensure_winding(pts, True)]]
    if kind == "circ":
        half = 128 if is_upper else 118
        peak = base_y + dh + 18
        pts = [
            (cx - half, base_y),
            (cx - half + 68, base_y),
            (cx, base_y + dh - 56),
            (cx + half - 68, base_y),
            (cx + half, base_y),
            (cx + 28, peak),
            (cx - 28, peak),
        ]
        return [[(int(x), int(y)) for x, y in _ensure_winding(pts, True)]]
    if kind == "tilde":
        half = 152 if is_upper else 138
        t_h = 68
        pts = [
            (cx - half, base_y),
            (cx - half + 32, base_y),
            (cx - 42, base_y + 42),
            (cx + 58, base_y - 10),
            (cx + half, base_y + 72),
            (cx + half - 28, base_y + 72 + t_h),
            (cx + 42, base_y + 42 + t_h - 32),
            (cx - 58, base_y + 92 + t_h - 24),
        ]
        return [[(int(x), int(y)) for x, y in _ensure_winding(pts, True)]]
    if kind == "umlaut":
        gap = 82
        r = 46
        return [
            _poly_rect(cx - gap - r, base_y + 18, cx - gap + r, base_y + 18 + r * 2),
            _poly_rect(cx + gap - r, base_y + 18, cx + gap + r, base_y + 18 + r * 2),
        ]
    if kind == "ring":
        ro, ri = 84, 38
        cy = base_y + ro + 10
        segs = 12
        outer = [(int(cx + ro * np.cos(2 * np.pi * i / segs)), int(cy + ro * np.sin(2 * np.pi * i / segs))) for i in range(segs)]
        inner = [(int(cx + ri * np.cos(2 * np.pi * i / segs)), int(cy + ri * np.sin(2 * np.pi * i / segs))) for i in range(segs)]
        return [_ensure_winding(outer, True), _ensure_winding(inner, False)]
    if kind == "cedilla":
        pts = [
            (cx - 28, bot_y + 10),
            (cx + 42, bot_y + 10),
            (cx + 76, bot_y - 115),
            (cx - 64, bot_y - 175),
            (cx - 86, bot_y - 122),
            (cx + 12, bot_y - 90),
            (cx - 18, bot_y - 45),
        ]
        return [[(int(x), int(y)) for x, y in _ensure_winding(pts, True)]]
    if kind == "ordinal_bar":
        return [_poly_rect(cx - 140, -10, cx + 140, sw - 20)]
    return []


def _extract_glyph_bitmap(tnfo: bytes, sheets: list[np.ndarray], cp: int) -> tuple[np.ndarray, int, int, int] | None:
    if cp < TNFO_MAIN_MIN_CP or cp > TNFO_MAIN_MAX_CP:
        return None
    g_idx = struct.unpack_from("<H", tnfo, TNFO_CMAP_BASE_OFF + (cp - TNFO_MAIN_MIN_CP) * 2)[0]
    if g_idx == 0xFFFF or g_idx >= TNFO_MAIN_GLYPHS:
        return None
    rec_off = TNFO_REC_BASE_OFF + g_idx * 16
    sh, _pad, b_lb, b_top, _b_w, _b_h, b_adv = struct.unpack_from("<BBbbBBB", tnfo, rec_off)
    u0, u1, v1, v0 = struct.unpack_from("<HHHH", tnfo, rec_off + 8)
    x0, x1 = (u0 + 1) >> 6, (u1 + 1) >> 6
    vb, vt = (v0 + 1) >> 6, (v1 + 1) >> 6
    if sh >= len(sheets) or x1 <= x0 or vt <= vb:
        return None
    # Top-down crop matching tnfo_latin1_font.c: row 0 = v = vt-1.
    sheet = sheets[sh]
    crop_bu = sheet[vb:vt, x0:x1]
    crop_td = np.flipud(crop_bu).copy()
    return crop_td, int(b_lb), int(b_top), int(b_adv)


def _contours_bounds(contours: list[list[tuple[int, int]]]) -> tuple[int, int, int, int]:
    xs = [p[0] for c in contours for p in c]
    ys = [p[1] for c in contours for p in c]
    if not xs:
        return 0, 0, 0, 0
    return min(xs), min(ys), max(xs), max(ys)


def build_font(rom_path: Path, out_ttf: Path) -> dict[str, Any]:
    tnfo, sheets = load_tnfo_and_sheets(rom_path)

    target_cps: set[int] = set(range(0x0021, 0x007F))
    target_cps.update(EXTRA_CODEPOINTS)
    target_cps.update(range(0x3041, 0x3097))  # Hiragana
    target_cps.update(range(0x30A1, 0x30FB))  # Katakana

    # Cache native bitmaps + contours
    glyph_contours: dict[int, list[list[tuple[int, int]]]] = {}
    glyph_advances: dict[int, int] = {0x0020: int(round(5 * UNITS_PER_PX))}
    native_cache: dict[int, tuple[np.ndarray, int, int, int]] = {}

    for cp in sorted(target_cps):
        res = _extract_glyph_bitmap(tnfo, sheets, cp)
        if res is None:
            continue
        native_cache[cp] = res
        bmp, b_lb, b_top, b_adv = res
        contours = _bitmap_to_contours(bmp, b_left=b_lb, b_top=b_top)
        if contours:
            glyph_contours[cp] = contours
            # Slightly tighten advance so ReCodeUI reads crisply on narrow nameplates.
            glyph_advances[cp] = max(int(round(b_adv * UNITS_PER_PX)), 120)

    # Synthesize all 55 Latin-1 Supplement accented & ordinal glyphs from native bases.
    for cp, (base_cp, dia) in sorted(LATIN1_SPECS.items()):
        if base_cp not in native_cache:
            continue
        bmp, b_lb, b_top, b_adv = native_cache[base_cp]
        is_upper = chr(base_cp).isupper()
        if dia == "invert_180":
            rot_bmp = bmp[::-1, ::-1].copy()
            contours = _bitmap_to_contours(rot_bmp, b_left=b_lb, b_top=b_top - 2)
            glyph_contours[cp] = contours
            glyph_advances[cp] = max(int(round(b_adv * UNITS_PER_PX)), 120)
            continue

        if dia in ("ordinal_a", "ordinal_o"):
            base_c = _bitmap_to_contours(bmp, b_left=b_lb, b_top=b_top, scale_x=0.68, scale_y=0.68, offset_y=360.0)
            x0, _y0, x1, _y1 = _contours_bounds(base_c)
            cx = (x0 + x1) * 0.5
            contours = base_c + [_poly_rect(cx - 140, 260, cx + 140, 326)]
            glyph_contours[cp] = contours
            glyph_advances[cp] = max(int(round(b_adv * 0.72 * UNITS_PER_PX)), 240)
            continue

        # Compress uppercase slightly vertically so acute/circ/tilde fit cleanly inside ascender.
        sy = 0.86 if is_upper else 1.0
        base_c = _bitmap_to_contours(bmp, b_left=b_lb, b_top=b_top, scale_y=sy)
        x0, y0, x1, y1 = _contours_bounds(base_c)
        cx = (x0 + x1) * 0.5
        if chr(base_cp) == "i":
            # Drop the dot on lowercase 'i' before placing an accent above it.
            filtered = [c for c in base_c if _contours_bounds([c])[1] < int(y1 * 0.62)]
            if filtered:
                base_c = filtered
                x0, y0, x1, y1 = _contours_bounds(base_c)
                cx = (x0 + x1) * 0.5
        dia_c = _diacritic_contours(dia, cx, y1, y0, is_upper)
        glyph_contours[cp] = base_c + dia_c
        glyph_advances[cp] = max(int(round(b_adv * UNITS_PER_PX)), 120)

    # Order glyph names deterministically: .notdef, space, then sorted Unicode codepoints.
    def gname(cp: int) -> str:
        if cp == 0x20:
            return "space"
        return f"uni{cp:04X}"

    all_cps = [0x0020] + sorted(cp for cp in glyph_contours if cp != 0x0020)
    glyph_order = [".notdef"] + [gname(cp) for cp in all_cps]
    cmap = {cp: gname(cp) for cp in all_cps}

    fb = FontBuilder(UPM, isTTF=True)
    fb.setupGlyphOrder(glyph_order)
    fb.setupCharacterMap(cmap)

    glyf_table: dict[str, Any] = {}
    metrics: dict[str, tuple[int, int]] = {}

    # .notdef crisp hollow box
    pen = TTGlyphPen(None)
    for poly in (
        _ensure_winding([(80, 0), (520, 0), (520, 720), (80, 720)], True),
        _ensure_winding([(150, 70), (450, 70), (450, 650), (150, 650)], False),
    ):
        pen.moveTo(poly[0])
        for pt in poly[1:]:
            pen.lineTo(pt)
        pen.closePath()
    glyf_table[".notdef"] = pen.glyph()
    metrics[".notdef"] = (600, 80)

    # space
    glyf_table["space"] = TTGlyphPen(None).glyph()
    metrics["space"] = (glyph_advances[0x0020], 0)

    for cp in all_cps:
        if cp == 0x0020:
            continue
        name = gname(cp)
        contours = glyph_contours[cp]
        pen = TTGlyphPen(None)
        for poly in contours:
            if len(poly) < 3:
                continue
            pen.moveTo(poly[0])
            for pt in poly[1:]:
                pen.lineTo(pt)
            pen.closePath()
        glyf_table[name] = pen.glyph()
        x0, _y0, _x1, _y1 = _contours_bounds(contours)
        metrics[name] = (glyph_advances[cp], x0)

    fb.setupGlyf(glyf_table)
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=920, descent=-220, lineGap=60)
    fb.setupNameTable(
        {
            "familyName": "ReCode UI",
            "styleName": "Regular",
            "uniqueFontIdentifier": "ReCodeUI-Regular-1.0",
            "fullName": "ReCode UI Regular",
            "psName": "ReCodeUI-Regular",
            "version": "Version 1.0",
        }
    )
    fb.setupOS2(
        sTypoAscender=920,
        sTypoDescender=-220,
        sTypoLineGap=60,
        usWinAscent=980,
        usWinDescent=260,
        sxHeight=520,
        sCapHeight=720,
        fsSelection=0x40,  # REGULAR
    )
    fb.setupPost()

    out_ttf.parent.mkdir(parents=True, exist_ok=True)
    fb.save(str(out_ttf))

    # Validate written font cleanly with fontTools
    font = TTFont(str(out_ttf))
    cmap_back = font.getBestCmap()
    assert cmap_back is not None and ord("A") in cmap_back and ord("é") in cmap_back and ord("ç") in cmap_back
    return {
        "path": str(out_ttf),
        "bytes": out_ttf.stat().st_size,
        "total_glyphs": len(glyph_order),
        "ascii_count": sum(1 for cp in cmap_back if 0x20 <= cp <= 0x7E),
        "latin1_count": sum(1 for cp in cmap_back if cp in LATIN1_SPECS),
        "kana_count": sum(1 for cp in cmap_back if 0x3041 <= cp <= 0x30FA),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build ReCodeUI.ttf from the game's original TNFO sprite font.")
    parser.add_argument("--rom", type=Path, default=DEFAULT_ROM_PATH)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_TTF)
    args = parser.parse_args(argv)
    stats = build_font(args.rom, args.out)
    print(
        f"Built {stats['path']} ({stats['bytes']:,} bytes): "
        f"{stats['total_glyphs']} glyphs (ASCII={stats['ascii_count']}, "
        f"Latin-1 accented={stats['latin1_count']}, Kana={stats['kana_count']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
