# Versions de MC-RS

Règles de numérotation du serveur et journal des versions publiées. La version de MC-RS est distincte de la
version du protocole Bedrock (`CURRENT_PROTOCOL`) et de celle de Minecraft (`MINECRAFT_VERSION`) qu'il sert :
le journal donne les deux à chaque version.

## 1. Format

`MAJEUR.MINEUR.CORRECTIF`, selon [Semantic Versioning 2.0.0](https://semver.org/lang/fr/).

MC-RS est en bêta : le majeur reste à 0. La 1.0.0 viendra quand le serveur et ses plugins seront finis et que
Karim dira : « c'est celle-là ». C'est sa décision, jamais la conséquence d'une règle de ce document.

## 2. La version monte à chaque envoi

Depuis le 18/12/2026 (décision de Karim), la version monte à chaque envoi sur GitHub, release ou non. Les commits s'accumulent sur le `main` local et partent par paquets de 15 à 25, à la demande de Karim
ou en fin de session ; chaque paquet monte la version d'un cran :

| Le paquet contient | Nouvelle version |
|---|---|
| au moins une nouveauté (commit `feat`) ou un changement cassant (`feat!`, `BREAKING CHANGE`) | MINEUR + 1, CORRECTIF à 0 (0.140.3 devient 0.141.0) |
| tout autre commit (`fix`, `perf`, `docs`, `test`, `refactor`, `chore`…) | CORRECTIF + 1 (0.141.0 devient 0.141.1) |

`python scripts/release/next_version.py` donne la version du prochain envoi à partir des commits de
`origin/main..main` ; `--apply` l'écrit dans `Cargo.toml` et `Cargo.lock`. Avant chaque envoi :

1. `python scripts/release/next_version.py --apply` ;
2. commit `chore(version): 0.141.0` (le numéro donné), dernier commit du paquet ;
3. `git push origin main`, puis contrôle d'attribution des commits sur GitHub.

Est cassant tout ce qui oblige un utilisateur du serveur à agir ou lui fait perdre quelque chose :

- une montée de protocole (les clients de l'ancienne version sont refusés) ;
- un changement de palette qui migre les mondes à l'ouverture, ou une nouvelle version des sauvegardes de joueurs
  (`CURRENT_PLAYER_DATA_VERSION`) ;
- une clé de `server.toml` renommée, retirée ou dont la valeur par défaut change ;
- un changement de l'API des plugins, du format des packs servis ou de l'export Menu Forge.

Avant 1.0.0, un changement cassant monte le mineur, comme le prévoit Semantic Versioning pour les versions 0.x.
Il est toujours écrit dans le journal, sous « Changements cassants ».

## 3. Source unique

La version est écrite à un seul endroit : `version` dans `[workspace.package]` du `Cargo.toml` racine. Chaque
crate la reprend par `version.workspace = true` ; ne jamais écrire de numéro dans le `Cargo.toml` d'une crate.

Le serveur la lit par `env!("CARGO_PKG_VERSION")` : commande `/version`, réponse au Query (`server_engine`,
« MC-RS <version> ») et console du terminal.

## 4. Faire une release

Une release (tag, archives, release GitHub, annonce Discord) se fait seulement quand Karim la demande. Elle
porte la version du dernier envoi ; elle ne monte pas la version elle-même.

1. Renommer la section « Prochaine release » du journal (§ 7) en `### <version> – <date>` : protocole et
   version de Minecraft, nouveautés, corrections, changements cassants depuis la release précédente
   (`git log v<précédente>..HEAD --format=%s`). Une ligne par changement visible ; les commits de
   documentation et de test n'y figurent pas. Ce commit fait partie du paquet, qui part ensuite (§ 2).
2. Poser un tag annoté sur le commit `chore(version)` de cet envoi
   (`git tag -a v0.141.0 -m "MC-RS 0.141.0"`), et pousser le tag (`git push origin v0.141.0`).
3. Le tag lance `.github/workflows/release.yml` : le serveur est compilé pour Windows et pour Linux, chaque
   archive est essayée (premier démarrage, un joueur simulé entre en jeu, arrêt par `stop`), la release GitHub
   est publiée avec les deux archives, leurs empreintes SHA-256 et le texte de
   `scripts/release/release_info.py notes`, puis l'annonce part dans le salon `mc-rs` du Discord
   (`scripts/release/discord_announce.py`, webhook dans le secret `MCRS_DISCORD_WEBHOOK` ; le workflow
   `discord-check.yml`, lancé à la main, vérifie le webhook sans rien envoyer). Le workflow refuse un tag
   différent de la version du `Cargo.toml`. Vérifier la release sur GitHub et l'annonce une fois le workflow
   fini.

L'archive contient l'exécutable, `start.bat` ou `start.sh`, la notice `LISEZMOI.txt`, la licence, les packs
de `resource_packs/` et l'export Menu Forge : `scripts/release/package.sh`, qui
s'utilise aussi à la main pour essayer une archive avant de poser le tag. Les archives s'appellent
`mc-rs-windows-x64.zip` et `mc-rs-linux-x64.tar.gz`, sans numéro de version : les boutons de téléchargement du
site de documentation pointent sur `releases/latest/download/<archive>`, que GitHub dirige vers la dernière
release publiée. Le dossier contenu dans l'archive, lui, porte la version (`mc-rs-<version>-windows-x64/`).

## 5. Versions recalculées le 18/12/2026

La règle du § 2 a été rejouée sur les 221 envois réels de `main` depuis le 25/02/2026, lus dans l'historique
d'activité de GitHub (`python scripts/release/next_version.py history`), en partant de 0.1.0 au premier envoi :

| Date | Version |
|---|---|
| 31/03/2026 | 0.2.1 |
| 30/06/2026 | 0.20.0 |
| 30/09/2026 | 0.23.0 |
| 10/12/2026 (release publiée sous le numéro 0.13.0) | 0.33.1 |
| 18/12/2026, dernier envoi avant le recalcul | 0.140.0 |

La montée de 0.33 à 0.140 vient d'une centaine d'envois d'un seul commit entre le 10 et le 18/12, avant la
règle des paquets. `Cargo.toml` est passé de 0.13.0 à 0.140.0, et le premier envoi suivant prend 0.141.0. Les
tags `v0.1.0` à `v0.13.0` et la release 0.13.0 restent tels quels, avec l'ancienne numérotation (§ 6) ;
aucun numéro ne se recouvre.

## 6. Ancienne numérotation (jusqu'au 18/12/2026)

Jusqu'au 18/12/2026, la version ne montait qu'à chaque release, d'un cran (mineur pour une nouveauté,
correctif pour des corrections seules), et rien ne la montait entre deux releases.

### Versions reconstituées avant 2026-12-09

Avant ce document, rien n'avait été publié : 811 commits, aucun tag, toutes les crates en 0.1.0. Pour partir
d'un numéro qui reflète le travail fait, l'historique a été découpé en jalons, avec la règle d'alors : chaque
jalon ajoute des nouveautés, donc monte le mineur. Les corrections faites entre deux jalons sont comptées dans
le jalon qui les précède. Le tag de chaque version (`v0.1.0` à `v0.12.0`, posés le 2026-12-10) désigne le dernier commit du jalon,
juste avant le premier commit du suivant ; `v0.13.0` désigne le commit de la première release publiée.

| Version | Premier commit | Contenu | Protocole |
|---|---|---|---|
| 0.1.0 | 2026-02-24 `ed51407` | Première tentative, archivée le 2026-03-05 puis supprimée le 2026-05-28 | 766, puis 924 |
| 0.2.0 | 2026-03-22 `b35e40c` | Réécriture d'après PocketMine-MP : connexion chiffrée, terrain, biomes, chat, commandes | 924, puis 944 (1.26.10) le 2026-03-25 |
| 0.3.0 | 2026-04-13 `9d1cf00` | Inventaires, combat, portage de modules de PMMP (mobs, redstone, structures, biomes) | 944 |
| 0.4.0 | 2026-04-22 `3a4233b` | Panneau web d'administration, RCON, Query, packs de ressources, plugins Lua | 944 |
| 0.5.0 | 2026-05-19 `48c9595` | Fin du gel par connexion de RakNet | 975 (1.26.20) |
| 0.6.0 | 2026-05-28 `f74037a` | Générateur de terrain moderne (density functions), IA des mobs, ancien code supprimé | 975 |
| 0.7.0 | 2026-06-07 `23df837` | Nether et End : plusieurs mondes, portails, combat contre le dragon | 975 |
| 0.8.0 | 2026-07-08 `38cb5fa` | Simulateur de joueurs (`mc-rs-sim`) | 975, puis 1001 (1.26.30) le même jour |
| 0.9.0 | 2026-09-10 `b1060ec` | Migration des mondes et des inventaires, Menu Forge | 2169 (1.26.45) |
| 0.10.0 | 2026-10-25 `749087b` | Observation de BDS, cassage de blocs de PMMP, recettes et drops de BDS | 2193 (1.26.51) |
| 0.11.0 | 2026-12-04 `429c4e3` | Campagne de parité avec BDS : redstone, structures, commandes, mobs, banc de parité | 2225 (1.26.60 à 1.26.66) |
| 0.12.0 | 2026-12-05 `9dc192d` | NetherNet : le client 1.26.6x peut se connecter | 2225 |
| 0.13.0 | 2026-12-09 `768f3b3` | Console interactive du terminal | 2259 (1.26.70) |

## 7. Journal des versions

### 0.144.0 – 2026-12-31

Minecraft Bedrock 1.26.70, protocole 2259. Aucun changement de configuration requis depuis la 0.141.1.

#### Blocs de commande

- En créatif, les opérateurs peuvent programmer les blocs de commande à impulsion, à répétition et en chaîne.
- Les règles `commandBlocksEnabled`, `commandBlockOutput` et `maxCommandChainLength` contrôlent leur exécution.
- Le serveur accepte certaines commandes directes dans les chunks chargés à quatre chunks ou moins d’un
  joueur du monde normal. Les wagonnets de commande et les délais de chaîne restent à intégrer.

#### Monde et créatures

- L’eau et la lave se propagent au rythme de BDS. La lave peut enflammer les blocs combustibles voisins.
- Les colonnes de bulles poussent les entités vers le haut ou les entraînent vers le fond.
- Les objets jetés suivent une trajectoire plus proche de celle de BDS et peuvent brûler au sol.
- Les tiges de citrouille et de pastèque portent leurs fruits sur les mêmes sols que dans BDS.
- Les patrouilles de pillards se déplacent en groupe. Les raids et les golems du village persistent après un redémarrage.
- Un raid peut se terminer même si des participants ont disparu.
- Les villageois fuient les zombies proches et marquent une pause entre deux fuites.
- Les groupes de créatures respectent mieux les plafonds de population et les conditions du terrain.
- Les créatures aquatiques peuvent apparaître sous la glace ou parmi les plantes. Les axolotls et les
  poulpes luisants occupent davantage les grottes inondées.

#### Commandes et administration

- `/place` prend en charge les chambres des épreuves, les ruines de sentier et leurs pools jigsaw,
  ainsi que l’arbuste rouge et le champignon biscornu.
- `/reloadpacketlimitconfig` recharge les limites de paquets sans redémarrage. Un fichier invalide laisse les limites actives en place.
- Les administrateurs peuvent gérer la clé NetherNet depuis la console avec `serveridentity`.
- `/execute` précise quelle condition a échoué et interprète mieux la commande qui suit `run`.
- `/effect` conserve les effets masqués par un effet plus fort. `/enchant` vérifie la compatibilité des enchantements.
- Les commandes d’inventaire et de téléportation reprennent les contrôles et les réponses de BDS.
- `/gamerule` refuse les valeurs négatives et `/time` accepte les noms proposés par le client.
- `/script` mesure les événements natifs. `/gametest` utilise un registre vide. Le moteur JavaScript
  et le mode Éditeur restent indisponibles.

Les [sept scénarios des blocs de commande, de GameTest et du placement](inventaire/banc-command-blocks.md)
ont réussi face à BDS. Le [détail des écarts](40-INVENTAIRE-BDS.md) précise les limites de cette version.

### 0.141.1 – 2026-12-19

Protocole 2259, Minecraft 1.26.70. Première release depuis le changement de numérotation du 18/12/2026 :
elle suit la 0.13.0.

Nouveautés :

- inventaire tenu par le serveur comme chez BDS : fenêtres, identifiants de pile, refus des demandes invalides ;
- génération du monde : arbres et plantes des forêts, plaines, taïgas, savanes, jungles, marais et bosquets posés
  par les règles de BDS, neige et glace des biomes froids, point d'apparition d'un monde neuf choisi comme BDS, arbres
  posés sur le sol creusé par les grottes ;
- chargement des chunks deux fois plus rapide, au niveau de BDS, et sous-chunks envoyés à la demande du client comme BDS
  (`[world] sub_chunk_requests`) ;
- mouvement : corrections du serveur à la téléportation, au changement de dimension, au lit et au recul comme BDS ;
  déplacement du joueur et du bateau simulé par le serveur, en option (`[movement] simulate_players` et
  `simulate_boats`, coupés par défaut) ;
- mobs : abeille, perroquet, vex, allay, wither, dragon de l'Ender, slime, sorcière, araignées, cavalier du cheval
  zombie, volants du Nether, sons d'attaque, nuages d'effet et naissance des petits mesurés contre BDS ;
- villages : rassemblement, frontières et migration, zombification et guérison, fuite des villageois, golems et chats,
  raids et patrouilles de pillards ;
- chambres d'épreuve : coffre-fort, générateur d'épreuve et générateur d'objet sinistre ;
- structures : états des blocs des villages, cité antique, portails en ruine du Nether, cartes d'exploration centrées
  sur leur structure ;
- blocs : pose, appui, casse, drops et tuiles mesurés contre BDS (588 des 599 blocs sans comportement codé conformes),
  panneaux et étagères, vitesses de cassage ;
- objets : usage des 436 objets mesuré contre BDS, sacs, juke-box et disques, pinceau ;
- tables de butin et échanges des villageois comme chez BDS ;
- joueur et administration : modes de jeu, `op`, `deop`, `kick`, liste d'autorisation, réglages `allow_cheats`,
  `default_permission_level` et autres clés de `server.properties` de BDS ;
- commandes `/camera`, `/camerashake` et `/hud`, catalogue des commandes de BDS 1.26.70.3 ;
- découverte LAN NetherNet au format de BDS (`[nethernet] lan_visibility`, coupée par défaut).

Corrections :

- un joueur sans compte Xbox perdait sa position et son inventaire à chaque reconnexion : il est sauvegardé sous son
  SelfSignedId, comme chez BDS ;
- une image de skin dont la taille ne correspond pas à ses octets n'est plus envoyée au client ;
- opérateurs, bannis et liste blanche lus sans tenir compte de la casse ;
- remises des villageois : celle du héros du village s'applique avant celle de la guérison ; l'armurier propose ses
  9 offres.

Changements cassants :

- les plugins Lua ne sont plus chargés, la section `[plugins]` de `server.toml` est ignorée : les plugins sont refaits
  en WebAssembly ([`plugins/`](plugins/README.md)) ;
- les règles de jeu sont gardées avec le monde (`level.dat.json`), comme chez BDS : les clés de `server.toml` ne fixent
  plus que celles d'un monde neuf.

### 0.13.0 – 2026-12-10

Protocole 2259, Minecraft 1.26.70. Première version publiée, avec des archives à télécharger.

Nouveautés :

- console interactive du terminal : saisie fixe en bas, complétion, barre d'état
  ([`41-CONSOLE-INTERACTIVE.md`](41-CONSOLE-INTERACTIVE.md)) ;
- protocole 2259 : palette 1.26.70 (28 blocs), items, inventaire créatif, recettes et drops relevés sur BDS
  1.26.70.3 ([`42-PROTOCOL-2259.md`](42-PROTOCOL-2259.md)) ;
- archives Windows et Linux, avec scripts de lancement et notice (`LISEZMOI.txt`) ;
- un nouveau serveur génère son monde avec le générateur `noise`, le terrain de BDS (avant : l'ancien
  générateur `normal`). Un `server.toml` existant garde son réglage.

Corrections :

- l'ancien générateur trouve ses structures (fossiles, épaves…) dans l'exécutable ; il les lisait dans le
  dossier du code source, absent de la machine d'un joueur.

Changements cassants :

- seul le client 1.26.70 est accepté ; les versions 1.26.60 à 1.26.66 sont refusées ;
- les mondes 1.26.60 sont migrés à l'ouverture (les 4 états de `disc_press` deviennent de l'air) ;
  les sauvegardes de joueurs passent en version 4.
