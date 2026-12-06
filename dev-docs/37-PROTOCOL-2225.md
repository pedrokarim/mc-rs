# 37 – Protocole 2225 (Bedrock 1.26.60 à 1.26.66)

Montée de version réalisée le 2026-12-04 : le protocole passe de 2193 (1.26.51) à 2225. Les releases 1.26.60, .61,
.62, .65 et .66 (« r/26_u6 ») portent toutes le protocole 2225 : les schémas Mojang de leurs tags ne
diffèrent que par leurs métadonnées. `MINECRAFT_VERSION` vaut `1.26.66`, la version qu'annonce BDS 1.26.66.1
dans son StartGame (gophertunnel et CloudburstProtocol écrivent `1.26.60`, sans effet sur la connexion).

La procédure et le contexte (fin de support de PocketMine-MP, lecture des schémas JSON Mojang, méthode face
à un écran « Block ») restent ceux de [`31-PROTOCOL-2169.md`](31-PROTOCOL-2169.md) et
[`33-PROTOCOL-2193.md`](33-PROTOCOL-2193.md).

## 1. Références

| Référence | Emplacement | Rôle |
|---|---|---|
| Schémas JSON Mojang | `.reference/bedrock-protocol-docs`, `git diff v1.26.51 v1.26.66 -- json/` | Format final ; les énumérations portent désormais leurs valeurs binaires (`x-enum-binary-value`) |
| Notes de développeurs Mojang | `developer_notes/` du même dépôt | Propriétés de blocs ajoutées (feu, chorus, redstone) |
| gophertunnel | tag `v1.63.0` (2225) et `origin/master` (`9a1b0b4`, 2026-11-30) | Implémentation Go ; l'outil `scripts/dev/bds_capture` passe sur `origin/master` |
| CloudburstProtocol | `bedrock-codec/.../codec/v2225/` (`Bedrock_v2225.java`, 22 serializers) | Implémentation Java |
| dragonfly | `v0.11.6` (commit `51dd9c1d`, « Support 1.26.60 ») | Données de jeu |
| pmmp/BedrockItemUpgradeSchema | `id_meta_upgrade_schema/0291_1.26.50_to_1.26.60.json` | L'œuf d'apparition 155 devient `frostbite_spawn_egg` |
| BDS 1.26.66.1 | `.reference/bds/bedrock-server-1.26.66.1-win/` (et `-linux/`) | Captures, recettes, drops (§ 5) |

Les trois implémentations concordent sur tous les paquets ci-dessous.

## 2. Changements réseau

### 2.1 Appliqués

| Paquet | Changement | Fichier |
|---|---|---|
| StartGame | `Editor Level Migration Version` (`int8`) juste après `Exported From Editor` ; 0 comme BDS | `mc-rs-proto/src/packets/world.rs` |
| LevelChunk | Booléen `Is Client Biome Update` en fin de paquet ; `false` comme BDS | `mc-rs-proto/src/packets/chunks.rs` |
| PlayerList | L'identifiant PlayFab quitte le skin et passe dans l'entrée, après le XUID | `mc-rs-proto/src/packets/player.rs` |
| AddPlayer, AddActor | `PassengerOfBlockArguments` optionnel (absent) : AddPlayer après les liens d'entités, avant l'identifiant d'appareil ; AddActor en fin de paquet | `player.rs` |
| Animate | Main (`u8`, 0 main principale) en fin de paquet | `mc-rs-proto/src/packets/combat.rs` (`animate_from`, seul encodeur) |
| InventoryTransaction | `UseItemOnEntity` : main (`u8`) entre le slot de barre rapide et l'item ; `ReleaseItem` : main en fin de transaction. Une transaction de la main secondaire est refusée et l'inventaire resynchronisé, comme dragonfly | `player.rs`, `connection/inventory.rs` |
| ItemStackRequest | Action 18 `CraftReservedAction` (chaîne + `u8`), lue et sans effet ; `CraftNonImplemented` passe à 19, `CraftResults` à 20 ; indices de variante Cereal 7 à 18 (décalage de 2) | `player.rs` |
| Paquets 354, 356, 358, 360 (nouveaux, client vers serveur) | `ServerboundStonecutterSetRecipe`, `MatchmakingCancel`, `CursorItemDrag`, `RegisterAudioContent` : ignorés, comme dragonfly | `packets/mod.rs`, `connection/mod.rs` |

