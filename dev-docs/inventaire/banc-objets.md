# Suite `objets` du banc de parité : résultats

Rapport de la suite `objets` (usage des objets), lancée seule, écrit par
`scripts\dev\bds_capture\bds-capture.exe parity -only objets -report dev-docs/inventaire/banc-objets.md`. La suite
est générée par `scripts/dev/items_usage_suite.py` à partir du classement de
[`objets.toml`](objets.toml) ; méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Usage
des objets ». `scripts/dev/inventory/build_inventory.py` lit ce tableau pour l'état des objets de l'inventaire.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**335 harnais, 234 réussis, 101 échoués.**

### Suite `objets`

Usage des objets qui ne sont ni des blocs ni des œufs d'apparition, classés dans dev-docs/inventaire/objets.toml : pile reçue par /give pour tous, puis ramassage ou geste de leur catégorie (repas, plantation, lancer, port, outil, coup, seau, pose, disque, teinture, usage sur une entité, sur un bloc ou dans le vide). Le joueur, en survie, reste en (0,5 ; 200 ; 0,5) sur un sol de pierre. Généré par scripts/dev/items_usage_suite.py. Fichier : `harnesses/75-objets.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `pile-01` | objets | réussi |  |
| `pile-02` | objets | **échoué** | inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:black_bundle x1 (nbt map[bundle_id:0])", mc-rs = "fenêtre 0, slot 19 : minecraft:black_bundle x1" (2 écarts) |
| `pile-03` | objets | **échoué** | inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:blue_bundle x1 (nbt map[bundle_id:2])", mc-rs = "fenêtre 0, slot 8 : minecraft:blue_bundle x1" (2 écarts) |
| `pile-04` | objets | **échoué** | inventaire : [12] : BDS = "fenêtre 0, slot 12 : minecraft:brown_bundle x1 (nbt map[bundle_id:4])", mc-rs = "fenêtre 0, slot 12 : minecraft:brown_bundle x1" (2 écarts) |
| `pile-05` | objets | **échoué** | inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:bundle x1 (nbt map[bundle_id:6])", mc-rs = "fenêtre 0, slot 9 : minecraft:bundle x1" (2 écarts) |
| `pile-06` | objets | réussi |  |
| `pile-07` | objets | réussi |  |
| `pile-08` | objets | réussi |  |
| `pile-09` | objets | **échoué** | inventaire : [14] : BDS = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1 (nbt map[bundle_id:8])", mc-rs = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1" (2 écarts) |
| `pile-10` | objets | réussi |  |
| `pile-11` | objets | réussi |  |
| `pile-12` | objets | réussi |  |
| `pile-13` | objets | **échoué** | inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:filled_map x17 (nbt map[map_uuid:-4294967294])", mc-rs = "fenêtre 0, slot 0 : minecraft:filled_map x17" (3 écarts) |
| `pile-14` | objets | réussi |  |
| `pile-15` | objets | réussi |  |
| `pile-16` | objets | **échoué** | inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:gray_bundle x1 (nbt map[bundle_id:10])", mc-rs = "fenêtre 0, slot 0 : minecraft:gray_bundle x1" (4 écarts) |
| `pile-17` | objets | réussi |  |
| `pile-18` | objets | réussi |  |
| `pile-19` | objets | **échoué** | inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:light_blue_bundle x1 (nbt map[bundle_id:14])", mc-rs = "fenêtre 0, slot 19 : minecraft:light_blue_bundle x1" (2 écarts) |
| `pile-20` | objets | **échoué** | inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1 (nbt map[bundle_id:16])", mc-rs = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1" (4 écarts) |
| `pile-21` | objets | **échoué** | inventaire : [3] : BDS = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1 (nbt map[bundle_id:20])", mc-rs = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1" (2 écarts) |
| `pile-22` | objets | réussi |  |
| `pile-23` | objets | réussi |  |
| `pile-24` | objets | réussi |  |
| `pile-25` | objets | réussi |  |
| `pile-26` | objets | **échoué** | inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:orange_bundle x1 (nbt map[bundle_id:22])", mc-rs = "fenêtre 0, slot 9 : minecraft:orange_bundle x1" (2 écarts) |
| `pile-27` | objets | **échoué** | inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:pink_bundle x1 (nbt map[bundle_id:24])", mc-rs = "fenêtre 0, slot 8 : minecraft:pink_bundle x1" (2 écarts) |
| `pile-28` | objets | réussi |  |
| `pile-29` | objets | **échoué** | inventaire : [4] : BDS = "fenêtre 0, slot 4 : minecraft:purple_bundle x1 (nbt map[bundle_id:26])", mc-rs = "fenêtre 0, slot 4 : minecraft:purple_bundle x1" (2 écarts) |
| `pile-30` | objets | **échoué** | inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:red_bundle x1 (nbt map[bundle_id:28])", mc-rs = "fenêtre 0, slot 5 : minecraft:red_bundle x1" (2 écarts) |
| `pile-31` | objets | réussi |  |
| `pile-32` | objets | réussi |  |
| `pile-33` | objets | réussi |  |
| `pile-34` | objets | réussi |  |
| `pile-35` | objets | **échoué** | inventaire : [15] : BDS = "fenêtre 0, slot 15 : minecraft:white_bundle x1 (nbt map[bundle_id:30])", mc-rs = "fenêtre 0, slot 15 : minecraft:white_bundle x1" (2 écarts) |
| `pile-36` | objets | réussi |  |
| `pile-37` | objets | **échoué** | inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1 (nbt map[bundle_id:32])", mc-rs = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1" (2 écarts) |
| `ramassage-01` | objets | réussi |  |
| `ramassage-02` | objets | réussi |  |
| `ramassage-03` | objets | réussi |  |
| `ramassage-04` | objets | **échoué** | inventaire : (liste) : 9 élément(s) chez BDS, 8 chez mc-rs (3 écarts) |
| `ramassage-05` | objets | **échoué** | objets au sol : [2].Item.Stack.NBTData.compound.FireworksItem : absent chez mc-rs, BDS = {"compound":{"FireworkColor":{"byte_array":[0]},"FireworkFade":{"byte_array":[]},"FireworkFlicker":{"byte":0},"FireworkTrail":{"byt… (3 écarts) |
| `ramassage-06` | objets | réussi |  |
| `ramassage-07` | objets | réussi |  |
| `ramassage-08` | objets | réussi |  |
| `ramassage-09` | objets | réussi |  |
| `ramassage-10` | objets | réussi |  |
| `ramassage-11` | objets | réussi |  |
| `ramassage-12` | objets | réussi |  |
| `ramassage-13` | objets | **échoué** | objets au sol : [1].Item.Stack.NBTData.compound.map_uuid : absent chez mc-rs, BDS = {"long":-4294967181} (2 écarts) |
| `nourriture-apple` | objets | réussi |  |
| `nourriture-baked_potato` | objets | réussi |  |
| `nourriture-beef` | objets | réussi |  |
| `nourriture-beetroot_soup` | objets | réussi |  |
| `nourriture-bread` | objets | réussi |  |
| `nourriture-carrot` | objets | réussi |  |
| `nourriture-plante-carrot` | objets | réussi |  |
| `nourriture-chicken` | objets | réussi |  |
| `nourriture-chorus_fruit` | objets | réussi |  |
| `nourriture-cod` | objets | réussi |  |
| `nourriture-cooked_beef` | objets | réussi |  |
| `nourriture-cooked_chicken` | objets | réussi |  |
| `nourriture-cooked_cod` | objets | réussi |  |
| `nourriture-cooked_mutton` | objets | réussi |  |
| `nourriture-cooked_porkchop` | objets | réussi |  |
| `nourriture-cooked_rabbit` | objets | réussi |  |
| `nourriture-cooked_salmon` | objets | réussi |  |
| `nourriture-cookie` | objets | réussi |  |
| `nourriture-dried_kelp` | objets | réussi |  |
| `nourriture-enchanted_golden_apple` | objets | réussi |  |
| `nourriture-glow_berries` | objets | réussi |  |
| `nourriture-plante-glow_berries` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [23] : BDS = "2 201 0 minecraft:cave_vines[growing_plant_age=12]", mc-rs = "2 201 0 minecraft:cave_vines[growing_plant_age=0]" |
| `nourriture-golden_apple` | objets | réussi |  |
| `nourriture-golden_carrot` | objets | réussi |  |
| `nourriture-honey_bottle` | objets | réussi |  |
| `nourriture-melon_slice` | objets | réussi |  |
| `nourriture-mushroom_stew` | objets | réussi |  |
| `nourriture-mutton` | objets | réussi |  |
| `nourriture-poisonous_potato` | objets | réussi |  |
| `nourriture-porkchop` | objets | réussi |  |
| `nourriture-potato` | objets | réussi |  |
| `nourriture-plante-potato` | objets | réussi |  |
| `nourriture-pufferfish` | objets | réussi |  |
| `nourriture-pumpkin_pie` | objets | réussi |  |
| `nourriture-rabbit` | objets | réussi |  |
| `nourriture-rabbit_stew` | objets | réussi |  |
| `nourriture-rotten_flesh` | objets | réussi |  |
| `nourriture-salmon` | objets | réussi |  |
| `nourriture-spider_eye` | objets | réussi |  |
| `nourriture-suspicious_stew` | objets | **échoué** | MobEffect : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs (2 écarts) |
| `nourriture-sweet_berries` | objets | réussi |  |
| `nourriture-plante-sweet_berries` | objets | réussi |  |
| `nourriture-tropical_fish` | objets | réussi |  |
| `graine-beetroot_seeds` | objets | réussi |  |
| `graine-melon_seeds` | objets | réussi |  |
| `graine-pitcher_pod` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:farmland[moisturized_amount=0]", mc-rs = "2 199 0 minecraft:dirt" |
| `graine-pumpkin_seeds` | objets | réussi |  |
| `graine-torchflower_seeds` | objets | réussi |  |
| `graine-wheat_seeds` | objets | réussi |  |
| `lance-copper_spear` | objets | réussi |  |
| `lance-diamond_spear` | objets | réussi |  |
| `lance-golden_spear` | objets | réussi |  |
| `lance-iron_spear` | objets | réussi |  |
| `lance-netherite_spear` | objets | réussi |  |
| `lance-stone_spear` | objets | réussi |  |
| `lance-wooden_spear` | objets | réussi |  |
| `projectile-blue_egg` | objets | réussi |  |
| `projectile-brown_egg` | objets | réussi |  |
| `projectile-egg` | objets | réussi |  |
| `projectile-ender_eye` | objets | réussi |  |
| `projectile-ender_pearl` | objets | réussi |  |
| `projectile-experience_bottle` | objets | réussi |  |
| `projectile-ice_ball` | objets | **échoué** | entités créées : 1 valeur(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `projectile-lingering_potion` | objets | réussi |  |
| `projectile-snowball` | objets | réussi |  |
| `projectile-splash_potion` | objets | réussi |  |
| `projectile-wind_charge` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (12 écarts) |
| `armure-leather` | objets | réussi |  |
| `armure-chainmail` | objets | réussi |  |
| `armure-iron` | objets | réussi |  |
| `armure-golden` | objets | réussi |  |
| `armure-diamond` | objets | réussi |  |
| `armure-netherite` | objets | réussi |  |
| `armure-copper` | objets | réussi |  |
| `armure-autres` | objets | réussi |  |
| `equipement-de-monture-black_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-blue_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-brown_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-copper_horse_armor` | objets | réussi |  |
| `equipement-de-monture-copper_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-cyan_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-diamond_horse_armor` | objets | réussi |  |
| `equipement-de-monture-diamond_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-golden_horse_armor` | objets | réussi |  |
| `equipement-de-monture-golden_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-gray_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-green_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue |
| `equipement-de-monture-iron_horse_armor` | objets | réussi |  |
| `equipement-de-monture-iron_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-leather_horse_armor` | objets | réussi |  |
| `equipement-de-monture-light_blue_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-light_gray_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-lime_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-magenta_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-netherite_horse_armor` | objets | réussi |  |
| `equipement-de-monture-netherite_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-orange_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-pink_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue |
| `equipement-de-monture-purple_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-red_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-saddle` | objets | réussi |  |
| `equipement-de-monture-white_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `equipement-de-monture-wolf_armor` | objets | **échoué** | inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:bone x60", mc-rs = "fenêtre 0, slot 1 : minecraft:bone x63" |
| `equipement-de-monture-yellow_harness` | objets | **échoué** | mc-rs : clic : aucune entité minecraft:happy_ghast connue (5 écarts) |
| `outil-brush` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:suspicious_sand[brushed_progress=1,hanging=1]", mc-rs = "2 200 0 minecraft:suspicious_sand[brushed_progress=0,hanging=1]" (3 écarts) |
| `outil-copper_axe` | objets | réussi |  |
| `outil-copper_hoe` | objets | réussi |  |
| `outil-copper_pickaxe` | objets | réussi |  |
| `outil-copper_shovel` | objets | réussi |  |
| `outil-diamond_axe` | objets | réussi |  |
| `outil-diamond_hoe` | objets | réussi |  |
| `outil-diamond_pickaxe` | objets | réussi |  |
| `outil-diamond_shovel` | objets | réussi |  |
| `outil-flint_and_steel` | objets | réussi |  |
| `outil-golden_axe` | objets | réussi |  |
| `outil-golden_hoe` | objets | réussi |  |
| `outil-golden_pickaxe` | objets | réussi |  |
| `outil-golden_shovel` | objets | réussi |  |
| `outil-iron_axe` | objets | réussi |  |
| `outil-iron_hoe` | objets | réussi |  |
| `outil-iron_pickaxe` | objets | réussi |  |
| `outil-iron_shovel` | objets | réussi |  |
| `outil-netherite_axe` | objets | réussi |  |
| `outil-netherite_hoe` | objets | réussi |  |
| `outil-netherite_pickaxe` | objets | réussi |  |
| `outil-netherite_shovel` | objets | réussi |  |
| `outil-shears` | objets | réussi |  |
| `outil-stone_axe` | objets | réussi |  |
| `outil-stone_hoe` | objets | réussi |  |
| `outil-stone_pickaxe` | objets | réussi |  |
| `outil-stone_shovel` | objets | réussi |  |
| `outil-wooden_axe` | objets | réussi |  |
| `outil-wooden_hoe` | objets | réussi |  |
| `outil-wooden_pickaxe` | objets | réussi |  |
| `outil-wooden_shovel` | objets | réussi |  |
| `arme-bow` | objets | réussi |  |
| `arme-copper_sword` | objets | réussi |  |
| `arme-crossbow` | objets | **échoué** | LevelSoundEvent : (liste) : 6 élément(s) chez BDS, 4 chez mc-rs (3 écarts) |
| `arme-diamond_sword` | objets | réussi |  |
| `arme-golden_sword` | objets | réussi |  |
| `arme-iron_sword` | objets | réussi |  |
| `arme-mace` | objets | réussi |  |
| `arme-netherite_sword` | objets | réussi |  |
| `arme-shield` | objets | réussi |  |
| `arme-stone_sword` | objets | réussi |  |
| `arme-trident` | objets | **échoué** | LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs (4 écarts) |
| `arme-wooden_sword` | objets | réussi |  |
| `seau-axolotl_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-bucket` | objets | réussi |  |
| `seau-cod_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-lava_bucket` | objets | réussi |  |
| `seau-milk_bucket` | objets | réussi |  |
| `seau-powder_snow_bucket` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:powder_snow", mc-rs = "2 199 0 minecraft:air" (4 écarts) |
| `seau-pufferfish_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-salmon_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-sulfur_cube_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (7 écarts) |
| `seau-tadpole_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-tropical_fish_bucket` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (9 écarts) |
| `seau-water_bucket` | objets | réussi |  |
| `pose-d-entite-acacia_boat` | objets | réussi |  |
| `pose-d-entite-acacia_chest_boat` | objets | réussi |  |
| `pose-d-entite-armor_stand` | objets | réussi |  |
| `pose-d-entite-bamboo_chest_raft` | objets | réussi |  |
| `pose-d-entite-bamboo_raft` | objets | réussi |  |
| `pose-d-entite-birch_boat` | objets | réussi |  |
| `pose-d-entite-birch_chest_boat` | objets | réussi |  |
| `pose-d-entite-black_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-blue_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-brown_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-cherry_boat` | objets | réussi |  |
| `pose-d-entite-cherry_chest_boat` | objets | réussi |  |
| `pose-d-entite-chest_minecart` | objets | réussi |  |
| `pose-d-entite-command_block_minecart` | objets | réussi |  |
| `pose-d-entite-cyan_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-dark_oak_boat` | objets | réussi |  |
| `pose-d-entite-dark_oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-end_crystal` | objets | réussi |  |
| `pose-d-entite-gray_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-green_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-hopper_minecart` | objets | réussi |  |
| `pose-d-entite-jungle_boat` | objets | réussi |  |
| `pose-d-entite-jungle_chest_boat` | objets | réussi |  |
| `pose-d-entite-light_blue_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-light_gray_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-lime_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-magenta_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-mangrove_boat` | objets | réussi |  |
| `pose-d-entite-mangrove_chest_boat` | objets | réussi |  |
| `pose-d-entite-minecart` | objets | réussi |  |
| `pose-d-entite-oak_boat` | objets | réussi |  |
| `pose-d-entite-oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-orange_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-painting` | objets | réussi |  |
| `pose-d-entite-pale_oak_boat` | objets | réussi |  |
| `pose-d-entite-pale_oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-pink_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-poplar_boat` | objets | réussi |  |
| `pose-d-entite-poplar_chest_boat` | objets | réussi |  |
| `pose-d-entite-purple_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-red_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-spruce_boat` | objets | réussi |  |
| `pose-d-entite-spruce_chest_boat` | objets | réussi |  |
| `pose-d-entite-tnt_minecart` | objets | réussi |  |
| `pose-d-entite-white_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-d-entite-yellow_cushion` | objets | **échoué** | AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (8 écarts) |
| `pose-de-bloc-acacia_sign` | objets | réussi |  |
| `pose-de-bloc-bamboo_sign` | objets | réussi |  |
| `pose-de-bloc-banner` | objets | réussi |  |
| `pose-de-bloc-birch_sign` | objets | réussi |  |
| `pose-de-bloc-cherry_sign` | objets | réussi |  |
| `pose-de-bloc-cocoa_beans` | objets | réussi |  |
| `pose-de-bloc-comparator` | objets | réussi |  |
| `pose-de-bloc-crimson_sign` | objets | réussi |  |
| `pose-de-bloc-dark_oak_sign` | objets | réussi |  |
| `pose-de-bloc-jungle_sign` | objets | réussi |  |
| `pose-de-bloc-mangrove_sign` | objets | réussi |  |
| `pose-de-bloc-oak_sign` | objets | réussi |  |
| `pose-de-bloc-pale_oak_sign` | objets | réussi |  |
| `pose-de-bloc-poplar_sign` | objets | réussi |  |
| `pose-de-bloc-redstone` | objets | réussi |  |
| `pose-de-bloc-repeater` | objets | réussi |  |
| `pose-de-bloc-spruce_sign` | objets | réussi |  |
| `pose-de-bloc-string` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:trip_wire[attached_bit=0,disarmed_bit=0,minecraft:connection_east=0,minecraft:connection_north=0,minecraft:connection_south=0,minecraft:connection_west=0,pow… |
| `pose-de-bloc-sugar_cane` | objets | réussi |  |
| `pose-de-bloc-warped_sign` | objets | réussi |  |
| `disque-music_disc_11` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_13` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_5` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_blocks` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_bounce` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_cat` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_chirp` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_creator` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_creator_music_box` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_far` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_flurry` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_lava_chicken` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_mall` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_mellohi` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_otherside` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_pigstep` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_precipice` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_relic` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_stal` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_strad` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_tears` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_wait` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `disque-music_disc_ward` | objets | **échoué** | tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `teinture-black_dye` | objets | réussi |  |
| `teinture-blue_dye` | objets | réussi |  |
| `teinture-brown_dye` | objets | réussi |  |
| `teinture-cyan_dye` | objets | réussi |  |
| `teinture-gray_dye` | objets | réussi |  |
| `teinture-green_dye` | objets | réussi |  |
| `teinture-light_blue_dye` | objets | réussi |  |
| `teinture-light_gray_dye` | objets | réussi |  |
| `teinture-lime_dye` | objets | réussi |  |
| `teinture-magenta_dye` | objets | réussi |  |
| `teinture-orange_dye` | objets | réussi |  |
| `teinture-pink_dye` | objets | réussi |  |
| `teinture-purple_dye` | objets | réussi |  |
| `teinture-red_dye` | objets | réussi |  |
| `teinture-white_dye` | objets | réussi |  |
| `teinture-yellow_dye` | objets | réussi |  |
| `sur-entite-carrot_on_a_stick` | objets | **échoué** | SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |
| `sur-entite-lead` | objets | **échoué** | drapeau tenu en laisse du pig : [0].EntityMetadata.0 : 0 élément(s) chez BDS, 1 chez mc-rs (4 écarts) |
| `sur-entite-name_tag` | objets | réussi |  |
| `sur-entite-warped_fungus_on_a_stick` | objets | **échoué** | SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (8 écarts) |
| `sur-bloc-bone_meal` | objets | réussi |  |
| `sur-bloc-compass` | objets | **échoué** | LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (3 écarts) |
| `sur-bloc-fire_charge` | objets | réussi |  |
| `sur-bloc-firework_rocket` | objets | réussi |  |
| `sur-bloc-glass_bottle` | objets | réussi |  |
| `sur-bloc-glow_ink_sac` | objets | réussi |  |
| `sur-bloc-honeycomb` | objets | réussi |  |
| `sur-bloc-ink_sac` | objets | réussi |  |
| `sur-bloc-ominous_trial_key` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"active\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",omin… (3 écarts) |
| `sur-bloc-trial_key` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"ejecting\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",om… (6 écarts) |
| `dans-le-vide-empty_map` | objets | **échoué** | LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs (3 écarts) |
| `dans-le-vide-fishing_rod` | objets | **échoué** | LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |
| `dans-le-vide-goat_horn` | objets | réussi |  |
| `dans-le-vide-ominous_bottle` | objets | **échoué** | MobEffect : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `dans-le-vide-potion` | objets | réussi |  |
| `dans-le-vide-spyglass` | objets | réussi |  |
| `dans-le-vide-totem_of_undying` | objets | réussi |  |

### Détail des écarts

#### `objets/pile-02`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : baked_potato, bamboo_chest_raft, bamboo_raft, bamboo_sign, banner, beef, beetroot_seeds, beetroot_soup, birch_boat, birch_chest_boat, birch_sign, black_bundle.

```text
inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:black_bundle x1 (nbt map[bundle_id:0])", mc-rs = "fenêtre 0, slot 19 : minecraft:black_bundle x1"
inventaire : [20] : BDS = "fenêtre 0, slot 20 : minecraft:black_bundle x1 (nbt map[bundle_id:1])", mc-rs = "fenêtre 0, slot 20 : minecraft:black_bundle x1"
```

#### `objets/pile-03`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : black_cushion, black_dye, black_harness, blade_pottery_sherd, blaze_powder, blaze_rod, blue_bundle, blue_cushion, blue_dye, blue_egg, blue_harness, bolt_armor_trim_smithing_template.

```text
inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:blue_bundle x1 (nbt map[bundle_id:2])", mc-rs = "fenêtre 0, slot 8 : minecraft:blue_bundle x1"
inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:blue_bundle x1 (nbt map[bundle_id:3])", mc-rs = "fenêtre 0, slot 9 : minecraft:blue_bundle x1"
```

#### `objets/pile-04`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : bone, bone_meal, book, bordure_indented_banner_pattern, bow, bowl, bread, breeze_rod, brewer_pottery_sherd, brick, brown_bundle, brown_cushion.

```text
inventaire : [12] : BDS = "fenêtre 0, slot 12 : minecraft:brown_bundle x1 (nbt map[bundle_id:4])", mc-rs = "fenêtre 0, slot 12 : minecraft:brown_bundle x1"
inventaire : [13] : BDS = "fenêtre 0, slot 13 : minecraft:brown_bundle x1 (nbt map[bundle_id:5])", mc-rs = "fenêtre 0, slot 13 : minecraft:brown_bundle x1"
```

#### `objets/pile-05`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : brown_dye, brown_egg, brown_harness, brush, bucket, bundle, burn_pottery_sherd, carrot, carrot_on_a_stick, chainmail_boots, chainmail_chestplate, chainmail_helmet.

```text
inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:bundle x1 (nbt map[bundle_id:6])", mc-rs = "fenêtre 0, slot 9 : minecraft:bundle x1"
inventaire : [10] : BDS = "fenêtre 0, slot 10 : minecraft:bundle x1 (nbt map[bundle_id:7])", mc-rs = "fenêtre 0, slot 10 : minecraft:bundle x1"
```

#### `objets/pile-09`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : copper_pickaxe, copper_shovel, copper_spear, copper_sword, creeper_banner_pattern, crimson_sign, crossbow, cyan_bundle, cyan_cushion, cyan_dye, cyan_harness, danger_pottery_sherd.

```text
inventaire : [14] : BDS = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1 (nbt map[bundle_id:8])", mc-rs = "fenêtre 0, slot 14 : minecraft:cyan_bundle x1"
inventaire : [15] : BDS = "fenêtre 0, slot 15 : minecraft:cyan_bundle x1 (nbt map[bundle_id:9])", mc-rs = "fenêtre 0, slot 15 : minecraft:cyan_bundle x1"
```

#### `objets/pile-13`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : filled_map, fire_charge, firework_rocket, firework_star, fishing_rod, flint, flint_and_steel, flow_armor_trim_smithing_template, flow_banner_pattern, flow_pottery_sherd, flower_banner_pattern, friend_pottery_sherd.

```text
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:filled_map x17 (nbt map[map_uuid:-4294967294])", mc-rs = "fenêtre 0, slot 0 : minecraft:filled_map x17"
inventaire : [2] : BDS = "fenêtre 0, slot 2 : minecraft:firework_rocket x17 (nbt map[Fireworks:map[Explosions:[] Flight:1]])", mc-rs = "fenêtre 0, slot 2 : minecraft:firework_rocket x17"
inventaire : [3] : BDS = "fenêtre 0, slot 3 : minecraft:firework_star x17 (nbt map[FireworksItem:map[FireworkColor:[0] FireworkFade:[] FireworkFlicker:0 FireworkTrail:0 FireworkType:0] customColor:-14869215])", mc-rs = "fenêtre 0, slot 3 : minecraft:firework_star x17"
```

#### `objets/pile-16`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : gray_bundle, gray_cushion, gray_dye, gray_harness, green_bundle, green_cushion, green_dye, green_harness, gunpowder, guster_banner_pattern, guster_pottery_sherd, heart_of_the_sea.

```text
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:gray_bundle x1 (nbt map[bundle_id:10])", mc-rs = "fenêtre 0, slot 0 : minecraft:gray_bundle x1"
inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:gray_bundle x1 (nbt map[bundle_id:11])", mc-rs = "fenêtre 0, slot 1 : minecraft:gray_bundle x1"
inventaire : [7] : BDS = "fenêtre 0, slot 7 : minecraft:green_bundle x1 (nbt map[bundle_id:12])", mc-rs = "fenêtre 0, slot 7 : minecraft:green_bundle x1"
inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:green_bundle x1 (nbt map[bundle_id:13])", mc-rs = "fenêtre 0, slot 8 : minecraft:green_bundle x1"
```

#### `objets/pile-19`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : jungle_chest_boat, jungle_sign, lapis_lazuli, lava_bucket, lead, leather, leather_boots, leather_chestplate, leather_helmet, leather_horse_armor, leather_leggings, light_blue_bundle.

```text
inventaire : [19] : BDS = "fenêtre 0, slot 19 : minecraft:light_blue_bundle x1 (nbt map[bundle_id:14])", mc-rs = "fenêtre 0, slot 19 : minecraft:light_blue_bundle x1"
inventaire : [20] : BDS = "fenêtre 0, slot 20 : minecraft:light_blue_bundle x1 (nbt map[bundle_id:15])", mc-rs = "fenêtre 0, slot 20 : minecraft:light_blue_bundle x1"
```

#### `objets/pile-20`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : light_blue_cushion, light_blue_dye, light_blue_harness, light_gray_bundle, light_gray_cushion, light_gray_dye, light_gray_harness, lime_bundle, lime_cushion, lime_dye, lime_harness, lingering_potion.

```text
inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1 (nbt map[bundle_id:16])", mc-rs = "fenêtre 0, slot 5 : minecraft:light_gray_bundle x1"
inventaire : [6] : BDS = "fenêtre 0, slot 6 : minecraft:light_gray_bundle x1 (nbt map[bundle_id:17])", mc-rs = "fenêtre 0, slot 6 : minecraft:light_gray_bundle x1"
inventaire : [12] : BDS = "fenêtre 0, slot 12 : minecraft:lime_bundle x1 (nbt map[bundle_id:18])", mc-rs = "fenêtre 0, slot 12 : minecraft:lime_bundle x1"
inventaire : [13] : BDS = "fenêtre 0, slot 13 : minecraft:lime_bundle x1 (nbt map[bundle_id:19])", mc-rs = "fenêtre 0, slot 13 : minecraft:lime_bundle x1"
```

#### `objets/pile-21`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : lodestone_compass, mace, magenta_bundle, magenta_cushion, magenta_dye, magenta_harness, magma_cream, mangrove_boat, mangrove_chest_boat, mangrove_sign, melon_seeds, melon_slice.

```text
inventaire : [3] : BDS = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1 (nbt map[bundle_id:20])", mc-rs = "fenêtre 0, slot 3 : minecraft:magenta_bundle x1"
inventaire : [4] : BDS = "fenêtre 0, slot 4 : minecraft:magenta_bundle x1 (nbt map[bundle_id:21])", mc-rs = "fenêtre 0, slot 4 : minecraft:magenta_bundle x1"
```

#### `objets/pile-26`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : netherite_upgrade_smithing_template, oak_boat, oak_chest_boat, oak_sign, ominous_bottle, ominous_trial_key, orange_bundle, orange_cushion, orange_dye, orange_harness, painting, pale_oak_boat.

```text
inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:orange_bundle x1 (nbt map[bundle_id:22])", mc-rs = "fenêtre 0, slot 9 : minecraft:orange_bundle x1"
inventaire : [10] : BDS = "fenêtre 0, slot 10 : minecraft:orange_bundle x1 (nbt map[bundle_id:23])", mc-rs = "fenêtre 0, slot 10 : minecraft:orange_bundle x1"
```

#### `objets/pile-27`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : pale_oak_chest_boat, pale_oak_sign, paper, phantom_membrane, piglin_banner_pattern, pink_bundle, pink_cushion, pink_dye, pink_harness, pitcher_pod, plenty_pottery_sherd, poisonous_potato.

```text
inventaire : [8] : BDS = "fenêtre 0, slot 8 : minecraft:pink_bundle x1 (nbt map[bundle_id:24])", mc-rs = "fenêtre 0, slot 8 : minecraft:pink_bundle x1"
inventaire : [9] : BDS = "fenêtre 0, slot 9 : minecraft:pink_bundle x1 (nbt map[bundle_id:25])", mc-rs = "fenêtre 0, slot 9 : minecraft:pink_bundle x1"
```

#### `objets/pile-29`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : pufferfish_bucket, pumpkin_pie, pumpkin_seeds, purple_bundle, purple_cushion, purple_dye, purple_harness, quartz, rabbit, rabbit_foot, rabbit_hide, rabbit_stew.

```text
inventaire : [4] : BDS = "fenêtre 0, slot 4 : minecraft:purple_bundle x1 (nbt map[bundle_id:26])", mc-rs = "fenêtre 0, slot 4 : minecraft:purple_bundle x1"
inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:purple_bundle x1 (nbt map[bundle_id:27])", mc-rs = "fenêtre 0, slot 5 : minecraft:purple_bundle x1"
```

#### `objets/pile-30`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : raiser_armor_trim_smithing_template, raw_copper, raw_gold, raw_iron, recovery_compass, red_bundle, red_cushion, red_dye, red_harness, redstone, repeater, resin_brick.

```text
inventaire : [5] : BDS = "fenêtre 0, slot 5 : minecraft:red_bundle x1 (nbt map[bundle_id:28])", mc-rs = "fenêtre 0, slot 5 : minecraft:red_bundle x1"
inventaire : [6] : BDS = "fenêtre 0, slot 6 : minecraft:red_bundle x1 (nbt map[bundle_id:29])", mc-rs = "fenêtre 0, slot 6 : minecraft:red_bundle x1"
```

#### `objets/pile-35`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : tropical_fish_bucket, turtle_helmet, turtle_scute, vex_armor_trim_smithing_template, ward_armor_trim_smithing_template, warped_fungus_on_a_stick, warped_sign, water_bucket, wayfinder_armor_trim_smithing_template, wheat_seeds, white_bundle, white_cushion.

```text
inventaire : [15] : BDS = "fenêtre 0, slot 15 : minecraft:white_bundle x1 (nbt map[bundle_id:30])", mc-rs = "fenêtre 0, slot 15 : minecraft:white_bundle x1"
inventaire : [16] : BDS = "fenêtre 0, slot 16 : minecraft:white_bundle x1 (nbt map[bundle_id:31])", mc-rs = "fenêtre 0, slot 16 : minecraft:white_bundle x1"
```

#### `objets/pile-37`

Pile reçue par /give, deux objets pour ceux qui ne s'empilent pas, 17 pour les autres : yellow_bundle, yellow_cushion, yellow_dye, yellow_harness.

```text
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1 (nbt map[bundle_id:32])", mc-rs = "fenêtre 0, slot 0 : minecraft:yellow_bundle x1"
inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:yellow_bundle x1 (nbt map[bundle_id:33])", mc-rs = "fenêtre 0, slot 1 : minecraft:yellow_bundle x1"
```

#### `objets/ramassage-04`

Objets jetés devant le joueur d'une seule demande de pile, puis ramassés : disc_fragment_5, dragon_breath, dune_armor_trim_smithing_template, echo_shard, emerald, enchanted_book, explorer_pottery_sherd, eye_armor_trim_smithing_template, feather.

```text
inventaire : (liste) : 9 élément(s) chez BDS, 8 chez mc-rs
inventaire : [7] : BDS = "fenêtre 0, slot 7 : minecraft:eye_armor_trim_smithing_template x1", mc-rs = "fenêtre 0, slot 8 : minecraft:feather x1"
inventaire : [8] : seulement chez BDS : "fenêtre 0, slot 8 : minecraft:feather x1"
```

#### `objets/ramassage-05`

Objets jetés devant le joueur d'une seule demande de pile, puis ramassés : fermented_spider_eye, field_masoned_banner_pattern, firework_star, flint, flow_armor_trim_smithing_template, flow_banner_pattern, flow_pottery_sherd, flower_banner_pattern, friend_pottery_sherd.

```text
objets au sol : [2].Item.Stack.NBTData.compound.FireworksItem : absent chez mc-rs, BDS = {"compound":{"FireworkColor":{"byte_array":[0]},"FireworkFade":{"byte_array":[]},"FireworkFlicker":{"byte":0},"FireworkTrail":{"byte":0},"FireworkType":{"byte":0}}}
objets au sol : [2].Item.Stack.NBTData.compound.customColor : absent chez mc-rs, BDS = {"int":-14869215}
inventaire : [2] : BDS = "fenêtre 0, slot 2 : minecraft:firework_star x1 (nbt map[FireworksItem:map[FireworkColor:[0] FireworkFade:[] FireworkFlicker:0 FireworkTrail:0 FireworkType:0] customColor:-14869215])", mc-rs = "fenêtre 0, slot 2 : minecraft:firework_star x1"
```

#### `objets/ramassage-13`

Objets jetés devant le joueur d'une seule demande de pile, puis ramassés : ward_armor_trim_smithing_template, wayfinder_armor_trim_smithing_template, wild_armor_trim_smithing_template, clock, filled_map, lodestone_compass, recovery_compass, writable_book.

```text
objets au sol : [1].Item.Stack.NBTData.compound.map_uuid : absent chez mc-rs, BDS = {"long":-4294967181}
inventaire : [4] : BDS = "fenêtre 0, slot 4 : minecraft:filled_map x1 (nbt map[map_uuid:-4294967181])", mc-rs = "fenêtre 0, slot 4 : minecraft:filled_map x1"
```

#### `objets/nourriture-plante-glow_berries`

glow_berries planté sous la pierre en (2, 202, 0) : bloc posé, objet retiré.

```text
blocs [1 198 -1] → [3 202 1] : [23] : BDS = "2 201 0 minecraft:cave_vines[growing_plant_age=12]", mc-rs = "2 201 0 minecraft:cave_vines[growing_plant_age=0]"
```

#### `objets/nourriture-suspicious_stew`

suspicious_stew mangé ou bu après 8 s de faim au niveau 256, qui vident la jauge et la saturation (1,28 d'épuisement par tick, 160 au plus à dépenser) : faim, saturation, effets reçus, objet rendu.

```text
MobEffect : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
MobEffect : [1] : seulement chez BDS : {"Amplifier":0,"Duration":100,"EffectType":16,"Operation":2}
```

#### `objets/graine-pitcher_pod`

pitcher_pod planté sur farmland : bloc posé, objet retiré.

```text
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:farmland[moisturized_amount=0]", mc-rs = "2 199 0 minecraft:dirt"
```

#### `objets/projectile-ice_ball`

ice_ball lancé d'un clic dans le vide, regard 10° au-dessus de l'horizon : entité créée, son, objet retiré.

```text
entités créées : 1 valeur(s) chez BDS, 0 chez mc-rs
entités créées : seulement chez BDS : {"EntityType":"minecraft:ice_ball"}
LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"disappeared"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"reappeared"}
LevelSoundEvent : [2] : seulement chez BDS : {"SoundType":"throw"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:ice_ball x1"
```

#### `objets/projectile-wind_charge`

wind_charge lancé d'un clic dans le vide, regard 10° au-dessus de l'horizon : entité créée, son, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:wind_charge_projectile"}
AddActor minecraft:wind_charge_projectile, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:wind_charge_projectile, position : [0] : seulement chez BDS : {"Position":[0.5,201.52000427246094,0.5]}
AddActor minecraft:wind_charge_projectile, vitesse : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:wind_charge_projectile, vitesse : [0] : seulement chez BDS : {"Velocity":[-0.009407371282577515,0.3775382936000824,2.2575924396514893]}
LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"disappeared"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"reappeared"}
LevelSoundEvent : [2] : seulement chez BDS : {"SoundType":"throw"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:wind_charge x1"
```

#### `objets/equipement-de-monture-black_harness`

black_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:black_harness x1"
```

#### `objets/equipement-de-monture-blue_harness`

blue_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:blue_harness x1"
```

#### `objets/equipement-de-monture-brown_harness`

brown_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:brown_harness x1"
```

#### `objets/equipement-de-monture-cyan_harness`

cyan_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:cyan_harness x1"
```

#### `objets/equipement-de-monture-gray_harness`

gray_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:gray_harness x1"
```

#### `objets/equipement-de-monture-green_harness`

green_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
```

#### `objets/equipement-de-monture-light_blue_harness`

light_blue_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:light_blue_harness x1"
```

#### `objets/equipement-de-monture-light_gray_harness`

light_gray_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:light_gray_harness x1"
```

#### `objets/equipement-de-monture-lime_harness`

lime_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:lime_harness x1"
```

#### `objets/equipement-de-monture-magenta_harness`

magenta_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:magenta_harness x1"
```

#### `objets/equipement-de-monture-orange_harness`

orange_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:orange_harness x1"
```

#### `objets/equipement-de-monture-pink_harness`

pink_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
```

#### `objets/equipement-de-monture-purple_harness`

purple_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:purple_harness x1"
```

#### `objets/equipement-de-monture-red_harness`

red_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:red_harness x1"
```

#### `objets/equipement-de-monture-white_harness`

white_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:white_harness x1"
```

#### `objets/equipement-de-monture-wolf_armor`

wolf_armor mis à un wolf (/summon wolf 2.5 200 0.5) : équipement envoyé, objet retiré.

```text
inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:bone x60", mc-rs = "fenêtre 0, slot 1 : minecraft:bone x63"
```

#### `objets/equipement-de-monture-yellow_harness`

yellow_harness mis à un happy_ghast (/summon happy_ghast 5.5 200 0.5) : équipement envoyé, objet retiré.

```text
mc-rs : clic : aucune entité minecraft:happy_ghast connue
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"armor.equip_generic"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:yellow_harness x1"
```

#### `objets/outil-brush`

Pinceau passé une fois sur du sable suspect.

```text
blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:suspicious_sand[brushed_progress=1,hanging=1]", mc-rs = "2 200 0 minecraft:suspicious_sand[brushed_progress=0,hanging=1]"
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"brush"}
```

#### `objets/arme-crossbow`

Arbalète chargée 1,6 s, puis tir d'un second clic : flèche, sons, usure.

```text
LevelSoundEvent : (liste) : 6 élément(s) chez BDS, 4 chez mc-rs
LevelSoundEvent : [4] : seulement chez BDS : {"SoundType":"disappeared"}
LevelSoundEvent : [5] : seulement chez BDS : {"SoundType":"reappeared"}
```

#### `objets/arme-trident`

Trident tenu 1 s puis lancé : trident lancé, son, objet retiré.

```text
LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
LevelSoundEvent : [0].SoundType : BDS = "disappeared", mc-rs = "item.trident.throw"
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"item.trident.throw"}
LevelSoundEvent : [2] : seulement chez BDS : {"SoundType":"reappeared"}
```

#### `objets/seau-axolotl_bucket`

axolotl_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:axolotl"}
AddActor minecraft:axolotl, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:axolotl, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.water"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:axolotl_bucket x1"
```

#### `objets/seau-cod_bucket`

cod_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cod"}
AddActor minecraft:cod, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cod, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.fish"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:cod_bucket x1"
```

#### `objets/seau-powder_snow_bucket`

powder_snow_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:powder_snow", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.powder_snow"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:powder_snow_bucket x1"
```

#### `objets/seau-pufferfish_bucket`

pufferfish_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:pufferfish"}
AddActor minecraft:pufferfish, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:pufferfish, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.fish"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:pufferfish_bucket x1"
```

#### `objets/seau-salmon_bucket`

salmon_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:salmon"}
AddActor minecraft:salmon, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:salmon, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.fish"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:salmon_bucket x1"
```

#### `objets/seau-sulfur_cube_bucket`

sulfur_cube_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:sulfur_cube"}
AddActor minecraft:sulfur_cube, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:sulfur_cube, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.land_animal"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:sulfur_cube_bucket x1"
```

#### `objets/seau-tadpole_bucket`

tadpole_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:tadpole"}
AddActor minecraft:tadpole, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:tadpole, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.water"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:tadpole_bucket x1"
```

#### `objets/seau-tropical_fish_bucket`

tropical_fish_bucket vidé dans un trou d'un bloc en [2, 199, 0] : bloc posé, entité, seau rendu.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:tropicalfish"}
AddActor minecraft:tropicalfish, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:tropicalfish, position : [0] : seulement chez BDS : {"Position":[2.5,199,0.5]}
blocs [1 198 -1] → [3 202 1] : [21] : BDS = "2 199 0 minecraft:water[liquid_depth=0]", mc-rs = "2 199 0 minecraft:air"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"bucket.empty.fish"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:bucket x1", mc-rs = "fenêtre 0, slot 0 : minecraft:tropical_fish_bucket x1"
```

#### `objets/pose-d-entite-black_cushion`

black_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:black_cushion x1"
```

#### `objets/pose-d-entite-blue_cushion`

blue_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:blue_cushion x1"
```

#### `objets/pose-d-entite-brown_cushion`

brown_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:brown_cushion x1"
```

#### `objets/pose-d-entite-cyan_cushion`

cyan_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:cyan_cushion x1"
```

#### `objets/pose-d-entite-gray_cushion`

gray_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:gray_cushion x1"
```

#### `objets/pose-d-entite-green_cushion`

green_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:green_cushion x1"
```

#### `objets/pose-d-entite-light_blue_cushion`

light_blue_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:light_blue_cushion x1"
```

#### `objets/pose-d-entite-light_gray_cushion`

light_gray_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:light_gray_cushion x1"
```

#### `objets/pose-d-entite-lime_cushion`

lime_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:lime_cushion x1"
```

#### `objets/pose-d-entite-magenta_cushion`

magenta_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:magenta_cushion x1"
```

#### `objets/pose-d-entite-orange_cushion`

orange_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:orange_cushion x1"
```

#### `objets/pose-d-entite-pink_cushion`

pink_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:pink_cushion x1"
```

#### `objets/pose-d-entite-purple_cushion`

purple_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:purple_cushion x1"
```

#### `objets/pose-d-entite-red_cushion`

red_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:red_cushion x1"
```

#### `objets/pose-d-entite-white_cushion`

white_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:white_cushion x1"
```

#### `objets/pose-d-entite-yellow_cushion`

yellow_cushion posé sur la pierre : entité créée, objet retiré.

```text
AddActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:cushion"}
AddActor minecraft:cushion, position : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
AddActor minecraft:cushion, position : [0] : seulement chez BDS : {"Position":[2.5,200,0.5]}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"spawn"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:yellow_cushion x1"
```

#### `objets/pose-de-bloc-string`

string posé sur la pierre : bloc posé, son, objet retiré.

```text
blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:trip_wire[attached_bit=0,disarmed_bit=0,minecraft:connection_east=0,minecraft:connection_north=0,minecraft:connection_south=0,minecraft:connection_west=0,powered_bit=0,suspended_bit… (204 car.), mc-rs = "2 200 0 minecraft:trip_wire[attached_bit=0,disarmed_bit=0,minecraft:connection_east=0,minecraft:connection_north=0,minecraft:connection_south=0,minecraft:connection_west=0,powered_bit=0,suspended_bit… (204 car.)
```

#### `objets/disque-music_disc_11`

music_disc_11 posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_11 x1"
```

#### `objets/disque-music_disc_13`

music_disc_13 posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_13 x1"
```

#### `objets/disque-music_disc_5`

music_disc_5 posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_5 x1"
```

#### `objets/disque-music_disc_blocks`

music_disc_blocks posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_blocks x1"
```

#### `objets/disque-music_disc_bounce`

music_disc_bounce posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_bounce x1"
```

#### `objets/disque-music_disc_cat`

music_disc_cat posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_cat x1"
```

#### `objets/disque-music_disc_chirp`

music_disc_chirp posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_chirp x1"
```

#### `objets/disque-music_disc_creator`

music_disc_creator posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_creator x1"
```

#### `objets/disque-music_disc_creator_music_box`

music_disc_creator_music_box posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_creator_music_box x1"
```

#### `objets/disque-music_disc_far`

music_disc_far posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_far x1"
```

#### `objets/disque-music_disc_flurry`

music_disc_flurry posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_flurry x1"
```

#### `objets/disque-music_disc_lava_chicken`

music_disc_lava_chicken posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_lava_chicken x1"
```

#### `objets/disque-music_disc_mall`

music_disc_mall posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_mall x1"
```

#### `objets/disque-music_disc_mellohi`

music_disc_mellohi posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_mellohi x1"
```

#### `objets/disque-music_disc_otherside`

music_disc_otherside posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_otherside x1"
```

#### `objets/disque-music_disc_pigstep`

music_disc_pigstep posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_pigstep x1"
```

#### `objets/disque-music_disc_precipice`

music_disc_precipice posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_precipice x1"
```

#### `objets/disque-music_disc_relic`

music_disc_relic posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_relic x1"
```

#### `objets/disque-music_disc_stal`

music_disc_stal posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_stal x1"
```

#### `objets/disque-music_disc_strad`

music_disc_strad posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_strad x1"
```

#### `objets/disque-music_disc_tears`

music_disc_tears posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_tears x1"
```

#### `objets/disque-music_disc_wait`

music_disc_wait posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_wait x1"
```

#### `objets/disque-music_disc_ward`

music_disc_ward posé dans un juke-box : son du disque, objet retiré.

```text
tuile du juke-box : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
tuile du juke-box : [0] : seulement chez BDS : {"NBTData":{}}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:music_disc_ward x1"
```

#### `objets/sur-entite-carrot_on_a_stick`

pig sellé, monté, puis carrot_on_a_stick utilisé : monture, accélération, usure.

```text
SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
SetActorLink : [0] : seulement chez mc-rs : {"EntityLink":{"Type":1}}
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs
LevelSoundEvent : [0].SoundType : BDS = "saddle", mc-rs = "mount"
LevelSoundEvent : [1] : seulement chez mc-rs : {"SoundType":"saddle"}
```

#### `objets/sur-entite-lead`

lead utilisé sur un pig immobile : état du pig, objet retiré ou gardé.

```text
drapeau tenu en laisse du pig : [0].EntityMetadata.0 : 0 élément(s) chez BDS, 1 chez mc-rs
drapeau tenu en laisse du pig : [0].EntityMetadata.0[0] : seulement chez mc-rs : 30
inventaire : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
inventaire : [0] : seulement chez BDS : "fenêtre 0, slot 0 : minecraft:lead x1"
```

#### `objets/sur-entite-warped_fungus_on_a_stick`

strider sellé, monté, puis warped_fungus_on_a_stick utilisé : monture, accélération, usure.

```text
SetActorLink : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
SetActorLink : [0] : seulement chez mc-rs : {"EntityLink":{"Type":1}}
LevelSoundEvent : (liste) : 0 élément(s) chez BDS, 2 chez mc-rs
LevelSoundEvent : [0] : seulement chez mc-rs : {"SoundType":"mount"}
LevelSoundEvent : [1] : seulement chez mc-rs : {"SoundType":"saddle"}
inventaire : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:saddle x1", mc-rs = "fenêtre 0, slot 1 : minecraft:warped_fungus_on_a_stick x1 (nbt map[Damage:0])"
inventaire : [1] : seulement chez BDS : "fenêtre 0, slot 1 : minecraft:warped_fungus_on_a_stick x1 (nbt map[Damage:0])"
```

#### `objets/sur-bloc-compass`

Boussole liée à une magnétite. Blocs, sons et inventaire comparés.

```text
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"lodestone_compass.link_compass_to_lodestone"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:lodestone_compass x1 (nbt map[trackingHandle:1])", mc-rs = "fenêtre 0, slot 0 : minecraft:compass x1"
```

#### `objets/sur-bloc-ominous_trial_key`

ominous_trial_key insérée dans un coffre-fort (vault ["ominous"=true]). Blocs, sons et inventaire comparés.

```text
blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"active\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"inactive\"]"
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"vault.insert_item_fail"}
```

#### `objets/sur-bloc-trial_key`

trial_key insérée dans un coffre-fort (vault). Blocs, sons et inventaire comparés.

```text
blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"ejecting\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"inactive\"]"
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"vault.insert_item"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"vault.open_shutter"}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:trial_key x1"
```

#### `objets/dans-le-vide-empty_map`

empty_map utilisé dans le vide puis relâché.

```text
LevelSoundEvent : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"ui.cartography_table.take_result"}
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"vault.close_shutter"}
```

#### `objets/dans-le-vide-fishing_rod`

Ligne lancée puis ramenée : flotteur, sons, usure.

```text
LevelSoundEvent : (liste) : 3 élément(s) chez BDS, 1 chez mc-rs
LevelSoundEvent : [0].SoundType : BDS = "disappeared", mc-rs = "throw"
LevelSoundEvent : [1] : seulement chez BDS : {"SoundType":"reappeared"}
LevelSoundEvent : [2] : seulement chez BDS : {"SoundType":"throw"}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:fishing_rod x1 (nbt map[Damage:0])", mc-rs = "fenêtre 0, slot 0 : minecraft:fishing_rod x1 (nbt map[Damage:1])"
```

#### `objets/dans-le-vide-ominous_bottle`

ominous_bottle mangé ou bu après 8 s de faim au niveau 256, qui vident la jauge et la saturation (1,28 d'épuisement par tick, 160 au plus à dépenser) : faim, saturation, effets reçus, objet rendu.

```text
MobEffect : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
MobEffect : [0] : seulement chez BDS : {"Amplifier":0,"Duration":120000,"EffectType":28,"Operation":1}
inventaire : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
inventaire : [0] : seulement chez mc-rs : "fenêtre 0, slot 0 : minecraft:ominous_bottle x1"
```

<!-- parity:fin -->
