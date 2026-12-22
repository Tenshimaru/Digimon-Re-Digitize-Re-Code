/*
 * True Hor+ 16:9 / 21:9 Widescreen 3D Projection & Native Host SDK Fastpaths
 * Title: Digimon World Re:Digitize Decode (3DS) | P10_EXE (0x00040000000AFC00)
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Runtime environment controls (polled live via Win32 GetEnvironmentVariableA):
 *   - DECODE_VANILLA=1                Master switch: 1:1 original guest execution.
 *   - DECODE_NO_WIDESCREEN=1          Disables Hor+ 3D projection scaling (5:3).
 *   - DECODE_WIDESCREEN_ASPECT=<val>  Live 3D aspect ratio (e.g. 1.666667 / 5:3,
 *                                     1.777778 / 16:9, 2.333333 / 21:9).
 *   - DECODE_NO_FASTPATHS=1           Disables native host memory & matrix fastpaths.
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
#include "overrides.h"

/* Top-screen native 3DS aspect ratio (400 / 240 = 5:3, 0x3FD55555 in P10_EXE). */
#define DECODE_NATIVE_TOP_ASPECT (400.0f / 240.0f)

/* Minimum camera aspect treated as top-screen 3D (excludes 320x240 4:3 bottom screen). */
#define DECODE_TOP_SCREEN_MIN_ASPECT 1.5f

/* Sane bounds for user-supplied DECODE_WIDESCREEN_ASPECT values. */
#define DECODE_MIN_CUSTOM_ASPECT 0.5f
#define DECODE_MAX_CUSTOM_ASPECT 6.0f

/* tc::obj::ICameraObject layout verified from 0x001EF0E8, 0x001EF118, and 0x001110D4. */
#define DECODE_CAM_PROJ_MTX_OFF  0x070u /* float[4][4] unpivoted projection matrix (+112) */
#define DECODE_CAM_PROJ_M00_OFF  0x070u /* proj_mtx[0][0] = cot(fovy/2) / aspect */
#define DECODE_CAM_PROJ_M11_OFF  0x084u /* proj_mtx[1][1] = cot(fovy/2) (+132) */
#define DECODE_CAM_PROJ_TYPE_OFF 0x11Cu /* 0 = Perspective, 1 = Orthographic (+284) */
#define DECODE_CAM_ASPECT_OFF    0x124u /* nominal screen aspect: 5/3 top, 4/3 bottom (+292) */

/* FPSCR bits that alter scalar round-to-nearest VFPv2 arithmetic (RMode[23:22] | LEN[18:16]). */
#define DECODE_FPSCR_NON_SCALAR_RN_MASK 0x00C70000u

typedef struct DecodeFastpathConfig {
    uint8_t initialized;
    uint8_t enabled;
} DecodeFastpathConfig;

static DecodeFastpathConfig g_fastpath_cfg;
static uint8_t g_ws_ever_applied;

/* Live Win32 PEB environment lookup so SetEnvironmentVariableA (F10) takes effect next frame. */
static uint32_t decode_read_env_live(const char *name, char *buf, uint32_t buf_cap) {
    if (buf == NULL || buf_cap == 0u) {
        return 0u;
    }
#ifdef _WIN32
    DWORD len = GetEnvironmentVariableA(name, buf, (DWORD)buf_cap);
    if (len == 0u || len >= (DWORD)buf_cap) {
        buf[0] = '\0';
        return 0u;
    }
    return (uint32_t)len;
#else
    const char *val = getenv(name);
    if (val == NULL || val[0] == '\0') {
        buf[0] = '\0';
        return 0u;
    }
    size_t len = strlen(val);
    if (len >= (size_t)buf_cap) {
        buf[0] = '\0';
        return 0u;
    }
    memcpy(buf, val, len + 1u);
    return (uint32_t)len;
#endif
}

static int decode_env_truthy_live(const char *name) {
    char buf[32];
    uint32_t len = decode_read_env_live(name, buf, (uint32_t)sizeof(buf));
    if (len == 0u) {
        return 0;
    }
    if (len == 1u && buf[0] == '0') {
        return 0;
    }
    return 1;
}

