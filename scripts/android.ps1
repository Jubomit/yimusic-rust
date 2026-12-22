# Roda o Gradle do app Android com o JDK 17 sem alterar o ambiente do sistema.
# Uso: scripts\android.ps1 assembleDebug test
$ErrorActionPreference = 'Stop'
$jdk = Get-ChildItem 'C:\Program Files\Microsoft' -Directory -Filter 'jdk-17*' | Select-Object -Last 1
if (-not $jdk) { throw 'JDK 17 nao encontrado em C:\Program Files\Microsoft' }
$env:JAVA_HOME = $jdk.FullName
if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk" }
$android = Join-Path $PSScriptRoot '..\android'
& (Join-Path $android 'gradlew.bat') -p $android @args
exit $LASTEXITCODE
