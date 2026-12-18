# Suite `glace` du banc de parité : résultats

Rapport de la suite `glace` (joueur sur la glace, la glace compacte et la glace bleue mené par le serveur, corrections
de type 0), lancée seule par `bds-capture parity -only glace -report dev-docs/inventaire/banc-glace.md`. mc-rs y tourne
avec `[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 4 réussis, 2 échoués.**

### Suite `glace`

Joueur sur des bandes de glace, de glace compacte et de glace bleue, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot marche comme le client avec le glissement du bloc (option slip) : aucun des deux serveurs ne le corrige. Dans les autres, le bot tient les touches sans bouger : les deux serveurs le corrigent. mc-rs passe par RakNet. Fichier : `harnesses/96-glace.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `suivre-glace` | joueur | réussi |  |
| `suivre-glace-compacte` | joueur | réussi |  |
| `suivre-glace-bleue` | joueur | réussi |  |
| `suivre-glace-sprint` | joueur | réussi |  |
| `glace` | joueur | **échoué** | au départ d'un bot immobile, BDS reprend le client un temps puis le lâche : sa première correction a une vitesse un peu différente de celle de mc-rs (0,1166 contre 0,1180 sur la glace), puis les suivantes ont les mêmes paliers (glissement 0,8918 puis 0,9 par entrée). C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : [0].Delta[0] : BDS = 0.11656367778778076, mc-rs = 0.11798258870840073 (9 écarts) |
| `glace-bleue` | joueur | **échoué** | au départ d'un bot immobile, BDS reprend le client un temps puis le lâche : sa première correction a une vitesse un peu différente de celle de mc-rs (0,1166 contre 0,1180 sur la glace), puis les suivantes ont les mêmes paliers (glissement 0,8918 puis 0,9 par entrée). C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 7 chez mc-rs (10 écarts) |

### Détail des écarts

#### `glace/glace`

Le bot immobile tient la touche avant 2 s sur la glace : les deux serveurs le font glisser et le corrigent.

Écart connu : au départ d'un bot immobile, BDS reprend le client un temps puis le lâche : sa première correction a une vitesse un peu différente de celle de mc-rs (0,1166 contre 0,1180 sur la glace), puis les suivantes ont les mêmes paliers (glissement 0,8918 puis 0,9 par entrée). C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = 0.11656367778778076, mc-rs = 0.11798258870840073
CorrectPlayerMovePrediction : [0].Position[0] : BDS = 2.3180758953094482, mc-rs = 2.3341922760009766
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 3.2492170333862305, mc-rs = 3.2718505859375
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 4.337411880493164, mc-rs = 4.363323211669922
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 5.504610061645508, mc-rs = 5.53217077255249
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 6.711550712585449, mc-rs = 6.739941596984863
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 7.873445510864258, mc-rs = 7.9022536277771
CorrectPlayerMovePrediction : [6].Delta[0] : BDS = 0.07304713875055313, mc-rs = 0.06070491671562195
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 8.540390968322754, mc-rs = 8.637479782104492
```

#### `glace/glace-bleue`

Le bot immobile tient la touche avant 2 s sur la glace bleue.

Écart connu : au départ d'un bot immobile, BDS reprend le client un temps puis le lâche : sa première correction a une vitesse un peu différente de celle de mc-rs (0,1166 contre 0,1180 sur la glace), puis les suivantes ont les mêmes paliers (glissement 0,8918 puis 0,9 par entrée). C'est la règle de la marche lente, pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : (liste) : 8 élément(s) chez BDS, 7 chez mc-rs
CorrectPlayerMovePrediction : [0].Delta[0] : BDS = 0.12131363898515701, mc-rs = 0.12022551149129868
CorrectPlayerMovePrediction : [0].Position[0] : BDS = 2.2429449558258057, mc-rs = 2.335878849029541
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 3.2015039920806885, mc-rs = 3.289339065551758
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 4.326059341430664, mc-rs = 4.411183834075928
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 5.538825035095215, mc-rs = 5.622509479522705
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 6.798467636108398, mc-rs = 6.881385803222656
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 8.019561767578125, mc-rs = 8.102071762084961
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 8.751882553100586, mc-rs = 8.834177017211914
CorrectPlayerMovePrediction : [7] : seulement chez BDS : {"Delta":[-0.013920792378485203,-0.07840000092983246,0],"OnGround":true,"Position":[9.221599578857422,201.62001037597656,-3.5],"PredictionType":0,"Rotation":[0,0],"VehicleAngularVelocity":{"set":false… (210 car.)
```

<!-- parity:fin -->
