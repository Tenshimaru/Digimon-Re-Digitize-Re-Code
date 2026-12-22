/*
 * Systematic .cpp Translation Unit Decompilation: UI Scene Objects and Flow Sequences
 * Title: P10_EXE (Digimon World Re:Digitize Decode, 3DS) | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Scope (12 instruction-verified ARMv6K + VFPv2 functions across 4 translation units):
 *   TU 1: Camp_DigimemoryModelObject.cpp (tu_hash 8e6f5946, 2/2 = 100% of own virtual methods)
 *     1. 0x003D5D14  camp::obj::(anonymous namespace)::_Model::update      (42 insns, vptr 0x004A9FE8 slot 2)
 *     2. 0x003D5DDC  camp::obj::(anonymous namespace)::_Model::~_Model[D0] ( 4 insns, vptr 0x004A9FE8 slot 1)
 *   TU 2: Camp_HexRiseObject.cpp (tu_hash 941d0225, 5/5 = 100% of own virtual & subvtable methods)
 *     3. 0x0035CB70  camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_04 (24 insns, vptr 0x004AC4BC slot 4)
 *     4. 0x0035CBE4  camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_06 ( 5 insns, vptr 0x004AC4BC slot 6)
 *     5. 0x0035CC78  camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_02 (22 insns, vptr 0x004AC4BC slot 2)
 *     6. 0x00391740  camp::obj::(anonymous namespace)::Bullet::update           (71 insns, vptr 0x004AC480 slot 2)
 *     7. 0x00391870  camp::obj::(anonymous namespace)::Bullet::~Bullet [D0]     ( 4 insns, vptr 0x004AC480 slot 1)
 *   TU 3: Camp_Fade.cpp (tu_hash e70e5185, InSprite & OutSprite VFPv2 fade controllers)
 *     8. 0x0040D5F8  camp::fade::(anonymous namespace)::InSprite::update   (23 insns, vptr 0x004A303C slot 2)
 *     9. 0x0040D694  camp::fade::(anonymous namespace)::OutSprite::update  (23 insns, vptr 0x004A3090 slot 2)
 *   TU 4: P10_EXE::Flow Sequence Controllers (RestartSeq, GameClearSeq, TitleSeq)
 *    10. 0x00431FFC  P10_EXE::Flow::RestartSeq::SelectObject::vfn_08       ( 4 insns, vptr 0x004D6F10 slot 8)
 *    11. 0x00434A38  P10_EXE::Flow::GameClearSeq::SelectObject::vfn_08     ( 4 insns, vptr 0x004D723C slot 8)
 *    12. 0x0043D438  P10_EXE::Flow::TitleSeq::ControlObject::vfn_06        (11 insns, vptr 0x004D7A50 slot 6)
 *
 * Note: Compile with `-ffp-contract=off` so VFPv2 single-precision rounding matches 3DS ARM11 MPCore.
 */

#include "overrides.h"

/* Update ARM APSR NZCV flags identically to `CMP lhs, rhs` (`lhs - rhs`). */
static ALWAYS_INLINE void tu_arm_cmp(Context *ctx, uint32_t lhs, uint32_t rhs) {
    uint32_t diff = lhs - rhs;
    ctx->n = (uint8_t)(diff >> 31);
    ctx->z = (uint8_t)(diff == 0u);
    ctx->c = (uint8_t)(lhs >= rhs);
    ctx->v = (uint8_t)(((lhs ^ rhs) & (lhs ^ diff)) >> 31);
}

/* Execute `vcmpe.f32 sA, sB` followed by `vmrs APSR_nzcv, fpscr`. */
static ALWAYS_INLINE void tu_vcmpe_f32_vmrs(Context *ctx, int reg_a, int reg_b) {
    vfp_compare(ctx, (double)vfp_s(ctx, reg_a), (double)vfp_s(ctx, reg_b));
    uint32_t fpscr = FPSCR(ctx);
    ctx->n = (uint8_t)((fpscr >> 31) & 1u);
    ctx->z = (uint8_t)((fpscr >> 30) & 1u);
    ctx->c = (uint8_t)((fpscr >> 29) & 1u);
    ctx->v = (uint8_t)((fpscr >> 28) & 1u);
}

/* Dispatch a guest tail-call or sub-call target via `recomp_call`. */
static ALWAYS_INLINE uint32_t tu_tail_call(Context *ctx, uint32_t target_va) {
    ctx->thumb = (uint8_t)(target_va & 1u);
    ctx->r[15] = target_va & (ctx->thumb ? ~1u : ~3u);
    return recomp_call(ctx);
}

