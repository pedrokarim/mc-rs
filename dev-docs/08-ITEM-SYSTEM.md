# 08 – Objets : usage, projectiles, consommation

Ce document décrit ce que fait mc-rs quand un joueur se sert d'un objet, d'après le code de
`crates/mc-rs-server`. La référence est PocketMine-MP (`src/item/`, `src/entity/projectile/`,
`src/player/Player.php`) ; PMMP n'ayant ni arbalète, ni enchantements du trident, ni poussins d'œuf,
ces cas suivent dragonfly ou Allay, cités à chaque fois. Les relevés de BDS 1.26.66.1 (protocole 2225)
tranchent les détails visibles.

L'inventaire et les piles (`ItemStack`, emplacements, transactions) sont décrits dans
[`09-INVENTORY-SYSTEM.md`](09-INVENTORY-SYSTEM.md) et [`20-INVENTORY-ITEMS.md`](20-INVENTORY-ITEMS.md).

## Fichiers

| Fichier | Contenu |
|---|---|
| `player/items.rs` | Ce que fait chaque objet, sans accès à la connexion : `ItemUse`, nourriture et effets (`Consumable`), potions (`potion_effects`), objets lancés (`Throw`), temps de recharge, outils de pile (`item_name`, `stacks_with`, `max_stack`, `plain_stack`). |
| `connection/item_use.rs` | Les méthodes de `Player` de PMMP sur la connexion : `use_held_item`, `consume_held_item`, `release_held_item`, `tick_item_use`, arc, trident, arbalète. |
| `projectile/mod.rs` | Les projectiles en vol : mouvement, impact, effets, ramassage, diffusion aux joueurs. |
| `projectile/ray.rs` | Lancer de rayon (`VoxelRayTrace`, `AxisAlignedBB::calculateIntercept`) sur les boîtes de collision de BDS. |
| `projectile/cloud.rs` | Nuage d'une potion persistante (`AreaEffectCloud`). |
| `projectile/firework.rs` | Fusée d'artifice : vol, fusée accrochée en vol plané, explosion (dragonfly, Allay). |
| `projectile/fishing.rs` | Hameçon de la canne à pêche : vol, flottaison, touche, prise (Allay). |
| `data/block_collision.json` | Boîtes de collision de chaque état de la palette, écrites par `scripts/dev/build_block_collision.py` d'après le dump de BDS d'Allay. |
| `player/damage.rs`, `connection/health.rs` | Dégâts reçus, armure, totem, mort (voir plus bas). |

## Routes du client

Le client signale l'usage d'un objet par deux chemins, et les deux mènent aux mêmes méthodes :

- `InventoryTransaction` avec `UseItemTransactionData` (action `ClickAir`) ou `ReleaseItemTransactionData`
  (`Release`, `Consume`) ;
- `PlayerAuthInput` portant `ItemInteractionData` et le drapeau `PerformItemInteraction`, la route du client
  actuel.

`handle_click_air` choisit l'emplacement tenu puis appelle `use_held_item`, sauf si un usage est en cours :
dans ce cas le deuxième clic termine un repas (`consume_held_item`) ou charge une arbalète.
`handle_release_item` appelle `release_held_item`.

## Usage d'un objet (`Player::useHeldItem`)

`items::item_use(nom)` classe l'objet tenu :

| `ItemUse` | Objets | Clic dans le vide | Usage prolongé |
|---|---|---|---|
| `Consume` | nourriture, potions à boire, lait, ragoûts, fioles de miel | rien | oui, si le joueur peut manger (`StartCondition`) |
| `Wear(emplacement)` | armures, élytres | échange avec la pièce portée, son d'équipement | non |
| `Throw` | boule de neige, œuf, perle, fiole d'expérience, potions jetable et persistante | lance le projectile | non |
| `Bow` | arc | rien | oui, s'il y a une flèche ou en créatif |
| `Trident` | trident | rien | oui, s'il reste de la solidité |
| `Crossbow` | arbalète | tire si chargée | oui, si vide et qu'il y a de quoi la charger |
| `GoatHorn`, `Spyglass` | corne de chèvre, longue-vue | son de la corne | oui |
| `Firework` | fusée d'artifice | en vol plané : fusée accrochée au joueur | non |
| `FishingRod` | canne à pêche | lance l'hameçon, ou le ramène | non |

Un objet en temps de recharge (`ClientStartItemCooldown`, catégories de Mojang : `chorusfruit`,
`goat_horn`, `ender_pearl`) ne fait rien. Le résultat revient dans l'inventaire par
`return_items_from_action` : en survie la main est remplacée, les restes (bol, seau, fiole vide) vont dans
l'inventaire ou tombent au sol.

