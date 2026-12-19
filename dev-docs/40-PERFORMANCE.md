# Performance de mc-rs sous charge, mesurée contre BDS

Karim avait trouvé mc-rs « catastrophique » en jeu. Ce document mesure le serveur sous charge, sur la même
machine que BDS 1.26.66.1, décrit ce qui bloquait la boucle principale et ce qui a été corrigé, et donne la
commande pour rejouer la mesure.

PMMP n'est pas mesuré : son support s'arrête au protocole 1001, et les bots parlent le protocole 2225. Il
reste la référence du comportement à reproduire (envoi des chunks, déchargement des chunks, fenêtre fiable de
RakLib). Pour le mouvement vers un chunk pas encore chargé, mc-rs suit BDS (voir plus bas).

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
- depuis le 6 décembre, parmi ces corrections, celles reçues alors que le bot était dans un chunk qu'il
  n'avait pas encore reçu, le recul moyen d'une correction, et la part des `PlayerAuthInput` envoyés depuis un
  tel chunk ;
- pour mc-rs, le rapport `/timings` : distribution des ticks de jeu (moyenne, p50, p99, max), plus long
  traitement des paquets reçus, chunks chargés hors des workers (donc dans la boucle principale) et chunks
  déchargés, et coût de chaque phase de la boucle.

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

## Résultats du 5 décembre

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

Ce soir-là restaient derrière BDS la génération (deux fois moins de chunks livrés), les 2 497 corrections de
`vol-30`, la mémoire (aucun chunk déchargé, 1,8 Gio après une minute à trente bots), deux gels isolés (2,3 s
dans `block_effects`, 458 ms dans `mobs`) et le temps de réponse des commandes. Les mesures du lendemain
reprennent ces points.

## Résultats du 6 décembre

Même méthode et même machine, mais d'autres serveurs de test tournaient en même temps : les deux serveurs
reçoivent deux à trois fois moins de chunks que la veille, et les chiffres absolus varient d'une passe à
l'autre. La comparaison vaut à l'intérieur d'une passe. « Avant » est la branche au commit ac098c6 (correctif
NetherNet, [`39-NETHERNET.md`](39-NETHERNET.md)) ; « après » ajoute les corrections décrites plus bas. Le
nombre entre parenthèses compte les corrections reçues alors que le bot était dans un chunk qu'il n'avait pas
encore reçu.

| Scénario | Serveur | TPS | CPU moyen / pire s (%) | Mémoire fin (Mio) | Commande moy. / p99 (ms) | Chunks reçus | Corrections | Envois hors chunks reçus | Distance par bot |
|---|---|---|---|---|---|---|---|---|---|
| vol-10 | avant | 19,99 | 271 / 347 | 798 | 49 / 418 | 1 688 | 3 414 (3 414) | 39,1 % | 406 |
| vol-10 | BDS | 19,64 | 147 / 206 | 871 | 53 / 407 | 5 178 | 273 (0) | 0,0 % | 642 |
| vol-30 | avant | 19,42 | 184 / 272 | 595 | 100 / 650 | 3 190 | 11 087 (11 087) | 55,2 % | 280 |
| vol-30 | BDS | 19,92 | 129 / 209 | 845 | 53 / 235 | 14 884 | 841 (11) | 24,8 % | 627 |
| vol-10 | après | 20,00 | 281 / 342 | 672 | 39 / 75 | 1 523 | 0 | 44,8 % | 651 |
| vol-10 | BDS | 19,83 | 104 / 216 | 811 | 47 / 84 | 3 232 | 370 (0) | 7,6 % | 641 |
| vol-30 | après | 19,99 | 279 / 355 | 652 | 65 / 666 | 3 152 | 0 | 62,6 % | 648 |
| vol-30 | BDS | 19,66 | 170 / 279 | 936 | 59 / 723 | 19 549 | 1 349 (2) | 0,7 % | 638 |

Ticks de jeu de mc-rs (moyenne, p99, max), avant puis après : `vol-10` 6,0 / 22,6 / 605 ms puis 2,9 / 17,4 /
122 ms ; `vol-30` 29,2 / 72,6 / 1 311 ms puis 14,6 / 40,4 / 965 ms. Une seconde passe `vol-30` après
correction donne 12,1 / 32,0 / 98 ms.