/* ============================================================================
 * Translation Unit 1: Camp_DigimemoryModelObject.cpp (tu_hash: 8e6f5946)
 * Anonymous RTTI class: camp::obj::(anonymous namespace)::_Model (_ZTI @ 0x004A9F84)
 * Primary vtable: 0x004A9FE0 (address point 0x004A9FE8)
 * Own virtual method span: 0x003D5D14..0x003D5DEC (2/2 methods = 100% TU coverage)
 *
 * Reconstructed Struct Layout (`_Model`, inherits ModelObject):
 *   +0x080: float    pos_x, pos_y, pos_z;   // world translation vector
 *   +0x0A0: float    rot_x, rot_y, rot_z;   // Euler rotation radians (+0xA4 == rot_y)
 *   +0x0B0: float    scale_x, scale_y, scale_z; // uniform 3D model scale
 *   +0x374: float    base_scale;            // per-Digimemory model base scale factor
 * ============================================================================ */

/*
 * 1. camp::obj::(anonymous namespace)::_Model::update @ 0x003D5D14 (ARM + VFPv2, 42 instructions)
 *    Source: Camp_DigimemoryModelObject.cpp | vtable 0x004A9FE8 slot 2
 *    Computes `rot_y` (converting degrees to radians via `0.017453292f`), `pos_{x,y,z}`, and uniform
 *    `scale_{x,y,z}` from either live viewer globals (`0x004E8128..0x004E8134` when `*0x004E80F8 != 0`)
 *    or static preset struct `0x004E9018`, then tail-calls base `ModelObject::update` (`0x002952F8`).
 */
RECOMP_OVERRIDE(0x003D5D14) {
    uint32_t self = ctx->r[0];
    uint32_t mode_ptr = mem_read32(ctx, 0x003D5DC4u); /* 0x004E80F8 */
    ctx->vfp[1] = mem_read32(ctx, 0x003D5DBCu);       /* 0x3C8EFA35 (pi / 180.0f) */
    ctx->vfp[0] = mem_read32(ctx, 0x003D5DC0u);       /* 0.0f */

    uint32_t mode = mem_read8(ctx, mode_ptr);
    tu_arm_cmp(ctx, mode, 0u);

    if (C_NE) {
        uint32_t yaw_deg_ptr = mem_read32(ctx, 0x003D5DC8u); /* 0x004E8130 */
        ctx->vfp[2] = mem_read32(ctx, yaw_deg_ptr);
        uint32_t pos_y_ptr = mem_read32(ctx, 0x003D5DCCu);   /* 0x004E8128 */

        vfp_set_s(ctx, 1, vfp_apply_s(4, vfp_s(ctx, 2), vfp_s(ctx, 1), 0.0f));
        mem_write32(ctx, self + 0xA4u, ctx->vfp[1]);

        uint32_t pos_y = mem_read32(ctx, pos_y_ptr);
        uint32_t pos_z_ptr = mem_read32(ctx, 0x003D5DD0u);   /* 0x004E812C */
        uint32_t pos_z = mem_read32(ctx, pos_z_ptr);

        mem_write32(ctx, self + 0x80u, ctx->vfp[0]);
        mem_write32(ctx, self + 0x84u, pos_y);
        mem_write32(ctx, self + 0x88u, pos_z);

        uint32_t scale_mul_ptr = mem_read32(ctx, 0x003D5DD4u); /* 0x004E8134 */
        ctx->vfp[0] = mem_read32(ctx, self + 0x374u);
        ctx->vfp[1] = mem_read32(ctx, scale_mul_ptr);
        vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));

        mem_write32(ctx, self + 0xB8u, ctx->vfp[0]);
        mem_write32(ctx, self + 0xB4u, ctx->vfp[0]);
        mem_write32(ctx, self + 0xB0u, ctx->vfp[0]);

        ctx->r[1] = scale_mul_ptr;
        ctx->r[2] = pos_y;
        ctx->r[3] = pos_z;
    } else {
        uint32_t preset = mem_read32(ctx, 0x003D5DD8u); /* 0x004E9018 */
        uint32_t pos_base = self + 0x80u;

        ctx->vfp[2] = mem_read32(ctx, preset + 0x0Cu);
        vfp_set_s(ctx, 1, vfp_apply_s(4, vfp_s(ctx, 2), vfp_s(ctx, 1), 0.0f));
        mem_write32(ctx, self + 0xA4u, ctx->vfp[1]);

        uint32_t pos_z = mem_read32(ctx, preset + 0x08u);
        ctx->vfp[1] = mem_read32(ctx, preset + 0x04u);
        mem_write32(ctx, pos_base + 0x00u, ctx->vfp[0]);
        mem_write32(ctx, pos_base + 0x04u, ctx->vfp[1]);
        mem_write32(ctx, self + 0x88u, pos_z);

        ctx->vfp[1] = mem_read32(ctx, preset + 0x10u);
        ctx->vfp[0] = mem_read32(ctx, self + 0x374u);
        vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));

        mem_write32(ctx, self + 0xB8u, ctx->vfp[0]);
        mem_write32(ctx, self + 0xB4u, ctx->vfp[0]);
        mem_write32(ctx, self + 0xB0u, ctx->vfp[0]);

        ctx->r[1] = pos_base;
        ctx->r[2] = pos_z;
        ctx->r[3] = preset;
    }

    return tu_tail_call(ctx, 0x002952F8u);
}

