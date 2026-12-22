# Scripts

Scripts annexes (Python, et un script PHP qui exécute PMMP). Aucun n’est nécessaire pour compiler ou lancer le serveur.

## Import de données vanilla

À relancer à chaque changement de version du jeu (voir
[`../dev-docs/31-PROTOCOL-2169.md`](../dev-docs/31-PROTOCOL-2169.md), procédure, et
[`../dev-docs/42-PROTOCOL-2259.md`](../dev-docs/42-PROTOCOL-2259.md), dernière montée). Les scripts qui lisent le
dump de BDS d'Allay le complètent par `.reference/CloudburstData/blocks.json` pour les états qu'il ne connaît pas
(`dev/bds_palette.py`, `pmmp/bds_dump.php`).

- `dev/import_bds_game_data.py palette|data-driven|items|creative <source>` : palette et blocs data-driven
  depuis CloudburstData, items et créatif depuis une capture typée de BDS, au format de dragonfly, quand
  dragonfly n'a pas encore publié la version. Sur le module NBT `dev/nbt_codec.py` (réseau, little-endian,
  big-endian).

- `import_bds_recipes.py <capture> --version <bds>` : régénère `crates/mc-rs-server/data/recipes/bds.json`
  depuis une capture de BDS décodée en mode typé (`bds-capture decode -typed`) ; `--check` compare au fichier
  actuel. Remplace l'ancien import de bedrock-samples.
- `import_bds_trim_data.py <capture> --version <bds>` : garnitures d'armure (TrimData) de BDS →
  `crates/mc-rs-server/data/trim_data.json`.
- `import_bds_packets.py <capture>/s2c.bin --version <bds>` : paquets de pure donnée de BDS
  (BiomeDefinitionList, JigsawStructureData, VoxelShapes) renvoyés tels quels → `crates/mc-rs-server/data/bds_packets/`.
- `extract_biomes.py` : régénère `crates/mc-rs-server/data/biomes.json` (climat, règles multinoise,
  surface) depuis `.reference/bedrock-samples/behavior_pack/biomes` (version du checkout courant) et les
  IDs de la table de Mojang de la même version (`metadata/vanilladata_modules/mojang-biomes.json`).
- `extract_command_data.py [bedrock-samples]` : événements de chaque entité vanilla
  (`data/entity_events.json`, pour `/event` et `/summon`) et identifiants des brouillards
  (`data/fog_ids.json`, pour `/fog`), lus dans `.reference/bedrock-samples`.
- `pmmp/export_block_break_data.php` : exécute PMMP (avec son PHP, `.reference/PocketMine-MP/bin/php/php.exe`)
  pour exporter dureté, outil, drops et XP de chaque état de la palette, croisés avec le relevé de BDS
  (`pmmp/bds_dump.php`, partagé avec `pmmp/export_suffocation_data.php`), écrits dans
  `crates/mc-rs-server/data/block_break.json`. À relancer à chaque changement de palette (voir
  [`../dev-docs/36-CASSAGE-DE-BLOCS.md`](../dev-docs/36-CASSAGE-DE-BLOCS.md)).
- `import_item_upgrade_schema.py [dossier]` : consolide les schémas de `BedrockItemUpgradeSchema` dans
  `crates/mc-rs-server/data/item_id_upgrade_schema.json` (migration des anciens identifiants d’items).
- `dev/build_mob_definitions.py` : ce que l’IA des mobs lit dans `.reference/bedrock-samples/behavior_pack/entities`
  (vitesse, comportements, résistance au recul, taille…) → `crates/mc-rs-server/data/mob_definitions.json`.
- `dev/build_entities.py` : identifiants, familles, vie, attaque et échelle des entités de bedrock-samples (composants
  de base, sans les groupes) : `crates/mc-rs-server/data/entities.json`, que `/summon` consulte pour savoir ce qui
  s’invoque. À lancer depuis `scripts/dev`.
