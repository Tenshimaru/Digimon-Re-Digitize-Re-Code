# Native C overrides for Digimon World Re:Digitize Decode (`P10_EXE`)

`decomp/overrides/` holds hand-decompiled C translation units, runtime quality-of-life hooks, widescreen projection hooks, SDK fastpaths, proportional word-wrap guards, and live UTF-8 string injection for *Digimon World Re:Digitize Decode* (`P10_EXE`, Title ID `0x00040000000AFC00`), written against the `Digimon Re:Digitize Re:Code` static recompilation runtime ABI (`RECOMP_ABI == 8`).

This document covers the four leaf functions in `decode_overrides.c`. Sibling C modules in this directory implement quality-of-life and camera hooks (`qol_and_camera.c`), widescreen projection and SDK fastpaths (`widescreen_and_fastpaths.c`), 60 FPS pacing (`fps60_override.c`), proportional word-wrap (`wordwrap_override.c`), and UTF-8 BTX string injection (`utf8_btx_hook.c`).

## Build and ABI usage

Rebuild the native code module from the workspace root:

```powershell
.\scripts\build_recomp.ps1
```

During compilation, the static recompilation pipeline generates `overrides.h` (which includes `recomp.h` and declares `original_<addr>` prototypes) and compiles every `.c` file in `decomp/overrides/` alongside the generated translation units. Each `RECOMP_OVERRIDE(0xADDR)` expands to `uint32_t override_0xADDR(Context *ctx)`, reads guest registers from `ctx->r[0..15]` and VFP state from `ctx->vfp[0..31]`, accesses guest pages through `mem_read8/16/32` and `mem_write8/16/32`, and finishes with `RETURN_TO(ctx->r[14])`.

When compiling standalone test binaries, pass `-ffp-contract=off` so `vfp_apply_d` and scalar float helpers do not fuse multiply and add operations differently from the 3DS ARM11 MPCore VFPv2 unit.

By default, all four overrides in `decode_overrides.c` preserve the exact register, VFP, APSR flag (`N`, `Z`, `C`, `V`), and stack-frame behavior of the original ARMv6K instructions. Passing `-DDECODE_MOD_FAST_TEXT` to the C compiler enables optional 3x dialogue speed scaling on `TextSpeedTable` (`0x004B1E10`).

## 1. `GlobalKeepReadHandler::onLoadComplete` (`0x001384B4`)

### Subsystem context

`P10_EXE` keeps two resident KCAP archives in a 2-entry table at `0x004E7D00` (`20` bytes per entry): `Keep/GlobalKeepData.res` (`0x004D8CF8`) and `Keep/GlobalKeepReadOnly.res` (`0x004D8D10`). `0x001384B4` sits in slot 1 of the internal `GlobalKeepReadHandler` vtable at `0x004CD900`. When the asynchronous loader finishes reading a resident Keep archive, it invokes this virtual callback with `r0 = this` and `r1 = resource_handle`, storing the handle at `0x004E7D00 + slot_index * 20 + 0x10` so `GetGlobalKeepEntryHandle` (`0x00321388`) and `GetDigimonSpeciesData` (`0x0030ABEC`) can look up resident tables.

### Original ARMv6K disassembly (`0x001384B4` .. `0x001384DF`)

```arm
0x001384b4: e92d4070    push  {r4, r5, r6, lr}
0x001384b8: e1a04000    mov   r4, r0
0x001384bc: e1a05001    mov   r5, r1
0x001384c0: e1a00000    nop
0x001384c4: e5940010    ldr   r0, [r4, #0x10]
0x001384c8: e59f100c    ldr   r1, [pc, #0xc]        ; [0x001384dc] = 0x004e7d00
0x001384cc: e0800100    add   r0, r0, r0, lsl #2
0x001384d0: e0810100    add   r0, r1, r0, lsl #2
0x001384d4: e5805010    str   r5, [r0, #0x10]
0x001384d8: e8bd8070    pop   {r4, r5, r6, pc}
0x001384dc: 004e7d00    .word 0x004e7d00
```

### Equivalence proof

1. Stack frame: `push {r4, r5, r6, lr}` writes `{r4, r5, r6, lr}` to `[sp - 16 .. sp - 4]`, and `pop {r4, r5, r6, pc}` reloads `{r4, r5, r6, pc}` from those same addresses before restoring `r13 = sp_orig`.
2. Address arithmetic: `(slot_index + (slot_index << 2)) * 4u` evaluates `((slot_index * 5) << 2) & 0xFFFFFFFF` in 32-bit unsigned modular arithmetic, matching `add r0, r0, r0, lsl #2` followed by `add r0, r1, r0, lsl #2` without touching APSR flags (neither `add` carries the `S` bit).
3. Register state at exit: `r0` holds `table_base + slot_index * 20`, `r1` holds `0x004E7D00` (loaded from literal pool `0x001384DC`), `r4..r6` and `sp` are restored, and `RETURN_TO(ret_addr)` updates `ctx->thumb` and `ctx->r[15]` identically to `pop {..., pc}` on ARMv6K.

## 2. `tc::cmd::ICommand::~ICommand` (`D1`, `0x00313BFC`)

