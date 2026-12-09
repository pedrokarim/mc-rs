---
name: update-protocol
description: Vérifier si le protocole Minecraft Bedrock de mc-rs doit monter de version et, si oui, faire toute la montée (constantes, paquets, données de jeu, vérifications). À utiliser quand l'utilisateur parle d'une nouvelle version de Bedrock, de mettre à jour le protocole, ou quand le client refuse la connexion pour cause de version.
---

# Monter de protocole

Procédure complète et leçons déjà payées : `dev-docs/31-PROTOCOL-2169.md` et la dernière montée,
`dev-docs/42-PROTOCOL-2259.md`. Les lire toutes les deux avant de commencer.

1. Version actuelle : `CURRENT_PROTOCOL` et `MINECRAFT_VERSION` dans `crates/mc-rs-proto/src/lib.rs`,
   source unique pour le serveur, le MOTD, le query, StartGame, la pile de packs et le simulateur.

2. Dernière version publiée : lancer d'abord le skill `update-refs`. PocketMine-MP n'est plus maintenu
   depuis le 2026-07-09 (il s'arrête au protocole 1001), donc on part de `.reference/bedrock-protocol-docs` :
   - les tags de release sont `git tag | grep -v preview` (une preview n'est jamais une cible) ;
   - le protocole d'un tag est `x-protocol-version` dans n'importe quel `json/*.json` de ce tag ;
   - les changelogs sont dans `legacy_changelogs/changelog_<protocole>_*.md`.

   Recouper avec gophertunnel (`git show origin/master:minecraft/protocol/info.go` ; ne pas faire de
   pull dans le dépôt local, il contient des modifications personnelles) et avec les codecs de
   CloudburstProtocol (`vNNNN/`).

3. Comparer : si les versions sont égales, dire « Le serveur est déjà à jour (protocole XXX,
   version X.X.X) » et s'arrêter.

4. Monter les constantes :
   - `CURRENT_PROTOCOL` et `MINECRAFT_VERSION` dans `crates/mc-rs-proto/src/lib.rs` ;
   - les littéraux de `crates/mc-rs-raknet/src/motd.rs` (Default et test) et de
     `crates/mc-rs-raknet/src/protocol/offline.rs` (tests) : raknet ne dépend pas de proto ;
   - la ligne du protocole dans `AGENTS.md`.

5. Porter les changements de format : lister les paquets modifiés à partir du changelog Mojang, de la
   liste `updateSerializer` de `Bedrock_vNNNN.java` chez Cloudburst et du diff de gophertunnel entre les
   deux tags. Comparer notre code directement au format cible (ne jamais supposer que notre code
   correspond à la version précédente).

6. Données de jeu : vérifier si la palette de blocs ou la table d'items a changé (dragonfly
   `server/world/block_states.nbt`, `vanilla_items.nbt`, `server/item/creative/creative_items.nbt`).
   Si dragonfly n'a pas encore publié la version : `scripts/dev/import_bds_game_data.py` reprend la palette
   et les blocs data-driven de CloudburstData, les items et le créatif d'une capture de BDS
   (`dev-docs/42-PROTOCOL-2259.md` § 3) ; l'essayer d'abord sur la version précédente.
   - Palette changée : l'importer, lancer `generate_block_registry`, puis relancer
     `generate_data_migrations` avec toutes les palettes héritées (`--palette <libellé>=<fichier>`,
     chaque migration vise directement la palette actuelle), le schéma de mise à niveau des blocs de la
     nouvelle version (`--block-schema`, df-mc/worldupgrader `blockupgrader/schemas/`, seuls les
     `addedProperties` sont gérés) et une table d'items par version de sauvegarde joueur
     (`--items <version>,<libellé>,<premier schéma d'items>=<fichier>`) ; monter
     `CURRENT_PLAYER_DATA_VERSION`. Commande exacte : `dev-docs/42-PROTOCOL-2259.md` § 3.2.
   - Vérifier aussi dragonfly `server/world/data_driven_blocks.nbt` (blocs vanilla data-driven envoyés
     dans StartGame).
   - Réexporter les données de cassage (une entrée par état de la palette) avec le PHP de PMMP :
     `.reference/PocketMine-MP/bin/php/php.exe -d memory_limit=4G scripts/pmmp/export_block_break_data.php`
     (il faut un dump BDS d'Allay de la même palette ; voir `dev-docs/36-CASSAGE-DE-BLOCS.md`).
   - Refaire le relevé des drops avec la version de BDS correspondante et reconstruire
     `data/block_drops_bds.json` (`scripts/dev/plan_bds_drops.py`, `bds-capture drops`,
     `scripts/dev/build_bds_drops.py` ; chaîne exacte dans `dev-docs/36-CASSAGE-DE-BLOCS.md` § 2 bis,
     une vingtaine de minutes).

7. Vérifier :
   - Vérifier d'abord que le vrai client peut joindre le serveur : les bots se connectent en RakNet sans
     passer par la liste de serveurs et ne voient pas ce blocage. Lancer une copie de BDS de la nouvelle
     version avec ses réglages par défaut et lire son démarrage : transport par défaut (`transport=` dans
     `server.properties`) et toute ligne `ERROR` sur le transport ou la connexion des joueurs. BDS
     1.26.66.1 refuse RakNet (« NetherNet is the only supported transport type »).
   - Le transport que BDS impose est celui du vrai client : mc-rs doit le servir, et un bot doit se
     connecter à mc-rs par ce transport (`bds-capture -network nethernet`). Sinon, s'arrêter et le dire
     avant d'annoncer la montée comme prête à essayer. Lire aussi le changelog Mojang de la version pour
     tout changement de transport, de liste de serveurs ou de ping (`additional_docs/`, `developer_notes/`).
   - Puis `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`,
   puis un essai réel : le serveur (skill `launch`) et
   `mc-rs-sim --players 3 --behavior active --webui off`, puis `--mode probe`. Un bot qui se connecte
   ne prouve pas que le vrai client accepte les paquets (voir `AGENTS.md`, notes techniques).

9. Rendre compte à l'utilisateur, en français : ancienne et nouvelle version, fichiers modifiés,
   changements cassants, tests, désaccords entre références qui demandent un essai avec le vrai client.
   Proposer le skill `restart` pour essayer.
