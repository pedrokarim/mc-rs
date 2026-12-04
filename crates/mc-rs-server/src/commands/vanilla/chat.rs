//! Discussion et affichage : `/say`, `/me`, `/tell`, `/tellraw`, `/title`, `/titleraw`, `/list`,
//! `/help`.

use mc_rs_command::catalog::{basic, ArgKind, CatalogCommand, CatalogOverload};
use mc_rs_command::{parse_selector, ParsedCommand, TargetArg};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::SetTitle;

use super::{encode_text, names_of, players, text_type, Env};
use crate::commands::catalog;
use crate::commands::context::CommandCx;

/// Remplace les sélecteurs d'un message (`hello @s` → `hello Steve`), comme BDS dans `/say`.
pub fn expand_selectors(env: &Env<'_>, cx: &CommandCx, message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    for (i, word) in message.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if word.starts_with('@') {
            if let Ok(Some(selector)) = parse_selector(word) {
                let target = TargetArg::Selector(Box::new(selector));
                if let Ok(found) =
                    crate::commands::targets::resolve_targets(&*env.rt, &cx.origin, &target)
                {
                    out.push_str(&names_of(&found));
                    continue;
                }
            }
        }
        out.push_str(word);
    }
    out
}

fn sender_xuid(env: &Env<'_>, cx: &CommandCx) -> String {
    // Relevé sur BDS : le XUID est celui du joueur qui a lancé la commande, même quand une vache
    // parle (`/execute as @e[type=cow] run me`), et vide depuis la console.
    match cx.origin.kind {
        crate::commands::context::OriginKind::Player(addr) => env.rt.player_xuid(addr),
        _ => String::new(),
    }
}

/// Message vide : `commands.generic.invalidMessage`, comme BDS (`/say`, `/me`, `/tell @s`).
fn message_or_fail(cx: &mut CommandCx, parsed: &ParsedCommand) -> Option<String> {
    let message = parsed.text("message").unwrap_or_default();
    if message.trim().is_empty() {
        cx.out.error("commands.generic.invalidMessage", Vec::new());
        return None;
    }
    Some(message.to_string())
}

/// `/say <message>` : annonce `[nom] message` à tous.
pub fn say(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(message) = message_or_fail(cx, parsed) else {
        return;
    };
    let message = expand_selectors(env, cx, &message);
    let text = format!("[{}] {}", cx.origin.name, message);
    let payload = encode_text(
        text_type::ANNOUNCEMENT,
        &cx.origin.name,
        &text,
        &sender_xuid(env, cx),
    );
    env.rt.broadcast_packet(packet_id::TEXT, &payload);
    tracing::info!("{text}");
    cx.out.count(1);
}

/// `/me <message>` : `* nom message` à tous.
pub fn me(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(message) = message_or_fail(cx, parsed) else {
        return;
    };
    let message = expand_selectors(env, cx, &message);
    let text = format!("* {} {}", cx.origin.name, message);
    let payload = encode_text(text_type::CHAT, "", &text, &sender_xuid(env, cx));
    env.rt.broadcast_packet(packet_id::TEXT, &payload);
    tracing::info!("{text}");
    cx.out.count(1);
}

/// `/tell <cible> <message>` (`/w`, `/msg`) : chuchotement, et rappel à l'expéditeur.
pub fn tell(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(message) = message_or_fail(cx, parsed) else {
        return;
    };
    let Some(targets) = players(env, cx, parsed, "target") else {
        return;
    };
    let message = expand_selectors(env, cx, &message);
    let xuid = sender_xuid(env, cx);
    let payload = encode_text(text_type::WHISPER, &cx.origin.name, &message, &xuid);
    for target in &targets {
        if let Some(addr) = super::addr_of(env, target) {
            env.rt.send_packet(addr, packet_id::TEXT, &payload);
        }
        cx.out.success(
            "commands.message.display.outgoing",
            vec![super::name_of(target), message.clone()],
        );
    }
    cx.out.count(targets.len() as u32);
}

/// Résout les composants `selector` et `score` d'un rawtext (le client ne sait pas le faire).
fn resolve_rawtext(env: &Env<'_>, cx: &CommandCx, value: &mut serde_json::Value) -> bool {
    let mut changed = false;
    match value {
        serde_json::Value::Object(map) => {
            if let Some(selector) = map.get("selector").and_then(|v| v.as_str()) {
                let text = expand_selectors(env, cx, selector);
                map.clear();
                map.insert("text".into(), text.into());
                return true;
            }
            if let Some(score) = map.get("score").cloned() {
                let name = score.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let objective = score
                    .get("objective")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let text = score_text(env, cx, name, objective);
                map.clear();
                map.insert("text".into(), text.into());
                return true;
            }
            for child in map.values_mut() {
                changed |= resolve_rawtext(env, cx, child);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                changed |= resolve_rawtext(env, cx, item);
            }
        }
        _ => {}
    }
    changed
}

