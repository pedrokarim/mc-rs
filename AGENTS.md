# MC-RS, serveur Minecraft Bedrock Edition en Rust

## Projet

Réécriture complète de PocketMine-MP (serveur Minecraft Bedrock PHP) en Rust.
Protocol version 2259 (Minecraft Bedrock 1.26.70). Source unique : `CURRENT_PROTOCOL` /
`MINECRAFT_VERSION` dans `crates/mc-rs-proto/src/lib.rs` (ne jamais recopier la valeur ailleurs).

But du projet, en deux temps :
1. Un serveur complet qui se comporte exactement comme le serveur officiel (BDS) : c'est la campagne en
   cours, mesurée contre BDS par le banc de parité.
2. Ensuite, et c'est la raison d'être du projet : une plateforme de plugins et de mods. Un plugin doit pouvoir
   ajouter du contenu que le client reçoit à la connexion (objets, blocs, entités, textes), changer les
   interfaces et changer la façon dont le jeu fonctionne, sans que le joueur installe quoi que ce soit.
   Briques déjà là : packs servis par le serveur
   ([`dev-docs/16-RESOURCE-PACK-PIPELINE.md`](dev-docs/16-RESOURCE-PACK-PIPELINE.md)), Menu Forge
   ([`dev-docs/32-MENU-FORGE.md`](dev-docs/32-MENU-FORGE.md)). Les plugins sont refaits en WebAssembly (Lua retiré le
   18/12/2026) : cadrage dans [`dev-docs/plugins/`](dev-docs/plugins/README.md).

La parité avec BDS passe avant : un contenu ajouté se construit sur un jeu de base fidèle.

## Référence

Le code source de PocketMine-MP est dans `.reference/PocketMine-MP/`. Il reste LA référence pour la logique
serveur (handlers, inventaires, gameplay).
- Code serveur : `.reference/PocketMine-MP/src/`
- Protocole : `.reference/PocketMine-MP/vendor/pocketmine/bedrock-protocol/src/`
- RakLib : `.reference/PocketMine-MP/vendor/pocketmine/raklib/src/`
- Données : `.reference/PocketMine-MP/vendor/pocketmine/bedrock-data/`

**Fin de support de PocketMine-MP (2026-07-09)** : PMMP et BedrockData s'arrêtent au protocole 1001
(1.26.30). Pour les formats au-delà, les références sont, croisées entre elles : changelogs et schémas JSON
Mojang (`.reference/bedrock-protocol-docs`, tag de la release), gophertunnel (`git diff` entre tags ;
le dépôt local a des modifications personnelles, ne pas y faire de pull) et CloudburstProtocol
(`bedrock-codec/.../codec/vNNNN/`). Données de jeu : captures de BDS et CloudburstData (dragonfly jusqu'à
1.26.60). Détails et procédure : [`dev-docs/31-PROTOCOL-2169.md`](dev-docs/31-PROTOCOL-2169.md), dernière montée :
[`dev-docs/42-PROTOCOL-2259.md`](dev-docs/42-PROTOCOL-2259.md). BDS de référence : 1.26.70.3 (`.reference/bds/`).

**RÈGLE ABSOLUE** : Toujours vérifier le format des paquets dans les références avant d'implémenter (PMMP
jusqu'à 1001, puis Mojang + gophertunnel + CloudburstProtocol). Ne jamais deviner un format binaire.

## Architecture

