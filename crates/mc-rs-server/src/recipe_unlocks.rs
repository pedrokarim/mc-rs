//! Déblocage des recettes par joueur (livre de recettes), comme BDS 1.26.70.3.
//!
//! Relevé sur les suites `connexion`, `survie-outils`, `survie-sauvegarde`, `postes`, `survie-blocs` et
//! `survie-liquides` du banc :
//! - à l'entrée en jeu, `UnlockedRecipes` type 1 porte les recettes de contexte 1 (« toujours débloquée », 20
//!   recettes) et toutes celles que le joueur avait déjà débloquées : BDS les garde avec le joueur ;
//! - en jeu, type 2, au tick où un objet arrive dans l'inventaire : les recettes de contexte 0 dont cet objet est
//!   un ingrédient de déblocage (objet, objet de toute meta, ou membre d'un tag), et celles qui le produisent
//!   (même objet, même meta) quand leur liste d'ingrédients de déblocage n'est pas vide (la bûche de chêne
//!   débloque `oak_planks`, les planches de chêne `oak_planks_from_wood` ; une bannière noire `black_banner`
//!   seulement) ;
//! - contexte 2 (les onze bateaux) : quand le joueur est dans l'eau ;
//! - contexte 3 (le coffre) : quand l'inventaire porte dix objets, ou quand le joueur obtient un coffre.
//!
//! Une recette présente plusieurs fois (four et haut fourneau) n'est envoyée qu'une fois.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use mc_rs_proto::packets::player::{unlocked_recipes_type, ItemStack, UnlockedRecipes};

use crate::crafting::{CraftingManager, RecipeInfo, RecipeIngredient, RecipeUnlock};

/// Contextes de déblocage de BDS (`RecipeUnlockingRequirement::UnlockingContext`).
const CONTEXT_ALWAYS_UNLOCKED: i32 = 1;
const CONTEXT_PLAYER_IN_WATER: i32 = 2;
const CONTEXT_PLAYER_HAS_MANY_ITEMS: i32 = 3;

/// Objets à partir desquels BDS débloque le coffre (`postes` : au dixième objet donné).
// shortcut: seuil compté en cases occupées ; BDS n'a été relevé qu'avec dix objets différents dans dix cases, à
// relever avec un même objet réparti sur plusieurs cases
const MANY_ITEMS: usize = 10;

/// Ce qu'un objet débloque : la recette (indice dans `UnlockIndex::names`), et la meta exigée (`None` : toute).
#[derive(Debug, Clone, Copy)]
struct Trigger {
    meta: Option<u32>,
    recipe: usize,
}

/// Conditions de déblocage de toutes les recettes de BDS, construites une fois.
#[derive(Debug, Default)]
pub struct UnlockIndex {
    names: Vec<String>,
    always: Vec<usize>,
    in_water: Vec<usize>,
    many_items: Vec<usize>,
    by_item: HashMap<i32, Vec<Trigger>>,
}

impl UnlockIndex {
    pub fn build(manager: &CraftingManager) -> Self {
        let mut index = Self::default();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let recipes = manager
            .shaped
            .iter()
            .map(|r| (&r.info, r.output.as_slice()))
            .chain(
                manager
                    .shapeless
                    .iter()
                    .chain(&manager.user_data_shapeless)
                    .map(|r| (&r.info, r.output.as_slice())),
            );
        for (info, outputs) in recipes {
            index.add(info, outputs, &mut ids);
        }
        index
    }

