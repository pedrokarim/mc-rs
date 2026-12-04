//! Textes anglais des réponses de commandes (`commands.*`, `chat.type.*`), pour la console et RCON.
//! Le client traduit lui-même les clés reçues dans `CommandOutput` ; seul ce qui ne passe pas par un
//! client a besoin d'être rendu ici.
//!
//! Source : `resource_packs/vanilla/texts/en_US.lang` de BDS 1.26.66.1, extrait par
//! `scripts/dev/bds_commands.py --lang`.

use std::collections::HashMap;
use std::sync::OnceLock;

static STRINGS: OnceLock<HashMap<String, String>> = OnceLock::new();

fn strings() -> &'static HashMap<String, String> {
    STRINGS.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/command_strings_en_us.json"))
            .expect("command_strings_en_us.json invalide")
    })
}

/// Texte brut d'une clé, s'il existe.
pub fn lookup(key: &str) -> Option<&'static str> {
    strings().get(key).map(String::as_str)
}

/// Rend un gabarit `printf` à la façon du jeu : `%s`, `%d`, `%.2f`, `%1$s`, `%%`.
fn format_template(template: &str, params: &[String]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut next = 0usize;
    let mut chars = template.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        if let Some(&(_, '%')) = chars.peek() {
            chars.next();
            out.push('%');
            continue;
        }
        // Spécificateur : [n$][.p]conversion
        let rest = &template[i + 1..];
        let spec_len = rest
            .char_indices()
            .find(|(_, c)| c.is_ascii_alphabetic())
            .map(|(j, _)| j + 1);
        let Some(spec_len) = spec_len.filter(|&l| l <= 6) else {
            out.push('%');
            continue;
        };
        let spec = &rest[..spec_len];
        let conversion = spec.chars().last().unwrap_or('s');
        if !matches!(conversion, 's' | 'd' | 'f' | 'i') {
            out.push('%');
            continue;
        }
        let body = &spec[..spec_len - 1];
        let (index, precision) = match body.split_once('$') {
            Some((n, p)) => (n.parse::<usize>().ok().map(|n| n.saturating_sub(1)), p),
            None => (None, body),
        };
        let index = index.unwrap_or_else(|| {
            let i = next;
            next += 1;
            i
        });
        let value = params
            .get(index)
            .map(|p| render_param(p))
            .unwrap_or_default();
        let value = match (conversion, precision.strip_prefix('.')) {
            ('f', Some(p)) => match (value.parse::<f64>(), p.parse::<usize>()) {
                (Ok(v), Ok(p)) => format!("{v:.p$}"),
                _ => value,
            },
            _ => value,
        };
        out.push_str(&value);
        for _ in 0..spec_len {
            chars.next();
        }
    }
    out
}

/// Un paramètre `%clé` est lui-même traduit, comme le fait le client.
fn render_param(param: &str) -> String {
    match param.strip_prefix('%') {
        Some(key) => lookup(key)
            .map(str::to_string)
            .unwrap_or_else(|| param.to_string()),
        None => param.to_string(),
    }
}

/// Texte final d'un message de commande : clé traduite et paramètres insérés ; un texte qui n'est pas
/// une clé est rendu tel quel, ses `%clé` intégrés (`§2%commands.help.header`) remplacés.
pub fn render(message: &str, params: &[String]) -> String {
    if let Some(template) = lookup(message) {
        return format_template(template, params);
    }
    if !message.contains('%') {
        return message.to_string();
    }
    let mut out = String::new();
    let mut rest = message;
    while let Some(pos) = rest.find('%') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        let key_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
            .unwrap_or(after.len());
        let key = &after[..key_len];
        match lookup(key) {
            Some(template) if key_len > 0 => {
                out.push_str(&format_template(template, params));
                rest = &after[key_len..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_bds_templates() {
        assert_eq!(
            render(
                "commands.generic.syntax",
                &["give @s ".into(), "notanitem".into(), "".into()]
            ),
            "Syntax error: Unexpected \"notanitem\": at \"give @s >>notanitem<<\""
        );
        assert_eq!(
            render(
                "commands.time.clock.set",
                &["minecraft:overworld".into(), "1000".into()]
            ),
            lookup("commands.time.clock.set")
                .unwrap()
                .replace("%1$s", "minecraft:overworld")
                .replace("%2$d", "1000")
        );
        assert_eq!(render("not a key", &[]), "not a key");
        assert!(render("§2%commands.help.header", &["1".into(), "40".into()]).starts_with("§2"));
        assert!(
            !render("§2%commands.help.header", &["1".into(), "40".into()]).contains("%commands")
        );
    }

    #[test]
    fn translates_key_params() {
        let text = render(
            "commands.gamemode.success.self",
            &["%createWorldScreen.gameMode.creative".into()],
        );
        assert!(!text.contains("%1$s"));
    }

    #[test]
    fn formats_precision() {
        assert_eq!(format_template("%.2f m", &["1.5".into()]), "1.50 m");
        assert_eq!(
            format_template("%2$s-%1$s 100%%", &["a".into(), "b".into()]),
            "b-a 100%"
        );
    }
}
