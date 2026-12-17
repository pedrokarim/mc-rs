# Dimensions : écarts restants avec BDS

Ce qui manque pour que le Nether et l'End se comportent comme dans BDS 1.26.66.1, du plus visible au moins
visible. Chaque point dit ce qui a été mesuré et ce qui ne l'a pas été. Génération :
[`27-DIMENSIONS-GENERATION-SPEC.md`](27-DIMENSIONS-GENERATION-SPEC.md) ; architecture et séquences réseau :
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md).

## Génération du Nether

Mesure : trois zones de 100 chunks, graine 4817747595384169343, comparées bloc à bloc avec un monde de BDS
jamais tické (`scripts/dev/dimension_blocks.py`, méthode dans le document 27) : l'origine (enfer, forêt
carmin), une zone de forêt biscornue et de deltas de basalte, une zone de vallée des âmes et de deltas.
Chez BDS, le joueur est resté 35 s au centre de chaque zone ; mc-rs joue de même 700 ticks de jeu des blocs
avant la lecture (`MCRS_DUMP_TICKS=700`, test ignoré `chunk_cache::tests::dump_dimension_chunks`).

| Partie | Source | Identique à BDS |
|---|---|---|
| Relief (netherrack, lave, air) | `nether_terrain.rs`, `nether_caves.rs`, `nether_decorate.rs` | 99,91 %, 99,69 %, 99,94 % des classes |
| Bedrock du plancher et du plafond | `nether_terrain.rs` | 100 % |
| Biomes | `nether_biomes.rs` | 100 % des colonnes |
| Surfaces | `nether_surface.rs` | nylium carmin 96,4 %, biscornu 100 %, sol des âmes 100 % |
| Tous les blocs | | 99,81 %, 99,66 %, 99,93 % (88,49 % avant les grottes et la décoration) |

- [x] Décoration de `NetherGenerator` (sources de lave, feu, glowstone, champignons, filons, débris) et
  passe des biomes des forêts carmin et biscornue, des deltas de basalte (deltas, colonnes) et de la vallée
  des âmes (filons de sable des âmes, piliers de basalte, racines, fossiles) : portées du binaire
  (document 27). La passe prend le biome du centre du chunk source, pas celui de son coin : racines carmin de
  85 à 94 %, tiges de 89 à 93,5 %.
