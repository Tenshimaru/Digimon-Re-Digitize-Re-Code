/*
 * Hand-decompiled native C overrides for Digimon World Re:Digitize Decode (3DS)
 * Title: P10_EXE | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Build usage:
 *   .\scripts\build_recomp.ps1
 *
 * Optional compile-time QoL mod (disabled by default; default build is 100% 1:1 faithful):
 *   -DDECODE_MOD_FAST_TEXT  Optional 3x dialogue text speed scaling
 *                           (TextSpeedTable @ 0x004B1E10: {300,450,600,750,900} -> {100,150,200,250,300}).
 *   Note: keep -ffp-contract=off when compiling manually so VFPv2 multiply-accumulate
 *   rounding matches the 3DS ARM11 MPCore hardware.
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

static int decode_wait_is_60fps_live(void) {
    char buf[32];
#ifdef _WIN32
    DWORD len = GetEnvironmentVariableA("DECODE_VANILLA", buf, (DWORD)sizeof(buf));
    if (len > 0u && len < (DWORD)sizeof(buf) && !(len == 1u && buf[0] == '0')) {
        return 0;
    }
    len = GetEnvironmentVariableA("DECODE_NO_60FPS", buf, (DWORD)sizeof(buf));
    if (len > 0u && len < (DWORD)sizeof(buf) && !(len == 1u && buf[0] == '0')) {
        return 0;
    }
    len = GetEnvironmentVariableA("DECODE_FPS", buf, (DWORD)sizeof(buf));
    if (len > 0u && len < (DWORD)sizeof(buf)) {
        return strcmp(buf, "60") == 0;
    }
#endif
    const char *van = getenv("DECODE_VANILLA");
    if (van != NULL && van[0] != '\0' && strcmp(van, "0") != 0) {
        return 0;
    }
    const char *no60 = getenv("DECODE_NO_60FPS");
    if (no60 != NULL && no60[0] != '\0' && strcmp(no60, "0") != 0) {
        return 0;
    }
    const char *fps = getenv("DECODE_FPS");
    return fps != NULL && strcmp(fps, "60") == 0;
}

/* Update ARM APSR NZCV flags identically to `CMP lhs, rhs` (`lhs - rhs`). */
static ALWAYS_INLINE void decode_arm_cmp(Context *ctx, uint32_t lhs, uint32_t rhs) {
    uint32_t diff = lhs - rhs;
    ctx->n = (uint8_t)(diff >> 31);
    ctx->z = (uint8_t)(diff == 0u);
    ctx->c = (uint8_t)(lhs >= rhs);
    ctx->v = (uint8_t)(((lhs ^ rhs) & (lhs ^ diff)) >> 31);
}

/*
 * 1. GlobalKeepReadHandler::onLoadComplete @ 0x001384B4 (ARM, 10 instructions)
 *
 * Subsystem: Keep / Resident Archive Loader ("Keep/GlobalKeepData.res", "Keep/GlobalKeepReadOnly.res")
 * Virtual callback (slot 1 of internal GlobalKeepReadHandler vtable @ 0x004CD900) invoked when an
 * asynchronous Keep archive finishes loading. Stores the loaded resource handle (`r1`) into
 * `g_GlobalKeepTable[this->slot_index].handle` (`0x004E7D00 + slot_index * 20 + 0x10`), which is
 * subsequently queried by `GetGlobalKeepEntryHandle` (`0x00321388`) and `GetDigimonSpeciesData` (`0x0030ABEC`).
 */
RECOMP_OVERRIDE(0x001384B4) {
    (void)&vfp_vector;
    uint32_t sp_orig = ctx->r[13];
    uint32_t sp_frame = sp_orig - 16u;

    /* push {r4, r5, r6, lr} */
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[5]);
    mem_write32(ctx, sp_frame + 8u, ctx->r[6]);
    mem_write32(ctx, sp_frame + 12u, ctx->r[14]);

    uint32_t self = ctx->r[0];
    uint32_t handle = ctx->r[1];

    uint32_t slot_index = mem_read32(ctx, self + 0x10u);
    uint32_t table_base = mem_read32(ctx, 0x001384DCu); /* literal pool -> 0x004E7D00 */
    uint32_t entry_addr = table_base + (slot_index + (slot_index << 2)) * 4u;

    mem_write32(ctx, entry_addr + 0x10u, handle);

    ctx->r[0] = entry_addr;
    ctx->r[1] = table_base;

    /* pop {r4, r5, r6, pc} */
    ctx->r[4] = mem_read32(ctx, sp_frame + 0u);
    ctx->r[5] = mem_read32(ctx, sp_frame + 4u);
    ctx->r[6] = mem_read32(ctx, sp_frame + 8u);
    uint32_t ret_addr = mem_read32(ctx, sp_frame + 12u);
    ctx->r[13] = sp_orig;
    RETURN_TO(ret_addr);
}

