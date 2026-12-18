# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-19, ne pas modifier à la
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
| Paquets | 223 | 111 | 74 | 0 | 38 | 0 | 83 % |
| Commandes | 82 | 35 | 41 | 0 | 0 | 6 | 93 % |
| Règles de jeu | 40 | 1 | 36 | 0 | 0 | 3 | 92 % |
| Entités | 131 | 96 | 35 | 0 | 0 | 0 | 100 % |
| Blocs | 1493 | 580 | 903 | 10 | 0 | 0 | 99 % |
| Objets | 525 | 336 | 188 | 1 | 0 | 0 | 100 % |
| Recettes | 1946 | 74 | 1872 | 0 | 0 | 0 | 100 % |
| Tables de butin | 338 | 249 | 89 | 0 | 0 | 0 | 100 % |
| Échanges | 27 | 14 | 13 | 0 | 0 | 0 | 100 % |
| Règles d'apparition | 61 | 1 | 60 | 0 | 0 | 0 | 100 % |
| Biomes | 90 | 51 | 39 | 0 | 0 | 0 | 100 % |
| Effets | 38 | 3 | 35 | 0 | 0 | 0 | 100 % |
| Enchantements | 42 | 4 | 37 | 1 | 0 | 0 | 98 % |
| Mécaniques : Monde | 18 | 6 | 6 | 6 | 0 | 0 | 67 % |
| Mécaniques : Joueur | 21 | 20 | 0 | 1 | 0 | 0 | 95 % |
| Mécaniques : Combat | 9 | 8 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Redstone | 8 | 8 | 0 | 0 | 0 | 0 | 100 % |
| Mécaniques : Postes de travail | 10 | 9 | 0 | 1 | 0 | 0 | 90 % |
| Mécaniques : Mobs | 15 | 3 | 7 | 5 | 0 | 0 | 67 % |
| Mécaniques : Villages | 5 | 1 | 0 | 4 | 0 | 0 | 20 % |
| Mécaniques : Dimensions | 5 | 4 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Réseau et serveur | 9 | 4 | 3 | 2 | 0 | 0 | 78 % |

## Éléments absents ou partiels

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

### Blocs

- `minecraft:allow` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 13 élément(s) chez BDS, 23 chez mc-rs
- `minecraft:bubble_column` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : [0].Block : BDS = "minecraft:air", mc-rs = "minecraft:bubble_column[drag_down=0]"
- `minecraft:chain_command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:deny` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 11 élément(s) chez BDS, 21 chez mc-rs
- `minecraft:flowing_lava` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:flowing_water` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops repris de PMMP ; écart avec BDS : changements : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
- `minecraft:jigsaw` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : [2].Block : BDS = "minecraft:jigsaw[facing_direction=2,rotation=0]", mc-rs = "minecraft:jigsaw[facing_direction=0,rotation=0]"
- `minecraft:repeating_command_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 12 élément(s) chez BDS, 14 chez mc-rs
- `minecraft:structure_block` (partiel) : absent de la table des comportements : bloc simple, traité ailleurs (liquide, panneau…) ou manquant ; drops relevés sur BDS ; écart avec BDS : changements : (liste) : 14 élément(s) chez BDS, 15 chez mc-rs

### Objets