```
crates/
├── mc-rs-proto/      — Binary IO (ProtoReader/ProtoWriter), batch codec, tous les paquets
├── mc-rs-raknet/     — Transport UDP RakNet (sessions, reliability, ACK/NACK, split)
├── mc-rs-crypto/     — AES-256-CTR fakeGCM, ECDSA P-384, JWT
├── mc-rs-command/    — Registre de commandes, dispatch, actions
├── mc-rs-nbt/        — NBT (Named Binary Tag) — LE (disk) + Network (VarInt)
├── mc-rs-console/    — Console du terminal : saisie avec complétion, barre d'état (dev-docs/41)
└── mc-rs-server/     — Exécutable principal
    ├── main.rs       — Déclaration des modules, journal et console, puis lancement de `Server`
    ├── server.rs     — `Server` : état du serveur et boucle tokio (démarrage, tick, événements des sessions, sauvegardes dans server/)
    ├── connection.rs — State machine (SessionStart→Login→Handshake→ResourcePacks→PreSpawn→SpawnResponse→InGame)
    ├── config.rs     — server.toml (motd, port, gamemode, difficulty, view_distance)
    ├── player_data.rs— Sauvegarde/chargement joueur, par monde (JSON dans run/worlds/<monde>/players/)
    ├── player_registry.rs — Tracking des joueurs connectés
    └── world/
        ├── chunk_cache.rs      — Cache mémoire + LevelDB persistence
        ├── chunk_serializer.rs — Sérialisation paletted storage (sub-chunks, biomes)
        ├── chunk_workers.rs    — Threads de chargement et de génération des chunks (hors boucle principale)
        ├── storage.rs          — LevelDB wrapper (rusty-leveldb)
        ├── terrain_generator.rs— Génération terrain Simplex 3D + biomes + ores + arbres
        ├── flat_generator.rs   — Génération flat world (block IDs)
        ├── tick.rs             — Cycle jour/nuit + météo
        ├── biome.rs            — 11 biomes
        ├── noise.rs            — Simplex noise
        ├── ore.rs              — Génération minerais
        ├── vegetation.rs       — Arbres + herbe
        └── random.rs           — RNG déterministe
```

## Organisation du dépôt

- `crates/` : le code (voir ci-dessus) ; `resource_packs/` : packs livrés ; `plugins/` : vide en attendant
  les plugins WebAssembly.
- `dev-docs/` : documentation interne (spécifications, audits, suivis), index dans
  [`dev-docs/README.md`](dev-docs/README.md) ; `dev-docs/archive/` pour les documents périmés.
- `docs/` : **site public** GitHub Pages (publié depuis `main:/docs`), **produit** par
  `node scripts/docs-site/build.mjs` à partir de `scripts/docs-site/content/en/` (anglais, aux adresses de `docs/`) et
  `content/fr/` (français, sous `docs/fr/`), textes des modules dans `scripts/docs-site/i18n/` : modifier les sources,
  jamais les pages de `docs/`, puis relancer la construction.
- `scripts/` : scripts Python d'import de données et outils de dev (`scripts/dev/`), voir leur README.
- `benchmarks/` : mesures de performance, index dans [`benchmarks/README.md`](benchmarks/README.md)
  (`micro/`, crate `benchmark` du workspace ; `servers/`, comparaison mc-rs, PMMP et BDS en Python ;
  `genbench/`, pack BDS du banc de chargement des chunks).
- `menu_forge/` : menus Menu Forge servis par le moteur `crates/mc-rs-server/src/menu_forge/`,
  espace de travail du studio (`workspace/`) et son export Bedrock (`export/`), voir
  [`dev-docs/32-MENU-FORGE.md`](dev-docs/32-MENU-FORGE.md). Dossier de contenu au même titre que
  `resource_packs/` (il ne peut pas aller dans ce dernier : chaque dossier y est chargé
  comme un pack).
- `run/` : dossier d'exécution du serveur, ignoré par git. Le serveur se lance **depuis ce dossier** et y
  écrit tout ce qu'il produit : `server.toml`, mondes de test (`worlds/<monde>/`), `logs/`,
  `server-state.json`, `webui.db`, dumps de paquets. Son `server.toml` lit les packs et l'export Menu Forge
  dans le dépôt (`../resource_packs`, `../menu_forge/export`). Changer
  de monde de test : `[world] name` (et `seed`) dans `run/server.toml`.
- Rien de nouveau à la racine : un script va dans `scripts/`, une note dans `dev-docs/`, un fichier produit
  par le serveur dans `run/`. Tout ce qui appartient à un monde (chunks, `level.dat.json` avec le spawn du
  monde, joueurs) est dans `run/worlds/<monde>/`.

## Agents de code

Ce fichier est la source des règles du projet, pour tous les agents. Codex, Copilot, Cursor et Windsurf
le lisent directement ; `CLAUDE.md` l'importe pour Claude Code et n'ajoute que ce qui est propre à Claude.
Une règle commune s'écrit ici, jamais dans `CLAUDE.md`.

