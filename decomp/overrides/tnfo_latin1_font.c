/*
 * Native TNFO Latin-1 Accented Font Override for P10_EXE (0x00040000000AFC00)
 *
 * Hooks FontResource::init (0x00283E38) before PICA200 font textures are bound.
 * Keep/GlobalKeepRes.res#0.0 (TNFO v0x0101, 7,359 glyphs on 7 512x512 A4 sheets)
 * omits Latin-1 Supplement accented letters (U+00C0..U+00FF), causing missing
 * characters to render as U+3013 (Geta mark).
 *
 * Rather than shipping external font assets, this override reads the game's own
 * native base letter strokes from TNFO #0.0 at runtime, composites crisp native-
 * weight diacritics, writes them into verified unused >=15x15 Level-2 kanji slots
 * (0 occurrences across all 73,365 JP strings in ARCV0.BIN), and registers each
 * codepoint in TNFO's direct lookup table (tnfo + 0x1CC3C).
 *
 * DECODE_VANILLA=1 bypasses this override completely for 1:1 original execution.
 */

#ifndef _CRT_SECURE_NO_WARNINGS
#define _CRT_SECURE_NO_WARNINGS
#endif

#include <stdlib.h>
#include <string.h>
#include "overrides.h"

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#define TNFO_MAGIC          0x4F464E54u /* "TNFO" */
#define KCAP_MAGIC          0x5041434Bu /* "KCAP" */
#define TNFO_MAIN_VERSION   0x00000101u
#define TNFO_MAIN_MIN_CP    0x00000021u
#define TNFO_MAIN_MAX_CP    0x0000FFE5u
#define TNFO_MAIN_GLYPHS    7359u
#define TNFO_REC_BASE_OFF   0x0000006Cu
#define TNFO_CMAP_BASE_OFF  0x0001CC3Cu
#define TNFO_SHEET_STRIDE   0x00020000u /* 512x512 A4 (4 bits/texel) */
#define TNFO_SHEET_DIM      512u
#define TNFO_MAX_CELL       18u

enum {
    DIA_NONE = 0,
    DIA_ACUTE,
    DIA_GRAVE,
    DIA_CIRC,
    DIA_TILDE,
    DIA_UMLAUT,
    DIA_RING,
    DIA_CEDILLA,
    DIA_ORDINAL_BAR,
    DIA_INVERT_180
};

typedef struct Latin1Spec {
    uint16_t cp;
    uint8_t base_cp;
    uint8_t dia;
    uint8_t slot_idx_hi; /* unused; slot assigned from g_unused_slots[] */
} Latin1Spec;

/* Verified unused >=15x15 Level-2 JIS kanji slots in TNFO #0.0 (0 hits in 73,365 ROM strings). */
static const uint16_t g_unused_slots[] = {
    505u, 508u, 509u, 510u, 515u, 525u, 526u, 529u, 530u, 532u, 533u, 535u,
    538u, 540u, 545u, 550u, 566u, 568u, 569u, 570u, 571u, 572u, 573u, 575u,
    576u, 577u, 579u, 581u, 583u, 587u, 588u, 589u, 590u, 593u, 597u, 598u,
    599u, 603u, 608u, 610u, 611u, 613u, 614u, 616u, 617u, 622u, 625u, 627u,
    629u, 630u, 632u, 633u, 643u, 644u, 646u, 647u, 649u, 650u, 651u, 652u,
    653u, 654u, 656u, 657u
};

