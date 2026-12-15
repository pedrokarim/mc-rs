//! Blocs soumis à la gravité (PMMP `FallableTrait`) : sable, gravier, poudre de béton, œuf de dragon, enclumes,
//! couche de neige. Sans rien de solide dessous, le bloc devient une entité qui tombe (`EntityRequest::FallingBlock`,
//! menée par `block::entities`) et se pose à l'arrivée.

use crate::block::behavior::{self, Behavior};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::world::{BlockWorld, EntityRequest};
use crate::world::block_registry::BLOCKS;

/// Ticks entre le changement qui retire l'appui et la chute : BDS 1.26.70.3 fait tomber un sable posé en l'air par
/// `/setblock` deux ticks plus tard (`echafaudage/sable-tombe`), comme l'édition Java (`getDelayAfterPlace`).
const FALL_DELAY: u64 = 2;

/// Rien de solide dessous : la chute est programmée (`FALL_DELAY`), puis faite par [`start_falling`].
pub fn queue_fall(w: &mut BlockWorld, pos: [i32; 3]) {
    if behavior::can_be_replaced(w.side(pos, Facing::Down)) {
        w.schedule(pos, FALL_DELAY);
    }
}

/// PMMP `FallableTrait::onNearbyBlockChange` : si le bloc du dessous peut être remplacé, le bloc part en chute.
pub fn start_falling(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if behavior::can_be_replaced(w.side(pos, Facing::Down)) {
        fall(w, pos, id);
    }
}

/// Le bloc devient une entité qui tombe : BDS 1.26.70.3 envoie l'air lié à l'entité (`UpdateBlockSynced`, bloc
/// vers entité), puis l'entité (`echafaudage/sable-tombe`).
pub fn fall(w: &mut BlockWorld, pos: [i32; 3], block: u32) {
    let unique_id = crate::player_registry::next_entity_id();
    w.set_synced(
        pos,
        BLOCKS.air,
        unique_id as u64,
        mc_rs_proto::packets::world::UpdateBlockSynced::BLOCK_TO_ENTITY,
    );
    w.spawn(EntityRequest::FallingBlock {
        position: pos,
        block,
        unique_id,
    });
}

/// Bloc qui ne fait que tomber (sable, gravier).
pub struct Fallable;

impl Behavior for Fallable {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        queue_fall(w, pos);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        start_falling(w, pos, id);
    }
}

/// PMMP `DragonEgg` : tombe comme le sable, se téléporte au clic droit, et au clic gauche hors mode créatif.
pub struct DragonEgg;

impl Behavior for DragonEgg {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        queue_fall(w, pos);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        start_falling(w, pos, id);
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut behavior::InteractContext,
    ) -> bool {
        teleport_egg(w, pos, id);
        true
    }

    fn on_attack(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32, creative: bool) -> bool {
        if creative {
            return false;
        }
        teleport_egg(w, pos, id);
        true
    }
}

/// PMMP `DragonEgg::teleport` : seize essais d'une case d'air à ±16 blocs à l'horizontale et ±8 en hauteur ; la
/// particule part de l'ancienne position avec l'écart, signe à part (`DragonEggTeleportParticle::encode`).
fn teleport_egg(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let (min_y, height) = w.cache.y_bounds();
    for _ in 0..16 {
        let to = [
            pos[0] + rng.gen_range(-16..=16),
            (pos[1] + rng.gen_range(-8..=8)).clamp(min_y, min_y + height - 1),
            pos[2] + rng.gen_range(-16..=16),
        ];
        if w.get(to) != BLOCKS.air {
            continue;
        }
        let diff = [pos[0] - to[0], pos[1] - to[1], pos[2] - to[2]];
        let data = (i32::from(diff[2] < 0) << 26)
            | (i32::from(diff[1] < 0) << 25)
            | (i32::from(diff[0] < 0) << 24)
            | (diff[0].abs() << 16)
            | (diff[1].abs() << 8)
            | diff[2].abs();
        w.level_event(
            mc_rs_proto::packets::world::LevelEvent::PARTICLE_DRAGON_EGG_TELEPORT,
            pos.map(|v| v as f32),
            data,
        );
        w.set(pos, BLOCKS.air);
        w.set(to, id);
        break;
    }
}

pub fn is_concrete_powder(id: u32) -> bool {
    state::short_name(id).ends_with("_concrete_powder")
}

/// Béton de la couleur d'une poudre de béton.
pub fn concrete_of(powder: u32) -> Option<u32> {
    let color = state::short_name(powder).strip_suffix("_concrete_powder")?;
    state::default_state(&format!("minecraft:{color}_concrete"))
}

fn is_water(id: u32) -> bool {
    matches!(state::short_name(id), "water" | "flowing_water")
}

/// PMMP `ConcretePowder::getAdjacentWater` : de l'eau sur une face autre que celle du dessous.
fn has_adjacent_water(w: &BlockWorld, pos: [i32; 3]) -> bool {
    Facing::ALL
        .into_iter()
        .filter(|&f| f != Facing::Down)
        .any(|f| is_water(w.side(pos, f)))
}

/// PMMP `ConcretePowder` : durcit au contact de l'eau (`BlockFormEvent`), sinon tombe.
pub struct ConcretePowder;

