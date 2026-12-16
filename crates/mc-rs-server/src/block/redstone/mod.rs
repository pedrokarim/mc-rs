//! Redstone : puissance des blocs, propagation dans le fil, composants (torches, répéteurs, comparateurs,
//! observateurs…) et récepteurs (lampes, portes, TNT, pistons…).
//!
//! PMMP n'a pas de redstone. Le modèle suit Allay (`block/component/redstone/`, `AllayDimension::getPowerAt`),
//! serveur Bedrock qui porte celui de vanilla : chaque bloc déclare sa puissance faible et forte vers chacune de
//! ses faces (`Behavior::weak_power`, `Behavior::strong_power`), un conducteur (bloc plein et solide) transmet la
//! puissance forte qu'il reçoit, et chaque composant réagit aux mises à jour de ses voisins
//! (`on_nearby_block_change`) et à ses mises à jour programmées (délais en ticks de jeu). Les durées et les
//! états sont relevés sur BDS 1.26.66.1 (`dev-docs/06-BLOCK-SYSTEM.md`, section Redstone).
//!
//! Convention des faces : `weak_power(w, pos, id, face)` est la puissance que le bloc en `pos` envoie au voisin
//! situé du côté `face` (Allay `getWeakPower(block, face)`).

pub mod components;
pub mod consumers;
pub mod diode;
pub mod dispenser;
pub mod hopper;
pub mod lectern;
pub mod observer;
pub mod piston;
pub mod rail;
pub mod sculk;
pub mod sources;
pub mod torch;
pub mod tripwire;
pub mod wire;

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use super::behavior::{self, Behavior};
use super::facing::Facing;
use super::physics;
use super::state;
use super::world::BlockWorld;
use crate::world::chunk_cache::ChunkCache;

/// Puissance maximale.
pub const MAX_POWER: u8 = 15;

/// État passager du moteur de redstone d'une dimension (non sauvegardé).
#[derive(Default)]
pub struct RedstoneState {
    /// Récepteurs sans propriété « alimenté » (portes, trappes, portillons, bloc de notes) vus alimentés à leur
    /// dernière mise à jour : seuls les fronts changent leur état, comme vanilla, sans refermer une porte ouverte
    /// à la main.
    pub powered: HashSet<[i32; 3]>,
    /// Torches : ticks des dernières extinctions forcées (fenêtre de 60 ticks).
    pub torch_offs: HashMap<[i32; 3], Vec<u64>>,
    /// Puissance des blocs cibles touchés (Bedrock n'a pas de propriété d'état pour elle).
    pub target_power: HashMap<[i32; 3], u8>,
    /// Vibrations des capteurs sculk, en route puis lues pendant la phase active (`sculk`).
    pub vibrations: HashMap<[i32; 3], sculk::Vibration>,
    /// Boîtes des entités de la dimension, relevées par la boucle principale avant chaque tick (plaques de
    /// pression, fil de déclenchement, rail détecteur).
    pub entities: Vec<sources::EntityBox>,
    /// Joueurs qui regardent chaque conteneur ouvert (puissance du coffre piégé).
    pub viewers: HashMap<[i32; 3], u32>,
    /// Producteurs dont la sortie a changé, avec le tick de l'évaluation du circuit où leurs voisins le verront
    /// ([`notify_source`]).
    pub deferred: Vec<([i32; 3], u64)>,
    /// Producteurs changés dans ce tick : leurs voisins ne sont pas mis à jour tout de suite, ils le seront à
    /// l'évaluation du circuit (vidé en fin de tick).
    pub quiet: HashSet<[i32; 3]>,
    /// Vrai pendant l'évaluation du circuit qui suit un changement de producteur.
    pub in_eval: bool,
}

/// Comportements de redstone de la palette (`short` : nom sans `minecraft:`).
pub fn behavior_for(short: &str, id: u32) -> Option<&'static dyn Behavior> {
    if let Some(b) = components::behavior_for(short, id) {
        return Some(b);
    }
    None
}

// ------------------------------------------------------------------------------------------- Conducteurs

static CONDUCTORS: LazyLock<Vec<bool>> = LazyLock::new(|| {
    (0..state::state_count())
        .map(|id| {
            let short = state::short_name(id);
            (physics::is_material_solid(id)
                && physics::is_full_cube(id)
                && !NON_CONDUCTORS.contains(&short)
                && !short.ends_with("copper_bulb"))
                || short.ends_with("shulker_box")
                || CONDUCTORS_WITHOUT_FULL_COLLISION.contains(&short)
        })
        .collect()
});

