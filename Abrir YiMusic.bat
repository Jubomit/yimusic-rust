@echo off
title YiMusic — Desktop Pro
cd /d "%~dp0"

start "" "%~dp0node_modules\electron\dist\electron.exe" "%~dp0electron\main.cjs"
exit
