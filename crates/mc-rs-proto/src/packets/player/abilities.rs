//! UpdateAbilities, UpdateAttributes and UpdateAdventureSettings.

use super::*;

// ── UpdateAbilities (S→C, 0xBB) ──

pub struct UpdateAbilities {
    pub entity_id: i64,
    pub permission_level: u8,
    pub command_permission: u8,
    pub layers: Vec<AbilitiesLayer>,
}

pub struct AbilitiesLayer {
    pub layer_type: u16,
    pub abilities_set: u32,
    pub abilities_values: u32,
    pub fly_speed: f32,
    pub vertical_fly_speed: f32,
    pub walk_speed: f32,
}

// Ability flag bits (from PMMP AbilitiesLayer.php)
#[allow(dead_code)]
pub mod ability {
    pub const BUILD: u32 = 1 << 0;
    pub const MINE: u32 = 1 << 1;
    pub const DOORS_AND_SWITCHES: u32 = 1 << 2;
    pub const OPEN_CONTAINERS: u32 = 1 << 3;
    pub const ATTACK_PLAYERS: u32 = 1 << 4;
    pub const ATTACK_MOBS: u32 = 1 << 5;
    pub const OPERATOR: u32 = 1 << 6;
    pub const TELEPORT: u32 = 1 << 7;
    pub const INVULNERABLE: u32 = 1 << 8;
    pub const FLYING: u32 = 1 << 9;
    pub const ALLOW_FLIGHT: u32 = 1 << 10;
    pub const INFINITE_RESOURCES: u32 = 1 << 11; // note: inverted logic
    pub const LIGHTNING: u32 = 1 << 12;
    pub const FLY_SPEED: u32 = 1 << 13;
    pub const WALK_SPEED: u32 = 1 << 14;
    pub const MUTED: u32 = 1 << 15;
    pub const WORLD_BUILDER: u32 = 1 << 16;
    pub const NO_CLIP: u32 = 1 << 17;
    pub const PRIVILEGED_BUILDER: u32 = 1 << 18;
    pub const VERTICAL_FLY_SPEED: u32 = 1 << 19; // CRITICAL — must be in abilities_set!

    /// All abilities that can be set in the BASE layer (bits 0-19)
    pub const ALL: u32 = BUILD
        | MINE
        | DOORS_AND_SWITCHES
        | OPEN_CONTAINERS
        | ATTACK_PLAYERS
        | ATTACK_MOBS
        | OPERATOR
        | TELEPORT
        | INVULNERABLE
        | FLYING
        | ALLOW_FLIGHT
        | INFINITE_RESOURCES
        | LIGHTNING
        | FLY_SPEED
        | WALK_SPEED
        | MUTED
        | WORLD_BUILDER
        | NO_CLIP
        | PRIVILEGED_BUILDER
        | VERTICAL_FLY_SPEED;
}

impl UpdateAbilities {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_i64_le(self.entity_id);
        w.write_u8(self.permission_level);
        w.write_u8(self.command_permission);

        // Nombre de couches en VarUInt32 (gophertunnel `ability.go` `Slice`).
        w.write_var_u32(self.layers.len() as u32);
        for layer in &self.layers {
            w.write_u16_le(layer.layer_type);
            w.write_u32_le(layer.abilities_set);
            w.write_u32_le(layer.abilities_values);
            w.write_f32_le(layer.fly_speed);
            w.write_f32_le(layer.vertical_fly_speed);
            w.write_f32_le(layer.walk_speed);
        }

