//! Règles d'apparition vanilla, lues dans `data/spawn_rules.json` (regroupé depuis
//! `bedrock-samples/behavior_pack/spawn_rules/` par `scripts/dev/build_spawn_rules.py`).
//!
//! Chaque entité a une population (`population_control`) et une liste de conditions. Chaque condition
//! est un jeu de filtres indépendant, avec son poids, sa taille de groupe et sa limite de densité : le
//! zombie de surface et celui des grottes peuvent avoir des poids différents. Le spawner naturel
//! (`mob_spawner`) filtre les conditions, tire une règle au poids, puis vérifie son sol et sa distance
//! au joueur.

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use serde::Deserialize;
use serde_json::Value;

const SPAWN_RULES_JSON: &str = include_str!("../data/spawn_rules.json");

/// Population d'une entité (`population_control`), qui fixe son plafond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Population {
    Animal,
    WaterAnimal,
    Monster,
    Ambient,
    Pillager,
    Cat,
}

impl Population {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "animal" => Self::Animal,
            "water_animal" => Self::WaterAnimal,
            "monster" => Self::Monster,
            "ambient" => Self::Ambient,
            "pillager" => Self::Pillager,
            "cat" => Self::Cat,
            _ => return None,
        })
    }
}

/// `minecraft:brightness_filter`.
#[derive(Debug, Clone, Copy)]
pub struct Brightness {
    pub min: u8,
    pub max: u8,
    /// La pluie et l'orage baissent-ils la lumière lue ? (La baisse due à l'heure s'applique toujours :
    /// sur BDS, en dix minutes de nuit, les animaux ne sont apparus que dans une zone de 9 × 17 blocs.)
    pub adjust_for_weather: bool,
}

/// `minecraft:delay_filter` : la condition n'est ouverte qu'une fois son minuteur écoulé (secondes), puis selon
/// `spawn_chance` (pourcentage). Les conditions de même `identifier` partagent le minuteur.
#[derive(Debug, Clone)]
pub struct DelayFilter {
    pub identifier: String,
    pub min: u32,
    pub max: u32,
    pub spawn_chance: u32,
}

/// `minecraft:player_in_village_filter` : la condition est fermée quand le joueur est dans un village.
#[derive(Debug, Clone, Copy)]
pub struct VillageFilter {
    pub distance: f32,
    pub border_tolerance: f32,
}

/// One `minecraft:herd`. A condition can carry a list of them (horse, tropical fish): one is drawn per group, all with
/// the same chance, so that a group has a single coat or species.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Herd {
    pub size: (u32, u32),
    pub event: Option<String>,
    /// Membres du début du groupe qui ne reçoivent pas `event` (`event_skip_count`).
    pub event_skip: u32,
    /// Événement d'apparition des premiers membres du groupe (`initial_event`, `initial_event_count`).
    pub initial_event: Option<(String, u32)>,
}

impl Herd {
    /// Group of one, for a condition without `minecraft:herd`.
    const SINGLE: Self = Self {
        size: (1, 1),
        event: None,
        event_skip: 0,
        initial_event: None,
    };

    fn parse(h: &Value) -> Self {
        let min = int(h, "min_size").unwrap_or(1).max(1) as u32;
        let max = int(h, "max_size").unwrap_or(0).max(min as i64) as u32;
        let event = |key: &str| h.get(key).and_then(Value::as_str).map(str::to_owned);
        Self {
            size: (min, max),
            event: event("event"),
            event_skip: int(h, "event_skip_count").unwrap_or(0).max(0) as u32,
            initial_event: event("initial_event").map(|name| {
                let count = int(h, "initial_event_count").unwrap_or(1).max(0) as u32;
                (name, count)
            }),
        }
    }

    /// Spawn events of the member number `index` of the group.
    pub fn events(&self, index: u32) -> impl Iterator<Item = &str> {
        let initial = self
            .initial_event
            .as_ref()
            .filter(|(_, count)| index < *count)
            .map(|(event, _)| event.as_str());
        let next = self.event.as_deref().filter(|_| index >= self.event_skip);
        initial.into_iter().chain(next)
    }
}

