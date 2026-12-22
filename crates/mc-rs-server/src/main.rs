#[allow(dead_code)]
pub mod actor_types;
pub mod ai;
#[allow(dead_code)]
pub mod armor;
#[allow(dead_code)]
pub mod attribute;
pub mod bds_packets;
#[allow(dead_code)]
pub mod biomes_registry;
pub mod biomes_vanilla;
pub mod block;
pub mod block_attachment;
#[allow(dead_code)]
pub mod block_break;
#[allow(dead_code)]
pub mod block_entities;
pub mod block_liquid;
#[allow(dead_code)]
pub mod brewing;
pub mod bundle;
#[allow(dead_code)]
pub mod combat_packets;
#[allow(dead_code)]
mod commands;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod connection;
mod console_bridge;
#[allow(dead_code)]
pub mod crafting;
pub mod creative_content;
#[allow(dead_code)]
pub mod dimensions;
pub mod dragon_fight_effects;
pub mod dragon_fight_manager;
#[allow(dead_code)]
pub mod durability;
#[allow(dead_code)]
pub mod dyes;
mod effect_reactions;
#[allow(dead_code)]
pub mod effects;
#[allow(dead_code)]
pub mod enchantments;
#[allow(dead_code)]
pub mod entities_vanilla;
#[allow(dead_code)]
mod entity;
pub mod entity_culling;
mod entity_interact;
pub mod entity_moves;
pub mod entity_properties;
mod entity_storage;
#[allow(dead_code)]
pub mod event;
#[allow(dead_code)]
pub mod explosion;
#[allow(dead_code)]
pub mod form_api;
#[allow(dead_code)]
pub mod game_rules;
mod gen_bench;
mod hopper_minecart;
#[allow(dead_code)]
pub mod inventory;
mod inventory_dump;
#[allow(dead_code)]
pub mod inventory_manager;
#[allow(dead_code)]
mod item_entities;
pub mod item_extra_data;
#[allow(dead_code)]
mod item_migration_data;
mod item_registry;
mod item_upgrade;
pub mod items_vanilla;
pub mod level_dat;
mod lightning;
#[allow(dead_code)]
pub mod liquid_flow;
mod liquid_push;
pub mod liquids;
pub mod logging;
pub mod loot_table;
pub mod mace;
mod map;
#[allow(dead_code)]
mod menu_forge;
#[allow(dead_code)]
pub mod mineshaft;
mod mob_beehive;
pub mod mob_crossbow;
pub mod mob_definitions;
pub mod mob_effects;
mod mob_entities;
pub mod mob_equipment;
#[allow(dead_code)]
pub mod mob_hp;
pub mod mob_metadata;
pub mod mob_network;
pub mod mob_physics;
pub mod mob_projectiles;
pub mod mob_push;
#[allow(dead_code)]
pub mod mob_spawner;
pub mod mob_spells;
pub mod mob_teleport;
pub mod mob_vs_mob;
pub mod mob_water;
pub mod mob_wither;
#[allow(dead_code)]
pub mod mob_xp;
#[allow(dead_code)]
pub mod nether_portal;
pub mod nethernet;
mod object_entities;
mod ominous_item_spawner;
#[allow(dead_code)]
pub mod pack_encoder;
pub mod painting;
#[allow(dead_code)]
pub mod passive_entities;
#[allow(dead_code)]
pub mod player;
pub mod player_data;
#[allow(dead_code)]
pub mod player_registry;
pub mod player_slots;
#[allow(dead_code)]
pub mod position;
pub mod projectile;
#[allow(dead_code)]
pub mod query_protocol;
mod raid;
#[allow(dead_code)]
pub mod rcon;
pub mod recipe_unlocks;
pub mod recipes_bds;
#[allow(dead_code)]
pub mod resource_pack;
mod scheduling;
#[allow(dead_code)]
pub mod scoreboard;
#[allow(dead_code)]
mod server_state;
mod shutdown_signals;
#[allow(dead_code)]
pub mod skins;
#[allow(dead_code)]
pub mod sleep;
pub mod spawn_egg_list;
pub mod spawn_rules_vanilla;
#[allow(dead_code)]
pub mod stack_sizes;
pub mod station;
mod structure_mobs;
pub mod summon;
pub mod tick_clock;
pub mod timings;
mod tnt_minecart;
#[allow(dead_code)]
pub mod torch;
pub mod trim_data;
#[allow(dead_code)]
pub mod vector_math;
#[allow(dead_code)]
pub mod visuals;
#[allow(dead_code)]
pub mod watchdog;
#[allow(dead_code)]
mod world;
mod world_clock;
pub mod xbox_auth;
pub mod zombification;

