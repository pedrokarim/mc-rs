<p align="center"><a href="README.md">English</a></p>

<p align="center">
  <img src="docs/logo-clean.png" alt="MC-RS" width="420">
</p>

<p align="center">
  Serveur Minecraft Bedrock écrit en Rust, comparé en continu au serveur officiel de Mojang.<br>
  Bedrock 1.26.70, protocole 2259. Licence MIT.
</p>

<p align="center">
  <a href="https://pedrokarim.github.io/mc-rs/fr/">Documentation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/fr/pages/install.html">Installation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/fr/pages/configuration.html">Composer sa configuration</a>
</p>

<p align="center">
  <img src="docs/img/map-compare.png" alt="La même graine dans BDS, à gauche, et dans MC-RS, à droite, vue du dessus" width="720">
</p>

MC-RS est vérifié contre BDS 1.26.70.3, le serveur dédié de Mojang : un
bot joue le même scénario sur les deux serveurs et compare les paquets reçus. Au 17 décembre 2026, 931 harnais du
banc sur 951 donnent les mêmes paquets, dans les 49 suites dont le dépôt garde un rapport complet. Le but suivant
est une plateforme de plugins qui ajoutent objets, blocs, entités et interfaces sans que le joueur installe quoi
que ce soit.

## État du serveur

- Connexion par NetherNet (WebRTC), le transport du jeu depuis 1.26.60, et par RakNet pour les clients plus anciens,
  sur le même port. Séquence de connexion et inventaire tenu par le serveur comme chez BDS.
- Génération du monde comme BDS : biomes identiques sur 99,4 % des colonnes, aquifères à 99,6 %, Nether à 99,7 %
  et plus, île centrale de l'End à 100 %. Villages, forts, mines, temples, monuments aux places de BDS.
- Partie de survie des premières bûches au Nether : 149 vérifications sur 149 identiques à BDS.
- Cassage de blocs, objets lâchés relevés sur BDS pour 23 511 états sur 25 047, recettes de BDS, postes de
  travail, redstone, cultures, usage des objets, tables de butin et échanges des villageois.
- Mobs mesurés contre BDS : combat, wither, blaze, ghast, phantom, villages, patrouilles et raids.
- Les 82 commandes de BDS avec leur complétion, dont 76 exécutées, plus 19 commandes propres à MC-RS.
- Packs de ressources servis par le serveur, menus Menu Forge. Le système de plugins est refait en WebAssembly.
- Panneau d'administration web, RCON, Query.

Ce qui manque encore (déplacement du joueur simulé par le serveur, chargement par sous-chunks, eau de la génération
qui ne coule pas, blocs de commande) : [feuille de route](https://pedrokarim.github.io/mc-rs/fr/pages/roadmap.html).
Méthode de comparaison et résultats suite par suite : [Parité avec BDS](https://pedrokarim.github.io/mc-rs/fr/pages/parity.html).

L'avancement domaine par domaine, compté sur tout ce que contient BDS (blocs, objets, entités, paquets,
commandes…) : [inventaire](dev-docs/40-INVENTAIRE-BDS.md), et ses barres sur la
[page Présentation](https://pedrokarim.github.io/mc-rs/fr/pages/overview.html#avancement).

## Télécharger

| Système | Dernière version |
|---|---|
| Windows 10 et 11 (x64) | [mc-rs-windows-x64.zip](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-windows-x64.zip) |
| Linux x86_64 (glibc 2.35 et plus) | [mc-rs-linux-x64.tar.gz](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-linux-x64.tar.gz) |

Extraire l'archive, puis lancer `start.bat` (Windows) ou `./start.sh` (Linux). Dans Minecraft, ajouter le
serveur `127.0.0.1`, port `19132`. La notice `LISEZMOI.txt` de l'archive et la page
[Installer et lancer](https://pedrokarim.github.io/mc-rs/fr/pages/install.html) donnent la suite : pare-feu,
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
journaux et ses bases. Dans ce dépôt, ce dossier est `run/`, ignoré par git. Pour servir les packs et l'export
Menu Forge du dépôt :

```toml
[resource_pack]
directory = "../resource_packs"

[menu_forge]
directory = "../menu_forge/export"
```

Toutes les options : [Configuration](https://pedrokarim.github.io/mc-rs/fr/pages/configuration.html), avec un
formulaire qui écrit le fichier.

## Panneau web

<p align="center">
  <img src="docs/img/web-panel-dashboard.png" alt="Tableau de bord du panneau web" width="48%">
  <img src="docs/img/web-panel-console.png" alt="Console du panneau web" width="48%">
</p>

Désactivé par défaut. `[webui] enabled = true` dans `server.toml`, puis `http://127.0.0.1:8080` : la première
visite crée le compte administrateur. Détails : [Panneau web](https://pedrokarim.github.io/mc-rs/fr/pages/web-panel.html).

## Le dépôt

| Dossier | Contenu |
|---|---|
| `crates/` | Le code : `mc-rs-server` (l'exécutable), réseau (`mc-rs-raknet`, `mc-rs-nethernet`, `mc-rs-crypto`), format (`mc-rs-proto`, `mc-rs-nbt`), `mc-rs-command`, `mc-rs-console`, `mc-rs-webui`, `mc-rs-sim` |
| `resource_packs/`, `menu_forge/` | Packs et menus livrés en exemple |
| `plugins/` | Vide en attendant le système de plugins en WebAssembly |
| `scripts/` | Import des données du jeu, outils de comparaison avec BDS, construction du site |
| `docs/` | Le site de documentation, publié sur GitHub Pages |
| `dev-docs/` | Notes de développement, une par chantier |

Vérifications avant un commit :

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

## Remerciements

Une grande partie de la logique du serveur s'inspire de PocketMine-MP, notre référence principale pour le
traitement des paquets et des inventaires. Merci à Shoghi Cervantes de l'avoir créé et à l'équipe PMMP menée par
dktapps de le faire vivre.

D'autres projets ont servi de références au fil du travail :

- [bedrock-protocol-docs](https://github.com/Mojang/bedrock-protocol-docs) et
  [bedrock-samples](https://github.com/Mojang/bedrock-samples) de Mojang : schémas des paquets et données du jeu.
- [gophertunnel](https://github.com/Sandertv/gophertunnel) : formats des paquets après 1.26.30, et client du banc
  de comparaison.
- [dragonfly](https://github.com/df-mc/dragonfly), [CloudburstProtocol](https://github.com/CloudburstMC/Protocol)
  et [CloudburstData](https://github.com/CloudburstMC/Data).
- [Allay](https://github.com/AllayMC/Allay), [Nukkit](https://github.com/CloudburstMC/Nukkit) et
  [deepslate](https://github.com/misode/deepslate).

## Licence

[MIT](LICENSE). Minecraft est une marque de Mojang ; MC-RS n'est ni affilié à Mojang ni approuvé par Mojang.
