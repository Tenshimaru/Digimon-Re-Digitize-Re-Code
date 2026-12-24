/*
 * Live UTF-8 BTX string-table translation override for Digimon World Re:Digitize Decode (3DS)
 * Title: P10_EXE | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Hooked function:
 *   0x0031C07C : BtxLookupString(const void *btx, uint32_t text_id, uint32_t section_id)
 *                -> const uint16_t * (guest VA of NUL-terminated UTF-16LE string, or 0)
 *
 * Guest RW ring-buffer placement (dynamically probed at runtime):
 *   1. Primary 64 KiB arena: 0x07FF0000..0x07FFFFF0 (65,520 RW bytes = 32,760 UTF-16LE code
 *      units across 16 contiguous RW pages 0x07FF0000..0x07FFFFFF mapped by the Re:Code loader).
 *      Probed via WRITE_PAGES(ctx)[0x07FF0000u >> 12] != NULL across all mapped arena pages.
 *   2. Automatic fallback: 0x00558500..0x00558FF0 (2,800 RW bytes = 1,400 UTF-16LE code units)
 *      inside the verified unreferenced zero-filled .bss tail page (Image$$ER_RW$$ZI$$Limit =
 *      0x005584F4..0x00558FFF) when 0x07FF0000 is unmapped.
 *
 * Runtime configuration:
 *   DECODE_VANILLA=1          Bypass all string overrides (100% original Japanese).
 *   DECODE_LANG=ja|en|pt|es   Select language bundle:
 *                             - ja: bypass all string overrides (100% original Japanese).
 *                             - en: load strings_en_shared.json, then layer strings_override.json.
 *                             - pt: load strings_pt_shared.json (if present), then layer strings_override.json.
 *                             - es: load strings_es_shared.json (if present), then layer strings_override.json.
 *   DECODE_STRINGS_FILE=path  Load UTF-8 JSON or TSV overrides directly from `path`.
 */

#ifndef _CRT_SECURE_NO_WARNINGS
#define _CRT_SECURE_NO_WARNINGS
#endif

#include "overrides.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
__declspec(dllimport) unsigned long __stdcall GetEnvironmentVariableA(
    const char *lpName,
    char *lpBuffer,
    unsigned long nSize
);
__declspec(dllimport) int __stdcall GetModuleHandleExA(
    unsigned long dwFlags,
    const char *lpModuleName,
    void **phModule
);
__declspec(dllimport) unsigned long __stdcall GetModuleFileNameA(
    void *hModule,
    char *lpFilename,
    unsigned long nSize
);
#define DECODE_GET_MODULE_FROM_ADDR_UNCHANGED 0x00000006ul
#endif

#ifndef DECODE_UTF8_ARENA_START
#define DECODE_UTF8_ARENA_START 0x07FF0000u
#endif

#ifndef DECODE_UTF8_ARENA_END
#define DECODE_UTF8_ARENA_END 0x07FFFFF0u
#endif

#define DECODE_UTF8_ARENA_PAGES 16u

#ifndef DECODE_UTF8_RING_START
#define DECODE_UTF8_RING_START 0x00558500u
#endif

#ifndef DECODE_UTF8_RING_END
#define DECODE_UTF8_RING_END 0x00558FF0u
#endif

#define DECODE_UTF8_MAX_SOURCE_UNITS 2048u
#define DECODE_UTF8_NO_OFFSET 0xFFFFFFFFu
#define DECODE_FNV1A64_BASIS 0xCBF29CE484222325ULL
#define DECODE_FNV1A64_PRIME 0x00000100000001B3ULL

typedef enum {
    DECODE_KEY_NONE = 0,
    DECODE_KEY_HASH_AND_ID = 1,
    DECODE_KEY_HASH = 2,
    DECODE_KEY_TEXT_ID = 3
} DecodeKeyKind;

typedef struct {
    uint32_t utf16_off;
    uint32_t utf16_len;
    uint32_t src_utf16_off;
    uint32_t src_utf16_len;
    uint32_t cached_guest_addr;
    uint64_t cached_stream_pos;
    uint8_t has_cached_addr;
} DecodeTransString;

typedef struct {
    uint64_t key_hash;
    uint32_t text_id;
    uint32_t string_index;
    uint8_t kind;
} DecodeHashSlot;

typedef struct {
    DecodeTransString *strings;
    uint32_t string_count;
    uint32_t string_cap;
    uint16_t *u16_pool;
    uint32_t u16_count;
    uint32_t u16_cap;
    DecodeHashSlot *slots;
    uint32_t slot_cap;
    uint32_t slot_count;
} DecodeUtf8Table;

typedef enum {
    DECODE_GLYPH_3DS = 0,
    DECODE_GLYPH_XBOX = 1,
    DECODE_GLYPH_PS = 2,
    DECODE_GLYPH_KB = 3
} DecodeGlyphFamily;

enum {
    DECODE_BTN_A = 0,
    DECODE_BTN_B = 1,
    DECODE_BTN_X = 2,
    DECODE_BTN_Y = 3,
    DECODE_BTN_L = 4,
    DECODE_BTN_R = 5,
    DECODE_BTN_START = 6,
    DECODE_BTN_SELECT = 7,
    DECODE_BTN_PAD = 8,
    DECODE_BTN_COUNT = 9
};

typedef struct {
    int initialized;
    int vanilla_bypass;
    DecodeUtf8Table base_table;
    DecodeUtf8Table override_table;
    uint32_t active_ring_start;
    uint32_t active_ring_end;
    uint32_t ring_cursor;
    uint64_t ring_stream_pos;
    int last_vanilla;
    char last_lang[64];
    char last_strings_file[1024];
    char last_input_glyphs[32];
    char last_button_labels[256];
    uint8_t active_glyph_family;
    uint16_t btn_labels[DECODE_BTN_COUNT][24];
    uint8_t btn_label_lens[DECODE_BTN_COUNT];
    uint32_t poll_counter;
} DecodeUtf8Store;

static DecodeUtf8Store g_utf8_store;

static char decode_ascii_lower(char c) {
    return (c >= 'A' && c <= 'Z') ? (char)(c + ('a' - 'A')) : c;
}

static int decode_strieq(const char *a, const char *b) {
    while (*a != '\0' && *b != '\0') {
        if (decode_ascii_lower(*a) != decode_ascii_lower(*b)) {
            return 0;
        }
        ++a;
        ++b;
    }
    return *a == '\0' && *b == '\0';
}

static int decode_lang_matches(const char *val, const char *lang2) {
    while (*val == ' ' || *val == '\t') {
        ++val;
    }
    if (decode_ascii_lower(val[0]) != lang2[0] || decode_ascii_lower(val[1]) != lang2[1]) {
        return 0;
    }
    char third = val[2];
    return third == '\0' || third == '-' || third == '_' || third == '.' || third == ' ';
}

/* Read an environment variable into `buf` (returns 1 if non-empty, 0 otherwise). */
static int decode_read_env(const char *name, char *buf, size_t buf_cap) {
    if (buf_cap == 0u) {
        return 0;
    }
    buf[0] = '\0';
#ifdef _WIN32
    /* Query Win32 process environment directly so post-load SetEnvironmentVariable calls take effect. */
    unsigned long n = GetEnvironmentVariableA(name, buf, (unsigned long)buf_cap);
    if (n > 0ul && n < (unsigned long)buf_cap) {
        return buf[0] != '\0';
    }
#endif
    const char *val = getenv(name);
    if (val != NULL && val[0] != '\0') {
        size_t len = strlen(val);
        if (len < buf_cap) {
            memcpy(buf, val, len + 1u);
            return 1;
        }
    }
    return 0;
}

static int decode_env_truthy(const char *name) {
    char buf[64];
    if (!decode_read_env(name, buf, sizeof(buf))) {
        return 0;
    }
    if (strcmp(buf, "0") == 0 || decode_strieq(buf, "false") || decode_strieq(buf, "no")) {
        return 0;
    }
    return 1;
}

static uint64_t decode_fnv1a64_u16(const uint16_t *units, uint32_t len) {
    uint64_t h = DECODE_FNV1A64_BASIS;
    for (uint32_t i = 0u; i < len; ++i) {
        uint16_t cu = units[i];
        h ^= (uint64_t)(cu & 0xFFu);
        h *= DECODE_FNV1A64_PRIME;
        h ^= (uint64_t)(cu >> 8);
        h *= DECODE_FNV1A64_PRIME;
    }
    return h;
}

static uint64_t decode_slot_mix(uint8_t kind, uint64_t key_hash, uint32_t text_id) {
    uint64_t x = key_hash ^ ((uint64_t)text_id * 0x9E3779B97F4A7C15ULL) ^ ((uint64_t)kind << 56);
    x ^= x >> 30;
    x *= 0xBF58476D1CE4E5B9ULL;
    x ^= x >> 27;
    x *= 0x94D049BB133111EBULL;
    x ^= x >> 31;
    return x;
}

static void decode_table_free(DecodeUtf8Table *tbl) {
    free(tbl->strings);
    free(tbl->u16_pool);
    free(tbl->slots);
    memset(tbl, 0, sizeof(*tbl));
}

static void decode_store_free(DecodeUtf8Store *st) {
    uint64_t next_pos = st->ring_stream_pos + 0x100000ULL;
    decode_table_free(&st->base_table);
    decode_table_free(&st->override_table);
    memset(st, 0, sizeof(*st));
    st->active_ring_start = DECODE_UTF8_RING_START;
    st->active_ring_end = DECODE_UTF8_RING_END;
    st->ring_cursor = DECODE_UTF8_RING_START;
    /* Advance stream position past max arena size so cached guest ring pointers invalidate on hot-reload. */
    st->ring_stream_pos = next_pos;
}

static int decode_table_grow_slots(DecodeUtf8Table *tbl, uint32_t min_cap) {
    uint64_t target = tbl->slot_cap == 0u ? 128ULL : (uint64_t)tbl->slot_cap * 2ULL;
    while (target < (uint64_t)min_cap) {
        target *= 2ULL;
    }
    if (target > 0x40000000ULL) {
        return 0;
    }
    uint32_t new_cap = (uint32_t)target;
    DecodeHashSlot *new_slots = (DecodeHashSlot *)calloc(new_cap, sizeof(DecodeHashSlot));
    if (new_slots == NULL) {
        return 0;
    }
    uint32_t mask = new_cap - 1u;
    for (uint32_t i = 0u; i < tbl->slot_cap; ++i) {
        if (tbl->slots[i].kind == DECODE_KEY_NONE) {
            continue;
        }
        uint32_t idx = (uint32_t)decode_slot_mix(
            tbl->slots[i].kind,
            tbl->slots[i].key_hash,
            tbl->slots[i].text_id
        ) & mask;
        while (new_slots[idx].kind != DECODE_KEY_NONE) {
            idx = (idx + 1u) & mask;
        }
        new_slots[idx] = tbl->slots[i];
    }
    free(tbl->slots);
    tbl->slots = new_slots;
    tbl->slot_cap = new_cap;
    return 1;
}