/// Blocs dont la collision n'est pas un cube plein et qui conduisent pourtant, relevés sur BDS 1.26.66.1 (lampe
/// allumée derrière eux par un répéteur, scénario `redstone_bds2`) : sable des âmes, boue, bloc de miel, racines
/// de palétuvier. Les boîtes de Shulker conduisent aussi.
const CONDUCTORS_WITHOUT_FULL_COLLISION: &[&str] =
    &["soul_sand", "mud", "honey_block", "mangrove_roots"];

/// Blocs pleins et solides pour BDS qui ne conduisent pas la redstone (avec les ampoules de cuivre). Relevé sur BDS 1.26.66.1 pour les
/// 703 blocs à collision pleine : bloc de redstone, répéteur tourné vers le bloc testé, lampe derrière lui.
const NON_CONDUCTORS: &[&str] = &[
    "redstone_block",
    "observer",
    "glowstone",
    "sea_lantern",
    "beacon",
    "piston",
    "sticky_piston",
    "jukebox",
    "structure_block",
];

/// Conducteur de redstone : un bloc plein et solide transmet la puissance forte qu'il reçoit à ses voisins
/// (vanilla `isRedstoneConductor`).
pub fn is_conductor(id: u32) -> bool {
    CONDUCTORS.get(id as usize).copied().unwrap_or(false)
}

pub fn is_wire(id: u32) -> bool {
    id != crate::world::block_registry::BLOCKS.air && state::short_name(id) == "redstone_wire"
}

// --------------------------------------------------------------------------------------------- Puissance

/// Puissance faible que le bloc `id` en `pos` envoie vers sa face `face`.
pub fn weak_power(w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
    behavior::of(id).map_or(0, |b| b.weak_power(w, pos, id, face))
}

/// Puissance forte que le bloc `id` en `pos` envoie vers sa face `face`.
pub fn strong_power(w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
    behavior::of(id).map_or(0, |b| b.strong_power(w, pos, id, face))
}

/// Puissance forte que reçoit le bloc en `pos` de ses voisins (Allay `getStrongPowerAt`), sauf du côté
/// `except` ; `skip_wire` ignore le fil (le fil ne s'alimente pas lui-même à travers un bloc).
pub fn strong_power_into(
    w: &BlockWorld,
    pos: [i32; 3],
    except: Option<Facing>,
    skip_wire: bool,
) -> u8 {
    let mut power = 0;
    for face in Facing::ALL {
        if Some(face) == except {
            continue;
        }
        let other = face.side(pos);
        let id = w.get(other);
        if skip_wire && is_wire(id) {
            continue;
        }
        power = power.max(strong_power(w, other, id, face.opposite()));
        if power >= MAX_POWER {
            break;
        }
    }
    power
}

/// Puissance que le bloc en `pos` envoie vers sa face `toward` (vanilla `getSignal`) : un conducteur rend la
/// puissance forte qu'il reçoit d'ailleurs, les autres blocs leur puissance faible.
pub fn emitted(w: &BlockWorld, pos: [i32; 3], toward: Facing, skip_wire: bool) -> u8 {
    let id = w.get(pos);
    if skip_wire && is_wire(id) {
        return 0;
    }
    let weak = weak_power(w, pos, id, toward);
    if is_conductor(id) {
        weak.max(strong_power_into(w, pos, Some(toward), skip_wire))
    } else {
        weak
    }
}

/// Puissance qui arrive au bloc en `pos` par sa face `face` (du voisin de ce côté).
pub fn power_from(w: &BlockWorld, pos: [i32; 3], face: Facing) -> u8 {
    emitted(w, face.side(pos), face.opposite(), false)
}

/// Puissance la plus forte qui arrive au bloc en `pos` (Allay `getPowerAt`, vanilla `getBestNeighborSignal`).
pub fn power_at(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let mut power = 0;
    for face in Facing::ALL {
        power = power.max(power_from(w, pos, face));
        if power >= MAX_POWER {
            break;
        }
    }
    power
}

/// Le bloc en `pos` reçoit de la puissance (vanilla `hasNeighborSignal`).
pub fn is_powered(w: &BlockWorld, pos: [i32; 3]) -> bool {
    Facing::ALL
        .into_iter()
        .any(|face| power_from(w, pos, face) > 0)
}

// ------------------------------------------------------------------------------------------ Mises à jour

/// Un composant a changé de sortie : ses voisins, et les voisins de chaque conducteur qui le touche, sont mis à
/// jour (Allay `updateNeighborsOnWireChange`, vanilla `updateNeighborsAt` sur le bloc alimenté).
pub fn notify_around(w: &mut BlockWorld, pos: [i32; 3]) {
    w.update_around(pos);
    for face in Facing::ALL {
        let other = face.side(pos);
        if is_conductor(w.get(other)) {
            w.update_around(other);
        }
    }
}

