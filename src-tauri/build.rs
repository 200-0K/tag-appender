use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        // The MP3 encoder asks what the processor can do. In code from clang, this library of clang answers that, but
        // Rust does not link it by itself.
        let found = Command::new("clang").arg("--print-runtime-dir").output().expect("clang is missing");
        let folder = String::from_utf8(found.stdout).expect("clang names a folder");
        println!("cargo::rustc-link-arg={}/libclang_rt.osx.a", folder.trim());
    }
    tauri_build::build();
}
