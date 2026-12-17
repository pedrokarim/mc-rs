# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-17, ne pas modifier à la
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
| Paquets | 223 | 96 | 85 | 0 | 40 | 2 | 81 % |
| Commandes | 82 | 30 | 46 | 0 | 0 | 6 | 93 % |
| Règles de jeu | 40 | 1 | 36 | 0 | 0 | 3 | 92 % |
| Entités | 131 | 57 | 71 | 2 | 0 | 1 | 98 % |
| Blocs | 1493 | 454 | 972 | 67 | 0 | 0 | 96 % |
| Objets | 525 | 317 | 188 | 20 | 0 | 0 | 96 % |
| Recettes | 1946 | 74 | 1872 | 0 | 0 | 0 | 100 % |
| Tables de butin | 338 | 232 | 96 | 10 | 0 | 0 | 97 % |
| Échanges | 27 | 14 | 13 | 0 | 0 | 0 | 100 % |
| Règles d'apparition | 61 | 1 | 60 | 0 | 0 | 0 | 100 % |
| Biomes | 90 | 51 | 39 | 0 | 0 | 0 | 100 % |
| Effets | 38 | 2 | 35 | 1 | 0 | 0 | 97 % |
| Enchantements | 42 | 4 | 38 | 0 | 0 | 0 | 100 % |
| Mécaniques : Monde | 17 | 6 | 6 | 5 | 0 | 0 | 71 % |
| Mécaniques : Joueur | 20 | 18 | 0 | 2 | 0 | 0 | 90 % |
| Mécaniques : Combat | 9 | 8 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Redstone | 8 | 8 | 0 | 0 | 0 | 0 | 100 % |
| Mécaniques : Postes de travail | 10 | 9 | 0 | 1 | 0 | 0 | 90 % |
| Mécaniques : Mobs | 14 | 2 | 7 | 5 | 0 | 0 | 64 % |
| Mécaniques : Villages | 4 | 0 | 0 | 4 | 0 | 0 | 0 % |
| Mécaniques : Dimensions | 5 | 4 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Réseau et serveur | 9 | 2 | 3 | 4 | 0 | 0 | 56 % |

## Éléments absents ou partiels

### Paquets

- `CorrectPlayerMovePredictionPacket (161)` (absent) : envoyé par le serveur ; aucun identifiant dans mc-rs-proto ; BDS l'utilise (banc : 375 paquet(s), suites administration, appui, blocs et 41 autre(s))
- `SubChunkPacket (174)` (absent) : envoyé par le serveur ; aucun identifiant dans mc-rs-proto ; BDS l'utilise (banc : 14041 paquet(s), suites administration, appui, blocs et 50 autre(s))

### Commandes

- `editor-allowlist` (absent) : annoncée avec sa complétion, pas exécutée
- `gametest` (absent) : annoncée avec sa complétion, pas exécutée
- `place` (absent) : annoncée avec sa complétion, pas exécutée
- `reloadpacketlimitconfig` (absent) : annoncée avec sa complétion, pas exécutée
- `script` (absent) : annoncée avec sa complétion, pas exécutée
- `serveridentity` (absent) : annoncée avec sa complétion, pas exécutée

### Règles de jeu

- `commandBlockOutput` (absent) : envoyée au client, sans effet sur le serveur
- `maxCommandChainLength` (absent) : envoyée au client, sans effet sur le serveur
- `commandBlocksEnabled` (absent) : envoyée au client, sans effet sur le serveur

### Entités

- `minecraft:area_effect_cloud` (partiel) : nuage de la potion persistante (projectile/cloud.rs) ; son AddActor a 20 métadonnées, 40 chez BDS (shortcut)
- `minecraft:dragon_fireball` (partiel) : boule de feu du dragon, tirée comme les charges des mobs ; jamais relevée sur BDS
- `minecraft:ominous_item_spawner` (absent) : objet d'une cage d'épreuve sinistre : cages d'épreuve non portées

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
- `minecraft:calibrated_sculk_sensor` (partiel) : comportement codé ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 28 élément(s) chez BDS, 23 chez mc-rs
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
- `minecraft:jukebox` (partiel) : comportement codé ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 23 élément(s) chez BDS, 22 chez mc-rs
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
- `minecraft:redstone_ore` (partiel) : comportement codé ; drops relevés sur BDS ; écart avec BDS : changements : [5].Block : BDS = "minecraft:air", mc-rs = "minecraft:lit_redstone_ore"
- `minecraft:reinforced_deepslate` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : événements : (liste) : 1008 élément(s) chez BDS, 1010 chez mc-rs
- `minecraft:repeating_command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:sculk` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : orbes d'XP : (liste) : 4 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:sculk_catalyst` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : orbes d'XP : (liste) : 6 élément(s) chez BDS, 0 chez mc-rs
- `minecraft:sculk_sensor` (partiel) : comportement codé ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 23 élément(s) chez BDS, 21 chez mc-rs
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

