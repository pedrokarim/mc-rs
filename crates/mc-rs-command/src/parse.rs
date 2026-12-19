//! Analyse d'une ligne de commande d'après les surcharges du catalogue, comme le fait BDS : chaque
//! surcharge est essayée, la première qui lit toute la ligne l'emporte ; sinon l'erreur de syntaxe
//! rapportée est celle de la surcharge allée le plus loin.
//!
//! Erreur de syntaxe au format de BDS (`commands.generic.syntax`, relevé sur 1.26.66.1) : trois
//! paramètres, les dix caractères qui précèdent le mot fautif, le mot fautif, et les dix caractères
//! qui le suivent. Un argument manquant en fin de ligne donne un mot vide.

use crate::catalog::{ArgKind, CommandCatalog};
use crate::coords::{Coord, CoordKind, CoordTriplet};
use crate::range::IntRange;
use crate::selector::{
    normalize_type, parse_selector, Selector, SelectorError, SelectorParseError,
};

/// Cible : sélecteur ou nom de joueur.
#[derive(Debug, Clone, PartialEq)]
pub enum TargetArg {
    Selector(Box<Selector>),
    Name(String),
}

/// Valeur d'un état de bloc (`["color"="red", "age"=3, "open_bit"=true]`).
#[derive(Debug, Clone, PartialEq)]
pub enum StateValue {
    Bool(bool),
    Int(i32),
    String(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ArgValue {
    Int(i32),
    Float(f32),
    /// `value` : nombre éventuellement relatif (`~`, `~-10`).
    Value {
        value: f32,
        relative: bool,
    },
    /// `None` pour `*`.
    WildcardInt(Option<i32>),
    Operator(String),
    Compare(String),
    Target(TargetArg),
    /// `None` pour `*`.
    WildcardTarget(Option<TargetArg>),
    FilePath(String),
    Range(IntRange),
    String(String),
    BlockPos(CoordTriplet),
    Position(CoordTriplet),
    Message(String),
    RawText(String),
    Json(String),
    BlockStates(Vec<(String, StateValue)>),
    ClockTimeMarker(String),
    Command(String),
    /// Valeur d'énumération telle qu'écrite dans le catalogue.
    Enum(String),
    SoftEnum(String),
    /// Entier suivi d'un suffixe (`10L`, `20t`) ; suffixe en minuscules.
    Postfix(i32, String),
    Chain(Box<ParsedCommand>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedArg {
    pub name: String,
    pub value: ArgValue,
    /// Texte de l'argument tel qu'il a été écrit (BDS répète `keepInventory` tel quel dans
    /// `commands.gamerule.success`, quand l'énumération donne `keepinventory`).
    pub written: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCommand {
    /// Nom de la commande (pas l'alias tapé).
    pub command: String,
    pub overload: usize,
    pub args: Vec<ParsedArg>,
}

impl ParsedCommand {
    pub fn get(&self, name: &str) -> Option<&ArgValue> {
        self.args.iter().find(|a| a.name == name).map(|a| &a.value)
    }

    /// N-ième argument portant ce nom (BDS réutilise des noms, `objective` dans `execute if score`).
    pub fn get_nth(&self, name: &str, nth: usize) -> Option<&ArgValue> {
        self.args
            .iter()
            .filter(|a| a.name == name)
            .nth(nth)
            .map(|a| &a.value)
    }

    /// Texte écrit pour l'argument de ce nom.
    pub fn written(&self, name: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.written.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Premier argument d'énumération (le mot-clé qui distingue les surcharges).
    pub fn first_enum(&self) -> Option<&str> {
        self.args.iter().find_map(|a| match &a.value {
            ArgValue::Enum(v) => Some(v.as_str()),
            _ => None,
        })
    }

    pub fn enum_value(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            ArgValue::Enum(v) | ArgValue::SoftEnum(v) => Some(v.as_str()),
            _ => None,
        }
    }

    /// Valeur d'énumération ou de texte (enum, enum dynamique, chaîne, chemin).
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            ArgValue::Enum(v)
            | ArgValue::SoftEnum(v)
            | ArgValue::String(v)
            | ArgValue::FilePath(v)
            | ArgValue::Message(v)
            | ArgValue::RawText(v)
            | ArgValue::Json(v)
            | ArgValue::Command(v)
            | ArgValue::ClockTimeMarker(v)
            | ArgValue::Operator(v)
            | ArgValue::Compare(v) => Some(v.as_str()),
            _ => None,
        }
    }

    pub fn int(&self, name: &str) -> Option<i32> {
        match self.get(name)? {
            ArgValue::Int(v) => Some(*v),
            ArgValue::WildcardInt(v) => *v,
            ArgValue::Postfix(v, _) => Some(*v),
            _ => None,
        }
    }

    pub fn float(&self, name: &str) -> Option<f32> {
        match self.get(name)? {
            ArgValue::Float(v) => Some(*v),
            ArgValue::Int(v) => Some(*v as f32),
            ArgValue::Value { value, .. } => Some(*value),
            _ => None,
        }
    }

    pub fn target(&self, name: &str) -> Option<&TargetArg> {
        match self.get(name)? {
            ArgValue::Target(t) => Some(t),
            ArgValue::WildcardTarget(Some(t)) => Some(t),
            _ => None,
        }
    }

    pub fn coords(&self, name: &str) -> Option<&CoordTriplet> {
        match self.get(name)? {
            ArgValue::BlockPos(c) | ArgValue::Position(c) => Some(c),
            _ => None,
        }
    }

    pub fn bool_enum(&self, name: &str) -> Option<bool> {
        self.enum_value(name)
            .map(|v| v.eq_ignore_ascii_case("true"))
    }

    pub fn block_states(&self, name: &str) -> Option<&[(String, StateValue)]> {
        match self.get(name)? {
            ArgValue::BlockStates(s) => Some(s),
            _ => None,
        }
    }
}

/// Erreur d'analyse : syntaxe (au format BDS) ou erreur de sens détectée à la lecture (sélecteur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Syntax {
        before: String,
        token: String,
        after: String,
    },
    Semantic(SelectorError),
}

impl ParseError {
    /// Clé et paramètres de traduction.
    pub fn key_params(&self) -> (&str, Vec<String>) {
        match self {
            ParseError::Syntax {
                before,
                token,
                after,
            } => (
                "commands.generic.syntax",
                vec![before.clone(), token.clone(), after.clone()],
            ),
            ParseError::Semantic(e) => (e.key, e.params.clone()),
        }
    }
}

/// Échec de lecture d'un argument : position (octets) et longueur du morceau fautif, ou erreur de
/// sens.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Fail {
    At { pos: usize, len: Option<usize> },
    Semantic(SelectorError),
}

