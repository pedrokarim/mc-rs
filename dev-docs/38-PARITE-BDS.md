# Parité avec BDS : tests différentiels

Un même scénario (connexion, déplacements, actions du joueur, commandes) est joué par le même bot contre BDS
1.26.66.1 et contre mc-rs, sur un monde neuf de même graine et de mêmes réglages. Les paquets reçus sont
normalisés puis comparés champ par champ ; chaque harnais réussit ou échoue. Le tableau en fin de page est
écrit par l'outil, il ne se modifie pas à la main.

## Lancer

Prérequis : une copie de BDS à soi dans `run/bds/` (jamais celle de `.reference/`), le binaire de mc-rs en
release, `bds-capture` construit (voir [`scripts/dev/bds_capture/README.md`](../scripts/dev/bds_capture/README.md))
et le jeton Xbox de `bds-capture` (première connexion : code à saisir sur https://www.microsoft.com/link).

```powershell
cargo build --release -p mc-rs-server
cd scripts\dev\bds_capture; $env:GOARCH = "amd64"; go build -o bds-capture.exe .; cd ..\..\..
scripts\dev\bds_capture\bds-capture.exe parity
```

Sans option, toutes les suites de `scripts/dev/bds_capture/harnesses/` sont jouées (une vingtaine de minutes)
et le tableau ci-dessous est réécrit. `-only commandes,mobs/cochons-errants` ne joue que des suites ou des
harnais ; le rapport va alors dans `run/parity/results/rapport.md`, pour ne pas écraser le tableau complet avec
un résultat partiel. Autres options : `bds-capture parity -h` (ports, chemins des serveurs, fichier du
rapport).

Ports : mc-rs 19145, BDS 19150 et 19151 (IPv6), 19152 pour la découverte NetherNet de BDS. Le monde de chaque
serveur s'appelle `parity` et est recréé à chaque suite : `run/bds/worlds/parity/`, `run/parity/worlds/parity/`.
Deux bancs lancés en même temps sur la machine doivent prendre des ports distincts (`-mcrs-port`, `-bds-port`,
`-bds-port6`, `-bds-udp`), sinon deux serveurs se disputent le même port UDP.

Pour chaque suite, `run/parity/results/<suite>/` garde de quoi rejouer l'analyse sans relancer les serveurs :

- `bds_s2c.bin`, `mcrs_s2c.bin` (et `_c2s.bin`) : tous les paquets reçus et envoyés, à décoder avec
  `bds-capture decode -typed` ;
- `bds_<harnais>.jsonl`, `mcrs_<harnais>.jsonl` : les paquets de la fenêtre de chaque harnais, normalisés
  (`bds_login.jsonl` pour la connexion) ;
- `bds_windows.json` : début et fin de chaque fenêtre, en millisecondes depuis la connexion ;
- `bds.log`, `mcrs.log` : la sortie des deux serveurs.

## Déroulement d'une suite

1. Les deux serveurs démarrent en parallèle sur un monde neuf : graine, générateur, mode de jeu et difficulté
   de la suite (`world`), triche permise, joueurs opérateurs, distance de vue 6, chunks calculés par le
   serveur (`client-side-chunk-generation-enabled=false` chez BDS, qui envoie alors des `LevelChunk` vides et
   répond aux `SubChunkRequest` du bot).
2. Le bot se connecte à BDS (NetherNet), joue la mise en place (`setup`) puis chaque harnais ; ensuite il se
   connecte à mc-rs (RakNet, après un `op` à la console) et rejoue exactement la même chose.
3. La fenêtre d'un harnais va de sa première étape à la fin de son attente (`settle`, 1 s par défaut). La
   fenêtre `login` va de la connexion à 3 s après l'apparition.
4. Les deux serveurs sont arrêtés (mc-rs est tué après 3 s : sa sauvegarde d'arrêt prend une trentaine de
   secondes et ne sert à rien ici).

Le bot envoie un `PlayerAuthInput` toutes les 50 ms, comme un client immobile. Après son apparition, il annonce la fin de l'écran de chargement (`ServerBoundLoadingScreen`) comme le vrai client : sans elle, BDS ignore ses clics sur les blocs et ses demandes de pile. Une commande part en
`CommandRequest` avec un UUID tiré du nom de la suite, du harnais et du rang de l'étape : il est le même pour
les deux serveurs, et l'UUID renvoyé dans `CommandOutput` se compare tel quel. Après une commande, le bot
attend la réponse (`CommandOutput`, ou à défaut un `Text` dans les 3 s) puis 300 ms de silence ; une commande
sans aucune réponse devient un écart du harnais.

## Normalisation

Avant comparaison, ce qui change d'une session à l'autre est remplacé :

- identifiants d'entité : `$self` pour le joueur, `$entity` pour les autres (le type reste visible dans
  `AddActor`) ;
- états de blocs : le hash réseau de BDS et l'indice de palette de mc-rs deviennent le même texte,
  `minecraft:stone_slab[minecraft:vertical_half="bottom"]`, d'après `canonical_block_states.nbt` ;
- identifiants de pile d'items (`StackNetworkID`) : `$stack` ;
- nom, XUID et identité du joueur : `$player`, `$xuid`, `$uuid` (le pseudo du compte Xbox n'apparaît pas
  dans les rapports) ;
- `PlayFabID` : `$playfab` (identifiant du compte chez BDS, valeur envoyée par le client chez mc-rs).

Deux lancements donnent les mêmes verdicts (six lancements comparés le 4 décembre 2026, puis deux de
plus après le passage de `main` à 20 ticks de jeu réels par seconde). Trois cellules peuvent changer de l'un à l'autre : les fréquences des harnais `rate`, puisque l'IA des mobs tire au hasard
chez BDS comme chez mc-rs ; le nombre d'écarts de `chunks/surface`, la surface de mc-rs changeant sur
quelques colonnes en bordure de chunk ; et une fois sur cinq, un écart de plus dans l'ordre des paquets de
`connexion/paquets-de-connexion`, que les détails tronqués n'ont pas permis d'identifier.

Les nombres à virgule sont égaux à 0,001 près, sauf `tolerance` dans le harnais.

## Ajouter un harnais

Un fichier JSON par suite dans `scripts/dev/bds_capture/harnesses/`, joué dans l'ordre des noms de fichiers.
Un champ inconnu est une erreur (faute de frappe repérée tout de suite). Exemple :

```json
{
  "suite": "commandes",
  "description": "Commandes courantes lancées par le joueur.",
  "world": {"seed": 4817747595384169343, "generator": "noise", "gamemode": "survival", "difficulty": "normal"},
  "setup": [
    {"console": "gamerule doDaylightCycle false"},
    {"command": "/tp @s 0.5 200 0.5"},
    {"wait_chunks": 2}
  ],
  "harnesses": [
    {
      "name": "time-set",
      "domain": "commandes",
      "description": "Réponse au joueur et horloge envoyée au client.",
      "steps": [{"command": "/time set 1000"}],
      "compare": [{"packets": ["CommandOutput", "Text"]}, {"packets": ["SetTime", "SyncWorldClocks"]}]
    }
  ]
}
```

`world` est facultatif (valeurs ci-dessus par défaut ; `generator` vaut `noise` ou `flat` ; `transport` vaut
`raknet` pour un BDS en RakNet, seul transport où il accepte un joueur sans compte Xbox, NetherNet sinon). Le
`setup` est joué avant les harnais et n'est pas comparé.

Étapes (une action par entrée) :

| Étape | Effet |
|---|---|
| `{"console": "…"}` | commande à la console du serveur (sortie non comparée) ; celles qui ouvrent la mise en place partent avant la connexion du bot |
| `{"command": "/…"}` | commande du joueur, avec attente de la réponse |
| `{"wait": "2s"}` | attente (durée Go) |
| `{"wait_chunks": 2}` | attente des chunks autour du joueur, rayon en chunks |
| `{"break": [x, y, z], "face": 1, "ticks": 20}` | cassage maintenu `ticks` ticks (0 en créatif) |
| `{"place": [x, y, z], "face": 1}` | clic de l'item tenu sur la face du bloc |
| `{"use": [x, y, z], "face": 1}` | même clic joint au `PlayerAuthInput` (`ItemInteractionData`) après 150 ms de regard vers la face ; BDS n'ouvre un conteneur ou un poste que par cette voie |
| `{"hotbar": 0}` | slot tenu |
| `{"respawn": true}` | demande de réapparition après la mort |
| `{"stack": [actions]}` | demande de pile jointe au `PlayerAuthInput` suivant, avec attente de sa réponse (3 s) |
| `{"close": true}` | fermeture de la fenêtre ouverte par le joueur (`ContainerClose`) et attente de la confirmation |
| `{"open_inventory": true}` | touche d'inventaire (Interact) et attente du ContainerOpen ; BDS refuse les demandes de pile sur l'inventaire tant qu'il est fermé |
| `{"crafter_slot": [x, y, z, case, 1]}` | case d'un crafteur désactivée (1) ou activée (0) |
| `{"fall": true}` | chute du joueur, gravité du client appliquée à chaque `PlayerAuthInput` jusqu'au premier bloc plein |
| `{"eat": true}` | repas : clic dans le vide, 1,7 s d'usage, puis second clic dans le vide qui le termine (PMMP `consumeHeldItem`), sauf si le serveur l'a déjà terminé (`CompletedUsingItem`, BDS au bout de 32 ticks) |
| `{"attack": "minecraft:zombie"}` | coup sur l'entité de ce type la plus proche : regard, survol (`Interact`), puis transaction d'attaque |
| `{"reconnect": "2s"}` | déconnexion, pause, reconnexion du même compte ; les paquets suivants restent dans la même fenêtre |
| `{"restart": true}` | `stop` à la console, attente de la fin du processus, relance sur le même monde, reconnexion |
| `{"player2": {étape}}` | étape jouée par « Survivant2 », second joueur hors ligne connecté à sa première étape ; seuls les paquets du premier joueur sont comparés |
| `{"chat": "…"}` | message de chat du joueur |
| `{"look": [30, 0]}` | regard [tangage, lacet] en degrés, tangage positif vers le bas |
| `{"use_air": true}` | clic dans le vide avec l'objet tenu, dans le `PlayerAuthInput` suivant (début de tension d'un arc) |
| `{"release": true}` | relâchement de l'objet en usage (`ReleaseItem`, tir de l'arc) |

