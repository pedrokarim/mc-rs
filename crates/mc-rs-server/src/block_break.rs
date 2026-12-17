//! Règles de cassage des blocs : outil compatible, temps de cassage, drops, XP, usure de l'outil.
//!
//! Port de PMMP : `BlockBreakInfo` (`isToolCompatible`, `getBreakTime`), `Block::getDrops` /
//! `getXpDropForTool`, `Item::onDestroyBlock`, `Durable::applyDamage`. Vitesse des outils et effets relevés sur
//! BDS 1.26.70.3 (suite de banc `casse-vitesses`).
//! Données par état de la palette dans `data/block_break.json`, produites par
//! `scripts/pmmp/export_block_break_data.php` : drops calculés par PMMP lui-même, dureté et outil requis
//! de BDS (dump d'Allay).
//!
//! Les drops viennent d'abord de `data/block_drops_bds.json` : drops observés sur BDS 1.26.66.1 pour
//! chaque état, avec chaque outil (`scripts/dev/build_bds_drops.py`), tirés selon les fréquences
//! observées pour les blocs aléatoires. PMMP ne sert plus qu'aux états absents de ce relevé. Méthode et
//! écarts : `dev-docs/36-CASSAGE-DE-BLOCS.md`.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;
use serde::Deserialize;

use crate::enchantments::EnchantmentKind;
use crate::item_extra_data::ItemExtraData;
use crate::world::block_registry::BLOCKS;

/// Bits de type d'outil (PMMP `BlockToolType`).
pub mod tool_type {
    pub const NONE: u8 = 0;
    pub const SWORD: u8 = 1 << 0;
    pub const SHOVEL: u8 = 1 << 1;
    pub const PICKAXE: u8 = 1 << 2;
    pub const AXE: u8 = 1 << 3;
    pub const SHEARS: u8 = 1 << 4;
    pub const HOE: u8 = 1 << 5;
}

const DATA_JSON: &str = include_str!("../data/block_break.json");

/// PMMP `BlockBreakInfo::COMPATIBLE_TOOL_MULTIPLIER` / `INCOMPATIBLE_TOOL_MULTIPLIER`.
const COMPATIBLE_TOOL_MULTIPLIER: f32 = 1.5;
const INCOMPATIBLE_TOOL_MULTIPLIER: f32 = 5.0;

/// Caractéristiques d'un outil (PMMP `Item::getBlockToolType`, `getBlockToolHarvestLevel`,
/// `getMiningEfficiency` sans enchantement, `Durable::getMaxDurability`).
#[derive(Debug, Clone, Deserialize)]
pub struct ToolInfo {
    pub tool_type: u8,
    pub harvest_level: u8,
    pub efficiency_correct: f32,
    pub efficiency_incorrect: f32,
    pub max_durability: Option<u32>,
}

/// Un item rendu par un bloc cassé.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DropItem {
    pub item: String,
    #[serde(default)]
    pub meta: u32,
    #[serde(default = "one")]
    pub count: u16,
    /// Runtime ID de l'état de bloc pour un item bloc.
    pub block: Option<u32>,
}

fn one() -> u16 {
    1
}

/// Drops d'un scénario : liste fixe calculée par PMMP, ou règle à porter à part.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum DropList {
    Fixed(Vec<DropItem>),
    /// `"random"` : drops aléatoires (Fortune, chances) ; `"world"` : drops lus dans la tuile.
    Rule(String),
}

/// Drops par outil utilisé (PMMP `Block::getDrops` avec chaque famille d'outil).
#[derive(Debug, Clone, Deserialize)]
pub struct Drops {
    pub hand: DropList,
    pub pickaxe: DropList,
    pub axe: DropList,
    pub shovel: DropList,
    pub hoe: DropList,
    pub sword: DropList,
    pub shears: DropList,
    pub silk_touch: DropList,
    pub incompatible: DropList,
    pub incompatible_silk_touch: DropList,
}

/// XP d'un bloc (PMMP `getXpDropAmount` : constante, ou `mt_rand(min, max)`).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum XpDrop {
    Fixed(u32),
    Range { min: u32, max: u32 },
}

/// Données de cassage d'un état de bloc.
#[derive(Debug, Clone, Deserialize)]
pub struct BreakProfile {
    /// `"pmmp"` (bloc connu de PMMP) ou `"bds"` (données de BDS seules, sans drops).
    pub source: String,
    /// Classe PMMP du bloc.
    pub class: Option<String>,
    pub hardness: f32,
    /// Résistance aux explosions, à l'échelle de PMMP (5 × celle de BDS).
    pub blast_resistance: f32,
    pub tool_type: u8,
    /// BDS `requiresCorrectToolForDrops` : choisit le multiplicateur de vitesse.
    pub requires_correct_tool: bool,
    pub harvest_level: u8,
    pub drops: Option<Drops>,
    #[serde(default)]
    pub affected_by_silk_touch: bool,
    pub xp: Option<XpDrop>,
}

#[derive(Deserialize)]
struct RawData {
    tools: HashMap<String, ToolInfo>,
    profiles: Vec<BreakProfile>,
    states: Vec<u32>,
}

static DATA: LazyLock<RawData> = LazyLock::new(|| {
    let data: RawData = serde_json::from_str(DATA_JSON).expect("block_break.json valide");
    assert_eq!(
        data.states.len(),
        crate::world::block_registry_data::PALETTE_STATE_COUNT as usize,
        "block_break.json ne correspond pas à la palette : relancer scripts/pmmp/export_block_break_data.php"
    );
    data
});

const BDS_DROPS_JSON: &str = include_str!("../data/block_drops_bds.json");

