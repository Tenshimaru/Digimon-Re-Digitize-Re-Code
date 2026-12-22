#!/usr/bin/env python3
"""3DS ARCV (VCRA v0x102), KCAP, and BTX UTF-16LE reader and manifest generator.

Reads ARCV0.BIN directly at its exact RomFS byte offset inside the decrypted
Digimon World Re:Digitize Decode .3ds image without copying 260 MB to disk.

3DS VCRA v0x102 entry layout (32 bytes each at 0x20, little endian):
  +0x00 u32 reserved0          (always 0 on CTR-P-ADJJ)
  +0x04 u32 stored_size        byte length stored in ARCV0.BIN
  +0x08 u32 uncompressed_size  byte length after zlib decompression (== stored_size when uncompressed)
  +0x0C u32 name_off           offset of NUL-terminated ASCII path in ARCVINFO.BIN
  +0x10 u32 offset_units       byte offset in ARCV0.BIN = offset_units * unit (0x800)
  +0x14 u32 header_off         offset of 32-byte MARV record in ARCVINFO.BIN (0 = none)
  +0x18 u32 extra_off          offset of 24-byte extra record in ARCVINFO.BIN (0 = none)
  +0x1C u32 is_compressed      1 = zlib stream (0x78DA), 0 = stored raw
"""
from __future__ import annotations

import argparse
import json
import re
import struct
import sys
import zlib
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath
from typing import BinaryIO, Iterator

_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))

import extract_3ds  # noqa: E402

ARCVINFO_MAGIC = b"VCRA"
ENTRY_TABLE_OFF = 0x20
ENTRY_SIZE_V101 = 24
ENTRY_SIZE_V102 = 32
MARV_SIZE = 32
EXTRA_SIZE = 24

KCAP_MAGIC = b"KCAP"
BTX_MAGIC = b"BTX "
FOURCC_RE = re.compile(rb"^[A-Z0-9_ ]{4}$")


class ArcvError(ValueError):
    """Raised when an ARCVINFO.BIN or ARCV0.BIN archive is malformed."""


class KcapError(ValueError):
    """Raised when a KCAP container header or child table is malformed."""


class BtxError(ValueError):
    """Raised when a BTX UTF-16LE text chunk is malformed."""


@dataclass(frozen=True)
class MarvRecord:
    version: int
    head_size: int
    alignment: int
    f4: int
    f5: int
    f6: int
    total_size: int

    @classmethod
    def parse(cls, data: bytes, off: int) -> "MarvRecord":
        if off + MARV_SIZE > len(data):
            raise ArcvError(f"MARV record at 0x{off:x} truncated")
        magic, *rest = struct.unpack_from("<4s7I", data, off)
        if magic != b"MARV":
            raise ArcvError(f"Invalid MARV magic at 0x{off:x}: {magic!r}")
        return cls(*rest)


@dataclass(frozen=True)
class ArcvEntry:
    index: int
    name: str
    stored_size: int
    uncompressed_size: int
    offset: int
    header_off: int
    extra_off: int
    is_compressed: bool
    marv: MarvRecord | None
    extra: bytes | None


def safe_relpath(name: str) -> PurePosixPath:
    p = PurePosixPath(name)
    if p.is_absolute() or ".." in p.parts or not p.parts:
        raise ArcvError(f"Unsafe archive entry path: {name!r}")
    return p


