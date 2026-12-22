//! Interactions des joueurs avec les entités : clic droit sur un mob (nourrir, apprivoiser,
//! tondre, traire, laisse, étiquette, selle…), montures (bateau, wagonnet, cochon, cheval,
//! chameau), commerce avec les villageois, golems construits, porte-armure.
//!
//! Les paquets arrivent dans `connection/` (Interact, transaction sur entité, PlayerAuthInput,
//! pose d'objet sur un bloc) et sont mis en attente dans [`PlayerLink`] ; `server/` appelle
//! ensuite [`process_player`] avec le [`Ctx`], qui a accès aux autres joueurs et aux mobs.
//! [`tick`] fait vivre ce qui dure (cœurs, laisses, montures, réapprovisionnement).
//!
//! Formats et effets : `dev-docs/07-ENTITY-SYSTEM.md` (relevés BDS 1.26.52.3 et 1.26.66.1).

pub mod allay;
pub mod animals;
pub mod armor_stand;
pub mod boat_motion;
pub mod eggs;
pub mod entity_inventory;
pub mod golems;
pub mod mob_riding;
pub mod objects;
pub mod paintings;
pub mod plan;
pub mod riding;
pub mod spawn_rolls;
pub mod state;
pub mod trading;
pub mod villager_life;

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::entity::interact_action;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemStack, MetadataValue, SetActorData};
use mc_rs_raknet::{RakNetServer, Reliability};

use crate::connection::Connection;
use crate::inventory_manager::InvKey;
use crate::item_entities::ItemEntityManager;
use crate::mob_entities::MobEntityManager;
use crate::passive_entities::PassiveEntityManager;
use crate::server_state::ServerState;

/// Demande d'un joueur, posée par `connection/` et traitée par [`process_player`].
#[derive(Clone, Debug)]
pub enum PlayerRequest {
    /// Clic droit sur une entité (transaction UseItemOnEntity, action 0), à la position `click`
    /// (coordonnées du monde, comme les lit BDS).
    UseEntity { target: u64, click: [f32; 3] },
    /// Clic gauche sur une entité : seuls les objets (bateau, wagonnet, porte-armure) sont
    /// traités ici, les mobs passent par le combat.
    Interact { action: u8, target: u64 },
    /// Objet posé sur un bloc : bateau, wagonnet, porte-armure.
    PlaceObject {
        item: &'static str,
        position: [f32; 3],
        yaw: f32,
        slot: usize,
    },
    /// Peinture posée sur la face `face` du bloc `block`.
    PlacePainting {
        block: [i32; 3],
        face: i32,
        slot: usize,
    },
    /// Mob sorti d'un œuf d'apparition posé sur un bloc.
    SpawnEgg {
        kind: crate::mob_entities::MobKind,
        position: [f32; 3],
        slot: usize,
    },
    /// Créature sortie d'un seau vidé (le seau et l'eau sont déjà traités par `connection/buckets.rs`).
    SpawnFromBucket {
        kind: crate::mob_entities::MobKind,
        position: [f32; 3],
        spawn_sound: bool,
    },
    /// Canne à carotte ou à champignon utilisée dans le vide par un joueur en selle (`riding::boost`).
    BoostMount { stick: &'static str },
    /// Golem construit (blocs déjà retirés par la pose).
    SpawnGolem {
        kind: crate::mob_entities::MobKind,
        position: [f32; 3],
    },
    /// Interact 6 (ouvrir l'inventaire) visant une autre entité que le joueur : sa monture.
    OpenInventory { target: u64 },
    /// Cases changées dans la fenêtre de la monture `runtime_id`.
    EntitySlots {
        runtime_id: u64,
        writes: Vec<(usize, ItemStack)>,
    },
}

/// Entrées du joueur sur sa monture, relevées dans PlayerAuthInput.
#[derive(Clone, Copy, Debug, Default)]
pub struct RiderInput {
    pub position: [f32; 3],
    pub yaw: f32,
    /// Rotation de la monture prédite par le client (bateau), en degrés.
    pub vehicle_rotation: Option<[f32; 2]>,
    /// Monture dont le client prédit la position (identifiant unique).
    pub predicted_vehicle: Option<i64>,
    pub move_forward: f32,
}

/// Ce que l'interaction avec les entités garde pour un joueur (champ de `Connection`).
#[derive(Default)]
pub struct PlayerLink {
    /// Monture (identifiant d'exécution du mob).
    pub vehicle: Option<u64>,
    pub requests: Vec<PlayerRequest>,
    /// Texte du bouton affiché (clé 100), pour ne renvoyer que les changements.
    pub interact_text: String,
    /// Dernière entrée de conduite reçue, consommée par le tick.
    pub rider_input: Option<RiderInput>,
    /// Le joueur s'est accroupi alors qu'il était monté : il descend.
    pub dismount_requested: bool,
    /// Villageois avec qui le joueur commerce (identifiant d'exécution).
    pub trading_with: Option<u64>,
    /// Player's seat above its vehicle (`SEAT_OFFSET` sent to it), zero on foot: places its eyes when the client gives
    /// the vehicle's position (`riding::rider_eyes`).
    pub seat: [f32; 3],
    /// Inputs of a boat driven by this player, in order, waiting for the riding tick (`[movement] simulate_boats`).
    pub boat_inputs: Vec<boat_motion::BoatInput>,
    /// Boat this player drives (runtime id), as the server moves it (`[movement] simulate_boats`).
    pub boat: Option<(u64, boat_motion::BoatBody)>,
}

/// Accès aux joueurs et aux entités pendant le traitement.
pub struct Ctx<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub mobs: &'a mut MobEntityManager,
    pub items: &'a mut ItemEntityManager,
    pub passive: &'a mut PassiveEntityManager,
    pub server_state: &'a ServerState,
}

