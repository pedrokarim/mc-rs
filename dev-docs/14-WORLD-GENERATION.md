# 14 – Génération des mondes

État au 2026-12-04. Graine de référence de toutes les mesures : `4817747595384169343`. Désassemblage : `bedrock_server`
Linux 1.26.52.3 (adresses de ce document, image = adresse ELF + 0x100000 dans Ghidra). Mondes et réponses de
`/locate` : BDS Windows 1.26.66.1, sauf mention contraire.

## Générateurs

Le générateur se choisit par `[world] generator` dans `server.toml`.

| Valeur | Fichiers | Contenu |
|---|---|---|
| `normal` (défaut) | `world/terrain_generator.rs`, `noise.rs`, `biome.rs`, `ore.rs`, `vegetation.rs`, `structure.rs` | port du générateur Normal de PocketMine-MP : carte de hauteurs par bruit simplex, 11 biomes, minerais et arbres de PMMP, structures `.nbt` posées par une grille propre à mc-rs |
| `noise` | `world/worldgen/` | générateur de l'Overworld moderne (fonctions de densité de 1.18), aligné sur BDS ; tout ce qui suit le concerne |
| `flat` | `world/flat_generator.rs` | monde plat |
| `nether` | `world/nether_generator.rs`, `nether_decorate.rs`, `nether_fortress.rs`, `worldgen/dim_noise.rs` | forme par les fonctions de densité vanilla du Nether, décoration portée de Nukkit, forteresse procédurale propre à mc-rs |
| `end` | `world/end_generator.rs`, `end_decorate.rs`, `worldgen/dim_noise.rs` | forme par les fonctions de densité vanilla de l'End, arbres de chorus sur les îles externes |

`normal` est le défaut (`config.rs`). Le Nether et l'End sont décrits dans
`dev-docs/27-DIMENSIONS-GENERATION-SPEC.md`.

## Générateur « noise »

### Sources

- Forme du terrain, climat et placement des biomes, règles de surface, aquifères, décoration de surface : données
  worldgen de Java, copiées telles quelles dans `crates/mc-rs-server/data/worldgen/` (fonctions de densité, bruits,
  `noise_settings`, liste de paramètres des biomes, `biome`, `placed_feature`, `configured_feature`). Bedrock place
  ses biomes avec les mêmes données et le même algorithme (mesure plus bas).
- Ce que Bedrock fait autrement que Java est relu dans BDS : couche de bedrock du fond, grottes en tunnels, canyons,
  passe souterraine (minerais et roches), placement et génération des structures. Les règles de la passe souterraine
  viennent des packs vanilla de BDS (`data/worldgen/bedrock/underground_pass.json`).
- Biomes : noms Java convertis en identifiants Bedrock par la table de Geyser (`java_to_bedrock.json`).
- Liste de paramètres des biomes (`biome_parameters/overworld.json`) : rapport `biome_parameters` du générateur de
  données du serveur Java 26.4, sorti le même jour que BDS 1.26.70.3 (`java -DbundlerMainClass=net.minecraft.data.Main
  -jar server.jar --reports`, puis `reports/biome_parameters/minecraft/overworld.json`, tableau `biomes` réécrit
  sans espaces). Les autres données de Java restent celles de 1.21.9 : 26.4 a déplacé ses fonctions de densité et
  code sa règle de surface en dur (`material_rule`).
- Gabarits de structure : fichiers `.nbt` de Java livrés avec BDS (`data/structures/`), convertis par
  `java_blocks.json` (huit états Bedrock par état Java : rotations et miroir).

### Ordre d'un chunk

`noise_chunk::generate_chunk_grid` remplit une grille de y = -64 à 319, puis `generate_noise_chunk` la sérialise.

1. Forme et aquifère : arguments des nœuds `interpolated` de `final_density` aux coins des cellules
   (4 × 4 × 8), interpolés à l'intérieur, et le reste de l'arbre (squeeze, grottes en nouilles) à chaque bloc, comme
   `NoiseChunk` de Java. Les bornes de la densité sur une cellule (`Df::bounds_in_cell`) évitent le calcul par bloc
   quand son signe est connu. S'y ajoute l'adaptation du terrain aux structures puzzle (`structures/terrain_adjustment.rs`), puis l'aquifère décide eau,
   lave, air ou pierre dans chaque vide. Au-dessus de `Aquifer::dry_above`, un vide est
   de l'air sans calcul.
2. Biomes : biome de surface par colonne, biomes 3D par case de 4 × 4 au centre de chaque sous-chunk. Les biomes 3D
   d'un chunk restent en cache (`ore_features::cached_biomes`) pour la passe souterraine de ses voisins.
3. Règles de surface (`surface.rs`), puis couche de bedrock du fond (`place_bedrock_floor`).
4. Canyons (`canyon.rs`), puis grottes en tunnels (`carver.rs`), à travers l'aquifère.
   Les étapes 1 à 4 forment le terrain avant features (`noise_chunk::terrain_grid`). Viennent ensuite les lacs
   de lave de surface (`lakes.rs`), rejoués sur les 3 × 3 chunks autour, qui relisent ce terrain chez les voisins.
5. Passe souterraine (`ore_features.rs`) : filons de ce chunk et des voisins qui débordent chez lui.
6. Arbres, rejoués sur les 3 × 3 chunks autour (seuls les blocs du chunk sont écrits).
7. Décoration (`decoration.rs`, `disks.rs`) : herbe, fleurs, lianes, plantes aquatiques, coraux, disques, géodes,
   spéléothèmes, grottes luxuriantes, puits du désert.
8. Structures (`structures/generate.rs`), qui rendent aussi leurs block entities (coffres, générateurs de monstres),
   puis donjons (`dungeons.rs`), rejoués sur les 2 × 2 chunks sources qui débordent chez lui, puis plaques de sculk
   du deep dark (`deep_dark.rs`), rejouées sur les 3 × 3 chunks autour. Viennent enfin la neige et la glace des
   biomes froids (`decoration::freeze_top_layer`), que BDS pose après les structures : le bloc le plus haut de chaque
   colonne gèle s'il est de l'eau, sinon reçoit une couche de neige s'il offre un appui plein par le dessus (toits,
   feuilles, citrouilles ; rien sur les chemins, dalles, barrières, escaliers ni cultures).
9. Seconde couche d'eau des blocs posés dans une source, sérialisation des sous-chunks et des biomes 3D.

La lumière est calculée ensuite dans le thread de génération (`world/light.rs`), hors de ce module.

### Modules

| Fichier | Rôle |
|---|---|
| `rng.rs` | Xoroshiro128++ et graines de Java (`fromHashOf`) |
| `bedrock_random.rs` | Mersenne Twister de Bedrock (`nextInt(n)` = 32 bits mod n, `nextFloat`, `nextDouble`) |
| `perlin.rs`, `blended_noise.rs`, `spline.rs` | bruits de Java et splines |
| `density.rs` | interpréteur des fonctions de densité, `NoiseRouter`, `find_top_surface` |
| `climate.rs` | climat à six paramètres et recherche du biome le plus proche |
| `aquifer.rs` | `Aquifer.NoiseBasedAquifer` de Java |
| `noise_chunk.rs` | ordre d'un chunk, `BiomeProbe` (biomes et surfaces sans générer le chunk) |
| `surface.rs` | règles de surface de Java, couche de bedrock de Bedrock |
| `carver.rs`, `canyon.rs` | grottes en tunnels et canyons de BDS |
| `ore_features.rs` | passe souterraine de BDS |
| `lakes.rs` | lacs de lave de surface de BDS (`LakeFeature`) |
| `sculk.rs`, `deep_dark.rs` | plaques de sculk de BDS (`SculkPatchFeature`), celles du deep dark |
| `features.rs`, `decoration.rs`, `trees.rs`, `disks.rs` | décoration par biome lue dans les données Java, formes d'arbres d'Allay |
| `dim_noise.rs` | forme commune du Nether et de l'End |
| `structures/placement.rs` | grilles de régions, sels, candidats ; `mod.rs` : tests de biome et `/locate structure` |
| `structures/generate.rs`, `canvas.rs` | structures qui touchent un chunk, découpage de leurs blocs au chunk |
| `structures/template.rs`, `place.rs`, `shapes.rs` | gabarits `.nbt`, pose (`LegacyStructureTemplate::placeInWorld`), états de voisinage de 1.26.50 |
| `structures/piece.rs` | boîtes et primitives des pièces (`StructurePiece` de BDS) |
| `structures/jigsaw.rs` | assemblage par blocs puzzle de BDS, pools, processeurs ; `village.rs` s'en sert |
| `structures/jigsaw_placement.rs` | assemblage par blocs puzzle à file de priorité de Bedrock (`JigsawPlacement`) ; `ancient_city.rs` et `bastion.rs` s'en servent |
| `structures/jigsaw_structure.rs` | structures puzzle reprises de Java (`JigsawPlacement`) : chambres d'épreuves, ruines de sentier |
| `structures/terrain_adjustment.rs` | adaptation du terrain aux pièces des structures puzzle (barbes de BDS et de Java) |
| `structures/*.rs` (une par structure) | épave, igloo, pyramide, temple de la jungle, cabane de sorcière, trésor, ruines sous-marines, avant-poste, portail en ruine, mine (`mineshaft.rs`, `mineshaft_pieces.rs`), fort (`stronghold.rs`, `stronghold_pieces.rs`) |

## Terrain

| Élément | État | Mesure ou écart |
|---|---|---|
| Relief (fonctions de densité) | fait | bruit et climat identiques à deepslate, voir « Biomes » |
| Grottes de bruit (fromage, spaghetti, nouilles) | fait | sous y = 0, 98,1 % des vides d'accord avec BDS (voir « Grottes de bruit ») |
| Aquifères | fait | 99,6 % d'accord eau/air avec BDS dans les vides communs |
| Couche de bedrock du fond | fait | 228 096 colonnes sur 228 096 identiques (891 chunks) |
| Grottes en tunnels | fait | 98,2 % des cases d'accord |
| Canyons | fait, sauf sous l'océan | voir « Canyons » |
| Écoulement de l'eau et de la lave | non fait | l'eau posée par la génération ne coule pas |
| Seconde couche d'eau | fait | plantes aquatiques, blocs posés ou cassés dans une source |
| Bandes de terre cuite des badlands | non fait | terre cuite uniforme |
| `vertical_gradient` de Java | partiel | seuil fixe, sans la bande aléatoire |
| Biome `sulfur_caves` (pack vanilla 1.26.30) | non fait | absent des données Java ; BDS y pose du soufre que mc-rs remplace par de l'ardoise des abîmes |

### Couche de bedrock

BDS pose sa couche hors des règles de surface, dans `OverworldGenerator` (0x517ab30) : un Mersenne Twister de
graine `cx * 341872712 + cz * 132899541` (sans la graine du monde), puis, colonne par colonne (x puis z),
`nextInt(4) + 2` blocs de bedrock depuis y = -64. mc-rs la pose après les règles de surface et avant les carvers.
Test `surface::tests::floor_matches_bds`. La génération ne dépend pas de l'ordre de chargement des chunks
(contrôle `bds-capture parity -only chunks`, harnais `bedrock` : les 38 cases restantes sont du tuf chez mc-rs et
de l'ardoise des abîmes chez BDS, venues de la passe souterraine).

### Biomes

Mesure du 2026-10-26 (BDS 1.26.52.3), cartes `{"cx,cz": [256 biomes]}` à y = 64, dans
`.reference/bds/comparisons/biomes-seed-4817747595384169343/`.

| Carte | Colonnes identiques |
|---|---|
| deepslate 0.26.0 (Java, mêmes données que mc-rs) contre BDS, 921 chunks | 96,96 % |
| mc-rs contre deepslate, 716 chunks | 100 % |
| mc-rs contre BDS, 536 chunks | 99,41 % |

Le reste est aux frontières de biomes, surtout le long des rivières : BDS y trace des courbes au bloc près, alors que
Java avance par cases de 4 blocs. Variantes essayées avec deepslate (climat au centre de la case, à chaque bloc,
interpolé entre les coins, « fuzzy zoom » de Java, climat quantifié, autre altitude) : aucune ne dépasse 97,25 %. Le
traitement de Bedrock reste à trouver dans BDS ; les écarts sont tous à moins de 14 blocs d'une frontière Java.

Les biomes 3D sont envoyés au client avec une valeur par sous-chunk (climat au centre de chaque tranche de 16 blocs),
alors que Java résout le climat tous les 4 blocs en hauteur.

Outils : `scripts/dev/chunk_biomes.py`, `scripts/dev/deepslate_biomes.mjs` (procédure dans son en-tête).

Biomes générés, mesure du 2026-12-17 (BDS 1.26.70.3, même graine), suite `biomes` du banc
(`scripts/dev/biome_suite.py`, rapport [`inventaire/banc-biomes.md`](inventaire/banc-biomes.md)) : un `/locate biome`
par biome vanilla depuis (0, 120, 0), Nether et End par `/execute in`, puis les biomes de 3 × 3 colonnes autour de
chaque point que BDS trouve dans l'Overworld.

- BDS génère 63 des 90 biomes définis pour le client (`inventaire/biomes-bds.json`). Les 27 autres sont les anciens
  biomes (`*_hills`, la plupart des `*_mutated`, `*_edge` sauf `jungle_edge`, `legacy_frozen_ocean`,
  `mushroom_island_shore`, `deep_warm_ocean`, absent même de l'énumération de `/locate`) : mc-rs ne les génère pas
  non plus.
- mc-rs génère les 63, avec la liste de paramètres de Java 26.4 : elle ajoute `dappled_forest` (à la place des
  plaines froides et sèches), `sulfur_caves` et `ice_caves` (pris aux grottes de spéléothèmes), et agrandit
  `pale_garden` aux dépens de `dark_forest`. La liste de Java 1.21 n'avait pas les trois premiers.
- 51 des 57 biomes de l'Overworld que les deux génèrent ont les mêmes 9 colonnes au point trouvé par BDS. Les six
  autres diffèrent d'une colonne : `/locate` renvoie le premier point touché par sa recherche, donc le bord du biome
  le plus proche de l'origine, où se trouvent les écarts de frontière ci-dessus.
- BDS cherche moins loin que mc-rs (6 400 blocs) : depuis l'origine, il ne trouve ni `mushroom_island` ni
  `frozen_peaks`, que mc-rs trouve à 5 557 et 3 993 blocs. Depuis ces points, BDS les trouve aussi : leurs harnais
  partent de là. Les coordonnées renvoyées ne sont pas comparées (BDS avance par pas de 32 blocs et donne l'altitude
  de la surface ou de la grotte).

### Aquifères

Mesure du 2026-10-26 sur les 54 chunks enregistrés par BDS autour du spawn, de y = -64 à 79, par classes de blocs
(solide, eau, lave, air).

| Carte | Eau et air d'accord dans les vides communs |
|---|---|
| deepslate 0.26.0 (aquifère désactivé) | 93,81 % |
| mc-rs | 99,59 % sans carver, 99,65 % avec les grottes en tunnels |

`aquifer.rs` suit `Aquifer.NoiseBasedAquifer` de Java. Corrections faites par rapport à l'aquifère de deepslate (que
deepslate garde désactivé) : pierre et non air dans une barrière, surface préliminaire par `preliminary_surface_level`
(`find_top_surface`), cas de `computeFluid`, combinaison des pressions, échelles des bruits de barrière et
d'inondation, facteur 10 de `spread`, région du deep dark exclue, aquifère consulté à toutes les hauteurs.

Outils : test ignoré `noise_chunk::tests::dump_chunk_classes`, `scripts/dev/world_block_classes.py`.

### Fonds d'eau

Zone de rivière et de plage de 29 chunks (x -8 à 1, z 9 à 18), y = 50 à 79, chargée sur BDS par
`scripts/dev/bds_load_area.py`. Sable : 1 511 blocs chez BDS, 1 198 chez mc-rs ; argile : 29 et 93 ; herbe marine :
141 et 107, toutes avec de l'eau en seconde couche. Le sable, l'argile et le gravier viennent des features `disk_*`
(`disks.rs`, lues dans les données Java, aléa propre à mc-rs). La liste des 19 840 états qui peuvent contenir une
source d'eau vient d'un relevé de BDS (`scripts/dev/build_block_liquid.py`).

### Grottes de bruit

Java n'interpole que les arguments des nœuds `interpolated` ; le reste de `final_density` (squeeze, multiplication
par 0,64, minimum avec les grottes en nouilles) est calculé à chaque bloc. mc-rs interpolait toute la densité finale
entre les coins des cellules, ce qui effaçait les nouilles, larges d'un à trois blocs. Mesure contre un monde BDS dont
les grottes en tunnels sont remplies d'éponge et de verre par un pack de comportement (les vides restants sont ceux
du bruit), sur 50 chunks et sous y = 0, cases des tunnels exclues : 28 882 vides communs, 4 268 vides de BDS seul et
2 090 de mc-rs seul avant ; 32 995, 155 et 484 après. Le test `noise_chunk::tests::cell_bounds_keep_density_sign`
vérifie que les bornes par cellule ne changent ni le signe de la densité ni la surface.

### Grottes en tunnels

Deux features de la passe `pregeneration_pass`, `underground_cave_carver_feature` (départ 1 fois sur 33, hauteur 236)
et `underground_extra_cave_carver_feature` (1 fois sur 66, hauteur 103), de la classe `CaveFeature`. Le reste est en
dur dans le constructeur (0x4a8aed0) : 40 départs au plus, salle une fois sur 4, 1 à 4 tunnels après une salle,
tangage 0,92 une fois sur 6 sinon 0,7, segment creusé trois fois sur 4, amortissements 0,9 et 0,75. Le tracé suit le
`CaveWorldCarver` de Java, avec le Mersenne Twister de Bedrock :

- graine du monde tronquée à 32 bits, `A` et `B` = `nextInt() | 1`, graine d'un chunk source `(sz * B + sx * A) ^ graine`,
  sources à moins de 8 chunks ;
- les deux features rejouent la même suite, seule la chance de départ change ;
- Bedrock teste la case `y` d'un ellipsoïde mais écrit le bloc en `y + 1` ;
- chaque case creusée passe par l'aquifère ; l'herbe creusée se reporte sur la terre du dessous.

