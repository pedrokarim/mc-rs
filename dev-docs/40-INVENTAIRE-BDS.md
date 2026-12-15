# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-15, ne pas modifier à la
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
| Paquets | 223 | 37 | 89 | 0 | 93 | 4 | 57 % |
| Commandes | 82 | 18 | 58 | 0 | 0 | 6 | 93 % |
| Règles de jeu | 40 | 1 | 34 | 0 | 0 | 5 | 88 % |
| Entités | 131 | 6 | 91 | 20 | 0 | 14 | 74 % |
| Blocs | 1493 | 0 | 931 | 0 | 562 | 0 | 62 % |
| Objets | 525 | 0 | 72 | 0 | 436 | 17 | 14 % |
| Recettes | 1946 | 0 | 1872 | 0 | 74 | 0 | 96 % |
| Tables de butin | 338 | 0 | 268 | 0 | 37 | 33 | 79 % |
| Échanges | 27 | 0 | 22 | 0 | 0 | 5 | 81 % |
| Règles d'apparition | 61 | 0 | 53 | 0 | 0 | 8 | 87 % |
| Biomes | 90 | 0 | 44 | 0 | 43 | 3 | 49 % |
| Effets | 38 | 0 | 34 | 4 | 0 | 0 | 89 % |
| Enchantements | 42 | 0 | 38 | 4 | 0 | 0 | 90 % |
| Mécaniques : Monde | 17 | 6 | 6 | 5 | 0 | 0 | 71 % |
| Mécaniques : Joueur | 20 | 14 | 0 | 5 | 1 | 0 | 70 % |
| Mécaniques : Combat | 9 | 4 | 1 | 2 | 2 | 0 | 56 % |
| Mécaniques : Redstone | 8 | 6 | 0 | 1 | 1 | 0 | 75 % |
| Mécaniques : Postes de travail | 10 | 6 | 0 | 2 | 2 | 0 | 60 % |
| Mécaniques : Mobs | 14 | 2 | 6 | 5 | 0 | 1 | 57 % |
| Mécaniques : Villages | 4 | 0 | 0 | 3 | 0 | 1 | 0 % |
| Mécaniques : Dimensions | 5 | 4 | 1 | 0 | 0 | 0 | 100 % |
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
- `commandBlocksEnabled` (absent) : envoyée au client, sans effet sur le serveur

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
- `minecraft:frostbite` (absent) : règle absente des données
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

- `Mort, objets lâchés et réapparition` (partiel) : mort et objets vérifiés ; joueur/reapparition échoué au dernier lancement
- `Dormir, passer la nuit, point de réapparition au lit` (partiel) : lit-et-nuit et reapparition-au-lit échoués au dernier lancement complet (moment de la mesure), réussis seuls
- `Modes de jeu et capacités` (partiel) : capacités vérifiées ; gamemode-creative et gamemode-survival échoués au dernier lancement
- `Cassage de blocs (temps, outil, usure)` (partiel) : porté de PMMP, croisé avec BDS ; vitesse et durée minimale mesurées sur BDS 1.26.70.3 (casse-vitesses, casse-duree) ; casse-terre-main-nue échoué au dernier lancement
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
