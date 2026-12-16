# bds-capture

Observe un serveur Bedrock de référence (BDS) avec gophertunnel, et produit des enregistrements comparables
à ceux de mc-rs (`MCRS_DUMP_PACKETS=full`). Méthode et constats : [`dev-docs/34-BDS-RETRO-INGENIERIE.md`](../../../dev-docs/34-BDS-RETRO-INGENIERIE.md).

## Construire

Go 1.25 ou plus récent. gophertunnel est pris au proxy Go (`go.mod`, `origin/master` du 2026-12-09, commit
`cd60f72`, pour le protocole 2259), jamais dans `.reference/gophertunnel`, qui a des modifications locales :

```powershell
cd scripts\dev\bds_capture
$env:GOARCH = "amd64"; go build -o bds-capture.exe .
```

## Utiliser

```text
bds-capture capture -network nethernet -addr http://127.0.0.1:19160 -out <préfixe> -stay 20s
bds-capture capture -network raknet -addr 127.0.0.1:19132 -out <préfixe> -stay 20s
bds-capture decode -in <préfixe>_s2c.bin -direction s2c -out <préfixe>_s2c.jsonl
bds-capture drops -bds <chemin>/bedrock_server.exe -addr http://127.0.0.1:19160 -plan <plan.json> -out <relevé.jsonl>
bds-capture palette -bds <chemin>/bedrock_server.exe -addr http://127.0.0.1:19160 -in <blocs.json> -out <relevé.jsonl>
bds-capture scenario -exe <chemin>/bedrock_server.exe -network nethernet -addr http://127.0.0.1:19170 -script <scénario.json> -out <préfixe>
bds-capture scenario -network raknet -addr 127.0.0.1:19143 -offline -script <scénario.json> -out <préfixe>
bds-capture blocks -addr 127.0.0.1:19141 -name blockbot -out blocks.jsonl -growth 15s
bds-capture blocks -bds <copie>/bedrock_server.exe -addr http://127.0.0.1:19176 -out blocks.jsonl
bds-capture connections -bds <copie>/bedrock_server.exe -addr http://127.0.0.1:19256 -out bds-connections.jsonl
bds-capture connections -addr 127.0.0.1:19249 -name blockbot -out mcrs-connections.jsonl
bds-capture parity [-only <suite>[/<harnais>],…] [-refresh-bds]
bds-capture load [-targets mcrs,bds] [-scenarios vol-30]
bds-capture nethernet -target mcrs -n 300 -parallel 10
```

