# 01 – État des lieux des plugins dans mc-rs

Relevé du 18/12/2026, sur `main`.

## Briques en place

### Plugins Lua

Retirés par décision de Karim le 18/12/2026, au profit de WASM ([`02-LANGAGES.md`](02-LANGAGES.md)). Relevé
de ce qui existait avant le retrait :

Moteur : `crates/mc-rs-server/src/plugin.rs` (1 956 lignes) et `plugin_events.rs` (523 lignes), Lua 5.4 par
la crate `mlua`. Documentation pour les auteurs : [`plugins/README.md`](../../plugins/README.md).

- Un plugin est un dossier de `plugins/` avec un `plugin.yml` au format de PocketMine-MP (`name`, `version`,
  `main`, `depend`, `softdepend`, `loadbefore`, `commands`, `permissions`, `load`) et un script Lua.
- Cycle de vie : `on_load`, `on_enable`, `on_disable`, dans l'ordre des dépendances.
- Fonctions offertes : `register_command`, `run_command`, `broadcast`, `log`, `warn`, `error_log`,
  `schedule_after`, `register_event`, configuration (`save_default_config`, `load_config`) et dossier de
  données.
- Sept événements, nommés comme chez PocketMine-MP : `PlayerJoin`, `PlayerQuit`, `PlayerChat`, `BlockBreak`,
  `BlockPlace`, `PlayerDeath`, `PlayerRespawn`. Certains champs sont modifiables, certains événements
  annulables.
- Isolation : `os`, `io`, `debug`, `loadfile` et `dofile` sont retirés. Il n'y a ni limite de mémoire ni
  limite d'instructions : une boucle sans fin dans un plugin bloque le serveur.
- Trois exemples : `example-lua`, `event-guard`, `test-zones`.

Ce que l'API ne donne pas : lire ou changer un bloc sans passer par une commande, toucher une entité, un
inventaire ou un objet, envoyer un paquet, enregistrer du contenu, garder des données sur un joueur ou un
bloc.

### Packs servis par le serveur

[`16-RESOURCE-PACK-PIPELINE.md`](../16-RESOURCE-PACK-PIPELINE.md) : les dossiers de `resource_packs/` sont
zippés et envoyés au client à la connexion (`ResourcePacksInfo`, `ResourcePackStack`, envoi par morceaux).
Le pack `mcrs_ui` change l'interface des formulaires.

### Menu Forge

[`32-MENU-FORGE.md`](../32-MENU-FORGE.md) : menus en coffre et formulaires dessinés dans un studio, exportés
en pack JSON UI et exécutés par un moteur du serveur. C'est la première brique « interface » de la
plateforme.

### Données du jeu lues dans le format de Bedrock

mc-rs lit déjà plusieurs fichiers du pack vanilla de BDS dans leur format d'add-on : règles de génération
(`feature_rules`, `features`), tables de butin, échanges des villageois, blocs data-driven envoyés dans la
liste `Block Properties` de StartGame. Le lecteur d'add-ons du document 06 partira de ce code.

## Promesses de l'ancienne fiche 11

[`11-PLUGIN-SYSTEM.md`](../11-PLUGIN-SYSTEM.md) décrit le système de PocketMine-MP, puis propose un
« équivalent Rust » : crates `mc-rs-plugin-api` et `mc-rs-plugin-lua`, chargeur WASM par `wasmtime`,
`PluginManager` à deux chargeurs. Rien de cela n'a été écrit : il n'y a ni crate de plugins, ni dépendance
`wasmtime`, ni chargeur WASM. Seul Lua existe, dans `mc-rs-server`. Le document 02 explique d'où venait ce
choix.

## Obstacles repérés dans le code

### Paquets de définitions repris tels quels de BDS

Pour la parité, plusieurs paquets de pure donnée sont envoyés octet pour octet comme BDS les envoie
(`crates/mc-rs-server/src/bds_packets.rs`, `data/bds_packets/`) :

| Paquet | Contenu | Conséquence pour les plugins |
|---|---|---|
| `ItemRegistry` | les 2 109 objets, leurs identifiants et leurs composants | impossible d'ajouter un objet |
| `BiomeDefinitionList` | les biomes vanilla (7 667 octets) | impossible d'ajouter un biome ou de changer sa couleur |
| `VoxelShapes` | formes des blocs (dalles, escaliers…) | à vérifier pour un bloc à forme propre |
| `JigsawStructureData` | structures jigsaw | à vérifier pour une structure ajoutée |
| `CameraAimAssistPresets` | catégories de visée assistée | à vérifier |
| `AvailableActorIdentifiers` | NBT repris de PocketMine-MP (`data/entity_identifiers.nbt`) | impossible d'ajouter une entité |

Il faut pour chacun un décodeur, un modèle en mémoire et un encodeur, et vérifier que l'encodeur rend les
mêmes octets que BDS quand aucun plugin n'ajoute rien.

### Palette de blocs et sauvegarde des mondes

StartGame annonce `blockNetworkIdsAreHashes = false` : l'identifiant réseau d'un état de bloc est son rang
dans la palette. Le client range les états par le hachage FNV-1 64 du nom du bloc (dragonfly fait de même
dans `Finalize`, `server/world/block_registry.go`). Un bloc ajouté par un plugin s'insère donc au milieu des
blocs vanilla et décale leurs identifiants.

Or mc-rs sauvegarde les sous-chunks avec ces identifiants bruts (migration à l'ouverture, marqueur
`mcrs:palette_fingerprint`). Ajouter ou retirer un plugin à blocs changerait la palette et obligerait à
migrer tout le monde, ou le corromprait. BDS, lui, écrit sur disque le nom et les états de chaque bloc. Ce
point est à régler avant tout bloc personnalisé (document 04).

### Comportements écrits en dur

Une grande part du jeu de base est codée en `match` sur des identifiants (`mob_entities.rs`, `block/`,
`entity_interact/`…). Un plugin ne peut ni remplacer ni couper ces règles. Le principe 3 du
[README](README.md) demande de les faire passer par des registres ; le document 05 dit comment, et
l'ordre se décide dans 07.