fn at(pos: usize) -> Fail {
    Fail::At { pos, len: None }
}

/// Contrôles de validité confiés à l'appelant (types d'entités connus des sélecteurs).
pub trait ParseValidator {
    fn is_entity_type(&self, _name: &str) -> bool {
        true
    }
    /// Propriété d'entité connue (`has_property`) ; BDS refuse un nom inconnu.
    fn is_entity_property(&self, _name: &str) -> bool {
        true
    }
}

impl ParseValidator for () {}

struct Parser<'a> {
    catalog: &'a CommandCatalog,
    text: &'a str,
    validator: &'a dyn ParseValidator,
}

fn is_space(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
}

impl<'a> Parser<'a> {
    fn skip_ws(&self, mut pos: usize) -> usize {
        let bytes = self.text.as_bytes();
        while pos < bytes.len() && is_space(bytes[pos]) {
            pos += 1;
        }
        pos
    }

    /// Fin du mot commençant en `pos` (jusqu'au prochain blanc).
    fn word_end(&self, pos: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut end = pos;
        while end < bytes.len() && !is_space(bytes[end]) {
            end += 1;
        }
        end
    }

    /// Lit un mot ou une chaîne entre guillemets. Renvoie (valeur, fin).
    fn read_string(&self, pos: usize) -> Result<(String, usize), Fail> {
        let bytes = self.text.as_bytes();
        if pos >= bytes.len() {
            return Err(at(pos));
        }
        if bytes[pos] == b'"' {
            let mut out = String::new();
            let mut escape = false;
            for (i, ch) in self.text[pos + 1..].char_indices() {
                if escape {
                    out.push(ch);
                    escape = false;
                } else if ch == '\\' {
                    escape = true;
                } else if ch == '"' {
                    return Ok((out, pos + 1 + i + 1));
                } else {
                    out.push(ch);
                }
            }
            return Err(at(pos));
        }
        let end = self.word_end(pos);
        Ok((self.text[pos..end].to_string(), end))
    }

