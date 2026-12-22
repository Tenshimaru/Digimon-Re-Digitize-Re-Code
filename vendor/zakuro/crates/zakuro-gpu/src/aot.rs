//! Ahead-of-time PICA200 shader container (`MARV`, `KCAP`, `DVLB`, `DVLP`, `DVLE`)
//! parsing and persistent SPIR-V disk cache helpers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::registers::{
    REG_SHADER_OUTPUT_MAP, REG_SHADER_OUTPUT_TOTAL, REG_VS_OUTPUT_MASK,
};
use crate::shader::isa::decode_float24;
use crate::shader::{ShaderUnit, DESCRIPTOR_SIZE, FLOAT_UNIFORMS, PROGRAM_SIZE};
use crate::INTERNAL_REGISTER_WORDS;

const MARV_MAGIC: &[u8; 4] = b"MARV";
const KCAP_MAGIC: &[u8; 4] = b"KCAP";
const DVLB_MAGIC: &[u8; 4] = b"DVLB";
const DVLP_MAGIC: &[u8; 4] = b"DVLP";
const DVLE_MAGIC: &[u8; 4] = b"DVLE";

const SPIRV_CACHE_MAGIC: &[u8; 4] = b"ZSPV";
const SPIRV_CACHE_VERSION: u32 = 1;
const SPIRV_WORD_MAGIC: u32 = 0x0723_0203;
const MAX_SPIRV_CACHE_BYTES: u64 = 64 << 20;

/// PICA200 shader stage encoded in a `DVLE` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderStage {
    Vertex,
    Geometry,
}

/// Constant uniform entry embedded in a `DVLE` constant table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShaderConstant {
    Bool { register: u8, value: bool },
    Int4 { register: u8, value: [u8; 4] },
    Float4 { register: u8, value: [f32; 4] },
}

/// Output register semantic entry embedded in a `DVLE` output table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DvleOutput {
    pub type_id: u16,
    pub register: u16,
    pub mask: u8,
}

/// Decoded `DVLP` shader program section containing PICA200 instructions and operand descriptors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dvlp {
    pub version: u32,
    pub program: Vec<u32>,
    pub descriptors: Vec<u32>,
}

/// Decoded `DVLE` executable entry point referencing a parent `DVLP`.
#[derive(Debug, Clone, PartialEq)]
pub struct Dvle {
    pub index: usize,
    pub stage: ShaderStage,
    pub merge_outputs: bool,
    pub main_offset_words: u32,
    pub endmain_offset_words: u32,
    pub input_register_mask: u16,
    pub output_register_mask: u16,
    pub constants: Vec<ShaderConstant>,
    pub outputs: Vec<DvleOutput>,
}

/// Decoded `DVLB` binary containing one shared `DVLP` and one or more `DVLE` entry points.
#[derive(Debug, Clone, PartialEq)]
pub struct Dvlb {
    pub slot_index: usize,
    pub dvlp: Dvlp,
    pub dvles: Vec<Dvle>,
}

impl Dvle {
    /// Builds the 24-component semantic routing table matching `raster::output_semantics`.
    pub fn semantics(&self) -> [u32; 24] {
        let mut registers = [0u32; INTERNAL_REGISTER_WORDS];
        let mut mask = self.output_register_mask as u32;
        for out in &self.outputs {
            if out.register < 16 && out.mask != 0 {
                mask |= 1u32 << out.register;
            }
        }
        registers[REG_VS_OUTPUT_MASK] = mask;

        // Map each enabled raw output register o0..o15 to its packed attribute slot 0..count.
        let mut reg_to_attr = [None; 16];
        let mut enabled_count = 0usize;
        for (reg, slot) in reg_to_attr.iter_mut().enumerate() {
            if (mask == 0 && self.outputs.is_empty()) || (mask & (1 << reg)) != 0 {
                *slot = Some(enabled_count);
                enabled_count += 1;
            }
        }

        let total = enabled_count.min(7);
        registers[REG_SHADER_OUTPUT_TOTAL] = total as u32;
        let mut outmap = [[0x1Fu8; 4]; 7];

        for out in &self.outputs {
            let Some(&Some(attr)) = reg_to_attr.get(out.register as usize) else {
                continue;
            };
            if attr >= 7 {
                continue;
            }
            let table: [u8; 4] = match out.type_id {
                0 => [0x00, 0x01, 0x02, 0x03], // position
                1 => [0x04, 0x05, 0x06, 0x07], // normalquat
                2 => [0x08, 0x09, 0x0A, 0x0B], // color
                3 => [0x0C, 0x0D, 0x1F, 0x1F], // texcoord0
                4 => [0x10, 0x1F, 0x1F, 0x1F], // texcoord0w
                5 => [0x0E, 0x0F, 0x1F, 0x1F], // texcoord1
                6 => [0x16, 0x17, 0x1F, 0x1F], // texcoord2
                8 => [0x12, 0x13, 0x14, 0x1F], // view
                _ => [0x1F, 0x1F, 0x1F, 0x1F], // dummy or reserved
            };
            let mut src_idx = 0usize;
            for comp in 0..4 {
                if (out.mask & (1 << comp)) != 0 {
                    let sem = table[src_idx];
                    if sem != 0x1F {
                        outmap[attr][comp] = sem;
                    }
                    src_idx += 1;
                }
            }
        }

        for (i, bytes) in outmap.iter().enumerate().take(total) {
            registers[REG_SHADER_OUTPUT_MAP + i] = u32::from_le_bytes(*bytes);
        }

        crate::raster::output_semantics(&registers)
    }
}

