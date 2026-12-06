//! Block entities des blocs d'un gabarit au format Java, telles que BDS les écrit en posant le gabarit : NBT relevé
//! dans les sous-chunks envoyés par BDS 1.26.66.1 pour trois chambres d'épreuves, avant tout tick du bloc (un
//! générateur d'épreuves qui a tourné y ajoute `spawn_data`, un coffre-fort `state_updating_resumes_at`). Un
//! conteneur qui a une table de butin la garde avec sa graine (`LootTable`, `LootTableSeed`), cases vides.
//!
//! BDS convertit le NBT de Java : table de butin `minecraft:chests/x` en `loot_tables/chests/x.json`, objet
//! `{count, id}` en `{Count, Damage, Name, WasPickedUp}`, réglages par défaut du coffre-fort ajoutés. Un lit et un
//! pot de fleurs n'ont pas de NBT dans le gabarit : la couleur et la plante viennent du nom de l'état Java.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::place::fill_loot;
use super::template::{TemplateBlock, BLOCK_TABLE};
use crate::block::container;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::dyes::DyeColor;
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;

/// Block entity du bloc `tb` du gabarit, posé en `pos` sous la forme `block` (état final, processeurs passés).
/// `loot_seed` tire le butin d'un conteneur qui a une table. `None` : le bloc n'a pas de block entity chez BDS.
pub(super) fn from_template(
    tb: &TemplateBlock,
    block: u32,
    pos: [i32; 3],
    loot_seed: u32,
) -> Option<BlockEntity> {
    let java = BLOCK_TABLE.java_name(tb.state);
    let nbt = tb.nbt.as_ref();
    match BLOCKS.name_for(block)? {
        "minecraft:bed" => bed(java, pos),
        "minecraft:flower_pot" => flower_pot(java, pos),
        "minecraft:decorated_pot" => Some(decorated_pot(nbt?, pos, loot_seed)),
        "minecraft:trial_spawner" => Some(trial_spawner(nbt?, pos)),
        "minecraft:vault" => Some(vault(nbt?, pos)),
        _ => {
            let kind = container::kind_of(block)?;
            let nbt = nbt?;
            let mut be = BlockEntity::new(kind, pos);
            match &tb.loot_table {
                Some(table) => fill_loot(&mut be, table, loot_seed),
                None => be.items = java_items(nbt, be.items.len()),
            }
            Some(be)
        }
    }
}

/// Lit : `color`, numéro de la teinte du nom Java (`minecraft:blue_bed` : 11), sur chacune des deux moitiés.
///
/// BDS écrit 14 (rouge) pour le lit marron des gabarits : relevé sur les trois chambres, les deux moitiés.
fn bed(java: &str, pos: [i32; 3]) -> Option<BlockEntity> {
    let color = match java.strip_prefix("minecraft:")?.strip_suffix("_bed")? {
        "brown" => "red",
        other => other,
    };
    let dye = DyeColor::all()
        .into_iter()
        .find(|d| d.identifier() == color)?;
    let mut be = BlockEntity::new(BlockEntityKind::Bed, pos);
    be.extra_nbt.insert("color".into(), NbtTag::Byte(dye as i8));
    Some(be)
}

/// Pot de fleurs : `PlantBlock`, état Bedrock de la plante du nom Java (`minecraft:potted_dead_bush`).
fn flower_pot(java: &str, pos: [i32; 3]) -> Option<BlockEntity> {
    let plant = java.strip_prefix("minecraft:potted_")?;
    let plant = block_state_lookup::resolve(&format!("minecraft:{}", bedrock_plant(plant)))?;
    let mut be = BlockEntity::new(BlockEntityKind::FlowerPot, pos);
    be.extra_nbt.insert(
        "PlantBlock".into(),
        NbtTag::Compound(crate::block::state::to_nbt(plant)),
    );
    Some(be)
}

/// Nom Bedrock d'une plante en pot, quand il diffère du nom Java.
fn bedrock_plant(java: &str) -> &str {
    match java {
        "dead_bush" => "deadbush",
        other => other,
    }
}

/// Pot décoré : `sherds` du gabarit s'il en a, `animation` à 0, objet contenu (`item`) tiré de la table de butin ou
/// pris dans le gabarit.
fn decorated_pot(nbt: &NbtCompound, pos: [i32; 3], loot_seed: u32) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::DecoratedPot, pos);
    be.items = vec![ItemStack::AIR];
    if let Some(sherds @ NbtTag::List(_)) = nbt.get("sherds") {
        be.extra_nbt.insert("sherds".into(), sherds.clone());
    }
    be.extra_nbt.insert("animation".into(), NbtTag::Byte(0));
    match nbt.get("LootTable") {
        Some(NbtTag::String(table)) => fill_loot(&mut be, table, loot_seed),
        _ => {
            if let Some(NbtTag::Compound(item)) = nbt.get("item") {
                be.items[0] = java_item(item).unwrap_or(ItemStack::AIR);
            }
        }
    }
    be
}

