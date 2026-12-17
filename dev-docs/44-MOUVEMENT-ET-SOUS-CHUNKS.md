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

Reculs, relevé du 17 décembre 2026 : 88 corrections de BDS suivent un `SetActorMotion` du joueur (`sons-melee` 29,
`cavalier` 28, `dragon` 13, `armes` 7, `survie-combat` 5, `bouclier` 4, `mobs-restes` 2). Elles ne suivent pas le
seuil de 0,5 bloc des téléportations : dans `sons-melee`, BDS corrige le bot à 0,32 bloc de son entrée (à
l'atterrissage) puis à 0,17 bloc (en l'air), et ne corrige pas l'écart de 0,57 bloc du premier tick du recul. Sa
trajectoire horizontale diffère de la physique vanilla que suit le bot (frottement 0,546 au sol au premier tick, puis
0,91 en l'air) : pour un recul de 0,40 bloc par tick, BDS parcourt 1,75 bloc en onze ticks, le bot 1,79, et la vitesse
de BDS à l'atterrissage est plus forte (0,131 avant le frottement du sol, 0,0714 après, la même à chaque
atterrissage relevé). Il faut donc relever sur BDS, par des harnais dédiés, le tick où il applique le recul, ses
frottements et sa règle de correction avant de simuler les reculs. Restent aussi l'eau qui pousse le joueur
(`survie-liquides`, 6 corrections) et les effets (`effets` 4, `nuages` 3), puis les montures, qui demandent la même
physique. Le client fait seul ses reculs et sa nage.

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
