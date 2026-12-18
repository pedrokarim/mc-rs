# Suite `reculs` du banc de parité : résultats

Rapport de la suite `reculs` (reculs du joueur et corrections de mouvement du serveur), lancée seule par
`bds-capture parity -only reculs -report dev-docs/inventaire/banc-reculs.md`. Relevé et méthode :
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**5 harnais, 3 réussis, 2 échoués.**

### Suite `reculs`

Reculs du joueur et corrections de BDS (CorrectPlayerMovePrediction) : le second joueur (« Survivant2 », hors ligne) frappe le premier à mains nues depuis deux blocs à l'est, sur une plateforme de pierre. Le bot ignore le recul (étape ignore_motion) : BDS le corrige avec la trajectoire qu'il simule, ce qui la relève. Un recul que le bot suit n'est corrigé que si son entrée croise le recul d'un tick, selon le réseau : aucun harnais ne le compare. mc-rs passe par RakNet, comme dans la suite survie-deux-joueurs. Fichier : `harnesses/97-reculs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `arrivee` | joueur | réussi |  |
| `coup-ignore` | joueur | réussi |  |
| `coup-ignore-diagonal` | joueur | réussi |  |
| `coup-ignore-recul-1` | joueur | **échoué** | mc-rs calcule le recul de l'enchantement comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau, deux SetActorMotion différents) ; BDS envoie deux fois le recul combiné : 0,2 + 0,46 × niveau à l'horizontale, 0,2 + 0,138 × niveau à la verticale plafonné à 0,4 (Recul I : 0,66 et 0,338 ; Recul II : 1,12 et 0,4). Les corrections suivent la même règle des deux côtés. SetActorMotion : [0].Velocity[0] : BDS = -0.6600000262260437, mc-rs = -0.4000000059604645 (15 écarts) |
| `coup-ignore-recul-2` | joueur | **échoué** | mc-rs calcule le recul de l'enchantement comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau, deux SetActorMotion différents) ; BDS envoie deux fois le recul combiné : 0,2 + 0,46 × niveau à l'horizontale, 0,2 + 0,138 × niveau à la verticale plafonné à 0,4 (Recul I : 0,66 et 0,338 ; Recul II : 1,12 et 0,4). Les corrections suivent la même règle des deux côtés. SetActorMotion : [0].Velocity[0] : BDS = -1.1200000047683716, mc-rs = -0.4000000059604645 (9 écarts) |

### Détail des écarts

#### `reculs/coup-ignore-recul-1`

Coup d'épée Recul I du second joueur, recul ignoré par le bot.

Écart connu : mc-rs calcule le recul de l'enchantement comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau, deux SetActorMotion différents) ; BDS envoie deux fois le recul combiné : 0,2 + 0,46 × niveau à l'horizontale, 0,2 + 0,138 × niveau à la verticale plafonné à 0,4 (Recul I : 0,66 et 0,338 ; Recul II : 1,12 et 0,4). Les corrections suivent la même règle des deux côtés.

```text
SetActorMotion : [0].Velocity[0] : BDS = -0.6600000262260437, mc-rs = -0.4000000059604645
SetActorMotion : [0].Velocity[1] : BDS = 0.33799999952316284, mc-rs = 0.4000000059604645
SetActorMotion : [1].Velocity[0] : BDS = -0.6600000262260437, mc-rs = -0.5
SetActorMotion : [1].Velocity[1] : BDS = 0.33799999952316284, mc-rs = 0.4000000059604645
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = -0.3603600561618805, mc-rs = -0.24487705528736115
CorrectPlayerMovePrediction : [0].Delta[1] : BDS = 0.2528400123119354, mc-rs = 0.22586704790592194
CorrectPlayerMovePrediction : [0].Position[0] : BDS = -0.1600000262260437, mc-rs = -0.26909565925598145
CorrectPlayerMovePrediction : [0].Position[1] : BDS = 201.9580078125, mc-rs = 202.33045959472656
CorrectPlayerMovePrediction : [1].Delta[0] : BDS = -0.20463743805885315, mc-rs = -0.1390581876039505
CorrectPlayerMovePrediction : [1].Delta[1] : BDS = -0.22352145612239838, mc-rs = -0.24741524457931519
CorrectPlayerMovePrediction : [1].Position[0] : BDS = -1.8902519941329956, mc-rs = -1.4448612928390503
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 202.25608825683594, mc-rs = 202.4745635986328
CorrectPlayerMovePrediction : [2].Delta[0] : BDS = -0.025100788101553917, mc-rs = -0.01705685257911682
CorrectPlayerMovePrediction : [2].Position[0] : BDS = -2.7349488735198975, mc-rs = -2.018862009048462
position : [0].x : BDS = -2.735, mc-rs = -2.019
```

#### `reculs/coup-ignore-recul-2`

Coup d'épée Recul II du second joueur, recul ignoré par le bot.

Écart connu : mc-rs calcule le recul de l'enchantement comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau, deux SetActorMotion différents) ; BDS envoie deux fois le recul combiné : 0,2 + 0,46 × niveau à l'horizontale, 0,2 + 0,138 × niveau à la verticale plafonné à 0,4 (Recul I : 0,66 et 0,338 ; Recul II : 1,12 et 0,4). Les corrections suivent la même règle des deux côtés.

```text
SetActorMotion : [0].Velocity[0] : BDS = -1.1200000047683716, mc-rs = -0.4000000059604645
SetActorMotion : [1].Velocity[0] : BDS = -1.1200000047683716, mc-rs = -1
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = -0.6115200519561768, mc-rs = -0.546000063419342
CorrectPlayerMovePrediction : [0].Position[0] : BDS = -0.6200000047683716, mc-rs = -0.5
CorrectPlayerMovePrediction : [1].Delta[0] : BDS = -0.34726351499557495, mc-rs = -0.3100566864013672
CorrectPlayerMovePrediction : [1].Position[0] : BDS = -3.556184768676758, mc-rs = -3.121593713760376
CorrectPlayerMovePrediction : [2].Delta[0] : BDS = -0.0709921270608902, mc-rs = -0.06338581442832947
CorrectPlayerMovePrediction : [2].Position[0] : BDS = -5.1368727684021, mc-rs = -4.53292179107666
position : [0].x : BDS = -5.137, mc-rs = -4.533
```

<!-- parity:fin -->
