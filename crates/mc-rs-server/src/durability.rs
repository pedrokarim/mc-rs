//! Durabilité des objets, port de `.reference/PocketMine-MP/src/item/Durable.php`.
//!
//! L'usure est rangée dans la NBT de l'objet, entier `Damage` (PMMP `Durable::serializeCompoundTag`,
//! retiré quand il vaut 0) : c'est ce que lit le client pour sa barre d'usure. La `meta` d'un objet
//! durable reste 0 ; une `meta` non nulle venue d'une ancienne sauvegarde de mc-rs (qui y rangeait
//! l'usure) est reprise comme usure à la première écriture.
//!
//! Durabilités maximales : celles de PMMP (valeur vanilla + 1, l'objet casse quand l'usure atteint
//! le maximum). Pour les objets que PMMP ne connaît pas (arbalète, bouclier, élytres, masse…), la
//! même convention appliquée à la durabilité vanilla de Bedrock.

use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;

/// Paliers d'outils, PMMP `ToolTier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTier {
    Wood,
    Gold,
    Stone,
    Copper,
    Iron,
    Diamond,
    Netherite,
}

impl ToolTier {
    /// PMMP `ToolTier::getMaxDurability`.
    pub fn max_durability(self) -> u32 {
        match self {
            Self::Wood => 60,
            Self::Gold => 33,
            Self::Stone => 132,
            Self::Copper => 191,
            Self::Iron => 251,
            Self::Diamond => 1562,
            Self::Netherite => 2032,
        }
    }

    /// PMMP `ToolTier::getBaseAttackPoints` (dégâts d'une épée de ce palier).
    pub fn base_attack_points(self) -> u32 {
        match self {
            Self::Wood | Self::Gold => 5,
            Self::Stone | Self::Copper => 6,
            Self::Iron => 7,
            Self::Diamond => 8,
            Self::Netherite => 9,
        }
    }

    fn from_prefix(prefix: &str) -> Option<Self> {
        Some(match prefix {
            "wooden" => Self::Wood,
            "golden" => Self::Gold,
            "stone" => Self::Stone,
            "copper" => Self::Copper,
            "iron" => Self::Iron,
            "diamond" => Self::Diamond,
            "netherite" => Self::Netherite,
            _ => return None,
        })
    }
}

/// Famille d'outil (PMMP : une classe par famille).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolType {
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Sword,
}

/// Outil à palier reconnu par son nom.
#[derive(Debug, Clone, Copy)]
pub struct DurableInfo {
    pub tier: ToolTier,
    pub tool_type: ToolType,
}

impl DurableInfo {
    /// Dégâts de l'outil en mêlée (PMMP `getAttackPoints` des classes `Sword`, `Axe`, `Pickaxe`,
    /// `Shovel` ; `Hoe` garde la valeur par défaut d'`Item`, 1).
    pub fn attack_points(&self) -> u32 {
        let base = self.tier.base_attack_points();
        match self.tool_type {
            ToolType::Sword => base,
            ToolType::Axe => base - 1,
            ToolType::Pickaxe => base - 2,
            ToolType::Shovel => base - 3,
            ToolType::Hoe => 1,
        }
    }

    /// Usure subie en frappant une entité (PMMP `onAttackEntity`) : 1 pour l'épée et la houe, 2
    /// pour les outils de minage.
    pub fn attack_wear(&self) -> u32 {
        match self.tool_type {
            ToolType::Sword | ToolType::Hoe => 1,
            _ => 2,
        }
    }
}

/// Outil à palier (`minecraft:<palier>_<famille>`), `None` pour tout autre objet.
pub fn tool_info_by_name(name: &str) -> Option<DurableInfo> {
    let short = name.strip_prefix("minecraft:")?;
    let (prefix, kind) = short.rsplit_once('_')?;
    let tool_type = match kind {
        "pickaxe" => ToolType::Pickaxe,
        "axe" => ToolType::Axe,
        "shovel" => ToolType::Shovel,
        "hoe" => ToolType::Hoe,
        "sword" => ToolType::Sword,
        _ => return None,
    };
    Some(DurableInfo {
        tier: ToolTier::from_prefix(prefix)?,
        tool_type,
    })
}

/// Outil à palier d'après l'identifiant réseau.
pub fn durable_info(item_network_id: i32) -> Option<DurableInfo> {
    tool_info_by_name(crate::item_registry::item_name_by_id(item_network_id)?)
}

/// Lance : bonus de dégâts (`minecraft:damage`) et durabilité (`minecraft:durability`), composants de
/// l'ItemRegistry de BDS 1.26.70.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpearInfo {
    pub damage: u32,
    pub max_durability: u32,
}

impl SpearInfo {
    /// Dégâts d'un coup simple : 1, plus le bonus du composant (épée en fer : 1 + 6).
    pub fn attack_points(&self) -> u32 {
        1 + self.damage
    }
}

/// Usure d'une lance par coup simple, relevée sur BDS 1.26.70.3 (suite `objets`, `lance-*`).
pub const SPEAR_ATTACK_WEAR: u32 = 1;

