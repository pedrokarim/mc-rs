//! Commandes proposées par la console du terminal : le catalogue qu'un opérateur reçoit
//! (`AvailableCommands`), converti au format de `mc-rs-console`, descriptions en anglais.

use mc_rs_command::catalog::ArgKind;
use mc_rs_command::CommandCatalog;
use mc_rs_console::{CommandSpec, ParamKind, ParamSpec};

use super::{catalog, lang, ServerCommandSystem};

/// Toutes les commandes, vanilla puis celles de mc-rs et des plugins : la console a tous les droits.
pub fn console_commands(system: &ServerCommandSystem) -> Vec<CommandSpec> {
    let catalog = catalog::build_catalog(true, system.map.definitions(), None);
    let mut specs: Vec<CommandSpec> = catalog
        .commands
        .iter()
        .map(|command| CommandSpec {
            name: command.name.clone(),
            aliases: catalog
                .aliases(command)
                .into_iter()
                .filter(|alias| !alias.eq_ignore_ascii_case(&command.name))
                .map(String::from)
                .collect(),
            description: description(&command.description),
            overloads: command
                .overloads
                .iter()
                .map(|overload| {
                    overload
                        .parameters
                        .iter()
                        .map(|parameter| ParamSpec {
                            name: parameter.name.clone(),
                            kind: param_kind(&catalog, parameter.type_info),
                            optional: parameter.optional,
                        })
                        .collect()
                })
                .collect(),
        })
        .collect();
    specs.sort_by(|a, b| a.name.cmp(&b.name));
    specs
}

/// Les commandes vanilla portent une clé de traduction, celles de mc-rs un texte. Une clé absente du
/// fichier de langue (`gameTest.description`) ne s'affiche pas.
fn description(text: &str) -> String {
    match lang::lookup(text) {
        Some(english) => english.to_string(),
        None if !text.contains(' ') && text.ends_with(".description") => String::new(),
        None => text.to_string(),
    }
}

fn param_kind(catalog: &CommandCatalog, type_info: u32) -> ParamKind {
    match ArgKind::from_type_info(type_info) {
        ArgKind::Int | ArgKind::WildcardInt => ParamKind::Int,
        ArgKind::Float => ParamKind::Float,
        ArgKind::Target | ArgKind::WildcardTarget => ParamKind::Target,
        ArgKind::BlockPosition | ArgKind::Position => ParamKind::Position,
        ArgKind::Message | ArgKind::RawText => ParamKind::Rest,
        ArgKind::Json | ArgKind::BlockStates => ParamKind::Json,
        ArgKind::Command => ParamKind::Command,
        ArgKind::Enum(index) => ParamKind::Enum {
            name: catalog.enum_name(index).to_string(),
            values: catalog
                .enum_values(index)
                .into_iter()
                .map(String::from)
                .collect(),
        },
        ArgKind::SoftEnum(index) => {
            let soft = catalog.soft_enums.get(index);
            ParamKind::SoftEnum {
                name: soft.map(|s| s.name.clone()).unwrap_or_default(),
                values: soft.map(|s| s.values.clone()).unwrap_or_default(),
            }
        }
        ArgKind::Postfix(index) => ParamKind::Postfix {
            suffix: catalog.suffix(index).to_string(),
        },
        // shortcut: seule la première sous-commande d'`execute` est proposée, la suite n'est pas
        // vérifiée ; à reprendre en complétant chaque sous-commande avec ses propres paramètres.
        ArgKind::Chained(index) => ParamKind::Subcommand {
            values: catalog
                .chained_subcommands
                .get(index)
                .map(|chained| {
                    chained
                        .values
                        .iter()
                        .filter_map(|(value, _)| {
                            catalog
                                .chained_subcommand_values
                                .get(*value as usize)
                                .cloned()
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        ArgKind::Value
        | ArgKind::Operator
        | ArgKind::CompareOperator
        | ArgKind::FilePath
        | ArgKind::FullIntegerRange
        | ArgKind::String
        | ArgKind::ClockTimeMarker
        | ArgKind::Unknown(_) => ParamKind::Word,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_and_server_commands_with_english_descriptions() {
        let specs = console_commands(&super::super::build_command_system());
        let gamemode = specs.iter().find(|s| s.name == "gamemode").unwrap();
        assert_eq!(gamemode.description, "Sets a player's game mode.");
        assert!(gamemode.overloads.iter().any(|o| matches!(
            &o[0].kind,
            ParamKind::Enum { values, .. } if values.iter().any(|v| v == "creative")
        )));
        let teleport = specs.iter().find(|s| s.name == "teleport").unwrap();
        assert_eq!(teleport.aliases, ["tp"]);
        // Commande propre à mc-rs.
        assert!(specs.iter().any(|s| s.name == "timings"));
        let execute = specs.iter().find(|s| s.name == "execute").unwrap();
        assert!(execute.overloads.iter().any(|o| o
            .iter()
            .any(|p| matches!(&p.kind, ParamKind::Subcommand { values } if values.iter().any(|v| v == "as")))));
    }
}
