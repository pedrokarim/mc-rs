//! Blocs qui ouvrent une interface ou agissent sur le joueur au clic : conteneurs (coffres, tonneau, boîtes de
//! Shulker, coffre de l'Ender, fours, alambic), postes de travail (établi, enclumes, table d'enchantement, meule,
//! tailleur de pierre, métier à tisser, tables de cartographie et de forgeron, balise), et lit (PMMP `Bed` : deux
//! blocs, on s'y couche la nuit). Le comportement des fenêtres est dans `crate::station`.

use super::oriented::{self, place_facing_opposite};
use super::player_facing;
use crate::block::bed;
use crate::block::behavior::{
    Behavior, InteractContext, ItemChange, PlaceContext, Transaction, UiRequest,
};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::station::Station;

/// Bloc qui ouvre une interface, orienté à la pose selon `placement`.
pub struct Ui {
    ui: UiRequest,
    placement: Placement,
}

#[derive(Clone, Copy)]
enum Placement {
    Plain,
    FacesOpposite,
    Anvil,
    /// Haut et bas compris (tonneau).
    TowardPlayer,
    /// Sol, plafond ou mur (meule, dragonfly `Grindstone::UseOnBlock`).
    Grindstone,
}

impl Behavior for Ui {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        match self.placement {
            Placement::Plain => {
                tx.add(ctx.replace_pos, ctx.block);
                true
            }
            Placement::FacesOpposite => place_facing_opposite(ctx, tx),
            Placement::Anvil => oriented::Anvil.place(w, ctx, tx),
            Placement::TowardPlayer => {
                crate::block::redstone::dispenser::place_toward_player(ctx, tx)
            }
            Placement::Grindstone => {
                let mut facing = player_facing(ctx).map_or(Facing::North, Facing::opposite);
                let attachment = match ctx.face {
                    Facing::Down => "hanging",
                    Facing::Up => "standing",
                    side => {
                        facing = side;
                        "side"
                    }
                };
                let id = oriented::write_horizontal(ctx.block, facing)
                    .and_then(|id| state::with_str(id, "attachment", attachment))
                    .unwrap_or(ctx.block);
                tx.add(ctx.replace_pos, id);
                true
            }
        }
    }

    /// Coffres : appariement avec un coffre voisin (PMMP `Chest::onPostPlace`).
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if matches!(state::short_name(id), "chest" | "trapped_chest") {
            crate::station::chest::pair_on_place(w, pos, id);
        } else if crate::block::container::kind_of(id).is_some() {
            crate::block::container::inventory_mut(w, pos);
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if matches!(self.ui, UiRequest::Container | UiRequest::EnderChest)
            && !crate::station::chest::can_open(w, pos)
        {
            return true;
        }
        ctx.ui = Some(self.ui);
        true
    }

    /// PMMP `Anvil` utilise `FallableTrait` ; la meule sans appui tombe en objet (dragonfly `NeighbourUpdateTick`).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        match self.placement {
            Placement::Anvil => super::gravity::queue_fall(w, pos),
            Placement::Grindstone => {
                let support = match state::get_str(id, "attachment") {
                    Some("hanging") => Facing::Up,
                    Some("standing") | None => Facing::Down,
                    _ => oriented::read_horizontal(id).map_or(Facing::Down, Facing::opposite),
                };
                let below = w.get(support.side(pos));
                if physics::support(below, support.opposite()) == physics::Support::NONE {
                    w.break_naturally(pos);
                }
            }
            _ => {}
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if matches!(self.placement, Placement::Anvil) {
            super::gravity::start_falling(w, pos, id);
        }
    }
}

const fn ui(ui: UiRequest, placement: Placement) -> Ui {
    Ui { ui, placement }
}

