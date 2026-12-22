# Inventaire de BDS et état de mc-rs

Produit par `python scripts/dev/inventory/build_inventory.py` le 2026-12-22, ne pas modifier à la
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
| Paquets | 223 | 112 | 69 | 4 | 38 | 0 | 81 % |
| Commandes | 82 | 61 | 10 | 5 | 0 | 6 | 87 % |
| Règles de jeu | 40 | 1 | 36 | 0 | 0 | 3 | 92 % |
| Entités | 131 | 98 | 30 | 3 | 0 | 0 | 98 % |
| Blocs | 1493 | 580 | 903 | 10 | 0 | 0 | 99 % |
| Objets | 525 | 336 | 188 | 1 | 0 | 0 | 100 % |
| Recettes | 1946 | 74 | 1872 | 0 | 0 | 0 | 100 % |
| Tables de butin | 338 | 249 | 89 | 0 | 0 | 0 | 100 % |
| Échanges | 27 | 14 | 13 | 0 | 0 | 0 | 100 % |
| Règles d'apparition | 61 | 1 | 60 | 0 | 0 | 0 | 100 % |
| Biomes | 90 | 51 | 39 | 0 | 0 | 0 | 100 % |
| Effets | 38 | 3 | 35 | 0 | 0 | 0 | 100 % |
| Enchantements | 42 | 4 | 37 | 1 | 0 | 0 | 98 % |
| Mécaniques : Monde | 19 | 6 | 6 | 7 | 0 | 0 | 63 % |
| Mécaniques : Joueur | 23 | 20 | 0 | 3 | 0 | 0 | 87 % |
| Mécaniques : Combat | 11 | 8 | 1 | 2 | 0 | 0 | 82 % |
| Mécaniques : Redstone | 8 | 8 | 0 | 0 | 0 | 0 | 100 % |
| Mécaniques : Postes de travail | 10 | 9 | 0 | 1 | 0 | 0 | 90 % |
| Mécaniques : Mobs | 15 | 2 | 6 | 7 | 0 | 0 | 53 % |
| Mécaniques : Villages | 5 | 1 | 0 | 4 | 0 | 0 | 20 % |
| Mécaniques : Dimensions | 5 | 4 | 1 | 0 | 0 | 0 | 100 % |
| Mécaniques : Réseau et serveur | 13 | 4 | 4 | 5 | 0 | 0 | 62 % |

## Éléments absents ou partiels

### Paquets

- `StartGame (11)` (partiel) : envoyé par le serveur ; utilisé par le serveur (START_GAME) ; DayCycleLockTime : 0 chez mc-rs, 2 ou 10 chez BDS selon les jeux de relevés, cycle du jour actif ; règle non trouvée, champ ignoré par le banc
- `PlayerList (63)` (partiel) : utilisé par le serveur (PLAYER_LIST) ; Trusted du skin : vrai chez mc-rs ; BDS l'envoie faux dans 882 relevés, vrai dans reglages-serveur et absent dans administration ; règle non trouvée, à relever avec un client connecté par Xbox (le mettre à faux pourrait masquer les skins)
- `MapData (67)` (partiel) : utilisé par le serveur (CLIENTBOUND_MAP_ITEM_DATA) ; marqueur du joueur sur une carte agrandie : X = -63 chez mc-rs, -64 chez BDS sur la carte d'échelle 1 (cartes/agrandissement) ; mc-rs garde la formule de l'échelle 0 (shortcut: dans map/mod.rs)
- `CorrectPlayerMovePredictionPacket (161)` (partiel) : envoyé par le serveur ; utilisé par le serveur (CORRECT_PLAYER_MOVE_PREDICTION) ; OnGround ignoré dans nage/suivre-* : mc-rs le tire du drapeau VerticalCollision, que le bot lève aussi dans l'eau et la lave ; à tirer de la simulation de mc-rs, après avoir refait ces harnais avec un bot qui ne le lève plus dans les liquides

### Commandes

