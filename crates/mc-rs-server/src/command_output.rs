//! Réponses des commandes, au format de BDS.
//!
//! Relevé sur BDS 1.26.66.1 (`bds-capture parity`, suite `commandes`) : une commande envoyée par un joueur
//! (CommandRequest) reçoit un seul CommandOutput, de type `alloutput`, qui renvoie l'origine de la requête
//! et porte des clés de traduction avec leurs paramètres (`commands.time.clock.set`,
//! `["minecraft:overworld", "1000"]`) ; le client les traduit dans sa langue. Le joueur visé par certaines
//! commandes (`/tp`, `/gamemode`, `/give`) reçoit en plus un Text de type JSON (rawtext `translate`/`with`),
//! envoyé avant le CommandOutput.
//!
//! La console et RCON n'ont pas de client pour traduire : le message y est rendu en anglais avec
//! `data/lang/en_US.lang` (sous-ensemble du fichier de langue de bedrock-samples).

use std::collections::HashMap;
use std::sync::OnceLock;

use mc_rs_proto::packets::command::{CommandOrigin, CommandOutput, CommandOutputMessage};

const LANG_FILE: &str = include_str!("../data/lang/en_US.lang");

fn lang_table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        LANG_FILE
            .lines()
            .filter(|line| !line.starts_with("##"))
            .filter_map(|line| line.split_once('='))
            .collect()
    })
}

/// Texte anglais d'une clé de traduction.
pub fn lang(key: &str) -> Option<&'static str> {
    lang_table().get(key).copied()
}

/// Rend une clé et ses paramètres en anglais, comme le client : `%s`, `%d`, `%1$s`, `%1$d`, `%%` ; un
/// paramètre qui commence par `%` est lui-même une clé (`%createWorldScreen.gameMode.creative`). Une clé
/// inconnue est rendue telle quelle, suivie de ses paramètres.
pub fn render(key: &str, params: &[String]) -> String {
    let resolved: Vec<String> = params.iter().map(|p| resolve_param(p)).collect();
    let Some(template) = lang(key) else {
        if resolved.is_empty() {
            return key.to_string();
        }
        return format!("{key} [{}]", resolved.join(", "));
    };
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0usize;
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'%') {
            chars.next();
            out.push('%');
            continue;
        }
        // %N$s / %N$d, ou %s / %d.
        let mut digits = String::new();
        while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
            digits.push(d);
            chars.next();
        }
        let index = if !digits.is_empty() && chars.peek() == Some(&'$') {
            chars.next();
            digits.parse::<usize>().unwrap_or(1).saturating_sub(1)
        } else {
            if !digits.is_empty() {
                // « %5 » sans « $ » : pas un paramètre, le texte reste.
                out.push('%');
                out.push_str(&digits);
                continue;
            }
            let i = next;
            next += 1;
            i
        };
        match chars.peek() {
            Some('s') | Some('d') => {
                chars.next();
                out.push_str(resolved.get(index).map(String::as_str).unwrap_or(""));
            }
            _ => out.push('%'),
        }
    }
    out
}

fn resolve_param(param: &str) -> String {
    param
        .strip_prefix('%')
        .and_then(lang)
        .map(str::to_string)
        .unwrap_or_else(|| param.to_string())
}

/// Text JSON de BDS pour un message traduit : `{"rawtext":[{"translate":…,"with":{"rawtext":[{"text":…}]}}]}`,
/// suivi d'un saut de ligne, comme BDS l'écrit.
pub fn rawtext(key: &str, params: &[String]) -> String {
    let with: Vec<serde_json::Value> = params
        .iter()
        .map(|p| serde_json::json!({ "text": p }))
        .collect();
    let value = serde_json::json!({
        "rawtext": [{ "translate": key, "with": { "rawtext": with } }]
    });
    format!("{value}\n")
}

/// Commande d'un joueur en attente d'exécution, avec l'origine de sa CommandRequest (absente pour une
/// commande venue d'un formulaire, d'un menu ou du chat).
#[derive(Debug, Clone)]
pub struct PendingCommand {
    pub line: String,
    pub origin: Option<CommandOrigin>,
}

impl From<String> for PendingCommand {
    fn from(line: String) -> Self {
        Self { line, origin: None }
    }
}

/// Messages d'une commande envoyée par CommandRequest, renvoyés en un seul CommandOutput.
pub struct CommandOutputCollector {
    origin: CommandOrigin,
    messages: Vec<CommandOutputMessage>,
}

impl CommandOutputCollector {
    pub fn new(origin: CommandOrigin) -> Self {
        Self {
            origin,
            messages: Vec::new(),
        }
    }