static CHEST: Ui = ui(UiRequest::Container, Placement::FacesOpposite);
static BARREL: Ui = ui(UiRequest::Container, Placement::TowardPlayer);
static SHULKER_BOX: Ui = ui(UiRequest::Container, Placement::Plain);
static ENDER_CHEST: Ui = ui(UiRequest::EnderChest, Placement::FacesOpposite);
static FURNACE: Ui = ui(UiRequest::Container, Placement::FacesOpposite);
static BREWING_STAND: Ui = ui(UiRequest::Container, Placement::Plain);
static CRAFTING_TABLE: Ui = ui(UiRequest::Station(Station::Workbench), Placement::Plain);
static ANVIL: Ui = ui(UiRequest::Station(Station::Anvil), Placement::Anvil);
static ENCHANTING: Ui = ui(UiRequest::Station(Station::Enchanting), Placement::Plain);
static GRINDSTONE: Ui = ui(
    UiRequest::Station(Station::Grindstone),
    Placement::Grindstone,
);
static STONECUTTER: Ui = ui(
    UiRequest::Station(Station::Stonecutter),
    Placement::FacesOpposite,
);
static LOOM: Ui = ui(UiRequest::Station(Station::Loom), Placement::FacesOpposite);
static CARTOGRAPHY: Ui = ui(UiRequest::Station(Station::Cartography), Placement::Plain);
static SMITHING: Ui = ui(UiRequest::Station(Station::Smithing), Placement::Plain);
static BEACON: Ui = ui(UiRequest::Station(Station::Beacon), Placement::Plain);
static BED: Bed = Bed;
static STRAW_BED: StrawBed = StrawBed;

pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    Some(match short {
        // Le coffre piégé est dans `redstone::sources::TrappedChest`, qui reprend ce comportement.
        "chest" => &CHEST,
        s if s.ends_with("copper_chest") => &CHEST,
        "barrel" => &BARREL,
        s if s.ends_with("shulker_box") => &SHULKER_BOX,
        "ender_chest" => &ENDER_CHEST,
        "furnace" | "lit_furnace" | "blast_furnace" | "lit_blast_furnace" | "smoker"
        | "lit_smoker" => &FURNACE,
        "brewing_stand" => &BREWING_STAND,
        "crafting_table" => &CRAFTING_TABLE,
        "anvil" | "chipped_anvil" | "damaged_anvil" => &ANVIL,
        "enchanting_table" => &ENCHANTING,
        "grindstone" => &GRINDSTONE,
        "stonecutter_block" => &STONECUTTER,
        "loom" => &LOOM,
        "cartography_table" => &CARTOGRAPHY,
        "smithing_table" => &SMITHING,
        "beacon" => &BEACON,
        "campfire" | "soul_campfire" => &crate::station::campfire::CAMPFIRE,
        "crafter" => &crate::station::crafter::CRAFTER,
        "bed" => &BED,
        "straw_bed" => &STRAW_BED,
        "respawn_anchor" => &RESPAWN_ANCHOR,
        _ => return None,
    })
}

/// PMMP `Bed` (`direction` SWNE, `head_piece_bit`).
pub struct Bed;

/// Carré de la distance maximale au lit : 2,5 blocs acceptés par BDS, 2,6 refusés.
const MAX_BED_DISTANCE_SQ: f32 = 2.5 * 2.5 + 1e-3;

impl Bed {
    fn is_head(id: u32) -> bool {
        bed::is_head(id)
    }

    /// PMMP `getOtherHalf`.
    fn other_half(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<[i32; 3]> {
        let other_pos = bed::other_half_pos(pos, id)?;
        bed::pairs(id, w.get(other_pos)).then_some(other_pos)
    }

    /// PMMP `Bed::canBeSupportedAt` : un appui quelconque dessous.
    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        physics::support(w.get(Facing::Down.side(pos)), Facing::Up) != physics::Support::NONE
    }
}