- `parity` joue les harnais de `harnesses/` contre BDS et contre mc-rs et écrit le tableau de
  [`dev-docs/38-PARITE-BDS.md`](../../../dev-docs/38-PARITE-BDS.md), qui décrit aussi le format des harnais. Code :
  `parity.go` (déroulement), `parity_server.go` (lancement des deux serveurs), `parity_bot.go` (client),
  `parity_world.go` (chunks reçus), `parity_compare.go` (normalisation et comparaison), `parity_report.go`,
  `parity_cache.go` (relevés de BDS gardés), `parity_life.go` (bot mort ou déconnecté) et `parity_order.go`
  (paquets passés au bot dans leur ordre d'arrivée).
  BDS ne rejoue une suite que si elle a changé depuis sa dernière passe (harnais joués, BDS, banc ou palette) :
  sinon ses paquets sont relus dans `run/parity/bds-cache/<suite>/` et seul mc-rs joue. Quand BDS rejoue, les deux
  serveurs jouent en même temps, chacun avec son bot. `-refresh-bds` fait rejouer BDS malgré le relevé gardé (avec
  `-only`, pour les suites choisies seulement).
- `load` mesure mc-rs et BDS sous charge (bots qui volent, mobs) : méthode et résultats dans
  [`dev-docs/40-PERFORMANCE.md`](../../../dev-docs/40-PERFORMANCE.md).
- `genbench` compare le chargement des chunks de mc-rs et de BDS du point de vue d'un client, sur un monde neuf
  de même graine (par défaut celle de `run/server.toml` au 2026-12-10). Un bot, connecté en NetherNet avec le
  compte Xbox du jeton (BDS 1.26.70 n'a plus de RakNet), passe trois épreuves sur chaque serveur : l'arrivée
  (vue chargée depuis la connexion), un vol en ligne droite en sprint, puis une téléportation en (20 000, y,
  20 000), loin de tout terrain généré. Un chunk compte quand son terrain est arrivé (LevelChunk complet de
  mc-rs, sous-chunks de BDS, que le bot demande comme le vrai client). BDS tourne depuis une copie réservée au
  banc, `run/bds-bench/`, sans génération côté client. Résultats : `run/genbench/compare-<date>.json` et
  `.html`. `/genbench`, dans mc-rs, mesure en plus le côté serveur
  ([`dev-docs/01-SERVER-CORE.md`](../../../dev-docs/01-SERVER-CORE.md)).
- `nethernet` (`nethernet_stress.go`) ouvre des connexions NetherNet en boucle contre mc-rs ou BDS, au niveau
  du transport seul, et compte les échecs : voir [`dev-docs/39-NETHERNET.md`](../../../dev-docs/39-NETHERNET.md).

- `capture` se connecte comme un client et écrit `<préfixe>_s2c.bin` (serveur → client) et `<préfixe>_c2s.bin`
  (client → serveur), au format `[u64 ms][u32 id][u32 longueur][charge utile]` little-endian.
- `decode` décode chaque paquet avec gophertunnel et écrit une ligne JSON par paquet ; `unread` signale des
  octets restants (format divergent), `error` un échec de décodage. Avec `-typed`, le NBT garde ses types
  (`{"int": 0}`, `{"byte_array": [...]}`…) et les champs optionnels montrent leur contenu
  (`{"set": true, "val": ...}`), que le JSON standard affiche `{}` : à utiliser pour comparer des optionnels ou
  importer des données (recettes). `-metatypes` y ajoute le type Go de chaque métadonnée d'entité
  (`{"t": "uint8", "v": 0}`), sans lequel un octet et un entier de même valeur se confondent.
- `palette` (`palette.go`) lance BDS, pose chaque bloc de la liste (tableau JSON de blocs dans la syntaxe des
  commandes, `["minecraft:stone"]`) dans sa propre case par `/setblock` et note l'identifiant réseau de
  l'UpdateBlock reçu : le hash d'état, puisque BDS envoie `UseBlockNetworkIDHashes`. Comparé aux hashs que
  `scripts/dev/bds_palette.py` calcule, il vérifie une palette reprise d'ailleurs : les 1 290 états relevés sur
  BDS 1.26.70.3 figurent tous dans la palette 1.26.70 de CloudburstData
  ([`dev-docs/42-PROTOCOL-2259.md`](../../../dev-docs/42-PROTOCOL-2259.md) § 3).
- `drops` lance BDS lui-même (console sur son entrée standard), connecte le bot, puis fait calculer par BDS les
  drops de chaque bloc du plan avec chaque outil : `/give` et `/enchant` de l'outil, blocs posés en grille sur de
  la bedrock, puis `execute as @a at @s run loot spawn <case> mine <bloc> mainhand` (logique de drops de BDS,
  sans casser le bloc ni gérer de durée). Chaque tirage fait apparaître ses items dans sa propre case, ce qui
  permet de les attribuer par la position des `AddItemActor`. Plan : `{"samples": 4, "tools": [{}, {"tool":
  "iron_pickaxe", "enchants": {"fortune": 3}}], "blocks": ["minecraft:stone", "minecraft:wheat [\"growth\"=7]"],
  "checks": [...]}` ; `checks`, facultatif, donne pour chaque bloc l'état vérifié après la pose (les seules
  propriétés qui comptent : BDS recalcule orientation et connexions). Plans par état de la palette :
  `scripts/dev/plan_bds_drops.py`. Sortie : une ligne JSON par tirage (`placed` faux si le bloc n'était pas en
  place au moment du tirage). L'XP n'est pas relevée (`/loot` ne la produit pas). Bilan et comparaison :
  `scripts/dev/summarize_bds_drops.py` ; données de mc-rs : `scripts/dev/build_bds_drops.py`.
- **Rythme** : BDS n'exécute qu'une commande de console par tick (20 par seconde). `drops` écrit donc, avant de
  lancer BDS, un pack de comportement (`development_behavior_packs/mcrs_drops/`) dont chaque fonction traite un
  lot entier en un seul tick : items précédents tués, jusqu'à 225 blocs posés, présence vérifiée par `execute
  if block … run say mcrs-ok-<i>` (messages reçus par le bot), puis jusqu'à 4 096 tirages. Les fonctions ne
  dépendent pas de l'outil : une seule copie par liste de blocs (un pack de 46 Mo retardait la connexion du bot
  au-delà de son délai). Relevé de 2 049 états × 16 outils × 16 tirages (524 896 tirages) : 9 minutes. Le pack
  est appliqué au monde (`world_behavior_packs.json`) le temps du relevé puis retiré, y compris sur erreur, pour
  ne pas changer la pile de packs des autres captures ; si l'outil est tué, il reste appliqué jusqu'au relevé
  suivant, qui le reconnaît et le retire. BDS rejette une fonction entière dès qu'une ligne est invalide
  (« Function … not found ») : un lot rejeté repasse par la console, commande par commande, et les noms que
  BDS refuse (« Syntax error: Unexpected … », à `setblock` comme à `testforblock` : `end_gateway` passe l'un
  et pas l'autre) sont retenus dans `<relevé>.rejected.json`, puis écartés des fonctions aux relevés suivants.
  Sur la console, la sortie de BDS arrive en différé : l'outil attend une réponse par commande au lieu de lire
  après un délai fixe (sinon les derniers blocs d'un lot passent pour non posés).
- **Grille** : une case par bloc sur ±32 blocs autour du joueur. Mesures : BDS fait apparaître les items de
  `loot spawn x y z` en (x - 0,5, z - 0,5), sans exception sur 3 000 items ; au-delà d'environ 3 chunks, il
  n'envoie pas les items au bot ; au début, un chunk peut manquer tant que le bot ne l'a pas reçu. D'où un
  **étalonnage** au démarrage : terre cassée à la main sur toute la grille, répété jusqu'à ce que chaque case
  reçoive son item.
- `blocks` joue le scénario du système de blocs : porte posée, ouverte et refermée, bouton enfoncé, levier abaissé
  puis relevé, blé semé sur de la terre labourée qui pousse sous `randomTickSpeed` 1000 pendant `-growth`, sable
  qui tombe, bloc de notes sur de l'or, part de gâteau, TNT allumée au briquet. Sortie : une ligne JSON par
  `UpdateBlock`, `UpdateSubChunkBlocks`, `UpdateBlockSynced`, `LevelChunk`, `LevelSoundEvent` et `AddActor`, avec
  l'étape et l'heure ; vérification par `scripts/dev/check_block_scenario.py`, qui lit les états par indice (mc-rs)
  ou par hash (BDS). Le bot se comporte comme le vrai client : fin de l'écran de chargement
  (`ServerBoundLoadingScreen`), réponse au `Respawn` de BDS, PlayerAuthInput à 20 par seconde, tête tournée vers
  chaque point cliqué, objet du clic annoncé (`MobEquipment`, `HeldItem`) d'après l'inventaire reçu, position
  corrigée par `CorrectPlayerMovePrediction`. Contre mc-rs (RakNet, hors ligne), le joueur doit être opérateur.
  Avec `-bds`, l'outil lance BDS sur une copie du dossier (`allow-cheats=true`, `level-type=FLAT`, un port libre,
  monde à supprimer entre deux passes), passe les commandes par la console (`@a`) et aplanit le terrain autour du
  joueur. Sur le monde plat, BDS 1.26.66.1 refuse la pose de la porte (cause non trouvée) ; elle passe sur un monde
  normal.
- `connections` joue, avec la même session que `blocks`, le scénario des états de voisinage : clôtures (bois,
  briques du Nether, à côté d'un mur, portillons, faces pleines), murs (bras bas et hauts, poteau, torche, mur
  superposé), vitres et barreaux, angles d'escaliers, connexions du feu, plante de chorus. Les blocs testés sont
  posés au clic, sur un sol d'abord remplacé par de la pierre : BDS refuse un clic dont `BlockRuntimeID` ne
  correspond pas au bloc cliqué, et le bot ne connaît que les états reçus par `UpdateBlock`. Le décor et les
  changements de voisins passent par `/setblock`. Le joueur est en survie et téléporté près des blocs à poser.
  Lecture et comparaison :
  `scripts/dev/check_connections.py`.
- La première connexion demande un code sur https://www.microsoft.com/link (compte Microsoft du jeu) : BDS
  exige une identité Xbox Live en NetherNet, même avec `online-mode=false`. `bds-capture login` fait seulement
  cette étape, sans se connecter à un serveur. Le bot se présente à Xbox Live comme le Minecraft d'iOS
  (`xblConfig`, `auth.go`) : depuis le 16 décembre 2026, Xbox Live refuse les appareils Android de la machine. Le
  jeton est enregistré dans `%APPDATA%\mc-rs\bds-capture-token-ios.json`, et l'appareil Xbox Live (valable
  14 jours, partagé par tous les processus du banc) dans `bds-capture-device-ios.json`, hors du dépôt.
- `scenario` joue un scénario de joueur (JSON : liste d'étapes) contre BDS (lancé par l'outil avec `-exe`, commandes
  passées sur sa console) ou contre mc-rs (`-network raknet`, `-offline`, commandes envoyées en `CommandRequest`).
  Étapes : `{"cmd": "summon cow 6 -60 0"}`, `{"wait": 2}` (secondes), `{"mark": "étiquette"}` (heure écrite dans
  `<préfixe>_marks.txt`, pour regrouper les paquets par étape), `{"hold": 0}` (emplacement de la barre),
  `{"use_on": "minecraft:cow"}` et `{"attack": "minecraft:cow"}` (clic droit ou gauche sur l'entité la plus proche de
  ce type, peintures comprises : le bot se tourne vers elle, la survole, puis envoie la transaction ; `"click_y": 1.7`
  clique à cette hauteur au-dessus de ses pieds, en coordonnées du monde comme les lit BDS), `{"interact": {"type": "minecraft:boat",
  "action": 3}}` (paquet Interact), `{"move": [dx, dy, dz]}`, `{"input": {"move": [x, z], "flags": [45], "seconds": 2}}`
  (entrées de PlayerAuthInput), `{"vehicle": "minecraft:boat"}` (véhicule prédit par le client, `""` pour l'effacer),
  `{"look": [tangage, lacet]}` (regard, en degrés), `{"use_air": true}` (clic dans le vide avec l'objet tenu, joint au
  PlayerAuthInput suivant comme le fait le client), `{"release": true}` et `{"consume": true}` (ReleaseItem : arc,
  trident, fin d'un repas), `{"use_block": [dx, dy, dz, face]}` (clic droit sur le bloc décalé de celui des pieds
  du bot, joint au PlayerAuthInput suivant), `{"player_action": 6}` (paquet PlayerAction, ici « quitter le lit »), `{"close_container": [2, 12]}` (ContainerClose du client : fenêtre, type ; ici l'inventaire d'un cheval). `{"credits_end": true}` (ShowCredits de fin, envoyé par le client
quand le générique de l'End se termine). Le bot ne traverse qu'un seul portail du Nether par session : un
second passage reste sans réponse de BDS.
  `-name` donne le nom du joueur hors ligne (deux bots à la fois, par exemple un attaquant et sa cible) ; les autres
  joueurs se visent avec `"minecraft:player"` dans `use_on` et `attack`.
  `-subchunks` demande, comme le vrai client, les sous-chunks de chaque LevelChunk de l'Overworld envoyé en mode
  requête : la capture contient alors les blocs et les block entities des chunks (NBT des chambres d'épreuves
  relevé ainsi, avant tout tick).
  Écrit `<préfixe>_s2c.bin` et `<préfixe>_c2s.bin`, à décoder avec `decode`. Scénarios de redstone dans
  `scenarios/` (`redstone_1.json` : fil, diodes, torche, pistons, horloge d'observateurs ; `redstone_2.json` :
  conducteurs, rangées de 12 et 13 blocs poussés, entonnoirs ; `redstone_clocks.json` : 25 horloges pour mesurer
  les TPS), comparés par `../compare_redstone_scenario.py`. Scénarios de mobs (`mobs_movement.json`,
  `mobs_step.json`, `mobs_spawn.json`) lus par `../mob_capture_report.py` ; `mobs_summon.json` invoque une
  fois chaque mob dans un monde plat (`level-type=FLAT`), et `../build_mob_metadata.py` en tire les métadonnées
  et attributs de l'AddActor de chaque type (décodage `decode -typed -metatypes`). BDS ignore les clics d'un client qui n'a
  pas signalé la fin de son écran de chargement (`ServerBoundLoadingScreen`, début puis fin) : l'outil l'envoie
  juste après l'apparition.