    /// Lit un mot délimité par les blancs, avec les crochets, accolades et guillemets équilibrés
    /// (sélecteur avec espaces : `@e[type=pig, r=5]`).
    fn read_balanced(&self, pos: usize) -> Result<usize, Fail> {
        let bytes = self.text.as_bytes();
        let mut depth = 0i32;
        let mut in_quote = false;
        let mut escape = false;
        let mut i = pos;
        while i < bytes.len() {
            let b = bytes[i];
            if in_quote {
                if escape {
                    escape = false;
                } else if b == b'\\' {
                    escape = true;
                } else if b == b'"' {
                    in_quote = false;
                }
            } else {
                match b {
                    b'"' => in_quote = true,
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => depth -= 1,
                    _ if is_space(b) && depth <= 0 => break,
                    _ => {}
                }
            }
            i += 1;
        }
        if depth > 0 || in_quote {
            return Err(at(bytes.len()));
        }
        Ok(i)
    }

    fn read_number_text(&self, pos: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut end = pos;
        while end < bytes.len()
            && (bytes[end].is_ascii_digit() || matches!(bytes[end], b'-' | b'+' | b'.'))
        {
            end += 1;
        }
        end
    }

    fn read_int(&self, pos: usize) -> Result<(i32, usize), Fail> {
        let end = self.word_end(pos);
        let word = &self.text[pos..end];
        // An empty word fails to parse and is no integer literal: syntax error at `pos`.
        let fail = |_| crate::number::int_error(word).map_or(at(pos), Fail::Semantic);
        word.parse::<i32>().map(|v| (v, end)).map_err(fail)
    }

    fn read_float(&self, pos: usize) -> Result<(f32, usize), Fail> {
        let end = self.word_end(pos);
        let word = &self.text[pos..end];
        if word.is_empty()
            || !word
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.'))
        {
            return Err(at(pos));
        }
        match word.parse::<f32>() {
            Ok(v) if v.is_finite() => Ok((v, end)),
            _ => Err(at(pos)),
        }
    }

    /// Lit une coordonnée (`~`, `~1`, `^`, `-3.5`) ; les coordonnées collées (`~1~2~3`) sont
    /// séparées comme le fait le jeu.
    fn read_coord(&self, pos: usize) -> Result<(Coord, usize), Fail> {
        let bytes = self.text.as_bytes();
        if pos >= bytes.len() {
            return Err(at(pos));
        }
        let start = if matches!(bytes[pos], b'~' | b'^') {
            pos + 1
        } else {
            pos
        };
        let end = self.read_number_text(start);
        // Un nombre ne doit pas déborder sur un autre caractère que blanc, `~` ou `^`.
        if end < bytes.len() && !is_space(bytes[end]) && !matches!(bytes[end], b'~' | b'^') {
            return Err(Fail::At {
                pos,
                len: Some(self.word_end(pos) - pos),
            });
        }
        let coord = Coord::parse(&self.text[pos..end]).ok_or(Fail::At {
            pos,
            len: Some(self.word_end(pos) - pos),
        })?;
        Ok((coord, end))
    }

    fn read_triplet(&self, pos: usize, block: bool) -> Result<(CoordTriplet, usize), Fail> {
        let (x, p) = self.read_coord(pos)?;
        let p = self.skip_ws(p);
        let start_y = p;
        let (y, p) = self.read_coord(p)?;
        let p = self.skip_ws(p);
        let start_z = p;
        let (z, end) = self.read_coord(p)?;
        let local = [x, y, z]
            .iter()
            .filter(|c| c.kind == CoordKind::Local)
            .count();
        if local != 0 && local != 3 {
            let bad = if (x.kind == CoordKind::Local) != (y.kind == CoordKind::Local) {
                start_y
            } else {
                start_z
            };
            return Err(at(bad));
        }
        if block {
            // Une position de bloc absolue ou relative accepte les décimales (arrondi vers le bas) ;
            // rien à refuser ici.
        }
        Ok((CoordTriplet { x, y, z }, end))
    }

