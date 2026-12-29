/*
 * True Native 60 FPS Unlock & Half-Tick AI Timer Parity for Digimon World Re:Digitize Decode (3DS)
 * Title: P10_EXE | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Runtime environment controls (polled live via Win32 GetEnvironmentVariableA):
 *   - DECODE_VANILLA=1   Master switch: keeps original 30 FPS console pacing (2 VBlanks).
 *   - DECODE_NO_60FPS=1  Disables 60 FPS unlock and preserves original 30 FPS pacing.
 *   - DECODE_FPS=60|30   Target frame rate (60 unlocks 1-VBlank pacing at 1.0x speed;
 *                        30 forces console 2-VBlank pacing; unset leaves guest untouched).
 *
 * Engine timing singleton (verified in P10_EXE @ 0x00105484..0x001055D0 & 0x001084EC..0x001088BC):
 *   0x005369B8 + 0x04 : uint32_t engine_flags         (bit 2 = 0x04 when initialized)
 *   0x005369B8 + 0x08 : uint32_t frame_counter        (monotonic +1 per main-loop frame)
 *   0x005369B8 + 0x0C : uint32_t timing_mode_flags    (bit 0 = 0x01 variable timestep)
 *   0x005369B8 + 0x14 : int32_t  current_target_fps   (30 default, 60 unlocked)
 *   0x005369B8 + 0x18 : int32_t  requested_target_fps (set at 0x001058FC -> 0x001088AC)
 *   0x005369B8 + 0x1C : int32_t  min_vblank_interval  (60 / requested_target_fps: 2 or 1)
 *   0x004EB418        : int32_t  g_FrameTicksInt      (10 at 30 FPS, 5 at 60 FPS; 300 Hz base)
 *   0x004EB41C        : float    g_FrameStepFloat     (2.0f at 30 FPS, 1.0f at 60 FPS)
 *
 * At 60 FPS (g_FrameStepFloat == 1.0f), 97 of 100 readers in P10_EXE scale cleanly at 1.0x speed.
 * The remaining 3 Battle AI timers multiply g_FrameStepFloat by 0.5 and truncate via vcvt.s32.f64:
 *   - 0x0016E6A0 (AI::Action_Wait::update, in decode_overrides.c)
 *   - 0x00170330 (AI::Eval_Timer::evaluate, below)
 *   - 0x001717E0 (AI::Action_MoveTimer::update, below)
 * Using frame_counter parity (0x005369C0 & 1u) restores exact 30 ticks/sec progression.
 */

#ifndef _CRT_SECURE_NO_WARNINGS
#define _CRT_SECURE_NO_WARNINGS
#endif

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#endif

#include <stdlib.h>
#include <string.h>
#include "overrides.h"

#define DECODE_ENGINE_TIMING_VA      0x005369B8u
#define DECODE_ENGINE_FLAGS_OFF      0x04u
#define DECODE_ENGINE_FRAME_CTR_OFF  0x08u
#define DECODE_ENGINE_TIMING_FLG_OFF 0x0Cu
#define DECODE_ENGINE_REQ_FPS_OFF    0x18u
#define DECODE_ENGINE_VBLANK_INT_OFF 0x1Cu
#define DECODE_FRAME_TICKS_INT_VA    0x004EB418u
#define DECODE_FRAME_STEP_FLOAT_VA   0x004EB41Cu
/* The movie manager owns this lock from setup (0x00426834) through shutdown
 * (0x004283D0), including buffering, skip prompts and the last queued frame. */
#define DECODE_MOVIE_LOCK_VA         0x00538250u

static uint32_t decode_fps60_read_env(const char *name, char *buf, uint32_t buf_cap) {
    if (buf == NULL || buf_cap == 0u) {
        return 0u;
    }
#ifdef _WIN32
    DWORD len = GetEnvironmentVariableA(name, buf, (DWORD)buf_cap);
    if (len > 0u && len < (DWORD)buf_cap) {
        return (uint32_t)len;
    }
#endif
    const char *val = getenv(name);
    if (val != NULL && val[0] != '\0') {
        size_t len = strlen(val);
        if (len < (size_t)buf_cap) {
            memcpy(buf, val, len + 1u);
            return (uint32_t)len;
        }
    }
    buf[0] = '\0';
    return 0u;
}