/* Re-reads DECODE_VANILLA / DECODE_NO_FASTPATHS (exposed for unit test state resets). */
RECOMP_EXPORT void decode_fastpaths_reset_config(void) {
    (void)&vfp_vector;
    g_fastpath_cfg.initialized = 0u;
    g_fastpath_cfg.enabled = 0u;
    g_ws_ever_applied = 0u;
}

static ALWAYS_INLINE int decode_fastpaths_enabled(void) {
    if (UNLIKELY(!g_fastpath_cfg.initialized)) {
        int vanilla = decode_env_truthy_live("DECODE_VANILLA");
        int disabled = decode_env_truthy_live("DECODE_NO_FASTPATHS");
        g_fastpath_cfg.enabled = (uint8_t)(!vanilla && !disabled);
        g_fastpath_cfg.initialized = 1u;
    }
    return g_fastpath_cfg.enabled != 0u;
}

/*
 * Returns the active Hor+ target aspect ratio (e.g. 1.777778f or 2.333333f),
 * or 0.0f when vanilla 5:3 projection should be preserved unchanged.
 */
static float decode_query_widescreen_aspect_live(void) {
    if (decode_env_truthy_live("DECODE_VANILLA") || decode_env_truthy_live("DECODE_NO_WIDESCREEN")) {
        return 0.0f;
    }

    char buf[64];
    if (decode_read_env_live("DECODE_WIDESCREEN_ASPECT", buf, (uint32_t)sizeof(buf)) == 0u) {
        return 0.0f;
    }

    char *colon = strchr(buf, ':');
    float aspect = 0.0f;
    if (colon != NULL) {
        char *end_w = NULL;
        char *end_h = NULL;
        float w = strtof(buf, &end_w);
        float h = strtof(colon + 1, &end_h);
        if (end_w == colon && end_h != (colon + 1) && isfinite(w) && isfinite(h) && w > 0.0f && h > 0.0f) {
            aspect = w / h;
        }
    } else {
        char *end_p = NULL;
        float parsed = strtof(buf, &end_p);
        if (end_p != buf && isfinite(parsed)) {
            aspect = parsed;
        }
    }

    if (!(aspect >= DECODE_MIN_CUSTOM_ASPECT && aspect <= DECODE_MAX_CUSTOM_ASPECT)) {
        return 0.0f;
    }
    if (fabsf(aspect - DECODE_NATIVE_TOP_ASPECT) <= 1e-4f) {
        return 0.0f;
    }
    return aspect;
}

static ALWAYS_INLINE float decode_ws_read_f32(Context *ctx, uint32_t addr) {
    return vfp_from_s(mem_read32(ctx, addr));
}

/*
 * Applies Hor+ horizontal frustum scaling to an unpivoted tc::obj::ICameraObject
 * 3D perspective matrix (proj_mtx[0][0] at +0x70) while leaving proj_mtx[1][1]
 * (vertical cot(fovy/2) at +0x84), 2D orthographic cameras (projection_type == 1),
 * and 4:3 bottom-screen cameras (aspect < 1.5) untouched.
 *
 * Downstream in P10_EXE:
 *   1. Bounding-sphere culling (0x0010B2E0) tests clip X directly against proj_mtx[0][0].
 *   2. Stereoscopic 3D setup (0x001111C8 -> 0x00111390 -> 0x003263C4) reconstructs
 *      eye frustums from proj_mtx[0][0] before calling nn::math::MTX44Pivot (0x00326234).
 *   3. Mono GPU upload (0x001110D4 -> 0x00327E54 -> 0x002CF9D4) left-multiplies proj_mtx
 *      by the 90-degree CCW PICA200 pivot matrix at 0x004B2FF0 ([0,1,0,0; -1,0,0,0; ...]),
 *      placing -cot(fovy/2)/aspect into P_pica[1][0] and +cot(fovy/2) into P_pica[0][1].
 */