impl Behavior for Bed {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::supported(w, ctx.replace_pos) {
            return false;
        }
        let facing = player_facing(ctx).unwrap_or(Facing::North);
        let next = facing.side(ctx.replace_pos);
        if !crate::block::behavior::can_be_replaced(w.get(next)) || !Self::supported(w, next) {
            return false;
        }
        let Some(foot) = oriented::write_horizontal(ctx.block, facing)
            .and_then(|id| state::with_bool(id, "head_piece_bit", false))
        else {
            return false;
        };
        let Some(head) = state::with_bool(foot, "head_piece_bit", true) else {
            return false;
        };
        tx.add(ctx.replace_pos, foot).add(next, head);
        true
    }

    /// PMMP `Bed::onInteract` : la nuit, le joueur à deux blocs au plus d'une moitié se couche dans la tête du lit,
    /// si elle est libre ; sinon un message dit pourquoi.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let Some(player) = ctx.player else {
            return true;
        };
        // Hors de l'Overworld, le lit explose (Allay `BlockBedBaseComponentImpl::onInteract`, dragonfly
        // `Bed::Activate`), sauf si la règle `respawnBlocksExplode` est à faux.
        if w.dimension() != 0 {
            if w.rules().respawn_blocks_explode {
                explode(w, pos);
            }
            return true;
        }
        let Some(other) = Self::other_half(w, pos, id) else {
            // PMMP `pocketmine.block.bed.incomplete`, traduit par le serveur.
            ctx.message = Some("This bed is incomplete");
            return true;
        };
        // Distance des pieds au bas du centre de la tête du lit : BDS 1.26.66.1 ne regarde que la tête (joueur à
        // 2 blocs du pied et 3 de la tête refusé), et accepte 2,5 blocs mais refuse 2,6 (banc de parité, sondes
        // du 2026-12-05). PMMP accepte à 2 blocs de l'une ou l'autre moitié.
        // shortcut: écart vertical non mesuré (joueur toujours au niveau du lit), à relever si un joueur sur un
        // bloc plus haut est refusé ou accepté à tort
        let head = if Self::is_head(id) { pos } else { other };
        let center = [head[0] as f32 + 0.5, head[1] as f32, head[2] as f32 + 0.5];
        let distance_sq: f32 = (0..3)
            .map(|i| (player.position[i] - center[i]).powi(2))
            .sum();
        if distance_sq > MAX_BED_DISTANCE_SQ {
            ctx.message = Some("%tile.bed.tooFar");
            return true;
        }
        if !crate::sleep::is_night(w.rules().time_of_day) {
            ctx.message = Some("%tile.bed.noSleep");
            return true;
        }
        if state::get_bool(w.get(head), "occupied_bit").unwrap_or(false) {
            ctx.message = Some("%tile.bed.occupied");
            return true;
        }
        ctx.sleep_on = Some(head);
        true
    }

    /// PMMP `Bed::onNearbyBlockChange` : le pied du lit reprend l'état « occupé » de la tête.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if Self::is_head(id) {
            return;
        }
        let Some(other) = Self::other_half(w, pos, id) else {
            return;
        };
        let occupied = state::get_bool(w.get(other), "occupied_bit").unwrap_or(false);
        if state::get_bool(id, "occupied_bit") != Some(occupied) {
            if let Some(next) = state::with_bool(id, "occupied_bit", occupied) {
                w.set(pos, next);
            }
        }
    }

    /// PMMP `getAffectedBlocks` : les deux moitiés partent ensemble.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(other) = Self::other_half(w, pos, id) {
            w.remove(other);
        }
        w.remove(pos);
    }
}

/// Lit de paille : les deux moitiés du lit, posées et cassées ensemble (BDS 1.26.70.3, `blocs-masse`).
// shortcut: le clic sur le lit de paille ne fait rien (sommeil et réapparition non relevés sur BDS), à mesurer dans
// la suite `survie-blocs` avec un joueur qui s'y couche la nuit
pub struct StrawBed;

impl Behavior for StrawBed {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        Bed.place(w, ctx, tx)
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Bed.on_break(w, pos, id);
    }
}

/// Explosion d'un bloc de réapparition utilisé hors de sa dimension : rayon 5, incendiaire.
fn explode(w: &mut BlockWorld, pos: [i32; 3]) {
    let hit = crate::block::entities::explode_block(
        w,
        pos,
        crate::explosion::ExplosionSource::RespawnAnchor,
    );
    w.spawn(crate::block::world::EntityRequest::Explosion(hit));
}

/// Ancre de réapparition (PMMP `RespawnAnchor`, Allay `BlockRespawnAnchorBaseComponentImpl`) : la pierre lumineuse
/// la charge (quatre charges au plus) ; chargée, elle explose hors du Nether et devient le point de réapparition
/// dans le Nether. Relevé sur BDS 1.26.70.3 (harnais `survie-regles/ancre-explose`, `ancre-inerte` et
/// `ancre-nether`) : à `respawnBlocksExplode` faux, le clic hors du Nether ne fait rien.
pub struct RespawnAnchor;

const MAX_ANCHOR_CHARGES: i32 = 4;

impl Behavior for RespawnAnchor {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let charges = state::get_int(id, "respawn_anchor_charge").unwrap_or(0);
        if ctx.item_short() == "glowstone" && charges < MAX_ANCHOR_CHARGES {
            if let Some(next) = state::with_int(id, "respawn_anchor_charge", charges + 1) {
                w.set(pos, next);
                w.sound("respawn_anchor.charge", crate::block::world::center(pos));
                w.notify_redstone(pos);
                ctx.item_change = ItemChange::Consume(1);
            }
            return true;
        }
        if charges == 0 || ctx.player.is_none() {
            return false;
        }
        if w.dimension() != crate::dimensions::DimensionId::Nether as i32 {
            if w.rules().respawn_blocks_explode {
                explode(w, pos);
            }
            return true;
        }
        // Dans le Nether, l'ancre chargée devient le point de réapparition (`Connection::set_anchor_spawn`).
        ctx.respawn_anchor = Some(pos);
        true
    }
}

