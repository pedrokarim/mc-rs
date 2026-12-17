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
| `bruler` | objets | **échoué** | Feu : mc-rs ne brûle pas les objets au sol, le sac reste entier et son contenu n'en sort pas. AddItemActor : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs (5 écarts) |

### Détail des écarts

#### `sacs/bruler`

Sac tenant 7 blocs de terre jeté dans le feu (blocs de feu de z = 2 à 4) : l'objet brûle ; son contenu tombe-t-il ?

Écart connu : Feu : mc-rs ne brûle pas les objets au sol, le sac reste entier et son contenu n'en sort pas.

```text
AddItemActor : (liste) : 2 élément(s) chez BDS, 1 chez mc-rs
AddItemActor : [1] : seulement chez BDS : {"EntityRuntimeID":"$entity","EntityUniqueID":"$entity","FromFishing":false,"Item":{"Stack":{"BlockRuntimeID":"minecraft:dirt","BlockingTick":0,"CanBePlacedOn":[],"CanBreak":[],"Count":7,"ItemType":{"… (279 car.)
RemoveActor : (liste) : 2 élément(s) chez BDS, 0 chez mc-rs
RemoveActor : [0] : seulement chez BDS : {"EntityUniqueID":"$entity"}
RemoveActor : [1] : seulement chez BDS : {"EntityUniqueID":"$entity"}
```

<!-- parity:fin -->