class ArcvInfo:
    """Parsed ARCVINFO.BIN index supporting 3DS VCRA v0x102 and PSP VCRA v0x101."""

    def __init__(self, info: bytes):
        if len(info) < ENTRY_TABLE_OFF or info[:4] != ARCVINFO_MAGIC:
            raise ArcvError(f"Not an ARCVINFO.BIN (expected magic b'VCRA', got {info[:4]!r})")
        (
            self.version,
            self.count,
            self.unit,
            self.declared_size,
            self.unk14,
            self.unk18,
        ) = struct.unpack_from("<5IQ", info, 4)
        if self.declared_size != len(info):
            raise ArcvError(
                f"ARCVINFO size field 0x{self.declared_size:x} != actual file size 0x{len(info):x}"
            )

        if self.version == 0x102:
            entry_size = ENTRY_SIZE_V102
        elif self.version == 0x101:
            entry_size = ENTRY_SIZE_V101
        else:
            raise ArcvError(f"Unsupported VCRA version 0x{self.version:x}")

        table_end = ENTRY_TABLE_OFF + self.count * entry_size
        if table_end > len(info):
            raise ArcvError("ARCVINFO entry table runs past end of file")

        self.entries: list[ArcvEntry] = []
        self._by_name: dict[str, ArcvEntry] = {}

        for idx in range(self.count):
            rec_off = ENTRY_TABLE_OFF + idx * entry_size
            if self.version == 0x102:
                r0, stored_sz, uncomp_sz, name_off, units, hdr_off, extra_off, comp_flag = (
                    struct.unpack_from("<8I", info, rec_off)
                )
                if r0 != 0:
                    raise ArcvError(f"Entry {idx}: unexpected non-zero reserved0={r0}")
                if comp_flag not in (0, 1):
                    raise ArcvError(f"Entry {idx}: unsupported compression flag {comp_flag}")
                is_comp = comp_flag == 1
            else:
                stored_sz, r0, name_off, units, hdr_off, extra_off = struct.unpack_from(
                    "<6I", info, rec_off
                )
                if r0 != 0:
                    raise ArcvError(f"Entry {idx}: unexpected non-zero reserved={r0}")
                uncomp_sz = stored_sz
                is_comp = False

            if name_off >= len(info):
                raise ArcvError(f"Entry {idx}: name_off 0x{name_off:x} out of range")
            end = info.index(b"\0", name_off)
            name = info[name_off:end].decode("ascii")
            safe_relpath(name)

            marv = MarvRecord.parse(info, hdr_off) if hdr_off else None
            extra = info[extra_off : extra_off + EXTRA_SIZE] if extra_off else None
            entry = ArcvEntry(
                index=idx,
                name=name,
                stored_size=stored_sz,
                uncompressed_size=uncomp_sz,
                offset=units * self.unit,
                header_off=hdr_off,
                extra_off=extra_off,
                is_compressed=is_comp,
                marv=marv,
                extra=extra,
            )
            self.entries.append(entry)
            self._by_name[name] = entry

    def get(self, name: str) -> ArcvEntry:
        try:
            return self._by_name[name]
        except KeyError as exc:
            raise KeyError(f"ARCV entry not found: {name!r}") from exc

    def validate(self, arcv0_size: int) -> list[str]:
        problems: list[str] = []
        ordered = sorted(self.entries, key=lambda item: item.offset)
        prev_end = 0
        for e in ordered:
            if e.offset % self.unit != 0:
                problems.append(f"{e.name}: offset 0x{e.offset:x} not aligned to 0x{self.unit:x}")
            if e.offset + e.stored_size > arcv0_size:
                problems.append(
                    f"{e.name}: stored range 0x{e.offset:x}+0x{e.stored_size:x} exceeds ARCV0 size 0x{arcv0_size:x}"
                )
            if e.offset < prev_end:
                problems.append(
                    f"{e.name}: overlaps previous entry at 0x{e.offset:x} < 0x{prev_end:x}"
                )
            prev_end = max(prev_end, e.offset + e.stored_size)
        return problems


