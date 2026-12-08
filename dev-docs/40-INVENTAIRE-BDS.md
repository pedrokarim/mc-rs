# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-08, ne pas modifier à la
main. Les listes viennent de BDS et de Mojang : packs vanilla de `bedrock-samples` 1.26.60.5, protocole au tag `v1.26.66`, commandes annoncées par BDS 1.26.66.1. Les mécaniques du moteur, sans liste officielle, sont tenues dans [`inventaire/mecaniques.toml`](inventaire/mecaniques.toml). Détail de chaque élément : [`inventaire/inventaire.json`](inventaire/inventaire.json).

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
| Paquets | 218 | 36 | 84 | 0 | 94 | 4 | 55 % |
| Commandes | 82 | 17 | 59 | 0 | 0 | 6 | 93 % |
| Règles de jeu | 39 | 1 | 29 | 0 | 0 | 9 | 77 % |
| Entités | 131 | 6 | 91 | 20 | 0 | 14 | 74 % |
| Blocs | 1466 | 0 | 859 | 0 | 607 | 0 | 59 % |
| Objets | 524 | 0 | 72 | 0 | 435 | 17 | 14 % |
| Recettes | 1892 | 0 | 1820 | 0 | 72 | 0 | 96 % |
| Tables de butin | 309 | 0 | 246 | 0 | 32 | 31 | 80 % |
| Échanges | 27 | 0 | 22 | 0 | 0 | 5 | 81 % |
| Règles d'apparition | 60 | 0 | 53 | 0 | 0 | 7 | 88 % |
| Biomes | 90 | 0 | 44 | 0 | 43 | 3 | 49 % |
| Effets | 38 | 0 | 26 | 11 | 0 | 1 | 68 % |
| Enchantements | 42 | 0 | 24 | 17 | 0 | 1 | 57 % |
| Mécaniques : Monde | 17 | 6 | 6 | 5 | 0 | 0 | 71 % |
| Mécaniques : Joueur | 18 | 12 | 0 | 5 | 1 | 0 | 67 % |
| Mécaniques : Combat | 8 | 4 | 0 | 2 | 2 | 0 | 50 % |
| Mécaniques : Redstone | 8 | 6 | 0 | 1 | 1 | 0 | 75 % |
| Mécaniques : Postes de travail | 10 | 6 | 0 | 2 | 2 | 0 | 60 % |
| Mécaniques : Mobs | 14 | 1 | 4 | 3 | 5 | 1 | 36 % |
| Mécaniques : Villages | 4 | 0 | 0 | 1 | 3 | 0 | 0 % |
| Mécaniques : Dimensions | 3 | 1 | 0 | 1 | 1 | 0 | 33 % |
| Mécaniques : Réseau et serveur | 7 | 0 | 3 | 2 | 2 | 0 | 43 % |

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
- `doInsomnia` (absent) : envoyée au client, sans effet sur le serveur
- `commandBlocksEnabled` (absent) : envoyée au client, sans effet sur le serveur
- `respawnBlocksExplode` (absent) : envoyée au client, sans effet sur le serveur
- `projectilesCanBreakBlocks` (absent) : envoyée au client, sans effet sur le serveur
- `tntExplosionDropDecay` (absent) : envoyée au client, sans effet sur le serveur

### Entités

- `minecraft:agent` (absent)
- `minecraft:area_effect_cloud` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:axolotl` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:breeze_wind_charge_projectile` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:camel_husk` (absent)
- `minecraft:copper_golem` (absent)
- `minecraft:cushion` (absent)
- `minecraft:dragon_fireball` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:eye_of_ender_signal` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:fireball` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:fishing_hook` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:frog` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:frostbite` (absent)
- `minecraft:happy_ghast` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:ice_ball` (absent)
- `minecraft:lingering_potion` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:llama_spit` (absent)
- `minecraft:nautilus` (absent)
- `minecraft:npc` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:ominous_item_spawner` (absent)
- `minecraft:parched` (absent)
- `minecraft:player` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:shulker_bullet` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:skeleton_horse` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:small_fireball` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:sulfur_cube` (absent)
- `minecraft:tadpole` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:trader_llama` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:tripod_camera` (absent)
- `minecraft:villager` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:wither_skull` (absent)
- `minecraft:wither_skull_dangerous` (partiel) : citée dans le code, sans type d'entité propre
- `minecraft:zombie_nautilus` (absent)
- `minecraft:zombie_villager` (partiel) : citée dans le code, sans type d'entité propre

### Objets

- `minecraft:axolotl_spawn_egg` (absent) : œuf d'apparition
- `minecraft:camel_husk_spawn_egg` (absent) : œuf d'apparition
- `minecraft:copper_golem_spawn_egg` (absent) : œuf d'apparition
- `minecraft:evoker_spawn_egg` (absent) : œuf d'apparition
- `minecraft:frog_spawn_egg` (absent) : œuf d'apparition
- `minecraft:frostbite_spawn_egg` (absent) : œuf d'apparition
- `minecraft:happy_ghast_spawn_egg` (absent) : œuf d'apparition
- `minecraft:nautilus_spawn_egg` (absent) : œuf d'apparition
- `minecraft:parched_spawn_egg` (absent) : œuf d'apparition
- `minecraft:skeleton_horse_spawn_egg` (absent) : œuf d'apparition
- `minecraft:sulfur_cube_spawn_egg` (absent) : œuf d'apparition
- `minecraft:tadpole_spawn_egg` (absent) : œuf d'apparition
- `minecraft:trader_llama_spawn_egg` (absent) : œuf d'apparition
- `minecraft:tropical_fish_spawn_egg` (absent) : œuf d'apparition
- `minecraft:villager_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_nautilus_spawn_egg` (absent) : œuf d'apparition
- `minecraft:zombie_villager_spawn_egg` (absent) : œuf d'apparition

