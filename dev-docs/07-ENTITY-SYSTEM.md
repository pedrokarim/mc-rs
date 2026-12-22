# 07 – Entités

État des entités de mc-rs au 2026-12-06 et de leurs interactions avec les joueurs. L'ancien plan
d'un crate `mc-rs-entity` calqué sur la hiérarchie de classes de PocketMine-MP n'a jamais été
écrit et ne sert plus de référence. L'IA des mobs a sa propre documentation :
[`18-MOB-AI.md`](18-MOB-AI.md) et [`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md).

## Fichiers

Tout est dans `crates/mc-rs-server/src/`.

| Fichier | Rôle |
|---|---|
| `entity.rs` | `EntityBase` : identifiants, position, rotation, attributs, métadonnées, dimension, liens de monture envoyés dans AddActor ; `mob_attributes` donne les neuf attributs qu'envoie BDS 1.26.66.1 dans l'AddActor d'un mob |
| `mob_entities.rs` | `MobEntityManager` et `MobKind` : apparition, physique, IA, mort et butin, reproduction, broutage |
| `ai/` | capteurs, comportements, contrôleurs ; reproduction et nourriture tenue dans `ai/executor.rs` |
| `mob_metadata.rs` | métadonnées de l'AddActor d'un mob, d'après le modèle relevé sur BDS pour chaque type |
| `mob_equipment.rs` | équipement d'un mob : tirage dans la table `minecraft:equipment`, MobEquipment et MobArmourEquipment, objets lâchés à la mort |
| `entity_properties.rs` | propriétés d'entité (`client_sync`) : SyncActorProperty après StartGame, valeurs de chaque mob |
| `item_entities.rs` | objets au sol |
| `passive_entities.rs` | TNT amorcée, bloc qui tombe, orbes d'expérience, peintures |
| `painting.rs` | modèle des peintures porté de PMMP : motifs, boîte, place libre |
| `entity_storage/` | sauvegarde des entités avec le monde, au format de BDS ; NBT d'un mob dans `mob_storage.rs` |
| `entity_culling.rs` | diffusion des AddActor, mouvements et RemoveActor selon la distance |
| `entity_interact/` | interactions des joueurs avec les entités, détaillées plus bas |

Les modules dormants qui décrivaient montures, commerce, laisses, golems et étiquettes sans être
appelés (`boat.rs`, `minecart.rs`, `horse.rs`, `camel.rs`, `strider.rs`, `vehicles.rs`,
`villager.rs`, `trading*.rs`, `wandering_trader.rs`, `zombie_villager.rs`, `leads.rs`,
`name_tag.rs`, `iron_golem.rs`, `snow_golem.rs`, `golem_crafting.rs`, `breeding_items.rs`…) ont
été supprimés en décembre 2026, remplacés par `entity_interact/`. Les 72 squelettes de mobs du même
genre (un fichier par mob, ancienne orbe d'expérience, ancien A\*, calculs de mouvement) l'ont été
ensuite (voir [`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md)). L'ancien `armor_stand.rs` a été remplacé
par `entity_interact/armor_stand.rs`, et `painting.rs` porte maintenant le modèle des peintures de
PMMP (motifs, boîte, place libre) utilisé par `entity_interact/paintings.rs`.

## Interactions des joueurs (`entity_interact/`)

Les paquets arrivent dans `connection/` et sont mis en attente dans `PlayerLink`, par joueur :

- InventoryTransaction « utiliser un objet sur une entité » : clic droit (action 0) ou coup
  (action 1) ;
- Interact : survol (action 4, texte du bouton), sortie de véhicule (action 3), inventaire de la
  monture (action 6 qui vise une autre entité que le joueur) ;
- PlayerAuthInput : position prédite de la monture, saut et accroupissement ;
- clic sur un bloc avec un objet posable (bateau, wagonnet, porte-armure, peinture) ou citrouille
  qui complète un golem.