fn score_text(env: &Env<'_>, cx: &CommandCx, name: &str, objective: &str) -> String {
    let participants: Vec<crate::scoreboard::Participant> = if name == "*" {
        cx.origin
            .executor
            .and_then(|_| super::self_entity(env, cx))
            .map(|e| vec![crate::commands::scores::participant_of(&e)])
            .unwrap_or_default()
    } else if name.starts_with('@') {
        match parse_selector(name) {
            Ok(Some(selector)) => crate::commands::targets::resolve_targets(
                &*env.rt,
                &cx.origin,
                &TargetArg::Selector(Box::new(selector)),
            )
            .unwrap_or_default()
            .iter()
            .map(crate::commands::scores::participant_of)
            .collect(),
            _ => Vec::new(),
        }
    } else {
        vec![super::scoreboard::participant_by_name(env, name)]
    };
    let board = env.rt.scoreboard_view();
    participants
        .iter()
        .filter_map(|p| board.score(objective, p))
        .map(|s| s.to_string())
        .next()
        .unwrap_or_default()
}

/// Texte JSON à envoyer : tel quel sans sélecteur ni score, comme BDS.
fn rawtext_payload(env: &Env<'_>, cx: &CommandCx, json: &str) -> String {
    if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(json) {
        if resolve_rawtext(env, cx, &mut value) {
            return format!("{value}\n");
        }
    }
    format!("{json}\n")
}

/// `/tellraw <cible> <json>` : texte JSON (type `ObjectWhisper`), sans réponse.
pub fn tellraw(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = players(env, cx, parsed, "target") else {
        return;
    };
    let json = parsed
        .text("raw json message")
        .unwrap_or_default()
        .to_string();
    for target in &targets {
        let Some(addr) = super::addr_of(env, target) else {
            continue;
        };
        let mut target_cx = CommandCx::new(super::origin_of(env, &cx.origin, target));
        target_cx.origin.position = cx.origin.position;
        let text = rawtext_payload(env, &target_cx, &json);
        let payload = encode_text(text_type::OBJECT_WHISPER, "", &text, &sender_xuid(env, cx));
        env.rt.send_packet(addr, packet_id::TEXT, &payload);
    }
    cx.out.count(targets.len() as u32);
}

fn send_title(
    env: &mut Env<'_>,
    addr: std::net::SocketAddr,
    action: i32,
    text: String,
    times: [i32; 3],
) {
    let packet = SetTitle {
        action_type: action,
        text,
        fade_in_time: times[0],
        stay_time: times[1],
        fade_out_time: times[2],
        xuid: env.rt.player_xuid(addr),
        platform_online_id: String::new(),
        filtered_text: String::new(),
    };
    env.rt
        .send_packet(addr, packet_id::SET_TITLE, &packet.encode());
}

fn title_common(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, raw: bool) {
    let mode = parsed.first_enum().unwrap_or_default().to_ascii_lowercase();
    // `/title @s title` sans texte : `commands.generic.invalidMessage` (relevé sur BDS).
    if !raw
        && matches!(mode.as_str(), "title" | "subtitle" | "actionbar")
        && parsed
            .text("titleText")
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        cx.out.error("commands.generic.invalidMessage", Vec::new());
        return;
    }
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    let message = if raw {
        parsed
            .text("raw json titleText")
            .unwrap_or_default()
            .to_string()
    } else {
        parsed.text("titleText").unwrap_or_default().to_string()
    };
    let times = [
        parsed.int("fadeIn").unwrap_or(-1),
        parsed.int("stay").unwrap_or(-1),
        parsed.int("fadeOut").unwrap_or(-1),
    ];
    for target in &targets {
        let Some(addr) = super::addr_of(env, target) else {
            continue;
        };
        let (action, text, t) = match mode.as_str() {
            "clear" => (SetTitle::TYPE_CLEAR, String::new(), [-1; 3]),
            "reset" => (SetTitle::TYPE_RESET, String::new(), [-1; 3]),
            "times" => (SetTitle::TYPE_TIMES, String::new(), times),
            other => {
                // Titres JSON : actions 6 à 8 (gophertunnel `TitleActionSetTitleJSON`…).
                let base = match other {
                    "subtitle" => SetTitle::TYPE_SUBTITLE,
                    "actionbar" => SetTitle::TYPE_ACTIONBAR,
                    _ => SetTitle::TYPE_TITLE,
                };
                if raw {
                    let mut target_cx = CommandCx::new(super::origin_of(env, &cx.origin, target));
                    target_cx.origin.position = cx.origin.position;
                    (
                        base + 4,
                        rawtext_payload(env, &target_cx, &message),
                        [-1; 3],
                    )
                } else {
                    (base, expand_selectors(env, cx, &message), [-1; 3])
                }
            }
        };
        send_title(env, addr, action, text, t);
        let key = if raw {
            "commands.titleraw.success"
        } else {
            "commands.title.success"
        };
        cx.out.success(key, vec![super::name_of(target)]);
    }
    cx.out.count(targets.len() as u32);
}