/// Un résultat observé sur BDS : items rendus par un tirage, et nombre de tirages qui l'ont donné.
#[derive(Debug, Clone, Deserialize)]
pub struct BdsOutcome {
    pub weight: u32,
    pub items: Vec<DropItem>,
}

/// Drops observés pour un état, par clé d'outil (`main`, `iron_pickaxe`, `netherite_pickaxe+fortune3`…).
pub type BdsTable = HashMap<String, Vec<BdsOutcome>>;

#[derive(Deserialize)]
struct BdsDrops {
    tables: Vec<BdsTable>,
    /// Indice de table par runtime ID, -1 sans relevé.
    states: Vec<i32>,
}

static BDS_DROPS: LazyLock<BdsDrops> = LazyLock::new(|| {
    let data: BdsDrops = serde_json::from_str(BDS_DROPS_JSON).expect("block_drops_bds.json valide");
    assert_eq!(
        data.states.len(),
        crate::world::block_registry_data::PALETTE_STATE_COUNT as usize,
        "block_drops_bds.json ne correspond pas à la palette : refaire le relevé (scripts/dev/build_bds_drops.py)"
    );
    data
});

const LOOT_TABLES_JSON: &str = include_str!("../data/block_loot_tables.json");

/// Butin écrit dans le pack vanilla de BDS (`loot_tables/blocks/`) pour les blocs que le relevé ne couvre pas :
/// doubles dalles data-driven, que `setblock` refuse (`scripts/dev/build_block_loot.py`). Par nom de bloc.
static LOOT_TABLES: LazyLock<HashMap<String, Vec<DropItem>>> = LazyLock::new(|| {
    let mut tables: HashMap<String, Vec<DropItem>> =
        serde_json::from_str(LOOT_TABLES_JSON).expect("block_loot_tables.json valide");
    for item in tables.values_mut().flatten() {
        item.block = crate::block::interact::block_for_item(&item.item);
    }
    tables
});

/// Butin du pack vanilla de BDS pour un état sans relevé.
pub fn loot_table(runtime_id: u32) -> Option<&'static [DropItem]> {
    LOOT_TABLES
        .get(BLOCKS.name_for(runtime_id)?)
        .map(Vec::as_slice)
}

/// Drops observés sur BDS pour un état, s'il a été relevé.
pub fn bds_table(runtime_id: u32) -> Option<&'static BdsTable> {
    let index = *BDS_DROPS.states.get(runtime_id as usize)?;
    BDS_DROPS.tables.get(usize::try_from(index).ok()?)
}

/// Données de cassage d'un état (runtime ID de la palette).
pub fn profile(runtime_id: u32) -> Option<&'static BreakProfile> {
    let index = *DATA.states.get(runtime_id as usize)?;
    DATA.profiles.get(index as usize)
}

/// Item tenu, vu par les règles de cassage.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeldTool {
    pub tool_type: u8,
    pub harvest_level: u8,
    efficiency_correct: f32,
    pub efficiency: u8,
    pub silk_touch: bool,
    pub fortune: u8,
    pub unbreaking: u8,
    /// Masse : relevée à part sur BDS (tag `minecraft:is_mace_item_destructible`), absente des outils de PMMP.
    pub mace: bool,
}

impl HeldTool {
    /// Main nue (PMMP `VanillaItems::AIR()`).
    pub fn hand() -> Self {
        Self {
            efficiency_correct: 1.0,
            ..Self::default()
        }
    }

    pub fn from_stack(stack: &ItemStack) -> Self {
        let mut held = Self::hand();
        if stack.is_air() {
            return held;
        }
        let name = crate::item_registry::item_name_by_id(stack.id);
        held.mace = name == Some("minecraft:mace");
        if let Some(info) = name.and_then(|name| DATA.tools.get(name)) {
            held.tool_type = info.tool_type;
            held.harvest_level = info.harvest_level;
            held.efficiency_correct = info.efficiency_correct;
        }
        if let Some(extra) = ItemExtraData::parse(&stack.extra_data) {
            held.efficiency = extra.enchantment_level(EnchantmentKind::Efficiency);
            held.silk_touch = extra.enchantment_level(EnchantmentKind::SilkTouch) > 0;
            held.fortune = extra.enchantment_level(EnchantmentKind::Fortune);
            held.unbreaking = extra.enchantment_level(EnchantmentKind::Unbreaking);
        }
        held
    }

    /// Vitesse de l'outil sur le bloc, relevée sur BDS 1.26.70.3 (suite `casse-vitesses`), dont les règles
    /// sont celles de l'édition Java : l'outil adapté (tags `is_*_item_destructible`) donne l'efficacité de son
    /// rang ; l'épée 15 sur la toile, 1,5 sur les blocs de `SpeedGroup::is_sword_efficient`, l'infini sur le
    /// bambou, 1 ailleurs ; les cisailles 15 sur la toile et les feuilles, 5 sur la laine, 2 sur la liane et
    /// le lichen lumineux, 1 ailleurs. Efficacité ajoute niveau² + 1 dès que la vitesse dépasse 1.
    fn mining_speed(&self, profile: &BreakProfile, group: SpeedGroup) -> f32 {
        let correct = profile.tool_type & self.tool_type != 0;
        let speed = if self.tool_type == tool_type::SWORD {
            match group {
                SpeedGroup::SwordInstant => return f32::INFINITY,
                _ if correct => self.efficiency_correct,
                _ if group.is_sword_efficient() => 1.5,
                _ => 1.0,
            }
        } else if self.tool_type == tool_type::SHEARS {
            match group {
                SpeedGroup::Web | SpeedGroup::Leaves => 15.0,
                SpeedGroup::Wool => 5.0,
                SpeedGroup::VineOrLichen => 2.0,
                _ => 1.0,
            }
        } else if correct {
            self.efficiency_correct
        } else {
            1.0
        };
        if speed > 1.0 && self.efficiency > 0 {
            speed + f32::from(self.efficiency).powi(2) + 1.0
        } else {
            speed
        }
    }
}

