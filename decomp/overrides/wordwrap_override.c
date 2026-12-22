/*
 * Native TNFO #0.0 Proportional Pixel-Width Word-Wrap Guard for P10_EXE (0x00040000000AFC00)
 *
 * Hooks TextBox::layoutText (0x002AF9B8) before P10_EXE expands tags and lays out glyph quads
 * in 0x0028062C / 0x002D2EC4. In the original Japanese release, TextBox::layoutText hardcodes
 * target_width = -1.0f (0x002AFC94) and wraps exclusively on explicit '\n' (0x000A) code units.
 *
 * When translated lines, expanded <n1000>/<n1001> names, or dynamic controller button tokens
 * exceed the active UI container's inner pixel budget (306 px for Camp_Talk story boxes,
 * 284 px for BattleEvent tutorial boxes and compact panels), this guard converts the last
 * preceding ASCII space (0x0020) on that line into '\n' (0x000A) in-place inside TextBox's
 * owned String16 heap buffer (or a temporary scratch buffer if unowned), preserving exact
 * string length and all <...> control tags.
 *
 * Runtime controls:
 *   DECODE_VANILLA=1          Bypass completely for 1:1 original console behavior.
 *   DECODE_NO_WORDWRAP=1      Disable runtime word-wrap guard individually.
 *   DECODE_WORDWRAP_WIDTH=N   Optional float pixel budget override for diagnostics.
 */

#ifndef _CRT_SECURE_NO_WARNINGS
#define _CRT_SECURE_NO_WARNINGS
#endif

#include <math.h>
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

#define WW_TNFO_MAGIC            0x4F464E54u /* "TNFO" */
#define WW_TNFO_REC_BASE_OFF     0x0000006Cu
#define WW_TNFO_CMAP_BASE_OFF    0x0001CC3Cu
#define WW_FONT_MGR_GLOBAL_VA    0x00525DA4u
#define WW_TELOP_MGR_GLOBAL_VA   0x004E9CE8u
#define WW_SAVE_STATE_BASE_VA    0x004FB678u
#define WW_MAX_TEXT_UNITS        2048u
#define WW_CAMP_TALK_BUDGET_PX   306.0f
#define WW_COMPACT_BOX_BUDGET_PX 284.0f

/* Exact ASCII (0x20..0x7E) advance widths extracted from Keep/GlobalKeepRes.res#0.0 (TNFO v0x0101). */
static const uint8_t kTnfoAsciiAdv[95] = {
     5,  5,  5,  9, 10, 13, 12,  5,  6,  6,  7, 10,  4,  7,  4,  5,
    10, 10, 10, 10, 10, 10, 10, 10, 10, 10,  4,  4,  8, 10,  8,  9,
    13, 11, 11, 11, 12, 10, 10, 12, 12,  4,  9, 10, 10, 14, 12, 13,
    11, 13, 11, 10, 11, 12, 11, 15, 11, 11, 10,  6,  6,  6,  9,  7,
     5,  9,  9,  8, 10,  9,  6,  9,  9,  4,  4,  8,  4, 14,  9,  9,
     9, 10,  6,  8,  6,  9,  8, 13,  9,  9,  8,  5,  5,  5,  9
};

static int ww_read_env(const char *name, char *buf, size_t cap) {
    if (cap == 0u) return 0;
    buf[0] = '\0';
#ifdef _WIN32
    DWORD len = GetEnvironmentVariableA(name, buf, (DWORD)cap);
    if (len > 0u && len < (DWORD)cap) {
        return buf[0] != '\0';
    }
#endif
    const char *v = getenv(name);
    if (v != NULL && v[0] != '\0') {
        size_t n = strlen(v);
        if (n < cap) {
            memcpy(buf, v, n + 1u);
            return 1;
        }
    }
    return 0;
}

static int ww_env_truthy(const char *name) {
    char buf[32];
    if (!ww_read_env(name, buf, sizeof(buf))) {
        return 0;
    }
    if (strcmp(buf, "0") == 0 || strcmp(buf, "false") == 0 || strcmp(buf, "FALSE") == 0) {
        return 0;
    }
    return 1;
}

static ALWAYS_INLINE float ww_read_f32(Context *ctx, uint32_t addr) {
    uint32_t bits = mem_read32(ctx, addr);
    float val;
    memcpy(&val, &bits, sizeof(val));
    return val;
}

static int ww_page_readable(Context *ctx, uint32_t addr) {
    uint8_t *const *rpages = READ_PAGES(ctx);
    if (rpages != NULL && rpages[addr >> 12] != NULL) {
        return 1;
    }
    return ctx->host != NULL && ctx->host->read16 != NULL;
}

