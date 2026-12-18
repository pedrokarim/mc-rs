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
  20 000), loin de tout terrain généré. Un chunk compte quand son terrain est arrivé (sous-chunks, que le bot
  demande comme le vrai client ; LevelChunk complet de mc-rs quand `[world] sub_chunk_requests` est coupé). BDS
  tourne depuis une copie réservée au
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
- `parity` connecte son joueur hors ligne (`BancMcrs`), sans jeton ni requête à Xbox Live : BDS 1.26.70.3 accepte
  en NetherNet un joueur sans compte quand `online-mode` est à faux (mesuré le 18 décembre 2026), et mc-rs le
  reçoit en RakNet. Le compte ne sert qu'aux suites en `"online_mode": true`, avec `-xbox` (toutes les suites) et
  avec `-mcrs-network nethernet`. Les autres commandes (`capture`, `drops`, `demo`, `genbench`, `scenario` sans
  `-offline`) se connectent toujours avec le compte.
- La première connexion avec le compte demande un code sur https://www.microsoft.com/link (compte Microsoft du
  jeu). `bds-capture login` fait seulement cette étape, sans se connecter à un serveur. Le bot se présente à
  Xbox Live comme le Minecraft d'iOS (`xblConfig`, `auth.go`) : depuis le 16 décembre 2026, Xbox Live refuse
  les appareils Android de la machine. Le jeton est enregistré dans
  `%APPDATA%\mc-rs\bds-capture-token-ios.json`, et l'appareil Xbox Live (valable 14 jours, partagé par tous les
  processus du banc) dans `bds-capture-device-ios.json`, hors du dépôt. La session
  Xbox Live (jetons utilisateur, titre et XSTS) est gardée à côté de son jeton (`bds-capture-token-ios-session.json`,
  un fichier par jeton) et reprise par les bancs suivants tant que ses jetons sont valides ; un échec
  d'authentification l'efface, et la connexion suivante repart de zéro. La chaîne Minecraft
  (`multiplayer.minecraft.net/authentication`), la connexion PlayFab et les jetons de session Minecraft sont
  toujours demandés à chaque connexion : la chaîne est signée pour une clé que le `Dialer` de gophertunnel tire à
  chaque connexion, sans moyen de lui en passer une. Chaque requête d'authentification est écrite dans le journal
  (`[xbl] requête`), avec leur nombre par connexion (`[xbl] connexion`) : le 17 décembre 2026, une passe qui
  connecte le bot à BDS et à mc-rs en faisait 17, et 13 avec la session reprise.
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

## Mode démo

`bds-capture demo` (`demo.go`) joue un script de `demos/` sur BDS ou sur mc-rs pour filmer le jeu avec le vrai
client : le bot construit la scène et joue la prise à l'allure d'un joueur, et des commandes `/camera` déplacent la
caméra du client qui filme (le spectateur). Le même script sur les deux serveurs donne deux prises de la même scène.

```text
bds-capture demo -target bds -script demos/survie.json -token <jeton du bot de démo> -bds <copie>/bedrock_server.exe -bds-port 19150
bds-capture demo -target mcrs -script demos/survie.json -mcrs <chemin>/mc-rs-server.exe -mcrs-port 19145
bds-capture demo -target mcrs -script demos/paysage.json -alone
```

Déroulement :
1. le serveur démarre sur un monde `demo` neuf (dossier effacé à chaque lancement), graine 4817747595384169343
   (monde par défaut chez BDS, générateur `noise` chez mc-rs), authentification Xbox exigée, distance de vue de
   12 chunks (`-view-distance`). mc-rs tourne dans `run/demo/` ;
2. le bot (compte du jeton de `-token`, celui du banc par défaut) rejoint le serveur, est téléporté sur l'ancre et joue `setup` ;
3. le terminal affiche « en attente du spectateur » avec l'adresse à rejoindre. Dès que le spectateur est en jeu
   près du bot, le bot joue `viewer` : mode spectateur, téléportation près de la scène, interface cachée, caméra
   du premier plan ;
4. compte à rebours dans le chat (`-countdown`, 5 s par défaut), puis la prise (`steps`). Le terminal affiche
   chaque note du script (« Plan 2 : descente vers le plateau ») ;
5. après `-hold`, le serveur s'arrête. Le terminal donne les commandes refusées pendant la prise et le nombre de
   paquets visibles reçus (caméra, blocs, objets ramassés, coffre…), à comparer d'un serveur à l'autre ; les paquets
   sont gardés dans `run/demo/takes/<script>/`.

Si la démo s'arrête avant la fin (bot refusé par Xbox Live, pas de spectateur dans le délai `-wait`, Ctrl + C), le
serveur est arrêté aussi : resté ouvert, il bloquerait le monde `demo` au lancement suivant.

### Filmer une prise

