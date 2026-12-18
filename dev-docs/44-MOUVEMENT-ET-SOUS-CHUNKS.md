# Mouvement tenu par le serveur et chargement par sous-chunks : relevé et cadrage

Deux paquets que BDS 1.26.70.3 envoie souvent et que mc-rs n'envoie pas : `CorrectPlayerMovePrediction` (161) et
`SubChunk` (174). Relevé du 16 décembre 2026 dans les relevés du banc de parité (`run/parity/results/*/bds_s2c.bin`,
57 suites), formats d'après le schéma Mojang du tag `v1.26.70`. Rien n'est codé : chacun est un chantier à part, à
mesurer contre BDS avant et après.

## CorrectPlayerMovePrediction

### Format

Schéma `CorrectPlayerMovePredictionPacketPayload` : type de prédiction (0 joueur, 1 véhicule), position corrigée,
élan corrigé, rotation et vitesse angulaire (véhicule seulement), au sol, et le tick corrigé, celui du
`PlayerAuthInput` du client auquel la correction répond. gophertunnel le lit dans le même ordre.

### Relevé sur BDS

378 corrections dans les relevés, toutes de type 0 (joueur), élan nul, position aux yeux ; 326 au sol, 52 en l'air.

- 300 suivent de moins de 100 ms un `MovePlayer` de téléportation (les `/tp` des harnais) : BDS place le joueur, puis
  corrige le premier `PlayerAuthInput` qui ne part pas de la nouvelle position. Les suites qui téléportent le plus en
  ont le plus (`panneaux` 102, `chunks` 18 pendant la mise en place).
- Après un `/tp` en hauteur, BDS fait tomber le joueur et le corrige pendant la chute (voir
  [`38-PARITE-BDS.md`](38-PARITE-BDS.md), « Ajouter un harnais ») : le bot finit 130 blocs plus bas chez
  BDS et reste en l'air chez mc-rs.
- Les autres suivent un recul ou un changement de situation : balle de shulker (`entites/source-shulker_bullet`, 18),
  charge de vent de la brise (5), explosion d'ancre de réapparition (`survie-regles/ancre-explose`, 5), passage
  dans le Nether (`survie-regles/lit-nether`, 6), eau qui s'étend sous le joueur (`survie-liquides/eau-etalee`, 5),
  perroquet posé sur l'épaule (`volants/perroquet-epaule`, 5).
- Monture : BDS mène le bateau et corrige en type 1 environ tous les six ticks (voir
  [`07-ENTITY-SYSTEM.md`](07-ENTITY-SYSTEM.md), « Position des montures : écart avec BDS »). Les relevés de ce document n'en
  contiennent pas, le banc ne conduisant pas de bateau.

