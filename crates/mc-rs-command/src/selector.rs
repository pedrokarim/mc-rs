//! Sélecteurs de cibles Bedrock : `@a @p @r @s @e @n @initiator` et leurs arguments `type`, `name`,
//! `tag`, `family`, `r`/`rm`, `x y z dx dy dz`, `c`, `m`, `l`/`lm`, `rx rxm ry rym`, `scores`,
//! `hasitem`, `haspermission`, `has_property`, avec négation `!`.
//!
//! Sémantique (documentation Microsoft « Target selectors », vérifiée sur BDS 1.26.66.1) :
//! - `@p` et `@n` : le plus proche (joueur, entité), `c` vaut 1 par défaut ;
//! - `@r` : joueur au hasard (ou entité si `type` est donné), `c` vaut 1 par défaut ;
//! - `c` négatif : les plus éloignés d'abord ;
//! - un argument de position (`x y z r rm dx dy dz`) limite la recherche à la dimension d'exécution ;
//! - `dx dy dz` : la boîte d'entité doit toucher le volume `[origine, origine + d + 1]`.

use std::fmt;

use crate::coords::Coord;
use crate::range::IntRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorKind {
    /// `@s`
    Sender,
    /// `@p`
    NearestPlayer,
    /// `@r`
    RandomPlayer,
    /// `@a`
    AllPlayers,
    /// `@e`
    AllEntities,
    /// `@n`
    NearestEntity,
    /// `@initiator`
    Initiator,
}

impl SelectorKind {
    pub fn from_token(token: &str) -> Option<Self> {
        Some(match token {
            "@s" => Self::Sender,
            "@p" => Self::NearestPlayer,
            "@r" => Self::RandomPlayer,
            "@a" => Self::AllPlayers,
            "@e" => Self::AllEntities,
            "@n" => Self::NearestEntity,
            "@initiator" => Self::Initiator,
            _ => return None,
        })
    }

    /// Le sélecteur ne vise que des joueurs (sans `type`).
    pub fn players_only(self) -> bool {
        matches!(
            self,
            Self::NearestPlayer | Self::RandomPlayer | Self::AllPlayers | Self::Initiator
        )
    }
}

/// Valeur d'argument éventuellement niée (`type=!pig`).
#[derive(Debug, Clone, PartialEq)]
pub struct Negatable<T> {
    pub value: T,
    pub negated: bool,
}

/// Critère `hasitem={item=…, data=…, quantity=…, location=…, slot=…}`.
#[derive(Debug, Clone, PartialEq)]
pub struct HasItemFilter {
    pub item: String,
    pub data: Option<i32>,
    pub quantity: Option<IntRange>,
    pub location: Option<String>,
    pub slot: Option<IntRange>,
}

/// Critère `has_property={property=…}` ou `{nom=valeur}` / `{!nom=valeur}`.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyFilter {
    pub name: String,
    pub value: Option<String>,
    pub negated: bool,
    /// Place du nom dans le texte du sélecteur (décalage, longueur), pour désigner un nom inconnu.
    pub span: (usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    pub kind: SelectorKind,
    pub x: Option<Coord>,
    pub y: Option<Coord>,
    pub z: Option<Coord>,
    pub r: Option<f64>,
    pub rm: Option<f64>,
    pub dx: Option<f64>,
    pub dy: Option<f64>,
    pub dz: Option<f64>,
    pub rx: Option<f32>,
    pub rxm: Option<f32>,
    pub ry: Option<f32>,
    pub rym: Option<f32>,
    pub l: Option<i32>,
    pub lm: Option<i32>,
    pub count: Option<i32>,
    pub names: Vec<Negatable<String>>,
    pub types: Vec<Negatable<String>>,
    pub families: Vec<Negatable<String>>,
    pub tags: Vec<Negatable<String>>,
    pub gamemodes: Vec<Negatable<i32>>,
    pub scores: Vec<(String, IntRange)>,
    pub has_items: Vec<HasItemFilter>,
    pub permissions: Vec<(String, bool)>,
    pub properties: Vec<PropertyFilter>,
    /// Pour chaque `type=` : (décalage, longueur, nom) dans le texte du sélecteur, pour que
    /// l'analyseur puisse signaler un type inconnu à sa place.
    pub type_offsets: Vec<(usize, usize, String)>,
}

impl Selector {
    pub fn new(kind: SelectorKind) -> Self {
        Self {
            kind,
            x: None,
            y: None,
            z: None,
            r: None,
            rm: None,
            dx: None,
            dy: None,
            dz: None,
            rx: None,
            rxm: None,
            ry: None,
            rym: None,
            l: None,
            lm: None,
            count: None,
            names: Vec::new(),
            types: Vec::new(),
            families: Vec::new(),
            tags: Vec::new(),
            gamemodes: Vec::new(),
            scores: Vec::new(),
            has_items: Vec::new(),
            permissions: Vec::new(),
            properties: Vec::new(),
            type_offsets: Vec::new(),
        }
    }

