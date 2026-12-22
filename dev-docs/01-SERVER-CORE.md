# 01, cœur du serveur

## PocketMine : comment ça marche

### Point d'entrée

`PocketMine.php` vérifie les dépendances, crée `Server` et appelle `tickProcessor()`.

### Boucle principale (20 TPS)

```
while running:
    tick()
    sleep_until(next_tick)  // auto-correctif
```

Chaque tick (50 ms) exécute dans l'ordre :

1. Scheduler tick : exécuter les tâches planifiées
2. Async pool collect : récupérer les résultats des tâches asynchrones
3. World tick : tous les mondes chargés font un tick
4. Network tick : traiter les paquets de toutes les interfaces réseau
5. Opérations par seconde (1x toutes les 20 ticks) :
   - Mise à jour barre de titre
   - Régénération infos Query
   - Rotation stats bande passante
6. Vérification mémoire
7. Entrée console : traiter les commandes console
8. Calcul TPS/performance

### Constantes clés

| Constante | Valeur | Description |
|---|---|---|
| `TARGET_TICKS_PER_SECOND` | 20 | 50 ms par tick |
| `TPS_OVERLOAD_WARNING` | 12 | Seuil d'alerte surcharge |

### Initialisation du serveur (ordre)

1. Charger config (`pocketmine.yml`, `server.properties`)
2. Initialiser MemoryManager
3. Initialiser AsyncPool (workers threads)
4. Initialiser CommandMap
5. Initialiser CraftingManager (recettes)
6. Initialiser ResourcePackManager
7. Initialiser PluginManager, charger les plugins (phase STARTUP)
8. Initialiser WorldManager, charger les mondes
9. Activer plugins (phase POSTWORLD)
10. Initialiser interfaces réseau (RakLib, Query, UPnP)
11. Démarrer console input handler
12. Entrer dans `tickProcessor()`

## Dans mc-rs

### Boucle principale

`main()` ouvre le journal et la console, puis lance `Server` (`crates/mc-rs-server/src/server.rs`), qui garde tout
l'état du serveur. `Server::run` est une boucle `tokio::select!` :

- `raknet.recv_and_process()` : un datagramme reçu, décodé puis traité tout de suite (phase `network_receive`) ;
- `tick_clock.tick()` : un tick serveur ;
- `console_rx.recv()` : une ligne de la console ;
- une connexion NetherNet établie, ou une commande RCON.

Chaque étape est une méthode de `Server`, rangée dans `server/` : `startup.rs` (chargement du monde, réseau, panneau
web), `tick.rs` (les étapes d'un tick, dans l'ordre, avec leur phase de mesure), `status.rs`, `world_step.rs`,
`mob_step.rs`, `entity_step.rs`, `persistence.rs` (sauvegardes, déchargement des chunks) et `peer_events.rs` (paquets
reçus, arrivées et départs). Une étape nouvelle s'ajoute dans `tick.rs`, son corps dans le fichier de son domaine.

Le serveur fait 100 ticks par seconde (`[server] tick_rate = 10`, en millisecondes) et un tick de jeu tous les cinq
(`tick_clock::SERVER_TICKS_PER_GAME_TICK`), soit 20 ticks de jeu par seconde comme PMMP. La physique des mobs, des
items et des flèches est réglée sur les 100 ticks serveur ; tout ce qui suit le rythme de PMMP (heure, blocs, faim,
apparitions, lumière, mouvements envoyés) tourne au tick de jeu. Un seul compteur, `server_tick`, décide du tick de
jeu pour tout le serveur.

### Cadence (`tick_clock.rs`)

Port de PMMP `Server::tickProcessor` : l'échéance avance d'une période par tick, un tick en retard est rattrapé au
tour suivant et un retard de plus d'une seconde est abandonné (compté dans `skipped_server_ticks`). Un thread
`tick-clock` dort jusqu'à l'échéance avec `std::thread::sleep` (minuteur haute résolution de Windows depuis Rust
1.75), compte les ticks dus et réveille la boucle par un `Notify` ; la boucle en exécute un par passage.

Avant le 2026-12-04, la boucle attendait `tokio::time::interval(10 ms)` en `MissedTickBehavior::Skip`. Sous
Windows, le minuteur de tokio ne se réveille qu'à la résolution du système (15,6 ms) : environ un tick sur trois
tombait sans qu'aucun tick soit lent. Mesuré au repos : 64 ticks serveur par seconde, soit 12,8 ticks de jeu (14,8
relevés avec des joueurs, 64 à 79 ticks serveur par l'agent de la redstone). Autre défaut corrigé au même moment :
chaque connexion avait son propre compteur de tick de jeu (`game_tick_accum`), et le tick des blocs partait une fois
par connexion, donc deux fois plus vite avec deux joueurs.

