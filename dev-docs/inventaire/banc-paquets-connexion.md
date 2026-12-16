# Suites du chantier « Paquets et séquence de connexion » au banc de parité : résultats

Rapport des suites `connexion` et `paquets-du-client`, lancées ensemble par
`bds-capture parity -only connexion,paquets-du-client`.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**23 harnais, 16 réussis, 7 échoués.**

### Suite `connexion`

Séquence de connexion et paquets de départ, monde neuf en survie. Fichier : `harnesses/01-connexion.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `paquets-de-connexion` | réseau | **échoué** | Connexion : la séquence est celle de BDS jusqu'à l'entrée en jeu, sauf trois écarts. L'inventaire part en paires vidage puis contenu (forme de l'inventaire, chantier à part) ; mc-rs n'envoie pas UnlockedRecipes, faute de déblocage des recettes par joueur ; il renvoie les attributs des mobs qu'il montre au joueur (UpdateAttributes après chaque AddActor), que BDS n'envoie pas pour les mobs vus à l'arrivée. ordre des paquets (40 types suivis) : en trop chez mc-rs : InventoryContent (après InventoryContent) (7 écarts) |
| `startgame` | réseau | **échoué** | Inventaire : BDS annonce un inventaire tenu par le serveur (ServerAuthoritativeInventory), mc-rs pas encore (forme de l'inventaire, chantier à part). StartGame : [0].ServerAuthoritativeInventory : BDS = true, mc-rs = false |
| `item-registry` | réseau | réussi |  |
| `creative-content` | objets | réussi |  |
| `crafting-data` | objets | réussi |  |
| `biome-definitions` | génération | réussi |  |
| `commandes-disponibles` | commandes | **échoué** | Choix assumé : mc-rs annonce les 82 commandes de BDS et 18 autres, de serveur (héritées de PMMP : ban, ban-ip, banlist, pardon, pardon-ip, defaultgamemode, seed, status, timings, version, plugins, gc, dumpmemory) ou propres à mc-rs (ability, boss, dimension, menu, mf). AvailableCommands, commandes : 82 valeur(s) chez BDS, 101 chez mc-rs (20 écarts) |
| `attributs-initiaux` | réseau | réussi |  |
| `capacites` | réseau | réussi |  |
| `liste-des-joueurs` | réseau | réussi |  |
| `inventaire-initial` | réseau | **échoué** | Inventaire : mc-rs suit PMMP (InventoryManager) : chaque fenêtre vidée puis renvoyée, conteneur nommé d'après lastInventoryNetworkId (1), interface 124 par InventorySlot, armure de 4 emplacements. BDS envoie un InventoryContent par fenêtre (conteneur 0), l'interface entière (57) et 5 emplacements d'armure. Forme de l'inventaire, chantier à part. InventoryContent : (liste) : 4 élément(s) chez BDS, 6 chez mc-rs (19 écarts) |
| `metadonnees-joueur` | entités | réussi |  |
| `reglages-initiaux` | réseau | réussi |  |

### Suite `paquets-du-client`

Paquets que le client envoie hors des gestes que le banc joue déjà (emote, enclume, réglages, choix de bloc ou d'entité, capacités, commande de réglage, permissions) et couleur donnée aux joueurs qui entrent : ce que le serveur répond. Fichier : `harnesses/85-paquets-du-client.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `emote` | réseau | réussi |  |
| `enclume` | réseau | réussi |  |
| `reglages-du-serveur` | réseau | réussi |  |
| `choix-de-bloc-creatif` | réseau | **échoué** | Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS. GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs (9 écarts) |
| `choix-de-bloc-survie` | réseau | **échoué** | Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS. GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs (9 écarts) |
| `choix-d-entite-creatif` | réseau | **échoué** | Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS. GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs (8 écarts) |
| `capacite-demandee` | réseau | réussi |  |
| `commande-de-reglage` | réseau | réussi |  |
| `permissions-demandees` | réseau | réussi |  |
| `couleurs-des-joueurs` | réseau | réussi |  |

### Détail des écarts

