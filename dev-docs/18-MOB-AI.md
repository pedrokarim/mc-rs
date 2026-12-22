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
physique, les minuteries et l'envoi du mouvement des mobs tournent au tick de jeu, comme BDS. Les projectiles
des mobs (flèches, potions de la sorcière, boules de feu, balles du shulker) passent par `projectile/`, comme
ceux des joueurs, au tick de jeu (voir « Tirs des mobs »).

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

Restent à mesurer le vol des autres espèces, la glace, les blocs collants et les mobs plus larges
qu’un bloc.

## Vol de la chauve-souris

Sur BDS 1.26.66.1, le composant `float_wander` de `vanilla_1.20.80` fixe une durée de
0,1 à 0,35 s, une portée horizontale de 10 et verticale de 7, et un décalage vertical
de −2 blocs. Dans `cx-bat-room`, les trajectoires changent de cible après quelques
ticks. En l’air, la vitesse du tick précédent est conservée à 0,91 sur les axes
horizontaux et à 0,546 sur l’axe vertical. La cible ajoute une poussée de norme
0,1 bloc/tick. Les collisions annulent la vitesse sur l’axe bloqué. Le lacet du
corps et de la tête suit le déplacement horizontal, avec un tangage nul.

L’`AddActor` lève les bits 21 (`CAN_FLY`), 22 (`CAN_WALK`), 23 (`RESTING`), 48
(`HAS_COLLISION`) et 49 (`HAS_GRAVITY`). Au premier tick, `SetActorData` lève
`BREATHING`. Le bit 34 (`MOVING`) suit le mouvement. Le bit 23 est levé sous
le plafond et sauvegardé dans `BatFlags`. La chauve-souris peut s’accrocher une
fois sur 100 par tick de vol, avec un bloc au-dessus des pieds. Elle se décroche
si elle perd son appui ou si un joueur s’approche à moins de 4 blocs (lecture
de BDS Windows à `0x14667b1e0` et `0x1415f0eb0`).

Dans la salle fermée de `cx-bat-room`, BDS et mc-rs corrigé utilisent
`MoveActorDelta` pendant les 65 s de vol. Le binaire mc-rs de départ sortait
de la salle. Au rejeu, la boîte reste dans les mêmes limites horizontales
que sur BDS (x et z de 3,25 à 13,75).

| Mesure dans la salle | BDS | mc-rs avant | mc-rs corrigé |
|---|---:|---:|---:|
| Paquets de mouvement | 1 296 | 763 | 1 295 |
| Intervalle médian entre paquets | 47 ms | 100 ms | 50 ms |
| Déplacement médian par paquet avec position modifiée | 0,248 bloc | 0,200 bloc | 0,281 bloc |
| Altitude des pieds | −55 à −51,74 | −52,96 à −33,95 | −55 à −52,55 |

Dans la cellule, BDS et mc-rs déplacent les pieds de y = −50 à y = −49,9.
Ils envoient un seul mouvement pendant les 35 s d’accrochage. Au retour du
joueur, `RESTING` retombe en 43 ms sur BDS et en 58 ms sur mc-rs d’après le
repère du scénario. Les pieds reviennent à y = −50 avant le premier pas de vol.
Les 68 métadonnées, les attributs et la vitesse initiale de l’`AddActor` sont identiques.

Dans `cx-bat-roost`, un joueur à quatre blocs laisse la chauve-souris accrochée
sur les deux serveurs. Le retrait du bloc de pierre fait retomber `RESTING`
en 62 ms sur BDS et en 17 ms sur mc-rs, d’après les repères du scénario.

mc-rs tire uniformément la durée de chaque cible, en ticks entiers. La poussée
reconstituée vaut 0,1 bloc/tick sur 704 des 772 pas BDS mesurables sans contact
et sur les 683 pas mc-rs. Dans la salle,
sa valeur d’interpolation `Ticks` alterne entre 0 et 1. mc-rs garde l’intervalle
du diffuseur commun et envoie 1 dans cette fenêtre. BDS change aussi parfois
l’angle de la tête au repos.

## Vol de l’abeille

Relevé sur BDS 1.26.70.3, monde plat, midi (scénarios `bee-wander`, `bee-pollinate` et `bee-anger2` de
`bds-capture scenario`). Code : `ai/bee.rs` pour le vol et les tâches, `mob_beehive.rs` pour la ruche.

Sur les ticks consécutifs, le pas horizontal garde 0,91 du précédent et gagne 0,0155 bloc vers le point
visé (écart médian de 0,0151 à 0,0159 sur trois abeilles). En colère, la poussée vaut 1,4 fois
(0,0225 à 0,0252 relevé), le `speed_multiplier` de `melee_box_attack`. Le vertical suit un ressort
amorti vers la hauteur visée : 0,953 du pas précédent plus 0,129 fois l’écart, ajusté sur 53 ticks
d’errance (écart quadratique 0,0022 bloc). Le ressort seul faisait des pas de 0,96 bloc vers un point
lointain ; mc-rs borne donc sa poussée à 0,03 bloc par tick et le pas vertical à 0,172 bloc, BDS restant
sous 0,16 en errance.

L’`AddActor` porte `CAN_FLY`, `HAS_COLLISION` et `HAS_GRAVITY` ; au premier tick, la gravité tombe et
`BREATHING` se lève. `MOVING` tombe sous 0,02 bloc par tick (abeille posée sur sa fleur).

Errance (`random_hover`) : un point jusqu’à 8 blocs devant l’abeille, dans le demi-plan de son regard,
à 1 à 4 blocs au-dessus du sol de la colonne. Sans ruche, l’abeille BDS s’est éloignée de 72 blocs en 44 s.

Fleur (`look_for_food`) : recherche une chance sur deux par tick, 6 blocs autour et 4 en hauteur, fleur
tirée au hasard. Dans le rayon d’un bloc autour du point visé (centre du bloc plus 0,25), BDS n’accélère
plus : l’abeille glisse à 0,0376 bloc par tick vers le centre du bloc et s’y arrête. 20 s après l’entrée
dans le rayon, `has_nectar` passe à 1 dans un SetActorData qui porte aussi le son d’ambiance (clés 108 à
110 : 0, 0, `ambient`).

Ruche : l’abeille vise le centre de la case libre voisine la plus proche d’elle (BDS est entrée par le côté
sud, celui d’où elle venait) et entre à moins de 0,633 bloc. Elle reste 2 400 ticks avec du nectar
(121,3 s relevées), 600 sans (31,96 s relevées dans `shelter`), puis ressort le jour sans pluie au centre de la
case devant la ruche, à mi-hauteur. Le niveau de miel monte d’un cran dans le même tick. L’`AddActor` de sortie
garde `has_nectar` à 1, comme celui de BDS, et un SetActorData le remet à 0 (`exited_hive`). La ruche (`HomePos`,
`HomeDimensionId`) et le nectar (propriété `has_nectar`) sont sauvegardés avec l’abeille, au format relevé dans
les sauvegardes de BDS (`HomePos` à −2 147 483 648 sur les trois axes sans ruche).

Abri (`shelter`, `shelter_detection`) : la nuit (13 000 à 22 999) ou sous la pluie, dans l’Overworld, une abeille
sans nectar passe au son d’ambiance par défaut (clés 108 à 110 : 0, 0, `ambient`), cesse de chercher des fleurs et
rentre ; le jour sans pluie, elle repart (`abort_shelter_detection`). Une abeille dans la ruche n’en sort pas
sous la pluie.

Cultures (`crops`, `grows_crop` du groupe `has_nectar`) : en rentrant avec du nectar, l’abeille fait gagner un
stade à la culture de sa case ou de celle du dessous, 3 % de chances par tick, dix fois par voyage au plus.
BDS envoie `LevelEvent` 2005 à la position du bloc puis l’`UpdateBlock` (blé et carottes de 0 à 1, trois fois
pour trois abeilles en 4 s).

Ruche cassée (`break`) : les abeilles de la ruche sortent devant sa case 0,03 s après la casse, sans nectar ni
maison (`exited_disturbed_hive`), et celles à moins de 16 blocs qui n’ont pas piqué passent en alerte
(`hive_destroyed`). En alerte, l’abeille prend pour cible le joueur le plus proche à moins de 10 blocs, à son
balayage (10 ticks) ; personne au bout de 5 s, elle rentre (`calmed_down`). BDS : cibles prises 0,16 et 0,23 s
après la casse, une piqûre 1,19 s après, puis le poison (2 points toutes les 1,25 s pendant 10 s).

Colère : un coup sur une abeille met en colère, dans le même tick ou le suivant, les abeilles à moins de
20 blocs qui n’ont pas encore piqué. Chacune pique une fois : 2 points et 10 s de poison en normal,
quand sa boîte élargie de 0,8 bloc touche celle du joueur (1,35 bloc de centre à centre relevé). Le
SetActorData de la piqûre ôte `ANGRY`, remet la cible à 0, passe `MARK_VARIANT` à 1 et la clé 108 à 6.
L’abeille fuit ensuite à 1,25 fois et meurt 10 à 60 s plus tard.

| Mesure | BDS | mc-rs avant | mc-rs |
|---|---:|---:|---:|
| Hauteur des pieds en errance (sol à −60) | −59,0 à −56,3 | −59,2 à −32,1 | −59,2 à −55,5 |
| Pas vertical par tick, errance | −0,12 à 0,16 | −0,13 à 0,19 | −0,17 à 0,17 |
| Pas horizontal médian par tick, errance | 0,143 | 0,293 | 0,169 |
| Nectar après l’invocation | 21,15 s | jamais | 21,03 s |
| Entrée dans la ruche | 24,5 s | jamais | 23,2 s |
| Séjour dans la ruche | 121,3 s | sans objet | 120,0 s |
| Piqûres après le coup (trois abeilles) | 2,2, 2,9 et 2,9 s | aucune | 1,5, 1,85 et 2,2 s |
| Mort après la piqûre | 23,8, 27,7 et 54,1 s | sans objet | 24,7, 32,2 et 51,1 s |

Avant, l’abeille de mc-rs volait comme la chauve-souris et montait jusqu’à 95 blocs au-dessus du sol
dans `bee-pollinate`. mc-rs envoie la colère (clé 6 et `ANGRY`) dans un seul SetActorData ; BDS envoie la
cible puis les drapeaux 50 à 70 ms plus tard.

Restent hors relevé : la sortie d’une ruche enfumée, la reproduction, la casse au Toucher de soie (BDS garde
les abeilles dans l’objet ; mc-rs les libère, faute de savoir l’outil), et la sauvegarde de la colère et du compte
à rebours de la piqûre.

## Perroquet

Relevé sur BDS 1.26.70.3 (`parrot-wander`, un perroquet pendant 45 s, et `parrot-wander3`, trois perroquets
à 24 blocs du joueur pendant 120 s). Code : `ai/parrot.rs`.

Le perroquet tombe en battant des ailes : au tick qui suit un tick de chute, la vitesse verticale garde 0,6
après la gravité (0,0784, 0,0932, 0,1018… jusqu’à 0,1142 bloc par tick). Au sol, il ne bouge pas : sur
405 s de perroquet, BDS a fait deux vols, tous deux dans les 5 s qui suivent l’atterrissage. Un vol ôte
`HAS_GRAVITY`, monte d’un bloc (0,04 bloc par tick, plus 0,02 à chaque tick), puis enchaîne deux étapes de 2 à
9 blocs à 2,1 blocs du sol. En croisière, le pas horizontal garde 0,91 du précédent et gagne 0,0185 bloc (0,205
au plus), le vertical garde 0,91 et gagne 0,011 fois l’écart à l’altitude visée. À la fin du vol, le perroquet
retombe de la même façon qu’à l’apparition.

| Mesure (`parrot-wander3`, 120 s) | BDS | mc-rs avant | mc-rs |
|---|---:|---:|---:|
| Pieds 9 ticks après l’apparition à −58 | −58,94 | en vol | −58,94 |
| Altitude la plus basse | −60 | −60,7 (sous le sol) | −60 |
| Altitude la plus haute | −57,9 | +109,3 | −58,0 |
| Paquets de mouvement par perroquet | 35, 64 et 10 | 560 à 695 | 10, 10 et 10 |
| Vols | 1 | vol permanent | 0 |

