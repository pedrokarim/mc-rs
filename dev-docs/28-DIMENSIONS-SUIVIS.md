# Dimensions : écarts restants avec BDS

Ce qui manque pour que le Nether et l'End se comportent comme dans BDS 1.26.66.1, du plus visible au moins
visible. Chaque point dit ce qui a été mesuré et ce qui ne l'a pas été. Génération :
[`27-DIMENSIONS-GENERATION-SPEC.md`](27-DIMENSIONS-GENERATION-SPEC.md) ; architecture et séquences réseau :
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md).

## Génération du Nether

Mesure : 90 chunks autour de l'origine, graine 4817747595384169343, comparés bloc à bloc avec BDS
(`scripts/dev/dimension_blocks.py`). La zone ne contient que les biomes enfer et forêt carmin.

| Partie | Source | Identique à BDS |
|---|---|---|
| Relief (netherrack, lave, air) | `nether_terrain.rs`, relevé sur BDS | 98,04 % des classes |
| Bedrock du plancher et du plafond | `nether_terrain.rs` | 100 % |
| Biomes | `nether_biomes.rs` | 100 % des colonnes |
| Surfaces (nylium, sable des âmes…) | `nether_surface.rs` | 96,7 % du nylium carmin |
| Tous les blocs | | 88,49 % |

- [ ] Décoration : `nether_decorate.rs` vient encore de Nukkit (veines de gravier, de sable des âmes et de
  magma en trop, pas de veines de blackstone, champignons géants, vignes et glowstone placés ailleurs). La
  décoration de BDS est écrite dans le code : les packs vanilla n'ont de règles que pour les champignons et
  racines carmin et biscornus, les pousses et les fossiles. Relevé dans BDS 1.26.52.3 (Linux), fonction
  0x51650f0 (ELF), appelée par `NetherGenerator::postProcess` après les structures. Générateur : MT19937
  semé par `ChunkSeeds` du chunk ; `x` et `z` sont tirés de `nextInt(16)` à partir du coin du chunk, avec
  8 de plus pour les quatre premières étapes. Dans l'ordre :
  - 8 sources de lave coulante (0x4abe520), y = `nextInt(120)` + 4 ;
  - feu (0x4abc4c0), `nextInt(nextInt(10) + 1) + 1` fois, y = `nextInt(120)` + 4 ;
  - glowstone (0x52c9160), `nextInt(nextInt(10) + 1)` fois avec y = `nextInt(120)` + 4, puis 10 fois avec
    y = `nextInt(128)` ;
  - champignon brun puis rouge (0x4ab9020), chacun si `nextInt(2) == 0`, y = `nextInt(128)` ;
  - features nommées du registre (0xd3a0d80, posées par 0xd3d5ac0) : `nether_gold_ore_feature` 10 fois et
    `nether_quartz_ore_feature` 16 fois, y = `nextInt(108)` + 10 ;
  - 16 poches de lave enfermée (0x4abe520), y = `nextInt(108)` + 10 ;
  - `nether_magma_feature` 9 fois, y = `nextInt(14)` + 23 ;
  - `nether_gravel_underground_feature` 2 fois, puis `blackstone_feature` 2 fois, y = `nextInt(32)` + 5 ;
  - générateur resemé, puis la liste de features des biomes (méthode 0x1c0 du générateur, 0xc972420) ;
  - ensuite les débris antiques (y = `nextInt(16)` + 8, puis y = `nextInt(112)` + 8).

  Les paramètres des filons (taille, bloc remplacé) sont dans l'enregistrement des features (0x4e2bb50,
  trop gros pour Ghidra : lire le désassemblage). Toutes ces étapes débordent du chunk : un port fidèle
  demande au générateur de mc-rs le relief des chunks voisins, puis la décoration des chunks qui
  l'atteignent, coupée au chunk.
- [ ] Carvers du Nether (`nether_cave_carver`) : absents ; une partie de l'air de BDS (91,6 % retrouvé)
  vient de là.
- [ ] Plaques de `nether_wart_block` des forêts carmin : 3 %. La fréquence par défaut du bruit des variantes
  (0,0625) et la hauteur où il est lu (y = 0) sont supposées.
- [ ] Surfaces « capped » (vallée des âmes, deltas de basalte) et forêt biscornue : écrites d'après le code
  de BDS, jamais comparées (aucun de ces biomes dans la zone). Relever une zone qui les contient.
- [x] Forteresses : pièces de BDS (`NetherBridgePieces` de Java 1.12), placement, création, pose, coffres et
  générateurs de blazes, `/locate`. 99,23 % des cases de forteresse identiques à BDS (document 27).
- [ ] Forteresses, raccords des barrières au bord d'un chunk : le terrain au-delà du bord compte pour de l'air.
- [ ] Forteresses, matériau « plante » de `fillColumnDown` : approché par « non solide, ni air, ni liquide, ni
  feu ».
- [ ] Bastions, portails en ruine, fossiles : laissés à l'agent `structures`.

