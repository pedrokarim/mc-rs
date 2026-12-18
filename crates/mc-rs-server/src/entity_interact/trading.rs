//! Commerce avec les villageois et le marchand ambulant : offres tirées des tables
//! `economy_trades/*` (`data/trading.json`, bedrock-samples), écran UpdateTrade, échange
//! exécuté par l'ItemStackRequest, expérience et niveaux. Métier pris auprès d'un poste de travail et
//! réapprovisionnement : `super::villager_life`.
//!
//! Relevés BDS 1.26.52.3 :
//! - ouverture : UpdateTrade (fenêtre de type 15, `NewTradeUI` et `DemandBasedPrices` vrais,
//!   NBT `Recipes` + `TierExpRequirements`), son « haggle », clé 68 du villageois = joueur ;
//! - échange accepté : `CraftRecipe(netId)` + `Consume` des ingrédients (conteneurs 47/48,
//!   emplacements 4/5) + `Take` depuis la sortie créée (60/50) ; ensuite orbes d'XP, son
//!   « haggle.yes » et clé 103 du villageois (expérience += `traderExp`).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::LazyLock;

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::entity::UpdateTrade;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemStack, MetadataValue};
use rand::seq::SliceRandom;
use rand::Rng;
use serde::Deserialize;

use super::state::{keys, set_meta, types, Profession, VillagerData};
use super::Ctx;
use crate::enchantments::{EnchantmentInstance, EnchantmentKind};

/// Expérience à atteindre pour chaque niveau (BDS : `TierExpRequirements`).
pub const TIER_EXP: [i32; 5] = [0, 10, 70, 150, 250];

/// Identifiants réseau des offres, uniques sur le serveur (BDS commence vers 4796).
static NEXT_NET_ID: AtomicI32 = AtomicI32::new(4096);

/// Offre d'un villageois.
#[derive(Clone, Debug)]
pub struct Offer {
    pub net_id: i32,
    pub want_a: ItemStack,
    pub want_b: Option<ItemStack>,
    /// La table fixe la valeur auxiliaire de l'objet demandé (`minecraft:coal:0`, `minecraft:bucket:10`) :
    /// BDS l'envoie telle quelle au lieu de 32767 (« toute valeur »). Un par objet demandé.
    pub exact_meta: [bool; 2],
    pub gives: ItemStack,
    pub max_uses: i32,
    pub uses: i32,
    pub trader_exp: i32,
    pub reward_exp: bool,
    pub price_multiplier: f32,
    /// Multiplicateur du second objet demandé : celui de la table, 0 sans valeur (BDS 1.26.70.3, bibliothécaire
    /// 0,2/0,2, cartographe 0,05/0 pour la boussole).
    pub price_multiplier_b: f32,
    pub tier: u8,
}

// --- Tables ----------------------------------------------------------------------------------

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
enum Quantity {
    Fixed(i32),
    Range { min: i32, max: i32 },
}

#[derive(Deserialize, Clone, Debug)]
struct ItemSpec {
    item: String,
    quantity: Option<Quantity>,
    price_multiplier: Option<f32>,
    #[serde(default)]
    functions: Vec<serde_json::Value>,
    /// Conditions d'un choix (`in_overworld`, `is_mark_variant`, `all_of`, `any_of`).
    filters: Option<serde_json::Value>,
}

/// Ce que les filtres d'une table savent du villageois.
#[derive(Clone, Copy, Debug)]
pub struct TradeContext {
    /// Variante de marque (biome du village : 0 plaines, 1 désert, 2 jungle, 3 savane, 4 neige, 5 marais, 6 taïga).
    pub mark_variant: i32,
    pub overworld: bool,
    /// Position (x, z) du villageois, d'où ses cartes d'exploration cherchent leur structure.
    pub origin: Option<[i32; 2]>,
}

impl Default for TradeContext {
    fn default() -> Self {
        Self {
            mark_variant: 0,
            overworld: true,
            origin: None,
        }
    }
}

/// Filtre d'une table (`filters` d'un choix). Un test inconnu ne laisse rien passer.
fn filter_passes(filter: &serde_json::Value, ctx: TradeContext) -> bool {
    if let Some(all) = filter.get("all_of").and_then(|v| v.as_array()) {
        return all.iter().all(|f| filter_passes(f, ctx));
    }
    if let Some(any) = filter.get("any_of").and_then(|v| v.as_array()) {
        return any.iter().any(|f| filter_passes(f, ctx));
    }
    let equal = filter
        .get("operator")
        .and_then(|v| v.as_str())
        .unwrap_or("==");
    let matches = match filter.get("test").and_then(|v| v.as_str()) {
        Some("in_overworld") => Some(ctx.overworld == filter["value"].as_bool().unwrap_or(true)),
        Some("is_mark_variant") => filter["value"]
            .as_i64()
            .map(|v| i64::from(ctx.mark_variant) == v),
        _ => None,
    };
    match (matches, equal) {
        (Some(m), "=" | "==") => m,
        (Some(m), "!=" | "not") => !m,
        _ => false,
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
enum ItemChoice {
    Choice { choice: Vec<ItemSpec> },
    Item(ItemSpec),
}

#[derive(Deserialize, Clone, Debug)]
struct TradeSpec {
    wants: Vec<ItemChoice>,
    gives: Vec<ItemChoice>,
    trader_exp: Option<i32>,
    max_uses: Option<i32>,
    reward_exp: Option<bool>,
}

#[derive(Deserialize, Clone, Debug)]
struct Group {
    /// Nombre d'offres tirées ; -1 (tailleur de pierre de 1.26.70.3) ou absent : toutes.
    num_to_select: Option<i64>,
    trades: Vec<TradeSpec>,
}

#[derive(Deserialize, Clone, Debug)]
struct TierSpec {
    #[serde(default)]
    trades: Vec<TradeSpec>,
    #[serde(default)]
    groups: Vec<Group>,
}

#[derive(Deserialize, Clone, Debug)]
struct Table {
    tiers: Vec<TierSpec>,
}

static TABLES: LazyLock<HashMap<String, Table>> = LazyLock::new(|| {
    let all: HashMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../data/trading.json")).expect("trading.json valide");
    all.into_iter()
        .filter_map(|(k, v)| {
            let name = k.strip_prefix("economy_trades/")?.to_string();
            Some((
                name,
                serde_json::from_value(v).expect("table de commerce valide"),
            ))
        })
        .collect()
});

fn table_name(profession: Profession, wandering: bool) -> Option<&'static str> {
    if wandering {
        return Some("wandering_trader_trades");
    }
    Some(match profession {
        Profession::Farmer => "farmer_trades",
        Profession::Fisherman => "fisherman_trades",
        Profession::Shepherd => "shepherd_trades",
        Profession::Fletcher => "fletcher_trades",
        Profession::Cartographer => "cartographer_trades",
        Profession::Cleric => "cleric_trades",
        Profession::Armorer => "armorer_trades",
        Profession::Weaponsmith => "weapon_smith_trades",
        Profession::Toolsmith => "tool_smith_trades",
        Profession::Butcher => "butcher_trades",
        Profession::Leatherworker => "leather_worker_trades",
        Profession::Mason => "stone_mason_trades",
        Profession::Librarian => "librarian_trades",
        Profession::Unskilled | Profession::Nitwit => return None,
    })
}

/// Le villageois a des offres à proposer.
pub fn has_trades(data: &VillagerData) -> bool {
    table_name(data.profession, data.wandering).is_some_and(|t| TABLES.contains_key(t))
}

/// Clé de traduction du nom affiché en haut de l'écran de commerce.
fn display_name(data: &VillagerData) -> &'static str {
    if data.wandering {
        return "entity.wandering_trader.name";
    }
    match data.profession {
        Profession::Farmer => "entity.villager.farmer",
        Profession::Fisherman => "entity.villager.fisherman",
        Profession::Shepherd => "entity.villager.shepherd",
        Profession::Fletcher => "entity.villager.fletcher",
        Profession::Librarian => "entity.villager.librarian",
        Profession::Cartographer => "entity.villager.cartographer",
        Profession::Cleric => "entity.villager.cleric",
        Profession::Armorer => "entity.villager.armor",
        Profession::Weaponsmith => "entity.villager.weapon",
        Profession::Toolsmith => "entity.villager.tool",
        Profession::Butcher => "entity.villager.butcher",
        Profession::Leatherworker => "entity.villager.leather",
        Profession::Mason => "entity.villager.mason",
        Profession::Unskilled | Profession::Nitwit => "entity.villager.name",
    }
}

