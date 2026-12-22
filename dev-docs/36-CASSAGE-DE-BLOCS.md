# Cassage de blocs

Port du cassage de blocs de PocketMine-MP, avec les données de BDS là où PMMP s'arrête ou diverge du jeu.
Commencé le 2026-10-25.

## 1. Ce qui est porté

| PMMP 5.43.1 | mc-rs |
|---|---|
| `InGamePacketHandler::handlePlayerActionFromData` (START_BREAK, CONTINUE_DESTROY_BLOCK, ABORT_BREAK, STOP_BREAK, CRACK_BREAK, PREDICT_DESTROY_BLOCK, `validateFacing`) | `connection/block_breaking.rs`, `handle_block_break_action` |
| `InGamePacketHandler::syncBlocksNearby` (renvoi des blocs après un refus) | `sync_blocks_nearby` |
| `Player::attackBlock` (portée de 100 blocs, spectateur, geste, `Block::onAttack`, feu éteint sur la face visée) | `attack_block`, `behavior::on_attack` (cadre garni) |
| `Player::continueBreakBlock`, `stopBreakBlock` | CRACK_BREAK, `stop_break_block` |
| `Player::breakBlock`, `canInteract` (portée 7 en survie, 13 en créatif, cible devant le joueur) | `break_block`, `can_interact` |
| `SurvivalBlockBreakHandler` (vitesse, BLOCK_START_BREAK / BLOCK_BREAK_SPEED / BLOCK_STOP_BREAK, particule et son de coup tous les 5 ticks pour les autres joueurs, arrêt au-delà de 16 blocs) ; progression, fin du cassage et paquets comme BDS (§ 1 ter) | `BlockBreakHandler`, `advance_block_break` (à chaque PlayerAuthInput), `tick_block_break` (effets, à chaque tick de jeu) |
| `World::useBreakOn` (air, incassable en survie, spectateur, aventure sans `CanDestroy`, drops et XP seulement avec ressources finies, BlockBreakEvent) | `use_break_on` |
| `BlockBreakInfo::isToolCompatible`, `getBreakTime` | `block_break.rs` |
| `Tool::getMiningEfficiency`, Efficacité (niveau² + 1) ; épée et cisailles selon BDS (§ 1 bis) | `HeldTool::mining_speed`, `SpeedGroup` |
| `Block::getDrops`, `getXpDropForTool` (Toucher de soie, outil incompatible) | `BreakProfile::drops`, `xp_drop` |
| `getDropsForCompatibleTool` des blocs à tuile (`Bed`, `BaseBanner`, `FlowerPot`, `ItemFrame`, `ShulkerBox`), `Tile::onBlockDestroyed` | `block/tiles.rs` (`drop_stacks`, `take_contents`), `behavior::on_tile_destroyed` (§ 2 ter) |
| `Item::onDestroyBlock` (usure 1, épée 2, cisailles toujours 1), `Durable::getUnbreakingDamageReduction` | `destroy_damage`, `unbreaking_reduction` |
| `World::dropExperience`, `ExperienceOrb::splitIntoOrbSizes` | `server/peer_events.rs`, `passive_entities::split_into_orb_sizes` |
| `Entity::isUnderwater`, `Liquid::getFluidHeightPercent` | `is_underwater`, `liquids::water_height_percent` |
| `ItemStackExtraData::read` (NBT, CanPlaceOn, CanDestroy), `Item::getEnchantmentLevel` | `item_extra_data.rs` |

Vitesse par tick : `vitesse de l'outil × effets / (dureté × multiplicateur × 20)`, calculée en `f32` dans cet
ordre, celui qui redonne exactement les valeurs de BDS (`1 / (temps × 20)` donne 39 320 au lieu de 39 321 pour
la glace compacte à la pioche en netherite). Le dénominateur est ×5 en l'air (hors vol) et ×5 les yeux sous
l'eau sans Affinité aquatique ; effets ×(1 + 0,2 L) avec Célérité ou Puissance du conduit (le plus fort des deux
seulement), ×0,3^L avec Fatigue de minage. `MinerState` lit les niveaux dans les effets actifs du joueur. Le niveau I correspond à un
amplificateur de 0. Le cassage en cours recalcule sa vitesse à chaque pas.

## 1 bis. Vitesses relevées sur BDS 1.26.70.3

Suite de banc `casse-vitesses` (`scripts/dev/bds_capture/harnesses/62-casse-vitesses.json`, produite et lue par
[`scripts/dev/break_speed_suite.py`](../scripts/dev/break_speed_suite.py)). Le bot, en survie sur un sol de
pierre, pose chaque bloc à deux cases de lui, prend l'objet en main puis commence le cassage. Le serveur annonce
sa vitesse dans le `LevelEvent` 3600 du début (progression par tick sur 65 535, tronquée). Le relevé du
13 décembre compte 950 cas sur 190 blocs : au moins un bloc de chaque classe (dureté, outil, outil requis, rang)
de `block_break.json`, chacun à la main, avec l'outil adapté (rangs en rotation) et avec un autre outil, puis
l'épée et les cisailles sur tous les blocs qui ne cassent pas d'un coup. S'y ajoutent Efficacité, les rangs
insuffisants, la masse, Célérité, Fatigue de minage et Puissance du conduit. Les blocs qui tombent sans appui
(bouton, liane) sont posés avec leur appui dans le harnais `complements`.

```bash
python scripts/dev/break_speed_suite.py build      # écrit les suites casse-vitesses et casse-duree
bds-capture parity -only casse-vitesses,casse-duree -bds <copie de BDS> -mcrs-dir run/parity-casse \
  -mcrs-port 19245 -bds-port 19250 -bds-port6 19251 -bds-udp 19252
python scripts/dev/break_speed_suite.py report run/parity-casse/results/casse-vitesses
python scripts/dev/break_speed_suite.py duration run/parity-casse/results/casse-duree
```

