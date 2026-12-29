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
  regler ADRESSE_JEU1 wss://rero.efs91.fr/jeu
  regler ORIGINES https://rero.efs91.fr,https://rpg.efs91.fr,https://combat-robot.efs91.fr
  regler JEU_MEMOIRE 1g
  regler JEU_COEURS $(( coeurs > 3 ? coeurs / 2 : 1 ))   # le reste pour les autres sites
  # Le relais d'e-mails : les mêmes réglages que l'ancien serveur.
  regler SMTP_HOST smtp-graph
  regler SMTP_PORT 2525
  for m in SMTP_USER SMTP_PASSWORD; do
    v=$(grep -h "^$m=" "${ANCIEN:-/inconnu}/.env" 2>/dev/null | tail -1 | cut -d= -f2- || true)
    regler $m "$v"
  done
fi
for m in MDP_POSTGRES MDP_GENERAL MDP_JEU1 CLE_JEU1 CLE_ANCIEN CLE_SUIVI; do regler $m "$(openssl rand -hex 24)"; done
regler PORT_GENERAL 9180
regler PORT_JEU1 9181
regler PORT_ANCIEN 9182
# Les adresses que les jeux utilisent ; sur le VPS : wss://...
regler ADRESSE_JEU1 ws://127.0.0.1:9181/jeu
regler ADRESSE_ANCIEN ws://127.0.0.1:9182
regler INTERNE_ANCIEN ancien:9080
regler JEU_MEMOIRE 2g
regler JEU_COEURS $(( coeurs > 1 ? coeurs - 1 : 1 ))   # tous les coeurs sauf un
echo ".env est prêt. Garde-le : sans lui, les bases ne s'ouvrent plus."
