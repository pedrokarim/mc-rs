# 26 : dimensions (Nether, End)

Architecture des dimensions de mc-rs et séquences réseau relevées sur BDS 1.26.66.1. Génération :
[`27-DIMENSIONS-GENERATION-SPEC.md`](27-DIMENSIONS-GENERATION-SPEC.md) ; écarts restants :
[`28-DIMENSIONS-SUIVIS.md`](28-DIMENSIONS-SUIVIS.md).

## 0. Références

PocketMine-MP ne gère pas les dimensions : `ChangeDimensionPacket` n'y est jamais envoyé, il n'a ni End ni
liaison des portails, et sa classe `World` n'a pas de dimension. La référence est BDS 1.26.66.1
(`.reference/bds/`), observé par `scripts/dev/bds_capture` (scénarios joués par un bot, captures des
paquets) et par la lecture de la base LevelDB de ses mondes (`scripts/dev/dimension_blocks.py`). Les
algorithmes de génération ont été relevés sur BDS 1.26.52.3 (adresses dans les en-têtes des modules).
dragonfly et Allay ont servi au départ pour la séquence réseau et les portails ; là où ils diffèrent de
BDS, BDS l'emporte (voir § 3).

## 1. Constantes et paquets

Identifiants : `OVERWORLD = 0`, `NETHER = 1`, `THE_END = 2` (`dimensions::DimensionId`).

| Dimension | Y min | Y max | Sous-chunks |
|---|---|---|---|
| Overworld | -64 | 320 | 24 (indices -4 à 19) |
| Nether | 0 | 128 | 8 (0 à 7) |
| End | 0 | 256 | 16 (0 à 15) |

| Paquet | ID | Format |
|---|---|---|
| `ChangeDimension` | 0x3D | dimension VarInt32, position 3 × f32, respawn bool, loadingScreenId optionnel (u32) |
| `Respawn` | 0x2D | position 3 × f32, état u8 (0 recherche, 1 prêt, 2 client prêt), acteur VarU64 |
| `PlayerAction` | 0x24 | action 14 = fin du changement de dimension, envoyée par le serveur |
| `ShowCredits` | 0x4B | acteur VarU64, état VarInt32 zigzag (0 début, 1 fin) |
| `LevelChunk` | 0x3A | `dimension_id` de la dimension du joueur |

## 2. Un monde par dimension

