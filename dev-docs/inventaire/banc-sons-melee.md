# Suite « sons-melee » au banc de parité : résultats

Rapport de la suite `sons-melee` (`harnesses/90-sons-melee.json`), lancée seule par `bds-capture parity -only sons-melee`.
Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md), « Sons de mêlée ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**12 harnais, 11 réussis, 1 échoués.**

### Suite `sons-melee`

Son `attack` des mobs de mêlée qui frappent le joueur, mesuré contre BDS : un mob invoqué près du joueur, ses sons et ses coups. Fichier : `harnesses/90-sons-melee.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `zombie` | combat | réussi |  |
| `husk` | combat | réussi |  |
| `drowned` | combat | réussi |  |
| `zombie-villager` | combat | réussi |  |
| `wither-skeleton` | combat | réussi |  |
| `vindicator` | combat | réussi |  |
| `spider` | combat | réussi |  |
| `piglin-brute` | combat | réussi |  |
| `hoglin` | combat | réussi |  |
| `zoglin` | combat | réussi |  |
| `endermite` | combat | réussi |  |
| `ravager` | combat | **échoué** | Attaque retardée (`delayed_attack` : 0,75 s, coup à mi-course) : BDS joue `attack.strong` aux pieds du ravageur six ticks avant chaque coup, toutes les 31 ticks ; mc-rs frappe comme un mob de mêlée ordinaire, sans ce son. sons du mob : 4 valeur(s) chez BDS, 3 chez mc-rs (2 écarts) |

### Détail des écarts

#### `sons-melee/ravager`

Un ravageur invoqué à deux blocs du joueur et blessé par lui (`/damage`, pour qu'il le prenne pour cible sans tirage), sous Résistance IV, pendant 6 s : ensemble des sons du mob (`attack` à chaque coup).

Écart connu : Attaque retardée (`delayed_attack` : 0,75 s, coup à mi-course) : BDS joue `attack.strong` aux pieds du ravageur six ticks avant chaque coup, toutes les 31 ticks ; mc-rs frappe comme un mob de mêlée ordinaire, sans ce son.

```text
sons du mob : 4 valeur(s) chez BDS, 3 chez mc-rs
sons du mob : seulement chez BDS : {"SoundType":"attack.strong"}
```

<!-- parity:fin -->