mod block_effects;
mod broadcast;
mod entity_visibility;
mod explosion_effects;
mod mob_damage;
mod server;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use mc_rs_crypto::ecdh::ServerKeyPair;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;
use mc_rs_raknet::motd::Motd;
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::session::SessionEvent;
use mc_rs_raknet::RakNetServer;
use tokio::time::Duration;
use tracing::{error, info, warn};

use crate::block_effects::*;
use crate::broadcast::*;
use crate::commands::{
    build_command_system, dispatch_command_line, CommandSource, ExecutionContext,
    ServerCommandRuntime, ServerCommandSystem,
};
use crate::config::ServerConfig;
use crate::connection::Connection;
use crate::entity_visibility::*;
use crate::explosion_effects::*;
use crate::item_entities::{hex_preview, ItemEntityManager, PendingItemEntitySpawn};
use crate::mob_damage::*;
use crate::mob_entities::MobEntityManager;
use crate::player_registry::PlayerRegistry;
use crate::server_state::ServerState;
use crate::world::chunk_cache::ChunkCache;
use crate::world::tick::{WorldPacket, WorldState};

#[tokio::main]
async fn main() {
    // La config pilote la section [logging] — on la charge AVANT l'init de
    // tracing. ServerConfig::load est silencieux et renvoie des notes à
    // émettre une fois le logger prêt.
    let (config, bootstrap_notes) = ServerConfig::load("server.toml");
    let console_args = crate::console_bridge::ConsoleArgs::parse(std::env::args().skip(1));

    // Broadcast channel logs → webui (créé AVANT logging::init pour que les
    // tout premiers logs du boot soient captés). Un receiver est consommé par
    // chaque client WebSocket `/ws/logs`.
    let (webui_log_tx, _) = tokio::sync::broadcast::channel::<mc_rs_webui::LogLine>(1024);
    let webui_log_tx_for_logging = config.webui.enabled.then(|| webui_log_tx.clone());

    // Le guard doit rester vivant toute la durée du process (flush au Drop).
    // Console du terminal : chaque ligne tapée y entre, comme les commandes du webui et de RCON ; elle
    // part avant le journal pour que le logo précède la première ligne.
    let (console_tx, console_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let (console, console_notes) =
        crate::console_bridge::start(&config, &console_args, console_tx.clone());
    let _console_guard = crate::console_bridge::ShutdownGuard(console.clone());
    let _log_guard =
        crate::logging::init(&config.logging, webui_log_tx_for_logging, Some(&console));
    crate::logging::install_panic_hook(config.logging.directory.clone());
    crate::watchdog::start(config.logging.directory.clone());

    info!("MC-RS Server starting...");
    for note in &console_notes {
        warn!("{note}");
    }
    crate::scheduling::opt_out_of_power_throttling();
    bootstrap_notes.flush();
    let channels = server::StartupChannels {
        console: console.clone(),
        console_tx,
        webui_log_tx,
    };
    let Some((mut server, inputs)) = server::Server::start(config, channels).await else {
        return;
    };
    server.run(inputs, console_rx).await;
    // Tout est sauvegardé : console rendue au terminal, journal vidé, puis sortie du processus, sans attendre
    // les threads encore bloqués sur une lecture (entrée de la console, tâches bloquantes).
    console.shutdown();
    drop(_log_guard);
    std::process::exit(0);
}
