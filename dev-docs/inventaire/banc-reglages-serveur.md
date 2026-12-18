# Suites `reglages-serveur` et `reglages-serveur-2` du banc de parité : résultats

Rapport des deux suites des réglages de `server.properties`, dont chacune change quelques réglages chez les deux
serveurs, écrit par
`scripts\dev\bds_capture\bds-capture.exe parity -only reglages-serveur,reglages-serveur-2 -report
dev-docs/inventaire/banc-reglages-serveur.md`. Méthode et tableau des réglages : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md),
« Joueur et administration », réglages de `server.properties`.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**8 harnais, 8 réussis, 0 échoués.**

### Suite `reglages-serveur-2`

Chat désactivé (chat-restriction Disabled de BDS, chat_restriction = "disabled" de mc-rs) pour un joueur qui n'est pas opérateur, et distance de simulation 12. Fichier : `harnesses/99-reglages-serveur-2.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `startgame` | serveur | réussi |  |
| `chat-desactive` | serveur | réussi |  |
| `chat-desactive-operateur` | serveur | réussi |  |

### Suite `reglages-serveur`

Réglages de server.properties hors de leur valeur par défaut, chez BDS et dans server.toml de mc-rs : force-gamemode, tick-distance 6, chat-restriction Dropped, disable-player-interaction, disable-custom-skins, disable-persona, texturepack-required et compression-threshold 256. Fichier : `harnesses/99-reglages-serveur.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `startgame` | serveur | réussi |  |
| `reseau-et-packs` | serveur | réussi |  |
| `skins` | serveur | réussi |  |
| `chat-restreint` | serveur | réussi |  |
| `mode-force` | serveur | réussi |  |

<!-- parity:fin -->
