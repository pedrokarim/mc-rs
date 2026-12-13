//! Catalogue des commandes vanilla, relevé sur BDS 1.26.66.1 (`data/bds_available_commands.json`,
//! produit par `scripts/dev/bds_commands.py`), et paquet `AvailableCommands` envoyé aux joueurs : ce
//! catalogue, complété des commandes propres à mc-rs et aux plugins.

use std::sync::OnceLock;

use mc_rs_command::catalog::{
    basic, CatalogCommand, CatalogOverload, CatalogParameter, ARG_FLAG_ENUM, ARG_FLAG_SOFT_ENUM,
    ARG_FLAG_VALID,
};
use mc_rs_command::{CommandCatalog, CommandDefinition, ParamType};
use mc_rs_proto::packets::commands::{
    AvailableCommandsChained, AvailableCommandsConstraint, AvailableCommandsEntry,
    AvailableCommandsEnum, AvailableCommandsOverload, AvailableCommandsPacket,
    AvailableCommandsParameter, AvailableCommandsSoftEnum,
};

static CATALOG: OnceLock<CommandCatalog> = OnceLock::new();

/// Catalogue vanilla (sans les commandes de mc-rs ni des plugins).
pub fn vanilla() -> &'static CommandCatalog {
    CATALOG.get_or_init(|| {
        let mut catalog: CommandCatalog =
            serde_json::from_str(include_str!("../../data/bds_available_commands.json"))
                .expect("bds_available_commands.json invalide");
        catalog.reindex();
        catalog
    })
}

/// Valeurs des énumérations dynamiques remplies par le serveur.
pub trait SoftEnumValues {
    /// `None` : garder les valeurs relevées sur BDS.
    fn values(&self, name: &str) -> Option<Vec<String>>;
}

/// Une commande de mc-rs ou d'un plugin, au format du catalogue.
fn extra_command(catalog: &mut CommandCatalog, definition: &CommandDefinition) -> CatalogCommand {
    let overloads = definition
        .overloads
        .iter()
        .map(|overload| CatalogOverload {
            chaining: false,
            parameters: overload
                .parameters
                .iter()
                .map(|p| {
                    let type_info = match &p.param_type {
                        ParamType::Int => ARG_FLAG_VALID | basic::INT,
                        ParamType::Float => ARG_FLAG_VALID | basic::FLOAT,
                        ParamType::String => ARG_FLAG_VALID | basic::STRING,
                        ParamType::Target => ARG_FLAG_VALID | basic::TARGET,
                        ParamType::Position => ARG_FLAG_VALID | basic::POSITION,
                        ParamType::Message => ARG_FLAG_VALID | basic::MESSAGE,
                        ParamType::RawText => ARG_FLAG_VALID | basic::RAW_TEXT,
                        ParamType::Json => ARG_FLAG_VALID | basic::JSON,
                        ParamType::Command => ARG_FLAG_VALID | basic::COMMAND,
                        ParamType::HardEnum { name, values } => {
                            ARG_FLAG_VALID | ARG_FLAG_ENUM | catalog.add_enum(name, values) as u32
                        }
                        ParamType::SoftEnum { name } => {
                            ARG_FLAG_VALID | ARG_FLAG_SOFT_ENUM | catalog.add_soft_enum(name) as u32
                        }
                    };
                    CatalogParameter {
                        name: p.name.clone(),
                        type_info,
                        optional: p.optional,
                        options: 0,
                    }
                })
                .collect(),
        })
        .collect();
    CatalogCommand {
        name: definition.name.clone(),
        description: definition.description.clone(),
        flags: 0,
        permission_level: if definition.permissions.is_empty() {
            0
        } else {
            1
        },
        aliases_offset: None,
        chained_subcommand_offsets: Vec::new(),
        overloads,
    }
}

/// Construit le paquet pour un joueur : commandes vanilla visibles à son niveau, puis les commandes
/// supplémentaires (`extras`, déjà filtrées par permission), énumérations dynamiques remplies.
pub fn build_packet<'a>(
    is_op: bool,
    extras: impl Iterator<Item = &'a CommandDefinition>,
    soft: &dyn SoftEnumValues,
) -> AvailableCommandsPacket {
    to_packet(&build_catalog(is_op, extras, Some(soft)))
}