    fn add(&mut self, info: &RecipeInfo, outputs: &[ItemStack], ids: &mut HashMap<String, usize>) {
        // Recette sans identifiant texte : pas une recette de BDS, rien à débloquer.
        if info.id.is_empty() {
            return;
        }
        let known = ids.contains_key(&info.id);
        let recipe = *ids.entry(info.id.clone()).or_insert_with(|| {
            self.names.push(info.id.clone());
            self.names.len() - 1
        });
        let mut by_output = false;
        match &info.unlock {
            RecipeUnlock::Context(CONTEXT_ALWAYS_UNLOCKED) => {
                if !known {
                    self.always.push(recipe);
                }
            }
            RecipeUnlock::Context(CONTEXT_PLAYER_IN_WATER) => {
                if !known {
                    self.in_water.push(recipe);
                }
            }
            RecipeUnlock::Context(CONTEXT_PLAYER_HAS_MANY_ITEMS) => {
                if !known {
                    self.many_items.push(recipe);
                }
                // `survie-blocs` : le coffre donné débloque sa recette.
                by_output = true;
            }
            RecipeUnlock::Context(_) => {}
            RecipeUnlock::Ingredients(ingredients) => {
                // Sans ingrédient de déblocage (planches carmin, biscornues, de palétuvier), BDS ne débloque pas
                // la recette quand le joueur en obtient le produit.
                by_output = !ingredients.is_empty();
                for ingredient in ingredients {
                    match ingredient {
                        RecipeIngredient::Exact { item_id, meta, .. } => {
                            self.trigger(*item_id, Some(*meta), recipe)
                        }
                        RecipeIngredient::AnyMeta { item_id, .. } => {
                            self.trigger(*item_id, None, recipe)
                        }
                        RecipeIngredient::Tag { members, .. } => {
                            for &member in members {
                                self.trigger(member, None, recipe);
                            }
                        }
                        RecipeIngredient::Empty => {}
                    }
                }
            }
        }
        if by_output {
            for output in outputs.iter().filter(|o| !o.is_air()) {
                self.trigger(output.id, Some(output.meta), recipe);
            }
        }
    }

    fn trigger(&mut self, item_id: i32, meta: Option<u32>, recipe: usize) {
        self.by_item
            .entry(item_id)
            .or_default()
            .push(Trigger { meta, recipe });
    }

    fn unlocked_by(&self, stack: &ItemStack) -> impl Iterator<Item = usize> + '_ {
        let meta = stack.meta;
        self.by_item
            .get(&stack.id)
            .into_iter()
            .flatten()
            .filter(move |t| t.meta.is_none_or(|m| m == meta))
            .map(|t| t.recipe)
    }
}

/// Index des recettes de BDS chargées au démarrage (`crafting::RECIPE_DB`).
pub fn index() -> &'static UnlockIndex {
    static INDEX: OnceLock<UnlockIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        crate::crafting::RECIPE_DB
            .get()
            .map(UnlockIndex::build)
            .unwrap_or_default()
    })
}

/// Recettes débloquées par un joueur, gardées dans sa sauvegarde.
#[derive(Debug, Clone, Default)]
pub struct RecipeUnlocks {
    /// Noms des recettes débloquées en jeu (sans celles du contexte 1).
    unlocked: BTreeSet<String>,
    /// Sortes d'objets (identifiant, meta) tenues au tick précédent : seul un objet qui arrive débloque.
    held: BTreeSet<(i32, u32)>,
}