`server/peer_events.rs` appelle ensuite `process_player` avec un `Ctx`, qui donne accès aux connexions, aux mobs,
aux objets au sol et aux règles de jeu ; `tick` fait vivre ce qui dure (cœurs, laisses,
montures, vie des villageois, secousse des bateaux). Les formats des paquets ajoutés
(`SetActorLink`, `UpdateTrade`, actions d'Interact) sont dans `mc-rs-proto/src/packets/entity.rs`.

| Fichier | Contenu |
|---|---|
| `plan.rs` | décision d'un clic droit selon le mob et l'objet tenu ; la même décision donne le texte du bouton |
| `state.rs` | état d'un mob lié aux joueurs (propriétaire, selle, passagers, laisse, commerce), index des métadonnées, métadonnées initiales par espèce |
| `animals.rs` | nourrir, soigner, faire grandir, apprivoiser, assis et debout, tondre, traire, teindre, nommer, laisse, selle et coffre, naissances |
| `riding.rs` | monter, descendre, position de la monture, wagonnet sur rails, cheval qui se cabre |
| `trading.rs` | offres, écran, échange, expérience et niveaux, marchand ambulant |
| `villager_life.rs` | vie des villageois : villages (bornes, rattachement, migration), lits, cloches et postes de travail, métier, emploi du temps, sommeil, réapprovisionnement, Régénération de la montée de niveau |
| `objects.rs` | pose et casse des bateaux, wagonnets et porte-armures, véhicules détruits par des dégâts |
| `armor_stand.rs` | habillage du porte-armure, coup et casse |
| `paintings.rs` | pose, chute et casse des peintures, apparition selon la distance |
| `golems.rs` | golems de fer et de neige construits, golem de fer réparé au lingot |
| `entity_inventory.rs` | inventaire des chevaux, ânes, mulets et lamas (selle, armure de cheval, tapis, coffre), coffre du bateau et du wagonnet |

`Ctx::sync_mob(id, keys)` n'envoie que les index de métadonnées donnés, comme BDS, qui n'envoie
jamais tout l'état d'une entité pour un seul changement.

## Relevés sur BDS

Les formats et les effets viennent de captures de BDS 1.26.52.3 (protocole 2193) puis 1.26.66.1
(protocole 2225), faites par le bot `scripts/dev/bds_capture` (sous-commande `scenario`, voir son
README) qui joue le même scénario sur BDS et sur mc-rs. Le texte qui suit décrit ce que BDS envoie
et que mc-rs reproduit.

### Survol et bouton

Au survol, BDS envoie au joueur seul un SetActorData avec l'index 100 (texte, par exemple
`action.interact.ride.boat`, `action.interact.feed`, `action.interact.trade`,
`action.interact.shear`, `action.interact.leash`) et, depuis le protocole 2225, l'index 141 (octet)
à 1. Les deux repassent à `""` et 0 après l'action ou quand le regard quitte l'entité. Chaque
clic droit qui agit sur l'entité anime ensuite le bras du joueur (Animate, source `interact`),
montée comprise.
CloudburstProtocol appelle l'index 141 `UNKNOWN_141`.

### Montures

Montée : SetActorData du joueur avec les index de siège 56 à 60 (bateau : `[0, 1.02001, 0]`, 1, 90,
1, −90 ; cochon : `[0, 1.85001, 0]`, 0, 181, 0, 0 ; cheval : `[0, 2.3200102, −0.2]`), Animate,
LevelSoundEvent `mount` émis par la monture, SetActorLink type 1 pour le conducteur ou 2 pour un
passager, `rider_initiated` vrai. BDS ne touche pas aux drapeaux du joueur : le drapeau RIDING ne
part jamais, le client le déduit du lien. Descente : SetActorLink type 0, index 56 à 60 remis à
zéro. Un cheval sauvage s'apprivoise en le montant (ActorEvent 7 quand il accepte, il se cabre
sinon).

Coup sur un bateau : l'intégrité (index 1, 40 au départ) perd 10 et la secousse (index 11) passe à 9 ;
le premier SetActorData part au tick suivant avec l'intégrité déjà remontée d'un point (31, 9) et
le sens de la secousse (index 12, −1 puis +1 en alternance). L'intégrité remonte d'un point par tick
de jeu. En créatif, un coup suffit et rien ne tombe.

### Animaux