class Arcv3DS:
    """Zero-copy ARCV0.BIN reader backed by a standalone file or an in-place .3ds ROM slice."""

    def __init__(
        self,
        backing_path: Path,
        info: ArcvInfo,
        *,
        arcv0_offset: int = 0,
        arcv0_size: int | None = None,
    ):
        self.backing_path = Path(backing_path)
        self.info = info
        self.arcv0_offset = arcv0_offset
        self._fp: BinaryIO = open(self.backing_path, "rb")
        self._fp.seek(0, 2)
        total_file_size = self._fp.tell()
        if arcv0_size is None:
            arcv0_size = total_file_size - arcv0_offset
        if arcv0_offset < 0 or arcv0_offset + arcv0_size > total_file_size:
            self._fp.close()
            raise ArcvError(
                f"ARCV0 slice (0x{arcv0_offset:x}+0x{arcv0_size:x}) exceeds {self.backing_path} size 0x{total_file_size:x}"
            )
        self.arcv0_size = arcv0_size

    @classmethod
    def from_rom(
        cls,
        rom_path: Path,
        *,
        arcvinfo_path: Path | None = None,
    ) -> "Arcv3DS":
        rom_path = Path(rom_path)
        with open(rom_path, "rb") as rf:
            ncsd = extract_3ds.parse_ncsd(rf)
            ncch = extract_3ds.parse_ncch(rf, ncsd.partitions[0].offset)
            romfs = extract_3ds.parse_romfs(rf, ncch.romfs_offset, ncch.romfs_size)
            romfs_by_path = {entry.path: entry for entry in romfs.files}
            if "ARCV0.BIN" not in romfs_by_path:
                raise ArcvError(f"ARCV0.BIN not found in RomFS of {rom_path}")
            arcv0_entry = romfs_by_path["ARCV0.BIN"]

            if arcvinfo_path is not None:
                info_bytes = Path(arcvinfo_path).read_bytes()
            else:
                if "ARCVINFO.BIN" not in romfs_by_path:
                    raise ArcvError(f"ARCVINFO.BIN not found in RomFS of {rom_path}")
                info_entry = romfs_by_path["ARCVINFO.BIN"]
                rf.seek(info_entry.rom_offset)
                info_bytes = rf.read(info_entry.size)

        return cls(
            rom_path,
            ArcvInfo(info_bytes),
            arcv0_offset=arcv0_entry.rom_offset,
            arcv0_size=arcv0_entry.size,
        )

    def close(self) -> None:
        self._fp.close()

    def __enter__(self) -> "Arcv3DS":
        return self

    def __exit__(self, *args: object) -> None:
        self.close()

    def read_raw(self, entry: ArcvEntry) -> bytes:
        if entry.offset + entry.stored_size > self.arcv0_size:
            raise ArcvError(f"Entry {entry.name!r} exceeds ARCV0 bounds")
        self._fp.seek(self.arcv0_offset + entry.offset)
        raw = self._fp.read(entry.stored_size)
        if len(raw) != entry.stored_size:
            raise EOFError(f"Short read on ARCV0 entry {entry.name!r}")
        return raw

    def read(self, entry: ArcvEntry | str) -> bytes:
        if isinstance(entry, str):
            entry = self.info.get(entry)
        raw = self.read_raw(entry)
        if entry.is_compressed:
            payload = zlib.decompress(raw)
        else:
            payload = raw
        if entry.uncompressed_size and len(payload) != entry.uncompressed_size:
            raise ArcvError(
                f"Entry {entry.name!r}: decompressed length 0x{len(payload):x} != expected 0x{entry.uncompressed_size:x}"
            )
        return payload


def classify_fourcc(chunk: bytes) -> str:
    """Return canonical FourCC label ('KCAP', 'GMIO', 'BTX ', 'QSTM', etc.) or 'raw'."""
    if len(chunk) >= 8 and chunk[4:8] == BTX_MAGIC:
        return "BTX "
    head = chunk[:4]
    if len(head) == 4 and FOURCC_RE.match(head) and any(65 <= b <= 90 for b in head):
        return head.decode("ascii")
    return "raw"


@dataclass
class KcapNode:
    index: int
    offset: int
    size: int
    kind: str
    magic: bytes = b""
    kcap: "Kcap | None" = None


@dataclass
class Kcap:
    data: bytes
    version: int
    size: int
    flags: int
    count: int
    type_count: int
    header_size: int
    type_tag: str
    children: list[KcapNode] = field(default_factory=list)

    def child_bytes(self, node: KcapNode) -> bytes:
        return self.data[node.offset : node.offset + node.size]


