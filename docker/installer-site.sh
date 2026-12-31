#!/bin/bash
# Sur le VPS : met en place ce que le PC vient d'envoyer. « site » : envoyer-le-site.bat ; « 2d » : envoyer-rero-2d.bat.
# La version d'avant reste dans web/<nom>.avant.
set -euo pipefail
cd "$(dirname "$0")/.."
quoi=$1
case "$quoi" in site|2d) ;; *) echo "Inconnu : $quoi"; exit 1 ;; esac
domaine=$(grep '^DOMAINE=' .env | cut -d= -f2-)
neuf=web/$quoi.neuf
rm -rf "$neuf" && mkdir -p "$neuf"
tar -xzf "web/$quoi.tgz" --no-same-owner -C "$neuf" && rm "web/$quoi.tgz"
[ -s "$neuf/index.html" ] || { echo "Le paquet n'a pas de page d'accueil : rien ne change en ligne."; exit 1; }
if [ "$quoi" = site ]; then
  adresse=https://$domaine
  # Les pages disent aux moteurs de recherche quelle est leur adresse. Rien à changer : on continue.
  { grep -rlZ 'https://rero.efs91.fr/' "$neuf" --include='*.html' --include='*.xml' --include='*.txt' || true; } | xargs -0 -r sed -i "s#https://rero.efs91.fr/#$adresse/#g"
else
  adresse=https://2d.$domaine
  [ -s "$neuf/index.pck" ] && [ -s "$neuf/index.wasm" ] || { echo "Il manque des fichiers du jeu : rien ne change en ligne."; exit 1; }
  gzip -k9 "$neuf/index.wasm" "$neuf/index.js"   # compressés une fois pour toutes
fi
chmod -R u=rwX,go=rX "$neuf"
rm -rf "web/$quoi.avant"
[ ! -d "web/$quoi" ] || mv "web/$quoi" "web/$quoi.avant"
mv "$neuf" "web/$quoi"
echo "En ligne : $adresse ($(find "web/$quoi" -type f | wc -l) fichiers)"
