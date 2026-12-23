/*
 * Quality-of-Life and Analog Camera Overrides for Digimon World Re:Digitize Decode (3DS)
 * Title: P10_EXE | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Native PC quality-of-life and camera enhancements for 3DS Decode with lazy-cached
 * runtime environment variable toggles:
 *   - DECODE_VANILLA=1            Master switch: disables all mods for 1:1 original behavior.
 *   - DECODE_NO_ANALOG_CAMERA=1   Disables C-Stick / ZL / ZR analog 3D field camera.
 *   - DECODE_NO_SMART_AI=1        Disables BattleAI cooldown, steering, and wait reductions.
 *   - DECODE_NO_STAGE_LIFESPAN=1  Disables evolution-stage lifespan scaling.
 *   - DECODE_NO_FAST_TEXT=1       Disables 3x dialogue character reveal speed.
 *   - DECODE_NO_ANALOG_RUN=1      Disables gradual analog walk/run and B-button sprint.
 */

#ifndef _CRT_SECURE_NO_WARNINGS
#define _CRT_SECURE_NO_WARNINGS
#endif

#include <stdlib.h>
#include "overrides.h"

#ifdef _WIN32
__declspec(dllimport) unsigned long __stdcall GetEnvironmentVariableA(
    const char *lpName, char *lpBuffer, unsigned long nSize);
#endif

/* Mathematical constants matching ARM11 VFPv2 single-precision literals in P10_EXE. */
#define DECODE_PI      3.14159265358979323846f
#define DECODE_HALF_PI 1.57079632679489661923f

/* Global 3DS P10_EXE addresses verified in extracted/code.bin (base 0x00100000). */
#define DECODE_GLOBAL_KEEP_TABLE_VA    0x004E7D00u
#define DECODE_ACTIVE_PAD_INDEX_VA     0x004E50D4u
#define DECODE_CAM_OPTIONS_VA          0x004E50D8u
#define DECODE_FRAME_TICKS_VA          0x004EB418u
#define DECODE_ADDRESS_ARBITER_VA      0x004EC270u
#define DECODE_TEXT_SPEED_TABLE_VA     0x004B1E10u
#define DECODE_SAVE_STATE_BASE_VA      0x004FB678u
#define DECODE_ACTIVE_ROSTER_SLOT_VA   0x004FD268u
#define DECODE_TEXT_SPEED_INDEX_VA     0x004FD410u
#define DECODE_PAD0_STATE_VA           0x00525BA0u
#define DECODE_PAD1_STATE_VA           0x00525A90u
#define DECODE_EXTRAPAD_MGR_VA         0x00525D70u
#define DECODE_EXTRAPAD_WANT_CONN_VA   0x00525D81u
#define DECODE_EXTRAPAD_LIGHT_EVENT_VA 0x00525D94u
#define DECODE_RESOURCE_MGR_VA         0x0052A934u
#define DECODE_HID_SHM_PTR_VA          0x00538C64u

/* Host C-stick / ZL / ZR extension written at the unused tail of the 4 KiB HID shared page. */
#define DECODE_HID_CSTICK_EXT_OFF      0x0F00u
#define DECODE_HID_CSTICK_MAGIC        0x4353544Bu

/* PadState struct offsets (0x00525BA0 / 0x00525A90, updated by 0x001080B4). */
#define DECODE_PAD_HELD_OFF     0x08u
#define DECODE_PAD_CIRCLE_X_OFF 0x14u
#define DECODE_PAD_CIRCLE_Y_OFF 0x18u
#define DECODE_PAD_CSTICK_X_OFF 0x1Cu
#define DECODE_PAD_CSTICK_Y_OFF 0x20u
#define DECODE_PAD_BTN_ZL       0x00004000u
#define DECODE_PAD_BTN_ZR       0x00008000u
#define DECODE_PAD_BTN_CS_RIGHT 0x01000000u
#define DECODE_PAD_BTN_CS_LEFT  0x02000000u
#define DECODE_PAD_BTN_CS_UP    0x04000000u
#define DECODE_PAD_BTN_CS_DOWN  0x08000000u

/* SceneTamerCamera struct offsets (vptr @ 0x004CCCCC). */
#define DECODE_CAM_TARGET_OFF       0x0ACu
#define DECODE_CAM_PITCH_OFF        0x0C8u
#define DECODE_CAM_YAW_OFF          0x0CCu
#define DECODE_CAM_PITCH_HI_OFF     0x0D0u
#define DECODE_CAM_PITCH_LO_OFF     0x0D4u
#define DECODE_CAM_LOCK_FLAG_OFF    0x140u
#define DECODE_CAM_PITCH_SNAP_OFF   0x148u
#define DECODE_CAM_INPUT_ACTIVE_OFF 0x14Cu

/* Full-deflection camera angular speeds (150 deg/s yaw, 105 deg/s pitch). */
#define DECODE_CAM_YAW_RAD_PER_SEC   2.61799388f
#define DECODE_CAM_PITCH_RAD_PER_SEC 1.83259571f

