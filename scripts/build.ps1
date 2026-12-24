# Gate de validação + instalador NSIS em target\release\bundle\nsis.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name falhou (código $LASTEXITCODE)" }
}

Invoke-Step "fmt" { cargo fmt --all --check }
Invoke-Step "clippy" { cargo clippy --workspace --all-targets -- -D warnings }
Invoke-Step "testes" { cargo test --workspace }
$ui = "target\dx\yimusic-ui\release\web\public"
if (Test-Path $ui) { Remove-Item $ui -Recurse -Force }
Invoke-Step "instalador" { cargo tauri build }
