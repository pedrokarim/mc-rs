//! Moteur de commandes générique : catalogue au format `AvailableCommands`, analyse des lignes
//! d'après les surcharges, sélecteurs de cibles, coordonnées relatives et locales, intervalles,
//! registre des permissions. Le serveur y branche ses commandes (`mc-rs-server/src/commands/`).

pub mod catalog;
pub mod coords;
mod helpers;
mod json_arg;
mod map;
mod number;
pub mod parse;
mod parser;
mod permission;
pub mod range;
pub mod selector;
mod selector_order;

pub use catalog::{ArgKind, CatalogCommand, CatalogOverload, CatalogParameter, CommandCatalog};
pub use coords::{Coord, CoordKind, CoordTriplet};
pub use helpers::{
    hard_enum_param, message, param, parse_coord, parse_position_triplet,
    parse_position_triplet_for_source, soft_enum_param, translated, usage,
};
pub use map::{
    CommandDefinition, CommandDispatchError, CommandInvocation, CommandMap, CommandOverload,
    CommandParameter, ParamType, RegistrationError, VisibleCommand, VisibleCommandOverload,
    VisibleCommandParameter, VisibleParamType,
};
pub use parse::{
    parse_command, ArgValue, ParseError, ParseValidator, ParsedArg, ParsedCommand, StateValue,
    TargetArg,
};
pub use parser::{parse_command_line, tokenize_command_line, CommandLineParseError};
pub use permission::{
    PermissionDefault, PermissionDefinition, PermissionRegistry, PermissionState,
};
pub use range::IntRange;
pub use selector::{
    normalize_type, parse_selector, HasItemFilter, Selector, SelectorEntity, SelectorError,
    SelectorKind, SelectorOrigin, SelectorWorld,
};

/// Minimal information the command system needs from the current sender.
pub trait CommandSender {
    fn sender_name(&self) -> &str;
    fn sender_is_player(&self) -> bool;
    fn sender_position(&self) -> [f32; 3];
    fn sender_entity_id(&self) -> Option<u64>;
    fn sender_is_op(&self) -> bool;
    fn sender_has_permission(&self, permission: &str) -> bool;
}

/// Dynamic values for Bedrock soft enums.
pub trait SoftEnumSource {
    fn soft_enum_values(&self, name: &str) -> Vec<String>;
}