static const Latin1Spec g_latin1_specs[] = {
    /* Uppercase Latin-1 Supplement */
    { 0x00C0u, 'A', DIA_GRAVE,   0 },
    { 0x00C1u, 'A', DIA_ACUTE,   0 },
    { 0x00C2u, 'A', DIA_CIRC,    0 },
    { 0x00C3u, 'A', DIA_TILDE,   0 },
    { 0x00C4u, 'A', DIA_UMLAUT,  0 },
    { 0x00C5u, 'A', DIA_RING,    0 },
    { 0x00C7u, 'C', DIA_CEDILLA, 0 },
    { 0x00C8u, 'E', DIA_GRAVE,   0 },
    { 0x00C9u, 'E', DIA_ACUTE,   0 },
    { 0x00CAu, 'E', DIA_CIRC,    0 },
    { 0x00CBu, 'E', DIA_UMLAUT,  0 },
    { 0x00CCu, 'I', DIA_GRAVE,   0 },
    { 0x00CDu, 'I', DIA_ACUTE,   0 },
    { 0x00CEu, 'I', DIA_CIRC,    0 },
    { 0x00CFu, 'I', DIA_UMLAUT,  0 },
    { 0x00D1u, 'N', DIA_TILDE,   0 },
    { 0x00D2u, 'O', DIA_GRAVE,   0 },
    { 0x00D3u, 'O', DIA_ACUTE,   0 },
    { 0x00D4u, 'O', DIA_CIRC,    0 },
    { 0x00D5u, 'O', DIA_TILDE,   0 },
    { 0x00D6u, 'O', DIA_UMLAUT,  0 },
    { 0x00D9u, 'U', DIA_GRAVE,   0 },
    { 0x00DAu, 'U', DIA_ACUTE,   0 },
    { 0x00DBu, 'U', DIA_CIRC,    0 },
    { 0x00DCu, 'U', DIA_UMLAUT,  0 },
    { 0x00DDu, 'Y', DIA_ACUTE,   0 },
    /* Lowercase Latin-1 Supplement */
    { 0x00E0u, 'a', DIA_GRAVE,   0 },
    { 0x00E1u, 'a', DIA_ACUTE,   0 },
    { 0x00E2u, 'a', DIA_CIRC,    0 },
    { 0x00E3u, 'a', DIA_TILDE,   0 },
    { 0x00E4u, 'a', DIA_UMLAUT,  0 },
    { 0x00E5u, 'a', DIA_RING,    0 },
    { 0x00E7u, 'c', DIA_CEDILLA, 0 },
    { 0x00E8u, 'e', DIA_GRAVE,   0 },
    { 0x00E9u, 'e', DIA_ACUTE,   0 },
    { 0x00EAu, 'e', DIA_CIRC,    0 },
    { 0x00EBu, 'e', DIA_UMLAUT,  0 },
    { 0x00ECu, 'i', DIA_GRAVE,   0 },
    { 0x00EDu, 'i', DIA_ACUTE,   0 },
    { 0x00EEu, 'i', DIA_CIRC,    0 },
    { 0x00EFu, 'i', DIA_UMLAUT,  0 },
    { 0x00F1u, 'n', DIA_TILDE,   0 },
    { 0x00F2u, 'o', DIA_GRAVE,   0 },
    { 0x00F3u, 'o', DIA_ACUTE,   0 },
    { 0x00F4u, 'o', DIA_CIRC,    0 },
    { 0x00F5u, 'o', DIA_TILDE,   0 },
    { 0x00F6u, 'o', DIA_UMLAUT,  0 },
    { 0x00F9u, 'u', DIA_GRAVE,   0 },
    { 0x00FAu, 'u', DIA_ACUTE,   0 },
    { 0x00FBu, 'u', DIA_CIRC,    0 },
    { 0x00FCu, 'u', DIA_UMLAUT,  0 },
    { 0x00FDu, 'y', DIA_ACUTE,   0 },
    { 0x00FFu, 'y', DIA_UMLAUT,  0 },
    /* Portuguese / Spanish punctuation & ordinals */
    { 0x00AAu, 'a', DIA_ORDINAL_BAR, 0 },
    { 0x00BAu, 'o', DIA_ORDINAL_BAR, 0 },
    { 0x00A1u, '!', DIA_INVERT_180,  0 },
    { 0x00BFu, '?', DIA_INVERT_180,  0 }
};

