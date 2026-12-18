# 08 – Plugins WASM : le cadre

Ce document fixe comment un plugin WASM est construit, chargé, appelé et limité. Chaque règle a une raison
écrite à côté ; une règle qu'on veut changer se change ici d'abord, avec sa nouvelle raison.

## Pile technique

| Élément | Choix | Raison |
|---|---|---|
| Moteur | `wasmtime` (Bytecode Alliance), compilateur Cranelift | le plus suivi des moteurs WASM en Rust, modèle de composants complet, limites de mémoire et interruption par époques |
| Format d'un plugin | composant WASM (modèle de composants), pas un module nu | interface typée (chaînes, listes, enregistrements, ressources) sans sérialisation écrite à la main |
| Contrat | fichiers WIT, paquet `mc-rs:plugin` versionné | le serveur et le kit de l'auteur sont générés depuis les mêmes fichiers ; une incompatibilité se voit au chargement, pas en jeu |
| Accès au système | WASI 0.2, capacités accordées une à une | un plugin n'a ni réseau ni fichiers tant que son manifeste ne les demande pas et que l'administrateur ne les accorde pas |
| Kit Rust | crate `mc-rs-plugin-sdk`, liaisons produites par `wit-bindgen`, cible `wasm32-wasip2` | l'auteur écrit du Rust ordinaire avec des macros, sans toucher au WIT |
| Écarté | Extism | ses mainteneurs ont écarté le modèle de composants ; contrat moins typé |

Référence à lire avant d'écrire le WIT : celui de Pumpkin (`crates/pumpkin-plugin-wit/v0.2/`, un fichier par
domaine : `world`, `entity`, `player`, `event`, `command`, `scheduler`, `forms`, `recipe`, `inventory`,
`bedrock-packets`…). Son API est sous licence MIT ou Apache-2.0 ; le reste de Pumpkin est sous GPLv3 et ne se
recopie pas.

## Paquet d'un plugin

Un dossier (ou une archive `.zip` du même dossier) dans `plugins/` :

```text
mon-plugin/
  plugin.toml        manifeste
  plugin.wasm        composant compilé
  behavior/          contenu au format des packs de comportement Bedrock (facultatif)
  resources/         fichiers du pack de ressources (facultatif)
  config.toml        configuration par défaut (facultatif)
```

Le manifeste `plugin.toml` :

| Clé | Rôle |
|---|---|
| `id` | identifiant à espace de noms, aussi préfixe de son contenu (`monplugin`) |
| `name`, `version`, `authors`, `description`, `website` | présentation |
| `api` | version du paquet WIT visée (`0.1`) |
| `depends`, `soft_depends`, `load_before` | ordre et dépendances, comme aujourd'hui |
| `permissions` | capacités demandées : `fs.data` (son dossier de données), `net.http`, `network.packets`, `world.generator`… |
| `enabled` | `false` pour le laisser de côté sans retirer son dossier |

Un plugin sans `plugin.wasm` est un plugin de contenu pur (objets, blocs, textures) : il est permis.

## Monde WIT

Le composant importe les interfaces du serveur et exporte ses points d'entrée.

Importé (fourni par mc-rs) : journal, configuration, ordonnanceur, monde et blocs, entités, joueurs, objets
et inventaires, commandes, formulaires et interfaces, sons et particules, tableau de scores, barres de boss,
recettes, données gardées, communication entre plugins, et pour les plugins qui en ont la permission :
paquets réseau, génération.

Exporté (fourni par le plugin) :

| Export | Appelé |
|---|---|
| `metadata` | au chargement, sans appel au serveur |
| `on-load` | une fois, pour enregistrer contenu, commandes, événements, composants |
| `on-enable`, `on-disable` | à l'activation et à l'arrêt |
| `handle-event(id, event)` | pour chaque événement auquel le plugin s'est abonné |
| `handle-command(id, sender, args)` | commande du plugin |
| `handle-task(id)` | tâche programmée |
| `handle-component(id, call)` | composant de bloc, d'objet ou d'entité (document 05) |
| `generate-chunk(id, context, buffer)` | générateur d'un monde (permission `world.generator`) |

Un abonnement donne un identifiant numérique ; le serveur n'appelle le plugin que pour les événements
auxquels il s'est abonné, et ne traduit pas un événement que personne n'écoute.

## Objets du jeu : des poignées