// ---------------------------------------------------------------------------------- Évaluation du circuit
//
// BDS n'applique pas la redstone par mises à jour de voisins comme Java : son système de circuit s'évalue tous
// les deux ticks de jeu. Relevé sur BDS 1.26.66.1 (banc de parité, suites `survie-redstone` et sonde à deux
// leviers) :
// - un producteur (levier, bouton, plaque, observateur…) qui change n'est vu qu'à l'évaluation suivante : fil,
//   lampe, trappe et porte changent 2 à 3 ticks après le levier, tous dans le même paquet ;
// - à cette évaluation, un répéteur de délai k ou un comparateur (k = 1) qui voit son entrée changer donne sa
//   sortie k - 1 évaluations plus tard (le répéteur de 1 tick et le comparateur dans la même évaluation que le
//   fil) ; vu depuis un autre répéteur, son délai reste de k évaluations ;
// - les récepteurs voient la sortie d'un répéteur ou d'un comparateur dans le tick où elle change.

/// Un producteur a changé de sortie : ses voisins le verront à la prochaine évaluation du circuit, au premier
/// tick pair qui suit. Une plaque de pression n'est vue qu'un tick plus tard : chez BDS 1.26.66.1, le fil
/// s'allume 2 à 4 ticks après la plaque enfoncée et s'éteint 2 ticks après elle, contre 1 à 2 pour un levier
/// (banc de parité, `survie-redstone/plaque`, `plaque-bois`).
pub fn notify_source(w: &mut BlockWorld, pos: [i32; 3]) {
    let lag = u64::from(state::short_name(w.get(pos)).ends_with("pressure_plate"));
    let due = ((w.now_tick() + lag) / 2 + 1) * 2;
    let state = w.redstone();
    if !state.deferred.iter().any(|&(p, _)| p == pos) {
        state.deferred.push((pos, due));
    }
}

/// Producteur au sens du circuit de BDS : source de puissance qui n'est ni le fil, ni une torche, ni un répéteur,
/// ni un comparateur (ceux-là sont évalués par le circuit lui-même).
fn is_producer(id: u32) -> bool {
    components::is_signal_source(id)
        && !matches!(
            state::short_name(id),
            "redstone_wire"
                | "redstone_torch"
                | "unlit_redstone_torch"
                | "unpowered_repeater"
                | "powered_repeater"
                | "unpowered_comparator"
                | "powered_comparator"
        )
}

/// Délai d'un répéteur ou d'un comparateur qui voit son entrée changer : pendant l'évaluation du circuit, une
/// évaluation de moins (voir plus haut).
pub fn capacitor_delay(w: &mut BlockWorld, delay: u64) -> u64 {
    if w.redstone().in_eval {
        delay.saturating_sub(2)
    } else {
        delay
    }
}

/// Évaluation du circuit, les ticks pairs : les producteurs changés depuis la précédente préviennent leurs
/// voisins. Vrai si des mises à jour ont été demandées (`in_eval` reste vrai jusqu'à [`end_eval`]).
pub fn begin_eval(cache: &mut ChunkCache) -> bool {
    let now = cache.block_updates.tick;
    cache.block_updates.redstone.quiet.clear();
    if !now.is_multiple_of(2) || cache.block_updates.redstone.deferred.is_empty() {
        return false;
    }
    let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut cache.block_updates.redstone.deferred)
        .into_iter()
        .partition(|&(_, at)| at <= now);
    cache.block_updates.redstone.deferred = later;
    if due.is_empty() {
        return false;
    }
    cache.block_updates.redstone.in_eval = true;
    let mut w = BlockWorld::new(cache);
    for (pos, _) in due {
        notify_around(&mut w, pos);
    }
    true
}

/// Fin de l'évaluation du circuit, une fois ses mises à jour de voisins traitées.
pub fn end_eval(cache: &mut ChunkCache) {
    cache.block_updates.redstone.in_eval = false;
}

/// Une position a changé d'état (`ChunkCache::set_block`) : observateurs tournés vers elle, fil retiré dont les
/// voisins en diagonale doivent se recalculer, source retirée dont les conducteurs voisins doivent prévenir
/// leurs voisins.
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    observer::on_observed_change(w, pos);
    let new = w.get(pos);
    if !state::same_type(old, new) {
        w.redstone().powered.remove(&pos);
    }
    if is_wire(old) && !is_wire(new) {
        wire::on_removed(w, pos);
    }
    // Un producteur qui change d'état (levier, bouton, plaque…) n'est vu par ses voisins qu'à l'évaluation
    // suivante du circuit ; une source qui apparaît ou disparaît prévient tout de suite ses voisins et ceux des
    // conducteurs qui la touchent. Le fil s'en charge lui-même (`wire::update_network`).
    if state::same_type(old, new) && is_producer(new) {
        w.redstone().quiet.insert(pos);
        notify_source(w, pos);
    } else if (components::is_component(old) || components::is_component(new))
        && !is_wire(old)
        && !is_wire(new)
    {
        notify_around(w, pos);
    }
}

