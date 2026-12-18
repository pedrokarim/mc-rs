# Versions de MC-RS

Règles de numérotation du serveur et journal des versions publiées. La version de MC-RS est distincte de la
version du protocole Bedrock (`CURRENT_PROTOCOL`) et de celle de Minecraft (`MINECRAFT_VERSION`) qu'il sert :
le journal donne les deux à chaque version.

## 1. Format

`MAJEUR.MINEUR.CORRECTIF`, selon [Semantic Versioning 2.0.0](https://semver.org/lang/fr/).

MC-RS est en bêta : le majeur reste à 0. Le passage à 1.0.0 marque la première grosse release ; c'est une
décision de Karim, jamais la conséquence d'une règle de ce document.

## 2. Quel chiffre monter

Une release monte d'un seul cran, quel que soit le nombre de changements qu'elle contient.

| La release contient | Nouvelle version |
|---|---|
| au moins une nouveauté (commit `feat`), une montée de protocole Bedrock ou un changement cassant | MINEUR + 1, CORRECTIF à 0 (0.13.4 devient 0.14.0) |
| seulement des corrections (`fix`, `perf`) | CORRECTIF + 1 (0.13.0 devient 0.13.1) |
| seulement de la documentation, des tests, du refactoring ou des outils de développement (`scripts/`, `bds-capture`) | pas de release |

Est cassant tout ce qui oblige un utilisateur du serveur à agir ou lui fait perdre quelque chose :

- une montée de protocole (les clients de l'ancienne version sont refusés) ;
- un changement de palette qui migre les mondes à l'ouverture, ou une nouvelle version des sauvegardes de joueurs
  (`CURRENT_PLAYER_DATA_VERSION`) ;
- une clé de `server.toml` renommée, retirée ou dont la valeur par défaut change ;
- un changement de l'API des plugins, du format des packs servis ou de l'export Menu Forge.

Avant 1.0.0, un changement cassant monte le mineur, comme le prévoit Semantic Versioning pour les versions 0.x.
Il est toujours écrit dans le journal, sous « Changements cassants ».

## 3. Source unique

La version est écrite à un seul endroit : `version` dans `[workspace.package]` du `Cargo.toml` racine. Chaque
crate la reprend par `version.workspace = true` ; ne jamais écrire de numéro dans le `Cargo.toml` d'une crate.

Le serveur la lit par `env!("CARGO_PKG_VERSION")` : commande `/version`, réponse au Query (`server_engine`,
« MC-RS 0.13.0 ») et console du terminal.

## 4. Faire une release

Une release se fait quand Karim la demande, ou à la fin d'un chantier quand il le valide.

1. Lister ce qui a changé depuis la release précédente :
   `git log v<précédente>..HEAD --format=%s`. Le type des commits (`feat`, `fix`, `docs`…) et les
   changements cassants donnent le chiffre à monter (§ 2).
2. Écrire le nouveau numéro dans `Cargo.toml` (`[workspace.package]`), puis
   `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo build --release && cargo test --workspace` :
   la compilation met `Cargo.lock` à jour.
3. Ajouter l'entrée de la version en tête du journal (§ 6) : date, protocole et version de Minecraft,
   nouveautés, corrections, changements cassants. Une ligne par changement visible ; les commits de
   documentation et de test n'y figurent pas.
4. Commiter (`chore(version): 0.14.0`), poser un tag annoté sur ce commit
   (`git tag -a v0.14.0 -m "MC-RS 0.14.0"`), pousser `main` puis le tag (`git push origin v0.14.0`).
5. Le tag lance `.github/workflows/release.yml` : le serveur est compilé pour Windows et pour Linux, chaque
   archive est essayée (premier démarrage, un joueur simulé entre en jeu, arrêt par `stop`), puis la release
   GitHub est publiée avec les deux archives, leurs empreintes SHA-256 et le texte de
   `scripts/release/release_info.py notes` (téléchargement, démarrage, entrée du journal). Le workflow refuse
   un tag différent de la version du `Cargo.toml`. Vérifier la release sur GitHub une fois le workflow fini.

L'archive contient l'exécutable, `start.bat` ou `start.sh`, la notice `LISEZMOI.txt`, la licence, les packs
de `resource_packs/` et l'export Menu Forge : `scripts/release/package.sh`, qui
s'utilise aussi à la main pour essayer une archive avant de poser le tag. Les archives s'appellent
`mc-rs-windows-x64.zip` et `mc-rs-linux-x64.tar.gz`, sans numéro de version : les boutons de téléchargement du
site de documentation pointent sur `releases/latest/download/<archive>`, que GitHub dirige vers la dernière
release publiée. Le dossier contenu dans l'archive, lui, porte la version (`mc-rs-0.13.0-windows-x64/`).

## 5. Versions reconstituées avant 2026-12-09

Avant ce document, rien n'avait été publié : 811 commits, aucun tag, toutes les crates en 0.1.0. Pour partir
d'un numéro qui reflète le travail fait, l'historique a été découpé en jalons, avec la règle du § 2 : chaque
jalon ajoute des nouveautés, donc monte le mineur. Les corrections faites entre deux jalons sont comptées dans
le jalon qui les précède. Le tag de chaque version (`v0.1.0` à `v0.12.0`, posés le 2026-12-10) désigne le dernier commit du jalon,
juste avant le premier commit du suivant ; `v0.13.0` désigne le commit de la première release publiée.

| Version | Premier commit | Contenu | Protocole |
|---|---|---|---|
| 0.1.0 | 2026-02-24 `ed51407` | Première tentative, archivée le 2026-03-05 puis supprimée le 2026-05-28 | 766, puis 924 |
| 0.2.0 | 2026-03-22 `b35e40c` | Réécriture d'après PocketMine-MP : connexion chiffrée, terrain, biomes, chat, commandes | 924, puis 944 (1.26.10) le 2026-03-25 |
| 0.3.0 | 2026-04-13 `9d1cf00` | Inventaires, combat, portage de modules de PMMP (mobs, redstone, structures, biomes) | 944 |
| 0.4.0 | 2026-04-22 `3a4233b` | Panneau web d'administration, RCON, Query, packs de ressources, plugins Lua | 944 |
| 0.5.0 | 2026-05-19 `48c9595` | Fin du gel par connexion de RakNet | 975 (1.26.20) |
| 0.6.0 | 2026-05-28 `f74037a` | Générateur de terrain moderne (density functions), IA des mobs, ancien code supprimé | 975 |
| 0.7.0 | 2026-06-07 `23df837` | Nether et End : plusieurs mondes, portails, combat contre le dragon | 975 |
| 0.8.0 | 2026-07-08 `38cb5fa` | Simulateur de joueurs (`mc-rs-sim`) | 975, puis 1001 (1.26.30) le même jour |
| 0.9.0 | 2026-09-10 `b1060ec` | Migration des mondes et des inventaires, Menu Forge | 2169 (1.26.45) |
| 0.10.0 | 2026-10-25 `749087b` | Observation de BDS, cassage de blocs de PMMP, recettes et drops de BDS | 2193 (1.26.51) |
| 0.11.0 | 2026-12-04 `429c4e3` | Campagne de parité avec BDS : redstone, structures, commandes, mobs, banc de parité | 2225 (1.26.60 à 1.26.66) |
| 0.12.0 | 2026-12-05 `9dc192d` | NetherNet : le client 1.26.6x peut se connecter | 2225 |
| 0.13.0 | 2026-12-09 `768f3b3` | Console interactive du terminal | 2259 (1.26.70) |

## 6. Journal des versions

### Prochaine version (pas encore publiée)

Changements cassants :

- les plugins Lua ne sont plus chargés, la section `[plugins]` de `server.toml` est ignorée : les plugins sont refaits
  en WebAssembly ([`plugins/`](plugins/README.md)).

### 0.13.0 – 2026-12-10

Protocole 2259, Minecraft 1.26.70. Première version publiée, avec des archives à télécharger.

Nouveautés :

- console interactive du terminal : saisie fixe en bas, complétion, barre d'état
  ([`41-CONSOLE-INTERACTIVE.md`](41-CONSOLE-INTERACTIVE.md)) ;
- protocole 2259 : palette 1.26.70 (28 blocs), items, inventaire créatif, recettes et drops relevés sur BDS
  1.26.70.3 ([`42-PROTOCOL-2259.md`](42-PROTOCOL-2259.md)) ;
- archives Windows et Linux, avec scripts de lancement et notice (`LISEZMOI.txt`) ;
- un nouveau serveur génère son monde avec le générateur `noise`, le terrain de BDS (avant : l'ancien
  générateur `normal`). Un `server.toml` existant garde son réglage.

Corrections :

- l'ancien générateur trouve ses structures (fossiles, épaves…) dans l'exécutable ; il les lisait dans le
  dossier du code source, absent de la machine d'un joueur.

Changements cassants :

- seul le client 1.26.70 est accepté ; les versions 1.26.60 à 1.26.66 sont refusées ;
- les mondes 1.26.60 sont migrés à l'ouverture (les 4 états de `disc_press` deviennent de l'air) ;
  les sauvegardes de joueurs passent en version 4.
