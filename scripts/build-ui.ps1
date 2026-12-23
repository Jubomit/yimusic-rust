# UI de release (beforeBuildCommand do tauri.conf.json). O dx nao apaga os .wasm/.js de builds
# anteriores, e o Tauri embute a pasta inteira no .exe: por isso ela e apagada antes.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$public = "target/dx/yimusic-ui/release/web/public"
if (Test-Path $public) { Remove-Item $public -Recurse -Force }
dx build --platform web --package yimusic-ui --release
exit $LASTEXITCODE