        w.into_bytes()
    }

    /// Survival mode abilities — no fly, can walk/mine/build/attack.
    /// `is_op` drives `permission_level` + `command_permission` + OPERATOR bit,
    /// strictement comme PMMP `NetworkSession::syncAbilities` (permissions liées
    /// à `hasPermission(ROOT_OPERATOR)`, pas au gamemode).
    pub fn default_survival(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::BUILD
            | ability::MINE
            | ability::DOORS_AND_SWITCHES
            | ability::OPEN_CONTAINERS
            | ability::ATTACK_PLAYERS
            | ability::ATTACK_MOBS;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![AbilitiesLayer {
                layer_type: 1, // BASE
                abilities_set: set,
                abilities_values: values,
                fly_speed: 0.05,
                vertical_fly_speed: 1.0,
                walk_speed: 0.1,
            }],
        }
    }

    /// Creative mode abilities — allow_flight + invulnerable + infinite_resources.
    /// FLYING n'est pas auto-enabled (PMMP lit `isFlying()` courant ; le joueur
    /// double-jump pour activer le vol). NO_CLIP reste désactivé (collision
    /// normale en créatif — seul le spectator a `!hasBlockCollision()`).
    pub fn default_creative(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::BUILD
            | ability::MINE
            | ability::DOORS_AND_SWITCHES
            | ability::OPEN_CONTAINERS
            | ability::ATTACK_PLAYERS
            | ability::ATTACK_MOBS
            | ability::ALLOW_FLIGHT
            | ability::INVULNERABLE
            | ability::INFINITE_RESOURCES
            | ability::FLY_SPEED
            | ability::WALK_SPEED;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![AbilitiesLayer {
                layer_type: 1, // BASE
                abilities_set: set,
                abilities_values: values,
                fly_speed: 0.05,
                vertical_fly_speed: 1.0,
                walk_speed: 0.1,
            }],
        }
    }

    /// Spectator mode abilities — fly, noclip, no interactions (PMMP syncAbilities)
    pub fn default_spectator(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::ALLOW_FLIGHT
            | ability::FLYING
            | ability::INVULNERABLE
            | ability::NO_CLIP
            | ability::FLY_SPEED
            | ability::WALK_SPEED;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![
                // BASE layer
                AbilitiesLayer {
                    layer_type: 1, // BASE
                    abilities_set: set,
                    abilities_values: values,
                    fly_speed: 0.05,
                    vertical_fly_speed: 1.0,
                    walk_speed: 0.1,
                },
                // SPECTATOR layer — PMMP hack: forces FLYING=true so client
                // doesn't fall when clipping into blocks
                AbilitiesLayer {
                    layer_type: 2, // SPECTATOR
                    abilities_set: ability::FLYING,
                    abilities_values: ability::FLYING,
                    fly_speed: 0.0,
                    vertical_fly_speed: 0.0,
                    walk_speed: 0.0,
                },
            ],
        }
    }
}

// ── UpdateAttributes (S→C, 0x1D) ──

pub struct PlayerAttribute {
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub current: f32,
    pub default: f32,
    /// Modificateurs en cours (effets de Vitesse et de Lenteur chez BDS).
    pub modifiers: Vec<AttributeModifier>,
}

/// Modificateur d'attribut (schéma Mojang `AttributeModifier`, gophertunnel `protocol.AttributeModifier`).
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeModifier {
    pub id: String,
    pub name: String,
    pub amount: f32,
    /// `AttributeModifierOperation` : 0 addition, 1 multiplication de la base, 2 multiplication du total.
    pub operation: i32,
    pub operand: i32,
    pub serializable: bool,
}

pub struct UpdateAttributes {
    pub runtime_entity_id: u64,
    pub attributes: Vec<PlayerAttribute>,
    pub tick: u64, // PlayerInputTick: a 0 is set at send time (mc-rs-server connection/input_tick.rs)
}

impl UpdateAttributes {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u64(self.runtime_entity_id);
        w.write_var_u32(self.attributes.len() as u32);
        for attr in &self.attributes {
            w.write_f32_le(attr.min);
            w.write_f32_le(attr.max);
            w.write_f32_le(attr.current);
            w.write_f32_le(attr.min); // default_min
            w.write_f32_le(attr.max); // default_max
            w.write_f32_le(attr.default);
            w.write_string(&attr.name);
            w.write_var_u32(attr.modifiers.len() as u32);
            for m in &attr.modifiers {
                w.write_string(&m.id);
                w.write_string(&m.name);
                w.write_f32_le(m.amount);
                w.write_i32_le(m.operation);
                w.write_i32_le(m.operand);
                w.write_bool(m.serializable);
            }
        }
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// Default attributes for a survival player.
    pub fn default_survival(runtime_entity_id: u64) -> Self {
        Self {
            runtime_entity_id,
            attributes: vec![
                PlayerAttribute {
                    name: "minecraft:health".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.hunger".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.saturation".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:movement".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 0.1,
                    default: 0.1,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:attack_damage".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 1.0,
                    default: 1.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:absorption".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:knockback_resistance".to_string(),
                    min: 0.0,
                    max: 1.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:follow_range".to_string(),
                    min: 0.0,
                    max: 2048.0,
                    current: 16.0,
                    default: 16.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.level".to_string(),
                    min: 0.0,
                    max: 24791.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.experience".to_string(),
                    min: 0.0,
                    max: 1.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
            ],
            tick: 0,
        }
    }
}

// ── UpdateAdventureSettings (S→C, 0x12C) ──

pub struct UpdateAdventureSettings {
    pub no_pvm: bool,
    pub no_mvp: bool,
    pub immutable_world: bool,
    pub show_name_tags: bool,
    pub auto_jump: bool,
}

impl UpdateAdventureSettings {
    /// Default adventure settings for survival (matches PMMP syncAdventureSettings)
    pub fn default_survival() -> Self {
        Self {
            no_pvm: false,
            no_mvp: false,
            immutable_world: false,
            // PMMP envoie vrai ; BDS 1.26.52.3 et 1.26.66.1 envoient faux.
            show_name_tags: false,
            auto_jump: true,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_bool(self.no_pvm);
        w.write_bool(self.no_mvp);
        w.write_bool(self.immutable_world);
        w.write_bool(self.show_name_tags);
        w.write_bool(self.auto_jump);
        w.into_bytes()
    }
}
