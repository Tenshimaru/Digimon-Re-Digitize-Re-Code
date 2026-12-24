use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::io::Write;
use std::process::Command;

const WINDOWS_STACK_BYTES: usize = 8_388_608;

fn collect_files_recursive(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_files_recursive(root, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_posix = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_posix, path));
            }
        }
    }
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn pack_embedded_data(manifest_dir: &Path, out_dir: &Path) {
    println!("cargo:rerun-if-env-changed=DECODE_EMBED_DATA");
    let archive_path = out_dir.join("embedded_data.tar.gz");
    let count_path = out_dir.join("embedded_data.count");
    let stamp_path = out_dir.join("embedded_data.stamp");

    let profile = env::var("PROFILE").unwrap_or_default();
    let env_flag = env::var("DECODE_EMBED_DATA").unwrap_or_default();
    let should_embed = match env_flag.trim() {
        "1" | "true" | "TRUE" => true,
        "0" | "false" | "FALSE" => false,
        _ => profile == "release",
    };

    let data_root = manifest_dir
        .parent()
        .unwrap_or(manifest_dir)
        .join("port")
        .join("data");

    if !should_embed || !data_root.join("strings").join("strings_en_shared.json").is_file() {
        fs::write(&archive_path, &[]).expect("write empty embedded_data.tar.gz");
        fs::write(&count_path, "0").expect("write empty embedded_data.count");
        fs::write(&stamp_path, "").expect("write empty embedded_data.stamp");
        return;
    }

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for rel_file in [
        "strings/strings_en_shared.json",
        "strings/strings_pt_shared.json",
        "strings/strings_es_shared.json",
        "textures/dynamic_text_sprites.json",
        "fonts/ReCodeUI.ttf",
    ] {
        let full = data_root.join(rel_file);
        if full.is_file() {
            println!("cargo:rerun-if-changed={}", full.display());
            entries.push((rel_file.to_owned(), full));
        }
    }
    for rel_dir in ["subtitles", "qr", "mods/00040000000AFC00/textures"] {
        let full_dir = data_root.join(rel_dir);
        if full_dir.is_dir() {
            collect_files_recursive(&data_root, &full_dir, &mut entries);
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let file = fs::File::create(&archive_path).expect("create embedded_data.tar.gz");
    let gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    let mut tar_builder = tar::Builder::new(gz);

    let mut stamp_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (rel, path) in &entries {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read '{}': {e}", path.display()));
        stamp_hash = fnv1a_update(stamp_hash, rel.as_bytes());
        stamp_hash = fnv1a_update(stamp_hash, &bytes);
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar_builder
            .append_data(&mut header, rel, bytes.as_slice())
            .expect("append tar entry");
    }
    let mut gz = tar_builder.into_inner().expect("finish tar");
    gz.flush().expect("flush gzip");
    gz.finish().expect("finish gzip");

    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
    let stamp = format!("{pkg_ver}-{}-{stamp_hash:016x}", entries.len());
    fs::write(&count_path, entries.len().to_string()).expect("write embedded_data.count");
    fs::write(&stamp_path, stamp).expect("write embedded_data.stamp");
    println!(
        "cargo:warning=Embedded {} runtime data assets into Digimon Re-Digitize Re-Code.exe",
        entries.len()
    );
}

fn find_resource_compiler() -> Option<PathBuf> {
    let llvm_default = PathBuf::from(r"C:\Program Files\LLVM\bin\llvm-rc.exe");
    if llvm_default.is_file() {
        return Some(llvm_default);
    }
    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            for candidate in ["llvm-rc.exe", "rc.exe"] {
                let full = dir.join(candidate);
                if full.is_file() {
                    return Some(full);
                }
            }
        }
    }
    None
}

