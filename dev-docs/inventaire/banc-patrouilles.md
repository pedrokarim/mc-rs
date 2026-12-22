# Suites `patrouilles` du banc de parité : résultats

Rapport des suites `patrouilles` (capitaines et suiveurs invoqués avec les événements de leur définition),
`patrouilles-apparition` (patrouilles lancées par la règle `minecraft:pillager_patrol`) et `patrouilles-marche` (marche du
capitaine et de ses suiveurs pendant 40 s), lancées par `bds-capture parity -only` le 22 décembre 2026. Méthode et écarts
commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Patrouilles de pillards ».
`scripts/dev/inventory/build_inventory.py` lit ce tableau pour l'état de la règle d'apparition et de la mécanique.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 9 réussis, 0 échoués.**

### Suite `patrouilles-apparition`

Patrouilles de pillards sur BDS 1.26.70.3, lancées par une copie de la condition « normal » de la règle minecraft:pillager_patrol (événement pillager_patrols_event, délai, groupe avec capitaine). Le pack de la suite la porte sous l'identifiant minecraft:pillager, délai ramené à 2 s, chance à 100 et âge du monde à 0 : BDS ignore une règle minecraft:pillager_patrol venue d'un pack, et le minuteur minecraft:pillager_patrol_normal reste celui de la règle du jeu (10 minutes), d'où l'identifiant de délai propre à la suite. Fichier : `harnesses/88-patrouilles-apparition.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `patrouille-nuit` | patrouilles | réussi |  |
| `patrouille-jour` | patrouilles | réussi |  |
| `patrouille-evenement-coupe` | patrouilles | réussi |  |

### Suite `patrouilles-marche`

Marche d'une patrouille de pillards sur BDS 1.26.70.3 : capitaine vers un bloc lointain (move_to_random_block, 512 blocs) et ses trois suiveurs (follow_target_leader). Monde plat, joueur en créatif. Fichier : `harnesses/88-patrouilles-marche.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `marche-1` | raids | réussi |  |
| `marche-2` | raids | réussi |  |

### Suite `patrouilles`

Capitaines et suiveurs des pillards et des vindicateurs sur BDS 1.26.70.3, invoqués avec les événements de leur définition : variante, drapeau de capitaine, bannière sur la poitrine, arme, butin à la mort. L'apparition des patrouilles est dans la suite patrouilles-apparition. Fichier : `harnesses/88-patrouilles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `capitaine-pillard` | patrouilles | réussi |  |
| `suiveur-pillard` | patrouilles | réussi |  |
| `capitaine-vindicateur` | patrouilles | réussi |  |
| `capitaine-butin` | patrouilles | réussi |  |

<!-- parity:fin -->