/// Tick de redstone d'une dimension, après les mises à jour programmées et des voisins : capteurs (plaques de
/// pression, fil de déclenchement, capteur de lumière) et block entities qui agissent à chaque tick.
pub fn tick(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    sources::tick(cache, players);
    let chunks = ticking_chunks(cache, players);
    hopper::tick(cache, &chunks);
}

/// Chunks où les blocs agissent : ceux à moins de `tick_radius` chunks d'un joueur.
pub fn ticking_chunks(cache: &ChunkCache, players: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let radius = cache.block_updates.rules.tick_radius;
    let mut chunks = Vec::new();
    for &(px, pz) in players {
        for cx in px - radius..=px + radius {
            for cz in pz - radius..=pz + radius {
                if !chunks.contains(&(cx, cz)) {
                    chunks.push((cx, cz));
                }
            }
        }
    }
    chunks
}

/// Récepteur sans propriété « alimenté » : met à jour la mémoire des récepteurs alimentés et rend le front
/// (`Some(true)` montant, `Some(false)` descendant, `None` sans changement).
pub fn power_edge(w: &mut BlockWorld, pos: [i32; 3], powered: bool) -> Option<bool> {
    let state = w.redstone();
    let was = state.powered.contains(&pos);
    if was == powered {
        return None;
    }
    if powered {
        state.powered.insert(pos);
    } else {
        state.powered.remove(&pos);
    }
    Some(powered)
}

#[cfg(test)]
mod tests {
    use super::is_conductor;
    use crate::block::state;
    use crate::block::testing::{flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    /// Lampe allumée ou non derrière le bloc, sur BDS 1.26.66.1 (scénario `redstone_bds2`, où les noms
    /// `spawner`, `cobweb` et `dirt_path` n'ont rien posé).
    #[test]
    fn conductors_match_bds() {
        let observed = [
            ("stone", true),
            ("glass", false),
            ("glowstone", false),
            ("sea_lantern", false),
            ("slime", true),
            ("honey_block", true),
            ("target", true),
            ("observer", false),
            ("ice", false),
            ("packed_ice", true),
            ("oak_leaves", false),
            ("soul_sand", true),
            ("mud", true),
            ("chest", false),
            ("furnace", true),
            ("dispenser", true),
            ("bookshelf", true),
            ("jukebox", false),
            ("noteblock", true),
            ("pumpkin", true),
            ("barrier", true),
            ("beacon", false),
            ("redstone_lamp", true),
            ("snow", true),
            ("oak_stairs", false),
            ("smooth_stone_slab", false),
            ("hopper", false),
            ("scaffolding", false),
            ("farmland", false),
            ("copper_bulb", false),
            ("lectern", false),
            ("white_shulker_box", true),
            ("piston", false),
            ("sticky_piston", false),
            ("command_block", true),
            ("structure_block", false),
            ("bedrock", true),
            ("obsidian", true),
            ("leaf_litter", false),
            ("oak_log", true),
            ("crafter", true),
            ("barrel", true),
        ];
        for (name, conducts) in observed {
            let id = BLOCKS.get(&format!("minecraft:{name}"));
            assert_ne!(id, BLOCKS.air, "{name}");
            assert_eq!(is_conductor(id), conducts, "{name}");
        }
    }

    /// Coût d'un tick de jeu sous 25 horloges d'observateurs qui alimentent chacune 15 fils et une lampe (le
    /// scénario `tps` joué contre le serveur). `cargo test -p mc-rs-server --release redstone_clock_cost --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn redstone_clock_cost() {
        let mut cache = flat_cache("clock_cost");
        let y = ground(&mut cache);
        let facing = |name| {
            state::with_str(
                BLOCKS.get("minecraft:observer"),
                "minecraft:facing_direction",
                name,
            )
            .unwrap()
        };
        for i in 0..25 {
            let z = -30 + 2 * i;
            for x in 2..17 {
                cache.set_block(x, y, z, BLOCKS.get("minecraft:redstone_wire"));
            }
            cache.set_block(17, y, z, BLOCKS.get("minecraft:redstone_lamp"));
            cache.set_block(1, y, z, facing("west"));
        }
        run(&mut cache, 2);
        for i in 0..25 {
            cache.set_block(0, y, -30 + 2 * i, facing("east"));
        }
        run(&mut cache, 20);
        let start = std::time::Instant::now();
        run(&mut cache, 1200);
        let per_tick = start.elapsed() / 1200;
        println!("25 horloges : {per_tick:?} par tick de jeu");
    }
}
