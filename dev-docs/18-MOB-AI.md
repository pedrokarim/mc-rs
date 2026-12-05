# 18 – IA, physique et apparition des mobs

Ce document décrit le code (`crates/mc-rs-server/src/ai/`, `mob_physics.rs`, `mob_network.rs`,
`mob_spawner.rs`, `spawn_rules_vanilla.rs`, `mob_definitions.rs`) et ce qui a été mesuré contre BDS 1.26.66.1.
Une valeur sans mesure est marquée « non mesuré ». Le suivi des chantiers est dans
[`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md), l'état des lieux complet dans
[`19-MOB-SYSTEM-ETAT-DES-LIEUX.md`](19-MOB-SYSTEM-ETAT-DES-LIEUX.md), les interactions des joueurs avec les
entités dans [`07-ENTITY-SYSTEM.md`](07-ENTITY-SYSTEM.md).

## Références

- Comportement attendu : BDS 1.26.66.1, observé avec `bds-capture scenario` (positions des `MoveActorDelta`
  tick par tick, `AddActor` des mobs apparus), et les définitions vanilla de `.reference/bedrock-samples`
  (`behavior_pack/entities`, `behavior_pack/spawn_rules`, schémas `metadata/json_schemas/server/entity`).
- PocketMine-MP n'a pas d'IA de mobs. Le découpage du framework (capteurs, comportements, contrôleurs) vient
  d'Allay (`.reference/Allay/.../entity/ai/`) ; ses valeurs ne sont gardées que là où BDS les confirme.
- Collisions : port de PMMP `Entity::move`.

## Mesurer

Scénarios dans `scripts/dev/bds_capture/scenarios/`, joués à l'identique sur BDS et sur mc-rs, même graine :

| Scénario | Contenu |
|---|---|
| `mobs_movement.json` | dalle de pierre 49 × 49 ; vache qui erre 30 s ; vache et zombie frappés une fois ; vache lâchée de 10 blocs ; zombie qui poursuit le joueur derrière un mur d'un bloc ; creeper qui poursuit ; trois vaches à 7, 14 et 23 blocs |
| `mobs_step.json` | zombie devant une dalle (0,5), puis devant six couches de neige (0,75) |
| `mobs_spawn.json` | joueur immobile en surface, dix minutes de nuit puis dix de jour, cycle jour/nuit arrêté |
| `mobs_summon.json` | chaque type de mob invoqué seul dans un monde plat : AddActor, métadonnées, équipement, mort par `/kill` |

Le combat se compare avec la suite de parité `survie-combat` (`bds-capture parity -only survie-combat`).

```text
bds-capture scenario -exe <copie BDS>/bedrock_server.exe -network nethernet -addr http://127.0.0.1:<port> -script <scénario> -out <préfixe>
bds-capture scenario -network raknet -addr 127.0.0.1:<port> -offline -script <scénario> -out <préfixe>
bds-capture decode -typed -in <préfixe>_s2c.bin -out <préfixe>_s2c.jsonl
python scripts/dev/mob_capture_report.py moves <préfixe BDS> <préfixe mc-rs>
python scripts/dev/mob_capture_report.py spawn <préfixe BDS> <préfixe mc-rs>
```

Coût par mob : `/timings` du serveur, 100 zombies et 100 vaches invoqués autour d'un joueur immobile (section « Coût »).

## Cadence

Le serveur tourne à 100 ticks par seconde, le jeu à 20 (un tick de jeu tous les cinq ticks serveur). L'IA, la
physique, les minuteries et l'envoi du mouvement des mobs tournent au tick de jeu, comme BDS. Les flèches et
boules de feu (`arrow_entity.rs`) tournent encore au tick serveur, avec des constantes divisées en
conséquence (non mesuré contre BDS).

## Physique (`mob_physics.rs`)

Un pas par tick de jeu : `travel` applique l'intention de marche et de saut posée par l'IA, puis le
déplacement avec collisions (port de PMMP `Entity::move` sur les boîtes de collision de chaque état de bloc,
`projectile::ray::collision_boxes`), puis gravité et frottement.

Formules relevées tick par tick sur BDS :

| Grandeur | BDS 1.26.66.1 | mc-rs |
|---|---|---|
| Marche au sol | vitesse `v = 0,546 v + 0,98 s²` (`s` : vitesse de marche) | même formule |
| Démarrage | `s` monte de 10 % de la vitesse visée par tick | idem |
| Accélération en l'air | `0,98 × s × 0,02` | idem |
| Chute | `vy = (vy − 0,08) × 0,98` après le déplacement | idem |
| Frottement | bloc × 0,91 au sol (pierre : 0,546), 0,91 en l'air | idem |
| Recul | vitesse posée à 0,4 à l'horizontale ; `vy = max(vy, 0) / 2 + 0,4`, plafonnée à 0,4 | idem |
| Saut | 0,42, déclenché un bloc avant le mur | 0,42, règle du MoveControl : marche suivante plus haute que 0,6 et distance horizontale au carré sous `max(1, largeur)` |
| Marche franchie sans sauter | dalle (0,5) oui, six couches de neige (0,75) non | 0,6 |
| Poule | chute plafonnée à 0,114 bloc par tick | `vy × 0,6` en descente |

`s` vaut l'attribut `minecraft:movement` de la définition vanilla multiplié par le `speed_multiplier` du
comportement actif (`random_stroll`, `panic`, `tempt`, `breed`, `melee_attack`) ; la vitesse de croisière est
`0,98 s² / 0,454` blocs par tick (zombie 0,114, vache qui erre 0,086, creeper 0,135). L'arrivée sur le dernier
point de la route se fait à mi-vitesse sous 0,5 bloc. La résistance au recul vient de
`minecraft:knockback_resistance`.

Mesures (`mobs_movement.json`, vitesse horizontale sur des fenêtres d'une seconde) :

| Mesure | BDS | mc-rs avant | mc-rs après |
|---|---|---|---|
| Vache qui erre, médiane | 1,48 blocs/s (1,71 dans l'étape « distances ») | 3,82 | 1,66 |
| Zombie qui poursuit, médiane | 2,24 blocs/s | 4,41 | 2,06 (maximum 2,28) |
| Creeper qui poursuit, médiane | 2,67 blocs/s | 4,49 | 2,43 (maximum 2,70) |
| Recul d'un coup de poing | ≈ 2,0 blocs, 1,15 de haut | 13 blocs, 3,4 de haut | ≈ 2,04 blocs, 1,15 de haut |
| Chute de 10 blocs | −0,078, −0,155, −0,230… bloc par tick | 0,3 s pour 10 blocs | mêmes incréments que BDS |
| Zombie devant un mur d'un bloc | saute avant le contact | non mesuré | saute avant le contact |

Trajectoire du recul, tick par tick (décalage horizontal, décalage vertical) : BDS (+0,39 ; +0,40),
(+0,60 ; +0,71), (+0,79 ; +0,94), (+0,97 ; +1,09), (+1,12 ; +1,15), (+1,26 ; +1,14)… ; mc-rs (+0,40 ; +0,40),
(+0,62 ; +0,71), (+0,82 ; +0,94), (+1,00 ; +1,09), (+1,16 ; +1,15), (+1,31 ; +1,14)…

Non mesuré : nage et physique dans l'eau (constantes de Java gardées), mobs volants (vitesse posée
directement), glace et blocs collants, mobs plus larges qu'un bloc.

## Envoi du mouvement (`mob_network.rs`)

| Relevé sur BDS | mc-rs |
|---|---|
| Un seul paquet, `MoveActorDelta`, avec les seules composantes changées (positions en flottants, angles sur un octet) | idem |
| Aucun `SetActorMotion` pour un mob | aucun |
| Mob immobile : rien | rien |
| Intervalle selon la distance au joueur : 1 tick sous 16 blocs, 2 sous 32, 3 sous 40, 4 sous 48, 5 au-delà ; le champ `Ticks` porte cet intervalle | idem, distance au joueur le plus proche qui voit le mob |
| Téléportation (enderman) | `ForceMove` et `Ticks` à 0 |

Tous les paquets d'un tick destinés à un joueur partent dans un seul lot compressé ; l'`AddActor` n'est encodé
qu'à l'entrée dans la vue. Format du paquet vérifié dans le schéma Mojang, gophertunnel et CloudburstProtocol,
et par un test sur des octets envoyés par BDS (`move_actor_delta_matches_bds_bytes`).

L'AddActor d'un mob porte les neuf attributs que BDS y met, dans son ordre (`entity::mob_attributes`) :
santé, `movement`, `underwater_movement`, `lava_movement` (vitesses de la définition vanilla, 0,02 par défaut),
absorption, chance, frottement, rebond, traînée dans l'air.

## Apparition d'un mob chez les joueurs

Relevé avec le scénario `mobs_summon.json` (chaque type invoqué seul dans un monde plat, sur BDS puis sur
mc-rs), dans l'ordre où BDS les envoie :

- juste après StartGame, un `SyncActorProperty` (0xA5) par type qui a des propriétés `client_sync`
  (13 types) ; l'AddActor porte les valeurs de chaque mob (variante de climat selon les tags du biome, cri) ;
- l'AddActor, avec les métadonnées du modèle relevé pour son type (`mob_metadata.rs`,
  `data/mob_metadata_bds.json`, 61 à 78 clés) ; sur les 74 types communs aux deux serveurs, aucune clé ne
  manque et aucune n'est en trop ;
- un `UpdateAttributes` ;
- `MobEquipment` (main, autre main) et `MobArmourEquipment`, avec l'équipement tiré dans la table
  `minecraft:equipment` de la définition (`mob_equipment.rs`). En Normal, BDS arme 13 zombies sur 284 et
  équipe d'armure 130 mobs sur 1 166 ; le facteur de difficulté régionale (0,75) est réglé sur ces taux.

Restent le drapeau NO_AI, que mc-rs garde et que BDS n'envoie pas (seul le vrai client dirait s'il gêne), et
BREATHING, que BDS envoie dans un SetActorData qui suit. Le saut de la tête après un silence, signalé par
l'audit, n'a pas demandé de seuil d'envoi des angles à la relecture des captures.

## Regard au repos (`ai/executor.rs`, `ai/controller.rs`)

Relevé sur une vache immobile de BDS : la tête revient vers l'axe du corps d'environ 9,8° par tick, ne
s'en écarte pas de plus de 74,5°, et chaque regard dure de l'ordre de 2 s ; pendant la marche, le corps prend
la direction de la route et la tête le rattrape.

`IdleLookExecutor`, toujours actif, lit `look_at_player` et `random_look_around` dans la définition de
l'espèce : chaque tick, avec la probabilité du composant (0,02 par défaut), il choisit le joueur le plus
proche à portée (8 blocs par défaut, ni mort ni spectateur) ou, à défaut, une direction au hasard, et la
garde le temps tiré dans `look_time` (2 à 4 s par défaut). Le `LookController` tourne la tête vers ce point de
10° par tick au plus, sans l'écarter de plus de 75° du corps, et la ramène dans l'axe quand le regard se
libère. Une cible de combat ou de route (`look_target`) passe avant.

Mesure (`mobs_movement.json`, étape `cow_wander`, 30 s) : MoveActorDelta qui ne portent qu'un angle, BDS 68,
mc-rs avant 0, après 35 ; MoveActorDelta en tout, BDS 296, mc-rs 356.

## Apparition naturelle (`mob_spawner.rs`, `spawn_rules_vanilla.rs`)

Algorithme de Bedrock, à chaque tick de jeu :

1. Chaque chunk simulé (disque de rayon `simulation-distance`, 4 chunks, autour de chaque joueur) tente une
   apparition avec une chance de 11 sur 2 000.
2. Une colonne au hasard dans le chunk, lue de haut en bas : le premier sol plein sous un bloc sans collision
   est le point de surface, chaque sol suivant un point de grotte. Un point à moins de 24 blocs ou à plus de
   44 du joueur le plus proche est écarté (`minecraft:distance_filter` de la règle s'il y en a un).
3. Catégorie au point : aquatique dans un liquide ; animal si la lumière (corrigée de l'heure) atteint 7, que
   le ciel est visible et que le sol est de l'herbe ; monstre ou ambiant ailleurs.
4. Plafond de la catégorie, compté sur 9 × 9 chunks autour du point, séparément en surface et en grotte :
   monstres 8 / 16, animaux 4 / 0, aquatiques 36 / 0, ambiants 0 / 2 ; 200 mobs en tout. Le plafond et
   `density_limit` sont vérifiés avant chaque membre du troupeau, le plafond global une fois par troupeau.
5. Choix d'une condition parmi celles des règles de bedrock-samples qui acceptent le point (biome, bloc,
   hauteur, luminosité, difficulté, surface ou souterrain, sous l'eau), au poids ; `density_limit` passe avec
   la probabilité `(limite − n) / limite`.
6. Tout le troupeau (`minecraft:herd`) apparaît au même point, jusqu'au premier membre qui n'y tient pas
   (`mob_physics::fits`) ou qui dépasserait le plafond ;
   `permute_type` change certains membres (un zombie devient zombie villageois à 5 %, 9 % dans les grottes de soufre).

Les monstres de l'Overworld demandent une lumière de bloc nulle et une lumière du ciel corrigée de l'heure
sous 7 ; les animaux, une lumière d'au moins 7 corrigée de l'heure (de nuit, BDS n'en a fait
apparaître que dans une zone de 9 × 17 blocs). Seuls les mobs posés par ce spawner disparaissent, et seulement si leur
définition porte `minecraft:despawn` (monstres et animaux ; pas le villageois, le golem de fer, le warden ni
les boss) : à plus de 44 blocs du joueur le plus proche aussitôt, à plus de 32 avec une chance sur 800 par
tick quand ils sont là depuis 30 s sans avoir été blessés, jamais s'ils sont nommés, apprivoisés, tenus en
laisse ou montés.

Mesure (`mobs_spawn.json`, joueur immobile en surface au point d'apparition, groupes apparus à moins de
47 blocs ; un groupe est un tirage du spawner) :

| Étape | BDS | mc-rs avant | mc-rs après |
|---|---|---|---|
| Nuit (10 min) : groupes, mobs | 80, 111 | 39 monstres, 49 slimes et 9 phantoms | 162, 209 |
| Nuit, surface | 49 groupes : zombie 11, creeper 11, squelette 9, araignée 7, et 10 groupes d'animaux, tous dans une zone de 9 × 17 blocs | aucun animal | 143 groupes : zombie 47, creeper 37, squelette 31, araignée 16, enderman 5, sorcière 5, zombie villageois 2 |
| Nuit, grotte | 31 groupes : zombie 9, squelette 8, creeper 7, araignée 3, noyé 2, chauve-souris, sorcière | rien | 19 groupes : chauve-souris 11, creeper 4, zombie 2, squelette, enderman |
| Jour (10 min) : groupes, mobs | 69, 96 | non relevé | 70, 99 |
| Jour, surface | 20 groupes d'animaux : mouton 6, vache 4, lama 3, cochon 3, tatou 2, poule 2 | non relevé | 34 groupes : vache 8, cochon 8, lama 6, mouton 5, poule 2, et 5 groupes de monstres |
| Jour, grotte | 49 groupes : creeper 16, zombie 12, squelette 10, araignée 7, chauve-souris 2, enderman, sorcière | non relevé | 36 groupes : zombie 10, squelette 9, creeper 7, chauve-souris 6, enderman 2, araignée, zombie villageois |
| Mobs présents, nuit (à 4, 6, 8, 10 min) | 28, 32, 30, 31 | non relevé | 26, 25, 27, 29 |
| Durée de vie d'un mob retiré, médiane | 45 s | 19 s (avant la correction de la disparition) | 40 s |
| Mobs retirés entre 42 et 44 blocs | 55 | non relevé | 135 |

Le nombre de mobs présents suit celui de BDS ; la nuit, en surface, mc-rs en renouvelle deux à trois fois
plus : ses mobs franchissent plus souvent la limite des 44 blocs, où ils disparaissent aussitôt. La cause
n'est pas trouvée (durée des pauses de l'errance et `despawn_from_simulation_edge` de Bedrock non relevés).

Disparition au hasard la nuit en surface, reprise sur un monde plat (`flat_night.json` : 10 min de nuit,
joueur immobile, apparition naturelle) : au-delà de 30 s passées à plus de 32 blocs du joueur, BDS retire un
monstre par 74 s d'exposition (10 retraits), mc-rs un par 62 s (8 retraits). L'écart de `mobs_spawn.json`
(un par 697 s chez BDS, un par 152 s chez mc-rs) reposait sur 2 et 6 retraits : la règle est la même des deux
côtés. Les mobs invoqués ne disparaissent pas : sur BDS, aucun des 32 zombies et creepers invoqués à 38
blocs n'a disparu en 6 min, à découvert comme sous un toit ; mc-rs ne fait disparaître que les mobs du
spawner naturel. Les
grottes donnent un tiers de groupes de moins que sur BDS. Les animaux de BDS apparus la nuit sont tous dans la
même petite zone, sans doute éclairée (non vérifié) ; mc-rs n'en fait apparaître aucun la nuit.

Raccourcis (commentaires `shortcut:` dans le code) : slimes et phantoms exclus (chunks à slime de Bedrock et
insomnie non portés) ; pas de baisse de lumière par la pluie ; `is_snow_covered` toujours faux ; 5 % de bébés
pour tous les animaux ; huit règles sans `MobKind` (axolotl, chameau momifié, grenouille, nautile, parched,
patrouille de pillards, cube de soufre, cheval zombie) ne font rien apparaître.

## Coût

Mesuré avec `/timings`, 100 zombies et 100 vaches invoqués autour d'un joueur immobile : le tick des mobs
coûte environ trois fois moins qu'avant le passage au tick de jeu. Chiffres et méthode dans
[`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md), section « Coût ».