/// Blocs où l'épée ou les cisailles ont une vitesse propre chez BDS (§ 1 de la doc 36, « Vitesses relevées
/// sur BDS »).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpeedGroup {
    #[default]
    None,
    /// Toile d'araignée : cisailles 15 (l'épée y est l'outil adapté, 15 aussi).
    Web,
    /// Feuilles (tag `minecraft:leaves` de BDS) : cisailles 15, épée 1,5.
    Leaves,
    /// Laine, en bloc, dalle et escalier : cisailles 5.
    Wool,
    /// Liane et lichen lumineux : cisailles 2, épée 1,5.
    VineOrLichen,
    /// Épée 1,5 : citrouilles, pastèque, cacao, grande foliole, tapis de mousse (pas celui de mousse pâle),
    /// plante et fleur de chorus.
    SwordEfficient,
    /// Épée instantanée : bambou et pousse de bambou.
    SwordInstant,
}

impl SpeedGroup {
    fn is_sword_efficient(self) -> bool {
        matches!(
            self,
            Self::Leaves | Self::VineOrLichen | Self::SwordEfficient
        )
    }

    fn of_name(name: &str) -> Self {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        match name {
            "web" => Self::Web,
            "vine" | "glow_lichen" => Self::VineOrLichen,
            "pumpkin" | "carved_pumpkin" | "lit_pumpkin" | "melon_block" | "cocoa"
            | "big_dripleaf" | "moss_carpet" | "chorus_plant" | "chorus_flower" => {
                Self::SwordEfficient
            }
            "bamboo" | "bamboo_sapling" => Self::SwordInstant,
            _ if name.ends_with("_leaves") || name == "azalea_leaves_flowered" => Self::Leaves,
            _ if name.ends_with("_wool")
                || name.ends_with("_wool_slab")
                || name.ends_with("_wool_double_slab")
                || name.ends_with("_wool_stairs") =>
            {
                Self::Wool
            }
            _ => Self::None,
        }
    }
}

/// Groupe de vitesse d'un état (runtime ID de la palette).
pub fn speed_group(runtime_id: u32) -> SpeedGroup {
    BLOCKS
        .name_for(runtime_id)
        .map(SpeedGroup::of_name)
        .unwrap_or_default()
}

/// Résultat de `drops` : liste calculée, ou règle pas encore portée dans mc-rs.
#[derive(Debug, Clone, PartialEq)]
pub enum DropOutcome<'a> {
    Items(&'a [DropItem]),
    Unported,
}

impl BreakProfile {
    /// PMMP `BlockBreakInfo::isBreakable`.
    pub fn is_breakable(&self) -> bool {
        self.hardness >= 0.0
    }

    /// PMMP `BlockBreakInfo::breaksInstantly`.
    pub fn breaks_instantly(&self) -> bool {
        self.hardness == 0.0
    }

    /// PMMP `BlockBreakInfo::isToolCompatible` : le bloc rend ses drops normaux avec cet outil.
    pub fn is_tool_compatible(&self, tool: &HeldTool) -> bool {
        if self.hardness < 0.0 {
            return false;
        }
        self.tool_type == tool_type::NONE
            || self.harvest_level == 0
            || (self.tool_type & tool.tool_type != 0 && tool.harvest_level >= self.harvest_level)
    }

    /// Multiplicateur de dureté (PMMP `BlockBreakInfo::getBreakTime`), qui suit BDS (Allay
    /// `BlockBaseComponentImpl::calculateBreakTime`) : rapide si l'outil est compatible ou si le bloc
    /// n'exige pas d'outil. Il ne diffère de PMMP que sur les améthystes, que PMMP modélise par « outil
    /// requis » pour leurs drops.
    fn hardness_multiplier(&self, tool: &HeldTool) -> f32 {
        if self.is_tool_compatible(tool) || !self.requires_correct_tool {
            COMPATIBLE_TOOL_MULTIPLIER
        } else {
            INCOMPATIBLE_TOOL_MULTIPLIER
        }
    }

    /// Temps de cassage en secondes, au sol, sans effet. La vitesse de l'outil suit BDS
    /// (`HeldTool::mining_speed`).
    pub fn break_time(&self, tool: &HeldTool, group: SpeedGroup) -> f32 {
        self.hardness * self.hardness_multiplier(tool) / tool.mining_speed(self, group)
    }

    /// Drops du bloc cassé avec `tool` (PMMP `Block::getDrops`).
    pub fn drops(&self, tool: &HeldTool) -> DropOutcome<'_> {
        let Some(drops) = &self.drops else {
            return DropOutcome::Unported;
        };
        let list = if self.is_tool_compatible(tool) {
            if self.affected_by_silk_touch && tool.silk_touch {
                &drops.silk_touch
            } else {
                match tool.tool_type {
                    tool_type::PICKAXE => &drops.pickaxe,
                    tool_type::AXE => &drops.axe,
                    tool_type::SHOVEL => &drops.shovel,
                    tool_type::HOE => &drops.hoe,
                    tool_type::SWORD => &drops.sword,
                    tool_type::SHEARS => &drops.shears,
                    _ => &drops.hand,
                }
            }
        } else if tool.silk_touch {
            &drops.incompatible_silk_touch
        } else {
            &drops.incompatible
        };
        match list {
            DropList::Fixed(items) => DropOutcome::Items(items),
            DropList::Rule(_) => DropOutcome::Unported,
        }
    }

    /// XP rendue (PMMP `Block::getXpDropForTool`) : aucune avec Toucher de soie ou un outil incompatible.
    pub fn xp_drop(&self, tool: &HeldTool, rng: &mut impl Rng) -> u32 {
        if tool.silk_touch || !self.is_tool_compatible(tool) {
            return 0;
        }
        match self.xp {
            None => 0,
            Some(XpDrop::Fixed(xp)) => xp,
            Some(XpDrop::Range { min, max }) => rng.gen_range(min..=max),
        }
    }
}

