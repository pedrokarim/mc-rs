//! Blocs infestés : cassés par un joueur sans Toucher de soie, ils libèrent un poisson d'argent au tick suivant,
//! au coin du bloc (BDS 1.26.70.3, `blocs-masse/infestes` : AddActor puis son `spawn` à 0,255 au-dessus du coin).

use crate::block::state;
use crate::block::world::{BlockWorld, EntityRequest};

// shortcut: only a break by a player and the doTileDrops rule are measured; explosions and Silk Touch to measure
// before extending (vanilla `InfestedBlock::spawnAfterBreak`). BDS announces the silverfish 0.2 block off the corner
// on one axis, not reproduced; come back when a suite compares its AddActor.
/// With `doTileDrops` false, BDS 1.26.70.3 releases no silverfish (suite `casse-vitesses`, infested blocks broken by
/// hand, with a sword and with shears).
pub fn on_player_break(
    w: &mut BlockWorld,
    pos: [i32; 3],
    id: u32,
    silk_touch: bool,
    tile_drops: bool,
) {
    if tile_drops && !silk_touch && state::short_name(id).starts_with("infested_") {
        w.spawn(EntityRequest::Silverfish { position: pos });
    }
}
