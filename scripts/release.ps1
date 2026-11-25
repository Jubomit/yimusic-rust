# Release: gate completo + auditoria + instalador NSIS + artefatos como os do app atual.
# Saída em release\: o instalador, sbom.json, sbom-ui.json (CycloneDX) e SHA512SUMS.txt.
# Requer versões exatas: dioxus-cli 0.7.10, tauri-cli 2.12.6, cargo-audit 0.23.0,
# cargo-deny 0.22.1 e cargo-cyclonedx 0.5.10 (todas com --locked).
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name falhou (código $LASTEXITCODE)" }
}

Invoke-Step "fmt" { cargo fmt --all --check }
Invoke-Step "clippy" { cargo clippy --workspace --all-targets --locked -- -D warnings }
Invoke-Step "clippy (WASM)" { cargo clippy -p yimusic-ui --target wasm32-unknown-unknown --locked -- -D warnings }
Invoke-Step "testes" { cargo test --workspace --locked }
# Avisos conhecidos, todos fora do grafo x86_64-pc-windows-msvc:
# chrono/RUSTSEC-2026-0543 e proc-macro-error/RUSTSEC-2024-0370 (unmaintained),
# zbus_names/RUSTSEC-2026-0371, zvariant/RUSTSEC-2026-0370,
# zvariant_derive/RUSTSEC-2026-0372 e glib/RUSTSEC-2024-0429 (unsound).
# --deny warnings falha em qualquer aviso novo; vulnerabilidade real sempre falha.
Invoke-Step "cargo audit" {
    cargo audit --file Cargo.lock --deny warnings `
        --ignore RUSTSEC-2026-0543 `
        --ignore RUSTSEC-2024-0370 `
        --ignore RUSTSEC-2026-0371 `
        --ignore RUSTSEC-2026-0370 `
        --ignore RUSTSEC-2026-0372 `
        --ignore RUSTSEC-2024-0429
}
Invoke-Step "cargo deny" { cargo deny check advisories licenses bans sources }
Invoke-Step "security-check" { powershell -NoProfile -File scripts\security-check.ps1 -Strict }

$lockHash = (Get-FileHash Cargo.lock -Algorithm SHA256).Hash
Invoke-Step "instalador" { cargo tauri build }
if ((Get-FileHash Cargo.lock -Algorithm SHA256).Hash -ne $lockHash) {
    throw "Cargo.lock mudou durante o cargo tauri build; refaça o release com --locked"
}
# O beforeBuildCommand do tauri.conf.json gerou o frontendDist dentro do
# cargo tauri build. Escaneia essa saída (a mesma que o NSIS empacotou) antes
# de copiar ou publicar qualquer artefato; não roda dx build duas vezes.
$frontendDist = (Get-Content "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).build.frontendDist
$frontendDist = [System.IO.Path]::GetFullPath((Join-Path "src-tauri" $frontendDist))
Invoke-Step "segredos na UI" { powershell -NoProfile -File scripts\security-check.ps1 -Strict -Payload $frontendDist }

$out = "release"
New-Item -ItemType Directory -Force $out | Out-Null
$setup = Get-ChildItem "target\release\bundle\nsis\*.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
Copy-Item $setup.FullName $out -Force
Invoke-Step "segredos no instalador" { powershell -NoProfile -File scripts\security-check.ps1 -Strict -Installer $setup.FullName }
# SBOM do app (src-tauri) e da UI (yimusic-ui/Dioxus/WASM). O SBOM do
# src-tauri não inclui dependências da UI, que não é membro daquele pacote.
Invoke-Step "SBOM" { cargo cyclonedx --format json --override-filename sbom --manifest-path src-tauri\Cargo.toml }
Invoke-Step "SBOM (UI)" { cargo cyclonedx --format json --override-filename sbom-ui --manifest-path crates\yimusic-ui\Cargo.toml --target all }
Move-Item "src-tauri\sbom.json" (Join-Path $out "sbom.json") -Force
Move-Item "crates\yimusic-ui\sbom-ui.json" (Join-Path $out "sbom-ui.json") -Force
# O cargo-cyclonedx gera um SBOM por membro do workspace; só os dois acima
# são publicados. Remove os auxiliares para não sujar o checkout.
Get-ChildItem "crates", "src-tauri" -Recurse -File -Include sbom.json, sbom-ui.json |
    Remove-Item -Force
$uiSbom = Get-Content (Join-Path $out "sbom-ui.json") -Raw | ConvertFrom-Json
$uiNames = @($uiSbom.components | ForEach-Object { $_.name })
if (-not ($uiNames -contains "dioxus" -or $uiNames -contains "web-sys")) {
    throw "SBOM da UI não contém dioxus/web-sys"
}
$sums = @($setup, (Get-Item (Join-Path $out "sbom.json")), (Get-Item (Join-Path $out "sbom-ui.json"))) | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA512).Hash.ToLower(), $_.Name
}
$sums | Set-Content -Encoding ascii (Join-Path $out "SHA512SUMS.txt")
Write-Host "Release em $out"
Get-ChildItem $out | Format-Table Name, Length