/// Blocs inconnus de PMMP qui ne rendent rien à la main chez BDS 1.26.70.3 (`blocs-masse/plantes-1`), sans relevé de
/// drops : eux-mêmes aux cisailles, comme vanilla.
// shortcut: drop aux cisailles repris de vanilla, à relever sur BDS au prochain relevé des drops (bds-capture drops).
const SHEARS_ONLY: &[&str] = &["pale_hanging_moss"];

/// XP des blocs que PMMP ne connaît pas, relevée sur BDS 1.26.70.3 (`blocs-masse/sculk` : trois orbes de 3, 1 et 1
/// points par bloc cassé à la houe, comme vanilla `ConstantInt.of(5)`).
const BDS_FIXED_XP: &[(&str, u32)] = &[
    ("sculk_catalyst", 5),
    ("sculk_sensor", 5),
    ("calibrated_sculk_sensor", 5),
    ("sculk_shrieker", 5),
];

/// XP rendue par le cassage de l'état `runtime_id` : celle de PMMP, ou celle relevée sur BDS (`BDS_FIXED_XP`) pour un
/// bloc qu'il ne connaît pas, aux mêmes conditions (ni Toucher de soie ni outil incompatible).
pub fn xp_for(runtime_id: u32, profile: &BreakProfile, tool: &HeldTool, rng: &mut impl Rng) -> u32 {
    if profile.xp.is_none() {
        let short = crate::block::state::short_name(runtime_id);
        if let Some(&(_, xp)) = BDS_FIXED_XP.iter().find(|(name, _)| *name == short) {
            return if tool.silk_touch || !profile.is_tool_compatible(tool) {
                0
            } else {
                xp
            };
        }
    }
    profile.xp_drop(tool, rng)
}

/// Usure infligée à l'outil par le cassage (PMMP `Item::onDestroyBlock`) : 1 pour pioche, hache,
/// pelle et houe, 2 pour l'épée, sauf bloc instantané ; 1 pour les cisailles dans tous les cas.
pub fn destroy_damage(profile: &BreakProfile, tool: &HeldTool) -> u32 {
    match tool.tool_type {
        tool_type::SHEARS => 1,
        _ if profile.breaks_instantly() => 0,
        tool_type::SWORD => 2,
        tool_type::PICKAXE | tool_type::AXE | tool_type::SHOVEL | tool_type::HOE => 1,
        _ => 0,
    }
}

/// Points d'usure annulés par Solidité (PMMP `Durable::getUnbreakingDamageReduction`) : chaque point
/// est annulé si un tirage dépasse 1 / (niveau + 1).
pub fn unbreaking_reduction(amount: u32, unbreaking: u8, rng: &mut impl Rng) -> u32 {
    if unbreaking == 0 {
        return 0;
    }
    let chance = 1.0 / (f32::from(unbreaking) + 1.0);
    (0..amount).filter(|_| rng.gen::<f32>() > chance).count() as u32
}

/// Conditions du joueur qui modulent la vitesse de cassage.
#[derive(Debug, Clone, Copy, Default)]
pub struct MinerState {
    pub on_ground: bool,
    pub flying: bool,
    /// Yeux sous l'eau sans Affinité aquatique sur le casque.
    pub underwater_without_aqua_affinity: bool,
    /// Niveaux d'effet (amplificateur + 1), 0 sans l'effet.
    pub haste: u32,
    pub conduit_power: u32,
    pub mining_fatigue: u32,
}

/// Progression par tick, 1 = bloc cassé (PMMP `SurvivalBlockBreakHandler::calculateBreakProgressPerTick`).
/// Effets relevés sur BDS 1.26.70.3 : Célérité et Puissance du conduit × (1 + 0,2 × niveau), le plus fort
/// des deux seulement (Allay) ; Fatigue de minage × 0,3^niveau. BDS 1.26.66.1 appliquait encore
/// × (1 + 0,2 L) × 1,2^L et × 0,21^L, comme PMMP.
pub fn break_progress_per_tick(
    profile: &BreakProfile,
    group: SpeedGroup,
    tool: &HeldTool,
    miner: &MinerState,
) -> f32 {
    if !profile.is_breakable() {
        return 0.0;
    }
    let speed = tool.mining_speed(profile, group);
    if profile.hardness == 0.0 || speed.is_infinite() {
        return 1.0;
    }
    // Ordre des opérations en f32 de BDS : vitesse × effets / (dureté × multiplicateur × 20). Il redonne
    // au point près les vitesses relevées (`casse-vitesses`) ; 1 / temps donne 39 320 au lieu de 39 321
    // pour la glace compacte à la pioche en netherite.
    let mut denominator = profile.hardness * profile.hardness_multiplier(tool) * 20.0;
    if !miner.on_ground && !miner.flying {
        denominator *= 5.0;
    }
    if miner.underwater_without_aqua_affinity {
        denominator *= 5.0;
    }
    let mut effects = 1.0f64;
    let haste = miner.haste.max(miner.conduit_power);
    if haste > 0 {
        effects *= 1.0 + 0.2 * f64::from(haste);
    }
    if miner.mining_fatigue > 0 {
        effects *= 0.3f64.powi(miner.mining_fatigue as i32);
    }
    speed * effects as f32 / denominator
}

