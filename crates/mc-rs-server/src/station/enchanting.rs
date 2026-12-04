//! Table d'enchantement : port de PMMP `EnchantingHelper` (options tirées de la graine d'enchantement du joueur et
//! des bibliothèques autour de la table), `EnchantInventory`, `EnchantingTransaction` (lapis dépensé = rang de
//! l'option, niveau requis, niveaux retirés, nouvelle graine) et `InventoryManager::syncEnchantingTableOptions`.
//!
//! Enchantement aléatoire des butins (`enchant_with_levels`, `enchant_randomly`, trésors de pêche) : même tirage,
//! avec le nombre de niveaux donné par la table de butin (vanilla `EnchantmentHelper::enchantItem`, Allay
//! `FishingEnchantmentHelper`).

use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::station::{EnchantEntry, EnchantOption, PlayerEnchantOptions};
use rand::Rng;

use super::{item_name, short_name, stack, Craft, CraftContext};
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::enchantments::{self, EnchantmentInstance, EnchantmentKind, TABLE_ORDER};
use crate::world::chunk_cache::ChunkCache;
use crate::world::random::Random;

/// PMMP `EnchantingHelper::MAX_BOOKSHELF_COUNT`.
const MAX_BOOKSHELF_COUNT: i32 = 15;

/// Cases de la table (PMMP `EnchantInventory::SLOT_INPUT`, `SLOT_LAPIS`).
pub const SLOT_INPUT: usize = 0;
pub const SLOT_LAPIS: usize = 1;

/// Option proposée par la table (PMMP `EnchantingOption`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnchantingOption {
    pub required_level: i32,
    pub name: String,
    pub enchants: Vec<EnchantmentInstance>,
}

/// Options envoyées au joueur et leurs identifiants réseau (PMMP `enchantingTableOptions`).
#[derive(Debug, Clone, Default)]
pub struct Offer {
    pub options: Vec<EnchantingOption>,
    pub ids: Vec<u32>,
    /// Objet d'entrée pour lequel les options ont été tirées.
    pub input: Option<ItemStack>,
}

/// PMMP `EnchantingHelper::generateOptions`, bibliothèques comptées dans le monde.
pub fn generate_options(
    cache: &mut ChunkCache,
    table: [i32; 3],
    input: &ItemStack,
    seed: i32,
) -> Vec<EnchantingOption> {
    if input.is_air() || enchantments::has_enchantments(input) {
        return Vec::new();
    }
    let bookshelves = count_bookshelves(&BlockWorld::new(cache), table);
    generate_with_bookshelves(input, seed, bookshelves)
}

/// Options d'un objet pour un nombre de bibliothèques donné. Un objet sans famille d'enchantement (bloc,
/// bâton…) n'en a pas : PMMP en envoie trois vides, BDS n'en envoie aucune.
pub fn generate_with_bookshelves(
    input: &ItemStack,
    seed: i32,
    bookshelves: i32,
) -> Vec<EnchantingOption> {
    let name = super::item_name(input).unwrap_or("");
    if input.is_air()
        || enchantments::has_enchantments(input)
        || enchantments::item_tags(name).is_empty()
    {
        return Vec::new();
    }
    let enchantability = super::data::enchantability(name).max(1) as i32;
    let mut random = Random::new(i64::from(seed));
    let base = random.next_range(1, 8) + (bookshelves >> 1) + random.next_range(0, bookshelves);
    let top = (f64::from(base) / 3.0).max(1.0).floor() as i32;
    let middle = (f64::from(base) * 2.0 / 3.0 + 1.0).floor() as i32;
    let bottom = base.max(bookshelves * 2);
    [top, middle, bottom]
        .into_iter()
        .map(|level| create_option(&mut random, name, enchantability, level))
        .collect()
}

