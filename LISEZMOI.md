# Le serveur de Rare Earth Road Online, en Rust

Le plan complet est dans `Rare-Earth-Road-Online/docs/serveur_rust/plan_complet.md`.

**Où on en est :** les 7 lots sont faits.

- Lot 1 : on se connecte avec son compte, on choisit son serveur, on retrouve ses personnages et on marche dans tout le monde.
- Lot 2 : on chasse. Monstres, coups, compétences, effets, potions et pilules, XP, SP, niveaux, mort, retour en ville et réanimation.
- Lot 3 : les objets. Butin au sol, sac, équipement, usure, marchands, forgeron, alchimie et coffre.
- Lot 4 : les quêtes, les groupes (XP et butin partagés), les duels, les échanges et les guildes avec leur coffre et leur or.
- Lot 5 : les voyages, les parchemins de retour, les chevaux, les métiers avec leurs convois, et les familiers avec leur sac.
- Lot 6 : les briques. Programmes, boutons, pas à pas, bilan de session et programmes gardés.

- Lot 7 : le site de suivi (dossier `Rare-Earth-Online-telemetry`) connaît les deux serveurs. Le jeu de rôle de Robot Combat peut aller sur le nouveau. Les connexions sont limitées, et les bases sont copiées chaque jour.

## Choisir son serveur depuis Godot

Lance RERO, RERO 2D ou Robot Combat depuis l'éditeur. Dans RERO et RERO 2D, la page « Choisis ton serveur » arrive avant la connexion. Dans Robot Combat, elle arrive en cliquant sur « Jeu de rôle » ; les groupes et les autres modes restent sur le serveur actuel.

| Dans la liste | Où |
|---|---|
| Serveur actuel | En ligne, l'ancien |
| Nouveau serveur | En ligne, après `mettre-en-ligne.bat` |
| Nouveau serveur, sur ce PC | Docker, sur ce PC |
| Serveur actuel, sur ce PC | Docker, sur ce PC |

Chaque ligne garde ses propres personnages. Les comptes du serveur actuel en ligne et ceux du nouveau sont séparés : un nouveau mot de passe sur l'un ne change pas l'autre.

**Les joueurs ne voient rien de tout ça :** un jeu publié va toujours sur le serveur actuel. Pour leur ouvrir le nouveau : ajouter `"nouveau"` à `POUR_TOUS` dans `scripts/net/serveurs.gd`, dans les trois jeux.

## Mettre en ligne, à côté de l'ancien serveur

L'ancien serveur (`~/combat-robot`) continue tel quel. Le nouveau s'installe dans `~/rero-serveur`, avec ses propres bases.

1. Double-cliquer sur `mettre-en-ligne.bat`. Il prépare les programmes sur ce PC, les envoie, puis les installe. Le mot de passe du VPS est demandé deux fois, et peut-être une de plus pour `sudo`. Son adresse est la ligne `VPS=` de `.env`.
2. La première fois seulement, dans ISPConfig : Sites > `rero.efs91.fr` > Options > Apache Directives, coller les lignes de `docker/apache-directives.conf` sous ce qui y est déjà.
3. Dans Godot, choisir « Nouveau serveur ».

La première fois, il reprend une copie des comptes et des personnages de l'ancien. Ensuite, chacun avance de son côté.

**Pour une mise à jour :** relancer `mettre-en-ligne.bat`. Il fait d'abord une copie des bases, et ne touche pas aux personnages. Les joueurs connectés sont coupés quelques secondes.

**Pour l'arrêter :** `cd ~/rero-serveur && sudo docker compose stop`. L'ancien n'en dépend pas.

## Essayer sur ce PC

Ouvrir Docker Desktop : les serveurs démarrent tout seuls. Ensuite, lancer le jeu depuis Godot, ou double-cliquer sur :

- `essayer-rero.bat` pour RERO
- `essayer-rero-2d.bat` pour RERO 2D

L'ancien et le nouveau jouent chacun avec leur **copie** de `data` : le vrai serveur ne change pas.

## Lancer

Docker doit être ouvert. La première fois seulement, pour créer les mots de passe des bases :

    bash docker/creer-env.sh

Puis, sur le PC (ajouter `sudo` devant sur le VPS) :

    docker compose up -d --build

Avec en plus le serveur actuel, pour choisir entre les deux :

    docker compose --profile essai up -d --build

- Voir si tout va bien : `docker compose --profile essai ps`
- Lire le journal : `docker compose logs -f jeu1`
- Arrêter : `docker compose --profile essai stop`
- **Ne jamais lancer** `docker compose down -v` : le `-v` efface toutes les données.

## Retrouver un objet

