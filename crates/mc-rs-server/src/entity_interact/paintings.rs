//! Peintures : pose depuis l'objet tenu, coup qui les décroche, chute quand le mur disparaît,
//! apparition et disparition selon la distance de vue. Le modèle est dans `crate::painting`.
//!
//! Relevé sur BDS 1.26.66.1 (`objects2.json`) :
//! - pose : LevelEvent 1040 sur le bloc cliqué, puis AddPainting et SetActorData ;
//! - coup ou mur retiré : LevelEvent 1041 puis 2021 (particules de planches de chêne) au centre de
//!   la peinture, RemoveActor, et l'objet « painting » lâché un bloc plus haut, sauf par un joueur
//!   en créatif ;
//! - mur retiré : la peinture tombe à la vérification suivante, au plus 100 ticks de jeu plus tard.

use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::RemoveEntity;
use mc_rs_proto::packets::world::LevelEvent;

use super::Ctx;
use crate::painting::{choose_motive, Painting};

/// Hauteur de l'objet lâché au-dessus du centre de la peinture (BDS).
const DROP_HEIGHT: f32 = 1.0;

/// Clic sur la face `face` du bloc `clicked` avec une peinture en main (emplacement `slot`).
pub fn place(ctx: &mut Ctx, addr: SocketAddr, clicked: [i32; 3], face: i32, slot: usize) {
    // PMMP : pas de peinture au sol ni au plafond.
    if face == 0 || face == 1 {
        return;
    }
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    if conn.inventory.held_slot as usize != slot
        || crate::item_registry::item_name_by_id(conn.inventory.held_item().item.id)
            != Some("minecraft:painting")
    {
        return;
    }
    let dimension = conn.current_dimension;
    let cache = conn.chunk_cache_handle();
    let o = match face {
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    };
    let block = [clicked[0] + o[0], clicked[1] + o[1], clicked[2] + o[2]];
    let occupied = ctx.passive.paintings.boxes(dimension);
    let motive = {
        let Ok(cache) = cache.lock() else {
            return;
        };
        let mut solid = |p: [i32; 3]| {
            cache
                .peek_block(p[0], p[1], p[2])
                .map(crate::block::physics::is_solid)
        };
        choose_motive(&mut solid, block, face, &occupied, &mut rand::thread_rng())
    };
    let Some(motive) = motive else {
        return;
    };
    let painting = Painting::new(dimension, block, face, motive);
    let sound = LevelEvent {
        event_id: LevelEvent::SOUND_ITEMFRAME_ADD_ITEM,
        position: clicked.map(|v| v as f32),
        event_data: 0,
    }
    .encode();
    ctx.send_dimension(dimension, packet_id::LEVEL_EVENT, &sound);
    show(ctx, &painting);
    ctx.passive
        .paintings
        .by_id
        .insert(painting.runtime_id, painting);
    ctx.consume_held(addr, 1);
}

/// Envoie la peinture aux joueurs de sa dimension qui sont à portée de vue.
fn show(ctx: &mut Ctx, painting: &Painting) {
    let position = painting.position();
    let packets = painting.spawn_packets();
    let viewers: Vec<SocketAddr> = ctx
        .connections
        .iter_mut()
        .filter(|(_, c)| {
            c.is_in_game()
                && c.current_dimension == painting.dimension
                && crate::entity_culling::is_within_view_for(c, position)
        })
        .map(|(a, c)| {
            c.visible_entities.insert(painting.unique_id);
            *a
        })
        .collect();
    for addr in viewers {
        for (id, payload) in &packets {
            ctx.send(addr, *id, payload);
        }
    }
}

/// Coup porté par le joueur `addr` sur l'entité `target` : vrai si c'était une peinture.
pub fn hit(ctx: &mut Ctx, addr: SocketAddr, target: u64) -> bool {
    if !ctx.passive.paintings.by_id.contains_key(&target) {
        return false;
    }
    let drop = ctx.survival(addr);
    destroy(ctx, target, drop);
    true
}