static int ww_range_writable(Context *ctx, uint32_t addr, uint32_t byte_len) {
    if (byte_len == 0u) return 0;
    uint8_t *const *wpages = WRITE_PAGES(ctx);
    if (wpages != NULL) {
        uint32_t p0 = addr >> 12;
        uint32_t p1 = (addr + byte_len - 1u) >> 12;
        for (uint32_t p = p0; p <= p1; ++p) {
            if (wpages[p] == NULL) {
                return ctx->host != NULL && ctx->host->write16 != NULL;
            }
        }
        return 1;
    }
    return ctx->host != NULL && ctx->host->write16 != NULL;
}

static uint32_t ww_resolve_tnfo(Context *ctx, uint32_t tb) {
    uint32_t font_res = mem_read32(ctx, tb + 0x94u);
    if (font_res == 0u && ww_page_readable(ctx, WW_FONT_MGR_GLOBAL_VA + 0x0Cu)) {
        uint32_t mgr = mem_read32(ctx, WW_FONT_MGR_GLOBAL_VA + 0x0Cu);
        if (mgr != 0u) {
            font_res = mgr + 0x4Cu;
        }
    }
    if (font_res == 0u || !ww_page_readable(ctx, font_res + 0x04u)) {
        return 0u;
    }
    uint32_t tnfo_va = mem_read32(ctx, font_res + 0x04u);
    if (tnfo_va == 0u || !ww_page_readable(ctx, tnfo_va + 0x34u)) {
        return 0u;
    }
    if (mem_read32(ctx, tnfo_va) != WW_TNFO_MAGIC) {
        return 0u;
    }
    return tnfo_va;
}

static uint8_t ww_fallback_latin1_base(uint16_t cp) {
    if (cp >= 0x00C0u && cp <= 0x00C5u) return 'A';
    if (cp == 0x00C7u) return 'C';
    if (cp >= 0x00C8u && cp <= 0x00CBu) return 'E';
    if (cp >= 0x00CCu && cp <= 0x00CFu) return 'I';
    if (cp == 0x00D1u) return 'N';
    if (cp >= 0x00D2u && cp <= 0x00D6u) return 'O';
    if (cp >= 0x00D9u && cp <= 0x00DCu) return 'U';
    if (cp == 0x00DDu) return 'Y';
    if (cp >= 0x00E0u && cp <= 0x00E5u) return 'a';
    if (cp == 0x00E7u) return 'c';
    if (cp >= 0x00E8u && cp <= 0x00EBu) return 'e';
    if (cp >= 0x00ECu && cp <= 0x00EFu) return 'i';
    if (cp == 0x00F1u) return 'n';
    if (cp >= 0x00F2u && cp <= 0x00F6u) return 'o';
    if (cp >= 0x00F9u && cp <= 0x00FCu) return 'u';
    if (cp == 0x00FDu || cp == 0x00FFu) return 'y';
    if (cp == 0x00AAu) return 'a';
    if (cp == 0x00BAu) return 'o';
    return 0u;
}

/* Matches P10_EXE glyph advance math in 0x002D2EC4 (0x002D2F5C..0x002D39A4). */
static float ww_char_advance(
    Context *ctx,
    uint32_t tnfo_va,
    uint32_t min_cp,
    uint32_t max_cp,
    uint32_t num_glyphs,
    uint32_t sp_w,
    uint32_t fwsp_w,
    float scale,
    float letter_spacing,
    uint16_t cp
) {
    if (cp == 0x0020u) {
        return (float)sp_w * scale + letter_spacing;
    }
    if (cp == 0x3000u) {
        return (float)fwsp_w * scale + letter_spacing;
    }
    if (tnfo_va != 0u && cp >= min_cp && cp <= max_cp) {
        uint32_t cmap_addr = tnfo_va + WW_TNFO_CMAP_BASE_OFF + ((uint32_t)cp - min_cp) * 2u;
        if (ww_page_readable(ctx, cmap_addr)) {
            uint16_t slot = mem_read16(ctx, cmap_addr);
            if (slot != 0xFFFFu && (uint32_t)slot < num_glyphs) {
                uint32_t rec_addr = tnfo_va + WW_TNFO_REC_BASE_OFF + (uint32_t)slot * 16u + 6u;
                if (ww_page_readable(ctx, rec_addr)) {
                    uint8_t b_adv = mem_read8(ctx, rec_addr);
                    return (float)b_adv * scale + letter_spacing;
                }
            }
        }
    }
    if (cp >= 0x0020u && cp <= 0x007Eu) {
        return (float)kTnfoAsciiAdv[cp - 0x0020u] * scale + letter_spacing;
    }
    uint8_t base = ww_fallback_latin1_base(cp);
    if (base >= 0x0020u && base <= 0x007Eu) {
        return (float)kTnfoAsciiAdv[base - 0x0020u] * scale + letter_spacing;
    }
    return 14.0f * scale + letter_spacing;
}

