/*
 * Systematic C Decompilation: Core Tri-Crescendo Runtime and Resident Keep Subsystem
 * Title: P10_EXE (Digimon World Re:Digitize Decode, 3DS) | Program ID: 0x00040000000AFC00
 * Target ABI: Static recompilation runtime ABI (RECOMP_ABI == 8)
 *
 * Scope (12 instruction-verified ARMv6K functions, disjoint from decode_overrides.c & sibling TUs):
 *   Resident Keep / Resource Manager / Species KCAP Subsystem:
 *     1. 0x003277A0  ResolveResourceSlot                       (16 insns)
 *     2. 0x0032134C  GetResourceDataPtr                        (13 insns)
 *     3. 0x0031C134  GetArchiveSubResourceHandle               (19 insns)
 *     4. 0x00321388  GetGlobalKeepEntryHandle                  (12 insns)
 *     5. 0x0030ABEC  GetDigimonSpeciesData                     (40 insns)
 *   Tri-Crescendo Command Graph (tc::cmd::*):
 *     6. 0x001E57A8  tc::cmd::ICommand::~ICommand [D0]         (24 insns, vptr 0x004D209C slot 1)
 *     7. 0x0045888C  tc::cmd::helper::CommandGroup::isComplete ( 4 insns, CommandOrder/Queue slot 2)
 *     8. 0x001E545C  tc::cmd::CommandOrder::~CommandOrder [D0] ( 4 insns, vptr 0x004D2030 slot 1)
 *     9. 0x001E5584  tc::cmd::CommandQueue::~CommandQueue [D0] ( 4 insns, vptr 0x004D2048 slot 1)
 *   Tri-Crescendo Scene & Render Graph (tc::gx::*, tc::obj::*):
 *    10. 0x003174B8  tc::gx::IVisible::unlinkFromRenderList    (20 insns)
 *    11. 0x001EF0A4  tc::obj::ILightObject::~ILightObject [D1] (15 insns, vptr 0x004D2410 slot 0)
 *    12. 0x002F7A08  tc::obj::ICameraObject::~ICameraObject[D1](19 insns, vptr 0x004D2434 slot 0)
 */

#include "overrides.h"

/* Update ARM APSR NZCV flags identically to `CMP lhs, rhs` (`lhs - rhs`). */
static ALWAYS_INLINE void tc_arm_cmp(Context *ctx, uint32_t lhs, uint32_t rhs) {
    uint32_t diff = lhs - rhs;
    ctx->n = (uint8_t)(diff >> 31);
    ctx->z = (uint8_t)(diff == 0u);
    ctx->c = (uint8_t)(lhs >= rhs);
    ctx->v = (uint8_t)(((lhs ^ rhs) & (lhs ^ diff)) >> 31);
}

/* Update ARM APSR NZCV flags identically to `SUBS rd, lhs, rhs` and return `lhs - rhs`. */
static ALWAYS_INLINE uint32_t tc_arm_subs(Context *ctx, uint32_t lhs, uint32_t rhs) {
    uint32_t diff = lhs - rhs;
    ctx->n = (uint8_t)(diff >> 31);
    ctx->z = (uint8_t)(diff == 0u);
    ctx->c = (uint8_t)(lhs >= rhs);
    ctx->v = (uint8_t)(((lhs ^ rhs) & (lhs ^ diff)) >> 31);
    return diff;
}

/* Update ARM APSR NZ flags for unrotated logical ops (`MOVS`/`TST` with shift_imm == 0; C/V preserved). */
static ALWAYS_INLINE void tc_arm_nz(Context *ctx, uint32_t result) {
    ctx->n = (uint8_t)(result >> 31);
    ctx->z = (uint8_t)(result == 0u);
}

/* Dispatch a direct or indirect tail-call through `recomp_call`. */
static ALWAYS_INLINE uint32_t tc_tail_call(Context *ctx, uint32_t target_va) {
    ctx->thumb = (uint8_t)(target_va & 1u);
    ctx->r[15] = target_va & (ctx->thumb ? ~1u : ~3u);
    return recomp_call(ctx);
}

