# Suite « wither-restes » au banc de parité : résultats

Rapport de la suite `wither-restes` (`harnesses/90-wither-restes.json`), lancée seule par
`bds-capture parity -only wither-restes`. Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md), « Wither ».

Passe du 18 décembre 2026, après le portage des ruées au-dessus de la moitié de la vie. L'arène des harnais `vol`, `vol-loin`, `ruees` et `ruees-sans-cible` est en bedrock : sur la pierre, le crâne bleu perçait le sol sous la vache, qui tombait. BDS ne finit pas toujours sa ruée et ne tire alors plus aucun crâne (une passe sur trois), écart décrit dans [`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](../19-MOB-SYSTEM-ETAT-DES-LIEUX.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 9 réussis, 0 échoués.**

### Suite `wither-restes`

Ce qui manquait au wither : vie en facile et en difficile, vol au-dessus de sa cible, tirs des têtes latérales sans cible, blocs cassés autour de lui après un coup. Même arène que la suite wither, joueur en créatif à 35 blocs. Fichier : `harnesses/90-wither-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `vie-facile` | mobs | réussi |  |
| `vie-difficile` | mobs | réussi |  |
| `vol` | mobs | réussi |  |
| `vol-loin` | mobs | réussi |  |
| `sans-cible` | mobs | réussi |  |
| `sans-cible-long` | mobs | réussi |  |
| `blocs-casses` | mobs | réussi |  |
| `ruees` | mobs | réussi |  |
| `ruees-sans-cible` | mobs | réussi |  |

<!-- parity:fin -->