/// Une condition d'apparition.
#[derive(Debug, Clone)]
pub struct Condition {
    pub surface: bool,
    pub underground: bool,
    pub underwater: bool,
    pub lava: bool,
    pub brightness: Option<Brightness>,
    /// Difficultés admises (0 paisible à 3 difficile), bornes comprises.
    pub difficulty: Option<(i32, i32)>,
    pub weight: u32,
    /// Never empty.
    pub herds: Vec<Herd>,
    /// Event given to each member (`spawn_event`: the stray's `change_to_skeleton`).
    pub spawn_event: Option<String>,
    /// No spawn in a bubble column (`disallow_spawns_in_bubble`).
    pub no_bubbles: bool,
    /// Blocs sur lesquels l'entité peut apparaître (`spawns_on_block_filter`) ; tous si absent.
    pub on_blocks: Option<Vec<String>>,
    /// Blocs sur lesquels elle ne peut pas (`spawns_on_block_prevented_filter`).
    pub not_on_blocks: Vec<String>,
    pub density_surface: Option<u32>,
    pub density_underground: Option<u32>,
    pub height: Option<(i32, i32)>,
    /// Distance au joueur (`distance_filter`), à la place de la plage par défaut.
    pub distance: Option<(f32, f32)>,
    pub biome_filter: Option<Value>,
    /// `permute_type` : poids et variante. `None` garde l'entité du membre précédent du groupe.
    pub permute: Vec<(u32, Option<String>)>,
    /// Condition déclenchée par un événement (patrouille de pillards : `mob_event_filter`,
    /// `delay_filter`, `world_age_filter`, `player_in_village_filter`), tirée avant le cycle normal quand
    /// tous ces filtres l'ouvrent (`crate::raid::patrol`).
    pub event_driven: bool,
    /// Événement de mob (`/mobevent`) qui doit être actif.
    pub mob_event: Option<String>,
    /// Âge minimal du monde, en secondes.
    pub world_age_min: Option<u64>,
    pub delay: Option<DelayFilter>,
    pub village: Option<VillageFilter>,
}

/// Règle d'une entité.
#[derive(Debug)]
pub struct Rule {
    pub population: Population,
    pub conditions: Vec<Condition>,
}

#[derive(Deserialize, Clone)]
struct RawRule {
    population_control: String,
    conditions: Vec<serde_json::Map<String, Value>>,
}

fn difficulty_id(name: &str) -> i32 {
    match name {
        "peaceful" => 0,
        "easy" => 1,
        "normal" => 2,
        _ => 3,
    }
}

/// Blocks of a filter: a name, or a list of names or of `{"name": …}` objects (armadillo, wolf).
///
/// `minecraft:grass` is the former name of the grass block: zombie horses spawn on it in a flat world of BDS 1.26.66.1
/// (`zombie_horse.json`), and the rabbit's rules name it the same way.
fn block_list(v: &Value) -> Vec<String> {
    let entries = match v {
        Value::Array(list) => list.as_slice(),
        single => std::slice::from_ref(single),
    };
    entries
        .iter()
        .filter_map(|b| b.as_str().or_else(|| b.get("name")?.as_str()))
        .map(|name| match name {
            "minecraft:grass" => "minecraft:grass_block".to_owned(),
            other => other.to_owned(),
        })
        .collect()
}

fn int(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(Value::as_i64)
}

