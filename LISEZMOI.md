# Le serveur de Rare Earth Road Online, en Rust

Le plan complet est dans `Rare-Earth-Road-Online/docs/serveur_rust/plan_complet.md`.

**Où on en est :** les 7 lots sont faits.

- Lot 1 : on se connecte avec son compte, on choisit son serveur, on retrouve ses personnages et on marche dans tout le monde.
- Lot 2 : on chasse. Monstres, coups, compétences, effets, potions et pilules, XP, SP, niveaux, mort, retour en ville et réanimation.
- Lot 3 : les objets. Butin au sol, sac, équipement, usure, marchands, forgeron, alchimie et coffre.
- Lot 4 : les quêtes, les groupes (XP et butin partagés), les duels, les échanges et les guildes avec leur coffre et leur or.
- Les permissions de guilde (31/12/2026, `guildes.rs`) : inviter, utiliser le coffre, donner les permissions. Le chef peut tout ; un nouveau membre n'en a aucune ; les membres d'avant gardent les deux premières.
- Le marché des joueurs (31/12/2026, `etals.rs`) : un seul marché, commun aux 7 villes. Déposer un objet coûte une taxe, gardée dans la caisse de la ville où l'on se trouve ; l'or d'une vente attend au stand. Changer un prix fait payer la taxe qui manque, ou rend une part de celle payée en trop ; reprendre l'objet en rend aussi une part (`marche.remboursement`, 50 % au départ). Une pile se vend aussi à l'unité, sauf si le vendeur choisit « en lot ». Les objets en vente et les caisses sont dans la base (`marche`, `villes`). Chaque ville a déjà la place d'une guilde et de sa taxe, mais rien ne permet encore d'en prendre une.
- Les parchemins qui refont le personnage (31/12/2026, `parchemins.rs`) : changer de corps (version 3D, un parchemin offert à un personnage né en 2D), remettre une compétence, la STR ou l'INT à zéro. Ils se lisent à la main, jamais par un programme.
- Lot 5 : les voyages, les parchemins de retour, les chevaux, les métiers avec leurs convois, et les familiers avec leur sac.
- Lot 6 : les briques. Programmes, boutons, pas à pas, bilan de session et programmes gardés.

- Lot 7 : le site de suivi (dossier `Rare-Earth-Online-telemetry`) connaît les deux serveurs. Le jeu de rôle de Robot Combat peut aller sur le nouveau. Les connexions sont limitées, et les bases sont copiées chaque jour.

## Où vont les jeux

RERO, RERO 2D et le jeu de rôle de Robot Combat vont tous sur le serveur en ligne, `jeu.rare-earth-road.fr`, dans Godot comme une fois publiés. Dans Robot Combat, les comptes de départ, les groupes et les autres modes restent sur l'ancien serveur.

La liste est dans `scripts/net/serveurs.gd`. Avec un deuxième serveur dedans, la page « Choisis ton serveur » revient toute seule.

## En ligne : le VPS réservé au jeu

L'ancien serveur reste sur l'ancien VPS (`combat-robot.efs91.fr`, `rero.efs91.fr`) : rien ici n'y touche.

