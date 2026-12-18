//! Montures : monter, descendre, suivre la position prédite par le client, wagonnet sur rails.
//!
//! Séquence de montée relevée sur BDS 1.26.52.3 et 1.26.66.1 : métadonnées de siège du joueur
//! (clés 56 à 60, sans toucher à ses drapeaux : BDS n'envoie jamais RIDING, le client le déduit du
//! lien), Animate (bras), son « mount » émis par la monture, SetActorLink type 1 (conducteur) ou
//! 2 (passager) avec `rider_initiated`, texte de bouton vidé. Descente : SetActorLink type 0,
//! puis les clés 56 à 60 remises à zéro. La monture ne reçoit de métadonnées que si ses drapeaux
//! changent (cheval qui perd NO_AI, par exemple).
//!
//! Sièges : bedrock-samples `behavior_pack/entities/*.json` (`minecraft:rideable`) ; pour un
//! joueur, BDS ajoute 1.22001 en hauteur (bateau 1.02001, cochon 1.85001, cheval 2.3200102).
//!
//! Position : le client prédit le bateau, le cheval, le cochon et le chameau
//! (`ClientPredictedVehicle` dans PlayerAuthInput). La monture est placée sous le joueur,
//! siège retiré, comme Nukkit (`Player` : position − `getMountedOffset`). Le wagonnet est mené
//! par le serveur le long des rails.

use std::net::SocketAddr;

use mc_rs_proto::packets::entity::{link_type, EntityLink, SetActorLink};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, CorrectPlayerMovePrediction, MetadataValue};

use super::boat_motion::{BoatBody, BoatInput};
use super::state::{keys, types};
use super::{Ctx, RiderInput};
use crate::mob_entities::MobKind;
use crate::world::block_registry::BLOCKS;

/// Hauteur ajoutée au siège d'un joueur (BDS : bateau −0.2 → 1.02001).
const PLAYER_SEAT_LIFT: f32 = 1.22001;

/// Siège `seat` d'une monture qui porte `riders` passagers (bedrock-samples).
pub fn seat_position(kind: MobKind, seat: usize, riders: usize) -> [f32; 3] {
    match kind {
        MobKind::Boat if riders >= 2 => {
            if seat == 0 {
                [0.2, -0.2, 0.0]
            } else {
                [-0.6, -0.2, 0.0]
            }
        }
        MobKind::Boat | MobKind::Minecart => [0.0, -0.2, 0.0],
        MobKind::ChestBoat => [0.2, -0.2, 0.0],
        MobKind::Pig => [0.0, 0.63, 0.0],
        MobKind::Strider => [0.0, 1.7, -0.2],
        MobKind::Horse => [0.0, 1.1, -0.2],
        MobKind::Donkey => [0.0, 0.925, -0.2],
        MobKind::Mule => [0.0, 0.975, -0.2],
        MobKind::Llama => [0.0, 1.17, -0.3],
        MobKind::Camel => {
            if seat == 0 {
                [0.0, 1.905, 0.5]
            } else {
                [0.0, 1.905, -0.5]
            }
        }
        _ => [0.0, 0.0, 0.0],
    }
}

/// Siège d'un joueur : siège de la monture relevé de [`PLAYER_SEAT_LIFT`].
fn player_seat(kind: MobKind, seat: usize, riders: usize) -> [f32; 3] {
    let s = seat_position(kind, seat, riders);
    [s[0], s[1] + PLAYER_SEAT_LIFT, s[2]]
}

/// Seat offset turned by the vehicle's yaw (Bedrock convention): horizontal offset `[x, z]`.
fn turned_seat(seat: [f32; 3], yaw: f32) -> [f32; 2] {
    let (sin, cos) = yaw.to_radians().sin_cos();
    [seat[0] * cos - seat[2] * sin, seat[0] * sin + seat[2] * cos]
}

/// Eyes of a rider whose client predicts its vehicle: the input then carries the vehicle's position (BDS 1.26.70.3,
/// suite `montures`: a client that reports its seat is corrected every 6 inputs, one that reports the boat never),
/// and the player sits on its seat, turned by the vehicle's yaw.
pub fn rider_eyes(link: &super::PlayerLink, vehicle: [f32; 3], vehicle_yaw: f32) -> [f32; 3] {
    let [ox, oz] = turned_seat(link.seat, vehicle_yaw);
    [vehicle[0] + ox, vehicle[1] + link.seat[1], vehicle[2] + oz]
}

