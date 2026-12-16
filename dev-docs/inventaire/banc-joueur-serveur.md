# Suites du chantier « Joueur et serveur » au banc de parité : résultats

Rapport des suites `joueur`, `commandes`, `administration`, `liste-autorisation`, `sans-triche` et
`membre-par-defaut`, lancées ensemble par
`bds-capture parity -only joueur,commandes,administration,liste-autorisation,sans-triche,membre-par-defaut`.
Méthode et écarts commentés : [`38-PARITE-BDS.md`](../38-PARITE-BDS.md), « Joueur et administration ».

<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->

**55 harnais, 54 réussis, 1 échoués.**

### Suite `commandes`

Commandes courantes lancées par le joueur (opérateur) : réponse au joueur et effet envoyé au client. Plateforme de pierre en y = 199 autour de (0, 0). Fichier : `harnesses/03-commandes.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `time-set` | commandes | réussi |  |
| `time-add` | commandes | réussi |  |
| `time-query` | commandes | réussi |  |
| `time-invalide` | commandes | réussi |  |
| `weather-rain` | commandes | réussi |  |
| `weather-thunder` | commandes | réussi |  |
| `weather-clear` | commandes | réussi |  |
| `gamemode-creative` | commandes | réussi |  |
| `gamemode-survival` | commandes | réussi |  |
| `gamemode-adventure` | commandes | réussi |  |
| `gamemode-spectator` | commandes | réussi |  |
| `gamemode-retour-survie` | commandes | réussi |  |
| `give` | commandes | réussi |  |
| `give-empile` | commandes | réussi |  |
| `clear` | commandes | **échoué** | Inventaire : après /clear, BDS vide la case du curseur (InventorySlot) puis renvoie tout l'inventaire, un InventoryContent par fenêtre (0, 119, 120, 124) ; mc-rs le renvoie aussi en entier, au format de PMMP (InventoryManager::syncAll : chaque fenêtre vidée puis renvoyée, curseur et grille de l'interface 124 par InventorySlot). synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début)) (8 écarts) |
| `clear-armure` | commandes | réussi |  |
| `tp` | commandes | réussi |  |
| `setblock` | commandes | réussi |  |
| `fill` | commandes | réussi |  |
| `summon` | commandes | réussi |  |
| `kill` | commandes | réussi |  |
| `effect` | commandes | réussi |  |
| `effect-clear` | commandes | réussi |  |
| `gamerule` | commandes | réussi |  |
| `gamerule-query` | commandes | réussi |  |
| `difficulty` | commandes | réussi |  |
| `xp` | commandes | réussi |  |
| `xp-niveaux` | commandes | réussi |  |
| `commande-inconnue` | commandes | réussi |  |

### Suite `joueur`

Attributs, faim, dégâts, mort et réapparition du joueur en survie, sur une plateforme en y = 199. Fichier : `harnesses/06-joueur.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `attributs-au-repos` | réseau | réussi |  |
| `faim-effet` | joueur | réussi |  |
| `degats` | joueur | réussi |  |
| `mort` | joueur | réussi |  |
| `reapparition` | joueur | réussi |  |

### Suite `administration`

Opérateurs, liste d'autorisation et expulsion : réponses aux commandes, paquets reçus par le joueur dont les droits changent, refus d'un joueur absent de la liste et déconnexion par /kick. Transport RakNet, qui accepte un second joueur hors ligne. Plateforme de pierre en y = 199 autour de (0, 0). Fichier : `harnesses/80-administration.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `op-deja-operateur` | serveur | réussi |  |
| `deop-console` | serveur | réussi |  |
| `commande-sans-droit` | serveur | réussi |  |
| `op-console` | serveur | réussi |  |
| `allowlist-par-le-joueur` | serveur | réussi |  |
| `allowlist-activee` | serveur | réussi |  |
| `allowlist-refus` | serveur | réussi |  |
| `allowlist-desactivee` | serveur | réussi |  |
| `kick-soi-meme` | serveur | réussi |  |
| `kick-absent` | serveur | réussi |  |
| `kick-console` | serveur | réussi |  |

### Suite `liste-autorisation`

Liste d'autorisation avec l'authentification Xbox exigée (online-mode de BDS, online_mode de mc-rs), réglée à la console (un opérateur n'a pas /allowlist) : activation, puis refus du joueur du banc, retiré de la liste, à sa reconnexion. Le bot ne revient pas : la suite se termine sur ce refus. Fichier : `harnesses/81-liste-autorisation.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `allowlist-activee` | serveur | réussi |  |
| `allowlist-retrait` | serveur | réussi |  |
| `allowlist-refus` | serveur | réussi |  |

### Suite `sans-triche`

Commandes de triche interdites (allow-cheats=false de BDS, allow_cheats = false de mc-rs), joueur opérateur : ce que la connexion annonce, puis une commande de triche et une commande permise. Fichier : `harnesses/82-sans-triche.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `startgame` | serveur | réussi |  |
| `capacites` | serveur | réussi |  |
| `commande-de-triche` | serveur | réussi |  |
| `commande-permise` | serveur | réussi |  |

### Suite `membre-par-defaut`

Permission par défaut d'un membre (default-player-permission-level=member de BDS, default_permission_level = "member" de mc-rs) : le joueur du banc n'est pas opérateur. Fichier : `harnesses/83-membre-par-defaut.json`.

| Harnais | Domaine | Résultat | Écart |
|---|---|---|---|
| `startgame` | serveur | réussi |  |
| `capacites` | serveur | réussi |  |
| `commande-sans-droit` | serveur | réussi |  |

### Détail des écarts

#### `commandes/clear`

Écart connu : Inventaire : après /clear, BDS vide la case du curseur (InventorySlot) puis renvoie tout l'inventaire, un InventoryContent par fenêtre (0, 119, 120, 124) ; mc-rs le renvoie aussi en entier, au format de PMMP (InventoryManager::syncAll : chaque fenêtre vidée puis renvoyée, curseur et grille de l'interface 124 par InventorySlot).

```text
synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début))
synchronisation de l'inventaire : en trop chez mc-rs : InventoryContent (après (début))
synchronisation de l'inventaire : absent de mc-rs : InventorySlot (après (début))
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
synchronisation de l'inventaire : en trop chez mc-rs : InventorySlot (après InventoryContent)
```

<!-- parity:fin -->
