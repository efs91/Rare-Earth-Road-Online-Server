@echo off
rem Envoie le nouveau serveur sur le VPS, a cote de l'ancien qui n'est pas touche. A relancer pour chaque mise a jour.
cd /d "%~dp0"
rem L'adresse du VPS est la ligne VPS=nom@adresse de .env : elle ne va pas sur GitHub.
set QUI=
for /f "tokens=1,* delims==" %%a in ('findstr /b "VPS=" .env') do set QUI=%%b
if "%QUI%"=="" set /p QUI=Adresse du VPS (nom@adresse) : 
if "%QUI%"=="" goto rate
echo Preparation des programmes...
docker compose build general jeu1
if errorlevel 1 goto docker
docker save -o images.tar rero-serveur-general:latest rero-serveur-jeu1:latest
if errorlevel 1 goto docker
tar -czf target\rero-serveur.tgz docker-compose.yml docker-compose.vps.yml docker images.tar LISEZMOI.md
if errorlevel 1 goto rate
del images.tar
echo.
echo Envoi au VPS. Ton mot de passe est demande une premiere fois.
scp target\rero-serveur.tgz %QUI%:rero-serveur.tgz
if errorlevel 1 goto rate
echo.
echo Installation. Ton mot de passe est demande encore une fois, puis peut-etre une derniere pour sudo.
ssh -t %QUI% "mkdir -p rero-serveur && tar -xzf rero-serveur.tgz -C rero-serveur && rm rero-serveur.tgz && bash rero-serveur/docker/installer.sh"
if errorlevel 1 goto rate
echo.
pause
exit /b 0
:docker
echo.
echo Docker n'a pas pu preparer les programmes. Ouvre Docker Desktop, attends qu'il soit pret, puis relance ce fichier.
if exist images.tar del images.tar
pause
exit /b 1
:rate
echo.
echo Ca n'a pas marche. L'ancien serveur n'a pas ete touche. Copie ces lignes a Claude.
if exist images.tar del images.tar
pause
exit /b 1