static void decode_table_reserve_for_bytes(DecodeUtf8Table *tbl, size_t file_bytes) {
    size_t est_entries = file_bytes / 56u;
    if (est_entries < 32u) {
        return;
    }
    if (est_entries > 1000000u) {
        est_entries = 1000000u;
    }
    if (tbl->string_cap < (uint32_t)est_entries) {
        DecodeTransString *grown = (DecodeTransString *)realloc(
            tbl->strings,
            est_entries * sizeof(DecodeTransString)
        );
        if (grown != NULL) {
            tbl->strings = grown;
            tbl->string_cap = (uint32_t)est_entries;
        }
    }
    size_t est_u16 = file_bytes / 2u + 256u;
    if (est_u16 < 0x20000000u && tbl->u16_cap < (uint32_t)est_u16) {
        uint16_t *grown_u16 = (uint16_t *)realloc(tbl->u16_pool, est_u16 * sizeof(uint16_t));
        if (grown_u16 != NULL) {
            tbl->u16_pool = grown_u16;
            tbl->u16_cap = (uint32_t)est_u16;
        }
    }
    uint64_t want_slots = (uint64_t)est_entries * 3ULL;
    if (want_slots < 0x20000000ULL && tbl->slot_cap < (uint32_t)want_slots) {
        (void)decode_table_grow_slots(tbl, (uint32_t)want_slots);
    }
}

static int decode_table_insert_slot(
    DecodeUtf8Table *tbl,
    uint8_t kind,
    uint64_t key_hash,
    uint32_t text_id,
    uint32_t string_index,
    int allow_overwrite
) {
    if (((uint64_t)tbl->slot_count + 1ULL) * 2ULL > (uint64_t)tbl->slot_cap) {
        uint64_t next_min = ((uint64_t)tbl->slot_count + 1ULL) * 2ULL;
        if (next_min > 0x40000000ULL || !decode_table_grow_slots(tbl, (uint32_t)next_min)) {
            return 0;
        }
    }
    uint32_t mask = tbl->slot_cap - 1u;
    uint32_t idx = (uint32_t)decode_slot_mix(kind, key_hash, text_id) & mask;
    for (;;) {
        DecodeHashSlot *slot = &tbl->slots[idx];
        if (slot->kind == DECODE_KEY_NONE) {
            slot->kind = kind;
            slot->key_hash = key_hash;
            slot->text_id = text_id;
            slot->string_index = string_index;
            tbl->slot_count += 1u;
            return 1;
        }
        if (slot->kind == kind && slot->key_hash == key_hash && slot->text_id == text_id) {
            if (allow_overwrite) {
                slot->string_index = string_index;
            }
            return 1;
        }
        idx = (idx + 1u) & mask;
    }
}

/* Append transcoded UTF-8 -> UTF-16LE code units directly into `tbl->u16_pool`. */
static int decode_table_append_utf8_as_utf16(
    DecodeUtf8Table *tbl,
    const char *utf8,
    size_t utf8_len,
    uint32_t *out_off,
    uint32_t *out_len
) {
    uint64_t needed_cap = (uint64_t)tbl->u16_count + (uint64_t)utf8_len + 1ULL;
    if (needed_cap > 0x7FFFFFFFULL) {
        return 0;
    }
    if ((uint32_t)needed_cap > tbl->u16_cap) {
        uint64_t new_cap = tbl->u16_cap == 0u ? 1024ULL : (uint64_t)tbl->u16_cap * 2ULL;
        while (new_cap < needed_cap) {
            new_cap *= 2ULL;
        }
        if (new_cap > 0x7FFFFFFFULL) {
            new_cap = needed_cap;
        }
        uint16_t *grown = (uint16_t *)realloc(tbl->u16_pool, (size_t)new_cap * sizeof(uint16_t));
        if (grown == NULL) {
            return 0;
        }
        tbl->u16_pool = grown;
        tbl->u16_cap = (uint32_t)new_cap;
    }

    uint32_t start = tbl->u16_count;
    uint16_t *dst = tbl->u16_pool + start;
    uint32_t w = 0u;
    size_t i = 0u;
    while (i < utf8_len) {
        uint8_t b0 = (uint8_t)utf8[i];
        if (LIKELY(b0 < 0x80u)) {
            dst[w++] = (uint16_t)b0;
            i += 1u;
            continue;
        }
        uint32_t cp = 0xFFFDu;
        if ((b0 & 0xE0u) == 0xC0u && i + 1u < utf8_len) {
            uint8_t b1 = (uint8_t)utf8[i + 1u];
            if ((b1 & 0xC0u) == 0x80u) {
                uint32_t v = ((uint32_t)(b0 & 0x1Fu) << 6) | (uint32_t)(b1 & 0x3Fu);
                if (v >= 0x80u) {
                    cp = v;
                    i += 2u;
                } else {
                    i += 1u;
                }
            } else {
                i += 1u;
            }
        } else if ((b0 & 0xF0u) == 0xE0u && i + 2u < utf8_len) {
            uint8_t b1 = (uint8_t)utf8[i + 1u];
            uint8_t b2 = (uint8_t)utf8[i + 2u];
            if ((b1 & 0xC0u) == 0x80u && (b2 & 0xC0u) == 0x80u) {
                uint32_t v = ((uint32_t)(b0 & 0x0Fu) << 12) |
                             ((uint32_t)(b1 & 0x3Fu) << 6) |
                             (uint32_t)(b2 & 0x3Fu);
                if (v >= 0x800u && (v < 0xD800u || v > 0xDFFFu)) {
                    cp = v;
                    i += 3u;
                } else {
                    i += 1u;
                }
            } else {
                i += 1u;
            }
        } else if ((b0 & 0xF8u) == 0xF0u && i + 3u < utf8_len) {
            uint8_t b1 = (uint8_t)utf8[i + 1u];
            uint8_t b2 = (uint8_t)utf8[i + 2u];
            uint8_t b3 = (uint8_t)utf8[i + 3u];
            if ((b1 & 0xC0u) == 0x80u && (b2 & 0xC0u) == 0x80u && (b3 & 0xC0u) == 0x80u) {
                uint32_t v = ((uint32_t)(b0 & 0x07u) << 18) |
                             ((uint32_t)(b1 & 0x3Fu) << 12) |
                             ((uint32_t)(b2 & 0x3Fu) << 6) |
                             (uint32_t)(b3 & 0x3Fu);
                if (v >= 0x10000u && v <= 0x10FFFFu) {
                    cp = v;
                    i += 4u;
                } else {
                    i += 1u;
                }
            } else {
                i += 1u;
            }
        } else {
            i += 1u;
        }

        if (cp <= 0xFFFFu) {
            dst[w++] = (uint16_t)cp;
        } else {
            uint32_t adj = cp - 0x10000u;
            dst[w++] = (uint16_t)(0xD800u + (adj >> 10));
            dst[w++] = (uint16_t)(0xDC00u + (adj & 0x3FFu));
        }
    }

    tbl->u16_count = start + w;
    *out_off = start;
    *out_len = w;
    return 1;
}

static int decode_table_push_string(
    DecodeUtf8Table *tbl,
    uint32_t utf16_off,
    uint32_t utf16_len,
    uint32_t src_utf16_off,
    uint32_t src_utf16_len,
    uint32_t *out_idx
) {
    if (tbl->string_count == tbl->string_cap) {
        uint64_t new_cap = tbl->string_cap == 0u ? 64ULL : (uint64_t)tbl->string_cap * 2ULL;
        if (new_cap > 0x3FFFFFFFULL) {
            return 0;
        }
        DecodeTransString *grown = (DecodeTransString *)realloc(
            tbl->strings,
            (size_t)new_cap * sizeof(DecodeTransString)
        );
        if (grown == NULL) {
            return 0;
        }
        tbl->strings = grown;
        tbl->string_cap = (uint32_t)new_cap;
    }
    uint32_t idx = tbl->string_count++;
    DecodeTransString *dst = &tbl->strings[idx];
    memset(dst, 0, sizeof(*dst));
    dst->utf16_off = utf16_off;
    dst->utf16_len = utf16_len;
    dst->src_utf16_off = src_utf16_off;
    dst->src_utf16_len = src_utf16_len;
    *out_idx = idx;
    return 1;
}

static int decode_hex_digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return 10 + (c - 'a');
    if (c >= 'A' && c <= 'F') return 10 + (c - 'A');
    return -1;
}

static int decode_parse_hex64(const char *s, size_t len, uint64_t *out) {
    if (len < 3u || s[0] != '0' || (s[1] != 'x' && s[1] != 'X') || len > 18u) {
        return 0;
    }
    uint64_t val = 0u;
    for (size_t i = 2u; i < len; ++i) {
        int d = decode_hex_digit(s[i]);
        if (d < 0) {
            return 0;
        }
        val = (val << 4) | (uint64_t)d;
    }
    *out = val;
    return 1;
}

static int decode_parse_u32_dec_or_hex(const char *s, size_t len, uint32_t *out) {
    if (len == 0u) {
        return 0;
    }
    if (len >= 3u && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        uint64_t hv = 0u;
        if (!decode_parse_hex64(s, len, &hv) || hv > 0xFFFFFFFFULL) {
            return 0;
        }
        *out = (uint32_t)hv;
        return 1;
    }
    uint64_t dv = 0u;
    for (size_t i = 0u; i < len; ++i) {
        if (s[i] < '0' || s[i] > '9') {
            return 0;
        }
        dv = dv * 10u + (uint64_t)(s[i] - '0');
        if (dv > 0xFFFFFFFFULL) {
            return 0;
        }
    }
    *out = (uint32_t)dv;
    return 1;
}

