# Suite `montures` du banc de parité : résultats

Rapport de la suite `montures` (bateau conduit, corrections de type 1), lancée seule par
`bds-capture parity -only montures -report dev-docs/inventaire/banc-montures.md`. Relevé et méthode :
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

Les harnais où le bot ne suit pas le bateau (`monter`, `avancer`, `immobile`, `reculer`, `tourner`,
`avancer-apres-attente`) échouent par un écart connu : BDS mène le bateau et corrige en type 1 toutes les 6 entrées,
mc-rs suit la position prédite par le client. Les harnais `suivre-*`, où le bot prédit le bateau comme le client,
passent : ni BDS ni mc-rs ne le corrigent. Chiffres du bateau de BDS et ordre de travail : doc 44, paragraphes
« Montures ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 3 réussis, 6 échoués.**

### Suite `montures`

Bateau sur un bassin d'eau d'un bloc de profondeur, bordé de pierre. Le bot monte d'un clic droit. Dans les premiers harnais, il reste à l'endroit du clic, sans suivre le siège ni simuler le bateau : BDS, qui mène le bateau, le corrige en type 1 toutes les 6 entrées avec la position et la vitesse du bateau, ce qui relève sa trajectoire. Dans les harnais suivre-*, le bot prédit le bateau comme le client et annonce sa position : BDS ne le corrige pas. Fichier : `harnesses/98-montures.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `monter` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `avancer` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `immobile` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 14 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `reculer` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 15 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `tourner` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `avancer-apres-attente` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 14 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `suivre-immobile` | joueur | réussi |  |
| `suivre-avancer` | joueur | réussi |  |
| `suivre-reculer` | joueur | réussi |  |

### Détail des écarts

#### `montures/monter`

Clic droit sur le bateau : le joueur s'y assoit (SetActorLink) ; le bot reste à l'endroit du clic, BDS le corrige vers le bateau qui flotte.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.001210605027154088,-0.00002014519486692734],"OnGround":false,"Position":[0.5,199.98594665527344,-0.32060152292251587],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.0015984881902113557,-0.000005689595582225593],"OnGround":false,"Position":[0.5,199.9776153564453,-0.3206632137298584],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.001793048926629126,-0.000001606909336260287],"OnGround":false,"Position":[0.5,199.96743774414062,-0.3206806182861328],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
```

#### `montures/avancer`

Touche avant tenue 3 s, puis relâchée 2 s, regard vers l'est, véhicule dans l'entrée : trajectoire du bateau d'après les corrections de BDS.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.17862816154956818,-0.0037910589016973972,-0.000004200032890366856],"OnGround":false,"Position":[0.8105456829071045,199.9512176513672,1.4958243370056152],"PredictionType":1,"Rotation":[0,0]… (247 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0.32152149081230164,-0.00034902358311228454,-0.000001198062022922386],"OnGround":false,"Position":[2.467947483062744,199.93777465820312,1.4958114624023438],"PredictionType":1,"Rotation":[0,0… (248 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0.36294421553611755,0.0019256753148511052,-3.502634626784129e-7],"OnGround":false,"Position":[4.570960521697998,199.96258544921875,1.4958078861236572],"PredictionType":1,"Rotation":[0,0],"Ve… (243 car.)
```

#### `montures/immobile`

Assis 3 s sans toucher aux touches, véhicule dans l'entrée : seul le flottement du bateau change.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 14 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.001595598179847002,-4.538385098840081e-7],"OnGround":false,"Position":[0.5,199.97927856445312,-0.32068556547164917],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":t… (213 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.0017946985317394137,-1.281773620576132e-7],"OnGround":false,"Position":[0.5,199.96913146972656,-0.320686936378479],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":tr… (212 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.001825137180276215,-3.620106170387771e-8],"OnGround":false,"Position":[0.5,199.9582061767578,-0.32068729400634766],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":tr… (212 car.)
```

#### `montures/reculer`

Touche arrière tenue 3 s, puis relâchée 2 s, véhicule dans l'entrée : poussée arrière du bateau d'après les corrections de BDS.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 15 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[-0.04384413734078407,-0.005844579543918371,0.00010717802797444165],"OnGround":false,"Position":[0.5,199.9657440185547,1.4966199398040771],"PredictionType":1,"Rotation":[0,0],"VehicleAngularV… (230 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[-0.045241501182317734,0.0023152604699134827,0.0000818791741039604],"OnGround":false,"Position":[0.5,199.9713897705078,1.4976426362991333],"PredictionType":1,"Rotation":[0,0],"VehicleAngularV… (230 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[-0.0460132397711277,-0.004727060440927744,0.00005677179433405399],"OnGround":false,"Position":[0.5,199.99432373046875,1.498392105102539],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVe… (229 car.)
```

#### `montures/tourner`

Touche gauche seule tenue 3 s, puis relâchée 2 s : rotation du bateau et petite poussée d'une touche de côté seule.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[3.175552976131257e-8,0.0001445129601052031,-4.02239699326401e-8],"OnGround":false,"Position":[1.0231492519378662,199.9976806640625,-0.16273504495620728],"PredictionType":1,"Rotation":[0,0],"… (245 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0.1162959411740303,-0.0029592320788651705,-0.03330637514591217],"OnGround":false,"Position":[1.5159008502960205,199.99319458007812,-0.24654310941696167],"PredictionType":1,"Rotation":[0,-26.… (279 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0.11524775624275208,-0.005627831444144249,-0.11572371423244476],"OnGround":false,"Position":[2.262073040008545,199.9645538330078,-0.7361326813697815],"PredictionType":1,"Rotation":[0,-63.583… (271 car.)
```

#### `montures/avancer-apres-attente`

Véhicule dans l'entrée 1 s sans touche, puis touche avant tenue 1 s et relâchée 1 s : premier tick de poussée.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 14 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.0006930414820089936,0.00008095765952020884],"OnGround":false,"Position":[0.5,199.9273681640625,3.758399724960327],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":tru… (211 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.00012635329039767385,0.00002286482776980847],"OnGround":false,"Position":[0.5,199.92462158203125,3.7586472034454346],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":… (214 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,0.0004346967034507543,0.0000064577006924082525],"OnGround":false,"Position":[0.5,199.92526245117188,3.7587170600891113],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":… (214 car.)
```

<!-- parity:fin -->