/// Sends the seat metadata of a player and keeps its seat in its link.
fn seat_player(
    ctx: &mut Ctx,
    addr: SocketAddr,
    kind: MobKind,
    seat: usize,
    riders: usize,
    riding: bool,
) {
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.entity_link.seat = if riding {
            player_seat(kind, seat, riders)
        } else {
            [0.0; 3]
        };
    }
    ctx.player_metadata(addr, seat_metadata(kind, seat, riders, riding));
}

fn is_boat(kind: MobKind) -> bool {
    matches!(kind, MobKind::Boat | MobKind::ChestBoat)
}

/// Métadonnées de siège d'un joueur (clés 56 à 60, valeurs de BDS).
fn seat_metadata(
    kind: MobKind,
    seat: usize,
    riders: usize,
    riding: bool,
) -> Vec<(u32, u32, MetadataValue)> {
    seat_entries(kind, riding.then(|| player_seat(kind, seat, riders)))
}

/// Métadonnées de siège (clés 56 à 60) d'un passager assis à `offset` de la monture `kind`, ou à pied
/// (`None`). BDS 1.26.66.1 : mêmes valeurs pour un joueur et pour un mob passager.
pub(super) fn seat_entries(
    kind: MobKind,
    offset: Option<[f32; 3]>,
) -> Vec<(u32, u32, MetadataValue)> {
    let (offset, lock, lock_degrees, has_rotation, rotation_degrees) = match offset {
        None => ([0.0; 3], 0, 0.0, 0, 0.0),
        Some(offset) if is_boat(kind) => (offset, 1, 90.0, 1, -90.0),
        Some(offset) => (offset, 0, 181.0, 0, 0.0),
    };
    vec![
        (keys::SEAT_OFFSET, types::VEC3, MetadataValue::Vec3(offset)),
        (
            keys::SEAT_LOCK_ROTATION,
            types::BYTE,
            MetadataValue::Byte(lock),
        ),
        (
            keys::SEAT_LOCK_ROTATION_DEGREES,
            types::FLOAT,
            MetadataValue::Float(lock_degrees),
        ),
        (
            keys::SEAT_HAS_ROTATION,
            types::BYTE,
            MetadataValue::Byte(has_rotation),
        ),
        (
            keys::SEAT_ROTATION_OFFSET_DEGREES,
            types::FLOAT,
            MetadataValue::Float(rotation_degrees),
        ),
    ]
}

/// Monture dont le joueur conducteur fixe la position.
fn steerable(kind: MobKind, saddled: bool, tamed: bool) -> bool {
    match kind {
        MobKind::Boat | MobKind::ChestBoat | MobKind::Minecart => true,
        MobKind::Pig | MobKind::Strider | MobKind::Camel => saddled,
        MobKind::Horse | MobKind::Donkey | MobKind::Mule => saddled && tamed,
        _ => false,
    }
}

/// Canne à carotte (cochon) ou à champignon (arpenteur) utilisée dans le vide en selle : la canne s'use d'un point
/// et la monture fait le son `boost` (BDS 1.26.70.3, `objets/sur-entite-warped_fungus_on_a_stick`).
// shortcut: la poussée de vitesse de la monture n'est pas appliquée (le client conduit la monture) ; à reprendre avec
// un relevé des positions d'un arpenteur relancé sur BDS.
pub fn boost(ctx: &mut Ctx, addr: SocketAddr, stick: &'static str) {
    let Some(vehicle) = ctx
        .connections
        .get(&addr)
        .and_then(|c| c.entity_link.vehicle)
    else {
        return;
    };
    let Some(mob) = ctx.mobs.get(vehicle) else {
        return;
    };
    // `minecraft:boostable` de `pig.json` et `strider.json` (bedrock-samples 1.26.70.3) : usure par accélération,
    // canne à pêche rendue quand le bâton casse (`replace_item`).
    // shortcut: le son de l'objet cassé et la canne rendue ne sont pas relevés sur BDS, à mesurer avec un bâton usé.
    let damage = match mob.kind {
        MobKind::Pig if stick == "minecraft:carrot_on_a_stick" => 2,
        MobKind::Strider if stick == "minecraft:warped_fungus_on_a_stick" => 1,
        _ => return,
    };
    if !mob.state.saddled {
        return;
    }
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.damage_held_item(damage);
        let slot = conn.inventory.held_slot as usize;
        if conn.has_finite_resources() && conn.inventory.slots[slot].item.is_air() {
            if let Some(rod) = crate::block::world::item_stack("minecraft:fishing_rod", 1) {
                conn.inventory_manager.set_slot(
                    &mut conn.inventory,
                    crate::inventory_manager::InvKey::Main,
                    slot,
                    rod,
                );
                conn.player.held_item_dirty = true;
            }
        }
    }
    ctx.mob_sound(vehicle, "boost");
}

