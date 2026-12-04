# 06 - Système de blocs

Port du modèle de PocketMine-MP (`block/Block.php`, `world/World.php`, `world/BlockTransaction.php`,
`block/utils/*`), dans `crates/mc-rs-server/src/block/`. Ce document décrit ce qui est en place, comment c'est
vérifié et ce qui manque.

## Organisation

| Fichier | Rôle | Équivalent PMMP |
|---|---|---|
| `block/state.rs` | nom et propriétés de chaque état de la palette, passage à l'état voisin (`with_int`, `with_bool`, `with_str`, `convert`) | `BlockStateReader` / `BlockStateWriter` |
| `block/physics.rs` | appui de chaque face, inflammabilité, lumière émise et filtrée, transparence, instrument du bloc de notes | `SupportType`, `getFlammability`, `getLightLevel` |
| `block/facing.rs` | faces et directions | `pocketmine\math\Facing`, `Axis` |
| `block/behavior.rs` | trait `Behavior` (les crochets d'un bloc) et table qui donne le comportement de chaque runtime ID | `Block` |
| `block/families/` | comportements par famille de blocs | `block/*.php` |
| `block/interact.rs` | clic droit sur un bloc  interaction puis pose | `World::useItemOn` |
| `block/updater.rs` | mises à jour programmées, des voisins et aléatoires d'une dimension | `World::tick` (partie blocs) |
| `block/world.rs` | vue d'une dimension pour les comportements  lecture, écriture, sons, drops, entités, règles | méthodes de `World` appelées par `Block` |
| `block/entities.rs` | TNT amorcée et bloc qui tombe | `PrimedTNT`, `FallingBlock` |
| `block/server.rs` | raccord à la boucle principale  règles, tick, envoi des effets | `World::tick` appelé par `Server` |
| `block/testing.rs` | monde plat en mémoire pour les tests | |

Aucun runtime ID n'est écrit en dur  un état se trouve par son nom et ses propriétés
(`BLOCKS.get("minecraft:farmland")`, `state::with_int(id, "growth", 7)`). La palette (`data/canonical_block_states.nbt`,
dragonfly v0.11.6, 23 960 états) donne l'ordre des runtime IDs (`blockNetworkIdsAreHashes = false`). Les données
physiques (`data/block_physics.json`) viennent du dump de BDS d'Allay, refait par `scripts/dev/build_block_physics.py`
à chaque changement de palette.

## Le trait `Behavior`

Un bloc sans comportement se pose dans son état par défaut, ne réagit à rien et se casse en laissant de l'air (ou
l'eau qu'il contenait). Les crochets, tous facultatifs 

| Crochet | Appelé par | PMMP |
|---|---|---|
| `can_be_replaced(id)` | pose | `canBeReplaced` |
| `can_be_placed_at(w, ctx, is_clicked)` | pose | `canBePlacedAt` |
| `place(w, ctx, tx)` | pose  remplit la `Transaction` (un ou plusieurs blocs) | `place` |
| `on_post_place(w, pos, id)` | après la pose (block entity du bloc de notes) | `onPostPlace` |
| `on_interact(w, pos, id, ctx)` | clic droit | `onInteract` |
| `on_break(w, pos, id)` | cassage par un joueur | `onBreak` |
| `on_nearby_block_change(w, pos, id)` | file des voisins | `onNearbyBlockChange` |
| `ticks_randomly(id)` / `on_random_tick` | ticks aléatoires | `ticksRandomly` / `onRandomTick` |
| `on_scheduled_update(w, pos, id)` | mise à jour programmée échue | `onScheduledUpdate` |
| `weak_power` / `strong_power` | futur moteur de redstone | `getWeakPower`, `getStrongPower` (redstone de PMMP absente) |

`InteractContext` porte l'item, la face, le point cliqué, la vue du joueur (`PlayerView`  créatif, faim, yeux, yaw)
et ce que le bloc rend à la connexion  changement de l'item tenu (`ItemChange::Consume`, `Damage`, `Replace`),
items rendus au joueur (`returned`), fenêtre à ouvrir (`ui`), point de réapparition (`set_spawn`), nourriture
(`food`).

## Le monde vu des blocs (`BlockWorld`)