impl Ctx<'_> {
    /// Interaction statistic (`LegacyTelemetryEvent` `Interaction`) sent to the player who interacted with the mob
    /// `target`, which the client uses for its achievements. BDS 1.26.70.3 puts the low byte of the mob's
    /// `ActorType`, its `Variant` metadata and a colour of 0 in every measured case, a sheep already dyed included
    /// (`succes` suite).
    pub fn send_interaction(&mut self, addr: SocketAddr, target: u64, interaction_type: u8) {
        let Some(mob) = self.mobs.get(target) else {
            return;
        };
        let Some(actor_unique_id) = self.connections.get(&addr).map(|c| c.entity_unique_id) else {
            return;
        };
        let event = mc_rs_proto::packets::telemetry::EntityInteractEvent {
            actor_unique_id,
            interacted_unique_id: mob.base.entity_unique_id,
            interaction_type,
            actor_type: crate::actor_types::value(mob.kind.actor_type()).unwrap_or(1) & 0xff,
            variant: state::meta_int(&mob.base, state::keys::VARIANT).unwrap_or(0),
            colour: 0,
        };
        self.send(addr, packet_id::LEGACY_TELEMETRY_EVENT, &event.encode());
    }

    /// Envoie un paquet à un joueur.
    pub fn send(&mut self, addr: SocketAddr, id: u32, payload: &[u8]) {
        if let Some(conn) = self.connections.get_mut(&addr) {
            if conn.is_in_game() {
                let pkt = conn.encode_compressed_packet(id, payload);
                let prep = conn.prepare_for_send(pkt);
                self.raknet
                    .send_to_session(&addr, prep, Reliability::ReliableOrdered, true);
            }
        }
    }

    /// Envoie un paquet aux joueurs qui voient l'entité `unique_id` (mob ou objet).
    pub fn send_viewers(&mut self, unique_id: i64, id: u32, payload: &[u8]) {
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.is_in_game() && c.visible_entities.contains(&unique_id))
            .map(|(a, _)| *a)
            .collect();
        for addr in addrs {
            self.send(addr, id, payload);
        }
    }

    /// Envoie un paquet à tous les joueurs de la dimension `dimension`.
    pub fn send_dimension(&mut self, dimension: i32, id: u32, payload: &[u8]) {
        let addrs: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.is_in_game() && c.current_dimension == dimension)
            .map(|(a, _)| *a)
            .collect();
        for addr in addrs {
            self.send(addr, id, payload);
        }
    }

    /// Métadonnées `keys` d'un mob, à ceux qui le voient (BDS n'envoie que les clés modifiées).
    pub fn sync_mob(&mut self, runtime_id: u64, keys: &[u32]) {
        let Some(mob) = self.mobs.get(runtime_id) else {
            return;
        };
        let unique = mob.base.entity_unique_id;
        let metadata: Vec<_> = mob
            .base
            .metadata
            .iter()
            .filter(|(k, _, _)| keys.contains(k))
            .cloned()
            .collect();
        if metadata.is_empty() {
            return;
        }
        let bytes = SetActorData {
            runtime_entity_id: runtime_id,
            metadata,
            tick: 0,
        }
        .encode();
        self.send_viewers(unique, packet_id::SET_ACTOR_DATA, &bytes);
    }

    /// Bras du joueur qui s'anime après un clic droit réussi sur l'entité `target` (Animate, source
    /// « interact ») : BDS 1.26.66.1 l'envoie après chaque interaction (`breed2.json`, `llamainv.json`,
    /// `objects2.json`).
    pub fn swing_interact(&mut self, addr: SocketAddr, target: u64) {
        let (Some(conn), Some(mob)) = (self.connections.get(&addr), self.mobs.get(target)) else {
            return;
        };
        let bytes = crate::combat_packets::arm_swing_from(conn.entity_runtime_id, Some("interact"));
        let dimension = mob.base.dimension;
        self.send_dimension(dimension, packet_id::ANIMATE, &bytes);
    }

    /// ActorEvent d'un mob (cœurs, fumée d'apprivoisement…).
    pub fn actor_event(&mut self, runtime_id: u64, event: u32, data: i32) {
        let Some(unique) = self.mobs.get(runtime_id).map(|m| m.base.entity_unique_id) else {
            return;
        };
        let bytes = crate::combat_packets::encode_actor_event(runtime_id, event, data);
        self.send_viewers(unique, packet_id::ACTOR_EVENT, &bytes);
    }

    /// Son émis par un mob (`LevelSoundEvent` avec le type d'entité, comme BDS).
    pub fn mob_sound(&mut self, runtime_id: u64, sound: &'static str) {
        let Some(mob) = self.mobs.get(runtime_id) else {
            return;
        };
        let (pos, unique, ty, baby, dim) = (
            mob.base.network_position(),
            mob.base.entity_unique_id,
            mob.kind.actor_type(),
            mob.baby,
            mob.base.dimension,
        );
        let bytes =
            mc_rs_proto::packets::world::LevelSoundEvent::actor_sound(sound, pos, ty, unique, baby)
                .encode();
        self.send_dimension(dim, packet_id::LEVEL_SOUND_EVENT, &bytes);
    }

    /// Objet lâché dans le monde, dans la dimension `dimension`.
    pub fn drop_item(&mut self, dimension: i32, position: [f32; 3], item: ItemStack) {
        crate::spawn_and_broadcast_item_entity(
            "entity-interact",
            self.connections,
            self.raknet,
            self.items,
            crate::item_entities::PendingItemEntitySpawn::with_scatter(item, position)
                .with_dimension(dimension),
        );
    }

    /// Orbes d'expérience.
    pub fn drop_xp(&mut self, dimension: i32, position: [f32; 3], amount: u32) {
        for size in crate::passive_entities::split_into_orb_sizes(amount) {
            crate::spawn_and_broadcast_xp_orb(
                self.connections,
                self.raknet,
                self.passive,
                dimension,
                position,
                size,
            );
        }
    }

    /// Adresse du joueur d'identifiant unique `unique_id`.
    pub fn player_addr(&self, unique_id: i64) -> Option<SocketAddr> {
        self.connections
            .iter()
            .find(|(_, c)| c.is_in_game() && c.entity_unique_id == unique_id)
            .map(|(a, _)| *a)
    }

    /// Remplace l'objet tenu en main.
    pub fn set_held(&mut self, addr: SocketAddr, item: ItemStack) {
        let Some(conn) = self.connections.get_mut(&addr) else {
            return;
        };
        let slot = conn.inventory.held_slot as usize;
        conn.inventory_manager
            .set_slot(&mut conn.inventory, InvKey::Main, slot, item);
    }

    /// Objet tenu en main.
    pub fn held(&self, addr: SocketAddr) -> ItemStack {
        self.connections
            .get(&addr)
            .map(|c| c.inventory.held_item().item.clone())
            .unwrap_or(ItemStack::AIR)
    }

    pub fn survival(&self, addr: SocketAddr) -> bool {
        self.connections
            .get(&addr)
            .is_some_and(|c| c.gamemode == 0 || c.gamemode == 2)
    }

    /// Retire `count` objets de la main (sauf en créatif).
    pub fn consume_held(&mut self, addr: SocketAddr, count: u16) {
        if !self.survival(addr) {
            return;
        }
        let Some(conn) = self.connections.get_mut(&addr) else {
            return;
        };
        let slot = conn.inventory.held_slot as usize;
        let current = conn.inventory.slots[slot].item.clone();
        let next = if current.count <= count {
            ItemStack::AIR
        } else {
            ItemStack {
                count: current.count - count,
                ..current
            }
        };
        conn.inventory_manager
            .set_slot(&mut conn.inventory, InvKey::Main, slot, next);
    }

    /// Remplace un objet tenu par un autre (seau → seau de lait) : la main garde le reste
    /// de la pile et le nouvel objet va dans l'inventaire.
    pub fn exchange_held(&mut self, addr: SocketAddr, result: ItemStack) {
        let creative = !self.survival(addr);
        let Some(conn) = self.connections.get_mut(&addr) else {
            return;
        };
        let slot = conn.inventory.held_slot as usize;
        let current = conn.inventory.slots[slot].item.clone();
        if creative {
            if !conn
                .inventory_manager
                .add_item_to_main(&mut conn.inventory, result.clone())
            {
                let (dim, pos) = (conn.current_dimension, conn.position);
                self.drop_item(dim, pos, result);
            }
            return;
        }
        if current.count <= 1 {
            conn.inventory_manager
                .set_slot(&mut conn.inventory, InvKey::Main, slot, result);
            return;
        }
        let rest = ItemStack {
            count: current.count - 1,
            ..current
        };
        conn.inventory_manager
            .set_slot(&mut conn.inventory, InvKey::Main, slot, rest);
        if !conn
            .inventory_manager
            .add_item_to_main(&mut conn.inventory, result.clone())
        {
            let (dim, pos) = (conn.current_dimension, conn.position);
            self.drop_item(dim, pos, result);
        }
    }

    /// Envoie au joueur et aux autres joueurs de sa dimension des métadonnées du joueur.
    pub fn player_metadata(&mut self, addr: SocketAddr, metadata: Vec<(u32, u32, MetadataValue)>) {
        let Some(conn) = self.connections.get(&addr) else {
            return;
        };
        let (rid, dim) = (conn.entity_runtime_id, conn.current_dimension);
        let bytes = SetActorData {
            runtime_entity_id: rid,
            metadata,
            tick: 0,
        }
        .encode();
        self.send_dimension(dim, packet_id::SET_ACTOR_DATA, &bytes);
    }

    /// Texte du bouton d'interaction (clé 100) et son octet 141, envoyés au joueur seul quand le
    /// texte change.
    pub fn set_interact_text(&mut self, addr: SocketAddr, text: &str) {
        let Some(conn) = self.connections.get_mut(&addr) else {
            return;
        };
        if conn.entity_link.interact_text == text {
            return;
        }
        conn.entity_link.interact_text = text.to_string();
        let bytes = SetActorData {
            runtime_entity_id: conn.entity_runtime_id,
            metadata: vec![
                (
                    state::keys::INTERACT_TEXT,
                    state::types::STRING,
                    MetadataValue::String(text.to_string()),
                ),
                (
                    state::keys::INTERACT_TEXT_SHOWN,
                    state::types::BYTE,
                    MetadataValue::Byte(u8::from(!text.is_empty())),
                ),
            ],
            tick: 0,
        }
        .encode();
        self.send(addr, packet_id::SET_ACTOR_DATA, &bytes);
    }

    pub fn rule(&self, name: &str) -> bool {
        self.server_state.game_rules.bool(name)
    }
}

