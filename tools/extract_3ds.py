#!/usr/bin/env python3
"""Nintendo 3DS NCSD / NCCH / ExHeader / ExeFS / RomFS / DVLB extractor.

Designed for Digimon World Re:Digitize Decode (CTR-P-ADJJ, P10_EXE engine),
using only the Python 3 standard library.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import struct
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import BinaryIO

DEFAULT_ROM_NAME = "Digimon World Re-Digitize Decode (Japan).3ds"
SELECTIVE_ROMFS_PATHS = (
    "library/shaders.bin",
    "library/font.img",
    "library/library.version",
    "ARCVINFO.BIN",
)

SMDH_LANGUAGES = (
    "Japanese",
    "English",
    "French",
    "German",
    "Italian",
    "Spanish",
    "Simplified_Chinese",
    "Korean",
    "Dutch",
    "Portuguese",
    "Russian",
    "Traditional_Chinese",
)

DVLE_OUTPUT_SEMANTICS = {
    0: "position",
    1: "normalquat",
    2: "color",
    3: "texcoord0",
    4: "texcoord0w",
    5: "texcoord1",
    6: "texcoord2",
    8: "view",
    9: "dummy",
}


class FormatError(ValueError):
    """Raised when a 3DS container or shader binary is malformed."""


class EncryptionError(FormatError):
    """Raised when an NCCH partition is encrypted (NoCrypto flag not set)."""


@dataclass(frozen=True)
class NcsdPartitionEntry:
    index: int
    fs_type: int
    crypt_type: int
    offset: int
    size: int


@dataclass(frozen=True)
class NcsdHeader:
    size_bytes: int
    media_id: str
    partitions: list[NcsdPartitionEntry]


@dataclass(frozen=True)
class NcchHeader:
    offset: int
    content_size: int
    partition_id: str
    maker_code: str
    version: int
    program_id: str
    product_code: str
    exheader_hash: str
    exheader_size: int
    flags_hex: str
    media_unit_size: int
    no_crypto: bool
    fixed_crypto_key: bool
    no_romfs: bool
    plain_offset: int
    plain_size: int
    logo_offset: int
    logo_size: int
    exefs_offset: int
    exefs_size: int
    exefs_hash_region_size: int
    exefs_superblock_hash: str
    romfs_offset: int
    romfs_size: int
    romfs_hash_region_size: int
    romfs_superblock_hash: str


@dataclass(frozen=True)
class SegmentInfo:
    name: str
    address: int
    num_max_pages: int
    page_bytes: int
    code_size: int
    end_address: int
    code_bin_offset: int


@dataclass(frozen=True)
class ExHeaderInfo:
    application_title: str
    compress_exefs_code: bool
    sd_application: bool
    remaster_version: int
    text: SegmentInfo
    rodata: SegmentInfo
    data: SegmentInfo
    bss_address: int
    bss_size: int
    bss_end_address: int
    stack_size: int
    save_data_size: int
    jump_id: str
    dependencies: list[str]
    aci_program_id: str
    core_version: int
    ideal_processor: int
    affinity_mask: int
    old3ds_system_mode: int
    thread_priority: int
    services: list[str]
    kernel_capabilities: dict[str, object]


@dataclass(frozen=True)
class ExefsFileEntry:
    index: int
    name: str
    offset_in_exefs_data: int
    rom_offset: int
    size: int
    expected_sha256: str


@dataclass(frozen=True)
class RomfsFileEntry:
    path: str
    data_offset: int
    rom_offset: int
    size: int


@dataclass(frozen=True)
class RomfsMetadata:
    rom_offset: int
    ivfc_version: int
    master_hash_size: int
    level1_logical_offset: int
    level1_size: int
    level1_block_size: int
    level2_logical_offset: int
    level2_size: int
    level2_block_size: int
    level3_logical_offset: int
    level3_rom_offset: int
    level3_size: int
    level3_block_size: int
    file_data_rom_offset: int
    directories: list[str]
    files: list[RomfsFileEntry]


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_ncsd(f: BinaryIO) -> NcsdHeader:
    f.seek(0, 2)
    file_size = f.tell()
    if file_size < 0x200:
        raise FormatError(f"File too small to contain an NCSD header ({file_size} bytes)")
    f.seek(0x100)
    hdr = f.read(0x100)
    if hdr[:4] != b"NCSD":
        raise FormatError(f"Invalid NCSD magic at 0x100: {hdr[:4]!r}")
    size_units = struct.unpack_from("<I", hdr, 0x04)[0]
    media_id = struct.unpack_from("<Q", hdr, 0x08)[0]
    partitions: list[NcsdPartitionEntry] = []
    for idx in range(8):
        fs_type = hdr[0x10 + idx]
        crypt_type = hdr[0x18 + idx]
        poff_u, psize_u = struct.unpack_from("<II", hdr, 0x20 + idx * 8)
        if psize_u == 0:
            continue
        poff = poff_u * 0x200
        psize = psize_u * 0x200
        if poff + psize > file_size:
            raise FormatError(
                f"NCSD partition {idx} (0x{poff:x}+0x{psize:x}) exceeds ROM size 0x{file_size:x}"
            )
        partitions.append(NcsdPartitionEntry(idx, fs_type, crypt_type, poff, psize))
    if not partitions or partitions[0].index != 0:
        raise FormatError("NCSD image does not contain Partition 0")
    return NcsdHeader(
        size_bytes=size_units * 0x200,
        media_id=f"0x{media_id:016x}",
        partitions=partitions,
    )


def parse_ncch(f: BinaryIO, ncch_offset: int) -> NcchHeader:
    f.seek(ncch_offset)
    hdr = f.read(0x200)
    if len(hdr) != 0x200 or hdr[0x100:0x104] != b"NCCH":
        raise FormatError(f"Invalid NCCH magic at 0x{ncch_offset + 0x100:x}: {hdr[0x100:0x104]!r}")
    content_units = struct.unpack_from("<I", hdr, 0x104)[0]
    partition_id = struct.unpack_from("<Q", hdr, 0x108)[0]
    maker_code = hdr[0x110:0x112].decode("ascii", errors="replace")
    version = struct.unpack_from("<H", hdr, 0x112)[0]
    program_id = struct.unpack_from("<Q", hdr, 0x118)[0]
    product_code = hdr[0x150:0x160].rstrip(b"\0").decode("ascii", errors="replace")
    exheader_hash = hdr[0x160:0x180].hex()
    exheader_size = struct.unpack_from("<I", hdr, 0x180)[0]
    flags = hdr[0x188:0x190]
    unit_size = 1 << (9 + flags[6])
    flag7 = flags[7]
    no_crypto = bool(flag7 & 0x04)
    fixed_key = bool(flag7 & 0x01)
    no_romfs = bool(flag7 & 0x02)
    if not no_crypto:
        raise EncryptionError(
            f"NCCH at 0x{ncch_offset:x} ({product_code}) is encrypted "
            f"(flags[7]=0x{flag7:02x}; NoCrypto bit 0x04 is not set). "
            f"Provide a decrypted .3ds image."
        )

    plain_off, plain_sz = struct.unpack_from("<II", hdr, 0x190)
    logo_off, logo_sz = struct.unpack_from("<II", hdr, 0x198)
    exefs_off, exefs_sz, exefs_hash_sz = struct.unpack_from("<III", hdr, 0x1A0)
    romfs_off, romfs_sz, romfs_hash_sz = struct.unpack_from("<III", hdr, 0x1B0)
    exefs_sb_hash = hdr[0x1C0:0x1E0].hex()
    romfs_sb_hash = hdr[0x1E0:0x200].hex()

    return NcchHeader(
        offset=ncch_offset,
        content_size=content_units * unit_size,
        partition_id=f"0x{partition_id:016x}",
        maker_code=maker_code,
        version=version,
        program_id=f"0x{program_id:016x}",
        product_code=product_code,
        exheader_hash=exheader_hash,
        exheader_size=exheader_size,
        flags_hex=flags.hex(),
        media_unit_size=unit_size,
        no_crypto=no_crypto,
        fixed_crypto_key=fixed_key,
        no_romfs=no_romfs,
        plain_offset=ncch_offset + plain_off * unit_size if plain_sz else 0,
        plain_size=plain_sz * unit_size,
        logo_offset=ncch_offset + logo_off * unit_size if logo_sz else 0,
        logo_size=logo_sz * unit_size,
        exefs_offset=ncch_offset + exefs_off * unit_size if exefs_sz else 0,
        exefs_size=exefs_sz * unit_size,
        exefs_hash_region_size=exefs_hash_sz * unit_size,
        exefs_superblock_hash=exefs_sb_hash,
        romfs_offset=ncch_offset + romfs_off * unit_size if romfs_sz else 0,
        romfs_size=romfs_sz * unit_size,
        romfs_hash_region_size=romfs_hash_sz * unit_size,
        romfs_superblock_hash=romfs_sb_hash,
    )


def _decode_arm11_kernel_caps(descriptors: list[int]) -> dict[str, object]:
    svcs: list[int] = []
    svc_masks: dict[str, str] = {}
    interrupts: list[int] = []
    memory_mappings: list[dict[str, object]] = []
    io_mappings: list[str] = []
    kernel_release_version: str | None = None
    handle_table_size: int | None = None
    kernel_flags: dict[str, object] | None = None

    idx = 0
    while idx < len(descriptors):
        desc = descriptors[idx]
        idx += 1
        if desc == 0xFFFFFFFF:
            continue
        if (desc >> 28) == 0xE:
            for shift in (0, 7, 14, 21):
                irq = (desc >> shift) & 0x7F
                if irq:
                    interrupts.append(irq)
        elif (desc >> 27) == 0x1E:
            table_idx = (desc >> 24) & 0x7
            mask = desc & 0x00FFFFFF
            svc_masks[str(table_idx)] = f"0x{mask:06x}"
            for bit in range(24):
                if mask & (1 << bit):
                    svcs.append(table_idx * 24 + bit)
        elif (desc >> 25) == 0x7E:
            major = (desc >> 8) & 0xFF
            minor = desc & 0xFF
            kernel_release_version = f"{major}.{minor}"
        elif (desc >> 24) == 0xFE:
            handle_table_size = desc & 0x7FFFF
        elif (desc >> 23) == 0x1FE:
            mem_type_code = (desc >> 8) & 0xF
            mem_types = {1: "APPLICATION", 2: "SYSTEM", 3: "BASE"}
            kernel_flags = {
                "raw": f"0x{desc:08x}",
                "allow_debug": bool(desc & (1 << 0)),
                "force_debug": bool(desc & (1 << 1)),
                "allow_non_alphanum": bool(desc & (1 << 2)),
                "shared_page_writing": bool(desc & (1 << 3)),
                "privilege_priority": bool(desc & (1 << 4)),
                "allow_main_args": bool(desc & (1 << 5)),
                "shared_device_mem": bool(desc & (1 << 6)),
                "runnable_on_sleep": bool(desc & (1 << 7)),
                "memory_type": mem_types.get(mem_type_code, f"UNKNOWN({mem_type_code})"),
                "special_memory": bool(desc & (1 << 12)),
                "access_core2": bool(desc & (1 << 13)),
            }
        elif (desc >> 21) == 0x7FC:
            # 9 leading ones (0b11111111100... or 0b11111111101...): paired static range
            start_page = desc & 0xFFFFF
            ro_flag = bool(desc & (1 << 20))
            if idx < len(descriptors) and (descriptors[idx] >> 21) == 0x7FC:
                end_desc = descriptors[idx]
                idx += 1
                end_page = end_desc & 0xFFFFF
                memory_mappings.append(
                    {
                        "start": f"0x{start_page << 12:08x}",
                        "end": f"0x{end_page << 12:08x}",
                        "read_only": ro_flag,
                    }
                )
            else:
                io_mappings.append(f"0x{start_page << 12:08x}")
        elif (desc >> 20) == 0xFFE:
            page = desc & 0xFFFFF
            io_mappings.append(f"0x{page << 12:08x}")

    return {
        "kernel_release_version": kernel_release_version,
        "handle_table_size": handle_table_size,
        "kernel_flags": kernel_flags,
        "svc_masks": svc_masks,
        "allowed_svcs": sorted(svcs),
        "memory_mappings": memory_mappings,
        "io_mappings": io_mappings,
        "interrupts": interrupts,
    }


def parse_exheader(exhdr_bytes: bytes, expected_hash_hex: str | None = None) -> ExHeaderInfo:
    if len(exhdr_bytes) < 0x400:
        raise FormatError(f"ExHeader too short ({len(exhdr_bytes)} bytes, expected >= 0x400)")
    if expected_hash_hex is not None:
        actual = sha256_hex(exhdr_bytes[:0x400])
        if actual != expected_hash_hex:
            raise FormatError(
                f"ExHeader SHA-256 mismatch: expected {expected_hash_hex}, got {actual}"
            )

    title = exhdr_bytes[0x00:0x08].rstrip(b"\0").decode("ascii", errors="replace")
    sci_flags = exhdr_bytes[0x0D]
    remaster_ver = struct.unpack_from("<H", exhdr_bytes, 0x0E)[0]

    t_addr, t_pages, t_size, stack_sz = struct.unpack_from("<4I", exhdr_bytes, 0x10)
    r_addr, r_pages, r_size, _ = struct.unpack_from("<4I", exhdr_bytes, 0x20)
    d_addr, d_pages, d_size, bss_sz = struct.unpack_from("<4I", exhdr_bytes, 0x30)

    text_seg = SegmentInfo(
        name=".text",
        address=t_addr,
        num_max_pages=t_pages,
        page_bytes=t_pages * 0x1000,
        code_size=t_size,
        end_address=t_addr + t_size,
        code_bin_offset=0,
    )
    ro_seg = SegmentInfo(
        name=".rodata",
        address=r_addr,
        num_max_pages=r_pages,
        page_bytes=r_pages * 0x1000,
        code_size=r_size,
        end_address=r_addr + r_size,
        code_bin_offset=text_seg.page_bytes,
    )
    data_seg = SegmentInfo(
        name=".data",
        address=d_addr,
        num_max_pages=d_pages,
        page_bytes=d_pages * 0x1000,
        code_size=d_size,
        end_address=d_addr + d_size,
        code_bin_offset=text_seg.page_bytes + ro_seg.page_bytes,
    )
    bss_addr = d_addr + data_seg.page_bytes

    deps: list[str] = []
    for i in range(48):
        dep_id = struct.unpack_from("<Q", exhdr_bytes, 0x40 + i * 8)[0]
        if dep_id != 0:
            deps.append(f"0x{dep_id:016x}")

    save_data_size, jump_id = struct.unpack_from("<QQ", exhdr_bytes, 0x1C0)

    # ACI0 begins at 0x200
    aci_prog_id, core_ver = struct.unpack_from("<QI", exhdr_bytes, 0x200)
    flag0 = exhdr_bytes[0x20E]
    priority = exhdr_bytes[0x20F]
    ideal_proc = flag0 & 0x3
    affinity_mask = (flag0 >> 2) & 0x3
    old3ds_sysmode = (flag0 >> 4) & 0xF

    # Service Access Control: up to 34 x 8-byte ASCII entries at 0x250..0x360
    services: list[str] = []
    for i in range(34):
        raw_svc = exhdr_bytes[0x250 + i * 8 : 0x258 + i * 8].rstrip(b"\0")
        if raw_svc:
            services.append(raw_svc.decode("ascii", errors="replace"))

    # ARM11 Kernel Capabilities: 28 x u32 descriptors at 0x370..0x3E0
    kcap_descs = list(struct.unpack_from("<28I", exhdr_bytes, 0x370))
    kernel_caps = _decode_arm11_kernel_caps(kcap_descs)
    arm9_desc = exhdr_bytes[0x3F0:0x3FF]
    arm9_ver = exhdr_bytes[0x3FF]
    kernel_caps["arm9_access_control_hex"] = arm9_desc.hex()
    kernel_caps["arm9_descriptor_version"] = arm9_ver

    return ExHeaderInfo(
        application_title=title,
        compress_exefs_code=bool(sci_flags & 0x01),
        sd_application=bool(sci_flags & 0x02),
        remaster_version=remaster_ver,
        text=text_seg,
        rodata=ro_seg,
        data=data_seg,
        bss_address=bss_addr,
        bss_size=bss_sz,
        bss_end_address=bss_addr + bss_sz,
        stack_size=stack_sz,
        save_data_size=save_data_size,
        jump_id=f"0x{jump_id:016x}",
        dependencies=deps,
        aci_program_id=f"0x{aci_prog_id:016x}",
        core_version=core_ver,
        ideal_processor=ideal_proc,
        affinity_mask=affinity_mask,
        old3ds_system_mode=old3ds_sysmode,
        thread_priority=priority,
        services=services,
        kernel_capabilities=kernel_caps,
    )


def parse_plain_region(data: bytes) -> list[str]:
    tags: list[str] = []
    for part in data.split(b"\0"):
        if part:
            tags.append(part.decode("ascii", errors="replace"))
    return tags


def parse_exefs(
    f: BinaryIO, exefs_offset: int, exefs_size: int, expected_sb_hash: str | None = None, sb_size: int = 0x200
) -> list[ExefsFileEntry]:
    if exefs_size < 0x200:
        raise FormatError(f"ExeFS size too small (0x{exefs_size:x})")
    f.seek(exefs_offset)
    hdr = f.read(0x200)
    if expected_sb_hash is not None and sb_size >= 0x200:
        f.seek(exefs_offset)
        actual_sb = sha256_hex(f.read(sb_size))
        if actual_sb != expected_sb_hash:
            raise FormatError(
                f"ExeFS superblock SHA-256 mismatch: expected {expected_sb_hash}, got {actual_sb}"
            )

    entries: list[ExefsFileEntry] = []
    data_base = exefs_offset + 0x200
    for idx in range(10):
        raw_name = hdr[idx * 16 : idx * 16 + 8].rstrip(b"\0")
        eoff, esize = struct.unpack_from("<II", hdr, idx * 16 + 8)
        if esize == 0 and not raw_name:
            continue
        name = raw_name.decode("ascii", errors="replace")
        if 0x200 + eoff + esize > exefs_size:
            raise FormatError(f"ExeFS entry {name!r} runs past ExeFS end")
        hash_slot = 0xC0 + (9 - idx) * 32
        expected_hash = hdr[hash_slot : hash_slot + 32].hex()
        entries.append(
            ExefsFileEntry(
                index=idx,
                name=name,
                offset_in_exefs_data=eoff,
                rom_offset=data_base + eoff,
                size=esize,
                expected_sha256=expected_hash,
            )
        )
    return entries


def blz_decompress(compressed: bytes) -> bytes:
    """Decompress Nintendo 3DS backward LZSS (BLZ) ExeFS .code buffer."""
    comp_len = len(compressed)
    if comp_len < 8:
        raise FormatError(f"BLZ input too short ({comp_len} bytes)")
    inc_size = struct.unpack_from("<I", compressed, comp_len - 4)[0]
    if inc_size == 0:
        return compressed
    hdr_and_comp = struct.unpack_from("<I", compressed, comp_len - 8)[0]
    hdr_size = (hdr_and_comp >> 24) & 0xFF
    coded_size = hdr_and_comp & 0x00FFFFFF
    if hdr_size < 8 or hdr_size > 12 or coded_size > comp_len or coded_size < hdr_size:
        raise FormatError(
            f"Malformed BLZ footer: hdr_size={hdr_size}, coded_size=0x{coded_size:x}, len=0x{comp_len:x}"
        )

    total_size = comp_len + inc_size
    prefix_len = comp_len - coded_size
    out = bytearray(total_size)
    if prefix_len:
        out[:prefix_len] = compressed[:prefix_len]

    src = comp_len - hdr_size
    src_stop = prefix_len
    dst = total_size

    while dst > prefix_len:
        if src <= src_stop:
            raise FormatError(
                f"BLZ stream exhausted early at dst=0x{dst:x} (expected 0x{prefix_len:x})"
            )
        src -= 1
        flags = compressed[src]
        for _ in range(8):
            if dst <= prefix_len:
                break
            if flags & 0x80:
                if src - 2 < src_stop:
                    raise FormatError("BLZ truncated 16-bit backreference")
                src -= 2
                pair = (compressed[src + 1] << 8) | compressed[src]
                length = (pair >> 12) + 3
                disp = (pair & 0x0FFF) + 3
                ref = dst + disp
                if ref > total_size or dst - length < prefix_len:
                    raise FormatError(
                        f"BLZ backreference out of bounds (dst=0x{dst:x}, len={length}, disp={disp})"
                    )
                if disp >= length:
                    out[dst - length : dst] = out[ref - length : ref]
                    dst -= length
                else:
                    for _ in range(length):
                        dst -= 1
                        ref -= 1
                        out[dst] = out[ref]
            else:
                if src - 1 < src_stop:
                    raise FormatError("BLZ truncated literal byte")
                src -= 1
                dst -= 1
                out[dst] = compressed[src]
            flags = (flags << 1) & 0xFF

    if dst != prefix_len:
        raise FormatError(f"BLZ decompressed stop mismatch: dst=0x{dst:x} != 0x{prefix_len:x}")
    return bytes(out)


def verify_code_segments(code_bytes: bytes, exhdr: ExHeaderInfo) -> dict[str, object]:
    expected_total = exhdr.text.page_bytes + exhdr.rodata.page_bytes + exhdr.data.page_bytes
    if len(code_bytes) != expected_total:
        raise FormatError(
            f"Decompressed .code size 0x{len(code_bytes):x} != expected page sum 0x{expected_total:x}"
        )

    segments_report: dict[str, object] = {}
    for seg in (exhdr.text, exhdr.rodata, exhdr.data):
        seg_end_in_file = seg.code_bin_offset + seg.code_size
        page_end_in_file = seg.code_bin_offset + seg.page_bytes
        if seg.code_size > seg.page_bytes:
            raise FormatError(
                f"Segment {seg.name} size 0x{seg.code_size:x} exceeds page allocation 0x{seg.page_bytes:x}"
            )
        tail = code_bytes[seg_end_in_file:page_end_in_file]
        zero_padded = all(b == 0 for b in tail)
        if not zero_padded:
            raise FormatError(f"Segment {seg.name} page alignment padding contains non-zero bytes")
        segments_report[seg.name] = {
            "vaddr_start": f"0x{seg.address:08x}",
            "vaddr_end": f"0x{seg.end_address:08x}",
            "code_size": seg.code_size,
            "code_size_hex": f"0x{seg.code_size:x}",
            "page_bytes": seg.page_bytes,
            "page_bytes_hex": f"0x{seg.page_bytes:x}",
            "code_bin_offset": f"0x{seg.code_bin_offset:x}",
            "sha256": sha256_hex(code_bytes[seg.code_bin_offset : seg_end_in_file]),
            "tail_zero_padded": zero_padded,
        }
    segments_report[".bss"] = {
        "vaddr_start": f"0x{exhdr.bss_address:08x}",
        "vaddr_end": f"0x{exhdr.bss_end_address:08x}",
        "size": exhdr.bss_size,
        "size_hex": f"0x{exhdr.bss_size:x}",
    }
    return segments_report


def parse_smdh(smdh_bytes: bytes) -> dict[str, object]:
    if len(smdh_bytes) < 0x2040 or smdh_bytes[:4] != b"SMDH":
        raise FormatError(f"Invalid SMDH icon header: magic={smdh_bytes[:4]!r}, len=0x{len(smdh_bytes):x}")
    version = struct.unpack_from("<H", smdh_bytes, 0x04)[0]
    titles: dict[str, dict[str, str]] = {}
    for idx in range(16):
        base = 0x08 + idx * 0x200
        short_desc = smdh_bytes[base : base + 0x80].decode("utf-16-le", errors="replace").rstrip("\0")
        long_desc = smdh_bytes[base + 0x80 : base + 0x180].decode("utf-16-le", errors="replace").rstrip("\0")
        publisher = smdh_bytes[base + 0x180 : base + 0x200].decode("utf-16-le", errors="replace").rstrip("\0")
        if short_desc or long_desc or publisher:
            lang_label = SMDH_LANGUAGES[idx] if idx < len(SMDH_LANGUAGES) else f"Slot_{idx}"
            titles[lang_label] = {
                "short_description": short_desc,
                "long_description": long_desc,
                "publisher": publisher,
            }

    ratings = list(smdh_bytes[0x2008:0x2018])
    region_lockout, match_maker_id, match_maker_bit_id, flags, eula_ver, _, optimal_frame, cec_id = (
        struct.unpack_from("<IIQIIHfI", smdh_bytes, 0x2018)
    )
    return {
        "version": version,
        "titles": titles,
        "cero_rating": ratings[0] & 0x7F if ratings[0] & 0x80 else None,
        "region_lockout": f"0x{region_lockout:08x}",
        "flags": f"0x{flags:08x}",
        "eula_version": f"{(eula_ver >> 8) & 0xFF}.{eula_ver & 0xFF}",
        "cec_id": f"0x{cec_id:08x}",
        "optimal_banner_frame": optimal_frame,
    }


def parse_romfs(
    f: BinaryIO,
    romfs_offset: int,
    romfs_size: int,
    expected_sb_hash: str | None = None,
    sb_size: int = 0x200,
) -> RomfsMetadata:
    if romfs_size < 0x1000:
        raise FormatError(f"RomFS too small (0x{romfs_size:x})")
    if expected_sb_hash is not None and sb_size >= 0x60:
        f.seek(romfs_offset)
        actual_sb = sha256_hex(f.read(sb_size))
        if actual_sb != expected_sb_hash:
            raise FormatError(
                f"RomFS superblock SHA-256 mismatch: expected {expected_sb_hash}, got {actual_sb}"
            )

    f.seek(romfs_offset)
    ivfc = f.read(0x60)
    if ivfc[:4] != b"IVFC":
        raise FormatError(f"Invalid RomFS IVFC magic at 0x{romfs_offset:x}: {ivfc[:4]!r}")
    ivfc_ver, master_hash_sz = struct.unpack_from("<II", ivfc, 0x04)
    l1_off, l1_sz, l1_blk = struct.unpack_from("<QQI", ivfc, 0x0C)
    l2_off, l2_sz, l2_blk = struct.unpack_from("<QQI", ivfc, 0x24)
    l3_off, l3_sz, l3_blk = struct.unpack_from("<QQI", ivfc, 0x3C)
    ivfc_hdr_sz = struct.unpack_from("<I", ivfc, 0x54)[0]

    l3_block_bytes = 1 << l3_blk
    # In NCCH RomFS, Level 3 sits immediately after the IVFC header + master hash aligned to l3_block_bytes.
    l3_rel_offset = (ivfc_hdr_sz + master_hash_sz + (l3_block_bytes - 1)) & ~(l3_block_bytes - 1)
    l3_rom_offset = romfs_offset + l3_rel_offset

    f.seek(l3_rom_offset)
    l3_hdr = f.read(0x28)
    if len(l3_hdr) != 0x28:
        raise FormatError("Truncated RomFS Level 3 header")
    (
        hdr_len,
        dir_hash_off,
        dir_hash_len,
        dir_meta_off,
        dir_meta_len,
        file_hash_off,
        file_hash_len,
        file_meta_off,
        file_meta_len,
        file_data_off,
    ) = struct.unpack("<10I", l3_hdr)
    if hdr_len != 0x28:
        raise FormatError(f"Unexpected RomFS Level 3 header length: 0x{hdr_len:x} (expected 0x28)")

    f.seek(l3_rom_offset + dir_meta_off)
    dir_meta = f.read(dir_meta_len)
    f.seek(l3_rom_offset + file_meta_off)
    file_meta = f.read(file_meta_len)

    directories: list[str] = []
    files: list[RomfsFileEntry] = []
    file_data_rom_base = l3_rom_offset + file_data_off

    def walk_dir(doff: int, prefix: str) -> None:
        if doff + 24 > len(dir_meta):
            raise FormatError(f"RomFS directory metadata offset 0x{doff:x} out of bounds")
        _, _, child_dir_off, child_file_off, _, name_len = struct.unpack_from("<6I", dir_meta, doff)
        dir_name = (
            dir_meta[doff + 24 : doff + 24 + name_len].decode("utf-16-le")
            if name_len
            else ""
        )
        cur_dir = f"{prefix}/{dir_name}".lstrip("/") if dir_name else prefix
        if cur_dir:
            directories.append(cur_dir)

        foff = child_file_off
        while foff != 0xFFFFFFFF:
            if foff + 32 > len(file_meta):
                raise FormatError(f"RomFS file metadata offset 0x{foff:x} out of bounds")
            _, f_sibling, data_off, data_len, _, fname_len = struct.unpack_from("<IIQQII", file_meta, foff)
            fname = file_meta[foff + 32 : foff + 32 + fname_len].decode("utf-16-le")
            rel_path = f"{cur_dir}/{fname}" if cur_dir else fname
            if file_data_off + data_off + data_len > l3_sz:
                raise FormatError(f"RomFS file {rel_path!r} exceeds Level 3 size")
            files.append(
                RomfsFileEntry(
                    path=rel_path,
                    data_offset=data_off,
                    rom_offset=file_data_rom_base + data_off,
                    size=data_len,
                )
            )
            foff = f_sibling

        cdoff = child_dir_off
        while cdoff != 0xFFFFFFFF:
            walk_dir(cdoff, cur_dir)
            _, cdoff, _, _, _, _ = struct.unpack_from("<6I", dir_meta, cdoff)

    walk_dir(0, "")
    directories.sort()
    files.sort(key=lambda item: item.path)

    return RomfsMetadata(
        rom_offset=romfs_offset,
        ivfc_version=ivfc_ver,
        master_hash_size=master_hash_sz,
        level1_logical_offset=l1_off,
        level1_size=l1_sz,
        level1_block_size=1 << l1_blk,
        level2_logical_offset=l2_off,
        level2_size=l2_sz,
        level2_block_size=1 << l2_blk,
        level3_logical_offset=l3_off,
        level3_rom_offset=l3_rom_offset,
        level3_size=l3_sz,
        level3_block_size=l3_block_bytes,
        file_data_rom_offset=file_data_rom_base,
        directories=directories,
        files=files,
    )


def decode_pica_float24(word: int) -> float:
    """Decode a 24-bit PICA200 floating-point value (1s + 7e bias 63 + 16m)."""
    word &= 0xFFFFFF
    sign = -1.0 if (word & 0x800000) else 1.0
    exp = (word >> 16) & 0x7F
    mant = word & 0xFFFF
    if exp == 0:
        return -0.0 if sign < 0 else 0.0
    if exp == 0x7F:
        return math.nan if mant else ( -math.inf if sign < 0 else math.inf )
    return sign * (1.0 + mant / 65536.0) * math.ldexp(1.0, exp - 63)


def _read_cstring(blob: bytes, offset: int) -> str:
    if offset >= len(blob):
        raise FormatError(f"DVLE symbol offset 0x{offset:x} out of range (0x{len(blob):x})")
    end = blob.index(b"\0", offset)
    return blob[offset:end].decode("ascii", errors="replace")


def _uniform_register_space(reg: int) -> str:
    if 0x00 <= reg <= 0x0F:
        return f"input_v{reg}"
    if 0x10 <= reg <= 0x6F:
        return f"float_c{reg - 0x10}"
    if 0x70 <= reg <= 0x73:
        return f"int_i{reg - 0x70}"
    if 0x78 <= reg <= 0x87:
        return f"bool_b{reg - 0x78}"
    return f"reg_0x{reg:02x}"


def parse_dvlb(dvlb_bytes: bytes, slot_index: int, kcap_offset: int) -> dict[str, object]:
    if len(dvlb_bytes) < 0x10 or dvlb_bytes[:4] != b"DVLB":
        raise FormatError(f"Shader slot {slot_index}: expected DVLB magic, got {dvlb_bytes[:4]!r}")
    dvle_count = struct.unpack_from("<I", dvlb_bytes, 0x04)[0]
    dvle_table_end = 0x08 + 4 * dvle_count
    if dvle_table_end + 0x28 > len(dvlb_bytes):
        raise FormatError(f"Shader slot {slot_index}: DVLB header truncated")
    dvle_offsets = struct.unpack_from(f"<{dvle_count}I", dvlb_bytes, 0x08)

    dvlp_off = dvle_table_end
    if dvlb_bytes[dvlp_off : dvlp_off + 4] != b"DVLP":
        raise FormatError(
            f"Shader slot {slot_index}: expected DVLP at 0x{dvlp_off:x}, got {dvlb_bytes[dvlp_off:dvlp_off+4]!r}"
        )
    (
        dvlp_ver,
        code_rel_off,
        code_word_count,
        opdesc_rel_off,
        opdesc_count,
        sym_rel_off,
    ) = struct.unpack_from("<6I", dvlb_bytes, dvlp_off + 4)

    code_abs = dvlp_off + code_rel_off
    code_bytes = dvlb_bytes[code_abs : code_abs + code_word_count * 4]
    if len(code_bytes) != code_word_count * 4:
        raise FormatError(f"Shader slot {slot_index}: DVLP code blob truncated")

    opdesc_abs = dvlp_off + opdesc_rel_off
    # Each operand descriptor entry in DVLP is 8 bytes (u32 opdesc_value, u32 reserved)
    opdescs = [
        f"0x{struct.unpack_from('<I', dvlb_bytes, opdesc_abs + 8 * i)[0]:08x}"
        for i in range(opdesc_count)
    ]

    dvles: list[dict[str, object]] = []
    for di, doff in enumerate(dvle_offsets):
        if doff + 0x40 > len(dvlb_bytes) or dvlb_bytes[doff : doff + 4] != b"DVLE":
            raise FormatError(f"Shader slot {slot_index} DVLE {di}: invalid DVLE offset 0x{doff:x}")
        (
            _,
            const_flags,
            shader_type,
            merge_flags,
            main_off_words,
            endmain_off_words,
            in_mask,
            out_mask,
            gs_mode,
            gs_fixed_start,
            gs_var_vtx,
            gs_fixed_vtx,
            const_off,
            const_cnt,
            lbl_off,
            lbl_cnt,
            out_off,
            out_cnt,
            uni_off,
            uni_cnt,
            sym_off,
            sym_sz,
        ) = struct.unpack_from("<4sHBBIIHHBBBB10I", dvlb_bytes, doff)

        sym_blob = dvlb_bytes[doff + sym_off : doff + sym_off + sym_sz]

        constants: list[dict[str, object]] = []
        for ci in range(const_cnt):
            cbase = doff + const_off + 20 * ci
            ctype, cid = struct.unpack_from("<HH", dvlb_bytes, cbase)
            raw_vals = struct.unpack_from("<4I", dvlb_bytes, cbase + 4)
            if ctype == 0:
                constants.append({"type": "bool", "register": f"b{cid}", "value": bool(raw_vals[0] & 1)})
            elif ctype == 1:
                ivec = [v & 0xFF for v in raw_vals]
                constants.append({"type": "ivec4", "register": f"i{cid}", "value": ivec})
            elif ctype == 2:
                fvec = [round(decode_pica_float24(v), 7) for v in raw_vals]
                constants.append({"type": "vec4", "register": f"c{cid}", "value": fvec})
            else:
                constants.append({"type": f"unknown({ctype})", "register": cid, "raw": list(raw_vals)})

        labels: list[dict[str, object]] = []
        for li in range(lbl_cnt):
            lbase = doff + lbl_off + 16 * li
            lid, lpoff, lpsz, lsym = struct.unpack_from("<4I", dvlb_bytes, lbase)
            labels.append(
                {
                    "id": lid & 0xFF,
                    "offset_words": lpoff,
                    "size_words": None if lpsz == 0xFFFFFFFF else lpsz,
                    "name": _read_cstring(sym_blob, lsym),
                }
            )

        outputs: list[dict[str, object]] = []
        for oi in range(out_cnt):
            obase = doff + out_off + 8 * oi
            otype, oreg, omask = struct.unpack_from("<HHB", dvlb_bytes, obase)
            comp = "".join(ch for bit, ch in enumerate("xyzw") if omask & (1 << bit))
            outputs.append(
                {
                    "semantic": DVLE_OUTPUT_SEMANTICS.get(otype, f"unknown({otype})"),
                    "type_id": otype,
                    "register": f"o{oreg}",
                    "mask": comp,
                }
            )

        uniforms: list[dict[str, object]] = []
        for ui in range(uni_cnt):
            ubase = doff + uni_off + 8 * ui
            usym_off, ustart, uend = struct.unpack_from("<IHH", dvlb_bytes, ubase)
            uniforms.append(
                {
                    "name": _read_cstring(sym_blob, usym_off),
                    "start_reg": ustart,
                    "end_reg": uend,
                    "start_binding": _uniform_register_space(ustart),
                    "end_binding": _uniform_register_space(uend),
                }
            )

        dvles.append(
            {
                "index": di,
                "offset_in_dvlb": f"0x{doff:x}",
                "shader_stage": "geometry" if shader_type == 1 else "vertex",
                "merge_flags": merge_flags,
                "const_flags": const_flags,
                "main_offset_words": main_off_words,
                "endmain_offset_words": endmain_off_words,
                "input_register_mask": f"0x{in_mask:04x}",
                "output_register_mask": f"0x{out_mask:04x}",
                "geometry_shader_mode": gs_mode if shader_type == 1 else None,
                "constants": constants,
                "labels": labels,
                "outputs": outputs,
                "uniforms": uniforms,
            }
        )

    return {
        "slot_index": slot_index,
        "offset_in_kcap": f"0x{kcap_offset:x}",
        "size": len(dvlb_bytes),
        "sha256": sha256_hex(dvlb_bytes),
        "dvle_count": dvle_count,
        "dvlp": {
            "version": f"0x{dvlp_ver:x}",
            "instruction_words": code_word_count,
            "instruction_bytes": len(code_bytes),
            "instruction_sha256": sha256_hex(code_bytes),
            "opdesc_count": opdesc_count,
            "opdescs": opdescs,
        },
        "dvles": dvles,
    }


def parse_shaders_bin(shaders_bytes: bytes) -> dict[str, object]:
    """Parse library/shaders.bin (MARV + KCAP wrapping 3DS DVLB shader binaries)."""
    marv_info: dict[str, object] | None = None
    body = shaders_bytes
    body_offset = 0

    if len(shaders_bytes) >= 0x20 and shaders_bytes[:4] == b"MARV":
        m_vals = struct.unpack_from("<7I", shaders_bytes, 4)
        marv_info = {
            "version": m_vals[0],
            "payload_size": m_vals[1],
            "alignment": m_vals[2],
            "extra_size": m_vals[3],
            "f5": m_vals[4],
            "f6": m_vals[5],
            "total_size": m_vals[6],
        }
        body = shaders_bytes[0x20:]
        body_offset = 0x20

    if len(body) >= 4 and body[:4] == b"DVLB":
        dvlb_entry = parse_dvlb(body, 0, 0)
        return {
            "container_type": "raw_dvlb",
            "file_size": len(shaders_bytes),
            "sha256": sha256_hex(shaders_bytes),
            "marv": marv_info,
            "dvlb_count": 1,
            "total_dvle_count": dvlb_entry["dvle_count"],
            "dvlbs": [dvlb_entry],
        }

    if len(body) < 0x20 or body[:4] != b"KCAP":
        raise FormatError(f"Unsupported shaders.bin payload magic at 0x{body_offset:x}: {body[:4]!r}")

    ver, ksize, kflags, kcount, kntypes, khsize, _ = struct.unpack_from("<7I", body, 4)
    if ver != 1 or khsize < 0x20 or khsize + 8 * kcount > len(body) or ksize > len(body):
        raise FormatError("Malformed KCAP header inside library/shaders.bin")

    header_tag = (
        body[0x20:khsize].rstrip(b"\0").decode("ascii", errors="replace")
        if khsize > 0x20
        else ""
    )
    dvlbs: list[dict[str, object]] = []
    total_dvles = 0
    total_inst_words = 0

    for idx in range(kcount):
        coff, csz = struct.unpack_from("<II", body, khsize + 8 * idx)
        if coff == 0 and csz == 0:
            continue
        if coff < khsize or coff + csz > len(body):
            raise FormatError(f"shaders.bin KCAP child {idx} out of bounds")
        dvlb = parse_dvlb(body[coff : coff + csz], idx, coff)
        total_dvles += int(dvlb["dvle_count"])
        total_inst_words += int(dvlb["dvlp"]["instruction_words"])  # type: ignore[index]
        dvlbs.append(dvlb)

    return {
        "container_type": "MARV+KCAP+DVLB" if marv_info else "KCAP+DVLB",
        "file_size": len(shaders_bytes),
        "sha256": sha256_hex(shaders_bytes),
        "marv": marv_info,
        "kcap": {
            "offset_in_file": f"0x{body_offset:x}",
            "version": ver,
            "size": ksize,
            "flags": f"0x{kflags:x}",
            "header_size": khsize,
            "type_count": kntypes,
            "header_tag": header_tag,
            "slot_count": kcount,
        },
        "dvlb_count": len(dvlbs),
        "total_dvle_count": total_dvles,
        "total_instruction_words": total_inst_words,
        "dvlbs": dvlbs,
    }


def _stream_copy(f: BinaryIO, src_offset: int, size: int, dest: Path, chunk_size: int = 1 << 20) -> str:
    dest.parent.mkdir(parents=True, exist_ok=True)
    hasher = hashlib.sha256()
    f.seek(src_offset)
    remaining = size
    with open(dest, "wb") as out_f:
        while remaining > 0:
            block = f.read(min(chunk_size, remaining))
            if not block:
                raise EOFError(f"Unexpected EOF copying 0x{size:x} bytes from 0x{src_offset:x}")
            out_f.write(block)
            hasher.update(block)
            remaining -= len(block)
    return hasher.hexdigest()


def extract_rom(
    rom_path: Path,
    out_dir: Path,
    *,
    extract_all_romfs: bool = False,
) -> dict[str, object]:
    rom_path = Path(rom_path)
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    with open(rom_path, "rb") as f:
        ncsd = parse_ncsd(f)
        p0 = ncsd.partitions[0]
        ncch = parse_ncch(f, p0.offset)

        # Read full 0x800 ExHeader (0x400 SCI+ACI0 + 0x400 AccessDescriptor)
        f.seek(ncch.offset + 0x200)
        exheader_raw = f.read(0x800)
        exhdr = parse_exheader(exheader_raw, expected_hash_hex=ncch.exheader_hash)

        exheader_out = out_dir / "exheader.bin"
        exheader_out.write_bytes(exheader_raw)

        plain_tags: list[str] = []
        if ncch.plain_size:
            f.seek(ncch.plain_offset)
            plain_tags = parse_plain_region(f.read(ncch.plain_size))

        exefs_entries = parse_exefs(
            f,
            ncch.exefs_offset,
            ncch.exefs_size,
            expected_sb_hash=ncch.exefs_superblock_hash,
            sb_size=ncch.exefs_hash_region_size,
        )

        exefs_summary: list[dict[str, object]] = []
        smdh_summary: dict[str, object] | None = None
        code_verification: dict[str, object] | None = None
        code_out_info: dict[str, object] | None = None

        for entry in exefs_entries:
            f.seek(entry.rom_offset)
            raw_entry = f.read(entry.size)
            actual_hash = sha256_hex(raw_entry)
            if actual_hash != entry.expected_sha256:
                raise FormatError(
                    f"ExeFS {entry.name!r} SHA-256 mismatch: expected {entry.expected_sha256}, got {actual_hash}"
                )

            written_path: str | None = None
            if entry.name == ".code":
                code_bytes = blz_decompress(raw_entry) if exhdr.compress_exefs_code else raw_entry
                code_verification = verify_code_segments(code_bytes, exhdr)
                code_dest = out_dir / "code.bin"
                code_dest.write_bytes(code_bytes)
                written_path = str(code_dest.relative_to(out_dir).as_posix())
                code_out_info = {
                    "path": written_path,
                    "compressed_size": entry.size,
                    "decompressed_size": len(code_bytes),
                    "decompressed_size_hex": f"0x{len(code_bytes):x}",
                    "compressed_sha256": actual_hash,
                    "decompressed_sha256": sha256_hex(code_bytes),
                }
            elif entry.name == "icon":
                smdh_summary = parse_smdh(raw_entry)
                icon_dest = out_dir / "icon.bin"
                icon_dest.write_bytes(raw_entry)
                written_path = str(icon_dest.relative_to(out_dir).as_posix())
            elif entry.name == "banner":
                banner_dest = out_dir / "banner.bin"
                banner_dest.write_bytes(raw_entry)
                written_path = str(banner_dest.relative_to(out_dir).as_posix())

            exefs_summary.append(
                {
                    "index": entry.index,
                    "name": entry.name,
                    "rom_offset": f"0x{entry.rom_offset:08x}",
                    "size": entry.size,
                    "size_hex": f"0x{entry.size:x}",
                    "sha256": actual_hash,
                    "extracted_to": written_path,
                }
            )

        if code_verification is None or code_out_info is None:
            raise FormatError("ExeFS did not contain a .code section")

        romfs = parse_romfs(
            f,
            ncch.romfs_offset,
            ncch.romfs_size,
            expected_sb_hash=ncch.romfs_superblock_hash,
            sb_size=ncch.romfs_hash_region_size,
        )

        selective_set = set(SELECTIVE_ROMFS_PATHS)
        romfs_files_summary: list[dict[str, object]] = []
        shaders_manifest: dict[str, object] | None = None
        romfs_out_root = out_dir / "romfs"

        for rf in romfs.files:
            should_extract = extract_all_romfs or (rf.path in selective_set)
            extracted_rel: str | None = None
            file_sha256: str | None = None
            if should_extract:
                dest = romfs_out_root / rf.path
                file_sha256 = _stream_copy(f, rf.rom_offset, rf.size, dest)
                extracted_rel = str(dest.relative_to(out_dir).as_posix())
                if rf.path == "library/shaders.bin":
                    shaders_manifest = parse_shaders_bin(dest.read_bytes())

            romfs_files_summary.append(
                {
                    "path": rf.path,
                    "rom_offset": f"0x{rf.rom_offset:08x}",
                    "rom_offset_int": rf.rom_offset,
                    "level3_data_offset": f"0x{rf.data_offset:08x}",
                    "size": rf.size,
                    "size_hex": f"0x{rf.size:x}",
                    "extracted": should_extract,
                    "extracted_to": extracted_rel,
                    "sha256": file_sha256,
                }
            )

        if shaders_manifest is None:
            # Parse directly from ROM if shaders.bin was somehow not in selective list
            for rf in romfs.files:
                if rf.path == "library/shaders.bin":
                    f.seek(rf.rom_offset)
                    shaders_manifest = parse_shaders_bin(f.read(rf.size))
                    break

        if shaders_manifest is not None:
            shaders_out = out_dir / "shaders_manifest.json"
            shaders_out.write_text(
                json.dumps(shaders_manifest, indent=2, ensure_ascii=False) + "\n",
                encoding="utf-8",
            )

        summary: dict[str, object] = {
            "rom_file_name": rom_path.name,
            "rom_size": ncsd.size_bytes,
            "rom_size_hex": f"0x{ncsd.size_bytes:x}",
            "ncsd": {
                "media_id": ncsd.media_id,
                "partitions": [
                    {
                        "index": p.index,
                        "fs_type": p.fs_type,
                        "crypt_type": p.crypt_type,
                        "offset": f"0x{p.offset:08x}",
                        "size": p.size,
                        "size_hex": f"0x{p.size:x}",
                    }
                    for p in ncsd.partitions
                ],
            },
            "ncch": {
                "offset": f"0x{ncch.offset:08x}",
                "content_size": ncch.content_size,
                "content_size_hex": f"0x{ncch.content_size:x}",
                "product_code": ncch.product_code,
                "maker_code": ncch.maker_code,
                "version": ncch.version,
                "program_id": ncch.program_id,
                "partition_id": ncch.partition_id,
                "media_unit_size": ncch.media_unit_size,
                "flags_hex": ncch.flags_hex,
                "no_crypto": ncch.no_crypto,
                "exheader_hash": ncch.exheader_hash,
                "exefs_offset": f"0x{ncch.exefs_offset:08x}",
                "exefs_size": f"0x{ncch.exefs_size:x}",
                "exefs_superblock_hash": ncch.exefs_superblock_hash,
                "romfs_offset": f"0x{ncch.romfs_offset:08x}",
                "romfs_size": f"0x{ncch.romfs_size:x}",
                "romfs_superblock_hash": ncch.romfs_superblock_hash,
                "plain_region_sdk_tags": plain_tags,
            },
            "exheader": {
                "extracted_to": "exheader.bin",
                "sha256_full_0x800": sha256_hex(exheader_raw),
                "sha256_sci_aci0_0x400": ncch.exheader_hash,
                "application_title": exhdr.application_title,
                "compress_exefs_code": exhdr.compress_exefs_code,
                "sd_application": exhdr.sd_application,
                "remaster_version": exhdr.remaster_version,
                "stack_size": exhdr.stack_size,
                "stack_size_hex": f"0x{exhdr.stack_size:x}",
                "bss_size": exhdr.bss_size,
                "bss_size_hex": f"0x{exhdr.bss_size:x}",
                "save_data_size": exhdr.save_data_size,
                "save_data_size_hex": f"0x{exhdr.save_data_size:x}",
                "jump_id": exhdr.jump_id,
                "dependencies": exhdr.dependencies,
                "core_version": exhdr.core_version,
                "ideal_processor": exhdr.ideal_processor,
                "affinity_mask": exhdr.affinity_mask,
                "old3ds_system_mode": exhdr.old3ds_system_mode,
                "thread_priority": exhdr.thread_priority,
                "service_count": len(exhdr.services),
                "services": exhdr.services,
                "kernel_capabilities": exhdr.kernel_capabilities,
                "segments": code_verification,
            },
            "code": code_out_info,
            "exefs_files": exefs_summary,
            "smdh": smdh_summary,
            "romfs": {
                "ivfc_offset": f"0x{romfs.rom_offset:08x}",
                "ivfc_version": f"0x{romfs.ivfc_version:x}",
                "master_hash_size": f"0x{romfs.master_hash_size:x}",
                "level1": {
                    "logical_offset": f"0x{romfs.level1_logical_offset:x}",
                    "size": f"0x{romfs.level1_size:x}",
                    "block_size": romfs.level1_block_size,
                },
                "level2": {
                    "logical_offset": f"0x{romfs.level2_logical_offset:x}",
                    "size": f"0x{romfs.level2_size:x}",
                    "block_size": romfs.level2_block_size,
                },
                "level3": {
                    "logical_offset": f"0x{romfs.level3_logical_offset:x}",
                    "rom_offset": f"0x{romfs.level3_rom_offset:08x}",
                    "size": f"0x{romfs.level3_size:x}",
                    "block_size": romfs.level3_block_size,
                    "file_data_rom_offset": f"0x{romfs.file_data_rom_offset:08x}",
                },
                "directories": romfs.directories,
                "file_count": len(romfs.files),
                "files": romfs_files_summary,
            },
        }

        summary_out = out_dir / "rom_summary.json"
        summary_out.write_text(
            json.dumps(summary, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        return summary


def build_arg_parser() -> argparse.ArgumentParser:
    repo_root = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(
        description="Extract ExHeader, BLZ-decompressed .code, SMDH/banner, shaders, and selective RomFS files from a decrypted 3DS ROM."
    )
    parser.add_argument(
        "--rom",
        type=Path,
        default=repo_root / DEFAULT_ROM_NAME,
        help="Path to decrypted .3ds ROM image",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=repo_root / "extracted",
        help="Output directory for extracted files and JSON manifests",
    )
    parser.add_argument(
        "--all",
        action="store_true",
        help="Extract all RomFS files (including ARCV0.BIN, .moflex, and .bcsar) instead of selective metadata/shader files",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    if not args.rom.is_file():
        print(f"error: ROM file not found: {args.rom}", file=sys.stderr)
        return 1
    summary = extract_rom(args.rom, args.out, extract_all_romfs=args.all)
    ncch = summary["ncch"]  # type: ignore[assignment]
    code = summary["code"]  # type: ignore[assignment]
    exhdr = summary["exheader"]  # type: ignore[assignment]
    romfs = summary["romfs"]  # type: ignore[assignment]
    extracted_cnt = sum(1 for item in romfs["files"] if item["extracted"])  # type: ignore[index]
    print(
        f"Extracted {ncch['product_code']} ({exhdr['application_title']}) -> {args.out}\n"  # type: ignore[index]
        f"  code.bin: {code['compressed_size']:,} B -> {code['decompressed_size']:,} B ({code['decompressed_size_hex']})\n"  # type: ignore[index]
        f"  services: {exhdr['service_count']} | RomFS files: {extracted_cnt}/{romfs['file_count']} extracted"  # type: ignore[index]
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