/// PMMP `EnchantingHelper::countBookshelves`.
fn count_bookshelves(w: &BlockWorld, table: [i32; 3]) -> i32 {
    let mut count = 0;
    for x in -2i32..=2 {
        for z in -2i32..=2 {
            if x.abs() != 2 && z.abs() != 2 {
                continue;
            }
            let (sx, sz) = (x.clamp(-1, 1), z.clamp(-1, 1));
            let clear = (0..=1).all(|y| {
                state::short_name(w.get([table[0] + sx, table[1] + y, table[2] + sz])) == "air"
            });
            if !clear {
                continue;
            }
            for y in 0..=1 {
                if state::short_name(w.get([table[0] + x, table[1] + y, table[2] + z]))
                    == "bookshelf"
                {
                    count += 1;
                    if count == MAX_BOOKSHELF_COUNT {
                        return count;
                    }
                }
            }
        }
    }
    count
}

/// PMMP `EnchantingHelper::createOption`.
fn create_option(
    random: &mut Random,
    item_name: &str,
    enchantability: i32,
    required_level: i32,
) -> EnchantingOption {
    let mut power = required_level
        + random.next_range(0, enchantability >> 2)
        + random.next_range(0, enchantability >> 2)
        + 1;
    let bonus = 1.0 + (random.next_float() + random.next_float() - 1.0) * 0.15;
    power = (f64::from(power) * bonus).round() as i32;

    let mut result = Vec::new();
    let mut available = available_enchantments(power, item_name, false);
    if let Some(mut last) = weighted_pick(&available, |total| random.next_range(1, total)) {
        result.push(last);
        while random.next_float() <= f64::from(power + 1) / 50.0 {
            available.retain(|e| e.kind != last.kind && e.kind.compatible_with(last.kind));
            let Some(next) = weighted_pick(&available, |total| random.next_range(1, total)) else {
                break;
            };
            result.push(next);
            last = next;
            power >>= 1;
        }
    }
    EnchantingOption {
        required_level,
        name: option_name(random),
        enchants: result,
    }
}

/// PMMP `EnchantingHelper::getAvailableEnchantments` : pour chaque enchantement de la table (familles
/// principales de l'objet ; toutes pour un livre), le plus haut niveau dont la fenêtre de puissance contient
/// `power`. `treasure` ajoute les enchantements hors table (Raccommodage, Agilité aquatique…) applicables à
/// l'objet, comme les butins vanilla marqués `treasure`.
fn available_enchantments(power: i32, item_name: &str, treasure: bool) -> Vec<EnchantmentInstance> {
    let tags = enchantments::item_tags(item_name);
    let mut out = Vec::new();
    for kind in TABLE_ORDER {
        let info = kind.info();
        let primary = enchantments::tags_intersect(info.primary, tags);
        let treasure_ok = treasure && info.primary.is_empty() && kind.applies_to(item_name);
        if !primary && !treasure_ok {
            continue;
        }
        for level in (1..=info.max_level).rev() {
            if power >= kind.min_power(level) && power <= kind.max_power(level) {
                out.push(EnchantmentInstance { kind, level });
                break;
            }
        }
    }
    out
}

/// PMMP `EnchantingHelper::getRandomWeightedEnchantment` : `roll(total)` tire un entier dans `[1, total]`.
fn weighted_pick(
    list: &[EnchantmentInstance],
    mut roll: impl FnMut(i32) -> i32,
) -> Option<EnchantmentInstance> {
    if list.is_empty() {
        return None;
    }
    let total: i32 = list.iter().map(|e| e.kind.weight() as i32).sum();
    let mut weight = roll(total);
    for e in list {
        weight -= e.kind.weight() as i32;
        if weight <= 0 {
            return Some(*e);
        }
    }
    None
}

/// PMMP `EnchantingHelper::getRandomOptionName`.
fn option_name(random: &mut Random) -> String {
    let mut name = String::new();
    for _ in 0..random.next_range(5, 15) {
        name.push((random.next_range(b'a' as i32, b'z' as i32) & 0xff) as u8 as char);
    }
    name
}