Relevé du 17 décembre 2026 (75 suites) : le tick d'une correction de téléportation vaut toujours celui du `MovePlayer`
plus un. Au moment du `/tp`, BDS a reçu une entrée qu'il n'a pas encore traitée (deux dans un cas sur six) : c'est
elle qu'il corrige. Il ne corrige pas quand cette entrée est à moins de 0,5 bloc de la destination (0,44 laissé,
1,0 corrigé), le seuil `player-position-acceptance-threshold` de son `server.properties`. Après un changement de
dimension, il ignore les entrées jusqu'au `PlayerAction` 14 du client (DimensionChangeDone) et à l'arrivée du joueur,
puis corrige la première qui s'écarte du point d'arrivée, avec l'élan d'un tick de gravité depuis le repos
(−0,0784) ; par commande, sans `MovePlayer`. Au coucher, il corrige le joueur vers le lit (yeux au centre du bloc de
tête, 0,90625 au-dessus de sa base, sans élan) ; au réveil, à côté du lit (pieds 0,1 au-dessus du sol, même élan
d'un tick). Pendant une chute ou un recul que le client ne suit pas, les corrections se suivent à six ticks au moins
(`chunks`, `armes`, `sons-melee`).

### État de mc-rs

`StartGame` déclare le même réglage de mouvement que BDS (le harnais `connexion/startgame` passe ; historique de
40 ticks gardé par le client pour les corrections). Le serveur prend ensuite la position que le client donne dans
`PlayerAuthInput`, sans simuler le mouvement.

Depuis le 17 décembre 2026, il corrige le client comme BDS quand le serveur déplace lui-même le joueur
(`connection/corrections.rs`). Chaque cas se coupe dans la section `[movement]` de `server.toml` :

- téléportation (`correct_teleports`) : mc-rs traite chaque entrée à son arrivée, la dernière reçue tient le rôle de
  celle qui attend chez BDS. Le `MovePlayer` porte le tick d'avant, la correction le sien, sans élan, au-delà de
  `acceptance_threshold` (0,5) ;
- changement de dimension (`correct_dimension_changes`) : entrées ignorées jusqu'à DimensionChangeDone et
  l'arrivée, puis correction de la première qui s'écarte ; par commande, plus de `MovePlayer` « reset » ;
- lit (`correct_beds`) : corrections au coucher et au réveil, qui remplacent le `MovePlayer` du réveil.

Le tick des paquets liés au mouvement du joueur est celui du dernier `PlayerAuthInput` traité, comme le demande le
schéma (`PlayerInputTick`). Mesure : suite `mouvement`, 8 harnais sur 8 ; les harnais de chaque famille échouent
quand son réglage est coupé. Dans `panneaux`, 102 corrections chez BDS comme chez mc-rs. L'ancienne limite de montée
de 1,5 bloc par tick (`MovePlayer` « reset », absente de BDS) ne vaut plus pour un joueur mort : le bot qui
réapparaît envoyait une entrée au point de réapparition avant sa demande de réapparition, et mc-rs le renvoyait au
point de sa mort (`dimensions/mort-dans-le-nether`).

Chute après un `/tp` à 15 blocs au-dessus d'une plateforme chargée, essai du 17 décembre 2026 : quand une seule
entrée du bot attend au moment du `/tp`, BDS ne corrige pas sa chute, qui suit la même gravité. Quand deux entrées
attendent (une téléportation sur six), le bot tombe un tick après BDS : BDS le corrige 13 ticks après la
téléportation, puis toutes les six entrées, et sa première correction (vitesse −0,8731, 5,554 blocs de chute) n'est
pas sur la trajectoire de la gravité vanilla. Les 17 corrections de chute de la suite `chunks` sont ce cas, avec les
mêmes valeurs. Le résultat dépend du moment où le bot envoie ses entrées : pas de harnais pour l'instant, et mc-rs ne
corrige pas ce cas.

Reculs, relevés des 17 et 18 décembre 2026 (suite `reculs`, `harnesses/97-reculs.json`). Le bot du banc envoyait
une vitesse nulle dans chaque `PlayerAuthInput` ; il envoie désormais la sienne pendant une chute ou un recul (champ
« Pos Delta », vitesse prédite par le client selon le schéma Mojang), et BDS en tient compte : les corrections des
anciens relevés (88, dont `sons-melee` 29) ne décrivent pas un vrai client. Une étape `ignore_motion` fait ignorer
le recul au bot : BDS le corrige alors avec la trajectoire qu'il simule, ce qui la relève. Ce que fait BDS :

- il applique le recul au tick d'entrée qui suit le `Tick` du `SetActorMotion`, puis déplace sa copie du corps du
  joueur, un pas par `PlayerAuthInput`, avec la physique vanilla : collisions, frottement du sol (0,546 sur la
  pierre) au tick qui part du sol, 0,91 en l'air, y compris au tick de l'atterrissage, gravité après le
  déplacement ;
- il corrige le client (position, vitesse, état au sol, tick de l'entrée) quand son entrée s'écarte du corps de plus
  de 0,5 bloc à l'horizontale (un écart vertical de 0,4 au premier tick passe), ou quand le corps a atterri et que
  le client est encore en l'air ; au plus une correction toutes les 6 entrées ;
- une correction envoyée en l'air est suivie d'une autre 16 entrées plus tard si le client diffère encore ;
- hors des 6 entrées qui suivent une correction, il tire le corps vers la position du client de 0,005 bloc de vitesse
  au plus par entrée (au sol, le corps garde ainsi une vitesse de 0,006 vers le client).

Ce modèle redonne les 10 corrections relevées dans `reculs` (positions et vitesses au dix-millième), et les
corrections d'atterrissage de `sons-melee` quand le bot reçoit le recul un tick après BDS. Recul suivi par le bot :
la correction dépend du tick où son entrée croise le recul (réseau), aucun harnais ne la compare.

Depuis le 18 décembre 2026, mc-rs fait de même (`connection/knockback.rs`, réglage `[movement] correct_knockback`,
en marche) : le corps part au `SetActorMotion` envoyé au joueur (coup reçu, `set_motion` des charges de vent et des
explosions), avancé par la physique des mobs (`mob_physics::travel`, collisions comprises). La suite `reculs` passe
pour le coup de poing, de face et en diagonale. Les harnais de l'enchantement Recul échouent sur le recul lui-même :
mc-rs le calcule comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau), BDS envoie deux fois le recul
combiné, 0,2 + 0,46 × niveau à l'horizontale et 0,2 + 0,138 × niveau à la verticale, plafonné à 0,4 (relevé sur
les niveaux 1 et 2) ; c'est le calcul du coup (`player/world.rs`), les corrections suivent la même règle des deux
côtés. Le corps n'est plus suivi, et le client fait foi, quand le joueur marche ou saute pendant le recul, nage,
vole, plane, monte une entité ou entre dans l'eau ou la lave (`shortcut:` dans le code, jusqu'à la simulation des
entrées du joueur). Restent l'eau qui pousse le joueur (`survie-liquides`, 6 corrections), les effets (`effets` 4,
`nuages` 3) et les montures.