## Combat

Relevé avec la suite de parité `survie-combat` (`scripts/dev/bds_capture/harnesses/33-survie-combat.json` :
armure de fer, épée de fer, zombie puis squelette invoqués près du joueur, monde plat en plein jour,
difficulté normale), jouée sur BDS 1.26.66.1 et sur mc-rs.

Coups reçus par un mob (`MobEntityManager::apply_attack`) :

- chaque coup qui porte envoie un ActorEvent 2 dont la donnée est la cause (`ActorDamageCause` de Mojang :
  2 pour un coup, 7 pour le feu), puis la santé au tick suivant ;
- l'armure réduit les dégâts selon `d × (1 − min(20, max(a/5, a − d/(2 + t/4)))/25)` : 7 deviennent 6,888
  sur un zombie (armure naturelle de 2), 4,34 sur un zombie en casque, plastron et jambières de mailles ;
- armure naturelle relevée sur 75 espèces (`armor.json` : chaque mob invoqué deux fois, frappé une fois à
  l'épée de fer, au poing pour les mobs de moins de 8 PV) : 2 pour le zombie, le husk, le noyé, le zombie
  villageois, le piglin zombifié et l'évocateur, 3 par taille pour le cube de magma (0,54 sur 1 au poing pour
  la taille 4, 0,9 pour la taille 1), 0 pour toutes les autres, slime compris ; wither et dragon non mesurés ;
