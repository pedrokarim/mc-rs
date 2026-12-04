//! Fil de redstone (`redstone_wire`) : puissance `redstone_signal` (0 à 15), branches `redstone_north`,
//! `redstone_east`, `redstone_south`, `redstone_west` (`none`, `side`, `up`, propriétés ajoutées en 1.26.60).
//!
//! Propagation d'Allay (`BlockRedstoneWireBaseComponentImpl::updateWireNetwork`) : tout le réseau relié est
//! recalculé d'un coup, depuis zéro, à partir des seules sources qui ne sont pas du fil (une boucle de fil ne
//! s'alimente pas elle-même), avec une perte d'un niveau par fil. Le fil monte sur le côté d'un bloc si rien ne
//! le recouvre, et descend le long d'un bloc qui n'est pas conducteur.
//!
//! Le fil alimente le bloc qui le porte et les blocs vers lesquels il pointe (puissance faible et forte, comme
//! vanilla) ; le fil voisin n'en tient pas compte (`skip_wire`).

use super::{components, emitted, is_conductor, is_wire, notify_around, MAX_POWER};
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use std::collections::{BinaryHeap, HashMap, VecDeque};

pub struct Wire;

const SIGNAL: &str = "redstone_signal";

/// Propriété de branche d'une direction horizontale.
fn side_key(face: Facing) -> &'static str {
    match face {
        Facing::North => "redstone_north",
        Facing::South => "redstone_south",
        Facing::West => "redstone_west",
        _ => "redstone_east",
    }
}

pub fn signal(id: u32) -> u8 {
    state::get_int(id, SIGNAL).unwrap_or(0) as u8
}

/// Vanilla `RedStoneWireBlock::canSurvive` : dessus plein du bloc du dessous, ou entonnoir.
fn supported_by(below: u32) -> bool {
    physics::support(below, Facing::Up).is_full() || state::short_name(below) == "hopper"
}

/// Branche du fil vers `face` (vanilla `getConnectingSide`) : `up` quand le fil monte sur le côté du voisin,
/// `side` quand il s'y relie à plat ou en descendant, `none` sinon.
fn connection(w: &BlockWorld, pos: [i32; 3], face: Facing, above_blocks: bool) -> &'static str {
    let next = face.side(pos);
    let next_id = w.get(next);
    if !above_blocks && supported_by(next_id) && is_wire(w.get(Facing::Up.side(next))) {
        return if physics::support(next_id, face.opposite()).is_full() {
            "up"
        } else {
            "side"
        };
    }
    if connects_to(next_id, face)
        || (!is_conductor(next_id) && is_wire(w.get(Facing::Down.side(next))))
    {
        "side"
    } else {
        "none"
    }
}

/// Le fil se relie au bloc voisin situé du côté `face` (vanilla `shouldConnectTo`) : fil, répéteur dans son axe,
/// observateur par sa sortie, toute autre source de puissance.
fn connects_to(id: u32, face: Facing) -> bool {
    if is_wire(id) {
        return true;
    }
    match state::short_name(id) {
        "unpowered_repeater" | "powered_repeater" => {
            super::diode::input_face(id).is_some_and(|input| input.axis() == face.axis())
        }
        "observer" => super::observer::observed_face(id) == Some(face),
        _ => components::is_signal_source(id),
    }
}

/// Branches des quatre côtés, dans l'ordre de `Facing::HORIZONTAL`. Un fil isolé est une croix, un fil relié
/// d'un seul côté une ligne (vanilla 1.16, sans le point que le joueur peut choisir en Java).
fn connections(w: &BlockWorld, pos: [i32; 3]) -> [&'static str; 4] {
    let above_blocks = is_conductor(w.get(Facing::Up.side(pos)));
    let mut sides = Facing::HORIZONTAL.map(|face| connection(w, pos, face, above_blocks));
    let connected: Vec<usize> = (0..4).filter(|&i| sides[i] != "none").collect();
    match connected.as_slice() {
        [] => sides = ["side"; 4],
        [i] => {
            let opposite = Facing::HORIZONTAL
                .iter()
                .position(|&f| f == Facing::HORIZONTAL[*i].opposite())
                .unwrap();
            sides[opposite] = "side";
        }
        _ => {}
    }
    sides
}

