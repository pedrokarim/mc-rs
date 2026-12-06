//! Objets au sol et peintures dans la sauvegarde, aux champs de BDS 1.26.66.1.
//!
//! - `minecraft:item` : `Item` (l'objet), `Age` (ticks, court), `Health` (5), `OwnerID` (−1), `Pos` à
//!   pieds + 0,125 (relevé : −59,875 sur un sol à −60).
//! - `minecraft:xp_orb` : `Age` (ticks, court), `experience value`, `Pos` aux pieds (relevé : orbe invoquée en
//!   9 −60 −3, AddActor en 9,5 −60 −2,5, relue au même endroit).
//! - `minecraft:painting` : `Motif`, `Direction` et `Dir` (0 sud, 1 ouest, 2 nord, 3 est), `Pos` au centre
//!   du tableau (relevé : « unpacked » sur la face ouest de x = 503, en 502,96875).

use mc_rs_nbt::{NbtCompound, NbtTag};

use super::keys::qualified_id;
use super::nbt::{self as n, put};
use crate::item_entities::{ItemEntity, ItemEntityManager, PendingItemEntitySpawn};
use crate::painting::{Painting, MOTIVES};
use crate::passive_entities::ExperienceOrbEntity;

/// Écart entre les pieds de l'objet et sa position réseau (`item_entities::NETWORK_Y_OFFSET`).
const ITEM_NETWORK_Y: f32 = 0.125;
const ITEM_HEALTH: i16 = 5;

pub fn item_nbt(item: &ItemEntity, start: u32) -> Option<NbtCompound> {
    let [x, y, z] = item.position;
    let mut c = n::actor(
        "minecraft:item",
        qualified_id(start, item.entity_unique_id),
        [x, y + ITEM_NETWORK_Y, z],
    );
    put(&mut c, "Item", NbtTag::Compound(n::item(&item.item)?));
    put(
        &mut c,
        "Age",
        NbtTag::Short(item.age_ticks.min(i16::MAX as u32) as i16),
    );
    put(&mut c, "Health", NbtTag::Short(ITEM_HEALTH));
    put(&mut c, "OwnerID", NbtTag::Long(-1));
    put(&mut c, "Motion", n::float_list(&item.velocity));
    Some(c)
}

/// Remet un objet au sol relu ; `false` si l'objet est inconnu.
pub fn load_item(c: &NbtCompound, dimension: i32, items: &mut ItemEntityManager) -> bool {
    let (Some(stack), Some([x, y, z])) = (
        n::compound(c, "Item").and_then(n::read_item),
        n::floats::<3>(c, "Pos"),
    ) else {
        return false;
    };
    let spawn = PendingItemEntitySpawn::stationary(stack, [x, y - ITEM_NETWORK_Y, z])
        .with_dimension(dimension);
    let spawned = items.spawn(spawn);
    if let Some(entity) = items.get_mut(spawned.entity_runtime_id) {
        entity.age_ticks = n::short(c, "Age").unwrap_or(0).max(0) as u32;
        entity.pickup_delay_ticks = 0;
        if let Some(motion) = n::floats::<3>(c, "Motion") {
            entity.velocity = motion;
        }
    }
    true
}

pub fn orb_nbt(orb: &ExperienceOrbEntity, start: u32) -> NbtCompound {
    let mut c = n::actor(
        "minecraft:xp_orb",
        qualified_id(start, orb.entity_unique_id),
        orb.position,
    );
    n::motion(&mut c, orb.motion, false, &["+minecraft:xp_orb"]);
    put(
        &mut c,
        "Age",
        NbtTag::Short(orb.age_ticks.min(i16::MAX as u32) as i16),
    );
    put(
        &mut c,
        "experience value",
        NbtTag::Int(orb.xp_value.min(i32::MAX as u32) as i32),
    );
    c
}

/// Orbe d'XP relue, avec un identifiant de la session ; `None` sans valeur d'XP.
pub fn load_orb(c: &NbtCompound, dimension: i32) -> Option<ExperienceOrbEntity> {
    let xp = n::int(c, "experience value").filter(|v| *v > 0)? as u32;
    let position = n::floats::<3>(c, "Pos")?;
    let id = crate::player_registry::next_entity_id();
    let mut orb = ExperienceOrbEntity::new(id, id as u64, position, xp);
    orb.dimension = dimension;
    orb.age_ticks = n::short(c, "Age").unwrap_or(0).max(0) as u32;
    if let Some(motion) = n::floats::<3>(c, "Motion") {
        orb.motion = motion;
    }
    Some(orb)
}

pub fn painting_nbt(painting: &Painting, start: u32) -> NbtCompound {
    let mut c = n::actor(
        "minecraft:painting",
        qualified_id(start, painting.unique_id),
        painting.position(),
    );
    let direction = crate::painting::direction(painting.facing) as i8;
    put(
        &mut c,
        "Motif",
        NbtTag::String(painting.motive.name.to_string()),
    );
    put(&mut c, "Direction", NbtTag::Byte(direction));
    put(&mut c, "Dir", NbtTag::Byte(direction));
    c
}

/// Peinture relue : la face vient de `Direction`, le bloc occupé se retrouve depuis le centre du tableau.
pub fn load_painting(c: &NbtCompound, dimension: i32) -> Option<Painting> {
    let name = n::string(c, "Motif")?;
    let motive = MOTIVES.iter().find(|m| m.name.eq_ignore_ascii_case(name))?;
    let facing = match n::byte(c, "Direction").or_else(|| n::byte(c, "Dir"))? {
        0 => crate::painting::SOUTH,
        1 => crate::painting::WEST,
        2 => crate::painting::NORTH,
        _ => crate::painting::EAST,
    };
    let center = n::floats::<3>(c, "Pos")?;
    let near = center.map(|v| v.floor() as i32);
    let block = (-3..=3)
        .flat_map(|dx| (-3..=3).flat_map(move |dy| (-3..=3).map(move |dz| (dx, dy, dz))))
        .map(|(dx, dy, dz)| [near[0] + dx, near[1] + dy, near[2] + dz])
        .find(|b| {
            let got = crate::painting::painting_box(facing, motive, *b).center();
            got.iter().zip(center).all(|(a, b)| (a - b).abs() < 1e-3)
        })?;
    Some(Painting::new(dimension, block, facing, motive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn painting_comes_back_on_the_same_block() {
        let motive = MOTIVES.iter().find(|m| m.name == "Pointer").unwrap();
        let painting = Painting::new(0, [502, -59, -1], crate::painting::WEST, motive);
        let c = painting_nbt(&painting, 1);
        assert_eq!(n::byte(&c, "Direction"), Some(1));
        let back = load_painting(&c, 0).unwrap();
        assert_eq!((back.block, back.facing), (painting.block, painting.facing));
        assert_eq!(back.motive.name, "Pointer");
    }
}
