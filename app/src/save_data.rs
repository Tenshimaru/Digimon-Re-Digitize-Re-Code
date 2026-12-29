//! Preserve campaign saves and quick saves when the executable moves.

use crate::DECODE_MOD_ID_DIR as TITLE;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const PRODUCT: &str = "Digimon Re-Digitize Re-Code";
const SLOTS: [&str; 3] = ["d00.bin", "d01.bin", "d02.bin"];

pub(crate) fn local_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(PRODUCT).join("data"))
}

pub(crate) fn prepare(
    data: &Path,
    exe: &Path,
    workspace: &Path,
    cwd: &Path,
) -> io::Result<PathBuf> {
    let root = local_root().unwrap_or_else(|| data.to_owned());
    let mut sources = vec![
        data.to_owned(),
        exe.join("data"),
        workspace.join("port/data"),
        workspace.join("data"),
        cwd.to_owned(),
    ];
    if let Some(roaming) = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        sources.push(roaming.join(PRODUCT));
        sources.push(roaming.join("DecodeNative"));
    }
    sources.dedup();
    migrate(&root, &sources)
        .map_err(|err| io::Error::new(err.kind(), format!("{} ({err})", root.display())))?;
    Ok(root)
}

fn regular_file(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(meta.is_file()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn valid_save(path: &Path, size: u64, magic: &[u8; 4]) -> io::Result<bool> {
    if !regular_file(path)? {
        return Ok(false);
    }
    let mut file = File::open(path)?;
    if file.metadata()?.len() != size {
        return Ok(false);
    }
    let mut header = [0; 4];
    file.read_exact(&mut header)?;
    Ok(&header == magic)
}

// An incomplete state or a different title must not occupy a recoverable slot.
fn matches_title(path: &Path) -> io::Result<bool> {
    use std::io::Seek;
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if length < 20 {
        return Ok(false);
    }
    let mut header = [0; 12];
    file.read_exact(&mut header)?;
    let version_len = u32::from_le_bytes(header[8..].try_into().unwrap());
    if &header[..8] != b"ZAKUROST"
        || version_len as usize != zakuro::STATE_VERSION.len()
        || length < 20 + u64::from(version_len)
    {
        return Ok(false);
    }
    let mut version = [0; zakuro::STATE_VERSION.len()];
    file.read_exact(&mut version)?;
    let mut id = [0; 8];
    file.read_exact(&mut id)?;
    if version != zakuro::STATE_VERSION.as_bytes()
        || u64::from_le_bytes(id) != crate::DECODE_PROGRAM_ID
    {
        return Ok(false);
    }
    // Runtime state and four memory banks, each prefixed with its compressed size.
    let mut remaining = length - 20 - u64::from(version_len);
    for _ in 0..5 {
        if remaining < 8 {
            return Ok(false);
        }
        let mut size = [0; 8];
        file.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        if size < 5 || size > remaining - 8 || size > i64::MAX as u64 {
            return Ok(false);
        }
        file.seek_relative(size as i64)?;
        remaining -= 8 + size;
    }
    Ok(remaining == 0)
}

// Publish a complete copy without replacing a file created by another instance.
fn import(from: &Path, to: &Path) -> io::Result<()> {
    if to.try_exists()? {
        return Ok(());
    }
    let mut input = File::open(from)?;
    let mut attempt = 0u32;
    let (staging, mut output) = loop {
        let staging = to.with_extension(format!("import-{}-{attempt}", std::process::id()));
        match File::create_new(&staging) {
            Ok(output) => break (staging, output),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);
        match fs::hard_link(&staging, to) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            result => result,
        }
    })();
    fs::remove_file(staging)?;
    result
}

