//! Propriétés d'entité (`description.properties` des définitions vanilla) envoyées au client.
//!
//! BDS 1.26.66.1 envoie, juste après StartGame, un SyncActorProperty par type d'entité qui a des
//! propriétés `client_sync` (13 types : vache, cochon, poule, loup, chat, tatou, abeille…), puis les
//! valeurs de chaque entité dans son AddActor, par indice dans la liste triée par nom. Les valeurs
//! de départ sont celles de `minecraft:entity_spawned` : variante de climat de la vache, du cochon
//! et de la poule selon les tags du biome, variante de cri tirée au hasard.
//!
//! Données : `data/mob_definitions.json`, clé `properties` (`scripts/dev/build_mob_definitions.py`).

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::entity::{ActorProperties, SyncActorProperty};
use rand::Rng;

use crate::mob_definitions::{self, PropertyDefinition, PropertySet, PropertyStep};

/// Type d'une propriété dans SyncActorProperty (relevé sur BDS 1.26.66.1 : 0 entier, 2 booléen,
/// 3 énumération ; aucun type vanilla synchronisé n'est flottant).
fn type_id(kind: &str) -> i32 {
    match kind {
        "int" => 0,
        "float" => 1,
        "bool" => 2,
        _ => 3,
    }
}

/// Compound d'un type, tel que BDS l'envoie : `type` (identifiant) et `properties`, liste de
/// `{name, type}` complétée de `enum` (valeurs) ou de `min` et `max` (entier).
fn type_compound(identifier: &str, set: &PropertySet) -> NbtCompound {
    let properties = set
        .list
        .iter()
        .map(|p| {
            let mut c = NbtCompound::new();
            c.insert("name".into(), NbtTag::String(p.name.clone()));
            c.insert("type".into(), NbtTag::Int(type_id(&p.kind)));
            if p.kind == "enum" {
                let values = p.values.iter().cloned().map(NbtTag::String).collect();
                c.insert("enum".into(), NbtTag::List(values));
            }
            if let Some([min, max]) = p.range {
                c.insert("min".into(), NbtTag::Int(min));
                c.insert("max".into(), NbtTag::Int(max));
            }
            NbtTag::Compound(c)
        })
        .collect();
    let mut root = NbtCompound::new();
    root.insert("type".into(), NbtTag::String(identifier.to_string()));
    root.insert("properties".into(), NbtTag::List(properties));
    root
}

/// Charges utiles des SyncActorProperty à envoyer après StartGame, une par type.
pub fn sync_payloads() -> Vec<Vec<u8>> {
    let mut types: Vec<_> = mob_definitions::all_properties().collect();
    types.sort_by(|a, b| a.0.cmp(b.0));
    types
        .into_iter()
        .map(|(identifier, set)| {
            let mut nbt = Vec::new();
            mc_rs_nbt::write_nbt_network(
                &mut nbt,
                &NbtRoot::new("", type_compound(identifier, set)),
            );
            SyncActorProperty { nbt }.encode()
        })
        .collect()
}

/// Valeur entière d'une propriété écrite dans une définition (`"warm"`, `true`, `3`).
fn value_of(def: &PropertyDefinition, value: &serde_json::Value) -> Option<i32> {
    match value {
        serde_json::Value::String(s) => def.values.iter().position(|v| v == s).map(|i| i as i32),
        serde_json::Value::Bool(b) => Some(i32::from(*b)),
        serde_json::Value::Number(n) => n.as_i64().map(|v| v as i32),
        _ => None,
    }
}

fn apply(
    set: &PropertySet,
    values: &mut [i32],
    assigned: &std::collections::HashMap<String, serde_json::Value>,
) {
    for (name, value) in assigned {
        if let Some(index) = set.list.iter().position(|p| &p.name == name) {
            if let Some(v) = value_of(&set.list[index], value) {
                values[index] = v;
            }
        }
    }
}

/// Valeurs de départ des propriétés d'une entité `identifier` qui apparaît (adulte ou bébé) dans un
/// biome portant `biome_tags`.
pub fn initial<R: Rng>(
    identifier: &str,
    baby: bool,
    biome_tags: &[String],
    rng: &mut R,
) -> ActorProperties {
    let Some(set) = mob_definitions::properties(identifier) else {
        return ActorProperties::default();
    };
    let mut values: Vec<i32> = set.list.iter().map(|p| p.default).collect();
    run_steps(
        set,
        &mut values,
        if baby { &set.baby } else { &set.adult },
        biome_tags,
        rng,
    );
    to_sync(values)
}