Nourrir : ActorEvent 57 (donnée : identifiant réseau de l'objet décalé de 16 bits), drapeau
IN_LOVE, ActorEvent 21 (cœurs) toutes les 0,8 s environ. Deux animaux de la même espèce en amour
marchent l'un vers l'autre (8 blocs au plus) ; à la naissance, AddActor du petit puis
LevelSoundEvent `born` avec `BabyMob` vrai, et des orbes d'expérience. Apprivoiser : ActorEvent 6
(échec) ou 7 (réussite), drapeau TAMED, index 5 (propriétaire) et 3 (collier, 14). Tondre : son
`shear`, laine au sol, drapeau SHEARED ; le mouton qui broute de l'herbe la retrouve. Laisse :
drapeau LEASHED, index 37 (porteur), sons `lead.leash` et `lead.unleash`, ActorEvent 63 au
détachement.

BDS envoie aussi des paquets Event (télémétrie et succès : nourrir, apprivoiser, naissance) que
mc-rs n'envoie pas.

### Commerce

À l'ouverture : UpdateTrade (fenêtre 2, type 15, `NewTradeUI` et `DemandBasedPrices` vrais, NBT
`Recipes` et `TierExpRequirements`), son `haggle`, index 68 du villageois (joueur en face). BDS
1.26.66.1 envoie toutes les offres du métier d'un coup (9 pour le maçon) ; le client verrouille
celles des niveaux suivants, et mc-rs refuse de les échanger.

Armurier (BDS 1.26.70.3, `vill3`, et quatre relevés de BDS 1.26.66.1) : 9 offres aussi. Le seau de lave
vient de l'ancien nom `minecraft:bucket:10` de la table (`r16_to_current_item_map.json` de BedrockData).
Les armures de diamant des niveaux 4 et 5 sont enchantées (`enchant_with_levels`, 5 à 19 niveaux) et
coûtent le prix de la table plus les niveaux tirés : 10 offres relevées, de 10 à 18 émeraudes de plus.
Un objet demandé dont la table écrit la valeur auxiliaire (`minecraft:coal:0`, `minecraft:bucket:10`)
part avec `Damage` 0, les autres avec 32767. Avant, mc-rs retirait ces trois offres et n'en envoyait
que 6.

Échange accepté (réponse de statut 0) : `Place` des ingrédients vers 47/4, puis `CraftRecipe(netId)`,
`Consume` des ingrédients et `Take` ou `Place` depuis la sortie créée (60/50). Ensuite orbes
d'expérience, son `haggle.yes` et index 103 du villageois (expérience). À la montée de niveau, index
101 et 103 au tick de l'échange, sans nouvel UpdateTrade (le client a déjà toutes les offres), puis
Régénération I de 10 s (index 131) environ 450 ms après la fermeture de l'écran, qu'il soit fermé 1 s
ou 30 s après l'échange, précédée de l'ActorEvent 23 (« villageois content ») quand le villageois a un
lit (vu trois fois, jamais sans lit). Les identifiants de demande du client sont impairs et négatifs.

Héros du village réduit le prix de la première pile chez les villageois et le marchand
ambulant. La remise est la partie entière de `prix × (0,30 + 0,0625 × amplificateur)`,
avec une remise minimale de 1 et un prix final d’au moins 1. Dans le relevé BDS
`cx-hero-prix-bds`, un fléchier demande 32 bâtons sans effet, puis 23, 21, 19, 15 et
3 sous les niveaux I, II, III, V et XI. Après retrait de l’effet, le prix revient à 32.

Le paquet `UpdateTrade` garde le prix d’origine dans `buyCountA` et transmet le prix
réduit dans `buyA.Count`. La seconde pile garde son prix. Le serveur fixe la remise
à l’ouverture et vérifie le paiement avec le prix affiché. Chez BDS, l’ajout de l’effet
pendant l’échange ne renvoie pas les offres (`cx-hero-cas-bds`).
Avec l’effet de niveau I, le paiement de 23 bâtons vide l’entrée et rend une émeraude
sur les deux serveurs (`cx-hero-payer-bds`, `cx-hero-payer-final`).

### Vie des villageois

Relevée sur BDS 1.26.66.1 (`vill1` à `vill11` : villageois invoqués sur un monde plat avec lits,
cloche, composteur ou haut fourneau, ou enfermés seuls pour mesurer la portée de la recherche), puis
rejouée sur mc-rs avec les mêmes scénarios (`villager_life.rs`).