/* PlayerMove / IBaseSceneChara subobject offsets (0x00158504 & 0x004604AC). */
#define DECODE_PM_ACTIVE_OFF     0x59u
#define DECODE_PM_RUN_SPEED_OFF  0x64u
#define DECODE_PM_WALK_SPEED_OFF 0x68u

/* Battle AI struct offsets (3DS P10_EXE layout). */
#define DECODE_BATTLE_AI_TIMER_OFF     0xE8u
#define DECODE_BATTLE_AI_FLAG_OFF      0xECu
#define DECODE_BATTLE_STEER_DX_OFF     0x38u
#define DECODE_BATTLE_STEER_DZ_OFF     0x3Cu
#define DECODE_EVAL_TIMER_TICKS_OFF    0x08u

/* SaveState Partner & Digimon roster offsets (0x0014A5C0, 0x0014BBF0, 0x00149800). */
#define DECODE_ROSTER_SPECIES_OFF      0x17B4u
#define DECODE_ROSTER_STRIDE           0x5Cu
#define DECODE_PARTNER_ARRAY_OFF       0x1CACu
#define DECODE_PARTNER_STRIDE          0x74u
#define DECODE_PARTNER_WARN_LIFE_OFF   0x04u
#define DECODE_PARTNER_DEATH_LIFE_OFF  0x08u
#define DECODE_PARTNER_DYING_MAIN_OFF  0x18u
#define DECODE_PARTNER_DYING_SUB_OFF   0x20u
#define DECODE_HAS_PARTNER_OFF         0x3C3Cu
#define DECODE_ACTIVE_PARTNER_IDX_OFF  0x3C40u
#define DECODE_DYING_MAIN_INIT_TICKS   0x8CA0u
#define DECODE_MAX_SPECIES_ID          247u
#define DECODE_KCAP_MAGIC              0x5041434Bu

/* Dialogue Message struct offset (0x00412894 & 0x004132A8). */
#define DECODE_MSG_CHAR_DELAY_OFF 0x94u

typedef struct DecodeQolConfig {
    uint8_t initialized;
    uint8_t vanilla;
    uint8_t analog_camera;
    uint8_t smart_ai;
    uint8_t stage_lifespan;
    uint8_t fast_text;
    uint8_t analog_run;
} DecodeQolConfig;

static DecodeQolConfig g_qol_cfg;

/* Guard state for restoring PlayerMove speeds across budget-unwind interruptions. */
static uint32_t g_pm_dirty_self;
static float g_pm_saved_run;
static float g_pm_saved_walk;

/* Partner lifespan remainder accumulators and cross-tick delta tracker. */
static uint32_t g_life_rem_warn;
static uint32_t g_life_rem_death;
static uint8_t g_life_tracked_valid;
static uint32_t g_life_partner_idx;
static uint32_t g_life_species_id;
static uint32_t g_life_last_warn;
static uint32_t g_life_last_death;
static uint32_t g_life_last_dying;

static int decode_read_env(const char *name, char *buf, size_t cap) {
#ifdef _WIN32
    unsigned long n = GetEnvironmentVariableA(name, buf, (unsigned long)cap);
    if (n > 0u && n < (unsigned long)cap) {
        buf[n] = '\0';
        return 1;
    }
    if (n == 0u) {
        buf[0] = '\0';
        return 0;
    }
#endif
    const char *val = getenv(name);
    if (val == NULL || val[0] == '\0') {
        buf[0] = '\0';
        return 0;
    }
    size_t len = strlen(val);
    if (len >= cap) len = cap - 1u;
    memcpy(buf, val, len);
    buf[len] = '\0';
    return 1;
}

static int decode_env_truthy(const char *name) {
    char buf[32];
    if (!decode_read_env(name, buf, sizeof(buf))) return 0;
    return strcmp(buf, "0") != 0 && strcmp(buf, "false") != 0 && strcmp(buf, "FALSE") != 0;
}

static int decode_analog_camera_enabled(void) {
    if (decode_env_truthy("DECODE_VANILLA")) return 0;
    return !decode_env_truthy("DECODE_NO_ANALOG_CAMERA");
}

static float decode_camera_sensitivity(void) {
    char buf[32];
    if (!decode_read_env("DECODE_CAM_SENS", buf, sizeof(buf))) return 1.0f;
    char *end = NULL;
    float parsed = strtof(buf, &end);
    if (end == buf || !isfinite(parsed)) return 1.0f;
    if (parsed < 0.25f) return 0.25f;
    if (parsed > 3.0f) return 3.0f;
    return parsed;
}

static const DecodeQolConfig *decode_qol_config(void) {
    if (UNLIKELY(!g_qol_cfg.initialized)) {
        uint8_t vanilla = (uint8_t)decode_env_truthy("DECODE_VANILLA");
        g_qol_cfg.vanilla = vanilla;
        g_qol_cfg.analog_camera = (uint8_t)(!vanilla && !decode_env_truthy("DECODE_NO_ANALOG_CAMERA"));
        g_qol_cfg.smart_ai = (uint8_t)(!vanilla && !decode_env_truthy("DECODE_NO_SMART_AI"));
        g_qol_cfg.stage_lifespan = (uint8_t)(!vanilla && !decode_env_truthy("DECODE_NO_STAGE_LIFESPAN"));
        g_qol_cfg.fast_text = (uint8_t)(!vanilla && !decode_env_truthy("DECODE_NO_FAST_TEXT"));
        g_qol_cfg.analog_run = (uint8_t)(!vanilla && !decode_env_truthy("DECODE_NO_ANALOG_RUN"));
        g_qol_cfg.initialized = 1u;
    }
    return &g_qol_cfg;
}