/// Traite les demandes d'un joueur posées pendant la lecture de ses paquets.
pub fn process_player(ctx: &mut Ctx, addr: SocketAddr) {
    let (requests, trade_events) = match ctx.connections.get_mut(&addr) {
        Some(conn) => (
            std::mem::take(&mut conn.entity_link.requests),
            conn.inventory_manager.trade.take_events(),
        ),
        None => return,
    };
    for request in requests {
        match request {
            PlayerRequest::UseEntity { target, click } => use_entity(ctx, addr, target, click),
            PlayerRequest::Interact { action, target } => match action {
                interact_action::MOUSE_OVER_ENTITY => hover(ctx, addr, target),
                interact_action::LEAVE_VEHICLE => riding::dismount(ctx, addr),
                _ => {}
            },
            PlayerRequest::PlaceObject {
                item,
                position,
                yaw,
                slot,
            } => objects::place(ctx, addr, item, position, yaw, slot),
            PlayerRequest::PlacePainting { block, face, slot } => {
                paintings::place(ctx, addr, block, face, slot)
            }
            PlayerRequest::SpawnEgg {
                kind,
                position,
                slot,
            } => eggs::spawn(ctx, addr, kind, position, slot),
            PlayerRequest::SpawnFromBucket {
                kind,
                position,
                spawn_sound,
            } => eggs::spawn_from_bucket(ctx, addr, kind, position, spawn_sound),
            PlayerRequest::BoostMount { stick } => riding::boost(ctx, addr, stick),
            PlayerRequest::SpawnGolem { kind, position } => {
                golems::spawn(ctx, addr, kind, position)
            }
            PlayerRequest::OpenInventory { target } => entity_inventory::open(ctx, addr, target),
            PlayerRequest::EntitySlots { runtime_id, writes } => {
                entity_inventory::apply_writes(ctx, runtime_id, writes)
            }
        }
    }
    let dismount = ctx
        .connections
        .get_mut(&addr)
        .map(|c| std::mem::take(&mut c.entity_link.dismount_requested))
        .unwrap_or(false);
    if dismount {
        riding::dismount(ctx, addr);
    }
    trading::on_events(ctx, addr, trade_events);
}

