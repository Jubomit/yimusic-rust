# A-01: cargo audit le o Cargo.lock inteiro e nao filtra o grafo por alvo
# (--target-arch/--target-os so filtram advisories com metadado de plataforma).
# Os 7 avisos abaixo existem no lock, mas em crates que so entram em alvos
# que o app nao distribui. Este script so aceita o ignore quando:
#   1. a data de revisao nao venceu; e
#   2. o crate nao aparece no grafo de nenhum alvo distribuido.
# Depois roda o cargo audit com --deny warnings e esses ignores.
# O cargo deny (deny.toml, [graph] targets) ja audita so os alvos e roda sem ignore.
param(
    [switch]$Offline,
    # So a verificacao de grafo e validade, sem rodar o cargo audit.
    [switch]$SkipAudit
)
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })

$targets = @("x86_64-pc-windows-msvc", "wasm32-unknown-unknown")
$ignores = @(
    @{ Id = "RUSTSEC-2026-0543"; Crate = "chrono"; Reason = "unmaintained; fora dos alvos distribuidos"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2024-0370"; Crate = "proc-macro-error"; Reason = "unmaintained; so na pilha GTK (Linux)"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2026-0371"; Crate = "zbus_names"; Reason = "unmaintained; so no D-Bus (Linux)"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2026-0370"; Crate = "zvariant"; Reason = "unmaintained; so no D-Bus (Linux)"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2026-0372"; Crate = "zvariant_derive"; Reason = "unmaintained; so no D-Bus (Linux)"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2024-0429"; Crate = "glib"; Reason = "unsound; so na pilha GTK (Linux)"; ReviewBy = "2027-05-25" },
    @{ Id = "RUSTSEC-2026-0374"; Crate = "basic-toml"; Reason = "unmaintained; so no gerador uniffi-bindgen (feature bindgen)"; ReviewBy = "2027-05-25" }
)

$failures = @()
$today = (Get-Date).Date
foreach ($ig in $ignores) {
    $due = [datetime]::ParseExact($ig.ReviewBy, "yyyy-MM-dd", [Globalization.CultureInfo]::InvariantCulture)
    if ($today -gt $due) {
        $failures += "$($ig.Id) ($($ig.Crate)): revisao vencida em $($ig.ReviewBy)"
    }
    foreach ($t in $targets) {
        $cargoArgs = @("tree", "--locked", "-i", $ig.Crate, "--target", $t, "-e", "normal,build,dev", "--depth", "0")
        if ($Offline) { $cargoArgs += "--offline" }
        # Windows PowerShell 5.1 transforma stderr de executavel em erro com
        # ErrorActionPreference=Stop; o "nothing to print" sai no stderr.
        $prev = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        $out = & cargo @cargoArgs 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
        $ErrorActionPreference = $prev
        $hit = $out | Where-Object { $_ -match "^$([regex]::Escape($ig.Crate)) v\d" }
        if ($hit) {
            $failures += "$($ig.Id) ($($ig.Crate)) entrou no grafo de $t; o ignore deixou de valer"
        } elseif ($code -ne 0 -and -not ($out -match "did not match any packages")) {
            $failures += "cargo tree falhou para $($ig.Crate) em ${t}: $($out -join ' ')"
        }
    }
}

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { Write-Host "FALHA: $_" }
    throw "audit-ignores: $($failures.Count) problema(s)"
}
Write-Host "audit-ignores: $($ignores.Count) ignores fora de $($targets -join ', ') e dentro da validade"

if (-not $SkipAudit) {
    $auditArgs = @("audit", "--file", "Cargo.lock", "--deny", "warnings")
    foreach ($ig in $ignores) { $auditArgs += @("--ignore", $ig.Id) }
    if ($Offline) { $auditArgs += @("--no-fetch") }
    & cargo @auditArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo audit falhou (codigo $LASTEXITCODE)" }
}
