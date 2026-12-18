# Suite « nuages » au banc de parité : résultats

Rapport de la suite `nuages` (`harnesses/90-nuages.json`), lancée seule par `bds-capture parity -only nuages`.
Méthode et écarts commentés : [`18-MOB-AI.md`](../18-MOB-AI.md), « Nuages d'effet ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**3 harnais, 2 réussis, 1 échoués.**

### Suite `nuages`

Nuages d'effet mesurés contre BDS : nuage d'une potion persistante lancée aux pieds du joueur, de son apparition à sa fin. Fichier : `harnesses/90-nuages.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `persistant-degats` | entites | **échoué** | Attributs du joueur : au premier coup, BDS envoie ses 14 attributs (faim, saturation, niveau…) avec la vie, mc-rs la vie seule ; à la régénération naturelle qui suit, BDS envoie la vie seule puis la vie, l'épuisement et la saturation, mc-rs un seul paquet. Coups, rayon et fin du nuage conformes. vie du joueur : [0].Attributes : 14 élément(s) chez BDS, 1 chez mc-rs (24 écarts) |
| `persistant-degats-cochon` | entites | réussi |  |
| `persistant-regeneration` | entites | réussi |  |

### Détail des écarts

#### `nuages/persistant-degats`

Potion persistante de dégâts lancée tout droit vers le bas par un joueur sous Résistance IV, au centre d'une dalle de pierre avec un plafond à deux blocs qui l'empêche de sauter au coup : nuage, coups reçus, rayon et fin du nuage.

Écart connu : Attributs du joueur : au premier coup, BDS envoie ses 14 attributs (faim, saturation, niveau…) avec la vie, mc-rs la vie seule ; à la régénération naturelle qui suit, BDS envoie la vie seule puis la vie, l'épuisement et la saturation, mc-rs un seul paquet. Coups, rayon et fin du nuage conformes.

```text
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
vie du joueur : [2].Attributes[1] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:health","Value":19.799999237060547},"Default":20,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [2].Attributes[2] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes : 5 élément(s) chez BDS, 1 chez mc-rs
vie du joueur : [3].Attributes[0].AttributeValue.Value : BDS = 19.799999237060547, mc-rs = 19.19999885559082
vie du joueur : [3].Attributes[1] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes[2] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":2},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [3].Attributes[3] : seulement chez BDS : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.saturation","Value":4},"Default":5,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [4].Attributes : 1 élément(s) chez BDS, 3 chez mc-rs
vie du joueur : [4].Attributes[0].AttributeValue.Name : BDS = "minecraft:health", mc-rs = "minecraft:player.saturation"
vie du joueur : [4].Attributes[0].AttributeValue.Value : BDS = 19.19999885559082, mc-rs = 2
vie du joueur : [4].Attributes[0].Default : BDS = 20, mc-rs = 5
vie du joueur : [4].Attributes[1] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:health","Value":20},"Default":20,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
vie du joueur : [4].Attributes[2] : seulement chez mc-rs : {"AttributeValue":{"Max":20,"Min":0,"Name":"minecraft:player.exhaustion","Value":0},"Default":0,"DefaultMax":20,"DefaultMin":0,"Modifiers":[]}
```

<!-- parity:fin -->
