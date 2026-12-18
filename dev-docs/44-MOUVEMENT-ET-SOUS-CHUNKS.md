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
pour le coup de poing, de face et en diagonale, et pour l'enchantement Recul (5 harnais sur 5). BDS ajoute au recul
du coup, divisé par deux, un second recul de 0,46 par niveau à l'horizontale et de 0,138 par niveau à la verticale,
plafonné à 0,4 : (-0,66 ; 0,338) pour Recul I, (-1,12 ; 0,4) pour Recul II, envoyé deux fois. mc-rs le calculait
comme PMMP (second recul depuis l'arrêt, force 0,5 × niveau) ; il fait comme BDS depuis le 18 décembre 2026
(`damage::enchanted_knockback`). Le corps n'est plus suivi, et le client fait foi, quand le joueur marche ou saute pendant le recul, nage,
vole, plane, monte une entité ou entre dans l'eau ou la lave (`shortcut:` dans le code, jusqu'à la simulation des
entrées du joueur). Restent l'eau qui pousse le joueur (`survie-liquides`, 6 corrections), les effets (`effets` 4,
`nuages` 3) et les montures.

Montures, relevés du 18 décembre 2026 (suite `montures`, `harnesses/98-montures.json`). Une étape `drive` fait tenir
au bot assis les touches de déplacement, le bateau dans son `PlayerAuthInput` (drapeau `IsInClientPredictedVehicle`,
`ClientPredictedVehicle`, `VehicleRotation`). Sans `predict`, le bot ne déplace pas le bateau : BDS le mène lui-même
et corrige le client en type 1 toutes les 6 entrées, avec la position, la vitesse, la rotation et la vitesse angulaire
du bateau, même immobile. BDS envoie aussi au conducteur un `MoveActorDelta` du bateau à chaque tick où il bouge, ce
qui donne sa trajectoire tick par tick (`bds-capture decode -typed -ids 111,161`).

Ce que font les touches, relevé le 18 décembre 2026 sur une cinquantaine de harnais d'essai (le modèle les reproduit
tous à 0,0003 près, sauf un bateau qui touche le bord) :

- à chaque entrée, chaque rame avance d'un pas `tirage × 0,04125`, diminué de `signe × 0,001375` sauf à la première
  entrée où elle tire et toutes les 10 entrées ensuite. Ces pas sont les incréments de `ROW_TIME_LEFT` (13) et
  `ROW_TIME_RIGHT` (14) que BDS envoie par `SetActorData` à chaque tick ; une rame qui ne tire plus repart de 0 ;
- tirage des rames, le vecteur de déplacement borné à une longueur de 1 (x positif à gauche, z en avant) : la rame
  extérieure tire √(1 + x²) si z > 0, −0,15 si z < 0 et |x| si z = 0, la rame intérieure tire l'extérieure × (1 − |x|).
  L'intérieure est à gauche quand x et z sont de même signe, à droite sinon. Tout z positif compte entier : (0 ; 0,5)
  vaut (0 ; 1) ;
- rotation, en degrés par tick : ω = 0,81 ω − 27 × (droite − gauche), puis lacet + ω. Poussée = 0,9 × (gauche + droite)
  ; vitesse = 0,81 × vitesse + poussée le long du nouveau lacet (lacet 0, vers l'est ; le regard du joueur ne compte
  pas) ; position + vitesse. Quand les deux rames diffèrent et que la vitesse précédente est sous un seuil compris entre
  0,1105 et 0,112 (0,111 retenu), la rotation est multipliée par 1,6 et la poussée par 0,9 ;
- BDS ignore les drapeaux `PaddlingLeft` et `PaddlingRight` (46, 47). Avec un vecteur de déplacement nul, il prend les
  touches des drapeaux `Up` (10), `Down` (11), `Left` (12) et `Right` (13) ; sinon le vecteur compte en analogique ;
- une collision annule la vitesse sur l'axe bloqué ;
- hauteur : le bateau flotte entre 199,92 et 200,00 sur une eau dont la surface est à 200, une oscillation d'environ 126
  ticks à l'arrêt et de 12 ticks en croisière (composant `minecraft:buoyant` en `waves` dans `boat.json`, avec une
  probabilité de grosse vague : tirage au hasard). Pas de modèle.

Tolérance, relevée le même jour avec un bot qui prédit le bateau décalé d'un écart fixe :

- BDS reprend la position du client, axe par axe, quand elle est à moins de 0,0775 environ de la sienne (0,075 reprise à
  la première entrée, 0,08 non après un coup de rame). Un écart de 0,03 à 0,115 ne donne aucune correction ;
