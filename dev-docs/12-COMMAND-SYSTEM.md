# 12 – Système de commandes

mc-rs reprend les commandes de BDS 1.26.70.3 avec leur syntaxe, leurs
sélecteurs et leurs réponses, et garde à côté ses propres commandes (`/status`, `/ban`, `/mf`…) et
celles des plugins. La référence est BDS lui-même : catalogue relevé dans son paquet
`AvailableCommands`, réponses relevées commande par commande avec `bds-capture`. PocketMine-MP ne sert
plus que pour les commandes propres au serveur, qu'il a et que BDS n'a pas.

## Deux crates

`mc-rs-command` ne connaît pas le serveur. Il contient :

- `catalog.rs` : le catalogue au format du paquet (tables de valeurs, énumérations, suffixes,
  sous-commandes chaînées, commandes, surcharges, énumérations dynamiques, contraintes). Les indices
  sont ceux du paquet, si bien qu'un catalogue relevé sur BDS se renvoie octet pour octet ;
- `parse.rs` : l'analyse d'une ligne d'après les surcharges, comme BDS. Chaque surcharge est essayée,
  la première qui lit toute la ligne l'emporte ; sinon l'erreur rapportée est celle de la surcharge
  allée le plus loin (`commands.generic.syntax` avec les trois morceaux de la ligne) ;
- `selector.rs` : les sélecteurs `@a @p @r @s @e @n @initiator` et tous leurs arguments (`type`,
  `name`, `tag`, `family`, `r`/`rm`, `x y z dx dy dz`, `c`, `m`, `l`/`lm`, `rx rxm ry rym`, `scores`,
  `hasitem`, `haspermission`, `has_property`), avec la négation `!` ;
- `coords.rs` : coordonnées absolues, relatives (`~`) et locales (`^gauche ^haut ^avant`) ;
- `range.rs` : intervalles `1..5`, `..5`, `3..`, `!2` des `scores`, de `hasitem` et de
  `execute if score … matches` ;
- `map.rs`, `parser.rs`, `permission.rs` : le registre des commandes à arguments libres (mc-rs et
  plugins) et leurs permissions.

`mc-rs-server/src/commands/` branche ce moteur sur le serveur :

| Fichier | Rôle |
|---|---|
| `catalog.rs` | catalogue vanilla (`data/bds_available_commands.json`) et paquet `AvailableCommands` envoyé aux joueurs |
| `engine.rs` | exécution d'une ligne : recherche, permission, analyse, gestionnaire |
| `context.rs` | origine d'exécution et réponse accumulée |
| `vanilla/` | un gestionnaire par commande de BDS, rangés par domaine |
| `legacy.rs` et un fichier par commande | commandes propres à mc-rs (ports de PMMP) |
| `runtime.rs` | trait `ServerCommandRuntime`, seul accès des commandes au serveur |
| `execution.rs`, `execution/` | implémentation réelle du trait, sur les connexions et le monde ; les méthodes longues sont rangées par domaine (`blocks.rs`, `items.rs`, `mobs.rs`…) |
| `test_runtime.rs` | serveur simulé des tests (commandes et plugins) |
| `state.rs` | état qui dure : fonctions, `/schedule`, `/tickingarea`, structures, brouillards, caméras |
| `targets.rs`, `scores.rs`, `inventory_query.rs` | cibles, participants du tableau des scores, lecture d'inventaire |
| `names.rs`, `lang.rs` | noms relevés sur BDS, textes anglais des réponses pour la console |
| `mcstructure.rs` | lecture et écriture des fichiers `.mcstructure` |

## Le catalogue

`data/bds_available_commands.json` est le premier `AvailableCommands` que BDS envoie à un opérateur,
repris tel quel par `scripts/dev/bds_commands.py`. Au spawn, mc-rs envoie un paquet vide (comme
PMMP, avant les capacités), puis le catalogue complet : celui de BDS, limité aux commandes de
membre si le joueur n'est pas opérateur, complété des commandes de mc-rs et des plugins qu'il a le
droit de lancer. Le serveur remplit deux énumérations dynamiques, les objectifs du tableau des scores
et les tags ; les autres gardent les valeurs de BDS (recettes, tags d'items, structures, préréglages
de caméra).

Le client vérifie les arguments avec ce même catalogue : ce que le serveur reçoit a déjà la forme
d'une surcharge, et mc-rs l'analyse avec les mêmes tables.