## Génération de l'End

Île centrale et piliers à 100 %, îles extérieures à 99,99 % (chorus à 92,9 % et 93,5 %).

- [ ] Plantes de chorus : 7 % des tiges et 6,5 % des fleurs diffèrent ; cause non trouvée.
- [ ] Cités de l'End et navires : absents.

## Combat du dragon

Vérifié par un bot contre mc-rs : arrivée, dix cristaux, dragon, mort du dragon (portail de sortie rallumé,
œuf, portail de l'End en (-29, 75, 91), 62 blocs changés), générique, retour. Formes et positions des blocs
comparées à la base de BDS après le même combat ; état sauvegardé dans `dragon_fight.json`. Soin du dragon
par les cristaux : test unitaire seulement. Explosion d'un cristal frappé : écrite, ni testée ni jouée par
le bot.

- [ ] Phases de vol du dragon : son IA appartient à l'agent `mobs`. La comparaison porte sur l'état du
  combat, pas sur la trajectoire.
- [ ] Dégâts des cristaux au dragon (10 points quand un cristal saute près de lui) : non branchés.
- [ ] Réapparition du dragon (quatre cristaux posés sur le portail) : absente.
- [ ] Œuf du dragon : il ne se téléporte pas au clic (`dragon_egg.rs` reste dormant).

## Portails

- [x] Portail du Nether : la liste `PortalRecords` de BDS (`world/portal_records.rs`) retrouve le portail
  d'arrivée à moins de 128 blocs sur chaque axe et y pose le joueur, dans la colonne la plus proche de la
  cible. Vérifié par un bot contre mc-rs (aller dans un nouveau portail, retour dans le portail de départ).
- [ ] Emplacement d'un portail neuf : BDS le pose à 14 à 16 blocs de la cible dans les essais relevés ;
  l'algorithme n'est pas reproduit (mc-rs le pose au sol le plus proche de la cible).
- [x] Portail de l'End : arrivée en (100, 50, 0), plateforme d'obsidienne 5 × 5 en y = 49, air sur trois
  blocs au-dessus, comme BDS.
- [x] Sortie de l'End : générique (ShowCredits) la première fois seulement, puis retour au point de
  réapparition, avec la suite de paquets de BDS (Respawn, ChangeDimension avec `respawn`, Respawn,
  MovePlayer, PlayerAction 14).
- [ ] Portails de l'End du combat : ils ne téléportent pas encore vers les îles extérieures.
  Relevé sur BDS (monde de référence, portail (-29, 75, 91), premier passage) : téléportation (MovePlayer
  mode 2) en (-281,5, 60, 912,5) ; le block entity `EndGateway` reçoit `ExitPortal` (-282, 59, 912) ; un
  portail de retour est posé en (-282, 68, 912) avec `ExitPortal` (-29, 56, 91), le bloc le plus haut de la
  colonne du portail de départ. À l'arrêt, BDS a enregistré `ExitPortal` (-281, 58, 913) pour le portail de
  départ (`EndGatewayBadPosChecked` : 1). La recherche de Java 1.12 (`findExitPortal`, chunk à 1 024 blocs
  dans la direction du portail, pierre de l'End la plus proche de l'origine) appliquée au relief de mc-rs
  donne (-273, 57, 912) : BDS cherche autrement, un seul relevé ne suffit pas à dire comment. Un bloc
  `end_gateway` ne se pose pas par commande dans BDS (« Syntax error ») ; le relevé part du monde où le
  dragon a été tué.
- [ ] Portail de l'End des forts : le remplissage du cadre par les yeux de l'ender et le voyage marchent,
  mais les forts n'ont pas encore leur salle du portail (pièces du fort, agent `structures`), et l'œil de
  l'ender lancé en l'air ne vole pas vers le fort.
- [ ] Changement de dimension : la suite de BDS est reproduite (ChangeDimension à la position des pieds,
  chunks, MovePlayer « reset », PlayerAction 14, ni StopSound ni PlayStatus) sauf l'`Event` de statistique
  et le `LevelEventGeneric` des joueurs endormis, que mc-rs n'envoie pas. BDS envoie le MovePlayer environ
  300 ms après ChangeDimension, quand les chunks autour du joueur sont prêts ; mc-rs l'envoie tout de suite
  après le premier lot de chunks.
- [ ] Mort et réapparition d'une dimension à l'autre (`connection/health.rs`) : en place, jamais comparées à
  BDS.
- [ ] Météo au changement de dimension : non comparée.

## Monde dans chaque dimension

Les mobs, les objets au sol, les orbes, les projectiles, les sons et les explosions vivent dans leur
dimension et ne sont montrés qu'aux joueurs de celle-ci.

- [ ] Apparition naturelle des mobs du Nether et de l'End : relève de l'agent `mobs`, non mesurée ici.
- [ ] Persistance des coffres (`chest_manager`) : les coffres se remplissent de nouveau au redémarrage.
