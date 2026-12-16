# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-16, ne pas modifier à la
main. Les listes viennent de BDS et de Mojang : packs vanilla de `bedrock-samples` 1.26.70.3, protocole au tag `v1.26.70`, commandes annoncées par BDS 1.26.66.1. Les mécaniques du moteur, sans liste officielle, sont tenues dans [`inventaire/mecaniques.toml`](inventaire/mecaniques.toml). Détail de chaque élément : [`inventaire/inventaire.json`](inventaire/inventaire.json).

## États

- vérifié : fait, et un harnais du banc de parité qui l'exerce a réussi au dernier lancement complet ;
- fait : le code le traite (requête au code ou aux données du serveur, voir le détail) ;
- partiel : une partie seulement, dite dans le détail ;
- à évaluer : le script ne sait pas trancher (bloc sans comportement codé, objet, paquet jamais vu chez
  BDS, biome que ni BDS ni mc-rs ne génèrent) ;
- absent : rien dans mc-rs.

Le pourcentage compte « vérifié » et « fait » sur le total du domaine. Un domaine riche en « à évaluer »
n'est pas mesuré : son pourcentage est un plancher.

## Par domaine

| Domaine | Total | Vérifié | Fait | Partiel | À évaluer | Absent | Fait ou vérifié |
|---|---:|---:|---:|---:|---:|---:|---:|
| Paquets | 223 | 46 | 81 | 0 | 92 | 4 | 57 % |
| Commandes | 82 | 22 | 54 | 0 | 0 | 6 | 93 % |
| Règles de jeu | 40 | 1 | 34 | 0 | 0 | 5 | 88 % |
| Entités | 131 | 40 | 86 | 3 | 0 | 2 | 96 % |
| Blocs | 1493 | 454 | 972 | 67 | 0 | 0 | 96 % |
| Objets | 525 | 220 | 112 | 104 | 0 | 89 | 63 % |
| Recettes | 1946 | 74 | 1872 | 0 | 0 | 0 | 100 % |
| Tables de butin | 338 | 25 | 275 | 5 | 0 | 33 | 89 % |
| Échanges | 27 | 0 | 22 | 0 | 0 | 5 | 81 % |
| Règles d'apparition | 61 | 0 | 53 | 0 | 0 | 8 | 87 % |
| Biomes | 90 | 0 | 44 | 0 | 43 | 3 | 49 % |
| Effets | 38 | 0 | 34 | 4 | 0 | 0 | 89 % |
| Enchantements | 42 | 0 | 38 | 4 | 0 | 0 | 90 % |
| Mécaniques : Monde | 17 | 6 | 6 | 5 | 0 | 0 | 71 % |
| Mécaniques : Joueur | 20 | 17 | 0 | 3 | 0 | 0 | 85 % |
| Mécaniques : Combat | 9 | 4 | 1 | 2 | 2 | 0 | 56 % |
| Mécaniques : Redstone | 8 | 6 | 0 | 1 | 1 | 0 | 75 % |
| Mécaniques : Postes de travail | 10 | 9 | 0 | 1 | 0 | 0 | 90 % |
| Mécaniques : Mobs | 14 | 2 | 6 | 5 | 0 | 1 | 57 % |
| Mécaniques : Villages | 4 | 0 | 0 | 3 | 0 | 1 | 0 % |
| Mécaniques : Dimensions | 5 | 4 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Réseau et serveur | 7 | 1 | 3 | 3 | 0 | 0 | 57 % |

## Éléments absents ou partiels

### Paquets

- `PlayerHotbar (48)` (absent) : envoyé par le serveur ; aucun identifiant dans mc-rs-proto ; BDS l'utilise (captures)
- `ClientCacheStatus (129)` (absent) : aucun identifiant dans mc-rs-proto ; BDS l'utilise (captures)
- `SetPlayerInventoryOptions (307)` (absent) : aucun identifiant dans mc-rs-proto ; BDS l'utilise (captures)
- `CameraAimAssistPresets (320)` (absent) : envoyé par le serveur ; aucun identifiant dans mc-rs-proto ; BDS l'utilise (captures)

### Commandes

- `editor-allowlist` (absent) : annoncée avec sa complétion, pas exécutée
- `gametest` (absent) : annoncée avec sa complétion, pas exécutée
- `place` (absent) : annoncée avec sa complétion, pas exécutée
- `reloadpacketlimitconfig` (absent) : annoncée avec sa complétion, pas exécutée
- `script` (absent) : annoncée avec sa complétion, pas exécutée
- `serveridentity` (absent) : annoncée avec sa complétion, pas exécutée

### Règles de jeu

- `commandBlockOutput` (absent) : envoyée au client, sans effet sur le serveur
- `recipesUnlock` (absent) : envoyée au client, sans effet sur le serveur
- `doLimitedCrafting` (absent) : envoyée au client, sans effet sur le serveur
- `maxCommandChainLength` (absent) : envoyée au client, sans effet sur le serveur
- `commandBlocksEnabled` (absent) : envoyée au client, sans effet sur le serveur

### Entités

