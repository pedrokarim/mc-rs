//! Gabarits de structures (`data/structures/**/*.nbt`), copiés de BDS 1.26.52.3
//! (`behavior_packs/vanilla*/structures/`).
//!
//! Quelques gabarits sont au format de Bedrock (`.mcstructure`, NBT petit-boutiste, palette de blocs Bedrock) :
//! les créatures des bastions (`bastion/mobs/*.mcstructure`), un bloc puzzle tourné vers le bas sous deux cases
//! d'air et l'entité posée au-dessus. BDS charge les deux formats par le même nom de gabarit.
//!
//! BDS livre ces gabarits au format Java (NBT gros-boutiste compressé, palette de noms et propriétés Java) et
//! les convertit en blocs Bedrock au chargement. mc-rs fait de même avec `data/structures/java_blocks.json`
//! (`scripts/dev/build_structure_blocks.py`) : pour chaque état Java des gabarits, les huit états Bedrock obtenus
//! après rotation (0, 90, 180, 270 degrés horaires) et miroir avant-arrière, sémantique de `BlockState.rotate`
//! et `BlockState.mirror` de Java.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, LazyLock, Mutex};

use include_dir::{include_dir, Dir};
use mc_rs_nbt::tag::{NbtCompound, NbtTag};

use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/data/structures");

/// Rotation horaire vue du dessus (`Rotation` de Java), en quarts de tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Rotation {
    #[default]
    None,
    Clockwise90,
    Clockwise180,
    CounterClockwise90,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [
        Rotation::None,
        Rotation::Clockwise90,
        Rotation::Clockwise180,
        Rotation::CounterClockwise90,
    ];

    pub fn quarters(self) -> usize {
        match self {
            Rotation::None => 0,
            Rotation::Clockwise90 => 1,
            Rotation::Clockwise180 => 2,
            Rotation::CounterClockwise90 => 3,
        }
    }

    pub fn from_quarters(q: usize) -> Self {
        Self::ALL[q % 4]
    }

    pub fn then(self, other: Rotation) -> Rotation {
        Self::from_quarters(self.quarters() + other.quarters())
    }

    /// Position locale tournée autour de l'origine (`StructureTemplate.transform` de Java, pivot 0).
    pub fn apply(self, x: i32, z: i32) -> (i32, i32) {
        match self {
            Rotation::None => (x, z),
            Rotation::Clockwise90 => (-z, x),
            Rotation::Clockwise180 => (-x, -z),
            Rotation::CounterClockwise90 => (z, -x),
        }
    }

    /// Direction horizontale tournée (`Direction` nord = 2, sud = 3, ouest = 4, est = 5).
    pub fn direction(self, d: Facing) -> Facing {
        let mut d = d;
        for _ in 0..self.quarters() {
            d = match d {
                Facing::North => Facing::East,
                Facing::East => Facing::South,
                Facing::South => Facing::West,
                Facing::West => Facing::North,
                other => other,
            };
        }
        d
    }
}

/// Directions d'un bloc puzzle (`facing` des gabarits de 1.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Facing {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Facing {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "down" => Facing::Down,
            "up" => Facing::Up,
            "north" => Facing::North,
            "south" => Facing::South,
            "west" => Facing::West,
            "east" => Facing::East,
            _ => return None,
        })
    }

    pub fn offset(self) -> (i32, i32, i32) {
        match self {
            Facing::Down => (0, -1, 0),
            Facing::Up => (0, 1, 0),
            Facing::North => (0, 0, -1),
            Facing::South => (0, 0, 1),
            Facing::West => (-1, 0, 0),
            Facing::East => (1, 0, 0),
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Facing::Down => Facing::Up,
            Facing::Up => Facing::Down,
            Facing::North => Facing::South,
            Facing::South => Facing::North,
            Facing::West => Facing::East,
            Facing::East => Facing::West,
        }
    }
}

/// Bloc d'un gabarit : position locale, état Java (clé de la table) et, pour un coffre, sa table de butin.
#[derive(Debug, Clone)]
pub struct TemplateBlock {
    pub pos: (i32, i32, i32),
    /// Indice dans [`BlockTable`] (huit variantes Bedrock).
    pub state: usize,
    /// `LootTable` d'un coffre ou d'un tonneau (`minecraft:chests/...`).
    pub loot_table: Option<String>,
    /// NBT de la block entity du gabarit (bannière, crâne, alambic…), tel qu'écrit dans le fichier.
    pub nbt: Option<NbtCompound>,
}

