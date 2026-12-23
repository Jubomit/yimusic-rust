# Checagem de segurança antes do instalador (equivalente ao security-check.ps1 do app atual).
# Uso: scripts\security-check.ps1 [-Strict] [-Installer <caminho do .exe>] [-Payload <pasta>]
# - Segredos no repositório (cookies do Google, tokens OAuth, chaves), pastas pessoais (C:\Users\nome) e arquivos que nunca podem entrar.
# - CSP sem 'unsafe-eval'/'unsafe-inline' em script e capabilities sem permissões amplas.
# - Payload (opcional): árvore não comprimida da UI (JS/WASM/HTML) antes do empacotamento.
# - Instalador (opcional): bytes crus em UTF-8, UTF-16LE e UTF-16BE (payload comprimido não é extraído).
# -Strict: qualquer achado falha (código 1).
param([switch]$Strict, [string]$Installer = "", [string]$Payload = "")
$ErrorActionPreference = "Stop"
Set-Location $(if ($PSScriptRoot) { Join-Path $PSScriptRoot ".." } else { (Get-Location).Path })
$findings = New-Object System.Collections.Generic.List[string]

$patterns = @(
  @{ name = "token OAuth do Google"; re = 'ya29\.[A-Za-z0-9_\-]{20,}' },
  @{ name = "refresh token do Google"; re = '1//0[A-Za-z0-9_\-]{30,}' },
  @{ name = "cookie de sessão com valor"; re = '(?:__Secure-[13]PSID|SAPISID|HSID|SSID)=[A-Za-z0-9_\-/+]{20,}' },
  @{ name = "chave privada"; re = '-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----' },
  @{ name = "chave de API do Google"; re = 'AIza[0-9A-Za-z_\-]{35}' },
  # "x" e "old" são os nomes fictícios usados nos testes.
  @{ name = "pasta pessoal do Windows"; re = '(?i)[a-z]:[\\/]{1,2}Users[\\/]{1,2}(?!(?:x|old|Public)[\\/])[^\\/\s"''<>|:*?%$]+[\\/]' },
  @{ name = "pasta deste projeto"; re = [regex]::Escape((Get-Location).Path) }
)
$skipExtensions = '\.(png|ico|icns|woff2?|ttf|jpg|jpeg|gif|webp|zip|gz|7z|exe|dll)$'

function Find-Secrets([byte[]]$bytes, [string]$label) {
  if (-not $bytes -or $bytes.Length -eq 0) { return }
  # UTF-8 cobre ASCII e arquivos web; UTF-16LE/BE cobrem strings do Windows
  # e recursos empacotados em wide string.
  $texts = @(
    [System.Text.Encoding]::UTF8.GetString($bytes),
    [System.Text.Encoding]::Unicode.GetString($bytes),
    [System.Text.Encoding]::BigEndianUnicode.GetString($bytes)
  )
  $seen = New-Object System.Collections.Generic.HashSet[string]
  foreach ($text in $texts) {
    foreach ($p in $patterns) {
      if ($text -match $p.re -and $seen.Add("$($p.name)|$label")) {
        $findings.Add("$($p.name) em $label")
      }
    }
  }
}

$files = git ls-files 2>$null
if (-not $files) {
  $files = Get-ChildItem -Recurse -File -Exclude *.png, *.ico, *.woff2, *.ttf |
    Where-Object { $_.FullName -notmatch '\\(target|node_modules|\.git)\\' } |
    ForEach-Object { Resolve-Path -Relative $_.FullName }
}
foreach ($f in $files) {
  if ($f -match '\.(png|ico|icns|woff2?|ttf|jpg|lock)$') { continue }
  if ($f -match '(^|[\\/])(vault|security)(\.rs)?\.enc$|\.env$') { $findings.Add("arquivo proibido versionado: $f"); continue }
  try {
    Find-Secrets ([System.IO.File]::ReadAllBytes($f)) $f
  } catch {
    # Arquivo binário/ilegível: o instalador e o payload são checados abaixo.
  }
}