## Exécution d'une ligne

`engine::run_line` reçoit une ligne et un `CommandCx` (origine et réponse) :

1. `/help` et `/?` sont traités à part (aide de BDS, une ligne par surcharge et par alias, sept
   lignes par page, plus les commandes de mc-rs) ;
2. une commande déclarée par un plugin, ou une commande propre à mc-rs, part dans `legacy.rs` avec
   ses arguments en texte libre. Un plugin qui reprend le nom d'une commande vanilla la remplace,
   comme dans PMMP ;
3. une commande inconnue reçoit l'erreur de syntaxe de BDS sur son nom ;
4. un niveau de permission insuffisant donne `commands.generic.unknown` à un visiteur (la commande
   n'est pas dans son catalogue) et `commands.generic.error.permissions` aux autres ;
5. la ligne est analysée (`parse_vanilla`), puis le gestionnaire de `vanilla::handler` est appelé.

La réponse est une liste de lignes (clé de traduction, paramètres, réussite) et un nombre de
réussites, envoyés au joueur dans `CommandOutput` comme le fait BDS : le client traduit lui-même.
La console et RCON rendent les mêmes réponses avec les textes anglais de BDS
(`data/command_strings_en_us.json`, `lang.rs`). Avec `sendCommandFeedback` à `false`, un joueur ne
reçoit plus que les réponses en erreur.

Une origine (`ExecOrigin`) porte l'exécutant, sa position, sa rotation, sa dimension, l'ancrage
(pieds ou yeux), l'initiateur et le niveau de permission. La position d'un joueur est celle de ses
pieds : le serveur garde celle des yeux, `feet_of_eyes` retire 1,62 et arrondit à 4 décimales comme
PMMP, si bien que `~` et les sélecteurs partent des pieds, comme sur BDS. `/execute` et `/function` en dérivent de
nouvelles et rappellent `run_line` dans un contexte enfant ; la profondeur est bornée
(`MAX_COMMAND_DEPTH`).

## Gestionnaires vanilla

| Module | Commandes |
|---|---|
| `chat` | say, me, tell (msg, w), tellraw, title, titleraw, list, help (?) |
| `place` | place |
| `tools` | editor-allowlist, gametest, reloadpacketlimitconfig, script, serveridentity |
| `player`, `effect`, `enchant`, `give`, `replaceitem` | gamemode, xp, effect, enchant, give, clear, kill, damage, spawnpoint, clearspawnpoint, replaceitem, recipe, inputpermission, kick, op, deop |
| `entities` | ride, summon, event, loot |
| `scoreboard` | tag, testfor, scoreboard |
| `teleport` | teleport (tp), spreadplayers |
| `world` | time, weather, toggledownfall, daylock (alwaysday), difficulty, gamerule, setworldspawn, locate, mobevent |
| `blocks` | setblock, fill, clone, testforblock, testforblocks |
| `structure` | structure |
| `execute` | execute |
| `functions` | function, schedule, tickingarea, scriptevent |
| `presentation` | camera, camerashake, fog, hud, playanimation, controlscheme, aimassist, dialogue, music, playsound, stopsound, particle, sendshowstoreoffer |
| `server` | stop, save, reload, reloadconfig, setmaxplayers, allowlist (whitelist), permission (ops), transfer, changesetting, wsserver (connect), packstack |

Quelques comportements de BDS repris tels quels :

- les blocs changés par une commande partent après sa réponse, comme chez BDS (CommandOutput puis
  UpdateBlock) ; `/time` diffuse l'état de l'horloge par SyncWorldClocks et `/weather` les
  LevelEvent de pluie et d'orage de `WorldState::set_weather` ;
- `/execute facing <x y z>` vise le centre du bloc pour des x et z entiers, comme `/tp` ;
  `/controlscheme` n'accepte que `locked_player_relative_strafe` hors de la caméra libre ;
- `/execute` suit la syntaxe actuelle : `as`, `at`, `in`, `positioned` (position ou `as`), `rotated`
  (valeurs ou `as`), `facing` (position ou `entity … eyes|feet`), `align`, `anchored`, puis
  `if|unless block|blocks|entity|score` et `run`. Une condition seule répond `trueCondition`,
  `trueConditionWithCount` (`blocks`) ou `falseCondition` ; une sous-commande en échec ajoute
  `commands.execute.failed` avec le nom de la commande et celui de l'exécutant ;
- `/setblock` et `/fill` posent ce que pose BDS : les états non écrits prennent l'état par défaut
  de BDS (un coffre regarde le nord), et 48 anciens noms (`shulker_box`, `stone_block_slab`, `log`…)
  deviennent le bloc actuel relevé sur BDS. Le nom d'un état peut porter un espace de noms
  (`["minecraft:cardinal_direction"="east"]`) ;
- `/setblock … destroy` et `/fill … destroy` cassent le bloc en place, même identique au nouveau,
  lâchent ses objets et envoient son effet de casse ; `/fill … destroy` compte chaque bloc posé
  qui n'est pas de l'air et `/setblock … destroy` réussit toujours ; `/fill`, `/clone` et `/structure load` envoient les changements groupés par sous-chunk
  (`UpdateSubChunkBlocks`). `/clone` gère `filtered` et `force` et refuse le chevauchement sans
  `force` ;
- en `destroy`, le bloc cassé passe à l'air dans le même paquet que le nouveau bloc (`UpdateSubChunkBlocks`
  [air, pierre] pour de la pierre sur de la pierre, comme BDS) ; la logique commune est dans
  `commands/block_writes.rs` ;