impl RecipeUnlocks {
    pub fn from_saved(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            unlocked: names.into_iter().collect(),
            held: BTreeSet::new(),
        }
    }

    /// Noms à garder dans la sauvegarde du joueur, triés.
    pub fn saved(&self) -> Vec<String> {
        self.unlocked.iter().cloned().collect()
    }

    /// Reste-t-il une recette « dans l'eau » à débloquer ? Évite de lire le bloc du joueur à chaque tick.
    pub fn awaits_water(&self, index: &UnlockIndex) -> bool {
        index
            .in_water
            .iter()
            .any(|&r| !self.unlocked.contains(&index.names[r]))
    }

    /// `UnlockedRecipes` type 1 de l'entrée en jeu : contexte 1, puis tout ce que le joueur a débloqué.
    pub fn initial_packet(&self, index: &UnlockIndex) -> Vec<u8> {
        let mut recipes: Vec<String> = index
            .always
            .iter()
            .map(|&r| index.names[r].clone())
            .collect();
        let extra: Vec<String> = self
            .unlocked
            .iter()
            .filter(|name| !recipes.contains(*name))
            .cloned()
            .collect();
        recipes.extend(extra);
        UnlockedRecipes {
            unlock_type: unlocked_recipes_type::INITIALLY_UNLOCKED,
            recipes,
        }
        .encode()
    }

    /// Recettes nouvellement débloquées par les objets `stacks` (inventaire du joueur) et par sa situation,
    /// dans l'ordre de CraftingData ; `None` s'il n'y en a pas.
    ///
    /// `limited` : règle `doLimitedCrafting`. BDS 1.26.70.3 n'envoie alors aucun déblocage, ni pour un objet
    /// donné ni pour un objet fabriqué, et ne débloque rien quand la règle repasse à faux pour les objets reçus
    /// entre-temps (`survie-outils/regle-fabrication-limitee-seule`). Les objets tenus restent donc suivis.
    // shortcut: un objet d'une sorte déjà tenue ne débloque pas, alors que BDS réagit peut-être à chaque arrivée ;
    // sans effet tant que la règle reste à faux, à mesurer si un écart apparaît avec `doLimitedCrafting`
    pub fn update<'a>(
        &mut self,
        index: &UnlockIndex,
        stacks: impl IntoIterator<Item = &'a ItemStack>,
        in_water: bool,
        limited: bool,
    ) -> Option<Vec<u8>> {
        let mut fresh: BTreeSet<usize> = BTreeSet::new();
        let mut occupied = 0;
        let mut held = BTreeSet::new();
        for stack in stacks.into_iter().filter(|s| !s.is_air()) {
            occupied += 1;
            let kind = (stack.id, stack.meta);
            if !self.held.contains(&kind) {
                fresh.extend(index.unlocked_by(stack));
            }
            held.insert(kind);
        }
        self.held = held;
        if limited {
            return None;
        }
        if in_water {
            fresh.extend(&index.in_water);
        }
        if occupied >= MANY_ITEMS {
            fresh.extend(&index.many_items);
        }
        let recipes: Vec<String> = fresh
            .into_iter()
            .filter(|r| !index.always.contains(r))
            .map(|r| &index.names[r])
            .filter(|name| !self.unlocked.contains(*name))
            .cloned()
            .collect();
        if recipes.is_empty() {
            return None;
        }
        self.unlocked.extend(recipes.iter().cloned());
        Some(
            UnlockedRecipes {
                unlock_type: unlocked_recipes_type::NEWLY_UNLOCKED,
                recipes,
            }
            .encode(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::io::ProtoReader;

    fn stack(name: &str, meta: u32) -> ItemStack {
        ItemStack {
            id: crate::item_registry::network_id(name).expect(name),
            count: 1,
            meta,
            block_runtime_id: 0,
            extra_data: Vec::new(),
        }
    }

    fn names(payload: &[u8]) -> BTreeSet<String> {
        UnlockedRecipes::decode(&mut ProtoReader::new(payload))
            .unwrap()
            .recipes
            .into_iter()
            .collect()
    }

    fn set(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn loaded() -> &'static UnlockIndex {
        crate::crafting::init_for_tests();
        index()
    }

    /// `connexion/login` : 20 recettes de contexte 1 pour un joueur nouveau.
    #[test]
    fn a_new_player_gets_the_twenty_always_unlocked_recipes() {
        let index = loaded();
        let payload = RecipeUnlocks::default().initial_packet(index);
        let packet = UnlockedRecipes::decode(&mut ProtoReader::new(&payload)).unwrap();
        assert_eq!(
            packet.unlock_type,
            unlocked_recipes_type::INITIALLY_UNLOCKED
        );
        assert_eq!(packet.recipes.len(), 20);
        assert!(packet
            .recipes
            .contains(&"minecraft:WorkBench_recipeId".to_string()));
    }

    /// `survie-outils/buche-main-nue` puis `planches` : mêmes recettes que BDS, sans répétition.
    #[test]
    fn a_log_then_planks_unlock_what_bds_unlocks() {
        let index = loaded();
        let mut unlocks = RecipeUnlocks::default();
        let log = [stack("minecraft:oak_log", 0)];
        let first = unlocks.update(index, &log, false, false).unwrap();
        assert_eq!(
            names(&first),
            set(&[
                "minecraft:furnace_log",
                "minecraft:oak_planks",
                "minecraft:oak_wood"
            ])
        );
        assert!(unlocks.update(index, &log, false, false).is_none());
        let planks = [
            stack("minecraft:oak_log", 0),
            stack("minecraft:oak_planks", 0),
        ];
        let second = names(&unlocks.update(index, &planks, false, false).unwrap());
        assert_eq!(second.len(), 16, "{second:?}");
        assert!(second.contains("minecraft:oak_planks_from_wood"));
        assert!(second.contains("WoodButton_recipeId"));
    }

    /// `postes` : une bannière noire (meta 0) ne débloque que sa propre recette de couleur.
    #[test]
    fn a_black_banner_unlocks_only_the_black_banner_recipe() {
        let index = loaded();
        let mut unlocks = RecipeUnlocks::default();
        let banner = [stack("minecraft:banner", 0)];
        assert_eq!(
            names(&unlocks.update(index, &banner, false, false).unwrap()),
            set(&["minecraft:black_banner"])
        );
    }

    /// Contextes 2 et 3 : bateaux dans l'eau, coffre au dixième objet.
    #[test]
    fn water_unlocks_boats_and_ten_items_unlock_the_chest() {
        let index = loaded();
        let mut unlocks = RecipeUnlocks::default();
        let boats = names(&unlocks.update(index, &[], true, false).unwrap());
        assert_eq!(boats.len(), 11, "{boats:?}");
        let items: Vec<ItemStack> = [
            "minecraft:dirt",
            "minecraft:iron_sword",
            "minecraft:iron_pickaxe",
            "minecraft:lapis_lazuli",
            "minecraft:stone",
            "minecraft:red_dye",
            "minecraft:iron_ingot",
            "minecraft:stick",
            "minecraft:diamond_sword",
        ]
        .iter()
        .map(|name| stack(name, 0))
        .collect();
        let nine = names(&unlocks.update(index, &items, false, false).unwrap());
        assert!(!nine.contains("minecraft:Chest_recipeId"));
        let mut ten = items.clone();
        ten.push(stack("minecraft:netherite_ingot", 0));
        let after = names(&unlocks.update(index, &ten, false, false).unwrap());
        assert!(after.contains("minecraft:Chest_recipeId"), "{after:?}");
    }

    /// Un joueur qui revient : ce qu'il a débloqué part avec les 20 recettes du contexte 1.
    #[test]
    fn saved_unlocks_come_back_at_the_next_connection() {
        let index = loaded();
        let mut unlocks = RecipeUnlocks::default();
        unlocks.update(index, &[stack("minecraft:oak_log", 0)], false, false);
        let restored = RecipeUnlocks::from_saved(unlocks.saved());
        let initial = names(&restored.initial_packet(index));
        assert_eq!(initial.len(), 23);
        assert!(initial.contains("minecraft:oak_planks"));
    }

    /// `survie-outils/regle-fabrication-limitee-seule` : sable reçu et grès fabriqué pendant `doLimitedCrafting`,
    /// aucun déblocage, ni pendant la règle ni après ; un objet nouveau débloque de nouveau.
    #[test]
    fn limited_crafting_unlocks_nothing_even_after_the_rule_ends() {
        let index = loaded();
        let mut unlocks = RecipeUnlocks::default();
        let sand = [stack("minecraft:sand", 0)];
        assert!(unlocks.update(index, &sand, false, true).is_none());
        let crafted = [stack("minecraft:sand", 0), stack("minecraft:sandstone", 0)];
        assert!(unlocks.update(index, &crafted, false, true).is_none());
        assert!(unlocks.update(index, &crafted, false, false).is_none());
        assert!(unlocks.saved().is_empty());
        let log = [
            stack("minecraft:sandstone", 0),
            stack("minecraft:oak_log", 0),
        ];
        assert!(names(&unlocks.update(index, &log, false, false).unwrap())
            .contains("minecraft:oak_planks"));
    }
}