    fn read_target(&self, pos: usize) -> Result<(TargetArg, usize), Fail> {
        let bytes = self.text.as_bytes();
        if pos >= bytes.len() {
            return Err(at(pos));
        }
        if bytes[pos] == b'@' {
            let end = self.read_balanced(pos)?;
            let token = &self.text[pos..end];
            return match parse_selector(token) {
                Ok(Some(selector)) => {
                    for (offset, len, name) in selector.type_spans() {
                        if !self.validator.is_entity_type(&normalize_type(&name)) {
                            return Err(Fail::At {
                                pos: pos + offset,
                                len: Some(len),
                            });
                        }
                    }
                    for property in &selector.properties {
                        if !self.validator.is_entity_property(&property.name) {
                            return Err(Fail::At {
                                pos: pos + property.span.0,
                                len: Some(property.span.1),
                            });
                        }
                    }
                    Ok((TargetArg::Selector(Box::new(selector)), end))
                }
                Ok(None) => Err(at(pos)),
                Err(SelectorParseError::Syntax { offset, len }) => Err(Fail::At {
                    pos: pos + offset,
                    len: Some(len),
                }),
                Err(SelectorParseError::Semantic(e)) => Err(Fail::Semantic(e)),
            };
        }
        let (name, end) = self.read_string(pos)?;
        if name.is_empty() {
            return Err(at(pos));
        }
        Ok((TargetArg::Name(name), end))
    }

