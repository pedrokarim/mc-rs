//! Équipement des mobs : tiré à l'apparition (`minecraft:equipment` des définitions vanilla, table de
//! `loot_tables/entities/`), montré aux joueurs par MobEquipment et MobArmourEquipment.
//!
//! Relevé sur BDS 1.26.66.1 (`mobs_summon.json` et 300 invocations de chaque mob armé) :
//! - à l'apparition, un MobEquipment par main non vide (emplacement 0, fenêtre 0), puis un
//!   MobArmourEquipment si une pièce d'armure est portée ; rien pour un mob sans équipement ;
//! - à la mort, un MobEquipment pour la main (emplacement 0, fenêtre 0) et un pour l'autre main
//!   (emplacement 1, fenêtre 119), puis MobArmourEquipment, avec ce que le mob porte encore une fois
//!   ses objets lâchés, même pour un mob sans équipement.

use mc_rs_proto::packets::combat::mob_armor_equipment_with_body;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemStack, ItemStackWrapper, MobEquipment};
use rand::Rng;
use serde_json::Value;

/// Fenêtre de l'autre main (gophertunnel `WindowIDOffHand`).
const OFFHAND_WINDOW: u8 = 119;

/// Ce que porte un mob.
#[derive(Clone, Debug, Default)]
pub struct Equipment {
    pub mainhand: Option<ItemStack>,
    pub offhand: Option<ItemStack>,
    /// Tête, torse, jambes, pieds.
    pub armor: [Option<ItemStack>; 4],
    /// Corps : armure de cheval, tapis de lama.
    pub body: Option<ItemStack>,
}

fn wrapper(item: &Option<ItemStack>) -> ItemStackWrapper {
    match item {
        Some(stack) => ItemStackWrapper::new(stack.clone(), 0),
        None => ItemStackWrapper::air(),
    }
}

/// MobEquipment : case d'inventaire `slot`, case de barre `hotbar`, fenêtre `window` (les trois derniers
/// octets du paquet).
fn hand_packet(
    runtime_id: u64,
    item: &Option<ItemStack>,
    slot: u8,
    hotbar: u8,
    window: u8,
) -> Vec<u8> {
    let mut bytes = MobEquipment::encode_item(runtime_id, &wrapper(item), slot);
    let len = bytes.len();
    bytes[len - 2] = hotbar;
    bytes[len - 1] = window;
    bytes
}

impl Equipment {
    /// Points d'armure et robustesse des pièces portées (`armor.rs`).
    pub fn armor_defense(&self) -> (u32, u32) {
        self.armor
            .iter()
            .flatten()
            .filter_map(|stack| crate::armor::armor_info(stack.id))
            .fold((0, 0), |(points, toughness), info| {
                (points + info.defense_points, toughness + info.toughness)
            })
    }

    pub fn has_armor(&self) -> bool {
        self.armor.iter().any(Option::is_some) || self.body.is_some()
    }

    /// MobArmourEquipment : les quatre pièces et le corps.
    pub fn armor_packet(&self, runtime_id: u64) -> Vec<u8> {
        let pieces = [0, 1, 2, 3].map(|i| wrapper(&self.armor[i]));
        mob_armor_equipment_with_body(runtime_id, &pieces, &wrapper(&self.body))
    }

    /// MobEquipment de la main (emplacement 0, fenêtre 0).
    pub fn mainhand_packet(&self, runtime_id: u64) -> Vec<u8> {
        hand_packet(runtime_id, &self.mainhand, 0, 0, 0)
    }

