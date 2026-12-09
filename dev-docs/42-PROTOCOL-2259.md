# 42 – Protocole 2259 (Bedrock 1.26.70)

Montée de version réalisée le 2026-12-09 : le protocole passe de 2225 (1.26.60 à 1.26.66) à 2259
(1.26.70, « r/26_u7 »). Le client 1.26.70 de Karim joignait mc-rs en NetherNet, puis recevait l'écran
« version obsolète ». `MINECRAFT_VERSION` vaut `1.26.70`, la version qu'annonce BDS 1.26.70.3 dans son
StartGame.

La procédure et le contexte restent ceux de [`31-PROTOCOL-2169.md`](31-PROTOCOL-2169.md),
[`33-PROTOCOL-2193.md`](33-PROTOCOL-2193.md) et [`37-PROTOCOL-2225.md`](37-PROTOCOL-2225.md). Nouveauté de cette
montée : dragonfly n'a pas encore publié de données 1.26.70. Elles viennent de BDS lui-même (paquets capturés)
et de CloudburstData, vérifiées l'une contre l'autre (§ 3).

## 1. Références

| Référence | Emplacement | Rôle |
|---|---|---|
| Schémas JSON Mojang | `.reference/bedrock-protocol-docs`, `git diff v1.26.66 v1.26.70 -- json/` | Format final |
| Notes de développeurs Mojang | `developer_notes/` et `developer_notes/r26u7/` du même dépôt | Paquets ajoutés et retirés, sons, codes de déconnexion |
| gophertunnel | tag `v1.64.0` (2259) et `origin/master` (`cd60f72`, 2026-12-09) | Implémentation Go ; `scripts/dev/bds_capture` passe sur `cd60f72` |
| CloudburstProtocol | `bedrock-codec/.../codec/v2259/Bedrock_v2259.java` | Implémentation Java |
| CloudburstData | `.reference/CloudburstData` (commit `9a87898`, « Add more 1.26.70 data ») | Palette, blocs data-driven, relevé des propriétés de blocs de BDS |
| BDS 1.26.70.3 | `.reference/bds/bedrock-server-1.26.70.3-win/` | Captures, items, créatif, recettes, drops (§ 5) |

Les trois implémentations concordent sur tous les paquets ci-dessous.

## 2. Changements réseau

### 2.1 Appliqués

