# Liquides, colonnes de bulles et cultures

Le 31 décembre 2026, le banc a comparé mc-rs à BDS 1.26.70.3 sur des mondes neufs.
Le tableau reprend le dernier verdict de chaque scénario. Les reprises concernent la poudre
d’os, les colonnes de bulles et la réponse de `/setblock` sur une colonne sans eau.
Le détail des mesures figure dans le [suivi de parité](../38-PARITE-BDS.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**60 harnais, 47 réussis, 13 échoués.**

### Suite `objets-brules`

Objets au sol dans le feu et la lave (BDS 1.26.70.3) : disparition, objets ignifugés, contenu d'un sac, orbes. Les objets naissent par /loot spawn, loin du joueur. Pour les deux sacs, le jet aléatoire fait varier Velocity et la position où le contenu apparaît (Position). EntityMetadata contient l’identifiant du propriétaire, propre à la session. Ces comparaisons portent sur les piles et leur disparition. Fichier : `harnesses/10-objets-brules.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `feu` | objets | réussi |  |
| `feu-des-ames` | objets | réussi |  |
| `lave` | objets | **échoué** | sons et effets : absent de mc-rs : LevelSoundEvent (après (début)) |
| `lave-coulante` | objets | **échoué** | RemoveActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (10 écarts) |
| `netherite` | objets | **échoué** | réponses de testfor : [2].OutputMessages[0].Parameters[0] : BDS = "Ancient Debris, Block of Netherite", mc-rs = "Block of Netherite, Ancient Debris" (3 écarts) |
| `sans-degat` | objets | **échoué** | sons et effets : absent de mc-rs : LevelSoundEvent (après (début)) |
| `feu-eteint` | objets | réussi |  |
| `orbe` | objets | réussi |  |
| `sac-feu` | objets | réussi |  |
| `sac-lave` | objets | réussi |  |

### Suite `liquides-nether`

Liquides dans le Nether : l'eau s'évapore, la lave coule plus vite et plus loin (BDS 1.26.70.3). Fichier : `harnesses/37-liquides-nether.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `eau-evaporee` | liquides | **échoué** | changements [-8 64 -4] → [8 64 4] : (liste) : 162 élément(s) chez BDS, 156 chez mc-rs (345 écarts) |
| `eau-seau` | liquides | réussi |  |
| `dalle-noyee` | liquides | réussi |  |
| `lave-coulante` | liquides | réussi |  |
| `glace-fondue` | liquides | réussi |  |

### Suite `liquides`

Liquides posés par commande et réveillés par un voisin (BDS 1.26.70.3) : écoulement, trou le plus proche, chute, séchage, source infinie, mélanges d'eau et de lave, blocs cassés, feu de la lave, objets emportés. Le joueur regarde d'un perchoir en y = 207. Fichier : `harnesses/37-liquides.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `commande-eau-coulante` | liquides | réussi |  |
| `commande-lave-coulante` | liquides | réussi |  |
| `commande-remplir` | liquides | réussi |  |
| `commande-profondeur` | liquides | réussi |  |
| `voisin-change` | liquides | réussi |  |
| `trou-eau` | liquides | réussi |  |
| `trou-lave` | liquides | réussi |  |
| `chute-eau` | liquides | réussi |  |
| `chute-lave` | liquides | réussi |  |
| `source-retiree` | liquides | **échoué** | changements [-9 200 -9] → [9 200 9] : [18].Tick : BDS = 20, mc-rs = 25 |
| `source-lave-retiree` | liquides | **échoué** | changements [-9 200 -9] → [9 200 9] : [22].Tick : BDS = 60, mc-rs = 88 |
| `source-infinie` | liquides | réussi |  |
| `eau-sur-lave` | liquides | réussi |  |
| `lave-sur-eau` | liquides | **échoué** | changements [-5 199 -5] → [5 202 11] : (liste) : 55 élément(s) chez BDS, 53 chez mc-rs (90 écarts) |
| `eau-tombe-sur-lave` | liquides | **échoué** | changements [-14 199 -6] → [14 203 6] : (liste) : 404 élément(s) chez BDS, 398 chez mc-rs (150 écarts) |
| `basalte` | liquides | réussi |  |
| `casse-eau` | liquides | **échoué** | objets lâchés : (liste) : 7 élément(s) chez BDS, 6 chez mc-rs (17 écarts) |
| `casse-lave` | liquides | réussi |  |
| `lave-allume` | liquides | réussi |  |
| `courant-objet` | liquides | réussi |  |
| `objet-flotte` | liquides | réussi |  |

### Suite `fruits`

Citrouilles et pastèques (BDS 1.26.70.3) : sols qui portent le fruit, fruit voisin, tige libérée, rythme et poudre d'os. Tiges posées mûres, un seul côté libre : le côté tiré au hasard ne change pas le résultat. Fichier : `harnesses/39-fruits.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `fruit-sols` | cultures | réussi |  |
| `fruit-voisin` | cultures | réussi |  |
| `fruit-retire` | cultures | réussi |  |
| `fruit-rythme` | cultures | réussi |  |
| `tige-poudre-d-os` | cultures | réussi |  |

### Suite `colonnes-de-bulles`

Formation et disparition des colonnes de bulles (BDS 1.26.70.3), blocs et seconde couche, et entités poussées. Puits d'une colonne creusé dans la plateforme, base en y = 189. Fichier : `harnesses/96-colonnes-de-bulles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `ame` | liquides | réussi |  |
| `magma` | liquides | réussi |  |
| `eau-apres-base` | liquides | **échoué** | changements [10 188 0] → [10 202 0] : (liste) : 10 élément(s) chez BDS, 20 chez mc-rs (20 écarts) |
| `base-retiree` | liquides | réussi |  |
| `base-changee` | liquides | réussi |  |
| `coupee` | liquides | réussi |  |
| `trouee` | liquides | **échoué** | changements [10 188 0] → [10 202 0] : (liste) : 4 élément(s) chez BDS, 7 chez mc-rs (12 écarts) |
| `eau-qui-tombe` | liquides | réussi |  |
| `ajout-au-sommet` | liquides | réussi |  |
| `commande-colonne` | liquides | réussi |  |
| `seau` | liquides | réussi |  |
| `bassin` | liquides | réussi |  |
| `cascade-voisine` | liquides | réussi |  |
| `objet-monte` | liquides | réussi |  |
| `porte-armure-monte` | liquides | réussi |  |
| `cochon-monte` | liquides | **échoué** | réponses de testfor : [1].OutputMessages[0].Message : BDS = "commands.testfor.success", mc-rs = "commands.generic.noTargetMatch" (5 écarts) |
| `objet-descend` | liquides | réussi |  |
| `porte-armure-descend` | liquides | réussi |  |
| `cochon-descend` | liquides | réussi |  |

### Détail des écarts

#### `objets-brules/lave`

Terre lâchée au-dessus d'une mare de lave.

```text
sons et effets : absent de mc-rs : LevelSoundEvent (après (début))
```

#### `objets-brules/lave-coulante`

Terre au sol rejointe par de la lave qui coule.

```text
RemoveActor : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
RemoveActor : [0] : seulement chez BDS : {"EntityUniqueID":"$entity"}
sons et effets : absent de mc-rs : LevelSoundEvent (après (début))
sons et effets : absent de mc-rs : LevelSoundEvent (après LevelSoundEvent)
sons et effets : absent de mc-rs : LevelSoundEvent (après LevelSoundEvent)
réponses de testfor : [2].OutputMessages[0].Message : BDS = "commands.generic.noTargetMatch", mc-rs = "commands.testfor.success"
réponses de testfor : [2].OutputMessages[0].Parameters : 0 élément(s) chez BDS, 1 chez mc-rs
réponses de testfor : [2].OutputMessages[0].Parameters[0] : seulement chez mc-rs : "Dirt"
réponses de testfor : [2].OutputMessages[0].Success : BDS = false, mc-rs = true
réponses de testfor : [2].SuccessCount : BDS = 0, mc-rs = 1
```

#### `objets-brules/netherite`

Bloc de netherite et débris antiques lâchés dans le feu puis dans la lave : ils restent.

```text
réponses de testfor : [2].OutputMessages[0].Parameters[0] : BDS = "Ancient Debris, Block of Netherite", mc-rs = "Block of Netherite, Ancient Debris"
réponses de testfor : [5].OutputMessages[0].Parameters[0] : BDS = "Ancient Debris, Block of Netherite", mc-rs = "Block of Netherite, Ancient Debris"
réponses de testfor : [6].OutputMessages[0].Parameters[0] : BDS = "Ancient Debris, Block of Netherite", mc-rs = "Block of Netherite, Ancient Debris"
```

#### `objets-brules/sans-degat`

Terre lâchée sur du magma, sur un feu de camp allumé et contre un cactus.

```text
sons et effets : absent de mc-rs : LevelSoundEvent (après (début))
```

#### `liquides-nether/eau-evaporee`

water et flowing_water posés par /setblock, et par /fill, dans le Nether.

```text
changements [-8 64 -4] → [8 64 4] : (liste) : 162 élément(s) chez BDS, 156 chez mc-rs
changements [-8 64 -4] → [8 64 4] : [20].Block : BDS = "minecraft:water[liquid_depth=5]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-8 64 -4] → [8 64 4] : [21].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=4]"
changements [-8 64 -4] → [8 64 4] : [22].Block : BDS = "minecraft:water[liquid_depth=4]", mc-rs = "minecraft:water[liquid_depth=5]"
changements [-8 64 -4] → [8 64 4] : [22].Tick : BDS = 71, mc-rs = 75
changements [-8 64 -4] → [8 64 4] : [23].Block : BDS = "minecraft:water[liquid_depth=5]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-8 64 -4] → [8 64 4] : [23].Position[2] : BDS = -4, mc-rs = 0
changements [-8 64 -4] → [8 64 4] : [23].Tick : BDS = 76, mc-rs = 56
changements [-8 64 -4] → [8 64 4] : [24].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=1]"
changements [-8 64 -4] → [8 64 4] : [24].Tick : BDS = 56, mc-rs = 61
changements [-8 64 -4] → [8 64 4] : [25].Block : BDS = "minecraft:water[liquid_depth=1]", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-8 64 -4] → [8 64 4] : [26].Block : BDS = "minecraft:water[liquid_depth=4]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-8 64 -4] → [8 64 4] : [26].Tick : BDS = 61, mc-rs = 66
changements [-8 64 -4] → [8 64 4] : [27].Block : BDS = "minecraft:water[liquid_depth=2]", mc-rs = "minecraft:water[liquid_depth=4]"
changements [-8 64 -4] → [8 64 4] : [27].Tick : BDS = 66, mc-rs = 71
changements [-8 64 -4] → [8 64 4] : [28].Tick : BDS = 66, mc-rs = 76
changements [-8 64 -4] → [8 64 4] : [29].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=1]"
changements [-8 64 -4] → [8 64 4] : [29].Position[2] : BDS = 2, mc-rs = -1
changements [-8 64 -4] → [8 64 4] : [29].Tick : BDS = 71, mc-rs = 59
changements [-8 64 -4] → [8 64 4] : [30].Block : BDS = "minecraft:water[liquid_depth=6]", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-8 64 -4] → [8 64 4] : [30].Position[2] : BDS = 3, mc-rs = -2
changements [-8 64 -4] → [8 64 4] : [30].Tick : BDS = 71, mc-rs = 63
changements [-8 64 -4] → [8 64 4] : [31].Block : BDS = "minecraft:water[liquid_depth=4]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-8 64 -4] → [8 64 4] : [31].Position[2] : BDS = 3, mc-rs = -3
changements [-8 64 -4] → [8 64 4] : [31].Tick : BDS = 76, mc-rs = 68
… 320 écart(s) de plus
```

#### `liquides/source-retiree`

Source d'eau étalée puis retirée par /setblock : ordre et rythme du séchage.

```text
changements [-9 200 -9] → [9 200 9] : [18].Tick : BDS = 20, mc-rs = 25
```

#### `liquides/source-lave-retiree`

Source de lave étalée puis retirée.

```text
changements [-9 200 -9] → [9 200 9] : [22].Tick : BDS = 60, mc-rs = 88
```

#### `liquides/lave-sur-eau`

Lave qui tombe sur une source d'eau (pierre), lave qui coule vers une source d'eau dans une rigole.

```text
changements [-5 199 -5] → [5 202 11] : (liste) : 55 élément(s) chez BDS, 53 chez mc-rs
changements [-5 199 -5] → [5 202 11] : [5].Block : BDS = "minecraft:lava[liquid_depth=1]", mc-rs = "minecraft:lava[liquid_depth=10]"
changements [-5 199 -5] → [5 202 11] : [6].Block : BDS = "minecraft:lava[liquid_depth=10]", mc-rs = "minecraft:lava[liquid_depth=1]"
changements [-5 199 -5] → [5 202 11] : [7].Block : BDS = "minecraft:lava[liquid_depth=1]", mc-rs = "minecraft:lava[liquid_depth=2]"
changements [-5 199 -5] → [5 202 11] : [7].Tick : BDS = 149, mc-rs = 179
changements [-5 199 -5] → [5 202 11] : [8].Block : BDS = "minecraft:lava[liquid_depth=2]", mc-rs = "minecraft:lava[liquid_depth=4]"
changements [-5 199 -5] → [5 202 11] : [9].Block : BDS = "minecraft:lava[liquid_depth=4]", mc-rs = "minecraft:lava[liquid_depth=10]"
changements [-5 199 -5] → [5 202 11] : [9].Tick : BDS = 179, mc-rs = 89
changements [-5 199 -5] → [5 202 11] : [10].Block : BDS = "minecraft:lava[liquid_depth=10]", mc-rs = "minecraft:lava[liquid_depth=2]"
changements [-5 199 -5] → [5 202 11] : [10].Tick : BDS = 90, mc-rs = 60
changements [-5 199 -5] → [5 202 11] : [11].Block : BDS = "minecraft:lava[liquid_depth=2]", mc-rs = "minecraft:lava[liquid_depth=4]"
changements [-5 199 -5] → [5 202 11] : [11].Position[2] : BDS = 0, mc-rs = 10
changements [-5 199 -5] → [5 202 11] : [11].Tick : BDS = 60, mc-rs = 67
changements [-5 199 -5] → [5 202 11] : [12].Position[2] : BDS = 10, mc-rs = -1
changements [-5 199 -5] → [5 202 11] : [12].Tick : BDS = 67, mc-rs = 178
changements [-5 199 -5] → [5 202 11] : [13].Block : BDS = "minecraft:lava[liquid_depth=4]", mc-rs = "minecraft:lava[liquid_depth=1]"
changements [-5 199 -5] → [5 202 11] : [13].Tick : BDS = 179, mc-rs = 149
changements [-5 199 -5] → [5 202 11] : [14].Block : BDS = "minecraft:lava[liquid_depth=1]", mc-rs = "minecraft:lava[liquid_depth=2]"
changements [-5 199 -5] → [5 202 11] : [14].Tick : BDS = 149, mc-rs = 179
changements [-5 199 -5] → [5 202 11] : [15].Block : BDS = "minecraft:lava[liquid_depth=2]", mc-rs = "minecraft:lava[liquid_depth=4]"
changements [-5 199 -5] → [5 202 11] : [16].Block : BDS = "minecraft:lava[liquid_depth=4]", mc-rs = "minecraft:lava[liquid_depth=2]"
changements [-5 199 -5] → [5 202 11] : [16].Position[2] : BDS = 1, mc-rs = 10
changements [-5 199 -5] → [5 202 11] : [16].Tick : BDS = 179, mc-rs = 37
changements [-5 199 -5] → [5 202 11] : [17].Block : BDS = "minecraft:lava[liquid_depth=2]", mc-rs = "minecraft:lava[liquid_depth=4]"
changements [-5 199 -5] → [5 202 11] : [17].Position[2] : BDS = 10, mc-rs = 0
… 65 écart(s) de plus
```

#### `liquides/eau-tombe-sur-lave`

Eau qui tombe sur une source de lave, puis sur de la lave étalée.

```text
changements [-14 199 -6] → [14 203 6] : (liste) : 404 élément(s) chez BDS, 398 chez mc-rs
changements [-14 199 -6] → [14 203 6] : [310].Block : BDS = "minecraft:water[liquid_depth=14]", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-14 199 -6] → [14 203 6] : [311].Block : BDS = "minecraft:water[liquid_depth=1]", mc-rs = "minecraft:water[liquid_depth=14]"
changements [-14 199 -6] → [14 203 6] : [312].Block : BDS = "minecraft:water[liquid_depth=2]", mc-rs = "minecraft:water[liquid_depth=1]"
changements [-14 199 -6] → [14 203 6] : [312].Tick : BDS = 67, mc-rs = 61
changements [-14 199 -6] → [14 203 6] : [313].Block : BDS = "minecraft:obsidian", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-14 199 -6] → [14 203 6] : [313].Position[2] : BDS = 0, mc-rs = -6
changements [-14 199 -6] → [14 203 6] : [313].Tick : BDS = 32, mc-rs = 66
changements [-14 199 -6] → [14 203 6] : [314].Block : BDS = "minecraft:cobblestone", mc-rs = "minecraft:obsidian"
changements [-14 199 -6] → [14 203 6] : [317].Block : BDS = "minecraft:water[liquid_depth=2]", mc-rs = "minecraft:cobblestone"
changements [-14 199 -6] → [14 203 6] : [317].Tick : BDS = 57, mc-rs = 47
changements [-14 199 -6] → [14 203 6] : [319].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=1]"
changements [-14 199 -6] → [14 203 6] : [320].Block : BDS = "minecraft:water[liquid_depth=1]", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-14 199 -6] → [14 203 6] : [321].Block : BDS = "minecraft:water[liquid_depth=2]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-14 199 -6] → [14 203 6] : [321].Position[2] : BDS = 6, mc-rs = -1
changements [-14 199 -6] → [14 203 6] : [321].Tick : BDS = 67, mc-rs = 36
changements [-14 199 -6] → [14 203 6] : [322].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=4]"
changements [-14 199 -6] → [14 203 6] : [323].Block : BDS = "minecraft:water[liquid_depth=4]", mc-rs = "minecraft:water[liquid_depth=5]"
changements [-14 199 -6] → [14 203 6] : [324].Block : BDS = "minecraft:water[liquid_depth=5]", mc-rs = "minecraft:water[liquid_depth=6]"
changements [-14 199 -6] → [14 203 6] : [325].Block : BDS = "minecraft:water[liquid_depth=6]", mc-rs = "minecraft:water[liquid_depth=2]"
changements [-14 199 -6] → [14 203 6] : [325].Tick : BDS = 52, mc-rs = 32
changements [-14 199 -6] → [14 203 6] : [326].Block : BDS = "minecraft:water[liquid_depth=2]", mc-rs = "minecraft:water[liquid_depth=3]"
changements [-14 199 -6] → [14 203 6] : [327].Block : BDS = "minecraft:water[liquid_depth=3]", mc-rs = "minecraft:water[liquid_depth=4]"
changements [-14 199 -6] → [14 203 6] : [328].Block : BDS = "minecraft:water[liquid_depth=4]", mc-rs = "minecraft:water[liquid_depth=5]"
changements [-14 199 -6] → [14 203 6] : [329].Block : BDS = "minecraft:water[liquid_depth=5]", mc-rs = "minecraft:water[liquid_depth=6]"
… 125 écart(s) de plus
```

#### `liquides/casse-eau`

Couloirs d'un bloc fermés, un objet posé en z = 0 dans chacun (torch, redstone_wire, poppy, short_grass, rail, snow_layer, web, white_carpet, lever, wooden_button, trip_wire, standing_sign, oak_slab, oak_fence, oak_leaves, skeleton_skull, fern, unpowered_repeater, wooden_pressure_plate), flowing_water au bout nord : blocs cassés, traversés ou qui arrêtent le liquide, objets lâchés.

```text
objets lâchés : (liste) : 7 élément(s) chez BDS, 6 chez mc-rs
objets lâchés : [0].Départ : BDS = "tiré au hasard dans la case", mc-rs = "centre"
objets lâchés : [1].Départ : BDS = "hors de la plage de BDS (0.643 ; 0.834 ; 0.072)", mc-rs = "centre"
objets lâchés : [1].Élan : BDS = "autre (-0.016 ; 0.157 ; -0.081)", mc-rs = "(±0,1 ; 0,2 ; ±0,1)"
objets lâchés : [2].Départ : BDS = "tiré au hasard dans la case", mc-rs = "centre"
objets lâchés : [2].Élan : BDS = "autre (0.007 ; 0.157 ; 0.097)", mc-rs = "(±0,1 ; 0,2 ; ±0,1)"
objets lâchés : [3].Départ : BDS = "tiré au hasard dans la case", mc-rs = "centre"
objets lâchés : [3].Élan : BDS = "autre (-0.052 ; 0.157 ; 0.026)", mc-rs = "(±0,1 ; 0,2 ; ±0,1)"
objets lâchés : [4].Case[1] : BDS = 201, mc-rs = 200
objets lâchés : [4].Départ : BDS = "hors de la plage de BDS (0.375 ; 0.004 ; 0.729)", mc-rs = "centre"
objets lâchés : [4].Élan : BDS = "autre (0.087 ; 0.157 ; -0.035)", mc-rs = "(±0,1 ; 0,2 ; ±0,1)"
objets lâchés : [5].Case[0] : BDS = -6, mc-rs = 12
objets lâchés : [5].Départ : BDS = "tiré au hasard dans la case", mc-rs = "centre"
objets lâchés : [5].Objet.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:skeleton_skull[facing_direction=0]"
objets lâchés : [5].Objet.ItemType.NetworkID : BDS = 329, mc-rs = 144
objets lâchés : [5].Élan : BDS = "autre (-0.085 ; 0.157 ; 0.086)", mc-rs = "(±0,1 ; 0,2 ; ±0,1)"
objets lâchés : [6] : seulement chez BDS : {"Case":[12,200,0],"Départ":"tiré au hasard dans la case","Moment":"sans particule de destruction dans la case","Objet":{"BlockRuntimeID":"minecraft:skeleton_skull[facing_direction=0]","Count":1,"Item… (298 car.)
```

#### `colonnes-de-bulles/eau-apres-base`

Eau posée par /fill sur du sable des âmes déjà en place.

```text
changements [10 188 0] → [10 202 0] : (liste) : 10 élément(s) chez BDS, 20 chez mc-rs
changements [10 188 0] → [10 202 0] : [1].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:bubble_column[drag_down=0]"
changements [10 188 0] → [10 202 0] : [3].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:bubble_column[drag_down=0]"
changements [10 188 0] → [10 202 0] : [5].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:bubble_column[drag_down=0]"
changements [10 188 0] → [10 202 0] : [5].Position[1] : BDS = 195, mc-rs = 192
changements [10 188 0] → [10 202 0] : [6].Position[1] : BDS = 196, mc-rs = 193
changements [10 188 0] → [10 202 0] : [7].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:bubble_column[drag_down=0]"
changements [10 188 0] → [10 202 0] : [7].Position[1] : BDS = 197, mc-rs = 193
changements [10 188 0] → [10 202 0] : [7].Tick : BDS = 0, mc-rs = 3
changements [10 188 0] → [10 202 0] : [8].Position[1] : BDS = 198, mc-rs = 194
changements [10 188 0] → [10 202 0] : [9].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:bubble_column[drag_down=0]"
changements [10 188 0] → [10 202 0] : [9].Position[1] : BDS = 199, mc-rs = 194
changements [10 188 0] → [10 202 0] : [9].Tick : BDS = 0, mc-rs = 4
changements [10 188 0] → [10 202 0] : [10] : seulement chez mc-rs : {"Block":"minecraft:water[liquid_depth=0]","Position":[10,195,0],"Tick":0}
changements [10 188 0] → [10 202 0] : [11] : seulement chez mc-rs : {"Block":"minecraft:bubble_column[drag_down=0]","Position":[10,195,0],"Tick":5}
changements [10 188 0] → [10 202 0] : [12] : seulement chez mc-rs : {"Block":"minecraft:water[liquid_depth=0]","Position":[10,196,0],"Tick":0}
seconde couche : (liste) : 0 élément(s) chez BDS, 20 chez mc-rs
seconde couche : [0] : seulement chez mc-rs : {"BlockPos":[10,190,0],"BlockRuntimeID":"minecraft:flowing_water[liquid_depth=0]","Flags":3}
seconde couche : [1] : seulement chez mc-rs : {"BlockPos":[10,190,0],"BlockRuntimeID":"minecraft:water[liquid_depth=0]","Flags":2}
seconde couche : [2] : seulement chez mc-rs : {"BlockPos":[10,191,0],"BlockRuntimeID":"minecraft:flowing_water[liquid_depth=0]","Flags":3}
```

#### `colonnes-de-bulles/trouee`

Bloc du milieu de la colonne changé en air.

```text
changements [10 188 0] → [10 202 0] : (liste) : 4 élément(s) chez BDS, 7 chez mc-rs
changements [10 188 0] → [10 202 0] : [0].Block : BDS = "minecraft:water[liquid_depth=0]", mc-rs = "minecraft:air"
changements [10 188 0] → [10 202 0] : [1].Block : BDS = "minecraft:bubble_column[drag_down=0]", mc-rs = "minecraft:water[liquid_depth=8]"
changements [10 188 0] → [10 202 0] : [3].Block : BDS = "minecraft:bubble_column[drag_down=0]", mc-rs = "minecraft:water[liquid_depth=0]"
changements [10 188 0] → [10 202 0] : [3].Tick : BDS = 7, mc-rs = 12
changements [10 188 0] → [10 202 0] : [4] : seulement chez mc-rs : {"Block":"minecraft:water[liquid_depth=0]","Position":[10,197,0],"Tick":18}
changements [10 188 0] → [10 202 0] : [5] : seulement chez mc-rs : {"Block":"minecraft:water[liquid_depth=0]","Position":[10,198,0],"Tick":24}
changements [10 188 0] → [10 202 0] : [6] : seulement chez mc-rs : {"Block":"minecraft:water[liquid_depth=0]","Position":[10,199,0],"Tick":30}
seconde couche : (liste) : 4 élément(s) chez BDS, 0 chez mc-rs
seconde couche : [0] : seulement chez BDS : {"BlockPos":[10,194,0],"BlockRuntimeID":"minecraft:flowing_water[liquid_depth=0]","Flags":3}
seconde couche : [1] : seulement chez BDS : {"BlockPos":[10,194,0],"BlockRuntimeID":"minecraft:water[liquid_depth=0]","Flags":2}
seconde couche : [2] : seulement chez BDS : {"BlockPos":[10,195,0],"BlockRuntimeID":"minecraft:flowing_water[liquid_depth=0]","Flags":3}
```

#### `colonnes-de-bulles/cochon-monte`

Entités lâchées dans une colonne montante, puis cherchées 4 s plus tard à l'autre bout : cochon.

```text
réponses de testfor : [1].OutputMessages[0].Message : BDS = "commands.testfor.success", mc-rs = "commands.generic.noTargetMatch"
réponses de testfor : [1].OutputMessages[0].Parameters : 1 élément(s) chez BDS, 0 chez mc-rs
réponses de testfor : [1].OutputMessages[0].Parameters[0] : seulement chez BDS : "Pig"
réponses de testfor : [1].OutputMessages[0].Success : BDS = true, mc-rs = false
réponses de testfor : [1].SuccessCount : BDS = 1, mc-rs = 0
```

<!-- parity:fin -->