- Le spectateur se connecte avec un autre compte Microsoft que celui du bot : un compte connecté deux fois au même
  serveur en est déconnecté à la seconde arrivée. Le spectateur garde donc le compte du jeu, et le bot de démo
  prend un second compte, avec son propre jeton passé par `-token`. Ce jeton s'obtient une fois par
  `bds-capture login -token <chemin>`, hors du dépôt comme les autres. Le second compte doit avoir un profil Xbox
  (un pseudo choisi une fois sur xbox.com ou dans le jeu) : sans lui, Xbox Live refuse la connexion
  (`AccountCreationRequiredError`). Le banc de parité et les autres commandes gardent le jeton par défaut.
- Dans le client : distance d'affichage de 12 chunks au moins, sinon les plans larges montrent le bord du monde.
- Adresse : « Jouer », onglet « Serveurs », « Ajouter un serveur », adresse 127.0.0.1 si le client tourne sur la
  même machine (sinon l'adresse de la machine du serveur sur le réseau local), port `-bds-port` pour BDS ou
  `-mcrs-port` pour mc-rs. Le client 1.26.70 rejoint les deux serveurs en NetherNet, sur ce port.
- Lancer l'enregistrement (barre de jeu Xbox, Win + Alt + R) au premier chiffre du compte à rebours, l'arrêter
  après le fondu au noir. Le compte à rebours reste quelques secondes dans le chat : couper le début au montage.
- Refaire une prise : relancer la même commande. Le monde repart de zéro et la scène est la même à chaque prise.
- Prise de comparaison : le même script avec l'autre `-target`. Les deux serveurs peuvent tourner l'un après
  l'autre sur leurs ports habituels.
- `-alone` joue la prise sans spectateur, pour vérifier un script : les commandes de caméra visent alors le bot et
  les étapes `viewer` sont sautées.

### Écrire un script

Un script a un `name`, une `description`, un `world` (champs des suites du banc : `seed`, `gamemode`…, graine du
banc par défaut), une `anchor` (bloc absolu au-dessus duquel le bot est posé ; sans elle, le bloc d'apparition du
bot) et trois listes d'étapes : `setup`, `viewer`, `steps`. Les commandes de console en tête de `setup` passent avant
la connexion du bot (règles de jeu).

Toutes les coordonnées des étapes sont relatives à l'ancre. Dans les commandes, `{bot}` et `{viewer}` sont les
noms du bot et du spectateur, `{ox}`, `{oy}` et `{oz}` les coordonnées de l'ancre, avec un décalage entier
possible (`{ox+8}`, `{oy-1}`).

Étapes :
- les étapes des harnais du banc (`command`, `console`, `wait`, `wait_chunks`, `break`, `place`, `use`, `hotbar`,
  `attack`, `interact`, `look`, `close`…). Les commandes partent sans attendre de réponse : seules les pauses
  règlent l'allure de la prise ;
- `{"walk": [x, z]}` : marche jusqu'au point, à l'allure de la marche du jeu, la tête tournée vers le chemin. Le bot
  envoie les entrées d'un joueur qui tient la touche « avancer », avec l'accélération et le frottement du sol du
  jeu, et lâche la touche pour s'arrêter sur le point. Les chemins restent plats : le bot ne saute pas ;
- `{"look_at": [x, y, z]}` : tourne la tête vers un point en 0,4 s ;
- `{"camera": {…}}` : une commande `/camera` pour le spectateur. `pos`, `rot` (tangage, lacet) et `facing` (point
  ou sélecteur, `"{bot}"`) posent la caméra libre ; `ease` (secondes) et `curve` (`in_out_sine` par défaut) la
  font glisser ; `target` et `attach` suivent une entité ; `fade` (entrée, maintien, sortie) et `color` font un
  fondu ; `clear` rend la caméra du joueur. Les positions sont écrites avec une décimale : la caméra va au point
  exact, sans le centrage des coordonnées entières ;
- `{"say": "texte"}` : ligne de chat de la console ;
- `{"survey": 96}` : écrit dans le terminal la hauteur du sol tous les 8 blocs autour de l'ancre (`~` devant l'eau),
  pour placer les plans au-dessus du relief ;
- `note` : texte écrit dans le terminal quand l'étape commence, seul ou avec une autre étape.

Scripts livrés :
- `survie.json` (65 s) : vue des collines du nord, descente vers un plateau bâti à l'ancre, minerais cassés et
  ramassés, combat contre un husk, coffre ouvert, levier qui allume une lampe par un fil de redstone, plan large
  et fondu ;
- `paysage.json` (60 s) : survol du terrain de la graine autour de l'ancre (plaine, collines du nord, cuvette et
  étang du sud-ouest, vue du dessus), bot invisible, pour comparer la génération des deux serveurs.

Les deux scripts ont été joués avec `-alone` sur les deux serveurs le 17 décembre 2026 : mêmes commandes acceptées,
mêmes paquets de caméra. Écarts visibles relevés : mc-rs ramasse un objet à 1,7 bloc du bot et en laisse un autre au
sol, BDS ramasse les trois quand le bot passe dessus ; mc-rs n'envoie pas le son `attack` du husk qui frappe.
