// Shared build script (included by watchy/build.rs and watchy-watcher/build.rs): embeds assets/icon.ico as the exe
// icon (resource ICON 1) with the Windows SDK's rc.exe (env RC, else the newest one in Windows Kits 10). No crates.
// Without rc.exe the exe builds without an icon (warning).

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RC") {
        return Some(PathBuf::from(p));
    }
    let base = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut v: Vec<PathBuf> = std::fs::read_dir(base).ok()?.filter_map(|e| e.ok())
        .map(|e| e.path().join("x64").join("rc.exe")).filter(|p| p.is_file()).collect();
    v.sort();
    v.pop()
}

fn main() {
    let ico = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("assets").join("icon.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed=../build_icon.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe (Windows SDK) not found: the exe gets no icon");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_file = out.join("icon.rc");
    let ico_abs = ico.canonicalize().unwrap_or(ico);
    let ico_s = ico_abs.display().to_string().trim_start_matches(r"\\?\").replace('\\', "\\\\");
    std::fs::write(&rc_file, format!("1 ICON \"{ico_s}\"\n")).expect("write icon.rc");
    let res = out.join("icon.res");
    let ok = Command::new(&rc).arg("/nologo").arg("/fo").arg(&res).arg(&rc_file).status().map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=rc.exe failed: the exe gets no icon");
    }
}
