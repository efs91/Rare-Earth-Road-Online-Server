#!/bin/bash
# Écrit .env avec des mots de passe au hasard. S'il existe déjà, ajoute seulement les réglages qui manquent.
# « creer-env.sh vps » : les réglages du VPS (docker/installer.sh le lance).
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
touch .env
coeurs=$(nproc)
regler() { grep -q "^$1=" .env || { echo "$1=$2" >> .env; echo "Ajouté : $1"; }; }
if [ "${1:-}" = vps ]; then
  regler COMPOSE_FILE docker-compose.yml:docker-compose.vps.yml
  regler DOMAINE rare-earth-road.fr
  d=$(grep '^DOMAINE=' .env | cut -d= -f2-)
  regler ADRESSE_JEU1 "wss://jeu.$d/jeu"
  regler ORIGINES "https://$d,https://2d.$d,https://rpg.efs91.fr,https://combat-robot.efs91.fr"
  regler JEU_MEMOIRE 4g
  # Le relais d'e-mails, installé à côté : son nom et son mot de passe sont dans son propre .env.
  regler MAIL_FROM "contact@$d"
  regler SMTP_HOST smtp-graph
  regler SMTP_PORT 2525
  for m in USER PASSWORD; do
    v=$(grep -h "^SMTP_RELAY_$m=" "${RELAIS:-/srv/smtp-relais}/.env" 2>/dev/null | tail -1 | cut -d= -f2- || true)
    regler SMTP_$m "$v"
  done
fi
for m in MDP_POSTGRES MDP_GENERAL MDP_JEU1 CLE_JEU1 CLE_ROBOT CLE_SUIVI; do regler $m "$(openssl rand -hex 24)"; done
regler PORT_GENERAL 9180
regler PORT_JEU1 9181
# Les adresses que les jeux utilisent ; sur le VPS : wss://...
regler ADRESSE_JEU1 ws://127.0.0.1:9181/jeu
regler JEU_MEMOIRE 2g
regler JEU_COEURS $(( coeurs > 1 ? coeurs - 1 : 1 ))   # tous les coeurs sauf un
echo ".env est prêt. Garde-le : sans lui, les bases ne s'ouvrent plus."