fn parse_condition(id: &str, c: &serde_json::Map<String, Value>) -> Condition {
    let get = |k: &str| c.get(&format!("minecraft:{k}"));
    let brightness = get("brightness_filter").map(|b| Brightness {
        min: int(b, "min").unwrap_or(0) as u8,
        max: int(b, "max").unwrap_or(15) as u8,
        adjust_for_weather: b
            .get("adjust_for_weather")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    });
    let difficulty = get("difficulty_filter").map(|d| {
        let name = |k: &str, default: &str| {
            difficulty_id(d.get(k).and_then(Value::as_str).unwrap_or(default))
        };
        (name("min", "peaceful"), name("max", "hard"))
    });
    let herds = match get("herd") {
        Some(Value::Array(list)) if !list.is_empty() => list.iter().map(Herd::parse).collect(),
        Some(herd @ Value::Object(_)) => vec![Herd::parse(herd)],
        _ => vec![Herd::SINGLE],
    };
    let density = get("density_limit");
    Condition {
        surface: get("spawns_on_surface").is_some(),
        underground: get("spawns_underground").is_some(),
        underwater: get("spawns_underwater").is_some(),
        lava: get("spawns_lava").is_some(),
        brightness,
        difficulty,
        weight: get("weight")
            .and_then(|w| int(w, "default"))
            .unwrap_or(0)
            .max(0) as u32,
        herds,
        spawn_event: get("spawn_event")
            .and_then(|e| e.get("event"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        no_bubbles: get("disallow_spawns_in_bubble").is_some(),
        on_blocks: get("spawns_on_block_filter").map(block_list),
        not_on_blocks: get("spawns_on_block_prevented_filter")
            .map(block_list)
            .unwrap_or_default(),
        density_surface: density.and_then(|d| int(d, "surface")).map(|v| v as u32),
        density_underground: density
            .and_then(|d| int(d, "underground"))
            .map(|v| v as u32),
        height: get("height_filter").map(|h| {
            (
                int(h, "min").unwrap_or(i32::MIN as i64) as i32,
                int(h, "max").unwrap_or(i32::MAX as i64) as i32,
            )
        }),
        distance: get("distance_filter").map(|d| {
            (
                int(d, "min").unwrap_or(0) as f32,
                int(d, "max").unwrap_or(i32::MAX as i64) as f32,
            )
        }),
        biome_filter: get("biome_filter").cloned(),
        permute: get("permute_type")
            .and_then(Value::as_array)
            .map(|p| {
                p.iter()
                    .map(|e| {
                        (
                            int(e, "weight").unwrap_or(0).max(0) as u32,
                            e.get("entity_type")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        mob_event: get("mob_event_filter")
            .and_then(|f| f.get("event"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        world_age_min: get("world_age_filter")
            .and_then(|f| int(f, "min"))
            .map(|v| v.max(0) as u64),
        delay: get("delay_filter").map(|f| DelayFilter {
            identifier: f
                .get("identifier")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_owned(),
            min: int(f, "min").unwrap_or(0).max(0) as u32,
            max: int(f, "max").unwrap_or(0).max(0) as u32,
            spawn_chance: int(f, "spawn_chance").unwrap_or(100).clamp(0, 100) as u32,
        }),
        village: get("player_in_village_filter").map(|f| VillageFilter {
            distance: int(f, "distance").unwrap_or(0) as f32,
            border_tolerance: int(f, "village_border_tolerance").unwrap_or(0) as f32,
        }),
        event_driven: [
            "mob_event_filter",
            "delay_filter",
            "world_age_filter",
            "player_in_village_filter",
        ]
        .iter()
        .any(|k| get(k).is_some()),
    }
}

/// Règles des packs de comportement du monde (`[world] behavior_packs`), lues au démarrage.
static PACK_RULES: OnceLock<Vec<(String, RawRule)>> = OnceLock::new();

/// Lit les règles d'apparition (`spawn_rules/*.json`) des packs de comportement `dirs`. À appeler avant le premier
/// tirage : elles remplacent ensuite les règles du jeu de même identifiant.
pub fn load_behavior_packs(dirs: &[String]) {
    let mut rules = Vec::new();
    for dir in dirs {
        let folder = std::path::Path::new(dir).join("spawn_rules");
        let Ok(entries) = std::fs::read_dir(&folder) else {
            tracing::warn!(
                "pack de comportement sans règles d'apparition lisibles : {}",
                folder.display()
            );
            continue;
        };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
        {
            match std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse_pack_rule(&text))
            {
                Ok((id, rule)) => {
                    tracing::info!("règle d'apparition {id} lue dans {}", path.display());
                    rules.push((id, rule));
                }
                Err(e) => tracing::warn!("règle d'apparition illisible ({}) : {e}", path.display()),
            }
        }
    }
    let _ = PACK_RULES.set(rules);
}

/// Fichier de règle d'un pack (`{"minecraft:spawn_rules": {"description": …, "conditions": […]}}`).
fn parse_pack_rule(text: &str) -> Result<(String, RawRule), String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let rules = value
        .get("minecraft:spawn_rules")
        .ok_or("pas de minecraft:spawn_rules")?;
    let description = rules.get("description").ok_or("pas de description")?;
    let id = description
        .get("identifier")
        .and_then(Value::as_str)
        .ok_or("pas d'identifiant")?;
    let population_control = description
        .get("population_control")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let conditions = rules
        .get("conditions")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(|c| c.as_object().cloned()).collect())
        .unwrap_or_default();
    Ok((
        id.to_owned(),
        RawRule {
            population_control,
            conditions,
        },
    ))
}

static SPAWN_RULES: LazyLock<Vec<(String, Rule)>> = LazyLock::new(|| {
    let mut raw: HashMap<String, RawRule> =
        serde_json::from_str(SPAWN_RULES_JSON).expect("spawn_rules.json valide");
    for (id, rule) in PACK_RULES.get().into_iter().flatten() {
        raw.insert(id.clone(), rule.clone());
    }
    let mut rules: Vec<(String, Rule)> = raw
        .into_iter()
        .filter_map(|(id, r)| {
            let conditions = r
                .conditions
                .iter()
                .map(|c| parse_condition(&id, c))
                .collect();
            Some((
                id,
                Rule {
                    population: Population::parse(&r.population_control)?,
                    conditions,
                },
            ))
        })
        .collect();
    // Ordre stable : le tirage au sort ne dépend pas de l'ordre d'une table de hachage.
    rules.sort_by(|a, b| a.0.cmp(&b.0));
    rules
});

/// Toutes les règles, par identifiant d'entité.
pub fn all() -> impl Iterator<Item = (&'static str, &'static Rule)> {
    SPAWN_RULES.iter().map(|(id, r)| (id.as_str(), r))
}

/// Règle de l'entité `entity_id` (`minecraft:cow`).
pub fn for_entity(entity_id: &str) -> Option<&'static Rule> {
    SPAWN_RULES
        .binary_search_by(|(id, _)| id.as_str().cmp(entity_id))
        .ok()
        .map(|i| &SPAWN_RULES[i].1)
}

/// Évalue un nœud de `minecraft:biome_filter` contre les tags du biome. Formats :
///   - test simple : `{"test":"has_biome_tag","operator":"==","value":"desert"}`
///   - `{"all_of":[...]}`, `{"any_of":[...]}`, `{"none_of":[...]}`
///   - tableau de tests (ET), ou tableau de tableaux (OU de ET, ex. stray).
fn eval_biome_node(node: &Value, tags: &[String]) -> bool {
    if let Some(arr) = node.as_array() {
        if arr.iter().any(|e| e.is_array()) {
            return arr.iter().any(|e| eval_biome_node(e, tags));
        }
        return arr.iter().all(|e| eval_biome_node(e, tags));
    }
    if let Some(inner) = node.get("all_of").and_then(Value::as_array) {
        return inner.iter().all(|e| eval_biome_node(e, tags));
    }
    if let Some(inner) = node.get("any_of").and_then(Value::as_array) {
        return inner.iter().any(|e| eval_biome_node(e, tags));
    }
    if let Some(inner) = node.get("none_of").and_then(Value::as_array) {
        return !inner.iter().any(|e| eval_biome_node(e, tags));
    }
    if node.get("test").and_then(Value::as_str) != Some("has_biome_tag") {
        // shortcut: seul `has_biome_tag` est évalué ; `is_snow_covered` (une branche du lapin) échoue,
        // à évaluer quand l'état de neige d'un point sera lisible depuis le cache.
        return false;
    }
    let value = node.get("value").and_then(Value::as_str).unwrap_or("");
    let has = tags.iter().any(|t| t == value);
    match node.get("operator").and_then(Value::as_str).unwrap_or("==") {
        "!=" | "not" => !has,
        _ => has,
    }
}

impl Condition {
    /// Le biome (ses tags) passe-t-il le `biome_filter` de la condition ?
    pub fn biome_allows(&self, tags: &[String]) -> bool {
        self.biome_filter
            .as_ref()
            .is_none_or(|f| eval_biome_node(f, tags))
    }

    /// Le bloc sous les pieds (`minecraft:grass_block`) est-il admis ?
    pub fn block_allows(&self, block_name: &str) -> bool {
        if self.not_on_blocks.iter().any(|b| b == block_name) {
            return false;
        }
        self.on_blocks
            .as_ref()
            .is_none_or(|list| list.iter().any(|b| b == block_name))
    }
}

#[cfg(test)]
mod field_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_every_rule_of_the_release() {
        assert!(all().count() >= 60, "{} règles", all().count());
        let zombie = for_entity("minecraft:zombie").expect("zombie");
        assert_eq!(zombie.population, Population::Monster);
        // Trois conditions en 1.26.70 : grottes de soufre et grottes de glace (poids 55), puis partout ailleurs.
        assert_eq!(zombie.conditions.len(), 3);
        let c = &zombie.conditions[2];
        assert!(c.surface && c.underground && !c.underwater);
        assert_eq!(c.weight, 100);
        assert_eq!(c.herds.len(), 1);
        assert_eq!(c.herds[0].size, (2, 4));
        assert_eq!(c.difficulty, Some((1, 3)));
        let b = c.brightness.expect("lumière");
        assert_eq!((b.min, b.max, b.adjust_for_weather), (0, 7, true));
        assert_eq!(c.permute.len(), 2);
    }

    #[test]
    fn cows_want_light_and_grass() {
        let cow = &for_entity("minecraft:cow").expect("vache").conditions[0];
        let b = cow.brightness.expect("lumière");
        assert_eq!((b.min, b.max, b.adjust_for_weather), (7, 15, false));
        assert!(cow.block_allows("minecraft:grass_block"));
        assert!(!cow.block_allows("minecraft:stone"));
    }

    #[test]
    fn density_limits_are_split_by_place() {
        let creeper = &for_entity("minecraft:creeper").expect("creeper").conditions[0];
        assert_eq!(creeper.density_surface, Some(5));
        assert_eq!(creeper.density_underground, None);
    }

    #[test]
    fn biome_filters() {
        let husk = &for_entity("minecraft:husk").expect("husk").conditions[0];
        assert!(husk.biome_allows(&tags(&["desert", "monster"])));
        assert!(!husk.biome_allows(&tags(&["animal", "monster"])));
        let stray = &for_entity("minecraft:stray").expect("stray").conditions;
        assert!(stray[0].biome_allows(&tags(&["frozen"])));
        assert!(!stray[0].biome_allows(&tags(&["frozen", "ocean"])));
        assert!(stray[1].biome_allows(&tags(&["frozen", "ocean"])));
        assert!(!stray[1].biome_allows(&tags(&["animal", "monster"])));
    }

    #[test]
    fn patrols_are_event_driven() {
        let patrol = for_entity("minecraft:pillager_patrol").expect("patrouille");
        assert!(patrol.conditions.iter().all(|c| c.event_driven));
        let normal = &patrol.conditions[1];
        assert_eq!(
            normal.mob_event.as_deref(),
            Some("minecraft:pillager_patrols_event")
        );
        assert_eq!(normal.world_age_min, Some(6000));
        let delay = normal.delay.as_ref().expect("délai");
        assert_eq!(
            (
                delay.identifier.as_str(),
                delay.min,
                delay.max,
                delay.spawn_chance
            ),
            ("minecraft:pillager_patrol_normal", 600, 660, 20)
        );
        assert_eq!(
            normal.herds[0].events(0).collect::<Vec<_>>(),
            ["minecraft:promote_to_patrol_captain"]
        );
        assert_eq!(
            normal.herds[0].events(1).collect::<Vec<_>>(),
            ["minecraft:spawn_as_patrol_follower"]
        );
    }
}