- `minecraft:area_effect_cloud` (partiel) : nuage de la potion persistante (projectile/cloud.rs) ; son AddActor a 20 métadonnées, 40 chez BDS (shortcut)
- `minecraft:dragon_fireball` (partiel) : boule de feu du dragon, tirée comme les charges des mobs ; jamais relevée sur BDS
- `minecraft:llama_spit` (absent) : crachat du lama : riposte du lama non portée (shortcut dans mob_entities.rs)
- `minecraft:ominous_item_spawner` (absent) : objet d'une cage d'épreuve sinistre : cages d'épreuve non portées
- `minecraft:wither_skull_dangerous` (partiel) : crâne bleu : le wither tire le crâne noir comme BDS, pas encore celui des têtes latérales (shortcut dans ai/species.rs)

### Blocs

- `minecraft:air` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:allow` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 13 élément(s) chez BDS, 23 chez mc-rs
- `minecraft:black_concrete_double_slab` (partiel) : comportement codé ; drops repris de PMMP ; écart avec BDS : changements : [2].Tick : BDS = 12, mc-rs = 3
- `minecraft:blue_concrete_double_slab` (partiel) : comportement codé ; drops repris de PMMP ; écart avec BDS : changements : [0].Tick : BDS = 52, mc-rs = 45
- `minecraft:blue_wool_double_slab` (partiel) : comportement codé ; drops repris de PMMP ; écart avec BDS : changements : [9].Tick : BDS = 76, mc-rs = 61
- `minecraft:bookshelf` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [4].Block : BDS = "minecraft:air", mc-rs = "minecraft:bookshelf"
- `minecraft:brown_concrete_double_slab` (partiel) : comportement codé ; drops repris de PMMP ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 45
- `minecraft:brown_wool_double_slab` (partiel) : comportement codé ; drops repris de PMMP ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 44
- `minecraft:bubble_column` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : [0].Block : BDS = "minecraft:air", mc-rs = "minecraft:bubble_column[drag_down=0]"
- `minecraft:calibrated_sculk_sensor` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 28 élément(s) chez BDS, 23 chez mc-rs
- `minecraft:cauldron` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 23 élément(s) chez BDS, 22 chez mc-rs
- `minecraft:chain_command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:conduit` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:deny` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 11 élément(s) chez BDS, 21 chez mc-rs
- `minecraft:diamond_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [1].Tick : BDS = 60, mc-rs = 42
- `minecraft:dried_ghast` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [7].Block : BDS = "minecraft:dried_ghast[minecraft:cardinal_direction=\"west\",rehydration_level=0]", mc-rs = "minecraft:dried_ghast[minecraft:cardinal_direction=\"south\",rehydration_level=0]"
- `minecraft:end_portal` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:flowing_lava` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:flowing_water` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:frog_spawn` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 17 élément(s) chez BDS, 23 chez mc-rs
- `minecraft:honeycomb_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [0].Tick : BDS = 38, mc-rs = 25
- `minecraft:infested_chiseled_stone_bricks` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:infested_cobblestone` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 4 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:infested_cracked_stone_bricks` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 4 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:infested_mossy_stone_bricks` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:infested_stone` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:infested_stone_bricks` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:jigsaw` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [2].Block : BDS = "minecraft:jigsaw[facing_direction=2,rotation=0]", mc-rs = "minecraft:jigsaw[facing_direction=0,rotation=0]"
- `minecraft:jukebox` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 23 élément(s) chez BDS, 22 chez mc-rs
- `minecraft:lava` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:light_block_0` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_1` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_10` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_11` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_13` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_14` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_15` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_2` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_3` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_4` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_5` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_6` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_7` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:light_block_8` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 88 élément(s) chez BDS, 90 chez mc-rs
- `minecraft:lodestone` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:mob_spawner` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:pale_hanging_moss` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS pour 1/2 états ; écart avec BDS : changements : (liste) : 16 élément(s) chez BDS, 21 chez mc-rs
- `minecraft:portal` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:pumpkin` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [7].Block : BDS = "minecraft:pumpkin[minecraft:cardinal_direction=\"west\"]", mc-rs = "minecraft:pumpkin[minecraft:cardinal_direction=\"south\"]"
- `minecraft:redstone_ore` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [5].Block : BDS = "minecraft:air", mc-rs = "minecraft:lit_redstone_ore"
- `minecraft:reinforced_deepslate` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 1008 élément(s) chez BDS, 1010 chez mc-rs
- `minecraft:repeating_command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:sculk` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : orbes d'XP : (liste) : 4 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:sculk_catalyst` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : orbes d'XP : (liste) : 6 élément(s) chez BDS, 0 chez mc-rs
- `minecraft:sculk_sensor` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 23 élément(s) chez BDS, 21 chez mc-rs
- `minecraft:shelf_mushroom` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 15 élément(s) chez BDS, 21 chez mc-rs
- `minecraft:structure_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 14 élément(s) chez BDS, 15 chez mc-rs
- `minecraft:suspicious_gravel` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:suspicious_sand` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:trial_spawner` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : tuiles : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:turtle_egg` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : sons : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:unknown` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:vault` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 69 élément(s) chez BDS, 13 chez mc-rs
- `minecraft:water` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : réponses des commandes : [5].OutputMessages[0].Message : BDS = "commands.setblock.noChange", mc-rs = "commands.setblock.success"
- `minecraft:waxed_weathered_copper_lantern` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [1].Tick : BDS = 55, mc-rs = 41
- `minecraft:weathered_cut_copper` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [8].Tick : BDS = 67, mc-rs = 73

