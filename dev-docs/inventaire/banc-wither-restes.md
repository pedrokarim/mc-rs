# Suite « wither-restes » au banc de parité : résultats

Rapport de la suite `wither-restes` (`harnesses/90-wither-restes.json`), lancée seule par
`bds-capture parity -only wither-restes`. Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md), « Wither ».

Passes du 18 décembre 2026 : `vie-facile` à `blocs-casses` d'abord, puis les quatre harnais sans cible et de ruées ; `vol`, échoué une fois sur le nombre de crânes (BDS 9, mc-rs 3, les ruées de BDS changent la cadence des tirs), a réussi rejoué seul.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 7 réussis, 2 échoués.**

### Suite `wither-restes`

Ce qui manquait au wither : vie en facile et en difficile, vol au-dessus de sa cible, tirs des têtes latérales sans cible, blocs cassés autour de lui après un coup. Même arène que la suite wither, joueur en créatif à 35 blocs. Fichier : `harnesses/90-wither-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `vie-facile` | mobs | réussi |  |
| `vie-difficile` | mobs | réussi |  |
| `vol` | mobs | réussi |  |
| `vol-loin` | mobs | réussi |  |
| `sans-cible` | mobs | réussi |  |
| `sans-cible-long` | mobs | réussi |  |
| `blocs-casses` | mobs | réussi |  |
| `ruees` | mobs | **échoué** | Ruées du wither non portées. BDS 1.26.52.3 décompilé : après le quatrième crâne d'une série sur deux, ruée 40 ticks plus tard (80 sous la moitié de la vie), ou tout de suite si sa cible le blesse à plus de 30 blocs. Au-dessus de la moitié de la vie, wither_random_attack_pos_goal le mène par un chemin, vitesse de déplacement multipliée par 15, à 10 blocs de la cible du côté d'un point tiré au hasard, à sa propre hauteur ; en dessous, 20 ticks de préparation puis 10 ticks à deux fois la direction de la cible à l'horizontale. Sur BDS 1.26.70.3, les ruées varient d'une passe à l'autre (1 à 2 blocs par tick, 20 à 40 blocs). mouvement minecraft:wither (dashes) : BDS 1.82 ruée par minute et par entité (6 ruées, 3 entités : [10.90s/1t/0.7b/-59° 11.65s/1t/0.7b/121° 17.25s/24t/26.3b/-122° 24.95s/2t/1.2b/45° 25.23s/18t/20.1b/46° 32.14s/21t/19.6b/… |
| `ruees-sans-cible` | mobs | **échoué** | Ruées du wither non portées. BDS 1.26.52.3 décompilé : après le quatrième crâne d'une série sur deux, ruée 40 ticks plus tard (80 sous la moitié de la vie), ou tout de suite si sa cible le blesse à plus de 30 blocs. Au-dessus de la moitié de la vie, wither_random_attack_pos_goal le mène par un chemin, vitesse de déplacement multipliée par 15, à 10 blocs de la cible du côté d'un point tiré au hasard, à sa propre hauteur ; en dessous, 20 ticks de préparation puis 10 ticks à deux fois la direction de la cible à l'horizontale. Sur BDS 1.26.70.3, les ruées varient d'une passe à l'autre (1 à 2 blocs par tick, 20 à 40 blocs). mouvement minecraft:wither (dashes) : BDS 0.24 ruée par minute et par entité (1 ruées, 4 entités : [10.48s/6t/3.9b/-4°]) ; mc-rs 0.00 ruée par minute et par entité (0 ruées, 4 entités : []) |

### Détail des écarts

#### `wither-restes/ruees`

Comme vol-loin, vache à 16 blocs pendant 40 s : ruées horizontales du wither (plus de 0,5 bloc par tick), leur nombre, leur durée, leur longueur et leur cap.

Écart connu : Ruées du wither non portées. BDS 1.26.52.3 décompilé : après le quatrième crâne d'une série sur deux, ruée 40 ticks plus tard (80 sous la moitié de la vie), ou tout de suite si sa cible le blesse à plus de 30 blocs. Au-dessus de la moitié de la vie, wither_random_attack_pos_goal le mène par un chemin, vitesse de déplacement multipliée par 15, à 10 blocs de la cible du côté d'un point tiré au hasard, à sa propre hauteur ; en dessous, 20 ticks de préparation puis 10 ticks à deux fois la direction de la cible à l'horizontale. Sur BDS 1.26.70.3, les ruées varient d'une passe à l'autre (1 à 2 blocs par tick, 20 à 40 blocs).

```text
mouvement minecraft:wither (dashes) : BDS 1.82 ruée par minute et par entité (6 ruées, 3 entités : [10.90s/1t/0.7b/-59° 11.65s/1t/0.7b/121° 17.25s/24t/26.3b/-122° 24.95s/2t/1.2b/45° 25.23s/18t/20.1b/46° 32.14s/21t/19.6b/-52°]) ; mc-rs 0.00 ruée par minute et par entité (0 ruées, 3 entités : [])
```

#### `wither-restes/ruees-sans-cible`

Wither invoqué seul, joueur en créatif à 33 blocs, pendant 50 s : ruées horizontales (plus de 0,5 bloc par tick).

Écart connu : Ruées du wither non portées. BDS 1.26.52.3 décompilé : après le quatrième crâne d'une série sur deux, ruée 40 ticks plus tard (80 sous la moitié de la vie), ou tout de suite si sa cible le blesse à plus de 30 blocs. Au-dessus de la moitié de la vie, wither_random_attack_pos_goal le mène par un chemin, vitesse de déplacement multipliée par 15, à 10 blocs de la cible du côté d'un point tiré au hasard, à sa propre hauteur ; en dessous, 20 ticks de préparation puis 10 ticks à deux fois la direction de la cible à l'horizontale. Sur BDS 1.26.70.3, les ruées varient d'une passe à l'autre (1 à 2 blocs par tick, 20 à 40 blocs).

```text
mouvement minecraft:wither (dashes) : BDS 0.24 ruée par minute et par entité (1 ruées, 4 entités : [10.48s/6t/3.9b/-4°]) ; mc-rs 0.00 ruée par minute et par entité (0 ruées, 4 entités : [])
```

<!-- parity:fin -->