Tout ce qu'un joueur gagne, achète, vend, jette, ramasse, améliore, casse, échange ou met au coffre de sa guilde est noté pendant 30 jours. Pour lire les 50 dernières lignes de `p12` :

    docker compose exec postgres psql -U postgres -d jeu1 -c "select quand, faits from journal where perso = 'p12' order by quand desc limit 50"

## Le site de suivi

Il pose ses questions au serveur général et aux serveurs de jeu, aux adresses `/suivi/…`, avec la clé `CLE_SUIVI` de `.env`. Sans cette clé, ces adresses n'existent pas. `docker/creer-env.sh` l'ajoute si elle manque. Sa mise en place est dans le `LISEZMOI.md` du site.

**À ne jamais montrer sur Internet :** `/suivi` et `/programmes`. Apache ne doit laisser passer que `/general` et `/jeu`.

## La sécurité

- **Connexions :** 3 000 en tout et 120 par adresse Internet, pour chaque programme ; 10 fenêtres par compte. Pour changer : `CONNEXIONS_MAX` et `CONNEXIONS_PAR_ADRESSE` dans `.env`.
- **Navigateurs :** en ligne, seuls les sites écrits dans `ORIGINES` peuvent ouvrir le jeu.
- **Messages :** trop nombreux ou trop gros, la connexion est coupée.
- **Mots de passe :** jamais gardés en clair. Cinq erreurs de suite, et le compte attend une minute. Un code reçu par e-mail s'annule après dix erreurs.
- **Professeurs :** impossible d'en créer un ici.
- **Docker :** chaque programme a sa limite de mémoire et de cœurs, sans aucun droit sur le reste de la machine.

## Les copies de secours

Chaque jour, les bases sont copiées dans `sauvegardes`, et gardées 14 jours. Pour remettre celle d'un jour (**ce qui a été fait depuis est perdu**) :

    docker compose stop general jeu1
    docker compose exec -T postgres pg_restore -U postgres --clean --if-exists -d jeu1 < sauvegardes/auto_jeu1_2026-12-29.dump
    docker compose up -d

Pour les comptes : pareil, avec `general` à la place de `jeu1`.

## Reprendre les données de l'ancien serveur

C'est déjà fait sur ce PC. Pour recommencer avec un dossier `data` plus récent :

    docker compose stop general jeu1
    docker compose run --rm -v ./data:/data:ro general --importer /data --remplacer
    docker compose run --rm -v ./data:/data:ro jeu1 --importer /data --remplacer
    docker compose up -d

`--remplacer` **efface** les comptes et les personnages du nouveau serveur avant de reprendre ceux de `data`. Si un total est faux, rien n'est gardé.

## Mettre à jour ce PC

    docker compose --profile essai up -d --build

Les données ne sont pas touchées : elles sont dans un espace à part des programmes.

## Les programmes

| Nom | Rôle | Port, sur la machine seulement |
|---|---|---|
| `general` | Comptes, liste des serveurs | 9180 |
| `jeu1` | Un monde et ses personnages | 9181 |
| `postgres` | La base de données | aucun |
| `bases` | Crée les bases manquantes, puis s'arrête | aucun |
| `sauvegardes` | Copie les bases chaque jour | aucun |
| `ancien` | Le serveur actuel (Godot), avec le profil `essai` | 9182 |

La mémoire et les cœurs donnés au jeu se règlent dans `.env`. **Garde ce fichier :** sans lui, les bases ne s'ouvrent plus.

## Quand Robot Combat change

- La carte, les règles, les textes ou les noms interdits : `exporter-carte.bat`, puis relancer avec `--build`. Le serveur refuse de démarrer avec une carte abîmée, et refuse les jeux qui n'ont pas les mêmes règles que lui.
- Les calculs (personnages, trajets, combats, compétences, monstres, XP, butin, objets, quêtes, groupes, duels, échanges, guildes) : `verifier.bat` fait jouer les mêmes situations à Godot et au serveur Rust, et montre toute différence (environ 3 minutes).
- `scripts/net` : recopier `net.gd`, `net_link.gd`, `lien_rust.gd`, `serveurs.gd`, `ticket.gd` et `accounts.gd` dans RERO, puis `python tools/maj.py` dans RERO 2D.

## L'adresse dans les jeux

Si l'adresse finit par `/general`, le jeu passe par le serveur général et le choix du serveur. Sinon, il se connecte comme avant. En ligne, l'adresse n'a pas changé. S'il n'y a qu'un serveur, le choix n'apparaît pas. Les adresses proposées sont dans `scripts/net/serveurs.gd`.

## Ce qui ne va jamais sur GitHub

`data`, `data-rero.tgz`, `sauvegardes`, `target` et `.env` : e-mails, personnages et mots de passe des joueurs. Ils sont déjà dans `.gitignore`.

Les fichiers `.bat` n'y vont pas non plus : ils ne servent que sur ce PC.