- après un coup, 10 ticks d'invulnérabilité (PMMP `Living::attack`) : un coup qui ne dépasse pas le précédent
  est annulé, un coup plus fort n'inflige que la différence (6,888 après 1 de feu : 5,888 chez BDS comme chez
  mc-rs). BDS fait reculer le mob même pendant ce délai, PMMP non ; mc-rs suit BDS, sauf pour un coup annulé ;
- le feu au soleil retire un point dès le premier tick à découvert, puis un par seconde.

Mort : ActorEvent 3, puis `MobEquipment` des deux mains et `MobArmourEquipment` avec l'équipement qui reste
après le butin (le squelette tué garde son arc, le renard lâche l'objet qu'il tient), puis la santé à 0. Le
RemoveActor part 20 ticks plus tard (1,06 et 1,07 s relevées) ; les objets tombent à la mort, l'orbe d'XP au
retrait du corps.

Coups du zombie : BDS frappe à 1,44 bloc du centre du joueur, ce que donne la boîte de
`melee_box_attack` (demi-largeur 0,3 plus `horizontal_reach` 0,8, plus la demi-largeur du joueur), et
frappe toutes les 20 ticks. Le zombie se met en marche de 250 à 600 ms après son apparition ; mc-rs cherche
sa cible toutes les `scan_interval` ticks (10 par défaut), avec une phase tirée au hasard. Le harnais
`zombie-attaque` est réussi (événements et santé du joueur).