Tirage des vols (`volants_parrot_cycles` et `volants_parrot_range` : perroquets sauvages invoqués par vagues à 5 à
27 blocs du joueur, 96 posés au sol à l’apparition, 150 décollages ; `flyers_report.py hazard`). La chance de
décoller dépend du temps passé au sol depuis l’apparition ou le dernier atterrissage, pas de la distance au joueur :

| Temps au sol | Après l’apparition | Après un atterrissage |
|---|---:|---:|
| 0 à 1 s | 0,31 par s | aucun (le vol précédent finit encore) |
| 1 à 3 s | 0,46 par s | 0,19 par s |
| 3 à 5 s | 0,33 par s | 0,05 par s |
| 5 à 12 s | 0,18 par s | 0,04 par s |
| au-delà de 12 s | aucun en 72 s | un en 191 s |

Sur 20 min de `volants_parrot_flights`, aucun perroquet n’a décollé après 25 s. mc-rs tire par tick une chance sur
53 pendant les 5 premières secondes après l’apparition, une sur 110 jusqu’à 12 s, une sur 105 dans les 3 s qui
suivent un atterrissage, une sur 400 jusqu’à 12 s, puis plus rien. Le harnais `volants/perroquet-vols` (24
perroquets, 40 s) compare les décollages par minute et par perroquet à 35 % près : BDS 2,20 et 2,69, mc-rs 1,96 et
2,15 aux deux passes du 15 décembre.

Perroquet apprivoisé (`ptame`, graines données jusqu’à l’ActorEvent 7 par l’étape `feed_until_tamed` du banc) :
chaque graine donne l’ActorEvent 57 (donnée : identifiant de l’objet décalé de 16 bits) puis 6 ou 7 ; à la réussite,
un SetActorData porte le drapeau `TAMED` et le propriétaire (clé 5), sans autre clé. Apprivoisé, le perroquet ne
vole plus au hasard (`random_fly` appartient à `parrot_wild`). À 2,0 blocs des yeux du joueur, il reste 12 s au sol.
Le joueur téléporté à 6 blocs, il le suit (`follow_owner`, départ à plus de 5 blocs, arrêt à 1) et se pose sur son
épaule : SetActorData de la clé 56 (siège `[0,4, −0,2, −0,1]`, le premier du `rideable` de `player.json`) puis
SetActorLink de type 1 demandé par le passager. Il y reste quand le joueur s’accroupit, quand le bot envoie un saut
(sans quitter le sol) et après une téléportation à 30 blocs ; BDS l’envoie alors à la position réseau du joueur.

| Mesure (`ptame`) | BDS | mc-rs avant | mc-rs |
|---|---:|---:|---:|
| ActorEvent par graine | 57 puis 6 ou 7 | 6 ou 7 | 57 puis 6 ou 7 |
| Clés du SetActorData d’apprivoisement | 0 et 5 | 0, 3, 5, 44, 45, 92 | 0 et 5 |
| Vol au hasard une fois apprivoisé | aucun | à 4,4 s | aucun |
| Sur l’épaule après la téléportation à 6 blocs | 7,04 s | jamais | 2,10 s |

Descente de l’épaule (`volants_shoulder2`, `volants_shoulder3`) : le perroquet descend quand la distance de chute du
joueur dépasse 2 blocs (chutes de 2,03, 2,05, 2,11 et 2,2 blocs : il descend ; 0,75 et 1,25 : il reste), au tick où
elle les dépasse, même en l’air (chute de 4 blocs). BDS envoie un SetActorLink de type 0, ni immédiat, demandé par le
passager. Ni l’accroupissement, ni un coup, ni l’eau, ni le vol en créatif ne le font descendre. Tué sur l’épaule,
il disparaît (RemoveActor) puis BDS retire le lien, cette fois immédiat. mc-rs lève l’indicateur à la même distance
(`SHOULDER_DROP_FALL`, `connection/health.rs`).

Sauvegarde (`bds_actors.py` sur le monde de BDS après `volants_shoulder3`) : le perroquet posé est sauvegardé à la
position de l’épaule, avec son propriétaire et les groupes `parrot_tame` et `parrot_riding_player` (sans
`parrot_wild` ni `parrot_not_riding_player`) ; le joueur garde `LeftShoulderRiderID` et `LinksTag`. Au retour du
joueur, BDS envoie l’AddActor du perroquet (clé 56 à zéro), puis après le PlayStatus 3 la clé 56 du siège et le
SetActorLink de type 1. mc-rs sauvegarde les mêmes groupes et remonte le perroquet sur l’épaule du joueur dont
l’identifiant unique est son propriétaire ; sans ce joueur, le perroquet reste immobile.

| Mesure (harnais `volants/perroquet-epaule`) | BDS | mc-rs |
|---|---|---|
| Liens, dans l’ordre : montée, descente après la chute de 2,5 blocs, remontée, montée au retour du joueur, retrait à la mort | 1, 0, 1, 1, 0 immédiat | identiques |
| Chute de 1,25 bloc | reste sur l’épaule | reste sur l’épaule |
| Remontée après la descente | 7,0 à 21,3 s sur 8 relevés (médiane 17,3 s), 22,1 s le 17 décembre | 14,4 s |

Suivi du propriétaire (suite `perroquet-suivi`, [`inventaire/banc-perroquet-suivi.md`](inventaire/banc-perroquet-suivi.md) :
perroquet apprivoisé, joueur téléporté à 6, 8, 9, 10, 12 ou 19 blocs, neuf vols relevés sur BDS) : BDS va d’un nœud
de chemin à l’autre, environ 1,9 bloc à chaque étape (0,16 à 0,2 bloc par tick, la vitesse retombe à 0,03 à chaque
nœud), et monte parfois jusqu’à 5 blocs au-dessus du sol. Dans cinq vols sur neuf, il s’arrête entre 3,4 et 4,9 blocs
du joueur, sous les 5 blocs de `start_distance`, et retombe au sol en battant des ailes ; dans les quatre autres, il
arrive à 0,5 à 2,3 blocs. Posé hors de portée de l’épaule (2 blocs des yeux), il reste au sol 6,7 à 10,4 s (8,8 s en
moyenne sur sept relevés), puis `find_mount` le fait voler jusqu’au joueur et monter sur son épaule. BDS le pose sur
l’épaule de 19,5 à 25,6 s après le début du cas (une fois à 11,6 s, posé d’emblée près du joueur). mc-rs termine le vol
de `follow_owner` sous les 5 blocs, tire l’attente au sol dans l’intervalle relevé, puis vole jusqu’à l’épaule : de
16,3 à 20,2 s. Le banc compare l’instant de la première montée sur l’épaule à 45 % près :
d’un relevé de BDS à l’autre, il va du simple au double.

Chemin de vol vers le propriétaire (suite `perroquet-suivi` rejouée le 18 décembre, six cas relevés deux fois sur
BDS) : BDS va d’un nœud à l’autre, au centre des blocs, et monte d’un bloc par nœud jusqu’à 3 blocs au-dessus du sol
(4 quand le joueur est à 10 blocs ou plus : cas à 10 et 12 blocs, quatre vols sur quatre ; cas à 6, 8 et 9 blocs,
3 blocs dans six vols). Le premier nœud montant est 1 à 3 blocs devant, les suivants 1 ou 2 blocs plus loin, le
dernier est le bloc du joueur, à la hauteur atteinte. Un nœud est atteint dans son bloc à l’horizontale et à moins de
0,165 bloc en hauteur (BDS passe 0,17 bloc sous un nœud sans s’arrêter, et s’arrête à 0,16 bloc sous un autre) ; à
chaque nœud, la vitesse tombe au quart, comme entre deux étapes d’un vol au hasard. mc-rs pose ces nœuds selon ce
relevé, sans le chercheur de chemin de BDS (un mur sur le trajet n’est pas contourné). `find_mount` pose le perroquet
sur l’épaule à moins de 2 blocs des pieds du joueur, pas des yeux : BDS le monte au tick qui suit l’atterrissage, à 1
ou 1,2 bloc du joueur, et pas en vol à 1,9 bloc des yeux. Au-delà de 12 blocs entre ses pieds et ceux du joueur,
`follow_owner` le téléporte au tick suivant sur un bloc à 2 ou 3 blocs du joueur (cas à 19 blocs, deux relevés ;
12 blocs tout juste, pas de saut), MoveActorDelta à ForceMove compris : le harnais `est-20` compare ce saut.

Le banc garde au journal deux mesures, sans les juger : nœuds passés avant la montée sur l’épaule (`nodes`) et
hauteur du vol (`peak`). D’un relevé de BDS à l’autre, le même cas donne de 1 à 6 nœuds et de 2,5 à 4,1 blocs de
hauteur, selon les vols au hasard d’avant l’apprivoisement et les tirages de `find_mount`.

Le cas `volants/perroquet-epaule` attend désormais 30 s la première montée et 25 s la remontée : avec 15 s, le relevé
de BDS du 17 décembre n’avait pas encore son perroquet sur l’épaule au moment des chutes.

L’imitation des monstres ne passe pas par le serveur : avec un zombie à 10 blocs pendant 60 s la nuit
(`parrot-imitate`), BDS n’envoie aucun son de perroquet, mc-rs non plus.

## Vex

Relevé sur BDS 1.26.70.3 (`vex-glass` : joueur derrière six blocs de verre ; `vex-wall` : muret de pierre
de deux blocs ; `vex-low` : muret d’un bloc ; joueur en survie à 9 blocs). Code : `ai/vex.rs`.

Les paquets de BDS suivent la commande de vol du vex de Java au millième : chaque tick ajoute 0,05 fois la
vitesse vers le point voulu, le vex avance de ce pas sans collision, puis garde 0,91 de sa vitesse. Une charge
vise les yeux du joueur à vitesse 1 (0,050, 0,095, 0,137… 0,503 bloc par tick au contact) ; l’errance vise un
bloc d’air à ±7, ±5, ±7 blocs à vitesse 0,25 (0,13 bloc par tick au plus). Au point voulu, la vitesse est
divisée par deux (0,503 puis 0,229). La charge lève le drapeau 43 (`CHARGING`) et le coup le baisse.

| Mesure (`vex-low`) | BDS | mc-rs |
|---|---:|---:|
| Cible prise | 0,42 s | 0,47 s |
| Coups (le troisième tue le joueur) | 1,78, 7,47 et 15,08 s | 1,87, 15,52 et 20,72 s |
| Vitesse au contact | 0,503 bloc par tick | 0,503 bloc par tick |

Avant, dans `vex-wall`, le vex de mc-rs avançait de 5 blocs par paquet et frappait une fois par seconde à
travers le muret (1,54, 2,59 et 3,64 s).

Cible : `nearest_attackable_target` cherche à 70 blocs (`max_dist`), toutes les 10 ticks, avec la vue depuis les
yeux du vex (0,68 bloc au-dessus des pieds) ; la cible tenue est contrôlée à chaque tick et perdue au-delà de 16 blocs
de pieds à pieds (`follow_range`) ou après 3 s hors de vue. Une charge s’arrête quand la cible est perdue, et le vex
continue vers le point visé sans frapper. Derrière le muret de deux blocs (`vex-wall`), le vex de BDS a erré à plus
de 16 blocs du joueur (34 % du temps à moins de 16 blocs) : 35 prises suivies chacune d’une perte au tick suivant,
une charge annulée, aucun coup en 25 s. mc-rs reproduit ce va-et-vient quand son vex s’éloigne (60 prises et 59
pertes dans un rejeu de `vex-low`) ; quand son errance le fait passer à travers le muret, il voit le joueur et frappe
(deux rejeux de `vex-wall` sur deux, coups à 12,7 et 18,5 s).

Errance sans cible (`volants_vex_wander` : huit vex invoqués à 20 blocs d’un joueur en créatif, 180 s) : après
180 s, les vex de BDS sont à 37,1 blocs en moyenne de leur point d’apparition, ceux de mc-rs à 52,9. Le harnais
`volants/vex-errance` (16 vex, 120 s) compare cette distance à 30 % près. Il a réussi aux trois passes du 15
décembre, sans changement du code (dernière passe : 27,5 blocs chez BDS, 33,5 chez mc-rs) : l’écart de `volants_vex_wander` reste dans le tirage, huit vex ne suffisent
pas à le séparer du hasard.

## Allay