    fn read_json(&self, pos: usize) -> Result<(String, usize), Fail> {
        let bytes = self.text.as_bytes();
        if pos >= bytes.len() || !matches!(bytes[pos], b'{' | b'[') {
            return Err(at(pos));
        }
        let mut depth = 0i32;
        let mut in_quote = false;
        let mut escape = false;
        for (i, &b) in bytes.iter().enumerate().skip(pos) {
            if in_quote {
                if escape {
                    escape = false;
                } else if b == b'\\' {
                    escape = true;
                } else if b == b'"' {
                    in_quote = false;
                }
                continue;
            }
            match b {
                b'"' => in_quote = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        let text = &self.text[pos..=i];
                        if !json_is_valid(text) {
                            return Err(self.json_fail(pos));
                        }
                        return Ok((text.to_string(), i + 1));
                    }
                }
                _ => {}
            }
        }
        Err(self.json_fail(pos))
    }

    /// Position signalée pour un JSON invalide : le deuxième mot, comme BDS
    /// (`/tellraw @s {bad json` → `json`).
    fn json_fail(&self, pos: usize) -> Fail {
        let first_end = self.word_end(pos);
        let next = self.skip_ws(first_end);
        if next < self.text.len() {
            at(next)
        } else {
            at(pos)
        }
    }

    fn read_block_states(&self, pos: usize) -> Result<(Vec<(String, StateValue)>, usize), Fail> {
        let bytes = self.text.as_bytes();
        if pos >= bytes.len() || bytes[pos] != b'[' {
            return Err(at(pos));
        }
        let mut depth = 0;
        let mut in_quote = false;
        let mut close = None;
        for (i, &b) in bytes.iter().enumerate().skip(pos) {
            if in_quote {
                if b == b'"' {
                    in_quote = false;
                }
                continue;
            }
            match b {
                b'"' => in_quote = true,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close.ok_or(at(pos))?;
        let body = &self.text[pos + 1..close];
        let mut states = Vec::new();
        let mut offset = pos + 1;
        for part in body.split(',') {
            let part_start = offset;
            offset += part.len() + 1;
            if part.trim().is_empty() {
                if body.trim().is_empty() {
                    continue;
                }
                return Err(at(part_start));
            }
            // Séparateur hors des guillemets : une clé peut porter un espace de noms
            // (`"minecraft:cardinal_direction"="north"`).
            let mut quoted = false;
            let sep = part
                .char_indices()
                .find(|&(_, c)| {
                    if c == '"' {
                        quoted = !quoted;
                    }
                    !quoted && (c == '=' || c == ':')
                })
                .map(|(i, _)| i)
                .ok_or(at(part_start))?;
            let key = part[..sep].trim();
            let value = part[sep + 1..].trim();
            let key = key
                .strip_prefix('"')
                .and_then(|k| k.strip_suffix('"'))
                .ok_or(at(part_start))?;
            let value = if let Some(s) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                StateValue::String(s.to_string())
            } else if value == "true" {
                StateValue::Bool(true)
            } else if value == "false" {
                StateValue::Bool(false)
            } else if let Ok(v) = value.parse::<i32>() {
                StateValue::Int(v)
            } else {
                return Err(at(part_start + sep + 1));
            };
            states.push((key.to_string(), value));
        }
        Ok((states, close + 1))
    }

    fn read_arg(
        &self,
        kind: ArgKind,
        pos: usize,
        command: usize,
    ) -> Result<(ArgValue, usize), Fail> {
        let len = self.text.len();
        match kind {
            ArgKind::Int => self.read_int(pos).map(|(v, e)| (ArgValue::Int(v), e)),
            ArgKind::Float => self.read_float(pos).map(|(v, e)| (ArgValue::Float(v), e)),
            ArgKind::Value => {
                let end = self.word_end(pos);
                let word = &self.text[pos..end];
                let (relative, body) = match word.strip_prefix('~') {
                    Some(rest) => (true, rest),
                    None => (false, word),
                };
                if word.is_empty() {
                    return Err(at(pos));
                }
                let value = if body.is_empty() && relative {
                    0.0
                } else {
                    body.parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or(at(pos))?
                };
                Ok((ArgValue::Value { value, relative }, end))
            }
            ArgKind::WildcardInt => {
                if self.text[pos..].starts_with('*') && self.word_end(pos) == pos + 1 {
                    return Ok((ArgValue::WildcardInt(None), pos + 1));
                }
                self.read_int(pos)
                    .map(|(v, e)| (ArgValue::WildcardInt(Some(v)), e))
            }
            ArgKind::Operator => {
                let end = self.word_end(pos);
                let word = &self.text[pos..end];
                if matches!(
                    word,
                    "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "<" | ">" | "><"
                ) {
                    Ok((ArgValue::Operator(word.to_string()), end))
                } else {
                    Err(at(pos))
                }
            }
            ArgKind::CompareOperator => {
                let end = self.word_end(pos);
                let word = &self.text[pos..end];
                if matches!(word, "<" | "<=" | "=" | ">=" | ">") {
                    Ok((ArgValue::Compare(word.to_string()), end))
                } else {
                    Err(at(pos))
                }
            }
            ArgKind::Target => self.read_target(pos).map(|(t, e)| (ArgValue::Target(t), e)),
            ArgKind::WildcardTarget => {
                if self.text[pos..].starts_with('*') && self.word_end(pos) == pos + 1 {
                    return Ok((ArgValue::WildcardTarget(None), pos + 1));
                }
                self.read_target(pos)
                    .map(|(t, e)| (ArgValue::WildcardTarget(Some(t)), e))
            }
            ArgKind::FilePath => {
                let (v, e) = self.read_string(pos)?;
                if v.is_empty() {
                    return Err(at(pos));
                }
                Ok((ArgValue::FilePath(v), e))
            }
            ArgKind::FullIntegerRange => {
                let end = self.word_end(pos);
                IntRange::parse(&self.text[pos..end])
                    .map(|r| (ArgValue::Range(r), end))
                    .ok_or(at(pos))
            }
            ArgKind::String => {
                let (v, e) = self.read_string(pos)?;
                Ok((ArgValue::String(v), e))
            }
            ArgKind::BlockPosition => self
                .read_triplet(pos, true)
                .map(|(t, e)| (ArgValue::BlockPos(t), e)),
            ArgKind::Position => self
                .read_triplet(pos, false)
                .map(|(t, e)| (ArgValue::Position(t), e)),
            ArgKind::Message => Ok((
                ArgValue::Message(self.text[pos..].trim_end().to_string()),
                len,
            )),
            ArgKind::RawText => Ok((
                ArgValue::RawText(self.text[pos..].trim_end().to_string()),
                len,
            )),
            ArgKind::Command => {
                if pos >= len {
                    return Err(at(pos));
                }
                Ok((
                    ArgValue::Command(self.text[pos..].trim_end().to_string()),
                    len,
                ))
            }
            ArgKind::Json => self.read_json(pos).map(|(j, e)| (ArgValue::Json(j), e)),
            ArgKind::BlockStates => self
                .read_block_states(pos)
                .map(|(s, e)| (ArgValue::BlockStates(s), e)),
            ArgKind::ClockTimeMarker => {
                let (v, e) = self.read_string(pos)?;
                if v.is_empty() {
                    return Err(at(pos));
                }
                Ok((ArgValue::ClockTimeMarker(v), e))
            }
            ArgKind::Enum(index) => {
                let end = self.word_end(pos);
                let word = &self.text[pos..end];
                self.catalog
                    .match_enum(index, word)
                    .map(|v| (ArgValue::Enum(v.to_string()), end))
                    .ok_or(at(pos))
            }
            ArgKind::SoftEnum(_) => {
                let (v, e) = self.read_string(pos)?;
                if v.is_empty() {
                    return Err(at(pos));
                }
                Ok((ArgValue::SoftEnum(v), e))
            }
            ArgKind::Postfix(index) => {
                let suffix = self.catalog.suffix(index).to_ascii_lowercase();
                let end = self.word_end(pos);
                let word = &self.text[pos..end];
                let lower = word.to_ascii_lowercase();
                let number = lower.strip_suffix(suffix.as_str()).ok_or(at(pos))?;
                let value = number.parse::<i32>().map_err(|_| at(pos))?;
                Ok((ArgValue::Postfix(value, suffix), end))
            }
            ArgKind::Chained(_) => {
                let parsed = self.parse_overloads(command, pos, true)?;
                Ok((ArgValue::Chain(Box::new(parsed)), len))
            }
            ArgKind::Unknown(_) => Err(at(pos)),
        }
    }

    /// Essaie une surcharge. Ok : arguments lus ; Err : point d'échec.
    fn try_overload(
        &self,
        command: usize,
        overload: usize,
        start: usize,
    ) -> Result<ParsedCommand, Fail> {
        let def = &self.catalog.commands[command];
        let params = &def.overloads[overload].parameters;
        let mut pos = start;
        let mut args = Vec::new();
        for param in params {
            let p = self.skip_ws(pos);
            if p >= self.text.len() {
                if param.optional {
                    break;
                }
                // Un message vide est lu comme tel : BDS répond `commands.generic.invalidMessage` à
                // `/say` seul et accepte `/kick <cible>` sans raison.
                if ArgKind::from_type_info(param.type_info) == ArgKind::Message {
                    args.push(ParsedArg {
                        name: param.name.clone(),
                        value: ArgValue::Message(String::new()),
                        written: String::new(),
                    });
                    pos = p;
                    continue;
                }
                return Err(at(p));
            }
            // Un séparateur est obligatoire entre deux arguments.
            if p == pos && pos != start {
                return Err(at(p));
            }
            let kind = ArgKind::from_type_info(param.type_info);
            let (value, end) = self.read_arg(kind, p, command)?;
            args.push(ParsedArg {
                name: param.name.clone(),
                value,
                written: self.text[p..end].trim_end().to_string(),
            });
            pos = end;
        }
        let rest = self.skip_ws(pos);
        if rest < self.text.len() {
            return Err(at(rest));
        }
        Ok(ParsedCommand {
            command: def.name.clone(),
            overload,
            args,
        })
    }

    fn parse_overloads(
        &self,
        command: usize,
        start: usize,
        chaining_only: bool,
    ) -> Result<ParsedCommand, Fail> {
        let def = &self.catalog.commands[command];
        let mut best: Option<Fail> = None;
        for (index, overload) in def.overloads.iter().enumerate() {
            if chaining_only && !overload.chaining {
                continue;
            }
            match self.try_overload(command, index, start) {
                Ok(parsed) => return Ok(parsed),
                Err(Fail::Semantic(e)) => return Err(Fail::Semantic(e)),
                Err(fail) => {
                    let further = match (&best, &fail) {
                        (None, _) => true,
                        (Some(Fail::At { pos: a, .. }), Fail::At { pos: b, .. }) => b > a,
                        _ => false,
                    };
                    if further {
                        best = Some(fail);
                    }
                }
            }
        }
        Err(best.unwrap_or(at(start)))
    }

    fn syntax_error(&self, pos: usize, len: Option<usize>) -> ParseError {
        let pos = pos.min(self.text.len());
        let end = match len {
            Some(l) => (pos + l).min(self.text.len()),
            None => self.word_end(pos),
        };
        // Avant : les dix caractères qui précèdent ; en fin de ligne, sans les blancs finaux.
        let head = if pos >= self.text.len() {
            self.text.trim_end()
        } else {
            &self.text[..pos]
        };
        let before: String = {
            let chars: Vec<char> = head.chars().collect();
            chars[chars.len().saturating_sub(10)..].iter().collect()
        };
        let after: String = self.text[end..].chars().take(10).collect();
        ParseError::Syntax {
            before,
            token: self.text[pos..end].to_string(),
            after,
        }
    }
}

