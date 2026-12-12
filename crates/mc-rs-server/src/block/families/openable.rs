//! Portes, trappes et portillons : PMMP `Door`, `Trapdoor`, `FenceGate`, encodés comme
//! `BlockStateSerializerHelper::encodeDoor` / `encodeTrapdoor` / `encodeFenceGate`.
//!
//! Écart volontaire avec PMMP : les portes et trappes en fer ne s'ouvrent pas à la main (vanilla ; PMMP les
//! enregistre comme des portes ordinaires). Sons : `door.open` / `door.close`, `trapdoor.*`, `fence_gate.*`
//! avec le runtime ID du bloc, comme dragonfly (PMMP envoie l'ancien `LevelEvent::SOUND_DOOR`).
//!
//! Porte comparée à BDS 1.26.66.1 (scénario `bds-capture blocks`) : mêmes états à la pose (direction, charnière,
//! moitiés) ; l'ouverture n'est écrite que dans la moitié basse et le son porte l'état de cette moitié avant le
//! clic.
//!
//! Redstone : les trois s'ouvrent sur un front montant de puissance et se ferment sur un front descendant
//! (`redstone::consumers::power_front`), fer compris ; un front ne change rien si l'état est déjà le bon, et une
//! porte ouverte à la main reste ouverte tant que la puissance ne change pas.

use super::{adjacent_support, player_facing};
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction};
use crate::block::facing::{self, Facing};
use crate::block::physics;
use crate::block::redstone::consumers::power_front;
use crate::block::state;
use crate::block::world::BlockWorld;

/// Autre moitié d'une porte : position et état.
type OtherHalf = Option<([i32; 3], u32)>;

const CARDINAL: &str = "minecraft:cardinal_direction";

fn is_iron(id: u32) -> bool {
    matches!(state::short_name(id), "iron_door" | "iron_trapdoor")
}

// ---------------------------------------------------------------------------------------------- Portes

pub struct Door;

/// État d'une moitié de porte (PMMP `Door`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DoorState {
    pub facing: Facing,
    pub top: bool,
    pub hinge_right: bool,
    pub open: bool,
}

impl DoorState {
    /// PMMP `BlockStateDeserializerHelper::decodeDoor` : « a door facing "east" is actually facing north ».
    pub fn read(id: u32) -> Option<Self> {
        let cardinal = Facing::from_cardinal_name(state::get_str(id, CARDINAL)?)?;
        Some(DoorState {
            facing: cardinal.rotate_y(false),
            top: state::get_bool(id, "upper_block_bit")?,
            hinge_right: state::get_bool(id, "door_hinge_bit")?,
            open: state::get_bool(id, "open_bit")?,
        })
    }

    /// PMMP `encodeDoor` : direction tournée d'un quart de tour horaire.
    pub fn write(self, id: u32) -> Option<u32> {
        let id = state::with_str(id, CARDINAL, self.facing.rotate_y(true).cardinal_name()?)?;
        let id = state::with_bool(id, "upper_block_bit", self.top)?;
        let id = state::with_bool(id, "door_hinge_bit", self.hinge_right)?;
        state::with_bool(id, "open_bit", self.open)
    }
}

impl Door {
    /// PMMP `Door::canBeSupportedAt` : appui de bord sous le bloc.
    fn can_be_supported_at(w: &BlockWorld, pos: [i32; 3]) -> bool {
        adjacent_support(w, pos, Facing::Down).has_edge_support()
    }

