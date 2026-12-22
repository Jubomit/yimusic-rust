# Cria a chave que assina o APK de release. Rode você mesmo: a senha é digitada por você.
# Guarde o arquivo .jks e a senha: sem eles não dá para atualizar o app sem reinstalar.
$ErrorActionPreference = 'Stop'
$android = Join-Path (Split-Path $PSScriptRoot) 'android'
$props = Join-Path $android 'keystore.properties'
if (Test-Path $props) { throw "Ja existe $props" }
$jdk = Get-ChildItem 'C:\Program Files\Microsoft' -Directory -Filter 'jdk-17*' | Select-Object -Last 1
$store = Join-Path $env:USERPROFILE 'yimusic-release.jks'
if (Test-Path $store) { throw "Ja existe $store" }

$secure = Read-Host 'Senha da chave (minimo 6 caracteres)' -AsSecureString
$password = [Net.NetworkCredential]::new('', $secure).Password
if ($password.Length -lt 6 -or $password -match '[\\\r\n]') { throw 'Senha com pelo menos 6 caracteres, sem barra invertida.' }

$env:YIMUSIC_KEY_PASSWORD = $password
& (Join-Path $jdk.FullName 'bin\keytool.exe') -genkeypair -keystore $store -alias yimusic -keyalg RSA -keysize 4096 `
    -validity 10000 -dname 'CN=YiMusic' -storepass:env YIMUSIC_KEY_PASSWORD -keypass:env YIMUSIC_KEY_PASSWORD
$env:YIMUSIC_KEY_PASSWORD = $null
if ($LASTEXITCODE) { throw 'keytool falhou' }

"storeFile=$($store -replace '\\','/')`nstorePassword=$password`nkeyAlias=yimusic`nkeyPassword=$password" |
    Set-Content -Path $props -Encoding ascii -NoNewline
Write-Host "Chave criada em $store. Agora: scripts\android.ps1 assembleRelease"
