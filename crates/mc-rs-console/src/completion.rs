//! Complétion et aide en ligne : à partir du texte situé avant le curseur, trouve le mot en cours,
//! les surcharges encore possibles, le paramètre attendu et les valeurs à proposer.
//!
//! La vérification se limite à la forme (nombre, valeur d'une liste, trois coordonnées) : le serveur
//! reste seul juge à l'exécution.

use crate::spec::{CommandSpec, ParamKind, ParamSpec};

/// Nombre maximal de suggestions gardées après filtrage.
const MAX_CANDIDATES: usize = 200;

/// Sélecteurs proposés pour un paramètre de cible.
const SELECTORS: [(&str, &str); 6] = [
    ("@a", "all players"),
    ("@e", "all entities"),
    ("@p", "nearest player"),
    ("@r", "random player"),
    ("@s", "the executor"),
    ("@initiator", "the NPC's initiator"),
];

/// Résultat d'une complétion.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Completion {
    /// Début, en octets, du mot qu'une suggestion remplace.
    pub replace_from: usize,
    /// Mot en cours de saisie (peut être vide).
    pub partial: String,
    pub candidates: Vec<Candidate>,
    pub hint: Option<Hint>,
}

/// Une valeur proposée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub value: String,
    /// Texte secondaire : description d'une commande, nom du paramètre.
    pub detail: String,
}

/// Aide affichée sous la saisie : la surcharge en cours, ou l'erreur de forme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    Signature(Vec<HintPart>),
    Error(String),
}

/// Morceau de signature ; `active` marque le paramètre attendu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintPart {
    pub text: String,
    pub active: bool,
}

/// Mot de la ligne, en octets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token {
    start: usize,
    end: usize,
}

/// Découpe en mots : les espaces séparent, sauf entre guillemets et entre crochets ou accolades
/// (`@e[type=pig, r=5]`, états de bloc, JSON).
fn tokenize(line: &str, offset: usize) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start: Option<usize> = None;
    let mut depth = 0i32;
    let mut quoted = false;
    for (index, c) in line.char_indices() {
        if start.is_none() {
            if c.is_whitespace() {
                continue;
            }
            start = Some(index);
        }
        match c {
            '"' => quoted = !quoted,
            '[' | '{' if !quoted => depth += 1,
            ']' | '}' if !quoted => depth -= 1,
            c if c.is_whitespace() && !quoted && depth <= 0 => {
                if let Some(begin) = start.take() {
                    tokens.push(Token {
                        start: offset + begin,
                        end: offset + index,
                    });
                }
                depth = 0;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        tokens.push(Token {
            start: offset + begin,
            end: offset + line.len(),
        });
    }
    tokens
}

/// Valeur qui commence par `prefix`, sans tenir compte de la casse ni de l'espace de noms
/// `minecraft:`.
fn matches_prefix(value: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let value = value.to_ascii_lowercase();
    let prefix = prefix.to_ascii_lowercase();
    value.starts_with(&prefix)
        || value
            .strip_prefix("minecraft:")
            .is_some_and(|rest| rest.starts_with(&prefix))
}

fn same_value(a: &str, b: &str) -> bool {
    let strip = |s: &str| {
        s.to_ascii_lowercase()
            .trim_start_matches("minecraft:")
            .to_string()
    };
    strip(a) == strip(b)
}

/// Coordonnée : nombre, `~` ou `^`, suivis ou non d'un décalage.
fn is_coordinate(token: &str) -> bool {
    let rest = token
        .strip_prefix('~')
        .or_else(|| token.strip_prefix('^'))
        .unwrap_or(token);
    if rest.is_empty() {
        return token.starts_with('~') || token.starts_with('^');
    }
    rest.parse::<f64>().is_ok()
}

/// Forme d'un mot pour un paramètre qui en prend un seul.
fn accepts(kind: &ParamKind, token: &str) -> bool {
    match kind {
        ParamKind::Int => token.parse::<i64>().is_ok() || token == "*",
        ParamKind::Float => token.parse::<f64>().is_ok() || is_coordinate(token),
        ParamKind::Enum { values, .. } => values.iter().any(|v| same_value(v, token)),
        ParamKind::Postfix { suffix } => {
            let lower = token.to_ascii_lowercase();
            let number = lower
                .strip_suffix(&suffix.to_ascii_lowercase())
                .unwrap_or(&lower);
            number.parse::<i64>().is_ok()
        }
        ParamKind::Position
        | ParamKind::Word
        | ParamKind::Target
        | ParamKind::Rest
        | ParamKind::Json
        | ParamKind::Command
        | ParamKind::SoftEnum { .. }
        | ParamKind::Subcommand { .. } => !token.is_empty(),
    }
}

/// Où en est une surcharge après les mots déjà complets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    /// Le paramètre `param` est attendu.
    At { param: usize },
    /// Le reste de la ligne appartient au paramètre `param` (message, commande, sous-commande).
    Free { param: usize },
    /// Tous les paramètres sont remplis.
    End,
    /// Le mot `token` ne convient pas ; `param` est le paramètre qu'il devait remplir (`None` : de trop).
    Fail { token: usize, param: Option<usize> },
}

