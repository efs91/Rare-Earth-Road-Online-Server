#!/bin/bash
# Une base et un utilisateur par serveur : un serveur de jeu ne peut pas lire les comptes, ni les autres serveurs.
set -euo pipefail
for b in $BASES; do
  nom=${b%%:*} mdp=${b#*:}
  psql -qv ON_ERROR_STOP=1 -v nom="$nom" -v mdp="$mdp" <<'SQL'
select format('create role %I login', :'nom') where not exists (select from pg_roles where rolname = :'nom') \gexec
alter role :"nom" password :'mdp';
select format('create database %I owner %I', :'nom', :'nom') where not exists (select from pg_database where datname = :'nom') \gexec
revoke all on database :"nom" from public;
SQL
  echo "Base prête : $nom"
done
