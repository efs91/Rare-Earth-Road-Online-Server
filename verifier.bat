@echo off
rem Compare le serveur Rust avec celui de Godot : personnages de data, trajets, combats, competences, XP, objets, quetes, groupes, duels, echanges, guildes, metiers, convois, chevaux, familiers, voyages, programmes (Docker doit etre ouvert). Environ 3 minutes.
cd /d "%~dp0"
del target\verif.json target\combats.json target\butins.json target\ordres.json target\quetes_*.json target\groupes_*.json target\convois_*.json target\briques_*.json 2>nul
docker run --rm --network none -v "%~dp0..\Robot Combat:/game:ro" -v "%~dp0godot:/export:ro" -v "%~dp0data\rpg\main\persos:/persos:ro" -v "%~dp0target:/sortie" --entrypoint sh robotcombat-game:latest -c "godot --headless --path /game -s /export/verifier.gd -- /persos /sortie/verif.json & godot --headless --path /game -s /export/verifier_combats.gd -- /sortie/combats.json & for f in butins ordres; do godot --headless --path /game -s /export/verifier_objets.gd -- /sortie/$f.json & done; for i in 1 2; do godot --headless --path /game -s /export/verifier_quetes.gd -- /sortie/quetes_$i.json & done; for i in 1 2 3 4; do godot --headless --path /game -s /export/verifier_groupes.gd -- /sortie/groupes_$i.json & godot --headless --path /game -s /export/verifier_convois.gd -- /sortie/convois_$i.json & godot --headless --path /game -s /export/verifier_briques.gd -- /persos /sortie/briques_$i.json & done; wait"
for %%f in (verif combats butins ordres quetes_1 quetes_2 groupes_1 groupes_2 groupes_3 groupes_4 convois_1 convois_2 convois_3 convois_4 briques_1 briques_2 briques_3 briques_4) do if not exist target\%%f.json goto rate
cargo test --release --workspace -- --show-output
pause
exit /b
:rate
echo.
echo Godot n'a pas fini son calcul : rien n'est compare.
pause
exit /b 1
