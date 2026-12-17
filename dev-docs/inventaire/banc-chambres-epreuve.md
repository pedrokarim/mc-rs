# Suite `chambres-epreuve` du banc de parité : résultats

Rapport de la suite `chambres-epreuve` (blocs des chambres d'épreuve), lancée seule par
`bds-capture parity -only chambres-epreuve -report dev-docs/inventaire/banc-chambres-epreuve.md`. Méthode et écarts
commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Chambres d'épreuve ». `scripts/dev/inventory/build_inventory.py`
lit ce tableau pour l'état des blocs, objets, effets et entités des chambres d'épreuve.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**16 harnais, 16 réussis, 0 échoués.**

### Suite `chambres-epreuve`

Blocs des chambres d'épreuve (BDS 1.26.70.3) : coffre-fort (activation à l'approche, clé, éjection du butin, refus, joueurs récompensés gardés au redémarrage), générateur d'épreuve (œuf, détection du joueur, vagues de mobs, récompense, recharge) et présage d'épreuve (mode sinistre, mauvais présage converti, générateur d'objet sinistre). Le coffre est en (2, 200, 0), le générateur en (0, 200, 5), le joueur en survie sur un sol de pierre. L'objet montré par un coffre actif change quand le temps de jeu est multiple de 20 ticks, selon l'horloge de chaque monde : ses tuiles se comparent par valeurs distinctes, et les renvois du bloc aux drapeaux 2 ne comptent pas parmi les changements. Fichier : `harnesses/93-chambres-epreuve.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `coffre-ouverture` | blocs | réussi |  |
| `coffre-cycle` | blocs | réussi |  |
| `coffre-recompense` | blocs | réussi |  |
| `coffre-redemarrage` | blocs | réussi |  |
| `coffre-sinistre` | blocs | réussi |  |
| `coffre-refus` | blocs | réussi |  |
| `coffre-portee` | blocs | réussi |  |
| `generateur-oeuf` | blocs | réussi |  |
| `generateur-cycle` | blocs | réussi |  |
| `generateur-redemarrage` | blocs | réussi |  |
| `generateur-creatif` | blocs | réussi |  |
| `generateur-regle` | blocs | réussi |  |
| `presage-epreuve` | blocs | réussi |  |
| `presage-mauvais` | blocs | réussi |  |
| `presage-actif` | blocs | réussi |  |
| `presage-objet` | blocs | réussi |  |

### Détail des écarts

<!-- parity:fin -->