static float ww_measure_name_tag(
    Context *ctx,
    uint32_t tag_num,
    uint32_t tnfo_va,
    uint32_t min_cp,
    uint32_t max_cp,
    uint32_t num_glyphs,
    uint32_t sp_w,
    uint32_t fwsp_w,
    float scale,
    float letter_spacing
) {
    /* <n1000> reads Tamer name at 0x004FB678 (0x002B0424); <n1001> reads Partner name. */
    if (tag_num == 1000u && ww_page_readable(ctx, WW_SAVE_STATE_BASE_VA)) {
        float w = 0.0f;
        uint32_t chars = 0u;
        while (chars < 12u && ww_page_readable(ctx, WW_SAVE_STATE_BASE_VA + chars * 2u)) {
            uint16_t ch = mem_read16(ctx, WW_SAVE_STATE_BASE_VA + chars * 2u);
            if (ch == 0u) break;
            w += ww_char_advance(
                ctx, tnfo_va, min_cp, max_cp, num_glyphs, sp_w, fwsp_w, scale, letter_spacing, ch
            );
            ++chars;
        }
        if (chars > 0u) {
            return w;
        }
    }
    /* Conservative 7-character Latin name placeholder (~64 px at scale 1.0). */
    return 64.0f * scale + 6.0f * letter_spacing;
}

