# Suite `montures` du banc de parité : résultats

Rapport de la suite `montures` (bateau conduit, corrections de type 1), lancée seule par
`bds-capture parity -only montures -report dev-docs/inventaire/banc-montures.md`. Relevé et méthode :
[`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md).

mc-rs y tourne avec `[movement] simulate_boats` (réglage de la suite) : il mène le bateau et corrige en type 1
comme BDS. Les harnais `reculer` et `tourner` échouent par un écart connu, le seuil de reprise de la position du client
pendant la conduite. Les harnais `suivre-*`, où le bot prédit le bateau comme le client, passent : ni BDS ni mc-rs ne
le corrigent. Hauteur et vitesse verticale comparées à 0,1 près à cause des vagues. Modèle du bateau, tolérance et
écarts restants : doc 44, paragraphes « Montures ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**11 harnais, 9 réussis, 2 échoués.**

### Suite `montures`

Bateau sur un bassin d'eau d'un bloc de profondeur, bordé de pierre ; mc-rs avec [movement] simulate_boats. Le bot monte d'un clic droit depuis le bord du bateau. Dans les premiers harnais, il reste à l'endroit du clic sans prédire le bateau : les deux serveurs mènent le bateau et le corrigent en type 1 toutes les 6 entrées avec sa position, sa vitesse, son lacet et sa vitesse de rotation, ce qui relève sa trajectoire. Les touches partent 3 entrées après une correction et durent un nombre d'entrées fixe, pour que les corrections tombent aux mêmes ticks de la conduite sur les deux serveurs. Dans les harnais suivre-*, le bot prédit le bateau comme le client et annonce sa position : aucun des deux ne le corrige. Hauteur et vitesse verticale comparées à 0,1 près (vagues du composant buoyant), le reste à 0,001. Fichier : `harnesses/98-montures.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `monter` | joueur | réussi |  |
| `avancer` | joueur | réussi |  |
| `immobile` | joueur | réussi |  |
| `reculer` | joueur | **échoué** | Le bot reste à l'endroit du clic sans prédire le bateau : quand le bateau s'en éloigne de moins de 0,1 bloc, BDS reprend la position du client selon une règle liée au mouvement (un tick sur deux en marche arrière ; 0,096 repris et 0,108 non au début d'un virage, alors qu'un bateau immobile ne reprend pas 0,08), mc-rs à 0,0775 près à chaque entrée (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : [1].Position[0] : BDS = 0.4727184772491455, mc-rs = 0.5 (20 écarts) |
| `tourner` | joueur | **échoué** | Le bot reste à l'endroit du clic sans prédire le bateau : quand le bateau s'en éloigne de moins de 0,1 bloc, BDS reprend la position du client selon une règle liée au mouvement (un tick sur deux en marche arrière ; 0,096 repris et 0,108 non au début d'un virage, alors qu'un bateau immobile ne reprend pas 0,08), mc-rs à 0,0775 près à chaque entrée (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »). CorrectPlayerMovePrediction : [1].Position[0] : BDS = 0.5, mc-rs = 0.6758189797401428 (20 écarts) |
| `avancer-apres-attente` | joueur | réussi |  |
| `suivre-immobile` | joueur | réussi |  |
| `suivre-avancer` | joueur | réussi |  |
| `suivre-reculer` | joueur | réussi |  |
| `suivre-tourner` | joueur | réussi |  |
| `suivre-avancer-gauche` | joueur | réussi |  |

### Détail des écarts

#### `montures/reculer`

Touche arrière tenue 3 s, puis relâchée 2 s, véhicule dans l'entrée : poussée arrière du bateau d'après les corrections de BDS.

Écart connu : Le bot reste à l'endroit du clic sans prédire le bateau : quand le bateau s'en éloigne de moins de 0,1 bloc, BDS reprend la position du client selon une règle liée au mouvement (un tick sur deux en marche arrière ; 0,096 repris et 0,108 non au début d'un virage, alors qu'un bateau immobile ne reprend pas 0,08), mc-rs à 0,0775 près à chaque entrée (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 0.4727184772491455, mc-rs = 0.5
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 0.45957934856414795, mc-rs = 0.5
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 0.4550055265426636, mc-rs = 0.5
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 0.4525719881057739, mc-rs = 0.5
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 0.4538893699645996, mc-rs = 0.5
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 0.45294615626335144, mc-rs = 0.5
CorrectPlayerMovePrediction : [7].Position[0] : BDS = 0.45399507880210876, mc-rs = 0.5
CorrectPlayerMovePrediction : [8].Position[0] : BDS = 0.4534282982349396, mc-rs = 0.5
CorrectPlayerMovePrediction : [9].Position[0] : BDS = 0.1723993420600891, mc-rs = 0.5
CorrectPlayerMovePrediction : [10].Position[0] : BDS = -0.10813236236572266, mc-rs = 0.5
CorrectPlayerMovePrediction : [11].Position[0] : BDS = -0.31198570132255554, mc-rs = 0.5
CorrectPlayerMovePrediction : [12].Position[0] : BDS = -0.372580349445343, mc-rs = 0.5
CorrectPlayerMovePrediction : [13].Position[0] : BDS = -0.3896940350532532, mc-rs = 0.5
CorrectPlayerMovePrediction : [14].Position[0] : BDS = -0.3945274353027344, mc-rs = 0.5
CorrectPlayerMovePrediction : [15].Position[0] : BDS = -0.3958924412727356, mc-rs = 0.5
CorrectPlayerMovePrediction : [16].Position[0] : BDS = -0.3962780237197876, mc-rs = 0.5
CorrectPlayerMovePrediction : [17].Position[0] : BDS = -0.39638692140579224, mc-rs = 0.5
CorrectPlayerMovePrediction : [18].Position[0] : BDS = -0.39641761779785156, mc-rs = 0.5
CorrectPlayerMovePrediction : [19].Position[0] : BDS = -0.39642632007598877, mc-rs = 0.5
CorrectPlayerMovePrediction : [20].Position[0] : BDS = -0.39642876386642456, mc-rs = 0.5
```

#### `montures/tourner`

Touche gauche seule tenue 3 s, puis relâchée 2 s : rotation du bateau et petite poussée d'une touche de côté seule.

Écart connu : Le bot reste à l'endroit du clic sans prédire le bateau : quand le bateau s'en éloigne de moins de 0,1 bloc, BDS reprend la position du client selon une règle liée au mouvement (un tick sur deux en marche arrière ; 0,096 repris et 0,108 non au début d'un virage, alors qu'un bateau immobile ne reprend pas 0,08), mc-rs à 0,0775 près à chaque entrée (dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Montures »).

```text
CorrectPlayerMovePrediction : [1].Position[0] : BDS = 0.5, mc-rs = 0.6758189797401428
CorrectPlayerMovePrediction : [2].Position[0] : BDS = 1.2326607704162598, mc-rs = 1.408479928970337
CorrectPlayerMovePrediction : [3].Position[0] : BDS = 1.8224074840545654, mc-rs = 1.9982266426086426
CorrectPlayerMovePrediction : [4].Position[0] : BDS = 1.9041121006011963, mc-rs = 2.0799312591552734
CorrectPlayerMovePrediction : [5].Position[0] : BDS = 1.4128615856170654, mc-rs = 1.5886807441711426
CorrectPlayerMovePrediction : [6].Position[0] : BDS = 0.5077160596847534, mc-rs = 0.683535099029541
CorrectPlayerMovePrediction : [7].Position[0] : BDS = -0.4977349042892456, mc-rs = -0.3352387249469757
CorrectPlayerMovePrediction : [8].Position[0] : BDS = -1.2617746591567993, mc-rs = -1.0992785692214966
CorrectPlayerMovePrediction : [9].Position[0] : BDS = -1.5180097818374634, mc-rs = -1.355513334274292
CorrectPlayerMovePrediction : [10].Position[0] : BDS = -1.1805531978607178, mc-rs = -1.0180562734603882
CorrectPlayerMovePrediction : [11].Position[0] : BDS = -0.6572704911231995, mc-rs = -0.4947732090950012
CorrectPlayerMovePrediction : [12].Position[0] : BDS = -0.4979201555252075, mc-rs = -0.33542266488075256
CorrectPlayerMovePrediction : [13].Position[0] : BDS = -0.45291486382484436, mc-rs = -0.290417343378067
CorrectPlayerMovePrediction : [14].Position[0] : BDS = -0.44020411372184753, mc-rs = -0.277706503868103
CorrectPlayerMovePrediction : [15].Position[0] : BDS = -0.43661415576934814, mc-rs = -0.2741166055202484
CorrectPlayerMovePrediction : [16].Position[0] : BDS = -0.43560028076171875, mc-rs = -0.27310270071029663
CorrectPlayerMovePrediction : [17].Position[0] : BDS = -0.4353139400482178, mc-rs = -0.27281635999679565
CorrectPlayerMovePrediction : [18].Position[0] : BDS = -0.4352330267429352, mc-rs = -0.27273547649383545
CorrectPlayerMovePrediction : [19].Position[0] : BDS = -0.4352101683616638, mc-rs = -0.2727126479148865
CorrectPlayerMovePrediction : [20].Position[0] : BDS = -0.4352037310600281, mc-rs = -0.27270621061325073
```

<!-- parity:fin -->