/// Survol d'une entité : texte du bouton selon ce que ferait un clic.
fn hover(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let text = action_for(ctx, addr, target)
        .map(|a| a.text())
        .unwrap_or("");
    ctx.set_interact_text(addr, text);
}

fn action_for(ctx: &Ctx, addr: SocketAddr, target: u64) -> Option<plan::Action> {
    let conn = ctx.connections.get(&addr)?;
    let mob = ctx.mobs.get(target)?;
    let held = conn.inventory.held_item().item.clone();
    plan::plan(
        mob,
        &plan::Clicker {
            unique_id: conn.entity_unique_id,
            held: &held,
            riding: conn.entity_link.vehicle.is_some(),
            sneaking: conn.sneaking(),
        },
    )
}

/// Clic droit sur une entité.
fn use_entity(ctx: &mut Ctx, addr: SocketAddr, target: u64, click: [f32; 3]) {
    // Le porte-armure s'habille sans bouton d'action.
    if let Some(feet) = ctx
        .mobs
        .get(target)
        .filter(|m| m.kind == crate::mob_entities::MobKind::ArmorStand)
        .map(|m| m.base.position[1])
    {
        armor_stand::interact(ctx, addr, target, click[1] - feet);
        return;
    }
    let Some(action) = action_for(ctx, addr, target) else {
        return;
    };
    use plan::Action;
    match action {
        Action::Ride(_) => riding::mount(ctx, addr, target),
        Action::Feed => animals::on_feed(ctx, addr, target),
        Action::Tame => animals::on_tame(ctx, addr, target),
        Action::Sit | Action::Stand => animals::on_sit(ctx, target, action == Action::Sit),
        Action::Shear => animals::on_shear(ctx, addr, target),
        Action::Milk | Action::Stew => animals::on_milk(ctx, addr, target, action == Action::Stew),
        Action::Dye(color) => animals::on_dye(ctx, addr, target, color),
        Action::Name => animals::on_name(ctx, addr, target),
        Action::Leash => animals::on_leash(ctx, addr, target),
        Action::Unleash => animals::unleash(ctx, target, true),
        Action::Saddle => animals::on_saddle(ctx, addr, target),
        Action::AttachChest => animals::on_chest(ctx, addr, target),
        Action::EquipBody(_) => entity_inventory::on_equip_body(ctx, addr, target),
        Action::OpenInventory => entity_inventory::open(ctx, addr, target),
        Action::Trade => trading::open(ctx, addr, target),
        Action::Repair => golems::repair(ctx, addr, target),
        Action::Allay => allay::on_interact(ctx, addr, target),
        Action::Cure => crate::zombification::on_cure(ctx, addr, target),
    }
    // La montée, l'armure posée et l'allay animent le bras au milieu de leurs paquets, comme BDS.
    if !matches!(
        action,
        Action::Ride(_) | Action::EquipBody(_) | Action::Allay
    ) {
        ctx.swing_interact(addr, target);
    }
    // Le bouton suit l'état après l'action (BDS renvoie le texte suivant ou "").
    let text = action_for(ctx, addr, target)
        .map(|a| a.text())
        .unwrap_or("");
    ctx.set_interact_text(addr, text);
}

