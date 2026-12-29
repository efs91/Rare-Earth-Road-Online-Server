-- « json » et non « jsonb » : le texte est gardé tel quel, avec l'ordre des quêtes et des objets.
create table personnages (
    id        text primary key,      -- « p12 », le même que sur l'ancien serveur
    compte    text not null,         -- « u12 », dans la base du serveur général
    place     int not null,          -- son rang dans la liste du joueur
    version   bigint not null,       -- monte à chaque sauvegarde : une vieille ne remplace jamais une récente
    donnees   json not null,
    supprime  timestamptz            -- effacé par le joueur ; gardé ici au cas où
);
create index on personnages (compte);
create sequence personnages_numero;

create table guildes (
    id        text primary key,
    donnees   json not null,
    supprime  timestamptz
);
create sequence guildes_numero;

-- Réglages du monde (gains, pause).
create table reglages (cle text primary key, valeur json not null);
