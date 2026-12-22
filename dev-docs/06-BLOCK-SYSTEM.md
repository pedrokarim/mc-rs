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
| `block/interact.rs` | clic droit sur un bloc : interaction puis pose | `World::useItemOn` |
| `block/updater.rs` | mises à jour programmées, des voisins et aléatoires d'une dimension | `World::tick` (partie blocs) |
| `block/world.rs` | vue d'une dimension pour les comportements : lecture, écriture, sons, drops, entités, règles | méthodes de `World` appelées par `Block` |
| `block/entities.rs` | TNT amorcée et bloc qui tombe | `PrimedTNT`, `FallingBlock` |
| `block/server.rs` | raccord à la boucle principale : règles, tick, envoi des effets | `World::tick` appelé par `Server` |
| `block/testing.rs` | monde plat en mémoire pour les tests | |

Aucun runtime ID n'est écrit en dur : un état se trouve par son nom et ses propriétés
(`BLOCKS.get("minecraft:farmland")`, `state::with_int(id, "growth", 7)`). La palette (`data/canonical_block_states.nbt`,
dragonfly v0.11.6, 23 960 états) donne l'ordre des runtime IDs (`blockNetworkIdsAreHashes = false`). Les données
physiques (`data/block_physics.json`) viennent du dump de BDS d'Allay, refait par `scripts/dev/build_block_physics.py`
à chaque changement de palette.

## Le trait `Behavior`

Un bloc sans comportement se pose dans son état par défaut, ne réagit à rien et se casse en laissant de l'air (ou
l'eau qu'il contenait). Les crochets, tous facultatifs :

