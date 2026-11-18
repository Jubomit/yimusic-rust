# Abre o app em modo dev (dx serve + janela Tauri com hot reload da UI).
# Dados em %APPDATA%\YiMusic-rust-dev (nunca nos dados do app instalado).
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
cargo tauri dev