- `get`, `set`, `remove`, `side`, couche liquide (`get_liquid`, `set_liquid`) 
- `schedule(pos, délai)` (`scheduleDelayedBlockUpdate`, l'échéance la plus proche gagne) 
- `break_naturally` (`useBreakOn` sans joueur  drops, son, particules), `drop_item`, `spawn` (entités) 
- `grow`, `grow_structure`, `spread`, `form`, `melt`  changements soumis aux événements du serveur
  (`BlockGrowEvent`, `BlockSpreadEvent`, `BlockFormEvent`, `BlockMeltEvent`  `BlockBurnEvent` dans `fire.rs`),
  annulables par un plugin 
- `notify_redstone`  aujourd'hui une simple mise à jour des voisins, que le moteur de redstone remplacera 
- `sound`, `block_sound`, `sound_with_data`, `level_event`, `packet` 
- `block_entity`, `set_block_entity`, `remove_block_entity` 
- lumière  `block_light_at_least`, `light_at_least` (voir les raccourcis) 
- `rules()`  `randomTickSpeed`, `doFireTick`, `doTileDrops`, `tntExplodes`, baisse de la lumière du ciel, pluie,
  difficulté, rayon des ticks.

Tout ce qui doit partir vers les joueurs (blocs changés, sons, particules, drops, entités à créer) est rangé dans
`Effects`. La boucle principale les vide à chaque tick serveur (`send_block_effects` dans `main.rs`) et les envoie
aux joueurs de la dimension  un bloc changé plusieurs fois dans le tick ne part qu'une fois, dans son état final, sur
les deux couches.

## Mises à jour (`updater.rs`)

Un tick de jeu (20 par seconde) de chaque dimension, dans l'ordre de PMMP `World::tick` 

1. mises à jour programmées échues (`onScheduledUpdate`) 
2. file des voisins  chaque `set` y met le bloc et ses six voisins, la file est vidée dans le même tick (cascade,
   65 536 au plus par tick) 
3. ticks aléatoires  chunks à moins de `tick_radius` d'un joueur (4, borné par la distance de vue) dont les huit
   voisins sont chargés, `3 × randomTickSpeed` blocs tirés par sous-chunk. Un drapeau par sous-chunk (« contient un
   bloc à ticks aléatoires ») évite de tirer dans les sous-chunks qui n'en ont pas  il est remis à zéro à chaque
   écriture (`ChunkCache::set_block`).

`randomTickSpeed` de Bedrock est une vitesse relative (1 par défaut)  PMMP et dragonfly tirent 3 blocs par
sous-chunk, mc-rs aussi. Les liquides (`liquid_flow.rs`) passent par les mêmes étapes.

## Clic droit (`interact.rs`, `connection/block_use.rs`)

Les deux routes du client (`PlayerAuthInput` avec `PerformItemInteraction`, `InventoryTransaction` `UseItem`)
arrivent dans `Connection::use_item_on`, qui suit PMMP `World::useItemOn` 

1. `on_interact` du bloc cliqué (porte, levier, gâteau, bloc de notes, interface…) 
2. usage de l'item sur le bloc, hors du système de blocs  briquet (portail du Nether, feu par `fire::light`), œil de
   l'Ender, seaux, bateau, wagonnet et porte-armure (`entity_interact::objects`) 
3. pose  `block_for_item`, `placement_transaction` (`canBePlacedAt` puis `place`), événement `BlockPlaceEvent`,
   `apply_placement` (le bloc posé dans l'eau la garde dans la seconde couche s'il peut la contenir), `on_post_place`,
   son de pose, puis golem si la citrouille complète un corps (`entity_interact::golems`).

L'ancienne chaîne de `if` de `connection/movement.rs` a disparu.

## Familles

| Famille | Fichier | Contenu | Référence |
|---|---|---|---|
| Portes, trappes, portillons | `openable.rs` | pose orientée, deux moitiés, charnière, ouverture, sons  portes et trappes en fer fermées à la main | PMMP `Door`, `Trapdoor`, `FenceGate` |
| Boutons, leviers | `switches.rs` | appui, relâchement programmé (20 ou 30 ticks), `weak_power` / `strong_power` | PMMP `Button`, `Lever` |
| Cultures | `crops.rs` | blé, carottes, pommes de terre, betteraves, tiges (melon, citrouille), verrue du Nether, baies sucrées, cacao  poudre d'os | PMMP `Crops`, `Stem`, `NetherWartPlant`, `SweetBerryBush`, `CocoaBlock`, `CropGrowthHelper` |
| Plantes | `plants.rs` | pousses d'arbres (arbres de la génération du monde), canne à sucre, cactus, bambou, varech, lianes | PMMP `Sapling`, `Sugarcane`, `Cactus`, `Bamboo`  dragonfly pour varech et lianes |
| Sols | `ground.rs` | herbe et mycélium qui gagnent la terre, terre labourée (hydratation, piétinement), chemin, feuilles qui se décomposent, houe et pelle | PMMP `Grass`, `Mycelium`, `Farmland`, `Leaves` |
| Outils | `tools.rs` | hache (écorce, cire retirée, oxydation retirée), rayon de miel, cisailles sur la citrouille | PMMP `Wood`, `CopperTrait`, `Pumpkin` |
| Feu, TNT | `fire.rs` | propagation et extinction (`doFireTick`), feu des âmes, allumage au briquet, TNT allumée | PMMP `Fire`, `SoulFire`, `FlintSteel`, `TNT` |
| Gravité | `gravity.rs` | sable, gravier, œuf de dragon, enclumes, poudre de béton qui durcit au contact de l'eau | PMMP `FallableTrait`, `ConcretePowder`, `Anvil` |
| Glace, neige | `snow.rs` | glace qui fond, glace givrée, couche de neige | PMMP `Ice`, `FrostedIce`, `SnowLayer` |
| Gâteau | `cake.rs` | parts, bougie, allumage | PMMP `Cake`, `CakeWithCandle` |
| Bloc de notes | `note.rs` | hauteur (block entity `Music`), instrument du bloc du dessous | Allay et dragonfly (PMMP  « TODO ») |
| Orientés | `oriented.rs` | axe, face vers le joueur, escaliers, dalles | PMMP `PillarRotationTrait`, `Stair`, `Slab` |
| Accrochés | `attached.rs` | torches, échelles, plantes et autres blocs qui tombent sans support | PMMP `Torch`, `Ladder` |
| Interfaces | `ui.rs` | coffres, établi, enclume, table d'enchantement, fourneau, lit | PMMP `Chest`, `CraftingTable`… |

Entités créées par des blocs (`entities.rs`)  TNT amorcée (80 ticks, explosion de puissance 4, dégâts de
`Explosion::explodeB`, réaction en chaîne avec une mèche de 10 à 30 ticks, règle `tntExplodes`) et bloc qui tombe
(gravité 0,04, freinage 0,02, pose à l'arrivée ou drop si la place est prise, usure et dégâts de l'enclume).

Règles de jeu  `randomTickSpeed` et `doFireTick` sont lues par les blocs  `mobGriefing` concerne les mobs
(explosion du creeper, déjà respectée dans `main.rs`)  aucun bloc de ce module n'en dépend, puisque les mobs ne
piétinent pas encore la terre labourée.

## Vérification

- Tests unitaires  `cargo test -p mc-rs-server block::` (65 tests, un ou plusieurs par famille, sur un monde plat
  en mémoire).
- Scénario de bout en bout  `scripts/dev/bds_capture` (`bds-capture blocks`) se connecte comme un client et joue
  porte, bouton, levier, blé (qui pousse sous `randomTickSpeed` 1000), sable, bloc de notes, gâteau et TNT 
  `scripts/dev/check_block_scenario.py` vérifie les états et les sons reçus. Contre mc-rs  toutes les vérifications
  passent.
- Comparaison avec BDS 1.26.66.1 (même scénario, BDS lancé par l'outil sur une copie, monde plat)  mêmes états pour
  la porte posée (direction, charnière, moitiés), le bouton, le levier, le blé, le sable, la note (instrument et
  hauteur), le gâteau et la TNT. Écarts trouvés et corrigés  l'ouverture d'une porte n'est écrite que dans la moitié
  basse  boutons et leviers jouent `button.click_on` / `button.click_off` avec le nouvel état (PMMP  `power.on` /
  `power.off`)  le son de pose porte l'état par défaut du bloc de l'item, celui de la porte l'état de la moitié basse
  avant le clic. Sur le monde plat de BDS, la pose de la porte est refusée sans cause trouvée  elle passe sur un
  monde normal, d'où viennent les états de la porte.

## Raccourcis et manques

Raccourcis marqués `shortcut:` dans le code 

- lumière  pas de propagation, la lumière d'un bloc est cherchée sans obstacle autour des sources
  (`world.rs`), en attendant un moteur d'éclairage 
- entités des blocs  collisions par bloc entier sur la colonne du centre, exposition à une explosion toujours à 1,
  zone d'explosion en sphère (`explosion.rs`), joueur arrivé après l'apparition qui ne voit pas l'entité
  (`entities.rs`) 
- pas de refus de la pose quand une entité occupe la place (`block_use.rs`) 
- une pile donnée en partie puis refusée tombe en entier (`block_use.rs`) 
- terre labourée  pas de mémoire de la dernière eau trouvée (`ground.rs`) 
- aura de feu qui n'allume pas la TNT (`fire.rs`) 
- bloc de notes sans particule (paquet `BlockEvent` absent de mc-rs-proto) 
- varech  pas d'âge redonné au hasard quand le bloc du dessus est cassé (`plants.rs`).

Manques connus 

- redstone  les émetteurs déclarent leur puissance, les récepteurs (portes, trappes, lampes, bloc de notes)
  n'y réagissent pas encore 
- oxydation aléatoire du cuivre, téléportation de l'œuf de dragon, piétinement de la terre labourée par les mobs 
- propriétés de connexion du feu, du fil de redstone et du chorus (protocole 2225) laissées à leur valeur par
  défaut 
- forme d'angle des escaliers (`minecraft:corner`) toujours `none` 
- instrument du bloc de notes lu dans les étiquettes de BDS  obsidienne, minerais et netherrack n'y sont pas
  « pierre », à comparer sur BDS.