Actions d'une demande de pile (mêmes noms que dans les scénarios de `bds-capture scenario`) : `place` et `take`
(`src` et `dst` en `[conteneur, case]`, `count`, `stack` à -1 pour l'objet créé par la même demande, `dst_stack` à 0
quand la destination a été vidée plus tôt dans la demande), `consume`, `drop` (objet jeté au sol) et `destroy` (`src`, `count`), `craft_recipe`
(`recipe`, ou `recipe_name` : nom d'une recette de `CraftingData` ou UUID d'une recette multiple ; `trade` : rang de
l'option du dernier `PlayerEnchantOptions`), `craft_optional` (`text` : nom saisi à l'enclume), `craft_grindstone`
(`cost`), `craft_loom` (`text` : motif), `beacon_payment` (`primary`, `secondary`), `craft_results`. Les conteneurs
sont ceux de `ContainerEnumName` dans le schéma Mojang (28 pour la barre d'outils, 29 pour l'inventaire, 60 pour la
sortie créée). Le bot applique ses gestes à son modèle d'inventaire dès l'envoi de la demande, comme le client, puis
les quantités de la réponse ; un refus rend l'inventaire d'avant. BDS ne renvoie pas d'`InventorySlot` pour ce que le
client a prédit, PMMP non plus (`addTransactionPredictedSlotChanges`), et mc-rs depuis le 4 décembre 2026.

Un `/tp` en hauteur se fait au-dessus d'un sol déjà posé : BDS simule la chute du joueur (`CorrectPlayerMovePrediction`)
et le bot le suit, mc-rs le laisse en l'air. Une plateforme remplie après la téléportation laisse le joueur de BDS
130 blocs plus bas, hors de portée des blocs à cliquer.

Observations (`compare`, une par entrée) :

| Observation | Compare |
|---|---|
| `"packets": [noms]` | les paquets de ces types reçus pendant la fenêtre, noms gophertunnel |
| `"rate": true` avec `packets` | leur fréquence par seconde et par entité, à `tolerance` près (relative) |
| `"blocks": {"from": […], "to": […]}` | les états de blocs d'une région, d'après les chunks reçus |
| `"surface": {…}` | le premier bloc non vide de chaque colonne, de `to.y` vers `from.y` |
| `"biomes": {…, "step": 4}` | les biomes d'une région |
| `"inventory": true` | l'inventaire du joueur en fin de fenêtre |
| `"attributes": ["minecraft:health"]` | les derniers attributs reçus (`["*"]` pour tous) |
| `"position": true` | la position du joueur en fin de fenêtre |