static int decode_fps60_env_truthy(const char *name) {
    char buf[32];
    uint32_t len = decode_fps60_read_env(name, buf, (uint32_t)sizeof(buf));
    if (len == 0u) {
        return 0;
    }
    if (len == 1u && buf[0] == '0') {
        return 0;
    }
    return 1;
}

/*
 * Returns:
 *   60 -> unlock native 60 FPS (1 VBlank interval)
 *   30 -> enforce console 30 FPS (2 VBlank interval)
 *    0 -> leave guest target FPS untouched (vanilla / unset)
 */
static uint32_t decode_fps60_target_live(void) {
    if (decode_fps60_env_truthy("DECODE_VANILLA") || decode_fps60_env_truthy("DECODE_NO_60FPS")) {
        return 30u;
    }
    char buf[32];
    if (decode_fps60_read_env("DECODE_FPS", buf, (uint32_t)sizeof(buf)) == 0u) {
        return 0u;
    }
    if (strcmp(buf, "60") == 0) {
        return 60u;
    }
    if (strcmp(buf, "30") == 0) {
        return 30u;
    }
    return 0u;
}

static ALWAYS_INLINE void decode_fps60_cmp(Context *ctx, uint32_t lhs, uint32_t rhs) {
    uint32_t diff = lhs - rhs;
    ctx->n = (uint8_t)(diff >> 31);
    ctx->z = (uint8_t)(diff == 0u);
    ctx->c = (uint8_t)(lhs >= rhs);
    ctx->v = (uint8_t)(((lhs ^ rhs) & (lhs ^ diff)) >> 31);
}

static ALWAYS_INLINE int decode_fps60_frame_parity(Context *ctx) {
    if (READ_PAGES(ctx)[(DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_FRAME_CTR_OFF) >> 12] == NULL &&
        (ctx->host == NULL || ctx->host->read32 == NULL)) {
        return 0;
    }
    return (int)(mem_read32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_FRAME_CTR_OFF) & 1u);
}

/*
 * 1. SetTargetFrameRate(int fps) @ 0x001088AC (ARM, 5 instructions)
 *
 * Called once during startup at 0x001058FC with r0 = 30. When DECODE_FPS=60 is
 * active, elevates the requested initial rate to 60 so min_vblank_interval starts at 1.
 */
RECOMP_OVERRIDE(0x001088AC) {
    (void)&vfp_vector;
    uint32_t target_fps = decode_fps60_target_live();
    if (target_fps == 60u && (int32_t)ctx->r[0] == 30) {
        ctx->r[0] = 60u;
    }
    TAIL_CALL(RECOMP_ORIGINAL(0x001088AC));
}

/*
 * 2. PresentAndWaitVBlank @ 0x001084EC (ARM)
 *
 * Keeps requested_target_fps (0x005369B8 + 0x18) synchronized with live F3 / Settings
 * toggles and clamps wraparound fallback ticks (0x00108824 -> 10 ticks) back to
 * 1-VBlank values (1.0f / 5 ticks) when running at 60 FPS.
 */
RECOMP_OVERRIDE(0x001084EC) {
    uint32_t target_fps = decode_fps60_target_live();
    /* Keep the decoder on its original two-VBlank schedule. Read the live
     * preference again after teardown, including any changes made during playback. */
    if (target_fps == 60u && mem_read32(ctx, DECODE_MOVIE_LOCK_VA) != 0u) {
        target_fps = 30u;
    }
    if (target_fps == 60u || target_fps == 30u) {
        uint32_t flags = mem_read32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_FLAGS_OFF);
        if ((flags & 4u) != 0u) {
            uint32_t req = mem_read32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_REQ_FPS_OFF);
            if (req != target_fps) {
                mem_write32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_REQ_FPS_OFF, target_fps);
            }
        }
    }

    ctx->r[15] = 0x001084ECu;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x001084EC));

    if (target_fps == 60u) {
        uint32_t interval = mem_read32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_VBLANK_INT_OFF);
        uint32_t mode = mem_read32(ctx, DECODE_ENGINE_TIMING_VA + DECODE_ENGINE_TIMING_FLG_OFF);
        if (interval == 1u && (mode & 1u) != 0u) {
            int32_t ticks = (int32_t)mem_read32(ctx, DECODE_FRAME_TICKS_INT_VA);
            if (ticks >= 10) {
                mem_write32(ctx, DECODE_FRAME_STEP_FLOAT_VA, 0x3F800000u); /* 1.0f */
                mem_write32(ctx, DECODE_FRAME_TICKS_INT_VA, 5u);
            }
        }
    }

    RETURN();
}