Mesure (73 chunks, BDS modifié par un pack qui remplit les tunnels d'éponge et de verre, départ dans chaque chunk) :
401 710 cases creusées des deux côtés, 11 901 par mc-rs seul, 27 585 par BDS seul, 98,17 % d'accord. Sur le monde
vanilla autour du spawn, les classes de blocs identiques passent de 95,37 % à 98,16 % avec les tunnels. Restent la
liste exacte des blocs creusables (0x4a8ab80, non identifiée : mc-rs creuse tout sauf l'air, l'eau, la lave et
le bedrock) et le support que Bedrock pose sous les blocs qui tombent. Liste laissée ouverte le 18 décembre : les cases que creuse un seul des deux serveurs dans les boîtes des villages du banc sont presque toutes en surface (herbe, feuilles, neige), trop peu pour la trancher ; il faudrait refaire le relevé au BDS modifié qui remplit les tunnels d'éponge.

### Canyons

`CanyonFeature` (départs et tracé 0x4989150, creusement 0x498a020), table de paramètres moderne : chance 1/100,
départ entre y 10 et 67, hauteur limite 312, tracé en flottants simple précision, table de largeur par hauteur tirée
de deux générateurs de même graine. Creusés avant les tunnels, à travers l'aquifère.

Mesure sur 479 chunks autour de neuf départs : parmi les cases enfouies du tracé que mc-rs ouvre, 99,3 % sont ouvertes
chez BDS sur terre, et 87,2 % sous l'océan, contre 4 à 6 % pour le même tracé décalé de trois chunks.
`UnderwaterCanyonFeature` n'est pas porté : sur les quatre canyons partis d'un océan, BDS ne creuse aucune case de son
tracé.

## Passe souterraine (minerais et roches)

Les 29 règles de la passe `underground_pass` des packs vanilla de BDS (minerais, granite, diorite, andésite, tuf,
gravier, argile), extraites par `scripts/dev/build_underground_pass.py`. Portés de BDS : graine de règle (0xc7544e0,
FNV-1 de l'identifiant), deux Mersenne Twister par règle, tirages uniformes et triangulaires dans l'ordre z, y, x,
passes par biome (une position n'est gardée que dans le biome en cours), `OreFeature::place` (0xd2f38d0, calculs en
f32, table de sinus de Bedrock, tirage d'abandon près de l'air). Les filons des chunks voisins qui débordent sont
rejoués.

Mesure sur 1 061 chunks, cases de roche des deux mondes : 92,3 % des blocs de BDS au même endroit. Andésite 95,6 %,
diorite 95,1 %, granite 94,1 %, tuf 92,9 %, lapis 92,5 %, redstone 90,6 %, gravier 89,0 %, or 88,1 %, diamant 86,5 %,
cuivre 81,8 %, fer 72,3 %, charbon 48,9 %, argile 2,2 %.

- Charbon : le tirage d'abandon lit des blocs hors du chunk, que mc-rs compte comme pleins.
- Fer profond : les filons de minerai du générateur de bruit (`vein_toggle`, `vein_ridged`) ne sont pas portés.
- Argile : BDS lit le biome `lush_caves` dans l'ordre de la palette de biomes du sous-chunk, mc-rs dans l'ordre des
  cases.
- L'ordre des règles est celui relevé sur BDS, pas celui de son chargeur.

Un filon qui commence sous y = -64 se pose quand même : l'ignorer fait passer le tuf commun aux deux mondes de 15 662
à 13 686 cases sur 120 chunks.

## Structures

### Placement

Chaque type tire son candidat dans une grille de régions (`placement.rs`) : Mersenne Twister initialisé avec les 32
bits faibles de `rx * 341873128712 + rz * 132897987541 + graine + sel`, décalage linéaire ou triangulaire. Les ruines
de sentier et les chambres d'épreuves tirent leur décalage avec `java.util.Random`, sur la somme de Java. La mine se
tire chunk par chunk (`MineshaftFeature`, 0x4e497d0). Le fort a trois positions en anneau (0x4e9f2d0) puis une grille
de 200 chunks.

Le candidat est ensuite soumis au test de biome de `isFeatureChunk` : tous les biomes d'un carré autour du centre du
chunk (`BiomeSource::containsOnly`), à la hauteur lue au coin nord-ouest du chunk. Rayons : village 2 blocs (0x4fbb850),
trésor enfoui 3, monument 16 puis 29 blocs d'océan ou de rivière (0x4e5e7b0), épave un biome uniforme sur 20 blocs
(10 sur une plage, 0x4e9d1f0), manoir 32 (0x50bc500), les autres 0. La cité antique lit y = -27 au coin du chunk
(0x4e3e390).

`/locate structure` rend le premier candidat accepté du premier anneau de régions, dans l'ordre rx puis rz croissants,
comme BDS. Réponses identiques à celles de BDS :

| Type | Identiques |
|---|---|
| monument, avant-poste, ruines sous-marines, portail en ruine, fort | 82 / 82 |
| mine | 84 / 84 |
| temple, trésor enfoui | 81 / 82 |
| village | 83 / 84 |
| manoir | 10 / 10 |
| épave, cité antique | 77 / 82 |
| chambres d'épreuves (position exacte) | 78 / 82 |
| ruines de sentier (position exacte) | 64 / 82 |

Le manoir lit son biome 32 blocs au-dessus de la surface préliminaire de mc-rs. BDS calcule sa propre surface
préliminaire (0x5288760 : densité initiale balayée par cellules de 8 blocs depuis y = 248, seuil 50) ; sur 32
candidats jugés par `/locate` de BDS, choisis là où cette hauteur change le verdict (13 acceptés, 19 refusés), seul
un décalage de 32 à 35 blocs rend les 32 verdicts (test `mansion_candidates_match_bds`). Le même décalage appliqué
aux villages fait passer leurs réponses de 83 à 81 sur 84 : il reste propre au manoir tant que 0x5286980 (décalage
et facteur du terrain de BDS) n'est pas porté. Les ruines de sentier lisent leur biome au point de
génération, comme les chambres d'épreuves ; parmi leurs 18 réponses différentes, une seule vient d'un candidat que
mc-rs refuse (grottes luxuriantes à y = 49 sous le chunk -169, -87) ; pour les 17 autres, mc-rs accepte aussi le
candidat de BDS mais en rend un autre, accepté avant lui dans l'ordre des régions. Les chambres d'épreuves lisent leur biome au point de génération (centre de la pièce de départ, à
la hauteur tirée), que `/locate` rend comme BDS. Les quatre réponses différentes sont des candidats que mc-rs accepte
et que BDS refuse ; seul le test de biome peut les écarter (le pool de départ n'a pas d'élément vide et la hauteur
tirée reste loin des marges), c'est donc la deep dark de la carte de mc-rs qui diffère à ces quatre points.

### Génération

Une structure est posée pendant la génération de chaque chunk qu'elle touche : le chunk rejoue la structure avec le
générateur du chunk qui la construit chez BDS, et `Canvas` ne garde que ses propres blocs. Les états ajoutés en
1.26.50 (angle des escaliers, raccords des barrières, vitres et barreaux) et la forme des murets sont recalculés
d'après les voisins une fois la structure posée, comme BDS. Les coffres, tonneaux, distributeurs et pots décorés des
structures deviennent des block entities enregistrées avec le chunk, lues par `block::container` (test
`buried_treasure::tests::generated_chest_is_a_container`). Comme chez BDS, ils gardent leur table de butin et une
graine (`LootTable`, `LootTableSeed`) avec des cases vides ; le contenu est tiré au premier accès (ouverture,
entonnoir, cassage : `BlockEntity::unpack_loot`), avec le tirage de mc-rs. Un comparateur lit vide un coffre jamais
ouvert (raccourci noté dans `block/container.rs`). Les générateurs de monstres posés par la génération (donjons,
mines, forteresses, salle du trésor des bastions) portent `Delay` 20 et des dimensions affichées de 0,8 × 1,8 quel que
soit le monstre, comme dans les sauvegardes de BDS (zombie, araignée, squelette, araignée venimeuse relevés).

| Structure | Mesure contre BDS | Manque |
|---|---|---|
| Épave | 6 relevées : 5 identiques à 99,3 % ou plus, états compris ; la sixième un bloc trop haut (terrain) | |
| Igloo | 3 relevés : 2 identiques bloc pour bloc ; le troisième, avec sous-sol, trois blocs plus haut (terrain) | |
| Pyramide du désert | 99,6 % quand BDS prend la même hauteur (BDS la fixe avec le premier des quatre chunks traités) | |
| Temple de la jungle | 3 relevés : identiques hors lianes | |
| Cabane de sorcière | non mesurée | |
| Trésor enfoui | 12 sur 15 au bon endroit ; les 3 autres décalés par le terrain (l'algorithme rejoué sur le terrain de BDS retrouve les 15) | |
| Ruines sous-marines | 6 relevées : gabarit, rotation et origine exacts ; 3 identiques ; les 3 autres décalées en hauteur d'un ou deux blocs (92,6 %, 95,0 % et 41,2 % une fois le décalage retiré) | noyés, coffre non inondé, butin des blocs suspects |
| Avant-poste | 3 relevés : 15 pièces et hauteur de la tour exactes, 95 à 95,7 % des blocs de l'emprise | coffre de la tour envahie |
| Portail en ruine (Overworld) | 10 relevés : gabarit, rotation et miroir 10/10, hauteur 8/10, 3 identiques ; 69 à 85 % pour les autres. Suite `structures`, 8 portails : 2 identiques, 5 de 88,7 à 99,8 % des blocs du portail, le dernier à 64,7 % ; les écarts viennent du terrain (herbe, épaisseur de terre), qui déplace les tirages du netherrack, et du décor (colonnes de bulles, herbiers, coraux, spéléothèmes) | forme des murets |
| Portail en ruine (Nether) | Suite `structures`, 6 portails, blocs identiques dans la boîte du harnais (dump hors ligne contre le relevé de BDS, 18 décembre) : 4 à 100 %, 97,3 % (36, -38) et 89,7 % (9, 1), détail dans le paragraphe des portails du Nether ; grille et `/locate` : 55 réponses de BDS sur 55 | portail posé dans la mer de lave du chunk (9, 1) |
| Mine | 2 mines entières : boîtes des pièces exactes, 96,3 % des blocs de BDS au même endroit, 90,5 % au même état ; 2 générateurs d'araignées sur 3 ; wagonnets à coffre sur les cases de BDS | tirage des wagonnets (BDS n'utilise pas la graine), variante de mesa non mesurée |
| Donjon | 7 générateurs relevés : 7 identiques (position, monstre, coffres et leur orientation) | terrain vu au moment de la décision (voir « Donjons ») |
| Puits du désert | aléa propre à mc-rs (`decoration.rs`) | puits de BDS |
| Village | 6 relevés (2 plaines, 2 savanes, taïga, désert) : chaque pièce identifiable au même endroit et avec la même rotation. Suite `structures`, 5 villages, blocs identiques dans les boîtes des pièces rigides, états compris : 98,6 % (plaines), 96,9 % (savane), 90,6 % (taïga), 83,9 % (enneigé abandonné), 33,5 % (désert, posé sur un relief qui n'est pas celui de BDS). Neige posée après les structures : 94,46 % des blocs identiques sur toute la boîte du village enneigé, terrain compris (93,76 % avant), glace manquante de 933 cases à 22 ; restent l'herbe, les arbres, le foin et les melons des features du décor et un terrain plus haut d'un bloc sous le village enneigé. Grès du désert jusqu'au niveau préliminaire de la surface, comme BDS : 69,25 % des blocs identiques sur toute la boîte du village du désert, terrain compris (38,27 % avant), le relief étant déjà le même au bloc près | features du décor, grès du désert sous l'eau et sous un surplomb |
| Chambres d'épreuves | 3 relevées : emprise exacte, 99,75, 99,95 et 99,91 % des blocs des chambres identiques, états compris ; 462 block entities sur 462 avec les champs de BDS | graine de butin des conteneurs ; plancher des mines qui les traversent |
| Ruines de sentier | 4 relevées : pièces, rotations et hauteur exactes, 100 % des blocs des ruines identiques, états et gravier suspect compris | butin du gravier et du sable suspects (pas de block entity) |
| Cité antique | 2 relevées : toutes les pièces à la place et dans la rotation de BDS, 74,5 et 76,5 % des blocs de la cité identiques ; cité du chunk 105, -41 avec son sculk : 94,06 % des blocs des boîtes des pièces identiques, 20 coffres sur 20 avec la table et la graine de butin de BDS | faces et étalement des veines, tirés au hasard par BDS ; ordre des plaques des chunks voisins |
| Fort | 2 relevés : toutes les pièces à la place de BDS, hauteur comprise ; 99,05 et 97,92 % des blocs du fort identiques, états compris | poissons d'argent du générateur, blocs à la jonction avec une mine |
| Monument | 2 relevés : orientation, salles et décor de BDS, 100 et 99,81 % des blocs du monument identiques | test du gardien déjà présent dans le chunk ; les 25 blocs restants sont du terrain sous un pilier |
| Manoir | 2 relevés : toutes les pièces à la place, dans la rotation et le miroir de BDS ; 99,24 et 99,99 % des blocs identiques, 98,82 et 99,78 % états compris | |
| Vestige de bastion (Nether) | 4 relevés, un de chaque type : 99,70 à 99,98 % des blocs des pièces identiques, 99,65 à 99,98 % états compris ; 11 graines de butin sur 11 ; brutes au complet | barbe sur le relief |

Les créatures des structures suivent les `postProcessMobsAt` des pièces de BDS. La génération d'un chunk les rend
avec ses blocs (`Canvas::add_mob`, `StructureMob`), seulement celles dont la position tombe dans le chunk, comme
BDS ; le cache des chunks les garde et la boucle principale les crée une fois (`structure_mobs.rs`), persistantes.
Ce sont la sorcière et le chat noir de la cabane, le
villageois et le zombie-villageois de l'igloo (l'ancien type chez BDS, créé en `_v2` par mc-rs), les créatures des
blocs de données des villages (identifiant et événement, 5 % de petits villageois, 25 % de chatons), les
vindicateurs, les évocateurs et les allays du manoir, le golem, les pillards, le capitaine et les allays de
l'avant-poste, le gardien de chaque chunk du monument et le gardien ancien de chaque aile et du penthouse, les
piglins, brutes et hoglins des bastions, les wagonnets à coffre des mines.

Elles n'apparaissent que si `doMobSpawning` est vrai. Relevé sur un monde neuf de BDS 1.26.66.1, la règle coupée
avant d'approcher un village, un village abandonné, un monument et une mine : aucune créature de structure. La règle
rétablie, au retour, les gardiens et gardiens anciens du monument et les wagonnets de la mine apparaissent (passage
`postProcessMobs`, 0xd351430, resté en attente), les villageois et les zombies-villageois non (blocs de données des
gabarits, perdus). mc-rs perd de même les créatures des gabarits jigsaw (villages, bastions) et garde les autres en
attente tant que leur chunk est en mémoire ; elles sont perdues si le chunk en sort avant que la règle redevienne
vraie.

Le bâtiment du monument fait apparaître un gardien pour chaque chunk qu'il touche (0x4f6be60) : une pièce tirée
parmi toutes sauf le penthouse (`nextInt(n - 1)`), un point de sa boîte (un `nextFloat` par axe), puis les gardiens
anciens. Le gardien n'apparaît pas si un autre est déjà dans la boîte du chunk (de 16 cx à 16 cx + 16 et de 16 cz
à 16 cz + 16, bornes comprises) : mc-rs fait ce test à la création des créatures, quand les gardiens des chunks déjà
générés existent. Sur le monument de (1080, 130), sans ce test, mc-rs posait 25 gardiens entre y = 39 et 50 ; BDS en
montre 18 et 21 dans deux relevés de 30 secondes, entre y = 40 et 50.

Les villageois des villages tirent leur apparence (`minecraft:skin_id`, clé de métadonnées 104, de 0 à 5, relevée
dans l'AddActor de dix villageois de BDS) et la gardent dans la sauvegarde (`SkinID`).

Les wagonnets suivent `postProcessMobsAt` des couloirs (0x4f4bd40) : chaque section tire deux `nextInt(100)` et
pose un wagonnet sur un tirage nul, sur une case d'air au-dessus d'un bloc non vide, avec un rail droit d'axe tiré et
la graine de la table `abandoned_mineshaft` (0xd355060). Chez BDS, ce passage (0xd351430) ne tourne que si
`doMobSpawning` est vrai, une fois toutes les structures du chunk posées, et tire dans un générateur qui ne vient pas
de la graine : deux mondes de même graine relevés autour de la chambre de (-86, -187) ont chacun cinq wagonnets,
aucun en commun. Les dix sont sur des cases de couloir de mc-rs ; mc-rs tire avec la graine du chunk. Comme chez
BDS, le wagonnet garde `LootTable` et `LootTableSeed` avec 27 cases vides dans sa sauvegarde, et son contenu est
tiré à la première ouverture ; détruit avant, il lâche ce butin (trois wagonnets tués par `/kill` sur BDS ont lâché
87 objets).

Le manoir pose `nextInt(3) + 1` allays au point d'un bloc de données « Group of Allays » (0x50c6500), et seulement
pendant la génération du chunk qui contient ce bloc : tirés par chaque chunk que touche la pièce, ils étaient 19
contre 12. L'évocateur a son type de mob (`minecraft:evocation_illager`, l'identifiant de BDS) et ses sorts (crocs,
vex, mouton rendu rouge : `mob_spells.rs`, décrits dans [19-MOB-SYSTEM-ETAT-DES-LIEUX.md](19-MOB-SYSTEM-ETAT-DES-LIEUX.md)).
L'événement d'apparition règle ce que la définition vanilla en dit : robe des chats des villages (toutes sauf la
noire, réservée au chat de la cabane), idiot du village une fois sur dix chez les adultes, type de biome du
villageois (`mark_variant`) d'après les tags du biome, dans l'ordre des filtres de `villager_v2.json`.

Relevé sur BDS 1.26.66.1 (graine 4817747595384169343), en nombre, les créatures ayant bougé depuis leur apparition :
dans six villages, autant de golems, de chats, de vaches, de moutons, de chevaux et de chameaux, et 56 villageois
sur 58 ; les trois gardiens anciens d'un monument, celui du penthouse à 1,1 bloc ; dans un manoir, 14 vindicateurs,
2 évocateurs et 12 allays, autant que BDS. En jeu, un bot reçoit de mc-rs les 20 créatures du village de
(-700, -1500), autant que la sauvegarde de BDS. Les bastions sont mesurés plus bas. La cabane, l'igloo et
l'avant-poste n'ont pas été relevés.

Les éléments des villages abandonnés nomment une liste de remplacements (`mobs`, listes créées en 0x50d2920 dans
BDS 1.26.52.3) : `minecraft:abandoned_mobs` (maisons) change le villageois en `minecraft:zombie_villager_v2`
avec l'événement `from_village` (petit 5 fois sur 100, métier parmi quinze, apparence, type de biome),
`minecraft:abandoned_golems` (places) retire le golem ; chats et animaux restent. Sur le village abandonné de
(2776, -856), graine de la parité, mc-rs pose les 12 zombies-villageois, 4 chats, 3 chevaux et 2 cochons que
montre BDS, aux mêmes cases à un bloc près.

#### Structures puzzle

`jigsaw.rs` suit l'assemblage de BDS (0xd3b3cb0, 0xd3b4120) : les blocs puzzle de la pièce mère sont mélangés
(Fisher-Yates « en avant »), puis les éléments du pool, poids compris, puis les quatre rotations (0xd3b3520) ; les
collisions ne regardent que X et Z ; à la profondeur maximale, seul le pool de repli est essayé. Deux cas de BDS
changent la disposition. L'élément vide (`minecraft:empty_element`, 0xd328790) termine les pools de décor des
villages avec son poids (3 à 10) : le tirer arrête l'essai du pool sans rien poser. Un gabarit absent des packs
(`plains_acessory_1`, `taiga_lamp_post_01`) reste un élément valide sans bloc puzzle : ses trois tirages de
rotations sont faits, puis l'essai passe à l'élément suivant. BDS lit le gabarit du pack vanilla le plus récent
qui le fournit : les places du désert (`desert_meeting_point_1` à `3`) viennent de `vanilla_1.20.0`, et les
chambres d'épreuves auront besoin de `vanilla_1.21.0`, `1.21.30` et `1.21.50`.

Chaque pièce rigide posée inscrit une barbe dans les chunks à 12 blocs au plus de sa boîte (0xd2ec770). Pour les
villages (type 0, 0xd3801e0), l'entrée est la boîte élargie de 2 blocs en X et en Z et le niveau du sol : `y0 + 1`
pour la pièce de départ, `y0` plus la hauteur du bloc puzzle raccordé à la mère pour les autres. En chaque bloc,
`0,8 × K(dx, y − sol, dz)` s'ajoute à la densité après le `squeeze` (0xd2ee730, appelé par 0x5288b10), avec le
noyau de 24 × 24 × 24 de 0xd2ec2f0. La hauteur du bloc puzzle se vérifie sur les relevés : avec un sol à `y0 + 1`
pour toutes les pièces, les blocs identiques tombent de 82,7 à 64,6 % (plaines) et de 75,8 à 59,1 % (seconde
plaine). Les surface rules et la décoration lisent la surface adaptée ; les hauteurs de pose des pièces et les
biomes de surface lisent celle du bruit seul. Le type 1 est celui des cités antiques, décrit plus bas,
et des bastions (0xd3acac0) ; la barbe des bastions n'est pas appliquée au relief du Nether.

Trois conversions de blocs des gabarits datés (`DataVersion`) viennent des villages de la suite `structures` : BDS
pose la terre labourée sèche (`moisturized_amount` 0, 27 cases sur 27 d'un champ), remplit d'eau le chaudron d'avant
Java 1.17 (`level=3` devient `fill_level=6`) et tourne les cloches d'un demi-tour (5 sur 5). Le manoir, aux gabarits
sans `DataVersion`, garde sa terre labourée humide : `build_structure_blocks.py` écrit pour lui une entrée
`<état>|undated`. Une barrière ou une vitre de village au bord d'un chunk garde, du côté du chunk voisin, le raccord
de son gabarit (`Canvas::keep_template_edges`). Sur quatre villages, 21 barrières et vitres ont un état différent de
BDS (29 avant cette règle) ; les autres suivent un arbre ou un tas de foin du décor.

#### Chambres d'épreuves

BDS génère les chambres d'épreuves avec `br::worldgen::JigsawStructure` (vtable 0xf4604f0), une reprise de
`JigsawPlacement` de Java 1.21 que `jigsaw_structure.rs` suit pas à pas. Le générateur est le `java.util.Random` de
Java, semé par `setLargeFeatureSeed`. La hauteur de départ est tirée entre -40 et -20, puis la rotation et l'élément
du pool de départ ; la pièce de départ est descendue d'un bloc sous cette hauteur. L'assemblage garde une file de
pièces triée par priorité de pose puis par ordre d'arrivée, et un espace libre fait d'une boîte de 116 blocs autour
du point de génération moins les boîtes déjà posées. Blocs puzzle, éléments des pools et rotations sont mélangés
comme `Util.shuffle` de Java ; deux blocs puzzle se raccordent selon `canAttach` (faces opposées, nom visé, face du
haut sauf `rollable`). Les pools, écrits en dur dans BDS (0x5192590), sont relevés dans `pools/trial_chambers.json`,
avec leurs alias tirés par position. Les 171 gabarits viennent des packs `vanilla_1.21.0`, `1.21.30` et `1.21.50`.
Le pot vide du décor porte chez BDS le nom `EMPTY_pot`, qu'aucun gabarit n'a : mc-rs le traite comme un gabarit
absent, et les chambres relevées ne montrent aucun écart à cet endroit.

Les processeurs suivent le `RuleProcessor` de Java : première règle vérifiée, générateur propre à la position du
bloc, blocs protégés (`features_cannot_replace`) laissés en place. Quatre conversions d'états de BDS s'écartent de
la table de Geyser ; `build_structure_blocks.py` les reprend : pots décorés tournés à l'opposé, `toggle_bit` des
entonnoirs inversé, portes en cuivre (le bas garde l'orientation Java sans charnière, le haut est tourné d'un quart
de tour), trappe en cuivre oxydé tournée au nord convertie comme tournée au sud.

Le terrain s'adapte comme dans la barbe de Java (0xd2f06a0, ajoutée après celle de Bedrock) : chaque pièce rigide
ajoute `0,8 × T(dx, dy, dz)` (`encapsulate`, distances à sa boîte, `T = 1 − √(dx² + dy² + dz²) / 12` borné à
[0, 1]), chaque raccord entre deux pièces `0,4 × K(dx, dy, dz)` avec le noyau des villages. Dans la boîte des
chambres élargie de 12 blocs, hors blocs des chambres, le terrain solide ou vide est le même que chez BDS dans
99,49, 99,31 et 98,96 % des cases ; sans cette barbe, 97,21, 99,05 et 98,12 %.

Mesure (graine 4817747595384169343, chambres des chunks -197, -93 ; -199, 19 ; -86, -187) : emprise des blocs
identique à celle de BDS sur les six bornes, test `trial_chamber_bounds_match_bds`. Une chambre relevée croise une
mine : chez BDS, la mine ne creuse rien dans la chambre mais pose son plancher dans le vide des salles ; mc-rs pose
la chambre par-dessus la mine (une centaine de blocs de plancher manquent, raccourci noté dans `generate.rs`).

Un bloc d'une pièce qui tombe juste au-delà du bord du chunk est gardé comme voisin : sans lui, un escalier posé au
bord perd son angle (deux escaliers d'une ruine de sentier relevée).

BDS convertit le NBT des gabarits de Java en posant la pièce (`template_block_entity.rs`). Relevé dans les
sous-chunks des trois chambres, avant tout tick (option `-subchunks` de `bds-capture scenario`) : générateur
d'épreuves avec les configurations normale et ominous du gabarit, `required_player_range` à 14, compteurs à 0 et
listes vides ; coffre-fort avec la clé et la table du gabarit, portées de 4 et 4,5 blocs, aucun joueur
récompensé ; pot décoré vide qui garde sa table ; coffres, tonneaux et distributeurs avec leur table et des cases
vides ; lit de la couleur du nom Java, sauf le lit marron, que BDS écrit rouge ; pot de fleurs avec sa plante
(`PlantBlock`). Les 462 block entities que les deux serveurs posent aux mêmes positions ont les mêmes champs, hors
graine de butin. Un générateur qui a tourné ajoute `spawn_data`, et ce sont ces mises à jour que BDS envoie en
`BlockActorData`.

Les alias du contenu des générateurs sont tirés avec `Mth.getSeed` de Java : avec le calcul de Bedrock, 34
générateurs sur 39 changeaient de configuration (test `trial_spawner_aliases_match_bds`). La graine de butin est
tirée par BDS dans le générateur passé à la pose du gabarit (0xd3ad660), dont la source n'est pas retrouvée :
ni le générateur du chunk, ni la décoration de Java, sur 106 conteneurs. mc-rs la tire de la position. Le NBT
réseau écrit maintenant les `TAG_Long` en VarLong, comme PMMP et gophertunnel (ils étaient sur huit octets).

#### Ruines de sentier

Les réglages, les pools et les processeurs des ruines de sentier sont des fichiers JSON des packs de BDS
(`__brarchive/worldgen/**.brarchive`, pack `vanilla_1.19.80`), convertis par `scripts/dev/build_jigsaw_pools.py`
dans `pools/trail_ruins.json` ; les 84 gabarits viennent des mêmes packs. L'assemblage est celui des chambres
d'épreuves (`jigsaw_structure.rs`), avec trois différences tirées de ces réglages. La hauteur de départ est fixe
(-15) et s'ajoute à la hauteur de la surface au centre de la pièce de départ (`heightmap_projection`
`world_surface`). Les pièces non rigides suivent la règle de Java : hauteur du premier bloc libre au bloc puzzle
source, raccord à mi-hauteur. Le terrain s'adapte en mode `bury` : barbe de Java avec `T(2dx, dy, 2dz)`, `dy`
compté depuis le sol de la pièce.

Les blocs suspects sont posés par les processeurs `capped` de Java (`CappedProcessor`), vérifiés bloc pour bloc
sur les quatre ruines relevées. La liste est le gabarit entier dans l'ordre de chargement de Java (blocs pleins,
puis les autres, puis ceux qui ont des données), triée par y, x, z dans chaque groupe ; un bloc est plein si sa
forme de collision chez BDS est un seul cube entier (un muret, une marmite ou la boue ne le sont pas). Le
générateur vient de `Mth.getSeed` à la position de la pièce, multiplication de x sur 32 bits comprise : au-delà
de x = ±686, `position_seed` sur 64 bits donne d'autres positions (deux ruines relevées sont dans ce cas). Les
`limit` premiers blocs, dans l'ordre de `Util.shuffle`, que les règles changent sont remplacés. L'état par défaut
du gravier suspect est `hanging = 1` chez BDS (`defaultBlockStateHash` du dump d'Allay).

Mesure (graine 4817747595384169343, ruines aux blocs 615, -827 ; 1847, -1403 ; -170, 1861 ; -1596, 9) : 1440,
1170, 1090 et 1422 blocs de ruine, tous identiques à ceux de BDS ; 89,5 à 92,0 % de toute la boîte (terrain,
grottes et végétation compris).

#### Cités antiques

Les cités passent par l'assemblage à file de priorité de Bedrock (`JigsawPlacement`, construit en 0xd3b12c0),
porté dans `jigsaw_placement.rs`, avec les pools écrits en dur dans BDS et relevés dans `pools/ancient_city.json`.
Les 57 gabarits viennent du pack `vanilla` (`structures/ancient_city/`). Le départ (0x4f3e5b0 puis 0xd3aad50) tire
dans le générateur du test de la grille la rotation (`r(4)`), puis l'élément de `ancient_city/city_center`. La pièce
de départ est ancrée par son bloc puzzle `minecraft:city_anchor` sur le coin du chunk et posée pour que l'ancre soit
à y = -28 (hauteur des pièces de cité -27, 0xd3ac670). L'assemblage va jusqu'à la profondeur 7, dans 128 blocs autour
du centre de la pièce de départ.

L'assemblage de Bedrock s'écarte de celui de Java sur trois points. Les blocs puzzle d'une pièce sont mélangés puis
triés par priorité de sélection, et le pool de repli n'est essayé que si le pool n'a rien posé. Chaque pièce porte un
indice d'espace libre : une pièce raccordée hors de la boîte de sa mère reste dans l'espace de sa mère ; pour un
raccord qui part dans la boîte de la mère, chaque candidat qui se raccorde avance l'indice d'un cran, et l'espace
de cet indice reçoit la boîte de la mère comme boîte permise. Enfin, une pièce est posée si une boîte permise de son
espace la contient et si elle ne touche aucune boîte prise, sur les trois axes, bornes comprises.

Le relevé des pools avait manqué l'élément vide, créé sans nom (0xd3283c0) : poids 7 en tête de
`ancient_city/structures` (0x514f2ce), poids 1 après la feature du sculk dans `ancient_city/sculk`. Sans lui, le premier
bâtiment tiré est un autre et la cité diverge dès la dix-septième pièce.

Les trois listes de processeurs (0x5157d70) enchaînent leurs règles comme celles des villages : briques et tuiles de
deepslate fissurées (30 %), lanternes des âmes ôtées (5 %), dalles de tuiles ôtées (30 %, murs seulement), un bloc de
deepslate sur vingt ôté (bâtiments et murs). Leur prédicat de lieu (`AlwaysTrueExcept`) épargne onze blocs du monde
(bedrock, deepslate renforcée, générateur, capteur sculk, redstone). `TrueIfFound` et `AlwaysTrueExcept` tirent
`nextFloat <= p`, `BlockMatchRandom` tire `nextFloat < p`. Les gabarits n'ont pas de blocs d'air : une pièce de
cité ne vide rien autour d'elle. Aucun écart de blocs fissurés ne reste sur les deux cités relevées.

Le terrain s'adapte par la barbe du type 1 (`terrain_adjustment.rs`, entrée 0xd30bbd0, contribution 0xd2ee730) :
noyau des villages pondéré par `1,5 − d / r`, `d` la distance au centre de la boîte élargie, `r` son demi-côté plus
1 sous le sol, plus 5 au-dessus. Elle creuse la grande salle de la cité : dans la boîte de la cité du chunk 105, -41
élargie de 12 blocs, hors blocs de la cité, le terrain solide ou vide est le même que chez BDS dans 99,74 % des
cases, contre 78,36 % sans elle (99,14 % pour la seconde cité).

Mesure (graine 4817747595384169343, cités des chunks 105, -41 et 124, 27, 84 et 87 pièces, test ignoré
`list_city_pieces` et relevé de BDS) : toutes les pièces sont à la place et dans la rotation de BDS ; 76,45 et
74,50 % des blocs de la cité identiques, 94,97 et 94,17 % de toute la boîte, sans sculk. L'écart restant était le
sculk : un peu plus de 8 000 blocs de chaque cité recouverts chez BDS, par les plaques des éléments
`sculk_catalyst_with_patches_city` et surtout par celles du deep dark, posées après les structures. Les fils de
redstone des gabarits gardent leurs raccords (`redstone_north`… depuis 1.26.50) et sont posés éteints, quel que
soit le `power` du gabarit : 41 écarts sur la cité du chunk 105, -41 avant, aucun après. Les 20 coffres de cette
cité ont la table et la graine de butin de BDS (sous-chunks relevés par `bds-capture scenario -subchunks`).

#### Plaques de sculk

`sculk.rs` porte `SculkPatchFeature::place` de BDS 1.26.52.3 (0xd402240), le répandeur de la génération
(constructeur 0xd048190, mise à jour des curseurs 0xd0493c0), les comportements du bloc par défaut, du sculk et des
veines (vtables 0xf43d658, 0xf43d6a0, 0xf43d6e8) et le `MultifaceSpreader` des veines (0xd069030, 0xd0680f0). Le code
suit celui de Java, avec ces écarts relevés : les 18 voisins d'un curseur sont mélangés en avançant, un curseur meurt
à plus de 224 de distance au carré du départ (distance 3D), le délai de perte suit le bloc d'arrivée, et une veine
qui pose du sculk décharge ses voisines avant d'étendre les veines. Les blocs remplaçables sont la liste de 0xd048280
(58 blocs, sept noms déduits de leur place dans la liste faute de hash résolu).

Une cité pose sa plaque pendant la pose de ses pièces, avec le générateur des pièces du chunk, au point de l'élément
(10 curseurs de 32, 64 essais, catalyseur une fois sur deux, 1 à 3 hurleurs). Hors du chunk, elle lit le terrain
et les structures des voisins ; ce qu'elle y pose n'est pas gardé. Le deep dark suit la règle
`minecraft:sculk_patch_feature` de la passe `after_surface_pass` (pack 1.19.10) : 256 positions par chunk, y de -63
à 255, gardées dans le biome `deep_dark`, graine de règle et générateurs comme la passe souterraine. Les plaques d'un
chunk d'origine sont simulées une fois sur le terrain avant features de ses voisins avec leurs structures, puis
chaque chunk reprend celles des 3 × 3 chunks autour, sur un bloc resté celui que la plaque a lu.

Les veines suivent la règle `minecraft:sculk_vein_feature` de la passe `after_underground_pass` (pack 1.19.20) :
`Math.Random(204, 250)` positions par chunk, évalué par Molang avec le générateur du chunk comme dans le Nether,
y de -64 à 255, biome `deep_dark`. La feature `multiface_feature` (0x143b83e50 dans l'exécutable Windows de BDS
1.26.52.3) part d'une case d'air ou d'eau, cherche un bloc d'appui dans un ordre mélangé des six directions, sur la
case de départ puis sur ses voisines, pose la face et étend la veine une fois (`chance_of_spreading` 1,0). Chez
BDS, la recherche le long d'une direction relit `départ + direction` à chacun de ses 20 pas sans avancer. Le
mélange et l'étalement tirent dans un générateur propre au thread, semé par la source aléatoire du système
(0x1411889d0, `BCryptGenRandom`) : les faces et l'étalement des veines de BDS changent d'une génération à
l'autre ; seules les positions essayées viennent de la graine du monde. mc-rs tire ce mélange dans le générateur
de la règle. Les veines d'un chunk sont posées avant les plaques, qui les lisent ; celles qui sortent du chunk ne
sont pas gardées.

Sans `coordinate_eval_order` dans les deux règles, BDS tire x, z puis y, comme dans le Nether. Sur
la cité du chunk 105, -41, 37 % des départs d'air contre un bloc d'appui tirés x, z, y portent une veine chez BDS,
contre 10 % tirés x, y, z (17 % pour z, x, y et 16 % avec la graine du chunk). Les plaques suivent le même
ordre.

Mesure (cité du chunk 105, -41, 176 chunks relevés, blocs de sculk de l'un ou l'autre monde) : 79 blocs identiques
sur 51 038 avant, 18 363 sur 78 143 (23,5 %) après, pour 47 225 blocs de sculk chez mc-rs et 50 816 chez BDS. La
plaque de cité du chunk 99, -43 donne 118 blocs identiques sur 125 dans son chunk ; aucun chunk du deep dark ne
dépasse 56 %. Restent les veines de la règle `minecraft:sculk_vein_feature` (`after_underground_pass`, feature
`multiface_feature`, non portée), l'ordre de décoration des chunks voisins, et la source de l'écart des plaques du
deep dark (tirage des pousses rares absentes, ordre des coordonnées) à chercher dans BDS. Avec l'ordre x, z, y
et les veines (harnais `cite-105-m41-nord` et `cite-105-m41-sud` de la suite `structures`, boîtes des pièces) :
94,06 % des blocs identiques contre 91,99 % avant, et 16 888 écarts de sculk ou de veine contre 31 329 dans
les deux boîtes. Les 7 392 cases que mc-rs n'envoie pas au bot sont au bord de la distance de vue.

#### Forts

`stronghold_pieces.rs` porte la création et la pose des pièces de BDS (`createStructureStart` 0x4fa01a0,
`generateAndAddPiece` 0x50b07e0, fabrique 0x50af3f0, `postProcess` de chaque pièce). Le générateur de la création est
celui du chunk de départ (`ChunkSeeds`), dont le premier tirage est perdu : c'est la seule graine qui redonne
l'orientation de l'escalier de départ et les sorties du premier carrefour des deux forts relevés.

Le déroulé suit celui de Java, avec deux écarts de BDS. `generateAndAddPiece` copie le générateur avant de tirer la
pièce : les tirages faits pour une sortie (pièce pondérée, constructeur, porte du couloir de remplissage) laissent
intact celui de la création, que seuls les tirages de l'ordre d'attente consomment. Le couloir de remplissage cherche
sa longueur sur trois profondeurs de boîte (2, 1 puis 0, avec une boîte vide qui ne teste que X et Z) là où Java
s'arrête à 1 ; sans la troisième, le fort diverge après une trentaine de pièces. Le fort est ensuite descendu
(`moveBelowSeaLevel`) avec le générateur de la création.

Chaque chunk rejoue les pièces qui le touchent avec son propre générateur (`stronghold::build`) ; les forts créés
sont gardés en cache, comme les forts en anneau de chaque graine. Le fort est posé avant la mine : une mine qui le
traverse y creuse son couloir chez BDS.

Mesure (graine 4817747595384169343, forts des chunks -55, -90 et 18, -123, test `stronghold_layouts_match_bds`) : 184
et 106 pièces, toutes retrouvées à leur place dans le relevé de BDS, hauteur comprise ; 99,05 et 97,92 % des blocs
du fort identiques, états compris (81,07 et 93,42 % de toute la boîte, terrain compris). L'écart restant tient aux
mines qui croisent le fort (planches et toiles d'un côté, air de l'autre) et aux raccords des barrières et des
barreaux dont le voisin est dans le chunk d'à côté.

#### Monuments océaniques

`ocean_monument.rs` porte `OceanMonumentFeature` et les pièces de BDS (création 0x4f5ec70, bâtiment 0x4f5fb80 et
0x4f63b10, une fonction de pose par forme de salle). La création a son propre générateur : semé par la graine du
monde, il tire deux flottants qui, multipliés par les coordonnées du chunk, donnent la graine de l'orientation, du
cœur, des passages fermés et du décor des salles simples. Un second générateur de même graine mélange la liste des
salles. Les salles d'une case reçoivent ensuite la première forme qui leur convient, dans l'ordre de BDS (double en x
et y, en y et z, en z, en x, en y, simple du haut, simple).

Deux particularités de BDS, absentes de Java : la face nord d'une salle mène à la case `z + 1` et la face sud à
`z - 1`, et le plancher d'une salle double en hauteur s'ouvre selon son passage sud. Au plafond du cœur, l'eau
devient de la prismarine de `z = 0` à 14.

La création garde ses pièces avec le départ ; le `postProcess` du départ (0x4f5eb60) ne la refait que pour un départ
relu sans ses pièces. Les tirages de la pose (pilier central des salles simples, éponges mouillées) viennent donc du
générateur du chunk posé (`ChunkSeeds`) : une même salle à cheval sur deux chunks peut avoir son pilier d'un côté
seulement, comme chez BDS (test `simple_room_pillars_follow_chunk_random`).

Mesure (graine 4817747595384169343, monuments des chunks -8, -51 et 67, 8, test `monuments_match_bds`) : 100 et
99,81 % des blocs du monument identiques (96,15 et 94,85 % de toute la boîte, terrain compris). Les 25 blocs
restants sont sous un pilier du second monument, que mc-rs prolonge plus bas parce que son fond marin y est creux là
où celui de BDS est plein.

#### Manoirs

`woodland_mansion.rs` porte `WoodlandMansionFeature` et les pièces du manoir de BDS. Le test de placement
(0x50bc500) lit le biome sur 32 blocs autour du centre du chunk, à la hauteur de la surface préliminaire du coin
nord-ouest, souvent sous le relief ; la liste de BDS compte donc des biomes de grotte (jardin pâle, forêt noire et sa
variante 157, grottes de spéléothèmes, grottes luxuriantes, `sulfur_caves`).

La création (0x50bc760) garde le générateur du test de placement, après ses quatre tirages : rotation `nextInt(4)`,
puis hauteur prise au plus bas de quatre colonnes du chunk de départ (juste au-dessus du plus haut bloc solide, 62
au moins), plus un. Le plan suit `MansionGrid` avec trois écarts à Java : les directions des couloirs se tirent dans
l'ordre nord, sud, ouest, est ; les cases d'un étage se mélangent par `j = nextInt(k)` pour `k` de `n - 1` à 1 ; le
tour des murs extérieurs saute le dernier mur quand il revient sur la case de départ tournée au sud. Le miroir d'une
pièce s'applique avant sa rotation (`place::Mirror`).

Le `postProcess` du départ (0x50bf5b0) comble de pierre taillée le dessous du plancher le plus bas, puis pose deux
volées de marches devant l'entrée (0x50bfd00) : chaque marche descend d'un bloc tant que la suivante tombe dans
l'air, et la volée s'arrête au bord du chunk qui la pose. BDS pose les arbres après les structures ; fondations et
marches traversent donc les arbres de mc-rs (`canvas::undecorated`, partagé avec le portail en ruine).

Les gabarits du manoir, sans `DataVersion`, ont des noms d'avant Java 1.13 que BDS lit à sa façon : `stone_stairs` est
l'escalier de pierre taillée, toute `wooden_slab` devient une dalle de chêne, la citrouille orientée reste une
citrouille (`build_structure_blocks.py`, `undated_state`).

Mesure (graine 4817747595384169343, manoirs des chunks 352, 114 et 419, 337, outil `dump_mansion` puis comparaison
des chunks) : 99,24 et 99,99 % des blocs du manoir identiques, 98,82 et 99,78 % états compris. Les écarts d'état
restants sont des murets et des vitres : BDS recalcule leurs raccords à chaque pose d'un bloc voisin, dans l'ordre du
gabarit, et un muret posé sous un muret devenu haut ensuite reste bas ; mc-rs les calcule une fois le manoir posé
(`shapes::wall_shape`, règles relevées sur les 1 500 murets des deux manoirs). Les écarts de blocs du premier manoir
viennent du terrain sous ses fondations.

#### Vestiges de bastion

`bastion.rs` place les bastions sur la grille des forteresses du Nether (`nether_fortress.rs`, régions de 30
chunks) : un bastion quand le tirage `nextInt(6)` de la région vaut 2 ou plus et que le biome du coin du chunk de
départ n'est pas un delta de basalte. Ce test de biome est déduit des réponses de BDS et non lu dans son code :
`/locate structure bastion_remnant` rend les 49 réponses de BDS depuis le centre des régions -3 à 3, et les six
départs que BDS ne rend jamais tombent tous dans un delta de basalte. Comme pour la forteresse, `/locate` rend le
premier départ trouvé en anneaux de régions autour de celle de l'origine, x puis z croissants, et non le plus
proche ; il vise le centre du chunk de départ.

Le départ (0x4f3ee00 puis 0xd3ac6c0) continue le générateur du placement : rotation `nextInt(4)`, un des quatre
pools de départ (pont, salle du trésor, étable des hoglins, logements), puis un élément du pool. Les pièces sont
assemblées par `jigsaw_placement.rs` depuis le coin du chunk de départ, à y = 33 (niveau de la mer du Nether plus
un, 0xd3aca80), jusqu'à la profondeur 15 et dans 80 blocs autour du centre. Sans nom d'ancrage, BDS ne mélange
pas les blocs puzzle du départ et ne le décale pas (0xd3ab0e0). Pools, éléments et listes de processeurs sont
écrits en dur dans BDS et relevés dans `pools/bastion.json`.

Les créatures sont des gabarits `.mcstructure` d'une seule entité, raccordés comme les autres pièces. Dans ces
gabarits, l'état `rotation` d'un bloc puzzle tourné vers le haut ou le bas donne sa face supérieure (0 nord,
1 ouest, 2 sud, 3 est, convertisseur 0xd376010) : sans elle, les 33 raccords alignés vers le haut des gabarits du
bastion refusaient toute pièce de créature, l'assemblage divergeait dès la première et 70,5 % seulement des blocs
de l'étable relevée tombaient juste. Une entité tourne avec sa pièce comme ses blocs, le point `x` allant en
`1 - x`.

Chaque chunk rejoue le bastion avec un générateur semé par sa graine, comme la forteresse. Un coffre tire sa
graine de butin dans ce générateur après le test de la boîte du chunk (0xd3b7a10) : un coffre hors du chunk ne
tire rien, et les 11 graines de l'étable relevée sont celles de BDS. Les filons de magma du Nether remplacent la
blackstone du bastion : chez BDS, la décoration d'un chunk voisin passe après les structures du chunk. Le
générateur du Nether pose donc les structures de tous les chunks sources avant leur décoration ; la blackstone
changée en magma était le premier écart (260 à 490 blocs par bastion).

Mesure (graine 4817747595384169343, un bastion de chaque type relevé sur BDS 1.26.66.1, union des boîtes des
pièces hors terrain et décoration, test ignoré `list_bastion_pieces`) :

| Bastion | Pièces | Blocs identiques | États compris |
|---|---|---|---|
| Étable des hoglins (163, -207) | 107 | 99,70 % | 99,65 % |
| Salle du trésor (-2, 234) | 185 | 99,97 % | 99,95 % |
| Logements (-13, 671) | 98 | 99,94 % | 99,94 % |
| Pont (1169, 608) | 53 | 99,98 % | 99,98 % |

Les écarts restants sont de la décoration (champignons, verrues et tiges des forêts carmin) et quelques murets de
blackstone. Les coulées de lave ne sont pas comptées : BDS les fige en `lava` pendant le relevé, mc-rs les garde en
`flowing_lava`. Créatures, en nombre : les brutes sont celles de BDS dans les quatre bastions (10, 13, 8 et 10),
les piglins aussi dans la salle du trésor (22). Ailleurs, BDS a perdu des piglins et des hoglins pendant les deux
minutes du relevé (il en reste 15 sur 21 et 11 sur 14 dans l'étable) : leur définition les retire quand aucun
joueur n'est proche (`despawn_from_distance`). La barbe des bastions n'est pas appliquée au relief du Nether.

## Lacs de lave

BDS pose ses lacs dans `OverworldGenerator::postProcess` (0x517cd10), avant les donjons et les `feature_rules`,
avec le générateur du chunk de la passe des structures. Le lac d'eau n'est tiré que si un test sur la version du
monde passe, ce qui n'est pas le cas d'un monde neuf : avec ce tirage, les deux lacs de lave relevés près du point
d'apparition ne tombent plus à leur place. Le lac de lave est tiré une fois sur 8 par chunk, à
`y = nextInt(nextInt(120) + 8)`, gardé si y ≥ 60 et si y ≤ 63 ou une fois sur 10 : il n'y a donc de lacs de lave
qu'en surface. Il n'y a pas de lac de lave souterrain chez BDS (le `lake_lava_underground` de Java n'existe pas en
Bedrock), et celui que posait `decoration.rs` est retiré.

`LakeFeature` (0x51ce620, 0x51ce810) reprend celui de Java 1.17 en flottants 32 bits : descente sur la colonne
du coin de la boîte tant qu'elle est de l'air, 4 à 7 ellipsoïdes dans une boîte de 16 × 8 × 16, refus si une case
du bord est liquide au niveau 4 ou au-dessus, ou ni solide ni lave en dessous ; lave sous le niveau 4, air
au-dessus, herbe sur la terre et la terre stérile que le ciel voit, pierre sur les cases solides du bord (toujours
sous le niveau 4, une fois sur deux au-dessus). Les blocs nommés par le code de BDS (lave, pierre, terre, terre
stérile, herbe) sont lus dans les FNV-1 que BDS écrit à son initialisation. Un lac déborde sur les chunks voisins :
il est décidé sur le terrain avant features des chunks que touche sa boîte, le même pour chacun d'eux.

Mesure (graine 4817747595384169343, 10 × 10 chunks autour du point d'apparition) : BDS y a deux lacs de lave, aux
chunks -3, -1 et 1, -1 ; mc-rs pose les mêmes, 98 et 101 blocs de lave tous à la même place (tests
`lakes::tests`), et aucun autre. Les autres écarts dans leurs boîtes viennent du terrain (pierre chez BDS, terre chez
mc-rs, hors des cases du lac) et de la végétation.

## Donjons

BDS tire ses donjons dans `OverworldGenerator::postProcess` (0x517cd10), juste après le lac de lave et avec le
même générateur. Sur un monde neuf : 4 essais profonds en `y = nextInt(58) − 58`, puis 10 essais en
`y = nextInt(320)`, chacun en `(16 cx + 8 + nextInt(16), y, 16 cz + 8 + nextInt(16))`. `MonsterRoomFeature`
(0x51d8680) suit celui de Java 1.17 : refus si le sol ou le plafond n'est pas solide ou s'il n'y a pas de 1 à
5 ouvertures, puis salle d'air, murs de pierre taillée, sol moussu trois fois sur quatre, deux coffres au plus
(trois essais chacun, sur de l'air qui touche exactement un bloc solide) et le générateur au centre (squelette,
zombie, zombie ou araignée). Un coffre déjà posé compte comme bloc solide : son matériau, le bois, l'est.
mc-rs tirait un donjon une fois sur trois par chunk, avec une salle à lui ; il suit maintenant ces tirages
(`dungeons.rs`).

BDS pose les structures avant les donjons : un donjon peut s'ouvrir sur un couloir de mine, et ses blocs
remplacent ceux de la structure (une barrière de mine devient de la pierre taillée). mc-rs décide les donjons d'un
chunk sur le terrain avant features des chunks que leurs boîtes touchent, structures posées.

Mesure (graine 4817747595384169343) : les 7 générateurs relevés sur BDS sont posés à l'identique, position,
monstre et coffres compris (test `dungeons::tests::dungeons_match_bds`). Deux d'entre eux s'ouvrent sur une grotte en
nouilles, absente de mc-rs avant le 2026-12-06 (voir « Grottes de bruit »). BDS décide sur le monde tel qu'il est
à son `postProcess`, features des voisins déjà posées, mc-rs sur le terrain avant features (raccourci noté dans
`dungeons.rs`) ; aucun des 7 n'en dépend. Coût : 8 × 8 chunks générés à la suite passent de 7,4 à 10,0 s, le
terrain des chunks du bord étant calculé en plus et les structures posées deux fois ; le terrain calculé pour un
voisin sert à sa propre génération.

## Point d’apparition d’un monde neuf

Sans `/setworldspawn`, BDS 1.26.70.3 écrit le point d’apparition dans `level.dat` dès la création du monde, avant
tout joueur, sous la forme `(x, 32767, z)` : la colonne est choisie, la hauteur ne l’est pas encore. Le joueur
qui arrive reçoit dans `StartGame` ce point et une position à y = 32769,62, puis deux `Respawn` à l’état 0 sur la
colonne (yeux, puis pieds à y = 32768) et, une fois les chunks de la colonne générés, un `Respawn` à l’état 1 au
point d’arrivée. Le point reste `(x, 32767, z)` dans `level.dat`, pour tous les joueurs et après un redémarrage ;
un joueur qui revient (sauvegarde relue) est annoncé à sa position gardée, sans passer par la colonne. Le client
envoie encore quelques entrées depuis la hauteur annoncée avant de prendre le point trouvé : mc-rs les ignore
comme après une téléportation, BDS ne corrige rien.

La colonne vient de la recherche climatique de Java (`Climate.SpawnFinder`) : cercles de 512 blocs jusqu’à 2048
autour de l’origine, puis cercles de 32 blocs jusqu’à 512 autour du meilleur point, chaque point noté par sa distance
climatique aux deux cibles d’apparition (continentalité au-dessus de -0,11, étrangeté hors des rivières, profondeur
0) plus une pénalité de distance à l’origine. Chaque colonne relevée sur BDS tombe exactement sur ces cercles. Deux
écarts avec Java, trouvés sur les relevés : l’origine ne reste que si son climat atteint une cible (distance nulle),
sinon les cercles décident ; la pénalité vaut `d² / 64` (Java : `10⁸ × (d² / 2500²)²`). `worldgen/spawn_finder.rs`
rend la colonne de BDS sur 68 graines sur 70 : 60 graines lues dans le `level.dat` de mondes créés par BDS seul (sans
joueur ni Xbox Live), 10 relevées au banc ; les graines 57 et 73 diffèrent, écart ouvert. Le test `spawn_column_matches_bds`
garde la table.

Le point d’arrivée est sur la colonne, les pieds un bloc au-dessus du premier bloc à boîte de collision en partant du
haut (herbe, fleurs et litière traversées) : 10 graines sur 11 au même bloc, la onzième (graine 2) à un bloc près,
le relief de mc-rs étant plus bas. Sous un arbre (graine 1, colonne sous les feuilles d’un chêne), BDS tire au hasard
une colonne dégagée : (164, 165) puis (176, 165) sur deux relevés ; mc-rs prend la plus proche (`shortcut:` dans
`world/default_spawn.rs`). Le calcul se fait sur le fil `default-spawn`, hors de la boucle principale. Les autres
générateurs gardent la recherche par carrés autour de l’origine.

Suite `apparition` du banc (graine 21, colonne (-251, 157) loin de l’origine) : création du monde, reconnexion et
redémarrage, 3 harnais sur 3 contre BDS 1.26.70.3.

## Décoration

Densités lues dans les données Java (`biome.features`, `placed_feature`, `configured_feature`) : herbe, fleurs,
fougères, lianes, bambou, canne à sucre, cactus, arbustes morts, citrouilles, melons, champignons, lichen luisant,
litière de feuilles, buissons, baies, nénuphars, varech, herbe marine, coraux et cornichons de mer, géodes, spéléothèmes,
grottes luxuriantes, deep dark. Les arbres suivent la composition vanilla de chaque biome
(`random_selector`) et les formes d'arbres d'Allay (`trees.rs`).

Le harnais `surface` de `bds-capture parity -only chunks` relève des écarts dans la position de l’herbe et des
fleurs. Hors des biomes que couvrent les règles de BDS portées (ci-dessous), ces plantes utilisent encore les tirages
de mc-rs.

### Herbe, fleurs et buissons des règles de BDS

`surface_decor.rs` rejoue les règles de `definitions/feature_rules` de BDS que `scripts/dev/build_surface_decor.py`
traduit dans `data/worldgen/bedrock/surface_decor.json` : pour l’instant, l’herbe et les hautes herbes des plaines
(`plains_first_double_plant_grass_feature`, `plains_after_surface_tall_grass_feature_rules`), leurs fleurs
(`plains_after_surface_flowers_feature_rules`) et les buissons de onze biomes
(`overworld_after_surface_bush_feature_rules`). Dans ces biomes, `decoration.rs` ne pose plus l’herbe, les fleurs ou
les buissons qu’une règle couvre.

Tirages de BDS (moteur des règles, Windows `0x14580b170`) :

- un MT19937 de graine `rule_seed(graine du chunk, FNV-1 64 bits du nom de la règle)` tire la chance
  (`{numerator, denominator}` : pas de tirage si les deux sont égaux), puis x et z avec `nextInt(16)`, à la hauteur
  `query.heightmap` ; dans un chunk à plusieurs biomes, la position doit avoir le biome de la règle ;
- un second MT19937 de même graine sert à la feature, pour toutes ses itérations ;
- `scatter_feature` tire ses décalages dans l’ordre `coordinate_eval_order`, puis la feature imbriquée avec le même
  générateur ;
- `single_block_feature` tire toujours `nextInt(poids total)`, même avec un seul bloc ; la double herbe tire une fois,
  et une seconde quand la moitié basse est posée ;
- `LegacyFlowerFeature` (ELF `0x51d18f0`) ne tire rien si l’origine n’est pas de l’air, choisit la fleur
  (`query.noise(x / 200, z / 200) < -0,8` donne une tulipe), puis fait ses essais, six tirages par décalage.

Chaque chunk rejoue les règles de ses huit voisins et les siennes, et n’écrit que dans sa grille. Les tirages qui
dépendent du monde lisent la hauteur du bruit (`chunk_surfaces`) et les cases déjà prises par les règles précédentes,
les mêmes depuis tous les chunks : aucune couture. Les plans d’un chunk d’origine sont gardés en cache.

Plaines de la graine 4817747595384169343, chunks (-45, -109) à (-38, -102), comparées à BDS 1.26.70.3 : 74,6 % des
3 151 plantes de BDS au même bloc (17,0 % avant), 78,9 % dans la même colonne. 83,7 % des colonnes ont le même bloc
de surface à la même hauteur, et ces colonnes portent 86,5 % des plantes au même bloc. Le prototype Python des mêmes
règles, lancé sur le terrain de BDS, retrouvait 98,98 % des plantes : le reste de l’écart vient du relief et de la
hauteur, que la carte de BDS mesure après les arbres et les structures. Village des plaines (-44, -94) de la suite
`structures` : 51,2 % des plantes au même bloc (6,1 % avant), 96,96 % des blocs de la boîte identiques (96,93 %).
Générateur `noise` sur un cœur, mesures en alternance sur une machine que chargent d’autres serveurs : 22,3 s pour 797 chunks avant, 22,7 s après (+2 %).

Restent les tulipes (ordre supposé, commentaire `shortcut:`), les fleurs des autres biomes (autre variante de
`LegacyFlowerFeature`), les arbres hors des deux forêts (features C++ héritées), citrouilles, cannes à sucre et champignons, et la hauteur
lue sous les arbres et les structures.

### Forêt de bouleaux : arbres et fleurs sauvages des règles de BDS

`birch_forest_before_surface_wildflowers_feature_rules` pose les fleurs sauvages et
`birch_forest_surface_trees_feature` les arbres (`LegacyTreeFeature` de la forêt de bouleaux, dix arbres). Les données viennent
du pack de BDS 1.26.70.3 (`birch_tree_feature`, `fallen_birch_tree_feature`, agrégats et chances) ; BDS construit
en C++ quelques features que le pack n’a pas (`optional_fallen_birch_tree_feature`, `optional_beehive_feature`,
`optional_log_mushrooms_feature`…), et `build_surface_decor.py` les lit dans `definitions/features`, qui les décrit
sous la même forme. Les étiquettes de blocs (`query.any_tag('dirt')`) viennent de la table d’Allay, relevée sur BDS.
La chance de la ruche, une expression Molang sur les étiquettes du biome, est calculée pour chaque biome de mc-rs.

Tirages relevés sur BDS 1.26.70.3 et dans le code 1.26.52.3 :

- `LegacyTreeFeature` (ELF `0x51d7b00`) : `nextInt(10)`, et si 0, `nombre × nextFloat()` arbres ; sinon
  `max(7, nextInt(10)) + nombre − 7`. Pour chaque arbre, z puis x (`nextInt(14) + 1`), à la hauteur du bruit ;
- `aggregate_feature` (ELF `0xd4100e0`) : même origine pour chaque feature, arrêt au premier échec ou au premier
  succès selon `early_out` ; un `scatter_feature` à chance tire `nextInt(dénominateur)` ou `nextFloat()` une fois
  avant ses itérations (ELF `0xc81dab0`) ;
- tronc simple (ELF `0xd297980`) : hauteur `min + nextInt(max − min)`, puis la place (ELF `0xd398050`) : le bloc
  du dessous dans `may_grow_on`, le volume du tronc (rayon 0 à la base, 1 au-dessus, 2 depuis la hauteur − 1) fait
  d’air, de blocs de `may_replace` ou de `may_grow_through`. Un bouleau de BDS a un bloc d’herbe dans l’anneau de
  rayon 1, et le prototype retrouve 158 troncs sur 169 avec `may_grow_through`, 138 sans ;
- feuillage simple (ELF `0xd2dd1b0`) : seuls les coins tirent leur chance de variation, sauf quand elle est
  certaine (1/1), soit douze tirages pour un bouleau, puis un `nextFloat()` pour la ruche ;
- tronc tombé (ELF `0xd2d39f0`, une chance sur 80) : longueur, direction `nextInt(4)`, écart `nextInt(2) + 2`,
  bûches posées si au plus deux cases de suite ne les portent pas, une décoration par bûche (champignon une fois sur
  dix) ;
- fleurs sauvages (`FlowerBedFeature`, ELF `0x51c0110`) : `nextInt(4)` pour la croissance, puis `nextInt(4)` pour la
  direction, dans l’ordre sud, ouest, nord, est. Les 500 fleurs du prototype posées à la place d’une fleur de BDS ont
  toutes son état.

La hauteur d’un arbre est celle du bruit, sans les fleurs sauvages de la passe précédente ni les arbres déjà posés :
168 troncs sur 192 dans leur colonne de BDS ainsi, 142 en comptant les fleurs. Le prototype Python, qui voit le
terrain final de BDS (où les troncs ont remplacé les fleurs), ne peut pas trancher ce point.

Forêt de bouleaux de la graine 4817747595384169343, chunks (-82, 30) à (-75, 37), comparée à BDS 1.26.70.3 sur les
8 220 colonnes de ce biome : 70,3 % des cases d’arbres au bloc de BDS (16,3 % avant), 52,6 % des plantes
(10,6 %), troncs dans la même colonne 168 sur 192 (7). Les plaines (74,2 % des plantes) et la forêt ne changent
pas. Générateur `noise` sur un cœur, meilleure de trois passes en alternance : 15,84 s pour 797 chunks avant,
15,85 s après. Les écarts restants viennent du relief (une colonne d’un bloc plus haute chez mc-rs déplace ou refuse
un arbre), des chunks dont mc-rs mélange deux biomes là où BDS n’en a qu’un, et du sol des colonnes voisines, pris
pour de l’herbe (commentaire `shortcut:`). Le tapis de feuilles de `decoration.rs` n’est plus posé là où les règles
posent les arbres.

Restent dans ce biome : l’herbe, les fleurs, les champignons et les citrouilles de la passe
`after_surface_pass` et le coût exact d’un champignon sur une bûche (cinq tirages mesurés, sept dans le code 1.26.52.3).

### Forêt : chênes, chênes à branches, lianes, tapis de feuilles, fleurs et herbe

`forest_surface_trees_feature` pose les arbres de la forêt (`LegacyTreeFeature` de type 6, dix arbres) et
`forest_first_foliage_feature`, à la passe `first_pass`, les lilas, rosiers et pivoines de la forêt et de la forêt de
bouleaux. Avec le tapis de feuilles, actif en 1.26.70.3, la liste d’arbres est `select_birch_tree_with_leaf_litter_feature`,
`fancy_oak_tree_with_leaf_litter_and_optional_beehive` et `select_oak_tree_with_leaf_litter_feature` : trois agrégats
du pack qui posent l’arbre puis `scatter_leaf_litter_feature` (96 essais).

Tirages relevés sur BDS 1.26.70.3 et dans le code 1.26.52.3 :

- sélecteur de la forêt (ELF `0x51eabe0`), tiré avant z et x : le bouleau quand `nextInt(5)` vaut 0, sinon le chêne à
  branches quand `nextInt(10)` vaut 0, sinon le chêne ;
- chêne (`select_oak_tree_feature`) : un chêne tombé une fois sur 80, sinon un chêne à lianes une fois sur 12, sinon un
  chêne qui peut porter une ruche. La décoration du tronc (ELF `0xd399270`) tire `nextFloat()` pour les côtés x − 1,
  x + 1, z − 1 et z + 1 quand sa chance est sous 100 %, et pose la liane sur l’air ; les feuilles posées ensuite la
  recouvrent. États relevés sur BDS : `vine_direction_bits` vaut 8 quand la bûche est à l’est de la liane, 1 au sud,
  4 au nord, 2 à l’ouest ;
- chêne à branches (`FancyTreeTrunk`, ELF `0xd2d4490`), le grand chêne de Java : hauteur `5 + nextInt(12)`, raccourcie
  au premier bloc qui bouche la colonne (échec avant la sixième case) ; de la couche `hauteur − 4` jusqu’à
  `0,3 × hauteur`, chaque branche tire deux `nextFloat()` (longueur, puis angle lu dans une table de 65 536 sinus),
  même quand elle est refusée, et les lignes arrondissent par troncature vers zéro. Viennent ensuite le feuillage de
  chaque nœud (`FancyTreeCanopy`, ELF `0xd2d40f0`, quatre disques de rayon 2, 3, 3 et 2), le tronc, puis les
  branches, couchées sur l’axe où elles s’écartent le plus du tronc ;
- tapis de feuilles : `FlowerBedFeature`, tiré comme les fleurs sauvages (croissance 0 à 3, quatre directions) ;
- `forest_foliage` (ELF `0x51d1e10`) : `nextInt(5) − 3` tours, donc un tour une fois sur cinq, une plante par
  `nextInt(3)` (0 lilas, 1 rosier, 2 pivoine, relevé sur BDS : les trois blocs sont des globales absentes du fichier),
  puis cinq points (x, z, puis y sous la hauteur + 32) où `DoublePlantFeature` (ELF `0x49a1160`) fait 64 essais de
  six tirages bruts chacun.

Les chunks où BDS ne pose aucun arbre de forêt ont une rivière à leur colonne d’origine : la règle suit le biome de ce
point, comme dans mc-rs. Dans le chunk (-20, -3), le premier chêne de BDS échoue après ses trois tirages (chute,
lianes, hauteur), et le deuxième arbre tombe alors sur le chêne à branches de BDS : de l’herbe occupait le volume du
tronc. BDS décore les chunks dans l’ordre où ils se chargent, et l’herbe d’un voisin déjà décoré est là ; mc-rs
décore chaque origine à part et ne la voit pas (commentaire `shortcut:` sur l’ordre des chunks).

Avant ses essais, `DoublePlantFeature` refuse un point plus de 4 blocs au-dessus d’une hauteur que BDS garde par chunk
(`LevelChunk + 0xfd8`), non lue. mc-rs prend la colonne la plus haute du bruit plus 10 (commentaire `shortcut:`) :
le prototype sur le terrain de BDS retrouve toutes les fleurs doubles de la forêt de bouleaux (19) et 15 sur 17 en
forêt avec une marge de 8 à 12, 19 et 5 sans marge, 19 (et 10 de trop) et 15 sans le test.

Forêt de la graine 4817747595384169343, chunks (-22, -6) à (-15, 1), comparée à BDS 1.26.70.3 sur les 5 077 colonnes
de ce biome : 68,1 % des cases d’arbres au bloc de BDS (9,4 % avant), 44,0 % des plantes (7,6 %), 53 troncs de chêne
sur 74 dans leur colonne (1), 19 lianes sur 37 (0), 727 cases de tapis de feuilles sur 1 481 (109) et 26 fleurs
doubles sur 34 (0). Un chêne à branches posé au même pied que chez BDS a ses 706 cases de bûches et de feuilles
identiques. Forêt de bouleaux : 70,8 % des cases d’arbres et 55,6 % des plantes (70,3 et 52,6 %), 32 fleurs doubles
sur 38 (0). Plaines inchangées (74,2 % des plantes). Générateur `noise` sur un cœur, meilleure de trois passes en
alternance : 13,4 s pour 797 chunks avant, 13,2 s après.

Restent dans la forêt l’herbe, les fleurs, les champignons, les citrouilles et le buisson à lucioles de la passe
`after_surface_pass`, et les écarts de relief.

### Plaines : chênes et nids d’abeilles

`plains_surface_trees_feature` pose les arbres des plaines et des plaines à tournesols : `LegacyTreeFeature` de
type 11, un vingtième d’arbre par chunk. Son sélecteur (ELF `0x51eb170`) donne le chêne à branches qui peut porter un
nid quand `nextInt(3)` vaut 0, sinon `select_oak_tree_feature` ; le troisième arbre de la liste,
`oak_tree_with_beehive_feature`, n’est jamais tiré.

Le nid est une chaîne de features du pack, portée pour tous les arbres qui en ont un :

- `optional_beehive_feature` : chance de 5 % dans les plaines, 3 % en forêt de fleurs, 0,035 % en forêt et en forêt
  de bouleaux, nulle et sans tirage tant qu’aucune dispersion n’a tourné dans la passe (voir « Forêt de fleurs ») ;
- `beehive_search_feature` (`SearchFeature`, ELF `0xd305930`) : essaie le nid à chaque hauteur, du pied de l’arbre
  jusqu’à 12 blocs au-dessus, et s’arrête à la première réussite. Le pack 1.19.0 donne 12, et il passe avant le 6 de
  `definitions/features` ;
- `select_beehive_feature` (`WeightedRandomFeature`, ELF `0xd325480`) : un `nextInt(3)` choisit l’ordre des côtés
  (est, sud, ouest, ou l’une de ses deux rotations) ; le premier côté qui réussit garde le nid ;
- `beehive_feature` (`SingleBlockFeature`, ELF `0xd30bc80`) : tire un entier, puis pose le nid sur l’air quand le
  bloc du dessus est une feuille de chêne, de bouleau, de palétuvier ou de cerisier et que deux des quatre côtés
  touchent ce qu’ils demandent (une bûche au nord, à l’est ou à l’ouest, de l’air au sud). Les blocs `leaves` et
  `log` du pack, à l’ancien nom, passent par les schémas de mise à jour de PocketMine-MP.

Relevé sur BDS 1.26.70.3 : 60 arbres posés par `/place feature` sur un sol plat (chêne, bouleau et chêne à branches avec
nid) donnent 60 nids `direction=0`, tous contre le tronc (20 à l’est, 24 au sud, 16 à l’ouest) et juste sous la
première feuille de leur colonne. BDS les enregistre avec un `Beehive` à `ShouldSpawnBees: 0` et sort deux ou trois
abeilles par nid (142 en tout, dont 8 petites). mc-rs pose le nid et son `Beehive`, sans les abeilles (commentaire
`shortcut:`).

Les arbres des plaines sont rares : trois rectangles de 8 × 8 chunks de la graine 4817747595384169343 en ont trois,
tous dans la colonne de BDS, deux à la même hauteur et le troisième un bloc plus haut (relief). Cases d’arbres des
plaines au bloc de BDS : 94 sur 119 dans le rectangle (-45, -109) et 87 sur 87 dans le rectangle (-45, -118), aucune
avant. Aucun nid dans ces relevés. Forêt (68,1 % des cases d’arbres, 44,0 % des plantes) et forêt de bouleaux
(70,8 % et 55,6 %) inchangées.

L’herbe et les fleurs de la forêt viennent de trois règles du pack 1.26.70.3, toutes après la surface :
`forest_after_surface_tall_grass_feature_rules` (deux fois 32 essais d’herbe, dans les forêts qui ne sont pas des
taïgas), `overworld_after_surface_tall_grass_feature_rules` (une fois, dans les biomes de l’Overworld qui n’ont pas
leur propre règle : plaines enneigées, collines, forêt de fleurs, océans…) et
`overworld_after_surface_flowers_feature_rules` (une chance sur 32, la fleur de sorte 2 de la savane, dans 40
biomes dont la forêt, la forêt de bouleaux et la taïga). L’ancienne herbe et les anciennes fleurs de mc-rs
s’arrêtent dans ces biomes.

Dans une plaine enneigée de BDS, la neige est là où ces règles mettraient l’herbe : 5 herbes, toutes sous un arbre,
où mc-rs en posait 235 à découvert. La neige de BDS couvre aussi les feuilles, donc elle tombe après les arbres ;
`freeze_top_layer` met désormais la neige à la place d’une herbe, d’une fougère ou d’une fleur au sommet d’une colonne
froide (10 herbes, 3 au bloc de BDS, et 7 277 couches de neige au bloc sur 7 969, 7 049 avant). Que BDS pose sa neige
avant les plantes, et non sur elles, changerait aussi les tirages des plantes après un essai manqué (`shortcut:`).

Cases de plantes au bloc de BDS, biome par biome : forêt 53,7 % (45,9 % avant ; herbe 107 sur 220, 20 avant), forêt
de bouleaux 80,8 % (55,3 %), forêt de fleurs 72,6 %, taïga 56,2 % (55,7 %). Par rectangle : forêt 66,2 % (63,1 %),
forêt de bouleaux 66,8 % (46,3 %), taïga 24,6 % (19,9 %), plaines enneigées 46,7 % (41,2 %), forêt de fleurs 74,9 %
(68,3 %), marais 48,6 % (40,0 %), jungle 12,3 % (12,1 %) ; savane et plaines inchangées. Les fleurs de la forêt ne
sont qu’à 1 sur 18 au même bloc : l’origine d’une touffe se lit sur le bruit, sans les arbres (voir « Savane »).

Restent les abeilles des nids générés et les quatre lilas de la forêt de BDS que mc-rs n’a pas.

### Forêt de fleurs : arbres, lilas et fleurs du bruit

La forêt de fleurs a ses propres règles dans le pack :

- `flower_forest_first_foliage_feature`, à la passe `first_pass` : `forest_foliage` de type 0 (ELF `0x51d1e10`),
  `nextInt(5) - 1` tours, avec les lilas, rosiers et pivoines de la forêt ;
- `flower_forest_surface_trees_feature` : `LegacyTreeFeature` de type 4 (constructeur ELF `0x51d3ea0`), six arbres.
  Son sélecteur (ELF `0x51ea9a0`) tire comme celui de la forêt. Sa liste, lue dans le binaire, est
  `select_birch_tree_feature`, `fancy_oak_tree_with_optional_beehive_feature` et
  `oak_tree_with_optional_beehive_feature`, sans tapis de feuilles ;
- `flower_forest_after_surface_flowers_feature_rules`, à la passe `after_surface_pass` : trois tours, chacun à une
  chance sur deux, de `scatter_flower_forest_flower_feature` (96 essais, x et z en triangle de ± 6, y à ± 2) vers
  `legacy:flower_forest_flower_feature`. La règle `flower_forest_surface_flowers_feature` porte le tag `deprecated`
  et ne tourne pas.

La fleur (`LegacyFlowerFeature`, ELF `0x51d18f0`, choix en `0xd2d6c50`, sorte 0) ne fait aucun tirage : elle vient du
bruit des fleurs en (x / 48, z / 48), ramené entre 0 et 0,9999 par `(bruit + 1) / 2`, qui désigne une case d’une table
de onze fleurs relevée sur BDS : coquelicot (deux cases), allium, houstonie bleue, tulipes rouge, orange, blanche et
rose, marguerite, bleuet et muguet. Aucun pissenlit.

La chance du nid d’abeilles lit le biome par `query.has_biome_tag`. Les paramètres Molang naissent une fois par chunk
et par passe (ELF `0xc7544e0`), sans source de blocs. Chaque `scatter_feature` (ELF `0xd2fd4e0`) les copie, pose la
source de blocs dans l’original, puis évalue sa chance sur la copie : tant qu’aucune dispersion n’a tourné dans la
passe, l’expression ne trouve aucun tag, vaut 0 et ne tire rien. Sur BDS 1.26.70.3, le premier chêne de chaque chunk
de forêt de fleurs prend 13 tirages (la hauteur et les douze coins du feuillage), les suivants 14. Le bouleau et le
chêne des plaines passent d’abord par la dispersion de leur arbre tombé et tirent toujours la chance. mc-rs applique
la règle à toutes les dispersions ; un chêne à branches qui ouvre la passe dans les plaines ne tire donc pas la
chance non plus (cas non relevé).

Forêt de fleurs de la graine 4817747595384169343, chunks (-109, 51) à (-102, 58), comparée à BDS 1.26.70.3 sur les
9 240 colonnes de ce biome : 73,9 % des cases d’arbres au bloc de BDS (5,2 % avant), 58,4 % des plantes (6,7 %),
65 troncs de chêne sur 88 dans leur colonne (33 sans la règle de la chance du nid), 13 troncs de bouleau sur 19, et
180 cases de fleurs doubles chez BDS pour 188 chez mc-rs, dont 121 au même endroit. Forêt, forêt de bouleaux et
plaines inchangées (68,1 %, 70,8 % et 79,0 % des cases d’arbres).

Restent les arbres que BDS refuse parce qu’un voisin déjà décoré occupe leur volume (ordre de chargement des chunks,
voir « Forêt »), l’herbe et les écarts de relief.

### Taïga et plaines enneigées : pins, épicéas et plantes

`taiga_surface_trees_feature` pose les arbres de la taïga et de la taïga enneigée (`LegacyTreeFeature` de type 14,
dix arbres) ; son sélecteur (ELF `0x51eb4d0`) donne `pine_tree_feature` quand `nextInt(3)` vaut 0, sinon
`select_spruce_tree_feature`, et tire donc comme celui des plaines. `ice_surface_trees_feature` pose ceux des plaines
enneigées (type 7, un dixième d’arbre par chunk) : sa liste n’a que `select_spruce_tree_feature`, pris sans tirage
(ELF `0x51ead10`). L’épicéa est un épicéa tombé une fois sur 80, sinon un épicéa à lianes une fois sur 12, sinon un
épicéa simple.

Pièces nouvelles, lues dans le code 1.26.52.3 :

- `height_modifier` du tronc (ELF `0xd297980`) : tiré comme la hauteur, après le test du volume fait sur la hauteur
  tirée, il s’ajoute au nombre de bûches (`-2 + nextInt(3)` pour l’épicéa). Le feuillage part de la dernière bûche ;
- feuillage du pin (`PineTreeCanopy`, ELF `0xd2dab10`) : hauteur `3 + nextInt(2)`, rayon maximal
  `base_radius + nextInt(hauteur + 1)`, puis `hauteur + 1` couches à partir d’un bloc au-dessus de la dernière
  bûche. L’anneau, sans ses coins, grandit d’un bloc par couche jusqu’au rayon maximal et perd un bloc à
  l’avant-dernière couche. Une feuille n’est posée que sur un bloc de `may_replace` ;
- feuillage de l’épicéa (`SpruceTreeCanopy`, ELF `0xd298430`) : il cherche le pied du tronc en descendant jusqu’au
  premier bloc posé sur un bloc de `may_grow_on`, tire `lower_offset`, `upper_offset` et `max_radius`, puis un premier
  rayon `nextInt(max − min)` sur la plage de `max_radius` (`nextInt(2)`, lu dans l’assembleur). Les couches vont de
  `upper` au-dessus de la dernière bûche jusqu’à `lower` au-dessus du pied ; l’anneau grandit jusqu’à un plafond
  (d’abord 1), puis retombe à 0 la première fois et à 1 ensuite, et le plafond monte alors d’un bloc jusqu’au rayon
  maximal. C’est le feuillage de l’épicéa de Java.

La liste `may_grow_on` de l’épicéa à lianes nomme la terre labourée avec ses huit humidités ; mc-rs compare les
listes par nom et garde le seul nom.

Taïga de la graine 4817747595384169343, chunks (-154, -154) à (-147, -147), comparée à BDS 1.26.70.3 sur les
7 628 colonnes de ce biome : 79,4 % des cases d’arbres au bloc de BDS (17,8 % avant), 83 troncs d’épicéa ou de pin
sur 102 dans leur colonne (11), dont 78 à la même hauteur et de la même taille. Un tronc placé comme chez BDS a ses
feuilles identiques (47 arbres sans aucun écart, les autres ne diffèrent que par les feuilles d’un voisin). Les
tirages par arbre concordent : 8 pour un épicéa, 3 pour un pin. Plaines enneigées, chunks (-22, 126) à (-15, 133),
8 400 colonnes : 3 épicéas sur 3 à leur place, 63,3 % des cases d’arbres (30,9 %). Forêt, forêt de bouleaux, forêt
de fleurs et plaines inchangées. La taïga enneigée suit la même règle, sans relevé.

Les plantes de la taïga viennent de six règles du pack 1.26.70.3 : les grandes fougères du premier passage
(`taiga_first_double_plant_fern_feature`, une chance sur 5), les buissons de baies (une chance sur 32, une sur 384
dans la taïga enneigée), les champignons bruns (une sur 4) et rouges (une sur 256) et 32 essais de
`select_taiga_plant_feature` (fougère 4 fois sur 5, herbe sinon) après la surface. Le pack écrit la fougère
`minecraft:tallgrass` de type `fern` : c’est le bloc `minecraft:fern` de 1.26.70. Deux règles demandent l’ordre `zxy`,
z tiré avant x ; le fichier des règles le garde (`z_first`).

Trois features sont codées par BDS, lues dans le code 1.26.52.3 :

- `SweetBerryBushFeature` (ELF `0x498f7d0`) : sur de l’air au-dessus d’un bloc d’herbe, un buisson de croissance
  `nextInt(8)`, puis le décalage suivant tiré en x, z, puis y. Le registre des features (ELF `0x4e2bb50`) lui donne
  le nombre d’essais des deux champignons, 64 ou 1 selon un drapeau du niveau : un seul, comme eux ;
- `MushroomFeature` (ELF `0x49b9020`) : sur de l’air au-dessus d’un bloc qui le porte, le champignon n’est posé qu’à
  l’ombre (ELF `0x49ec660`) : sa colonne, ses quatre voisines, les quatre diagonales et les quatre colonnes à deux
  blocs doivent être sous la carte des hauteurs de la lumière, ou avoir un bloc opaque dans les dix au-dessus. Les
  feuilles comptent : les huit champignons bruns de la taïga de BDS passent tous le test avec elles, aucun sans
  elles. Deux listes de blocs, non lues, dispensent du test. Les deux champignons d’une forêt de bouleaux de BDS
  poussent à découvert sur un tronc tombé : ici, une bûche en dispense ;
- `DeadBushFeature` (ELF `0x499c930`) : descente tant que le bloc est de l’air ou des feuilles, arrêtée un bloc sous
  le premier autre bloc, puis quatre essais à un décalage tiré en z, y et x autour de ce point.

Même taïga : 55,7 % des cases de plantes au bloc de BDS (15,1 % avant). Les 15 buissons de baies sont à leur bloc
avec leur croissance, 55 fougères sur 84 et 21 grandes fougères sur 35. Les champignons ne sont que 2 sur 8 au même
bloc et mc-rs en pose 5 : l’ombre ne voit que les arbres du chunk d’origine (`shortcut:` dans `Proxy::shaded`). Les
arbres des chunks voisins nord et ouest n’en mettent que 3 au bloc (voir « Décor des chunks voisins »).
Sur tout le rectangle, 19,9 % des cases de plantes (8,0 %) : la forêt qui le borde n’a pas
encore ses règles d’herbe. L’ancienne pose de buissons de baies de mc-rs s’arrête dans les biomes dont les règles
posent l’herbe. Forêt, forêt de bouleaux, plaines enneigées, savane, jungle, marais, plaines et forêt de fleurs
inchangées.

Les règles de plantes de la méga-taïga (champignons, buisson mort et `select_taiga_plant_feature`) passent avec
celles de la taïga, sans relevé : la règle des grandes fougères couvre aussi la méga-taïga, et l’ancienne herbe de
mc-rs s’y arrête.

### Troncs au-dessus du vide

Sur les zones relevées, mc-rs posait des troncs sans rien dessous, que BDS n’a jamais : 3 dans la savane, 4 dans la
méga-taïga (dont un épicéa géant de 69 bûches), 5 dans la grove, 3 dans la jungle. Chacun était entier, à
l’intérieur d’un chunk, au-dessus d’une colonne vide jusqu’au plancher d’une grotte, d’un lac de lave ou d’une eau.
Les règles décident chaque arbre sur la hauteur du bruit (`chunk_surfaces`), la même pour tous les chunks qui
rejouent la règle, et cette hauteur ne voit pas les canyons ni les grottes creusés avant la décoration. BDS, qui lit
le monde, pose l’arbre sur le sol creusé (un acacia de la savane, 4 blocs plus bas) ou ne le pose pas.

Chaque chunk garde maintenant, après ses carvers, les colonnes dont le sommet du bruit a été vidé, avec le plus haut
bloc qui y reste, l’air sauté et un fluide gardé (`carved_columns`, `noise_chunk.rs`). Le plan d’un chunk d’origine
lit celles de ce chunk seulement : la hauteur y est le sol creusé, et ce bloc est celui qu’un arbre demande comme
sol. Un arbre tiré là pousse sur la terre ou l’herbe creusée, et pas sur l’eau, la lave ou la pierre. Le terrain de
base d’un voisin pas encore généré est calculé pour lui et repris à sa génération, comme pour les lacs et les
donjons. Test : `no_trunk_over_a_carved_column`.

Après correction, il ne reste aucun tronc dans le vide dans la savane, la grove et la jungle. Les cases d’arbres au
bloc de BDS passent de 84,6 à 85,6 % dans la savane, de 74,7 à 75,4 % dans la méga-taïga et de 30,4 à 31,3 % dans
la jungle ; celles de la grove ne changent pas. L’acacia de la colonne (-22, 7) n’est pas posé du tout : la grotte de
mc-rs y laisse de la pierre là où BDS laisse de la terre. Reste dans la méga-taïga un épicéa géant au-dessus d’un lac
de lave. Les lacs sont posés après les carvers, et le lac d’un voisin lit le terrain des chunks qui l’entourent : les
prendre en compte faisait arriver la vue complète 12 à 13 s après l’entrée en jeu (3 à 6 s sans les lacs)
(`shortcut:` dans `noise_chunk.rs`). Les deux bûches de la jungle de bambous sans rien dessous sont des buissons
posés sur des tiges de bambou que BDS n’a pas à cet endroit.

`bds-capture genbench`, mc-rs seul, binaires de `main` et de la branche en alternance, machine au repos (deux autres
paires, faussées par un jeu lancé à côté, ne comptent pas) : vue complète 2,8 à 3,2 s après l’entrée en jeu (`main`
2,7 à 3,1 s), téléportation complète en 3,4 à 3,6 s et une fois 6,3 s (`main` 3,5 à 4,1 s), dans la plage de BDS
(1,9 à 4,7 s et 8,1 à 10,0 s). Sur un thread épinglé, `noise_generation_throughput` donne 22,7 et 25,9 s pour les 797
chunks, contre 23,3 et 27,7 s pour `main`.

### Décor des chunks voisins

Le plan d’un chunk d’origine est calculé seul : ses tirages ne voient que ses propres blocs. Sur BDS, un chunk se
décore après une partie de ses voisins, dans l’ordre où les chunks se chargent, et voit leurs arbres. Plusieurs
écarts y ont été rattachés : l’ombre des champignons de la taïga, les lianes de la jungle, les troncs de jungle et
de méga-taïga en trop. Deux variantes ont été mesurées le 19 décembre sur les relevés de BDS 1.26.70.3, le plan de
chaque chunk voyant ceux de ses voisins nord et ouest, calculés sans leurs propres voisins pour que le résultat ne
dépende pas du chunk qui le calcule.

Quand les blocs voisins comptent pour tout, les arbres reculent partout : de 31,3 à 14,2 % des cases d’arbres au
bloc de BDS dans la jungle, de 83,4 à 66,5 % dans le marais, de 75,4 à 43,4 % dans la méga-taïga. Avec les voisins
sud et est, 18,5 et 67,1 %. Un arbre qu’une feuille voisine empêche de pousser ne tire pas son houppier, et tous
les arbres suivants du chunk se décalent ; les relevés de BDS ne montrent pas ce décalage, donc BDS n’y voit pas les
arbres voisins au moment de poser les siens.

Quand les arbres voisins servent seulement aux lianes et à l’ombre des champignons, sans arrêter d’arbre, le gain
est nul : 1 312 lianes de la jungle au bloc de BDS sur 6 035 (1 311 avant), 1 951 sur 2 327 dans le marais (sans
changement), 3 champignons de la taïga sur 8 (2 avant). Dans la jungle, les lianes manquent parce que les arbres
diffèrent : mc-rs pose 296 troncs là où BDS en a 167. Aucune des deux variantes n’est gardée ; le patch de la
seconde doublait le calcul des plans pour ce gain.

### Grove : pins et épicéas de montagne

Dans la grove, sans `LegacyTreeFeature`, `grove_pine_tree_feature` pose trois fois
`mountain_pine_tree_feature` et `grove_spruce_tree_feature` pose `Math.Random(10, 11)` fois
`optional_mountain_spruce_tree_feature`, l’épicéa de montagne une fois sur trois (33 sur 100). Les deux lisent la
hauteur par `query.above_top_solid`, que mc-rs prend comme la carte des hauteurs : ses couches de neige viennent
après la décoration, et le bloc du sommet est plein. `Math.Random(10, 11)` est pris comme 10 (`shortcut:` dans
`build_surface_decor.py`) : avec 11, mc-rs pose 8 colonnes de troncs de plus, dont 2 sur un tronc de BDS. Un arbre
posé directement par une règle compte maintenant parmi les arbres d’un biome, ce qui arrête l’ancienne pose de
mc-rs dans la grove, le seul biome où cela change quelque chose.

Relevé sur BDS 1.26.70.3, graine 4817747595384169343, chunks (-194, -172) à (-187, -165) : 6 864 colonnes de grove,
7 379 de taïga enneigée, 1 646 de pics gelés. Dans la grove, 65,3 % des cases d’arbres au bloc de BDS (14,8 % avant),
8 390 cases chez mc-rs pour 8 383 chez BDS ; 196 des 268 colonnes de troncs de BDS ont leur tronc chez mc-rs, qui
en pose 285. Sur le rectangle, 69,3 % des cases d’arbres (43,0 %). Des 89 troncs de mc-rs sans tronc de BDS dans
leur colonne, 35 sont là où BDS a une couche de neige, peut-être posée avant les arbres (`shortcut:`, à reprendre
quand les couches de neige des biomes froids suivront l’ordre de BDS).

### Méga-taïga : pins et épicéas géants, podzol et rochers

Les arbres de la taïga de pins anciens (`old_growth_pine_taiga`) et de la taïga d’épicéas anciens
(`old_growth_spruce_taiga`) viennent des cas 15 et 16 de `LegacyTreeFeature`, dix arbres par chunk. Le sélecteur du
cas 15 (`0x51eb5f0`) tire `nextInt(3)` : à 0, l’épicéa géant si `nextInt(13)` vaut 0 et sinon le pin géant ;
sinon le pin si `nextInt(3)` vaut 0 et sinon l’épicéa. Celui du cas 16 (`0x51eb750`) donne l’épicéa géant quand
`nextInt(3)` vaut 0, sinon le pin quand `nextInt(3)` vaut 0, sinon l’épicéa. Les deux arbres géants du pack
(`mega_spruce_tree_feature`, `mega_pine_tree_feature`) ont un tronc géant sans branches et une canopée
`mega_pine_canopy` : `MegaPineTreeCanopy` (`0xd2d9670`) pose de 3 à 7 couches (13 à 17 pour l’épicéa) jusqu’au
sommet, chacune la couche de `MegaTreeCanopy` (`0xd299860`) de rayon `floor(profondeur / hauteur × 3,5)`, plus un
bloc quand le rayon reste celui de la couche du dessous sur un y pair. Après le tronc, `base_cluster` (`0xd298920`)
pose des disques de podzol de rayon 2 sans leurs coins : un à chaque coin du tronc, puis cinq tirages de
`nextInt(64)` qui gardent un disque sur le bord d’un carré 8 × 8 autour du tronc. Chaque bloc d’un disque
descend sa colonne de deux blocs au-dessus du pied du tronc à trois en dessous (`0xd298db0`) et prend la place du
premier bloc d’herbe ou de terre, sauf s’il rencontre d’abord du podzol ; ce parcours ne tire rien et se fait dans
la grille du chunk.

Les rochers de pierre moussue viennent de `mega_taiga_first_forest_rock_feature`, dans la première passe.
`LegacyForestRockFeature` (`0x51d2470`) tire `nextInt(3)` rochers, chacun à `nextInt(16)` en z puis en x depuis le
coin du chunk, sur la carte des hauteurs. Un rocher est `ForestRockFeature` (`0x4987380`), le « block blob » de
Java de rayon 0 : trois boules d’étendues `nextInt(2)` en x, y puis z, remplies là où la distance au carré ne
dépasse pas `((ex + ey + ez) × 0,333 + 0,5)²`, quel que soit le bloc, et chaque boule déplace la suivante de
`nextInt(2) − 1` en x, `−nextInt(2)` en y et `nextInt(2) − 1` en z. La colonne descend d’abord jusqu’au premier bloc
d’une liste remplie au démarrage (`0xf60d690`), que mc-rs ne lit pas : il pose le rocher sur le sommet du bruit
(`shortcut:` dans `SurfaceDecor::forest_rock`).

Relevé sur BDS 1.26.70.3, graine 4817747595384169343, chunks (-68, 120) à (-61, 127) : 10 155 colonnes de pins
anciens, 2 813 d’épicéas anciens et 3 409 de rivière. Cases d’arbres au bloc de BDS : 68,6 % chez les pins anciens
(13,0 % avant) et 90,7 % chez les épicéas anciens (13,5 %) ; sur tout le rectangle, 74,7 % des cases d’arbres et
67,3 % des cases de plantes (12,7 % et 62,7 %). Les 243 colonnes de rochers de BDS ont toutes un rocher chez mc-rs,
433 blocs de chaque côté, dont 304 au même bloc. mc-rs pose 67 troncs géants contre 50 : les arbres des chunks
voisins, que la règle ne voit pas, bloquent chez BDS le volume de certains troncs. Les amas de pierre moussue
sous y 0 sont des donjons.

### Savane : acacias, herbe et fleurs

`savanna_surface_trees_feature` pose les arbres de la savane et du plateau de savane (`LegacyTreeFeature` de type 12,
un arbre par chunk) ; son sélecteur (ELF `0x51eb290`) donne `savanna_tree_feature` quand `nextInt(5)` est au-dessus
de 0, sinon le chêne de `select_oak_tree_feature`.

L’acacia, lu dans le code 1.26.52.3 :

- tronc (`AcaciaTreeTrunk`, ELF `0xd2d0ae0`) : hauteur `5 + nextInt(3) + nextInt(3)` (base plus un tirage par
  intervalle, ELF `0xd2d1d40`), test du volume, bloc de base, puis direction `nextInt(4)` (pas en x et en z lus dans
  les tables `0x1adfed0` et `0x1adfee0`), `lean_height` et `lean_steps`. La bûche de rang `i` se décale d’un bloc
  dans la direction tant qu’il reste des pas, à partir de `hauteur − lean_height` ;
- feuillage (`AcaciaTreeCanopy`, ELF `0xd2d0440`), sans tirage, sur la dernière bûche : un carré de 3 × 3 un bloc
  au-dessus avec quatre feuilles à deux blocs du centre, puis le carré de rayon `canopy_size` sans ses coins à la
  hauteur de la bûche. Une feuille n’est posée que sur un bloc de `may_replace` ;
- branche : une seconde direction `nextInt(4)` ; quand elle diffère de la première, `branch_position` et
  `branch_length` sont tirés et la branche monte d’un bloc et avance d’un bloc par rang à partir de
  `hauteur − lean_height − branch_position`, sous la hauteur du tronc. Son feuillage simplifié (sans les quatre
  feuilles) se pose sur sa dernière bûche. La chance de branche du pack vaut 100, sans tirage.

Savane de la graine 4817747595384169343, chunks (-6, -6) à (1, 1), 16 384 colonnes de ce biome, comparée à BDS
1.26.70.3 : 81,3 % des cases d’arbres au bloc de BDS (6,1 % avant), 47 troncs d’acacia sur 53 dans leur colonne
(1 avant), 14 chênes sur 14. Un acacia placé comme chez BDS a ses feuilles identiques ; les autres écarts sont des
arbres que mc-rs pose et que BDS refuse (volume pris par un voisin, voir « Forêt »). Les tirages par arbre
concordent. Taïga, plaines enneigées, forêt, forêt de bouleaux, forêt de fleurs et plaines inchangées.

Les plantes de la savane non modifiée viennent de trois règles du pack 1.26.70.3 :
`savanna_first_double_plant_grass_feature` (`first_pass`, une chance sur 5, les doubles herbes des plaines),
`savanna_after_surface_flowers_feature_rules` (une chance sur 16, `scatter_overworld_flower_feature`) et
`savanna_after_surface_tall_grass_feature_rules` (20 essais de `scatter_tall_grass_feature`). La fleur est
`legacy:overworld_flower_feature`, la sorte 2 de `LegacyFlowerFeature` (sorte lue dans le registre des features,
ELF `0x4e2bb50`) : le pissenlit quand `nextInt(3)` vaut 0, sinon le coquelicot (19 pissenlits et 33 coquelicots
chez BDS). La règle des buissons ne couvre pas la savane : l’ancienne pose de buissons de mc-rs s’arrête dans les
biomes dont les règles posent l’herbe.

Même savane : 77,7 % des cases de plantes au bloc de BDS (31,0 % avant) et 84,6 % des cases d’arbres (81,3 %), les
herbes ne prenant plus la place des feuilles basses. Les fleurs ne sont qu’à 13 sur 52 au même bloc : la hauteur
de l’origine d’une touffe est lue sur le bruit, sans les acacias que BDS a déjà posés (`shortcut:` dans
`SurfaceDecor::run_rule`), et un essai qui tombe dans l’air chez l’un et sous terre chez l’autre décale les tirages
suivants. Le rectangle de forêt, qui contient de la savane, passe de 36,9 % à 63,1 % des cases de plantes ; les
autres rectangles ne bougent pas.

La savane morcelée (`windswept_savanna`, savane modifiée de Bedrock) a deux règles à elle et ne prend pas celles
de la savane. `savanna_mutated_surface_trees_feature` pose le cas 13 de `LegacyTreeFeature`, deux arbres par chunk
avec le sélecteur de la savane (`0x51eb3b0`, même code que `0x51eb290`) ; l’herbe vient de la règle dont
l’identifiant porte deux fois le préfixe, `minecraft:minecraft:savanna_mutated_after_surface_tall_grass_feature_rules`,
cinq essais de `scatter_tall_grass_feature`. Relevé sur BDS 1.26.70.3, graine 4817747595384169343, chunks (-52, -54)
à (-45, -47) : 3 159 colonnes de savane morcelée, 9 713 de plateau de savane, 3 500 de rivière. Dans la savane
morcelée, 60,7 % des cases d’arbres au bloc de BDS (5,3 % avant) et 25,2 % des 111 cases de plantes (1,8 %) ;
sur le rectangle, 80,2 % des cases d’arbres (68,7 %) et 70,0 % des plantes (68,5 %). Le plateau ne change pas
(88,2 % des arbres, 72,9 % des plantes). mc-rs pose plus de bois que BDS dans la savane morcelée (1 153 cases contre
644). Les branches d’acacia de mc-rs tiennent toutes à leur tronc ; la seule bûche qui flottait, au-dessus d’une
colonne creusée, ne flotte plus (voir « Troncs au-dessus du vide »).

### Jungle : arbres géants, buissons, lianes, cacao, herbe et melons

`jungle_surface_trees_feature` pose les arbres de la jungle (`LegacyTreeFeature` de type 8, 50 essais par chunk) ;
son sélecteur (ELF `0x51eae00`) donne le chêne à branches quand `nextInt(10)` vaut 0, sinon le buisson quand
`nextInt(2)` vaut 0, sinon l’arbre géant quand `nextInt(3)` vaut 0, sinon `select_jungle_tree_feature` : un arbre
tombé une fois sur 80, sinon l’arbre de la jungle suivi de son cacao.

Lu dans le code 1.26.52.3, avec les données du pack 1.26.70.3 :

- feuillage simple (`SimpleTreeCanopy`, ELF `0xd2dd1b0`) : rayon
  `min_width + trunc(max × rise / run) − trunc(dy × rise / run)` (buisson : largeur 0, pente de 1 sur 1). Ses lianes
  (`canopy_decoration`, ELF `0xd299270`) viennent après les feuilles, couche par couche à partir de la plus basse :
  une chance de 1 sur 4 par côté de chaque feuille, puis la liane descend tant qu’elle trouve de l’air (ELF
  `0xd299070`). Le code 1.26.52.3 en pose `num_steps` (4), BDS 1.26.70.3 un de plus : 168 des 199 lianes libres
  sous les feuillages de la jungle font cinq blocs. Les lianes d’un tronc (`num_steps` 1) gardent un bloc (710
  lianes libres d’un bloc contre 318 de deux) ;
- arbre géant (`MegaTreeTrunk`, ELF `0xd2d9a00`) : hauteur `10 + nextInt(3) + nextInt(20)`, volume de rayon 1 au
  pied et 2 au-dessus, puis le feuillage du sommet, puis les branches de haut en bas (angle tiré par `nextFloat()`,
  longueur 5, pente 0,5, intervalle `2 + nextInt(4)`, chacune avec un feuillage de 2 à 4 couches), puis les bûches
  2 × 2 avec une liane sur 3 par côté extérieur ; la dernière bûche, seule, rend la première colonne plus haute
  d’un bloc ;
- feuillage géant (`MegaTreeCanopy`, ELF `0xd2d9880`) : couches de rayon `core_width / 2 + base_radius + n`, le
  disque `dx² + dz² ≤ r²`, élargi aux quatre coins du cœur quand le feuillage n’est pas simplifié ;
- `sequence_feature` donne à la feature suivante la position que rend l’arbre (au-dessus de sa dernière bûche). Le
  cacao s’y place par deux grilles fixes de quatre cases (`fixed_grid`, ELF `0xc839b20`), cinq puis quatre blocs
  sous ce point. Chez BDS 1.26.70.3 le compteur de la grille descend : (0, 1), (1, 0), (2, 0), puis (0, −1). Le
  cacao regarde sa bûche et prend la place de la liane que le tronc a pu y mettre.

Jungle de la graine 4817747595384169343, chunks (−90, −10) à (−83, −3), 7 055 colonnes de ce biome, comparée à BDS
1.26.70.3 : 29,4 % des cases d’arbres au bloc de BDS (3,2 % avant), 60 troncs de jungle dans leur colonne sur 167
(5 avant), dont 48 à la même hauteur. Un arbre géant placé comme chez BDS a ses bûches, ses branches et ses feuilles
identiques ; le premier arbre de la jungle d’un chunk aussi, avec ses deux cacaos. L’écart tient au nombre
d’arbres : 296 troncs chez mc-rs, 167 chez BDS, où la moitié des premiers essais d’un chunk échoue sur un sol
dégagé (`shortcut:` dans `Proxy::tree_height`). Une hauteur qui voit les feuilles déjà posées dans le chunk ramène
mc-rs à 253 troncs mais n’en laisse que 41 dans leur colonne. Les autres biomes ne bougent pas ; la forêt de
bouleaux passe à 78,8 % des cases d’arbres par les arbres de la jungle voisine. Avec les lianes de cinq blocs
(étape du marais), la jungle passe à 29,9 %.

Les plantes de la jungle viennent de trois règles du pack 1.26.70.3, après la surface : les fleurs
(`jungle_after_surface_flowers_feature_rules`, une chance sur 16, la fleur de sorte 2), 25 touffes de
`select_jungle_plant_feature` (fougère une fois sur 4, herbe sinon) et les melons (`jungle_after_surface_melon_feature`,
une chance sur 6). `MelonFeature` (ELF `0x51d8410`, code 1.26.52.3) fait 64 essais, chacun à un décalage tiré en z, y
puis x autour de l’origine, et pose le melon là où le bloc l’accepte au-dessus d’un bloc d’herbe. Le melon prend aussi
la place de l’herbe et des fougères : avec la règle des melons après celle de l’herbe, 35 des 52 melons de la jungle
de BDS sont à leur bloc, 26 sur l’air seul. Sous 39 de ces 52 melons, BDS a de la terre : l’herbe couverte meurt aux
ticks aléatoires pendant le relevé, ce qui n’est pas de la génération.

Les bambous de la jungle viennent de `jungle_after_surface_bamboo_feature` (une chance sur 4 par chunk, à
`nextInt(16)` en x et en z, sur la carte des hauteurs), qui pose `BambooFeature` (voir la jungle de bambous) ; elle
ne vaut ni pour la lisière ni pour la jungle de bambous. Sur les 64 chunks de la jungle mesurée, BDS a une colonne
de bambou, sous la couronne d’un chêne, et mc-rs en a 4 (une avant l’ajout d’un test qui refusait les colonnes
couvertes), aucune au même endroit : trop peu pour aller plus loin. L’ancienne pose de mc-rs (400 bambous) est
retirée. Les anciens melons s’arrêtent dans les biomes dont les règles posent l’herbe.

Dans la passe après la surface, les fleurs de l’Overworld passent maintenant avant l’herbe de la forêt, comme les
fleurs avant l’herbe des plaines : forêt de bouleaux 81,4 % des cases de plantes (80,8 %).

Jungle de la graine 4817747595384169343, chunks (-90, -10) à (-83, -3), 7 055 colonnes de ce biome : 51,2 % des
cases de plantes au bloc de BDS (12,6 % avant), dont 925 herbes sur 1 757, 276 fougères sur 535 et 35 melons sur 52.
Le rectangle passe de 12,3 % à 49,9 %. Forêt, taïga, plaines enneigées, savane, marais, plaines et forêt de fleurs
inchangées.

Les lianes posées après coup viennent de `jungle_after_surface_vines_feature`, après les melons : 50 colonnes par
chunk, décalées de 8 blocs en x et en z par `fixup_vines_position_feature` (dans `definitions/features` et pas dans
les archives du pack), puis `VinesFeature` (ELF `0x49eb9f0`, code 1.26.52.3). Elle part de y 64 et monte jusqu’au
plus haut bloc des chunks autour de la colonne. Un bloc qui n’est pas de l’air déplace la colonne de
`(a & 3) − (b & 3)` en x puis en z, quatre tirages ; l’air prend une liane sur la première face qui la tient, dans
l’ordre des faces 2 à 5 : bloc au sud, au nord, à l’est, puis à l’ouest (tables `0x1491886` et `0x1adfef8`, bits 1,
4, 8 et 2). Chez BDS, les lianes tiennent sur des feuilles (2 897), des troncs (1 143) et des blocs d’herbe (141) :
seule cette règle accroche une liane à un bloc d’herbe. L’ancienne pose de mc-rs (127 essais, lianes de 1 à
7 blocs, toutes sans bits de direction) s’arrête dans les jungles.

Dans la jungle mesurée, 1 251 des 5 867 lianes de BDS au-dessus de y 60 sont au même bloc (1 157 avant), dont 44 des
141 accrochées à un bloc d’herbe (13 avant) ; mc-rs en pose 7 107 (8 667 avant). Les cases d’arbres de la jungle
passent de 30,1 % à 30,4 %. Les arbres des chunks voisins ne sont pas dans ce que voit la règle (`shortcut:` dans
`Proxy::holds_vine`) : la colonne qui traverse leurs feuilles ne se déplace pas comme chez BDS, et les lianes qui y
pendent manquent. Placée avant les plantes de la jungle, la règle donne un peu moins (50,5 % des cases de plantes,
41 lianes sur bloc d’herbe).

Restent les 25 tapis de mousse et les 14 grandes herbes de la jungle de BDS, ses fleurs (aucune au même bloc) et la
lisière de jungle (type 9).

### Jungle de bambous : bambous, podzol, arbres et herbe

La jungle de bambous a trois règles à elle, en plus de celles de la jungle. Avant la surface,
`bamboo_jungle_before_surface_bamboo_feature_rules` fait `ceil((query.noise(x / 80, z / 80) + 0,3) × 160)` essais
par chunk (coin du chunk, aucun en dessous de 0), à `nextInt(16)` en x puis en z, sur la carte des hauteurs. Chaque
essai est l’agrégat `bamboo_then_podzol_feature` des définitions de BDS : le bambou, puis, s’il a poussé, un disque
de podzol une fois sur cinq (`optional_podzol_feature`, chance de 20).

`BambooFeature` (`0x49856c0`) demande de l’air sur l’un de quatre blocs du code : podzol, herbe et terre, ceux que lit
aussi le disque de podzol, et un quatrième que le relevé désigne, le sable (sous 6 des 2 144 tiges de BDS). La tige,
épaisse, compte `nextInt(8 + h mod 5) + 5` blocs, où `h` est l’octet haut de `(z × 0x6ebfff5 ⊕ x × 0x2fc20f)`
multiplié par `(lui-même × 0x285b825 + 11)` ; elle s’arrête au premier bloc qui n’est pas de l’air. Quand elle a
monté d’au moins trois blocs, le bloc au-dessus d’elle et son dernier bloc prennent de grandes feuilles, celui d’en
dessous de petites : les 2 138 tiges complètes de BDS finissent toutes ainsi, et mesurent de 6 à 17 blocs.
`PodzolAreaFeature` (`0x49c0ea0`) change en podzol l’herbe et la terre d’un disque de rayon `nextInt(4) + 1`, un
bloc sous la base de la tige. Le bit d’âge des bambous de BDS change sous les ticks aléatoires du relevé, pas à la
génération.

Les arbres viennent du cas 0 de `LegacyTreeFeature`, trente par chunk ; son sélecteur (`0x51ea500`) donne le chêne
fancy si `nextInt(20)` vaut 0, sinon le buisson de jungle si `nextInt(20)` est sous 3, sinon l’arbre de jungle
géant si `nextInt(10)` est sous 7, sinon `scatter_tall_grass_around_tree_feature`, 23 herbes autour du point. L’herbe
`jungle_tall_grass_feature` (25 essais) ne pousse pas sur le podzol (`may_not_attach_to`). L’ancienne pose de
bambous de mc-rs (six essais, tiges de 6 à 15 blocs sans feuilles) est retirée.

Relevé sur BDS 1.26.70.3, graine 4817747595384169343, chunks (-95, 5) à (-88, 12) : 12 958 colonnes de jungle de
bambous, 1 641 de rivière, 1 054 de jungle. Dans la jungle de bambous, 61,3 % des cases d’arbres et 74,8 % des cases
de plantes au bloc de BDS ; sur le rectangle, 59,5 % et 74,5 % (9,6 % et 4,1 % avant). 1 948 des 2 144 colonnes de
bambou de BDS en ont un chez mc-rs (18 198 blocs sur 22 922 au même bloc), 3 516 des 4 613 colonnes de podzol, 873
des 2 064 herbes. mc-rs pose 578 colonnes de troncs de jungle contre 298 : les arbres des chunks voisins, que la règle
ne voit pas, en arrêtent chez BDS une partie, comme dans la jungle.

### Lisière de jungle : arbres et melons

La lisière de jungle (`sparse_jungle`) garde les fleurs, l’herbe et les lianes de la jungle, et a deux règles à elle.
`jungle_edge_surface_trees_feature` pose le cas 9 de `LegacyTreeFeature`, deux arbres par chunk ; son sélecteur
(`0x51eaf50`) donne le chêne fancy à ruche éventuelle si `nextInt(10)` vaut 0, sinon le buisson de jungle si
`nextInt(2)` vaut 0, sinon l’arbre de jungle. `jungle_edge_after_surface_melon_feature` pose les melons une fois
sur 64, après ceux de la jungle.

Relevé sur BDS 1.26.70.3, graine 4817747595384169343, chunks (88, -44) à (95, -37) : 5 790 colonnes de lisière,
9 365 de rivière, 992 de forêt. Dans la lisière, 84,3 % des cases d’arbres au bloc de BDS (1,4 % avant) et 73,6 %
des cases de plantes (77,2 %) : les arbres prennent la place de quelques herbes. Sur le rectangle, 88,1 % des cases
d’arbres (25,8 %). 39 des 43 colonnes de troncs de chêne et les 19 colonnes de troncs de jungle de BDS ont leur
tronc chez mc-rs, qui en pose 58 et 33 : le même écart que dans la jungle, les arbres des chunks voisins ne sont pas
vus. Le relevé n’a aucun melon.

### Marais : arbres, champignons géants, plantes et herbe marine

`swamp_surface_swamp_foliage_feature` (`surface_pass`, tag `swamp`) appelle `LegacySwampFoliageFeature` (ELF
`0x51d39d0`), qui garde dans 1.26.70.3 le comportement de son code :

- nombre d’arbres : `int(2 × nextFloat())` quand `nextInt(10)` vaut 0, sinon `max(7, nextInt(10)) − 5` ;
- dix essais d’herbe marine (`seagrass_feature`, `SeagrassFeature`, ELF `0x49c2550`) : x puis z par
  `nextInt(16)`, 54 blocs au-dessus de l’origine. La colonne descend jusqu’au premier bloc solide, puis remonte
  jusqu’à l’eau ou l’air. Sur un sol sous l’eau, `nextFloat()` donne l’herbe marine à 0,6 ou plus, sinon la grande
  herbe marine là où deux blocs d’eau se suivent. Chaque essai tire ensuite quatre décalages : chez BDS, le premier
  arbre de chacun des 15 chunks de marais complets vient après 62 tirages, soit six par essai sur un sol sec ;
- la boucle des arbres de `LegacyTreeFeature` (ELF `0x51d3d30`), dont le sélecteur (ELF `0x51ea2f0`) donne le
  champignon géant quand `nextInt(20)` vaut 0, sinon `swamp_tree_feature` du pack : tronc de 5 à 9 bûches,
  feuillage de largeur 2, une liane sur 4 par côté de feuille. Le champignon géant reprend la forme et les tirages
  de `mushrooms.rs`. Le constructeur (ELF `0x51d3480`) prévoit aussi de l’herbe autour de chaque arbre
  (`scatter_tall_grass_around_tree_feature`), que BDS 1.26.70.3 ne pose pas : l’herbe du marais n’est pas plus
  dense près des troncs (233 colonnes sur 756 à trois blocs d’un tronc, zone qui couvre 1 946 des 6 563 colonnes),
  et les seconds arbres d’un chunk tombent aux positions d’une boucle sans elle.

Marais de la graine 4817747595384169343, chunks (50, 94) à (57, 101), 6 563 colonnes de ce biome, comparé à BDS
1.26.70.3 : 77,0 % des cases d’arbres au bloc de BDS (10,4 % avant), 36 troncs de chêne sur 47 dans leur colonne,
dont 33 à la même hauteur et de la même taille ; mc-rs en pose 58. Seize des 26 chunks de marais ont les mêmes
troncs ; dans deux chunks complets, BDS rate le second essai sur un sol dégagé, comme dans la jungle ; les autres
écarts tiennent aux chunks partagés avec la forêt et à la hauteur du terrain. Les autres biomes ne bougent pas.

Le tronc de `swamp_tree_feature` peut commencer jusqu’à deux blocs sous l’eau (`can_be_submerged`), ce que mc-rs
ne fait pas encore (`shortcut:` dans `Proxy::grows_on`) : aucun des 47 troncs mesurés ne se tient dans l’eau.

Les plantes du marais viennent de six règles du pack 1.26.70.3, après la surface et dans cet ordre : la fleur (une
chance sur 32), deux champignons bruns, le champignon rouge (une chance sur 64), le buisson mort, cinq touffes d’herbe
et l’herbe marine. La fleur du marais est la sorte 4 du sélecteur de fleurs (`0xd2d6c50`) : un bloc fixe, sans
tirage, dont les deux références précèdent la chaîne `minecraft:blue_orchid` dans l’enregistrement des blocs, comme
celles du pissenlit précèdent son nom ; c’est l’orchidée bleue. L’herbe marine se disperse sur 64 colonnes et prend
sa hauteur sur la carte des hauteurs de chaque colonne tirée (`query.heightmap`), une coordonnée que mc-rs lit
maintenant dans une dispersion. Les anciennes herbes et fleurs de mc-rs s’arrêtent dans le marais.

Marais de la graine 4817747595384169343, chunks (50, 94) à (57, 101), 6 563 colonnes de ce biome : 66,8 % des cases
de plantes au bloc de BDS (18,7 % avant), dont 593 herbes sur 756, 16 champignons bruns sur 68 et 14 buissons morts
sur 18. La forêt de bouleaux du même rectangle passe de 81,6 % à 84,0 %, la forêt de 56,7 % à 57,3 %.

Aucune des 11 herbes marines de BDS n’est posée. Deux sont dans une mare creusée par les carvers sous le niveau de la
mer, dont mc-rs lit le sommet sur le bruit, sans les carvers (`shortcut:`) ; les neuf autres sont là où BDS met de
l’eau au-dessus de l’argile en surface et mc-rs un bloc d’herbe. Les champignons bruns de BDS sont surtout à
l’ombre des chênes des chunks voisins, que le test d’ombre ne voit pas encore (comme dans la taïga).

Restent à poser le buisson à lucioles (`firefly_bush_cluster_feature`, une fonction du code et pas du pack, 4 blocs
dans ce rectangle), les nénuphars (`fixup_waterlily_position_feature`), le lichen lumineux, les fleurs hautes de
deux blocs, les icebergs, les sources (`spring_water`), le magma sous-marin et les fossiles.

### Champignons géants

La règle `mushroom_island_surface_huge_mushroom_feature`, dans `definitions/feature_rules` de BDS, passe
à `surface_pass` dans les biomes qui ont le tag `mooshroom_island`. Elle tire une position X/Z par chunk,
au-dessus du dernier bloc solide. Deux MT19937 de même graine tirent la position et la forme.

Les features `huge_red_mushroom_feature` et `huge_brown_mushroom_feature` fixent l’espèce. Dans la variante
`huge_mushroom_feature`, `HugeMushroomFeature` (BDS 1.26.52.3 Linux, ELF `0xd2e7e20` et `0xd2e8090`) tire
d’abord l’espèce, puis une hauteur de 4 à 6 blocs, doublée une fois sur 12. BDS 1.26.66.1 pose une tige à l’état
`huge_mushroom_bits=10`, un chapeau brun de 7 × 7 sans les coins ou un rouge creux de quatre étages. Les cases
qui bordent les coins coupés portent les états diagonaux. `mushrooms.rs` rejoue ces poses dans la boucle des
arbres, sur le voisinage de 3 × 3 chunks avant la petite végétation. L’examen du sol et le dégagement utilisent
le terrain avant décoration. Le cache conserve le terrain après sa génération si le chunk contient une
champignonnière en surface, pour que les chapeaux des voisins puissent le relire.

Les poses en forêt sombre attendent le port des arbres de BDS de ce biome ; celles du marais viennent avec ses
arbres (section « Marais »). Le commentaire `shortcut:` de `mushrooms.rs` garde les tirages et les adresses ELF. Dans le rectangle de forêt sombre,
la règle de `00a3bb9` posait 1 052 blocs de champignon, dont 35 des 183 relevés chez BDS. Dans le rectangle
de marais, elle en posait 102 alors que BDS n’en avait posé aucun.

Les trois rectangles ont été générés avec la graine `4230451894214757421` sur BDS 1.26.66.1 et mc-rs.

| Rectangle de chunks | Tiges BDS | Tiges mc-rs | Blocs BDS à la même position et dans le même état |
|---|---:|---:|---:|
| Champignonnière `(-24, 25)` à `(-16, 33)` | 73 | 73 | 3 397 / 3 712 (91,5 %) |
| Forêt sombre et abords `(-158, -118)` à `(-150, -110)` | 4 | 0 | 0 / 183 |
| Marais et abords `(-138, -134)` à `(-130, -126)` | 0 | 0 | Aucun bloc BDS dans le rectangle |

En champignonnière, 72 tiges ont le même X/Z et 63 ont aussi la même hauteur de base. Le terrain est décalé d’un
bloc sous les neuf autres tiges communes. Les deux tiges restantes viennent de tentatives voisines dont les
chapeaux se toucheraient si les deux poses réussissaient. La carte vue du dessus compte 2 164 positions de
champignons identiques sur 2 470 chez BDS, avec le nom du bloc et sa hauteur. Dans le rectangle de forêt sombre,
la carte BDS classe trois tiges dans la forêt et une en marais.

Les mesures utilisent `bds_load_area.py`, puis `render_surface_map.py bds` et `dump_surface_map`. Pour obtenir
les états de chaque bloc, lire les sous-chunks BDS avec `dimension_blocks.py --states` et produire la grille de
mc-rs avec `dump_chunk_states` (`MCRS_DUMP_Y0=20`). Le premier passage de `bds_load_area.py` n’a sauvegardé que
quatre chunks de la champignonnière. Un second chargement a marqué les 81 chunks du rectangle avec du verre à
y = 319, retiré avant l’enregistrement de la copie mesurée. La même méthode a servi aux deux autres rectangles.
Après retrait des deux règles, trois relevés de `dump_chunk_states` couvrent toute la hauteur des rectangles
de forêt sombre et de marais (`MCRS_DUMP_Y0` à −64, 64 et 192). Les nouveaux relevés de surface et des états
de la champignonnière sont identiques octet pour octet à ceux de `00a3bb9`.

## Coût

Les mesures des champignons géants à `00a3bb9` sont les médianes de trois passages en release, en alternant
les binaires. Sur les 81 chunks de la champignonnière, `dump_surface_map` prend 25,19 ms par chunk à `f064ad1`,
40,74 ms avec les champignons avant la réutilisation du cache, puis 27,90 ms avec le cache. Ce temps comprend la
sérialisation et le relevé de surface. Sur les 64 chunks du test `time_chunk_generation`, les temps sont de
27,55, 27,46 et 27,36 ms par chunk. L’empreinte `generation_fingerprint` reste `4c1625996d9e9832` dans son
rectangle d’océan tiède, qui ne contient aucun biome concerné.

Test ignoré `noise_chunk::tests::time_chunk_generation` (64 chunks, release, caches froids), lancé le 2026-12-04 en
alternance avec la même mesure sur `main` (ea4d949), machine partagée avec les serveurs d'autres agents : 154 à 163 ms par chunk
complet sur cette branche, 143 à 177 ms sur `main`. L'écart reste sous le bruit de la machine. Parts mesurées seules :
grottes en tunnels sur une grille de pierre 6 à 9 ms, passe souterraine 2,8 ms, mines 1,2 à 1,4 ms, structures sur
une grille de pierre 0,6 à 0,8 ms. La lumière d'un chunk généré (`light::tests::generated_terrain_is_lit_from_above`)
prend 1,8 ms.

Densité calculée à chaque bloc pour les grottes en nouilles (2026-12-06) : mesurée dans un même processus, en
alternant les deux calculs sur 32 chunks (surface, remplissage), elle passe de 6,6 à 10,4 ms par chunk. Sans les
bornes par cellule, elle montait à 11,9 ms contre 5,4. Le chunk complet (77,96 ms avant le changement) n'a pas pu
être remesuré proprement : trois passes donnent 90, 121 et 137 ms sur une machine chargée par d'autres agents.

Portails en ruine du Nether (pièce 0x14835d070 de BDS 1.26.52.3 Windows, branches de la dimension 1, mesurées sur
la suite `structures`). Grille de 25 chunks, écart 10, sel 40552231 comme dans l'Overworld, sans test de biome. La
hauteur vaut `nextInt(85) + 15` ; il n'y a pas de poche d'air sous le niveau de la mer (32), et ce cas ne tire rien ;
la mousse vaut 0. Le vieillissement remplace la pierre par de la pierre noire polie ou son escalier (`nextInt(2)`),
les briques sculptées par la pierre noire polie sculptée, les autres blocs pleins par des briques de pierre noire
polie, leur version fissurée ou leur escalier (`nextInt(3)`), l'escalier de briques de pierre par une dalle
(`nextFloat() >= 0,5`) ou l'escalier de briques de pierre noire polie de même orientation, les dalles et murets par
ceux de briques de pierre noire polie, les barreaux de fer par une chaîne. Pour l'étalement du netherrack, la hauteur
d'une colonne se lit sous le plafond : le plafond plein est passé, puis la recherche descend jusqu'au premier bloc
plein (la lave ne compte pas). Cette règle a rendu identiques les portails des chunks (0, −46) et (37, 3).

Portail du chunk (9, 1), posé dans la mer de lave (89,7 % de la boîte) : les colonnes entières du Nether relevées sur BDS autour du portail (x 118 à 154, z -10 à 26, y 0 à 40) sont identiques à 99,80 % hors du losange de netherrack, et le reste est de la décoration posée par BDS après le portail (blocs de verrues, nylium) ; le terrain lu par le portail est donc le même. L'écart vient des tirages du portail lui-même : 809 laves et magmas échangés, 95 netherracks et magmas échangés dans la boîte, et le premier magma de l'étalement, dans l'ordre de la boucle (x puis z), diffère déjà en (126, 6, 20). Les tirages divergent donc dès le début de l'étalement en losange (décalage `shift`, ou test de hauteur qui décide si une case tire), sur ce seul portail au-dessus de la mer de lave ; les cinq autres sont à 97,3 % ou plus. À relire dans la boucle d'étalement de 0x4e88070 pour un portail sur la lave.

Le portail en ruine régénère 4 × 4 chunks pour être calculé (BDS lit et écrit les chunks voisins) ; il est gardé en
cache (256 portails), et seul le premier chunk qui le touche paie ce calcul.

## Reste à faire

- Villages : features du décor. Grès du désert sous une eau peu profonde et sous un surplomb : BDS n'en met que
  quelques blocs là où la règle descend jusqu'au niveau préliminaire (`shortcut:` dans `worldgen/surface.rs`).
- Murets et vitres des structures recalculés dans l'ordre de pose du gabarit, comme BDS (`shapes::wall_shape`).
- Cités antiques et deep dark : ordre des plaques des chunks voisins, veines qui débordent du chunk ; les faces et
  l'étalement des veines restent tirés au hasard par BDS.
- Créatures des structures : sorts de l'évocateur, créatures en attente de `doMobSpawning` gardées dans la
  sauvegarde du chunk.
- Bastions : test de biome du départ lu dans le code de BDS, barbe sur le relief du Nether si un relevé la montre.
- Canyons sous-marins.
- Filons de minerai du générateur de bruit ; blocs hors du chunk dans le tirage d'abandon des filons.
- Surfaces des biomes de 1.26.70 (`surface_builder` de Bedrock) : parois de soufre et de cinabre de
  `sulfur_caves`, de calcite et de glace de `ice_caves` (`noise_gradient`), terre grossière de `dappled_forest`
  (`surface_material_adjustments`), et le décor de ces trois biomes.
- Passe souterraine de 1.26.70 : règles `intrusive_*` (étiquettes `hosted_ores`, `intrusive_deposits`), que
  `build_underground_pass.py` refuse tant que son ordre relevé ne les contient pas.
- Recherche de `/locate biome` de BDS (pas, rayon, altitude renvoyée).
- Frontières de biomes de Bedrock.
- Décoration à partir des features et des graines de BDS.
- Écoulement de l'eau et de la lave.

## Outils

- `bds-capture parity -only chunks` (`scripts/dev/bds_capture/`) : harnais `surface`, `colonne-0-0`, `biomes`,
  `bedrock` contre un BDS local ; `PARITY_ALL=1` affiche tous les écarts.
- Tests ignorés de `noise_chunk.rs` : `dump_chunk_classes`, `dump_chunk_blocks`, `time_chunk_generation` ; de
  `carver.rs` : `dump_carved_cells` ; de `mineshaft.rs` : `time_mineshaft_pass`.
- `scripts/dev/bds_load_area.py` (zone chargée et enregistrée par BDS), `world_block_classes.py` (lecture de sa base),
  `chunk_biomes.py`, `deepslate_biomes.mjs`, `build_underground_pass.py`, `build_block_liquid.py`.
- `scripts/dev/render_surface_map.py` et le test ignoré `chunk_cache::tests::dump_surface_map` : carte vue du
  dessus d'une zone chez BDS et chez mc-rs (bloc de surface, biome, relief), image PNG et part des colonnes
  identiques. Mode d'emploi dans `scripts/README.md`.

## Validation

`cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test`.