def parse_kcap(data: bytes, *, recurse: bool = True) -> Kcap:
    if len(data) < 0x20 or data[:4] != KCAP_MAGIC:
        raise KcapError("Buffer does not start with KCAP magic")
    ver, size, flags, count, ntypes, hsize, _ = struct.unpack_from("<7I", data, 4)
    if ver != 1:
        raise KcapError(f"Unsupported KCAP version {ver}")
    if size > len(data) or hsize < 0x20 or size < hsize or hsize + 8 * count > size:
        raise KcapError(
            f"Inconsistent KCAP header (size=0x{size:x}, len=0x{len(data):x}, hsize=0x{hsize:x}, count={count})"
        )

    for idx in range(count):
        off, sz = struct.unpack_from("<II", data, hsize + 8 * idx)
        if off + sz > size and off + sz <= len(data):
            size = off + sz

    container_bytes = data[:size]
    type_tag = ""
    if hsize >= 0x24:
        tag4 = container_bytes[0x20:0x24]
        if FOURCC_RE.match(tag4) and any(65 <= b <= 90 for b in tag4):
            type_tag = tag4.decode("ascii")
        else:
            raw_tag = container_bytes[0x20 : min(0x30, hsize)].split(b"\0", 1)[0]
            if raw_tag and all(32 <= b < 127 for b in raw_tag):
                type_tag = raw_tag.decode("ascii")

    kcap = Kcap(
        data=container_bytes,
        version=ver,
        size=size,
        flags=flags,
        count=count,
        type_count=ntypes,
        header_size=hsize,
        type_tag=type_tag,
    )

    for idx in range(count):
        off, sz = struct.unpack_from("<II", container_bytes, hsize + 8 * idx)
        if off == 0 and sz == 0:
            kcap.children.append(KcapNode(idx, 0, 0, "void"))
            continue
        if off < hsize or off + sz > size:
            raise KcapError(f"KCAP child {idx} (0x{off:x}+0x{sz:x}) out of bounds (0x{size:x})")
        child_buf = container_bytes[off : off + sz]
        kind = classify_fourcc(child_buf)
        node = KcapNode(idx, off, sz, kind, child_buf[:4])
        if kind == "KCAP" and recurse:
            try:
                node.kcap = parse_kcap(child_buf, recurse=True)
            except KcapError:
                node.kind = "raw"
        kcap.children.append(node)
    return kcap


def walk_kcap(kcap: Kcap, path: tuple[int, ...] = ()) -> Iterator[tuple[tuple[int, ...], KcapNode, Kcap]]:
    for node in kcap.children:
        cur = path + (node.index,)
        yield cur, node, kcap
        if node.kcap is not None:
            yield from walk_kcap(node.kcap, cur)


@dataclass(frozen=True)
class BtxLine:
    id: int
    text: str
    speaker: int | None
    voice: int | None
    tail_id: int | None = None
    layout: str = "meta"