/* ============================================================================
 * Module: Resident Resource Manager & Keep Archive Subsystem (`Keep/GlobalKeep*.res`)
 *
 * Reconstructed Struct Layouts:
 *   struct ResourceManager {             // singleton @ 0x0052A934
 *       uint32_t hash_capacity;          // +0x00
 *       uint32_t _pad04[2];              // +0x04..+0x0B
 *       uint32_t *handle_buckets;        // +0x0C (uint32_t[hash_capacity])
 *       struct ResourceSlot *slots;      // +0x10 (36 bytes per slot)
 *   };
 *   struct ResourceSlot {                // sizeof == 0x24 (36 bytes)
 *       uint8_t  flags;                  // +0x00 (bit 7 = pending/invalid)
 *       uint8_t  state;                  // +0x01 (3 == READY)
 *       uint16_t sub_handle_count;       // +0x02 (archive child count)
 *       uint32_t *sub_handles;           // +0x04 (archive child handle array)
 *       uint32_t _reserved08[2];         // +0x08..+0x0F
 *       void    *data_ptr;               // +0x10 (loaded payload pointer)
 *       uint8_t  _tail14[0x10];          // +0x14..+0x23
 *   };
 *   struct GlobalKeepEntry {             // table @ 0x004E7D00, sizeof == 0x14 (20 bytes)
 *       const char *arcv_path;           // +0x00 ("Keep/GlobalKeepData.res", "Keep/GlobalKeepReadOnly.res")
 *       uint32_t    base_entry_id;       // +0x04
 *       uint32_t    _reserved08[2];      // +0x08..+0x0F
 *       uint32_t    archive_handle;      // +0x10 (populated by GlobalKeepReadHandler::onLoadComplete)
 *   };
 *   struct KcapHeader {                  // resident species container ('KCAP' == 0x5041434B)
 *       uint32_t magic;                  // +0x00 ('KCAP')
 *       uint32_t version;                // +0x04 (1)
 *       uint32_t _unk08;                 // +0x08
 *       uint32_t flags;                  // +0x0C (bit 0: 1 = fixed-stride, 0 = 8-byte offset descriptors)
 *       uint32_t entry_count;            // +0x10 (247 Digimon species in Decode)
 *       uint32_t _unk14;                 // +0x14
 *       uint32_t descriptor_offset;      // +0x18 (byte offset from KcapHeader to stride/offset table)
 *   };
 * ============================================================================ */

/*
 * 1. ResolveResourceSlot @ 0x003277A0 (ARM, 16 instructions)
 *    Source unit: Core Resource Manager (tc::res internal)
 *    Resolves a non-zero 32-bit resource handle (`r0`) via modulo hashing (`__aeabi_uidivmod` @ 0x00330584)
 *    against `g_ResourceManager` (`0x0052A934`), returning `&slots[handle % capacity]` or `NULL`.
 */
RECOMP_OVERRIDE(0x003277A0) {
    uint32_t sp_orig = ctx->r[13];
    uint32_t sp_frame = sp_orig - 16u;

    /* push {r4, r5, r6, lr} */
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[5]);
    mem_write32(ctx, sp_frame + 8u, ctx->r[6]);
    mem_write32(ctx, sp_frame + 12u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    /* movs r4, r0; beq 0x003277d8 */
    uint32_t handle = ctx->r[0];
    ctx->r[4] = handle;
    tc_arm_nz(ctx, handle);

    if (C_NE) {
        uint32_t mgr = mem_read32(ctx, 0x003277E0u); /* literal pool -> 0x0052A934 */
        ctx->r[5] = mgr;
        ctx->r[1] = mem_read32(ctx, mgr + 0x00u);

        /* bl 0x00330584 (__aeabi_uidivmod: r0 = quot, r1 = handle % capacity) */
        ctx->r[14] = 0x003277B8u;
        uint32_t ret_va = tc_tail_call(ctx, 0x00330584u);
        if (UNLIKELY(ret_va != 0x003277B8u)) {
            return ret_va;
        }

        uint32_t saved_handle = ctx->r[4];
        uint32_t saved_mgr = ctx->r[5];
        uint32_t bucket = ctx->r[1];

        uint32_t bucket_table = mem_read32(ctx, saved_mgr + 0x0Cu);
        uint32_t stored_handle = mem_read32(ctx, bucket_table + (bucket << 2));
        tc_arm_cmp(ctx, stored_handle, saved_handle);

        if (C_EQ) {
            uint32_t slots_base = mem_read32(ctx, saved_mgr + 0x10u);
            uint32_t idx9 = bucket + (bucket << 3);
            ctx->r[1] = idx9;
            ctx->r[0] = slots_base + (idx9 << 2);
        } else {
            ctx->r[0] = 0u;
        }
    } else {
        ctx->r[0] = 0u;
    }

    /* pop {r4, r5, r6, pc} */
    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[5] = mem_read32(ctx, sp_end + 4u);
    ctx->r[6] = mem_read32(ctx, sp_end + 8u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 12u);
    ctx->r[13] = sp_end + 16u;
    RETURN_TO(ret_pc);
}