/// `/title <joueur> clear|reset|title|subtitle|actionbar|times …`.
pub fn title(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    title_common(env, cx, parsed, false);
}

/// `/titleraw` : comme `/title`, texte JSON.
pub fn titleraw(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    title_common(env, cx, parsed, true);
}

/// `/list` : nombre de joueurs et leurs noms.
pub fn list(env: &mut Env<'_>, cx: &mut CommandCx, _parsed: &ParsedCommand) {
    let mut names: Vec<String> = env
        .rt
        .selector_entities()
        .into_iter()
        .filter(|e| e.is_player)
        .filter_map(|e| e.name)
        .collect();
    names.sort();
    cx.out.success(
        "commands.players.list",
        vec![names.len().to_string(), env.rt.max_players().to_string()],
    );
    cx.out
        .success("commands.players.list.names", vec![names.join(", ")]);
    cx.out.count(1);
}

// --- /help ---

/// Lignes de `/help` par page (BDS : 7).
const HELP_PAGE_LINES: usize = 7;

fn type_name(catalog: &mc_rs_command::CommandCatalog, type_info: u32) -> String {
    match ArgKind::from_type_info(type_info) {
        ArgKind::Enum(index) | ArgKind::Chained(index) => catalog.enum_name(index).to_string(),
        ArgKind::SoftEnum(_) => "string".into(),
        ArgKind::Postfix(_) | ArgKind::Int | ArgKind::WildcardInt => "int".into(),
        _ => match type_info & 0xFFFF {
            basic::FLOAT => "float".into(),
            basic::VALUE => "value".into(),
            basic::OPERATOR => "operator".into(),
            basic::COMPARE_OPERATOR => "compare operator".into(),
            basic::TARGET | basic::WILDCARD_TARGET => "target".into(),
            basic::FILE_PATH => "filepath".into(),
            basic::FULL_INTEGER_RANGE => "integer range".into(),
            basic::STRING => "string".into(),
            basic::BLOCK_POSITION | basic::POSITION => "x y z".into(),
            basic::MESSAGE => "message".into(),
            basic::RAW_TEXT => "text".into(),
            basic::JSON => "json".into(),
            basic::BLOCK_STATES => "block states".into(),
            basic::CLOCK_TIME_MARKER => "string".into(),
            basic::COMMAND => "command".into(),
            _ => "unknown".into(),
        },
    }
}

/// Ligne d'usage d'une surcharge : `/tp <destination: target>`.
fn usage_line(
    catalog: &mc_rs_command::CommandCatalog,
    label: &str,
    overload: &CatalogOverload,
) -> String {
    let mut line = format!("/{label}");
    for parameter in &overload.parameters {
        line.push(' ');
        let kind = ArgKind::from_type_info(parameter.type_info);
        if let ArgKind::Enum(index) = kind {
            let values = catalog.enum_values(index);
            if values.len() == 1 && !parameter.optional {
                line.push_str(values[0]);
                continue;
            }
        }
        let mut ty = type_name(catalog, parameter.type_info);
        if let ArgKind::Postfix(index) = kind {
            ty = format!("{ty}>{}", catalog.suffix(index));
            line.push_str(&format!("<{}: {ty}", parameter.name));
            continue;
        }
        if parameter.optional {
            line.push_str(&format!("[{}: {ty}]", parameter.name));
        } else {
            line.push_str(&format!("<{}: {ty}>", parameter.name));
        }
    }
    line
}

fn command_usages(
    catalog: &mc_rs_command::CommandCatalog,
    command: &CatalogCommand,
    label: &str,
) -> Vec<String> {
    command
        .overloads
        .iter()
        .filter(|o| !o.chaining)
        .map(|o| usage_line(catalog, label, o))
        .collect()
}

/// Commandes hors catalogue vanilla (propres à mc-rs ou aux plugins) que l'exécutant peut lancer.
fn extra_commands(env: &Env<'_>) -> Vec<mc_rs_command::CommandDefinition> {
    let catalog = catalog::vanilla();
    let visible = env.rt.visible_command_names();
    env.system
        .map
        .definitions()
        .filter(|d| catalog.command(&d.name).is_none() && visible.contains(&d.name))
        .cloned()
        .collect()
}

