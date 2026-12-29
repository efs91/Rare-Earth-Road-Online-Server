#!/bin/bash
# Une copie des bases chaque jour ; celles de plus de 14 jours sont effacées.
set -uo pipefail
umask 077
trap 'exit 0' TERM
while true; do
  for b in $BASES; do
    f="/sauvegardes/auto_${b}_$(date +%F).dump"
    [ -s "$f" ] && continue
    if pg_dump -Fc "$b" > "$f.tmp" && mv "$f.tmp" "$f"; then echo "Copie faite : $b"; else rm -f "$f.tmp"; echo "Copie ratée : $b"; fi
  done
  find /sauvegardes -maxdepth 1 -name 'auto_*.dump' -mtime +14 -delete
  sleep 1800 & wait $!
done
