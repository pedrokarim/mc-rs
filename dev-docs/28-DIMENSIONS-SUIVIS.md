# Dimensions : écarts restants avec BDS

Ce qui manque pour que le Nether et l'End se comportent comme dans BDS 1.26.66.1, du plus visible au moins
visible. Chaque point dit ce qui a été mesuré et ce qui ne l'a pas été. Génération :
[`27-DIMENSIONS-GENERATION-SPEC.md`](27-DIMENSIONS-GENERATION-SPEC.md) ; architecture et séquences réseau :
[`26-DIMENSIONS-CADRAGE.md`](26-DIMENSIONS-CADRAGE.md).

## Génération du Nether

Mesure : trois zones de 100 chunks, graine 4817747595384169343, comparées bloc à bloc avec un monde de BDS
jamais tické (`scripts/dev/dimension_blocks.py`, méthode dans le document 27) : l'origine (enfer, forêt
carmin), une zone de forêt biscornue et de deltas de basalte, une zone de vallée des âmes et de deltas.

| Partie | Source | Identique à BDS |
|---|---|---|
| Relief (netherrack, lave, air) | `nether_terrain.rs`, `nether_caves.rs` | 99,87 %, 99,66 %, 99,12 % des classes |
| Bedrock du plancher et du plafond | `nether_terrain.rs` | 100 % |
| Biomes | `nether_biomes.rs` | 100 % des colonnes |
| Surfaces | `nether_surface.rs` | nylium carmin 96,4 %, biscornu 100 %, sol des âmes 100 % |
| Tous les blocs | | 99,78 %, 99,64 %, 98,61 % (88,49 % avant les grottes et la décoration) |

- [x] Décoration de `NetherGenerator` (sources de lave, feu, glowstone, champignons, filons, débris) et
  passe des biomes des forêts carmin et biscornue, des deltas de basalte (deltas, colonnes) et d'une partie
  de la vallée des âmes (filons de sable des âmes, racines) : portées du binaire (document 27).
- [x] Grottes du Nether (`NetherCaveFeature`) : portées du binaire.
- [ ] Ordre de décoration des chunks : BDS décore chaque chunk quand ses voisins sont chargés, dans l'ordre
  où le joueur les charge. Là où les features de deux chunks se recouvrent (chapeaux de champignons, lianes),
  l'ordre change les blocs et la suite des tirages ; mc-rs décore toujours les 3 × 3 sources dans le même
  ordre. D'où les 64 % des blocs de verrues et les 67 % des lianes pleureuses, sans remède exact possible.
- [ ] Deltas de basalte : basalte 96,5 %, magma 97,5 % dans la zone de la vallée des âmes. La recherche du
  sol des colonnes et des deltas lit deux drapeaux de BDS (octet 5 du `Material` du bloc, octet 0x71 du
  `Block` du dessous) que mc-rs lit comme « bloc solide » ; l'essai « ni solide ni lave » donne 84,8 %.
  Le sens exact de ces deux octets reste à établir dans le binaire.
- [ ] Vallée des âmes, piliers de basalte (`basalt_pillar_feature`, 0x49864b0) : lus dans le binaire, posés
  par la passe des biomes. L'algorithme de BDS n'est pas celui de Java (chances tirées une fois par côté, pas
  de tirage pour les quatre blocs du pied, disque qui descend autrement). Deux mondes neufs de BDS 1.26.66.1
  donnent les mêmes piliers, bloc pour bloc : le nombre d'essais `Math.Random(10, 20)` de la règle ne vient pas
  d'un hasard libre. Il n'est tiré ni du générateur des positions ni de celui de la feature : avec dix essais,
  mc-rs pose 571 blocs de basalte de plus aux places de BDS et aucun ailleurs. mc-rs s'arrête à ces dix essais
  sûrs. Avec « 10 + nextInt(11) d'un troisième MT de la graine de la règle », il en pose 759, mais un chunk sur
  les sept qui contraignent le nombre le contredit (pilier d'indice 15 en (−13, −45), absent chez BDS) : reste à
  lire l'évaluation Molang des `iterations` dans le binaire. Zone de la vallée des âmes : basalte de 96,5 à
  97,4 %, blocs de 98,60 à 98,61 %.
- [ ] Vallée des âmes, fossiles (`nether_fossil_feature`, règle `soulsand_valley_fossil_surface_feature`, deux
  chances sur six par chunk, gabarits `nether_fossils` déjà dans `data/structures`) : absents, la feature n'est
  pas encore lue dans le binaire. Os 0 % ; 61 blocs dans les 100 chunks de la zone.
- [ ] Vestiges de bastion : structure absente (briques de blackstone polie, coffres) ; 0 % de leurs blocs.
- [x] Forteresses : pièces de BDS (`NetherBridgePieces` de Java 1.12), placement, création, pose, coffres et
  générateurs de blazes, `/locate`. 99,23 % des cases de forteresse identiques à BDS (document 27).
- [ ] Forteresses, raccords des barrières au bord d'un chunk : le terrain au-delà du bord compte pour de l'air.
- [ ] Forteresses, matériau « plante » de `fillColumnDown` : approché par « non solide, ni air, ni liquide, ni
  feu ».
- [ ] Bastions, portails en ruine, fossiles : laissés à l'agent `structures`.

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
par les cristaux : test unitaire seulement. Explosion d'un cristal frappé : écrite, ni testée ni jouée par
le bot.

- [ ] Phases de vol du dragon : son IA appartient à l'agent `mobs`. La comparaison porte sur l'état du
  combat, pas sur la trajectoire.
- [x] Dégâts des cristaux au dragon : le cristal qui le soigne (le plus proche à moins de 32 blocs sur chaque
  axe) lui retire 10 points quand il est détruit, les autres rien. Relevé sur BDS 1.26.66.1 par un bot qui
  blesse le dragon puis détruit les cristaux : de 200 à 190 points pour le plus proche (9,6 blocs), aucun dégât pour
  un cristal plus lointain, soin de 2 points par seconde. Test `nearest_crystal_is_the_healing_one`.
  Restent les dégâts de l'explosion elle-même aux mobs (le dragon perd 1,25 point à 12 blocs chez BDS,
  rien chez mc-rs) et la recherche du cristal, à chaque tick chez mc-rs, une fois sur dix au hasard chez
  Java. Un cristal posé par le combat d'un monde neuf ne se casse pas chez BDS tant que le monde n'a pas
  été rechargé : non reproduit.
  Le même scénario contre mc-rs ne prouve pas la règle : le dragon de mc-rs tourne vers y = 139 au-dessus
  de (0, 0) et n'approche aucun cristal. Il y perd aussi 8 points par coup d'épée en diamant, contre 3 chez
  BDS (8 / 4 + 1, coup sur une aile, règle des parties du dragon de Java), écart à reprendre avec l'agent
  `mobs`.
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
  des pieds : (147, 121,62, 3) depuis (1176,5, 121,62, 24,5)), les chunks autour, puis construit le portail et
  y pose le joueur 66 ticks plus tard (MovePlayer « reset » et PlayerAction 14). Le délai (3,3 s) vient d'un
  seul relevé complet ; deux autres essais ont confirmé le point visé ((−3996, 101,62, −3996) depuis le Nether)
  sans aller jusqu'au MovePlayer. Les autres joueurs qui voient les chunks du portail ne reçoivent pas ses
  blocs.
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

- [ ] Apparition naturelle des mobs du Nether et de l'End : relève de l'agent `mobs`, non mesurée ici.
- [ ] Persistance des coffres (`chest_manager`) : les coffres se remplissent de nouveau au redémarrage.
