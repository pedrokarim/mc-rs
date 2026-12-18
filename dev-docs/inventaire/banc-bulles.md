# Suite `bulles` du banc de parité : résultats

Rapport de la suite `bulles` (joueur mené par le serveur dans les colonnes de bulles, corrections de type 0), lancée
seule par `bds-capture parity -only bulles -report dev-docs/inventaire/banc-bulles.md`. mc-rs y tourne avec
`[movement] simulate_players`. Le modèle et ses écarts sont décrits dans
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md), « Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 4 réussis, 2 échoués.**

### Suite `bulles`

Joueur dans les colonnes de bulles, mc-rs avec [movement] simulate_players : trois puits d'une colonne de dix blocs posée par /fill au-dessus de sa base (sable des âmes pour les deux colonnes montantes, dont une couverte de pierre, magma pour la descendante). Le bot tient les touches sans bouger (étape stay : il ne tombe pas), est téléporté dans une colonne et les serveurs le corrigent. La formation des colonnes n'est pas mesurée ici. mc-rs passe par RakNet. Fichier : `harnesses/96-bulles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `monte-plafond` | joueur | réussi |  |
| `monte-plafond-haut` | joueur | réussi |  |
| `monte-surface` | joueur | **échoué** | Quand le corps saute hors d'une colonne montante et retombe, BDS espace ses corrections de 7 à 26 entrées et mc-rs de 6, par une règle non relevée (doc 44, « Colonnes de bulles »). CorrectPlayerMovePrediction : (liste) : 7 élément(s) chez BDS, 13 chez mc-rs (16 écarts) |
| `descend-bas` | joueur | réussi |  |
| `descend-milieu` | joueur | réussi |  |
| `descend-haut` | joueur | **échoué** | Au fond d'une colonne descendante, BDS envoie sa dernière correction deux entrées plus tard que mc-rs, avec un corps 0,009 au-dessus du sol, par une règle non relevée (doc 44, « Colonnes de bulles »). bot mort sur BDS (6 écarts) |

### Détail des écarts

#### `bulles/monte-surface`

Le bot immobile est téléporté en haut d'une colonne montante à l'air libre : le corps saute hors de l'eau et y retombe, plusieurs fois.

Écart connu : Quand le corps saute hors d'une colonne montante et retombe, BDS espace ses corrections de 7 à 26 entrées et mc-rs de 6, par une règle non relevée (doc 44, « Colonnes de bulles »).

```text
CorrectPlayerMovePrediction : (liste) : 7 élément(s) chez BDS, 13 chez mc-rs
CorrectPlayerMovePrediction : [1].Delta[1] : BDS = 0.24342620372772217, mc-rs = 0.24213525652885437
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 202.08802795410156, mc-rs = 202.08668518066406
CorrectPlayerMovePrediction : [2].Delta[1] : BDS = -0.31979310512542725, mc-rs = -0.18070802092552185
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 201.0489959716797, mc-rs = 201.0515899658203
CorrectPlayerMovePrediction : [3].Delta[1] : BDS = 0.24225325882434845, mc-rs = 0.21374790370464325
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 201.9344482421875, mc-rs = 201.81625366210938
CorrectPlayerMovePrediction : [4].Delta[1] : BDS = -0.32060346007347107, mc-rs = 0.05003349110484123
CorrectPlayerMovePrediction : [4].Position[1] : BDS = 201.20179748535156, mc-rs = 201.08023071289062
CorrectPlayerMovePrediction : [5].Delta[1] : BDS = -0.12089093774557114, mc-rs = 0.03774476796388626
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 201.1794891357422, mc-rs = 201.99513244628906
CorrectPlayerMovePrediction : [6].Delta[1] : BDS = 0.2196999192237854, mc-rs = -0.09900972992181778
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 201.56053161621094, mc-rs = 201.16912841796875
CorrectPlayerMovePrediction : [7] : seulement chez mc-rs : {"Delta":[0,0.10477034747600555,0],"OnGround":false,"Position":[10.5,201.88465881347656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [8] : seulement chez mc-rs : {"Delta":[0,0.07803291082382202,0],"OnGround":false,"Position":[10.5,201.17555236816406,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
CorrectPlayerMovePrediction : [9] : seulement chez mc-rs : {"Delta":[0,0.025244276970624924,0],"OnGround":false,"Position":[10.5,202.11935424804688,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
```

#### `bulles/descend-haut`

Le bot immobile est téléporté en haut d'une colonne descendante, sous le bloc du sommet : le corps tombe jusqu'au fond.

Écart connu : Au fond d'une colonne descendante, BDS envoie sa dernière correction deux entrées plus tard que mc-rs, avec un corps 0,009 au-dessus du sol, par une règle non relevée (doc 44, « Colonnes de bulles »).

```text
bot mort sur BDS
CorrectPlayerMovePrediction : (liste) : 7 élément(s) chez BDS, 6 chez mc-rs
CorrectPlayerMovePrediction : [5].Delta[1] : BDS = -0.2821449637413025, mc-rs = -0.06499999761581421
CorrectPlayerMovePrediction : [5].OnGround : BDS = false, mc-rs = true
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 191.62892150878906, mc-rs = 191.6199951171875
CorrectPlayerMovePrediction : [6] : seulement chez BDS : {"Delta":[0,-0.06499999761581421,0],"OnGround":true,"Position":[10.5,191.62001037597656,14.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false,"val":0}}
```

<!-- parity:fin -->
