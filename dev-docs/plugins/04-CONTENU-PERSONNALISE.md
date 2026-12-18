# 04 – Contenu ajouté par les plugins

Pour chaque sorte de contenu : comment un plugin le déclare, ce que le serveur doit en tenir, ce que le
client reçoit (document 03), et ce qui bloque aujourd'hui.

## Règles communes

- Identifiant à espace de noms (`monplugin:epee_de_glace`), jamais un nombre choisi par le plugin. Le préfixe
  `minecraft:` est réservé au jeu de base ; un plugin qui veut remplacer un objet vanilla le dit
  explicitement (document 05).
- Déclaration en JSON au format des add-ons Bedrock quand ce format existe (`items/`, `blocks/`, `entities/`,
  `biomes/`, `recipes/`, `loot_tables/`, `trading/`, `feature_rules/`, `features/`), ou par script au
  démarrage. Les deux aboutissent au même registre.
- Tout le contenu est fixé avant que le premier joueur entre : le client reçoit ses définitions avant
  StartGame et ne les recharge pas. Charger ou retirer un plugin de contenu pendant que des joueurs jouent
  demande de les reconnecter (`Transfer` vers le même serveur, à vérifier).
- Ce qui est sauvegardé (mondes, inventaires, entités) se sauvegarde par nom, jamais par identifiant
  numérique. Un plugin retiré laisse des noms inconnus que le serveur garde tels quels et rend si le plugin
  revient, comme BDS garde les blocs `minecraft:unknown`. Aujourd'hui mc-rs sauvegarde les objets des joueurs
  par identifiant numérique (`player_data.rs`, `SavedItemStackData`) et les blocs par rang dans la palette :
  les deux sont à changer avant tout contenu ajouté.

## Objets

- Déclaration : fichier `items/*.json` (`minecraft:item`, composants `minecraft:icon`, `minecraft:max_stack_size`,
  `minecraft:food`, `minecraft:durability`, `minecraft:wearable`, `minecraft:damage`, `minecraft:digger`…).
- Serveur : une entrée au registre des objets, un identifiant numérique attribué au démarrage, et surtout la
  mise en œuvre générique de chaque composant. Un composant `minecraft:food` sur un objet de plugin doit se
  manger avec les mêmes règles qu'une pomme ; ces règles existent dans mc-rs mais par objet vanilla, pas par
  composant.
- Client : `ItemRegistry` reconstruit (entrée `component_based` et son NBT de composants), texture et nom
  dans le pack de ressources (`item_texture.json`, fichier de langue).
- Comportement propre : composants personnalisés de la Script API (`onUse`, `onUseOn`, `onConsume`,
  `onHitEntity`, `onMineBlock`, `onBeforeDurabilityDamage`…).
- Bloquant : `ItemRegistry` figé (octets de BDS), sauvegarde des objets par numéro.

## Blocs

- Déclaration : `blocks/*.json` (`minecraft:block`, `description.states`, `traits`, `permutations`,
  composants `minecraft:geometry`, `minecraft:material_instances`, `minecraft:collision_box`,
  `minecraft:selection_box`, `minecraft:destructible_by_mining`, `minecraft:friction`,
  `minecraft:light_emission`, `minecraft:loot`, `minecraft:placement_filter`, `minecraft:tick`…).
- Serveur : nouveaux états dans la palette, données de cassage et de physique tirées des composants, objet du
  bloc créé avec lui (comme Allay le fait), règles de pose et d'appui, tick.
- Client : entrée dans `Block Properties` de StartGame, palette rangée par hachage, géométrie et textures dans
  le pack (`blocks.json`, `terrain_texture.json`, modèles).
- Bloquant : palette séquentielle et sous-chunks sauvegardés par rang (document 01). Deux réparations
  possibles, à choisir après mesure sur BDS : sauvegarder les blocs par nom et états comme BDS (format de
  sous-chunk de BDS, avec palette NBT par sous-chunk), ou passer `blockNetworkIdsAreHashes` à vrai pour que
  les identifiants réseau ne bougent plus. La première règle aussi la compatibilité des mondes avec BDS.
- À vérifier : blocs à tuile personnalisés (coffres, conteneurs de plugin) ; Bedrock n'en propose pas dans
  ses add-ons, un plugin devra peut-être passer par un bloc vanilla.