    /// PMMP `readStateFromWorld` : la moitié haute prend direction et ouverture de la basse, la basse prend la
    /// charnière de la haute.
    fn merged(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<(DoorState, OtherHalf)> {
        let mut this = DoorState::read(id)?;
        let other_pos = if this.top {
            Facing::Down.side(pos)
        } else {
            Facing::Up.side(pos)
        };
        let other_id = w.get(other_pos);
        if !state::same_type(other_id, id) {
            return Some((this, None));
        }
        if let Some(other) = DoorState::read(other_id) {
            if this.top {
                this.facing = other.facing;
                this.open = other.open;
            } else {
                this.hinge_right = other.hinge_right;
            }
        }
        Some((this, Some((other_pos, other_id))))
    }
}

impl Door {
    /// Ouvre ou ferme la porte dont une moitié est en `pos`. Comme BDS 1.26.66.1 (relevé du bot) : l'ouverture est
    /// écrite dans la moitié basse seule, la haute garde `open_bit` 0 (PMMP l'écrit dans les deux, mais ne lit que
    /// la basse). Une porte alimentée réécrit en plus sa moitié haute (plus bas). Le son porte l'état de la moitié basse avant le changement.
    fn set_open(w: &mut BlockWorld, pos: [i32; 3], id: u32, open: bool) -> bool {
        let Some((door, other)) = Self::merged(w, pos, id) else {
            return false;
        };
        let (lower_pos, lower_id) = match other {
            Some(other) if door.top => other,
            _ => (pos, id),
        };
        let Some(mut lower) = DoorState::read(lower_id) else {
            return false;
        };
        lower.open = open;
        let Some(new_lower) = lower.write(lower_id) else {
            return false;
        };
        w.set(lower_pos, new_lower);
        let sound = if open { "door.open" } else { "door.close" };
        w.block_sound(sound, pos, lower_id);
        true
    }
}

impl Behavior for Door {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if ctx.face != Facing::Up {
            return false;
        }
        let up = Facing::Up.side(ctx.replace_pos);
        if !crate::block::behavior::can_be_replaced(w.get(up))
            || !Self::can_be_supported_at(w, ctx.replace_pos)
        {
            return false;
        }
        let Some(mut door) = DoorState::read(ctx.block) else {
            return false;
        };
        if let Some(facing) = player_facing(ctx) {
            door.facing = facing;
        }
        door.top = false;
        door.open = false;
        let next = w.get(door.facing.rotate_y(false).side(ctx.replace_pos));
        let next2 = w.get(door.facing.rotate_y(true).side(ctx.replace_pos));
        door.hinge_right = state::same_type(next, ctx.block)
            || (!physics::is_transparent(next2) && physics::is_transparent(next));
        let top = DoorState { top: true, ..door };
        match (door.write(ctx.block), top.write(ctx.block)) {
            (Some(bottom), Some(top)) => {
                tx.add(ctx.replace_pos, bottom).add(up, top);
                true
            }
            _ => false,
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        if is_iron(id) {
            return false;
        }
        let Some((door, _)) = Self::merged(w, pos, id) else {
            return false;
        };
        Self::set_open(w, pos, id, !door.open)
    }

    /// PMMP `getAffectedBlocks` : casser une moitié retire l'autre (sans ses drops).
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(door) = DoorState::read(id) {
            let other = if door.top {
                Facing::Down.side(pos)
            } else {
                Facing::Up.side(pos)
            };
            if state::same_type(w.get(other), id) {
                w.remove(other);
            }
        }
        w.remove(pos);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let below = w.get(Facing::Down.side(pos));
        let below_is_door = DoorState::read(below).is_some();
        if !Self::can_be_supported_at(w, pos) && !below_is_door {
            w.break_naturally(pos);
            return;
        }
        // Une porte est alimentée par l'une ou l'autre de ses moitiés ; le front est retenu sur la moitié basse.
        let Some((door, _)) = Self::merged(w, pos, id) else {
            return;
        };
        let lower = if door.top {
            Facing::Down.side(pos)
        } else {
            pos
        };
        if let Some(open) = power_front(w, lower, &[lower, Facing::Up.side(lower)]) {
            if open != door.open && Self::set_open(w, pos, id, open) {
                // Alimentée, la porte de BDS 1.26.70.3 réécrit aussi sa moitié haute dans le même paquet, avec
                // `open_bit` à l'état de la porte (banc de parité, `survie-redstone/porte-de-fer` et
                // `porte-de-fer-fermee` ; 1.26.66.1 la renvoyait inchangée). Ouverte à la main, rien ne revient
                // au joueur.
                let upper = Facing::Up.side(lower);
                let upper_id = w.get(upper);
                if let Some(mut top) = DoorState::read(upper_id).filter(|d| d.top) {
                    top.open = open;
                    let new_upper = top.write(upper_id).unwrap_or(upper_id);
                    w.set_without_update(upper, new_upper);
                }
            }
        }
    }
}

// --------------------------------------------------------------------------------------------- Trappes

pub struct Trapdoor;

impl Trapdoor {
    fn set_open(w: &mut BlockWorld, pos: [i32; 3], id: u32, open: bool) -> bool {
        let Some(new_id) = state::with_bool(id, "open_bit", open) else {
            return false;
        };
        w.set(pos, new_id);
        let sound = if open {
            "trapdoor.open"
        } else {
            "trapdoor.close"
        };
        w.block_sound(sound, pos, new_id);
        true
    }
}