static void decode_apply_hor_plus_to_camera(Context *ctx, uint32_t cam, float target_aspect) {
    if (cam == 0u || mem_read32(ctx, cam + DECODE_CAM_PROJ_TYPE_OFF) != 0u) {
        return;
    }

    float cam_aspect = decode_ws_read_f32(ctx, cam + DECODE_CAM_ASPECT_OFF);
    float cot_half_fovy = decode_ws_read_f32(ctx, cam + DECODE_CAM_PROJ_M11_OFF);
    if (!isfinite(cam_aspect) || !isfinite(cot_half_fovy) || cot_half_fovy == 0.0f) {
        return;
    }
    if (cam_aspect < DECODE_TOP_SCREEN_MIN_ASPECT) {
        return;
    }

    float effective_aspect = target_aspect;
    if (fabsf(cam_aspect - DECODE_NATIVE_TOP_ASPECT) > 1e-3f) {
        effective_aspect = cam_aspect * (target_aspect / DECODE_NATIVE_TOP_ASPECT);
    }

    float new_m00 = cot_half_fovy / effective_aspect;
    mem_write32(ctx, cam + DECODE_CAM_PROJ_M00_OFF, vfp_to_s_in(*ctx->fpscr, new_m00));
    g_ws_ever_applied = 1u;
}

static void decode_restore_native_5_3_camera(Context *ctx, uint32_t cam) {
    if (cam == 0u || mem_read32(ctx, cam + DECODE_CAM_PROJ_TYPE_OFF) != 0u) {
        return;
    }

    float cam_aspect = decode_ws_read_f32(ctx, cam + DECODE_CAM_ASPECT_OFF);
    float cot_half_fovy = decode_ws_read_f32(ctx, cam + DECODE_CAM_PROJ_M11_OFF);
    if (!isfinite(cam_aspect) || !isfinite(cot_half_fovy) || cam_aspect < DECODE_TOP_SCREEN_MIN_ASPECT) {
        return;
    }

    float orig_m00 = cot_half_fovy / cam_aspect;
    mem_write32(ctx, cam + DECODE_CAM_PROJ_M00_OFF, vfp_to_s_in(*ctx->fpscr, orig_m00));
}

/* ============================================================================
 * 1. Hor+ 16:9 / 21:9 3D Perspective Projection Overrides
 * ============================================================================ */

/*
 * tc::obj::ICameraObject::vfn_06 (updateMatrices) @ 0x001EF118 (ARM)
 *
 * Virtual slot 6 shared by SceneView (0x004CD8D4), ScreenEffectCamera (0x004CD124),
 * camp::obj::ModelCamera (0x004D5164), and tc::obj::ICameraObject (0x004D2434).
 */
RECOMP_OVERRIDE(0x001EF118) {
    float target_aspect = decode_query_widescreen_aspect_live();
    if (target_aspect <= 0.0f) {
        TAIL_CALL(RECOMP_ORIGINAL(0x001EF118));
    }

    uint32_t self = ctx->r[0];
    ctx->r[15] = 0x001EF118u;
    ctx->thumb = 0u;
    CALL(RECOMP_ORIGINAL(0x001EF118));

    decode_apply_hor_plus_to_camera(ctx, self, target_aspect);
    RETURN();
}

/*
 * tc::gfx::ApplyCameraToGPU @ 0x001110D4 (ARM)
 *
 * Per-pass 3D camera upload chokepoint (called from 0x0010DC50 and 0x0010DD9C).
 * Ensures live F10 aspect switches update even stationary 3D cameras on the very next frame.
 */
RECOMP_OVERRIDE(0x001110D4) {
    float target_aspect = decode_query_widescreen_aspect_live();
    if (target_aspect > 0.0f) {
        decode_apply_hor_plus_to_camera(ctx, ctx->r[0], target_aspect);
    } else if (UNLIKELY(g_ws_ever_applied != 0u)) {
        decode_restore_native_5_3_camera(ctx, ctx->r[0]);
    }

    ctx->r[15] = 0x001110D4u;
    ctx->thumb = 0u;
    TAIL_CALL(RECOMP_ORIGINAL(0x001110D4));
}