    /// Paquet qui montre une case changée par `/replaceitem entity`, relevé sur BDS 1.26.66.1 (harnais
    /// `equipement-des-mobs`) : MobEquipment pour une main (case 1, barre 0 et fenêtre 0 pour l'autre
    /// main), MobArmourEquipment complet pour l'armure et le corps, même vidés.
    pub fn slot_packets(&self, runtime_id: u64, slot_type: &str) -> Vec<(u32, Vec<u8>)> {
        match slot_type {
            "slot.weapon.mainhand" => vec![(
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.mainhand, 0, 0, 0),
            )],
            "slot.weapon.offhand" => vec![(
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.offhand, 1, 0, 0),
            )],
            _ => vec![(
                packet_id::MOB_ARMOR_EQUIPMENT,
                self.armor_packet(runtime_id),
            )],
        }
    }

    /// Paquets qui montrent l'équipement à un joueur qui découvre le mob, après son AddActor.
    pub fn show_packets(&self, runtime_id: u64) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        if self.mainhand.is_some() {
            out.push((
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.mainhand, 0, 0, 0),
            ));
        }
        if self.offhand.is_some() {
            out.push((
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.offhand, 1, 1, OFFHAND_WINDOW),
            ));
        }
        if self.has_armor() {
            out.push((
                packet_id::MOB_ARMOR_EQUIPMENT,
                self.armor_packet(runtime_id),
            ));
        }
        out
    }

    /// Tout l'équipement : les deux mains (la seconde même vide) et l'armure. BDS les envoie à la
    /// mort d'un mob, une fois lâchés les objets de [`Equipment::drop_on_death`] (l'arc d'un squelette
    /// tué par `/kill` reste, l'objet du renard part), et à chaque pièce posée sur un porte-armure.
    pub fn all_packets(&self, runtime_id: u64) -> Vec<(u32, Vec<u8>)> {
        vec![
            (
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.mainhand, 0, 0, 0),
            ),
            (
                packet_id::MOB_EQUIPMENT,
                hand_packet(runtime_id, &self.offhand, 1, 1, OFFHAND_WINDOW),
            ),
            (
                packet_id::MOB_ARMOR_EQUIPMENT,
                self.armor_packet(runtime_id),
            ),
        ]
    }

    /// Objets lâchés à la mort d'un mob `identifier` : ceux des emplacements que sa définition
    /// déclare dans `slot_drop_chance` (main du renard, autre main du noyé), retirés de l'équipement.
    // shortcut: sans `slot_drop_chance`, rien n'est lâché ; BDS lâche parfois une pièce d'armure (casque
    // d'un zombie tué à l'épée dans survie-combat), chance à relever avant de l'ajouter.
    pub fn drop_on_death<R: Rng>(&mut self, identifier: &str, rng: &mut R) -> Vec<ItemStack> {
        let Some(def) = crate::mob_definitions::get(identifier) else {
            return Vec::new();
        };
        let mut dropped = Vec::new();
        for (slot, chance) in &def.equipment_drops {
            let Some(item) = self.slot_mut(slot) else {
                continue;
            };
            if item.is_some() && rng.gen::<f32>() < *chance {
                dropped.extend(item.take());
            }
        }
        dropped
    }

    /// Case d'un emplacement nommé comme dans les définitions et `/replaceitem entity`
    /// (`slot.weapon.mainhand`, `slot.armor.head`…).
    pub fn slot_mut(&mut self, slot_type: &str) -> Option<&mut Option<ItemStack>> {
        Some(match slot_type {
            "slot.weapon.mainhand" => &mut self.mainhand,
            "slot.weapon.offhand" => &mut self.offhand,
            "slot.armor.head" => &mut self.armor[0],
            "slot.armor.chest" => &mut self.armor[1],
            "slot.armor.legs" => &mut self.armor[2],
            "slot.armor.feet" => &mut self.armor[3],
            "slot.armor.body" => &mut self.body,
            _ => return None,
        })
    }

    /// Range un objet tiré : l'armure à sa place (une bannière sur la tête, comme le capitaine
    /// pillard), la coquille de nautile, le bouclier et le totem dans l'autre main, le reste dans la
    /// main.
    fn put(&mut self, name: &str, stack: ItemStack) {
        let item = name.trim_start_matches("minecraft:");
        let armor_slot = if item.ends_with("_helmet") || item == "banner" {
            Some(0)
        } else if item.ends_with("_chestplate") {
            Some(1)
        } else if item.ends_with("_leggings") {
            Some(2)
        } else if item.ends_with("_boots") {
            Some(3)
        } else {
            None
        };
        if let Some(i) = armor_slot {
            self.armor[i] = Some(stack);
        } else if matches!(item, "nautilus_shell" | "shield" | "totem_of_undying")
            || self.mainhand.is_some()
        {
            self.offhand = Some(stack);
        } else {
            self.mainhand = Some(stack);
        }
    }
}