Options des observations de paquets : `fields` (chemins gardés, `*` pour tout élément d'une liste), `ignore`
(chemins retirés), `where` (filtre sur une valeur normalisée, par exemple `{"EntityRuntimeID": "$self"}`),
`within` (paquets dont le champ `Position` est dans une région `from`/`to`, pour écarter les mises à jour
aléatoires du monde loin de l'action),
`actor_type` (paquets des entités d'un type, d'après les `AddActor` reçus ; `minecraft:item` pour les objets au sol, d'après les `AddItemActor`), `window` (`login` pour la
connexion), `each` (chaque élément d'une liste du paquet devient une valeur, par exemple `Commands`),
`names` (ordre des types de paquets, contenu ignoré) et `order` : `sequence` (défaut, même suite),
`any` (même ensemble, ordre libre), `set` (valeurs distinctes, l'écart liste ce qui n'est que d'un côté),
`first`, `last`, `count`.

Un harnais doit pouvoir échouer : avant de le garder, le voir échouer au moins une fois, sur un écart réel ou
provoqué (valeur changée dans mc-rs, ou champ comparé volontairement faux). Un écart qui relève d'un autre
chantier, ou un choix assumé, s'écrit dans `known` (domaine et raison) : il reste compté comme échec, avec
l'explication à côté.

Après un ajout, relancer au moins la suite concernée (`-only`), puis toutes les suites pour réécrire le
tableau, et vérifier que deux lancements donnent le même tableau.

## Constats

### Mouvement des mobs

BDS 1.26.66.1 n'envoie que des `MoveActorDelta` pour un mob qui marche : environ 9 par seconde et par cochon
(un paquet par tick de jeu tant qu'il bouge), avec seulement les coordonnées et les angles qui ont changé
(surtout X et Z), au sol, sans `SetActorMotion`. mc-rs envoyait un `MoveActorAbsolute` et un `SetActorMotion`
à chaque tick serveur où le mob bougeait (100 ticks par seconde), soit 14 de chaque par seconde et par cochon
sur la même fenêtre, et plus de 60 au pire.

`crates/mc-rs-server/src/mob_network.rs` envoie le mouvement des mobs au tick de jeu, en `MoveActorDelta`
réduit aux champs changés, avec l'intervalle de BDS selon la distance au joueur (1 tick sous 16 blocs, 5
au-delà de 48) et un seul lot par joueur ; une téléportation part avec `ForceMove`. Mesures et méthode :
[`18-MOB-AI.md`](18-MOB-AI.md). Les items et les flèches passent par
`entity_moves.rs`, venu de `main`, qui envoie lui aussi une fois par tick de jeu, en `MoveActorAbsolute` et
`SetActorMotion` : ils ne sont pas encore comparés à BDS. Harnais : `mobs/cochons-errants`.

### Réponses des commandes

BDS répond à chaque commande d'un joueur par un `CommandOutput` (type `alloutput`, origine de la requête
renvoyée) qui porte des clés de traduction et leurs paramètres, et envoie au joueur visé un `Text` JSON
(`rawtext`) pour `/tp`, `/gamemode` et `/give`. mc-rs répondait en texte anglais (`Text` brut). Toutes les
commandes passent maintenant par le moteur typé de `crates/mc-rs-server/src/commands/`, qui répond comme BDS :
`CommandOutput` pour une commande reçue par `CommandRequest`, texte anglais tiré de
`data/command_strings_en_us.json` pour la console et RCON (voir
[`12-COMMAND-SYSTEM.md`](12-COMMAND-SYSTEM.md)).

Corrigés en même temps : `/effect @s` (le sélecteur n'était pas lu), `/xp` (syntaxe de PMMP et de vanilla,
`/xp 10` et `/xp 3L`), le filtre `type=!player` des sélecteurs.

### Horloge du monde

BDS n'envoie plus aucun `SetTime`. L'heure passe par `SyncWorldClocks` (identifiant 344) : l'état de
l'horloge de l'Overworld avant `StartGame`, le registre complet (horloge `minecraft:overworld` et ses six
marqueurs, période 24 000) après `ItemRegistry`, puis l'état seul toutes les 256 ticks de jeu (12,8 s) et à
chaque `/time`. L'horloge n'est jamais marquée en pause, même avec `doDaylightCycle` à faux. Les
identifiants sont le hash FNV-1 64 bits du nom. Code : `crates/mc-rs-server/src/world_clock.rs` ; format
croisé entre gophertunnel (`protocol/clock.go`) et CloudburstProtocol (`SyncWorldClocksSerializer_v944`),
tailles vérifiées sur les paquets de BDS (14 et 237 octets). mc-rs ignorait aussi `gamerule doDaylightCycle`
et `doWeatherCycle` lancés en jeu : la boucle du monde les lit désormais.

### Autres écarts corrigés

- `/weather` : BDS envoie des `LevelEvent` à la position (0, 0, 0) : pluie 3001 (donnée 65 535), orage 3001
  puis 3002, beau temps 3003 puis 3004 (donnée 0). mc-rs n'en envoyait aucun.
- `/tp` : `MovePlayer` en mode téléportation avec la position des yeux à 1,62 au-dessus des pieds, `OnGround`
  faux, cause 3 (commande) et type d'acteur source 1. mc-rs envoyait la position des pieds.
  Sans le verrou de PMMP (`InGamePacketHandler`, `forceMoveSync`), les `PlayerAuthInput` encore en route
  avec l'ancienne position faisaient lire à mc-rs une chute de 120 blocs, mortelle. Le verrou
  (`Connection::stale_teleport_input`) écarte ces paquets avant que la position soit remplacée : placé
  après, il laissait l'anti-vol prendre le mouvement suivant, à la destination, pour un saut de 130 blocs
  et renvoyer le joueur en arrière. La hauteur des yeux passe de 1,621 (PMMP) à 1,62 (BDS).
- Point de réapparition : `/spawnpoint @s 0 200 0` donne chez BDS un `Respawn` en (0,5 ; 201,62 ; 0,5),
  centre du bloc et hauteur des yeux ; mc-rs gardait (0 ; 200 ; 0). Les deux `Respawn` portent
  l'identifiant 0 chez BDS.
- Réapparition : au `Respawn` du client (état 2), BDS répond par un `Respawn` à l'état 0 au bloc des pieds
  (0 ; 200 ; 0), puis à l'état 1 à la position des yeux. mc-rs n'envoyait que le second.
- Connexion : BDS envoie après le registre des horloges `SetDifficulty`, `SetCommandsEnabled` et
  `GameRulesChanged` (toutes les règles), puis `SetHealth` juste avant `PlayStatus(PlayerSpawn)`. mc-rs ne les
  envoyait pas. Il calculait aussi les capacités de connexion avant de savoir que le joueur était opérateur
  (`CommandPermissions` 0 et `PlayerPermissions` 1, contre 1 et 2 chez BDS).
- `/kill` sur un joueur : BDS diffuse `death.attack.generic` (Text de type 2, paramètre : le nom), puis
  l'animation de mort et `Respawn`. mc-rs téléportait le joueur au spawn avec « You died! » ; il suit
  maintenant PMMP (`KillCommand`, dégâts `SUICIDE`), ce que le harnais `joueur/mort` vérifie.
- `/give` : avec 5 diamants en poche, 70 de plus donnent chez BDS une pile de 64 et une de 11. mc-rs
  complétait la première pile et perdait le reste (`PlayerInventory::add_item`, repris de PMMP
  `BaseInventory::addItem`).
- Drapeaux du joueur : BDS envoie les bits 19, 35, 48 et 49, sans `CAN_SHOW_NAMETAG` (14).
- Un `MobEffect` (avant le système d'effets) et les synchronisations d'inventaire de `/enchant` et
  `/replaceitem` étaient chiffrés deux fois : le client perdait la connexion au premier `/effect`.

### Limites du banc

- Le bot joue le client comme `scenario.go` : il acquitte chaque `MovePlayer` par le drapeau
  `HandledTeleport` du `PlayerAuthInput` suivant (sinon BDS ignore ses actions), se tourne vers la face
  visée avant de poser ou de casser, et attend le `Respawn` à l'état 1 avant d'envoyer `PlayerAction`
  Respawn (BDS ignore celui qui arrive plus tôt).
- BDS ne pose ni ne casse les blocs du bot, et ne fait pas vivre son joueur (poison, faim), tant que le
  bot ne joue pas toute la séquence du client relevée par `block_session.go` : fin de l'écran de
  chargement (`ServerboundLoadingScreen`), réponse au `Respawn` de connexion, `MobEquipment` de l'objet
  tenu avant chaque pose ou cassage. Le bot la joue depuis le 4 décembre 2026.
- BDS fait vivre le joueur au rythme des `PlayerAuthInput` qu'il reçoit. Le bot en envoie 20 par seconde
  comptés depuis le départ, et rattrape les tops sautés quand la machine est chargée ; à 10 par seconde,
  la faim et le poison avançaient deux fois moins vite chez BDS que chez mc-rs.
- BDS refuse les demandes de pile sur l'inventaire du joueur tant que celui-ci n'est pas ouvert
  (statuts 49 et 50, `FailedToValidateSrcSlot` et `FailedToValidateDstSlot`) : la suite `inventaire`
  l'ouvre d'abord.
- Jusqu'au 4 décembre 2026, l'arbre typé écrasait toutes les clés numériques d'une map
  (`<uint64 Value>`) : les métadonnées d'entité n'étaient comparées que sur une valeur tirée au hasard, et
  `metadonnees-joueur` réussissait à tort.

### Scénarios de `bds-capture scenario`

Les demandes de pile des scénarios de `scripts/dev/bds_capture/scenario.go` et celles de l'étape `stack` du
banc sont construites par la même fonction, `buildStackRequest`. Les autres actions des scénarios (interaction
avec une entité, attaque, véhicule) ne sont pas encore reprises dans le banc.

## Partie de survie (agent `survival`)

Sept suites jouent une partie de survie de bout en bout, des premières bûches au Nether, contre BDS puis contre
mc-rs. Elles se rejouent d'une commande :

```powershell
scripts\dev\bds_capture\bds-capture.exe parity -only survie-outils,survie-vie,survie-blocs,survie-combat,survie-nether,survie-sauvegarde,survie-deux-joueurs
```

| Suite | Fichier | Ce que fait le joueur |
|---|---|---|
| `survie-outils` | `30-survie-outils.json` | bûches cassées à la main, planches, établi, bâtons, pioches en bois, en pierre et en fer, four et cuisson du fer |
| `survie-vie` | `31-survie-vie.json` | faim et repas, chute de 10 blocs, régénération, noyade, lave, feu, mort, objets et XP lâchés puis ramassés |
| `survie-blocs` | `32-survie-blocs.json` | coffre, porte, torche, lit (nuit sautée, réapparition au lit), seaux d'eau et de lave, blé, pêche |
| `survie-combat` | `33-survie-combat.json` | plastron porté, zombie et squelette frappés à l'épée de fer, coups du zombie, usure |
| `survie-nether` | `34-survie-nether.json` | cadre d'obsidienne, briquet, passage au Nether et retour |
| `survie-sauvegarde` | `35-survie-sauvegarde.json` | déconnexion puis reconnexion, arrêt puis relance du serveur : inventaire, armure, santé, faim, XP, effet, point de réapparition, coffre et bloc posé |
| `survie-deux-joueurs` | `36-survie-deux-joueurs.json` | second joueur hors ligne : arrivée, chat, déplacement, coups à l'épée et à mains nues, pain lâché et ramassé |

Le bot se connecte à mc-rs en RakNet, seul transport de mc-rs au 5 décembre 2026 ; le client 1.26.65 ne
passe que par NetherNet. Une suite réussie ne dit donc rien de ce que verra le vrai client tant qu'un bot ne
s'est pas connecté à mc-rs en NetherNet.

Les étapes propres à ces suites (`fall`, `eat`, `attack`, `reconnect`, `restart`, `player2`, `chat`) sont dans
le tableau des étapes, plus haut. Le bot suit les entités (`AddActor`, `AddPlayer`, mouvements), répond à
`ChangeDimension` comme le client (écran de chargement avec l'identifiant reçu, puis `PlayerAction` de fin de changement de dimension) et retient
l'identifiant de pile des objets que le serveur annonce par `InventoryTransaction` (objets ramassés, `/give`) :
sans lui, BDS refuse la demande de pile suivante (statut 49).

Contraintes de BDS dont les suites tiennent compte :

- un craft multiple (`times` 3) est refusé (statut 51) : une demande par craft, comme le client qui clique
  plusieurs fois sur le résultat ;
- une recette inconnue ferme la connexion : les noms viennent de `data/recipes/bds.json`
  (`minecraft:WorkBench_recipeId` pour l'établi, `minecraft:Chest_recipeId` pour le coffre) ;
- les objets d'un bloc cassé tombent au hasard autour de lui : les blocs à casser sont posés au-dessus de la
  tête du joueur, dans un puits de verre, pour que tout soit ramassé sans bouger ;
- le bot suit les corrections de position de BDS, mais n'applique pas le recul que mc-rs envoie
  (`SetActorMotion`) : un harnais qui suit un coup reçu replace le joueur par `/tp` ;
- BDS n'accepte un joueur sans compte Xbox qu'en RakNet : `survie-deux-joueurs` passe BDS en
  `transport=raknet` (`"world": {"transport": "raknet"}`).

### Écarts de survie corrigés dans mc-rs

- Chute : 10 blocs coûtaient 8 points, 7 chez BDS. La distance, somme de déplacements en `f32`, valait
  10,000 001 et `ceil` arrondissait au point suivant ; elle est arrondie au millième avant (`fall_damage`).
- Arrêt : après `stop`, le serveur sauvegardait puis ne se terminait jamais, la lecture de la console
  (`tokio::io::stdin`) bloquant l'arrêt du runtime. Il sort maintenant du processus une fois tout sauvegardé.
- Sauvegarde du joueur : l'XP, la saturation, l'épuisement, les effets, le feu et la réserve d'air étaient
  perdus à la reconnexion. Ils sont sauvegardés et relus comme PMMP (`Human::saveNBT`, `Living::saveNBT`) ;
  les effets repartent au client à son apparition.
- Lit : les messages (« trop loin », point de réapparition fixé…) partent en message objet,
  `{"rawtext":[{"text":"§7"},{"translate":"tile.bed.tooFar"}]}`, comme chez BDS (`sleep::bed_message`).
- Objets-blocs : le lit, les portes et les panneaux suspendus portaient un état de bloc dans l'inventaire et le
  contenu créatif. BDS n'en donne à aucun objet d'identifiant 256 ou plus, ni aux portes et panneaux suspendus
  (`inventory::is_block_item`).
- Portail du Nether : les blocs de portail allumés avaient `portal_axis="unknown"` ; ils prennent l'axe de
  leur cadre, et la détection du joueur dans le portail lit le nom du bloc. Le briquet s'use d'un point en
  allumant un portail, comme en allumant un feu.
- `/give` d'un objet usable : `Damage` écrit dans le NBT même à 0, comme BDS ; un lit ou une porte donné par
  `/give` ne porte plus d'état de bloc.
- Usure : `wear_held_tool` ne visait que les outils à niveau ; le briquet ne s'usait jamais.
- Chat : le message part à tous les joueurs, l'auteur compris et sans limite de distance (il passait par les
  diffusions de proximité, auteur exclu), avec `§r` après le nom de l'auteur comme chez BDS. Les messages
  d'arrivée et de départ (`§e%multiplayer.player.joined`, `§e%multiplayer.player.left`) sont envoyés, comme
  PMMP (`Player::onPostJoin`, `onPostDisconnect`).

### Écarts de survie restants

Chaque harnais qui échoue encore porte son explication dans `known`. Par chantier :

- Effets (chantier parity, corrigé sur la branche `agent/parity`, pas encore dans `main`) : l'effet Faim coûte
  20 fois trop d'épuisement ; `faim-et-repas`, `regeneration`, et la faim de `survie-sauvegarde` en dépendent.
  Les `InventorySlot` envoyés après une demande de pile acceptée faussent le modèle d'inventaire du bot (`four`).
- Mobs (chantier mobs) : le zombie invoqué perd des points sans être frappé, meurt avant le sixième coup (BDS
  survit aux six) ; le squelette ne reçoit aucun coup ; usure de l'épée et du plastron en conséquence.
- Dimensions (chantier dimensions) : `PlayStatus` 3 envoyé après `ChangeDimension`, absent chez BDS.
- Commandes : `/damage` use le casque chez mc-rs, pas chez BDS.
- Lit : la réapparition se fait au-dessus de la tête du lit ; BDS cherche une place libre autour, dans un ordre
  que ni dragonfly ni Java ne reproduisent ici (case (-1, 200, 3) pour un lit en (-2, 200, 2) orienté à l'ouest) ;
  il faut le mesurer sur BDS.
- Liquides : l'eau versée reste `flowing_water` une fois l'écoulement fini (BDS la repasse en `water`), et
  l'écoulement s'arrête plus tôt que chez BDS.
- Porte et coffre : BDS n'envoie pas au joueur qui l'actionne l'ouverture de la porte, et renvoie deux fois le
  bloc du coffre ; mc-rs suit PMMP.
- Repas : BDS termine le repas lui-même au bout de 32 ticks (`CompletedUsingItem`) ; mc-rs attend le second
  clic du client, comme PMMP.
- Effets à la reconnexion : BDS les renvoie en `MODIFY`, mc-rs en `ADD` comme PMMP.
- `point-de-reapparition` : après son redémarrage, BDS fait réapparaître le joueur à sa dernière position et
  non au point fixé par `/spawnpoint` ; mc-rs garde le point, comme PMMP. Cause côté BDS non relevée.
- Hasard : `culture` (stades donnés par la poudre d'os) et `minerais` (0 à 2 points d'XP du charbon) peuvent
  échouer d'un lancement à l'autre.

### Résultats

Lancement complet des sept suites le 5 décembre 2026 (branche `agent/survival`, BDS 1.26.66.1), commande
ci-dessus : 24 harnais réussis sur 47, puis 25 après correction de `mort-et-objets` (ordre de ramassage de deux
sortes d'objets), `survie-vie` relancée seule.

| Suite | Réussis | Échecs expliqués (`known`) |
|---|---|---|
| `survie-outils` | 8 / 10 | `minerais` (hasard de l'XP), `four` (InventorySlot, chantier parity) |
| `survie-vie` | 5 / 7 | `faim-et-repas`, `regeneration` (effet Faim) |
| `survie-blocs` | 2 / 9 | `coffre`, `porte`, `lit-et-nuit`, `reapparition-au-lit`, `seau-d-eau`, `seau-de-lave`, `culture` |
| `survie-combat` | 1 / 5 | les quatre harnais de mobs |
| `survie-nether` | 2 / 4 | `vers-le-nether` (PlayStatus 3), `retour` (dégâts du joueur de BDS au Nether) |
| `survie-sauvegarde` | 2 / 6 | `avant-depart`, `reconnexion`, `redemarrage` (effet Faim, /damage), `point-de-reapparition` |
| `survie-deux-joueurs` | 5 / 6 | `arrivee` (mode de jeu 5 chez BDS, choix assumé) |

Ce qui passe de bout en bout contre BDS : les outils jusqu'à la pioche en fer, chute, noyade, lave, feu,
torche, pêche, armure, cadre et allumage du portail, coffre retrouvé après reconnexion et après redémarrage,
chat, déplacement et coups entre deux joueurs, objet lâché ramassé par l'autre joueur.

`lave` reste fragile chez mc-rs : sur un lancement, le joueur est resté 3 s dans la lave au lieu d'une (la
commande `/tp` de sortie est arrivée deux secondes trop tard), il est mort et les harnais suivants de
`survie-vie` ont échoué en cascade. Cause non trouvée.

## État

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**54 harnais, 26 réussis, 28 échoués.**

### Suite `connexion`

Séquence de connexion et paquets de départ, monde neuf en survie. Fichier : `harnesses/01-connexion.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `paquets-de-connexion` | réseau | **échoué** | ordre des paquets (40 types suivis) : absent de mc-rs : LevelEventGeneric (après ResourcePackStack) (31 écarts) |
| `startgame` | réseau | **échoué** | StartGame : [0].LimitedWorldDepth : BDS = 16, mc-rs = 0 (11 écarts) |
| `item-registry` | réseau | **échoué** | Objets : ordre et contenu du registre d'items repris de dragonfly v0.11.6, différents de ceux de BDS (premier item : minecraft:red_concrete_slab chez BDS, minecraft:acacia_boat chez mc-rs). ItemRegistry : [0].Items[0].Name : BDS = "minecraft:red_concrete_slab", mc-rs = "minecraft:acacia_boat" (4631 écarts) |
| `creative-content` | objets | **échoué** | Objets : contenu créatif repris de dragonfly, groupes et icônes différents de BDS. CreativeContent : [0].Groups[5].Icon.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:wooden_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]" (103 écarts) |
| `crafting-data` | objets | **échoué** | Objets : recettes de PMMP (identifiants numériques, UUID et priorités propres) ; BDS envoie environ deux fois plus de recettes, dont les potions et la forge. CraftingData : [0].ShapedRecipes[0].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1 (13330 écarts) |
| `biome-definitions` | génération | **échoué** | Génération : choix documenté dans connection/spawn.rs, mc-rs n'envoie pas BiomeDefinitionList (une liste vide déconnecte le client) ; la liste complète reste à faire. BiomeDefinitionList : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `commandes-disponibles` | commandes | **échoué** | AvailableCommands : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs (6 écarts) |
| `attributs-initiaux` | réseau | **échoué** | UpdateAttributes : [0].Attributes : 57 élément(s) chez BDS, 17 chez mc-rs (87 écarts) |
| `capacites` | réseau | **échoué** | UpdateAdventureSettings : [0].ShowNameTags : BDS = false, mc-rs = true |
| `liste-des-joueurs` | réseau | **échoué** | PlayerList : [0].Entries[0].BuildPlatform : BDS = 1, mc-rs = -1 (4 écarts) |
| `inventaire-initial` | réseau | **échoué** | InventoryContent : (liste) : 4 élément(s) chez BDS, 6 chez mc-rs (19 écarts) |
| `metadonnees-joueur` | entités | **échoué** | Entités : BDS envoie 73 clés de métadonnées pour le joueur, mc-rs les 13 que PMMP et BDS 1.26.52.3 ont en commun (commit 9983742) ; dans ce SetActorData, BDS n'a pas non plus le drapeau BREATHING (bit 35). SetActorData : [0].EntityMetadata.0 : BDS = 844424930656256, mc-rs = 844459290394624 (67 écarts) |
| `reglages-initiaux` | réseau | réussi |  |

### Suite `chunks`

Contenu des chunks autour de (0, 0) : blocs, surface et biomes, graine 4817747595384169343, générateur « noise » de mc-rs. Fichier : `harnesses/02-chunks.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `surface` | génération | **échoué** | Génération : relief et végétation de mc-rs différents de BDS sur une partie des colonnes. La surface de mc-rs change aussi d'un lancement à l'autre sur quelques colonnes (herbe ou terre en (-16, 7), en bordure de chunk), cause non identifiée : ordre de génération des chunks ou ticks aléatoires avant la mise en place. surface [-16 -64 -16] → [31 319 31] : [1] : BDS = "-16 -15 : y = 68 minecraft:grass_block", mc-rs = "-16 -15 : y = 69 minecraft:short_grass" (1574 écarts) |
| `colonne-0-0` | génération | **échoué** | Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs) et écarts de relief. blocs [0 -64 0] → [15 319 15] : [1] : BDS = "0 -63 0 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 0 minecraft:deepslate[pillar_axis=\"y\"]" (8531 écarts) |
| `biomes` | génération | réussi |  |
| `bedrock` | génération | **échoué** | Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs). blocs [0 -64 0] → [15 -60 15] : [1] : BDS = "0 -63 0 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 0 minecraft:deepslate[pillar_axis=\"y\"]" (658 écarts) |

### Suite `commandes`

Commandes courantes lancées par le joueur (opérateur) : réponse au joueur et effet envoyé au client. Plateforme de pierre en y = 199 autour de (0, 0). Fichier : `harnesses/03-commandes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `time-set` | commandes | réussi |  |
| `time-add` | commandes | réussi |  |
| `time-query` | commandes | réussi |  |
| `time-invalide` | commandes | réussi |  |
| `weather-rain` | commandes | réussi |  |
| `weather-thunder` | commandes | réussi |  |
| `weather-clear` | commandes | réussi |  |
| `gamemode-creative` | commandes | **échoué** | Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client. SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":1} (4 écarts) |
| `gamemode-survival` | commandes | **échoué** | Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client. SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":0} (4 écarts) |
| `give` | commandes | réussi |  |
| `give-empile` | commandes | réussi |  |
| `clear` | commandes | réussi |  |
| `tp` | commandes | réussi |  |
| `setblock` | commandes | réussi |  |
| `fill` | commandes | réussi |  |
| `summon` | commandes | réussi |  |
| `kill` | commandes | réussi |  |
| `effect` | commandes | réussi |  |
| `effect-clear` | commandes | **échoué** | Réseau : le MobEffect de retrait porte chez BDS l'amplificateur, les particules et la durée de l'effet ; mc-rs les met à zéro, comme PMMP (MobEffectPacket::remove). Durée restante ou initiale : le banc ne permet pas de trancher, BDS ne faisant pas vivre le joueur du bot. MobEffect : [0].Amplifier : BDS = 1, mc-rs = 0 (3 écarts) |
| `gamerule` | commandes | réussi |  |
| `gamerule-query` | commandes | réussi |  |
| `difficulty` | commandes | réussi |  |
| `xp` | commandes | réussi |  |
| `xp-niveaux` | commandes | réussi |  |
| `commande-inconnue` | commandes | réussi |  |

### Suite `blocs`

Pose et cassage de blocs par le joueur en survie, sur une plateforme de pierre en y = 199. Fichier : `harnesses/04-blocs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `pose-terre` | blocs | **échoué** | Banc : BDS refuse la pose du bot (terre rendue à l'inventaire, air renvoyé à la place), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, la pose n'est donc pas encore comparée. UpdateBlock : (liste) : 6 élément(s) chez BDS, 1 chez mc-rs (8 écarts) |
| `casse-terre-main-nue` | blocs | **échoué** | Banc : chez BDS la terre n'a pas été posée (pose du bot refusée, voir pose-terre), il n'y a rien à casser. UpdateBlock : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |
| `casse-pierre-pioche` | blocs | **échoué** | Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé. AddItemActor : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |
| `casse-pierre-main-nue` | blocs | **échoué** | Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé. blocs [-3 199 0] → [-3 199 0] : [0] : BDS = "-3 199 0 minecraft:stone", mc-rs = "-3 199 0 minecraft:air" |
| `casse-creatif` | blocs | **échoué** | Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé. blocs [3 199 3] → [3 199 3] : [0] : BDS = "3 199 3 minecraft:stone", mc-rs = "3 199 3 minecraft:air" |

### Suite `joueur`

Attributs, faim, dégâts, mort et réapparition du joueur en survie, sur une plateforme en y = 199. Fichier : `harnesses/06-joueur.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `attributs-au-repos` | réseau | réussi |  |
| `faim-effet` | joueur | **échoué** | Banc : BDS ne fait pas vivre le joueur du bot. Un poison de 5 s ne lui retire aucun point de vie et n'expire pas en 7 s, l'effet de faim ne touche ni la faim ni la saturation. mc-rs applique l'effet comme PMMP (HungerEffect). attributs : [1].Value : BDS = 20, mc-rs = 0 (2 écarts) |
| `degats` | joueur | **échoué** | Joueur : BDS refuse ici /damage @s 5 (commands.damage.failed, santé inchangée) ; cause non identifiée, à relever sur BDS avant de changer mc-rs. CommandOutput, Text : [0].CommandOutput.OutputMessages[0].Message : BDS = "commands.damage.failed", mc-rs = "Damaged 1 player(s) for 5 HP." (9 écarts) |
| `mort` | joueur | réussi |  |
| `reapparition` | joueur | **échoué** | Choix assumé : mc-rs suit PMMP (Player::respawn téléporte le joueur, d'où un MovePlayer) ; BDS n'envoie pas de MovePlayer à la réapparition. MovePlayer : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (2 écarts) |

### Suite `mobs`

Apparition et déplacement des mobs : cochons invoqués dans un enclos en altitude, loin du terrain. Fichier : `harnesses/07-mobs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `apparition-cochon` | entités | **échoué** | Entités : AddActor d'un mob ne porte que la santé chez mc-rs ; BDS envoie neuf attributs (movement, underwater_movement, lava_movement, absorption, luck, friction_modifier, bounciness, air_drag_modifier), dont certaines valeurs viennent de la définition de chaque mob. AddActor : [0].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs (20 écarts) |
| `cochons-errants` | entités | **échoué** | Entités (IA des mobs) : pendant un déplacement, mc-rs envoie comme BDS un MoveActorDelta par tick de jeu, mais ses cochons restent plus longtemps immobiles et ne tournent pas la tête au repos (behavior.random_look_around et look_at_player de vanilla). fréquence MoveActorDelta, MoveActorAbsolute, SetActorMotion : MoveActorDelta : BDS 7.96/s par entité (836 paquets, 5 entités), mc-rs 3.07/s (258 paquets, 4 entités) |

### Détail des écarts

#### `connexion/paquets-de-connexion`

Ordre des paquets de mise en place envoyés de la connexion au spawn, sans chunks ni entités, ni les paquets périodiques (SyncWorldClocks, CurrentStructureFeature) dont la place dépend de l'instant de la connexion.

```text
ordre des paquets (40 types suivis) : absent de mc-rs : LevelEventGeneric (après ResourcePackStack)
ordre des paquets (40 types suivis) : absent de mc-rs : PlayerList (après LevelEventGeneric)
ordre des paquets (40 types suivis) : absent de mc-rs : SetSpawnPosition (après ItemRegistry)
ordre des paquets (40 types suivis) : absent de mc-rs : UpdateAdventureSettings (après SetCommandsEnabled)
ordre des paquets (40 types suivis) : absent de mc-rs : UpdateAbilities (après UpdateAdventureSettings)
ordre des paquets (40 types suivis) : absent de mc-rs : PlayerList (après GameRulesChanged)
ordre des paquets (40 types suivis) : absent de mc-rs : UpdateAbilities (après PlayerList)
ordre des paquets (40 types suivis) : absent de mc-rs : BiomeDefinitionList (après UpdateAbilities)
ordre des paquets (40 types suivis) : absent de mc-rs : PlayerFog (après AvailableActorIdentifiers)
ordre des paquets (40 types suivis) : absent de mc-rs : CameraPresets (après PlayerFog)
ordre des paquets (40 types suivis) : absent de mc-rs : CameraAimAssistPresets (après CameraPresets)
ordre des paquets (40 types suivis) : absent de mc-rs : CameraSpline (après CameraAimAssistPresets)
ordre des paquets (40 types suivis) : en trop chez mc-rs : AvailableCommands (après UpdateAttributes)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAbilities (après UpdateAttributes)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAdventureSettings (après UpdateAttributes)
ordre des paquets (40 types suivis) : en trop chez mc-rs : InventoryContent (après UpdateAttributes)
ordre des paquets (40 types suivis) : en trop chez mc-rs : InventoryContent (après UpdateAttributes)
ordre des paquets (40 types suivis) : absent de mc-rs : CreativeContent (après UpdateAttributes)
ordre des paquets (40 types suivis) : absent de mc-rs : TrimData (après CreativeContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : MobEquipment (après InventoryContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : CreativeContent (après InventoryContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : TrimData (après InventoryContent)
ordre des paquets (40 types suivis) : absent de mc-rs : PlayerHotBar (après InventoryContent)
ordre des paquets (40 types suivis) : en trop chez mc-rs : PlayerList (après CraftingData)
ordre des paquets (40 types suivis) : absent de mc-rs : AvailableCommands (après CraftingData)
… 6 écart(s) de plus
```

#### `connexion/startgame`

Champs de StartGame, hors identifiants, graines et heure du monde propres à chaque session, position de départ (BDS attend que le client trouve le sol, y = 32 769) et choix assumé des indices de blocs séquentiels de mc-rs.

```text
StartGame : [0].LimitedWorldDepth : BDS = 16, mc-rs = 0
StartGame : [0].LimitedWorldWidth : BDS = 16, mc-rs = 0
StartGame : [0].MSAGamerTagsOnly : BDS = true, mc-rs = false
StartGame : [0].NewNether : BDS = false, mc-rs = true
StartGame : [0].PlatformBroadcastMode : BDS = 0, mc-rs = 4
StartGame : [0].PlayerGameMode : BDS = 5, mc-rs = 0
StartGame : [0].PlayerPermissions : BDS = 2, mc-rs = 1
StartGame : [0].ServerAuthoritativeInventory : BDS = true, mc-rs = false
StartGame : [0].UserDefinedBiomeName : BDS = "minecraft:plains", mc-rs = ""
StartGame : [0].WorldSeed : BDS = 4817747595384169343, mc-rs = 0
StartGame : [0].XBLBroadcastMode : BDS = 0, mc-rs = 4
```

#### `connexion/item-registry`

Liste des items (ItemRegistry).

Écart connu : Objets : ordre et contenu du registre d'items repris de dragonfly v0.11.6, différents de ceux de BDS (premier item : minecraft:red_concrete_slab chez BDS, minecraft:acacia_boat chez mc-rs).

```text
ItemRegistry : [0].Items[0].Name : BDS = "minecraft:red_concrete_slab", mc-rs = "minecraft:acacia_boat"
ItemRegistry : [0].Items[0].RuntimeID : BDS = -1220, mc-rs = 382
ItemRegistry : [0].Items[1].Name : BDS = "minecraft:bow", mc-rs = "minecraft:acacia_button"
ItemRegistry : [0].Items[1].RuntimeID : BDS = 302, mc-rs = -140
ItemRegistry : [0].Items[2].Name : BDS = "minecraft:brain_coral_fan", mc-rs = "minecraft:acacia_chest_boat"
ItemRegistry : [0].Items[2].RuntimeID : BDS = -840, mc-rs = 657
ItemRegistry : [0].Items[3].Data.compound.components : absent chez mc-rs, BDS = {"compound":{"minecraft:food":{"compound":{"can_always_eat":{"byte":0},"cooldown_time":{"int":0},"cooldown_type":{"string":""},"nutrition":{"int":5},"on_use_action":{"int":-1},"on_use_range":{"list":[… (401 car.)
ItemRegistry : [0].Items[3].Name : BDS = "minecraft:cooked_cod", mc-rs = "minecraft:acacia_door"
ItemRegistry : [0].Items[3].RuntimeID : BDS = 268, mc-rs = 566
ItemRegistry : [0].Items[3].Version : BDS = 0, mc-rs = 2
ItemRegistry : [0].Items[4].Name : BDS = "minecraft:pink_cushion", mc-rs = "minecraft:acacia_double_slab"
ItemRegistry : [0].Items[4].RuntimeID : BDS = 786, mc-rs = -812
ItemRegistry : [0].Items[5].Name : BDS = "minecraft:purpur_block", mc-rs = "minecraft:acacia_fence"
ItemRegistry : [0].Items[5].RuntimeID : BDS = 201, mc-rs = -575
ItemRegistry : [0].Items[6].Name : BDS = "minecraft:waxed_exposed_copper_bulb", mc-rs = "minecraft:acacia_fence_gate"
ItemRegistry : [0].Items[6].RuntimeID : BDS = -781, mc-rs = 187
ItemRegistry : [0].Items[7].Name : BDS = "minecraft:enderman_spawn_egg", mc-rs = "minecraft:acacia_hanging_sign"
ItemRegistry : [0].Items[7].RuntimeID : BDS = 446, mc-rs = -504
ItemRegistry : [0].Items[8].Name : BDS = "minecraft:air", mc-rs = "minecraft:acacia_leaves"
ItemRegistry : [0].Items[8].RuntimeID : BDS = -158, mc-rs = 161
ItemRegistry : [0].Items[9].ComponentBased : BDS = true, mc-rs = false
ItemRegistry : [0].Items[9].Name : BDS = "minecraft:music_disc_ward", mc-rs = "minecraft:acacia_log"
ItemRegistry : [0].Items[9].RuntimeID : BDS = 553, mc-rs = 162
ItemRegistry : [0].Items[10].ComponentBased : BDS = true, mc-rs = false
ItemRegistry : [0].Items[10].Data.compound.components : absent chez mc-rs, BDS = {"compound":{"item_properties":{"compound":{"allow_off_hand":{"byte":0},"can_destroy_in_creative":{"byte":1},"creative_category":{"int":3},"creative_group":{"string":""},"damage":{"int":5},"enchantabl… (3344 car.)
… 4606 écart(s) de plus
```

#### `connexion/creative-content`

Inventaire créatif : groupes et entrées.

Écart connu : Objets : contenu créatif repris de dragonfly, groupes et icônes différents de BDS.

```text
CreativeContent : [0].Groups[5].Icon.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:wooden_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Groups[35].Icon.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:wheat[growth=0]"
CreativeContent : [0].Groups[82].Icon.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:bed[direction=0,head_piece_bit=0,occupied_bit=0]"
CreativeContent : [0].Groups[92].Icon.BlockRuntimeID : BDS = "minecraft:chest[minecraft:cardinal_direction=\"north\"]", mc-rs = "minecraft:chest[minecraft:cardinal_direction=\"south\"]"
CreativeContent : [0].Groups[101].Icon.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:oak_hanging_sign[attached_bit=0,facing_direction=0,ground_sign_direction=0,hanging=0]"
CreativeContent : [0].Items[170].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:wooden_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[171].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:spruce_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[172].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:birch_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[173].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:jungle_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[174].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:acacia_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[175].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:dark_oak_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[176].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:mangrove_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[177].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:poplar_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[178].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:cherry_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[179].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:pale_oak_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[180].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:bamboo_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[181].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:iron_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[182].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:crimson_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[183].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:warped_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[184].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[185].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:exposed_copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[186].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:weathered_copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[187].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:oxidized_copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[188].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:waxed_copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
CreativeContent : [0].Items[189].Item.BlockRuntimeID : BDS = 0, mc-rs = "minecraft:waxed_exposed_copper_door[door_hinge_bit=0,minecraft:cardinal_direction=\"south\",open_bit=0,upper_block_bit=0]"
… 78 écart(s) de plus
```

#### `connexion/crafting-data`

Recettes (CraftingData), sans leurs UUID que BDS tire au hasard à chaque lancement.

Écart connu : Objets : recettes de PMMP (identifiants numériques, UUID et priorités propres) ; BDS envoie environ deux fois plus de recettes, dont les potions et la forge.

```text
CraftingData : [0].ShapedRecipes[0].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[1].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[2].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[3].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[4].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[5].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[6].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[7].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[8].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[9].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[10].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[11].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[12].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[13].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[14].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[14].UnlockRequirement.val.Ingredients : 1 élément(s) chez BDS, 0 chez mc-rs
CraftingData : [0].ShapedRecipes[14].UnlockRequirement.val.Ingredients[0] : seulement chez BDS : {"Count":1,"Descriptor":{"MetadataValue":32767,"Name":"minecraft:stripped_mangrove_log"}}
CraftingData : [0].ShapedRecipes[15].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[15].UnlockRequirement.val.Ingredients : 1 élément(s) chez BDS, 0 chez mc-rs
CraftingData : [0].ShapedRecipes[15].UnlockRequirement.val.Ingredients[0] : seulement chez BDS : {"Count":1,"Descriptor":{"MetadataValue":0,"Name":"minecraft:acacia_planks:0"}}
CraftingData : [0].ShapedRecipes[16].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[16].UnlockRequirement.val.Ingredients : 1 élément(s) chez BDS, 0 chez mc-rs
CraftingData : [0].ShapedRecipes[16].UnlockRequirement.val.Ingredients[0] : seulement chez BDS : {"Count":1,"Descriptor":{"MetadataValue":0,"Name":"minecraft:birch_planks:0"}}
CraftingData : [0].ShapedRecipes[17].UnlockRequirement.val.Context : BDS = 0, mc-rs = 1
CraftingData : [0].ShapedRecipes[17].UnlockRequirement.val.Ingredients : 1 élément(s) chez BDS, 0 chez mc-rs
… 13305 écart(s) de plus
```

#### `connexion/biome-definitions`

Définitions des biomes (BiomeDefinitionList).

Écart connu : Génération : choix documenté dans connection/spawn.rs, mc-rs n'envoie pas BiomeDefinitionList (une liste vide déconnecte le client) ; la liste complète reste à faire.

```text
BiomeDefinitionList : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
BiomeDefinitionList : [0] : seulement chez BDS : {"BiomeDefinitions":[{"BiomeID":-1,"ChunkGeneration":{"set":false,"val":{"CappedSurface":{"set":false,"val":{"BeachBlock":{"set":false,"val":0},"CeilingBlocks":[],"FloorBlocks":[],"FoundationBlock":{"… (279374 car.)
```

#### `connexion/commandes-disponibles`

Noms des commandes annoncées au client (AvailableCommands), pour un opérateur.

```text
AvailableCommands : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs
AvailableCommands : [0].Commands : 82 élément(s) chez BDS, 0 chez mc-rs
AvailableCommands : [0].Commands[0] : seulement chez BDS : {"AliasesOffset":4294967295,"ChainedSubcommandOffsets":[],"Description":"commands.aimassist.description","Flags":0,"Name":"aimassist","Overloads":[{},{}],"PermissionLevel":1}
AvailableCommands : [0].Commands[1] : seulement chez BDS : {"AliasesOffset":253,"ChainedSubcommandOffsets":[],"Description":"commands.allowlist.description","Flags":0,"Name":"allowlist","Overloads":[{}],"PermissionLevel":4}
AvailableCommands : [0].Commands[2] : seulement chez BDS : {"AliasesOffset":4294967295,"ChainedSubcommandOffsets":[],"Description":"commands.camera.description","Flags":0,"Name":"camera","Overloads":[{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}… (285 car.)
AvailableCommands : [1] : seulement chez mc-rs : {"Commands":[{"AliasesOffset":4294967295,"ChainedSubcommandOffsets":[],"Description":"Show available commands","Flags":0,"Name":"help","Overloads":[{}],"PermissionLevel":0},{"AliasesOffset":4294967295… (11134 car.)
```

#### `connexion/attributs-initiaux`

Attributs du joueur envoyés à la connexion.

```text
UpdateAttributes : [0].Attributes : 57 élément(s) chez BDS, 17 chez mc-rs
UpdateAttributes : [0].Attributes[0].AttributeValue.Name : BDS = "minecraft:health", mc-rs = "minecraft:player.hunger"
UpdateAttributes : [0].Attributes[1].AttributeValue.Max : BDS = 16, mc-rs = 20
UpdateAttributes : [0].Attributes[1].AttributeValue.Name : BDS = "minecraft:absorption", mc-rs = "minecraft:player.saturation"
UpdateAttributes : [0].Attributes[1].AttributeValue.Value : BDS = 0, mc-rs = 5
UpdateAttributes : [0].Attributes[1].Default : BDS = 0, mc-rs = 5
UpdateAttributes : [0].Attributes[1].DefaultMax : BDS = 16, mc-rs = 20
UpdateAttributes : [0].Attributes[2].AttributeValue.Max : BDS = 3.4028234663852886e+38, mc-rs = 20
UpdateAttributes : [0].Attributes[2].AttributeValue.Name : BDS = "minecraft:movement", mc-rs = "minecraft:player.exhaustion"
UpdateAttributes : [0].Attributes[2].AttributeValue.Value : BDS = 0.10000000149011612, mc-rs = 0
UpdateAttributes : [0].Attributes[2].Default : BDS = 0.10000000149011612, mc-rs = 0
UpdateAttributes : [0].Attributes[2].DefaultMax : BDS = 3.4028234663852886e+38, mc-rs = 20
UpdateAttributes : [0].Attributes[3].AttributeValue.Max : BDS = 3.4028234663852886e+38, mc-rs = 24791
UpdateAttributes : [0].Attributes[3].AttributeValue.Name : BDS = "minecraft:underwater_movement", mc-rs = "minecraft:player.level"
UpdateAttributes : [0].Attributes[3].AttributeValue.Value : BDS = 0.019999999552965164, mc-rs = 0
UpdateAttributes : [0].Attributes[3].Default : BDS = 0.019999999552965164, mc-rs = 0
UpdateAttributes : [0].Attributes[3].DefaultMax : BDS = 3.4028234663852886e+38, mc-rs = 24791
UpdateAttributes : [0].Attributes[4].AttributeValue.Max : BDS = 3.4028234663852886e+38, mc-rs = 1
UpdateAttributes : [0].Attributes[4].AttributeValue.Name : BDS = "minecraft:lava_movement", mc-rs = "minecraft:player.experience"
UpdateAttributes : [0].Attributes[4].AttributeValue.Value : BDS = 0.019999999552965164, mc-rs = 0
UpdateAttributes : [0].Attributes[4].Default : BDS = 0.019999999552965164, mc-rs = 0
UpdateAttributes : [0].Attributes[4].DefaultMax : BDS = 3.4028234663852886e+38, mc-rs = 1
UpdateAttributes : [0].Attributes[5].AttributeValue.Max : BDS = 1024, mc-rs = 20
UpdateAttributes : [0].Attributes[5].AttributeValue.Min : BDS = -1024, mc-rs = 0
UpdateAttributes : [0].Attributes[5].AttributeValue.Name : BDS = "minecraft:luck", mc-rs = "minecraft:health"
… 62 écart(s) de plus
```

#### `connexion/capacites`

Capacités du joueur (UpdateAbilities) et réglages d'aventure.

```text
UpdateAdventureSettings : [0].ShowNameTags : BDS = false, mc-rs = true
```

#### `connexion/liste-des-joueurs`

Entrée du joueur dans PlayerList (skin exclue).

```text
PlayerList : [0].Entries[0].BuildPlatform : BDS = 1, mc-rs = -1
PlayerList : [0].Entries[0].PlayerColour.B : BDS = 237, mc-rs = 255
PlayerList : [0].Entries[0].PlayerColour.G : BDS = 237, mc-rs = 255
PlayerList : [0].Entries[0].PlayerColour.R : BDS = 237, mc-rs = 255
```

#### `connexion/inventaire-initial`

Contenu des fenêtres envoyé à la connexion.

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

#### `connexion/metadonnees-joueur`

Métadonnées du joueur (dernier SetActorData le concernant).

Écart connu : Entités : BDS envoie 73 clés de métadonnées pour le joueur, mc-rs les 13 que PMMP et BDS 1.26.52.3 ont en commun (commit 9983742) ; dans ce SetActorData, BDS n'a pas non plus le drapeau BREATHING (bit 35).

```text
SetActorData : [0].EntityMetadata.0 : BDS = 844424930656256, mc-rs = 844459290394624
SetActorData : [0].EntityMetadata.1 : absent chez mc-rs, BDS = 1
SetActorData : [0].EntityMetadata.100 : absent chez mc-rs, BDS = ""
SetActorData : [0].EntityMetadata.101 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.102 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.103 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.104 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.106 : absent chez mc-rs, BDS = 3
SetActorData : [0].EntityMetadata.107 : absent chez mc-rs, BDS = 1
SetActorData : [0].EntityMetadata.108 : absent chez mc-rs, BDS = 8
SetActorData : [0].EntityMetadata.109 : absent chez mc-rs, BDS = 16
SetActorData : [0].EntityMetadata.110 : absent chez mc-rs, BDS = "ambient"
SetActorData : [0].EntityMetadata.111 : absent chez mc-rs, BDS = 1
SetActorData : [0].EntityMetadata.114 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.115 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.116 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.117 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.118 : absent chez mc-rs, BDS = {"compound":{}}
SetActorData : [0].EntityMetadata.119 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.120 : absent chez mc-rs, BDS = 0
SetActorData : [0].EntityMetadata.124 : absent chez mc-rs, BDS = 1
SetActorData : [0].EntityMetadata.125 : absent chez mc-rs, BDS = 20
SetActorData : [0].EntityMetadata.126 : absent chez mc-rs, BDS = 615
SetActorData : [0].EntityMetadata.127 : absent chez mc-rs, BDS = [0,0,0]
SetActorData : [0].EntityMetadata.128 : absent chez mc-rs, BDS = 0
… 42 écart(s) de plus
```

#### `chunks/surface`

Premier bloc non vide de chaque colonne des chunks -1 à 1 (48 × 48 colonnes, de y = 319 à -64).

Écart connu : Génération : relief et végétation de mc-rs différents de BDS sur une partie des colonnes. La surface de mc-rs change aussi d'un lancement à l'autre sur quelques colonnes (herbe ou terre en (-16, 7), en bordure de chunk), cause non identifiée : ordre de génération des chunks ou ticks aléatoires avant la mise en place.

```text
surface [-16 -64 -16] → [31 319 31] : [1] : BDS = "-16 -15 : y = 68 minecraft:grass_block", mc-rs = "-16 -15 : y = 69 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [2] : BDS = "-16 -14 : y = 68 minecraft:grass_block", mc-rs = "-16 -14 : y = 69 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [4] : BDS = "-16 -12 : y = 69 minecraft:short_grass", mc-rs = "-16 -12 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [5] : BDS = "-16 -11 : y = 69 minecraft:short_grass", mc-rs = "-16 -11 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [8] : BDS = "-16 -8 : y = 69 minecraft:short_grass", mc-rs = "-16 -8 : y = 69 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [9] : BDS = "-16 -7 : y = 69 minecraft:short_grass", mc-rs = "-16 -7 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [10] : BDS = "-16 -6 : y = 69 minecraft:short_grass", mc-rs = "-16 -6 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [14] : BDS = "-16 -2 : y = 69 minecraft:short_grass", mc-rs = "-16 -2 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [15] : BDS = "-16 -1 : y = 69 minecraft:short_grass", mc-rs = "-16 -1 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [16] : BDS = "-16 0 : y = 69 minecraft:short_grass", mc-rs = "-16 0 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [18] : BDS = "-16 2 : y = 66 minecraft:stone", mc-rs = "-16 2 : y = 66 minecraft:dirt"
surface [-16 -64 -16] → [31 319 31] : [24] : BDS = "-16 8 : y = 69 minecraft:short_grass", mc-rs = "-16 8 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [25] : BDS = "-16 9 : y = 69 minecraft:short_grass", mc-rs = "-16 9 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [26] : BDS = "-16 10 : y = 69 minecraft:short_grass", mc-rs = "-16 10 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [27] : BDS = "-16 11 : y = 69 minecraft:grass_block", mc-rs = "-16 11 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [28] : BDS = "-16 12 : y = 69 minecraft:grass_block", mc-rs = "-16 12 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [29] : BDS = "-16 13 : y = 69 minecraft:grass_block", mc-rs = "-16 13 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [30] : BDS = "-16 14 : y = 70 minecraft:short_grass", mc-rs = "-16 14 : y = 69 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [31] : BDS = "-16 15 : y = 69 minecraft:grass_block", mc-rs = "-16 15 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [34] : BDS = "-16 18 : y = 69 minecraft:grass_block", mc-rs = "-16 18 : y = 70 minecraft:short_grass"
surface [-16 -64 -16] → [31 319 31] : [35] : BDS = "-16 19 : y = 69 minecraft:short_grass", mc-rs = "-16 19 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [36] : BDS = "-16 20 : y = 69 minecraft:short_grass", mc-rs = "-16 20 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [37] : BDS = "-16 21 : y = 69 minecraft:short_grass", mc-rs = "-16 21 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [38] : BDS = "-16 22 : y = 69 minecraft:short_grass", mc-rs = "-16 22 : y = 68 minecraft:grass_block"
surface [-16 -64 -16] → [31 319 31] : [42] : BDS = "-16 26 : y = 67 minecraft:grass_block", mc-rs = "-16 26 : y = 68 minecraft:short_grass"
… 1549 écart(s) de plus
```

#### `chunks/colonne-0-0`

Tous les blocs du chunk (0, 0), de y = -64 à 319.

Écart connu : Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs) et écarts de relief.

```text
blocs [0 -64 0] → [15 319 15] : [1] : BDS = "0 -63 0 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [61] : BDS = "0 -3 0 minecraft:sulfur", mc-rs = "0 -3 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [62] : BDS = "0 -2 0 minecraft:sulfur", mc-rs = "0 -2 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [63] : BDS = "0 -1 0 minecraft:sulfur", mc-rs = "0 -1 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [64] : BDS = "0 0 0 minecraft:sulfur", mc-rs = "0 0 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [65] : BDS = "0 1 0 minecraft:sulfur", mc-rs = "0 1 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [66] : BDS = "0 2 0 minecraft:sulfur", mc-rs = "0 2 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [67] : BDS = "0 3 0 minecraft:sulfur", mc-rs = "0 3 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [68] : BDS = "0 4 0 minecraft:sulfur", mc-rs = "0 4 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [69] : BDS = "0 5 0 minecraft:cinnabar", mc-rs = "0 5 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [70] : BDS = "0 6 0 minecraft:cinnabar", mc-rs = "0 6 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [71] : BDS = "0 7 0 minecraft:cinnabar", mc-rs = "0 7 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [72] : BDS = "0 8 0 minecraft:cinnabar", mc-rs = "0 8 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [73] : BDS = "0 9 0 minecraft:cinnabar", mc-rs = "0 9 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [74] : BDS = "0 10 0 minecraft:cinnabar", mc-rs = "0 10 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [75] : BDS = "0 11 0 minecraft:cinnabar", mc-rs = "0 11 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [98] : BDS = "0 34 0 minecraft:diorite", mc-rs = "0 34 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [99] : BDS = "0 35 0 minecraft:diorite", mc-rs = "0 35 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [100] : BDS = "0 36 0 minecraft:diorite", mc-rs = "0 36 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [101] : BDS = "0 37 0 minecraft:diorite", mc-rs = "0 37 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [102] : BDS = "0 38 0 minecraft:diorite", mc-rs = "0 38 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [103] : BDS = "0 39 0 minecraft:diorite", mc-rs = "0 39 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [104] : BDS = "0 40 0 minecraft:dirt", mc-rs = "0 40 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [105] : BDS = "0 41 0 minecraft:dirt", mc-rs = "0 41 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [129] : BDS = "0 65 0 minecraft:dirt", mc-rs = "0 65 0 minecraft:stone"
… 8506 écart(s) de plus
```

#### `chunks/bedrock`

Couche de bedrock du chunk (0, 0), de y = -64 à -60.

Écart connu : Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs).

```text
blocs [0 -64 0] → [15 -60 15] : [1] : BDS = "0 -63 0 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [6] : BDS = "0 -63 1 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [7] : BDS = "0 -62 1 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [8] : BDS = "0 -61 1 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -61 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [9] : BDS = "0 -60 1 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -60 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [11] : BDS = "0 -63 2 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 2 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [12] : BDS = "0 -62 2 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 2 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [16] : BDS = "0 -63 3 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 3 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [21] : BDS = "0 -63 4 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 4 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [22] : BDS = "0 -62 4 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 4 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [23] : BDS = "0 -61 4 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -61 4 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [24] : BDS = "0 -60 4 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -60 4 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [26] : BDS = "0 -63 5 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 5 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [27] : BDS = "0 -62 5 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 5 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [28] : BDS = "0 -61 5 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -61 5 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [29] : BDS = "0 -60 5 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -60 5 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [31] : BDS = "0 -63 6 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 6 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [32] : BDS = "0 -62 6 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 6 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [33] : BDS = "0 -61 6 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -61 6 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [34] : BDS = "0 -60 6 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -60 6 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [36] : BDS = "0 -63 7 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 7 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [37] : BDS = "0 -62 7 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -62 7 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [38] : BDS = "0 -61 7 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -61 7 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [39] : BDS = "0 -60 7 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -60 7 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 -60 15] : [41] : BDS = "0 -63 8 minecraft:bedrock[infiniburn_bit=0]", mc-rs = "0 -63 8 minecraft:deepslate[pillar_axis=\"y\"]"
… 633 écart(s) de plus
```

#### `commandes/gamemode-creative`

Écart connu : Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client.

```text
SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":1}
SetPlayerGameType, UpdatePlayerGameType : [0].UpdatePlayerGameType : absent chez mc-rs, BDS = {"GameType":1,"PlayerUniqueID":"$self","Tick":0}
UpdateAbilities : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
UpdateAbilities : [0] : seulement chez mc-rs : {"AbilityData":{"CommandPermissions":1,"EntityUniqueID":"$self","Layers":[{"Abilities":1048575,"FlySpeed":0.05000000074505806,"Type":1,"Values":28159,"VerticalFlySpeed":1,"WalkSpeed":0.100000001490116… (228 car.)
```

#### `commandes/gamemode-survival`

Écart connu : Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client.

```text
SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":0}
SetPlayerGameType, UpdatePlayerGameType : [0].UpdatePlayerGameType : absent chez mc-rs, BDS = {"GameType":0,"PlayerUniqueID":"$self","Tick":0}
UpdateAbilities : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
UpdateAbilities : [0] : seulement chez mc-rs : {"AbilityData":{"CommandPermissions":1,"EntityUniqueID":"$self","Layers":[{"Abilities":1048575,"FlySpeed":0.05000000074505806,"Type":1,"Values":255,"VerticalFlySpeed":1,"WalkSpeed":0.10000000149011612… (226 car.)
```

#### `commandes/effect-clear`

Écart connu : Réseau : le MobEffect de retrait porte chez BDS l'amplificateur, les particules et la durée de l'effet ; mc-rs les met à zéro, comme PMMP (MobEffectPacket::remove). Durée restante ou initiale : le banc ne permet pas de trancher, BDS ne faisant pas vivre le joueur du bot.

```text
MobEffect : [0].Amplifier : BDS = 1, mc-rs = 0
MobEffect : [0].Duration : BDS = 600, mc-rs = 0
MobEffect : [0].Particles : BDS = true, mc-rs = false
```

#### `blocs/pose-terre`

Terre tenue en main posée sur la face du dessus de la pierre en (2, 199, 0).

Écart connu : Banc : BDS refuse la pose du bot (terre rendue à l'inventaire, air renvoyé à la place), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, la pose n'est donc pas encore comparée.

```text
UpdateBlock : (liste) : 6 élément(s) chez BDS, 1 chez mc-rs
UpdateBlock : [0].NewBlockRuntimeID : BDS = "minecraft:air", mc-rs = "minecraft:dirt"
UpdateBlock : [0].Position[1] : BDS = 198, mc-rs = 200
UpdateBlock : [1] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
UpdateBlock : [2] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
UpdateBlock : [3] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,201,0]}
blocs [2 200 0] → [2 200 0] : [0] : BDS = "2 200 0 minecraft:air", mc-rs = "2 200 0 minecraft:dirt"
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:dirt x4 (bloc minecraft:dirt)", mc-rs = "fenêtre 0, slot 0 : minecraft:dirt x3 (bloc minecraft:dirt)"
```

#### `blocs/casse-terre-main-nue`

La terre posée est cassée à la main (0,75 s), l'item tombe et est ramassé.

Écart connu : Banc : chez BDS la terre n'a pas été posée (pose du bot refusée, voir pose-terre), il n'y a rien à casser.

```text
UpdateBlock : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
UpdateBlock : [0] : seulement chez mc-rs : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
AddItemActor : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
AddItemActor : [0] : seulement chez mc-rs : {"Item":{"Stack":{"BlockRuntimeID":"minecraft:dirt","BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":1,"ItemType":{"MetadataValue":0,"NetworkID":3},"NBTData":{"compound":{}}}}}
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:dirt x4 (bloc minecraft:dirt)", mc-rs = "fenêtre 0, slot 0 : minecraft:dirt x3 (bloc minecraft:dirt)"
```

#### `blocs/casse-pierre-pioche`

Pierre cassée avec une pioche en fer : drop de pierre taillée (cobblestone).

Écart connu : Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé.

```text
AddItemActor : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
AddItemActor : [0] : seulement chez mc-rs : {"Item":{"Stack":{"BlockRuntimeID":"minecraft:cobblestone","BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":1,"ItemType":{"MetadataValue":0,"NetworkID":4},"NBTData":{"compound":{}}}}}
blocs [-2 199 0] → [-2 199 0] : [0] : BDS = "-2 199 0 minecraft:stone", mc-rs = "-2 199 0 minecraft:air"
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:dirt x4 (bloc minecraft:dirt)", mc-rs = "fenêtre 0, slot 0 : minecraft:dirt x3 (bloc minecraft:dirt)"
inventaire : [1] : BDS = "fenêtre 0, slot 1 : minecraft:iron_pickaxe x1 (nbt map[Damage:0])", mc-rs = "fenêtre 0, slot 1 : minecraft:iron_pickaxe x1 (nbt map[Damage:1])"
```

#### `blocs/casse-pierre-main-nue`

Pierre cassée à la main (7,5 s) : aucun drop.

Écart connu : Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé.

```text
blocs [-3 199 0] → [-3 199 0] : [0] : BDS = "-3 199 0 minecraft:stone", mc-rs = "-3 199 0 minecraft:air"
```

#### `blocs/casse-creatif`

En créatif, un bloc cassé disparaît sans drop.

Écart connu : Banc : BDS refuse le cassage du bot (bloc intact), alors que la téléportation est acquittée et le regard tourné vers la face ; cause non trouvée, le cassage n'est donc pas encore comparé.

```text
blocs [3 199 3] → [3 199 3] : [0] : BDS = "3 199 3 minecraft:stone", mc-rs = "3 199 3 minecraft:air"
```

#### `joueur/faim-effet`

Effet de faim niveau 100 pendant 4 s : épuisement, saturation puis faim qui baissent.

Écart connu : Banc : BDS ne fait pas vivre le joueur du bot. Un poison de 5 s ne lui retire aucun point de vie et n'expire pas en 7 s, l'effet de faim ne touche ni la faim ni la saturation. mc-rs applique l'effet comme PMMP (HungerEffect).

```text
attributs : [1].Value : BDS = 20, mc-rs = 0
attributs : [2].Value : BDS = 5, mc-rs = 0
```

#### `joueur/degats`

/damage de 5 points : santé et paquets de dégâts.

Écart connu : Joueur : BDS refuse ici /damage @s 5 (commands.damage.failed, santé inchangée) ; cause non identifiée, à relever sur BDS avant de changer mc-rs.

```text
CommandOutput, Text : [0].CommandOutput.OutputMessages[0].Message : BDS = "commands.damage.failed", mc-rs = "Damaged 1 player(s) for 5 HP."
CommandOutput, Text : [0].CommandOutput.OutputMessages[0].Parameters : 1 élément(s) chez BDS, 0 chez mc-rs
CommandOutput, Text : [0].CommandOutput.OutputMessages[0].Parameters[0] : seulement chez BDS : "$player"
CommandOutput, Text : [0].CommandOutput.OutputMessages[0].Success : BDS = false, mc-rs = true
CommandOutput, Text : [0].CommandOutput.SuccessCount : BDS = 0, mc-rs = 1
ActorEvent : (liste) : 0 élément(s) chez BDS, 2 chez mc-rs
ActorEvent : [0] : seulement chez mc-rs : {"EntityRuntimeID":"$self","EventData":0,"EventType":2,"FireAtPosition":{"set":false,"val":[0,0,0]}}
ActorEvent : [1] : seulement chez mc-rs : {"EntityRuntimeID":"$self","EventData":0,"EventType":2,"FireAtPosition":{"set":false,"val":[0,0,0]}}
attributs : [0].Value : BDS = 20, mc-rs = 13
```

#### `joueur/reapparition`

Le client demande à réapparaître : position, santé et attributs remis à neuf.

Écart connu : Choix assumé : mc-rs suit PMMP (Player::respawn téléporte le joueur, d'où un MovePlayer) ; BDS n'envoie pas de MovePlayer à la réapparition.

```text
MovePlayer : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
MovePlayer : [0] : seulement chez mc-rs : {"EntityRuntimeID":"$self","HeadYaw":0,"Mode":2,"OnGround":true,"Pitch":0,"Position":[0.5,201.6199951171875,0.5],"RiddenEntityRuntimeID":0,"TeleportData":{"set":true,"val":{"TeleportCause":0,"Teleport… (230 car.)
```

#### `mobs/apparition-cochon`

Cinq cochons invoqués dans l'enclos : AddActor (type, position, attributs).

Écart connu : Entités : AddActor d'un mob ne porte que la santé chez mc-rs ; BDS envoie neuf attributs (movement, underwater_movement, lava_movement, absorption, luck, friction_modifier, bounciness, air_drag_modifier), dont certaines valeurs viennent de la définition de chaque mob.

```text
AddActor : [0].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs
AddActor : [0].Attributes[2] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:underwater_movement","Value":0.019999999552965164}
AddActor : [0].Attributes[3] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:lava_movement","Value":0.019999999552965164}
AddActor : [0].Attributes[4] : seulement chez BDS : {"Max":16,"Min":0,"Name":"minecraft:absorption","Value":0}
AddActor : [1].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs
AddActor : [1].Attributes[2] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:underwater_movement","Value":0.019999999552965164}
AddActor : [1].Attributes[3] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:lava_movement","Value":0.019999999552965164}
AddActor : [1].Attributes[4] : seulement chez BDS : {"Max":16,"Min":0,"Name":"minecraft:absorption","Value":0}
AddActor : [2].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs
AddActor : [2].Attributes[2] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:underwater_movement","Value":0.019999999552965164}
AddActor : [2].Attributes[3] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:lava_movement","Value":0.019999999552965164}
AddActor : [2].Attributes[4] : seulement chez BDS : {"Max":16,"Min":0,"Name":"minecraft:absorption","Value":0}
AddActor : [3].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs
AddActor : [3].Attributes[2] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:underwater_movement","Value":0.019999999552965164}
AddActor : [3].Attributes[3] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:lava_movement","Value":0.019999999552965164}
AddActor : [3].Attributes[4] : seulement chez BDS : {"Max":16,"Min":0,"Name":"minecraft:absorption","Value":0}
AddActor : [4].Attributes : 9 élément(s) chez BDS, 2 chez mc-rs
AddActor : [4].Attributes[2] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:underwater_movement","Value":0.019999999552965164}
AddActor : [4].Attributes[3] : seulement chez BDS : {"Max":3.4028234663852886e+38,"Min":0,"Name":"minecraft:lava_movement","Value":0.019999999552965164}
AddActor : [4].Attributes[4] : seulement chez BDS : {"Max":16,"Min":0,"Name":"minecraft:absorption","Value":0}
```

#### `mobs/cochons-errants`

Les cinq cochons errent 20 s : fréquence des paquets de mouvement par cochon.

Écart connu : Entités (IA des mobs) : pendant un déplacement, mc-rs envoie comme BDS un MoveActorDelta par tick de jeu, mais ses cochons restent plus longtemps immobiles et ne tournent pas la tête au repos (behavior.random_look_around et look_at_player de vanilla).

```text
fréquence MoveActorDelta, MoveActorAbsolute, SetActorMotion : MoveActorDelta : BDS 7.96/s par entité (836 paquets, 5 entités), mc-rs 3.07/s (258 paquets, 4 entités)
```

<!-- parity:fin -->
