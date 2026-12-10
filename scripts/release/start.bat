@echo off
rem Lance MC-RS depuis son dossier : server.toml, worlds\ et logs\ sont créés ici.
chcp 65001 >nul
title MC-RS
cd /d "%~dp0"
set RUST_BACKTRACE=1
"%~dp0mc-rs-server.exe" %*
echo.
echo Le serveur s'est arrêté. Journal : logs\ ; en cas de plantage, fichier CRASH-*.log dans logs\.
pause