/// Ligne d'usage d'une commande hors catalogue.
fn extra_usage(definition: &mc_rs_command::CommandDefinition) -> String {
    let usage = definition.usage.trim();
    if usage.starts_with('/') {
        usage.to_string()
    } else if usage.is_empty() {
        format!("/{}", definition.name)
    } else {
        format!("/{} {usage}", definition.name)
    }
}

/// `/help [page]`, `/help <commande>`, `/? …`.
pub fn help(env: &mut Env<'_>, cx: &mut CommandCx, line: &str) {
    let catalog = catalog::vanilla();
    let argument = line.split_whitespace().nth(1).unwrap_or("");
    if !argument.is_empty() && argument.parse::<i64>().is_err() {
        let label = argument.to_ascii_lowercase();
        let Some(command) = catalog.command(&label) else {
            // Commande propre à mc-rs ou à un plugin : description et usage déclarés.
            if let Some(definition) = extra_commands(env)
                .into_iter()
                .find(|d| d.name == label || d.aliases.contains(&label))
            {
                cx.out
                    .success(format!("§e{}:", definition.name), Vec::new());
                cx.out.success(definition.description.clone(), Vec::new());
                cx.out.success(extra_usage(&definition), Vec::new());
                cx.out.count(1);
                return;
            }
            cx.out
                .error("commands.generic.unknown", vec![argument.to_string()]);
            return;
        };
        let aliases = catalog.aliases(command);
        let others: Vec<&str> = aliases
            .iter()
            .copied()
            .filter(|a| *a != command.name)
            .collect();
        if others.is_empty() {
            cx.out.success(format!("§e{}:", command.name), Vec::new());
        } else {
            cx.out.success(
                "commands.help.command.aliases",
                vec![format!("§e{}", command.name), others.join(", ")],
            );
        }
        cx.out
            .success(format!("§e%{}", command.description), Vec::new());
        cx.out.success("commands.generic.usage.noparam", Vec::new());
        let mut usages = command_usages(catalog, command, &label);
        usages.sort();
        let usages: Vec<String> = usages.into_iter().map(|u| format!("- {u}")).collect();
        cx.out.success(usages.join("\n"), Vec::new());
        cx.out.count(1);
        return;
    }
    // BDS liste toutes les commandes, quel que soit leur niveau, une fois par alias.
    let mut lines: Vec<String> = catalog
        .commands
        .iter()
        .flat_map(|c| {
            let mut names = catalog.aliases(c);
            if names.is_empty() {
                names.push(c.name.as_str());
            }
            names
                .into_iter()
                .flat_map(move |name| command_usages(catalog, c, name))
        })
        .collect();
    lines.extend(extra_commands(env).iter().map(extra_usage));
    lines.push("/help [page: int]".into());
    lines.push("/help <command: CommandName>".into());
    lines.sort();
    let pages = lines.len().div_ceil(HELP_PAGE_LINES).max(1);
    let page = argument.parse::<i64>().unwrap_or(1).clamp(1, pages as i64) as usize;
    let shown: Vec<String> = lines
        .iter()
        .skip((page - 1) * HELP_PAGE_LINES)
        .take(HELP_PAGE_LINES)
        .cloned()
        .collect();
    cx.out.success(
        "§2%commands.help.header",
        vec![page.to_string(), pages.to_string()],
    );
    cx.out.success(shown.join("\n"), Vec::new());
    cx.out.success("§2%commands.help.footer", Vec::new());
    cx.out.count(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_lines_follow_bds() {
        let catalog = catalog::vanilla();
        let give = catalog.command("give").unwrap();
        assert_eq!(
            command_usages(catalog, give, "give"),
            vec!["/give <player: target> <itemName: Item> [amount: int] [data: int] [components: json]"]
        );
        let tp = catalog.command("tp").unwrap();
        let mut usages = command_usages(catalog, tp, "tp");
        usages.sort();
        assert_eq!(usages[0], "/tp <destination: target>");
        assert!(usages.contains(
            &"/tp <destination: x y z> [checkForBlocks: Boolean] [forceProvidedPositionOnDimensionChange: Boolean]".to_string()
        ));
    }

    #[test]
    fn help_has_forty_pages_for_operators() {
        // BDS 1.26.66.1 : `/help 2` → « page 2 sur 40 » pour un opérateur.
        let catalog = catalog::vanilla();
        let mut count = catalog
            .commands
            .iter()
            .map(|c| catalog.aliases(c).len().max(1) * command_usages(catalog, c, &c.name).len())
            .sum::<usize>();
        count += 2;
        assert_eq!(count.div_ceil(HELP_PAGE_LINES), 40);
    }
}