- `minecraft:black_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:blue_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:brown_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:brush` (partiel) : outil, écart avec BDS (outil-brush : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:suspicious_sand[brushed_progress=1,hanging=1]", mc-rs = "2 200 0 minecraft:suspicious_sand[brushe)
- `minecraft:bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:cyan_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:gray_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:green_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:light_blue_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:light_gray_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:lime_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:magenta_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:ominous_trial_key` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (sur-bloc-ominous_trial_key : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"active\"]", mc-rs = "2 200 0)
- `minecraft:orange_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:pink_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:purple_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:red_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:trial_key` (partiel) : objet qu'on utilise sur un bloc, écart avec BDS (sur-bloc-trial_key : blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"ejecting\"]", mc-rs = "2 200)
- `minecraft:white_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)
- `minecraft:yellow_bundle` (partiel) : sac : pile identique à BDS, usage non mesuré (pile)

### Tables de butin

- `blocks/black_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [2].Tick : BDS = 12, mc-rs = 3
- `blocks/blue_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [0].Tick : BDS = 52, mc-rs = 45
- `blocks/blue_wool_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [9].Tick : BDS = 76, mc-rs = 61
- `blocks/brown_concrete_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 45
- `blocks/brown_wool_double_slab` (partiel) : table du pack vanilla ; casse relevée par le banc ; écart avec BDS : changements : [3].Tick : BDS = 52, mc-rs = 44
- `chests/abandoned_camp_common_chest` (partiel) : écart avec BDS : NBT minecraft:filled_map:15 : map_display_players, map_regenerate : BDS 0 tirages sur 300, mc-rs 29 sur 300 (p = 3.7e-09)
- `chests/abandoned_camp_secret_chest` (partiel) : écart avec BDS : NBT minecraft:filled_map:12 : map_display_players, map_regenerate : BDS 0 tirages sur 300, mc-rs 45 sur 300 (p = 5.7e-14)
- `chests/shipwreck` (partiel) : écart avec BDS : NBT minecraft:filled_map:5 : map_display_players, map_regenerate : BDS 0 tirages sur 300, mc-rs 300 sur 300 (p = 9.8e-91)
- `chests/underwater_ruin_big` (partiel) : écart avec BDS : NBT minecraft:filled_map:5 : map_display_players, map_regenerate : BDS 0 tirages sur 300, mc-rs 142 sur 300 (p = 3.6e-43)
- `chests/underwater_ruin_small` (partiel) : écart avec BDS : NBT minecraft:filled_map:5 : map_display_players, map_regenerate : BDS 0 tirages sur 300, mc-rs 108 sur 300 (p = 6.2e-33)

### Effets

- `minecraft:trial_omen` (partiel) : BDS ne change pas le mauvais présage en présage d'épreuve dans les 4 s où le joueur reste près d'un générateur réglé ; le générateur d'épreuve n'est pas porté

### Mécaniques : Monde

- `Relief et grottes de l'Overworld` (partiel) : 98 % du sol nu à un bloc près, grottes à 98 % ; restent carvers et frontières (page Monde du site)
- `Structures générées` (partiel) : 8 familles sur 12 comme BDS ; villages, cités antiques et portails en ruine encore approchés
- `Décor : arbres, fleurs, herbes` (partiel) : arbres et fleurs pas encore aux places de BDS (feuille de route, étape 1)
- `Ticks aléatoires et croissance des cultures` (partiel) : blé, cannes, cactus et arbres vérifiés ; citrouilles et pastèques échouent (côté du fruit)
- `Chargement et envoi des chunks au joueur` (partiel) : harnais surface, colonne-0-0 et bedrock échoués au dernier lancement ; 70 à 79 % des chunks de BDS livrés pendant un vol de 30 joueurs

### Mécaniques : Joueur

- `Cassage de blocs (temps, outil, usure)` (partiel) : porté de PMMP, croisé avec BDS ; vitesse et durée minimale mesurées sur BDS 1.26.70.3 (casse-vitesses, casse-duree) ; casse-terre-main-nue échoué au dernier lancement
- `Succès (achievements)` (partiel) : débloqués chez le client ; StartGame et MobKilled comme BDS ; manquent les événements Interaction, cuivre ciré, ItemUsed

### Mécaniques : Postes de travail

- `Meule` (partiel) : mc-rs désenchante et rend l'XP comme dragonfly et Allay ; BDS refuse toutes les demandes du banc (statut 9, identifiant 0 ou de réparation, coût 0 à 60), la demande du vrai client reste à relever

### Mécaniques : Mobs

- `Combat des monstres` (partiel) : coups du zombie, squelette au corps à corps et à l'arc, mèche du creeper, potions de la sorcière (visée balistique, recul de la potion de dégâts, cible à 10 blocs), arbalète du pillard, délai de cible des araignées (une chance sur 100 par tick, 48 apparitions relevées), crocs de l'évocateur et coups du vex réussis au banc ; slime et cube de magma par bonds, coups au contact (area_attack) ; contre un joueur adossé, le slime touche 9 fois en 12 s chez mc-rs et 6 chez BDS, qui fait reculer le joueur lui-même (chantier mouvement) ; reste la suite de coups du cavalier du cheval zombie : BDS frappe jusqu'à cinq fois à 0,6 s d'écart sans relâcher la lance, mc-rs se repositionne après chaque coup (monstres/cavalier, 3 ou 4 coups contre 6 ou 7)
- `Mobs volants` (partiel) : chauve-souris, abeille (vol, fleur, ruche, abri, cultures, ruche cassée, colère, piqûre, sauvegarde), perroquet (chute, tirage des vols, apprivoisement, épaule, descente après une chute, sauvegarde sur l’épaule), vex (charge, cible gardée à 16 blocs, errance) et allay (don, ramassage, lancer, suivi, réserve, bloc musical), blaze (salves, montée vers sa cible, feu), ghast (charge, boule qui explose, errance) et phantom (piqué, coup, cercle, cadence) comme BDS ; restent le chemin du perroquet qui suit son maître, le corps à corps du blaze et le piqué du phantom interrompu par un coup ou un mur
- `Montures du joueur (cheval, cochon, arpenteur)` (partiel) : montée, sièges, liens, descente, selle et inventaire des montures relevés sur BDS ; mc-rs suit la position prédite par le client là où BDS mène le bateau lui-même, jamais essayé avec un vrai client ; aucun code pour la carotte et le champignon biscornu sur un bâton
- `Combat du dragon de l'Ender` (partiel) : état du combat de BDS (cristaux, mort, portail de sortie, œuf, portails de l'End, réapparition par quatre cristaux) et soin par le cristal le plus proche relevés sur BDS ; vol et attaques du dragon non comparés à BDS, explosion d'un cristal ni testée ni jouée
- `Wither` (partiel) : construction par les crânes, charge, explosions, mi-vie et ses wither squelettes, mort, barre de boss, cibles et crânes noirs et bleus comme BDS ; vie en facile et en difficile, marche au sol sans cible, montée à 5 blocs au-dessus de la cible, crânes bleus tirés au hasard par les têtes latérales, blocs cassés 20 ticks après un coup (suite wither-restes) ; restent les ruées horizontales (0,85 bloc par tick pendant une seconde, toutes les 6 s environ)

### Mécaniques : Villages

- `Vie des villageois (lits, postes, cloche)` (partiel) : points d'intérêt partagés, villages à bornes (lit ± 32, puis chaque point pris), rattachement et fondation à 64 blocs des bornes, village au centre le plus proche, migration qui rend lit, cloche et poste, village supprimé avec son dernier lit, pas de fusion, lits donnés dans l'ordre d'enregistrement sur une grille de 10 ticks, recherche à 4 blocs sous les pieds, poste tiré au hasard, rassemblement autour de la cloche (arrêt à 7 blocs de la cloche, le premier arrivé rejoint le plus proche à 2 blocs, suite de parité rassemblement), emploi du temps, sommeil et réapprovisionnement relevés sur BDS 1.26.70.3 (suite de parité villages) ; villages et points pris gardés au redémarrage comme BDS, points libres oubliés (suite de parité redemarrage) ; peau du biome (`minecraft:mark_variant`, clé 43) posée à l'apparition par /summon comme dans les villages générés, d'après villager_v2.json ; restent l'ordre des postes de BDS (deux passes du même relevé donnent deux postes différents : il faut décompiler le gestionnaire de villages), les golems et les chats comme habitants (chez BDS, ils ne servent qu'au compte des golems et des chats nés du village, que mc-rs ne fait pas naître)
- `Commerce avec les villageois` (partiel) : UpdateTrade, échange, expérience, montée de niveau et Héros du village comme BDS ; offres de chaque métier et du marchand ambulant comparées à BDS 1.26.70.3 (suite de parité echanges, 14 sur 14 : livres enchantés, armures teintes, cartes d'exploration, flèches à effet, paliers) ; remise de guérison relevée sur BDS (chaque prix baissé de la partie entière de 125 × son multiplicateur, au moins un) et appliquée (suite de parité villages-restes) ; restent la recherche des structures pour les cartes d'exploration et l'ordre des remises du héros et de la guérison
- `Raids et patrouilles de pillards` (partiel) : patrouilles comme BDS (règle minecraft:pillager_patrol : événement, âge du monde, délai, capitaine à bannière et suiveurs, butin du capitaine) ; raids comme BDS 1.26.70.3 : présage de raid gagné dans un village, déclenchement, barre et son titre, vagues des trois difficultés, statistiques RaidUpdate, cor, victoire et fête des villageois, défaite et fête des pillards ; restent la marche des patrouilles vers un bloc lointain, l'effet Héros du village et in_raid (non relevés), la portée de la barre, la sauvegarde d'un raid
- `Zombification et guérison des villageois` (partiel) : zombie, momie, noyé et zombie-villageois visent et frappent les villageois (3 points par coup à toute difficulté) ; conversion jamais en facile, une fois sur deux en normal, toujours en difficile, deux ticks après la mort, métier, niveau, expérience, apparence et âge gardés ; guérison par Faiblesse et pomme d'or (tremblements, Force, sons remedy et unfect, 180 à 300 s, remises 114 et 115) relevée sur BDS 1.26.70.3 (suite de parité zombification, 5 sur 5) ; remises appliquées aux prix et gardées avec le villageois, offres du zombie-villageois gardées au redémarrage, guérison en cours finie au rechargement comme BDS ; le noyé ne vise un villageois que dans l'eau ou la nuit (suite de parité villages-restes) ; reste la poursuite du villageois qui fuit, que le noyé et le zombie de mc-rs manquent parfois en 6 s (BDS : premier coup en 1 à 2 s)

### Mécaniques : Réseau et serveur

- `Transport NetherNet (client 1.26.6x)` (partiel) : un bot se connecte en NetherNet ; pas encore confirmé avec le vrai client 1.26.65
- `Séquence de connexion et paquets de départ` (partiel) : ordre de BDS, registre d'objets, créatif, recettes, inventaire et métadonnées du joueur relevés sur BDS 1.26.70.3 ; 2 harnais sur 13 échouent : UnlockedRecipes absent, attributs des mobs vus à l'arrivée, 18 commandes de plus que BDS
- `Demandes du client hors des gestes de jeu` (partiel) : emote relayée aux autres joueurs, vol demandé (RequestAbility), commande des réglages, permissions demandées par un opérateur comme BDS ; choix de bloc et d'entité : objet, case et nom (GuiDataPickItem) de BDS, inventaire renvoyé sous la forme de PMMP
- `Réglages de server.properties` (partiel) : max-players, online-mode, allow-cheats, default-player-permission-level mesurés ; force-gamemode, tick-distance, player-idle-timeout et d'autres absents (doc 38)