static ALWAYS_INLINE float decode_read_f32(Context *ctx, uint32_t addr) {
    uint32_t bits = mem_read32(ctx, addr);
    float val;
    memcpy(&val, &bits, sizeof(val));
    return val;
}

static ALWAYS_INLINE void decode_write_f32(Context *ctx, uint32_t addr, float val) {
    uint32_t bits;
    memcpy(&bits, &val, sizeof(bits));
    mem_write32(ctx, addr, bits);
}

static ALWAYS_INLINE float decode_clamp_f32(float val, float lo, float hi) {
    if (val < lo) return lo;
    if (val > hi) return hi;
    return val;
}

static float decode_wrap_angle(float angle) {
    const float two_pi = 2.0f * DECODE_PI;
    angle = fmodf(angle, two_pi);
    if (angle >= DECODE_PI) {
        angle -= two_pi;
    } else if (angle < -DECODE_PI) {
        angle += two_pi;
    }
    return angle;
}

/* Matches GetPadState @ 0x00312BA8 (`r0 == 0 ? 0x00525BA0 : 0x00525A90`). */
static ALWAYS_INLINE uint32_t decode_active_pad_va(Context *ctx) {
    uint32_t pad_idx = mem_read32(ctx, DECODE_ACTIVE_PAD_INDEX_VA);
    return (pad_idx == 0u) ? DECODE_PAD0_STATE_VA : DECODE_PAD1_STATE_VA;
}

/*
 * Non-intrusive lookup in g_ResourceManager (0x0052A934), matching 0x003277A0
 * without overriding any reserved Keep/Resource functions.
 */
static uint32_t decode_resolve_resource_entry(Context *ctx, uint32_t handle) {
    if (handle == 0u) return 0u;
    uint32_t capacity = mem_read32(ctx, DECODE_RESOURCE_MGR_VA);
    if (capacity == 0u) return 0u;
    uint32_t slot = handle % capacity;
    uint32_t handle_table = mem_read32(ctx, DECODE_RESOURCE_MGR_VA + 0x0Cu);
    if (handle_table == 0u || mem_read32(ctx, handle_table + slot * 4u) != handle) {
        return 0u;
    }
    uint32_t entry_array = mem_read32(ctx, DECODE_RESOURCE_MGR_VA + 0x10u);
    if (entry_array == 0u) return 0u;
    return entry_array + slot * 36u;
}

/*
 * Reads the active partner's evolution stage (1=Baby I .. 6=Ultimate) from
 * GlobalKeepData.res sub-entry 0, matching 0x00309D58 and 0x0014AA0C.
 */
static uint8_t decode_read_partner_stage(Context *ctx, uint32_t species_id) {
    if (species_id == 0u) return 0u;

    uint32_t root_handle = mem_read32(ctx, DECODE_GLOBAL_KEEP_TABLE_VA + 0x10u);
    uint32_t root_entry = decode_resolve_resource_entry(ctx, root_handle);
    if (root_entry == 0u) return 0u;
    if ((mem_read8(ctx, root_entry) & 0x80u) != 0u || mem_read8(ctx, root_entry + 1u) != 3u) {
        return 0u;
    }
    if (mem_read16(ctx, root_entry + 2u) == 0u) return 0u;

    uint32_t sub_table = mem_read32(ctx, root_entry + 4u);
    if (sub_table == 0u) return 0u;
    uint32_t sub0_handle = mem_read32(ctx, sub_table);
    uint32_t sub0_entry = decode_resolve_resource_entry(ctx, sub0_handle);
    if (sub0_entry == 0u) return 0u;
    if ((mem_read8(ctx, sub0_entry) & 0x80u) != 0u || mem_read8(ctx, sub0_entry + 1u) != 3u) {
        return 0u;
    }

    uint32_t kcap_ptr = mem_read32(ctx, sub0_entry + 0x10u);
    if (kcap_ptr == 0u) return 0u;
    if (mem_read32(ctx, kcap_ptr) != DECODE_KCAP_MAGIC || mem_read32(ctx, kcap_ptr + 4u) != 1u) {
        return 0u;
    }

    uint32_t idx = ((species_id > DECODE_MAX_SPECIES_ID) ? DECODE_MAX_SPECIES_ID : species_id) - 1u;
    uint32_t count = mem_read32(ctx, kcap_ptr + 0x10u);
    uint32_t table_off = mem_read32(ctx, kcap_ptr + 0x18u);
    if (table_off == 0u || idx >= count) return 0u;

    uint32_t flags = mem_read32(ctx, kcap_ptr + 0x0Cu);
    uint32_t entry_ptr = 0u;
    if ((flags & 1u) != 0u) {
        uint32_t base_off = mem_read32(ctx, kcap_ptr + table_off);
        uint32_t stride = mem_read32(ctx, kcap_ptr + table_off + 4u);
        entry_ptr = kcap_ptr + base_off + idx * stride;
    } else {
        uint32_t item_off = mem_read32(ctx, kcap_ptr + table_off + idx * 8u);
        if (item_off == 0u) return 0u;
        entry_ptr = kcap_ptr + item_off;
    }
    return mem_read8(ctx, entry_ptr + 0x06u);
}