impl Dvlb {
    /// Constructs a prepared `ShaderUnit` loaded with this `DVLB`'s `DVLP` code,
    /// operand descriptors, and the given `DVLE`'s entry point and embedded constants.
    pub fn shader_unit(&self, dvle: &Dvle) -> ShaderUnit {
        let mut unit = ShaderUnit::new();
        let code_len = self.dvlp.program.len().min(PROGRAM_SIZE);
        unit.program[..code_len].copy_from_slice(&self.dvlp.program[..code_len]);
        let desc_len = self.dvlp.descriptors.len().min(DESCRIPTOR_SIZE);
        unit.descriptors[..desc_len].copy_from_slice(&self.dvlp.descriptors[..desc_len]);
        unit.entry_point = dvle.main_offset_words & (PROGRAM_SIZE as u32 - 1);

        for constant in &dvle.constants {
            match *constant {
                ShaderConstant::Bool { register, value } => {
                    if register < 16 {
                        if value {
                            unit.bool_uniforms |= 1 << register;
                        } else {
                            unit.bool_uniforms &= !(1 << register);
                        }
                    }
                }
                ShaderConstant::Int4 { register, value } => {
                    if (register as usize) < unit.int_uniforms.len() {
                        unit.int_uniforms[register as usize] = value;
                    }
                }
                ShaderConstant::Float4 { register, value } => {
                    if (register as usize) < FLOAT_UNIFORMS {
                        unit.float_uniforms[register as usize] = value;
                    }
                }
            }
        }

        unit.prepare();
        unit
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| format!("unexpected EOF reading u16 at 0x{offset:X}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| format!("unexpected EOF reading u32 at 0x{offset:X}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Parses a single raw `DVLB` shader binary.
pub fn parse_dvlb(bytes: &[u8]) -> Result<Dvlb, String> {
    parse_dvlb_slot(bytes, 0)
}

fn parse_dvlb_slot(bytes: &[u8], slot_index: usize) -> Result<Dvlb, String> {
    if bytes.len() < 0x10 || &bytes[..4] != DVLB_MAGIC {
        return Err(format!("slot {slot_index}: expected DVLB magic"));
    }
    let dvle_count = read_u32_le(bytes, 0x04)? as usize;
    let table_bytes = dvle_count
        .checked_mul(4)
        .ok_or_else(|| format!("slot {slot_index}: DVLE count overflow"))?;
    let dvlp_off = 0x08usize
        .checked_add(table_bytes)
        .ok_or_else(|| format!("slot {slot_index}: DVLP offset overflow"))?;
    if dvlp_off.checked_add(0x28).is_none_or(|end| end > bytes.len()) {
        return Err(format!("slot {slot_index}: DVLB header truncated"));
    }

    let mut dvle_offsets = Vec::with_capacity(dvle_count);
    for i in 0..dvle_count {
        dvle_offsets.push(read_u32_le(bytes, 0x08 + i * 4)? as usize);
    }

    if &bytes[dvlp_off..dvlp_off + 4] != DVLP_MAGIC {
        return Err(format!("slot {slot_index}: expected DVLP magic at 0x{dvlp_off:X}"));
    }
    let version = read_u32_le(bytes, dvlp_off + 0x04)?;
    let code_rel_off = read_u32_le(bytes, dvlp_off + 0x08)? as usize;
    let code_word_count = read_u32_le(bytes, dvlp_off + 0x0C)? as usize;
    let opdesc_rel_off = read_u32_le(bytes, dvlp_off + 0x10)? as usize;
    let opdesc_count = read_u32_le(bytes, dvlp_off + 0x14)? as usize;

    let code_abs = dvlp_off
        .checked_add(code_rel_off)
        .ok_or_else(|| format!("slot {slot_index}: DVLP code offset overflow"))?;
    let code_byte_len = code_word_count
        .checked_mul(4)
        .ok_or_else(|| format!("slot {slot_index}: DVLP code size overflow"))?;
    let code_bytes = bytes
        .get(code_abs..code_abs.saturating_add(code_byte_len))
        .filter(|s| s.len() == code_byte_len)
        .ok_or_else(|| format!("slot {slot_index}: DVLP code blob out of bounds"))?;
    let program: Vec<u32> = code_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect();

    let opdesc_abs = dvlp_off
        .checked_add(opdesc_rel_off)
        .ok_or_else(|| format!("slot {slot_index}: DVLP opdesc offset overflow"))?;
    let opdesc_byte_len = opdesc_count
        .checked_mul(8)
        .ok_or_else(|| format!("slot {slot_index}: DVLP opdesc size overflow"))?;
    let opdesc_bytes = bytes
        .get(opdesc_abs..opdesc_abs.saturating_add(opdesc_byte_len))
        .filter(|s| s.len() == opdesc_byte_len)
        .ok_or_else(|| format!("slot {slot_index}: DVLP opdesc table out of bounds"))?;
    let descriptors: Vec<u32> = opdesc_bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|entry| u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]))
        .collect();

