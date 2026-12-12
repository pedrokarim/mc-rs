# Mesures de performance

Les outils qui mesurent la vitesse de MC-RS, seul ou face à BDS et PocketMine-MP. Les chiffres et la méthode :
[`dev-docs/40-PERFORMANCE.md`](../dev-docs/40-PERFORMANCE.md).

## Dans ce dossier

| Dossier | Ce qu'il mesure | Lancer |
|---|---|---|
| [`micro/`](micro/) | Briques isolées : AES-CTR, compression des batchs, variantes NBT, format des sauvegardes joueur, lecture et écriture des paquets. Crate `benchmark` du workspace. | `cargo run --release -p benchmark --bin <nom>` |
| [`servers/`](servers/) | MC-RS, PocketMine-MP et BDS lancés tour à tour sur la même machine : temps de démarrage, mémoire et CPU au repos, latence du ping RakNet. Dernier résultat dans `results.json` et `results.html` (septembre 2026). | `python benchmarks/servers/bench.py` |
| [`genbench/`](genbench/) | Le pack de comportement qui donne `/genbench` à BDS, pour filmer le même trajet sur les deux serveurs (voir plus bas). | installation dans [`genbench/bds_pack/README.md`](genbench/bds_pack/README.md) |

## Ailleurs dans le dépôt

Ces outils mesurent aussi, mais vivent avec le code qu'ils partagent :

- `bds-capture` ([`scripts/dev/bds_capture/`](../scripts/dev/bds_capture/README.md)), le client de test en Go du
  banc de parité : `load` (mc-rs et BDS sous la charge de bots en vol), `genbench` (chargement des chunks
  vu du client, mc-rs contre BDS) et `nethernet` (connexions NetherNet en boucle).
- `/genbench`, commande du serveur (`crates/mc-rs-server/src/gen_bench/`) : génération et envoi des chunks
  pendant qu'un joueur explore ; le relevé va dans `run/genbench/` (JSON et page de courbes).
- `mc-rs-sim` ([`crates/mc-rs-sim/`](../crates/mc-rs-sim/)) : des joueurs simulés qui se connectent en nombre et
  donnent les temps de connexion. Le workflow de release s'en sert pour essayer chaque archive.

## Chargement des chunks, la chaîne complète

1. Sur mc-rs, `/genbench start` mesure le côté serveur pendant le trajet.
2. Sur BDS, le pack de `genbench/bds_pack/` affiche le même compte à rebours et le même chrono pour filmer.
3. `bds-capture genbench` fait passer un bot sur les deux serveurs et compte les chunks reçus : ce sont les
   chiffres de [`dev-docs/40-PERFORMANCE.md`](../dev-docs/40-PERFORMANCE.md).

Les résultats vont dans `run/`, ignoré par git. Rien de ce que produit une mesure ne se commite, sauf un
résultat cité par la documentation.