fn walk(params: &[ParamSpec], done: &[&str]) -> Walk {
    let mut token = 0;
    let mut param = 0;
    while token < done.len() {
        let Some(spec) = params.get(param) else {
            return Walk::Fail { token, param: None };
        };
        match &spec.kind {
            ParamKind::Rest | ParamKind::Command | ParamKind::Subcommand { .. } => {
                return Walk::Free { param };
            }
            ParamKind::Position => {
                for _ in 0..3 {
                    let Some(word) = done.get(token) else {
                        return Walk::At { param };
                    };
                    if !is_coordinate(word) {
                        return Walk::Fail {
                            token,
                            param: Some(param),
                        };
                    }
                    token += 1;
                }
                param += 1;
            }
            kind => {
                if !accepts(kind, done[token]) {
                    return Walk::Fail {
                        token,
                        param: Some(param),
                    };
                }
                token += 1;
                param += 1;
            }
        }
    }
    if param < params.len() {
        Walk::At { param }
    } else {
        Walk::End
    }
}

/// Valeurs à proposer pour un paramètre ; `dynamic` donne celles du moment (joueurs connectés…).
fn values_for(
    kind: &ParamKind,
    dynamic: &dyn Fn(&ParamKind) -> Option<Vec<String>>,
) -> Vec<Candidate> {
    let plain = |values: Vec<String>, detail: &str| {
        values
            .into_iter()
            .map(|value| Candidate {
                value,
                detail: detail.to_string(),
            })
            .collect::<Vec<_>>()
    };
    // Les abréviations d'une lettre (`c` pour `creative`) restent acceptées mais ne sont pas proposées :
    // elles doubleraient la liste.
    let words = |values: Vec<String>| {
        values
            .into_iter()
            .filter(|v| v.chars().count() > 1)
            .collect::<Vec<_>>()
    };
    match kind {
        ParamKind::Enum { name, values } => {
            plain(words(dynamic(kind).unwrap_or_else(|| values.clone())), name)
        }
        ParamKind::SoftEnum { name, values } => {
            plain(words(dynamic(kind).unwrap_or_else(|| values.clone())), name)
        }
        ParamKind::Subcommand { values } => plain(values.clone(), "subcommand"),
        ParamKind::Target => {
            let mut out = plain(dynamic(kind).unwrap_or_default(), "player");
            out.extend(SELECTORS.iter().map(|(value, detail)| Candidate {
                value: value.to_string(),
                detail: detail.to_string(),
            }));
            out
        }
        _ => plain(dynamic(kind).unwrap_or_default(), ""),
    }
}

/// Signature d'une surcharge, avec le paramètre attendu marqué.
fn signature(command: &str, params: &[ParamSpec], active: Option<usize>) -> Hint {
    let mut parts = vec![HintPart {
        text: command.to_string(),
        active: false,
    }];
    for (index, param) in params.iter().enumerate() {
        let (open, close) = if param.optional {
            ('[', ']')
        } else {
            ('<', '>')
        };
        parts.push(HintPart {
            text: format!("{open}{}: {}{close}", param.name, param.kind.label()),
            active: active == Some(index),
        });
    }
    Hint::Signature(parts)
}

/// Commande désignée par son nom ou un alias.
pub fn find_command<'a>(commands: &'a [CommandSpec], label: &str) -> Option<&'a CommandSpec> {
    commands.iter().find(|command| {
        command.name.eq_ignore_ascii_case(label)
            || command
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(label))
    })
}