Relevé sur BDS 1.26.70.3 (`allay-fetch` et `allay2` : le joueur donne un bloc de terre, une pierre et deux terres
sont lâchées à 8 et 22,5 blocs, le joueur se téléporte à 24 blocs, puis reprend l’objet). Code : `ai/allay.rs`
pour le vol, `entity_interact/allay.rs` pour le don, le ramassage et le lancer.

Don : un clic avec un objet, l’allay les mains vides, sans s’accroupir. BDS envoie `MobEquipment` (un objet),
`Animate`, le son `item_given` puis un SetActorData avec `USING_ITEM` et le propriétaire en clé 5 ; la clé 110
passe à `ambient.tame` 0,25 s plus tard. En créatif, l’objet tenu n’est pas consommé. Reprise : clic les mains
vides, `MobEquipment` vide, son `item_taken`, drapeau et clé 5 remis à −1, l’objet va dans l’inventaire.

L’allay ne ramasse que l’objet donné (même identifiant, même valeur, mêmes données), à moins de 32 blocs, et
l’ajoute à sa réserve tant qu’elle n’est pas pleine. Il le rapporte au joueur et le lance quand il passe à moins de
3 blocs de ses yeux : l’objet part 0,665 bloc au-dessus de l’allay (position réseau), à 0,2 bloc par tick vers
un point 3,36 blocs au-dessus des pieds du joueur, sans son. Après un lancer, il attend 3 s avant de ramasser
à nouveau. Sans objet à ramasser, il suit son propriétaire à partir de 16 blocs et s’arrête à 4.

Vol : la poussée vers le point visé vaut 0,0065 fois le multiplicateur de vitesse (1 en vol stationnaire, 6
vers un objet, 8 vers le propriétaire), avec une traînée de 0,91 sur les trois axes ; elle monte de zéro à sa
valeur en 8 ticks à chaque changement de multiplicateur. L’`AddActor` n’a pas `NO_AI` ; l’allay n’a jamais de
gravité.

| Mesure | BDS | mc-rs avant | mc-rs |
|---|---:|---:|---:|
| Vitesse de croisière, plané / objet / propriétaire (bloc par tick) | 0,072 / 0,433 / 0,56 | non relevée | 0,072 / 0,43 / 0,55 |
| Pointe en suivant le propriétaire | 0,87 | ne suit pas | 0,79 |
| Vitesse moyenne vers l’objet, jusqu’au ramassage | 5,7 blocs/s | ne ramasse rien | 5,5 et 6,0 blocs/s |
| Lancer après le ramassage | 1,16, 1,94 et 2,85 s | jamais | 1,20 et 2,25 s |
| Objet rattrapé par le joueur après le lancer | 0,31 à 0,41 s | pas de lancer | 0,30 et 0,35 s |
| Arrivée auprès du propriétaire après la téléportation | 3,3 s | ne suit pas | 3,1 s |
| Hauteur des pieds en vol stationnaire (sol à −60) | −58,9 à −57,4 | monte de 12 blocs | −58,1 à −56,2 |

Réserve (`volants_allay`, `volants_allay2`, `bds_actors.py`) : l’allay a un inventaire d’une case. BDS le
sauvegarde dans `ChestItems` (case 0, toujours écrite, vide comprise) ; l’objet donné par le joueur est dans
`Mainhand` avec `WasPickedUp`. À la mort, l’allay lâche sa réserve et l’objet donné ; un objet tenu posé par
`/replaceitem` ne tombe pas. `/replaceitem entity … slot.inventory 0` remplit la réserve.

Bloc musical (`volants_allay2`) : un bloc musical qui joue à moins de 16 blocs du centre du bloc devient le bloc
préféré de l’allay pendant 30 s (600 ticks). Avec des objets ramassés, l’allay les porte au bloc et les lance à
moins de 3 blocs de son centre, vers un point 2,34 blocs au-dessus du bloc, et ne les rapporte plus au joueur ;
il garde l’objet donné. Sans rien à porter, `stay_near_noteblock` le ramène vers le bloc (vitesse 8, jusqu’à 0,62
bloc par tick) dès qu’il en est à plus de 16 blocs, jusqu’à 4 blocs (3,4 blocs du centre relevés), puis il erre
autour. À 10 blocs du bloc, il ne bouge pas. Chaque lancer, vers le joueur comme vers le bloc, part un objet à la
fois (deux terres lâchées ensemble : deux lancers à 0,06 s d’écart).

| Mesure (harnais `volants`) | BDS | mc-rs |
|---|---|---|
| Mort avec 5 pierres en réserve et une roche posée par `/replaceitem` | 5 pierres | 5 pierres |
| Mort avec une terre donnée | 1 terre | 1 terre |
| Deux terres ramassées, lancées au joueur | deux lancers à 0,06 s | deux lancers à 0,05 s |
| Retour au bloc musical, distance moyenne au point d’apparition (`allay-bloc-musical`) | 6,4 blocs | 8,7 blocs |

Restent l’immunité aux coups du propriétaire, le son `item_thrown` (BDS l’a joué pour 3 lancers sur 11) et le
texte de bouton de BDS après le don (`action.interact.opencontainer`, mc-rs garde `action.interact.allay`).

## Eau (`mob_water.rs`)

Relevé sur BDS avec `swim.json` (vache lâchée au fond d'un bassin de trois blocs, zombie lâché à la surface,
vache sous un plafond) et `drown.json` (vache et cochon enfermés sous deux blocs d'eau) :

| Grandeur | BDS 1.26.66.1 | mc-rs |
|---|---|---|
| Déplacement vertical d'un tick | 0,8 fois le précédent, + 0,02 en nageant vers le haut, − 0,02 sinon : vache +0,020, +0,036, +0,049 ; zombie −0,020, −0,036, −0,049 | même formule |
| Vitesse limite | 0,1 bloc par tick vers le haut et vers le bas | idem |
| Nage vers le haut | mobs qui déclarent `minecraft:behavior.float` (vache, cochon, creeper, poule, araignée, mouton, loup, villageois…), pieds à plus de 0,4 bloc sous le haut de l'eau, 164 ticks sur 196 | idem, tirage à 0,8 par tick |
| Eau qui porte sans faire nager | pieds entre 0,35 et 0,4 bloc sous la surface ; au-dessus de 0,34, physique de l'air | idem |
| Marche au fond | zombie : 0,0226 bloc par tick à vitesse établie (0,098 × vitesse) | même formule |
| Réserve d'air | métadonnée 7 (`AIR`), 300 au départ, −1 par tick quand les yeux (0,85 de la hauteur) sont dans l'eau | idem |
| Noyade | à 0 : 2 points (ActorEvent 2, donnée 9) toutes les 10 ticks ; vache et cochon morts au cinquième, 15,0 s après leur arrivée sous l'eau (mc-rs : 15,0 s) | idem |
| Tête hors de l'eau | réserve à 300 et drapeau BREATHING levé dans le même SetActorData | idem |
| AddActor | BREATHING baissé ; levé dans un SetActorData au premier tick si la tête est à l'air | idem |

Les zombies et les squelettes ne nagent pas et ne se noient pas (`breathes_water` de leur
`minecraft:breathable`). Restent : les ticks d'entrée dans l'eau, où BDS fait la moyenne des formules de
l'air et de l'eau, la montée de la marche au fond jusqu'à sa vitesse établie, les poissons hors de l'eau, et
l'ordre des paquets de la noyade (BDS : ActorEvent puis réserve d'air, santé au tick suivant ; mc-rs : réserve d'air puis
ActorEvent, santé au même tick).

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

Un mob invoqué ou sorti d'un œuf est suivi, juste après l'AddActor, d'un son « spawn » à 0,85 fois sa
hauteur (BDS le place à la tête des quadrupèdes, jusqu'à 0,76 bloc devant le centre pour la vache ; mc-rs au
centre), et le joueur à l'origine de l'apparition reçoit avant l'AddActor un ActorEvent 67 (`ENTITY_SPAWN`)
qui porte l'identifiant numérique du type et l'origine : 2 pour `/summon`, 1 pour un œuf.

Œufs d'apparition (`entity_interact/eggs.rs`, `egg.json` : œufs de vache et de zombie posés sur le sol) : le
mob apparaît au centre du bloc voisin de la face cliquée, regard tiré au hasard, tangage nul, avec
l'équipement et les propriétés d'un mob invoqué ; l'œuf est consommé en survie et reste en créatif. Le nom
donné à l'œuf à l'enclume passe au mob. Œufs sur une cage à monstres non traités.

Aucun son de coup ni de mort ne part du serveur non plus : sur les mêmes captures (des milliers de coups, 154 morts dans `armor.json`), BDS n'envoie ni « hurt » ni « death », le client les joue d'après l'ActorEvent. mc-rs en envoyait un à chaque coup.

Aucun son d'ambiance ne part du serveur : sur 33 captures de BDS, le client joue seul le meuglement ou le grognement, d'après les métadonnées 108 à 110 de l'AddActor (intervalle et nom du son). mc-rs en envoyait un toutes les 2,5 s environ par mob, en plus de ceux du client. BDS envoie en revanche « ambient.in.water » pour un animal dans l'eau, que mc-rs n'envoie pas.

mc-rs garde le drapeau NO_AI sur les autres mobs. Son effet sur le vrai client reste à vérifier.
Le saut de la tête après un silence, signalé par l’audit, n’a pas demandé de seuil d’envoi des
angles à la relecture des captures.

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
   est le point de surface, chaque sol suivant un point de grotte.
