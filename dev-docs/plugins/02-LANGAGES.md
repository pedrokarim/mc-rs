# 02 – Langage des plugins

## D'où viennent Lua et WASM

La fiche 11 a été écrite au début du projet par l'agent qui a posé l'architecture. Elle reprend un conseil
général sur les plugins en Rust : Rust ne charge pas sans risque du code natif à chaud, donc on embarque un
langage de script (Lua) et, pour la vitesse, un bac à sable WASM. Le conseil vaut pour n'importe quel
programme en Rust ; il ne tient pas compte de Bedrock.

Lua a été fait (plugins de `plugins/`), WASM jamais.

## Langues du contenu Bedrock

Le contenu Bedrock s'écrit en deux langues :

- du JSON pour les définitions (objets, blocs, entités, recettes, butin, génération), dans les packs de
  comportement et de ressources ;
- du JavaScript (ou du TypeScript compilé en JavaScript) pour la logique, avec la Script API de Mojang
  (`@minecraft/server`, `@minecraft/server-ui`). BDS exécute ces scripts avec sa propre version de QuickJS,
  sans compilation à la volée.

Les créateurs, les tutoriels, les modèles et les add-ons publiés sont dans ces deux langues. Personne n'écrit
de contenu Bedrock en Lua, et presque personne en WASM.

## Les choix possibles

| Choix | Ce qu'il donne | Ce qu'il coûte |
|---|---|---|
| Lua, `mlua` (actuel) | léger, rapide à appeler, déjà en place | aucun créateur Bedrock ne l'utilise ; tout add-on existant serait à réécrire ; pas d'outillage de types |
| JavaScript sur QuickJS, `rquickjs` | même moteur et même langage que BDS ; une API calquée sur la Script API laisse tourner des scripts écrits pour BDS ; TypeScript avec les types existants ; limites de mémoire et coupure d'une boucle sans fin prévues par le moteur | interprété, plus lent que V8 ; bibliothèque C à compiler (comme Lua aujourd'hui) |
| JavaScript sur V8, `deno_core` | le plus rapide (JIT) | binaire lourd, compilation longue, intégration difficile hors de Deno ; un script rapide sur mc-rs peut être lent sur BDS |
| JavaScript sur Boa | pur Rust | encore expérimental, plusieurs fois plus lent que QuickJS |
| WASM, `wasmtime` ou Extism | isolé, rapide, plusieurs langages sources | l'auteur compile son plugin (Rust, AssemblyScript, Go…) ; chaque appel serveur passe une frontière à définir (WIT) ; aucun lien avec le contenu Bedrock existant ; le plus long à construire |
| Rust compilé avec le serveur | aucune frontière, accès à tout | pas de chargement à chaud, une recompilation par changement ; réservé à qui maintient son propre serveur |
| Python (`PyO3`), comme Endstone | langage connu | interpréteur lourd à embarquer, isolation faible, hors de l'univers Bedrock |

## Réponse sur Lua et WASM

Lua n'était pas un mauvais outil : il est léger, rapide et facile à embarquer. Il passe à côté du but : un
plugin Lua ne profite de rien de ce qui existe pour Bedrock, et un add-on Bedrock ne se charge pas en Lua.

WASM était le plus mauvais choix des deux pour une première étape : le plus long à construire, le plus
difficile à écrire pour un auteur de plugins, sans aucun lien avec Bedrock. Il peut resservir plus tard pour
une tâche lourde et mesurée (un générateur de terrain écrit par un plugin, par exemple), pas comme langage
principal.

## Recommandation

JavaScript sur QuickJS (`rquickjs`), avec une API qui reprend les noms et les formes de la Script API de
Mojang partout où elle existe : `world.afterEvents.playerJoin.subscribe(...)`, `system.runTimeout(...)`,
`system.beforeEvents.startup` pour enregistrer composants et commandes, et ainsi de suite. Les auteurs écrivent
en JavaScript ou en TypeScript ; mc-rs fournit les fichiers de types de ce qu'il ajoute à la Script API.

Ce que cela apporte :

- un script écrit pour BDS tourne sur mc-rs pour la part de l'API que mc-rs couvre, et cette part se mesure
  au banc comme le reste ;
- le même moteur que BDS : un script lent chez l'un l'est chez l'autre, pas de surprise de performance ;
- les ajouts propres à mc-rs (paquets, mondes multiples, réglages réseau, ce que BDS ne permet pas) vivent dans
  un module à part, par exemple `@mc-rs/server`, sans toucher aux noms de Mojang.

Limites à connaître :

- la Script API change souvent et compte des centaines de classes. mc-rs n'en couvrira qu'une partie au
  début, liste publiée et tenue à jour ;
- un serveur de plugins a besoin de choses que la Script API ne donne pas (paquets, connexions, plusieurs
  mondes) : elles vont dans le module propre à mc-rs.

Pour Lua : trois plugins d'exemple l'utilisent. Deux options, à trancher par Karim : le garder pendant la
transition puis le retirer, ou le retirer dès que JavaScript couvre les mêmes fonctions. Le garder pour
toujours oblige à maintenir deux API.

## À vérifier avant de décider

- `rquickjs` : limite de mémoire, interruption d'une boucle sans fin, modules ES, coût d'un appel Rust vers
  JavaScript et retour. Mesure sur un banc micro (`benchmarks/micro/`).
- Un runtime par plugin ou un runtime partagé : mémoire par runtime, isolation entre plugins.
- Version de QuickJS de BDS 1.26.70 (QuickJS d'origine ou QuickJS-NG) et différences de langage éventuelles.
