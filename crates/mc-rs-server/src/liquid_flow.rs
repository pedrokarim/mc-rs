//! Écoulement des liquides (eau, lave) : port de PMMP `block/Liquid.php`, `Water.php`, `Lava.php` et
//! `block/utils/MinimumCostFlowCalculator.php`. Les mises à jour programmées et celles des voisins passent par
//! le moteur commun des blocs (`block/updater.rs`), qui appelle `nearby_block_change` et `scheduled_update`.
//!
//! Ce que PMMP code bloc par bloc vient ici des données de BDS (`block_liquid`) : un liquide coule dans un bloc
//! dont la réaction (`liquidReactionOnTouch`) n'est pas `BLOCKING` (le bloc est alors cassé, avec ses drops s'il
//! est `POPPED`), et une nouvelle source d'eau se forme au-dessus d'un bloc `isSolid`.
//!
//! États Bedrock : `water`/`flowing_water`/`lava`/`flowing_lava`, 16 états chacun rangés par `liquid_depth`
//! (déclin sur 3 bits, bit 3 = chute). BDS n'envoie que les formes `water` et `lava`, aussi pour un liquide
//! qui coule (mesuré par le banc de parité, suite `survie-liquides`) : l'écoulement écrit donc ces formes.
//!
//! Deux règles viennent de BDS, pas de PMMP, et sont aussi celles de Nukkit (`BlockLiquid::onUpdate`) : un
//! liquide qui tombe garde le déclin du liquide au-dessus de lui (`liquid_depth` = déclin + 8, 11 sous une eau
//! de déclin 3), et un seau vidé sur un liquide le pose sur la face cliquée, sans remplacer ce liquide.
//!
//! L'eau d'un bloc noyé (seconde couche) est une source qui coule comme une autre et que ses voisins voient
//! (Java `FlowingFluid`, mesuré sur BDS 1.26.66.1 : banc de parité, `survie-liquides/dalle-noyee` et
//! `dalle-videe`) ; le bloc lui-même ne se change jamais en liquide.
//!
//! Pace, holes, drying and mixes follow the BDS 1.26.70.3 records of the suites `liquides` and `liquides-nether`.
// shortcut: two updates of the same tick may run in another order than in BDS, which shows a passing depth in a few
// blocks where two flows meet (`liquides/eau-tombe-sur-lave`, `liquides-nether/eau-evaporee`); to revisit if a contraption
// depends on it. The current pushes items (`item_entities/motion.rs`), not the other entities.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::block::world::BlockWorld;
use crate::block_liquid::{self, LiquidReaction};
use crate::world::block_registry::BLOCKS;

/// Déclin maximal (PMMP `Liquid::MAX_DECAY`).
const MAX_DECAY: u8 = 7;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Water,
    Lava,
}

/// État d'un bloc de liquide.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Liquid {
    pub kind: Kind,
    pub still: bool,
    pub decay: u8,
    pub falling: bool,
}

struct Ids {
    water: u32,
    flowing_water: u32,
    lava: u32,
    flowing_lava: u32,
    obsidian: u32,
    cobblestone: u32,
    basalt: u32,
    soul_soil: u32,
    blue_ice: u32,
}

static IDS: LazyLock<Ids> = LazyLock::new(|| Ids {
    water: BLOCKS.get("minecraft:water"),
    flowing_water: BLOCKS.get("minecraft:flowing_water"),
    lava: BLOCKS.get("minecraft:lava"),
    flowing_lava: BLOCKS.get("minecraft:flowing_lava"),
    obsidian: BLOCKS.get("minecraft:obsidian"),
    cobblestone: BLOCKS.get("minecraft:cobblestone"),
    basalt: BLOCKS.get("minecraft:basalt"),
    soul_soil: BLOCKS.get("minecraft:soul_soil"),
    blue_ice: BLOCKS.get("minecraft:blue_ice"),
});

