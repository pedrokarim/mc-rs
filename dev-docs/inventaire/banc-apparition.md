# Suites `apparition-*` du banc de parité : résultats

Rapport des 26 sites joués le 22 décembre 2026 au soir (BDS 1.26.70.3, 60 s par site, mobs retirés chaque seconde), en
cinq passes et un tour de reprise. Les sites `taiga`, `mesa`, `ocean`, `warm-ocean` et `hell` portent le résultat de la
reprise, après deux corrections (position d’annonce des mobs naturels, piglin zombifié toujours seul) ; les 21 autres
datent d’avant ces corrections. La disparition des groupes montés, corrigée après toutes les passes, n’a que des tests unitaires. « Réussi » veut dire : aucun écart au seuil de 2e-5 par test, avec une seule passe par site.
« Trop peu de groupes » veut dire que le site ne permet pas de conclure. Les suites `apparition-plage`,
`apparition-debut-*` et celles sans retrait des mobs n’ont pas été rejouées. Méthode et écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Apparition naturelle ».

Tableau et `apparition.json` écrits par `scripts/dev/spawn_report.py`, lus par `scripts/dev/inventory/build_inventory.py`
pour l’état des règles d’apparition.

<!-- parity:début (écrit par spawn_report.py, ne pas modifier à la main) -->

**26 harnais, 16 réussis, 10 échoués.**

### Suite `apparition-nuit`

Fichier : `harnesses/87-apparition-nuit.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `plains` | apparition | réussi |  |
| `desert` | apparition | échoué | trop peu de groupes pour conclure : BDS 33, mc-rs 37, il en faut 40 |
| `swampland` | apparition | réussi |  |
| `mangrove-swamp` | apparition | échoué | trop peu de groupes pour conclure : BDS 64, mc-rs 37, il en faut 40 |
| `ice-plains` | apparition | réussi |  |
| `frozen-ocean` | apparition | échoué | débit : BDS 1.27 groupes/s, mc-rs 2.52 (p = 7.2e-07) ; drowned sur minecraft:stone : BDS 11 tirages sur 76, mc-rs 0 sur 151 (p = 5.9e-06) |
| `ocean` | apparition | réussi |  |
| `river` | apparition | réussi |  |

### Suite `apparition-jour`

Fichier : `harnesses/87-apparition-jour.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `plains` | apparition | réussi |  |
| `savanna-plateau` | apparition | réussi |  |
| `mesa` | apparition | réussi |  |
| `taiga` | apparition | réussi |  |
| `cold-taiga` | apparition | réussi |  |
| `jungle` | apparition | réussi |  |

### Suite `apparition-jour-2`

Fichier : `harnesses/87-apparition-jour-2.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `meadow` | apparition | réussi |  |
| `mushroom-island` | apparition | réussi |  |
| `warm-ocean` | apparition | réussi |  |

### Suite `apparition-grottes`

Fichier : `harnesses/87-apparition-grottes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `lush-caves` | apparition | échoué | trop peu de groupes pour conclure : BDS 22, mc-rs 57, il en faut 40 |
| `dripstone-caves` | apparition | échoué | trop peu de groupes pour conclure : BDS 37, mc-rs 50, il en faut 40 |
| `sulfur-caves` | apparition | échoué | trop peu de groupes pour conclure : BDS 50, mc-rs 28, il en faut 40 |
| `ice-caves` | apparition | échoué | trop peu de groupes pour conclure : BDS 28, mc-rs 34, il en faut 40 |

### Suite `apparition-dimensions`

Fichier : `harnesses/87-apparition-dimensions.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `hell` | apparition | réussi |  |
| `soulsand-valley` | apparition | échoué | place dans le bloc 0.00 0.00 : BDS 20 tirages sur 92, mc-rs 0 sur 76 (p = 9.1e-06) ; taille du groupe zombie_pigman : moyenne BDS 1 (17 valeurs, de 1 à 1), mc-rs 2.42 (12 valeurs, de 2 à 4) |
| `crimson-forest` | apparition | échoué | trop peu de groupes pour conclure : BDS 42, mc-rs 37, il en faut 40 |
| `warped-forest` | apparition | réussi |  |
| `the-end` | apparition | échoué | débit : BDS 2.62 groupes/s, mc-rs 1.25 (p = 7.8e-08) ; place dans le bloc 0.49 0.49 : BDS 61 tirages sur 157, mc-rs 75 sur 75 (p = 5.8e-08) ; taille du groupe enderman : moyenne BDS 1.41 (157 valeurs, de 1 à 4), mc-rs 3.52 (75 valeurs, de 2 à 4) |

<!-- parity:fin -->