/* Register a parsed key + UTF-8 translation + optional metadata into `tbl`. */
static void decode_register_entry(
    DecodeUtf8Table *tbl,
    const char *key,
    size_t key_len,
    const char *trans_utf8,
    size_t trans_len,
    int has_meta_hash,
    uint64_t meta_hash,
    int has_meta_id,
    uint32_t meta_id,
    const char *meta_jp_utf8,
    size_t meta_jp_len
) {
    /* Empty target strings represent untranslated template slots and fall back to Japanese. */
    if (key_len == 0u || trans_len == 0u) {
        return;
    }

    uint32_t saved_u16_count = tbl->u16_count;
    uint32_t target_off = DECODE_UTF8_NO_OFFSET;
    uint32_t target_len = 0u;
    if (!decode_table_append_utf8_as_utf16(tbl, trans_utf8, trans_len, &target_off, &target_len)) {
        return;
    }

    uint32_t meta_jp_off = DECODE_UTF8_NO_OFFSET;
    uint32_t meta_jp_u16_len = 0u;
    if (!has_meta_hash && meta_jp_utf8 != NULL && meta_jp_len > 0u) {
        if (decode_table_append_utf8_as_utf16(tbl, meta_jp_utf8, meta_jp_len, &meta_jp_off, &meta_jp_u16_len)) {
            meta_hash = decode_fnv1a64_u16(tbl->u16_pool + meta_jp_off, meta_jp_u16_len);
            has_meta_hash = 1;
        }
    }

    /* Check `0x<fnv1a64>#<text_id>`. */
    const char *hash_sep = (const char *)memchr(key, '#', key_len);
    if (hash_sep != NULL && key_len >= 4u && key[0] == '0' && (key[1] == 'x' || key[1] == 'X')) {
        size_t prefix_len = (size_t)(hash_sep - key);
        size_t suffix_len = key_len - prefix_len - 1u;
        uint64_t h = 0u;
        uint32_t tid = 0u;
        if (decode_parse_hex64(key, prefix_len, &h) &&
            decode_parse_u32_dec_or_hex(hash_sep + 1, suffix_len, &tid)) {
            uint32_t sidx = 0u;
            if (decode_table_push_string(tbl, target_off, target_len, meta_jp_off, meta_jp_u16_len, &sidx)) {
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH_AND_ID, h, tid, sidx, 1);
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, h, 0u, sidx, 0);
                return;
            }
            tbl->u16_count = saved_u16_count;
            return;
        }
    }

    /* Check plain `0x<fnv1a64>`. */
    uint64_t parsed_hash = 0u;
    if (decode_parse_hex64(key, key_len, &parsed_hash)) {
        uint32_t sidx = 0u;
        if (decode_table_push_string(tbl, target_off, target_len, meta_jp_off, meta_jp_u16_len, &sidx)) {
            (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, parsed_hash, 0u, sidx, 1);
            if (has_meta_id) {
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH_AND_ID, parsed_hash, meta_id, sidx, 0);
            }
            return;
        }
        tbl->u16_count = saved_u16_count;
        return;
    }

    /* Check `id:<text_id>` or pure decimal `<text_id>`. */
    uint32_t parsed_tid = 0u;
    int is_explicit_id = (key_len > 3u && memcmp(key, "id:", 3u) == 0 &&
                          decode_parse_u32_dec_or_hex(key + 3u, key_len - 3u, &parsed_tid));
    int is_bare_id = (!is_explicit_id && key[0] >= '0' && key[0] <= '9' &&
                      decode_parse_u32_dec_or_hex(key, key_len, &parsed_tid));
    if (is_explicit_id || is_bare_id) {
        uint32_t sidx = 0u;
        if (decode_table_push_string(tbl, target_off, target_len, meta_jp_off, meta_jp_u16_len, &sidx)) {
            (void)decode_table_insert_slot(tbl, DECODE_KEY_TEXT_ID, 0u, parsed_tid, sidx, 1);
            if (has_meta_hash) {
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH_AND_ID, meta_hash, parsed_tid, sidx, 1);
            }
            return;
        }
        tbl->u16_count = saved_u16_count;
        return;
    }

    /* Check catalog key `<archive>#<chunk>#<id>` accompanied by metadata hash or jp_text. */
    if (hash_sep != NULL && has_meta_hash) {
        if (!has_meta_id) {
            const char *last_hash = key + key_len;
            while (last_hash > key && *(last_hash - 1) != '#') {
                --last_hash;
            }
            if (last_hash > key) {
                size_t slen = (size_t)((key + key_len) - last_hash);
                const char *dot = (const char *)memchr(last_hash, '.', slen);
                if (dot != NULL) {
                    slen = (size_t)(dot - last_hash);
                }
                if (decode_parse_u32_dec_or_hex(last_hash, slen, &meta_id)) {
                    has_meta_id = 1;
                }
            }
        }
        uint32_t sidx = 0u;
        if (decode_table_push_string(tbl, target_off, target_len, meta_jp_off, meta_jp_u16_len, &sidx)) {
            if (has_meta_id) {
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH_AND_ID, meta_hash, meta_id, sidx, 1);
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, meta_hash, 0u, sidx, 0);
            } else {
                (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, meta_hash, 0u, sidx, 1);
            }
            return;
        }
        tbl->u16_count = saved_u16_count;
        return;
    }

    /* Exact UTF-8 source text key (for example, Japanese source string -> translated string). */
    tbl->u16_count = target_off + target_len; /* Reclaim any unused meta_jp slice */
    uint32_t src_off = DECODE_UTF8_NO_OFFSET;
    uint32_t src_u16_len = 0u;
    if (!decode_table_append_utf8_as_utf16(tbl, key, key_len, &src_off, &src_u16_len)) {
        tbl->u16_count = saved_u16_count;
        return;
    }
    uint64_t src_h = decode_fnv1a64_u16(tbl->u16_pool + src_off, src_u16_len);
    uint32_t sidx = 0u;
    if (decode_table_push_string(tbl, target_off, target_len, src_off, src_u16_len, &sidx)) {
        if (has_meta_id) {
            (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH_AND_ID, src_h, meta_id, sidx, 1);
            (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, src_h, 0u, sidx, 0);
        } else {
            (void)decode_table_insert_slot(tbl, DECODE_KEY_HASH, src_h, 0u, sidx, 1);
        }
        return;
    }
    tbl->u16_count = saved_u16_count;
}

/* ---------------- Zero-dependency fast UTF-8 JSON & TSV parser ---------------- */

typedef struct {
    char *data;
    size_t cap;
} DecodeScratchBuf;

typedef struct {
    const char *src;
    size_t len;
    size_t pos;
    DecodeScratchBuf key_buf;
    DecodeScratchBuf val_buf;
    DecodeScratchBuf field_buf;
} DecodeJsonCur;

static void decode_json_cur_free(DecodeJsonCur *c) {
    free(c->key_buf.data);
    free(c->val_buf.data);
    free(c->field_buf.data);
    c->key_buf.data = NULL;
    c->key_buf.cap = 0u;
    c->val_buf.data = NULL;
    c->val_buf.cap = 0u;
    c->field_buf.data = NULL;
    c->field_buf.cap = 0u;
}

static int decode_scratch_ensure(DecodeScratchBuf *sb, size_t need) {
    if (need <= sb->cap) {
        return 1;
    }
    size_t new_cap = sb->cap == 0u ? 256u : sb->cap * 2u;
    while (new_cap < need) {
        new_cap *= 2u;
    }
    char *grown = (char *)realloc(sb->data, new_cap);
    if (grown == NULL) {
        return 0;
    }
    sb->data = grown;
    sb->cap = new_cap;
    return 1;
}

static int decode_utf8_append_cp_scratch(DecodeScratchBuf *sb, size_t *len, uint32_t cp) {
    if (!decode_scratch_ensure(sb, *len + 5u)) {
        return 0;
    }
    char *dst = sb->data;
    if (cp <= 0x7Fu) {
        dst[(*len)++] = (char)cp;
    } else if (cp <= 0x7FFu) {
        dst[(*len)++] = (char)(0xC0u | (cp >> 6));
        dst[(*len)++] = (char)(0x80u | (cp & 0x3Fu));
    } else if (cp <= 0xFFFFu) {
        dst[(*len)++] = (char)(0xE0u | (cp >> 12));
        dst[(*len)++] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
        dst[(*len)++] = (char)(0x80u | (cp & 0x3Fu));
    } else {
        dst[(*len)++] = (char)(0xF0u | (cp >> 18));
        dst[(*len)++] = (char)(0x80u | ((cp >> 12) & 0x3Fu));
        dst[(*len)++] = (char)(0x80u | ((cp >> 6) & 0x3Fu));
        dst[(*len)++] = (char)(0x80u | (cp & 0x3Fu));
    }
    return 1;
}

static void decode_json_skip_ws(DecodeJsonCur *c) {
    const char *src = c->src;
    size_t pos = c->pos;
    size_t len = c->len;
    while (pos < len) {
        unsigned char ch = (unsigned char)src[pos];
        if (ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n') {
            pos += 1u;
        } else {
            break;
        }
    }
    c->pos = pos;
}

static int decode_json_consume(DecodeJsonCur *c, char ch) {
    decode_json_skip_ws(c);
    if (c->pos < c->len && c->src[c->pos] == ch) {
        c->pos += 1u;
        return 1;
    }
    return 0;
}

static int decode_json_hex4(DecodeJsonCur *c, uint32_t *out) {
    if (c->pos + 4u > c->len) {
        return 0;
    }
    uint32_t v = 0u;
    for (int i = 0; i < 4; ++i) {
        int d = decode_hex_digit(c->src[c->pos++]);
        if (d < 0) {
            return 0;
        }
        v = (v << 4) | (uint32_t)d;
    }
    *out = v;
    return 1;
}

/*
 * Parse a JSON string token. When the string contains no backslash escapes (all hex keys and
 * single-line strings), returns a zero-copy slice into `c->src`. When escapes are present,
 * unescapes into reusable `scratch` with zero per-entry heap allocation.
 */