/// Outil relevé sur BDS qui représente `tool` (clés de `block_drops_bds.json`).
///
/// Le relevé couvre la main nue, les pioches de chaque rang, une hache, une pelle, une houe et une épée en
/// bois (aucun bloc vanilla n'exige un rang pour ces outils), la masse, les cisailles, et Toucher de soie
/// et Fortune I à III sur une pioche en netherite. L'enchantement ne compte que si l'outil tenu est
/// compatible avec le bloc : il agit alors comme sur la pioche relevée (BDS applique Toucher de soie et
/// Fortune quel que soit l'outil, gravier et pelle compris) ; sinon, le bloc rend ce que rend l'outil sans
/// enchantement.
pub fn bds_tool_key(profile: &BreakProfile, tool: &HeldTool) -> String {
    let compatible = profile.is_tool_compatible(tool);
    if compatible && tool.silk_touch {
        return "netherite_pickaxe+silk_touch1".to_string();
    }
    if compatible && tool.fortune > 0 {
        return format!("netherite_pickaxe+fortune{}", tool.fortune.min(3));
    }
    let key = match tool.tool_type {
        // Rangs de récolte de PMMP : bois 1, or 2, pierre et cuivre 3, fer 4, diamant 5, netherite 6.
        tool_type::PICKAXE => match tool.harvest_level {
            0..=2 => "wooden_pickaxe",
            3 => "stone_pickaxe",
            4 => "iron_pickaxe",
            5 => "diamond_pickaxe",
            _ => "netherite_pickaxe",
        },
        tool_type::AXE => "wooden_axe",
        tool_type::SHOVEL => "wooden_shovel",
        tool_type::HOE => "wooden_hoe",
        tool_type::SWORD => "wooden_sword",
        tool_type::SHEARS => "shears",
        _ if tool.mace => "mace",
        _ => "main",
    };
    key.to_string()
}

/// Tire un résultat selon les fréquences observées sur BDS.
fn pick_outcome<'a>(outcomes: &'a [BdsOutcome], rng: &mut impl Rng) -> Option<&'a BdsOutcome> {
    let total: u32 = outcomes.iter().map(|o| o.weight).sum();
    if total == 0 {
        return None;
    }
    let mut roll = rng.gen_range(0..total);
    outcomes.iter().find(|o| {
        if roll < o.weight {
            return true;
        }
        roll -= o.weight;
        false
    })
}

/// Drops d'un bloc cassé avec `tool`, en piles réseau : relevé de BDS d'abord, puis butin du pack vanilla de BDS
/// (doubles dalles data-driven), puis données de PMMP pour les états non relevés. Pour une règle que PMMP ne fixe pas (drops aléatoires, lus dans la tuile, bloc
/// inconnu de PMMP), repli sur l'ancienne table `inventory::block_drop`, soumise à la compatibilité de
/// l'outil.
pub fn drop_stacks(runtime_id: u32, tool: &HeldTool, rng: &mut impl Rng) -> Vec<ItemStack> {
    let Some(profile) = profile(runtime_id) else {
        return Vec::new();
    };
    if let Some(outcomes) = bds_table(runtime_id).and_then(|t| t.get(&bds_tool_key(profile, tool)))
    {
        return pick_outcome(outcomes, rng)
            .map(|o| o.items.iter().filter_map(drop_stack).collect())
            .unwrap_or_default();
    }
    if SHEARS_ONLY.contains(&crate::block::state::short_name(runtime_id)) {
        if tool.tool_type != tool_type::SHEARS {
            return Vec::new();
        }
        return crate::inventory::block_drop(runtime_id)
            .into_iter()
            .collect();
    }
    if let Some(items) = loot_table(runtime_id) {
        if !profile.is_tool_compatible(tool) {
            return Vec::new();
        }
        return items.iter().filter_map(drop_stack).collect();
    }
    match profile.drops(tool) {
        DropOutcome::Items(items) => items.iter().filter_map(drop_stack).collect(),
        DropOutcome::Unported if profile.is_tool_compatible(tool) => {
            crate::inventory::block_drop(runtime_id)
                .into_iter()
                .collect()
        }
        DropOutcome::Unported => Vec::new(),
    }
}

