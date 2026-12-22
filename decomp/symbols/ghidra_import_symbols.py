# Ghidra symbol, C++ RTTI, and vtable importer for Re:Code (P10_EXE / CTR-P-ADJJ).
# @category Re:Code
# @runtime PyGhidra
# ruff: noqa: F821

import json
from pathlib import Path
from typing import TYPE_CHECKING, Any

from ghidra.program.model.data import (
    CategoryPath,
    DataUtilities,
    PointerDataType,
    StructureDataType,
    VoidDataType,
)
from ghidra.program.model.symbol import SourceType
from java.math import BigInteger

if TYPE_CHECKING:
    currentProgram: Any
    sourceFile: Any

    def createFunction(entryPoint: Any, name: str | None) -> Any: ...
    def disassemble(restrictedAddress: Any) -> bool: ...


def _to_addr(va):
    return currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(va)


def _set_thumb_mode(addr, is_thumb):
    tmode_reg = currentProgram.getProgramContext().getRegister("TMode")
    if tmode_reg is not None:
        val = BigInteger.ONE if is_thumb else BigInteger.ZERO
        currentProgram.getProgramContext().setValue(tmode_reg, addr, addr, val)


def run():
    here = Path(sourceFile.getAbsolutePath()).resolve().parent
    sym_path = here / "functions_3ds.sym"
    rtti_path = here / "rtti_classes_3ds.json"

    sym_table = currentProgram.getSymbolTable()
    func_mgr = currentProgram.getFunctionManager()
    dtm = currentProgram.getDataTypeManager()
    listing = currentProgram.getListing()
    cat = CategoryPath("/RecoveredRTTI")
    void_ptr = PointerDataType(VoidDataType.dataType, 4, dtm)

    func_count = 0
    with open(str(sym_path), "r", encoding="utf-8") as f:
        for raw_line in f:
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            parts = line.split(None, 3)
            if len(parts) < 4:
                continue
            va = int(parts[0], 16)
            is_thumb = parts[1].upper() == "THUMB"
            name = parts[3]
            addr = _to_addr(va)
            if currentProgram.getMemory().getBlock(addr) is None:
                continue
            _set_thumb_mode(addr, is_thumb)
            disassemble(addr)
            fn = func_mgr.getFunctionAt(addr)
            if fn is None:
                fn = createFunction(addr, None)
            if not name.startswith("sub_"):
                if "::" in name:
                    ns_name, short_fn = name.rsplit("::", 1)
                    ns = sym_table.getOrCreateNameSpace(
                        currentProgram.getGlobalNamespace(), ns_name, SourceType.IMPORTED
                    )
                    if fn is not None:
                        fn.setParentNamespace(ns)
                        fn.setName(short_fn, SourceType.IMPORTED)
                    else:
                        sym_table.createLabel(addr, short_fn, ns, SourceType.IMPORTED)
                else:
                    if fn is not None:
                        fn.setName(name, SourceType.IMPORTED)
                    else:
                        sym_table.createLabel(addr, name, SourceType.IMPORTED)
            func_count += 1

    with open(str(rtti_path), "r", encoding="utf-8") as f:
        rtti_doc = json.load(f)

    vt_count = 0
    for cls in rtti_doc.get("classes", []):
        demangled = cls["demangled_name"]
        ident = cls["symbol_ident"]
        src_file = cls.get("source_file") or "unknown TU"
        ti_addr = _to_addr(int(cls["type_info_va"], 16))
        if currentProgram.getMemory().getBlock(ti_addr) is not None:
            sym_table.createLabel(ti_addr, "__ZTI_" + ident, SourceType.IMPORTED)
            listing.setComment(ti_addr, listing.PLATE_COMMENT, "typeinfo for %s (%s)" % (demangled, src_file))

        for vt_idx, vt in enumerate(cls.get("vtables", [])):
            vptr_va = int(vt["address_point_va"], 16)
            ott = vt["offset_to_top"]
            vptr_addr = _to_addr(vptr_va)
            if currentProgram.getMemory().getBlock(vptr_addr) is None:
                continue
            suffix = "" if vt["is_primary"] and vt_idx == 0 else ("__subvt_m%X" % abs(ott))
            sym_table.createLabel(vptr_addr, "__ZTV_" + ident + suffix, SourceType.IMPORTED)
            listing.setComment(
                vptr_addr,
                listing.PLATE_COMMENT,
                "vtable for %s (offset_to_top=%d, source=%s)" % (demangled, ott, src_file),
            )
            slots = vt.get("slots", [])
            if slots:
                st = StructureDataType(cat, ident + suffix + "_vtbl", 0, dtm)
                for s in slots:
                    st.add(void_ptr, 4, "vfn_%02d" % s["slot_index"], None)
                resolved = dtm.addDataType(st, None)
                DataUtilities.createData(
                    currentProgram,
                    vptr_addr,
                    resolved,
                    -1,
                    False,
                    DataUtilities.ClearDataMode.CLEAR_ALL_CONFLICT_DATA,
                )
            vt_count += 1

    print(f"[Re:Code] Applied {func_count} functions and {vt_count} RTTI vtables in Ghidra.")


run()