| Crochet | Appelé par | PMMP |
|---|---|---|
| `can_be_replaced(id)` | pose | `canBeReplaced` |
| `can_be_placed_at(w, ctx, is_clicked)` | pose | `canBePlacedAt` |
| `place(w, ctx, tx)` | pose : remplit la `Transaction` (un ou plusieurs blocs) | `place` |
| `on_post_place(w, pos, id)` | après la pose (block entity du bloc de notes) | `onPostPlace` |
| `on_interact(w, pos, id, ctx)` | clic droit | `onInteract` |
| `on_break(w, pos, id)` | cassage par un joueur | `onBreak` |
| `on_nearby_block_change(w, pos, id)` | file des voisins | `onNearbyBlockChange` |
| `ticks_randomly(id)` / `on_random_tick` | ticks aléatoires | `ticksRandomly` / `onRandomTick` |
| `on_scheduled_update(w, pos, id)` | mise à jour programmée échue | `onScheduledUpdate` |
| `weak_power` / `strong_power` | moteur de redstone (`block/redstone/`) | Allay `getWeakPower`, `getStrongPower` (PMMP n'a pas de redstone) |

`InteractContext` porte l'item, la face, le point cliqué, la vue du joueur (`PlayerView` : créatif, faim, yeux, yaw)
et ce que le bloc rend à la connexion : changement de l'item tenu (`ItemChange::Consume`, `Damage`, `Replace`),
items rendus au joueur (`returned`), fenêtre à ouvrir (`ui`), point de réapparition (`set_spawn`), nourriture
(`food`).

## Le monde vu des blocs (`BlockWorld`)

- `get`, `set`, `remove`, `side`, couche liquide (`get_liquid`, `set_liquid`) ;
- `schedule(pos, délai)` (`scheduleDelayedBlockUpdate`, l'échéance la plus proche gagne) ;
- `break_naturally` (`useBreakOn` sans joueur : drops, son, particules), `drop_item`, `spawn` (entités) ;
- `grow`, `grow_structure`, `spread`, `form`, `melt` : changements soumis aux événements du serveur
  (`BlockGrowEvent`, `BlockSpreadEvent`, `BlockFormEvent`, `BlockMeltEvent` ; `BlockBurnEvent` dans `fire.rs`),
  annulables par un plugin ;
- `notify_redstone` : mise à jour des voisins et des blocs qu'ils alimentent (`redstone::notify_around`) ;
- `redstone()` : état passager du moteur de redstone (récepteurs alimentés, torches grillées, entités sur les
  capteurs, joueurs devant un conteneur) ;
- `sound`, `block_sound`, `sound_with_data`, `level_event`, `packet` ;
- `block_entity`, `set_block_entity`, `remove_block_entity` ;
- lumière : `block_light`, `sky_light`, `potential_sky_light`, `block_light_at_least`, `light_at_least`,
  `potential_light_at_least`, lues dans le moteur d'éclairage (voir « Lumière ») ;
- `rules()` : `randomTickSpeed`, `doFireTick`, `doTileDrops`, `tntExplodes`, baisse de la lumière du ciel, pluie,
  difficulté, rayon des ticks.

Tout ce qui doit partir vers les joueurs (blocs changés, sons, particules, drops, entités à créer) est rangé dans
`Effects`. La boucle principale les vide à chaque tick serveur (`send_block_effects` dans `block_effects.rs`) et les envoie
aux joueurs de la dimension : un bloc changé plusieurs fois dans le tick ne part qu'une fois, dans son état final, sur
les deux couches.

## Mises à jour (`updater.rs`)

Un tick de jeu (20 par seconde) de chaque dimension, dans l'ordre de PMMP `World::tick` :

1. mises à jour programmées échues (`onScheduledUpdate`) ;
2. file des voisins : chaque `set` y met le bloc et ses six voisins, la file est vidée dans le même tick (cascade,
   65 536 au plus par tick) ;
3. ticks aléatoires : chunks à moins de `tick_radius` d'un joueur (4, borné par la distance de vue) dont les huit
   voisins sont chargés, `3 × randomTickSpeed` blocs tirés par sous-chunk. Un drapeau par sous-chunk (« contient un
   bloc à ticks aléatoires ») évite de tirer dans les sous-chunks qui n'en ont pas ; il est remis à zéro à chaque
   écriture (`ChunkCache::set_block`) ;
4. propagation de la lumière préparée par les blocs changés pendant le tick (`ChunkCache::execute_light_updates`,
   PMMP `World::executeQueuedLightUpdates`).

`randomTickSpeed` de Bedrock est une vitesse relative (1 par défaut) ; PMMP et dragonfly tirent 3 blocs par
sous-chunk, mc-rs aussi. Les liquides (`liquid_flow.rs`) passent par les mêmes étapes.

## Lumière (`world/light.rs`)

Port de PMMP `world/light/` (`LightUpdate`, `BlockLightUpdate`, `SkyLightUpdate`, `LightPopulationTask`) et de
`LightArray`. Le client Bedrock calcule sa propre lumière : celle du serveur ne part jamais sur le réseau, elle sert
au jeu.

- Stockage : chaque `ChunkColumn` porte un `ChunkLight`, deux tableaux par sous-chunk de la dimension (lumière des
  blocs, lumière du ciel, un demi-octet par case, sans mémoire tant que le tableau est uniforme) et la carte des
  hauteurs (première hauteur au-dessus du plus haut bloc qui arrête la lumière directe du ciel). La lumière n'est
  pas sauvegardée, comme chez PMMP.
- Données : filtre d'un état = lumière filtrée relevée sur BDS (`physics::light_dampening`) + 1, au plus 15 ;
  émission = `physics::light_emission` ; la lumière directe du ciel est arrêtée par tout bloc qui filtre, par les
  feuilles et par la toile d'araignée (PMMP `blocksDirectSkyLight`).
- Arrivée d'un chunk : `light::populate`, appelé dans `load_or_generate`, donc dans le worker qui lit ou génère le
  chunk (hors de la boucle principale). Le chunk est éclairé seul, comme dans `LightPopulationTask` : la lumière ne
  passe pas d'un chunk à l'autre à ce moment-là. Environ 6,5 ms par chunk du générateur « noise » en debug.
- Bloc changé : `ChunkCache::set_block` prépare les cases à revoir (PMMP `World::updateAllLight`) si l'ancien et le
  nouvel état n'ont pas la même lumière (filtre, émission, arrêt du ciel) ; la propagation, en largeur, retire
  puis répand la lumière à travers tous les chunks en mémoire, une fois par tick de jeu.
- Lecture : `ChunkCache::block_light_at`, `potential_sky_light_at` (15 au-dessus du monde), `full_light_at` (PMMP
  `getFullLightAt`, ciel réduit selon l'heure). 0 dans un chunk absent. Seul l'Overworld a de la lumière du ciel,
  comme avant le moteur.
- Branché sur : croissance des cultures (`potential_light_at_least(pos, 9)`), herbe et mycélium, champignons,
  glace (lumière des blocs voisine d'au moins 12), neige, capteur de lumière, apparition des mobs
  (`minecraft:brightness_filter` des règles vanilla dans `mob_spawner.rs`, à la place de la seule condition de
  nuit : monstres entre 0 et 7, animaux entre 7 et 15).
- Tests : `cargo test -p mc-rs-server world::light` (ciel au-dessus du sol, torche qui baisse d'un niveau par case,
  toit posé puis retiré, salle fermée éclairée puis éteinte, passage d'un chunk à l'autre, terrain généré).

Pas de comparaison avec BDS : le serveur n'envoie pas sa lumière et aucune commande de BDS ne la donne. Seuls le
capteur de lumière (puissance tirée de la lumière du ciel) et la fonte de la glace la laissent voir ; à rejouer
avec les scénarios de la redstone.

## Clic droit (`interact.rs`, `connection/block_use.rs`)

Les deux routes du client (`PlayerAuthInput` avec `PerformItemInteraction`, `InventoryTransaction` `UseItem`)
arrivent dans `Connection::use_item_on`, qui suit PMMP `World::useItemOn` :

1. `on_interact` du bloc cliqué (porte, levier, gâteau, bloc de notes, interface…) ;
2. usage de l'item sur le bloc, hors du système de blocs : briquet (portail du Nether, feu par `fire::light`), œil de
   l'Ender, seaux, bateau, wagonnet et porte-armure (`entity_interact::objects`) ;
3. pose : `block_for_item`, `placement_transaction` (`canBePlacedAt` puis `place`), événement `BlockPlaceEvent`,
   `apply_placement` (le bloc posé dans l'eau la garde dans la seconde couche s'il peut la contenir), `on_post_place`,
   son de pose, puis golem si la citrouille complète un corps (`entity_interact::golems`).

L'ancienne chaîne de `if` de `connection/movement.rs` a disparu.

## Familles

| Famille | Fichier | Contenu | Référence |
|---|---|---|---|
| Portes, trappes, portillons | `openable.rs` | pose orientée, deux moitiés, charnière, ouverture, sons ; portes et trappes en fer fermées à la main | PMMP `Door`, `Trapdoor`, `FenceGate` |
| Boutons, leviers | `switches.rs` | appui, relâchement programmé (20 ou 30 ticks), `weak_power` / `strong_power` | PMMP `Button`, `Lever` |
| Cultures | `crops.rs` | blé, carottes, pommes de terre, betteraves, tiges (melon, citrouille), verrue du Nether, baies sucrées, cacao ; poudre d'os | PMMP `Crops`, `Stem`, `NetherWartPlant`, `SweetBerryBush`, `CocoaBlock`, `CropGrowthHelper` |
| Plantes | `plants.rs` | pousses d'arbres (arbres de la génération du monde), canne à sucre, cactus, bambou, varech, lianes | PMMP `Sapling`, `Sugarcane`, `Cactus`, `Bamboo` ; dragonfly pour varech et lianes |
| Sols | `ground.rs` | herbe et mycélium qui gagnent la terre, terre labourée (hydratation, piétinement), chemin, feuilles qui se décomposent, houe et pelle | PMMP `Grass`, `Mycelium`, `Farmland`, `Leaves` |
| Outils | `tools.rs` | hache (écorce, cire retirée, oxydation retirée), rayon de miel, cisailles sur la citrouille | PMMP `Wood`, `CopperTrait`, `Pumpkin` |
| Feu, TNT | `fire.rs` | propagation et extinction (`doFireTick`), feu des âmes, allumage au briquet, TNT allumée | PMMP `Fire`, `SoulFire`, `FlintSteel`, `TNT` |
| Gravité | `gravity.rs` | sable, gravier, œuf de dragon, enclumes, poudre de béton qui durcit au contact de l'eau | PMMP `FallableTrait`, `ConcretePowder`, `Anvil` |
| Glace, neige | `snow.rs` | glace qui fond, glace givrée, couche de neige | PMMP `Ice`, `FrostedIce`, `SnowLayer` |
| Gâteau | `cake.rs` | parts, bougie, allumage | PMMP `Cake`, `CakeWithCandle` |
| Bloc de notes | `note.rs` | hauteur (block entity `Music`), instrument du bloc du dessous | Allay et dragonfly (PMMP : « TODO ») |
| Orientés | `oriented.rs` | axe, face vers le joueur, escaliers, dalles | PMMP `PillarRotationTrait`, `Stair`, `Slab` |
| Accrochés | `attached.rs` | torches, échelles, plantes et autres blocs qui tombent sans support | PMMP `Torch`, `Ladder` |
| Interfaces | `ui.rs` | coffre, tonneau, établi, enclume, table d'enchantement, fourneau, lit | PMMP `Chest`, `CraftingTable`… |
| Connexions | `connections.rs` | clôtures, murs, vitres et barreaux, plante de chorus : état choisi à la pose puis recalculé à chaque changement d'un voisin (le feu dans `fire.rs`, les escaliers dans `oriented.rs`, le fil dans `redstone/wire.rs`) | dragonfly, Allay, relevé BDS |

Entités créées par des blocs (`entities.rs`) : TNT amorcée (80 ticks, explosion de puissance 4, dégâts de
`Explosion::explodeB`, réaction en chaîne avec une mèche de 10 à 30 ticks, règle `tntExplodes`) et bloc qui tombe
(gravité 0,04, freinage 0,02, pose à l'arrivée ou drop si la place est prise, usure et dégâts de l'enclume).

Règles de jeu : `randomTickSpeed` et `doFireTick` sont lues par les blocs ; `mobGriefing` concerne les mobs
(explosion du creeper, déjà respectée dans `explosion_effects.rs`) ; aucun bloc de ce module n'en dépend, puisque les mobs ne
piétinent pas encore la terre labourée.

## Redstone

PMMP n'a pas de redstone. Le module `block/redstone/` suit Allay, serveur Bedrock qui porte le modèle de vanilla : chaque
bloc déclare la puissance faible et forte (0 à 15) qu'il envoie vers chacune de ses faces, un conducteur (bloc plein
et solide) transmet la puissance forte qu'il reçoit, et chaque composant réagit aux mises à jour de ses voisins et à
ses mises à jour programmées. Les délais et les états sont relevés sur BDS 1.26.66.1.

| Fichier | Contenu | Référence |
|---|---|---|
| `mod.rs` | puissance reçue par une position (`is_powered`, `power_at`), conducteurs, `notify_around`, état passager (`RedstoneState`), tick des capteurs d'entités et des entonnoirs | Allay `AllayDimension::getPowerAt` |
| `components.rs` | comportement de chaque bloc de redstone, blocs qui émettent de la puissance | |
| `wire.rs` | fil : réseau relié recalculé d'un coup depuis les sources, perte d'un niveau par fil, montée et descente le long des blocs, branches `redstone_north`… (`none`, `side`, `up`, apparues en 1.26.60) | Allay `BlockRedstoneWireBaseComponentImpl` |
| `torch.rs` | torche : s'éteint 2 ticks après l'alimentation de son appui, grillée après 8 extinctions en 60 ticks | Allay, dragonfly |
| `diode.rs` | répéteur (1 à 4 ticks de redstone, verrouillage par le côté), comparateur (comparaison, soustraction, lecture des conteneurs et des blocs qui ont une valeur pour lui) | Allay |
| `observer.rs` | observateur : impulsion de 2 ticks, 2 ticks après le changement observé | Allay |
| `sources.rs` | bloc de redstone, bloc cible (puissance selon le point touché par une flèche), capteur de lumière, plaques de pression, coffre piégé, valeurs lues par le comparateur (gâteau, composteur, ruche…), entités sur les plaques, le fil de déclenchement et le rail détecteur | Allay, vanilla |
| `tripwire.rs` | fil de déclenchement et crochets (1 à 40 fils) | Allay |
| `rail.rs` | forme des rails à la pose et reprise des voisins, rails de propulsion et d'activation alimentés en chaîne (8 rails), rail détecteur | Allay |
| `consumers.rs` | lampe (s'éteint 4 ticks après la perte de puissance), ampoule de cuivre (bascule à chaque front montant), front de puissance des portes, trappes, portillons et du bloc de notes | Allay, vanilla |
| `piston.rs` | pistons et pistons collants : 12 blocs au plus, blocs qui cassent ou ne bougent pas (`data/piston_reactions.json`, 1 238 types relevés sur BDS), slime et miel, block entities `PistonArm` et `MovingBlock`, déroulé en quatre ticks comme BDS | Allay, relevé BDS |
| `hopper.rs` | entonnoir : un item toutes les 8 ticks vers le conteneur visé, un item pris au conteneur du dessus ou les items au sol aspirés, bloqué quand il est alimenté | Allay, vanilla |
| `dispenser.rs` | distributeur et dropper : au front montant, 4 ticks plus tard, un item d'une case au hasard ; dropper qui remplit le conteneur d'en face ; distributeur qui tire les flèches, amorce la TNT, vide ou remplit les seaux, allume au briquet, applique la poudre d'os, lance le reste | Allay |
| `lectern.rs` | pupitre : livre posé, page tournée (paquet `LecternUpdate`) qui émet 15 pendant 4 ticks, page ouverte lue par le comparateur | Allay, PMMP `Lectern` |

Les autres récepteurs sont dans leur famille : portes, trappes et portillons (`openable.rs`), bloc de notes
(`note.rs`), TNT amorcée quand elle est alimentée (`fire.rs`), boutons et leviers (`switches.rs`).

Le contenu des conteneurs (coffre, coffre piégé, tonneau, boîtes de Shulker, entonnoir, distributeur, dropper,
fourneaux, alambic) est celui de leur block entity (`block/container.rs`), sauvegardé avec le chunk : la fenêtre
ouverte par un joueur, les entonnoirs, les droppers et `/replaceitem block` lisent et écrivent le même inventaire. Un
conteneur cassé laisse tomber son contenu.

Ordre des mises à jour : deux mises à jour programmées pour le même tick passent dans l'ordre où elles ont été
programmées, et les changements d'état (observateurs, sources éteintes, block entities des conteneurs) sont traités
après chaque mise à jour programmée. C'est ce qui donne à l'horloge de deux observateurs face à face sa période de
6 ticks, celle de BDS.

### Vérification de la redstone

- Tests unitaires : `cargo test -p mc-rs-server block::redstone` (un ou plusieurs par composant, dont l'horloge
  d'observateurs, la rangée de 12 blocs poussés et le refus du treizième, le déroulé du piston, l'entonnoir qui vide
  un coffre, le dropper, le distributeur, le pupitre, l'ampoule de cuivre et les conducteurs relevés sur BDS).
- Scénarios de bot (`scripts/dev/bds_capture/scenarios/`), joués sur BDS 1.26.66.1 et sur mc-rs, comparés par
  `scripts/dev/compare_redstone_scenario.py` :
  - `redstone_1.json` : ligne de fil alimentée par un levier (puissances 15 à 1, lampe), répéteurs réglés,
    comparateur, torche sur un bloc alimenté, rangée de pistons, horloge d'observateurs. Mêmes suites d'états sur les
    deux serveurs.
  - `redstone_2.json` : 41 blocs entre un répéteur et une lampe (conducteurs), rangées de 12 et 13 blocs poussés,
    piston collant, torche cassée par un bloc poussé, entonnoirs qui vident un coffre dans un autre lu par un
    comparateur. Mêmes états partout, sauf le crafteur (sans comportement), les écarts de `/setblock` listés
    plus bas et la glace posée à 3 blocs d'une lampe allumée, fondue sur mc-rs aux deux passages et pas sur BDS
    (règle de PMMP, lumière voisine d'au moins 12 ; relevé avant le moteur d'éclairage, à rejouer).
  - Écarts trouvés et corrigés : horloge d'observateurs de 4 ticks (6 sur BDS) ; sable des âmes, boue et bloc de
    miel non conducteurs ; ampoule de cuivre inerte ; torche devant un bloc poussé cassée deux ticks trop tôt.
- Connexions (`bds-capture connections`, `scripts/dev/check_connections.py`) : clôture contre un mur, murs, vitres,
  barreaux, escaliers, feu et chorus ; 72 des 73 positions reçues des deux serveurs ont le même état (rejoué
  le 2026-12-04) ; la dernière est une plante de chorus sans appui, gardée par BDS après `/setblock` et cassée par
  mc-rs.
- TPS sous une horloge (`redstone_clocks.json` : 25 horloges d'observateurs qui alimentent chacune 15 fils et une
  lampe, 450 blocs qui changent) : 74 à 79 TPS serveur pendant les horloges, 70 à 74 avant, mesurés par
  `/api/health` de la webui. La redstone ne fait pas baisser les TPS ; le même calcul coûte 2,1 ms par tick de jeu
  (test ignoré `redstone_clock_cost`, en release).

Les dates des scénarios ne se comparent qu'à quelques ticks près : quand ils ont été joués, la boucle de mc-rs
tournait à 70 à 79 ticks serveur par seconde sur Windows, pour 100 attendus (cadence corrigée depuis, voir
`dev-docs/01-SERVER-CORE.md`), et BDS reçoit les commandes d'un scénario une par tick quand mc-rs les exécute toutes
à la fois. Les délais en ticks de jeu sont vérifiés par les tests unitaires.

Écarts de `/setblock` sans rapport avec la redstone, vus pendant les scénarios : le coffre posé sans état regarde
le sud sur mc-rs et le nord sur BDS ; `shulker_box` et `stone_block_slab`, acceptés par BDS, sont refusés par mc-rs ;
BDS ne calcule pas les branches d'un fil posé par `/setblock` avant le premier changement de sa puissance, mc-rs les
calcule tout de suite (comme à la pose par un joueur) ; `time set day` met l'heure à 0 sur mc-rs et à 1000 sur BDS
(d'où un capteur de lumière à 7, contre 10 sur BDS), corrigé sur la branche des commandes.

## Vérification

- Tests unitaires : `cargo test -p mc-rs-server block::` (89 tests, dont 25 pour la redstone, un ou plusieurs par famille, sur un monde plat
  en mémoire).
- Scénario de bout en bout : `scripts/dev/bds_capture` (`bds-capture blocks`) se connecte comme un client et joue
  porte, bouton, levier, blé (qui pousse sous `randomTickSpeed` 1000), sable, bloc de notes, gâteau et TNT ;
  `scripts/dev/check_block_scenario.py` vérifie les états et les sons reçus. Contre mc-rs : toutes les vérifications
  passent.
- Comparaison avec BDS 1.26.66.1 (même scénario, BDS lancé par l'outil sur une copie, monde plat) : mêmes états pour
  la porte posée (direction, charnière, moitiés), le bouton, le levier, le blé, le sable, la note (instrument et
  hauteur), le gâteau et la TNT. Écarts trouvés et corrigés : l'ouverture d'une porte n'est écrite que dans la moitié
  basse ; boutons et leviers jouent `button.click_on` / `button.click_off` avec le nouvel état (PMMP : `power.on` /
  `power.off`) ; le son de pose porte l'état par défaut du bloc de l'item, celui de la porte l'état de la moitié basse
  avant le clic. Sur le monde plat de BDS, la pose de la porte est refusée sans cause trouvée ; elle passe sur un
  monde normal, d'où viennent les états de la porte.

## Raccourcis et manques

Raccourcis marqués `shortcut:` dans le code :

- entités des blocs : collisions par bloc entier sur la colonne du centre, exposition à une explosion toujours à 1,
  zone d'explosion en sphère (`explosion.rs`), joueur arrivé après l'apparition qui ne voit pas l'entité
  (`entities.rs`) ;
- pas de refus de la pose quand une entité occupe la place (`block_use.rs`) ;
- une pile donnée en partie puis refusée tombe en entier (`block_use.rs`) ;
- terre labourée : pas de mémoire de la dernière eau trouvée (`ground.rs`) ;
- aura de feu qui n'allume pas la TNT (`fire.rs`) ;
- bloc de notes sans particule (paquet `BlockEvent` absent de mc-rs-proto) ;
- distributeur : l'armure est lancée au lieu d'être mise sur l'entité d'en face, la TNT part sans poussée, les
  projectiles autres que la flèche tombent comme des items (`dispenser.rs`) ;
- fil de déclenchement : les cisailles ne le désarment pas (`tripwire.rs`) ;
- forme du bloc au-dessus d'un mur réduite à sa face basse (`connections.rs`) ;
- varech : pas d'âge redonné au hasard quand le bloc du dessus est cassé (`plants.rs`).

Manques connus :

- oxydation aléatoire du cuivre, téléportation de l'œuf de dragon, piétinement de la terre labourée par les mobs ;
- redstone : le crafteur n'a pas de comportement (BDS pose `triggered_bit` quand il est alimenté) ; les coffres
  doubles ne sont pas appariés (un comparateur lit chaque moitié à part) ; le livre ne se reprend sur le pupitre
  qu'en le cassant ; pas de wagonnet à entonnoir ;
- instrument du bloc de notes lu dans les étiquettes de BDS : obsidienne, minerais et netherrack n'y sont pas
  « pierre », à comparer sur BDS.