/// Générateur d'épreuves : configurations du gabarit, compteurs et listes vides, portée de 14 blocs.
fn trial_spawner(nbt: &NbtCompound, pos: [i32; 3]) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::TrialSpawner, pos);
    let tags = &mut be.extra_nbt;
    for key in ["normal_config", "ominous_config"] {
        if let Some(NbtTag::String(config)) = nbt.get(key) {
            tags.insert(key.into(), NbtTag::String(config.clone()));
        }
    }
    tags.insert("cooldown_end_at".into(), NbtTag::Long(0));
    tags.insert("next_mob_spawns_at".into(), NbtTag::Long(0));
    tags.insert("current_mobs".into(), NbtTag::List(Vec::new()));
    tags.insert("registered_players".into(), NbtTag::List(Vec::new()));
    tags.insert("required_player_range".into(), NbtTag::Int(14));
    tags.insert("total_mobs_spawned".into(), NbtTag::Int(0));
    be
}

/// Coffre-fort : `config` (clé et table de butin du gabarit, portées d'activation de 4 et 4,5 blocs) et `data`
/// (aucun joueur récompensé).
fn vault(nbt: &NbtCompound, pos: [i32; 3]) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::Vault, pos);
    let source = match nbt.get("config") {
        Some(NbtTag::Compound(c)) => c.clone(),
        _ => NbtCompound::new(),
    };
    let mut config = NbtCompound::new();
    config.insert("activation_range".into(), NbtTag::Float(4.0));
    config.insert("deactivation_range".into(), NbtTag::Float(4.5));
    let key = match source.get("key_item") {
        Some(NbtTag::Compound(item)) => item_tag(string(item, "id"), int(item, "count")),
        _ => item_tag("", 0),
    };
    config.insert("key_item".into(), NbtTag::Compound(key));
    config.insert(
        "loot_table".into(),
        NbtTag::String(bedrock_loot_table(string(&source, "loot_table"))),
    );
    config.insert(
        "override_loot_table_to_display".into(),
        NbtTag::String(String::new()),
    );
    let mut data = NbtCompound::new();
    data.insert("items_to_eject".into(), NbtTag::List(Vec::new()));
    data.insert("rewarded_players".into(), NbtTag::List(Vec::new()));
    data.insert("state_updating_resumes_at".into(), NbtTag::Long(0));
    be.extra_nbt
        .insert("config".into(), NbtTag::Compound(config));
    be.extra_nbt.insert("data".into(), NbtTag::Compound(data));
    be
}

/// Chemin de Bedrock d'une table de butin de Java : `minecraft:chests/x` devient `loot_tables/chests/x.json`.
fn bedrock_loot_table(java: &str) -> String {
    if java.is_empty() {
        return String::new();
    }
    crate::loot_table::container_table_path(java)
}

/// Objet au format de BDS (`Count`, `Damage`, `Name`, `WasPickedUp`).
fn item_tag(name: &str, count: i32) -> NbtCompound {
    let mut c = NbtCompound::new();
    c.insert("Count".into(), NbtTag::Byte(count as i8));
    c.insert("Damage".into(), NbtTag::Short(0));
    c.insert("Name".into(), NbtTag::String(name.to_string()));
    c.insert("WasPickedUp".into(), NbtTag::Byte(0));
    c
}

/// Objets d'un conteneur du gabarit (`Items`, au format de Java : `Slot`, `id`, `count`).
fn java_items(nbt: &NbtCompound, slots: usize) -> Vec<ItemStack> {
    let mut items = vec![ItemStack::AIR; slots];
    if let Some(NbtTag::List(list)) = nbt.get("Items") {
        for tag in list {
            let NbtTag::Compound(c) = tag else {
                continue;
            };
            let slot = int(c, "Slot") as usize;
            if let (Some(item), true) = (java_item(c), slot < slots) {
                items[slot] = item;
            }
        }
    }
    items
}

/// Objet de Java (`id`, `count`).
fn java_item(c: &NbtCompound) -> Option<ItemStack> {
    let count = int(c, "count").clamp(1, u16::MAX as i32) as u16;
    crate::block::world::item_stack(string(c, "id"), count)
}

fn string<'a>(c: &'a NbtCompound, key: &str) -> &'a str {
    match c.get(key) {
        Some(NbtTag::String(s)) => s,
        _ => "",
    }
}

fn int(c: &NbtCompound, key: &str) -> i32 {
    match c.get(key) {
        Some(NbtTag::Byte(v)) => *v as i32,
        Some(NbtTag::Short(v)) => *v as i32,
        Some(NbtTag::Int(v)) => *v,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chaque pot de fleurs des gabarits a sa plante dans la palette de Bedrock.
    #[test]
    fn potted_plants_resolve() {
        let json: serde_json::Value =
            serde_json::from_str(super::super::template::data_file("java_blocks.json").unwrap())
                .unwrap();
        let mut seen = 0;
        for key in json["blocks"].as_object().unwrap().keys() {
            let name = key.split('[').next().unwrap();
            if let Some(plant) = name.strip_prefix("minecraft:potted_") {
                let spec = format!("minecraft:{}", bedrock_plant(plant));
                assert!(block_state_lookup::resolve(&spec).is_some(), "{spec}");
                seen += 1;
            }
        }
        assert!(seen >= 5);
    }

    #[test]
    fn loot_table_paths_follow_bds() {
        assert_eq!(
            bedrock_loot_table("minecraft:chests/trial_chambers/reward_ominous"),
            "loot_tables/chests/trial_chambers/reward_ominous.json"
        );
    }
}