/// Lance de nom `name`, `None` pour tout autre objet.
// shortcut: seul le coup simple est porté ; la charge (composant `minecraft:kinetic_weapon`) reste à faire
// quand le banc saura tenir l'objet en courant.
pub fn spear_info(name: &str) -> Option<SpearInfo> {
    let (damage, max_durability) = match name {
        "minecraft:wooden_spear" => (1, 60),
        "minecraft:stone_spear" => (2, 130),
        "minecraft:copper_spear" => (2, 190),
        "minecraft:iron_spear" => (3, 250),
        "minecraft:golden_spear" => (1, 30),
        "minecraft:diamond_spear" => (4, 1560),
        "minecraft:netherite_spear" => (5, 2030),
        _ => return None,
    };
    Some(SpearInfo {
        damage,
        max_durability,
    })
}

/// Durabilité maximale d'un objet d'après son nom, `None` s'il n'est pas durable.
pub fn max_durability_by_name(name: &str) -> Option<u32> {
    if let Some(info) = tool_info_by_name(name) {
        return Some(info.tier.max_durability());
    }
    if let Some(spear) = spear_info(name) {
        return Some(spear.max_durability);
    }
    if let Some(armor) = crate::armor::armor_info_by_name(name) {
        return Some(armor.max_durability);
    }
    Some(match name {
        // PMMP.
        "minecraft:shears" => 239,
        "minecraft:flint_and_steel" => 65,
        "minecraft:bow" => 385,
        "minecraft:fishing_rod" => 384,
        "minecraft:trident" => 251,
        // Hors PMMP : durabilité vanilla Bedrock + 1.
        "minecraft:crossbow" => 465,
        "minecraft:shield" => 337,
        "minecraft:elytra" => 433,
        "minecraft:carrot_on_a_stick" => 26,
        "minecraft:warped_fungus_on_a_stick" => 101,
        "minecraft:mace" => 501,
        "minecraft:brush" => 65,
        // Durable chez BDS 1.26.70.3 (`Damage` 0 au /give, suite `objets`, `pile-36`) ; Bedrock 64, + 1.
        "minecraft:wolf_armor" => 65,
        _ => return None,
    })
}

/// Durabilité maximale d'un objet, `None` s'il n'est pas durable.
pub fn max_durability(stack: &ItemStack) -> Option<u32> {
    max_durability_by_name(crate::item_registry::item_name_by_id(stack.id)?)
}

/// Usure actuelle (`Damage` de la NBT, ou `meta` héritée d'une ancienne sauvegarde).
pub fn damage_of(stack: &ItemStack) -> u32 {
    let nbt = crate::item_extra_data::nbt_int(stack, "Damage").unwrap_or(0);
    (nbt.max(0) as u32).max(if max_durability(stack).is_some() {
        stack.meta
    } else {
        0
    })
}

/// Écrit l'usure dans la NBT (PMMP `Durable::setDamage` + `serializeCompoundTag`).
pub fn set_damage(stack: &mut ItemStack, damage: u32) {
    stack.meta = 0;
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        if damage == 0 {
            nbt.remove("Damage");
        } else {
            nbt.insert(
                "Damage".to_string(),
                mc_rs_nbt::NbtTag::Int(damage.min(i32::MAX as u32) as i32),
            );
        }
    });
}

/// Raccommodage sur BDS 1.26.66.1 (`cx-enchant-mending-binding-v3-bds`).
/// Chaque XP peut réparer deux points. Seules les paires réparées dépensent un XP.
pub(crate) fn repair_with_experience(stack: &mut ItemStack, damage: u32, experience: u32) -> u32 {
    let restored = damage.min(experience.saturating_mul(2));
    set_damage(stack, damage - restored);
    experience - restored / 2
}

/// Ajoute `amount` d'usure, sans Solidité (déjà déduite par l'appelant). Renvoie vrai si l'objet
/// est cassé : l'appelant le retire alors de l'inventaire (PMMP `Durable::onBroken` : `pop`).
pub fn apply_damage(stack: &mut ItemStack, amount: u32) -> bool {
    let Some(max) = max_durability(stack) else {
        return false;
    };
    if crate::item_extra_data::nbt_int(stack, "Unbreakable").unwrap_or(0) != 0 {
        return false;
    }
    let new_damage = (damage_of(stack) + amount).min(max);
    set_damage(stack, new_damage);
    new_damage >= max
}

/// `Durable::applyDamage` complet : Solidité (`getUnbreakingDamageReduction`, version armure pour
/// les pièces d'armure) puis usure. Renvoie vrai si l'objet est cassé.
pub fn apply_damage_with_unbreaking(
    stack: &mut ItemStack,
    amount: u32,
    rng: &mut impl Rng,
) -> bool {
    if max_durability(stack).is_none() || is_broken(stack) {
        return false;
    }
    let level = crate::item_extra_data::enchantment_level(
        stack,
        crate::enchantments::EnchantmentKind::Unbreaking,
    );
    let is_armor = crate::item_registry::item_name_by_id(stack.id)
        .and_then(crate::armor::armor_info_by_name)
        .is_some();
    let negated = unbreaking_negated(amount, level, is_armor, rng);
    apply_damage(stack, amount - negated)
}