static int decode_json_parse_str_view(
    DecodeJsonCur *c,
    DecodeScratchBuf *scratch,
    const char **out_ptr,
    size_t *out_len
) {
    decode_json_skip_ws(c);
    if (c->pos >= c->len || c->src[c->pos] != '"') {
        return 0;
    }
    c->pos += 1u;
    size_t start = c->pos;
    const char *src = c->src;
    size_t total = c->len;

    while (c->pos < total) {
        unsigned char ch = (unsigned char)src[c->pos];
        if (ch == '"') {
            *out_ptr = src + start;
            *out_len = c->pos - start;
            c->pos += 1u;
            return 1;
        }
        if (ch == '\\') {
            break;
        }
        if (UNLIKELY(ch < 0x20u)) {
            return 0;
        }
        c->pos += 1u;
    }
    if (c->pos >= total) {
        return 0;
    }

    size_t prefix_len = c->pos - start;
    if (!decode_scratch_ensure(scratch, prefix_len + 64u)) {
        return 0;
    }
    if (prefix_len > 0u) {
        memcpy(scratch->data, src + start, prefix_len);
    }
    size_t w = prefix_len;

    while (c->pos < total) {
        unsigned char ch = (unsigned char)src[c->pos++];
        if (ch == '"') {
            scratch->data[w] = '\0';
            *out_ptr = scratch->data;
            *out_len = w;
            return 1;
        }
        if (UNLIKELY(ch < 0x20u)) {
            return 0;
        }
        if (ch != '\\') {
            if (!decode_scratch_ensure(scratch, w + 2u)) {
                return 0;
            }
            scratch->data[w++] = (char)ch;
            continue;
        }
        if (c->pos >= total) {
            return 0;
        }
        char esc = src[c->pos++];
        if (esc == 'u') {
            uint32_t cp = 0u;
            if (!decode_json_hex4(c, &cp)) {
                return 0;
            }
            if (cp >= 0xD800u && cp <= 0xDBFFu &&
                c->pos + 6u <= total && src[c->pos] == '\\' && src[c->pos + 1u] == 'u') {
                size_t saved = c->pos;
                c->pos += 2u;
                uint32_t low = 0u;
                if (decode_json_hex4(c, &low) && low >= 0xDC00u && low <= 0xDFFFu) {
                    cp = 0x10000u + (((cp - 0xD800u) << 10) | (low - 0xDC00u));
                } else {
                    c->pos = saved;
                }
            }
            if (!decode_utf8_append_cp_scratch(scratch, &w, cp)) {
                return 0;
            }
        } else {
            char mapped = 0;
            switch (esc) {
            case '"': mapped = '"'; break;
            case '\\': mapped = '\\'; break;
            case '/': mapped = '/'; break;
            case 'b': mapped = '\b'; break;
            case 'f': mapped = '\f'; break;
            case 'n': mapped = '\n'; break;
            case 'r': mapped = '\r'; break;
            case 't': mapped = '\t'; break;
            default:
                return 0;
            }
            if (!decode_scratch_ensure(scratch, w + 2u)) {
                return 0;
            }
            scratch->data[w++] = mapped;
        }
    }
    return 0;
}

static int decode_json_parse_str_owned(DecodeJsonCur *c, char **out_str, size_t *out_len) {
    const char *view = NULL;
    size_t vlen = 0u;
    if (!decode_json_parse_str_view(c, &c->val_buf, &view, &vlen)) {
        return 0;
    }
    char *copy = (char *)malloc(vlen + 1u);
    if (copy == NULL) {
        return 0;
    }
    if (vlen > 0u) {
        memcpy(copy, view, vlen);
    }
    copy[vlen] = '\0';
    *out_str = copy;
    *out_len = vlen;
    return 1;
}

static int decode_json_skip_str_fast(DecodeJsonCur *c) {
    decode_json_skip_ws(c);
    if (c->pos >= c->len || c->src[c->pos] != '"') {
        return 0;
    }
    c->pos += 1u;
    while (c->pos < c->len) {
        unsigned char ch = (unsigned char)c->src[c->pos++];
        if (ch == '"') {
            return 1;
        }
        if (UNLIKELY(ch < 0x20u)) {
            return 0;
        }
        if (ch == '\\') {
            if (c->pos >= c->len) {
                return 0;
            }
            char esc = c->src[c->pos++];
            if (esc == 'u') {
                uint32_t dummy = 0u;
                if (!decode_json_hex4(c, &dummy)) {
                    return 0;
                }
            } else if (esc != '"' && esc != '\\' && esc != '/' &&
                       esc != 'b' && esc != 'f' && esc != 'n' && esc != 'r' && esc != 't') {
                return 0;
            }
        }
    }
    return 0;
}

static int decode_json_skip_value(DecodeJsonCur *c);

static int decode_json_parse_u32(DecodeJsonCur *c, uint32_t *out) {
    decode_json_skip_ws(c);
    if (c->pos >= c->len || c->src[c->pos] < '0' || c->src[c->pos] > '9') {
        return 0;
    }
    uint64_t v = 0u;
    while (c->pos < c->len && c->src[c->pos] >= '0' && c->src[c->pos] <= '9') {
        v = v * 10u + (uint64_t)(c->src[c->pos++] - '0');
        if (v > 0xFFFFFFFFULL) {
            return 0;
        }
    }
    *out = (uint32_t)v;
    return 1;
}

static int decode_json_skip_value(DecodeJsonCur *c) {
    decode_json_skip_ws(c);
    if (c->pos >= c->len) {
        return 0;
    }
    char ch = c->src[c->pos];
    if (ch == '"') {
        return decode_json_skip_str_fast(c);
    }
    if (ch == '{') {
        c->pos += 1u;
        if (decode_json_consume(c, '}')) {
            return 1;
        }
        for (;;) {
            if (!decode_json_skip_str_fast(c)) {
                return 0;
            }
            if (!decode_json_consume(c, ':')) {
                return 0;
            }
            if (!decode_json_skip_value(c)) {
                return 0;
            }
            if (decode_json_consume(c, '}')) {
                return 1;
            }
            if (!decode_json_consume(c, ',')) {
                return 0;
            }
        }
    }
    if (ch == '[') {
        c->pos += 1u;
        if (decode_json_consume(c, ']')) {
            return 1;
        }
        for (;;) {
            if (!decode_json_skip_value(c)) {
                return 0;
            }
            if (decode_json_consume(c, ']')) {
                return 1;
            }
            if (!decode_json_consume(c, ',')) {
                return 0;
            }
        }
    }
    if (ch == 't' && c->pos + 4u <= c->len && memcmp(c->src + c->pos, "true", 4u) == 0) {
        c->pos += 4u;
        return 1;
    }
    if (ch == 'f' && c->pos + 5u <= c->len && memcmp(c->src + c->pos, "false", 5u) == 0) {
        c->pos += 5u;
        return 1;
    }
    if (ch == 'n' && c->pos + 4u <= c->len && memcmp(c->src + c->pos, "null", 4u) == 0) {
        c->pos += 4u;
        return 1;
    }
    if (ch == '-' || (ch >= '0' && ch <= '9')) {
        if (ch == '-') {
            c->pos += 1u;
        }
        if (c->pos >= c->len || c->src[c->pos] < '0' || c->src[c->pos] > '9') {
            return 0;
        }
        while (c->pos < c->len && c->src[c->pos] >= '0' && c->src[c->pos] <= '9') {
            c->pos += 1u;
        }
        if (c->pos < c->len && c->src[c->pos] == '.') {
            c->pos += 1u;
            while (c->pos < c->len && c->src[c->pos] >= '0' && c->src[c->pos] <= '9') {
                c->pos += 1u;
            }
        }
        if (c->pos < c->len && (c->src[c->pos] == 'e' || c->src[c->pos] == 'E')) {
            c->pos += 1u;
            if (c->pos < c->len && (c->src[c->pos] == '+' || c->src[c->pos] == '-')) {
                c->pos += 1u;
            }
            while (c->pos < c->len && c->src[c->pos] >= '0' && c->src[c->pos] <= '9') {
                c->pos += 1u;
            }
        }
        return 1;
    }
    return 0;
}

static int decode_parse_json_entries_object(DecodeUtf8Table *tbl, DecodeJsonCur *c, int allow_nested_section);

static int decode_parse_json_entry_value(
    DecodeUtf8Table *tbl,
    DecodeJsonCur *c,
    const char *key,
    size_t key_len,
    int allow_nested_section
) {
    decode_json_skip_ws(c);
    if (c->pos >= c->len) {
        return 0;
    }
    if (c->src[c->pos] == '"') {
        const char *val = NULL;
        size_t val_len = 0u;
        if (!decode_json_parse_str_view(c, &c->val_buf, &val, &val_len)) {
            return 0;
        }
        if (!(key_len > 0u && key[0] == '_')) {
            decode_register_entry(tbl, key, key_len, val, val_len, 0, 0u, 0, 0u, NULL, 0u);
        }
        return 1;
    }
    if (c->src[c->pos] == '{') {
        if (key_len > 0u && key[0] == '_') {
            return decode_json_skip_value(c);
        }
        if (allow_nested_section &&
            ((key_len == 9u && memcmp(key, "overrides", 9u) == 0) ||
             (key_len == 7u && memcmp(key, "entries", 7u) == 0))) {
            /* Copy key not needed across nested recursion since key is unused after entering. */
            return decode_parse_json_entries_object(tbl, c, 0);
        }
        c->pos += 1u;
        if (decode_json_consume(c, '}')) {
            return 1;
        }
        char *text_val = NULL;
        size_t text_len = 0u;
        char *trans_val = NULL;
        size_t trans_len = 0u;
        char *jp_val = NULL;
        size_t jp_len = 0u;
        int has_hash = 0;
        uint64_t meta_hash = 0u;
        int has_id = 0;
        uint32_t meta_id = 0u;

        for (;;) {
            const char *field = NULL;
            size_t flen = 0u;
            if (!decode_json_parse_str_view(c, &c->field_buf, &field, &flen)) {
                free(text_val);
                free(trans_val);
                free(jp_val);
                return 0;
            }
            if (!decode_json_consume(c, ':')) {
                free(text_val);
                free(trans_val);
                free(jp_val);
                return 0;
            }
            decode_json_skip_ws(c);
            int ok = 1;
            if (flen == 4u && memcmp(field, "text", 4u) == 0 && c->pos < c->len && c->src[c->pos] == '"') {
                free(text_val);
                text_val = NULL;
                ok = decode_json_parse_str_owned(c, &text_val, &text_len);
            } else if (flen == 11u && memcmp(field, "translation", 11u) == 0 && c->pos < c->len && c->src[c->pos] == '"') {
                free(trans_val);
                trans_val = NULL;
                ok = decode_json_parse_str_owned(c, &trans_val, &trans_len);
            } else if (flen == 7u && memcmp(field, "jp_text", 7u) == 0 && c->pos < c->len && c->src[c->pos] == '"') {
                free(jp_val);
                jp_val = NULL;
                ok = decode_json_parse_str_owned(c, &jp_val, &jp_len);
            } else if ((flen == 18u && memcmp(field, "fnv1a64_utf16_hex", 18u) == 0) ||
                       (flen == 13u && memcmp(field, "fnv1a64_utf16", 13u) == 0)) {
                if (c->pos < c->len && c->src[c->pos] == '"') {
                    const char *hs = NULL;
                    size_t hsl = 0u;
                    ok = decode_json_parse_str_view(c, &c->val_buf, &hs, &hsl);
                    if (ok && decode_parse_hex64(hs, hsl, &meta_hash)) {
                        has_hash = 1;
                    }
                } else {
                    ok = decode_json_skip_value(c);
                }
            } else if (flen == 7u && memcmp(field, "text_id", 7u) == 0 &&
                       c->pos < c->len && c->src[c->pos] >= '0' && c->src[c->pos] <= '9') {
                ok = decode_json_parse_u32(c, &meta_id);
                if (ok) {
                    has_id = 1;
                }
            } else {
                ok = decode_json_skip_value(c);
            }
            if (!ok) {
                free(text_val);
                free(trans_val);
                free(jp_val);
                return 0;
            }
            if (decode_json_consume(c, '}')) {
                break;
            }
            if (!decode_json_consume(c, ',')) {
                free(text_val);
                free(trans_val);
                free(jp_val);
                return 0;
            }
        }

        const char *chosen = (trans_val != NULL && trans_len > 0u) ? trans_val : text_val;
        size_t chosen_len = (trans_val != NULL && trans_len > 0u) ? trans_len : text_len;
        if (chosen != NULL && chosen_len > 0u) {
            decode_register_entry(
                tbl,
                key,
                key_len,
                chosen,
                chosen_len,
                has_hash,
                meta_hash,
                has_id,
                meta_id,
                jp_val,
                jp_len
            );
        }
        free(text_val);
        free(trans_val);
        free(jp_val);
        return 1;
    }
    return decode_json_skip_value(c);
}