impl Liquid {
    /// Liquide d'un runtime ID, `None` si ce n'est pas un liquide.
    pub fn from_id(id: u32) -> Option<Self> {
        let ids = &*IDS;
        [
            (ids.water, Kind::Water, true),
            (ids.flowing_water, Kind::Water, false),
            (ids.lava, Kind::Lava, true),
            (ids.flowing_lava, Kind::Lava, false),
        ]
        .into_iter()
        .find(|&(first, _, _)| (first..first + 16).contains(&id))
        .map(|(first, kind, still)| {
            let depth = id - first;
            Liquid {
                kind,
                still,
                decay: (depth & 7) as u8,
                falling: depth & 8 != 0,
            }
        })
    }

    pub fn id(self) -> u32 {
        let ids = &*IDS;
        let first = match (self.kind, self.still) {
            (Kind::Water, true) => ids.water,
            (Kind::Water, false) => ids.flowing_water,
            (Kind::Lava, true) => ids.lava,
            (Kind::Lava, false) => ids.flowing_lava,
        };
        first + self.decay as u32 + if self.falling { 8 } else { 0 }
    }

    /// PMMP `isSource`.
    pub fn is_source(self) -> bool {
        !self.falling && self.decay == 0
    }

    /// Liquide écrit par l'écoulement, le seau ou le distributeur : forme `water` ou `lava` (celle qu'envoie
    /// BDS), avec ce déclin et cette chute. Un liquide qui tombe garde son déclin (BDS, Nukkit
    /// `newDecay = topFlowDecay | 0x08`).
    pub fn new(kind: Kind, decay: u8, falling: bool) -> Self {
        Liquid {
            kind,
            still: true,
            decay,
            falling,
        }
    }
}

/// Horizontal faces in the order BDS 1.26.70.3 writes them: west, east, north, south. The order decides which of two
/// flows of the same tick fills a block first (`liquides/eau-tombe-sur-lave`).
const HORIZONTAL: [[i32; 3]; 4] = [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]];

/// Face opposée (indice dans `HORIZONTAL`).
fn opposite(face: usize) -> usize {
    face ^ 1
}