static uint32_t decode_scale_lifespan_drain(uint32_t delta, uint32_t drain_quarters, uint32_t *rem_inout) {
    if (delta == 0u) return 0u;
    uint32_t total = delta * drain_quarters + *rem_inout;
    uint32_t effective_drain = total / 4u;
    *rem_inout = total % 4u;
    return (delta > effective_drain) ? (delta - effective_drain) : 0u;
}

static void decode_apply_fast_text_speed(Context *ctx, uint32_t msg_self) {
    static const uint32_t kVanillaSpeeds[5] = {300u, 450u, 600u, 750u, 900u};
    static const uint32_t kFastSpeeds[5] = {100u, 150u, 200u, 250u, 300u};

    if (WRITE_PAGES(ctx)[DECODE_TEXT_SPEED_TABLE_VA >> 12] != NULL &&
        mem_read32(ctx, DECODE_TEXT_SPEED_TABLE_VA) == kVanillaSpeeds[0]) {
        for (uint32_t i = 0u; i < 5u; ++i) {
            if (mem_read32(ctx, DECODE_TEXT_SPEED_TABLE_VA + i * 4u) == kVanillaSpeeds[i]) {
                mem_write32(ctx, DECODE_TEXT_SPEED_TABLE_VA + i * 4u, kFastSpeeds[i]);
            }
        }
    }

    if (msg_self == 0u) return;
    uint32_t speed_idx = mem_read32(ctx, DECODE_TEXT_SPEED_INDEX_VA);
    if (speed_idx < 5u) {
        uint32_t cur_delay = mem_read32(ctx, msg_self + DECODE_MSG_CHAR_DELAY_OFF);
        if (cur_delay == kVanillaSpeeds[speed_idx]) {
            mem_write32(ctx, msg_self + DECODE_MSG_CHAR_DELAY_OFF, kFastSpeeds[speed_idx]);
        }
    }
}

/*
 * Reads the host C-stick / ZL / ZR extension block written by hid::update() into
 * the unused tail (+0x0F00) of the 4 KiB HID shared memory page. P10_EXE stripped
 * nn::hid::CTR::ExtraPad::Initialize(), leaving 0x004EC1E8 == 0 so ir:USER never
 * starts; this direct HID extension guarantees reliable right-stick camera input.
 */
static int decode_read_host_cstick(Context *ctx, float *out_x, float *out_y, uint32_t *out_extra) {
    *out_x = 0.0f;
    *out_y = 0.0f;
    *out_extra = 0u;
    if (READ_PAGES(ctx)[DECODE_HID_SHM_PTR_VA >> 12] == NULL) {
        return 0;
    }
    uint32_t hid_shm = mem_read32(ctx, DECODE_HID_SHM_PTR_VA);
    if (hid_shm == 0u || (hid_shm & 0xFFFu) != 0u || READ_PAGES(ctx)[hid_shm >> 12] == NULL) {
        return 0;
    }
    uint32_t ext_va = hid_shm + DECODE_HID_CSTICK_EXT_OFF;
    if (mem_read32(ctx, ext_va) != DECODE_HID_CSTICK_MAGIC) {
        return 0;
    }
    float hx = decode_read_f32(ctx, ext_va + 4u);
    float hy = decode_read_f32(ctx, ext_va + 8u);
    uint32_t extra = mem_read32(ctx, ext_va + 12u);
    if (!isfinite(hx)) hx = 0.0f;
    if (!isfinite(hy)) hy = 0.0f;
    *out_x = decode_clamp_f32(hx, -1.0f, 1.0f);
    *out_y = decode_clamp_f32(hy, -1.0f, 1.0f);
    *out_extra = extra;
    return 1;
}

/*
 * 1. SceneTamerCamera::input @ 0x0015C8B8 (ARM)
 *
 * Runs original L/R/D-Pad camera input, mirrors host C-stick state into PadState
 * (+0x1C/+0x20) when P10_EXE's stripped ExtraPad path leaves them zero, and keeps
 * g_ExtraPadManager signaled for compatibility.
 */