`tick_item_use` arrête l'usage quand l'emplacement ou l'objet tenu change, envoie l'animation de
consommation (`ActorEvent` 57) tous les 4 ticks et joue les sons de chargement de l'arbalète.

## Consommation

`consume_held_item` vérifie la durée (`Consumable::duration`, 32 ticks par défaut, 16 pour le varech
séché), applique nourriture et saturation, les effets (`consumption_effects`, potions par
`potion_effects`) et l'effet propre à l'objet (`OnConsume` : lait qui retire les effets, fruit de chorus
qui téléporte à 8 blocs, ragoût suspect, médecine). Le relevé de la pomme dorée sur mc-rs : animation
57 tous les 4 ticks, puis absorption 4, régénération II pendant 100 ticks, absorption pendant
2 400 ticks et rot.

## Projectiles

### Lancement

| Objet | Entité | Force | Gravité | Dégâts |
|---|---|---|---|---|
| boule de neige, œuf, perle | `snowball`, `egg`, `ender_pearl` | 1,5 | 0,03 | 0 |
| fiole d'expérience | `xp_bottle` | 0,7 | 0,07 | aucun coup |
| potion jetable, persistante | `splash_potion` (drapeau `LINGER`) | 0,5 | 0,05 | aucun coup |
| arc | `arrow` | `min((p² + 2p) / 3, 1) × 3`, p = ticks / 20 | 0,05 | `ceil(vitesse × ceil(2 + Puissance))` |
| trident | `thrown_trident` | même courbe × 2,4, après 14 ticks | 0,1 | 8 |
| arbalète | `arrow` (critique) | 5,25 (Allay) | 0,05 | 10 (Allay) |

