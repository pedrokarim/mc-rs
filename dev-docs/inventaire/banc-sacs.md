# Suite `sacs` du banc de parité : résultats

Rapport de la suite `sacs` (sacs et leurs seize teintes : objets rangés et sortis, poids, sac vidé, jeté, ramassé,
gardé à la reconnexion), lancée seule par `bds-capture parity -only sacs -report dev-docs/inventaire/banc-sacs.md`.
Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Usage des objets ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**17 harnais, 16 réussis, 1 échoués.**

### Suite `sacs`

Sacs (BDS 1.26.70.3) : objets rangés dans un sac et sortis par des demandes de pile sur son conteneur dynamique (63, numéro bundle_id du sac), poids des piles, sac vidé en l'utilisant, sac jeté. Fichier : `harnesses/97-sacs.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `ranger` | objets | réussi |  |
| `ranger-autre-case` | objets | réussi |  |
| `refus-case-occupee` | objets | réussi |  |
| `sortir` | objets | réussi |  |
| `trop-lourd` | objets | réussi |  |
| `juste-assez` | objets | réussi |  |
| `plein` | objets | réussi |  |
| `vider` | objets | réussi |  |
| `vider-encore` | objets | réussi |  |
| `vider-vide` | objets | réussi |  |
| `reconnexion` | objets | réussi |  |
| `jeter` | objets | réussi |  |
| `ramasser` | objets | réussi |  |
| `apres-ramassage` | objets | réussi |  |
| `sac-dans-un-sac` | objets | réussi |  |
| `teintes` | objets | réussi |  |
| `bruler` | objets | **échoué** | Le sac brûle et libère son contenu. La position et la vitesse initiales du contenu varient avec le jet du sac et celui des objets. Le banc compare la vitesse séparément avec une tolérance de 0,05. AddItemActor : [1].Position[0] : BDS = 0.49799907207489014, mc-rs = 0.4815397560596466 (4 écarts) |

### Détail des écarts

#### `sacs/bruler`

Sac tenant 7 blocs de terre jeté dans le feu (blocs de feu de z = 2 à 4) : l'objet brûle ; son contenu tombe-t-il ?

Écart connu : Le sac brûle et libère son contenu. La position et la vitesse initiales du contenu varient avec le jet du sac et celui des objets. Le banc compare la vitesse séparément avec une tolérance de 0,05.

```text
AddItemActor : [1].Position[0] : BDS = 0.49799907207489014, mc-rs = 0.4815397560596466
AddItemActor : [1].Position[2] : BDS = 2.416755199432373, mc-rs = 2.5916342735290527
AddItemActor, vitesse : [1].Velocity[0] : BDS = 0.07711250334978104, mc-rs = -0.032118797302246094
AddItemActor, vitesse : [1].Velocity[2] : BDS = 0.020726442337036133, mc-rs = -0.053078543394804
```

<!-- parity:fin -->