$conf = Get-Content -Raw "src-tauri\tauri.conf.json" | ConvertFrom-Json
$csp = $conf.app.security.csp
if (-not $csp) { $findings.Add("CSP ausente") }
if ($csp.'script-src' -match "'unsafe-inline'|'unsafe-eval'") { $findings.Add("script-src permite inline/eval: $($csp.'script-src')") }
if ($csp.'style-src' -match "'unsafe-inline'") { $findings.Add("style-src permite unsafe-inline") }
if (-not $csp.'frame-ancestors' -or $csp.'frame-ancestors' -notmatch "'none'") { $findings.Add("frame-ancestors deve ser 'none'") }
$img = [string]$csp.'img-src'
if (-not $img) { $findings.Add("img-src ausente") }
elseif ($img -match '(^|\s)(\*|https?://\*|https?://\*\.)') { $findings.Add("img-src com curinga amplo: $img") }
$connect = [string]$csp.'connect-src'
if (-not $connect) { $findings.Add("connect-src ausente") }
else {
  if ($connect -notmatch "'self'") { $findings.Add("connect-src sem 'self'") }
  if ($connect -notmatch 'ipc:') { $findings.Add("connect-src sem ipc:") }
  $extraConnect = @($connect -split '\s+' | Where-Object { $_ -match '^https?://' -and $_ -ne 'http://ipc.localhost' })
  if ($extraConnect.Count -gt 0) { $findings.Add("connect-src com host remoto: $($extraConnect -join ', ')") }
}
if ($conf.app.withGlobalTauri -ne $false) { $findings.Add("withGlobalTauri deve ser false") }
# freezePrototype do Tauri vale para TODAS as webviews, inclusive a página
# remota music.youtube.com; não há override por janela. Mantido desligado para
# não quebrar o player remoto (risco residual documentado no Lote 5).
if ($conf.app.security.dangerousDisableAssetCspModification) { $findings.Add("modificação de CSP desligada") }

# Assinatura do instalador e updater: desativados até existir certificado/chave
# real. Nunca inventar chave; se o updater for habilitado, pubkey é obrigatória.
$updater = $conf.plugins.updater
if ($updater) {
  if (-not $updater.pubkey) { $findings.Add("updater habilitado sem pubkey") }
  if ($conf.bundle.createUpdaterArtifacts -ne $true) { $findings.Add("updater habilitado sem createUpdaterArtifacts") }
} elseif ($conf.bundle.createUpdaterArtifacts -eq $true) {
  $findings.Add("createUpdaterArtifacts sem plugin updater")
}

foreach ($cap in Get-ChildItem "src-tauri\capabilities\*.json") {
  $c = Get-Content -Raw $cap.FullName | ConvertFrom-Json
  foreach ($perm in $c.permissions) {
    $id = if ($perm -is [string]) { $perm } else { $perm.identifier }
    if ($id -match '^(shell|fs|http|process):' -or $id -match ':default$') { $findings.Add("permissão ampla em $($cap.Name): $id") }
  }
  if ($c.remote) {
    $remoteUrls = @($c.remote.urls)
    if ($remoteUrls.Count -eq 0) { $findings.Add("capability remota $($cap.Name) sem URLs") }
    foreach ($u in $remoteUrls) {
      if ($u -match '^https?://\*' -or $u -match '://\*/') { $findings.Add("capability remota $($cap.Name) com curinga: $u") }
      if ($u -eq 'http://yimusic-media.localhost/*') { $findings.Add("capability remota $($cap.Name) libera todas as rotas de mídia") }
      if ($u -match '^https://' -and $u -notmatch '^https://music\.youtube\.com/') {
        $findings.Add("host remoto não permitido em $($cap.Name): $u")
      }
      if ($u -match '^http://' -and $u -notmatch '^http://yimusic-media\.localhost/player') {
        $findings.Add("rota de mídia remota não permitida em $($cap.Name): $u")
      }
    }
    $foreign = @($c.permissions | Where-Object { $_ -notmatch '^allow-player-' })
    if ($foreign.Count -gt 0) {
      $findings.Add("capability remota $($cap.Name) com permissão fora do player")
    }
  }
}

if ($Payload) {
  if (-not (Test-Path -LiteralPath $Payload -PathType Container)) {
    $findings.Add("payload não encontrado: $Payload")
  } else {
    Get-ChildItem -LiteralPath $Payload -Recurse -File | ForEach-Object {
      if ($_.FullName -notmatch $skipExtensions) {
        Find-Secrets ([System.IO.File]::ReadAllBytes($_.FullName)) "payload/$($_.FullName.Substring((Resolve-Path $Payload).Path.Length).TrimStart('\', '/'))"
      }
    }
  }
}

if ($Installer) {
  $bytes = $null
  for ($i = 0; $i -lt 20 -and -not $bytes; $i++) {
    try { $bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $Installer)) } catch { Start-Sleep -Milliseconds 500 }
  }
  if (-not $bytes) { $findings.Add("instalador ilegível: $Installer"); $bytes = [byte[]]@() }
  Find-Secrets $bytes "instalador"
}

if ($findings.Count -eq 0) {
  Write-Host "security-check: ok (sem achados)"
  exit 0
}
$findings | ForEach-Object { Write-Host "ACHADO: $_" }
if ($Strict) { exit 1 }
exit 0
