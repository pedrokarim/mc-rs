# Suites `raids` du banc de parité : résultats

Rapport des suites `raids` (présage hors village, raid complet en normal, seuil du titre de la barre, défaite),
`raids-facile` et `raids-difficile` (raid complet dans chaque difficulté), lancées seules par
`bds-capture parity -only raids,raids-facile,raids-difficile`. Méthode et écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Raids ». `scripts/dev/inventory/build_inventory.py` lit ce tableau pour
l'état de la mécanique.

Le 18 décembre 2026, le harnais `marche` (vitesse des pillards en marche) a été lancé seul et sa ligne ajoutée au tableau de la dernière passe complète.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**7 harnais, 6 réussis, 1 échoués.**

### Suite `raids-difficile`

Raid complet en difficulté difficile sur BDS 1.26.70.3 : les cinq vagues du normal, puis 5 pillards, 2 vindicateurs et un évocateur, puis 6 vindicateurs, une sorcière, 2 évocateurs et deux ravageurs montés par un pillard et par un évocateur. Fichier : `harnesses/88-raids-difficile.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `raid-difficile` | raids | réussi |  |

### Suite `raids-facile`

Raid complet en difficulté facile sur BDS 1.26.70.3 : trois vagues, les trois premières du normal, puis la victoire. Fichier : `harnesses/88-raids-facile.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `raid-facile` | raids | réussi |  |

### Suite `raids`

Raids sur un village d'un habitant (un lit, un villageois enfermé dans du verre) sur BDS 1.26.70.3, en difficulté normale : présage de raid gagné dans le village, déclenchement à sa fin, barre du raid, vagues (composition, statistiques, cor), victoire et fête des villageois, défaite et fête des pillards. Chaque harnais finit son raid (victoire, ou défaite en tuant le villageois) pour ne pas le laisser au suivant. Fichier : `harnesses/88-raids.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `hors-village` | raids | réussi |  |
| `raid-normal` | raids | réussi |  |
| `seuil` | raids | réussi |  |
| `defaite` | raids | **échoué** | pillards en fête : 2 valeur(s) chez BDS, 3 chez mc-rs (2 écarts) |
| `marche` | raids | réussi |  |

### Détail des écarts

#### `raids/defaite`

Villageois tué pendant la première vague : barre « %raid.defeat » qui garde son remplissage, sans RaidUpdate, pendant 30 s ; les pillards lèvent le drapeau Celebrating (93) et jouent celebrate.

```text
pillards en fête : 2 valeur(s) chez BDS, 3 chez mc-rs
pillards en fête : seulement chez mc-rs : {"EntityMetadata":{"92":[]}}
```

<!-- parity:fin -->
