# Suite `montures` du banc de parité : résultats

Rapport de la suite `montures` (bateau conduit, corrections de type 1), lancée seule par
`bds-capture parity -only montures -report dev-docs/inventaire/banc-montures.md`. Relevé et méthode :
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

Les trois harnais échouent par un écart connu : BDS mène le bateau et corrige en type 1 toutes les 6 entrées, mc-rs
suit la position prédite par le client. Chiffres du bateau de BDS et ordre de travail (prédiction du bateau par le
bot, puis simulation côté serveur derrière un réglage coupé par défaut, puis simulation des entrées du joueur) :
doc 44, paragraphes « Montures ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**3 harnais, 0 réussis, 3 échoués.**

### Suite `montures`

Bateau sur un bassin d'eau d'un bloc de profondeur, bordé de pierre. Le bot monte d'un clic droit puis reste à l'endroit du clic : il ne suit pas le siège et ne simule pas le bateau. BDS, qui mène le bateau, le corrige alors en type 1 toutes les 6 entrées avec la position et la vitesse du bateau, ce qui relève sa trajectoire. Fichier : `harnesses/98-montures.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `monter` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `avancer` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |
| `immobile` | joueur | **échoué** | mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : (liste) : 13 élément(s) chez BDS, 0 chez mc-rs (4 écarts) |

### Détail des écarts

#### `montures/monter`

Clic droit sur le bateau : le joueur s'y assoit (SetActorLink) ; le bot reste à l'endroit du clic, BDS le corrige vers le bateau qui flotte.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.0010447181994095445,-0.00004707487823907286],"OnGround":false,"Position":[0.5,199.99066162109375,-0.7148580551147461],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.0014647800708189607,-0.000013295330063556321],"OnGround":false,"Position":[0.5,199.9832763671875,-0.7150021195411682],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.0017302227206528187,-0.000003754993485927116],"OnGround":false,"Position":[0.5,199.97373962402344,-0.715042769908905],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set"… (215 car.)
```

#### `montures/avancer`

Touche avant tenue 3 s, puis relâchée 2 s, regard vers l'est, véhicule dans l'entrée : trajectoire du bateau d'après les corrections de BDS.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 20 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0.2719346284866333,0.0053006745874881744,-2.3812367544451263e-7],"OnGround":false,"Position":[1.5460548400878906,199.93592834472656,-0.7195112109184265],"PredictionType":1,"Rotation":[0,0],"… (245 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0.3498787581920624,0.002544649876654148,-7.918968236708679e-8],"OnGround":false,"Position":[3.4933714866638184,199.96871948242188,-0.7195120453834534],"PredictionType":1,"Rotation":[0,0],"Ve… (243 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0.36988770961761475,-0.0005525921005755663,-3.421441974182926e-8],"OnGround":false,"Position":[5.674648761749268,199.9530487060547,-0.7195122241973877],"PredictionType":1,"Rotation":[0,0],"V… (244 car.)
```

#### `montures/immobile`

Assis 3 s sans toucher aux touches, véhicule dans l'entrée : seul le flottement du bateau change.

Écart connu : mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1 ; BDS simule le bateau (eau, rames) et corrige toutes les 6 entrées un client qui n'est pas sur le siège (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : (liste) : 13 élément(s) chez BDS, 0 chez mc-rs
CorrectPlayerMovePrediction : [0] : seulement chez BDS : {"Delta":[0,-0.0012318268418312073,-2.7930505552831164e-7],"OnGround":false,"Position":[0.5,199.989013671875,-0.7195109724998474],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":tr… (212 car.)
CorrectPlayerMovePrediction : [1] : seulement chez BDS : {"Delta":[0,-0.001581018092110753,-7.8883971355026e-8],"OnGround":false,"Position":[0.5,199.98069763183594,-0.719511866569519],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":true,… (209 car.)
CorrectPlayerMovePrediction : [2] : seulement chez BDS : {"Delta":[0,-0.001786222797818482,-2.227915629759991e-8],"OnGround":false,"Position":[0.5,199.97061157226562,-0.7195120453834534],"PredictionType":1,"Rotation":[0,0],"VehicleAngularVelocity":{"set":tr… (212 car.)
```

<!-- parity:fin -->