/// Complète `line`, le texte situé avant le curseur.
pub fn complete(
    line: &str,
    commands: &[CommandSpec],
    dynamic: &dyn Fn(&ParamKind) -> Option<Vec<String>>,
) -> Completion {
    let trimmed = line.trim_start();
    let mut body_start = line.len() - trimmed.len();
    if trimmed.starts_with('/') {
        body_start += 1;
    }
    let tokens = tokenize(&line[body_start..], body_start);
    let open = tokens.last().is_some_and(|t| t.end == line.len());
    let text = |t: &Token| &line[t.start..t.end];

    // Nom de commande en cours.
    if tokens.is_empty() || (tokens.len() == 1 && open) {
        let prefix = tokens.first().map(text).unwrap_or("");
        let mut candidates: Vec<Candidate> = Vec::new();
        for command in commands {
            for label in std::iter::once(&command.name).chain(command.aliases.iter()) {
                if matches_prefix(label, prefix) {
                    candidates.push(Candidate {
                        value: label.clone(),
                        detail: command.description.clone(),
                    });
                }
            }
        }
        sort_candidates(&mut candidates, prefix);
        let hint = find_command(commands, prefix)
            .and_then(|command| command.overloads.first().map(|o| (command, o)))
            .map(|(command, overload)| signature(&command.name, overload, None));
        return Completion {
            replace_from: tokens.first().map(|t| t.start).unwrap_or(line.len()),
            partial: prefix.to_string(),
            candidates,
            hint,
        };
    }

    let label = text(&tokens[0]);
    let Some(command) = find_command(commands, label) else {
        return Completion {
            replace_from: line.len(),
            hint: Some(Hint::Error(format!("Unknown command: {label}"))),
            ..Completion::default()
        };
    };

    let args: Vec<&str> = tokens[1..].iter().map(text).collect();
    let (done, partial, replace_from) = if open {
        let last = tokens.last().copied().unwrap_or(tokens[0]);
        (&args[..args.len() - 1], text(&last), last.start)
    } else {
        (&args[..], "", line.len())
    };

    let walks: Vec<Walk> = command
        .overloads
        .iter()
        .map(|params| walk(params, done))
        .collect();

    let mut candidates = Vec::new();
    let mut hint = None;
    for (params, state) in command.overloads.iter().zip(&walks) {
        match *state {
            Walk::At { param } => {
                if hint.is_none() {
                    hint = Some(signature(&command.name, params, Some(param)));
                }
                for candidate in values_for(&params[param].kind, dynamic) {
                    if matches_prefix(&candidate.value, partial)
                        && !candidates
                            .iter()
                            .any(|c: &Candidate| c.value == candidate.value)
                    {
                        candidates.push(candidate);
                    }
                }
            }
            Walk::Free { param } => {
                if hint.is_none() {
                    hint = Some(signature(&command.name, params, Some(param)));
                }
                // Première valeur d'une sous-commande enchaînée : proposée tant qu'elle n'est pas tapée.
                if let ParamKind::Subcommand { values } = &params[param].kind {
                    if done.len() == param {
                        for value in values {
                            if matches_prefix(value, partial) {
                                candidates.push(Candidate {
                                    value: value.clone(),
                                    detail: "subcommand".to_string(),
                                });
                            }
                        }
                    }
                }
            }
            Walk::End | Walk::Fail { .. } => {}
        }
    }
    if hint.is_none() {
        if let Some(index) = walks.iter().position(|w| *w == Walk::End) {
            hint = Some(signature(&command.name, &command.overloads[index], None));
        }
    }
    if hint.is_none() {
        hint = failure_hint(command, &walks, done);
    }
    sort_candidates(&mut candidates, partial);
    Completion {
        replace_from,
        partial: partial.to_string(),
        candidates,
        hint,
    }
}

/// Erreur de la surcharge allée le plus loin.
fn failure_hint(command: &CommandSpec, walks: &[Walk], done: &[&str]) -> Option<Hint> {
    let (index, token, param) = walks
        .iter()
        .enumerate()
        .filter_map(|(index, walk)| match *walk {
            Walk::Fail { token, param } => Some((index, token, param)),
            _ => None,
        })
        // À égalité, la première surcharge, comme l'ordre de déclaration.
        .rev()
        .max_by_key(|(_, token, _)| *token)?;
    let word = done.get(token).copied().unwrap_or_default();
    Some(Hint::Error(match param {
        Some(param) => {
            let spec = &command.overloads[index][param];
            format!(
                "Unexpected \"{word}\": expected {} ({})",
                spec.name,
                spec.kind.label()
            )
        }
        None => format!("Too many arguments: \"{word}\""),
    }))
}