/*
 * 2. GetResourceDataPtr @ 0x0032134C (ARM, 13 instructions)
 *    Source unit: Core Resource Manager (tc::res)
 *    Looks up `ResourceSlot` for `handle` (`r0`), checks `!(flags & 0x80)` and `state == 3`,
 *    and returns `slot->data_ptr` (`+0x10`) or `NULL`.
 */
RECOMP_OVERRIDE(0x0032134C) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    /* bl 0x003277a0 (ResolveResourceSlot) */
    ctx->r[14] = 0x00321354u;
    uint32_t ret_va = tc_tail_call(ctx, 0x003277A0u);
    if (UNLIKELY(ret_va != 0x00321354u)) {
        return ret_va;
    }

    uint32_t slot = ctx->r[0];
    tc_arm_cmp(ctx, slot, 0u);
    if (C_EQ) {
        ctx->r[0] = 0u;
    } else {
        uint32_t flags = mem_read8(ctx, slot + 0x00u);
        ctx->r[1] = flags;
        tc_arm_nz(ctx, flags & 0x80u); /* tst r1, #0x80 */
        if (C_NE) {
            ctx->r[0] = 0u;
        } else {
            uint32_t state = mem_read8(ctx, slot + 0x01u);
            ctx->r[1] = state;
            tc_arm_cmp(ctx, state, 3u);
            if (C_EQ) {
                ctx->r[0] = mem_read32(ctx, slot + 0x10u);
            } else {
                ctx->r[0] = 0u;
            }
        }
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    RETURN_TO(ret_pc);
}

/*
 * 3. GetArchiveSubResourceHandle @ 0x0031C134 (ARM, 19 instructions)
 *    Source unit: Core Archive Sub-Resource Accessor (tc::res)
 *    Resolves `archive_handle` (`r0`), checks ready state (`!(flags & 0x80) && state == 3`),
 *    bounds-checks signed `sub_index` (`r1`) against `slot->sub_handle_count` (`+0x02`),
 *    and returns `slot->sub_handles[sub_index]` (`+0x04`) or `0`.
 */