static int tnfo_is_vanilla_live(void) {
    char buf[32];
#ifdef _WIN32
    DWORD len = GetEnvironmentVariableA("DECODE_VANILLA", buf, (DWORD)sizeof(buf));
    if (len > 0u && len < (DWORD)sizeof(buf) && !(len == 1u && buf[0] == '0')) {
        return 1;
    }
    return 0;
#else
    const char *v = getenv("DECODE_VANILLA");
    return (v != NULL && v[0] != '\0' && !(v[0] == '0' && v[1] == '\0'));
#endif
}

static uint32_t tnfo_morton_512(uint32_t x, uint32_t y) {
    uint32_t tx = x >> 3;
    uint32_t ty = y >> 3;
    uint32_t px = x & 7u;
    uint32_t py = y & 7u;
    uint32_t inside =
        ((px & 1u) << 0) | ((py & 1u) << 1) |
        (((px >> 1) & 1u) << 2) | (((py >> 1) & 1u) << 3) |
        (((px >> 2) & 1u) << 4) | (((py >> 2) & 1u) << 5);
    return ((ty * (TNFO_SHEET_DIM >> 3)) + tx) * 64u + inside;
}

static uint8_t tnfo_get_a4(Context *ctx, uint32_t sheet_va, uint32_t x, uint32_t v) {
    if (x >= TNFO_SHEET_DIM || v >= TNFO_SHEET_DIM) {
        return 0u;
    }
    uint32_t ry = (TNFO_SHEET_DIM - 1u) - v;
    uint32_t ti = tnfo_morton_512(x, ry);
    uint8_t byte = mem_read8(ctx, sheet_va + (ti >> 1));
    return (uint8_t)((ti & 1u) ? (byte >> 4) : (byte & 0xFu));
}

static void tnfo_set_a4(Context *ctx, uint32_t sheet_va, uint32_t x, uint32_t v, uint8_t val) {
    if (x >= TNFO_SHEET_DIM || v >= TNFO_SHEET_DIM) {
        return;
    }
    uint32_t ry = (TNFO_SHEET_DIM - 1u) - v;
    uint32_t ti = tnfo_morton_512(x, ry);
    uint32_t addr = sheet_va + (ti >> 1);
    uint8_t byte = mem_read8(ctx, addr);
    if (ti & 1u) {
        byte = (uint8_t)((byte & 0x0Fu) | ((val & 0xFu) << 4));
    } else {
        byte = (uint8_t)((byte & 0xF0u) | (val & 0xFu));
    }
    mem_write8(ctx, addr, byte);
}

static void tnfo_stamp_max(uint8_t buf[TNFO_MAX_CELL][TNFO_MAX_CELL], uint32_t w, uint32_t h, int x, int y, uint8_t a) {
    if (x >= 0 && y >= 0 && (uint32_t)x < w && (uint32_t)y < h) {
        if (a > buf[y][x]) {
            buf[y][x] = a;
        }
    }
}

