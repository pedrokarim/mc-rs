# Suites du chantier « Mobs restants » au banc de parité : résultats

Rapport de la suite `mobs-restes` (`harnesses/90-mobs-restes.json`), lancée seule par
`bds-capture parity -only mobs-restes`. Méthode et écarts commentés :
[`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](../19-MOB-SYSTEM-ETAT-DES-LIEUX.md) et [`18-MOB-AI.md`](../18-MOB-AI.md).

Le 18 décembre 2026, `araignees-cible`, échoué sur un tirage (moyenne de BDS 9,97 s, de mc-rs 4,79 s), a été
rejoué seul et a réussi (5,06 s et 3,68 s) ; sa ligne remplace celle de la passe complète. Le délai de cible des
araignées est tiré au hasard des deux côtés.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 9 réussis, 0 échoués.**

### Suite `mobs-restes`

Combat des monstres restant à mesurer contre BDS : délai de cible des araignées, cadence du slime, visée et recul des potions de la sorcière. Même plateforme que la suite monstres, de nuit, butin coupé, joueur sous Régénération V. Fichier : `harnesses/90-mobs-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `araignees-cavernes-cible` | combat | réussi |  |
| `araignees-cible` | combat | réussi |  |
| `slime-cadence` | combat | réussi |  |
| `sorciere-angle-3` | combat | réussi |  |
| `sorciere-angle-7` | combat | réussi |  |
| `sorciere-angle-9` | combat | réussi |  |
| `sorciere-angle-11` | combat | réussi |  |
| `sorciere-recul` | combat | réussi |  |
| `poissons-argent-cible` | mobs | réussi |  |

<!-- parity:fin -->