| Paquet | Changement | Fichier |
|---|---|---|
| NetworkSettings | Octet requis `SCTP Recovery Profile` après le facteur de limitation du client (0 par défaut, 1 rapide, 2 équilibré) ; 0 comme BDS | `mc-rs-proto/src/packets/login.rs` |
| Text | Variante `MessageAndParams` (traduction, popup, popup de jukebox) : booléen `Queue?` après les paramètres, écrit faux, lu à la réception | `combat.rs`, `player.rs`, `commands/vanilla/mod.rs` |
| CommandOutput | Chaque message gagne un `Raw Message` optionnel (rawtext JSON), absent | `commands.rs` |
| PlaySound | `Start Delay Seconds` (f32) puis `Attach Options` (remplace l'entité attachée), optionnels absents | `world.rs` |
| Transfer | `TransferPlayerUIOptions` optionnel (textes de l'écran de transfert), absent | `player.rs` |
| ResourcePackStack | Le booléen `Include Editor Packs` devient l'octet `Editor Pack Types` (champ de bits) ; même octet nul, comme BDS | `connection/login.rs` |
| ItemStackRequest | Action 18 renommée `CraftDiscPress`, même format (piste, puis nombre) ; lue et refusée | `player.rs` |
| Paquets 361, 362, 364, 367 (nouveaux, client vers serveur) | `Chat` (chat signé, seulement si StartGame annonce le chat géré par Mojang, ce que mc-rs ne fait pas), `ServerboundRequestOnlineMusicPlayback`, `PlayerToggleArmorVisibilityRequest`, `VirtualContainerClose` : ignorés | `packets/mod.rs`, `connection/mod.rs` |

L'armure masquée (364) n'est pas appliquée (commentaire `shortcut:`) : CloudburstProtocol donne le drapeau
d'entité 131, gophertunnel ne le nomme pas, et aucun relevé de BDS ne l'a encore montré.

### 2.2 Sans effet sur mc-rs

- StartGame : `ServerJoinInformation` gagne `ManagedChatJoinInfo` (optionnel). mc-rs écrit déjà
  `ServerJoinInformation` absent ; BDS l'écrit présent avec tous ses champs absents.
- `PassengerOfBlockArguments` (AddPlayer, AddActor, SetPassengerOfBlock) gagne `BlockType` et `PackUUID` :
  mc-rs l'écrit absent.
- CommandBlockUpdate (`Last Output Is Raw Message`) et StructureBlockUpdate (`KeepStructureVoid`) : mc-rs ne
  lit pas ces paquets.
- AddVolumeEntity (166) et RemoveVolumeEntity (167) retirés : jamais envoyés.
- Paquets serveur vers client 363, 365, 366 (musique en ligne, échec de lecture, ouverture d'un conteneur
  virtuel) : jamais envoyés. La note `us_1706167` donne 364 à l'échec de lecture ; le schéma
  `MinecraftPacketIds.json` et CloudburstProtocol lui donnent 365, et 364 à l'armure masquée.
- LevelSoundEvent : `IceBallBreak` retiré, `ConvertToFrostbite`, `ConvertToZombie` et `Crack` décalés de 1,
  `IceBallThrow` (617) et `RecordFlurry` (618) ajoutés. Les sons partent en chaîne depuis le protocole 993 :
  rien à renuméroter.
- `InputMode` gagne `GamePadAndMouse` (6), lu sans validation. `DataStore`, `AttributeLayer` et
  `ContainerEnumName` (presse à disques, conteneur virtuel 71) changent sans toucher mc-rs.
- `DisconnectFailReason` gagne les valeurs 151 à 159 : mots-codes dans
  [`35-CODES-ERREUR-CLIENT.md`](35-CODES-ERREUR-CLIENT.md).
- Note Mojang `us1673679` : le tag réseau de `BlockCollisionBoxComponent` gagne un nom de forme ; il arrive
  avec les définitions data-driven de BDS (§ 3).

## 3. Données de jeu 1.26.70

| Fichier (`crates/mc-rs-server/data/`) | Contenu | Source |
|---|---|---|
| `canonical_block_states.nbt` | 25 047 états, 1 507 blocs (23 960 / 1 480 en 1.26.60) | CloudburstData `block_palette.nbt` |
| `data_driven_blocks.nbt` | 125 définitions (98) | CloudburstData `data_driven_blocks.nbt` |
| `vanilla_items.nbt` | 2 109 items (2 080) | ItemRegistry de BDS 1.26.70.3 |
| `creative_items.nbt` | 124 groupes, 2 015 entrées (1 980) | CreativeContent de BDS 1.26.70.3 |
| `recipes/bds.json`, `trim_data.json`, `bds_packets/` | Recapturés | BDS 1.26.70.3 (§ 5) |
| `block_physics.json`, `block_collision.json`, `block_liquid.json`, `block_suffocates.json`, `block_break.json` | Régénérés | Dump de BDS d'Allay (1.26.60), complété par CloudburstData `blocks.json` (§ 3.3) |
| `block_drops_bds.json` | Relevé refait | BDS 1.26.70.3 (§ 5.3) |

Conversions : `scripts/dev/import_bds_game_data.py` (sous-commandes `palette`, `data-driven`, `items`,
`creative`), sur le module NBT partagé `scripts/dev/nbt_codec.py`. Chacune a été vérifiée sur la version
précédente, où elle doit redonner nos fichiers de dragonfly :

- palette : NBT gros-boutiste compressé de Cloudburst vers le NBT réseau concaténé de dragonfly (`name`,
  `states`, `version`), dans l'ordre de Cloudburst. Appliquée à la palette 1.26.60 de Cloudburst
  (commit `293c848`), elle redonne octet pour octet notre ancien fichier (dragonfly v0.11.6) ;
- items et créatif : les paquets ItemRegistry et CreativeContent d'une capture typée de BDS, écrits au format
  de dragonfly. Appliquée à la capture de BDS 1.26.66.1, la conversion redonne `vanilla_items.nbt` octet pour
  octet, et `creative_items.nbt` à une entrée près (la terre cuite cyan, dont BDS envoie l'état de bloc vide
  que dragonfly omet) ;
- blocs data-driven : la racine de Cloudburst (nom du bloc vers sa définition) devient la liste
  `{blocks: [{name, components}]}` de dragonfly, en NBT little-endian. Appliquée au fichier 1.26.60 de
  Cloudburst (commit `e5c8459`), elle redonne les définitions de dragonfly, à l'ordre des clés près. Les 125
  définitions 1.26.70 sont identiques, ordre compris, à la liste `Block Properties` du StartGame de BDS
  1.26.70.3. BDS envoie `packed_ice_brick_wall` sans `components` (seulement `vanilla_block_data`).

Vérification de la palette par BDS en fonctionnement : `bds-capture palette` pose les états un par un et relève
l'identifiant de l'UpdateBlock, qui est le hash d'état (BDS envoie `UseBlockNetworkIDHashes`). Les 1 290 hashs
relevés figurent tous dans la palette de Cloudburst.

### 3.1 Blocs et propriétés

28 blocs ajoutés : variantes de calcite (dalles, escaliers, murs, pilier, polie, briques polies), briques et
dérivés de glace compactée et de neige, `brittle_ice` (âge 0 à 3), `chiseled_packed_ice`,
`chiseled_soulshale`. `disc_press` (expérimental) est retiré. Deux propriétés sont ajoutées sans schéma
d'upgrade ni changement de version d'état : `locked` sur les deux répéteurs et `bottom` sur l'échafaudage.

### 3.2 Migration

```text
cargo run --release -p mc-rs-server --bin generate_data_migrations -- \
  --palette 1.26.20=<BedrockData bedrock-1.26.20 canonical_block_states.nbt> \
  --palette 1.26.40=<dragonfly v0.11.4 server/world/block_states.nbt> \
  --palette 1.26.50=<dragonfly v0.11.5 server/world/block_states.nbt> \
  --palette 1.26.60=<dragonfly v0.11.6 server/world/block_states.nbt> \
  --block-schema <worldupgrader v1.0.22 0351_1.26.40_to_1.26.50.27.json> \
  --items 0,1.26.0,261=<BedrockData bedrock-1.26.0 required_item_list.json> \
  --items 1,1.26.40,281=<dragonfly v0.11.4 server/world/vanilla_items.nbt> \
  --items 2,1.26.50,291=<dragonfly v0.11.5 server/world/vanilla_items.nbt> \
  --items 3,1.26.60,301=<dragonfly v0.11.6 server/world/vanilla_items.nbt>
```

Tous les états hérités sont appariés : 1.26.60, 23 960 états dont 48 complétés par l'état par défaut
(`locked`, `bottom`) et les 4 états de `disc_press` remplacés par de l'air ; 1.26.50, 22 091 ; 1.26.40,
17 499 ; 1.26.20, 16 899. Aucun schéma d'upgrade d'items ni de blocs n'est publié pour 1.26.70.
Sauvegardes joueurs : `CURRENT_PLAYER_DATA_VERSION` = 4 ; une sauvegarde v3 (tables 1.26.60) est convertie par
la table d'items 1.26.60 et la migration de palette 1.26.60.

### 3.3 Propriétés physiques des nouveaux états

Le dump de BDS d'Allay date de 1.26.60 et Allay n'en a pas publié pour 1.26.70. Il ne connaît ni les 28 blocs
ajoutés ni les états qui portent `locked` ou `bottom` : sans autre source, ces états n'avaient ni collision
ni appui (on serait passé à travers un bloc de calcite).

CloudburstData publie `blocks.json`, un relevé de BDS 1.26.70 aux mêmes champs que le dump d'Allay (les
formes sont dans `geometry`), rangé dans l'ordre de sa palette, donc de la nôtre : l'entrée i est le runtime
ID i, hash compris, pour les 25 047 états. Sur les 23 908 états communs, les deux relevés ne diffèrent que
par les formes de collision mesurées en contexte chez Cloudburst (portes, bambou, stalactites), quelques
arrondis et la lumière filtrée de la glace (3 chez Allay, 1 chez Cloudburst). Allay reste donc la source
première, et Cloudburst sert de second recours pour les 1 139 états qu'Allay ne connaît pas :

- `scripts/dev/bds_palette.py` (`dump_entries`) pour `build_block_physics.py`, `build_block_collision.py` et
  `build_block_liquid.py`, qui s'arrêtent maintenant si un état manque aux deux relevés ;
- `scripts/pmmp/bds_dump.php`, partagé par `export_block_break_data.php` et `export_suffocation_data.php`
  (1 043 états : les répéteurs et l'échafaudage s'apparient au dump d'Allay une fois `locked` et `bottom`
  retirés, comme les autres propriétés de voisinage). Les tags d'outil d'un bloc qu'Allay ne connaît pas
  viennent des `blockTags` de sa définition data-driven.

Commandes (palette 1.26.60 comme ordre du dump d'Allay) :

```text
MCRS_REFERENCE=<dépôt principal>/.reference python scripts/dev/build_block_physics.py   # idem collision, liquid
.reference/PocketMine-MP/bin/php/php.exe -d memory_limit=4G scripts/pmmp/export_block_break_data.php <palette 1.26.60>
.reference/PocketMine-MP/bin/php/php.exe -d memory_limit=2G scripts/pmmp/export_suffocation_data.php <palette 1.26.60>
```

## 4. Outils de test

- `crates/mc-rs-sim` suit `CURRENT_PROTOCOL` ; les paquets qu'il envoie n'ont pas changé.
- `scripts/dev/bds_capture` : gophertunnel `v1.64.1-0.20261209122122-cd60f72a0082`, et la sous-commande
  `palette` (§ 3).

## 5. BDS 1.26.70.3

BDS 1.26.70.3 n'a plus de réglage `transport` ni `server-portv6`, et ne répond plus au ping RakNet. Sa
propriété `enable-lan-visibility` annonce le serveur sur le réseau local (port 7551). Configuration de la
copie Windows : `server-port=19160`, `server-udp-ports=19162`, `online-mode=false`, `allow-list=false`,
`enable-lan-visibility=false`. Démarrage sans erreur de transport (« Signed in to signaling service
successfully »).

### 5.1 Captures

| Capture (`.reference/bds/captures/`) | Paquets du serveur au client | Décodage |
|---|---|---|
| `1.26.70.3/2026-12-09_bot-nethernet-20s` | 10 632 | sans erreur ni octet restant |
| `mc-rs-proto-2259/2026-12-09_bot-nethernet-20s` | 526 | sans erreur ni octet restant |

Le bot de `bds-capture` joint mc-rs en NetherNet au protocole 2259. Rapport de comparaison :
`.reference/bds/comparisons/2026-12-09_bds-1.26.70.3_vs_mc-rs-proto-2259.txt`.

Validé par BDS : NetworkSettings (`SCTPRecoveryProfile` = 0) identique, ResourcePackStack (`EditorPackTypes`
= 0), StartGame (`GameVersion` = `1.26.70`, 125 blocs data-driven), ItemRegistry identique. CreativeContent :
une fois les indices de mc-rs traduits en hashs d'état, les états de blocs sont ceux de BDS sauf pour 31
entrées, celles où le créatif désigne un état précis (limite connue de `creative_content.rs`, qui prend le
premier état du bloc).

Seul écart nouveau : la règle de jeu `invisibleArmor` (booléen, faux), quarantième règle du StartGame de BDS
1.26.70.3. Ajoutée en fin de table dans `game_rules.rs`, sans effet dans mc-rs. Les autres écarts du rapport
existaient déjà avec BDS 1.26.66.1, mêmes valeurs des deux côtés : `ServerJoinInformation` présent chez BDS,
conditions de déverrouillage des recettes (BDS en donne, mc-rs envoie toutes les recettes déverrouillées :
règle `recipesUnlock` sans effet), identifiants réseau des recettes.

### 5.2 Données reprises de BDS

- Recettes (`scripts/import_bds_recipes.py`) : 1 240 façonnées (1 219), 2 099 sans forme (2 068), 1 456 à
  données, 14 multi, 13 de forge, 216 mélanges de potions (210), 2 changements de contenant. Les identifiants
  réseau ont changé (`minecraft:barrel` passe de 3998 à 4050).
- TrimData : 18 motifs et 11 matériaux, seule la provenance change.
- BiomeDefinitionList : 7 834 octets (7 667) ; JigsawStructureData et VoxelShapes identiques à 1.26.66.1.

### 5.3 Drops

Relevé refait sur BDS 1.26.70.3 (`plan_bds_drops.py`, `bds-capture drops`, `build_bds_drops.py`, chaîne et
chiffres dans [`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md) § 2 bis) : 23 348 états sur 25 047 ont une
table. Sur les 23 908 états communs avec 1.26.60, 22 668 tables sont identiques à celles relevées sur BDS
1.26.66.1 et les autres ne diffèrent que par l'échantillonnage. Les doubles dalles data-driven des trois
nouvelles familles (calcite, glace compactée, neige) s'ajoutent aux noms que `setblock` refuse : un premier
relevé, lancé avec la liste de 1.26.66, a passé ses lots 5 à 8 par la console et a été abandonné.

Le relevé des pistons (`bds-capture pistons`) n'a pas été refait : un bloc absent de sa table est poussé
normalement. Les 28 blocs nouveaux (pierres et glaces décoratives) le sont donc, sans relevé de BDS qui le
confirme.

## 6. Pièges

- dragonfly peut tarder à publier une version : les données se reprennent alors de BDS (paquets capturés) et
  de CloudburstData, chaque conversion vérifiée d'abord sur la version précédente, où le résultat doit
  redonner nos fichiers.
- Un relevé de BDS plus ancien que la palette (dump d'Allay) laisse les nouveaux états sans propriétés : les
  scripts s'arrêtent alors sur la liste des états manquants (une valeur par défaut aurait laissé les blocs neufs
  sans collision).
- `bds-capture drops` écrit ses fonctions une fois, au démarrage : un nom découvert comme refusé en cours de
  route ne corrige pas les lots déjà écrits. Relancer sur un nouveau fichier avec la liste mise à jour.
- Une propriété que BDS recalcule à la pose (`locked`, `bottom`) doit entrer dans `IGNORED` de
  `plan_bds_drops.py` : sinon le représentant `true` n'est jamais en place et le bloc perd ses tirages.

## 7. Points à confirmer sur un vrai client 1.26.70

1. Connexion, apparition et terrain : palette de 25 047 états, 125 blocs data-driven.
2. Poser et casser un bloc de calcite polie, des briques de neige et de la glace compactée ciselée (blocs
   neufs, propriétés venues de CloudburstData) ; marcher dessus.
3. Inventaire créatif : les onglets de construction doivent montrer les nouveaux blocs.
4. Chat, `/help` (CommandOutput) et un titre ou un popup traduit (`Queue?`).
5. Un son joué par `/playsound` (PlaySound).
