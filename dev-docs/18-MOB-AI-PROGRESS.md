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

## Deuxième vague (décembre 2026)

### Apparition

Les feuilles ne sont plus un sol d'apparition, et le sol sous un arbre compte comme surface. Monde plat, nuit,
5 min, feuilles de chêne sur la moitié de l'anneau : mobs sur les feuilles, dessous et à découvert, BDS 0, 19
et 21 ; mc-rs avant 22, 78 et 17 ; après 0, 21 et 29. Scénario `mobs_spawn.json` (graine 3), groupes la nuit
en grotte et en surface : BDS 44 et 67 ; mc-rs avant 9 et 114 ; après 50 et 58.

Les animaux de nuit de BDS apparaissent tous autour d'une mare de lave proche du point d'apparition, absente
du monde de mc-rs : l'écart vient du générateur de terrain, pas du spawner.

### Paquets d'apparition

Propriétés d'entité, métadonnées relevées par type, UpdateAttributes, équipement tiré dans la table de la
définition : détail et chiffres dans 18-MOB-AI, section « Apparition d'un mob chez les joueurs ».

### Combat

Suite de parité `survie-combat`, cinq harnais :

| Passe | Réussis | Ce qui a changé avant la passe |
|---|---|---|
| 1 | 1 (armure) | état de `main` |
| 5 | 1 | délai de 10 ticks, cause dans l'ActorEvent 2, armure des mobs, mort comme BDS |
| 7 | 2 (zombie-attaque en plus) | boîte d'attaque du zombie, pieds du joueur pour l'IA, recherche de cible toutes les 10 ticks, coup toutes les 20 ticks (21 avant), feu dès l'apparition, ActorEvent 67 au joueur qui invoque |
| 8 | 2 | tir du squelette selon `ranged_attack` |

Sur la passe 8, le zombie meurt au troisième coup d'épée des deux côtés, et le squelette tire sa première flèche
3,2 s après son apparition (3,1 s chez BDS). Les trois harnais en
échec le sont pour des raisons hors du code des mobs ou non trouvées : ordre des ActorEvent selon le moment des
coups du bot, coups du bot qui ne touchent pas le squelette de BDS, usure qui en découle.

Relevés hors de la suite, sur BDS puis sur mc-rs : feu transmis par un zombie qui brûle (rien en facile, 2 s à
chaque coup en normal et en difficile), armure naturelle de 75 espèces, distances d'amorçage du creeper
(3,10 et 6,6 blocs de centre à centre). Détail dans 18-MOB-AI, section « Combat ».

BDS renvoie tout l'inventaire du joueur au tick qui suit chacun de ses coups ; mc-rs aussi depuis le
2026-12-05.

### Vague 2

Mesuré sur BDS, porté, puis rejoué sur mc-rs avec le même scénario (détail dans 18-MOB-AI) :

- araignée : montée des murs, neutre de jour, prise de cible (clé 6 puis ANGRY), cible gardée 3 s, saut sur
  la cible ;
- eau : nage vers le haut, chute dans l'eau, réserve d'air et noyade (mort en 15,0 s des deux côtés) ;
- œufs d'apparition, et son « spawn » après l'AddActor d'un mob invoqué ;
- fuite après un coup, nourriture tenue (drapeau TEMPTED, distance d'arrêt), reproduction (délai de
  60 ticks, place du petit) ;
- sons d'ambiance, de coup et de mort : le serveur n'en envoie plus, le client les joue lui-même comme
  avec BDS ;
- effets de statut sur les mobs (`/effect`) : métadonnée, vitesse, poison, wither, régénération, effets
  instantanés et morts-vivants ;
- araignée des cavernes (poison par difficulté), slime (tailles, division au retrait du corps), enderman
  (neutre, téléportations seules).

## Reste à faire

Écarts mesurés :

- mare de lave et animaux de nuit (générateur de terrain) ;
- point de feu pris par le joueur au tick de chaque coup d'un zombie en feu (ordre de la boucle principale) ;
- drapeau NO_AI de l'AddActor ;
- collision entre entités (araignée et zombie qui finissent sur le joueur).

Non mesuré, à relever sur BDS avant d'y toucher : entrée dans l'eau, mobs volants, durée des pauses
de l'errance, tir des espèces autres que le squelette, le pillard et la sorcière,
coups des espèces autres que le zombie, boules de feu et balles, traction de la
laisse (réglée pour 100 ticks par seconde dans `entity_interact/animals.rs`).

Absent : slimes et phantoms naturels, baisse de lumière par la pluie, huit règles d'apparition sans
`MobKind`, guérison du villageois zombie, peintures, équipement du
porte-armure, inventaire des chevaux et des lamas, bateau mené par le serveur.

## Historique

Avant décembre 2026, ce fichier suivait des phases (sons, IA hostile, physique, IA passive, extension à 73
mobs) cochées d'après le code, sans mesure contre BDS. L'audit a montré que plusieurs d'entre elles ne
tenaient pas en jeu (vitesse, saut, envoi, apparition). Ce qui reste de ce travail et n'a pas été mesuré est
listé dans 19-MOB-SYSTEM-ETAT-DES-LIEUX, section « Présent dans le code, non mesuré ».