- Seuls `AGENTS.md` et `CLAUDE.md` sont versionnés. Les dossiers des agents (`.agents/`, `.claude/`,
  `.codex/`) sont ignorés par git : ils restent sur le poste de chacun et n'entrent pas dans le dépôt public.
- Skills du projet (compiler, tester, lancer et arrêter le serveur, lire ses journaux, commiter, monter de
  protocole, mettre à jour les références) : une seule copie, dans `.agents/skills/<nom>/SKILL.md`, où
  Codex et Copilot les lisent. Claude Code ne lit que `.claude/skills/` : `node .agents/sync-skills.mjs`
  y pose un lien (jonction sous Windows) vers chaque skill, lancé par le hook `SessionStart` de
  `.claude/settings.json`. Un worktree git ne reçoit que les fichiers versionnés : il n'a ni skills ni
  réglages d'agent.
- Ces fichiers ne portent ni chemin de la machine, ni jeton, ni clé, ni nom de compte. Une configuration
  qui a besoin d'un secret le lit dans une variable d'environnement.

## Code legacy (supprimé)

`old_crates/` et `docs_initial/` (première tentative du serveur + sa doc de conception) ont été
**supprimés du repo le 2026-05-28**. Ils polluaient la base de code et ne compilaient plus.

**NE JAMAIS les réutiliser ni s'en servir de référence d'implémentation.** Seule référence
canonique : PocketMine-MP dans `.reference/PocketMine-MP/`. Ce qu'ils contenaient est documenté
dans [`dev-docs/archive/ARCHIVE-legacy-code.md`](dev-docs/archive/ARCHIVE-legacy-code.md) ; le code reste récupérable
dans l'historique git (commit `788b429`) si jamais besoin de consulter.

## Versions et releases

MC-RS est en bêta (0.x) : la version monte à chaque envoi sur GitHub (mineur si le paquet contient un `feat`,
correctif sinon, `scripts/release/next_version.py`), une release se fait seulement à la demande de Karim, et la 1.0
viendra quand le serveur et ses plugins seront finis, sur sa décision. Version unique dans `[workspace.package]`
du `Cargo.toml` racine. Règles, procédure et journal des versions : [`dev-docs/43-VERSIONS.md`](dev-docs/43-VERSIONS.md).

## Builds et tests

```bash
cargo fmt && cargo clippy -- -D warnings && cargo build --release && cargo test
```

Pour lancer le serveur, depuis `run/` (le serveur écrit lui-même son log, PAS de redirection
shell ; lancé depuis la racine, il y recréerait `server.toml`, `worlds/` et `logs/`) :
```bash
cd run && RUST_BACKTRACE=full RUST_LOG=info ../target/release/mc-rs-server.exe
```
- Logs runtime : `run/logs/server.<YYYY-MM-DD>.log` (rotation quotidienne).
- En cas de panic : `run/logs/CRASH-<timestamp>.log` (location + backtrace,
  écrit synchrone, survit au crash). `RUST_BACKTRACE=full` est requis pour
  que la backtrace ait les symboles.
- `.reference/server.log` est OBSOLÈTE : ne plus l'utiliser ni s'y fier.

Pour kill le serveur :
```bash
powershell -Command "Get-Process mc-rs-server -ErrorAction SilentlyContinue | Stop-Process -Force"
```

## Taille des fichiers et des fonctions

Un fichier de plus de 1 000 lignes, ou une fonction de plus de 150 lignes, ne grossit plus : le code nouveau va dans
un module de son domaine (un fichier par famille de mobs, de paquets, de règles de décor, par étape de la boucle du
serveur). Avant d'ajouter du code à un gros fichier, le mesurer avec `python scripts/dev/file_sizes.py --min 1000`
(fichiers) ou `--functions` (fonctions, du `fn` à son accolade fermante). Les tables générées (`@generated`) ne
comptent pas.

`python scripts/dev/file_sizes.py --check`, lancé par la CI, échoue quand un fichier ou une fonction passe la limite
ou dépasse la taille notée pour lui dans `scripts/dev/file_sizes_limits.toml` (ceux qui la dépassaient déjà le
19/12/2026). Ce fichier ne fait que baisser : après un découpage, `--update` abaisse les tailles et retire ce qui
est passé sous la limite ; il n'ajoute ni n'élève jamais une entrée.