/// Bloc puzzle (`minecraft:jigsaw`) d'un gabarit. Format de 1.14 (villages) : un bloc puzzle se raccorde à un
/// autre bloc puzzle tourné vers lui qui porte le même `attachement_type`. Format de 1.16 et suivants
/// (chambres d'épreuves) : `orientation` (face avant et face du haut), `name`, `target`, `pool`, `joint` et,
/// depuis 1.20.3, les priorités de sélection et de pose.
#[derive(Debug, Clone)]
pub struct Jigsaw {
    pub pos: (i32, i32, i32),
    /// Face avant (`facing` en 1.14, première moitié de `orientation` ensuite).
    pub facing: Facing,
    /// Face du haut (seconde moitié de `orientation`) ; `Up` pour le format de 1.14.
    pub top: Facing,
    pub attachment: String,
    /// Nom du bloc puzzle (`name`) et nom visé (`target`), format de 1.16.
    pub name: String,
    pub target: String,
    /// Pool visé (`target_pool` en 1.14, `pool` ensuite).
    pub target_pool: String,
    /// `joint` : `rollable` (vrai) ou `aligned` ; par défaut `aligned` si la face avant est horizontale,
    /// `rollable` sinon (`JigsawBlockEntity` de Java).
    pub rollable: bool,
    pub selection_priority: i32,
    pub placement_priority: i32,
    /// Indice dans [`BlockTable`] de l'état laissé à la place du bloc puzzle.
    pub final_state: usize,
}

/// Bloc de structure en mode données (`metadata`, par exemple `minecraft:villager_v2:...`).
#[derive(Debug, Clone)]
pub struct DataMarker {
    pub pos: (i32, i32, i32),
    pub metadata: String,
    /// Nombre de [`TemplateBlock`] qui le précèdent dans le fichier : BDS garde le bloc de structure dans la
    /// liste des blocs du gabarit, et le test d'intégrité tire aussi pour lui.
    pub block_index: usize,
}

/// Entité d'un gabarit `.mcstructure` : identifiant, position par rapport au coin du gabarit et définitions
/// (groupes de composants `+minecraft:piglin`, `+melee_unit`…).
#[derive(Debug, Clone)]
pub struct TemplateEntity {
    pub identifier: String,
    pub pos: [f32; 3],
    pub definitions: Vec<String>,
}

#[derive(Debug)]
pub struct Template {
    pub size: (i32, i32, i32),
    pub blocks: Vec<TemplateBlock>,
    pub jigsaws: Vec<Jigsaw>,
    pub markers: Vec<DataMarker>,
    /// Entités des gabarits `.mcstructure` (vide pour les gabarits Java).
    pub entities: Vec<TemplateEntity>,
}

impl Template {
    /// Taille une fois tournée (x et z échangés pour un quart de tour).
    pub fn rotated_size(&self, rot: Rotation) -> (i32, i32, i32) {
        match rot {
            Rotation::Clockwise90 | Rotation::CounterClockwise90 => {
                (self.size.2, self.size.1, self.size.0)
            }
            _ => self.size,
        }
    }
}

/// Table des états des gabarits : état Java -> huit runtime IDs Bedrock.
pub struct BlockTable {
    keys: HashMap<String, usize>,
    variants: Vec<[u32; 8]>,
    /// Nom Java de chaque état, sans ses propriétés (`minecraft:blue_bed`).
    names: Vec<String>,
}

impl BlockTable {
    fn load() -> Self {
        let file = TEMPLATES
            .get_file("java_blocks.json")
            .expect("data/structures/java_blocks.json");
        let json: serde_json::Value = serde_json::from_slice(file.contents()).unwrap();
        let specs: Vec<u32> = json["states"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| block_state_lookup::resolve(s.as_str().unwrap()).unwrap_or(BLOCKS.air))
            .collect();
        let mut keys = HashMap::new();
        let mut variants = Vec::new();
        let mut names = Vec::new();
        for (key, v) in json["blocks"].as_object().unwrap() {
            let ids = match v.as_array() {
                Some(list) => {
                    let mut ids = [BLOCKS.air; 8];
                    for (i, idx) in list.iter().enumerate().take(8) {
                        let idx = idx.as_i64().unwrap();
                        ids[i] = if idx < 0 {
                            BLOCKS.air
                        } else {
                            specs[idx as usize]
                        };
                    }
                    ids
                }
                None => [BLOCKS.air; 8],
            };
            keys.insert(key.clone(), variants.len());
            variants.push(ids);
            names.push(key.split('[').next().unwrap_or_default().to_string());
        }
        Self {
            keys,
            variants,
            names,
        }
    }

