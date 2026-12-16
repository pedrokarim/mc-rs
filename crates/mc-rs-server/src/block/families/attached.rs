//! Blocs qui tombent quand leur support disparaît, sans comportement plus précis : règles de
//! `block_attachment.rs` (plantes, torches, rails, tapis…), appliquées à la mise à jour des voisins comme PMMP
//! `onNearbyBlockChange` → `World::useBreakOn`. Torches et échelles ont leur propre pose et leur propre appui
//! (PMMP `Torch`, `Ladder`).

use super::adjacent_support;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::state;
use crate::block::support;
use crate::block::world::BlockWorld;
use crate::block_attachment;

pub struct Attached;

impl Behavior for Attached {
    /// PMMP `Flower::canBeSupportedAt` : une fleur ne se pose que sur de la terre ou de la boue.
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let below = w.side(ctx.replace_pos, Facing::Down);
        if support::is_flower(state::short_name(ctx.block))
            && !support::is_flower_soil(state::short_name(below))
        {
            return false;
        }
        tx.add(ctx.replace_pos, ctx.block);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(mut rule) = block_attachment::attachment_rule(state::name(id)) else {
            return;
        };
        // Pointe de dripstone posée debout : elle tient sur le bloc du dessous (BDS 1.26.70.3, pointe sur un bloc
        // de dripstone intacte au harnais `survie-regles/projectiles-cassent`).
        if state::short_name(id) == "pointed_dripstone" {
            // Une stalactite reste accrochée sans appui chez BDS 1.26.70.3, même quand le bloc du dessus change
            // (`appui/stalactite`, `appui/stalactite-appui`).
            if state::get_bool(id, "hanging") != Some(false) {
                return;
            }
            rule = block_attachment::AttachmentRule::NeedsBlockBelow;
        }
        let get = |x: i32, y: i32, z: i32| w.get([x, y, z]);
        if !block_attachment::check_support(&get, pos[0], pos[1], pos[2], rule) {
            w.break_naturally(pos);
        }
    }
}

/// Valeur de `torch_facing_direction` pour une torche tournée vers `facing` (PMMP `ValueMappings::torchFacing`,
/// directions horizontales inversées par le bogue MCPE-152036).
fn torch_value(facing: Facing) -> Option<&'static str> {
    Some(match facing {
        Facing::West => "east",
        Facing::South => "north",
        Facing::North => "south",
        Facing::East => "west",
        Facing::Up => "top",
        Facing::Down => return None,
    })
}

pub fn torch_facing(id: u32) -> Option<Facing> {
    Some(match state::get_str(id, "torch_facing_direction")? {
        "east" => Facing::West,
        "north" => Facing::South,
        "south" => Facing::North,
        "west" => Facing::East,
        // « unknown » : posée par un ancien format, tenue par le bloc du dessous comme PMMP.
        _ => Facing::Up,
    })
}

/// Torche concernée par la pose de `/setblock` relevée sur BDS 1.26.70.3 (ni de redstone, ni des âmes).
// shortcut: seule la torche sur un bloc plein est relevée (sans appui, elle tombe : `appui/torche`) ; torche sans
// direction contre un mur seulement, et torches de redstone et des âmes, à relever sur BDS
fn command_torch(id: u32) -> bool {
    let short = state::short_name(id);
    state::has(id, "torch_facing_direction") && !short.contains("redstone") && short != "soul_torch"
}

/// État posé par `/setblock` pour une torche sans direction (`unknown`) sur un bloc qui la tient : BDS la pose
/// tournée vers le haut (`echafaudage/piston-appui`, `joueur-casse-appui`).
pub fn command_torch_state(id: u32, below: u32) -> u32 {
    if !command_torch(id)
        || state::get_str(id, "torch_facing_direction") != Some("unknown")
        || !crate::block::physics::support(below, Facing::Up).has_center_support()
    {
        return id;
    }
    state::with_str(id, "torch_facing_direction", "top").unwrap_or(id)
}