/// Pile d'items réseau pour un drop ; `None` si l'item est absent du registre.
pub fn drop_stack(drop: &DropItem) -> Option<ItemStack> {
    let id = crate::item_registry::network_id(&drop.item)?;
    let mut stack = ItemStack::new(id, drop.count, drop.block.map_or(0, |b| b as i32));
    stack.meta = drop.meta;
    Some(stack)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;
    use rand::SeedableRng;

    fn tool(name: &str) -> HeldTool {
        HeldTool::from_stack(&ItemStack::new(
            crate::item_registry::network_id(name).unwrap(),
            1,
            0,
        ))
    }

    fn first_state(name: &str) -> &'static BreakProfile {
        profile(BLOCKS.get(name)).unwrap()
    }

    fn items(outcome: DropOutcome<'_>) -> Vec<String> {
        match outcome {
            DropOutcome::Items(items) => items.iter().map(|d| d.item.clone()).collect(),
            DropOutcome::Unported => panic!("drops non portés"),
        }
    }

    #[test]
    fn every_palette_state_has_a_profile() {
        for id in 0..crate::world::block_registry_data::PALETTE_STATE_COUNT {
            assert!(profile(id).is_some(), "runtime ID {id} sans profil");
        }
    }

    #[test]
    fn every_fixed_drop_resolves_to_an_item() {
        for p in &DATA.profiles {
            let Some(drops) = &p.drops else { continue };
            for list in [
                &drops.hand,
                &drops.pickaxe,
                &drops.axe,
                &drops.shovel,
                &drops.hoe,
                &drops.sword,
                &drops.shears,
                &drops.silk_touch,
                &drops.incompatible,
                &drops.incompatible_silk_touch,
            ] {
                if let DropList::Fixed(items) = list {
                    for d in items {
                        assert!(drop_stack(d).is_some(), "{} absent du registre", d.item);
                    }
                }
            }
        }
    }

    #[test]
    fn stone_needs_a_pickaxe_and_drops_cobblestone() {
        let stone = first_state("minecraft:stone");
        assert_eq!(stone.hardness, 1.5);
        assert!(!stone.is_tool_compatible(&HeldTool::hand()));
        assert!(items(stone.drops(&HeldTool::hand())).is_empty());
        let pickaxe = tool("minecraft:wooden_pickaxe");
        assert_eq!(items(stone.drops(&pickaxe)), vec!["minecraft:cobblestone"]);
    }

    #[test]
    fn diamond_ore_needs_iron_tier() {
        let ore = first_state("minecraft:diamond_ore");
        assert!(!ore.is_tool_compatible(&tool("minecraft:stone_pickaxe")));
        assert!(ore.is_tool_compatible(&tool("minecraft:iron_pickaxe")));
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        for _ in 0..200 {
            let xp = ore.xp_drop(&tool("minecraft:iron_pickaxe"), &mut rng);
            assert!((3..=7).contains(&xp), "DiamondOre : mt_rand(3, 7)");
        }
        assert_eq!(ore.xp_drop(&tool("minecraft:stone_pickaxe"), &mut rng), 0);
    }

    fn time(name: &str, held: &HeldTool) -> f32 {
        let id = BLOCKS.get(name);
        profile(id).unwrap().break_time(held, speed_group(id))
    }

    #[test]
    fn break_times_match_pmmp_formula() {
        // Pierre : 1,5 × 5 / 1 à la main ; 1,5 × 1,5 / 2 à la pioche en bois.
        assert!((time("minecraft:stone", &HeldTool::hand()) - 7.5).abs() < 1e-5);
        assert!((time("minecraft:stone", &tool("minecraft:wooden_pickaxe")) - 1.125).abs() < 1e-5);
        // Efficacité V sur pioche en diamant : 8 + 26.
        let mut pickaxe = tool("minecraft:diamond_pickaxe");
        pickaxe.efficiency = 5;
        assert!((time("minecraft:stone", &pickaxe) - 1.5 * 1.5 / 34.0).abs() < 1e-5);
        // Outil inadapté : Efficacité sans effet.
        pickaxe.efficiency = 3;
        assert!((time("minecraft:dirt", &pickaxe) - 0.75).abs() < 1e-5);
    }

    /// Valeurs relevées sur BDS 1.26.70.3 (suite `casse-vitesses`).
    #[test]
    fn sword_and_shears_follow_bds() {
        let sword = tool("minecraft:iron_sword");
        let shears = tool("minecraft:shears");
        // Épée : toile 15, ×1,5 sur feuilles, citrouille, cacao ; ×1 sur pierre, planches, foin ; bambou instantané.
        assert!((time("minecraft:web", &sword) - 4.0 * 1.5 / 15.0).abs() < 1e-5);
        assert!((time("minecraft:oak_leaves", &sword) - 0.2).abs() < 1e-5);
        assert!((time("minecraft:pumpkin", &sword) - 1.0).abs() < 1e-5);
        assert!((time("minecraft:cocoa", &sword) - 0.2).abs() < 1e-5);
        assert!((time("minecraft:stone", &sword) - 7.5).abs() < 1e-5);
        assert!((time("minecraft:oak_planks", &sword) - 3.0).abs() < 1e-5);
        assert!((time("minecraft:hay_block", &sword) - 0.75).abs() < 1e-5);
        assert_eq!(time("minecraft:bamboo", &sword), 0.0);
        // Cisailles : laine 5, feuilles et toile 15, liane et lichen 2, autres 1.
        assert!((time("minecraft:white_wool", &shears) - 0.24).abs() < 1e-5);
        assert!((time("minecraft:oak_leaves", &shears) - 0.02).abs() < 1e-5);
        assert!((time("minecraft:web", &shears) - 0.4).abs() < 1e-5);
        assert!((time("minecraft:glow_lichen", &shears) - 0.15).abs() < 1e-5);
        assert!((time("minecraft:stone", &shears) - 7.5).abs() < 1e-5);
        // Efficacité II sur la laine : 5 + 5.
        let mut enchanted = shears;
        enchanted.efficiency = 2;
        assert!((time("minecraft:white_wool", &enchanted) - 0.12).abs() < 1e-5);
    }

    /// LevelEvent 3600 de BDS au tick près : l'ordre des opérations en f32 compte.
    #[test]
    fn progress_rounds_like_bds() {
        let ground = MinerState {
            on_ground: true,
            ..MinerState::default()
        };
        for (block, item, expected) in [
            (
                "minecraft:packed_ice",
                "minecraft:netherite_pickaxe",
                39_321,
            ),
            ("minecraft:mud", "minecraft:netherite_shovel", 39_321),
            ("minecraft:white_carpet", "", 21_845),
            ("minecraft:stone", "", 436),
        ] {
            let held = if item.is_empty() {
                HeldTool::hand()
            } else {
                tool(item)
            };
            let id = BLOCKS.get(block);
            let progress =
                break_progress_per_tick(profile(id).unwrap(), speed_group(id), &held, &ground);
            assert_eq!((65535.0 * progress) as i32, expected, "{block}");
        }
    }

    #[test]
    fn bds_overrides_apply() {
        // Barreaux de fer : n'importe quelle pioche chez BDS (PMMP : pierre).
        let bars = first_state("minecraft:iron_bars");
        assert!(bars.is_tool_compatible(&tool("minecraft:wooden_pickaxe")));
        // Œuf de dragon : récupérable à la main chez BDS.
        let egg = first_state("minecraft:dragon_egg");
        assert_eq!(
            items(egg.drops(&HeldTool::hand())),
            vec!["minecraft:dragon_egg"]
        );
        // Tailleur de pierre : pioche requise chez BDS.
        let cutter = first_state("minecraft:stonecutter_block");
        assert!(items(cutter.drops(&HeldTool::hand())).is_empty());
    }

    #[test]
    fn bedrock_is_unbreakable() {
        let bedrock = first_state("minecraft:bedrock");
        assert!(!bedrock.is_breakable());
        assert_eq!(
            break_progress_per_tick(
                bedrock,
                SpeedGroup::None,
                &HeldTool::hand(),
                &MinerState::default()
            ),
            0.0
        );
    }

    #[test]
    fn airborne_mining_progress_is_divided_by_five() {
        let dirt = first_state("minecraft:dirt");
        let hand = HeldTool::hand();
        let ground = MinerState {
            on_ground: true,
            ..MinerState::default()
        };
        let base = break_progress_per_tick(dirt, SpeedGroup::None, &hand, &ground);
        let airborne =
            break_progress_per_tick(dirt, SpeedGroup::None, &hand, &MinerState::default());
        assert!((base / airborne - 5.0).abs() < 1e-4);
    }

    #[test]
    fn haste_increases_mining_progress() {
        let dirt = first_state("minecraft:dirt");
        let hand = HeldTool::hand();
        let mut miner = MinerState {
            on_ground: true,
            ..MinerState::default()
        };
        let base = break_progress_per_tick(dirt, SpeedGroup::None, &hand, &miner);
        for (level, multiplier) in [(1, 1.2), (2, 1.4)] {
            miner.haste = level;
            let progress = break_progress_per_tick(dirt, SpeedGroup::None, &hand, &miner);
            assert!((progress / base - multiplier).abs() < 1e-6);
        }
        // Puissance du conduit : même effet, seul le plus fort des deux compte.
        miner.haste = 1;
        miner.conduit_power = 2;
        let progress = break_progress_per_tick(dirt, SpeedGroup::None, &hand, &miner);
        assert!((progress / base - 1.4).abs() < 1e-6);
    }

    #[test]
    fn mining_fatigue_reduces_mining_progress() {
        let stone = first_state("minecraft:stone");
        let pickaxe = tool("minecraft:wooden_pickaxe");
        let mut miner = MinerState {
            on_ground: true,
            ..MinerState::default()
        };
        let base = break_progress_per_tick(stone, SpeedGroup::None, &pickaxe, &miner);
        for (level, multiplier) in [(1, 0.3), (2, 0.09), (3, 0.027)] {
            miner.mining_fatigue = level;
            let progress = break_progress_per_tick(stone, SpeedGroup::None, &pickaxe, &miner);
            assert!((progress / base - multiplier).abs() < 1e-6);
        }
    }

    #[test]
    fn tool_wear_follows_pmmp() {
        let stone = first_state("minecraft:stone");
        let grass = first_state("minecraft:short_grass");
        assert_eq!(destroy_damage(stone, &tool("minecraft:iron_pickaxe")), 1);
        assert_eq!(destroy_damage(stone, &tool("minecraft:iron_sword")), 2);
        assert_eq!(destroy_damage(grass, &tool("minecraft:iron_sword")), 0);
        assert_eq!(destroy_damage(grass, &tool("minecraft:shears")), 1);
        assert_eq!(destroy_damage(stone, &HeldTool::hand()), 0);
    }

    fn names(stacks: &[ItemStack]) -> Vec<(String, u16)> {
        stacks
            .iter()
            .map(|s| {
                (
                    crate::item_registry::item_name_by_id(s.id)
                        .unwrap()
                        .to_string(),
                    s.count,
                )
            })
            .collect()
    }

    fn bds_drop(name: &str, tool: &HeldTool, seed: u64) -> Vec<(String, u16)> {
        let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
        names(&drop_stacks(BLOCKS.get(name), tool, &mut rng))
    }

    #[test]
    fn bds_survey_covers_the_palette() {
        let covered = (0..crate::world::block_registry_data::PALETTE_STATE_COUNT)
            .filter(|&id| bds_table(id).is_some())
            .count();
        assert!(covered > 20_000, "{covered} états relevés sur BDS");
    }

    #[test]
    fn every_bds_drop_resolves_to_an_item() {
        for table in &BDS_DROPS.tables {
            for outcomes in table.values() {
                for drop in outcomes.iter().flat_map(|o| &o.items) {
                    assert!(
                        drop_stack(drop).is_some(),
                        "{} absent du registre",
                        drop.item
                    );
                }
            }
        }
    }

    #[test]
    fn bds_drops_follow_the_tool() {
        assert!(bds_drop("minecraft:stone", &HeldTool::hand(), 1).is_empty());
        assert_eq!(
            bds_drop("minecraft:stone", &tool("minecraft:wooden_pickaxe"), 1),
            vec![("minecraft:cobblestone".to_string(), 1)]
        );
        // Minerai de diamant : pioche en fer requise, Toucher de soie inopérant avec un outil trop faible.
        let mut stone_pickaxe = tool("minecraft:stone_pickaxe");
        assert!(bds_drop("minecraft:diamond_ore", &stone_pickaxe, 1).is_empty());
        stone_pickaxe.silk_touch = true;
        assert!(bds_drop("minecraft:diamond_ore", &stone_pickaxe, 1).is_empty());
        let mut iron_pickaxe = tool("minecraft:iron_pickaxe");
        assert_eq!(
            bds_drop("minecraft:diamond_ore", &iron_pickaxe, 1),
            vec![("minecraft:diamond".to_string(), 1)]
        );
        iron_pickaxe.silk_touch = true;
        assert_eq!(
            bds_drop("minecraft:diamond_ore", &iron_pickaxe, 1),
            vec![("minecraft:diamond_ore".to_string(), 1)]
        );
    }

    #[test]
    fn bds_fortune_multiplies_ore_drops() {
        let plain = tool("minecraft:iron_pickaxe");
        let mut fortune = plain;
        fortune.fortune = 3;
        let mut counts = std::collections::BTreeSet::new();
        for seed in 0..200 {
            assert_eq!(
                bds_drop("minecraft:coal_ore", &plain, seed),
                vec![("minecraft:coal".to_string(), 1)]
            );
            // BDS fait apparaître une entité par charbon, chacune d'un seul item.
            let drops = bds_drop("minecraft:coal_ore", &fortune, seed);
            assert!(drops
                .iter()
                .all(|(name, count)| name == "minecraft:coal" && *count == 1));
            counts.insert(drops.len());
        }
        assert_eq!(counts, (1..=4).collect(), "Fortune III : 1 à 4 charbons");
    }

    #[test]
    fn bds_gravel_drops_flint_sometimes() {
        let table = bds_table(BLOCKS.get("minecraft:gravel")).unwrap();
        let outcomes = &table["main"];
        let total: u32 = outcomes.iter().map(|o| o.weight).sum();
        let flint: u32 = outcomes
            .iter()
            .filter(|o| o.items.iter().any(|d| d.item == "minecraft:flint"))
            .map(|o| o.weight)
            .sum();
        let share = f64::from(flint) / f64::from(total);
        assert!((0.04..0.2).contains(&share), "silex : {share} (BDS : 10 %)");
    }

    #[test]
    fn bds_candle_states_drop_their_candle_count() {
        let mut counts = std::collections::BTreeSet::new();
        // Les 8 états de la bougie rouge (candles 0 à 3, allumée ou non) se suivent dans la palette.
        let first = BLOCKS.get("minecraft:red_candle");
        for id in first..first + 8 {
            let outcomes = &bds_table(id).unwrap()["main"];
            assert_eq!(outcomes.len(), 1, "bougies : drops déterministes");
            // Une entité par bougie, comme sur BDS.
            counts.insert(outcomes[0].items.iter().map(|d| d.count).sum::<u16>());
        }
        assert_eq!(counts, (1..=4).collect());
    }

    /// Harnais `casse-tuiles/double-dalle-de-beton` : BDS rend une pile de deux dalles, rien à la main.
    #[test]
    fn data_driven_double_slabs_drop_two_slabs_from_the_vanilla_pack() {
        let double = BLOCKS.get("minecraft:black_concrete_double_slab");
        assert!(
            bds_table(double).is_none(),
            "pas de relevé : setblock la refuse"
        );
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let drops = drop_stacks(double, &tool("minecraft:netherite_pickaxe"), &mut rng);
        assert_eq!(drops.len(), 1);
        assert_eq!(
            drops[0].id,
            crate::item_registry::network_id("minecraft:black_concrete_slab").unwrap()
        );
        assert_eq!(drops[0].count, 2);
        assert_eq!(
            crate::block::state::name(drops[0].block_runtime_id as u32),
            "minecraft:black_concrete_slab"
        );
        assert!(drop_stacks(double, &HeldTool::hand(), &mut rng).is_empty());
        // Laine : pas d'outil requis.
        let wool = BLOCKS.get("minecraft:white_wool_double_slab");
        assert_eq!(drop_stacks(wool, &HeldTool::hand(), &mut rng)[0].count, 2);
    }

    #[test]
    fn silk_touch_returns_the_block_itself() {
        let ore = first_state("minecraft:coal_ore");
        let mut pickaxe = tool("minecraft:iron_pickaxe");
        pickaxe.silk_touch = true;
        assert_eq!(items(ore.drops(&pickaxe)), vec!["minecraft:coal_ore"]);
        let mut rng = rand::rngs::StdRng::seed_from_u64(2);
        assert_eq!(ore.xp_drop(&pickaxe, &mut rng), 0);
    }

    /// Harnais `blocs-masse/sculk` : 5 points d'XP par capteur, catalyseur ou hurleur cassé à la houe, rien au
    /// Toucher de soie ; le sculk garde l'XP de PMMP.
    #[test]
    fn sculk_blocks_give_the_xp_measured_on_bds() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(3);
        let mut hoe = tool("minecraft:netherite_hoe");
        for name in [
            "minecraft:sculk_catalyst",
            "minecraft:sculk_sensor",
            "minecraft:calibrated_sculk_sensor",
            "minecraft:sculk_shrieker",
        ] {
            let id = BLOCKS.get(name);
            assert_eq!(
                xp_for(id, profile(id).unwrap(), &hoe, &mut rng),
                5,
                "{name}"
            );
        }
        let sculk = BLOCKS.get("minecraft:sculk");
        assert_eq!(xp_for(sculk, profile(sculk).unwrap(), &hoe, &mut rng), 1);
        hoe.silk_touch = true;
        let catalyst = BLOCKS.get("minecraft:sculk_catalyst");
        assert_eq!(
            xp_for(catalyst, profile(catalyst).unwrap(), &hoe, &mut rng),
            0
        );
    }
}