pub(super) fn send_link(ctx: &mut Ctx, dimension: i32, link: EntityLink) {
    let bytes = SetActorLink { link }.encode();
    ctx.send_dimension(dimension, packet_id::SET_ACTOR_LINK, &bytes);
}

/// Le joueur monte sur la monture `target`.
pub fn mount(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let Some(conn) = ctx.connections.get(&addr) else {
        return;
    };
    if conn.entity_link.vehicle.is_some() {
        return;
    }
    let unique = conn.entity_unique_id;
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let kind = mob.kind;
    let seat = mob.state.riders.len();
    if seat >= super::plan::seat_count(kind) {
        return;
    }
    mob.state.riders.push(unique);
    let link = EntityLink {
        ridden_unique_id: mob.base.entity_unique_id,
        rider_unique_id: unique,
        link_type: if seat == 0 {
            link_type::RIDER
        } else {
            link_type::PASSENGER
        },
        immediate: false,
        rider_initiated: true,
        vehicle_angular_velocity: 0.0,
    };
    mob.base.links.push(link.clone());
    let flags_before = flags_of(&mob.base);
    let mut tamed_now = false;
    if seat == 0 {
        let wild_horse = matches!(
            kind,
            MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::Llama
        ) && mob.state.owner.is_none();
        if wild_horse {
            tamed_now = super::animals::try_tame_by_riding(mob, unique);
        }
        mob.state.player_controlled = steerable(kind, mob.state.saddled, mob.state.owner.is_some());
        if mob.state.player_controlled {
            // Le client simule la monture : elle ne doit pas être figée chez lui.
            mob.base.set_entity_flag(entity_flags::NO_AI, false);
            mob.base.velocity = [0.0; 3];
        }
    }
    let flags_changed = flags_of(&mob.base) != flags_before;
    let riders = mob.state.riders.clone();
    let dimension = mob.base.dimension;
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.entity_link.vehicle = Some(target);
    }

    seat_player(ctx, addr, kind, seat, riders.len(), true);
    // Le premier passager d'un bateau change de place quand le second monte.
    if is_boat(kind) && riders.len() == 2 {
        if let Some(first) = ctx.player_addr(riders[0]) {
            seat_player(ctx, first, kind, 0, 2, true);
        }
    }
    ctx.swing_interact(addr, target);
    ctx.mob_sound(target, "mount");
    send_link(ctx, dimension, link);
    if flags_changed {
        ctx.sync_mob(target, keys::FLAG_KEYS);
    }
    if tamed_now {
        ctx.actor_event(target, super::animals::event::TAMING_SUCCEEDED, 0);
    }
}

/// Le joueur descend de sa monture (Interact « quitter le véhicule », accroupi, départ).
pub fn dismount(ctx: &mut Ctx, addr: SocketAddr) {
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    let Some(vehicle) = conn.entity_link.vehicle.take() else {
        return;
    };
    let unique = conn.entity_unique_id;
    let Some(mob) = ctx.mobs.get_mut(vehicle) else {
        seat_player(ctx, addr, MobKind::Pig, 0, 0, false);
        return;
    };
    let kind = mob.kind;
    let flags_before = flags_of(&mob.base);
    let was_driver = mob.state.riders.first() == Some(&unique);
    mob.state.riders.retain(|r| *r != unique);
    mob.base.links.retain(|l| l.rider_unique_id != unique);
    if was_driver {
        mob.state.player_controlled = false;
        if kind.category() != crate::mob_entities::MobCategory::Object {
            mob.base.set_entity_flag(entity_flags::NO_AI, true);
        }
        mob.state.buck_timer = 0;
    }
    let link = EntityLink {
        ridden_unique_id: mob.base.entity_unique_id,
        rider_unique_id: unique,
        link_type: link_type::REMOVE,
        immediate: false,
        rider_initiated: true,
        vehicle_angular_velocity: 0.0,
    };
    let flags_changed = flags_of(&mob.base) != flags_before;
    let remaining = mob.state.riders.clone();
    let dimension = mob.base.dimension;
    send_link(ctx, dimension, link);
    seat_player(ctx, addr, kind, 0, 0, false);
    if is_boat(kind) && remaining.len() == 1 {
        if let Some(other) = ctx.player_addr(remaining[0]) {
            seat_player(ctx, other, kind, 0, 1, true);
        }
    }
    if flags_changed {
        ctx.sync_mob(vehicle, keys::FLAG_KEYS);
    }
}