Avec les règles ci-dessous, la vitesse prédite par `block_break.json` et `block_break.rs` est celle de BDS au
point près dans 949 cas sur 950 (le dernier : un cacao tombé faute d'appui chez BDS). mc-rs envoie les mêmes
valeurs, blocs sans appui compris depuis que `/setblock` les pose comme BDS (§ 1 quater). Dureté, outil requis et rangs de
`block_break.json` concordent avec BDS sur tous les cas. Les écarts venaient
des règles d'outil et des effets, qui suivent désormais celles de l'édition Java :

| Règle | Avant (PMMP, Allay) | BDS 1.26.70.3, retenu |
|---|---|---|
| Épée sur un bloc inadapté | ×1,5 partout | ×1,5 seulement sur les feuilles, la liane, le lichen lumineux, les citrouilles (sculptée, lanterne), la pastèque, le cacao, la grande foliole, le tapis de mousse, la plante et la fleur de chorus ; ×1 ailleurs (pierre, planches, foin, tapis de mousse pâle…) |
| Épée sur le bambou et sa pousse | ×1,5 | cassage instantané |
| Cisailles | 15 sur tout bloc « cisailles » de PMMP | 15 sur la toile et les feuilles, 5 sur la laine (bloc, dalle, escalier), 2 sur la liane et le lichen lumineux, 1 ailleurs |
| Efficacité | si l'outil est adapté | dès que la vitesse de l'outil dépasse 1 (cisailles sur la liane : 2 + 10 avec Efficacité III ; pioche sur la terre : aucun bonus) |
| Célérité, Puissance du conduit | ×(1 + 0,2 L) × 1,2^L, conduit ignoré | ×(1 + 0,2 L), le plus fort des deux |
| Fatigue de minage | ×0,21^L | ×0,3^L |

Les blocs corrigés sont donc toutes les feuilles et toute la laine, la liane, le lichen lumineux, le bambou et sa
pousse (épée et cisailles), et tout bloc cassé à l'épée hors de la liste ci-dessus. Dernière correction : un
bloc instantané envoie aussi le `LevelEvent` 3600, à 65 535, comme chez BDS.

Les effets ont changé entre BDS 1.26.66.1 et 1.26.70.3 : le relevé du 8 décembre sur 1.26.66.1 donnait
pour la pierre à la main 629 (Célérité I), 880 (II), 91 (Fatigue I), 19 (II) et 4 (III), soit la formule de
PMMP. Sur 1.26.70.3, les mêmes cas donnent 524, 611, 131, 39 et 11.

La ruche (point de départ du chantier : 1,37 à 1,56 s chez mc-rs contre 0,94 s chez BDS) avait déjà la bonne
vitesse, 0,9 s à la main (dureté 0,6, sans outil requis). L'écart venait de la fin du cassage : BDS casse le bloc
lui-même au bout de sa progression (§ 1 ter), alors que mc-rs attendait la prédiction du client.

## 1 ter. Durée du cassage : contrôle de BDS

Suite `casse-duree` : la pierre à la pioche en bois (22,5 ticks), la terre à la main (15 ticks) et l'obsidienne
à la pioche en diamant (131,25 ticks). Le bot envoie un StartBreak, N CrackBreak (un par PlayerAuthInput), la
prédiction de destruction au tick N + 1, puis un StopBreak au tick suivant.

| Bloc | Durée | Prédiction refusée au tick | Prédiction acceptée au tick |
|---|---:|---|---|
| Pierre, pioche en bois | 22,5 ticks | 13, 19, 20, 21 | 22, 23, 24 |
| Terre, main | 15 ticks | 9, 13 | 14, 15, 16 |
| Obsidienne, pioche en diamant | 131,25 ticks | 101, 128, 129, 130 | 131, 132 |

BDS compte un pas de progression par PlayerAuthInput, celui du StartBreak compris. Au tick t (StartBreak au
tick 0), la progression vaut (t + 1) × vitesse ; la prédiction n'est acceptée que si elle atteint 1. BDS
n'accorde aucune marge en ticks, et la terre, à 15 ticks pile, casse au quinzième pas. Une prédiction trop
précoce est refusée : BDS renvoie le bloc, celui du dessus, le voisin côté face et le bloc au-dessus de ce
voisin (`UpdateBlock`), puis continue le cassage malgré le StopBreak et
détruit le bloc lui-même au pas où sa progression atteint 1 (pierre refusée à 650 ms, détruite à 1 087 ms). Le
serveur casse aussi le bloc à ce pas quand la prédiction arrive plus tard.

mc-rs fait de même : `advance_block_break` avance la progression à chaque PlayerAuthInput, avant ses actions,
et casse le bloc à 1 ; `PREDICT_DESTROY_BLOCK` sous 1 renvoie ces 4 blocs (`sync_predicted_break`) et marque le
cassage, que le StopBreak suivant n'arrête plus. La progression est cumulée en `f64`, à 10⁻⁶ près.

### Paquets du cassage

Relevés sur BDS 1.26.70.3 (`blocs/casse-terre-main-nue`, `casse-pierre-pioche`, `casse-creatif`, `casse-duree`)
et repris par mc-rs :

- à chaque pas de progression sous 1, StartBreak compris : `LevelEvent` 3603 + face (particules de fissure sur
  la face visée, donnée = état du bloc, position = centre du bloc), puis 3602 (vitesse × 65 535) ; le pas qui
  casse le bloc n'en envoie pas (`send_crack_effects`) ;
- au StopBreak : 3601 en (0, 0, 0), que le bloc soit cassé ou non ; jamais de 3601 à la position du bloc
  (1 921 relevés dans les suites `blocs-*`), pas même quand le joueur passe à un autre bloc sans StopBreak
  (`replace_block_break_handler`) ;
- clic sur de l'air (bloc tombé juste avant, `casse-vitesses/vitesses-23`) : 3600 à 0, sans fissures ni
  vitesse ;
- quand le serveur casse le bloc lui-même (progression à 1, ou StartBreak en créatif, où BDS casse aussitôt) :
  `UpdateBlock` du bloc et de celui du dessus, deux fois, avec la particule 2001, puis le bloc encore une fois
  au tick suivant (`sync_server_break`). Une prédiction acceptée n'envoie que ce dernier ;
- ni particule de coup (2014) ni son de coup ou de casse au joueur qui casse : son client les joue ;
- aux autres joueurs (suite `blocs-vus`, un second bot regarde le premier casser huit blocs) : les mêmes
  fissures et vitesses, plus le son de coup tous les 5 ticks au centre du bloc ; ni particule de coup, ni son de
  casse, ni geste du bras (BDS relaie l'`Animate` du client, il n'en fabrique pas) ;
- à un bloc incassable (barrière, bedrock, bloc de lumière) : 3600 à 0, puis fissures et vitesse 0 à chaque
  pas, comme un bloc ordinaire, y compris après le StopBreak, jusqu'à ce que le bloc disparaisse. PMMP n'envoie
  rien à vitesse nulle.

Le changement du monde (second UpdateBlock, objets, orbes d'XP) part à la fin du tick de BDS, 15 à 63 ms après
sa réponse au joueur. mc-rs l'envoie au tick de jeu suivant (`block::server::drain`). Les objets d'un bloc cassé
partent d'un point tiré au hasard dans le bloc (0,15 + 0,7 × hasard sur chaque axe) avec un élan de
(±0,1 ; 0,2 ; ±0,1) ; les orbes d'XP partent de (x − 0,125, y, z). Un bloc cassé par un projectile (fleur de
chorus, pointe de dripstone touchée par un trident) lâche ses objets un tick plus tard que la particule (suite
`blocs-restes`). Aux autres joueurs, BDS envoie la particule 2001 à la réception du paquet du joueur et les
objets au tick suivant, comme au joueur qui casse (`blocs-vus/cassage-vu`).

## 1 quater. Appui des blocs

Suite `appui` (`67-appui.json`, 141 harnais) : chaque bloc à appui est posé par `/setblock` en l'air, loin de
tout bloc, puis un bloc de lumière (sans appui ni comportement) est posé à côté ou du côté de l'appui. D'autres
harnais posent des états explicites, une échelle contre un mur, et des blocs par le joueur sur le sol ou contre
un mur. Les règles qui en sortent sont dans `block/support.rs` et `block/updater.rs`.

**Pose par commande.** BDS ne met à jour que les voisins du bloc posé, pas le bloc lui-même : échelle, bambou,
cacao, stalactite, chorus, liane, tapis, fleurs, pousses, cultures, champignons, plaques de pression, lanternes,
cloche, portes, bougies, coraux et la plupart des blocs à appui restent en l'air (`CommandPlacement::Stays`).
Quelques blocs vérifient leur appui à la pose et tombent aussitôt : bouton, torches, rails, crochet, bannières,
cadre, plantes doubles ; mc-rs garde pour eux la mise à jour de PMMP. Le cornichon de mer, le varech, l'herbe
marine et les éventails de corail tombent et laissent une source d'eau, qui coule. `/setblock` d'une porte ou
d'une plante double pose aussi la moitié haute, et les deux moitiés ne se mettent pas à jour l'une l'autre : la
porte reste en l'air. Les blocs d'un même `/fill` se mettent à jour entre eux (fils de redstone raccordés,
`survie-redstone/plaque`).

**États posés.** Une échelle demandée vers le bas ou le haut regarde le sud (3), une liane sans face les prend
toutes (15), lichen, veine de sculk et grappe de résine sans face les prennent toutes (63), le cadre par défaut
regarde l'est (5), le fil de déclenchement en l'air est suspendu même demandé non suspendu. Feu de camp, chaudron
et fil de déclenchement sont renvoyés une seconde fois au tick suivant, sans cause connue.

**Voisin qui change.** La particule de destruction part au tick du changement, le bloc disparaît et lâche ses
objets au tick suivant, où ses voisins sont prévenus à leur tour (`PendingPop`) : la moitié haute d'une porte
tombe un tick après la basse. BDS traite commandes et actions des joueurs dans son tick et
envoie le changement et la particule à la fin de ce tick ; mc-rs envoie le changement fait entre deux ticks avec
le tick de jeu suivant, y met à jour les voisins et retire le bloc au tick d'après. Les deux moitiés d'une plante double tombent ensemble. Un bloc de lumière ne
tient rien. Levier, torche des âmes, améthystes, grande foliole et stalagmite ne réagissent qu'au changement de
leur appui (`support_side_only`). Couche de neige, bougies, stalactite, feu de camp, chaudron, barre de l'End,
paratonnerre, glace givrée, pot décoré et fil de déclenchement ne tombent jamais, même quand leur appui change ;
la glace givrée ne vieillit pas non plus (PMMP programme son vieillissement, BDS non). Un corail vivant sans
appui tombe quatre ticks après le changement. Lichen, veine de sculk et grappe de résine : un tick après le
changement, BDS écrit pour chaque face sans appui l'état d'origine privé de cette seule face (haut, bas, ouest,
nord, sud, est) ; un lichen à six faces en l'air reçoit six états et garde 31.

**Pose par le joueur.** Les poses acceptées concordent. Une pose refusée (échelle, liane, cacao, bambou, baies,
graines ou canne à sucre sur le sol, cacao contre la pierre) renvoie les mêmes blocs qu'une pose réussie
(`sync_used_blocks`). Un pissenlit ne se pose que sur de la terre ou de la boue (PMMP `Flower`).

Ticks comparés à un tick près : BDS met à jour les voisins pendant la commande, mc-rs au tick de jeu suivant.
Écarts connus : âge tiré au hasard des lianes des cavernes, pleureuses et tordues (et bloc envoyé deux fois),
eau des plantes aquatiques qui gorge le bloc de lumière chez BDS (pas encore d'eau qui gorge un bloc en coulant
dans mc-rs). Une torche sans direction posée par `/setblock` sur un bloc plein est tournée vers le haut et envoyée
deux fois (`command_torch_state`) ; contre un mur seulement, non relevé.

**Appui cassé par le joueur** (suite `echafaudage`, `joueur-casse-appui`, `joueur-casse-appui-cacao`,
`casse-*`). BDS renvoie au joueur, dans le tick de la casse, le bloc et celui du dessus, ce dernier déjà dans son
nouvel état (`bottom` d'un échafaudage, `on_broken_below`). Le changement du monde, la particule du bloc qui perd
son appui et les objets du bloc cassé partent au tick de jeu suivant, le bloc accroché disparaît au tick d'après.
La règle de l'action + 50 ms ne vaut que pour les commandes : quel que soit le moment de la casse dans le tick,
mc-rs prévient les voisins au tick suivant et retire le bloc au tick d'après. Un bloc instantané (échafaudage,
torche à la main) est cassé dès le StartBreak, avec le 3600 dans le même paquet. Reste un écart : mc-rs envoie
les objets du bloc cassé tout de suite, BDS au tick suivant.

**Piston et projectile.** Le bloc posé sur un bloc poussé reçoit sa particule au tick où les blocs partent et
disparaît au tick suivant (`piston-appui`). Un bloc fragile juste devant le piston reçoit sa particule au tick où
le piston démarre et disparaît au départ des blocs (`piston-bloc-accroche`). Un pot décoré touché par une flèche
montre sa particule au tick de l'impact, puis disparaît, lâche ses briques et joue `shatter_pot` au tick suivant
(`projectile-pot`, `PopKind::ShatterPot`). Fleur de chorus et pointe de dripstone cassées par un projectile
tombent encore d'un coup, non relevées.

Non relevés : `/fill` (traité comme `/setblock`), lichen à une seule face sans appui, fil de déclenchement posé
sur un bloc plein.

## 1 quinquies. Échafaudage et blocs qui tombent

Suite `echafaudage` (`70-echafaudage.json`, 21 harnais, écrite par un script de génération), relevée sur BDS
1.26.70.3. Les règles sont dans `block/families/scaffolding.rs` ; PMMP n'a pas d'échafaudage.

**États.** `stability` (0 à 7) est la distance à l'appui, calculée comme dans l'édition Java : 0 sur un bloc à
face supérieure pleine, celle de l'échafaudage du dessous, sinon un de plus que le moins stable des quatre voisins,
au plus 7. `bottom` vaut 1 quand ni un échafaudage ni une face pleine ne le porte. `stability_check` passe à 1
deux ticks après la pose.

**Pose.** Le joueur pose l'état calculé, envoyé au tick suivant avec le son de pose. Un clic sur le dessus d'un
échafaudage couvert par un autre pose le nouveau au premier bloc libre au-dessus de la colonne ; un clic sur une
face de côté couverte ne pose rien. `/setblock` pose l'état demandé avec `bottom` recalculé, puis, si l'état
calculé diffère, l'envoie deux fois dans le même tick. `/fill` recalcule `bottom` puis la stabilité bloc après bloc,
dans l'ordre du remplissage (un pont posé d'un coup prend 1, 2 et 3), et son UpdateSubChunkBlocks part ensuite avec
l'état final (`blocs-restes/fill-echafaudage`). À la vérification, un échafaudage à 7 tombe en entité.