impl Behavior for ConcretePowder {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if has_adjacent_water(w, pos) {
            if let Some(concrete) = concrete_of(id) {
                w.form(pos, concrete);
            }
        } else {
            queue_fall(w, pos);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !has_adjacent_water(w, pos) {
            start_falling(w, pos, id);
        }
    }
}

/// PMMP `Fallable::tickFalling`, à chaque tick de la chute, `pos` étant le bloc où se trouve l'entité : le bloc à
/// poser tout de suite, s'il y en a un (poudre de béton arrivée près de l'eau).
pub fn tick_falling(w: &BlockWorld, pos: [i32; 3], block: u32) -> Option<u32> {
    if is_concrete_powder(block) && has_adjacent_water(w, pos) {
        concrete_of(block)
    } else {
        None
    }
}

/// Enclume suivante dans l'usure (PMMP `Anvil::$damage`) : `None` pour une enclume déjà très abîmée.
fn damaged_anvil(id: u32) -> Option<u32> {
    let next = match state::short_name(id) {
        "anvil" => "minecraft:chipped_anvil",
        "chipped_anvil" => "minecraft:damaged_anvil",
        _ => return None,
    };
    state::convert(id, next)
}

pub fn is_anvil(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "anvil" | "chipped_anvil" | "damaged_anvil"
    )
}

/// PMMP `Fallable::onHitGround` : le bloc à poser quand l'entité touche le sol, `None` s'il disparaît. Une enclume
/// s'abîme avec une chance de 5 % plus 5 % par bloc de chute au-delà du premier, et se brise si elle était déjà très
/// abîmée.
pub fn on_hit_ground(block: u32, fall_distance: f32, roll: f32) -> Option<u32> {
    if !is_anvil(block) {
        return Some(block);
    }
    if roll < 0.05 + (fall_distance.round() - 1.0) * 0.05 {
        return damaged_anvil(block);
    }
    Some(block)
}

/// PMMP `Fallable::getLandSound` : `AnvilFallSound` (LevelEvent `SOUND_ANVIL_FALL`) pour une enclume.
pub fn land_level_event(block: u32) -> Option<i32> {
    is_anvil(block).then_some(1022)
}

/// PMMP `Fallable::getFallDamagePerBlock` et `getMaxFallDamage` : dégâts infligés par une enclume qui tombe.
pub fn fall_damage(block: u32, fall_distance: f32) -> f32 {
    if !is_anvil(block) {
        return 0.0;
    }
    let fallen_blocks = fall_distance.round() - 1.0;
    if fallen_blocks <= 0.0 {
        return 0.0;
    }
    (fallen_blocks * 2.0).min(40.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};

    #[test]
    fn sand_over_air_starts_falling() {
        let mut cache = flat_cache("sand");
        let y = ground(&mut cache);
        let sand = BLOCKS.get("minecraft:sand");
        cache.set_block(0, y + 3, 0, sand);
        run(&mut cache, 1);
        assert_eq!(
            block(&cache, [0, y + 3, 0]),
            sand,
            "chute deux ticks plus tard"
        );
        run(&mut cache, 2);
        assert_eq!(block(&cache, [0, y + 3, 0]), BLOCKS.air);
        let spawned = cache.block_updates.take_effects().entities;
        assert!(spawned.iter().any(|e| matches!(
            e,
            EntityRequest::FallingBlock { position, block, .. } if *position == [0, y + 3, 0] && *block == sand
        )));

        // Posé sur le sol, il reste.
        cache.set_block(2, y, 0, sand);
        run(&mut cache, 1);
        assert_eq!(block(&cache, [2, y, 0]), sand);
    }

    #[test]
    fn concrete_powder_hardens_next_to_water() {
        let mut cache = flat_cache("concrete");
        let y = ground(&mut cache);
        let powder = BLOCKS.get("minecraft:red_concrete_powder");
        cache.set_block(0, y, 0, powder);
        cache.set_block(1, y, 0, BLOCKS.water);
        run(&mut cache, 1);
        assert_eq!(
            state::name(block(&cache, [0, y, 0])),
            "minecraft:red_concrete"
        );
        // L'eau sous la poudre ne compte pas (PMMP ignore la face du dessous) : la poudre tombe dedans.
        let pos = [3, y + 1, 0];
        cache.set_block(3, y, 0, BLOCKS.water);
        cache.set_block(pos[0], pos[1], pos[2], powder);
        run(&mut cache, 3);
        assert_eq!(block(&cache, pos), BLOCKS.air);
    }

    #[test]
    fn anvil_wears_on_landing() {
        let anvil = BLOCKS.get("minecraft:anvil");
        assert_eq!(on_hit_ground(anvil, 1.0, 0.5), Some(anvil));
        let chipped = on_hit_ground(anvil, 1.0, 0.01).unwrap();
        assert_eq!(state::name(chipped), "minecraft:chipped_anvil");
        let damaged = on_hit_ground(chipped, 30.0, 0.9).unwrap();
        assert_eq!(state::name(damaged), "minecraft:damaged_anvil");
        assert_eq!(on_hit_ground(damaged, 30.0, 0.9), None);
        assert_eq!(fall_damage(anvil, 30.0), 40.0);
        assert_eq!(fall_damage(anvil, 3.0), 4.0);
    }
}