    /// Le sélecteur ne peut viser que des joueurs.
    pub fn players_only(&self) -> bool {
        let typed_player = self
            .types
            .iter()
            .any(|t| !t.negated && normalize_type(&t.value) == "minecraft:player");
        match self.kind {
            SelectorKind::RandomPlayer => self.types.iter().all(|t| t.negated) || typed_player,
            SelectorKind::NearestPlayer | SelectorKind::AllPlayers | SelectorKind::Initiator => {
                true
            }
            _ => typed_player,
        }
    }

    /// Le sélecteur peut viser plusieurs cibles.
    pub fn may_select_multiple(&self) -> bool {
        match self.kind {
            SelectorKind::Sender | SelectorKind::Initiator => false,
            SelectorKind::NearestPlayer
            | SelectorKind::NearestEntity
            | SelectorKind::RandomPlayer => self.count.is_some_and(|c| c.abs() > 1),
            SelectorKind::AllPlayers | SelectorKind::AllEntities => {
                self.count.is_none_or(|c| c.abs() > 1)
            }
        }
    }

    fn has_position_filter(&self) -> bool {
        self.x.is_some()
            || self.y.is_some()
            || self.z.is_some()
            || self.r.is_some()
            || self.rm.is_some()
            || self.dx.is_some()
            || self.dy.is_some()
            || self.dz.is_some()
    }
}

/// Une entité candidate, telle que le serveur la décrit au sélecteur.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectorEntity {
    /// Identifiant d'exécution.
    pub id: u64,
    pub unique_id: i64,
    /// Nom affiché (joueur) ou nom donné (`nameTag`).
    pub name: Option<String>,
    /// Identifiant complet (`minecraft:pig`, `minecraft:player`).
    pub entity_type: String,
    pub families: Vec<String>,
    /// Position des pieds.
    pub position: [f32; 3],
    /// `[lacet, tangage]` en degrés.
    pub rotation: [f32; 2],
    pub dimension: i32,
    /// `[largeur, hauteur]` de la boîte de collision.
    pub size: [f32; 2],
    /// Mode de jeu (joueurs).
    pub gamemode: Option<i32>,
    /// Niveau d'expérience (joueurs).
    pub level: Option<i32>,
    pub tags: Vec<String>,
    pub is_player: bool,
    /// Nom affiché dans les réponses quand l'entité n'a pas de nom (`Cow`).
    pub display: Option<String>,
}

impl SelectorEntity {
    /// Entité minimale (les champs facultatifs sont vides).
    pub fn new(id: u64, entity_type: &str, position: [f32; 3]) -> Self {
        Self {
            id,
            unique_id: id as i64,
            name: None,
            entity_type: normalize_type(entity_type),
            families: Vec::new(),
            position,
            rotation: [0.0, 0.0],
            dimension: 0,
            size: [0.6, 1.8],
            gamemode: None,
            level: None,
            tags: Vec::new(),
            is_player: normalize_type(entity_type) == "minecraft:player",
            display: None,
        }
    }
}

/// Lieu, rotation et entité d'exécution (pour `@s`, `~`, `^` et les distances).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectorOrigin {
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub dimension: i32,
    pub executor: Option<u64>,
    pub initiator: Option<u64>,
}

/// Ce que le sélecteur demande au monde en plus de la liste des entités.
pub trait SelectorWorld {
    fn selector_candidates(&self) -> Vec<SelectorEntity>;
    /// Score d'une entité dans un objectif ; `None` sans score.
    fn selector_score(&self, _entity: &SelectorEntity, _objective: &str) -> Option<i32> {
        None
    }
    /// Nombre d'items correspondant au filtre (`quantity` ignoré) dans l'inventaire de l'entité.
    fn selector_item_count(&self, _entity: &SelectorEntity, _filter: &HasItemFilter) -> u32 {
        0
    }
    /// État d'une permission d'entrée (`camera`, `movement`…) : `Some(true)` si activée.
    fn selector_input_permission(
        &self,
        _entity: &SelectorEntity,
        _permission: &str,
    ) -> Option<bool> {
        Some(true)
    }
    /// Valeur d'une propriété d'entité, `None` si l'entité ne l'a pas.
    fn selector_property(&self, _entity: &SelectorEntity, _name: &str) -> Option<String> {
        None
    }
}

/// Erreur de lecture ou de résolution d'un sélecteur, sous forme de clé de traduction Bedrock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorError {
    pub key: &'static str,
    pub params: Vec<String>,
}

impl SelectorError {
    pub fn new(key: &'static str, params: Vec<String>) -> Self {
        Self { key, params }
    }

    pub fn no_target() -> Self {
        Self::new("commands.generic.noTargetMatch", Vec::new())
    }

