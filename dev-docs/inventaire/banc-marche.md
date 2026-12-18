# Suite `marche` du banc de parité : résultats

Rapport de la suite `marche` (joueur à pied mené par le serveur, corrections de type 0), lancée seule par
`bds-capture parity -only marche -report dev-docs/inventaire/banc-marche.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**18 harnais, 16 réussis, 2 échoués.**

### Suite `marche`

Joueur à pied sur une plateforme de pierre, mc-rs avec [movement] simulate_players. Dans les premiers harnais, le bot tient les touches sans bouger (il retombe seulement après une correction, et ses entrées partent aussitôt écrites) : les deux serveurs mènent le joueur et le corrigent, ce qui relève leur simulation. Dans les harnais suivre-*, le bot marche comme le client : aucun des deux ne le corrige. mc-rs passe par RakNet. Fichier : `harnesses/96-marche.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `avant` | joueur | réussi |  |
| `sprint` | joueur | réussi |  |
| `gauche` | joueur | réussi |  |
| `diagonale` | joueur | réussi |  |
| `tape-1` | joueur | réussi |  |
| `tape-2` | joueur | réussi |  |
| `tape-3` | joueur | réussi |  |
| `seuil-dessous` | joueur | réussi |  |
| `seuil-dessus` | joueur | réussi |  |
| `vecteur-analogique` | joueur | réussi |  |
| `accroupi-suivre` | joueur | réussi |  |
| `accroupi-immobile` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui avance lentement ; la règle de BDS (17 entrées à 0,3 du pas, 9 à 0,4, jamais à 0,2) n'est pas trouvée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `accroupi-bord` | joueur | **échoué** | au bord d'un vide, mc-rs suit le client accroupi : la règle de BDS qui retient le joueur n'est pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |
| `saut` | joueur | réussi |  |
| `saut-sprint` | joueur | réussi |  |
| `suivre-avant` | joueur | réussi |  |
| `suivre-sprint` | joueur | réussi |  |
| `suivre-diagonale` | joueur | réussi |  |

### Détail des écarts

#### `marche/accroupi-immobile`

Accroupi, touche avant tenue deux secondes, le bot ne bouge pas : BDS le reprend 17 entrées, puis le corrige.

Écart connu : mc-rs reprend toujours un client immobile qui avance lentement ; la règle de BDS (17 entrées à 0,3 du pas, 9 à 0,4, jamais à 0,2) n'est pas trouvée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.029358668252825737,-0.07840000092983246,0],"OnGround":true,"Position":[1.1154133081436157,201.62001037597656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,… (209 car.)
```

#### `marche/accroupi-bord`

Accroupi, le bot marche lui-même vers le bord de la plateforme sans s'y arrêter : BDS le suit et le laisse tomber.

Écart connu : au bord d'un vide, mc-rs suit le client accroupi : la règle de BDS qui retient le joueur n'est pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
CorrectPlayerMovePrediction : [0].Delta[1] : BDS = -0.4378301203250885, mc-rs = -0.433089941740036
CorrectPlayerMovePrediction : [0].Position[0] : BDS = 21.67058563232422, mc-rs = 23.883426666259766
CorrectPlayerMovePrediction : [0].Position[1] : BDS = 200.72335815429688, mc-rs = 200.58290100097656
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0.06481795012950897,-1.4500218629837036,-0],"OnGround":false,"Position":[22.79685401916504,184.69290161132812,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"… (208 car.)
```

<!-- parity:fin -->
