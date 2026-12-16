//! Table des comportements de redstone, et classement des blocs (sources de puissance, composants).

use std::sync::LazyLock;

use super::{
    consumers, diode, dispenser, hopper, lectern, observer, piston, rail, sculk, sources, torch,
    tripwire, wire,
};
use crate::block::behavior::Behavior;
use crate::block::state;

static WIRE: wire::Wire = wire::Wire;
static TORCH: torch::RedstoneTorch = torch::RedstoneTorch;
static REPEATER: diode::Repeater = diode::Repeater;
static COMPARATOR: diode::Comparator = diode::Comparator;
static OBSERVER: observer::Observer = observer::Observer;
static REDSTONE_BLOCK: sources::RedstoneBlock = sources::RedstoneBlock;
static TRAPPED_CHEST: sources::TrappedChest = sources::TrappedChest;
static TARGET: sources::Target = sources::Target;
static DAYLIGHT: sources::DaylightDetector = sources::DaylightDetector;
static PRESSURE_PLATE: sources::PressurePlate = sources::PressurePlate;
static LAMP: consumers::Lamp = consumers::Lamp;
static COPPER_BULB: consumers::CopperBulb = consumers::CopperBulb;
static RAIL: rail::Rail = rail::Rail;
static TRIPWIRE: tripwire::Tripwire = tripwire::Tripwire;
static TRIPWIRE_HOOK: tripwire::TripwireHook = tripwire::TripwireHook;
static PISTON: piston::Piston = piston::Piston;
static HOPPER: hopper::Hopper = hopper::Hopper;
static DISPENSER: dispenser::Dispenser = dispenser::Dispenser;
static LECTERN: lectern::Lectern = lectern::Lectern;
static PISTON_ARM: piston::ArmCollision = piston::ArmCollision;
static SCULK_SENSOR: sculk::SculkSensor = sculk::SculkSensor;

/// Comportement de redstone d'un état, s'il en a un (`short` : nom sans `minecraft:`).
pub fn behavior_for(short: &str, _id: u32) -> Option<&'static dyn Behavior> {
    Some(match short {
        "redstone_wire" => &WIRE,
        "redstone_torch" | "unlit_redstone_torch" => &TORCH,
        "unpowered_repeater" | "powered_repeater" => &REPEATER,
        "unpowered_comparator" | "powered_comparator" => &COMPARATOR,
        "observer" => &OBSERVER,
        "redstone_block" => &REDSTONE_BLOCK,
        "trapped_chest" => &TRAPPED_CHEST,
        "target" => &TARGET,
        "daylight_detector" | "daylight_detector_inverted" => &DAYLIGHT,
        "redstone_lamp" | "lit_redstone_lamp" => &LAMP,
        "rail" | "golden_rail" | "activator_rail" | "detector_rail" => &RAIL,
        "trip_wire" => &TRIPWIRE,
        "tripwire_hook" => &TRIPWIRE_HOOK,
        "piston" | "sticky_piston" => &PISTON,
        "hopper" => &HOPPER,
        "dispenser" | "dropper" => &DISPENSER,
        "lectern" => &LECTERN,
        "sculk_sensor" | "calibrated_sculk_sensor" => &SCULK_SENSOR,
        "piston_arm_collision" | "sticky_piston_arm_collision" => &PISTON_ARM,
        s if s.ends_with("pressure_plate") => &PRESSURE_PLATE,
        s if consumers::is_copper_bulb(s) => &COPPER_BULB,
        _ => return None,
    })
}

/// Noms des blocs qui émettent de la puissance (vanilla `isSignalSource`).
fn is_signal_source_name(short: &str) -> bool {
    matches!(
        short,
        "redstone_wire"
            | "redstone_torch"
            | "unlit_redstone_torch"
            | "unpowered_repeater"
            | "powered_repeater"
            | "unpowered_comparator"
            | "powered_comparator"
            | "observer"
            | "redstone_block"
            | "lever"
            | "target"
            | "daylight_detector"
            | "daylight_detector_inverted"
            | "tripwire_hook"
            | "trapped_chest"
            | "lectern"
            | "detector_rail"
            | "sculk_sensor"
            | "calibrated_sculk_sensor"
    ) || short.ends_with("_button")
        || short.ends_with("pressure_plate")
}

static SIGNAL_SOURCES: LazyLock<Vec<bool>> = LazyLock::new(|| {
    (0..state::state_count())
        .map(|id| is_signal_source_name(state::short_name(id)))
        .collect()
});

/// Le bloc émet de la puissance (le fil s'y relie, le comparateur le lit sur ses côtés).
pub fn is_signal_source(id: u32) -> bool {
    SIGNAL_SOURCES.get(id as usize).copied().unwrap_or(false)
}

/// Composant de redstone : à son retrait, les voisins des conducteurs qui le touchent sont prévenus.
pub fn is_component(id: u32) -> bool {
    is_signal_source(id)
}