RECOMP_OVERRIDE(0x0015C8B8) {
    if (!decode_analog_camera_enabled()) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0015C8B8));
    }

    ctx->r[15] = 0x0015C8B8u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x0015C8B8));

    {
        uint32_t pad_va = decode_active_pad_va(ctx);
        float hx = 0.0f, hy = 0.0f;
        uint32_t extra = 0u;
        if (decode_read_host_cstick(ctx, &hx, &hy, &extra)) {
            float cur_x = decode_read_f32(ctx, pad_va + DECODE_PAD_CSTICK_X_OFF);
            float cur_y = decode_read_f32(ctx, pad_va + DECODE_PAD_CSTICK_Y_OFF);
            if (!isfinite(cur_x)) cur_x = 0.0f;
            if (!isfinite(cur_y)) cur_y = 0.0f;
            if (cur_x == 0.0f && cur_y == 0.0f && (hx != 0.0f || hy != 0.0f)) {
                decode_write_f32(ctx, pad_va + DECODE_PAD_CSTICK_X_OFF, hx);
                decode_write_f32(ctx, pad_va + DECODE_PAD_CSTICK_Y_OFF, hy);
            }
        }
    }

    if (mem_read8(ctx, DECODE_EXTRAPAD_WANT_CONN_VA) == 0u) {
        mem_write8(ctx, DECODE_EXTRAPAD_WANT_CONN_VA, 1u);
        int32_t ev_state = (int32_t)mem_read32(ctx, DECODE_EXTRAPAD_LIGHT_EVENT_VA);
        mem_write32(ctx, DECODE_EXTRAPAD_LIGHT_EVENT_VA, 1u);
        if (ev_state < 0 && ctx->host != NULL && ctx->host->svc != NULL) {
            uint32_t arbiter = mem_read32(ctx, DECODE_ADDRESS_ARBITER_VA);
            if (arbiter != 0u) {
                uint32_t ret_pc = ctx->r[15] | ctx->thumb;
                ctx->r[0] = arbiter;
                ctx->r[1] = DECODE_EXTRAPAD_LIGHT_EVENT_VA;
                ctx->r[2] = 0u; /* ArbitrationType::Signal */
                ctx->r[3] = 0xFFFFFFFFu;
                ctx->host->svc(ctx, 0x22u);
                if (UNLIKELY(ctx->exit)) return RECOMP_STOPPED;
                return ret_pc;
            }
        }
    }

    RETURN();
}

/*
 * 2. SceneTamerCamera::update @ 0x0015CA74 (ARM)
 *
 * Applies smooth C-Stick (and ZL/ZR) yaw/pitch rotation before the original
 * SceneTamerCamera::update computes the frame's 3D view matrix at 0x0015BBC8.
 * Respects both P10_EXE's in-game OptionMenu camera reverse flags (0x004E50D8)
 * and Re:Code host camera invert/sensitivity settings.
 */
RECOMP_OVERRIDE(0x0015CA74) {
    if (!decode_analog_camera_enabled()) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0015CA74));
    }

    uint32_t self = ctx->r[0];
    if (self != 0u &&
        mem_read8(ctx, self + DECODE_CAM_LOCK_FLAG_OFF) == 0u &&
        mem_read8(ctx, self + DECODE_CAM_INPUT_ACTIVE_OFF) != 0u &&
        mem_read32(ctx, self + DECODE_CAM_TARGET_OFF) != 0u) {
        uint32_t pad_va = decode_active_pad_va(ctx);
        float cx = decode_read_f32(ctx, pad_va + DECODE_PAD_CSTICK_X_OFF);
        float cy = decode_read_f32(ctx, pad_va + DECODE_PAD_CSTICK_Y_OFF);
        if (!isfinite(cx)) cx = 0.0f;
        if (!isfinite(cy)) cy = 0.0f;
        cx = decode_clamp_f32(cx, -1.0f, 1.0f);
        cy = decode_clamp_f32(cy, -1.0f, 1.0f);

        uint32_t extra = 0u;
        float hx = 0.0f, hy = 0.0f;
        if (decode_read_host_cstick(ctx, &hx, &hy, &extra)) {
            if (cx == 0.0f && cy == 0.0f) {
                cx = hx;
                cy = hy;
                if (hx != 0.0f || hy != 0.0f) {
                    decode_write_f32(ctx, pad_va + DECODE_PAD_CSTICK_X_OFF, hx);
                    decode_write_f32(ctx, pad_va + DECODE_PAD_CSTICK_Y_OFF, hy);
                }
            }
        }

        uint32_t held = mem_read32(ctx, pad_va + DECODE_PAD_HELD_OFF) | extra;
        if (cx == 0.0f) {
            if ((held & (DECODE_PAD_BTN_CS_RIGHT | DECODE_PAD_BTN_CS_LEFT)) != 0u) {
                cx = ((held & DECODE_PAD_BTN_CS_RIGHT) ? 1.0f : 0.0f) -
                     ((held & DECODE_PAD_BTN_CS_LEFT) ? 1.0f : 0.0f);
            } else {
                cx = ((held & DECODE_PAD_BTN_ZR) ? 1.0f : 0.0f) -
                     ((held & DECODE_PAD_BTN_ZL) ? 1.0f : 0.0f);
            }
        }
        if (cy == 0.0f && (held & (DECODE_PAD_BTN_CS_UP | DECODE_PAD_BTN_CS_DOWN)) != 0u) {
            cy = ((held & DECODE_PAD_BTN_CS_UP) ? 1.0f : 0.0f) -
                 ((held & DECODE_PAD_BTN_CS_DOWN) ? 1.0f : 0.0f);
        }

        if (cx != 0.0f || cy != 0.0f) {
            /* 0x004E50D8[0] = Left/Right Camera Reverse, [1] = Up/Down Camera Reverse (verified @ 0x0030839C). */
            int game_inv_x = 0;
            int game_inv_y = 0;
            if (READ_PAGES(ctx)[DECODE_CAM_OPTIONS_VA >> 12] != NULL) {
                game_inv_x = mem_read8(ctx, DECODE_CAM_OPTIONS_VA + 0u) != 0u;
                game_inv_y = mem_read8(ctx, DECODE_CAM_OPTIONS_VA + 1u) != 0u;
            }
            if (game_inv_x ^ decode_env_truthy("DECODE_INVERT_CAM_X")) {
                cx = -cx;
            }
            if (game_inv_y ^ decode_env_truthy("DECODE_INVERT_CAM_Y")) {
                cy = -cy;
            }

            int32_t ticks = (int32_t)mem_read32(ctx, DECODE_FRAME_TICKS_VA);
            float dt = (ticks > 0) ? ((float)ticks * (1.0f / 300.0f)) : (1.0f / 30.0f);
            if (dt > 0.1f) dt = 0.1f;
            float sens = decode_camera_sensitivity();

            float pitch = decode_read_f32(ctx, self + DECODE_CAM_PITCH_OFF);
            float yaw = decode_read_f32(ctx, self + DECODE_CAM_YAW_OFF);
            float b0 = decode_read_f32(ctx, self + DECODE_CAM_PITCH_HI_OFF);
            float b1 = decode_read_f32(ctx, self + DECODE_CAM_PITCH_LO_OFF);

            if (isfinite(pitch) && isfinite(yaw)) {
                yaw = decode_wrap_angle(yaw - cx * DECODE_CAM_YAW_RAD_PER_SEC * sens * dt);
                pitch -= cy * DECODE_CAM_PITCH_RAD_PER_SEC * sens * dt;

                if (isfinite(b0) && isfinite(b1) && fabsf(b0 - b1) > 1e-4f) {
                    float lo = (b0 < b1) ? b0 : b1;
                    float hi = (b0 > b1) ? b0 : b1;
                    pitch = decode_clamp_f32(pitch, lo, hi);
                }
                pitch = decode_clamp_f32(pitch, -DECODE_HALF_PI, DECODE_HALF_PI);

                if (cy != 0.0f) {
                    mem_write8(ctx, self + DECODE_CAM_PITCH_SNAP_OFF, 0u);
                }
                decode_write_f32(ctx, self + DECODE_CAM_PITCH_OFF, pitch);
                decode_write_f32(ctx, self + DECODE_CAM_YAW_OFF, yaw);
            }
        }
    }

    TAIL_CALL(RECOMP_ORIGINAL(0x0015CA74));
}

