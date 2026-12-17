//! Blocs infestés : cassés par un joueur sans Toucher de soie, ils libèrent un poisson d'argent au tick suivant,
//! au coin du bloc (BDS 1.26.70.3, `blocs-masse/infestes` : AddActor puis son `spawn` à 0,255 au-dessus du coin).

use crate::block::state;
use crate::block::world::{BlockWorld, EntityRequest};

// shortcut: seule la casse par un joueur est relevée ; explosion, règle doTileDrops et Toucher de soie à mesurer
// avant d'étendre (vanilla `InfestedBlock::spawnAfterBreak`). BDS annonce le poisson 0,2 bloc à côté du coin sur un
// axe, non reproduit : à reprendre si une suite compare son AddActor.
pub fn on_player_break(w: &mut BlockWorld, pos: [i32; 3], id: u32, silk_touch: bool) {
    if !silk_touch && state::short_name(id).starts_with("infested_") {
        w.spawn(EntityRequest::Silverfish { position: pos });
    }
}
