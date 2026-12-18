# 05 – Changer le comportement du jeu

Un plugin change le jeu en réagissant à un événement, en attachant un composant à un contenu, en remplaçant
un système du jeu de base ou en interceptant le réseau, du plus léger au plus lourd.

## Événements

- Deux temps, comme la Script API : avant (`beforeEvents`, annulable, champs modifiables, appelé pendant le
  tick, sans droit de changer le monde) et après (`afterEvents`, en lecture, appelé après le changement).
  PocketMine-MP n'a qu'un temps avec des priorités ; les deux modèles se rejoignent si chaque événement
  « avant » garde un ordre fixe entre plugins.
- Ordre des plugins : ordre de chargement (`depend`, `loadbefore`), comme aujourd'hui. Un événement annulé
  n'est plus passé aux suivants.
- Couverture visée : celle de la Script API (joueurs, blocs, entités, objets, combat, explosions, météo,
  commandes, chat, chargement de chunks), plus ce que PocketMine-MP offre et que la Script API n'a pas
  (connexion avant login, paquets, transfert).
- Aujourd'hui : sept événements Lua (document 01).

## Composants

Un composant est un comportement attaché à un objet, un bloc ou une entité par son JSON. La Script API en
définit les points d'appel (`onPlayerInteract`, `onTick`, `onPlace`, `onPlayerBreak`, `onStepOn`,
`onRandomTick` pour un bloc ; `onUse`, `onUseOn`, `onConsume`, `onHitEntity`, `onMineBlock` pour un objet) et
le plugin les enregistre au démarrage. C'est la voie normale pour donner un comportement au contenu ajouté
(document 04), et la plus simple à mesurer contre BDS avec le même add-on.

## Remplacer un système du jeu de base

C'est ce qui distingue une plateforme d'un serveur avec des scripts. Pour qu'un plugin puisse changer le
combat, l'IA d'un mob, la pousse des cultures ou une commande, ces systèmes doivent être des entrées de
registre qu'on remplace, et non des branches de `match` :

| Système | Point de remplacement visé |
|---|---|
| Commandes | remplacer ou retirer une commande vanilla par son nom (le registre de `mc-rs-command` le permet presque déjà) |
| Comportement d'un bloc ou d'un objet vanilla | un composant de plugin remplace celui du jeu de base pour cet identifiant |
| IA d'un mob | les objectifs d'une entité vanilla viennent de son JSON ; un plugin fournit un autre JSON ou un objectif scripté |
| Génération | générateur et règles de décor choisis par monde (document 04) |
| Combat et dégâts | événements « avant » avec dégâts modifiables, puis formule remplaçable |
| Règles de jeu, modes | règles de jeu propres au plugin, mode de jeu entier piloté par script (mini-jeux) |
| Apparition des mobs | règles d'apparition (`spawn_rules/`) par plugin |

Le travail de fond est de faire passer le jeu de base par ces registres. Le banc mesure que rien ne change
tant qu'aucun plugin ne remplace rien ; la parité acquise sert de filet.

## Réseau

Un module propre à mc-rs (pas dans la Script API) donne : envoyer un paquet construit, lire ou bloquer un
paquet reçu, connaître la version et le transport du client, transférer un joueur vers un autre serveur.
Réservé aux plugins qui savent ce qu'ils font : un paquet mal formé déconnecte le client (écran « Block »).

## Exécution

- Les plugins s'exécutent sur la boucle principale, pendant le tick de jeu (20 par seconde), comme les
  scripts de BDS. Un plugin qui a du travail long le découpe (`system.runJob` de la Script API, générateurs
  JavaScript) ou le confie à une tâche asynchrone sans accès au monde.
- Limites par plugin : mémoire, temps par tick, interruption d'une boucle sans fin, avec un message clair
  dans le journal. Lua n'en a aucune aujourd'hui.
- Erreur dans un plugin : journalisée, l'appel est abandonné, le serveur continue.
- Permissions : un plugin déclare ce qu'il utilise (réseau, fichiers de son dossier, commandes) dans son
  manifeste ; le reste lui est refusé.
- Rechargement à chaud de la logique (scripts) sans redémarrer, quand aucun contenu n'a changé ; un contenu
  changé demande la reconnexion des joueurs (document 04).

## Interfaces

- Formulaires classiques : en place (Menu Forge, `ModalForm`).
- DDUI (2026) : `CustomForm` et `MessageBox` réactifs de `@minecraft/server-ui`, paquets
  `ClientboundDataDrivenUI*` et `*DataStore` ; Allay les gère déjà. À porter pour suivre la Script API.
- JSON UI : un plugin fournit ses écrans dans son pack de ressources, comme `mcrs_ui` aujourd'hui ; Menu Forge
  en est l'outil de dessin.
- HUD, titres, scores, barres de boss, caméra, brouillard : paquets du document 03, offerts par l'API.