    pub fn is_no_target(&self) -> bool {
        self.key == "commands.generic.noTargetMatch"
    }
}

impl fmt::Display for SelectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.key)?;
        if !self.params.is_empty() {
            write!(f, " {:?}", self.params)?;
        }
        Ok(())
    }
}

/// Erreur de syntaxe à l'intérieur d'un sélecteur : décalage (en octets, dans le texte du sélecteur)
/// du morceau fautif et sa longueur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectorParseError {
    Syntax { offset: usize, len: usize },
    Semantic(SelectorError),
}

/// Identifiant d'entité complet : `pig` → `minecraft:pig`. Les noms de commande `villager` et
/// `zombie_villager` désignent chez BDS les entités `_v2` : `@e[type=villager]` vise les villageois invoqués
/// par `/summon villager` (BDS 1.26.70.3, suite de parité `villages`).
pub fn normalize_type(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let full = if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    };
    match full.as_str() {
        "minecraft:villager" => "minecraft:villager_v2".to_string(),
        "minecraft:zombie_villager" => "minecraft:zombie_villager_v2".to_string(),
        _ => full,
    }
}

/// Mode de jeu d'un argument `m` (numérotation interne : 0 survie, 1 créatif, 2 aventure,
/// 3 spectateur).
pub fn parse_gamemode_filter(value: &str) -> Option<i32> {
    match value.to_ascii_lowercase().as_str() {
        "0" | "s" | "survival" => Some(0),
        "1" | "c" | "creative" => Some(1),
        "2" | "a" | "adventure" => Some(2),
        "6" | "spectator" => Some(3),
        _ => None,
    }
}

