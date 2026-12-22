# 19 – Système de mobs : état des lieux

État après les relevés sur les points d’intérêt des villages et sur les apparitions nocturnes dans
BDS 1.26.66.1. Ce document classe chaque partie du système en trois groupes : ce qui a été mesuré
contre BDS, ce qui existe dans le code sans mesure, ce qui manque.
L'ancien rapport (juillet 2026, établi par lecture du code) est remplacé : la plupart de ses constats ne
s'appliquent plus au code actuel.

Le fonctionnement est décrit dans [`18-MOB-AI.md`](18-MOB-AI.md), le suivi des chantiers et les chiffres avant
et après dans [`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md), les interactions des joueurs avec les entités
dans [`07-ENTITY-SYSTEM.md`](07-ENTITY-SYSTEM.md).

## Définition d'une mesure

Une valeur est mesurée quand elle vient d'une capture de BDS 1.26.66.1 faite par `bds-capture scenario` et
comparée à la capture du même scénario joué sur mc-rs (mêmes commandes, même graine), avec
`scripts/dev/mob_capture_report.py`. Le banc de rythme nocturne compte les `AddActor` par identifiant
unique dans chaque fenêtre et calcule les intervalles sur les taux par paire. Un test unitaire qui
vérifie mc-rs contre des octets ou des valeurs relevés sur BDS compte aussi. Tout le reste est
« non mesuré », même quand le code suit une définition de bedrock-samples.

## Mesuré contre BDS

| Sujet | Résultat | Code |
|---|---|---|
| Cadence | IA, physique et envoi au tick de jeu (20 par seconde) | `server/mob_step.rs`, `mob_entities.rs` |
| Marche au sol, démarrage, accélération en l'air | formules identiques, vitesses médianes à 12 % près (vache 1,66 contre 1,48 blocs/s ; zombie 2,06 contre 2,24 ; creeper 2,43 contre 2,67) | `mob_physics.rs` |
| Recul d'un coup de poing | trajectoire identique au centième de bloc près sur les cinq premiers ticks | `mob_physics.rs`, `mob_entities.rs` |
| Chute | mêmes incréments de vitesse que BDS | `mob_physics.rs` |
| Saut devant un mur d'un bloc | avant le contact, comme BDS | `mob_physics.rs`, `ai/controller.rs` |
| Marche franchie sans sauter | dalle (0,5) oui, six couches de neige (0,75) non | `mob_physics.rs` |
| Paquets de mouvement | un seul MoveActorDelta avec les composantes changées, aucun SetActorMotion, intervalle selon la distance | `mob_network.rs` |
| Regard au repos | la tête tourne pendant les pauses (`look_at_player`, `random_look_around`) : 35 paquets « regard seul » en 30 s contre 68 chez BDS, 0 avant | `ai/executor.rs`, `ai/controller.rs` |
| Attributs de l'AddActor | les neuf attributs de BDS, dans son ordre, puis un UpdateAttributes | `entity.rs`, `mob_entities.rs` |
| Métadonnées de l'AddActor | modèle relevé par type (61 à 78 clés), aucune clé manquante ni en trop sur les 74 types communs | `mob_metadata.rs` |
| Propriétés d'entité | SyncActorProperty après StartGame pour les 13 types de BDS, valeurs dans l'AddActor | `entity_properties.rs` |
| Équipement à l'apparition | table `minecraft:equipment` de la définition ; taux de BDS en Normal (arme : 13 zombies sur 284 ; armure : 130 mobs sur 1 166) | `mob_equipment.rs` |
| Coup reçu par un mob | ActorEvent 2 avec la cause (7 pour le feu, 2 pour un coup), armure naturelle et portée selon la formule relevée, délai de 10 ticks, recul même pendant ce délai | `mob_entities.rs` |
| Mort d'un mob | ActorEvent 3, équipement restant, santé à 0, RemoveActor 20 ticks plus tard avec l'XP | `mob_entities.rs`, `mob_equipment.rs` |
| Coups du zombie | portée en boîte (1,44 bloc du centre du joueur), un coup toutes les 20 ticks : harnais `survie-combat/zombie-attaque` réussi | `ai/executor.rs` |
| Tir du squelette | marche vers le joueur environ 1 s, s'arrête, une flèche toutes les 3 s | `ai/executor.rs`, `ai/species.rs` |
| Flèches des mobs | départ un bloc devant le tireur à 1,61 bloc de haut, 1,6 bloc par tick, sons du tir et de l'impact, ordre coup, retrait, `bow.hit` ; un seul moteur de projectiles avec les joueurs | `mob_projectiles.rs`, `projectile/` |
| Arbalète du pillard | chargement de 25 ticks (métadonnée 22, USING_ITEM, trois sons), CHARGED et `chargedItem`, garde d'une seconde, flèche de 4 points | `mob_crossbow.rs` |
| Potion de la sorcière | potion jetable toutes les 3 s, choisie selon la cible (lenteur, poison, faiblesse, dégâts), éclaboussure qui touche aussi les mobs | `mob_projectiles.rs`, `projectile/` |
| Feu au soleil | premier point dès l'apparition, puis un par seconde | `mob_entities.rs` |
| Mèche du creeper | drapeau IGNITED et clé 55 de 29 à 0, son « fuse », explosion au tick suivant ; amorçage à 3,10 blocs de centre à centre, extinction au-delà de 6,6 | `ai/executor.rs`, `ai/species.rs`, `mob_entities.rs` |
| Armure naturelle | 2 pour le zombie, le husk, le noyé, le zombie villageois et le piglin zombifié, 3 par taille pour le cube de magma, 0 pour les autres espèces frappées | `mob_entities.rs` |
| Feu transmis par un zombie qui brûle | aucun en facile ; 2 s à chaque coup en normal et en difficile | `mob_entities.rs`, `server/mob_step.rs` |
| Hauteur des sons d'un mob | 0,85 fois sa hauteur | `mob_entities.rs` |
| Apparition par `/summon` et par un œuf | ActorEvent 67 au joueur (origine 2 ou 1), AddActor, son « spawn » ; œuf : centre du bloc voisin de la face, regard au hasard, consommé en survie seulement | `mob_network.rs`, `entity_interact/eggs.rs` |
| Eau | déplacement vertical 0,8 fois le précédent ± 0,02, nage vers le haut des mobs qui ont `float`, réserve d'air de 300, noyade de 2 points toutes les 10 ticks, mort en 15,0 s comme chez BDS | `mob_water.rs` |
| Araignée | montée de 0,2 bloc par tick avec WALLCLIMBING, neutre de jour, cible (métadonnée 6) puis ANGRY, cible gardée 3 s hors de vue, saut sur la cible, cible prise après un délai tiré (`attack_interval` de 5 s) | `mob_entities.rs`, `ai/` |
| Wither | construction, charge de 200 ticks, explosions, mi-vie et ses trois wither squelettes, mort, barre de boss ; cible les mobs vivants qui ne sont pas morts-vivants ; crânes toutes les 20 ticks, un bleu sur quatre suivi de la ruée (suite `wither`, 38-PARITE-BDS) ; vie des trois difficultés, marche sans cible, montée à 5 blocs au-dessus de la cible, crânes bleus des têtes latérales, blocs cassés après un coup, ruées au-dessus de la moitié de la vie (suite `wither-restes`, 18-MOB-AI) ; coups des morts-vivants et effet Wither sans dégâts (`wither/insensible`) | `mob_wither.rs`, `ai/wither.rs` |
| Blaze, ghast et phantom | salves de trois petites boules du blaze et boule du ghast après leur charge (CHARGED, `warn`), sons du tir, feu au sol, explosion de la boule du ghast ; montée du blaze vers sa cible ; errance du ghast et cible perdue à 28 blocs ; piqué du phantom, coup, cercle au-dessus du joueur et piqué suivant 44,4 s plus tard (suite `volants-restes`, 18-MOB-AI) | `ai/blaze.rs`, `ai/ghast.rs`, `ai/phantom.rs`, `ai/charged_shot.rs` |
| Dragon de l'Ender | vol à deux déplacements par tick (0,86 bloc par tick en croisière), nœuds et chemins de Java, anneau extérieur seulement avec des cristaux, pose sur le portail, balayage, charge, mitraillage par boules de feu avec leurs sons, cible en métadonnée 6, battements d'ailes et grognements, blocs cassés avec la particule 2009 ; arène gardée chargée ; cristal qui saute : IGNITED et mèche à 0, dégâts de bloc qui explose, nuages de la boule de feu et des flammes du dragon posé (suite `dragon`, 18-MOB-AI) | `ai/dragon.rs`, `dragon_fight_manager.rs` |
| Lama | colère de 80 ticks quand le joueur le frappe (ANGRY), `warn` et CHARGED, un crachat `llama_spit` d'un point sans recul (`monstres/lama`) | `ai/llama.rs`, `mob_entities.rs` |
| Cavalier zombie | machine de BDS (approche, charge, repli au sud de la cible, attente), une utilisation de la lance de 238 ticks, recul pendant ses 147 premiers ticks ; coups en série d'un cheval lent, repli d'un cheval rapide, zombie à pied (suites `cavalier` et `monstres/cavalier`, 18-MOB-AI) | `ai/kinetic.rs` |
| Coup porté par le joueur | tout l'inventaire renvoyé au tick suivant, usure de l'arme comprise, comme BDS (format de l'inventaire initial) | `main.rs` |
| Fuite | immobile 25 ticks après le coup, puis une course vers un point à moins de 5 blocs | `ai/executor.rs` |
| Nourriture tenue | drapeau TEMPTED, arrêt à 1,5 bloc entre les boîtes (vache arrêtée à 1,82 bloc du joueur, comme chez BDS) | `ai/executor.rs` |
| Reproduction | naissance 60 ticks après le repas du second parent, au centre du bloc d'un parent, orbes d'expérience sur lui | `mob_entities.rs` |
| Sons d'ambiance, de coup et de mort | aucun envoyé par le serveur, le client les joue (métadonnées 108 à 110, ActorEvent) | `server/mob_step.rs` |
| Effets de statut | `/effect` sur les mobs : métadonnée 131, MobEffect et modificateur de vitesse pour Vitesse et Lenteur, poison, wither, régénération, effets instantanés inversés pour les morts-vivants | `mob_effects.rs` |
| Araignée des cavernes | Poison I à chaque coup, 140 ticks en normal, 300 en difficile (`attack_effect` des définitions) | `mob_entities.rs`, `main.rs` |
| Slime | taille tirée, VARIANT, boîte, vie, vitesse et dégâts de la taille ; 2 à 4 enfants au retrait du corps, au centre du bloc ; boules de slime du petit seulement | `mob_entities.rs` |
| Enderman | neutre, téléportations seules (au soleil et au hasard) avec les deux LevelEvent 1018 | `mob_teleport.rs` |
| Apparition naturelle | après correction, rapport nocturne mc-rs / BDS de 1,140 sur cinq minutes, IC à 95 % de 0,823 à 1,595. Après la première minute, 1,084 (0,647 à 1,787). [Banc de six paires en monde plat](18-MOB-AI.md#rythme-de-nuit-en-monde-plat) | `mob_spawner.rs` |
| Sauvegarde avec le monde | format de BDS 1.26.66.1, orbes d'XP, flèches plantées, TNT amorcée et blocs qui tombent compris ; quatre bases de BDS relues entières (37 acteurs) ; propriétaire, porteur de laisse et passagers retrouvés après redémarrage ; un mob naturel garde `NaturalSpawn` et peut disparaître une fois relu (07-ENTITY-SYSTEM) | `entity_storage/`, `mob_storage.rs` |
| Évocateur | sort lancé dès qu'il prend une cible : drapeau CASTING (bit 42), couleur du sort en métadonnée 77, cible en métadonnée 6, sons `cast.spell` et `prepare.*` ; à moins de 3 blocs, cercles de 5 puis 8 crocs à 1,5 et 2,5 blocs, au bloc près ; au-delà, ligne de 16 crocs vers la cible, un par tick ; trois vex à un bloc ; sort de 2 s (5 s pour les vex), puis 5 s d'attente (17 s après les vex) ; sans cible, mouton bleu à moins de 16 blocs rendu rouge 2 s après le début du sort ; fuite du joueur à moins de 8 blocs ; totem au butin | `mob_spells.rs`, `ai/executor.rs` |
| Croc d'évocateur | AddActor avec le propriétaire (métadonnée 5) et la durée de vie (métadonnée 78), ActorEvent 4 et coup au tick 1, sons au tick 2, retrait au tick 11 ; 6 points de dégâts magiques en normal, recul depuis l'évocateur | `mob_spells.rs`, `main.rs` |
| Vex | l'évocateur pour propriétaire (métadonnée 5) et sa cible dès l'apparition, épée de fer ; perd un point par seconde (ActorEvent 2, cause −1) à partir d'un délai de 30 à 119 s | `mob_spells.rs` |
| Poussée entre mobs | formule de BDS : deux vaches à 0,2 bloc s'écartent de 0,045, 0,078, 0,109, 0,142 puis 0,173 bloc par tick, premier écart des cochons (0,1 bloc) et des moutons (0,8 bloc) identique ; rejouée sur mc-rs, un écart au deuxième tick (ci-dessous) | `mob_push.rs` |
| Poussée par le joueur | le mob reçoit la poussée du joueur qui le chevauche (boîte 0,6 × 1,8, spectateur exclu) : vache à 0,2 bloc écartée de 0,045, 0,074, 0,096 puis 0,118 bloc par tick, comme chez BDS ; le serveur ne pousse pas le joueur, BDS non plus | `mob_push.rs` |
| Son d'alerte | `mob.warning` au tick de jeu qui suit la prise de cible (métadonnée 6), à 0,85 fois la hauteur du mob, pour tous les mobs qui attaquent | `mob_entities.rs` |
| Vie des villageois | villages à bornes, rattachement, fondation, migration et disparition comme BDS 1.26.70.3. Les habitants se partagent les points d’intérêt qu’ils découvrent. Un seul habitant peut réserver chaque lit ou poste. La cloche est commune. Rythme des prises, boîte de recherche, choix des postes et rassemblement par deux relevés sur BDS 1.26.70.3. L’emploi du temps, le sommeil et le réapprovisionnement sont décrits dans [07-ENTITY-SYSTEM](07-ENTITY-SYSTEM.md#vie-des-villageois) | `entity_interact/villager_life.rs`, `entity_interact/villager_life/poi.rs`, `entity_interact/villager_life/mingle.rs` |
| Disparition | après 30 s sans coup, une chance sur 800 par tick au-delà de 32 blocs, tout de suite au-delà de 44 ; animaux compris ; la nuit sur un monde plat, un retrait par 74 s d'exposition chez BDS, 62 s chez mc-rs ; mobs invoqués jamais | `mob_entities.rs` |

## Chute lente

Sur BDS 1.26.66.1, le cochon téléporté huit blocs au-dessus du sol descend d’abord de
0,0784 bloc. Avec l’effet, dès que sa vitesse verticale est négative, le tick suivant la
calcule par `(vy - 0,01) × 0,98`. Les trois premiers déplacements mesurés sont 0,0784,
0,0866 et 0,0947 bloc sur les deux serveurs. Le cochon perd 5 PV sans effet et garde
ses 10 PV avec l’effet.

Pour un joueur qui tombe de dix blocs, les deux serveurs retirent 7 PV sans effet et
0 PV avec l’effet. mc-rs efface la hauteur de chute accumulée et utilise les positions
envoyées par le client. BDS simule aussi la chute et corrige la position et la vitesse
du joueur avec `CorrectPlayerMovePrediction`. Les dégâts directs de `/damage … 2 fall`
retirent 2 PV au joueur et au cochon sur les deux serveurs, même avec l’effet.

## Réactions aux coups et à la mort

Tissage tente de poser deux ou trois toiles à la mort d’un joueur ou d’un mob lorsque
`mobGriefing` est actif. Les emplacements sont tirés dans le cube de côté 3 centré
sur le bloc de la mort. Une toile exige un emplacement libre et un appui dessous.
Sur douze morts de cochons sur des plateformes à étages, BDS a posé entre une et
trois toiles. Le nombre d’essais repris d’Allay est de quinze. Sur la plateforme
plate, BDS donne 3, 3, 2 et 2 toiles et mc-rs 3, 2, 2 et 3. Le déplacement des
mobs pris dans les toiles reste à mesurer et à porter.

Suintement fait apparaître deux slimes au centre du bloc de la mort. Sur quatre
morts de cochons, les deux serveurs donnent huit slimes. Les tailles 1, 2 et 4
apparaissent dans les captures des deux serveurs. BDS en ajoute également deux
après avoir téléporté 23 slimes au point de mort, puis deux dans un essai
au-dessus de 24.

Infestation tire une chance de 10 % après un coup porté. Elle projette un ou deux
poissons d’argent depuis le centre de la boîte de collision, dans la direction de
l’entité avec une dispersion horizontale. Dans deux séries de 100 coups, BDS a
produit 7 poissons en 4 déclenchements et mc-rs 13 en 10 déclenchements. Le seuil
et le nombre de poissons suivent les valeurs des notes de version Bedrock 1.21.
[Notes de version Bedrock 1.21](https://feedback.minecraft.net/hc/en-us/articles/27451789924237-Minecraft-Bedrock-Edition-1-21-Tricky-Trials)

Chargé de vent émet une rafale à mi-hauteur du mob mort, ou 0,1 bloc au-dessus
des yeux du joueur mort. Sur 30 morts de cochons en terrain plat, BDS transmet un
rayon de 3,048 à 4,928 dans `LevelEventGeneric` 2026, la partie entière dans
`LevelEvent` 3614, puis le son `wind_charge.burst`. Le recul vise les yeux du joueur
et atteint 8 blocs dans cette série. mc-rs applique le recul selon la distance et
l’exposition, avec la formule d’explosion de PocketMine-MP. L’intensité exacte du
recul sur BDS reste à reproduire.

Sur 30 rafales, le joueur reçoit du recul 21 fois chez BDS et 22 fois dans
`cx-sol-vent-mcrs`. À un bloc, la vitesse horizontale va de 0,534 à 0,588
bloc par tick chez BDS et de 0,530 à 0,575 sur mc-rs. À sept blocs, les plages
sont de 0,106 à 0,243 chez BDS et de 0,103 à 0,217 sur mc-rs.

Les sept blocs visés dans `cx-vent-blocs-bds` réagissent aussi dans
`cx-reprise-vent-blocs-mcrs`. La rafale ouvre une porte et une trappe en bois
ainsi qu’un portillon. Elle actionne un commutateur, presse un bouton, fait
sonner la cloche et éteint une bougie. Le joueur derrière le mur garde sa
vitesse. La rafale actionne `minecraft:lever` même si `mobGriefing` est désactivé.

## Souffle du nautile

Sous l’eau, `/effect` envoie l’effet 37 sur BDS et mc-rs. La réserve passe de 193 à
192 puis 191 ticks sur les deux serveurs. Après épuisement, le joueur perd 2 PV
par seconde. La respiration en selle attend le nautile et le nautile zombie. Les
packs Mojang déclarent le composant `minecraft:underwater_mount_breathing` et
renouvellent l’effet 37 pendant 2 s sur le passager lorsqu’il est sous l’eau.
[Composant de respiration en selle](https://learn.microsoft.com/en-us/minecraft/creator/reference/content/entityreference/examples/entitycomponents/minecraftcomponent_underwater_mount_breathing)

## Présages

Présage funeste attend les déclencheurs des raids et des épreuves inquiétantes.
Présage de raid attend le moteur de raids. Présage d’épreuve attend le cycle actif
des cages, leur variante inquiétante et le changement de variante en présence du joueur.

## Prise des points d’intérêt des villages

Dans `vill4`, le lit à x = 20 est pris à 8,99 s du repère sur BDS, à 19,24 s sur mc-rs avant le
correctif, puis à 9,36 s. Le premier lit arrive encore plus tôt sur BDS (0,99 s contre 3,31 s).
Les trajectoires diffèrent, d’où le relevé complémentaire avec les villageois en cage.

Dans `cx-range-separated`, le lit à 16 blocs reste libre avec un seul villageois en cage. Deux
villageois placés à la même abscisse ne prennent ni le lit ni la cloche à 19 blocs. Dès qu’un troisième
villageois, placé à x = 5, découvre ces blocs, le village attribue le lit à un habitant resté à x = 0.
Un quatrième, à x = 17, découvre le lit à x = 31. Le suivant, placé à x = 0, le prend.
La boîte locale reste celle de `vill8` à `vill11` (15 blocs à l’horizontale, 3 au-dessus et au moins 4
au-dessous des pieds).

Avant le correctif, mc-rs donne le lit à x = 19 au villageois qui l’a découvert et le nouveau venu à
x = 0 reste sans lit en fin de capture. Avec le correctif, un villageois à x = 0 prend le premier
lit à 19 blocs, comme sur BDS (1,34 s après le repère du scénario, contre 0,75 s). Le nouveau venu
prend celui à 31 blocs (0,33 s, contre 0,05 s).

Dans `cx-membership`, deux habitants déjà liés à la cloche restent éligibles après une téléportation
à x = −28 et x = −48. Un nouvel habitant découvre les lits à x = 27, 31 et 32. BDS distribue les trois
au même tick, dont celui à x = 31 à l’habitant resté à x = −48 (79 blocs). mc-rs reproduit l’ordre et
les trois propriétaires. La vague arrive 0,10 s après le repère du scénario, contre 1,33 s sur BDS.

Dans les deux captures BDS de `cx-allocation`, le serveur attribue les lits aux positions (2, 1),
(2, 6), (8, 2) et (8, 7) dans cet ordre. Le premier lit revient à un villageois différent
d’une capture à l’autre. Celui-ci apparaît sans métier, prend un lit après 3,2 à 3,8 s et rejoint la
cloche choisie par le village 0,75 à 1 s après cette prise. Les habitants prennent ensuite leurs postes
par vagues espacées de 30 ticks. Un villageois peut prendre un lit ou un poste plus loin que le bloc
libre le plus proche.

En numérotant les villageois de V0 à V3 dans l’ordre d’apparition, les propriétaires des lits sur BDS
sont V0, V1, V2, V3 dans la première capture et V1, V0, V2, V3 dans la seconde. V0 prend le métier
à tisser dans les deux cas, V1 le haut fourneau. V2 et V3 échangent le composteur
et la table de forge entre les captures. Avant le correctif, mc-rs prend le lit à (8, 7) en premier
et répartit les habitants entre les deux cloches. Avec le correctif, l’ordre des lits et la cloche
commune correspondent aux relevés BDS. Les quatre postes sont pris en deux vagues espacées de 30
ticks, contre quatre prises séparées avant le correctif.

Dans `cx-scarce`, un seul des quatre villageois a un lit. Les quatre prennent la même cloche et trois
prennent un poste, dont deux villageois sans lit. Quand la cloche est cassée, l’un des villageois émet
les particules de colère. Tous prennent ensemble la deuxième cloche 1,44 s après la commande sur BDS
et 0,92 s sur mc-rs. Avant le correctif, seul le propriétaire du lit prenait un poste et une cloche
sur mc-rs.

### Rythme des prises, postes et rassemblement (BDS 1.26.70.3)

Relevés du 13 décembre sur une copie de BDS 1.26.70.3, rejoués sur mc-rs avec les mêmes scénarios.

`cx-lostbed` enferme un villageois seul et déplace son lit 38 fois. Quand le lit est cassé et qu’un autre
est posé au même tick, BDS prend le nouveau en 4,05 à 8,84 s (24 cycles, moyenne 5,58 s). Quand le lit est
posé après 8 s sans lit, il le prend en 3,57 à 7,42 s (14 cycles, moyenne 5,77 s). La perte ne change
donc rien au délai, et un lit posé n’est jamais pris avant 3,5 s. Chaque passage du `dweller` dure 3 à 5 s
et la prise vient au passage qui suit la découverte : le village disparaît avec son seul lit, le nouveau lit
en fonde un autre au passage qui le découvre, et le villageois le rejoint au passage suivant (« Frontières des
villages » ci-dessous). mc-rs relançait le compte à la perte et prenait le lit au passage qui le découvrait. Rejeu
après correction : 3,83 à 7,85 s (moyenne 5,81 s) et 4,23 à 8,15 s (moyenne 5,94 s). Le premier passage
a lieu deux ticks après l’apparition : BDS prend le premier lit 3,22 à 5,01 s après l’invocation, mc-rs
3,63 s (8,17 s avant ce décalage, quand le lit arrivait juste après le premier passage).

`cx-deep` place le villageois sur une plateforme et pose un lit 4, 5, 6, 8, 12 puis 16 blocs sous ses
pieds. BDS ne prend que celui à 4 blocs (7,29 s, mc-rs 7,83 s) : la limite basse de la boîte est exacte.

`cx-jobs-a` et `cx-jobs-b` posent quatre postes autour d’un villageois qui a déjà lit et cloche, à des
rangs différents selon la distance, l’abscisse et l’ordre de pose ; `cx-jobs-b` est le miroir de
`cx-jobs-a`. Le poste le plus proche n’est jamais pris en premier, et deux passes de `cx-jobs-a` donnent
deux postes différents (métier à tisser à 12 blocs, puis table de forge à 7 blocs). `cx-jobs-pairs`
répète 20 fois un choix entre deux postes : le plus éloigné est pris 14 fois, le plus proche 6 fois ; la
table de forge est prise aux huit premiers tours, puis surtout le second poste posé. Aucune règle de
géométrie ou d’ordre ne tient sur l’ensemble : l’ordre vient d’un conteneur interne de BDS. mc-rs tire
désormais au hasard parmi les postes libres découverts, au lieu du premier dans l’ordre spatial. Le
rejeu de `cx-allocation` garde l’ordre des lits de BDS, la cloche commune et les vagues de 30 ticks.

`cx-mingle` fige l’heure à 9000 avec quatre villageois, quatre lits et une cloche. Les villageois de BDS
ne restent pas à la cloche : ils se mettent par deux, à 1,8 bloc l’un de l’autre et à 4 à 7 blocs de la
cloche, et se regardent (écart de lacet de 0 à 4°). Arrêts auprès du partenaire : 29,3, 34,4 et 34,6 s, puis
promenade et nouvelle paire environ 18 s après la séparation. La manière dont ils choisissent leur place est
décrite dans « Rassemblement autour de la cloche » ci-dessous.

### Rassemblement autour de la cloche (BDS 1.26.70.3)

Relevés du 15 décembre sur une copie de BDS 1.26.70.3, heure figée à 9000 : `cx-mingle` trois fois, puis des
scénarios à un, deux, quatre et six villageois, dont deux avec les lits à 28 blocs pour dégager le chemin de la
cloche. Les particules des prises datent l’entrée au village : avant, les villageois errent (arrêts à 2 à 6 blocs
de la cloche, sans rapport avec le rassemblement), ce qui brouillait le premier relevé.

- Un villageois du village marche vers la cloche et coupe sa marche quand il passe à 7 blocs de son centre :
  dernier pas complet à 7,00, puis il glisse et s’arrête à 6,69 à 6,80 blocs (21 arrêts, de toutes les
  directions). Il attend sur place.
- Un villageois qui attend part vers un autre au moment où celui-ci arrive à la cloche, et s’arrête à 1,73 à
  1,87 bloc de lui ; l’autre reste sur place et se tourne vers lui. Le marcheur est celui qui attendait le
  premier (six cas sur sept ; dans le septième, les deux sont arrivés au même tick). Un villageois encore en marche
  n’est jamais pris, même à 1 bloc.
- Quand plusieurs attendent, le plus proche est pris (deux cas, dont un à 0,1 bloc près). Un villageois seul ne
  bouge pas ; à deux, une paire a mis 40 s à se former, une autre ne s’est pas formée en 40 s : ces deux relevés
  restent inexpliqués.

mc-rs reproduit ces règles dans `villager_life/mingle.rs` : arrivée à 7 blocs du centre de la cloche, attente,
puis le plus ancien à attendre marche jusqu’à 2 blocs du plus proche des autres qui attendent, qui reste sur place.
Avant, les deux partenaires étaient tirés au hasard dès le début du rassemblement et marchaient l’un vers l’autre
où qu’ils soient : arrêts seuls à moins de 2 blocs de la cloche, paires à 1,47 bloc, deuxièmes paires à 14 et
22 blocs de la cloche. Trois rejeux de `cx-mingle` après correction : arrêts à la cloche à 6,73 à 6,89 blocs,
paires à 1,2 à 1,8 bloc, à 4 à 7 blocs de la cloche, conversations de 30 à 31 s.

La suite de parité `rassemblement` (`harnesses/69-rassemblement.json`, observation `mingle` de
`parity_mingle.go`) rejoue quatre et six villageois. Elle résume les arrêts, puisque les marches sont tirées au
hasard des deux côtés : au moins deux arrêts seuls à 6,5 à 7 blocs de la cloche, écart médian dans les paires,
distance médiane à la cloche du plus éloigné des deux villageois de chaque paire. D’un lancement à l’autre, BDS
donne 5,84 à 6,94 blocs pour cette distance et 1,21 à 1,79 bloc d’écart, d’où une tolérance d’un bloc ; mc-rs
avant correction donnait 8,57 blocs et aucune arrivée à la cloche. mc-rs passe les deux harnais aux deux lancements
faits avec cette tolérance le 15 décembre ; avec 0,6 bloc, l’un des deux lancements échouait sur les 5,84 blocs
de BDS.

### Frontières des villages (BDS 1.26.70.3)

Relevés du 14 décembre sur une copie de BDS 1.26.70.3, villageois en cages de verre sur un monde plat, distance de
simulation de 8 chunks. BDS sauvegarde chaque village sous `VILLAGE_<dimension>_<id>_INFO` (bornes `X0` à `Z1`),
`_DWELLERS` (habitants et dernière position) et `_POI` (points pris, par habitant). Les scénarios `v-*` arrêtent
BDS au moment voulu, puis ces clés sont lues dans la base du monde.

Bornes. Un village naît autour d’un lit : de x − 32 à x + 32, de y − 12 à y + 12 et de z − 32 à z + 32
(`v-bounds`). Elles s’étendent ensuite jusqu’à chaque point pris, sans marge : un lit pris à x = 43 porte la
borne à 43 (`v-two`). Une cloche ou un poste déjà dans les bornes ne les change pas.

Rattachement. Un villageois rejoint le village dont les bornes sont à 64 blocs ou moins de lui sur chaque axe.
Bornes à z = 32 : le villageois à z = 96 rejoint, celui à z = 97 non (`join96`, `join97`). Bornes portées à
z = 40 par un lit pris : 104 rejoint (`grow104`). En hauteur, 64 blocs au-dessus rejoint et 65 non (`vert`). La
distance part du villageois et non de son lit : à z = 97 avec un lit à z = 94, il reste seul (`pos97`). Entre
deux villages à portée, il prend celui dont le centre des bornes est le plus proche. Dans `closest`, il est à
20 blocs des bornes et 100 du centre du premier, à 40 et 72 du second, et rejoint le second ; dans `closest2`
et `merge`, il rejoint le plus proche, qu’il soit le plus ancien ou le plus récent.

Fondation. Un lit libre découvert hors de tout village fonde un village quand aucun village n’a ses bornes à
64 blocs ou moins de ce lit : à 67 blocs, nouveau village (`found99`) ; à 64, aucun (`found96`). Ce lit entre
alors dans le village voisin, même découvert par un villageois qui n’en est pas habitant : dans `found96m`, un
habitant sans lit le prend, les bornes s’étendent jusqu’à lui et le villageois qui l’avait découvert, à 110,
rejoint le village. Le fondateur n’est pas habitant du village qu’il fonde : il le rejoint à son passage
suivant. Avec la disparition du village (plus bas), c’est ce qui place la prise d’un villageois seul au passage
qui suit la découverte (`cx-lostbed`).

Attribution des lits. Les lits libres sont donnés dans l’ordre où ils sont entrés dans le village, au premier
habitant sans lit qui passe, qu’il les ait découverts ou non. Dans `v-two`, `join96` et `closest`, le premier à
passer prend le lit du fondateur et le fondateur celui d’un autre. Un nouveau venu prend un lit libre dès son
rattachement (`join96` : 0,07 s après son apparition). Dans un village de quatre, la reprise d’un lit perdu prend
0,31 à 3,31 s, moyenne 1,62 s (`relit`, deux séries de 12 cycles), toujours 0,31 s plus un multiple de 0,5 s :
BDS donne les lits sur une grille de 10 ticks. Les 1,2 à 2,1 s de `cx-allocation` entrent dans cette plage.

Migration (`can_migrate` du composant `minecraft:dweller`). À chaque passage, l’habitant cherche le village le
plus proche à portée et, s’il en change, rend son lit, sa cloche et son poste. Dans `overlap`, un habitant sans
lit du premier village passe au second, fondé à 45 blocs de lui, et y prend le lit libre. Dans `tpmig2` et
`tpjob`, un habitant téléporté dans un autre village le rejoint : son lit reste libre dans l’ancien, et
l’habitant resté reprend le composteur du fermier 2 s plus tard. Loin de tout autre village, il garde le sien :
téléporté à 150 blocs pendant 60 s, il reste habitant et garde son lit (`leave3`, comme `cx-membership`).

Fusion. BDS ne fusionne pas deux villages proches. Dans `merge`, `overlap` et `v-two`, des villages dont les
bornes sont à 48 et 58 blocs l’un de l’autre restent distincts en fin de relevé, chacun avec ses habitants et
ses lits ; un lit posé entre les deux entre dans le plus proche.

Disparition. Le village disparaît dès que son dernier lit est cassé, même avec une cloche et un poste pris
(`die`, `die2`). L’habitant rend cloche et poste et garde son métier. Avec un nouveau lit, il refonde un village,
puis reprend le lit, la cloche 0,52 s après et le composteur 1,5 s après, sans changer de variante (`die3`).

Rejeu des mêmes scénarios sur mc-rs, le 15 décembre : `join96`, `join97`, `found96`, `found99`, `grow104`,
`closest`, `closest2`, `overlap`, `merge`, `tpmig`, `tpjob`, `leave2`, `die3`, `vert` et `v-two` donnent les mêmes
villages, les mêmes prises et les mêmes habitants que BDS, à l’ordre de passage près quand plusieurs villageois
apparaissent ensemble. Premières prises entre 3,2 et 5,2 s après l’apparition, BDS entre 3,1 et 4,9 s. Dans
`relit`, mc-rs reprend le lit perdu en 0,75 à 2,26 s (moyenne 1,29 s) et 0,25 à 1,76 s (moyenne 0,80 s), sur la
même grille de 10 ticks, contre une moyenne de 1,62 s pour BDS : chez mc-rs, le lit posé est découvert au
passage du premier des quatre habitants, alors que le relevé de BDS correspond à deux habitants qui cherchent.
Aucun critère mesuré ne dit lesquels (les quatre ont un lit, une cloche et un poste, sauf celui qui a perdu
son lit) ; l’écart reste ouvert.

Avec ce registre, les scénarios `cx-*` des sections précédentes, rejoués le 15 décembre, gardent leurs résultats.
`cx-allocation` prend les lits dans l’ordre de BDS, le premier à 3,76 s, puis la cloche commune et les postes en
deux vagues espacées de 30 ticks. Les trois lits de `cx-membership` ont les mêmes propriétaires que sur BDS,
au même tick, 0,26 s après le repère (BDS 1,33 s). `cx-scarce` donne un lit, une cloche commune, trois postes
dont deux à des villageois sans lit, puis la deuxième cloche 1,30 s après la commande (BDS 1,44 s). Seul
le lit à 4 blocs est pris dans `cx-deep` (7,27 s, BDS 7,29 s). Dans `cx-lostbed`, le lit perdu est repris en 4,30 à
8,80 s (moyenne 5,97 s) et le lit posé après 8 s en 3,79 à 8,29 s (moyenne 5,93 s). Dans `cx-jobs-pairs`, le poste
le plus éloigné est pris 12 fois sur 20 (BDS 14). `cx-mingle` forme des paires à 1,5 à 1,8 bloc qui se
regardent, pour 31 à 34 s ; leur place autour de la cloche, réglée ensuite, est décrite dans « Rassemblement
autour de la cloche ».

La suite de parité `villages` (`harnesses/66-villages.json`) reprend ces relevés en huit harnais : portée de
rattachement, fondation à 64 et 67 blocs, village le plus proche, migration, absence de fusion, village sans lit et
reprise d’un lit perdu dans un village. mc-rs les passe tous le 15 décembre.

mc-rs garde désormais un registre des villages par dimension (`MobEntityManager::villages`,
`entity_interact/villager_life/poi.rs`) : bornes, points dans l’ordre d’enregistrement, habitants rattachés par
leur `dweller`, avec les règles ci-dessus. Il est sauvegardé avec le monde (section suivante).

### Villages après un redémarrage (BDS 1.26.70.3)

Relevés du 15 décembre, suite de parité `redemarrage` (`harnesses/72-redemarrage.json`) : un fermier avec lit,
cloche et composteur, un lit libre à 25 blocs, arrêt de BDS par sa console puis relance sur le même monde. BDS
écrit à l’arrêt les clés `VILLAGE_Overworld_<uuid>_INFO` (bornes `X0` à `Z1`), `_DWELLERS` (l’`UniqueID` et la
dernière position de chaque habitant), `_POI` (pour chaque villageois, ses points pris dans l’ordre lit, cloche, poste,
un composé vide pour un point qu’il n’a pas) et `_PLAYERS`. Les points libres n’y sont pas. À la relance, il
reprend le village sous un nouvel uuid, avec ses bornes et ses habitants.

- Le fermier garde lit, cloche et poste sans nouvelle prise ; il se fâche quand on casse son lit, puis son
  composteur (`village-redemarrage`, `village-pertes`).
- Un villageois qui arrive rejoint le village mais n’y trouve ni le lit libre, oublié, ni la cloche
  (`village-nouveau-venu`) ; vue à 7 blocs, la cloche du fermier ne lui est pas donnée non plus
  (`village-voisin`). Le lit libre redécouvert par un autre villageois rentre dans le village et va au premier
  habitant sans lit (`village-lit-libre`).
- Si le lit du fermier est le dernier lit connu du village, le village meurt avec lui et le composteur est rendu
  sans colère.

mc-rs écrit les mêmes clés à chaque sauvegarde et les relit à l’ouverture du monde
(`entity_storage/villages.rs`). Les points pris relus restent à leur habitant (`held` du village) : ils comptent
pour la vie du village, ne sont donnés à personne d’autre et ne rentrent pas dans le village quand un villageois
les redécouvre. Un habitant les reprend quand son NBT est relu, retrouvé par l’`UniqueID` de `_DWELLERS`, et les
garde quand il part avec son chunk. Les sept harnais passent sur mc-rs.

### Naissances des golems et des chats (BDS 1.26.70.3)

Règles lues dans le tick des villages de BDS 1.26.52.3 Linux (fonction à 0xbd0f8c0, lue en assembleur par morceaux,
et ses appels décompilés un à un), puis mesurées sur BDS 1.26.70.3 par la suite `villages-naissances`
(`harnesses/99-villages-naissances.json`, quatre harnais sur quatre, rapport
[`inventaire/banc-villages-naissances.md`](inventaire/banc-villages-naissances.md)). Les deux naissances demandent
la règle `doMobSpawning`.

- Golem de fer, à chaque tick : au moins 20 lits et pas moins de lits que de villageois, les trois quarts des
  villageois passés à leur poste dans les 24 000 derniers ticks, moins de golems du village que le dixième de ses
  villageois, puis une chance sur 700. Un villageois compte comme passé au poste au premier tick où son
  comportement de travail (`WorkGoal`) l'y trouve, puis toutes les 1200 ticks tant qu'il y reste ; BDS le note dans
  son village s'il en est habitant (0xbd1d0f0). Le golem naît avec `minecraft:from_village` et devient l'habitant
  défenseur du village. `golem` (vingt lits, dix composteurs, dix villageois aux heures de travail) : un golem à
  47,5 s, 71,2 s puis 88,8 s selon la passe ; `golem-19-lits` : aucun.
- Chat, toutes les 1200 ticks : un chat de plus tant que le village compte moins de chats que le quart de ses
  villageois et moins de cinq, dans une boîte de 48 blocs autour du centre de ses bornes. Un village sans
  villageois ne fait naître aucun chat, quels que soient ses lits (`chats-lits` : sept lits, un villageois). Le
  premier contrôle tombe à la fondation du village ; `chats-villageois` (huit villageois, deux lits) donne un chat
  60,3 s puis 120,2 s après l'arrivée des villageois, mc-rs 60,2 s et 120,2 s. Les jours de pleine lune (jour
  divisible par 8), quand le ciel est assombri de 4 au moins, un chat sur deux est noir
  (`minecraft:spawn_midnight_cat`), les autres prennent une robe de village (`minecraft:spawn_from_village`).
- Place : dix colonnes tirées à 8 blocs au plus du centre des bornes sur x et z, gardées si elles sont dans les
  bornes 6 blocs au-dessus du centre, parcourues de 6 au-dessus à 6 au-dessous. Le premier bloc libre (air ou
  matériau remplaçable) posé sur un matériau solide qui n'est pas un liquide arrête la colonne ; la naissance y a
  lieu au centre du bloc si rien ne gêne le nouveau mob, sinon BDS passe à la colonne suivante.

BDS garde les golems du village dans la deuxième liste de `VILLAGE_*_DWELLERS`, les pillards d'un raid dans la troisième
(`raids-redemarrage`). mc-rs écrit et relit celle des golems, qui comptent aussi quand leur chunk est déchargé.

mc-rs suit ces règles (`entity_interact/villager_life/births.rs`). Il faisait vivre les villages seulement dans une
dimension qui avait des villageois : un village sans habitant gardait ses lits cassés et son horloge, et un village
reconstruit au même endroit faisait naître son premier chat trop tôt. Les villages tiquent maintenant comme chez
BDS, même sans villageois. Restent :

- les autres entités qui gênent la naissance, que mc-rs ne regarde pas (seulement les liquides) ;
- un second test du niveau (appel virtuel à +0x3b0, octet 2 du résultat) qui arrête les naissances chez BDS, vrai
  dans tous les relevés et non identifié ;
- une première version de `golem` posait les vingt lits en une rangée de 39 blocs : BDS a fait naître un golem,
  mc-rs n'avait trouvé que 17 lits, les trois derniers étant hors de la recherche de ses villageois (15 blocs
  autour des pieds). La découverte de ces lits par BDS n'est pas expliquée ; le harnais pose maintenant les lits
  en deux rangées à portée.

## Apparition naturelle des slimes

Le pack `vanilla_1.19.0` de BDS 1.26.66.1 donne une condition de surface ou de grotte et un poids
de 100. Il ne déclare aucun troupeau, donc le tirage fait apparaître un slime. La règle s’applique
de facile à difficile, dans les biomes portant
au moins un des tags `monster`, `swamp`, `mangrove_swamp` ou `frozen`.

La condition native de BDS (Windows, `0x1402cc440`) utilise le premier tirage 32 bits de MT19937.
La graine du tirage est `(cx × 0x1f1f1f1f) XOR cz` sur 32 bits, avec `cx` et `cz` arrondis vers
le bas par chunk. Un reste nul modulo 10 autorise l’apparition sous y = 40, quelle que soit la lumière.
La graine du monde n’entre pas dans le calcul.

Entre y = 51 et y = 69 inclus, le biome doit porter `spawns_slimes_on_surface`. La lumière effective
doit être inférieure ou égale à 7. Le premier tirage uniforme (0 à 7) doit atteindre ce niveau de
lumière. Un second tirage uniforme dans [0, 1[ doit rester sous la luminosité de la lune. Sur huit jours,
le seuil vaut 1, 0,75, 0,5, 0,25, 0, 0,25, 0,5 puis 0,75. La règle retenue repasse
ces tests. La variante 1, 2 ou 4 vient de `minecraft:entity_spawned`, à poids égaux. Le spawner
vérifie la boîte de collision de la taille tirée.

Dans BDS Windows 1.26.66.1, le sélectionneur `0x14175e270` valide les conditions du biome
à `0x14175e396`, callback du slime compris. Il somme les poids des règles admises à
`0x14175e313` et lance le tirage à `0x14175e336`. La règle retenue est vérifiée de nouveau
à `0x141da13e2`. Le bloc et la distance sont vérifiés après le choix à `0x141da149e`.
Un échec termine l’essai.

Sur les plaines du relevé `cx-spawn-profile-bds`, à lumière 15, les six règles animales
totalisent 45. Un chunk à slimes porte le total à 145, soit 100 chances sur 145 pour sa
règle. À lumière 4, les règles nocturnes totalisent 500 et le slime porte le total à 600.
mc-rs utilise désormais une liste commune aux populations. Sous y = 40, la condition
du slime dépend uniquement de son chunk.

Après le placement et les plafonds, la fabrique `0x143ab9a80` construit un slime puis appelle son contrôle
virtuel `0x1402cdd60`. En monde plat (`Generator = 2` dans `level.dat`), `0x1402cdde4` tire un entier
entre 0 et 3. La branche ne garde que 1, avant le contrôle commun des mobs. Dans
`cx-spawn-factory-branches-bds`, le constructeur fournit un acteur pour chacun des 23 appels suivis.
Le contrôle en refuse 17 et la fabrique libère ces acteurs avant leur ajout au monde. Les six autres
entrent dans la liste du spawner. Cinq ont un `AddActor` aux mêmes coordonnées dans la capture.

Sur le monde plat du scénario `cx-slime-flat.json`, le bot reste 65 s à chacun des quatre points,
à midi et par temps clair. Les slimes sont tous apparus seuls, à y = −60. Tous les chunks observés
passent le test MT19937. Le rejeu corrigé retrouve cinq des sept chunks de BDS.

| Capture | Slimes | Slimes/min | Chunks distincts | Effectifs par taille 1 / 2 / 4 |
|---|---:|---:|---:|---:|
| BDS `cx-slime-bds` | 9 | 2,08 | 7 | 1 / 3 / 5 |
| mc-rs `cx-slime-mcrs`, avant réglage | 51 | 11,77 | 14 | 8 / 22 / 21 |
| mc-rs `74d4905`, `cx-slime-final-mcrs` | 11 | 2,54 | 9 | 5 / 3 / 3 |
| mc-rs corrigé, `cx-spawn-order-after-slime-mcrs` | 13 | 3,00 | 8 | 9 / 2 / 2 |

Les 65 s de nuit de `cx-spawn-profile.json` donnent huit nouveaux monstres sur BDS (quatre zombies,
deux squelettes et deux araignées), deux sur mc-rs à `74d4905` (un zombie et un creeper), et cinq
après correction (trois araignées, un zombie et un creeper). Aucun slime dans ces fenêtres. Les
rejeux mc-rs sont conservés sous `cx-spawn-order-before-night-mcrs` et `cx-spawn-order-after-night-mcrs`.

Dans `cx-slime-height-bds`, BDS fait apparaître deux slimes à y = 39 en 50 s. Une couche de
7 921 blocs de pierre relève le sol d’un bloc dans tout l’anneau d’apparition. À y = 40, aucun
slime n’apparaît pendant les 50 s suivantes.

Dans le marais plat `cx-slime-swamp-roof-bds`, BDS fait apparaître un petit slime à y = 63 sous
le toit à la pleine lune, dans le chunk (−1, −2), hors des chunks à slimes. Aucun slime observé
pendant les 70 s de nouvelle lune ni les 65 s à découvert à la pleine lune. Les seuils de lumière
et les coefficients intermédiaires de la lune viennent du binaire. Les tests de mc-rs couvrent les
bornes de hauteur et de lumière, le tag du biome et les deux extrêmes de la lune. Son générateur plat
fixe le biome aux plaines.

## Apparition naturelle des phantoms

Sur BDS 1.26.66.1, le phantom a un poids de 100 dans le tirage ordinaire de surface, sur
les biomes portant le tag `monster`. Sa règle demande une lumière de 0 à 7 et accepte
les difficultés facile à difficile. La tentative suit la cadence ordinaire de
11 chances sur 2 000 par chunk simulé et par tick. Chaque tirage crée au plus un phantom.

Le joueur accumule des ticks de jeu depuis son dernier repos. La sauvegarde BDS nomme ce
compteur `TimeSinceRest`. Il suit les ticks du joueur, y compris si l’heure du monde est
arrêtée. Le sommeil le ramène à 1. Il continue à l’écran de mort et repart de zéro à la
réapparition. Avec `doInsomnia false`, BDS le ramène à 1 à chaque tick.

Après le choix du phantom, le contrôle natif (`0x142b302e0`) cherche un joueur à moins de
100 blocs du point initial qui voit le ciel. Il tire un entier de 0 à `TimeSinceRest − 1`
et exige au moins 72 000, le seuil défini par les trois jours de `minecraft:insomnia`.
Le phantom apparaît aux coordonnées entières du bloc des yeux, décalées de −10 à +10
en x et z et de +20 à +34 en y. Le contrôle autorise l’apparition s’il y a au plus
quatre phantoms dans le cube de demi-côté 48 autour du point tiré. mc-rs publie
cette position dans `AddActor` avant le premier tick de déplacement.

Lorsque le produit des intensités de pluie et d’orage dépasse 0,9 (`0x143af6b2b`),
les règles avec `adjust_for_weather` soustraient 10 à la lumière du ciel. Leur
filtre de luminosité garde le maximum entre cette valeur et la lumière des blocs.

À midi sous l’orage, sur 30 s, BDS annonce 4 phantoms et 13 autres monstres hors
slimes. mc-rs passe de 18 phantoms et 0 autre monstre hors slimes à 2 et 14
avec ce filtre commun. Le joueur a 360 000 ticks sans dormir au chargement.
Sous la pierre, les deux serveurs donnent 0 phantom en 30 s. Sous le verre,
BDS en donne 3 et mc-rs en donne 6.

Au milieu de la quatrième nuit, avec 90 000 ticks sans dormir au chargement,
BDS annonce 5 phantoms en 120 s. Les deux rejeux mc-rs donnent 1 et 7. Leurs
huit premiers `AddActor` portent les coordonnées entières tirées.

## Chauve-souris

La [physique du vol et l’accrochage](18-MOB-AI.md#vol-de-la-chauve-souris)
s’appuient sur les paquets de BDS 1.26.66.1 et le composant `float_wander`.

Le pack `vanilla_1.26.50` demande une grotte de l’Overworld hors
`deep_dark`, sur pierre, granite, diorite, andésite, tuf ou ardoise des
abîmes. La lumière effective doit être comprise entre 0 et 4. La règle
a un poids de 10 et demande huit individus. Le spawner limite la population
ambiante à deux en grotte dans les 9 × 9 chunks du point tiré. La règle actuelle
n’a plus de filtre de hauteur.

Le scénario `cx-bat-cave` utilise une dalle plate et un toit de 93 × 93
blocs, en paisible à midi. Sur mc-rs, le scénario demande d’abord
`difficulty normal`, pendant que le spawner est arrêté. Sur un monde
neuf, `difficulty peaceful` seul peut annoncer la réussite alors que le
spawner lit encore la difficulté normale. Le rejeu retenu reçoit
`SetDifficulty` à 0 avant la mesure.

| Fenêtre | BDS | mc-rs |
|---|---:|---:|
| Grotte sombre à y = −59, 95 s | 10 | 15 |
| Toit lumineux, 32 s | 0 | 0 |
| À découvert, 32 s | 0 | 0 |
| Grotte sombre à y = 70, 75 s | 10 | 12 |

Chaque fenêtre sombre commence par un groupe de deux. Les apparitions
suivantes sont isolées. Dans la fenêtre basse de BDS, trois chauves-souris
sont visibles ensemble après qu’une des premières a volé à cinq chunks
du nouveau point d’apparition. Les 47 `AddActor` placent les pieds
sur le sol et les coordonnées x et z à 0,49 bloc dans la colonne tirée.

## Abeille

Le [vol de l’abeille](18-MOB-AI.md#vol-de-labeille), la fleur, la ruche et la piqûre sont relevés sur
BDS 1.26.70.3 (scénarios `bee-wander`, `bee-pollinate` et `bee-anger2`) et rejoués sur mc-rs : même
vitesse de croisière, nectar à 21,0 s contre 21,15 s, 120 s dans la ruche contre 121,3 s, miel au même
tick que la sortie, colère des trois abeilles au même tick, une piqûre chacune avec 10 s de poison, mort
24 à 55 s plus tard. Le 13 décembre, l’abri (entrée dans la ruche 2,2 s après la nuit contre 3,0 s, 2,1 s
après la pluie contre 2,8 s, pas de sortie sous la pluie), les cultures (stade suivant, `LevelEvent` 2005 et
`UpdateBlock`), la ruche cassée (abeilles libérées 0,03 s après la casse, comme BDS, cibles prises 0,23 et
0,28 s après contre 0,16 et 0,23 s) et la sauvegarde de la ruche (`HomePos`) et du nectar. Restent la ruche
enfumée, la reproduction, la casse au Toucher de soie et la sauvegarde de la colère.

## Perroquet, vex et allay

La [chute et les vols du perroquet](18-MOB-AI.md#perroquet) et la [charge du vex](18-MOB-AI.md#vex) sont
relevés sur BDS 1.26.70.3 et rejoués sur mc-rs : chute du perroquet identique au paquet près, charge du vex
identique (0,503 bloc par tick au contact, trois coups pour tuer le joueur). Le 13 décembre :
- l’[allay](18-MOB-AI.md#allay) : don, ramassage de l’objet pareil, retour et lancer au joueur, suivi du
  propriétaire, vitesses de BDS à 0,01 bloc par tick près ; restent le bloc musical et la réserve, ni
  sauvegardée ni lâchée à la mort ;
- le perroquet apprivoisé : ActorEvent 57, plus de vol au hasard, suivi du propriétaire et pose sur l’épaule
  (clé 56 et SetActorLink de BDS) ; il y arrive en 2,1 s contre 7,0 s, faute du chemin par étapes de BDS ;
- le vex : cible cherchée à 70 blocs et gardée à 16, comme BDS ; reste l’errance sans cible, que BDS
  éloigne plus souvent du joueur.

Le 15 décembre, suite `volants` du banc (`harnesses/68-volants.json`, 7 harnais sur 7) :
- perroquet : tirage des vols selon le temps passé au sol (150 décollages relevés), descente de l’épaule au-delà
  de 2 blocs de chute, sauvegarde du perroquet posé et retour sur l’épaule au retour du joueur, lien retiré à sa
  mort ;
- vex : errance sans cible dans la tolérance du banc (16 vex, 120 s), sans changement du code ;
- allay : réserve sauvegardée (`ChestItems`) et lâchée à la mort avec l’objet donné, `/replaceitem
  slot.inventory`, bloc musical (dépôt des objets au bloc, retour vers le bloc), un objet par lancer.

Le perroquet qui suit son maître s’arrête sous 5 blocs, attend au sol, puis `find_mount` le pose sur l’épaule, comme
chez BDS (suite `perroquet-suivi`, 6 harnais sur 6). Depuis le 18 décembre, il vole de nœud en nœud comme BDS, monte
sur l’épaule à moins de 2 blocs des pieds du joueur et se téléporte près de lui au-delà de 12 blocs
([18-MOB-AI](18-MOB-AI.md#perroquet)). Restent le chercheur de chemin de BDS, que mc-rs remplace par la disposition
relevée des nœuds, et la fin du vol de `follow_owner` : BDS l’arrête à environ 6 blocs du joueur (5,8 à 6,1 blocs à
l’horizontale dans quatre vols), atterrit à 5,2 à 5,9 blocs et repart aussitôt, quand mc-rs l’arrête sous 5 blocs des
yeux et atterrit à 2,8 à 3,7 blocs en un seul vol. Aucune distance fixe ne rend compte des deux vols de BDS. Restent aussi l’immunité
de l’allay aux coups de son propriétaire et son son `item_thrown`. L’imitation des monstres par le perroquet ne
passe pas par le serveur.

## Chevaux zombies

La règle `zombie_horse.json` de `vanilla_1.26.0/__brarchive/spawn_rules.brarchive` (BDS Windows
1.26.66.1) ajoute un poids de 5 à la population `monster`. Elle demande une surface d’herbe,
une lumière effective de 0 à 7 avec correction de météo, et la difficulté facile à difficile.
Les biomes doivent porter `plains`, `ice_plains` ou `savanna`. Le troupeau est d’un cheval
adulte avec l’événement `minecraft:spawn_adult_with_rider`.
Le filtre `minecraft:grass` du pack correspond au `minecraft:grass_block` du monde plat.

Le composant `addrider` du cheval (`zombie_horse.json` dans les entités de `vanilla_1.26.30`)
déclenche `minecraft:spawn_as_rider` sur un zombie (`zombie.json` dans les entités de
`vanilla_1.26.50`). Le zombie porte une lance de fer selon `zombie_rider_equipment.json`
dans les tables d’entités de `vanilla_1.26.0`. Sur le monde plat, les AddActor donnent les
pieds du cheval à y = −60 et ceux du zombie à y = −59,4, avec un décalage initial de −0,2
sur z. BDS envoie le lien de type 1 avant les deux acteurs, dans l’AddActor du cheval, puis
après les deux acteurs. Le paquet AddActor du cavalier a une liste de liens vide.

Le scénario `cx-chevaux-definitions-bds` déclenche le même événement par commande. Le cheval
garde le siège 0 dans `LinksTag`, et le zombie garde son groupe `minecraft:zombie_rider`
dans `definitions`. Le passage en paisible retire le zombie. Le cheval reste dans le monde.
Dans la sauvegarde naturelle de `cx-rythme-nuit-base-bds-05`, le cheval porte `NaturalSpawn`
et `Surface`. Les deux acteurs peuvent disparaître sans avoir pris de coup.

Le scénario `cx-rythme-nuit` joue cinq minutes à minuit en monde plat, sur un monde neuf
par fenêtre. La référence BDS rassemble les douze fenêtres des séries de rythme et
les trois nouvelles fenêtres `cx-rythme-nuit-chevaux-bds`. Les chevaux et leurs cavaliers
sont comptés à leur premier AddActor.

| Série | Durée | Chevaux | Cavaliers | Autres monstres |
|---|---:|---:|---:|---:|
| BDS 1.26.66.1 | 75 min | 9 | 9 | 695 |
| mc-rs avant le correctif | 60 min | 0 | 0 | 580 |
| mc-rs après le correctif | 30 min | 1 | 1 | 282 |

Le taux de chevaux vaut 0,120/min sur BDS et 0,033/min sur mc-rs après correction.
Le rapport mc-rs / BDS vaut 0,278 (IC à 95 % de 0,006 à 2,005 par un modèle de
Poisson conditionnel). Avec un seul couple sur mc-rs, la mesure laisse une large
incertitude sur le taux.

Les dix couples observés ont chacun un zombie adulte à la lance de fer. Les 72
métadonnées du cheval et les 69 du cavalier concordent entre `cx-rythme-nuit-chevaux-mcrs-01`
et la première paire de `cx-rythme-nuit-base-bds-01`. Le lien embarqué et celui qui
suit les deux AddActor ont le type 1, `Immediate = false`, `RiderInitiated = true`
et une vitesse angulaire nulle. BDS envoie aussi un lien autonome juste avant les
AddActor. Le spawner naturel et l’événement d’invocation utilisent la même création
de paire. Le zombie dirige le cheval pendant la poursuite et le repositionnement,
puis emploie la lance à pied si le siège se libère. Un cheval dont le cavalier meurt
perd sa conduite et reste dans le monde. Dans la salle d’essai, mc-rs porte deux
coups dans les huit premières secondes de poursuite. BDS en porte six et déplace
le joueur côté serveur lors du recul. [Mesures en salle et paramètres de
la charge](18-MOB-AI.md#charge-du-cheval-zombie).

## Zombification et guérison des villageois

Relevé sur BDS 1.26.70.3 par deux sondes, puis rejoué par la suite de parité `zombification`
(`73-zombification.json`). Code : `mob_vs_mob.rs`, `zombification.rs`, `ai/species.rs` (`villager_target`).

Le zombie, la momie et le noyé visent les villageois et les marchands ambulants à 35 blocs (20 pour le noyé) sans
les voir ; le zombie-villageois les range avec les joueurs. Le coup suit le chemin des dégâts des mobs : 3 points
par coup, quelle que soit la difficulté (sept coups pour tuer un villageois en facile, normal et difficile), sans
orbe d'expérience puisque le tueur n'est pas un joueur.

Un villageois tué par un mob de la famille `zombie` se relève en zombie-villageois selon la difficulté : jamais
en facile (0 sur 8), une fois sur deux en normal (5 sur 10), toujours en difficile (8 adultes et 4 petits).
La mort se joue comme d'habitude (ActorEvent 3, équipement vidé), puis deux ticks plus tard BDS retire le corps et
envoie l'AddActor du zombie-villageois dans le même lot, à la même place et tourné de la même façon, sans son
« spawn ». Le zombie-villageois garde le métier (clé 2), le type de biome (43), le niveau maximal (102),
l'expérience (103), l'apparence (104) et l'âge (BABY, échelle 0,5) ; mc-rs garde aussi ses offres pour la guérison.

La guérison demande l'effet Faiblesse et une pomme d'or (bouton `action.interact.cure`, pomme consommée en
survie). Faiblesse est remplacée par Force dans la clé 131 (36 puis 10), sans paquet MobEffect, dans le même
SetActorData que les drapeaux SHAKING (40) et TRANSFORMING (55) ; le son « remedy » part au tick suivant, au
centre du mob. Douze guérisons ont duré de 192 à 297 s, dans les 180 à 300 s de la définition (100 s plus un
tirage entre 80 et 200 s). Les barreaux de fer à moins de 4 blocs n'ont pas changé la durée de façon mesurable
(239 s en moyenne avec, 246 s sans) : la définition ne les fait jouer qu'à un tick sur cent. Au terme, le
zombie-villageois est retiré, le villageois apparaît avec le même métier, les clés 114 et 115 à −25 et −20
(remises de guérison) et le son « unfect » du zombie-villageois.

Remises et sauvegarde, relevées sur BDS 1.26.70.3 (exploration `villages-explo`, puis suite `villages-restes`) :
un bibliothécaire qui a ouvert son écran d'échange, tué par un zombie puis guéri, garde ses neuf offres, et chaque
prix affiché baisse de la partie entière de 125 × le multiplicateur de l'offre, sans descendre sous un : 24 papiers
à 0,05 en valent 18, le livre enchanté à 28 émeraudes et 0,2 en vaut 3. 125 vaut cinq fois la clé 115 plus la
clé 114. Seul le prix affiché change, `buyCountA` garde le prix de départ. Le prêtre invoqué en zombie puis guéri
donne les mêmes prix sur les deux serveurs (32 chairs putréfiées : 26). mc-rs garde ces clés avec le villageois
(`LowTierCuredDiscount`, `HighTierCuredDiscount`), et les offres du villageois avec le zombie-villageois. Une
guérison en cours au redémarrage se termine chez BDS dès le rechargement du monde : le zombie-villageois apparaît
puis laisse place au villageois avec le son « unfect » ; mc-rs garde le joueur qui l'a commencée
(`mcrs:CuredBy`) et la finit au premier tick. Le noyé ne vise un villageois que s'il est dans l'eau ou s'il fait
nuit (`drowned.json`) : de jour, au sec, il ne le frappe pas (`noye-jour`).

Devant un joueur sous Héros du village, la remise du héros passe avant celle de la guérison (`guerison-heros` :
prêtre guéri, joueur sous Héros du village V, soit 55 % de remise). 32 chairs putréfiées valent 9 chez BDS :
32 − 17 = 15, puis 15 − 6 ; dans l'autre ordre, 26 − 14 = 12. Les 22 verrues du Nether valent 4, les 9 fioles 1.
mc-rs applique cet ordre, à l'écran comme au paiement.

Le villageois fuit les morts-vivants et les illageois (`avoid_mob_type` de `villager_v2.json` : familles zombie,
zombie_villager, illager, vex et zoglin, à moins de 8 blocs, vitesse × 0,6). Mesuré sur huit essais par
`poursuite-noye` et `poursuite-zombie` (cage de 17 × 17 sous un plafond, le mort-vivant à 5 blocs, de nuit) : le
villageois fuit à 3,1 blocs/s chez BDS et 3,3 chez mc-rs, le noyé et le zombie le suivent à 2,2 sur les deux
serveurs. Le point de fuite est tiré comme dans `AvoidMobTypeGoal::canUse` de BDS 1.26.52.3 : dans un angle de 90°
autour de la direction opposée à la menace, à 16 blocs au plus sur chaque axe, dix essais, plus loin de la menace
que le villageois.

Sur 32 essais, 24 fuites commencent quand le mort-vivant arrive à 3,56 à 3,67 blocs, malgré le `max_dist` de 8. Après une
fuite, le villageois reste immobile jusqu'au premier coup, jusqu'à 2,6 s avec le mort-vivant à portée ; la fuite suivante la
plus proche vient 4,95 s après la précédente (un essai est mis de côté : 1,8 s après une marche commencée à 5 blocs). mc-rs fuit
à 3,65 blocs le zombie et le noyé, seules espèces mesurées, et se repose 4,5 s. Ce repos est déduit des relevés, pas lu dans
BDS : toute valeur entre 2,6 et 4,95 s leur convient. Les autres espèces gardent 8 blocs.
Au banc, le premier coup vient en moyenne à 6,9 s (noyé) et 6,2 s (zombie) chez BDS, 8,1 et 7,8 s chez mc-rs, où trois essais
sur seize finissent sans coup au bout de 11,7 s ; `poursuite-noye` et `poursuite-zombie` passent.

Restent aussi les golems et bébés tortues comme cibles des zombies.

## Mobs ajoutés en 1.26.70

Le 15 décembre 2026, quatorze mobs ont reçu un `MobKind` (`mob_entities.rs`) : axolotl, chameau momifié, golem de
cuivre, grenouille, frostbite, happy ghast, nautile, nautile zombie, PNJ, parched, cheval squelette, cube de soufre,
têtard et lama de marchand, plus le coussin comme objet. Taille, vie, vitesse et profil d'IA viennent de leur
définition de bedrock-samples 1.26.70.3 ; les métadonnées et les attributs de l'AddActor, du relevé de BDS 1.26.70.3
(`mob_metadata_bds.json`, refait le même jour pour les 91 types). La suite `entites` compare leur invocation et leur
œuf à BDS ([`38-PARITE-BDS.md`](38-PARITE-BDS.md), « Entités et mobs »).

Mesuré : réponse de `/summon` et de `/kill`, AddActor (type, position, attributs, métadonnées), division du cube de
soufre moyen en deux petits à sa mort, petit cheval squelette une fois sur cinq avec sa boîte, DOOR_BREAKER tiré une
fois sur dix chez les zombies, le noyé, la momie, le zombie-villageois et le frostbite.

Non mesuré : les comportements. Ces mobs suivent le profil de leur catégorie (passif, neutre, mêlée, arc, volant)
sans les comportements propres à l'espèce : langue de la grenouille, jeu mort de l'axolotl, transport par le happy
ghast, cube de soufre qui absorbe un bloc, golem de cuivre qui range les coffres, piège à éclairs du cheval
squelette, caravane du lama de marchand.

## Écarts mesurés qui restent

- Métadonnées des autres mobs : mc-rs garde le drapeau NO_AI. L’effet sur le vrai client reste à vérifier.
- Villages : l’ordre de prise des postes de BDS vient d’un conteneur interne, mc-rs le remplace par un
  tirage uniforme (`cx-jobs-pairs`). La reprise d’un lit perdu dans un village prend en moyenne 1,05 s contre
  1,62 s chez BDS (`relit`). Les golems nés du village sont comptés comme ses défenseurs ; les chats sont comptés dans une
  boîte autour du village, comme chez BDS (« Naissances des golems et des chats »). L’ordre des postes attend une décompilation du gestionnaire de
  villages : deux passes du même relevé donnent deux postes différents, aucune loi ne se tire du réseau.
  Non mesurés : le village qui reçoit un point découvert par un habitant loin du sien (mc-rs : le plus
  proche à portée du point), la fin d’un village dont tous les habitants sont morts, et, après un redémarrage,
  la colère du premier détenteur de la cloche quand elle est cassée (mc-rs ne le fâche pas).
- Poussée de deux vaches invoquées à 0,2 bloc, rejouée sur mc-rs : 0,045, 0,094, 0,121 puis 0,151 bloc par
  tick contre 0,045, 0,078, 0,109 et 0,142 chez BDS. Au deuxième tick, mc-rs applique le frottement de
  l'air (0,91) : le mob qui vient d'apparaître n'est pas encore posé. La formule de
  la poussée elle-même donne les chiffres de BDS (test `two_cows_part_like_on_bds`).
- Ruées du wither (18-MOB-AI, « Wither ») : chez BDS, le but `wither_random_attack_pos_goal` ne finit pas
  toujours. Le wither tourne alors autour du bout de son chemin ou s'y arrête, et ne tire plus aucun crâne jusqu'à
  la fin du relevé. Sur les passes de BDS du 18 décembre 2026 : `wither-restes/ruees` sur sol de pierre, une ruée
  puis 12 s d'allers-retours de 2,2 blocs en 4 ticks ; sur bedrock, une passe sur trois (deux ruées puis plus rien
  en 25 s) ; `wither/attaque`, une passe sur deux (un crâne bleu puis aucun crâne en 12 s). mc-rs finit toujours
  son but sur la case visée. Le harnais `ruees` ne compare donc que la première ruée, présente dans toutes les
  passes de BDS sur bedrock (17,2 à 17,3 s de l'invocation ; mc-rs 17,3 s), et ne compte que les ruées de 10 blocs
  ou plus, les pas plus courts de BDS au sol n'en étant pas. Sur deux passes où BDS
  ne s'arrête pas, 5 et 6 ruées en 40 s contre 5 chez mc-rs. D'autres passes s'arrêtaient parce que le crâne bleu
  perçait le sol de pierre sous la vache, qui tombait et n'était plus la cible : l'arène des harnais de vol et de
  ruées est maintenant en bedrock. Un crâne bleu repousse aussi la vache de 3,6 blocs chez mc-rs contre 0,65 chez
  BDS (`vol-loin`), écart du recul des explosions, hors des ruées.
- Évocateur : chez BDS, il perd parfois sa cible en plein combat et le sort suivant arrive 3 à 6 s plus tard
  que l'attente prévue ; mc-rs garde la cible et relance le sort à la fin de l'attente. Dégâts des crocs
  relevés en normal seulement.
- Aucun animal n'apparaît la nuit : ceux de BDS apparaissent autour d'une mare de lave près du point
  d'apparition, que le générateur de mc-rs ne pose pas.
- Sous le feu d'un zombie, le joueur de mc-rs prend un point de feu au tick de chaque coup ; BDS applique le
  coup avant le tick de feu du joueur et l'absorbe dans le délai d'invulnérabilité.
- `survie-combat/squelette` échoue quand le squelette de l'un des deux serveurs a reçu une armure à l'apparition
  (tirage de l'équipement) : il survit alors au troisième coup d'épée et tire avant de mourir.

- Flèche du squelette à arc simple (`skeldmg.json`, 20 tirs) : 4 points en facile, 3 ou 4 en normal, 4 ou 5
  en difficile chez BDS (`difficulty_randomization` de `minecraft:mob_arrow`, loi non établie) ; mc-rs
  calcule les dégâts d'après la vitesse de la flèche, 4 à cette distance. Les 6 à 7 points relevés plus tôt
  venaient d'un arc enchanté (Puissance II) : mc-rs applique maintenant les enchantements de l'arc tenu
  par le mob, mais ne tire pas encore l'équipement enchanté au hasard.
- Potion de la sorcière : visée de BDS reprise (voir 18-MOB-AI, « Tirs des mobs ») ; reste le tir sur un joueur à
  moins de 1,5 bloc (−23,0° chez BDS, −21,2° chez mc-rs). Le poison d'une potion jetable dure 900 ticks et l'éclaboussure (LevelEvent 2002) prend les couleurs
  d'effets de Bedrock, comme chez BDS (corrigé : mc-rs appliquait les trois quarts de PMMP et les couleurs
  de Java).
- Slime : bonds et coups au contact comme chez BDS (18-MOB-AI, « Mobs spéciaux ») ; contre un joueur adossé à un
  mur, 6 coups en 12 s chez BDS et 9 chez mc-rs, parce que BDS fait reculer le joueur lui-même après chaque coup
  (chantier mouvement).
- Araignée et araignée des cavernes : délai avant la cible tiré une chance sur 100 par tick chez les deux, vérifié
  sur 48 apparitions chez BDS (`mobs-restes/araignees-cible`, `araignees-cavernes-cible`). Un coup qui suit de près
  un point de poison donne chez BDS un ActorEvent HURT, pas chez mc-rs (délai d'invulnérabilité du joueur).
- Poisson d'argent : délai avant la cible tiré une chance sur 200 par tick (`attack_interval` de 10 s), comme
  l'araignée. Chez BDS, sur 28 poissons invoqués un à un et tués au bout de 4 à 5 s, 9 ont pris leur cible, dont un
  dès son apparition (`mobs-restes/poissons-argent-cible`, sol de pierre lisse). La première morsure suit d'une
  seconde la prise de cible, puis une par seconde, chez les deux. Manquent : la colère partagée (`broadcast_anger`,
  20 blocs : chez BDS, des poissons invoqués ensemble prennent tous la cible dans le tick qui suit le premier), le
  réveil des blocs infestés voisins quand il est blessé et son retour dans la pierre quand il n'a pas de cible (sur
  un sol de pierre, six poissons sur seize s'y enfouissent chez BDS).

## Présent dans le code, non mesuré

- Corps à corps du blaze, piqué du phantom interrompu par un coup ou un mur, glace et blocs collants, mobs plus larges qu'un bloc, entrée dans l'eau, poissons hors de
  l'eau.
- Comportements : tir des autres
  espèces qui ont `ranged_attack` (vagabond, piglin…), lu dans leur définition comme pour le
  squelette, coups au corps à corps des autres espèces, comportements
  des volants, creaking, gardien.
- Combat : butin (`loot_table.rs`), armure naturelle du wither et du dragon, chance de lâcher
  l'équipement pour les espèces sans `slot_drop_chance`, dégâts de chute.
- Interactions des joueurs (montures et leur inventaire, commerce, élevage, tonte, laisse, golems) : relevées sur BDS dans le
  chantier des entités, voir 07-ENTITY-SYSTEM.
- Projectiles sans gravité des autres tireurs (boules de feu, balles du shulker, charges du
  breeze) : réglages de l'ancien tir, jamais relevés sur BDS.

## Absent

- Patrouille de pillards : règle d’apparition sans `MobKind`, l’événement qui la lance n’est pas porté (voir
  18-MOB-AI).
- Caravane du lama de marchand ; objet d’une cage
  d’épreuve sinistre (`ominous_item_spawner`), avec les cages d’épreuve.
- PNJ sans dialogue ; coussin sans siège ni couleurs ; ruée directe du wither sous la moitié de sa vie (casse et
  dégâts de 0xbbbd200 à lire, voir 18-MOB-AI).
- Composants vanilla courants sans équivalent : `follow_parent`, `avoid_mob_type` (seul l'évocateur fuit, et
  seulement le joueur),
  `nearest_attackable_target` hors joueurs et villageois, `pickup_items`, `equip_item`, `flee_sun`, `stomp_turtle_egg`,
  `mount_pathing`.
- Hitbox en plusieurs parties pour les coups reçus (dragon, wither), portes dans la recherche
  de route.
- Œufs d'apparition sur une cage à monstres ou un générateur d'épreuve (BDS règle le générateur, mc-rs fait
  apparaître le mob).
- Bateau mené par le serveur (07-ENTITY-SYSTEM).

## Code dormant

Les 72 squelettes de mobs déclarés dans `main.rs` sans être appelés (un fichier par mob, ancienne orbe
d'expérience, ancien A\*, calculs de mouvement, frai de grenouille, trial spawner…) ont été supprimés le
2026-12-05, comme `mob_ai.rs` (ancien registre des mobs, doublon de `MobKind`) et `boss.rs` qui en
dépendait. Les peintures (`painting.rs`) et le porte-armure sont branchés depuis, mesurés contre BDS
(07-ENTITY-SYSTEM).
