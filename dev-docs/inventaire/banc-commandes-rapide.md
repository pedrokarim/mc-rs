# Suite `commandes-rapide` du banc de parité : résultats

Rapport de la suite `commandes-rapide` (formes courantes de 34 commandes, écrites par
`scripts/dev/command_quick_suite.py`), à relancer par
`bds-capture parity -only commandes-rapide -report dev-docs/inventaire/banc-commandes-rapide.md`. Écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), section des commandes.

Le tableau réunit deux passes du 22/12/2026. La suite entière a donné 34 réussites sur 36 ; `scoreboard` et
`schedule-area`, corrigés ensuite, ont été rejoués avec `schedule-delay` et `schedule-clear` : 4 réussites sur 4. Les
32 autres harnais n’ont pas été rejoués avec le dernier binaire.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**36 harnais, 36 réussis, 0 échoués.**

### Suite `commandes-rapide`

Common forms of the commands out of the full sweep, written by scripts/dev/command_quick_suite.py: answer and effect on both servers. Fichier : `harnesses/99-commandes-rapide.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `say` | commandes | réussi |  |
| `me` | commandes | réussi |  |
| `tell` | commandes | réussi |  |
| `tellraw` | commandes | réussi |  |
| `title` | commandes | réussi |  |
| `titleraw` | commandes | réussi |  |
| `aimassist` | commandes | réussi |  |
| `controlscheme` | commandes | réussi |  |
| `inputpermission` | commandes | réussi |  |
| `spawnpoint` | commandes | réussi |  |
| `clearspawnpoint` | commandes | réussi |  |
| `setworldspawn` | commandes | réussi |  |
| `permission` | commandes | réussi |  |
| `recipe` | commandes | réussi |  |
| `tag` | commandes | réussi |  |
| `scoreboard` | commandes | réussi |  |
| `fog` | commandes | réussi |  |
| `music` | commandes | réussi |  |
| `particle` | commandes | réussi |  |
| `playanimation` | commandes | réussi |  |
| `playsound` | commandes | réussi |  |
| `stopsound` | commandes | réussi |  |
| `dialogue` | commandes | réussi |  |
| `event` | commandes | réussi |  |
| `ride` | commandes | réussi |  |
| `mobevent` | commandes | réussi |  |
| `testforblocks` | commandes | réussi |  |
| `tickingarea` | commandes | réussi |  |
| `structure` | commandes | réussi |  |
| `loot` | commandes | réussi |  |
| `function` | commandes | réussi |  |
| `schedule-delay` | commandes | réussi |  |
| `schedule-clear` | commandes | réussi |  |
| `schedule-area` | commandes | réussi |  |
| `scriptevent` | commandes | réussi |  |
| `spreadplayers` | commandes | réussi |  |

<!-- parity:fin -->
