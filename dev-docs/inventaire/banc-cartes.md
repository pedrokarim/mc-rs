# Suite `cartes` du banc de parité : résultats

Rapport de la suite `cartes` (carte vide, carte remplie, table de cartographie, cadre), lancée seule par
`bds-capture parity -only cartes`. Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md),
« Cartes ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 6 réussis, 0 échoués.**

### Suite `cartes`

Cartes en survie sur une plateforme de pierre en y = 199 : carte vide utilisée, carte donnée par /give, image demandée par le client (MapInfoRequest), copie, agrandissement et verrou à la table de cartographie, carte posée dans un cadre. Les pixels dessinés ne sont pas comparés (le terrain des deux mondes diffère, et BDS envoie des rectangles partiels) : seulement la présence d'une image, les marqueurs, les objets suivis, l'échelle, l'origine, le verrou et les identifiants des échelles englobantes. La table de cartographie reçoit des CraftRecipeOptional, comme le client : BDS se fige parfois sur un CraftRecipe pour ses recettes multiples. Fichier : `harnesses/78-cartes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `carte-vide` | cartes | réussi |  |
| `give-remplie` | cartes | réussi |  |
| `copie` | cartes | réussi |  |
| `agrandissement` | cartes | réussi |  |
| `verrou` | cartes | réussi |  |
| `cadre` | cartes | réussi |  |

<!-- parity:fin -->