static int decode_parse_json_entries_object(DecodeUtf8Table *tbl, DecodeJsonCur *c, int allow_nested_section) {
    if (!decode_json_consume(c, '{')) {
        return 0;
    }
    if (decode_json_consume(c, '}')) {
        return 1;
    }
    for (;;) {
        const char *key = NULL;
        size_t key_len = 0u;
        if (!decode_json_parse_str_view(c, &c->key_buf, &key, &key_len)) {
            return 0;
        }
        /* Preserve key slice if nested section could overwrite c->key_buf. */
        char nested_name[12];
        if (allow_nested_section && (key_len == 7u || key_len == 9u)) {
            memcpy(nested_name, key, key_len);
            nested_name[key_len] = '\0';
            key = nested_name;
        }
        if (!decode_json_consume(c, ':')) {
            return 0;
        }
        if (!decode_parse_json_entry_value(tbl, c, key, key_len, allow_nested_section)) {
            return 0;
        }
        if (decode_json_consume(c, '}')) {
            return 1;
        }
        if (!decode_json_consume(c, ',')) {
            return 0;
        }
    }
}

static int decode_tsv_unescape_into(
    DecodeScratchBuf *sb,
    const char *s,
    size_t len,
    const char **out_ptr,
    size_t *out_len
) {
    if (memchr(s, '\\', len) == NULL) {
        *out_ptr = s;
        *out_len = len;
        return 1;
    }
    if (!decode_scratch_ensure(sb, len + 8u)) {
        return 0;
    }
    size_t w = 0u;
    size_t i = 0u;
    while (i < len) {
        if (s[i] != '\\' || i + 1u >= len) {
            if (!decode_scratch_ensure(sb, w + 2u)) {
                return 0;
            }
            sb->data[w++] = s[i++];
            continue;
        }
        char esc = s[i + 1u];
        i += 2u;
        if (esc == 'u' && i + 4u <= len) {
            DecodeJsonCur tmp;
            memset(&tmp, 0, sizeof(tmp));
            tmp.src = s;
            tmp.len = len;
            tmp.pos = i;
            uint32_t cp = 0u;
            if (decode_json_hex4(&tmp, &cp)) {
                i = tmp.pos;
                if (cp >= 0xD800u && cp <= 0xDBFFu &&
                    i + 6u <= len && s[i] == '\\' && s[i + 1u] == 'u') {
                    tmp.pos = i + 2u;
                    uint32_t low = 0u;
                    if (decode_json_hex4(&tmp, &low) && low >= 0xDC00u && low <= 0xDFFFu) {
                        cp = 0x10000u + (((cp - 0xD800u) << 10) | (low - 0xDC00u));
                        i = tmp.pos;
                    }
                }
                if (!decode_utf8_append_cp_scratch(sb, &w, cp)) {
                    return 0;
                }
                continue;
            }
        }
        char mapped = esc;
        if (esc == 'n') mapped = '\n';
        else if (esc == 'r') mapped = '\r';
        else if (esc == 't') mapped = '\t';
        else if (esc == '"') mapped = '"';
        else if (esc == '\\') mapped = '\\';
        if (!decode_scratch_ensure(sb, w + 2u)) {
            return 0;
        }
        sb->data[w++] = mapped;
    }
    sb->data[w] = '\0';
    *out_ptr = sb->data;
    *out_len = w;
    return 1;
}

static void decode_parse_tsv(DecodeUtf8Table *tbl, const char *data, size_t len) {
    DecodeScratchBuf kbuf = {NULL, 0u};
    DecodeScratchBuf vbuf = {NULL, 0u};
    size_t pos = 0u;
    int line_no = 0;
    while (pos < len) {
        size_t line_end = pos;
        while (line_end < len && data[line_end] != '\n') {
            line_end += 1u;
        }
        size_t next_pos = line_end < len ? line_end + 1u : len;
        if (line_end > pos && data[line_end - 1u] == '\r') {
            line_end -= 1u;
        }
        size_t line_len = line_end - pos;
        const char *line = data + pos;
        pos = next_pos;

        if (line_len == 0u || line[0] == '#') {
            continue;
        }
        const char *tab = (const char *)memchr(line, '\t', line_len);
        if (tab == NULL) {
            continue;
        }
        size_t klen = (size_t)(tab - line);
        const char *vstart = tab + 1;
        size_t vrem = line_len - klen - 1u;
        const char *tab2 = (const char *)memchr(vstart, '\t', vrem);
        size_t vlen = tab2 != NULL ? (size_t)(tab2 - vstart) : vrem;

        line_no += 1;
        if (line_no == 1 &&
            ((klen == 3u && memcmp(line, "key", 3u) == 0) ||
             (klen == 2u && memcmp(line, "id", 2u) == 0))) {
            continue;
        }

        const char *uk = NULL;
        size_t uk_len = 0u;
        const char *uv = NULL;
        size_t uv_len = 0u;
        if (decode_tsv_unescape_into(&kbuf, line, klen, &uk, &uk_len) &&
            decode_tsv_unescape_into(&vbuf, vstart, vlen, &uv, &uv_len)) {
            decode_register_entry(tbl, uk, uk_len, uv, uv_len, 0, 0u, 0, 0u, NULL, 0u);
        }
    }
    free(kbuf.data);
    free(vbuf.data);
}

static int decode_load_file_into_table(DecodeUtf8Table *tbl, const char *path) {
    FILE *fp = fopen(path, "rb");
    if (fp == NULL) {
        return 0;
    }
    if (fseek(fp, 0, SEEK_END) != 0) {
        fclose(fp);
        return 0;
    }
    long fsize = ftell(fp);
    if (fsize <= 0 || fsize > 64L * 1024L * 1024L) {
        fclose(fp);
        return 0;
    }
    if (fseek(fp, 0, SEEK_SET) != 0) {
        fclose(fp);
        return 0;
    }
    size_t len = (size_t)fsize;
    char *buf = (char *)malloc(len + 1u);
    if (buf == NULL) {
        fclose(fp);
        return 0;
    }
    size_t nread = fread(buf, 1u, len, fp);
    fclose(fp);
    if (nread != len) {
        free(buf);
        return 0;
    }
    buf[len] = '\0';

    const char *body = buf;
    size_t body_len = len;
    if (body_len >= 3u &&
        (unsigned char)body[0] == 0xEFu &&
        (unsigned char)body[1] == 0xBBu &&
        (unsigned char)body[2] == 0xBFu) {
        body += 3u;
        body_len -= 3u;
    }

    decode_table_reserve_for_bytes(tbl, body_len);
    uint32_t before_count = tbl->string_count;

    size_t plen = strlen(path);
    int is_tsv_ext = (plen >= 4u &&
        (memcmp(path + plen - 4u, ".tsv", 4u) == 0 || memcmp(path + plen - 4u, ".TSV", 4u) == 0));

    DecodeJsonCur cur;
    memset(&cur, 0, sizeof(cur));
    cur.src = body;
    cur.len = body_len;
    cur.pos = 0u;
    decode_json_skip_ws(&cur);
    if (!is_tsv_ext && cur.pos < cur.len && cur.src[cur.pos] == '{') {
        cur.pos = 0u;
        int ok = decode_parse_json_entries_object(tbl, &cur, 1);
        decode_json_cur_free(&cur);
        if (!ok) {
            fprintf(stderr, "[utf8_btx_hook] Invalid JSON syntax in %s\n", path);
            free(buf);
            return 0;
        }
    } else {
        decode_json_cur_free(&cur);
        decode_parse_tsv(tbl, body, body_len);
    }

    free(buf);
    uint32_t added = tbl->string_count - before_count;
    if (added > 0u) {
        fprintf(
            stderr,
            "[utf8_btx_hook] Loaded %u UTF-8 string override(s) from %s\n",
            added,
            path
        );
    }
    return 1;
}

/* Resolve the directory containing this DLL on Windows so relative fallback works from any CWD. */
static int decode_get_module_dir(char *out_dir, size_t out_cap) {
#ifdef _WIN32
    void *hmod = NULL;
    if (!GetModuleHandleExA(
            DECODE_GET_MODULE_FROM_ADDR_UNCHANGED,
            (const char *)&decode_get_module_dir,
            &hmod
        ) || hmod == NULL) {
        return 0;
    }
    unsigned long n = GetModuleFileNameA(hmod, out_dir, (unsigned long)out_cap);
    if (n == 0ul || n >= (unsigned long)out_cap) {
        return 0;
    }
    while (n > 0ul && out_dir[n - 1ul] != '\\' && out_dir[n - 1ul] != '/') {
        --n;
    }
    if (n == 0ul) {
        return 0;
    }
    out_dir[n] = '\0';
    return 1;
#else
    (void)out_dir;
    (void)out_cap;
    return 0;
#endif
}

static int decode_try_load_first_matching(
    DecodeUtf8Table *tbl,
    const char *const *rel_candidates,
    size_t rel_count,
    const char *const *dll_suffixes,
    size_t dll_suffix_count
) {
    for (size_t i = 0u; i < rel_count; ++i) {
        if (decode_load_file_into_table(tbl, rel_candidates[i])) {
            return 1;
        }
    }
    char mod_dir[1024];
    if (dll_suffix_count > 0u && decode_get_module_dir(mod_dir, sizeof(mod_dir))) {
        size_t dlen = strlen(mod_dir);
        for (size_t i = 0u; i < dll_suffix_count; ++i) {
            size_t slen = strlen(dll_suffixes[i]);
            if (dlen + slen + 1u <= sizeof(mod_dir)) {
                char joined[1024];
                memcpy(joined, mod_dir, dlen);
                memcpy(joined + dlen, dll_suffixes[i], slen + 1u);
                if (decode_load_file_into_table(tbl, joined)) {
                    return 1;
                }
            }
        }
    }
    return 0;
}