impl Behavior for Trapdoor {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            let value = facing::five_minus_value(facing.opposite()).unwrap();
            id = state::with_int(id, "direction", value).unwrap_or(id);
        }
        let top = (ctx.click[1] > 0.5 && ctx.face != Facing::Up) || ctx.face == Facing::Down;
        id = state::with_bool(id, "upside_down_bit", top).unwrap_or(id);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        if is_iron(id) {
            return false;
        }
        Self::set_open(
            w,
            pos,
            id,
            !state::get_bool(id, "open_bit").unwrap_or(false),
        )
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(open) = power_front(w, pos, &[pos]) {
            if state::get_bool(id, "open_bit") != Some(open) {
                Self::set_open(w, pos, id, open);
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ Portillons

pub struct FenceGate;

impl FenceGate {
    fn facing(id: u32) -> Option<Facing> {
        Facing::from_cardinal_name(state::get_str(id, CARDINAL)?)
    }

    /// PMMP `checkInWall` : un muret d'un côté ou de l'autre.
    fn in_wall(w: &BlockWorld, pos: [i32; 3], facing: Facing) -> bool {
        [facing.rotate_y(false), facing.rotate_y(true)]
            .into_iter()
            .any(|side| state::has(w.get(side.side(pos)), "wall_post_bit"))
    }
}

impl Behavior for FenceGate {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(facing) = player_facing(ctx) {
            id = state::with_str(id, CARDINAL, facing.cardinal_name().unwrap()).unwrap_or(id);
        }
        let facing = Self::facing(id).unwrap_or(Facing::South);
        id = state::with_bool(id, "in_wall_bit", Self::in_wall(w, ctx.replace_pos, facing))
            .unwrap_or(id);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(facing) = Self::facing(id) else {
            return;
        };
        let in_wall = Self::in_wall(w, pos, facing);
        let mut id = id;
        if state::get_bool(id, "in_wall_bit") != Some(in_wall) {
            if let Some(new_id) = state::with_bool(id, "in_wall_bit", in_wall) {
                w.set(pos, new_id);
                id = new_id;
            }
        }
        // Vanilla `FenceGateBlock::neighborChanged` : ouvert ou fermé sur un front, sans changer de sens.
        if let Some(open) = power_front(w, pos, &[pos]) {
            if state::get_bool(id, "open_bit") != Some(open) {
                if let Some(new_id) = state::with_bool(id, "open_bit", open) {
                    w.set(pos, new_id);
                    let sound = if open {
                        "fence_gate.open"
                    } else {
                        "fence_gate.close"
                    };
                    w.block_sound(sound, pos, new_id);
                }
            }
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let open = !state::get_bool(id, "open_bit").unwrap_or(false);
        let Some(mut new_id) = state::with_bool(id, "open_bit", open) else {
            return false;
        };
        // PMMP : ouvert depuis l'autre côté, le portillon s'ouvre vers l'extérieur.
        if open {
            if let (Some(player), Some(facing)) = (ctx.player, Self::facing(id)) {
                let player_facing = facing::horizontal_facing_from_yaw(player.yaw);
                if player_facing == facing.opposite() {
                    new_id =
                        state::with_str(new_id, CARDINAL, player_facing.cardinal_name().unwrap())
                            .unwrap_or(new_id);
                }
            }
        }
        w.set(pos, new_id);
        let sound = if open {
            "fence_gate.open"
        } else {
            "fence_gate.close"
        };
        w.block_sound(sound, pos, new_id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_encoding_rotates_like_pmmp() {
        let door = state::default_state("wooden_door").unwrap();
        let s = DoorState {
            facing: Facing::North,
            top: false,
            hinge_right: true,
            open: false,
        };
        let id = s.write(door).unwrap();
        // « a door facing north is encoded as "east" ».
        assert_eq!(state::get_str(id, CARDINAL), Some("east"));
        assert_eq!(DoorState::read(id), Some(s));
    }

    use crate::block::testing::{block, flat_cache, ground, run, use_item};

    /// Yaw qui fait regarder le joueur vers le nord (PMMP `getHorizontalFacing` : [135, 225[).
    const NORTH: f32 = 180.0;

    #[test]
    fn oriented_door_places_two_halves_and_opens() {
        let mut cache = flat_cache("door");
        let y = ground(&mut cache);
        let floor = [0, y - 1, 0];
        use_item(
            &mut cache,
            "minecraft:wooden_door",
            floor,
            Facing::Up,
            [0.5, 1.0, 0.5],
            NORTH,
        );
        let bottom = block(&cache, [0, y, 0]);
        let top = block(&cache, [0, y + 1, 0]);
        assert_eq!(state::name(bottom), "minecraft:wooden_door");
        let b = DoorState::read(bottom).unwrap();
        let t = DoorState::read(top).unwrap();
        assert_eq!((b.facing, b.top, b.open), (Facing::North, false, false));
        assert!(t.top);
        // PMMP : « a door facing north is encoded as east ».
        assert_eq!(state::get_str(bottom, CARDINAL), Some("east"));

        // Ouvrir par la moitié haute : comme BDS, seule la moitié basse porte `open_bit`.
        let click_top = |cache: &mut crate::world::chunk_cache::ChunkCache| {
            use_item(
                cache,
                "minecraft:air",
                [0, y + 1, 0],
                Facing::South,
                [0.5; 3],
                NORTH,
            )
        };
        assert!(click_top(&mut cache).is_some());
        assert!(DoorState::read(block(&cache, [0, y, 0])).unwrap().open);
        assert!(!DoorState::read(block(&cache, [0, y + 1, 0])).unwrap().open);
        let effects = cache.block_updates.take_effects();
        assert!(!effects.packets.is_empty(), "son door.open attendu");
        // Le second clic sur la moitié haute lit l'ouverture dans la basse et referme.
        assert!(click_top(&mut cache).is_some());
        assert!(!DoorState::read(block(&cache, [0, y, 0])).unwrap().open);

        // Retirer le sol : la porte tombe (moitié basse sans appui, moitié haute avec elle).
        cache.set_block(0, y - 1, 0, crate::world::block_registry::BLOCKS.air);
        run(&mut cache, 2);
        assert_eq!(
            block(&cache, [0, y, 0]),
            crate::world::block_registry::BLOCKS.air
        );
        assert_eq!(
            block(&cache, [0, y + 1, 0]),
            crate::world::block_registry::BLOCKS.air
        );
    }

    #[test]
    fn iron_door_does_not_open_by_hand() {
        let mut cache = flat_cache("iron-door");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:iron_door",
            [0, y - 1, 0],
            Facing::Up,
            [0.5; 3],
            NORTH,
        );
        assert!(use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::South,
            [0.5; 3],
            NORTH
        )
        .is_none());
        assert!(!DoorState::read(block(&cache, [0, y, 0])).unwrap().open);
    }

    #[test]
    fn trapdoor_top_half_from_upper_click() {
        let mut cache = flat_cache("trapdoor");
        let y = ground(&mut cache);
        cache.set_block(1, y, 0, crate::world::block_registry::BLOCKS.stone);
        // Clic sur la face ouest du bloc de pierre, dans sa moitié haute.
        use_item(
            &mut cache,
            "minecraft:trapdoor",
            [1, y, 0],
            Facing::West,
            [0.0, 0.8, 0.5],
            270.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::name(id), "minecraft:trapdoor");
        assert_eq!(state::get_bool(id, "upside_down_bit"), Some(true));
        // Joueur tourné vers l'est (yaw 270) : trappe tournée vers l'ouest, valeur « 5 moins » 1.
        assert_eq!(state::get_int(id, "direction"), Some(1));
        use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            270.0,
        );
        assert_eq!(
            state::get_bool(block(&cache, [0, y, 0]), "open_bit"),
            Some(true)
        );
    }

    #[test]
    fn fence_gate_opens_away_from_player() {
        let mut cache = flat_cache("gate");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:fence_gate",
            [0, y - 1, 0],
            Facing::Up,
            [0.5; 3],
            NORTH,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::get_str(id, CARDINAL), Some("north"));
        // Ouvert depuis l'autre côté (joueur tourné vers le sud) : le portillon se retourne.
        use_item(
            &mut cache,
            "minecraft:air",
            [0, y, 0],
            Facing::North,
            [0.5; 3],
            0.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::get_bool(id, "open_bit"), Some(true));
        assert_eq!(state::get_str(id, CARDINAL), Some("south"));
    }
}
