# 06 – Packs de ressources et add-ons Bedrock

## Le pack construit par le serveur

Aujourd'hui, mc-rs sert les dossiers de `resource_packs/` tels qu'ils sont
([`16-RESOURCE-PACK-PIPELINE.md`](../16-RESOURCE-PACK-PIPELINE.md)). Avec des plugins de contenu, le serveur
construit en plus un pack à chaque démarrage :

- les fichiers fournis par chaque plugin (textures, modèles, sons, animations, interfaces, langues) ;
- les tables générées à partir des registres : `item_texture.json`, `terrain_texture.json`, `blocks.json`,
  `sound_definitions.json`, fichiers de langue avec les noms des objets et blocs ajoutés ;
- un manifeste dont l'UUID reste le même d'un démarrage à l'autre, et une version qui change quand le
  contenu change, pour que le client garde son cache tant que rien n'a bougé.

dragonfly fait déjà ce travail pour ses objets et blocs personnalisés (`server/internal/packbuilder/` :
`items.go`, `blocks.go`, `lang.go`, `manifest.go`) : c'est la référence à lire avant d'écrire le nôtre.

Questions à régler :

- un pack par plugin ou un pack fusionné (ordre de priorité des fichiers en conflit, taille, cache) ;
- envoi par le serveur (morceaux, lent pour un gros pack) ou par adresse HTTP (`ResourcePacksInfo` accepte
  une URL de CDN, à vérifier en 1.26.70) ;
- chiffrement des packs (clé de contenu envoyée au client) pour qu'un pack ne soit pas récupéré tel quel ;
  mc-rs sait déjà déchiffrer (outil `decrypt_pack`), le chiffrement à l'envoi est à faire ;
- refus du pack par le joueur : `must_accept` du document 16, ou contenu dégradé.

## Charger un add-on Bedrock

Un add-on publié pour Bedrock (`.mcaddon`, ou deux `.mcpack`) contient un pack de comportement et un pack de
ressources. mc-rs le charge ainsi :

| Partie de l'add-on | Qui s'en sert |
|---|---|
| Pack de ressources | envoyé au client tel quel, ou fusionné dans le pack du serveur |
| `items/`, `blocks/`, `entities/` | registres de mc-rs (document 04) |
| `recipes/`, `loot_tables/`, `trading/`, `spawn_rules/` | lus comme les fichiers vanilla |
| `feature_rules/`, `features/`, `biomes/`, `structures/` | génération (document 04) |
| `functions/*.mcfunction` | exécutées par le moteur de commandes |
| `scripts/` (JavaScript, Script API) | non exécutés, signalés au chargement : JavaScript sera le deuxième langage, beaucoup plus tard (document 02) |
| `animation_controllers/`, `animations/` côté comportement | à étudier : BDS les exécute sur le serveur |

Ce que mc-rs ne comprend pas encore d'un add-on est signalé au chargement, avec le fichier et le composant
en cause.

## Format, versions, expériences

- Chaque fichier JSON porte un `format_version`. mc-rs lit les versions que BDS 1.26.70 accepte ; les plus
  anciennes passent par les mises à niveau que Bedrock documente.
- Certains contenus demandent une expérience activée (StartGame, liste `experiments`). mc-rs les active
  seulement si un add-on chargé les demande, comme BDS selon les réglages du monde.
- Les packs de la boutique Minecraft (Marketplace) ne sont pas une cible : leurs licences l'interdisent.

## Mesure contre BDS

Le même add-on, chargé dans BDS et dans mc-rs, se compare au banc comme le jeu de base, des paquets de
définition jusqu'à l'IA des entités, avec une suite de harnais par add-on de test (document 07).
