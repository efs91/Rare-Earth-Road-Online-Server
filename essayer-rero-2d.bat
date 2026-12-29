@echo off
rem Lance RERO 2D sur les serveurs de ce PC : l'ancien et le nouveau. Rien ne change en ligne.
cd /d "%~dp0"
set GODOT=C:\Godot\4.7.2\Godot_v4.7.2-stable_win64.exe
if not exist "%GODOT%" (
  echo Godot introuvable : %GODOT%
  pause
  exit /b 1
)
echo Demarrage des serveurs...
docker compose --profile essai up -d
if errorlevel 1 (
  echo.
  echo Les serveurs n'ont pas demarre. Ouvre Docker Desktop, attends qu'il soit pret, puis relance ce fichier.
  pause
  exit /b 1
)
echo Preparation des images...
"%GODOT%" --headless --path "%~dp0..\Rare-Earth-Road-Online-2D" --import >nul 2>&1
start "" "%GODOT%" --path "%~dp0..\Rare-Earth-Road-Online-2D" -- --serveur=ws://127.0.0.1:9180/general
