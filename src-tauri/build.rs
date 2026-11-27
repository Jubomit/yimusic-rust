// A-03: `include!` nao registra dependencia para o Cargo. Sem esta linha,
// editar so o manifest.rs deixa o manifesto de permissoes desatualizado.
include!("src/manifest.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/manifest.rs");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("falha no tauri-build");
}