    let mut dvles = Vec::with_capacity(dvle_count);
    for (di, doff) in dvle_offsets.into_iter().enumerate() {
        if doff.checked_add(0x40).is_none_or(|end| end > bytes.len())
            || &bytes[doff..doff + 4] != DVLE_MAGIC
        {
            return Err(format!("slot {slot_index} DVLE {di}: invalid DVLE header at 0x{doff:X}"));
        }
        let shader_type = bytes[doff + 0x06];
        let stage = match shader_type {
            0 => ShaderStage::Vertex,
            1 => ShaderStage::Geometry,
            other => {
                return Err(format!(
                    "slot {slot_index} DVLE {di}: unsupported shader type {other}"
                ))
            }
        };
        let merge_outputs = bytes[doff + 0x07] != 0;
        let main_offset_words = read_u32_le(bytes, doff + 0x08)?;
        let endmain_offset_words = read_u32_le(bytes, doff + 0x0C)?;
        let input_register_mask = read_u16_le(bytes, doff + 0x10)?;
        let output_register_mask = read_u16_le(bytes, doff + 0x12)?;
        let const_off = read_u32_le(bytes, doff + 0x18)? as usize;
        let const_cnt = read_u32_le(bytes, doff + 0x1C)? as usize;
        let out_off = read_u32_le(bytes, doff + 0x28)? as usize;
        let out_cnt = read_u32_le(bytes, doff + 0x2C)? as usize;

        let const_base = doff
            .checked_add(const_off)
            .ok_or_else(|| format!("slot {slot_index} DVLE {di}: constant table overflow"))?;
        let const_bytes = const_cnt
            .checked_mul(20)
            .ok_or_else(|| format!("slot {slot_index} DVLE {di}: constant count overflow"))?;
        if const_base.checked_add(const_bytes).is_none_or(|end| end > bytes.len()) {
            return Err(format!("slot {slot_index} DVLE {di}: constant table out of bounds"));
        }

        let mut constants = Vec::with_capacity(const_cnt);
        for ci in 0..const_cnt {
            let cpos = const_base + ci * 20;
            let ctype = read_u16_le(bytes, cpos)?;
            let cid = read_u16_le(bytes, cpos + 2)?;
            let raw = [
                read_u32_le(bytes, cpos + 4)?,
                read_u32_le(bytes, cpos + 8)?,
                read_u32_le(bytes, cpos + 12)?,
                read_u32_le(bytes, cpos + 16)?,
            ];
            let reg = (cid & 0xFF) as u8;
            match ctype {
                0 => constants.push(ShaderConstant::Bool {
                    register: reg,
                    value: (raw[0] & 1) != 0,
                }),
                1 => constants.push(ShaderConstant::Int4 {
                    register: reg,
                    value: raw.map(|v| (v & 0xFF) as u8),
                }),
                2 => constants.push(ShaderConstant::Float4 {
                    register: reg,
                    value: raw.map(decode_float24),
                }),
                _ => {}
            }
        }

        let out_base = doff
            .checked_add(out_off)
            .ok_or_else(|| format!("slot {slot_index} DVLE {di}: output table overflow"))?;
        let out_bytes = out_cnt
            .checked_mul(8)
            .ok_or_else(|| format!("slot {slot_index} DVLE {di}: output count overflow"))?;
        if out_base.checked_add(out_bytes).is_none_or(|end| end > bytes.len()) {
            return Err(format!("slot {slot_index} DVLE {di}: output table out of bounds"));
        }

        let mut outputs = Vec::with_capacity(out_cnt);
        for oi in 0..out_cnt {
            let opos = out_base + oi * 8;
            let type_id = read_u16_le(bytes, opos)?;
            let register = read_u16_le(bytes, opos + 2)?;
            let mask = bytes[opos + 4] & 0x0F;
            outputs.push(DvleOutput {
                type_id,
                register,
                mask,
            });
        }

        dvles.push(Dvle {
            index: di,
            stage,
            merge_outputs,
            main_offset_words,
            endmain_offset_words,
            input_register_mask,
            output_register_mask,
            constants,
            outputs,
        });
    }

    Ok(Dvlb {
        slot_index,
        dvlp: Dvlp {
            version,
            program,
            descriptors,
        },
        dvles,
    })
}