/// PMMP `EnchantingHelper::enchantItem` : un livre devient un livre enchanté.
pub fn enchant_item(item: &ItemStack, enchants: &[EnchantmentInstance]) -> ItemStack {
    let mut result = if short_name(item) == "book" {
        stack("minecraft:enchanted_book", item.count).unwrap_or_else(|| item.clone())
    } else {
        item.clone()
    };
    for e in enchants {
        enchantments::add_enchantment(&mut result, *e);
    }
    result
}

/// Paquet `PlayerEnchantOptions`. PMMP met tous les enchantements dans la première liste avec la case 0 ; BDS
/// 1.26.66.1 (banc `postes/enchantement`, pioche en fer) envoie le masque de l'objet (1024) et range chaque
/// enchantement dans la liste de son type d'activation (Efficacité dans la troisième, Solidité dans la
/// deuxième), d'où [`item_slot_flags`] et [`activation_list`].
pub fn options_packet(
    options: &[EnchantingOption],
    ids: &[u32],
    item: &ItemStack,
) -> PlayerEnchantOptions {
    let slot = item_name(item).map_or(0, item_slot_flags);
    PlayerEnchantOptions {
        options: options
            .iter()
            .zip(ids)
            .map(|(option, id)| {
                let mut enchants: [Vec<EnchantEntry>; 3] = Default::default();
                for e in &option.enchants {
                    enchants[activation_list(e.kind)].push(EnchantEntry {
                        id: e.kind.id(),
                        level: e.level,
                    });
                }
                EnchantOption {
                    cost: option.required_level.clamp(0, 255) as u8,
                    slot,
                    enchants,
                    name: option.name.clone(),
                    recipe_net_id: *id,
                }
            })
            .collect(),
    }
}

/// Masque d'emplacement de l'objet (`Slot` de `ItemEnchants`) : valeurs de PMMP `ItemFlags`, celles du client
/// (la pioche, 0x400, relevée sur BDS).
// shortcut: arbalète, bouclier, masse, lance, livre, pinceau, boussole et têtes envoyés avec 0 (absents de
// ItemFlags), à relever sur BDS si le client s'en sert
fn item_slot_flags(name: &str) -> i32 {
    use enchantments::Tag;
    let flags = |tag: &Tag| match tag {
        Tag::Helmet => 0x1,
        Tag::Chestplate => 0x2,
        Tag::Leggings => 0x4,
        Tag::Boots => 0x8,
        Tag::Sword => 0x10,
        Tag::Bow => 0x20,
        Tag::Hoe => 0x40,
        Tag::Shears => 0x80,
        Tag::FlintAndSteel => 0x100,
        Tag::Axe => 0x200,
        Tag::Pickaxe => 0x400,
        Tag::Shovel => 0x800,
        Tag::FishingRod => 0x1000,
        Tag::CarrotOnStick => 0x2000,
        Tag::Elytra => 0x4000,
        Tag::Trident => 0x8000,
        _ => 0,
    };
    enchantments::item_tags(name)
        .iter()
        .map(flags)
        .fold(0, |a, b| a | b)
}

/// Liste d'un enchantement dans `ItemEnchants` selon son type d'activation : armure (0), objet tenu (1), le
/// reste (2). Répartition du serveur vanilla documentée par gophertunnel (`protocol/enchant.go`), confirmée sur
/// BDS pour Efficacité et Solidité.
// shortcut: Agilité furtive, Densité, Brèche, Charge du vent et Fente absents de la liste de gophertunnel,
// rangés d'après leur famille (armure, arme tenue), à relever sur BDS avec une masse, une lance, des jambières
fn activation_list(kind: EnchantmentKind) -> usize {
    use EnchantmentKind as E;
    match kind {
        E::Protection
        | E::FireProtection
        | E::FeatherFalling
        | E::BlastProtection
        | E::ProjectileProtection
        | E::Thorns
        | E::Respiration
        | E::DepthStrider
        | E::AquaAffinity
        | E::FrostWalker
        | E::SoulSpeed
        | E::SwiftSneak => 0,
        E::Sharpness
        | E::Smite
        | E::BaneOfArthropods
        | E::FireAspect
        | E::Looting
        | E::SilkTouch
        | E::Unbreaking
        | E::Fortune
        | E::Flame
        | E::LuckOfTheSea
        | E::Impaling
        | E::Density
        | E::Breach
        | E::WindBurst
        | E::Lunge => 1,
        _ => 2,
    }
}