/*
 * 3. AI::Eval_Timer::evaluate @ 0x00170330 (ARM + VFPv2, 15 instructions)
 *
 * Original computes:
 *   elapsed = (int32_t)((double)elapsed + (double)g_FrameStepFloat * 0.5);
 *   return (limit > elapsed) ? 1 : 0;
 * Under DECODE_FPS=60 with 0.0f < step < 1.5f, advances elapsed using frame parity
 * so the evaluator ticks 30 times per second instead of stalling at +0 per frame.
 */
RECOMP_OVERRIDE(0x00170330) {
    uint32_t self = ctx->r[0];
    uint32_t step_ptr = mem_read32(ctx, 0x00170370u); /* literal pool -> 0x004EB41C */
    uint32_t step_bits = mem_read32(ctx, step_ptr);
    float step_f = vfp_from_s(step_bits);

    uint32_t elapsed_raw = mem_read32(ctx, self + 0x0Cu);
    uint32_t elapsed;
    uint32_t target_fps = decode_fps60_target_live();

    if (target_fps == 60u && step_f > 0.0f && step_f < 1.5f) {
        int32_t inc = decode_fps60_frame_parity(ctx);
        elapsed = (uint32_t)((int32_t)elapsed_raw + inc);
        ctx->vfp[0] = elapsed;
    } else {
        /* Bit-exact ARM11 VFPv2 path matching 0x00170330..0x00170350. */
        ctx->vfp[0] = elapsed_raw;
        ctx->vfp[2] = mem_read32(ctx, 0x00170378u); /* 0x00000000 */
        ctx->vfp[3] = mem_read32(ctx, 0x0017037Cu); /* 0x3FE00000 -> 0.5 */
        ctx->vfp[1] = step_bits;

        vfp_set_d(ctx, 2, (double)vfp_s(ctx, 1));
        vfp_set_d(ctx, 0, (double)(int32_t)ctx->vfp[0]);
        vfp_set_d(ctx, 0, vfp_apply_d(0, vfp_d(ctx, 2), vfp_d(ctx, 1), vfp_d(ctx, 0)));

        elapsed = vfp_to_s32(vfp_d(ctx, 0));
        ctx->vfp[0] = elapsed;
    }

    mem_write32(ctx, self + 0x0Cu, elapsed);
    uint32_t limit = mem_read32(ctx, self + 0x08u);
    decode_fps60_cmp(ctx, limit, elapsed);

    ctx->r[0] = C_GT ? 1u : 0u;
    ctx->r[1] = elapsed;
    RETURN_TO(ctx->r[14]);
}

/*
 * 4. AI::Action_MoveTimer::update @ 0x001717E0 (ARM + VFPv2)
 *
 * Pre-steps elapsed (+0x24) by +1 on odd 60 FPS frames when 0.0f < g_FrameStepFloat < 1.5f
 * so the original body's (double)elapsed + (double)step * 0.5 truncates cleanly to
 * elapsed + 1 and triggers the completion virtual call [vptr + 0x5C] at 1.0x speed.
 */
RECOMP_OVERRIDE(0x001717E0) {
    uint32_t target_fps = decode_fps60_target_live();
    if (target_fps == 60u && ctx->r[0] != 0u) {
        float step_f = vfp_from_s(mem_read32(ctx, DECODE_FRAME_STEP_FLOAT_VA));
        if (step_f > 0.0f && step_f < 1.5f && decode_fps60_frame_parity(ctx) != 0) {
            int32_t cur = (int32_t)mem_read32(ctx, ctx->r[0] + 0x24u);
            if (cur >= 0) {
                mem_write32(ctx, ctx->r[0] + 0x24u, (uint32_t)(cur + 1));
            }
        }
    }
    TAIL_CALL(RECOMP_ORIGINAL(0x001717E0));
}