> Ajoutée le 19/12/2026 : `main` avait atteint 2 263 lignes et `mob_entities.rs` 6 036, et leur découpage
> demande un chantier entier.

## Inventaire et banc : tout écart se note

- L'inventaire (`dev-docs/inventaire/`, page `target/inventory/inventaire.html`) dit l'état réel du serveur. À la fin de
  chaque groupe de travail, l'agent y reporte ce qu'il a fait : la mécanique, la commande ou le paquet touché change
  d'état et de détail (défaut corrigé, harnais qui le prouve), et un écart trouvé mais non corrigé y devient une entrée
  « partiel » avec sa cause, en plus de `dev-docs/38-PARITE-BDS.md`. Un écart écrit seulement dans un document ou dans
  un rapport de chantier se perd.
- Une comparaison du banc n'ignore un champ (`ignore`) qu'avec sa raison écrite dans le harnais.

> Ajoutée le 19/12/2026 : 527 champs ignorés sans raison cachaient le tick et l'identifiant faux de `/gamemode`, que le
> vrai client montrait, et les écarts relevés par les chantiers restaient dans leurs rapports.

## État actuel

### Ce qui marche
- Connexion complète (chiffrement Xbox Live, login) par deux transports servis ensemble : RakNet (bots, clients
  jusqu'à 1.26.5x) et NetherNet (client 1.26.6x), [`dev-docs/39-NETHERNET.md`](dev-docs/39-NETHERNET.md). Un
  bot rejoint mc-rs en NetherNet et le banc donne les mêmes résultats par les deux. Le vrai client 1.26.70 a
  joint mc-rs en NetherNet jusqu'au contrôle de version le 2026-12-09 (avant la montée à 2259) ; **partie
  complète pas encore confirmée**
- MOTD dans la liste de serveurs, ping RakNet au format de BDS 1.26.66.1 (BDS 1.26.70.3 ne répond plus en RakNet) ;
  découverte LAN NetherNet au format de BDS 1.26.70.3, désactivée par défaut tant que la signalisation LAN manque
  ([`dev-docs/39-NETHERNET.md`](dev-docs/39-NETHERNET.md))
- Terrain généré (Simplex 3D, 11 biomes, arbres, minerais, eau)
- Chat + 16 commandes avec tab-complete (/tp, /time, /weather, /gamemode, /stop, etc.)
- Joueur et administration mesurés contre BDS 1.26.70.3 (`banc-joueur-serveur.md`, 54 harnais sur 55) : `/gamemode` dans les
  cinq modes, réapparition, `op`, `deop`, `kick`, liste d'autorisation (joueur absent refusé au `Login`), réglages
  `allow_cheats` et `default_permission_level` de `server.toml`. Écarts restants (délai d'inactivité, événements de
  succès) : [`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Joueur et administration »
- Séquence de connexion et paquets de départ mesurés contre BDS 1.26.70.3 (suite `connexion`, 13 harnais sur 13) :
  ordre des paquets, registre d'objets de BDS, états de blocs du créatif et des recettes, déblocage des recettes,
  métadonnées du joueur, couleur et rang dans la liste. Réponses aux demandes du client (choix de bloc ou d'entité,
  emote, vol, commande des réglages, permissions) mesurées par la suite `paquets-du-client` (10 sur 10) ; recettes
  débloquées par joueur et gardées dans sa sauvegarde ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md),
  « Paquets restants »)
- Inventaire tenu par le serveur, comme BDS 1.26.70.3 (`ServerAuthoritativeInventory`) : fenêtres envoyées sous la
  forme de BDS, identifiants de pile, refus des demandes invalides, renvois à l'ouverture d'un conteneur et au tick
  suivant, mesurés par la suite `demandes-de-pile` (10 harnais sur 10) et par `postes`, `cartes` et `inventaire`
  ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Inventaire tenu par le serveur »)
- Multi-joueurs (PlayerList, AddPlayer, RemoveEntity)
- Cycle jour/nuit (20 minutes)
- Chargement des chunks au niveau de BDS (banc `bds-capture genbench`, 13 décembre) : vue complète en 7,7 à 8,7 s
  après la connexion sur un monde neuf, 3,0 à 3,1 s après l'entrée en jeu (BDS 1,9 à 4,7 s), en 4,2 à 4,4 s après
  une téléportation (BDS 8,1 à 10,0 s). Générateur `noise` : 17 ms par chunk sur un thread
  ([`dev-docs/40-PERFORMANCE.md`](dev-docs/40-PERFORMANCE.md))
- Player data persistence (position sauvegardée en JSON)
- World persistence (ChunkCache + LevelDB)
- Cassage de blocs porté de PMMP (outil, portée, XP, usure) ; vitesse et durée minimale **mesurées sur BDS
  1.26.70.3** (suites `casse-vitesses`, 950 cas sur 190 blocs, et `casse-duree` : prédiction refusée avant la
  fin, bloc cassé par le serveur au bout de sa progression) ; drops **observés sur BDS** pour
  23 511 états sur 25 047 (chaque outil, Toucher de soie, Fortune, fréquences des blocs aléatoires), table du
  pack vanilla pour les doubles dalles data-driven, PMMP pour le reste. Conteneurs et blocs à tuile (lit, bannière,
  pot de fleurs, cadre, pot décoré à tessons, bibliothèque sculptée, étagère) mesurés contre BDS par les suites
  `casse-conteneurs` et `casse-tuiles` (26 harnais sur 26). Appui des blocs à la pose par `/setblock`, par le
  joueur et quand un voisin change (chute un tick plus tard, plantes aquatiques, plantes doubles, corail, lichen)
  mesuré par la suite `appui` (133 harnais sur 141, les 8 autres sont des écarts connus). Échafaudage (stabilité,
  pose, chute en bloc qui tombe, casse en chaîne) et blocs qui tombent (`UpdateBlockSynced`, trajectoire de BDS)
  mesurés par la suite `echafaudage` (21 harnais sur 21). Les 599 blocs sans comportement codé, posés par
  `/setblock` et par le joueur puis cassés, mesurés par la suite `blocs-masse` (61 harnais sur 64, 588 blocs
  conformes) : [`dev-docs/36-CASSAGE-DE-BLOCS.md`](dev-docs/36-CASSAGE-DE-BLOCS.md)
- Panneaux (toutes essences, debout, au mur, suspendus) et étagères mesurés contre BDS 1.26.70.3 par les suites
  `panneaux` (42 harnais sur 42) et `etageres` (25 sur 25) : pose, éditeur et texte, cire, teinture et encres,
  cases, mode alimenté, comparateur, clic accroupi, tuile renvoyée au
  chargement du chunk, casse ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Panneaux et étagères »)
- Usage des 436 objets qui ne sont ni des blocs ni des œufs d'apparition mesuré contre BDS 1.26.70.3 par la suite
  `objets` (335 harnais sur 335) : taille des piles, `/give`, ramassage, repas, lancers, pose, clics sur un bloc ou une
  entité ; juke-box et disques par la suite `juke-box` (26 sur 26) ; les 17 sacs et leur contenu (rangé, sorti,
  vidé, jeté, ramassé, gardé à la reconnexion) par la suite `sacs` (16 sur 17) ; le pinceau par la suite `pinceau`
  (8 sur 8). Classement par usage dans `dev-docs/inventaire/objets.toml`, écarts restants (sac brûlé, clés des
  épreuves) :
  [`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Usage des objets »
- Alambic et cartes mesurés contre BDS 1.26.70.3 : les 218 mélanges de l'alambic (suite `alambic`, 14 harnais sur
  14) ; carte vide, carte remplie, image demandée, copie, agrandissement et verrou à la table de cartographie, carte
  dans un cadre (suite `cartes`, 6 sur 6), pixels du terrain non comparés
  ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Alambic » et « Cartes »)
