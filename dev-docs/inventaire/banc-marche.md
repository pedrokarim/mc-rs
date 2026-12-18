# Suite `marche` du banc de parité : résultats

Rapport de la suite `marche` (joueur à pied mené par le serveur, corrections de type 0), lancée seule par
`bds-capture parity -only marche -report dev-docs/inventaire/banc-marche.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**12 harnais, 12 réussis, 0 échoués.**

### Suite `marche`

Joueur à pied sur une plateforme de pierre, mc-rs avec [movement] simulate_players. Dans les premiers harnais, le bot tient les touches sans bouger (il retombe seulement après une correction, et ses entrées partent aussitôt écrites) : les deux serveurs mènent le joueur et le corrigent, ce qui relève leur simulation. Dans les harnais suivre-*, le bot marche comme le client : aucun des deux ne le corrige. mc-rs passe par RakNet. Fichier : `harnesses/96-marche.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `avant` | joueur | réussi |  |
| `sprint` | joueur | réussi |  |
| `gauche` | joueur | réussi |  |
| `diagonale` | joueur | réussi |  |
| `tape-1` | joueur | réussi |  |
| `tape-2` | joueur | réussi |  |
| `tape-3` | joueur | réussi |  |
| `saut` | joueur | réussi |  |
| `saut-sprint` | joueur | réussi |  |
| `suivre-avant` | joueur | réussi |  |
| `suivre-sprint` | joueur | réussi |  |
| `suivre-diagonale` | joueur | réussi |  |

<!-- parity:fin -->