### 2.2 Valeurs alignées sur BDS 1.26.66.1

- `TrustedSkinFlag` (PlayerList) : le schéma liste `Unset`, `False`, `True` et gophertunnel écrit ces noms,
  mais BDS écrit `false` en minuscules. mc-rs écrit `true`.
- Ingrédients nommés de CraftingData : BDS suffixe le nom de sa valeur auxiliaire quand elle n'est pas le
  joker 32767 (`minecraft:stone:0`, `minecraft:white_wool:3`), sans exception sur les 5 000 ingrédients
  concernés ; il ne le faisait pas en 1.26.52.3. mc-rs fait de même (`crafting.rs`), et
  `scripts/import_bds_recipes.py` retire ce suffixe à l'import après avoir vérifié qu'il vaut la valeur
  auxiliaire.
- CreativeContent : identifiants d'entrée à partir de 1, comme BDS et dragonfly (PMMP partait de 0). Le
  `CraftCreative` du client renvoie cet identifiant, et `creative_content.rs` le convertit en indice.

### 2.3 Sans effet sur mc-rs (paquets non envoyés ni lus)

- DimensionData : `CloudHeight` (VarInt) et `RenderClouds` (booléen).
- EducationSettings : `AgentCapabilities`.
- ClientboundUpdateSoundData : une seule variante taguée.
- Paquets 353, 355, 357 (`SetPassengerOfBlock`) et 359 (serveur vers client) : jamais envoyés.
- Particule 105 `IceBallBreak`, événements de niveau 9817 à 9820 retirés : non utilisés.
- ChangeDimension, LevelSoundEvent, SpawnParticleEffect, FullContainerName, ModalFormResponse : seule
  l'optionalité notée dans le JSON change, pas le format.
- Disconnect : le sélecteur passe en VarUInt32, octet pour octet identique au booléen 0/1 d'avant.
- PlayerAuthInput : le drapeau 65 s'appelle `SwapOffhand` dans le schéma (`InternalUpdate` chez
  gophertunnel) ; même valeur, format inchangé.

## 3. Données de jeu 1.26.60

| Fichier (`crates/mc-rs-server/data/`) | Contenu |
|---|---|
| `canonical_block_states.nbt` | 23 960 états, 1 480 blocs (22 091 / 1 477 en 1.26.50), dragonfly v0.11.6 |
| `vanilla_items.nbt`, `creative_items.nbt` | dragonfly v0.11.6 ; 124 groupes et 1 980 entrées créatives, comme avant |
| `data_driven_blocks.nbt` | Inchangé (98 définitions) |
| `item_id_upgrade_schema.json` | 30 schémas, jusqu'à 0291 (`python scripts/import_item_upgrade_schema.py`) |
| `recipes/bds.json`, `trim_data.json`, `bds_packets/` | Recapturés sur BDS 1.26.66.1 (§ 5) |
| `block_break.json`, `block_liquid.json`, `block_drops_bds.json` | Régénérés pour la nouvelle palette (§ 3.2, § 5.3) |

Les trois blocs ajoutés, `disc_press` (4 états), `ice_crystal` (6) et `icicle` (20), sont expérimentaux (pack
`experimental_y_2026_drop_4` de BDS).

### 3.1 Propriétés de voisinage ajoutées sans schéma

| Bloc | États | Propriétés ajoutées |
|---|---|---|
| `chorus_plant` | 1, puis 64 | `minecraft:connection_north/east/south/west/up/down` |
| `fire` | 16, puis 512 | `minecraft:connection_north/east/south/west/up` (en plus de `age`) |
| `redstone_wire` | 16, puis 1 296 | `redstone_north/east/south/west` (`none`, `side`, `up`) |

