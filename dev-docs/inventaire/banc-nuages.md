# Suite « nuages » au banc de parité : résultats

Rapport de la suite `nuages` (`harnesses/90-nuages.json`), lancée seule par `bds-capture parity -only nuages`.
Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md), « Nuages d'effet ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**2 harnais, 1 réussis, 1 échoués.**

### Suite `nuages`

Nuages d'effet mesurés contre BDS : nuage d'une potion persistante lancée aux pieds du joueur, de son apparition à sa fin. Fichier : `harnesses/90-nuages.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `persistant-degats` | entites | **échoué** | Effet instantané : BDS applique ce nuage aux ticks 5, 10, 15, 20 puis 145 (blessure à 5, 15 et 145), règle non trouvée ; mc-rs suit la règle des autres effets, comme le souffle du dragon (un coup toutes les 20 ticks dans dragon/vol) : ticks 5, 45, 85, 125 et 165. coups reçus : (liste) : 3 élément(s) chez BDS, 5 chez mc-rs (26 écarts) |
| `persistant-regeneration` | entites | réussi |  |

### Détail des écarts

#### `nuages/persistant-degats`

Potion persistante de dégâts lancée tout droit vers le bas par un joueur sous Résistance IV, au centre d'une dalle de pierre avec un plafond à deux blocs qui l'empêche de sauter au coup : nuage, coups reçus, rayon et fin du nuage.

Écart connu : Effet instantané : BDS applique ce nuage aux ticks 5, 10, 15, 20 puis 145 (blessure à 5, 15 et 145), règle non trouvée ; mc-rs suit la règle des autres effets, comme le souffle du dragon (un coup toutes les 20 ticks dans dragon/vol) : ticks 5, 45, 85, 125 et 165.

```text
coups reçus : (liste) : 3 élément(s) chez BDS, 5 chez mc-rs
coups reçus : [3] : seulement chez mc-rs : {"EventData":14,"EventType":2}
coups reçus : [4] : seulement chez mc-rs : {"EventData":14,"EventType":2}
vie du joueur : (liste) : 5 élément(s) chez BDS, 9 chez mc-rs
vie du joueur : [0].Attributes : 14 élément(s) chez BDS, 1 chez mc-rs
vie du joueur : [0].Attributes[0].AttributeValue.Name : BDS = "minecraft:player.hunger", mc-rs = "minecraft:health"
vie du joueur : [0].Attributes[0].AttributeValue.Value : BDS = 20, mc-rs = 19.399999618530273
vie du joueur : [0].Attributes[1] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.saturation","Value":5},"Default":5,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [0].Attributes[2] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":0},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [0].Attributes[3] : seulement chez BDS : {"AttributeValue":{"Max":24791,"Min":0,"Name":"minecraft:player.level","Value":0},"Default":0,"DefaultMax":24791,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [1].Attributes[0].AttributeValue.Value : BDS = 19.399999618530273, mc-rs = 18.799999237060547
vie du joueur : [2].Attributes : 1 élément(s) chez BDS, 3 chez mc-rs
vie du joueur : [2].Attributes[0].AttributeValue.Name : BDS = "minecraft:health", mc-rs = "minecraft:player.saturation"
vie du joueur : [2].Attributes[0].AttributeValue.Value : BDS = 18.799999237060547, mc-rs = 4
vie du joueur : [2].Attributes[0].Default : BDS = 20, mc-rs = 5
vie du joueur : [2].Attributes[1] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [2].Attributes[2] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:health","Value":19.799999237060547},"Default":20,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes : 5 élément(s) chez BDS, 1 chez mc-rs
vie du joueur : [3].Attributes[0].AttributeValue.Value : BDS = 19.799999237060547, mc-rs = 19.19999885559082
vie du joueur : [3].Attributes[1] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes[2] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes[3] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.saturation","Value":4},"Default":5,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [4].Attributes[0].AttributeValue.Value : BDS = 19.19999885559082, mc-rs = 18.599998474121094
vie du joueur : [5] : seulement chez mc-rs : {"Attributes":[{"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.saturation","Value":2},"Default":5,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]},{"AttributeValue":{"Max":20,"Min":0,"Name"… (452 car.)
vie du joueur : [6] : seulement chez mc-rs : {"Attributes":[{"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:health","Value":18.999998092651367},"Default":20,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}]}
… 1 écart(s) de plus
```

<!-- parity:fin -->