- `editor-allowlist` (absent) : annoncée avec sa complétion, pas exécutée
- `gametest` (absent) : annoncée avec sa complétion, pas exécutée
- `give` (partiel) : 1 forme(s) ; toutes les formes mesurées (suite commandes-give) : bornes de la quantité et de la donnée, composants refusés avec le message de BDS, anciens identifiants, nom de la variante ; écart : texte de l'erreur JSON des composants (JsonCpp chez BDS, serde_json chez mc-rs, harnais give-volatile) ; nom d'une potion qui ne suit pas sa donnée (« Potion of Night Vision » pour 5 chez BDS, shortcut: dans give.rs)
- `place` (absent) : pose à la demande une structure, un pool de jigsaw, une feature ou une règle de feature ; annoncée avec sa complétion, pas exécutée
- `reloadpacketlimitconfig` (absent) : annoncée avec sa complétion, pas exécutée
- `replaceitem` (partiel) : 4 forme(s) ; toutes les formes mesurées (suite commandes-give) : cases d'un joueur et bornes, coffre de l'Ender, armure portée, quantité de 1 à 64 ; écart : selle, coffre et slot.equippable d'un mob, porte-armure et wagonnet répondent failed sans relevé de BDS ; slot.armor.body d'un joueur réussit sans rien ranger (shortcut: dans replaceitem.rs)
- `schedule` (partiel) : 11 forme(s) ; formes courantes mesurées (suite commandes-rapide) : programmation à délai, effacement et zone déjà chargée, où la fonction part aussitôt au nom de l'exécutant ; écart : sur une zone hors des chunks chargés, mc-rs répond functionQueued et lance la fonction au tick suivant sans attendre le chargement (shortcut: dans functions.rs) ; cas non relevé sur BDS
- `script` (absent) : annoncée avec sa complétion, pas exécutée
- `serveridentity` (absent) : annoncée avec sa complétion, pas exécutée
- `summon` (partiel) : 4 forme(s) ; toutes les formes mesurées (suite commandes-summon), chaque entité du catalogue sauf les charges de vent : événement inconnu ignoré, facing sans cible, chunk non chargé, angles écrits ; écart : trois harnais d'invocations échouent avant le balayage, aussi avec un relevé de BDS neuf : summon-boule-de-neige et summon-oeuf (BDS envoie un LevelSoundEvent de plus, de type undefined pour le bot), eclair-reactions (son du cochon transformé sans EntityType chez mc-rs)
- `teleport` (partiel) : 10 forme(s) ; toutes les formes mesurées (suite commandes-tp) : victimes nommées dans une seule réponse, x et z ramenés à ±30 000 000, regard de facing, lacet de la tête, nombres refusés comme noms ; écart : envoyé à 30 000 000, le joueur sort des chunks chargés et BDS ne traite plus ses entrées (Tick figé, OnGround vrai), mc-rs continue (harnais teleport-11) : boucle du joueur, pas la commande

### Règles de jeu

- `commandBlockOutput` (absent) : envoyée au client, sans effet sur le serveur
- `maxCommandChainLength` (absent) : envoyée au client, sans effet sur le serveur
- `commandBlocksEnabled` (absent) : envoyée au client, sans effet sur le serveur

### Entités

- `minecraft:ravager` (partiel) : attaque retardée absente (delayed_attack : 0,75 s, coup à mi-course) : BDS joue attack.strong six ticks avant chaque coup, toutes les 31 ticks, mc-rs frappe comme un mob de mêlée (sons-melee/ravager)
- `minecraft:sulfur_cube` (partiel) : apparition, œuf et seau comme BDS (suites entites et objets) ; à la mort du grand cube, mc-rs pose les petits à sa place, BDS les tire jusqu'à quatre blocs de lui (entites/*-sulfur_cube, position ignorée) ; sauts et comportements propres absents
- `minecraft:vex` (partiel) : invoqué par l'évocateur, vole et frappe ; monstres/vex échoue (18 et 19 décembre) : sur la durée du harnais, BDS touche le joueur deux fois, mc-rs une ; ne vise pas encore les villageois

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
- `Chargement et envoi des chunks au joueur` (partiel) : plus de colonne vide dans la vue : une colonne sortie de la vue est oubliée et renvoyée à son retour, publication centrée sur le milieu du chunk du joueur comme BDS (vols droit, aller-retour, zigzag, sprint et téléportations de chunks-vol réussis sur mc-rs et sur BDS, 19 décembre) ; reste le carré : BDS envoie tout le carré de demi-côté R chunks, mc-rs le cercle, car avec le carré le vol de 30 bots de bds-capture load tombe à 15,5 à 17,3 TPS (à reprendre quand il tiendra 20 TPS) ; harnais surface, colonne-0-0 et bedrock échoués (génération : bedrock du fond et relief) ; 70 à 79 % des chunks de BDS livrés pendant un vol de 30 joueurs
- `Explosion d'un creeper : nombre d'objets lâchés, intermittent` (partiel) : survie-regles/creeper-decroissance compare un nombre d'objets tiré au hasard, à 8 près : le 22/12/2026, échec dans la suite entière (10 chez BDS, 22 chez mc-rs), réussite rejoué seul (13 et 15). Cause non établie ; 22 dépasse ce que la chute d'un bloc sur trois laisse attendre. Au prochain échec, garder mcrs_creeper-decroissance.jsonl avant de rejouer, puis comparer la moyenne de plusieurs explosions