/// Les valeurs qui commencent exactement par le mot tapé d'abord, puis l'ordre alphabétique.
fn sort_candidates(candidates: &mut Vec<Candidate>, partial: &str) {
    let lower = partial.to_ascii_lowercase();
    candidates.sort_by(|a, b| {
        let a_direct = a.value.to_ascii_lowercase().starts_with(&lower);
        let b_direct = b.value.to_ascii_lowercase().starts_with(&lower);
        b_direct.cmp(&a_direct).then_with(|| {
            a.value
                .to_ascii_lowercase()
                .cmp(&b.value.to_ascii_lowercase())
        })
    });
    candidates.dedup_by(|a, b| a.value == b.value);
    candidates.truncate(MAX_CANDIDATES);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn param(name: &str, kind: ParamKind, optional: bool) -> ParamSpec {
        ParamSpec {
            name: name.to_string(),
            kind,
            optional,
        }
    }

    fn game_mode() -> ParamKind {
        ParamKind::Enum {
            name: "GameMode".to_string(),
            values: ["survival", "creative", "adventure", "spectator", "c", "s"]
                .map(String::from)
                .to_vec(),
        }
    }

    fn commands() -> Vec<CommandSpec> {
        vec![
            CommandSpec {
                name: "gamemode".to_string(),
                aliases: vec![],
                description: "Sets a player's game mode.".to_string(),
                overloads: vec![
                    vec![
                        param("gameMode", game_mode(), false),
                        param("player", ParamKind::Target, true),
                    ],
                    vec![
                        param("gameMode", ParamKind::Int, false),
                        param("player", ParamKind::Target, true),
                    ],
                ],
            },
            CommandSpec {
                name: "give".to_string(),
                aliases: vec![],
                description: "Gives an item to a player.".to_string(),
                overloads: vec![vec![
                    param("player", ParamKind::Target, false),
                    param(
                        "itemName",
                        ParamKind::Enum {
                            name: "Item".to_string(),
                            values: vec!["minecraft:apple".into(), "minecraft:arrow".into()],
                        },
                        false,
                    ),
                    param("amount", ParamKind::Int, true),
                ]],
            },
            CommandSpec {
                name: "tp".to_string(),
                aliases: vec!["teleport".to_string()],
                description: "Teleports entities.".to_string(),
                overloads: vec![vec![
                    param("destination", ParamKind::Position, false),
                    param(
                        "checkForBlocks",
                        ParamKind::Enum {
                            name: "Boolean".to_string(),
                            values: vec!["true".into(), "false".into()],
                        },
                        true,
                    ),
                ]],
            },
            CommandSpec {
                name: "say".to_string(),
                aliases: vec![],
                description: "Sends a message.".to_string(),
                overloads: vec![vec![param("message", ParamKind::Rest, false)]],
            },
        ]
    }

    fn players(kind: &ParamKind) -> Option<Vec<String>> {
        matches!(kind, ParamKind::Target).then(|| vec!["Steve".to_string(), "Alex".to_string()])
    }

    fn values(completion: &Completion) -> Vec<&str> {
        completion
            .candidates
            .iter()
            .map(|c| c.value.as_str())
            .collect()
    }

    #[test]
    fn command_names_and_aliases_by_prefix() {
        let c = complete("t", &commands(), &players);
        assert_eq!(values(&c), ["teleport", "tp"]);
        assert_eq!(c.replace_from, 0);
        let c = complete("/ga", &commands(), &players);
        assert_eq!(values(&c), ["gamemode"]);
        assert_eq!(c.replace_from, 1);
    }

    #[test]
    fn enum_values_after_the_name() {
        let c = complete("gamemode ", &commands(), &players);
        assert_eq!(
            values(&c),
            ["adventure", "creative", "spectator", "survival"]
        );
        assert_eq!(c.replace_from, 9);
        let Some(Hint::Signature(parts)) = c.hint else {
            panic!("signature attendue")
        };
        assert!(parts[1].active && parts[1].text == "<gameMode: GameMode>");
    }

    #[test]
    fn players_and_selectors_for_a_target() {
        let c = complete("gamemode creative S", &commands(), &players);
        assert_eq!(values(&c), ["Steve"]);
        let c = complete("gamemode 1 @", &commands(), &players);
        assert!(values(&c).contains(&"@a") && values(&c).contains(&"@e"));
    }

    #[test]
    fn namespaced_values_match_without_namespace() {
        let c = complete("give Steve ap", &commands(), &players);
        assert_eq!(values(&c), ["minecraft:apple"]);
    }

    #[test]
    fn positions_take_three_words() {
        let c = complete("tp ~ ~1 ~ ", &commands(), &players);
        assert_eq!(values(&c), ["false", "true"]);
        let c = complete("tp ~ ~1 ", &commands(), &players);
        assert!(c.candidates.is_empty());
        assert!(matches!(c.hint, Some(Hint::Signature(_))));
    }

    #[test]
    fn errors_name_the_expected_parameter() {
        let c = complete("gamemode flying ", &commands(), &players);
        assert_eq!(
            c.hint,
            Some(Hint::Error(
                "Unexpected \"flying\": expected gameMode (GameMode)".to_string()
            ))
        );
        let c = complete("say hello there friend", &commands(), &players);
        assert!(matches!(c.hint, Some(Hint::Signature(_))));
        let c = complete("nope ", &commands(), &players);
        assert_eq!(
            c.hint,
            Some(Hint::Error("Unknown command: nope".to_string()))
        );
    }

    #[test]
    fn selectors_with_spaces_stay_one_word() {
        let tokens = tokenize("tp @e[type=pig, r=5] ~ ~ ~", 0);
        assert_eq!(tokens.len(), 5);
        assert_eq!(tokens[1], Token { start: 3, end: 20 });
    }
}
