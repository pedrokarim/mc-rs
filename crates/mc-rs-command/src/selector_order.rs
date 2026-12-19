//! Order of the entities a selector picks, as BDS 1.26.70.3 lists them.

use crate::selector::SelectorEntity;

/// Sorts the entities from the nearest to `base` to the farthest. Entities of another dimension (`@e` without a
/// position filter) come after the others; at the same distance, BDS 1.26.70.3 puts the players last (`/tp @e @s`
/// with two armor stands on the player: "Armor Stand, Armor Stand, $player", suite `commandes-tp`).
// shortcut: the rank BDS gives to entities of another dimension is not measured; to measure with an entity in the
// Nether.
pub(crate) fn by_distance(list: &mut [SelectorEntity], base: [f64; 3], dimension: i32) {
    let dist = |e: &SelectorEntity| {
        (f64::from(e.position[0]) - base[0]).powi(2)
            + (f64::from(e.position[1]) - base[1]).powi(2)
            + (f64::from(e.position[2]) - base[2]).powi(2)
    };
    list.sort_by(|a, b| {
        (a.dimension != dimension)
            .cmp(&(b.dimension != dimension))
            .then(
                dist(a)
                    .partial_cmp(&dist(b))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.is_player.cmp(&b.is_player))
            .then(a.id.cmp(&b.id))
    });
}