- `dev/build_mob_metadata.py <capture.jsonl> <marques.txt> <version>` : modèles de métadonnées et d’attributs de
  l’AddActor de chaque mob, relevés sur BDS par le scénario `mobs_summon.json` (`mob_metadata_bds.json`) ;
  `--merge` ne refait que les types donnés, d’après une passe du banc.
- `dev/build_spawn_rules.py` : règles d’apparition naturelle de `.reference/bedrock-samples/behavior_pack/spawn_rules`,
  toutes les conditions de chaque mob → `crates/mc-rs-server/data/spawn_rules.json`.

## Outils de développement (`dev/`)

- `dev/test_motd.py` : interroge un serveur (Unconnected Ping) et affiche son MOTD ; `--compare` compare
  mc-rs (19132) et BDS (19133).
- `dev/file_sizes.py` : taille des fichiers Rust de `crates/` (sans `vendor/` ni les tables générées, marquées `@generated`),
  répartition et plus gros fichiers ; `--top N`, `--min <lignes>`. Sert à repérer les fichiers à découper.
- `dev/udp_proxy.py` : relais UDP 19133 → 19132, pour contourner la restriction de boucle locale des
  applications UWP quand le client tourne sur la même machine.

- `dev/brewing_suite.py` : écrit la suite de parité `alambic` (`bds_capture/harnesses/77-alambic.json`) : chacun
  des mélanges de potions et de contenants que BDS déclare dans ses recettes (`potion_mixes`, `container_mixes`),
  préparé dans seize alambics à la fois, avec l'inventaire de chaque alambic à la fin. `build_inventory.py` s'en
  sert pour rattacher chaque recette `brew_*` du pack vanilla à son harnais.
- `dev/loot_suite.py` : suites de parité des tables de butin et des échanges. `build` écrit `78-butin-1.json` à
  `78-butin-8.json` (suites `butin-1` à `butin-8`) : chaque table de BDS hors blocs, tirée 300 fois par
  `/loot spawn` sur une grille, objets, quantités, enchantements et fréquences comparés. `build-trades` écrit
  `78-echanges.json` : les offres de chaque métier (60 bibliothécaires, 20 villageois pour les autres, le marchand
  ambulant). `report <dossier des résultats>` range les verdicts dans `dev-docs/inventaire/butin.json`, que lit
  `build_inventory.py`.
