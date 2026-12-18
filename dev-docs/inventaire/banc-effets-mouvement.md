# Suite `effets-mouvement` du banc de parité : résultats

Rapport de la suite `effets-mouvement` (joueur sous les effets de vitesse, de lenteur, de saut, de lévitation et de chute
lente, mené par le serveur, corrections de type 0), lancée seule par
`bds-capture parity -only effets-mouvement -report dev-docs/inventaire/banc-effets-mouvement.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**10 harnais, 8 réussis, 2 échoués.**

### Suite `effets-mouvement`

Joueur sous les effets de vitesse, de lenteur, de saut, de lévitation et de chute lente, sur une plateforme de pierre, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot se déplace lui-même avec la physique de Java (lévitation, chute lente) et annonce sa position : aucun des deux serveurs ne le corrige. Dans les autres, le bot tient les touches sans bouger (étape stay : il ne tombe pas) et les serveurs le corrigent. mc-rs passe par RakNet. Fichier : `harnesses/96-effets-mouvement.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `vitesse-1` | joueur | réussi |  |
| `vitesse-2` | joueur | réussi |  |
| `lenteur-1` | joueur | réussi |  |
| `lenteur-3` | joueur | réussi |  |
| `saut-2` | joueur | **échoué** | à la troisième correction, le corps de BDS est 0,35 plus haut que celui de mc-rs, à la même vitesse : la chute qui suit une correction en l'air n'est pas expliquée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 9 chez mc-rs (28 écarts) |
| `chute-lente` | joueur | réussi |  |
| `levitation` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui monte de moins de 0,1 par entrée ; BDS le reprend un temps, puis le corrige toutes les 16 entrées (règle de la marche lente, doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `suivre-levitation-1` | joueur | réussi |  |
| `suivre-levitation-3` | joueur | réussi |  |
| `suivre-chute-lente` | joueur | réussi |  |

### Détail des écarts

#### `effets-mouvement/saut-2`

Saut II, touches avant et saut tenues sans bouger : saut de 0,62 (0,42 + 0,1 par niveau), comme le montrent les deux premières corrections.

Écart connu : à la troisième correction, le corps de BDS est 0,35 plus haut que celui de mc-rs, à la même vitesse : la chute qui suit une correction en l'air n'est pas expliquée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 9 chez mc-rs
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 203.02108764648438, mc-rs = 202.6674041748047
CorrectPlayerMovePrediction : [3].Delta[0] : BDS = 0.1535165160894394, mc-rs = 0.15623418986797333
CorrectPlayerMovePrediction : [3].Delta[1] : BDS = 0.35301169753074646, mc-rs = 0.267551451921463
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 3.071986675262451, mc-rs = 3.054586887359619
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 203.4613037109375, mc-rs = 203.5624237060547
CorrectPlayerMovePrediction : [4].Delta[0] : BDS = 0.17281605303287506, mc-rs = 0.17435935139656067
CorrectPlayerMovePrediction : [4].Delta[1] : BDS = -0.13478514552116394, mc-rs = -0.2104894518852234
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 4.164214134216309, mc-rs = 4.159863471984863
CorrectPlayerMovePrediction : [4].Position[1] : BDS = 204.33114624023438, mc-rs = 203.94447326660156
CorrectPlayerMovePrediction : [5].Delta[1] : BDS = -0.5668962597846985, mc-rs = -0.07840000092983246
CorrectPlayerMovePrediction : [5].OnGround : BDS = false, mc-rs = true
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 5.349108695983887, mc-rs = 5.352167129516602
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 202.76197814941406, mc-rs = 201.6199951171875
CorrectPlayerMovePrediction : [6].Delta[0] : BDS = 0.16579195857048035, mc-rs = 0.1708141714334488
CorrectPlayerMovePrediction : [6].Delta[1] : BDS = 0.267551451921463, mc-rs = 0.10172442346811295
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 6.5770673751831055, mc-rs = 6.540529251098633
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 203.56243896484375, mc-rs = 204.01377868652344
CorrectPlayerMovePrediction : [7].Delta[0] : BDS = 0.11750944703817368, mc-rs = 0.12036140263080597
CorrectPlayerMovePrediction : [7].Delta[1] : BDS = -0.2104894518852234, mc-rs = -0.35738605260849
CorrectPlayerMovePrediction : [7].Position[0] : BDS = 7.549095153808594, mc-rs = 7.536671161651611
CorrectPlayerMovePrediction : [7].Position[1] : BDS = 203.94448852539062, mc-rs = 203.38381958007812
CorrectPlayerMovePrediction : [8].Delta[0] : BDS = 0.06673001497983932, mc-rs = 0.02460584230720997
CorrectPlayerMovePrediction : [8].Delta[1] : BDS = -0.6339583396911621, mc-rs = -0.07840000092983246
CorrectPlayerMovePrediction : [8].OnGround : BDS = false, mc-rs = true
… 3 écart(s) de plus
```

#### `effets-mouvement/levitation`

Lévitation I posée par l'étape de touches, sans touche : les serveurs font monter le joueur et le corrigent.

Écart connu : mc-rs reprend toujours un client immobile qui monte de moins de 0,1 par entrée ; BDS le reprend un temps, puis le corrige toutes les 16 entrées (règle de la marche lente, doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,0.04509659484028816,0],"OnGround":false,"Position":[0.5,202.36404418945312,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,0.028792662546038628,0],"OnGround":false,"Position":[0.5,202.93373107910156,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,0.02846050076186657,0],"OnGround":false,"Position":[0.5,203.4295196533203,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
```

<!-- parity:fin -->
