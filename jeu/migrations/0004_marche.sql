-- Le marché des joueurs : un objet à vendre par ligne, ou l'or d'une vente qui attend son vendeur. Écrit en même temps que les personnages.
create table marche (
    id        text primary key,
    donnees   json not null,
    supprime  timestamptz            -- repris, ou or encaissé ; gardé 30 jours, comme le journal
);

-- La caisse de chaque ville, et plus tard la guilde qui la tient et la taxe qu'elle a choisie.
create table villes (
    id        text primary key,
    donnees   json not null
);