Tir du squelette : il marche vers le joueur tant qu'il ne le voit pas depuis `target_in_sight_time`
(1 s par défaut, environ 1,1 s de marche relevée), puis s'arrête et tire ; première flèche 3,0 s après la prise
de cible, suivante 3,05 s plus tard (`attack_interval` de 3 s). Il ne recule pas devant le joueur. Les autres
espèces qui déclarent `ranged_attack` lisent leurs valeurs de la même façon, sans mesure ; celles qui n'en
ont pas gardent l'ancien tir qui garde ses distances.

Mèche du creeper, relevée sur BDS (`mobs_movement.json`, étape creeper) : au tick de l'amorçage, un
SetActorData porte le drapeau IGNITED et la clé 55 (`FUSE_LENGTH`) à 29 ; la clé 55 seule descend ensuite d'un
par tick jusqu'à 0, le son « fuse » part au tick où elle vaut 27, et l'explosion a lieu au tick qui suit le 0
(LevelEvent 2025 de donnée 3, dégâts de cause 11 au joueur). mc-rs envoie la même suite, vérifiée avec un
scénario d'un creeper invoqué à 6 blocs du joueur. Distances d'amorçage et d'extinction (`creeper_dist.json` :
creeper immobilisé par Lenteur, joueur téléporté par paliers de 5 cm) : l'amorçage part à 3,10 blocs de centre
à centre, la mèche tient à 6,55 et s'éteint à 6,65. Ce sont les 2,5 et 6 de `swell`, comptés entre les bords
des deux boîtes (demi-largeurs de 0,3 du creeper et du joueur) ; mc-rs les compte de même.