static void tnfo_draw_diacritic(
    uint8_t buf[TNFO_MAX_CELL][TNFO_MAX_CELL],
    uint32_t w,
    uint32_t h,
    uint8_t dia,
    int cx,
    int top_y,
    int bot_y
) {
    switch (dia) {
        case DIA_ACUTE:
            tnfo_stamp_max(buf, w, h, cx + 1, top_y,     15u);
            tnfo_stamp_max(buf, w, h, cx + 2, top_y,     10u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 1, 15u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 1, 11u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y + 2, 13u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 2, 10u);
            break;
        case DIA_GRAVE:
            tnfo_stamp_max(buf, w, h, cx - 2, top_y,     10u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y,     15u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y + 1, 11u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 1, 15u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 2, 10u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 2, 13u);
            break;
        case DIA_CIRC:
            tnfo_stamp_max(buf, w, h, cx,     top_y,     15u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx - 2, top_y + 2, 12u);
            tnfo_stamp_max(buf, w, h, cx + 2, top_y + 2, 12u);
            break;
        case DIA_TILDE:
            tnfo_stamp_max(buf, w, h, cx - 2, top_y + 1, 13u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y,     15u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 1, 15u);
            tnfo_stamp_max(buf, w, h, cx + 2, top_y,     13u);
            break;
        case DIA_UMLAUT:
            tnfo_stamp_max(buf, w, h, cx - 2, top_y + 1, 15u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y + 1, 9u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 1, 9u);
            tnfo_stamp_max(buf, w, h, cx + 2, top_y + 1, 15u);
            break;
        case DIA_RING:
            tnfo_stamp_max(buf, w, h, cx,     top_y,     14u);
            tnfo_stamp_max(buf, w, h, cx - 1, top_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx + 1, top_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx,     top_y + 2, 14u);
            break;
        case DIA_CEDILLA:
            tnfo_stamp_max(buf, w, h, cx,     bot_y,     15u);
            tnfo_stamp_max(buf, w, h, cx + 1, bot_y + 1, 14u);
            tnfo_stamp_max(buf, w, h, cx,     bot_y + 2, 15u);
            tnfo_stamp_max(buf, w, h, cx - 1, bot_y + 2, 12u);
            break;
        case DIA_ORDINAL_BAR:
            for (int dx = -2; dx <= 2; ++dx) {
                tnfo_stamp_max(buf, w, h, cx + dx, bot_y, 14u);
            }
            break;
        default:
            break;
    }
}