    /// Indice d'un état Java `nom[clé=valeur,...]` (clés triées). Inconnu : air.
    pub fn index(&self, key: &str) -> usize {
        match self.keys.get(key) {
            Some(&i) => i,
            None => {
                tracing::warn!("gabarit : état Java sans équivalent Bedrock {key}");
                self.keys["minecraft:air[]"]
            }
        }
    }

    /// Index of a Java state read in a template, dated (`DataVersion`) or not: a template without `DataVersion` takes
    /// the `<state>|undated` conversion when the table has one (`build_structure_blocks.py`).
    pub fn index_in(&self, key: &str, undated: bool) -> usize {
        if undated {
            if let Some(&i) = self.keys.get(&format!("{key}|undated")) {
                return i;
            }
        }
        self.index(key)
    }

    /// Runtime ID Bedrock de l'état `index` tourné de `rot`, avec ou sans miroir avant-arrière.
    pub fn block(&self, index: usize, rot: Rotation, mirror: bool) -> u32 {
        self.variants[index][rot.quarters() + if mirror { 4 } else { 0 }]
    }

    /// Nom Java de l'état `index`, sans ses propriétés : la couleur d'un lit ou la plante d'un pot de fleurs, que
    /// l'état Bedrock ne porte pas.
    pub fn java_name(&self, index: usize) -> &str {
        &self.names[index]
    }
}

pub static BLOCK_TABLE: LazyLock<BlockTable> = LazyLock::new(BlockTable::load);

/// Clé de table d'un état Java : `nom[clé=valeur,...]`, clés triées.
fn state_key(name: &str, props: &[(String, String)]) -> String {
    let mut props = props.to_vec();
    props.sort();
    let inner: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{}[{}]", name.trim(), inner.join(","))
}