/// JSON minimal (objets, tableaux, chaînes, nombres, littéraux) pour valider `json`.
pub fn json_is_valid(text: &str) -> bool {
    fn ws(b: &[u8], mut i: usize) -> usize {
        while i < b.len() && is_space(b[i]) {
            i += 1;
        }
        i
    }
    fn value(b: &[u8], i: usize, depth: usize) -> Option<usize> {
        if depth > 64 {
            return None;
        }
        let i = ws(b, i);
        match *b.get(i)? {
            b'{' => {
                let mut i = ws(b, i + 1);
                if b.get(i) == Some(&b'}') {
                    return Some(i + 1);
                }
                loop {
                    if b.get(i) != Some(&b'"') {
                        return None;
                    }
                    i = string(b, i)?;
                    i = ws(b, i);
                    if b.get(i) != Some(&b':') {
                        return None;
                    }
                    i = value(b, i + 1, depth + 1)?;
                    i = ws(b, i);
                    match b.get(i) {
                        Some(b',') => i = ws(b, i + 1),
                        Some(b'}') => return Some(i + 1),
                        _ => return None,
                    }
                }
            }
            b'[' => {
                let mut i = ws(b, i + 1);
                if b.get(i) == Some(&b']') {
                    return Some(i + 1);
                }
                loop {
                    i = value(b, i, depth + 1)?;
                    i = ws(b, i);
                    match b.get(i) {
                        Some(b',') => i += 1,
                        Some(b']') => return Some(i + 1),
                        _ => return None,
                    }
                }
            }
            b'"' => string(b, i),
            b't' if b[i..].starts_with(b"true") => Some(i + 4),
            b'f' if b[i..].starts_with(b"false") => Some(i + 5),
            b'n' if b[i..].starts_with(b"null") => Some(i + 4),
            c if c == b'-' || c.is_ascii_digit() => {
                let mut j = i + 1;
                while j < b.len()
                    && (b[j].is_ascii_digit() || matches!(b[j], b'.' | b'e' | b'E' | b'+' | b'-'))
                {
                    j += 1;
                }
                Some(j)
            }
            _ => None,
        }
    }
    fn string(b: &[u8], i: usize) -> Option<usize> {
        let mut j = i + 1;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 2,
                b'"' => return Some(j + 1),
                _ => j += 1,
            }
        }
        None
    }
    let b = text.as_bytes();
    match value(b, 0, 0) {
        Some(end) => ws(b, end) == b.len(),
        None => false,
    }
}

