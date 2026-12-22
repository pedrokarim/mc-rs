# Suite `commandes-blocks` du banc de parité : résultats

Rapport de la suite `commandes-blocks` (toutes les formes de `/setblock`, `/fill` et `/clone` que le client propose, écrites par
`scripts/dev/command_sweep_suite.py`), à relancer par
`bds-capture parity -only commandes-blocks -report dev-docs/inventaire/banc-commandes-blocks.md`. Écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), section des commandes.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**11 harnais, 11 réussis, 0 échoués.**

### Suite `commandes-blocks`

Every form the client suggests for these commands (AvailableCommands catalogue), written by scripts/dev/command_sweep_suite.py: answer and effect on both servers. Fichier : `harnesses/99-commandes-blocks.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `setblock-0` | commandes | réussi |  |
| `setblock-1` | commandes | réussi |  |
| `setblock-2` | commandes | réussi |  |
| `fill-0` | commandes | réussi |  |
| `fill-1` | commandes | réussi |  |
| `fill-2` | commandes | réussi |  |
| `fill-3` | commandes | réussi |  |
| `fill-4` | commandes | réussi |  |
| `clone-0` | commandes | réussi |  |
| `clone-1` | commandes | réussi |  |
| `clone-2` | commandes | réussi |  |

<!-- parity:fin -->
