# Harnais de la fin de la connexion au banc de parité : résultats

Étape 2 du chantier « Paquets restants » : recettes débloquées par joueur (`UnlockedRecipes`), règles
`recipesUnlock` et `doLimitedCrafting`, attributs des mobs, métadonnées de l'`AddItemActor`, commandes annoncées.
Lancé par `bds-capture parity -only connexion,survie-outils,objets-au-sol,survie-sauvegarde/reconnexion,paquets-du-client -report dev-docs/inventaire/banc-fin-de-connexion.md`.
Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Paquets restants ».

`survie-sauvegarde/reconnexion` échoue sur la santé (BDS 14,11, mc-rs 15,11), écart connu décrit dans
[`banc-paquets-restes.md`](banc-paquets-restes.md), et sur la fin de l'effet Vitesse, que mc-rs retire dans la
fenêtre comparée et BDS après : la reconnexion des deux bots ne tombe plus sur les mêmes ticks depuis le verrou
Xbox. Ses recettes gardées sont conformes. La suite `entites`, jouée
en deux passes pour la non-régression des attributs des mobs, passe à 58 sur 58 (trois harnais tirent au hasard un
petit ou la taille du cube de soufre et ont réussi au second tirage).

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**41 harnais, 40 réussis, 1 échoués.**

### Suite `connexion`

Séquence de connexion et paquets de départ, monde neuf en survie. Fichier : `harnesses/01-connexion.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `paquets-de-connexion` | réseau | réussi |  |
| `startgame` | réseau | réussi |  |
| `item-registry` | réseau | réussi |  |
| `creative-content` | objets | réussi |  |
| `crafting-data` | objets | réussi |  |
| `biome-definitions` | génération | réussi |  |
| `commandes-disponibles` | commandes | réussi |  |
| `attributs-initiaux` | réseau | réussi |  |
| `capacites` | réseau | réussi |  |
| `liste-des-joueurs` | réseau | réussi |  |
| `inventaire-initial` | réseau | réussi |  |
| `metadonnees-joueur` | entités | réussi |  |
| `reglages-initiaux` | réseau | réussi |  |

### Suite `objets-au-sol`

Objets au sol en survie, sur une plateforme de pierre en y = 199 : objet jeté, drop d'un bloc cassé, ramassage. Fichier : `harnesses/10-objets-au-sol.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `jeter-objet` | objets | réussi |  |
| `ramasser-objet-jete` | objets | réussi |  |
| `drop-du-bloc-casse` | objets | réussi |  |

### Suite `survie-outils`

Partie de survie, premier chapitre : bûches cassées à la main, planches, établi, bâtons, pioche en bois, pierre, pioche en pierre, minerais de fer et de charbon, four, cuisson, pioche en fer. Le joueur reste en (0,5 ; 200 ; 0,5) sur une plateforme de pierre en y = 199 ; les blocs à casser sont posés au-dessus de sa tête (colonne x = 0, z = 0, y = 202 à 205) : leurs objets lui tombent dessus, dans un puits de verre (y = 202 à 206) qui les empêche de s'écarter, et sont ramassés sans qu'il bouge. Les bûches, la pierre et les minerais sont mis en place par commande, cassés à la main. Fichier : `harnesses/30-survie-outils.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `buche-main-nue` | survie | réussi |  |
| `planches` | artisanat | réussi |  |
| `etabli-et-batons` | artisanat | réussi |  |
| `pose-etabli` | survie | réussi |  |
| `pioche-en-bois` | artisanat | réussi |  |
| `pierre` | survie | réussi |  |
| `pioche-en-pierre` | artisanat | réussi |  |
| `minerais` | survie | réussi |  |
| `four` | postes | réussi |  |
| `pioche-en-fer` | artisanat | réussi |  |
| `regle-sans-deblocage` | artisanat | réussi |  |
| `regle-fabrication-limitee` | artisanat | réussi |  |
| `regle-sans-deblocage-fabrication` | artisanat | réussi |  |
| `regle-fabrication-limitee-seule` | artisanat | réussi |  |

### Suite `survie-sauvegarde`

Partie de survie, sixième chapitre : état du joueur et du monde conservé à la déconnexion puis à l'arrêt du serveur. Avant de partir, le joueur a un inventaire et une armure, 7 points de dégâts, de la faim, 5 niveaux d'XP, l'effet Vitesse, un point de réapparition en (3, 200, 3), un coffre rempli et un bloc posé. Fichier : `harnesses/35-survie-sauvegarde.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `reconnexion` | sauvegarde | **échoué** | attributs : [0].Value : BDS = 14.11199951171875, mc-rs = 15.11199951171875 (3 écarts) |

### Suite `paquets-du-client`

