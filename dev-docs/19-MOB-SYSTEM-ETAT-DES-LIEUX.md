# 19 – Système de mobs : état des lieux

État au 2026-12-05, après l'audit de l'IA des mobs contre BDS 1.26.66.1. Ce document classe chaque partie du
système en trois groupes : ce qui a été mesuré contre BDS, ce qui existe dans le code sans mesure, ce qui manque.
L'ancien rapport (juillet 2026, établi par lecture du code) est remplacé : la plupart de ses constats ne
s'appliquent plus au code actuel.

Le fonctionnement est décrit dans [`18-MOB-AI.md`](18-MOB-AI.md), le suivi des chantiers et les chiffres avant
et après dans [`18-MOB-AI-PROGRESS.md`](18-MOB-AI-PROGRESS.md), les interactions des joueurs avec les entités
dans [`07-ENTITY-SYSTEM.md`](07-ENTITY-SYSTEM.md).

## Définition d'une mesure

Une valeur est mesurée quand elle vient d'une capture de BDS 1.26.66.1 faite par `bds-capture scenario` et
comparée à la capture du même scénario joué sur mc-rs (mêmes commandes, même graine), avec
`scripts/dev/mob_capture_report.py`. Un test unitaire qui vérifie mc-rs contre des octets ou des valeurs relevés
sur BDS compte aussi. Tout le reste est « non mesuré », même quand le code suit une définition de
bedrock-samples.

## Mesuré contre BDS

| Sujet | Résultat | Code |
|---|---|---|
| Cadence | IA, physique et envoi au tick de jeu (20 par seconde) | `main.rs`, `mob_entities.rs` |
| Marche au sol, démarrage, accélération en l'air | formules identiques, vitesses médianes à 12 % près (vache 1,66 contre 1,48 blocs/s ; zombie 2,06 contre 2,24 ; creeper 2,43 contre 2,67) | `mob_physics.rs` |
| Recul d'un coup de poing | trajectoire identique au centième de bloc près sur les cinq premiers ticks | `mob_physics.rs`, `mob_entities.rs` |
| Chute | mêmes incréments de vitesse que BDS | `mob_physics.rs` |
| Saut devant un mur d'un bloc | avant le contact, comme BDS | `mob_physics.rs`, `ai/controller.rs` |
| Marche franchie sans sauter | dalle (0,5) oui, six couches de neige (0,75) non | `mob_physics.rs` |
| Paquets de mouvement | un seul MoveActorDelta avec les composantes changées, aucun SetActorMotion, intervalle selon la distance | `mob_network.rs` |
| Regard au repos | la tête tourne pendant les pauses (`look_at_player`, `random_look_around`) : 35 paquets « regard seul » en 30 s contre 68 chez BDS, 0 avant | `ai/executor.rs`, `ai/controller.rs` |
| Attributs de l'AddActor | les neuf attributs de BDS, dans son ordre | `entity.rs` |
| Apparition naturelle | population présente proche de BDS (25 à 29 mobs la nuit contre 28 à 32), mêmes espèces ; renouvellement et répartition différents, voir ci-dessous | `mob_spawner.rs` |
| Disparition | après 30 s sans coup, une chance sur 800 par tick au-delà de 32 blocs, tout de suite au-delà de 44 ; animaux compris | `mob_entities.rs` |

## Écarts mesurés qui restent

- BDS envoie des SetActorData de propriétés d'entité (variantes de climat de la vache, du cochon, de la
  poule) et un UpdateAttributes à l'apparition ; mc-rs ne les envoie pas.
- BDS envoie MobEquipment et MobArmourEquipment pour chaque mob ; mc-rs non.
- La tête d'un mob de BDS saute parfois d'un coup après un silence (seuil d'envoi des angles non relevé) ;
  mc-rs envoie chaque changement.
- La nuit, en surface, mc-rs renouvelle ses mobs deux à trois fois plus que BDS (162 groupes contre 80 en dix
  minutes) ; les grottes donnent un tiers de groupes de moins ; aucun animal n'apparaît la nuit.

## Présent dans le code, non mesuré

- Nage et physique dans l'eau, mobs volants, glace et blocs collants, mobs plus larges qu'un bloc.
- Comportements : fuite (`panic`), nourriture tenue (`tempt`), reproduction (`breed`), tir à l'arc, mèche du
  creeper (durée et distance), cadence et portée des coups, comportements des volants, creaking, dragon,
  gardien.
- Combat : dégâts du joueur selon l'arme tenue, recul, mort, butin (`loot_table.rs`), orbes d'expérience
  (`passive_entities.rs`), feu au soleil, dégâts de chute.
- Interactions des joueurs (montures, commerce, élevage, tonte, laisse, golems) : relevées sur BDS dans le
  chantier des entités, voir 07-ENTITY-SYSTEM.
- Flèches et boules de feu (`arrow_entity.rs`), qui tournent encore au tick serveur.

## Absent

- Slimes et phantoms naturels (chunks à slime et insomnie non portés), baisse de la lumière par la pluie,
  huit règles d'apparition sans `MobKind` (voir 18-MOB-AI).
- Effets de statut sur les mobs : la guérison du villageois zombie (faiblesse puis pomme d'or) en dépend.
- Composants vanilla courants sans équivalent : `float`, `follow_parent`, `avoid_mob_type`,
  `nearest_attackable_target` hors joueurs, `pickup_items`, `equip_item`, `leap_at_target`, `flee_sun`,
  `stomp_turtle_egg`, `mount_pathing`.
- Collision entre entités, hitbox en plusieurs parties (dragon, wither), portes et escalade dans la recherche de
  route.
- Peintures, équipement du porte-armure, inventaire des chevaux et des lamas, bateau mené par le serveur
  (07-ENTITY-SYSTEM).

## Code dormant

Les 72 squelettes de mobs déclarés dans `main.rs` sans être appelés (un fichier par mob, ancienne orbe
d'expérience, ancien A\*, calculs de mouvement, frai de grenouille, trial spawner…) ont été supprimés le
2026-12-05. Restent dormants, portés de PMMP et gardés pour le chantier des entités : `painting.rs`,
`armor_stand.rs`, `sheep_color.rs`.