- au-delà d'une distance au carré de 0,5 (0,75 en x seul, 0,55 en x et en z), BDS corrige aussitôt, puis toutes les 6
  entrées ;
- entre les deux (0,13 à 0,7 en x seul, 0,45 en x et en z), BDS tire son bateau vers celui du client, d'environ 0,004 de
  vitesse par entrée, le reprend quand il en est assez près, et corrige 10 entrées après le début de l'écart, puis
  toutes les 16. Sous 0,115, la traction rejoint le client avant la correction ;
- les essais sur la hauteur n'ont rien donné : le bot reprenait sa hauteur dans les `MoveActorDelta`, ce qui annulait
  l'écart ;
- BDS corrige le conducteur qu'il annonce ou non un véhicule prédit : le harnais `monter` a 10 corrections sans le
  drapeau.

Le z −0,72 du premier relevé vient du joueur téléporté en z 1,5 juste à côté du bateau invoqué en z 0,5 : il le pousse,
et la poussée décroît elle aussi de 0,81 par tick. Le joueur est maintenant téléporté en z 2,5. En descendant, le joueur
reçoit une correction de type 0 (yeux à 200,621), avec une vitesse verticale de −0,005.

Avec `predict`, le bot mène le bateau comme le client, avec ce modèle (`scripts/dev/bds_capture/drive.go`, `boatTick`) :
hauteur reprise du dernier `MoveActorDelta` reçu, correction appliquée puis entrées rejouées depuis son tick (avec
l'état des rames de ce tick), prédiction gardée jusqu'à la disparition du bateau. Dans un véhicule qu'il prédit, le
client annonce dans le champ `Position` de `PlayerAuthInput` la position du véhicule, pas celle de ses yeux : un bot qui
annonce ses yeux à 1,02 (le décalage du siège envoyé par BDS), 1,42 ou 1,62 au-dessus du bateau est corrigé toutes les 6
entrées, un bot qui annonce le bateau ne l'est jamais. Les cinq harnais `suivre-*` (immobile, avant, arrière, virage,
avant et gauche) passent chez BDS sans aucune correction.

Les touches d'une étape `drive` durent un nombre d'entrées (20 par seconde) et, avec `sync`, partent 3 entrées après une
correction : les corrections, toutes les 6 entrées, tombent alors aux mêmes ticks de la conduite sur les deux serveurs.

mc-rs, depuis le 18 décembre 2026, avec le réglage `[movement] simulate_boats` (coupé par défaut) : le serveur mène le
bateau de son conducteur avec ce modèle (`entity_interact/boat_motion.rs`, appelé par `riding::tick` pour chaque
entrée), les collisions de `mob_physics` et la hauteur posée sur la surface de l'eau. Il reprend la position du client
axe par axe à 0,0775 près, la prend entière sous une distance au carré de 0,5 et corrige en type 1 au-delà, toutes les 6
entrées, avec la position, la vitesse, le lacet et la vitesse de rotation du bateau. Suite `montures` : 9 harnais sur 11
avec le réglage. Hauteur et vitesse verticale y sont comparées à 0,1 près, à cause des vagues ; le reste à 0,001 près.
Écarts restants, chacun en `shortcut:` dans le code :

- le seuil de reprise de BDS dépend du mouvement : 0,096 repris et 0,108 non au début d'un virage, un tick sur deux en
  marche arrière, alors qu'un bateau immobile ne reprend pas 0,08 (harnais `reculer` et `tourner`, écarts connus) ;
- la traction vers le client entre 0,0775 et √0,5 n'est pas faite : mc-rs prend la position du client ;
- les vagues : mc-rs pose le bateau sur la surface ;
- le joueur ne pousse pas le bateau et un bateau sans conducteur coule jusqu'au fond (pieds à 199, le fond du bassin).

Réglage coupé, mc-rs suit la position que le client prédit pour sa monture et n'envoie aucune correction de type 1. Une
entrée qui porte `ClientPredictedVehicle` donne la position du véhicule (le bateau n'est plus placé 1,02 bloc sous le
joueur), et les yeux du joueur sont replacés sur son siège (`riding::rider_eyes`).

Montures, ordre de travail décidé le 18 décembre 2026 :

1. Fait : le bot prédit le bateau (`scripts/dev/bds_capture/drive.go`) et BDS ne le corrige pas quand il prédit juste.
2. Fait : tolérance et formule de la rotation relevées, bateau mené par le serveur et corrigé en type 1, derrière
   `[movement] simulate_boats`. Le réglage reste coupé par défaut tant que les écarts ci-dessus restent ouverts.
3. Commencé le 18 décembre 2026 : la simulation des entrées du joueur à pied (paragraphe suivant).