RECOMP_OVERRIDE(0x0031C134) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[4] = ctx->r[1];

    /* bl 0x003277a0 (ResolveResourceSlot) */
    ctx->r[14] = 0x0031C140u;
    uint32_t ret_va = tc_tail_call(ctx, 0x003277A0u);
    if (UNLIKELY(ret_va != 0x0031C140u)) {
        return ret_va;
    }

    uint32_t slot = ctx->r[0];
    tc_arm_cmp(ctx, slot, 0u);
    if (C_EQ) {
        ctx->r[0] = 0u;
    } else {
        uint32_t flags = mem_read8(ctx, slot + 0x00u);
        ctx->r[1] = flags;
        tc_arm_nz(ctx, flags & 0x80u); /* tst r1, #0x80 */
        if (C_NE) {
            ctx->r[0] = 0u;
        } else {
            uint32_t state = mem_read8(ctx, slot + 0x01u);
            ctx->r[1] = state;
            tc_arm_cmp(ctx, state, 3u);
            if (C_NE) {
                ctx->r[0] = 0u;
            } else {
                uint32_t sub_idx = ctx->r[4];
                tc_arm_cmp(ctx, sub_idx, 0u);
                if (C_GE) {
                    uint32_t count = mem_read16(ctx, slot + 0x02u);
                    ctx->r[1] = count;
                    tc_arm_cmp(ctx, count, sub_idx);
                }
                if (C_GT) {
                    uint32_t sub_table = mem_read32(ctx, slot + 0x04u);
                    ctx->r[0] = mem_read32(ctx, sub_table + (sub_idx << 2));
                } else {
                    ctx->r[0] = 0u;
                }
            }
        }
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    RETURN_TO(ret_pc);
}

/*
 * 4. GetGlobalKeepEntryHandle @ 0x00321388 (ARM, 12 instructions, tail-call)
 *    Source unit: Resident Keep Loader ("Keep/GlobalKeepData.res", "Keep/GlobalKeepReadOnly.res")
 *    Selects entry 0 (`0x004E7D00`) or entry 1 (`0x004E7D14`) by comparing `entry[1].base_entry_id`
 *    (`+0x18`) against `global_entry_id` (`r0`), computes `local_idx = global_entry_id - base_entry_id`,
 *    and tail-calls `GetArchiveSubResourceHandle` (`0x0031C134`).
 */
RECOMP_OVERRIDE(0x00321388) {
    uint32_t global_id = ctx->r[0];
    uint32_t table_base = mem_read32(ctx, 0x003213B8u); /* literal pool -> 0x004E7D00 */
    uint32_t split_id = mem_read32(ctx, table_base + 0x18u);

    tc_arm_cmp(ctx, split_id, global_id);
    uint32_t keep_idx = C_LS ? 1u : 0u;

    uint32_t entry_addr = table_base + (keep_idx + (keep_idx << 2)) * 4u;
    uint32_t base_id = mem_read32(ctx, entry_addr + 0x04u);
    uint32_t archive_handle = mem_read32(ctx, entry_addr + 0x10u);

    ctx->r[0] = archive_handle;
    ctx->r[1] = global_id - base_id;
    ctx->r[2] = archive_handle;
    ctx->r[3] = base_id;
    return tc_tail_call(ctx, 0x0031C134u);
}

/*
 * 5. GetDigimonSpeciesData @ 0x0030ABEC (ARM, 40 instructions)
 *    Source unit: Digimon Species Database (`Keep/GlobalKeepReadOnly.res` entry 1 `KCAP`)
 *    Clamps `species_id` (`r0`) to `<= 247` (`0xF7`, expanded from 160 on PSP), resolves Keep entry 1
 *    via `0x00321388` + `0x0032134C`, validates the `'KCAP'` (`0x5041434B`) v1 header, and indexes
 *    `species_id - 1` using either packed stride (`flags & 1`) or 8-byte offset descriptors.
 */
