//! Permissions and command lists sent to the players.

use super::senders::{AvailableSoftEnums, ViewerContext};
use super::*;

impl ExecutionContext<'_> {
    pub(super) fn permission_state(&self) -> PermissionState {
        let is_op = match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .map(|connection| connection.is_op)
                .unwrap_or(false),
            CommandSource::Console | CommandSource::Rcon => true,
        };
        PermissionState {
            explicit: HashMap::new(),
            is_op,
        }
    }

    /// Statut d'opérateur du joueur `name` mis à jour sur sa connexion. Un joueur en jeu dont le statut change
    /// reçoit ses capacités (UpdateAbilities : permissions de commande et du joueur), sans nouvelle liste de
    /// commandes, comme BDS 1.26.70.3 (harnais `administration/op-console` et `deop-console`).
    pub(super) fn update_connection_permissions(&mut self, name: &str) {
        let normalized = normalize_name(name);
        let is_op = self.server_state.is_op(name);
        let mut changed = Vec::new();
        for (addr, connection) in self.connections.iter_mut() {
            let same_player = connection
                .display_name
                .as_deref()
                .is_some_and(|display_name| normalize_name(display_name) == normalized);
            if same_player && connection.is_op != is_op {
                connection.is_op = is_op;
                if connection.is_in_game() {
                    changed.push((*addr, connection.abilities(connection.gamemode).encode()));
                }
            }
        }
        for (addr, abilities) in changed {
            self.send_compressed(addr, packet_id::UPDATE_ABILITIES, &abilities);
        }
    }

    /// Liste des commandes renvoyée aux joueurs en jeu, sauf `addr`.
    pub(crate) fn sync_available_commands_for_others(&mut self, addr: SocketAddr) {
        let addrs = self
            .connections
            .iter()
            .filter_map(|(other, connection)| {
                (connection.is_in_game() && *other != addr).then_some(*other)
            })
            .collect::<Vec<_>>();
        for other in addrs {
            self.sync_available_commands_for_addr(other);
        }
    }

    pub(crate) fn sync_available_commands_for_addr(&mut self, addr: SocketAddr) {
        let Some(is_op) = self.connections.get(&addr).map(|c| c.is_op) else {
            return;
        };
        let viewer = ViewerContext {
            addr,
            permissions: &self.command_system.permissions,
            connections: self.connections,
        };
        let extras = self.command_system.map.definitions().filter(|definition| {
            definition.permissions.is_empty()
                || definition
                    .permissions
                    .iter()
                    .any(|permission| viewer.sender_has_permission(permission))
        });
        let soft = AvailableSoftEnums {
            viewer: &viewer,
            server_state: self.server_state,
            mob_entities: self.mob_entities,
        };
        let packet = super::super::catalog::build_packet(is_op, extras, &soft).encode();
        self.send_compressed(addr, packet_id::AVAILABLE_COMMANDS, &packet);
    }

    pub(super) fn set_player_ability(
        &mut self,
        addr: SocketAddr,
        ability: &str,
        value: bool,
    ) -> Result<(), String> {
        use mc_rs_proto::packets::player::ability;
        let bit = match ability.to_ascii_lowercase().as_str() {
            "mayfly" | "may_fly" | "allowflight" => ability::ALLOW_FLIGHT,
            "fly" | "flying" => ability::FLYING,
            "noclip" | "no_clip" => ability::NO_CLIP,
            "invulnerable" | "godmode" => ability::INVULNERABLE,
            "mute" | "muted" => ability::MUTED,
            "worldbuilder" | "world_builder" => ability::WORLD_BUILDER,
            "build" => ability::BUILD,
            "mine" => ability::MINE,
            "doorsandswitches" | "doors_and_switches" => ability::DOORS_AND_SWITCHES,
            "opencontainers" | "open_containers" => ability::OPEN_CONTAINERS,
            "attackplayers" | "attack_players" => ability::ATTACK_PLAYERS,
            "attackmobs" | "attack_mobs" => ability::ATTACK_MOBS,
            "operator" | "op" => ability::OPERATOR,
            "teleport" => ability::TELEPORT,
            "infiniteresources" | "infinite_resources" => ability::INFINITE_RESOURCES,
            "lightning" => ability::LIGHTNING,
            other => {
                return Err(format!("Unknown ability: {other}"));
            }
        };

        let Some(conn) = self.connections.get_mut(&addr) else {
            return Err("Player not connected.".into());
        };
        let mut abilities = conn.abilities(conn.gamemode);
        if let Some(layer) = abilities.layers.first_mut() {
            layer.abilities_set |= bit;
            if value {
                layer.abilities_values |= bit;
            } else {
                layer.abilities_values &= !bit;
            }
        }
        let payload = abilities.encode();
        self.send_compressed(addr, packet_id::UPDATE_ABILITIES, &payload);
        Ok(())
    }

    pub(super) fn visible_command_names(&self) -> Vec<String> {
        let mut commands = self
            .command_system
            .map
            .definitions()
            .filter(|definition| {
                definition.permissions.is_empty()
                    || definition
                        .permissions
                        .iter()
                        .any(|permission| self.sender_has_permission(permission))
            })
            .map(|definition| definition.name.clone())
            .collect::<Vec<_>>();
        commands.sort();
        commands
    }
}