**Voisin qui change.** `bottom` suit tout de suite. Une stabilité qui devient 7 fait tomber le bloc comme un bloc
sans appui : particule au tick du changement, puis au tick suivant la stabilité 7, l'air et un échafaudage lâché.
Une colonne sans appui tombe ainsi bloc par bloc, un tick par bloc. Une autre stabilité est posée au tick suivant
et se propage d'un bloc par tick dans un bras.

**Blocs qui tombent** (sable, gravier, poudre de béton, enclume, œuf de dragon, échafaudage). Un bloc sans appui
part deux ticks après le changement. BDS envoie le bloc devenu air dans un `UpdateBlockSynced` (paquet 110,
transition 1, identifiant de l'entité), puis l'AddActor : l'entité part de la base du bloc plus 0,5 (position
réseau), fait un pas avant l'AddActor et un second dans le même tick. Le frottement de l'air s'applique avant la
gravité (`motion × 0,98 − 0,04`), au contraire de PMMP. Le bloc se pose au tick qui suit celui où l'entité touche
le sol, lié à l'entité (transition 2), et l'entité disparaît trois ticks plus tard. Un échafaudage qui arrive
envoie l'état tombé avec `bottom` recalculé, puis l'état calculé deux fois, la seconde liée à l'entité.

**Le joueur.** Une chute de dix blocs sur un échafaudage ne fait aucun dégât (`chute-sur-echafaudage`). Monter,
descendre et s'accroupir dans l'échafaudage se jouent chez le client et ne sont pas relevés.