### Phases et mesure (`timings.rs`)

Chaque phase du tick est mesurée par un garde (`timings::phase("blocks")`) qui ajoute sa durée au cumul de la phase
à sa destruction. Phases : `network_receive`, `webui`, `raknet`, `world_time`, `players`, `blocks`,
`block_effects`, `containers`, `plugins`, `spawning`, `chunk_send`, `items`, `xp_orbs`, `entity_interact`, `mobs`,
`entity_moves`, `mob_sounds_bosses`, `visibility`, `autosave`, `player_packets`, `player_presence`,
`projectiles`.

- TPS : ticks de jeu par seconde sur la dernière seconde et sur la dernière minute, calculés sur les intervalles
  entre ticks (compter les ticks d'une fenêtre fixe donne 19 ou 21 selon la phase) ; charge : part du temps passée
  à travailler (PMMP `getTickUsage`).
- `/status` : durée de fonctionnement, TPS et charge courants et moyens, avec les couleurs de PMMP (rouge sous 12,
  orange sous 17, vert sinon).
- `/timings` ou `/timings report` : phases triées par temps total (part du temps, durée moyenne et maximale, nombre
  d'appels) ; `/timings reset` remet les cumuls à zéro.
- Webui : le tableau de bord et `/api/health` donnent le TPS de jeu, avec les mêmes seuils.

### Mesure de la génération en jeu (`gen_bench/`, `/genbench`)

Commande propre à mc-rs, réservée aux opérateurs, pour mesurer la génération pendant qu'on explore (et la filmer) :

- `/genbench start [secondes] [vitesse_de_vol]` : compte à rebours de 3 s en titre, puis le chrono part. Sans
  durée, la mesure dure jusqu'à `/genbench stop`. La vitesse de vol multiplie celle du jeu (`fly_speed` de
  UpdateAbilities, 0,05 par défaut) jusqu'à la fin de la mesure, ×50 au plus ; `Connection::abilities`
  l'applique à chaque envoi des capacités.
- Pendant la mesure, la barre d'action, mise à jour toutes les 0,1 s, affiche le chrono, les chunks envoyés dans
  le disque de vue et leur part, les chunks reçus par seconde (fenêtre d'une seconde), les chunks générés et leur
  débit, le temps moyen de génération d'un chunk (lumière comprise, `chunk_cache::generation_totals`), la file des
  workers, la distance et la vitesse.
- `/genbench stop` arrête la mesure (pendant le compte à rebours, l'annule), `/genbench status` donne son état,
  `/genbench list` les dix derniers rapports.
- À l'arrêt, `run/genbench/genbench-<date>.json` garde le contexte, le résumé et un relevé toutes les 0,1 s, le
  même que celui affiché : de quoi refaire l'affichage au montage d'une vidéo. Une page `.html` de courbes est
  écrite à côté.

Une seule mesure tourne à la fois. Les chunks générés comptent tous les joueurs et toutes les dimensions : le
joueur mesuré doit être seul pour un chiffre propre.

### Mouvements des entités (`entity_moves.rs`)

Les mobs, les items et les flèches bougent à chaque tick serveur, mais leur position ne part qu'une fois par tick de
jeu, comme PMMP (`Entity::updateMovement`, appelé au tick de l'entité) : `PendingMoves` garde le dernier mouvement de
chaque entité, et la boucle envoie le lot au tick de jeu, filtré sur les entités encore vivantes, à chaque joueur qui
voit l'entité. Les paquets d'apparition, de mouvement et de vitesse ne sont compressés que s'il faut les envoyer.

### Présence des joueurs (`player/presence.rs`)

Port de PMMP `NetworkSession::syncPlayerList`, `onPlayerAdded`, `onPlayerRemoved`, `Player::spawnTo` et
`Human::sendSpawnPacket` :

- à l'arrivée, le joueur reçoit la liste des joueurs en jeu et les autres reçoivent son entrée ;
- chaque connexion garde l'ensemble des joueurs dont elle a reçu l'entité (`seen_players`). À chaque tick de jeu,
  `sync()` envoie AddPlayer, SetActorData, l'objet en main et l'armure des joueurs qu'elle doit voir (en jeu, vivant,
  pas spectateur, même dimension) et RemoveActor pour les autres. Mort, réapparition, passage en spectateur et
  changement de dimension passent par là ;
- au départ (notification RakNet, fin de session, expulsion), RemoveActor et le retrait de la liste partent tout de
  suite, et les mobs oublient le joueur (`Memory::forget_player`).

Vérifié avec trois bots (`bds-capture scenario`) : le deuxième et le troisième arrivant reçoivent la liste et les
entités des joueurs présents, les présents voient les arrivées, et un départ est vu des autres dans la seconde. Le
même scénario sur BDS 1.26.66.1 donne la même suite (liste, puis entités ; au départ, RemoveActor et retrait de la
liste dans la même milliseconde). Différences restantes avec BDS : BDS envoie au nouvel arrivant une seule liste avec
tous les joueurs, lui compris, met `GameType` 5 (mode par défaut) dans AddPlayer et n'envoie ni SetActorData ni
MobEquipment après AddPlayer pour une main vide ; mc-rs suit PMMP sur ces trois points.

L'entité d'un joueur parti restait une dizaine de secondes chez les autres quand le client fermait sans
notification : la session RakNet n'expire qu'au bout de 10 s (`SESSION_TIMEOUT_SECS`). Le bot de `bds-capture`
était dans ce cas (go-raknet n'envoie la notification qu'une seconde après `Close`, le processus se terminait
avant) ; il attend maintenant cette seconde.

### Chunks hors de la boucle (`world/chunk_workers.rs`)

Un chunk absent est confié aux workers (cœurs moins deux, au moins un), qui le lisent dans la LevelDB ou le
génèrent, calculent sa lumière (`world/light.rs`) et compressent son paquet sans tenir le verrou du cache, puis
l'insèrent. Voir `dev-docs/06-BLOCK-SYSTEM.md` pour la lumière.

### Mesures

Bot `mc-rs-sim` (marche au hasard), 45 mobs invoqués de nuit autour du point d'apparition, 40 s par série, build
release avec le moteur d'éclairage, Windows (2026-12-04). Les entités sont comptées par `/status` à la fin de la
série.

| Bots | TPS de jeu (min, moyenne, max) | Chunks, entités | Phase `mobs` | Phase `blocks` | Phase `entity_moves` |
|---|---|---|---|---|---|
| 1 | 20,0, 20,0, 20,0 | 186, 46 | 14,1 % du temps, 1,41 ms par tick | 0,4 % | 0,2 % |
| 5 | 19,9, 20,0, 20,1 | 394, 45 | 27,8 %, 2,78 ms | 0,7 % | 0,3 % |
| 10 | 16,8, 20,0, 25,3 | 466, 51 | 20,8 %, 2,08 ms | 1,1 % | 0,8 % |

Une première série à dix bots a eu un arrêt d'environ 1,2 s (123 ticks serveur abandonnés, TPS minimal 7,4) qu'aucune
phase mesurée n'explique (la plus longue a duré 91 ms) ; il ne s'est pas reproduit dans la série suivante, celle du
tableau. Les pointes au-dessus de 20 suivent un rattrapage de ticks en retard.

Au repos, le serveur tient 20 ticks de jeu par seconde pour 2 % d'un cœur (0,45 s de processeur en 20 s). Sur la
version précédente, sans la lumière, les mêmes séries donnaient 20,0 de moyenne à 1, 5 et 10 bots.

La phase `mobs` est la plus chère : l'IA et la physique de chaque mob tournent à chaque tick serveur (100 par
seconde) alors que PMMP fait tout au tick de jeu. Ses minuteurs sont comptés en ticks serveur ; les passer au tick
de jeu est un chantier de l'IA des mobs (`dev-docs/18-MOB-AI.md`).

### Config : `server.toml`

Le serveur lit `server.toml` dans son dossier courant et y écrit tout le reste (`worlds/`, `logs/`,
`server-state.json`, `webui.db`), comme le dossier de données de PMMP (`--data`). En
développement, ce dossier est `run/`, ignoré par git ; son `server.toml` lit le contenu du dépôt avec
`[resource_pack] directory = "../resource_packs"` et `[menu_forge] directory = "../menu_forge/export"`.

```toml
[server]
motd = "MC-RS Server"
port = 19132
max_players = 20
online_mode = true  # Xbox Live auth
default_permission_level = "member"  # ou "operator" (default-player-permission-level de BDS)

[world]
name = "world"
generator = "flat"
seed = 0
generation_threads = 0  # threads de génération des chunks, 0 = automatique
behavior_packs = []  # packs de comportement du monde : leurs spawn_rules/*.json remplacent celles du jeu

[gameplay]
gamemode = "survival"
difficulty = "normal"
allow_cheats = true  # allow-cheats de BDS : sans triches, seules les commandes NotCheat restent
pvp = true

[logging]
level = "info"
file = "server.log"
```