/// Drapeaux d'une entité (clés 0 et 92), pour n'envoyer que ce qui a changé.
fn flags_of(base: &crate::entity::EntityBase) -> Vec<MetadataValue> {
    base.metadata
        .iter()
        .filter(|(key, _, _)| keys::FLAG_KEYS.contains(key))
        .map(|(_, _, value)| value.clone())
        .collect()
}

/// Monture courante d'un joueur, pour `movement.rs` : identifiant d'exécution, 0 si à pied.
pub fn on_auth_input(
    link: &mut super::PlayerLink,
    input: RiderInput,
    sneak_pressed: bool,
    boat_input: Option<BoatInput>,
) -> u64 {
    let Some(vehicle) = link.vehicle else {
        link.boat = None;
        return 0;
    };
    // Each input of a rider is one step of the boat the server moves (`[movement] simulate_boats`), whether the client
    // predicts the boat or not: BDS moves and corrects it the same way.
    if let Some(boat) = boat_input {
        link.boat_inputs.push(boat);
    }
    link.rider_input = Some(input);
    if sneak_pressed {
        link.dismount_requested = true;
    }
    vehicle
}

/// Fait suivre les montures : position prédite par le client, rails pour le wagonnet, et
/// cheval sauvage qui désarçonne.
pub fn tick(ctx: &mut Ctx) {
    type Rider = (SocketAddr, u64, Option<RiderInput>, i64, Vec<BoatInput>);
    let riders: Vec<Rider> = ctx
        .connections
        .iter_mut()
        .filter_map(|(a, c)| {
            let v = c.entity_link.vehicle?;
            let link = &mut c.entity_link;
            Some((
                *a,
                v,
                link.rider_input.take(),
                c.entity_unique_id,
                std::mem::take(&mut link.boat_inputs),
            ))
        })
        .collect();
    for (addr, vehicle, input, unique, boat_inputs) in riders {
        let Some(mob) = ctx.mobs.get_mut(vehicle) else {
            if let Some(c) = ctx.connections.get_mut(&addr) {
                c.entity_link.vehicle = None;
            }
            continue;
        };
        if mob.state.riders.first() != Some(&unique) {
            continue;
        }
        // Cheval sauvage : désarçonne son cavalier.
        if mob.state.buck_timer > 0 {
            mob.state.buck_timer -= 1;
            if mob.state.buck_timer == 0 {
                ctx.actor_event(vehicle, super::animals::event::TAMING_FAILED, 0);
                dismount(ctx, addr);
            }
            continue;
        }
        if !mob.state.player_controlled {
            continue;
        }
        if mob.kind == MobKind::Minecart {
            let forward = input.map(|i| (i.move_forward, i.yaw));
            if let Some(cache) = ctx.connections.get(&addr).map(|c| c.chunk_cache_handle()) {
                if let Ok(mut cache) = cache.lock() {
                    if let Some(m) = ctx.mobs.get_mut(vehicle) {
                        minecart_step(m, &mut cache, forward);
                    }
                }
            }
            broadcast_move(ctx, vehicle, None);
            continue;
        }
        if mob.kind == MobKind::Boat && !boat_inputs.is_empty() {
            drive_boat(ctx, addr, vehicle, boat_inputs);
            continue;
        }
        let Some(input) = input else {
            continue;
        };
        let (kind, riders) = (mob.kind, mob.state.riders.len());
        let yaw = input.vehicle_rotation.map(|r| r[1]).unwrap_or(input.yaw);
        // shortcut: réglage `[movement] simulate_boats` coupé (par défaut), le serveur reprend le bateau que le client
        // prédit sans le simuler ni le corriger en type 1 ; à retirer quand la simulation s'active par défaut, une fois la
        // suite `montures` entièrement conforme (doc 44, « Montures »).
        // A client that predicts its vehicle gives the vehicle's position (`rider_eyes`); otherwise its own, on the seat.
        let network = if input.predicted_vehicle.is_some() {
            input.position
        } else {
            let seat = player_seat(kind, 0, riders);
            let [ox, oz] = turned_seat(seat, yaw);
            [
                input.position[0] - ox,
                input.position[1] - seat[1],
                input.position[2] - oz,
            ]
        };
        let feet = [
            network[0],
            network[1] - mob.base.network_y_offset,
            network[2],
        ];
        let moved = (0..3).any(|i| (feet[i] - mob.base.position[i]).abs() > 0.001)
            || (yaw - mob.base.yaw).abs() > 0.1;
        if !moved {
            continue;
        }
        tracing::debug!(
            "monture {vehicle} : joueur {:?} -> pieds {feet:?}",
            input.position
        );
        mob.base.position = feet;
        mob.base.yaw = yaw;
        mob.base.head_yaw = yaw;
        broadcast_move(ctx, vehicle, Some(addr));
    }
}