/// Découpe `a=1,b={c=2,d=3},e="x,y"` aux virgules de premier niveau. Renvoie (début, texte).
fn split_top_level(body: &str, base: usize) -> Result<Vec<(usize, &str)>, SelectorParseError> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_quote = false;
    let mut escape = false;
    let mut start = 0;
    for (i, ch) in body.char_indices() {
        if in_quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_quote = false;
            }
            continue;
        }
        match ch {
            '"' => in_quote = true,
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return Err(SelectorParseError::Syntax {
                        offset: base + i,
                        len: 1,
                    });
                }
            }
            ',' if depth == 0 => {
                parts.push((base + start, &body[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    if in_quote || depth != 0 {
        return Err(SelectorParseError::Syntax {
            offset: base + start,
            len: body.len() - start,
        });
    }
    parts.push((base + start, &body[start..]));
    Ok(parts)
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        let mut out = String::new();
        let mut escape = false;
        for ch in v[1..v.len() - 1].chars() {
            if escape {
                out.push(ch);
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        v.to_string()
    }
}

fn negatable(value: &str) -> Negatable<String> {
    let v = value.trim();
    match v.strip_prefix('!') {
        Some(rest) => Negatable {
            value: unquote(rest),
            negated: true,
        },
        None => Negatable {
            value: unquote(v),
            negated: false,
        },
    }
}

/// Lit un sélecteur complet (`@e[type=pig,r=5]`). `None` si le texte ne commence pas par `@`.
pub fn parse_selector(token: &str) -> Result<Option<Selector>, SelectorParseError> {
    if !token.starts_with('@') {
        return Ok(None);
    }
    let (head, body) = match token.find('[') {
        Some(open) => {
            if !token.ends_with(']') {
                return Err(SelectorParseError::Syntax {
                    offset: open,
                    len: token.len() - open,
                });
            }
            (
                &token[..open],
                Some((open + 1, &token[open + 1..token.len() - 1])),
            )
        }
        None => (token, None),
    };
    let kind = SelectorKind::from_token(head).ok_or(SelectorParseError::Syntax {
        offset: 0,
        len: head.len(),
    })?;
    let mut selector = Selector::new(kind);
    let Some((base, body)) = body else {
        return Ok(Some(selector));
    };
    if body.trim().is_empty() {
        return Ok(Some(selector));
    }
    let mut seen: Vec<String> = Vec::new();
    for (offset, part) in split_top_level(body, base)? {
        let syntax = SelectorParseError::Syntax {
            offset,
            len: part.len(),
        };
        let (raw_key, raw_value) = part.split_once('=').ok_or(syntax.clone())?;
        let key_offset = offset + (raw_key.len() - raw_key.trim_start().len());
        let key = raw_key.trim().to_ascii_lowercase();
        let value = raw_value.trim();
        let value_offset =
            offset + raw_key.len() + 1 + (raw_value.len() - raw_value.trim_start().len());
        // Valeur fautive : BDS désigne la valeur seule.
        let syntax = SelectorParseError::Syntax {
            offset: value_offset,
            len: value.len(),
        };
        let single = matches!(
            key.as_str(),
            "x" | "y"
                | "z"
                | "r"
                | "rm"
                | "dx"
                | "dy"
                | "dz"
                | "rx"
                | "rxm"
                | "ry"
                | "rym"
                | "l"
                | "lm"
                | "c"
                | "scores"
                | "hasitem"
                | "haspermission"
                | "has_property"
        );
        if single && seen.contains(&key) {
            return Err(SelectorParseError::Semantic(SelectorError::new(
                "commands.generic.duplicateSelectorArgument",
                vec![key],
            )));
        }
        seen.push(key.clone());
        let float = |v: &str| v.parse::<f64>().ok().filter(|f| f.is_finite());
        match key.as_str() {
            "x" | "y" | "z" => {
                let coord = Coord::parse(value)
                    .filter(|c| c.kind != crate::coords::CoordKind::Local)
                    .ok_or(syntax.clone())?;
                match key.as_str() {
                    "x" => selector.x = Some(coord),
                    "y" => selector.y = Some(coord),
                    _ => selector.z = Some(coord),
                }
            }
            "r" | "rm" | "dx" | "dy" | "dz" => {
                let v = float(value).ok_or(syntax.clone())?;
                match key.as_str() {
                    "r" => selector.r = Some(v),
                    "rm" => selector.rm = Some(v),
                    "dx" => selector.dx = Some(v),
                    "dy" => selector.dy = Some(v),
                    _ => selector.dz = Some(v),
                }
            }
            "rx" | "rxm" | "ry" | "rym" => {
                let v = float(value).ok_or(syntax.clone())? as f32;
                match key.as_str() {
                    "rx" => selector.rx = Some(v),
                    "rxm" => selector.rxm = Some(v),
                    "ry" => selector.ry = Some(v),
                    _ => selector.rym = Some(v),
                }
            }
            "l" | "lm" | "c" => {
                let v = value.parse::<i32>().map_err(|_| syntax.clone())?;
                match key.as_str() {
                    "l" => selector.l = Some(v),
                    "lm" => selector.lm = Some(v),
                    _ => selector.count = Some(v),
                }
            }
            "name" => selector.names.push(negatable(value)),
            "type" => {
                let n = negatable(value);
                if !n.value.is_empty() {
                    let neg = usize::from(n.negated);
                    selector.type_offsets.push((
                        value_offset + neg,
                        value.len() - neg,
                        n.value.clone(),
                    ));
                }
                selector.types.push(n);
            }
            "family" => selector.families.push(negatable(value)),
            "tag" => selector.tags.push(negatable(value)),
            "m" => {
                let n = negatable(value);
                let mode = parse_gamemode_filter(&n.value).ok_or(syntax.clone())?;
                selector.gamemodes.push(Negatable {
                    value: mode,
                    negated: n.negated,
                });
            }
            "scores" => {
                let inner = braces(value).ok_or(syntax.clone())?;
                for (_, entry) in split_top_level(inner, 0)? {
                    if entry.trim().is_empty() {
                        continue;
                    }
                    let (obj, range) = entry.split_once('=').ok_or(syntax.clone())?;
                    let range = IntRange::parse(range.trim()).ok_or(syntax.clone())?;
                    selector.scores.push((unquote(obj), range));
                }
            }
            "hasitem" => {
                let value = value.trim();
                let objects: Vec<&str> =
                    if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                        split_top_level(list, 0)?
                            .into_iter()
                            .map(|(_, s)| s)
                            .collect()
                    } else {
                        vec![value]
                    };
                for object in objects {
                    let inner = braces(object).ok_or(syntax.clone())?;
                    selector
                        .has_items
                        .push(parse_has_item(inner).ok_or(syntax.clone())?);
                }
            }
            "haspermission" => {
                let inner = braces(value).ok_or(syntax.clone())?;
                for (_, entry) in split_top_level(inner, 0)? {
                    if entry.trim().is_empty() {
                        continue;
                    }
                    let (name, state) = entry.split_once('=').ok_or(syntax.clone())?;
                    let enabled = match unquote(state).to_ascii_lowercase().as_str() {
                        "enabled" => true,
                        "disabled" => false,
                        _ => return Err(syntax.clone()),
                    };
                    selector
                        .permissions
                        .push((unquote(name).to_ascii_lowercase(), enabled));
                }
            }
            "has_property" => {
                let inner = braces(value).ok_or(syntax.clone())?;
                // `{}` : BDS désigne l'accolade fermante.
                if inner.trim().is_empty() {
                    return Err(SelectorParseError::Syntax {
                        offset: value_offset + value.len() - 1,
                        len: 1,
                    });
                }
                for (entry_offset, entry) in split_top_level(inner, value_offset + 1)? {
                    if entry.trim().is_empty() {
                        continue;
                    }
                    let (raw_name, raw_v) = entry.split_once('=').ok_or(syntax.clone())?;
                    let name = raw_name.trim();
                    let name_offset = entry_offset + (raw_name.len() - raw_name.trim_start().len());
                    if name == "property" {
                        let v = raw_v.trim();
                        let n = negatable(v);
                        let neg = usize::from(n.negated);
                        let v_offset = entry_offset
                            + raw_name.len()
                            + 1
                            + (raw_v.len() - raw_v.trim_start().len())
                            + neg;
                        selector.properties.push(PropertyFilter {
                            name: unquote(&n.value),
                            value: None,
                            negated: n.negated,
                            span: (v_offset, v.len() - neg),
                        });
                    } else {
                        let (negated, bare) = match name.strip_prefix('!') {
                            Some(rest) => (true, rest),
                            None => (false, name),
                        };
                        let neg = usize::from(negated);
                        selector.properties.push(PropertyFilter {
                            name: unquote(bare),
                            value: Some(unquote(raw_v.trim())),
                            negated,
                            span: (name_offset + neg, bare.len()),
                        });
                    }
                }
            }
            // Argument inconnu : BDS désigne la clé.
            _ => {
                return Err(SelectorParseError::Syntax {
                    offset: key_offset,
                    len: key.len(),
                })
            }
        }
    }
    validate(&selector)?;
    Ok(Some(selector))
}

fn braces(value: &str) -> Option<&str> {
    value
        .trim()
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
}

fn parse_has_item(inner: &str) -> Option<HasItemFilter> {
    let mut filter = HasItemFilter {
        item: String::new(),
        data: None,
        quantity: None,
        location: None,
        slot: None,
    };
    for (_, entry) in split_top_level(inner, 0).ok()? {
        if entry.trim().is_empty() {
            continue;
        }
        let (key, value) = entry.split_once('=')?;
        let value = unquote(value);
        match key.trim() {
            "item" => filter.item = value,
            "data" => filter.data = Some(value.parse().ok()?),
            "quantity" => filter.quantity = Some(IntRange::parse(&value)?),
            "location" => filter.location = Some(value),
            "slot" => filter.slot = Some(IntRange::parse(&value)?),
            _ => return None,
        }
    }
    if filter.item.is_empty() {
        return None;
    }
    Some(filter)
}

fn validate(selector: &Selector) -> Result<(), SelectorParseError> {
    let semantic = |key: &'static str| {
        Err(SelectorParseError::Semantic(SelectorError::new(
            key,
            Vec::new(),
        )))
    };
    if selector.count == Some(0) {
        // Message brut de BDS, sans clé de traduction.
        return semantic("Entity count cannot be 0");
    }
    if selector.r.is_some_and(|r| r < 0.0) || selector.rm.is_some_and(|r| r < 0.0) {
        return semantic("commands.generic.radiusNegative");
    }
    if let (Some(r), Some(rm)) = (selector.r, selector.rm) {
        if rm > r {
            return semantic("commands.generic.radiusError");
        }
    }
    if let (Some(l), Some(lm)) = (selector.l, selector.lm) {
        if lm > l {
            return semantic("commands.generic.levelError");
        }
    }
    if selector.names.iter().filter(|n| !n.negated).count() > 1 {
        return semantic("commands.generic.tooManyNames");
    }
    if selector.types.iter().filter(|t| !t.negated).count() > 1 {
        return semantic("commands.generic.duplicateType");
    }
    if selector.kind.players_only()
        && selector
            .types
            .iter()
            .any(|t| !t.negated && normalize_type(&t.value) != "minecraft:player")
        && selector.kind != SelectorKind::RandomPlayer
    {
        return semantic("commands.generic.invalidPlayerType");
    }
    Ok(())
}

fn wrap_degrees(value: f32) -> f32 {
    let mut v = value % 360.0;
    if v >= 180.0 {
        v -= 360.0;
    }
    if v < -180.0 {
        v += 360.0;
    }
    v
}

impl Selector {
    /// Types nommés par `type=` avec leur place dans le texte : (décalage, longueur, nom).
    pub fn type_spans(&self) -> Vec<(usize, usize, String)> {
        self.type_offsets.clone()
    }

    /// Origine des distances : arguments `x y z` (relatifs à l'origine d'exécution) ou origine.
    pub fn base_position(&self, origin: &SelectorOrigin) -> [f64; 3] {
        let axis = |c: Option<Coord>, o: f64| match c {
            None => o,
            Some(c) if c.kind == crate::coords::CoordKind::Absolute => c.value,
            Some(c) => o + c.value,
        };
        [
            axis(self.x, origin.position[0]),
            axis(self.y, origin.position[1]),
            axis(self.z, origin.position[2]),
        ]
    }

    fn matches(&self, entity: &SelectorEntity, base: [f64; 3], world: &dyn SelectorWorld) -> bool {
        // Type (le sélecteur de joueurs n'accepte que des joueurs, sauf @r avec type).
        let explicit_type = self.types.iter().any(|t| !t.negated);
        let players_only = match self.kind {
            SelectorKind::RandomPlayer => !explicit_type,
            k => k.players_only(),
        };
        if players_only && !entity.is_player {
            return false;
        }
        for t in &self.types {
            let same = normalize_type(&t.value) == entity.entity_type;
            if same == t.negated {
                return false;
            }
        }
        for n in &self.names {
            let same = entity
                .name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(&n.value));
            if same == n.negated {
                return false;
            }
        }
        for f in &self.families {
            let has = entity
                .families
                .iter()
                .any(|family| family.eq_ignore_ascii_case(&f.value));
            if has == f.negated {
                return false;
            }
        }
        for t in &self.tags {
            let has = if t.value.is_empty() {
                // `tag=` : aucune étiquette ; `tag=!` : au moins une.
                entity.tags.is_empty()
            } else {
                entity.tags.iter().any(|tag| tag == &t.value)
            };
            if has == t.negated {
                return false;
            }
        }
        for g in &self.gamemodes {
            let same = entity.gamemode == Some(g.value);
            if entity.gamemode.is_none() || same == g.negated {
                return false;
            }
        }
        if self.l.is_some() || self.lm.is_some() {
            let level = entity.level.unwrap_or(0);
            if !entity.is_player
                || self.l.is_some_and(|l| level > l)
                || self.lm.is_some_and(|lm| level < lm)
            {
                return false;
            }
        }
        let pos = [
            entity.position[0] as f64,
            entity.position[1] as f64,
            entity.position[2] as f64,
        ];
        let dist_sq =
            (pos[0] - base[0]).powi(2) + (pos[1] - base[1]).powi(2) + (pos[2] - base[2]).powi(2);
        if self.r.is_some_and(|r| dist_sq > r * r) || self.rm.is_some_and(|rm| dist_sq < rm * rm) {
            return false;
        }
        if self.dx.is_some() || self.dy.is_some() || self.dz.is_some() {
            let span = |d: Option<f64>| {
                let d = d.unwrap_or(0.0);
                (d.min(0.0), d.max(0.0) + 1.0)
            };
            let (x0, x1) = span(self.dx);
            let (y0, y1) = span(self.dy);
            let (z0, z1) = span(self.dz);
            let half = entity.size[0] as f64 / 2.0;
            let height = entity.size[1] as f64;
            let overlaps = pos[0] + half >= base[0] + x0
                && pos[0] - half <= base[0] + x1
                && pos[1] + height >= base[1] + y0
                && pos[1] <= base[1] + y1
                && pos[2] + half >= base[2] + z0
                && pos[2] - half <= base[2] + z1;
            if !overlaps {
                return false;
            }
        }
        let pitch = entity.rotation[1];
        let yaw = wrap_degrees(entity.rotation[0]);
        if self.rx.is_some_and(|rx| pitch > rx) || self.rxm.is_some_and(|rxm| pitch < rxm) {
            return false;
        }
        if self.ry.is_some() || self.rym.is_some() {
            let max = wrap_degrees(self.ry.unwrap_or(180.0));
            let min = wrap_degrees(self.rym.unwrap_or(-180.0));
            let inside = if min <= max {
                yaw >= min && yaw <= max
            } else {
                yaw >= min || yaw <= max
            };
            if !inside && !(self.ry == Some(180.0) && self.rym == Some(-180.0)) {
                return false;
            }
        }
        for (objective, range) in &self.scores {
            match world.selector_score(entity, objective) {
                Some(score) if range.contains(score) => {}
                _ => return false,
            }
        }
        for filter in &self.has_items {
            let count = world.selector_item_count(entity, filter);
            let wanted = filter.quantity.unwrap_or(IntRange::at_least(1));
            if !wanted.contains(count as i32) {
                return false;
            }
        }
        for (permission, enabled) in &self.permissions {
            if !entity.is_player
                || world.selector_input_permission(entity, permission) != Some(*enabled)
            {
                return false;
            }
        }
        for property in &self.properties {
            let actual = world.selector_property(entity, &property.name);
            let ok = match (&property.value, actual) {
                (None, actual) => actual.is_some(),
                (Some(want), Some(actual)) => want.eq_ignore_ascii_case(&actual),
                (Some(_), None) => false,
            };
            if ok == property.negated {
                return false;
            }
        }
        true
    }

    /// Entités visées, dans l'ordre de Bedrock. `random(n)` tire un entier dans `0..n`.
    pub fn resolve(
        &self,
        origin: &SelectorOrigin,
        world: &dyn SelectorWorld,
        random: &mut dyn FnMut(usize) -> usize,
    ) -> Vec<SelectorEntity> {
        let base = self.base_position(origin);
        let mut list: Vec<SelectorEntity> = world
            .selector_candidates()
            .into_iter()
            .filter(|e| match self.kind {
                SelectorKind::Sender => Some(e.id) == origin.executor,
                SelectorKind::Initiator => Some(e.id) == origin.initiator,
                _ => true,
            })
            .filter(|e| {
                // Distance entre dimensions : sans objet, `c` restreint donc aussi à la dimension
                // d'exécution.
                let same_dimension_only = self.has_position_filter()
                    || self.count.is_some()
                    || matches!(
                        self.kind,
                        SelectorKind::NearestPlayer | SelectorKind::NearestEntity
                    );
                !same_dimension_only || e.dimension == origin.dimension
            })
            .filter(|e| self.matches(e, base, world))
            .collect();
        let dist = |e: &SelectorEntity| {
            (e.position[0] as f64 - base[0]).powi(2)
                + (e.position[1] as f64 - base[1]).powi(2)
                + (e.position[2] as f64 - base[2]).powi(2)
        };
        // Les entités d'une autre dimension (@e sans filtre de position) passent après les autres.
        // shortcut: leur rang chez BDS n'est pas relevé, à mesurer avec une entité dans le Nether
        let by_distance = |list: &mut Vec<SelectorEntity>| {
            list.sort_by(|a, b| {
                (a.dimension != origin.dimension)
                    .cmp(&(b.dimension != origin.dimension))
                    .then(
                        dist(a)
                            .partial_cmp(&dist(b))
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
                    .then(a.id.cmp(&b.id))
            })
        };
        let default_count = match self.kind {
            SelectorKind::NearestPlayer
            | SelectorKind::NearestEntity
            | SelectorKind::RandomPlayer => Some(1),
            _ => None,
        };
        let count = self.count.or(default_count);
        match self.kind {
            SelectorKind::RandomPlayer => {
                // Mélange de Fisher-Yates avec le tirage du serveur.
                for i in (1..list.len()).rev() {
                    let j = random(i + 1);
                    list.swap(i, j);
                }
            }
            SelectorKind::NearestPlayer | SelectorKind::NearestEntity => by_distance(&mut list),
            _ if count.is_some() => by_distance(&mut list),
            // BDS 1.26.66.1 range aussi @e sans `c` du plus proche au plus loin (banc de parité,
            // `invocations/selecteurs-ordre` : ni l'ordre de création ni son inverse).
            // shortcut: @a sans `c` reste rangé par identifiant, ordre de BDS non relevé avec plusieurs joueurs
            SelectorKind::AllEntities => by_distance(&mut list),
            _ => list.sort_by_key(|e| e.id),
        }
        if let Some(c) = count {
            if c < 0 && self.kind != SelectorKind::RandomPlayer {
                list.reverse();
            }
            list.truncate(c.unsigned_abs() as usize);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World(Vec<SelectorEntity>);

    impl SelectorWorld for World {
        fn selector_candidates(&self) -> Vec<SelectorEntity> {
            self.0.clone()
        }
        fn selector_score(&self, entity: &SelectorEntity, objective: &str) -> Option<i32> {
            (objective == "obj" && entity.id == 2).then_some(7)
        }
        fn selector_item_count(&self, entity: &SelectorEntity, filter: &HasItemFilter) -> u32 {
            if entity.id == 1 && filter.item == "diamond" {
                3
            } else {
                0
            }
        }
    }

    fn world() -> World {
        let mut steve = SelectorEntity::new(1, "player", [0.0, 64.0, 0.0]);
        steve.name = Some("Steve".into());
        steve.gamemode = Some(1);
        steve.level = Some(5);
        steve.tags = vec!["hero".into()];
        let mut alex = SelectorEntity::new(2, "minecraft:player", [4.0, 64.0, 0.0]);
        alex.name = Some("Alex".into());
        alex.gamemode = Some(0);
        alex.level = Some(0);
        alex.rotation = [90.0, 10.0];
        let mut pig = SelectorEntity::new(3, "pig", [1.0, 64.0, 1.0]);
        pig.families = vec!["pig".into(), "mob".into()];
        pig.size = [0.9, 0.9];
        let mut zombie = SelectorEntity::new(4, "zombie", [10.0, 64.0, 0.0]);
        zombie.families = vec!["zombie".into(), "monster".into(), "mob".into()];
        zombie.dimension = 0;
        let mut far = SelectorEntity::new(5, "cow", [0.0, 64.0, 0.0]);
        far.dimension = 1;
        World(vec![steve, alex, pig, zombie, far])
    }

    fn origin() -> SelectorOrigin {
        SelectorOrigin {
            position: [0.0, 64.0, 0.0],
            rotation: [0.0, 0.0],
            dimension: 0,
            executor: Some(1),
            initiator: None,
        }
    }

    fn ids(sel: &str) -> Vec<u64> {
        let s = parse_selector(sel).unwrap().unwrap();
        s.resolve(&origin(), &world(), &mut |_| 0)
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    #[test]
    fn basic_kinds() {
        assert_eq!(ids("@s"), vec![1]);
        assert_eq!(ids("@a"), vec![1, 2]);
        assert_eq!(ids("@p"), vec![1]);
        // Du plus proche au plus loin, l'autre dimension à la fin (BDS 1.26.66.1).
        assert_eq!(ids("@e"), vec![1, 3, 2, 4, 5]);
        assert_eq!(ids("@n[type=!player]"), vec![3]);
        assert_eq!(ids("@initiator"), Vec::<u64>::new());
    }

    #[test]
    fn villager_command_names_select_the_v2_entities() {
        let villager = SelectorEntity::new(7, "minecraft:villager_v2", [0.0, 64.0, 0.0]);
        let zombie = SelectorEntity::new(8, "minecraft:zombie_villager_v2", [0.0, 64.0, 0.0]);
        let world = World(vec![villager, zombie]);
        let resolve = |sel: &str| {
            parse_selector(sel)
                .unwrap()
                .unwrap()
                .resolve(&origin(), &world, &mut |_| 0)
                .into_iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(resolve("@e[type=villager]"), vec![7]);
        assert_eq!(resolve("@e[type=minecraft:villager_v2]"), vec![7]);
        assert_eq!(resolve("@e[type=zombie_villager]"), vec![8]);
        assert_eq!(resolve("@e[type=!villager]"), vec![8]);
    }

    #[test]
    fn type_family_name_tag() {
        assert_eq!(ids("@e[type=pig]"), vec![3]);
        assert_eq!(ids("@e[type=!player,type=!pig]"), vec![4, 5]);
        assert_eq!(ids("@e[family=mob,family=!monster]"), vec![3]);
        assert_eq!(ids("@a[name=alex]"), vec![2]);
        assert_eq!(ids("@a[name=!Alex]"), vec![1]);
        assert_eq!(ids("@a[name=\"Steve\"]"), vec![1]);
        assert_eq!(ids("@a[tag=hero]"), vec![1]);
        assert_eq!(ids("@a[tag=]"), vec![2]);
        assert_eq!(ids("@a[tag=!]"), vec![1]);
        assert_eq!(ids("@a[tag=!hero]"), vec![2]);
    }

    #[test]
    fn distance_volume_and_count() {
        assert_eq!(ids("@e[r=2]"), vec![1, 3]);
        assert_eq!(ids("@e[rm=3]"), vec![2, 4]);
        assert_eq!(ids("@e[c=2]"), vec![1, 3]);
        assert_eq!(ids("@e[c=-1]"), vec![4]);
        assert_eq!(ids("@e[x=10,y=64,z=0,r=1]"), vec![4]);
        assert_eq!(ids("@e[x=~10,y=~,z=~,r=1]"), vec![4]);
        assert_eq!(ids("@e[x=3,y=63,z=-1,dx=2,dy=2,dz=2]"), vec![2]);
    }

    #[test]
    fn gamemode_level_rotation_scores_items() {
        assert_eq!(ids("@a[m=creative]"), vec![1]);
        assert_eq!(ids("@a[m=!c]"), vec![2]);
        assert_eq!(ids("@a[lm=1]"), vec![1]);
        assert_eq!(ids("@a[l=0]"), vec![2]);
        assert_eq!(ids("@a[ry=100,rym=80]"), vec![2]);
        assert_eq!(ids("@a[rxm=5]"), vec![2]);
        assert_eq!(ids("@e[scores={obj=7}]"), vec![2]);
        assert_eq!(ids("@e[scores={obj=!7}]"), Vec::<u64>::new());
        assert_eq!(ids("@a[hasitem={item=diamond}]"), vec![1]);
        assert_eq!(
            ids("@a[hasitem={item=diamond,quantity=4..}]"),
            Vec::<u64>::new()
        );
        assert_eq!(ids("@a[hasitem={item=diamond,quantity=0}]"), vec![2]);
        assert_eq!(
            ids("@a[hasitem=[{item=diamond},{item=apple,quantity=0}]]"),
            vec![1]
        );
    }

    #[test]
    fn errors() {
        let err = |s: &str| parse_selector(s).unwrap_err();
        assert!(matches!(err("@x"), SelectorParseError::Syntax { .. }));
        assert!(matches!(
            err("@e[foo=1]"),
            SelectorParseError::Syntax { .. }
        ));
        assert!(matches!(err("@e[c=a]"), SelectorParseError::Syntax { .. }));
        assert_eq!(
            err("@e[r=1,r=2]"),
            SelectorParseError::Semantic(SelectorError::new(
                "commands.generic.duplicateSelectorArgument",
                vec!["r".into()]
            ))
        );
        assert_eq!(
            err("@e[r=-1]"),
            SelectorParseError::Semantic(SelectorError::new(
                "commands.generic.radiusNegative",
                vec![]
            ))
        );
        assert_eq!(
            err("@e[type=pig,type=cow]"),
            SelectorParseError::Semantic(SelectorError::new(
                "commands.generic.duplicateType",
                vec![]
            ))
        );
    }
}
