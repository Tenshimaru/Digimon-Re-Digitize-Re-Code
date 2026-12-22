use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const WINDOWS_STACK_BYTES: usize = 8_388_608;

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
