# Parité avec BDS : tests différentiels

Un même scénario (connexion, déplacements, actions du joueur, commandes) est joué par le même bot contre BDS
1.26.70.3 et contre mc-rs, sur un monde neuf de même graine et de mêmes réglages. Les paquets reçus sont
normalisés puis comparés champ par champ ; chaque harnais réussit ou échoue. Le tableau en fin de page est
écrit par l'outil, il ne se modifie pas à la main.

## Lancer

Prérequis : une copie de BDS à soi dans `run/bds/` (jamais celle de `.reference/`), le binaire de mc-rs en
release, `bds-capture` construit (voir [`scripts/dev/bds_capture/README.md`](../scripts/dev/bds_capture/README.md))
et, pour les suites qui exigent l'authentification, le jeton Xbox de `bds-capture` (première connexion : code à
saisir sur https://www.microsoft.com/link).

Le joueur du banc se connecte hors ligne, sous le nom `BancMcrs`, sans aucune requête à Microsoft ni à Xbox
Live : BDS 1.26.70.3 le reçoit en NetherNet quand `online-mode` est à faux, mc-rs en RakNet. Seules les suites dont
`world` porte `"online_mode": true` (`refus-hors-ligne`, `liste-autorisation`) chargent le jeton, à leur première
connexion ; `-xbox` connecte le joueur avec le compte dans toutes les suites, et `-mcrs-network nethernet` aussi
(mc-rs exige en NetherNet l'identité signée d'un compte). Hors ligne, le joueur n'a ni XUID ni `PlayFabID`, et les
relevés de BDS gardés le sont à part de ceux faits avec le compte. Mesuré le 18 décembre 2026 sur des relevés neufs
de BDS : `ramassage`, `inventaire`, `administration` (`op` et `deop` par le nom) et `connexion` donnent les mêmes
verdicts qu'avec le compte, sauf deux écarts de mc-rs que seul un joueur hors ligne montrait (le `PlayFabID` de
PlayerList et la sauvegarde du joueur, suite `survie-sauvegarde`), corrigés depuis.

BDS range un joueur hors ligne dans son monde sous le `SelfSignedId` de ses données de client (clé
`player_<SelfSignedId>`, qui mène à `player_server_<uuid>`), ni sous son nom ni sous l'UUID de son identité : un
bot reconnecté avec le même nom et la même identité, mais un autre `SelfSignedId`, repart comme un joueur neuf
(position recalculée, inventaire vide). Le vrai client garde son `SelfSignedId` d'une connexion à l'autre ; le bot
du banc aussi, à chaque reconnexion. mc-rs range désormais un joueur sous son XUID pour une connexion Xbox, sous
son `SelfSignedId` sinon (`player_data::save_key`) : deux joueurs hors ligne de même nom ont deux sauvegardes
distinctes. Un XUID qui n'est pas fait de chiffres et un `SelfSignedId` qui n'est pas un UUID ne donnent pas de
sauvegarde, puisque la clé devient un nom de fichier. `survie-sauvegarde` passe hors ligne (5 harnais sur 5), et
`redemarrage`, `joueur`, `survie-deux-joueurs` et `connexion` aussi.

Écart restant : mc-rs refuse un joueur hors ligne en NetherNet (il exige l'identité signée d'un compte), alors que
BDS 1.26.70.3 le reçoit quand `online-mode` est à faux. Le banc joint donc mc-rs en RakNet hors ligne.

```powershell
cargo build --release -p mc-rs-server
cd scripts\dev\bds_capture; $env:GOARCH = "amd64"; go build -o bds-capture.exe .; cd ..\..\..
scripts\dev\bds_capture\bds-capture.exe parity
```

Sans option, toutes les suites de `scripts/dev/bds_capture/harnesses/` sont jouées (2 h 42 pour 1 009 harnais le 16/12, BDS rejoué)
et le tableau ci-dessous est réécrit. `-only commandes,mobs/cochons-errants` ne joue que des suites ou des
harnais ; le rapport va alors dans `run/parity/results/rapport.md`, pour ne pas écraser le tableau complet avec
un résultat partiel. Autres options : `bds-capture parity -h` (ports, chemins des serveurs, fichier du
rapport).

BDS ne rejoue pas une suite qui n'a pas changé depuis sa dernière passe : ses paquets, ses fenêtres et ses
observations sont relus dans `run/parity/bds-cache/<suite>/`, BDS ne démarre pas et seul mc-rs joue. La clé d'un
relevé couvre la suite telle qu'elle est jouée : réglages du monde, `setup`, puis chaque harnais joué, dans l'ordre et
après le filtre `-only`, avec son `prepare`, ses étapes, son `settle`, son `expectDeath`, son `expectDisconnect` et ses comparaisons vivantes
(blocs, recensement, biomes, surface, inventaire, attributs, position : le bot les relève pendant le jeu). Y entrent
aussi l'exécutable de BDS, celui de `bds-capture` (jeu du bot et format des observations), la palette de mc-rs et les
ports du banc. Les harnais d'une suite partagent un bot et un monde, et l'état laissé par l'un sert au suivant : un
harnais changé fait rejouer toute sa suite à BDS. Une comparaison de paquets se recalcule sur les paquets gardés, la
modifier ne fait pas rejouer BDS. Un jeu `-only` a ses propres relevés (six gardés par suite). `-refresh-bds` fait
rejouer BDS malgré le relevé, pour toutes les suites jouées ou celles de `-only`. Un tirage au hasard de BDS
(fréquences, butin) reste celui de la passe gardée : sa comparaison le tolère déjà.

BDS et mc-rs jouent chacun leur suite en même temps, avec un bot chacun. La suite `objets` (335 harnais) est passée
de 76 min, quand mc-rs jouait après BDS (15/12), à 38 min (16/12). Avec le relevé gardé, elle prend encore 38 min :
les attentes des harnais côté mc-rs fixent la durée, et le relevé épargne surtout le processeur et la mémoire que
prend BDS. Il garde aussi une passe où BDS peinait (texte `multiplayer.serverPerformanceWarning` envoyé au joueur,
ticks en retard) : `-refresh-bds` la refait.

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
- `verdicts.json` : le résultat de chaque harnais et ses écarts, que lisent les scripts (par exemple
  `scripts/dev/block_mass_suite.py report`) ;
- `bds.log`, `mcrs.log` : la sortie des deux serveurs.

## Déroulement d'une suite

1. Les deux serveurs démarrent en parallèle sur un monde neuf : graine, générateur, mode de jeu et difficulté
   de la suite (`world`), triche permise, joueurs opérateurs, distance de vue 6, chunks calculés par le
   serveur (`client-side-chunk-generation-enabled=false` chez BDS, qui envoie alors des `LevelChunk` vides et
   répond aux `SubChunkRequest` du bot).
2. Un bot se connecte à BDS (NetherNet) et joue la mise en place (`setup`) puis chaque harnais ; en même temps, un
   second bot se connecte à mc-rs (RakNet par défaut, NetherNet avec `-mcrs-network nethernet`, après un `op` à la
   console) et joue exactement la même chose. mc-rs rend opérateur le joueur que BDS a vu, dont le nom est gardé
   dans `run/parity/bds-cache/account.json` : à la toute première passe, sans ce nom, BDS joue d'abord. Avec un
   relevé gardé, seul le bot de mc-rs joue.
3. La fenêtre d'un harnais va de sa première étape à la fin de son attente (`settle`, 1 s par défaut). La
   fenêtre `login` va de la connexion à 3 s après l'apparition.
4. Les deux serveurs sont arrêtés (mc-rs est tué après 3 s : sa sauvegarde d'arrêt prend une trentaine de
   secondes et ne sert à rien ici).

Le bot traite les paquets du serveur dans leur ordre d'arrivée. gophertunnel peut en inverser deux à la lecture
(`ReadPacket`) quand le bot lit moins vite qu'ils n'arrivent : un paquet qui attendait dans sa file en est retiré pour
être mis de côté, et une lecture qui passe entre les deux rend d'abord le suivant. mc-rs envoie, comme PMMP, deux
`InventorySlot` par case changée (vide, puis le contenu) : inversés, la case restait vide dans le modèle du bot, et un
objet ramassé sur neuf manquait de temps en temps dans la suite `objets`, plus souvent quand les deux serveurs jouent
en même temps. Le bot décode donc lui-même les paquets que gophertunnel lui montre à leur arrivée (`PacketFunc`, dans
`parity_order.go`), et `ReadPacket` ne sert plus qu'à vider la file.

Le bot envoie un `PlayerAuthInput` toutes les 50 ms, comme un client immobile. Après son apparition, il annonce la fin de l'écran de chargement (`ServerBoundLoadingScreen`) comme le vrai client : sans elle, BDS ignore ses clics sur les blocs et ses demandes de pile. Une commande part en
`CommandRequest` avec un UUID tiré du nom de la suite, du harnais et du rang de l'étape : il est le même pour
les deux serveurs, et l'UUID renvoyé dans `CommandOutput` se compare tel quel. Après une commande, le bot
attend la réponse (`CommandOutput`, ou à défaut un `Text` dans les 3 s) puis 300 ms de silence ; une commande
sans aucune réponse devient un écart du harnais.

## Normalisation

Avant comparaison, ce qui change d'une session à l'autre est remplacé :

- identifiants d'entité : `$self` pour l'identifiant unique du joueur, `$self_runtime` pour son identifiant
  d'exécution, chacun seulement dans un champ de sa sorte (un champ dont le nom contient `Runtime` porte un
  identifiant d'exécution), `$entity` pour les autres (le type reste visible dans `AddActor`) ;
- états de blocs : le hash réseau de BDS et l'indice de palette de mc-rs deviennent le même texte,
  `minecraft:stone_slab[minecraft:vertical_half="bottom"]`, d'après `canonical_block_states.nbt` ;
- `ExtraData` des sons de bloc (`place`, `break`, `hit`, `item.use.on`, et ceux de l'étagère : `place_item`,
  `single_swap`, `multi_swap`, `activate`, `deactivate`) : même texte d'état de bloc, sauf -1 (son sans bloc) ;
- `LockedForEditingBy` d'une tuile de panneau : `$self` ou `$entity`, -1 (« personne ») gardé tel quel ;
- identifiants de pile d'items (`StackNetworkID`) : `$stack` ;
- nom, XUID et identité du joueur : `$player`, `$xuid`, `$uuid` (le pseudo du compte Xbox n'apparaît pas
  dans les rapports) ;
- `PlayFabID` : `$playfab` (identifiant du compte chez BDS, valeur envoyée par le client chez mc-rs). Pour un
  joueur dont l'identité est auto-signée, BDS 1.26.70.3 n'envoie aucun `PlayFabID` dans PlayerList, et mc-rs non
  plus depuis le 18 décembre 2026 (`connexion/liste-des-joueurs`, joueur du banc hors ligne).

Deux lancements donnent les mêmes verdicts (six lancements comparés le 4 décembre 2026, puis deux de
plus après le passage de `main` à 20 ticks de jeu réels par seconde). Trois cellules peuvent changer de l'un à l'autre : les fréquences des harnais `rate`, puisque l'IA des mobs tire au hasard
chez BDS comme chez mc-rs ; le nombre d'écarts de `chunks/surface`, la surface de mc-rs changeant sur
quelques colonnes en bordure de chunk ; et une fois sur cinq, un écart de plus dans l'ordre des paquets de
`connexion/paquets-de-connexion`, que les détails tronqués n'ont pas permis d'identifier.

Les nombres à virgule sont égaux à 0,001 près, sauf `tolerance` dans le harnais.

Les champs que le schéma Mojang type `PlayerInputTick` (`Tick` de MovePlayer, CorrectPlayerMovePrediction,
UpdatePlayerGameType, SetActorData, UpdateAttributes, SetActorMotion, MobEffect) portent le tick d'une entrée du
joueur. Le bot compte ses entrées à partir de 0 sur chaque serveur : leur valeur brute ne se compare pas. Une
comparaison qui les liste dans `input_tick` compare leur écart au dernier `PlayerAuthInput` que le bot avait envoyé
à l'arrivée du paquet : `$input_tick` à 2 ticks près, `$input_tick+234` au-delà, 0 gardé tel quel. BDS 1.26.70.3
répond au tick envoyé moins un. Le bot note le tick et l'heure de chacune de ses entrées, gardés avec le relevé de
BDS, et chaque ligne des fichiers `.jsonl` d'une passe porte `input_tick`. Avant cette mesure, 124 comparaisons
ignoraient `Tick`, et `/gamemode` envoyait le compteur du serveur sans que le banc le voie (19 décembre 2026).

L'avertissement de lenteur de BDS (`Text` au message `multiplayer.serverPerformanceWarning`) n'entre dans aucune
comparaison : il dépend de la charge de la machine pendant la passe. Le 16 décembre 2026, il faisait échouer
`survie-blocs/lit-et-nuit` dans la passe complète, où BDS et mc-rs jouent ensemble.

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
`raknet` dans les suites où entre un joueur sans compte Xbox : mc-rs, qui exige un compte en NetherNet, est
alors joint en RakNet ; BDS 1.26.70.3 n'a plus RakNet et, hors ligne, reçoit ce joueur en NetherNet ;
`tick_distance` donne la distance de simulation de BDS en chunks, 4 par défaut, 8 dans la suite `villages`, dont
les villages s'étendent sur plus de 64 blocs). Deux réglages du serveur s'écrivent aux deux : `allow_cheats`
(`allow-cheats` de BDS, `[gameplay] allow_cheats` de mc-rs, vrai par défaut) et `default_permission`
(`default-player-permission-level`, `[server] default_permission_level` ; `operator` par défaut, `member` ne nomme
pas le bot opérateur sur mc-rs). Avant chaque suite, le banc vide `permissions.json` et `allowlist.json` de BDS, que
`op` et `allowlist` écrivent et qu'il relit au démarrage suivant. Le
`setup` est joué avant les harnais et n'est pas comparé.

Un harnais peut aussi avoir sa propre mise en place, `prepare` : mêmes étapes, jouées avant l'ouverture de sa
fenêtre et suivies de 600 ms d'attente. Ce qu'elles provoquent (son de `/give`, entités tuées, blocs posés par
`/fill`) ne compte pas, et le premier paquet comparé est celui du geste mesuré.

Le banc suit la vie du bot sur les deux serveurs : santé tombée à 0, `Respawn` à l'état 0 hors de la connexion,
lecture de la connexion en échec. Un bot mort pendant un harnais fait échouer le harnais (« bot mort sur BDS »,
« bot mort sur mc-rs »), puis il réapparaît avant le harnais suivant ; une connexion perdue donne « bot déconnecté
de BDS » (ou de mc-rs) et le bot se reconnecte. Sans reconnexion possible, les harnais suivants de la suite
échouent sans être joués. Un harnais qui tue le joueur exprès le déclare par `"expectDeath": true` : sa mort n'est
pas un échec, et s'il n'a pas d'étape `respawn`, le bot reste mort pour le harnais suivant, qui mesure la
réapparition (`joueur/mort` puis `joueur/reapparition`). Un harnais qui coupe la connexion exprès (`/kick`, refus à la
reconnexion) le déclare par `"expectDisconnect": true` : la perte n'est pas un échec, et le bot se reconnecte avant le
harnais suivant. Avant ce suivi, un bot tué par les poissons d'argent du
harnais `infestes` ne faisait plus rien dans les harnais suivants, et le banc comparait du vide sans le dire. Le suivi
fait aussi échouer `dimensions/mort-dans-le-nether` : à la réapparition, BDS envoie un `ChangeDimension` sans
identifiant d'écran de chargement, le bot y répond et BDS le déconnecte (49, `UnexpectedPacket`). Le banc n'a pas de
capture du vrai client qui montre sa réponse à ce paquet.

Étapes (une action par entrée) :

| Étape | Effet |
|---|---|
| `{"console": "…"}` | commande à la console du serveur (sortie non comparée) ; celles qui ouvrent la mise en place partent avant la connexion du bot |
| `{"command": "/…"}` | commande du joueur, avec attente de la réponse ; dans `console` comme dans `command`, `{bot}` devient le nom du joueur du banc (`allowlist add {bot}`) |
| `{"wait": "2s"}` | attente (durée Go) |
| `{"wait_chunks": 2}` | attente des chunks autour du joueur, rayon en chunks |
| `{"break": [x, y, z], "face": 1, "ticks": 20}` | cassage maintenu `ticks` ticks (0 en créatif) |
| `{"place": [x, y, z], "face": 1}` | clic de l'item tenu sur la face du bloc |
| `{"use": [x, y, z], "face": 1}` | même clic joint au `PlayerAuthInput` (`ItemInteractionData`) après 150 ms de regard vers la face ; BDS n'ouvre un conteneur ou un poste que par cette voie |
| `{"use": [x, y, z], "face": 3, "at": [0.17, 0.5, 1]}` | même clic, sur le point `at` du bloc (0 à 1 sur chaque axe) au lieu du centre de la face : case d'une étagère |
| `{"sign_text": [x, y, z], "text": "…", "back": true}` | texte d'une face de panneau renvoyé par le client (`BlockActorData` copié de la dernière tuile reçue pour cette position), recto sans `back` ; lignes séparées par `\n` |
| `{"hotbar": 0}` | slot tenu |
| `{"respawn": true}` | demande de réapparition après la mort |
| `{"stack": [actions]}` | demande de pile jointe au `PlayerAuthInput` suivant, avec attente de sa réponse (3 s) |
| `{"close": true}` | fermeture de la fenêtre ouverte par le joueur (`ContainerClose`) et attente de la confirmation |
| `{"open_inventory": true}` | touche d'inventaire (Interact) et attente du ContainerOpen ; BDS refuse les demandes de pile sur l'inventaire tant qu'il est fermé |
| `{"crafter_slot": [x, y, z, case, 1]}` | case d'un crafteur désactivée (1) ou activée (0) |
| `{"fall": true}` | chute du joueur, gravité du client appliquée à chaque `PlayerAuthInput` jusqu'au premier bloc plein |
| `{"eat": true}` | repas : clic dans le vide, puis jusqu'à 2,6 s d'attente : le serveur termine l'usage (`CompletedUsingItem`, BDS au bout de 32 ticks pour la nourriture), sinon un second clic dans le vide le termine (PMMP `consumeHeldItem`) |
| `{"attack": "minecraft:zombie"}` | coup sur l'entité de ce type la plus proche : regard, survol (`Interact`), puis transaction d'attaque |
| `{"interact": "minecraft:allay"}` | même geste en clic droit (transaction d'interaction) : don d'un objet à l'allay |
| `{"tame": "minecraft:parrot"}` | clics droits sur l'entité de ce type la plus proche, un toutes les 0,5 s, jusqu'à l'apprivoisement (`ActorEvent` 7), 40 au plus ; le nombre de clics varie d'un serveur à l'autre, pas le résultat |
| `{"reconnect": "2s"}` | déconnexion, pause, reconnexion du même compte ; les paquets suivants restent dans la même fenêtre |
| `{"restart": true}` | `stop` à la console, attente de la fin du processus, relance sur le même monde, reconnexion |
| `{"player2": {étape}}` | étape jouée par « Survivant2 », second joueur hors ligne connecté à sa première étape ; seuls les paquets du premier joueur sont comparés |
| `{"chat": "…"}` | message de chat du joueur |
| `{"look": [30, 0]}` | regard [tangage, lacet] en degrés, tangage positif vers le bas |
| `{"ignore_motion": true}` | le bot n'applique plus les reculs reçus (`SetActorMotion`), jusqu'à `{"ignore_motion": false}` : le serveur le corrige alors avec la trajectoire qu'il simule (suite `reculs`) |
| `{"drive": {"vehicle": "minecraft:boat", "move": [0, 1], "before": 1, "seconds": 3, "idle": 2, "predict": true}}` | le bot assis garde `before` secondes le véhicule dans son `PlayerAuthInput` sans touche, tient les touches `seconds` secondes (avant si `move[1]` > 0, arrière si < 0, gauche si `move[0]` > 0, droite si < 0), puis les relâche `idle` secondes. Sans `predict`, il ne déplace pas le véhicule ; avec, il mène le bateau comme le client et annonce sa position jusqu'à ce qu'il disparaisse. Les durées comptent en entrées (20 par seconde). `sync` fait partir l'étape avec la correction de type 1 suivante (touches 3 entrées après), pour que les corrections tombent aux mêmes ticks sur les deux serveurs. `offset` décale la position annoncée, `paddle` ajoute les drapeaux d'aviron, `flags_only` envoie les touches par les seuls drapeaux, `then` enchaîne d'autres touches (suite `montures`) |
| `{"keys": {"move": [0, 1], "seconds": 2, "idle": 1, "sprint": false, "jump": false}}` | le bot, à pied, tient les touches de déplacement `seconds` secondes comme le client les envoie (vecteur de déplacement et drapeaux, sprint et saut sur demande, le saut aussi sans touche de déplacement), précédées de `before` et suivies de `idle` secondes touches relâchées, durées comptées en entrées. Sans `predict`, il ne bouge pas (il retombe seulement après une correction) : le serveur révèle sa simulation du joueur par ses corrections. Ses entrées partent aussitôt écrites, sans attendre l'envoi groupé de gophertunnel toutes les 50 ms. Avec `predict`, il marche lui-même sur un sol plat comme le client (`slip` : glissement du bloc sous lui, 0,98 pour la glace, 0,6 par défaut ; `sticky` : slime ou miel, glissement 0,8 et ralentissement du pas) ; avec `predict` et `swim`, il nage lui-même avec la physique de l'eau de Java (`lava` : celle de la lave, `floor` : sur le fond, sans mouvement vertical, `ground` : hauteur des yeux où le fond l'arrête), et avec `sprint` il nage comme le client, la vitesse verticale tirée vers le regard, tant que la touche avant est tenue ; avec `predict` et `climb`, il grimpe à une échelle ou une liane contre laquelle il se tient, et redescend jusqu'à sa hauteur de départ, de `descend` par entrée tant que les touches sont tenues si l'option est donnée ; avec `predict` et `levitate` (niveau) ou `slow_fall`, il monte ou tombe sur place comme sous ces effets, jusqu'au sol à la hauteur des yeux `ground`. Avec `predict`, il reprend la vitesse d'une correction reçue. `command` (sans barre oblique) part juste avant la première entrée, sans attendre de réponse, pour qu'un effet commence avec la simulation du bot. `sneak` tient la touche d'accroupissement du début de l'étape à la fin des touches de déplacement ; `scale` multiplie `MoveVector`, `RawMoveVector` et le vecteur analogique, dans cet ordre (0 pour 1). `sync` fait partir l'étape avec la correction suivante (suite `marche`) |
| `{"fly": {"path": [[328.5, 8.5]], "speed": 10.85}}` | le bot vole en spectateur, à sa hauteur, de point en point (x, z) en ligne droite à `speed` blocs par seconde, comme le client : touche avant, et sprint au-delà de 10,85 blocs par seconde. Le harnais le met en spectateur et pose `stay` (suite `chunks-vol`) |
| `{"stay": true}` | jusqu'à la fin du harnais, le bot ne tombe plus, ni après une téléportation ni après une correction : il reste où le serveur l'a mis (dans un liquide, où sa chute suivrait celle de l'air) |
| `{"use_air": true}` | clic dans le vide avec l'objet tenu, dans le `PlayerAuthInput` suivant (début de tension d'un arc) |
| `{"release": true}` | relâchement de l'objet en usage (`ReleaseItem`, tir de l'arc) |

Actions d'une demande de pile (mêmes noms que dans les scénarios de `bds-capture scenario`) : `place` et `take`
(`src` et `dst` en `[conteneur, case]`, `count`, `stack` à -1 pour l'objet créé par la même demande, `dst_stack` à 0
quand la destination a été vidée plus tôt dans la demande ; `src_bundle` ou `dst_bundle`, `[conteneur, case]` d'un sac
tenu, placent la source ou la destination dans ce sac, conteneur 63 avec son `bundle_id`), `consume`, `drop` (objet jeté au sol) et `destroy` (`src`, `count`), `craft_recipe`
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
| `"terrain": true` | les colonnes de la vue qui manquent au joueur en fin de fenêtre (voir [Trous dans le terrain](#trous-dans-le-terrain)) ; un trou fait échouer le harnais chez l'un comme chez l'autre serveur, BDS compris |
| `"attributes": ["minecraft:health"]` | les derniers attributs reçus (`["*"]` pour tous) |
| `"position": true` | la position du joueur en fin de fenêtre |
| `"changes": {"from": […], "to": […]}` | chaque changement de bloc de la région (`UpdateBlock`, entrées de la couche 0 des `UpdateSubChunkBlocks`) avec son tick de jeu compté depuis le premier changement de la région ; rangés par position puis par tick, `tolerance` en ticks |
| `"drops": {"from": […], "to": […]}` | les objets lâchés dans la région (`AddItemActor`), un par ligne : case, objet (identifiant, données, nombre, état de bloc), moment par rapport à la dernière particule de destruction de la case (`LevelEvent` 2001 : avec elle, au tick suivant, plus tard), point de départ (centre de la case, ou tiré au hasard dans la plage de BDS, x + 0,15 à x + 0,85) et élan (± 0,1 ; 0,2 ; ± 0,1). Point et élan sont tirés au hasard par les deux serveurs : seule leur forme se compare. Avec `"names_only": true`, objet retiré et lignes dédoublées, pour les blocs aux drops tirés au hasard (`parity_drops.go`) |
| `"census": {"from": […], "to": […]}` | le nombre de blocs de chaque état dans la région, à `tolerance` près (blocs soumis au hasard : stades d'un champ de blé, forme d'un arbre) ; avec `"names_only": true`, par nom de bloc, états ignorés |
| `"motion": {"actor_type": "minecraft:parrot", "stat": "flights"}` | le mouvement des entités d'un type, d'après leurs `AddActor` et `MoveActor`, à `tolerance` près (relative, 0,3 par défaut) : `flights`, décollages par minute et par entité (pieds 0,2 bloc au-dessus de leur altitude de repos, vol fini après une seconde sans bouger, silence entre deux paquets compris : mc-rs n'envoie rien pour un perroquet posé) ; `far`, part du temps passée à plus de `radius` blocs du point d'apparition ; `spread`, distance horizontale moyenne entre le point d'apparition et la dernière position ; `first_link`, secondes jusqu'au premier `SetActorLink` qui implique le type (`parity_motion.go`). Les valeurs des deux serveurs vont au journal, accord compris |
| `"claims": true` | les prises de points d'intérêt des villageois (lit, cloche, poste) et leurs colères : chaque rafale de particules (LevelEvent 2009, donnée 41 ou 40) devient « villageois (x, z) → bloc (x, z) », avec la colonne du villageois le plus proche des cinq premières particules (positions des AddActor et MoveActor) et celle du bloc posé par un `/setblock` du harnais le plus proche des cinq suivantes, les deux moitiés d'un lit comptant pour son pied. La moyenne des particules seule tombait parfois dans la colonne voisine : elles sont tirées au hasard autour du villageois, et BDS centre celles d'un lit sur la jonction de ses moitiés. Liste triée, sans l'heure ni l'ordre, que fixent les passages tirés au hasard des villageois (`parity_villages.go`) |
| `"mingle": true` | le rassemblement des villageois autour de la cloche posée par un `/setblock` du harnais : chaque fin de marche d'au moins un demi-bloc (villageois immobile pendant 1 s) est un arrêt en paire si un autre villageois est à moins de 2,2 blocs, sinon un arrêt seul. Résumé comparé : au moins deux arrêts seuls à 6,5 à 7 blocs de la cloche, écart médian dans les paires, et distance médiane à la cloche du plus éloigné des deux villageois de chaque paire (celui qui attendait). Les marches sont tirées au hasard des deux côtés, et avant d'entrer au village les villageois de BDS errent : une liste d'arrêts, une médiane de tous les arrêts seuls ou « toutes les paires près de la cloche » changeaient d'un lancement à l'autre (`parity_mingle.go`) |

Options des observations de paquets : `fields` (chemins gardés, `*` pour tout élément d'une liste), `ignore`
(chemins retirés), `mask` (bits effacés d'un entier des deux côtés, chemin vers masque : `{"EntityMetadata.0": 65536}`
retire NO_AI, que mc-rs pose sur ses mobs et BDS non), `where` (filtre sur une valeur normalisée, par exemple `{"EntityRuntimeID": "$self_runtime"}`),
`within` (paquets dont le champ `Position` est dans une région `from`/`to`, pour écarter les mises à jour
aléatoires du monde loin de l'action), `near` (paquets reçus à moins de 100 ms d'un paquet des types donnés :
`["CommandOutput", "Text"]` garde ce qu'une commande envoie et écarte ce que le serveur envoie à son rythme), `collapse`
(valeurs identiques consécutives comptées une fois : un état renvoyé sans changement),
`actor_type` (paquets des entités d'un type, d'après les `AddActor` reçus ; `minecraft:item` pour les objets au sol, d'après les `AddItemActor`), `window` (`login` pour la
connexion), `each` (chaque élément d'une liste du paquet devient une valeur, par exemple `Commands`),
`names` (ordre des types de paquets, contenu ignoré), `present` (paquets où tous les champs de `fields` existent :
BDS envoie les métadonnées d'une entité par morceaux), `bits` (chemin d'un entier vers les numéros de bits gardés,
`{"EntityMetadata.0": [8, 30]}` : la valeur devient la liste de ces bits levés, sans les drapeaux qui ne relèvent
pas du harnais) et `order` : `sequence` (défaut, même suite),
`any` (même ensemble, ordre libre), `set` (valeurs distinctes, l'écart liste ce qui n'est que d'un côté), `superset`
(chaque valeur de BDS doit être chez mc-rs ; celles que mc-rs ajoute exprès, comme ses commandes propres, sont listées
dans la section « Ajouts de mc-rs » du rapport sans faire échouer le harnais),
`first`, `last`, `count` (nombre de paquets, comparé à `tolerance` près si elle est donnée : cadence tirée au
hasard des deux côtés, comme les coups du cavalier zombie).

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

### Difficulté paisible

Le harnais `difficulte/normal-vers-paisible` part d’un monde neuf en difficulté normale. Avec BDS 1.26.66.1
et mc-rs corrigé, le client reçoit `SetDifficulty(2)` à la connexion, puis `SetDifficulty(0)` et un
`RemoveActor` après `/difficulty peaceful`. L’identifiant du retrait correspond au zombie invoqué.
`/testfor` confirme que le zombie a disparu et que le cochon est encore présent. Avant le correctif, mc-rs
annonçait le succès sans envoyer ces deux paquets et le zombie restait en jeu. La commande prenait `0`
comme valeur de secours et croyait que le monde était déjà en paisible.

Le serveur résout désormais la difficulté au chargement du monde. Au tick de jeu, les monstres concernés
sont retirés sans mort ni butin. Sur BDS, le piglin zombifié et le wither disparaissent. Le piglin et le
hoglin restent en jeu (comme le shulker et le dragon de l’End).

BDS écrit le `TAG_Int Difficulty` à `0` dans `level.dat` à l’arrêt. Avec `difficulty=normal` dans
`server.properties`, il repart à `2` et réécrit `2` à l’arrêt suivant. mc-rs fait de même : le changement est écrit
dans `level.dat.json`, et `server.toml` fixe la difficulté à chaque démarrage. L’ancienne valeur de
`server-state.json` est ignorée.

### Graine du monde dans StartGame

Avec `level-seed=4817747595384169343`, BDS 1.26.66.1 annonce cette graine à la création et après
redémarrage. Le champ `Generator` vaut `2` en monde plat et `1` en monde normal. Dans les deux cas,
`SpawnBiomeType` vaut `0` et `UserDefinedBiomeName` vaut `minecraft:plains`. BDS conserve aussi la graine
dans le `TAG_Long RandomSeed` de `level.dat`. Les deux mondes ont la même graine et des valeurs
d’`EnchantmentSeed` différentes.

Chez mc-rs, `resolve_world_seed` lit la graine dans `level_seed.txt`. À la création, il y écrit la graine
de `server.toml`, ou une valeur aléatoire si la configuration vaut `0`. À l’arrêt, le serveur recopie
cette graine dans `level.dat.json`. Avant le correctif, les deux fichiers contenaient la bonne valeur
et `StartGame` gardait le `0` de son constructeur. Le paquet utilise désormais la graine résolue,
déjà disponible dans la configuration de la connexion.

Le schéma Mojang `LevelSettings.json` du tag `v1.26.66` place `Seed` en premier dans les réglages du
monde. C’est un `uint64` de minimum `0`, écrit sur huit octets en ordre petit-boutiste. Les suites
`graine-plate` et `graine-normale` comparent la graine, le générateur et les deux champs de biome à la
connexion puis après redémarrage. La comparaison par ensemble conserve tous les bits de la graine.

En NetherNet, les quatre harnais de ces suites échouaient sur la graine avant le correctif et passent après.
Le rejeu de `connexion/startgame` relève encore quatre écarts, sur `PlatformBroadcastMode`,
`XBLBroadcastMode`, `PlayerPermissions` et `ServerAuthoritativeInventory`.

Dans un essai séparé avec une graine initiale de `-4817747595384169343`, les deux serveurs annoncent encore
cette valeur après avoir réglé la graine à `42` dans leurs fichiers de configuration et redémarré.

### Horloge du monde

BDS n'envoie plus aucun `SetTime`. L'heure passe par `SyncWorldClocks` (identifiant 344) : l'état de
l'horloge de l'Overworld avant `StartGame`, le registre complet (horloge `minecraft:overworld` et ses six
marqueurs, période 24 000) après `ItemRegistry`, puis l'état seul toutes les 256 ticks de jeu (12,8 s) et à
chaque `/time`. L'horloge n'est jamais marquée en pause, même avec `doDaylightCycle` à faux. Les
identifiants sont le hash FNV-1 64 bits du nom. Code : `crates/mc-rs-server/src/world_clock.rs` ; format
croisé entre gophertunnel (`protocol/clock.go`) et CloudburstProtocol (`SyncWorldClocksSerializer_v944`),
tailles vérifiées sur les paquets de BDS (14 et 237 octets). mc-rs ignorait aussi `gamerule doDaylightCycle`
et `doWeatherCycle` lancés en jeu : la boucle du monde les lit désormais.

### Commandes proposées par le client

Le client construit ses suggestions à partir du catalogue AvailableCommands, que mc-rs reprend de BDS. Le 19 décembre,
Karim prend la suggestion `/time set minecraft:day` : mc-rs répond « Impossible de trouver le marqueur temporel », parce
que `/time` ne connaissait que `day`. Pour trouver les défauts du même genre sans les chercher à la main,
`python scripts/dev/command_sweep_suite.py build` écrit une suite `commandes-<groupe>` par groupe de commandes
(`harnesses/99-commandes-<groupe>.json`) : un harnais par surcharge du catalogue, une ligne par valeur de chaque
paramètre, les autres à leur première valeur, puis les paramètres facultatifs ajoutés un à un. Valeurs : toutes celles
des énumérations et des énumérations dynamiques (seize, réparties, au-delà de 48), entiers aux bornes de l'int32,
sélecteurs, marqueurs de l'horloge, et chaque nom en `minecraft:` aussi sans l'espace de noms et en capitales. Les
objets, blocs, entités et recettes sont échantillonnés parce que chacune de leurs valeurs est déjà jouée dans sa suite
(`objets`, `blocs-masse`, `entites`, `butin-*`). `report <groupe>` apparie les réponses des deux serveurs par l'UUID de
chaque requête et liste les lignes qui diffèrent. Les commandes qui casseraient la suite (arrêt du serveur, bot expulsé
ou privé de ses droits, triche coupée) sont dans `EXCLUDED`, avec la raison ; les lignes dont la réponse dépend du
moment vont dans un harnais `<commande>-volatile` qui ignore les paramètres.

#### `/time` et `/daylock` (suite `commandes-time`, 18 harnais sur 18)

Mesuré sur BDS 1.26.70.3, mc-rs corrigé :

| Forme | BDS | mc-rs avant |
|---|---|---|
| `/time set minecraft:day` (suggestion du client) | marqueur trouvé | marqueur introuvable |
| `/time set day`, `/time of overworld set 1` | nom lu dans `minecraft:`, réponse sous le nom complet | `of overworld` refusé |
| `/time set DAY`, `/time set MINECRAFT:DAY` | refusé, nom rendu tel qu'il est écrit | pareil |
| `/time set 2147483648`, `/time add 2147483648` | `commands.generic.num.invalid` | essayé comme marqueur, erreur de syntaxe |
| `/time add` qui passerait sous 0 | refusé (`commands.time.clock.num.tooSmall`, moins l'heure actuelle) | heure ramenée à 0 |
| `/time add` qui dépasse `i32::MAX` | 2 147 471 999 retranché (2 147 483 647 + 1 donne 11 649) | 0 |
| SyncWorldClocks après `/time` | seulement si l'heure change | à chaque commande |
| `/time pause` et `/time resume` | SyncWorldClocks, `Paused` vrai après `pause` | rien |
| `/daylock true` | heure au midi suivant (6 066 donne 30 000), cycle déjà arrêté compris | heure inchangée |

`gamerule doDaylightCycle` n'envoie pas l'horloge, chez BDS comme chez mc-rs. Une somme qui dépasse encore `i32::MAX`
après la retenue (au-delà de 4 294 955 646) donne 2 147 483 647 chez les deux serveurs, mais BDS envoie alors l'horloge
sans que l'heure change : ligne laissée hors des harnais. `/time query gametime` (âge du monde en ticks) dépend du moment
de la connexion : harnais `time-volatile`.

Dans le message français « Temps de « minecraft:overworld » réglé à 1000 », les cases viennent de Mojang : la chaîne
`commands.time.clock.set` du `fr_FR.lang` (`.reference/bedrock-samples/resource_pack/texts/fr_FR.lang`, ligne 1561)
entoure `%1$s` d'une espace fine insécable (U+202F) puis d'une espace insécable, et la police du client n'a pas U+202F.
mc-rs envoie la même clé et les mêmes paramètres que BDS (harnais `time-1`) : rien à corriger dans le serveur.

#### `/gamemode` (suite `commandes-gamemode`, 5 harnais sur 5)

BDS accepte `0`, `1`, `2` et `5` (défaut) en nombre, le spectateur seulement par son nom : `/gamemode 6` répond
`commands.gamemode.fail.invalid`, mc-rs passait le joueur en spectateur. Il envoie l'UpdatePlayerGameType quand le mode
change, et pour `default` à chaque fois, même si le joueur y est déjà (le type 5 n'est jamais le mode courant) ; mc-rs
le sautait quand le mode du défaut était déjà celui du joueur. Les noms se lisent sans tenir compte de la casse
(`Creative`, `C`), chez les deux serveurs.

#### `/give`, `/clear` et `/replaceitem` (suite `commandes-give`, 13 harnais sur 13)

Bornes des nombres : `/give` refuse une quantité hors de 1 à 32 767 puis une donnée hors de 0 à 32 767
(`commands.generic.num.tooSmall` ou `tooBig` avec la borne) ; mc-rs ne contrôlait pas la donnée. `/clear` prend la
donnée et le nombre maximal à partir de -1 (tout) ; mc-rs lisait -2 comme -1. `/replaceitem entity` refuse une
quantité hors de 1 à 64, où mc-rs la ramenait dans l’intervalle ; `/replaceitem block` ne la contrôle pas avant
`noContainer`, et aucune des deux formes ne borne la donnée.

Cases d’un joueur pour `/replaceitem entity` : les mains et les quatre pièces d’armure prennent n’importe quel
numéro (`slot.weapon.mainhand 24000` remplit la main), la barre (0 à 8), l’inventaire (0 à 26) et le coffre de
l’Ender (0 à 26) répondent `badSlotNumber` avec leur dernière case, numéros négatifs compris. mc-rs refusait tout
numéro autre que 0 pour une case unique, ne connaissait pas le coffre de l’Ender et répondait `failed` pour un
numéro négatif. `slot.armor.body` réussit sur un joueur (mc-rs n’y range rien, ce que BDS en fait n’est pas relevé) ;
selle, coffre, `slot.armor` et `slot.equippable` répondent `commands.generic.exception`. Le torse, les jambes et les
pieds ne gardent que l’objet porté là (élytres au torse) : `slot.armor.chest 0 iron_helmet` répond « réussi »
et laisse la case telle quelle. La tête prend tout, épée comprise.

Composants (`/give` et `/replaceitem`) : BDS les lit par ordre alphabétique et nomme le premier refusé : objet
vide (« No data was provided. »), composant inconnu (« Component 'minecraft:other' is not a supported
component. »), valeur qui n’est pas un objet (« was not an object. »), contenu invalide (« could not be
updated. » : liste de blocs vide ou bloc inconnu, `mode` hors de `lock_in_slot` et `lock_in_inventory`,
`keep_on_death` non vide). Un nom sans espace de noms est lu dans `minecraft:`. Ces messages ne sont pas des clés de
traduction. mc-rs acceptait tout.

Lecture du JSON (`/tellraw`, composants) : BDS cherche l’erreur de syntaxe sur les jetons, avant de lire le JSON.
Une clé doit être suivie de `:` (`{"a" 1}` est refusé sur `1`), un objet resté ouvert est refusé en fin de ligne
(`{ x`), les composants refusent un tableau sur `[`, `/tellraw` accepte un tableau d’objets (`[]` est refusé sur
`]`, `[1]` sur `1`). Les valeurs ne sont pas vérifiées à ce stade : `{"a":}` passe, puis JsonCpp le refuse avec
`commands.generic.json.invalid`. mc-rs envoie la même clé avec le texte de serde_json, BDS celui de JsonCpp
(« * Line 1, Column 6… ») : c’est un écart connu, rangé dans le harnais `give-volatile`, qui ne compare pas les
paramètres.

Objets donnés : un ancien identifiant encore au catalogue donne sa variante, donnée 0 comprise (`red_flower` donne un
coquelicot, `wool` de la laine blanche) ; mc-rs gardait `red_flower`. Un bloc sans variante perd sa donnée
(`cyan_terracotta 1 1` a la meta 0). Le nom dans la réponse de `/replaceitem` suit la variante (« Granite » pour
`stone 1 1`), comme pour `/give`.

Le banc lui-même : l’affichage de l’inventaire prenait l’état de bloc 0 pour « pas de bloc ». Chez mc-rs,
l’état 0 de la palette est la terre cuite cyan (BDS numérote par hachage) : il est maintenant nommé pour l’objet
du même nom.

#### `/tp` (suite `commandes-tp`, 14 harnais sur 15)

Réponses : plusieurs victimes donnent une seule réponse, leurs noms joints par « , » (« Armor Stand, Armor Stand,
$player »), avec la destination ou avec les coordonnées ; mc-rs envoyait une réponse par victime. Vers une entité,
le nombre de réussites compte la destination en plus des victimes (deux supports d’armure vers le joueur : 3). À
même distance, `@e` range les joueurs après les autres entités.

Coordonnées : BDS ramène `x` et `z` dans ±30 000 000 (`/tp @s 30000001 200 0` arrive à
30000000.00) et ne borne pas la hauteur (±20 000 000 accepté). Il calcule en flottants 32 bits : 29999999.9 répond
30000000.00. mc-rs répondait `commands.tp.outOfWorld`.

Regard : `facing` vise depuis les pieds de la victime et vers les pieds d’une entité, mc-rs partait des yeux. Une
cible sur la victime même (`facing ~ ~ ~`) donne un regard droit (0, 0) ; mc-rs regardait à la verticale. Le lacet
est ramené dans [-180, 180) (`190` donne -170, une cible au nord -180 et non 180), un tangage donné s’arrête à ±89,
`facing` va jusqu’à ±90. Vers une entité, la victime prend le lacet de la destination et un tangage nul. Le
`MovePlayer` garde l’ancien lacet de la tête (`HeadYaw`), le client le met à jour ensuite ; mc-rs envoyait le
nouveau. BDS fait passer le lacet pris d’une entité par un calcul en flottants (30 revient en 29,998) : le banc
compare les angles à 0,01 près.

Cibles : un mot qui se lit comme un nombre (`1`, `-1`, `1.5`) n’est pas un nom de joueur, la ligne est refusée sur ce
mot (`/kill 1`) ; `1e`, `1abc` et `abc1` restent des noms.

Écart connu, harnais `teleport-11` : envoyé à 30 000 000, le joueur sort des chunks chargés et BDS ne traite plus ses
entrées. Les `MovePlayer` suivants gardent le dernier `Tick` traité et `OnGround` vrai ; mc-rs continue de les
traiter. Cela tient à la boucle du joueur et pas à la commande.

#### `/effect` (suite `commandes-effect`, 10 harnais sur 10)

Réponses : BDS cherche les cibles avant de contrôler les nombres, puis contrôle l’amplificateur (0 à 255) avant la
durée (0 et plus) ; mc-rs ramenait l’amplificateur dans l’intervalle et lisait une durée négative comme un retrait.
Une durée nulle répond `success.removed` même quand la cible n’a pas l’effet. `clear` sans effet nommé donne une
seule réponse `removed.all` aux noms joints (« Cow, Cow ») ; les autres réponses viennent une par cible. La durée
plafonne à 1 000 000 secondes.

Effets instantanés (soin, dégâts et saturation, comme `InstantEffect` chez PMMP) : `/effect` lit leur durée en ticks.
`instant_health 40` dure 40 ticks et répond 2 s, la valeur par défaut 30 répond 1 s. Ils agissent à chaque tick de
leur durée : `instant_health 20` soigne jusqu’à la vie pleine, `instant_damage 20` frappe deux fois (délai
d’invulnérabilité). mc-rs les réduisait à un tick et ne comptait pas la saturation parmi eux.
L’effet de saturation ne donne que de la nourriture à chaque tick, autant que son niveau, sans toucher à la
saturation du joueur (harnais `effect-9`, en survie) ; avant, mc-rs remplissait les deux.

Effet donné une seconde fois : BDS envoie toujours un `MobEffect` de modification avec l’état courant, même quand
rien ne change ; mc-rs n’envoyait rien. Un effet plus fort remplace l’actuel. S’il dure moins et qu’aucun effet n’est
caché, l’ancien reste caché dessous et revient à l’expiration avec la durée qui lui reste, décomptée entre-temps ;
sinon l’ancien est perdu (vitesse 0 puis 1 puis 2 : la vitesse 0 revient, pas la 1). Un effet plus faible qui dure
plus longtemps se range dans les effets cachés, sous ceux qu’il dépasse en durée. Les particules suivent toujours la
dernière commande. Un mob suit les mêmes règles, et son `MobEffect` de retrait porte la durée restante (mc-rs
envoyait 0). `darkness` est sans particules par défaut, et le `MobEffect` du tissage porte le tick d’entrée du
joueur, comme les effets de mouvement.

Le banc compare la durée des `MobEffect` à 2 ticks près : celle d’un effet caché court depuis la commande qui l’a
caché et bouge avec l’écart entre deux commandes.

#### `/enchant` (suite `commandes-enchant`, 13 harnais sur 13)

BDS contrôle l’enchantement, puis le niveau, puis cherche les cibles : `/enchant Nobody sharpness 9` répond `tooBig` ;
mc-rs cherchait les cibles d’abord. Un numéro d’enchantement est réduit à son octet de poids faible : -1 est refusé
sous le numéro 255, et -2147483648 désigne Protection. L’objet tenu par un mob ou un porte-armure s’enchante comme
celui d’un joueur ; mc-rs répondait `noItem`. Les cibles refusées ont chacune leur ligne, les cibles enchantées sont
nommées ensemble dans la dernière.

Une pile de livres devient un seul livre enchanté, et un livre enchanté accepte d’autres enchantements. La liste
`ench` de la NBT réunit les trois listes de `ItemEnchants` : enchantements d’armure, puis d’objet tenu, puis les
autres (17, 29, 26, 28, 30 sur un trident). mc-rs gardait l’ordre de pose. Le classement était déjà dans la table
d’enchantement ; il sert maintenant à toute écriture de la liste (`enchantments/nbt.rs`).

#### `/weather` et `/toggledownfall` (suite `commandes-weather`, 5 harnais sur 5)

La durée va de 0 à 1 000 000 ticks, mc-rs acceptait tout. Zéro vaut une durée absente, alors que l’erreur d’un nombre
négatif annonce 1 comme minimum.

BDS raisonne sur l’intensité courante de la pluie et de l’orage, qui monte ou baisse de 0,01 par tick :

- `/weather query` répond `thunder` tant que l’intensité de l’orage dépasse 0, sinon `rain` tant que celle de la pluie
  dépasse 0, même après `/weather clear` ;
- un `LevelEvent` part pour chaque intensité qui n’est pas à sa nouvelle cible : `/weather rain` renvoie le 3001 tant
  que la pluie monte et n’envoie rien sous une pluie établie, `/weather clear` n’envoie le 3004 que si l’orage n’est
  pas retombé, et rien par beau temps ;
- `/toggledownfall` qui arrête la pluie envoie toujours 3003 et 3004.

#### `/gamerule` (suite `commandes-gamerule`, 9 harnais sur 9)

`randomTickSpeed`, `functionCommandLimit` et `spawnRadius` refusent un nombre négatif (`tooSmall`, minimum 0) ;
`maxCommandChainLength` et `playersSleepingPercentage` l’acceptent. Une règle remise à la valeur qu’elle a déjà
répond `success` sans `GameRulesChanged` ; mc-rs renvoyait le paquet.

Quand `sendCommandFeedback` est faux avant la commande, le `CommandOutput` part avec le type `silent` (`OutputType` 2)
au lieu de `alloutput`.

#### `/kill` (suite `commandes-kill`, 2 harnais sur 2)

Sur un joueur en créatif, BDS marque la ligne `attemptKillPlayerCreative` comme une réussite et ajoute
`noTargetMatch` quand aucune cible n’est morte ; mc-rs envoyait la première ligne en échec, sans la seconde. Les
harnais coupent `doMobLoot`, parce que `/kill @e` nomme aussi les objets au sol, tirés au hasard.

#### `/summon` (suite `commandes-summon`, 5 harnais sur 5)

- Un événement d’apparition inconnu, ou que l’entité n’a pas, n’empêche rien : BDS répond `summon.success`. mc-rs
  refusait la commande.
- `facing` sans cible trouvée ajoute la ligne `noTargetMatch`, puis invoque l’entité tournée vers le sud.
- Une position dans un chunk non chargé répond `commands.summon.failed` ; y = 400 et y = -65 sont acceptés.
- Un tangage écrit de 90° ou plus est ramené juste sous 90°, un lacet fait le tour (400 donne 40).
- Des x et z entiers après `facing` visent le centre du bloc, comme pour `/tp`.

La suite n’invoque pas les charges de vent : elles explosent sous le joueur du banc et déplacent ce que visent les
lignes suivantes (`entites` les mesure).

#### `/setblock`, `/fill` et `/clone` (suite `commandes-blocks`, 11 harnais sur 11)

- Chunk non chargé : `setblock.outOfWorld`, `fill.outOfWorld`, et `commands.generic.outOfWorld` pour les deux bouts de
  `/clone`. mc-rs posait les blocs.
- `/clone` contrôle le recouvrement, puis le monde, puis le volume.
- Un état inconnu dans le filtre de `/fill … replace` ou de `/clone … filtered` répond `commands.blockstate.stateError`.
- Un ancien nom sert aussi de filtre : `replace lava_cauldron` trouve les chaudrons de lave.
- Un crochet jamais refermé place l’erreur de syntaxe à la fin de la ligne.

#### `/execute` (suite `commandes-execute`, 20 harnais sur 20)

BDS analyse la commande de `run` en même temps que le reste : une commande inconnue ou un argument en trop donne une
erreur de syntaxe placée dans la ligne entière, sans `execute.failed`. Après un échec à l’exécution, `execute.failed`
nomme la commande et non l’alias tapé (`teleport` pour `tp`).

`align` n’accepte que `x`, `y` et `z` en minuscules, chacun une fois ; `xx`, `ww` et `XZ` répondent
`align.invalidInput`.

Chaque condition a ses erreurs :

- `if block` : `blockstate.stateError` pour un état inconnu, `outRangedDetectPosition` hors du monde ou des chunks
  chargés ; `if` et `unless` échouent tous deux ;
- `if score` : `selector.error.moreThanOne` quand le sélecteur admet plusieurs entités, `targets.empty`,
  `objectiveNotFound` ou `score.notFound`. La première fait échouer `if` et `unless` ; les trois autres comptent
  comme une condition fausse, donc `unless` réussit ;
- `if blocks` : le volume comparé à 32 768 est le produit des distances entre les coins, sans le + 1 (33 × 32 × 33 blocs
  passent) ; `generic.outOfWorld`, `sourceNotLoaded` et `destinationNotLoaded` pour les régions hors d’atteinte.

L’ancre `eyes` est à 1,52 au-dessus des pieds d’un joueur et à 1,78 au-dessus de ceux d’un porte-armure (0,9 × sa
taille). Les autres mobs suivent cette règle sans avoir été mesurés.

#### Passage rapide des autres commandes (suite `commandes-rapide`, 36 harnais sur 36)

La suite joue une à six lignes courantes de 34 commandes jamais comparées. Elle ne couvre pas toutes leurs formes :
l’inventaire écrit « formes courantes mesurées ». Dix autres commandes (`camera`, `camerashake`, `damage`,
`difficulty`, `hud`, `list`, `locate`, `testfor`, `testforblock`, `xp`) étaient déjà jouées par d’autres suites,
nommées dans l’inventaire. `/place` reste absente.

- `/aimassist` : quand la caméra du joueur ne prend pas l’aide à la visée, BDS répond `unsupportedCameraType`, compte
  une réussite et n’envoie aucun paquet. mc-rs activait l’aide.
- `/controlscheme … clear` est refusé avec la caméra par défaut, comme `set`.
- `/spawnpoint` : `SetSpawnPosition` porte le bloc des pieds. mc-rs envoyait celui des yeux.
- `/tag … list` sur une liste vide compte comme une réussite.
- `/scoreboard objectives remove` : les scores d’un objectif affiché sont retirés du client avant l’objectif. Un objectif
  qui n’est pas affiché part seul.
- `/particle` et `/playsound` : des x et z entiers visent le centre du bloc. Le paquet de particule ne nomme aucune
  entité (-1), même lancé par un joueur.
- `/schedule` : les opérateurs reçoivent la ligne grise `commands.schedule.functionRan` après une fonction programmée,
  sauf si `sendCommandFeedback` est coupée. Si la zone de `on_area_loaded add` est déjà chargée, la fonction part
  aussitôt au nom de l’exécutant, et la commande ne répond rien (mesuré deux fois de suite).

Reste à mesurer : `on_area_loaded` sur une zone hors des chunks chargés. mc-rs répond `functionQueued` et lance la
fonction au tick suivant, sans attendre le chargement.

`survie-regles/creeper-decroissance`, rejouée comme voisine, a échoué une fois (10 objets chez BDS, 22 chez mc-rs) puis
réussi (13 et 15). Le nombre d’objets lâchés est tiré au hasard ; la cause de l’écart n’est pas établie.

### Autres écarts corrigés

- `AddActor` : tangage, lacet, tête et corps partent en flottants, mais BDS les tire d’un octet : les quatre sont des
  multiples de 360/256 dans les 1 959 paquets des relevés gardés, coupés vers zéro (10° partent en 9,84375). mc-rs
  envoyait l’angle exact. `AddPlayer`, `MovePlayer` et `StartGame` gardent l’angle exact chez les deux.
- `/weather` : BDS envoie des `LevelEvent` à la position (0, 0, 0) : pluie 3001 (donnée 65 535), orage 3001
  puis 3002, beau temps 3003 puis 3004 (donnée 0). mc-rs n'en envoyait aucun. Les cas où un
  événement ne part pas sont dans la section `/weather` ci-dessus.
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

### Panneaux et étagères

Relevés sur BDS 1.26.70.3 par les suites `panneaux` (42 harnais) et `etageres` (25 harnais), portés dans
`block/sign.rs`, `connection/signs.rs` et `block/shelf.rs`.

Panneaux :

- Blocs : `standing_sign`, `wall_sign` pour le chêne, `darkoak_*` pour le chêne noir, `<essence>_standing_sign` et
  `<essence>_wall_sign` pour les autres, `<essence>_hanging_sign` pour tous (peuplier compris). Debout,
  `ground_sign_direction` suit la formule de PMMP ; au mur, `facing_direction` est la face cliquée.
- Suspendu sous un bloc plein : `attached_bit` 0, orientation opposée au regard. Sous une barrière ou en se
  baissant : centré, `attached_bit` 1, `facing_direction` 0 (2 chez PMMP), rotation du regard. Contre un côté :
  règle de Java (`WallHangingSignBlock::getStateForPlacement`), première direction du regard hors de l'axe de la
  face cliquée qui donne un panneau qui tient, calcul en flottants 32 bits (au nord exact, l'ouest passe avant
  l'est). PMMP se trompe sur un des quatre cas relevés.
- Tuile `Sign`, `HangingSign` pour un panneau suspendu : `FrontText` et `BackText` (`Text`, `TextOwner`, `FilteredText`,
  `SignTextColor`, `IgnoreLighting`, `HideGlowOutline`, `PersistFormatting`), `IsWaxed`, `LockedForEditingBy`,
  `BlockEntityVersion`, sans `isMovable`. Posé, le panneau est verrouillé pour le joueur, la tuile part deux fois
  puis `OpenSign`. Le son de pose part du coin du bloc avec l'état posé (les autres blocs : centre, état de l'objet).
- Texte : accepté du seul joueur qui tient le verrou, tel quel (lignes, codes de format) jusqu'à 512 caractères ;
  au-delà, ignoré sans réponse. `TextOwner` prend le XUID de l'éditeur, le verrou retombe à -1. Sans le verrou ou
  sur un panneau ciré, la tuile est renvoyée au seul joueur.
- Clic : panneau ciré, son `block.sign.waxed_interact_fail` ; éditeur ouvert (par ce joueur ou un autre), rien ;
  teinture (événement 1065), encre lumineuse ou sac d'encre (1066), sur une face écrite et seulement s'ils changent
  quelque chose ; cire (2030, au centre) même sur une face vide ; sinon l'éditeur de la face vue. La poudre d'os,
  le lapis-lazuli et les fèves de cacao ne teignent pas ; la teinture noire remet le noir par défaut.
- Casse : chaque panneau rend son objet. Sans appui, le debout, le mural et les suspendus au plafond tombent ; le
  suspendu au mur reste.
- Accroupi : une main vide ouvre l'éditeur ; un bloc ou un panneau tenu se pose devant le panneau (un panneau
  posé ouvre son propre éditeur) ; une teinture ouvre l'éditeur sans teindre.
- Pose par commande : tuile neuve, sans texte ni éditeur (`LockedForEditingBy` -1), envoyée deux fois.

Étagères :

- Posée face au joueur (`minecraft:cardinal_direction`), tuile `Shelf` envoyée deux fois, sans `Items` tant que
  les trois cases sont vides, puis trois entrées dont les vides (`Count` 0, `Name` vide), un objet-bloc avec son
  état `Block`. `/setblock` envoie aussi la tuile deux fois.
- Clic sur la face avant, hauteur 0,25 à 0,75, case par tiers de gauche à droite (Allay `calculateSlot`) :
  n'importe quel objet se pose, bloc compris, la pile entière. Son `place_item` pour une pose ou une reprise,
  `single_swap` pour un échange, au coin du bloc. En créatif, l'objet tenu est copié. Une main vide sur une
  case vide ne fait rien (ni son ni tuile).
- Alimentée (redstone) : `powered_bit`, son `activate` ou `deactivate` ; chaîne de trois étagères au plus de même
  orientation, `powered_shelf_type` 3 à gauche, 2 au milieu, 1 à droite. Un clic échange la chaîne avec la
  barre, alignée à droite (une étagère : cases 6 à 8), son `multi_swap`. Chaque changement d'état renvoie la tuile.
- Casse : l'étagère et ses objets tombent (harnais `casse-tuiles/etagere`).
- Comparateur : un bit par case occupée, 1 à gauche, 2 au milieu, 4 à droite pour qui regarde la face avant
  (sept combinaisons) ; la taille de la pile, l'objet et le mode alimenté ne comptent pas.
- Accroupi : une main vide reprend l'objet de la case visée ; un objet tenu ne se pose pas et ne s'échange pas,
  même sur une étagère alimentée ; un bloc tenu se pose devant l'étagère.

Tuiles relues sur le disque (panneaux et étagères) :

- Quand un chunk est chargé depuis le disque (redémarrage, reconnexion, retour après une absence assez longue pour
  qu'il ait été déchargé), BDS renvoie en `BlockActorData` la tuile de ses panneaux, panneaux suspendus et
  étagères, une seule fois, un ou deux ticks après le `LevelChunk` (à l'arrivée du joueur, dans le tick qui suit
  le `Respawn` d'état 1, même pour une tuile dont le chunk part plus tard). Rien pour les coffres, fours,
  bannières et pots de fleurs, rien non plus quand un chunk resté en mémoire est renvoyé (téléportation et retour
  après 4 s). mc-rs renvoie ces tuiles juste après le premier envoi du chunk lu sur le disque
  (`ChunkColumn::refresh_tiles`), et retire la tuile d'un panneau ou d'une étagère que remplace un autre bloc.
- Écart connu : mc-rs garde les chunks 30 s après le départ du joueur (PMMP) et toujours ceux du point
  d'apparition ; BDS relit sur le disque ceux d'un joueur qui se reconnecte après 2 s. La reconnexion sans
  redémarrage ne renvoie donc rien chez mc-rs.
- Écart connu : `/setblock` d'un coffre, d'une bannière ou d'un pot de fleurs envoie leur tuile une fois chez BDS
  (rien pour un four), pas chez mc-rs.

### Appui des blocs

Suite `appui` (`67-appui.json`, 141 harnais, écrite par un script de génération) : blocs à appui posés par
`/setblock` en l'air puis bloc de lumière posé à côté ou du côté de l'appui, états explicites, échelle contre un
mur, poses du joueur au sol et contre un mur. Les changements de blocs sont comparés à un tick près (`tolerance`
1) : BDS traite la commande au début de son tick, mc-rs à son arrivée. Règles relevées et portées :
[`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md) § 1 quater.

- `/setblock` ne met pas à jour le bloc posé, seulement ses voisins ; bouton, torches, rails, crochet,
  bannières, cadre et plantes doubles tombent quand même à la pose, les plantes aquatiques aussi en laissant de
  l'eau.
- Un bloc qui perd son appui envoie la particule tout de suite et disparaît au tick suivant ; une porte tombe
  moitié par moitié, une plante double d'un coup.
- Écarts connus : âge des lianes tiré au hasard par BDS, eau qui gorge un bloc en coulant.

Le 15 décembre 2026 : 133 harnais sur 141, les 8 échecs sont les écarts connus. `survie-redstone` (34 sur
34) vérifie que les fils posés par un même `/fill` se raccordent toujours. Les harnais qui posent par commande
le bloc puis son voisin restent sensibles à la phase du tick de BDS : `crochet` et `champignon-carmin` ont
chacun échoué une fois de deux ticks sur un passage, puis réussi.

### Échafaudage

Suite `echafaudage` (`70-echafaudage.json`, 21 harnais, écrite par un script de génération) : échafaudages
posés par `/setblock` (sol, colonne, bras de huit) et par le joueur (sol, dessus, dessus d'une colonne, côtés,
en l'air, face couverte), colonne dont on retire l'appui, casse par le joueur (bas, milieu, pied d'un bras),
sable qui tombe, chute du joueur sur un échafaudage. S'y ajoutent les restes de l'appui : appui cassé par le
joueur (torche, cacao), poussé par un piston (pierre sous une torche, torche devant le piston) et pot brisé par
une flèche. Règles : [`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md) § 1 quater et § 1 quinquies.

Les colonnes, pistons et appuis des harnais de casse et de piston sont posés dans le `setup` de la suite. Le
premier changement d'un harnais est alors la casse ou la poussée, et les ticks ne dépendent plus du moment où BDS
applique une commande (jusqu'à 47 ms après sa réception). Le bot renvoie sa prédiction de casse à son propre
rythme, et la réponse du serveur (bloc cassé, bloc du dessus, et les deux devant la face visée) arrive avant ou
après le retrait selon la phase du tick : les harnais `casse-*` ne comparent les changements qu'au-dessus de ces
blocs, et comparent les particules à part.

Depuis le 15 décembre 2026, la comparaison `changes` garde l'ordre de réception des états d'une même position au
même tick (`orderChanges` dans `parity_changes.go`, test `TestOrderChangesKeepsReceptionOrderWithinTick`). Elle
les rangeait par nom de bloc : quand mc-rs envoyait dans le même tick ce que BDS étale sur deux, l'air passait
devant le `bottom` d'un échafaudage et la tolérance d'un tick ne jouait plus.

Le 15 décembre 2026 : 21 harnais sur 21. Les suites qui comparent `changes` donnent `survie-redstone` 34 sur 34
(34 avant le changement de tri) et `appui` 133 sur 141 (130 avant, les trois échafaudages passent).

### Usage des objets

Suite `objets` (`75-objets.json`, 335 harnais), écrite par `scripts/dev/items_usage_suite.py` à partir de
[`inventaire/objets.toml`](inventaire/objets.toml) : les 436 objets de l'inventaire qui ne sont ni des blocs ni des
œufs d'apparition, rangés en 19 catégories d'usage. Le script vérifie le classement contre les composants de
l'ItemRegistry de BDS (`minecraft:food`, `minecraft:seed`, `bundle_interaction`, `kinetic_weapon`, `throwable`) ; les
objets sans composant d'usage sont rangés à la main. Elle se lance seule et écrit son tableau dans
[`inventaire/banc-objets.md`](inventaire/banc-objets.md), que `build_inventory.py` lit pour l'état des objets :
`scripts\dev\bds_capture\bds-capture.exe parity -only objets -report dev-docs/inventaire/banc-objets.md`.

Chaque objet a un harnais `pile-*` (douze objets par harnais, `/give` de 17 exemplaires ou de 2 pour ceux qui ne
s'empilent pas : réponse, son, inventaire). Les 111 ingrédients ont en plus un harnais `ramassage-*` (neuf objets
jetés d'une seule demande de pile, puis ramassés) ; les autres ont le geste de leur catégorie : repas, plantation,
lancer, port d'une pièce d'armure, clic sur un bloc ou une entité, coup, clic dans le vide.

Mise en place, dans le champ `prepare` de chaque harnais :

- le joueur revient sur la plateforme : le fruit de chorus l'avait envoyé hors de la pierre, 133 blocs plus bas
  chez BDS, et tous les harnais suivants cliquaient hors de portée ;
- les entités sont tuées deux fois à 200 ms d'écart : l'objet lâché par un wagonnet tué au tick suivant était
  ramassé après le `/clear` et prenait la case de l'objet donné ;
- un repas suit 8 s de Faim au niveau 256, qui vident la jauge et la saturation. Une faim seulement entamée
  dépendait du tick où tombaient les commandes, jusqu'à 11 points d'écart d'un lancement à l'autre ;
- chaque pioche casse sa propre pierre, à l'ouest du joueur, prédiction envoyée au pas où le cassage finit.
  Quand BDS finit un cassage avant la prédiction du client, il garde le cassage en cours et détruit tout bloc posé
  ensuite à la même place : panneaux, bûches, citrouille et rails des harnais suivants disparaissaient ;
- le mouton est d'abord teint en rouge (en bleu pour la teinture rouge) : sa laine d'apparition est tirée au hasard ;
- le cochon qui reçoit la selle, la laisse ou l'étiquette est immobilisé par Lenteur 255 : celui de BDS sortait
  parfois de portée avant le clic. Seul le drapeau ou le champ que l'objet change est comparé ;
- les objets jetés sont ramassés sur deux cases, une seconde chacune : la vitesse du jet est tirée au hasard et
  un objet passait parfois la case unique de départ ;
- le cochon et l'arpenteur à seller sont invoqués adultes (`minecraft:spawn_adult`, `spawn_adult`) : `/summon` donne
  un porcelet une fois sur vingt et un petit arpenteur une fois sur deux, qui ne se sellent pas. Le cochon de la
  carotte a de plus une zone remise à neuf : celui de BDS se noyait dans l'eau d'un harnais précédent ;
- la carte vide n'écoute les sons qu'autour du joueur : le coffre-fort laissé par `sur-bloc-trial_key` ferme son
  volet pendant ce harnais chez BDS.

Le banc a deux options de plus pour ces comparaisons (« Ajouter un harnais ») : `present`, pour les métadonnées
envoyées par morceaux, et `bits`, pour ne garder que le drapeau d'entité que l'objet change (mc-rs pose NO_AI sur ses
mobs et BDS lève Moving quand le mob marche).

`names_only` vaut aussi pour la comparaison `blocks` (liane des cavernes d'âge tiré au hasard), et le numéro
`bundle_id` d'un sac est remplacé par `$bundle` dans le texte de l'inventaire : c'est un compteur du serveur, qui
dépend des sacs donnés avant, selon que le harnais tourne seul ou dans la suite.

Corrigé dans mc-rs :

- taille des piles relevée pour les 436 objets (`stack_sizes.rs`) : bateaux à coffre, lances, disques, sacs, motifs
  de bannière, armures de cheval et de nautile, harnais, soupes à 1 ; seau vide, coussins, panneaux de peuplier,
  bannière, boule de glace et œufs bleu et brun à 16 ; support d'armure et cristal de l'End à 64 ;
- `/give` joue `pop` aux yeux du joueur, écrit `Type` 0 sur la bannière et l'usure de l'armure de loup ; noms
  `Ice Ball`, `Repeater` et du disque `flurry` repris de BDS 1.26.70.3 ;
- objets ramassés dans le même tick : dans l'ordre de leur création ;
- portée du ramassage : la boîte du joueur élargie d'un bloc à l'horizontale, comme chez BDS (suite `ramassage`,
  2 harnais sur 2 le 17 décembre 2026 : objet laissé à 1,55 bloc du centre du joueur, ramassé à 1,25) ;
- nourriture : saturation et effets du composant `minecraft:food` de BDS (pomme de terre cuite, carotte, algue
  séchée, baies lumineuses, porc et saumon crus, poisson-globe, œil d'araignée, ragoût suspect au coquelicot) ;
- lancers à la main : œufs bleu et brun lançables, boule de neige 0,1 bloc sous les yeux, sons `disappeared`,
  `throw` et `reappeared` portés par le projectile, fioles relevées de 20° et lancées à 0,5 (fiole d'expérience
  comprise), type `minecraft:lingering_potion`, son `land` à l'impact (`glass` chez PMMP) ;
- lance : dégâts et durabilité des composants de BDS, un point d'usure par coup (la charge n'est pas portée) ;
- totem : Régénération II 45 s, Absorption II 5 s, Résistance au feu I 40 s, dans cet ordre ;
- houe et hache sans son pour le joueur, rayon de miel aussi ; citrouille taillée avec `pumpkin.carve` et sans
  graines quand `doTileDrops` est à faux ; carapace de tortue avec le son du cuir ;
- boule de feu posée sur un bloc, fiole remplie dans l'eau, bateaux de peuplier (variante 10), wagonnets à TNT, à
  entonnoir et à bloc de commande posés sur un rail.

Le 15 décembre 2026 : 234 harnais sur 335. Dans l'inventaire, les 436 objets « à évaluer » deviennent 220 « vérifié »
(pile et usage identiques à BDS), 184 « fait » (ingrédients : pile, jet et ramassage identiques) et 104 « partiel » ;
un harnais qui groupe plusieurs objets ne compte un échec que contre les objets que son détail nomme.

Le 16 décembre 2026 (neuf passes de 40 harnais, voir [`inventaire/banc-objets.md`](inventaire/banc-objets.md)) :
332 harnais sur 335. Corrigé ce jour-là, d'après les relevés de BDS 1.26.70.3 et les fichiers d'entité et d'objet de
bedrock-samples :

- coussins posés, seaux à créature (poissons, axolotl, têtard, cube de soufre), seau de neige poudreuse, harnais du
  ghast heureux, armure de loup portée avec son son ;
- juke-box et disques (suite `juke-box`, 26 harnais) : son à poignée, `RecordStarted`, titre affiché, disque éjecté
  au clic suivant ou à la casse, son arrêté par `ClientboundUpdateSoundData`, signal du comparateur propre à chaque
  disque, tuile vidée par `/setblock` et `/fill` ;
- boussole liée à une magnétite (travail de la session des paquets), avec en plus la position demandée par le
  client ;
- fiole inquiétante (Mauvais présage 100 minutes, sans particules), ragoût suspect (effet ajouté puis modifié),
  canne à pêche (pas d'usure au lancer, `FishingHookId`, sons du lancer), carotte et champignon sur un bâton
  (accélération, usure de 2 sur le cochon et de 1 sur l'arpenteur, canne rendue à la casse), lianes de baies
  lumineuses d'âge tiré au hasard, ficelle posée suspendue, terre labourée gardée sous la gousse de sarracénie,
  boule de glace et charge de vent lancées, fusée et étoile de feu d'artifice avec leur NBT ;
- sacs : `bundle_id` posé par `/give`, `ContainerRegistryCleanup` toutes les 300 ticks pour les sacs disparus.

Sacs (suite `sacs`, `97-sacs.json`, 17 harnais, 16 réussis le 17 décembre 2026, rapport
[`inventaire/banc-sacs.md`](inventaire/banc-sacs.md)), relevés sur BDS 1.26.70.3 seul, aucun serveur de référence
n'ayant de sacs (PMMP, dragonfly et Allay) :

- le contenu d'un sac tenu est le conteneur dynamique 63 (fenêtre 125), numéroté par le `bundle_id` du sac, seule
  clé de son NBT ; 64 cases, sans tassement : une case vidée reste vide ;
- poids d'une pile : son nombre fois 64 divisé par sa taille maximale (terre 1, perle de l'Ender 4, épée 64), un sac
  dans un sac pèse 4 plus son contenu ; la limite est 64. Un autre objet sur une case occupée ou un poids dépassé
  sont refusés avec le statut 55 (`CannotPlaceItem`) ; seules les boîtes de shulker sont interdites ;
- après une demande acceptée, la réponse cite le conteneur 63 avec son numéro, puis un `InventorySlot` fenêtre 125
  renvoie chaque case changée avec le sac comme objet de stockage ; `/give` d'un sac envoie aussi son contenu, vide ;
- sac utilisé dans le vide : la pile de la plus haute case occupée part comme un objet jeté, avec le son
  `bundle.drop_contents` à mi-hauteur du joueur, et la case est renvoyée vide ; un sac vide renvoie tout l'inventaire ;
- sac jeté : l'objet au sol prend la forme rangée (`storage_item_component_content` avec les 64 cases, cases vides
  comprises, et `bundle_weight` à 4 quel que soit le contenu), sans `bundle_id`, et chaque case occupée est renvoyée
  vide ; ramassé, il reçoit un nouveau numéro, puis l'inventaire entier et son contenu sont renvoyés ;
- reconnexion : l'inventaire part une première fois sous la forme rangée (`bundle_weight` réel cette fois), puis une
  seconde avec les sacs renumérotés, suivie du contenu de chaque sac.

mc-rs fait de même (`bundle.rs`, conteneur 63 dans `inventory_manager.rs`) : le contenu des sacs tenus est gardé
par numéro pendant que le serveur tourne, et sous la forme rangée dans la sauvegarde du joueur et dans les tuiles
(coffres). La suite a montré deux autres écarts, corrigés : l'inventaire du joueur partait au hasard dans la fenêtre
0 ou dans celle de son écran ouvert, il part toujours dans la fenêtre 0 comme chez BDS ; l'objet au sol avait un
identifiant de pile (`AddItemActor`), que BDS n'envoie jamais. Le banc gardait dans le relevé de BDS les numéros du
joueur d'avant une reconnexion, si bien qu'au rejeu le joueur reconnecté n'était plus reconnu (`parity_cache.go`).

Pinceau (suite `pinceau`, `98-pinceau.json`, 8 harnais, 8 réussis le 18 décembre 2026, rapport
[`banc-pinceau.md`](inventaire/banc-pinceau.md)) : coups à 50, 100, 250 et 500 ms sur du sable et du gravier suspects
posés par `/setblock`, retour en arrière, autre face, sable ordinaire. Ce que fait BDS 1.26.70.3, dans l'ordre de Java
(`BrushableBlockEntity`) :

- chaque usage du pinceau sur un bloc, quel qu'il soit, joue `brush` au centre du bloc ; sur un bloc suspect, le coup
  ne compte qu'une fois par 10 ticks, et un coup trop tôt repousse seulement le retour en arrière ;
- `brushed_progress` passe à 1 au premier coup compté, à 2 au troisième, à 3 au sixième ; BDS envoie alors le bloc
  et la tuile `BrushableBlock` (`brush_count`, `brush_direction` à la face du premier coup, `type`, sans `LootTable`
  après le premier coup ni `isMovable`), et rien quand la progression ne change pas ;
- au dixième coup compté, `LevelEvent` 2021 avec l'état brossé, le bloc devient du sable ou du gravier, les blocs du
  clic sont renvoyés (bloc cliqué, voisin côté face, et le dessus et le dessous de chacun), le pinceau perd un point,
  puis `brush_completed` part au tick suivant ;
- 40 ticks après le dernier coup, le compte perd 2, puis 2 de plus tous les 4 ticks jusqu'à 0, et le bloc et la tuile
  suivent la progression.

mc-rs fait de même (`block/brushable.rs`, branché dans `connection/block_use.rs`) : la tuile naît avec le bloc, avec
la table de butin vide de BDS, et ses compteurs sont sauvegardés ; les deux échéances restent en mémoire, comme
chez Java. BDS renvoie aussi l'inventaire entier après chaque usage et termine l'usage du pinceau au bout de
200 ticks (`CompletedUsingItem`) : le banc ne les compare pas et mc-rs ne les envoie pas. Aucun relevé n'a de vrai
butin (les blocs posés par commande ont la table vide, ceux des structures de mc-rs n'ont pas encore de tuile) : la
table est retirée au premier coup sans être tirée.

Écarts restants (objets « partiel » dans l'inventaire) :

- le sac brûle et libère son contenu. Dans `sacs/bruler`, le second objet apparaît à une position et avec une
  vitesse différentes de celles de BDS. La comparaison conserve les deux champs.
- clés des épreuves : BDS ouvre le coffre-fort (`unlocking`, puis `ejecting`) ou refuse la clé sinistre
  (`vault.insert_item_fail`) ; rien chez mc-rs ;
- la charge de vent n'a ni imprécision de tir ni souffle à l'impact ; l'impact de la boule de glace et de la charge
  n'est pas relevé ;
- intermittent : BDS refuse parfois la laisse au cochon immobilisé. Les objets ramassés qui manquaient de temps en
  temps dans l'inventaire du bot (un ou deux harnais `ramassage-*` par passe) venaient du banc, pas de mc-rs : voir
  « Déroulement d'une suite ».

### Entités et mobs

Suite `entites` (`76-entites.json`, 58 harnais, écrite par `scripts/dev/entities_suite.py`) : `/summon` de chaque
mob ajouté (axolotl, chameau momifié, golem de cuivre, grenouille, frostbite, happy ghast, nautile et nautile zombie,
PNJ, parched, cheval squelette, cube de soufre, têtard, lama de marchand) et des alias `villager` et
`zombie_villager` ; leur œuf d'apparition, plus ceux de l'évocateur et du poisson tropical, dont le lien vers
l'entité était faux ; le coussin et la boule de glace ; le refus de `/summon` pour les seize entités que BDS ne crée
pas ainsi (`agent`, `player`, projectiles et objets) ; les entités créées par leur source : hameçon, potion
persistante, petite boule de feu du blaze, boule de feu du ghast, balle du shulker, charge du breeze, crâne du
wither. Chaque harnais compare la réponse de la commande (dont le nom du mob dans celle du `/kill`) et l'AddActor :
type, position, attributs, métadonnées.

Les valeurs que BDS tire au hasard sortent de la comparaison : variante, couleur, métier, apparence, vie du lama
de marchand, saut du cheval squelette, motif du poisson tropical ; DOOR_BREAKER (une fois sur dix, `mask`) et le
cheval squelette petit (une fois sur cinq, `mask` sur BABY). NO_AI est masqué partout (écart connu, mc-rs le pose sur
ses mobs). La position des deux petits cubes de soufre dépend des sauts du parent avant le `/kill`.

Relevés sur BDS 1.26.70.3 et portés :
- aucun AddActor de mob ne porte BREATHING, golems, blaze et PNJ compris ; mc-rs le levait chez ceux qui ne respirent
  pas ;
- l'échelle (clé 38) et l'absence de gravité viennent du modèle de l'espèce : poisson tropical 1,3, poisson-globe et
  wither squelette 1,2, chat 0,8, lapin 0,6, sans gravité pour les poissons, les volants et le coussin ;
- les projectiles invoqués, les charges des mobs, l'hameçon et la potion persistante partent invisibles et sans
  étiquette, qui arrive au tick suivant ; la balle du shulker part sans HAS_COLLISION ; la potion persistante a son
  propre type (`minecraft:lingering_potion`), le wither tire `minecraft:wither_skull` ;
- le cube de soufre moyen laisse deux petits (variante 1, BABY, 4 PV, boîte 0,49) au retrait du corps, au centre du
  bloc ; le petit cheval squelette a sa boîte de 1,96 × 2,24 ;
- les modèles de métadonnées (`mob_metadata_bds.json`) sont refaits sur BDS 1.26.70.3 : clé 126 à 620, clé 142.

Le 15 décembre 2026 : 58 harnais sur 58. Les tirs de mob (`source-`) commencent par remettre le joueur à sa place :
le souffle de la boule de feu du ghast l'emportait hors de portée du shulker et du breeze du harnais suivant.

Petits des mobs (suite `butin-petits`, 2 harnais, 18 décembre 2026) : `/summon chicken … minecraft:entity_born`
donne chez BDS 1.26.70.3 un poussin (échelle 0,5), que mc-rs faisait adulte, et un poussin ou un veau tué par
`/kill` ne lâche rien. mc-rs lit maintenant dans les définitions vanilla (`build_mob_definitions.py`, champs `born`
et `loot` du petit) si `minecraft:entity_born` donne un petit, `trigger` compris, et si les groupes du petit portent
une table de butin : les petits des animaux n'en ont pas, le butin est dans leur groupe adulte ; ceux du calmar, du
zoglin et du zombie villageois en ont une. Un poussin né d'un œuf lancé suit la même règle : c'est lui qui faisait
échouer de temps en temps `survie-regles/distributeur-projectiles` (une chance sur huit), avec une plume et du
poulet cru en trop chez mc-rs. Vu aussi : BDS fait parfois un bébé nautile par `/summon` sans événement, mc-rs
jamais (`entites/invocation-nautilus`, échec ponctuel).

Observation ouverte (18 décembre 2026, relevé `connexion/mcrs_login.jsonl` de `connexion/paquets-de-connexion`) :
7,5 s après la connexion, le spawner naturel de mc-rs fait apparaître un squelette en (-2,5 ; 44 ; 24,5), avec
l'`AddActor` et le `MobEquipment` de son arc ; dans la même fenêtre, BDS ne fait apparaître que des vaches et des
cochons. Écart possible de la règle d'apparition (lumière, délai des grottes ou pause de BDS au début d'une
partie), pas encore étudié.

### Blocs simples en masse

Suites `blocs-masse` (`74-blocs-masse.json`, 599 blocs en 64 harnais), `blocs-tuiles`, `blocs-vus` et
`blocs-restes`, écrites par `scripts/dev/block_mass_suite.py` (sauf `blocs-restes`, écrite à la main). Chaque bloc
que l'inventaire classait « à évaluer », et chaque double dalle dont la table de butin n'était pas relevée, est posé
par `/setblock`, posé par le joueur quand il a un objet, puis cassé en survie avec l'outil adapté. Par bloc, le banc
compare les changements de blocs, les tuiles, les sons, les événements, les objets lâchés et les orbes d'XP. Ce qui a
été corrigé et ce qui reste : [`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md) § 1 sexies.

Un échec que mc-rs ne corrige pas encore est nommé dans le générateur (`KNOWN_GAPS`, par famille ou par harnais),
qui l'écrit dans le champ `known` du harnais. `block_mass_suite.py report <dossier>` lit ensuite `verdicts.json`,
attribue chaque écart à son bloc par le libellé de la comparaison et écrit `dev-docs/inventaire/blocs-masse.json`.
Il y note aussi la réussite du harnais : ces suites se lancent seules et n'entrent pas dans le tableau
« parity » plus bas. L'inventaire en tire le statut du bloc : « vérifié » si son harnais passe, « fait » si ses
comparaisons sont conformes dans un harnais en échec, « partiel » avec son premier écart sinon.

Cinq comparaisons tiennent compte de ce que BDS fait varier d'un lancement à l'autre :

- le moment des objets lâchés : BDS envoie parfois les objets dans le même lot que la particule de destruction (26
  sur 746 le 15 décembre). Dans une capture où les trois quarts au moins arrivent au tick suivant, ceux-là
  comptent au tick suivant (`mostlyNextTick`, `parity_drops.go`) ;
- les blocs du pont d'échafaudage posé par `/fill` (`blocs-restes/fill-echafaudage`) : BDS les renvoie dans un ordre
  qui change, ils se comparent sans ordre (`"order": "any"`) ;
- les objets des blocs de champignon : à la main, BDS ne lâche rien trois fois sur quatre, et la présence d'un objet
  dans une case ne se compare pas ; mc-rs tire avec les fréquences du relevé de BDS ;
- les sons des blocs infestés : ceux du bloc et l'apparition du poisson d'argent se comparent, pas son cri de prise
  de cible (`mob.warning`), que BDS ne pousse pas pour chaque poisson ;
- les événements d'un bloc que le joueur ne casse pas en survie (lumière, barrière, blocs de commande) : le joueur
  le frappe jusqu'au `/fill` qui le retire, et le nombre de ticks de frappe dépend du tick où tombe la commande,
  d'un côté comme de l'autre. Ils se comparent par valeurs distinctes, et leur nombre à 2 près.

Résultats du 16 décembre 2026 sur BDS 1.26.70.3. La passe complète des quatre suites (`masse9`) a tourné pendant
qu'un jeu occupait la machine : BDS prenait du retard, et 13 harnais n'échouaient que sur le tick des changements,
toujours plus tard chez BDS. Les 20 harnais suspects ont été rejoués machine libre (`relance10`) ; leur verdict
remplace celui de `masse9`, sans tolérance de tick ajoutée. `blocs-tuiles`, `blocs-vus` et `blocs-restes` passent
(6 harnais sur 6, `masse9`). `blocs-masse` passe 47 harnais sur 63 et 532 blocs sur 599 ont toutes leurs
comparaisons conformes. Restent en échec :

- 12 harnais à l'écart nommé : `blocs-de-lumiere-1` et `-2`, `ardoises`, `commandes`, `sculk`, `plantes-1`,
  `vegetaux-2`, `divers-1`, `divers-2`, `infestes`, `techniques` (`masse9`) et `minerais-2` (`relance10`) ;
- 4 harnais rejoués dans `relance10` qui n'échouent que sur le tick des changements de quelques blocs, décalé de 6
  à 38 ticks dans un sens ou dans l'autre : `doubles-dalles-1` (cinq doubles dalles de laine et de béton),
  `cuivre-5` (lanterne de cuivre altéré cirée, cuivre taillé altéré), `metaux` (bloc de diamant) et `vegetaux-1`
  (bloc de rayon de miel). `metaux` et `vegetaux-1` passaient dans des passes précédentes. Ces écarts ne sont pas
  nommés : il faut les rejouer pour savoir s'ils viennent de mc-rs.

La non-régression a montré qu'après ce chantier, un bloc privé d'appui par un changement fait entre deux ticks
tombait un tick trop tôt (`appui`, 122 harnais sur 141 ; § « Voisin qui change » de
[`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md)). Après le correctif, seuls les harnais où BDS retire un bloc
tombé au tick d'après (sa particule, puis l'air ou l'eau 20 à 150 ms plus tard) ont été rejoués : `appui` (133 sur
141, les 8 écarts connus) et 21 autres harnais de `blocs-restes`, `blocs-tuiles`, `blocs-vus`, `casse-duree`,
`casse-vitesses`, `echafaudage`, `panneaux`, `survie-cultures` et `survie-regles`, tous réussis (`cassage-vu` au
second essai, un son de coup en moins chez le joueur qui regarde au premier). Les captures de BDS de `blocs-masse`
n'ont aucun bloc tombé : ses verdicts restent ceux de `masse9` et `relance10`. `commandes` (23 sur 26, les 3 écarts
connus), `blocs`, `casse-conteneurs`, `casse-tuiles`, `etageres`, `survie-blocs`, `survie-liquides` et
`survie-redstone` (tous réussis) gardent aussi leur verdict d'avant le correctif.

Résultats du 17 décembre 2026, après le chantier des blocs partiels (§ 1 sexies de
[`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md)) : `blocs-masse`, rejouée en entier en passes courtes aux
verdicts fusionnés, passe 61 harnais sur 64 et 588 blocs sur 599 ont toutes leurs comparaisons conformes. Restent
`commandes`, `epreuves` (coffre-fort) et `techniques` (liquides). Les quatre décalages de tick du 16 décembre étaient
des variations de BDS : rejoués avec un relevé neuf, ces harnais passent. `minerais-2` et `ardoises` ont chacun
échoué une fois sur la phase du tick de BDS et réussi au relevé suivant. Non-régression du même jour : `appui` 134
sur 141 (écarts nommés), `casse-tuiles`, `casse-conteneurs`, `capteurs` et `juke-box` en entier.

### Alambic

Suite `alambic` (`77-alambic.json`, 14 harnais, écrite par `scripts/dev/brewing_suite.py`) : les 218 mélanges de
BDS (`potion_mixes` et `container_mixes` de `data/recipes/bds.json`), seize alambics par harnais posés en anneau
en y = 200, remplis par `/replaceitem` (réactif, trois fioles, poudre de blaze) et ouverts après 22 s d'infusion.
Chaque harnais compare le contenu des alambics garnis, les données de la fenêtre (`ContainerSetData`) et les sons.

Relevés sur BDS 1.26.70.3 et portés :
- chaque fiole sortie d'une infusion porte `wasJustBrewed` (octet 1) ;
- à l'ouverture d'un four ou d'un alambic, BDS envoie toutes les propriétés de la fenêtre juste avant
  `ContainerOpen`, puis au tick suivant celles qui ne valent pas zéro, comme si rien n'avait été envoyé ; mc-rs les
  envoyait au tick suivant seulement.

Écart laissé hors de la suite : à l'ouverture de tout conteneur, BDS envoie le contenu, renvoie les inventaires du
joueur (fenêtres 0, 120, 124 et 119), puis le contenu une seconde fois ; mc-rs envoie un contenu vide puis le vrai
(astuce de PMMP `sendInventoryContentPackets` contre un défaut du client 1.20.12). La suite ne garde donc que les
alambics dont la case 1 porte une fiole : le filtre `where` du banc indexe maintenant les listes
(`Content.1.Stack.Count`).

Le 16 décembre 2026 : 14 harnais sur 14. `build_inventory.py` rapproche les 74 recettes de potions du pack de leur
mélange, après avoir renommé les anciens noms de réactifs (`speckled_melon`) par `item_id_upgrade_schema.json`.

### Cartes

Suite `cartes` (`78-cartes.json`, 6 harnais) en survie : carte vide utilisée, carte donnée par `/give` puis image
demandée (étape `map_info` du banc, qui envoie `MapInfoRequest` comme le client), copie, agrandissement et verrou à la
table de cartographie, carte posée dans un cadre. Les pixels ne sont pas comparés : les deux mondes n'ont pas le même
terrain, et BDS envoie des rectangles partiels. La suite compare la présence d'une image, les marqueurs, les objets
suivis, l'échelle, l'origine, le verrou et les identifiants des échelles englobantes.

Relevés sur BDS 1.26.70.3 et portés (`crates/mc-rs-server/src/map/`, `connection/maps.rs`,
`station/cartography.rs`) :
- l'identifiant d'une carte est un `ActorUniqueID` pris au compteur des acteurs ; les échelles englobantes
  (`MapsIncludedIn`) en prennent un chacune, à la création pour une carte vide utilisée, sinon la première fois que la
  carte est tenue en main, que le client demande son image, ou qu'elle est copiée ou verrouillée ;
- carte vide utilisée : création (cinq identifiants, échelle 0), carte remplie `{map_name_index, map_uuid}`
  renvoyée avec l'inventaire entier (InventoryContent), son `ui.cartography_table.take_result` ; image vide au tick
  suivant, marqueur un tick plus tard puis tous les 5 ticks, terrain dessiné 21 ticks après la première image ;
- `MapInfoRequest` : création de la carte, puis image entière avec le marqueur et le joueur suivi ;
- table de cartographie : le client envoie `CraftRecipeOptional`, et BDS se fige parfois sur un `CraftRecipe` pour
  ces recettes multiples (plus aucun paquet, sans plantage ni déconnexion au journal). Copie : deux cartes au même
  identifiant. Agrandissement : nouvelle carte d'échelle suivante, centrée sur la grille de cette échelle, objet
  `{map_is_init, map_uuid}`. Verrou : copie verrouillée, identifiant positif hors du compteur (tiré au hasard) ;
- rotation du marqueur en octet signé, sans le masque `& 15` de Java : 252 pour un joueur tourné vers +x ;
- tuile du cadre : `BlockEntityVersion`, sans `isMovable` ; l'objet porte `WasPickedUp`, la chance de le lâcher et
  sa rotation ne partent qu'avec un objet.

Le rendu du terrain est porté d'Allay, couleurs dans `data/map_colors.json` (écrit par
`scripts/dev/build_map_colors.py`). Restent :
- les couleurs de l'eau relevées chez BDS, qui ne suivent pas la règle d'Allay ;
- la position du marqueur sur une carte agrandie (BDS : X = -64 pour x = 0,5 et un centre en 64, mc-rs -63) ;
- les marqueurs des autres porteurs et des cadres ;
- la tuile du cadre vide que BDS envoie après un `/setblock` ;
- l'identifiant d'une carte donnée par `/give`, que BDS met dans l'InventoryContent du `/give` et mc-rs un tick plus
  tard ;
- la carte de localisation améliorée.

Le 16 décembre 2026 : 6 harnais sur 6.

#### Cartes d'exploration

Relevés sur BDS 1.26.70.3 (graine 4817747595384169343, harnais `give-<valeur>`, `tresor-naufrage`, `locate` et
`deja-generees` de la suite `cartes`) et portés (`map/exploration.rs`, `worldgen/structures/exploration.rs`) :
- la carte tirée dans un coffre ou un échange porte `map_display_players`, `map_regenerate` et un `map_uuid` dès le
  tirage ; au premier tick dans l'inventaire, BDS envoie l'image de cette carte, puis la remplace par une carte
  cherchée depuis le joueur et retire `map_regenerate`. `/give filled_map 1 <valeur>` donne une carte cherchée depuis
  le joueur, avec `map_display_players` ;
- une carte d'exploration prend cinq identifiants au compteur, un par échelle de 0 à 4 ; elle garde celui de
  l'échelle 2 et les deux suivants sont ses `MapsIncludedIn` ;
- échelle 2, centre sur la grille de 512 blocs autour de la structure, `unlimitedTracking` ; un repère de rotation 8,
  blanc, sans nom, et la structure suivie comme bloc en (x, 64, z) (point de génération de la chambre d'épreuves) ;
- icônes : trésor 4, manoir 14, monument 15, villages 17 à 21, temple de la jungle 22, cabane de sorcière 23, chambres
  d'épreuves 24, camps 25, cité antique 26, mine 27, pyramide du désert 28, ruines chaudes 29 ;
- la structure visée est celle que donne `/locate structure <type> true` depuis le lieu du tirage : la plus proche
  dont le chunk n'est pas encore généré, de la variante de la destination (village d'un biome, temple, ruines
  chaudes). Trois cartes de suite visent le même trésor ;
- le joueur hors de la carte est l'icône 6 tant qu'il est à moins de 320 cases de carte du centre, puis 13 avec
  `unlimitedTracking` ;
- la réponse de `/give` nomme la carte (« Treasure Map »), d'après `item.map.exploration.<destination>.name`.

`/locate structure` refuse aussi, comme BDS, une structure d'une autre dimension (bastion, forteresse et cité de l'End
depuis l'Overworld), et `useNewChunksOnly` saute les chunks déjà générés.

Le 17 décembre 2026 : 22 harnais sur 32. Le 18 décembre : 28 sur 32, les camps abandonnés sont trouvés. Une carte de
camp vise le camp de sa structure (`structures/abandoned_camp.rs`) : grille `random_spread` de 37 chunks, écart 8, sel
91231127, tirée par `java.util.Random` ; dans chaque candidat, les 18 structures de l'ensemble
`minecraft:abandoned_camp` sont tirées au poids dans `setLargeFeatureSeed` comme le fait Java, et la première dont les
étiquettes `has_biome_tag` acceptent le biome à son point de génération l'emporte. Ce point est le centre de la tente
de départ (dix gabarits par biome, rotation tirée), à la première hauteur libre : BDS suit exactement ce point, hauteur
comprise, pour les huit camps relevés. Dans le premier anneau de régions qui a un camp, BDS vise le plus proche par ce
point (le camp de bouleaux de (228, 1277) et non celui de (-1091, 708), rencontré avant dans l'ordre `rx`, `rz` des
autres structures). Les camps ne sont ni posés dans les chunks ni rendus par `/locate structure`. Restent :
- le repère de trois camps sur huit (`give-15`, `give-20`, `give-21`) : BDS le décale d'une case de carte par rapport
  au point suivi, sans lien trouvé avec la forme du camp assemblé par mc-rs ;
- les chambres d'épreuves (valeur 22) : BDS saute les cinq candidats les plus proches sans qu'un relevé l'explique,
  et vise (89, 647) même après la visite de ce chunk ;
- les pixels : BDS dessine le terrain autour de la structure avant que le joueur y aille, mc-rs non (non comparés).

### Tables de butin et échanges

Suites `butin-1` à `butin-8` (`78-butin-<n>.json`, écrites par `scripts/dev/loot_suite.py build`) : les 212 tables de
BDS hors blocs (coffres, tonneaux, entités, équipement, pêche, distributeurs, pots, générateurs des chambres
d'épreuve), chacune tirée 300 fois par `/loot spawn` sur une grille de 24 × 24 cases espacées de deux blocs, au-dessus
d'un sol de pierre. Les objets d'un tirage se reconnaissent à leur point d'apparition. La comparaison (`loot` du banc,
`parity_loot.go`) compte, pour chaque objet, le nombre de tirages qui le donnent (test binomial exact, seuil 1e-4),
et compare les quantités, l'usure et les niveaux d'enchantement par un test de Welch (|t| > 4,4). Les clés NBT et les
enchantements entrent dans les marques. Le banc garde tous les paquets d'une suite en mémoire, et BDS envoie une
dizaine de mouvements par objet tombé : 27 tables par suite au plus.

Suite `echanges` (`78-echanges.json`, `loot_suite.py build-trades`) : 60 bibliothécaires et 20 villageois de chacun
des autres métiers apparaissent par `minecraft:become_<métier>`, puis leur écran d'échange s'ouvre une fois. Chaque
offre est comparée : objets, conditions (utilisations, expérience, multiplicateurs), paliers, prix et niveau des
livres enchantés. Le marchand ambulant est dans la même suite.

Données : `build_loot_tables.py` relit les tables des packs vanilla de BDS 1.26.70.3. 177 des 181 tables de mc-rs
étaient identiques ; quatre ont changé (mine abandonnée, cité antique, igloo, arpenteur) et 33 manquaient (coffres de
village dont `village_bundle`, récompenses des chambres d'épreuve, camp abandonné, `ancient_city_ice_box`, tables du
frostbite, `empty`). `build_trading.py` relit les tables d'échange de `bedrock-samples` 1.26.70.3, absentes des packs
de BDS : celles du bibliothécaire manquaient, et plusieurs ont pris le format à groupes de 1.26.10.

Relevés sur BDS 1.26.70.3 et portés (`loot_table.rs`, `commands/execution.rs`, `entity_interact/trading.rs`) :
- `/loot spawn` pose les objets au coin du bloc visé (x et z arrondis vers le bas, y entier + 0,125) avec l'élan d'un
  objet lâché ; mc-rs les posait au point exact, sans élan ;
- les anciens noms des tables (`horsearmoriron`, `dye` de donnée 4, `record_13`) passent par
  `item_id_upgrade_schema.json`, comme les objets d'une sauvegarde ; une table imbriquée (`loot_table`), les pools
  portées par une entrée et les paliers (`tiers`) sont suivis ;
- une pile tirée au-delà de la taille maximale de l'objet est coupée (potions par une) ; le gâteau des chambres
  d'épreuve reste en une pile de 1 à 4 ;
- la flèche à effet porte l'identifiant de sa potion plus un ;
- `enchant_random_gear` enchante dans `chance` × 0,75 des cas en Normale (hache du vindicateur 60 sur 300 pour 0,25,
  arc du squelette 22 sur 300 pour 0,1), le facteur de difficulté locale déjà relevé pour l'équipement des mobs ;
  `random_regional_difficulty_chance` prend le même facteur. L'équipement des mobs passe maintenant par le même
  tirage que `/loot` (son interpréteur à part dans `mob_equipment.rs` est retiré) ;
- un frostbite sur quatre reçoit à l'apparition la table `frostbite_ranged_equipment` (boule de glace dans l'autre
  main), comme l'événement `minecraft:entity_spawned` de sa définition ;
- bibliothécaire : 9 offres sur 5 paliers ; livre enchanté par `enchant_book_for_trading`, enchantement au hasard
  parmi tous sauf Agilité des âmes, Furtivité et Rafale de vent (aucun sur les 59 bibliothécaires de BDS), niveau au
  hasard, prix 2 + 3 × niveau + un tirage dans [0 ; 5 + 10 × niveau[, doublé au trésor, plafonné à 64 ;
- `num_to_select` à -1 (tailleur de pierre) prend tout le groupe, dans l'ordre de la table ;
- les anciens noms des tables d'échange (`fish`, `clownfish`, `turtle_shell_piece`, `horsearmorleather`, `map`)
  passent par le même schéma de mise à jour que ceux des tables de butin ;
- `random_dye` garde l'armure de cuir et lui donne `customColor` (entier ARGB opaque) : moyenne entière, canal par
  canal, d'une à trois teintures. Les 91 armures des maroquiniers de BDS s'expliquent toutes ainsi ; mc-rs tirait
  une teinture à la place de l'armure ;
- `exploration_map` donne `filled_map` à la valeur de la destination, avec `map_display_players` et
  `map_regenerate` : monument 3, manoir 4, trésor 5, villages 7 à 11, temple de la jungle 12, cabane des marais 13,
  chambres des épreuves 14, camps abandonnés 15 à 22, cité antique, puits de mine, pyramide du désert et ruines
  chaudes 23 à 26 (`map/mod.rs`). Le banc confirme chaque valeur tirée seule (3, 4, 5, 8, 10, 14) et les ensembles
  des coffres du camp ; l'ordre à l'intérieur d'un ensemble suit les noms `item.map.exploration.*` du pack ;
- la condition `biome_has_tag` est évaluée : le coffre commun du camp abandonné ne donne pas la carte du camp de
  son propre biome. `/loot` prend le biome de l'origine de la commande ; mc-rs ne la connaissait pas, et ce tirage
  de carte échouait toujours (une pile de moins que chez BDS) ;
- les choix filtrés du cartographe (`filters` : `in_overworld`, `is_mark_variant`) sont évalués : un villageois des
  plaines (variante de marque 0, comme chez BDS dans le monde du banc) vend la carte d'un village de taïga ou de
  savane ;
- `set_potion` des échanges : flèches à effet du flécheur, identifiant de la potion plus un (lenteur 18, dégâts 24) ;
- `priceMultiplierB` est celui du second objet demandé dans la table, 0 sans valeur (bibliothécaire 0,2, boussole
  du cartographe 0) ; mc-rs envoyait toujours 0 ;
- le marchand ambulant n'a qu'un palier (`TierExpRequirements` à une entrée) ;
- Châtiment et Fléau des arthropodes ont la puissance de Java (5 + 8 × (niveau − 1), plage 20) : BDS vend des haches
  en diamant à Châtiment III enchantées au niveau 17, que la formule d'Allay (8 × niveau + 3) interdisait.

Le comparateur du banc ne compare plus une moyenne quand un côté a moins de trois valeurs : le niveau d'un
enchantement tiré une ou deux fois différait par hasard (bibliothécaire, forgeron d'armes).

Résultats du 16 décembre : `echanges` 14 harnais sur 14 ; tables de butin 207 sur 212, les cinq autres ne diffèrent
que par `map_uuid` des cartes au trésor. Non-régression dans la même passe : `commandes` 28 sur 29 et `postes` 19 sur
20 (écarts connus : `/clear` et la meule), `villages` 8 sur 8, `entites` 58 sur 58, `casse-conteneurs` 13 sur 13 ; puis `casse-tuiles` 13 sur 13 et
`blocs-masse` 51 sur 63 (les onze écarts connus, et `planches-1`, premier harnais de la suite, passé seul au second
essai).
Inventaire : tables de butin 232 vérifiées, 96 faites, 10 partielles, aucune absente (avant : 25 vérifiées,
275 faites, 5 partielles, 33 absentes) ; échanges 14 vérifiés, 13 faits, aucun absent (avant : 22 faits,
5 absents). `scripts/dev/loot_suite.py report` écrit les verdicts lus par l'inventaire dans
`dev-docs/inventaire/butin.json` et `echanges.json`.

Le banc suit aussi l'écran d'échange ouvert par UpdateTrade seul, sans ContainerOpen : avant, l'étape `close` ne le
fermait pas, et BDS ignorait les clics suivants sur un villageois (un seul écran sur toute la suite).

Le 17 décembre, les cartes d'exploration ont leur `map_uuid` (« Cartes d'exploration ») : `chests/shipwreck` et
les deux ruines sous-marines passent, ainsi que le coffre secret du camp abandonné ; `echanges` reste à 14 sur 14.

Le 18 décembre, les camps abandonnés sont trouvés (« Cartes d'exploration ») : le coffre commun du camp passe, ses
huit cartes de camp ont leur `map_uuid` comme chez BDS ; le coffre secret et le tonneau du camp restent conformes.
Les valeurs des cartes de camp étaient fausses pour 15 à 18 : bambous 15, bouleaux 16, cerisiers 17, forêt tachetée
18 (noms rendus par `/give` sur BDS).

Restent :
- les coffres et tonneaux posés avec une `LootTable` se remplissent à l'ouverture comme avant, sans être comparés,
  et sans le biome de leur position (`biome_has_tag` les traite comme des plaines) ;
- la variante de marque du villageois (biome du village) n'est jamais posée par mc-rs : un villageois né dans la
  neige vend les cartes d'un villageois des plaines ;
- le nombre de teintures de `random_dye` suit Java (deuxième à 30 %, troisième à 20 %) : BDS en a mélangé trois sur
  9 armures de 91, contre 5,5 attendues, écart que le banc ne mesure pas encore.

### Apparition naturelle

Suites `apparition-*` (`87-apparition-*.json`, écrites par `scripts/dev/spawn_suite.py`). Un harnais par site : le bot va au
point où BDS trouve le biome, attend les chunks, puis l’étape `spawns` (`parity_spawns.go`) relève pendant 60 s les mobs qui
apparaissent. La console tue tous les mobs chaque seconde, ce qui laisse les plafonds ouverts. Sous terre et dans `hell`,
une barrière tient le bot, qui tombait dans le premier trou.

| Champ de `{"spawns": …}` | Sens |
|---|---|
| `seconds` | durée du relevé |
| `cull` | tuer les mobs chaque seconde |
| `since_login` | garder ce qui est apparu depuis la connexion, pour les premières secondes d’une partie |

Les `AddActor` d’un même point et d’un même tick forment un groupe ; les nageurs d’une même colonne aussi, jusqu’à quatre
blocs de hauteur. La comparaison teste le débit, la part et la taille des groupes de chaque espèce, les petits, la distance,
la hauteur, le sol et la place dans le bloc, au seuil de 2e-5 par test. Sous 40 groupes d’un côté, le harnais échoue avec
« trop peu de groupes » : il ne permet pas de conclure.

Résultats du 22 décembre 2026, une passe par site et un tour de reprise
([`banc-apparition.md`](inventaire/banc-apparition.md)) : 16 sites sur 26 sans écart au seuil. `patrouilles-apparition`
passe (3 harnais sur 3). `raids-joueur` aussi (2 sur 2), mais elle a été jouée avant les dernières corrections sur
l’annonce des mobs naturels, le piglin zombifié et la disparition des groupes montés ; cette dernière correction n’a que
des tests unitaires, faits après toutes les passes.

Le débit de jour manquait chez mc-rs. Un corps garde sa place dans le plafond jusqu’à son retrait, un point que mc-rs
ignorait ; depuis la correction, les six sites de `apparition-jour` donnent 65, 42, 49, 42, 54 et 45 groupes contre 69, 47,
39, 49, 51 et 52 chez BDS au premier tour.

Sept sites n’ont pas assez de groupes pour conclure, et rien n’y est prouvé : `desert`, `mangrove-swamp`,
`crimson-forest` et les quatre grottes. Trois ont un écart :

- `frozen-ocean` : 2,52 groupes par seconde contre 1,27. La morue en fait 28 contre 6 et presque toutes les espèces de la
  glace sont trop nombreuses, comme avant l’ouverture de la glace. Cause inconnue.
- `soulsand-valley` : blazes, wither squelettes et piglins zombifiés de la forteresse, au coin du bloc chez BDS, absents
  chez mc-rs. L’écart de taille des groupes de piglins zombifiés relevé au même passage est corrigé depuis, sans rejeu de ce
  site.
- `the-end` : 96 endermen de BDS sur 221 sont annoncés hors du centre de leur bloc, déjà téléportés. Leurs groupes se
  défont et leur débit double en apparence : 221 endermen chez BDS et 264 chez mc-rs.

Autres écarts :

- la chauve-souris fait 32 groupes contre 7 dans les quatre grottes, sans que les harnais, trop pauvres, la signalent ;
- `is_snow_covered` (lapin) reste toujours faux et `weight.rarity` (tatou, loup) est ignoré, faute de mesure ;
- les compagnons du chameau momifié et du noyé monté reçoivent un `UpdateAttributes` après leur `AddActor`, pas chez BDS ;
- à la mort d’un des deux, BDS envoie un `SetActorLink` de retrait, mc-rs seulement pour le cheval zombie ;
- après `/summon` avec `minecraft:spawn_with_rider` ou `minecraft:as_rider`, les compagnons ne disparaissent jamais chez
  mc-rs. BDS n’a pas été relevé.

### Patrouilles de pillards

Suite `patrouilles` (`88-patrouilles.json`) : pillards et vindicateurs invoqués avec les événements de leur
définition. Le capitaine (`minecraft:promote_to_patrol_captain`, `minecraft:spawn_as_illager_captain`) a chez BDS
1.26.70.3 la variante 1 et le drapeau d'entité 82 (`Captain`, bit 18 de la clé 92). Il porte la bannière sinistre sur la
poitrine : MobArmourEquipment juste après l'AddActor, avant le MobEquipment de son arme, arbalète ou hache de fer. À sa
mort, la bannière tombe toujours (`slot_drop_chance` 1 de la poitrine) et la table `pillager_captain` donne une fiole
sinistre s'il est tué par un joueur. Le suiveur (`minecraft:spawn_as_patrol_follower`) reste un pillard ordinaire.
mc-rs garde le rôle dans les groupes `definitions` de la sauvegarde. La bannière allait sur la tête : elle va
maintenant sur la poitrine, et l'armure part avant les mains pour tous les mobs.

Suite `patrouilles-apparition` (`88-patrouilles-apparition.json`) : la règle `minecraft:pillager_patrol` attend
6 000 secondes d'âge du monde, puis tire une chance de 20 % toutes les 600 à 660 secondes, d'où une patrouille par
heure environ en moyenne. Le banc porte une copie de sa condition « normal » dans un pack de comportement (`spawn_rules`
du monde de la suite, `[world] behavior_packs` chez mc-rs), avec un délai de 2 s, une chance de 100 et un âge de 0.
BDS ignore une règle `minecraft:pillager_patrol` venue d'un pack, même sans délai : la copie est rangée sous
l'identifiant `minecraft:pillager`. Le minuteur du délai est partagé par identifiant : celui de
`minecraft:pillager_patrol_normal` reste celui de la règle du jeu, et la copie a son propre identifiant de délai. Chez
BDS, la patrouille naît sur un point de surface à 24 à 48 blocs du joueur, tous ses membres sur le même bloc, à
0,49 bloc du coin. Le premier membre est capitaine, les autres sont suiveurs. Les patrouilles relevées comptaient 1 à
4 pillards, de nuit seulement (luminosité 0 à 7), et aucune quand `/mobevent minecraft:pillager_patrols_event false`.

mc-rs lit maintenant les conditions déclenchées par un événement (`crate::raid::patrol`) : événement de `/mobevent`,
âge du monde (`current_tick` de `level.dat.json`), minuteur par identifiant, joueur hors d'un village. Une condition
ouverte passe avant le tirage au poids. Écarts restants :

- la direction du capitaine est tirée au hasard dans un carré de 512 blocs ; les deux capitaines relevés sont partis vers
  les x négatifs, trop peu pour en tirer une règle ;
- le filtre du village ne lit que les bornes élargies de `village_border_tolerance`, pas la portée `distance` ;
- les minuteurs des délais ne sont pas sauvegardés : un redémarrage les relance ;
- à la mort d'un capitaine, BDS lâche son équipement avant la fiole de la table de butin, mc-rs la fiole d'abord ;
- chez BDS, les patrouilles de la copie sont arrivées toutes les 3 à 5 s, contre 2 à 4 s chez mc-rs. Le banc ne compare
  pas ce rythme : la règle du jeu le règle à dix minutes.

La marche est relevée par la suite `patrouilles-marche` (deux patrouilles suivies 40 s). Le capitaine avance sans arrêt
à 1,6 bloc/s, 62 blocs presque en ligne droite. Ses suiveurs partent quand il est à 5 blocs environ, puis vont d'un point à
l'autre autour de lui à 3,3 blocs/s, devant comme derrière. L'écart de vitesse moyenne du premier essai (3,14 chez BDS
contre 4,08 chez mc-rs) venait du chemin : sans marche de patrouille, les pillards de mc-rs flânaient à leur pleine
vitesse, avec des arrêts. mc-rs suit maintenant ces règles (`raid/patrol_walk.rs`) : les deux
harnais passent, avec 3,07 et 3,15 blocs/s contre 3,40 et 3,14 chez BDS, capitaine et suiveurs confondus.

### Raids

Suites `raids`, `raids-facile` et `raids-difficile` (`88-raids*.json`) : un village d'un habitant (un lit, un villageois
enfermé dans du verre), le joueur dans ses bornes, `bad_omen` donné par `/effect`, chaque vague tuée par `/kill` 20 s
après son apparition. Chaque harnais finit son raid, par la victoire ou par la défaite (villageois tué) : un raid
laissé en cours passe au harnais suivant, qui reçoit alors ses vagues. PMMP n'a pas de raids ; tout vient des relevés
de BDS 1.26.70.3 et des définitions du pack (`player.json`, `villager_v2.json`, `minecraft:spawn_for_raid` et
`minecraft:behavior.celebrate` des illageois).

Le présage passe par la définition du joueur. Un tick après l'ajout de `bad_omen`, BDS joue `apply_effect.bad_omen` puis,
le joueur étant dans un village, envoie la statistique `ActorDefinition` `minecraft:gain_raid_omen`, retire `bad_omen`
(MobEffect de retrait avec la durée restante), ajoute `raid_omen` pour 30 s avec ses particules et l'animation d'écran 36
(`OnScreenTextureAnimation`, l'identifiant de l'effet). Au tick suivant : `apply_effect.raid_omen` et
`minecraft:clear_add_raid_omen`. `raid_omen` est toujours au niveau 0 (le groupe `minecraft:add_raid_omen` ne donne pas
d'amplificateur) ; un joueur qui l'a déjà perd son `bad_omen` sans autre MobEffect. Le présage se gagne aussi pendant un
raid du village, et pas dans un village dont le dernier villageois est mort. À la fin des 30 s : `minecraft:trigger_raid`,
retrait de `raid_omen`, puis un tick plus tard `minecraft:remove_raid_trigger` et la première barre. Sur un village déjà
en raid, le déclenchement ne change ni le nombre de vagues ni la barre.

La barre est un SHOW renvoyé chaque seconde, rouge, sous l'identifiant du joueur qui la reçoit, jamais retirée par un
HIDE. Avant chaque vague, elle se remplit en 15 s (titre `raid.name`) ; la vague apparaît au bout. Pendant le combat,
elle suit la vie restante des pillards de la vague sur leur vie totale (ravageur seul en vie sur 3 pillards et un
ravageur : 100 sur 172, soit 0,581). Le titre reste `raid.name` tant que trois pillards ou plus sont en vie, puis passe
à « %raid.name - %raid.progress 2 », « 1 », « 0 » ; la vie suit le titre avec environ 1 s de retard, le temps de
l'animation de mort. Une vague vaincue donne 2 s de « %raid.progress 0 », barre vide, puis la préparation suivante.
Après la dernière, la statistique `RaidUpdate` (vague 5 sur 5, gagné), l'animation 29 du Héros du village, le drapeau
`Celebrating` (93) levé sur les villageois, qui tirent une fusée toutes les 2 à 7 s (une étoile en éclat, vol 1), et la
barre « %raid.name - %raid.victory » pendant 30 s. L'effet Héros du village n'est pas venu quand les
pillards étaient tous tués par `/kill`. Il vient au joueur en survie qui a frappé à mort un pillard de chaque vague
(`raids-joueur/heros`, en facile) : niveau 0, 48 000 ticks, sans particules. La condition exacte entre ces deux cas n'est pas
établie ; mc-rs le donne au joueur qui a frappé au moins un pillard mort depuis.

Quand le dernier villageois du village meurt, la barre passe au tick suivant à « %raid.name - %raid.defeat » en gardant
son remplissage, sans statistique `RaidUpdate`, pendant 30 s. Chaque pillard en vie finit d'abord sa marche, puis lève
le drapeau 93 au tick où il s'arrête et joue `celebrate` toutes les 2 à 7 s en sautant pendant 30 s
(`minecraft:start_celebrating`, que le village envoie aux illageois). Sept fêtes relevées ont commencé 12 à 30 s après la
défaite. Chaque pillard marche vers son propre point des bornes du village, qu'il quitte pour un autre
comportement une fois atteint ; il part le plus souvent 3 à 5 s après son apparition, l'intervalle `minecraft:dweller`. La
première barre du raid affiche parfois « %raid.progress 0 » avant « raid.name », selon le tick où elle tombe, et un
titre « %raid.progress 2 » ou « 1 » peut apparaître ou non entre deux `/kill` : le banc ne compare ces titres que
dans le harnais `seuil`, qui espace ses tirs de 4 s.

Chaque vague apparaît autour d'un point tiré à 40,8 à 63,8 blocs du centre du village (25 vagues relevées), chaque
pillard à 4 blocs au plus de ce point sur chaque axe, au coin d'un bloc. BDS envoie les sons `spawn`, puis la
statistique `RaidUpdate` (vague à partir de 0, nombre de vagues, pas encore gagné), puis le cor `raid.horn` au point
d'apparition. La composition ne varie pas d'un raid à l'autre (cinq raids en normal, trois en facile, un en
difficile) ; le facile joue les trois premières vagues, le normal les cinq premières, le difficile les sept :

| Vague | Composition |
|---|---|
| 1 | 4 pillards |
| 2 | 3 pillards, 2 vindicateurs |
| 3 | 3 pillards, un ravageur |
| 4 | 3 sorcières, 3 pillards |
| 5 | 4 vindicateurs, un évocateur, deux ravageurs dont un monté par un pillard |
| 6 | 5 pillards, 2 vindicateurs, un évocateur |
| 7 | 6 vindicateurs, une sorcière, 2 évocateurs, deux ravageurs montés par un pillard et par un évocateur |

La barre arrive au joueur jusqu'à z = 60,5 et plus à 70,5, pour des bornes de village qui finissent à z = 32
(`raids-redemarrage/portee`). BDS garde à part les bornes du raid, plus larges de 32 blocs sur chaque axe (`RX0` à `RZ1` de
`VILLAGE_*_INFO`) ; mc-rs prend cette portée.

Un redémarrage pendant une vague laisse le raid continuer, avec ses pillards et sa barre (`raids-redemarrage/redemarrage`).
BDS l'écrit dans `VILLAGE_*_RAID` (vague, nombre de vagues, pillards, point d'apparition, `State` 3 pendant le combat, vie
totale) ; mc-rs écrit ces champs et y ajoute son étape. Seule la base d'après la passe est gardée, la copie d'avant le
redémarrage a manqué : le sens de `Ticks` et sa valeur à l'arrêt ne sont pas établis. Un joueur qui a frappé des pillards avant
le redémarrage n'est plus compté comme participant chez mc-rs ; BDS n'est pas relevé sur ce point.

mc-rs suit ce déroulé dans `crate::raid` (`raids.rs`, `waves.rs`, `celebration.rs`). Chaque illageois du raid marche
vers son propre point des bornes du village (`raid/march.rs`) et vise les villageois adultes qu'il voit (pillard et
ravageur 16 blocs, vindicateur 12, évocateur 20). Ceux du pillard et du vindicateur lâchent en plus les émeraudes de
`raider_drops`. La statistique `PlayerDied` porte `in_raid` pour un joueur pris dans un raid. Les suites `raids`,
`raids-facile`, `raids-joueur` et `raids-redemarrage` passent (11 harnais sur 11 le 22 décembre 2026) ; `raids-difficile`, réussie
plus tôt ce jour-là, n'a pas été rejouée après ces corrections. Écarts restants :

- la condition de l'effet Héros du village, établie seulement pour deux cas (voir plus haut) ;
- un pillard dont le point est inaccessible continue d'essayer et ne fête pas ; un pillard qui monte un ravageur a son propre
  point, qu'il peut ne jamais atteindre ;
- un raid n'a pas de durée maximale : un pillard parti dans un chunk qui n'est pas rechargé garde la vague en cours. Les
  définitions de Mojang (`minecraft:raid_configuration`) ne donnent aucune durée et BDS n'est pas mesuré sur ce point. Un
  pillard ou un villageois absent de son dernier chunk une fois celui-ci relu n'est plus attendu ;
- un raid gagné ou perdu, en fête, et le présage d'un joueur ne sont pas gardés par un redémarrage : non relevés ;
- un golem invoqué avec `minecraft:from_village` rejoint le village chez BDS, pas chez mc-rs ;
- la distance du point d'apparition est tirée uniformément entre 40 et 64 blocs, loi non vérifiée ;
- le vex ne vise pas encore les villageois, et aucun illageois ne vise les golems ;
- un raid n'est pas sauvegardé : un redémarrage l'arrête.

### Four et meule

`survie-outils/four` échouait par contrecoup : chez BDS, la casse d'un bloc de `pierre` aboutissait parfois au
début du harnais suivant et détruisait le minerai de fer qu'il venait de poser, d'où un fer brut et un lingot de
moins tout au long de la suite. Relancée le 16 décembre 2026, la suite passe entière (10 harnais sur 10).

`postes/meule` reste en échec : BDS répond statut 9 (`InvalidCraftResult`) à toutes les demandes du banc. Le
18 décembre 2026, une suite d'essai hors du dépôt a repris la question avec la forme du schéma Mojang 1.26.70
(`ItemStackRequestCraftRepairAndDisenchantAction` : identifiant en `ItemStackNetIdVariant`, soit un entier de 32
bits non compressé, nombre de fabrications, coût compressé), que gophertunnel écrit à l'identique. Rien n'est accepté :
l'identifiant 0 et les quatorze recettes multiples de BDS, un coût de 0 à 3, avec ou sans `CraftResults` (rang 20
depuis 1.26.60) portant la pioche sans NBT, avec `Damage`, avec `RepairCost` ou les deux, la pioche enchantée posée
dans l'entrée (conteneur 50, case 16) ou dans la case additionnelle (conteneur 51, case 17), et deux pioches à
réparer. La pose est acceptée (statut 0), la fabrication jamais ; BDS ne rend pas non plus à la fermeture un objet
resté dans la meule. Les essais plus anciens avaient couvert un coût jusqu'à 60 et l'épée. Statut 9 désigne un
résultat de fabrication introuvable, distinct d'un objet de résultat refusé (11) : BDS ne calcule pas de résultat
pour ces demandes, et ce qui lui manque ne se voit ni dans le schéma ni chez gophertunnel. dragonfly et Allay ne
contrôlent ni le coût ni l'identifiant ; mc-rs retire les enchantements et rend l'XP comme eux. Il faut une capture de
la demande que le vrai client envoie à la meule.

### Armes, bouclier et capteurs

Trois suites jouées contre BDS 1.26.70.3 : `armes` (`79-armes.json`, 15 harnais : arbalète, trident, lance),
`bouclier` (`79-bouclier.json`, 5) et `capteurs` (`79-capteurs.json`, 15 : capteur de lumière, cible, pupitre,
capteurs sculk). Le 16 décembre 2026 : 35 harnais sur 35, dont `bouclier/fleche-renvoyee` après un relevé de BDS
refait (`-refresh-bds`) : la flèche tirée par BDS dévie au hasard et manque parfois le joueur.

Relevés de BDS repris par mc-rs :
- arbalète : charge de 20 ticks, moins 4 par niveau de Charge rapide (Allay donne 25) ; sons de charge au premier
  tick, à mi-charge et à la fin ; flèche à 3,15 blocs par tick, partie 0,1 bloc sous les yeux comme celle de l'arc
  et le trident ; Tir multiple use l'arbalète de 3 points et ne retire qu'une flèche ; une fusée en main secondaire
  est chargée puis tirée à la place des flèches (3 points d'usure) ;
- Perforation : la flèche retouche au tick suivant les zombies déjà traversés (son `bow.hit`) sans les blesser ni
  user un niveau ; Perforation IV blesse cinq zombies alignés ;
- un zombie blessé par un joueur en créatif ne le prend pas pour cible : mc-rs oublie la riposte contre un joueur
  qu'il ne peut pas attaquer ;
- Impulsion : le trident ne s'use pas, son à 0,9 bloc au-dessus des pieds, drapeau 56 (attaque tournoyante) et
  hauteur de boîte 0,6 pendant 20 ticks ;
- Ruée : le serveur ne fait que dépenser l'épuisement du coup (0,1) ; l'élan vient du client. L'épuisement part au
  client à chaque changement (UpdateAttributes), ce que PMMP ne fait pas ;
- le zombie qui frappe joue `attack` à mi-hauteur de sa boîte (le zombie-villageois n'en joue pas) ;
- bouclier : son de parade aux yeux, sans type d'entité ; un coup de hache le désactive avec le son `break` au
  type du joueur, 0,745 bloc au-dessus des pieds ; un coup paré entre joueurs joue quand même `attack.strong`, à
  0,9 bloc au-dessus des pieds de l'attaquant ;
- cible : puissance `ceil(15 × (1 − 1,5 × d))`, d étant la distance du point touché au centre de la face (onze tirs,
  d de 0,10 à 0,44) ; Java prend le plus grand des deux écarts avec une pente de 2, Allay leur moyenne avec une
  pente de 1 ;
- capteur de lumière : la pluie et l'orage assombrissent le ciel (10 à midi sous l'orage) ; inversé d'un clic, il
  passe directement à sa nouvelle puissance ;
- pupitre : le comparateur lit 15 dès qu'un livre est posé, quelle que soit la page ; une page tournée renvoie le
  bloc et sa tuile avec la nouvelle page, puis le pupitre émet deux ticks à partir du tick suivant. La position de
  `LecternUpdate` est un `BlockPos` à trois entiers signés : mc-rs lisait Y sans signe et ignorait le paquet. BDS
  ne garde les pages écrites par `BookEdit` qu'une fois le livre ouvert ; `BookEdit` est porté de PMMP ;
- capteurs sculk : un bloc posé ou cassé par un joueur les réveille au bout d'autant de ticks que de blocs
  parcourus ; puissance selon la distance, fréquence 13 (bloc posé) ou 12 (bloc cassé) au comparateur, phase active
  de 30 ticks (10 pour le calibré) puis 10 de recharge.

Le banc trie désormais les nombres par leur valeur dans les comparaisons `any` et `set` : triés en texte, `-0` passait
avant `-0.546`, et les trois flèches du Tir multiple s'appariaient mal dès que le tir de BDS déviait de quelques
millièmes.

Restent, sans harnais ou non comparés :
- dégâts d'une flèche d'arc entre joueurs : 10,27 points chez BDS, 6 chez mc-rs (`bouclier/fleche-sans-bouclier`
  ne compare pas la santé) ; l'usure du bouclier par une flèche n'est pas comparée non plus ;
- l'éclaboussure du zombie mouillé touché par le trident (`trident-empalement` ne compare que les sons du trident) ;
- l'impulsion du pupitre à la page tournée, que BDS n'envoie pas à chaque fois ;
- la dispersion aléatoire du tir d'arbalète, que mc-rs n'a pas ;
- la cible touchée dans un coin (d au-delà de 0,44) ;
- l'attaque tournoyante d'Impulsion, qui ne blesse pas les entités touchées ;
- les autres sources de vibration du sculk (pas, projectiles, explosions), la laine qui les bloque et la fréquence
  d'entrée du capteur calibré ; les écarts de `blocs-masse/sculk` (orbes d'XP, orientation, phases) restent ;
- le son `attack` des autres mobs de mêlée.

### Wither, monstres, effets et enchantements

Quatre suites jouées contre BDS 1.26.70.3 en difficulté normale : `wither` (`86-wither.json`, 10 harnais),
`monstres` (`86-monstres.json`, 8), `fleches-joueurs` (`86-fleches-joueurs.json`, 9) et `effets`
(`86-effets.json`, 7). Le 16 décembre 2026 : 34 harnais sur 34. Rapport :
[`inventaire/banc-monstres-wither.md`](inventaire/banc-monstres-wither.md).

Wither (`mob_wither.rs`, tir dans `ai/executor.rs`) :
- construction : le dernier des trois crânes posé par le joueur sur un T de sable des âmes aux coins du bas vides ;
  un crâne posé par `/setblock` ou un coin occupé ne construit rien. Les sept blocs passent à l'air et le wither
  apparaît au centre du bloc du bas, décalé d'un bloc vers les x ou les z croissants selon l'axe du T ;
- charge de 200 ticks : la clé 48 descend de 200 à 0, la vie monte de 1 par pas de 3 jusqu'à son maximum (450 en normal), le son d'apparition
  tombe à 17 valeurs fixes du compte à rebours ; `/damage` échoue (`commands.damage.failed`). À la fin, explosion
  de puissance 7 à 2,7 blocs au-dessus des pieds et vitesse de 0,6 ;
- sous la moitié de sa vie : la clé 52 passe à 0, explosion 8 ticks plus tard et trois wither squelettes ;
- mort en 200 ticks (clé 48 de 199 à 0, clé 52 qui clignote, trois sons), explosion finale, étoile du Nether et
  orbes d'XP ; barre de boss renvoyée toutes les 20 ticks ;
- attaque : le wither vise aussi les mobs vivants qui ne sont pas morts-vivants (vaches du harnais), jusqu'à
  70 blocs. Premier crâne 10 ticks après le choix de la cible, puis un toutes les 20 ticks ; le quatrième est bleu
  (`wither_skull_dangerous`, deux fois moins rapide) et suivi d'une pause de 100 ticks. Après un changement de
  cible, le tir attend ce qui restait du délai, 20 ticks au moins. Le crâne part 2,6 blocs au-dessus des pieds ;
  son explosion (LevelEvent 2025, donnée 1) a une puissance de 1 et donne Wither II (10 s en normal) à ce qu'il
  touche. D'un lancement à l'autre, BDS tire 6 à 8 crânes noirs en 15 s et fait
  après un crâne bleu une pause de 80 ou 100 ticks ; mc-rs en fait toujours 100, et le harnais compte les crânes noirs
  à deux près, les bleus à un près.

Écarts laissés : tirs des têtes latérales sans cible, vol du wither (il monte de 5 à 10 blocs chez BDS), blocs
cassés sous lui 20 ticks après un coup (4 × 4 et son `break.block`), vie en facile et en difficile, durée du
Wither des crânes en facile et en difficile (définitions de `bedrock-samples`, non relevées).

Monstres : mèche du creeper, potions de la sorcière, arbalète du pillard, crocs et vex de l'évocateur, coups du
vex, comme chez BDS. Relevés repris par mc-rs :
- araignée : `nearest_attackable_target` avec `attack_interval` de 5 s ; BDS la fait viser 75 à 90 ticks après
  son apparition dans quatre relevés sur cinq, pas dans les 200 ticks du cinquième. mc-rs tire une chance sur
  100 par tick ;
- cavalier zombie : après un coup de lance, le cheval s'écarte puis revient charger sans relâcher la lance. BDS
  frappe 4 à 6 fois en 12 s (ticks 49, 105, 180, 243 dans un relevé, les deux derniers sans recul), mc-rs 3 à
  5 ; le harnais compare le nombre de coups à un près et peut échouer quand BDS frappe 6 fois ;
- lama : frappé, il se met en colère 80 ticks (drapeau ANGRY, clé 6 vers le joueur), joue `mob.warning`, puis au
  tick 20 `warn` et le drapeau CHARGED, le retire au tick 39 et crache au tick 41 : `llama_spit` lancé à 1,5 bloc
  par tick, à 1,583 bloc au-dessus des pieds et un bloc devant lui, avec les sons `shoot`, `disappeared` et
  `undefined`. Le crachat ôte 1 point sans recul. Un seul crachat par colère ; la dispersion du tir n'est pas tirée.

Flèches entre joueurs (`projectile/mod.rs`) : dégâts `ceil(vitesse × 2)` (`power_multiplier` 2 de la flèche du
joueur), 3 points à mi-tension, 6 à pleine tension plus un bonus critique réel (BDS : de 0,19 à 4,27 sur huit
tirs). La flèche de l'arc d'un joueur part invisible (drapeau 5) et prend CAN_SHOW_NAME et MOVING au
tick suivant.

Effets et enchantements, ce que BDS envoie au joueur :
- Vitesse des âmes : sur du sable ou de la terre des âmes, l'attribut `minecraft:movement` part avec un
  modificateur d'addition de 0,03 × (1 + 0,35 × niveau) (0,0615 au niveau III), l'identifiant de Java et le nom
  « Sprinting speed boost » ;
- Agilité aquatique et Furtivité rapide : aucun modificateur ni usure, le client rend la vitesse. Accroupi, le
  joueur a une boîte haute de 1,49 bloc (clé 54) et le drapeau 72 levé, même sans bouclier ;
- Souffle du nautile : avec l'effet, la réserve d'air du joueur plongé baisse d'un point par tick, comme sans ;
- Mauvais présage : près d'un générateur d'épreuve réglé sur le zombie, BDS ne le change pas en présage
  d'épreuve dans les 4 s du harnais ; le générateur d'épreuve n'est pas porté dans mc-rs ;
- Ruée (lance) : rien de plus que l'épuisement du coup, déjà mesuré par `armes/lance-ruee`.

Écarts relevés en chemin : le drapeau 72 et les bits de base de la clé 92 du joueur (73, 89, 109 chez BDS)
ne sont pas envoyés par mc-rs ; un œuf utilisé en créatif sur un générateur d'épreuve fait apparaître le mob
chez mc-rs, alors que BDS règle le générateur (`spawn_data`, état 1).

### Chambres d'épreuve

Suite `chambres-epreuve` (`93-chambres-epreuve.json`), jouée contre BDS 1.26.70.3 : le coffre-fort, le générateur
d'épreuve et le présage d'épreuve, en 16 harnais, 16 réussis le 17 décembre 2026. Le coffre-fort est dans
`crates/mc-rs-server/src/block/vault.rs`, le générateur dans `crates/mc-rs-server/src/block/trial_spawner/`, le
générateur d'objet sinistre dans `crates/mc-rs-server/src/ominous_item_spawner.rs`.

Relevés de BDS repris par mc-rs pour le coffre-fort (`vault`) :
- l'état avance à l'échéance `state_updating_resumes_at` de la tuile, toutes les 20 ticks ; BDS envoie l'événement
  d'un changement un tick avant le changement (activation 9811, désactivation 9812, éjection 9813, donnée 0 même
  pour le coffre sinistre), puis le bloc, la tuile et le son au tick suivant ;
- un joueur est relié quand ses yeux sont à 4 blocs au plus du centre du bloc, et le reste jusqu'à 4,5 ; un joueur
  récompensé ne l'est plus jamais. La tuile réseau ne porte que `connected_particle_range` (4,5),
  `connected_players` (identifiants d'exécution) et `display_item` ; la tuile sauvegardée garde `config` et `data`
  (`rewarded_players` en identifiants uniques, `items_to_eject`, échéance) ;
- l'objet montré change quand le temps de jeu est multiple de 20 ticks, tiré dans la table du butin ; chaque
  changement de la tuile renvoie le bloc aux drapeaux 2 avec elle ;
- la clé valide renvoie les blocs du clic, passe le coffre en `unlocking` avec le son `vault.insert_item` et le
  premier objet montré ; 14 ticks plus tard `ejecting` et `vault.open_shutter` ; un objet sort toutes les 20 ticks
  à partir du 34e, à 1,2 bloc au-dessus du bas du coffre (position réseau de l'objet), avec `vault.eject_item` dont la donnée est la progression
  de l'éjection (× 1 000) ; après le dernier, le coffre se referme (`vault.close_shutter`) ;
- un coffre sinistre posé par `/setblock` attend la clé d'épreuve ordinaire et tire la table ordinaire. Une clé qui
  n'est pas la sienne donne `vault.insert_item_fail`, un autre objet est refusé sans son, et un objet tenu sur un
  coffre qui ne le prend pas (inactif, joueur récompensé) renvoie les blocs du clic ;
- après un redémarrage, le joueur récompensé reste inscrit et le coffre ne s'active plus pour lui.

Relevés de BDS repris par mc-rs pour le générateur d'épreuve (`trial_spawner`) :
- un œuf d'apparition sur le générateur écrit dans la tuile sauvegardée les deux configurations par défaut de BDS
  pour ce mob (6 mobs, 2 à la fois, 2 et 1 de plus par joueur en plus, 20 ticks entre deux, portée 4, recharge
  36 000 ticks, tables `key.json` et `consumables.json` de poids 1) et `spawn_data` ; BDS renvoie aussitôt une tuile
  vide, puis le bloc passe en attente deux ticks plus tard. La tuile réseau ne porte que `spawn_data`. Les
  configurations nommées des chambres (`minecraft:trial_chamber/melee/zombie/normal`…) ont les valeurs relevées dans
  `bedrock_server.exe` (Ghidra), celles de Java ;
- en attente, le générateur cherche toutes les 20 ticks les joueurs à moins de 14 blocs, hors créatif et spectateur,
  en vue de son centre ; sans la règle `doMobSpawning`, il ne cherche pas. Un joueur trouvé donne l'événement 3611
  (donnée : joueurs inscrits), puis l'état actif au tick suivant ;
- le premier mob vient 40 ticks après la détection, les suivants `ticks_between_spawn` après le précédent tant que
  les mobs en vie restent sous la limite ; l'événement 3612 (donnée 1 en sinistre) part à la position du mob et à
  celle du générateur, puis au tick suivant `AddActor`, le son `spawn` du mob et `trial_spawner.spawn_mob`. Un mob
  tué est remplacé au tick suivant ;
- quand le dernier mob du cycle meurt, les volets s'ouvrent (`trial_spawner.open_shutter`) ; 40 ticks plus tard
  l'éjection commence, l'événement 3613 au 59e tick puis un objet par joueur inscrit toutes les 30 ticks à partir du
  60e, à 1 bloc au-dessus du bas du générateur, avec `trial_spawner.eject_item` dont la donnée est l'état du bloc ;
  la table est tirée une fois par cycle. Au 90e tick, recharge et `trial_spawner.close_shutter` ; elle survit au
  redémarrage du serveur.

Relevés de BDS repris par mc-rs pour le présage d'épreuve et le mode sinistre (harnais `presage-*`) :
- un générateur qui détecte un joueur sous présage d'épreuve, ou à défaut sous mauvais présage, passe sinistre :
  événement 3616 (donnée 0) au coin du bloc, puis 3615 pour l'inscription (3611 hors mode sinistre), et au tick suivant le
  bloc `ominous=1` (deux états d'un coup s'il passe aussi actif) avec sa tuile. Le mauvais présage est retiré et
  remplacé par le présage d'épreuve pour 18 000 ticks par niveau ; `apply_effect.trial_omen` part au tick qui suit
  l'ajout de l'effet, par `/effect` comme par la conversion ;
- un générateur déjà actif garde son état : ses mobs en vie reçoivent l'événement 3612 de donnée 0 à leurs pieds,
  puis au tick suivant `RemoveActor` et `trial_spawner.spawn_mob` à leur place, sans mourir. Le compte des mobs
  repart de zéro et le premier mob sinistre vient `ticks_between_spawn` plus tard ;
- en sinistre, le générateur tente un générateur d'objet (`minecraft:ominous_item_spawner`) 28 ticks après le
  passage puis toutes les 20 ticks : au-dessus d'un de ses mobs ou d'un joueur inscrit, tirés à pile ou face comme
  chez Java, la tentative échoue quand le côté tiré n'a personne. L'événement 3612 (donnée 1) part au générateur
  seul, puis au tick suivant `AddActor` (objet en métadonnée 16, boîte 0,6 × 1,8) et
  `ominous_item_spawner.spawn_item_begin` ; `about_to_spawn_item` 36 ticks avant l'objet, qui sort 60 à 120 ticks
  après l'apparition : `RemoveActor`, projectile tiré vers le bas (potion persistante à 0,5 bloc par tick, flèche
  à 1,1 environ), `disappeared` et `ominous_item_spawner.spawn_item`. L'objet est un de ceux que tire la table
  `items_to_drop_when_ominous`. `/kill` retire le générateur d'objet sans son objet.

Le banc ne compte plus parmi les changements de blocs un renvoi aux drapeaux 2 de l'état déjà envoyé à la même
position, ramène l'objet montré à « présent » ou « absent » et normalise les joueurs reliés. Les tuiles du coffre se
comparent par valeurs distinctes : leur nombre suit l'horloge de chaque monde. `blocs-masse` compare aussi les
événements du générateur d'épreuve, du coffre-fort et de l'ardoise renforcée par valeurs distinctes et leur nombre à
2 près, comme pour les blocs incassables : le joueur les frappe 120 ticks sans les casser.

Le banc ramène la donnée de `trial_spawner.eject_item` au nom de l'état de bloc, comme pour les sons de pose.

Restent, sans harnais : le son `vault.reject_rewarded_player` quand un joueur récompensé présente une clé à un coffre
que d'autres gardent actif, et le délai de 15 ticks entre deux sons d'échec que Java impose. Pour le générateur :
l'élan des objets éjectés (deux relevés seulement), un joueur arrivé pendant la recharge, plusieurs joueurs, les mobs
partis à plus de 47 blocs, le slime en deux tailles des chambres et les générateurs des chambres générées, que la
suite ne pose pas. Pour le mode sinistre : mc-rs ne fait qu'un générateur d'objet par phase active, alors que BDS en
a fait un deuxième 160 ticks après le premier dans une capture, 2 080 ticks après dans une autre et aucun en
8 000 ticks dans une troisième (règle à lire dans `bedrock_server.exe`) ; la hauteur au-dessus de la tête (2,72 ou
4,72 blocs) est ajustée sur six relevés ; les flèches à effet partent en flèches simples et les charges de feu et de
vent tombent en objets au sol (aucune capture) ; le générateur d'objet n'est pas envoyé à un joueur qui arrive
pendant sa vie ; le retour au mode normal à la fin de la recharge n'est pas mesuré.

### Caméra et interface

Suite `camera` (`94-camera.json`), jouée contre BDS 1.26.70.3 : les commandes `/camera`, `/camerashake` et `/hud`, en
12 harnais, 12 réussis le 17 décembre 2026. Le mode démo de `bds-capture` s'en sert pour filmer le vrai client. Code :
`crates/mc-rs-server/src/commands/vanilla/presentation.rs`, paquet `CameraInstruction` dans
`crates/mc-rs-proto/src/packets/presentation.rs`.

Relevés de BDS repris par mc-rs :
- une coordonnée absolue entière de x ou de z, dans `pos` comme dans `facing`, vise le centre du bloc (`3` donne
  3,5), la règle de `/tp` et de `/summon` ;
- `facing <entité>` vise le milieu de sa boîte : pieds + 0,9 pour un joueur, + 0,9875 pour un support d'armure ;
- une transition (`ease`) n'est refusée (`commands.camera.invalid.easing`) que pour `minecraft:first_person` ;
  la troisième personne, l'orbite et la caméra fixe l'acceptent ;
- `default` pose aussi `IgnoreStartingValuesComponent` dans l'instruction ;
- `attach_to_entity`, `target_entity` et `play_spline` sont acceptés quelle que soit la caméra du joueur.
  `play_spline` envoie seulement le nom de la courbe avec `LoadFromJson`, que le client cherche dans ses packs,
  même quand aucun pack ne la définit.

`/camerashake` (ajout, intensité, durée, type, arrêt pour un joueur ou pour tous) et `/hud` (élément par élément,
`all`) donnaient déjà les paquets de BDS. Le banc remplace l'identifiant d'entité de `AttachToEntity` par
`$entity`, comme les autres identifiants d'entité.

### Redémarrage du serveur

Suite `redemarrage` (`72-redemarrage.json`, 7 harnais, relevés du 15 décembre 2026 sur BDS 1.26.70.3) : règles de
jeu et village gardés par un arrêt du serveur par sa console puis une relance sur le même monde.

- Règles (`regles`) : six règles changées par `/gamerule` et quatre par la console reviennent toutes dans le
  StartGame de la reconnexion, `doDaylightCycle` compris, que le `server.toml` du banc met à vrai pour mc-rs.
- Village : un fermier prend lit, cloche et composteur, un second villageois prend un lit à 25 blocs puis meurt.
  À l'arrêt, BDS écrit `VILLAGE_Overworld_<uuid>_INFO` (bornes), `_DWELLERS` (le fermier, son `UniqueID` et sa
  position), `_POI` (pour chaque villageois, ses points pris dans l'ordre lit, cloche, poste) et `_PLAYERS`. Le lit
  libre n'y est pas : BDS ne sauvegarde que les points pris. Il relit le village sous un nouvel uuid.
- Après la relance, le fermier ne reprend rien et garde ses points : casser son lit puis son composteur le fâche
  deux fois (`village-redemarrage`, `village-pertes`).
- Un villageois invoqué à 53 blocs du lit libre rejoint le village (il entre dans `_DWELLERS`) mais ne prend ni
  le lit, oublié, ni la cloche (`village-nouveau-venu`). Un autre, à 7 blocs de la cloche, ne la prend pas non
  plus : la cloche tenue depuis le redémarrage n'est pas partagée, même redécouverte (`village-voisin`). Un
  troisième, à 6 blocs du lit libre, le redécouvre, et le lit va au premier habitant sans lit, le villageois
  invoqué à 53 blocs (`village-lit-libre`).
- Sans ce dernier lit, le village meurt avec le lit du fermier, et le composteur est rendu sans colère (premier
  relevé, avant l'ajout de `village-lit-libre`).

mc-rs écrit et relit les mêmes clés (`entity_storage/villages.rs`) : bornes, habitants sous l'`UniqueID` de leur
NBT, points pris par chacun. Un habitant relu reprend ses points en revenant dans le monde, un habitant qui part
avec son chunk les garde ; les points tenus comptent pour la vie du village et ne vont à personne d'autre
(`entity_interact/villager_life/poi.rs`). Il n'écrit pas les champs de BDS qu'il ne lit pas (`Tick`, `BDTime`,
`Capacity`…), ni `_PLAYERS`. Non relevés : les noms de dimension du Nether et de l'End dans les clés, et la colère
du premier détenteur de la cloche quand elle est cassée après une relance (mc-rs ne le fâche pas).

Le 15 décembre 2026, avant ces changements, mc-rs ne passait que `village-avant` et `village-pertes` : règles
revenues aux valeurs de `server.toml`, fermier qui reprenait tout après la relance, cloche donnée aux nouveaux
venus. Après : 7 harnais sur 7, et `villages`, `rassemblement`, `survie-sauvegarde`, `survie-regles` et
`volants` rejoués sans régression.

### Joueur et administration

Relevés du 16 décembre 2026 sur BDS 1.26.70.3 : harnais `commandes/gamemode-*`, `joueur/reapparition`, suites
`administration` (`80-administration.json`), `liste-autorisation` (81), `sans-triche` (82) et `membre-par-defaut`
(83).

Mode de jeu. `/gamemode` n'envoie qu'`UpdatePlayerGameType` (type, joueur, tick) : ni `SetPlayerGameType`, ni
`UpdateAbilities`, ni `UpdateAdventureSettings`, le client recalcule ses capacités. En spectateur, et au retour, BDS
ajoute un `SetActorData` qui ne porte que les drapeaux (clé 0) : ceux du joueur en jeu, sans `HAS_COLLISION`. mc-rs
suivait PMMP (les trois paquets, puis des métadonnées complètes avec `SILENT` en spectateur) ; il envoie maintenant
la même chose que BDS, et les cinq harnais `gamemode-*` passent.

Réapparition. BDS répond à la demande du client par deux `Respawn`, puis `SetHealth`, les attributs et un
`SetActorData` : pas de `MovePlayer` (le client se place au point du `Respawn`), pas d'`UpdateAbilities`. Il ne
répond rien quand le joueur est vivant (`reapparition` joué sans la mort qui le précède). mc-rs a été aligné sur ces
trois points ; il renvoie encore tout l'inventaire, que BDS n'envoie pas quand il est vide.

Opérateurs. `op` et `deop` à la console donnent au joueur le message `commands.op.message` ou `commands.deop.message`
et ses capacités (`UpdateAbilities` : permissions de commande 1 ou 0), sans nouvelle liste de commandes ; mc-rs
renvoyait `AvailableCommands` à tous les joueurs et pas les capacités. Un membre qui lance `/time set` reçoit
`commands.generic.error.permissions` (paramètre `time`) ; mc-rs répondait `commands.generic.unknown`. Un opérateur
qui se nomme opérateur reçoit `commands.op.failed`, comme chez mc-rs.

Expulsion. `/kick @s` expulse le joueur lui-même (`Disconnect` 55, `Kicked`, message vide), sans réponse à la
commande ; mc-rs refusait (`commands.kick.not.yourself`). Un nom qui ne désigne personne donne `noTargetMatch` puis
`commands.kick.not.found` avec ce nom. À la console, `kick <joueur> <raison>` envoie `Disconnect` 55 avec la raison
pour message. Sur toutes les captures du banc, BDS laisse vide le message filtré du `Disconnect` ; mc-rs y recopiait
le message.

Liste d'autorisation. `/allowlist` est réservée à la console : un opérateur qui la lance reçoit
`commands.generic.error.permissions`, comme chez mc-rs. Sans authentification Xbox (`online-mode=false`), BDS refuse
de l'activer (« Using an allowlist without online authentication can be dangerous and is not allowed », sur sa
console) et le joueur absent de la liste entre quand même. Avec l'authentification, retirer de la liste active un
joueur connecté ne l'expulse pas ; à sa reconnexion, il reçoit `NetworkSettings` puis `Disconnect` 45 (`NotAllowed`)
au message vide, sans handshake. mc-rs gardait la liste dans `server-state.json` sans la vérifier ; il refuse
maintenant le joueur au `Login` de la même façon, et `/allowlist on` sans authentification. BDS n'a pas de
bannissement : `/ban` et `/ban-ip` de mc-rs viennent de PMMP.

Triches et permission par défaut. Avec `allow-cheats=false`, `StartGame` annonce les commandes désactivées et les
succès permis, et une commande de triche (`/give`) répond `commands.generic.disabled` sans paramètre ; `/list`, que
le catalogue de BDS marque `NotCheat`, marche. Avec `default-player-permission-level=member`, `StartGame` annonce
la permission 1 et le joueur entre membre. Le bot du banc est opérateur dans toutes les autres suites : BDS annonce
alors 2, mc-rs annonçait toujours 1. mc-rs lit maintenant `allow_cheats` et `default_permission_level` dans
`server.toml`, avec les valeurs par défaut de BDS sauf `allow_cheats`, vrai pour garder les commandes de test. Le
délai d'inactivité (`player-idle-timeout`) n'a pas pu être mesuré : le bot envoie `PlayerAuthInput` à chaque tick,
et BDS ne l'a pas expulsé au bout de 75 secondes avec un délai d'une minute.

Succès. Les succès se débloquent chez le client. Le serveur annonce dans `StartGame` s'ils sont désactivés : vrai
chez les deux serveurs sur les 47 connexions du banc, qui tourne avec les commandes de triche. Il envoie aussi au
joueur des statistiques (`LegacyTelemetryEvent`, « Event » chez gophertunnel) dont le client se sert. Sur tous les
relevés du banc, BDS en envoie neuf sortes, mc-rs quatre (commande, mort du joueur, portail allumé, portail
traversé). mc-rs envoie maintenant `MobKilled` au joueur qui tue un mob d'un coup direct, juste après l'`ActorEvent`
de mort, comme BDS (`survie-combat/coups-sur-zombie` et `squelette`). Depuis le 18 décembre 2026, la suite `succes` (14 harnais sur 14) mesure
les autres statistiques que BDS 1.26.70.3 envoie au joueur qui agit. L'interaction avec une entité
(`Interaction`) part pour le harnais du happy ghast (`Equipping`), la teinture d'un mouton (`Coloring`), la laisse
(`Leashing`), chaque graine donnée au perroquet (`Feeding`, suivie de `Taming` à la réussite), l'objet donné à
l'allay (`Trusting`) et la pomme d'or du zombie villageois (`Curing`) ; elle porte l'octet bas de l'`ActorType` du
mob, sa métadonnée `Variant` (7 pour un clerc) et une couleur toujours nulle, même pour un mouton déjà teint. Le
cuivre ciré au rayon de miel ou déciré à la hache envoie l'identifiant numérique du bloc d'avant (595 pour
`copper_block`, 599 pour `waxed_copper`, 1031 pour `copper_bulb`), que mc-rs lit dans la table de CloudburstData
(`data/legacy_block_ids.json`, blocs jusqu'à 1.21.50). La clé des épreuves envoie `ItemUsed` (objet 885, méthode 16),
la flèche qui touche une cible `TargetBlockHit` avec la puissance donnée, le dernier crâne d'un wither le succès
`SpawnTheWither` (62), et un pot décoré fait de quatre tessons `CarefulRestoration`, sans champ ; un pot de quatre
briques n'envoie rien. Non mesurés, et laissés sans statistique chez mc-rs (`shortcut:` dans le code) : le loup et
le chat apprivoisés, l'armure d'un cheval ou d'un loup et le tapis d'un lama, l'oxydation grattée à la hache, les
blocs de cuivre postérieurs à 1.21.50, les projectiles autres que la flèche, un second joueur près du wither.

Réglages de `server.properties` qui changent ce que voit le client, et leur équivalent dans `server.toml` :

| Réglage de BDS | mc-rs | Mesure |
|---|---|---|
| `server-name` | `[server] motd` | découverte LAN, `refus-plein` |
| `gamemode`, `difficulty` | `[gameplay] gamemode`, `difficulty` | suites `difficulte`, `connexion` |
| `max-players` | `[server] max_players` | `refus-plein` |
| `online-mode` | `[server] online_mode` | `refus-hors-ligne` |
| `allow-list` | `/allowlist on`, gardé dans `server-state.json` | `administration`, `liste-autorisation` |
| `allow-cheats` | `[gameplay] allow_cheats` | `sans-triche` |
| `default-player-permission-level` | `[server] default_permission_level` | `membre-par-defaut` |
| `player-idle-timeout` | aucun | non mesuré (le bot reste actif) |
| `view-distance` | `[server] view_distance` | suite `chunks` |
| `level-name`, `level-seed`, `level-type` | `[world] name`, `seed`, `generator` | `graine-plate`, `graine-normale` |
| `enable-lan-visibility` | `[nethernet] lan_visibility` | `refus-plein` |
| `texturepack-required` | `[resource_pack] must_accept` | `reglages-serveur/reseau-et-packs` |
| `force-gamemode` | aucun (sans effet mesuré) | `reglages-serveur/mode-force` |
| `tick-distance` | `[server] tick_distance` | `reglages-serveur/startgame`, `reglages-serveur-2/startgame` |
| `chat-restriction` | `[server] chat_restriction` | `reglages-serveur/chat-restreint`, `reglages-serveur-2` |
| `disable-player-interaction` | `[server] disable_player_interaction` | `reglages-serveur/startgame` |
| `disable-custom-skins` | `[server] disable_custom_skins` | `reglages-serveur/skins` |
| `disable-persona` | aucun (sans effet mesuré) | `reglages-serveur/startgame` |
| `server-authoritative-*`, `player-position-acceptance-threshold` | aucun (validation propre à mc-rs) | non mesuré |
| `compression-threshold` | `[server] compression_threshold` | `reglages-serveur/reseau-et-packs` |
| `compression-algorithm` | aucun (zlib seul) | non mesuré |
| `block-network-ids-are-hashes` | aucun (indices séquentiels, choix de mc-rs) | sans effet visible |

Suites `reglages-serveur` (`99-reglages-serveur.json`, 5 harnais) et `reglages-serveur-2` (3 harnais), relevées le
18 décembre 2026 sur BDS 1.26.70.3 avec des réglages hors défaut, rapport dans
`dev-docs/inventaire/banc-reglages-serveur.md`. Ce que BDS en fait :

- StartGame annonce `ServerChunkTickRadius` (`tick-distance`), `ChatRestrictionLevel` (0 pour `None`, 1 pour
  `Dropped`, 2 pour `Disabled`), `DisablePlayerInteractions` et `CustomSkinsDisabled`. `PersonaDisabled` reste à faux
  avec `disable-persona` ; mc-rs n'a pas de clé pour ce réglage. Chez mc-rs, `tick_distance` borne aussi le rayon des
  ticks de blocs autour d'un joueur ;
- NetworkSettings annonce `compression-threshold`. mc-rs n'annonce que zlib et compresse lui-même à partir de
  512 octets (`mc-rs-proto/src/batch.rs`), ce que le client accepte ;
- avec `disable-custom-skins`, l'entrée du joueur dans PlayerList a une apparence vide : ni identifiant ni image,
  géométrie `null`, `PrimaryUser` à faux, le reste du skin gardé. Relevé avec le skin du bot seulement (ni boutique, ni
  persona, ni cape) ;
- avec `Dropped` comme avec `Disabled`, le message de chat n'est renvoyé à personne, auteur compris, opérateur ou
  non ;
- avec `force-gamemode`, un joueur passé en créatif par `/gamemode` garde son mode à la reconnexion, comme sans le
  réglage. L'effet décrit par BDS (après un changement, le mode de `server.properties` l'emporte sur celui du monde)
  demande de redémarrer BDS avec d'autres réglages, ce que le banc ne fait pas.

### Paquets et séquence de connexion

Relevés du 16 décembre 2026 sur BDS 1.26.70.3 : suites `connexion` (`01-connexion.json`) et `paquets-du-client`
(`85-paquets-du-client.json`), rapport dans `dev-docs/inventaire/banc-paquets-connexion.md`. La suite
`connexion` passe de 4 à 9 harnais réussis sur 13, `paquets-du-client` en réussit 7 sur 10. Avec l'inventaire tenu
par le serveur (section suivante), elles en réussissent 11 sur 13 et 10 sur 10.

Séquence. mc-rs envoie maintenant les paquets d'avant l'entrée en jeu dans l'ordre de BDS : `LevelEventGeneric`
(joueurs endormis) et l'entrée du joueur dans `PlayerList` avant `StartGame`, `SetSpawnPosition` à la position
indéfinie (joueur sans point d'apparition à lui), `SetCommandsEnabled`, deux `UpdateAbilities` autour de la seconde `PlayerList`, `PlayerFog`,
`CameraAimAssistPresets` (repris tel quel de BDS) et `CameraSpline` vides, `PlayerHotBar` après l'inventaire. Après
`AvailableCommands` viennent deux `Respawn` (aux yeux, puis aux pieds), le son d'apparition, les métadonnées du
joueur, `CurrentStructureFeature` vide et un `UpdateAttributes` de 57 entrées : BDS y répète les mêmes attributs,
dans un ordre fixe, et mc-rs le reproduit. Le troisième `Respawn` (état 1) part juste avant `SetHealth`.

Données. Le registre des objets est celui de BDS, octets compris (2 109 objets ; un test vérifie qu'il annonce
les identifiants et composants de `vanilla_items.nbt`). L'inventaire créatif donne à chaque objet-bloc l'état
exact relevé chez BDS (coffre tourné vers le nord, piston vers le haut), et les sorties de recettes reprennent
cet état. Chaque recette part avec sa condition de déblocage relevée chez BDS : contexte 0 pour 4 763
recettes, dont 4 223 avec la liste des ingrédients qui les débloquent, contextes 1 à 3 pour 32 autres. Côté banc, la terre cuite cyan est l'état 0
de la palette de mc-rs : une pile de cet objet porte `BlockRuntimeID` 0, que le banc lit maintenant comme ce bloc.

Joueur. Le premier `SetActorData` du joueur porte les 74 entrées de métadonnées de BDS (types et valeurs lus dans ses octets) ;
l'`AddPlayer` vu par les autres en a 81 (échelle, largeur, hauteur et quatre entrées à zéro en plus). Les drapeaux
de ce premier envoi n'ont pas « respire » : BDS le pose à l'initialisation du joueur, par un `SetActorData` qui
ne porte que les drapeaux (entrée 0). La seconde série de drapeaux (entrée 92) a toujours les bits 25 et 45. L'entrée 27 est le rang
du joueur dans la liste plus un, le même rang que sa couleur : BDS donne au joueur qui entre le plus petit rang
libre, et sa couleur dans `PlayerList` suit une palette de dix couleurs relevée avec dix joueurs (harnais
`couleurs-des-joueurs`). La plateforme annoncée est celle du client (`DeviceOS`), ramenée à -1 hors des valeurs
du schéma Mojang.

Paquets du client. `BlockPickRequest` et `ActorPickRequest` donnent l'objet de BDS (pierre, œuf de vache) dans
la case de BDS, avec `GuiDataPickItem` (nom de l'objet à traduire) puis l'inventaire et `PlayerHotBar`.
`RequestAbility` (vol) renvoie `UpdateAbilities`. `SettingsCommand` exécute la commande, sans réponse quand le
client demande le silence. `RequestPermissions` d'un opérateur change le niveau du joueur visé. Une emote est
relayée aux autres joueurs, drapeau « côté serveur » seul, sans retour à celui qui l'a lancée. `Emote`,
`AnvilDamage` et `ServerSettingsRequest` n'ont aucune réponse chez BDS ni chez mc-rs.

Écarts restants. La forme de l'inventaire, qui faisait échouer `startgame`, `inventaire-initial` et les trois
harnais de choix, est celle de BDS depuis le chantier de l'inventaire (section suivante). `UnlockedRecipes` et les
attributs des mobs sont ceux de BDS depuis le chantier des paquets restants (« Paquets restants »), et la suite
passe à 13 harnais sur 13. mc-rs annonce 19 commandes de plus que BDS, voulues : le rapport les liste comme ajouts.
Relevé refait le 18 décembre 2026, joueur du banc hors ligne : `connexion` et `paquets-du-client`, 23 harnais sur 23.
Hors de ce chantier, `refus-plein/ping-plein` échoue côté BDS : sa
découverte LAN ne répond pas sur le port 7551 pendant que mc-rs annonce un joueur sur un.

### Inventaire tenu par le serveur

Relevés du 16 décembre 2026 sur BDS 1.26.70.3 : suite `demandes-de-pile` (`87-demandes-de-pile.json`, 10 harnais),
avec `connexion`, `inventaire`, `postes` et `cartes`. Rapport dans
`dev-docs/inventaire/banc-inventaire-autoritaire.md`. mc-rs suivait l'InventoryManager de PMMP ; il suit maintenant
BDS.

StartGame annonce `ServerAuthoritativeInventory`, et chaque fenêtre part en un seul `InventoryContent`,
conteneur 0 : inventaire (36 cases), armure (5), interface 124 (57), main gauche (1), puis `PlayerHotBar`. BDS
renvoie ces quatre fenêtres à la connexion, après `/give`, `/clear` et `/replaceitem`, et à l'ouverture d'une
fenêtre. Un `InventorySlot` ne porte pas de nom de conteneur. L'identifiant de pile d'un objet reste le même d'un
renvoi à l'autre tant que l'objet ne change pas ; un objet nouveau en reçoit un plus grand.

À l'ouverture d'une fenêtre, BDS envoie `ContainerOpen`, le contenu de la fenêtre, les quatre fenêtres du joueur, puis
le contenu de la fenêtre une deuxième fois. Le coffre, le tonneau, le coffre de l'Ender, la boîte de shulker, le
crafteur et la balise le renvoient une troisième fois au tick suivant ; le four et les autres postes non. L'établi
n'a pas de fenêtre à lui. Chaque autre poste en a une, avec le nombre de cases de BDS : balise 1, enchantement et
tailleur de pierre 2, enclume, meule, table de cartographie et table de forge 3, métier à tisser 4. L'enclume, la
meule, le tailleur, le métier et la table de cartographie y ont une case de résultat vide après leurs entrées.

Une case d'un bloc conteneur changée par une demande de pile repart dans un `InventorySlot` juste avant
la réponse, puis au tick suivant ; une case de la balise seulement au tick suivant, une case des autres postes
jamais. Refus mesurés : identifiant de pile faux à la source, statut 49 (`FailedToValidateSrcSlot`) ; destruction
en survie, statut 60 (`CannotDestroyItem`), acceptée en créatif. BDS accepte une demande de 32 objets sur une pile
de 16 et en déplace 16. Il ne vérifie pas l'identifiant de la destination (l'enchantement en envoie un autre que
celui de la case), et mc-rs non plus. L'inventaire fermé, BDS refuse de poser ou de prendre (statut 49 ou 50) :
les harnais l'ouvrent avant leurs demandes, comme le vrai client.

Écarts restants. Le harnais `lacher` ne compare de l'objet lâché que sa pile ; ses 65 métadonnées sont comparées
par `objets-au-sol/drop-du-bloc-casse` (« Paquets restants »). L'entonnoir, le distributeur, le dropper et les inventaires des montures
ne sont pas relevés, et mc-rs les traite comme le four. Pendant la cuisson, le four de BDS renvoie d'autres cases,
que le banc ne compare pas une à une (`postes/four` passe).

### Paquets restants

Relevés du 16 décembre 2026 sur BDS 1.26.70.3, dans les relevés des suites où le banc les avait vus. Le format de
chaque paquet vient du schéma Mojang du tag `v1.26.70`, croisé avec gophertunnel ; un test de mc-rs-proto relit les
octets de BDS.

`SetLastHurtBy` part au joueur touché par une entité, juste avant le recul : coup de zombie, de squelette, de
joueur, projectile du blaze, du ghast, du shulker, de la brise ou du wither. Il porte le type complet de l'attaquant,
drapeaux compris (zombie 199456, joueur 319), et pour un projectile celui du tireur.

`SetPlayerInventoryOptions`, puis un `SetPlayerFurnaceOptions` par type de four (four, haut fourneau, fumoir),
partent juste après `AvailableCommands`, et seulement pour un joueur dont la sauvegarde existe : reconnexion,
redémarrage, jamais une première connexion (aucun dans la suite `connexion`). Sans choix du joueur, BDS envoie
l'onglet de gauche 5 et celui de droite 2 pour l'inventaire, l'onglet 4 pour les fours. mc-rs garde ce que le
client envoie dans la sauvegarde du joueur et le lui renvoie à la connexion suivante.

Boussole et magnétite (`objets/sur-bloc-compass`). Une boussole cliquée sur une magnétite devient
`lodestone_compass` avec l'entier `trackingHandle` (1 pour la première magnétite). Le joueur reçoit, dans cet ordre,
`PositionTrackingDBServerBroadcast` (action 0, NBT `dim`, `id` en `0x00000001`, `pos`, `status` 0, `version` 1),
tout l'inventaire, puis le son `lodestone_compass.link_compass_to_lodestone` au centre du bloc. Quand la magnétite
est remplacée (`/fill` du harnais suivant), BDS envoie au même tick l'action 1 avec `status` 2. mc-rs garde les
magnétites suivies dans `worlds/<monde>/position_tracking.json` et répond à `PositionTrackingDBClientRequest`.

`PlayerLocation` (`paquets-du-client/couleurs-des-joueurs`, huit arrivées). Pendant la connexion d'un joueur,
avant son `StartGame`, chaque joueur déjà là reçoit sa position à la hauteur 32769,62 : BDS ne l'a pas encore
placé (32768 + 1,62). Le nouveau reçoit ensuite, après les `AddPlayer`, la position des yeux de chacun des autres.
BDS en envoie aussi en jeu, sans règle relevée : une position pendant `survie-regles/creeper-decroissance`, l'état
« caché » (type 1, sans position) quand le joueur passe dans le Nether (`lit-nether`). mc-rs ne fait que l'échange
de l'arrivée.

`ContainerRegistryCleanup` part toutes les 300 ticks environ avec les conteneurs de sacs disparus (conteneur 63,
identifiants dynamiques 0, 1, 2… dans l'ordre de création) ; rien quand la liste est vide. mc-rs l'envoie de même
(`bundle.rs`). `ClientCacheStatus` arrive du client une
fois à la connexion ; mc-rs le lit et envoie toujours les chunks entiers, sans cache de blobs.

`UnlockedRecipes` (livre de recettes, `recipe_unlocks.rs`). À l'entrée en jeu, juste avant le `SetActorData` des
drapeaux du joueur, BDS envoie le type 1 avec les 20 recettes du contexte 1 (« toujours débloquée ») et toutes
celles que le joueur a déjà débloquées, qu'il garde avec le joueur (79 recettes à la reconnexion de
`survie-sauvegarde`). En jeu, le type 2 part au tick où un objet arrive dans l'inventaire. Il porte les recettes de
contexte 0 dont l'objet est un ingrédient de déblocage (objet exact, toute meta, ou membre d'un tag), et celles qui
produisent cet objet quand leur liste d'ingrédients de déblocage n'est pas vide : la bûche de chêne débloque
`oak_planks` et `oak_wood`, une bannière noire `black_banner` seulement. Le contexte 2 (les onze bateaux) se
débloque quand le joueur entre dans l'eau, le contexte 3 (le coffre) au dixième objet de l'inventaire ou quand le
joueur obtient un coffre. Règle relevée sur `survie-outils`, `postes`, `survie-blocs`, `survie-liquides`,
`survie-vie` et `appui` ; mc-rs garde les recettes débloquées dans la sauvegarde du joueur. Quatre harnais à la fin
de `survie-outils` mesurent les deux règles du livre de recettes. `recipesUnlock` à faux ne change rien chez le
serveur : boules d'argile données ou bloc de neige fabriqué débloquent les mêmes recettes (la règle sert au client).
`doLimitedCrafting` à vrai arrête tout déblocage : ni le sable donné ni le grès fabriqué n'envoient
`UnlockedRecipes`, et rien ne part quand la règle repasse à faux pour les objets reçus entre-temps. BDS accepte
pourtant la fabrication du grès, dont la recette n'est pas débloquée. mc-rs suit donc les sortes d'objets tenues au
tick précédent et ne débloque qu'à l'arrivée d'une sorte nouvelle, rien pendant la règle (14 harnais sur 14).

Attributs des mobs (`connexion/paquets-de-connexion`). BDS fait suivre l'`AddActor` d'un `UpdateAttributes` pour
un mob créé depuis le tick précédent : `/summon`, œuf, conversion, éclair, vex invoqué, mob relu du disque après un
redémarrage (`graine-normale`, `graine-plate`). Il ne le fait ni pour un mob du spawner naturel ni pour un mob déjà
là qu'un joueur découvre, à l'arrivée ou en se déplaçant (32 mobs vus à la connexion, aucun suivi de ses
attributs) : l'`AddActor` porte déjà les attributs. mc-rs marque le mob créé (`fresh`) et efface la marque après
sa première annonce ou quand le spawner naturel le prend.

Métadonnées de l'`AddItemActor` (`objets-au-sol/drop-du-bloc-casse`). BDS en envoie 65, les mêmes sur les 373
objets des relevés, sauf la clé 5 (le joueur qui a jeté l'objet, -1 sinon) et la gravité, retirée à un objet
apparu dans l'eau. mc-rs en envoyait 11, dont deux que BDS n'a pas (6 et 84) ; il envoie maintenant les 65 de BDS.

`connexion/commandes-disponibles` compare chaque commande de BDS à celle de mc-rs : nom, description, drapeaux,
permission et surcharges, le type des paramètres sans son indice dans les énumérations. Les 18 commandes que mc-rs
ajoute (administration héritée de PMMP, Menu Forge, plugins) restent annoncées au client ; le banc les liste comme
ajouts (ordre `superset`).

Écarts restants. BDS place les yeux à 201,62 et mc-rs à 201,61998 (un dernier bit de différence, arrondi f32 de sa
position). Avec une seule boussole et une seule magnétite relevées, mc-rs garde pour une magnétite déjà suivie
son identifiant, lie une seule boussole d'un tas et envoie `Destroy` à tous les joueurs.

### Trous dans le terrain

Le 19 décembre 2026, en volant au-dessus du monde `monde_2026_12_19b`, Karim a vu une bande d'un chunk de large et de
plusieurs dizaines de blocs de long rester vide. Le bot du banc tient maintenant la carte de ce que le client garde
(`parity_terrain.go`) : une colonne compte quand son `LevelChunk` est arrivé et que chaque sous-chunk demandé a reçu
une réponse de succès. L'observation `terrain` liste en fin de harnais les colonnes de la vue qui manquent. La suite
`chunks-vol` vole tout droit, en aller-retour, en zigzag, en sprint, et enchaîne des téléportations ; le harnais
`vue-complete` de la suite `chunks` fait la même vérification après la connexion.

Ce que le client oublie n'est écrit nulle part. On le lit chez BDS, qui fonctionne avec lui. Relevé du 19 décembre
sur BDS 1.26.70.3, dans les flux bruts de `chunks-vol` décodés par `bds-capture decode` :

- BDS envoie tout le carré de demi-côté R chunks autour du chunk du joueur (R = rayon de la
  `NetworkChunkPublisherUpdate` / 16, ici 6) : 1 547 colonnes envoyées hors du cercle, dans les coins du carré ;
- il renvoie une colonne dès qu'elle revient dans le carré après en être sortie, même d'un seul chunk ;
- il centre la `NetworkChunkPublisherUpdate` sur le milieu du chunk du joueur (x et z de la forme 16 k + 8), à la
  hauteur des yeux arrondie vers le bas, et en envoie une à chaque changement de chunk.

Le client garde donc au moins ce carré, et le bot oublie une colonne dès qu'elle en sort. Il exige chaque colonne
du cercle de R - 1 chunks (le dernier anneau peut encore être en route), et ignore un refus de sous-chunk pour une
colonne quittée entre-temps : BDS répond `LevelChunkDoesntExist` aux demandes qui arrivent après une
téléportation.

mc-rs envoyait le cercle et gardait une colonne pour envoyée jusqu'à r + 2 chunks. Une colonne sortie du carré
mais restée dans ce cercle élargi n'était jamais renvoyée : au retour du joueur, le client l'avait oubliée. Dans le
vol en zigzag, cinq colonnes alignées, de (-15, -4) à (-11, -4), restaient vides, la bande vue en jeu.
mc-rs oublie maintenant une colonne dès qu'elle sort de sa vue et la renvoie à son retour
(`connection/chunks/view.rs`), comme PMMP ; il centre la publication sur le milieu du chunk, comme BDS, et calcule
le chunk du joueur par arrondi vers le bas (la troncature vers zéro se trompait d'un chunk dans les coordonnées
négatives). Il envoie toujours le cercle et non le carré de BDS : avec le carré, 44 % de colonnes en plus par
joueur à distance 8, le vol à 30 bots de `bds-capture load` tenait 15,5 à 17,3 TPS, contre 18,1 à 18,7 avec l'ancien code (deux passes, 19 décembre,
[`40-PERFORMANCE.md`](40-PERFORMANCE.md)). Écart restant, à reprendre quand ce vol tiendra 20 TPS avec le carré.
Le serveur journalise en avertissement et compte chaque
sous-chunk qu'il ne sert pas (`connection/chunks/failures.rs`) : colonne, résultats, distance au joueur, colonne
envoyée ou non à ce joueur, état de la colonne dans le cache ; `/timings` affiche le total.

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
- Le bot garde une vue des chunks par dimension (`parity_bot.go`, `view` et `cur`) : `LevelChunk` et `SubChunk`
  vont dans la vue de leur dimension, à sa hauteur (Overworld 24 sous-chunks à partir de y = -64, Nether 8 et
  End 16 à partir de y = 0, comme `Dimension.Range` de dragonfly), et les demandes de sous-chunks partent dans
  la dimension du chunk reçu. La chute, les collisions et les `UpdateBlock` lisent la vue de la dimension du
  joueur. Au `ChangeDimension`, le bot oublie la dimension qu'il quitte, comme le client. Jusqu'au 13 décembre,
  il ignorait les chunks hors de l'Overworld et tombait dans le Nether d'après les blocs de l'Overworld : les
  harnais du Nether (`lit-nether`, `ancre-nether`, `pluie-puis-nether`) vidaient alors leur zone, sol compris,
  pour recevoir chaque bloc par `UpdateBlock`. Ils posent de nouveau le sol puis l'air au-dessus, et passent
  deux fois de suite sur le même monde.
- Après un harnais où le bot casse une étagère (`casse-objets`, `casse-vide`), BDS casse aussitôt chaque étagère
  posée par `/setblock` au même endroit pendant le reste de la session (événement 2001, objet au sol) ; mc-rs
  la garde. Ces deux harnais sont donc les derniers de la suite `etageres`.

### Scénarios de `bds-capture scenario`

Les demandes de pile des scénarios de `scripts/dev/bds_capture/scenario.go` et celles de l'étape `stack` du
banc sont construites par la même fonction, `buildStackRequest`. Les autres actions des scénarios (interaction
avec une entité, attaque, véhicule) ne sont pas encore reprises dans le banc.

## Partie de survie (agent `survival`)

Onze suites jouent une partie de survie contre BDS puis contre mc-rs : les huit premières de bout en bout, des
premières bûches au Nether, deux sur la redstone et les ticks aléatoires (cultures, feu, glace), la dernière sur
les règles de jeu. Elles se rejouent d'une commande :

```powershell
scripts\dev\bds_capture\bds-capture.exe parity -only survie-outils,survie-vie,survie-blocs,survie-combat,survie-nether,survie-sauvegarde,survie-deux-joueurs,survie-liquides,survie-redstone,survie-cultures,survie-regles
```

| Suite | Fichier | Ce que fait le joueur |
|---|---|---|
| `survie-outils` | `30-survie-outils.json` | bûches cassées à la main, planches, établi, bâtons, pioches en bois, en pierre et en fer, four et cuisson du fer |
| `survie-vie` | `31-survie-vie.json` | faim et repas, potion et seau de lait, chute de 10 blocs, régénération, noyade, lave, feu, mort, objets et XP lâchés puis ramassés |
| `survie-blocs` | `32-survie-blocs.json` | coffre, porte, torche, lit (nuit sautée, réapparition au lit), seaux d'eau et de lave, blé, pêche |
| `survie-combat` | `33-survie-combat.json` | plastron porté, zombie et squelette frappés à l'épée de fer, coups du zombie, usure, casque brisé, pièces posées par `/replaceitem`, tirs d'un squelette |
| `survie-nether` | `34-survie-nether.json` | cadre d'obsidienne, briquet, passage au Nether et retour |
| `survie-sauvegarde` | `35-survie-sauvegarde.json` | déconnexion puis reconnexion, arrêt puis relance du serveur : inventaire, armure, santé, faim, XP, effet, point de réapparition, coffre et bloc posé |
| `survie-deux-joueurs` | `36-survie-deux-joueurs.json` | second joueur hors ligne : arrivée, chat, déplacement, coups à l'épée et à mains nues, pain lâché et ramassé |
| `survie-liquides` | `37-survie-liquides.json` | eau et lave versées au seau, écoulement à une seconde puis étalé, eau reprise et séchée, source infinie, obsidienne, galet, pierre, dalle noyée au seau puis reprise |
| `survie-redstone` | `38-survie-redstone.json` | une rangée par montage posé par `/setblock` : fil de 16, répéteurs de 1 à 4 ticks, torche, comparateur, boutons, plaques, pistons (3, 12 et 13 blocs, obsidienne), piston collant, observateur, dropper, entonnoirs, trappe de fer, rails propulsés, rail détecteur, porte de fer, distributeur de flèches et de galets ; trappe et portillon ouverts à la main |
| `survie-cultures` | `39-survie-cultures.json` | `randomTickSpeed` fixé le temps d'un harnais : champ de blé, cultures mûres, canne à sucre, cactus et bambou, citrouille et pastèque, arbre, poudre d'os, terre labourée qui sèche, feu (posé, allumé au briquet, vitesses 0, 1 et 1000), glace et neige, rythme des ticks aléatoires |
| `survie-regles` | `40-survie-regles.json` | une règle changée depuis la console par harnais, l'action qu'elle gouverne, puis la valeur par défaut remise (tableau ci-dessous) |

Hors partie, `casse-conteneurs` et `casse-tuiles` (`60-casse-conteneurs.json`, `61-casse-tuiles.json`) cassent
en survie des conteneurs garnis et des blocs à tuile (lit, bannière, pot de fleurs, cadre, pot décoré, pot à
tessons fabriqué à l'établi, bibliothèque sculptée, étagère, double dalle de béton) et comparent les objets
lâchés ([`36-CASSAGE-DE-BLOCS.md`](36-CASSAGE-DE-BLOCS.md) § 2 ter).

Hors partie encore, `panneaux` et `etageres` (`64-panneaux.json`, `65-etageres.json`) posent des panneaux de
toutes essences et des étagères, les éditent ou les garnissent, puis les cassent (constat ci-dessous).

Hors partie aussi, `equipement-des-mobs` (`45-equipement-des-mobs.json`) pose chaque case d'équipement d'un zombie, d'une vache et d'un cheval par `/replaceitem entity` : réponses de la commande, `MobEquipment` et `MobArmourEquipment`.

Hors partie enfin, `volants` (`68-volants.json`) invoque des perroquets, des vex et des allays dans un monde plat : vols des perroquets sauvages et errance des vex comparés par l'observation `motion`, perroquet apprivoisé sur l'épaule (chute, retour, redémarrage du serveur, mort), réserve de l'allay lâchée à la mort, lancers un par un et retour au bloc musical ([`18-MOB-AI.md`](18-MOB-AI.md), Perroquet, Vex, Allay). Après le redémarrage, le harnais de l'épaule remet les règles de jeu depuis la console : mc-rs ne les garde pas d'un démarrage à l'autre (elles
repartent des valeurs vanilla et de `server.toml`), BDS si.

Le client 1.26.65 ne passe que par NetherNet. Le tableau de la section « État » vient d'un lancement complet
avec mc-rs en NetherNet, le 6 décembre 2026 : 190 harnais réussis sur 221. Un lancement précédent, quelques
heures plus tôt sur `main` c309e50 (vingt suites), avait laissé quatre échecs (`casse-pierre-main-nue`,
`zombie-attaque`, `piston`, `arbre`) qui passent quand on les rejoue, en NetherNet comme en RakNet, et
`cultures-mures`, qui échouait dans les deux transports du côté de BDS (blé au stade 5 ou 6 après 15 s à
`randomTickSpeed` 1000, contre 7 chez mc-rs) et passe sur le dernier lancement.

Les étapes propres à ces suites (`fall`, `eat`, `attack`, `interact`, `tame`, `reconnect`, `restart`, `player2`, `chat`) sont dans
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
- le bot fait ce que le client fait de lui-même : il applique le recul reçu (`SetActorMotion`, freiné à chaque
  tick comme chez le client), et il retombe après une téléportation ou une correction de BDS (gravité du
  client, arrêt sur le premier bloc plein, attente tant que le sous-chunk n'est pas reçu). BDS corrige la
  position d'un client qui ne le fait pas : sans cela, le recul d'un zombie poussait le joueur chez BDS
  seulement. Depuis le 17 décembre 2026, mc-rs corrige comme BDS après une téléportation, un changement de
  dimension et au lit ; il pose le joueur réveillé par une correction, et `lit-et-nuit` passe (le drapeau
  `MOVING` n'y diffère plus). Depuis le 18 décembre, il suit aussi le corps du joueur après un recul et le
  corrige comme BDS (suite `reculs`) ; le bot envoie sa vitesse dans chaque entrée pendant une chute ou un recul,
  comme le client ([`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](44-MOUVEMENT-ET-SOUS-CHUNKS.md)). Un joueur placé par `/tp` dans un bloc (le pied d'un lit) est repoussé hors du bloc
  par BDS et pas par mc-rs : les harnais ne placent le joueur que sur des cases libres ;
- BDS donne à une entité un identifiant unique distinct de son identifiant d'exécution (mc-rs prend le même) :
  le bot retire de son modèle l'entité d'un `RemoveActor` par son identifiant unique ;
- les cases d'un four ouvert (ingrédient, combustible, résultat) sont celles de sa fenêtre dans le modèle
  d'inventaire du bot : sans cela, les lingots repris au four n'y entraient pas, et seul BDS les y remettait en
  renvoyant l'inventaire à l'ouverture de l'établi suivant ;
- un liquide posé par `/setblock` ne coule pas chez BDS tant qu'un voisin ne change pas : les harnais de
  liquides versent l'eau et la lave au seau ;
- Joueur sans compte Xbox : mc-rs ne le reçoit qu'en RakNet, BDS 1.26.66.1 aussi ; BDS 1.26.70.3 n'a plus RakNet
  et, hors ligne (`online-mode=false`), le reçoit en NetherNet. Avec `"world": {"transport": "raknet"}`, le banc
  joint mc-rs en RakNet et BDS en NetherNet (`survie-deux-joueurs`, `survie-regles`, refus).

### Refus de connexion

Trois suites mesurent la façon dont BDS refuse un joueur (mc-rs joint en RakNet, BDS 1.26.70.3 en NetherNet). L'étape `join` connecte un joueur de plus,
hors ligne, et range les paquets que le serveur lui envoie avec ceux du joueur du banc ; `protocol` lui fait
annoncer un autre numéro de protocole. L'étape `ping` lit les joueurs et le maximum annoncés par la réponse à la
découverte LAN NetherNet (port UDP 7551), qui remplace depuis BDS 1.26.70 la réponse au ping RakNet. Chaque harnais compare la suite des paquets de connexion (noms seulement), puis `PlayStatus` et
`Disconnect` en entier.

```powershell
scripts\dev\bds_capture\bds-capture.exe parity -only refus-version,refus-plein,refus-hors-ligne
```

| Suite | Fichier | Ce que fait BDS 1.26.66.1 |
|---|---|---|
| `refus-version` | `41-refus-version.json` | protocole 2224 : `PlayStatus` 1 (`LoginFailedClient`) seul ; 2300 : `PlayStatus` 2 (`LoginFailedServer`) seul ; même protocole : connexion acceptée |
| `refus-plein` | `42-refus-plein.json` | `max_players` 1 : le ping annonce « 1 joueur(s) sur 1 » ; le joueur de trop reçoit `NetworkSettings`, `ServerToClientHandshake`, puis `Disconnect` 25 (`ServerFull`) au message vide |
| `refus-hors-ligne` | `43-refus-hors-ligne.json` | `online_mode` : un joueur hors ligne reçoit `NetworkSettings` puis `Disconnect` 46 (`NotAuthenticated`) au message vide, sans handshake |

BDS ne répond à la découverte qu'avec `enable-lan-visibility=true`, mc-rs qu'avec `lan_visibility = true` dans
`[nethernet]` (`"lan_visibility": true` dans `world` règle les deux). Au banc, mc-rs écoute sur le port de jeu plus 4
(19149), BDS tenant 7551. Réponse relevée sur BDS 1.26.70.3 le 12 décembre 2026 : format 7, nom du serveur,
protocole 2259, version `1.26.70`, monde, joueurs, maximum, mode de jeu, monde de l'éditeur et hardcore à faux,
comptes Xbox acceptés, identité auto-signée acceptée seulement hors ligne, nonce de seize chiffres hexadécimaux tiré
au démarrage, type de connexion 4 (signalisation par le réseau local). mc-rs envoie la même réponse.
`max_players` est écrit à chaque suite (4 sans valeur dans `world`), sans quoi BDS garde celui de la suite
précédente. Dans ces suites, le joueur du banc est authentifié par Xbox : dans `refus-hors-ligne`, mc-rs vérifie son jeton
auprès des services de Minecraft (`xbox_auth.rs`), et la suite demande un accès HTTPS sortant. Le 6 décembre
2026, les trois suites passent : 6 harnais sur 6.

### Règles de jeu

Les 40 règles de BDS 1.26.70.3 partent au client dans StartGame, et une à une dans GameRulesChanged quand elles
changent. Côté serveur, au 13 décembre 2026 :

| Règle | Harnais de `survie-regles` | Ce qui est mesuré |
|---|---|---|
| `doDayLightCycle` | `jour-fige` | l'heure ne bouge pas en 3 s |
| `doMobSpawning` | `sans-apparition` | aucune créature à minuit en 8 s |
| `fallDamage`, `fireDamage`, `drowningDamage` | `sans-chute`, `sans-feu`, `sans-noyade` | santé intacte après une chute de 10 blocs, 2 s dans un feu, 18 s sous l'eau |
| `freezeDamage` | `gel`, `sans-gel` | 12 s dans la neige poudreuse, avec puis sans dégâts |
| `naturalRegeneration` | `sans-regeneration` | la santé ne remonte pas en 6 s après une chute |
| `keepInventory` | `garde-inventaire` | rien ne tombe à la mort, inventaire et niveaux gardés |
| `showDeathMessages` | `sans-message-de-mort` | pas de message de mort |
| `doImmediateRespawn` | `reapparition-immediate` | rien ne change côté serveur : mêmes `Respawn` |
| `spawnRadius` | `rayon-zero`, `rayon-deux`, `reapparition-immediate` | point de réapparition autour du point du monde |
| `doTileDrops` | `sans-drops-de-blocs` | terre cassée à la main, rien ne tombe |
| `doTileDrops` | `sans-drops-infeste` | pierre infestée cassée à la main, aucun poisson d'argent ne sort (mc-rs en faisait sortir un, qui tuait le bot de `casse-vitesses`) |
| `doMobLoot` | `sans-butin` | vache tuée, ni objet ni orbe |
| `doEntityDrops` | `kill-wagonnet` | BDS lâche quand même le wagonnet tué par `/kill` |
| `tntExplodes` | `tnt-inerte` | la TNT alimentée reste un bloc |
| `tntExplosionDropDecay` | `tnt-sans-decroissance`, `tnt-decroissance` | à faux, les 26 blocs d'un cube de terre autour de la TNT lâchent tous leur objet, regroupés en piles de 16 au plus (25 terres en 16 + 9) ; à vrai, un sur quatre (1/rayon), une trentaine sur 122 dans un cube de 5 × 5 × 5 |
| `doFireTick` | `feu-sans-tick` | à la vitesse 100, le feu ne s'étend pas aux planches |
| `mobGriefing` | `creeper-sans-degats` | le creeper explose sans casser de bloc |
| `pvp` | `sans-pvp` | le coup du second joueur n'a pas d'effet |
| `sendCommandFeedback` | `commandes-muettes` | ni réponse au joueur, ni sortie dans la console |
| `projectilesCanBreakBlocks` | `projectiles-cassent`, `projectiles-sans-casse`, `distributeur-projectiles` | à vrai, la flèche (distributeur ou arc), la boule de neige (distributeur ou joueur) et l'œuf d'un distributeur brisent le pot décoré (quatre briques, son `shatter_pot`), la flèche la fleur de chorus, le trident casse la pointe de dripstone (la flèche non) ; à faux, rien ne casse. Au relevé, la charge de vent d'un distributeur brise aussi le pot. Projectile du distributeur : il part du point de tir (0,7 bloc devant le centre, 0,2 plus bas) et n'est montré qu'après son premier tick, comme chez BDS : la boule de neige ou l'œuf qui touche le pot dans ce tick n'a jamais d'`AddActor` |
| `respawnBlocksExplode` | `ancre-explose`, `ancre-inerte`, `lit-nether`, `ancre-nether` | l'ancre chargée utilisée hors du Nether et le lit utilisé dans le Nether explosent (rayon 5, feu) ; à faux, le clic ne fait rien ; la pierre lumineuse charge l'ancre. Dans le Nether, l'ancre chargée devient le point de réapparition (SetSpawnPosition au bloc des pieds du joueur, message `tile.respawn_anchor.respawnSet`, son `respawn_anchor.set_spawn`) ; un second clic ne fait rien ; à la réapparition, une charge est prise (son `respawn_anchor.deplete`) |
| `showCoordinates`, `showDaysPlayed`, `locatorbar` | `regles-du-client`, `gamerule-joueur` | GameRulesChanged envoyé, la règle agit chez le client |
| `invisibleArmor` | `armure-visible`, `armure-invisible` | BDS envoie les mêmes MobArmourEquipment à vrai et à faux, un par pièce changée, dans l'ordre des changements (plastron puis casque posés : deux paquets ; `/clear` : casque, puis plastron) : la règle n'agit que chez le client |
| `randomTickSpeed` | suite `survie-cultures` | rythme des ticks aléatoires |

Hors règle, `creeper-decroissance` mesure la décroissance des autres explosions : le creeper fait lâcher un bloc
cassé sur trois (1/rayon), quelle que soit la règle. L'ancre et le lit lâchent aussi un bloc sur `rayon`.

Appliquées sans harnais : `doWeatherCycle` (la météo change en plusieurs minutes de jeu),
`playersSleepingPercentage`, `functionCommandLimit`, et `doInsomnia` : à faux, le compteur de temps sans repos
reste à 1 et aucun phantom n'apparaît (`connection/sleep.rs`, `mob_spawner/phantom.rs`, d'après BDS 1.26.66.1).
Un harnais demanderait trois jours de jeu sans dormir (72 000 ticks, une heure), aucune commande ne réglant ce
compteur. Seul le client se sert de `playerWaypoints`, `showTags`, `showBorderEffect` et `showRecipeMessages`.
La suite `command-blocks` couvre `commandBlockOutput`, `commandBlocksEnabled` et `maxCommandChainLength`.
`recipesUnlock` n'agit que chez le client, `doLimitedCrafting` arrête le
déblocage des recettes comme chez BDS (« Paquets restants »).

Les règles sont gardées avec le monde, comme chez BDS, qui les écrit dans le `level.dat` et les relit à chaque
démarrage ; son `server.properties` n'a aucune clé pour elles. mc-rs les écrit dans
`worlds/<monde>/level.dat.json` (champ `game_rules`) à chaque `/gamerule` et à l'arrêt. Les clés `pvp`,
`do_daylight_cycle` et `do_weather_cycle` de `server.toml` ne donnent que les règles d'un monde qui n'en a pas
encore de sauvegardées, comme `level-seed` chez BDS. Harnais `redemarrage/regles` (plus haut, « Redémarrage du
serveur »).

Écarts relevés en chemin, laissés ouverts :

- Le pot fabriqué avec des tessons ne les garde pas : ni la recette de l'établi ni la pose ne les écrivent dans
  l'entité de bloc. Brisé, le pot lâche les tessons de son entité de bloc (ceux des structures) et une brique par
  face nue ; ce cas n'est pas relevé sur BDS, faute de pot à tessons obtenu par commande (relevé à faire par le
  craft dans un harnais).
- Le distributeur lance la charge de vent comme un objet : sa rafale à l'impact n'existe pas encore dans
  `projectile/`.
- Ancre vidée ou cassée avant la réapparition : mc-rs renvoie au point du monde sans message ; BDS non relevé.
- Mort hors du Nether avec une ancre comme point de réapparition : mc-rs fait passer le joueur dans le Nether
  par le chemin relevé pour le retour dans l'Overworld (`dimensions/mort-dans-le-nether`), sans relevé propre.

### Écarts de survie corrigés dans mc-rs

- Armure (13 décembre 2026) : mc-rs envoyait un MobArmourEquipment par tick avec toute l'armure ; il en envoie un
  par pièce changée, dans l'ordre des écritures des cases (`PlayerInventory::slot_mut`), les cases vidées sans
  passer par là (`/clear`) dans l'ordre des cases.
- Explosions (13 décembre 2026) : un objet au sol par bloc cassé chez mc-rs ; les objets sont regroupés en piles
  de 16 au plus, à la position du premier bloc de chaque pile (`explosion::merge_drop`).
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
- Repas et boissons : BDS termine lui-même l'usage et l'annonce par `CompletedUsingItem` (32 ticks pour la
  nourriture et les potions, 16 pour les algues séchées, 40 pour la bouteille de miel ; méthode 1 pour manger, 3
  pour une potion, -1 pour le seau de lait). mc-rs fait de même (`tick_item_use`) ; il attendait le second clic
  du client, comme PMMP.
- Lit : BDS ne mesure la distance qu'à la tête du lit (2,5 blocs acceptés, 2,6 refusés) et fixe le point de
  réapparition au bloc où se tient le joueur quand il se couche ; le joueur y réapparaît au centre. Au réveil,
  il est posé à côté du lit, à la première place libre de la liste de Java `BedBlock.findStandUpPosition` (côté
  choisi selon son regard). Vingt sondes l'ont montré ; l'« ordre de recherche » supposé venait du bot, que BDS
  repoussait hors du lit avant le clic quand un harnais le plaçait dedans.
- Mort : le premier `Respawn` porte la position où le joueur est mort, et seulement le dernier le point de
  réapparition. mc-rs mettait le point dans les deux, d'où l'idée fausse qu'après un redémarrage BDS oubliait
  le point fixé par `/spawnpoint`.
- Reconnexion : les effets retrouvés partent en `MobEffect` MODIFY, comme chez BDS.
- Liquides : BDS n'envoie que `water` et `lava` avec leur profondeur, jamais `flowing_*` ; un liquide qui tombe
  garde le déclin du liquide du dessus, bit de chute en plus. Un seau d'eau vidé sur une source de lave pose
  l'eau au-dessus et la lave durcit. Le son du seau part aux pieds du joueur ; la lave qui durcit ou coule
  dans l'eau grésille (`LevelEvent` 1004). Un liquide posé par `/setblock` ou `/fill` ne coule pas tant
  qu'un voisin ne change pas.
- Poses : après une pose ou un seau utilisé, BDS renvoie au joueur six blocs (le bloc cliqué, celui du dessus,
  celui du dessous, puis les trois mêmes autour du voisin côté face), quelle que soit la face. Les blocs que le
  client a prédits ne lui reviennent pas : porte ouverte ou fermée, porte et lit posés.
- Instabilité de `lave` : une fois par seconde, la sonde système de l'interface web (`sysinfo`, qui parcourt
  sous Windows tous les processus) bloquait la boucle principale 100 à 250 ms. Les paquets reçus attendaient,
  puis l'horloge rattrapait les ticks d'un coup : le joueur restait plus de ticks dans la lave que chez BDS.
  La sonde tourne maintenant dans son propre thread.
- Santé : BDS envoie la santé exacte (14,112 après 7 points de `/damage` portés par un casque de fer), mc-rs
  l'arrondi supérieur comme PMMP. Ces valeurs ont montré que BDS calcule l'armure comme Java
  (`CombatRules::getDamageAfterAbsorb`, robustesse comprise) : 7 points contre un casque de fer en perdent 0,112,
  3 points de zombie contre un plastron de fer 0,54. PMMP retirait 4 % par point d'armure.
- Repas : après un repas, BDS annonce la saturation avec un maximum égal à la faim (18 après une miche de pain
  mangée à 13). Il n'envoie pas au mangeur l'`ActorEvent` de repas (57) que PMMP lui adresse aussi.
- Armure posée : depuis que les demandes de pile acceptées ne renvoient plus d'`InventorySlot` (chantier
  parity), le plastron posé dans la case de torse n'arrivait plus au bot. BDS renvoie cette case, en un seul
  `InventorySlot` de la fenêtre 120.
- Armure usée : BDS annonce l'usure d'une pièce portée par un `PlayerArmorDamage` (case, puis valeur de
  `Damage` atteinte : 1, 2, 3, 4 pour quatre coups de zombie sur un plastron neuf) et ne renvoie pas la case ; le
  client applique l'usure. mc-rs fait de même (agent parity). Les pièces usées par un même coup partent dans un
  seul `PlayerArmorDamage` (BDS 1.26.70.3, plastron et casque sous `/damage` de 2 à 20 points, sonde du 12 décembre
  2026) ; la chute et la magie n'usent pas l'armure, le feu et les projectiles l'usent comme un coup.
- Armure brisée : le coup qui brise une pièce ne part pas en `PlayerArmorDamage`. BDS envoie la case vidée
  (`InventorySlot`, fenêtre 120) et le son `break` à hauteur des yeux (casque de fer passé de 165 à 166,
  `armure-brisee`). mc-rs envoyait un `PlayerArmorDamage` 166 et le son aux pieds.
- Armure posée, son : BDS joue `armor.equip_*` pour toute pièce posée, par une demande de pile comme par
  `/replaceitem`, au type `minecraft:player` avec l'identifiant du joueur, à une hauteur propre à la case :
  1,52 bloc au-dessus des pieds pour le casque, 0,9 pour le plastron et les jambières, les pieds pour les
  bottes. La même pièce reposée et une case vidée ne sonnent pas (`armure-pose`). Une case d'armure changée
  par le serveur part en un seul `InventorySlot`, sans la case vide que PMMP envoie avant ; `/replaceitem air`
  vide la case.
- Main secondaire : BDS joue `armor.equip_generic` (0,9 bloc au-dessus des pieds) pour un bouclier posé, rien
  pour un totem ni pour des flèches, et renvoie la case en un seul `InventoryContent` de la fenêtre 119, sans
  le contenu vide que PMMP envoie avant (`armure-pose`).
- `/clear` : BDS renvoie chaque case d'armure vidée par un `InventorySlot` de la fenêtre 120 avant
  l'inventaire entier (`commandes/clear-armure`) ; mc-rs aussi. Le format de l'inventaire entier reste celui de
  PMMP (écart connu de `commandes/clear`).
- Flèches : au tir d'un squelette, BDS joue `disappeared` (type `minecraft:arrow`) à 0,9 bloc au-dessus des
  pieds du tireur, puis `undefined` sans type et `bow` au type du squelette à 0,95 bloc ; à l'arc du joueur,
  `bow` sans type à 0,9 bloc au-dessus des pieds et `disappeared` à 0,9 bloc au-dessus des yeux. Toute flèche
  joue `reappeared` deux ticks de jeu après le tir, en vol ou plantée, et `bow.hit` à l'impact, sur un bloc
  comme sur un joueur (`squelette-tir`, `fleches/tir-arc`). mc-rs jouait `shoot` et `hit` pour le squelette.
- Effet instantané : `/effect @s instant_health 1 4` dure un tick chez BDS, et la réponse annonce 0 s.
- Niveau après reconnexion : BDS donne à l'attribut `minecraft:player.level` une valeur par défaut égale au
  niveau relu (5 après `/xp 5L`), et 0 en jeu ; mc-rs aussi (agent parity).
- Régénération : BDS suit la règle de Java (`FoodData::tick`). Le minuteur de soin n'avance que si la faim est à
  18 ou plus et la santé incomplète ; il rend un point à 80 ticks puis repart de zéro, et revient à zéro dès que
  l'une des deux conditions manque. mc-rs le faisait tourner sans arrêt et le remettait à zéro à chaque
  changement de faim : selon le lancement, le soin tombait jusqu'à 4 s plus tôt ou plus tard que chez BDS.
- Circuit de redstone : BDS l'évalue tous les deux ticks de jeu. Un producteur qui change (levier, bouton,
  plaque, observateur, rail détecteur…) n'est vu par ses voisins qu'à l'évaluation suivante : fil, lampe,
  trappe et porte changent 1 à 3 ticks après le levier, dans le même paquet. À cette évaluation, un répéteur de
  délai k ou un comparateur répond k - 1 évaluations plus tard, puis le délai reste de k évaluations d'un
  répéteur à l'autre. L'impulsion de 2 ticks d'un observateur est toujours vue : l'évaluation passe avant les
  mises à jour programmées du tick. mc-rs évaluait à chaque mise à jour de voisin, comme Java.
- Paquets de blocs : un bloc seul changé dans un sous-chunk pendant un tick part en `UpdateBlock`, plusieurs en
  un `UpdateSubChunkBlocks` qui garde toutes les écritures du tick, dans l'ordre (le piston y met l'air puis le
  bloc en mouvement à la même position). L'écoulement de l'eau et de la lave suit la même règle ; mc-rs
  envoyait tout en `UpdateBlock`.
- Plaques de pression : une plaque de bois ou de pierre enfoncée porte `redstone_signal` 1 et émet 15 ; son son
  part à 0,1 bloc au-dessus d'elle. Le joueur debout sur une plaque ne l'enfonçait pas chez mc-rs : ses pieds,
  tirés des yeux en `f32`, tombaient à 199,999 98 pour une plaque en y = 200.
- Actions du joueur : BDS les traite au tick qui suit leur réception. Le bouton de pierre se relâche 20 ticks
  après l'appui, 19 chez mc-rs qui comptait depuis le tick précédent.
- Entonnoir : déverrouillé, il verse son premier objet deux ticks plus tard (le comparateur qui lit le coffre
  s'allume 4 ticks après le déverrouillage derrière un entonnoir, 12 derrière deux).
- Blocs prédits : la trappe, le portillon, le levier et le bouton actionnés reviennent au joueur en
  `UpdateBlock` ; seule la porte ne lui revient pas. mc-rs le faisait déjà.
- Canne à sucre : le bloc du haut vieillit et pousse d'un bloc par cycle, trois blocs au plus (Java
  `SugarCaneBlock`) ; PMMP faisait vieillir le bloc du bas et poussait de deux blocs d'un coup. BDS n'envoie aux
  joueurs ni l'âge de la canne ni celui du cactus, seulement le bloc qui pousse ; mc-rs écrit ces âges sans les
  envoyer (`BlockWorld::set_silently`). Le haut d'un cactus de trois blocs vieillit encore et peut fleurir.
- Feu : BDS n'envoie pas son âge aux joueurs, seulement son extinction. Avec `randomTickSpeed` à 0, le feu ne
  vieillit ni ne s'éteint (allumé au briquet sur de la pierre, encore là après 10 s) ; à la vitesse 1, il
  s'éteint vers 12 s. mc-rs le faisait vieillir par ses ticks programmés quelle que soit la vitesse.
- Distributeur et dropper : les particules du tir, puis un `block.click` à leur position, devant la face. Une
  flèche envoie d'abord un `LevelEvent` 1002 (donnée 78 642) ; un dropper qui lance un objet ajoute un
  `block.click` à la position entière du bloc. mc-rs jouait un seul son au centre du bloc, `bow` pour la flèche.
- Bloc noyé : l'eau de sa seconde couche coule comme une source, et l'eau voisine la voit ; reprise au seau,
  l'eau qui coulait sèche. Elle ne coulait pas chez mc-rs. La seconde couche posée ou reprise au seau part en fin
  de tick, après les blocs que BDS renvoie au joueur qui a cliqué.
- `UpdateSubChunkBlocks` : l'entité synchronisée d'un bloc vaut -1 chez BDS, 0 chez mc-rs.
- Réapparition sans point propre au joueur (ni lit, ni `/spawnpoint`) : autour du point du monde, sur le dessus
  d'une colonne tirée dans le carré de `spawnRadius`, au centre du bloc ; avec `spawnRadius` à 0, sur le bloc du
  point, sans le centrer. Le premier `Respawn` porte le bloc du point, à la hauteur 32 767 quand le monde n'en
  garde pas la hauteur. mc-rs renvoyait le joueur au point de sa connexion (sous la plateforme du banc), et
  `/setworldspawn` ne changeait rien pour les joueurs connectés.
- Règles : `doTileDrops` à faux n'empêchait pas les objets d'un bloc cassé par le joueur ; `tntExplodes` à faux
  laissait amorcer la TNT ; la console de mc-rs écrivait encore ses réponses avec `sendCommandFeedback` à faux ;
  un wagonnet tué par `/kill` avec `doEntityDrops` à faux ne lâchait rien. Avec `doMobLoot` à faux, un mob tué
  par le joueur lâchait encore son orbe d'XP (BDS n'en lâche aucun, harnais `squelette`).
- Mode de jeu annoncé : BDS envoie 5 (« celui du monde ») dans StartGame et dans l'AddPlayer d'un autre joueur
  quand le joueur est dans le mode par défaut du monde ; mc-rs donnait la valeur en clair, comme PMMP
  (`connexion/startgame`, `survie-deux-joueurs/arrivee`).
- Commandes dans le Nether : `/fill` et `/setblock` tapés par un joueur changeaient les blocs de l'Overworld ;
  ils changent ceux de la dimension du joueur, envoyés aux seuls joueurs de ce monde (`retour`).
- `AnimatePacket` : le protocole 2225 le termine par la main qui s'anime (u8). L'encodeur de mc-rs-proto (bras
  du joueur, réveil, coups critiques) l'oubliait ; le bot le décodait en erreur au réveil (« panique : EOF »).
- XP de fonte : tirée une fois sur l'expérience cumulée au moment où le joueur reprend les objets (partie
  entière, plus un point avec la probabilité de la partie fractionnaire). Dix lingots de fer repris d'un coup
  rapportent 7 points chez BDS ; mc-rs tirait chaque lingot (Allay), soit de 0 à 10 points, 7 en moyenne.
- Observateur : chez BDS, il s'allume 2 ou 3 ticks après le changement qu'il voit, toujours sur un tick impair,
  et la lampe qu'il alimente un tick après lui (seize bascules à des ticks de parité variée, sonde du
  6 décembre 2026). mc-rs l'allumait toujours 2 ticks après ; sur un tick pair, la lampe attendait l'évaluation
  suivante du circuit et s'allumait 2 ticks après lui, d'où l'échec de `observateur` un lancement sur deux.
  Le harnais compte maintenant depuis l'observateur : le délai entre la pierre et lui dépend, chez les deux
  serveurs, de la parité du tick où arrive la commande.
- Terre labourée sèche : sous du blé, elle reste labourée chez BDS (128 plants sur terre sèche, sans eau, à
  `randomTickSpeed` 300). mc-rs la rendait à la terre comme PMMP, et le blé cassait. Elle reste sous les blocs
  de l'étiquette `minecraft:crop` de Bedrock (blé, carottes, pommes de terre, betteraves, baies sucrées,
  torche-fleur, plante à urne), pas sous les tiges de melon et de citrouille.
- `/replaceitem entity` sur un mob : mc-rs refusait toute cible qui n'est pas un joueur. Chez BDS, tout mob a
  les deux mains, les quatre pièces d'armure et le corps (une vache prend un casque, un zombie une armure de
  cheval) ; le numéro de case est ignoré ; `slot.hotbar` et `slot.inventory` répondent
  `commands.generic.exception`. La case changée part en `MobEquipment` (autre main : case 1, barre 0, fenêtre 0)
  ou en `MobArmourEquipment` complet. Suite `equipement-des-mobs`.

### Écarts de survie restants

Un harnais qui échoue pour une raison connue la porte dans `known`. Par chantier :

- Mobs (chantier mobs) : le zombie de mc-rs se met en marche dès son apparition, celui de BDS environ 400 ms
  plus tard. Les mobs se poussent entre eux et le joueur pousse les mobs qu'il
  chevauche (790ec4f, 866fd20) ; le serveur ne pousse pas le joueur, chez BDS non plus (son client s'en charge), et
  le bot ne le fait pas. Les harnais de combat passent depuis qu'ils se jouent de nuit (au soleil, le nombre
  d'`ActorEvent` dépendait du tick où le feu tombait entre deux coups) et que les coups sont espacés pour finir
  avant le premier tir du squelette et le dernier coup du zombie.
- Équipement tiré à l'apparition : au plus un zombie sur vingt (selon la difficulté locale) apparaît avec une
  lance, une épée ou une pelle de fer (`zombie_equipment.json`), chez les deux serveurs. Un zombie armé de
  BDS a tué le joueur pendant `zombie-attaque` (5,28 points par coup, plastron compris) ; le joueur mort,
  `squelette`, `usure-epee` et `armure-brisee` partaient sans épée ni armure. `zombie-attaque` désarme
  maintenant son zombie par `/replaceitem entity` dès l'apparition. Le zombie de `coups-sur-zombie` garde son
  équipement : désarmé pièce par pièce, il aurait le temps de frapper le joueur avant le premier coup d'épée.
- Nether : le relief diffère autour du portail d'arrivée. `retour` construit son propre portail autour du
  joueur (boîte vidée, sol et cadre d'obsidienne, portail posé par `/fill`) et ne passe plus par celui d'arrivée.
- Liquides : l'ordre des ticks programmés d'un même tick diffère entre les serveurs, et les instantanés sont pris
  entre deux vagues d'écoulement.
- Hasard : `culture` ne compare que la présence des stades 0 et 7 et de la récolte. `minerais`
  compare l'XP du charbon (0 à 2 points) à 2 points près et ne compare plus les orbes ; `four` cuit dix lingots,
  dont l'XP ne dépend plus du hasard (7 points), et compare la progression à 2/9 près pour l'XP du charbon
  reportée.
- Redstone : le délai entre un levier, un bouton ou une plaque et le circuit varie chez BDS de 1 à 4 ticks
  d'un lancement à l'autre, selon la parité du tick où l'action arrive (une fois 7 ticks pour une plaque). Les
  harnais déclenchés par un levier comptent depuis le premier bloc qui suit le levier ; ceux qui comptent depuis
  le levier, le bouton ou la plaque ont une tolérance de 2 ticks. Le bloc en mouvement d'un piston n'a pas de
  `BlockEntityVersion` dans ses données chez mc-rs (champ non comparé). BDS envoie l'objet ou la flèche d'un
  distributeur et ses `block.click` un tick après les particules, mc-rs dans le même tick ; l'objet lancé part
  chez BDS de sa position après un premier pas (non comparé).
- Cultures : un cactus ou une canne qui vient de pousser part chez BDS dans son état de fin de tick, vieilli par
  les ticks aléatoires qui l'ont touché depuis : âge 0, 1 ou 3 selon le hasard. mc-rs suit la même règle
  (`BlockWorld::set_silently` récrit l'écriture du tick), l'âge reste donc tiré au hasard des deux côtés, et
  `canne-cactus` compte les blocs par nom. La poudre d'os sur une canne à
  sucre la pousse encore de deux blocs d'un coup, comme PMMP (non mesuré sur BDS). La durée de vie d'un feu sur
  la pierre à la vitesse 1 est tirée au hasard (12 s ou plus de 20 s pour un feu seul) : `feu-vitesse-1` pose
  29 feux et compte ceux qui restent après 20 s, à 8 près. Sa reprise quand `randomTickSpeed` remonte au-dessus
  de 0 n'est pas mesurée.
- Ticks aléatoires à grande vitesse : à `randomTickSpeed` 1000, BDS ne tient plus ses 20 ticks par seconde sur
  la machine du banc (`/time query daytime` après 5,3 s de jour qui avance : 107 ticks à 0 et à 300, 44 à
  1000, 14 à 3000 ; mc-rs 107 jusqu'à 1000, 64 à 3000). Tout ce qui dépend du tick y est ralenti d'autant :
  le blé, les tiges et le cactus poussaient deux fois moins vite chez BDS et faisaient échouer `cultures-mures`,
  `canne-cactus` et `citrouille-pasteque`, joués maintenant à 300 pendant 30 ou 40 s. Les autres harnais à
  1000 (`arbre`, `terre-sechee`, `feu-ticks`, `glace-neige`) n'attendent qu'un premier changement.
- Liquides : l'eau qui sèche ne passe pas par les mêmes déclins aux mêmes ticks : chez BDS, un bloc et son voisin plus
  loin de la source peuvent changer dans le même tick, chez mc-rs le second attend le tick suivant (ordre des
  mises à jour programmées d'un même tick, non trouvé). `dalle-videe` ne compare que la seconde couche et l'état
  final.
- Règles : sans harnais, `doTileDrops` à faux laisse encore l'XP des minerais (non mesuré sur BDS), et l'eau d'un
  bloc noyé ne s'évapore pas dans le Nether.
- Wagonnet frappé : BDS retire 8 points d'intégrité par coup et ne les rend qu'après le troisième coup, un point
  par tick ; mc-rs retire 10 et rend un point par tick dès le premier. Le wagonnet ne casse jamais sous les cinq
  coups du bot chez BDS (non comparé, `kill-wagonnet` le tue par `/kill`).

### Châtiment et Fléau des arthropodes

La sonde `cx-melee-v4` de BDS 1.26.66.1 donne une épée en bois au joueur, déséquipe le zombie
et invoque une cible neuve à chaque coup. Châtiment cible la famille `undead`, Fléau la famille
`arthropod`. Les deux ajoutent `floor(2,5 × niveau)` PV avant l’armure. Le rejeu `cx-enchant-melee-v4-reprise`
retrouve les dégâts du tableau (100 coups, témoins compris).

| Coup | Sans enchantement | I | II | III | IV | V |
|---|---:|---:|---:|---:|---:|---:|
| Châtiment sur le zombie | 4,920 | 6,888 | 9,840 | 11,808 | 14,760 | 16,728 |
| Fléau sur l’araignée | 5 | 7 | 10 | 12 | 15 | 11,33333 |

Au niveau V, l’armure de l’araignée (plastron et jambières de diamant) lui permet de survivre. Châtiment ne
change pas les dégâts sur l’araignée et Fléau ne change pas ceux sur le zombie. Sur les 66 coups
de Fléau contre l’araignée, les deux serveurs envoient Lenteur I avec particules. Les durées
vont de 20 à 69 ticks selon le niveau. Le tirage utilisé par mc-rs va de `20` à `19 + 10 × niveau`,
bornes incluses. Le test unitaire couvre les deux bornes à chaque niveau.

La sonde `cx-enchant-weakness-bds` a mesuré Faiblesse I à IV à la main et avec une épée en bois ou
en diamant. Chaque niveau transforme les dégâts de base et le bonus de l’arme selon
`dégâts × 0,8 − 0,5`. Les dégâts sont ensuite bornés à zéro. Sous Faiblesse II, le bonus de Fléau II
passe de 5 à 3,2 PV et l’épée en bois seule passe de 5 à 2,3 PV.

Le rejeu `cx-enchant-melee-final-mcrs` sous Faiblesse II retrouve les dégâts des 46 coups valides
de la matrice BDS, avec un écart inférieur à 0,00001 PV. Le joueur retire 2,2218 PV au zombie
sans enchantement et 3,52272 à 9,82032 PV avec Châtiment I à V. Sur l’araignée, ces valeurs
sont de 2,3 PV sans enchantement et de 3,58 à 9,98 PV avec Fléau I à V (Lenteur I sur 30 coups).

### Butin

La mort passe à la table le niveau de Butin de l’objet tenu par le joueur qui porte le dernier coup.
`looting_enchant` multiplie un tirage réel par le niveau, puis arrondit le bonus. Une pile à zéro
après `set_count` reste à zéro. Un `limit` dans la table borne la taille de la pile. Pour les objets
rares du zombie, `random_chance_with_looting` ajoute un point de pourcentage par niveau aux 2,5 %
de base (table `zombie.json` des packs vanilla).

Les captures `cx-enchant-looting-bds` (BDS 1.26.66.1) et `cx-enchant-looting-mcrs` comptent les
objets dans les paquets `AddItemActor`. La sonde attribue chaque mort à Steve avec
`/damage … entity_attack entity Steve`. Par espèce et par serveur, elle compte 320 morts sans
enchantement et 768 morts pour chacun des niveaux I et III. Le tableau donne les moyennes par
mort dans l’ordre BDS puis mc-rs.

| Objet | Sans Butin | Butin I | Butin III |
|---|---:|---:|---:|
| Chair putréfiée du zombie | 0,975 / 0,984 | 1,354 / 1,309 | 1,908 / 2,099 |
| Objet rare du zombie | 0,019 / 0,022 | 0,044 / 0,036 | 0,049 / 0,056 |
| Os du squelette | 0,988 / 1,031 | 1,309 / 1,279 | 1,973 / 1,902 |
| Flèche du squelette | 0,959 / 0,919 | 1,311 / 1,365 | 1,997 / 1,978 |
| Ficelle de l’araignée | 0,984 / 1,031 | 1,368 / 1,353 | 2,013 / 2,198 |
| Œil d’araignée | 0,447 / 0,491 | 0,742 / 0,789 | 1,236 / 1,326 |

Les intervalles à 95 % non corrigés de l’écart mc-rs moins BDS couvrent zéro pour 16 des 18
moyennes du tableau. Les deux écarts observés à Butin III sont de +0,191 chair et +0,185 ficelle
par mort. Avec Butin III, les deux serveurs produisent des piles de 1 à 5 pour la chair, les os,
les flèches et la ficelle.

La table témoin `cx-looting-rounding-v2-bds` fixe la pile de charbon à 1.
Sur 970 cochons adultes, Butin III donne 154, 345, 324 et 147 piles de 1 à 4.
Les probabilités prévues par `arrondi(tirage × 3)` valent 1/6, 1/3, 1/3 et
1/6. Un bonus fixe de 0,5 donne 3 lapis pour une base de 1 au niveau III.
À base zéro, la pépite d’or témoin reste absente avec Butin III.

`set_count` donne zéro à 0,5 et un objet à 1,9. La plage 1,9 à 3,1 donne
320 piles de 1, 330 de 2 et 320 de 3. mc-rs tronque les bornes avant le
tirage entier comme BDS. Le test vérifie ce tirage, l’arrondi du bonus
après multiplication et la pile vide. Les tables vanilla du banc ont
des bornes entières et une moyenne théorique de 2 chair ou ficelle par
mort avec Butin III.

Le rejeu `cx-looting-rounding-v2` compte 2 048 morts par espèce sur chaque
serveur. BDS et mc-rs donnent respectivement 2,021 et 1,985 chairs par
zombie, puis 2,045 et 1,952 ficelles par araignée. Les excès de la première
série ne se reproduisent pas. Les intervalles à 95 % de l’écart mc-rs moins
BDS vont de −0,138 à +0,066 pour la chair et de −0,195 à +0,009 pour la ficelle.

### Raccommodage et Malédiction du lien

Sur BDS 1.26.66.1, une orbe de 1 XP répare deux points d’usure. Elle peut aussi réparer le dernier
point d’usure. Le joueur reçoit alors 1 XP. La sonde `cx-enchant-mending-binding-v3-bds` a
produit une orbe de 3 XP devant des casques usés de 3 puis 5 points. Le casque revient à zéro
et le joueur reçoit respectivement 2 et 1 XP. Le coût est `floor(points réparés / 2)`.

Dans `cx-enchant-mending-choice-bds`, huit orbes de 1 XP réparent 10 points sur la hache tenue
et 6 sur le casque. La pioche inactive reste usée de 20 points. Une orbe peut réparer un seul
des objets tenus ou portés. Le reste alimente la jauge d’expérience.

Le retrait d’un casque avec Malédiction du lien est refusé en survie (statut 65
`CannotRemoveItem`, schéma `ItemStackNetResult.json`). Le clic dans le vide avec un autre
casque laisse la pièce maudite équipée. Le retrait est accepté en créatif (statut 0).

Les rejeux mc-rs retrouvent les statuts 0, 65 et 0 ainsi que le refus du clic. Avec une orbe de
3 XP, le casque usé de 3 points revient à zéro et le joueur reçoit 2 XP sur les deux serveurs.
Le rejeu avec huit orbes répartit 16 points de réparation entre la hache et le casque (8 chacun).
La pioche inactive reste au même degré d’usure. BDS annonce la réparation de l’objet tenu par
`InventoryTransaction`. mc-rs utilise `InventorySlot` pour la même mise à jour.

La sonde `cx-mending-choice-v2` donne 48 orbes de 1 XP à chacun de cinq
joueurs. Avec des usures hache/casque de 400/200, 180/300 et 200/200,
BDS choisit la hache 23, 20 et 27 fois. mc-rs la choisit 28, 22 et 25 fois.
Le total est de 70 sur 144 pour BDS et de 75 sur 144 pour mc-rs. Cet écart
de 3,5 points de pourcentage a un intervalle à 95 % d’environ −8 à +15 points.
Quand une seule des deux pièces est usée, elle reçoit les 48 réparations
sur chaque serveur, quelle que soit la pièce. Les observations concordent
avec le tirage uniforme entre pièces équipées et usées, déjà appliqué par mc-rs.
Le retrait du casque après huit orbes dans `cx-mending-choice-readout-bds`
confirme la répartition des 16 points dans les cinq configurations.

### Infinité et Perforation

L’enchantement NBT 22 (`bow_infinity` dans les données Mojang) conserve l’alias `infinity`.
Sur BDS et mc-rs, le tir use l’arc d’un point. Avec deux flèches ordinaires en réserve, le
tir témoin en laisse une et le tir avec Infinité en laisse deux. Sans munition, l’arc avec
Infinité ne tire pas. Ces trois cas sont dans `cx-enchant-ranged-bds` et
`cx-enchant-ranged-final-mcrs`.

L’arbalète se charge au terme de la tension. La flèche de Perforation poursuit son vol tant
que son nombre d’impacts ne dépasse pas le niveau. Un bloc arrête toujours la flèche. Dans
la rangée espacée de `cx-enchant-ranged-row-bds`, les niveaux I, III et IV permettent
respectivement 2, 4 et 5 coups. Un husk peut subir deux coups du même projectile (sur deux ticks).
Le rejeu `cx-enchant-ranged-row-final-mcrs` touche respectivement 2, 4 et 5 husks distincts.
Sur une rangée plus serrée, le tir de Perforation III blesse trois husks sur mc-rs et quatre
sur BDS. Les dégâts par cible dans la série espacée vont de 6,941 à 12,204 PV sur BDS et de
8,40 à 9,84 PV sur mc-rs, qui applique le modèle de dégâts d’arbalète d’Allay.

### Appât et Chance de la mer

Le premier relevé compare les délais entre l’apparition du flotteur et la touche,
par temps clair dans un bassin à ciel ouvert. La Chance de la mer est à zéro.
Les mesures mc-rs du tableau précèdent la correction du minuteur.

| Appât | BDS, lancers avec touche | BDS, délai moyen | mc-rs, lancers avec touche | mc-rs, délai moyen |
| --- | ---: | ---: | ---: | ---: |
| 0 | 49 | 21,81 s | 510 | 21,24 s |
| I | 64 | 13,64 s | 511 | 16,87 s |
| II | 64 | 10,63 s | 510 | 14,25 s |
| III | 64 | 8,16 s | 512 | 11,64 s |

Les bots BDS ferrent au paquet de touche (`cx-fishing-serie-bds`). Le test Rust
mesure les ticks de `FishingHook::update` convertis à 20 TPS, sur 512 lancers
par niveau, avec cinq lancers sans touche en 60 secondes sur l’ensemble.
Les lancers encore en cours à la fin de la capture BDS sortent des moyennes.

Les captures `cx-fishing-timing-v1-bds` suivent le flotteur de chaque bot par
son `AddActor` et les événements 14 (attente), 12 (approche) et 13 (touche).
Le délai jusqu’au premier événement 12 donne 25 classes espacées de 20 ticks
à Appât 0, sur 256 flotteurs. Les deux séries BDS réunies donnent 128 flotteurs
par niveau enchanté. En prenant le dernier 14 plus un tick, les classes
`arrondi((ticks − 26) / 20)` vont de 4 à 28, de 0 à 23, de 0 à 18 et de 0 à 13.
La classe zéro contient 0, 13, 40 et 55 flotteurs sur 256, 128, 128 et 128.

Le minuteur mc-rs tire un nombre entier de secondes de 5 à 29, retire
5 secondes par niveau d’Appât et borne le résultat à une seconde. Cette règle
prévoit 0, 8, 28 et 48 % dans la première classe, contre 0, 10, 31 et 43 %
mesurés sur BDS. La relance à 10 % aurait donné plus de 29 secondes dans
6,64 % des lancers sans Appât. On n’en voit aucun parmi les 256 flotteurs.
Le premier 12 survient parfois après plusieurs ticks sans 14. Le plus long
délai à Appât III vaut 301,8 ticks au premier 12 et 291,7 ticks au dernier 14
plus un tick. Les coefficients d’Allay pour la pluie et l’abri restent à mesurer.

Les métadonnées 33, 34 et 35 donnent le décalage horizontal du sillage et son
angle. Sur BDS, le rayon diminue de 0,1 bloc par tick. Les 60 durées d’approche
de 20 à 79 ticks apparaissent dans le décompte de 256 flotteurs. Quand le
sillage passe hors du bassin, les événements 12 s’interrompent et le rayon
continue de diminuer. mc-rs reproduit ce déplacement et envoie les coordonnées
avec l’événement. L’angle reste fixe pendant une approche sur mc-rs.

Attente jusqu’au premier événement 12 en ticks, sur les captures
`cx-fishing-timing-v1-bds` et `cx-fishing-timing-v2-mcrs`.

| Appât | Flotteurs BDS | Moyenne BDS | Flotteurs mc-rs | Moyenne mc-rs |
| --- | ---: | ---: | ---: | ---: |
| 0 | 256 | 364,45 | 64 | 362,86 |
| I | 64 | 229,80 | 32 | 275,33 |
| II | 64 | 148,63 | 32 | 177,00 |
| III | 64 | 108,97 | 64 | 103,07 |

Le rejeu du minuteur seul sur 256, 64, 48 et 64 flotteurs donnait 353,75,
220,39, 150,46 et 102,33 ticks. Le rejeu complet donne de 19 à 77 événements
12 par approche, contre 19 à 78 sur BDS. La moyenne par niveau va de 38,75 à
42,47 sur mc-rs et de 45,42 à 52,31 dans la nouvelle série BDS.

Ces prises BDS sont relevées avec Appât à zéro. Les taux mc-rs sont ceux de
`category_chances` en eau libre.

| Chance de la mer | Prises BDS | Trésors BDS / mc-rs | Déchets BDS / mc-rs |
| --- | ---: | ---: | ---: |
| 0 | 49 | 1 (2,0 %) / 5,0 % | 4 (8,2 %) / 10,0 % |
| I | 53 | 3 (5,7 %) / 7,1 % | 2 (3,8 %) / 8,05 % |
| II | 46 | 5 (10,9 %) / 9,2 % | 5 (10,9 %) / 6,1 % |
| III | 53 | 5 (9,4 %) / 11,3 % | 3 (5,7 %) / 4,15 % |

À chaque niveau de Chance, les taux mc-rs tombent dans les intervalles de Wilson
à 95 % des observations BDS. Avec Appât III seul, BDS donne 4 puis 3 trésors
sur 64 prises dans chaque série. `category_chances` donnait alors 0 % de trésors.
Après correction, cette probabilité vaut 5 % en eau libre pour chaque niveau
d’Appât sans Chance de la mer. Le rejeu complet donne quatre trésors parmi
60 prises reconnues par le bot sur 64 touches avec Appât III seul.

### Empalement et Canalisation

Sur BDS 1.26.66.1, le lancer sans bonus retire 8 PV. Empalement III retire
15,5 PV au golem de fer hors de l’eau, sous la pluie à ciel ouvert, et 8 PV
sous un toit. Empalement V lui retire 20,5 PV dans l’eau. En mêlée, le
trident témoin retire 9 PV. Dans l’eau, Empalement III arrondit le bonus
à 7 PV, pour 16 PV au total. Le rejeu `cx-trident-final-mcrs` retrouve
les deux dégâts sous la pluie, le lancer dans l’eau et le coup de mêlée
dans l’eau.

Après huit secondes d’orage, le lancer de Canalisation I retire 7,872 PV
au husk sur les deux serveurs. Le son `item.trident.thunder` et l’éclair
partent en (0, 200, 2) à ciel ouvert. Sous le toit, seul l’impact est
observé.

La sonde `cx-channeling-seuil-v1-bds` compte les ticks de jeu écoulés
depuis le `LevelEvent` 3002 jusqu’à l’impact sur un husk à ciel ouvert.
Depuis le beau temps, le 94e tick donne un impact seul et le 95e un éclair.
Depuis une pluie installée, l’impact seul arrive au 90e tick et le premier
éclair au 91e. Ces deux seuils correspondent à un produit des intensités
de pluie et d’orage strictement supérieur à 0,9, avec un pas de 0,01 par
tick de jeu sur les deux intensités. L’ancien seuil mc-rs demandait une
intensité d’orage maximale, atteinte en environ deux secondes à raison
de 0,01 par tick serveur.

Le rejeu corrigé `cx-channeling-final-v2-mcrs` compte les ticks entre le
premier score après le `LevelEvent` 3002 et le score du tick d’impact,
bornes comprises. Depuis le beau temps, le tir au tick 94 donne un
impact seul. Les deux tirs au tick 95 donnent chacun un éclair. Depuis
une pluie installée, les trois tirs au tick 90 donnent un impact seul
et celui au tick 91 donne un éclair.
Les tests unitaires vérifient le pas d’intensité, ces quatre bornes et
le rechargement d’un orage enregistré.

Depuis un orage installé, la même sonde de score part du premier
`LevelEvent` de sortie d’orage. Sur BDS (`cx-channeling-sortie-v1-bds`),
le dernier éclair arrive au tick 9 avec `/weather rain` et au tick 4
avec `/weather clear`. Les impacts aux ticks 10 et 5, respectivement,
ne donnent plus d’éclair. La commande de pluie envoie uniquement
`LevelEvent` 3004, donnée 0. La commande de beau temps envoie 3003
puis 3004, chacun avec la donnée 0. Les paquets portent la position
(0, 0, 0).

Avant la correction, mc-rs coupait Canalisation dès la commande et
envoyait en plus 3001 à 65 535 lors du passage à la pluie. Canalisation
dépend désormais du produit des intensités pendant la baisse. Le modèle
applique un premier pas de 0,01 à la commande et poursuit la baisse à
chaque tick de jeu.

Le rejeu corrigé `cx-channeling-sortie-final-mcrs` retrouve les deux
séquences de paquets et les mêmes bornes. Vers la pluie, le tick 9
donne un éclair et les deux impacts au tick 10 n’en donnent aucun.
Vers le beau temps, les deux impacts au tick 4 donnent chacun un
éclair et les deux au tick 5 n’en donnent aucun. Deux tests unitaires
fixent les bornes et les événements de sortie d’orage.

### Masse

Mesures sur BDS 1.26.66.1 avec l’étape `fall` du bot (`scripts/dev/bds_capture/scenario.go`) : le bot tombe et frappe en pleine chute une cible posée sur un pilier, à la hauteur qu’il atteint au tick voulu. Il applique la gravité de Bedrock (déplacement, puis `vy = (vy − 0,08) × 0,98`), rejoue les corrections de mouvement du serveur et applique les SetActorMotion qui le visent. Une fois posé, il envoie `VerticalCollision` comme le vrai client : mc-rs en tire l’appui au sol, BDS le calcule lui-même. Séries `cx-mace-damage`, `enchant`, `density`, `knockback`, `wind` et `windpig`, lancées par `run/cx-mace.py`.

- Coup au sol : 6 points. Chaque coup use la masse d’un point, qu’il écrase ou non.
- Le coup écrase au-delà de 1,5 bloc de chute ; à 0,77 bloc, il reste un critique simple (9 points). Le bonus vaut 4 points par bloc jusqu’à 3 blocs, 2 jusqu’à 8, puis 1, et le coup reste critique : (6 + bonus) × 1,5. Relevé de 1,59 à 20,28 blocs sur un golem de fer.
- Densité ajoute la partie entière de 0,5 × niveau × chute avant le critique : 2, 5, 8, 11 et 14 points du niveau 1 au niveau 5 à 5,69 blocs. Au sol, elle n’ajoute rien.
- Brèche retire 0,15 par niveau à la part des dégâts que l’armure retient. Au sol, un zombie en diamant perd 1,56, 2,46, 3,36, 4,26 puis 5,16 points du niveau 0 au niveau 4. Ces valeurs montrent aussi que BDS plafonne l’armure à 20 points, car avec ses 2 points naturels ce zombie en compterait 22 et ne perdrait que 1,2 point. `armor_reduction` applique ce plafond à tous les coups.
- Paquets du coup écrasant : ActorEvent de coup avec la cause 34 (2 pour un coup de masse qui n’écrase pas), Animate critique, SetActorMotion (0, 0, 0) vers l’attaquant, LevelEvent 9815 aux pieds de la cible, puis le son `mace.smash_ground` aux yeux de l’attaquant (`mace.heavy_smash_ground` au-delà de 5 blocs de chute). La chute de l’attaquant repart de zéro : le reste de la descente fait ses dégâts habituels.
- Les entités situées dans un cube de 3,5 blocs autour de la cible reçoivent 0,6 × (2,5 − distance) à l’horizontale, dans l’axe qui va de la cible à l’entité, et 0,5216 vers le haut. Au-delà de 2,5 blocs, la poussée devient négative et BDS attire l’entité vers la cible. La hauteur de chute ne change rien et un coup au sol ne repousse personne. Sur mc-rs, les huit zombies de `cx-mace-knockback2` suivent la trajectoire de BDS au millième.
- Charge venteuse envoie à l’attaquant SetActorMotion (0, 1,1, 0), (0, 1,63, 0) puis (0, 2,06, 0) selon le niveau, quelle que soit la chute, avec un LevelEvent 3614 (donnée 3) et le son `wind_charge.burst` à ses pieds. Les entités proches reçoivent la même force, atténuée jusqu’à 6,32 blocs de la rafale et dirigée vers leurs yeux, comme dans une explosion de Java. Sur douze zombies hors de portée du recul, l’écart à BDS est de 1,4 % en moyenne et 4,4 % au plus. La rafale des charges de vent vise désormais elle aussi les yeux des mobs.
- Dégâts de chute : BDS tronque `chute − 3` là où PMMP arrondit au-dessus. Les envols de 12,36, 17,93 et 20,04 blocs coûtent 9, 14 et 17 points. `fall_damage` tronque désormais.
- Deux écarts valaient pour toutes les armes : BDS met 55 dans la donnée de l’Animate du coup critique (épée comme masse) et ne renvoie pas le son `attack.strong` à l’attaquant. mc-rs fait de même.

Le rejeu mc-rs (`cx-mace-*-mcrs`) donne les mêmes dégâts, la même usure, les mêmes paquets et le même recul. Une différence de temps demeure : BDS traite parfois le coup au tick qui suit son envoi, avec la chute et la position de ce tick-là (cinq fois sur cinq dans la série Densité au tick 12), alors que mc-rs le traite au tick de l’envoi. Les deux serveurs appliquent alors la même formule à des chutes différentes. Le champ `Tick` des SetActorMotion vaut 0 sur mc-rs, le tick du joueur sur BDS.

Pas encore mesuré, et marqué `shortcut:` dans le code : le son `mace.smash_air` d’une cible en l’air, la résistance partielle au recul, le recul des joueurs proches, les portes et boutons actionnés par la rafale, le message de mort et Charge venteuse au-delà du niveau 3. mc-rs ignore aussi l’événement `minecraft:from_player` de `/summon` : son golem invoqué riposte, et la série de l’envol a été refaite avec un cochon pour cette raison.

### Enchantements en attente

| Enchantement | Travail restant |
| --- | --- |
| Agilité aquatique (`depth_strider`) | Mesurer la vitesse du joueur dans l’eau à chaque niveau, puis appliquer le bonus des bottes au déplacement et à sa validation serveur. |
| Rapidité des âmes (`soul_speed`) | Mesurer la vitesse et l’usure des bottes sur le sable et la terre des âmes, puis appliquer ces effets quand le joueur marche sur les blocs concernés. |
| Furtivité rapide (`swift_sneak`) | Mesurer la vitesse accroupie par niveau, puis appliquer le bonus des jambières au déplacement et à sa validation serveur. |

### Ticks aléatoires et pousse des cultures

Bedrock détermine la hauteur occupée depuis le bas de la dimension jusqu’au dernier sous-chunk qui contient
un bloc ou un liquide. Il tire `floor(2,5 × hauteur en sous-chunks) × randomTickSpeed` positions par
chunk et par tick de jeu. Le tirage peut tomber dans un sous-chunk vide sous cette limite. L’ancien mc-rs
tirait `3 × randomTickSpeed` positions dans chacun des sous-chunks actifs, comme PocketMine-MP.

Dans le serveur Linux 1.26.52.3, `LevelChunk::tick` (image Ghidra `0x0cae2940`) calcule le budget à
`0x0cae5041` et le multiplie par la règle à `0x0cae519d`. Le tirage à `0x0cae56ff` lit X dans les bits
2 à 5, Z dans les bits 10 à 13 et Y dans les 14 bits de poids fort, modulo la hauteur en blocs. Le serveur
Linux 1.26.66.1 conserve la multiplication par 2,5 à `0x0d098291` et le modulo vertical à `0x0d09890c`.
mc-rs garde son générateur aléatoire et reproduit le budget et la distribution des coordonnées.

La sonde sur BDS 1.26.66.1 (Windows) a placé 376 blocs de glace par hauteur de colonne. Chaque bloc
reposait sur de la pierre lumineuse, assez près pour fondre au premier tick aléatoire. Deux répétitions par
vitesse donnent les cadences suivantes par sous-chunk, tick de jeu et unité de `randomTickSpeed`.
L’exposition est calculée avec `/time query daytime` avant et après le tirage. Le nombre de blocs restés
intacts donne l’estimation de la cadence.

| Sous-chunks dans la colonne | Attendu à la hauteur de la glace | Vitesse 4 | Vitesse 40 | Vitesse 160 |
|---|---:|---:|---:|---:|
| 1 (glace en y = −56) | 2,00 | 1,87 | 2,11 | 1,96 |
| 17 (glace en y = 200) | 2,46 | 2,37 | 2,45 | 2,38 |
| 18 (glace en y = 200, pierre en y = 223) | 2,46 | 2,40 | 2,61 | 2,44 |

Un plant immature gagne un stade sur un tirage nul parmi `floor(25 / F) + 1` valeurs. La luminosité
effective, après la baisse de la lumière du ciel, doit atteindre 9. Le facteur `F` commence à 1. La
terre labourée du dessous ajoute 1 si elle est sèche et 3 si son humidité est supérieure à zéro. Chacune
des huit cases de terre labourée autour d’elle apporte le quart de cette contribution. Un plant de même
type en diagonale, ou des voisins de même type sur les deux axes, divise le total par deux une seule fois.
Le support du plant voisin n’entre pas dans le calcul du malus.

- BDS Linux 1.26.52.3, `CropBlock::randomTick` à `0x0c69e950`, voisinage à `0x0c69eae0`. La configuration
  du blé fixe 25, 9 et le stade maximal 7 (`0x05b32633`). Les constructeurs de la carotte, de la betterave
  et de la pomme de terre chargent les mêmes valeurs (`0x0c6a6919`, `0x0c83bbd9`, `0x0d0570b9`).
  Le tirage entier a une borne supérieure exclusive (`Random::nextInt`, `0x08b5a9c0`).
- `StemBlock::randomTick` emploie la même chance pour les tiges de pastèque et de citrouille
  (`0x0d008d60`, division à `0x0d009222`). La torche-fleur hérite du gestionnaire de `CropBlock`
  (`0x0cf9bda9`). La plante urne a son propre gestionnaire et appelle le même calcul de voisinage
  (`0x0d051d70`). mc-rs ne simule pas encore les stades de ces deux plantes.
- La fonction de luminosité à `0x0c9d5ba0` retient le maximum de la lumière émise par les blocs et de la
  lumière du ciel réduite. Dans BDS Windows 1.26.66.1, deux essais à minuit avec 376 plants par humidité
  et 188 plants par autre culture n’ont donné aucune pousse à ciel ouvert pendant environ 167 ticks de
  jeu à vitesse 160. Les mêmes rangées ont poussé à midi.

La sonde du blé a joué le même scénario avant et après le correctif. Chaque série comprend dix essais
à midi, à `randomTickSpeed` 160, avec 376 plants par humidité et par essai en y = 200. Les rangées
contiennent une seule culture et les bouts de rangée sont exclus. En terre humide, `F` vaut 5,5 et la
chance par tick aléatoire vaut 1 sur 5. En terre sèche, `F` vaut 2,5 et la chance vaut 1 sur 11. Le taux
mesuré compte les changements de stade par tick de jeu et par plant encore immature. Une fois ce taux
rapporté au budget de tirage de BDS à cette hauteur, la chance estimée chez BDS est de 19,7 % sur terre
humide et 9,0 % sur terre sèche.

| Sol du blé | BDS, pousses avant / après | mc-rs, pousses avant / après | Écart avant | Écart après |
|---|---:|---:|---:|---:|
| Humide | 11 857 / 11 688 | 14 355 / 12 011 | +21,7 % | +3,0 % |
| Sec | 5 344 / 5 526 | 6 718 / 5 406 | +24,7 % | −2,1 % |

En réunissant les deux séries de BDS, le témoin compte 7 520 plants par humidité. mc-rs compte 3 760
plants par humidité et par version. L’écart passe de +23,1 % à +1,8 % sur terre humide, avec un
intervalle à 95 % de −0,7 % à +4,5 %, et de +23,2 % à −0,9 % sur terre sèche, avec un intervalle de
−3,5 % à +1,8 %. Les intervalles de Welch sont calculés sur les logarithmes des taux par essai.
Avec la seule série BDS du lancement après correction, l’intervalle humide est de +0,3 % à +5,8 %.
Les carottes, pommes de terre, betteraves et les deux tiges comptent chacune 1 880 plants par série.
Après correction, leurs écarts face aux deux séries BDS sont compris entre −0,3 % et +1,3 %.

Avec un bot sur un monde plat de mc-rs en release, `/timings` relève 900 appels de `random_ticks`
pour 300 ticks de jeu dans chacune des trois fenêtres de 15 s par vitesse. À `randomTickSpeed` 1,
les moyennes vont de 0,046 à 0,076 ms par appel, avec un maximum de 1,88 ms. À 300, elles vont de
4,111 à 4,767 ms par appel, avec un maximum de 32,20 ms.

### Liquides et colonnes de bulles

Le 31 décembre 2026, mc-rs réussit 47 des 60 scénarios contre BDS 1.26.70.3, contre 10 au premier
passage du 22 décembre. Le [rapport du banc](inventaire/banc-liquides.md) retient la dernière mesure de
chaque scénario. Le bot joue sans compte Xbox. La suite du Nether repart d’une nouvelle capture avec
un mur autour de la lave. Les 12 scénarios de `survie-liquides` et les neuf blocs de `blocs-masse/techniques`
passent. Une colonne posée dans l’air renvoie désormais `commands.setblock.noChange`.

Les cinq scénarios des fruits passent, ainsi que `survie-cultures/citrouille-pasteque`. Au premier essai,
la poudre d’os faisait passer la tige du stade 0 à 7 en deux doses chez mc-rs et trois chez BDS.
Le test part maintenant du stade 5 pour mesurer la consommation à maturité indépendamment du tirage.
Sur les 13 scénarios de culture, 11 passent au premier essai. Le chêne donne 24 feuilles chez BDS
contre 56 chez mc-rs et la glace garde 6 blocs contre 15. Ces deux tests passent au second essai.

Les 13 écarts du rapport restent ouverts.

- `liquides` réussit 16 scénarios sur 21. Les ticks de séchage de l’eau et de la lave diffèrent.
  Sur le dernier relevé de lave, la case (1, 200, 0) sèche au tick 60 chez BDS et 88 chez mc-rs.
  Les deux serveurs finissent avec les mêmes 25 cases vides. Les mélanges `lave-sur-eau` et
  `eau-tombe-sur-lave` diffèrent pendant la propagation. Dans `casse-eau`, mc-rs lâche six objets
  contre sept chez BDS. Il manque le butin de la toile et les points de départ diffèrent.
- `liquides-nether` réussit 4 scénarios sur 5. Dans `eau-evaporee`, les 151 cases finissent au même
  niveau. Six passent par une profondeur supplémentaire chez BDS. L’eau issue du distributeur reste à mesurer.
- `colonnes-de-bulles` réussit 16 scénarios sur 19. Le changement de base et son retrait ne renvoient
  plus de seconde couche superflue. mc-rs écrit encore trop de blocs quand l’eau arrive après la base
  ou quand la colonne est percée. Le cochon manque dans la zone haute après quatre secondes.
- `objets-brules` réussit 6 scénarios sur 10. Il manque des sons dans la lave et près du feu de camp.
  La terre survit dans la lave coulante et la commande de recherche inverse les deux objets en netherite.
  Les deux sacs libèrent leur contenu. Ces scénarios excluent la position, la vitesse et les métadonnées
  du paquet de création. Le [test strict du sac](inventaire/banc-sacs.md) relève toujours un écart de trajectoire.

Les 82 contrôles complémentaires donnent 74 réussites après reprise. Les huit écarts concernent
`sacs/bruler`, les deux limites des colonnes pour le joueur (`monte-surface`, `descend-haut`),
`saut-2`, `levitation` et le terrain (`surface`, `colonne-0-0`, `bedrock`). Les trois redémarrages de raid
passent. Le vol à 30 joueurs reste à mesurer.

#### Charge de la nappe d’eau

Sur un monde plat de graine `4817747595384169343`, un joueur pose 64 sources avec
`/fill -4 200 -4 3 200 3 flowing_water` sur un sol de pierre. La distance de vue vaut six chunks.
Chaque mesure dure huit secondes après la remise à zéro de `/timings`. Les deux passages du nouveau
serveur retrouvent les blocs de BDS dans le carré de 24 blocs de côté. Les deux anciens échouent.

| Passage | Tick moyen (ms) | 99ᵉ percentile (ms) | Phase `blocks` par appel (ms) |
|---|---:|---:|---:|
| `cbedefb8`, premier | 0,161 | 1,421 | 0,016 |
| Nouveau, premier | 0,162 | 1,554 | 0,018 |
| `cbedefb8`, second | 0,148 | 1,434 | 0,015 |
| Nouveau, second | 0,167 | 1,925 | 0,018 |

### Résultats

Lancement complet des onze suites le 5 décembre 2026 (branche `agent/survival` sur `main` 4d20bda, BDS
1.26.66.1), commande ci-dessus : 119 harnais réussis sur 133. Puis `survie-liquides`, `survie-combat` et
`survie-regles` relancées après les dernières corrections du banc (`rayon-deux`, réponses de la console) :
`survie-liquides` 12 sur 12, `survie-regles` 23 sur 23.

Relancées le 6 décembre 2026 avec les trois suites de refus (branche `agent/survival` sur `main` 8e01af2) : 128 harnais réussis sur 139. Les échecs connus du tableau reviennent (`four`, trois harnais de `survie-combat` sur les mobs, `armure-brisee`, `retour`, `arrivee`), plus quatre qui tiennent au hasard ou au moment de la mesure : `minerais` (orbe d'XP d'un minerai), `feu-vitesse-1` (feu éteint chez BDS), `lit-et-nuit` (drapeau `MOVING` présent chez BDS) et `reapparition-au-lit` (hauteur du point de réapparition). `survie-blocs` relancée seule : `lit-et-nuit` et `reapparition-au-lit` passent, seul `culture` échoue (hasard de la poudre d'os).

Vague 6, le 6 décembre 2026 (branche `agent/survival` rebasée sur `main` 8af13fe, BDS 1.26.66.1), onze suites de
survie et trois de refus : 137 harnais réussis sur 139. Les deux échecs tiennent au hasard ou au moment de la
mesure : `observateur` (deux changements deux ticks plus tard chez mc-rs ; il passait sur `main` 1b3bb62) et
`citrouille-pasteque` (fruit né d'un autre côté de la tige). Le lancement précédent, sur `main` 1b3bb62, donnait
127 sur 139, dont dix échecs de `survie-liquides` dus à la mise en veille du PC pendant la partie de mc-rs ;
`survie-liquides` relancée seule : 12 sur 12.

Vague 7, le 6 décembre 2026 (branche `agent/survival` sur `main` 1a98149, BDS 1.26.66.1), onze suites de survie
et trois de refus : 133 harnais réussis sur 139. Échecs : `culture` (stades de la poudre d'os), `retour` (mc-rs
gelé une dizaine de secondes pendant la construction du portail d'arrivée dans le Nether, journal `FREEZE` en
phase `game_tick` : le `/fill` suivant reste sans réponse), `redemarrage` (santé 16,1 contre 17,1, moment de la
régénération), `cultures-mures`, `canne-cactus` et `citrouille-pasteque` (BDS ralenti à `randomTickSpeed` 1000,
voir « Écarts de survie restants »). Après les corrections de cette vague (observateur, terre sèche sous le blé,
harnais de cultures à 300, zombie désarmé), les relances du même soir donnent 25 sur 25 pour
`survie-combat`, `survie-cultures`, `observateur` et `equipement-des-mobs`. Sur les neuf harnais de
`survie-blocs`, huit passent. `culture` échoue alors sur le nombre de paquets d’un stade.

Le 7 décembre 2026, sur `agent/survival` rebasée sur `main` `919d68f`, le correctif des ticks aléatoires
passe les 53 harnais de `survie-vie`, `survie-blocs`, `survie-cultures` et `survie-regles` contre BDS
1.26.66.1. `culture` passe dans la suite entière. Il vérifie la présence des stades 0 et 7 et de la
récolte. BDS envoie toujours les paquets de ces changements plusieurs fois.

Le 12 décembre 2026, sur `chantier/survie` (base `main` 3b35da8, BDS 1.26.70.3, mc-rs en RakNet pour le banc),
onze suites de survie et trois de refus : 139 harnais réussis sur 139. Le premier lancement donnait 99 sur 133 : les
suites où entre un joueur sans compte Xbox ne joignaient plus BDS, qui n'a plus RakNet depuis 1.26.70.3. Le banc
joint maintenant BDS en NetherNet, hors ligne, et l'étape `ping` lit la découverte LAN des deux serveurs. Restaient
cinq écarts, dont trois venus de BDS 1.26.70.3 : `porte-de-fer` (moitié haute réécrite ouverte), `squelette-tir`
(`bow.hit` typé `minecraft:arrow`) et `canne-cactus`, passé au rejeu (cactus de BDS resté sans pousse). Les deux autres,
`coups-sur-zombie` et `usure-epee`, venaient d'un coup du zombie de BDS avant sa mort (`ActorEvent` 4, plastron usé
d'un point de plus) : ce coup n'est pas revenu dans les deux lancements suivants. `redemarrage` passe dans les deux
lancements complets.

Le 6 décembre 2026, `retour` rejoué seul sur `agent/dimensions` (base `main` f064ad1, BDS 1.26.66.1)
passe, puis `survie-nether` passe en entier. `/timings` remis à zéro avant l'aller, le binaire release
présent à l'ouverture a chargé 12 chunks du Nether sur la boucle. Le chien de garde a signalé un
`FREEZE` en phase `game_tick` et le plus long appel a duré 15 618,01 ms (`players`). Un lancement
du binaire recompilé depuis f064ad1 a trouvé les chunks prêts, avec un maximum de 80,47 ms (`blocks`).
Avec le correctif, le maximum de la boucle est de 14,86 ms (`blocks`) et celui de `players` de 5,51 ms.
Zéro chunk sur la boucle et zéro `FREEZE` sur l'aller et le retour des deux relances corrigées.

Lancement du 12 décembre 2026 :

| Suite | Réussis | Échecs |
|---|---|---|
| `survie-outils` | 10 / 10 | |
| `survie-vie` | 8 / 8 | |
| `survie-blocs` | 9 / 9 | |
| `survie-combat` | 8 / 8 | |
| `survie-nether` | 4 / 4 | |
| `survie-sauvegarde` | 6 / 6 | |
| `survie-deux-joueurs` | 6 / 6 | |
| `survie-liquides` | 12 / 12 | |
| `survie-redstone` | 34 / 34 | |
| `survie-cultures` | 13 / 13 | |
| `survie-regles` | 23 / 23 | |
| refus (trois suites) | 6 / 6 | |

Le 13 décembre 2026, `survie-regles` relancée seule avec dix harnais de plus (projectiles, décroissance des
explosions, ancre et lit, armure) : 31 harnais réussis sur 33. Les deux échecs, `armure-visible` et
`armure-invisible`, sont l'écart connu de l'envoi de l'armure (un paquet par tick chez mc-rs, un par pièce chez BDS).

La régénération calée sur la règle de Java a fait passer `zombie-attaque`, `avant-depart`, `reconnexion` et
`redemarrage`, qui échouaient d'un point de santé selon le lancement. En redstone passent de bout en bout contre
BDS, au tick près ou à la tolérance dite : fil et puissance, répéteurs, torche, comparateur, boutons, plaques,
pistons et piston collant (poussée, limite de 12, obsidienne), observateur, dropper, entonnoirs, trappe et porte
de fer, rails propulsés, rail détecteur, distributeur (sons et `LevelEvent` compris) ; en cultures : rythme de
pousse du blé, cultures mûres, canne, cactus et bambou, citrouille et pastèque, arbre, poudre d'os, terre
labourée qui sèche, feu, glace et neige, rythme des ticks aléatoires.

### Blocs de commande et commandes du serveur

La [suite command-blocks](inventaire/banc-command-blocks.md) envoie `CommandBlockUpdate` en créatif
avec les droits d’opérateur. Un bloc de redstone déclenche un bloc à impulsion suivi de deux blocs en chaîne.
Chaque commande pose un bloc d’or à une position distincte. Le banc compare les trois positions et les
messages reçus. Il mesure les limites zéro et un, la désactivation des blocs et celle des messages.

La portée reste partielle. Le serveur exécute les commandes directes autorisées dans les chunks chargés
du monde normal à quatre chunks ou moins d’un joueur. Les wagonnets, les chaînes temporisées et les
zones de ticking hors de ce périmètre restent à couvrir.

Le banc compare aussi deux placements de végétaux et les réponses de `/gametest` sans tests chargés.
Les autres végétaux et les règles de génération restent à ajouter. Les tests Rust couvrent la pose de
ruines et le refus des chunks déchargés. Les captures de `/script` mesurent les événements natifs.
Le moteur JavaScript et le mode Éditeur manquent encore. La liste de l’éditeur reste donc en mémoire
sans contrôler de connexion. La gestion de la clé NetherNet se limite à la console locale. Le seuil
de déconnexion après rechargement de `packetlimitconfig.json` reste à mesurer contre BDS.

## Champs ignorés par le banc

Le 19 décembre 2026, 527 comparaisons retiraient un champ (`ignore`). Le vrai client 1.26.70 restait en survie après
`/gamemode creative` et le banc ne le voyait pas, parce que les cinq harnais `gamemode-*` ignoraient `Tick`. Chaque
exclusion est revue et classée : légitime (la valeur dépend de la partie et le banc ne peut pas la rapprocher),
à rapprocher (la valeur suit une règle que le banc sait maintenant appliquer) ou défaut (mc-rs envoie autre chose
que BDS, corrigé). Les nombres sont ceux des comparaisons.

| Champ | Paquet | Comparaisons | Classement | Ce qui a été fait |
|---|---|---|---|---|
| `Tick` | UpdatePlayerGameType | 5 | défaut | `/gamemode` mettait le compteur du serveur, 234 ticks au-delà de l'entrée du bot ; il met le tick d'entrée de la cible. Comparé par `input_tick` |
| `Tick` | SetActorData, UpdateAttributes, SetActorMotion | 1, 1, 4 | défaut | mc-rs mettait 0 ; BDS met le tick d'entrée dans ceux qui parlent du joueur et lui sont envoyés (4 909, 3 751 et 29 paquets relevés), 0 avant la première entrée et pour toute autre entité. Le tick est posé là où un paquet est encodé pour un joueur (`connection/input_tick.rs`). Comparé par `input_tick` |
| `Tick` | MobEffect | 2 | défaut | mc-rs mettait 0 ; BDS met le tick d'entrée pour les cinq effets de mouvement (vitesse, lenteur, saut, lévitation, chute lente), quelle que soit leur source, et 0 pour les autres (66 paquets contre 1 100 relevés). Comparé par `input_tick` |
| `Tick` | MovePlayer | 10 | à rapprocher | comparé par `input_tick`. `mouvement/tp-un-bloc` a montré un défaut : mc-rs ne comptait pas l'entrée reçue dans le même lot qu'une commande, que BDS a lue avant de l'exécuter (correction au tick 275, MovePlayer à 274, mc-rs un tick plus tôt). Corrigé. Reste un écart d'une entrée : MovePlayer à 2 entrées derrière la dernière envoyée, contre 1 chez BDS dans quatre harnais sur cinq, d'où des échecs passagers de `mouvement/tp-retour` (2 passages sur 8 le 22/12/2026) |
| `Tick` | CorrectPlayerMovePrediction | 101 | à rapprocher | comparé par `input_tick`, égal chez les deux serveurs dans les 101 comparaisons |
| `OnGround` | CorrectPlayerMovePrediction | 11 | défaut, chantier à ouvrir | ignoré. Dans les harnais `nage/suivre-*`, BDS calcule ce champ lui-même et le change d'une passe à l'autre à entrées identiques (`suivre-coule` vrai dans une passe, faux dans une autre) ; mc-rs le tire du drapeau `VerticalCollision` que le bot lève dès que le bloc sous ses pieds n'est pas de l'air, eau et lave comprises, ce que le vrai client ne fait pas en nageant. Un bot qui ne le lève plus dans les liquides se fait corriger par BDS pendant l'étape `stay` (essayé le 19 décembre 2026 : 11 échecs sur 30 dans `nage` et `bulles`) : ces harnais sont à refaire avec lui, puis mc-rs doit tirer `OnGround` de sa propre simulation |
| `Position` | AddItemActor | 5 | défaut | un objet jeté par le joueur partait de 1,3 bloc au-dessus des pieds (PMMP) ; BDS le place à pieds + 1,245 sur le réseau dans les 241 lancers relevés, soit 1,12 avant le décalage de 0,125. Corrigé (`THROW_HEIGHT`), comparé dans `sacs` et sans la tolérance de 0,3 qui le cachait dans `objets-au-sol/jeter-objet` |
| `Velocity` | AddItemActor | 5 | défaut | mc-rs lançait à 0,3 exactement dans la direction du regard ; BDS ajoute un écart horizontal tiré au hasard, de direction quelconque et d'au plus 0,02 (maximum relevé 0,0198, quartiles 0,004, 0,009 et 0,014 sur 241 lancers), comme `Player.drop` de Java. Porté, comparé à 0,05 près dans `sacs` |
| `Position` | AddActor | 2 | légitime | `entites/*-sulfur_cube` : après le `/kill`, BDS fait apparaître le petit cube à un endroit tiré au hasard, jusqu'à quatre blocs du grand (décalages (2, −2), (−1, 4), (0, 1) et (1, −1) dans deux passes de chacun des deux harnais) ; mc-rs le pose à la place du grand. À reprendre avec les comportements propres du cube de soufre |
| `EntityMetadata.2`, `.3`, `.43`, `.75`, `.82` | AddActor | 9, 1, 1, 2, 1 | défaut | variante de l'axolotl, du lama marchand et du poisson tropical, force du lama marchand, motif et couleurs du poisson : mc-rs envoyait la valeur de l'individu relevé une fois sur BDS (`data/mob_metadata_bds.json`), BDS en tire une à chaque apparition (axolotl 1, 0, 0 puis 2, 0, 3 en trois passes). Tirés comme les définitions de bedrock-samples 1.26.70.3 (`entity_interact/spawn_rolls.rs`) : axolotl et lama de 0 à 3, force de 1 à 5 aux poids 32, 32, 32, 2, 2 (le lama ordinaire aussi), poisson tropical forme 0 ou 1, motif de 0 à 5, deux couleurs de 0 à 14. Les villageois et zombies-villageois pondus par un œuf gardaient le métier 0 et la même peau : l'œuf joue maintenant `minecraft:entity_spawned` comme `/summon` sans événement (métier, peau, petit une fois sur vingt). Toujours ignorés, la valeur étant tirée au hasard |
| `EntityMetadata.102`, `.104` | AddActor | 2, 4 | légitime | niveau maximal d'échange et peau des villageois : tirés chez les deux serveurs (le sans-métier, le simplet et le petit ont 0). L'œuf donnait 0 et une peau fixe, corrigé avec la ligne précédente |
| `EntityMetadata.2`, `.3`, `.43`, `.68`, `.102`, `.104` | AddActor | 3, 2, 4, 4, 2, 1 | à rapprocher | valeurs fixes, égales chez les deux serveurs dans trois passes : variante de la grenouille et du PNJ, peau du PNJ, couleur du lama marchand, motif et clé 68 des villageois, niveau maximal du zombie-villageois. Comparées |
| `EntityMetadata.38`, `.53`, `.54` | AddActor | 2, 2, 2 | légitime | échelle et boîte du cheval squelette, petit 9 fois sur 45 chez les deux serveurs. Ces harnais échouaient quand les deux tirages différaient (drapeau `BABY`), une passe sur trois environ, comme `monstres/lama` et `entites/*-trader_llama` une sur cinq depuis que mc-rs fait un petit lama une fois sur dix comme BDS (`llama.json`, `trader_llama.json`), ce qu'il ne faisait jamais. Les invocations du lama et du lama marchand passent maintenant `minecraft:spawn_adult` ; le cheval squelette, qui n'a pas d'événement pour l'adulte, et les œufs masquent le drapeau `BABY` (et l'œuf de lama marchand ignore aussi 38, 53 et 54) |
| `EntityMetadata` | AddItemActor | 5 | à rapprocher | `sacs` : égales chez les deux serveurs dans deux passes. Comparées |
| `StackNetworkID` | ItemStackResponse, InventorySlot, InventoryContent | 36, 29, 26 | à rapprocher | la normalisation remplace déjà tout identifiant non nul par `$stack` ; ce qui reste, la présence d'un identifiant, est égal chez les deux serveurs dans trois jeux de relevés. Comparé dans les 41 harnais concernés (`sacs`, `demandes-de-pile`, `inventaire`, `objets-au-sol`, `survie-outils`, un harnais de `survie-blocs` et de `survie-combat`) |
| `WindowID`, `Container` | InventoryContent, ContainerSetData | 28, 14 | à rapprocher | `alambic` : chaque alambic ouvert prend la fenêtre suivante (2, 3…) et le contenu arrive avec le conteneur 0, chez les deux serveurs depuis que mc-rs envoie les fenêtres sous la forme de BDS. Comparés |
| `Pixels`, `Width`, `Height`, `XOffset`, `YOffset` | ClientBoundMapItemData | 31 chacun | légitime | `cartes` : le premier paquet porte l'image entière (128 × 128, décalage 0) chez les deux serveurs. Les pixels suivent le terrain, qui diffère entre les deux mondes. Ensuite BDS envoie des rectangles partiels, ceux dont les pixels ont changé (largeur 128, 112 ou 80 dans `give-*`), alors que mc-rs renvoie toujours l'image entière. Les rectangles dépendent donc des pixels : à rapprocher quand le terrain sous la plateforme sera le même. La présence d'une image (`set`) reste comparée |
| `ExtraData` | LevelSoundEvent | 8 | défaut | `postes` : les sons d'ouverture et de fermeture du coffre, du coffre de l'Ender, de la boîte de Shulker et du tonneau portent l'état du bloc, en hachage chez BDS et en indice chez mc-rs. Le banc traduit maintenant ces huit sons en nom d'état, comme les sons de pose. Comparés, ils ont montré que mc-rs envoyait l'état du tonneau d'avant l'ouverture (`open_bit=0`), BDS celui d'après : corrigé |
| `LevelID`, `TemplateContentIdentity`, `ServerJoinInformation` | StartGame | 1 chacun | défaut | mc-rs envoyait `mcrs`, une chaîne vide et des informations absentes. BDS envoie le nom du monde, l'UUID nul et des informations présentes dont les quatre parties sont absentes. Corrigés, comparés |
| `Blocks`, `Items`, `WorldName`, `ServerID`, `WorldID`, `ScenarioID`, `OwnerID`, `WorldTemplateID`, `PropertyData`, `PlayerPropertyData`, `GameVersion`, `PlayerPosition`, `WorldSpawn` | StartGame | 1 chacun | à rapprocher | égaux chez les deux serveurs : les 125 définitions des blocs data-driven dans le même ordre, liste d'objets vide, chaînes vides, position d'arrivée et point d'apparition à la hauteur encore inconnue. Comparés |
| `Time`, `DayCycleLockTime` | StartGame | 1 chacun | défaut | mc-rs envoyait 0 pour les deux. `Time` porte maintenant l'heure de l'horloge du monde, celle de SyncWorldClocks, comme BDS (10 et 10 dans le relevé du 19 décembre). Il reste ignoré : l'heure dépend du moment de la connexion. `DayCycleLockTime` vaut 2 ou 10 selon les jeux de relevés de BDS, cycle du jour actif. Règle non trouvée, à relever |
| `EnchantmentSeed` | StartGame | 1 | défaut | mc-rs envoyait 0 et ne tirait jamais la graine d'enchantement d'un joueur (une sauvegarde à 0 devait la faire tirer, rien ne le faisait). Elle est tirée pour un joueur neuf ou une sauvegarde sans graine, comme PMMP `Human::initEntity`, et envoyée dans StartGame. Reste ignorée : tirée au hasard |
| `MultiPlayerCorrelationID` | StartGame | 1 | légitime | identifiant NetherNet de la session de BDS |
| `ServerBlockStateChecksum`, `UseBlockNetworkIDHashes` | StartGame | 1 chacun | légitime | mc-rs envoie des indices de palette séquentiels sans somme de contrôle, BDS des hachages ; le client accepte les deux formes |
| `*.*.UUID` | CraftingData | 1 | légitime | mc-rs reprend les UUID d'une capture de BDS, qui en tire de nouveaux à chaque lancement |
| `Entries.*.Skin` | PlayerList | 1 | défaut | `PrimaryUser` est faux dans les 17 relevés de BDS, vrai chez mc-rs : corrigé. Le reste est comparé, sauf `SkinID` et `FullID` (le bot en tire un à chaque connexion, 218 valeurs dans 218 jeux de relevés), `SkinGeometry` (même JSON, que BDS réécrit sans espaces) et `Trusted`. Pour celui-ci, BDS envoie `False` dans le banc courant (882 relevés), `True` dans `reglages-serveur` et rien dans `administration` ; mc-rs envoie `True`. Règle non trouvée. Envoyer `False` pourrait masquer les skins chez le vrai client, à relever avec un client connecté par Xbox |
| `EntityRuntimeID` | MobArmourEquipment | 2 | à rapprocher | `survie-regles/armure-*` : déjà normalisé en `$entity`. Comparé |
| `map_uuid` de la tuile | BlockActorData | 1 | à rapprocher | `cartes/cadre` : la carte posée dans le cadre a le même identifiant chez les deux serveurs. Comparé |
| `Duration` | MobEffect | 1 | légitime | `commandes/effect-clear` : la durée restante dépend du moment de la commande (573 chez BDS, 574 chez mc-rs). Déjà comparée à 10 ticks près dans une règle à part |
| `Attributes.*.Value`, `Attributes.*.Max` | AddActor | 4, 2 | légitime | `entites` : santé, vitesse et force de saut du cheval squelette et du lama de marchand tirées au hasard à l'apparition |
| `MapID` | ClientBoundMapItemData | 1 | légitime | `cartes/verrou` : BDS tire au hasard l'identifiant de la copie verrouillée, hors du compteur des acteurs |
| `Decorations.val.*.X`, `Decorations.val.*.Y` | ClientBoundMapItemData | 1 chacun | défaut | `cartes/agrandissement` : sur la carte d'échelle 1, BDS place le joueur à -64 (192), mc-rs à -63 (193). La formule de mc-rs vient de l'échelle 0. Noté par un `shortcut:` dans `map/mod.rs`, à relever en plusieurs points d'une carte agrandie |

Après cette revue, 223 comparaisons gardent une exclusion, chacune classée dans ce tableau.

## État

Dernier lancement complet : 6 décembre 2026, branche `agent/parity` sur `main` 665a2a8, BDS 1.26.66.1, mc-rs
en NetherNet (`bds-capture parity -mcrs-network nethernet`), une heure environ pour les vingt et une suites.
Les échecs hors écarts connus de ce lancement (`armure-brisee`, `plaque-bois`, `citrouille-pasteque`) sont
ceux que la partie de survie signale déjà comme variables d'un lancement à l'autre.

Relancées seules le 6 décembre 2026 (branche `agent/parity` sur `main` 1a98149, mc-rs en RakNet) :
`bds-capture parity -only inventaire,fleches,mobs` donne 9 harnais réussis sur 9, comme le tableau ci-dessous. Les
écarts que la feuille de route gardait sur ces suites (ouverture de l'inventaire, sons des flèches, attributs d'un
mob à son apparition) sont corrigés depuis les commits 5c45d33, 2df6d9f, 001bf04 et 098f89d.

Le tableau conserve la mesure du 6 décembre pour `connexion/startgame`. Le rejeu du 8 décembre est
consigné dans [Graine du monde dans StartGame](#graine-du-monde-dans-startgame).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**221 harnais, 195 réussis, 26 échoués.**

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

### Suite `chunks`

Contenu des chunks autour de (0, 0) : blocs, surface et biomes, graine 4817747595384169343, générateur « noise » de mc-rs. Fichier : `harnesses/02-chunks.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `surface` | génération | **échoué** | Génération : relief et végétation de mc-rs différents de BDS sur une partie des colonnes. surface [-16 -64 -16] → [31 319 31] : [1] : BDS = "-16 -15 : y = 68 minecraft:grass_block", mc-rs = "-16 -15 : y = 69 minecraft:short_grass" (1574 écarts) |
| `colonne-0-0` | génération | **échoué** | Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs) et écarts de relief. blocs [0 -64 0] → [15 319 15] : [61] : BDS = "0 -3 0 minecraft:sulfur", mc-rs = "0 -3 0 minecraft:deepslate[pillar_axis=\"y\"]" (4800 écarts) |
| `biomes` | génération | réussi |  |
| `bedrock` | génération | **échoué** | Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs). blocs [0 -64 0] → [15 -60 15] : [477] : BDS = "5 -62 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "5 -62 15 minecraft:tuff" (38 écarts) |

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
| `gamemode-creative` | commandes | **échoué** | Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client. SetPlayerGameType, UpdatePlayerGameType : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs (6 écarts) |
| `gamemode-survival` | commandes | **échoué** | Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client. SetPlayerGameType, UpdatePlayerGameType : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs (6 écarts) |
| `give` | commandes | réussi |  |
| `give-empile` | commandes | réussi |  |
| `clear` | commandes | **échoué** | Inventaire : après /clear, BDS vide la case du curseur (InventorySlot) puis renvoie tout l'inventaire, un InventoryContent par fenêtre (0, 119, 120, 124) ; mc-rs le renvoie aussi en entier, au format de PMMP (InventoryManager::syncAll : chaque fenêtre vidée puis renvoyée, curseur et grille de l'interface 124 par InventorySlot). synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début)) (8 écarts) |
| `clear-armure` | commandes | réussi |  |
| `tp` | commandes | réussi |  |
| `setblock` | commandes | réussi |  |
| `fill` | commandes | réussi |  |
| `summon` | commandes | réussi |  |
| `kill` | commandes | réussi |  |
| `effect` | commandes | réussi |  |
| `effect-clear` | commandes | réussi |  |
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
| `pose-terre` | blocs | réussi |  |
| `casse-terre-main-nue` | blocs | **échoué** | Blocs : BDS renvoie plusieurs fois l'air du bloc cassé et de ses voisins (9 UpdateBlock) ; mc-rs n'envoie que le bloc cassé, comme PMMP. UpdateBlock : (liste) : 9 élément(s) chez BDS, 1 chez mc-rs (4 écarts) |
| `casse-pierre-pioche` | blocs | réussi |  |
| `casse-pierre-main-nue` | blocs | réussi |  |
| `casse-creatif` | blocs | réussi |  |

### Suite `joueur`

Attributs, faim, dégâts, mort et réapparition du joueur en survie, sur une plateforme en y = 199. Fichier : `harnesses/06-joueur.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `attributs-au-repos` | réseau | réussi |  |
| `faim-effet` | joueur | réussi |  |
| `degats` | joueur | réussi |  |
| `mort` | joueur | réussi |  |
| `reapparition` | joueur | **échoué** | Choix assumé : mc-rs suit PMMP (Player::respawn téléporte le joueur, d'où un MovePlayer) ; BDS n'envoie pas de MovePlayer à la réapparition. MovePlayer : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (2 écarts) |

### Suite `mobs`

Apparition et déplacement des mobs : cochons invoqués dans un enclos en altitude, loin du terrain. Fichier : `harnesses/07-mobs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `apparition-cochon` | entités | réussi |  |
| `cochons-errants` | entités | réussi |  |

### Suite `postes`

Postes de travail et conteneurs ouverts par le joueur en survie, sur une plateforme de pierre en y = 199 posée avant la téléportation (BDS fait tomber le joueur, mc-rs non). Le bâton de la case 8 reste en main pour tous les clics : BDS refuse un clic dont l'objet tenu ne correspond pas à celui qu'il connaît, et aucune demande de pile ne touche cette case. Fichier : `harnesses/08-postes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `coffre-ouvre` | postes | réussi |  |
| `coffre-depose` | postes | réussi |  |
| `coffre-ferme` | postes | réussi |  |
| `crafteur-ouvre` | postes | réussi |  |
| `crafteur-case` | postes | réussi |  |
| `crafteur-ferme` | postes | réussi |  |
| `enclume-renomme` | postes | réussi |  |
| `enchantement` | postes | réussi |  |
| `meule` | postes | **échoué** | Banc : BDS refuse toutes les formes de demande essayées (statut 9, InvalidCraftResult) : identifiant 0 ou celui de la recette multiple de réparation, coût 0 à 2, avec ou sans CraftResultsDeprecated, Take ou Place, épée ou pioche enchantée par /enchant. La demande du vrai client reste à relever. ItemStackResponse : [1].Responses[0].ContainerInfo : 0 élément(s) chez BDS, 2 chez mc-rs (5 écarts) |
| `tailleur` | postes | réussi |  |
| `metier` | postes | réussi |  |
| `forge` | postes | réussi |  |
| `four` | postes | réussi |  |
| `balise` | postes | réussi |  |
| `tonneau-ouvre` | postes | réussi |  |
| `tonneau-ferme` | postes | réussi |  |
| `ender-ouvre` | postes | réussi |  |
| `ender-ferme` | postes | réussi |  |
| `shulker-ouvre` | postes | réussi |  |
| `shulker-ferme` | postes | réussi |  |

### Suite `inventaire`

Gestes dans l'inventaire et artisanat dans la grille 2 × 2, par demandes de pile (ItemStackRequest) comme le client. Fichier : `harnesses/09-inventaire.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `ouvrir-inventaire` | objets | réussi |  |
| `deplacer-pile` | objets | réussi |  |
| `partager-pile` | objets | réussi |  |
| `planches` | artisanat | réussi |  |
| `fermer-inventaire` | objets | réussi |  |

### Suite `objets-au-sol`

Objets au sol en survie, sur une plateforme de pierre en y = 199 : objet jeté, drop d'un bloc cassé, ramassage. Fichier : `harnesses/10-objets-au-sol.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `jeter-objet` | objets | réussi |  |
| `ramasser-objet-jete` | objets | réussi |  |
| `drop-du-bloc-casse` | objets | réussi |  |

### Suite `fleches`

Tir à l'arc en survie, sur une plateforme de pierre en y = 199 : flèche tirée vers le bas, sa chute et son ramassage. Fichier : `harnesses/11-fleches.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `tir-arc` | entites | réussi |  |
| `ramasser-fleche` | entites | réussi |  |

### Suite `dimensions`

Changements de dimension : passage au Nether par commande sous la pluie, mort dans le Nether et réapparition dans l'Overworld, puis portail du Nether allumé au briquet. Le joueur, protégé par Résistance et Résistance au feu, arrive sur une plateforme d'obsidienne entourée d'air posée autour de (0, 100, 0) dans le Nether ; le point d'apparition (0, 200, 0) de l'Overworld est sur une dalle de pierre. Les paquets Event des commandes (statistiques, absentes de mc-rs) ne sont pas comparés. Fichier : `harnesses/12-dimensions.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `portail-vers-le-nether` | dimensions | réussi |  |
| `pluie-puis-nether` | dimensions | réussi |  |
| `mort-dans-le-nether` | dimensions | réussi |  |

### Suite `survie-outils`

Partie de survie, premier chapitre : bûches cassées à la main, planches, établi, bâtons, pioche en bois, pierre, pioche en pierre, minerais de fer et de charbon, four, cuisson, pioche en fer. Le joueur reste en (0,5 ; 200 ; 0,5) sur une plateforme de pierre en y = 199 ; les blocs à casser sont posés au-dessus de sa tête (colonne x = 0, z = 0, y = 202 à 205) : leurs objets lui tombent dessus, dans un puits de verre (y = 202 à 206) qui les empêche de s'écarter, et sont ramassés sans qu'il bouge. Les bûches, la pierre et les minerais sont mis en place par commande, cassés à la main. Fichier : `harnesses/30-survie-outils.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `buche-main-nue` | survie | réussi |  |
| `planches` | artisanat | réussi |  |
| `etabli-et-batons` | artisanat | réussi |  |
| `pose-etabli` | survie | réussi |  |
| `pioche-en-bois` | artisanat | réussi |  |
| `pierre` | survie | réussi |  |
| `pioche-en-pierre` | artisanat | réussi |  |
| `minerais` | survie | **échoué** | Hasard : le minerai de charbon donne de 0 à 2 points d'XP, orbes et XP peuvent différer d'un lancement à l'autre. AddActor : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `four` | postes | **échoué** | Hasard : l'XP reprend celle du charbon de minerais, et la part fractionnaire de l'XP de fonte (0,7 par lingot) se tire au hasard chez les deux serveurs. attributs : [0].Value : BDS = 0.5714285969734192, mc-rs = 0.2857142984867096 |
| `pioche-en-fer` | artisanat | réussi |  |

### Suite `survie-vie`

Partie de survie, deuxième chapitre : faim et repas, chute, régénération, noyade, lave, feu, mort, objets lâchés et ramassés, XP. Le point d'apparition (0, 200, 0) est une case entourée de verre, pour que les objets lâchés à la mort restent à portée de la réapparition ; colonne d'eau en (4, 200, 4), lave en (-4, 200, -4) et feu en (-4, 200, 4), chacun dans sa cage de verre. Chaque harnais qui blesse commence par Soin instantané. Fichier : `harnesses/31-survie-vie.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `faim-et-repas` | joueur | réussi |  |
| `potion-et-lait` | joueur | réussi |  |
| `chute` | joueur | réussi |  |
| `regeneration` | joueur | réussi |  |
| `noyade` | joueur | réussi |  |
| `lave` | joueur | réussi |  |
| `feu` | joueur | réussi |  |
| `mort-et-objets` | joueur | réussi |  |

### Suite `survie-blocs`

Partie de survie, troisième chapitre : coffre, porte, torche, lit (nuit sautée, point de réapparition), seaux d'eau et de lave, culture du blé, pêche. Plateforme de pierre en y = 198 et 199, inventaire gardé à la mort (la mort et les objets lâchés sont dans `survie-vie`) ; sources d'eau en (-4, 199, -4) et (4, 199, 0), source de lave en (-4, 199, 4), terre à labourer en (2, 199, 0) et (3, 199, 0). Fichier : `harnesses/32-survie-blocs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `coffre` | survie | réussi |  |
| `porte` | survie | réussi |  |
| `torche` | survie | réussi |  |
| `lit-et-nuit` | survie | **échoué** | Drapeau MOVING (34) : BDS le met et l'ôte sans cesse après le réveil, en corrigeant la position du bot, qui ne retombe pas des 0,1 bloc où le pose le réveil ; mc-rs ne gère pas ce drapeau. SetActorData : [0].EntityMetadata.0 : BDS = 844476470263808, mc-rs = 844459290394624 |
| `reapparition-au-lit` | survie | **échoué** | Position de la mort : chez BDS, le joueur posé à 0,1 bloc du sol au réveil retombe (corrections de mouvement du serveur) ; mc-rs ne simule pas le mouvement du joueur et le laisse à 0,1 bloc. Respawn : [0].Position[1] : BDS = 201.62001037597656, mc-rs = 201.72000122070312 |
| `seau-d-eau` | survie | réussi |  |
| `seau-de-lave` | survie | réussi |  |
| `culture` | survie | **échoué** | Hasard : la poudre d'os fait pousser le blé de 2 à 5 stades, les stades intermédiaires diffèrent d'un lancement à l'autre. UpdateBlock : 6 valeur(s) chez BDS, 5 chez mc-rs (4 écarts) |
| `peche` | survie | réussi |  |

### Suite `survie-combat`

Partie de survie, quatrième chapitre : armure de fer enfilée, épée de fer, zombie puis squelette invoqués à quelques blocs du joueur, sur une plateforme bordée de verre (chez BDS, les flèches du squelette poussaient le joueur dans le vide). Dégâts infligés et reçus, recul, mort du mob, objets et XP lâchés. L'IA des mobs (agent mobs) décide de leurs déplacements : seuls les effets des coups sont comparés. Fichier : `harnesses/33-survie-combat.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `armure` | combat | réussi |  |
| `coups-sur-zombie` | combat | **échoué** | Mobs (chantier mobs) : des deux côtés, le zombie meurt au troisième coup d'épée (armure naturelle de 2, feu du soleil dès l'apparition) ; l'ordre des ActorEvent dépend du moment des coups du bot par rapport au feu, et le bot de mc-rs reçoit les paquets du premier zombie environ 300 ms en retard, derrière des LevelChunk. Le zombie en feu met parfois le joueur en feu chez BDS, pas chez mc-rs. mc-rs : attaque : aucune entité minecraft:zombie connue (13 écarts) |
| `zombie-attaque` | combat | réussi |  |
| `squelette` | combat | **échoué** | Mobs (chantier mobs) : chez BDS, les coups d'épée du bot ne touchent pas le squelette, qui survit et tire ; chez mc-rs ils le tuent. Les deux squelettes marchent vers le joueur puis tirent environ 3 s après leur apparition. ActorEvent : (liste) : 9 élément(s) chez BDS, 7 chez mc-rs (8 écarts) |
| `usure-epee` | combat | **échoué** | Suite des harnais de combat : chez BDS l'épée ne touche pas le squelette (harnais squelette), d'où une usure plus faible ; plastron et chair putréfiée varient avec le hasard des coups et du butin. inventaire : (liste) : 2 élément(s) chez BDS, 3 chez mc-rs (4 écarts) |
| `armure-brisee` | combat | **échoué** | LevelSoundEvent : 3 valeur(s) chez BDS, 2 chez mc-rs (2 écarts) |
| `armure-pose` | combat | réussi |  |
| `squelette-tir` | combat | réussi |  |

### Suite `survie-nether`

Partie de survie, cinquième chapitre : portail du Nether en obsidienne (cadre de 4 × 5 dans le plan z = 2, base posée à la main, le reste par /fill), allumé au briquet, traversé dans les deux sens. Le relief du Nether diffère entre les serveurs : seuls les changements de dimension et l'état du joueur sont comparés. Fichier : `harnesses/34-survie-nether.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `cadre` | dimensions | réussi |  |
| `allumage` | dimensions | réussi |  |
| `vers-le-nether` | dimensions | réussi |  |
| `retour` | dimensions | **échoué** | Monde du Nether différent entre BDS et mc-rs autour du portail d'arrivée : chez BDS, le joueur sorti du portail étouffe dans un bloc (cause 4), brûle (causes 6 et 7) et perd des points. Certains lancements, BDS le repousse hors du bloc et le /tp de retour le pose à côté du portail, sans ChangeDimension. ChangeDimension : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs (3 écarts) |

### Suite `survie-sauvegarde`

Partie de survie, sixième chapitre : état du joueur et du monde conservé à la déconnexion puis à l'arrêt du serveur. Avant de partir, le joueur a un inventaire et une armure, 7 points de dégâts, de la faim, 5 niveaux d'XP, l'effet Vitesse, un point de réapparition en (3, 200, 3), un coffre rempli et un bloc posé. Fichier : `harnesses/35-survie-sauvegarde.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `avant-depart` | sauvegarde | réussi |  |
| `reconnexion` | sauvegarde | réussi |  |
| `coffre-apres-reconnexion` | sauvegarde | réussi |  |
| `redemarrage` | sauvegarde | réussi |  |
| `coffre-apres-redemarrage` | sauvegarde | réussi |  |
| `point-de-reapparition` | sauvegarde | réussi |  |

### Suite `survie-deux-joueurs`

Partie de survie, septième chapitre : un second joueur (« Survivant2 », hors ligne) rejoint la partie. Les deux joueurs se voient, discutent, se frappent et échangent un objet lâché. BDS passe par RakNet, seul transport où il accepte un joueur sans compte Xbox ; seuls les paquets reçus par le premier joueur sont comparés. La régénération naturelle est coupée : elle rend un point toutes les 4 s, à un moment différent sur chaque serveur, et faussait la santé relevée 1 s après le coup de poing. Fichier : `harnesses/36-survie-deux-joueurs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `arrivee` | joueurs | **échoué** | Choix assumé, comme à la connexion : mode de jeu du joueur donné en clair comme PMMP (BDS envoie 5, « celui du monde »). AddPlayer : [0].GameType : BDS = 5, mc-rs = 0 |
| `chat` | joueurs | réussi |  |
| `deplacement` | joueurs | réussi |  |
| `coup-d-epee` | joueurs | réussi |  |
| `coup-de-poing` | joueurs | réussi |  |
| `echange` | joueurs | réussi |  |

### Suite `survie-liquides`

Partie de survie, liquides : eau et lave versées au seau, écoulement (forme et vitesse, à une seconde puis après stabilisation), eau reprise, source infinie, obsidienne, galet et pierre. Plateforme de pierre de y = 196 à 199 sur 33 × 33 blocs, rigoles creusées dans le sol en z = 8 et z = 12. Fichier : `harnesses/37-survie-liquides.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `eau-versee` | liquides | réussi |  |
| `eau-etalee` | liquides | réussi |  |
| `eau-reprise` | liquides | réussi |  |
| `eau-sechee` | liquides | réussi |  |
| `lave-versee` | liquides | réussi |  |
| `lave-etalee` | liquides | réussi |  |
| `eau-infinie` | liquides | réussi |  |
| `obsidienne` | liquides | réussi |  |
| `galet` | liquides | réussi |  |
| `pierre` | liquides | réussi |  |
| `dalle-noyee` | liquides | réussi |  |
| `dalle-videe` | liquides | réussi |  |

### Suite `survie-redstone`

Redstone mesurée contre BDS : chaque rangée de la plateforme (z pair de 2 à 50) porte un montage posé par /setblock dans la mise en place, déclenché par un levier, un bouton, une plaque, un bloc posé. Les changements de blocs sont comparés avec leur tick depuis le premier ; hors du harnais fil, la région commence après le levier, dont le délai jusqu'au circuit varie de 1 à 3 ticks chez BDS. Fichier : `harnesses/38-survie-redstone.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `fil` | redstone | réussi |  |
| `fil-eteint` | redstone | réussi |  |
| `repeteurs` | redstone | réussi |  |
| `repeteurs-eteints` | redstone | réussi |  |
| `torche` | redstone | réussi |  |
| `torche-rallumee` | redstone | réussi |  |
| `comparateur` | redstone | réussi |  |
| `comparateur-eteint` | redstone | réussi |  |
| `bouton-pierre` | redstone | réussi |  |
| `bouton-bois` | redstone | réussi |  |
| `plaque` | redstone | réussi |  |
| `plaque-bois` | redstone | **échoué** | changements [1 199 40] → [6 202 40] : [2].Tick : BDS = 12, mc-rs = 3 (4 écarts) |
| `piston` | redstone | réussi |  |
| `piston-retour` | redstone | réussi |  |
| `piston-collant` | redstone | réussi |  |
| `piston-collant-retour` | redstone | réussi |  |
| `piston-douze` | redstone | réussi |  |
| `piston-treize` | redstone | réussi |  |
| `piston-obsidienne` | redstone | réussi |  |
| `observateur` | redstone | réussi |  |
| `dropper` | redstone | réussi |  |
| `entonnoirs` | redstone | réussi |  |
| `entonnoir-seul` | redstone | réussi |  |
| `trappe` | redstone | réussi |  |
| `trappe-fermee` | redstone | réussi |  |
| `rails-propulses` | redstone | réussi |  |
| `rails-propulses-eteints` | redstone | réussi |  |
| `rail-detecteur` | redstone | réussi |  |
| `porte-de-fer` | redstone | réussi |  |
| `porte-de-fer-fermee` | redstone | réussi |  |
| `distributeur` | redstone | réussi |  |
| `distributeur-galet` | redstone | réussi |  |
| `trappe-bois` | blocs | réussi |  |
| `portillon` | blocs | réussi |  |

### Suite `survie-cultures`

Cultures et ticks aléatoires sur une plateforme de pierre en altitude. randomTickSpeed reste à 0 hors des harnais qui le montent ; les règles soumises au hasard sont comparées par recensement (nombre de blocs de chaque état), les états d'arrivée bloc par bloc. Fichier : `harnesses/39-survie-cultures.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `rythme-ble` | cultures | réussi |  |
| `cultures-mures` | cultures | réussi |  |
| `canne-cactus` | cultures | réussi |  |
| `citrouille-pasteque` | cultures | **échoué** | blocs [0 200 15] → [2 200 20] : [10] : BDS = "1 200 19 minecraft:melon_stem[facing_direction=0,growth=4]", mc-rs = "1 200 19 minecraft:melon_stem[facing_direction=5,growth=7]" (2 écarts) |
| `arbre` | cultures | réussi |  |
| `poudre-d-os` | cultures | réussi |  |
| `terre-sechee` | cultures | réussi |  |
| `feu-pose` | feu | réussi |  |
| `feu-ticks` | feu | réussi |  |
| `feu-briquet` | feu | réussi |  |
| `feu-vitesse-1` | feu | réussi |  |
| `rythme-glace` | cultures | réussi |  |
| `glace-neige` | cultures | réussi |  |

### Suite `survie-regles`

Règles de jeu mesurées contre BDS : chaque harnais change une règle depuis la console, joue l'action qu'elle gouverne et remet la valeur par défaut. Fichier : `harnesses/40-survie-regles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `regles-du-client` | regles | réussi |  |
| `gamerule-joueur` | regles | réussi |  |
| `commandes-muettes` | regles | réussi |  |
| `jour-fige` | regles | réussi |  |
| `sans-apparition` | regles | réussi |  |
| `sans-chute` | regles | réussi |  |
| `sans-regeneration` | regles | réussi |  |
| `sans-feu` | regles | réussi |  |
| `sans-noyade` | regles | réussi |  |
| `gel` | regles | réussi |  |
| `sans-gel` | regles | réussi |  |
| `garde-inventaire` | regles | réussi |  |
| `sans-message-de-mort` | regles | réussi |  |
| `reapparition-immediate` | regles | réussi |  |
| `rayon-zero` | regles | réussi |  |
| `rayon-deux` | regles | réussi |  |
| `sans-drops-de-blocs` | regles | réussi |  |
| `sans-butin` | regles | réussi |  |
| `kill-wagonnet` | regles | réussi |  |
| `tnt-inerte` | regles | réussi |  |
| `feu-sans-tick` | regles | réussi |  |
| `creeper-sans-degats` | regles | réussi |  |
| `sans-pvp` | regles | réussi |  |
| `projectiles-cassent` | regles | réussi |  |
| `projectiles-sans-casse` | regles | réussi |  |
| `tnt-sans-decroissance` | regles | réussi |  |
| `tnt-decroissance` | regles | réussi |  |
| `creeper-decroissance` | regles | réussi |  |
| `ancre-explose` | regles | réussi |  |
| `ancre-inerte` | regles | réussi |  |
| `lit-nether` | regles | réussi |  |
| `armure-visible` | regles | réussi |  |
| `armure-invisible` | regles | réussi |  |
| `distributeur-projectiles` | regles | réussi |  |
| `ancre-nether` | regles | réussi |  |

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

#### `chunks/surface`

Premier bloc non vide de chaque colonne des chunks -1 à 1 (48 × 48 colonnes, de y = 319 à -64).

Écart connu : Génération : relief et végétation de mc-rs différents de BDS sur une partie des colonnes.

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
blocs [0 -64 0] → [15 319 15] : [61] : BDS = "0 -3 0 minecraft:sulfur", mc-rs = "0 -3 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [62] : BDS = "0 -2 0 minecraft:sulfur", mc-rs = "0 -2 0 minecraft:deepslate_iron_ore"
blocs [0 -64 0] → [15 319 15] : [63] : BDS = "0 -1 0 minecraft:sulfur", mc-rs = "0 -1 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [64] : BDS = "0 0 0 minecraft:sulfur", mc-rs = "0 0 0 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [65] : BDS = "0 1 0 minecraft:sulfur", mc-rs = "0 1 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [66] : BDS = "0 2 0 minecraft:sulfur", mc-rs = "0 2 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [67] : BDS = "0 3 0 minecraft:sulfur", mc-rs = "0 3 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [68] : BDS = "0 4 0 minecraft:sulfur", mc-rs = "0 4 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [69] : BDS = "0 5 0 minecraft:cinnabar", mc-rs = "0 5 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [70] : BDS = "0 6 0 minecraft:cinnabar", mc-rs = "0 6 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [71] : BDS = "0 7 0 minecraft:cinnabar", mc-rs = "0 7 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [72] : BDS = "0 8 0 minecraft:cinnabar", mc-rs = "0 8 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [73] : BDS = "0 9 0 minecraft:cinnabar", mc-rs = "0 9 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [74] : BDS = "0 10 0 minecraft:cinnabar", mc-rs = "0 10 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [75] : BDS = "0 11 0 minecraft:cinnabar", mc-rs = "0 11 0 minecraft:granite"
blocs [0 -64 0] → [15 319 15] : [104] : BDS = "0 40 0 minecraft:dirt", mc-rs = "0 40 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [105] : BDS = "0 41 0 minecraft:dirt", mc-rs = "0 41 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [129] : BDS = "0 65 0 minecraft:dirt", mc-rs = "0 65 0 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [133] : BDS = "0 69 0 minecraft:air", mc-rs = "0 69 0 minecraft:short_grass"
blocs [0 -64 0] → [15 319 15] : [445] : BDS = "0 -3 1 minecraft:sulfur", mc-rs = "0 -3 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [446] : BDS = "0 -2 1 minecraft:sulfur", mc-rs = "0 -2 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [447] : BDS = "0 -1 1 minecraft:sulfur", mc-rs = "0 -1 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [448] : BDS = "0 0 1 minecraft:sulfur", mc-rs = "0 0 1 minecraft:deepslate[pillar_axis=\"y\"]"
blocs [0 -64 0] → [15 319 15] : [449] : BDS = "0 1 1 minecraft:sulfur", mc-rs = "0 1 1 minecraft:stone"
blocs [0 -64 0] → [15 319 15] : [450] : BDS = "0 2 1 minecraft:sulfur", mc-rs = "0 2 1 minecraft:stone"
… 4775 écart(s) de plus
```

#### `chunks/bedrock`

Couche de bedrock du chunk (0, 0), de y = -64 à -60.

Écart connu : Génération : couche de bedrock du fond absente (deepslate en y = -63 chez mc-rs).

```text
blocs [0 -64 0] → [15 -60 15] : [477] : BDS = "5 -62 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "5 -62 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [478] : BDS = "5 -61 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "5 -61 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [547] : BDS = "6 -62 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -62 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [548] : BDS = "6 -61 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -61 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [549] : BDS = "6 -60 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -60 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [557] : BDS = "6 -62 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -62 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [558] : BDS = "6 -61 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -61 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [559] : BDS = "6 -60 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "6 -60 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [623] : BDS = "7 -61 12 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -61 12 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [624] : BDS = "7 -60 12 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -60 12 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [627] : BDS = "7 -62 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -62 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [628] : BDS = "7 -61 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -61 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [629] : BDS = "7 -60 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -60 13 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [633] : BDS = "7 -61 14 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -61 14 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [634] : BDS = "7 -60 14 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -60 14 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [638] : BDS = "7 -61 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -61 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [639] : BDS = "7 -60 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "7 -60 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [703] : BDS = "8 -61 12 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "8 -61 12 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [704] : BDS = "8 -60 12 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "8 -60 12 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [714] : BDS = "8 -60 14 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "8 -60 14 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [719] : BDS = "8 -60 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "8 -60 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [794] : BDS = "9 -60 14 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "9 -60 14 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [798] : BDS = "9 -61 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "9 -61 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [799] : BDS = "9 -60 15 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "9 -60 15 minecraft:tuff"
blocs [0 -64 0] → [15 -60 15] : [869] : BDS = "10 -60 13 minecraft:deepslate[pillar_axis=\"y\"]", mc-rs = "10 -60 13 minecraft:tuff"
… 13 écart(s) de plus
```

#### `commandes/gamemode-creative`

Écart connu : Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client.

```text
SetPlayerGameType, UpdatePlayerGameType : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs
SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":1}
SetPlayerGameType, UpdatePlayerGameType : [0].UpdatePlayerGameType : absent chez mc-rs, BDS = {"GameType":1,"PlayerUniqueID":"$self","Tick":323}
SetPlayerGameType, UpdatePlayerGameType : [1] : seulement chez mc-rs : {"UpdatePlayerGameType":{"GameType":1,"PlayerUniqueID":"$self","Tick":1674}}
UpdateAbilities : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
UpdateAbilities : [0] : seulement chez mc-rs : {"AbilityData":{"CommandPermissions":1,"EntityUniqueID":"$self","Layers":[{"Abilities":1048575,"FlySpeed":0.05000000074505806,"Type":1,"Values":28159,"VerticalFlySpeed":1,"WalkSpeed":0.100000001490116… (228 car.)
```

#### `commandes/gamemode-survival`

Écart connu : Choix assumé : mc-rs suit PMMP (SetPlayerGameType, UpdateAbilities, UpdateAdventureSettings) ; BDS n'envoie qu'UpdatePlayerGameType et laisse le client recalculer ses capacités. À changer seulement après un essai avec le vrai client.

```text
SetPlayerGameType, UpdatePlayerGameType : (liste) : 1 élément(s) chez BDS, 2 chez mc-rs
SetPlayerGameType, UpdatePlayerGameType : [0].SetPlayerGameType : absent chez BDS, mc-rs = {"GameType":0}
SetPlayerGameType, UpdatePlayerGameType : [0].UpdatePlayerGameType : absent chez mc-rs, BDS = {"GameType":0,"PlayerUniqueID":"$self","Tick":350}
SetPlayerGameType, UpdatePlayerGameType : [1] : seulement chez mc-rs : {"UpdatePlayerGameType":{"GameType":0,"PlayerUniqueID":"$self","Tick":1701}}
UpdateAbilities : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
UpdateAbilities : [0] : seulement chez mc-rs : {"AbilityData":{"CommandPermissions":1,"EntityUniqueID":"$self","Layers":[{"Abilities":1048575,"FlySpeed":0.05000000074505806,"Type":1,"Values":255,"VerticalFlySpeed":1,"WalkSpeed":0.10000000149011612… (226 car.)
```

#### `commandes/clear`

Écart connu : Inventaire : après /clear, BDS vide la case du curseur (InventorySlot) puis renvoie tout l'inventaire, un InventoryContent par fenêtre (0, 119, 120, 124) ; mc-rs le renvoie aussi en entier, au format de PMMP (InventoryManager::syncAll : chaque fenêtre vidée puis renvoyée, curseur et grille de l'interface 124 par InventorySlot).

```text
synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début))
synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début))
synchronisation de l'inventaire : absent de mc-rs : InventorySlot (après (début))
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
```

#### `blocs/casse-terre-main-nue`

La terre posée est cassée à la main (0,75 s), l'item tombe et est ramassé : le joueur passe sur le bloc cassé, où l'objet est à sa portée quel que soit son point de chute, puis revient.

Écart connu : Blocs : BDS renvoie plusieurs fois l'air du bloc cassé et de ses voisins (9 UpdateBlock) ; mc-rs n'envoie que le bloc cassé, comme PMMP.

```text
UpdateBlock : (liste) : 9 élément(s) chez BDS, 1 chez mc-rs
UpdateBlock : [1] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
UpdateBlock : [2] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
UpdateBlock : [3] : seulement chez BDS : {"Flags":3,"Layer":0,"NewBlockRuntimeID":"minecraft:air","Position":[2,200,0]}
```

#### `joueur/reapparition`

Le client demande à réapparaître : position, santé et attributs remis à neuf.

Écart connu : Choix assumé : mc-rs suit PMMP (Player::respawn téléporte le joueur, d'où un MovePlayer) ; BDS n'envoie pas de MovePlayer à la réapparition.

```text
MovePlayer : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
MovePlayer : [0] : seulement chez mc-rs : {"EntityRuntimeID":"$self","HeadYaw":0,"Mode":2,"OnGround":true,"Pitch":0,"Position":[0.5,201.6199951171875,0.5],"RiddenEntityRuntimeID":0,"TeleportData":{"set":true,"val":{"TeleportCause":0,"Teleport… (230 car.)
```

#### `postes/meule`

La pioche enchantée passe à la meule : enchantements retirés et orbes d'expérience.

Écart connu : Banc : BDS refuse toutes les formes de demande essayées (statut 9, InvalidCraftResult) : identifiant 0 ou celui de la recette multiple de réparation, coût 0 à 2, avec ou sans CraftResultsDeprecated, Take ou Place, épée ou pioche enchantée par /enchant. La demande du vrai client reste à relever.

```text
ItemStackResponse : [1].Responses[0].ContainerInfo : 0 élément(s) chez BDS, 2 chez mc-rs
ItemStackResponse : [1].Responses[0].ContainerInfo[0] : seulement chez mc-rs : {"Container":{"ContainerID":50,"DynamicContainerID":{"set":false,"val":0}},"SlotInfo":[{"Count":0,"CustomName":"","DurabilityCorrection":0,"FilteredCustomName":{"set":false,"val":""},"HotbarSlot":16,"… (230 car.)
ItemStackResponse : [1].Responses[0].ContainerInfo[1] : seulement chez mc-rs : {"Container":{"ContainerID":28,"DynamicContainerID":{"set":false,"val":0}},"SlotInfo":[{"Count":1,"CustomName":"","DurabilityCorrection":0,"FilteredCustomName":{"set":false,"val":""},"HotbarSlot":2,"S… (235 car.)
ItemStackResponse : [1].Responses[0].Status : BDS = 9, mc-rs = 0
AddActor : [0] : BDS = "0 paquet(s)", mc-rs = "1 paquet(s)"
```

#### `survie-outils/minerais`

Trois minerais de fer et un de charbon minés à la pioche en pierre : fer brut et charbon ramassés, XP du charbon.

Écart connu : Hasard : le minerai de charbon donne de 0 à 2 points d'XP, orbes et XP peuvent différer d'un lancement à l'autre.

```text
AddActor : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
AddActor : [0] : seulement chez BDS : {"EntityType":"minecraft:xp_orb"}
AddActor : [1] : seulement chez BDS : {"EntityType":"minecraft:xp_orb"}
attributs : [0].Value : BDS = 0.2857142984867096, mc-rs = 0
```

#### `survie-outils/four`

Four fabriqué à l'établi (8 pierres taillées données par /give), posé en (1, 200, 0), fer brut et charbon dedans, trois lingots repris après cuisson.

Écart connu : Hasard : l'XP reprend celle du charbon de minerais, et la part fractionnaire de l'XP de fonte (0,7 par lingot) se tire au hasard chez les deux serveurs.

```text
attributs : [0].Value : BDS = 0.5714285969734192, mc-rs = 0.2857142984867096
```

#### `survie-blocs/lit-et-nuit`

Lit posé en (-2, 200, 2), nuit (/time set 13000, cycle du jour actif), joueur placé à côté du lit, en (-1, 200, 3), puis couché : nuit sautée, point de réapparition au lit.

Écart connu : Drapeau MOVING (34) : BDS le met et l'ôte sans cesse après le réveil, en corrigeant la position du bot, qui ne retombe pas des 0,1 bloc où le pose le réveil ; mc-rs ne gère pas ce drapeau.

```text
SetActorData : [0].EntityMetadata.0 : BDS = 844476470263808, mc-rs = 844459290394624
```

#### `survie-blocs/reapparition-au-lit`

Mort puis réapparition : le joueur revient à côté du lit.

Écart connu : Position de la mort : chez BDS, le joueur posé à 0,1 bloc du sol au réveil retombe (corrections de mouvement du serveur) ; mc-rs ne simule pas le mouvement du joueur et le laisse à 0,1 bloc.

```text
Respawn : [0].Position[1] : BDS = 201.62001037597656, mc-rs = 201.72000122070312
```

#### `survie-blocs/culture`

Terre labourée à la houe en (2, 199, 0), graines semées, poudre d'os donnée par /give, quatre doses de poudre d'os (blé mûr), récolte à la main.

Écart connu : Hasard : la poudre d'os fait pousser le blé de 2 à 5 stades, les stades intermédiaires diffèrent d'un lancement à l'autre.

```text
UpdateBlock : 6 valeur(s) chez BDS, 5 chez mc-rs
UpdateBlock : seulement chez BDS : {"NewBlockRuntimeID":"minecraft:wheat[growth=2]"}
UpdateBlock : seulement chez BDS : {"NewBlockRuntimeID":"minecraft:wheat[growth=6]"}
UpdateBlock : seulement chez mc-rs : {"NewBlockRuntimeID":"minecraft:wheat[growth=5]"}
```

#### `survie-combat/coups-sur-zombie`

Zombie invoqué en (3,5 ; 200 ; 0,5), frappé six fois à l'épée de fer (7 points par coup, 20 PV, armure naturelle de 2) : dégâts, recul, mort, objets et XP lâchés.

Écart connu : Mobs (chantier mobs) : des deux côtés, le zombie meurt au troisième coup d'épée (armure naturelle de 2, feu du soleil dès l'apparition) ; l'ordre des ActorEvent dépend du moment des coups du bot par rapport au feu, et le bot de mc-rs reçoit les paquets du premier zombie environ 300 ms en retard, derrière des LevelChunk. Le zombie en feu met parfois le joueur en feu chez BDS, pas chez mc-rs.

```text
mc-rs : attaque : aucune entité minecraft:zombie connue
mc-rs : attaque : aucune entité minecraft:zombie connue
ActorEvent : (liste) : 7 élément(s) chez BDS, 9 chez mc-rs
ActorEvent : [2].EventType : BDS = 2, mc-rs = 4
ActorEvent : [5].EventType : BDS = 2, mc-rs = 4
ActorEvent : [6].EventType : BDS = 3, mc-rs = 2
ActorEvent : [7] : seulement chez mc-rs : {"EventType":2}
ActorEvent : [8] : seulement chez mc-rs : {"EventType":3}
AddItemActor : 0 valeur(s) chez BDS, 1 chez mc-rs
AddItemActor : seulement chez mc-rs : {"Item":{"Stack":{}}}
inventaire : (liste) : 2 élément(s) chez BDS, 3 chez mc-rs
inventaire : [1] : BDS = "fenêtre 120, slot 1 : minecraft:iron_chestplate x1 (nbt map[Damage:0])", mc-rs = "fenêtre 0, slot 1 : minecraft:rotten_flesh x1"
inventaire : [2] : seulement chez mc-rs : "fenêtre 120, slot 1 : minecraft:iron_chestplate x1 (nbt map[Damage:2])"
```

#### `survie-combat/squelette`

Squelette invoqué en (4,5 ; 200 ; 0,5), frappé quatre fois à l'épée : mort, os et flèches lâchés, XP.

Écart connu : Mobs (chantier mobs) : chez BDS, les coups d'épée du bot ne touchent pas le squelette, qui survit et tire ; chez mc-rs ils le tuent. Les deux squelettes marchent vers le joueur puis tirent environ 3 s après leur apparition.

```text
ActorEvent : (liste) : 9 élément(s) chez BDS, 7 chez mc-rs
ActorEvent : [6].EventType : BDS = 2, mc-rs = 3
ActorEvent : [7] : seulement chez BDS : {"EventType":2}
ActorEvent : [8] : seulement chez BDS : {"EventType":2}
AddItemActor : 0 valeur(s) chez BDS, 1 chez mc-rs
AddItemActor : seulement chez mc-rs : {"Item":{"Stack":{}}}
AddActor : 2 valeur(s) chez BDS, 3 chez mc-rs
AddActor : seulement chez mc-rs : {"EntityType":"minecraft:xp_orb"}
```

#### `survie-combat/usure-epee`

Épée et plastron après les combats : usure (Damage) de chacun.

Écart connu : Suite des harnais de combat : chez BDS l'épée ne touche pas le squelette (harnais squelette), d'où une usure plus faible ; plastron et chair putréfiée varient avec le hasard des coups et du butin.

```text
inventaire : (liste) : 2 élément(s) chez BDS, 3 chez mc-rs
inventaire : [0] : BDS = "fenêtre 0, slot 0 : minecraft:iron_sword x1 (nbt map[Damage:3])", mc-rs = "fenêtre 0, slot 0 : minecraft:iron_sword x1 (nbt map[Damage:6])"
inventaire : [1] : BDS = "fenêtre 120, slot 1 : minecraft:iron_chestplate x1 (nbt map[Damage:5])", mc-rs = "fenêtre 0, slot 1 : minecraft:rotten_flesh x2"
inventaire : [2] : seulement chez mc-rs : "fenêtre 120, slot 1 : minecraft:iron_chestplate x1 (nbt map[Damage:6])"
```

#### `survie-combat/armure-brisee`

Casque de fer posé par /replaceitem avec Damage 164, puis deux /damage 4 entity_attack : le premier l'use à 165 (PlayerArmourDamage), le second le brise (case vidée, son break à hauteur des yeux, pas de PlayerArmourDamage). Mobs, objets au sol et inventaire retirés, joueur remis en (0,5 ; 200 ; 0,5) par la console, dont les réponses ne dépendent pas des harnais précédents (chez BDS, le squelette du harnais squelette fait parfois tomber le joueur de la plateforme).

```text
LevelSoundEvent : 3 valeur(s) chez BDS, 2 chez mc-rs
LevelSoundEvent : seulement chez BDS : {"SoundType":"bow.hit"}
```

#### `survie-nether/retour`

Sortie du portail d’arrivée (deux blocs vers le sud, perpendiculairement à son plan, celui du portail de départ), retour dedans, 8 s : passage à l'Overworld.

Écart connu : Monde du Nether différent entre BDS et mc-rs autour du portail d'arrivée : chez BDS, le joueur sorti du portail étouffe dans un bloc (cause 4), brûle (causes 6 et 7) et perd des points. Certains lancements, BDS le repousse hors du bloc et le /tp de retour le pose à côté du portail, sans ChangeDimension.

```text
ChangeDimension : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
ChangeDimension : [0] : seulement chez mc-rs : {"Dimension":0}
attributs : [0].Value : BDS = 14, mc-rs = 20
```

#### `survie-deux-joueurs/arrivee`

Le second joueur se connecte : liste des joueurs et apparition de son personnage chez le premier.

Écart connu : Choix assumé, comme à la connexion : mode de jeu du joueur donné en clair comme PMMP (BDS envoie 5, « celui du monde »).

```text
AddPlayer : [0].GameType : BDS = 5, mc-rs = 0
```

#### `survie-redstone/plaque-bois`

Joueur posé sur la plaque en bois en (1, 200, 40) puis retiré à côté : trois fils et une lampe allumés, puis éteints. Le circuit répond 1 à 3 ticks après la plaque chez BDS, d'où la tolérance de 2.

```text
changements [1 199 40] → [6 202 40] : [2].Tick : BDS = 12, mc-rs = 3
changements [1 199 40] → [6 202 40] : [4].Tick : BDS = 12, mc-rs = 3
changements [1 199 40] → [6 202 40] : [6].Tick : BDS = 12, mc-rs = 3
changements [1 199 40] → [6 202 40] : [8].Tick : BDS = 12, mc-rs = 3
```

#### `survie-cultures/citrouille-pasteque`

Tiges de citrouille et de pastèque sur terre humide, une seule place libre sur de la terre à l'est ; randomTickSpeed 1000 pendant 15 s : le fruit pousse à cette place, la tige s'y tourne.

```text
blocs [0 200 15] → [2 200 20] : [10] : BDS = "1 200 19 minecraft:melon_stem[facing_direction=0,growth=4]", mc-rs = "1 200 19 minecraft:melon_stem[facing_direction=5,growth=7]"
blocs [0 200 15] → [2 200 20] : [16] : BDS = "2 200 19 minecraft:air", mc-rs = "2 200 19 minecraft:melon_block"
```

<!-- parity:fin -->
