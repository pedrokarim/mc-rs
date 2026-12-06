# Performance de mc-rs sous charge, mesurée contre BDS

Karim avait trouvé mc-rs « catastrophique » en jeu. Ce document mesure le serveur sous charge, sur la même
machine que BDS 1.26.66.1, décrit ce qui bloquait la boucle principale et ce qui a été corrigé, et donne la
commande pour rejouer la mesure.

PMMP n'est pas mesuré : son support s'arrête au protocole 1001, et les bots parlent le protocole 2225. Il
reste la référence du comportement à reproduire (envoi des chunks, mouvement refusé hors des chunks chargés,
fenêtre fiable de RakLib).

## Méthode

`bds-capture load` (`scripts/dev/bds_capture/load.go`) lance un seul serveur à la fois, dans un monde neuf
(créatif, générateur `noise` pour mc-rs, monde infini par défaut pour BDS), distance de vue 8, et connecte
des bots hors ligne par RakNet. Après 15 s de mise en route, il remet les compteurs à zéro (`/timings reset`
sur mc-rs) et mesure pendant 60 s :

- les TPS, tirés de `/time query gametime` au début et à la fin de la fenêtre ;
- le CPU du processus, en pourcentage d'un cœur (moyenne, et pire seconde), et sa mémoire (ensemble de
  travail à la fin, et pic relevé chaque seconde), par `GetProcessTimes` et `GetProcessMemoryInfo` ;
- le temps de réponse d'une commande (`/time query gametime`) envoyée chaque seconde par le bot 0 ; une
  commande sans réponse au bout de 5 s est comptée à part. Avec une soixantaine de commandes, le p99 est le
  pire cas : il varie d'une mesure à l'autre ;
- les chunks reçus par l'ensemble des bots, les corrections de position (`MovePlayer` ou
  `CorrectPlayerMovePrediction` adressés au bot lui-même) et la distance horizontale parcourue par bot ;
- pour mc-rs, le rapport `/timings` : distribution des ticks de jeu (moyenne, p50, p99, max), plus long
  traitement des paquets reçus, et coût de chaque phase de la boucle.

| Scénario | Ce que font les bots |
|---|---|
| `repos-1` | un bot immobile |
| `vol-1`, `vol-10`, `vol-30` | 1, 10 ou 30 bots en mode spectateur volent droit devant, chacun dans sa direction (angle i·2π/N), à 10,85 blocs/s |
| `mobs-200` | un bot sur une plateforme de pierre entourée de verre, 200 mobs invoqués (zombies, squelettes, vaches, moutons), de nuit |

Les bots volent : BDS simule le mouvement à partir des entrées du client et ramène un bot qui annonce une
position sans les entrées qui y mènent. Sur BDS, un spectateur qui envoie
l'entrée « avant » parcourt 651 blocs en 60 s, d'où les 10,85 blocs/s. À cette vitesse, un bot change de
chunk toutes les 1,5 s, et le serveur doit lui préparer une nouvelle rangée de 17 chunks à chaque fois.

Machine : Windows, 16 processeurs logiques. Mesures du 5 décembre 2026, une seule passe par scénario.
« Avant » est `main` au commit 5ec085c ; « après » est la branche avec les corrections ci-dessous. Les
fichiers JSON et les journaux de chaque serveur sont dans `run/load/results/` (ignoré par git).

## Résultats