- un lit (`block/bed.rs`, relevé sur BDS 1.26.66.1) : `/setblock` et `/fill` posent la tête au bloc visé,
  quel que soit `head_piece_bit`, et le pied derrière elle, sur ce qui s'y trouve ; un block entity `Bed`
  rouge (couleur 14) sur chaque moitié, envoyé après les blocs puis renvoyé au tick suivant avec les blocs
  en drapeaux 4. Un lit visé par un lit est refusé (`commands.setblock.failed` ; `/fill` s'arrête avec
  `commands.fill.unfillable` et garde ce qu'il a posé), sauf en `destroy`. `/fill` compte les cibles, pas
  les pieds. Remplacer une moitié par un autre bloc retire l'autre moitié après les poses de la commande ;
  un lit cassé en `destroy` lâche un seul lit de sa couleur, et sa tête envoie l'effet 2021 sur le pied ;
- `/damage` et `/kill` passent par `Connection::attack`, comme les autres dégâts du joueur :
  cause demandée, agresseur, armure, effets, temps d'invulnérabilité ; `/kill` inflige 1000 de dégâts
  `SUICIDE` comme PMMP ;
- `/effect` passe par les effets du joueur (`Connection::add_effect`), avec les 38 effets de BDS ;
  les identifiants 31 à 38 viennent de Nukkit et des relevés de BDS ;
- `/enchant` répond `cantEnchant` à un item qui n'accepte pas l'enchantement, à un enchantement
  incompatible avec un autre déjà posé, et au même enchantement déjà posé à un niveau égal ou
  supérieur ; un niveau plus haut remplace l'ancien. Catégories d'items et incompatibilités sont
  relevées sur BDS (`names3`) ;
- `/replaceitem` et `/give` répondent `commands.give.item.notFound` à un item du catalogue que le
  registre de mc-rs ne connaît pas ; `/replaceitem block … slot.container` écrit dans le coffre, le
  tonneau ou l'entonnoir (`block::container`), avec les réponses relevées sur BDS ;
- `/op` et `/deop` lancés de la console acceptent un joueur hors ligne, comme PMMP ; le banc de
  parité donne ainsi les droits au bot avant sa connexion ;
- `/packstack` liste les packs de comportement (`server`) ou de ressources (`client`) en texte brut,
  une réussite par pack, « No packs found » sinon ;
- `/spreadplayers` reprend l'algorithme du jeu (positions sûres, distance minimale, hauteur
  maximale) et répond `failure.players` quand il ne trouve pas de place ;
- `/summon` crée le mob avec la vie de sa définition vanilla (`data/entities.json`, tirée dans ses
  bornes pour les chevaux), son nom, son événement d'apparition s'il existe, sa rotation ou la
  direction de `facing` ;
- `/structure save|load|delete` lit et écrit des `.mcstructure` dans `run/worlds/<monde>/structures/`,
  garde les structures `memory` en mémoire et charge celles des packs de comportement ;