static void decode_load_user_overrides(DecodeUtf8Store *st) {
    static const char *const kOverrideRel[] = {
        "port/data/strings/strings_override.json",
        "data/strings/strings_override.json",
        "strings/strings_override.json",
        "port/data/strings/strings_override.tsv",
        "data/strings/strings_override.tsv",
        "strings/strings_override.tsv"
    };
    static const char *const kOverrideDll[] = {
        "strings/strings_override.json",
        "data/strings/strings_override.json",
        "strings/strings_override.tsv",
        "data/strings/strings_override.tsv"
    };
    (void)decode_try_load_first_matching(
        &st->override_table,
        kOverrideRel,
        sizeof(kOverrideRel) / sizeof(kOverrideRel[0]),
        kOverrideDll,
        sizeof(kOverrideDll) / sizeof(kOverrideDll[0])
    );
}

static void decode_set_ascii_label(DecodeUtf8Store *st, int slot, const char *ascii) {
    uint8_t w = 0u;
    while (ascii[w] != '\0' && w < 23u) {
        st->btn_labels[slot][w] = (uint16_t)(uint8_t)ascii[w];
        ++w;
    }
    st->btn_labels[slot][w] = 0u;
    st->btn_label_lens[slot] = w;
}

static uint8_t decode_parse_glyph_family(const char *raw) {
    while (*raw == ' ' || *raw == '\t') {
        ++raw;
    }
    if (*raw == '\0' || decode_strieq(raw, "auto") || decode_strieq(raw, "3ds") || decode_strieq(raw, "nintendo")) {
        return (uint8_t)DECODE_GLYPH_3DS;
    }
    if (decode_strieq(raw, "xbox") || decode_strieq(raw, "xinput")) {
        return (uint8_t)DECODE_GLYPH_XBOX;
    }
    if (decode_strieq(raw, "ps") || decode_strieq(raw, "playstation") ||
        decode_strieq(raw, "dualsense") || decode_strieq(raw, "dualshock")) {
        return (uint8_t)DECODE_GLYPH_PS;
    }
    if (decode_strieq(raw, "kb") || decode_strieq(raw, "keyboard") || decode_strieq(raw, "kbm")) {
        return (uint8_t)DECODE_GLYPH_KB;
    }
    return (uint8_t)DECODE_GLYPH_3DS;
}

static void decode_apply_glyph_config(DecodeUtf8Store *st, const char *glyph_raw, const char *labels_csv) {
    uint8_t fam = decode_parse_glyph_family(glyph_raw);
    st->active_glyph_family = fam;

    if (fam == (uint8_t)DECODE_GLYPH_XBOX) {
        decode_set_ascii_label(st, DECODE_BTN_A, "[A]");
        decode_set_ascii_label(st, DECODE_BTN_B, "[B]");
        decode_set_ascii_label(st, DECODE_BTN_X, "[Y]");
        decode_set_ascii_label(st, DECODE_BTN_Y, "[X]");
        decode_set_ascii_label(st, DECODE_BTN_L, "[LB]");
        decode_set_ascii_label(st, DECODE_BTN_R, "[RB]");
        decode_set_ascii_label(st, DECODE_BTN_START, "[Start]");
        decode_set_ascii_label(st, DECODE_BTN_SELECT, "[Back]");
        decode_set_ascii_label(st, DECODE_BTN_PAD, "[Left Stick]");
    } else if (fam == (uint8_t)DECODE_GLYPH_PS) {
        decode_set_ascii_label(st, DECODE_BTN_A, "[Cross]");
        decode_set_ascii_label(st, DECODE_BTN_B, "[Circle]");
        decode_set_ascii_label(st, DECODE_BTN_X, "[Triangle]");
        decode_set_ascii_label(st, DECODE_BTN_Y, "[Square]");
        decode_set_ascii_label(st, DECODE_BTN_L, "[L1]");
        decode_set_ascii_label(st, DECODE_BTN_R, "[R1]");
        decode_set_ascii_label(st, DECODE_BTN_START, "[Options]");
        decode_set_ascii_label(st, DECODE_BTN_SELECT, "[Share]");
        decode_set_ascii_label(st, DECODE_BTN_PAD, "[Left Stick]");
    } else if (fam == (uint8_t)DECODE_GLYPH_KB) {
        decode_set_ascii_label(st, DECODE_BTN_A, "[X]");
        decode_set_ascii_label(st, DECODE_BTN_B, "[Z]");
        decode_set_ascii_label(st, DECODE_BTN_X, "[S]");
        decode_set_ascii_label(st, DECODE_BTN_Y, "[A]");
        decode_set_ascii_label(st, DECODE_BTN_L, "[Q]");
        decode_set_ascii_label(st, DECODE_BTN_R, "[W]");
        decode_set_ascii_label(st, DECODE_BTN_START, "[Enter]");
        decode_set_ascii_label(st, DECODE_BTN_SELECT, "[Backspace]");
        decode_set_ascii_label(st, DECODE_BTN_PAD, "[I/J/K/L]");
    }

    if (fam != (uint8_t)DECODE_GLYPH_3DS && labels_csv != NULL && labels_csv[0] != '\0') {
        const char *p = labels_csv;
        for (int slot = 0; slot < DECODE_BTN_COUNT && *p != '\0'; ++slot) {
            const char *comma = strchr(p, ',');
            size_t seg_len = comma != NULL ? (size_t)(comma - p) : strlen(p);
            if (seg_len > 0u && seg_len <= 23u) {
                uint8_t w = 0u;
                for (size_t k = 0u; k < seg_len && w < 23u; ++k) {
                    st->btn_labels[slot][w++] = (uint16_t)(uint8_t)p[k];
                }
                st->btn_labels[slot][w] = 0u;
                st->btn_label_lens[slot] = w;
            }
            if (comma == NULL) {
                break;
            }
            p = comma + 1;
        }
    }
}

static void decode_ensure_initialized(void) {
    char lang_buf[64];
    char env_path[1024];
    char glyphs_buf[32];
    char labels_buf[256];
    int vanilla = decode_env_truthy("DECODE_VANILLA");

    if (LIKELY(g_utf8_store.initialized)) {
        /* Poll live Win32 env periodically so runtime language and controller switches hot-reload. */
        if ((++g_utf8_store.poll_counter & 15u) != 0u) {
            return;
        }
        (void)decode_read_env("DECODE_LANG", lang_buf, sizeof(lang_buf));
        (void)decode_read_env("DECODE_STRINGS_FILE", env_path, sizeof(env_path));
        (void)decode_read_env("DECODE_INPUT_GLYPHS", glyphs_buf, sizeof(glyphs_buf));
        (void)decode_read_env("DECODE_BUTTON_LABELS", labels_buf, sizeof(labels_buf));
        if (vanilla == g_utf8_store.last_vanilla &&
            strcmp(lang_buf, g_utf8_store.last_lang) == 0 &&
            strcmp(env_path, g_utf8_store.last_strings_file) == 0) {
            if (strcmp(glyphs_buf, g_utf8_store.last_input_glyphs) != 0 ||
                strcmp(labels_buf, g_utf8_store.last_button_labels) != 0) {
                memcpy(g_utf8_store.last_input_glyphs, glyphs_buf, sizeof(glyphs_buf));
                memcpy(g_utf8_store.last_button_labels, labels_buf, sizeof(labels_buf));
                decode_apply_glyph_config(&g_utf8_store, glyphs_buf, labels_buf);
                g_utf8_store.ring_cursor = g_utf8_store.active_ring_start;
                g_utf8_store.ring_stream_pos += 0x100000ULL;
            }
            return;
        }
    } else {
        (void)decode_read_env("DECODE_LANG", lang_buf, sizeof(lang_buf));
        (void)decode_read_env("DECODE_STRINGS_FILE", env_path, sizeof(env_path));
        (void)decode_read_env("DECODE_INPUT_GLYPHS", glyphs_buf, sizeof(glyphs_buf));
        (void)decode_read_env("DECODE_BUTTON_LABELS", labels_buf, sizeof(labels_buf));
    }

    decode_store_free(&g_utf8_store);
    g_utf8_store.initialized = 1;
    g_utf8_store.last_vanilla = vanilla;
    memcpy(g_utf8_store.last_lang, lang_buf, sizeof(lang_buf));
    memcpy(g_utf8_store.last_strings_file, env_path, sizeof(env_path));
    memcpy(g_utf8_store.last_input_glyphs, glyphs_buf, sizeof(glyphs_buf));
    memcpy(g_utf8_store.last_button_labels, labels_buf, sizeof(labels_buf));
    decode_apply_glyph_config(&g_utf8_store, glyphs_buf, labels_buf);

    if (vanilla) {
        g_utf8_store.vanilla_bypass = 1;
        return;
    }

    int has_lang = lang_buf[0] != '\0';
    if (has_lang && (decode_lang_matches(lang_buf, "ja") || decode_lang_matches(lang_buf, "jp"))) {
        g_utf8_store.vanilla_bypass = 1;
        return;
    }

    if (env_path[0] != '\0') {
        (void)decode_load_file_into_table(&g_utf8_store.override_table, env_path);
        return;
    }

    if (has_lang && decode_lang_matches(lang_buf, "en")) {
        static const char *const kEnRel[] = {
            "port/data/strings/strings_en_shared.json",
            "data/strings/strings_en_shared.json",
            "strings/strings_en_shared.json"
        };
        static const char *const kEnDll[] = {
            "strings/strings_en_shared.json",
            "data/strings/strings_en_shared.json"
        };
        (void)decode_try_load_first_matching(
            &g_utf8_store.base_table,
            kEnRel,
            sizeof(kEnRel) / sizeof(kEnRel[0]),
            kEnDll,
            sizeof(kEnDll) / sizeof(kEnDll[0])
        );
        decode_load_user_overrides(&g_utf8_store);
        return;
    }

    if (has_lang && decode_lang_matches(lang_buf, "pt")) {
        static const char *const kPtRel[] = {
            "port/data/strings/strings_pt_shared.json",
            "data/strings/strings_pt_shared.json",
            "strings/strings_pt_shared.json"
        };
        static const char *const kPtDll[] = {
            "strings/strings_pt_shared.json",
            "data/strings/strings_pt_shared.json"
        };
        (void)decode_try_load_first_matching(
            &g_utf8_store.base_table,
            kPtRel,
            sizeof(kPtRel) / sizeof(kPtRel[0]),
            kPtDll,
            sizeof(kPtDll) / sizeof(kPtDll[0])
        );
        decode_load_user_overrides(&g_utf8_store);
        return;
    }

    if (has_lang && decode_lang_matches(lang_buf, "es")) {
        static const char *const kEsRel[] = {
            "port/data/strings/strings_es_shared.json",
            "data/strings/strings_es_shared.json",
            "strings/strings_es_shared.json"
        };
        static const char *const kEsDll[] = {
            "strings/strings_es_shared.json",
            "data/strings/strings_es_shared.json"
        };
        (void)decode_try_load_first_matching(
            &g_utf8_store.base_table,
            kEsRel,
            sizeof(kEsRel) / sizeof(kEsRel[0]),
            kEsDll,
            sizeof(kEsDll) / sizeof(kEsDll[0])
        );
        decode_load_user_overrides(&g_utf8_store);
        return;
    }

    decode_load_user_overrides(&g_utf8_store);
}