/// État du fil avec ses branches recalculées.
fn with_connections(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
    let mut out = id;
    for (face, value) in Facing::HORIZONTAL.into_iter().zip(connections(w, pos)) {
        out = state::with_str(out, side_key(face), value).unwrap_or(out);
    }
    out
}

/// Le fil pointe vers `face` : il y envoie sa puissance (Allay `isPointingTo`). Croix sans voisin, ligne quand
/// un seul côté est relié, sinon les côtés reliés.
fn is_pointing_to(w: &BlockWorld, pos: [i32; 3], face: Facing) -> bool {
    let above_blocks = is_conductor(w.get(Facing::Up.side(pos)));
    let mut connected = Facing::HORIZONTAL
        .into_iter()
        .filter(|&f| connection(w, pos, f, above_blocks) != "none");
    match (connected.next(), connected.next()) {
        (None, _) => true,
        (Some(only), None) => face.axis() == only.axis(),
        (Some(a), Some(b)) => a == face || b == face || connected.any(|f| f == face),
    }
}

/// Fils voisins possibles d'un fil (Allay `getConnectedWirePositions`) : à plat, en montant si rien ne recouvre
/// le fil, en descendant le long d'un bloc non conducteur.
fn linked_positions(w: &BlockWorld, pos: [i32; 3]) -> Vec<[i32; 3]> {
    let above_blocks = is_conductor(w.get(Facing::Up.side(pos)));
    let mut out = Vec::with_capacity(12);
    for face in Facing::HORIZONTAL {
        let next = face.side(pos);
        out.push(next);
        let next_id = w.get(next);
        if !above_blocks && supported_by(next_id) {
            out.push(Facing::Up.side(next));
        }
        if !is_conductor(next_id) {
            out.push(Facing::Down.side(next));
        }
    }
    out
}

/// Puissance qui arrive au fil hors du fil (Allay `calculateExternalPower`).
fn external_power(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let mut power = 0;
    for face in Facing::ALL {
        power = power.max(emitted(w, face.side(pos), face.opposite(), true));
        if power >= MAX_POWER {
            break;
        }
    }
    power
}

/// Recalcule le réseau de fil qui contient `start` et écrit les niveaux qui changent.
pub fn update_network(w: &mut BlockWorld, start: [i32; 3]) {
    if !is_wire(w.get(start)) {
        return;
    }
    // Réseau entier, anciens niveaux et sources extérieures.
    let mut old: HashMap<[i32; 3], u8> = HashMap::new();
    let mut links: HashMap<[i32; 3], Vec<[i32; 3]>> = HashMap::new();
    let mut queue = VecDeque::from([start]);
    old.insert(start, signal(w.get(start)));
    let mut sources: Vec<([i32; 3], u8)> = Vec::new();
    while let Some(pos) = queue.pop_front() {
        let external = external_power(w, pos);
        if external > 0 {
            sources.push((pos, external));
        }
        let mut wires = Vec::new();
        for next in linked_positions(w, pos) {
            let id = w.get(next);
            if !is_wire(id) {
                continue;
            }
            wires.push(next);
            if let std::collections::hash_map::Entry::Vacant(e) = old.entry(next) {
                e.insert(signal(id));
                queue.push_back(next);
            }
        }
        links.insert(pos, wires);
    }
    // Propagation depuis zéro, le plus fort d'abord, un niveau de moins par fil.
    let mut levels: HashMap<[i32; 3], u8> = old.keys().map(|&p| (p, 0)).collect();
    let mut heap = BinaryHeap::new();
    for (pos, power) in sources {
        if power > levels[&pos] {
            levels.insert(pos, power);
            heap.push((power, pos));
        }
    }
    while let Some((power, pos)) = heap.pop() {
        if levels[&pos] > power || power <= 1 {
            continue;
        }
        for &next in &links[&pos] {
            // Un lien n'existe que dans un sens quand le fil monte sur un bloc couvert : on suit les liens du
            // fil courant, comme Allay.
            if let Some(level) = levels.get_mut(&next) {
                if power - 1 > *level {
                    *level = power - 1;
                    heap.push((power - 1, next));
                }
            }
        }
    }
    // Écriture, puis mises à jour des voisins (et des voisins des blocs que le fil alimente).
    let mut changed: Vec<[i32; 3]> = levels
        .iter()
        .filter(|(pos, level)| old[*pos] != **level)
        .map(|(&pos, _)| pos)
        .collect();
    changed.sort_unstable();
    for &pos in &changed {
        let id = w.get(pos);
        if let Some(new_id) = state::with_int(id, SIGNAL, levels[&pos] as i32) {
            w.set(pos, new_id);
        }
    }
    for pos in changed {
        notify_around(w, pos);
    }
}