/// Clé de table d'un état écrit `nom[clé=valeur,...]` (champ `final_state` des blocs puzzle).
fn written_state_key(text: &str) -> String {
    let text = text.trim();
    let (name, rest) = match text.split_once('[') {
        Some((n, r)) => (n, r.trim_end_matches(']')),
        None => (text, ""),
    };
    let props: Vec<(String, String)> = rest
        .split(',')
        .filter(|p| !p.is_empty())
        .filter_map(|p| {
            p.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect();
    state_key(name, &props)
}

fn string(tag: Option<&NbtTag>) -> Option<&str> {
    match tag {
        Some(NbtTag::String(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn ints3(tag: Option<&NbtTag>) -> Option<(i32, i32, i32)> {
    match tag {
        Some(NbtTag::List(l)) if l.len() == 3 => match (&l[0], &l[1], &l[2]) {
            (NbtTag::Int(a), NbtTag::Int(b), NbtTag::Int(c)) => Some((*a, *b, *c)),
            _ => None,
        },
        _ => None,
    }
}

fn parse(bytes: &[u8]) -> Option<Template> {
    let mut data = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut data)
        .ok()?;
    let root = mc_rs_nbt::read_nbt_be(&mut &data[..]).ok()?;
    let root = &root.compound;
    let size = ints3(root.get("size"))?;
    let table = &*BLOCK_TABLE;
    let undated = root.get("DataVersion").is_none();

    let palette: Vec<(String, usize)> = match root.get("palette") {
        Some(NbtTag::List(list)) => list
            .iter()
            .map(|entry| {
                let NbtTag::Compound(c) = entry else {
                    return (String::new(), table.index("minecraft:air[]"));
                };
                let name = string(c.get("Name")).unwrap_or("minecraft:air").to_string();
                let props: Vec<(String, String)> = match c.get("Properties") {
                    Some(NbtTag::Compound(p)) => p
                        .iter()
                        .filter_map(|(k, v)| string(Some(v)).map(|v| (k.clone(), v.to_string())))
                        .collect(),
                    _ => Vec::new(),
                };
                let key = state_key(&name, &props);
                let idx = table.index_in(&key, undated);
                (name, idx)
            })
            .collect(),
        _ => return None,
    };

    let mut blocks = Vec::new();
    let mut jigsaws = Vec::new();
    let mut markers = Vec::new();
    let Some(NbtTag::List(list)) = root.get("blocks") else {
        return None;
    };
    for entry in list {
        let NbtTag::Compound(b) = entry else { continue };
        let Some(NbtTag::Int(state)) = b.get("state") else {
            continue;
        };
        let Some(pos) = ints3(b.get("pos")) else {
            continue;
        };
        let (name, idx) = &palette[*state as usize];
        let nbt = match b.get("nbt") {
            Some(NbtTag::Compound(c)) => Some(c),
            _ => None,
        };
        if name == "minecraft:jigsaw" {
            if let Some(nbt) = nbt {
                let (facing, top) = match list_props(root, *state as usize, "orientation") {
                    Some(o) => {
                        let (front, top) = o.split_once('_').unwrap_or((o.as_str(), "up"));
                        (
                            Facing::parse(front).unwrap_or(Facing::Up),
                            Facing::parse(top).unwrap_or(Facing::Up),
                        )
                    }
                    None => match &list_props(root, *state as usize, "facing") {
                        Some(f) => (Facing::parse(f).unwrap_or(Facing::Up), Facing::Up),
                        None => (Facing::Up, Facing::Up),
                    },
                };
                let text = |key: &str| {
                    string(nbt.get(key))
                        .unwrap_or("minecraft:empty")
                        .to_string()
                };
                let priority = |key: &str| match nbt.get(key) {
                    Some(NbtTag::Int(v)) => *v,
                    _ => 0,
                };
                let horizontal = !matches!(facing, Facing::Up | Facing::Down);
                jigsaws.push(Jigsaw {
                    pos,
                    facing,
                    top,
                    attachment: text("attachement_type"),
                    name: text("name"),
                    target: text("target"),
                    target_pool: string(nbt.get("pool"))
                        .or_else(|| string(nbt.get("target_pool")))
                        .unwrap_or("minecraft:empty")
                        .to_string(),
                    rollable: match string(nbt.get("joint")) {
                        Some("rollable") => true,
                        Some("aligned") => false,
                        _ => !horizontal,
                    },
                    selection_priority: priority("selection_priority"),
                    placement_priority: priority("placement_priority"),
                    final_state: table.index(&written_state_key(
                        string(nbt.get("final_state")).unwrap_or("minecraft:air"),
                    )),
                });
            }
            continue;
        }
        if name == "minecraft:structure_block" {
            if let Some(meta) = nbt.and_then(|n| string(n.get("metadata"))) {
                markers.push(DataMarker {
                    pos,
                    metadata: meta.to_string(),
                    block_index: blocks.len(),
                });
            }
            continue;
        }
        let loot_table = nbt
            .and_then(|n| string(n.get("LootTable")))
            .map(|s| s.to_string());
        blocks.push(TemplateBlock {
            pos,
            state: *idx,
            loot_table,
            nbt: nbt.cloned(),
        });
    }
    Some(Template {
        size,
        blocks,
        jigsaws,
        markers,
        entities: Vec::new(),
    })
}

/// Lit un gabarit `.mcstructure` : blocs de la couche principale (indice `(x * taille_y + y) * taille_z + z`),
/// blocs puzzle (block entity `JigsawBlock`) et entités, positions rapportées à `structure_world_origin`.
///
/// shortcut: seuls l'air et les blocs puzzle sont lus (les autres blocs sont posés en air), à reprendre si un
/// gabarit `.mcstructure` avec d'autres blocs est ajouté.
fn parse_mcstructure(bytes: &[u8]) -> Option<Template> {
    let root = mc_rs_nbt::read_nbt_le(&mut &bytes[..]).ok()?;
    let root = &root.compound;
    let size = ints3(root.get("size"))?;
    let origin = ints3(root.get("structure_world_origin"))?;
    let Some(NbtTag::Compound(structure)) = root.get("structure") else {
        return None;
    };
    let Some(NbtTag::List(layers)) = structure.get("block_indices") else {
        return None;
    };
    let Some(NbtTag::List(indices)) = layers.first() else {
        return None;
    };
    let Some(NbtTag::Compound(palettes)) = structure.get("palette") else {
        return None;
    };
    let Some(NbtTag::Compound(default)) = palettes.get("default") else {
        return None;
    };
    let Some(NbtTag::List(palette)) = default.get("block_palette") else {
        return None;
    };
    let position_data = match default.get("block_position_data") {
        Some(NbtTag::Compound(c)) => Some(c),
        _ => None,
    };
    let table = &*BLOCK_TABLE;
    let air = table.index("minecraft:air[]");
    let mut blocks = Vec::new();
    let mut jigsaws = Vec::new();
    for (i, tag) in indices.iter().enumerate() {
        let NbtTag::Int(state) = tag else { continue };
        let Ok(state) = usize::try_from(*state) else {
            continue;
        };
        let i = i as i32;
        let pos = (i / (size.1 * size.2), i / size.2 % size.1, i % size.2);
        let Some(NbtTag::Compound(entry)) = palette.get(state) else {
            continue;
        };
        if string(entry.get("name")) != Some("minecraft:jigsaw") {
            blocks.push(TemplateBlock {
                pos,
                state: air,
                loot_table: None,
                nbt: None,
            });
            continue;
        }
        let data = position_data
            .and_then(|d| d.get(&i.to_string()))
            .and_then(|d| match d {
                NbtTag::Compound(c) => match c.get("block_entity_data") {
                    Some(NbtTag::Compound(b)) => Some(b),
                    _ => None,
                },
                _ => None,
            })?;
        let state = |key: &str, default: i32| match entry.get("states") {
            Some(NbtTag::Compound(s)) => match s.get(key) {
                Some(NbtTag::Int(v)) => *v,
                _ => default,
            },
            _ => default,
        };
        let facing = state("facing_direction", 1);
        // Face du haut d'un bloc puzzle vertical : état `rotation`, 0 nord, 1 ouest, 2 sud, 3 est (conversion de
        // l'orientation de Java par BDS, 0xd376010 : `down_north` 0, `down_west` 1, `down_south` 2, `down_east` 3).
        let top = [Facing::North, Facing::West, Facing::South, Facing::East]
            [state("rotation", 0).rem_euclid(4) as usize];
        let facing = [
            Facing::Down,
            Facing::Up,
            Facing::North,
            Facing::South,
            Facing::West,
            Facing::East,
        ][facing.clamp(0, 5) as usize];
        let text = |key: &str| {
            string(data.get(key))
                .unwrap_or("minecraft:empty")
                .to_string()
        };
        jigsaws.push(Jigsaw {
            pos,
            facing,
            top: if matches!(facing, Facing::Up | Facing::Down) {
                top
            } else {
                Facing::Up
            },
            attachment: String::new(),
            name: text("name"),
            target: text("target"),
            target_pool: text("target_pool"),
            rollable: string(data.get("joint")) != Some("aligned"),
            selection_priority: 0,
            placement_priority: 0,
            final_state: table.index(&written_state_key(
                string(data.get("final_state")).unwrap_or("minecraft:air"),
            )),
        });
    }
    let entities = match structure.get("entities") {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|e| {
                let NbtTag::Compound(e) = e else { return None };
                let identifier = string(e.get("identifier"))?.to_string();
                let Some(NbtTag::List(p)) = e.get("Pos") else {
                    return None;
                };
                let coord = |k: usize, o: i32| match p.get(k) {
                    Some(NbtTag::Float(v)) => Some(*v - o as f32),
                    _ => None,
                };
                let definitions = match e.get("definitions") {
                    Some(NbtTag::List(d)) => d
                        .iter()
                        .filter_map(|s| string(Some(s)).map(str::to_string))
                        .collect(),
                    _ => Vec::new(),
                };
                Some(TemplateEntity {
                    identifier,
                    pos: [
                        coord(0, origin.0)?,
                        coord(1, origin.1)?,
                        coord(2, origin.2)?,
                    ],
                    definitions,
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    Some(Template {
        size,
        blocks,
        jigsaws,
        markers: Vec::new(),
        entities,
    })
}

/// Valeur d'une propriété de l'entrée `state` de la palette.
fn list_props(root: &HashMap<String, NbtTag>, state: usize, key: &str) -> Option<String> {
    let Some(NbtTag::List(list)) = root.get("palette") else {
        return None;
    };
    let NbtTag::Compound(c) = list.get(state)? else {
        return None;
    };
    let Some(NbtTag::Compound(p)) = c.get("Properties") else {
        return None;
    };
    string(p.get(key)).map(|s| s.to_string())
}

/// Fichier de données de `data/structures/` (`pools/village.json`).
pub(super) fn data_file(path: &str) -> Option<&'static str> {
    TEMPLATES.get_file(path).and_then(|f| f.contents_utf8())
}

/// Octets d'un fichier de `data/structures/`, intégré à l'exécutable (`fossils/fossil_skull_04.nbt`).
pub fn embedded_file(path: &str) -> Option<&'static [u8]> {
    TEMPLATES.get_file(path).map(|f| f.contents())
}

type TemplateCache = HashMap<String, Option<Arc<Template>>>;
static CACHE: LazyLock<Mutex<TemplateCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Templates whose names are misspelled in the pools of BDS itself, which finds no file for them either.
const MISSPELLED_BY_BDS: [&str; 3] = [
    "village/plains/houses/plains_acessory_1",
    "village/taiga/taiga_lamp_post_01",
    "trial_chambers/decor/EMPTY_pot",
];

/// Gabarit `minecraft:village/plains/houses/plains_small_house_1` (ou chemin relatif sans `.nbt`).
pub fn get(location: &str) -> Option<Arc<Template>> {
    let path = location.strip_prefix("minecraft:").unwrap_or(location);
    if let Some(t) = CACHE.lock().unwrap().get(path) {
        return t.clone();
    }
    let loaded = match TEMPLATES.get_file(format!("{path}.nbt")) {
        Some(f) => parse(f.contents()),
        None => TEMPLATES
            .get_file(format!("{path}.mcstructure"))
            .and_then(|f| parse_mcstructure(f.contents())),
    }
    .map(Arc::new);
    if loaded.is_none() {
        if MISSPELLED_BY_BDS.contains(&path) {
            tracing::debug!("gabarit de structure introuvable : {path}");
        } else {
            tracing::warn!("gabarit de structure introuvable : {path}");
        }
    }
    CACHE
        .lock()
        .unwrap()
        .insert(path.to_string(), loaded.clone());
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_table_resolves() {
        let file = TEMPLATES.get_file("java_blocks.json").unwrap();
        let json: serde_json::Value = serde_json::from_slice(file.contents()).unwrap();
        let unresolved: Vec<&str> = json["states"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .filter(|s| block_state_lookup::resolve(s).is_none())
            .collect();
        assert!(
            unresolved.is_empty(),
            "{} états Bedrock inconnus de la palette : {unresolved:?}",
            unresolved.len()
        );
    }

    #[test]
    fn village_house_loads_with_jigsaw_and_rotations() {
        let t = get("minecraft:village/plains/houses/plains_small_house_1").unwrap();
        assert_eq!(t.size, (7, 7, 7));
        assert_eq!(t.jigsaws.len(), 1);
        assert_eq!(t.jigsaws[0].attachment, "minecraft:building_entrance");
        assert!(!t.markers.is_empty());
        // Les escaliers changent d'état Bedrock en tournant.
        let stairs = t
            .blocks
            .iter()
            .find(|b| {
                BLOCK_TABLE
                    .block(b.state, Rotation::None, false)
                    .eq(&BLOCK_TABLE.block(b.state, Rotation::None, false))
                    && BLOCKS
                        .name_for(BLOCK_TABLE.block(b.state, Rotation::None, false))
                        .is_some_and(|n| n.contains("stairs"))
            })
            .expect("escaliers");
        assert_ne!(
            BLOCK_TABLE.block(stairs.state, Rotation::None, false),
            BLOCK_TABLE.block(stairs.state, Rotation::Clockwise90, false)
        );
    }

    #[test]
    fn every_template_parses() {
        let mut n = 0;
        let mut stack = vec![&TEMPLATES];
        while let Some(dir) = stack.pop() {
            stack.extend(dir.dirs());
            for f in dir.files() {
                if f.path().extension().is_some_and(|e| e == "nbt") {
                    assert!(parse(f.contents()).is_some(), "{:?}", f.path());
                    n += 1;
                }
            }
        }
        assert!(n > 400, "{n} gabarits");
    }
}