### Objets

- `minecraft:allay_spawn_egg` (absent) : œuf d'apparition
- `minecraft:armadillo_spawn_egg` (absent) : œuf d'apparition
- `minecraft:axolotl_bucket` (partiel) : seau, écart avec BDS (seau-axolotl_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:axolotl_spawn_egg` (absent) : œuf d'apparition
- `minecraft:bat_spawn_egg` (absent) : œuf d'apparition
- `minecraft:bee_spawn_egg` (absent) : œuf d'apparition
- `minecraft:black_bundle` (partiel) : sac, écart avec BDS (pile-02 : inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:black_bundle x1 (nbt map[bundle_id:0])", mc-rs = "fenêtre 0, slot 19 : minecraft:black_bundle x1" (2 é)
- `minecraft:black_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-black_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:black_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-black_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:blaze_spawn_egg` (absent) : œuf d'apparition
- `minecraft:blue_bundle` (partiel) : sac, écart avec BDS (pile-03 : inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:blue_bundle x1 (nbt map[bundle_id:2])", mc-rs = "fenêtre 0, slot 8 : minecraft:blue_bundle x1" (2 écarts)
- `minecraft:blue_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-blue_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:blue_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-blue_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:bogged_spawn_egg` (absent) : œuf d'apparition
- `minecraft:breeze_spawn_egg` (absent) : œuf d'apparition
- `minecraft:brown_bundle` (partiel) : sac, écart avec BDS (pile-04 : inventaire : [12] : BDS = "fenêtre 0, slot 12 : minecraft:brown_bundle x1 (nbt map[bundle_id:4])", mc-rs = "fenêtre 0, slot 12 : minecraft:brown_bundle x1" (2 é)
- `minecraft:brown_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-brown_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:brown_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-brown_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:brush` (partiel) : outil, écart avec BDS (outil-brush : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:suspicious_sand[brushed_progress=1,hanging=1]", mc-rs = "2 200 0 minecraft:suspicious_sand[brushe)
- `minecraft:bundle` (partiel) : sac, écart avec BDS (pile-05 : inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:bundle x1 (nbt map[bundle_id:6])", mc-rs = "fenêtre 0, slot 9 : minecraft:bundle x1" (2 écarts))
- `minecraft:camel_husk_spawn_egg` (absent) : œuf d'apparition
- `minecraft:camel_spawn_egg` (absent) : œuf d'apparition
- `minecraft:carrot_on_a_stick` (partiel) : objet qu'on utilise sur une entité, écart avec BDS (sur-entite-carrot_on_a_stick : SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (5 écarts))
- `minecraft:cat_spawn_egg` (absent) : œuf d'apparition
- `minecraft:cave_spider_spawn_egg` (absent) : œuf d'apparition
- `minecraft:chicken_spawn_egg` (absent) : œuf d'apparition
- `minecraft:cod_bucket` (partiel) : seau, écart avec BDS (seau-cod_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:cod_spawn_egg` (absent) : œuf d'apparition
- `minecraft:compass` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (sur-bloc-compass : LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (3 écarts))
- `minecraft:copper_golem_spawn_egg` (absent) : œuf d'apparition
- `minecraft:cow_spawn_egg` (absent) : œuf d'apparition
- `minecraft:creaking_spawn_egg` (absent) : œuf d'apparition
- `minecraft:creeper_spawn_egg` (absent) : œuf d'apparition
- `minecraft:crossbow` (partiel) : arme, écart avec BDS (arme-crossbow : LevelSoundEvent : (liste) : 6 élément(s) chez BDS, 4 chez mc-rs (3 écarts))
- `minecraft:cyan_bundle` (partiel) : sac, écart avec BDS (pile-09 : inventaire : [14] : BDS = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1 (nbt map[bundle_id:8])", mc-rs = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1" (2 éca)
- `minecraft:cyan_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-cyan_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:cyan_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-cyan_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:dolphin_spawn_egg` (absent) : œuf d'apparition
- `minecraft:donkey_spawn_egg` (absent) : œuf d'apparition
- `minecraft:drowned_spawn_egg` (absent) : œuf d'apparition
- `minecraft:elder_guardian_spawn_egg` (absent) : œuf d'apparition
- `minecraft:empty_map` (partiel) : objet qu'on utilise dans le vide, écart avec BDS (dans-le-vide-empty_map : LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs (3 écarts))
- `minecraft:ender_dragon_spawn_egg` (absent) : œuf d'apparition
- `minecraft:enderman_spawn_egg` (absent) : œuf d'apparition
- `minecraft:endermite_spawn_egg` (absent) : œuf d'apparition
- `minecraft:evoker_spawn_egg` (absent) : œuf d'apparition
- `minecraft:eye_armor_trim_smithing_template` (partiel) : ingrédient sans usage propre, écart avec BDS (ramassage-04 : inventaire : (liste) : 9 élément(s) chez BDS, 8 chez mc-rs (3 écarts))
- `minecraft:feather` (partiel) : ingrédient sans usage propre, écart avec BDS (ramassage-04 : inventaire : (liste) : 9 élément(s) chez BDS, 8 chez mc-rs (3 écarts))
- `minecraft:filled_map` (partiel) : objet dont l'usage est rendu par le client, écart avec BDS (pile-13 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:filled_map x17 (nbt map[map_uuid:-4294967294])", mc-rs = "fenêtre 0, slot 0 : minecraft:filled_map x17"  ; ramassage-13 : objets au sol : [1].Item.Stack.NBTData.compound.map_uuid : absent chez mc-rs, BDS = {"long":-4294967181} (2 écarts))
- `minecraft:firework_rocket` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (pile-13 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:filled_map x17 (nbt map[map_uuid:-4294967294])", mc-rs = "fenêtre 0, slot 0 : minecraft:filled_map x17" )
- `minecraft:firework_star` (partiel) : ingrédient sans usage propre, écart avec BDS (pile-13 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:filled_map x17 (nbt map[map_uuid:-4294967294])", mc-rs = "fenêtre 0, slot 0 : minecraft:filled_map x17"  ; ramassage-05 : objets au sol : [2].Item.Stack.NBTData.compound.FireworksItem : absent chez mc-rs, BDS = {"compound":{"FireworkColor":{"byte_array":[0]},"FireworkFade":{"byte_a)
- `minecraft:fishing_rod` (partiel) : objet qu'on utilise dans le vide, écart avec BDS (dans-le-vide-fishing_rod : LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs (5 écarts))
- `minecraft:fox_spawn_egg` (absent) : œuf d'apparition
- `minecraft:frog_spawn_egg` (absent) : œuf d'apparition
- `minecraft:frostbite_spawn_egg` (absent) : œuf d'apparition
- `minecraft:ghast_spawn_egg` (absent) : œuf d'apparition
- `minecraft:glow_berries` (partiel) : nourriture, écart avec BDS (nourriture-plante-glow_berries : blocs [1 198 -1] → [3 202 1] : [23] : BDS = "2 201 0 minecraft:cave_vines[growing_plant_age=12]", mc-rs = "2 201 0 minecraft:cave_vines[growing_plant_age=0]")
- `minecraft:glow_squid_spawn_egg` (absent) : œuf d'apparition
- `minecraft:goat_spawn_egg` (absent) : œuf d'apparition
- `minecraft:gray_bundle` (partiel) : sac, écart avec BDS (pile-16 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:gray_bundle x1 (nbt map[bundle_id:10])", mc-rs = "fenêtre 0, slot 0 : minecraft:gray_bundle x1" (4 écart)
- `minecraft:gray_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-gray_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:gray_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-gray_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:green_bundle` (partiel) : sac, écart avec BDS (pile-16 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:gray_bundle x1 (nbt map[bundle_id:10])", mc-rs = "fenêtre 0, slot 0 : minecraft:gray_bundle x1" (4 écart)
- `minecraft:green_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-green_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:green_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-green_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue)
- `minecraft:guardian_spawn_egg` (absent) : œuf d'apparition
- `minecraft:happy_ghast_spawn_egg` (absent) : œuf d'apparition
- `minecraft:hoglin_spawn_egg` (absent) : œuf d'apparition
- `minecraft:horse_spawn_egg` (absent) : œuf d'apparition
- `minecraft:husk_spawn_egg` (absent) : œuf d'apparition
- `minecraft:ice_ball` (partiel) : objet qu'on lance, écart avec BDS (projectile-ice_ball : entités créées : 1 valeur(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:iron_golem_spawn_egg` (absent) : œuf d'apparition
- `minecraft:lead` (partiel) : objet qu'on utilise sur une entité, écart avec BDS (sur-entite-lead : drapeau tenu en laisse du pig : [0].EntityMetadata.0 : 0 élément(s) chez BDS, 1 chez mc-rs (4 écarts))
- `minecraft:light_blue_bundle` (partiel) : sac, écart avec BDS (pile-19 : inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:light_blue_bundle x1 (nbt map[bundle_id:14])", mc-rs = "fenêtre 0, slot 19 : minecraft:light_blue_bund)
- `minecraft:light_blue_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-light_blue_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:light_blue_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-light_blue_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:light_gray_bundle` (partiel) : sac, écart avec BDS (pile-20 : inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1 (nbt map[bundle_id:16])", mc-rs = "fenêtre 0, slot 5 : minecraft:light_gray_bundle )
- `minecraft:light_gray_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-light_gray_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:light_gray_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-light_gray_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:lime_bundle` (partiel) : sac, écart avec BDS (pile-20 : inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1 (nbt map[bundle_id:16])", mc-rs = "fenêtre 0, slot 5 : minecraft:light_gray_bundle )
- `minecraft:lime_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-lime_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:lime_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-lime_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:llama_spawn_egg` (absent) : œuf d'apparition
- `minecraft:magenta_bundle` (partiel) : sac, écart avec BDS (pile-21 : inventaire : [3] : BDS = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1 (nbt map[bundle_id:20])", mc-rs = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1" (2)
- `minecraft:magenta_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-magenta_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:magenta_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-magenta_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:magma_cube_spawn_egg` (absent) : œuf d'apparition
- `minecraft:mooshroom_spawn_egg` (absent) : œuf d'apparition
- `minecraft:mule_spawn_egg` (absent) : œuf d'apparition
- `minecraft:music_disc_11` (partiel) : disque, écart avec BDS (disque-music_disc_11 : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_13` (partiel) : disque, écart avec BDS (disque-music_disc_13 : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_5` (partiel) : disque, écart avec BDS (disque-music_disc_5 : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_blocks` (partiel) : disque, écart avec BDS (disque-music_disc_blocks : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_bounce` (partiel) : disque, écart avec BDS (disque-music_disc_bounce : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_cat` (partiel) : disque, écart avec BDS (disque-music_disc_cat : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_chirp` (partiel) : disque, écart avec BDS (disque-music_disc_chirp : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_creator` (partiel) : disque, écart avec BDS (disque-music_disc_creator : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_creator_music_box` (partiel) : disque, écart avec BDS (disque-music_disc_creator_music_box : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_far` (partiel) : disque, écart avec BDS (disque-music_disc_far : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_flurry` (partiel) : disque, écart avec BDS (disque-music_disc_flurry : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_lava_chicken` (partiel) : disque, écart avec BDS (disque-music_disc_lava_chicken : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_mall` (partiel) : disque, écart avec BDS (disque-music_disc_mall : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_mellohi` (partiel) : disque, écart avec BDS (disque-music_disc_mellohi : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_otherside` (partiel) : disque, écart avec BDS (disque-music_disc_otherside : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_pigstep` (partiel) : disque, écart avec BDS (disque-music_disc_pigstep : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_precipice` (partiel) : disque, écart avec BDS (disque-music_disc_precipice : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_relic` (partiel) : disque, écart avec BDS (disque-music_disc_relic : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_stal` (partiel) : disque, écart avec BDS (disque-music_disc_stal : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_strad` (partiel) : disque, écart avec BDS (disque-music_disc_strad : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_tears` (partiel) : disque, écart avec BDS (disque-music_disc_tears : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_wait` (partiel) : disque, écart avec BDS (disque-music_disc_wait : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:music_disc_ward` (partiel) : disque, écart avec BDS (disque-music_disc_ward : tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:nautilus_spawn_egg` (absent) : œuf d'apparition
- `minecraft:ocelot_spawn_egg` (absent) : œuf d'apparition
- `minecraft:ominous_bottle` (partiel) : objet qu'on utilise dans le vide, écart avec BDS (dans-le-vide-ominous_bottle : MobEffect : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts))
- `minecraft:ominous_trial_key` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (sur-bloc-ominous_trial_key : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"active\"]", mc-rs = "2 200 0)
- `minecraft:orange_bundle` (partiel) : sac, écart avec BDS (pile-26 : inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:orange_bundle x1 (nbt map[bundle_id:22])", mc-rs = "fenêtre 0, slot 9 : minecraft:orange_bundle x1" (2 é)
- `minecraft:orange_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-orange_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:orange_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-orange_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:panda_spawn_egg` (absent) : œuf d'apparition
- `minecraft:parched_spawn_egg` (absent) : œuf d'apparition
- `minecraft:parrot_spawn_egg` (absent) : œuf d'apparition
- `minecraft:phantom_spawn_egg` (absent) : œuf d'apparition
- `minecraft:pig_spawn_egg` (absent) : œuf d'apparition
- `minecraft:piglin_brute_spawn_egg` (absent) : œuf d'apparition
- `minecraft:piglin_spawn_egg` (absent) : œuf d'apparition
- `minecraft:pillager_spawn_egg` (absent) : œuf d'apparition
- `minecraft:pink_bundle` (partiel) : sac, écart avec BDS (pile-27 : inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:pink_bundle x1 (nbt map[bundle_id:24])", mc-rs = "fenêtre 0, slot 8 : minecraft:pink_bundle x1" (2 écart)
- `minecraft:pink_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-pink_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:pink_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-pink_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue)
- `minecraft:pitcher_pod` (partiel) : graine, écart avec BDS (graine-pitcher_pod : blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:farmland[moisturized_amount=0]", mc-rs = "2 199 0 minecraft:dirt")
- `minecraft:polar_bear_spawn_egg` (absent) : œuf d'apparition
- `minecraft:powder_snow_bucket` (partiel) : seau, écart avec BDS (seau-powder_snow_bucket : blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:powder_snow", mc-rs = "2 199 0 minecraft:air" (4 écarts))
- `minecraft:pufferfish_bucket` (partiel) : seau, écart avec BDS (seau-pufferfish_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:pufferfish_spawn_egg` (absent) : œuf d'apparition
- `minecraft:purple_bundle` (partiel) : sac, écart avec BDS (pile-29 : inventaire : [4] : BDS = "fenêtre 0, slot 4 : minecraft:purple_bundle x1 (nbt map[bundle_id:26])", mc-rs = "fenêtre 0, slot 4 : minecraft:purple_bundle x1" (2 é)
- `minecraft:purple_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-purple_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:purple_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-purple_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:rabbit_spawn_egg` (absent) : œuf d'apparition
- `minecraft:ravager_spawn_egg` (absent) : œuf d'apparition
- `minecraft:red_bundle` (partiel) : sac, écart avec BDS (pile-30 : inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:red_bundle x1 (nbt map[bundle_id:28])", mc-rs = "fenêtre 0, slot 5 : minecraft:red_bundle x1" (2 écarts))
- `minecraft:red_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-red_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:red_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-red_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:salmon_bucket` (partiel) : seau, écart avec BDS (seau-salmon_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:salmon_spawn_egg` (absent) : œuf d'apparition
- `minecraft:sheep_spawn_egg` (absent) : œuf d'apparition
- `minecraft:shulker_spawn_egg` (absent) : œuf d'apparition
- `minecraft:silverfish_spawn_egg` (absent) : œuf d'apparition
- `minecraft:skeleton_horse_spawn_egg` (absent) : œuf d'apparition
- `minecraft:skeleton_spawn_egg` (absent) : œuf d'apparition
- `minecraft:slime_spawn_egg` (absent) : œuf d'apparition
- `minecraft:sniffer_spawn_egg` (absent) : œuf d'apparition
- `minecraft:snow_golem_spawn_egg` (absent) : œuf d'apparition
- `minecraft:spider_spawn_egg` (absent) : œuf d'apparition
- `minecraft:squid_spawn_egg` (absent) : œuf d'apparition
- `minecraft:stray_spawn_egg` (absent) : œuf d'apparition
- `minecraft:strider_spawn_egg` (absent) : œuf d'apparition
- `minecraft:string` (partiel) : objet qui pose un bloc, écart avec BDS (pose-de-bloc-string : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:trip_wire[attached_bit=0,disarmed_bit=0,minecraft:connection_east=0,minecraft:connection_north=0,)
- `minecraft:sulfur_cube_bucket` (partiel) : seau, écart avec BDS (seau-sulfur_cube_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (7 écarts))
- `minecraft:sulfur_cube_spawn_egg` (absent) : œuf d'apparition
- `minecraft:suspicious_stew` (partiel) : nourriture, écart avec BDS (nourriture-suspicious_stew : MobEffect : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs (2 écarts))
- `minecraft:tadpole_bucket` (partiel) : seau, écart avec BDS (seau-tadpole_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:tadpole_spawn_egg` (absent) : œuf d'apparition
- `minecraft:trader_llama_spawn_egg` (absent) : œuf d'apparition
- `minecraft:trial_key` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (sur-bloc-trial_key : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"ejecting\"]", mc-rs = "2 200)
- `minecraft:trident` (partiel) : arme, écart avec BDS (arme-trident : LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs (4 écarts))
- `minecraft:tropical_fish_bucket` (partiel) : seau, écart avec BDS (seau-tropical_fish_bucket : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts))
- `minecraft:tropical_fish_spawn_egg` (absent) : œuf d'apparition
- `minecraft:turtle_spawn_egg` (absent) : œuf d'apparition
- `minecraft:vex_spawn_egg` (absent) : œuf d'apparition
- `minecraft:villager_spawn_egg` (absent) : œuf d'apparition
- `minecraft:vindicator_spawn_egg` (absent) : œuf d'apparition
- `minecraft:wandering_trader_spawn_egg` (absent) : œuf d'apparition
- `minecraft:warden_spawn_egg` (absent) : œuf d'apparition
- `minecraft:warped_fungus_on_a_stick` (partiel) : objet qu'on utilise sur une entité, écart avec BDS (sur-entite-warped_fungus_on_a_stick : SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (8 écarts))
- `minecraft:white_bundle` (partiel) : sac, écart avec BDS (pile-35 : inventaire : [15] : BDS = "fenêtre 0, slot 15 : minecraft:white_bundle x1 (nbt map[bundle_id:30])", mc-rs = "fenêtre 0, slot 15 : minecraft:white_bundle x1" (2 )
- `minecraft:white_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-white_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:white_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-white_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:wind_charge` (partiel) : objet qu'on lance, écart avec BDS (projectile-wind_charge : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (12 écarts))
- `minecraft:witch_spawn_egg` (absent) : œuf d'apparition
- `minecraft:wither_skeleton_spawn_egg` (absent) : œuf d'apparition
- `minecraft:wither_spawn_egg` (absent) : œuf d'apparition
- `minecraft:wolf_armor` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-wolf_armor : inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:bone x60", mc-rs = "fenêtre 0, slot 1 : minecraft:bone x63")
- `minecraft:wolf_spawn_egg` (absent) : œuf d'apparition
- `minecraft:yellow_bundle` (partiel) : sac, écart avec BDS (pile-37 : inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1 (nbt map[bundle_id:32])", mc-rs = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1" (2 é)
- `minecraft:yellow_cushion` (partiel) : objet qui pose une entité, écart avec BDS (pose-d-entite-yellow_cushion : AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts))
- `minecraft:yellow_harness` (partiel) : équipement d'une monture, écart avec BDS (equipement-de-monture-yellow_harness : mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts))
- `minecraft:zoglin_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_horse_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_nautilus_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_pigman_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_villager_spawn_egg` (absent) : œuf d'apparition

### Tables de butin

- `barrels/abandoned_camp_barrel` (absent)
- `blocks/black_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [2].Tick : BDS = 12, mc-rs = 3
- `blocks/blue_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [0].Tick : BDS = 52, mc-rs = 45
- `blocks/blue_wool_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [9].Tick : BDS = 76, mc-rs = 61
- `blocks/brown_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 45
- `blocks/brown_wool_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 44
- `blocks/shelf_mushroom_growth_0` (absent) : bloc absent de la palette
- `blocks/shelf_mushroom_growth_1` (absent) : bloc absent de la palette
- `chests/abandoned_camp_common_chest` (absent)
- `chests/abandoned_camp_secret_chest` (absent)
- `chests/ancient_city_ice_box` (absent)
- `chests/trial_chambers/reward` (absent)
- `chests/trial_chambers/reward_common` (absent)
- `chests/trial_chambers/reward_ominous` (absent)
- `chests/trial_chambers/reward_ominous_common` (absent)
- `chests/trial_chambers/reward_ominous_rare` (absent)
- `chests/trial_chambers/reward_ominous_unique` (absent)
- `chests/trial_chambers/reward_rare` (absent)
- `chests/trial_chambers/reward_unique` (absent)
- `chests/village/village_armorer` (absent)
- `chests/village/village_bundle` (absent)
- `chests/village/village_butcher` (absent)
- `chests/village/village_cartographer` (absent)
- `chests/village/village_desert_house` (absent)
- `chests/village/village_fletcher` (absent)
- `chests/village/village_mason` (absent)
- `chests/village/village_plains_house` (absent)
- `chests/village/village_savanna_house` (absent)
- `chests/village/village_shepherd` (absent)
- `chests/village/village_snowy_house` (absent)
- `chests/village/village_taiga_house` (absent)
- `chests/village/village_tannery` (absent)
- `chests/village/village_temple` (absent)
- `chests/village/village_toolsmith` (absent)
- `chests/village/village_weaponsmith` (absent)
- `empty` (absent)
- `entities/frostbite` (absent)
- `entities/frostbite_ranged_equipment` (absent)

### Échanges

- `economy_trades/librarian_trades` (absent)
- `economy_trades/stone_mason_trades` (absent)
- `economy_trades/wandering_trader_trades` (absent)
- `librarian_trades` (absent)
- `stone_mason_trades` (absent)

### Règles d'apparition

- `minecraft:axolotl` (absent) : règle lue, entité inconnue du serveur
- `minecraft:camel_husk` (absent) : règle lue, entité inconnue du serveur
- `minecraft:frog` (absent) : règle lue, entité inconnue du serveur
- `minecraft:frostbite` (absent) : règle lue, entité inconnue du serveur
- `minecraft:nautilus` (absent) : règle lue, entité inconnue du serveur
- `minecraft:parched` (absent) : règle lue, entité inconnue du serveur
- `minecraft:pillager_patrol` (absent) : patrouille lancée par `minecraft:pillager_patrols_event` (capitaine à bannière et suiveurs) : événement non porté, le spawner ignore les conditions `mob_event_filter`
- `minecraft:sulfur_cube` (absent) : règle lue, entité inconnue du serveur

### Biomes

- `minecraft:dappled_forest` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS
- `minecraft:ice_caves` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS
- `minecraft:sulfur_caves` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS

### Effets

- `minecraft:bad_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:breath_of_the_nautilus` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:raid_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:trial_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique

### Enchantements

- `minecraft:depth_strider` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:lunge` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:soul_speed` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:swift_sneak` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique

### Mécaniques : Monde

- `Relief et grottes de l'Overworld` (partiel) : 98 % du sol nu à un bloc près, grottes à 98 % ; restent carvers et frontières (page Monde du site)
- `Structures générées` (partiel) : 8 familles sur 12 comme BDS ; villages, cités antiques et portails en ruine encore approchés
- `Décor : arbres, fleurs, herbes` (partiel) : arbres et fleurs pas encore aux places de BDS (feuille de route, étape 1)
- `Ticks aléatoires et croissance des cultures` (partiel) : blé, cannes, cactus et arbres vérifiés ; citrouilles et pastèques échouent (côté du fruit)
- `Chargement et envoi des chunks au joueur` (partiel) : harnais surface, colonne-0-0 et bedrock échoués au dernier lancement ; 70 à 79 % des chunks de BDS livrés pendant un vol de 30 joueurs

### Mécaniques : Joueur

- `Cassage de blocs (temps, outil, usure)` (partiel) : porté de PMMP, croisé avec BDS ; vitesse et durée minimale mesurées sur BDS 1.26.70.3 (casse-vitesses, casse-duree) ; casse-terre-main-nue échoué au dernier lancement
- `Inventaire du joueur et transactions` (partiel) : déplacer et partager une pile vérifiés ; inventaire non autoritaire repris de PMMP, BDS est autoritaire
- `Succès (achievements)` (partiel) : débloqués chez le client ; StartGame et MobKilled comme BDS ; manquent les événements Interaction, cuivre ciré, ItemUsed

### Mécaniques : Combat

- `Corps à corps contre un mob` (partiel) : coups-sur-zombie échoué au dernier lancement
- `Usure des armes et armures` (partiel) : usure-epee et armure-brisee échoués au dernier lancement

### Mécaniques : Redstone

- `Boutons et plaques de pression` (partiel) : plaque-bois échoué au dernier lancement

### Mécaniques : Postes de travail

- `Meule` (partiel) : mc-rs désenchante et rend l'XP comme dragonfly et Allay ; BDS refuse toutes les demandes du banc (statut 9, identifiant 0 ou de réparation, coût 0 à 60), la demande du vrai client reste à relever

### Mécaniques : Mobs

- `Combat des monstres` (partiel) : coups du zombie et tir du squelette réussis au banc ; mèche du creeper, sorcière, pillard, araignée, évocateur et vex relevés sur BDS hors banc ; restent le squelette au corps à corps (survie-combat/squelette échoué : les coups d'épée du bot le tuent chez mc-rs, pas chez BDS), la cadence du slime, la prise de cible de l'araignée des cavernes et la visée de la sorcière
- `Montures et cavaliers` (partiel) : cavalier zombie sur cheval zombie : apparition, liens et 72 et 69 métadonnées comme BDS ; dans les huit premières secondes de poursuite, deux coups chez mc-rs contre six chez BDS, qui déplace aussi le joueur au recul
- `Mobs volants` (partiel) : chauve-souris, abeille (vol, fleur, ruche, abri, cultures, ruche cassée, colère, piqûre, sauvegarde), perroquet (chute, tirage des vols, apprivoisement, épaule, descente après une chute, sauvegarde sur l’épaule), vex (charge, cible gardée à 16 blocs, errance) et allay (don, ramassage, lancer, suivi, réserve, bloc musical) comme BDS ; restent le chemin du perroquet qui suit son maître, phantom, ghast et blaze
- `Montures du joueur (cheval, cochon, arpenteur)` (partiel) : montée, sièges, liens, descente, selle et inventaire des montures relevés sur BDS ; mc-rs suit la position prédite par le client là où BDS mène le bateau lui-même, jamais essayé avec un vrai client ; aucun code pour la carotte et le champignon biscornu sur un bâton
- `Combat du dragon de l'Ender` (partiel) : état du combat de BDS (cristaux, mort, portail de sortie, œuf, portails de l'End, réapparition par quatre cristaux) et soin par le cristal le plus proche relevés sur BDS ; vol et attaques du dragon non comparés à BDS, explosion d'un cristal ni testée ni jouée
- `Wither` (absent) : le wither n'existe que par /summon, avec l'IA générique tirée de sa définition ; ni construction par les têtes, ni explosion d'apparition, ni crânes relevés sur BDS

### Mécaniques : Villages

- `Vie des villageois (lits, postes, cloche)` (partiel) : points d'intérêt partagés, villages à bornes (lit ± 32, puis chaque point pris), rattachement et fondation à 64 blocs des bornes, village au centre le plus proche, migration qui rend lit, cloche et poste, village supprimé avec son dernier lit, pas de fusion, lits donnés dans l'ordre d'enregistrement sur une grille de 10 ticks, recherche à 4 blocs sous les pieds, poste tiré au hasard, rassemblement autour de la cloche (arrêt à 7 blocs de la cloche, le premier arrivé rejoint le plus proche à 2 blocs, suite de parité rassemblement), emploi du temps, sommeil et réapprovisionnement relevés sur BDS 1.26.70.3 (suite de parité villages) ; villages et points pris gardés au redémarrage comme BDS, points libres oubliés (suite de parité redemarrage) ; restent l'ordre des postes de BDS, les golems et les chats comme habitants
- `Commerce avec les villageois` (partiel) : UpdateTrade, échange, expérience, montée de niveau et Héros du village comme BDS ; armurier à 9 offres avec ses armures enchantées ; pas de table pour le bibliothécaire, offres de potions et de cartes d'exploration retirées
- `Raids et patrouilles de pillards` (absent) : la règle d'apparition minecraft:pillager_patrol n'a pas de mob, aucun raid (in_raid toujours faux) ; seul l'effet raid_omen est connu
- `Zombification et guérison des villageois` (partiel) : zombie, momie, noyé et zombie-villageois visent et frappent les villageois (3 points par coup à toute difficulté) ; conversion jamais en facile, une fois sur deux en normal, toujours en difficile, deux ticks après la mort, métier, niveau, expérience, apparence et âge gardés ; guérison par Faiblesse et pomme d'or (tremblements, Force, sons remedy et unfect, 180 à 300 s, remises 114 et 115) relevée sur BDS 1.26.70.3 (suite de parité zombification, 5 sur 5) ; restent la remise appliquée aux prix, la sauvegarde des offres gardées et de la guérison, le noyé limité à l'eau et à la nuit

### Mécaniques : Réseau et serveur

- `Transport NetherNet (client 1.26.6x)` (partiel) : un bot se connecte en NetherNet ; pas encore confirmé avec le vrai client 1.26.65
- `Séquence de connexion et paquets de départ` (partiel) : 9 harnais sur 13 échouent : ordre des paquets, registre d'objets, inventaire créatif repris de dragonfly
- `Réglages de server.properties` (partiel) : max-players, online-mode, allow-cheats, default-player-permission-level mesurés ; force-gamemode, tick-distance, player-idle-timeout et d'autres absents (doc 38)