Les sons d'un mob partent de 0,85 fois sa hauteur au-dessus des pieds, comme ceux de BDS (sons « spawn » du
scénario `mobs_summon.json`) ; mc-rs les plaçait aux pieds.

Feu transmis par un zombie qui brûle (`zfire.json` : zombie invoqué en plein jour à 3 blocs du joueur, trois
zombies par difficulté) : en facile, aucun coup n'allume le joueur ; en normal et en difficile, le premier coup
porté par un zombie en feu l'allume et chaque coup suivant prolonge le feu, qui s'éteint 1,95 s après le
dernier (2 s). Un zombie qui ne brûle pas n'allume rien. Le husk, le noyé et le zombie villageois portent le
même `can_spread_on_fire` et suivent la même règle, sans mesure. mc-rs donne la même chose sur le même
scénario (aucun feu en facile, feu au premier coup en normal et en difficile).

Écarts qui restent : sous le feu d'un zombie, le joueur de mc-rs prend un point de feu au tick de chaque coup,
que BDS absorbe dans le délai d'invulnérabilité (BDS applique le coup avant le tick de feu du joueur, mc-rs
l'inverse : ordre de la boucle principale) ; le drapeau ONFIRE du zombie de BDS retombe et se relève toutes les
8 s, pas celui de mc-rs ; les coups du bot ne touchent pas le squelette de BDS.