Mojang n'a publié aucun schéma d'upgrade de blocs pour ces propriétés (pas de version de bloc relevée).
dragonfly complète une propriété manquante par la valeur du premier état du bloc (`fillDefaults`).
`generate_data_migrations` fait désormais de même après les schémas : toute propriété absente de l'état
hérité prend la valeur du premier état de son bloc dans la palette courante. Le serveur ne calcule pas ces
connexions : il pose l'état par défaut (comme pour les clôtures en 1.26.50).

### 3.2 Migration

```text
cargo run -p mc-rs-server --bin generate_data_migrations -- \
  --palette 1.26.20=<BedrockData bedrock-1.26.20 canonical_block_states.nbt> \
  --palette 1.26.40=<dragonfly v0.11.4 server/world/block_states.nbt> \
  --palette 1.26.50=<dragonfly v0.11.5 server/world/block_states.nbt> \
  --block-schema <worldupgrader v1.0.22 0351_1.26.40_to_1.26.50.27.json> \
  --items 0,1.26.0,261=<BedrockData bedrock-1.26.0 required_item_list.json> \
  --items 1,1.26.40,281=<dragonfly v0.11.4 server/world/vanilla_items.nbt> \
  --items 2,1.26.50,291=<dragonfly v0.11.5 server/world/vanilla_items.nbt>
```

