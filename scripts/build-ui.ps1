$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$public = "target/dx/yimusic-ui/release/web/public"
if (Test-Path $public) { Remove-Item $public -Recurse -Force }
dx build --platform web --package yimusic-ui --release
exit $LASTEXITCODE
