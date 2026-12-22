# 15 - Crafting System

## PocketMine : Système de crafting

### Types de recettes

| Type | Description | Exemple |
|---|---|---|
| ShapedRecipe | Grille 2D avec pattern | Pioche, épée, armure |
| ShapelessRecipe | Ingrédients sans position | Teinture, livre+plume |
| FurnaceRecipe | Cuisson (input → output) | Minerai → lingot |
| PotionTypeRecipe | Ingrédient + potion → potion | Nether wart + water → awkward |
| PotionContainerChangeRecipe | Changement de conteneur | Splash → Lingering |

### ShapedRecipe

```
Pattern (3x3 max) :
  "AAA"    A = Iron Ingot
  " B "    B = Stick
  " B "

Résultat : Iron Pickaxe x1
```

**Matching :**
1. Trouver la zone non-vide dans la grille de craft
2. Comparer le pattern aux ingrédients
3. Mirror horizontal supporté (essayer les deux)

### ShapelessRecipe

```
Ingrédients (sans ordre) :
  - Red Dye x1
  - White Wool x1

Résultat : Red Wool x1
```

**Matching :**
1. Pour chaque ingrédient de la recette, trouver un item correspondant dans la grille
2. Chaque item de la grille doit correspondre à exactement un ingrédient
3. L'ordre n'a pas d'importance

### FurnaceRecipe

```
Input : Raw Iron
Fuel  : (any fuel)
Output : Iron Ingot
```

**Types de fourneau :**
- `FURNACE` : fourneau classique
- `BLAST_FURNACE` : haut-fourneau (2x plus rapide, minerais seulement)
- `SMOKER` : fumoir (2x plus rapide, nourriture seulement)

### RecipeIngredient (matching d'ingrédients)

| Type | Description |
|---|---|
| ExactRecipeIngredient | Item exact (type + NBT) |
| MetaWildcardRecipeIngredient | Type d'item, n'importe quelle variante |
| TagWildcardRecipeIngredient | N'importe quel item avec ce tag |

### CraftingDataPacket

Envoyé au client avec toutes les recettes :
```
shaped_recipes: Vec<ShapedRecipeData>
shapeless_recipes: Vec<ShapelessRecipeData>
furnace_recipes: Vec<FurnaceRecipeData>
potion_type_recipes: Vec<PotionTypeRecipeData>
potion_container_change_recipes: Vec<PotionContainerChangeRecipeData>
material_reducers: Vec<MaterialReducerData>
```

### CraftingGrid

```
PlayerCraftingGrid : 2x2 (inventaire)
CraftingTableGrid  : 3x3 (table de craft)

Le client envoie un ItemStackRequest avec CraftRecipeAction
Le serveur vérifie :
  1. La recette existe
  2. Les ingrédients sont dans la grille
  3. Le résultat est valide
Puis applique la transaction
```

### Fichiers PocketMine de référence

```
src/crafting/CraftingManager.php
src/crafting/ShapedRecipe.php
src/crafting/ShapelessRecipe.php
src/crafting/FurnaceRecipe.php
src/crafting/FurnaceRecipeManager.php
src/crafting/RecipeIngredient.php
src/crafting/ExactRecipeIngredient.php
src/crafting/CraftingGrid.php
src/crafting/PotionTypeRecipe.php
src/crafting/PotionContainerChangeRecipe.php
src/crafting/json/                       → données JSON
```

---

## Dans mc-rs

Les recettes ne viennent pas des JSON de PMMP : ce sont celles que BDS 1.26.66.1 envoie dans son `CraftingData`,
relevées sur une capture par `scripts/import_bds_recipes.py` et rangées dans
`crates/mc-rs-server/data/recipes/bds.json`. Chaque recette garde l'identifiant, l'UUID, le bloc, la priorité et
l'identifiant réseau que BDS lui donne ; les tags d'ingrédients sont résolus avec `data/recipes/item_tags.json`
(dragonfly).