RECOMP_EXPORT void decode_utf8_reload(void) {
    decode_store_free(&g_utf8_store);
    decode_ensure_initialized();
}

RECOMP_EXPORT uint32_t decode_utf8_loaded_count(void) {
    decode_ensure_initialized();
    return g_utf8_store.base_table.string_count + g_utf8_store.override_table.string_count;
}

RECOMP_EXPORT uint32_t decode_utf8_active_ring_start(void) {
    return g_utf8_store.active_ring_start;
}

RECOMP_EXPORT uint32_t decode_utf8_active_ring_bytes(void) {
    if (g_utf8_store.active_ring_end <= g_utf8_store.active_ring_start) {
        return 0u;
    }
    return g_utf8_store.active_ring_end - g_utf8_store.active_ring_start;
}

static DecodeTransString *decode_lookup_slot(
    DecodeUtf8Table *tbl,
    uint8_t kind,
    uint64_t key_hash,
    uint32_t text_id,
    const uint16_t *guest_u16,
    uint32_t guest_len
) {
    if (tbl->slot_cap == 0u) {
        return NULL;
    }
    uint32_t mask = tbl->slot_cap - 1u;
    uint32_t idx = (uint32_t)decode_slot_mix(kind, key_hash, text_id) & mask;
    for (;;) {
        const DecodeHashSlot *slot = &tbl->slots[idx];
        if (slot->kind == DECODE_KEY_NONE) {
            return NULL;
        }
        if (slot->kind == kind && slot->key_hash == key_hash && slot->text_id == text_id) {
            DecodeTransString *entry = &tbl->strings[slot->string_index];
            if (entry->src_utf16_off != DECODE_UTF8_NO_OFFSET && guest_u16 != NULL) {
                const uint16_t *src_ptr = tbl->u16_pool + entry->src_utf16_off;
                if (entry->src_utf16_len != guest_len ||
                    memcmp(src_ptr, guest_u16, (size_t)guest_len * sizeof(uint16_t)) != 0) {
                    idx = (idx + 1u) & mask;
                    continue;
                }
            }
            return entry;
        }
        idx = (idx + 1u) & mask;
    }
}

static DecodeTransString *decode_lookup_table(
    DecodeUtf8Table *tbl,
    int hash_valid,
    uint64_t src_hash,
    uint32_t text_id,
    const uint16_t *guest_units,
    uint32_t src_len
) {
    if (tbl->string_count == 0u) {
        return NULL;
    }
    DecodeTransString *matched = NULL;
    if (hash_valid) {
        matched = decode_lookup_slot(
            tbl,
            DECODE_KEY_HASH_AND_ID,
            src_hash,
            text_id,
            guest_units,
            src_len
        );
        if (matched == NULL) {
            matched = decode_lookup_slot(
                tbl,
                DECODE_KEY_HASH,
                src_hash,
                0u,
                guest_units,
                src_len
            );
        }
    }
    if (matched == NULL) {
        matched = decode_lookup_slot(
            tbl,
            DECODE_KEY_TEXT_ID,
            0u,
            text_id,
            NULL,
            0u
        );
    }
    return matched;
}

/*
 * Dynamically select the active guest RW ring buffer:
 *   - Prefer the dedicated 64 KiB RW arena at 0x07FF0000..0x07FFFFF0 when mapped in WRITE_PAGES(ctx).
 *   - Fall back to the verified .bss tail 0x00558500..0x00558FF0 when unmapped.
 */
static int decode_select_guest_ring(Context *ctx, uint32_t *out_start, uint32_t *out_end) {
    uint8_t *const *wpages = WRITE_PAGES(ctx);
    if (wpages != NULL && wpages[DECODE_UTF8_ARENA_START >> 12] != NULL) {
        uint32_t base_page = DECODE_UTF8_ARENA_START >> 12;
        uint32_t mapped_pages = 0u;
        while (mapped_pages < DECODE_UTF8_ARENA_PAGES && wpages[base_page + mapped_pages] != NULL) {
            mapped_pages += 1u;
        }
        uint32_t arena_end = DECODE_UTF8_ARENA_START + mapped_pages * 0x1000u - 0x10u;
        if (arena_end > DECODE_UTF8_ARENA_END) {
            arena_end = DECODE_UTF8_ARENA_END;
        }
        if (arena_end > DECODE_UTF8_ARENA_START + 32u) {
            *out_start = DECODE_UTF8_ARENA_START;
            *out_end = arena_end;
            return 1;
        }
    }
    if ((wpages != NULL && wpages[DECODE_UTF8_RING_START >> 12] != NULL) ||
        (ctx->host != NULL && ctx->host->write16 != NULL)) {
        *out_start = DECODE_UTF8_RING_START;
        *out_end = DECODE_UTF8_RING_END;
        return 1;
    }
    return 0;
}