RECOMP_OVERRIDE(0x0030ABEC) {
    uint32_t req_id = ctx->r[0];
    tc_arm_cmp(ctx, req_id, 0xF7u);

    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[4] = C_LS ? req_id : 0xF7u;
    ctx->r[0] = 1u;

    /* bl 0x00321388 (GetGlobalKeepEntryHandle) */
    ctx->r[14] = 0x0030AC04u;
    uint32_t ret_va = tc_tail_call(ctx, 0x00321388u);
    if (UNLIKELY(ret_va != 0x0030AC04u)) {
        return ret_va;
    }

    /* bl 0x0032134c (GetResourceDataPtr) */
    ctx->r[14] = 0x0030AC08u;
    ret_va = tc_tail_call(ctx, 0x0032134Cu);
    if (UNLIKELY(ret_va != 0x0030AC08u)) {
        return ret_va;
    }

    uint32_t raw_ptr = ctx->r[0];
    uint32_t kcap_base = 0u;
    uint32_t desc_ptr = 0u;
    uint32_t zero_based_idx = ctx->r[4] - 1u;

    tc_arm_cmp(ctx, raw_ptr, 0u);
    if (C_NE) {
        uint32_t magic = mem_read32(ctx, raw_ptr + 0x00u);
        uint32_t expected_magic = mem_read32(ctx, 0x0030AC8Cu); /* 'KCAP' == 0x5041434B */
        ctx->r[12] = magic;
        ctx->r[4] = expected_magic;
        tc_arm_cmp(ctx, magic, expected_magic);
        if (C_EQ) {
            uint32_t version = mem_read32(ctx, raw_ptr + 0x04u);
            ctx->r[12] = version;
            tc_arm_cmp(ctx, version, 1u);
            if (C_EQ) {
                uint32_t desc_off = mem_read32(ctx, raw_ptr + 0x18u);
                ctx->r[12] = desc_off;
                tc_arm_cmp(ctx, desc_off, 0u);
                if (C_NE) {
                    kcap_base = raw_ptr;
                    desc_ptr = desc_off + kcap_base;
                }
            }
        }
    }

    uint32_t out_ptr = 0u;
    tc_arm_cmp(ctx, kcap_base, 0u);
    if (C_NE) {
        uint32_t entry_count = mem_read32(ctx, kcap_base + 0x10u);
        ctx->r[0] = entry_count;
        tc_arm_cmp(ctx, entry_count, zero_based_idx);
    }

    if (!C_LS) {
        uint32_t kcap_flags = mem_read32(ctx, kcap_base + 0x0Cu);
        ctx->r[0] = kcap_flags;
        tc_arm_nz(ctx, kcap_flags & 1u); /* tst r0, #1 */
        if (C_NE) {
            /* ldm r2, {r0, r2}; add r0, r0, r1; mla r0, r2, r3, r0 */
            uint32_t data_off = mem_read32(ctx, desc_ptr + 0x00u);
            uint32_t stride = mem_read32(ctx, desc_ptr + 0x04u);
            desc_ptr = stride;
            out_ptr = (stride * zero_based_idx) + (data_off + kcap_base);
        } else {
            /* ldr r0, [r2, r3, lsl #3]; cmp r0, #0; addne r0, r0, r1 */
            uint32_t rec_off = mem_read32(ctx, desc_ptr + (zero_based_idx << 3));
            tc_arm_cmp(ctx, rec_off, 0u);
            if (C_NE) {
                out_ptr = rec_off + kcap_base;
            }
        }
    }

    ctx->r[0] = out_ptr;
    ctx->r[1] = kcap_base;
    ctx->r[2] = desc_ptr;
    ctx->r[3] = zero_based_idx;

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    uint32_t ret_pc = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    RETURN_TO(ret_pc);
}

/* ============================================================================
 * Module: Tri-Crescendo Command Graph (`tc::cmd::*`)
 *
 * Reconstructed Struct Layouts:
 *   struct tc_cmd_ICommand {             // _ZTI @ 0x004C80D4, primary vptr @ 0x004D209C
 *       void    *vptr;                   // +0x00
 *       uint32_t _unk04;                 // +0x04
 *       struct tc_cmd_ICommand *prev;    // +0x08
 *       struct tc_cmd_ICommand *next;    // +0x0C
 *       struct tc_cmd_CommandGroup *grp; // +0x10
 *   };
 *   struct tc_cmd_CommandGroup {         // _ZTI @ 0x004C80C8 (base of CommandOrder & CommandQueue)
 *       struct tc_cmd_ICommand base;     // +0x00..+0x13
 *       uint8_t  auto_complete;          // +0x14
 *       uint8_t  is_complete;            // +0x15
 *       uint16_t _pad16;                 // +0x16
 *       struct tc_cmd_ICommand *tail;    // +0x18
 *       struct tc_cmd_ICommand *head;    // +0x1C
 *   };
 * ============================================================================ */

