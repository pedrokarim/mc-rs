# Suite `camera` du banc de parité : résultats

Rapport de la suite `camera` (commandes `/camera`, `/camerashake` et `/hud`), lancée seule par
`bds-capture parity -only camera -report dev-docs/inventaire/banc-camera.md`. Méthode et écarts commentés :
[`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Caméra et interface ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**12 harnais, 12 réussis, 0 échoués.**

### Suite `camera`

Commandes de caméra et d'interface (BDS 1.26.70.3) : /camera (préréglages, caméra libre, transitions, décalages, fondu, attache, cible, champ de vision, refus), /camerashake et /hud. Le mode démo de bds-capture pilote la caméra du vrai client avec elles. Le joueur est en survie sur un sol de pierre, un support d'armure en (0, 200, 5) quand une commande vise une entité. Fichier : `harnesses/94-camera.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `libre-position` | commandes | réussi |  |
| `libre-transition` | commandes | réussi |  |
| `libre-regard-entite` | commandes | réussi |  |
| `prereglages` | commandes | réussi |  |
| `decalages` | commandes | réussi |  |
| `fondu` | commandes | réussi |  |
| `attache-cible` | commandes | réussi |  |
| `champ-de-vision` | commandes | réussi |  |
| `erreurs` | commandes | réussi |  |
| `transition-prereglages` | commandes | réussi |  |
| `secousses` | commandes | réussi |  |
| `interface` | commandes | réussi |  |

<!-- parity:fin -->