- `/function` lit les `.mcfunction` des packs de comportement (dossier du serveur puis du monde, le
  monde l'emporte) et `tick.json` ; `/reload` les relit, `/reload all` relit aussi `server.toml`
  (MOTD et nombre de joueurs maximum) ;
- `type=` d'un sélecteur accepte toute entité de la liste envoyée au client
  (`AvailableActorIdentifiers`), dont `player` et `item` ; l'énumération `EntityType` du catalogue
  ne sert qu'à `/summon`. `@initiator` ne vise personne hors d'un dialogue de PNJ ;
- `/execute if score` et `/scoreboard players` lisent un nom qui n'est pas un joueur connecté comme
  un faux joueur ;
- la valeur de données de `/give` et `/replaceitem` est l'usure d'un objet durable (NBT `Damage`,
  meta 0, sans borne), la variante d'un objet aplati (`white_wool 1 3` donne de la laine bleu
  clair, `dye 1 4` du lapis-lazuli, d'après les schémas de BedrockItemUpgradeSchema), la meta
  sinon (`potion 1 5`) ;
- `/locate structure` trouve aussi les mines et les forteresses (`mineshaft`, `stronghold`) ;
- `/give` ne donne pas plus de 36 piles pleines (32767 diamants en donnent 2304) et ce qui ne
  rentre pas est perdu, sans objet au sol : la réponse garde le nombre demandé, le message au
  joueur le nombre donné ;
- un argument `message` vide est accepté par l'analyse : `/say`, `/me`, `/tell` et `/title`
  répondent `commands.generic.invalidMessage`, `/kick <cible>` sans raison expulse ;
- un argument réservé aux joueurs répond `commands.generic.targetNotPlayer` dès que le sélecteur
  exclut les joueurs (`@e[type=wolf]`, même sans loup) ;
- `has_property` refuse un nom de propriété inconnu et `{}` (erreur de syntaxe sur le morceau
  fautif) ; les noms connus sont ceux des entités de bedrock-samples ;
- `/time set <repère>` sans occurrence ou avec `next` avance jusqu'au prochain passage du repère,
  `previous` revient au dernier, l'heure actuelle comprise dans les deux cas (1001 puis `day` donne
  25000) ; `stay` reste dans le jour courant et un nombre est une heure absolue ;
- les textes de discussion (`say`, `me`, `tell`, `tellraw`) portent le XUID du joueur qui a lancé
  la commande, même sous `/execute as` une autre entité, et aucun depuis la console ;
- `/gamerule` répète le nom de la règle tel qu'il a été écrit (`keepInventory`) et affiche
  `playerWaypoints` par son nom (`everyone`, `off`) ; un item au sol porte dans les réponses le nom
  de son objet (« Raw Porkchop ») ;
- `/tag` est persistant : les tags des joueurs sont sauvegardés avec leurs données
  (`players/<xuid>.json` du monde).

## État qui dure

`CommandState` (`state.rs`) est tenu par le serveur et passé aux commandes :

- fonctions et fonctions de tick des packs, structures des packs ;
- fonctions programmées par `/schedule` (horloge : ticks de jeu comptés par `run_game_tick`, appelé
  à chaque tick de jeu par la boucle principale) ;
- zones de `/tickingarea`, écrites dans `ticking_areas.json` du monde ;
- événements de `/mobevent`, écrits dans `mob_events.json` du monde ;
- verrous de `/inputpermission`, piles de `/fog`, caméra active de chaque joueur, structures en
  mémoire.

## Données relevées

| Fichier | Contenu | Produit par |
|---|---|---|
| `data/bds_available_commands.json` | catalogue des commandes | `scripts/dev/bds_commands.py <capture>` |
| `data/command_strings_en_us.json` | textes anglais des réponses `commands.*` | `scripts/dev/bds_commands.py --lang <en_US.lang>` |
| `data/command_names.json` | nom anglais des items, traduction des blocs, effets, enchantements, anciens noms de blocs, états par défaut | `scripts/dev/bds_command_names.py` (suites `names`, `names2`, `names3` et `blocknames` jouées sur BDS) |
| `data/entity_events.json`, `data/fog_ids.json` | événements des entités, brouillards vanilla | `scripts/extract_command_data.py` (bedrock-samples) |