/// Teintures dans l'ordre des anciennes valeurs auxiliaires de `minecraft:dye`.
const LEGACY_DYES: [&str; 20] = [
    "ink_sac",
    "red_dye",
    "green_dye",
    "cocoa_beans",
    "lapis_lazuli",
    "purple_dye",
    "cyan_dye",
    "light_gray_dye",
    "gray_dye",
    "pink_dye",
    "lime_dye",
    "yellow_dye",
    "light_blue_dye",
    "magenta_dye",
    "orange_dye",
    "bone_meal",
    "black_dye",
    "brown_dye",
    "blue_dye",
    "white_dye",
];

/// Anciens seaux remplis (`minecraft:bucket:N`), d'après `r16_to_current_item_map.json` de BedrockData.
fn legacy_bucket(aux: u32) -> Option<&'static str> {
    Some(match aux {
        1 => "milk_bucket",
        2 => "cod_bucket",
        3 => "salmon_bucket",
        4 => "tropical_fish_bucket",
        5 => "pufferfish_bucket",
        8 => "water_bucket",
        10 => "lava_bucket",
        11 => "powder_snow_bucket",
        12 => "axolotl_bucket",
        13 => "tadpole_bucket",
        _ => return None,
    })
}

/// Enchantements qu'un bibliothécaire peut vendre.
// shortcut: liste de Java (enchantements échangeables), sans les trois que le wiki dit absents des échanges de
// Bedrock ; à resserrer d'après les offres relevées sur BDS (suite `echanges`, 60 bibliothécaires).
fn tradeable_book_enchantment(kind: EnchantmentKind) -> bool {
    !matches!(
        kind,
        EnchantmentKind::SoulSpeed | EnchantmentKind::SwiftSneak | EnchantmentKind::WindBurst
    )
}

/// Enchantements au trésor : leur livre coûte le double.
fn treasure_enchantment(kind: EnchantmentKind) -> bool {
    kind.is_curse()
        || matches!(
            kind,
            EnchantmentKind::Mending
                | EnchantmentKind::FrostWalker
                | EnchantmentKind::SoulSpeed
                | EnchantmentKind::SwiftSneak
                | EnchantmentKind::WindBurst
        )
}

/// `enchant_book_for_trading` : un enchantement au hasard, à un niveau au hasard, et le prix du livre.
/// Prix = `base_cost` + `per_level_cost` × niveau + un tirage dans [0 ; `base_random_cost` +
/// `per_level_random_cost` × niveau[, doublé au trésor, plafonné à 64.
fn enchant_book(stack: &ItemStack, f: &serde_json::Value, rng: &mut impl Rng) -> (ItemStack, i32) {
    let param = |key: &str| f[key].as_i64().unwrap_or(0) as i32;
    let pool: Vec<EnchantmentKind> = crate::enchantments::ALL
        .into_iter()
        .filter(|k| tradeable_book_enchantment(*k))
        .collect();
    let kind = pool[rng.gen_range(0..pool.len())];
    let level = rng.gen_range(1..=kind.max_level().max(1));
    let l = i32::from(level);
    let spread = (param("base_random_cost") + param("per_level_random_cost") * l).max(1);
    let mut cost = param("base_cost") + param("per_level_cost") * l + rng.gen_range(0..spread);
    if treasure_enchantment(kind) {
        cost *= 2;
    }
    let book =
        crate::station::enchanting::enchant_item(stack, &[EnchantmentInstance { kind, level }]);
    (book, cost.clamp(1, 64))
}

/// Ce que l'objet donné d'une offre change à son prix.
#[derive(Default)]
struct PriceChange {
    /// Niveaux tirés par `enchant_with_levels`, que BDS ajoute au prix.
    added: i32,
    /// Prix fixé par `enchant_book_for_trading`.
    fixed: Option<i32>,
}

/// Objet d'une offre, et s'il porte une valeur auxiliaire écrite dans la table. `None` si l'objet n'existe
/// pas dans le registre ou dépend d'une fonction non gérée (potion, carte).
fn resolve(
    spec: &ItemSpec,
    price: &mut PriceChange,
    origin: Option<[i32; 2]>,
    rng: &mut impl Rng,
) -> Option<(ItemStack, bool)> {
    let mut meta: u32 = 0;
    let mut name = spec.item.clone();
    let explicit = name.matches(':').count() == 2;
    if explicit {
        let (base, aux) = name.rsplit_once(':')?;
        meta = aux.parse().ok()?;
        name = base.to_string();
    }
    if name == "minecraft:dye" {
        name = format!("minecraft:{}", LEGACY_DYES.get(meta as usize)?);
        meta = 0;
    }
    if name == "minecraft:bucket" && meta != 0 {
        name = format!("minecraft:{}", legacy_bucket(meta)?);
        meta = 0;
    }
    // Anciens noms de la table (`fish`, `clownfish`, `turtle_shell_piece`, `horsearmorleather`, `map`), mis à jour
    // comme ceux des anciennes sauvegardes.
    let (upgraded, upgraded_meta) = crate::item_upgrade::upgrade_since(&name, meta as i32, 0);
    name = upgraded;
    meta = upgraded_meta.max(0) as u32;
    let mut levels = None;
    let mut book = None;
    let mut color = None;
    let mut map_destination = None;
    for f in &spec.functions {
        match f.get("function").and_then(|v| v.as_str()) {
            Some("random_aux_value") => {
                let min = f["values"]["min"].as_u64().unwrap_or(0) as u32;
                let max = f["values"]["max"].as_u64().unwrap_or(0) as u32;
                meta = rng.gen_range(min..=max.max(min));
            }
            Some("random_dye") => color = Some(random_dye_color(rng)),
            Some("enchant_with_levels") => {
                let min = f["levels"]["min"].as_i64().unwrap_or(0) as i32;
                let max = f["levels"]["max"].as_i64().unwrap_or(0) as i32;
                let treasure = f["treasure"].as_bool().unwrap_or(false);
                levels = Some((rng.gen_range(min..=max.max(min)), treasure));
            }
            Some("enchant_book_for_trading") => book = Some(f),
            Some("exploration_map") => {
                map_destination = Some(f["destination"].as_str().unwrap_or("").to_string());
            }
            Some("set_potion") => {
                meta = crate::loot_table::potion_aux(&name, f["id"].as_str()?)? as u32;
            }
            // Fonction inconnue : l'offre est retirée plutôt que vendue fausse (aucune dans les tables de 1.26.70.3).
            _ => return None,
        }
    }
    let count = match spec.quantity {
        None => 1,
        Some(Quantity::Fixed(n)) => n,
        Some(Quantity::Range { min, max }) => rng.gen_range(min..=max.max(min)),
    };
    let mut stack = super::animals::stack(&name, count.clamp(1, 64) as u16)?;
    stack.meta = meta;
    if let Some((n, treasure)) = levels {
        stack = crate::station::enchanting::enchant_with_levels(&stack, n, treasure, rng);
        price.added += n;
    }
    if let Some(f) = book {
        let (enchanted, cost) = enchant_book(&stack, f, rng);
        stack = enchanted;
        price.fixed = Some(cost);
    }
    if let Some(argb) = color {
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| {
            nbt.insert("customColor".into(), NbtTag::Int(argb));
        });
    }
    if let Some(destination) = map_destination {
        if !crate::map::make_exploration_map(&mut stack, &destination, origin) {
            return None;
        }
    }
    Some((stack, explicit))
}