- [x] Grottes du Nether (`NetherCaveFeature`) : portées du binaire.
- [x] Cascades des sources de lave : après chaque essai de `HellSpringFeature`, BDS programme une mise à jour de
  lave sans délai (`0xc9d2c20`), jouée quand le chunk tourne. Dans le monde de BDS, toutes les sources ouvertes des
  chunks qui ont tourné ont coulé, et la clé `PendingTicks` d'un chunk voisin qui n'a pas tourné garde les mises à
  jour des coulées arrivées à son bord. mc-rs garde ces sources avec le chunk (`ChunkColumn::liquid_ticks`, clé
  0x91 de la LevelDB tant qu'elles attendent) et les programme quand les huit chunks voisins sont chargés.
  Lave contre air : de 1 080, 550 et 1 195 blocs de lave de BDS à l'air chez mc-rs à 125, 220 et 534 ; la
  lave de la zone de l'origine passe de 98,0 à 99,7 %. Restent des coulées moins avancées que chez BDS au bout de
  700 ticks (une nappe de la forêt biscornue n'atteint le déclin 7 de BDS qu'après 2 000 ticks, cause non
  trouvée) et des coulées détournées par des blocs de décoration qui diffèrent.
- [ ] Ordre de décoration des chunks : BDS décore chaque chunk quand ses voisins sont chargés, dans l'ordre
  où le joueur les charge. Là où les features de deux chunks se recouvrent (chapeaux de champignons, lianes),
  l'ordre change les blocs et la suite des tirages ; mc-rs décore toujours les 3 × 3 sources dans le même
  ordre. D'où les 65 % des blocs de verrues et les 68 % des lianes pleureuses, sans remède exact possible.
- [ ] Deltas de basalte : basalte 96,5 %, magma 97,5 % dans la zone de la vallée des âmes. La recherche du
  sol des colonnes et des deltas lit deux drapeaux de BDS (octet 5 du `Material` du bloc, octet 0x71 du
  `Block` du dessous) que mc-rs lit comme « bloc solide » ; l'essai « ni solide ni lave » donne 84,8 %.
  Le sens exact de ces deux octets reste à établir dans le binaire.
- [x] Vallée des âmes, piliers de basalte (`basalt_pillar_feature`, 0x49864b0) : lus dans le binaire, posés
  par la passe des biomes. L'algorithme de BDS n'est pas celui de Java (chances tirées une fois par côté, pas
  de tirage pour les quatre blocs du pied, disque qui descend autrement). Le nombre d'essais `Math.Random(10,
  20)` est évalué par Molang avec le générateur du chunk que reçoit la passe (`ScatterParams::initMolangParams`,
  lambda qui appelle son `nextFloat`), puis arrondi par `roundf`. Ce tirage décale d'un cran les débris antiques
  posés après la passe : ceux de la zone passent de 58,5 à 87,1 %. Dans les chunks de vallée des âmes, mc-rs
  pose 2 128 des 2 133 blocs de basalte de BDS, et 1 de trop (1 383 avec dix essais fixes, avant que les
  structures passent avant la décoration).
- [x] Vallée des âmes, fossiles (`NetherFossilFeature::place`, 0x49bd240) : rotation, gabarit parmi les 14 de
  `nether_fossils`, descente jusqu'au premier niveau où les quatre coins de l'emprise ont de l'air en haut et
  un appui en bas, refus sur la lave (document 27). La règle prend les valeurs du pack `vanilla_1.21.90` (une
  chance sur deux, `y` de 32 à 124) et non celles de `definitions/` (deux sur six, 0 à 123) : les six fossiles
  de la zone, 61 blocs d'os, sont posés aux mêmes places que chez BDS.
- [ ] Vallée des âmes, ghast desséché : la feature peut en poser un sur le sol des âmes de l'emprise (tirage
  contre 0,5 derrière des drapeaux de fonctionnalité) ; aucun des six fossiles de BDS n'en a, mc-rs n'en pose
  pas.
- [x] Vestiges de bastion : posés par l'agent `structures` ; briques de blackstone polie à 100 % dans la zone de la
  vallée des âmes.
- [x] Forteresses : pièces de BDS (`NetherBridgePieces` de Java 1.12), placement, création, pose, coffres et
  générateurs de blazes, `/locate`. 99,23 % des cases de forteresse identiques à BDS (document 27).
- [ ] Forteresses, raccords des barrières au bord d'un chunk : le terrain au-delà du bord compte pour de l'air.
- [ ] Forteresses, matériau « plante » de `fillColumnDown` : approché par « non solide, ni air, ni liquide, ni
  feu ».
- [ ] Portails en ruine : laissés à l'agent `structures`.

## Génération de l'End

Île centrale et piliers à 100 %, îles extérieures à 99,99 % (chorus à 92,9 % et 93,5 %).

- [ ] Plantes de chorus : 7 % des tiges et 6,5 % des fleurs diffèrent ; cause non trouvée.
- [x] Cités de l'End et navires : pièces, placement, `/locate`, coffres, cadre et élytre, block entities des
  gabarits. Toutes les cases de cinq cités de BDS identiques (document 27).
- [ ] Cités de l'End, shulkers des blocs `Sentry` : non créés.

## Combat du dragon

Vérifié par un bot contre mc-rs : arrivée, dix cristaux, dragon, mort du dragon (portail de sortie rallumé,
œuf, portail de l'End en (-29, 75, 91), 62 blocs changés), générique, retour. Formes et positions des blocs
comparées à la base de BDS après le même combat ; état sauvegardé dans `dragon_fight.json`. Soin du dragon
par les cristaux : test unitaire seulement. Explosion d'un cristal frappé : mesurée contre BDS 1.26.70.3 par
`dragon/cristal-frappe` et `dragon/cristal-resistance` (dégâts de bloc qui explose, IGNITED et mèche à 0 avant le
retrait du cristal), voir 18-MOB-AI, « Dragon de l'Ender ».

- [x] Phases de vol du dragon : vol, nœuds, pose, charge et tirs mesurés contre BDS 1.26.70.3 par la suite `dragon`
  (`ai/dragon.rs`, 18-MOB-AI, « Dragon de l'Ender »), avec les nuages de la boule de feu et des flammes du dragon posé.
- [x] Dégâts des cristaux au dragon : le cristal qui le soigne (le plus proche à moins de 32 blocs sur chaque
  axe) lui retire 10 points quand il est détruit, les autres rien. Relevé sur BDS 1.26.66.1 par un bot qui
  blesse le dragon puis détruit les cristaux : de 200 à 190 points pour le plus proche (9,6 blocs), aucun dégât pour
  un cristal plus lointain, soin de 2 points par seconde. Test `nearest_crystal_is_the_healing_one`.
  Restent les dégâts de l'explosion elle-même aux mobs (le dragon perd 1,25 point à 12 blocs chez BDS,
  rien chez mc-rs) et la recherche du cristal, à chaque tick chez mc-rs, une fois sur dix au hasard chez
  Java. Un cristal posé par le combat d'un monde neuf ne se casse pas chez BDS tant que le monde n'a pas
  été rechargé : non reproduit.
  Le même scénario contre mc-rs ne prouvait pas la règle : le dragon de mc-rs tournait vers y = 139 au-dessus
  de (0, 0) sans approcher aucun cristal, et perdait 8 points par coup d'épée en diamant contre 3 chez BDS
  (8 / 4 + 1, coup sur une aile, règle des parties du dragon de Java). Depuis le 17 décembre, il suit les chemins
  de BDS (suite `dragon`) et perd 3 points pour ce coup, compté hors de la tête ; le scénario n'a pas été rejoué.
- [x] Réapparition du dragon (quatre cristaux posés sur le portail), relevée sur BDS 1.26.66.1 par un bot qui
  tue le dragon et pose un cristal sur chaque bord du portail de sortie, puis rejouée contre mc-rs par le même
  scénario. Pose d'un cristal (`EndCrystalItem` de Java) : sur obsidienne ou bedrock, bloc au-dessus vide, aucune
  entité dans la place, sans socle, feu allumé sur sa case au tick suivant dans l'End. Au quatrième cristal, le
  portail s'éteint (l'œuf reste), les cristaux visent (0, 128, 0), puis chaque pilier est visé et refait dans
  l'ordre de leurs positions (explosion de puissance 5 au sommet, le cristal restant saute, nouveau cristal
  indestructible qui vise (0, 128, 0)), un toutes les 2 s ; le dragon apparaît 603 ticks après la pose,
  30,16 s chez BDS comme chez mc-rs, quand les quatre cristaux explosent. 33 grognements (`mad`) aux mêmes
  ticks. Tests `respawn_needs_the_four_crystals`, `respawn_timeline_matches_bds`,
  `destroying_a_respawn_crystal_aborts`. Le relevé a aussi montré que la bedrock du sommet des piliers porte
  `infiniburn_bit` chez BDS (hachage réseau des blocs) : corrigé dans la génération.
  Relevés ensuite sur BDS et repris : un cristal posé cassé pendant la réapparition l'arrête, le portail se
  rallume tout de suite (avant l'explosion du cristal), le pilier refait perd son rayon et les autres cristaux
  posés à portée sautent au tick suivant (test `destroying_a_respawn_crystal_aborts`,
  `crystal_explosion_chains_nearby_crystals`) ; le grognement porte l'identifiant du dernier dragon
  (`DragonUUID`, sauvegardé avec le combat) ; chaque explosion envoie après sa particule le `LevelEventGeneric`
  2026 des blocs détruits (centre, rayon, blocs ; harnais `evenements/explosion-de-tnt`) ; les cristaux posés
  sont sauvegardés et remis au redémarrage (harnais `evenements/cristal-pose-sauvegarde`). Le feu posé par un
  cristal ne s'éteint plus : toute bedrock de l'End entretient le feu (un feu sur la bedrock du portail brûle
  encore après 60 s à `randomTickSpeed` 300 chez BDS) ; l'âge du feu ne part déjà plus au client. Restent :
  les blocs de la particule 2026 dans l'ordre de mc-rs (tirages différents de ceux de BDS) et les objets au sol,
  qui ne bloquent pas la pose d'un cristal.
- [ ] Œuf du dragon : il ne se téléporte pas au clic (`dragon_egg.rs` reste dormant).

## Portails

- [x] Portail du Nether : la liste `PortalRecords` de BDS (`world/portal_records.rs`) retrouve le portail
  d'arrivée à moins de 128 blocs sur chaque axe et y pose le joueur, dans la colonne la plus proche de la
  cible. Vérifié par un bot contre mc-rs (aller dans un nouveau portail, retour dans le portail de départ).
- [ ] Emplacement d'un portail neuf : mc-rs suit dragonfly `CreateNetherPortal` (`world/nether_portal_build.rs`),
  repris de `Teleporter::makePortal` de Java 1.12. Dans un carré de 33 blocs autour du point visé, la place
  la plus proche (hauteur comprise) où tient un cadre de 4 × 5 avec 3 rangs de sol plein, sinon une place
  étroite, sinon une plateforme d'obsidienne en l'air ; direction de départ tirée au hasard. Cohérent avec les
  portails de BDS posés à 14 et 16 blocs de la cible, mais pas relevé : BDS et mc-rs n'ont pas le même Nether,
  et la direction de départ dépend du générateur aléatoire de BDS. Comme BDS, mc-rs envoie pour un portail
  neuf le ChangeDimension au bloc visé (x et z arrondis vers le bas, hauteur des yeux du joueur prise comme celle
  des pieds : (147, 121,62, 3) depuis (1176,5, 121,62, 24,5)). Les autres joueurs qui voient les chunks du
  portail ne reçoivent pas ses blocs.
- [x] Chargement du portail neuf. Après `ChangeDimension`, les workers lisent ou génèrent les chunks du
  carré de recherche et de sa marge de deux blocs. Le joueur reçoit les chunks pendant l'attente, puis
  `MovePlayer` en mode « reset » et `PlayerAction` 14 après la pose. BDS 1.26.66.1 a envoyé ces deux
  derniers paquets entre 1,15 et 1,76 s après `ChangeDimension` sur trois passages du harnais, sans `PlayStatus`.
  Le passage à (1176,5, 121,62, 24,5) avait donné 3,3 s. Chez mc-rs, la pose attend que la zone soit
  prête. Le test `portal_site_workers_preserve_position_and_frame_across_chunks` compare le site et
  chaque bloc du cadre avec la construction directe. Les mesures de la boucle et le résultat du
  harnais `retour` sont dans le [rapport de parité](38-PARITE-BDS.md#résultats).
- [x] Portail de l'End : arrivée en (100, 50, 0), plateforme d'obsidienne 5 × 5 en y = 49, air sur trois
  blocs au-dessus, comme BDS.
- [x] Sortie de l'End : générique (ShowCredits) la première fois seulement, puis retour au point de
  réapparition, avec la suite de paquets de BDS (Respawn, ChangeDimension avec `respawn`, Respawn,
  MovePlayer, PlayerAction 14).
- [x] Portails de l'End du combat : sortie, portail de retour et vérification au rechargement reproduits
  d'après BDS (document 27, « Sortie des portails de l'End »), identiques sur quatre graines (test
  `gateways_pair_and_check_like_bds`). Vérifié par un bot contre mc-rs : premier passage, retour, second
  passage, aux positions et avec les paquets de BDS. Restent le délai de 20 ticks entre deux passages, le compteur `Age`
  (toujours 0) et la correction des anciennes sorties (drapeau 0xf0 de 0x5225540). Les chunks de la cible
  sont générés dans la boucle principale, et un portail naturel est appairé au premier passage d'un joueur,
  pas au premier tick de son block entity.
- [ ] Portail de l'End des forts : le remplissage du cadre par les yeux de l'ender et le voyage marchent,
  mais les forts n'ont pas encore leur salle du portail (pièces du fort, agent `structures`).
- [x] Œil de l'ender lancé en l'air (`projectile/eye_of_ender.rs`) : vol, orientation, fin (objet quatre
  fois sur cinq, sinon particules 2003 et son 1041) et paquets lus dans BDS 1.26.52.3 (`EnderEyeItem::use`,
  `EyeOfEnder::signalTo`, tick de l'œil). Les 79 MoveActorDelta d'un lancer relevé sur BDS 1.26.66.1 sont
  retrouvés à moins de 1e-3 bloc (test `flight_matches_bds`), et un bot reçoit de mc-rs les mêmes paquets
  que de BDS (AddActor, deltas, `Ticks` à 0 sous 11 blocs environ, son `throw` au point de lâcher, objet
  rendu au même endroit). Restent la hauteur visée à moins de 12 blocs du fort (32, relevée sur un seul
  fort ; BDS vise la pièce de départ, que mc-rs ne génère pas), la poussée de l'œil par le joueur qu'il
  traverse, les 58 métadonnées de l'AddActor que mc-rs n'envoie pas, et l'arrondi des angles (BDS tronque
  vers zéro, `angle_byte` arrondit : un cran d'écart sur certains deltas).
- [x] Changement de dimension : la suite de BDS est reproduite (ChangeDimension à la position des pieds,
  chunks, MovePlayer « reset », PlayerAction 14, ni StopSound ni PlayStatus). Suite `dimensions` du banc
  (`harnesses/12-dimensions.json`), identique chez BDS et mc-rs : `Event` `PortalBuilt` à l'allumage d'un
  portail, `Event` `PortalUsed` (départ, arrivée) avant le ChangeDimension d'un portail, compte des joueurs
  endormis (`LevelEventGeneric` 9801) après chaque ChangeDimension, à la connexion et à chaque mort,
  `LoadingScreenID` numéroté par joueur (aucun pour une réapparition). Restent : BDS envoie le MovePlayer
  environ 300 ms après ChangeDimension, quand les chunks autour du joueur sont prêts, mc-rs tout de suite
  après le premier lot de chunks ; le compte des joueurs endormis n'a été relevé qu'avec un seul joueur
  (1, 1, 0 : BDS compte dans `overworldPlayerCount` le joueur qui est dans le Nether), mc-rs compte tous les
  joueurs comme Allay et ne l'envoie pas quand un joueur se couche.
- [x] Statistiques des commandes et de la mort (`Event` `SlashCommand` et `PlayerDied`, format confirmé par le
  schéma Mojang 1.26.66 et gophertunnel) : suite `evenements` du banc (`harnesses/13-evenements.json`),
  identique chez BDS et mc-rs. `SlashCommand` juste avant le CommandOutput : nom canonique (`teleport` pour
  `/tp`), réussites, clés des erreurs jointes par « ; » ; rien pour une commande inconnue ou mal écrite.
  `PlayerDied` juste avant le DeathInfo : `ActorType` de l'instigateur (table `data/actor_types.json`, tirée du
  schéma par `scripts/dev/build_actor_types.py`), variante (-1 sans instigateur, 0 pour un zombie), cause.
  Restent la variante d'un mob à variantes et une mort pendant un raid, non relevées.
- [x] Mort et réapparition d'une dimension à l'autre : harnais `dimensions/mort-dans-le-nether`, identique chez
  BDS et mc-rs. Au clic sur « Réapparaître » (Respawn « prêt côté client »), BDS fait passer le joueur dans
  l'Overworld avant les deux Respawn : ChangeDimension au bloc des pieds du point de réapparition, sans
  drapeau `respawn` ni écran de chargement, compte des joueurs endormis, chunks autour de la position de la
  mort, PlayerAction 14, sans MovePlayer. Le bot du banc répond à ce ChangeDimension comme à un autre (écran de
  chargement, PlayerAction 14) et BDS le déconnecte (49, `UnexpectedPacket`) : le harnais est le dernier de
  la suite. Mort dans l'End : non relevée, même chemin chez mc-rs.
- [x] Météo au changement de dimension : harnais `dimensions/pluie-puis-nether`. BDS n'envoie aucun
  LevelEvent de météo au passage dans le Nether ni au retour dans l'Overworld où il pleut, mc-rs non plus.

## Monde dans chaque dimension

Les mobs, les objets au sol, les orbes, les projectiles, les sons et les explosions vivent dans leur
dimension et ne sont montrés qu'aux joueurs de celle-ci.

- [x] `/summon tnt`, `/summon ender_crystal` et `/summon xp_orb` : ils ne faisaient rien (ni entité ni
  explosion). Relevés sur BDS 1.26.66.1 et rejoués (harnais `evenements/summon-tnt`, `summon-orbe`,
  `summon-cristal`). TNT : AddActor avec gravité et collision, mèche 55 à -1, puis le même tick un
  SetActorData qui l'allume (drapeau 10, mèche 79) et un SetActorData par tick jusqu'à 0 ; l'explosion part au
  80e tick, à 0,06125 au-dessus des pieds (0,98 × 0,0625), particule 2025, `LevelEventGeneric` 2026,
  RemoveActor, puis le son. La TNT allumée par un bloc suit la même suite. Cristal : au centre du bloc donné,
  sans socle ni rayon. Orbe : valeur 1, gravité et collision. Les coordonnées entières de `/summon` sont
  centrées sur le bloc (4 donne 4,5), comme chez BDS.
- [x] `/summon` des autres entités non vivantes, relevé paquet par paquet sur BDS 1.26.66.1 (suite `invocations`,
  `scripts/dev/bds_capture/harnesses/44-invocations.json`) :
  - projectiles (flèche, boule de neige, œuf, fiole d'expérience, potion jetable, charge de vent) :
    AddActor invisible avec gravité et collision, son `disappeared` (0,9 au-dessus des pieds pour la flèche et la
    charge, 0,125 sinon) et SetActorData complet ; au premier tick les drapeaux sans INVISIBLE, au deuxième le son
    `reappeared` au centre de la boîte et le drapeau « en mouvement » (34). Ils tombent puis touchent comme un
    projectile lancé (`Projectile::summoned`). La charge de vent invoquée ne bouge pas ;
  - fusée : vitesse de départ 0,02, clés 16 (compound vide), 17 (direction 0, 1, 0) et 18 (-1), son `launch` au
    premier tick, ActorEvent 25 et SetActorData de la clé 16 au 28e, RemoveActor au 29e ;
  - éclair (`lightning.rs`) : AddActor sans drapeaux, boîte 0,6 × 1,8, drapeau ONFIRE seulement dans l'air au ras
    d'un bloc plein. Au même tick, 5 points (cause 24, réduits par l'armure) et 8 s de feu à chaque être vivant de
    la boîte (3 blocs autour, de 3 sous l'éclair à 9 au-dessus) ; au tick suivant, feu autour de l'impact, objets
    au sol détruits, wagonnet à TNT détruit sans exploser, sons `thunder` et `explode`, creeper chargé, cochon en
    cochon zombie et villageois en sorcière 15 ticks plus tard (hors difficulté paisible), meuh-champignon qui
    change de couleur avec le son `convert_mooshroom`, tortue tuée (coup × 2 000). RemoveActor après 10 à 34 ticks.
    Le feu dure 160 ticks : 7 coups (cause 7), aux ticks 20 à 140, aucun au tick où il s'éteint (harnais
    `invocations/eclair-feu-golem`, deux golems de fer) ;
  - wagonnets à TNT, à entonnoir et à bloc de commande : des `MobKind` (véhicules), avec leur conteneur (11 et 5,
    16 et 1, clé 70 du bloc de commande) et l'objet rendu par `/kill` (le wagonnet à bloc de commande rend un
    wagonnet). Wagonnet à TNT (`tnt_minecart.rs`) : chute de 4 blocs ou plus, explosion de rayon 3 à l'arrivée ;
    feu (`/damage … fire`) ou lave, ActorEvent 31, son `ignite` (LevelEvent 1005), drapeau IGNITED et mèche de 80
    ticks (clé 55 de 79 à 0) ; rail d'activation alimenté, même mèche en silence ; explosion voisine, mèche courte.
    Une explosion dans un liquide ne casse aucun bloc (PMMP `Explosion::explodeA`), y compris pour la TNT.
  - wagonnet à entonnoir (`hopper_minecart.rs`) : il aspire dans ses 5 cases un objet au sol par tick, sans
    attendre son délai de ramassage, et le RemoveActor part seul (harnais `invocations/wagonnet-a-entonnoir-ramasse`).
    Portée relevée vers le haut entre 2,19 et 2,6 blocs au-dessus de ses pieds (`-hauteur`, objets lâchés dans un
    puits de verre) : mc-rs la prend de 0,35 à 2,35. Un objet à 1,8 bloc sur le côté reste au sol (`-portee`).
    Inactif sur un rail d'activation alimenté. Son contenu tombe à sa destruction et se sauvegarde (`ChestItems`).
    Les harnais lâchent l'objet dans un puits de verre : chez BDS, l'objet d'un `/setblock … destroy` part avec un
    élan tiré au hasard (jusqu'à 0,1 bloc par tick sur les côtés), absent chez mc-rs (drops des blocs, hors de ce suivi).

  Restent, chacun noté `shortcut:` dans le code : la loi de la durée de vie de l'éclair (23 durées de BDS, de 10
  à 34 ticks, un groupe de 10 à 13 puis de 20 à 34 ; ni la loi de Java ni celle de mc-rs, trois groupes autour de
  10, 20 et 30, ne s'y ajustent), la règle `doFireTick` et la difficulté pour son feu, l'effet de l'éclair sur
  les autres wagonnets et les bateaux, la mèche d'un wagonnet amorcé par une explosion (un seul relevé), le
  ramassage d'une flèche invoquée, la fenêtre du wagonnet à entonnoir (il ne s'ouvre pas, ne verse rien et ne
  prend rien dans un conteneur), le bas et la largeur de sa portée, et la commande du wagonnet à bloc de commande.
  L'AddActor de l'éclair n'a que quatre clés là où BDS envoie la soixantaine de clés communes. Côté vivant, 14
  types sans `MobKind` (axolotl, grenouille, têtard, golem de cuivre…) relèvent de l'agent `mobs`.
- [x] Les sélecteurs voient les entités non vivantes (`object_entities.rs`) : TNT amorcée, blocs qui tombent,
  cristaux, orbes, projectiles, fusées, éclairs et entités de `/summon` pas encore créées. `@e[type=…]`, `r=`,
  `/execute as` (nom anglais de l'entité, « [Experience Orb] orbe »), `/tp` (MoveActorAbsolute) et `/kill`
  (RemoveActor seul, comme BDS : pas d'explosion ni d'effet). La boucle principale recopie la liste à chaque tick
  pour les commandes et applique leurs demandes au tick suivant.
- [x] Orbes d'XP (`passive_entities.rs`) : elles se posent sur le bloc plein qu'elles traversent en descendant et
  n'envoient plus de MoveActorAbsolute quand elles sont immobiles. Comme chez BDS (harnais `invocations/orbe-mur`),
  elles suivent la gravité, le déplacement puis la traînée (0,98, et 0,588 au sol) et s'arrêtent contre un mur à
  leur demi-largeur, 0,125 ; elles traversaient les murs et glissaient sans frottement. L'orbe de `/summon` part
  avec l'élan de Java, de -0,2 à 0,2 sur les côtés et de 0 à 0,4 vers le haut (`invocations/orbes-elan`, 15 orbes
  de BDS dans ces bornes). Reste l'attraction : BDS attend une quarantaine de ticks puis accélère l'orbe peu à
  peu, mc-rs lui donne tout de suite la vitesse de PMMP.
- [x] Ordre des entités de `@e` sans `c` : BDS les range du plus proche au plus loin de l'exécutant (harnais
  `invocations/selecteurs-ordre`, quatre entités placées pour que l'ordre de création, son inverse et la distance
  diffèrent) ; mc-rs aussi (`mc-rs-command`, `selector.rs`). L'ordre de `@a` avec plusieurs joueurs et le
  rang d'une entité d'une autre dimension ne sont pas relevés.
- [x] Explosions (TNT, wagonnet à TNT) : les orbes d'XP et les objets au sol que leurs dégâts tuent (5 points de
  vie) disparaissent, et les blocs qui se cassent à la pioche rendent les drops d'un outil compatible (la pierre
  rend de la pierre taillée), comme PMMP `Explosion::explodeB` et BDS 1.26.66.1. Les blocs touchés suivent les
  rayons de PMMP `Explosion::explodeA` (16 rayons par arête, force de 0,7 à 1,3 fois le rayon, résistance de chaque
  bloc) au lieu d'une sphère pleine : la TNT sur la dalle des harnais cassait 35 blocs, BDS en casse une dizaine.
- [x] Drapeau « en mouvement » (34) de la TNT amorcée (harnais `invocations/tnt-en-chute`) : BDS le pose au
  premier tick qui suit l'invocation, l'ôte au cinquième, en haut du saut (0,0195 bloc par tick), le remet au
  sixième (0,05) et l'ôte à l'arrivée au sol, dans le SetActorData de la mèche du même tick. mc-rs le calcule sur
  la vitesse que laisse le tick, avec un seuil de 0,02. Les objets lancés par une explosion le portent aussi chez
  BDS, pas chez mc-rs.

- [ ] Apparition naturelle des mobs du Nether et de l'End : relève de l'agent `mobs`, non mesurée ici.
- [ ] Persistance des coffres (`chest_manager`) : les coffres se remplissent de nouveau au redémarrage.