    pub fn push(&mut self, message_id: impl Into<String>, success: bool, parameters: Vec<String>) {
        self.messages.push(CommandOutputMessage {
            message_id: message_id.into(),
            success,
            parameters,
        });
    }

    /// Charge du CommandOutput ; `success_count` vaut 1 pour une commande réussie, 0 sinon (BDS).
    pub fn finish(self, success: bool) -> Vec<u8> {
        CommandOutput {
            origin: self.origin,
            success_count: u32::from(success),
            messages: self.messages,
        }
        .encode()
    }
}

/// Échec d'une commande : message en échec (`Successful? = false`) dans le CommandOutput, texte anglais
/// ailleurs. Commande inconnue : `commands.generic.syntax` avec le texte avant, le mot fautif et le texte
/// après, comme BDS (`["", "notacommand", ""]`).
pub fn report_error(
    runtime: &mut crate::commands::ExecutionContext<'_>,
    line: &str,
    error: &mc_rs_command::CommandDispatchError,
) {
    use crate::commands::ServerCommandRuntime;
    use mc_rs_command::CommandDispatchError;

    let (key, params) = match error {
        CommandDispatchError::Translated { key, params } => (key.clone(), params.clone()),
        CommandDispatchError::NotFound(label) => {
            let body = line.trim_start().trim_start_matches('/');
            let rest = body
                .get(label.len()..)
                .filter(|_| body.len() >= label.len())
                .unwrap_or("");
            (
                "commands.generic.syntax".to_string(),
                vec![String::new(), label.clone(), rest.to_string()],
            )
        }
        other => (other.to_string(), Vec::new()),
    };
    match runtime.command_output.as_mut() {
        Some(collector) => collector.push(key, false, params),
        None => runtime.send_feedback(&render(&key, &params)),
    }
}

/// Nom anglais d'un item, comme BDS l'écrit dans `commands.give.success` (« Diamond »).
pub fn item_name(identifier: &str) -> String {
    let short = identifier.strip_prefix("minecraft:").unwrap_or(identifier);
    // shortcut: clé devinée (item.<nom>.name puis tile.<nom>.name), juste pour les items au nom régulier ; à
    // remplacer par la table des noms d'items quand le domaine objets la fournira.
    lang(&format!("item.{short}.name"))
        .or_else(|| lang(&format!("tile.{short}.name")))
        .map(str::to_string)
        .unwrap_or_else(|| identifier.to_string())
}

/// Nom anglais d'une entité (`entity.<nom>.name`), comme BDS l'écrit dans `commands.kill.successful`.
pub fn entity_name(identifier: &str) -> String {
    let short = identifier.strip_prefix("minecraft:").unwrap_or(identifier);
    lang(&format!("entity.{short}.name"))
        .map(str::to_string)
        .unwrap_or_else(|| identifier.to_string())
}

/// Paramètre de mode de jeu de BDS (`%createWorldScreen.gameMode.creative`), pour un mode de
/// `parse_gamemode` (0 survie, 1 créatif, 2 aventure, 3 spectateur).
pub fn gamemode_param(mode: i32) -> String {
    let name = match mode {
        0 => "survival",
        1 => "creative",
        2 => "adventure",
        3 => "spectator",
        _ => "default",
    };
    format!("%createWorldScreen.gameMode.{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_positional_and_nested_keys() {
        assert_eq!(
            render(
                "commands.time.clock.set",
                &["minecraft:overworld".into(), "1000".into()]
            ),
            "Set the time of 'minecraft:overworld' to 1000"
        );
        assert_eq!(
            render("commands.gamemode.success.self", &[gamemode_param(1)]),
            "Set own game mode to Creative"
        );
        assert_eq!(
            render("gameMode.changed", &[gamemode_param(0)]),
            "Your game mode has been updated to Survival"
        );
        assert_eq!(render("no.such.key", &[]), "no.such.key");
    }

    #[test]
    fn rawtext_matches_bds() {
        // Relevé sur BDS 1.26.66.1 pour /give @s diamond 5.
        assert_eq!(
            rawtext("commands.give.successRecipient", &["Diamond".into(), "5".into()]),
            "{\"rawtext\":[{\"translate\":\"commands.give.successRecipient\",\"with\":{\"rawtext\":[{\"text\":\"Diamond\"},{\"text\":\"5\"}]}}]}\n"
        );
    }

    #[test]
    fn names() {
        assert_eq!(item_name("minecraft:diamond"), "Diamond");
        assert_eq!(entity_name("minecraft:pig"), "Pig");
    }
}