/// `random_dye` d'une armure de cuir : couleur ARGB opaque, moyenne entière des teintures canal par canal. Les
/// 91 armures relevées sur BDS 1.26.70.3 (suite `echanges`, 20 maroquiniers) s'expliquent toutes ainsi, avec les
/// couleurs de [`crate::dyes::DyeColor::rgb`].
// shortcut: nombre de teintures de Java (une, une deuxième à 30 %, une troisième à 20 %) ; BDS en a mélangé trois
// sur 9 armures de 91, contre 5,5 attendues : à reprendre quand le banc comparera les couleurs.
fn random_dye_color(rng: &mut impl Rng) -> i32 {
    let mut count = 1;
    if rng.gen::<f32>() > 0.7 {
        count += 1;
    }
    if rng.gen::<f32>() > 0.8 {
        count += 1;
    }
    let all = crate::dyes::DyeColor::all();
    let dyes: Vec<crate::dyes::DyeColor> = (0..count)
        .map(|_| all[rng.gen_range(0..all.len())])
        .collect();
    mix_dyes(&dyes)
}

/// Couleur ARGB opaque d'un mélange de teintures : moyenne entière de chaque canal.
fn mix_dyes(dyes: &[crate::dyes::DyeColor]) -> i32 {
    let mut sum = [0u32; 3];
    for dye in dyes {
        let (r, g, b) = dye.rgb();
        sum[0] += u32::from(r);
        sum[1] += u32::from(g);
        sum[2] += u32::from(b);
    }
    let n = dyes.len().max(1) as u32;
    let [r, g, b] = sum.map(|c| c / n);
    (0xFF00_0000 | r << 16 | g << 8 | b) as i32
}

/// Objet tiré parmi les choix dont les filtres passent.
fn pick<'a>(choice: &'a ItemChoice, ctx: TradeContext, rng: &mut impl Rng) -> Option<&'a ItemSpec> {
    let passes = |spec: &&ItemSpec| spec.filters.as_ref().is_none_or(|f| filter_passes(f, ctx));
    match choice {
        ItemChoice::Item(spec) => Some(spec).filter(passes),
        ItemChoice::Choice { choice } => {
            let open: Vec<&ItemSpec> = choice.iter().filter(passes).collect();
            open.choose(rng).copied()
        }
    }
}

fn build_offer(spec: &TradeSpec, tier: u8, ctx: TradeContext, rng: &mut impl Rng) -> Option<Offer> {
    let mut ignored = PriceChange::default();
    let a_spec = pick(spec.wants.first()?, ctx, rng)?;
    let (mut want_a, exact_a) = resolve(a_spec, &mut ignored, None, rng)?;
    let (want_b, exact_b, multiplier_b) = match spec.wants.get(1) {
        Some(choice) => {
            let b_spec = pick(choice, ctx, rng)?;
            let (b, exact) = resolve(b_spec, &mut ignored, None, rng)?;
            (Some(b), exact, b_spec.price_multiplier.unwrap_or(0.0))
        }
        None => (None, false, 0.0),
    };
    let mut price = PriceChange::default();
    let (gives, _) = resolve(
        pick(spec.gives.first()?, ctx, rng)?,
        &mut price,
        ctx.origin,
        rng,
    )?;
    // BDS 1.26.70.3 : une armure enchantée coûte le prix de la table plus les niveaux tirés (8 offres
    // relevées, de 10 à 18 émeraudes de plus pour des niveaux de 5 à 19), comme Java, plafonné à 64.
    let count = price.fixed.unwrap_or(i32::from(want_a.count) + price.added);
    want_a.count = count.clamp(1, 64) as u16;
    Some(Offer {
        net_id: NEXT_NET_ID.fetch_add(1, Ordering::Relaxed),
        want_a,
        want_b,
        exact_meta: [exact_a, exact_b],
        gives,
        max_uses: spec.max_uses.unwrap_or(12),
        uses: 0,
        trader_exp: spec.trader_exp.unwrap_or(1),
        reward_exp: spec.reward_exp.unwrap_or(true),
        price_multiplier: a_spec.price_multiplier.unwrap_or(0.05),
        price_multiplier_b: multiplier_b,
        tier,
    })
}

/// Tire les offres d'un niveau : toutes celles du niveau, ou `num_to_select` par groupe.
fn offers_for_tier(table: &str, tier: u8, ctx: TradeContext, rng: &mut impl Rng) -> Vec<Offer> {
    let Some(spec) = TABLES.get(table).and_then(|t| t.tiers.get(tier as usize)) else {
        return Vec::new();
    };
    let mut out: Vec<Offer> = spec
        .trades
        .iter()
        .filter_map(|t| build_offer(t, tier, ctx, rng))
        .collect();
    for group in &spec.groups {
        let n = group
            .num_to_select
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(group.trades.len());
        let mut candidates: Vec<&TradeSpec> = group.trades.iter().collect();
        // Groupe pris en entier : les offres gardent l'ordre de la table (argile avant briques chez le tailleur de
        // pierre, BDS 1.26.52.3).
        if n < candidates.len() {
            candidates.shuffle(rng);
        }
        out.extend(
            candidates
                .into_iter()
                .filter_map(|t| build_offer(t, tier, ctx, rng))
                .take(n),
        );
    }
    out
}

/// Tire les offres de tous les niveaux dès que le métier est connu : BDS 1.26.66.1 les envoie
/// toutes dans l'UpdateTrade, celles des niveaux suivants restent verrouillées à l'écran.
#[cfg(test)]
pub fn ensure_offers(data: &mut VillagerData) {
    ensure_offers_in(data, TradeContext::default());
}

/// [`ensure_offers`] avec ce que les filtres de la table savent du villageois.
pub fn ensure_offers_in(data: &mut VillagerData, ctx: TradeContext) {
    let Some(table) = table_name(data.profession, data.wandering) else {
        return;
    };
    let mut rng = rand::thread_rng();
    let target = TABLES.get(table).map_or(0, |t| t.tiers.len()) as u8;
    while data.generated_tiers < target {
        let tier = data.generated_tiers;
        let new = offers_for_tier(table, tier, ctx, &mut rng);
        data.offers.extend(new);
        data.generated_tiers += 1;
    }
}