États appariés exactement : 22 091 sur 22 091 pour 1.26.50 (33 complétés par l'état par défaut),
17 499 sur 17 499 pour 1.26.40, 16 899 sur 16 899 pour 1.26.20 (`potent_sulfur`, replié jusqu'ici sur son premier
état, est maintenant apparié). Sauvegardes joueurs : `CURRENT_PLAYER_DATA_VERSION` = 3, une sauvegarde v2
(tables 1.26.50) est convertie par la table d'items 1.26.50 et le schéma 0291.

### 3.3 Données de cassage et liquides

Le dump de BDS d'Allay (`data/resources/block_states.json`) date encore de 1.26.50. Les scripts l'apparient
maintenant par hash d'état, puis par état privé des propriétés de § 3.1 ; ils supposaient jusqu'ici le même
ordre que la palette :

- `scripts/pmmp/export_block_break_data.php [palette_du_dump.nbt]` : 23 960 états, profils identiques à ceux
  d'avant pour tous les états appariés ; les 30 états des trois blocs expérimentaux reçoivent un profil
  incassable (`source: absent`, commentaire `shortcut:`) ;
- `scripts/dev/bds_palette.py` (`dump_entries`, `check`) et `scripts/dev/build_block_liquid.py` : 22 058 états
  au hash identique, 1 872 rattachés sans les propriétés de voisinage, les trois blocs expérimentaux aux
  valeurs par défaut (pas d'eau, non solides).

Les deux scripts lisent les références dans `MCRS_REFERENCE` (défaut `.reference/` du dépôt), ce qui permet
de les lancer depuis un worktree.

## 4. Outils de test

- `crates/mc-rs-sim` suit `CURRENT_PROTOCOL` ; les paquets qu'il envoie (PlayerAuthInput,
  ResourcePackClientResponse, RequestChunkRadius) n'ont pas changé.
- `scripts/dev/bds_capture` : gophertunnel `v1.63.1-0.20261130155925-9a1b0b460a14` (`origin/master`), pris au
  proxy Go et non dans `.reference/gophertunnel`, qui a des modifications locales.

## 5. BDS 1.26.66.1

Téléchargé le 2026-12-04 depuis l'API officielle (release 1.26.66.1, preview 1.27.0.20). Comme 1.26.52.3 :
NetherNet obligatoire et identité Xbox exigée même avec `online-mode=false`. Nouvelle propriété
`server-udp-ports` (port UDP du transport WebRTC). Configuration de la copie Windows : `server-port=19160`,
`server-portv6=19161`, `server-udp-ports=19162`, `online-mode=false`, `allow-list=false`,
`transport=nethernet`.

### 5.1 Captures

| Capture (`.reference/bds/captures/`) | Paquets du serveur au client | Décodage |
|---|---|---|
| `1.26.66.1/2026-12-04_bot-nethernet-20s` | 3 150 | sans erreur ni octet restant |
| `mc-rs-proto-2225/2026-12-04_bot-raknet-20s` | 10 747 | sans erreur ni octet restant |

Rapport : `.reference/bds/comparisons/2026-12-04_bds-1.26.66.1_vs_mc-rs-proto-2225.txt`.

Validé par BDS : StartGame (dont `EditorLevelMigrationVersion` = 0, `GameVersion` = `1.26.66`), LevelChunk
(`ClientBiomeUpdate` = `false`), PlayerList (PlayFab dans l'entrée), AddActor (pas de bloc porteur),
ItemRegistry, JigsawStructureData, VoxelShapes et TrimData identiques à BDS. Les écarts restants du rapport
étaient déjà relevés en 1.26.52.3 ([`34-BDS-RETRO-INGENIERIE.md`](34-BDS-RETRO-INGENIERIE.md) § 4.2).

### 5.2 Données reprises de BDS

- Recettes (`scripts/import_bds_recipes.py`) : 1 219 façonnées (+2, flèches de potion 47 et 48), 2 068 sans
  forme, 1 456 à données, 14 multi, 13 de forge, 210 mélanges de potions, 2 changements de contenant. Les
  identifiants réseau et les UUID de BDS ont tous changé (la recette `minecraft:barrel` passe de 1126 à 3998).
- TrimData : 18 motifs et 11 matériaux, seule la provenance change.
- JigsawStructureData : 209 535 octets (209 307 en 1.26.52.3) ; VoxelShapes identique.

### 5.3 Drops

Relevé refait sur BDS 1.26.66.1 (`plan_bds_drops.py`, `bds-capture drops`, `build_bds_drops.py`) avec les
propriétés de § 3.1 ajoutées à `IGNORED` (BDS les recalcule en posant le bloc). Voir
[`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md).

## 6. Pièges

- Le dump de BDS d'Allay et les données de PMMP ne suivent plus la palette : ne jamais les apparier par
  indice.
- Une propriété de bloc peut apparaître sans schéma d'upgrade. À chaque montée, comparer le nombre d'états
  de chaque bloc entre les deux palettes ; la liste des noms ne montre pas ces ajouts.
- `bds-capture drops` reprend un relevé interrompu en sautant les couples bloc/outil complets, même quand
  leurs tirages ont échoué (lot passé par la console parce qu'un nom de bloc a fait rejeter la fonction).
  Copier d'abord la liste des noms refusés du relevé précédent (`<relevé>.jsonl.rejected.json`). Pour refaire
  un outil dont les tirages sont faux, recopier le relevé sans ses lignes et relancer sur la copie.

## 7. Points à confirmer sur un vrai client 1.26.65

1. Connexion et apparition : le client doit passer StartGame et afficher le terrain (palette de 23 960 états ;
   un décalage rendrait faux presque tous les blocs).
2. Liste des joueurs : skin et nom d'un second joueur visibles (PlayFab déplacé, `TrustedSkinFlag` en
   minuscules).
3. Attaquer une entité et tirer à l'arc : `UseItemOnEntity` et `ReleaseItem` portent la main ; avec la main
   principale, le coup et le tir doivent partir.
4. Inventaire créatif : prendre le premier item du premier onglet et quelques autres (identifiants
   d'entrée à partir de 1).
5. Établi : fabriquer des planches, une dalle de pierre (ingrédient à valeur précise) et une recette à tag ;
   le livre de recettes doit afficher les recettes.
6. Feu, poudre de redstone, plante de chorus posés ou générés : ils s'affichent sans connexions (état par
   défaut), c'est attendu tant que le voisinage n'est pas calculé.
7. Animation de bras (coup dans le vide) visible par un second joueur.