static void tnfo_patch_latin1(Context *ctx, uint32_t kcap_va, uint32_t vram_va) {
    if (kcap_va == 0u || vram_va == 0u) {
        return;
    }
    if (mem_read32(ctx, kcap_va) != KCAP_MAGIC) {
        return;
    }
    uint32_t flags = mem_read32(ctx, kcap_va + 0x0Cu);
    uint32_t count = mem_read32(ctx, kcap_va + 0x10u);
    uint32_t tbl_off = mem_read32(ctx, kcap_va + 0x18u);
    if (count < 2u || tbl_off == 0u) {
        return;
    }
    uint32_t off0 = mem_read32(ctx, kcap_va + tbl_off);
    if (off0 == 0u && (flags & 1u) == 0u) {
        return;
    }
    uint32_t tnfo_va = kcap_va + off0;
    if (mem_read32(ctx, tnfo_va) != TNFO_MAGIC) {
        return;
    }
    if (mem_read32(ctx, tnfo_va + 0x04u) != TNFO_MAIN_VERSION ||
        mem_read32(ctx, tnfo_va + 0x14u) != TNFO_MAIN_MIN_CP ||
        mem_read32(ctx, tnfo_va + 0x18u) != TNFO_MAIN_MAX_CP ||
        mem_read32(ctx, tnfo_va + 0x30u) != TNFO_MAIN_GLYPHS) {
        return;
    }

    /* Idempotency guard: if 'é' (0xE9) is already mapped, TNFO #0.0 was patched. */
    uint32_t cmap_base = tnfo_va + TNFO_CMAP_BASE_OFF;
    uint32_t rec_base = tnfo_va + TNFO_REC_BASE_OFF;
    if (mem_read16(ctx, cmap_base + (0x00E9u - TNFO_MAIN_MIN_CP) * 2u) != 0xFFFFu) {
        return;
    }

    uint32_t num_specs = (uint32_t)(sizeof(g_latin1_specs) / sizeof(g_latin1_specs[0]));
    uint32_t num_slots = (uint32_t)(sizeof(g_unused_slots) / sizeof(g_unused_slots[0]));
    if (num_specs > num_slots) {
        num_specs = num_slots;
    }

    /* Snapshot base letter images before touching any sheet texels. */
    for (uint32_t i = 0u; i < num_specs; ++i) {
        const Latin1Spec *spec = &g_latin1_specs[i];
        uint16_t cp = spec->cp;
        if (cp < TNFO_MAIN_MIN_CP || cp > TNFO_MAIN_MAX_CP) {
            continue;
        }
        uint16_t existing = mem_read16(ctx, cmap_base + (cp - TNFO_MAIN_MIN_CP) * 2u);
        if (existing != 0xFFFFu) {
            continue;
        }

        uint16_t base_idx = mem_read16(ctx, cmap_base + ((uint32_t)spec->base_cp - TNFO_MAIN_MIN_CP) * 2u);
        if (base_idx == 0xFFFFu || base_idx >= TNFO_MAIN_GLYPHS) {
            continue;
        }
        uint32_t b_rec_va = rec_base + (uint32_t)base_idx * 16u;
        uint8_t b_sh = mem_read8(ctx, b_rec_va + 0u);
        int8_t b_lb = (int8_t)mem_read8(ctx, b_rec_va + 2u);
        int8_t b_top = (int8_t)mem_read8(ctx, b_rec_va + 3u);
        uint8_t b_w = mem_read8(ctx, b_rec_va + 4u);
        uint8_t b_adv = mem_read8(ctx, b_rec_va + 6u);
        uint16_t b_u0 = mem_read16(ctx, b_rec_va + 8u);
        uint16_t b_u1 = mem_read16(ctx, b_rec_va + 10u);
        uint16_t b_v1 = mem_read16(ctx, b_rec_va + 12u);
        uint16_t b_v0 = mem_read16(ctx, b_rec_va + 14u);

        uint32_t bx0 = (uint32_t)(b_u0 + 1u) >> 6;
        uint32_t bx1 = (uint32_t)(b_u1 + 1u) >> 6;
        uint32_t bvb = (uint32_t)(b_v0 + 1u) >> 6;
        uint32_t bvt = (uint32_t)(b_v1 + 1u) >> 6;
        uint32_t src_w = bx1 > bx0 ? (bx1 - bx0) : 0u;
        uint32_t src_h = bvt > bvb ? (bvt - bvb) : 0u;
        if (src_w == 0u || src_h == 0u || src_w > TNFO_MAX_CELL || src_h > TNFO_MAX_CELL) {
            continue;
        }

        uint16_t slot = g_unused_slots[i];
        uint32_t s_rec_va = rec_base + (uint32_t)slot * 16u;
        uint8_t s_sh = mem_read8(ctx, s_rec_va + 0u);
        uint16_t s_u0 = mem_read16(ctx, s_rec_va + 8u);
        uint16_t s_u1 = mem_read16(ctx, s_rec_va + 10u);
        uint16_t s_v1 = mem_read16(ctx, s_rec_va + 12u);
        uint16_t s_v0 = mem_read16(ctx, s_rec_va + 14u);
        uint32_t sx0 = (uint32_t)(s_u0 + 1u) >> 6;
        uint32_t sx1 = (uint32_t)(s_u1 + 1u) >> 6;
        uint32_t svb = (uint32_t)(s_v0 + 1u) >> 6;
        uint32_t svt = (uint32_t)(s_v1 + 1u) >> 6;
        uint32_t dst_cap_w = sx1 > sx0 ? (sx1 - sx0) : 0u;
        uint32_t dst_cap_h = svt > svb ? (svt - svb) : 0u;
        if (dst_cap_w < 15u || dst_cap_h < 15u) {
            continue;
        }

        uint32_t b_sheet_va = vram_va + (uint32_t)b_sh * TNFO_SHEET_STRIDE;
        uint32_t s_sheet_va = vram_va + (uint32_t)s_sh * TNFO_SHEET_STRIDE;

        uint8_t src_px[TNFO_MAX_CELL][TNFO_MAX_CELL];
        uint8_t out_px[TNFO_MAX_CELL][TNFO_MAX_CELL];
        memset(src_px, 0, sizeof(src_px));
        memset(out_px, 0, sizeof(out_px));

        /* Read top-down rows of base letter: y=0 is top (v=bvt-1), y=src_h-1 is bottom (v=bvb). */
        for (uint32_t y = 0u; y < src_h; ++y) {
            uint32_t v = (bvt - 1u) - y;
            for (uint32_t x = 0u; x < src_w; ++x) {
                src_px[y][x] = tnfo_get_a4(ctx, b_sheet_va, bx0 + x, v);
            }
        }

        /* Compute cell layout keeping exact native baseline (top_offset = ascent above baseline). */
        uint32_t out_w = src_w < 6u ? 6u : src_w;
        if (out_w > dst_cap_w) {
            out_w = dst_cap_w;
        }
        uint32_t pad_x = (out_w > src_w) ? ((out_w - src_w) / 2u) : 0u;
        uint32_t out_h = 15u;
        int8_t out_top = b_top;
        int cx = (int)(out_w / 2u);
        int is_upper = (spec->base_cp >= 'A' && spec->base_cp <= 'Z');

        if (spec->dia == DIA_CEDILLA) {
            /* Copy base 'C'/'c' at top; draw 3px cedilla beneath baseline inside 15px cell. */
            uint32_t copy_h = src_h <= 12u ? src_h : 12u;
            for (uint32_t y = 0u; y < copy_h; ++y) {
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[y][x + pad_x] = src_px[y][x];
                }
            }
            if (is_upper) {
                /* Shift 'C' up by 1px to fit cedilla cleanly in 15px height. */
                memset(out_px, 0, sizeof(out_px));
                for (uint32_t y = 0u; y < 12u && y < src_h; ++y) {
                    for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                        uint32_t sy = (y >= 6u && y + 1u < src_h) ? (y + 1u) : y;
                        out_px[y][x + pad_x] = src_px[sy][x];
                    }
                }
                tnfo_draw_diacritic(out_px, out_w, out_h, DIA_CEDILLA, cx, 0, 12);
                out_top = (int8_t)(b_top);
            } else {
                tnfo_draw_diacritic(out_px, out_w, out_h, DIA_CEDILLA, cx, 0, 10);
                out_top = b_top;
            }
        } else if (spec->dia == DIA_ORDINAL_BAR) {
            /* Ordinal 'ª'/'º': slightly raised compact base letter + crisp underline bar. */
            for (uint32_t y = 0u; y < 8u && y + 2u < src_h; ++y) {
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[y][x + pad_x] = src_px[y + 2u][x];
                }
            }
            tnfo_draw_diacritic(out_px, out_w, out_h, DIA_ORDINAL_BAR, cx, 0, 9);
            out_top = 12;
        } else if (spec->dia == DIA_INVERT_180) {
            /* Spanish inverted '¡'/'¿': rotate native '!'/'?' by 180 deg and drop 2px below baseline. */
            out_h = src_h;
            for (uint32_t y = 0u; y < src_h && y < out_h; ++y) {
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[y][x + pad_x] = src_px[(src_h - 1u) - y][(src_w - 1u) - x];
                }
            }
            out_top = (int8_t)(b_top - 2);
        } else if (spec->base_cp == 'i') {
            /* Dotless 'i' stem from rows 4..13 shifted into y=4..14, diacritic in y=0..2. */
            for (uint32_t y = 4u; y < src_h && y < out_h; ++y) {
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[y][x + pad_x] = src_px[y][x];
                }
            }
            tnfo_draw_diacritic(out_px, out_w, out_h, spec->dia, cx, 0, 0);
            out_top = (int8_t)(b_top + 1);
        } else if (is_upper) {
            /* Compact capital by trimming 2 middle stem rows so diacritic sits cleanly at y=0..2. */
            uint32_t dst_y = 4u;
            for (uint32_t sy = 0u; sy < src_h && dst_y < out_h; ++sy) {
                if (sy == 4u || sy == 8u) {
                    continue;
                }
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[dst_y][x + pad_x] = src_px[sy][x];
                }
                ++dst_y;
            }
            tnfo_draw_diacritic(out_px, out_w, out_h, spec->dia, cx, 0, 0);
            out_top = (int8_t)(b_top + 2);
        } else {
            /* Lowercase ('a','e','n','o','u','y'): preserve full native strokes beneath accent. */
            uint32_t y_shift = (src_h <= 11u) ? 4u : 1u;
            for (uint32_t sy = 0u; sy < src_h && (sy + y_shift) < out_h; ++sy) {
                for (uint32_t x = 0u; x < src_w && (x + pad_x) < out_w; ++x) {
                    out_px[sy + y_shift][x + pad_x] = src_px[sy][x];
                }
            }
            tnfo_draw_diacritic(out_px, out_w, out_h, spec->dia, cx, 0, 0);
            out_top = (int8_t)(b_top + (int8_t)y_shift);
        }

        /* Clear the entire target slot cell, then write top-down into A4 sheet. */
        for (uint32_t v = svb; v < svt; ++v) {
            for (uint32_t x = sx0; x < sx1; ++x) {
                tnfo_set_a4(ctx, s_sheet_va, x, v, 0u);
            }
        }
        for (uint32_t y = 0u; y < out_h; ++y) {
            uint32_t v = (svt - 1u) - y;
            for (uint32_t x = 0u; x < out_w; ++x) {
                if (out_px[y][x] != 0u) {
                    tnfo_set_a4(ctx, s_sheet_va, sx0 + x, v, out_px[y][x]);
                }
            }
        }

        /* Update 16-byte TNFO glyph record and register codepoint in direct cmap table. */
        uint32_t out_x1 = sx0 + out_w;
        uint32_t out_vb = svt - out_h;
        uint16_t nu0 = (uint16_t)(sx0 > 0u ? (sx0 * 64u - 1u) : 0u);
        uint16_t nu1 = (uint16_t)(out_x1 > 0u ? (out_x1 * 64u - 1u) : 0u);
        uint16_t nv1 = (uint16_t)(svt > 0u ? (svt * 64u - 1u) : 0u);
        uint16_t nv0 = (uint16_t)(out_vb > 0u ? (out_vb * 64u - 1u) : 0u);

        int8_t new_lb = (int8_t)(b_lb - (int8_t)pad_x);
        uint8_t new_w = (uint8_t)(b_w + pad_x * 2u > out_w ? out_w : (b_w + pad_x * 2u));

        mem_write8(ctx, s_rec_va + 2u, (uint8_t)new_lb);
        mem_write8(ctx, s_rec_va + 3u, (uint8_t)out_top);
        mem_write8(ctx, s_rec_va + 4u, new_w);
        mem_write8(ctx, s_rec_va + 5u, (uint8_t)out_h);
        mem_write8(ctx, s_rec_va + 6u, b_adv);
        mem_write16(ctx, s_rec_va + 8u, nu0);
        mem_write16(ctx, s_rec_va + 10u, nu1);
        mem_write16(ctx, s_rec_va + 12u, nv1);
        mem_write16(ctx, s_rec_va + 14u, nv0);
        mem_write16(ctx, cmap_base + (cp - TNFO_MAIN_MIN_CP) * 2u, slot);
    }
}

/* FontResource::init(FontResource *self, const void *kcap, const void *vram_sheets) */
RECOMP_OVERRIDE(0x00283E38) {
    (void)&vfp_vector;
    if (!tnfo_is_vanilla_live()) {
        tnfo_patch_latin1(ctx, ctx->r[1], ctx->r[2]);
    }
    TAIL_CALL(RECOMP_ORIGINAL(0x00283E38));
}