Montures, relevé du 18 décembre 2026 (suite `montures`, `harnesses/98-montures.json`). Une étape `drive` fait tenir
au bot assis les touches de déplacement, le bateau dans son `PlayerAuthInput` (`ClientPredictedVehicle`,
`VehicleRotation`), sans qu'il déplace le bateau ni qu'il suive le siège. BDS mène le bateau lui-même et corrige le
client en type 1 toutes les 6 entrées, avec la position et la vitesse du bateau (rotation et vitesse angulaire
nulles en ligne droite), tant que le client n'est pas sur le siège, même immobile : le bateau qui flotte monte et
descend de quelques millièmes par tick (199,92 à 200,00 sur une eau dont la surface est à 200). Touche avant tenue,
regard vers l'est : 0,27 bloc par tick au bout de 6 ticks, 0,350, 0,370, 0,377 puis 0,378 à 0,380 ; touche relâchée,
la vitesse est multipliée par 0,81 à chaque tick (0,378, 0,107, 0,030, 0,0085 de 6 en 6 ticks), ce qui donne avec
une poussée d'environ 0,072 par tick la vitesse de croisière relevée (0,072 / 0,19 = 0,379). En descendant, le joueur
reçoit une correction de type 0 (yeux à 200,621 pour un bateau relevé à 199,944 six ticks plus tôt), avec une
vitesse verticale de −0,005.

Points du relevé encore inexpliqués : la position corrigée est en z −0,72 alors que le bateau est invoqué en
z 0,5 (le joueur, téléporté en z 1,5 avant le clic, a peut-être poussé le bateau) ; la rotation renvoyée reste
(0, 0) alors que le bateau avance vers l'est (regard du bot à −90°) ; les rames (indices 13 et 14 de
`SetActorData`) et le décalage vertical entre le bateau et les yeux ne sont pas encore comparés. Paquets bruts :
`run/parity/results/montures/bds_s2c.bin` et `bds_c2s.bin`, à décoder avec `bds-capture decode -ids 161,41,27`.

mc-rs suit la position que le client prédit pour sa monture (`entity_interact/riding.rs`, `on_auth_input` et
`tick`) et n'envoie aucune correction de type 1 : les trois harnais échouent (écart connu).

Montures, ordre de travail décidé le 18 décembre 2026 :

1. Faire prédire le bateau au bot (`scripts/dev/bds_capture/drive.go`), comme le client : siège suivi, poussée des
   touches, frottement de l'eau (0,81 relevé, à recouper sur un relevé plus long), flottement, rotation par les
   touches gauche et droite, position du bateau envoyée dans `PlayerAuthInput`. Ajouter un harnais où le bot suit
   son siège : il dira si BDS corrige encore un client qui prédit juste, et avec quelle tolérance. Sans ce relevé,
   aucune correction côté serveur.
