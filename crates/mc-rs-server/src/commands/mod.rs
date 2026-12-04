use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use mc_rs_command::{
    CommandDefinition, CommandDispatchError, CommandInvocation, CommandParameter, CommandSender,
    PermissionDefault, PermissionDefinition, PermissionRegistry, PermissionState,
    RegistrationError, SelectorEntity, SoftEnumSource,
};
use mc_rs_proto::packets::commands::CommandOrigin;
use mc_rs_proto::packets::login::{Disconnect, DisconnectReason};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemStack, SetTitle, Text, Transfer};
use mc_rs_proto::packets::world::{SetDifficulty, SetSpawnPosition};
use mc_rs_raknet::protocol::datagram::Reliability;
use mc_rs_raknet::{RakNetPeer, RakNetServer};
use tracing::info;

use crate::connection::Connection;
use crate::inventory;
use crate::item_entities::{ItemEntityManager, PendingItemEntitySpawn};
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::player_data;
use crate::player_registry::PlayerRegistry;
use crate::plugin::PluginManager;
use crate::server_state::{normalize_name, ServerState};
use crate::world::biome;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::terrain_generator;
use crate::world::tick::{encode_set_time, WorldState};

// === Sub-modules: one file per command (PMMP-style) ===
mod ability;
mod ban;
mod ban_ip;
mod banlist;
mod boss;
mod clear;
mod clone;
mod damage;
mod defaultgamemode;
mod deop;
mod difficulty;
mod dimension;
mod dumpmemory;
mod effect;
mod enchant;
mod event;
mod fill;
mod gamemode;
mod gamerule;
mod gc;
mod give;
mod help;
mod kick;
mod kill;
mod list;
mod locate;
mod loot;
mod me;
mod menu;
mod mf;
mod music;
mod op;
mod pardon;
mod pardon_ip;
mod particle;
mod playsound;
mod plugins;
mod reload;
mod replaceitem;
mod save;
mod save_off;
mod save_on;
mod say;
mod scoreboard;
mod seed;
mod setblock;
mod setworldspawn;
mod spawnpoint;
mod spreadplayers;
mod status;
mod stop;
mod stopsound;
mod summon;
mod tag;
mod tell;
mod tellraw;
mod testfor;
mod testforblock;
mod time;
mod timings;
mod title;
mod tp;
mod transferserver;
mod version;
mod weather;
mod whitelist;
mod xp;

mod catalog;
mod context;
mod engine;
mod execution;
mod helpers;
mod inventory_query;
mod lang;
mod legacy;
mod runtime;
mod scores;
mod state;
mod targets;
#[cfg(test)]
mod tests;
mod vanilla;

pub use context::{CommandCx, CommandOutputBuffer, ExecOrigin, OriginKind};
pub use execution::ExecutionContext;
use helpers::*;
use legacy::register_command;
pub use legacy::ServerCommandMap;
pub use runtime::{ServerCommandRuntime, TitlePacketAction, SERVER_VERSION};
pub use state::CommandState;

pub struct ServerCommandSystem {
    pub permissions: PermissionRegistry,
    pub map: ServerCommandMap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSource {
    Player(SocketAddr),
    Console,
    /// Commande venue d'un client RCON distant. Le feedback est capturé dans
    /// `ExecutionContext::rcon_output` au lieu d'être envoyé sur le réseau.
    Rcon,
}

#[allow(clippy::too_many_arguments)]
pub fn dispatch_command_line(
    source: CommandSource,
    line: &str,
    request: Option<&CommandOrigin>,
    command_system: &ServerCommandSystem,
    connections: &mut HashMap<SocketAddr, Connection>,
    peers: &mut HashMap<SocketAddr, RakNetPeer>,
    raknet: &mut RakNetServer,
    registry: &mut PlayerRegistry,
    item_entities: &mut ItemEntityManager,
    mob_entities: &mut MobEntityManager,
    world_state: &mut WorldState,
    server_state: &mut ServerState,
    plugin_manager: &Arc<Mutex<PluginManager>>,
    chunk_cache: &Arc<Mutex<ChunkCache>>,
    should_stop: &mut bool,
) -> Vec<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut runtime = ExecutionContext::new(
        source,
        command_system,
        connections,
        peers,
        raknet,
        registry,
        item_entities,
        mob_entities,
        world_state,
        server_state,
        plugin_manager,
        chunk_cache,
        should_stop,
    );
    info!("[CMD] {}: {}", runtime.sender_name(), trimmed);
    let mut cx = CommandCx::new(runtime.exec_origin());
    engine::run_line(command_system, &mut runtime, &mut cx, trimmed);
    runtime.deliver_output(source, request, cx.out);
    runtime.flush_world_changes();
    runtime.rcon_output
}