/// Le joueur choisit une option (`CraftRecipe` dont l'identifiant est celui de l'option) : PMMP
/// `EnchantingTransaction`. Cases : 0 objet, 1 lapis.
pub fn craft(
    slots: &[ItemStack],
    offer: &Offer,
    recipe_id: u32,
    ctx: &mut CraftContext,
) -> Result<Craft, String> {
    let index = offer
        .ids
        .iter()
        .position(|id| *id == recipe_id)
        .ok_or("unknown enchanting option")?;
    let option = &offer.options[index];
    let input = slots
        .get(SLOT_INPUT)
        .filter(|i| !i.is_air())
        .ok_or("nothing to enchant")?;
    if input.count != 1 {
        return Err("enchanting tables only accept one item at a time".into());
    }
    let cost = index as u16 + 1;
    let mut consume = vec![(SLOT_INPUT, 1)];
    if !ctx.creative {
        let lapis = slots
            .get(SLOT_LAPIS)
            .filter(|l| short_name(l) == "lapis_lazuli");
        if lapis.is_none_or(|l| l.count < cost) {
            return Err(format!("expected {cost} lapis lazuli"));
        }
        if ctx.xp_level < option.required_level {
            return Err(format!(
                "XP level {} is less than the required level {}",
                ctx.xp_level, option.required_level
            ));
        }
        consume.push((SLOT_LAPIS, cost));
        // Le niveau requis peut être inférieur au coût : PMMP retire alors ce qu'il peut.
        ctx.effects.xp_levels_spent = i32::from(cost).min(ctx.xp_level);
    }
    ctx.effects.regenerate_seed = true;
    Ok(Craft {
        output: enchant_item(input, &option.enchants),
        consume,
    })
}

/// Enchante un objet avec `levels` niveaux (fonction de butin `enchant_with_levels`, trésors de pêche) : même
/// tirage que la table (`createOption`), sans plafond de bibliothèques. Un livre devient un livre enchanté.
pub fn enchant_with_levels(
    item: &ItemStack,
    levels: i32,
    treasure: bool,
    rng: &mut impl Rng,
) -> ItemStack {
    let name = super::item_name(item).unwrap_or("");
    if enchantments::item_tags(name).is_empty() {
        return item.clone();
    }
    let enchantability = super::data::enchantability(name) as i32;
    if enchantability == 0 {
        return item.clone();
    }
    let mut power =
        levels + rng.gen_range(0..=enchantability / 4) + rng.gen_range(0..=enchantability / 4) + 1;
    let bonus = 1.0 + (rng.gen::<f64>() + rng.gen::<f64>() - 1.0) * 0.15;
    power = ((f64::from(power) * bonus).round() as i32).max(1);
    let mut available = available_enchantments(power, name, treasure);
    let mut chosen = Vec::new();
    if let Some(mut last) = weighted_pick(&available, |total| rng.gen_range(1..=total)) {
        chosen.push(last);
        while rng.gen_range(0..50) <= power {
            available.retain(|e| e.kind != last.kind && e.kind.compatible_with(last.kind));
            let Some(next) = weighted_pick(&available, |total| rng.gen_range(1..=total)) else {
                break;
            };
            chosen.push(next);
            last = next;
            power /= 2;
        }
    }
    enchant_item(item, &chosen)
}