| Adresse | Quoi | Sur le VPS |
|---|---|---|
| `rare-earth-road.fr` | Le site | `/srv/rero/web/site` |
| `jeu.rare-earth-road.fr` | Le serveur : `/general` et `/jeu` | `/srv/rero` |
| `rare-earth-road.fr/download` | RERO à télécharger et ses mises à jour, envoyés par l'appli d'équilibrage ou l'onglet Build de Godot | `/srv/rero/web/download` |
| `2d.rare-earth-road.fr` | RERO 2D, qui va directement sur le nouveau serveur | `/srv/rero/web/2d` |
| `telemetry.rare-earth-road.fr` | Le suivi des joueurs, avec son mot de passe | `/srv/suivi` |
| (pas visible d'Internet) | Le relais d'e-mails Microsoft | `/srv/smtp-relais` |

**Depuis ce PC, avec la clé `.ssh\id_ed25519_rero`** (l'adresse du VPS est la ligne `VPS=` de `.env`) :

- `mettre-en-ligne.bat` : construit, envoie et installe le serveur. Il copie d'abord les bases et ne touche pas aux personnages. Les joueurs sont coupés quelques secondes.
- `envoyer-le-site.bat` : envoie le site (`dev/www/rero`). La version d'avant reste dans `web/site.avant`.
- `envoyer-rero-2d.bat` : envoie la version web déjà faite de RERO 2D (son dossier `build/web`).
- `recuperer-les-copies.bat` : ramène les copies de secours du VPS dans `sauvegardes/vps`.

**Sur le VPS**, dans `/srv/rero` :

- Voir si tout va bien : `docker compose ps`
- Lire le journal : `docker compose logs -f jeu1`
- Arrêter, démarrer : `systemctl stop rero`, `systemctl start rero`

**Comment il est protégé :** connexion par clé ou par mot de passe long (5 erreurs : adresse bloquée une heure ou plus, par fail2ban), pare-feu ouvert pour SSH et le web seulement, mises à jour de sécurité automatiques. S'il doit redémarrer pour ça, c'est à 5 h ; le jeu sauvegarde d'abord et revient tout seul, en moins d'une minute.

**Le HTTPS** est géré par Caddy (`docker/Caddyfile`), sans rien à renouveler.

**« Jeu en maintenance »** : pendant une mise en ligne, l'appli d'équilibrage écrit `/srv/rero/web/maintenance.json` (`{"jeux": {"rero": heure de fin, "2d": …, "rc": …}}`). Les jeux le lisent sur `https://jeu.<domaine>/maintenance.json` quand ils ne peuvent plus entrer. `{"jeux": {}}` : rien en cours.

**Tout réinstaller sur un VPS Ubuntu neuf :** installer `docker.io` et `docker-compose-v2`, poser le relais dans `/srv/smtp-relais` (son `.env`, puis `docker compose create`), lancer `mettre-en-ligne.bat`, puis remettre une copie de secours. Un dossier `data` de l'ancien serveur posé dans `/srv/rero/reprise/data` est repris la première fois.

## Un serveur sur ce PC

Il n'y en a plus. Pour en relancer un, vide, un jour :

    docker compose up -d --build

Le jeu y va s'il est lancé avec `-- --serveur=ws://127.0.0.1:9180/general`. **Ne jamais lancer** `docker compose down -v` sur le VPS : le `-v` efface toutes les données.

## Robot Combat : un seul compte pour tout

Robot Combat se connecte ici, comme les autres jeux. Ses groupes de classe sont restés sur l'ancien serveur (efs91.fr) : le joueur y entre avec un ticket signé, sans rien taper. Dans `SERVEURS`, c'est le serveur `robot`, marqué `cache` : il n'est jamais proposé comme un monde.

Pour relier les deux, **une seule fois**, après la mise en ligne du serveur : lancer `relier-robot-combat.bat`, puis coller la commande sur l'ancien serveur. La clé est `CLE_ROBOT` ici et `TICKET_CLE` là-bas ; `docker/creer-env.sh` l'invente si elle manque.

Un professeur crée toujours les comptes de ses élèves et change leur mot de passe : l'ancien serveur confirme que c'est bien son groupe, puis le compte est créé ou changé ici.

## Retrouver un objet

Tout ce qu'un joueur gagne, achète, vend, jette, ramasse, améliore, casse, échange ou met au coffre de sa guilde est noté pendant 30 jours. Pour lire les 50 dernières lignes de `p12`, sur le VPS, dans `/srv/rero` :

    docker compose exec postgres psql -U postgres -d jeu1 -c "select quand, faits from journal where perso = 'p12' order by quand desc limit 50"

## Le site de suivi

Il pose ses questions au serveur général et aux serveurs de jeu, aux adresses `/suivi/…`, avec la clé `CLE_SUIVI` de `.env`. Sans cette clé, ces adresses n'existent pas. `docker/creer-env.sh` l'ajoute si elle manque. Sur le VPS, il se met à jour à part : `cd /srv/suivi && git pull && docker compose up -d --build`.

**À ne jamais montrer sur Internet :** `/suivi` et `/programmes`. Caddy ne laisse passer que `/general` et `/jeu`.

## La sécurité

- **Connexions :** 3 000 en tout et 120 par adresse Internet, pour chaque programme ; 10 fenêtres par compte. Pour changer : `CONNEXIONS_MAX` et `CONNEXIONS_PAR_ADRESSE` dans `.env`.
- **Navigateurs :** en ligne, seuls les sites écrits dans `ORIGINES` peuvent ouvrir le jeu.
- **Messages :** trop nombreux ou trop gros, la connexion est coupée.
- **Mots de passe :** jamais gardés en clair. Cinq erreurs de suite, et le compte attend une minute. Un code reçu par e-mail s'annule après dix erreurs.
- **Professeurs :** impossible d'en créer un ici. C'est le serveur des groupes de Robot Combat qui dit qui est professeur.
- **Docker :** chaque programme a sa limite de mémoire et de cœurs, sans aucun droit sur le reste de la machine.

## Les copies de secours

Chaque jour, sur le VPS, les bases sont copiées dans `/srv/rero/sauvegardes`, et gardées 14 jours. Pour remettre celle d'un jour (**ce qui a été fait depuis est perdu**) :

    docker compose stop general jeu1
    docker compose exec -T postgres pg_restore -U postgres --clean --if-exists -d jeu1 < sauvegardes/auto_jeu1_2026-12-29.dump
    docker compose up -d

Pour les comptes : pareil, avec `general` à la place de `jeu1`.

## Reprendre les données de l'ancien serveur

C'est déjà fait. Pour recommencer, sur le VPS, avec un dossier `data` plus récent posé dans `/srv/rero` :

    docker compose stop general jeu1
    docker compose run --rm -v ./data:/data:ro general --importer /data --remplacer
    docker compose run --rm -v ./data:/data:ro jeu1 --importer /data --remplacer
    docker compose up -d

`--remplacer` **efface** les comptes et les personnages du nouveau serveur avant de reprendre ceux de `data`. Si un total est faux, rien n'est gardé.

## Les programmes

| Nom | Rôle | Port, sur la machine seulement |
|---|---|---|
| `general` | Comptes, liste des serveurs | 9180 |
| `jeu1` | Un monde et ses personnages | 9181 |
| `postgres` | La base de données | aucun |
| `bases` | Crée les bases manquantes, puis s'arrête | aucun |
| `sauvegardes` | Copie les bases chaque jour | aucun |

La mémoire et les cœurs donnés au jeu se règlent dans `.env`. **Garde ce fichier :** sans lui, les bases ne s'ouvrent plus.

## Quand Robot Combat change

- La carte, les règles, les textes ou les noms interdits : `exporter-carte.bat`, puis `mettre-en-ligne.bat`. Le serveur refuse de démarrer avec une carte abîmée, et refuse les jeux qui n'ont pas les mêmes règles que lui.
- Les calculs (personnages, trajets, combats, compétences, monstres, XP, butin, objets, quêtes, groupes, duels, échanges, guildes) : `verifier.bat` fait jouer les mêmes situations à Godot et au serveur Rust, et montre toute différence (environ 3 minutes).
- `scripts/net` : recopier `net.gd`, `net_link.gd`, `lien_rust.gd`, `serveurs.gd`, `ticket.gd` et `accounts.gd` dans RERO, puis `python tools/maj.py` dans RERO 2D.

## L'adresse dans les jeux

Si l'adresse finit par `/general`, le jeu passe par le serveur général et le choix du serveur. Sinon, il se connecte comme avant.

## Ce qui ne va jamais sur GitHub

`data`, `data-rero.tgz`, `sauvegardes`, `target` et `.env` : e-mails, personnages et mots de passe des joueurs. Ils sont déjà dans `.gitignore`.

Les fichiers `.bat` n'y vont pas non plus : ils ne servent que sur ce PC.