pub fn build_command_system() -> ServerCommandSystem {
    let mut permissions = PermissionRegistry::new();
    let mut map = ServerCommandMap::new();

    help::register(&mut permissions, &mut map);
    version::register(&mut permissions, &mut map);
    plugins::register(&mut permissions, &mut map);
    status::register(&mut permissions, &mut map);
    stop::register(&mut permissions, &mut map);
    save::register(&mut permissions, &mut map);
    save_on::register(&mut permissions, &mut map);
    save_off::register(&mut permissions, &mut map);
    gc::register(&mut permissions, &mut map);
    dumpmemory::register(&mut permissions, &mut map);
    timings::register(&mut permissions, &mut map);
    list::register(&mut permissions, &mut map);
    menu::register(&mut permissions, &mut map);
    mf::register(&mut permissions, &mut map);
    say::register(&mut permissions, &mut map);
    me::register(&mut permissions, &mut map);
    tell::register(&mut permissions, &mut map);
    kick::register(&mut permissions, &mut map);
    op::register(&mut permissions, &mut map);
    deop::register(&mut permissions, &mut map);
    whitelist::register(&mut permissions, &mut map);
    ban::register(&mut permissions, &mut map);
    ban_ip::register(&mut permissions, &mut map);
    banlist::register(&mut permissions, &mut map);
    pardon::register(&mut permissions, &mut map);
    pardon_ip::register(&mut permissions, &mut map);
    gamemode::register(&mut permissions, &mut map);
    tp::register(&mut permissions, &mut map);
    kill::register(&mut permissions, &mut map);
    clear::register(&mut permissions, &mut map);
    give::register(&mut permissions, &mut map);
    summon::register(&mut permissions, &mut map);
    spawnpoint::register(&mut permissions, &mut map);
    setworldspawn::register(&mut permissions, &mut map);
    time::register(&mut permissions, &mut map);
    difficulty::register(&mut permissions, &mut map);
    dimension::register(&mut permissions, &mut map);
    defaultgamemode::register(&mut permissions, &mut map);
    seed::register(&mut permissions, &mut map);
    weather::register(&mut permissions, &mut map);
    xp::register(&mut permissions, &mut map);
    effect::register(&mut permissions, &mut map);
    enchant::register(&mut permissions, &mut map);
    boss::register(&mut permissions, &mut map);
    scoreboard::register(&mut permissions, &mut map);
    particle::register(&mut permissions, &mut map);
    setblock::register(&mut permissions, &mut map);
    fill::register(&mut permissions, &mut map);
    clone::register(&mut permissions, &mut map);
    gamerule::register(&mut permissions, &mut map);
    tellraw::register(&mut permissions, &mut map);
    playsound::register(&mut permissions, &mut map);
    stopsound::register(&mut permissions, &mut map);
    replaceitem::register(&mut permissions, &mut map);
    tag::register(&mut permissions, &mut map);
    loot::register(&mut permissions, &mut map);
    damage::register(&mut permissions, &mut map);
    event::register(&mut permissions, &mut map);
    testfor::register(&mut permissions, &mut map);
    testforblock::register(&mut permissions, &mut map);
    spreadplayers::register(&mut permissions, &mut map);
    locate::register(&mut permissions, &mut map);
    reload::register(&mut permissions, &mut map);
    ability::register(&mut permissions, &mut map);
    music::register(&mut permissions, &mut map);
    title::register(&mut permissions, &mut map);
    transferserver::register(&mut permissions, &mut map);

    ServerCommandSystem { permissions, map }
}
