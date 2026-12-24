include!("src/manifest.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/manifest.rs");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("falha no tauri-build");
}
