# 02 – Langage des plugins : WASM

Décision de Karim, le 18/12/2026 : les plugins de mc-rs sont des modules WebAssembly. Le premier langage
pour les écrire est Rust. Lua est retiré de mc-rs. Un deuxième langage viendra beaucoup plus tard, quand le
système WASM sera solide, et pas avant. Le cadre technique est dans [`08-WASM.md`](08-WASM.md).

## Historique

La fiche 11, écrite au début du projet par l'agent qui a posé l'architecture, proposait Lua pour la logique
simple et WASM pour la vitesse. Seul Lua a été fait (trois plugins d'exemple, sept événements). Le
18/12/2026, le cadrage a d'abord recommandé JavaScript, pour suivre la Script API de Mojang. Karim a demandé
de peser la performance avant la familiarité des créateurs : une bonne documentation, avec l'aide des IA,
suffit pour apprendre une API. La comparaison ci-dessous a tranché pour WASM.

## Autres serveurs

Relevé du 18/12/2026.

| Serveur | Écrit en | Plugins |
|---|---|---|
| BDS (Mojang) | C++ | contenu JSON (add-ons), logique en JavaScript (Script API, QuickJS sans JIT) |
| LeviLamina, sur BDS | C++ | C++, et par LegacyScriptEngine JavaScript (QuickJS ou Node.js), Lua, Python ; C# |
| Endstone, sur BDS | C++ | C++ et Python |
| PocketMine-MP | PHP | PHP |
| Nukkit, PowerNukkitX | Java | Java ; JavaScript en plus chez PowerNukkitX |
| Allay | Java | Java |
| dragonfly | Go | pas de chargeur : bibliothèque autour de laquelle on écrit son serveur en Go |
| SerenityJS | TypeScript, un peu de Rust | TypeScript et JavaScript |
| Pumpkin | Rust | composants WASM décrits en WIT (`pumpkin-plugin-wit`, v0.2, paquets Bedrock compris), exécutés par wasmtime ; plugins Rust natifs en second |

Les serveurs écrits dans un langage de script prennent leur propre langage pour les plugins. Les serveurs
greffés sur BDS ajoutent des langages de script. Pumpkin, serveur en Rust comme mc-rs et actif (dernier
commit le 18/12/2026), a fait le même choix que nous.

## Critères du choix

| Critère | WASM (wasmtime) | JavaScript QuickJS | JavaScript V8 | Lua |
|---|---|---|---|---|
| Vitesse d'un calcul | proche du natif, compilé par Cranelift | interprété | compilé à la volée, rapide | interprété |
| Générateur de terrain écrit en plugin | possible | trop lent | possible | trop lent |
| Isolation | bac à sable par conception, capacités WASI accordées une à une | à construire | à construire | partielle aujourd'hui, sans limite de mémoire ni de temps |
| Limites de mémoire et de temps | `ResourceLimiter`, interruption par époques | prévues par le moteur | prévues par le moteur | absentes dans mc-rs |
| Contrat entre serveur et plugin | WIT, typé, versionné, vérifié au chargement | à documenter à la main | à documenter à la main | à documenter à la main |
| Langages pour l'auteur | Rust d'abord ; C#, Go, Python, JavaScript compilés en WASM plus tard | JavaScript, TypeScript | JavaScript, TypeScript | Lua |
| Poids dans mc-rs | une crate Rust (wasmtime) | bibliothèque C | bibliothèque C++ lourde | bibliothèque C |

Le point décisif : Karim veut que les plugins puissent changer la génération des mondes. Un chunk prend
17 ms au générateur `noise` de mc-rs ; un générateur interprété serait plusieurs dizaines de fois plus lent et
ne tiendrait pas le chargement des chunks mesuré contre BDS. Seuls WASM et V8 le permettent, et WASM le fait
sans moteur JavaScript à embarquer, avec un contrat typé.

Ce que WASM coûte, et comment on le compense :

- l'auteur compile son plugin. On fournit un kit Rust (`mc-rs-plugin-sdk`), un modèle de plugin et une
  documentation complète ;
- un add-on Bedrock avec des scripts JavaScript ne tourne pas tel quel. Son contenu JSON se charge quand même
  (document 06) ; ses scripts attendront le deuxième langage ;
- chaque appel entre serveur et plugin traverse une frontière. L'API est dessinée pour en faire peu
  (document 08, « Coût des appels »).

## Lua

Retiré complètement : `plugin.rs`, `plugin_events.rs`, la dépendance `mlua`, les trois plugins d'exemple, et
toute mention dans la documentation, le site public et les scripts de release. Entre ce retrait et la phase
P2 (document 07), mc-rs n'a pas de plugins ; aucune suite du banc n'en dépend.

## Deuxième langage, plus tard

Candidat naturel : JavaScript, pour faire tourner les scripts des add-ons écrits pour BDS. Deux voies, à
choisir le moment venu : un moteur JavaScript compilé lui-même en WASM (il passe alors par le même contrat
WIT et les mêmes limites), ou un moteur embarqué à côté. Rien n'est fait dans ce sens avant que les phases
P1 à P5 soient terminées.

## Mesure avant le code

Un banc micro (`benchmarks/micro/`) écrit la même tâche en Rust natif et en WASM :

- appel d'un gestionnaire d'événement vide, dans les deux sens (serveur vers plugin, plugin vers serveur) ;
- bruit de terrain d'un chunk entier ;
- lecture de 4 096 blocs, un par un puis en un seul appel groupé.

Les chiffres fixent le budget par tick et la forme de l'API. Ils vont dans
[`../40-PERFORMANCE.md`](../40-PERFORMANCE.md).
