# Harnais du chantier « Paquets restants » au banc de parité : résultats

Harnais où BDS 1.26.70.3 envoie les paquets ajoutés par le chantier, lancés ensemble par
`bds-capture parity -only objets/sur-bloc-compass,survie-combat/zombie-attaque,survie-sauvegarde/reconnexion,paquets-du-client/couleurs-des-joueurs -report dev-docs/inventaire/banc-paquets-restes.md`.
Chacun compare le paquet nouveau : `PositionTrackingDBServerBroadcast`, `SetLastHurtBy`, `SetPlayerInventoryOptions`
et `PlayerLocation` (type seulement). Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md),
« Paquets restants ».

`survie-sauvegarde/reconnexion` échoue sur la santé seulement (BDS 14,11, mc-rs 15,11, tolérance 0,3), aussi avec un
relevé de BDS refait (`-refresh-bds`) ; sa comparaison de `SetPlayerInventoryOptions` est conforme. Le même harnais
réussissait à 19 h 28, avant que le banc fasse passer les connexions Xbox l'une après l'autre (verrou de `dialXBL`) :
la reconnexion des deux bots n'a plus lieu au même moment, et la faim et la régénération ne tombent plus sur les
mêmes ticks. À reprendre avec la suite `survie-sauvegarde`.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**4 harnais, 3 réussis, 1 échoués.**

### Suite `survie-combat`

Partie de survie, quatrième chapitre : armure de fer enfilée, épée de fer, zombie puis squelette invoqués à quelques blocs du joueur, sur une plateforme bordée de verre (chez BDS, les flèches du squelette poussaient le joueur dans le vide). Dégâts infligés et reçus, recul, mort du mob. La partie se joue de nuit : au soleil, le zombie et le squelette brûlaient, et le nombre d'ActorEvent dépendait du tick où le feu tombait entre deux coups d'épée. Butin coupé (doMobLoot à faux) : la chair putréfiée, les os et les flèches tombent au hasard, et l'inventaire comparé en dépendait. L'IA des mobs (agent mobs) décide de leurs déplacements : seuls les effets des coups sont comparés. Fichier : `harnesses/33-survie-combat.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `zombie-attaque` | combat | réussi |  |

### Suite `survie-sauvegarde`

Partie de survie, sixième chapitre : état du joueur et du monde conservé à la déconnexion puis à l'arrêt du serveur. Avant de partir, le joueur a un inventaire et une armure, 7 points de dégâts, de la faim, 5 niveaux d'XP, l'effet Vitesse, un point de réapparition en (3, 200, 3), un coffre rempli et un bloc posé. Fichier : `harnesses/35-survie-sauvegarde.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `reconnexion` | sauvegarde | **échoué** | attributs : [0].Value : BDS = 14.11199951171875, mc-rs = 15.11199951171875 |

### Suite `objets`

Usage des objets qui ne sont ni des blocs ni des œufs d'apparition, classés dans dev-docs/inventaire/objets.toml : pile reçue par /give pour tous, puis ramassage ou geste de leur catégorie (repas, plantation, lancer, port, outil, coup, seau, pose, disque, teinture, usage sur une entité, sur un bloc ou dans le vide). Le joueur, en survie, reste en (0,5 ; 200 ; 0,5) sur un sol de pierre. Généré par scripts/dev/items_usage_suite.py. Fichier : `harnesses/75-objets.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `sur-bloc-compass` | objets | réussi |  |

### Suite `paquets-du-client`

Paquets que le client envoie hors des gestes que le banc joue déjà (emote, enclume, réglages, choix de bloc ou d'entité, capacités, commande de réglage, permissions) et couleur donnée aux joueurs qui entrent : ce que le serveur répond. Fichier : `harnesses/85-paquets-du-client.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `couleurs-des-joueurs` | réseau | réussi |  |

### Détail des écarts

#### `survie-sauvegarde/reconnexion`

Déconnexion, 2 s, reconnexion : inventaire, armure, santé, faim, XP, effet et position retrouvés.

```text
attributs : [0].Value : BDS = 14.11199951171875, mc-rs = 15.11199951171875
```

<!-- parity:fin -->
