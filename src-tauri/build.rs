//! Build script.
//!
//! `tauri-build` reads `DEP_TAURI_DEV` to define the `dev` cfg alias and panics
//! when the variable is missing. Cargo only provides it when `tauri` is listed as
//! a build-dependency of this crate. It is not one: `tauri` is the runtime we
//! already depend on normally, and adding it as a build-dependency duplicates the
//! whole dependency graph for the build script.
//!
//! The Tauri CLI sets the variable itself, so `tauri dev` and `tauri build` work.
//! A plain `cargo check`, `cargo clippy` or `cargo test` does not, which is what
//! CI and editors run. Rather than mutate this process's environment (which needs
//! `unsafe` and is denied workspace-wide), the script re-runs itself as a child
//! process with the variable set, then returns.
//!
//! The value mirrors `tauri`'s own build script: a build is a dev build unless
//! `custom-protocol` is enabled, which is exactly the CLI's production condition.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("DEP_TAURI_DEV").is_none() {
        let dev = !std::env::var("CARGO_FEATURE_CUSTOM_PROTOCOL").is_ok_and(|value| value == "1");
        let outer = std::env::current_exe().expect("build script path");
        let status = Command::new(outer)
            .env("DEP_TAURI_DEV", if dev { "true" } else { "false" })
            .status()
            .expect("re-run build script with DEP_TAURI_DEV set");
        // The child did the real work and printed the directives to our stdout,
        // which cargo captures from us. Its exit code decides the build result.
        match status.code() {
            Some(0) => return,
            Some(code) => std::process::exit(code),
            None => std::process::exit(1),
        }
    }

    copy_windows_runtime_dlls();
    tauri_build::build();
}

/// Stage the small MSVC runtime DLLs the Windows bundle ships beside the exe.
///
/// ONNX Runtime is loaded dynamically on demand on Windows (downloaded with the
/// OCR models), so `DirectML.dll` is no longer bundled. None of these binaries
/// live in the repo: this copies them from the build machine's System32 into
/// `resources/windows/` (gitignored) at build time so local and CI bundles match.
fn copy_windows_runtime_dlls() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dest = manifest.join("resources/windows");
    if std::fs::create_dir_all(&dest).is_err() {
        return;
    }
    // Clean up any stale DirectML.dll left from earlier builds.
    let _ = std::fs::remove_file(dest.join("DirectML.dll"));
    let system32 = std::env::var("SystemRoot")
        .map(|root| std::path::PathBuf::from(root).join("System32"))
        .ok();
    let sources: [(&str, Option<std::path::PathBuf>); 4] = [
        ("MSVCP140.dll", system32.clone()),
        ("MSVCP140_1.dll", system32.clone()),
        ("VCRUNTIME140.dll", system32.clone()),
        ("VCRUNTIME140_1.dll", system32),
    ];
    let production = std::env::var("PROFILE").as_deref() == Ok("release");
    for (name, dir) in sources {
        let found = dir
            .as_ref()
            .map(|d| d.join(name))
            .filter(|p| p.metadata().is_ok_and(|m| m.len() > 0));
        let Some(src) = found else {
            assert!(
                !production,
                "windows runtime DLL {name} not found; refusing to bundle a placeholder"
            );
            println!("cargo:warning=windows runtime DLL not found, bundle may miss {name}");
            let placeholder = dest.join(name);
            if !placeholder.exists() {
                let _ = std::fs::write(&placeholder, []);
            }
            continue;
        };
        if let Err(err) = std::fs::copy(&src, dest.join(name)) {
            println!("cargo:warning=could not stage {name}: {err}");
        }
    }
}
