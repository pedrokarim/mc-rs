<p align="center">
  <img src="docs/logo-clean.png" alt="MC-RS" width="420">
</p>

<p align="center">
  Serveur Minecraft Bedrock écrit en Rust, comparé en continu au serveur officiel de Mojang.<br>
  Bedrock 1.26.70, protocole 2259. Licence MIT.
</p>

<p align="center">
  <a href="https://pedrokarim.github.io/mc-rs/">Documentation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/pages/install.html">Installation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/pages/configuration.html">Composer sa configuration</a>
</p>

<p align="center">
  <img src="docs/img/map-compare.png" alt="La même graine dans BDS, à gauche, et dans MC-RS, à droite, vue du dessus" width="720">
</p>

MC-RS reprend la logique de PocketMine-MP et la vérifie contre BDS 1.26.66.1, le serveur dédié de Mojang : un
bot joue le même scénario sur les deux serveurs et compare les paquets reçus. Le but suivant est une plateforme de
plugins qui ajoutent objets, blocs, entités et interfaces sans que le joueur installe quoi que ce soit.

## État du serveur

- Connexion du jeu 1.26.6x par NetherNet (WebRTC), et des clients plus anciens par RakNet, sur le même port.
- Génération du monde comme BDS : biomes identiques sur 99,4 % des colonnes, aquifères à 99,6 %, Nether à 98,6 %
  et plus, île centrale de l'End à 100 %. Villages, forts, mines, temples, monuments aux places de BDS.
- Partie de survie des premières bûches au Nether : 98 vérifications sur 107 identiques à BDS.
- Cassage de blocs, objets lâchés relevés sur BDS pour 23 348 états, recettes de BDS, postes de travail, redstone,
  cultures, combat des mobs les plus courants.
- Les 82 commandes de BDS avec leur complétion, dont 76 exécutées, plus 18 commandes propres à MC-RS.
- Plugins Lua 5.4, packs de ressources servis par le serveur, menus Menu Forge.
- Panneau d'administration web, RCON, Query.

Ce qui manque encore (réglages lus mais pas appliqués, collision entre entités, villageois, bastions) :
[feuille de route](https://pedrokarim.github.io/mc-rs/pages/roadmap.html).

L'avancement domaine par domaine, compté sur tout ce que contient BDS (blocs, objets, entités, paquets,
commandes…) : [inventaire](dev-docs/40-INVENTAIRE-BDS.md), et ses barres sur la
[page Présentation](https://pedrokarim.github.io/mc-rs/pages/overview.html#avancement).

## Télécharger

| Système | Dernière version |
|---|---|
| Windows 10 et 11 (x64) | [mc-rs-windows-x64.zip](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-windows-x64.zip) |
| Linux x86_64 (glibc 2.35 et plus) | [mc-rs-linux-x64.tar.gz](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-linux-x64.tar.gz) |

Extraire l'archive, puis lancer `start.bat` (Windows) ou `./start.sh` (Linux). Dans Minecraft, ajouter le
serveur `127.0.0.1`, port `19132`. La notice `LISEZMOI.txt` de l'archive et la page
[Installer et lancer](https://pedrokarim.github.io/mc-rs/pages/install.html) donnent la suite : pare-feu,
réseau local, accès depuis Internet. Les versions et leurs changements sont sur la page
[Releases](https://github.com/pedrokarim/mc-rs/releases).

## Compiler

```sh
cargo build --release
mkdir run
cd run
../target/release/mc-rs-server
```

Au premier lancement, le serveur écrit `server.toml` dans son dossier de travail, puis y garde les mondes, les
journaux et ses bases. Dans ce dépôt, ce dossier est `run/`, ignoré par git. Pour servir les plugins, les packs et
l'export Menu Forge du dépôt :

```toml
[plugins]
directory = "../plugins"

[resource_pack]
directory = "../resource_packs"

[menu_forge]
directory = "../menu_forge/export"
```

Toutes les options : [Configuration](https://pedrokarim.github.io/mc-rs/pages/configuration.html), avec un
formulaire qui écrit le fichier.

## Panneau web

<p align="center">
  <img src="docs/img/web-panel-dashboard.png" alt="Tableau de bord du panneau web" width="48%">
  <img src="docs/img/web-panel-console.png" alt="Console du panneau web" width="48%">
</p>

Désactivé par défaut. `[webui] enabled = true` dans `server.toml`, puis `http://127.0.0.1:8080` : la première
visite crée le compte administrateur. Détails : [Panneau web](https://pedrokarim.github.io/mc-rs/pages/web-panel.html).

## Le dépôt

| Dossier | Contenu |
|---|---|
| `crates/` | Le code : `mc-rs-server` (l'exécutable), réseau (`mc-rs-raknet`, `mc-rs-nethernet`, `mc-rs-crypto`), format (`mc-rs-proto`, `mc-rs-nbt`), `mc-rs-command`, `mc-rs-webui`, `mc-rs-sim` |
| `plugins/`, `resource_packs/`, `menu_forge/` | Plugins, packs et menus livrés en exemple |
| `scripts/` | Import des données du jeu, outils de comparaison avec BDS, construction du site |
| `docs/` | Le site de documentation, publié sur GitHub Pages |
| `dev-docs/` | Notes de développement, une par chantier |

Vérifications avant un commit :

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

## Licence

[MIT](LICENSE). Minecraft est une marque de Mojang ; MC-RS n'est ni affilié à Mojang ni approuvé par Mojang.
