-- Pour le site de suivi.
alter table personnages add column vu timestamptz;   -- sa dernière sauvegarde ; vide : pas encore joué ici
update personnages p set vu = j.quand from (select perso, max(quand) as quand from journal group by perso) j where j.perso = p.id;
create index on personnages (vu);
create index on personnages (supprime);

-- Les cadeaux du site. « etat » change en même temps que le personnage qui reçoit : un cadeau n'est ni perdu, ni donné deux fois.
create table cadeaux (
    id      text primary key,     -- choisi par le site
    perso   text not null,
    nom     text not null,        -- le nom du personnage quand il a été envoyé
    quand   bigint not null,
    "or"    bigint not null,
    xp      bigint not null,
    sp      bigint not null,
    objet   text not null,        -- vide : pas d'objet
    q       bigint not null,
    plus    bigint not null,
    rar     bigint not null,
    donne   bigint not null,      -- combien d'objets sont déjà dans son sac
    etat    text not null,        -- attente, partiel (sac plein), donne, refuse
    fin     bigint not null
);
create index on cadeaux (perso) where etat in ('attente', 'partiel');
create index on cadeaux (quand);
