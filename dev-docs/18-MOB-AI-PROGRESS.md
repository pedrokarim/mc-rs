# 18 – IA des mobs : suivi

Suivi des chantiers sur les mobs. Le fonctionnement est décrit dans [`18-MOB-AI.md`](18-MOB-AI.md), l'état des
lieux dans [`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](19-MOB-SYSTEM-ETAT-DES-LIEUX.md). Les chiffres viennent des
scénarios de `scripts/dev/bds_capture/scenarios/` joués sur BDS 1.26.66.1 et sur mc-rs (même graine, mêmes
commandes) ; « avant » est le binaire de `main` au 2026-12-04, avant ce chantier.

## Audit de décembre 2026

Les mobs étaient jugés « catastrophiques en jeu ». L'audit a comparé mc-rs à BDS :
mouvement, apparition, puis coût par mob.

### Mouvement

Causes trouvées : l'IA et la physique tournaient à chaque tick serveur (100 par seconde) avec des constantes
de Java prévues pour 20 ; le serveur envoyait la position d'un mob en marche par deux paquets à la fois,
MoveActorAbsolute et SetActorMotion.
Corrigé par la physique relevée sur BDS, l'IA et l'envoi au tick de jeu (`mob_physics.rs`, `mob_network.rs`).

| Mesure (`mobs_movement.json`) | BDS | avant | après |
|---|---|---|---|
| Vache qui erre, vitesse médiane sur 1 s | 1,48 blocs/s | 3,82 | 1,66 |
| Zombie qui poursuit | 2,24 blocs/s | 4,41 | 2,06 |
| Creeper qui poursuit | 2,67 blocs/s | 4,49 | 2,43 |
| Recul d'un coup de poing | ≈ 2,0 blocs, 1,15 de haut | 13 blocs, 3,4 de haut | ≈ 2,04 blocs, 1,15 de haut |
| Paquets pour la vache qui erre (30 s) | 296 MoveActorDelta | 173 MoveActorAbsolute et 173 SetActorMotion | 356 MoveActorDelta |
| Dont « regard seul » (tête qui tourne, sans position) | 68 | 0 | 35 |

Le regard au repos est l'écart que signalait aussi le harnais `mobs/cochons-errants` de
[`38-PARITE-BDS.md`](38-PARITE-BDS.md).

### Apparition

Scénario `mobs_spawn.json` : joueur immobile en surface au point d'apparition, dix minutes de nuit puis dix de
jour, cycle jour/nuit arrêté, mobs tués au début de chaque étape. Groupes apparus à moins de 47 blocs.

| Étape | BDS | avant | après |
|---|---|---|---|
| Nuit : groupes, mobs | 80, 111 | 39 monstres, 49 slimes et 9 phantoms | 162, 209 |
| Nuit : surface, grotte (groupes) | 49, 31 | aucun animal, rien en grotte | 143, 19 |
| Jour : groupes, mobs | 69, 96 | non relevé | 70, 99 |
| Jour : surface, grotte (groupes) | 20, 49 | non relevé | 34, 36 |
| Mobs présents la nuit, à 4, 6, 8 et 10 min | 28, 32, 30, 31 | non relevé | 26, 25, 27, 29 |
| Durée de vie médiane d'un mob retiré | 45 s | 19 s (avant la correction de la disparition) | 40 s |

Détail par espèce dans 18-MOB-AI, section « Apparition naturelle ».

Corrections, chacune motivée par un écart de cette mesure :

- algorithme de Bedrock (chunks simulés, colonne lue de haut en bas, surface puis grottes,
  catégorie au point, plafonds par 9 × 9 chunks, troupeau au même point, conditions de bedrock-samples) ;
  l'ancien spawner faisait apparaître slimes et phantoms partout, aucun animal la nuit, rien en grotte.
- plafond et `density_limit` vérifiés à chaque membre du troupeau (chauves-souris par huit,
  zombies par trois en moyenne avant).
- mesure faussée un temps par `/spreadplayers`, qui posait le joueur à y = 128 (le bot restait en l'air, hors
  de portée du spawner) ; corrigé depuis dans le chantier des commandes, qui pose le joueur au sol.
- un mob ne disparaît au hasard qu'après 30 s sans coup reçu, compté depuis son apparition (61
  des 307 mobs retirés l'étaient dans leurs cinq premières secondes, 8 sur 199 chez BDS) ; les animaux
  disparaissent aussi, comme chez BDS (28 des 38 animaux apparus retirés sans `/kill`).

Écarts qui restent : la nuit, en surface, mc-rs renouvelle ses mobs deux à trois fois plus que BDS pour une
population présente comparable (135 mobs retirés entre 42 et 44 blocs, 55 chez BDS ; cause non trouvée) ; les
grottes donnent un tiers de groupes de moins ; aucun animal la nuit (ceux de BDS sont tous apparus dans une
même zone de 9 × 17 blocs).

### Coût

Banc `run_cost.sh` (scratch de l'audit, non versionné) : un joueur simulé (`mc-rs-sim`) immobile en créatif,
la nuit, apparition naturelle coupée ; 100 zombies et 100 vaches invoqués autour de lui sur le monde de test ;
`/timings` remis à zéro après 20 s, relu après 60 s. Trois passes alternées par binaire, sur une machine
partagée avec d'autres compilations (la charge totale variait de 6 à 66 %).

| Phase `/timings` | avant (3 passes) | après (3 passes) |
|---|---|---|
| `mobs` : part du temps de la boucle | 9,0 %, 14,2 %, 14,6 % | 7,1 %, 4,7 %, 3,1 % |
| `mobs` : temps moyen par tick serveur | 0,90, 1,42, 1,46 ms | 0,73, 0,47, 0,31 ms |
| `entity_moves` (envoi, à part avant) | 0,2 à 0,5 % | compris dans `mobs` |
| TPS moyen sur 1 min | 19,99 | 19,62, 19,99, 19,98 |

Sur la médiane des passes, le tick des mobs coûte environ trois fois moins. Le coût de BDS n'est pas
mesurable de l'extérieur ; seule la cadence d'envoi l'est (section « Mouvement »).

## Reste à faire

Écarts mesurés :

- propriétés d'entité (SetActorData), UpdateAttributes, MobEquipment et MobArmourEquipment envoyés par BDS à
  l'apparition ;
- seuil d'envoi des angles de BDS (tête qui saute après un silence) ;
- écarts d'apparition ci-dessus.

Non mesuré, à relever sur BDS avant d'y toucher : nage et physique dans l'eau, mobs volants, durée des pauses
de l'errance, fuite, nourriture tenue, reproduction, tir à l'arc, mèche du creeper, cadence des coups,
flèches et boules de feu (encore au tick serveur), traction de la laisse (réglée pour 100 ticks par seconde
dans `entity_interact/animals.rs`).

Absent : slimes et phantoms naturels, baisse de lumière par la pluie, huit règles d'apparition sans
`MobKind`, effets de statut sur les mobs (guérison du villageois zombie), peintures, équipement du
porte-armure, inventaire des chevaux et des lamas, bateau mené par le serveur.

## Historique

Avant décembre 2026, ce fichier suivait des phases (sons, IA hostile, physique, IA passive, extension à 73
mobs) cochées d'après le code, sans mesure contre BDS. L'audit a montré que plusieurs d'entre elles ne
tenaient pas en jeu (vitesse, saut, envoi, apparition). Ce qui reste de ce travail et n'a pas été mesuré est
listé dans 19-MOB-SYSTEM-ETAT-DES-LIEUX, section « Présent dans le code, non mesuré ».
