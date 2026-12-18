# 03 – Ce que le client vanilla accepte de recevoir

Un plugin ne peut montrer au joueur que ce que le client sait afficher. Ce document est la carte de ces
possibilités, établie à partir des schémas Mojang (`.reference/bedrock-protocol-docs`, 1.27.0-preview.22,
protocole 2272) et des serveurs qui le font déjà. Chaque ligne indique ce que mc-rs envoie aujourd'hui.

Deux voies seulement :

- le pack de ressources, téléchargé à la connexion : tout ce qui se dessine ou s'entend (textures, modèles,
  animations, sons, textes traduits, interfaces JSON UI, particules, définitions d'entités côté client) ;
- les paquets : tout ce qui se déclare (objets, blocs, entités, biomes, dimensions, recettes, commandes) et
  tout ce qui se montre en jeu (formulaires, titres, caméra, brouillard, sons).

Le pack de comportement n'est jamais envoyé au client : ce qu'il décrit (règles des blocs, IA, butin,
génération), c'est au serveur de l'appliquer. Sur mc-rs, c'est mc-rs ou ses plugins.

## Déclarations, envoyées avant ou avec StartGame

| Contenu | Paquet | Ce que le client en fait | mc-rs aujourd'hui |
|---|---|---|---|
| Objets | `ItemRegistry` | nom, identifiant numérique, composants (icône, nom affiché, pile, nourriture, usure, armure, outil…) pour un objet `component_based` | octets de BDS, figés |
| Blocs | StartGame, liste `Block Properties` | composants du bloc (géométrie, matériaux, collision, sélection, lumière), états et permutations | blocs vanilla data-driven seulement |
| Formes de blocs | `VoxelShapes` | table des formes de collision | octets de BDS, figés |
| Entités | `AvailableActorIdentifiers` | liste des identifiants d'entité, propriétés d'entité déclarées | NBT repris de PocketMine-MP, figé |
| Biomes | `BiomeDefinitionList` | couleurs (herbe, eau, feuillage), brouillard, précipitations, température | octets de BDS, figés |
| Dimensions | `DimensionData` | pour chaque identifiant de dimension : type, plage de hauteur, générateur, biome par défaut d'une dimension personnalisée, hauteur des nuages | non envoyé |
| Structures jigsaw | `JigsawStructureData` | structures du jeu | octets de BDS, figés |
| Recettes | `CraftingData` | recettes de tous les postes | construit par mc-rs |
| Inventaire créatif | `CreativeContent` | groupes et objets du créatif | construit par mc-rs |
| Commandes | `AvailableCommands` | syntaxe, complétion, énumérations | construit par mc-rs, commandes des plugins comprises |
| Garnitures d'armure | `TrimData` | motifs et matériaux | envoyé |
| Visée assistée | `CameraAimAssistPresets` | catégories et préréglages | octets de BDS, figés |
| Caméras | `CameraPresets` | préréglages de caméra | envoyé |

## En jeu

| Usage | Paquets | mc-rs aujourd'hui |
|---|---|---|
| Formulaires classiques | `ModalFormRequest`, `ModalFormResponse` | en place (Menu Forge, `/menu`) |
| Page de réglages du serveur | `ServerSettingsResponse` | absent |
| Interfaces data-driven (DDUI, 2026) | `ClientboundDataDrivenUIShowScreen`, `…CloseScreen`, `…Reload`, `ClientboundDataStore`, `ServerboundDataStore` | absent ; Allay les a déjà |
| Dialogue de PNJ | `NpcDialogue` | présent, à vérifier |
| Titres, barre d'action | `SetTitle` | en place |
| Tableau de scores | `SetDisplayObjective`, `SetScore`, `SetScoreboardIdentity` | présent (`/scoreboard`) |
| Barre de boss | `BossEvent` | en place pour les boss vanilla |
| Notifications | `ToastRequest` | absent |
| Éléments du HUD masqués | `SetHud` | présent (`/hud`) |
| Caméra scriptée | `CameraInstruction`, `CameraSpline`, `CameraShake` | présent (`/camera`, `/camerashake`) |
| Brouillard | `PlayerFog` | pile vide envoyée |
| Rendu de débogage (formes, textes) | `ClientboundDebugRenderer` | absent |
| Barre de repérage | `LocatorBar` | absent |
| Verrous de saisie | `UpdateClientInputLocks` | présent |
| Schéma de contrôle | `ClientboundControlSchemeSet` | absent |
| Animation d'entité | `AnimateEntity` | présent (`/playanimation`) |
| États d'entité personnalisés | `SyncActorProperty`, propriétés dans `SetActorData` | propriétés vanilla seulement |
| Sons | `PlaySound`, `StopSound`, `LevelSoundEvent`, `ClientboundUpdateSoundData` | en place pour les sons vanilla |
| Réglages graphiques | `GraphicsOverrideParameter` | absent |
| Changement de dimension | `ChangeDimension` | en place pour les trois dimensions vanilla |

« Présent » veut dire que mc-rs envoie le paquet quelque part, sans que son usage par un plugin ait été
regardé ; « à vérifier », que le paquet existe et que personne n'a regardé ce que mc-rs en fait. Le relevé complet passera par l'inventaire (`dev-docs/inventaire/`), où les paquets
ont déjà leur ligne.

## Limites du client

- Exécuter du code envoyé par le serveur. Les scripts d'un add-on tournent sur le serveur (BDS ou mc-rs),
  jamais chez le joueur.
- Changer ses shaders ou ses matériaux par un pack de serveur : à vérifier pour chaque fichier, une partie de
  ces dossiers est refusée hors des packs du jeu.
- Afficher un objet ou un bloc qui n'a pas été déclaré avant StartGame. Tout le contenu se fixe à la
  connexion : un plugin chargé pendant que des joueurs sont en jeu ne leur montrera ses objets qu'à leur
  reconnexion.
- Recevoir un pack de comportement.

## Points à mesurer sur BDS

Chaque ligne se tranche par une capture de BDS 1.26.70.3 avec un add-on de test (document 07) :

1. `ItemRegistry` avec un objet personnalisé : identifiant numérique choisi, composants envoyés.
2. Palette de blocs avec un bloc personnalisé : ordre, `blockNetworkIdsAreHashes`, `Block Properties`.
3. `AvailableActorIdentifiers` et `AddActor` avec une entité personnalisée.
4. `BiomeDefinitionList` avec un biome personnalisé.
5. `DimensionData` et `ChangeDimension` avec une dimension personnalisée de la Script API.
6. Paquets DDUI d'un `CustomForm`.