/*
 * 3. PlayerMove::update @ 0x00158504 (ARM)
 *
 * Scales default run speed (+0x64) proportionally to Circle Pad tilt (0.70x walk
 * up to 1.30x run) and converts B-button walk speed (+0x68, read by virtual slot 9
 * at 0x004604AC) into a 1.75x sprint.
 */
RECOMP_OVERRIDE(0x00158504) {
    uint32_t self = ctx->r[0];
    if (g_pm_dirty_self != 0u && g_pm_dirty_self == self) {
        decode_write_f32(ctx, self + DECODE_PM_RUN_SPEED_OFF, g_pm_saved_run);
        decode_write_f32(ctx, self + DECODE_PM_WALK_SPEED_OFF, g_pm_saved_walk);
        g_pm_dirty_self = 0u;
    }

    if (!decode_qol_config()->analog_run || self == 0u ||
        mem_read8(ctx, self + DECODE_PM_ACTIVE_OFF) == 0u) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00158504));
    }

    float base_run = decode_read_f32(ctx, self + DECODE_PM_RUN_SPEED_OFF);
    float base_walk = decode_read_f32(ctx, self + DECODE_PM_WALK_SPEED_OFF);
    if (!(isfinite(base_run) && isfinite(base_walk) && base_run > 0.0f && base_walk > 0.0f)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00158504));
    }

    uint32_t pad_va = decode_active_pad_va(ctx);
    float sx = decode_read_f32(ctx, pad_va + DECODE_PAD_CIRCLE_X_OFF);
    float sy = decode_read_f32(ctx, pad_va + DECODE_PAD_CIRCLE_Y_OFF);
    float mag = (isfinite(sx) && isfinite(sy)) ? decode_clamp_f32(hypotf(sx, sy), 0.0f, 1.0f) : 0.0f;

    if (mag > 0.0f) {
        float min_walk = base_walk * 0.70f;
        float max_run = base_run * 1.30f;
        float analog_speed = min_walk + (max_run - min_walk) * mag;
        float sprint_mag = (mag > 0.45f) ? mag : 0.45f;
        float sprint_speed = base_run * 1.75f * sprint_mag;

        g_pm_dirty_self = self;
        g_pm_saved_run = base_run;
        g_pm_saved_walk = base_walk;
        decode_write_f32(ctx, self + DECODE_PM_RUN_SPEED_OFF, analog_speed);
        decode_write_f32(ctx, self + DECODE_PM_WALK_SPEED_OFF, sprint_speed);
    }

    ctx->r[15] = 0x00158504u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x00158504));

    if (g_pm_dirty_self == self) {
        decode_write_f32(ctx, self + DECODE_PM_RUN_SPEED_OFF, base_run);
        decode_write_f32(ctx, self + DECODE_PM_WALK_SPEED_OFF, base_walk);
        g_pm_dirty_self = 0u;
    }

    RETURN();
}