### Subsystem context

`tc::cmd::ICommand` (`_ZTI` at `0x004C80D4`, primary `vptr` at `0x004D209C`) is the base node for Tri-Crescendo's command graph (`CommandOrder`, `CommandQueue`, `CommandParallel`, `CommandGroup`). Slot 0 of `0x004D209C` is the Itanium C++ ABI complete-object destructor (`D1`) at `0x00313BFC`. It resets `this->vptr` to `0x004D209C` and unlinks `this` from its parent `CommandGroup` doubly-linked list (`prev` at `+0x08`, `next` at `+0x0C`, `owner_list` at `+0x10`, `owner_list->tail` at `+0x18`, and `owner_list->head` at `+0x1C`).

### Original ARMv6K disassembly (`0x00313BFC` .. `0x00313C5B`)

```arm
0x00313bfc: e59f1054    ldr    r1, [pc, #0x54]      ; [0x00313c58] = 0x004d209c
0x00313c00: e5801000    str    r1, [r0]
0x00313c04: e5901010    ldr    r1, [r0, #0x10]
0x00313c08: e3510000    cmp    r1, #0
0x00313c0c: 0a000010    beq    0x00313c54
0x00313c10: e5902008    ldr    r2, [r0, #0x8]
0x00313c14: e3520000    cmp    r2, #0
0x00313c18: 1590100c    ldrne  r1, [r0, #0xc]
0x00313c1c: 1582100c    strne  r1, [r2, #0xc]
0x00313c20: 0590200c    ldreq  r2, [r0, #0xc]
0x00313c24: 0581201c    streq  r2, [r1, #0x1c]
0x00313c28: e590100c    ldr    r1, [r0, #0xc]
0x00313c2c: e3510000    cmp    r1, #0
0x00313c30: 15902008    ldrne  r2, [r0, #0x8]
0x00313c34: 15812008    strne  r2, [r1, #0x8]
0x00313c38: 05902010    ldreq  r2, [r0, #0x10]
0x00313c3c: 05901008    ldreq  r1, [r0, #0x8]
0x00313c40: 05821018    streq  r1, [r2, #0x18]
0x00313c44: e3a01000    mov    r1, #0
0x00313c48: e5801010    str    r1, [r0, #0x10]
0x00313c4c: e5801008    str    r1, [r0, #0x8]
0x00313c50: e580100c    str    r1, [r0, #0xc]
0x00313c54: e12fff1e    bx     lr
0x00313c58: 004d209c    .word  0x004d209c
```

### Equivalence proof

1. Null-owner fast path: When `[r0 + 0x10] == 0`, `decode_arm_cmp(ctx, 0, 0)` sets `N=0, Z=1, C=1, V=0`, leaves `r0` (`self`) and `r2` untouched, sets `r1 = 0`, and returns via `bx lr` (matching the ARM C++ ABI requirement that `D1` destructors return `this` in `r0`).
2. Linked-node cases (head, middle, tail, singleton): Each `cmp` updates `NZCV` in order. In the `prev == 0` branch, `r1` still holds `owner_list` from `0x00313C04`, so `streq r2, [r1, #0x1c]` updates `owner_list->head`. In the `next == 0` branch, `r1` was overwritten at `0x00313C28`, so `0x00313C38` reloads `owner_list` into `r2` from `[r0 + 0x10]` before storing `prev` into `[r2 + 0x18]` (`owner_list->tail`). Finally `[r0 + 0x10]`, `[r0 + 0x08]`, and `[r0 + 0x0C]` are zeroed in that exact store order, leaving `r0 = self`, `r1 = 0`, and `r2` equal to the final loaded scratch value.

## 3. `AI::Action_Wait::update` (`0x0016E6A0`)

### Subsystem context

`0x0016E6A0` is virtual slot 4 of `AI::Action_Wait` (`vptr` at `0x004CE188`, derived from `AI::Action<AI::BattleAI>` whose `vptr` is `0x004CF534`) and corresponds to `0x08841D8C` in the PSP release (`NPJH-50588`). On PSP, Allegrex lacked double-precision hardware and called four software floating-point helpers; on 3DS, ARM11 VFPv2 compiles the entire method as an 18-instruction leaf.

### Original ARMv6K + VFPv2 disassembly (`0x0016E6A0` .. `0x0016E6F3`)