BDS laisse ses bots devancer leurs chunks sans les corriger : dans la passe d'avant, ils envoient un quart de
leurs entrées de `vol-30` depuis un chunk pas encore reçu, et BDS ne les corrige que 11 fois dans ce cas. Ses
autres corrections sont des écarts de prédiction (recul moyen de 0,6 à 1,6 bloc). mc-rs ramenait le bot en
arrière à chaque entrée tant que le chunk n'était pas prêt : 11 087 corrections en `vol-30`, 0,9 bloc de
recul en moyenne, 280 blocs parcourus. Après correction, mc-rs n'en envoie plus aucune et ses bots parcourent
la même distance que ceux de BDS.

Ce qui reste derrière BDS :

- Les chunks livrés. BDS en livre deux à six fois plus, et ses bots ne sont presque jamais devant leurs chunks
  (0,7 à 7,6 % des envois), ceux de mc-rs de 45 à 63 %. Un vrai joueur verrait le terrain arriver après lui.
  La cause est la génération (voir « À reprendre »).
- Le temps de réponse des commandes sous charge : dans ces passes, p99 de 75 à 666 ms contre 84 à 723 ms
  pour BDS, avec de grands écarts d'une passe à l'autre.

## Résultats du 6 décembre, après la sortie du régime de tâche de fond

Même méthode, mc-rs et BDS dans la même passe, d'autres agents compilaient sur la machine. mc-rs a les
corrections des trois sections « Workers sur les cœurs économes », « Caches des density functions » et
« Entités déchargées avec leur chunk ».

| Scénario | Serveur | TPS | CPU moyen / pire s (%) | Mémoire fin (Mio) | Commande moy. / p99 (ms) | Chunks reçus | Corrections | Envois hors chunks reçus | Distance par bot |
|---|---|---|---|---|---|---|---|---|---|
| vol-10 | mc-rs | 19,97 | 633 / 829 | 1 766 | 49 / 163 | 4 838 | 0 | 0,0 % | 625 |
| vol-10 | BDS | 19,11 | 302 / 518 | 904 | 77 / 1 577 | 6 900 | 708 (0) | 1,2 % | 634 |
| vol-30 | mc-rs | 19,99 | 724 / 957 | 2 134 | 110 / 922 | 14 696 | 0 | 0,0 % | 558 |
| vol-30 | BDS | 19,32 | 321 / 447 | 941 | 77 / 870 | 18 674 | 876 (1) | 3,4 % | 642 |

Ticks de jeu de mc-rs (moyenne, p99, max) : `vol-10` 6,9 / 35,8 / 159 ms, `vol-30` 15,2 / 88,2 / 425 ms. Les
bots de mc-rs ne partent plus d'un chunk qu'ils n'ont pas reçu (66 à 71 % des envois de `vol-30` avant ces
corrections). mc-rs livre 70 à 79 % des chunks de BDS, pour deux fois plus de CPU et de mémoire.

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

Le 5 décembre, comme PMMP (`Player::handleMovement`, `World::isInLoadedTerrain`), un mouvement qui menait
dans un chunk pas encore chargé a été refusé : le joueur était renvoyé à sa position (`MovePlayer`, mode reset)
et les entrées parties avant la correction ignorées (`forceMoveSync` de `NetworkSession::syncMovement`). Le 6,
ce refus a laissé place au comportement de BDS (section suivante). Les portails et les blocs traversés lisent
de l'air dans un chunk absent, comme `World::getBlockAt`, et la recherche de chemin des mobs tient un tel
chunk pour infranchissable.

### Plus de workers de génération

`world/chunk_workers.rs`. Mesuré dans les workers pendant `vol-1` : 150 à 200 ms par chunk, presque tout
dans le générateur (lumière, analyse du paquet et compression restent sous la milliseconde). Les workers
étaient plafonnés à 4, soit une vingtaine de chunks par seconde pour tout le serveur, et une demande attendait
en moyenne 3,3 s dans la file en `vol-10`. Leur nombre suit maintenant `async-workers: auto` de PMMP,
cœurs moins deux, sans plafond : 14 sur la machine de mesure.
`[world] generation_threads` dans `server.toml` le fixe à la main.

### Workers sur les cœurs économes de Windows