- `minecraft:bundle` (partiel) : sac, écart avec BDS (bruler : Feu : mc-rs ne brûle pas les objets au sol, le sac reste entier et son contenu n'en sort pas. AddItemActor : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs (5 éc)

### Enchantements

- `minecraft:knockback` (partiel) : joueur touché comme chez BDS 1.26.70.3 (recul du coup divisé par deux, plus 0,46 par niveau à l'horizontale et 0,138 à la verticale plafonnée à 0,4, envoyé deux fois ; reculs/coup-ignore-recul-1 et -2) ; reste le mob touché, calculé comme PMMP (force 0,5 × niveau), non mesuré

### Mécaniques : Monde

- `Relief et grottes de l'Overworld` (partiel) : 98 % du sol nu à un bloc près, grottes à 98 % ; restent carvers et frontières (page Monde du site)
- `Structures générées` (partiel) : 8 familles sur 12 comme BDS ; villages (33,5 à 98,6 % des blocs des pièces rigides selon le biome, le village du désert à 69,25 % sur toute sa boîte depuis le grès profond, restent le décor et le grès sous l'eau), cités antiques (94,1 % des blocs des pièces avec le sculk, coffres de BDS ; les faces des veines sont tirées au hasard par BDS) et portails en ruine encore approchés
- `Décor : arbres, fleurs, herbes` (partiel) : herbe, fleurs et buissons des plaines aux places de BDS (74,6 % des plantes au même bloc sur 64 chunks) ; bouleaux et fleurs sauvages de la forêt de bouleaux (70,8 % des cases d'arbres et 55,6 % des plantes au même bloc) ; chênes, chênes à branches, lianes, tapis de feuilles, fleurs et herbe de la forêt (68,1 % des cases d'arbres et 53,7 % des plantes, 53 troncs de chêne sur 74 dans leur colonne) ; chênes des plaines (3 troncs sur 3 dans leur colonne) et nids d'abeilles, sans leurs abeilles ; arbres, lilas et fleurs de la forêt de fleurs (73,9 % des cases d'arbres et 58,4 % des plantes, 65 troncs de chêne sur 88 dans leur colonne) ; pins, épicéas, fougères, baies et champignons de la taïga et des plaines enneigées (79,4 % des cases d'arbres de la taïga, 83 troncs sur 102 dans leur colonne, 55,7 % des cases de plantes) ; pins et épicéas géants, podzol et rochers de la méga-taïga (74,7 % des cases d'arbres, 243 colonnes de rochers sur 243) ; pins et épicéas de montagne de la grove (65,3 % des cases d'arbres, 196 troncs sur 268 dans leur colonne) ; acacias, herbe et fleurs de la savane (84,6 % des cases d'arbres, 47 troncs sur 53 dans leur colonne, 77,7 % des cases de plantes) ; arbres et herbe de la savane morcelée (60,7 % des cases d'arbres) ; arbres géants, arbres, buissons, lianes, cacao, herbe, fougères, melons et lianes posées après coup de la jungle (30,4 % des cases d'arbres, 60 troncs sur 167 dans leur colonne, mc-rs en pose 296 ; 51,2 % des cases de plantes) ; bambous, podzol, arbres et herbe de la jungle de bambous (61,3 % des cases d'arbres, 74,8 % des cases de plantes, 1 948 colonnes de bambou sur 2 144) ; arbres et melons de la lisière de jungle (84,3 % des cases d'arbres) ; chênes à lianes, champignons géants, herbe, champignons et buissons morts du marais (77,0 % des cases d'arbres, 36 troncs sur 47 dans leur colonne ; 66,8 % des cases de plantes) ; arbres et plantes des autres biomes pas encore
- `Point d'apparition d'un monde neuf` (partiel) : colonne de la recherche climatique de BDS sur 68 graines sur 70, arrivée au même bloc sur 10 graines sur 11, StartGame et Respawn comme BDS ; sous un arbre BDS tire une colonne au hasard, mc-rs prend la plus proche
- `Ticks aléatoires et croissance des cultures` (partiel) : blé, cannes, cactus et arbres vérifiés ; citrouilles et pastèques échouent (côté du fruit)
- `Chargement et envoi des chunks au joueur` (partiel) : harnais surface, colonne-0-0 et bedrock échoués au dernier lancement ; 70 à 79 % des chunks de BDS livrés pendant un vol de 30 joueurs

### Mécaniques : Joueur

- `Mouvement du joueur tenu par le serveur` (partiel) : téléportation, changement de dimension, lit et recul corrigés comme BDS (en marche) ; marche, sprint, pas de côté, diagonale, saut tenu, accroupi, nage dans l'eau et dans la lave, nage en sprint, échelle et liane, échafaudage, colonnes de bulles, glace, slime et miel, effets de vitesse, de lenteur, de saut, de lévitation et de chute lente menés par le serveur et corrigés comme BDS derrière [movement] simulate_players, coupé par défaut : suites marche 16 harnais sur 18, nage 18 sur 24, echelles 8 sur 9, effets-mouvement 8 sur 10, glace 4 sur 6, slime-miel 7 sur 11, echafaudage-mouvement 7 sur 9, bulles 4 sur 6 ; restent la marche lente et la glissade d'un client immobile (sur le sol, sur la glace, sur le slime et le miel, dans l'eau, sur l'échelle, en lévitation, en descente dans l'échafaudage, dans une colonne de bulles à la surface et au fond), la hauteur de 0,6 du nageur, la chute après une correction en l'air au saut amplifié, l'accroupi au bord d'un vide, un recul reçu touches tenues, et le serveur suit le client en vol, au rebond sur le slime, contre le flanc du miel, sur le sable des âmes et la toile

### Mécaniques : Postes de travail

- `Meule` (partiel) : mc-rs désenchante et rend l'XP comme dragonfly et Allay ; BDS refuse toutes les demandes du banc (statut 9, InvalidCraftResult) : identifiant 0 et les quatorze recettes multiples, coût de 0 à 60, avec ou sans CraftResults et NBT, entrée ou case additionnelle, réparation de deux pioches (essais du 18 décembre 2026) ; seule une capture du vrai client peut donner la demande acceptée

### Mécaniques : Mobs

- `Poisson d'argent des blocs infestés` (partiel) : libéré au tick suivant la casse d'un bloc infesté, au coin du bloc, avec AddActor et le son spawn comme BDS ; prise de cible tirée une chance sur 200 par tick comme chez BDS (attack_interval de 10 s, 9 poissons sur 28 en 4 à 5 s), première morsure une seconde après ; manquent la colère partagée entre poissons (broadcast_anger), le réveil des blocs infestés voisins et le retour dans la pierre (shortcut dans ai/species.rs)
- `Mobs volants` (partiel) : chauve-souris, abeille (vol, fleur, ruche, abri, cultures, ruche cassée, colère, piqûre, sauvegarde), perroquet (chute, tirage des vols, apprivoisement, épaule, descente après une chute, sauvegarde sur l’épaule, suivi du maître de nœud en nœud, téléportation au-delà de 12 blocs, attente au sol puis montée sur l’épaule à 2 blocs des pieds), vex (charge, cible gardée à 16 blocs, errance) et allay (don, ramassage, lancer, suivi, réserve, bloc musical), blaze (salves, montée vers sa cible, feu), ghast (charge, boule qui explose, errance) et phantom (piqué, coup, cercle, cadence) comme BDS ; restent le chercheur de chemin du perroquet (nœuds posés selon le relevé de BDS) et la fin de son vol vers le maître (BDS s’arrête vers 6 blocs et repart, mc-rs sous 5), le corps à corps du blaze et le piqué du phantom interrompu par un coup ou un mur
- `Montures du joueur (cheval, cochon, arpenteur)` (partiel) : montée, sièges, liens, descente, selle et inventaire des montures relevés sur BDS ; bateau mené par le serveur et corrigé en type 1 comme BDS (rames, rotation, tolérance) derrière [movement] simulate_boats, coupé par défaut : suite montures 9 harnais sur 11 avec le réglage ; restent le seuil de reprise de la position du client pendant la conduite (reculer, tourner), la traction vers le client entre 0,0775 et √0,5, les vagues (hauteur comparée à 0,1 près), le joueur qui pousse le bateau et le bateau sans conducteur qui coule ; réglage coupé, mc-rs suit la position prédite par le client sans correction ; jamais essayé avec un vrai client ; aucun code pour la carotte et le champignon biscornu sur un bâton
- `Combat du dragon de l'Ender` (partiel) : état du combat de BDS (cristaux, mort, portail de sortie, œuf, portails de l'End, réapparition par quatre cristaux) et soin par le cristal le plus proche relevés sur BDS ; vol, nœuds, pose, charge, boules de feu et blocs cassés du dragon, explosion d'un cristal frappé, nuages de la boule de feu et des flammes du dragon posé (suite dragon) ; growl en vol et mob.warning joués au point d'attache de la tête comme BDS (5,6875 blocs vers la tête, 1 au-dessus) ; restent le tangage, la poussée des ailes et la partie du corps touchée (18-MOB-AI)
- `Wither` (partiel) : construction par les crânes, charge, explosions, mi-vie et ses wither squelettes, mort, barre de boss, cibles et crânes noirs et bleus comme BDS ; vie en facile et en difficile, marche au sol sans cible, montée à 5 blocs au-dessus de la cible, crânes bleus tirés au hasard par les têtes latérales, blocs cassés 20 ticks après un coup (suite wither-restes), coups des morts-vivants et effet Wither sans dégâts (wither/insensible) ; ruées au-dessus de la moitié de la vie (délai de 40 ticks après le crâne bleu, vol vers un point à 10 blocs de la cible, repos, horloge des crânes de 20 ticks, wither-restes/ruees et wither/attaque) ; restent la ruée directe sous la moitié de la vie (crânes seulement retenus 50 ticks), le coup reçu à plus de 30 blocs et le but que BDS ne finit pas une passe sur deux ou trois (voir 19-MOB-SYSTEM-ETAT-DES-LIEUX)

### Mécaniques : Villages

- `Vie des villageois (lits, postes, cloche)` (partiel) : points d'intérêt partagés, villages à bornes (lit ± 32, puis chaque point pris), rattachement et fondation à 64 blocs des bornes, village au centre le plus proche, migration qui rend lit, cloche et poste, village supprimé avec son dernier lit, pas de fusion, lits donnés dans l'ordre d'enregistrement sur une grille de 10 ticks, recherche à 4 blocs sous les pieds, poste tiré au hasard, rassemblement autour de la cloche (arrêt à 7 blocs de la cloche, le premier arrivé rejoint le plus proche à 2 blocs, suite de parité rassemblement), emploi du temps, sommeil et réapprovisionnement relevés sur BDS 1.26.70.3 (suite de parité villages) ; villages et points pris gardés au redémarrage comme BDS, points libres oubliés (suite de parité redemarrage) ; peau du biome (`minecraft:mark_variant`, clé 43) posée à l'apparition par /summon comme dans les villages générés, d'après villager_v2.json ; reste l'ordre des postes de BDS (deux passes du même relevé donnent deux postes différents : il faut décompiler le gestionnaire de villages)
- `Naissances des golems de fer et des chats des villages` (partiel) : règles lues dans le tick des villages de BDS 1.26.52.3 et mesurées sur BDS 1.26.70.3 (suite villages-naissances, 4 sur 4) : golem à chaque tick sur un tirage de 700 avec 20 lits, pas moins de lits que de villageois, les trois quarts des villageois passés au poste dans la journée et moins d'un golem par dizaine de villageois ; chat toutes les 1200 ticks tant que le village compte moins de chats que le quart de ses villageois et moins de cinq, noir une fois sur deux les nuits de pleine lune ; place tirée à 8 blocs du centre des bornes ; villages qui tiquent sans villageois comme BDS ; restent les entités qui gênent la naissance, un test du niveau non identifié, les golems du village oubliés au redémarrage et la découverte de lits loin des villageois (19-MOB-SYSTEM)
- `Raids et patrouilles de pillards` (partiel) : patrouilles comme BDS (règle minecraft:pillager_patrol : événement, âge du monde, délai, capitaine à bannière et suiveurs, butin du capitaine) ; raids comme BDS 1.26.70.3 : présage de raid gagné dans un village, déclenchement, barre et son titre, vagues des trois difficultés, statistiques RaidUpdate, cor, victoire et fête des villageois, défaite et fête des pillards, vitesse de marche des pillards (raids/marche) ; la fête d'une défaite commence plus tôt que chez BDS (raids/defaite) ; restent la marche des patrouilles vers un bloc lointain, l'effet Héros du village et in_raid (non relevés), la portée de la barre, la sauvegarde d'un raid
- `Zombification et guérison des villageois` (partiel) : zombie, momie, noyé et zombie-villageois visent et frappent les villageois (3 points par coup à toute difficulté) ; conversion jamais en facile, une fois sur deux en normal, toujours en difficile, deux ticks après la mort, métier, niveau, expérience, apparence et âge gardés ; guérison par Faiblesse et pomme d'or (tremblements, Force, sons remedy et unfect, 180 à 300 s, remises 114 et 115) relevée sur BDS 1.26.70.3 (suite de parité zombification, 5 sur 5) ; remises appliquées aux prix et gardées avec le villageois, offres du zombie-villageois gardées au redémarrage, guérison en cours finie au rechargement comme BDS ; le noyé ne vise un villageois que dans l'eau ou la nuit (suite de parité villages-restes) ; le villageois fuit les morts-vivants et les illageois à la vitesse de BDS (villages-restes/poursuite-noye, poursuite-zombie) ; reste sa pause entre deux fuites : touché en 7 s chez BDS, pas en 12 s chez mc-rs

### Mécaniques : Réseau et serveur

- `Transport NetherNet (client 1.26.6x)` (partiel) : un bot se connecte en NetherNet ; pas encore confirmé avec le vrai client 1.26.65
- `Réglages de server.properties` (partiel) : max-players, online-mode, allow-cheats, default-player-permission-level, tick-distance, chat-restriction, disable-player-interaction, disable-custom-skins, compression-threshold, texturepack-required, force-gamemode et disable-persona mesurés ; restent player-idle-timeout, compression-algorithm (zlib seul) et les skins de la boutique (doc 38)