- Arbalète (charge, Tir multiple, Perforation, fusée), trident (Loyauté, Empalement, Impulsion, Canalisation), lance,
  bouclier, capteur de lumière, cible, pupitre et capteurs sculk mesurés contre BDS 1.26.70.3 par les suites `armes`,
  `bouclier` et `capteurs` (35 harnais sur 35). Dégâts d'une flèche entre joueurs comme chez BDS (vitesse × 2 arrondie
  au-dessus, bonus critique tiré au hasard ; suite `fleches-joueurs`, 9 sur 9). Reste l'attaque tournoyante d'Impulsion
  ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Armes, bouclier et capteurs »)
- Tables de butin et échanges mesurés contre BDS 1.26.70.3 : les 212 tables hors blocs tirées 300 fois chacune par
  `/loot` (suites `butin-1` à `butin-8`, 211 tables conformes, le coffre commun du camp abandonné attend la génération
  des camps), et les offres de 20 villageois de chaque métier et du marchand ambulant (suite `echanges`, 14 harnais
  sur 14) : livres enchantés, armures teintes, cartes d'exploration, flèches à effet, paliers. Cartes d'exploration
  centrées sur la structure visée comme chez BDS (suite `cartes`, 22 harnais sur 32 ; restent les camps et les
  chambres d'épreuves) ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Tables de butin et échanges »)
- Chambres d'épreuve mesurées contre BDS 1.26.70.3 (suite `chambres-epreuve`, 16 harnais sur 16) : coffre-fort (clé,
  butin éjecté, joueurs récompensés gardés au redémarrage), générateur d'épreuve (œuf, vagues de mobs, récompense,
  recharge), présage d'épreuve, mode sinistre et générateur d'objet sinistre. Restent le rythme des générateurs
  d'objet sinistres après le premier et les générateurs des chambres générées
  ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Chambres d'épreuve »)