/// Propriétés d'un petit né de la reproduction : `minecraft:entity_born`, puis celles que
/// `property_inheritance` prend au parent `parent` (vache, cochon, poule : variante de climat).
pub fn born<R: Rng>(identifier: &str, parent: &ActorProperties, rng: &mut R) -> ActorProperties {
    let Some(set) = mob_definitions::properties(identifier) else {
        return ActorProperties::default();
    };
    let mut values: Vec<i32> = set.list.iter().map(|p| p.default).collect();
    run_steps(set, &mut values, &set.born, &[], rng);
    for name in &set.inherited {
        let Some(index) = set.list.iter().position(|p| &p.name == name) else {
            continue;
        };
        if let Some((_, v)) = parent.ints.iter().find(|(i, _)| *i as usize == index) {
            values[index] = *v;
        }
    }
    to_sync(values)
}

/// Tags du biome au point `(x, y, z)` du cache, pour [`initial`].
pub fn biome_tags_at(
    cache: &crate::world::chunk_cache::ChunkCache,
    x: i32,
    y: i32,
    z: i32,
) -> &'static [String] {
    crate::biomes_vanilla::for_biome(cache.biome_identifier_at(x, y, z))
        .map(|d| d.tags.as_slice())
        .unwrap_or(&[])
}

fn to_sync(values: Vec<i32>) -> ActorProperties {
    ActorProperties {
        ints: values
            .into_iter()
            .enumerate()
            .map(|(i, v)| (i as u32, v))
            .collect(),
        floats: Vec::new(),
    }
}

fn run_steps<R: Rng>(
    set: &PropertySet,
    values: &mut [i32],
    steps: &[PropertyStep],
    biome_tags: &[String],
    rng: &mut R,
) {
    for step in steps {
        match step {
            PropertyStep::Set(assigned) => apply(set, values, assigned),
            PropertyStep::FirstValid(branches) => {
                let branch = branches.iter().find(|b| {
                    b.biome_tags
                        .iter()
                        .all(|(tag, wanted)| biome_tags.iter().any(|t| t == tag) == *wanted)
                });
                if let Some(branch) = branch {
                    apply(set, values, &branch.set);
                }
            }
            PropertyStep::Random(choices) => {
                let total: u32 = choices.iter().map(|c| c.weight).sum();
                if total == 0 {
                    continue;
                }
                let mut roll = rng.gen_range(0..total);
                for choice in choices {
                    if roll < choice.weight {
                        apply(set, values, &choice.set);
                        break;
                    }
                    roll -= choice.weight;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fourteen_types_like_bds() {
        // BDS 1.26.70.3 envoie 14 SyncActorProperty à la connexion (13 en 1.26.66.1), relevé du 15 décembre 2026.
        assert_eq!(sync_payloads().len(), 14);
        let cow = mob_definitions::properties("minecraft:cow").expect("vache");
        let names: Vec<_> = cow.list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["minecraft:climate_variant", "minecraft:sound_variant"]
        );
        // Golem de cuivre : ordre alphabétique, comme l'envoie BDS.
        let golem = mob_definitions::properties("minecraft:copper_golem").expect("golem");
        let names: Vec<_> = golem.list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "minecraft:chest_interaction",
                "minecraft:has_flower",
                "minecraft:oxidation_level"
            ]
        );
    }

    #[test]
    fn cow_climate_follows_biome_tags() {
        let mut rng = rand::thread_rng();
        let warm = vec!["spawns_warm_variant_farm_animals".to_string()];
        let cold = vec!["spawns_cold_variant_farm_animals".to_string()];
        assert_eq!(
            initial("minecraft:cow", false, &warm, &mut rng).ints[0],
            (0, 1)
        );
        assert_eq!(
            initial("minecraft:cow", false, &cold, &mut rng).ints[0],
            (0, 2)
        );
        assert_eq!(
            initial("minecraft:cow", true, &[], &mut rng).ints,
            [(0, 0), (1, 0)]
        );
        // Le cri d'un adulte est tiré entre « default » et « moody ».
        let sounds: std::collections::HashSet<i32> = (0..200)
            .map(|_| initial("minecraft:cow", false, &[], &mut rng).ints[1].1)
            .collect();
        assert_eq!(sounds.len(), 2);
    }

    #[test]
    fn calf_inherits_climate_from_parent() {
        let mut rng = rand::thread_rng();
        let warm_parent = ActorProperties {
            ints: vec![(0, 1), (1, 0)],
            floats: Vec::new(),
        };
        for _ in 0..20 {
            assert_eq!(
                born("minecraft:cow", &warm_parent, &mut rng).ints[0],
                (0, 1)
            );
        }
    }

    #[test]
    fn happy_ghast_can_move_and_unknown_types_are_empty() {
        let mut rng = rand::thread_rng();
        assert_eq!(
            initial("minecraft:happy_ghast", false, &[], &mut rng).ints,
            [(0, 1)]
        );
        assert_eq!(
            initial("minecraft:zombie", false, &[], &mut rng),
            ActorProperties::default()
        );
    }
}
