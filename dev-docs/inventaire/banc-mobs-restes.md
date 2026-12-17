# Suites du chantier « Mobs restants » au banc de parité : résultats

Rapport de la suite `mobs-restes` (`harnesses/90-mobs-restes.json`), lancée seule par
`bds-capture parity -only mobs-restes`. Méthode et écarts commentés :
[`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](../19-MOB-SYSTEM-ETAT-DES-LIEUX.md) et [`18-MOB-AI.md`](../18-MOB-AI.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**8 harnais, 7 réussis, 1 échoués.**

### Suite `mobs-restes`

Combat des monstres restant à mesurer contre BDS : délai de cible des araignées, cadence du slime, visée et recul des potions de la sorcière. Même plateforme que la suite monstres, de nuit, butin coupé, joueur sous Régénération V. Fichier : `harnesses/90-mobs-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `araignees-cavernes-cible` | combat | réussi |  |
| `araignees-cible` | combat | réussi |  |
| `slime-cadence` | combat | **échoué** | Mouvement du joueur : après chaque coup, BDS fait reculer le joueur lui-même (CorrectPlayerMovePrediction) et le slime, repoussé plus tôt, touche moins souvent (5 ou 6 coups) ; mc-rs laisse le joueur où son client le met et le slime touche 9 fois. Saut, contact à 0,15 bloc, son et absence d'ARM_SWING sont comme chez BDS. coups reçus : [0] : BDS = 6, mc-rs = 9 |
| `sorciere-angle-3` | combat | réussi |  |
| `sorciere-angle-7` | combat | réussi |  |
| `sorciere-angle-9` | combat | réussi |  |
| `sorciere-angle-11` | combat | réussi |  |
| `sorciere-recul` | combat | réussi |  |

### Détail des écarts

#### `mobs-restes/slime-cadence`

Mur de verre derrière le joueur (x = −1), qui ne peut pas reculer sous les coups ; slime moyen (spawn_medium) invoqué à 3 blocs, de nuit, pendant 12 s. Le slime bondit vers le joueur, le touche ou est repoussé avant : un coup quand sa boîte passe à 0,15 bloc de celle du joueur, avec le son attack et sans ARM_SWING. Nombre de coups comparé à un près.

Écart connu : Mouvement du joueur : après chaque coup, BDS fait reculer le joueur lui-même (CorrectPlayerMovePrediction) et le slime, repoussé plus tôt, touche moins souvent (5 ou 6 coups) ; mc-rs laisse le joueur où son client le met et le slime touche 9 fois. Saut, contact à 0,15 bloc, son et absence d'ARM_SWING sont comme chez BDS.

```text
coups reçus : [0] : BDS = 6, mc-rs = 9
```

<!-- parity:fin -->
