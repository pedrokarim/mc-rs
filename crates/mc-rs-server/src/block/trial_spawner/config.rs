//! Configurations du générateur d'épreuve (`normal_config`, `ominous_config` de la tuile).
//!
//! Une tuile porte soit le nom d'une configuration de BDS (`minecraft:trial_chamber/melee/zombie/normal`, posée par
//! les chambres d'épreuve), soit la configuration entière (écrite par un œuf d'apparition). Les valeurs des
//! configurations nommées sont lues dans `bedrock_server.exe` 1.26.52.3 (Ghidra, `FUN_1419d7000` pour la table,
//! `FUN_141191210` pour les valeurs par défaut, `FUN_141a1ab30` pour les tables de butin sinistres) ; elles sont
//! celles de Java (`data/minecraft/trial_spawner/*.json`).

use mc_rs_nbt::{NbtCompound, NbtTag};

/// Table de butin éjectée en récompense, avec son poids.
pub const KEY: &str = "loot_tables/spawners/trial_chamber/key.json";
pub const CONSUMABLES: &str = "loot_tables/spawners/trial_chamber/consumables.json";
pub const OMINOUS_KEY: &str = "loot_tables/spawners/ominous/trial_chamber/key.json";
pub const OMINOUS_CONSUMABLES: &str = "loot_tables/spawners/ominous/trial_chamber/consumables.json";
pub const ITEMS_WHEN_OMINOUS: &str =
    "loot_tables/spawners/trial_chamber/items_to_drop_when_ominous.json";

/// Mob qu'un générateur peut faire apparaître.
#[derive(Debug, Clone, PartialEq)]
pub struct Potential {
    pub entity: String,
    pub weight: i32,
    /// Zombie bébé (`small_melee/baby_zombie`).
    pub baby: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub total_mobs: f32,
    pub simultaneous_mobs: f32,
    pub total_mobs_added_per_player: f32,
    pub simultaneous_mobs_added_per_player: f32,
    pub ticks_between_spawn: i32,
    pub spawn_range: i32,
    pub target_cooldown_length: i32,
    pub spawn_potentials: Vec<Potential>,
    pub loot_tables_to_eject: Vec<(String, i32)>,
    pub items_to_drop_when_ominous: String,
}

impl Config {
    /// Valeurs par défaut de BDS (`FUN_141191210`), celles qu'un œuf écrit dans la tuile.
    pub fn base(spawn_potentials: Vec<Potential>) -> Self {
        Config {
            total_mobs: 6.0,
            simultaneous_mobs: 2.0,
            total_mobs_added_per_player: 2.0,
            simultaneous_mobs_added_per_player: 1.0,
            ticks_between_spawn: 20,
            spawn_range: 4,
            target_cooldown_length: 36_000,
            spawn_potentials,
            loot_tables_to_eject: vec![(KEY.into(), 1), (CONSUMABLES.into(), 1)],
            items_to_drop_when_ominous: ITEMS_WHEN_OMINOUS.into(),
        }
    }

    /// Nombre total de mobs pour `additional` joueurs en plus du premier (Java `calculateTargetTotalMobs`).
    pub fn target_total(&self, additional: usize) -> u32 {
        (self.total_mobs + self.total_mobs_added_per_player * additional as f32).floor() as u32
    }

    /// Mobs en même temps (Java `calculateTargetSimultaneousMobs`).
    pub fn target_simultaneous(&self, additional: usize) -> usize {
        (self.simultaneous_mobs + self.simultaneous_mobs_added_per_player * additional as f32)
            .floor() as usize
    }

    /// Configuration de la tuile : nom de BDS ou compound entier.
    pub fn from_tag(tag: &NbtTag) -> Option<Self> {
        match tag {
            NbtTag::String(name) => named(name),
            NbtTag::Compound(c) => Some(from_compound(c)),
            _ => None,
        }
    }

