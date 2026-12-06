# Génération du Nether et de l'End, telle que BDS la fait

Ce document décrit les générateurs du Nether et de l'End de mc-rs et ce qu'ils doivent à BDS. Les
algorithmes ont été relevés sur BDS 1.26.52.3 (Windows, adresses entre parenthèses dans les en-têtes des
modules), puis comparés bloc à bloc avec un monde de BDS 1.26.66.1. Les écarts qui restent sont listés dans
[`28-DIMENSIONS-SUIVIS.md`](28-DIMENSIONS-SUIVIS.md) ; le chantier entier dans
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md).

BDS ne suit pas les fonctions de densité de Java 1.18 pour ces deux dimensions : le Nether est le
`ChunkProviderHell` de Java 1.12 et l'End son `ChunkGeneratorEnd`, recodés en `float`. Les données de mcmeta
(Java moderne) et l'ancien portage de Nukkit qui servaient de référence ont été abandonnés pour le relief,
les biomes, les surfaces, la décoration et l'End entier.

## Mesure

`scripts/dev/dimension_blocks.py` lit les sous-chunks d'une base LevelDB de BDS et les blocs que mc-rs
génère pour les mêmes chunks (test ignoré `chunk_cache::tests::dump_dimension_chunks`, variables
`MCRS_DUMP_*`), puis compte les blocs identiques, globalement et par bloc. Monde de référence : graine
4817747595384169343, chunks générés par BDS 1.26.66.1 pendant qu'un bot les parcourt. BDS 1.26.6x n'écrit
dans sa base que les chunks modifiés : le bot remplit la couche y = 127 de verre puis de bedrock (bloc
d'origine) sur chaque zone pour qu'elle soit sauvegardée. Le monde du Nether est relevé avec
`randomtickspeed` à 0 : sinon le nylium couvert redevient de la netherrack et les lianes poussent entre la
génération et le relevé (un premier monde tické donnait 77 à 82 % du nylium carmin pour cette seule raison).
Les mises à jour programmées tournent toujours : le joueur reste 35 s par zone, et mc-rs joue 700 ticks de jeu
des blocs avant la lecture (`MCRS_DUMP_TICKS=700`) pour que les sources de lave coulent comme chez BDS.

| Zone | Chunks | Identique à BDS |
|---|---|---|
| Nether autour de l'origine (enfer, forêt carmin), x et z de −96 à 63 | 100 | 99,81 % des blocs |
| Nether, forêt biscornue et deltas de basalte (x −816 à −657, z −768 à −609) | 100 | 99,66 % des blocs |
| Nether, vallée des âmes et deltas de basalte (x −352 à −193, z −800 à −641) | 100 | 99,93 % des blocs |
| End, île centrale et piliers | 10 | 100 % |
| End, îles extérieures (x 1504 à 1663) | 92 | 99,99 % ; pierre de l'End 100 %, tiges de chorus 92,9 %, fleurs 93,5 % |

## Nether

`world/nether_generator.rs` enchaîne relief, bedrock, biomes, surfaces, forteresses, puis la décoration
(`NetherGenerator::postProcess`, 0x5164a10, pose les structures avant de décorer).

### Relief (`world/nether_terrain.rs`)

Un Mersenne Twister initialisé avec les 32 bits faibles de la graine
crée, dans l'ordre, des bruits de Perlin de 16, 16, 8 et 4 octaves, un simplex de 4 octaves, des Perlin de 10
et 16 octaves et un simplex de 3 octaves. Le relief n'utilise que les trois premiers (deux bruits et leur
sélecteur), échantillonnés sur une grille de 5 × 17 × 5 points (4 blocs en x et z, 8 en y) puis interpolés.
Netherrack dans le plein, lave dans le vide jusqu'à y = 31, air au-dessus. Bedrock aléatoire sur les cinq
couches du bas et du haut. Mesure : 98,04 % des classes (plein, lave, air), bedrock à 100 %.

### Biomes (`world/nether_biomes.rs`)

Quatre couches de bruit (température, humidité, altitude, étrangeté),
chacune faite de deux Perlin de 2 octaves (le `NormalNoise` de Java en flottants), lues au quart de bloc. Le
biome est celui dont la cible (`multinoise_generation_rules` des définitions de biomes de BDS) est la plus
proche, puis un zoom de Voronoï à la Java 1.12 descend au bloc. Mesure : 100 % des colonnes.

### Surfaces (`world/nether_surface.rs`)