/*
 * 6. tc::cmd::ICommand::~ICommand (D0 deleting destructor) @ 0x001E57A8 (ARM, 24 instructions)
 *    Class: tc::cmd::ICommand (_ZTI @ 0x004C80D4, vptr @ 0x004D209C slot 1)
 *    Resets `this->vptr`, unlinks `this` from its parent `CommandGroup` doubly-linked list,
 *    and tail-calls `operator delete(void*)` (`0x0032F570`).
 */
RECOMP_OVERRIDE(0x001E57A8) {
    uint32_t self = ctx->r[0];
    uint32_t vptr = mem_read32(ctx, 0x001E5808u); /* literal pool -> 0x004D209C */
    mem_write32(ctx, self, vptr);

    uint32_t r1 = mem_read32(ctx, self + 0x10u);
    uint32_t r2 = ctx->r[2];
    tc_arm_cmp(ctx, r1, 0u);

    if (C_NE) {
        r2 = mem_read32(ctx, self + 0x08u);
        tc_arm_cmp(ctx, r2, 0u);
        if (C_NE) {
            r1 = mem_read32(ctx, self + 0x0Cu);
            mem_write32(ctx, r2 + 0x0Cu, r1);
        } else {
            r2 = mem_read32(ctx, self + 0x0Cu);
            mem_write32(ctx, r1 + 0x1Cu, r2);
        }

        r1 = mem_read32(ctx, self + 0x0Cu);
        tc_arm_cmp(ctx, r1, 0u);
        if (C_NE) {
            r2 = mem_read32(ctx, self + 0x08u);
            mem_write32(ctx, r1 + 0x08u, r2);
        } else {
            r2 = mem_read32(ctx, self + 0x10u);
            r1 = mem_read32(ctx, self + 0x08u);
            mem_write32(ctx, r2 + 0x18u, r1);
        }

        r1 = 0u;
        mem_write32(ctx, self + 0x10u, 0u);
        mem_write32(ctx, self + 0x08u, 0u);
        mem_write32(ctx, self + 0x0Cu, 0u);
    }

    ctx->r[1] = r1;
    ctx->r[2] = r2;
    return tc_tail_call(ctx, 0x0032F570u);
}

/*
 * 7. tc::cmd::helper::CommandGroup::isComplete @ 0x0045888C (ARM, 4 instructions, leaf)
 *    Classes: tc::cmd::CommandOrder, tc::cmd::CommandQueue, tc::cmd::CommandParallel,
 *             tc::cmd::helper::CommandGroup (primary vtable slot 2)
 *    Loads `this->is_complete` (`+0x15`) and normalizes to boolean `0` or `1` in `r0`.
 */
RECOMP_OVERRIDE(0x0045888C) {
    uint32_t complete_byte = mem_read8(ctx, ctx->r[0] + 0x15u);
    tc_arm_cmp(ctx, complete_byte, 0u);
    ctx->r[0] = C_NE ? 1u : 0u;
    RETURN_TO(ctx->r[14]);
}

/*
 * 8. tc::cmd::CommandOrder::~CommandOrder (D0 deleting destructor) @ 0x001E545C (ARM, 4 instructions)
 *    Class: tc::cmd::CommandOrder (_ZTI @ 0x004C808C, vptr @ 0x004D2030 slot 1)
 *    Invokes `tc::cmd::helper::CommandGroup::~CommandGroup` (`0x002FA71C`) and tail-calls
 *    `operator delete(void*)` (`0x0032F570`).
 */
RECOMP_OVERRIDE(0x001E545C) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[14] = 0x001E5464u;
    uint32_t ret_va = tc_tail_call(ctx, 0x002FA71Cu);
    if (UNLIKELY(ret_va != 0x001E5464u)) {
        return ret_va;
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[14] = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    return tc_tail_call(ctx, 0x0032F570u);
}

/*
 * 9. tc::cmd::CommandQueue::~CommandQueue (D0 deleting destructor) @ 0x001E5584 (ARM, 4 instructions)
 *    Class: tc::cmd::CommandQueue (_ZTI @ 0x004C8098, vptr @ 0x004D2048 slot 1)
 *    Invokes `tc::cmd::helper::CommandGroup::~CommandGroup` (`0x002FA71C`) and tail-calls
 *    `operator delete(void*)` (`0x0032F570`).
 */