/// Catalogue d'un émetteur : commandes vanilla visibles à son niveau, puis `extras` ; sans `soft`, les
/// énumérations dynamiques gardent les valeurs relevées sur BDS.
pub fn build_catalog<'a>(
    is_op: bool,
    extras: impl Iterator<Item = &'a CommandDefinition>,
    soft: Option<&dyn SoftEnumValues>,
) -> CommandCatalog {
    let mut catalog = vanilla().clone();
    // Un opérateur voit tout, comme sur BDS ; un membre ne voit que le niveau « any ».
    if !is_op {
        catalog.commands.retain(|c| c.permission_level == 0);
    }
    for definition in extras {
        if catalog.command_index(&definition.name).is_some() {
            continue;
        }
        let command = extra_command(&mut catalog, definition);
        let aliases: Vec<String> = definition
            .aliases
            .iter()
            .filter(|a| catalog.command_index(a).is_none())
            .cloned()
            .collect();
        let _ = catalog.add_command(command, &aliases);
    }
    if let Some(soft) = soft {
        for soft_enum in &mut catalog.soft_enums {
            if let Some(values) = soft.values(&soft_enum.name) {
                soft_enum.values = values;
            }
        }
    }
    catalog
}

pub fn to_packet(catalog: &CommandCatalog) -> AvailableCommandsPacket {
    AvailableCommandsPacket {
        enum_values: catalog.enum_values.clone(),
        chained_subcommand_values: catalog.chained_subcommand_values.clone(),
        suffixes: catalog.suffixes.clone(),
        enums: catalog
            .enums
            .iter()
            .map(|e| AvailableCommandsEnum {
                name: e.name.clone(),
                value_indices: e.values.clone(),
            })
            .collect(),
        chained_subcommands: catalog
            .chained_subcommands
            .iter()
            .map(|c| AvailableCommandsChained {
                name: c.name.clone(),
                values: c.values.clone(),
            })
            .collect(),
        commands: catalog
            .commands
            .iter()
            .map(|c| AvailableCommandsEntry {
                name: c.name.clone(),
                description: c.description.clone(),
                flags: c.flags,
                permission_level: c.permission_level,
                aliases_offset: c.aliases_offset,
                chained_subcommand_offsets: c.chained_subcommand_offsets.clone(),
                overloads: c
                    .overloads
                    .iter()
                    .map(|o| AvailableCommandsOverload {
                        chaining: o.chaining,
                        parameters: o
                            .parameters
                            .iter()
                            .map(|p| AvailableCommandsParameter {
                                name: p.name.clone(),
                                type_info: p.type_info,
                                optional: p.optional,
                                options: p.options,
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
        soft_enums: catalog
            .soft_enums
            .iter()
            .map(|e| AvailableCommandsSoftEnum {
                name: e.name.clone(),
                values: e.values.clone(),
            })
            .collect(),
        constraints: catalog
            .constraints
            .iter()
            .map(|(value, index, constraints)| AvailableCommandsConstraint {
                enum_value_index: *value,
                enum_index: *index,
                constraints: constraints.clone(),
            })
            .collect(),
    }
}

/// Valeurs d'une énumération dynamique du catalogue de BDS (`UnlockableRecipeValues`…).
pub fn soft_enum_values(name: &str) -> Vec<String> {
    let catalog = vanilla();
    catalog
        .soft_enums
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.values.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// Le catalogue réencodé tel quel donne exactement le paquet capturé sur BDS 1.26.70.3
    /// (406 236 octets, banc de parité du 2026-12-13).
    #[test]
    fn vanilla_catalog_reencodes_bds_packet() {
        let bytes = to_packet(vanilla()).encode();
        assert_eq!(bytes.len(), 406_236);
        let digest = Sha256::digest(&bytes);
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "da33b773013286283d486d7f51c88f58a4ce8187126e610cfa915b1ad7372297"
        );
    }

    struct NoSoft;
    impl SoftEnumValues for NoSoft {
        fn values(&self, _name: &str) -> Option<Vec<String>> {
            None
        }
    }

    #[test]
    fn member_sees_only_level_any() {
        let packet = build_packet(false, std::iter::empty(), &NoSoft);
        let names: Vec<&str> = packet.commands.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"list") && names.contains(&"tell"));
        assert!(!names.contains(&"give"));
    }

    #[test]
    fn extras_are_appended_with_aliases() {
        let mut definition = CommandDefinition::new("menu", "Ouvre le menu");
        definition.aliases = vec!["m".into()];
        let packet = build_packet(true, std::iter::once(&definition), &NoSoft);
        let entry = packet.commands.iter().find(|c| c.name == "menu").unwrap();
        let aliases = &packet.enums[entry.aliases_offset.unwrap() as usize];
        let names: Vec<&str> = aliases
            .value_indices
            .iter()
            .map(|&i| packet.enum_values[i as usize].as_str())
            .collect();
        assert_eq!(names, ["menu", "m"]);
    }
}