/*
 * 2. camp::obj::(anonymous namespace)::_Model::~_Model (D0) @ 0x003D5DDC (ARM, 4 instructions)
 *    Source: Camp_DigimemoryModelObject.cpp | vtable 0x004A9FE8 slot 1
 *    Calls base `ModelObject::~ModelObject` (`0x003173B0`) and tail-calls `operator delete` (`0x0032F570`).
 */
RECOMP_OVERRIDE(0x003D5DDC) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[14] = 0x003D5DE4u;
    uint32_t ret_va = tu_tail_call(ctx, 0x003173B0u);
    if (UNLIKELY(ret_va != 0x003D5DE4u)) {
        return ret_va;
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[14] = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    return tu_tail_call(ctx, 0x0032F570u);
}

/* ============================================================================
 * Translation Unit 2: Camp_HexRiseObject.cpp (tu_hash: 941d0225)
 * Anonymous RTTI class: camp::obj::(anonymous namespace)::Bullet (_ZTI @ 0x004AC428)
 * Primary vtable: 0x004AC478 (ap 0x004AC480) | Secondary vtable (-0xCC): 0x004AC4B4 (ap 0x004AC4BC)
 * Own virtual method span: 0x0035CB70..0x00391880 (5/5 methods = 100% TU coverage)
 *
 * Reconstructed Struct Layout (`Bullet`):
 *   +0x080: float    world_pos[3];          // synced from local_pos (+0x378)
 *   +0x0A0: float    world_rot[3];          // synced from euler_rot (+0x388)
 *   +0x0B0: float    world_scale[3];        // synced uniform scale from +0x384
 *   +0x0CC: void    *subvt_mCC;             // secondary vtable subobject (`this_sub` in 0x0035CB70..CC78)
 *   +0x1AC: uint32_t state_pmf[2];          // `this_sub + 0xE0`: 8-byte C++ PMF descriptor
 *   +0x1B4: int32_t  state_step;            // `this_sub + 0xE8`: 5-frame interpolation counter
 *   +0x378: float    local_pos[3];          // +0x378..+0x380 (Note: +0x37C shared/elapsed in Bullet layout)
 *   +0x37C: float    elapsed_ticks;         // accumulated by +3.0f/frame up to 120.0f (`0x42F00000`)
 *   +0x384: float    uniform_scale;         // copied into +0xB0, +0xB4, +0xB8
 *   +0x388: float    euler_rot[3];          // +0x388, +0x38C, +0x390 wrapped to [0.0f, 2*pi)
 *   +0x394: float    angular_vel[3];        // +0x394, +0x398, +0x39C added per frame
 * ============================================================================ */

/*
 * 3. camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_04 @ 0x0035CB70 (ARM + VFPv2, 24 insns, leaf)
 *    Source: Camp_HexRiseObject.cpp | secondary vtable 0x004AC4BC (`offset_to_top = -204`) slot 4
 *    5-frame enter ramp: writes `{alpha = (5 - step) * 0.2f, offset = (1.0f - alpha) * 50.0f}` to
 *    `0x004E9428`, increments `step` (`this_sub + 0xE8`), and on frame 5 installs PMF `0x004AC4DC`
 *    at `this_sub + 0xE0`.
 */