- SetActorData avec flags (BREATHING, HAS_GRAVITY, HAS_COLLISION)
- Mobs : mouvement, apparition, disparition et combat mesurés contre BDS 1.26.66.1 (scénarios
  `bds-capture`), plus le framework `crates/mc-rs-server/src/ai/` (capteurs, comportements, navigation A\*).
  Combat comme BDS : armure des mobs, 10 ticks d'invulnérabilité avec recul, séquence de mort et orbe d'XP,
  zombie (portée, un coup par seconde), son `attack` de douze mobs de mêlée et `angry` du hoglin, du zoglin et du
  piglin barbare (suite `sons-melee`, 11 harnais sur 12), squelette (tir toutes les 3 s), mèche du creeper,
  sorcière, pillard, araignée, slime, enderman, eau, reproduction, inventaire des montures, poussée entre entités,
  villageois (lits, postes, rassemblement, frontières et migration entre villages, zombification et guérison),
  chauve-souris, abeille, perroquet (vols, épaule), vex et allay (réserve, bloc musical). Wither (construction, charge,
  explosions, mi-vie, mort, crânes noirs et bleus), crachat du lama, charges du cavalier zombie, délai de visée de
  l'araignée, effets et enchantements de mouvement (Vitesse des âmes) mesurés contre BDS 1.26.70.3 (suites `wither`,
  `monstres` et `effets`, 25 harnais sur 25). Patrouilles de pillards (capitaine à bannière, suiveurs, règle
  `minecraft:pillager_patrol`, marche) mesurées par les suites `patrouilles`, `patrouilles-apparition` et
  `patrouilles-marche` (9 harnais sur 9). Raids des villages (présage, vagues des trois difficultés, barre et sa portée,
  victoire et Héros du village, défaite, redémarrage pendant une vague) mesurés par les suites `raids`, `raids-facile`,
  `raids-difficile`, `raids-joueur` et `raids-redemarrage` (12 harnais sur 12), sans la condition exacte de l'effet Héros.
  Les quatorze mobs de 1.26.70
  qui manquaient (axolotl, grenouille, têtard, frostbite, parched, happy ghast, nautiles, cube de soufre…) apparaissent
  par `/summon` et par œuf comme chez BDS (suite `entites`, 58 harnais sur 58), sans leurs comportements propres.
  Blaze, ghast et phantom mesurés par la suite `volants-restes` (8 harnais sur 8) ; vol, tirs, flammes et cristaux du dragon de
  l'Ender par la suite `dragon` (5 sur 5), nuages d'effet de la potion persistante et du dragon par la suite `nuages`
  (2 sur 3, l'autre est un écart connu sur les attributs du joueur), perroquet qui suit son maître et monte sur son épaule par la suite
  `perroquet-suivi` (6 sur 6). Reste le chemin de vol du perroquet, droit chez mc-rs et de nœud en nœud chez BDS :
  [`dev-docs/18-MOB-AI.md`](dev-docs/18-MOB-AI.md),
  [`dev-docs/19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](dev-docs/19-MOB-SYSTEM-ETAT-DES-LIEUX.md).

### Bugs connus
- **Gel per-connexion** : RÉSOLU (2026-05-19). Cause = fenêtre reliable RakNet
  wedgée par le paquet Login splitté (`recv.rs::handle_encapsulated` faisait
  `handle_split` avant l'enregistrement reliable). Détails et instrumentation
  conservée : `dev-docs/archive/HANDOFF-FREEZE-BUG.md`.
- **Fly en survival** : probablement résolu par le fix `UPDATE_ABILITIES =
  0xBB` (l'ancien 0x12B était un ID fantôme). Le 2026-10-25, l'UpdateAbilities envoyé à un joueur en survie
  est identique à celui de BDS 1.26.52.3 (hors identifiant d'entité). À reconfirmer si réapparition.
- **Règles de jeu** : envoyées au client (40, comme BDS 1.26.70.3). Celles que le serveur applique sont mesurées contre
  BDS par la suite `survie-regles` (dont `projectilesCanBreakBlocks`, `tntExplosionDropDecay`, `respawnBlocksExplode` et
  `invisibleArmor`, qui n'agit que chez le client) ; `recipesUnlock` et `doLimitedCrafting` par `survie-outils` ;
  restent sans effet `commandBlockOutput`, `commandBlocksEnabled` et `maxCommandChainLength`. Comme chez BDS, les
  règles sont gardées avec le monde (`level.dat.json`) ; les clés de `server.toml` ne fixent que celles d'un monde
  neuf (suite `redemarrage`)
  ([`dev-docs/38-PARITE-BDS.md`](dev-docs/38-PARITE-BDS.md), « Règles de jeu »).
- Écarts restants avec BDS et méthode de comparaison : [`dev-docs/34-BDS-RETRO-INGENIERIE.md`](dev-docs/34-BDS-RETRO-INGENIERIE.md)

## Notes techniques importantes

- Les positions envoyées au client sont la position des **yeux** (pieds + 1.621), pas des pieds (PMMP Human.php getOffsetPosition)
- `blockNetworkIdsAreHashes=false` dans StartGame : les block IDs sont des indices séquentiels dans canonical_block_states.nbt
- TextPacket protocol 924 : `needsTranslation(bool) + category(u8) + type(u8)` (PAS type puis needsTranslation)
- CreativeContent : 2 counts (groups + items), pas 1
- SetActorData : PropertySyncData (2x VarUInt32) AVANT tick, pas après
- UpdateAbilities : bit 19 (VERTICAL_FLY_SPEED) DOIT être dans abilities_set
- BiomeDefinitionList protocol 924 : custom format (2x VarUInt32), PAS du NBT
- Le serveur tourne à 100 TPS (10ms/tick), le game tick à 20 TPS (1 game tick = 5 server ticks)
- Données 1.26.70 (palette, items, créatif, blocs data-driven) : CloudburstData et paquets de BDS 1.26.70.3,
  au format de dragonfly, dans `crates/mc-rs-server/data/` ([`dev-docs/42-PROTOCOL-2259.md`](dev-docs/42-PROTOCOL-2259.md) § 3). Les sous-chunks sont sauvegardés avec des runtime IDs bruts : tout changement
  de palette exige de relancer `generate_block_registry` puis `generate_data_migrations` avec **toutes** les
  palettes héritées (migration appliquée à l'ouverture du monde, marqueur LevelDB `mcrs:palette_fingerprint`)
- Données de cassage (`data/block_break.json`, une entrée par état de la palette) : exportées de PMMP et
  croisées avec BDS par `scripts/pmmp/export_block_break_data.php`, à relancer aussi après tout changement de
  palette. Drops (`data/block_drops_bds.json`) : relevés sur BDS par `bds-capture drops` et
  `scripts/dev/build_bds_drops.py`, à refaire à chaque changement de palette ou de version de BDS (une
  vingtaine de minutes). Détails : [`dev-docs/36-CASSAGE-DE-BLOCS.md`](dev-docs/36-CASSAGE-DE-BLOCS.md)
- Depuis 1.26.50, des blocs vanilla sont « data-driven » : leurs définitions doivent partir dans la liste
  `Block Properties` de StartGame, sinon la palette du client est incomplète et les IDs décalés
- Protocole 2168+ (« Cereal ») : optionnels précédés d'un booléen, variantes taguées par un index
  VarUInt32 ; les optionnels « doubles » de 2168 sont redevenus simples en 2193
- **Depuis 1.26.6x, le vrai client ne se connecte plus qu'en NetherNet** (signalisation HTTP `/v1/join` sur
  le port TCP du serveur, puis WebRTC). Sans NetherNet, mc-rs lui est injoignable
  (écran « Terracotta », `InitialConnection-149` = `UnsupportedTransport`). Les bots, en RakNet, ne le voient
  pas. Avant de demander un essai au vrai client : un bot doit s'être connecté à mc-rs **par le transport du
  client**, et le démarrage de BDS de la même version ne doit afficher aucune erreur de transport.
  Spécification : `.reference/bedrock-protocol-docs/additional_docs/NetherNetOnboardingGuide.md` ; transport de
  mc-rs : [`dev-docs/39-NETHERNET.md`](dev-docs/39-NETHERNET.md).
- **Le vrai client (1.26.45 et suivants) vérifie les contraintes du schéma Mojang, gophertunnel non.** Un bot qui se
  connecte ne prouve rien. Valeur d'énumération hors liste (ex. `BuildPlatform = 0`), `Json::Value` qui
  n'est pas du JSON (ex. géométrie de skin `""`), taille d'image incohérente : écran « Block » (code 90,
  `BadPacket`), sans aucun journal côté client. Pour chaque champ envoyé, lire le JSON Mojang
  (`enum`, `x-runtime-constraint-description`, `minimum`/`maximum`) et le comparer à dragonfly.
  Méthode en cas de « Block » : bisection avec `MCRS_EMPTY_PRESPAWN`, puis comparaison champ par champ.
  Causes déjà trouvées (biomes 4096 cases, BiomeDefinitionList vide, skin, pack) :
  [`dev-docs/31-PROTOCOL-2169.md`](dev-docs/31-PROTOCOL-2169.md) § 5
- **Écran d'erreur du client** : le nombre de `InitialConnection-NNN` est l'indice dans l'énumération Mojang
  `DisconnectFailReason` (90 `BadPacket` = « Block », 148 `MissingStructureData` = « Boat ») ; table complète des
  mots-codes : [`dev-docs/35-CODES-ERREUR-CLIENT.md`](dev-docs/35-CODES-ERREUR-CLIENT.md). Depuis 1.26.50, le
  client exige JigsawStructureData avant StartGame :
  [`dev-docs/34-BDS-RETRO-INGENIERIE.md`](dev-docs/34-BDS-RETRO-INGENIERIE.md) § 7

## Langue du projet

Depuis le 2026-12-17, l'anglais est la langue principale du projet et le français la langue secondaire.

- Messages de commit et descriptions de PR : en anglais, portée comprise (`feat(mobs): …`), typographie anglaise
  (pas d'espace insécable, décimales avec un point). Aucun trailer d'assistant, pas d'octet de contrôle, pas de
  liste à tirets dans le corps.
- Commentaires du code : en anglais pour tout commentaire nouveau ou réécrit. Les anciens passent en anglais au fil
  des modifications, sans campagne de traduction.
- Ce que le public voit en premier est en anglais : description du dépôt GitHub, `README.md`, site de
  documentation. La version française reste à côté (`README.fr.md`, pages françaises du site).
- Les documents internes (`dev-docs/`, ce fichier) restent en français pour l'instant.

## Communication

L'utilisateur parle français. Il veut un serveur qui rivalise avec PocketMine-MP. Toujours se baser sur le code source PMMP pour implémenter. Ne jamais deviner, ne jamais prototyper — faire les choses proprement du premier coup.