## Framework d'IA (`ai/`)

```
ai/
├── mod.rs          BehaviorGroup (orchestrateur), AiComponent, PlayerSnapshot, AiEffect, contextes
├── behavior.rs     Behavior, Evaluator, Executor, évaluateurs réutilisables
├── memory.rs       Memory : sorties des capteurs, cibles, état de route, intention de marche
├── sensor.rs       NearestPlayerSensor (portée par espèce, ligne de vue)
├── controller.rs   WalkController (intention de marche et de saut), FlyController, LookController
├── route.rs        A* au sol (FlatAStarRouteFinder), walkable_ground
├── executor.rs     comportements (tableau plus bas)
└── species.rs      build_behavior_group(kind) : assemblage par profil
```

Pipeline d'un tick de jeu (`BehaviorGroup::tick`), dans l'ordre : capteurs, comportements « core »,
comportements normaux par priorité (seuls ceux de plus haute priorité qui évaluent vrai démarrent ; un
comportement actif n'est interrompu que par une priorité strictement supérieure), exécution, mise à jour de
la route, contrôleurs. `WalkController` ne pose pas de vitesse : il écrit dans `Memory::walk` et `Memory::jump`, que
`mob_physics::travel` applique.

Route : A\* sur le plan horizontal, 8 voisins sans couper les coins, une marche d'un bloc, chute de 3 blocs au
plus, 100 nœuds au plus, chemin partiel vers le nœud le plus proche si la cible est hors d'atteinte. Recalcul
toutes les 20 ticks de jeu ou quand la cible change de bloc (`Memory::chase`).

Les actions sur d'autres entités sortent du tick sous forme d'`AiEffect` (`Attack`, `Explode`, `ShootArrow`,
`ShootFireball`), appliquées par `main.rs`.

### Comportements

| Executor | Composant vanilla | Profils | Mesuré contre BDS |
|---|---|---|---|
| `IdleLookExecutor` | `look_at_player`, `random_look_around` | tous les mobs qui les déclarent | tête qui tourne au repos, voir « Regard au repos » |
| `FlatRandomRoamExecutor` | `random_stroll` (intervalle 120 ticks, 10 blocs) | tous les mobs au sol | vitesse oui ; durée des pauses non |
| `MeleeAttackExecutor` | `melee_attack`, `melee_box_attack` | Melee, Neutral | zombie : poursuite, portée en boîte et cadence (voir « Combat ») ; autres espèces non |
| `CreeperSwellExecutor` | `swell` | CreeperSwell | vitesse de poursuite, mèche et distances (voir « Combat ») |
| `BowAttackExecutor` | `ranged_attack` | Bow | squelette (voir « Combat ») ; autres espèces non |
| `PanicFleeExecutor` | `panic` | Passive | non |
| `TemptExecutor` | `tempt` | Passive | non |
| `BreedExecutor` | `breed` | Passive | non |
| `FlyRoamExecutor`, `FlyShootExecutor`, `FlyAttackExecutor` | `float_wander`, tirs de ghast et blaze, phantom et vex | Flying… | non |
| `CreakingExecutor` | creaking | Creaking | non |
| `DragonExecutor` | ender dragon | Dragon | non |
| `GuardianLaserExecutor` | `guardian_attack` | GuardianLaser | non |

Composants vanilla courants sans équivalent : `float` (49 entités, la flottaison est en physique), `nearest_attackable_target` hors joueurs, `avoid_mob_type`,
`follow_parent`, `pickup_items`, `equip_item`, `leap_at_target`, `flee_sun`, `stomp_turtle_egg`,
`mount_pathing`.