- Recherche des points d'intérêt 3 à 5 s après l'apparition, puis toutes les 3 à 5 s
  (`minecraft:dweller`) ; après une prise, le point suivant vient en moins de 2 s. Le lit (pris par sa
  tête) d'abord ; cloche et poste de travail seulement avec un lit ; le plus proche d'abord, dans une
  boîte autour du bloc des pieds : 15 blocs à l'horizontale (pris à 15 et à (15, 15), pas à 16), 3 vers
  le haut (pas 4) et au moins 4 vers le bas.
- Prise : cinq particules « villageois content » (LevelEvent 2009, donnée 41) autour du villageois et
  cinq sur le bloc. Un sans-métier qui prend un poste reçoit le métier : index 2, 102 (à 4) et 68 ;
  quand il le reprend après l'avoir perdu, seul l'index 2 change.
- Poste ou lit cassé : cinq particules « villageois fâché » (donnée 40) au même tick. Le villageois qui
  n'a jamais commercé perd son métier (index 2 à 0) ; celui qui a commercé le garde et reprend un poste
  du même métier.
- Rythme des prises (BDS 1.26.70.3, `cx-lostbed`, `cx-deep`) : un passage du `dweller` a lieu deux ticks
  après l'apparition, puis toutes les 3 à 5 s. Les lits libres d'un village sont donnés toutes les
  10 ticks au premier habitant sans lit ; un villageois seul fonde le village au passage qui découvre le
  lit et n'en devient habitant qu'au passage suivant : un lit posé n'est jamais pris avant 3,5 s. Une perte ne
  relance pas le compte. Après une casse suivie d'un nouveau lit au même tick, BDS prend le lit en 4,05 à
  8,84 s (24 relevés, moyenne 5,58 s) et mc-rs en 3,83 à 7,85 s (moyenne 5,81 s). Un lit posé après 8 s
  sans lit est pris en 3,57 à 7,42 s chez BDS (14 relevés, moyenne 5,77 s) et en 4,23 à 8,15 s chez mc-rs
  (moyenne 5,94 s). Vers le bas, un lit est pris 4 blocs sous les pieds, jamais à 5, 6, 8, 12 ni 16.
- Villages (BDS 1.26.70.3, suite de parité `villages`) : un lit hors de portée de tout village en fonde un,
  borné à ± 32 blocs à l'horizontale et ± 12 en hauteur autour du lit, puis étendu jusqu'à chaque point
  pris. Un villageois rejoint le village dont les bornes sont à 64 blocs ou moins de lui, et parmi plusieurs
  celui dont le centre est le plus proche ; un point découvert à 64 blocs ou moins d'un village y entre. Un
  habitant qui trouve un village plus proche le rejoint et rend lit, cloche et poste ; loin de tout village,
  il garde le sien. Deux villages proches ne fusionnent pas. Le village disparaît avec son dernier lit, et
  ses habitants rendent cloche et poste sans perdre leur métier. Détails et relevés :
  [19-MOB-SYSTEM-ETAT-DES-LIEUX](19-MOB-SYSTEM-ETAT-DES-LIEUX.md), « Frontières des villages ».
- Poste de travail tiré au hasard parmi les postes libres découverts : BDS ne suit ni la distance, ni la
  position, ni l'ordre de pose. Deux passes identiques de `cx-jobs-a` donnent deux postes différents, et
  sur 20 tours à deux postes (`cx-jobs-pairs`), le plus éloigné est pris 14 fois.
- Emploi du temps de `villager_v2.json` (travail, rassemblement, maison, lit ; petit et simplet à part),
  avec le délai de `minecraft:scheduler` (0 à 10 s). Le villageois marche vers son poste, sa cloche ou
  son lit.
- Rassemblement (`minecraft:behavior.mingle`, BDS 1.26.70.3, `cx-mingle` et la suite de parité `rassemblement`) :
  un villageois du village marche vers la cloche et coupe sa marche à 7 blocs de son centre ; il glisse jusqu'à
  6,7 à 6,8 blocs et attend. Un villageois qui attend prend le plus proche des autres qui attendent à la même
  cloche et marche jusqu'à 2 blocs de lui (arrêt à 1,7 à 1,9 bloc) ; l'autre reste sur place et se tourne vers
  lui. Arrêts de 29,3 à 34,6 s auprès du partenaire (`duration` 30), promenade pendant le répit
  (`cooldown_time` 10), puis retour à la cloche. Le choix du partenaire ne repose que sur trois relevés.