/* ============================================================================
 * 2. Page-Aware Host Memory Fastpaths (RVCT AEABI & ANSI C)
 * ============================================================================ */

static ALWAYS_INLINE int decode_copy_range_safe(uint32_t dst, uint32_t src, uint32_t n) {
    if (n == 0u) {
        return 1;
    }
    /* Reject 32-bit address wraparound or >= 2 GiB lengths. */
    if (UNLIKELY(n >= 0x80000000u || (dst + n) < dst || (src + n) < src)) {
        return 0;
    }
    /* Reject any overlapping source/destination ranges (including < 32-byte overlap). */
    if (UNLIKELY((uint32_t)(dst - src) < n || (uint32_t)(src - dst) < n)) {
        return 0;
    }
    return 1;
}

static ALWAYS_INLINE int decode_fill_range_safe(uint32_t dst, uint32_t n) {
    if (n == 0u) {
        return 1;
    }
    if (UNLIKELY(n >= 0x80000000u || (dst + n) < dst)) {
        return 0;
    }
    return 1;
}

static ALWAYS_INLINE void decode_page_memcpy(Context *ctx, uint32_t dst, uint32_t src, uint32_t n) {
    while (n > 0u) {
        uint32_t dst_rem = 0x1000u - (dst & 0xFFFu);
        uint32_t src_rem = 0x1000u - (src & 0xFFFu);
        uint32_t chunk = n;
        if (chunk > dst_rem) chunk = dst_rem;
        if (chunk > src_rem) chunk = src_rem;

        const uint8_t *rspan = mem_read_span(ctx, src, chunk);
        uint8_t *wspan = mem_write_span(ctx, dst, chunk);
        if (LIKELY(rspan != NULL && wspan != NULL)) {
            memcpy(wspan, rspan, chunk);
        } else {
            for (uint32_t i = 0u; i < chunk; ++i) {
                mem_write8(ctx, dst + i, mem_read8(ctx, src + i));
            }
        }
        dst += chunk;
        src += chunk;
        n -= chunk;
    }
}

static ALWAYS_INLINE void decode_page_memset(Context *ctx, uint32_t dst, uint8_t byte_val, uint32_t n) {
    while (n > 0u) {
        uint32_t dst_rem = 0x1000u - (dst & 0xFFFu);
        uint32_t chunk = (n < dst_rem) ? n : dst_rem;

        uint8_t *wspan = mem_write_span(ctx, dst, chunk);
        if (LIKELY(wspan != NULL)) {
            memset(wspan, (int)byte_val, chunk);
        } else {
            for (uint32_t i = 0u; i < chunk; ++i) {
                mem_write8(ctx, dst + i, byte_val);
            }
        }
        dst += chunk;
        n -= chunk;
    }
}

/* __aeabi_memcpy(void *dst, const void *src, size_t n) @ 0x0032F1E4 (ARM, 131 calls) */
RECOMP_OVERRIDE(0x0032F1E4) {
    uint32_t dst = ctx->r[0];
    uint32_t src = ctx->r[1];
    uint32_t n = ctx->r[2];
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_copy_range_safe(dst, src, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032F1E4));
    }

    decode_page_memcpy(ctx, dst, src, n);
    ctx->r[0] = dst + n;
    ctx->r[1] = src + n;
    RETURN_TO(ctx->r[14]);
}

/* __aeabi_memcpy4 / __aeabi_memcpy8 @ 0x0032A91C (ARM, 283 calls) */
RECOMP_OVERRIDE(0x0032A91C) {
    uint32_t dst = ctx->r[0];
    uint32_t src = ctx->r[1];
    uint32_t n = ctx->r[2];
    if (UNLIKELY(!decode_fastpaths_enabled() || ((dst | src) & 3u) != 0u || !decode_copy_range_safe(dst, src, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032A91C));
    }

    decode_page_memcpy(ctx, dst, src, n);
    ctx->r[0] = dst + n;
    ctx->r[1] = src + n;
    RETURN_TO(ctx->r[14]);
}