`scheduling.rs`, `main.rs`, `world/chunk_workers.rs`. Mesuré par `GetThreadTimes` contre le temps écoulé et
par un histogramme de `GetCurrentProcessorNumber` dans chaque worker : les 14 workers ne calculaient que 11 %
du temps, et tous tournaient sur les 4 cœurs économes (processeurs logiques 12 à 15 de l'i7-13620H). Lancé
sans fenêtre au premier plan, le serveur reçoit de Windows la qualité de service des tâches de fond
(« power throttling »), qui le cantonne à ces cœurs. C'était la cause des 540 à 880 ms par chunk : les
verrous des caches du générateur, l'allocateur, le canal des résultats et l'écriture LevelDB, mesurés un par
un, restaient sous quelques millisecondes.

Au démarrage, mc-rs se retire de ce régime (`SetProcessInformation(ProcessPowerThrottling)`, vitesse
d'exécution et résolution du minuteur). En `vol-30`, sans autre changement : 1 660 chunks livrés avant,
13 900 à 15 046 après. Les workers tournent ensuite sous la priorité normale
(`THREAD_PRIORITY_BELOW_NORMAL`), derrière la boucle principale et le réseau : à priorité normale, ils
prenaient tous les cœurs, les commandes répondaient en 2,1 s au p99 et les bots, qui tournent sur la même
machine, ne parcouraient plus que 497 blocs.

Les mesures plus haut, jusqu'à la section « Résultats du 6 décembre », ont été faites dans ce régime : les
chunks livrés par mc-rs y sont sous-estimés.

### Caches des density functions

`world/worldgen/density.rs`, `world/worldgen/noise_chunk.rs`. `flat_cache`, `cache_2d` et `cache_once`
étaient transparents : les bruits 2D du terrain (continents, érosion, crêtes, splines de hauteur) étaient
recalculés pour chacune des 49 hauteurs d'une colonne de coins. Ils gardent maintenant, par thread, la
dernière valeur calculée, comme `Cache2D` et `CacheOnce` de vanilla, et les coins comme la carte des biomes
sont parcourus colonne par colonne. Les blocs générés ne changent pas (même empreinte sur 16 chunks). Sur
64 chunks d'un seul thread : 103 ms par chunk avant, 89 ms après ; les coins passent de 18,6 à 10,4 ms par
chunk, les arbres (surfaces des chunks voisins) de 32 à 20 ms, l'ajustement du terrain aux structures de 13
à 7,7 ms.

### Générateur : recherche des biomes, coins et filons

`world/worldgen/climate.rs`, `noise_chunk.rs`, `ore_features.rs`, `bedrock_random.rs`. Une sonde par phase
(retirée depuis) a montré que la passe souterraine coûtait surtout la carte des biomes des chunks d'origine
voisins (`chunk_biomes`, 384 recherches dans la liste des biomes par chunk), les filons eux-mêmes 3 ms. Changé,
sans changer un bloc :

- la recherche dans l'arbre des biomes n'alloue plus de `Vec` par nœud : enfants triés sur la pile, par
  insertion, stable comme le `sort_by` d'avant (12 à 5,5 ms par chunk) ;
- les coins de densité calculés pour la surface d'un chunk voisin (arbres) sont repris par le terrain de ce
  chunk, qui les recalculait ; le terrain garde aussi ses surfaces pour les voisins ;
- la densité d'arbres d'un chunk d'origine est gardée pour ses neuf chunks (16 recherches de biome chacun) ;
- un filon sans tirage par bloc qui ne peut pas toucher le chunk passe ses tirages (`BedrockRandom::skip`) sans
  calculer sa forme, et les sphères d'un filon sont filtrées par colonne avant les hauteurs.

Les mêmes 64 chunks d'un seul thread (`time_chunk_generation`), les deux versions lancées en alternance, quatre
fois chacune, machine partagée avec d'autres agents : 73,7 à 95,6 ms par chunk avant (médiane 83,8),
56,0 à 63,9 après (médiane 57,4). Empreinte de 64 chunks de la graine du monde de Karim identique avant et
après (`generation_fingerprint`, test ignoré à relancer après toute optimisation du générateur), et tests
d'équivalence : `find_matches_sorted_search` (200 000 points), `column_search_matches_contains`,
`skip_matches_draws`.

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

### Mouvement vers un chunk pas encore chargé : accepté, comme BDS

`connection/movement.rs`, `connection/health.rs`, `connection/block_breaking.rs`, `connection/dimension.rs`,
`mob_water.rs`. Le refus du 5 décembre renvoyait le joueur à chaque entrée (vingt par seconde) tant que son
chunk n'était pas prêt : 11 087 corrections en `vol-30`, et autant de retours en arrière à l'écran. BDS
accepte ce mouvement (mesures ci-dessus) ; mc-rs l'accepte maintenant aussi.

Le refus protégeait la boucle principale : une lecture de bloc dans un chunk absent le génère sur place. Les
lectures qui suivent un mouvement ou qui reviennent à chaque tick lisent donc sans charger, et rendent de l'air
pour un chunk absent comme `World::getBlockAt` de PMMP : blocs traversés et portails (déjà le cas), chute et
suffocation (`block_at`), tête sous l'eau (`is_underwater`), passerelle de l'End, eau autour d'un mob
(`mob_water::is_water`). Le compteur de chunks chargés hors des workers (plus bas) a servi à les trouver : sans
`is_underwater`, la boucle générait 93 chunks en 60 s et tombait à 6,5 TPS.

On ne sait pas si le vrai client avance au-delà des chunks qu'il a reçus ; les bots le font.

### File des workers par distance au joueur

`world/chunk_workers.rs`, `world/chunk_cache.rs`, `connection/chunks.rs`. Les workers prenaient les demandes
dans l'ordre d'arrivée, tous joueurs et toutes dimensions confondus : le chunk où un joueur allait entrer
attendait derrière les chunks lointains des 29 autres. La file est maintenant à priorité, la distance au carré
entre le chunk et le joueur qui le demande, et à priorité égale dans l'ordre d'arrivée (le thread d'écriture
en dépend). Un chunk déjà confié est confié une seconde fois si le joueur s'en est rapproché ; la tâche en
double s'arrête au démarrage.

Une demande que personne n'a renouvelée depuis 2 s est abandonnée si aucun worker ne l'a commencée : la file
d'un joueur redemande à chaque envoi les chunks qu'elle attend, et un joueur parti plus loin ne redemande plus
les anciens. PMMP rejette de même la population d'un chunk qui n'a plus de chargeur
(`World::unregisterChunkLoader`). Mesuré seul, avant la tolérance du mouvement : en `vol-10`, la part des
envois hors chunks reçus passe de 39,1 à 28,2 % et les corrections de 3 414 à 2 045 ; en `vol-30`,
rien ne change (59 %), la génération ne suit pas trente joueurs.

### Déchargement des chunks

`world/chunk_cache.rs` (`unload_unused`), `main.rs` (`chunks_in_use`). Aucun chunk ne quittait la mémoire. Une
fois par seconde, comme `World::unloadChunks` de PMMP, un chunk que plus rien n'utilise entre dans la file de
déchargement, et il est déchargé au bout de 30 s, 96 au plus par passe et par dimension. Sont utilisés les
chunks à la distance de vue + 2 d'un joueur de la dimension (la marge au-delà de laquelle `order_chunks` les
oublie), les 3 × 3 chunks du point d'apparition (`World::isSpawnChunk`), ceux qui portent une entité qui ne
part pas avec son chunk (projectiles autres que les flèches, TNT amorcée, blocs qui tombent), avec leurs
voisins, et les voisins de chaque mob des chunks gardés, dont la physique lit les blocs autour de lui.

Deux conditions propres à mc-rs, pour ne rien perdre. Un chunk modifié attend que sa sauvegarde soit écrite
dans la LevelDB : chaque sauvegarde porte un numéro, que le thread d'écriture publie une fois l'écriture
faite. Relu trop tôt depuis la LevelDB, le chunk reviendrait sans ses modifications. Et la passe
attend que les mises à jour de lumière en file soient faites, parce qu'elles lisent les chunks voisins. Sans
LevelDB, rien n'est déchargé.

Entités déchargées avec leur chunk (`entity_storage::unload_chunks`) : mobs, objets au sol, peintures, orbes
d'XP et flèches sont écrits au format de la sauvegarde des entités ([`07-ENTITY-SYSTEM.md`](07-ENTITY-SYSTEM.md)), retirés du monde
et cachés aux joueurs, comme BDS qui garde tous les acteurs d'un chunk déchargé. Le chunk n'est pas relu
avant la fin de cette écriture, et ses entités reviennent avec lui. Test :
`unloaded_chunk_takes_its_entities_to_disk`. En 60 s de mesure, 223 chunks déchargés en `vol-10`, 97 à 109 en `vol-30` ; la phase `chunk_unload` coûte
0,02 ms par tick serveur.

### Chunks chargés hors des workers, comptés

`world/chunk_cache.rs`, `timings.rs`. Chaque chunk chargé ou généré sur place par un cache qui a des workers
(donc depuis la boucle principale) est compté, et `/timings` donne le total de la fenêtre avec le nombre de
chunks déchargés. Une ligne de débogage nomme le chunk.

### Point d'apparition cherché hors de la boucle

`world/default_spawn.rs`, `main.rs` (`accept_peers`). Sans `/setworldspawn`, `Connection::new` cherchait le point
d'apparition à chaque connexion, sur la boucle principale : un sol au-dessus de la mer, en partant de l'origine
par carrés de 8 blocs jusqu'à 128, chunks chargés ou générés sur place, le cache tenu tout du long. Quand
l'origine est dans l'océan, ce sont 289 chunks : 14,5 s de boucle bloquée à la première connexion du vrai
client le 6 décembre, 0,9 s pour la suivante une fois les chunks déchargés (relus dans la LevelDB). La recherche
se fait maintenant une fois par lancement, sur son thread, dès le démarrage : les chunks de chaque carré et des
deux suivants sont demandés aux workers en priorité 0, puis lus sous un seul verrou, tous en mémoire. L'ordre des
points ne change pas, le point trouvé non plus. Un pair arrivé avant la fin attend dans la file de `raknet`, ses paquets dans son
canal. Les chunks autour de ce point sont gardés comme ceux d'un `/setworldspawn`.

Mesure sur la graine du 6 décembre (monde neuf, origine dans l'océan, point trouvé en (-127,5 ; 69 ; 128,5)) :
recherche de 6,6 à 9,5 s sur les workers selon la charge de la machine, aucun gel de la boucle, réponse à
`RequestNetworkSettings` en 4 à 33 ms (14 497 ms avant). Tests : `world::default_spawn`.

### Mobs hors de la zone simulée

`mob_entities.rs` (`neighbour_chunks_loaded`), `ai/sensor.rs`. Un mob du dernier anneau de chunks gardés lisait
parfois un chunk absent, chargé alors sur la boucle principale (70 à 210 ms, trois fois en `vol-30`). Un mob dont
les 3 × 3 chunks voisins ne sont pas tous en mémoire ne fait plus rien pendant le tick, comme une entité au-delà
de la distance de simulation de BDS ; sa physique, son IA et la téléportation de l'enderman (16 blocs au plus)
ne lisent pas plus loin. La ligne de vue d'un mob vers un joueur s'arrête sur un chunk absent. Un cache sans
workers (outils, tests) charge toujours sur place (`ChunkCache::readable`).

Une passe `vol-30` de chaque version, le 6 décembre, machine chargée par d'autres compilations : avant, 2 chunks
chargés hors des workers, phase `mobs` au plus 377 ms, tick de jeu au plus 382 ms ; après, aucun chunk chargé
hors des workers, `mobs` au plus 23 ms, tick au plus 60 ms. Test : `mob_without_loaded_neighbours_waits_without_loading`.

### Varech posé sur l'ancien fond de l'océan

`world/worldgen/decoration.rs`, `world/worldgen/noise_chunk.rs`. Sur 4 096 chunks générés autour du point
d'apparition avec la graine du banc, 7 varechs sur 7 707 n'avaient pas de support. La décoration aquatique
posait le varech, les herbes marines et le corail sur la surface de la densité, calculée avant les canyons et
les grottes, qui creusent parfois le fond de l'océan et s'y remplissent d'eau. Le varech flottait et se
cassait, colonne entière, au premier changement voisin, ce qui explique selon toute vraisemblance les 104
objets `minecraft:kelp` lâchés en 22 s le 5 décembre (journaux de cette passe non conservés). La décoration descend maintenant à travers l'eau jusqu'au fond réel, comme la carte de
hauteur `OCEAN_FLOOR` de vanilla. Le masque de l'eau qu'un bloc posé ensuite peut garder est pris après les
carvers, sans quoi ce varech restait sans eau. Test : `kelp_rests_on_the_carved_ocean_floor`.

Le gel de 2,3 s dans `block_effects` qui suivait ces cassures n'est pas revenu en six passes ; s'il venait d'une
génération sur place, le compteur ci-dessus la montrerait.

## Chargement des chunks vu du client, contre BDS (10 et 12 décembre)

`bds-capture genbench` ([`scripts/dev/bds_capture/README.md`](../scripts/dev/bds_capture/README.md)) fait passer
le même bot, connecté en NetherNet, sur mc-rs puis sur BDS 1.26.70.3 : monde neuf de graine
6729646923917737240, distance de vue 16 (797 chunks), génération côté client coupée sur BDS. Un chunk compte
quand son terrain est arrivé chez le bot. Le chrono part avant la connexion : les 4,4 à 5,5 s que le bot met à
entrer en jeu (authentification Xbox surtout ; le transport NetherNet de mc-rs répond en 40 ms) comptent pour
les deux serveurs et font l'essentiel de l'écart d'un passage à l'autre.

| Épreuve | mc-rs, 10 décembre | mc-rs, 12 décembre | BDS |
|---|---|---|---|
| Arrivée : vue complète après la connexion | 21,6 s | 8,2 à 10,2 s | 6,7 à 9,5 s |
| Vol en sprint, 30 s à 21,7 blocs/s : vue chargée en moyenne (minimum) | 98 % (91 %) | 99 % (96 %) | 100 % (98 %) |
| Téléportation en (20 000, y, 20 000) : 50, 90 et 100 % de la vue | 7,6, 14,0 et 15,8 s | 2,1 à 3,5, 3,6 à 6,8 et 3,9 à 6,8 s | 5,1 à 6,7, 7,2 à 9,1 et 8,1 à 10,0 s |

Les chiffres du 12 décembre viennent de trois passages du binaire final, dont un dans la même passe que BDS
(10,2 s contre 9,0 s, machine chargée par un autre banc), et de deux passages avec BDS juste avant la zone
d'apparition (8,8 et 10,2 s contre 6,7 et 8,6 s). Après son entrée en jeu, le bot a toute sa vue en 3,8 à 4,7 s
sur mc-rs, en 1,9 à 3,6 s sur BDS.

### Changements du 12 décembre

Limites d'envoi (`connection/`). Un joueur avait au plus 16 chunks demandés aux workers et en recevait 4 par
tick de jeu, soit 80 par seconde : les workers attendaient les demandes et la vue se remplissait à 50 chunks
par seconde. Avec 64 demandes d'avance (`MAX_CHUNK_REQUESTS_AHEAD`) et 16 envois par tick (`CHUNKS_PER_TICK`),
l'arrivée est passée de 20,8 à 11,3 s et la téléportation de 14,4 à 6,0 s ; la génération est devenue la
limite.

Caches du générateur `noise` (`worldgen/fifo_cache.rs`). Les donjons et les lacs d'un chunk lisent le terrain
de ses voisins. Le cache des donjons se vidait d'un coup à 256 entrées et celui des terrains avant features
n'en gardait que 64 : pour les 797 chunks d'une arrivée, le terrain était calculé 2 017 fois sur un thread,
2 400 fois sur 14. Un cache commun garde maintenant les entrées les plus récentes (terrains 256, cases des
donjons 1 024 rangées sur 2 bits, plans de donjons et lacs 1 024), et un worker qui a besoin d'un terrain qu'un
autre calcule l'attend, puis le lit dans le cache. Le test ignoré `noise_generation_throughput`
(`chunk_cache.rs`) génère ces 797 chunks sans réseau. Sur 14 threads, il passe de 75-95 à 145-185 chunks/s ; sur un
seul, de 36-40 à 22-29 s (passages successifs sur une machine qui servait aussi à d'autres bancs). Son empreinte des chunks produits, 9b786c0ba28c3e97, est la même qu'avant ces changements,
sur 1 comme sur 14 threads.

Zone d'apparition d'un monde neuf (`Worlds::prepare_spawn_region`). Comme PMMP
(`WorldManager::generateWorld`, `ChunkSelector`, porté dans `world/chunk_selector.rs`), mc-rs génère au
démarrage les chunks à moins de 8 chunks du point d'apparition, 224 ici, en 3,8 s. Le bot reçoit 298 chunks la
première seconde, contre 108 sans elle. BDS a lui aussi du terrain prêt : 379 chunks sa première seconde.

`vol-30` (30 bots en vol, `bds-capture load`), binaire de `main` puis binaire final, même machine, l'un après
l'autre :

| Binaire | TPS | CPU moyen / pire s (%) | Mémoire fin (Mio) | Commande moy. / p99 (ms) | Chunks reçus | Envois hors chunks reçus |
|---|---|---|---|---|---|---|
| `main` | 20,00 | 757 / 1 052 | 1 327 | 43,3 / 89,4 | 7 949 | 25,5 % |
| final | 20,00 | 566 / 1 051 | 2 847 | 29,1 / 58,9 | 17 692 | 0,0 % |

La mémoire suit le nombre de chunks livrés (BDS : 941 Mio pour 18 674 chunks le 6 décembre). mimalloc comme
allocateur ajoutait 8 % au débit de génération, et 900 Mio de plus en `vol-30` : écarté.

### Coût du générateur `noise` (13 décembre)

Mesure : le test ignoré `noise_generation_throughput` sur un thread, lancé épinglé sur un cœur performant
(`start /b /wait /high /affinity 0x10`). Sans épinglage, Windows promène le thread entre cœurs performants et
économes, et le même binaire passe de 14 à 28 s d'une passe à l'autre. `main` et la branche passent en
alternance ; meilleure de trois passes, `main` génère les 797 chunks en 21,9 s (27,5 ms par chunk), la branche
en 13,6 s (17,1 ms). L'empreinte 9b786c0ba28c3e97 ne change pas, et `generation_fingerprint` (autre graine,
64 chunks) donne la même empreinte pour chaque chunk.

Des chronomètres temporaires par phase donnaient au départ, sur un thread : terrain avant features 17,2 ms
(remplissage et aquifères 6,3, densité au bloc 3,4, biome de surface 1,8, carvers 1,8, règles de surface 1,5),
passe souterraine 5,0 (dont 2,1 pour la recherche du biome des chunks voisins), arbres 4,8 (dont 4,2 pour les
coins des chunks voisins, calculés une seule fois puis repris par leur terrain), deep dark 2,4. Changements, avec
la phase qu'ils touchent (machine chargée par une autre conversation pour une partie des passes) :

- `aquifer.rs` : chaque bloc vide lisait douze sources dans une `HashMap`. Les cellules du chunk sont dans un
  tableau, les autres restent dans la `HashMap`. Remplissage de 6,3 à 2,6-2,9 ms.
- `noise_chunk.rs::density_values` : sous `dry`, la densité exacte n'est plus calculée dans une cellule dont la
  borne basse est positive (de la pierre, quel que soit l'aquifère). De 3,4 à 1,6 ms. Le test
  `cell_bounds_keep_density_sign` vérifie aussi que les vides gardent leur valeur exacte.
- `climate.rs::find` : la recherche part de la distance à la feuille trouvée au dernier appel du thread
  (`lastResult` de vanilla) et n'écarte que les sous-arbres strictement plus loin, ce qui garde le même biome
  à égalité. Biomes 3D de 2,1 à 0,7 ms, biome de surface de 1,8 à 0,6.
- `density.rs` : une fonction nommée sans nœud `interpolated` passe par un `cache_once`. `sloped_cheese` (entrée
  du `range_choice` puis sa branche) et `entrances` (les deux branches) étaient calculés deux fois par coin.
  Premier nœud `interpolated` (relief et grottes) de 4,2 à 3,0 ms. Le `min` et le `max` sautent aussi leur second
  argument comme vanilla, avec la borne des bruits (2 par octave, `edgeValue(2.0)`) ; sans gain mesurable,
  `5 · entrances` pouvant descendre vers -20.
- `ore_features.rs` et `carver.rs` : les positions et les filons d'une règle de la passe souterraine, et les
  segments des grottes en tunnels, ne dépendent que du chunk d'origine. Chacun des chunks voisins les retirait
  (25 chunks d'origine par chunk pour les filons, 17 × 17 pour les grottes) ; ils sont gardés par chunk
  d'origine. Les segments ont fait passer la meilleure passe de 14,7 à 13,6 s.
- Plus petits, sous le bruit de mesure un par un : surface préliminaire partagée entre chunks voisins
  (`dry_above` en lisait 225 cases par chunk, dont 16 propres), `twist` de MT19937 sans modulo, cases des donjons
  classées par une table calculée une fois pour toute la palette.

`bds-capture genbench`, binaires de `main` et de la branche en alternance (mc-rs seul), puis une passe complète
avec BDS : après l'entrée en jeu du bot, la vue est complète en 3,0 et 3,1 s avec la branche, 4,0 et 4,1 s avec
`main`, 4,7 s pour BDS dans la passe complète (1,9 à 3,6 s le 12 décembre). Vue complète depuis la connexion :
7,7 à 8,7 s, contre 8,8 et 9,4 s. Téléportation : 4,2 et 4,4 s avec la branche, 3,9 et 5,9 s avec `main` ; la
passe complète a donné 9,2 s à mc-rs et 8,1 s à BDS, cause non relevée (premier passage après le build).

Sur 14 threads, chaque phase coûte environ 2,3 fois plus par chunk que sur un seul (fréquence en charge,
deux threads par cœur performant et quatre cœurs économes sur ce processeur portable), et 13 % du temps des
workers passe à attendre le terrain d'un voisin calculé par un autre. Débit mesuré au repos avant les deux
derniers changements : 265 chunks/s, 5,2 fois un thread ; non remesuré depuis, la machine servant à une autre
conversation.

### Sous-chunks à la demande (17 décembre)

mc-rs envoie désormais ses chunks comme BDS : chaque colonne sans ses sous-chunks, que le client demande
(`[world] sub_chunk_requests`, [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](44-MOUVEMENT-ET-SOUS-CHUNKS.md)). Sur trois passages
de `genbench` de chaque mode, la vue complète arrive en 4,8 à 5,3 s (colonnes entières : 5,0 à 7,5 s), la
téléportation se charge en 3,5 à 4,8 s (colonnes entières : 3,4 à 4,3 s), le vol reste à 99 % : pas de perte, dans le bruit de mesure.

## Vol à 30 bots du 19 décembre, vue des colonnes

Jusqu'au 19 décembre, aucun bot de `bds-capture load` ne recevait de chunk de mc-rs : le bot ignorait le `Respawn`
« prêt » (état 1) de la connexion et restait à la hauteur annoncée (y = 32 769), d'où mc-rs écarte les entrées tant
que le joueur n'a pas pris le point trouvé. Il prend maintenant ce point, comme le client. BDS 1.26.70.3 ne répond
plus en RakNet, et ce banc ne s'y connecte pas encore en NetherNet : les lignes ci-dessous sont celles de mc-rs
seul, `vol-30`, distance de vue 8, une minute par passe, machine sans autre charge.

| Binaire | TPS | CPU moyen / pire s (%) | Mémoire fin (Mio) | Commande moy. / p99 (ms) | Chunks reçus |
|---|---|---|---|---|---|
| `main` (colonne gardée jusqu'à r + 2) | 18,68 | 408 / 970 | 3 549 | 57 / 159 | 19 873 |
| `main`, seconde passe | 18,07 | 417 / 923 | 3 732 | 70 / 741 | 20 096 |
| carré de BDS, oubli sans marge | 17,31 | 435 / 1 007 | 3 944 | 109 / 1 478 | 25 349 |
| carré de BDS, seconde passe | 15,51 | 416 / 987 | 3 638 | 145 / 2 047 | 23 948 |
| cercle, oubli sans marge (retenu) | 18,92 | 408 / 845 | 3 133 | 58 / 270 | 23 684 |
| cercle, seconde passe | 17,95 | 414 / 965 | 3 759 | 84 / 520 | 25 348 |

Le carré que BDS envoie compte 289 colonnes à distance 8, le cercle 201 : il coûte 1,6 à 2,4 TPS à trente bots, passe contre passe.
mc-rs garde le cercle, qui suffit à combler les trous ([`38-PARITE-BDS.md`](38-PARITE-BDS.md), « Trous dans le
terrain »).

## À reprendre

Le coût du générateur. Un chunk `noise` coûte 17 ms sur un thread (section « Coût du générateur `noise` »).
Restent environ : coins de densité 3 ms (relief et grottes), remplissage et aquifères 2,6, passe souterraine 2,5
(biomes 3D des voisins 1,0, filons 1,4), deep dark 1,6, carvers 1,5, structures des chunks voisins 1,3, règles
de surface 1,2 (230 000 évaluations de règles par chunk, la pierre profonde surtout). Sur 14 threads, 13 % du
temps se passe à attendre le terrain d'un voisin.

Mobs. `update_route` et `in_water` sont traités par l'agent mobs (fusion du 6 décembre, 69f2800) : chaque bloc
et colonne lu une fois par recherche A\*, une recherche ratée identique relancée seulement après 20 ticks, et
`in_water` comme `sky_exposed` ne chargent plus de chunk. Sa mesure `mobs-200`, sur machine chargée : phase
`mobs` de 7,1 à 0,74 ms par appel, tick de jeu moyen de 36,6 à 4,2 ms, p99 de 92 à 21 ms, CPU de 24 à 7 %.
Remesuré ici, autre agent en cours sur la machine : 0,645 ms par appel, tick moyen 3,7 ms, p99 16,3 ms, max
25 ms, CPU 6 % (pire seconde 12 %).

Restent aussi :

- Le chargement des chunks d'un joueur (section « Chargement des chunks vu du client, contre BDS ») : après
  l'entrée en jeu, mc-rs remplit la vue en 3,0 à 3,1 s, BDS en 1,9 à 4,7 s selon les passes. Remesurer avec
  `bds-capture genbench` après chaque changement du générateur, et le débit sur 14 threads machine au repos.
- Deux chunks chargés hors des workers dans une passe `vol-30` sur trois, cause non relevée : la passe
  suivante, avec capture de la pile d'appel, n'en a eu aucun.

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