static int decode_is_word_u16(uint16_t c) {
    if ((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_') {
        return 1;
    }
    if (c >= 0x00C0u && c <= 0x00FFu && c != 0x00D7u && c != 0x00F7u) {
        return 1;
    }
    return 0;
}

static uint16_t decode_u16_ascii_lower(uint16_t c) {
    if (c >= 'A' && c <= 'Z') {
        return (uint16_t)(c + ('a' - 'A'));
    }
    if (c >= 0x00C0u && c <= 0x00DEu && c != 0x00D7u) {
        return (uint16_t)(c + 0x20u);
    }
    return c;
}

static int decode_match_u16_ci(const uint16_t *src, uint32_t rem, const char *pat, uint32_t *out_len) {
    uint32_t k = 0u;
    while (pat[k] != '\0') {
        uint8_t b = (uint8_t)pat[k];
        uint16_t want = (uint16_t)b;
        if (k >= rem) {
            return 0;
        }
        if (decode_u16_ascii_lower(src[k]) != decode_u16_ascii_lower(want)) {
            return 0;
        }
        ++k;
    }
    if (k < rem && decode_is_word_u16(src[k])) {
        return 0;
    }
    *out_len = k;
    return 1;
}

/* Match EN and PT-BR button mentions at word boundaries and return replacement token length. */
static int decode_try_match_button_phrase(
    const DecodeUtf8Store *st,
    const uint16_t *src,
    uint32_t idx,
    uint32_t len,
    uint32_t *out_consumed,
    uint16_t *out_repl,
    uint32_t *out_repl_len
) {
    if (idx > 0u && decode_is_word_u16(src[idx - 1u])) {
        return 0;
    }
    const uint16_t *p = src + idx;
    uint32_t rem = len - idx;
    uint32_t mlen = 0u;
    int slot = -1;
    int lr_pair = 0;

    if (decode_match_u16_ci(p, rem, "L/R Buttons", &mlen)) {
        lr_pair = 1;
    } else if (decode_match_u16_ci(p, rem, "A Button", &mlen)) {
        slot = DECODE_BTN_A;
    } else if (decode_match_u16_ci(p, rem, "B Button", &mlen) ||
               (rem >= 8u && p[0] == 0x00D7u && decode_match_u16_ci(p + 1u, rem - 1u, " Button", &mlen) && (++mlen > 0u))) {
        slot = DECODE_BTN_B;
    } else if (decode_match_u16_ci(p, rem, "X Button", &mlen)) {
        slot = DECODE_BTN_X;
    } else if (decode_match_u16_ci(p, rem, "Y Button", &mlen)) {
        slot = DECODE_BTN_Y;
    } else if (decode_match_u16_ci(p, rem, "L Button", &mlen)) {
        slot = DECODE_BTN_L;
    } else if (decode_match_u16_ci(p, rem, "R Button", &mlen)) {
        slot = DECODE_BTN_R;
    } else if (decode_match_u16_ci(p, rem, "START Button", &mlen)) {
        slot = DECODE_BTN_START;
    } else if (decode_match_u16_ci(p, rem, "SELECT Button", &mlen)) {
        slot = DECODE_BTN_SELECT;
    } else if (decode_match_u16_ci(p, rem, "Circle Pad", &mlen) ||
               decode_match_u16_ci(p, rem, "Slide Pad", &mlen)) {
        slot = DECODE_BTN_PAD;
    } else if (rem >= 7u &&
               decode_u16_ascii_lower(p[0]) == 'b' &&
               decode_u16_ascii_lower(p[1]) == 'o' &&
               decode_u16_ascii_lower(p[2]) == 't') {
        /* PT-BR: "Botão <X>" (U+00E3) or "Botões L/R" (U+00F5)
         * ES:    "Botón <X>" (U+00F3) or "Botones L/R" / "Botones L y R" */
        if (rem >= 10u && (p[3] == 0x00F5u || p[3] == 0x00D5u) &&
            decode_u16_ascii_lower(p[4]) == 'e' && decode_u16_ascii_lower(p[5]) == 's' && p[6] == ' ') {
            if (decode_match_u16_ci(p + 7u, rem - 7u, "L/R", &mlen) ||
                decode_match_u16_ci(p + 7u, rem - 7u, "L e R", &mlen)) {
                mlen += 7u;
                lr_pair = 1;
            }
        } else if (rem >= 11u &&
                   decode_u16_ascii_lower(p[3]) == 'o' && decode_u16_ascii_lower(p[4]) == 'n' &&
                   decode_u16_ascii_lower(p[5]) == 'e' && decode_u16_ascii_lower(p[6]) == 's' && p[7] == ' ') {
            if (decode_match_u16_ci(p + 8u, rem - 8u, "L/R", &mlen) ||
                decode_match_u16_ci(p + 8u, rem - 8u, "L y R", &mlen)) {
                mlen += 8u;
                lr_pair = 1;
            }
        } else if ((((p[3] == 0x00E3u || p[3] == 0x00C3u) && decode_u16_ascii_lower(p[4]) == 'o') ||
                    ((p[3] == 0x00F3u || p[3] == 0x00D3u) && decode_u16_ascii_lower(p[4]) == 'n')) &&
                   p[5] == ' ') {
            const uint16_t * q = p + 6u;
            uint32_t qrem = rem - 6u;
            uint32_t sub = 0u;
            if (decode_match_u16_ci(q, qrem, "Deslizante", &sub)) {
                mlen = 6u + sub;
                slot = DECODE_BTN_PAD;
            } else if (decode_match_u16_ci(q, qrem, "START", &sub)) {
                mlen = 6u + sub;
                slot = DECODE_BTN_START;
            } else if (decode_match_u16_ci(q, qrem, "SELECT", &sub)) {
                mlen = 6u + sub;
                slot = DECODE_BTN_SELECT;
            } else if (qrem >= 1u && (qrem == 1u || !decode_is_word_u16(q[1]))) {
                uint16_t ch = q[0];
                /* Only uppercase A/B/X/Y/L/R or U+00D7 so lowercase "botão aí" / "botón a" never false-matches. */
                if (ch == 'A') { mlen = 7u; slot = DECODE_BTN_A; }
                else if (ch == 'B' || ch == 0x00D7u) { mlen = 7u; slot = DECODE_BTN_B; }
                else if (ch == 'X') { mlen = 7u; slot = DECODE_BTN_X; }
                else if (ch == 'Y') { mlen = 7u; slot = DECODE_BTN_Y; }
                else if (ch == 'L') { mlen = 7u; slot = DECODE_BTN_L; }
                else if (ch == 'R') { mlen = 7u; slot = DECODE_BTN_R; }
            }
        }
    }

    if (lr_pair) {
        uint32_t l_len = st->btn_label_lens[DECODE_BTN_L];
        uint32_t r_len = st->btn_label_lens[DECODE_BTN_R];
        memcpy(out_repl, st->btn_labels[DECODE_BTN_L], l_len * sizeof(uint16_t));
        out_repl[l_len] = '/';
        memcpy(out_repl + l_len + 1u, st->btn_labels[DECODE_BTN_R], r_len * sizeof(uint16_t));
        *out_consumed = mlen;
        *out_repl_len = l_len + 1u + r_len;
        return 1;
    }
    if (slot >= 0) {
        uint32_t slen = st->btn_label_lens[slot];
        memcpy(out_repl, st->btn_labels[slot], slen * sizeof(uint16_t));
        *out_consumed = mlen;
        *out_repl_len = slen;
        return 1;
    }
    return 0;
}

static uint32_t decode_rewrite_button_tokens(
    const DecodeUtf8Store *st,
    const uint16_t *src,
    uint32_t src_len,
    uint16_t *dst,
    uint32_t dst_cap
) {
    uint32_t w = 0u;
    uint32_t i = 0u;
    uint16_t repl[64];
    while (i < src_len && w < dst_cap) {
        uint32_t consumed = 0u;
        uint32_t rlen = 0u;
        if (decode_try_match_button_phrase(st, src, i, src_len, &consumed, repl, &rlen) &&
            w + rlen <= dst_cap) {
            memcpy(dst + w, repl, rlen * sizeof(uint16_t));
            w += rlen;
            i += consumed;
            continue;
        }
        dst[w++] = src[i++];
    }
    return w;
}

static uint32_t decode_write_guest_ring(
    Context *ctx,
    DecodeUtf8Store *st,
    const DecodeUtf8Table *tbl,
    DecodeTransString *entry
) {
    uint32_t ring_start = 0u;
    uint32_t ring_end = 0u;
    if (!decode_select_guest_ring(ctx, &ring_start, &ring_end)) {
        return 0u;
    }

    if (UNLIKELY(st->active_ring_start != ring_start || st->active_ring_end != ring_end)) {
        st->active_ring_start = ring_start;
        st->active_ring_end = ring_end;
        st->ring_cursor = ring_start;
        /* Advance stream position past maximum arena size so stale cached addresses invalidate in O(1). */
        st->ring_stream_pos += 0x100000ULL;
    }

    uint32_t ring_bytes = ring_end - ring_start;
    uint32_t max_units = (ring_bytes / 2u) - 1u;
    const uint16_t *utf16_src = tbl->u16_pool + entry->utf16_off;
    uint32_t write_units = entry->utf16_len;

    uint16_t formatted_buf[DECODE_UTF8_MAX_SOURCE_UNITS + 256u];
    if (st->active_glyph_family != (uint8_t)DECODE_GLYPH_3DS && write_units > 0u &&
        write_units <= DECODE_UTF8_MAX_SOURCE_UNITS) {
        uint32_t rewritten_len = decode_rewrite_button_tokens(
            st,
            utf16_src,
            write_units,
            formatted_buf,
            (uint32_t)(sizeof(formatted_buf) / sizeof(formatted_buf[0])) - 1u
        );
        utf16_src = formatted_buf;
        write_units = rewritten_len;
    }

    if (write_units > max_units) {
        write_units = max_units;
        if (write_units > 0u &&
            utf16_src[write_units - 1u] >= 0xD800u &&
            utf16_src[write_units - 1u] <= 0xDBFFu) {
            write_units -= 1u;
        }
    }
    uint32_t need_bytes = (write_units + 1u) * 2u;

    /* Reuse existing guest ring allocation if it still resides in the active arena without overwrite. */
    if (entry->has_cached_addr &&
        (st->ring_stream_pos - entry->cached_stream_pos) <= (uint64_t)ring_bytes) {
        uint32_t addr = entry->cached_guest_addr;
        uint32_t end_addr = addr + write_units * 2u;
        uint8_t *const *rpages = READ_PAGES(ctx);
        int readable = (rpages != NULL &&
                        rpages[addr >> 12] != NULL &&
                        rpages[end_addr >> 12] != NULL) ||
                       (ctx->host != NULL && ctx->host->read16 != NULL);
        if (readable && addr >= ring_start && addr + need_bytes <= ring_end) {
            uint16_t expected_first = write_units > 0u ? utf16_src[0] : 0u;
            if (mem_read16(ctx, addr) == expected_first &&
                mem_read16(ctx, end_addr) == 0u) {
                return addr;
            }
        }
    }

    st->ring_cursor = (st->ring_cursor + 1u) & ~1u;
    if (st->ring_cursor < ring_start || st->ring_cursor + need_bytes > ring_end) {
        if (st->ring_cursor >= ring_start && st->ring_cursor <= ring_end) {
            st->ring_stream_pos += (uint64_t)(ring_end - st->ring_cursor);
        }
        st->ring_cursor = ring_start;
    }

    /* Even 2-byte alignment ensures no 16-bit code unit ever splits across a 4 KiB page boundary. */
    uint32_t guest_addr = st->ring_cursor;
    uint64_t alloc_pos = st->ring_stream_pos;
    st->ring_cursor += need_bytes;
    st->ring_stream_pos += (uint64_t)need_bytes;

    for (uint32_t i = 0u; i < write_units; ++i) {
        mem_write16(ctx, guest_addr + i * 2u, utf16_src[i]);
    }
    mem_write16(ctx, guest_addr + write_units * 2u, 0u);

    entry->cached_guest_addr = guest_addr;
    entry->cached_stream_pos = alloc_pos;
    entry->has_cached_addr = 1u;
    return guest_addr;
}

static uint32_t decode_btx_apply_override(
    Context *ctx,
    uint32_t btx_addr,
    uint32_t text_id,
    uint32_t section_id,
    uint32_t orig_str_addr
) {
    (void)btx_addr;
    (void)section_id;

    decode_ensure_initialized();
    if (LIKELY(g_utf8_store.vanilla_bypass ||
               (g_utf8_store.base_table.string_count == 0u &&
                g_utf8_store.override_table.string_count == 0u))) {
        return orig_str_addr;
    }

    uint16_t guest_units[DECODE_UTF8_MAX_SOURCE_UNITS];
    uint64_t src_hash = DECODE_FNV1A64_BASIS;
    uint32_t src_len = 0u;
    int hash_valid = 1;

    for (;;) {
        uint16_t cu = mem_read16(ctx, orig_str_addr + src_len * 2u);
        if (cu == 0u) {
            break;
        }
        if (UNLIKELY(src_len >= DECODE_UTF8_MAX_SOURCE_UNITS)) {
            hash_valid = 0;
            break;
        }
        guest_units[src_len++] = cu;
        src_hash ^= (uint64_t)(cu & 0xFFu);
        src_hash *= DECODE_FNV1A64_PRIME;
        src_hash ^= (uint64_t)(cu >> 8);
        src_hash *= DECODE_FNV1A64_PRIME;
    }

    /* User overrides always win over shared language bundles regardless of key specificity. */
    const DecodeUtf8Table *owner_tbl = &g_utf8_store.override_table;
    DecodeTransString *matched = decode_lookup_table(
        &g_utf8_store.override_table,
        hash_valid,
        src_hash,
        text_id,
        guest_units,
        src_len
    );
    if (matched == NULL) {
        owner_tbl = &g_utf8_store.base_table;
        matched = decode_lookup_table(
            &g_utf8_store.base_table,
            hash_valid,
            src_hash,
            text_id,
            guest_units,
            src_len
        );
    }
    if (matched == NULL) {
        return orig_str_addr;
    }

    uint32_t ring_addr = decode_write_guest_ring(ctx, &g_utf8_store, owner_tbl, matched);
    return ring_addr != 0u ? ring_addr : orig_str_addr;
}

/*
 * BtxLookupString @ 0x0031C07C (ARM, 39 instructions)
 *
 * Signature:
 *   const uint16_t *BtxLookupString(const void *btx, uint32_t text_id, uint32_t section_id);
 *
 * Verifies the "BTX " header magic via *0x004EBDC0 ("BTX " @ 0x004D8FFC), locates `section_id`
 * (`r2`, initialized to 1 at 0x004EBDD8), binary-searches the sorted 8-byte `(text_id, rel_ptr)`
 * table via 0x002CAA30, and returns `&entry + entry->rel_ptr` (guest UTF-16LE pointer) in `r0`.
 */
RECOMP_OVERRIDE(0x0031C07C) {
    (void)&vfp_vector;
    if (UNLIKELY(ctx->budget < 512)) {
        ctx->r[15] = 0x0031C07Cu;
        ctx->thumb = 0u;
        ctx->exit = EXIT_BUDGET;
        return RECOMP_STOPPED;
    }

    uint32_t btx_addr = ctx->r[0];
    uint32_t text_id = ctx->r[1];
    uint32_t section_id = ctx->r[2];

    ctx->r[15] = 0x0031C07Cu & ~1u;
    ctx->thumb = 0x0031C07Cu & 1u;
    CALL(RECOMP_ORIGINAL(0x0031C07C));

    if (ctx->r[0] != 0u) {
        ctx->r[0] = decode_btx_apply_override(ctx, btx_addr, text_id, section_id, ctx->r[0]);
    }
    RETURN();
}
