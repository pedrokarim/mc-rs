# 09 : inventaires, fenêtres et postes de travail

Ce document décrit l'inventaire du joueur dans mc-rs, les fenêtres qu'il ouvre (conteneurs et postes de travail),
ses demandes de pile (`ItemStackRequest`) et les blocs qui travaillent seuls. Pour le réseau, la référence est
l'`InventoryManager` de PMMP ; pour la logique des postes, PMMP puis dragonfly et Allay. Ce qu'aucun d'eux ne dit a
été relevé sur BDS 1.26.66.1 par le banc de parité (suite `postes`).

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/mc-rs-server/src/inventory.rs` | `PlayerInventory` : cases du joueur, fenêtre ouverte, coffre de l'Ender, graine d'enchantement |
| `crates/mc-rs-server/src/inventory_manager.rs` | port de l'`InventoryManager` de PMMP : numéros de fenêtre, cases réseau, identifiants de pile, demandes de pile et réponses |
| `crates/mc-rs-server/src/connection/inventory.rs` | paquets reçus (`ItemStackRequest`, `InventoryTransaction`, `ContainerClose`) |
| `crates/mc-rs-server/src/connection/windows.rs` | ouverture et fermeture d'une fenêtre, copie entre la fenêtre et le block entity, effets des postes sur le joueur |
| `crates/mc-rs-server/src/station/` | un module par poste et par bloc qui travaille seul, plus `chest.rs` et `shulker.rs` |
| `crates/mc-rs-server/src/block/container.rs` | inventaire des blocs conteneurs, comparateur, dépôt par un entonnoir ou un distributeur |
| `crates/mc-rs-server/src/block/families/ui.rs` | blocs qui ouvrent une fenêtre au clic, orientation à la pose |
| `crates/mc-rs-server/src/crafting.rs` | recettes de BDS (voir [15-CRAFTING-SYSTEM.md](15-CRAFTING-SYSTEM.md)) |

## Inventaire du joueur

`PlayerInventory` garde 36 cases (barre d'outils 0 à 8, inventaire 9 à 35), l'armure, la main secondaire, le
curseur, la grille 2×2, le coffre de l'Ender (27 cases, sauvegardé avec le joueur) et la graine des options
d'enchantement. Deux tableaux suivent la fenêtre ouverte : `window` pour un conteneur adossé à un bloc ou au coffre
de l'Ender, `station` pour les cases temporaires d'un poste. L'`InventoryManager` les désigne par `InvKey`
(`Main`, `Armor`, `Offhand`, `Cursor`, `Craft2x2`, `Window`, `Station`, `TradeInput`).

## Fenêtres

Le clic sur un bloc passe par `block::behavior` : le comportement du bloc rend un `UiRequest` (`Container`,
`EnderChest`, `Station`) que `Connection::open_block_window` transforme en `OpenWindow`. Une fenêtre a une origine
(`WindowSource`) :

- `Block` : block entity d'un conteneur (coffre simple ou double, coffre piégé, tonneau, boîte de Shulker, entonnoir,
  distributeur, dropper, fours, alambic, crafteur) ;
- `EnderChest` : les 27 cases du joueur ;
- `Station` : un poste aux cases temporaires (établi, enclume, table d'enchantement, meule, tailleur de pierre, métier
  à tisser, table de cartographie, table de forgeron, balise).

La numérotation des fenêtres, l'ouverture différée et les cases réseau suivent PMMP (`getNewWindowId`, `onCurrentWindowChange`,
`createComplexSlotMapping`) : si une fenêtre est déjà ouverte, le serveur la ferme et attend l'accusé du client avant
d'ouvrir la suivante (`pending_open`). Quand le client ferme une fenêtre, le serveur répond par un `ContainerClose`
de type `NONE` (-9), comme BDS ; PMMP y met le type de la fenêtre.

Les cases d'un poste ne sont pas celles d'un conteneur : le client les adresse dans la fenêtre UI (124) avec les
décalages de PMMP `UIInventorySlotOffset`, repris dans `Station::slot_map`.

| Poste | Cases UI | Conteneurs du client (`ContainerEnumName`) |
|---|---|---|
| Établi | 32 à 40 | `CraftingInput` (13) |
| Enclume | 1, 2 | `AnvilInput` (0), `AnvilMaterial` (1) |
| Tailleur de pierre | 3 | `StonecutterInput` (53) |
| Métier à tisser | 9, 10, 11 | `LoomInput` (41), `LoomDye` (42), `LoomMaterial` (43) |
| Table de cartographie | 12, 13 | `CartographyInput` (55), `CartographyAdditional` (56) |
| Table d'enchantement | 14, 15 | `EnchantingInput` (22), `EnchantingMaterial` (23) |
| Meule | 16, 17 | `GrindstoneInput` (50), `GrindstoneAdditional` (51) |
| Balise | 27 | `BeaconPayment` (8) |
| Table de forgeron | 51, 52, 53 | `SmithingTableInput` (3), `SmithingTableMaterial` (4), `SmithingTableTemplate` (61) |

L'objet fabriqué attend dans la case 50 (`CreatedOutput`, 60) jusqu'à ce que le client le prenne dans la même demande.

À la fermeture (`finish_closed_windows`), les cases d'un poste reviennent au joueur ; ce qui ne tient pas dans son
inventaire tombe devant lui (1,3 bloc au-dessus des pieds, dans la direction du regard). La fenêtre se ferme aussi quand
le joueur meurt, change de dimension ou se déconnecte, et quand son bloc disparaît.

### Fenêtre adossée à un bloc

À l'ouverture, les cases du block entity sont copiées dans `PlayerInventory::window`. Ensuite :

- ce que le joueur change par ses demandes de pile part dans `pending_window_writes` et est recopié dans le block
  entity juste après la demande (`write_window_slots`) ;
- ce qui change côté bloc (entonnoir, four, autre joueur) est recopié chez le joueur à chaque tick de jeu
  (`tick_window`, `mirror_window_slot`) ;
- les valeurs de progression (four, alambic) partent en `ContainerSetData` seulement quand elles changent.

Prendre le résultat d'un four rend l'expérience accumulée (`StoredXPInt`) en orbes.

Le nombre de joueurs qui regardent un conteneur est compté dans son block entity (`container::change_viewers`).
Le premier qui ouvre et le dernier qui ferme déclenchent l'animation (`chest::animate`) : un `BlockEvent` de type 1,
puis le son `chest.open` ou `chest.closed` au centre du bloc, avec l'état du bloc en donnée, comme BDS. Le tonneau
change aussi d'état (`open_bit`) ; le coffre de l'Ender et la boîte de Shulker ont leurs propres sons.

### Coffres doubles

Deux coffres de même type posés côte à côte s'apparient à la pose (PMMP `Chest::onPostPlace` : même orientation,
voisin libre). La paire est écrite dans `pairx` et `pairz` des deux block entities. La fenêtre a 54 cases, celles du
premier coffre d'abord. Le comparateur lit les deux moitiés ; casser l'une libère l'autre.

### Boîtes de Shulker

Quand la boîte est cassée, même par une explosion, son contenu part dans l'objet (`Items` de sa NBT) ; il revient
dans le block entity à la pose (`shulker::copy_from_item`). Une boîte de Shulker ne peut pas entrer dans une autre
(`check_window_accepts`), ni par la fenêtre ni par un entonnoir.

## Demandes de pile

`InventoryManager::process_item_stack_request` applique les actions d'une demande à une copie de l'inventaire :
une action refusée annule toute la demande (réponse d'erreur, inventaire remis dans son état d'avant). Acceptée, la
demande reçoit de nouveaux identifiants de pile pour chaque case touchée et une réponse qui les liste, avec le nombre
d'objets, le nom personnalisé et la correction d'usure (`DurabilityCorrection`).

Actions reconnues : `Take`, `Place`, `Swap`, `Drop`, `Destroy`, `Consume`, `Create`, `CraftCreative`,
`CraftRecipe`, `CraftRecipeAuto`, `CraftRecipeOptional`, `CraftGrindstone`, `CraftLoom`, `BeaconPayment`,
`CraftResultsDeprecated`, `MineBlock`. Les recettes de poste passent par `station::craft`, qui rend l'objet créé, les
cases à vider et les effets à appliquer une fois la demande acceptée (`station::Effects`) : niveaux dépensés,
nouvelle graine d'enchantement, enclume usée, effets de la balise, orbes de la meule.

Cases refusées par `check_window_accepts` : une boîte de Shulker dans une boîte de Shulker, une case désactivée du
crafteur.

## Postes

| Poste | Module | Référence | Ce qui est fait |
|---|---|---|---|
| Table d'enchantement | `station/enchanting.rs` | PMMP `EnchantingHelper` | trois options tirées de la graine du joueur et des bibliothèques (jusqu'à 15, bloc d'air entre la table et la bibliothèque), lapis (rang de l'option + 1) et niveaux dépensés, graine renouvelée |
| Enclume | `station/anvil.rs` | dragonfly | réparation par matériau, fusion de deux objets ou d'un livre, renommage, coût cumulé (`RepairCost`), refus à 40 niveaux et plus en survie, 12 % de chances de s'abîmer (ébréchée, endommagée, cassée) |
| Meule | `station/grindstone.rs` | dragonfly | enchantements retirés sauf malédictions, fusion de deux objets identiques (+5 % de durabilité), livre enchanté rendu en livre, orbes d'expérience |
| Tailleur de pierre | `station/stonecutter.rs` | recettes de BDS | recette désignée par le client, plusieurs fabrications à la fois |
| Métier à tisser | `station/loom.rs` | dragonfly | motif et couleur ajoutés à la bannière, motifs qui exigent leur objet |
| Table de forgeron | `station/smithing.rs` | recettes de BDS | amélioration en netherite, ornements d'armure (`Trim`) |
| Table de cartographie | `station/cartography.rs` | recettes de BDS | carte vide, carte de localisation, renommage |
| Balise | `station/beacon.rs` | PMMP, dragonfly | pyramide de un à quatre étages, paiement, effets primaire et secondaire, impulsion toutes les 80 ticks |
| Établi | `inventory_manager.rs` | PMMP | recettes 3×3 de BDS |

Effets sur le monde : `LevelEvent` 1021 (enclume utilisée) ou 1020 (enclume cassée) aux coordonnées entières du bloc,
comme BDS. La table d'enchantement envoie une liste d'options vide juste avant d'ouvrir sa fenêtre, puis une liste à
chaque changement de l'objet posé, vide quand il n'y en a pas (objet retiré, déjà enchanté). Chaque option porte le
masque d'emplacement de l'objet (valeurs de PMMP `ItemFlags`, 1024 pour une pioche) et range ses enchantements dans la
liste de leur type d'activation (armure, objet tenu, autre), comme BDS ; PMMP met tout dans la première liste avec le
masque 0.

## Blocs qui travaillent seuls

`station::tick` fait avancer, dans les chunks chargés autour des joueurs, les blocs dont l'état vit dans leur block
entity :

- les trois fours (`furnace.rs`) : combustible, cuisson deux fois plus rapide au haut fourneau et au fumoir,
  expérience gardée jusqu'à ce que le résultat soit pris, bloc allumé pendant qu'il brûle et crépitement de temps en
  temps (une chance sur 62,5 par tick, comme dragonfly) ;
- alambic (`brewing.rs`) : poudre de blaze, 400 ticks par infusion, recettes de potions de BDS ;
- feu de camp et feu de camp des âmes (`campfire.rs`) : quatre emplacements posés au clic, 600 ticks de cuisson,
  objets cuits lâchés au-dessus du feu ;
- balise (`beacon.rs`) : niveau de la pyramide recalculé et effets donnés aux joueurs à portée toutes les 80 ticks ;
- crafteur (`crafter.rs`) : fabrication sur front montant du signal de redstone, objet éjecté devant lui, cases
  désactivées par le joueur (`PlayerToggleCrafterSlotRequest`, sans son : BDS laisse le client le jouer), niveau de
  comparateur égal au nombre de cases occupées.

## Sauvegarde des block entities

Les champs propres aux postes s'ajoutent à la NBT commune (`id`, `x`, `y`, `z`, `isMovable`, `Items`, `CustomName`)
dans `station::write_nbt` et sont relus par `station::read_nbt`. Les mêmes champs partent dans `BlockActorData`.

| Bloc | Champs | Source des types |
|---|---|---|
| Fours | `BurnTime`, `CookTime`, `BurnDuration`, `StoredXPInt` (Short) | BDS, dragonfly |
| Alambic | `CookTime`, `FuelAmount`, `FuelTotal` (Short) | PMMP |
| Feu de camp | `Item1` à `Item4`, `ItemTime1` à `ItemTime4` | PMMP |
| Balise | `primary`, `secondary` (Int) | PMMP |
| Coffre | `pairx`, `pairz` (Int) | PMMP |
| Boîte de Shulker | `facing` (Byte) | PMMP |
| Crafteur | `crafting_ticks_remaining` (Int), `disabled_slots` (Short) | BDS (`postes/crafteur-case`) |

## Butin enchanté

`enchanting::enchant_with_levels` reprend le tirage de la table pour un nombre de niveaux donné ;
`enchanting::enchant_randomly` choisit un enchantement applicable au hasard. Les fonctions de butin
`enchant_with_levels` et `enchant_randomly` des tables de BDS les appliquent aux coffres des structures générées
(forteresse du Nether, puis `worldgen::structures::place::fill_loot` pour les donjons, épaves, igloos et les autres
structures de l'overworld), et les trésors de pêche (arc, canne, livre) sont enchantés à 30 niveaux avec les enchantements de trésor,
comme la table `fishing/treasure.json` de BDS.

## Vérification

Les tests unitaires de `station/`, `inventory_manager.rs`, `block/container.rs` et `connection/windows.rs` couvrent
chaque poste (la table d'enchantement contre 196 tirages exportés de PMMP par
`scripts/pmmp/export_enchanting_options.php`), les coffres doubles, les boîtes de Shulker, les blocs qui travaillent
seuls et la relecture de leur NBT.

La suite `postes` du banc de parité (`scripts/dev/bds_capture/harnesses/08-postes.json`, voir
[38-PARITE-BDS.md](38-PARITE-BDS.md)) ouvre chaque poste avec un bot, y fait une opération et compare les paquets
reçus à ceux de BDS 1.26.66.1. Tous les harnais passent sauf celui de la meule (voir plus bas) : ouverture et fermeture du coffre, du crafteur, du
tonneau, du coffre de l'Ender et de la boîte de Shulker, dépôt dans le coffre, case désactivée du crafteur, renommage
à l'enclume, enchantement, tailleur de pierre, métier à tisser, table de forgeron, four et balise. Les valeurs tirées au hasard (noms et coûts des options
d'enchantement, heure des impulsions de la balise) ne sont pas comparées.

## Reste à faire

- Meule : BDS refuse toutes les demandes du bot (statut 9, `InvalidCraftResult`), avec l'identifiant de recette 0
  comme avec celui de la recette multiple de réparation, quel que soit le coût annoncé. Relever celle du vrai client
  avant de comparer.
- Table de cartographie : les recettes multiples (copier, agrandir, verrouiller une carte) sont refusées tant que mc-rs n'a pas de cartes
  remplies (`shortcut:` dans `station/cartography.rs`).
- Options d'enchantement : masque d'emplacement de l'arbalète, du bouclier, de la masse, de la lance, du livre et
  des autres objets sans valeur dans PMMP, et type d'activation des enchantements récents, à relever sur BDS
  (`shortcut:` dans `station/enchanting.rs`).
- Balise : BDS n'envoie pas de `BlockActorData` au joueur qui paie, mc-rs l'envoie à ceux qui voient le bloc, comme
  PMMP.
- Après chaque demande de pile, mc-rs renvoie les cases touchées en `InventorySlot` (synchronisation ajoutée contre
  une désynchronisation du client) ; BDS et PMMP s'en tiennent à la réponse.
- `InventoryContent` : BDS met 0 dans le conteneur de `FullContainerName`, mc-rs le numéro de la dernière fenêtre,
  comme PMMP.