    /// Compound écrit dans la tuile par un œuf, aux types relevés sur BDS 1.26.70.3.
    pub fn to_compound(&self) -> NbtCompound {
        let mut c = NbtCompound::new();
        c.insert(
            "items_to_drop_when_ominous".into(),
            NbtTag::String(self.items_to_drop_when_ominous.clone()),
        );
        c.insert(
            "loot_tables_to_eject".into(),
            NbtTag::List(
                self.loot_tables_to_eject
                    .iter()
                    .map(|(table, weight)| {
                        let mut e = NbtCompound::new();
                        e.insert("data".into(), NbtTag::String(table.clone()));
                        e.insert("weight".into(), NbtTag::Int(*weight));
                        NbtTag::Compound(e)
                    })
                    .collect(),
            ),
        );
        c.insert(
            "simultaneous_mobs".into(),
            NbtTag::Float(self.simultaneous_mobs),
        );
        c.insert(
            "simultaneous_mobs_added_per_player".into(),
            NbtTag::Float(self.simultaneous_mobs_added_per_player),
        );
        c.insert(
            "spawn_potentials".into(),
            NbtTag::List(
                self.spawn_potentials
                    .iter()
                    .map(|p| {
                        let mut entity = NbtCompound::new();
                        entity.insert("id".into(), NbtTag::String(p.entity.clone()));
                        let mut data = NbtCompound::new();
                        data.insert("entity".into(), NbtTag::Compound(entity));
                        let mut e = NbtCompound::new();
                        e.insert("data".into(), NbtTag::Compound(data));
                        e.insert("weight".into(), NbtTag::Int(p.weight));
                        NbtTag::Compound(e)
                    })
                    .collect(),
            ),
        );
        c.insert("spawn_range".into(), NbtTag::Int(self.spawn_range));
        c.insert(
            "target_cooldown_length".into(),
            NbtTag::Int(self.target_cooldown_length),
        );
        c.insert(
            "ticks_between_spawn".into(),
            NbtTag::Int(self.ticks_between_spawn),
        );
        c.insert("total_mobs".into(), NbtTag::Float(self.total_mobs));
        c.insert(
            "total_mobs_added_per_player".into(),
            NbtTag::Float(self.total_mobs_added_per_player),
        );
        c
    }
}