/*
 * 4. AI::BattleAI::update @ 0x0017C93C (ARM)
 *
 * Accelerates post-action BattleAI cooldown decay (+0xE8 when +0xEC is non-zero).
 */
RECOMP_OVERRIDE(0x0017C93C) {
    if (decode_qol_config()->smart_ai) {
        uint32_t self = ctx->r[0];
        if (self != 0u && mem_read8(ctx, self + DECODE_BATTLE_AI_FLAG_OFF) != 0u) {
            float timer = decode_read_f32(ctx, self + DECODE_BATTLE_AI_TIMER_OFF);
            if (isfinite(timer) && timer > 0.0f) {
                decode_write_f32(ctx, self + DECODE_BATTLE_AI_TIMER_OFF, timer * 0.55f);
            }
        }
    }

    TAIL_CALL(RECOMP_ORIGINAL(0x0017C93C));
}

/*
 * 5. AI::BattleSteering::update @ 0x0016FBA0 (ARM)
 *
 * Boosts BattleSteering displacement vector (+0x38, +0x3C) by 1.35x for brisker positioning.
 */
RECOMP_OVERRIDE(0x0016FBA0) {
    if (!decode_qol_config()->smart_ai) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0016FBA0));
    }

    uint32_t self = ctx->r[0];
    ctx->r[15] = 0x0016FBA0u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x0016FBA0));

    if (self != 0u) {
        float dx = decode_read_f32(ctx, self + DECODE_BATTLE_STEER_DX_OFF);
        float dz = decode_read_f32(ctx, self + DECODE_BATTLE_STEER_DZ_OFF);
        if (isfinite(dx) && isfinite(dz) && (dx != 0.0f || dz != 0.0f)) {
            decode_write_f32(ctx, self + DECODE_BATTLE_STEER_DX_OFF, dx * 1.35f);
            decode_write_f32(ctx, self + DECODE_BATTLE_STEER_DZ_OFF, dz * 1.35f);
        }
    }

    RETURN();
}

/*
 * 6. AI::Eval_TimerWait::reset @ 0x0016E0FC (ARM)
 *
 * Halves randomized AI decision wait ticks (+0x08).
 */
RECOMP_OVERRIDE(0x0016E0FC) {
    if (!decode_qol_config()->smart_ai) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0016E0FC));
    }

    uint32_t self = ctx->r[0];
    ctx->r[15] = 0x0016E0FCu;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x0016E0FC));

    if (self != 0u) {
        uint32_t wait_ticks = mem_read32(ctx, self + DECODE_EVAL_TIMER_TICKS_OFF);
        mem_write32(ctx, self + DECODE_EVAL_TIMER_TICKS_OFF, wait_ticks / 2u);
    }

    RETURN();
}

/*
 * 7. Partner::advance_time @ 0x00137B38 (ARM)
 *
 * Invoked from GameClock::advance_time (0x0044BADC) immediately after 0x0014A5C0
 * with r0 = delta_minutes. Scales partner lifespan drain by evolution stage:
 *   Baby I / Baby II / Child (1..3): 0.25x drain (4x lifespan)
 *   Adult (4):                       0.50x drain (2x lifespan)
 *   Perfect (5):                     0.75x drain (1.33x lifespan)
 *   Ultimate (6+):                   1.00x drain (vanilla lifespan)
 */
