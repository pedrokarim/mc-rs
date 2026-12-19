//! Appearance values that `minecraft:entity_spawned` draws at random, from the definitions of bedrock-samples
//! 1.26.70.3 (`axolotl.json`, `llama.json`, `trader_llama.json`, `tropicalfish.json`). BDS 1.26.70.3 sends a
//! different draw in each pass of the bench (`entites/*-axolotl`, `*-trader_llama`, `oeuf-tropical_fish`); mc-rs
//! sent the one value of the record that `mob_metadata` copies.

use mc_rs_proto::packets::player::MetadataValue;
use rand::Rng;

use super::state::{keys, set_meta, types};
use crate::entity::EntityBase;
use crate::mob_entities::MobKind;

/// Weights of strengths 1 to 5 in `minecraft:add_attributes` of the llama and the trader llama.
const LLAMA_STRENGTH_WEIGHTS: [u32; 5] = [32, 32, 32, 2, 2];

/// Draws the appearance of a mob of type `kind` that has just been created.
pub(super) fn roll(kind: MobKind, base: &mut EntityBase, rng: &mut impl Rng) {
    let int = |v: i32| MetadataValue::Int(v);
    match kind {
        // Lucy, cyan, gold and wild, weight 25 each; blue (4) only comes from breeding.
        MobKind::Axolotl => {
            set_meta(base, keys::VARIANT, types::INT, int(rng.gen_range(0..4)));
        }
        // Creamy, white, brown and gray, weight 25 each, then the strength.
        MobKind::Llama | MobKind::TraderLlama => {
            set_meta(base, keys::VARIANT, types::INT, int(rng.gen_range(0..4)));
            let strength = weighted(&LLAMA_STRENGTH_WEIGHTS, rng) as i32 + 1;
            set_meta(base, keys::STRENGTH, types::INT, int(strength));
        }
        // Body shape a or b, one of six patterns, then 15 body colours and 15 pattern colours, all of the same weight.
        MobKind::TropicalFish => {
            set_meta(base, keys::VARIANT, types::INT, int(rng.gen_range(0..2)));
            set_meta(
                base,
                keys::MARK_VARIANT,
                types::INT,
                int(rng.gen_range(0..6)),
            );
            let colour = MetadataValue::Byte(rng.gen_range(0..15));
            set_meta(base, keys::COLOR, types::BYTE, colour);
            let colour = MetadataValue::Byte(rng.gen_range(0..15));
            set_meta(base, keys::COLOR_2, types::BYTE, colour);
        }
        _ => {}
    }
}

/// Sans événement, l'invocation d'un villageois joue `minecraft:entity_spawned`, qui fait un petit une
/// fois sur vingt (poids 5 contre 95). À tirer avant l'apparition.
///
/// `minecraft:entity_born` (et `minecraft:as_baby` du zombie-villageois) donne toujours un petit. Le
/// zombie-villageois invoqué sans événement est petit 500 fois sur 10 000 (425 petits et 75 petits
/// chevaucheurs, `zombie_villager_v2.json`).
// shortcut: le petit zombie-villageois chevaucheur (`jockey`) est invoqué sans monture, à faire avec les
// chevaucheurs des zombies.
pub fn summoned_baby(kind: MobKind, event: Option<&str>, rng: &mut impl Rng) -> bool {
    match (kind, event) {
        (MobKind::Villager | MobKind::ZombieVillager, Some("minecraft:entity_born")) => true,
        (MobKind::ZombieVillager, Some("minecraft:as_baby")) => true,
        (MobKind::Villager, None | Some("minecraft:entity_spawned")) => rng.gen_range(0..100) < 5,
        (MobKind::ZombieVillager, None | Some("minecraft:entity_spawned")) => {
            rng.gen_range(0..10_000) < 500
        }
        // skeleton_horse.json de bedrock-samples 1.26.70.3 : petit 9 fois sur 45 (36 adultes) ; un petit relevé sur BDS
        // (`entites/invocation-skeleton_horse`).
        (MobKind::SkeletonHorse, None | Some("minecraft:entity_spawned")) => {
            rng.gen_range(0..45) < 9
        }
        // wolf.json de bedrock-samples 1.26.70.3 (`minecraft:spawn_wild_baby_or_adult`) : petit une fois sur dix ; un
        // louveteau relevé sur BDS (`objets/equipement-de-monture-wolf_armor`).
        (MobKind::Wolf, None | Some("minecraft:entity_spawned")) => rng.gen_range(0..10) < 1,
        // llama.json and trader_llama.json of bedrock-samples 1.26.70.3: young one time in ten (weight 10 against 90); a
        // young llama recorded on BDS (`monstres/lama`, `mob.warning.baby`).
        (MobKind::Llama | MobKind::TraderLlama, None | Some("minecraft:entity_spawned")) => {
            rng.gen_range(0..10) < 1
        }
        // Any other species whose `minecraft:entity_born` adds a young's group (chicken, cow…): BDS 1.26.70.3 gives a
        // chick at scale 0.5 (`butin-petits/poussin`).
        (_, Some("minecraft:entity_born")) => crate::mob_definitions::get(kind.actor_type())
            .and_then(|d| d.baby.as_ref())
            .is_some_and(|baby| baby.born),
        _ => false,
    }
}

/// Index drawn from `weights`, each in proportion to its weight.
fn weighted(weights: &[u32], rng: &mut impl Rng) -> usize {
    let mut pick = rng.gen_range(0..weights.iter().sum::<u32>());
    for (index, weight) in weights.iter().enumerate() {
        if pick < *weight {
            return index;
        }
        pick -= weight;
    }
    weights.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_interact::state::meta_int;
    use crate::mob_entities::MobEntity;

    fn draws(kind: MobKind, key: u32) -> std::collections::BTreeSet<i32> {
        (0..400)
            .map(|_| {
                let mob = MobEntity::spawn(kind, [0.0, 0.0, 0.0]);
                meta_int(&mob.base, key).expect("clé posée")
            })
            .collect()
    }

    #[test]
    fn spawned_mobs_draw_their_appearance() {
        assert_eq!(draws(MobKind::Axolotl, keys::VARIANT), (0..4).collect());
        assert_eq!(draws(MobKind::TraderLlama, keys::VARIANT), (0..4).collect());
        assert_eq!(draws(MobKind::Llama, keys::VARIANT), (0..4).collect());
        assert_eq!(
            draws(MobKind::TropicalFish, keys::VARIANT),
            (0..2).collect()
        );
        assert_eq!(
            draws(MobKind::TropicalFish, keys::MARK_VARIANT),
            (0..6).collect()
        );
        let strengths = draws(MobKind::TraderLlama, keys::STRENGTH);
        assert!(strengths.is_subset(&(1..6).collect()), "{strengths:?}");
        assert!((1..4).all(|s| strengths.contains(&s)), "{strengths:?}");
    }

    #[test]
    fn strength_follows_the_weights() {
        let mut rng = rand::thread_rng();
        let mut counts = [0u32; 5];
        for _ in 0..10_000 {
            counts[weighted(&LLAMA_STRENGTH_WEIGHTS, &mut rng)] += 1;
        }
        // 3,200 expected for 1 to 3, 200 for 4 and 5.
        assert!(
            counts[..3].iter().all(|&n| (2_900..3_500).contains(&n)),
            "{counts:?}"
        );
        assert!(
            counts[3..].iter().all(|&n| (100..300).contains(&n)),
            "{counts:?}"
        );
    }
}
