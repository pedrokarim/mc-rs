# 07 – Travail à faire, dans l'ordre

Rien ne commence avant la fin des chantiers de parité en cours. Les décisions marquées « Karim » se
prennent avant la phase concernée.

## À décider

1. Langage des plugins (document 02) : JavaScript sur QuickJS recommandé. Karim.
2. Sort de Lua : retiré quand JavaScript couvre ses fonctions, ou gardé pendant une transition. Karim.
3. Sauvegarde des blocs : par nom et états comme BDS, ou identifiants hachés (document 04), après la mesure 2
   ci-dessous.
4. Pack unique fusionné ou un pack par plugin (document 06).

## À vérifier sur BDS 1.26.70.3

Un add-on de test gardé dans le dépôt (`benchmarks/` ou `scripts/dev/bds_capture/`),
avec un objet, un bloc, une entité, un biome, une recette, une table de butin, une dimension et un
formulaire DDUI. BDS le charge, `bds-capture` relève :

1. `ItemRegistry` : identifiant numérique de l'objet, composants envoyés.
2. Palette avec le bloc ajouté : ordre, valeur de `blockNetworkIdsAreHashes`, entrée de `Block Properties`,
   et sous-chunk tel que BDS l'écrit sur disque.
3. `AvailableActorIdentifiers`, `AddActor` de l'entité.
4. `BiomeDefinitionList` avec le biome.
5. `DimensionData`, `ChangeDimension` vers la dimension de script.
6. `CraftingData` avec la recette, `CreativeContent` avec l'objet et le bloc.
7. Paquets DDUI d'un `CustomForm`, de son ouverture à sa fermeture, avec une valeur changée entre les deux.
8. Ordre des événements de la Script API autour d'une casse de bloc, d'un coup, d'une connexion.

## À réparer dans mc-rs

1. Encodeurs pour les paquets figés : `ItemRegistry`, `BiomeDefinitionList`, `AvailableActorIdentifiers`,
   `VoxelShapes`, `JigsawStructureData`, `CameraAimAssistPresets`. Sans plugin, chacun doit rendre les octets
   de BDS (test de non-régression octet pour octet).
2. Sauvegarde des objets par nom (`SavedItemStackData`), avec migration des sauvegardes de joueurs.
3. Sauvegarde des blocs selon la décision 3, avec migration des mondes.
4. Envoi de `DimensionData`.
5. Fiche [`11-PLUGIN-SYSTEM.md`](../11-PLUGIN-SYSTEM.md) : la partie « Équivalent Rust » renvoie à ce dossier.

## À préparer

1. Registres communs : objets, blocs, entités, biomes, générateurs, recettes, butin, commandes, composants. Le
   jeu de base s'y enregistre lui-même (principe 3 du [README](README.md)).
2. Moteur de plugins : chargement, manifeste, dépendances, limites de mémoire et de temps, journal des
   erreurs, rechargement des scripts.
3. Constructeur de pack (document 06), à partir de celui de dragonfly.
4. Lecteur d'add-ons : les lecteurs actuels du pack vanilla (génération, butin, échanges) généralisés à tout
   pack de comportement chargé.
5. Fichiers de types TypeScript pour le module propre à mc-rs.
6. Documentation publique pour les auteurs de plugins, sur le site (`scripts/docs-site/`), en anglais et en
   français.

## Phases

| Phase | Contenu | Fin de phase |
|---|---|---|
| P0 | ce cadrage, décisions 1 à 4 | décisions prises |
| P1 | mesures sur BDS, encodeurs, sauvegardes par nom, `DimensionData` | banc inchangé sans plugin, mondes et joueurs migrés |
| P2 | moteur de plugins et langage choisi, événements de la Script API les plus utilisés, données gardées par les plugins | les trois plugins d'exemple réécrits et fonctionnels |
| P3 | objets et blocs ajoutés, pack construit par le serveur, composants personnalisés | l'objet et le bloc de l'add-on de test se comportent comme sur BDS |
| P4 | entités ajoutées, IA lue depuis le JSON | l'entité de test apparaît, bouge et meurt comme sur BDS |
| P5 | biomes, décor, générateurs, dimensions et mondes | la dimension de test et un générateur de plugin servis au client |
| P6 | interfaces : DDUI, JSON UI des plugins, Menu Forge branché sur l'API | le formulaire de test identique à BDS |
| P7 | remplacement des systèmes vanilla (document 05), réseau | un mode de jeu complet écrit en plugin |
| P8 | chargement d'add-ons publiés, rapport de ce qui n'est pas compris | une liste d'add-ons publics qui se chargent, mesurés |

Chaque phase a sa propre fiche dans ce dossier quand elle commence, avec le même découpage que les chantiers
de parité : familles, mesure, écarts connus.