RECOMP_OVERRIDE(0x00137B38) {
    if (!decode_qol_config()->stage_lifespan) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00137B38));
    }

    uint32_t delta_arg = ctx->r[0];
    uint32_t partner_idx = mem_read32(ctx, DECODE_SAVE_STATE_BASE_VA + DECODE_ACTIVE_PARTNER_IDX_OFF);
    uint32_t roster_slot = mem_read32(ctx, DECODE_ACTIVE_ROSTER_SLOT_VA);
    uint8_t has_partner = mem_read8(ctx, DECODE_SAVE_STATE_BASE_VA + DECODE_HAS_PARTNER_OFF);

    uint32_t partner_va = 0u;
    uint32_t species_id = 0u;
    uint32_t pre_warn = 0u;
    uint32_t pre_death = 0u;
    uint32_t pre_dying = 0u;

    if (has_partner != 0u && partner_idx < 8u && roster_slot < 8u) {
        partner_va = DECODE_SAVE_STATE_BASE_VA + DECODE_PARTNER_ARRAY_OFF + partner_idx * DECODE_PARTNER_STRIDE;
        species_id = mem_read32(
            ctx,
            DECODE_SAVE_STATE_BASE_VA + DECODE_ROSTER_SPECIES_OFF + roster_slot * DECODE_ROSTER_STRIDE
        );
        if (species_id != 0u) {
            pre_warn = mem_read32(ctx, partner_va + DECODE_PARTNER_WARN_LIFE_OFF);
            pre_death = mem_read32(ctx, partner_va + DECODE_PARTNER_DEATH_LIFE_OFF);
            pre_dying = mem_read32(ctx, partner_va + DECODE_PARTNER_DYING_MAIN_OFF);
        }
    }

    ctx->r[15] = 0x00137B38u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x00137B38));

    if (partner_va != 0u && species_id != 0u) {
        uint32_t post_warn = mem_read32(ctx, partner_va + DECODE_PARTNER_WARN_LIFE_OFF);
        uint32_t post_death = mem_read32(ctx, partner_va + DECODE_PARTNER_DEATH_LIFE_OFF);
        uint32_t post_dying = mem_read32(ctx, partner_va + DECODE_PARTNER_DYING_MAIN_OFF);

        uint32_t drain_warn = 0u;
        uint32_t drain_death = 0u;
        uint32_t prior_dying = pre_dying;

        if (pre_warn > post_warn || pre_death > post_death) {
            drain_warn = (pre_warn > post_warn) ? (pre_warn - post_warn) : 0u;
            drain_death = (pre_death > post_death) ? (pre_death - post_death) : 0u;
        } else if (delta_arg > 0u && post_death > 0u) {
            if (g_life_tracked_valid &&
                g_life_partner_idx == partner_idx &&
                g_life_species_id == species_id &&
                g_life_last_death >= post_death &&
                (g_life_last_death - post_death) <= (delta_arg + 240u)) {
                drain_death = g_life_last_death - post_death;
                drain_warn = (g_life_last_warn > post_warn) ? (g_life_last_warn - post_warn) : 0u;
                prior_dying = g_life_last_dying;
            } else if (delta_arg <= 1440u) {
                g_life_rem_warn = 0u;
                g_life_rem_death = 0u;
                drain_death = delta_arg;
                drain_warn = (post_warn > 0u || post_dying == DECODE_DYING_MAIN_INIT_TICKS) ? delta_arg : 0u;
                prior_dying = (post_dying == DECODE_DYING_MAIN_INIT_TICKS) ? 0u : post_dying;
            }
        }

        if (drain_warn > 0u || drain_death > 0u) {
            uint8_t stage = decode_read_partner_stage(ctx, species_id);
            uint32_t drain_quarters = 2u;
            if (stage >= 1u && stage <= 3u) {
                drain_quarters = 1u;
            } else if (stage == 4u) {
                drain_quarters = 2u;
            } else if (stage == 5u) {
                drain_quarters = 3u;
            } else if (stage >= 6u) {
                drain_quarters = 4u;
            }

            uint32_t refund_warn = decode_scale_lifespan_drain(drain_warn, drain_quarters, &g_life_rem_warn);
            uint32_t refund_death = decode_scale_lifespan_drain(drain_death, drain_quarters, &g_life_rem_death);

            uint32_t adj_warn = post_warn + refund_warn;
            uint32_t adj_death = post_death + refund_death;

            if (refund_warn > 0u) {
                mem_write32(ctx, partner_va + DECODE_PARTNER_WARN_LIFE_OFF, adj_warn);
                if (post_warn == 0u && prior_dying == 0u) {
                    mem_write32(ctx, partner_va + DECODE_PARTNER_DYING_MAIN_OFF, 0u);
                    mem_write32(ctx, partner_va + DECODE_PARTNER_DYING_SUB_OFF, 0u);
                    post_dying = 0u;
                }
            }
            if (refund_death > 0u) {
                mem_write32(ctx, partner_va + DECODE_PARTNER_DEATH_LIFE_OFF, adj_death);
            }

            g_life_tracked_valid = 1u;
            g_life_partner_idx = partner_idx;
            g_life_species_id = species_id;
            g_life_last_warn = adj_warn;
            g_life_last_death = adj_death;
            g_life_last_dying = post_dying;
        } else {
            g_life_tracked_valid = 1u;
            g_life_partner_idx = partner_idx;
            g_life_species_id = species_id;
            g_life_last_warn = post_warn;
            g_life_last_death = post_death;
            g_life_last_dying = post_dying;
        }
    }

    RETURN();
}

/*
 * 8. camp::talk::<unnamed>::Message::startPage @ 0x00412894 (ARM)
 *
 * Scales initial per-character dialogue delay (+0x94) by 1/3 ({300..900} -> {100..300}).
 */
RECOMP_OVERRIDE(0x00412894) {
    if (!decode_qol_config()->fast_text) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00412894));
    }

    uint32_t self = ctx->r[0];
    ctx->r[15] = 0x00412894u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x00412894));

    decode_apply_fast_text_speed(ctx, self);
    RETURN();
}

/*
 * 9. camp::talk::<unnamed>::Message::update @ 0x004132A8 (ARM)
 *
 * Scales per-frame reloaded TextSpeedTable delays (+0x94) by 1/3 even when .rodata
 * (0x004B1E10) is mapped read-only by the host runtime.
 */
RECOMP_OVERRIDE(0x004132A8) {
    if (!decode_qol_config()->fast_text) {
        TAIL_CALL(RECOMP_ORIGINAL(0x004132A8));
    }

    uint32_t self = ctx->r[0];
    ctx->r[15] = 0x004132A8u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x004132A8));

    decode_apply_fast_text_speed(ctx, self);
    RETURN();
}
