#!/bin/bash
# Sur le VPS, dans /srv/rero : installe le serveur, ou le met à jour. C'est mettre-en-ligne.bat qui l'envoie et le lance.
# L'ancien serveur est sur un autre VPS. La première fois, une copie de son dossier data peut être posée dans reprise/.
set -euo pipefail
cd "$(dirname "$0")/.."
chmod 700 .
umask 077
trap 'echo; echo "ARRÊT : quelque chose a raté. Copie ces lignes à Claude."' ERR
attendre() {   # nom, puis la commande qui doit réussir : deux minutes au plus
  local nom=$1; shift
  for _ in $(seq 60); do "$@" >/dev/null 2>&1 && return 0; sleep 2; done
  echo "$nom ne répond pas."; docker compose logs --tail 30; return 1
}
sql() { docker compose exec -T postgres psql -U postgres -d "$1" -Atc "$2"; }

echo "1/5 Réglages"
[ "$(uname -m)" = x86_64 ] || { echo "Ce VPS n'a pas un processeur x86_64 : les programmes ne marcheraient pas."; exit 1; }
docker network inspect mail-relay >/dev/null 2>&1 || { echo "Le réseau Docker « mail-relay » manque : installer d'abord le relais d'e-mails dans /srv/smtp-relais."; exit 1; }
bash docker/creer-env.sh vps
mkdir -p sauvegardes web/site web/2d web/download
[ -e web/maintenance.json ] || { echo '{"jeux": {}}' > web/maintenance.json; chmod 644 web/maintenance.json; }   # écrit par l'appli d'équilibrage
adresse="https://jeu.$(grep '^DOMAINE=' .env | cut -d= -f2-)/general"

echo "2/5 Programmes"
docker load -i images.tar
rm images.tar

echo "3/5 Base de données"
docker compose up -d postgres
attendre "La base de données" docker compose exec -T postgres pg_isready -q -h 127.0.0.1 -U postgres
docker compose run --rm --no-deps bases
vide=non
[ "$(sql general "select to_regclass('public.comptes') is null")" = t ] && vide=oui
[ $vide = oui ] || [ "$(sql general 'select count(*) from comptes')" != 0 ] || vide=oui
if [ $vide = non ]; then
  for b in general jeu1; do
    docker compose exec -T postgres pg_dump -U postgres -Fc $b > "sauvegardes/avant_maj_${b}_$(date +%F_%H%M).dump"
  done
  echo "Copie faite dans sauvegardes. Les comptes et les personnages restent en place."
elif [ -f reprise/data/comptes.json ]; then
  echo "Première fois : reprise des comptes et des personnages de l'ancien serveur"
  chmod -R a+rX reprise   # le dossier d'au-dessus reste fermé aux autres
  # Les personnages d'abord : si l'un des deux rate, tout recommence à la prochaine fois.
  docker compose run --rm --no-deps -v "$PWD/reprise/data:/data:ro" jeu1 --importer /data --remplacer
  docker compose run --rm --no-deps -v "$PWD/reprise/data:/data:ro" general --importer /data --remplacer
  rm -rf reprise
else
  echo "Rien dans reprise/data : le serveur commence vide."
fi

echo "4/5 Démarrage"
cp docker/rero.service /etc/systemd/system/rero.service
systemctl daemon-reload && systemctl enable -q rero
docker compose up -d --no-build --remove-orphans
docker compose restart caddy   # il relit ses réglages
systemctl start rero
attendre "Le serveur général" curl -fs -m 5 http://127.0.0.1:9180/sante
attendre "Le serveur de jeu" curl -fs -m 5 http://127.0.0.1:9181/sante

echo "5/5 Contrôle"
docker compose ps --format 'table {{.Service}}\t{{.Status}}'
echo "Comptes : $(sql general 'select count(*) from comptes'). Personnages : $(sql jeu1 'select count(*) from personnages')."
# La même demande que les jeux : 101 veut dire que la conversation s'ouvre.
ouvert() {
  local code; code=$(curl -s -o /dev/null -m 5 --http1.1 -w '%{http_code}' -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: cmVyby1yZXJvLXJlcm8hIQ==' "$1" || true)
  [ "$code" = 101 ]
}
echo
if attendre "$adresse" ouvert "$adresse"; then echo "C'est prêt : $adresse répond. Lance un jeu pour essayer."; else exit 1; fi