/// Boat moved by the server from its rider's inputs (`boat_motion`), with the corrections of type 1 that follow.
fn drive_boat(ctx: &mut Ctx, addr: SocketAddr, vehicle: u64, inputs: Vec<BoatInput>) {
    let Some(conn) = ctx.connections.get_mut(&addr) else {
        return;
    };
    let cache = conn.chunk_cache_handle();
    let mut body = match conn.entity_link.boat.take() {
        Some((v, body)) if v == vehicle => body,
        _ => {
            let Some(mob) = ctx.mobs.get(vehicle) else {
                return;
            };
            BoatBody::new(mob.base.network_position(), mob.base.yaw)
        }
    };
    let mut corrections = Vec::new();
    if let Ok(mut cache) = cache.lock() {
        for input in &inputs {
            corrections.extend(body.step(&mut cache, input));
        }
    }
    for c in corrections {
        let payload = CorrectPlayerMovePrediction {
            prediction_type: CorrectPlayerMovePrediction::TYPE_VEHICLE,
            position: c.position,
            delta: c.delta,
            rotation: [0.0, c.yaw],
            vehicle_angular_velocity: Some(c.angular_velocity),
            on_ground: false,
            tick: c.tick,
        }
        .encode();
        ctx.send(addr, packet_id::CORRECT_PLAYER_MOVE_PREDICTION, &payload);
    }
    if let Some(mob) = ctx.mobs.get_mut(vehicle) {
        mob.base.position = [
            body.position[0],
            body.position[1] - mob.base.network_y_offset,
            body.position[2],
        ];
        mob.base.yaw = body.yaw;
        mob.base.head_yaw = body.yaw;
    }
    if let Some(conn) = ctx.connections.get_mut(&addr) {
        conn.entity_link.boat = Some((vehicle, body));
    }
    broadcast_move(ctx, vehicle, Some(addr));
}

/// MoveActorAbsolute d'une monture à ceux qui la voient, sauf le joueur qui la prédit.
fn broadcast_move(ctx: &mut Ctx, vehicle: u64, except: Option<SocketAddr>) {
    let Some(mob) = ctx.mobs.get(vehicle) else {
        return;
    };
    let unique = mob.base.entity_unique_id;
    let bytes = mob.base.move_absolute_packet(mob.base.on_ground, false);
    let addrs: Vec<SocketAddr> = ctx
        .connections
        .iter()
        .filter(|(a, c)| {
            Some(**a) != except && c.is_in_game() && c.visible_entities.contains(&unique)
        })
        .map(|(a, _)| *a)
        .collect();
    for a in addrs {
        ctx.send(a, packet_id::MOVE_ACTOR_ABSOLUTE, &bytes);
    }
}

// --- Wagonnet ---------------------------------------------------------------------------------

/// Vitesse maximale sur rail : 0.4 bloc par tick de jeu (Java `getMaxSpeed`), en ticks serveur.
const MINECART_MAX_SPEED: f32 = 0.4 / 5.0;
/// Poussée du joueur qui avance, frottement par tick serveur, pente.
const MINECART_PUSH: f32 = 0.002;
const MINECART_FRICTION: f32 = 0.9994;
const MINECART_SLOPE: f32 = 0.0078125 / 5.0;
/// Rail de propulsion alimenté : accélération par tick serveur.
const POWERED_BOOST: f32 = 0.06 / 5.0;

