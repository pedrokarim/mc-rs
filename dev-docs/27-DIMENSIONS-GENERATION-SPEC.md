# Génération du Nether et de l'End, telle que BDS la fait

Ce document décrit les générateurs du Nether et de l'End de mc-rs et ce qu'ils doivent à BDS. Les
algorithmes ont été relevés sur BDS 1.26.52.3 (Windows, adresses entre parenthèses dans les en-têtes des
modules), puis comparés bloc à bloc avec un monde de BDS 1.26.66.1. Les écarts qui restent sont listés dans
[`28-DIMENSIONS-SUIVIS.md`](28-DIMENSIONS-SUIVIS.md) ; le chantier entier dans
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md).

BDS ne suit pas les fonctions de densité de Java 1.18 pour ces deux dimensions : le Nether est le
`ChunkProviderHell` de Java 1.12 et l'End son `ChunkGeneratorEnd`, recodés en `float`. Les données de mcmeta
(Java moderne) et l'ancien portage de Nukkit qui servaient de référence ont été abandonnés pour le relief,
les biomes, les surfaces et l'End entier.

## Mesure

`scripts/dev/dimension_blocks.py` lit les sous-chunks d'une base LevelDB de BDS et les blocs que mc-rs
génère pour les mêmes chunks (test ignoré `chunk_cache::tests::dump_dimension_chunks`, variables
`MCRS_DUMP_*`), puis compte les blocs identiques, globalement et par bloc. Monde de référence : graine
4817747595384169343, chunks générés par BDS 1.26.66.1 pendant qu'un bot les parcourt.

| Zone | Chunks | Identique à BDS |
|---|---|---|
| Nether autour de l'origine (enfer, forêt carmin) | 90 | 88,49 % des blocs |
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

Mesure : 96,7 % du nylium carmin ; les plaques de blocs de verrues à 3 %. Les biomes « capped » et la forêt
biscornue n'existent pas dans la zone mesurée.

### Décoration (`world/nether_decorate.rs`)

Encore le portage de Nukkit : minerais, sources de lave,
glowstone, feu, végétation et champignons géants, deltas de basalte. C'est l'écart principal (voir le
document 28).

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

## End

`world/end_generator.rs` enchaîne relief, piliers et décoration des îles extérieures.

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

Les cités de l'End et les navires (structures des hautes terres) ne sont pas générés.