/*
 * 2. tc::cmd::ICommand::~ICommand (D1 complete-object destructor) @ 0x00313BFC (ARM, 23 instructions)
 *
 * Subsystem: Tri-Crescendo Engine Command Graph (`tc::cmd::ICommand`, _ZTI @ 0x004C80D4, vptr @ 0x004D209C slot 0)
 * Resets `this->vptr` to `tc::cmd::ICommand`'s vtable (`0x004D209C`) and unlinks `this` from its
 * owning `tc::cmd::helper::CommandGroup` / `CommandQueue` intrusive doubly-linked list
 * (`prev` @ +0x08, `next` @ +0x0C, `owner_list` @ +0x10; `owner_list->tail` @ +0x18, `owner_list->head` @ +0x1C).
 */
RECOMP_OVERRIDE(0x00313BFC) {
    uint32_t self = ctx->r[0];
    uint32_t vptr = mem_read32(ctx, 0x00313C58u); /* literal pool -> 0x004D209C */
    mem_write32(ctx, self, vptr);

    uint32_t r1 = mem_read32(ctx, self + 0x10u); /* owner_list */
    uint32_t r2 = ctx->r[2];
    decode_arm_cmp(ctx, r1, 0u);

    if (C_NE) {
        r2 = mem_read32(ctx, self + 0x08u); /* prev */
        decode_arm_cmp(ctx, r2, 0u);
        if (C_NE) {
            r1 = mem_read32(ctx, self + 0x0Cu); /* next */
            mem_write32(ctx, r2 + 0x0Cu, r1);   /* prev->next = next */
        } else {
            r2 = mem_read32(ctx, self + 0x0Cu); /* next */
            mem_write32(ctx, r1 + 0x1Cu, r2);   /* owner_list->head = next */
        }

        r1 = mem_read32(ctx, self + 0x0Cu); /* next */
        decode_arm_cmp(ctx, r1, 0u);
        if (C_NE) {
            r2 = mem_read32(ctx, self + 0x08u); /* prev */
            mem_write32(ctx, r1 + 0x08u, r2);   /* next->prev = prev */
        } else {
            r2 = mem_read32(ctx, self + 0x10u); /* owner_list */
            r1 = mem_read32(ctx, self + 0x08u); /* prev */
            mem_write32(ctx, r2 + 0x18u, r1);   /* owner_list->tail = prev */
        }

        r1 = 0u;
        mem_write32(ctx, self + 0x10u, 0u);
        mem_write32(ctx, self + 0x08u, 0u);
        mem_write32(ctx, self + 0x0Cu, 0u);
    }

    ctx->r[1] = r1;
    ctx->r[2] = r2;
    RETURN_TO(ctx->r[14]);
}

/*
 * 3. AI::Action_Wait::update @ 0x0016E6A0 (ARM + VFPv2, 18 instructions)
 *
 * Subsystem: Battle AI Action State Machine (`AI::Action_Wait`, vptr @ 0x004CE188 slot 4;
 *            3DS counterpart of PSP release NPJH-50588 0x08841D8C)
 * Marks `this->status = 2` (RUNNING), accumulates `0.5 * (*g_FrameStepFloat)` into the signed
 * integer tick counter `this->elapsed` (`+0x24`) using VFPv2 double-precision `vmla.f64` and
 * `vcvt.s32.f64` truncation, transitions `this->status` (`+0x08`) to `1` (COMPLETED) once
 * `elapsed > duration` (`+0x20`), and returns `this->status` in `r0`.
 */
RECOMP_OVERRIDE(0x0016E6A0) {
    uint32_t self = ctx->r[0];

    mem_write32(ctx, self + 0x08u, 2u);
    uint32_t step_ptr = mem_read32(ctx, 0x0016E6F0u); /* literal pool -> 0x004EB41C */

    uint32_t step_bits = mem_read32(ctx, step_ptr);
    float step_f = vfp_from_s(step_bits);
    uint32_t elapsed_raw = mem_read32(ctx, self + 0x24u);
    uint32_t elapsed;

    if (decode_wait_is_60fps_live() && step_f > 0.0f && step_f < 1.5f) {
        /* Keep Battle AI wait timer at 30 ticks/sec when 60 FPS halves g_FrameStepFloat to 1.0f. */
        int32_t inc = 0;
        if (READ_PAGES(ctx)[0x005369C0u >> 12] != NULL ||
            (ctx->host != NULL && ctx->host->read32 != NULL)) {
            inc = (int32_t)(mem_read32(ctx, 0x005369C0u) & 1u);
        }
        elapsed = (uint32_t)((int32_t)elapsed_raw + inc);
        ctx->vfp[0] = elapsed;
    } else {
        /* vldr s0, [r0, #0x24]; vldr d1, [0x0016e6e8]; vldr s1, [r1] */
        ctx->vfp[0] = elapsed_raw;
        ctx->vfp[2] = mem_read32(ctx, 0x0016E6E8u); /* 0x00000000 */
        ctx->vfp[3] = mem_read32(ctx, 0x0016E6ECu); /* 0x3FE00000 -> 0.5 */
        ctx->vfp[1] = step_bits;

        /* vcvt.f64.f32 d2, s1; vcvt.f64.s32 d0, s0; vmla.f64 d0, d2, d1 */
        vfp_set_d(ctx, 2, (double)vfp_s(ctx, 1));
        vfp_set_d(ctx, 0, (double)(int32_t)ctx->vfp[0]);
        vfp_set_d(ctx, 0, vfp_apply_d(0, vfp_d(ctx, 2), vfp_d(ctx, 1), vfp_d(ctx, 0)));

        /* vcvt.s32.f64 s0, d0; vmov r1, s0; str r1, [r0, #0x24] */
        elapsed = vfp_to_s32(vfp_d(ctx, 0));
        ctx->vfp[0] = elapsed;
    }
    mem_write32(ctx, self + 0x24u, elapsed);

    uint32_t duration = mem_read32(ctx, self + 0x20u);
    decode_arm_cmp(ctx, elapsed, duration);

    uint32_t r1 = elapsed;
    if (C_GT) {
        r1 = 1u;
        mem_write32(ctx, self + 0x08u, 1u);
    }

    ctx->r[0] = mem_read32(ctx, self + 0x08u);
    ctx->r[1] = r1;
    ctx->r[2] = duration;
    RETURN_TO(ctx->r[14]);
}

