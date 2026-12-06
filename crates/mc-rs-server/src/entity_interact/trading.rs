//! Commerce avec les villageois et le marchand ambulant : offres tirées des tables
//! `economy_trades/*` (`data/trading.json`, bedrock-samples), écran UpdateTrade, échange
//! exécuté par l'ItemStackRequest, expérience et niveaux, réapprovisionnement, métier pris
//! auprès d'un poste de travail.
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
use crate::world::block_registry::BLOCKS;

/// Expérience à atteindre pour chaque niveau (BDS : `TierExpRequirements`).
pub const TIER_EXP: [i32; 5] = [0, 10, 70, 150, 250];
/// Délai minimal entre deux réapprovisionnements : une demi-journée (deux par jour), en ticks serveur.
const RESTOCK_INTERVAL: u32 = 12_000 * 5;
/// Rayon de recherche d'un poste de travail (blocs).
const WORKSTATION_RANGE: i32 = 8;

/// Identifiants réseau des offres, uniques sur le serveur (BDS commence vers 4796).
static NEXT_NET_ID: AtomicI32 = AtomicI32::new(4096);

/// Offre d'un villageois.
#[derive(Clone, Debug)]
pub struct Offer {
    pub net_id: i32,
    pub want_a: ItemStack,
    pub want_b: Option<ItemStack>,
    pub gives: ItemStack,
    pub max_uses: i32,
    pub uses: i32,
    pub trader_exp: i32,
    pub reward_exp: bool,
    pub price_multiplier: f32,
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
    num_to_select: Option<usize>,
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
        // shortcut: pas de table pour le bibliothécaire (livres enchantés), à ajouter avec les enchantements.
        Profession::Librarian | Profession::Unskilled | Profession::Nitwit => return None,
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

/// Objet d'une offre. `None` si l'objet n'existe pas dans le registre ou dépend d'une fonction
/// non gérée (enchantement, potion, carte).
fn resolve(spec: &ItemSpec, rng: &mut impl Rng) -> Option<ItemStack> {
    let mut meta: u32 = 0;
    let mut name = spec.item.clone();
    if name.matches(':').count() == 2 {
        let (base, aux) = name.rsplit_once(':')?;
        meta = aux.parse().ok()?;
        name = base.to_string();
    }
    if name == "minecraft:dye" {
        name = format!("minecraft:{}", LEGACY_DYES.get(meta as usize)?);
        meta = 0;
    }
    if name == "minecraft:bucket" && meta != 0 {
        // shortcut: anciens seaux remplis (`bucket:N`), à traduire si une table en a besoin.
        return None;
    }
    for f in &spec.functions {
        match f.get("function").and_then(|v| v.as_str()) {
            Some("random_aux_value") => {
                let min = f["values"]["min"].as_u64().unwrap_or(0) as u32;
                let max = f["values"]["max"].as_u64().unwrap_or(0) as u32;
                meta = rng.gen_range(min..=max.max(min));
            }
            Some("random_dye") => {
                name = format!(
                    "minecraft:{}",
                    LEGACY_DYES[rng.gen_range(0..LEGACY_DYES.len())]
                );
            }
            // shortcut: enchantements, potions et cartes d'exploration absents, offres retirées jusqu'à leur arrivée.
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
    Some(stack)
}

fn pick<'a>(choice: &'a ItemChoice, rng: &mut impl Rng) -> Option<&'a ItemSpec> {
    match choice {
        ItemChoice::Item(spec) => Some(spec),
        ItemChoice::Choice { choice } => choice.choose(rng),
    }
}

fn build_offer(spec: &TradeSpec, tier: u8, rng: &mut impl Rng) -> Option<Offer> {
    let a_spec = pick(spec.wants.first()?, rng)?;
    let want_a = resolve(a_spec, rng)?;
    let want_b = match spec.wants.get(1) {
        Some(choice) => Some(resolve(pick(choice, rng)?, rng)?),
        None => None,
    };
    let gives = resolve(pick(spec.gives.first()?, rng)?, rng)?;
    Some(Offer {
        net_id: NEXT_NET_ID.fetch_add(1, Ordering::Relaxed),
        want_a,
        want_b,
        gives,
        max_uses: spec.max_uses.unwrap_or(12),
        uses: 0,
        trader_exp: spec.trader_exp.unwrap_or(1),
        reward_exp: spec.reward_exp.unwrap_or(true),
        price_multiplier: a_spec.price_multiplier.unwrap_or(0.05),
        tier,
    })
}

/// Tire les offres d'un niveau : toutes celles du niveau, ou `num_to_select` par groupe.
fn offers_for_tier(table: &str, tier: u8, rng: &mut impl Rng) -> Vec<Offer> {
    let Some(spec) = TABLES.get(table).and_then(|t| t.tiers.get(tier as usize)) else {
        return Vec::new();
    };
    let mut out: Vec<Offer> = spec
        .trades
        .iter()
        .filter_map(|t| build_offer(t, tier, rng))
        .collect();
    for group in &spec.groups {
        let n = group.num_to_select.unwrap_or(group.trades.len());
        let mut candidates: Vec<&TradeSpec> = group.trades.iter().collect();
        candidates.shuffle(rng);
        out.extend(
            candidates
                .into_iter()
                .filter_map(|t| build_offer(t, tier, rng))
                .take(n),
        );
    }
    out
}

/// Tire les offres de tous les niveaux dès que le métier est connu : BDS 1.26.66.1 les envoie
/// toutes dans l'UpdateTrade, celles des niveaux suivants restent verrouillées à l'écran.
pub fn ensure_offers(data: &mut VillagerData) {
    let Some(table) = table_name(data.profession, data.wandering) else {
        return;
    };
    let mut rng = rand::thread_rng();
    let target = TABLES.get(table).map_or(0, |t| t.tiers.len()) as u8;
    while data.generated_tiers < target {
        let tier = data.generated_tiers;
        let new = offers_for_tier(table, tier, &mut rng);
        data.offers.extend(new);
        data.generated_tiers += 1;
    }
}

// --- NBT de l'écran --------------------------------------------------------------------------

fn item_nbt(item: &ItemStack, want: bool) -> NbtCompound {
    let name = crate::item_registry::item_name_by_id(item.id).unwrap_or("minecraft:air");
    let block = crate::inventory::item_to_block(item.id);
    // BDS : 32767 (« toute valeur ») pour un objet demandé sans valeur auxiliaire.
    let damage = if want && item.meta == 0 && block.is_none() {
        32767
    } else {
        item.meta as i16
    };
    let mut c = NbtCompound::new();
    c.insert("Count".into(), NbtTag::Byte(item.count.min(127) as i8));
    c.insert("Damage".into(), NbtTag::Short(damage));
    c.insert("Name".into(), NbtTag::String(name.to_string()));
    c.insert("WasPickedUp".into(), NbtTag::Byte(0));
    if let Some(rid) = block {
        let mut b = NbtCompound::new();
        b.insert(
            "name".into(),
            NbtTag::String(BLOCKS.name_for(rid).unwrap_or(name).to_string()),
        );
        b.insert(
            "states".into(),
            NbtTag::Compound(crate::world::block_state_lookup::states_nbt(rid)),
        );
        b.insert(
            "version".into(),
            NbtTag::Int(crate::world::block_state_lookup::block_version()),
        );
        c.insert("Block".into(), NbtTag::Compound(b));
    }
    c
}

/// Offres au format des recettes (`Recipes`) de l'UpdateTrade. La sauvegarde de BDS 1.26.66.1 range les
/// mêmes champs dans `Offers`, sans `netId`.
pub fn recipe_tags(data: &VillagerData, with_net_id: bool) -> Vec<NbtTag> {
    data.offers
        .iter()
        .map(|o| {
            let mut r = NbtCompound::new();
            r.insert("buyA".into(), NbtTag::Compound(item_nbt(&o.want_a, true)));
            r.insert("buyCountA".into(), NbtTag::Int(i32::from(o.want_a.count)));
            r.insert(
                "buyCountB".into(),
                NbtTag::Int(o.want_b.as_ref().map(|b| i32::from(b.count)).unwrap_or(0)),
            );
            if let Some(b) = &o.want_b {
                r.insert("buyB".into(), NbtTag::Compound(item_nbt(b, true)));
            }
            r.insert("demand".into(), NbtTag::Int(0));
            r.insert("maxUses".into(), NbtTag::Int(o.max_uses));
            if with_net_id {
                r.insert("netId".into(), NbtTag::Int(o.net_id));
            }
            r.insert("priceMultiplierA".into(), NbtTag::Float(o.price_multiplier));
            r.insert("priceMultiplierB".into(), NbtTag::Float(0.0));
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
        gives: item("sell")?,
        max_uses: int("maxUses").unwrap_or(12),
        uses: int("uses").unwrap_or(0),
        trader_exp: int("traderExp").unwrap_or(1),
        reward_exp: !matches!(r.get("rewardExp"), Some(NbtTag::Byte(0))),
        price_multiplier: match r.get("priceMultiplierA") {
            Some(NbtTag::Float(v)) => *v,
            _ => 0.05,
        },
        tier: int("tier").unwrap_or(0).clamp(0, 4) as u8,
    })
}

/// Offres au format de l'UpdateTrade (NBT réseau).
pub fn offers_nbt(data: &VillagerData) -> Vec<u8> {
    let recipes = recipe_tags(data, true);
    let tiers = TIER_EXP
        .iter()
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

/// Écran de commerce ouvert, porté par `InventoryManager::trade`.
#[derive(Default)]
pub struct TradeState {
    pub window_id: Option<u8>,
    pub offers: Vec<WindowOffer>,
    events: Vec<TradeEvent>,
}

impl TradeState {
    pub fn take_events(&mut self) -> Vec<TradeEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn close(&mut self, leftovers: Vec<ItemStack>) {
        if self.window_id.take().is_some() {
            self.offers.clear();
            self.events.push(TradeEvent::Closed { leftovers });
        }
    }

    /// `CraftRecipe` reçu pendant un commerce : vérifie l'offre et les ingrédients posés,
    /// renvoie l'objet obtenu. `None` si ce n'est pas une offre de cet écran.
    pub fn craft(
        &mut self,
        inputs: [&ItemStack; 2],
        net_id: u32,
        times: u8,
    ) -> Option<Result<ItemStack, ()>> {
        self.window_id?;
        let offer = self.offers.iter().find(|o| o.net_id as u32 == net_id)?;
        let times = u16::from(times.max(1));
        let has = |want: &ItemStack| {
            inputs
                .iter()
                .any(|i| i.id == want.id && i.count >= want.count * times)
        };
        if offer.unavailable || !has(&offer.want_a) || !offer.want_b.as_ref().is_none_or(has) {
            return Some(Err(()));
        }
        let mut out = offer.gives.clone();
        out.count = (out.count * times).min(64);
        self.events.push(TradeEvent::Completed {
            net_id: offer.net_id,
            times: times as u8,
        });
        Some(Ok(out))
    }
}

fn window_offers(data: &VillagerData) -> Vec<WindowOffer> {
    data.offers
        .iter()
        .map(|o| WindowOffer {
            net_id: o.net_id,
            want_a: o.want_a.clone(),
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
        offers_nbt: offers_nbt(data),
    };
    let offers = window_offers(data);
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.inventory_manager.trade.offers = offers;
    }
    ctx.send(addr, packet_id::UPDATE_TRADE, &packet.encode());
}

pub fn open(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(unique) = ctx
        .connections
        .get(&addr)
        .map(|c| c.entity_runtime_id as i64)
    else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    ensure_offers(data);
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
    // BDS ne renvoie pas l'écran après un échange (le client compte les usages) ; il faut
    // le renvoyer quand un niveau débloque des offres. L'inventaire suit dans les deux cas.
    let window = ctx
        .connections
        .get(&addr)
        .and_then(|c| c.inventory_manager.trade.window_id);
    match window {
        Some(window_id) if levelled => send_update_trade(ctx, addr, villager, window_id),
        Some(_) => {
            let offers = ctx
                .mobs
                .get(villager)
                .and_then(|m| m.state.villager.as_ref())
                .map(window_offers)
                .unwrap_or_default();
            if let Some(conn) = ctx.connections.get_mut(&addr) {
                conn.inventory_manager.trade.offers = offers;
            }
        }
        None => {}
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

// --- Métier et réapprovisionnement -----------------------------------------------------------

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

/// Toutes les 2 s : les villageois sans métier prennent un poste libre, ceux qui l'ont perdu
/// sans avoir commercé redeviennent sans métier ; réapprovisionnement deux fois par jour.
pub fn tick(ctx: &mut Ctx, server_tick: u64) {
    for mob in ctx.mobs.all_mut() {
        if let Some(data) = mob.state.villager.as_mut() {
            data.restock_cooldown = data.restock_cooldown.saturating_sub(1);
            if data.restock_cooldown == 0
                && data.offers.iter().any(|o| o.uses > 0)
                && data.trading_with.is_none()
            {
                // shortcut: réapprovisionne à intervalle fixe, sans emploi du temps ni poste à toucher.
                for offer in &mut data.offers {
                    offer.uses = 0;
                }
                data.restock_cooldown = RESTOCK_INTERVAL;
            }
        }
    }
    if !server_tick.is_multiple_of(200) {
        return;
    }
    let villagers: Vec<Candidate> = ctx
        .mobs
        .all()
        .filter(|m| !m.baby)
        .filter_map(|m| {
            let d = m.state.villager.as_ref()?;
            (!d.wandering && d.profession != Profession::Nitwit).then_some((
                m.base.entity_runtime_id,
                m.base.position,
                m.base.dimension,
                d.workstation,
                d.experience == 0,
            ))
        })
        .collect();
    let mut claimed: Vec<[i32; 3]> = ctx
        .mobs
        .all()
        .filter_map(|m| m.state.villager.as_ref()?.workstation)
        .collect();
    for (id, pos, dim, workstation, untouched) in villagers {
        let Some(cache) = ctx
            .connections
            .values()
            .find(|c| c.is_in_game() && c.current_dimension == dim)
            .map(|c| c.chunk_cache_handle())
        else {
            continue;
        };
        let Ok(mut cache) = cache.lock() else {
            continue;
        };
        let change = match workstation {
            Some(ws) => {
                let still = BLOCKS
                    .name_for(cache.get_block(ws[0], ws[1], ws[2]))
                    .and_then(profession_for_block)
                    .is_some();
                // Poste détruit : le villageois qui n'a jamais commercé perd son métier.
                (!still && untouched).then_some(None)
            }
            None => find_workstation(&mut cache, pos, &claimed).map(Some),
        };
        drop(cache);
        let Some(change) = change else {
            continue;
        };
        let Some(mob) = ctx.mobs.get_mut(id) else {
            continue;
        };
        let Some(data) = mob.state.villager.as_mut() else {
            continue;
        };
        match change {
            Some((ws, profession)) => {
                claimed.push(ws);
                data.workstation = Some(ws);
                data.profession = profession;
            }
            None => {
                data.workstation = None;
                data.profession = Profession::Unskilled;
                data.offers.clear();
                data.generated_tiers = 0;
            }
        }
        let variant = data.profession as i32;
        set_meta(
            &mut mob.base,
            keys::VARIANT,
            types::INT,
            MetadataValue::Int(variant),
        );
        ctx.sync_mob(id, &[keys::VARIANT]);
    }
}

/// Villageois candidat : identifiant, position, dimension, poste, jamais commercé.
type Candidate = (u64, [f32; 3], i32, Option<[i32; 3]>, bool);

fn find_workstation(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    pos: [f32; 3],
    claimed: &[[i32; 3]],
) -> Option<([i32; 3], Profession)> {
    let (cx, cy, cz) = (
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    );
    let mut best: Option<(i32, [i32; 3], Profession)> = None;
    for dy in -2..=2 {
        for dx in -WORKSTATION_RANGE..=WORKSTATION_RANGE {
            for dz in -WORKSTATION_RANGE..=WORKSTATION_RANGE {
                let p = [cx + dx, cy + dy, cz + dz];
                if claimed.contains(&p) {
                    continue;
                }
                let Some(prof) = BLOCKS
                    .name_for(cache.get_block(p[0], p[1], p[2]))
                    .and_then(profession_for_block)
                else {
                    continue;
                };
                let d = dx * dx + dy * dy + dz * dz;
                if best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, p, prof));
                }
            }
        }
    }
    best.map(|(_, p, prof)| (p, prof))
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
        let mut state = TradeState {
            window_id: Some(2),
            offers: window_offers(&data),
            events: Vec::new(),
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
        assert_eq!(state.take_events().len(), 1);
    }

    #[test]
    fn offers_nbt_has_bds_fields() {
        let mut data = VillagerData::new(Profession::Mason, false);
        ensure_offers(&mut data);
        let bytes = offers_nbt(&data);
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