3. Tirage au poids parmi les conditions admises pour ce biome, ce milieu, cette hauteur, la difficulté
   et la lumière. Une seule liste peut contenir plusieurs populations, comme les animaux et les slimes
   à midi. Le bloc et la distance au joueur sont vérifiés sur la règle retenue (24 à 44 blocs par
   défaut). Un échec termine l’essai. [Adresses et relevé du tirage](19-MOB-SYSTEM-ETAT-DES-LIEUX.md#apparition-naturelle-des-slimes)
4. Plafond de la population, compté sur 9 × 9 chunks autour du point, séparément en surface et en grotte :
   monstres 8 / 16, animaux 4 / 0, aquatiques 36 / 0, ambiants 0 / 2. Le plafond global de 200 et le
   nombre de places sous `density_limit` réduisent la taille du groupe. BDS vérifie pour chaque
   membre si sa population peut encore grandir.
5. Pour `minecraft:herd`, BDS tire `U` entre 0 et 1 et calcule `min + roundf(U² × (max − min))`.
   Chaque membre est tenté au même point. Après un refus de placement, le spawner tente le membre suivant.
   `permute_type` change l’espèce en cours de groupe. Une entrée sans espèce conserve le dernier
   identifiant choisi. BDS compte la variante créée sous son identifiant. En monde plat, le contrôle
   du slime construit exige un tirage égal à 1 parmi les entiers de 0 à 3.

La plupart des monstres de l’Overworld demandent une lumière de bloc nulle et une lumière du ciel
sous 7 après correction de l’heure ou de l’orage. Les animaux demandent une lumière d’au moins 7
après correction de l’heure. De nuit, BDS en a fait apparaître dans une seule zone de 9 × 17 blocs.
Les mobs posés par ce spawner et les cavaliers des chevaux zombies peuvent disparaître si leur
définition porte `minecraft:despawn`. Ils disparaissent aussitôt à plus de 44 blocs du joueur le plus
proche. Au-delà de 32 blocs, la chance vaut 1 sur 800 par
tick après 30 s sans blessure. Un nom, l’apprivoisement, une laisse ou un joueur en selle empêche
la disparition. Le cheval zombie garde cette règle avec son cavalier zombie.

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
blocs n'a disparu en 6 min, à découvert comme sous un toit. Les
grottes donnent un tiers de groupes de moins que sur BDS. Les animaux de BDS apparus la nuit sont tous dans la
même petite zone, sans doute éclairée (non vérifié) ; mc-rs n'en fait apparaître aucun la nuit.

Les [slimes](19-MOB-SYSTEM-ETAT-DES-LIEUX.md#apparition-naturelle-des-slimes) ont leurs propres
règles de lumière. Le [phantom](19-MOB-SYSTEM-ETAT-DES-LIEUX.md#apparition-naturelle-des-phantoms)
participe au tirage de surface. Si le contrôle d’insomnie réussit, le spawner déplace le mob
au-dessus du joueur avant de l’ajouter au monde.

Le plein orage réduit de 10 la lumière du ciel pour les règles avec `adjust_for_weather`.
Au rejeu de `cx-spawn-profile.json`, les 65 s de nuit par temps clair donnent 14 monstres
sur mc-rs, contre 5 au passage précédent et 8 sur BDS. Aucun phantom ni slime n’apparaît
dans ces trois fenêtres.

### Champs des règles de Mojang

Relevé du 22 décembre 2026 sur les 61 fichiers de `behavior_pack/spawn_rules/` (bedrock-samples 1.26.70.3). Le test
`every_rule_field_is_known` (`spawn_rules_vanilla/field_tests.rs`) échoue si une version ajoute un champ, et
`scripts/dev/build_spawn_rules.py` refuse un champ de `description` ou de la racine qu'il ne recopierait pas. Les
étiquettes des 90 biomes sont celles de Mojang ; une règle cite `sunflower_plains`, qu'aucun biome ne porte.

Champs mal lus ou ignorés avant ce relevé :

| Champ | Règles touchées | Effet dans mc-rs avant | État |
|---|---|---|---|
| `spawns_on_block_filter` en objets `{"name": …}` | tatou (3 conditions), loup (3) | liste vide : le tatou n'apparaissait jamais, le loup pas dans ces biomes | lu |
| `minecraft:grass`, ancien nom du bloc d'herbe | lapin (5) | jamais de lapin sur l'herbe ; seul le cheval zombie avait la correspondance | lu pour toutes les règles |
| `herd` en liste | cheval (2), poisson tropical (3) | groupes d'un seul, événement perdu | un groupe tiré à chances égales, robe ou espèce commune |
| `herd.event` avec `event_skip_count` | renard, axolotl, ours polaire (`entity_born`) | ignoré hors patrouilles | petits après les premiers membres |
| `spawns_lava` | arpenteur | condition toujours fermée : aucun arpenteur | ouverte dans la lave ; sur un sol sec, la règle entre dans le tirage puis échoue (déduit de deux forêts du Nether) ; les autres espèces n'apparaissent plus dans la lave |
| `spawns_on_surface`, `spawns_underground` sous l'eau | conditions aquatiques | ignorés dès que `spawns_underwater` était présent | appliqués |
| `disallow_spawns_in_bubble` | axolotl | une colonne de bulles ne comptait comme de l'eau pour aucune espèce | appliqué |
| `spawn_event` `change_to_skeleton` | vagabond (2) | ignoré | groupe entier de squelettes, toujours sous terre et une fois sur cinq ailleurs |
| petits de `minecraft:entity_spawned` | toutes | 5 % pour les animaux, 0 pour les monstres | chance de chaque définition (`spawn_events.json`) : 5 % vache et zombie, 10 % loup et ours polaire, 20 % cheval, 25 % lapin, 50 % arpenteur |
| `herd.initial_event` `as_rider` | noyé (1) | ignoré | adulte au trident sur un nautile zombie |
| `herd.event` `spawn_with_rider` | chameau momifié | ignoré | husk et parched en selle, à 1,405 bloc au-dessus des pieds du chameau comme chez BDS |
| `biome_filter` `is_snow_covered` | lapin (1) | toujours faux | à mesurer |
| `weight.rarity` | tatou (2), loup (1), badlands | ignoré | à mesurer, sans documentation de Mojang |

Les autres champs étaient lus et appliqués : étiquettes de biome, lumière, hauteur, difficulté, distance, poids,
`density_limit`, `permute_type`, délai, âge du monde, événement et village des patrouilles. Le gardien n'a ni poids ni
biome dans sa règle : mc-rs le lit comme un poids nul.

### Relevés de BDS 1.26.70.3, suites `apparition-*`

Les mobs sont tués chaque seconde pendant 60 s par site ; les chiffres viennent des paquets reçus par le bot.

- Un corps garde sa place dans le plafond jusqu’à son retrait, vingt ticks après la mort. Sur les sites de jour, avec
  moins de quatre animaux vivants mais quatre ou plus en comptant les corps, BDS crée 13 groupes en 123 s ; sous quatre
  corps compris, 279 en 379 s. Avant la correction, mc-rs en créait 195 en 150 s dans le premier cas.
- Un mob apparaît à 0,49 du bloc en x et en z (majoritaire chez 36 espèces). Poissons, dauphin, calmars et nautile sont
  au coin du bloc, le nautile zombie monté au milieu.
- Les membres d’un groupe aquatique partagent la colonne et tirent chacun leur hauteur sur quatre blocs : de 58 à 61
  sous une surface à 62 pour les poissons et le dauphin, de 57 à 60 pour les calmars et le nautile.
- La glace ordinaire ne ferme pas la surface : noyés et poissons apparaissent dessous, dans l’océan gelé.
- L’`AddActor` porte la position de création. mc-rs jouait d’abord un tick du mob, ce qui déplaçait les poissons de 0,2 bloc
  au plus ; un mob naturel saute maintenant ce tick.
- Le piglin zombifié vient toujours seul (118 sur 118, trois biomes du Nether), alors que sa règle demande deux à quatre
  membres.
- Le husk et le parched du chameau momifié, comme le nautile du noyé, prennent la place de leur groupe dans les plafonds et
  disparaissent comme lui. mc-rs les sauvegarde avec `NaturalSpawn` ; ce que BDS écrit pour eux n’a pas été relevé.

Résultats et écarts restants : [`38-PARITE-BDS.md`](38-PARITE-BDS.md), « Apparition naturelle ».

L’événement de troupeau `minecraft:spawn_adult_with_rider` crée un cheval zombie adulte et un
zombie équipé via `minecraft:spawn_as_rider`. Le spawner utilise le système commun de monture.
Le cheval ouvre la paire d’AddActor avec le lien de type 1, suivi du zombie adulte et du
`SetActorLink` une fois les deux acteurs visibles. Les [relevés et fichiers du pack
BDS](19-MOB-SYSTEM-ETAT-DES-LIEUX.md#chevaux-zombies) détaillent la règle.

### Rythme de nuit en monde plat

Le scénario `cx-rythme-nuit` repart d’un monde neuf par fenêtre de cinq minutes. Le joueur reste
en créatif à (8,5 / −60 / 8,5), en difficulté normale, à l’heure 18 000, par temps clair. Les cycles
du jour et de la météo sont arrêtés, `doInsomnia` vaut `false` et la distance de simulation vaut
4 chunks. Le banc alterne l’ordre des serveurs sur six paires et déduplique les `AddActor` par
identifiant. Les intervalles à 95 % de Fieller sont calculés sur les taux par paire.

Sur `e4991d2`, BDS 1.26.66.1 donne 316 apparitions en 30 minutes (10,53/min) et mc-rs en donne
270 (9,00/min). Le rapport mc-rs / BDS vaut 0,854, avec un intervalle de 0,698 à 1,006. La première
minute de chaque passage comptabilise 107 apparitions BDS et 128 mc-rs. Après cette minute,
BDS en donne 209 et mc-rs 142 en 24 minutes par serveur, soit un rapport de 0,679 et un intervalle
de 0,488 à 0,852. L’intervalle à 97,5 % de 0,436 à 0,893 tient compte des deux comparaisons,
sur la fenêtre entière et après remplissage.

Les apparitions sont toutes en surface. La distance médiane de la première position publiée vaut
41,00 blocs sur BDS et 41,03 sur mc-rs. La population moyenne vaut 9,87 et 9,33, avec des maxima
de 17 et 13. Le bot voit 251 et 214 retraits, dont 220 et 185 avec une dernière position à 42 blocs
ou davantage. La médiane avant retrait, calculée avec les mobs encore visibles à la fin, vaut
33,21 s sur BDS et 32,00 s sur mc-rs.

La sonde sur BDS lit le tirage de groupe à `0x141da1429–0x141da1454` et le calcul des places de
densité à `0x141da15c6–0x141da15d0`. Sur 99 groupes tirés entre 2 et 4, BDS en demande 50
de taille 2, 37 de taille 3 et 12 de taille 4. Dans la capture de référence, un même groupe
peut contenir jusqu’à quatre zombies villageois. Le changement de variante se fait à `0x141da192b`
et un tirage sans identifiant conserve la variante précédente à `0x141da1915`.

Après correction, six nouvelles paires donnent 272 apparitions sur BDS et 310 sur mc-rs en
30 minutes par serveur (9,07/min et 10,33/min). Le rapport mc-rs / BDS vaut 1,140, avec un
intervalle de Fieller à 95 % de 0,823 à 1,595. Après la première minute de chaque passage, le
total sur 24 minutes par serveur vaut 166 sur BDS et 180 sur mc-rs (6,92/min et 7,50/min).
Le rapport vaut 1,084, avec un intervalle de 0,647 à 1,787. Les deux intervalles incluent 1.

Chaque fenêtre retenue dure 300,000 à 300,001 s. Le compteur de jeu gagne entre 5 998 et 6 000
ticks, et le bot reste à moins de 0,000011 bloc de sa position. Le passage BDS 02 a été rejoué
après une capture à 4 251 ticks. Le passage BDS 03 a été relancé après un délai d’autorisation
Xbox Live avant la connexion.

La population visible moyenne vaut 9,46 sur BDS et 9,92 sur mc-rs. Le bot voit 220 et 251
retraits sans mort annoncée, dont 196 et 225 avec une dernière position à 42 blocs ou plus.
La durée médiane avant retrait vaut 36,61 s et 28,10 s (Kaplan–Meier). BDS publie deux
chevaux zombies et leurs cavaliers. Le binaire mc-rs de cette série en publie zéro.

Après l’ajout de la règle du cheval zombie, les deux fenêtres de contrôle donnent 39 et 40
autres monstres sur BDS, puis 52 et 42 sur mc-rs. Les six rejeux mc-rs totalisent
282 autres monstres en 30 minutes (9,40/min). L’ensemble des quinze fenêtres BDS en
donne 695 en 75 minutes (9,27/min).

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
`zombie-attaque` est réussi (événements et santé du joueur). Le délai entre deux coups est le `cooldown_time` de
`melee_attack` ou `melee_box_attack`, une seconde par défaut : le hoglin adulte, à 2 s, frappe toutes les 40 ticks chez
BDS comme chez mc-rs (`sons-melee/hoglin`).

Sons de mêlée (suite `sons-melee`, [`inventaire/banc-sons-melee.md`](inventaire/banc-sons-melee.md) : un mob invoqué à
deux blocs du joueur, blessé par lui avec `/damage` pour qu'il le prenne pour cible sans tirage) : le zombie, le husk,
le noyé, le zombie-villageois, l'araignée, l'endermite, le wither squelette, le vindicateur, le ravageur, le hoglin, le
zoglin et le piglin barbare jouent `attack` au tick qui suit chacun de leurs coups, à mi-hauteur de leur boîte (hauteur
de la clé 54 multipliée par l'échelle de la clé 38 : 1,21 bloc pour le wither squelette), avec `BabyMob` pour un petit.
Le slime (`mobs-restes/slime-cadence`) et le phantom (`volants-restes/phantom-pique`) suivent la même règle, un tick après
le coup. Le hoglin, le zoglin et le piglin barbare jouent aussi `angry` (`angry_sound` de `minecraft:angry`) un tick après
`mob.warning`, puis toutes les 2 à 5 s (`sound_interval`) tant qu'ils ont une cible. Un mob invoqué avec un événement
autre que `minecraft:entity_spawned` (`as_adult`, `spawn_adult`, `spawn_skilled_adult`) ne joue pas `spawn`.

Restent :

- l'attaque retardée du ravageur (`delayed_attack`) : chez BDS, `attack.strong` à ses pieds six ticks avant chaque
  coup, un coup toutes les 31 ticks ; mc-rs frappe comme un mob de mêlée ordinaire (écart connu de
  `sons-melee/ravager`) ;
- les autres mobs de mêlée (loup, golem de fer, piglin, piglin zombifié, ours polaire, abeille, warden…), sans son
  `attack` faute de relevé ;
- la colère qui dure après la perte de la cible (`duration` de `minecraft:angry`, 10 s, 30 s pour le piglin barbare) ;
- le poisson d'argent et l'araignée venimeuse : blessés par le joueur, ils ne l'ont pas frappé en 6 s chez BDS, alors
  que ceux de mc-rs le frappent ; le poisson d'argent de BDS ne l'a même pas pris pour cible. Sa prise de cible sans
  coup reçu suit maintenant celle de BDS (voir 19-MOB-SYSTEM-ETAT-DES-LIEUX, « Poisson d'argent »), pas encore sa
  réponse à un coup.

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

Coups portés par le joueur (`armor.json`, `armor_window.json`) : au tick qui suit chaque coup, poing compris
et même sur un mob déjà mort, BDS renvoie tout l'inventaire du joueur (fenêtres 0, 120, 124 et 119), usure
de l'arme comprise. mc-rs le renvoie aussi, une fois le coup appliqué (rejoué : l'épée y passe de 0 à 1, puis
2 et 3 d'usure), dans le format de l'inventaire initial (voir 38-PARITE-BDS, harnais `inventaire-initial`).
Sans le vrai client, rien ne dit si ce renvoi lui sert.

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
`ShootFireball`), appliquées par `server/mob_step.rs`.

### Comportements

| Executor | Composant vanilla | Profils | Mesuré contre BDS |
|---|---|---|---|
| `IdleLookExecutor` | `look_at_player`, `random_look_around` | tous les mobs qui les déclarent | tête qui tourne au repos, voir « Regard au repos » |
| `FlatRandomRoamExecutor` | `random_stroll` (intervalle 120 ticks, 10 blocs) | tous les mobs au sol | vitesse oui ; durée des pauses non |
| `MeleeAttackExecutor` | `melee_attack`, `melee_box_attack` | Melee, Neutral | zombie : poursuite, portée en boîte et cadence (voir « Combat ») ; autres espèces non |
| `KineticExecutor` | `use_kinetic_weapon`, `mount_pathing` | zombie à la lance de fer et sa monture | [Charge du cheval zombie](#charge-du-cheval-zombie) |
| `CreeperSwellExecutor` | `swell` | CreeperSwell | vitesse de poursuite, mèche et distances (voir « Combat ») |
| `BowAttackExecutor` | `ranged_attack` | Bow | squelette (voir « Combat ») ; autres espèces non |
| `PanicExecutor` | `panic` | Passive | oui, voir « Fuite, nourriture et reproduction » |
| `TemptExecutor` | `tempt` | Passive | vache, même section |
| `BreedExecutor` | `breed` | Passive | vache et mouton, même section |
| `FlyRoamExecutor`, `FlyShootExecutor`, `FlyAttackExecutor` | `float_wander`, tirs du wither, vex | Flying… | non |
| `ChargedShotExecutor`, `FloatFlight`, vol du phantom | tirs du blaze et du ghast, `float_wander` du ghast et de la chauve-souris, `circle_around_anchor` et `swoop_attack` | FlyingShooter, FlyingMelee | oui, voir « Blaze, ghast et phantom » |
| `CreakingExecutor` | creaking | Creaking | non |
| `DragonFlight` (contrôleur, `ai/dragon.rs`) | vol, phases et tirs du dragon | Dragon | oui, voir « Dragon de l'Ender » |
| `GuardianLaserExecutor` | `guardian_attack` | GuardianLaser | non |

Composants vanilla courants sans équivalent : `nearest_attackable_target` hors joueurs, `avoid_mob_type`,
`follow_parent`, `pickup_items`, `equip_item`, `flee_sun`, `stomp_turtle_egg`. `mount_pathing` sert
au cheval zombie. `float` est lu par la physique de l’eau et `leap_at_target` par `MeleeAttackExecutor`
(voir « Araignée »).

## Charge du cheval zombie

Les scénarios `cx-mounted-zombie` et `cx-mounted-zombie-ranges` invoquent la paire avec
`minecraft:spawn_adult_with_rider` dans une salle fermée au sol de pierre. Le joueur est en
survie, en difficulté normale. Le premier scénario téléporte le joueur, force la descente,
puis tue un second cavalier. Le contrôle fait partir la paire à 15 blocs puis à 1 bloc
et relève aussi la mort du cheval.

Le pack `vanilla_1.26.50` de BDS 1.26.66.1 alterne `on_zombie_horse` et `not_on_zombie_horse`
selon la propriété serveur `minecraft:is_riding_zombie_horse`. Le premier groupe fait
marcher le cheval à 1,4 fois son attribut de mouvement. Le second fait marcher le zombie à
sa vitesse habituelle. Le cheval suit la route par les contrôleurs de marche et de regard.
Le zombie suit le siège à 0,6 bloc au-dessus des pieds du cheval et regarde le joueur.

| Paramètre de la charge | En selle | À pied |
|---|---:|---:|
| Début d’utilisation de la lance | 12 blocs | 10 blocs |
| Distance de repositionnement en plus du milieu de la portée | 8 à 9 blocs | 6 à 7 blocs |
| Distance de retrait après expiration de la charge, en plus du milieu de la portée | 11 à 13 blocs | 9 à 11 blocs |

La lance de fer du pack `vanilla_1.26.0` s’arme en 12 ticks. Le comportement divise
sa portée par deux (segment de 1 à 2,25 blocs, marge de boîte de 0,25) et ramène
à 20 % ses seuils de vitesse. Le coup suit la visée du zombie entre les deux
extrémités, avec les collisions des blocs. Le serveur calcule les dégâts à partir
de la vitesse relative projetée sur la visée et annonce le coup de lance par
`ActorEvent` 80. La mort du cavalier rend la conduite au cheval. Le lien disparaît
avec le corps du zombie. [Paramètres du comportement](https://learn.microsoft.com/en-us/minecraft/creator/reference/content/entityreference/examples/entitygoals/minecraftbehavior_use_kinetic_weapon?view=minecraft-bedrock-stable) · [Paramètres de l’arme](https://learn.microsoft.com/en-us/minecraft/creator/reference/content/itemreference/examples/itemcomponents/minecraft_kinetic_weapon?view=minecraft-bedrock-stable)

| Mesure dans `cx-mounted-zombie` | BDS 1.26.66.1 | mc-rs, rejeu 02 | mc-rs, rejeu final 03 |
|---|---:|---:|---:|
| `MoveActorDelta` de la première poursuite, cheval / cavalier | 140 / 140 | 143 / 136 | 136 / 137 |
| Vitesse en ligne droite, deux chevaux (blocs/s) | 5,172 / 4,434 | 5,689 / 4,862 | 4,015 / 6,172 |
| Distance horizontale du cavalier au premier coup (blocs) | 2,46 / 2,47 | 2,34 / 2,26 | 2,44 / 2,29 |
| Points de vie perdus au premier coup | 7 / 6 | 8 / 6 | 6 / 8 |
| Recul initial, horizontal et vertical (bloc/tick) | 0,40 / 0,40 | 0,40 / 0,40 | 0,40 / 0,40 |
| Coups pendant la première poursuite (8 s) | 6 | 2 | 2 |
| Coups après le déplacement du joueur, avant la descente | 2 | 1 | 1 |
| Coups du zombie descendu | 5 | 2 | 1 |
| Retrait du lien après la mort du cavalier | 1 058 ms | 990 ms | 960 ms |

Le cheval tire son attribut de mouvement entre 0,205 et 0,275. Les vitesses
de poursuite suivent la formule de marche avec le multiplicateur 1,4. Les deux
acteurs annoncent un `Ticks` nul pendant la première poursuite et le cheval
poursuit la nouvelle position du joueur après la téléportation. Le contrôle
`cx-mounted-zombie-ranges` retrouve l’approche à 15 blocs, l’activation de la lance
en chemin et les coups à pied après la mort de la monture. Le contrôle final donne
deux coups à pied à 599 ms d’intervalle. Le lien du cheval est retiré au tick de
sa mort sur mc-rs, 93 ms après sur BDS.

Les reculs BDS peuvent se succéder à 11 ticks d’intervalle. Un coup cinétique
sur mc-rs ouvre une fenêtre de 11 ticks côté cible. La vitesse relative change
quand le bot est repoussé. BDS déplace le bot côté serveur dans ce scénario,
et les entrées immobiles du bot de mc-rs gardent ses pieds au point de départ.
Le nombre de coups et la trajectoire après le premier contact diffèrent.

Machine de BDS, lue dans le binaire Linux 1.26.66.1 (`UseKineticWeaponGoal`, `tick` en 0x56a09b0) et reprise
dans `ai/kinetic.rs`. Le comportement passe par quatre états : approche, charge, repli et attente. En approche,
sous la distance de début d’utilisation, il passe en charge et lève la lance si elle ne l’est pas déjà : une
utilisation court d’une charge à l’autre et dure 238 ticks (12 d’armement, 225 de dégâts), et seuls les coups de
ses 147 premiers ticks font reculer. En charge, quand la distance horizontale à la cible tombe sous le milieu de
la portée (1,625 bloc), il se replie vers un point tiré à 8 ou 9 blocs de la cible en selle. Le calcul de BDS
passe un angle en radians à une fonction qui attend des degrés : le point tombe toujours au sud (+z) de la
cible, à moins d’un bloc de son axe, d’où que vienne le cheval. Le repli prend fin au point, ou quand un
compteur de la navigation atteint 21 ; mc-rs lit ce compteur comme le temps passé sans avancer d’un bloc. Le
cheval revient alors en approche si la cible est au-delà du milieu de la portée, sinon il part vers un point
au hasard. À la fin de l’utilisation vient l’attente : un point de retrait tiré de la même façon à 11 à 13
blocs, 20 ticks au moins (`cooldown_time` par défaut), puis une nouvelle approche. Les coups ne dépendent pas de
l’état : la lance frappe à chaque tick d’utilisation où la vitesse relative et la visée le permettent.

Suite `cavalier` (BDS 1.26.70.3, [rapport](inventaire/banc-cavalier.md)) : huit cavaliers invoqués à tour de rôle
des quatre côtés du joueur, sur une plateforme de 49 blocs. La vitesse du cheval, tirée au hasard, décide de la
suite des coups. Un cheval lent frappe en série, toutes les 11 à 16 ticks, un joueur que chaque coup projette de
2 à 3 blocs ; un cheval rapide le rattrape à moins de 1,625 bloc et se replie au sud après un ou deux coups.
Trois relevés de BDS donnent 39, 41 et 51 coups pour les huit chevaux, mc-rs 46 à 51. `cavalier/long` suit une
utilisation entière : BDS lève la lance au tick 9, la baisse au tick 247 et la relève au tick 269, mc-rs aux
ticks 5, 241 et 262. Dans `a-pied-ouest` et `a-pied-nord`, le cheval est tué à l’invocation et le zombie à pied
frappe toutes les 17 ou 18 ticks avec recul sur les deux serveurs. Dans l’arène fermée de `monstres/cavalier`,
BDS frappe 4 à 8 fois en 12 s selon le cheval, nombre comparé à quatre coups près.

Reste un écart : bloqué contre le joueur à la fin d’une utilisation, le zombie à pied de BDS ne bouge pas et
recharge une soixantaine de ticks plus tard, celui de mc-rs part vers un point au hasard et contourne le joueur.

## Araignée

Relevé sur BDS avec `spider.json` et ses variantes (araignée invoquée de nuit devant un mur de six blocs, sur
le plat, de jour, puis contre un joueur retenu par une toile d'araignée pour mesurer le saut) :

- elle monte un mur de 0,2 bloc par tick dès le contact, sans sauter, drapeau WALLCLIMBING (bit 18) levé au
  contact et baissé en haut. mc-rs : même montée, même drapeau, vérifiés avec le même scénario ; la recherche
  de route de l'araignée passe par le haut des murs (`CLIMB_MAX_RISE`, 16 blocs) ;
- de jour (luminosité au-dessus de 0,49, `environment_sensor` de sa définition), elle ne cherche pas de
  cible et ne riposte qu'une fois frappée ; de nuit, elle cible le joueur : métadonnée 6 (`TARGET_EID`)
  à l'identifiant du joueur, drapeau ANGRY au tick suivant, cible remise à 0 à sa mort. mc-rs envoie la même
  suite (vérifié de jour et de nuit) ;
- une cible hors de vue est gardée 3 s (`must_see_forget_duration` par défaut) ; une toile ne cache pas le
  joueur ;
- saut sur la cible (`leap_at_target`) : un saut ordinaire (0,42), la marche continue ; environ 0,3 par
  tick entre 1,0 et 1,3 bloc de centre à centre (56 sauts sur 185 ticks), 0,09 entre 0,5 et 0,9, aucun
  au-delà de 1,9 (160 ticks) ni sous 0,5 (89 ticks). mc-rs tire 0,3 par tick entre 0,5 et 1,3 bloc ;
- coups entre 1,8 et 2,5 blocs, la boîte de `melee_box_attack` (demi-largeur 0,7, portée 0,8, plus le
  joueur).

Écart qui reste : sans collision entre entités, l'araignée de mc-rs finit sur le joueur (0,03 bloc de
centre à centre), celle de BDS reste entre 0,6 et 2,5 blocs.

Une boîte de collision arrêtée contre un mur loin de l'origine (x = −190) tombe, une fois arrondie en f32,
3 µm dans le mur, et la collision l'ignorait : l'araignée traversait. Les tests de contact de
`mob_physics.rs` tolèrent maintenant 0,001 bloc.

## Effets de statut (`mob_effects.rs`)

Relevé avec `effects.json` : une vache puis un zombie reçoivent par `/effect` Vitesse II, Poison, Régénération II,
Invisibilité, Dégâts et Soin instantanés, Wither.

- Tout effet actif apparaît dans la métadonnée 131 (`VISIBLE_MOB_EFFECTS`, identifiant décalé d'un bit) ;
  un effet instantané y reste un tick. Invisibilité lève aussi le drapeau INVISIBLE.
- Seuls Vitesse et Lenteur envoient un MobEffect (ajout, retrait) et un UpdateAttributes de
  `minecraft:movement` qui porte le modificateur de Java : « MovementSpeed », +0,2 par niveau, ou
  « MovementSlowdown », −0,15 par niveau, en multiplication du total (vache sous Vitesse II : 0,35). La
  marche du mob suit le même facteur. Poison, Régénération, Invisibilité et Wither n'envoient que la
  métadonnée.
- Poison I : 1 point toutes les 25 ticks, le premier 20 ticks après l'ajout, ActorEvent HURT de cause 14 ;
  Régénération II : 1 point dès le premier tick puis toutes les 25 ticks, sans ActorEvent ; Wither I : un
  coup de cause 15 au bout de 20 ticks, armure ignorée (le zombie perd 1 point avec son armure de 2).
- Dégâts instantanés : 6 points sur la vache. Le zombie, mort-vivant (famille `undead` de sa définition),
  est soigné par Dégâts instantanés et perd 4 points par Soin instantané, sans ActorEvent ; Poison et
  Régénération ne lui font rien, pas même la métadonnée.

Le même scénario rejoué sur mc-rs donne les mêmes paquets aux mêmes ticks. Non relevés : les autres
effets (Lenteur relevée seulement à l'amplificateur 255, dans `breed.json`), l'effet d'une potion jetée
ou d'une flèche sur un mob, l'envoi des effets à un joueur qui découvre le mob.

## Mobs spéciaux

Relevés avec `special.json` (jour) et `special2.json` (nuit, trois difficultés), monde plat, joueur en survie sous
Régénération 255.

- Araignée des cavernes : neutre de jour comme l'araignée. La nuit, chaque coup pose Poison I au joueur (MobEffect
  d'ajout puis de modification à chaque coup) pour 140 ticks en normal et 300 en difficile. La durée vient de
  `minecraft:attack` (`effect_name`, `effect_duration`) des groupes que la définition ajoute selon la difficulté,
  lus par `build_mob_definitions.py` (`attack_effect`) ; le même champ donne la faim du husk, le wither du
  wither squelette et le poison de l'abeille. mc-rs donne les mêmes durées.
- Slime : `/summon` tire la taille 1, 2 ou 4 (une chance sur trois). La taille part dans VARIANT (métadonnée 2), l'échelle
  reste 1 et la boîte vaut 0,52 bloc par taille ; vie, vitesse et dégâts (0, 2, 4) sont ceux du groupe de la taille
  (`sizes`). À sa mort, rien ne naît tout de suite : au retrait du corps, 20 ticks plus tard, 2 à 4 enfants de la
  taille moitié apparaissent ensemble au centre du bloc de la mort, hauteur comprise (4 enfants d'un grand slime ;
  3, 3, 2 et 2 de quatre moyens). Seul le petit slime lâche des boules de slime. mc-rs suit ces règles. Les
  événements `spawn_small`, `spawn_medium` et `spawn_large` de `/summon` fixent la taille.
- Déplacement et coups du slime (`ai/slime.rs`, BDS 1.26.70.3, `mobs-restes/slime-cadence`) : le slime se tourne vers
  sa cible de 30° par tick au plus, attend au sol un délai tiré dans `jump_delay` (0,16 à 0,5 s une fois la cible prise,
  0,5 à 1,5 s au calme ; 0,667 à 2 s et 2 à 6 s pour le cube de magma), puis bondit : 0,42 vers le haut et 0,157 bloc
  vers l'avant au tick du saut (vitesse de marche pleine, 0,4 pour le moyen, sans montée progressive), puis l'élan de
  l'air, 0,093 à 0,090 bloc par tick. Sans cible, il change de direction toutes les 2 à 5 s. Les coups viennent de
  `minecraft:area_attack` : quand la boîte du joueur passe à 0,15 bloc de la sienne, au plus un toutes les 0,5 s
  (2 points pour le moyen, 4 pour le grand, rien pour le petit ; 3, 4 et 6 pour le cube de magma), avec le son
  `attack` au milieu de sa boîte et sans ActorEvent ARM_SWING. Contre un joueur adossé à un mur, BDS a mis 6 coups
  en 12 s et mc-rs 9 : après chaque coup, BDS fait reculer le joueur lui-même et le slime est repoussé plus tôt.
- Enderman : il n'attaque pas le joueur qui ne le regarde pas (aucune cible en 20 s de jour, 13 s de nuit). Il se
  téléporte seul : douze fois en 20 s de jour à découvert, deux fois en 13 s la nuit. Chaque saut part dans un
  MoveActorDelta à ForceMove avec deux LevelEvent 1018, au départ puis à l'arrivée, vers un point tiré dans un
  cube de 32 blocs, pas au centre d'un bloc (`mob_teleport.rs`). mc-rs : huit sauts en 20 s de jour. Non relevés :
  la colère quand le joueur le regarde, la téléportation sur coup (le coup du bot n'a pas porté).
- Sorcière et pillard : voir « Tirs des mobs ».

## Tirs des mobs

Relevés avec `ranged.json` (squelette et pillard à 8 blocs, sorcière à 6, la nuit, joueur en survie sous
Régénération 255) et `special.json`. Les projectiles des mobs passent par `projectile/`, le port de PMMP qui
sert aussi aux joueurs ; `mob_projectiles.rs` les lance (`ProjectileKind::Charge` pour les boules de feu, les
crânes et les balles, sans gravité ni traînée).

- Flèche du squelette et du pillard : départ un bloc devant le tireur, à 1,61 bloc au-dessus de ses pieds
  (`eye_height` moins 0,1), vitesse 1,6 bloc par tick (`power` du groupe `minecraft:mob_arrow` de `arrow.json`).
  Sons du tir : `disappeared` au type de la flèche, `undefined` sans type, puis `bow` (squelette) ou `shoot`
  (pillard) ; `reappeared` deux ticks plus tard. Sur un joueur : le coup, le retrait de la flèche, puis
  `bow.hit`. Le pillard retire 4 points en normal ; mc-rs aussi (formule de PMMP, `ceil(vitesse × 2)`).
- Arbalète du pillard (`mob_crossbow.rs`) : le chargement commence au tick de la prise de cible et dure
  25 ticks, drapeau USING_ITEM (bit 4) levé et métadonnée 22 à `127 × t / 25` (5, 10, 15…), sons
  `crossbow.loading.start`, `middle` et `end` aux ticks 4, 14 et 24. Au tick 25, la métadonnée 22 passe à 127,
  le drapeau CHARGED (bit 27) se lève et un MobEquipment montre l'arbalète avec `chargedItem` ; au tick
  suivant, USING_ITEM retombe et la métadonnée 22 revient à 0. Une seconde plus tard (`attack_interval`),
  un MobEquipment sans `chargedItem` et CHARGED baissé, puis la flèche au tick suivant, en même temps que le
  chargement suivant : un tir toutes les 2,3 s.
- Potion de la sorcière : une potion jetable toutes les 3 s, partie 1,15 bloc devant elle et 1,42 au-dessus de
  ses pieds, à 0,75 bloc par tick, avec les sons `disappeared` (type `splash_potion`), `undefined`, `throw`
  (sorcière), puis `reappeared`. Le choix suit le `minecraft:shooter` de `witch.json` : Lenteur si la cible
  est à 8 blocs ou plus, Poison si elle a 8 points de vie ou plus, Faiblesse une fois sur quatre à 3 blocs
  ou moins, sinon Dégâts instantanés (BDS : poison, dégâts, dégâts, lenteur, dégâts). La sorcière, à moins de
  4 blocs de l'impact, prend aussi l'effet de sa propre potion : la potion jetable touche maintenant les
  mobs comme les joueurs.
- Visée de la sorcière (`ai/witch.rs`, BDS 1.26.70.3, `mobs-restes/sorciere-angle-*`) : la potion suit la trajectoire
  balistique basse qui, à 0,75 bloc par tick, sans frottement et avec une gravité de 0,05, atteint un point 0,568 bloc
  sous son départ, à la distance horizontale entre le centre de la sorcière et celui du joueur : −8,4°, −1,5°, 7,4°,
  11,2° et 14,9° de 2,3 à 7,3 blocs, retrouvés à 0,2° près. À 1,3 bloc, BDS tire à −23,0° et 0,718 bloc par tick,
  mc-rs à −21,2° et 0,75. La sorcière ne prend un joueur pour cible qu'à moins de 10 blocs (`max_dist`), puis le suit
  jusqu'à 16. La potion de dégâts repousse le joueur touché de 0,4 à l'opposé de l'impact et de 0,4 vers le haut
  (`sorciere-recul`).

Le même scénario rejoué sur mc-rs donne les mêmes paquets, dans le même ordre, à un tick près. Écarts : voir
19-MOB-SYSTEM-ETAT-DES-LIEUX.

## Wither (`ai/wither.rs`, `mob_wither.rs`)

Relevé sur BDS 1.26.70.3 par la suite `wither-restes` (`scripts/dev/bds_capture/harnesses/90-wither-restes.json`),
dans l'arène de la suite `wither`, joueur en créatif à 35 blocs.

- Vie : 300 en facile, 450 en normal, 600 en difficile.
- Sans cible, le wither reste au sol et s'y promène (`random_stroll`) : à moins de 6 blocs de son point d'apparition
  en 70 s. mc-rs le faisait voler jusqu'à 17 blocs de haut ; il marche maintenant avec la gravité.
- Avec une cible (une vache à 8 ou à 16 blocs), il monte jusqu'à 5 blocs au-dessus d'elle et s'y tient, sans
  s'approcher à l'horizontale. La montée suit `WitherBoss.aiStep` de Java : vitesse verticale multipliée par 0,6
  à chaque tick, puis, sous la cible plus 5 (sous la cible seule une fois sous la moitié de sa vie), ramenée à 0 au
  moins et augmentée de 0,3 − 0,6 × v, avant la gravité et le frottement de l'air. Vitesse établie : 0,368 bloc
  par tick en montée (BDS : 1,10 bloc tous les 3 ticks), 0,114 en chute (BDS : 0,11). Plus haut point : 7,2 et
  7,9 blocs chez BDS, 6,7 et 6,6 chez mc-rs.
- Sans cible, une tête latérale tire un crâne bleu vers un point tiré au hasard à 10 blocs autour de lui (5 en
  hauteur) : intervalles de 242 à 254 ticks sur quatre relevés, à 0,6 bloc par tick, départ à 2,6 blocs au-dessus
  des pieds et à 1,3 bloc sur le côté, avec les sons du tir sur une cible. mc-rs compte 17 mises à jour de la tête
  de 10 à 19 ticks (246,5 ticks en moyenne).
- Un coup reçu fait casser, 20 ticks plus tard, les blocs de sa boîte agrandie d'un bloc de chaque côté : posé en
  (0,5 ; 200 ; 0,5) dans un cube de pierre, il casse les 4 × 4 × 6 blocs de x = −1 à 2, de y = 199 à 204 et de
  z = −1 à 2. Chaque bloc lâche son objet, sans regroupement (93 pierres, 93 objets), un seul son `break.block` à
  1,5 bloc au-dessus de ses pieds ; rien si `mobGriefing` est faux.
- Le coup d'un mort-vivant ne porte pas (`damage_sensor` de wither.json, `deals_damage: no` pour la famille
  `undead`) : BDS répond « commands.damage.failed » à un `/damage` dont l'auteur est un zombie, et casse quand même
  les blocs 20 ticks plus tard. Le wither qui passe dans son propre crâne n'est donc pas blessé. L'effet Wither se
  pose sur lui par `/effect` sans lui retirer de point (suite `wither`, harnais `insensible`).
- Ruées (harnais `wither-restes/ruees`, statistique `large_dashes` du banc : déplacements de 10 blocs ou plus à
  plus de 0,5 bloc par tick à l'horizontale, vitesses de chacun au journal). La première part 40 ticks après le
  crâne bleu, à 17,3 s de l'invocation chez BDS comme chez mc-rs ; sur 40 s, BDS en fait 5 ou 6 à 160 ticks
  d'écart (17,2 s, 25,2 s, 33,1 s, 42,2 s et 49,2 s), mc-rs 5 (17,1 s, 25,2 s, 33,1 s, 40,1 s et 47,1 s). Le wither
  garde sa hauteur pendant la ruée, et chaque tick le pousse de 0,173 bloc vers son point : 1,37, 2,42, 3,28, 3,92
  et 4,40 blocs par pas de 3 ticks chez BDS, avec le frottement de l'air (0,91). Le but finit quand le wither tient
  à moins de 0,45 bloc du centre du bloc visé sur x et z (moitié de sa largeur, test des nœuds de
  `PathNavigation.followThePath` de Java) : lancé à 1,5 bloc par tick, il passe souvent au-dessus de cette case,
  fait demi-tour et revient (`vol-loin` : 55 et 57 ticks du départ à la fin chez BDS). Écarts restants :
  19-MOB-SYSTEM-ETAT-DES-LIEUX.
- Les crânes suivent une horloge de 20 ticks (minuterie +0x50c) qui repart à chaque créneau, crâne tiré ou non :
  un créneau tombé pendant le délai, la ruée ou le repos est perdu, et le crâne suivant attend le prochain. D'où les
  80 ou 100 ticks entre le crâne bleu et le suivant (`wither/attaque`). Une cible prise au tick d'un créneau le
  manque aussi, BDS prenant ses cibles après ses crânes. Le crâne part sur la cible à toute distance : mc-rs tire
  jusqu'à 40 blocs, la portée où il garde sa cible.

Règle des ruées, lue dans BDS 1.26.52.3 pour Linux (projet Ghidra `bds-1.26.52.3-linux`, adresses de l'ELF) :

- `WitherBoss` (constructeur 0xbbb9840) : crânes de la tête centrale toutes les 20 ticks (+0x4d0), délai de ruée
  de 40 ticks (+0x4f0, doublé sous la moitié de la vie), distance de déclenchement de 30 blocs (+0x504).
- Mise à jour 0xbbbd900 : chaque quatrième crâne tiré sur la cible arme le délai de ruée (+0x4dc = +0x4f0) ; sous la
  moitié de la vie, une série sur deux l'annule au contraire et pose 60 ticks de repos (+0x4fc). Aucun crâne pendant le
  délai, la ruée ou le repos. Le délai écoulé, la donnée d'entité 52 (`WITHER_AERIAL_ATTACK`) choisit la ruée :
  à 1 (au-dessus de la moitié de la vie), le drapeau +0x4e0 autorise `wither_random_attack_pos_goal` ; à 0, ruée
  directe : direction de la cible normalisée en trois dimensions et notée, 20 ticks de préparation (tête baissée
  à 90°), puis 10 ticks où la vitesse horizontale vaut deux fois cette direction, en cassant les blocs et en
  blessant les entités de la boîte (fonction 0xbbbd200, non lue), puis 20 ticks de repos.
- Coup reçu (0xbbc0780) : si l'auteur est la cible et qu'il est à plus de 30 blocs, le délai passe à 1 : ruée au
  tick suivant.
- `WitherRandomAttackPosGoal` (vtable 0xeecb038) : `canUse` demande une cible et le drapeau +0x4e0, tire un point
  au hasard autour du wither (même tirage que `random_stroll`, 10 essais), et vise la cible décalée de 10 blocs
  (portée horizontale du but) dans la direction du wither vers ce point, à la hauteur du wither ; `start`
  multiplie l'attribut de vitesse par 15 et demande un chemin ; le but s'arrête au bout du chemin, divise la
  vitesse par 15, efface le drapeau et pose 20 ticks de repos.

Restent à lire avant de porter la ruée directe : la casse et les dégâts de 0xbbbd200. mc-rs garde ses crânes
pendant les 50 ticks qu'elle dure, sans bouger.

## Blaze, ghast et phantom (`ai/blaze.rs`, `ai/ghast.rs`, `ai/phantom.rs`, `ai/charged_shot.rs`)

Relevé sur BDS 1.26.70.3 par la suite `volants-restes` (`scripts/dev/bds_capture/harnesses/90-volants-restes.json`) :
plateforme de pierre en y = 199, de nuit, joueur sous Régénération et souvent sous Résistance et Résistance au feu.
Rapport : [`inventaire/banc-volants-restes.md`](inventaire/banc-volants-restes.md).

Le blaze et le ghast tirent par `ChargedShotExecutor`, une charge suivie d'une salve :

- Blaze : charge dès la prise de cible (drapeau CHARGED, sans son `warn` puisque `mob.warning` part dans le même tick),
  CHARGED baissé 79 ticks plus tard, trois tirs à 81, 87 et 93 ticks, puis `warn` et nouvelle charge 80 ticks après
  le dernier tir. La petite boule part à 1 bloc vers la cible, 0,5 au-dessus du milieu du blaze, à 1,3 bloc par
  tick avec une dispersion gaussienne de 0,075 × 10. Sons : `disappeared` aux pieds + 0,156 au type
  `small_fireball`, puis `undefined` et `shoot` au milieu du blaze ; `reappeared` deux ticks après le tir,
  `undefined` à l'impact.
- La petite boule blesse de 5 avec la cause projectile (3) et met le joueur en feu ; sous Résistance au feu, ni coup
  ni recul ni feu. Elle pose du feu là où elle touche le sol, sauf si `mobGriefing` est faux.
- Le blaze marche au sol sans cible (`random_stroll`). Avec une cible, il monte ou descend d'exactement 0,1 bloc par
  tick et tient sa hauteur sans tomber : ses yeux visent ceux de la cible moins un écart tiré toutes les 100 ticks
  entre −6,4 et 7,4 blocs (triangle de Java autour de 0,5). Joueur 6 blocs plus haut : sommet de 7,2 blocs chez BDS,
  7,7 chez mc-rs.
- Ghast : `warn` et CHARGED 19 ticks après la prise de cible, CHARGED baissé 19 ticks plus tard, tir 2 ticks après,
  `warn` suivant 60 ticks après le tir. La boule part 1,5 bloc sous le milieu du ghast, à 1 bloc vers la cible, à 1,6
  bloc par tick sans dispersion. Elle blesse de 6 sans recul, traverse la cible, explose un tick plus tard là où
  elle est arrivée (feu au sol une fois sur trois, `fireball.json`), et le ghast qui l'a tirée reste en vie.
- Le ghast erre en l'air (`float_wander`, avec ou sans cible), regarde sa cible et la perd au-delà de 28 blocs ;
  une charge commencée s'arrête alors sans tir. Sur 20 s, BDS a tiré de 1 à 4 boules selon le temps passé à
  portée, mc-rs 5 quand le ghast reste à portée.
- Phantom : prise de cible et piqué dans le même tick (`mob.warning` et `swoop`). Le piqué part dans le sens où il
  volait : il s'éloigne du joueur en descendant, freine à sa hauteur, fait demi-tour et le frappe en rase-mottes
  vers 5,8 s (5,4 à 5,95 s chez mc-rs), avec ActorEvent 4, un coup de 6 et le son `attack` à mi-hauteur de sa
  boîte. Il remonte ensuite tourner entre 20 et 40 blocs au-dessus du joueur et repique 44,4 s après le coup
  (`phantom-cadence`). Les paramètres de `phantom.json` sont ceux du phantom de Java : sa loi de vol (cap tourné
  de 4° par tick, vitesse qui monte vers 1,8 tant que le cap tient, 0,2 en virage, écart vertical retranché de la
  distance horizontale) retrouve la trajectoire relevée à un bloc près en moyenne, avec un rattrapage d'un quart
  de l'écart de vitesse par tick ajusté sur le relevé.

Plusieurs mesures du banc dépendent d'un tirage au hasard et ne se comparent pas sur un individu : angle des tirs et
hauteur moyenne du blaze, errance du ghast (écart horizontal de 5 à 27 blocs d'un relevé à l'autre), altitude du
cercle du phantom, délai de prise de cible (0 à 0,16 s chez BDS). Les harnais les gardent hors comparaison et le
disent dans leur description.

Restent :

- le corps à corps du blaze (`melee_mode`) : invoqué à 4 blocs, le blaze de BDS est venu frapper une fois par seconde
  sur un relevé et a tiré sur un autre ;
- le piqué qui s'arrête sur un coup reçu ou une collision horizontale, et le relèvement du point du cercle sous un
  plafond ;
- l'intervalle entre deux piqués, tenu fixe à 44,4 s sur un seul relevé ;
- la vitesse verticale du blaze resté en l'air quand il perd sa cible ;
- la protection contre le feu des mobs (`fire_immune`) face à une petite boule de feu.

## Dragon de l'Ender (`ai/dragon.rs`)

Relevé sur BDS 1.26.70.3 par la suite `dragon` (`scripts/dev/bds_capture/harnesses/90-dragon.json`), monde neuf en
normal, `doMobSpawning` à faux : le joueur arrive dans l'End par commande et suit le combat pendant 90 s, puis un cristal
est frappé dans l'Overworld. Rapport : [`inventaire/banc-dragon.md`](inventaire/banc-dragon.md). Le code de BDS Linux
1.26.66.1 (`EnderDragon::aiStep`, buts `dragon*`) reprend le dragon de Java 1.12 : vingt-quatre nœuds sur trois cercles
(rayons 60, 40 et 20) et leur table de voisins, chemins A\* entre nœuds, poussée de 0,06, virage borné à 50°, phases
d'attente, de mitraillage, d'approche, de pose, de balayage, de flammes, d'envol et de charge. mc-rs suit ce code, avec
les écarts que BDS montre :

- le dragon avance deux fois par tick. La physique commune le déplace de la vitesse du tick précédent puis la freine de
  0,91 à l'horizontale ; `aiStep` le déplace ensuite de la vitesse qu'il vient de calculer. Relevé : 0,06, 0,17 puis
  0,25 bloc aux premiers ticks, 0,86 bloc par tick en croisière ; le modèle donne 0,06, 0,169, 0,263 et 0,8635 ;
- l'anneau extérieur des nœuds n'est pris que s'il reste au moins un cristal sur les piliers. Avec `doMobSpawning` à
  faux, BDS ne pose aucun cristal sur les piliers d'un monde neuf, et aucun n'apparaît quand la règle revient
  (`dragon/cristaux`) : mc-rs les compte comme détruits ;
- le mitraillage et la charge ne partent que si le dragon voit le joueur. Posé, il le cherche à 20 blocs sans borne de
  hauteur et tourne vers lui avec un facteur 1 ; BDS n'a pas la phase `SittingAttacking` de Java ;
- BDS garde l'arène chargée : son dragon vole à près de 80 blocs du joueur sans s'arrêter. mc-rs garde les chunks de -8
  à 8 autour de (0, 0) tant qu'un joueur est dans l'End ; les nœuds ne sont figés qu'une fois leur chunk lu.

Ce que le client reçoit : AddActor avec le seul drapeau FIRE_IMMUNE (ni gravité, ni collision, ni NO_AI), son `spawn`
5,69 blocs devant le dragon et 1 bloc au-dessus de ses pieds, drapeaux SITTING (posé) et MOVING, cible en clé 6 de 13
à 34 ticks avant un tir et remise à 0 au tir, `mob.warning` un tick après la prise de cible. Battement d'ailes (`flap`)
quand la phase de l'animation repasse au-dessus de -0,3, grognement (`mad`) toutes les 200 à 400 ticks hors des phases
posées et au départ d'une charge. La boule de feu (`dragon_fireball.json` : puissance 1,3, incertitude 10) part 2,5
blocs au-dessus des pieds du dragon, un bloc devant lui vers le joueur ; sons `disappeared` 0,5 bloc au-dessus du
dragon, `undefined` et `shoot` 2 blocs au-dessus, `reappeared` un ou deux ticks après. Elle ne blesse pas au contact
et disparaît au premier bloc. Les blocs que traversent la tête, le cou et le corps cassent sans objet, avec la
particule `LevelEvent` 2009 (donnée 65), sauf si `mobGriefing` est faux. Sur 90 s, BDS s'est posé quatre fois, a tiré
quatre boules et chargé une fois ; ces nombres varient d'un relevé à l'autre et le harnais les compare avec une
tolérance. Sur 30 000 ticks simulés, mc-rs se pose 73 fois pour 52 mitraillages, la proportion de Java.

Un coup d'épée sur le dragon compte hors de la tête : dégâts / 4 + min(dégâts, 1), soit 3 points pour 8 (relevé de BDS
1.26.66.1, document 28).

Cristal frappé (`dragon/cristal-frappe`, cristal à 3 blocs du joueur) : BDS blesse le joueur comme un bloc qui
explose, cause 10 sans attaquant, message de mort `death.attack.explosion.by.bed`. Les dégâts suivent la formule de
Java sans arrondi, `(i² + i) / 2 × 7 × 2r + 1`, soit 56,125 points à 3 blocs. Sous Résistance IV, le joueur garde
8,775 points sur 20 chez BDS comme chez mc-rs (`dragon/cristal-resistance`). Avant son retrait, le cristal reçoit un
SetActorData avec le drapeau IGNITED et une mèche (clé 55) à 0.

Flammes du dragon posé (`dragon/flammes`, joueur à 12 blocs du portail) : quand le joueur est à moins de 20 blocs, BDS
attend 28 ticks après les flammes précédentes (25 dans Java), grogne (`mad`) 40 fois à un tick d'intervalle, puis
pose un nuage d'effet dix ticks après le dernier grognement : rayon 5, 200 ticks, couleur 14418159 en clé 8. Les
flammes durent 200 ticks ; après la quatrième, le dragon reprend son vol. mc-rs suit cette chronologie au tick près,
nuages à 267 ticks d'intervalle (phase `Attacking` de `ai/dragon.rs`). Le nuage est posé comme dans Java, à 2,5 blocs
devant la tête et sur le premier bloc plein au-dessous ; chez BDS il se trouve à 8,15 blocs devant les pieds du dragon,
contre 9 chez mc-rs (shortcut). La boule de feu laisse à l'impact la particule 2002 de la potion de dégâts, puis au tick
suivant un nuage de rayon 6 qui dure 2 400 ticks, avec le son `explode` de la boule (`dragon/vol`) ; le joueur qui s'y
trouve est blessé toutes les 20 ticks. Le fonctionnement commun des nuages est décrit dans « Nuages d'effet ».

Sons. BDS joue `mob.warning` et le grognement du dragon en vol (`mad`) au point d'attache de la tête : 5,6875
blocs vers la tête et 1 bloc au-dessus des pieds qu'avait le dragon avant son déplacement du tick. La valeur est
exacte sur le dragon posé de `dragon/flammes`, et chaque son de `dragon/vol` tombe au même écart de la position
précédente. Le point vient du système générique de points d'attache de BDS 1.26.52.3 (appelé avec l'emplacement 3
par le test de vue de `dragonstrafeplayer`), décalage tourné par le lacet du corps. Les grognements de l'attaque
posée et celui de la charge depuis la pose restent à mi-hauteur du corps (2 blocs au-dessus des pieds), sur les
deux serveurs. mc-rs suit cette règle (`ai::dragon::head_sound_position`). Le battement d'ailes (`flap`) est joué
près du corps, 1,4 à 2,6 blocs au-dessus des pieds chez BDS et 2 blocs chez mc-rs.

Mouvement envoyé. BDS envoie le dragon à chaque tick où il bouge, à toute distance du joueur, avec un champ
`Ticks` à 0 (1451 de ses 1478 `MoveActorDelta` dans `dragon/vol`) ; les autres mobs suivent l'intervalle qui grandit
avec la distance (`mob_network.rs`). mc-rs appliquait cet intervalle au dragon, souvent loin du joueur, et ne
l'envoyait que tous les deux à cinq ticks ; il l'envoie maintenant à chaque tick, comme BDS. La hauteur du dragon
posé ne diffère pas : il se pose dès qu'il passe à moins d'un bloc du podium, entre 64,03 et 64,36 chez BDS et entre
64,18 et 64,36 chez mc-rs selon la trajectoire (`dragon/vol`, `dragon/flammes`).

Restent :

- le battement d'ailes, dont la hauteur chez BDS varie avec la pose du vol ;
- le tangage, gardé à 0 (BDS l'abaisse par moments jusqu'à -50°), la poussée des ailes et la tête comme point de
  départ de la ligne de vue, dont la position chez BDS n'est pas relevée ;
- la partie du corps touchée par un coup (tête, ou flèche) ;
- les dégâts de l'explosion d'un cristal aux mobs, dragon compris ;
- deux écarts communs à toutes les explosions : BDS envoie les blocs cassés dans un UpdateSubChunkBlocks et mc-rs
  dans des UpdateBlock, et la particule `LevelEventGeneric` 2026 de BDS ne liste qu'une partie des blocs.

## Nuages d'effet (`projectile/cloud.rs`)

Relevés sur BDS 1.26.70.3 par la suite `nuages` (potion persistante lancée aux pieds du joueur,
[`inventaire/banc-nuages.md`](inventaire/banc-nuages.md)) et par `dragon/vol` et `dragon/flammes` pour le dragon.

Le nuage d'une potion persistante ou d'une boule de feu du dragon apparaît un tick après l'impact, au centre du bloc
touché. La particule `LevelEvent` 2002, à la couleur de la potion, part au tick de l'impact. Au tick suivant viennent
le retrait du projectile, l'AddActor du nuage, le son de la source (`land` pour la potion, `explode` pour la boule de
feu) et un SetActorData qui reprend les clés de l'AddActor sauf 38, 53, 54, 56, 74 et 139. La potion persistante ne
lâche pas les éclats de fiole (2009) de la potion jetable. L'AddActor porte les clés d'un objet au sol, avec les
drapeaux HAS_GRAVITY et FIRE_IMMUNE et une boîte de 0,6 sur 1,8, puis la couleur (8), la potion (36), le rayon (61), la
particule (63 : 35 pour la potion, 49 pour le dragon), la durée (95 : 600 et 2 400 ticks) et les clés 97 à 99.

Le nuage agit tous les 5 ticks à partir du cinquième, et plus une fois sa durée passée. Il touche une entité dont la
boîte croise la sienne, haute de 1,8 bloc et centrée sur lui, et dont la position est à portée, distance mesurée dans
les trois dimensions : les yeux du joueur, les pieds d'un mob. La portée est le rayon envoyé en clé 61, augmenté depuis
l'apparition de la croissance de la clé 97 (0,000833 par tick pour la potion). Un joueur dont les yeux sont 1,12 bloc
au-dessus d'un nuage de rayon 1 est touché de nouveau au tick 145, quand la portée atteint 1,12 ; un cochon sous le
nuage est touché tant que ses pieds sont à portée, un autre 2,7 blocs plus bas et à côté ne l'est pas
(`nuages/persistant-degats` et `persistant-degats-cochon`). Une entité touchée attend ensuite le délai de sa source
avant d'être touchée de nouveau : 40 ticks pour la potion, 20 pour le dragon. Un effet instantané de potion persistante
ne l'attend pas : le nuage de dégâts touche à chaque passage (5, 10, 15, 20), le coup ne blessant que hors de
l'invulnérabilité de 10 ticks, et chaque blessure pousse la victime de 0,4 droit vers le haut (SetActorMotion), joueur
comme mob. Le souffle du dragon, de dégâts lui aussi, garde ses 20 ticks (`dragon/vol`). Chaque usage retire 0,5 au
rayon du nuage de potion, envoyé seul en clé 61, de 3 à 0,5 en cinq usages ; il n'agit plus quand le rayon passerait
sous 0,5. Les effets durent le quart de ceux de la potion (régénération : 225 ticks), un effet instantané agit à
demi-puissance. Le nuage disparaît deux ticks après la fin de sa durée, soit 602 ticks pour la potion. Le dragon n'est
pas touché par ses propres nuages (`affect_owner` faux).

La potion lancée part relevée de 20° × cos(regard) : 20° pour un regard à l'horizontale, 10° à 60° sous l'horizon,
aucun tout droit vers le bas ou vers le haut (BDS 1.26.70.3, vitesse de l'AddActor relevée de −90° à 90°,
`objets/projectile-splash_potion-vers-le-bas` et `projectile-lingering_potion-a-la-verticale`). Il en va de même de la
potion jetable et de la fiole d'expérience.

Restent :

- les bornes de la boîte qui choisit les entités, connues seulement par ces cas : bas entre 0,6 et 1,6 bloc sous le
  nuage, haut à plus de 0,5 au-dessus ;
- pourquoi le souffle du dragon garde son délai pour un effet instantané, alors que la potion persistante ne le garde
  pas ; sous Résistance 255, BDS n'envoie que trois coups du souffle puis plus rien (`dragon/vol`), non comparé ;
- les attributs du joueur blessé (`nuages/persistant-degats`, écart connu) : au premier coup, BDS envoie ses
  14 attributs avec la vie, mc-rs la vie seule ; à la régénération naturelle qui suit, BDS envoie la vie seule puis la
  vie, l'épuisement et la saturation, mc-rs un seul paquet.

## Fuite, nourriture et reproduction

Fuite (`panic.json` : vache, cochon, poule et mouton frappés une fois au poing) : après le recul, l'animal
reste immobile puis part 1,2 à 1,3 s après le coup vers un point tiré au hasard, dans n'importe quelle
direction, et s'arrête en y arrivant ; une seule course de 2,2 à 4,9 blocs, puis l'errance reprend. La
vitesse est celle de son `panic` (vache 0,21 bloc par tick, poule 0,30). mc-rs fuyait le joueur tant que
l'animal était blessé ; `PanicExecutor` attend 25 ticks et court vers un point à moins de 5 blocs, et le
même scénario rejoué sur mc-rs donne des départs à 1,3 s et des courses de 4,6 à 5,5 blocs.

Nourriture tenue (`breed.json`) : le drapeau TEMPTED (bit 6) est levé tant qu'un joueur proche tient la
nourriture, dès l'AddActor chez BDS, au premier tick chez mc-rs, et baissé quand le joueur s'éloigne de
30 blocs. La vache marche vers le joueur à 0,21 bloc par tick et cesse de marcher quand l'écart entre sa
boîte et celle du joueur passe sous `stop_distance` (1,5 par défaut), puis glisse : elle s'arrête à 1,82
bloc du joueur, de centre à centre, sur les deux serveurs.

Reproduction (`breed.json`, `breed2.json` : deux vaches, puis deux moutons placés hors de l'axe) :

- le repas donne l'ActorEvent 57 (donnée : identifiant réseau du blé décalé de 16 bits), le drapeau
  INLOVE (bit 7) et des cœurs (ActorEvent 21) toutes les 0,8 s ; c'était déjà le cas dans mc-rs ;
- les deux parents marchent l'un vers l'autre jusqu'au contact ; le petit naît 2,95 à 3,00 s après le repas
  du second parent, si les parents sont alors à moins de 3 blocs : le `loveTime` de 60 ticks de Java.
  mc-rs le faisait naître dès que les parents passaient sous 3 blocs ; il attend maintenant 60 ticks (2,96
  et 3,00 s rejoués sur mc-rs) ;
- le petit apparaît au centre du bloc d'un des deux parents, hauteur comprise (pieds à y + 0,5), avec le
  drapeau BABY, suivi de 1 à 7 points d'expérience en orbes sur ce même parent et du son « born ». mc-rs
  le plaçait au milieu des parents.

Écart qui reste : le son « born » de BDS n'est pas à la position du petit (0,4 bloc à côté, 0,55 plus
haut) ; mc-rs l'envoie à la position du petit.
