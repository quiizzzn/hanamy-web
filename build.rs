//! Вшивает в exe иконку, имя для диспетчера задач и манифест.
use std::{env, path::PathBuf, process::Command};

fn main() {
    for f in ["assets/app.rc", "assets/app.manifest", "assets/icon.ico"] {
        println!("cargo:rerun-if-changed={f}");
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("app.res.o");
    let ok = Command::new("llvm-windres")
        .args(["-c", "65001", "-I", "assets", "assets/app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .expect("нужен llvm-windres из LLVM-MinGW, запускайте сборку через build.ps1");
    assert!(ok.success());
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
