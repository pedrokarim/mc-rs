//! Export des capacités de mc-rs, lu par `scripts/dev/inventory/build_inventory.py`.
//!
//! Le script compare les listes officielles de BDS à ce que le serveur sait faire. Ce test interroge le
//! code lui-même plutôt que d'y chercher des noms : comportement enregistré pour chaque état de bloc,
//! type de mob ou d'entité reconnu, effets et enchantements connus. Ignoré par défaut ; le script le
//! lance avec `MCRS_INVENTORY_OUT` qui donne le fichier de sortie.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::block::{behavior, state};
    use crate::effects::EffectKind;
    use crate::mob_entities::MobKind;

    #[test]
    #[ignore = "lancé par scripts/dev/inventory/build_inventory.py"]
    fn dump_capabilities() {
        let Ok(out) = std::env::var("MCRS_INVENTORY_OUT") else {
            panic!("MCRS_INVENTORY_OUT manquant");
        };

        // Par type de bloc : nombre d'états, états qui ont un comportement codé, états qui reçoivent
        // des ticks aléatoires, états dont les drops ont été relevés sur BDS.
        let mut blocks: BTreeMap<&str, [u32; 4]> = BTreeMap::new();
        for id in 0..state::state_count() {
            let entry = blocks.entry(state::name(id)).or_default();
            entry[0] += 1;
            entry[1] += u32::from(behavior::of(id).is_some());
            entry[2] += u32::from(behavior::ticks_randomly(id));
            entry[3] += u32::from(crate::block_break::bds_table(id).is_some());
        }
        let blocks: serde_json::Map<String, serde_json::Value> = blocks
            .into_iter()
            .map(|(name, [states, with_behavior, random, bds_drops])| {
                (
                    name.to_owned(),
                    serde_json::json!({
                        "states": states,
                        "with_behavior": with_behavior,
                        "random_ticks": random,
                        "bds_drops": bds_drops,
                    }),
                )
            })
            .collect();

        let mobs: serde_json::Map<String, serde_json::Value> = MobKind::ALL
            .iter()
            .map(|kind| {
                (
                    kind.actor_type().to_owned(),
                    serde_json::json!({ "ai_profile": format!("{:?}", kind.ai_profile()) }),
                )
            })
            .collect();

        // Entités non vivantes que `/summon` sait créer.
        let mut summonable: Vec<&str> = crate::entities_vanilla::all_identifiers()
            .into_iter()
            .map(String::as_str)
            .filter(|id| crate::summon::SummonKind::parse(id).is_some())
            .collect();
        summonable.sort_unstable();

        // Identifiant vanilla que `/summon` accepte sous un autre type réseau (`villager` → `villager_v2`).
        let aliases: serde_json::Map<String, serde_json::Value> =
            crate::entities_vanilla::all_identifiers()
                .into_iter()
                .filter_map(|id| {
                    let kind = MobKind::parse(id)?;
                    (kind.actor_type() != id.as_str())
                        .then(|| (id.clone(), kind.actor_type().into()))
                })
                .collect();

        // Œuf d'apparition → type réseau de l'espèce qui en sort.
        let eggs: serde_json::Map<String, serde_json::Value> =
            crate::spawn_egg_list::all_spawn_eggs()
                .iter()
                .filter_map(|(egg, entity)| {
                    let kind = MobKind::parse(entity)?;
                    Some(((*egg).to_owned(), kind.actor_type().into()))
                })
                .collect();

        // Nom vanilla → type interne, pour que le script cherche où le code lit chaque type.
        let effects: serde_json::Map<String, serde_json::Value> = EffectKind::all_names()
            .iter()
            .filter_map(|name| {
                let kind = EffectKind::from_name_or_id(name)?;
                Some((name.to_string(), format!("{kind:?}").into()))
            })
            .collect();
        let enchantments: serde_json::Map<String, serde_json::Value> = crate::enchantments::ALL
            .iter()
            .map(|kind| (kind.info().name.to_owned(), format!("{kind:?}").into()))
            .collect();

        // Biomes que les générateurs produisent : la liste de paramètres de l'Overworld, un échantillon de
        // 64 × 64 chunks du Nether, l'End (un seul biome).
        let mut generated: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        let overworld = crate::world::worldgen::climate::load_overworld();
        generated.extend(
            overworld
                .bedrock_ids
                .iter()
                .filter_map(|id| crate::world::biome::biome_identifier(*id)),
        );
        let nether = crate::world::nether_biomes::NetherBiomeSource::new(4_817_747_595_384_169_343);
        for cx in -32..32 {
            for cz in -32..32 {
                generated.extend(
                    nether
                        .chunk_biomes(cx, cz)
                        .iter()
                        .filter_map(|id| crate::world::biome::biome_identifier(*id)),
                );
            }
        }
        generated.insert("minecraft:the_end");

        let dump = serde_json::json!({
            "generated_biomes": generated,
            "blocks": blocks,
            "mobs": mobs,
            "summon_kinds": summonable,
            "aliases": aliases,
            "eggs": eggs,
            "effects": effects,
            "enchantments": enchantments,
        });
        std::fs::write(&out, serde_json::to_string_pretty(&dump).unwrap())
            .unwrap_or_else(|e| panic!("écriture de {out} : {e}"));
    }
}