2. Simuler le bateau côté serveur à partir des entrées du joueur (poussée, eau, flottement, rotation, rames,
   collisions par `mob_physics`) et corriger en type 1 comme BDS, derrière un réglage `[movement]` coupé par défaut
   tant que la suite `montures` ne passe pas. Point de départ pour la physique, à vérifier sur les relevés : Nukkit
   `EntityBoat` (`onPlayerInput` : poussée 0,04 en avant, 0,005 en arrière ; rotation d'un degré par tick).
3. Ensuite seulement, la simulation des entrées du joueur à pied (liste ci-dessous, points 1 et 2), qui lèvera aussi
   les `shortcut:` de `connection/knockback.rs`.

### Travail à prévoir

1. Simuler le mouvement du joueur à partir de chaque `PlayerAuthInput` : touches, drapeaux (saut, accroupi, nage,
   vol plané), vitesse et effets, collisions avec les blocs autour, gravité, liquides, échelles. Le moteur des mobs
   (`mob_physics`) en couvre une partie.
2. Comparer, au même tick, la position simulée à celle du client, et corriger au-delà d'un écart à relever sur BDS
   (tolérance, tick renvoyé, position aux yeux).
3. Imposer côté serveur ce qui ne vient pas des touches : recul, explosion, monture (type 1). Téléportation,
   changement de dimension et lit : faits le 17 décembre 2026 (« État de mc-rs »).
4. Lire `ClientMovementPredictionSync` (322), que le vrai client envoie pour décrire son état de prédiction
   (drapeaux, boîte, vitesses, santé, faim) et que le bot du banc n'envoie pas.
5. Mesurer avec des harnais qui comparent les corrections (nombre, type, tick, position) dans les cas ci-dessus.

Le risque est connu : une simulation fausse renvoie sans cesse le joueur en arrière et rend le jeu injouable. Le
chantier doit donc garder la possibilité de couper la correction tant que chaque cas n'est pas mesuré.

## SubChunk

### Relevé sur BDS

Le banc fait calculer les chunks par le serveur (`client-side-chunk-generation-enabled=false`). BDS envoie alors
chaque colonne en `LevelChunk` « à la demande » : 0 sous-chunk, la limite de demande présente (de 9 à 12 dans la
suite `connexion` : le plus haut sous-chunk utile), cache de blobs désactivé, 1,2 Ko en moyenne (biomes et données
de la colonne). Le client répond par un `SubChunkRequest` (dimension, centre, 24 décalages, de y -4 à y 19) et BDS
renvoie un `SubChunk` par demande : pour chaque décalage, le résultat (`Success`, `SuccessAllAir`,
`LevelChunkDoesntExist`, `WrongDimension`, `PlayerDoesntExist`, `IndexOutOfBounds`), le sous-chunk sérialisé, la
carte des hauteurs (`NoData`, `HasData`, `AllTooHigh`, `AllTooLow`, `AllCopied`) et l'identifiant de blob quand le
cache sert.

Dans la suite `connexion` : 153 `LevelChunk`, 153 demandes et 153 `SubChunk` ; dans tous les relevés, 15 210 demandes
et autant de réponses. Le bot fait ses premières demandes juste après `PlayStatus` (apparition), et le premier
`SubChunk` arrive 110 ms plus tard.

Volume par colonne dans la suite `connexion` : 20,0 Ko chez BDS (1,2 Ko de `LevelChunk` et 18,8 Ko de `SubChunk`),
17,6 Ko chez mc-rs, qui met les 24 sous-chunks dans le `LevelChunk`. Le mode à la demande ne réduit donc pas le
volume ; il laisse le client choisir l'ordre et le moment des sous-chunks qu'il demande.

### État de mc-rs

Depuis le 17 décembre 2026, mc-rs envoie ses chunks comme BDS (réglage `[world] sub_chunk_requests`, en marche par
défaut ; coupé, chaque colonne part entière dans son `LevelChunk`, au format 8 sans indice) :

- `LevelChunk` sans sous-chunk : biomes et octet de bordure, limite égale au nombre de sous-chunks jusqu'au plus haut
  non vide (`connection/chunks.rs`, `request_mode_chunk`) ;
- réponse à chaque `SubChunkRequest` par un `SubChunk`, cache de blobs coupé : sous-chunk au format 9 (avec son
  indice) suivi du NBT réseau de ses tuiles, `SuccessAllAir` sans données pour un sous-chunk vide,
  `IndexOutOfBounds` hors des bornes de la dimension, `LevelChunkDoesntExist` pour une colonne qui n'est pas en
  mémoire ;
- carte des hauteurs : un bloc au-dessus du plus haut bloc qui arrête la lumière directe du ciel (l'herbe et les
  fleurs n'en font pas partie, l'eau oui), 16 au-dessus du sous-chunk, −1 au-dessous, « AllTooHigh » ou
  « AllTooLow » quand toutes les colonnes le sont ; carte de rendu à part quand elle diffère, calculée à travers
  l'eau (BDS la descend au fond), « AllCopied » sinon.

Format vérifié sur les octets de BDS (tests de `mc-rs-proto`, `packets/chunks.rs`). Dans la suite `connexion`, le bot
reçoit de mc-rs 113 `LevelChunk`, envoie 113 demandes et reçoit 113 `SubChunk` (BDS : 153 de chaque) ; limites de 8
à 12 (BDS : 9 à 12), mêmes types de cartes par hauteur. Restent hors mesure : la réponse à une demande d'une autre
dimension (`WrongDimension` pour chaque entrée, dragonfly répond par une liste vide) et la carte de rendu au-dessus de
la lave (`shortcut:` dans le code).

`bds-capture genbench` (mc-rs seul, trois passages de chaque mode en alternance, même binaire) :

| Épreuve | Colonnes entières | Sous-chunks à la demande |
|---|---|---|
| Arrivée : vue complète après la connexion | 5,8, 7,5 et 5,0 s | 5,3, 5,0 et 4,8 s |
| Vol en sprint : vue chargée en moyenne | 99 % | 99 % |
| Téléportation : 100 % de la vue | 4,3, 3,4 et 3,5 s | 4,8, 3,5 et 3,5 s |

Le chargement ne perd rien, d'où le réglage en marche par défaut. Non-régression : `connexion` 13 sur 13,
`panneaux` 42 sur 42, `chunks` avec ses trois écarts connus de génération. Le banc de charge (`bds-capture load`)
demande désormais lui aussi les sous-chunks, comme le vrai client.
