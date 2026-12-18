# Suite `nage` du banc de parité : résultats

Rapport de la suite `nage` (joueur dans l'eau et dans la lave mené par le serveur, corrections de type 0), lancée seule
par `bds-capture parity -only nage -report dev-docs/inventaire/banc-nage.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**24 harnais, 18 réussis, 6 échoués.**

### Suite `nage`

Joueur dans l'eau et dans la lave, bassins de 11 × 11 blocs et 10 de profondeur, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot nage lui-même avec la physique de Java (eau, lave) et annonce sa position : aucun des deux serveurs ne le corrige. Dans les harnais nage-sprint-*, le bot nage en sprint comme le client, le regard vers le haut, droit ou vers le bas, et finit posé au fond. Dans les autres, le bot tient les touches sans bouger (étape stay : il ne tombe pas) et les serveurs le corrigent. mc-rs passe par RakNet. Dans les harnais suivre-*, la seule correction est celle du /tp de fin, comparée sans OnGround : BDS l'envoie vrai ou faux selon le nombre d'entrées immobiles qui précèdent la téléportation (4 ou 5 dans deux passes du 18 décembre 2026), à entrées du bot identiques. Fichier : `harnesses/96-nage.json`.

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
| `nage-sprint-plat` | joueur | réussi |  |
| `nage-sprint-plonge30` | joueur | réussi |  |
| `nage-sprint-plonge45` | joueur | réussi |  |
| `nage-sprint-plonge90` | joueur | réussi |  |
| `nage-sprint-cote` | joueur | réussi |  |
| `nage-sprint-monte30` | joueur | **échoué** | le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `nage-sprint-monte60` | joueur | **échoué** | le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `nage-sprint-diagonale` | joueur | **échoué** | le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs (2 écarts) |
| `nage-sprint-trop-vite` | joueur | réussi |  |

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

#### `nage/nage-sprint-monte30`

Le bot remonte en sprint à 30° vers le haut, puis redescend au fond.

Écart connu : le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[-0.0000027194128051633015,-0.005412062164396048,-4.195364510964594e-16],"OnGround":false,"Position":[8.219104766845703,192.6504364013672,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngu… (235 car.)
```

#### `nage/nage-sprint-monte60`

Le bot remonte en sprint à 60° vers le haut, puis redescend au fond.

Écart connu : le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[5.645874807669315e-7,-0.005412062164396048,-4.0888454194614867e-17],"OnGround":false,"Position":[7.885533332824707,193.1217803955078,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularV… (231 car.)
```

#### `nage/nage-sprint-diagonale`

Le bot remonte en sprint en diagonale, puis redescend au fond.

Écart connu : le bot redescend au fond à moins de 0,1 par entrée après sa montée : BDS le reprend un temps puis le lâche et le corrige, mc-rs le reprend toujours. C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 1 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[-0.0000021008786461607087,-0.005412062164396048,0.0000021857076717424206],"OnGround":false,"Position":[7.7155914306640625,192.6504364013672,-0.7155943512916565],"PredictionType":0,"Rotation"… (254 car.)
```

<!-- parity:fin -->