RECOMP_OVERRIDE(0x0035CB70) {
    uint32_t self = ctx->r[0];
    uint32_t step = mem_read32(ctx, self + 0xE8u);
    ctx->vfp[3] = mem_read32(ctx, 0x0035CBD0u); /* 0.2f */
    ctx->vfp[1] = mem_read32(ctx, 0x0035CBD4u); /* 1.0f */

    uint32_t rem = 5u - step;
    ctx->vfp[0] = rem;
    uint32_t out_pair = mem_read32(ctx, 0x0035CBDCu); /* 0x004E9428 */
    ctx->vfp[2] = mem_read32(ctx, 0x0035CBD8u);       /* 50.0f */

    uint32_t next_step = step + 1u;
    tu_arm_cmp(ctx, next_step, 5u);

    vfp_set_s(ctx, 0, (float)(int32_t)ctx->vfp[0]);
    vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 3), 0.0f));
    mem_write32(ctx, out_pair + 0x00u, ctx->vfp[0]);

    vfp_set_s(ctx, 1, vfp_apply_s(7, vfp_s(ctx, 1), vfp_s(ctx, 0), 0.0f));
    vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 1), vfp_s(ctx, 2), 0.0f));
    mem_write32(ctx, out_pair + 0x04u, ctx->vfp[0]);

    mem_write32(ctx, self + 0xE8u, next_step);
    ctx->r[3] = rem;

    if (!C_LT) {
        uint32_t pmf_src = mem_read32(ctx, 0x0035CBE0u); /* 0x004AC4DC */
        mem_write32(ctx, self + 0xE8u, 0u);
        uint32_t pmf_dst = self + 0xE0u;
        uint32_t pfn_lo = mem_read32(ctx, pmf_src + 0x00u);
        uint32_t pfn_hi = mem_read32(ctx, pmf_src + 0x04u);
        mem_write32(ctx, pmf_dst + 0x00u, pfn_lo);
        mem_write32(ctx, pmf_dst + 0x04u, pfn_hi);
        ctx->r[0] = pmf_dst;
        ctx->r[1] = pfn_lo;
        ctx->r[2] = pfn_hi;
    } else {
        ctx->r[1] = out_pair;
        ctx->r[2] = next_step;
    }

    RETURN_TO(ctx->r[14]);
}

/*
 * 4. camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_06 @ 0x0035CBE4 (ARM + VFPv2, 5 insns, leaf)
 *    Source: Camp_HexRiseObject.cpp | secondary vtable 0x004AC4BC (`offset_to_top = -204`) slot 6
 *    Steady-state hold: writes `{1.0f, 0.0f}` directly to `0x004E9428`.
 */
RECOMP_OVERRIDE(0x0035CBE4) {
    uint32_t out_pair = mem_read32(ctx, 0x0035CBFCu); /* 0x004E9428 */
    ctx->vfp[0] = mem_read32(ctx, 0x0035CBF8u);       /* 1.0f */
    ctx->vfp[1] = mem_read32(ctx, 0x0035CC00u);       /* 0.0f */
    mem_write32(ctx, out_pair + 0x00u, ctx->vfp[0]);
    mem_write32(ctx, out_pair + 0x04u, ctx->vfp[1]);
    ctx->r[0] = out_pair;
    RETURN_TO(ctx->r[14]);
}

/*
 * 5. camp::obj::(anonymous namespace)::Bullet::subvt_mCC_vfn_02 @ 0x0035CC78 (ARM + VFPv2, 22 insns, leaf)
 *    Source: Camp_HexRiseObject.cpp | secondary vtable 0x004AC4BC (`offset_to_top = -204`) slot 2
 *    5-frame exit ramp: writes `{alpha = step * 0.2f, offset = (1.0f - alpha) * 50.0f}` to
 *    `0x004E9428`, increments `step` (`this_sub + 0xE8`), and on frame 5 installs PMF `0x004AC4D4`.
 */
RECOMP_OVERRIDE(0x0035CC78) {
    uint32_t self = ctx->r[0];
    uint32_t step = mem_read32(ctx, self + 0xE8u);
    ctx->vfp[2] = mem_read32(ctx, 0x0035CCD0u); /* 0.2f */
    ctx->vfp[1] = mem_read32(ctx, 0x0035CCD4u); /* 1.0f */
    ctx->vfp[0] = step;

    uint32_t next_step = step + 1u;
    uint32_t out_pair = mem_read32(ctx, 0x0035CCDCu); /* 0x004E9428 */
    tu_arm_cmp(ctx, next_step, 5u);

    vfp_set_s(ctx, 0, (float)(int32_t)ctx->vfp[0]);
    vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 2), 0.0f));
    ctx->vfp[2] = mem_read32(ctx, 0x0035CCD8u); /* 50.0f */
    vfp_set_s(ctx, 1, vfp_apply_s(7, vfp_s(ctx, 1), vfp_s(ctx, 0), 0.0f));
    vfp_set_s(ctx, 1, vfp_apply_s(4, vfp_s(ctx, 1), vfp_s(ctx, 2), 0.0f));

    mem_write32(ctx, out_pair + 0x00u, ctx->vfp[0]);
    mem_write32(ctx, out_pair + 0x04u, ctx->vfp[1]);
    mem_write32(ctx, self + 0xE8u, next_step);

    if (!C_LT) {
        uint32_t pmf_src = mem_read32(ctx, 0x0035CCE0u); /* 0x004AC4D4 */
        mem_write32(ctx, self + 0xE8u, 0u);
        uint32_t pmf_dst = self + 0xE0u;
        uint32_t pfn_lo = mem_read32(ctx, pmf_src + 0x00u);
        uint32_t pfn_hi = mem_read32(ctx, pmf_src + 0x04u);
        mem_write32(ctx, pmf_dst + 0x00u, pfn_lo);
        mem_write32(ctx, pmf_dst + 0x04u, pfn_hi);
        ctx->r[0] = pmf_dst;
        ctx->r[1] = pfn_lo;
        ctx->r[2] = pfn_hi;
    } else {
        ctx->r[1] = out_pair;
        ctx->r[2] = next_step;
    }

    RETURN_TO(ctx->r[14]);
}

