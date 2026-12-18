# 07 – Travail à faire, dans l'ordre

Rien ne commence avant la fin des chantiers de parité en cours. Les décisions marquées « Karim » se
prennent avant la phase concernée.

## Décisions

Prises le 18/12/2026 par Karim :

1. Langage des plugins : WASM, écrit d'abord en Rust (documents 02 et 08). Un deuxième langage beaucoup plus
   tard.
2. Lua retiré complètement, sans attendre la fin des chantiers de parité (voir « Retrait de Lua »).

À prendre :

3. Sauvegarde des blocs : par nom et états comme BDS, ou identifiants hachés (document 04), après la mesure 2
   ci-dessous.
4. Pack unique fusionné ou un pack par plugin (document 06).

## Retrait de Lua

Chantier court, indépendant du reste, confié à un onglet libre :

1. Retirer `plugin.rs`, `plugin_events.rs`, leurs appels dans `main.rs` et `commands/mod.rs`, et la dépendance
   `mlua` (`Cargo.toml` du workspace et de `mc-rs-server`).
2. Retirer `plugins/example-lua`, `plugins/event-guard`, `plugins/test-zones` et `plugins/README.md` ; garder
   le dossier `plugins/` vide avec une ligne qui renvoie à ce dossier de cadrage.
3. Retirer Lua de `README.md`, `README.fr.md`, `AGENTS.md`, `dev-docs/00-PROJECT-OVERVIEW.md`,
   `98-RUST-ARCHITECTURE.md`, `99-ROADMAP.md`, du site (`scripts/docs-site/content/{en,fr}/` et `i18n/`, puis
   reconstruction de `docs/`) et des scripts de release (`scripts/release/`). La page « Plugins » du site dit
   que le système est refait en WASM.
4. Noter le retrait dans le journal de la prochaine version ([`43-VERSIONS.md`](../43-VERSIONS.md)) :
   changement cassant pour qui avait des plugins Lua.
5. `cargo fmt`, `clippy`, build et tests ; le banc n'en dépend pas.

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

## À mesurer

Le banc micro du document 02 (appels à travers la frontière, bruit d'un chunk, lecture de blocs un par un
ou groupée), avant d'écrire le WIT.

## À préparer

1. Registres communs : objets, blocs, entités, biomes, générateurs, recettes, butin, commandes, composants. Le
   jeu de base s'y enregistre lui-même (principe 3 du [README](README.md)).
2. Moteur WASM selon [`08-WASM.md`](08-WASM.md) : wasmtime, paquet WIT `mc-rs:plugin` 0.1, manifeste,
   dépendances, capacités, limites de mémoire et d'échéance, cache de compilation, rechargement.
3. Constructeur de pack (document 06), à partir de celui de dragonfly.
4. Lecteur d'add-ons : les lecteurs actuels du pack vanilla (génération, butin, échanges) généralisés à tout
   pack de comportement chargé.
5. Kit de l'auteur : crate `mc-rs-plugin-sdk`, modèle de plugin, hôte de test (document 08).
6. Documentation publique pour les auteurs de plugins, sur le site (`scripts/docs-site/`), en anglais et en
   français.

## Phases

| Phase | Contenu | Fin de phase |
|---|---|---|
| P0 | ce cadrage, décisions 3 et 4, banc micro WASM | décisions prises, ordres de grandeur connus |
| P1 | mesures sur BDS, encodeurs, sauvegardes par nom, `DimensionData` | banc inchangé sans plugin, mondes et joueurs migrés |
| P2 | moteur WASM, WIT 0.1, kit Rust, événements les plus utilisés, données gardées par les plugins | les trois anciens exemples Lua réécrits en Rust et fonctionnels |
| P3 | objets et blocs ajoutés, pack construit par le serveur, composants personnalisés | l'objet et le bloc de l'add-on de test se comportent comme sur BDS |
| P4 | entités ajoutées, IA lue depuis le JSON | l'entité de test apparaît, bouge et meurt comme sur BDS |
| P5 | biomes, décor, générateurs, dimensions et mondes | la dimension de test et un générateur de plugin servis au client |
| P6 | interfaces : DDUI, JSON UI des plugins, Menu Forge branché sur l'API | le formulaire de test identique à BDS |
| P7 | remplacement des systèmes vanilla (document 05), réseau | un mode de jeu complet écrit en plugin |
| P7 bis | premiers plugins officiels (document 09), anti-cheat d'abord | l'anti-cheat attrape les bots tricheurs du banc et laisse passer les parties normales |
| P8 | chargement d'add-ons publiés, rapport de ce qui n'est pas compris | une liste d'add-ons publics qui se chargent, mesurés |

Chaque phase a sa propre fiche dans ce dossier quand elle commence, avec le même découpage que les chantiers
de parité : familles, mesure, écarts connus.
