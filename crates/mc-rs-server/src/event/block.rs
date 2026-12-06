//! Events bloc — port sélectif de `.reference/PocketMine-MP/src/event/block/*`.

use super::Event;
use crate::cancellable_event;
use std::net::SocketAddr;

/// Port de `BlockBreakEvent.php`. Cancellable. Éditable : drops, item use, xp.
pub struct BlockBreakEvent {
    pub player_addr: SocketAddr,
    /// Nom du joueur (PMMP `getPlayer()`), pour les plugins.
    pub player_name: String,
    pub position: [i32; 3],
    pub old_block_runtime_id: u32,
    pub new_block_runtime_id: u32,
    pub drops: Vec<mc_rs_proto::packets::player::ItemStack>,
    pub xp_drop: u32,
    pub cancelled: bool,
}
impl Event for BlockBreakEvent {}
cancellable_event!(BlockBreakEvent);

/// Port de `BlockPlaceEvent.php`. Cancellable.
pub struct BlockPlaceEvent {
    pub player_addr: SocketAddr,
    /// Nom du joueur (PMMP `getPlayer()`), pour les plugins.
    pub player_name: String,
    pub position: [i32; 3],
    pub block_runtime_id: u32,
    pub replaced_block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for BlockPlaceEvent {}
cancellable_event!(BlockPlaceEvent);

/// Port de `BlockUpdateEvent.php`. Fired quand un bloc reçoit un update voisin.
pub struct BlockUpdateEvent {
    pub position: [i32; 3],
    pub block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for BlockUpdateEvent {}
cancellable_event!(BlockUpdateEvent);

/// Port de `BlockGrowEvent.php`.
pub struct BlockGrowEvent {
    pub position: [i32; 3],
    pub old_block_runtime_id: u32,
    pub new_block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for BlockGrowEvent {}
cancellable_event!(BlockGrowEvent);

/// Port de `BlockSpreadEvent.php` (herbe, mycélium, feu qui gagne un bloc).
pub struct BlockSpreadEvent {
    pub position: [i32; 3],
    pub old_block_runtime_id: u32,
    pub new_block_runtime_id: u32,
    pub source_position: [i32; 3],
    pub cancelled: bool,
}
impl Event for BlockSpreadEvent {}
cancellable_event!(BlockSpreadEvent);

/// Port de `BlockFormEvent.php` (glace, neige, béton qui durcit).
pub struct BlockFormEvent {
    pub position: [i32; 3],
    pub old_block_runtime_id: u32,
    pub new_block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for BlockFormEvent {}
cancellable_event!(BlockFormEvent);

/// Port de `BlockMeltEvent.php` (glace, neige qui fondent).
pub struct BlockMeltEvent {
    pub position: [i32; 3],
    pub old_block_runtime_id: u32,
    pub new_block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for BlockMeltEvent {}
cancellable_event!(BlockMeltEvent);

/// Port de `LeavesDecayEvent.php`.
pub struct LeavesDecayEvent {
    pub position: [i32; 3],
    pub block_runtime_id: u32,
    pub cancelled: bool,
}
impl Event for LeavesDecayEvent {}
cancellable_event!(LeavesDecayEvent);

/// Port de `BlockBurnEvent.php` (bloc détruit par le feu).
pub struct BlockBurnEvent {
    pub position: [i32; 3],
    pub block_runtime_id: u32,
    pub cause_position: [i32; 3],
    pub cancelled: bool,
}
impl Event for BlockBurnEvent {}
cancellable_event!(BlockBurnEvent);

/// Port de `StructureGrowEvent.php` (arbre poussé d'une pousse, bambou) : `blocks` est la transaction, que les
/// gestionnaires peuvent modifier.
pub struct StructureGrowEvent {
    pub position: [i32; 3],
    pub blocks: Vec<([i32; 3], u32)>,
    pub cancelled: bool,
}
impl Event for StructureGrowEvent {}
cancellable_event!(StructureGrowEvent);