| Scénario | Serveur | TPS | CPU moyen / pire s (%) | Mémoire fin (Mio) | Commande moy. / p99 (ms) | Sans réponse | Chunks reçus | Distance par bot | Corrections |
|---|---|---|---|---|---|---|---|---|---|
| repos-1 | avant | 20,03 | 3 / 5 | 153 | aucune réponse | 20 | 0 | 0 | 0 |
| repos-1 | après | 20,01 | 2 / 6 | 173 | 19 / 56 | 0 | 0 | 0 | 0 |
| repos-1 | BDS | 20,04 | 5 / 25 | 462 | 43 / 87 | 0 | 0 | 0 | 0 |
| vol-1 | avant | 20,01 | 173 / 298 | 494 | 41 / 130 | 0 | 680 | 651 | 0 |
| vol-1 | après | 20,00 | 188 / 554 | 496 | 53 / 403 | 0 | 655 | 632 | 0 |
| vol-1 | BDS | 20,03 | 24 / 62 | 505 | 70 / 163 | 0 | 660 | 642 | 42 |
| vol-10 | avant | 10,92 | 271 / 411 | 575 | 393 / 2 290 | 11 | 1 033 | 631 | 0 |
| vol-10 | après | 19,59 | 754 / 1 296 | 1 369 | 77 / 1 553 | 0 | 3 609 | 591 | 25 |
| vol-10 | BDS | 19,47 | 186 / 537 | 944 | 66 / 630 | 0 | 7 680 | 648 | 100 |
| vol-30 | avant | 13,83 | 286 / 414 | 700 | 67 / 589 | 14 | 4 432 | 672 | 0 |
| vol-30 | après | 19,90 | 914 / 1 286 | 1 768 | 52 / 363 | 0 | 12 102 | 556 | 2 497 |
| vol-30 | BDS | 19,82 | 160 / 262 | 996 | 38 / 71 | 0 | 23 657 | 646 | 453 |
| mobs-200 | avant | 20,01 | 17 / 39 | 187 | 33 / 89 | 0 | 0 | 0 | 0 |
| mobs-200 | après | 20,00 | 14 / 35 | 196 | 41 / 53 | 0 | 0 | 0 | 0 |
| mobs-200 | BDS | 19,99 | 24 / 33 | 479 | 55 / 97 | 0 | 0 | 0 | 0 |

Avant, en `repos-1`, mc-rs n'a reçu aucune des commandes du bot (aucune `CommandRequest` dans son journal) ;
la cause n'a pas été cherchée, et le cas ne s'est plus produit après. Avant, la distance parcourue ne prouve
rien : mc-rs acceptait toute position, même dans un chunk qu'il n'avait pas encore.

Ticks de jeu de mc-rs (`/timings`) :

| Scénario | Avant : moy. / p99 / max (ms) | Après : moy. / p99 / max (ms) | Plus long traitement des paquets reçus, avant / après (ms) |
|---|---|---|---|
| repos-1 | 0,4 / 1,4 / 40 | 1,0 / 2,2 / 3 | 0,02 / 0,17 |
| vol-1 | 0,9 / 2,2 / 120 | 0,4 / 1,7 / 52 | 0,5 / 0,3 |
| vol-10 | 5,4 / 180 / 611 (664 ticks en 60 s) | 5,3 / 29 / 2 277 | 3 825 / 54 |
| vol-30 | 30,9 / 62 / 20 037 (870 ticks) | 11,2 / 60 / 466 | 5 082 / 62 |
| mobs-200 | 12,8 / 93 / 283 | 7,9 / 23 / 33 | 7,9 / 0,2 |

Ce qui reste derrière BDS :

- La génération. Le générateur `noise` prend 150 à 200 ms par chunk ; mc-rs y met tous ses cœurs (914 % de
  CPU en `vol-30`, contre 160 % pour BDS) et livre encore deux fois moins de chunks. Les bots attendent
  leurs chunks : 2 497 corrections et 556 blocs par bot en `vol-30`, contre 646 sur BDS. C'est le chantier
  du générateur, pas de la boucle.
- La mémoire. Un chunk chargé n'est jamais déchargé (commentaire `shortcut:` de
  `ChunkCache::save_dirty_in_background`) : 1,8 Gio après une minute à trente bots, et elle croît tant que les
  joueurs explorent.
- Deux gels isolés de la boucle, non reproduits sur deux autres passes : 2,3 s dans `block_effects` en
  `vol-10`, et 458 ms dans `mobs` en `vol-30` (voir la fin du document).
- Le temps de réponse des commandes sous charge : p99 de 363 ms à 1,5 s selon la passe, contre 71 à 630 ms
  pour BDS.

## Goulets trouvés et corrections

Chaque correction a déplacé le goulet vers la suivante ; elles sont dans l'ordre où la mesure les a fait
apparaître.

### Réception et envoi RakNet hors de la boucle

`crates/mc-rs-raknet/src/udp_io.rs`. La boucle principale lisait elle-même le socket UDP, un datagramme par
tour, avec les tampons par défaut du système. Une tâche reçoit maintenant les datagrammes et une autre les
envoie, avec des tampons de 8 Mio comme le `ServerSocket` de RakLib, et la boucle en traite jusqu'à 100
d'affilée (`Server::tickProcessor`). `Session::tick` et `RakNetServer::tick_sessions` ne font plus d'attente
réseau. Avec trente bots qui marchaient (ancien scénario, 4,3 blocs/s), le p99 des commandes est passé de
2 082 ms, avec 8 commandes sans réponse, à 55 ms, et le pire tick de jeu de 843 à 38 ms.

