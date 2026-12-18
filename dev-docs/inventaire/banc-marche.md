# Suite `marche` du banc de parité : résultats

Rapport de la suite `marche` (joueur à pied mené par le serveur, corrections de type 0), lancée seule par
`bds-capture parity -only marche -report dev-docs/inventaire/banc-marche.md`. mc-rs y tourne avec
`[movement] simulate_players`. Les harnais `saut` et `saut-sprint` échouent par un écart connu, la hauteur d'un client
qui reste en l'air. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**12 harnais, 10 réussis, 2 échoués.**

### Suite `marche`

Joueur à pied sur une plateforme de pierre, mc-rs avec [movement] simulate_players. Dans les premiers harnais, le bot tient les touches sans bouger : les deux serveurs mènent le joueur et le corrigent, ce qui relève leur simulation. Dans les harnais suivre-*, le bot marche comme le client : aucun des deux ne le corrige. mc-rs passe par RakNet. Fichier : `harnesses/96-marche.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `avant` | joueur | réussi |  |
| `sprint` | joueur | réussi |  |
| `gauche` | joueur | réussi |  |
| `diagonale` | joueur | réussi |  |
| `tape-1` | joueur | réussi |  |
| `tape-2` | joueur | réussi |  |
| `tape-3` | joueur | réussi |  |
| `saut` | joueur | **échoué** | Le bot reste en l'air là où la correction le met. En hauteur, BDS suit alors une règle que le modèle ne reproduit pas (hauteur du client reprise à 0,3 bloc d'écart au premier atterrissage, pas au suivant), alors que le modèle redonne au dix-millième les corrections d'un bot qui retombe (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »). CorrectPlayerMovePrediction : [1].Position[1] : BDS = 202.3682098388672, mc-rs = 202.0602264404297 (21 écarts) |
| `saut-sprint` | joueur | **échoué** | Le bot reste en l'air là où la correction le met. En hauteur, BDS suit alors une règle que le modèle ne reproduit pas (hauteur du client reprise à 0,3 bloc d'écart au premier atterrissage, pas au suivant), alors que le modèle redonne au dix-millième les corrections d'un bot qui retombe (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »). CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 9 chez mc-rs (15 écarts) |
| `suivre-avant` | joueur | réussi |  |
| `suivre-sprint` | joueur | réussi |  |
| `suivre-diagonale` | joueur | réussi |  |

### Détail des écarts

#### `marche/saut`

Touche avant et saut tenus : saut de 0,42, accélération de 0,0196 en l'air.

Écart connu : Le bot reste en l'air là où la correction le met. En hauteur, BDS suit alors une règle que le modèle ne reproduit pas (hauteur du client reprise à 0,3 bloc d'écart au premier atterrissage, pas au suivant), alors que le modèle redonne au dix-millième les corrections d'un bot qui retombe (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »).

```text
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 202.3682098388672, mc-rs = 202.0602264404297
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 202.7861328125, mc-rs = 202.8063507080078
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 202.48460388183594, mc-rs = 202.1248016357422
CorrectPlayerMovePrediction : [4].Delta[0] : BDS = 0.158038929104805, mc-rs = 0.16075655817985535
CorrectPlayerMovePrediction : [4].Delta[1] : BDS = 0.16477328538894653, mc-rs = 0.0830778256058693
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 4.526427268981934, mc-rs = 4.505024433135986
CorrectPlayerMovePrediction : [4].Position[1] : BDS = 202.7327423095703, mc-rs = 202.8709259033203
CorrectPlayerMovePrediction : [5].Delta[0] : BDS = 0.17538419365882874, mc-rs = 0.17692746222019196
CorrectPlayerMovePrediction : [5].Delta[1] : BDS = -0.3015347123146057, mc-rs = -0.3739040195941925
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 5.6403703689575195, mc-rs = 5.632014751434326
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 202.7327423095703, mc-rs = 202.1893768310547
CorrectPlayerMovePrediction : [6].Delta[0] : BDS = 0.15722867846488953, mc-rs = 0.16345863044261932
CorrectPlayerMovePrediction : [6].Delta[1] : BDS = 0.2481359988451004, mc-rs = 0.0830778256058693
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 6.885219573974609, mc-rs = 6.8327436447143555
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 202.3732147216797, mc-rs = 202.78611755371094
CorrectPlayerMovePrediction : [7].Delta[0] : BDS = 0.08928534388542175, mc-rs = 0.09282314032316208
CorrectPlayerMovePrediction : [7].Delta[1] : BDS = -0.2276884764432907, mc-rs = -0.3739040195941925
CorrectPlayerMovePrediction : [7].Position[0] : BDS = 7.640145778656006, mc-rs = 7.61758279800415
CorrectPlayerMovePrediction : [7].Position[1] : BDS = 202.755859375, mc-rs = 202.1045684814453
CorrectPlayerMovePrediction : [8].Delta[0] : BDS = 0.018252868205308914, mc-rs = -0.0031815485563129187
CorrectPlayerMovePrediction : [8].Position[0] : BDS = 8.046558380126953, mc-rs = 7.910370349884033
```

#### `marche/saut-sprint`

Saut en sprint : élan de 0,2 vers l'avant, accélération de 0,0255 en l'air.

Écart connu : Le bot reste en l'air là où la correction le met. En hauteur, BDS suit alors une règle que le modèle ne reproduit pas (hauteur du client reprise à 0,3 bloc d'écart au premier atterrissage, pas au suivant), alors que le modèle redonne au dix-millième les corrections d'un bot qui retombe (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »).

```text
CorrectPlayerMovePrediction : (liste) : 10 élément(s) chez BDS, 9 chez mc-rs
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 202.6184844970703, mc-rs = 202.37319946289062
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 202.88973999023438, mc-rs = 202.6415252685547
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 202.91285705566406, mc-rs = 202.66464233398438
CorrectPlayerMovePrediction : [6].Delta[0] : BDS = 0.3318726420402527, mc-rs = 0.32631102204322815
CorrectPlayerMovePrediction : [6].Delta[1] : BDS = 0.33319997787475586, mc-rs = 0.2481359988451004
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 12.492146492004395, mc-rs = 12.54482364654541
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 202.04000854492188, mc-rs = 202.37319946289062
CorrectPlayerMovePrediction : [7].Delta[0] : BDS = 0.2188299596309662, mc-rs = 0.21567170321941376
CorrectPlayerMovePrediction : [7].Delta[1] : BDS = -0.15233518183231354, mc-rs = -0.2276884764432907
CorrectPlayerMovePrediction : [7].Position[0] : BDS = 14.314399719238281, mc-rs = 14.340372085571289
CorrectPlayerMovePrediction : [7].Position[1] : BDS = 202.7967987060547, mc-rs = 202.68775939941406
CorrectPlayerMovePrediction : [8].Delta[0] : BDS = 0.1242668479681015, mc-rs = 0.04409040883183479
CorrectPlayerMovePrediction : [8].Position[0] : BDS = 15.365100860595703, mc-rs = 15.322074890136719
CorrectPlayerMovePrediction : [9] : seulement chez BDS : {"Delta":[-0.005991443060338497,-0.07840000092983246,0],"OnGround":true,"Position":[15.541878700256348,201.62001037597656,0.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false… (210 car.)
```

<!-- parity:fin -->