/* __rt_memcpy_v6(void *dst, const void *src, size_t n) @ 0x00325828 (ARM, 13 calls) */
RECOMP_OVERRIDE(0x00325828) {
    uint32_t dst = ctx->r[0];
    uint32_t src = ctx->r[1];
    uint32_t n = ctx->r[2];
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_copy_range_safe(dst, src, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00325828));
    }

    decode_page_memcpy(ctx, dst, src, n);
    ctx->r[0] = dst + n;
    ctx->r[1] = src + n;
    RETURN_TO(ctx->r[14]);
}

/* ANSI C memcpy(void *dst, const void *src, size_t n) @ 0x0032EE6D (Thumb, returns dst in r0) */
RECOMP_OVERRIDE(0x0032EE6D) {
    uint32_t dst = ctx->r[0];
    uint32_t src = ctx->r[1];
    uint32_t n = ctx->r[2];
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_copy_range_safe(dst, src, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032EE6D));
    }

    decode_page_memcpy(ctx, dst, src, n);
    ctx->r[0] = dst;
    ctx->r[1] = src + n;
    ctx->n = (uint8_t)(dst >> 31);
    ctx->z = (uint8_t)(dst == 0u);
    RETURN_TO(ctx->r[14]);
}

/* __aeabi_memclr4 / __aeabi_memclr8(void *dst, size_t n) @ 0x0032FE74 (ARM, 1290 calls) */
RECOMP_OVERRIDE(0x0032FE74) {
    uint32_t dst = ctx->r[0];
    uint32_t n = ctx->r[1];
    if (UNLIKELY(!decode_fastpaths_enabled() || (dst & 3u) != 0u || !decode_fill_range_safe(dst, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032FE74));
    }

    decode_page_memset(ctx, dst, 0u, n);
    ctx->r[0] = dst + n;
    RETURN_TO(ctx->r[14]);
}

/* __aeabi_memclr(void *dst, size_t n) @ 0x0032B790 (ARM, 75 calls) */
RECOMP_OVERRIDE(0x0032B790) {
    uint32_t dst = ctx->r[0];
    uint32_t n = ctx->r[1];
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_fill_range_safe(dst, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032B790));
    }

    decode_page_memset(ctx, dst, 0u, n);
    ctx->r[0] = dst + n;
    RETURN_TO(ctx->r[14]);
}

/* __aeabi_memset(void *dst, size_t n, int c) @ 0x0032A848 (ARM, 49 calls; note n in r1, c in r2) */
RECOMP_OVERRIDE(0x0032A848) {
    uint32_t dst = ctx->r[0];
    uint32_t n = ctx->r[1];
    uint8_t byte_val = (uint8_t)(ctx->r[2] & 0xFFu);
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_fill_range_safe(dst, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x0032A848));
    }

    decode_page_memset(ctx, dst, byte_val, n);
    ctx->r[0] = dst + n;
    RETURN_TO(ctx->r[14]);
}

/* ANSI C memset(void *dst, int c, size_t n) @ 0x00322120 (ARM, 19 calls; returns dst in r0) */
RECOMP_OVERRIDE(0x00322120) {
    uint32_t dst = ctx->r[0];
    uint8_t byte_val = (uint8_t)(ctx->r[1] & 0xFFu);
    uint32_t n = ctx->r[2];
    if (UNLIKELY(!decode_fastpaths_enabled() || !decode_fill_range_safe(dst, n))) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00322120));
    }

    decode_page_memset(ctx, dst, byte_val, n);
    ctx->r[0] = dst;
    RETURN_TO(ctx->r[14]);
}

/* ============================================================================
 * 3. Bit-Exact VFPv2 Matrix & Transform Fastpaths
 * ============================================================================ */

static ALWAYS_INLINE int decode_f32_bits_finite(uint32_t bits) {
    return (bits & 0x7F800000u) != 0x7F800000u;
}

static ALWAYS_INLINE float decode_vfp_in_s(uint32_t fpscr, uint32_t bits) {
    if ((fpscr & FPSCR_FZ) && UNLIKELY((bits & 0x7F800000u) == 0u)) {
        bits &= 0x80000000u;
    }
    return vfp_from_s(bits);
}

