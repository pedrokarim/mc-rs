# Suite `objets` du banc de parité : résultats

Rapport de la suite `objets` (usage des objets), lancée seule, écrit par
`scripts\dev\bds_capture\bds-capture.exe parity -only objets -report dev-docs/inventaire/banc-objets.md`. La suite
est générée par `scripts/dev/items_usage_suite.py` à partir du classement de
[`objets.toml`](objets.toml) ; méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Usage
des objets ». `scripts/dev/inventory/build_inventory.py` lit ce tableau pour l'état des objets de l'inventaire.

Le 16 décembre 2026, la suite a tourné en neuf passes de 40 harnais (`-only` avec la liste des harnais, chaque passe
sous 10 minutes), fusionnées ici dans l'ordre de la suite. Deux passes sont reprises par une relance :
`pose-d-entite-painting` puis `pose-d-entite-pale_oak_boat` (échec isolé, un tableau ramassé après le `/clear`, que
la relance de la paire ne reproduit pas), et les trois harnais `sur-entite-*` après l'invocation forcée d'un adulte.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**335 harnais, 332 réussis, 3 échoués.**

### Suite `objets`

Usage des objets qui ne sont ni des blocs ni des œufs d'apparition, classés dans dev-docs/inventaire/objets.toml : pile reçue par /give pour tous, puis ramassage ou geste de leur catégorie (repas, plantation, lancer, port, outil, coup, seau, pose, disque, teinture, usage sur une entité, sur un bloc ou dans le vide). Le joueur, en survie, reste en (0,5 ; 200 ; 0,5) sur un sol de pierre. Généré par scripts/dev/items_usage_suite.py. Fichier : `harnesses/75-objets.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `pile-01` | objets | réussi |  |
| `pile-02` | objets | réussi |  |
| `pile-03` | objets | réussi |  |
| `pile-04` | objets | réussi |  |
| `pile-05` | objets | réussi |  |
| `pile-06` | objets | réussi |  |
| `pile-07` | objets | réussi |  |
| `pile-08` | objets | réussi |  |
| `pile-09` | objets | réussi |  |
| `pile-10` | objets | réussi |  |
| `pile-11` | objets | réussi |  |
| `pile-12` | objets | réussi |  |
| `pile-13` | objets | réussi |  |
| `pile-14` | objets | réussi |  |
| `pile-15` | objets | réussi |  |
| `pile-16` | objets | réussi |  |
| `pile-17` | objets | réussi |  |
| `pile-18` | objets | réussi |  |
| `pile-19` | objets | réussi |  |
| `pile-20` | objets | réussi |  |
| `pile-21` | objets | réussi |  |
| `pile-22` | objets | réussi |  |
| `pile-23` | objets | réussi |  |
| `pile-24` | objets | réussi |  |
| `pile-25` | objets | réussi |  |
| `pile-26` | objets | réussi |  |
| `pile-27` | objets | réussi |  |
| `pile-28` | objets | réussi |  |
| `pile-29` | objets | réussi |  |
| `pile-30` | objets | réussi |  |
| `pile-31` | objets | réussi |  |
| `pile-32` | objets | réussi |  |
| `pile-33` | objets | réussi |  |
| `pile-34` | objets | réussi |  |
| `pile-35` | objets | réussi |  |
| `pile-36` | objets | réussi |  |
| `pile-37` | objets | réussi |  |
| `ramassage-01` | objets | réussi |  |
| `ramassage-02` | objets | réussi |  |
| `ramassage-03` | objets | réussi |  |
| `ramassage-04` | objets | réussi |  |
| `ramassage-05` | objets | réussi |  |
| `ramassage-06` | objets | réussi |  |
| `ramassage-07` | objets | réussi |  |
| `ramassage-08` | objets | réussi |  |
| `ramassage-09` | objets | réussi |  |
| `ramassage-10` | objets | réussi |  |
| `ramassage-11` | objets | réussi |  |
| `ramassage-12` | objets | réussi |  |
| `ramassage-13` | objets | réussi |  |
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
| `nourriture-plante-glow_berries` | objets | réussi |  |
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
| `nourriture-suspicious_stew` | objets | réussi |  |
| `nourriture-sweet_berries` | objets | réussi |  |
| `nourriture-plante-sweet_berries` | objets | réussi |  |
| `nourriture-tropical_fish` | objets | réussi |  |
| `graine-beetroot_seeds` | objets | réussi |  |
| `graine-melon_seeds` | objets | réussi |  |
| `graine-pitcher_pod` | objets | réussi |  |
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
| `projectile-ice_ball` | objets | réussi |  |
| `projectile-lingering_potion` | objets | réussi |  |
| `projectile-snowball` | objets | réussi |  |
| `projectile-splash_potion` | objets | réussi |  |
| `projectile-wind_charge` | objets | réussi |  |
| `armure-leather` | objets | réussi |  |
| `armure-chainmail` | objets | réussi |  |
| `armure-iron` | objets | réussi |  |
| `armure-golden` | objets | réussi |  |
| `armure-diamond` | objets | réussi |  |
| `armure-netherite` | objets | réussi |  |
| `armure-copper` | objets | réussi |  |
| `armure-autres` | objets | réussi |  |
| `equipement-de-monture-black_harness` | objets | réussi |  |
| `equipement-de-monture-blue_harness` | objets | réussi |  |
| `equipement-de-monture-brown_harness` | objets | réussi |  |
| `equipement-de-monture-copper_horse_armor` | objets | réussi |  |
| `equipement-de-monture-copper_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-cyan_harness` | objets | réussi |  |
| `equipement-de-monture-diamond_horse_armor` | objets | réussi |  |
| `equipement-de-monture-diamond_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-golden_horse_armor` | objets | réussi |  |
| `equipement-de-monture-golden_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-gray_harness` | objets | réussi |  |
| `equipement-de-monture-green_harness` | objets | réussi |  |
| `equipement-de-monture-iron_horse_armor` | objets | réussi |  |
| `equipement-de-monture-iron_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-leather_horse_armor` | objets | réussi |  |
| `equipement-de-monture-light_blue_harness` | objets | réussi |  |
| `equipement-de-monture-light_gray_harness` | objets | réussi |  |
| `equipement-de-monture-lime_harness` | objets | réussi |  |
| `equipement-de-monture-magenta_harness` | objets | réussi |  |
| `equipement-de-monture-netherite_horse_armor` | objets | réussi |  |
| `equipement-de-monture-netherite_nautilus_armor` | objets | réussi |  |
| `equipement-de-monture-orange_harness` | objets | réussi |  |
| `equipement-de-monture-pink_harness` | objets | réussi |  |
| `equipement-de-monture-purple_harness` | objets | réussi |  |
| `equipement-de-monture-red_harness` | objets | réussi |  |
| `equipement-de-monture-saddle` | objets | réussi |  |
| `equipement-de-monture-white_harness` | objets | réussi |  |
| `equipement-de-monture-wolf_armor` | objets | réussi |  |
| `equipement-de-monture-yellow_harness` | objets | réussi |  |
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
| `arme-crossbow` | objets | réussi |  |
| `arme-diamond_sword` | objets | réussi |  |
| `arme-golden_sword` | objets | réussi |  |
| `arme-iron_sword` | objets | réussi |  |
| `arme-mace` | objets | réussi |  |
| `arme-netherite_sword` | objets | réussi |  |
| `arme-shield` | objets | réussi |  |
| `arme-stone_sword` | objets | réussi |  |
| `arme-trident` | objets | réussi |  |
| `arme-wooden_sword` | objets | réussi |  |
| `seau-axolotl_bucket` | objets | réussi |  |
| `seau-bucket` | objets | réussi |  |
| `seau-cod_bucket` | objets | réussi |  |
| `seau-lava_bucket` | objets | réussi |  |
| `seau-milk_bucket` | objets | réussi |  |
| `seau-powder_snow_bucket` | objets | réussi |  |
| `seau-pufferfish_bucket` | objets | réussi |  |
| `seau-salmon_bucket` | objets | réussi |  |
| `seau-sulfur_cube_bucket` | objets | réussi |  |
| `seau-tadpole_bucket` | objets | réussi |  |
| `seau-tropical_fish_bucket` | objets | réussi |  |
| `seau-water_bucket` | objets | réussi |  |
| `pose-d-entite-acacia_boat` | objets | réussi |  |
| `pose-d-entite-acacia_chest_boat` | objets | réussi |  |
| `pose-d-entite-armor_stand` | objets | réussi |  |
| `pose-d-entite-bamboo_chest_raft` | objets | réussi |  |
| `pose-d-entite-bamboo_raft` | objets | réussi |  |
| `pose-d-entite-birch_boat` | objets | réussi |  |
| `pose-d-entite-birch_chest_boat` | objets | réussi |  |
| `pose-d-entite-black_cushion` | objets | réussi |  |
| `pose-d-entite-blue_cushion` | objets | réussi |  |
| `pose-d-entite-brown_cushion` | objets | réussi |  |
| `pose-d-entite-cherry_boat` | objets | réussi |  |
| `pose-d-entite-cherry_chest_boat` | objets | réussi |  |
| `pose-d-entite-chest_minecart` | objets | réussi |  |
| `pose-d-entite-command_block_minecart` | objets | réussi |  |
| `pose-d-entite-cyan_cushion` | objets | réussi |  |
| `pose-d-entite-dark_oak_boat` | objets | réussi |  |
| `pose-d-entite-dark_oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-end_crystal` | objets | réussi |  |
| `pose-d-entite-gray_cushion` | objets | réussi |  |
| `pose-d-entite-green_cushion` | objets | réussi |  |
| `pose-d-entite-hopper_minecart` | objets | réussi |  |
| `pose-d-entite-jungle_boat` | objets | réussi |  |
| `pose-d-entite-jungle_chest_boat` | objets | réussi |  |
| `pose-d-entite-light_blue_cushion` | objets | réussi |  |
| `pose-d-entite-light_gray_cushion` | objets | réussi |  |
| `pose-d-entite-lime_cushion` | objets | réussi |  |
| `pose-d-entite-magenta_cushion` | objets | réussi |  |
| `pose-d-entite-mangrove_boat` | objets | réussi |  |
| `pose-d-entite-mangrove_chest_boat` | objets | réussi |  |
| `pose-d-entite-minecart` | objets | réussi |  |
| `pose-d-entite-oak_boat` | objets | réussi |  |
| `pose-d-entite-oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-orange_cushion` | objets | réussi |  |
| `pose-d-entite-painting` | objets | réussi |  |
| `pose-d-entite-pale_oak_boat` | objets | réussi |  |
| `pose-d-entite-pale_oak_chest_boat` | objets | réussi |  |
| `pose-d-entite-pink_cushion` | objets | réussi |  |
| `pose-d-entite-poplar_boat` | objets | réussi |  |
| `pose-d-entite-poplar_chest_boat` | objets | réussi |  |
| `pose-d-entite-purple_cushion` | objets | réussi |  |
| `pose-d-entite-red_cushion` | objets | réussi |  |
| `pose-d-entite-spruce_boat` | objets | réussi |  |
| `pose-d-entite-spruce_chest_boat` | objets | réussi |  |
| `pose-d-entite-tnt_minecart` | objets | réussi |  |
| `pose-d-entite-white_cushion` | objets | réussi |  |
| `pose-d-entite-yellow_cushion` | objets | réussi |  |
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
| `pose-de-bloc-string` | objets | réussi |  |
| `pose-de-bloc-sugar_cane` | objets | réussi |  |
| `pose-de-bloc-warped_sign` | objets | réussi |  |
| `disque-music_disc_11` | objets | réussi |  |
| `disque-music_disc_13` | objets | réussi |  |
| `disque-music_disc_5` | objets | réussi |  |
| `disque-music_disc_blocks` | objets | réussi |  |
| `disque-music_disc_bounce` | objets | réussi |  |
| `disque-music_disc_cat` | objets | réussi |  |
| `disque-music_disc_chirp` | objets | réussi |  |
| `disque-music_disc_creator` | objets | réussi |  |
| `disque-music_disc_creator_music_box` | objets | réussi |  |
| `disque-music_disc_far` | objets | réussi |  |
| `disque-music_disc_flurry` | objets | réussi |  |
| `disque-music_disc_lava_chicken` | objets | réussi |  |
| `disque-music_disc_mall` | objets | réussi |  |
| `disque-music_disc_mellohi` | objets | réussi |  |
| `disque-music_disc_otherside` | objets | réussi |  |
| `disque-music_disc_pigstep` | objets | réussi |  |
| `disque-music_disc_precipice` | objets | réussi |  |
| `disque-music_disc_relic` | objets | réussi |  |
| `disque-music_disc_stal` | objets | réussi |  |
| `disque-music_disc_strad` | objets | réussi |  |
| `disque-music_disc_tears` | objets | réussi |  |
| `disque-music_disc_wait` | objets | réussi |  |
| `disque-music_disc_ward` | objets | réussi |  |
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
| `sur-entite-carrot_on_a_stick` | objets | réussi |  |
| `sur-entite-lead` | objets | réussi |  |
| `sur-entite-name_tag` | objets | réussi |  |
| `sur-entite-warped_fungus_on_a_stick` | objets | réussi |  |
| `sur-bloc-bone_meal` | objets | réussi |  |
| `sur-bloc-compass` | objets | réussi |  |
| `sur-bloc-fire_charge` | objets | réussi |  |
| `sur-bloc-firework_rocket` | objets | réussi |  |
| `sur-bloc-glass_bottle` | objets | réussi |  |
| `sur-bloc-glow_ink_sac` | objets | réussi |  |
| `sur-bloc-honeycomb` | objets | réussi |  |
| `sur-bloc-ink_sac` | objets | réussi |  |
| `sur-bloc-ominous_trial_key` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=1,vault_state=\"active\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",omin… (3 écarts) |
| `sur-bloc-trial_key` | objets | **échoué** | blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",ominous=0,vault_state=\"ejecting\"]", mc-rs = "2 200 0 minecraft:vault[minecraft:cardinal_direction=\"south\",om… (6 écarts) |
| `dans-le-vide-empty_map` | objets | réussi |  |
| `dans-le-vide-fishing_rod` | objets | réussi |  |
| `dans-le-vide-goat_horn` | objets | réussi |  |
| `dans-le-vide-ominous_bottle` | objets | réussi |  |
| `dans-le-vide-potion` | objets | réussi |  |
| `dans-le-vide-spyglass` | objets | réussi |  |
| `dans-le-vide-totem_of_undying` | objets | réussi |  |

### Détail des écarts

#### `objets/outil-brush`

Pinceau passé une fois sur du sable suspect.

```text
blocs [1 198 -1] → [3 202 1] : [22] : BDS = "2 200 0 minecraft:suspicious_sand[brushed_progress=1,hanging=1]", mc-rs = "2 200 0 minecraft:suspicious_sand[brushed_progress=0,hanging=1]"
LevelSoundEvent : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
LevelSoundEvent : [0] : seulement chez BDS : {"SoundType":"brush"}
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

<!-- parity:fin -->