Le projectile part des yeux (du torse, 0,1 plus bas, pour l'arbalète), dans le regard. L'arc tire
critique à pleine tension (dégâts + `rand(0, base / 2 + 1)`), Infinité rend la flèche non ramassable
hors créatif, Frappe ajoute un recul, Flamme met la flèche en feu 100 secondes. La perle a une recharge
de 20 ticks.

### Mouvement (`Entity::onUpdate`, `Projectile::move`)

`ProjectileManager::tick` est appelé à chaque tick serveur, avant la diffusion des paquets des joueurs
(`World::flush`) : il prend les projectiles lancés (`PlayerState::launched`), les annonce, puis tous les
5 ticks serveur fait un tick de jeu :

1. traînée puis gravité (`y = y × 0,99 − g`), composantes inférieures à 0,00001 annulées ;
2. lancer de rayon jusqu'au point d'arrivée : premier bloc dont une boîte de collision est traversée,
   puis l'entité la plus proche avant lui (boîte élargie de 0,3) ; le lanceur est épargné pendant
   5 ticks ;
3. impact (`onHit`, puis `onHitEntity` ou `onHitBlock`), sinon orientation recalculée depuis le
   mouvement ;
4. diffusion comme `Entity::updateMovement` : `MoveActorAbsolute` si la position bouge de plus de 0,01
   ou l'orientation de plus d'un degré, `SetActorMotion` si le mouvement change de plus de 0,05,
   `SetActorData` quand `NO_AI` bascule.

Un projectile dont le tronçon n'est pas chargé disparaît, comme un projectile tombé sous le monde.
La visibilité suit `entity_culling` : `AddActor` à l'entrée dans le champ de vue, `RemoveActor` à la
sortie.

### Impacts

| Projectile | Effet |
|---|---|
| flèche | son `bow.hit` ; plantée : `ActorEvent` 39 (données 7), ramassable, disparaît après 1 200 ticks |
| boule de neige | 6 × `LevelEvent` 2009, données 15 |
| œuf | 6 × 2009, données `(id de l'œuf << 16) \| 14` ; 1 chance sur 8 d'un poussin, puis 1 sur 32 d'en avoir 4 (Allay) |
| perle | `LevelEvent` 2013 et son 1018 au départ, téléportation au point d'impact, 1018 à l'arrivée, 5 de dégâts de chute |
| fiole d'expérience | `LevelEvent` 2002 (couleur par défaut), son `glass`, 3 à 11 points d'expérience |
| potion jetable | 2002 à la couleur mélangée des effets, 6 × 2009 (éclats de fiole), `glass` ; effets aux joueurs dans un rayon de 4, durée × 0,75 × (1 − distance / 4), pleine puissance sur la cible touchée |
| potion persistante | même particule, puis un nuage (`area_effect_cloud`) de rayon 3 qui rétrécit et applique les effets toutes les 10 ticks (durée / 4, effets instantanés à moitié) |
| potion d'eau | éteint le feu du bloc touché et de ses 4 voisins |
| trident | `item.trident.hit` ou `hit_ground`, reste planté et se ramasse ; Loyauté : retour vers le lanceur (Allay) |

La particule 2009 et sa donnée `objet << 16 | particule` viennent du relevé de BDS ; PMMP envoie une autre
forme. Les dégâts passent par `EntityDamageByChildEntityEvent` : la Force du lanceur s'ajoute, le
projectile en feu enflamme sa cible 5 secondes, le recul suit le sens du projectile.

### Ramassage

Une flèche ou un trident planté se ramasse quand la boîte du joueur, élargie de (1, 0,5, 1), le touche :
`TakeItemActor`, puis l'objet va en main secondaire (flèches déjà tenues) ou dans l'inventaire. Une flèche
`Creative` (Infinité, flèches de côté du Tir multiple) ne se ramasse pas en survie. Un trident lancé en
créatif disparaît sans être rendu : le joueur l'a gardé en main.

### Arbalète (dragonfly, Allay)

Le premier clic dans le vide commence le chargement ; le second, après 25 ticks (5 de moins par niveau
de Charge rapide, 10 au moins), prend une flèche (main secondaire, inventaire, offerte en créatif) et
l'écrit dans le tag `chargedItem` (`Name`, `Damage`, `Count`, format de dragonfly), puis envoie
`ActorEvent` 74 au joueur. Chargée, l'arbalète tire au clic suivant : une flèche, trois avec Tir
multiple (à ±10°, celles de côté ne se ramassent pas), usure d'un point, son `crossbow.shoot`.

### Trident

Loyauté (Allay) : après un coup ou un bloc, le trident revient vers les yeux du lanceur à 5 % de la
distance par niveau et par tick, à travers les blocs ; à moins de 1,5 bloc il est rendu dans
l'emplacement d'où il est parti (rien s'il y a déjà un trident), sinon dans l'inventaire. Lanceur parti
ou mort : le trident tombe au sol. Impulsion (Allay) : dans l'eau, le relâchement propulse le joueur à
1,5 + niveau dans son regard, et le trident reste en main.

## Bouclier (Allay)

PMMP n'a pas de bouclier. `connection/shield.rs` suit Allay : le bouclier est levé (drapeau
`BLOCKING`) quand le joueur se baisse avec un bouclier dans une main, sans recharge `shield` et sans
objet en usage. Un coup réductible par l'armure qui vient de devant (produit scalaire horizontal
strictement positif entre la direction de l'attaquant et le regard ; pour un projectile, l'opposé de
son mouvement) est paré : ni dégâts ni recul, son `item.shield.block`, l'attaquant recule (0,5 et 0,4).
À partir de 3 points de dégâts, le bouclier s'use de `(int) dégâts + 1`. Une hache en main de
l'attaquant ou un warden désactive le bouclier 100 ticks (`ClientStartItemCooldown`). Le totem passe
avant le bouclier.

## Élytres et fusées (dragonfly, Allay)

PMMP n'a ni vol plané ni fusée. Le client annonce le vol plané par `PlayerAuthInput` (drapeaux
`START_GLIDING`, `STOP_GLIDING`), que le serveur renvoie dans les métadonnées. `tick_gliding` suit
dragonfly : toutes les 20 ticks de vol, les élytres perdent un point de solidité (Solidité compte, rien
en créatif), et le vol s'arrête quand il leur en reste moins de 2. Pendant le vol, la distance de chute
revient à 1 tant que le joueur ne descend pas de plus de 0,5 bloc par tick.

`projectile/firework.rs` porte la fusée. Posée sur un bloc, elle part du point cliqué et monte seule
(vitesse horizontale × 1,15 et 0,04 de plus vers le haut à chaque tick). Lancée dans le vide pendant un
vol plané, elle reste accrochée aux pieds du joueur ; la propulsion revient au client, qui la lit dans
les métadonnées (clé 16 : compound `Fireworks` en NBT ; clé 18 : le porteur). Durée :
`(Flight + 1) × 10` ticks plus 0 à 11 au hasard. À la fin, `ActorEvent` 25 (particules), un son
`blast` ou `large.blast` par étoile et `twinkle` si elle scintille. Une fusée qui porte des étoiles fait
`(2 × étoiles + 5) × √((5 − d) / 5)` dégâts d'explosion aux êtres vivants à `d` blocs, jusqu'à 5, si aucun
bloc ne les sépare ; le message de mort est `death.attack.fireworks`.

## Pêche (Allay)

