# Suite `echafaudage-mouvement` du banc de parité : résultats

Rapport de la suite `echafaudage-mouvement` (joueur dans l'échafaudage mené par le serveur, corrections de type 0),
lancée seule par `bds-capture parity -only echafaudage-mouvement -report
dev-docs/inventaire/banc-echafaudage-mouvement.md`. mc-rs y tourne avec `[movement] simulate_players`. Modèle, relevés et
écarts : [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](../44-MOUVEMENT-ET-SOUS-CHUNKS.md), « Joueur à pied ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**9 harnais, 7 réussis, 2 échoués.**

### Suite `echafaudage-mouvement`

Joueur dans l'échafaudage, mc-rs avec [movement] simulate_players : une tour d'un bloc de côté et de six de haut, et un plancher d'échafaudage posé sur la pierre. Dans les harnais descend-vite-*, le bot accroupi descend lui-même plus vite que le serveur ne le permet et annonce sa position ; dans les autres, il tient les touches sans bouger (étape stay : il ne tombe pas) et les serveurs le corrigent. mc-rs passe par RakNet. Fichier : `harnesses/96-echafaudage-mouvement.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `monte` | joueur | réussi |  |
| `immobile-dedans` | joueur | réussi |  |
| `immobile-dessus` | joueur | réussi |  |
| `descend-vite-dessus` | joueur | réussi |  |
| `descend-vite-dedans` | joueur | réussi |  |
| `descend-dedans` | joueur | **échoué** | BDS corrige un client immobile qui descend tous les 0,75 de hauteur, mc-rs tous les 0,9 (vitesse de 0,15 par entrée, la même chez les deux quand le client bouge, harnais descend-vite-*) : la règle de BDS pour un client immobile n'est pas relevée (doc 44, Joueur à pied). CorrectPlayerMovePrediction : [1].Position[1] : BDS = 203.1200714111328, mc-rs = 202.97006225585938 (4 écarts) |
| `descend-dessus` | joueur | **échoué** | même écart que descend-dedans. CorrectPlayerMovePrediction : [1].Position[1] : BDS = 206.1200714111328, mc-rs = 205.97006225585938 (7 écarts) |
| `marche-dessus` | joueur | réussi |  |
| `traverse` | joueur | réussi |  |

### Détail des écarts

#### `echafaudage-mouvement/descend-dedans`

Le bot accroupi dans la tour ne bouge pas : les serveurs descendent le corps jusqu'au sol et le corrigent en chemin.

Écart connu : BDS corrige un client immobile qui descend tous les 0,75 de hauteur, mc-rs tous les 0,9 (vitesse de 0,15 par entrée, la même chez les deux quand le client bouge, harnais descend-vite-*) : la règle de BDS pour un client immobile n'est pas relevée (doc 44, Joueur à pied).

```text
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 203.1200714111328, mc-rs = 202.97006225585938
CorrectPlayerMovePrediction : [2].Delta[1] : BDS = -0.2175552248954773, mc-rs = -0.1470000147819519
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 202.3780975341797, mc-rs = 202.07009887695312
CorrectPlayerMovePrediction : [3].Delta[1] : BDS = -0.07840000092983246, mc-rs = -0.1470000147819519
```

#### `echafaudage-mouvement/descend-dessus`

Le même bot accroupi, depuis le haut de la tour.

Écart connu : même écart que descend-dedans.

```text
CorrectPlayerMovePrediction : [1].Position[1] : BDS = 206.1200714111328, mc-rs = 205.97006225585938
CorrectPlayerMovePrediction : [2].Position[1] : BDS = 205.37010192871094, mc-rs = 205.07009887695312
CorrectPlayerMovePrediction : [3].Position[1] : BDS = 204.62013244628906, mc-rs = 204.17013549804688
CorrectPlayerMovePrediction : [4].Position[1] : BDS = 203.8701629638672, mc-rs = 203.27017211914062
CorrectPlayerMovePrediction : [5].Delta[1] : BDS = -0.22246001660823822, mc-rs = -0.1470000147819519
CorrectPlayerMovePrediction : [5].Position[1] : BDS = 203.12318420410156, mc-rs = 202.37020874023438
CorrectPlayerMovePrediction : [6].Position[1] : BDS = 202.62001037597656, mc-rs = 201.6199951171875
```

<!-- parity:fin -->