RECOMP_OVERRIDE(0x001E5584) {
    uint32_t sp_frame = ctx->r[13] - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[14]);
    ctx->r[13] = sp_frame;

    ctx->r[14] = 0x001E558Cu;
    uint32_t ret_va = tc_tail_call(ctx, 0x002FA71Cu);
    if (UNLIKELY(ret_va != 0x001E558Cu)) {
        return ret_va;
    }

    uint32_t sp_end = ctx->r[13];
    ctx->r[4] = mem_read32(ctx, sp_end + 0u);
    ctx->r[14] = mem_read32(ctx, sp_end + 4u);
    ctx->r[13] = sp_end + 8u;
    return tc_tail_call(ctx, 0x0032F570u);
}

/* ============================================================================
 * Module: Tri-Crescendo Render & Scene Graph (`tc::gx::IVisible`, `tc::obj::*`)
 *
 * Reconstructed Struct Layouts:
 *   struct tc_gx_IVisible {              // _ZTI @ 0x004C8084 (subobject at +0x64 in IVisibleObject)
 *       void    *vptr;                   // +0x00
 *       struct tc_gx_RenderLayer *layer; // +0x04 (`layer->head` @ +0x04)
 *       uint32_t flags_and_prio;         // +0x08
 *       struct tc_gx_IVisible *next;     // +0x0C
 *       struct tc_gx_IVisible *prev;     // +0x10
 *   };
 * ============================================================================ */

/*
 * 10. tc::gx::IVisible::unlinkFromRenderList @ 0x003174B8 (ARM, 20 instructions, leaf)
 *     Class: tc::gx::IVisible (_ZTI @ 0x004C8084)
 *     Unlinks `this` (`r0`) from its doubly-linked `tc::gx::RenderLayer` draw chain
 *     (`layer` @ +0x04, `next` @ +0x0C, `prev` @ +0x10; `layer->head` @ +0x04) and clears links.
 */
RECOMP_OVERRIDE(0x003174B8) {
    uint32_t self = ctx->r[0];
    uint32_t r2 = ctx->r[2];

    uint32_t next = mem_read32(ctx, self + 0x0Cu);
    tc_arm_cmp(ctx, next, 0u);
    if (C_NE) {
        r2 = mem_read32(ctx, self + 0x10u);
        mem_write32(ctx, next + 0x10u, r2);
    }

    uint32_t prev = mem_read32(ctx, self + 0x10u);
    tc_arm_cmp(ctx, prev, 0u);
    if (C_NE) {
        r2 = mem_read32(ctx, self + 0x0Cu);
        mem_write32(ctx, prev + 0x0Cu, r2);
    }

    uint32_t layer = mem_read32(ctx, self + 0x04u);
    tc_arm_cmp(ctx, layer, 0u);
    if (C_NE) {
        r2 = mem_read32(ctx, layer + 0x04u);
        tc_arm_cmp(ctx, r2, self);
        if (C_EQ) {
            r2 = mem_read32(ctx, self + 0x0Cu);
            mem_write32(ctx, layer + 0x04u, r2);
        }
    }

    mem_write32(ctx, self + 0x04u, 0u);
    mem_write32(ctx, self + 0x0Cu, 0u);
    mem_write32(ctx, self + 0x10u, 0u);

    ctx->r[1] = 0u;
    ctx->r[2] = r2;
    RETURN_TO(ctx->r[14]);
}

/*
 * 11. tc::obj::ILightObject::~ILightObject (D1 complete-object destructor) @ 0x001EF0A4 (ARM, 15 insns)
 *     Class: tc::obj::ILightObject (_ZTI @ 0x004C80F0, vptr @ 0x004D2410 slot 0)
 *     Restores `this->vptr = 0x004D2410`, scrubs `this` from the 32-entry global active light table
 *     at `0x005267A0`, and tail-calls `tc::obj::IObject::~IObject` (`0x0031CD68`).
 */