- `dev/build_loot_tables.py --bds <dossier de BDS>` : écrit `crates/mc-rs-server/data/loot_tables/<catégorie>.json`
  depuis les tables des packs vanilla de BDS (le pack de version la plus haute l'emporte), hors blocs.
- `dev/build_trading.py` : écrit `crates/mc-rs-server/data/trading.json` depuis les tables d'échange de
  `.reference/bedrock-samples` (absentes des packs de BDS, rangées dans des `__brarchive`).
- `dev/spawn_suite.py` : écrit les suites de parité `apparition-*` (`bds_capture/harnesses/87-apparition-*.json`),
  un harnais par site ; comparaison des groupes apparus dans `bds_capture/parity_spawns.go`.
- `dev/biome_suite.py [--results <dossier>]` : écrit la suite de parité `biomes`
  (`bds_capture/harnesses/91-biomes.json`), un `/locate biome` par biome vanilla. Avec `--results` (dossier
  `results/biomes` d'un banc de la suite), ajoute les comparaisons de colonnes autour des points que BDS trouve et
  écrit `dev-docs/inventaire/biomes-bds.json`, lu par l'inventaire.
- `dev/entities_suite.py` : écrit la suite de parité `entites` (`bds_capture/harnesses/76-entites.json`) :
  `/summon`, œufs, refus de `/summon` et entités créées par leur source, comparés à BDS.

- `dev/inventory/build_inventory.py [--no-dump]` : inventaire de tout ce que contient BDS et état de chaque
  élément dans mc-rs (`dev-docs/40-INVENTAIRE-BDS.md`, `dev-docs/inventaire/inventaire.json`, page
  `target/inventory/inventaire.html`). Lance le test ignoré `dump_capabilities` qui interroge le code ;
  `--no-dump` reprend l'export précédent. Les mécaniques sans liste officielle sont dans
  `dev-docs/inventaire/mecaniques.toml`, à tenir à la main. L'état des objets vient de leur classement par usage
  (`dev-docs/inventaire/objets.toml`) et des résultats de la suite `objets` (`dev-docs/inventaire/banc-objets.md`).
- `dev/items_usage_suite.py` : écrit la suite `objets` du banc de parité
  (`dev/bds_capture/harnesses/75-objets.json`) à partir de `dev-docs/inventaire/objets.toml`, après avoir vérifié
  le classement contre les composants de l'ItemRegistry de BDS (`crates/mc-rs-server/data/vanilla_items.nbt`).

## Observation de BDS (`dev/`)

Voir [`../dev-docs/34-BDS-RETRO-INGENIERIE.md`](../dev-docs/34-BDS-RETRO-INGENIERIE.md).

- `dev/bds_capture/` (Go) : capture les paquets échangés avec un serveur (BDS en NetherNet, mc-rs en RakNet),
  les décode en JSON avec gophertunnel, relève les drops de blocs calculés par BDS (`drops`) et joue des
  scénarios de joueur (`scenario`).
- `dev/packet_dump.py` : résumé par type d'un enregistrement de paquets, extraction de charges utiles.
- `dev/compare_captures.py` : comparaison champ par champ de deux captures décodées.
- `dev/summarize_bds_drops.py <relevé.jsonl> [--diff] [--json bilan.json]` : bilan d'un relevé de drops de BDS
  (`bds-capture drops`), blocs aléatoires, écarts avec `data/block_break.json`.
- `dev/bds_palette.py` : palette de mc-rs vue par BDS (états typés, hash réseau, syntaxe des commandes) ;
  lancé seul, vérifie les hashes contre le dump de BDS d'Allay.
- `dev/plan_bds_drops.py --out <plan.json> [--samples N] [--only <relevé.jsonl>]` : plan du relevé des drops
  par état de la palette (états regroupés hors orientation et connexions, 16 outils).
- `dev/build_bds_drops.py --groups <plan>.groups.json <relevé.jsonl>…` : écrit
  `crates/mc-rs-server/data/block_drops_bds.json` (drops de BDS par état). Chaîne complète :
  [`../dev-docs/36-CASSAGE-DE-BLOCS.md`](../dev-docs/36-CASSAGE-DE-BLOCS.md) § 2 bis.
- `dev/build_block_loot.py --bds <dossier de BDS>` : écrit `crates/mc-rs-server/data/block_loot_tables.json`,
  tables de butin du pack vanilla de BDS pour les blocs sans relevé (doubles dalles data-driven) ; refuse toute
  table qui n'a pas la forme simple (un tirage, un objet, nombre fixe). À relancer avec le relevé des drops.
- `dev/chunk_biomes.py <s2c.jsonl> [--y 64] [--json carte.json] [--ascii]` : biomes des chunks d'une capture
  décodée (BDS ou mc-rs), comptes par biome et carte `{"cx,cz": [256 biomes]}`.
- `dev/deepslate_biomes.mjs --deepslate <dossier> --seed <seed> --map <carte.json>` (Node) : biomes de la même
  zone calculés par deepslate (worldgen Java) avec les données de mc-rs, et comparaison. Parité des biomes :
  [`../dev-docs/14-WORLD-GENERATION.md`](../dev-docs/14-WORLD-GENERATION.md), « Parité avec BDS ».
- `dev/world_block_classes.py extract <db> <sortie.json>` / `compare <a.json> <b.json>` : classes de blocs
  (solide, eau, lave, air) des chunks d'un monde Bedrock enregistré (BDS), au format du test ignoré
  `dump_chunk_classes` de mc-rs, et comparaison ; parité de l'eau dans `dev-docs/14-WORLD-GENERATION.md`.
- `dev/build_underground_pass.py <BDS>/behavior_packs` : écrit les règles de la passe souterraine de BDS
  (minerais, roches, gravier, argile) dans `crates/mc-rs-server/data/worldgen/bedrock/underground_pass.json`, lu
  par `worldgen/ore_features.rs` ; à relancer à chaque nouvelle version de BDS.
- `dev/build_jigsaw_pools.py <BDS>/behavior_packs <identifiant> <sortie.json>` : écrit les pools, les processeurs
  et les réglages d'une structure puzzle que BDS lit dans ses packs (ruines de sentier), au format de
  `worldgen/structures/jigsaw.rs` ; à relancer à chaque nouvelle version de BDS.
- `dev/bds_load_area.py <dossier BDS> <x1> <z1> <x2> <z2>` : fait générer et enregistrer une zone à BDS
  (`tickingarea`), pour la comparer à mc-rs.
- `dev/render_surface_map.py` : carte vue du dessus d'une zone, bloc de surface et biome de chaque colonne.
  `bds -- <copie de la base> "<cx1,cz1,cx2,cz2>" <sortie.json>` lit un monde enregistré par BDS ; la même zone
  côté mc-rs vient du test ignoré `dump_surface_map` (`MCRS_DUMP_SEED`, `MCRS_DUMP_RECT`, `MCRS_DUMP_OUT`) ;
  `render` en fait une image PNG, `compare` compte les colonnes identiques. Les cartes du site en viennent.
  Lancer sans `python -I` : il lui faut `leveldb` et `PIL` du dossier de l'utilisateur.
- `dev/build_block_liquid.py` : écrit `crates/mc-rs-server/data/block_liquid.json` (blocs qui peuvent contenir de
  l'eau, réaction à l'eau qui coule), d'après le dump de BDS d'Allay.
- `dev/build_block_collision.py` : écrit `crates/mc-rs-server/data/block_collision.json` (boîtes de collision
  de chaque état, pour le lancer de rayon des projectiles), d'après le dump de BDS d'Allay.
- `dev/build_map_colors.py` : écrit `crates/mc-rs-server/data/map_colors.json` (couleur de chaque état sur une
  carte et sa teinte, teintes de l'herbe, du feuillage et de l'eau par biome), d'après le dump de BDS d'Allay,
  CloudburstData et les palettes d'Allay ; demande `PIL`.
- `dev/check_connections.py <relevé.jsonl> [<autre relevé.jsonl>]` : états finaux du scénario
  `bds-capture connections` (clôtures, murs, vitres, escaliers, feu, chorus), position par position relative à
  l'origine du scénario ; avec deux relevés (BDS et mc-rs), liste les écarts. `--raw <relevé> <étape>` : tous les
  blocs reçus pendant une étape, dans l'ordre.
- `dev/compare_redstone_scenario.py <préfixe BDS> <préfixe mc-rs> [--tolerance 2] [--steps a,b]` : compare deux
  captures d'un même scénario `bds-capture scenario` (décodées), étape par étape : suite des états de chaque
  position et dates en ticks de jeu. Scénarios de redstone dans `dev/bds_capture/scenarios/`, résultats dans
  [`../dev-docs/06-BLOCK-SYSTEM.md`](../dev-docs/06-BLOCK-SYSTEM.md), section Redstone.
- `dev/bds_commands.py <capture.jsonl>` : écrit `crates/mc-rs-server/data/bds_available_commands.json` (catalogue
  des commandes relevé dans l'`AvailableCommands` de BDS) ; `--lang <en_US.lang>` écrit les textes anglais des
  réponses.
- `dev/bds_command_names.py suites <dossier>` puis `extract <résultats>` : suites du banc de parité qui font
  afficher à BDS le nom des items, des blocs, des effets et des enchantements, puis écriture de
  `crates/mc-rs-server/data/command_names.json` ; voir [`../dev-docs/12-COMMAND-SYSTEM.md`](../dev-docs/12-COMMAND-SYSTEM.md).
- `dev/mob_capture_report.py moves|spawn <préfixe>…` : bilan des scénarios de mobs de
  `dev/bds_capture/scenarios/` joués sur BDS et sur mc-rs (`mobs_movement.json`, `mobs_step.json` : vitesse,
  recul, chute, saut, paquets par seconde ; `mobs_spawn.json` : groupes apparus par espèce, surface et grotte,
  nuit et jour). Chiffres et méthode : [`../dev-docs/18-MOB-AI.md`](../dev-docs/18-MOB-AI.md).
- `dev/flyers_report.py flights|track|distance|hazard <préfixe>…` : bilan des scénarios de mobs volants
  (`dev/bds_capture/scenarios/volants_*.json`) : vols des perroquets sauvages, trajectoire d'un mob, distance au
  joueur, taux de décollage selon le temps passé au sol. Chiffres : [`../dev-docs/18-MOB-AI.md`](../dev-docs/18-MOB-AI.md).
- `dev/bds_actors.py <dossier du monde> [type…]` : acteurs (`actorprefix`) et joueurs (`player_server_*`) d'un monde de BDS
  en SNBT, pour relever ce que BDS sauvegarde (réserve de l'allay, perroquet sur l'épaule). Demande `amulet-leveldb`
  et `amulet-nbt`.
- `dev/bds_pe_index.py` : index des sections, imports et descripteurs RTTI d'un exécutable PE (peu utile sur
  BDS, qui n'a presque pas de RTTI).
- `dev/ghidra/` : scripts Ghidra pour lire le binaire de BDS (fonctions qui utilisent une chaîne, méthodes
  d'une classe), pré-script qui désactive des analyseurs, suivi d'une analyse en cours.

Les mesures de performance sont rangées dans [`../benchmarks/`](../benchmarks/README.md), y compris celles de
`bds-capture`.

## Releases (`release/`)

- `release/package.sh <windows|linux> <exécutable> <dossier>` : archive d'une release (exécutable,
  `start.bat` ou `start.sh`, `LISEZMOI.txt`, licence, packs, export Menu Forge) et son
  empreinte SHA-256.
- `release/release_info.py version|minecraft|protocol|notes|check-tag <tag>` : version, protocole et texte
  de la release GitHub, lus dans le dépôt.
- `release/release_info.py discord` : annonce d'une release pour le salon `mc-rs` du Discord, envoyée
  par `release/discord_announce.py` (webhook dans le secret `MCRS_DISCORD_WEBHOOK` ; `--check` vérifie le
  salon sans rien envoyer, `--print` affiche le message).
- `release/next_version.py [--apply|history]` : version du prochain envoi sur GitHub, écrite dans `Cargo.toml`
  avec `--apply` ; `history` rejoue la règle sur tous les envois passés.

Lancés par `.github/workflows/release.yml` au push d'un tag `vX.Y.Z` ; procédure dans
[`../dev-docs/43-VERSIONS.md`](../dev-docs/43-VERSIONS.md).

## Site de documentation (`docs-site/`)

`node scripts/docs-site/build.mjs` écrit le site public dans `docs/` en deux langues : l'anglais à la racine
(`docs/index.html`, `docs/pages/`), le français sous `docs/fr/`. Les pages viennent de `docs-site/content/en/` et
`docs-site/content/fr/` (fragments HTML, schémas dans `content/<langue>/diagrams/`), et chaque texte écrit par les
modules (tableaux, légendes, menus, illustrations, scripts du navigateur) vient de `docs-site/i18n/en.mjs` et
`docs-site/i18n/fr.mjs`, lus par `i18n.mjs`. Une page anglaise garde les ancres de la page française : ses titres
reçoivent les identifiants des titres français à la même place, et la construction s'arrête si leur nombre diffère.
Le script applique la typographie française aux seules pages françaises, colore les blocs de code, écrit un index
de recherche par langue (`docs/js/<langue>/`) et le formulaire de configuration (`config-schema.mjs`).
La liste des commandes vient de `commands.json`, écrit par
`python -I scripts/docs-site/commands-data.py <BDS>/resource_packs/vanilla/texts` : catalogue de BDS, commandes
exécutées par mc-rs, descriptions anglaises et françaises du jeu (`en_US.lang`, `fr_FR.lang`). Les relancer après un
changement de commandes ou de réglages, puis commiter `docs/`.