/// Mise à jour d'une torche posée par `/setblock` sur un bloc qui la tient : BDS la renvoie une seconde fois dans
/// le tick de la pose. Renvoie `false` pour la mise à jour ordinaire (torche sans appui, qui tombe).
pub fn command_placed_torch(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> bool {
    let Some(facing) = torch_facing(id) else {
        return false;
    };
    if !command_torch(id) || facing != Facing::Up || !Torch::supported(w, pos, Facing::Down) {
        return false;
    }
    w.resend(pos, None);
    true
}

/// Torches (toutes couleurs, de redstone, sous-marine) : PMMP `Torch`.
pub struct Torch;

impl Torch {
    /// PMMP `Torch::canBeSupportedAt` : appui central dessous, face pleine sur les côtés.
    fn supported(w: &BlockWorld, pos: [i32; 3], toward: Facing) -> bool {
        let support = adjacent_support(w, pos, toward);
        if toward == Facing::Down {
            support.has_center_support()
        } else {
            support.is_full()
        }
    }
}

impl Behavior for Torch {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let facing = if ctx.face != Facing::Down
            && Self::supported(w, ctx.replace_pos, ctx.face.opposite())
        {
            ctx.face
        } else {
            let Some(side) = [
                Facing::South,
                Facing::West,
                Facing::North,
                Facing::East,
                Facing::Down,
            ]
            .into_iter()
            .find(|&side| Self::supported(w, ctx.replace_pos, side)) else {
                return false;
            };
            side.opposite()
        };
        let Some(id) = torch_value(facing)
            .and_then(|v| state::with_str(ctx.block, "torch_facing_direction", v))
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(facing) = torch_facing(id) {
            if !Self::supported(w, pos, facing.opposite()) {
                w.break_naturally(pos);
            }
        }
    }
}

/// PMMP `Ladder` : contre une face pleine, jamais au sol ni au plafond (`facing_direction`).
pub struct Ladder;

impl Behavior for Ladder {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !ctx.face.is_horizontal()
            || !adjacent_support(w, ctx.replace_pos, ctx.face.opposite()).is_full()
        {
            return false;
        }
        let Some(id) = state::with_int(ctx.block, "facing_direction", ctx.face.index() as i32)
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(facing) = state::get_int(id, "facing_direction").and_then(Facing::from_index)
        else {
            return;
        };
        if !adjacent_support(w, pos, facing.opposite()).is_full() {
            w.break_naturally(pos);
        }
    }
}

/// Corail vivant (tube, cerveau, bulle, feu, corne) : sans appui plein dessous, il tombe quatre ticks après le
/// changement d'un voisin (BDS 1.26.70.3, `appui/corail` : particule 202 ms après le bloc de lumière voisin).
pub struct CoralPlant;

/// Délai de la chute d'un corail sans appui, en ticks de jeu.
const CORAL_DROP_DELAY: u64 = 4;

impl CoralPlant {
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        adjacent_support(w, pos, Facing::Down).is_full()
    }
}

impl Behavior for CoralPlant {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.schedule(pos, CORAL_DROP_DELAY);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
    }
}

/// Bloc de corail vivant (PMMP `CoralBlock`) : sans eau sur une de ses faces, il meurt. BDS 1.26.70.3 le fait mourir
/// 45 ticks après sa pose, par `/setblock` comme par le joueur (`blocs-masse/coraux-1` et `coraux-3`, quatre mesures
/// entre 44,8 et 45,9 ticks) ; PMMP tire un délai entre 40 et 200 ticks.
// shortcut: délai relevé pour la pose seulement ; après le changement d'un voisin, il reste à mesurer sur BDS.
pub struct CoralBlock;

/// Délai de la mort d'un bloc de corail hors de l'eau, en ticks de jeu.
const CORAL_DEATH_DELAY: u64 = 45;