// --- NBT de l'écran --------------------------------------------------------------------------

/// Objet d'une offre (nom, nombre, `Block`, enchantements dans `tag`). `any_meta` : objet demandé sans
/// valeur auxiliaire dans la table, que BDS écrit 32767 (« toute valeur »).
fn item_nbt(item: &ItemStack, any_meta: bool) -> NbtCompound {
    let mut c = crate::entity_storage::nbt::item(item).unwrap_or_default();
    if any_meta && item.meta == 0 && crate::inventory::item_to_block(item.id).is_none() {
        c.insert("Damage".into(), NbtTag::Short(32767));
    }
    c
}

/// Offres au format des recettes (`Recipes`) de l'UpdateTrade. La sauvegarde de BDS 1.26.66.1 range les
/// mêmes champs dans `Offers`, sans `netId`.
pub fn recipe_tags(data: &VillagerData, with_net_id: bool, pricing: Pricing) -> Vec<NbtTag> {
    data.offers
        .iter()
        .map(|o| {
            let mut r = NbtCompound::new();
            let want_a = priced_first_input(o, pricing);
            r.insert(
                "buyA".into(),
                NbtTag::Compound(item_nbt(&want_a, !o.exact_meta[0])),
            );
            r.insert("buyCountA".into(), NbtTag::Int(i32::from(o.want_a.count)));
            r.insert(
                "buyCountB".into(),
                NbtTag::Int(o.want_b.as_ref().map(|b| i32::from(b.count)).unwrap_or(0)),
            );
            if let Some(b) = &o.want_b {
                r.insert(
                    "buyB".into(),
                    NbtTag::Compound(item_nbt(b, !o.exact_meta[1])),
                );
            }
            r.insert("demand".into(), NbtTag::Int(0));
            r.insert("maxUses".into(), NbtTag::Int(o.max_uses));
            if with_net_id {
                r.insert("netId".into(), NbtTag::Int(o.net_id));
            }
            r.insert("priceMultiplierA".into(), NbtTag::Float(o.price_multiplier));
            r.insert(
                "priceMultiplierB".into(),
                NbtTag::Float(o.price_multiplier_b),
            );
            r.insert("rewardExp".into(), NbtTag::Byte(i8::from(o.reward_exp)));
            r.insert("sell".into(), NbtTag::Compound(item_nbt(&o.gives, false)));
            r.insert("tier".into(), NbtTag::Int(i32::from(o.tier)));
            r.insert("traderExp".into(), NbtTag::Int(o.trader_exp));
            r.insert("uses".into(), NbtTag::Int(o.uses));
            NbtTag::Compound(r)
        })
        .collect()
}

/// Offre relue d'une recette sauvegardée (`Offers.Recipes`), avec un nouvel identifiant d'écran. `None` si
/// un objet est inconnu.
pub fn offer_from_recipe(r: &NbtCompound) -> Option<Offer> {
    let int = |name: &str| match r.get(name) {
        Some(NbtTag::Int(v)) => Some(*v),
        _ => None,
    };
    // 32767 : « toute valeur auxiliaire » pour un objet demandé.
    let exact = |name: &str| match r.get(name) {
        Some(NbtTag::Compound(c)) => !matches!(c.get("Damage"), Some(NbtTag::Short(32767))),
        _ => false,
    };
    let item = |name: &str| -> Option<ItemStack> {
        let Some(NbtTag::Compound(c)) = r.get(name) else {
            return None;
        };
        let mut stack = crate::entity_storage::nbt::read_item(c)?;
        if stack.meta == 32767 {
            stack.meta = 0;
        }
        Some(stack)
    };
    let mut want_a = item("buyA")?;
    if let Some(count) = int("buyCountA").filter(|c| *c > 0) {
        want_a.count = count as u16;
    }
    let want_b = item("buyB").map(|mut b| {
        if let Some(count) = int("buyCountB").filter(|c| *c > 0) {
            b.count = count as u16;
        }
        b
    });
    Some(Offer {
        net_id: NEXT_NET_ID.fetch_add(1, Ordering::Relaxed),
        want_a,
        want_b,
        exact_meta: [exact("buyA"), exact("buyB")],
        gives: item("sell")?,
        max_uses: int("maxUses").unwrap_or(12),
        uses: int("uses").unwrap_or(0),
        trader_exp: int("traderExp").unwrap_or(1),
        reward_exp: !matches!(r.get("rewardExp"), Some(NbtTag::Byte(0))),
        price_multiplier: match r.get("priceMultiplierA") {
            Some(NbtTag::Float(v)) => *v,
            _ => 0.05,
        },
        price_multiplier_b: match r.get("priceMultiplierB") {
            Some(NbtTag::Float(v)) => *v,
            _ => 0.0,
        },
        tier: int("tier").unwrap_or(0).clamp(0, 4) as u8,
    })
}

/// Offres au format de l'UpdateTrade (NBT réseau).
fn offers_nbt(data: &VillagerData, pricing: Pricing) -> Vec<u8> {
    let recipes = recipe_tags(data, true, pricing);
    // Un palier par niveau de la table : un seul pour le marchand ambulant (BDS 1.26.70.3, `[{0: 0}]`).
    let levels = table_name(data.profession, data.wandering)
        .and_then(|t| TABLES.get(t))
        .map_or(TIER_EXP.len(), |t| t.tiers.len().min(TIER_EXP.len()));
    let tiers = TIER_EXP
        .iter()
        .take(levels)
        .enumerate()
        .map(|(i, exp)| {
            let mut t = NbtCompound::new();
            t.insert(i.to_string(), NbtTag::Int(*exp));
            NbtTag::Compound(t)
        })
        .collect();
    let mut root = NbtCompound::new();
    root.insert("Recipes".into(), NbtTag::List(recipes));
    root.insert("TierExpRequirements".into(), NbtTag::List(tiers));
    let mut buf = Vec::new();
    mc_rs_nbt::write_nbt_network(&mut buf, &NbtRoot::new("", root));
    buf
}

// --- Écran côté inventaire -------------------------------------------------------------------

/// Offre telle que l'inventaire la vérifie au moment de l'échange.
#[derive(Clone, Debug)]
pub struct WindowOffer {
    pub net_id: i32,
    pub want_a: ItemStack,
    pub want_b: Option<ItemStack>,
    pub gives: ItemStack,
    /// Offre épuisée, ou d'un niveau que le villageois n'a pas encore atteint.
    pub unavailable: bool,
}

/// Événement de l'écran de commerce, remonté par l'inventaire.
#[derive(Clone, Debug)]
pub enum TradeEvent {
    Completed {
        net_id: i32,
        times: u8,
    },
    /// Écran fermé ; objets restés dans les emplacements d'entrée et non rangés.
    Closed {
        leftovers: Vec<ItemStack>,
    },
}

pub struct TradePayment {
    pub output: ItemStack,
    pub counts: [u16; 2],
    pub event: TradeEvent,
}

/// Écran de commerce ouvert, porté par `InventoryManager::trade`.
#[derive(Default)]
pub struct TradeState {
    pub window_id: Option<u8>,
    pub offers: Vec<WindowOffer>,
    /// Les remises sont celles annoncées au joueur lors de l'ouverture de l'écran.
    pricing: Pricing,
    events: Vec<TradeEvent>,
}

impl TradeState {
    pub fn take_events(&mut self) -> Vec<TradeEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn commit_payments(&mut self, events: Vec<TradeEvent>) {
        self.events.extend(events);
    }

