# Suite `survie-regles` du banc de parité : résultats

Rapport de la suite `survie-regles` (règles de jeu), lancée seule, écrit par
`scripts\dev\bds_capture\bds-capture.exe parity -only survie-regles -report dev-docs/inventaire/banc-survie-regles.md`.
Méthode et tableau des règles mesurées : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Règles de jeu ». Ce rapport
remplace, pour cette suite, le lancement global du 13 décembre gardé dans le document 38, qui n'a pas le harnais
`sans-drops-infeste` ajouté le 17 décembre.

Le 18 décembre 2026 (branche `chantier/joueur-restes` sur `main` bab6e46b, BDS 1.26.70.3), la suite a tourné en trois
passes de 12 harnais (`-only` avec la liste des harnais, chaque passe sous 10 minutes), fusionnées ici dans l'ordre
de la suite. `armure-visible` et `armure-invisible`, qui échouaient le 13 décembre, passent.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**36 harnais, 36 réussis, 0 échoués.**

### Suite `survie-regles`

Règles de jeu mesurées contre BDS : chaque harnais change une règle depuis la console, joue l'action qu'elle gouverne et remet la valeur par défaut. Fichier : `harnesses/40-survie-regles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `regles-du-client` | regles | réussi |  |
| `gamerule-joueur` | regles | réussi |  |
| `commandes-muettes` | regles | réussi |  |
| `jour-fige` | regles | réussi |  |
| `sans-apparition` | regles | réussi |  |
| `sans-chute` | regles | réussi |  |
| `sans-regeneration` | regles | réussi |  |
| `sans-feu` | regles | réussi |  |
| `sans-noyade` | regles | réussi |  |
| `gel` | regles | réussi |  |
| `sans-gel` | regles | réussi |  |
| `garde-inventaire` | regles | réussi |  |
| `sans-message-de-mort` | regles | réussi |  |
| `reapparition-immediate` | regles | réussi |  |
| `rayon-zero` | regles | réussi |  |
| `rayon-deux` | regles | réussi |  |
| `sans-drops-de-blocs` | regles | réussi |  |
| `sans-drops-infeste` | regles | réussi |  |
| `sans-butin` | regles | réussi |  |
| `kill-wagonnet` | regles | réussi |  |
| `tnt-inerte` | regles | réussi |  |
| `feu-sans-tick` | regles | réussi |  |
| `creeper-sans-degats` | regles | réussi |  |
| `sans-pvp` | regles | réussi |  |
| `projectiles-cassent` | regles | réussi |  |
| `projectiles-sans-casse` | regles | réussi |  |
| `tnt-sans-decroissance` | regles | réussi |  |
| `tnt-decroissance` | regles | réussi |  |
| `creeper-decroissance` | regles | réussi |  |
| `ancre-explose` | regles | réussi |  |
| `ancre-inerte` | regles | réussi |  |
| `lit-nether` | regles | réussi |  |
| `armure-visible` | regles | réussi |  |
| `armure-invisible` | regles | réussi |  |
| `distributeur-projectiles` | regles | réussi |  |
| `ancre-nether` | regles | réussi |  |

<!-- parity:fin -->