/// Parses a `MARV+KCAP`, `KCAP`, or standalone `DVLB` shader container into its constituent `DVLB`s.
pub fn parse_shader_pack(bytes: &[u8]) -> Result<Vec<Dvlb>, String> {
    let mut body = bytes;
    if bytes.len() >= 0x20 && &bytes[..4] == MARV_MAGIC {
        let payload_size = read_u32_le(bytes, 0x08)? as usize;
        let rest = &bytes[0x20..];
        body = if payload_size > 0 && payload_size <= rest.len() {
            &rest[..payload_size]
        } else {
            rest
        };
    }

    if body.len() >= 4 && &body[..4] == DVLB_MAGIC {
        return Ok(vec![parse_dvlb_slot(body, 0)?]);
    }

    if body.len() < 0x20 || &body[..4] != KCAP_MAGIC {
        return Err("unsupported shader pack header magic".to_owned());
    }

    let version = read_u32_le(body, 0x04)?;
    let kcap_size = read_u32_le(body, 0x08)? as usize;
    let slot_count = read_u32_le(body, 0x10)? as usize;
    let header_size = read_u32_le(body, 0x18)? as usize;

    let table_bytes = slot_count
        .checked_mul(8)
        .ok_or_else(|| "KCAP slot count overflow".to_owned())?;
    if version != 1
        || header_size < 0x20
        || header_size.checked_add(table_bytes).is_none_or(|end| end > body.len())
        || kcap_size > body.len()
    {
        return Err("malformed KCAP header in shader pack".to_owned());
    }

    let mut dvlbs = Vec::with_capacity(slot_count);
    for idx in 0..slot_count {
        let entry_off = header_size + idx * 8;
        let child_off = read_u32_le(body, entry_off)? as usize;
        let child_size = read_u32_le(body, entry_off + 4)? as usize;
        if child_off == 0 && child_size == 0 {
            continue;
        }
        if child_off < header_size
            || child_off
                .checked_add(child_size)
                .is_none_or(|end| end > body.len())
        {
            return Err(format!("KCAP shader slot {idx} out of bounds"));
        }
        dvlbs.push(parse_dvlb_slot(&body[child_off..child_off + child_size], idx)?);
    }

    Ok(dvlbs)
}

fn hash_bytes_fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01B3);
    }
    hash
}

/// Persistent on-disk cache mapping translated GLSL vertex shader source to validated SPIR-V words.
#[derive(Debug, Clone, Default)]
pub struct SpirvDiskCache {
    entries: HashMap<String, Vec<u32>>,
    dirty: bool,
}

