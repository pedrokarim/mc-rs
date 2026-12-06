//! Wagonnet à entonnoir : aspire les objets au sol au-dessus de lui dans ses 5 cases, un objet par tick de jeu,
//! comme Java `MinecartHopper::tick` (`suckInItems`).
//!
//! Relevé sur BDS 1.26.66.1 (harnais `invocations/wagonnet-a-entonnoir-ramasse`, `-portee` et `-hauteur`) :
//! - l'objet lâché au-dessus du wagonnet disparaît (RemoveActor seul, sans TakeItemActor) un ou deux ticks après
//!   être entré dans sa portée, sans attendre son délai de ramassage ;
//! - vers le haut, la portée s'arrête entre 2,19 et 2,6 blocs au-dessus des pieds du wagonnet (objets pris à
//!   2,17 et 2,19, laissés à 2,6 et 2,75) : mc-rs la prend de 0,35 (position réseau du wagonnet) à 2,35 au-dessus
//!   des pieds, la boîte de l'entonnoir de Java posée sur cette position ;
//! - un objet tombé au sol à 1,8 bloc du centre du wagonnet, ou à 1 et 1,6 bloc, reste au sol.
// shortcut: bas de la portée et largeur (un bloc) repris de Java, non relevés ; à mesurer avec un objet posé sous
// le wagonnet et des objets lâchés à 0,6 et 0,9 bloc du centre
// shortcut: le wagonnet à entonnoir ne s'ouvre pas (fenêtre de 5 cases), ne verse rien dans un conteneur sous lui
// et ne prend rien dans un conteneur au-dessus ; à faire avec la fenêtre des entités

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::player::ItemStack;
use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;
use crate::item_entities::ItemEntityManager;
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::tnt_minecart::PeekAt;
use crate::world::worlds::Worlds;

/// Cases du wagonnet à entonnoir (`inventory_size` de sa définition).
pub const SLOTS: usize = 5;
/// Bas de la portée au-dessus des pieds du wagonnet : sa position réseau.
const REACH_FROM: f32 = crate::entity_interact::state::MINECART_NETWORK_Y;
/// Hauteur de la portée (Java `Hopper::SUCK_AABB`, deux blocs).
const REACH_HEIGHT: f32 = 2.0;
/// Demi-largeur de la portée (un bloc, Java).
const REACH_HALF_WIDTH: f32 = 0.5;
/// Boîte d'un objet au sol (0,25 bloc).
const ITEM_HALF_WIDTH: f32 = 0.125;
const ITEM_HEIGHT: f32 = 0.25;

/// Ce que le tick des wagonnets à entonnoir touche.
pub struct World<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub mob_entities: &'a mut MobEntityManager,
    pub item_entities: &'a mut ItemEntityManager,
    pub worlds: &'a Worlds,
}

/// Un tick de jeu, après le mouvement des mobs : chaque wagonnet à entonnoir actif prend ce qu'il peut du premier
/// objet à sa portée qui trouve de la place.
pub fn tick(world: &mut World) {
    let carts: Vec<(u64, [f32; 3], i32)> = world
        .mob_entities
        .all()
        .filter(|m| m.kind == MobKind::HopperMinecart)
        .map(|m| (m.base.entity_runtime_id, m.base.position, m.base.dimension))
        .collect();
    for (runtime_id, feet, dimension) in carts {
        // Rail d'activation alimenté : `minecraft:hopper_deactivate` de la définition.
        let disabled = world
            .worlds
            .get(dimension)
            .lock()
            .ok()
            .is_some_and(|cache| on_powered_activator_rail(cache.peek_block_at(feet)));
        if disabled {
            continue;
        }
        let candidates: Vec<(u64, ItemStack)> = world
            .item_entities
            .all()
            .filter(|item| item.dimension == dimension && in_reach(feet, item.position))
            .map(|item| (item.entity_runtime_id, item.item.clone()))
            .collect();
        let Some(cart) = world.mob_entities.get_mut(runtime_id) else {
            continue;
        };
        let slots = &mut cart.state.chest_items;
        slots.resize(SLOTS, ItemStack::AIR);
        let mut taken = None;
        for (entity, item) in candidates {
            if item.is_air() || item.count == 0 {
                continue;
            }
            let rest = crate::block::container::insert(slots, 0..SLOTS, item.clone());
            let count = item.count - if rest.is_air() { 0 } else { rest.count };
            if count > 0 {
                taken = Some((entity, count));
                break;
            }
        }
        let Some((entity, count)) = taken else {
            continue;
        };
        let Some((removed, rest)) = world.item_entities.take(entity, count) else {
            continue;
        };
        crate::broadcast_entity_remove_culled(
            world.connections,
            world.raknet,
            removed.entity_unique_id,
            &removed.remove_packet(),
        );
        if let Some(rest) = rest {
            crate::spawn_and_broadcast_item_entity(
                "hopper_minecart",
                world.connections,
                world.raknet,
                world.item_entities,
                rest,
            );
        }
    }
}

/// La boîte de l'objet aux pieds `item` touche la portée du wagonnet aux pieds `cart`.
fn in_reach(cart: [f32; 3], item: [f32; 3]) -> bool {
    let reach = REACH_HALF_WIDTH + ITEM_HALF_WIDTH;
    (item[0] - cart[0]).abs() < reach
        && (item[2] - cart[2]).abs() < reach
        && item[1] + ITEM_HEIGHT > cart[1] + REACH_FROM
        && item[1] < cart[1] + REACH_FROM + REACH_HEIGHT
}

fn on_powered_activator_rail(block: u32) -> bool {
    crate::block::state::short_name(block) == "activator_rail"
        && crate::block::redstone::rail::is_active(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hauteurs relevées sur BDS 1.26.66.1 (pieds de l'objet au-dessus des pieds du wagonnet) : pris à 2,17 et 2,19,
    /// laissés à 2,6 et 2,75 ; laissé au sol à 1 bloc et à 1,8 bloc du centre sur le côté.
    #[test]
    fn reach_matches_bds() {
        let cart = [4.5, 200.0, 4.5];
        assert!(in_reach(cart, [4.5, 202.17, 4.5]));
        assert!(in_reach(cart, [4.13, 202.19, 4.13]));
        assert!(!in_reach(cart, [4.13, 202.6, 4.2]));
        assert!(!in_reach(cart, [4.13, 202.75, 4.13]));
        assert!(!in_reach(cart, [3.47, 200.0, 2.87]));
        assert!(!in_reach(cart, [6.32, 200.0, 3.02]));
    }

    #[test]
    fn powered_activator_rail_disables() {
        use crate::world::block_registry::BLOCKS;
        let rail = BLOCKS.get("minecraft:activator_rail");
        let powered = crate::block::state::with_bool(rail, "rail_data_bit", true).unwrap();
        assert!(on_powered_activator_rail(powered));
        let unpowered = crate::block::state::with_bool(rail, "rail_data_bit", false).unwrap();
        assert!(!on_powered_activator_rail(unpowered));
        assert!(!on_powered_activator_rail(BLOCKS.air));
    }
}
