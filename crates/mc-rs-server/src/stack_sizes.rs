//! Taille maximale d'une pile d'objets.
//!
//! Valeurs relevées sur BDS 1.26.70.3 par les harnais `pile-*` de la suite `objets` (`/give` de 17 exemplaires,
//! 2 pour un objet qui ne s'empile pas) : les 436 objets de `dev-docs/inventaire/objets.toml`.

/// Default stack size.
pub const DEFAULT_STACK: u16 = 64;

/// Items that don't stack (tools, armor, bows, etc.)
pub fn max_stack_size(item: &str) -> u16 {
    match item {
        // Tools (non-stackable)
        s if s.contains("_pickaxe")
            || s.contains("_axe")
            || s.contains("_shovel")
            || s.contains("_sword")
            || s.contains("_hoe") =>
        {
            1
        }
        // Armor
        s if s.contains("_helmet")
            || s.contains("_chestplate")
            || s.contains("_leggings")
            || s.contains("_boots") =>
        {
            1
        }
        // Familles relevées sur BDS 1.26.70.3 (suite `objets`).
        s if s.ends_with("_boat")
            || s.ends_with("_raft")
            || s.ends_with("_minecart")
            || s.ends_with("_spear")
            || s.ends_with("_horse_armor")
            || s.ends_with("_nautilus_armor")
            || s.ends_with("_harness")
            || s.ends_with("bundle")
            || s.ends_with("_banner_pattern")
            || s.ends_with("_stew")
            || s.ends_with("_soup")
            || s.starts_with("minecraft:music_disc_") =>
        {
            1
        }
        s if s.ends_with("_cushion") || s.ends_with("_sign") && !s.ends_with("_hanging_sign") => 16,
        // Bows, arrows aren't here — items like bow.
        "minecraft:bow"
        | "minecraft:crossbow"
        | "minecraft:trident"
        | "minecraft:shield"
        | "minecraft:fishing_rod"
        | "minecraft:carrot_on_a_stick"
        | "minecraft:warped_fungus_on_a_stick"
        | "minecraft:elytra"
        | "minecraft:shears"
        | "minecraft:flint_and_steel"
        | "minecraft:water_bucket"
        | "minecraft:lava_bucket"
        | "minecraft:milk_bucket"
        | "minecraft:cod_bucket"
        | "minecraft:pufferfish_bucket"
        | "minecraft:salmon_bucket"
        | "minecraft:tropical_fish_bucket"
        | "minecraft:axolotl_bucket"
        | "minecraft:tadpole_bucket"
        | "minecraft:powder_snow_bucket"
        | "minecraft:sulfur_cube_bucket"
        | "minecraft:brush"
        | "minecraft:mace"
        | "minecraft:spyglass"
        | "minecraft:enchanted_book"
        | "minecraft:saddle"
        | "minecraft:minecart"
        | "minecraft:chest_minecart"
        | "minecraft:hopper_minecart"
        | "minecraft:tnt_minecart"
        | "minecraft:furnace_minecart"
        | "minecraft:oak_boat"
        | "minecraft:spruce_boat"
        | "minecraft:birch_boat"
        | "minecraft:jungle_boat"
        | "minecraft:acacia_boat"
        | "minecraft:dark_oak_boat"
        | "minecraft:mangrove_boat"
        | "minecraft:cherry_boat"
        | "minecraft:bamboo_raft"
        | "minecraft:written_book"
        | "minecraft:writable_book"
        | "minecraft:knowledge_book"
        | "minecraft:potion"
        | "minecraft:splash_potion"
        | "minecraft:lingering_potion"
        | "minecraft:cake"
        | "minecraft:bed"
        | "minecraft:conduit"
        | "minecraft:goat_horn"
        | "minecraft:totem_of_undying"
        | "minecraft:wolf_armor" => 1,
        // Piles de 16 (le seau vide compris) ; le support d'armure et le cristal de l'End vont jusqu'à 64.
        "minecraft:snowball"
        | "minecraft:egg"
        | "minecraft:blue_egg"
        | "minecraft:brown_egg"
        | "minecraft:ender_pearl"
        | "minecraft:honey_bottle"
        | "minecraft:ice_ball"
        | "minecraft:bucket"
        | "minecraft:banner" => 16,
        _ => DEFAULT_STACK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_unstackable() {
        assert_eq!(max_stack_size("minecraft:iron_sword"), 1);
    }

    #[test]
    fn families_measured_on_bds() {
        assert_eq!(max_stack_size("minecraft:oak_chest_boat"), 1);
        assert_eq!(max_stack_size("minecraft:music_disc_cat"), 1);
        assert_eq!(max_stack_size("minecraft:red_cushion"), 16);
        assert_eq!(max_stack_size("minecraft:poplar_sign"), 16);
        assert_eq!(max_stack_size("minecraft:bucket"), 16);
        assert_eq!(max_stack_size("minecraft:armor_stand"), 64);
        assert_eq!(max_stack_size("minecraft:end_crystal"), 64);
    }

    #[test]
    fn stone_stacks_64() {
        assert_eq!(max_stack_size("minecraft:stone"), 64);
    }
}