#### `connexion/paquets-de-connexion`

Ordre des paquets de mise en place envoyés de la connexion au spawn, sans chunks ni entités, ni les paquets périodiques (SyncWorldClocks, CurrentStructureFeature) dont la place dépend de l'instant de la connexion.

Écart connu : Connexion : la séquence est celle de BDS jusqu'à l'entrée en jeu, sauf trois écarts. L'inventaire part en paires vidage puis contenu (forme de l'inventaire, chantier à part) ; mc-rs n'envoie pas UnlockedRecipes, faute de déblocage des recettes par joueur ; il renvoie les attributs des mobs qu'il montre au joueur (UpdateAttributes après chaque AddActor), que BDS n'envoie pas pour les mobs vus à l'arrivée.

```text
ordre des paquets (40 types suivis) : en trop chez mc-rs : InventoryContent (après InventoryContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : InventoryContent (après InventoryContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : absent de mc-rs : UnlockedRecipes (après PlayStatus)
```

#### `connexion/startgame`

Champs de StartGame, hors identifiants, graine d’enchantement, heure, position de départ (BDS attend que le client trouve le sol, y = 32 769) et indices de blocs séquentiels de mc-rs.

Écart connu : Inventaire : BDS annonce un inventaire tenu par le serveur (ServerAuthoritativeInventory), mc-rs pas encore (forme de l'inventaire, chantier à part).

```text
StartGame : [0].ServerAuthoritativeInventory : BDS = true, mc-rs = false
```

#### `connexion/commandes-disponibles`

Noms des commandes annoncées au client (AvailableCommands), pour un opérateur.

Écart connu : Choix assumé : mc-rs annonce les 82 commandes de BDS et 18 autres, de serveur (héritées de PMMP : ban, ban-ip, banlist, pardon, pardon-ip, defaultgamemode, seed, status, timings, version, plugins, gc, dumpmemory) ou propres à mc-rs (ability, boss, dimension, menu, mf).

```text
AvailableCommands, commandes : 82 valeur(s) chez BDS, 101 chez mc-rs
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ability"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ban"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ban-ip"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"banlist"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"boss"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"defaultgamemode"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"dimension"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"dumpmemory"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"gc"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"genbench"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"menu"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"mf"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"pardon"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"pardon-ip"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"plugins"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"seed"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"status"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"timings"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"version"}
```

#### `connexion/inventaire-initial`

Contenu des fenêtres envoyé à la connexion.

Écart connu : Inventaire : mc-rs suit PMMP (InventoryManager) : chaque fenêtre vidée puis renvoyée, conteneur nommé d'après lastInventoryNetworkId (1), interface 124 par InventorySlot, armure de 4 emplacements. BDS envoie un InventoryContent par fenêtre (conteneur 0), l'interface entière (57) et 5 emplacements d'armure. Forme de l'inventaire, chantier à part.

```text
InventoryContent : (liste) : 4 élément(s) chez BDS, 6 chez mc-rs
InventoryContent : [0].Container.ContainerID : BDS = 0, mc-rs = 1
InventoryContent : [0].Content : 57 élément(s) chez BDS, 36 chez mc-rs
InventoryContent : [0].Content[36] : seulement chez BDS : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [0].Content[37] : seulement chez BDS : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [0].Content[38] : seulement chez BDS : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [0].WindowID : BDS = 124, mc-rs = 0
InventoryContent : [1].Container.ContainerID : BDS = 0, mc-rs = 1
InventoryContent : [2].Container.ContainerID : BDS = 0, mc-rs = 1
InventoryContent : [2].Content : 5 élément(s) chez BDS, 4 chez mc-rs
InventoryContent : [2].Content[4] : seulement chez BDS : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [3].Container.ContainerID : BDS = 0, mc-rs = 1
InventoryContent : [3].Content : 1 élément(s) chez BDS, 4 chez mc-rs
InventoryContent : [3].Content[1] : seulement chez mc-rs : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [3].Content[2] : seulement chez mc-rs : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [3].Content[3] : seulement chez mc-rs : {"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue":0,"NetworkID":0},"NBTData":{"compound":{}}},"StackNetworkID":0}
InventoryContent : [3].WindowID : BDS = 119, mc-rs = 120
InventoryContent : [4] : seulement chez mc-rs : {"Container":{"ContainerID":1,"DynamicContainerID":{"set":false,"val":0}},"Content":[{"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue… (477 car.)
InventoryContent : [5] : seulement chez mc-rs : {"Container":{"ContainerID":1,"DynamicContainerID":{"set":false,"val":0}},"Content":[{"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":0,"ItemType":{"MetadataValue… (477 car.)
```

#### `paquets-du-client/choix-de-bloc-creatif`

En créatif, barre vide : le joueur choisit le bloc de pierre sous lui (BlockPickRequest, case 0 de la barre).

Écart connu : Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS.

```text
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Container.ContainerID : BDS = 0, mc-rs = 1
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.BlockRuntimeID : BDS = "minecraft:stone", mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.Count : BDS = 1, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.ItemType.NetworkID : BDS = 1, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].StackNetworkID : BDS = "$stack", mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].InventoryContent : absent chez BDS, mc-rs = {"Container":{"ContainerID":1,"DynamicContainerID":{"set":false,"val":0}},"Content":[{"Stack":{"BlockRuntimeID":"minecraft:stone","BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":1,"ItemType"… (6833 car.)
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].PlayerHotBar : absent chez mc-rs, BDS = {"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [3] : seulement chez mc-rs : {"PlayerHotBar":{"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}}
```

#### `paquets-du-client/choix-de-bloc-survie`

En survie, pierre dans la case 9 de l'inventaire, case 0 de la barre vide : le joueur choisit le bloc de pierre sous lui.

Écart connu : Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS.

```text
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Container.ContainerID : BDS = 0, mc-rs = 1
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.BlockRuntimeID : BDS = "minecraft:stone", mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.Count : BDS = 5, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.ItemType.NetworkID : BDS = 1, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].StackNetworkID : BDS = "$stack", mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].InventoryContent : absent chez BDS, mc-rs = {"Container":{"ContainerID":1,"DynamicContainerID":{"set":false,"val":0}},"Content":[{"Stack":{"BlockRuntimeID":"minecraft:stone","BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":5,"ItemType"… (6833 car.)
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].PlayerHotBar : absent chez mc-rs, BDS = {"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [3] : seulement chez mc-rs : {"PlayerHotBar":{"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}}
```

#### `paquets-du-client/choix-d-entite-creatif`

En créatif, barre vide, une vache invoquée à côté du joueur : il la choisit (ActorPickRequest, case 0 de la barre).

Écart connu : Inventaire : BDS renvoie l'inventaire principal en un seul InventoryContent (conteneur 0), mc-rs en vide puis le remplit (deux InventoryContent, conteneur 1), comme à chaque resynchronisation (forme de l'inventaire, chantier à part). L'objet choisi, sa case et la case sélectionnée (PlayerHotBar) sont ceux de BDS.

```text
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : (liste) : 3 élément(s) chez BDS, 4 chez mc-rs
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Container.ContainerID : BDS = 0, mc-rs = 1
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.Count : BDS = 1, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].Stack.ItemType.NetworkID : BDS = 440, mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [1].InventoryContent.Content[0].StackNetworkID : BDS = "$stack", mc-rs = 0
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].InventoryContent : absent chez BDS, mc-rs = {"Container":{"ContainerID":1,"DynamicContainerID":{"set":false,"val":0}},"Content":[{"Stack":{"BlockRuntimeID":0,"BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":1,"ItemType":{"MetadataValue… (6819 car.)
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [2].PlayerHotBar : absent chez mc-rs, BDS = {"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}
GUIDataPickItem, PlayerHotBar, InventorySlot, InventoryContent, MobEquipment : [3] : seulement chez mc-rs : {"PlayerHotBar":{"SelectHotBarSlot":true,"SelectedHotBarSlot":0,"WindowID":0}}
```

<!-- parity:fin -->
