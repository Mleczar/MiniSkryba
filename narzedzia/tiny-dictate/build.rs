//! Kompiluje zasoby Windows (ikona exe + wersja) przez windres (WinLibs GNU).
//! Gdy windres nie jest w PATH, build leci dalej bez ikony (ostrzeżenie).
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/ikona.ico");
    println!("cargo:rerun-if-changed=assets/miniskryba.rc");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into()));
    let obj = out_dir.join("miniskryba_res.o");
    let status = Command::new("windres")
        .args([
            "--include",
            "assets",
            "-i",
            "assets/miniskryba.rc",
            "-o",
            &obj.to_string_lossy(),
            "-O",
            "coff",
        ])
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
        }
        _ => {
            println!("cargo:warning=windres niedostepny — exe bez ikony/zasobow");
        }
    }
}
