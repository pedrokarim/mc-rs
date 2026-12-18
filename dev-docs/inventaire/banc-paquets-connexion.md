# Suites du chantier « Paquets et séquence de connexion » au banc de parité : résultats

Rapport des suites `connexion` et `paquets-du-client`, lancées ensemble par
`bds-capture parity -only connexion,paquets-du-client`.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**23 harnais, 23 réussis, 0 échoués.**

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

<!-- parity:fin -->