RECOMP_OVERRIDE(0x001EF0A4) {
    uint32_t self = ctx->r[0];
    uint32_t vptr = mem_read32(ctx, 0x001EF0E0u); /* literal pool -> 0x004D2410 */

    /* push {r4, r5} */
    uint32_t sp_orig = ctx->r[13];
    uint32_t sp_frame = sp_orig - 8u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[5]);

    uint32_t table_base = mem_read32(ctx, 0x001EF0E4u); /* literal pool -> 0x005267A0 */
    mem_write32(ctx, self, vptr);

    uint32_t idx = 0u;
    uint32_t rem = 32u;
    do {
        uint32_t entry = mem_read32(ctx, table_base + (idx << 2));
        tc_arm_cmp(ctx, entry, self);
        if (C_EQ) {
            mem_write32(ctx, table_base + (idx << 2), 0u);
        }
        rem = tc_arm_subs(ctx, rem, 1u);
        idx += 1u;
    } while (C_NE);

    /* pop {r4, r5} */
    ctx->r[4] = mem_read32(ctx, sp_frame + 0u);
    ctx->r[5] = mem_read32(ctx, sp_frame + 4u);
    ctx->r[13] = sp_orig;

    ctx->r[1] = idx;
    ctx->r[2] = rem;
    ctx->r[3] = table_base;
    ctx->r[12] = 0u;
    return tc_tail_call(ctx, 0x0031CD68u);
}

/*
 * 12. tc::obj::ICameraObject::~ICameraObject (D1 complete-object destructor) @ 0x002F7A08 (ARM, 19 insns)
 *     Class: tc::obj::ICameraObject (_ZTI @ 0x004C80FC, vptr @ 0x004D2434 slot 0)
 *     Restores `this->vptr = 0x004D2434`, scrubs `this` from the 8-entry global active camera table
 *     at `0x00526780`, adjusts past the embedded `+0x138` subobject, and tail-calls
 *     `tc::obj::IObject::~IObject` (`0x0031CD68`).
 */
RECOMP_OVERRIDE(0x002F7A08) {
    uint32_t self = ctx->r[0];
    uint32_t vptr = mem_read32(ctx, 0x002F7A54u); /* literal pool -> 0x004D2434 */

    /* push {r4, r5, r6, lr} */
    uint32_t sp_orig = ctx->r[13];
    uint32_t sp_frame = sp_orig - 16u;
    mem_write32(ctx, sp_frame + 0u, ctx->r[4]);
    mem_write32(ctx, sp_frame + 4u, ctx->r[5]);
    mem_write32(ctx, sp_frame + 8u, ctx->r[6]);
    mem_write32(ctx, sp_frame + 12u, ctx->r[14]);

    uint32_t table_base = mem_read32(ctx, 0x002F7A58u); /* literal pool -> 0x00526780 */
    mem_write32(ctx, self, vptr);

    uint32_t idx = 0u;
    uint32_t rem = 8u;
    do {
        uint32_t entry = mem_read32(ctx, table_base + (idx << 2));
        tc_arm_cmp(ctx, entry, self);
        if (C_EQ) {
            mem_write32(ctx, table_base + (idx << 2), 0u);
        }
        rem = tc_arm_subs(ctx, rem, 1u);
        idx += 1u;
    } while (C_NE);

    /* pop {r4, r5, r6, lr}; add/sub #0x138 cancels to self */
    ctx->r[4] = mem_read32(ctx, sp_frame + 0u);
    ctx->r[5] = mem_read32(ctx, sp_frame + 4u);
    ctx->r[6] = mem_read32(ctx, sp_frame + 8u);
    ctx->r[14] = mem_read32(ctx, sp_frame + 12u);
    ctx->r[13] = sp_orig;

    ctx->r[0] = self;
    ctx->r[1] = idx;
    ctx->r[2] = rem;
    ctx->r[3] = table_base;
    ctx->r[12] = 0u;
    return tc_tail_call(ctx, 0x0031CD68u);
}
