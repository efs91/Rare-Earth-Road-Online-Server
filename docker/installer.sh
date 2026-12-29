#!/bin/bash
# Sur le VPS : installe le nouveau serveur, ou le met à jour. C'est mettre-en-ligne.bat qui l'envoie et le lance.
# L'ancien serveur (~/combat-robot) continue tel quel : on lit seulement une copie de ses données, la première fois.
set -euo pipefail
cd "$(dirname "$0")/.."
export ANCIEN="${ANCIEN:-$HOME/combat-robot}"
SITE="${SITE:-https://rero.efs91.fr}"
chmod 700 .
umask 077
trap 'echo; echo "ARRÊT : quelque chose a raté. L'"'"'ancien serveur n'"'"'a pas été touché. Copie ces lignes à Claude."' ERR
D=docker
docker info >/dev/null 2>&1 || D="sudo docker"
attendre() {   # nom, puis la commande qui doit réussir : deux minutes au plus
  local nom=$1; shift
  for _ in $(seq 60); do "$@" >/dev/null 2>&1 && return 0; sleep 2; done
  echo "$nom ne répond pas."; $D compose logs --tail 30; return 1
}
sql() { $D compose exec -T postgres psql -U postgres -d "$1" -Atc "$2"; }

echo "1/5 Réglages"
[ "$(uname -m)" = x86_64 ] || { echo "Ce VPS n'a pas un processeur x86_64 : les programmes ne marcheraient pas."; exit 1; }
$D network inspect mail-relay >/dev/null 2>&1 || { echo "Le réseau Docker « mail-relay » (les e-mails) manque."; exit 1; }
bash docker/creer-env.sh vps
mkdir -p sauvegardes

echo "2/5 Programmes"
$D load -i images.tar
rm images.tar

echo "3/5 Base de données"
$D compose up -d postgres
attendre "La base de données" $D compose exec -T postgres pg_isready -q -h 127.0.0.1 -U postgres
$D compose run --rm --no-deps bases
vide=non
[ "$(sql general "select to_regclass('public.comptes') is null")" = t ] && vide=oui
[ $vide = oui ] || [ "$(sql general 'select count(*) from comptes')" != 0 ] || vide=oui
if [ $vide = non ]; then
  for b in general jeu1; do
    $D compose exec -T postgres pg_dump -U postgres -Fc $b > "sauvegardes/avant_maj_${b}_$(date +%F_%H%M).dump"
  done
  echo "Copie faite dans sauvegardes. Les comptes et les personnages restent en place."
elif sudo test -f "$ANCIEN/data/comptes.json"; then
  echo "Première fois : reprise des comptes et des personnages de l'ancien serveur"
  rm -rf reprise && mkdir reprise
  sudo cp -a "$ANCIEN/data/." reprise/   # avec les dates : elles disent la dernière partie de chacun
  sudo chown -R "$(id -u)" reprise
  chmod -R a+rX reprise   # le dossier d'au-dessus reste fermé aux autres
  # Les personnages d'abord : si l'un des deux rate, tout recommence à la prochaine fois.
  $D compose run --rm --no-deps -v "$PWD/reprise:/data:ro" jeu1 --importer /data --remplacer
  $D compose run --rm --no-deps -v "$PWD/reprise:/data:ro" general --importer /data --remplacer
  rm -rf reprise
else
  echo "Pas de données dans $ANCIEN/data : le nouveau serveur commence vide."
fi

echo "4/5 Démarrage"
$D compose up -d --no-build
attendre "Le serveur général" curl -fs -m 5 http://127.0.0.1:9180/sante
attendre "Le serveur de jeu" curl -fs -m 5 http://127.0.0.1:9181/sante

echo "5/5 Contrôle"
$D compose ps --format 'table {{.Service}}\t{{.Status}}'
echo "Comptes : $(sql general 'select count(*) from comptes'). Personnages : $(sql jeu1 'select count(*) from personnages')."
# La même demande que les jeux : 101 veut dire que la conversation s'ouvre.
code=$(curl -s -o /dev/null -m 5 --http1.1 -w '%{http_code}' -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: cmVyby1yZXJvLXJlcm8hIQ==' "$SITE/general" || true)
echo
case "$code" in
  101) echo "C'est prêt : $SITE/general répond. Dans Godot, choisis « Nouveau serveur »." ;;
  *) echo "Le serveur tourne. Il reste à l'ouvrir sur Internet, une seule fois :"
     echo "ISPConfig > Sites > rero.efs91.fr > Options > Apache Directives, et coller sous ce qui y est déjà :"
     echo
     grep -v '^#' docker/apache-directives.conf ;;
esac