/* TextBox::layoutText(TextBox *self, uint32_t mode) @ 0x002AF9B8 (ARM) */
RECOMP_OVERRIDE(0x002AF9B8) {
    (void)&vfp_vector;
    if (ww_env_truthy("DECODE_VANILLA") || ww_env_truthy("DECODE_NO_WORDWRAP")) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    uint32_t tb = ctx->r[0];
    if (tb == 0u || !ww_page_readable(ctx, tb + 0xE8u)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    /* Skip 1-line horizontal scrolling Telop bottom-bar tickers (0x003E90EC, g_TelopMgr @ 0x004E9CE8). */
    uint32_t caller_lr = ctx->r[14] & ~1u;
    if (caller_lr >= 0x003E8F00u && caller_lr < 0x003E9400u) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }
    if (ww_page_readable(ctx, WW_TELOP_MGR_GLOBAL_VA + 0x0Cu) &&
        mem_read32(ctx, WW_TELOP_MGR_GLOBAL_VA + 0x0Cu) == tb) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    uint32_t cap = mem_read32(ctx, tb + 0x9Cu);
    uint32_t len = mem_read32(ctx, tb + 0xA0u);
    uint32_t ptr = mem_read32(ctx, tb + 0xA4u);
    if (len < 16u || len > WW_MAX_TEXT_UNITS || ptr == 0u || !ww_page_readable(ctx, ptr)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    uint32_t tnfo_va = ww_resolve_tnfo(ctx, tb);
    uint32_t sp_w = 5u;
    uint32_t fwsp_w = 14u;
    uint32_t h1c = 14u;
    uint32_t min_cp = 0x0021u;
    uint32_t max_cp = 0xFFE5u;
    uint32_t num_glyphs = 7359u;

    if (tnfo_va != 0u) {
        sp_w = mem_read16(ctx, tnfo_va + 0x10u);
        fwsp_w = mem_read16(ctx, tnfo_va + 0x12u);
        min_cp = mem_read32(ctx, tnfo_va + 0x14u);
        max_cp = mem_read32(ctx, tnfo_va + 0x18u);
        h1c = mem_read16(ctx, tnfo_va + 0x1Cu);
        num_glyphs = mem_read32(ctx, tnfo_va + 0x30u);
        if (h1c == 0u) h1c = 14u;
    }

    float font_size_px = ww_read_f32(ctx, tb + 0xC0u);
    if (!(isfinite(font_size_px) && font_size_px > 0.0f)) {
        font_size_px = (float)h1c;
    }
    float letter_spacing = ww_read_f32(ctx, tb + 0xC4u);
    if (!isfinite(letter_spacing)) {
        letter_spacing = 0.0f;
    }
    float scale = font_size_px / (float)h1c;

    int is_camp_talk = (mem_read8(ctx, tb + 0xE7u) != 0u && mem_read8(ctx, tb + 0xE8u) != 0u);
    float max_line_px = is_camp_talk ? WW_CAMP_TALK_BUDGET_PX : WW_COMPACT_BOX_BUDGET_PX;

    char width_override[32];
    if (ww_read_env("DECODE_WORDWRAP_WIDTH", width_override, sizeof(width_override))) {
        float custom = (float)atof(width_override);
        if (isfinite(custom) && custom >= 60.0f && custom <= 1000.0f) {
            max_line_px = custom;
        }
    }

    uint16_t units[WW_MAX_TEXT_UNITS + 1u];
    uint32_t actual_len = 0u;
    for (uint32_t i = 0u; i < len; ++i) {
        if (!ww_page_readable(ctx, ptr + i * 2u)) {
            TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
        }
        uint16_t cu = mem_read16(ctx, ptr + i * 2u);
        units[i] = cu;
        if (cu == 0u) {
            break;
        }
        actual_len = i + 1u;
    }
    units[actual_len] = 0u;

    int modified = 0;
    float line_px = 0.0f;
    float width_after_space = 0.0f;
    int32_t last_space_idx = -1;

    for (uint32_t i = 0u; i < actual_len; ++i) {
        uint16_t cu = units[i];
        if (cu == 0x000Au || cu == 0x000Du) {
            line_px = 0.0f;
            width_after_space = 0.0f;
            last_space_idx = -1;
            continue;
        }
        if (cu == 0x003Cu) { /* '<' control tag */
            uint32_t close = i + 1u;
            while (close < actual_len && units[close] != 0x003Eu) {
                ++close;
            }
            if (close < actual_len && units[close] == 0x003Eu) {
                uint32_t body_len = close - (i + 1u);
                if (body_len == 1u && units[i + 1u] == 0x0070u) { /* <p> page break */
                    line_px = 0.0f;
                    width_after_space = 0.0f;
                    last_space_idx = -1;
                } else if (body_len >= 2u && units[i + 1u] == 0x006Eu) { /* <nXXXX> name tag */
                    uint32_t num = 0u;
                    for (uint32_t k = i + 2u; k < close; ++k) {
                        if (units[k] >= '0' && units[k] <= '9') {
                            num = num * 10u + (uint32_t)(units[k] - '0');
                        }
                    }
                    float tag_w = ww_measure_name_tag(
                        ctx, num, tnfo_va, min_cp, max_cp, num_glyphs, sp_w, fwsp_w, scale, letter_spacing
                    );
                    line_px += tag_w;
                    if (last_space_idx >= 0) {
                        width_after_space += tag_w;
                    }
                    if (line_px > max_line_px && last_space_idx >= 0) {
                        units[last_space_idx] = 0x000Au;
                        modified = 1;
                        line_px = width_after_space;
                        width_after_space = 0.0f;
                        last_space_idx = -1;
                    }
                } else if (body_len >= 2u && (units[i + 1u] == 0x0072u || units[i + 1u] == 0x0052u)) {
                    /* <rBASE,RUBY>: measure BASE characters prior to ',' */
                    float ruby_w = 0.0f;
                    for (uint32_t k = i + 2u; k < close && units[k] != 0x002Cu; ++k) {
                        ruby_w += ww_char_advance(
                            ctx, tnfo_va, min_cp, max_cp, num_glyphs, sp_w, fwsp_w, scale, letter_spacing, units[k]
                        );
                    }
                    line_px += ruby_w;
                    if (last_space_idx >= 0) {
                        width_after_space += ruby_w;
                    }
                    if (line_px > max_line_px && last_space_idx >= 0) {
                        units[last_space_idx] = 0x000Au;
                        modified = 1;
                        line_px = width_after_space;
                        width_after_space = 0.0f;
                        last_space_idx = -1;
                    }
                }
                i = close;
                continue;
            }
        }

        float adv = ww_char_advance(
            ctx, tnfo_va, min_cp, max_cp, num_glyphs, sp_w, fwsp_w, scale, letter_spacing, cu
        );
        if (cu == 0x0020u) {
            last_space_idx = (int32_t)i;
            width_after_space = 0.0f;
            line_px += adv;
            continue;
        }

        line_px += adv;
        if (last_space_idx >= 0) {
            width_after_space += adv;
        }
        if (line_px > max_line_px && last_space_idx >= 0) {
            units[last_space_idx] = 0x000Au;
            modified = 1;
            line_px = width_after_space;
            width_after_space = 0.0f;
            last_space_idx = -1;
        }
    }

    if (!modified) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    if (cap > 0u && ww_range_writable(ctx, ptr, actual_len * 2u)) {
        for (uint32_t i = 0u; i < actual_len; ++i) {
            if (units[i] == 0x000Au) {
                mem_write16(ctx, ptr + i * 2u, 0x000Au);
            }
        }
        TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
    }

    TAIL_CALL(RECOMP_ORIGINAL(0x002AF9B8));
}