static ALWAYS_INLINE uint32_t decode_vfp_mul_s(uint32_t fpscr, uint32_t a_bits, uint32_t b_bits) {
    float prod = decode_vfp_in_s(fpscr, a_bits) * decode_vfp_in_s(fpscr, b_bits);
    return vfp_to_s_in(fpscr, prod);
}

static ALWAYS_INLINE uint32_t decode_vfp_add_s(uint32_t fpscr, uint32_t a_bits, uint32_t b_bits) {
    float sum = decode_vfp_in_s(fpscr, a_bits) + decode_vfp_in_s(fpscr, b_bits);
    return vfp_to_s_in(fpscr, sum);
}

/* ARM11 MPCore VFPv2 chained multiply-accumulate (VMLA.F32: acc + (a * b), rounded twice). */
static ALWAYS_INLINE uint32_t decode_vfp_mla_s(
    uint32_t fpscr,
    uint32_t acc_bits,
    uint32_t a_bits,
    uint32_t b_bits
) {
    uint32_t prod_bits = decode_vfp_mul_s(fpscr, a_bits, b_bits);
    return decode_vfp_add_s(fpscr, acc_bits, prod_bits);
}

/*
 * tc::math::MTX44Mult @ 0x002D8F34 (ARM + VFPv2, 28 calls)
 *
 * Hot in-place 4x4 matrix multiply (*r0 = (*r0) * (*r1)) driving JONT skeletal
 * bone evaluation (0x001D8B6C), ModelObject / EffectObject scene-graph transforms
 * (0x0044DF40, 0x0044F138, 0x0027241C), and PICA200 projection pivot upload (0x002CF9D4).
 */
RECOMP_OVERRIDE(0x002D8F34) {
    uint32_t fpscr = *ctx->fpscr;
    uint32_t dst_va = ctx->r[0];
    uint32_t rhs_va = ctx->r[1];

    if (UNLIKELY(
            !decode_fastpaths_enabled() ||
            (fpscr & DECODE_FPSCR_NON_SCALAR_RN_MASK) != 0u ||
            ((dst_va | rhs_va | ctx->r[13]) & 3u) != 0u ||
            (uint32_t)(dst_va - rhs_va) < 64u ||
            (uint32_t)(rhs_va - dst_va) < 64u
        )) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002D8F34));
    }

    const uint8_t *a_span = mem_read_span(ctx, dst_va, 64u);
    const uint8_t *b_span = mem_read_span(ctx, rhs_va, 64u);

    uint32_t a[16];
    uint32_t b[16];
    uint32_t non_finite = 0u;
    for (uint32_t i = 0u; i < 16u; ++i) {
        uint32_t off = i * 4u;
        a[i] = SPAN_READ32(a_span, off, dst_va + off);
        b[i] = SPAN_READ32(b_span, off, rhs_va + off);
        non_finite |= (uint32_t)(!decode_f32_bits_finite(a[i])) | (uint32_t)(!decode_f32_bits_finite(b[i]));
    }
    if (UNLIKELY(non_finite != 0u)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x002D8F34));
    }

    /* Replicate vpush {d8, d9} stack frame words below sp. */
    uint32_t sp_frame = ctx->r[13] - 16u;
    uint8_t *sp_span = mem_write_span(ctx, sp_frame, 16u);
    SPAN_WRITE32(sp_span, 0u, sp_frame + 0u, ctx->vfp[16]);
    SPAN_WRITE32(sp_span, 4u, sp_frame + 4u, ctx->vfp[17]);
    SPAN_WRITE32(sp_span, 8u, sp_frame + 8u, ctx->vfp[18]);
    SPAN_WRITE32(sp_span, 12u, sp_frame + 12u, ctx->vfp[19]);

    uint32_t out[16];
    for (uint32_t row = 0u; row < 4u; ++row) {
        uint32_t a0 = a[row * 4u + 0u];
        uint32_t a1 = a[row * 4u + 1u];
        uint32_t a2 = a[row * 4u + 2u];
        uint32_t a3 = a[row * 4u + 3u];
        for (uint32_t col = 0u; col < 4u; ++col) {
            uint32_t acc = decode_vfp_mul_s(fpscr, a0, b[0u + col]);
            acc = decode_vfp_mla_s(fpscr, acc, a1, b[4u + col]);
            acc = decode_vfp_mla_s(fpscr, acc, a2, b[8u + col]);
            acc = decode_vfp_mla_s(fpscr, acc, a3, b[12u + col]);
            out[row * 4u + col] = acc;
        }
    }

    uint8_t *out_span = mem_write_span(ctx, dst_va, 64u);
    for (uint32_t i = 0u; i < 16u; ++i) {
        uint32_t off = i * 4u;
        SPAN_WRITE32(out_span, off, dst_va + off, out[i]);
    }

    /* Match exact post-loop VFP scratch state at 0x002D917C. */
    ctx->vfp[0] = out[15];
    ctx->vfp[1] = b[15];
    ctx->vfp[2] = b[11];
    for (uint32_t i = 3u; i < 16u; ++i) {
        ctx->vfp[i] = a[i];
    }

    RETURN_TO(ctx->r[14]);
}

