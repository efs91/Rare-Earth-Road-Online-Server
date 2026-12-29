create table comptes (
    id             text primary key,             -- « u12 », le même que sur l'ancien serveur
    nom            text not null,
    identifiant    text not null unique,
    email          text unique,
    email_attente  text,                         -- nouvelle adresse, pas encore confirmée
    mdp            text not null,                -- Argon2id ; « ancien$sel$empreinte » jusqu'à la première connexion d'un compte importé
    admin          boolean not null default false,
    confirme       boolean not null default false,
    code           text,                         -- code envoyé par e-mail
    code_pour      text,
    code_fin       bigint not null default 0,
    code_envoye    bigint not null default 0,
    code_essais    int not null default 0,
    langue         text not null default 'fr',
    echecs         int not null default 0,
    bloque_jusqua  bigint not null default 0,
    cree           bigint not null
);
-- Les comptes créés ici commencent à u100001 : jamais le numéro d'un compte créé sur l'ancien serveur.
create sequence comptes_numero start 100001;

-- Les connexions gardées sur les appareils des joueurs. Seule l'empreinte est ici : la base volée ne permet pas de se connecter.
create table jetons (
    empreinte  bytea primary key,
    compte     text not null references comptes on delete cascade,
    cree       timestamptz not null default now(),
    vu         timestamptz not null default now()
);
create index on jetons (compte);

-- Les programmes de briques sauvegardés, communs à tous les serveurs de jeu.
create table programmes (
    compte  text not null references comptes on delete cascade,
    nom     text not null,
    briques jsonb not null,
    primary key (compte, nom)
);