/// Fonction de butin `enchant_randomly` : un enchantement applicable à l'objet (tous pour un livre), niveau au
/// hasard. `treasure` autorise les enchantements hors table.
pub fn enchant_randomly(item: &ItemStack, treasure: bool, rng: &mut impl Rng) -> ItemStack {
    let name = super::item_name(item).unwrap_or("");
    let candidates: Vec<EnchantmentKind> = enchantments::ALL
        .into_iter()
        .filter(|k| k.applies_to(name))
        .filter(|k| treasure || !k.info().primary.is_empty())
        .collect();
    if candidates.is_empty() {
        return item.clone();
    }
    let kind = candidates[rng.gen_range(0..candidates.len())];
    let level = rng.gen_range(1..=kind.max_level());
    enchant_item(item, &[EnchantmentInstance { kind, level }])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cas produits par `scripts/pmmp/export_enchanting_options.php` (PMMP 5, vraies méthodes de
    /// `EnchantingHelper`).
    const PMMP: &str = include_str!("enchanting_pmmp.txt");

    #[test]
    fn matches_pmmp_options() {
        let mut cases = 0;
        for line in PMMP.lines().filter(|l| !l.is_empty()) {
            let mut parts = line.split('|');
            let name = parts.next().unwrap();
            let shelves: i32 = parts.next().unwrap().parse().unwrap();
            let seed: i32 = parts.next().unwrap().parse().unwrap();
            let expected = parts.next().unwrap();
            let item = stack(name, 1).unwrap();
            let options = generate_with_bookshelves(&item, seed, shelves);
            let got: Vec<String> = options
                .iter()
                .map(|o| {
                    let ench: Vec<String> = o
                        .enchants
                        .iter()
                        .map(|e| format!("{}.{}", e.kind.id(), e.level))
                        .collect();
                    format!("{}:{}:{}", o.required_level, o.name, ench.join(","))
                })
                .collect();
            assert_eq!(got.join(";"), expected, "{name} {shelves} {seed}");
            cases += 1;
        }
        assert_eq!(cases, 196);
    }

    #[test]
    fn no_options_for_blocks_or_enchanted_items() {
        let dirt = stack("minecraft:dirt", 1).unwrap();
        assert!(generate_with_bookshelves(&dirt, 1, 15).is_empty());
        let mut sword = stack("minecraft:iron_sword", 1).unwrap();
        enchantments::add_enchantment(
            &mut sword,
            EnchantmentInstance::new(EnchantmentKind::Sharpness, 1),
        );
        assert!(generate_with_bookshelves(&sword, 1, 15).is_empty());
    }

    #[test]
    fn craft_spends_lapis_and_levels() {
        let pick = stack("minecraft:diamond_pickaxe", 1).unwrap();
        let options = generate_with_bookshelves(&pick, 42, 15);
        let offer = Offer {
            ids: vec![100, 101, 102],
            options,
            input: None,
        };
        let lapis = stack("minecraft:lapis_lazuli", 5).unwrap();
        let slots = [pick.clone(), lapis];
        let mut ctx = CraftContext {
            xp_level: 40,
            ..Default::default()
        };
        let craft = craft(&slots, &offer, 102, &mut ctx).unwrap();
        assert_eq!(craft.consume, vec![(0, 1), (1, 3)]);
        assert_eq!(ctx.effects.xp_levels_spent, 3);
        assert!(ctx.effects.regenerate_seed);
        assert_eq!(
            enchantments::enchantments_of(&craft.output),
            offer.options[2].enchants
        );

        // Pas assez de niveaux pour l'option du bas (30 niveaux requis avec 15 bibliothèques).
        let mut poor = CraftContext {
            xp_level: 1,
            ..Default::default()
        };
        assert!(craft_fails(&slots, &offer, 102, &mut poor));
    }

    fn craft_fails(slots: &[ItemStack], offer: &Offer, id: u32, ctx: &mut CraftContext) -> bool {
        craft(slots, offer, id, ctx).is_err()
    }

    #[test]
    fn book_becomes_enchanted_book() {
        let book = stack("minecraft:book", 1).unwrap();
        let mut rng = rand::thread_rng();
        let out = enchant_with_levels(&book, 30, false, &mut rng);
        assert_eq!(short_name(&out), "enchanted_book");
        assert!(enchantments::has_enchantments(&out));
    }
}
