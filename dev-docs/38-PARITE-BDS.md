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

Le bot envoie un `PlayerAuthInput` toutes les 50 ms, comme un client immobile. Une commande part en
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
  dans les rapports).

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

`world` est facultatif (valeurs ci-dessus par défaut ; `generator` vaut `noise` ou `flat`). Le `setup` est
joué avant les harnais et n'est pas comparé.

Étapes (une action par entrée) :

| Étape | Effet |
|---|---|
| `{"console": "…"}` | commande à la console du serveur (sortie non comparée) |
| `{"command": "/…"}` | commande du joueur, avec attente de la réponse |
| `{"wait": "2s"}` | attente (durée Go) |
| `{"wait_chunks": 2}` | attente des chunks autour du joueur, rayon en chunks |
| `{"break": [x, y, z], "face": 1, "ticks": 20}` | cassage maintenu `ticks` ticks (0 en créatif) |
| `{"place": [x, y, z], "face": 1}` | clic de l'item tenu sur la face du bloc |
| `{"hotbar": 0}` | slot tenu |
| `{"respawn": true}` | demande de réapparition après la mort |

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
`actor_type` (paquets des entités d'un type, d'après les `AddActor` reçus), `window` (`login` pour la
connexion), `names` (ordre des types de paquets, contenu ignoré) et `order` : `sequence` (défaut, même suite),
`any` (même ensemble, ordre libre), `set` (valeurs distinctes), `first`, `last`, `count`.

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

`crates/mc-rs-server/src/entity_movement_sync.rs` garde la dernière position calculée de chaque mob et ne
diffuse qu'une fois par tick de jeu, avec les seuils de PMMP `Entity::updateMovement` (distance² > 0,0001,
rotation > 1, arrêt du mob), en `MoveActorDelta` réduit aux champs changés ; les téléportations restent en
`MoveActorAbsolute`. Harnais : `mobs/cochons-errants`.

### Réponses des commandes

BDS répond à chaque commande d'un joueur par un `CommandOutput` (type `alloutput`, origine de la requête
renvoyée) qui porte des clés de traduction et leurs paramètres, et envoie au joueur visé un `Text` JSON
(`rawtext`) pour `/tp`, `/gamemode` et `/give`. mc-rs répondait en texte anglais (`Text` brut). Les réponses
passent désormais par `crate::command_output` : `CommandOutput` pour une commande reçue par `CommandRequest`,
texte anglais tiré de `data/lang/en_US.lang` pour la console, RCON et les commandes venues d'un formulaire.
Commandes reprises : `/time`, `/weather`, `/gamemode`, `/give`, `/clear`, `/tp`, `/setblock`, `/fill`,
`/summon`, `/kill`, `/effect`, `/gamerule`, `/difficulty`, `/xp`, et la commande inconnue
(`commands.generic.syntax`). Les autres commandes passent aussi par `CommandOutput`, avec leur texte anglais
en guise de clé.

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
- `/kill` sur un joueur : BDS diffuse `death.attack.generic` (Text de type 2, paramètre : le nom), puis
  l'animation de mort et `Respawn`. mc-rs téléportait le joueur au spawn avec « You died! ».
- `/give` : avec 5 diamants en poche, 70 de plus donnent chez BDS une pile de 64 et une de 11. mc-rs
  complétait la première pile et perdait le reste (`PlayerInventory::add_item`, repris de PMMP
  `BaseInventory::addItem`).
- Drapeaux du joueur : BDS envoie les bits 19, 35, 48 et 49, sans `CAN_SHOW_NAMETAG` (14).
- Un `MobEffect` et les synchronisations d'inventaire de `/enchant` et `/replaceitem` étaient chiffrés deux
  fois : le client perdait la connexion au premier `/effect`.

### Scénarios de `bds-capture scenario`

Les actions de `scripts/dev/bds_capture/scenario.go` (interaction avec une entité, attaque, véhicule,
`stack_request` pour l'inventaire, l'artisanat et le commerce) ne sont pas réécrites dans le banc. Une suite
d'inventaire et d'artisanat devra réutiliser ce code : son exécuteur d'étapes est aujourd'hui une fermeture
de `scenario()`, à sortir en fonction avant de l'appeler depuis `parity_bot.go`.

## État

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->
<!-- parity:fin -->