- Coucher à moins de 1,6 bloc du lit : position au centre de la tête reculée de 0,625 vers le pied,
  0,6 au-dessus du bloc, lacet `direction × 90 + 180`, index 53 à 1, 54 à 0,3 et drapeau 76. Réveil
  au tick où l'emploi du temps quitte le lit : 0,5 au-dessus d'une case libre sur le côté de la tête,
  index 53 et 54 rendus.
- Réapprovisionnement à l'arrivée au poste au début d'une période de travail
  (`minecraft:behavior.work`, `on_arrival`) : huit échanges faits restent faits tant que le villageois
  reste au poste, ils sont rendus après un rassemblement puis un retour au travail.
- `/summon villager` sans événement tire l'apparence, un petit une fois sur vingt et le métier parmi
  quatorze ; `minecraft:become_<métier>` donne le métier.

### Zombification et guérison

Un villageois tué par un zombie, une momie, un noyé ou un zombie-villageois se relève en zombie-villageois
(jamais en facile, une fois sur deux en normal, toujours en difficile), deux ticks après sa mort. Pomme d'or
donnée à un zombie-villageois sous Faiblesse : tremblements, Force, son « remedy », puis villageois rendu au bout
de 180 à 300 s avec son métier et ses offres. Détails et mesures : 19-MOB-SYSTEM-ETAT-DES-LIEUX,
« Zombification et guérison des villageois » ; code : `zombification.rs`, `mob_vs_mob.rs`.

`/summon zombie_villager` suit `zombie_villager_v2.json` : petit 500 fois sur 10 000 sans événement, métier tiré
parmi quinze et apparence parmi six pour l'adulte, `minecraft:become_cleric` pour le prêtre,
`minecraft:entity_born` et `minecraft:as_baby` pour un petit. `/summon villager … minecraft:entity_born` donne un
petit.

### Golems

La citrouille qui complète un golem retire ses blocs (LevelEvent 2021, particules sans son, sur
chacun) avant l'AddActor du golem : colonne de deux blocs de neige, ou T de quatre blocs de fer
aux coins du bas vides.

### Inventaire des montures