impl CoralBlock {
    /// PMMP `BaseCoral::isCoveredWithWater` : de l'eau sur une des six faces.
    pub(super) fn covered_with_water(w: &BlockWorld, pos: [i32; 3]) -> bool {
        Facing::ALL
            .into_iter()
            .any(|face| super::is_water(w.side(pos, face)))
    }
}

impl Behavior for CoralBlock {
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.schedule(pos, CORAL_DEATH_DELAY);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.schedule(pos, CORAL_DEATH_DELAY);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::covered_with_water(w, pos) {
            return;
        }
        let dead = format!("minecraft:dead_{}", state::short_name(id));
        if let Some(dead) = state::default_state(&dead) {
            w.set(pos, dead);
        }
    }
}

/// Bloc à faces multiples (lichen lumineux, veine de sculk, grappe de résine), `multi_face_direction_bits` : bit
/// `i` = face `Facing::from_index(i)`.
///
/// Relevé sur BDS 1.26.70.3 (`appui/lichen`, `veine-de-sculk`, `grappe-de-resine`, `lichen-appui`) : un tick
/// après le changement d'un voisin, BDS écrit, pour chaque face sans appui, l'état d'origine privé de cette seule
/// face, dans l'ordre haut, bas, ouest, nord, sud, est. Chaque écriture repart de l'état d'origine : un lichen à
/// six faces en l'air reçoit six états (61, 62, 47, 59, 55, 31) et garde le dernier, sans tomber.
pub struct MultiFace;

/// Ordre des faces retirées par BDS, en bits de `multi_face_direction_bits`.
const MULTI_FACE_ORDER: [i32; 6] = [1, 0, 4, 2, 3, 5];

impl Behavior for MultiFace {
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.schedule(pos, 1);
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(bits) = state::get_int(id, "multi_face_direction_bits") else {
            return;
        };
        for index in MULTI_FACE_ORDER {
            let bit = 1 << index;
            let Some(face) = Facing::from_index(index) else {
                continue;
            };
            if bits & bit == 0 || adjacent_support(w, pos, face).is_full() {
                continue;
            }
            // shortcut: un bloc réduit à sa dernière face sans appui n'a pas été relevé sur BDS ; il tombe ici
            // comme chez PMMP, à mesurer avec un lichen à une seule face.
            if bits & !bit == 0 {
                w.break_naturally(pos);
                return;
            }
            // Sans mise à jour du bloc lui-même : BDS ne recommence pas au tick suivant.
            if let Some(next) = state::with_int(id, "multi_face_direction_bits", bits & !bit) {
                w.set_without_update(pos, next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn torch_on_wall_then_falls_with_it() {
        let mut cache = flat_cache("torch");
        let y = ground(&mut cache);
        cache.set_block(1, y, 0, BLOCKS.stone);
        // Face ouest du bloc de pierre : torche tournée vers l'ouest, encodée « east ».
        use_item(
            &mut cache,
            "minecraft:torch",
            [1, y, 0],
            Facing::West,
            [0.0, 0.5, 0.5],
            0.0,
        );
        let id = block(&cache, [0, y, 0]);
        assert_eq!(state::get_str(id, "torch_facing_direction"), Some("east"));
        cache.set_block(1, y, 0, BLOCKS.air);
        run(&mut cache, 2);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        let drops = cache.block_updates.take_effects().drops;
        assert_eq!(drops.len(), 1);
    }

    #[test]
    fn torch_on_floor_is_top_and_ladder_needs_a_wall() {
        let mut cache = flat_cache("torch-floor");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:torch",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(
            state::get_str(block(&cache, [0, y, 0]), "torch_facing_direction"),
            Some("top")
        );
        use_item(
            &mut cache,
            "minecraft:ladder",
            [3, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        assert_eq!(block(&cache, [3, y, 0]), BLOCKS.air);
    }
}