| Liste de `bds.json` | Nombre | Où elle sert |
|---|---|---|
| `shaped` | 1 219 | établi et grille 2×2 du joueur, crafteur |
| `shapeless` | 2 068 | établi, fours (`furnace`, `blast_furnace`, `smoker`), feux de camp, tailleur de pierre, table de cartographie |
| `user_data_shapeless` | 1 456 | envoyées au client, refusées à la fabrication (le résultat doit reprendre la NBT de l'entrée) |
| `multi` | 14 | envoyées au client (réparation, carte, bannière sur bouclier…), aucune n'est fabriquée par le serveur |
| `smithing_transform`, `smithing_trim` | 12, 1 | table de forgeron |
| `potion_mixes`, `container_mixes` | 210, 2 | alambic |

### Code

| Fichier | Rôle |
|---|---|
| `src/recipes_bds.rs` | lecture de `bds.json`, construction des recettes (`register_all`) |
| `src/crafting.rs` | `CraftingManager` (une liste par type, plus `furnace`, `blast_furnace`, `smoker` et `campfire` tirées des recettes sans forme), recherche (`match_crafting`, `match_furnace`, `recipe_by_net_id`…), encodage du paquet `CraftingData` |
| `src/inventory_manager.rs` | fabrication demandée par le client (`CraftRecipe`, `CraftRecipeAuto`) : recette d'établi vérifiée contre la grille (`match_recipe_by_net_id`), sinon recette de poste passée à `station::craft` |
| `src/station/` | recettes de poste, voir [09-INVENTORY-SYSTEM.md](09-INVENTORY-SYSTEM.md) |

Au démarrage, `server/startup.rs` charge les recettes dans `RECIPE_DB` (un `OnceLock` partagé, lu par les postes sans passer
de référence) et encode une seule fois le paquet `CraftingData`, envoyé tel quel à chaque joueur pendant le
PreSpawn. Une recette dont un ingrédient n'a pas de nom dans le registre d'items est omise et signalée au démarrage.
La condition de déblocage reste « toujours débloquée » : BDS en décrit une par recette, puis débloque par le paquet
`UnlockedRecipes`, que mc-rs n'envoie pas.

### Fabrication

Le client désigne la recette par son identifiant réseau ; le serveur ne lui fait pas confiance pour le résultat.

- Établi et grille 2×2 : la recette doit être une recette d'établi (`crafting_table`) et correspondre à la grille,
  forme comprise (miroir horizontal accepté). Le résultat est recalculé par le serveur et posé dans la sortie créée,
  puis `CraftResultsDeprecated` est ignoré.
- Tailleur de pierre et table de cartographie : recette sans forme de leur bloc, vérifiée contre la case d'entrée ;
  `times` fabrications à la fois au tailleur.
- Table de forgeron : modèle, objet et matériau vérifiés contre `smithing_transform` ou `smithing_trim` ; la NBT de
  l'objet (enchantements, nom, usure) passe à l'objet amélioré.
- Fours et feux de camp : recette cherchée à chaque tick dans la liste du bloc (`match_furnace`, `match_blast`,
  `match_smoker`, `match_campfire`).
- Alambic : `container_mixes` d'abord (contenant changé), puis `potion_mixes` (type de potion changé).
- Crafteur : `match_crafting` sur ses neuf cases, à chaque front montant du signal de redstone.

La table d'enchantement, l'enclume, la meule, le métier à tisser et la balise ne passent pas par des recettes : leur
résultat est calculé par leur module dans `station/`.

### Vérification

Les tests unitaires de `crafting.rs`, `recipes_bds.rs` et `station/` couvrent le chargement, la correspondance des
grilles et chaque poste. Sur le banc de parité (suite `postes`, `scripts/dev/bds_capture/harnesses/08-postes.json`),
le tailleur de pierre, le métier à tisser, la table de forgeron et le four donnent les mêmes réponses que BDS.