fn from_compound(c: &NbtCompound) -> Config {
    let base = Config::base(Vec::new());
    let float = |k: &str, d: f32| match c.get(k) {
        Some(NbtTag::Float(v)) => *v,
        Some(NbtTag::Int(v)) => *v as f32,
        _ => d,
    };
    let int = |k: &str, d: i32| match c.get(k) {
        Some(NbtTag::Int(v)) => *v,
        _ => d,
    };
    let potentials = match c.get("spawn_potentials") {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|t| {
                let NbtTag::Compound(e) = t else { return None };
                let NbtTag::Compound(data) = e.get("data")? else {
                    return None;
                };
                let NbtTag::Compound(entity) = data.get("entity")? else {
                    return None;
                };
                let NbtTag::String(id) = entity.get("id")? else {
                    return None;
                };
                let weight = match e.get("weight") {
                    Some(NbtTag::Int(w)) => *w,
                    _ => 1,
                };
                Some(Potential {
                    entity: id.clone(),
                    weight,
                    baby: false,
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let tables = match c.get("loot_tables_to_eject") {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|t| {
                let NbtTag::Compound(e) = t else { return None };
                let NbtTag::String(table) = e.get("data")? else {
                    return None;
                };
                let weight = match e.get("weight") {
                    Some(NbtTag::Int(w)) => *w,
                    _ => 1,
                };
                Some((table.clone(), weight))
            })
            .collect(),
        _ => base.loot_tables_to_eject.clone(),
    };
    Config {
        total_mobs: float("total_mobs", base.total_mobs),
        simultaneous_mobs: float("simultaneous_mobs", base.simultaneous_mobs),
        total_mobs_added_per_player: float(
            "total_mobs_added_per_player",
            base.total_mobs_added_per_player,
        ),
        simultaneous_mobs_added_per_player: float(
            "simultaneous_mobs_added_per_player",
            base.simultaneous_mobs_added_per_player,
        ),
        ticks_between_spawn: int("ticks_between_spawn", base.ticks_between_spawn),
        spawn_range: int("spawn_range", base.spawn_range),
        target_cooldown_length: int("target_cooldown_length", base.target_cooldown_length),
        spawn_potentials: potentials,
        loot_tables_to_eject: tables,
        items_to_drop_when_ominous: match c.get("items_to_drop_when_ominous") {
            Some(NbtTag::String(s)) => s.clone(),
            _ => base.items_to_drop_when_ominous,
        },
    }
}

/// Valeurs d'une configuration nommée : total, simultanés, total par joueur en plus, simultanés par joueur en plus,
/// ticks entre deux apparitions.
type Counts = (f32, f32, f32, f32, i32);

/// Configuration nommée de BDS (`FUN_1419d7000`). Les ajouts sinistres (`FUN_141a1ab30`) changent les tables
/// éjectées ; l'équipement des mobs sinistres viendra avec le mode sinistre.
fn named(name: &str) -> Option<Config> {
    let path = name.strip_prefix("minecraft:trial_chamber/")?;
    let (group, mode) = path.rsplit_once('/')?;
    let ominous = match mode {
        "normal" => false,
        "ominous" => true,
        _ => return None,
    };
    let (entities, counts): (&[(&str, i32)], Counts) = match (group, ominous) {
        ("breeze", false) => (&[("minecraft:breeze", 1)], (2.0, 1.0, 1.0, 0.5, 20)),
        ("breeze", true) => (&[("minecraft:breeze", 1)], (4.0, 2.0, 1.0, 0.5, 20)),
        ("melee/husk", _) => (&[("minecraft:husk", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("melee/zombie", _) => (&[("minecraft:zombie", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("melee/spider", false) => (&[("minecraft:spider", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("melee/spider", true) => (&[("minecraft:spider", 1)], (12.0, 4.0, 2.0, 0.5, 20)),
        ("ranged/poison_skeleton", _) => (&[("minecraft:bogged", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("ranged/skeleton", _) => (&[("minecraft:skeleton", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("ranged/stray", _) => (&[("minecraft:stray", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("slow_ranged/poison_skeleton", _) => {
            (&[("minecraft:bogged", 1)], (6.0, 4.0, 2.0, 2.0, 160))
        }
        ("slow_ranged/skeleton", _) => (&[("minecraft:skeleton", 1)], (6.0, 4.0, 2.0, 2.0, 160)),
        ("slow_ranged/stray", _) => (&[("minecraft:stray", 1)], (6.0, 4.0, 2.0, 2.0, 160)),
        ("small_melee/baby_zombie", _) => (&[("minecraft:zombie", 1)], (6.0, 2.0, 2.0, 0.5, 20)),
        ("small_melee/cave_spider", false) => {
            (&[("minecraft:cave_spider", 1)], (6.0, 3.0, 2.0, 0.5, 20))
        }
        ("small_melee/cave_spider", true) => {
            (&[("minecraft:cave_spider", 1)], (12.0, 4.0, 2.0, 0.5, 20))
        }
        ("small_melee/silverfish", false) => {
            (&[("minecraft:silverfish", 1)], (6.0, 3.0, 2.0, 0.5, 20))
        }
        ("small_melee/silverfish", true) => {
            (&[("minecraft:silverfish", 1)], (12.0, 4.0, 2.0, 0.5, 20))
        }
        // shortcut: slime d'une seule taille, BDS a deux entrées (tailles et poids non lus, Java : taille 1 poids 3,
        // taille 2 poids 1), à relever dans FUN_141a1a100 avec le mode sinistre.
        ("small_melee/slime", false) => (&[("minecraft:slime", 1)], (6.0, 3.0, 2.0, 0.5, 20)),
        ("small_melee/slime", true) => (&[("minecraft:slime", 1)], (12.0, 4.0, 2.0, 0.5, 20)),
        _ => return None,
    };
    let baby = group == "small_melee/baby_zombie";
    let (total, simultaneous, total_per, simultaneous_per, ticks) = counts;
    let mut config = Config::base(
        entities
            .iter()
            .map(|(entity, weight)| Potential {
                entity: entity.to_string(),
                weight: *weight,
                baby,
            })
            .collect(),
    );
    config.total_mobs = total;
    config.simultaneous_mobs = simultaneous;
    config.total_mobs_added_per_player = total_per;
    config.simultaneous_mobs_added_per_player = simultaneous_per;
    config.ticks_between_spawn = ticks;
    if ominous {
        config.loot_tables_to_eject =
            vec![(OMINOUS_KEY.into(), 3), (OMINOUS_CONSUMABLES.into(), 7)];
    }
    Some(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_configs_follow_bds() {
        let zombie = named("minecraft:trial_chamber/melee/zombie/normal").unwrap();
        assert_eq!(zombie.target_simultaneous(0), 3);
        assert_eq!(zombie.target_total(1), 8);
        let breeze = named("minecraft:trial_chamber/breeze/ominous").unwrap();
        assert_eq!(breeze.target_total(0), 4);
        assert_eq!(breeze.loot_tables_to_eject[0], (OMINOUS_KEY.into(), 3));
        let slow = named("minecraft:trial_chamber/slow_ranged/stray/normal").unwrap();
        assert_eq!(slow.ticks_between_spawn, 160);
        assert!(
            named("minecraft:trial_chamber/small_melee/baby_zombie/normal")
                .unwrap()
                .spawn_potentials[0]
                .baby
        );
        assert!(named("minecraft:trial_chamber/unknown/normal").is_none());
    }

    #[test]
    fn egg_config_round_trips() {
        let egg = Config::base(vec![Potential {
            entity: "minecraft:zombie".into(),
            weight: 1,
            baby: false,
        }]);
        let back = from_compound(&egg.to_compound());
        assert_eq!(back, egg);
        assert_eq!(egg.target_total(0), 6);
        assert_eq!(egg.target_simultaneous(0), 2);
    }
}
