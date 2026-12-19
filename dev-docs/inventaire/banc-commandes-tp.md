# Suite `commandes-tp` du banc de parité : résultats

Rapport de la suite `commandes-tp` (toutes les formes de `/tp` que le client propose, écrites par
`scripts/dev/command_sweep_suite.py`), lancée seule par
`bds-capture parity -only commandes-tp -report dev-docs/inventaire/banc-commandes-tp.md`. Écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), section des commandes.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**15 harnais, 14 réussis, 1 échoués.**

### Suite `commandes-tp`

Every form the client suggests for these commands (AvailableCommands catalogue), written by scripts/dev/command_sweep_suite.py: answer and effect on both servers. Fichier : `harnesses/99-commandes-tp.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `teleport-0` | commandes | réussi |  |
| `teleport-1` | commandes | réussi |  |
| `teleport-2` | commandes | réussi |  |
| `teleport-3` | commandes | réussi |  |
| `teleport-4` | commandes | réussi |  |
| `teleport-5` | commandes | réussi |  |
| `teleport-6` | commandes | réussi |  |
| `teleport-7` | commandes | réussi |  |
| `teleport-8` | commandes | réussi |  |
| `teleport-9` | commandes | réussi |  |
| `teleport-10` | commandes | réussi |  |
| `teleport-11` | commandes | **échoué** | MovePlayer : [3].OnGround : BDS = true, mc-rs = false (8 écarts) |
| `teleport-12` | commandes | réussi |  |
| `teleport-13` | commandes | réussi |  |
| `teleport-14` | commandes | réussi |  |

### Détail des écarts

#### `commandes-tp/teleport-11`

Lines of /teleport out of the catalogue (EXTRA_LINES).

```text
MovePlayer : [3].OnGround : BDS = true, mc-rs = false
MovePlayer : [3].Tick : BDS = "$input_tick-8", mc-rs = "$input_tick"
MovePlayer : [4].OnGround : BDS = true, mc-rs = false
MovePlayer : [4].Tick : BDS = "$input_tick-15", mc-rs = "$input_tick"
MovePlayer : [5].OnGround : BDS = true, mc-rs = false
MovePlayer : [5].Tick : BDS = "$input_tick-22", mc-rs = "$input_tick"
MovePlayer : [6].OnGround : BDS = true, mc-rs = false
MovePlayer : [6].Tick : BDS = "$input_tick-29", mc-rs = "$input_tick"
```

<!-- parity:fin -->
