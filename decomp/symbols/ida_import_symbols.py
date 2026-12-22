#!/usr/bin/env python3
"""IDA Pro 9.x symbol, C++ RTTI, and vtable importer for Re:Code (P10_EXE / CTR-P-ADJJ).

Run inside IDA Pro 9.x (File -> Script file...) after loading `P10_EXE` mapped at `0x00100000`.
Reads `rtti_classes_3ds.json` and `functions_3ds.sym` from the same directory as this script.
"""

from pathlib import Path
import json

import ida_bytes
import ida_funcs
import ida_name
import ida_segment
import ida_typeinf
import idc


def _set_arm_or_thumb(ea: int, is_thumb: bool) -> None:
    idc.split_sreg_range(ea, "T", 1 if is_thumb else 0, idc.SR_user)


def _ensure_vtable_udt(struct_name: str, slot_names: list[str]) -> ida_typeinf.tinfo_t | None:
    udt = ida_typeinf.udt_type_data_t()
    void_fn_ptr = ida_typeinf.tinfo_t()
    if not ida_typeinf.parse_decl(void_fn_ptr, None, "void (*)(void);", ida_typeinf.PT_SIL):
        void_fn_ptr.create_ptr(ida_typeinf.tinfo_t(ida_typeinf.BT_VOID))

    for idx, s_name in enumerate(slot_names):
        udm = ida_typeinf.udt_member_t()
        udm.name = s_name
        udm.type = void_fn_ptr
        udm.offset = idx * 32  # bits
        udm.size = 32
        udt.push_back(udm)

    ti = ida_typeinf.tinfo_t()
    if ti.create_udt(udt, ida_typeinf.BTF_STRUCT):
        ti.set_named_type(None, struct_name, ida_typeinf.NTF_REPLACE)
        named = ida_typeinf.tinfo_t()
        if named.get_named_type(None, struct_name):
            return named
    return None


def main() -> None:
    here = Path(__file__).resolve().parent
    sym_path = here / "functions_3ds.sym"
    rtti_path = here / "rtti_classes_3ds.json"

    func_count = 0
    with sym_path.open("r", encoding="utf-8") as f:
        for raw_line in f:
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(None, 3)
            if len(parts) < 4:
                continue
            ea = int(parts[0], 16)
            is_thumb = parts[1].upper() == "THUMB"
            name = parts[3]
            if ida_segment.getseg(ea) is None:
                continue
            _set_arm_or_thumb(ea, is_thumb)
            ida_funcs.add_func(ea)
            if not name.startswith("sub_"):
                ida_name.set_name(ea, name, ida_name.SN_NOWARN | ida_name.SN_NOCHECK | ida_name.SN_FORCE)
            func_count += 1

    rtti_doc = json.loads(rtti_path.read_text(encoding="utf-8"))
    vt_count = 0
    for cls in rtti_doc.get("classes", []):
        demangled = cls["demangled_name"]
        ident = cls["symbol_ident"]
        src_file = cls.get("source_file") or "unknown TU"
        ti_ea = int(cls["type_info_va"], 16)
        if ida_segment.getseg(ti_ea) is not None:
            ida_name.set_name(ti_ea, f"__ZTI_{ident}", ida_name.SN_NOWARN | ida_name.SN_FORCE)
            idc.set_cmt(ti_ea, f"typeinfo for {demangled} ({src_file})", 1)

        for vt_idx, vt in enumerate(cls.get("vtables", [])):
            vt_ea = int(vt["vtable_va"], 16)
            vptr_ea = int(vt["address_point_va"], 16)
            ott = vt["offset_to_top"]
            if ida_segment.getseg(vt_ea) is None:
                continue
            suffix = "" if vt["is_primary"] and vt_idx == 0 else f"__subvt_m{abs(ott):X}"
            vt_sym = f"__ZTV_{ident}{suffix}"
            ida_bytes.create_dword(vt_ea, 8)
            ida_name.set_name(vptr_ea, vt_sym, ida_name.SN_NOWARN | ida_name.SN_FORCE)
            idc.set_cmt(
                vptr_ea,
                f"vtable for {demangled} (offset_to_top={ott}, source={src_file})",
                1,
            )

            slot_names = []
            for slot in vt.get("slots", []):
                s_ea = int(slot["slot_va"], 16)
                ida_bytes.create_dword(s_ea, 4)
                slot_names.append(f"vfn_{slot['slot_index']:02d}")

            if slot_names:
                udt_ti = _ensure_vtable_udt(f"{ident}{suffix}_vtbl", slot_names)
                if udt_ti is not None:
                    ida_typeinf.apply_tinfo(vptr_ea, udt_ti, ida_typeinf.TINFO_DEFINITE)
            vt_count += 1

    print(f"[Re:Code] Applied {func_count} functions and {vt_count} RTTI vtables in IDA.")


if __name__ == "__main__":
    main()
