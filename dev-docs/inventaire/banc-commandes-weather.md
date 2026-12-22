# Suite `commandes-weather` du banc de parité : résultats

Rapport de la suite `commandes-weather` (toutes les formes de `/weather` et `/toggledownfall` que le client propose, écrites par
`scripts/dev/command_sweep_suite.py`), à relancer par
`bds-capture parity -only commandes-weather -report dev-docs/inventaire/banc-commandes-weather.md`. Écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), section des commandes.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**5 harnais, 5 réussis, 0 échoués.**

### Suite `commandes-weather`

Every form the client suggests for these commands (AvailableCommands catalogue), written by scripts/dev/command_sweep_suite.py: answer and effect on both servers. Fichier : `harnesses/99-commandes-weather.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `weather-0` | commandes | réussi |  |
| `weather-1` | commandes | réussi |  |
| `weather-2` | commandes | réussi |  |
| `toggledownfall-0` | commandes | réussi |  |
| `toggledownfall-1` | commandes | réussi |  |

<!-- parity:fin -->