// Finish copying a single source before exposing any of its slots. The ready
// directory survives a crash and can be resumed even if the old disk is gone.
fn stage_campaign(old: &Path, ready: &Path) -> io::Result<bool> {
    let mut files = Vec::new();
    for slot in SLOTS {
        if valid_save(&old.join(slot), 16_384, b"DXDR")? {
            files.push((old.join(slot), slot));
        }
    }
    if files.is_empty() {
        return Ok(false);
    }
    let info = old.with_extension("format");
    if regular_file(&info)? && info.metadata()?.len() == 16 {
        files.push((info, "archive.format"));
    }
    if valid_save(&old.join("sysData.bin"), 1024, b"SXDR")? {
        files.push((old.join("sysData.bin"), "sysData.bin"));
    }
    let staging = ready.with_extension("staging");
    if staging.try_exists()? {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir(&staging)?;
    for (source, name) in files {
        import(&source, &staging.join(name))?;
    }
    fs::rename(staging, ready)?;
    Ok(true)
}

fn migrate(root: &Path, sources: &[PathBuf]) -> io::Result<()> {
    let saves = Path::new("user/savedata").join(TITLE);
    let states = Path::new("states").join(TITLE);
    let dest = root.join(&saves);
    fs::create_dir_all(root)?;
    let mut marker = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".recode-save-import-v1"))?;
    marker.try_lock().map_err(io::Error::from)?;
    let mut done = String::new();
    marker.read_to_string(&mut done)?;
    let ready = root.join(".recode-campaign.ready");
    if done.contains('C') && ready.try_exists()? {
        fs::remove_dir_all(&ready)?;
    }
    if done.contains('C') && done.contains('Q') {
        return Ok(());
    }

    // Only one campaign supplies an archive. Mixing system data and slots from
    // different installations can change the profile selected at the title.
    let mut has_slots = done.contains('C');
    for slot in SLOTS {
        has_slots |= dest.join(slot).try_exists()?;
    }
    let mut pending = ready.try_exists()?;
    let mut has_states = done.contains('Q');
    for source in sources.iter().filter(|s| s.as_path() != root) {
        if !has_slots && !pending {
            pending = stage_campaign(&source.join(&saves), &ready)?;
        }
        let dir = source.join(&states);
        if !has_states && dir.try_exists()? {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if entry.file_type()?.is_file()
                    && name
                        .to_str()
                        .and_then(|s| s.strip_suffix(".state"))
                        .is_some_and(|s| s.parse::<u8>().is_ok())
                    && matches_title(&entry.path())?
                {
                    fs::create_dir_all(root.join(&states))?;
                    import(&entry.path(), &root.join(&states).join(name))?;
                    has_states = true;
                }
            }
        }
    }
    if pending {
        fs::create_dir_all(&dest)?;
        let info = ready.join("archive.format");
        if regular_file(&info)? {
            import(&info, &dest.with_extension("format"))?;
        }
        for name in ["sysData.bin"].into_iter().chain(SLOTS) {
            if regular_file(&ready.join(name))? {
                import(&ready.join(name), &dest.join(name))?;
            }
        }
        has_slots = true;
    }
    // An empty install may be launched before the old one. Keep looking until
    // progress is found, then respect any intentional slot deletions.
    if has_slots && !done.contains('C') {
        marker.write_all(b"C")?;
    }
    if has_states && !done.contains('Q') {
        marker.write_all(b"Q")?;
    }
    if has_slots || has_states {
        marker.sync_all()?;
    }
    if pending {
        fs::remove_dir_all(ready)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("recode-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn migrate_progress_once_without_overwriting_or_repopulating_deleted_slots() {
        let tmp = profile("move");
        let old = tmp.join("old");
        let new = tmp.join("profile");
        let saves = Path::new("user/savedata").join(TITLE);
        let states = Path::new("states").join(TITLE);
        let sources = [tmp.join("empty"), old.clone()];
        migrate(&new, &sources).unwrap();
        fs::create_dir_all(old.join(&saves)).unwrap();
        fs::create_dir_all(old.join(&states)).unwrap();
        fs::create_dir_all(new.join(&states)).unwrap();
        let mut slot = vec![0; 16_384];
        slot[..4].copy_from_slice(b"DXDR");
        let mut sys = vec![0; 1024];
        sys[..4].copy_from_slice(b"SXDR");
        fs::write(old.join(&saves).join("d00.bin"), &slot).unwrap();
        fs::write(old.join(&saves).join("d01.bin"), b"DXDR").unwrap();
        fs::write(old.join(&saves).join("sysData.bin"), &sys).unwrap();
        fs::write(old.join(&saves).with_extension("format"), [1; 16]).unwrap();
        let mut state = b"ZAKUROST".to_vec();
        state.extend_from_slice(&(zakuro::STATE_VERSION.len() as u32).to_le_bytes());
        state.extend_from_slice(zakuro::STATE_VERSION.as_bytes());
        state.extend_from_slice(&crate::DECODE_PROGRAM_ID.to_le_bytes());
        for _ in 0..5 {
            state.extend_from_slice(&6_u64.to_le_bytes());
            state.extend_from_slice(&[1, 0, 0, 0, 0x10, 0]);
        }
        fs::write(old.join(&states).join("1.state"), &state).unwrap();
        fs::write(old.join(&states).join("2.state"), &state).unwrap();
        fs::write(old.join(&states).join("3.state"), b"truncated").unwrap();
        fs::write(old.join(&states).join("4.state"), &state[..state.len() - 1]).unwrap();
        let mut other = state.clone();
        other[12] ^= 1;
        fs::write(old.join(&states).join("5.state"), other).unwrap();
        fs::write(new.join(&states).join("1.state"), b"current").unwrap();
        migrate(&new, &sources).unwrap();
        assert_eq!(fs::read(new.join(&saves).join("d00.bin")).unwrap(), slot);
        assert!(!new.join(&saves).join("d01.bin").exists());
        assert_eq!(fs::read(new.join(&saves).join("sysData.bin")).unwrap(), sys);
        assert_eq!(
            fs::read(new.join(&saves).with_extension("format")).unwrap(),
            [1; 16]
        );
        assert_eq!(
            fs::read(new.join(&states).join("1.state")).unwrap(),
            b"current"
        );
        assert_eq!(fs::read(new.join(&states).join("2.state")).unwrap(), state);
        assert!(!new.join(&states).join("3.state").exists());
        assert!(!new.join(&states).join("4.state").exists());
        assert!(!new.join(&states).join("5.state").exists());
        fs::remove_file(new.join(&saves).join("d00.bin")).unwrap();
        migrate(&new, &sources).unwrap();
        assert!(!new.join(&saves).join("d00.bin").exists());
        assert_eq!(fs::read(old.join(&saves).join("d00.bin")).unwrap(), slot);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn interrupted_campaign_import_resumes_without_the_old_installation() {
        let tmp = profile("resume");
        let dest = tmp.join("profile");
        let saves = dest.join("user/savedata").join(TITLE);
        let old = tmp.join("old");
        fs::create_dir_all(&saves).unwrap();
        fs::create_dir(&old).unwrap();
        let mut slot = vec![0; 16_384];
        slot[..4].copy_from_slice(b"DXDR");
        fs::write(old.join("d00.bin"), &slot).unwrap();
        fs::write(old.join("d02.bin"), &slot).unwrap();
        assert!(stage_campaign(&old, &dest.join(".recode-campaign.ready")).unwrap());
        fs::write(saves.join("d00.bin"), b"newer").unwrap();
        fs::remove_dir_all(&old).unwrap();
        migrate(&dest, &[]).unwrap();
        assert_eq!(fs::read(saves.join("d00.bin")).unwrap(), b"newer");
        assert_eq!(fs::read(saves.join("d02.bin")).unwrap(), slot);
        assert!(!dest.join(".recode-campaign.ready").exists());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn an_existing_campaign_wins_even_without_a_migration_marker() {
        let tmp = profile("keep");
        let dest = tmp.join("profile");
        let saves = Path::new("user/savedata").join(TITLE);
        fs::create_dir_all(dest.join(&saves)).unwrap();
        fs::create_dir_all(tmp.join(&saves)).unwrap();
        fs::write(dest.join(&saves).join("d02.bin"), b"keep").unwrap();
        let mut slot = vec![0; 16_384];
        slot[..4].copy_from_slice(b"DXDR");
        fs::write(tmp.join(&saves).join("d00.bin"), slot).unwrap();
        migrate(&dest, std::slice::from_ref(&tmp)).unwrap();
        assert_eq!(
            fs::read(dest.join(&saves).join("d02.bin")).unwrap(),
            b"keep"
        );
        assert!(!dest.join(&saves).join("d00.bin").exists());
        fs::remove_dir_all(tmp).unwrap();
    }
}
