//! Catalogue des commandes au format du paquet `AvailableCommands` : tables de valeurs
//! d'énumérations, énumérations, suffixes, sous-commandes chaînées, commandes et leurs surcharges,
//! énumérations dynamiques et contraintes. Les indices sont ceux du paquet, si bien qu'un catalogue
//! relevé sur BDS se renvoie octet pour octet.
//!
//! Le même catalogue sert à analyser les commandes reçues ([`crate::parse`]) : le type de chaque
//! paramètre (`type` du paquet, gophertunnel `protocol/command.go`) donne la façon de le lire.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Bit « type valide » du champ `type` d'un paramètre.
pub const ARG_FLAG_VALID: u32 = 0x10_0000;
/// Paramètre d'énumération (bits bas : indice dans `enums`).
pub const ARG_FLAG_ENUM: u32 = 0x20_0000;
/// Entier suivi d'un suffixe (bits bas : indice dans `suffixes`).
pub const ARG_FLAG_POSTFIX: u32 = 0x100_0000;
/// Énumération dynamique (bits bas : indice dans `soft_enums`).
pub const ARG_FLAG_SOFT_ENUM: u32 = 0x400_0000;
/// Sous-commande chaînée (bits bas : indice dans `chained_subcommands`).
pub const ARG_FLAG_CHAINED: u32 = 0x800_0000;

/// Types de base, numérotés comme BDS les envoie.
pub mod basic {
    pub const INT: u32 = 1;
    pub const FLOAT: u32 = 3;
    pub const VALUE: u32 = 4;
    pub const WILDCARD_INT: u32 = 5;
    pub const OPERATOR: u32 = 6;
    pub const COMPARE_OPERATOR: u32 = 7;
    pub const TARGET: u32 = 8;
    pub const WILDCARD_TARGET: u32 = 10;
    pub const FILE_PATH: u32 = 17;
    pub const FULL_INTEGER_RANGE: u32 = 23;
    pub const STRING: u32 = 56;
    pub const BLOCK_POSITION: u32 = 64;
    pub const POSITION: u32 = 65;
    pub const MESSAGE: u32 = 68;
    pub const RAW_TEXT: u32 = 70;
    pub const JSON: u32 = 74;
    pub const BLOCK_STATES: u32 = 84;
    pub const CLOCK_TIME_MARKER: u32 = 86;
    pub const COMMAND: u32 = 90;
}

