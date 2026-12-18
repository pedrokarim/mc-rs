# Suite `nage` du banc de parité : résultats

Rapport de la suite `nage` (joueur dans l'eau et dans la lave mené par le serveur, corrections de type 0), lancée seule
par `bds-capture parity -only nage -report dev-docs/inventaire/banc-nage.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**15 harnais, 12 réussis, 3 échoués.**

### Suite `nage`

Joueur dans l'eau et dans la lave, bassins de 11 × 11 blocs et 10 de profondeur, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot nage lui-même avec la physique de Java (eau, lave) et annonce sa position : aucun des deux serveurs ne le corrige. Dans les autres, le bot tient les touches sans bouger (étape stay : il ne tombe pas) et les serveurs le corrigent. mc-rs passe par RakNet. Fichier : `harnesses/96-nage.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `suivre-avant` | joueur | réussi |  |
| `suivre-gauche` | joueur | réussi |  |
| `suivre-montee` | joueur | réussi |  |
| `suivre-coule` | joueur | réussi |  |
| `suivre-coule-surface` | joueur | réussi |  |
| `suivre-fond` | joueur | réussi |  |
| `suivre-fond-gauche` | joueur | réussi |  |
| `suivre-lave-avant` | joueur | réussi |  |
| `suivre-lave-montee` | joueur | réussi |  |
| `suivre-lave-coule` | joueur | réussi |  |
| `suivre-lave-fond` | joueur | réussi |  |
| `fond-immobile` | joueur | réussi |  |
| `fond-avant` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau). CorrectPlayerMovePrediction : (liste) : 3 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `fond-avant-saut` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau). BDS ne reprend pas toujours le x du client pendant la montée, mc-rs si. CorrectPlayerMovePrediction : (liste) : 11 élément(s) chez BDS, 7 chez mc-rs (23 écarts) |
| `surface-immobile` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau). CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |

### Détail des écarts

#### `nage/fond-avant`

Sur le fond, touche avant tenue, le bot ne bouge pas : BDS le reprend un temps puis le corrige.

Écart connu : mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau).

```text
CorrectPlayerMovePrediction : (liste) : 3 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.060902245342731476,-0.004999999888241291,-3.3953651001894514e-9],"OnGround":true,"Position":[7.237715244293213,191.62001037597656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVe… (230 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0.06113942340016365,-0.004999999888241291,-3.425861150319065e-9],"OnGround":true,"Position":[7.983078956604004,191.62001037597656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelo… (228 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[-0.001286497339606285,-0.004999999888241291,-1.2055988152237518e-10],"OnGround":true,"Position":[7.9655914306640625,191.62001037597656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngula… (233 car.)
```

#### `nage/fond-avant-saut`

Touche avant et saut tenus depuis le fond, le bot ne bouge pas : les deux serveurs le corrigent toutes les 6 entrées pendant la montée, aux mêmes vitesses.

Écart connu : mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau). BDS ne reprend pas toujours le x du client pendant la montée, mc-rs si.

```text
CorrectPlayerMovePrediction : (liste) : 11 élément(s) chez BDS, 7 chez mc-rs
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = 0.05936019495129585, mc-rs = 0.06787732988595963
CorrectPlayerMovePrediction : [0].Delta[1] : BDS = 0.0969889685511589, mc-rs = 0.10276312381029129
CorrectPlayerMovePrediction : [0].Position[0] : BDS = 6.8749308586120605, mc-rs = 6.5
CorrectPlayerMovePrediction : [1].Delta[0] : BDS = 0.0734088346362114, mc-rs = 0.07564153522253036
CorrectPlayerMovePrediction : [1].Delta[1] : BDS = 0.12503564357757568, mc-rs = 0.12654928863048553
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 6.8749308586120605, mc-rs = 6.5
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 193.2578125, mc-rs = 193.27883911132812
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 7.257501125335693, mc-rs = 6.5
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 194.2710418701172, mc-rs = 194.2976531982422
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 7.647029399871826, mc-rs = 6.5
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 195.31141662597656, mc-rs = 195.3394775390625
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 7.940600395202637, mc-rs = 6.5
CorrectPlayerMovePrediction : [4].Position[1] : BDS = 196.35888671875, mc-rs = 196.38731384277344
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 8.43035888671875, mc-rs = 6.5
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 197.40821838378906, mc-rs = 197.436767578125
CorrectPlayerMovePrediction : [6].Delta[0] : BDS = 0.032106462866067886, mc-rs = 0.002758089220151305
CorrectPlayerMovePrediction : [6].Delta[1] : BDS = 0.04052368924021721, mc-rs = -0.03722413629293442
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 8.470492362976074, mc-rs = 6.5
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 198.13035583496094, mc-rs = 197.84767150878906
CorrectPlayerMovePrediction : [7] : seulement chez BDS : {"Delta":[0.0005064558354206383,-0.009011613205075264,-3.9505065885236945e-11],"OnGround":false,"Position":[8.458813667297363,198.11166381835938,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngula… (233 car.)
CorrectPlayerMovePrediction : [8] : seulement chez BDS : {"Delta":[0.00021119877055753022,-0.005762622691690922,-1.1119690238037272e-12],"OnGround":false,"Position":[8.45833683013916,198.06539916992188,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngula… (233 car.)
CorrectPlayerMovePrediction : [9] : seulement chez BDS : {"Delta":[-0.00002889864299504552,-0.0054283756762743,-3.1299154891126224e-14],"OnGround":false,"Position":[8.458755493164062,198.04225158691406,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngula… (233 car.)
```

#### `nage/surface-immobile`

Près de la surface, sans touche, le bot ne bouge pas : BDS le reprend 16 entrées puis le corrige, encore et encore.

Écart connu : mc-rs reprend toujours un client immobile qui avance de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse et le corrige (règle non trouvée, doc 44, Joueur dans l'eau).

```text
CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.005412062164396048,0],"OnGround":false,"Position":[6.5,199.43426513671875,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.005412062164396048,0],"OnGround":false,"Position":[6.5,199.41156005859375,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.005412062164396048,0],"OnGround":false,"Position":[6.5,199.38885498046875,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
```

<!-- parity:fin -->