`world/worlds.rs` : trois `ChunkCache` (un par dimension, chacun avec son générateur) partagent une seule
base LevelDB (`Arc<Mutex<WorldStorage>>`, un seul verrou de fichier possible). Clés au format de Bedrock :
8 octets `[cx][cz]` pour l'Overworld, 12 octets `[cx][cz][dim]` pour le Nether et l'End, suivis du tag
(et de l'indice du sous-chunk). Les mondes Overworld existants restent lisibles sans migration.

Une `Connection` a un `current_dimension` ; au changement de dimension, son `chunk_cache` pointe vers le
cache de la dimension cible et tout le code de chunks du joueur suit.

Le reste du monde vit aussi par dimension : chaque mob, objet au sol, orbe, projectile, son, explosion et
barre de boss appartient à une dimension et n'est montré qu'aux joueurs de celle-ci ; les objets au sol
sont tickés contre le monde de leur dimension ; la pluie ne touche que l'Overworld.

Données propres à un monde, dans `run/worlds/<monde>/` :
- `portals.json` : la liste `PortalRecords` de BDS (clé LevelDB `portals`) ;
- `dragon_fight.json` : le `DragonFight` de BDS (clé `TheEnd`).

## 3. Changement de dimension

`connection/dimension.rs`, `change_dimension_as`. Suite relevée sur BDS (arrivée dans l'End, passage d'un
portail du Nether) et reproduite :

```
ChangeDimension            position des pieds, respawn = false
NetworkChunkPublisherUpdate
LevelChunk…                premier lot ; le reste suit au rythme habituel
MovePlayer                 mode 1 (reset), position des yeux, on_ground
PlayerAction               action 14
```

BDS n'envoie ni StopSound ni PlayStatus(PlayerSpawn), que la séquence de dragonfly suivie jusque-là
ajoutait. BDS envoie en plus un `Event` (statistique de changement de dimension) et un `LevelEventGeneric`
9801 (joueurs endormis), absents de mc-rs. Le MovePlayer de BDS part environ 300 ms après ChangeDimension,
quand les chunks autour du joueur sont prêts.

Sortie de l'End après le générique (réapparition, `respawn = true`) :

```
Respawn                    état 0, position quittée (yeux)
ChangeDimension            dimension 0, position (0, 32767, 0), respawn = true
Respawn                    état 0, position (0, 32767, 0)
NetworkChunkPublisherUpdate, LevelChunk…
Respawn                    état 1, point de réapparition (yeux)
PlayerAction               action 14
MovePlayer                 mode 1, point de réapparition
```

Chez BDS, 3,6 s séparent le second Respawn du troisième (recherche du point de réapparition), et un
SetHealth suit l'action 14 ; mc-rs envoie tout d'un coup et sans SetHealth.

## 4. Portails

**Nether** (`connection/dimension.rs`, `world/nether_portal_build.rs`, `world/portal_records.rs`). Le
joueur reste dans le portail (`nether_portal::PortalState`), puis la position est convertie à l'échelle 1:8.
Comme BDS, mc-rs garde la liste des portails (dimension, coin bas `TpX`/`TpY`/`TpZ`, largeur, axe). Le
portail d'arrivée est le portail connu de la dimension cible le plus proche, à moins de 128 blocs sur
chaque axe (relevé : liés à 33 blocs dans le Nether et à 124 × 92 dans l'Overworld, non liés à 130) ; le
joueur arrive dans la colonne du portail la plus proche de la cible, à `TpY`. Sans portail, mc-rs en
construit un au sol près de la cible ; BDS le pose à 14 à 16 blocs de la cible, algorithme non reproduit.

**End** (`world/end_portal_build.rs`). Cadre rempli par les yeux de l'ender, voyage vers l'End : arrivée en
(100, 50, 0) sur une plateforme d'obsidienne 5 × 5 en y = 49, air sur trois blocs au-dessus.

**Sortie de l'End.** Le portail de sortie envoie `ShowCredits` (début) la première fois seulement, puis
attend le `ShowCredits` (fin) du client avant la réapparition du § 3. Le joueur garde `seen_credits` dans
sa sauvegarde ; les sorties suivantes ramènent directement au point de réapparition.

## 5. Combat du dragon

`dragon_fight_manager.rs`, état sauvegardé comme le `DragonFight` de BDS : dragon tué, déjà tué, apparu,
`ExitPortalLocation`, liste des portails de l'End restants (mélange de `0..20` par la graine), cristaux
détruits.
- Arrivée du premier joueur : portail de sortie éteint posé au-dessus du plus haut bloc de (0, 0) ; le
  dragon apparaît en (0, 128, 0) et les dix cristaux sur les piliers.
- Un cristal soigne le dragon de 1 point tous les 10 ticks s'il est à moins de 32 blocs sur chaque axe. Un
  cristal frappé explose (explosion de cristal, qui casse les blocs même sans `mobGriefing`).
- Mort du dragon : portail rallumé, œuf au premier dragon tué, prochain portail de l'End de la liste en
  y = 75 sur le cercle de rayon 96.

Les phases de vol du dragon relèvent de l'IA des mobs (`ai/`, agent `mobs`).

## 6. Pièges

- Les positions envoyées au client sont celles des yeux (pieds + 1,62), sauf `ChangeDimension`, à la
  position des pieds chez BDS.
- Un bloc `portal` posé par BDS porte `portal_axis` ; la détection compare le nom du bloc, pas son état.
- Un bot de `bds_capture` ne traverse qu'un portail du Nether par session de BDS.