Joueur à pied, relevés du 18 décembre 2026 (suite `marche`, `harnesses/96-marche.json`). Une étape `keys` fait tenir au
bot les touches de déplacement comme le client les envoie (`MoveVector`, drapeaux `Up`, `Down`, `Left`, `Right`, sprint
et saut), sans bouger : la position qu'il annonce reste celle où la dernière correction l'a mis, d'où il retombe comme
le client, et BDS révèle sa simulation du joueur par ses corrections de type 0. Avec `predict`, le bot marche lui-même
sur un sol plat comme le client. Ce que fait BDS, à chaque `PlayerAuthInput` :

- il avance sa copie du corps du joueur avec la physique vanilla : le vecteur analogique (`AnalogMoveVector`, le seul
  des trois vecteurs du paquet qu'il lit, même en mode souris), ramené à une longueur de 1, × 0,3 si le joueur est
  accroupi, × 0,98 × la vitesse de déplacement (0,1 ; × 1,3 en sprint) le long du lacet au sol, × 0,02 (0,026 en sprint)
  en l'air ; touche de saut tenue au sol, vitesse verticale de 0,42, et en sprint un élan de 0,2 vers l'avant ;
  collisions, gravité, frottement du sol (0,546 sur la pierre) ou de l'air (0,91) selon l'état au début de l'entrée. À
  vitesse établie, la marche fait 0,2159 bloc par tick et le sprint 0,2806 ;
- un axe à moins de 0,1 du client prend la coordonnée du client (un premier pas de 0,09975 est repris, un de 0,10007 ne l'est pas) ;
- au-delà d'une distance au carré de 0,5, le seuil `player-position-acceptance-threshold` de BDS, il corrige aussitôt,
  puis au plus toutes les 6 entrées ;
- un écart qui dure 10 entrées est corrigé ; un écart ne compte qu'à partir de 6 entrées après une correction, si bien
  qu'un écart qui reste est corrigé toutes les 16 entrées ;
- hors des 6 entrées qui suivent une correction, il tire le corps vers la position du client à l'entrée précédente, de
  0,005 de vitesse au plus par entrée, en hauteur comprise.

C'est la règle du bateau (« Montures ») et celle du recul (`knockback.rs`) : la traction de 0,005, les 6 entrées et la
relance à 16 entrées y étaient déjà. Ce modèle redonne au dix-millième les corrections de la marche, du sprint, du pas
de côté, de la diagonale, des touches tenues une à huit entrées et du saut tenu quand le bot retombe de lui-même après
chaque correction. Un bot qui marche comme le client n'est jamais corrigé.

Vecteurs et accroupi, relevés le même jour. Un vecteur analogique de 0,3 avec `MoveVector` et `RawMoveVector` à 1 fait
marcher le joueur au pas lent ; l'inverse le fait marcher au pas normal ; un vecteur analogique nul ne le fait pas
avancer. Accroupi, le facteur de 0,3 vient du serveur : avec `MoveVector` à 0,3 ou à 1 et le vecteur analogique à 1, BDS
donne les mêmes corrections qu'un joueur debout au vecteur analogique de 0,3, et un bot qui marche lui-même au pas
accroupi n'est jamais corrigé. La position annoncée par un client accroupi reste celle des yeux à 1,62 au-dessus des
pieds : un client accroupi immobile n'est pas corrigé.

Règles de BDS pas encore trouvées :

- sous un pas d'environ 0,07 bloc par entrée, BDS cesse de reprendre la position d'un client immobile au bout d'un
  nombre d'entrées qui dépend de la vitesse et de ce qui précède : depuis le repos, 17 entrées au vecteur 0,3 (accroupi
  ou non), 9 à 0,4, jamais à 0,15 ni à 0,2 ; après une correction, 14 ou 15 entrées à 0,3 (corrections aux entrées 27,
  51, 76, 100 et 124, trois passes identiques) et 7 à 0,4. Une pause de 11 entrées remet le compte à zéro, une pause de
  2 ou 4 entrées n'en efface qu'une partie. Ni une somme des distances reprises, ni un compteur qui décroît, ni un
  frottement à part sur les entrées reprises ne redonnent ces nombres. Un client qui marche lui-même n'est jamais
  concerné ;
- accroupi au bord d'un vide, BDS retient un client immobile : le corps s'arrête à x 21,2733 au bord d'un bloc qui finit
  à x 21, sa vitesse sur cet axe tombe à 0, et sans s'accroupir il passe le bord. Un client qui avance lui-même au-delà
  du bord est suivi et tombe : la reprise de sa position l'emporte.

mc-rs fait de même depuis le 18 décembre 2026 avec le réglage `[movement] simulate_players` (coupé par défaut,
`connection/player_motion.rs`, collisions de `mob_physics`). Le corps est replacé à la destination d'une téléportation,
et repart de la position du client quand le serveur a déplacé le joueur autrement (réapparition, dimension). Suite
`marche` : 16 harnais sur 18 avec le réglage, les deux autres sont les règles à trouver ci-dessus (harnais
`accroupi-immobile` et `accroupi-bord`).

Délai de réponse, mesuré le 18 décembre 2026 entre l'écriture d'une entrée par le bot et la réception de sa correction.
gophertunnel garde les paquets écrits et les envoie toutes les 50 ms (`FlushRate`), à une phase propre à chaque
connexion : le délai mesuré en dépend (BDS 35 à 52 ms, mc-rs 29 à 30 ms dans une passe, 20 à 30 ms et 51 ms dans une
autre). Avec un bot qui envoie toutes les millisecondes, mc-rs répond en 5 à 7 ms et BDS en 3 à 16 ms : rien à changer
dans le transport de mc-rs. Pendant une étape `keys`, le bot envoie son entrée aussitôt écrite, et la correction
l'atteint avant l'entrée suivante sur les deux serveurs ; ailleurs, les lots du bot ne changent pas (une commande et
l'entrée qui la précède partent ensemble). Écarts restants, chacun en `shortcut:` dans le code :

- un recul reste suivi par `knockback.rs`, la marche reprend après lui. Le corps commun reprend la hauteur du client, et
  la suite `reculs` dépend alors de la phase d'envoi du bot, dont les entrées n'y partent pas aussitôt ;
- mc-rs reprend toujours un client immobile qui avance lentement, et il suit le client accroupi au bord d'un vide ;
- le serveur suit le client en vol, en vol plané, en monture, sur les lianes du Nether et des grottes, dans une toile, sur le sable des âmes, au rebond sur le slime, contre le flanc du miel et près d'un
  chunk pas chargé : rien de cela n'est relevé.

Joueur dans l'eau et dans la lave, relevés du 18 décembre 2026 sur BDS 1.26.70.3 (bassins de 11 × 11 blocs et 10 de
profondeur ; l'étape `stay` empêche le bot de tomber comme dans l'air). Les vitesses sont celles de Java
(`LivingEntity.travel`). Dans l'eau : accélération de 0,02 × 0,98, frottement de 0,8 sur les trois axes, +0,04 par
entrée touche de saut tenue (sur le sol, seulement avec plus de 0,4 d'eau au-dessus des pieds ; sinon saut ordinaire),
puis −0,005 ; en pleine eau, 0,0784 par entrée en avant, montée de 0,135, chute qui tend vers −0,025. Dans la lave plus
profonde que 0,4 : frottement de 0,5 sur les trois axes, puis −0,02. Un bot qui nage lui-même avec ce modèle (étape
`keys` avec `predict` et `swim`) n'est corrigé par aucun des deux serveurs : en pleine eau en avant et de côté, en
montant, en coulant (même en partant les yeux hors de l'eau), en marchant sur le fond, et de même dans la lave.

mc-rs simule l'eau et la lave depuis le 18 décembre 2026, derrière le même réglage `simulate_players`. Un bloc d'eau ou
de lave, dans l'une ou l'autre couche, remplit son bloc jusqu'à (8 − déclin) / 9 ; le corps est dans le liquide quand il
en touche un dont la surface dépasse ses pieds. Suite `nage` (`harnesses/96-nage.json`) : 12 harnais sur 15. Les trois
autres sont des écarts connus, tous avec un bot immobile qui tient les touches :

- sur le fond, touche avant tenue, et à la surface sans touche, BDS reprend la position du client un temps puis le
  corrige (toutes les 16 entrées à la surface, pour un enfoncement de quelques millièmes) ; mc-rs le reprend toujours.
  C'est la règle de la marche lente ;
- touche de saut tenue depuis le fond, les deux serveurs corrigent toutes les 6 entrées aux mêmes vitesses, mais BDS
  commence une entrée plus tôt et ne reprend pas toujours le x du client pendant la montée.

Un écart touche la correction qui suit un `/tp` hors de la lave : BDS l'envoie avec `OnGround` faux, mc-rs avec l'état
du joueur avant la téléportation (vrai). Les harnais de lave comparent cette correction sans ce champ.

Nage en sprint, relevés du 18 décembre 2026 sur BDS 1.26.70.3. BDS fait nager un joueur qui court vers l'avant dans
l'eau sans attendre le `StartSwimming` du client : à la première entrée de sprint, il lève le drapeau `SWIMMING` (bit
57) et passe la hauteur de la boîte à 0,6 (métadonnée 54) ; il retire les deux, avec le sprint, à la première entrée
sans touche avant. De côté, le sprint ne compte pas. La nage suit `Player.travel` de Java : avant le mouvement, la
vitesse verticale fait 6 % du chemin vers la composante verticale du regard (8,5 % quand le regard descend de plus de
0,2), sauf pour un joueur qui regarde vers le haut, touche de saut relâchée, sans eau à 0,9 au-dessus des pieds ; le
frottement horizontal est de 0,9 et rien ne fait couler. Vitesses limites mesurées : 0,0966 à 30° vers le haut et 0,1675
à 60°, pour 0,0968 et 0,1676 par la formule.

mc-rs nage ainsi depuis le 18 décembre 2026, derrière `simulate_players`, et ne suit plus le client qui annonce
`StartSwimming`. L'étape `keys` du bot nage en sprint avec `predict`, `swim` et `sprint`, et son option `ground`
l'arrête au fond. Un bot qui nage ainsi n'est corrigé par aucun des deux serveurs : à plat, en plongée à 30°, 45° et
90°, et de côté, où il ne nage pas. Un bot qui marche au fond à la vitesse de la pierre reçoit de mc-rs les deux
premières corrections de BDS à la quatrième décimale ; BDS fait la troisième, selon le passage, à la 7e entrée comme
mc-rs ou à la 16e. Au fond, un nageur au regard droit (vitesse verticale nulle, sans contact) est au sol pour BDS : dans
un liquide, mc-rs garde au sol un corps qui y était et ne bouge pas verticalement. Sur une liane, BDS ne le fait pas.

La reprise de la hauteur a changé avec la nage. mc-rs reprend x et z du client axe par axe sous 0,1, et la hauteur
seulement quand l'écart en 3D est sous 0,1, comme dans la décision lue chez BDS : BDS ne ramène pas au fond un nageur
qui en monte alors que le client reste au fond, même quand y s'écarte de moins de 0,1, et au saut il reprend le x du
client quand y s'écarte de plus de 0,1. Les suites `marche`, `echelles`, `effets-mouvement`, `glace`, `slime-miel` et
`montures` gardent leurs résultats (relevés BDS refaits, les écarts de passage mis à part).

Suite `nage` : 18 harnais sur 24. Les montées à 30°, à 60° et en diagonale finissent par une redescente au fond à moins
de 0,1 par entrée, que BDS reprend un temps puis corrige : c'est la règle de la marche lente, comme pour les trois
écarts d'avant. La hauteur de 0,6 du nageur n'est pas relevée (mc-rs garde 1,8 et n'envoie pas la métadonnée de BDS), ni
le départ du fond regard vers le haut, où BDS monte moins vite que la formule.

Joueur sur une échelle et sur une liane, relevés du 18 décembre 2026 sur BDS 1.26.70.3 (échelle et liane contre un mur
de pierre de 16 blocs de haut). Un joueur sur un de ces blocs (bloc des pieds, comme `onClimbable` de Java) qui pousse
contre le mur monte de 0,2 par entrée : la correction porte une vitesse de 0,2, que BDS pose donc après la gravité,
alors que Java la pose avant (0,1176 par entrée). Sans touche, sa chute est limitée à 0,2 par entrée (vitesse corrigée
de (−0,2 − 0,08) × 0,98), sa vitesse horizontale à 0,15, et un joueur accroupi ne descend pas. L'échelle arrête le
joueur à 0,0125 de la position du client, et BDS garde cet écart sans reprendre le client sur cet axe : mc-rs ne reprend
plus un axe sur lequel un mur a arrêté le corps. Un bot qui grimpe lui-même avec ce modèle (étape `keys` avec `predict`
et `climb`) n'est corrigé par aucun des deux serveurs, en montant comme en redescendant.

mc-rs simule l'échelle et la liane depuis le 18 décembre 2026, derrière `simulate_players`. Suite `echelles`
(`harnesses/96-echelles.json`) : 8 harnais sur 9. Le neuvième est un écart connu : quand un client immobile lâche la
touche en haut de l'échelle, BDS le reprend un temps puis le laisse glisser (première correction 16 entrées après, puis
0,8336 de chute toutes les 6 ou 7 entrées), alors que mc-rs le corrige toutes les 6 entrées à 0,2 par entrée. C'est
encore la règle de la marche lente. Les lianes du Nether et des grottes, dont le mouvement diffère sur Bedrock, restent
suivies.

Joueur dans l'échafaudage, relevés du 18 décembre 2026 sur BDS 1.26.70.3 (tour d'un bloc de côté et de six de haut,
plancher d'échafaudage sur la pierre). BDS ne donne à l'échafaudage aucune boîte de collision propre (`collisionShape`
vide dans le relevé d'Allay) : le joueur s'y comporte comme dans Java. Il se tient sur le dessus d'un bloc d'échafaudage
dont il est au-dessus, sauf accroupi, et traverse ses côtés sans ralentir (0,1179 par entrée, comme sur la pierre), sans
la limite horizontale de 0,15 de l'échelle. Avec la touche de saut, il monte de 0,15 par entrée, vitesse que BDS pose
avant le déplacement et après la traction vers le client : la correction porte (0,15 − 0,08) × 0,98 = 0,0686, et le saut
depuis le sol n'a pas lieu. Accroupi, il descend de 0,15 par entrée dès la première, même debout sur le haut de la tour,
et la correction porte −0,15 × 0,98 = −0,147, sans la gravité. Sans touche, sa chute est limitée à 0,15 par entrée
jusqu'au dessus du bloc d'en dessous (correction de (−0,147 − 0,08) × 0,98 = −0,2225). Ces vitesses sont relevées avec
un bot qui descend lui-même deux fois plus vite que le serveur (option `descend` de l'étape `keys`), que les deux
serveurs corrigent toutes les 6 entrées à 0,9 de distance.

Pendant qu'un corps qui ne s'accroupit pas est au-dessus du haut d'un bloc d'échafaudage, BDS ne prend pas la hauteur
d'un client passé sous ce haut, même à moins de 0,1 : ce client se tiendrait dans la planche qui porte le corps. mc-rs
fait de même, et la marge de 1e-5 de Java pour « au-dessus » devient celle des positions en f32 de mc-rs (1e-3), sous
laquelle un joueur posé sur le haut passait au travers. Le bord d'un vide ne retient pas un joueur accroupi sur
l'échafaudage : BDS le fait descendre.

mc-rs simule l'échafaudage depuis le 18 décembre 2026, derrière `simulate_players`. Suite `echafaudage-mouvement`
(`harnesses/96-echafaudage-mouvement.json`) : 7 harnais sur 9. Les deux autres sont des écarts connus : un client
immobile qui descend accroupi est corrigé par BDS tous les 0,75 de hauteur et par mc-rs tous les 0,9, alors que les deux
le descendent de 0,15 par entrée ; c'est encore la règle d'un client immobile. Le joueur qui pousse contre un mur dans
l'échafaudage, le saut depuis le haut d'une tour et les blocs sans appui (forme du bas de Java) ne sont pas relevés.

Colonnes de bulles, relevés du 18 décembre 2026 sur BDS 1.26.70.3. La poussée vient du suivi d'un porte-armure
(`MoveActorDelta`) dans une colonne montante et dans une descendante : après le mouvement, chaque bloc de colonne que
touche la boîte (réduite de 1e-5 de chaque côté) agit une fois sur la vitesse verticale, après le frottement de l'eau
(0,8) et l'enfoncement. Une colonne montante ajoute 0,06 jusqu'à 0,7, et 0,1 jusqu'à 1,8 dans son bloc du sommet (de
l'air au-dessus) ; une descendante retire 0,03 jusqu'à −0,3, et jusqu'à −0,9 dans son bloc du sommet. Ce sont les
valeurs de `BubbleColumnBlock` de Java. Le porte-armure touche trois blocs de colonne à la fois (0,8 × v + 0,16 par
entrée en montant), le joueur deux ou trois selon sa hauteur. Pour le frottement, BDS traite la colonne comme une source
d'eau.

Une téléportation dans une colonne donne déjà au corps la poussée d'une entrée : BDS envoie la correction du `/tp` avec
une vitesse de 0,12 en montant (0,16 quand le corps touche le bloc du sommet), de −0,06 ou −0,09 en descendant. L'entrée
que le client envoie encore depuis son ancienne place après le `/tp` fait bouger le corps elle aussi : la correction
suivante arrive 6 mouvements plus loin, cette entrée comprise. mc-rs ignorait cette entrée ; il fait maintenant avancer
le corps sans lire sa position, où que mène la téléportation.

mc-rs simule les colonnes depuis le 18 décembre 2026, derrière `simulate_players`. Suite `bulles`
(`harnesses/96-bulles.json`, colonnes posées par `/fill` au-dessus de leur base) : 4 harnais sur 6. Les deux autres sont
des écarts connus, avec un bot immobile : quand le corps saute hors d'une colonne montante et retombe, BDS espace ses
corrections de 7 à 26 entrées et mc-rs de 6 ; au fond d'une colonne descendante, il envoie la dernière deux entrées plus
tard que mc-rs, avec un corps 0,009 au-dessus du sol. Les deux se reproduisent à l'identique d'un relevé à l'autre. Ne
sont pas relevés : un client qui bouge dans une colonne, et la formation des colonnes. mc-rs n'en forme aucune, BDS en
forme une en moins de 3 s au-dessus du sable des âmes ou du magma et la retire quand la base part ; ce travail revient
au chantier des ticks, des chunks et des liquides.

Une correction tombée dans les 5 entrées qui suivent une autre n'est pas envoyée par BDS, même celle d'un `/tp` (harnais
`echelle-monte`) ; mc-rs fait de même quand son corps simulé vient d'être corrigé.

Joueur sous un effet, relevés du 18 décembre 2026 sur BDS 1.26.70.3. Vitesse et lenteur passent par l'attribut de
vitesse, que mc-rs changeait déjà (× 1,2 et × 1,4 pour vitesse I et II, × 0,85 et × 0,55 pour lenteur I et III) : avec
la marche simulée, les corrections d'un bot immobile sont celles de BDS. Le saut amplifié est celui de Java (0,42 + 0,1
par niveau), comme le montrent les deux premières corrections du harnais `saut-2`. La lévitation et la chute lente
suivent aussi Java (`travelInAir`) : la vitesse verticale se rapproche à chaque entrée d'un cinquième de 0,05 par niveau,
sans gravité, et la gravité vaut 0,01 sous chute lente tant que le joueur ne monte pas, puis × 0,98. Un bot qui
monte ou tombe lui-même avec ce modèle (étape `keys` avec `predict` et `levitate` ou `slow_fall`) n'est corrigé par
aucun des deux serveurs.

Pour ces harnais, l'effet doit commencer avec les entrées du bot : après une étape `command`, le bot attend 300 ms sans
réponse, et BDS fait déjà léviter le joueur pendant ces 6 entrées. L'étape `keys` envoie donc la commande (`command`)
juste avant sa première entrée. Le bot reprend aussi la vitesse d'une correction reçue pendant une étape `predict`,
comme le vrai client.

Suite `effets-mouvement` (`harnesses/96-effets-mouvement.json`) : 8 harnais sur 10. Écarts connus :

- en lévitation, BDS reprend un temps un client immobile puis le corrige toutes les 16 entrées ; mc-rs le reprend
  toujours (règle de la marche lente) ;
- au saut II, touches tenues par un bot immobile, la troisième correction de BDS place le corps 0,35 plus haut que celle
  de mc-rs, à la même vitesse : la chute qui suit une correction en l'air n'est pas expliquée.

Joueur sur la glace, relevés du 18 décembre 2026 sur BDS 1.26.70.3 (bandes de glace, de glace compacte et de glace
bleue). Les corrections d'un bot immobile suivent la formule de Java : au sol, l'accélération des touches est multipliée
par 0,216 / g³ (g, le glissement du bloc sous le joueur) et la vitesse par g × 0,91 à chaque entrée. Entre deux
corrections, l'écart à la vitesse limite est divisé par 0,8918⁶ sur la glace et la glace compacte, par 0,9⁶ sur la glace
bleue, et les vitesses limites à la marche sont de 0,1854 et 0,1969. mc-rs simule ces blocs depuis le 18 décembre 2026
(glissement 0,98 de la glace, de la glace compacte et de la glace de givre, 0,989 de la glace bleue). L'étape `keys` du
bot a une option `slip`, le glissement du bloc sous lui : un bot qui marche ou court lui-même sur la glace, puis glisse
jusqu'à l'arrêt, n'est corrigé par aucun des deux serveurs.

Suite `glace` (`harnesses/96-glace.json`) : 4 harnais sur 6. Les deux autres sont un écart connu : BDS reprend un temps
le bot immobile qui démarre, puis le lâche, et sa première correction a une vitesse un peu différente de celle de mc-rs
(0,1166 contre 0,1180 sur la glace, 0,1213 contre 0,1202 sur la glace bleue). Les corrections suivantes ont les mêmes
paliers. C'est encore la règle de la marche lente.

Slime et miel, lus le 18 décembre 2026 dans BDS 1.26.52.3 pour Linux. Les deux blocs redéfinissent la même méthode,
appelée quand une entité marche dessus (entrée 117 de la table virtuelle, 0xcf28780 pour le slime, 0xc54eaf0 pour le
miel) : si l'entité n'est pas accroupie et que sa vitesse verticale est sous 0,1, vx et vz sont multipliés par 0,4 +
|vy| × 0,2. L'entrée 125 vaut 1 pour le slime et −1 pour le miel, sans doute le rebond. Au sol, vy vaut −0,0784, d'où un
facteur de 0,4157, posé après le frottement. Le glissement des deux blocs vaut 0,8 chez BDS : le miel donne à la marche
les mêmes corrections que le slime. Le saut sur le miel vaut 0,252 (0,42 × 0,6) : la première correction de BDS après un
saut, 0,252 plus haut à une vitesse de 0,1686, en est le premier tick.

mc-rs simule le slime et le miel depuis le 18 décembre 2026, derrière `simulate_players`. Un client qui marche dessus
avance de moins de 0,1 par entrée et les deux serveurs le reprennent à chaque entrée : le modèle ne se voit qu'avec un
client trop rapide. Un bot qui marche sur ces blocs à la vitesse de la pierre est corrigé par mc-rs comme par BDS, à la
quatrième décimale. L'étape `keys` du bot a une option `sticky` (glissement 0,8 et ralentissement du pas) : un bot qui
marche ou court ainsi n'est corrigé par aucun des deux serveurs. Le rebond sur le slime n'est pas relevé : les cycles de
BDS ne suivent ni le rebond de Java (vitesse verticale inversée à l'atterrissage) ni ses variantes, et l'appel de
l'entrée 125 n'est pas trouvé. mc-rs suit donc le client quand il se dit en l'air au-dessus du slime, et quand il touche
le flanc d'un bloc de miel, dont la glissade n'est pas relevée.

Suite `slime-miel` (`harnesses/96-slime-miel.json`) : 7 harnais sur 11. Écarts connus : les trois harnais d'un bot
immobile qui marche ou saute (règle de la marche lente), et la chute d'un bot immobile sur le slime, que BDS fait
rebondir.

Sable des âmes : ses quatre méthodes propres ne portent que sa forme (0,875 de haut) et la colonne de bulles. Son
ralentissement (0,0613 par entrée, 0,1179 sur la pierre, corrections toutes les 7 entrées) n'est pas dans sa table
virtuelle et n'est pas trouvé ; aucun facteur simple, sur la vitesse ou sur le déplacement, ne redonne à la fois la
vitesse et la distance de ses corrections. La toile n'est pas encore étudiée (une correction de BDS à x 1,512, vitesse
horizontale nulle). mc-rs suit toujours le client sur le sable des âmes et la toile.

Règle de correction de BDS, lue le 18 décembre 2026 dans BDS 1.26.52.3 pour Linux (noms de types Itanium, projet Ghidra
importé sans analyse, voir la doc 34). `ServerPlayerMovementCorrectionSystem` (tick par joueur 0x740b4e0) appelle la
décision de `ServerCorrectionPolicy` (table virtuelle 0xefc22c8, décision 0x71897a0, réglages copiés en 0x7182820). À
chaque entrée, avec d l'écart du client au corps et c un compteur :

- dans les 5 ticks après une correction : rien, c = 0 ;
- sinon, |d|² > 0,5, ou c ≥ 10 avec |d|² > 10⁻⁷ : correction ;
- sinon, hors des 20 ticks qui suivent un appel de l'entrée 4 de la table virtuelle (une téléportation, sans doute),
  |d|² ≥ 0,01 : la vitesse reçoit 0,005 vers le client et c augmente de 1 (en mode strict, correction tout de suite) ;
- sinon : le corps reprend le client, c = 0.

Avant cette décision, si un drapeau du joueur est levé et que |d|² ne dépasse pas un seuil propre au joueur, la position
du client est prise telle quelle ; l'auteur du drapeau n'est pas trouvé. Le modèle de mc-rs était juste sur 0,5, les 6
entrées, les 10 entrées d'un écart qui dure et la poussée de 0,005. BDS 1.26.70.3 ne suit pourtant pas cette version à
la lettre : au saut, il reprend le x du client alors que y s'écarte de plus de 0,1 (une reprise sur la distance en 3D
fait tomber la suite `marche` à 15 sur 18, mc-rs reprend donc x et z axe par axe, la hauteur sur la distance en 3D), et la marche lente (vecteur analogique 0,3 à
0,5, client immobile) est reprise un temps avant d'être lâchée, ce que la décision lue ne fait pas ; au vecteur 0,7,
elle donne les corrections de BDS à la décimale près. La règle de la marche lente est sans doute ailleurs, ou propre à
1.26.70.

### Travail à prévoir

1. Simuler le mouvement du joueur à partir de chaque `PlayerAuthInput` : touches, drapeaux (saut, accroupi, nage,
   vol plané), vitesse et effets, collisions avec les blocs autour, gravité, liquides, échelles. Commencé le
   18 décembre 2026 avec la marche, le sprint et le saut sur un sol plat (« Joueur à pied »).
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