/// Analyse une ligne (sans `/` de tête) d'après le catalogue.
pub fn parse_command(
    catalog: &CommandCatalog,
    line: &str,
    validator: &dyn ParseValidator,
) -> Result<ParsedCommand, ParseError> {
    let parser = Parser {
        catalog,
        text: line,
        validator,
    };
    let start = parser.skip_ws(0);
    let name_end = parser.word_end(start);
    let label = &line[start..name_end];
    let Some(command) = catalog.command_index(label) else {
        return Err(parser.syntax_error(start, None));
    };
    match parser.parse_overloads(command, name_end, false) {
        Ok(parsed) => Ok(parsed),
        Err(Fail::Semantic(e)) => Err(ParseError::Semantic(e)),
        Err(Fail::At { pos, len }) => Err(parser.syntax_error(pos, len)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> CommandCatalog {
        let json = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../mc-rs-server/data/bds_available_commands.json"
        ))
        .unwrap();
        let mut c: CommandCatalog = serde_json::from_str(&json).unwrap();
        c.reindex();
        c
    }

    struct Types;
    impl ParseValidator for Types {
        fn is_entity_type(&self, name: &str) -> bool {
            matches!(
                name,
                "minecraft:pig" | "minecraft:zombie" | "minecraft:player"
            )
        }
    }

    fn syntax(line: &str) -> Vec<String> {
        match parse_command(&catalog(), line, &Types) {
            Err(e) => e.key_params().1,
            Ok(p) => panic!("analyse réussie : {p:?}"),
        }
    }

    // Les attendus ci-dessous sont les réponses relevées sur BDS 1.26.66.1.
    #[test]
    fn syntax_errors_match_bds() {
        assert_eq!(syntax("notacommand"), ["", "notacommand", ""]);
        assert_eq!(syntax("tp"), ["tp", "", ""]);
        assert_eq!(syntax("give @s"), ["give @s", "", ""]);
        assert_eq!(syntax("give @s notanitem"), ["give @s ", "notanitem", ""]);
        assert_eq!(syntax("give @s diamond abc"), ["s diamond ", "abc", ""]);
        assert_eq!(syntax("give @s diamond 1.5"), ["s diamond ", "1.5", ""]);
        assert_eq!(syntax("time set"), ["time set", "", ""]);
        assert_eq!(syntax("gamemode banana"), ["gamemode ", "banana", ""]);
        assert_eq!(syntax("xp abc"), ["xp ", "abc", ""]);
        assert_eq!(syntax("effect @s"), ["effect @s", "", ""]);
        assert_eq!(syntax("kill @e[foo=1]"), ["kill @e[", "foo", "=1]"]);
        assert_eq!(
            syntax("kill @e[type=notamob]"),
            ["l @e[type=", "notamob", "]"]
        );
        assert_eq!(syntax("kill @s["), ["kill @s[", "", ""]);
        assert_eq!(syntax("tp @s ~ ~ ~ extra"), [" @s ~ ~ ~ ", "extra", ""]);
        assert_eq!(syntax("tellraw @s {bad json"), ["w @s {bad ", "json", ""]);
    }

    #[test]
    fn semantic_selector_errors() {
        let c = catalog();
        let err = parse_command(&c, "kill @e[x=1,x=2]", &Types).unwrap_err();
        assert_eq!(
            err.key_params(),
            (
                "commands.generic.duplicateSelectorArgument",
                vec!["x".to_string()]
            )
        );
        let err = parse_command(&c, "kill @e[r=-1]", &Types).unwrap_err();
        assert_eq!(err.key_params().0, "commands.generic.radiusNegative");
    }

    #[test]
    fn parses_typed_arguments() {
        let c = catalog();
        let p = parse_command(&c, "tp @s ~1~2~3", &Types).unwrap();
        assert_eq!(p.command, "teleport");
        let pos = p.coords("destination").unwrap();
        assert_eq!(pos.y.value, 2.0);
        let p = parse_command(&c, "give @e[type=pig, r=5] minecraft:diamond 3", &Types).unwrap();
        assert_eq!(p.int("amount"), Some(3));
        assert_eq!(p.enum_value("itemName"), Some("minecraft:diamond"));
        let p = parse_command(
            &c,
            "setblock ~ ~ ~ stone [\"stone_type\"=\"granite\"] replace",
            &Types,
        )
        .unwrap();
        assert_eq!(
            p.block_states("blockStates").unwrap(),
            &[(
                "stone_type".to_string(),
                StateValue::String("granite".into())
            )]
        );
        let p = parse_command(&c, "xp 10L @s", &Types).unwrap();
        assert_eq!(p.get("amount"), Some(&ArgValue::Postfix(10, "l".into())));
        let p = parse_command(&c, "scoreboard players set * obj 5", &Types).unwrap();
        assert_eq!(p.get("player"), Some(&ArgValue::WildcardTarget(None)));
        let p = parse_command(&c, "tellraw @a {\"rawtext\":[{\"text\":\"a b\"}]}", &Types).unwrap();
        assert!(matches!(p.get("raw json message"), Some(ArgValue::Json(_))));
    }

    #[test]
    fn parses_execute_chain() {
        let c = catalog();
        let p = parse_command(
            &c,
            "execute as @a at @s positioned ~ ~1 ~ if block ~ ~-1 ~ stone run say hi",
            &Types,
        )
        .unwrap();
        assert_eq!(p.enum_value("subcommand"), Some("as"));
        let ArgValue::Chain(next) = p.get("chainedCommand").unwrap() else {
            panic!()
        };
        assert_eq!(next.enum_value("subcommand"), Some("at"));
        let mut depth = 0;
        let mut cur = next.as_ref();
        while let Some(ArgValue::Chain(n)) = cur.get("chainedCommand") {
            cur = n;
            depth += 1;
        }
        assert_eq!(depth, 3);
        assert_eq!(cur.text("command"), Some("say hi"));
        // `if` sans suite est accepté (le test seul).
        assert!(parse_command(&c, "execute if entity @s", &Types).is_ok());
        assert!(parse_command(&c, "execute as @s", &Types).is_err());
    }

    #[test]
    fn json_validation() {
        assert!(json_is_valid("{\"rawtext\":[{\"text\":\"x\"}]}"));
        assert!(json_is_valid("[1, 2.5, true, null]"));
        assert!(!json_is_valid("{bad json}"));
        assert!(!json_is_valid("{\"a\":}"));
    }
}
