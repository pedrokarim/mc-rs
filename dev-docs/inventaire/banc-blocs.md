# Suite `blocs` du banc de parité : résultats

Rapport de la suite `blocs` (pose et casse de terre et de pierre), lancée seule, écrit par
`scripts\dev\bds_capture\bds-capture.exe parity -only blocs -report dev-docs/inventaire/banc-blocs.md`. Méthode et
écarts commentés : [`36-CASSAGE-DE-BLOCS.md`](../36-CASSAGE-DE-BLOCS.md). Ce rapport remplace, pour cette suite, le
lancement global gardé dans le document 38.

Le 18 décembre 2026 (branche `chantier/joueur-restes` sur `main` cbc6bd45, BDS 1.26.70.3), relevé de BDS neuf : les
5 harnais passent, `casse-terre-main-nue` compris, qui échouait au lancement global (BDS renvoie les blocs autour
d'une destruction prédite, porté depuis dans `connection/block_breaking.rs`).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**5 harnais, 5 réussis, 0 échoués.**

### Suite `blocs`

Pose et cassage de blocs par le joueur en survie, sur une plateforme de pierre en y = 199. Fichier : `harnesses/04-blocs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `pose-terre` | blocs | réussi |  |
| `casse-terre-main-nue` | blocs | réussi |  |
| `casse-pierre-pioche` | blocs | réussi |  |
| `casse-pierre-main-nue` | blocs | réussi |  |
| `casse-creatif` | blocs | réussi |  |

<!-- parity:fin -->
