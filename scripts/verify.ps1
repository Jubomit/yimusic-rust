# Gate local: o mesmo que o CI roda, na mesma ordem, com tempo por etapa.
#   .\scripts\verify.ps1            fmt, clippy host/WASM, testes, audit, deny, security-check
#   .\scripts\verify.ps1 -Build     + UI (dx), clippy na spec do cargo tauri build e instalador
#   .\scripts\verify.ps1 -Offline   cargo audit/deny sem buscar o advisory-db
# Requer as versoes do CI: dioxus-cli 0.7.10 e tauri-cli 2.12.6 (so com -Build),
# cargo-audit 0.23.0 e cargo-deny 0.22.1.
param(
    [switch]$Build,
    [switch]$Offline
)
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })

$results = New-Object System.Collections.Generic.List[object]

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    $sw = [Diagnostics.Stopwatch]::StartNew()
    & $cmd
    $code = $LASTEXITCODE
    $sw.Stop()
    $results.Add([pscustomobject]@{ Etapa = $name; Segundos = [math]::Round($sw.Elapsed.TotalSeconds, 1) })
    if ($code -ne 0) { throw "$name falhou (codigo $code)" }
}

function Test-Tool($exe) { [bool](Get-Command $exe -ErrorAction SilentlyContinue) }

$offlineFlag = @()
if ($Offline) { $offlineFlag = @("--offline") }

try {
    Invoke-Step "fmt" { cargo fmt --all --check }
    Invoke-Step "clippy (host)" { cargo clippy --workspace --all-targets --locked -- -D warnings }
    Invoke-Step "clippy (WASM)" { cargo clippy -p yimusic-ui --target wasm32-unknown-unknown --locked -- -D warnings }
    Invoke-Step "testes" { cargo test --workspace --locked }
    if (Test-Tool "node") {
        Invoke-Step "testes JS (preload)" { node tests/unit/preload-settings.mjs }
        Invoke-Step "css-audit (literais do design system)" { node scripts/css-audit.mjs }
        Invoke-Step "compliance-guard" { node scripts/compliance-guard.mjs }
    } else {
        Write-Host "(node ausente: testes JS do preload, css-audit e compliance-guard nao rodaram)"
    }

    $auditArgs = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "scripts\audit-ignores.ps1")
    if ($Offline) { $auditArgs += "-Offline" }
    Invoke-Step "cargo audit (ignores condicionais)" { powershell @auditArgs }
    Invoke-Step "cargo deny" { cargo deny @offlineFlag check advisories licenses bans sources }
    Invoke-Step "security-check" { powershell -NoProfile -ExecutionPolicy Bypass -File scripts\security-check.ps1 -Strict }

    if ($Build) {
        if (-not (Test-Tool "dx")) { throw "dx (dioxus-cli 0.7.10) nao encontrado; necessario para -Build" }
        Invoke-Step "UI (WASM)" { powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-ui.ps1 }
        # Mesma spec do cargo tauri build (release + custom-protocol).
        Invoke-Step "clippy (spec do cargo tauri build)" { cargo clippy -p yimusic --release --locked --features tauri/custom-protocol -- -D warnings }
        . (Join-Path $PSScriptRoot "cargo-neutro.ps1")
        Invoke-Step "instalador" { cargo tauri build }
    } else {
        Write-Host "(sem -Build: UI, clippy na spec de release e instalador nao rodaram)"
    }
} finally {
    Write-Host ""
    Write-Host "Tempo por etapa:"
    $results | Format-Table -AutoSize | Out-String | Write-Host
}
Write-Host "verify: OK"
