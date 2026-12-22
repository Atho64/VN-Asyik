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

/// Stage the Windows runtime DLLs the bundle ships beside the exe.
///
/// ort's prebuilt ONNX Runtime needs `DirectML.dll` (its `copy-dylibs`
/// feature drops it in the profile directory) plus the MSVC runtime. None of
/// these binaries live in the repo: this copies them into
/// `resources/windows/` (gitignored) at build time, from the ort package
/// output and the build machine's System32, so local and CI bundles match.
/// A missing source is a warning, not a failure: `cargo check` on a machine
/// without the prebuilt still works, and only bundling would notice.
fn copy_windows_runtime_dlls() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dest = manifest.join("resources/windows");
    if std::fs::create_dir_all(&dest).is_err() {
        return;
    }
    // OUT_DIR is target/<profile>/build/<crate>-<hash>/out; the profile
    // directory three levels up is where ort's copy-dylibs puts DirectML.dll.
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let profile_dir = out_dir.ancestors().nth(3).map(std::path::Path::to_path_buf);
    let system32 = std::env::var("SystemRoot")
        .map(|root| std::path::PathBuf::from(root).join("System32"))
        .ok();
    let sources: [(&str, Option<std::path::PathBuf>); 5] = [
        ("DirectML.dll", profile_dir),
        ("MSVCP140.dll", system32.clone()),
        ("MSVCP140_1.dll", system32.clone()),
        ("VCRUNTIME140.dll", system32.clone()),
        ("VCRUNTIME140_1.dll", system32),
    ];
    // A production (custom-protocol) build must never bundle the empty
    // placeholder: v1.0.3 shipped one and Windows refused to start the app
    // with "Bad Image" 0xc0000020. Fail the build instead.
    // PROFILE is the reliable signal: this crate defines no custom-protocol
    // feature of its own, so CARGO_FEATURE_CUSTOM_PROTOCOL is never set and
    // the first version of this guard never fired in CI.
    let production = std::env::var("PROFILE").as_deref() == Ok("release");
    for (name, dir) in sources {
        let found = dir
            .as_ref()
            .map(|d| d.join(name))
            .filter(|p| p.metadata().is_ok_and(|m| m.len() > 0))
            .or_else(|| {
                // ort copy-dylibs may drop the DLL in deps/ instead of the
                // profile root depending on the build layout.
                dir.as_ref()
                    .map(|d| d.join("deps").join(name))
                    .filter(|p| p.metadata().is_ok_and(|m| m.len() > 0))
            })
            .or_else(|| {
                // In CI the DLL was not in either place; ort-sys downloads
                // its prebuilt into target/<profile>/build/ort-sys-*/out,
                // so search the build output tree a few levels deep.
                let build_dir = dir.as_ref()?.join("build");
                find_in_tree(&build_dir, name, 4)
            })
            .or_else(|| {
                // ort-sys caches downloaded prebuilts under
                // %LOCALAPPDATA%\ort.pyke.io\dfbin\<target>\<hash>\ and
                // copy-dylibs symlinks them into the profile directory;
                // search the cache directly in case the symlink is not
                // there yet when this script runs.
                let cache = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                    .join("ort.pyke.io");
                find_in_tree(&cache, name, 5)
            });
        let Some(src) = found else {
            assert!(
                !production,
                "windows runtime DLL {name} not found; refusing to bundle a placeholder"
            );
            println!("cargo:warning=windows runtime DLL not found, bundle may miss {name}");
            // tauri-build validates that bundle resources exist even for
            // `cargo clippy`/`cargo check`, where ort may not have produced
            // DirectML.dll yet. Stage an empty placeholder so those pass.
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

/// Depth-limited search for a non-empty file named `name` under `root`.
fn find_in_tree(root: &std::path::Path, name: &str, depth: usize) -> Option<std::path::PathBuf> {
    if depth == 0 {
        return None;
    }
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_in_tree(&path, name, depth - 1) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|f| f == name)
            && path.metadata().is_ok_and(|m| m.len() > 0)
        {
            return Some(path);
        }
    }
    None
}