/*
 * 6. camp::obj::(anonymous namespace)::Bullet::update @ 0x00391740 (ARM + VFPv2, 71 instructions)
 *    Source: Camp_HexRiseObject.cpp | primary vtable 0x004AC480 slot 2
 *    Integrates 3-axis angular velocity (`+0x394..+0x39C`) into `euler_rot` (`+0x388..+0x390`), wraps
 *    each axis into `[0, 2*pi)` (`0x40C90FDB`), advances `elapsed_ticks` (`+0x37C`) by `3.0f` up to
 *    `120.0f` (`0x42F00000`, signalling `0x00324DCC` on completion), copies transform vectors to
 *    `+0x80`, `+0xA0`, `+0xB0..+0xB8`, and tail-calls `ModelObject::update` (`0x002952F8`).
 */
RECOMP_OVERRIDE(0x00391740) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    uint32_t self = ctx->r[0];
    ctx->r[4] = self;

    /* Integrate Euler angles (+0x388, +0x38C, +0x390) += angular_vel (+0x394, +0x398, +0x39C) */
    ctx->vfp[1] = mem_read32(ctx, self + 0x394u);
    uint32_t rot_base = self + 0x388u;

    ctx->vfp[0] = mem_read32(ctx, rot_base + 0x00u);
    vfp_set_s(ctx, 0, vfp_apply_s(6, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    mem_write32(ctx, rot_base + 0x00u, ctx->vfp[0]);

    ctx->vfp[0] = mem_read32(ctx, rot_base + 0x04u);
    ctx->vfp[1] = mem_read32(ctx, self + 0x398u);
    vfp_set_s(ctx, 0, vfp_apply_s(6, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    mem_write32(ctx, rot_base + 0x04u, ctx->vfp[0]);

    ctx->vfp[0] = mem_read32(ctx, rot_base + 0x08u);
    ctx->vfp[1] = mem_read32(ctx, self + 0x39Cu);
    vfp_set_s(ctx, 1, vfp_apply_s(6, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    ctx->vfp[0] = mem_read32(ctx, 0x00391860u); /* 2*pi == 0x40C90FDB */
    mem_write32(ctx, rot_base + 0x08u, ctx->vfp[1]);

    /* Upper wrap >= 2*pi using RVCT's signed integer bit-pattern compare against 0x40C90FDB */
    ctx->vfp[2] = mem_read32(ctx, self + 0x388u);
    uint32_t two_pi_bits = mem_read32(ctx, 0x0039185Cu); /* 0x40C90FDB */
    uint32_t rx_bits = ctx->vfp[2];
    tu_arm_cmp(ctx, rx_bits, two_pi_bits);
    if (C_GE) {
        vfp_set_s(ctx, 2, vfp_apply_s(7, vfp_s(ctx, 2), vfp_s(ctx, 0), 0.0f));
        mem_write32(ctx, self + 0x388u, ctx->vfp[2]);
    }

    ctx->vfp[2] = mem_read32(ctx, self + 0x38Cu);
    uint32_t ry_bits = ctx->vfp[2];
    tu_arm_cmp(ctx, ry_bits, two_pi_bits);
    if (C_GE) {
        vfp_set_s(ctx, 2, vfp_apply_s(7, vfp_s(ctx, 2), vfp_s(ctx, 0), 0.0f));
    }
    uint32_t rz_bits = ctx->vfp[1];
    if (C_GE) {
        mem_write32(ctx, self + 0x38Cu, ctx->vfp[2]);
    }

    tu_arm_cmp(ctx, rz_bits, two_pi_bits);
    if (C_GE) {
        vfp_set_s(ctx, 1, vfp_apply_s(7, vfp_s(ctx, 1), vfp_s(ctx, 0), 0.0f));
    }
    uint32_t limit_bits = mem_read32(ctx, 0x0039186Cu); /* 120.0f == 0x42F00000 */
    if (C_GE) {
        mem_write32(ctx, self + 0x390u, ctx->vfp[1]);
    }

    /* Lower wrap < 0.0f via VFP vcmpe.f32 + vmrs */
    ctx->vfp[2] = mem_read32(ctx, self + 0x388u);
    ctx->vfp[1] = mem_read32(ctx, 0x00391864u); /* 0.0f */
    tu_vcmpe_f32_vmrs(ctx, 2, 1);
    if (C_CC) {
        vfp_set_s(ctx, 2, vfp_apply_s(6, vfp_s(ctx, 2), vfp_s(ctx, 0), 0.0f));
        mem_write32(ctx, self + 0x388u, ctx->vfp[2]);
    }

    ctx->vfp[2] = mem_read32(ctx, self + 0x38Cu);
    tu_vcmpe_f32_vmrs(ctx, 2, 1);
    if (C_CC) {
        vfp_set_s(ctx, 2, vfp_apply_s(6, vfp_s(ctx, 2), vfp_s(ctx, 0), 0.0f));
        mem_write32(ctx, self + 0x38Cu, ctx->vfp[2]);
    }

    ctx->vfp[2] = mem_read32(ctx, self + 0x390u);
    tu_vcmpe_f32_vmrs(ctx, 2, 1);
    ctx->vfp[1] = mem_read32(ctx, 0x00391868u); /* 3.0f == 0x40400000 */
    if (C_CC) {
        vfp_set_s(ctx, 0, vfp_apply_s(6, vfp_s(ctx, 2), vfp_s(ctx, 0), 0.0f));
        mem_write32(ctx, self + 0x390u, ctx->vfp[0]);
    }

    /* Advance elapsed timer (+0x37C) by 3.0f and notify 0x00324DCC when > 120.0f */
    ctx->vfp[0] = mem_read32(ctx, self + 0x37Cu);
    vfp_set_s(ctx, 0, vfp_apply_s(6, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    uint32_t elapsed_bits = ctx->vfp[0];
    mem_write32(ctx, self + 0x37Cu, elapsed_bits);
    tu_arm_cmp(ctx, elapsed_bits, limit_bits);
    ctx->r[0] = elapsed_bits;
    ctx->r[1] = limit_bits;

    if (C_GT) {
        ctx->r[0] = self;
        ctx->r[14] = 0x00391820u;
        uint32_t ret_va = tu_tail_call(ctx, 0x00324DCCu);
        if (UNLIKELY(ret_va != 0x00391820u)) {
            return ret_va;
        }
        self = ctx->r[4];
    }

    /* Sync local position, uniform scale, and Euler rotation into base ModelObject transform */
    uint32_t p0 = mem_read32(ctx, self + 0x378u);
    uint32_t p1 = mem_read32(ctx, self + 0x37Cu);
    uint32_t p2 = mem_read32(ctx, self + 0x380u);
    mem_write32(ctx, self + 0x80u, p0);
    mem_write32(ctx, self + 0x84u, p1);
    mem_write32(ctx, self + 0x88u, p2);

    uint32_t scale_bits = mem_read32(ctx, self + 0x384u);
    mem_write32(ctx, self + 0xB8u, scale_bits);
    mem_write32(ctx, self + 0xB4u, scale_bits);
    mem_write32(ctx, self + 0xB0u, scale_bits);

    uint32_t r_x = mem_read32(ctx, self + 0x388u);
    uint32_t r_y = mem_read32(ctx, self + 0x38Cu);
    uint32_t r_z = mem_read32(ctx, self + 0x390u);
    mem_write32(ctx, self + 0xA0u, r_x);
    mem_write32(ctx, self + 0xA4u, r_y);
    mem_write32(ctx, self + 0xA8u, r_z);

    ctx->r[0] = self;
    ctx->r[1] = r_x;
    ctx->r[2] = r_y;
    ctx->r[3] = r_z;

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[14] = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    return tu_tail_call(ctx, 0x002952F8u);
}

/*
 * 7. camp::obj::(anonymous namespace)::Bullet::~Bullet (D0) @ 0x00391870 (ARM, 4 instructions)
 *    Source: Camp_HexRiseObject.cpp | primary vtable 0x004AC480 slot 1
 *    Calls base `ModelObject::~ModelObject` (`0x003173B0`) and tail-calls `operator delete` (`0x0032F570`).
 */
RECOMP_OVERRIDE(0x00391870) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[14] = 0x00391878u;
    uint32_t ret_va = tu_tail_call(ctx, 0x003173B0u);
    if (UNLIKELY(ret_va != 0x00391878u)) {
        return ret_va;
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[14] = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    return tu_tail_call(ctx, 0x0032F570u);
}

/* ============================================================================
 * Translation Unit 3: Camp_Fade.cpp (tu_hash: e70e5185)
 * Anonymous RTTI classes:
 *   - camp::fade::(anonymous namespace)::InSprite  (_ZTI @ 0x004A2F9C, primary vptr @ 0x004A303C)
 *   - camp::fade::(anonymous namespace)::OutSprite (_ZTI @ 0x004A2FE8, primary vptr @ 0x004A3090)
 *
 * Reconstructed Struct Layout (`InSprite` / `OutSprite`, inherits `camp::obj::Sprite`):
 *   +0x02C: uint8_t  color_rgb[3];          // +0x2C..+0x2E
 *   +0x02F: uint8_t  color_alpha;           // quantized `uint8_t(alpha * 255.0f)`
 *   +0x060: struct tc_cmd_ICommandComplete cmd_complete; // notified via 0x00324DCC when fade finishes
 *   +0x130: float    fade_step;             // per-frame alpha delta
 *   +0x134: float    alpha;                 // normalized opacity in [0.0f, 1.0f]
 * ============================================================================ */

/*
 * 8. camp::fade::(anonymous namespace)::InSprite::update @ 0x0040D5F8 (ARM + VFPv2, 23 instructions)
 *    Source: Camp_Fade.cpp | primary vtable 0x004A303C slot 2
 *    Decrements `this->alpha` (`+0x134`) by `this->fade_step` (`+0x130`) down to `0.0f` (notifying
 *    `this + 0x60` via `0x00324DCC` once `alpha <= 0.0f`), then quantizes `alpha * 255.0f` to `+0x2F`.
 */
RECOMP_OVERRIDE(0x0040D5F8) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    uint32_t self = ctx->r[0];
    ctx->vfp[0] = mem_read32(ctx, 0x0040D654u); /* 0.0f */
    ctx->vfp[1] = mem_read32(ctx, self + 0x134u);
    ctx->r[4] = self;

    tu_vcmpe_f32_vmrs(ctx, 1, 0);
    if (C_HI) {
        ctx->vfp[2] = mem_read32(ctx, self + 0x130u);
        vfp_set_s(ctx, 1, vfp_apply_s(7, vfp_s(ctx, 1), vfp_s(ctx, 2), 0.0f));
        tu_vcmpe_f32_vmrs(ctx, 0, 1);
        if (C_LE) {
            ctx->vfp[0] = ctx->vfp[1];
        }
        mem_write32(ctx, self + 0x134u, ctx->vfp[0]);
    } else {
        ctx->r[0] = self + 0x60u;
        ctx->r[14] = 0x0040D61Cu;
        uint32_t ret_va = tu_tail_call(ctx, 0x00324DCCu);
        if (UNLIKELY(ret_va != 0x0040D61Cu)) {
            return ret_va;
        }
        self = ctx->r[4];
        ctx->vfp[0] = mem_read32(ctx, self + 0x134u);
    }

    ctx->vfp[1] = mem_read32(ctx, 0x0040D658u); /* 255.0f */
    vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    uint32_t alpha_u32 = vfp_to_u32((double)vfp_s(ctx, 0));
    ctx->vfp[0] = alpha_u32;
    ctx->r[0] = alpha_u32;
    mem_write8(ctx, self + 0x2Fu, (uint8_t)alpha_u32);

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    RETURN_TO(ret_pc);
}

/*
 * 9. camp::fade::(anonymous namespace)::OutSprite::update @ 0x0040D694 (ARM + VFPv2, 23 instructions)
 *    Source: Camp_Fade.cpp | primary vtable 0x004A3090 slot 2
 *    Increments `this->alpha` (`+0x134`) by `this->fade_step` (`+0x130`) up to `1.0f` (`0x3F800000`,
 *    notifying `this + 0x60` via `0x00324DCC` once `alpha >= 1.0f`), then writes `alpha * 255.0f` to `+0x2F`.
 */
RECOMP_OVERRIDE(0x0040D694) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    uint32_t self = ctx->r[0];
    ctx->vfp[1] = mem_read32(ctx, self + 0x134u);
    ctx->r[4] = self;

    uint32_t alpha_bits = ctx->vfp[1];
    ctx->r[0] = alpha_bits;
    tu_arm_cmp(ctx, alpha_bits, 0x3F800000u);

    if (C_LT) {
        ctx->vfp[2] = mem_read32(ctx, self + 0x130u);
        ctx->vfp[0] = mem_read32(ctx, 0x0040D6F0u); /* 1.0f */
        vfp_set_s(ctx, 1, vfp_apply_s(6, vfp_s(ctx, 1), vfp_s(ctx, 2), 0.0f));
        tu_vcmpe_f32_vmrs(ctx, 0, 1);
        if (C_CS) {
            ctx->vfp[0] = ctx->vfp[1];
        }
        mem_write32(ctx, self + 0x134u, ctx->vfp[0]);
    } else {
        ctx->r[0] = self + 0x60u;
        ctx->r[14] = 0x0040D6B4u;
        uint32_t ret_va = tu_tail_call(ctx, 0x00324DCCu);
        if (UNLIKELY(ret_va != 0x0040D6B4u)) {
            return ret_va;
        }
        self = ctx->r[4];
        ctx->vfp[0] = mem_read32(ctx, self + 0x134u);
    }

    ctx->vfp[1] = mem_read32(ctx, 0x0040D6F4u); /* 255.0f */
    vfp_set_s(ctx, 0, vfp_apply_s(4, vfp_s(ctx, 0), vfp_s(ctx, 1), 0.0f));
    uint32_t alpha_u32 = vfp_to_u32((double)vfp_s(ctx, 0));
    ctx->vfp[0] = alpha_u32;
    ctx->r[0] = alpha_u32;
    mem_write8(ctx, self + 0x2Fu, (uint8_t)alpha_u32);

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    RETURN_TO(ret_pc);
}

/* ============================================================================
 * Translation Unit 4: P10_EXE::Flow Sequence Controllers
 * Classes:
 *   - P10_EXE::Flow::RestartSeq::SelectObject   (_ZTI @ 0x004C8FF0, vptr @ 0x004D6F10)
 *   - P10_EXE::Flow::GameClearSeq::SelectObject (_ZTI @ 0x004C9008, vptr @ 0x004D723C)
 *   - P10_EXE::Flow::TitleSeq::ControlObject    (_ZTI @ 0x004C9050, vptr @ 0x004D7A50)
 *
 * Reconstructed Struct Fields:
 *   SelectObject:
 *     +0x0C8: int32_t confirmed_index;      // latched from cursor_index (+0xCC) on selection
 *     +0x0CC: int32_t cursor_index;         // highlighted prompt choice
 *   TitleSeq::ControlObject:
 *     +0x004: uint32_t object_flags;        // bits 1 & 4 (`0x12`) cleared when entering active states 1..4
 *     +0x088: uint8_t  control_state;       // active title-sequence state ID
 * ============================================================================ */

/*
 * 10. P10_EXE::Flow::RestartSeq::SelectObject::vfn_08 @ 0x00431FFC (ARM, 4 instructions, leaf)
 *     Class: P10_EXE::Flow::RestartSeq::SelectObject | vtable 0x004D6F10 slot 8
 *     Latches `this->confirmed_index = this->cursor_index` (`+0xCC -> +0xC8`) and returns `1`.
 */
RECOMP_OVERRIDE(0x00431FFC) {
    uint32_t self = ctx->r[0];
    uint32_t cursor = mem_read32(ctx, self + 0xCCu);
    mem_write32(ctx, self + 0xC8u, cursor);
    ctx->r[1] = cursor;
    ctx->r[0] = 1u;
    RETURN_TO(ctx->r[14]);
}

/*
 * 11. P10_EXE::Flow::GameClearSeq::SelectObject::vfn_08 @ 0x00434A38 (ARM, 4 instructions, leaf)
 *     Class: P10_EXE::Flow::GameClearSeq::SelectObject | vtable 0x004D723C slot 8
 *     Latches `this->confirmed_index = this->cursor_index` (`+0xCC -> +0xC8`) and returns `0`.
 */
RECOMP_OVERRIDE(0x00434A38) {
    uint32_t self = ctx->r[0];
    uint32_t cursor = mem_read32(ctx, self + 0xCCu);
    mem_write32(ctx, self + 0xC8u, cursor);
    ctx->r[1] = cursor;
    ctx->r[0] = 0u;
    RETURN_TO(ctx->r[14]);
}

/*
 * 12. P10_EXE::Flow::TitleSeq::ControlObject::vfn_06 @ 0x0043D438 (ARM, 11 instructions, leaf)
 *     Class: P10_EXE::Flow::TitleSeq::ControlObject | vtable 0x004D7A50 slot 6
 *     Stores `state` (`r1`) to `this->control_state` (`+0x88`) and clears pause/hide bits `0x12`
 *     in `this->object_flags` (`+0x04`) whenever `state` is in `{1, 2, 3, 4}`.
 */
RECOMP_OVERRIDE(0x0043D438) {
    uint32_t self = ctx->r[0];
    uint32_t state = ctx->r[1];

    tu_arm_cmp(ctx, state, 1u);
    if (C_NE) {
        tu_arm_cmp(ctx, state, 2u);
    }
    mem_write8(ctx, self + 0x88u, (uint8_t)state);

    if (!C_EQ) {
        tu_arm_cmp(ctx, state, 3u);
        if (C_NE) {
            tu_arm_cmp(ctx, state, 4u);
        }
    }

    if (C_EQ) {
        uint32_t flags = mem_read32(ctx, self + 0x04u) & ~0x12u;
        mem_write32(ctx, self + 0x04u, flags);
        ctx->r[1] = flags;
    }

    RETURN_TO(ctx->r[14]);
}