    pub fn close(&mut self, leftovers: Vec<ItemStack>) {
        if self.window_id.take().is_some() {
            self.offers.clear();
            self.pricing = Pricing::default();
            self.events.push(TradeEvent::Closed { leftovers });
        }
    }

    /// `CraftRecipe` reçu pendant un commerce : vérifie l'offre et les ingrédients posés,
    /// renvoie l'objet obtenu. `None` si ce n'est pas une offre de cet écran.
    pub fn craft(
        &self,
        inputs: [&ItemStack; 2],
        net_id: u32,
        times: u8,
    ) -> Option<Result<TradePayment, ()>> {
        self.window_id?;
        let offer = self.offers.iter().find(|o| o.net_id as u32 == net_id)?;
        Some(offer.payment(inputs, times.max(1)))
    }
}

impl WindowOffer {
    fn payment(&self, inputs: [&ItemStack; 2], times: u8) -> Result<TradePayment, ()> {
        if self.unavailable {
            return Err(());
        }
        let matches_price = |want: &ItemStack, slot: usize| {
            want.count.checked_mul(u16::from(times)).filter(|&count| {
                count != 0 && inputs[slot].id == want.id && inputs[slot].count >= count
            })
        };
        for [first, second] in [[0, 1], [1, 0]] {
            let Some(price_a) = matches_price(&self.want_a, first) else {
                continue;
            };
            let price_b = match &self.want_b {
                Some(want) => matches_price(want, second),
                None => Some(0),
            };
            let Some(price_b) = price_b else {
                continue;
            };
            let mut counts = [0; 2];
            counts[first] = price_a;
            counts[second] = price_b;
            let mut output = self.gives.clone();
            output.count = output.count.saturating_mul(u16::from(times)).min(64);
            return Ok(TradePayment {
                output,
                counts,
                event: TradeEvent::Completed {
                    net_id: self.net_id,
                    times,
                },
            });
        }
        Err(())
    }
}

/// Remises d'un écran de commerce : Héros du village du joueur, et guérison du villageois.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pricing {
    /// Niveau de l'effet Héros du village du joueur.
    pub hero: Option<u8>,
    /// Réputation gagnée par la guérison : clé 115 (`HighTierCuredDiscount`, -20) comptée cinq fois, plus la clé
    /// 114 (`LowTierCuredDiscount`, -25), soit 125.
    pub cure: i32,
}

impl Pricing {
    #[cfg(test)]
    pub fn hero(amplifier: u8) -> Self {
        Self {
            hero: Some(amplifier),
            cure: 0,
        }
    }

    /// Remises du villageois `mob` pour un joueur sous Héros du village de niveau `hero`.
    pub fn for_villager(mob: &crate::mob_entities::MobEntity, hero: Option<u8>) -> Self {
        let key = |key| super::state::meta_int(&mob.base, key).unwrap_or(0);
        let low = key(crate::zombification::LOW_TIER_CURED_DISCOUNT_KEY);
        let high = key(crate::zombification::HIGH_TIER_CURED_DISCOUNT_KEY);
        Self {
            hero,
            cure: -(5 * high + low),
        }
    }
}

/// Prix affiché du premier objet demandé. Guérison relevée sur BDS 1.26.70.3 (bibliothécaire guéri,
/// `villages-explo`) : chaque prix baisse de la partie entière de 125 × le multiplicateur de l'offre (24 papiers
/// à 0,05 : 18 ; livre enchanté à 28 émeraudes et 0,2 : 3), sans descendre sous un.
/// The hero discount comes first, then the cure one (BDS 1.26.70.3, `villages-restes/guerison-heros`: cured cleric,
/// player under Hero of the Village V, 32 rotten flesh shown at 9, 22 nether warts at 4).
fn priced_first_input(offer: &Offer, pricing: Pricing) -> ItemStack {
    let mut input = offer.want_a.clone();
    if let Some(amplifier) = pricing.hero {
        // BDS 1.26.66.1, cx-hero-prix-bds : la remise est tronquée, puis vaut au moins un.
        let fraction = 0.30 + 0.0625 * f32::from(amplifier);
        let discount = (f32::from(input.count) * fraction) as u16;
        input.count = input.count.saturating_sub(discount.max(1)).max(1);
    }
    if pricing.cure > 0 {
        let discount = (pricing.cure as f32 * offer.price_multiplier).floor() as i32;
        input.count = (i32::from(input.count) - discount).max(1) as u16;
    }
    input
}

fn window_offers(data: &VillagerData, pricing: Pricing) -> Vec<WindowOffer> {
    data.offers
        .iter()
        .map(|o| WindowOffer {
            net_id: o.net_id,
            want_a: priced_first_input(o, pricing),
            want_b: o.want_b.clone(),
            gives: o.gives.clone(),
            unavailable: o.uses >= o.max_uses || (!data.wandering && o.tier > data.tier),
        })
        .collect()
}

// --- Ouverture, échange, fermeture -----------------------------------------------------------

fn send_update_trade(ctx: &mut Ctx, addr: SocketAddr, villager: u64, window_id: u8) {
    let Some(mob) = ctx.mobs.get(villager) else {
        return;
    };
    let Some(data) = mob.state.villager.as_ref() else {
        return;
    };
    let hero = ctx
        .connections
        .get(&addr)
        .and_then(|conn| {
            conn.player
                .effects
                .get(crate::effects::EffectKind::HeroOfTheVillage)
        })
        .map(|effect| effect.amplifier);
    let pricing = Pricing::for_villager(mob, hero);
    let packet = UpdateTrade {
        window_id,
        window_type: UpdateTrade::WINDOW_TYPE_TRADE,
        size: 0,
        trade_tier: i32::from(data.tier),
        villager_unique_id: mob.base.entity_unique_id,
        entity_unique_id: -1,
        display_name: display_name(data).to_string(),
        new_trade_ui: true,
        demand_based_prices: true,
        offers_nbt: offers_nbt(data, pricing),
    };
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.inventory_manager.trade.pricing = pricing;
        conn.inventory_manager.trade.offers = window_offers(data, pricing);
    }
    ctx.send(addr, packet_id::UPDATE_TRADE, &packet.encode());
}

pub fn open(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(unique) = ctx.connections.get(&addr).map(|c| c.entity_unique_id) else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let trade_ctx = TradeContext {
        mark_variant: super::state::meta_int(&mob.base, keys::MARK_VARIANT).unwrap_or(0),
        overworld: mob.base.dimension == 0,
        origin: Some([
            mob.base.position[0].floor() as i32,
            mob.base.position[2].floor() as i32,
        ]),
    };
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    ensure_offers_in(data, trade_ctx);
    if data.offers.is_empty() {
        return;
    }
    data.trading_with = Some(unique);
    mob.base.velocity = [0.0; 3];
    set_meta(
        &mut mob.base,
        keys::TRADE_TARGET,
        types::LONG,
        MetadataValue::Long(unique),
    );
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    let window_id = conn.inventory_manager.open_trade_window();
    conn.entity_link.trading_with = Some(target);
    send_update_trade(ctx, addr, target, window_id);
    ctx.mob_sound(target, "haggle");
    ctx.sync_mob(target, &[keys::TRADE_TARGET]);
}

