# Release: gate completo + auditoria + instalador NSIS + artefatos como os do app antigo.
# Saída em release\ (publicada): o instalador e SHA512SUMS.txt.
# Saída em target\sbom\ (auditoria, não publicada): sbom.json e sbom-ui.json (CycloneDX).
# Requer versões exatas: dioxus-cli 0.7.10, tauri-cli 2.12.6, cargo-audit 0.23.0,
# cargo-deny 0.22.1 e cargo-cyclonedx 0.5.10 (todas com --locked).
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name falhou (código $LASTEXITCODE)" }
}

Invoke-Step "compliance-guard" { node scripts/compliance-guard.mjs --release }
Invoke-Step "fmt" { cargo fmt --all --check }
Invoke-Step "clippy" { cargo clippy --workspace --all-targets --locked -- -D warnings }
Invoke-Step "clippy (WASM)" { cargo clippy -p yimusic-ui --target wasm32-unknown-unknown --locked -- -D warnings }
Invoke-Step "testes" { cargo test --workspace --locked }
# Ignores do cargo audit so valem fora do grafo Windows/WASM e dentro
# da data de revisao (ver scripts\audit-ignores.ps1).
Invoke-Step "cargo audit" { powershell -NoProfile -ExecutionPolicy Bypass -File scripts\audit-ignores.ps1 }
Invoke-Step "cargo deny" { cargo deny check advisories licenses bans sources }
Invoke-Step "security-check" { powershell -NoProfile -File scripts\security-check.ps1 -Strict }

$lockHash = (Get-FileHash Cargo.lock -Algorithm SHA256).Hash
. (Join-Path $PSScriptRoot "cargo-neutro.ps1")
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
# O NSIS comprime o .exe: o instalador sozinho nao mostra o que ha dentro.
Invoke-Step "segredos no executavel" { powershell -NoProfile -File scripts\security-check.ps1 -Strict -Installer target\release\yimusic.exe }

$out = "release"
$sbomOut = "target\sbom"
New-Item -ItemType Directory -Force $out, $sbomOut | Out-Null
$setup = Get-ChildItem "target\release\bundle\nsis\*.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
Copy-Item $setup.FullName $out -Force
Invoke-Step "segredos no instalador" { powershell -NoProfile -File scripts\security-check.ps1 -Strict -Installer $setup.FullName }
# SBOM do app (src-tauri) e da UI (yimusic-ui/Dioxus/WASM). O SBOM do
# src-tauri não inclui dependências da UI, que não é membro daquele pacote.
Invoke-Step "SBOM" { cargo cyclonedx --format json --override-filename sbom --manifest-path src-tauri\Cargo.toml }
Invoke-Step "SBOM (UI)" { cargo cyclonedx --format json --override-filename sbom-ui --manifest-path crates\yimusic-ui\Cargo.toml --target all }
Move-Item "src-tauri\sbom.json" (Join-Path $sbomOut "sbom.json") -Force
Move-Item "crates\yimusic-ui\sbom-ui.json" (Join-Path $sbomOut "sbom-ui.json") -Force
# O cargo-cyclonedx gera um SBOM por membro do workspace; só os dois acima
# são guardados. Remove os auxiliares para não sujar o checkout.
Get-ChildItem "crates", "src-tauri" -Recurse -File -Include sbom.json, sbom-ui.json |
    Remove-Item -Force
$uiSbom = Get-Content (Join-Path $sbomOut "sbom-ui.json") -Raw | ConvertFrom-Json
$uiNames = @($uiSbom.components | ForEach-Object { $_.name })
if (-not ($uiNames -contains "dioxus" -or $uiNames -contains "web-sys")) {
    throw "SBOM da UI não contém dioxus/web-sys"
}
$sums = "{0}  {1}" -f (Get-FileHash $setup.FullName -Algorithm SHA512).Hash.ToLower(), $setup.Name
$sums | Set-Content -Encoding ascii (Join-Path $out "SHA512SUMS.txt")
Write-Host "Release em $out (SBOM em $sbomOut)"
Get-ChildItem $out | Format-Table Name, Length