### Renvois limités aux datagrammes expirés

`crates/mc-rs-raknet/src/reliability/send.rs`, `check_timeouts`. Chaque tick de session parcourait tous les
datagrammes en attente d'acquittement. Les dates d'envoi croissent avec le numéro de séquence : le parcours
s'arrête maintenant au premier datagramme encore dans les temps, comme `SendReliabilityLayer::update` de
RakLib.

### Fenêtre des messages fiables

`crates/mc-rs-raknet/src/reliability/send.rs`, `release_backlog`. mc-rs envoyait tous les messages fiables
d'un coup ; la fenêtre de RakLib était déclarée mais pas utilisée. RakLib retient un message dont l'index
dépasse de 512 le plus ancien non acquitté, parce que le client le jetterait et qu'il faudrait le renvoyer.
Sans elle, avec trente bots, la phase `raknet` montait à 2,7 s pour un seul tick ; avec le port de
`reliableWindow`, `reliableBacklog` et `updateReliableWindow`, elle reste sous 35 ms.

### Sauvegarde automatique hors de la boucle

`world/chunk_cache.rs`, `world/chunk_workers.rs`. La sauvegarde automatique sérialisait et écrivait tous les
chunks modifiés depuis la précédente, y compris ceux qui venaient d'être générés : 224 ms pour 197 chunks, et
jusqu'à 800 ms de tick avec trente bots. Le worker écrit maintenant lui-même le chunk qu'il vient de générer
(dans le journal de la LevelDB, sans flush). La sauvegarde automatique ne sérialise plus que les chunks
modifiés en jeu et confie l'écriture à un thread `chunk-saver`, unique pour garder l'ordre des sauvegardes.
L'arrêt du serveur attend la fin de l'écriture.

### Aucun chunk généré dans la boucle pendant un mouvement

`connection/movement.rs`, `connection/health.rs`, `connection/dimension.rs`, `ai/route.rs`. Les workers
généraient déjà les chunks à envoyer, mais toute lecture de bloc dans un chunk absent le générait sur place,
dans la boucle principale. Un joueur qui devance ses chunks provoquait ces lectures à chaque paquet de
mouvement : blocs traversés (`check_block_intersections`), portail du Nether, portail de l'End. Avec dix
bots, le traitement d'un lot de paquets reçus a duré jusqu'à 4,6 s, et le serveur tombait à 0 TPS.

Comme PMMP (`Player::handleMovement`, `World::isInLoadedTerrain`), un mouvement qui mène dans un chunk pas
encore chargé est maintenant refusé : le joueur est renvoyé à sa position (`MovePlayer`, mode reset) et les
entrées parties avant la correction sont ignorées (`forceMoveSync` de `NetworkSession::syncMovement`). Les
portails et les blocs traversés lisent de l'air dans un chunk absent, comme `World::getBlockAt`, et la
recherche de chemin des mobs tient un tel chunk pour infranchissable.

### Plus de workers de génération

`world/chunk_workers.rs`. Mesuré dans les workers pendant `vol-1` : 150 à 200 ms par chunk, presque tout
dans le générateur (lumière, analyse du paquet et compression restent sous la milliseconde). Les workers
étaient plafonnés à 4, soit une vingtaine de chunks par seconde pour tout le serveur, et une demande attendait
en moyenne 3,3 s dans la file en `vol-10`. Leur nombre suit maintenant `async-workers: auto` de PMMP,
cœurs moins deux, sans plafond : 14 sur la machine de mesure.
`[world] generation_threads` dans `server.toml` le fixe à la main.

### Chunks envoyés une fois par tick de jeu

`main.rs`, phase `chunk_send`. L'envoi des chunks tournait à chaque tick serveur, 100 fois par seconde : un
joueur pouvait recevoir 400 chunks par seconde, et le compte à rebours de `order_chunks` s'écoulait cinq
fois trop vite. Il tourne maintenant une fois par tick de jeu, 4 chunks par joueur, comme
`Player::doChunkRequests`. En `vol-30`, entre une passe sans et une passe avec ce changement, la distance par
bot est passée de 430 à 599 blocs et le p99 des commandes de 2,9 s à 1,4 s.