/// Un fil a disparu en `pos` : ses voisins et les fils en diagonale (hors de portée des mises à jour des
/// voisins) recalculent leur réseau (Allay `afterReplaced`).
pub fn on_removed(w: &mut BlockWorld, pos: [i32; 3]) {
    notify_around(w, pos);
    for face in Facing::HORIZONTAL {
        let next = face.side(pos);
        for y in [-1, 1] {
            let diagonal = [next[0], next[1] + y, next[2]];
            if is_wire(w.get(diagonal)) {
                update_network(w, diagonal);
            }
        }
    }
}

impl Behavior for Wire {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        crate::block::behavior::can_be_replaced(ctx.replace_id)
            && supported_by(w.get(Facing::Down.side(ctx.replace_pos)))
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let id = state::with_int(ctx.block, SIGNAL, 0).unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, with_connections(w, ctx.replace_pos, id));
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !supported_by(w.get(Facing::Down.side(pos))) {
            w.break_naturally(pos);
            return;
        }
        let shaped = with_connections(w, pos, id);
        if shaped != id {
            w.set_without_update(pos, shaped);
        }
        update_network(w, pos);
    }

    fn weak_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        let power = signal(id);
        if power == 0 {
            return 0;
        }
        match face {
            Facing::Down => power,
            Facing::Up => 0,
            _ if is_pointing_to(w, pos, face) => power,
            _ => 0,
        }
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        self.weak_power(w, pos, id, face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    fn wire_id() -> u32 {
        BLOCKS.get("minecraft:redstone_wire")
    }

    #[test]
    fn line_from_a_redstone_block_loses_one_level_per_wire() {
        let mut cache = flat_cache("wire-line");
        let y = ground(&mut cache);
        for x in 1..=16 {
            cache.set_block(x, y, 0, wire_id());
        }
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 1);
        for x in 1..=15 {
            assert_eq!(signal(block(&cache, [x, y, 0])), 16 - x as u8, "x = {x}");
        }
        assert_eq!(signal(block(&cache, [16, y, 0])), 0);
        // Ligne : branches est et ouest.
        let id = block(&cache, [5, y, 0]);
        assert_eq!(state::get_str(id, "redstone_east"), Some("side"));
        assert_eq!(state::get_str(id, "redstone_west"), Some("side"));
        assert_eq!(state::get_str(id, "redstone_north"), Some("none"));
        // Source retirée : tout le réseau s'éteint, sans boucle qui s'entretient.
        cache.set_block(0, y, 0, BLOCKS.air);
        run(&mut cache, 1);
        for x in 1..=16 {
            assert_eq!(signal(block(&cache, [x, y, 0])), 0, "x = {x}");
        }
    }

    #[test]
    fn wire_climbs_a_block_and_powers_the_block_it_points_into() {
        let mut cache = flat_cache("wire-climb");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:redstone_block"));
        cache.set_block(1, y, 0, wire_id());
        cache.set_block(2, y, 0, BLOCKS.stone);
        cache.set_block(2, y + 1, 0, wire_id());
        run(&mut cache, 1);
        assert_eq!(signal(block(&cache, [1, y, 0])), 15);
        assert_eq!(signal(block(&cache, [2, y + 1, 0])), 14);
        assert_eq!(
            state::get_str(block(&cache, [1, y, 0]), "redstone_east"),
            Some("up")
        );
        // Lampe contre le bloc de pierre, que le fil alimente en pointant dedans.
        cache.set_block(3, y, 0, BLOCKS.get("minecraft:redstone_lamp"));
        run(&mut cache, 1);
        assert_eq!(
            state::short_name(block(&cache, [3, y, 0])),
            "lit_redstone_lamp"
        );
    }
}