/// Traite les échanges faits et la fermeture de l'écran.
pub fn on_events(ctx: &mut Ctx, addr: SocketAddr, events: Vec<TradeEvent>) {
    for event in events {
        match event {
            TradeEvent::Completed { net_id, times } => completed(ctx, addr, net_id, times),
            TradeEvent::Closed { leftovers } => {
                let pos = ctx
                    .connections
                    .get(&addr)
                    .map(|c| (c.current_dimension, c.position));
                if let Some((dim, pos)) = pos {
                    for item in leftovers {
                        ctx.drop_item(dim, pos, item);
                    }
                }
                end_session(ctx, addr);
            }
        }
    }
}

fn completed(ctx: &mut Ctx, addr: SocketAddr, net_id: i32, times: u8) {
    let Some(villager) = ctx
        .connections
        .get(&addr)
        .and_then(|c| c.entity_link.trading_with)
    else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(villager) else {
        return;
    };
    let (dimension, position) = (mob.base.dimension, mob.base.position);
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    let Some(offer) = data.offers.iter_mut().find(|o| o.net_id == net_id) else {
        return;
    };
    let times = i32::from(times.max(1));
    offer.uses = (offer.uses + times).min(offer.max_uses);
    let reward = offer.reward_exp;
    let exp_gain = offer.trader_exp * times;
    data.experience += exp_gain;
    let mut levelled = false;
    if !data.wandering {
        while (data.tier as usize) + 1 < TIER_EXP.len()
            && data.experience >= TIER_EXP[data.tier as usize + 1]
        {
            data.tier += 1;
            levelled = true;
        }
    }
    if levelled {
        super::villager_life::on_level_up(data);
    }
    let (experience, tier) = (data.experience, data.tier);
    set_meta(
        &mut mob.base,
        keys::TRADE_EXPERIENCE,
        types::INT,
        MetadataValue::Int(experience),
    );
    set_meta(
        &mut mob.base,
        keys::TRADE_TIER,
        types::INT,
        MetadataValue::Int(i32::from(tier)),
    );
    // BDS : seule l'expérience (clé 103) change après un échange.
    if levelled {
        ctx.sync_mob(villager, &[keys::TRADE_TIER, keys::TRADE_EXPERIENCE]);
    } else {
        ctx.sync_mob(villager, &[keys::TRADE_EXPERIENCE]);
    }
    ctx.mob_sound(villager, "haggle.yes");
    if reward {
        // Java et Bedrock : 3 à 6 points par échange, 5 de plus quand le villageois monte de niveau.
        let mut xp = rand::thread_rng().gen_range(3..=6) * times as u32;
        if levelled {
            xp += 5;
        }
        ctx.drop_xp(dimension, position, xp);
    }
    // BDS 1.26.66.1 ne renvoie pas l'écran après un échange, même quand le villageois monte de niveau
    // (`vill3.json`, `vill5.json`) : le client a toutes les offres et suit la clé 101. L'inventaire, lui,
    // débloque les offres du nouveau niveau.
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    let trade = &mut conn.inventory_manager.trade;
    if trade.window_id.is_none() {
        return;
    }
    if let Some(data) = ctx
        .mobs
        .get(villager)
        .and_then(|mob| mob.state.villager.as_ref())
    {
        trade.offers = window_offers(data, trade.pricing);
    }
}

fn end_session(ctx: &mut Ctx, addr: SocketAddr) {
    let Some(villager) = ctx
        .connections
        .get_mut(&addr)
        .and_then(|c| c.entity_link.trading_with.take())
    else {
        return;
    };
    if let Some(mob) = ctx.mobs.get_mut(villager) {
        if let Some(data) = mob.state.villager.as_mut() {
            data.trading_with = None;
            super::villager_life::on_trade_closed(data);
        }
        set_meta(
            &mut mob.base,
            keys::TRADE_TARGET,
            types::LONG,
            MetadataValue::Long(0),
        );
        ctx.sync_mob(villager, &[keys::TRADE_TARGET]);
    }
}

/// Le joueur part : l'écran est fermé et le villageois libéré.
pub fn close_for(ctx: &mut Ctx, addr: SocketAddr) {
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.inventory_manager.trade.close(Vec::new());
        conn.inventory_manager.trade.take_events();
    }
    end_session(ctx, addr);
}

// --- Métier ----------------------------------------------------------------------------------

