#!/bin/bash
# Sur le VPS : écrit la commande à coller sur l'ancien serveur, pour qu'il accepte les comptes d'ici (un seul compte pour tout Robot Combat).
# C'est relier-robot-combat.bat qui le lance et met la commande dans le presse-papiers. Elle contient une clé : ne pas la montrer.
set -euo pipefail
cle=$(grep '^CLE_ROBOT=' "$(dirname "$0")/../.env" | cut -d= -f2-)
[ ${#cle} -ge 32 ]
# L'espace du début : sur la plupart des serveurs, la commande ne reste alors pas dans l'historique.
printf '%s' " cd ~/combat-robot && git pull && sed -i '/^TICKET_CLE=/d' .env && printf '\nTICKET_CLE=%s\n' '$cle' >> .env && docker compose up -d --build"