/// Niveaux de permission d'une commande (`CommandPermissionLevel`).
pub mod permission_level {
    pub const ANY: u8 = 0;
    pub const GAME_DIRECTORS: u8 = 1;
    pub const ADMIN: u8 = 2;
    pub const HOST: u8 = 3;
    pub const OWNER: u8 = 4;
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEnum {
    pub name: String,
    /// Indices dans `enum_values`.
    pub values: Vec<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogChained {
    pub name: String,
    /// Couples (indice dans `chained_subcommand_values`, type).
    pub values: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogParameter {
    pub name: String,
    #[serde(rename = "type")]
    pub type_info: u32,
    pub optional: bool,
    pub options: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogOverload {
    pub chaining: bool,
    pub parameters: Vec<CatalogParameter>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogCommand {
    pub name: String,
    pub description: String,
    pub flags: u16,
    pub permission_level: u8,
    /// Indice de l'énumération des alias (nom compris, en premier), `None` sans alias.
    pub aliases_offset: Option<u32>,
    pub chained_subcommand_offsets: Vec<u32>,
    pub overloads: Vec<CatalogOverload>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSoftEnum {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandCatalog {
    pub enum_values: Vec<String>,
    pub chained_subcommand_values: Vec<String>,
    pub suffixes: Vec<String>,
    pub enums: Vec<CatalogEnum>,
    pub chained_subcommands: Vec<CatalogChained>,
    pub commands: Vec<CatalogCommand>,
    pub soft_enums: Vec<CatalogSoftEnum>,
    /// (indice de valeur, indice d'énumération, contraintes).
    pub constraints: Vec<(u32, u32, Vec<u8>)>,
    #[serde(skip)]
    index: CatalogIndex,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CatalogIndex {
    /// Nom ou alias (minuscules) → indice de commande.
    labels: HashMap<String, usize>,
    /// Pour chaque énumération : valeur (minuscules) → valeur telle qu'écrite.
    enum_lookup: Vec<HashMap<String, usize>>,
}

/// Nature d'un paramètre, tirée de son champ `type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Int,
    Float,
    Value,
    WildcardInt,
    Operator,
    CompareOperator,
    Target,
    WildcardTarget,
    FilePath,
    FullIntegerRange,
    String,
    BlockPosition,
    Position,
    Message,
    RawText,
    Json,
    BlockStates,
    ClockTimeMarker,
    Command,
    Enum(usize),
    SoftEnum(usize),
    Postfix(usize),
    Chained(usize),
    Unknown(u32),
}

impl ArgKind {
    pub fn from_type_info(type_info: u32) -> Self {
        let low = (type_info & 0xFFFF) as usize;
        if type_info & ARG_FLAG_CHAINED != 0 {
            return ArgKind::Chained(low);
        }
        if type_info & ARG_FLAG_POSTFIX != 0 {
            return ArgKind::Postfix(low);
        }
        if type_info & ARG_FLAG_SOFT_ENUM != 0 {
            return ArgKind::SoftEnum(low);
        }
        if type_info & ARG_FLAG_ENUM != 0 {
            return ArgKind::Enum(low);
        }
        match type_info & 0xFFFF {
            basic::INT => ArgKind::Int,
            basic::FLOAT => ArgKind::Float,
            basic::VALUE => ArgKind::Value,
            basic::WILDCARD_INT => ArgKind::WildcardInt,
            basic::OPERATOR => ArgKind::Operator,
            basic::COMPARE_OPERATOR => ArgKind::CompareOperator,
            basic::TARGET => ArgKind::Target,
            basic::WILDCARD_TARGET => ArgKind::WildcardTarget,
            basic::FILE_PATH => ArgKind::FilePath,
            basic::FULL_INTEGER_RANGE => ArgKind::FullIntegerRange,
            basic::STRING => ArgKind::String,
            basic::BLOCK_POSITION => ArgKind::BlockPosition,
            basic::POSITION => ArgKind::Position,
            basic::MESSAGE => ArgKind::Message,
            basic::RAW_TEXT => ArgKind::RawText,
            basic::JSON => ArgKind::Json,
            basic::BLOCK_STATES => ArgKind::BlockStates,
            basic::CLOCK_TIME_MARKER => ArgKind::ClockTimeMarker,
            basic::COMMAND => ArgKind::Command,
            other => ArgKind::Unknown(other),
        }
    }
}

impl CommandCatalog {
    /// Reconstruit les index après chargement ou modification.
    pub fn reindex(&mut self) {
        let mut labels = HashMap::new();
        for (index, command) in self.commands.iter().enumerate() {
            labels.insert(command.name.to_ascii_lowercase(), index);
            if let Some(offset) = command.aliases_offset {
                if let Some(aliases) = self.enums.get(offset as usize) {
                    for &value in &aliases.values {
                        if let Some(alias) = self.enum_values.get(value as usize) {
                            labels.entry(alias.to_ascii_lowercase()).or_insert(index);
                        }
                    }
                }
            }
        }
        let enum_lookup = self
            .enums
            .iter()
            .map(|e| {
                e.values
                    .iter()
                    .filter_map(|&i| {
                        self.enum_values
                            .get(i as usize)
                            .map(|v| (v.to_ascii_lowercase(), i as usize))
                    })
                    .collect()
            })
            .collect();
        self.index = CatalogIndex {
            labels,
            enum_lookup,
        };
    }

    /// Indice de la commande portant ce nom ou cet alias.
    pub fn command_index(&self, label: &str) -> Option<usize> {
        self.index
            .labels
            .get(&label.trim_start_matches('/').to_ascii_lowercase())
            .copied()
    }

    pub fn command(&self, label: &str) -> Option<&CatalogCommand> {
        self.command_index(label).map(|i| &self.commands[i])
    }

    /// Alias d'une commande, nom compris (tels que dans l'énumération d'alias).
    pub fn aliases(&self, command: &CatalogCommand) -> Vec<&str> {
        command
            .aliases_offset
            .and_then(|o| self.enums.get(o as usize))
            .map(|e| {
                e.values
                    .iter()
                    .filter_map(|&i| self.enum_values.get(i as usize).map(String::as_str))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn enum_index(&self, name: &str) -> Option<usize> {
        self.enums.iter().position(|e| e.name == name)
    }

    pub fn enum_name(&self, index: usize) -> &str {
        self.enums.get(index).map(|e| e.name.as_str()).unwrap_or("")
    }

    pub fn enum_values(&self, index: usize) -> Vec<&str> {
        self.enums
            .get(index)
            .map(|e| {
                e.values
                    .iter()
                    .filter_map(|&i| self.enum_values.get(i as usize).map(String::as_str))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Valeur de l'énumération qui correspond au mot donné (sans tenir compte de la casse), telle
    /// qu'écrite dans l'énumération.
    pub fn match_enum(&self, index: usize, word: &str) -> Option<&str> {
        let lookup = self.index.enum_lookup.get(index)?;
        lookup
            .get(&word.to_ascii_lowercase())
            .and_then(|&i| self.enum_values.get(i).map(String::as_str))
    }

    pub fn soft_enum_index(&self, name: &str) -> Option<usize> {
        self.soft_enums.iter().position(|e| e.name == name)
    }

    pub fn suffix(&self, index: usize) -> &str {
        self.suffixes.get(index).map(String::as_str).unwrap_or("")
    }

    fn intern_value(&mut self, value: &str) -> u32 {
        if let Some(i) = self.enum_values.iter().position(|v| v == value) {
            return i as u32;
        }
        self.enum_values.push(value.to_string());
        (self.enum_values.len() - 1) as u32
    }

    /// Ajoute (ou réutilise s'il existe avec les mêmes valeurs) une énumération et renvoie son indice.
    pub fn add_enum(&mut self, name: &str, values: &[String]) -> usize {
        let indices: Vec<u32> = values.iter().map(|v| self.intern_value(v)).collect();
        if let Some(i) = self
            .enums
            .iter()
            .position(|e| e.name == name && e.values == indices)
        {
            return i;
        }
        let name = if self.enums.iter().any(|e| e.name == name) {
            // Deux énumérations de même nom et de valeurs différentes : le client les confondrait.
            format!("{name}_{}", self.enums.len())
        } else {
            name.to_string()
        };
        self.enums.push(CatalogEnum {
            name,
            values: indices,
        });
        self.enums.len() - 1
    }

    /// Ajoute une énumération dynamique (si absente) et renvoie son indice.
    pub fn add_soft_enum(&mut self, name: &str) -> usize {
        if let Some(i) = self.soft_enum_index(name) {
            return i;
        }
        self.soft_enums.push(CatalogSoftEnum {
            name: name.to_string(),
            values: Vec::new(),
        });
        self.soft_enums.len() - 1
    }

    /// Ajoute une commande. Les alias créent leur énumération `<Nom>Aliases` (nom compris), comme
    /// BDS. Échoue si le nom ou un alias est déjà pris.
    pub fn add_command(
        &mut self,
        mut command: CatalogCommand,
        aliases: &[String],
    ) -> Result<usize, String> {
        command.name = command.name.to_ascii_lowercase();
        for label in std::iter::once(&command.name).chain(aliases.iter()) {
            if self.command_index(label).is_some() {
                return Err(format!("commande ou alias déjà pris : {label}"));
            }
        }
        if !aliases.is_empty() {
            let mut values = vec![command.name.clone()];
            values.extend(aliases.iter().map(|a| a.to_ascii_lowercase()));
            let enum_name = format!("{}Aliases", command.name);
            command.aliases_offset = Some(self.add_enum(&enum_name, &values) as u32);
        }
        self.commands.push(command);
        self.reindex();
        Ok(self.commands.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_type_info() {
        assert_eq!(ArgKind::from_type_info(0x10_0008), ArgKind::Target);
        assert_eq!(ArgKind::from_type_info(0x30_0005), ArgKind::Enum(5));
        assert_eq!(ArgKind::from_type_info(0x410_0002), ArgKind::SoftEnum(2));
        assert_eq!(ArgKind::from_type_info(0x110_0001), ArgKind::Postfix(1));
        assert_eq!(ArgKind::from_type_info(0x810_0000), ArgKind::Chained(0));
        assert_eq!(ArgKind::from_type_info(0x10_0040), ArgKind::BlockPosition);
    }

    #[test]
    fn adds_command_with_alias_enum() {
        let mut catalog = CommandCatalog::default();
        catalog
            .add_command(
                CatalogCommand {
                    name: "Teleport".into(),
                    ..Default::default()
                },
                &["tp".into()],
            )
            .unwrap();
        assert_eq!(catalog.command_index("tp"), Some(0));
        assert_eq!(catalog.command_index("/TELEPORT"), Some(0));
        assert_eq!(
            catalog.aliases(&catalog.commands[0]),
            vec!["teleport", "tp"]
        );
        assert!(catalog
            .add_command(
                CatalogCommand {
                    name: "tp".into(),
                    ..Default::default()
                },
                &[]
            )
            .is_err());
    }
}
