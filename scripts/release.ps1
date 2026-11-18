# Release: gate completo + auditoria + instalador NSIS + artefatos como os do app atual.
# Saída em release\: o instalador, sbom.json (CycloneDX) e SHA512SUMS.txt.
# Requer: cargo-audit, cargo-deny, cargo-cyclonedx (cargo install --locked cargo-audit cargo-deny cargo-cyclonedx).
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })

function Invoke-Step($name, [scriptblock]$cmd) {
    Write-Host "==> $name"
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name falhou (código $LASTEXITCODE)" }
}

Invoke-Step "fmt" { cargo fmt --all --check }
Invoke-Step "clippy" { cargo clippy --workspace --all-targets -- -D warnings }
Invoke-Step "clippy (WASM)" { cargo clippy -p yimusic-ui --target wasm32-unknown-unknown -- -D warnings }
Invoke-Step "testes" { cargo test --workspace }
Invoke-Step "cargo audit" { cargo audit }
Invoke-Step "cargo deny" { cargo deny check licenses bans sources }
Invoke-Step "security-check" { powershell -NoProfile -File scripts\security-check.ps1 -Strict }
Invoke-Step "instalador" { cargo tauri build }

$out = "release"
New-Item -ItemType Directory -Force $out | Out-Null
$setup = Get-ChildItem "target\release\bundle\nsis\*.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
Copy-Item $setup.FullName $out -Force
Invoke-Step "segredos no instalador" { powershell -NoProfile -File scripts\security-check.ps1 -Strict -Installer $setup.FullName }
Invoke-Step "SBOM" { cargo cyclonedx --format json --override-filename sbom --manifest-path src-tauri\Cargo.toml }
Move-Item "src-tauri\sbom.json" (Join-Path $out "sbom.json") -Force
$sums = @($setup, (Get-Item (Join-Path $out "sbom.json"))) | ForEach-Object {
    "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA512).Hash.ToLower(), $_.Name
}
$sums | Set-Content -Encoding ascii (Join-Path $out "SHA512SUMS.txt")
Write-Host "Release em $out"
Get-ChildItem $out | Format-Table Name, Length