/// Points d'usure annulés par Solidité. Outils : chaque point est annulé si `aléa > 1/(niv+1)`
/// (PMMP `Durable`). Armure : en plus, seulement si `mt_rand(1, 100) > 60` (PMMP `Armor`).
pub fn unbreaking_negated(amount: u32, level: u8, is_armor: bool, rng: &mut impl Rng) -> u32 {
    if level == 0 {
        return 0;
    }
    let chance = 1.0 / (f64::from(level) + 1.0);
    (0..amount)
        .filter(|_| (!is_armor || rng.gen_range(1..=100) > 60) && rng.gen::<f64>() > chance)
        .count() as u32
}

/// PMMP `Durable::isBroken`.
pub fn is_broken(stack: &ItemStack) -> bool {
    match max_durability(stack) {
        Some(max) => damage_of(stack) >= max,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_registry::required_item_id;

    fn stack(name: &str) -> ItemStack {
        ItemStack {
            id: required_item_id(name),
            count: 1,
            meta: 0,
            block_runtime_id: 0,
            extra_data: Vec::new(),
        }
    }

    #[test]
    fn pmmp_max_durabilities() {
        assert_eq!(max_durability_by_name("minecraft:wooden_pickaxe"), Some(60));
        assert_eq!(
            max_durability_by_name("minecraft:netherite_sword"),
            Some(2032)
        );
        assert_eq!(max_durability_by_name("minecraft:bow"), Some(385));
        assert_eq!(
            max_durability_by_name("minecraft:diamond_chestplate"),
            Some(529)
        );
        assert_eq!(max_durability_by_name("minecraft:stick"), None);
    }

    #[test]
    fn attack_points_follow_pmmp() {
        let sword = tool_info_by_name("minecraft:diamond_sword").unwrap();
        assert_eq!(sword.attack_points(), 8);
        let axe = tool_info_by_name("minecraft:iron_axe").unwrap();
        assert_eq!(axe.attack_points(), 6);
        let shovel = tool_info_by_name("minecraft:wooden_shovel").unwrap();
        assert_eq!(shovel.attack_points(), 2);
        assert_eq!(
            tool_info_by_name("minecraft:golden_hoe")
                .unwrap()
                .attack_points(),
            1
        );
    }

    #[test]
    fn damage_goes_to_nbt_and_breaks_at_max() {
        let mut s = stack("minecraft:wooden_sword");
        assert!(!apply_damage(&mut s, 10));
        assert_eq!(s.meta, 0);
        assert_eq!(crate::item_extra_data::nbt_int(&s, "Damage"), Some(10));
        assert_eq!(damage_of(&s), 10);
        assert!(apply_damage(&mut s, 100));
        assert!(is_broken(&s));
        set_damage(&mut s, 0);
        assert_eq!(crate::item_extra_data::nbt_int(&s, "Damage"), None);
    }

    #[test]
    fn legacy_meta_damage_is_migrated() {
        let mut s = stack("minecraft:iron_pickaxe");
        s.meta = 5;
        assert_eq!(damage_of(&s), 5);
        apply_damage(&mut s, 1);
        assert_eq!(s.meta, 0);
        assert_eq!(damage_of(&s), 6);
    }

    #[test]
    fn mending_spends_experience_for_pairs_of_repaired_points() {
        for (damage, experience, remaining_damage, remaining_experience) in [
            (1, 1, 0, 1),
            (2, 1, 0, 0),
            (3, 3, 0, 2),
            (5, 3, 0, 1),
            (11, 3, 5, 0),
        ] {
            let mut item = stack("minecraft:diamond_pickaxe");
            item.meta = damage;
            assert_eq!(
                repair_with_experience(&mut item, damage, experience),
                remaining_experience
            );
            assert_eq!(damage_of(&item), remaining_damage);
            assert_eq!(item.meta, 0);
        }
    }

    #[test]
    fn shield_keeps_blocking_tick_trailer() {
        let mut s = stack("minecraft:shield");
        apply_damage(&mut s, 3);
        // NBT + listes + i64 de fin.
        assert_eq!(&s.extra_data[s.extra_data.len() - 8..], &[0; 8]);
        assert_eq!(damage_of(&s), 3);
    }

    #[test]
    fn unbreaking_without_level_negates_nothing() {
        let mut rng = rand::thread_rng();
        assert_eq!(unbreaking_negated(10, 0, false, &mut rng), 0);
        let negated = unbreaking_negated(10_000, 3, false, &mut rng);
        // Probabilité 3/4 par point.
        assert!((7000..8000).contains(&negated), "{negated}");
        let negated = unbreaking_negated(10_000, 3, true, &mut rng);
        // Armure : 0,4 × 3/4 = 0,3.
        assert!((2500..3500).contains(&negated), "{negated}");
    }
}