/// Clic gauche sur une entité. Renvoie `true` si l'entité est un objet traité ici
/// (bateau, wagonnet, porte-armure) : le combat ne s'en occupe pas.
pub fn on_attack(ctx: &mut Ctx, addr: SocketAddr, target: u64) -> bool {
    if paintings::hit(ctx, addr, target) {
        return true;
    }
    let Some(kind) = ctx.mobs.get(target).map(|m| m.kind) else {
        return false;
    };
    if kind.category() != crate::mob_entities::MobCategory::Object {
        return false;
    }
    objects::hit(ctx, addr, target);
    true
}

/// Tick des interactions (cœurs, laisses, montures, villageois), à chaque tick serveur.
pub fn tick(ctx: &mut Ctx) {
    static SERVER_TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let server_tick = SERVER_TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    animals::tick(ctx, server_tick);
    riding::tick(ctx);
    objects::tick(ctx);
    if server_tick.is_multiple_of(5) {
        paintings::tick(ctx);
    }
    if server_tick.is_multiple_of(5) {
        villager_life::tick(ctx, server_tick / 5);
        allay::tick(ctx);
    }
}

/// Un joueur quitte le serveur : il descend de sa monture, ferme son commerce et les mobs cessent de le
/// viser.
pub fn on_player_leave(ctx: &mut Ctx, addr: SocketAddr) {
    riding::dismount(ctx, addr);
    let Some(runtime) = ctx.connections.get(&addr).map(|c| c.entity_runtime_id) else {
        return;
    };
    ctx.mobs.forget_player(runtime);
    // BDS 1.26.66.1 garde la laisse d'un joueur parti : le mob reste attaché à son identifiant (sauvegarde
    // et reconnexion relevées), sans être tiré.
    trading::close_for(ctx, addr);
}
