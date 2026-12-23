//! Self-contained runtime data extraction for `Digimon Re-Digitize Re-Code.exe`.
//!
//! Release builds embed localization strings, cutscene subtitles, `ReCodeUI.ttf`,
//! dynamic UI-font sprite metadata, Colosseum QR cards, and 4x HD localized
//! textures in a gzipped tar archive inside the executable so the single `.exe`
//! runs anywhere without sidecar folders.

use std::fs;
use std::io::{self, Cursor};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use tar::Archive;

const EMBEDDED_DATA_TAR_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded_data.tar.gz"));
const EMBEDDED_DATA_COUNT_STR: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded_data.count"));
const EMBEDDED_DATA_STAMP: &str = include_str!(concat!(env!("OUT_DIR"), "/embedded_data.stamp"));
const STAMP_FILE_NAME: &str = ".embedded_payload_stamp";

pub fn has_embedded_payload() -> bool {
    !EMBEDDED_DATA_TAR_GZ.is_empty() && !EMBEDDED_DATA_STAMP.trim().is_empty()
}

pub fn embedded_payload_bytes() -> usize {
    EMBEDDED_DATA_TAR_GZ.len()
}

fn embedded_entry_count() -> usize {
    EMBEDDED_DATA_COUNT_STR.trim().parse().unwrap_or(0)
}

fn is_dir_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".recode-write-probe-{}", std::process::id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Choose a writable data directory, falling back to `%LOCALAPPDATA%` when the
/// executable lives in a read-only folder (for example `Program Files`).
pub fn ensure_writable_data_dir(preferred: &Path) -> PathBuf {
    if is_dir_writable(preferred) {
        return preferred.to_path_buf();
    }
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
        let fallback = PathBuf::from(local_app)
            .join("Digimon Re-Digitize Re-Code")
            .join("data");
        if is_dir_writable(&fallback) {
            return fallback;
        }
    }
    preferred.to_path_buf()
}

fn safe_relative_path(raw: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

pub fn needs_extraction(data_dir: &Path) -> bool {
    if !has_embedded_payload() {
        return false;
    }
    let stamp_path = data_dir.join(STAMP_FILE_NAME);
    match fs::read_to_string(stamp_path) {
        Ok(existing) => existing.trim() != EMBEDDED_DATA_STAMP.trim(),
        Err(_) => true,
    }
}

/// Extracts bundled runtime assets into `data_dir` when missing or stale.
/// Existing user files (`recode_config.json`, `installed_rom.txt`, `lang.txt`,
/// saves) are never overwritten because they are not part of the bundle.
pub fn extract_if_needed<F>(data_dir: &Path, mut on_progress: F) -> Result<usize, String>
where
    F: FnMut(usize, usize, &str),
{
    if !needs_extraction(data_dir) {
        return Ok(0);
    }

    fs::create_dir_all(data_dir)
        .map_err(|e| format!("cannot create data directory '{}': {e}", data_dir.display()))?;

    let gz = GzDecoder::new(Cursor::new(EMBEDDED_DATA_TAR_GZ));
    let mut archive = Archive::new(gz);
    let total = embedded_entry_count().max(1);
    let mut extracted = 0usize;

    let entries = archive
        .entries()
        .map_err(|e| format!("corrupted embedded payload archive: {e}"))?;

    for item in entries {
        let mut entry = item.map_err(|e| format!("failed reading embedded entry: {e}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|e| format!("invalid embedded entry path: {e}"))?
            .into_owned();
        let Some(rel) = safe_relative_path(&raw_path) else {
            continue;
        };
        let target = data_dir.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create '{}': {e}", parent.display()))?;
        }
        let mut out_file = fs::File::create(&target)
            .map_err(|e| format!("cannot write '{}': {e}", target.display()))?;
        io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("failed extracting '{}': {e}", target.display()))?;
        extracted += 1;
        on_progress(extracted, total.max(extracted), &rel.to_string_lossy());
    }

    let stamp_path = data_dir.join(STAMP_FILE_NAME);
    fs::write(&stamp_path, format!("{}\n", EMBEDDED_DATA_STAMP.trim()))
        .map_err(|e| format!("failed writing payload stamp: {e}"))?;

    Ok(extracted)
}