/// Sorties d'un rail selon `rail_direction` (0 nord-sud, 1 est-ouest, 2..5 montées vers l'est,
/// l'ouest, le nord, le sud, 6..9 virages sud-est, sud-ouest, nord-ouest, nord-est).
/// Directions en (dx, dz) ; la seconde sortie d'une montée est la sortie haute.
pub fn rail_exits(shape: i32) -> Option<([i32; 2], [i32; 2])> {
    const N: [i32; 2] = [0, -1];
    const S: [i32; 2] = [0, 1];
    const E: [i32; 2] = [1, 0];
    const W: [i32; 2] = [-1, 0];
    Some(match shape {
        0 => (N, S),
        1 => (W, E),
        2 => (W, E),
        3 => (E, W),
        4 => (S, N),
        5 => (N, S),
        6 => (S, E),
        7 => (S, W),
        8 => (N, W),
        9 => (N, E),
        _ => return None,
    })
}

fn rail_at(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    x: i32,
    y: i32,
    z: i32,
) -> Option<(u32, i32)> {
    let id = cache.get_block(x, y, z);
    let name = BLOCKS.name_for(id)?;
    if !matches!(
        name,
        "minecraft:rail"
            | "minecraft:golden_rail"
            | "minecraft:detector_rail"
            | "minecraft:activator_rail"
    ) {
        return None;
    }
    let shape = crate::world::block_state_lookup::state_int(id, "rail_direction")?;
    Some((id, shape))
}

/// Choisit la sortie d'un rail pour un wagonnet qui roule selon `heading`.
pub fn exit_for(shape: i32, heading: [f32; 2]) -> [f32; 2] {
    let Some((a, b)) = rail_exits(shape) else {
        return heading;
    };
    let dot = |d: [i32; 2]| d[0] as f32 * heading[0] + d[1] as f32 * heading[1];
    // On entre par le côté opposé au cap : la sortie est celle qui suit le mieux le cap,
    // en virage celle qui n'est pas le côté d'entrée.
    let (da, db) = (dot(a), dot(b));
    let out = if da >= db { a } else { b };
    [out[0] as f32, out[1] as f32]
}