### Mécaniques : Joueur

- `Mouvement du joueur tenu par le serveur` (partiel) : téléportation, changement de dimension, lit et recul corrigés comme BDS (en marche) ; marche, sprint, pas de côté, diagonale, saut tenu, accroupi, nage dans l'eau et dans la lave, nage en sprint, échelle et liane, échafaudage, colonnes de bulles, glace, slime et miel, effets de vitesse, de lenteur, de saut, de lévitation et de chute lente menés par le serveur et corrigés comme BDS derrière [movement] simulate_players, coupé par défaut : suites marche 16 harnais sur 18, nage 18 sur 24, echelles 8 sur 9, effets-mouvement 8 sur 10, glace 4 sur 6, slime-miel 7 sur 11, echafaudage-mouvement 7 sur 9, bulles 4 sur 6 ; restent la marche lente et la glissade d'un client immobile (sur le sol, sur la glace, sur le slime et le miel, dans l'eau, sur l'échelle, en lévitation, en descente dans l'échafaudage, dans une colonne de bulles à la surface et au fond), la hauteur de 0,6 du nageur, la chute après une correction en l'air au saut amplifié, l'accroupi au bord d'un vide, un recul reçu touches tenues, et le serveur suit le client en vol, au rebond sur le slime, contre le flanc du miel, sur le sable des âmes et la toile ; OnGround des corrections dans l'eau et la lave pris au drapeau VerticalCollision du bot, que le vrai client ne lève pas en nageant (champ ignoré dans nage/suivre-*, à tirer de la simulation de mc-rs)
- `Ragoût suspect : effet de chaque variante` (partiel) : seule la variante 0 (coquelicot, vision nocturne) est relevée sur BDS ; les neuf autres gardent les durées de PMMP, dont les variantes 5 et 6 (saturation, 6 ticks). Depuis que la saturation agit à chaque tick, ces 6 ticks rendent 6 points de faim : à relever avec un harnais par variante
- `Chute lente : correction en trop, intermittente` (partiel) : effets-mouvement/suivre-chute-lente a échoué 2 fois sur 6 dans la suite entière le 22/12/2026 (une correction de position 2 entrées après le début de l'étape), 0 fois sur 5 avec le binaire précédent, 0 fois sur 6 joué seul avec chacun. Cause supposée, non mesurée : la correction envoyée toutes les 6 entrées pendant la préparation tombe parfois dans l'étape. Les relevés des échecs ont été écrasés et le banc n'enregistre pas la préparation : au prochain échec, garder mcrs_suivre-chute-lente.jsonl avant de rejouer

### Mécaniques : Combat

- `Harnais tirés au sort : coups du vex, petit du villageois zombie` (partiel) : monstres/vex compare un nombre de coups qui varie d'une passe à l'autre : le 22/12/2026, joué seul, 2 échecs sur 5 avec le binaire du jour et 1 sur 5 avec le précédent ; BDS frappe une fois en 8 s dans le relevé gardé, mc-rs parfois jamais. entites/invocation-zombie_villager échoue quand un des deux serveurs tire un petit. À rendre stables dans le banc : compter les coups du vex sur une durée plus longue, comparer le villageois zombie à taille égale
- `Attributs du joueur renvoyés avec sa vie` (partiel) : au premier coup d'un nuage de potion persistante, BDS envoie ses 14 attributs (faim, saturation, épuisement, niveau…) avec la vie, mc-rs la vie seule ; même écart à l'explosion d'un cristal sur un joueur sous Résistance ; règle de BDS non trouvée

### Mécaniques : Postes de travail

- `Meule` (partiel) : mc-rs désenchante et rend l'XP comme dragonfly et Allay ; BDS refuse toutes les demandes du banc (statut 9, InvalidCraftResult) : identifiant 0 et les quatorze recettes multiples, coût de 0 à 60, avec ou sans CraftResults et NBT, entrée ou case additionnelle, réparation de deux pioches (essais du 18 décembre 2026) ; seule une capture du vrai client peut donner la demande acceptée

### Mécaniques : Mobs

- `Combat des monstres` (partiel) : coups du zombie, son attack un tick après le coup de douze mobs de mêlée et angry du hoglin, du zoglin et du piglin barbare (suite sons-melee, sauf l'attaque retardée du ravageur), squelette au corps à corps et à l'arc, mèche du creeper, potions de la sorcière (visée balistique, recul de la potion de dégâts, cible à 10 blocs), arbalète du pillard, délai de cible des araignées (une chance sur 100 par tick, 48 apparitions relevées), crocs de l'évocateur réussis au banc ; coups du vex : sur la durée de monstres/vex, BDS touche le joueur deux fois et mc-rs une (échoué les 18 et 19 décembre) ; slime et cube de magma par bonds, coups au contact (area_attack) ; contre un joueur adossé, le slime touche 9 fois en 12 s chez mc-rs et 6 chez BDS, qui fait reculer le joueur lui-même (chantier mouvement) ; charges à la lance du cavalier du cheval zombie par la machine de BDS (repli au sud de la cible, utilisation de 238 ticks), coups en série ou replis selon la vitesse du cheval, zombie à pied ; bloqué contre le joueur après une utilisation, le zombie à pied de mc-rs le contourne et celui de BDS attend
- `Poisson d'argent des blocs infestés` (partiel) : libéré au tick suivant la casse d'un bloc infesté, au coin du bloc, avec AddActor et le son spawn comme BDS ; prise de cible tirée une chance sur 200 par tick comme chez BDS (attack_interval de 10 s, 9 poissons sur 28 en 4 à 5 s), première morsure une seconde après ; manquent la colère partagée entre poissons (broadcast_anger), le réveil des blocs infestés voisins et le retour dans la pierre (shortcut dans ai/species.rs)
- `Montures et cavaliers` (partiel) : cavalier zombie sur cheval zombie : apparition, liens et 72 et 69 métadonnées comme BDS ; charges à la lance, le cheval se replace après chaque coup : 3 à 5 coups en 12 s chez mc-rs, 4 à 6 chez BDS (comparés à un près) ; l'angle du repositionnement reste à mesurer ; monstres/cavalier échoue avant toute comparaison les 18 et 19 décembre : BDS ne répond pas en 3 s au /effect instant_health du harnais, à refaire
- `Mobs volants` (partiel) : chauve-souris, abeille (vol, fleur, ruche, abri, cultures, ruche cassée, colère, piqûre, sauvegarde), perroquet (chute, tirage des vols, apprivoisement, épaule, descente après une chute, sauvegarde sur l’épaule, suivi du maître de nœud en nœud, téléportation au-delà de 12 blocs, attente au sol puis montée sur l’épaule à 2 blocs des pieds), vex (charge, cible gardée à 16 blocs, errance) et allay (don, ramassage, lancer, suivi, réserve, bloc musical), blaze (salves, montée vers sa cible, feu), ghast (charge, boule qui explose, errance) et phantom (piqué, coup, cercle, cadence) comme BDS ; restent le chercheur de chemin du perroquet (nœuds posés selon le relevé de BDS) et la fin de son vol vers le maître (BDS s’arrête vers 6 blocs et repart, mc-rs sous 5), le corps à corps du blaze et le piqué du phantom interrompu par un coup ou un mur
- `Montures du joueur (cheval, cochon, arpenteur)` (partiel) : montée, sièges, liens, descente, selle et inventaire des montures relevés sur BDS ; bateau mené par le serveur et corrigé en type 1 comme BDS (rames, rotation, tolérance) derrière [movement] simulate_boats, coupé par défaut : suite montures 9 harnais sur 11 avec le réglage ; restent le seuil de reprise de la position du client pendant la conduite (reculer, tourner), la traction vers le client entre 0,0775 et √0,5, les vagues (hauteur comparée à 0,1 près), le joueur qui pousse le bateau et le bateau sans conducteur qui coule ; réglage coupé, mc-rs suit la position prédite par le client sans correction ; jamais essayé avec un vrai client ; aucun code pour la carotte et le champignon biscornu sur un bâton
- `Combat du dragon de l'Ender` (partiel) : état du combat de BDS (cristaux, mort, portail de sortie, œuf, portails de l'End, réapparition par quatre cristaux) et soin par le cristal le plus proche relevés sur BDS ; vol, nœuds, pose, charge, boules de feu et blocs cassés du dragon, explosion d'un cristal frappé, nuages de la boule de feu et des flammes du dragon posé (suite dragon) ; growl en vol et mob.warning joués au point d'attache de la tête comme BDS (5,6875 blocs vers la tête, 1 au-dessus) ; restent le tangage, la poussée des ailes et la partie du corps touchée (18-MOB-AI) ; dragon/cristal-resistance échoue le 19 décembre : sous Résistance, le joueur garde 8,775 PV après l'explosion d'un cristal chez mc-rs, 6,775 chez BDS, qui renvoie aussi faim, saturation et épuisement avec la vie
- `Wither` (partiel) : construction par les crânes, charge, explosions, mi-vie et ses wither squelettes, mort, barre de boss, cibles et crânes noirs et bleus comme BDS ; vie en facile et en difficile, marche au sol sans cible, montée à 5 blocs au-dessus de la cible, crânes bleus tirés au hasard par les têtes latérales, blocs cassés 20 ticks après un coup (suite wither-restes), coups des morts-vivants et effet Wither sans dégâts (wither/insensible) ; ruées au-dessus de la moitié de la vie (délai de 40 ticks après le crâne bleu, vol vers un point à 10 blocs de la cible, repos, horloge des crânes de 20 ticks, wither-restes/ruees et wither/attaque) ; restent la ruée directe sous la moitié de la vie (crânes seulement retenus 50 ticks), le coup reçu à plus de 30 blocs et le but que BDS ne finit pas une passe sur deux ou trois (voir 19-MOB-SYSTEM-ETAT-DES-LIEUX)

### Mécaniques : Villages

- `Vie des villageois (lits, postes, cloche)` (partiel) : points d'intérêt partagés, villages à bornes (lit ± 32, puis chaque point pris), rattachement et fondation à 64 blocs des bornes, village au centre le plus proche, migration qui rend lit, cloche et poste, village supprimé avec son dernier lit, pas de fusion, lits donnés dans l'ordre d'enregistrement sur une grille de 10 ticks, recherche à 4 blocs sous les pieds, poste tiré au hasard, rassemblement autour de la cloche (arrêt à 7 blocs de la cloche, le premier arrivé rejoint le plus proche à 2 blocs, suite de parité rassemblement), emploi du temps, sommeil et réapprovisionnement relevés sur BDS 1.26.70.3 (suite de parité villages) ; villages et points pris gardés au redémarrage comme BDS, points libres oubliés (suite de parité redemarrage) ; peau du biome (`minecraft:mark_variant`, clé 43) posée à l'apparition par /summon comme dans les villages générés, d'après villager_v2.json ; reste l'ordre des postes de BDS (deux passes du même relevé donnent deux postes différents : il faut décompiler le gestionnaire de villages)
- `Naissances des golems de fer et des chats des villages` (partiel) : règles lues dans le tick des villages de BDS 1.26.52.3 et mesurées sur BDS 1.26.70.3 (suite villages-naissances, 4 sur 4) : golem à chaque tick sur un tirage de 700 avec 20 lits, pas moins de lits que de villageois, les trois quarts des villageois passés au poste dans la journée et moins d'un golem par dizaine de villageois ; chat toutes les 1200 ticks tant que le village compte moins de chats que le quart de ses villageois et moins de cinq, noir une fois sur deux les nuits de pleine lune ; place tirée à 8 blocs du centre des bornes ; villages qui tiquent sans villageois comme BDS ; restent les entités qui gênent la naissance, un test du niveau non identifié, les golems du village oubliés au redémarrage et la découverte de lits loin des villageois (19-MOB-SYSTEM)
- `Raids et patrouilles de pillards` (partiel) : patrouilles comme BDS (règle minecraft:pillager_patrol : événement, âge du monde, délai, capitaine à bannière et suiveurs, butin du capitaine) ; raids comme BDS 1.26.70.3 : présage de raid gagné dans un village, déclenchement, barre et son titre, vagues des trois difficultés, statistiques RaidUpdate, cor, victoire et fête des villageois, défaite et fête des pillards, vitesse de marche des pillards (raids/marche) ; la fête d'une défaite commence plus tôt que chez BDS (raids/defaite) ; restent la marche des patrouilles vers un bloc lointain, l'effet Héros du village et in_raid (non relevés), la portée de la barre, la sauvegarde d'un raid
- `Zombification et guérison des villageois` (partiel) : zombie, momie, noyé et zombie-villageois visent et frappent les villageois (3 points par coup à toute difficulté) ; conversion jamais en facile, une fois sur deux en normal, toujours en difficile, deux ticks après la mort, métier, niveau, expérience, apparence et âge gardés ; guérison par Faiblesse et pomme d'or (tremblements, Force, sons remedy et unfect, 180 à 300 s, remises 114 et 115) relevée sur BDS 1.26.70.3 (suite de parité zombification, 5 sur 5) ; remises appliquées aux prix et gardées avec le villageois, offres du zombie-villageois gardées au redémarrage, guérison en cours finie au rechargement comme BDS ; le noyé ne vise un villageois que dans l'eau ou la nuit (suite de parité villages-restes) ; le villageois fuit les morts-vivants et les illageois à la vitesse de BDS (villages-restes/poursuite-noye, poursuite-zombie) ; reste sa pause entre deux fuites : touché en 7 s chez BDS, pas en 12 s chez mc-rs

### Mécaniques : Réseau et serveur

- `Tick d'entrée du MovePlayer d'une téléportation` (partiel) : MovePlayer à 2 entrées derrière la dernière envoyée par le bot dans les cinq harnais /tp, contre 1 chez BDS 1.26.70.3 dans quatre sur cinq ; mouvement/tp-retour, à la limite de la tolérance (2), tombe à 3 dans 2 passages sur 8, avant comme après le découpage du code (22 décembre 2026) ; cause non cherchée
- `Organisation du code du serveur (taille des fichiers et des fonctions)` (partiel) : aucun changement de comportement voulu ; état du serveur dans Server (server.rs), une méthode par étape ; main.rs, chunk_cache.rs, commands/execution.rs, inventory_manager.rs, ai/executor.rs, connection/health.rs et les paquets world et player découpés ; restent 31 fichiers de plus de 1 000 lignes (mob_entities.rs, 4 017) et 43 fonctions de plus de 150, bloqués à leur taille par la CI
- `Transport NetherNet (client 1.26.6x)` (partiel) : un bot se connecte en NetherNet ; pas encore confirmé avec le vrai client 1.26.65
- `Tick d'entrée des paquets sur le joueur sous charge` (partiel) : MovePlayer, UpdatePlayerGameType et MobEffect portent le tick de la dernière entrée du joueur, comme BDS, quand la machine est calme ; quand d'autres programmes prennent plusieurs cœurs (compilations, un jeu), mc-rs envoie parfois un tick en retard de 3 à 17 entrées, BDS jamais sous la même charge (19 décembre 2026, binaires du 19 au matin et du soir en alternance : même irrégularité, pas une régression). Cause non cherchée : boucle de mc-rs qui prend du retard sur les entrées reçues
- `Réglages de server.properties` (partiel) : max-players, online-mode, allow-cheats, default-player-permission-level, tick-distance, chat-restriction, disable-player-interaction, disable-custom-skins, compression-threshold, texturepack-required, force-gamemode et disable-persona mesurés ; restent player-idle-timeout, compression-algorithm (zlib seul) et les skins de la boutique (doc 38)
