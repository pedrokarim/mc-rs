# MC-RS : PocketMine-MP en Rust

## Vision

Le projet a deux étapes, dans cet ordre.

1. Un serveur complet, fidèle au serveur officiel. mc-rs doit se comporter comme BDS, la référence de
   Mojang : mêmes paquets, même génération du monde, mêmes règles de jeu. La fidélité se mesure contre BDS
   avec le banc de parité ([`38-PARITE-BDS.md`](38-PARITE-BDS.md)). PocketMine-MP est la référence de la
   logique serveur jusqu'au protocole 1001.
2. Une plateforme de plugins et de mods, le but réel du projet. Sur cette base fidèle, un plugin doit
   pouvoir :
   - ajouter du contenu que le client reçoit en se connectant, sans rien installer : objets, blocs,
     entités, textes, sons, textures ;
   - changer les interfaces (formulaires, menus, écrans, affichage en jeu) ;
   - changer la façon dont le jeu fonctionne (règles, comportements, nouvelles mécaniques).

   Les plugins sont refaits en WebAssembly : Lua est retiré depuis le 18/12/2026 (cadrage dans
   [`plugins/`](plugins/README.md)). Ce qui existe déjà pour cette étape : les packs envoyés par le serveur
   ([`16-RESOURCE-PACK-PIPELINE.md`](16-RESOURCE-PACK-PIPELINE.md)), les interfaces pilotées par le serveur ([`17-UI-LAYOUTS.md`](17-UI-LAYOUTS.md)) et Menu Forge
   ([`32-MENU-FORGE.md`](32-MENU-FORGE.md)).

La deuxième étape commence quand la première est solide : un contenu ajouté se construit sur un jeu de
base fidèle.

## Protocole cible

- **Protocol version** : 924
- **Minecraft Bedrock** : 1.26.x
- **RakNet protocol** : 11

## Architecture PocketMine-MP (source)

PocketMine-MP est organisé en ~15 sous-systèmes majeurs :

| # | Sous-système | Description | Doc détaillée |
|---|---|---|---|
| 1 | **Server Core** | Boucle principale (20 TPS), bootstrap, config | [01-SERVER-CORE.md](01-SERVER-CORE.md) |
| 2 | **Network / RakNet** | Couche réseau UDP, RakLib, sessions | [02-NETWORK-RAKNET.md](02-NETWORK-RAKNET.md) |
| 3 | **Protocol / Packets** | 542 packets MCPE, sérialisation binaire | [03-PROTOCOL-PACKETS.md](03-PROTOCOL-PACKETS.md) |
| 4 | **Login Flow** | Authentification, encryption, handshake | [04-LOGIN-FLOW.md](04-LOGIN-FLOW.md) |
| 5 | **World System** | Mondes, chunks, sub-chunks, LevelDB | [05-WORLD-SYSTEM.md](05-WORLD-SYSTEM.md) |
| 6 | **Block System** | Blocs, états, palettes, tiles | [06-BLOCK-SYSTEM.md](06-BLOCK-SYSTEM.md) |
| 7 | **Entity System** | Entités, Living, Human, Player | [07-ENTITY-SYSTEM.md](07-ENTITY-SYSTEM.md) |
| 8 | **Item System** | Items, durabilité, enchantements | [08-ITEM-SYSTEM.md](08-ITEM-SYSTEM.md) |
| 9 | **Inventory System** | Inventaires, transactions, crafting grid | [09-INVENTORY-SYSTEM.md](09-INVENTORY-SYSTEM.md) |
| 10 | **Event System** | Événements, priorités, annulation | [10-EVENT-SYSTEM.md](10-EVENT-SYSTEM.md) |
| 11 | **Plugin System** | Chargement, API, lifecycle | [11-PLUGIN-SYSTEM.md](11-PLUGIN-SYSTEM.md) |
| 12 | **Command System** | Commandes, permissions, dispatch | [12-COMMAND-SYSTEM.md](12-COMMAND-SYSTEM.md) |
| 13 | **Scheduler / Async** | Tasks synchrones, async pool, workers | [13-SCHEDULER-ASYNC.md](13-SCHEDULER-ASYNC.md) |
| 14 | **World Generation** | Générateurs, bruit, populators | [14-WORLD-GENERATION.md](14-WORLD-GENERATION.md) |
| 15 | **Crafting System** | Recettes shaped/shapeless, fourneau, potions | [15-CRAFTING-SYSTEM.md](15-CRAFTING-SYSTEM.md) |

## Plan de développement par phases

Voir [99-ROADMAP.md](99-ROADMAP.md) pour le plan de développement phase par phase.

## Structure Rust prévue (crates)

Voir [98-RUST-ARCHITECTURE.md](98-RUST-ARCHITECTURE.md) pour l'architecture Rust cible.

## Références

- PocketMine-MP source : `.reference/PocketMine-MP/`
- BedrockProtocol : `.reference/PocketMine-MP/vendor/pocketmine/bedrock-protocol/`
- RakLib : `.reference/PocketMine-MP/vendor/pocketmine/raklib/`
- BedrockData : `.reference/PocketMine-MP/vendor/pocketmine/bedrock-data/`
- NBT : `.reference/PocketMine-MP/vendor/pocketmine/nbt/`