Un joueur, une entité, un monde, un inventaire passent la frontière comme des ressources WIT (des poignées),
pas comme des copies. Le plugin appelle `player.position()`, `entity.set-health(…)` ; le serveur vérifie à
chaque appel que la poignée est encore valide (joueur déconnecté, entité morte : erreur rendue, pas de
plantage). Un événement est prêté (`borrow`) pour la durée de l'appel et ne peut pas être gardé.

## Coût des appels

Traverser la frontière coûte plus qu'un appel Rust. Règles de l'API :

- des appels groupés pour les volumes : lire ou écrire une zone de blocs en un appel (`get-blocks(zone)`,
  `fill(zone, bloc)`), envoyer un même paquet à une liste de joueurs ;
- des identifiants numériques d'état de bloc pendant le tick, et des noms seulement à l'enregistrement ;
- pas d'appel par tick et par entité vers un plugin qui ne l'a pas demandé.

Le banc micro du document 02 donne les ordres de grandeur avant de figer ces règles.

## Exécution et limites

- Un `Store` par plugin. Les appels ont lieu sur la boucle principale, pendant le tick de jeu, dans l'ordre
  de chargement. Les appels sont synchrones : un tick est fini quand chaque plugin a rendu la main. (Pumpkin
  emploie les fonctions asynchrones du modèle de composants ; à réévaluer quand wasmtime les donnera pour
  stables.)
- Temps : interruption par époques de wasmtime. Chaque appel a une échéance ; un plugin qui la dépasse est
  interrompu, l'appel est abandonné et noté au journal. Après plusieurs dépassements (nombre réglable), le
  plugin est désactivé. Le budget par tick se fixe après le banc micro.
- Mémoire : `ResourceLimiter`, plafond par plugin réglable dans `server.toml`.
- Erreur (trap) dans un plugin : l'appel est abandonné, le serveur continue, le journal donne le plugin,
  l'export et le message.
- Générateurs : ils tournent sur les threads de chunks (`world/chunk_workers.rs`), un `Store` par thread,
  sans accès au monde vivant : ils reçoivent un contexte (graine, position, bruits fournis par le serveur) et
  remplissent un tampon de chunk.
- Travail long : découpé en tâches par l'ordonnanceur. Pas de threads dans un plugin.

## Compilation et démarrage

wasmtime compile le composant en code natif au chargement. Le résultat est mis en cache
(`Engine::precompile_component`) dans `run/plugin_cache/`, sous le hachage du `.wasm` et la version de
wasmtime, pour ne compiler qu'une fois. Une version de wasmtime changée vide le cache.

## Versions de l'API

- Le paquet WIT suit le versionnage sémantique. En 0.x, chaque mineur peut casser.
- Le serveur charge un plugin dont la version `api` est l'une de celles qu'il sert (la courante et la
  précédente une fois la 1.0 atteinte). Un plugin trop ancien ou trop récent est refusé avec un message qui
  donne les deux versions.
- Chaque version de l'API a son journal dans `dev-docs/plugins/`, et ses changements cassants sont
  annoncés dans le journal des versions de mc-rs ([`43-VERSIONS.md`](../43-VERSIONS.md)).

## Rechargement

`/plugins reload <id>` remplace l'instance d'un plugin dont seul le `.wasm` a changé : `on-disable` sur
l'ancienne, `on-load` et `on-enable` sur la nouvelle. L'état en mémoire est perdu ; ce qui doit survivre passe
par les données gardées. Un plugin dont le contenu (`behavior/`, `resources/`) a changé demande un
redémarrage, parce que les joueurs reçoivent le contenu à la connexion (document 03).

## Kit de l'auteur

- `mc-rs-plugin-sdk` : liaisons générées, macros (`#[plugin]`, `#[event]`, `#[command]`), types d'aide.
- Un modèle de plugin (dépôt ou `cargo generate`) qui se compile en une commande vers `wasm32-wasip2`.
- Les trois anciens exemples Lua réécrits en Rust : commandes et configuration, événements et zone protégée,
  zones de test.
- Tests : un hôte de test qui charge le `.wasm` contre un monde factice, pour les tests unitaires d'un
  plugin sans lancer le serveur.
- Documentation publique pour les auteurs, sur le site, en anglais et en français, générée en partie depuis
  les commentaires du WIT.

## Sécurité

- Aucune capacité par défaut. `fs.data` ouvre le seul dossier de données du plugin ; le reste du disque lui
  est invisible.
- `network.packets` (lire, bloquer ou envoyer des paquets) est la permission la plus forte ; elle s'affiche
  au démarrage pour chaque plugin qui l'a.
- Le serveur ne télécharge jamais de plugin lui-même. Un plugin est un dossier posé par l'administrateur.