/// Un tick serveur de wagonnet : avance sur le rail, suit virages et pentes.
pub fn minecart_step(
    mob: &mut crate::mob_entities::MobEntity,
    cache: &mut crate::world::chunk_cache::ChunkCache,
    forward: Option<(f32, f32)>,
) {
    let pos = mob.base.position;
    let (bx, by, bz) = (
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    );
    let Some((rail_id, shape)) =
        rail_at(cache, bx, by, bz).or_else(|| rail_at(cache, bx, by - 1, bz))
    else {
        mob.base.velocity = [0.0; 3];
        return;
    };
    let rail_y = if rail_at(cache, bx, by, bz).is_some() {
        by
    } else {
        by - 1
    };
    let mut speed = (mob.base.velocity[0].powi(2) + mob.base.velocity[2].powi(2)).sqrt();
    let mut heading = if speed > 1e-4 {
        [mob.base.velocity[0] / speed, mob.base.velocity[2] / speed]
    } else {
        [0.0, 0.0]
    };
    // Le joueur qui avance pousse dans le sens de son regard.
    if let Some((move_forward, yaw)) = forward {
        if move_forward > 0.1 {
            let (s, c) = yaw.to_radians().sin_cos();
            let look = [-s, c];
            if speed < 1e-4 {
                heading = exit_for(shape, look);
            }
            let along = heading[0] * look[0] + heading[1] * look[1];
            speed += MINECART_PUSH * along.signum();
            if speed < 0.0 {
                speed = -speed;
                heading = [-heading[0], -heading[1]];
            }
        }
    }
    if heading == [0.0, 0.0] {
        return;
    }
    heading = exit_for(shape, heading);
    // Pente : la gravité tire vers la sortie basse.
    if (2..=5).contains(&shape) {
        let (_, high) = rail_exits(shape).unwrap_or(([0, 0], [0, 0]));
        let up = heading[0] * high[0] as f32 + heading[1] * high[1] as f32;
        speed -= MINECART_SLOPE * up.signum();
    }
    if BLOCKS.name_for(rail_id) == Some("minecraft:golden_rail") {
        let powered =
            crate::world::block_state_lookup::state_int(rail_id, "rail_data_bit") == Some(1);
        if powered {
            speed += POWERED_BOOST;
        } else {
            speed *= 0.5;
        }
    }
    speed = (speed * MINECART_FRICTION).clamp(0.0, MINECART_MAX_SPEED);
    let mut next = [
        pos[0] + heading[0] * speed,
        pos[1],
        pos[2] + heading[1] * speed,
    ];
    // Rail droit : le wagonnet reste au milieu de la voie.
    if heading[0].abs() > 0.5 {
        next[2] = bz as f32 + 0.5;
    } else {
        next[0] = bx as f32 + 0.5;
    }
    // Hauteur : sur une montée, proportionnelle à l'avancée dans le bloc vers la sortie haute.
    next[1] = rail_y as f32;
    if (2..=5).contains(&shape) {
        let (_, high) = rail_exits(shape).unwrap_or(([0, 0], [0, 0]));
        let fx = next[0] - bx as f32;
        let fz = next[2] - bz as f32;
        let t = match high {
            [1, 0] => fx,
            [-1, 0] => 1.0 - fx,
            [0, 1] => fz,
            _ => 1.0 - fz,
        };
        next[1] = rail_y as f32 + t.clamp(0.0, 1.0);
    }
    let (nx, nz) = (next[0].floor() as i32, next[2].floor() as i32);
    if (nx, nz) != (bx, bz) {
        // Bloc suivant : un rail au même niveau, un cran plus haut ou plus bas, sinon arrêt.
        let found = [0, 1, -1]
            .iter()
            .find_map(|dy| rail_at(cache, nx, rail_y + dy, nz).map(|_| rail_y + dy));
        match found {
            Some(y) if y < rail_y => next[1] = y as f32 + 1.0,
            Some(_) => {}
            None => {
                speed = 0.0;
                next = pos;
            }
        }
    }
    mob.base.velocity = [heading[0] * speed, 0.0, heading[1] * speed];
    mob.base.position = next;
    mob.base.yaw = -heading[0].atan2(-heading[1]).to_degrees();
    mob.base.on_ground = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_seat_matches_bds() {
        // BDS 1.26.52.3 : bateau 1.02001, cochon 1.85001, cheval (0, 2.3200102, −0.2).
        assert!((player_seat(MobKind::Boat, 0, 1)[1] - 1.02001).abs() < 1e-5);
        assert!((player_seat(MobKind::Pig, 0, 1)[1] - 1.85001).abs() < 1e-5);
        let horse = player_seat(MobKind::Horse, 0, 1);
        assert!((horse[1] - 2.32001).abs() < 1e-4 && (horse[2] + 0.2).abs() < 1e-6);
        // Deux passagers dans un bateau : sièges avant et arrière.
        assert_eq!(seat_position(MobKind::Boat, 0, 2)[0], 0.2);
        assert_eq!(seat_position(MobKind::Boat, 1, 2)[0], -0.6);
    }

    #[test]
    fn rider_eyes_sit_on_the_seat_of_a_predicted_boat() {
        let link = super::super::PlayerLink {
            seat: player_seat(MobKind::Boat, 0, 2),
            ..Default::default()
        };
        // Front seat (x 0.2) of a boat turned by 90 degrees: 0.2 towards +z.
        let eyes = rider_eyes(&link, [10.0, 63.9, -4.0], 90.0);
        assert!((eyes[0] - 10.0).abs() < 1e-5);
        assert!((eyes[1] - 64.92001).abs() < 1e-4);
        assert!((eyes[2] + 3.8).abs() < 1e-5);
    }

    #[test]
    fn curves_turn_the_minecart() {
        // Virage sud-est (6) : arrivé vers le nord (cap −z), on repart vers l'est.
        assert_eq!(exit_for(6, [0.0, -1.0]), [1.0, 0.0]);
        // Arrivé vers l'ouest (cap −x), on repart vers le sud.
        assert_eq!(exit_for(6, [-1.0, 0.0]), [0.0, 1.0]);
        // Rail droit nord-sud : le cap est gardé.
        assert_eq!(exit_for(0, [0.0, 1.0]), [0.0, 1.0]);
    }
}