Paquets que le client envoie hors des gestes que le banc joue déjà (emote, enclume, réglages, choix de bloc ou d'entité, capacités, commande de réglage, permissions) et couleur donnée aux joueurs qui entrent : ce que le serveur répond. Fichier : `harnesses/85-paquets-du-client.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `emote` | réseau | réussi |  |
| `enclume` | réseau | réussi |  |
| `reglages-du-serveur` | réseau | réussi |  |
| `choix-de-bloc-creatif` | réseau | réussi |  |
| `choix-de-bloc-survie` | réseau | réussi |  |
| `choix-d-entite-creatif` | réseau | réussi |  |
| `capacite-demandee` | réseau | réussi |  |
| `commande-de-reglage` | réseau | réussi |  |
| `permissions-demandees` | réseau | réussi |  |
| `couleurs-des-joueurs` | réseau | réussi |  |

### Ajouts de mc-rs

Valeurs que mc-rs envoie en plus de BDS, voulues : elles ne font pas échouer le harnais.

#### `connexion/commandes-disponibles`

```text
AvailableCommands, commandes : {"Description":"Ban a player name","Flags":0,"Name":"ban","Overloads":[{"Chaining":false,"Parameters":[{"Name":"player","Optional":false,"Options":0,"Type":1048584},{"Name":"reason","Optional":true,"O… (249 car.)
AvailableCommands, commandes : {"Description":"Ban an IP address or online player IP","Flags":0,"Name":"ban-ip","Overloads":[{"Chaining":false,"Parameters":[{"Name":"target","Optional":false,"Options":0,"Type":1048632}]}],"Permissi… (211 car.)
AvailableCommands, commandes : {"Description":"Explain Rust memory management","Flags":0,"Name":"gc","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"List loaded plugins","Flags":0,"Name":"plugins","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Manage a boss bar (server-wide)","Flags":0,"Name":"boss","Overloads":[{"Chaining":false,"Parameters":[{"Name":"action","Optional":false,"Options":0,"Type":3145997},{"Name":"value","Opt… (263 car.)
AvailableCommands, commandes : {"Description":"Measure chunk generation while you explore","Flags":0,"Name":"genbench","Overloads":[{"Chaining":false,"Parameters":[{"Name":"action","Optional":false,"Options":0,"Type":3145989},{"Nam… (440 car.)
AvailableCommands, commandes : {"Description":"Menu Forge : ouvrir, lister ou recharger les menus exportés","Flags":0,"Name":"mf","Overloads":[{"Chaining":false,"Parameters":[{"Name":"action","Optional":false,"Options":0,"Type":314… (386 car.)
AvailableCommands, commandes : {"Description":"Open the hub menu or a specific UI panel","Flags":0,"Name":"menu","Overloads":[{"Chaining":false,"Parameters":[{"Name":"panel","Optional":true,"Options":0,"Type":3145991}]}],"Permissio… (210 car.)
AvailableCommands, commandes : {"Description":"Remove a player ban","Flags":0,"Name":"pardon","Overloads":[{"Chaining":false,"Parameters":[{"Name":"player","Optional":false,"Options":0,"Type":68157456}]}],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Remove an IP ban","Flags":0,"Name":"pardon-ip","Overloads":[{"Chaining":false,"Parameters":[{"Name":"ip","Optional":false,"Options":0,"Type":1048632}]}],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Show basic server status","Flags":0,"Name":"status","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Show current bans","Flags":0,"Name":"banlist","Overloads":[{"Chaining":false,"Parameters":[{"Name":"type","Optional":true,"Options":0,"Type":3145994}]}],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Show lightweight memory/debug info","Flags":0,"Name":"dumpmemory","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Show or change the default world gamemode","Flags":0,"Name":"defaultgamemode","Overloads":[{"Chaining":false,"Parameters":[{"Name":"gamemode","Optional":true,"Options":0,"Type":3145996… (225 car.)
AvailableCommands, commandes : {"Description":"Show server version","Flags":0,"Name":"version","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Show the time spent in each phase of the server tick","Flags":0,"Name":"timings","Overloads":[{"Chaining":false,"Parameters":[{"Name":"action","Optional":true,"Options":0,"Type":314598… (226 car.)
AvailableCommands, commandes : {"Description":"Show the world seed","Flags":0,"Name":"seed","Overloads":[],"PermissionLevel":1}
AvailableCommands, commandes : {"Description":"Teleport a player to a dimension","Flags":0,"Name":"dimension","Overloads":[{"Chaining":false,"Parameters":[{"Name":"dimension","Optional":false,"Options":0,"Type":3145995},{"Name":"pl… (273 car.)
AvailableCommands, commandes : {"Description":"Toggle a player ability","Flags":0,"Name":"ability","Overloads":[{"Chaining":false,"Parameters":[{"Name":"target","Optional":false,"Options":0,"Type":1048584},{"Name":"ability","Option… (322 car.)
```

### Détail des écarts

#### `survie-sauvegarde/reconnexion`

Déconnexion, 2 s, reconnexion : inventaire, armure, santé, faim, XP, effet et position retrouvés.

```text
attributs : [0].Value : BDS = 14.11199951171875, mc-rs = 15.11199951171875
MobEffect : (liste) : 0 élément(s) chez BDS, 1 chez mc-rs
MobEffect : [0] : seulement chez mc-rs : {"Amplifier":1,"EffectType":1,"Operation":2}
```

<!-- parity:fin -->
