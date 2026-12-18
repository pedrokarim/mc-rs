# Suite `slime-miel` du banc de parité : résultats

Rapport de la suite `slime-miel` (joueur sur le slime et le miel mené par le serveur, corrections de type 0), lancée
seule par `bds-capture parity -only slime-miel -report dev-docs/inventaire/banc-slime-miel.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**11 harnais, 7 réussis, 4 échoués.**

### Suite `slime-miel`

Joueur sur une bande de slime et une bande de miel, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot marche comme le client (option sticky) : aucun des deux serveurs ne le corrige. Dans les harnais trop-vite-*, il marche à la vitesse de la pierre : les deux serveurs le corrigent. Dans les autres, le bot tient les touches sans bouger. mc-rs passe par RakNet. Fichier : `harnesses/96-slime-miel.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `suivre-slime` | joueur | réussi |  |
| `suivre-miel` | joueur | réussi |  |
| `suivre-slime-sprint` | joueur | réussi |  |
| `suivre-miel-sprint` | joueur | réussi |  |
| `trop-vite-slime` | joueur | réussi |  |
| `trop-vite-miel` | joueur | réussi |  |
| `miel-chute` | joueur | réussi |  |
| `slime` | joueur | **échoué** | sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `miel` | joueur | **échoué** | sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `miel-saut` | joueur | **échoué** | sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 4 élément(s) chez BDS, 6 chez mc-rs (22 écarts) |
| `slime-chute` | joueur | **échoué** | le rebond sur le slime n'est pas relevé : mc-rs suit le client tant qu'il se dit en l'air au-dessus du slime, alors que BDS fait rebondir le corps d'un bot immobile (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 18 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |

### Détail des écarts

#### `slime-miel/slime`

Le bot immobile tient la touche avant 2 s sur le slime.

Écart connu : sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.01577056758105755,-0.07840000092983246,-0],"OnGround":true,"Position":[2.08353853225708,201.62001037597656,4.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"v… (207 car.)
```

#### `slime-miel/miel`

Le bot immobile tient la touche avant 2 s sur le miel.

Écart connu : sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.01577056758105755,-0.07840000092983246,-0],"OnGround":true,"Position":[2.08353853225708,201.62001037597656,8.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"v… (207 car.)
```

#### `slime-miel/miel-saut`

Le bot immobile tient avant et saut 2 s sur le miel : saut de 0,252 chez les deux serveurs.

Écart connu : sur le slime et le miel, un client immobile avance de moins de 0,1 par entrée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 4 élément(s) chez BDS, 6 chez mc-rs
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = 0.03846273571252823, mc-rs = 0.08314835280179977
CorrectPlayerMovePrediction : [0].Delta[1] : BDS = 0.16856001317501068, mc-rs = -0.08221868425607681
CorrectPlayerMovePrediction : [0].Position[0] : BDS = 1.9576020240783691, mc-rs = 2.0382442474365234
CorrectPlayerMovePrediction : [0].Position[1] : BDS = 201.87200927734375, mc-rs = 202.1132049560547
CorrectPlayerMovePrediction : [1].Delta[0] : BDS = 0.02946186624467373, mc-rs = 0.08433626592159271
CorrectPlayerMovePrediction : [1].Delta[1] : BDS = -0.07840000092983246, mc-rs = 0.006653043907135725
CorrectPlayerMovePrediction : [1].OnGround : BDS = true, mc-rs = false
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 2.6588292121887207, mc-rs = 2.7771196365356445
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 201.62001037597656, mc-rs = 202.1132049560547
CorrectPlayerMovePrediction : [2].Delta[0] : BDS = 0.01869814470410347, mc-rs = 0.06857183575630188
CorrectPlayerMovePrediction : [2].Delta[1] : BDS = -0.07840000092983246, mc-rs = 0.16856001317501068
CorrectPlayerMovePrediction : [2].OnGround : BDS = true, mc-rs = false
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 3.37434983253479, mc-rs = 3.4846367835998535
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 201.62001037597656, mc-rs = 201.8719940185547
CorrectPlayerMovePrediction : [3].Delta[0] : BDS = -0.002166801830753684, mc-rs = 0.06516330689191818
CorrectPlayerMovePrediction : [3].Delta[1] : BDS = -0.07840000092983246, mc-rs = 0.17036502063274384
CorrectPlayerMovePrediction : [3].OnGround : BDS = true, mc-rs = false
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 3.8104519844055176, mc-rs = 4.21013069152832
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 201.62001037597656, mc-rs = 201.8719940185547
CorrectPlayerMovePrediction : [4] : seulement chez mc-rs : {"Delta":[0.06464174389839172,0.17039436101913452,-3.060884212757742e-9],"OnGround":false,"Position":[4.923126220703125,201.8719940185547,8.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVeloci… (226 car.)
CorrectPlayerMovePrediction : [5] : seulement chez mc-rs : {"Delta":[2.9551310376518813e-7,-0.07840000092983246,-1.3992991911937567e-14],"OnGround":true,"Position":[4.923126220703125,201.6199951171875,8.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVe… (230 car.)
```

#### `slime-miel/slime-chute`

Le bot tombe de 4 blocs sur le slime sans bouger.

Écart connu : le rebond sur le slime n'est pas relevé : mc-rs suit le client tant qu'il se dit en l'air au-dessus du slime, alors que BDS fait rebondir le corps d'un bot immobile (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 18 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.49089863896369934,0],"OnGround":false,"Position":[1.5,203.54531860351562,4.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,0.4477531313896179,0],"OnGround":false,"Position":[1.5,202.78475952148438,4.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.05085916072130203,0],"OnGround":false,"Position":[1.5,204.19537353515625,4.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
```

<!-- parity:fin -->