static RESPAWN_ANCHOR: RespawnAnchor = RespawnAnchor;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::interact::{interact, UseContext};
    use crate::block::testing::{block, flat_cache, ground, player, run, use_item};
    use crate::world::chunk_cache::ChunkCache;

    /// Clic droit, main vide, sur `clicked` par un joueur debout en `feet`.
    fn click_bed(cache: &mut ChunkCache, clicked: [i32; 3], feet: [f32; 3]) -> InteractContext {
        let mut view = player(0.0);
        view.position = feet;
        view.eyes = [feet[0], feet[1] + crate::player::EYE_HEIGHT, feet[2]];
        let use_ctx = UseContext {
            clicked,
            face: Facing::Up,
            click: [0.5, 0.5, 0.5],
            item: mc_rs_proto::packets::player::ItemStack::AIR,
            item_name: "minecraft:air".to_string(),
            player: view,
        };
        let mut world = BlockWorld::new(cache);
        interact(&mut world, &use_ctx).ctx
    }

    #[test]
    fn charged_anchor_sets_the_spawn_in_the_nether_only() {
        // Le Nether commence à la hauteur 0, sous le sol du monde plat d'essai.
        let mut cache = flat_cache("anchor_nether").with_dimension(1);
        let y = 64;
        let anchor = [0, y, 0];
        let charged = state::with_int(
            crate::world::block_registry::BLOCKS.get("minecraft:respawn_anchor"),
            "respawn_anchor_charge",
            2,
        )
        .unwrap();
        cache.set_block(0, y, 0, charged);
        let ctx = click_bed(&mut cache, anchor, [1.5, y as f32, 0.5]);
        assert_eq!(ctx.respawn_anchor, Some(anchor));
        // La charge n'est prise qu'à la réapparition.
        assert_eq!(block(&cache, anchor), charged);

        // Hors du Nether, l'ancre explose au lieu de devenir le point de réapparition.
        let mut cache = flat_cache("anchor_overworld");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, charged);
        let ctx = click_bed(&mut cache, [0, y, 0], [1.5, y as f32, 0.5]);
        assert_eq!(ctx.respawn_anchor, None);
    }

    #[test]
    fn bed_sleep_only_at_night_close_and_free() {
        let mut cache = flat_cache("bed");
        let y = ground(&mut cache);
        use_item(
            &mut cache,
            "minecraft:bed",
            [0, y - 1, 0],
            Facing::Up,
            [0.5, 1.0, 0.5],
            0.0,
        );
        let foot = [0, y, 0];
        let head = [0, y, 1];
        assert!(Bed::is_head(block(&cache, head)));
        let near = [1.5, y as f32, 0.5];

        cache.block_updates.rules.time_of_day = 6000;
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, Some("%tile.bed.noSleep"));
        assert_eq!(ctx.sleep_on, None);

        cache.block_updates.rules.time_of_day = 18000;
        let ctx = click_bed(&mut cache, foot, [6.5, y as f32, 0.5]);
        assert_eq!(ctx.message, Some("%tile.bed.tooFar"));
        // À 2 blocs du pied mais 3 de la tête : refusé, comme chez BDS.
        let ctx = click_bed(&mut cache, foot, [0.5, y as f32, -1.5]);
        assert_eq!(ctx.message, Some("%tile.bed.tooFar"));

        // Clic sur le pied : on dort dans la tête.
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, None);
        assert_eq!(ctx.sleep_on, Some(head));

        // Tête occupée : refus, et le pied prend l'état de la tête au tick suivant.
        let occupied = state::with_bool(block(&cache, head), "occupied_bit", true).unwrap();
        BlockWorld::new(&mut cache).set(head, occupied);
        run(&mut cache, 1);
        assert_eq!(
            state::get_bool(block(&cache, foot), "occupied_bit"),
            Some(true)
        );
        let ctx = click_bed(&mut cache, foot, near);
        assert_eq!(ctx.message, Some("%tile.bed.occupied"));
        assert_eq!(ctx.sleep_on, None);
    }
}