/// Métier donné par un poste de travail.
pub fn profession_for_block(name: &str) -> Option<Profession> {
    Some(match name.strip_prefix("minecraft:")? {
        "composter" => Profession::Farmer,
        "barrel" => Profession::Fisherman,
        "loom" => Profession::Shepherd,
        "fletching_table" => Profession::Fletcher,
        "lectern" => Profession::Librarian,
        "cartography_table" => Profession::Cartographer,
        "brewing_stand" => Profession::Cleric,
        "blast_furnace" | "lit_blast_furnace" => Profession::Armorer,
        "grindstone" => Profession::Weaponsmith,
        "smithing_table" => Profession::Toolsmith,
        "smoker" | "lit_smoker" => Profession::Butcher,
        "cauldron" => Profession::Leatherworker,
        "stonecutter_block" => Profession::Mason,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mason_novice_offers_match_bds() {
        let mut data = VillagerData::new(Profession::Mason, false);
        ensure_offers(&mut data);
        // BDS 1.26.52.3 : 10 argiles contre 1 émeraude, 1 émeraude contre 10 briques.
        let clay = crate::item_registry::network_id("minecraft:clay_ball").unwrap();
        let first = &data.offers[0];
        assert_eq!((first.want_a.id, first.want_a.count), (clay, 10));
        assert_eq!(first.gives.count, 1);
        assert_eq!(first.trader_exp, 2);
        assert_eq!(first.max_uses, 16);
        // BDS 1.26.66.1 : 9 offres sur 5 niveaux, envoyées d'un coup.
        assert_eq!(data.offers.len(), 9);
        assert_eq!(data.offers.iter().filter(|o| o.tier == 0).count(), 2);
        assert_eq!(data.offers.last().map(|o| o.tier), Some(4));
    }

    #[test]
    fn librarian_sells_enchanted_books_at_the_table_price() {
        let book = crate::item_registry::network_id("minecraft:enchanted_book").unwrap();
        let mut seen = 0;
        for _ in 0..200 {
            let mut data = VillagerData::new(Profession::Librarian, false);
            ensure_offers(&mut data);
            assert!(data.offers.iter().any(|o| o.tier == 4));
            for offer in data.offers.iter().filter(|o| o.gives.id == book) {
                seen += 1;
                let enchants = crate::enchantments::enchantments_of(&offer.gives);
                assert_eq!(enchants.len(), 1);
                let e = &enchants[0];
                assert!(tradeable_book_enchantment(e.kind));
                // 2 + 3 × niveau + [0 ; 5 + 10 × niveau[, doublé au trésor, plafonné à 64.
                let l = i32::from(e.level);
                let factor = if treasure_enchantment(e.kind) { 2 } else { 1 };
                let price = i32::from(offer.want_a.count);
                assert!(price >= ((2 + 3 * l) * factor).min(64), "{price} {e:?}");
                assert!(price <= ((6 + 13 * l) * factor).min(64), "{price} {e:?}");
                assert_eq!(offer.want_b.as_ref().map(|b| b.count), Some(1));
            }
        }
        assert!(seen > 100);
    }

    #[test]
    fn legacy_table_names_and_bds_offer_fields() {
        // BDS 1.26.70.3 (suite `echanges`, 20 villageois par métier).
        let name = |s: &ItemStack| crate::item_registry::item_name_by_id(s.id).unwrap();
        for _ in 0..20 {
            let mut fisherman = VillagerData::new(Profession::Fisherman, false);
            ensure_offers(&mut fisherman);
            let wants: Vec<&str> = fisherman.offers.iter().map(|o| name(&o.want_a)).collect();
            assert!(wants.contains(&"minecraft:cod"), "{wants:?}");
            assert!(wants.contains(&"minecraft:tropical_fish"), "{wants:?}");

            let mut leather = VillagerData::new(Profession::Leatherworker, false);
            ensure_offers(&mut leather);
            let horse = leather
                .offers
                .iter()
                .find(|o| name(&o.gives) == "minecraft:leather_horse_armor")
                .expect("armure de cheval en cuir au niveau 3");
            let color = crate::item_extra_data::nbt_int(&horse.gives, "customColor").unwrap();
            assert_eq!(color as u32 >> 24, 0xFF, "couleur opaque");
            assert!(leather
                .offers
                .iter()
                .any(|o| name(&o.want_a) == "minecraft:turtle_scute"));

            let mut librarian = VillagerData::new(Profession::Librarian, false);
            ensure_offers(&mut librarian);
            for o in librarian.offers.iter().filter(|o| o.want_b.is_some()) {
                assert_eq!(
                    o.price_multiplier_b,
                    o.price_multiplier,
                    "{}",
                    name(&o.gives)
                );
            }

            let mut fletcher = VillagerData::new(Profession::Fletcher, false);
            ensure_offers(&mut fletcher);
            for o in fletcher
                .offers
                .iter()
                .filter(|o| o.tier == 4 && o.want_b.is_some())
            {
                // Flèches à effet : identifiant de la potion plus un (BDS : 18 lenteur, 24 dégâts).
                assert_eq!(name(&o.gives), "minecraft:arrow");
                assert!(o.gives.meta > 1, "{}", o.gives.meta);
            }

            let mut cartographer = VillagerData::new(Profession::Cartographer, false);
            ensure_offers(&mut cartographer);
            assert_eq!(cartographer.offers.len(), 10);
            // Deux offres tirées par niveau parmi celles dont les filtres passent : pour un villageois des plaines,
            // cartes des villages de taïga (8) ou de savane (10) au niveau 1, monument (3) ou chambres des épreuves
            // (14) au niveau 2, manoir (4) au niveau 4.
            for o in cartographer
                .offers
                .iter()
                .filter(|o| name(&o.gives) == "minecraft:filled_map")
            {
                let allowed: &[u32] = match o.tier {
                    1 => &[8, 10],
                    2 => &[3, 14],
                    4 => &[4],
                    t => panic!("carte au niveau {t}"),
                };
                assert!(
                    allowed.contains(&o.gives.meta),
                    "niveau {} : {}",
                    o.tier,
                    o.gives.meta
                );
            }
            assert!(cartographer
                .offers
                .iter()
                .any(|o| o.tier == 4 && name(&o.gives) == "minecraft:filled_map"));
            for o in cartographer.offers.iter().filter(|o| o.want_b.is_some()) {
                assert_eq!(o.price_multiplier_b, 0.0);
            }
        }
        let mut wandering = VillagerData::new(Profession::Unskilled, true);
        ensure_offers(&mut wandering);
        let bytes = offers_nbt(&wandering, Pricing::default());
        let root = mc_rs_nbt::read_nbt_network(&mut &bytes[..]).unwrap();
        match root.compound.get("TierExpRequirements") {
            Some(NbtTag::List(tiers)) => assert_eq!(tiers.len(), 1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn random_dye_averages_whole_channels() {
        use crate::dyes::DyeColor as D;
        // Couleurs relevées sur BDS 1.26.70.3 (suite `echanges`, maroquiniers).
        let hex = |dyes: &[D]| mix_dyes(dyes) as u32 & 0xFF_FFFF;
        assert_eq!(hex(&[D::Pink]), 0xF38BAA);
        assert_eq!(hex(&[D::Orange, D::Lime]), 0xBCA31E);
        assert_eq!(hex(&[D::Magenta, D::Magenta, D::Gray]), 0x9C4E99);
        assert_eq!(hex(&[D::White, D::Orange, D::Lime]), 0xCDBD64);
        assert_eq!(hex(&[D::Green, D::Black]), 0x3D4C1B);
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            assert_eq!(random_dye_color(&mut rng) as u32 >> 24, 0xFF);
        }
        assert!(filter_passes(
            &serde_json::json!({"any_of": [
                {"test": "is_mark_variant", "subject": "self", "value": 0, "operator": "="},
                {"test": "is_mark_variant", "subject": "self", "value": 4, "operator": "="}]}),
            TradeContext::default()
        ));
        assert!(!filter_passes(
            &serde_json::json!({"test": "in_overworld", "subject": "self", "value": true, "operator": "="}),
            TradeContext {
                mark_variant: 0,
                overworld: false,
                origin: None
            }
        ));
    }

    #[test]
    fn armorer_offers_match_bds() {
        // BDS 1.26.70.3 (vill3, vill5, vill6, vill7) : 9 offres, seau de lave au niveau 3, armures de
        // diamant enchantées aux niveaux 4 et 5, prix de la table plus 5 à 19 niveaux.
        for _ in 0..20 {
            let mut data = VillagerData::new(Profession::Armorer, false);
            ensure_offers(&mut data);
            assert_eq!(data.offers.len(), 9);
            let tiers: Vec<u8> = data.offers.iter().map(|o| o.tier).collect();
            assert_eq!(tiers, [0, 0, 1, 1, 2, 2, 2, 3, 4]);
            let name = |s: &ItemStack| crate::item_registry::item_name_by_id(s.id).unwrap();
            let coal = &data.offers[0];
            assert_eq!(name(&coal.want_a), "minecraft:coal");
            assert_eq!(coal.exact_meta, [true, false]);
            let lava = &data.offers[4];
            assert_eq!(name(&lava.want_a), "minecraft:lava_bucket");
            assert!(lava.exact_meta[0]);
            for o in &data.offers[7..] {
                let item = name(&o.gives);
                assert!(item.starts_with("minecraft:diamond_"), "{item}");
                assert!(!o.gives.extra_data.is_empty(), "{item} enchanté");
                let base = match item {
                    "minecraft:diamond_leggings" | "minecraft:diamond_chestplate" => {
                        if item.ends_with("leggings") {
                            14
                        } else {
                            16
                        }
                    }
                    _ => 8,
                };
                let extra = i32::from(o.want_a.count) - base;
                assert!((5..=19).contains(&extra), "{item} : {extra}");
            }
            let bytes = offers_nbt(&data, Pricing::default());
            let root = mc_rs_nbt::read_nbt_network(&mut &bytes[..]).unwrap();
            let Some(NbtTag::List(recipes)) = root.compound.get("Recipes") else {
                panic!("Recipes");
            };
            let damage = |i: usize, key: &str| {
                let NbtTag::Compound(r) = &recipes[i] else {
                    panic!()
                };
                let Some(NbtTag::Compound(c)) = r.get(key) else {
                    panic!()
                };
                c.get("Damage").cloned()
            };
            assert_eq!(damage(0, "buyA"), Some(NbtTag::Short(0)));
            assert_eq!(damage(1, "buyA"), Some(NbtTag::Short(32767)));
            assert_eq!(damage(4, "buyA"), Some(NbtTag::Short(0)));
            let NbtTag::Compound(r) = &recipes[8] else {
                panic!()
            };
            let Some(NbtTag::Compound(sell)) = r.get("sell") else {
                panic!()
            };
            assert!(sell.contains_key("tag"), "enchantements dans sell.tag");
            let back = offer_from_recipe(r).unwrap();
            assert_eq!(
                crate::item_extra_data::nbt_of(&back.gives),
                crate::item_extra_data::nbt_of(&data.offers[8].gives)
            );
            let NbtTag::Compound(r0) = &recipes[0] else {
                panic!()
            };
            assert_eq!(offer_from_recipe(r0).unwrap().exact_meta, [true, false]);
        }
    }

    #[test]
    fn every_profession_has_novice_offers() {
        for p in [
            Profession::Farmer,
            Profession::Fisherman,
            Profession::Shepherd,
            Profession::Fletcher,
            Profession::Cartographer,
            Profession::Cleric,
            Profession::Armorer,
            Profession::Weaponsmith,
            Profession::Toolsmith,
            Profession::Butcher,
            Profession::Leatherworker,
            Profession::Mason,
        ] {
            let mut data = VillagerData::new(p, false);
            ensure_offers(&mut data);
            assert!(!data.offers.is_empty(), "{p:?}");
        }
        let mut wandering = VillagerData::new(Profession::Unskilled, true);
        ensure_offers(&mut wandering);
        assert!(wandering.offers.len() >= 5, "marchand ambulant");
    }

    #[test]
    fn craft_checks_offer_and_inputs() {
        let mut data = VillagerData::new(Profession::Mason, false);
        ensure_offers(&mut data);
        let state = TradeState {
            window_id: Some(2),
            offers: window_offers(&data, Pricing::default()),
            ..TradeState::default()
        };
        let offer = data.offers[0].clone();
        let mut paid = offer.want_a.clone();
        let air = ItemStack::AIR;
        assert!(matches!(
            state.craft([&paid, &air], offer.net_id as u32, 1),
            Some(Ok(_))
        ));
        paid.count -= 1;
        assert!(matches!(
            state.craft([&paid, &air], offer.net_id as u32, 1),
            Some(Err(()))
        ));
        assert!(
            state.craft([&paid, &air], 1, 1).is_none(),
            "pas une offre de cet écran"
        );
        // Offre du niveau 2 : verrouillée tant que le villageois est novice.
        let locked = data.offers.iter().find(|o| o.tier == 1).unwrap().clone();
        let stone = locked.want_a.clone();
        assert!(matches!(
            state.craft([&stone, &air], locked.net_id as u32, 1),
            Some(Err(()))
        ));
    }

    #[test]
    fn cured_villager_prices_match_bds() {
        // Bibliothécaire guéri sur BDS 1.26.70.3 (`villages-explo/guerison-prix`).
        let cured = Pricing {
            hero: None,
            cure: 125,
        };
        let offer = |count: u16, price_multiplier: f32| Offer {
            net_id: 1,
            want_a: ItemStack::new(1, count, 0),
            want_b: None,
            exact_meta: [false; 2],
            gives: ItemStack::new(1, 1, 0),
            max_uses: 16,
            uses: 0,
            trader_exp: 1,
            reward_exp: true,
            price_multiplier,
            price_multiplier_b: 0.0,
            tier: 0,
        };
        for (count, multiplier, price) in [(24, 0.05, 18), (9, 0.05, 3), (4, 0.05, 1), (28, 0.2, 3)]
        {
            assert_eq!(
                priced_first_input(&offer(count, multiplier), cured).count,
                price
            );
        }
    }

    #[test]
    fn hero_discount_comes_before_the_cure_one() {
        // Cured cleric, player under Hero of the Village V, on BDS 1.26.70.3 (`villages-restes/guerison-heros`).
        let pricing = Pricing {
            hero: Some(4),
            cure: 125,
        };
        let offer = |count: u16| Offer {
            net_id: 1,
            want_a: ItemStack::new(1, count, 0),
            want_b: None,
            exact_meta: [false; 2],
            gives: ItemStack::new(1, 1, 0),
            max_uses: 16,
            uses: 0,
            trader_exp: 1,
            reward_exp: true,
            price_multiplier: 0.05,
            price_multiplier_b: 0.0,
            tier: 0,
        };
        for (count, price) in [(32, 9), (3, 1), (2, 1), (4, 1), (9, 1), (5, 1), (22, 4)] {
            assert_eq!(priced_first_input(&offer(count), pricing).count, price);
        }
    }

    #[test]
    fn village_hero_prices_match_the_window_and_the_payment() {
        let mut data = VillagerData::new(Profession::Fletcher, false);
        ensure_offers(&mut data);
        let offer = &data.offers[0];
        assert_eq!(offer.want_a.count, 32);
        for (amplifier, count) in [(0, 23), (1, 21), (2, 19), (4, 15), (10, 3), (255, 1)] {
            assert_eq!(
                priced_first_input(offer, Pricing::hero(amplifier)).count,
                count
            );
        }
        let pricing = Pricing::hero(0);
        let recipes = recipe_tags(&data, true, pricing);
        let NbtTag::Compound(recipe) = &recipes[0] else {
            panic!("Recette du fléchier");
        };
        let Some(NbtTag::Compound(input)) = recipe.get("buyA") else {
            panic!("Prix de la recette");
        };
        assert_eq!(input.get("Count"), Some(&NbtTag::Byte(23)));
        assert_eq!(recipe.get("buyCountA"), Some(&NbtTag::Int(32)));
        assert_eq!(offer_from_recipe(recipe).unwrap().want_a.count, 32);

        let state = TradeState {
            window_id: Some(2),
            offers: window_offers(&data, pricing),
            pricing,
            ..TradeState::default()
        };
        let mut paid = offer.want_a.clone();
        paid.count = 22;
        let net_id = offer.net_id as u32;
        assert!(matches!(
            state.craft([&paid, &ItemStack::AIR], net_id, 1),
            Some(Err(()))
        ));
        paid.count = 23;
        let payment = state
            .craft([&paid, &ItemStack::AIR], net_id, 1)
            .unwrap()
            .unwrap();
        assert_eq!(payment.counts, [23, 0]);
        assert_eq!(payment.output.count, 1);
    }

    #[test]
    fn offers_nbt_has_bds_fields() {
        let mut data = VillagerData::new(Profession::Mason, false);
        ensure_offers(&mut data);
        let bytes = offers_nbt(&data, Pricing::default());
        let root = mc_rs_nbt::read_nbt_network(&mut &bytes[..]).unwrap();
        let Some(NbtTag::List(recipes)) = root.compound.get("Recipes") else {
            panic!("Recipes");
        };
        let NbtTag::Compound(r) = &recipes[0] else {
            panic!()
        };
        for key in [
            "buyA",
            "buyCountA",
            "buyCountB",
            "demand",
            "maxUses",
            "netId",
            "priceMultiplierA",
            "priceMultiplierB",
            "rewardExp",
            "sell",
            "tier",
            "traderExp",
            "uses",
        ] {
            assert!(r.contains_key(key), "{key}");
        }
        let Some(NbtTag::Compound(a)) = r.get("buyA") else {
            panic!()
        };
        assert_eq!(a.get("Damage"), Some(&NbtTag::Short(32767)));
    }
}