Les formats des paquets envoyés par les commandes de présentation (`CameraInstruction`,
`CameraPresets`, `CameraShake`, `PlayerFog`, `SetHud`, `AnimateEntity`, `ClientboundControlSchemeSet`,
`CameraAimAssist`, `NpcDialogue`, `ShowStoreOffer`, `LevelEventGeneric`) viennent des schémas Mojang,
croisés avec gophertunnel et les captures de BDS ; ils sont dans
`crates/mc-rs-proto/src/packets/presentation.rs`. Le serveur envoie `CameraPresets` au spawn, avec les
six préréglages de BDS.

## Tests

- Tests unitaires du moteur dans `mc-rs-command` (analyse, sélecteurs, coordonnées, intervalles).
- Tests fonctionnels dans `commands/tests.rs` : chaque ligne passe par `engine::run_line` sur le
  serveur simulé de `test_runtime.rs`, et la réponse attendue est celle de BDS (message, paramètres,
  nombre de réussites, paquets envoyés).
- Comparaison avec BDS : `bds-capture parity` joue les mêmes commandes sur BDS et sur mc-rs avec un
  bot et compare les `CommandOutput` et les paquets.

## Limites connues

Chaque limite porte un commentaire `shortcut:` dans le code ; `git grep -n 'shortcut:'
crates/mc-rs-server/src/commands` les liste.

- Les blocs de commande exécutent des commandes directes dans les chunks chargés à quatre chunks
  ou moins d’un joueur du monde normal. Un bloc ne peut ni déléguer une commande ni appeler un plugin.
  Il ne dispose d’aucun droit d’administration. Les wagonnets de commande et les délais de chaîne restent à couvrir.
- `/place` prend en charge les chambres des épreuves, les ruines de sentier, leurs pools jigsaw,
  l’arbuste rouge et le champignon biscornu. Les règles de génération restent à ajouter.
- `/gametest` répond avec un registre vide. `/script` mesure les événements natifs sans exécuter
  JavaScript. Le débogueur reste fermé.
- `/editor-allowlist reload` recharge la liste en mémoire. Le mode Éditeur reste à intégrer.
- `/reloadpacketlimitconfig` valide les groupes de `packetlimitconfig.json` avant de remplacer
  les limites actives. En cas d’erreur, les compteurs et les limites restent en place.
- Avec NetherNet actif, la console peut consulter, enregistrer ou supprimer la clé du serveur
  avec `serveridentity`. Une suppression ne change l’identité qu’au redémarrage.
- `/summon` ne crée que des mobs : bateaux, wagonnets, TNT, supports d'armure, éclairs et projectiles
  répondent `commands.summon.failed`.
- `/event` reconnaît les événements de la définition de l'entité sans appliquer leurs groupes de
  composants ; `/effect` ne s'applique qu'aux joueurs ; `/ride` ne fait monter que des joueurs.
- Les conteneurs de blocs (coffres…) ne sont pas lisibles par `/loot` et `hasitem`.
- Onze anciens noms de blocs sont refusés : `grass`, `fence`, `tripwire`, `double_plant`, cinq
  dalles doubles et deux coraux (`coral_fan`, `coral_fan_hang2`). BDS les accepte sans renvoyer
  d'`UpdateBlock`, ou y laisse de l'eau : le bloc posé n'a pas été relevé. Un état écrit sur un
  ancien nom est lu comme un état du bloc actuel.
- `/structure` n'enregistre pas les entités, ne tourne pas les états des blocs (direction, axe) et ne
  pose pas la seconde couche (eau des blocs immergés).
- `/dialogue` ne connaît pas les scènes des packs. Le serveur n'envoie pas `CameraAimAssistPresets` au spawn.
  `/camera`, `/camerashake` et `/hud` sont mesurées contre BDS 1.26.70.3 par la suite `camera`
  ([`38-PARITE-BDS.md`](38-PARITE-BDS.md), « Caméra et interface »).
- `/playsound` reprend la portée d'écoute de Java (16 blocs, multipliée par le volume au-delà de 1).
- `/locate structure` ne trouve que les structures placées sur la grille de BDS.
- Commandes de niveau 4 (`/setmaxplayers`, `/save query`, `/permission list`) : BDS les refuse au
  joueur, leurs réponses de console n'ont pas été relevées ; `/changesetting allow-cheats` est
  accepté sans effet, `/permission set … visitor` vaut `member`.
- `/help` liste aussi les 18 commandes propres à mc-rs (`ban`, `status`, `timings`, `version`…) :
  43 pages contre 40 chez BDS.
- `/reload all` ne change à chaud que le MOTD et le nombre de joueurs maximum.
