# Suite `ramassage` du banc de parité : résultats

Rapport de la suite `ramassage` (portée du ramassage des objets au sol), lancée seule par
`bds-capture parity -only ramassage -report dev-docs/inventaire/banc-ramassage.md`. Méthode et écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Usage des objets ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**2 harnais, 2 réussis, 0 échoués.**

### Suite `ramassage`

Portée du ramassage des objets au sol (BDS 1.26.70.3) : un bloc de terre jeté devant le joueur retombe vers (0,5 ; 200 ; 3,1), puis le joueur est posé plus ou moins loin de lui, sur une plateforme de pierre en y = 199. Mesure la boîte de ramassage, celle du joueur élargie d'un bloc à l'horizontale (1,425 bloc entre le centre du joueur et celui de l'objet). Fichier : `harnesses/95-ramassage.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `portee-hors` | objets | réussi |  |
| `portee-dans` | objets | réussi |  |

<!-- parity:fin -->
