@echo off
rem Abre o YiMusic (Rust). Se o executavel ainda nao existe, compila antes (alguns minutos na 1a vez).
setlocal
set "EXE=%~dp0target\release\yimusic.exe"
if exist "%EXE%" goto abrir

echo Compilando o YiMusic pela primeira vez...
pushd "%~dp0"
set "CARGO_HOME=%ProgramData%\yimusic-cargo"
cargo tauri build --no-bundle
if errorlevel 1 (
    popd
    echo Falha ao compilar. Veja as mensagens acima.
    pause
    exit /b 1
)
popd

:abrir
start "" "%EXE%"