fn configure_static_recomp(manifest_dir: &Path, out_dir: &Path, target_family: &str, target_env: &str) {
    println!("cargo:rerun-if-env-changed=DECODE_STATIC_LIB_DIR");
    if env::var_os("CARGO_FEATURE_STATIC_RECOMP").is_none() {
        return;
    }

    let lib_dir = env::var_os("DECODE_STATIC_LIB_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            manifest_dir
                .parent()
                .unwrap_or(manifest_dir)
                .join("port")
                .join("static_lib")
        });

    let msvc_lib = lib_dir.join("recomp.lib");
    let gnu_archive = lib_dir.join("librecomp.a");
    println!("cargo:rerun-if-changed={}", msvc_lib.display());
    println!("cargo:rerun-if-changed={}", gnu_archive.display());

    if target_env == "msvc" {
        if msvc_lib.is_file() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
        } else if gnu_archive.is_file() {
            let staged = out_dir.join("recomp.lib");
            fs::copy(&gnu_archive, &staged).unwrap_or_else(|e| {
                panic!(
                    "failed to stage '{}' -> '{}': {e}",
                    gnu_archive.display(),
                    staged.display()
                )
            });
            println!("cargo:rustc-link-search=native={}", out_dir.display());
        } else {
            panic!(
                "static-recomp feature enabled, but neither '{}' nor '{}' exists. \
                 Set DECODE_STATIC_LIB_DIR or run scripts/build_standalone.ps1.",
                msvc_lib.display(),
                gnu_archive.display()
            );
        }
    } else if gnu_archive.is_file() {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    } else if msvc_lib.is_file() {
        let staged = out_dir.join("librecomp.a");
        fs::copy(&msvc_lib, &staged).unwrap_or_else(|e| {
            panic!(
                "failed to stage '{}' -> '{}': {e}",
                msvc_lib.display(),
                staged.display()
            )
        });
        println!("cargo:rustc-link-search=native={}", out_dir.display());
    } else {
        panic!(
            "static-recomp feature enabled, but neither '{}' nor '{}' exists. \
             Set DECODE_STATIC_LIB_DIR or run scripts/build_standalone.ps1.",
            gnu_archive.display(),
            msvc_lib.display()
        );
    }

    println!("cargo:rustc-link-lib=static=recomp");
    if target_family == "unix" {
        println!("cargo:rustc-link-lib=m");
    }
}

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/decode.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_family = env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    configure_static_recomp(&manifest_dir, &out_dir, &target_family, &target_env);
    pack_embedded_data(&manifest_dir, &out_dir);

    if target_os != "windows" {
        return;
    }

    // Recompiled ARM11 call trees require an 8 MiB main-thread stack on Windows (default is 1 MiB).
    match target_env.as_str() {
        "msvc" => println!("cargo:rustc-link-arg=/STACK:{WINDOWS_STACK_BYTES}"),
        _ => println!("cargo:rustc-link-arg=-Wl,--stack,{WINDOWS_STACK_BYTES}"),
    }

    let rc_file = manifest_dir.join("assets").join("icon.rc");
    let ico_file = manifest_dir.join("assets").join("decode.ico");
    if !rc_file.is_file() || !ico_file.is_file() {
        panic!(
            "missing Windows icon assets: {} or {}",
            rc_file.display(),
            ico_file.display()
        );
    }

    let res_file = out_dir.join("icon.res");

    let rc_bin = find_resource_compiler()
        .expect("Windows resource compiler (llvm-rc.exe or rc.exe) not found");
    let is_llvm_rc = rc_bin
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("llvm-rc"));

    let mut cmd = Command::new(&rc_bin);
    if is_llvm_rc {
        cmd.arg("/FO").arg(&res_file).arg(&rc_file);
    } else {
        cmd.arg(format!("/fo{}", res_file.display())).arg(&rc_file);
    }
    cmd.current_dir(Path::new(&manifest_dir).join("assets"));

    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("failed to execute {}: {e}", rc_bin.display()));
    assert!(
        status.success(),
        "{} failed with status {status}",
        rc_bin.display()
    );
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}