/// Facteur des conditions `random_regional_difficulty_chance` (chance = `max_chance` × facteur).
/// Relevé sur BDS 1.26.66.1 en Normal dans un monde neuf : 13 objets en main sur 284 zombies
/// (table à 5 %), 130 armures sur 1 166 zombies, squelettes, vagabonds et zombies momifiés (table
/// à 15 %), soit un facteur proche de 0,75.
// shortcut: seule la difficulté Normale est relevée, et ni le temps passé dans le chunk ni la phase de
// la lune n'entrent dans le facteur ; à mesurer en Facile, en Difficile et dans un chunk habité.
fn regional_factor(difficulty: i32) -> f32 {
    match difficulty {
        0 => 0.0,
        1 => 0.375,
        2 => 0.75,
        _ => 1.0,
    }
}

fn difficulty_key(difficulty: i32) -> &'static str {
    match difficulty {
        0 => "peaceful",
        1 => "easy",
        2 => "normal",
        _ => "hard",
    }
}

fn condition_passes<R: Rng>(c: &Value, difficulty: i32, rng: &mut R) -> bool {
    let chance = match c.get("condition").and_then(Value::as_str) {
        Some("random_chance") => c.get("chance").and_then(Value::as_f64).unwrap_or(0.0),
        Some("random_difficulty_chance") => c
            .get(difficulty_key(difficulty))
            .or_else(|| c.get("default_chance"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        Some("random_regional_difficulty_chance") => {
            c.get("max_chance").and_then(Value::as_f64).unwrap_or(0.0)
                * f64::from(regional_factor(difficulty))
        }
        // Les autres conditions (tueur, bébé…) ne concernent pas l'apparition.
        _ => return false,
    };
    rng.gen::<f64>() < chance
}

fn int_or_range<R: Rng>(v: Option<&Value>, rng: &mut R, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
        Some(Value::Object(o)) => {
            let min = o.get("min").and_then(Value::as_i64).unwrap_or(default);
            let max = o.get("max").and_then(Value::as_i64).unwrap_or(min);
            if max > min {
                rng.gen_range(min..=max)
            } else {
                min
            }
        }
        _ => default,
    }
}

/// Une pool : conditions, puis `tiers` (indice tiré dans `initial_range`, plus un par
/// `bonus_rolls` réussi avec la chance `bonus_chance`) ou `rolls` tirages au poids.
fn roll_pool<R: Rng>(pool: &Value, difficulty: i32, rng: &mut R, out: &mut Vec<String>) {
    let conditions = pool.get("conditions").and_then(Value::as_array);
    if conditions.is_some_and(|cs| !cs.iter().all(|c| condition_passes(c, difficulty, rng))) {
        return;
    }
    let entries = pool
        .get("entries")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    if entries.is_empty() {
        return;
    }
    if let Some(tiers) = pool.get("tiers") {
        let range = tiers
            .get("initial_range")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1);
        let mut tier = rng.gen_range(0..range) as usize;
        let bonus_rolls = tiers
            .get("bonus_rolls")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let bonus_chance = tiers
            .get("bonus_chance")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        for _ in 0..bonus_rolls {
            if rng.gen::<f64>() < bonus_chance {
                tier += 1;
            }
        }
        roll_entry(&entries[tier.min(entries.len() - 1)], difficulty, rng, out);
        return;
    }
    let rolls = int_or_range(pool.get("rolls"), rng, 1);
    let weight = |e: &Value| e.get("weight").and_then(Value::as_u64).unwrap_or(1);
    let total: u64 = entries.iter().map(weight).sum();
    for _ in 0..rolls.max(0) {
        if total == 0 {
            break;
        }
        let mut roll = rng.gen_range(0..total);
        for entry in entries {
            if roll < weight(entry) {
                roll_entry(entry, difficulty, rng, out);
                break;
            }
            roll -= weight(entry);
        }
    }
}

/// Une entrée : un objet (et les pools imbriquées qu'il porte : la suite d'une armure), ou une autre
/// table.
// shortcut: `enchant_random_gear` n'est pas appliqué, l'équipement apparaît sans enchantement ; à
// brancher sur le tirage d'enchantements quand il lira la difficulté régionale.
fn roll_entry<R: Rng>(entry: &Value, difficulty: i32, rng: &mut R, out: &mut Vec<String>) {
    let name = entry.get("name").and_then(Value::as_str);
    match entry.get("type").and_then(Value::as_str) {
        Some("item") => {
            if let Some(name) = name {
                out.push(name.to_string());
            }
            for pool in entry
                .get("pools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                roll_pool(pool, difficulty, rng, out);
            }
        }
        Some("loot_table") => {
            if let Some(path) = name {
                roll_table(&table_key(path), difficulty, rng, out);
            }
        }
        _ => {}
    }
}

