//! Lit : deux blocs, la tête et le pied, reliés par leur `direction` (sud, ouest, nord, est : la tête est du côté
//! où le lit regarde), et un block entity `Bed` sur chaque moitié, qui porte la couleur.
//!
//! Pose par commande relevée sur BDS 1.26.66.1 (`/setblock` et `/fill`, captures `bds_bedcmd` 1 à 5 de l'agent
//! mobs) : la tête au bloc visé quel que soit `head_piece_bit`, le pied derrière elle, écrit sur ce qui s'y
//! trouve, couleur 14 (rouge) sur les deux moitiés.
//!
//! Le lit de paille (`straw_bed`, direction en `minecraft:cardinal_direction`) a les mêmes deux moitiés, sans block
//! entity : BDS 1.26.70.3 pose les deux par `/setblock` et retire l'autre moitié au cassage (`blocs-masse`).

use mc_rs_nbt::NbtTag;

use crate::block::facing::Facing;
use crate::block::state;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;

/// Couleur d'un lit posé par commande (rouge), et d'un lit qui n'a pas de block entity.
pub const DEFAULT_COLOR: i8 = crate::dyes::DyeColor::Red as i8;

/// L'état est-il un lit (block entity de couleur) ?
pub fn is_bed(id: u32) -> bool {
    BLOCKS.name_for(id) == Some("minecraft:bed")
}

/// L'état est-il une moitié de lit, de couleur ou de paille ?
pub fn has_halves(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some("minecraft:bed" | "minecraft:straw_bed")
    )
}

/// Tête du lit (`head_piece_bit`).
pub fn is_head(id: u32) -> bool {
    state::get_bool(id, "head_piece_bit").unwrap_or(false)
}

/// Direction du lit : du pied vers la tête.
pub fn facing(id: u32) -> Option<Facing> {
    super::families::oriented::read_horizontal(id)
}

/// Position de l'autre moitié, d'après l'état de celle-ci, sans lire le monde.
pub fn other_half_pos(pos: [i32; 3], id: u32) -> Option<[i32; 3]> {
    if !has_halves(id) {
        return None;
    }
    let facing = facing(id)?;
    Some(if is_head(id) {
        facing.opposite().side(pos)
    } else {
        facing.side(pos)
    })
}

/// `other` est-il l'autre moitié du lit `id` : un lit de même direction, l'autre moitié (PMMP `getOtherHalf`).
pub fn pairs(id: u32, other: u32) -> bool {
    has_halves(id)
        && BLOCKS.name_for(id) == BLOCKS.name_for(other)
        && is_head(id) != is_head(other)
        && facing(id) == facing(other)
}

/// Les deux moitiés d'un lit posé par commande en `pos` : la tête au bloc visé, le pied en tête moins la
/// direction. `None` si `id` n'est pas un lit.
pub fn command_halves(pos: [i32; 3], id: u32) -> Option<[([i32; 3], u32); 2]> {
    if !has_halves(id) {
        return None;
    }
    let facing = facing(id)?;
    let head = state::with_bool(id, "head_piece_bit", true)?;
    let foot = state::with_bool(id, "head_piece_bit", false)?;
    Some([(pos, head), (facing.opposite().side(pos), foot)])
}

/// Block entity d'une moitié de lit, de couleur `color`.
pub fn block_entity(pos: [i32; 3], color: i8) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::Bed, pos);
    be.extra_nbt.insert("color".into(), NbtTag::Byte(color));
    be
}

/// Couleur d'un lit d'après son block entity, rouge sans lui.
pub fn color(be: Option<&BlockEntity>) -> i8 {
    match be
        .filter(|be| be.kind == BlockEntityKind::Bed)
        .and_then(|be| be.extra_nbt.get("color"))
    {
        Some(NbtTag::Byte(color)) => *color,
        _ => DEFAULT_COLOR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bed(direction: i32, head: bool) -> u32 {
        state::default_state("minecraft:bed")
            .and_then(|id| state::with_int(id, "direction", direction))
            .and_then(|id| state::with_bool(id, "head_piece_bit", head))
            .unwrap()
    }

    /// Relevé BDS : direction 0 en (0, -60, 6) donne la tête en z 6 et le pied en z 5 ; direction 1 (ouest) en
    /// (4, -60, 6) le pied en x 5 ; 2 (nord) en (8, -60, 6) le pied en z 7 ; 3 (est) en (12, -60, 6) le pied en
    /// x 11. `head_piece_bit` écrit ne change rien.
    #[test]
    fn command_halves_put_the_head_on_the_target_like_bds() {
        for (direction, pos, foot) in [
            (0, [0, -60, 6], [0, -60, 5]),
            (1, [4, -60, 6], [5, -60, 6]),
            (2, [8, -60, 6], [8, -60, 7]),
            (3, [12, -60, 6], [11, -60, 6]),
        ] {
            for written in [false, true] {
                let halves = command_halves(pos, bed(direction, written)).unwrap();
                assert_eq!(halves[0], (pos, bed(direction, true)), "{direction}");
                assert_eq!(halves[1], (foot, bed(direction, false)), "{direction}");
                assert_eq!(other_half_pos(pos, halves[0].1), Some(foot));
                assert_eq!(other_half_pos(foot, halves[1].1), Some(pos));
                assert!(pairs(halves[0].1, halves[1].1));
            }
        }
        assert!(!pairs(bed(0, true), bed(1, false)));
        assert!(command_halves([0, 0, 0], BLOCKS.air).is_none());
    }

    /// Relevé BDS 1.26.70.3 (`blocs-masse/divers-1`) : `/setblock -3 200 -1 straw_bed` pose la tête en z -1 et le
    /// pied en z -2, tous deux tournés vers le sud.
    #[test]
    fn straw_bed_gets_both_halves_like_bds() {
        let straw = state::default_state("minecraft:straw_bed").unwrap();
        let halves = command_halves([-3, 200, -1], straw).unwrap();
        assert_eq!(halves[0].0, [-3, 200, -1]);
        assert!(is_head(halves[0].1));
        assert_eq!(halves[1].0, [-3, 200, -2]);
        assert!(!is_head(halves[1].1));
        assert!(pairs(halves[0].1, halves[1].1));
        assert!(!is_bed(straw));
        assert!(!pairs(halves[0].1, bed(0, false)));
    }
}