PMMP et dragonfly n'ont pas la pêche. `projectile/fishing.rs` suit Allay. La canne lance l'hameçon à 0,8
bloc par tick dans le regard, depuis 0,3 bloc sous les yeux, et s'use d'un point ; utilisée de nouveau,
elle le ramène. L'hameçon tombe comme un projectile, remonte vers la surface de l'eau et y flotte. Il
attend 100 à 600 ticks (100 de moins par niveau d'Appât, doublés à l'abri, × 0,8 sous la pluie), puis un
poisson approche en laissant un sillage (particule `WATER_WAKE`) et mord : `ActorEvent` 11, 13 et 14,
cinq bulles, l'hameçon plonge. Le joueur a 10 ticks pour ferrer ; sinon l'attente reprend, trois fois
plus longue. Ferrer pendant la touche lance la prise vers le joueur et dépose 1 à 6 points d'expérience.
La prise suit la table d'Allay : 5 % de trésors (+ 2,1 par niveau de Chance de la mer, − 2,1 par
niveau d'Appât, seulement en eau libre, sinon un déchet), 10 % de déchets (− 1,95 par niveau de l'un ou
de l'autre), des poissons pour le reste. L'hameçon accroche la première entité qu'il touche, la suit, et
la tire vers le joueur au moulinet ; la canne perd alors 3 points. Il disparaît à plus de 32 blocs du
joueur, à sa mort, dans une autre dimension et au bout d'une minute.

## Dégâts, armure, mort

`player/damage.rs` porte `EntityDamageEvent` et ses modificateurs (armure, enchantements d'armure,
Résistance, absorption, Force et Faiblesse, coup critique, totem, temps d'invulnérabilité),
`connection/health.rs` les applique au joueur : usure de l'armure, totem d'immortalité, mort,
message de mort (`death_message`, règle `showDeathMessages`), réapparition, régénération naturelle.

## Sommeil

Le lit (`block/families/ui.rs`, PMMP `Bed::onInteract`) couche le joueur dans sa tête, la nuit (13 000
à 23 000), à deux blocs au plus d'une moitié et si elle est libre ; sinon un message du jeu
(`tile.bed.noSleep`, `tooFar`, `occupied`). `connection/sleep.rs` porte `Player::sleepOn` et
`stopSleep` : lit occupé (le pied suit la tête au tick suivant), drapeau `SLEEP` et position du lit
dans les métadonnées, point de réapparition, animation de réveil. Le joueur se lève par le bouton du
client (PlayerAction `STOP_SLEEPING`), une téléportation ou sa déconnexion. `sleep.rs` porte le compte à
rebours du monde (60 ticks après chaque coucher, annulé par un réveil) puis `World::checkSleep` : la
nuit, si assez de joueurs de l'Overworld dorment, l'heure passe au matin et tout le monde se réveille.
PMMP exige tous les joueurs ; la règle `playersSleepingPercentage` suit Nukkit (spectateurs exclus, un
dormeur au moins).

## Raccourcis connus

`git grep -n 'shortcut:'` les liste. Pour les objets :

- `Block::onProjectileHit` (TNT allumée par une flèche enflammée, cible, cloche) attend un crochet des
  blocs ;
- les mobs ne reçoivent pas les effets des potions et ne prennent pas feu par une flèche enflammée ;
- l'Impulsion sous la pluie, l'attaque tournoyante, la Perforation et les fusées chargées dans
  l'arbalète ne sont pas portées ;
- les flèches à effet ne sont pas gérées (l'arc consomme une flèche normale) ;
- un projectile paré par un bouclier disparaît, il devrait rebondir ;
- un choc contre un mur en vol plané ne blesse pas ;
- la fusée libre traverse les blocs, et la clé 18 du porteur (un octet chez CloudburstProtocol et
  Allay, un long chez dragonfly) n'a pas été vérifiée sur un vrai client ;
- les trésors pêchés n'ont pas d'enchantement et le livre enchanté est un livre ordinaire, en attendant
  l'algorithme de la table d'enchantement.

Le lit n'explose pas hors de l'Overworld et l'indicateur des dormeurs (dragonfly, Allay) n'est pas
envoyé.

## Vérifier

- `cargo test -p mc-rs-server -- projectile:: items item_use sleep bed_` : physique, dégâts de flèche,
  couleur mélangée des potions, nuage, retour du trident, fusée (durée, montée, explosion), pêche
  (attente, prise, entité accrochée), classement des objets, lit et sommeil.
- `scripts/dev/bds_capture` (commande `scenario`, étapes `look`, `use_air`, `release`, `consume`, `use_block`,
  `player_action`) : le
  même scénario contre mc-rs et BDS, à décoder avec `decode`.