/// `loot_tables/entities/armor_set_iron.json` → `minecraft:armor_set_iron`.
fn table_key(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    format!("minecraft:{}", file.trim_end_matches(".json"))
}

fn roll_table<R: Rng>(key: &str, difficulty: i32, rng: &mut R, out: &mut Vec<String>) {
    let Some(table) = crate::loot_table::entity_table_json(key) else {
        return;
    };
    for pool in table
        .get("pools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        roll_pool(pool, difficulty, rng, out);
    }
}

/// Équipement d'un mob `identifier` qui apparaît, à la difficulté `difficulty` (0 à 3).
pub fn roll<R: Rng>(identifier: &str, difficulty: i32, rng: &mut R) -> Equipment {
    let Some(table) = crate::mob_definitions::get(identifier).and_then(|d| d.equipment.as_deref())
    else {
        return Equipment::default();
    };
    roll_equipment_table(table, difficulty, rng)
}

/// Tire l'équipement d'un groupe de composants qui fournit sa propre table.
pub fn roll_equipment_table<R: Rng>(table: &str, difficulty: i32, rng: &mut R) -> Equipment {
    let mut equipment = Equipment::default();
    let mut names = Vec::new();
    roll_table(table, difficulty, rng, &mut names);
    for name in names {
        if let Some(id) = crate::item_registry::network_id(&name) {
            equipment.put(&name, ItemStack::new(id, 1, 0));
        }
    }
    equipment
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeleton_always_has_a_bow() {
        let mut rng = rand::thread_rng();
        let bow = crate::item_registry::network_id("minecraft:bow").expect("arc");
        for _ in 0..50 {
            let e = roll("minecraft:skeleton", 2, &mut rng);
            assert_eq!(e.mainhand.as_ref().map(|s| s.id), Some(bow));
        }
        assert!(roll("minecraft:cow", 2, &mut rng).mainhand.is_none());
    }

    #[test]
    fn zombie_rates_match_bds_on_normal() {
        // BDS, Normal : 13 objets en main sur 284 zombies, 30 armures sur 284.
        let mut rng = rand::thread_rng();
        let (mut held, mut armored) = (0, 0);
        let n = 20_000;
        for _ in 0..n {
            let e = roll("minecraft:zombie", 2, &mut rng);
            held += usize::from(e.mainhand.is_some());
            armored += usize::from(e.has_armor());
        }
        let held = held as f64 / n as f64;
        let armored = armored as f64 / n as f64;
        assert!((0.03..0.05).contains(&held), "main {held}");
        assert!((0.09..0.13).contains(&armored), "armure {armored}");
        // Rien en paisible.
        assert!(!roll("minecraft:zombie", 0, &mut rng).has_armor());
    }

    #[test]
    fn armor_cascade_fills_from_the_head() {
        let mut rng = rand::thread_rng();
        for _ in 0..5_000 {
            let e = roll("minecraft:stray", 3, &mut rng);
            // Une pièce n'est tirée que si celle du dessus l'est (pools imbriquées).
            for i in 1..4 {
                if e.armor[i].is_some() {
                    assert!(e.armor[i - 1].is_some());
                }
            }
        }
    }

    #[test]
    fn fox_drops_its_item_and_skeleton_keeps_its_bow() {
        let mut rng = rand::thread_rng();
        let mut skeleton = roll("minecraft:skeleton", 2, &mut rng);
        assert!(skeleton
            .drop_on_death("minecraft:skeleton", &mut rng)
            .is_empty());
        assert!(skeleton.mainhand.is_some());
        let mut fox = Equipment {
            mainhand: Some(ItemStack::new(1, 1, 0)),
            ..Default::default()
        };
        assert_eq!(fox.drop_on_death("minecraft:fox", &mut rng).len(), 1);
        assert!(fox.mainhand.is_none());
    }

    #[test]
    fn packets_like_bds() {
        let e = Equipment::default();
        assert!(e.show_packets(5).is_empty());
        let death = e.all_packets(5);
        assert_eq!(death.len(), 3);
        // Autre main : emplacement 1, fenêtre 119 (trois derniers octets).
        let off = &death[1].1;
        assert_eq!(&off[off.len() - 3..], &[1, 1, 119]);
    }
}