/*
 * nn::math::MTX34MultVec (VEC3Transform) @ 0x00111F5C (ARM + VFPv2)
 *
 * CTR_SDK 3x4 affine matrix * Vec3 transform (pOut = M34 * [vx, vy, vz, 1]^T).
 * Alias-safe when pOut == pVec (r0 == r2).
 */
RECOMP_OVERRIDE(0x00111F5C) {
    uint32_t fpscr = *ctx->fpscr;
    uint32_t out_va = ctx->r[0];
    uint32_t mtx_va = ctx->r[1];
    uint32_t vec_va = ctx->r[2];

    if (UNLIKELY(
            !decode_fastpaths_enabled() ||
            (fpscr & DECODE_FPSCR_NON_SCALAR_RN_MASK) != 0u ||
            ((out_va | mtx_va | vec_va) & 3u) != 0u
        )) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00111F5C));
    }

    const uint8_t *m_span = mem_read_span(ctx, mtx_va, 48u);
    const uint8_t *v_span = mem_read_span(ctx, vec_va, 12u);

    uint32_t m[12];
    uint32_t v[3];
    uint32_t non_finite = 0u;
    for (uint32_t i = 0u; i < 12u; ++i) {
        uint32_t off = i * 4u;
        m[i] = SPAN_READ32(m_span, off, mtx_va + off);
        non_finite |= (uint32_t)(!decode_f32_bits_finite(m[i]));
    }
    for (uint32_t i = 0u; i < 3u; ++i) {
        uint32_t off = i * 4u;
        v[i] = SPAN_READ32(v_span, off, vec_va + off);
        non_finite |= (uint32_t)(!decode_f32_bits_finite(v[i]));
    }
    if (UNLIKELY(non_finite != 0u)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00111F5C));
    }

    uint32_t s3 = m[3];
    uint32_t s7 = m[7];
    uint32_t s11 = m[11];

    s3 = decode_vfp_mla_s(fpscr, s3, m[0], v[0]);
    s7 = decode_vfp_mla_s(fpscr, s7, m[4], v[0]);
    s11 = decode_vfp_mla_s(fpscr, s11, m[8], v[0]);

    s3 = decode_vfp_mla_s(fpscr, s3, m[1], v[1]);
    s7 = decode_vfp_mla_s(fpscr, s7, m[5], v[1]);
    s11 = decode_vfp_mla_s(fpscr, s11, m[9], v[1]);

    s3 = decode_vfp_mla_s(fpscr, s3, m[2], v[2]);
    s7 = decode_vfp_mla_s(fpscr, s7, m[6], v[2]);
    s11 = decode_vfp_mla_s(fpscr, s11, m[10], v[2]);

    uint8_t *out_span = mem_write_span(ctx, out_va, 12u);
    SPAN_WRITE32(out_span, 0u, out_va + 0u, s3);
    SPAN_WRITE32(out_span, 4u, out_va + 4u, s7);
    SPAN_WRITE32(out_span, 8u, out_va + 8u, s11);

    for (uint32_t i = 0u; i < 12u; ++i) {
        ctx->vfp[i] = m[i];
    }
    ctx->vfp[3] = s3;
    ctx->vfp[7] = s7;
    ctx->vfp[11] = s11;
    ctx->vfp[12] = v[0];
    ctx->vfp[13] = v[1];
    ctx->vfp[14] = v[2];

    RETURN_TO(ctx->r[14]);
}

