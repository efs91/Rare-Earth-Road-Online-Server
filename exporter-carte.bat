@echo off
rem Refait la carte et recopie les regles du serveur Rust a partir de Robot Combat (Docker doit etre ouvert).
cd /d "%~dp0"
docker run --rm --network none -v "%~dp0..\Robot Combat:/game:ro" -v "%~dp0godot:/export:ro" -v "%~dp0carte:/carte" --entrypoint godot robotcombat-game:latest --headless --path /game -s /export/exporter_carte.gd -- /carte
docker run --rm --network none -v "%~dp0..\Robot Combat:/game:ro" -v "%~dp0godot:/export:ro" -v "%~dp0regles:/regles" --entrypoint godot robotcombat-game:latest --headless --path /game -s /export/exporter_briques.gd -- /regles
copy /y "%~dp0..\Robot Combat\rpg\regles.json" regles\
copy /y "%~dp0..\Robot Combat\langues\fr.json" regles\
copy /y "%~dp0..\Robot Combat\langues\en.json" regles\
copy /y "%~dp0..\Robot Combat\serveur\noms_interdits.txt" regles\
pause
