# Suite `villages-restes` du banc de parité : résultats

Rapport de la suite `villages-restes` (noyé de jour et de nuit devant un villageois au sec, prix d'un villageois
guéri, poursuite d'un villageois par un noyé et par un zombie), lancée seule par `bds-capture parity -only villages-restes`. Méthode et écarts commentés :
[`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](../19-MOB-SYSTEM-ETAT-DES-LIEUX.md), « Zombification et guérison des villageois ».

Le 18 décembre 2026, `noye-jour`, `noye-nuit`, `poursuite-noye` et `poursuite-zombie` ont été lancés ensemble ; les lignes de `guerison-prix` et `guerison-heros`, qui durent plus de cinq minutes chacun et ne font pas intervenir la fuite du villageois, viennent de leurs passes du même jour. Pour `guerison-heros`, le banc compare l'écran ; les prix des offres, lus dans les deux captures, sont les mêmes (32 chairs putréfiées à 9, 22 verrues du Nether à 4). Les deux poursuites échouent sur l'écart décrit dans leur colonne.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**6 harnais, 4 réussis, 2 échoués.**

### Suite `villages-restes`

Restes des villages sur BDS 1.26.70.3 : cibles du noyé selon l'heure, prix d'un villageois guéri. Monde plat en créatif. Fichier : `harnesses/88-villages-restes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `noye-jour` | villages | réussi |  |
| `noye-nuit` | villages | réussi |  |
| `guerison-prix` | villages | réussi |  |
| `guerison-heros` | villages | réussi |  |
| `poursuite-noye` | villages | **échoué** | Le villageois de BDS s'arrête par moments entre deux fuites alors que le mort-vivant est à moins de 5 blocs, et reçoit son premier coup 7 s après l'apparition en moyenne (un sur huit n'est pas touché) ; celui de mc-rs enchaîne les fuites et n'est pas touché en 12 s. Le but `avoid_mob_type` de BDS 1.26.52.3 (canUse, canContinueToUse, stop, recherche de la menace) n'a ni délai ni temps de recharge : la pause vient d'un autre comportement du villageois, pas encore trouvé. Vitesses du villageois et du mort-vivant égales à celles de BDS. mouvement minecraft:villager_v2 (first_hurt) : BDS premier coup reçu en 5.82 s en moyenne (8 entités : [5.45 7.34 6.80 5.71 7.19 6.05 4.21 3.85]) ; mc-rs premier coup reçu en 11.70 s en moyenne (8 entités : [>11.69 >11.6… |
| `poursuite-zombie` | villages | **échoué** | Le villageois de BDS s'arrête par moments entre deux fuites alors que le mort-vivant est à moins de 5 blocs, et reçoit son premier coup 7 s après l'apparition en moyenne (un sur huit n'est pas touché) ; celui de mc-rs enchaîne les fuites et n'est pas touché en 12 s. Le but `avoid_mob_type` de BDS 1.26.52.3 (canUse, canContinueToUse, stop, recherche de la menace) n'a ni délai ni temps de recharge : la pause vient d'un autre comportement du villageois, pas encore trouvé. Vitesses du villageois et du mort-vivant égales à celles de BDS. mouvement minecraft:villager_v2 (first_hurt) : BDS premier coup reçu en 6.46 s en moyenne (8 entités : [7.90 5.76 6.81 6.15 7.44 6.85 3.65 7.09]) ; mc-rs premier coup reçu en 11.69 s en moyenne (8 entités : [>11.69 >11.6… |

### Détail des écarts

#### `villages-restes/poursuite-noye`

Poursuite d'un villageois par un noyé, de nuit, au sec, dans une cage de 17 × 17 sous un plafond : huit essais de 10 s, le noyé à 5 blocs du villageois. Délai du premier coup reçu par le villageois et vitesse du noyé.

Écart connu : Le villageois de BDS s'arrête par moments entre deux fuites alors que le mort-vivant est à moins de 5 blocs, et reçoit son premier coup 7 s après l'apparition en moyenne (un sur huit n'est pas touché) ; celui de mc-rs enchaîne les fuites et n'est pas touché en 12 s. Le but `avoid_mob_type` de BDS 1.26.52.3 (canUse, canContinueToUse, stop, recherche de la menace) n'a ni délai ni temps de recharge : la pause vient d'un autre comportement du villageois, pas encore trouvé. Vitesses du villageois et du mort-vivant égales à celles de BDS.

```text
mouvement minecraft:villager_v2 (first_hurt) : BDS premier coup reçu en 5.82 s en moyenne (8 entités : [5.45 7.34 6.80 5.71 7.19 6.05 4.21 3.85]) ; mc-rs premier coup reçu en 11.70 s en moyenne (8 entités : [>11.69 >11.68 >11.68 >11.69 >11.83 >11.69 >11.69 >11.69])
```

#### `villages-restes/poursuite-zombie`

Poursuite d'un villageois par un zombie, de nuit, au sec, dans une cage de 17 × 17 sous un plafond : huit essais de 10 s, le zombie à 5 blocs du villageois. Délai du premier coup reçu par le villageois et vitesse du zombie.

Écart connu : Le villageois de BDS s'arrête par moments entre deux fuites alors que le mort-vivant est à moins de 5 blocs, et reçoit son premier coup 7 s après l'apparition en moyenne (un sur huit n'est pas touché) ; celui de mc-rs enchaîne les fuites et n'est pas touché en 12 s. Le but `avoid_mob_type` de BDS 1.26.52.3 (canUse, canContinueToUse, stop, recherche de la menace) n'a ni délai ni temps de recharge : la pause vient d'un autre comportement du villageois, pas encore trouvé. Vitesses du villageois et du mort-vivant égales à celles de BDS.

```text
mouvement minecraft:villager_v2 (first_hurt) : BDS premier coup reçu en 6.46 s en moyenne (8 entités : [7.90 5.76 6.81 6.15 7.44 6.85 3.65 7.09]) ; mc-rs premier coup reçu en 11.69 s en moyenne (8 entités : [>11.69 >11.69 >11.69 >11.69 >11.69 >11.69 >11.69 >11.69])
```

<!-- parity:fin -->