Le « surface builder » de chaque biome, colonne par colonne, avec
le générateur du relief :
- `minecraft:overworld` (enfer, forêts carmin et biscornue) : l'ancien `generateBiomeTerrain`, avec les
  variantes de `surface_material_adjustments` choisies par un simplex de 3 octaves ;
- `minecraft:capped` (vallée des âmes, deltas de basalte) : sol et plafond pris dans le bruit de Perlin le
  plus fort de la liste.

Mesure : nylium carmin 96,4 %, nylium biscornu 100 %, sol des âmes 100 %, sable des âmes 95 %. Les
plaques de blocs de verrues sont comptées avec les chapeaux de champignons géants.

### Grottes (`world/nether_caves.rs`)

`NetherCaveFeature` (passe `pregeneration_pass`, après les surfaces), relue dans le désassemblage : chaque
chunk source à moins de 8 chunks initialise un MT avec sa graine de chunk, chaque tunnel un MT semé par
`nextInt()` de son parent ; angles par la table de sinus de `mce::Math` ; un segment qui touche de la lave
n'est pas creusé ; seules la netherrack, la terre, la terre stérile et l'herbe se creusent. L'algorithme
suit le `NetherWorldCarver` de Java 1.16 avec les paramètres de `nether_cave_carver_feature.json`.

### Décoration (`world/nether_decorate.rs`, `world/nether_biome_features.rs`)

