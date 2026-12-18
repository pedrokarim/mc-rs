# Suite `echelles` du banc de parité : résultats

Rapport de la suite `echelles` (joueur sur une échelle et sur une liane mené par le serveur, corrections de type 0),
lancée seule par `bds-capture parity -only echelles -report dev-docs/inventaire/banc-echelles.md`. mc-rs y tourne avec
`[movement] simulate_players`. Modèle, relevés et écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md),
« Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 8 réussis, 1 échoués.**

### Suite `echelles`

Joueur sur une échelle et sur une liane, posées contre un mur de pierre de 16 blocs de haut, mc-rs avec [movement] simulate_players. Dans les harnais suivre-*, le bot grimpe lui-même (0,2 par entrée vers le haut touche avant tenue, chute limitée à 0,2 par entrée) et annonce sa position : aucun des deux serveurs ne le corrige. Dans les autres, le bot tient les touches sans bouger (étape stay : il ne tombe pas) et les serveurs le corrigent. mc-rs passe par RakNet. Fichier : `harnesses/96-echelles.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `echelle-monte` | joueur | réussi |  |
| `liane-monte` | joueur | réussi |  |
| `echelle-glisse` | joueur | **échoué** | mc-rs reprend toujours un client immobile qui descend de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse glisser et le corrige (règle de la marche lente, doc 44, Joueur à pied). CorrectPlayerMovePrediction : [7].Position[1] : BDS = 208.77627563476562, mc-rs = 208.80906677246094 (9 écarts) |
| `echelle-immobile` | joueur | réussi |  |
| `echelle-accroupi` | joueur | réussi |  |
| `liane-immobile` | joueur | réussi |  |
| `suivre-echelle` | joueur | réussi |  |
| `suivre-echelle-court` | joueur | réussi |  |
| `suivre-liane` | joueur | réussi |  |

### Détail des écarts

#### `echelles/echelle-glisse`

Comme echelle-monte, puis une seconde sans touche : le joueur glisse vers le bas.

Écart connu : mc-rs reprend toujours un client immobile qui descend de moins de 0,1 par entrée ; BDS le reprend un temps, puis le laisse glisser et le corrige (règle de la marche lente, doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : [7].Position[1] : BDS = 208.77627563476562, mc-rs = 208.80906677246094
CorrectPlayerMovePrediction : [8].Position[1] : BDS = 207.94265747070312, mc-rs = 207.6090850830078
CorrectPlayerMovePrediction : [9].Position[1] : BDS = 207.10903930664062, mc-rs = 206.4091033935547
CorrectPlayerMovePrediction : [10].Position[1] : BDS = 206.27542114257812, mc-rs = 205.20912170410156
CorrectPlayerMovePrediction : [11].Position[1] : BDS = 205.44180297851562, mc-rs = 204.00914001464844
CorrectPlayerMovePrediction : [12].Position[1] : BDS = 204.60818481445312, mc-rs = 202.8091583251953
CorrectPlayerMovePrediction : [13].Delta[1] : BDS = -0.274399995803833, mc-rs = -0.07840000092983246
CorrectPlayerMovePrediction : [13].OnGround : BDS = false, mc-rs = true
CorrectPlayerMovePrediction : [13].Position[1] : BDS = 203.77456665039062, mc-rs = 201.6199951171875
```

<!-- parity:fin -->