### Tables de butin

- `barrels/abandoned_camp_barrel` (absent)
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
- `minecraft:nautilus` (absent) : règle lue, entité inconnue du serveur
- `minecraft:parched` (absent) : règle lue, entité inconnue du serveur
- `minecraft:pillager_patrol` (absent) : règle lue, entité inconnue du serveur
- `minecraft:sulfur_cube` (absent) : règle lue, entité inconnue du serveur

### Biomes

- `minecraft:dappled_forest` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS
- `minecraft:ice_caves` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS
- `minecraft:sulfur_caves` (absent) : inconnu de mc-rs ; pas vu dans le relevé de BDS

### Effets

- `minecraft:bad_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:breath_of_the_nautilus` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:haste` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:infested` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:mining_fatigue` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:oozing` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:raid_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:slow_falling` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:trial_omen` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:village_hero` (absent) : inconnu du serveur
- `minecraft:weaving` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:wind_charged` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique

### Enchantements

- `minecraft:bane_of_arthropods` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:binding` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:bow_infinity` (absent) : inconnu du serveur
- `minecraft:breach` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:channeling` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:density` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:depth_strider` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:impaling` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:looting` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:luck_of_the_sea` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:lunge` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:lure` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:mending` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:piercing` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:smite` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:soul_speed` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:swift_sneak` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique
- `minecraft:wind_burst` (partiel) : connu du serveur (commande, potion, table), aucun code ne l'applique

### Mécaniques : Monde

- `Relief et grottes de l'Overworld` (partiel) : 98 % du sol nu à un bloc près, grottes à 98 % ; restent carvers et frontières (page Monde du site)
- `Structures générées` (partiel) : 8 familles sur 12 comme BDS ; villages, cités antiques et portails en ruine encore approchés
- `Décor : arbres, fleurs, herbes` (partiel) : arbres et fleurs pas encore aux places de BDS (feuille de route, étape 1)
- `Ticks aléatoires et croissance des cultures` (partiel) : blé, cannes, cactus et arbres vérifiés ; citrouilles et pastèques échouent (côté du fruit)
- `Chargement et envoi des chunks au joueur` (partiel) : harnais surface, colonne-0-0 et bedrock échoués au dernier lancement ; 70 à 79 % des chunks de BDS livrés pendant un vol de 30 joueurs

### Mécaniques : Joueur

- `Mort, objets lâchés et réapparition` (partiel) : mort et objets vérifiés ; joueur/reapparition échoué au dernier lancement
- `Dormir, passer la nuit, point de réapparition au lit` (partiel) : lit-et-nuit et reapparition-au-lit échoués au dernier lancement complet (moment de la mesure), réussis seuls
- `Modes de jeu et capacités` (partiel) : capacités vérifiées ; gamemode-creative et gamemode-survival échoués au dernier lancement
- `Cassage de blocs (temps, outil, usure)` (partiel) : porté de PMMP, croisé avec BDS ; casse-terre-main-nue échoué au dernier lancement
- `Inventaire du joueur et transactions` (partiel) : déplacer et partager une pile vérifiés ; inventaire non autoritaire repris de PMMP, BDS est autoritaire

### Mécaniques : Combat

- `Corps à corps contre un mob` (partiel) : coups-sur-zombie échoué au dernier lancement
- `Usure des armes et armures` (partiel) : usure-epee et armure-brisee échoués au dernier lancement

### Mécaniques : Redstone

- `Boutons et plaques de pression` (partiel) : plaque-bois échoué au dernier lancement

### Mécaniques : Postes de travail

- `Fours (four, haut fourneau, fumoir)` (partiel) : postes/four réussi, survie-outils/four échoué au dernier lancement
- `Meule` (partiel) : postes/meule échoué au dernier lancement

### Mécaniques : Mobs

- `Combat des monstres` (partiel) : zombie et tir du squelette vérifiés ; squelette échoué au dernier lancement
- `Montures et cavaliers` (partiel) : cavalier zombie sur cheval zombie mesuré contre BDS : portée du premier coup et recul comme BDS ; cadence des coups en poursuite et vitesse des chevaux encore différentes
- `Collision entre entités` (absent)
- `Mobs volants` (partiel) : chauve-souris comme BDS ; abeilles, perroquets et autres volants approchés

### Mécaniques : Villages

- `Vie des villageois (lits, postes, cloche)` (partiel) : points d'intérêt partagés, cadence des postes ; restent mingle, priorité des postes, frontières et fusion des villages

### Mécaniques : Dimensions

- `Retour du Nether` (partiel) : survie-nether/retour échoué au dernier lancement complet, réussi seul après correction

### Mécaniques : Réseau et serveur

- `Transport NetherNet (client 1.26.6x)` (partiel) : un bot se connecte en NetherNet ; pas encore confirmé avec le vrai client 1.26.65
- `Séquence de connexion et paquets de départ` (partiel) : 9 harnais sur 13 échouent : ordre des paquets, registre d'objets, inventaire créatif repris de dragonfly