### Distribution des ticks dans `/timings`

`timings.rs`. Le rapport donne la distribution des ticks de jeu et des autres ticks serveur (moyenne, p50,
p99, max, sur 120 000 ticks au plus) et le plus long traitement des paquets reçus. C'est ce qui a permis de
voir des gels de plusieurs secondes derrière une moyenne de quelques millisecondes.

## À reprendre

Mobs (200 mobs invoqués, mesuré avec une sonde temporaire dans `ai/`) : `update_route`, la recherche de
chemin A\* de `ai/route.rs::find_ground_path`, fait environ 90 % du temps des mobs, soit 3,1 s sur 10 s
(15 ms par tick de jeu), et le coût croît avec le temps. Capteurs, évaluation, exécution et contrôleurs
restent chacun sous 0,5 ms par tick, le déplacement aussi. Chaque recherche va jusqu'à
`DEFAULT_MAX_EXPANDED` (100 nœuds), et chaque nœud teste 8 voisins avec `walkable_y` et trois `get_block`,
les cardinaux étant retestés pour les diagonales. Une cible inaccessible (ici derrière le verre) épuise la
limite à chaque fois, et le chemin partiel est recalculé dès qu'il est parcouru, en plus du recalcul tous les
`ROUTE_UPDATE_CYCLE` (20) ticks. Pistes : mémoriser `walkable` le temps d'une recherche, espacer les
recherches après un échec, borner le nombre de nœuds par tick pour tous les mobs, rendre `get_block` moins
cher.

Restent aussi :

- `mob_entities.rs`, `in_water` : lit un bloc dans un chunk absent et le génère dans la boucle. C'est la
  seule génération synchrone relevée pendant les vols, hors apparition du joueur (quatre fois en 40 s à
  trente bots, 458 ms de phase `mobs` au pire).
- Le gel de 2,3 s dans `block_effects` en `vol-10` : juste avant, les journaux montrent 104 objets
  `minecraft:kelp` lâchés en 22 s, par colonnes entières (une par bloc de hauteur), à deux positions. Des
  colonnes de varech générées se cassent dès leur arrivée, ce que BDS ne fait pas. Le gel n'est pas revenu
  sur deux autres passes, et aucune génération synchrone n'a été relevée dans cette phase.
- Une demande de chunk abandonnée par le joueur (il est parti plus loin) reste dans la file des workers et
  sera générée quand même.
- Le coût du générateur `noise` lui-même, et le déchargement des chunks.

## Rejouer la mesure

Depuis la racine du dépôt, avec une copie de BDS à soi dans `run/bds/` (comme pour le banc de parité,
[`38-PARITE-BDS.md`](38-PARITE-BDS.md)) :

```powershell
cargo build --release -p mc-rs-server
cd scripts\dev\bds_capture; $env:GOARCH = "amd64"; go build -o bds-capture.exe .; cd ..\..\..
scripts\dev\bds_capture\bds-capture.exe load
```

Sans option, la commande mesure mc-rs puis BDS sur les cinq scénarios, 60 s chacun (environ 17 minutes), et
affiche le tableau à la fin. Options utiles :

```powershell
scripts\dev\bds_capture\bds-capture.exe load -targets mcrs -scenarios vol-30 -duration 2m
scripts\dev\bds_capture\bds-capture.exe load -targets mcrs -mcrs C:\chemin\autre\mc-rs-server.exe -out run\load\results\autre.json
```

`-scenarios` accepte `repos-N`, `vol-N` et `mobs-N` pour tout N. Les ports se règlent comme pour
`bds-capture parity` (`-mcrs-port`, `-bds-port`, `-bds-udp`) ; `-view-distance` change la distance de vue
des deux serveurs. mc-rs tourne dans `run/load/`, avec son monde `load` recréé à chaque scénario ; les
résultats vont dans `run/load/results/load-<date>.json`, avec le journal de chaque serveur par scénario
(`mcrs_<scénario>.log`, `bds_<scénario>.log`).

Pour comparer deux versions de mc-rs, garder une copie du binaire d'avant et passer chacune par `-mcrs`, l'une
après l'autre, sur une machine au repos : un build ou un autre serveur qui tourne en même temps fausse le CPU
et les temps de réponse.
