# Suites du chantier « Paquets et séquence de connexion » au banc de parité : résultats

Rapport des suites `connexion` et `paquets-du-client`, lancées ensemble par
`bds-capture parity -only connexion,paquets-du-client`.

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**23 harnais, 21 réussis, 2 échoués.**

### Suite `connexion`

Séquence de connexion et paquets de départ, monde neuf en survie. Fichier : `harnesses/01-connexion.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `paquets-de-connexion` | réseau | **échoué** | Connexion : la séquence est celle de BDS jusqu'à l'entrée en jeu, sauf deux écarts. mc-rs n'envoie pas UnlockedRecipes, faute de déblocage des recettes par joueur ; il renvoie les attributs des mobs qu'il montre au joueur (UpdateAttributes après chaque AddActor), que BDS n'envoie pas pour les mobs vus à l'arrivée. ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus) (3 écarts) |
| `startgame` | réseau | réussi |  |
| `item-registry` | réseau | réussi |  |
| `creative-content` | objets | réussi |  |
| `crafting-data` | objets | réussi |  |
| `biome-definitions` | génération | réussi |  |
| `commandes-disponibles` | commandes | **échoué** | Choix assumé : mc-rs annonce les 82 commandes de BDS et 18 autres, de serveur (héritées de PMMP : ban, ban-ip, banlist, pardon, pardon-ip, defaultgamemode, seed, status, timings, version, plugins, gc, dumpmemory) ou propres à mc-rs (ability, boss, dimension, menu, mf). AvailableCommands, commandes : 82 valeur(s) chez BDS, 101 chez mc-rs (20 écarts) |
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

### Détail des écarts

#### `connexion/paquets-de-connexion`

Ordre des paquets de mise en place envoyés de la connexion au spawn, sans chunks ni entités, ni les paquets périodiques (SyncWorldClocks, CurrentStructureFeature) dont la place dépend de l'instant de la connexion.

Écart connu : Connexion : la séquence est celle de BDS jusqu'à l'entrée en jeu, sauf deux écarts. mc-rs n'envoie pas UnlockedRecipes, faute de déblocage des recettes par joueur ; il renvoie les attributs des mobs qu'il montre au joueur (UpdateAttributes après chaque AddActor), que BDS n'envoie pas pour les mobs vus à l'arrivée.

```text
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : en trop chez mc-rs : UpdateAttributes (après PlayStatus)
ordre des paquets (40 types suivis) : absent de mc-rs : UnlockedRecipes (après PlayStatus)
```

#### `connexion/commandes-disponibles`

Noms des commandes annoncées au client (AvailableCommands), pour un opérateur.

Écart connu : Choix assumé : mc-rs annonce les 82 commandes de BDS et 18 autres, de serveur (héritées de PMMP : ban, ban-ip, banlist, pardon, pardon-ip, defaultgamemode, seed, status, timings, version, plugins, gc, dumpmemory) ou propres à mc-rs (ability, boss, dimension, menu, mf).

```text
AvailableCommands, commandes : 82 valeur(s) chez BDS, 101 chez mc-rs
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ability"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ban"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"ban-ip"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"banlist"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"boss"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"defaultgamemode"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"dimension"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"dumpmemory"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"gc"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"genbench"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"menu"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"mf"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"pardon"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"pardon-ip"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"plugins"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"seed"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"status"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"timings"}
AvailableCommands, commandes : seulement chez mc-rs : {"Name":"version"}
```

<!-- parity:fin -->