```arm
0x0016e6a0: e3a01002    mov          r1, #2
0x0016e6a4: e5801008    str          r1, [r0, #0x8]
0x0016e6a8: e59f1040    ldr          r1, [pc, #0x40]    ; [0x0016e6f0] = 0x004eb41c
0x0016e6ac: ed900a09    vldr         s0, [r0, #0x24]
0x0016e6b0: ed9f1b0c    vldr         d1, [pc, #0x30]    ; [0x0016e6e8] = 0x3fe0000000000000 (0.5)
0x0016e6b4: edd10a00    vldr         s1, [r1]
0x0016e6b8: eeb72ae0    vcvt.f64.f32 d2, s1
0x0016e6bc: eeb80bc0    vcvt.f64.s32 d0, s0
0x0016e6c0: ee020b01    vmla.f64     d0, d2, d1
0x0016e6c4: eebd0bc0    vcvt.s32.f64 s0, d0
0x0016e6c8: ee101a10    vmov         r1, s0
0x0016e6cc: e5801024    str          r1, [r0, #0x24]
0x0016e6d0: e5902020    ldr          r2, [r0, #0x20]
0x0016e6d4: e1510002    cmp          r1, r2
0x0016e6d8: c3a01001    movgt        r1, #1
0x0016e6dc: c5801008    strgt        r1, [r0, #0x8]
0x0016e6e0: e5900008    ldr          r0, [r0, #0x8]
0x0016e6e4: e12fff1e    bx           lr
0x0016e6e8: 00000000    .word        0x00000000
0x0016e6ec: 3fe00000    .word        0x3fe00000
0x0016e6f0: 004eb41c    .word        0x004eb41c
```

### Equivalence proof

1. VFP register bit flow: `vldr` loads raw 32-bit words into `s0` (`vfp[0]`), `d1` (`vfp[2..3] = 0.5`), and `s1` (`vfp[1]`) without subnormal flushing. `vfp_set_d` and `vfp_apply_d(0, ...)` honor `FPSCR_FZ` identically to the generated VFP runtime helpers, and `vfp_to_s32` implements ARM `vcvt.s32.f64` round-toward-zero with saturation (`NaN -> 0`, `>= 2^31 - 1 -> 0x7FFFFFFF`, `<= -2^31 -> 0x80000000`).
2. Signed threshold check: `decode_arm_cmp(ctx, elapsed, duration)` sets `NZCV`, and `C_GT` (`!Z && N == V`) transitions `[self + 0x08]` from `2` to `1` strictly when `(int32_t)elapsed > (int32_t)duration`, returning the reloaded `[self + 0x08]` in `r0`.

## 4. `camp::talk::<unnamed>::Message::statePreRevealWait` (`0x00413650`)

### Subsystem context

`camp::talk::<unnamed>::Message` drives dialogue boxes through a C++ pointer-to-member-function (PMF) table at `0x004B1DC4..0x004B1E00`, located immediately before `TextSpeedTable` (`{300, 450, 600, 750, 900}` at `0x004B1E10`, referenced via PC-relative literal pools at `0x00412B94` in `Message::startPage` `0x00412894` and `0x00413640` in `Message::update` `0x004132A8`). When a page begins, `Message::startPage` loads `TextSpeedTable[g_TextSpeedIdx]` (`0x004FD410`) into `this->char_delay` (`+0x94`) and sets `this->state_pfn` (`+0x64..+0x68`) to `{0x00413650, 0}`. `0x00413650` counts 3 frames in `this->state_ticks` (`+0x6C`) before installing `{0x004116D0, 0}` (`&Message::stateRevealChars`) from `0x004B1DE4 + 0x14 = 0x004B1DF8`.

### Original ARMv6K disassembly (`0x00413650` .. `0x0041367F`)

```arm
0x00413650: e590106c    ldr   r1, [r0, #0x6c]
0x00413654: e2811001    add   r1, r1, #1
0x00413658: e3510003    cmp   r1, #3
0x0041365c: e580106c    str   r1, [r0, #0x6c]
0x00413660: ba000004    blt   0x00413678
0x00413664: e59f3010    ldr   r3, [pc, #0x10]       ; [0x0041367c] = 0x004b1de4
0x00413668: e3a01000    mov   r1, #0
0x0041366c: e1c321d4    ldrd  r2, r3, [r3, #0x14]   ; [0x004b1df8] = {0x004116d0, 0}
0x00413670: e580106c    str   r1, [r0, #0x6c]
0x00413674: e1c026f4    strd  r2, r3, [r0, #0x64]
0x00413678: e12fff1e    bx    lr
0x0041367c: 004b1de4    .word 0x004b1de4
```

### Equivalence proof and `DECODE_MOD_FAST_TEXT`

1. Default mode (`DECODE_MOD_FAST_TEXT` undefined): `ticks = [r0 + 0x6C] + 1` is compared against `3` (`decode_arm_cmp(ctx, ticks, 3u)`) and written to `[r0 + 0x6C]`. When `(int32_t)ticks < 3` (`C_LT`), `r0`, `r2`, and `r3` stay untouched and `r1 = ticks`. When `(int32_t)ticks >= 3`, `{pfn_lo, pfn_hi}` are read from `0x004B1DF8..0x004B1DFC`, `[r0 + 0x6C]` is cleared to `0`, `{pfn_lo, pfn_hi}` are stored to `[r0 + 0x64..0x68]`, and `r1 = 0, r2 = pfn_lo, r3 = pfn_hi`.
2. Optional `DECODE_MOD_FAST_TEXT` mode: Transitions on tick `1`, divides `this->char_delay` (`+0x94`) by `3` (`{300, 450, 600, 750, 900}` -> `{100, 150, 200, 250, 300}` using `SaveState.text_speed_index` at `0x004FD410`), and patches `0x004B1E10` in-place only if `WRITE_PAGES(ctx)[0x004B1]` is non-null so read-only `.rodata` mappings never fault.