impl SpirvDiskCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads a persisted SPIR-V cache file from disk, returning an empty cache if missing or corrupt.
    pub fn load(path: &Path) -> Self {
        match Self::try_load(path) {
            Some(cache) => cache,
            None => Self::default(),
        }
    }

    fn try_load(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if meta.len() < 20 || meta.len() > MAX_SPIRV_CACHE_BYTES {
            return None;
        }
        let data = std::fs::read(path).ok()?;
        if data.len() < 20 || &data[..4] != SPIRV_CACHE_MAGIC {
            return None;
        }
        let payload_end = data.len() - 8;
        let expected_sum = u64::from_le_bytes(data[payload_end..].try_into().ok()?);
        if hash_bytes_fnv1a64(&data[..payload_end]) != expected_sum {
            log::warn!("ignoring corrupt SPIR-V cache {}", path.display());
            return None;
        }

        let version = read_u32_le(&data, 4).ok()?;
        if version != SPIRV_CACHE_VERSION {
            return None;
        }
        let count = read_u32_le(&data, 8).ok()? as usize;
        let mut cursor = 12usize;
        let mut entries = HashMap::with_capacity(count.min(4096));

        for _ in 0..count {
            let src_len = read_u32_le(&data, cursor).ok()? as usize;
            cursor = cursor.checked_add(4)?;
            let src_end = cursor.checked_add(src_len)?;
            if src_end > payload_end {
                return None;
            }
            let source = std::str::from_utf8(&data[cursor..src_end]).ok()?.to_owned();
            cursor = src_end;

            let word_count = read_u32_le(&data, cursor).ok()? as usize;
            cursor = cursor.checked_add(4)?;
            let byte_len = word_count.checked_mul(4)?;
            let words_end = cursor.checked_add(byte_len)?;
            if word_count < 5 || words_end > payload_end {
                return None;
            }
            let words: Vec<u32> = data[cursor..words_end]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| u32::from_le_bytes(*c))
                .collect();
            if words[0] != SPIRV_WORD_MAGIC {
                return None;
            }
            cursor = words_end;
            entries.insert(source, words);
        }

        if cursor != payload_end {
            return None;
        }

        Some(Self {
            entries,
            dirty: false,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn get(&self, source: &str) -> Option<&[u32]> {
        self.entries.get(source).map(Vec::as_slice)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<u32>)> {
        self.entries.iter()
    }

    /// Merges another cache's entries into `self`.
    pub fn merge_from(&mut self, other: Self) {
        for (source, words) in other.entries {
            if !self.entries.contains_key(&source) {
                self.entries.insert(source, words);
                self.dirty = true;
            }
        }
    }

    /// Inserts a compiled `(source, spirv_words)` pair into the cache.
    pub fn insert(&mut self, source: String, words: Vec<u32>) {
        if words.first().copied() != Some(SPIRV_WORD_MAGIC) {
            return;
        }
        let changed = self.entries.get(&source) != Some(&words);
        if changed {
            self.entries.insert(source, words);
            self.dirty = true;
        }
    }

    /// Atomically persists the SPIR-V cache to `path`.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let mut keys: Vec<&String> = self.entries.keys().collect();
        keys.sort_unstable();

        let mut buf = Vec::with_capacity(1024 + keys.len() * 2048);
        buf.extend_from_slice(SPIRV_CACHE_MAGIC);
        buf.extend_from_slice(&SPIRV_CACHE_VERSION.to_le_bytes());
        buf.extend_from_slice(&(keys.len() as u32).to_le_bytes());

        for key in keys {
            let words = &self.entries[key];
            let src_bytes = key.as_bytes();
            buf.extend_from_slice(&(src_bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(src_bytes);
            buf.extend_from_slice(&(words.len() as u32).to_le_bytes());
            for &word in words {
                buf.extend_from_slice(&word.to_le_bytes());
            }
        }

        let checksum = hash_bytes_fnv1a64(&buf);
        buf.extend_from_slice(&checksum.to_le_bytes());

        static PARTIAL_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = PARTIAL_SEQ.fetch_add(1, Ordering::Relaxed);
        let partial = path.with_extension(format!("{}.{seq}.partial", std::process::id()));

        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create shader cache directory {}: {e}", parent.display()))?;
        }
        std::fs::write(&partial, &buf)
            .map_err(|e| format!("could not write temporary SPIR-V cache {}: {e}", partial.display()))?;
        if let Err(err) = std::fs::rename(&partial, path) {
            let _ = std::fs::remove_file(&partial);
            return Err(format!(
                "could not rename SPIR-V cache {} to {}: {err}",
                partial.display(),
                path.display()
            ));
        }

        self.dirty = false;
        Ok(())
    }

    /// Saves the cache only when new entries were inserted since the last load or save.
    pub fn save_if_dirty(&mut self, path: &Path) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        self.save(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn shaders_bin_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../extracted/romfs/library/shaders.bin")
    }

    #[test]
    fn parses_decode_shaders_bin_container_and_semantics() {
        let path = shaders_bin_path();
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let dvlbs = parse_shader_pack(&bytes).expect("parse MARV+KCAP+DVLB shaders.bin");

        assert_eq!(dvlbs.len(), 12, "expected 12 DVLB slots in shaders.bin");
        let total_dvles: usize = dvlbs.iter().map(|d| d.dvles.len()).sum();
        assert_eq!(total_dvles, 37, "expected 37 total DVLEs in shaders.bin");

        let total_words: usize = dvlbs.iter().map(|d| d.dvlp.program.len()).sum();
        assert_eq!(total_words, 2141, "expected 2141 total instruction words");

        let vertex_count = dvlbs
            .iter()
            .flat_map(|d| &d.dvles)
            .filter(|e| e.stage == ShaderStage::Vertex)
            .count();
        let geometry_count = dvlbs
            .iter()
            .flat_map(|d| &d.dvles)
            .filter(|e| e.stage == ShaderStage::Geometry)
            .count();
        assert_eq!(vertex_count, 32);
        assert_eq!(geometry_count, 5);

        // Slot 0 DVLE 0: position (o0) + color (o1), mask 0x0003
        let s0_e0 = dvlbs[0].dvles[0].semantics();
        assert_eq!(&s0_e0[0..4], &[0, 1, 2, 3]);
        assert_eq!(&s0_e0[4..8], &[4, 5, 6, 7]);
        assert!(s0_e0[8..].iter().all(|&v| v == crate::raster::SEMANTIC_MISSING));

        // Slot 10 DVLE 0: position (o0), color (o1), texcoord0 (o4), texcoord1 (o5), texcoord2 (o6), mask 0x0073
        let s10_e0 = dvlbs[10].dvles[0].semantics();
        assert_eq!(&s10_e0[0..4], &[0, 1, 2, 3]);
        assert_eq!(&s10_e0[4..8], &[4, 5, 6, 7]);
        assert_eq!(&s10_e0[8..10], &[16, 17]);
        assert_eq!(&s10_e0[10..12], &[20, 21]);
        assert_eq!(&s10_e0[12..14], &[24, 25]);

        // Verify all 7 DVLEs carrying type_id == 9 (dummy semantic: slots 2:1, 4:2, 5:1, 6:0, 6:1, 7:0, 7:1)
        // set their output register bits and leave dummy channels unmapped in output_semantics.
        for &(slot, entry_idx, expected_mask) in &[
            (2usize, 1usize, 0x007Fu16),
            (4, 2, 0x0003),
            (5, 1, 0x0003),
            (6, 0, 0x0007),
            (6, 1, 0x0007),
            (7, 0, 0x0007),
            (7, 1, 0x0007),
        ] {
            let dvle = &dvlbs[slot].dvles[entry_idx];
            assert!(
                dvle.outputs.iter().any(|o| o.type_id == 9),
                "expected dummy type_id 9 in slot {slot}:{entry_idx}"
            );
            assert_eq!(dvle.output_register_mask, expected_mask);
            let sem = dvle.semantics();
            assert_eq!(&sem[0..4], &[0, 1, 2, 3]);
        }

        // Verify synthetic DVLE with output_register_mask == 0 still enables dummy register bit in mask/total.
        let synthetic = Dvle {
            index: 0,
            stage: ShaderStage::Vertex,
            merge_outputs: false,
            main_offset_words: 0,
            endmain_offset_words: 1,
            input_register_mask: 0x0001,
            output_register_mask: 0,
            constants: Vec::new(),
            outputs: vec![
                DvleOutput { type_id: 0, register: 0, mask: 0xF },
                DvleOutput { type_id: 9, register: 1, mask: 0xF },
                DvleOutput { type_id: 2, register: 2, mask: 0xF },
            ],
        };
        let syn_sem = synthetic.semantics();
        assert_eq!(&syn_sem[0..4], &[0, 1, 2, 3]);
        assert_eq!(&syn_sem[4..8], &[8, 9, 10, 11]);
    }

    #[test]
    fn software_renderer_default_aot_methods_are_noops() {
        use crate::{Renderer, ShaderStats, SoftwareRenderer};
        let mut sw = SoftwareRenderer::default();
        sw.set_shader_cache_dir(Path::new("."));
        assert_eq!(sw.prewarm_dvlb_pack(b"invalid"), 0);
        assert_eq!(sw.shader_stats(), ShaderStats::default());
    }

    #[cfg(feature = "vulkan")]
    #[test]
    fn all_37_decode_dvles_translate_and_compile_to_spirv() {
        let bytes = std::fs::read(shaders_bin_path()).expect("read shaders.bin");
        let dvlbs = parse_shader_pack(&bytes).expect("parse shaders.bin");

        let mut compiled_count = 0usize;
        for dvlb in &dvlbs {
            for dvle in &dvlb.dvles {
                let unit = dvlb.shader_unit(dvle);
                let semantics = dvle.semantics();
                let glsl = unit.translate(&semantics).unwrap_or_else(|err| {
                    panic!(
                        "DVLB {} DVLE {} (entry {}) failed GLSL translation: {err}",
                        dvlb.slot_index, dvle.index, dvle.main_offset_words
                    )
                });
                let spirv = crate::shader::glsl::compile(&glsl).unwrap_or_else(|err| {
                    panic!(
                        "DVLB {} DVLE {} (entry {}) failed SPIR-V compilation: {err}\n{glsl}",
                        dvlb.slot_index, dvle.index, dvle.main_offset_words
                    )
                });
                assert!(spirv.len() >= 5);
                assert_eq!(spirv[0], SPIRV_WORD_MAGIC);
                compiled_count += 1;
            }
        }
        assert_eq!(compiled_count, 37);

        // Verify sequential PICA uploads leaving trailing instructions from a larger DVLB
        // produce identical GLSL source so prewarmed modules hit without recompilation.
        let mut dirty_unit = dvlbs[0].shader_unit(&dvlbs[0].dvles[0]);
        let short_dvlb = &dvlbs[1];
        let short_dvle = &short_dvlb.dvles[0];
        dirty_unit.program_write_offset = 0;
        for &word in &short_dvlb.dvlp.program {
            dirty_unit.upload_program(word);
        }
        dirty_unit.descriptor_write_offset = 0;
        for &desc in &short_dvlb.dvlp.descriptors {
            dirty_unit.upload_descriptor(desc);
        }
        dirty_unit.entry_point = short_dvle.main_offset_words;
        dirty_unit.prepare();

        let clean_unit = short_dvlb.shader_unit(short_dvle);
        assert_ne!(
            dirty_unit.fingerprint(),
            clean_unit.fingerprint(),
            "trailing words change full-array unit fingerprint"
        );
        let sem = short_dvle.semantics();
        assert_eq!(
            dirty_unit.translate(&sem).unwrap(),
            clean_unit.translate(&sem).unwrap(),
            "reachable GLSL source must match identically despite leftover words"
        );
    }

    #[cfg(feature = "vulkan")]
    #[test]
    fn spirv_disk_cache_roundtrips_and_rejects_corruption() {
        let bytes = std::fs::read(shaders_bin_path()).expect("read shaders.bin");
        let dvlbs = parse_shader_pack(&bytes).expect("parse shaders.bin");

        let mut cache = SpirvDiskCache::new();
        for dvlb in &dvlbs {
            for dvle in &dvlb.dvles {
                let unit = dvlb.shader_unit(dvle);
                let glsl = unit.translate(&dvle.semantics()).unwrap();
                if cache.get(&glsl).is_none() {
                    let spirv = crate::shader::glsl::compile(&glsl).unwrap();
                    cache.insert(glsl, spirv);
                }
            }
        }
        assert!(!cache.is_empty());
        assert!(cache.is_dirty());

        let temp_dir = std::env::temp_dir().join(format!(
            "zakuro-spirv-cache-test-{}-{}",
            std::process::id(),
            dvlbs.len()
        ));
        let cache_file = temp_dir.join("spirv_cache.bin");
        cache.save(&cache_file).expect("save SPIR-V disk cache");
        assert!(!cache.is_dirty());

        let loaded = SpirvDiskCache::load(&cache_file);
        assert_eq!(loaded.len(), cache.len());
        for (source, words) in cache.iter() {
            assert_eq!(loaded.get(source), Some(words.as_slice()));
        }

        // Flip a byte in the saved file and verify corrupt caches are rejected cleanly.
        let mut raw = std::fs::read(&cache_file).expect("read saved cache");
        let mid = raw.len() / 2;
        raw[mid] ^= 0x5A;
        std::fs::write(&cache_file, &raw).expect("write corrupted cache");
        let corrupted = SpirvDiskCache::load(&cache_file);
        assert!(corrupted.is_empty());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(feature = "vulkan")]
    #[test]
    fn hardware_prewarm_and_aot_draws_never_interpret() {
        use crate::registers::*;
        use crate::{Gpu, GpuMemory, SoftwareRenderer};

        struct FlatMem(Vec<u8>);
        impl GpuMemory for FlatMem {
            fn read(&mut self, addr: u32, out: &mut [u8]) {
                let a = addr as usize;
                out.copy_from_slice(&self.0[a..a + out.len()]);
            }
            fn write(&mut self, addr: u32, data: &[u8]) {
                let a = addr as usize;
                self.0[a..a + data.len()].copy_from_slice(data);
            }
            fn slice(&mut self, addr: u32, len: usize) -> Option<&[u8]> {
                self.0.get(addr as usize..addr as usize + len)
            }
            fn slice_mut(&mut self, addr: u32, len: usize) -> Option<&mut [u8]> {
                self.0.get_mut(addr as usize..addr as usize + len)
            }
        }

        let cache_dir = std::env::temp_dir().join(format!(
            "zakuro-hw-aot-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&cache_dir);

        let shaders_bytes = std::fs::read(shaders_bin_path()).expect("read shaders.bin");

        let mut gpu = Gpu::new();
        gpu.set_shader_cache_dir(&cache_dir);
        if gpu.enable_hardware_renderer(1, None, None).is_err() {
            // Skip gracefully on headless machines without a Vulkan ICD.
            return;
        }
        // Force real release-like non-waiting pipeline mode with AOT enabled on the GPU.
        if let Some(hw) = gpu.resources.hardware.as_mut() {
            hw.set_translates(true, false);
            hw.set_aot_shaders(true);
        }

        let prewarmed = gpu.prewarm_dvlb_pack(&shaders_bytes);
        assert_eq!(prewarmed, 37);
        assert_eq!(gpu.shader_stats().aot_prewarmed, 37);
        assert!(cache_dir.join("spirv_cache.bin").exists());

        // Issue a real command-list draw using a brand-new unprewarmed shader when GPU shading is active.
        let shades_on_gpu = gpu
            .resources
            .hardware
            .as_ref()
            .is_some_and(|hw| hw.shades());
        if shades_on_gpu {
            let mut mem = FlatMem(vec![0u8; 4 * 1024 * 1024]);
            let vbuf_addr = 0x10_0000u32;
            let vertices: [[f32; 4]; 3] = [
                [-0.5, -0.5, -0.5, 1.0],
                [0.5, -0.5, -0.5, 1.0],
                [0.0, 0.5, -0.5, 1.0],
            ];
            for (vi, v) in vertices.iter().enumerate() {
                for (ci, c) in v.iter().enumerate() {
                    let off = vbuf_addr as usize + (vi * 16) + ci * 4;
                    mem.0[off..off + 4].copy_from_slice(&c.to_le_bytes());
                }
            }

            // Minimal PICA shader: mov o0, v0; mov o1, c0; end
            const IDENTITY: u32 = 0x1B << 5 | 0x1B << 14 | 0x1B << 23;
            gpu.vertex_shader.descriptors[0] = 0xF | IDENTITY;
            gpu.vertex_shader.program[0] = (0x13 << 26) | (0 << 21) | (0 << 12);
            gpu.vertex_shader.program[1] = (0x13 << 26) | (1 << 21) | (0x20 << 12);
            gpu.vertex_shader.program[2] = 0x22 << 26;
            gpu.vertex_shader.float_uniforms[0] = [0.2, 0.8, 0.4, 1.0];
            gpu.vertex_shader.entry_point = 0;

            let f24 = |v: f32| -> u32 {
                if v == 0.0 {
                    return 0;
                }
                let bits = v.to_bits();
                let sign = (bits >> 31) & 1;
                let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 63;
                let mant = (bits >> 7) & 0xFFFF;
                (sign << 23) | ((exp as u32 & 0x7F) << 16) | mant
            };

            gpu.internal[REG_COLOR_BUFFER_ADDRESS] = 0x20_0000 >> 3;
            gpu.internal[REG_DEPTH_BUFFER_ADDRESS] = 0x28_0000 >> 3;
            gpu.internal[REG_COLOR_BUFFER_FORMAT] = 2; // RGBA8 (4 bytes)
            gpu.internal[REG_DEPTH_BUFFER_FORMAT] = 3; // D24S8
            gpu.internal[REG_FRAMEBUFFER_DIMENSIONS] = (1 << 24) | ((64 - 1) << 12) | 64;
            gpu.internal[REG_VIEWPORT_WIDTH] = f24(32.0);
            gpu.internal[REG_VIEWPORT_HEIGHT] = f24(32.0);
            gpu.internal[REG_VIEWPORT_XY] = 0;
            gpu.internal[REG_DEPTHMAP_ENABLE] = 1;
            gpu.internal[REG_VIEWPORT_DEPTH_RANGE] = f24(-1.0);
            gpu.internal[REG_VIEWPORT_DEPTH_NEAR] = f24(0.0);
            gpu.internal[REG_COLOR_BUFFER_WRITE] = 0xF;
            gpu.internal[REG_DEPTH_COLOR_MASK] = 0x1F01;
            gpu.internal[REG_SHADER_OUTPUT_TOTAL] = 2;
            gpu.internal[REG_SHADER_OUTPUT_MAP] = 0x0302_0100;
            gpu.internal[REG_SHADER_OUTPUT_MAP + 1] = 0x0B0A_0908;
            gpu.internal[REG_VS_OUTPUT_MASK] = 0x0003;
            gpu.internal[REG_VS_NUM_INPUT_ATTRIBUTES] = 0;
            gpu.internal[REG_VS_BLOCK + SHADER_INPUT_MAP_LOW] = 0;
            gpu.internal[REG_ATTRIBUTE_BASE] = vbuf_addr >> 3;
            gpu.internal[REG_ATTRIBUTE_FORMAT_LOW] = 0xF; // 4 floats on slot 0
            gpu.internal[REG_ATTRIBUTE_LOADER] = 0;
            gpu.internal[REG_ATTRIBUTE_LOADER + 1] = 0;
            gpu.internal[REG_ATTRIBUTE_LOADER + 2] = (1 << 28) | (16 << 16);
            gpu.internal[REG_VERTEX_COUNT] = 3;
            gpu.internal[REG_VERTEX_OFFSET] = 0;

            // Trigger draw via command list writing REG_DRAW_ARRAYS
            let cmd_addr = 0x30_0000u32;
            let header = (REG_DRAW_ARRAYS as u32) | (0xF << 16);
            mem.0[cmd_addr as usize..cmd_addr as usize + 4].copy_from_slice(&1u32.to_le_bytes());
            mem.0[cmd_addr as usize + 4..cmd_addr as usize + 8].copy_from_slice(&header.to_le_bytes());

            let mut sw = SoftwareRenderer::default();
            gpu.process_command_list(&mut mem, &mut sw, cmd_addr, 8);

            let stats = gpu.shader_stats();
            assert_eq!(
                stats.interpreted_draws, 0,
                "AOT mode must never fall back to shade.vert interpreter"
            );
            assert_eq!(stats.compiled_draws, 1);

            // Upload DVLB 0 (507 words) followed by shorter DVLB 1 (21 words) without zeroing
            // trailing instructions, then draw and verify prewarmed module reuse with 0 interpreter draws.
            let dvlbs = parse_shader_pack(&shaders_bytes).expect("parse shaders.bin");
            gpu.vertex_shader.program_write_offset = 0;
            for &w in &dvlbs[0].dvlp.program {
                gpu.vertex_shader.upload_program(w);
            }
            gpu.vertex_shader.descriptor_write_offset = 0;
            for &d in &dvlbs[0].dvlp.descriptors {
                gpu.vertex_shader.upload_descriptor(d);
            }
            gpu.vertex_shader.program_write_offset = 0;
            for &w in &dvlbs[1].dvlp.program {
                gpu.vertex_shader.upload_program(w);
            }
            gpu.vertex_shader.descriptor_write_offset = 0;
            for &d in &dvlbs[1].dvlp.descriptors {
                gpu.vertex_shader.upload_descriptor(d);
            }
            gpu.vertex_shader.entry_point = dvlbs[1].dvles[0].main_offset_words;
            gpu.internal[REG_VS_OUTPUT_MASK] = dvlbs[1].dvles[0].output_register_mask as u32;
            gpu.internal[REG_SHADER_OUTPUT_TOTAL] = 3;
            gpu.internal[REG_SHADER_OUTPUT_MAP] = 0x0302_0100;
            gpu.internal[REG_SHADER_OUTPUT_MAP + 1] = 0x0B0A_0908;
            gpu.internal[REG_SHADER_OUTPUT_MAP + 2] = 0x1F1F_0F0E;

            let hits_before = gpu.shader_stats().cache_hits;
            gpu.process_command_list(&mut mem, &mut sw, cmd_addr, 8);
            let stats_after = gpu.shader_stats();
            assert_eq!(stats_after.interpreted_draws, 0);
            assert_eq!(stats_after.compiled_draws, 2);
            assert!(
                stats_after.cache_hits > hits_before,
                "dirty-unit upload of prewarmed DVLB must hit prewarmed shader module cache"
            );
        }

        // Drop first GPU instance so both SPIR-V and pipeline caches flush to disk.
        drop(gpu);
        assert!(cache_dir.join("pipeline_cache.bin").exists());

        // Second GPU instance should hit persistent disk cache for all 37 prewarmed DVLEs.
        let mut gpu2 = Gpu::new();
        gpu2.set_shader_cache_dir(&cache_dir);
        gpu2.enable_hardware_renderer(1, None, None)
            .expect("second hardware renderer init");
        let prewarmed2 = gpu2.prewarm_dvlb_pack(&shaders_bytes);
        assert_eq!(prewarmed2, 37);
        let stats2 = gpu2.shader_stats();
        assert_eq!(stats2.aot_prewarmed, 37);
        assert!(
            stats2.cache_hits >= 37,
            "expected >= 37 disk cache hits on warm prewarm, got {}",
            stats2.cache_hits
        );

        drop(gpu2);
        let _ = std::fs::remove_dir_all(&cache_dir);
    }
}