`NetherGenerator::decorateWorldGenPostProcess` (0x51650f0 du binaire Linux) pour chaque chunk source, dans
l'ordre du binaire et avec un seul MT semé par la graine du chunk : 8 sources de lave, feu, glowstone (deux
passes), champignon brun puis rouge, filons (or, quartz, lave enfermée, magma, gravier, blackstone ; tailles
et blocs remplacés lus dans l'enregistrement des features, 0x4e2bb50), passe des biomes, débris antiques.
Chaque feature d'un chunk source écrit jusqu'à 31 blocs plus loin et lit les voisins : le générateur
décore les 3 × 3 chunks sources autour du chunk demandé sur un carré de 5 × 5 chunks de terrain brut (relief,
surfaces, grottes), gardé en cache.

Passe des biomes (0x5163db0) : un chunk source n'a qu'un biome, celui de son centre (bloc 8, 8), et joue les
règles de ce biome ; les six fossiles de la vallée des âmes de la zone de mesure le montrent (deux chunks où
coin et centre diffèrent), et les racines carmin passent de 85 à 94 %. Graine de la règle : `s ^ (h + (s << 6) + (s >> 2) + 0x9e3779b9)`, où `s` est la graine du chunk et
`h` les 32 bits faibles du FNV-1 64 de l'identifiant de la règle. Un MT donne les positions (x, z puis y,
l'ordre `xzy` par défaut de `coordinate_eval_order`), un second de même graine sert à la feature pour toutes
les positions. Une `scatter_chance` se tire en premier dans le MT des positions (`nextInt(dénominateur) <
numérateur`, 0xc81dab0). Des `iterations` écrites en Molang (`Math.Random(10, 20)` des piliers de basalte)
sont évaluées ensuite, arrondies par `roundf`, avec le générateur du chunk que reçoit la passe
(`ScatterParams::initMolangParams` passe cet `IRandom` à Molang) : chaque évaluation décale d'un tirage la
suite de ce générateur, donc les débris antiques posés après la passe. Features portées : `scatter_feature` de `single_block_feature` (champignons, racines, pousses ;
positions écrites `gaussian` et tirées comme `triangle`), `HugeFungusFeature`, amas de lianes pleureuses et
de lianes biscornues, `DeltaFeature` (0x499d080, mare de lave bordée de magma), `BasaltColumnsFeature`
(0x4985e50 ; dans BDS un essai s'arrête à la première colonne posée), les piliers de basalte (0x49864b0),
`NetherFossilFeature` (0x49bd240, voir plus bas) et le filon de sable des âmes de la passe
souterraine (ordre `zyx`), joué avant la passe de surface. Règles de `definitions/feature_rules` par ordre
alphabétique, puis celles des packs vanilla. Une règle redéfinie par un pack prend les valeurs du pack : celle
des fossiles vient de `vanilla_1.21.90` (une chance sur deux, `y` dans [32, 125[), pas de `definitions/`
(deux sur six, [0, 124[).

`NetherFossilFeature` : rotation `nextInt(4)` puis gabarit `nextInt(14)` (`nether_fossils/fossil_1` à
`fossil_14`, dans cet ordre) dans le MT de la feature. Depuis `y - 1`, la feature descend d'un bloc à la fois
jusqu'au premier niveau où les quatre coins de l'emprise tournée ont de l'air à `y + hauteur - 1` et un appui
plein sur leur face du haut (ou du sable des âmes) à `y`, et pose le gabarit un bloc au-dessus, sans ses
blocs d'air. Elle renonce au plancher, sous le plafond, ou dès qu'un coin du niveau essayé est de la lave. Le
ghast desséché qu'elle peut ajouter n'apparaît dans aucun des six fossiles de BDS. Mesure : 61 blocs d'os sur
61.

Mesure (zone de l'origine) : tiges carmin 93,5 %, champignons 93,6 %, racines 94,4 %, blocs de
verrues 65,3 %, lianes 68,5 % ; forêt biscornue : tiges 93 %, pousses 98 %, racines 94 %, verrues 80 %, lianes 70 % ;
deltas de basalte : basalte 96,5 %, magma 97,5 %. Les écarts viennent de l'ordre de décoration des
chunks : une feature qui rencontre les blocs d'un voisin déjà décoré tire autrement la suite de ses valeurs,
et BDS décore les chunks dans l'ordre où le joueur les charge.

### Forteresses (`world/nether_fortress.rs`, `world/nether_fortress_pieces.rs`)

Port des pièces `NB*` de BDS 1.26.52.3, qui suivent les `NetherBridgePieces` de Java 1.12.

Placement (0x4fd0b70, commun avec les bastions) : régions de 30 chunks, écart 4, sel 30084232, deux
`nextInt(26)` d'un MT19937 semé par la région. Le test de biome qui suit ne refuse aucun biome du Nether
pour une forteresse. Le même générateur tire `nextInt(6)` : sous 2, forteresse ; sinon bastion.

`/locate structure fortress` rend le coin nord-ouest du chunk de départ, sans le décalage de 8 des autres
structures. BDS prend le départ le plus proche en écart maximal de chunks (le plus grand de |dx| et |dz|) ;
à égalité, le plus petit dx, puis le plus petit dz.

Création (0x4e4ffb0) : le générateur du placement continue. La pièce de départ, une croisée de ponts de
19 × 10 × 19 en (16 cx + 2, 64, 16 cz + 2), prend `nextInt(4)` pour orientation. Ensuite, jusqu'à vider la
liste d'attente, BDS retire une pièce au hasard (`nextInt(taille)`) et lui fait ajouter ses voisines :
- tirage pondéré, cinq essais au plus ;
- poids des ponts : 30, 10, 10, 10, 5 et 5 ; poids des couloirs du château : 25, 15, 5, 5, 10, 7 et 5 ;
- une pièce refusée (sous y = 11, ou qui en recouvre une autre) laisse essayer les poids suivants ;
- 30 niveaux au plus ;
- au-delà de 112 blocs du départ, une pièce de fin. BDS la garde, Java 1.12 la jetait.

La forteresse est ensuite déplacée en hauteur : son bas est tiré entre y = 48 et y = 70.

Pose (0xc970f80) : pour chaque structure, le générateur est resemé par la graine du chunk (`ChunkSeeds`), puis
chaque pièce qui touche le chunk y pose sa part, dans l'ordre de création. Contenu :
- générateurs de blazes : posés par la salle du trône ;
- coffres : posés par les virages de couloir, une fois sur trois. Table `nether_bridge`, graine tirée par
  `nextInt()` ;
- raccords des barrières : recalculés une fois les pièces posées.

Mesure sur les 31 chunks enregistrés par BDS autour de la forteresse (-208, -208) : 99,23 % des cases de
forteresse (briques, barrières, escaliers, verrues, coffres, générateurs) portent le même bloc, 98,99 % le
même état. Les écarts de bloc sont des colonnes de fondation qui descendent dans des grottes du Nether
présentes chez BDS et absentes de mc-rs ; ceux d'état, des raccords de barrières au bord d'un chunk (26) ou
contre ces grottes (9), et quatre verrues qui ont poussé pendant le relevé. Les 49 réponses de `/locate` de BDS (centres des régions -3 à 3) sont retrouvées.

Les structures de tous les chunks sources sont posées avant leur décoration : chez BDS, la décoration d'un chunk
voisin passe après les structures du chunk (document 14, « Vestiges de bastion »). Sur un second relevé de la même
forteresse (144 chunks autour de (-208, -208)), 99,85 % des cases de forteresse portent le même bloc, contre
99,75 % en décorant chaque source juste après ses structures.

## End

`world/end_generator.rs` enchaîne relief, piliers, cités et décoration des îles extérieures.

### Relief (`world/end_terrain.rs`)

Le Mersenne Twister de la graine crée deux Perlin de 16 octaves, un de
8, le simplex des îles et trois octaves de simplex inutilisées. La densité est échantillonnée sur
3 × 33 × 3 points (8 blocs en x et z, 4 en y), corrigée par la hauteur des îles (`getIslandHeightValue` :
dôme central, îles extérieures au-delà de 1 024 blocs) et les pentes du haut et du bas, puis interpolée.

### Piliers (`world/end_spikes.rs`)

Dix positions sur un cercle de rayon 42. Le rang `l` de chaque position
vient d'un mélange de `0..10` par le Mersenne Twister de la graine ; il donne le rayon `2 + l / 3`, la hauteur
`76 + 3 l` et la cage de fer (rangs 1 et 2). Obsidienne sur `dx² + dz² <= r² + 1`, bedrock au sommet, feu
sous le cristal. Les cristaux sont des entités : BDS les écrit dans les chunks à `(x + 0,5, hauteur + 1,
z + 0,5)` ; mc-rs les fait apparaître au début du combat (voir le document 26).

### Îles extérieures (`world/end_decorate.rs`, `TheEndGenerator::postProcess`)

Au-delà de 64 chunks du
centre, avec le générateur de décoration du chunk (un tirage supplémentaire au début, celui de la
décoration du biome) :
- hauteur d'île sous -20 au point (1, 1) du chunk : une chance sur 14 de poser une petite île, puis une sur
  4 d'en reposer une ;
- hauteur au-dessus de 40 : jusqu'à 4 plantes de chorus, la fleur au sommet de la tige, puis une chance sur
  700 d'un portail de l'End naturel.

Un chunk reçoit les objets de ses voisins nord-ouest, ouest, nord, puis les siens, dans cet ordre.

### Portail de sortie et portails du combat (`world/end_podium.rs`)

Formes relevées dans la base de BDS
avant l'arrivée, après l'arrivée et après la mort du dragon :
- couche y - 1 : bedrock jusqu'à 2,5 blocs de l'axe, pierre de l'End jusqu'à 3,5 ;
- couche y : portail actif (ou air s'il est éteint) jusqu'à 2,5, anneau de bedrock jusqu'à 3,5 ;
- colonne de bedrock de y à y + 3, quatre torches à y + 2, œuf à y + 4 au premier dragon tué ;
- y est le bloc au-dessus du plus haut bloc non vide de la colonne (0, 0) : 60 dans le monde de référence.

Les portails de l'End du combat sont sur le cercle de rayon 96 à y = 75, dans l'ordre d'un mélange de
`0..20` par la graine, pris par la fin (indice 6 en (-29, 75, 91) pour le premier dragon). Même forme que
les portails naturels.

### Sortie des portails de l'End (`world/end_gateway_exit.rs`)

Lue dans BDS 1.26.52.3 (Linux) et relevée sur quatre mondes neufs de BDS 1.26.66.1, un par graine (valeurs
dans le test `gateways_pair_and_check_like_bds`).

La mort du dragon met la paire (portail, cible) dans une file du `DragonFight` (0x4a7e020) ; le tick du
combat (0x4a813f0) la traite quand les zones des deux bouts sont chargées. Rien n'est cherché au passage du
joueur.
- Cible (0x5326360) : la direction du portail depuis le centre, en flottants 32 bits, multipliée par 1 024.
  Tant que le chunk de ce point a du relief (hauteur de la seule génération), recul de 16 blocs, 16 fois au
  plus, puis avance de 16 blocs tant qu'il n'en a pas, 16 fois au plus.
- Point d'arrivée (0x5327000) : colonnes à ±16 blocs, x puis z, bloc du dessus cherché depuis y = 127
  (0xc9e3230). Un point sur la pierre de l'End dont les huit voisins ne sont pas de l'air et dont le bloc
  du dessus n'est pas un liquide passe avant le plus proche ; distance au carré entre centres de blocs, le
  premier trouvé l'emporte à égalité. Sans aucun point, une petite île est posée en (x, 75, z), tirée par
  un générateur dont la graine mélange x, y et z comme `boost::hash_combine`.
- Portail de retour : 10 blocs au-dessus du bloc plein le plus haut à ±16 blocs de ce point (0x5326d80),
  bedrock exclu.
- `ExitPortal` du portail ouvert : le point d'arrivée le plus proche du portail de retour, plus un bloc.
  `ExitPortal` du portail de retour : le point le plus proche du portail ouvert, sur tout bloc, à ±48 blocs.

Au chargement depuis le disque d'un portail qui a une sortie (0x5225540), BDS ajoute une vérification à la
file (0x4a7ebd0). La sortie est cherchée de nouveau, sur la pierre de l'End à ±16 blocs, si elle n'a pas
deux blocs non pleins posés sur un bloc plein ; celle du portail le plus proche de cette sortie (à ±32
blocs) l'est dans tous les cas. Le portail de retour est rechargé avant l'arrivée du premier joueur : les
deux sorties bougent à ce moment (pour la graine de référence, (-282, 59, 912) devient (-281, 58, 913)),
puis plus jamais. Un portail sans sortie (portail naturel) est appairé au premier tick de son block entity.

Passage (`EndGatewayBlockActor::tick`, 0x5325a30) : le joueur dont la boîte coupe le bloc part au centre du
bloc au-dessus de `ExitPortal`. Paquets relevés : `SetActorMotion` nul, deux `MovePlayer` mode 2
identiques, `BlockEvent` 1 sur le portail. Le portail attend ensuite 20 ticks avant un autre passage.

### Cités de l'End (`world/end_city.rs`, `world/end_city_pieces.rs`)

Les `EndCityPieces` de Java 1.12 avec le générateur de Bedrock, relus dans BDS 1.26.52.3 (Linux) :

- placement (0x4f400e0) : régions de 20 chunks, écart 11, sel 10387313, décalage triangulaire (moyenne de
  deux `nextInt(9)`) ; le chunk doit être à plus de 64 chunks du centre (cx² + cz² > 4 096) et la hauteur
  du départ atteindre 60 ;
- hauteur (0x4f402f0) : la rotation est le premier tirage d'un MT19937 semé par cx + 10387313 cz, `& 3` ; sur
  le relief seul, la plus petite hauteur de quatre colonnes, (7, 7) et trois autres à 5 blocs de là selon la
  rotation. BDS compte la case libre au-dessus du plus haut bloc (Java compte le bloc) et pose la cité à
  cette hauteur, au centre du chunk ;
- pièces (0x4f40a30) : le générateur du placement continue ; tours, grosses tours, ponts et maisons tirent
  comme chez Java, avec un navire au plus par cité ;
- pose : dans la passe des structures, avant la décoration, avec un générateur semé par la graine du chunk.
  Un coffre du gabarit tire sa graine de butin s'il est dans le chunk, et lui seul (les épaves de
  l'overworld tirent aussi pour leurs coffres hors du chunk) ; chaque bloc de données `Chest` tire ensuite
  la graine du coffre du dessous (table `end_city_treasure`). Le bloc `Elytra` pose un cadre et son élytre.
  Les block entities du gabarit sont reprises comme BDS les enregistre : bannières, crâne (le gabarit n'a
  qu'un bloc `skull` de Java 1.12, le bloc Bedrock suit `SkullType`), coffres de l'Ender, alambic et ses deux
  potions de soin II ;
- `/locate structure end_city` : le premier départ accepté du premier anneau de régions qui en a un, dans
  l'ordre rx puis rz, comme les structures de la grille de l'overworld.

Mesure contre BDS 1.26.66.1, graine 4817747595384169343 : cinq cités, dont deux avec un navire, sur 454
chunks. Toutes les cases de cité sont identiques (7 105 dans trois cités, 15 418 dans les deux
autres) ; les 12 coffres ont la graine de BDS, et cadres, crânes, coffres de l'Ender, alambics et
bannières sont à la même place (test `chests_and_ship_entities_match_bds`). Les 13 réponses de `/locate`
relevées sont retrouvées.

Les gabarits des cités datent de Java 1.12 : `scripts/dev/build_structure_blocks.py` traduit aussi les
propriétés d'avant 1.13 d'un bloc dont le nom n'a pas changé (`purpur_slab[half=top,variant=default]`). La
correction touche aussi l'andésite, la diorite et le granite des croûtes de corail, et deux torches murales de
l'igloo, qui tombaient sur la pierre et la torche posée.

Les shulkers des blocs `Sentry` ne sont pas créés : la génération ne fait pas encore apparaître d'entités.
