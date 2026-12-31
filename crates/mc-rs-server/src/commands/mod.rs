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
use crate::server_state::{normalize_name, ServerState};
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::tick::WorldState;

// === Sub-modules: one file per command (PMMP-style) ===
mod ability;
mod ban;
mod ban_ip;
mod banlist;
mod boss;
mod defaultgamemode;
mod dimension;
mod dumpmemory;
mod gc;
mod genbench;
mod menu;
mod mf;
mod pardon;
mod pardon_ip;
mod plugins;
mod seed;
mod status;
mod timings;
mod version;

mod block_writes;
pub(crate) mod blocks;
mod catalog;
mod console;
mod context;
mod engine;
mod execution;
#[cfg(test)]
mod gamemode_tests;
mod helpers;
mod inventory_query;
mod lang;
mod legacy;
mod mcstructure;
pub(crate) mod names;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod quick_tests;
mod runtime;
mod scores;
mod state;
#[cfg(test)]
mod sweep_tests;
mod targets;
#[cfg(test)]
mod test_run;
#[cfg(test)]
pub(crate) mod test_runtime;
#[cfg(test)]
mod test_sender;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_tests;
mod vanilla;
/// Paquet Text des messages du jeu, aussi envoyé hors des commandes (blocs).
pub(crate) use vanilla::{encode_text, text_type};

pub use console::console_commands;
pub use context::{CommandCx, CommandOutputBuffer, ExecOrigin, OriginKind};
pub use execution::ExecutionContext;
use helpers::*;
use legacy::register_command;
pub use legacy::ServerCommandMap;
pub use runtime::{ServerCommandRuntime, TitlePacketAction, SERVER_VERSION};
pub use state::{CommandState, MobEvents, PackSummary};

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
    // Sortie tue (`SettingsCommand` du client) : ni CommandOutput ni événement de commande.
    quiet: bool,
    command_system: &ServerCommandSystem,
    connections: &mut HashMap<SocketAddr, Connection>,
    peers: &mut HashMap<SocketAddr, RakNetPeer>,
    raknet: &mut RakNetServer,
    registry: &mut PlayerRegistry,
    item_entities: &mut ItemEntityManager,
    mob_entities: &mut MobEntityManager,
    world_state: &mut WorldState,
    server_state: &mut ServerState,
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
        chunk_cache,
        should_stop,
    );
    info!("[CMD] {}: {}", runtime.sender_name(), trimmed);
    let mut cx = CommandCx::new(runtime.exec_origin());
    let feedback_before = runtime.sends_feedback();
    engine::run_line(command_system, &mut runtime, &mut cx, trimmed);
    if !quiet {
        if let CommandSource::Player(addr) = source {
            runtime.send_slash_command_event(addr, &cx);
        }
        runtime.deliver_output(source, request, cx.out, feedback_before);
    }
    runtime.flush_world_changes();
    std::mem::take(&mut runtime.rcon_output)
}

/// Un tick de jeu des commandes : avance l'horloge de `/schedule`, lance les fonctions de `tick.json`
/// et les programmations arrivées à échéance, depuis le point d'apparition du monde (BDS les exécute
/// sans exécutant).
#[allow(clippy::too_many_arguments)]
pub fn run_game_tick(
    command_system: &ServerCommandSystem,
    connections: &mut HashMap<SocketAddr, Connection>,
    peers: &mut HashMap<SocketAddr, RakNetPeer>,
    raknet: &mut RakNetServer,
    registry: &mut PlayerRegistry,
    item_entities: &mut ItemEntityManager,
    mob_entities: &mut MobEntityManager,
    world_state: &mut WorldState,
    server_state: &mut ServerState,
    chunk_cache: &Arc<Mutex<ChunkCache>>,
    should_stop: &mut bool,
) {
    let state = &mut server_state.command_state;
    state.game_tick += 1;
    if state.tick_functions.is_empty() && state.scheduled.is_empty() && connections.is_empty() {
        return;
    }
    let mut runtime = ExecutionContext::new(
        CommandSource::Console,
        command_system,
        connections,
        peers,
        raknet,
        registry,
        item_entities,
        mob_entities,
        world_state,
        server_state,
        chunk_cache,
        should_stop,
    );
    blocks::tick(&mut runtime);
    vanilla::run_tick_functions(command_system, &mut runtime);
    runtime.flush_world_changes();
}

pub fn build_command_system() -> ServerCommandSystem {
    let mut permissions = PermissionRegistry::new();
    let mut map = ServerCommandMap::new();

    version::register(&mut permissions, &mut map);
    plugins::register(&mut permissions, &mut map);
    status::register(&mut permissions, &mut map);
    gc::register(&mut permissions, &mut map);
    dumpmemory::register(&mut permissions, &mut map);
    timings::register(&mut permissions, &mut map);
    genbench::register(&mut permissions, &mut map);
    menu::register(&mut permissions, &mut map);
    mf::register(&mut permissions, &mut map);
    ban::register(&mut permissions, &mut map);
    ban_ip::register(&mut permissions, &mut map);
    banlist::register(&mut permissions, &mut map);
    pardon::register(&mut permissions, &mut map);
    pardon_ip::register(&mut permissions, &mut map);
    dimension::register(&mut permissions, &mut map);
    defaultgamemode::register(&mut permissions, &mut map);
    seed::register(&mut permissions, &mut map);
    boss::register(&mut permissions, &mut map);
    ability::register(&mut permissions, &mut map);

    ServerCommandSystem { permissions, map }
}