## Entités

- Déclaration : `entities/*.json` côté comportement (composants `minecraft:health`, `minecraft:movement`,
  `minecraft:navigation.*`, `minecraft:behavior.*`, groupes de composants et événements), règles
  d'apparition (`spawn_rules/`), butin ; côté client, `entity/*.json`, modèles, animations, contrôleurs de
  rendu dans le pack de ressources.
- Serveur : le framework `ai/` (capteurs, comportements, navigation) doit pouvoir être monté à partir des
  composants JSON plutôt qu'en Rust mob par mob. C'est aussi une voie vers la parité : les fichiers des mobs
  vanilla sont dans le pack de BDS et décrivent leurs objectifs.
- Client : `AvailableActorIdentifiers` reconstruit, `AddActor` avec l'identifiant, propriétés d'entité
  (`SyncActorProperty`) pour les états visibles.
- Bloquant : liste d'identifiants figée ; mobs codés en Rust (`mob_entities.rs`, 5 996 lignes).

## Biomes et génération

- Biomes : `biomes/*.json` côté comportement, `biomes_client.json` ou équivalent côté ressources. Le serveur
  reconstruit `BiomeDefinitionList` (couleurs, brouillard, précipitations) et donne un identifiant au biome.
- Décor : règles `feature_rules/` et `features/` au format de Bedrock. mc-rs lit déjà celles du pack vanilla
  pour placer arbres et plantes ; il reste à lire aussi celles des plugins et à couvrir les types de
  `features` que le vanilla n'emploie pas.
- Structures : fichiers `.mcstructure` et structures jigsaw data-driven (à vérifier : format et état dans
  1.26.70).
- Générateur entier : un plugin remplace le générateur d'un monde ou d'une dimension (îles flottantes, monde
  vide, carte fixe). Les générateurs de mc-rs (`noise`, `flat`, Nether, End) deviennent des entrées d'un
  registre, choisies par monde.

## Mondes et dimensions

- Aujourd'hui : un monde, ses trois dimensions vanilla dans une base LevelDB (`world/worlds.rs`).
- Dimensions personnalisées : depuis 2026, la Script API de BDS en enregistre au démarrage (générateur vide
  seulement, d'après le wiki Bedrock). Le client les apprend par `DimensionData` (identifiant, type, plage de
  hauteur, générateur, biome par défaut). Comment BDS fait passer le joueur dans une telle dimension
  (`ChangeDimension`, identifiant réseau) est à mesurer.
- Mondes multiples (lobby, mini-jeux, mondes de ressources) : ce que font les serveurs PocketMine-MP et
  Nukkit en simulant un changement de dimension. À cadrer avec le chantier des dimensions
  ([`26-DIMENSIONS-CADRAGE.md`](../26-DIMENSIONS-CADRAGE.md)).

## Recettes, butin, échanges

- Fichiers `recipes/`, `loot_tables/`, `trading/` des plugins lus comme ceux du vanilla.
- `CraftingData` et `CreativeContent` reconstruits avec les ajouts ; déblocage des recettes appliqué aux
  recettes des plugins.
- Un plugin peut retirer ou remplacer une recette ou une table vanilla par son identifiant.

## Livres

Un livre écrit (`minecraft:written_book`) porte son titre, son auteur et ses pages dans le NBT de l'objet :
rien à déclarer au client. Il faut à l'API de quoi créer un objet avec son NBT, le donner, le poser sur un
pupitre, et lire les modifications d'un livre et plume (`BookEdit`). Un « livre-guide » avec chapitres et
boutons passe plutôt par un formulaire ou DDUI (document 05).

## Textures, modèles, sons, textes

Tout passe par le pack de ressources construit par le serveur (document 06) : le plugin fournit ses fichiers,
mc-rs les fusionne avec ceux des autres plugins et les tables générées (textures d'objets et de blocs, noms
traduits), puis sert le tout.

## Données gardées par les plugins

Un plugin doit pouvoir attacher ses données à un joueur, une entité, un objet, un bloc ou un monde, et les
retrouver après un redémarrage. La Script API les appelle propriétés dynamiques
(`setDynamicProperty`) ; Allay a un conteneur par objet. Ces données vont dans la sauvegarde du monde, sous
l'espace de noms du plugin.