Écart vu en passant : un piston qui pousse une pierre portant une torche pousse quatre ticks après le bloc de
redstone chez BDS, deux ou trois chez mc-rs ; le harnais compare à partir de la poussée.

## 1 sexies. Blocs simples mesurés en masse

Les blocs sans comportement codé (562 « à évaluer » dans l'inventaire du 15 décembre 2026) et les 37 doubles dalles
des tables de butin sont mesurés contre BDS 1.26.70.3 par des suites générées par `scripts/dev/block_mass_suite.py`
(`build` écrit les suites, `report <dossier>` écrit `dev-docs/inventaire/blocs-masse.json`, que lit l'inventaire).

**`blocs-masse`** (`74-blocs-masse.json`, 599 blocs, 64 harnais). Chaque bloc est posé par `/setblock` sur une case
de l'anneau autour du joueur, posé par le joueur sur la case voisine quand il a un objet, puis les deux sont cassés
en survie avec le meilleur outil (Efficacité V). Comparés par bloc : changements (tolérance de 5 ticks, la réponse
de BDS à une commande variant de 2 à 4 ticks), sons, événements, objets lâchés (nombre, objet, moment, point de
départ) et tuile. Les blocs aux drops aléatoires ne comparent que les noms des objets ; ceux qui, à la main, ne
lâchent tantôt rien, tantôt un objet (blocs de champignon, rien trois fois sur quatre) ne comparent pas leurs objets,
dont la présence dans une case est tirée au hasard. Les blocs infestés comparent les sons du bloc et l'apparition du
poisson d'argent, sans son cri de prise de cible (`mob.warning`), qui relève de son IA. Les deux cases sont vidées par
`/fill … air` à la fin de chaque bloc, pour qu'un bloc que le joueur ne casse pas ne reste pas sur l'anneau. Un tel
bloc (lumière, barrière, blocs de commande) compare ses événements par valeurs distinctes, et leur nombre à 2 près :
le joueur le frappe jusqu'au `/fill`, et le nombre de ticks de frappe dépend du tick où tombe la commande, chez BDS
comme chez mc-rs.

**`blocs-vus`** (`74-blocs-vus.json`) : un second bot, en RakNet, regarde le premier casser huit blocs (§ 1 ter,
« Paquets du cassage »).

**`blocs-tuiles`** (`74-blocs-tuiles.json`) : les blocs à tuile posés par `/setblock`, UpdateBlock et
BlockActorData. Avec `build --toute-la-palette`, la suite pose les 1 493 blocs de la palette ; cette passe, faite
une fois, a donné trois tables :

- la tuile que BDS envoie au `/setblock` (`data/command_tiles_bds.json`, écrit par `scripts/dev/build_command_tiles.py`,
  72 blocs, dont 21 renvoyés au tick suivant avec un UpdateBlock en drapeaux 19 : feux de camp, chaudron, blocs
  de commande, têtes, statues de golem de cuivre) ; lue par `block::command_tiles`. Lits, panneaux et étagères ont
  leur propre code ;
- les états par défaut de BDS qui diffèrent du premier état de la palette (`ice_crystal` tourné vers le haut,
  `icicle` suspendu) : `block_state_lookup::BDS_DEFAULTS` ;
- les blocs que BDS laisse tels quels après un `/setblock` (feuilles sans `update_bit`, fourneaux allumés, tiges de
  melon et de citrouille, capteur de lumière inversé, `border_block`) : `support::stays_on_command`.

Les UpdateBlock d'une commande partent avant les changements que le monde fait ensuite dans le même tick
(`Effects::leading`) : un bouton posé en l'air arrive, puis l'air qui le remplace.

**`blocs-restes`** (`74-blocs-restes.json`) : fleur de chorus et pointe de dripstone cassées par un projectile,
`/fill` d'échafaudage (§ 1 quinquies).

Corrigés dans mc-rs par ces suites : son de pose des bougies (`item.use.on`), tuile de la statue de golem de cuivre
au `/setblock` et objet qui garde son `Actor` et sa `Pose`, lit de paille à deux moitiés (sans tuile),
particule 2021 sur l'autre moitié d'un lit cassé, minerai de redstone allumé au clic et éteint au tick aléatoire
(`families::ores`), paratonnerres et tige de l'End tournés vers la face cliquée, éventail de corail au sol posé
selon l'angle du joueur (PMMP `FloorCoralFan`), fissures à vitesse 0 sur un bloc incassable.

Corrigés ensuite (harnais `coraux-*`, `tetes`, `cuivre-*`, `tuiles-*`) :

- bloc de corail hors de l'eau : mort 45 ticks après sa pose, par commande comme par le joueur (`CoralBlock`) ;
- éventail de corail au sol posé par `/setblock` sur un appui : il reste, une source d'eau en seconde couche, qui
  coule (sans appui, il tombe et laisse l'eau comme avant) ; posé par le joueur hors de l'eau, il est mort dès la
  pose (PMMP `dead = !isCoveredWithWater()`) ; cassé d'un coup, il laisse son eau, et BDS poursuit le cassage sur
  cette eau (fissures et vitesse à chaque tick) jusqu'au clic suivant, même sur de l'air ;
- son de pose au `/setblock` des têtes, des éventails de corail et des plantes de corail mortes, seuls blocs à le
  jouer ; à la pose par le joueur, le son porte l'état posé pour les têtes et les éventails (l'état de l'objet pour
  les autres blocs), deux fois pour une plante de corail morte ;
- tête posée par le joueur : refusée sur la face du dessous, `facing_direction` de la face cliquée, rotation au sol
  arrondie au seizième de tour (PMMP `MobHead`) ; tuile envoyée avec le bloc puis renvoyée au tick suivant avec un
  UpdateBlock en drapeaux 19, comme pour une statue de golem de cuivre (`command_tiles::on_player_placed`) ;
- statue de golem de cuivre tournée vers le joueur ;
- clic de la main vide sur un bloc sans interaction : BDS renvoie les blocs du clic, comme après une pose refusée ;
- tige de champignon, sable et gravier suspects posés par le joueur : l'état par défaut de BDS, celui de
  `/setblock` (tige sur les six faces, `hanging`), au lieu du premier état de la palette (`interact::block_for_item`) ;
- son de pose de la stalactite et du pic de soufre : l'état par défaut de BDS (suspendu), quel que soit le sens de la
  pose ; celui des blocs de champignon brun et rouge porte `huge_mushroom_bits` 14, le bloc posé restant à 0
  (`interact::place_sound_state`).

Moment des objets lâchés : BDS les envoie presque toujours au tick qui suit la particule de destruction, mais
parfois dans le même lot qu'elle (26 objets sur 746 dans la passe du 15 décembre, mc-rs 1 sur 743). Un harnais d'une
dizaine d'objets en tombait un sur deux. Dans une capture où les trois quarts au moins des objets arrivent au tick
suivant, ceux arrivés avec la particule sont comptés au tick suivant (`mostlyNextTick` dans `parity_drops.go`) ; un
serveur qui lâcherait tout avec la particule reste signalé.

Corrigés par le chantier des blocs partiels (17 décembre 2026) :

- commande et entrée du joueur reçues dans le même lot : gophertunnel envoie souvent le PlayerAuthInput du bot avec
  la commande qui suit (`/fill` après une casse). BDS exécute la commande à la lecture du paquet et traite l'entrée
  dans son tick ; mc-rs traite désormais les commandes du lot avant les entrées qui les précèdent, puis le reste du
  lot au tour suivant (`connection::commands_before_inputs`). La fissure de plus sur les blocs incassables
  (`blocs-de-lumiere-*`, ardoise renforcée, générateur d'épreuve) a disparu ;
- citrouille et ghast séché posés par le joueur tournés à l'opposé de son regard, capteur de sculk calibré tourné
  dans le sens du regard (l'ancienne note parlait à tort de la diagonale) ;
- tuile envoyée à la pose par le joueur, avec le bloc puis au tick suivant, pour les blocs relevés : chaudron,
  conduit, juke-box, magnétite, générateur de monstres, générateur d'épreuve, sable et gravier suspects, têtes,
  statues de golem de cuivre (`command_tiles::sends_tile_when_placed`) ;
- XP fixe de 5 pour le catalyseur, les deux capteurs et le hurleur de sculk (`block_break::xp_for`), en plusieurs
  orbes ;
- frai de grenouille (source d'eau exigée dessous), mousse pâle suspendue (face pleine ou mousse exigée dessus) et
  champignon d'étagère (face latérale seulement) refusés sur le dessus de la terre ; `/setblock` pose la mousse avec
  `tip` 1 et envoie son état deux fois ; cassée à la main, elle ne rend rien (`families::small_plants`) ;
- son de casse du frai et de l'œuf de tortue au coin du bloc, au tick suivant ;
- poisson d'argent libéré au tick suivant par un bloc infesté cassé sans Toucher de soie, au coin du bloc
  (`families::infested`, `effect_reactions::silverfish_from_block`).

Le générateur d'épreuve et le coffre-fort ont leur propre harnais (`epreuves`) : chez BDS, la casse inachevée du
générateur raccourcissait celle de l'œuf de tortue qui la suivait (5 ticks au lieu de 10). Le son `land` relevé une
fois sur le bloc de miel n'est revenu dans aucun des deux relevés suivants.

Réglages de la suite trouvés en la rejouant à la suite (17 décembre 2026) :

- un harnais d'un seul bloc prend les cases du milieu de l'anneau : il finissait sur une casse en (-2, -3), où le
  harnais suivant pose son premier bloc, et BDS cassait aussitôt ce bloc posé (bibliothèque de `divers-1`, premier
  bloc infesté) ;
- le second capteur calibré est cassé une seconde plus tard : sans attente, la casse tombait au tick où finit sa
  recharge, et les deux serveurs la plaçaient d'un côté ou de l'autre de cette limite selon la passe ;
- le poisson d'argent est tué dès la fin de chaque casse : chez mc-rs, il mord le joueur moins de deux secondes
  après sa sortie, BDS non (IA du poisson d'argent, à reprendre avec les mobs), et le joueur blessé mourait d'une
  chute dans le harnais `techniques` ;
- un bloc incassable compare ses événements par valeurs distinctes et leur nombre à 2 près, un tick de frappe :
  trois passes sur les blocs de lumière ont donné deux événements de plus chez mc-rs, puis deux de plus chez BDS,
  et la barrière en avait deux de plus chez mc-rs dans la passe complète ;
- chaque réponse de commande en écart va au bloc que pose la commande de même rang : le `noChange` de la colonne de
  bulles n'est plus compté aux autres blocs de `techniques`.

Deux échecs isolés dépendent de la phase du tick de BDS et réussissent avec un nouveau relevé : la première casse
d'`ardoises` (BDS traite début et fin de la casse dans le même tick) et le minerai de redstone de `minerais-2`
(nommé dans le générateur, ci-dessous).

Écarts nommés dans le générateur (champ `known` des harnais) :

- `commandes` : BDS refuse la pose d'`allow` et de `deny` par un joueur en survie et ne les casse pas, mc-rs les pose
  et les casse ; pose, orientation et tuiles des blocs de commande, de structure et du jigsaw ne sont pas relevées ;
- `epreuves` : BDS active le coffre-fort à l'approche du joueur (`vault_state`, objet montré, sons et particules),
  mc-rs non ;
- `minerais-2` : quand BDS traite le début et la fin de la casse du minerai de redstone dans le même tick, il envoie
  l'état allumé au tick suivant, dans le même UpdateSubChunkBlocks que l'air ; sinon il l'envoie seul avant la
  casse, comme mc-rs ;
- `techniques` : mc-rs n'écoule pas les liquides ; BDS pose la source immobile pour `flowing_*` puis l'écoule, change
  la colonne de bulles sans eau en air et répond `noChange` quand le bloc est déjà là (`shortcut:` dans `/setblock`) ;
- `blocs-vus/cassage-vu` : BDS traite le paquet du joueur au début de son tick et envoie le changement du monde au
  tick d'après (47 ms après la particule) ; mc-rs traite le paquet à sa réception et l'envoie au tick de jeu
  suivant, 0 à 50 ms plus tard selon la phase. Les objets vus par l'autre joueur arrivent alors parfois moins de
  5 ms après la particule. Chez le joueur qui casse, ces objets se comptent au tick suivant (voir plus haut) ;
- `tuiles-epreuve` : le coffre de l'épreuve ne s'active pas chez mc-rs à l'approche du joueur.

Restent à relever : le frai posé sur l'eau, le champignon d'étagère contre la face d'un tronc, les œufs de tortue
multiples, le poisson d'argent d'un bloc infesté détruit par une explosion ou cassé au Toucher de soie (`shortcut:`
dans `families::small_plants` et `families::infested`).

Résultats du 17 décembre 2026 (passe complète en passes courtes, verdicts fusionnés) : `blocs-masse` passe 61
harnais sur 64, et 588 blocs sur 599 ont toutes leurs comparaisons conformes (16 décembre : 47 harnais sur 63, 532
blocs). Les trois échecs sont `commandes`, `epreuves` (coffre-fort) et `techniques` (liquides). Dans l'inventaire,
le domaine Blocs passe de 67 lignes « partiel » à 12, et de 454 « vérifié » à 578 ; les doubles dalles des tables
de butin, de 10 « partiel » à 5 (les cinq qui restent sont des cartes au trésor). Non-régression du même jour : `appui`
134 harnais sur 141 (les 7 échecs sont des écarts nommés), `casse-tuiles`, `casse-conteneurs`, `capteurs` et
`juke-box` en entier.

## 2. Données : `data/block_break.json`

Produit par [`scripts/pmmp/export_block_break_data.php`](../scripts/pmmp/export_block_break_data.php), qui
exécute PMMP lui-même :

```bash
.reference/PocketMine-MP/bin/php/php.exe -d memory_limit=4G scripts/pmmp/export_block_break_data.php
```

Le PHP fourni avec PMMP (`bin/php`) est requis : il porte l'extension `encoding` dont PMMP 5.43 a besoin,
absente du PHP 8.5 installé par winget. Durée : une dizaine de secondes.

Pour chaque état de `canonical_block_states.nbt` (indice = runtime ID), le script :

1. désérialise l'état avec PMMP (`GlobalBlockStateHandlers::getDeserializer()`) ;
2. relève `BlockBreakInfo` et appelle `Block::getDrops()` avec chaque famille d'outil : main nue, outils en
   netherite (le meilleur rang satisfait tout niveau de récolte), cisailles, Toucher de soie, puis
   `getDropsForIncompatibleTool` avec et sans Toucher de soie ;
3. classe chaque résultat : liste fixe, `"random"` (deux tirages diffèrent ; 400 tirages pour les classes
   dont le code appelle l'aléatoire) ou `"world"` (drops lus dans la tuile) ;
4. relève l'XP : constante, ou bornes de `mt_rand(min, max)` ;
5. croise avec le relevé de BDS (`scripts/pmmp/bds_dump.php`) : le dump de BDS 1.26.60 d'Allay
   (`data/resources/block_states.json` et `block_types.json`), puis, pour les états qu'il ne connaît pas,
   `blocks.json` de CloudburstData (BDS 1.26.70). Le dump d'Allay ne suit plus la palette : le script reçoit
   en argument la palette dans l'ordre du dump (palette 1.26.60) et apparie chaque état par nom et
   propriétés, sans les propriétés de voisinage. En 1.26.70, 1 043 états viennent de CloudburstData et aucun
   ne manque ; voir [`42-PROTOCOL-2259.md`](42-PROTOCOL-2259.md) § 3.3.

Les profils identiques sont fusionnés (1 347 profils). La table `tools` donne, pour les 36 outils de PMMP,
type, niveau de récolte, efficacité adaptée et non adaptée, durabilité.

**À relancer à chaque changement de palette**, comme `generate_block_registry` : le test
`every_palette_state_has_a_profile` et une assertion au chargement signalent un fichier périmé.

### Propriétés 1.26.50 à 1.26.70 inconnues de PMMP

`minecraft:corner` (escaliers) et `minecraft:connection_*` (clôtures, vitres, barreaux) sont apparues en
1.26.50 (worldupgrader v1.0.22, `0351_1.26.40_to_1.26.50.27.json`) ; `minecraft:connection_up/down` (feu,
plante de chorus) et `redstone_north/east/south/west` (poudre de redstone) en 1.26.60, `locked` (répéteurs) et
`bottom` (échafaudage) en 1.26.70, sans schéma. Ce sont
des états de voisinage, sans effet sur la dureté ni les drops : le script les retire avant de désérialiser,
et remet les valeurs par défaut (`none`, 0) sur les items blocs rendus.

## 2 bis. Drops observés sur BDS : `data/block_drops_bds.json`

Depuis le 2026-10-26, les drops viennent d'abord de BDS **en fonctionnement** (1.26.52.3, puis 1.26.66.1
depuis le 2026-12-04 et 1.26.70.3 depuis le 2026-12-09) : chaque état est posé
par commande, puis BDS calcule lui-même ses drops avec chaque outil (`loot spawn … mine <bloc> mainhand`, sa
logique de drops sans casse ni durée). PMMP ne sert plus qu'aux états absents de ce relevé. L'XP n'est pas
relevée (`/loot` ne la produit pas) : elle reste celle de PMMP.

Chaîne (scripts dans `scripts/dev/`, relevés dans `.reference/bds/drops/`, hors git) :

```bash
python scripts/dev/bds_palette.py          # vérifie les hashes réseau de la palette contre BDS
python scripts/dev/plan_bds_drops.py --out .reference/bds/drops/plan-states-1.26.70.json
cp .reference/bds/drops/states-1.26.66b.jsonl.rejected.json .reference/bds/drops/states-1.26.70b.jsonl.rejected.json
./scripts/dev/bds_capture/bds-capture.exe drops -bds "$(pwd)/.reference/bds/bedrock-server-1.26.70.3-win/bedrock_server.exe" \
    -addr http://127.0.0.1:19160 -plan .reference/bds/drops/plan-states-1.26.70.json \
    -out .reference/bds/drops/states-1.26.70b.jsonl
python scripts/dev/plan_bds_drops.py --out .reference/bds/drops/plan-random-1.26.70.json --samples 256 \
    --only .reference/bds/drops/states-1.26.70b.jsonl
cp .reference/bds/drops/states-1.26.70b.jsonl.rejected.json .reference/bds/drops/random-1.26.70.jsonl.rejected.json
./scripts/dev/bds_capture/bds-capture.exe drops … -plan .reference/bds/drops/plan-random-1.26.70.json \
    -out .reference/bds/drops/random-1.26.70.jsonl
python scripts/dev/build_bds_drops.py --groups .reference/bds/drops/plan-states-1.26.70c.groups.json \
    .reference/bds/drops/states-1.26.70b.jsonl .reference/bds/drops/random-1.26.70.jsonl
```

La liste des noms refusés du relevé précédent se copie d'abord : sans elle, le premier lot de chaque outil
contient un nom que BDS refuse, sa fonction est rejetée entière et le lot passe par la console, dont les
tirages échouent. Les scripts lisent les références dans `MCRS_REFERENCE` (défaut `.reference/` du dépôt).

Relevé du 2026-12-04 (BDS 1.26.66.1, palette 1.26.60) : 2 053 états représentants (1 464 blocs), 525 568
tirages, puis 256 tirages par outil pour 193 états de 84 blocs aléatoires ; 22 267 états sur 23 960 ont une
table (1 297 tables, dont 111 aléatoires). Comparé au relevé de 1.26.52.3, état par état (propriétés de
voisinage retirées) : 21 809 tables identiques ; les écarts sont des tables de main nue qui manquaient en
1.26.52.3 (boutons, répéteur, lampe de redstone, poudre de béton, tapis…) et des issues rares des blocs aléatoires. Perdent
leur table : `lava` et `piston_arm_collision` (blocs techniques, repli sur PMMP).

Relevé du 2026-12-09 (BDS 1.26.70.3, palette 1.26.70) : 2 086 états représentants (1 491 blocs), 534 016
tirages, puis 256 tirages par outil pour 148 états de 59 blocs aléatoires. Les propriétés `locked` (répéteurs) et
`bottom` (échafaudage), nouvelles en 1.26.70, sont recalculées par BDS à la pose : le représentant `true` n'était
jamais en place. Elles ont rejoint `IGNORED` après le relevé ; la table est construite sur le plan regroupé
(`plan-states-1.26.70c`, 2 083 représentants, tous présents dans le relevé). 23 348 états sur 25 047 ont une
table (1 316 tables, dont 111 aléatoires). Comparé au relevé de 1.26.66.1 sur les 23 908 états communs :
22 668 tables identiques. Les autres ne diffèrent que par l'échantillonnage : 24 blocs déterministes, tirés 272 fois
en 1.26.66.1, ne l'ont été que 16 fois, 41 blocs aléatoires ont les mêmes issues à d'autres fréquences, et 18 (feuilles,
cultures, tiges) gagnent ou perdent une issue rare, vue au plus 5 fois sur 272. Aucun état ne perd sa table.
Des 1 043 états des 28 blocs nouveaux, 1 033 en ont une ; les 10 autres sont les doubles dalles des familles
calcite, glace compactée et neige, que `setblock` refuse comme les autres doubles dalles data-driven.

Relevé du 2026-12-15 (`edu-1.26.70.jsonl`), sur un monde où `educationFeaturesEnabled` est mis à 1 dans le
`level.dat` avant le relevé : les 180 états refusés le 9 décembre, 2 tirages par outil (5 760 tirages, 7 minutes).
BDS pose alors les 119 éléments (`element_0` à `element_118`), le créateur de composés, le constructeur d'éléments, la table de laboratoire, le
réducteur de matériaux, la TNT sous-marine, le cristal de glace et le glaçon : 163 états de plus ont une table,
soit 23 511 sur 25 047 (1 442 tables). Les verres durcis, les torches colorées, la torche sous-marine, la chaleur
chimique, l'appareil photo, le tableau noir, l'obsidienne luisante et les blocs obsolètes ou techniques (`info_update`,
`reserved6`, réacteur du Nether, ancien tailleur de pierre) restent refusés, même dans ce monde (52 noms).

1. **Plan** (`plan_bds_drops.py`) : les états de la palette sont regroupés par nom et par propriétés qui peuvent
   changer les drops ; orientation, connexions, alimentation en redstone, phases d'animation sont ignorées
   (liste `IGNORED`). 2 049 états représentants, 16 outils : main nue, pioches des 5 rangs, hache, pelle, houe
   et épée en bois, masse, cisailles, puis Toucher de soie et Fortune I à III sur une pioche en netherite
   (compatible avec tout bloc). Les blocs techniques (air, liquides, feu, portails, pistons en mouvement)
   sont écartés.
2. **Relevé** (`bds-capture drops`, voir son README) : 16 tirages par état et par outil, soit 524 896 tirages
   en 9 minutes ; puis 256 tirages par outil pour les 148 états des 59 blocs qui se sont montrés aléatoires.
   Un tirage ne compte que si l'état était en place au tick du tirage.
3. **Données** (`build_bds_drops.py`) : pour chaque état, la table de son représentant, outil par outil :
   résultats observés et nombre de tirages. Les items blocs sont rattachés à leur runtime ID par le hash
   réseau de BDS (FNV-1a du NBT de l'état, `bds_palette.py`, vérifié identique pour les 22 091 états de
   1.26.50).

Côté serveur, `block_break::drop_stacks` choisit l'outil relevé qui représente l'outil tenu
(`bds_tool_key`) : pioche selon son rang, autre outil par sa famille, masse, sinon main nue. Toucher de soie et
Fortune ne comptent que si l'outil est compatible avec le bloc ; ils prennent alors les résultats de la
pioche en netherite enchantée. Un bloc aléatoire tire un résultat selon les fréquences observées.

Constats :

- BDS fait apparaître **une entité par item** quand un bloc rend plusieurs exemplaires (bougies, charbon avec
  Fortune) ; mc-rs fait de même.
- Écarts avec PMMP corrigés par le relevé, entre autres : plantes de deux blocs (tournesol, rosier, lilas,
  pivoine, plante-amphore) rendues par la moitié basse, dalle de chêne pétrifiée qui rend une dalle de chêne,
  nombre de faces de la touffe de résine et du lichen lumineux, herbes et fougères hautes aux cisailles (deux
  herbes ou fougères courtes), œuf de dragon, Fortune III sur le charbon (1 à 4 charbons à 37 / 23 / 20 / 20 %
  sur 272 tirages, conforme à la formule connue des minerais, 40 / 20 / 20 / 20 % ; ~55 % de 1 chez PMMP).
  Gravier : silex dans 11,4 % des cas (10 % attendus).
- Les doubles dalles data-driven (béton, laine, calcite, briques de glace compactée et de neige : 37 noms) n'ont
  pas de relevé, `setblock` les refuse. Leur table de butin est lue dans le pack vanilla de BDS
  (`behavior_packs/vanilla*/loot_tables/blocks/`) par `scripts/dev/build_block_loot.py`, qui écrit
  `data/block_loot_tables.json` : deux dalles, en une seule pile comme sur BDS (harnais
  `casse-tuiles/double-dalle-de-beton`), avec l'outil requis par le profil.
- Restent sur PMMP (pas de table) : les états que `setblock` refuse même dans un monde éducatif (verres durcis,
  torches colorées, blocs obsolètes ; liste dans `edu-1.26.70.jsonl.rejected.json`) et ceux qui ne tiennent pas seuls (moitié haute des portes,
  cœur de grinçant, soufre puissant). Les blocs dont l'objet lâché se lit dans la tuile passent par
  `block::tiles` (§ 2 ter) : `/loot` ne voit que la tuile par défaut d'un bloc posé par commande.

**À refaire à chaque changement de palette ou de version de BDS** : le test `bds_survey_covers_the_palette` et
une assertion au chargement signalent un fichier périmé.

## 2 ter. Tuiles et conteneurs : harnais `casse-conteneurs` et `casse-tuiles`

Deux suites du banc de parité (`scripts/dev/bds_capture/harnesses/60-casse-conteneurs.json` et
`61-casse-tuiles.json`) posent un bloc, le garnissent, puis le cassent en survie ; elles comparent les blocs et
les objets lâchés (`AddItemActor`, ordre libre) entre BDS 1.26.70.3 et mc-rs.

- Conteneurs (`casse-conteneurs`, 13 harnais) : coffre, coffre piégé, tonneau, entonnoir, distributeur,
  dropper, fourneau, haut fourneau, fumoir, alambic, crafteur, coffre en cuivre, boîte de Shulker. Chacun est
  rempli par `/replaceitem` (trois diamants, cinq lingots de fer). Le contenu part au sol à la casse
  (`behavior::on_tile_destroyed`), sauf celui de la boîte de Shulker, qui reste dans l'objet
  (`station::shulker::fill_drops`, avec `WasPickedUp` dans chaque objet comme BDS). Le coffre en cuivre (et ses
  variantes cirées ou oxydées) est un coffre simple pour mc-rs : block entity `Chest` comme chez BDS, sans
  appariement ni oxydation.
- Blocs à tuile (`casse-tuiles`) : `block/tiles.rs`. La pose copie les données de l'objet dans la tuile
  (`tiles::on_placed`, appelé par `station::on_placed`) ; `tiles::drop_stacks` remplace `block_break::drop_stacks`
  partout où un bloc est cassé (joueur, `break_naturally`, explosions, `/setblock … destroy`, liquides).

| Bloc | Relevé BDS | mc-rs |
|---|---|---|
| Lit | Les deux moitiés portent `color` ; casser le pied rend un lit de cette couleur (méta), sans état de bloc | `tiles::on_placed`, `drop_stacks` (le lit de paille rend le lit de sa tête) |
| Bannière | Tuile `Base` (couleur), `Type`, `Patterns` ; l'objet lâché a la couleur en méta et la NBT `BlockEntityVersion`, `Type`, `Patterns` | `tiles::Banner` (pose debout ou murale, PMMP `FloorBanner`, `WallBanner`), `banner_drop` |
| Pot de fleurs | La plante va dans le pot (`PlantBlock`, `update_bit`) ; casse : le pot et la plante | `tiles::FlowerPot` (PMMP `FlowerPot`) |
| Cadre | Objet inséré (son 1040), tuile `Item`, `ItemDropChance`, `ItemRotation` ; le premier coup fait tomber l'objet (son 1043) et le cassage continue | `tiles::ItemFrame`, `Behavior::on_attack` |
| Pot décoré | Objet glissé dedans (`animation` 2, son `block.decorated_pot.insert`) ; casse : le pot (`BlockEntityVersion`, `sherds`) et l'objet | `tiles::DecoratedPot`, `take_contents` |
| Pot à tessons | Recette multiple de l'établi : tessons dans l'ordre de la grille (haut, gauche, droite, bas) ; la pose et la casse les gardent | `tiles::decorated_pot_craft` |
| Bibliothèque sculptée | Livre rangé dans la case visée (`books_stored`, tuile `Items` de six cases) ; à la hache, seuls les livres tombent | `tiles::ChiseledBookshelf`, block entity `ChiseledBookshelf` |
| Pupitre | Le premier coup fait tomber le livre, puis le pupitre tombe | `Lectern::on_attack`, `on_break` |
| Étagère | Objet posé ou repris dans la case visée (son `place_item`, `single_swap` pour un échange), tuile `Shelf` ; casse : l'étagère et ses objets | `block/shelf.rs`, `take_contents` ; suite `etageres` |
| Panneau | Debout, mural ou suspendu, il rend son objet ; sans appui, il tombe (le suspendu au mur reste) | `block/sign.rs` ; suite `panneaux` (`casse-main`, `casse-support`) |


## 3. PMMP ou BDS : décisions

Le script consigne les écarts entre les deux sources dans `pmmp_bds_differences` (dureté, résistance, type
d'outil ; valeurs PMMP puis BDS) et ses choix de niveau de récolte dans `harvest_level_decisions`. Bilan :

| Donnée | Retenue | Écarts constatés |
|---|---|---|
| Dureté | BDS, arrondie à 4 décimales | aucun hors arrondi float32 (béton 1.799999, chemin 0.649999) ; liquides -1 chez PMMP, 100 chez BDS ; `pitcher_crop` -1 chez PMMP, 0 chez BDS |
| Résistance aux explosions | BDS × 5 (échelle de PMMP) | rapport 5 partout, sauf `mangrove_log` (BDS 0,4, PMMP 10) |
| Type d'outil | tags `is_*_item_destructible` de BDS, plus le bit cisailles de PMMP | rails et `big_dripleaf`, `hay_block`, `dried_kelp_block` : outil chez BDS seulement ; `dragon_egg`, `glowstone`, `frosted_ice` : pioche chez PMMP seulement ; laine, herbes, buisson mort : cisailles chez PMMP (BDS les traite par tags de matière, cf. Allay `ItemBaseComponentImpl::isCorrectToolFor`) |
| Outil requis (vitesse) | `requiresCorrectToolForDrops` de BDS | voir ci-dessous |
| Niveau de récolte (drops) | BDS quand il exige un outil (`stone/iron/diamond_tier_destructible`), sinon PMMP s'il modélise les drops | 18 décisions, listées dans `harvest_level_decisions` du fichier |

Niveau de récolte :

- **BDS l'emporte** : barreaux de fer et de cuivre (n'importe quelle pioche, PMMP exige la pierre), tailleur
  de pierre (pioche requise, PMMP non), œuf de dragon et blocs de chimie (récupérables à la main, PMMP exige
  une pioche) ;
- **PMMP est gardé** pour les classes qui modélisent leurs drops par « outil requis » et
  `getDropsForIncompatibleTool` (améthystes, herbes, fougères, buisson mort, racines suspendues, pousses du
  Nether, petite foliole) : BDS ne les déclare pas « outil requis » mais ne les rend pas non plus à la main.
  La vitesse suit alors BDS ; seule l'améthyste (dureté 1,5) en est affectée.

Tout nouvel écart fait échouer le script tant qu'il n'est pas tranché dans `BDS_HARVEST_OVERRIDES` ou
`PMMP_DROP_MODEL_CLASSES`.

## 4. Ce qui manque encore

- Appui : écarts connus et cas non relevés de la suite `appui` (§ 1 quater).
- Échafaudage : montée et descente du joueur non relevées (§ 1 quinquies).
- **Cassage, cas non relevés** : prédiction sans StartBreak (refusée par mc-rs hors bloc instantané,
  `shortcut:` dans `prediction_too_early`), StopBreak sans prédiction et AbortBreak (arrêtent le cassage,
  comme PMMP) ; le bot ne sait pas encore envoyer ces séquences. Épée avec Efficacité : `/enchant` la refuse,
  mc-rs applique la règle générale (bonus dès que la vitesse dépasse 1).
- **Drops aléatoires** : tirés selon les fréquences observées sur BDS (§ 2 bis), pas selon la formule de BDS.
  Les probabilités rares (pomme des feuilles de chêne, 0,5 %) sont mal estimées avec 256 tirages ; la
  formule exacte serait à lire dans le binaire.
- Plantes en pot hors de la liste de PMMP (pousses de cerisier et de chêne pâle, propagule, œillets) :
  acceptées sans relevé (`shortcut:` dans `tiles::is_pottable`).
- Pot décoré : une face de brique s'écrit `""` dans `sherds` comme chez Allay, non relevé ; le pot à
  tessons brisé par un projectile non plus.
- Coffre en cuivre : coffre simple, sans appariement en coffre double ni oxydation.
- États sans relevé de BDS (§ 2 bis) : verres durcis, torches colorées, moitiés hautes de portes, cœur de
  grinçant, soufre puissant : données de PMMP ou repli.
- **XP** : celle de PMMP, `/loot` ne la produisant pas.
- **Réactions au clic** (`Block::onAttack`) : cadre, pupitre et œuf de dragon portés. L'œuf de dragon suit
  PMMP (seize essais à ±16 et ±8 blocs, particule 2010) sans relevé, la destination étant aléatoire. Bloc musical
  et minerai de redstone : rien chez PMMP au clic gauche, non relevés sur BDS.
- **Usure** : `durability::apply_damage` range les dégâts dans la méta de l'item, alors que PMMP les écrit
  dans la NBT (`Damage`, méta réseau 0). Chantier à part, à vérifier avec le vrai client.
- **Au sol** : mc-rs ne calcule pas les collisions du joueur ; l'état vient du drapeau `VerticalCollision`
  de PlayerAuthInput (PMMP : `Entity::checkGroundState`).
- **Vérification dans BDS** (Ghidra) : à faire une fois l'analyse du binaire terminée.

## 5. Tests

`block_break::tests` (temps de cassage, outils, Efficacité, épée et cisailles relevées sur BDS, effets, soie,
XP des minerais, décisions BDS,
usure ; drops de BDS : couverture de la palette, items connus du registre, outil et rang, Fortune, silex du
gravier, nombre de bougies ; doubles dalles du pack vanilla), `block::tiles::tests` (lit, bannière, pot de
fleurs, recette du pot à tessons, cases de la bibliothèque sculptée), `item_extra_data::tests`, `liquids::tests::water_states_follow_liquid_depth` (ordre des états
d'eau vérifié dans la palette), `passive_entities::tests::xp_splits_like_pmmp`.

Banc de parité : suites `casse-conteneurs` et `casse-tuiles` (§ 2 ter), à lancer ensemble avec
`bds-capture parity -only casse-conteneurs,casse-tuiles` (26 harnais sur 26 le 13 décembre 2026, étagère comprise).
La casse des panneaux et des étagères est aussi dans les suites `panneaux` et `etageres`.
