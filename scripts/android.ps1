# Compila a ponte Rust, gera as ligações Kotlin e roda o Gradle do app Android,
# sem alterar o ambiente do sistema.
# Uso: scripts\android.ps1 assembleDebug testDebugUnitTest
# 'Continue': no PowerShell 5.1 o stderr do cargo redirecionado abortaria o script; vale o código de saída
$ErrorActionPreference = 'Continue'
$jdk = Get-ChildItem 'C:\Program Files\Microsoft' -Directory -Filter 'jdk-17*' | Select-Object -Last 1
if (-not $jdk) { throw 'JDK 17 nao encontrado em C:\Program Files\Microsoft' }
$env:JAVA_HOME = $jdk.FullName
if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk" }
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\28.2.13676358"

$root = Split-Path $PSScriptRoot
$android = Join-Path $root 'android'
# Com mais de um aparelho no adb (ex.: uma TV), os testes instrumentados rodariam em todos
$phones = @(adb devices | Select-Object -Skip 1 | Where-Object { $_ -match "\sdevice$" })
if (-not $env:ANDROID_SERIAL -and $phones.Count -gt 1) { Write-Warning 'Varios aparelhos no adb: defina ANDROID_SERIAL antes de instalar ou testar.' ; if ("$args" -match 'connected|install') { exit 1 } }
. (Join-Path $PSScriptRoot 'cargo-neutro.ps1')
Push-Location $root
try {
    $abis = @(if ($env:YIMUSIC_ABIS) { $env:YIMUSIC_ABIS -split ',' } else { 'arm64-v8a' })
    $targets = $abis | ForEach-Object { '-t'; $_ }
    cargo ndk @targets -o "$android\app\src\main\jniLibs" build -p yimusic-android --lib --profile android-release
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $triple = @{ 'arm64-v8a' = 'aarch64-linux-android'; 'armeabi-v7a' = 'armv7-linux-androideabi'; 'x86_64' = 'x86_64-linux-android' }[$abis[0]]
    cargo run -q -p yimusic-android --features bindgen --bin uniffi-bindgen -- generate --language kotlin --no-format `
        --out-dir "$android\app\src\main\java" "target\$triple\android-release\libyimusic_android.so"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts\security-check.ps1 -Strict -Payload "$android\app\src\main\jniLibs"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally { Pop-Location }

& (Join-Path $android 'gradlew.bat') -p $android @args
exit $LASTEXITCODE
