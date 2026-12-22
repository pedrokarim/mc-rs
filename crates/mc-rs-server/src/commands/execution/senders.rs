//! Senders of a command, and the values its arguments complete with.

use super::*;

/// Valeurs des énumérations dynamiques envoyées à un joueur.
pub(super) struct AvailableSoftEnums<'a> {
    pub(super) viewer: &'a ViewerContext<'a>,
    pub(super) server_state: &'a ServerState,
    pub(super) mob_entities: &'a MobEntityManager,
}

impl super::super::catalog::SoftEnumValues for AvailableSoftEnums<'_> {
    fn values(&self, name: &str) -> Option<Vec<String>> {
        match name {
            "ScoreboardObjectives" => Some(
                self.server_state
                    .scoreboard
                    .objectives
                    .keys()
                    .cloned()
                    .collect(),
            ),
            "TagValues" => {
                let mut tags: Vec<String> = self
                    .viewer
                    .connections
                    .values()
                    .flat_map(|c| c.tags.iter().cloned())
                    .chain(
                        self.mob_entities
                            .all()
                            .flat_map(|m| m.base.tags.iter().cloned()),
                    )
                    .collect();
                tags.sort();
                tags.dedup();
                Some(tags)
            }
            // Les autres énumérations vanilla gardent les valeurs relevées sur BDS.
            _ if super::super::catalog::vanilla()
                .soft_enum_index(name)
                .is_some() =>
            {
                None
            }
            _ => Some(self.viewer.soft_enum_values(name)),
        }
    }
}

pub(super) struct ViewerContext<'a> {
    pub(super) addr: SocketAddr,
    pub(super) permissions: &'a PermissionRegistry,
    pub(super) connections: &'a HashMap<SocketAddr, Connection>,
}

impl CommandSender for ViewerContext<'_> {
    fn sender_name(&self) -> &str {
        self.connections
            .get(&self.addr)
            .and_then(|connection| connection.display_name.as_deref())
            .unwrap_or("Player")
    }

    fn sender_is_player(&self) -> bool {
        true
    }

    fn sender_position(&self) -> [f32; 3] {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.position)
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn sender_entity_id(&self) -> Option<u64> {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.entity_runtime_id)
    }

    fn sender_is_op(&self) -> bool {
        self.connections
            .get(&self.addr)
            .map(|connection| connection.is_op)
            .unwrap_or(false)
    }

    fn sender_has_permission(&self, permission: &str) -> bool {
        self.permissions.has_permission(
            &PermissionState {
                explicit: HashMap::new(),
                is_op: self.sender_is_op(),
            },
            permission,
        )
    }
}

impl SoftEnumSource for ViewerContext<'_> {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        match name.to_ascii_lowercase().as_str() {
            "online_players" => {
                // Le joueur qui reçoit sa liste avant d'apparaître y figure déjà.
                let mut values = self
                    .connections
                    .values()
                    .filter(|connection| connection.is_in_game() || connection.is_pre_spawn())
                    .filter_map(|connection| connection.display_name.clone())
                    .collect::<Vec<_>>();
                values.sort();
                values.dedup();
                values
            }
            // Le client Bedrock vanilla affiche une icône à côté de chaque
            // valeur si le nom court correspond à un item connu (acacia_boat,
            // dirt, ...). On envoie sans le préfixe `minecraft:`.
            "item" => crate::item_registry::all_entries()
                .into_iter()
                .map(|(full_name, _)| {
                    full_name
                        .strip_prefix("minecraft:")
                        .unwrap_or(full_name)
                        .to_string()
                })
                .collect(),
            "effect" => crate::effects::EffectKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            "enchantment" => crate::enchantments::EnchantmentKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            "entitytype" => crate::mob_entities::MobKind::all_names()
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
            mf::MENU_ENUM => crate::menu_forge::shared().menu_ids(),
            _ => Vec::new(),
        }
    }
}

impl CommandSender for ExecutionContext<'_> {
    fn sender_name(&self) -> &str {
        match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .and_then(|connection| connection.display_name.as_deref())
                .unwrap_or("Player"),
            CommandSource::Console => "Console",
            CommandSource::Rcon => "Rcon",
        }
    }

    fn sender_is_player(&self) -> bool {
        matches!(self.source, CommandSource::Player(_))
    }

    fn sender_position(&self) -> [f32; 3] {
        self.source_addr()
            .and_then(|addr| {
                self.connections
                    .get(&addr)
                    .map(|connection| connection.position)
            })
            .unwrap_or([0.0, 0.0, 0.0])
    }

    fn sender_entity_id(&self) -> Option<u64> {
        self.source_addr().and_then(|addr| {
            self.connections
                .get(&addr)
                .map(|connection| connection.entity_runtime_id)
        })
    }

    fn sender_is_op(&self) -> bool {
        match self.source {
            CommandSource::Player(addr) => self
                .connections
                .get(&addr)
                .map(|connection| connection.is_op)
                .unwrap_or(false),
            CommandSource::Console | CommandSource::Rcon => true,
        }
    }

    fn sender_has_permission(&self, permission: &str) -> bool {
        if matches!(self.source, CommandSource::Console | CommandSource::Rcon) {
            return true;
        }
        self.command_system
            .permissions
            .has_permission(&self.permission_state(), permission)
    }
}

impl SoftEnumSource for ExecutionContext<'_> {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        if name.eq_ignore_ascii_case("online_players") {
            self.online_player_names()
        } else if name.eq_ignore_ascii_case(mf::MENU_ENUM) {
            crate::menu_forge::shared().menu_ids()
        } else {
            Vec::new()
        }
    }
}