def parse_btx(data: bytes, extra: bytes = b"") -> list[BtxLine]:
    """Decode a 3DS/PSP BTX UTF-16LE string table ('plain' or 'meta' layout)."""
    chunk_len = len(data)
    if chunk_len < 0x18:
        raise BtxError(f"BTX chunk too short ({chunk_len} bytes)")
    if data[:4] == BTX_MAGIC:
        base, tail_off, layout = 0, None, "plain"
    elif data[4:8] == BTX_MAGIC:
        base, tail_off, layout = 4, struct.unpack_from("<I", data, 0)[0], "meta"
    else:
        raise BtxError(f"Missing BTX magic (got {data[:8]!r})")

    ver, hsize = struct.unpack_from("<2I", data, base + 4)
    one, count = struct.unpack_from("<2I", data, 0x10)
    if ver != 1 or one != 1:
        raise BtxError(f"Unexpected BTX header fields (ver={ver}, hsize={hsize}, flag={one})")

    table_off = 0x18
    if table_off + 8 * count > chunk_len:
        raise BtxError("BTX entry table runs past chunk end")

    tails: list[tuple[int, int, int]] = []
    if tail_off is not None:
        if tail_off > chunk_len:
            raise BtxError(f"BTX tail_off 0x{tail_off:x} exceeds chunk length 0x{chunk_len:x}")
        tails = [
            struct.unpack_from("<III", data, tail_off + 12 * idx)
            for idx in range((chunk_len - tail_off) // 12)
        ]

    full_buf = data + extra if extra else data
    lines: list[BtxLine] = []
    for idx in range(count):
        rec_off = table_off + 8 * idx
        text_id, rel_ptr = struct.unpack_from("<II", full_buf, rec_off)
        str_start = rec_off + rel_ptr
        str_end = str_start
        while str_end + 2 <= len(full_buf) and full_buf[str_end : str_end + 2] != b"\0\0":
            str_end += 2
        if str_start >= len(full_buf) or str_end + 2 > len(full_buf):
            raise BtxError(f"BTX entry {idx} (id={text_id}) has an unterminated UTF-16LE string")
        text = full_buf[str_start:str_end].decode("utf-16-le", errors="surrogatepass")
        if idx < len(tails):
            t_id, speaker, voice = tails[idx]
            lines.append(BtxLine(text_id, text, speaker, voice, t_id, layout))
        else:
            lines.append(BtxLine(text_id, text, None, None, None, layout))
    return lines


def iter_entry_btx_chunks(entry_bytes: bytes) -> Iterator[tuple[str, bytes, bytes]]:
    """Yield (dotted_kcap_path, btx_chunk_bytes, trailing_entry_bytes) for an ARCV entry."""
    if entry_bytes[:4] == KCAP_MAGIC:
        root = parse_kcap(entry_bytes, recurse=True)
        abs_offsets: dict[tuple[int, ...], int] = {(): 0}
        for path, node, parent in walk_kcap(root):
            abs_offsets[path] = abs_offsets[path[:-1]] + node.offset
            if node.kind == "BTX ":
                chunk = parent.child_bytes(node)
                end_pos = abs_offsets[path] + len(chunk)
                yield ".".join(map(str, path)), chunk, entry_bytes[end_pos:]
    elif classify_fourcc(entry_bytes) == "BTX ":
        yield "", entry_bytes, b""


def build_arcv_manifest(arcv: Arcv3DS) -> dict[str, object]:
    """Walk every entry in ARCV0.BIN, summarizing folders, FourCCs, KCAP tags, and BTX strings."""
    validation_problems = arcv.info.validate(arcv.arcv0_size)

    folder_stats: dict[str, dict[str, object]] = {}
    top_level_fourcc: Counter[str] = Counter()
    all_fourcc: Counter[str] = Counter()
    kcap_tags: Counter[str] = Counter()

    total_stored = 0
    total_uncompressed = 0
    compressed_count = 0
    uncompressed_count = 0
    marv_count = 0

    total_btx_chunks = 0
    meta_btx_chunks = 0
    plain_btx_chunks = 0
    total_btx_strings = 0
    repeated_btx_ids = 0
    btx_decode_errors = 0

    general_samples: list[dict[str, object]] = []
    decode_samples: list[dict[str, object]] = []
    seen_decode_texts: set[str] = set()

    def record_kcap_stats(k: Kcap) -> None:
        if k.type_tag:
            kcap_tags[k.type_tag] += 1
        for _, node, _ in walk_kcap(k):
            all_fourcc[node.kind] += 1
            if node.kcap is not None and node.kcap.type_tag:
                kcap_tags[node.kcap.type_tag] += 1

    for entry in arcv.info.entries:
        total_stored += entry.stored_size
        total_uncompressed += entry.uncompressed_size
        if entry.is_compressed:
            compressed_count += 1
        else:
            uncompressed_count += 1
        if entry.marv is not None:
            marv_count += 1

        folder = entry.name.split("/", 1)[0] if "/" in entry.name else "<root>"
        fstat = folder_stats.setdefault(
            folder,
            {
                "entry_count": 0,
                "stored_bytes": 0,
                "uncompressed_bytes": 0,
                "sample_entries": [],
            },
        )
        fstat["entry_count"] = int(fstat["entry_count"]) + 1
        fstat["stored_bytes"] = int(fstat["stored_bytes"]) + entry.stored_size
        fstat["uncompressed_bytes"] = int(fstat["uncompressed_bytes"]) + entry.uncompressed_size
        samples_list: list[str] = fstat["sample_entries"]  # type: ignore[assignment]
        if len(samples_list) < 5:
            samples_list.append(entry.name)

        payload = arcv.read(entry)
        entry_fc = classify_fourcc(payload)
        top_level_fourcc[entry_fc] += 1
        all_fourcc[entry_fc] += 1

        if entry_fc == "KCAP":
            root_kcap = parse_kcap(payload, recurse=True)
            record_kcap_stats(root_kcap)
            abs_offsets: dict[tuple[int, ...], int] = {(): 0}
            btx_Work: list[tuple[str, bytes, bytes]] = []
            for p, node, par in walk_kcap(root_kcap):
                abs_offsets[p] = abs_offsets[p[:-1]] + node.offset
                if node.kind == "BTX ":
                    cbytes = par.child_bytes(node)
                    btx_Work.append(
                        (".".join(map(str, p)), cbytes, payload[abs_offsets[p] + len(cbytes) :])
                    )
        elif entry_fc == "BTX ":
            btx_Work = [("", payload, b"")]
        else:
            btx_Work = []

        for chunk_path, chunk_bytes, trailing in btx_Work:
            total_btx_chunks += 1
            if chunk_bytes[:4] == BTX_MAGIC:
                plain_btx_chunks += 1
            else:
                meta_btx_chunks += 1
            try:
                lines = parse_btx(chunk_bytes, trailing)
            except BtxError:
                btx_decode_errors += 1
                continue

            total_btx_strings += len(lines)
            seen_ids: set[int] = set()
            for ln in lines:
                if ln.id in seen_ids:
                    repeated_btx_ids += 1
                seen_ids.add(ln.id)

                clean_txt = ln.text.strip()
                if not clean_txt:
                    continue
                key = f"{entry.name}#{chunk_path}#{ln.id}"
                # Skip placeholder "なし" ("None") entries when sampling general strings
                if len(general_samples) < 10 and clean_txt != "なし":
                    general_samples.append(
                        {
                            "id": key,
                            "text": ln.text,
                            "speaker": ln.speaker,
                            "voice": ln.voice,
                        }
                    )
                # Match Decode-exclusive story terms ("Shinomiya", "Rina", "Veevee", "Decode", "X-Antibody", "Yggdrasil")
                if (
                    len(decode_samples) < 12
                    and ln.text not in seen_decode_texts
                    and any(
                        kw in ln.text
                        for kw in ("四ノ宮", "リナ", "ブイブイ", "デコード", "Ｘ抗体", "イグドラシル")
                    )
                ):
                    seen_decode_texts.add(ln.text)
                    decode_samples.append(
                        {
                            "id": key,
                            "text": ln.text,
                            "speaker": ln.speaker,
                            "voice": ln.voice,
                        }
                    )

    sorted_folders = dict(
        sorted(folder_stats.items(), key=lambda kv: int(kv[1]["entry_count"]), reverse=True)
    )

    return {
        "backing_file": arcv.backing_path.name,
        "arcv0_rom_offset": f"0x{arcv.arcv0_offset:08x}",
        "arcv0_rom_offset_int": arcv.arcv0_offset,
        "arcv0_size": arcv.arcv0_size,
        "arcv0_size_hex": f"0x{arcv.arcv0_size:x}",
        "vcra": {
            "magic": "VCRA",
            "version": f"0x{arcv.info.version:x}",
            "entry_size_bytes": ENTRY_SIZE_V102 if arcv.info.version == 0x102 else ENTRY_SIZE_V101,
            "entry_count": arcv.info.count,
            "offset_unit": arcv.info.unit,
            "offset_unit_hex": f"0x{arcv.info.unit:x}",
            "arcvinfo_size": arcv.info.declared_size,
            "compressed_entry_count": compressed_count,
            "uncompressed_entry_count": uncompressed_count,
            "marv_record_count": marv_count,
            "total_stored_bytes": total_stored,
            "total_uncompressed_bytes": total_uncompressed,
            "validation_problems": validation_problems,
        },
        "top_level_folders": sorted_folders,
        "fourcc_distribution": {
            "top_level_entries": dict(top_level_fourcc.most_common()),
            "all_walked_chunks": dict(all_fourcc.most_common()),
            "kcap_type_tags": dict(kcap_tags.most_common()),
        },
        "btx_summary": {
            "total_btx_chunks": total_btx_chunks,
            "meta_btx_chunks": meta_btx_chunks,
            "plain_btx_chunks": plain_btx_chunks,
            "total_strings": total_btx_strings,
            "repeated_id_count": repeated_btx_ids,
            "decode_errors": btx_decode_errors,
            "sample_strings": general_samples,
            "decode_exclusive_samples": decode_samples,
        },
    }


def export_all_strings(arcv: Arcv3DS) -> dict[str, dict[str, object]]:
    out: dict[str, dict[str, object]] = {}
    for entry in arcv.info.entries:
        payload = arcv.read(entry)
        for chunk_path, chunk_bytes, trailing in iter_entry_btx_chunks(payload):
            for ln in parse_btx(chunk_bytes, trailing):
                base_key = f"{entry.name}#{chunk_path}#{ln.id}"
                key = base_key
                repeat = 0
                while key in out:
                    repeat += 1
                    key = f"{entry.name}#{chunk_path}#{ln.id}.{repeat}"
                out[key] = {
                    "text": ln.text,
                    "speaker": ln.speaker,
                    "voice": ln.voice,
                }
    return out


def build_arg_parser() -> argparse.ArgumentParser:
    repo_root = Path(__file__).resolve().parent.parent
    default_arcvinfo = repo_root / "extracted" / "romfs" / "ARCVINFO.BIN"
    parser = argparse.ArgumentParser(
        description="Inspect 3DS ARCVINFO.BIN + in-place ARCV0.BIN, walk KCAP containers, decode BTX strings, and emit arcv_manifest.json."
    )
    parser.add_argument(
        "--rom",
        type=Path,
        default=repo_root / extract_3ds.DEFAULT_ROM_NAME,
        help="Path to decrypted .3ds ROM image containing ARCV0.BIN",
    )
    parser.add_argument(
        "--arcvinfo",
        type=Path,
        default=None,
        help=f"Optional extracted ARCVINFO.BIN path (defaults to {default_arcvinfo} if present, else read from ROM)",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=repo_root / "extracted" / "arcv_manifest.json",
        help="Destination path for arcv_manifest.json",
    )
    parser.add_argument(
        "--extract-entry",
        type=str,
        default=None,
        help="Optional single ARCV entry name (e.g. Keep/LanguageKeep_jp.res) to decompress and write to --dest",
    )
    parser.add_argument(
        "--dest",
        type=Path,
        default=None,
        help="Output file path when using --extract-entry",
    )
    parser.add_argument(
        "--export-strings",
        type=Path,
        default=None,
        help="Optional path to export all decoded BTX strings as JSON",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    if not args.rom.is_file():
        print(f"error: ROM file not found: {args.rom}", file=sys.stderr)
        return 1

    repo_root = Path(__file__).resolve().parent.parent
    default_extracted_info = repo_root / "extracted" / "romfs" / "ARCVINFO.BIN"
    info_path = args.arcvinfo
    if info_path is None and default_extracted_info.is_file():
        info_path = default_extracted_info

    with Arcv3DS.from_rom(args.rom, arcvinfo_path=info_path) as arcv:
        if args.extract_entry is not None:
            if args.dest is None:
                print("error: --dest is required with --extract-entry", file=sys.stderr)
                return 1
            data = arcv.read(args.extract_entry)
            args.dest.parent.mkdir(parents=True, exist_ok=True)
            args.dest.write_bytes(data)
            print(f"Extracted {args.extract_entry} ({len(data):,} bytes) -> {args.dest}")
            return 0

        if args.export_strings is not None:
            strings = export_all_strings(arcv)
            args.export_strings.parent.mkdir(parents=True, exist_ok=True)
            args.export_strings.write_text(
                json.dumps(strings, ensure_ascii=False, indent=2) + "\n",
                encoding="utf-8",
            )
            print(f"Exported {len(strings):,} BTX strings -> {args.export_strings}")

        manifest = build_arcv_manifest(arcv)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(
            json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )

        vcra = manifest["vcra"]  # type: ignore[assignment]
        btx_sum = manifest["btx_summary"]  # type: ignore[assignment]
        print(
            f"Wrote {args.out}\n"
            f"  VCRA {vcra['version']}: {vcra['entry_count']:,} entries "  # type: ignore[index]
            f"({vcra['compressed_entry_count']:,} zlib, {vcra['uncompressed_entry_count']:,} raw), "  # type: ignore[index]
            f"stored={vcra['total_stored_bytes']:,} B -> uncompressed={vcra['total_uncompressed_bytes']:,} B\n"  # type: ignore[index]
            f"  BTX: {btx_sum['total_btx_chunks']:,} chunks, {btx_sum['total_strings']:,} UTF-16LE strings, "  # type: ignore[index]
            f"errors={btx_sum['decode_errors']}"  # type: ignore[index]
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
