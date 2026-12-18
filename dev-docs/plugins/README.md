# Plugins de MC-RS : cadrage

Ce dossier prépare la deuxième étape du projet, après la parité avec BDS : faire de mc-rs une plateforme où
un plugin change ce que le joueur voit et la façon dont le jeu fonctionne, sans que le joueur installe quoi
que ce soit. Rien n'y est encore implémenté ; ces documents disent ce qu'il faut vérifier, réparer et
préparer avant d'écrire le code, et dans quel ordre.

Ouvert le 18/12/2026. Langage décidé le même jour par Karim : WASM, écrit d'abord en Rust ; Lua est retiré
(documents 02 et 08).

## Portée visée

Tout ce qu'un serveur Bedrock peut faire voir au client et tout ce que le serveur décide seul :

- ajouter des objets, des blocs, des entités, des biomes, des recettes, des tables de butin, des livres ;
- fournir textures, modèles, sons, textes et interfaces, servis au joueur à la connexion ;
- changer la génération des mondes, ajouter des mondes et des dimensions ;
- changer ou retirer un comportement du jeu de base : combat, IA d'un mob, règle d'un bloc, commande ;
- construire un mode de jeu entier (mini-jeux, serveurs de survie modifiée, RPG) ;
- charger un add-on Bedrock existant (pack de comportement et pack de ressources) et le faire marcher.

Le dernier point compte : des milliers de créateurs publient déjà du contenu Bedrock dans ce format, et
mc-rs lit déjà les données du jeu de base dans ce même format (règles de génération, tables de butin,
échanges).

## Documents

| Document | Contenu |
|---|---|
| [`01-ETAT-DES-LIEUX.md`](01-ETAT-DES-LIEUX.md) | Ce qui existe dans mc-rs aujourd'hui, ce que l'ancienne fiche 11 promettait sans l'avoir fait, et les obstacles déjà repérés dans le code |
| [`02-LANGAGES.md`](02-LANGAGES.md) | Décision WASM, son historique, ce que font les autres serveurs, retrait de Lua |
| [`03-CANAUX-DU-CLIENT.md`](03-CANAUX-DU-CLIENT.md) | Tout ce que le client vanilla accepte de recevoir d'un serveur, paquet par paquet et fichier par fichier, et ce que mc-rs en fait aujourd'hui |
| [`04-CONTENU-PERSONNALISE.md`](04-CONTENU-PERSONNALISE.md) | Objets, blocs, entités, biomes, génération, dimensions, recettes, livres : ce que le serveur doit tenir pour chacun |
| [`05-COMPORTEMENTS.md`](05-COMPORTEMENTS.md) | Événements, composants, remplacement des systèmes du jeu de base, exécution et limites |
| [`06-PACKS-ET-ADD-ONS.md`](06-PACKS-ET-ADD-ONS.md) | Pack de ressources construit par le serveur, chargement des add-ons Bedrock, ce que mc-rs interprète et ce qu'il laisse au client |
| [`07-CHANTIERS.md`](07-CHANTIERS.md) | La liste de travail : à vérifier sur BDS, à réparer dans mc-rs, à préparer, puis les phases |
| [`08-WASM.md`](08-WASM.md) | Le cadre des plugins WASM : pile technique, paquet d'un plugin, contrat WIT, exécution et limites, versions, kit de l'auteur, sécurité |
| [`09-PLUGINS-INITIAUX.md`](09-PLUGINS-INITIAUX.md) | Premiers plugins officiels, désactivés par défaut, à commencer par un anti-cheat |

## Principes

1. Le client reste vanilla. Tout passe par ce que le protocole et les packs permettent ; ce que le client ne
   sait pas afficher, aucun plugin ne le lui fera afficher. Le document 03 sert de carte des possibles.
2. Le contenu se décrit dans le format de Bedrock (JSON des add-ons) quand ce format existe. Un créateur qui
   connaît Bedrock ne réapprend rien, et un add-on publié pour BDS se charge tel quel quand mc-rs en sait
   assez.
3. Le jeu de base passe par les mêmes registres que les plugins. Un objet vanilla et un objet de plugin sont
   enregistrés de la même façon ; un comportement vanilla est un gestionnaire comme un autre, qu'un plugin
   peut remplacer ou couper. Tant qu'un comportement reste écrit en dur dans un `match`, aucun plugin ne peut
   le changer.
4. Sans plugin, mc-rs reste BDS. La parité mesurée par le banc ne doit pas bouger quand on ajoute la couche
   plugins.
5. Le banc de parité sert aussi aux plugins : un add-on chargé à la fois par BDS et par mc-rs donne deux
   relevés comparables, comme pour le jeu de base.

## Sources consultées

Références locales (`.reference/`) : dragonfly (registre de blocs et constructeur de pack,
`server/world/block_registry.go`, `server/internal/packbuilder/`), Allay (API de plugins, DDUI, packs),
PocketMine-MP (système de plugins), schémas Mojang (`bedrock-protocol-docs`).

En ligne, le 18/12/2026 :

- [Endstone](https://github.com/EndstoneMC/endstone), API de plugins Python et C++ greffée sur BDS
- [Customies](https://poggit.pmmp.io/p/Customies), objets, blocs et entités personnalisés pour PocketMine-MP
- [PowerNukkitX](https://javadoc.io/static/cn.powernukkitx/powernukkitx/1.19.80-r3/cn/nukkit/block/customblock/CustomBlock.html), blocs personnalisés
- [Allay, API des blocs personnalisés](https://docs.allaymc.org/advanced/custom-block-api/)
- [Script API de Mojang](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/) et [composants personnalisés](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/custom-components)
- [Moteur JavaScript de Bedrock (QuickJS, sans JIT)](https://wiki.bedrock.dev/scripting/api-environment)
- [Dimensions personnalisées](https://wiki.bedrock.dev/world-generation/dimensions) et [exemple de Microsoft](https://learn.microsoft.com/en-us/samples/microsoft/minecraft-samples/custom-dimensions-sample/)
- [DDUI, interfaces data-driven](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- [rquickjs](https://github.com/DelSkayn/rquickjs/), QuickJS pour Rust
- [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin), serveur en Rust à plugins WASM (`crates/pumpkin-plugin-wit/`)
- [LeviLamina](https://github.com/liteldev/levilamina) et [LegacyScriptEngine](https://github.com/LiteLDev/LegacyScriptEngine)
- [SerenityJS](https://serenityjs.net/)
- [Extism et le modèle de composants WASM](https://github.com/extism/extism/issues/666)