fn add(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

/// Dimension du Nether : la lave y coule plus vite et plus loin.
fn is_nether(w: &BlockWorld) -> bool {
    w.dimension() == 1
}

/// PMMP `tickRate` : eau 5, lave 30 (10 dans le Nether).
fn tick_rate(w: &BlockWorld, kind: Kind) -> u64 {
    match kind {
        Kind::Water => 5,
        Kind::Lava if is_nether(w) => 10,
        Kind::Lava => 30,
    }
}

/// PMMP `getFlowDecayPerBlock` : eau 1, lave 2 (1 dans le Nether).
fn decay_per_block(w: &BlockWorld, kind: Kind) -> u8 {
    match kind {
        Kind::Lava if !is_nether(w) => 2,
        _ => 1,
    }
}

/// Bloc à une position, `None` hors du monde ou dans un chunk non chargé (l'eau n'y entre pas).
fn get(w: &BlockWorld, p: [i32; 3]) -> Option<u32> {
    w.is_loaded(p).then(|| w.get(p))
}

/// Liquide d'une position : le bloc lui-même, sinon l'eau de sa seconde couche (bloc noyé).
fn liquid_at(w: &BlockWorld, p: [i32; 3]) -> Option<Liquid> {
    let id = get(w, p)?;
    Liquid::from_id(id).or_else(|| Liquid::from_id(w.get_liquid(p)))
}

/// Vrai si la position porte un liquide dans sa seconde couche sous un bloc qui n'en est pas un (bloc noyé).
pub fn is_waterlogged(w: &BlockWorld, p: [i32; 3]) -> bool {
    get(w, p).is_some_and(|id| Liquid::from_id(id).is_none())
        && Liquid::from_id(w.get_liquid(p)).is_some()
}

/// PMMP `Liquid::onNearbyBlockChange`. `early`: ticks taken off the delay (`BlockUpdates::flow_origin`).
///
/// Water placed by a command flows in the Nether as anywhere else (BDS 1.26.70.3, `liquides-nether/eau-evaporee`); only
/// a bucket evaporates (`connection/buckets.rs`).
pub fn nearby_block_change(w: &mut BlockWorld, pos: [i32; 3], early: u64) {
    let Some(liquid) = liquid_at(w, pos) else {
        return;
    };
    if !check_for_harden(w, pos, liquid) {
        let delay = tick_rate(w, liquid.kind) - early;
        w.schedule_liquid(pos, delay);
    }
}

/// Water crosses the blocks of `NoReaction` that can hold it (lever, tripwire, repeater): it runs in their second layer
/// and the block stays (BDS 1.26.70.3, `liquides/casse-eau`). Lava replaces them.
fn water_crosses(id: u32) -> bool {
    id != BLOCKS.air
        && Liquid::from_id(id).is_none()
        && block_liquid::liquid_reaction(id) == LiquidReaction::NoReaction
        && block_liquid::can_contain_liquid(id)
}

/// Writes the liquid of `pos` where it is: the block itself, or the second layer of the block that holds it.
fn write(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if is_waterlogged(w, pos) {
        w.set_liquid(pos, id);
    } else {
        w.set(pos, id);
    }
}

/// PMMP `canBeFlowedInto`, d'après BDS : tout bloc qui n'arrête pas les liquides.
fn can_be_flowed_into(id: u32) -> bool {
    block_liquid::liquid_reaction(id) != LiquidReaction::Blocking
}

/// PMMP `Liquid::canFlowInto`.
fn can_flow_into(w: &BlockWorld, p: [i32; 3]) -> bool {
    get(w, p).is_some_and(|id| {
        can_be_flowed_into(id)
            && !Liquid::from_id(id).is_some_and(Liquid::is_source)
            // A bubble column is a water source.
            && !crate::block::families::bubble::is_column(id)
    })
}

/// PMMP `Liquid::onScheduledUpdate`.
pub fn scheduled_update(w: &mut BlockWorld, pos: [i32; 3]) {
    let Some(mut this) = liquid_at(w, pos) else {
        return;
    };
    let kind = this.kind;
    let multiplier = decay_per_block(w, kind);
    let [x, y, z] = pos;

    if !this.is_source() {
        let mut adjacent_sources = 0;
        let mut smallest = -100i32;
        for offset in HORIZONTAL {
            // PMMP `getSmallestFlowDecay`.
            let Some(l) = liquid_at(w, add(pos, offset)) else {
                continue;
            };
            if l.kind != kind {
                continue;
            }
            let mut block_decay = l.decay as i32;
            if l.is_source() {
                adjacent_sources += 1;
            } else if l.falling {
                block_decay = 0;
            }
            smallest = if smallest >= 0 && block_decay >= smallest {
                smallest
            } else {
                block_decay
            };
        }

        let mut new_decay = smallest + multiplier as i32;
        let mut falling = false;
        if new_decay > MAX_DECAY as i32 || smallest < 0 {
            new_decay = -1;
        }
        // Liquide au-dessus : chute, avec le déclin de ce liquide (Nukkit `topFlowDecay | 0x08`).
        if let Some(above) = liquid_at(w, [x, y + 1, z]).filter(|l| l.kind == kind) {
            new_decay = above.decay as i32;
            falling = true;
        }
        // Water: a source forms between two sources, over a source or a block that stops liquids (a slab too, BDS
        // 1.26.70.3, `liquides/source-infinie`).
        if kind == Kind::Water && adjacent_sources >= 2 {
            let below = get(w, [x, y - 1, z]);
            let solid =
                below.is_some_and(|id| block_liquid::is_solid(id) || !can_be_flowed_into(id));
            let source =
                liquid_at(w, [x, y - 1, z]).is_some_and(|l| l.kind == kind && l.is_source());
            if solid || source {
                new_decay = 0;
                falling = false;
            }
        }

        if falling != this.falling || new_decay != this.decay as i32 {
            if !falling && new_decay < 0 {
                write(w, pos, BLOCKS.air);
                return;
            }
            this = Liquid::new(kind, new_decay.max(0) as u8, falling);
            write(w, pos, this.id());
        }
    }

    let below = [x, y - 1, z];
    let flowed_down = flow_into_block(w, below, this, this.decay, true);

    // Java `FlowingFluid::spread`, que suit BDS 1.26.66.1 : un liquide qui a pu couler vers le bas ne s'étale pas
    // (sauf entouré d'au moins trois sources) ; une source de lave versée au-dessus du vide tombe d'abord, et ne
    // s'étale qu'une fois la colonne en place (banc de parité, `survie-liquides/pierre`). PMMP étale toujours une
    // source.
    let spread = if flowed_down {
        adjacent_source_count(w, pos, kind) >= 3
    } else {
        let below_open = get(w, below).is_some_and(can_be_flowed_into);
        this.is_source() || !below_open
    };
    if spread {
        let adjacent_decay = if this.falling {
            1 // un liquide qui tombe se comporte comme une source
        } else {
            this.decay + multiplier
        };
        if adjacent_decay <= MAX_DECAY {
            for face in optimal_flow_directions(w, pos, multiplier) {
                flow_into_block(w, add(pos, HORIZONTAL[face]), this, adjacent_decay, false);
            }
        }
    }

    check_for_harden(w, pos, this);
}

/// PMMP `Liquid::flowIntoBlock` (et `Lava::flowIntoBlock` : la lave change l'eau en pierre, grésillement au
/// bloc d'eau) ; vrai si le bloc visé a changé.
fn flow_into_block(
    w: &mut BlockWorld,
    target: [i32; 3],
    this: Liquid,
    decay: u8,
    falling: bool,
) -> bool {
    let Some(id) = get(w, target) else {
        return false;
    };
    let target_liquid = Liquid::from_id(id);
    if this.kind == Kind::Lava && target_liquid.is_some_and(|l| l.kind == Kind::Water) {
        w.set(target, BLOCKS.stone);
        fizz(w, target);
        return true;
    }
    if !can_flow_into(w, target) || target_liquid.is_some() {
        return false;
    }
    let flow = Liquid::new(this.kind, decay, falling);
    if this.kind == Kind::Water && water_crosses(id) {
        if is_waterlogged(w, target) {
            return false;
        }
        w.set_liquid(target, flow.id());
        return true;
    }
    if this.kind == Kind::Lava {
        // Lava that reaches water, or the blue ice over soul soil, only shows as the block it turns into, sent twice
        // (`liquides/lave-sur-eau`, `liquides/basalte`).
        if let Some(solid) = hardened(w, target, flow) {
            w.set(target, solid);
            w.resend(target, None);
            fizz(w, target);
            return true;
        }
        // Lava leaves no item of the block it covers, only the sizzle (BDS 1.26.70.3, `liquides/casse-lave`).
        if id != BLOCKS.air {
            fizz(w, target);
        }
    }
    // Bloc `POPPED` : cassé avec ses drops (PMMP `World::useBreakOn` sans joueur), `BROKEN` : détruit.
    if this.kind == Kind::Water
        && id != BLOCKS.air
        && block_liquid::liquid_reaction(id) == LiquidReaction::Popped
    {
        for drop in crate::block::tiles::drop_stacks(
            w.block_entity(target),
            id,
            &crate::block_break::HeldTool::hand(),
            &mut rand::thread_rng(),
        ) {
            w.drop_item(crate::block::world::center(target), drop);
        }
    }
    w.set(target, flow.id());
    true
}

/// Java `FlowingFluid::sourceNeighborCount` : sources du même liquide sur les quatre côtés.
fn adjacent_source_count(w: &BlockWorld, pos: [i32; 3], kind: Kind) -> usize {
    HORIZONTAL
        .iter()
        .filter(|&&d| liquid_at(w, add(pos, d)).is_some_and(|l| l.kind == kind && l.is_source()))
        .count()
}

/// PMMP `Lava::checkForHarden`: what lava turns into where it is. Touched by water on a side or above, a source becomes
/// obsidian and any flowing lava cobblestone, whatever its depth (BDS 1.26.70.3, `liquides/eau-sur-lave`); over soul soil
/// beside blue ice, it becomes basalt.
fn hardened(w: &BlockWorld, pos: [i32; 3], this: Liquid) -> Option<u32> {
    if this.kind != Kind::Lava || this.falling {
        return None;
    }
    let ids = &*IDS;
    let sides = [[0, 1, 0], [-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]]
        .map(|offset| get(w, add(pos, offset)));
    let touches_water = sides.iter().any(|&b| {
        b.and_then(Liquid::from_id)
            .is_some_and(|l| l.kind == Kind::Water)
    });
    if touches_water {
        return Some(if this.decay == 0 {
            ids.obsidian
        } else {
            ids.cobblestone
        });
    }
    let on_soul_soil = get(w, add(pos, [0, -1, 0])) == Some(ids.soul_soil);
    (on_soul_soil && sides.contains(&Some(ids.blue_ice))).then_some(ids.basalt)
}

/// Hardens the lava of `pos` if something makes it; BDS sizzles for the basalt too (`liquides/basalte`).
fn check_for_harden(w: &mut BlockWorld, pos: [i32; 3], this: Liquid) -> bool {
    let Some(solid) = hardened(w, pos, this) else {
        return false;
    };
    w.set(pos, solid);
    fizz(w, pos);
    true
}

/// PMMP `Liquid::liquidCollide` : `FizzSound` au centre du bloc de lave, hauteur 2,6 ± 0,8 (BDS envoie le même
/// `LevelEvent`, `survie-liquides/obsidienne`).
fn fizz(w: &mut BlockWorld, pos: [i32; 3]) {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let pitch = 2.6 + (rng.gen::<f32>() - rng.gen::<f32>()) * 0.8;
    w.level_event(
        mc_rs_proto::packets::world::LevelEvent::SOUND_FIZZ,
        crate::block::world::center(pos),
        (pitch * 1000.0) as i32,
    );
}

/// PMMP `MinimumCostFlowCalculator::getOptimalFlowDirections` : faces (indices de `HORIZONTAL`) qui mènent au
/// plus court vers un trou où le liquide peut tomber.
fn optimal_flow_directions(w: &BlockWorld, origin: [i32; 3], decay_per_block: u8) -> Vec<usize> {
    let mut visited: HashMap<[i32; 3], FlowStatus> = HashMap::new();
    let mut cost = [1000i32; 4];
    let mut max_cost = 4 / decay_per_block as i32;
    for face in 0..4 {
        let p = add(origin, HORIZONTAL[face]);
        if !can_flow_into(w, p) {
            visited.insert(p, FlowStatus::Blocked);
        } else if get(w, add(p, [0, -1, 0])).is_some_and(can_be_flowed_into) {
            visited.insert(p, FlowStatus::CanFlowDown);
            cost[face] = 0;
            max_cost = 0;
        } else if max_cost > 0 {
            visited.insert(p, FlowStatus::CanFlow);
            let o = opposite(face);
            cost[face] = flow_cost(w, &mut visited, p, 1, max_cost, o, o);
            max_cost = max_cost.min(cost[face]);
        }
    }
    let min = *cost.iter().min().unwrap();
    (0..4).filter(|&f| cost[f] == min).collect()
}

/// PMMP `MinimumCostFlowCalculator::calculateFlowCost`.
fn flow_cost(
    w: &BlockWorld,
    visited: &mut HashMap<[i32; 3], FlowStatus>,
    p: [i32; 3],
    accumulated: i32,
    max_cost: i32,
    origin_opposite: usize,
    last_opposite: usize,
) -> i32 {
    let mut cost = 1000;
    for (face, &offset) in HORIZONTAL.iter().enumerate() {
        if face == origin_opposite || face == last_opposite {
            continue;
        }
        let q = add(p, offset);
        let status = match visited.get(&q) {
            Some(&s) => s,
            None => {
                let s = if !can_flow_into(w, q) {
                    FlowStatus::Blocked
                } else if get(w, add(q, [0, -1, 0])).is_some_and(can_be_flowed_into) {
                    FlowStatus::CanFlowDown
                } else {
                    FlowStatus::CanFlow
                };
                visited.insert(q, s);
                s
            }
        };
        match status {
            FlowStatus::Blocked => continue,
            FlowStatus::CanFlowDown => return accumulated,
            FlowStatus::CanFlow => {}
        }
        if accumulated >= max_cost {
            continue;
        }
        let real = flow_cost(
            w,
            visited,
            q,
            accumulated + 1,
            max_cost,
            origin_opposite,
            opposite(face),
        );
        cost = cost.min(real);
    }
    cost
}

#[derive(Clone, Copy)]
enum FlowStatus {
    CanFlowDown,
    CanFlow,
    Blocked,
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::block::testing::{flat_cache, ground, run};

    #[test]
    fn states_round_trip() {
        for id in [
            IDS.water,
            IDS.flowing_water + 9,
            IDS.lava + 3,
            IDS.flowing_lava + 15,
        ] {
            assert_eq!(Liquid::from_id(id).unwrap().id(), id);
        }
        assert!(Liquid::from_id(BLOCKS.stone).is_none());
        let l = Liquid::from_id(IDS.flowing_water + 8 + 2).unwrap();
        assert!(l.falling && l.decay == 2 && !l.still);
    }

    /// Une source d'eau posée sur le sol s'étale sur 7 blocs, avec un déclin croissant, puis s'arrête.
    #[test]
    fn water_spreads_seven_blocks_on_flat_ground() {
        let mut cache = flat_cache("spread");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, IDS.water);
        run(&mut cache, 200);
        for d in 1..=7 {
            let l = Liquid::from_id(cache.get_block(d, y, 0))
                .unwrap_or_else(|| panic!("pas d'eau à {d}"));
            assert_eq!(l.decay, d as u8, "déclin à {d}");
        }
        assert_eq!(cache.get_block(8, y, 0), BLOCKS.air);
        assert_eq!(
            cache.block_updates.pending(),
            0,
            "l'écoulement doit se stabiliser"
        );
    }

    /// Bloc noyé : l'eau de sa seconde couche s'étale comme une source, le bloc reste ; reprise, l'eau sèche.
    #[test]
    fn waterlogged_block_spreads_and_dries() {
        let mut cache = flat_cache("waterlogged");
        let y = ground(&mut cache);
        let slab = BLOCKS.get("minecraft:oak_slab");
        cache.set_block(0, y, 0, slab);
        crate::block::world::BlockWorld::new(&mut cache).set_liquid([0, y, 0], IDS.water);
        run(&mut cache, 200);
        assert_eq!(cache.get_block(0, y, 0), slab);
        for d in 1..=7 {
            let l = Liquid::from_id(cache.get_block(d, y, 0))
                .unwrap_or_else(|| panic!("pas d'eau à {d}"));
            assert_eq!(l.decay, d as u8, "déclin à {d}");
        }
        crate::block::world::BlockWorld::new(&mut cache).set_liquid([0, y, 0], BLOCKS.air);
        run(&mut cache, 400);
        assert_eq!(cache.get_block(0, y, 0), slab);
        for d in 1..=8 {
            assert_eq!(cache.get_block(d, y, 0), BLOCKS.air, "eau restante à {d}");
        }
    }

    /// Retirer la source : l'eau qui coulait disparaît.
    #[test]
    fn water_dries_when_source_removed() {
        let mut cache = flat_cache("dry");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, IDS.water);
        run(&mut cache, 200);
        cache.set_block(0, y, 0, BLOCKS.air);
        run(&mut cache, 400);
        for d in 0..=8 {
            assert_eq!(cache.get_block(d, y, 0), BLOCKS.air, "eau restante à {d}");
        }
    }

    /// Deux sources séparées d'un bloc : une nouvelle source se forme entre elles (eau infinie).
    #[test]
    fn two_sources_form_a_third() {
        let mut cache = flat_cache("infinite");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, IDS.water);
        cache.set_block(2, y, 0, IDS.water);
        run(&mut cache, 100);
        assert!(Liquid::from_id(cache.get_block(1, y, 0))
            .unwrap()
            .is_source());
    }

    /// L'eau ne coule que vers le trou le plus proche (chemin de moindre coût), puis y tombe.
    #[test]
    fn water_flows_toward_hole_and_falls() {
        let mut cache = flat_cache("fall");
        let y = ground(&mut cache);
        cache.set_block(3, y - 1, 0, BLOCKS.air);
        cache.set_block(0, y, 0, IDS.water);
        run(&mut cache, 300);
        let fallen = Liquid::from_id(cache.get_block(3, y - 1, 0)).expect("eau dans le trou");
        assert!(fallen.falling);
        // BDS : l'eau qui tombe garde le déclin de celle du dessus (3 au bord du trou), forme `water`.
        assert_eq!(fallen.decay, 3);
        assert!(fallen.still, "BDS n'envoie que la forme water");
        assert_eq!(
            cache.get_block(-1, y, 0),
            BLOCKS.air,
            "l'eau ne part pas à l'opposé du trou"
        );
    }

    /// Source de lave au-dessus du vide : elle tombe d'abord, sans s'étaler (Java, BDS), puis s'étale une fois la
    /// colonne en place ; la lave qui tombe dans l'eau en fait de la pierre.
    #[test]
    fn lava_source_falls_before_spreading() {
        let mut cache = flat_cache("lava-fall");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, IDS.water);
        cache.set_block(0, y + 1, 0, IDS.lava);
        run(&mut cache, 31);
        assert!(Liquid::from_id(cache.get_block(0, y, 0)).is_some_and(|l| l.falling));
        assert_eq!(
            cache.get_block(1, y + 1, 0),
            BLOCKS.air,
            "pas encore étalée"
        );
        run(&mut cache, 30);
        assert_eq!(cache.get_block(0, y - 1, 0), BLOCKS.stone);
        assert!(Liquid::from_id(cache.get_block(1, y + 1, 0)).is_some());
    }

    /// Une source de lave touchée par l'eau devient de l'obsidienne.
    #[test]
    fn water_hardens_lava_source_into_obsidian() {
        let mut cache = flat_cache("harden");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, IDS.water);
        cache.set_block(0, y, 5, IDS.lava);
        run(&mut cache, 300);
        assert_eq!(cache.get_block(0, y, 5), IDS.obsidian);
    }

    /// L'eau casse une torche (bloc `POPPED`) et la signale pour ses drops ; elle n'entre pas dans la pierre.
    #[test]
    fn water_pops_torch_and_stops_at_stone() {
        let mut cache = flat_cache("pop");
        let y = ground(&mut cache);
        let torch = BLOCKS.get("minecraft:torch");
        cache.set_block(2, y, 0, torch);
        cache.set_block(-1, y, 0, BLOCKS.stone);
        cache.set_block(0, y, 0, IDS.water);
        let mut drops = Vec::new();
        for _ in 0..100 {
            run(&mut cache, 1);
            drops.extend(cache.block_updates.take_effects().drops);
        }
        let torch_item = crate::item_registry::network_id("minecraft:torch");
        assert!(drops
            .iter()
            .any(|(pos, item)| *pos == [2.5, y as f32 + 0.5, 0.5] && Some(item.id) == torch_item));
        assert!(Liquid::from_id(cache.get_block(2, y, 0)).is_some());
        assert_eq!(cache.get_block(-1, y, 0), BLOCKS.stone);
    }
}

#[cfg(test)]
mod record_tests;