/*
 * tc::math::MTX34Translate @ 0x00324904 (ARM + VFPv2, 15 calls)
 *
 * Post-multiplies a 3x4 matrix by a translation vector (M[:,3] += M[:,0..2] * v)
 * using the exact ARM11 VFPv2 parenthesization: (m_i1*v1 + m_i2*v2) + (m_i3 + m_i0*v0).
 */
RECOMP_OVERRIDE(0x00324904) {
    uint32_t fpscr = *ctx->fpscr;
    uint32_t mtx_va = ctx->r[0];
    uint32_t vec_va = ctx->r[1];

    if (UNLIKELY(
            !decode_fastpaths_enabled() ||
            (fpscr & DECODE_FPSCR_NON_SCALAR_RN_MASK) != 0u ||
            ((mtx_va | vec_va) & 3u) != 0u ||
            (uint32_t)(mtx_va - vec_va) < 12u ||
            (uint32_t)(vec_va - mtx_va) < 48u
        )) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00324904));
    }

    const uint8_t *m_span = mem_read_span(ctx, mtx_va, 48u);
    const uint8_t *v_span = mem_read_span(ctx, vec_va, 12u);

    uint32_t m[12];
    uint32_t v[3];
    uint32_t non_finite = 0u;
    for (uint32_t i = 0u; i < 12u; ++i) {
        uint32_t off = i * 4u;
        m[i] = SPAN_READ32(m_span, off, mtx_va + off);
        non_finite |= (uint32_t)(!decode_f32_bits_finite(m[i]));
    }
    for (uint32_t i = 0u; i < 3u; ++i) {
        uint32_t off = i * 4u;
        v[i] = SPAN_READ32(v_span, off, vec_va + off);
        non_finite |= (uint32_t)(!decode_f32_bits_finite(v[i]));
    }
    if (UNLIKELY(non_finite != 0u)) {
        TAIL_CALL(RECOMP_ORIGINAL(0x00324904));
    }

    uint32_t out_col3[3];
    uint32_t last_s0 = 0u;
    uint32_t last_s1 = 0u;
    for (uint32_t row = 0u; row < 3u; ++row) {
        uint32_t base = row * 4u;
        uint32_t s0 = decode_vfp_mul_s(fpscr, m[base + 1u], v[1]);
        uint32_t s1 = decode_vfp_mla_s(fpscr, m[base + 3u], m[base + 0u], v[0]);
        s0 = decode_vfp_mla_s(fpscr, s0, m[base + 2u], v[2]);
        s0 = decode_vfp_add_s(fpscr, s0, s1);
        out_col3[row] = s0;
        last_s0 = s0;
        last_s1 = s1;
    }

    uint8_t *w_span = mem_write_span(ctx, mtx_va, 48u);
    SPAN_WRITE32(w_span, 12u, mtx_va + 12u, out_col3[0]);
    SPAN_WRITE32(w_span, 28u, mtx_va + 28u, out_col3[1]);
    SPAN_WRITE32(w_span, 44u, mtx_va + 44u, out_col3[2]);

    ctx->vfp[0] = last_s0;
    ctx->vfp[1] = last_s1;
    ctx->vfp[2] = m[10];
    ctx->vfp[3] = v[2];
    ctx->vfp[4] = m[8];
    ctx->vfp[5] = v[0];
    ctx->vfp[6] = v[1];

    RETURN_TO(ctx->r[14]);
}