Relevé sur BDS 1.26.66.1 (`horseinv2.json`, `llamainv.json`, `ownclick.json`). Le cavalier d'un
cheval ou d'un âne apprivoisé voit le bouton `action.interact.opencontainer` dès qu'il monte ;
mc-rs fait de même pour le mulet et le lama. L'inventaire s'ouvre par Interact 6 qui vise la monture ou par un clic sur elle
(suivi d'Animate, source `interact`). BDS n'envoie pas de ContainerOpen : UpdateEquip (fenêtre
suivante, type 12, taille 0, identifiant de la monture, cases d'équipement en NBT réseau), puis
InventoryContent de la fenêtre. Le cheval a 2 cases (selle, armure) ; l'âne et le mulet ont la
selle puis 15 cases de coffre, le lama le tapis puis 15 cases de coffre. Le NBT reprend le
composant `minecraft:equippable` de l'entité ; pour l'armure du cheval, BDS a envoyé les noms
modernes (`minecraft:iron_horse_armor`) dans un relevé et les anciens
(`minecraft:horsearmoriron`) dans un autre, mc-rs envoie les modernes.

Le client vise les cases d'équipement par le conteneur 27 et celles du coffre par le conteneur 7,
au numéro de la fenêtre. BDS refuse le conteneur 27 sur une case de coffre, et un objet que la case
n'accepte pas (une pomme sur la selle), avec le statut 55 ; mc-rs répond 1, son code d'erreur
unique. Armure ou tapis posé : MobArmourEquipment avec la case du corps, puis le son `armor` à
mi-hauteur de la monture ; retiré : MobArmourEquipment seul ; selle retirée : drapeaux de la
monture. Fermeture : ContainerClose type 247. Un clic avec une armure de cheval
(`action.interact.equiphorsearmor`) ou un tapis sur un lama (`action.interact.equipcarpet`) pose
la pièce : MobArmourEquipment, Animate, sons `armor` et `armor.equip_generic`. À la mort, la
monture lâche sa selle, son armure ou son tapis, son coffre et ce qu'il contient.

Écarts restants : après chaque déplacement dans la fenêtre, BDS renvoie aussi la case touchée
(InventorySlot de la fenêtre), ce que mc-rs ne fait pour aucun conteneur ; à la mort d'un cheval
armé ou d'un lama qui porte un tapis, BDS envoie deux MobArmourEquipment vides avant l'ActorEvent 3
(pas pour l'âne qui n'avait qu'un coffre), mc-rs aucun.

### Bateau et wagonnet à coffre

Relevé sur BDS 1.26.66.1 (`chestents.json` à `chestents5.json`, `killveh.json`). Le coffre a 27
cases, annoncées dans l'AddActor (index 44 : 34 pour le bateau, 10 pour le wagonnet ; index 45 :
27). Le passager du bateau voit le bouton `action.interact.opencontainer` et ouvre le coffre par
Interact 6 ou d'un clic ; le wagonnet s'ouvre d'un clic, sans y monter, et Interact 6 sur un
wagonnet non monté ouvre l'inventaire du joueur. BDS envoie ContainerOpen (type 0, identifiant de
l'entité, bloc de sa position réseau), puis InventoryContent ; le client vise les cases par le
conteneur 7.

Un véhicule détruit par des dégâts (`/kill`, `/damage`) disparaît sans animation de mort :
RemoveActor, puis son objet et le contenu de son coffre. Après `/kill`, le wagonnet rend son objet
et le bateau garde le sien. Cassé en créatif, le wagonnet à coffre rend son objet et son
contenu, le bateau à coffre seulement son contenu.

Écarts restants : posé sur la terre, le bateau de BDS est à y réseau −60,625 sur un sol à −60,
celui de mc-rs à −59,625, et le ContainerOpen du bateau nomme donc un bloc plus haut que celui de
BDS ; mc-rs envoie le RemoveActor d'un véhicule détruit un tick après ses objets.

### Peintures

Relevé sur BDS 1.26.66.1 (`objects2.json`). Pose : LevelEvent 1040 sur le bloc cliqué, AddPainting
(titre du motif avec la casse de Bedrock, `Pointer`, `BurningSkull`), puis SetActorData de 56 index,
sans drapeau. La peinture est placée et son motif tiré au sort comme dans PMMP (`getPaintingBB`,
plus grand motif qui tient). Coup : LevelEvent 1041 puis 2021 (particules des planches de chêne) au
centre, RemoveActor, objet lâché un bloc plus haut, sauf par un joueur en créatif. Mur retiré : la
peinture tombe à la vérification suivante, toutes les 100 ticks de jeu comme Java (105 ticks après la
pose dans le relevé).

### Porte-armure

Pose : LevelEvent 1063, AddActor, son `spawn`. Clic droit avec un objet : l'armure va à sa place,
la citrouille sculptée sur la tête, tout le reste (bouclier compris) dans la main ; sons
d'équipement de la matière (`armor.equip_iron`…), `armor.equip_generic` pour la citrouille et le
bouclier, aucun pour une épée. Chaque clic réussi envoie MobEquipment (main, puis main secondaire),
MobArmorEquipment, l'Animate du joueur (source « interact ») et le son `mob.armor_stand.place` au
centre du bloc. Clic à main nue (33 clics relevés, `standgrid.json`) : la hauteur du clic au-dessus
des pieds choisit la case, rien sous 0,1, pieds jusqu'à 0,55, jambes jusqu'à 0,9, main (ou torse si
la main est vide) jusqu'à 1,6, tête au-dessus ; une case vide ne rend rien et la main secondaire
n'est jamais prise. BDS lit la position du clic en coordonnées du monde.

Coup en survie : LevelEvent 1061, index 1 à −10, secousse (index 11) à 9 qui décroît d'un point par
tick. Un second coup dans les 5 ticks casse le porte-armure (2017, 1060, RemoveActor, objet puis
équipement lâchés) ; à 6 ticks ou plus, il ne fait que le secouer de nouveau (`standwin2.json`, huit
écarts de 300 à 380 ms). En créatif, un coup le retire sans rien lâcher.

## Sauvegarde avec le monde

Relevée sur quatre sauvegardes de BDS 1.26.66.1 (monde plat, entités invoquées puis monde arrêté ; mobs
apparus la nuit puis laissés à 2 000 blocs pour que leurs chunks se déchargent). Chaque acteur est enregistré sous
`actorprefix` suivi de 8 octets : le nombre de démarrages du monde puis un compteur du démarrage, en big-endian
(`00000001 00000017`). Son `UniqueID` vaut le compteur moins le démarrage décalé de 32 bits. Chaque chunk a une
entrée `digp` (index du chunk, dimension hors Overworld) qui liste ses acteurs, vide pour un chunk
sauvegardé sans entité.

Ce que BDS garde au déchargement d'un chunk : tous les mobs, invoqués (`Persistent` 1) ou apparus seuls
(`NaturalSpawn` 1, `Surface` 1, sans `Persistent`), les enfants d'un slime, les objets au sol, les orbes d'XP,
les flèches plantées, les bateaux, les wagonnets, les porte-armure et les peintures. `Pos` est la position
réseau (pieds + 0,375 pour un bateau, + 0,35 pour un wagonnet, + 0,125 pour un objet), centre du tableau pour
une peinture.

mc-rs écrit les mobs (équipement, effets, propriétaire, laisse, bébé et son âge, laine, couleur, variantes,
propriétés, offres du villageois), chevaux, ânes et lamas avec selle, armure, tapis et coffre, bateaux et
wagonnets avec leur coffre, porte-armure, objets au sol, peintures, orbes d'XP (`Age`, `experience value`),
flèches plantées (`StuckToBlockPos`), TNT amorcée (`Fuse`, `IsFuseLit`, `Pos` aux pieds + 0,49) et blocs qui
tombent (`FallingBlock`, `FallDistance`), au même endroit et avec les mêmes champs.
Ses chunks restent en mémoire : les entités sont écrites à chaque sauvegarde automatique et à l'arrêt, dans le
chunk de leurs pieds, et relues au chargement du chunk. Une entité relue prend un identifiant de la session et
une nouvelle entrée ; l'ancienne est effacée à la sauvegarde suivante. Les acteurs que mc-rs ne relit pas (types
sans `MobKind`) restent dans la liste de leur chunk.

Le joueur garde son `UniqueID` d'une session à l'autre, comme chez BDS : il est écrit dans sa sauvegarde
(`player_data`) et repris à la connexion. `OwnerNew` d'un animal apprivoisé et `LeasherID` d'un mob en laisse le
désignent ; relus, ils retrouvent leur joueur quand il se reconnecte, et la laisse reste attachée pendant son
absence. Une monture garde ses passagers dans `LinksTag` (`entityID`, `linkID`) ; à la relecture, chacun remonte
à sa place (bébé husk à 0,7 au-dessus d'un cochon sans selle, vache à −0,2 dans un bateau). Vérifié sur mc-rs
avec un bot authentifié : loup, vache en laisse et vache dans un bateau retrouvés après redémarrage. Les quatre
bases de BDS de ce relevé se relisent entières (37 acteurs sur 37).

Un mob du spawner naturel garde `NaturalSpawn` et peut disparaître une fois relu ; nommé, apprivoisé ou en
laisse, il reste (`MobState::persistent`). Un mob venu du passage souterrain n'a pas de `Surface` ; un mob
naturel qu'on nomme, ou qui a ramassé un objet, prend `Persistent` 1 à côté de `NaturalSpawn` (relevés sur BDS).

Tests : `cargo test -p mc-rs-server entity_storage`. Les 23 acteurs de
`entity_storage/testdata/bds_1_26_66_actors.nbt` viennent d'une sauvegarde de BDS ; une base entière de BDS se
relit avec `MCRS_BDS_DB=<copie>/db cargo test -p mc-rs-server -- --ignored bds_world_entities`.

## Position des montures : écart avec BDS

BDS mène le bateau côté serveur : il le déplace d'après les touches du joueur, envoie les index
d'aviron 13 et 14, et corrige toutes les 6 entrées par CorrectPlayerMovePrediction de type 1 un client
qui ne prédit pas le bateau comme lui ; un client qui le prédit juste n'est jamais corrigé (relevés du
18 décembre 2026, [`44-MOUVEMENT-ET-SOUS-CHUNKS.md`](44-MOUVEMENT-ET-SOUS-CHUNKS.md), « Montures »).
Dans un véhicule qu'il prédit (`ClientPredictedVehicle` présent), le client annonce la position du
véhicule dans `PlayerAuthInput` : mc-rs y place la monture et met les yeux du joueur sur son siège
(`riding::rider_eyes`). Sans ce champ, la position reçue est celle du joueur et la monture est placée
sous lui, siège retiré (position du joueur moins le siège tourné selon son lacet, avec 1.22001 de
hauteur de plus pour un joueur). Avec le réglage `[movement] simulate_boats` (coupé par défaut), mc-rs
mène le bateau comme BDS (`entity_interact/boat_motion.rs`) et corrige en type 1 : suite `montures`,
9 harnais sur 11, écarts restants dans la doc 44.

## Règles de jeu

| Règle | Effet |
|---|---|
| `doMobSpawning` | apparitions naturelles (`server/world_step.rs`) |
| `doMobLoot` | butin des mobs tués |
| `mobGriefing` | le mouton ne broute plus l'herbe, l'explosion du creeper ne casse plus de blocs |
| `doEntityDrops` | objet rendu à la casse d'un bateau, d'un wagonnet ou d'un porte-armure, laisse rendue |

## Raccourcis en place

Chacun porte un commentaire `shortcut:` dans le code :

- les cisailles ne s'usent pas ;
- le coffre d'un lama a 15 cases quelle que soit sa force ;
- les objets lâchés par un porte-armure cassé prennent la dispersion des objets au sol, pas celle
  de BDS ;
- après un clic sur le porte-armure, ou une armure de cheval ou un tapis posé d'un clic, BDS renvoie
  tout l'inventaire du joueur, mc-rs seulement la case tenue ;
- une TNT amorcée ou un bloc qui tombe relus ne sont montrés qu'aux joueurs déjà connectés ;
- tridents, boules de neige et autres projectiles en vol ne sont pas sauvegardés, et une flèche relue n'a
  plus de tireur ;
- pas de table d'offres pour le bibliothécaire, et les offres qui demandent enchantements, potions
  ou cartes d'exploration sont retirées ;
- les anciens seaux remplis (`bucket:N`) des tables de commerce ne sont pas traduits ;
- un villageois cherche seul ses lits, cloches et postes, au plus près : BDS les distribue par
  village (quatre villageois et quatre lits ne se répartissent pas de la même façon), et les prises à
  plusieurs ne suivent pas sa cadence (une toutes les 5 à 13 s pour huit villageois) ;
- délai entre deux prises tiré entre 1 et 30 ticks d'après trois relevés ;
- recherche limitée à 4 blocs sous les pieds, plus bas non relevé (fond du monde plat) ;
- lits, cloches et postes ne sont pas sauvegardés : un villageois relu les cherche de nouveau ;
- seuls les animaux passifs cherchent leur partenaire, pas le loup ni le lama.
- le villageois guéri porte les remises de guérison (clés 114 et 115), mais les prix de ses offres ne les
  appliquent pas : aucun villageois guéri n'a ouvert d'écran d'échange pendant la sonde de BDS ;
- les offres gardées par un zombie-villageois et une guérison en cours ne sont pas sauvegardées ;
- le petit zombie-villageois chevaucheur est invoqué sans monture ;
- le nombre de lits et de barreaux qui accélèrent la guérison est borné à 4 (rayon), non mesuré.

## Absent

- Wagonnets à entonnoir, à TNT et à bloc de commande.
- Paquets Event de BDS (télémétrie, succès).
- Bateau mené par le serveur comme sur BDS, si le suivi du client se révèle faux sur un vrai
  client.

## Vérifier

Tests unitaires : `cargo test -p mc-rs-server entity_interact` et `mob_entities`. Scénarios de
bot : voir `scripts/dev/bds_capture/README.md`. Le même script JSON se joue sur mc-rs
(`-network raknet -offline`) et sur une copie de BDS lancée par l'outil (`-exe`), puis
`decode` transforme les captures en JSON lisible pour les comparer paquet par paquet.
