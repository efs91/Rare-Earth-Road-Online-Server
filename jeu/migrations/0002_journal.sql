-- Les mouvements d'or et d'objets de chaque personnage, écrits en même temps que lui. Gardés 30 jours.
-- Exemple : {"or ramasse": 45, "+ gelee": 3, "faits": [["jeté", {"id": "epee_1", ...}], ["alchimie", "epee_2", 12, 5, true]]}
create table journal (
    quand     timestamptz not null default now(),
    perso     text not null,
    faits     json not null
);
create index on journal (perso, quand);
create index on journal (quand);