/*
 * 4. camp::talk::<unnamed>::Message::statePreRevealWait @ 0x00413650 (ARM, 11 instructions)
 *
 * Subsystem: Dialogue / Message Window PMF State Machine (`Camp_Talk`, PMF table @ 0x004B1DE4,
 *            adjacent to `TextSpeedTable` `{300, 450, 600, 750, 900}` @ 0x004B1E10)
 * Increments `this->state_ticks` (`+0x6C`) until it reaches 3 frames, then resets `state_ticks = 0`
 * and installs `&Message::stateRevealChars` (`{0x004116D0, 0}` from `0x004B1DF8`) into `this->state_pfn`
 * (`+0x64..+0x68`), where `this->char_delay` (`+0x94`, initialized from `TextSpeedTable[g_TextSpeedIdx]`
 * at `0x004B1E10` / `0x004FD410`) paces character rendering.
 */
RECOMP_OVERRIDE(0x00413650) {
    uint32_t self = ctx->r[0];
    uint32_t ticks = mem_read32(ctx, self + 0x6Cu) + 1u;

#ifdef DECODE_MOD_FAST_TEXT
    /* Advance immediately on frame 1 and apply 3x TextSpeedTable scaling. */
    decode_arm_cmp(ctx, ticks, 1u);
#else
    decode_arm_cmp(ctx, ticks, 3u);
#endif
    mem_write32(ctx, self + 0x6Cu, ticks);

    if (!C_LT) {
        uint32_t pmf_table = mem_read32(ctx, 0x0041367Cu); /* literal pool -> 0x004B1DE4 */
        uint32_t pfn_lo = mem_read32(ctx, pmf_table + 0x14u); /* 0x004116D0 */
        uint32_t pfn_hi = mem_read32(ctx, pmf_table + 0x18u); /* 0x00000000 */

        mem_write32(ctx, self + 0x6Cu, 0u);
        mem_write32(ctx, self + 0x64u, pfn_lo);
        mem_write32(ctx, self + 0x68u, pfn_hi);

        ctx->r[1] = 0u;
        ctx->r[2] = pfn_lo;
        ctx->r[3] = pfn_hi;

#ifdef DECODE_MOD_FAST_TEXT
        /*
         * TextSpeedTable sits at 0x004B1E10 ({300, 450, 600, 750, 900}), indexed by
         * SaveState.text_speed_index at 0x004FD410. Scale initial char_delay (+0x94) by 1/3
         * ({100, 150, 200, 250, 300}), and patch the table in-place if the host maps .rodata RW.
         */
        static const uint32_t kExpectedSpeeds[5] = {300u, 450u, 600u, 750u, 900u};
        static const uint32_t kFastSpeeds[5] = {100u, 150u, 200u, 250u, 300u};
        uint8_t *ro_page = WRITE_PAGES(ctx)[0x004B1E10u >> 12];
        if (ro_page != 0 && mem_read32(ctx, 0x004B1E10u) == kExpectedSpeeds[0]) {
            for (uint32_t i = 0u; i < 5u; ++i) {
                if (mem_read32(ctx, 0x004B1E10u + i * 4u) == kExpectedSpeeds[i]) {
                    mem_write32(ctx, 0x004B1E10u + i * 4u, kFastSpeeds[i]);
                }
            }
        }
        uint32_t speed_idx = mem_read32(ctx, 0x004FD410u);
        if (speed_idx < 5u) {
            mem_write32(ctx, self + 0x94u, kFastSpeeds[speed_idx]);
        }
#endif
    } else {
        ctx->r[1] = ticks;
    }

    RETURN_TO(ctx->r[14]);
}
