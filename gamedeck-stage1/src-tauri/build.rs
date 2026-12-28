fn main() {
    tauri_build::build();
    let_unit_tests_start_on_windows();
}

/// Tauri needs version 6 of Windows' common controls. The app asks for it in
/// its own manifest, but the unit tests are a separate program without one, and
/// Windows refuses to start them. Set GAMEDECK_UNIT_TESTS only while running
/// `cargo test --lib`: the app itself must not end up with two manifests.
fn let_unit_tests_start_on_windows() {
    println!("cargo:rerun-if-env-changed=GAMEDECK_UNIT_TESTS");
    let wanted = std::env::var_os("GAMEDECK_UNIT_TESTS").is_some();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if wanted && msvc {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("windows.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
}