/// Décroche la peinture : son, particules, retrait, objet lâché si `drop`.
fn destroy(ctx: &mut Ctx, id: u64, drop: bool) {
    let Some(painting) = ctx.passive.paintings.by_id.remove(&id) else {
        return;
    };
    let position = painting.position();
    let planks = crate::world::block_registry::BLOCKS.get("minecraft:oak_planks");
    for (event_id, event_data) in [
        (LevelEvent::SOUND_ITEMFRAME_REMOVE, 0),
        (LevelEvent::PARTICLE_DESTROY_NO_SOUND, planks as i32),
    ] {
        let bytes = LevelEvent {
            event_id,
            position,
            event_data,
        }
        .encode();
        ctx.send_dimension(painting.dimension, packet_id::LEVEL_EVENT, &bytes);
    }
    let remove = RemoveEntity {
        entity_unique_id: painting.unique_id,
    }
    .encode();
    crate::broadcast_entity_remove_culled(ctx.connections, ctx.raknet, painting.unique_id, &remove);
    if drop && ctx.rule("doEntityDrops") {
        if let Some(stack) = super::animals::stack("minecraft:painting", 1) {
            let at = [position[0], position[1] + DROP_HEIGHT, position[2]];
            ctx.drop_item(painting.dimension, at, stack);
        }
    }
}

/// Un tick de jeu : apparition et disparition selon la distance, puis, toutes les 100 ticks pour
/// chaque peinture, vérification qu'elle tient encore (PMMP `onNearbyBlockChange`, au rythme de
/// Java et de BDS).
pub fn tick(ctx: &mut Ctx) {
    if ctx.passive.paintings.by_id.is_empty() {
        return;
    }
    update_visibility(ctx);
    let due: Vec<u64> = ctx
        .passive
        .paintings
        .by_id
        .values_mut()
        .filter_map(|p| p.check_due().then_some(p.runtime_id))
        .collect();
    for id in due {
        let Some(p) = ctx.passive.paintings.by_id.get(&id) else {
            continue;
        };
        let (dimension, block, facing, motive) = (p.dimension, p.block, p.facing, p.motive);
        // Le monde d'une dimension s'atteint par un joueur qui s'y trouve ; sans joueur, ses
        // tronçons ne bougent pas.
        let Some(cache) = ctx
            .connections
            .values()
            .find(|c| c.is_in_game() && c.current_dimension == dimension)
            .map(|c| c.chunk_cache_handle())
        else {
            continue;
        };
        let fits = {
            let Ok(cache) = cache.lock() else {
                continue;
            };
            let mut solid = |q: [i32; 3]| {
                cache
                    .peek_block(q[0], q[1], q[2])
                    .map(crate::block::physics::is_solid)
            };
            crate::painting::can_fit(&mut solid, block, facing, motive)
        };
        if fits == Some(false) {
            destroy(ctx, id, true);
        }
    }
}

fn update_visibility(ctx: &mut Ctx) {
    use crate::entity_culling::{classify_transition, VisibilityTransition};
    let mut out: Vec<(SocketAddr, u32, Vec<u8>)> = Vec::new();
    for (addr, conn) in ctx.connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        for painting in ctx.passive.paintings.by_id.values() {
            let id = painting.unique_id;
            if conn.current_dimension != painting.dimension {
                if conn.visible_entities.remove(&id) {
                    let remove = RemoveEntity {
                        entity_unique_id: id,
                    };
                    out.push((*addr, packet_id::REMOVE_ACTOR, remove.encode()));
                }
                continue;
            }
            match classify_transition(
                &mut conn.visible_entities,
                id,
                painting.position(),
                conn.position,
                conn.view_distance,
            ) {
                VisibilityTransition::JustEntered => {
                    for (pid, payload) in painting.spawn_packets() {
                        out.push((*addr, pid, payload));
                    }
                }
                VisibilityTransition::JustLeft => {
                    let remove = RemoveEntity {
                        entity_unique_id: id,
                    };
                    out.push((*addr, packet_id::REMOVE_ACTOR, remove.encode()));
                }
                _ => {}
            }
        }
    }
    for (addr, id, payload) in out {
        ctx.send(addr, id, &payload);
    }
}
