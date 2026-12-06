//! Assemblage par blocs puzzle (jigsaw) de Bedrock, commun aux structures faites de pools de gabarits
//! (villages, puis cités antiques, ruines de sentier, chambres d'épreuves, bastions).
//!
//! Algorithme relevé dans BDS 1.26.52.3 (Linux, adresses de l'image) :
//!
//! - pièces d'un départ (`JigsawPlacement::addPieces`, 0xd3b36d0) : la pièce de départ est descendue pour que
//!   sa couche inférieure soit à la hauteur du centre de sa boîte moins un, puis elle est développée ;
//! - développement d'une pièce (0xd3b3cb0), en profondeur d'abord, tant que sa profondeur ne dépasse pas la
//!   profondeur maximale : ses blocs puzzle sont mélangés, puis chacun essaie son pool (sauf à la profondeur
//!   maximale), et son pool de repli si le pool n'a rien posé ;
//! - essai d'un pool (0xd3b4120) : indices du pool mélangés (les poids sont des doublons), puis pour chaque
//!   élément les quatre rotations mélangées, puis les blocs puzzle de l'élément (mélangés s'il y en a plusieurs) ;
//!   le premier qui se raccorde et ne chevauche rien est gardé, et développé aussitôt.
//!
//! Les mélanges tirent dans le générateur du départ (`Random::nextInt` de Bedrock, MT19937) : Fisher-Yates
//! « en avant » (`j = tirage % (i + 1)` pour `i` de 1 à n - 1, échange si `j != i`), et pour les rotations
//! trois tirages sur `[90°, 180°, 270°, 0°]` (0xd3b3520).
//!
//! Le chevauchement ne regarde que x et z : une pièce posée hors de la boîte de sa pièce mère ne doit toucher
//! aucune pièce déjà posée ; une pièce posée dans la boîte de sa mère (rue qui part du centre d'une place) doit
//! y tenir entière et ne toucher aucune autre pièce posée dans cette boîte.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use serde_json::Value;

use super::canvas::Canvas;
use super::place::{fill_loot, world_pos};
use super::template::{self, Facing, Rotation, Template, BLOCK_TABLE};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Boîte englobante, bornes comprises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BoundingBox {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
}

impl BoundingBox {
    pub fn contains(&self, (x, y, z): (i32, i32, i32)) -> bool {
        (self.x0..=self.x1).contains(&x)
            && (self.y0..=self.y1).contains(&y)
            && (self.z0..=self.z1).contains(&z)
    }

    /// Les deux boîtes se touchent-elles en x et z (bornes comprises) ?
    pub fn overlaps_xz(&self, o: &BoundingBox) -> bool {
        !(self.x1 < o.x0 || o.x1 < self.x0 || self.z1 < o.z0 || o.z1 < self.z0)
    }

    /// La boîte tient-elle dans `o` en x et z ?
    fn inside_xz(&self, o: &BoundingBox) -> bool {
        o.x0 <= self.x0 && self.x1 <= o.x1 && o.z0 <= self.z0 && self.z1 <= o.z1
    }

    /// La boîte contient-elle `o` entière (bornes comprises) ?
    pub fn contains_box(&self, o: &BoundingBox) -> bool {
        self.x0 <= o.x0
            && o.x1 <= self.x1
            && self.y0 <= o.y0
            && o.y1 <= self.y1
            && self.z0 <= o.z0
            && o.z1 <= self.z1
    }

    /// Les deux boîtes se touchent-elles sur les trois axes (bornes comprises) ?
    pub fn intersects(&self, o: &BoundingBox) -> bool {
        !(self.x1 < o.x0
            || o.x1 < self.x0
            || self.y1 < o.y0
            || o.y1 < self.y0
            || self.z1 < o.z0
            || o.z1 < self.z0)
    }

    /// La boîte touche-t-elle la colonne du chunk `(cx, cz)` ?
    pub fn touches_chunk(&self, cx: i32, cz: i32) -> bool {
        let (x0, z0) = (cx * 16, cz * 16);
        self.x0 <= x0 + 15 && self.x1 >= x0 && self.z0 <= z0 + 15 && self.z1 >= z0
    }

    /// La boîte touche-t-elle le chunk ou la bande d'un bloc qui l'entoure (voisins de ses blocs) ?
    pub fn near_chunk(&self, cx: i32, cz: i32) -> bool {
        let (x0, z0) = (cx * 16, cz * 16);
        self.x0 <= x0 + 16 && self.x1 >= x0 - 1 && self.z0 <= z0 + 16 && self.z1 >= z0 - 1
    }

    /// Centre en x et z, arrondi comme BDS (`x0 + (x1 - x0 + 1) / 2`).
    pub fn center_xz(&self) -> (i32, i32) {
        (
            self.x0 + (self.x1 - self.x0 + 1) / 2,
            self.z0 + (self.z1 - self.z0 + 1) / 2,
        )
    }

    pub(super) fn shift_y(&mut self, dy: i32) {
        self.y0 += dy;
        self.y1 += dy;
    }
}

/// Blocs testés par un prédicat de règle.
#[derive(Debug, Clone)]
pub(super) enum BlockMatch {
    /// Type de bloc, tous ses états (`BlockMatch`, `BlockMatchRandom`).
    Block(String),
    /// État exact parmi des états par défaut (`TrueIfFound`, 0xd333750 : ensemble de `Block*`).
    In(Vec<u32>),
    /// Tout état hors d'une liste d'états par défaut (`AlwaysTrueExcept`, 0xd333da0).
    NotIn(Vec<u32>),
}

/// Prédicat d'une règle de processeur : blocs testés, avec une probabilité.
#[derive(Debug, Clone)]
pub(super) struct BlockPredicate {
    pub blocks: BlockMatch,
    pub probability: Option<f32>,
}

impl BlockPredicate {
    /// Le bloc `id` est-il de ceux du prédicat (sans tirage) ?
    pub fn matches(&self, id: u32) -> bool {
        match &self.blocks {
            BlockMatch::Block(name) => BLOCKS.name_for(id) == Some(name.as_str()),
            BlockMatch::In(list) => list.contains(&id),
            BlockMatch::NotIn(list) => !list.contains(&id),
        }
    }

    /// Test de BDS : `BlockMatch` compare le type (0xd334240) ; `BlockMatchRandom` (0xd334670) ne tire
    /// `nextFloat < p` que si le type correspond, et pas du tout pour `p >= 1` (0x49cab20). `TrueIfFound` et
    /// `AlwaysTrueExcept` tirent `nextFloat <= p` (0x49cab60), sauf pour `p >= 1`.
    fn test(&self, id: u32, rng: &mut BedrockRandom) -> bool {
        if !self.matches(id) {
            return false;
        }
        let strict = matches!(self.blocks, BlockMatch::Block(_));
        match self.probability {
            None => true,
            Some(p) if p >= 1.0 => true,
            Some(p) if strict && p <= 0.0 => false,
            Some(p) if !strict && p <= -f32::EPSILON => false,
            Some(p) if strict => rng.next_float() < p,
            Some(p) => rng.next_float() <= p,
        }
    }
}

/// Test de position d'une règle (`AxisAlignedPosRuleTest`, vtable 0xf460910, test 0xd334bc0), employé par
/// une seule liste de BDS (`bastion_treasure_room_highrampart`). Le tirage `nextFloat` est toujours fait ; la
/// probabilité va de `min_chance` à `max_chance` entre `min_dist` et `max_dist` blocs du point de référence le
/// long de l'axe, bornée. BDS compare l'étendue `max_dist - min_dist`, et non la distance, aux deux bornes :
/// pour 0 à 100 blocs, la règle passe dès que le tirage est sous `max_chance`, à toute distance.
#[derive(Debug, Clone)]
pub(super) struct AxisAlignedPos {
    pub min_chance: f32,
    pub max_chance: f32,
    pub min_dist: i32,
    pub max_dist: i32,
    /// 0 pour x, 1 pour y, 2 pour z.
    pub axis: usize,
}

impl AxisAlignedPos {
    fn test(
        &self,
        at: (i32, i32, i32),
        reference: (i32, i32, i32),
        rng: &mut BedrockRandom,
    ) -> bool {
        let d = [at.0 - reference.0, at.1 - reference.1, at.2 - reference.2];
        let dist = d[self.axis].abs();
        let f = rng.next_float();
        let range = self.max_dist - self.min_dist;
        if range == 0 {
            return false;
        }
        let r = range as f32;
        if self.min_chance >= f && self.min_dist as f32 >= r {
            return true;
        }
        if self.max_chance >= f && r >= self.max_dist as f32 {
            return true;
        }
        let t = (dist - self.min_dist) as f32 / r * (self.max_chance - self.min_chance)
            + self.min_chance;
        let t = if self.max_chance < t {
            self.max_chance
        } else {
            t.max(self.min_chance)
        };
        t >= f
    }
}

/// Règle d'une liste de processeurs : bloc du gabarit, bloc du monde à remplacer, test de position, bloc posé.
#[derive(Debug, Clone)]
pub(super) struct Rule {
    pub input: Option<BlockPredicate>,
    pub location: Option<BlockPredicate>,
    pub position: Option<AxisAlignedPos>,
    pub output: u32,
}

/// Bloc posé à la place de `block` (bloc du gabarit déjà tourné) sur `world` (bloc du monde en `at`), d'après
/// les règles `rules` (`LegacyStructureTemplate::placeInWorld`, 0xd3b8930) : bloc du gabarit, bloc du monde,
/// puis position par rapport à `reference`. Contrairement au `RuleProcessor` de Java, BDS ne s'arrête pas à la
/// première règle vérifiée : chaque règle teste le bloc rendu par les précédentes.
///
/// shortcut: `reference` est l'origine de la pièce (point de référence de Java) ; sans effet sur la seule
/// règle de position de BDS (voir [`AxisAlignedPos`]), à vérifier si une autre règle de position apparaît.
pub(super) fn apply_rules(
    rules: &[Rule],
    block: u32,
    world: u32,
    at: (i32, i32, i32),
    reference: (i32, i32, i32),
    rng: &mut BedrockRandom,
) -> u32 {
    let mut out = block;
    for rule in rules {
        let input = rule.input.as_ref().is_none_or(|p| p.test(out, rng));
        if input
            && rule.location.as_ref().is_none_or(|p| p.test(world, rng))
            && rule
                .position
                .as_ref()
                .is_none_or(|p| p.test(at, reference, rng))
        {
            out = rule.output;
        }
    }
    out
}

/// Projection d'un élément : posé tel quel, ou chaque colonne posée sur le terrain (`terrain_matching`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Projection {
    Rigid,
    TerrainMatching,
}

/// Contenu d'un élément de pool.
#[derive(Debug)]
pub(super) enum ElementKind {
    /// Gabarit `.nbt` (`StructurePoolElement` sur un `LegacyStructureTemplate`).
    Single(Arc<Template>),
    /// Élément de feature (arbres, tas de foin) : une case, un bloc puzzle tourné vers le bas.
    Feature(String),
    /// Élément vide (`minecraft:empty_element`, trois fois dans le décor des plaines, 0xd328790) : il n'est pas
    /// valide (0xd331b20), et l'essai du pool s'arrête quand il le tire, comme une pose réussie, sans rien poser.
    Empty,
    /// Gabarit introuvable : deux noms des villages de BDS ont une faute (`plains_acessory_1`,
    /// `taiga_lamp_post_01`). L'élément reste valide (champ 0x100, 0xd337aa0) mais n'a aucun bloc puzzle : ses
    /// trois tirages de rotations sont faits, puis l'essai passe à l'élément suivant.
    Missing,
}

/// Élément d'un pool (`StructurePoolElement`, vtable 0xf461228).
#[derive(Debug)]
pub(super) struct PoolElement {
    pub name: String,
    pub kind: ElementKind,
    pub projection: Projection,
    /// Liste de processeurs (champ 0xd0).
    pub processors: Option<String>,
    /// Pools visés remplacés (champ 0xd8, villages abandonnés).
    pub replacements: Vec<(String, String)>,
    /// Liste des créatures remplaçant celles des blocs de données (champ 0xe0, villages abandonnés).
    pub mobs: Option<String>,
    /// `single_pool_element` des structures portées de Java (chambres d'épreuves) : l'air du gabarit est posé,
    /// contrairement aux éléments « legacy » des villages.
    pub single: bool,
}

/// Bloc puzzle d'un élément posé : position dans le monde, direction tournée, pool visé après remplacement.
#[derive(Debug, Clone)]
pub(super) struct PlacedJigsaw {
    pub pos: (i32, i32, i32),
    pub facing: Facing,
    /// Face du haut tournée (format de 1.16).
    pub top: Facing,
    pub attachment: String,
    pub name: String,
    pub target: String,
    pub target_pool: String,
    pub rollable: bool,
    pub selection_priority: i32,
    pub placement_priority: i32,
    /// Indice dans [`BLOCK_TABLE`] du bloc laissé à sa place (`None` pour une feature).
    pub final_state: Option<usize>,
}

impl PoolElement {
    /// Boîte de l'élément posé en `pos` avec la rotation `rot` (vtable + 0x18).
    pub fn bounding_box(&self, pos: (i32, i32, i32), rot: Rotation) -> BoundingBox {
        match &self.kind {
            ElementKind::Single(tpl) => {
                let (ex, ez) = rot.apply(tpl.size.0 - 1, tpl.size.2 - 1);
                BoundingBox {
                    x0: pos.0.min(pos.0 + ex),
                    y0: pos.1,
                    z0: pos.2.min(pos.2 + ez),
                    x1: pos.0.max(pos.0 + ex),
                    y1: pos.1 + tpl.size.1 - 1,
                    z1: pos.2.max(pos.2 + ez),
                }
            }
            ElementKind::Feature(_) | ElementKind::Empty | ElementKind::Missing => BoundingBox {
                x0: pos.0,
                y0: pos.1,
                z0: pos.2,
                x1: pos.0,
                y1: pos.1,
                z1: pos.2,
            },
        }
    }

    /// Blocs puzzle de l'élément posé en `pos` avec la rotation `rot`, dans l'ordre du gabarit (vtable + 8).
    pub fn jigsaws(&self, pos: (i32, i32, i32), rot: Rotation) -> Vec<PlacedJigsaw> {
        match &self.kind {
            ElementKind::Single(tpl) => tpl
                .jigsaws
                .iter()
                .map(|j| {
                    let (a, b) = rot.apply(j.pos.0, j.pos.2);
                    PlacedJigsaw {
                        pos: (pos.0 + a, pos.1 + j.pos.1, pos.2 + b),
                        facing: rot.direction(j.facing),
                        top: rot.direction(j.top),
                        attachment: j.attachment.clone(),
                        name: j.name.clone(),
                        target: j.target.clone(),
                        target_pool: self.replaced(&j.target_pool),
                        rollable: j.rollable,
                        selection_priority: j.selection_priority,
                        placement_priority: j.placement_priority,
                        final_state: Some(j.final_state),
                    }
                })
                .collect(),
            // `FeaturePoolElement` : un bloc puzzle `minecraft:bottom` tourné vers le bas, sans pool.
            ElementKind::Feature(_) => vec![PlacedJigsaw {
                pos,
                facing: Facing::Down,
                top: Facing::North,
                attachment: "minecraft:bottom".to_string(),
                name: "minecraft:bottom".to_string(),
                target: "minecraft:empty".to_string(),
                target_pool: "minecraft:empty".to_string(),
                rollable: false,
                selection_priority: 0,
                placement_priority: 0,
                final_state: None,
            }],
            ElementKind::Empty | ElementKind::Missing => Vec::new(),
        }
    }

    fn replaced(&self, pool: &str) -> String {
        self.replacements
            .iter()
            .find(|(from, _)| from == pool)
            .map_or(pool, |(_, to)| to.as_str())
            .to_string()
    }
}

/// Pool de gabarits (`StructureTemplatePool`) : éléments répétés selon leur poids, pool de repli.
#[derive(Debug)]
pub(super) struct Pool {
    pub elements: Vec<Arc<PoolElement>>,
    pub fallback: Option<String>,
}

/// Alias de pool d'une structure portée de Java (`pool_aliases`, `PoolAliasBinding`) : un pool visé par un bloc
/// puzzle est remplacé par une cible tirée une fois par structure.
#[derive(Debug)]
pub(super) enum AliasBinding {
    Direct {
        alias: String,
        target: String,
    },
    Random {
        alias: String,
        targets: Vec<(String, i32)>,
    },
    RandomGroup {
        groups: Vec<(Vec<AliasBinding>, i32)>,
    },
}

impl AliasBinding {
    fn parse(v: &Value) -> Self {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        match v["type"].as_str() {
            Some("random") => Self::Random {
                alias: text("alias"),
                targets: v["targets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| (str_at(t, 0), t[1].as_i64().unwrap_or(1) as i32))
                    .collect(),
            },
            Some("random_group") => Self::RandomGroup {
                groups: v["groups"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|g| {
                        let list = g[0].as_array().unwrap().iter().map(Self::parse).collect();
                        (list, g[1].as_i64().unwrap_or(1) as i32)
                    })
                    .collect(),
            },
            _ => Self::Direct {
                alias: text("alias"),
                target: text("target"),
            },
        }
    }
}

/// Pools, éléments et processeurs d'une famille de structures (`data/structures/pools/*.json`).
#[derive(Debug)]
pub(super) struct JigsawData {
    pub pools: HashMap<String, Pool>,
    pub processors: HashMap<String, Vec<Rule>>,
    /// Blocs du monde qu'une liste de processeurs ne remplace pas (`protected_blocks` de Java).
    pub protected: HashMap<String, Vec<u32>>,
    /// Processeurs `capped` d'une liste, dans l'ordre : au plus `limit` blocs passés dans les règles.
    pub capped: HashMap<String, Vec<Capped>>,
    pub aliases: Vec<AliasBinding>,
}

/// Processeur `capped` (`CappedProcessor` de Java) : applique ses règles à au plus `limit` blocs de la pièce.
#[derive(Debug)]
pub(super) struct Capped {
    pub limit: usize,
    pub rules: Vec<Rule>,
}

impl JigsawData {
    /// Lit un fichier de `data/structures/pools/` : pools (`[élément, poids]` et repli), éléments (gabarit,
    /// projection, processeurs, remplacements, créatures) ou features, listes de processeurs et listes de
    /// remplacement des pools visés.
    pub fn parse(json: &str) -> Self {
        let root: Value = serde_json::from_str(json).expect("pools de puzzle valides");
        let replacements: HashMap<String, Vec<(String, String)>> = root["replacements"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let pairs = v
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|p| (str_at(p, 0), str_at(p, 1)))
                            .collect();
                        (k.clone(), pairs)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut elements: HashMap<String, Arc<PoolElement>> = HashMap::new();
        for (name, e) in root["elements"].as_object().expect("éléments") {
            let kind = if let Some(feature) = e["feature"].as_str() {
                ElementKind::Feature(feature.to_string())
            } else if e["empty"].as_bool() == Some(true) {
                ElementKind::Empty
            } else {
                let location = e["location"].as_str().expect("gabarit de l'élément");
                template::get(location).map_or(ElementKind::Missing, ElementKind::Single)
            };
            let opt = |k: &str| e[k].as_str().map(str::to_string);
            let element = PoolElement {
                name: name.clone(),
                kind,
                projection: match e["projection"].as_str() {
                    Some("terrain_matching") => Projection::TerrainMatching,
                    _ => Projection::Rigid,
                },
                processors: opt("processors"),
                replacements: opt("replacements")
                    .and_then(|r| replacements.get(&r).cloned())
                    .unwrap_or_default(),
                mobs: opt("mobs"),
                single: e["single"].as_bool() == Some(true),
            };
            elements.insert(name.clone(), Arc::new(element));
        }
        let mut pools = HashMap::new();
        for (name, p) in root["pools"].as_object().expect("pools") {
            let mut list = Vec::new();
            for entry in p["elements"].as_array().unwrap() {
                let weight = entry[1].as_u64().unwrap_or(1);
                if let Some(e) = elements.get(entry[0].as_str().unwrap_or_default()) {
                    // Les poids sont des doublons consécutifs dans la liste du pool.
                    list.extend(std::iter::repeat_n(e.clone(), weight as usize));
                }
            }
            pools.insert(
                name.clone(),
                Pool {
                    elements: list,
                    fallback: p["fallback"].as_str().map(str::to_string),
                },
            );
        }
        let mut processors = HashMap::new();
        for (name, rules) in root["processors"].as_object().expect("processeurs") {
            processors.insert(name.clone(), parse_rules(rules));
        }
        let protected = root["protected"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let blocks = v
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(|b| b.as_str())
                            .map(|b| BLOCKS.get(b))
                            .collect();
                        (k.clone(), blocks)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let aliases = root["aliases"]
            .as_array()
            .map(|a| a.iter().map(AliasBinding::parse).collect())
            .unwrap_or_default();
        let capped = root["capped"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let list = v
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|c| Capped {
                                limit: c["limit"].as_u64().unwrap_or(0) as usize,
                                rules: parse_rules(&c["rules"]),
                            })
                            .collect();
                        (k.clone(), list)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self {
            pools,
            processors,
            protected,
            capped,
            aliases,
        }
    }

    /// Pool non vide nommé `name`.
    pub fn pool(&self, name: &str) -> Option<&Pool> {
        self.pools.get(name).filter(|p| !p.elements.is_empty())
    }

    /// Règles de la liste de processeurs d'un élément.
    pub fn rules(&self, element: &PoolElement) -> &[Rule] {
        element
            .processors
            .as_ref()
            .and_then(|p| self.processors.get(p))
            .map_or(&[], Vec::as_slice)
    }
}

/// Règles d'un `RuleProcessor` : `[{input, location, output}, ...]`.
fn parse_rules(v: &Value) -> Vec<Rule> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| Rule {
            input: predicate(&r["input"]),
            location: predicate(&r["location"]),
            position: r["position"].as_object().map(|p| AxisAlignedPos {
                min_chance: p["min_chance"].as_f64().unwrap_or(0.0) as f32,
                max_chance: p["max_chance"].as_f64().unwrap_or(0.0) as f32,
                min_dist: p["min_dist"].as_i64().unwrap_or(0) as i32,
                max_dist: p["max_dist"].as_i64().unwrap_or(0) as i32,
                axis: match p["axis"].as_str() {
                    Some("x") => 0,
                    Some("z") => 2,
                    _ => 1,
                },
            }),
            output: resolve_output(r["output"].as_str().unwrap()),
        })
        .collect()
}

fn str_at(v: &Value, i: usize) -> String {
    v[i].as_str().unwrap_or_default().to_string()
}

/// Prédicat `{block, probability}`, `{in: [...], probability}` ou `{not_in: [...], probability}`.
fn predicate(v: &Value) -> Option<BlockPredicate> {
    let states = |list: &Value| -> Vec<u32> {
        list.as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(|b| BLOCKS.get(b))
            .collect()
    };
    let blocks = if let Some(block) = v["block"].as_str() {
        BlockMatch::Block(block.to_string())
    } else if v["in"].is_array() {
        BlockMatch::In(states(&v["in"]))
    } else if v["not_in"].is_array() {
        BlockMatch::NotIn(states(&v["not_in"]))
    } else {
        return None;
    };
    Some(BlockPredicate {
        blocks,
        probability: v["probability"].as_f64().map(|p| p as f32),
    })
}

/// Bloc posé par une règle : état par défaut du bloc, avec les états écrits entre crochets
/// (`minecraft:potatoes[growth=7]`).
fn resolve_output(spec: &str) -> u32 {
    let (name, states) = match spec.split_once('[') {
        Some((n, s)) => (n, s.trim_end_matches(']')),
        None => (spec, ""),
    };
    let base = BLOCKS.get(name);
    let changes: Vec<(&str, &str)> = states
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .collect();
    if changes.is_empty() {
        return base;
    }
    block_state_lookup::with_states(base, &changes).unwrap_or(base)
}

/// Pools des villages (`data/structures/pools/village.json`).
pub(super) static VILLAGE: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(template::data_file("pools/village.json").expect("pools des villages"))
});

/// Pièce posée par l'assemblage (`PoolElementStructurePiece`).
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub element: Arc<PoolElement>,
    /// Origine du gabarit.
    pub pos: (i32, i32, i32),
    pub rot: Rotation,
    pub bb: BoundingBox,
    pub depth: i32,
    /// Hauteur du sol de la pièce au-dessus de `bb.y0`, pour l'adaptation du terrain : 1 pour le départ
    /// (0xd3b370d), la hauteur dans la pièce de son bloc puzzle raccordé à la mère pour les autres (0xd3b49d3).
    pub ground_delta: i32,
}

impl Piece {
    pub(super) fn new(
        element: Arc<PoolElement>,
        pos: (i32, i32, i32),
        rot: Rotation,
        depth: i32,
    ) -> Self {
        let bb = element.bounding_box(pos, rot);
        Self {
            element,
            pos,
            rot,
            bb,
            depth,
            ground_delta: 1,
        }
    }

    pub(super) fn shift_y(&mut self, dy: i32) {
        self.pos.1 += dy;
        self.bb.shift_y(dy);
    }
}

/// Mélange de Fisher-Yates « en avant » des mélanges de l'assemblage.
pub(super) fn shuffle<T>(items: &mut [T], rng: &mut BedrockRandom) {
    for i in 1..items.len() {
        let j = (rng.next_u32() % (i as u32 + 1)) as usize;
        if j != i {
            items.swap(i, j);
        }
    }
}

/// Quatre rotations mélangées (0xd3b3520).
pub(super) fn shuffled_rotations(rng: &mut BedrockRandom) -> [Rotation; 4] {
    let mut r = [1usize, 2, 3, 0];
    if rng.next_u32() & 1 == 0 {
        r.swap(0, 1);
    }
    let k = (rng.next_u32() % 3) as usize;
    if k != 2 {
        r.swap(2, k);
    }
    let k = (rng.next_u32() & 3) as usize;
    if k != 3 {
        r.swap(3, k);
    }
    r.map(Rotation::from_quarters)
}

/// Assemblage en cours : pièces posées, générateur du départ, hauteur du terrain.
struct Assembly<'a, H: FnMut(i32, i32) -> i32> {
    data: &'a JigsawData,
    rng: &'a mut BedrockRandom,
    /// Hauteur de pose d'une pièce en `(x, z)` (vtable + 0x70 de la pièce).
    height: H,
    max_depth: i32,
    pieces: Vec<Piece>,
}

impl<H: FnMut(i32, i32) -> i32> Assembly<'_, H> {
    /// Développe la pièce `index` (0xd3b3cb0).
    fn expand(&mut self, index: usize) {
        let parent = self.pieces[index].clone();
        if parent.depth > self.max_depth {
            return;
        }
        let mut jigsaws = parent.element.jigsaws(parent.pos, parent.rot);
        shuffle(&mut jigsaws, self.rng);
        // Boîtes des pièces posées dans celle de la mère.
        let mut inner: Vec<BoundingBox> = Vec::new();
        for jigsaw in &jigsaws {
            let data = self.data;
            let Some(pool) = data.pool(&jigsaw.target_pool) else {
                continue;
            };
            let fallback = pool.fallback.as_deref().and_then(|f| data.pool(f));
            let (dx, dy, dz) = jigsaw.facing.offset();
            let target = (jigsaw.pos.0 + dx, jigsaw.pos.1 + dy, jigsaw.pos.2 + dz);
            // À la profondeur maximale, seul le repli est essayé.
            let placed = parent.depth != self.max_depth
                && self.try_place(&parent, jigsaw, target, &mut inner, pool);
            if !placed {
                if let Some(fallback) = fallback {
                    self.try_place(&parent, jigsaw, target, &mut inner, fallback);
                }
            }
        }
    }

    /// Essaie de raccorder au bloc puzzle `jigsaw` de `parent` une pièce du pool `pool` (0xd3b4120) ; rend
    /// vrai si une pièce est posée.
    fn try_place(
        &mut self,
        parent: &Piece,
        jigsaw: &PlacedJigsaw,
        target: (i32, i32, i32),
        inner: &mut Vec<BoundingBox>,
        pool: &Pool,
    ) -> bool {
        let inside = parent.bb.contains(target);
        let height = (self.height)(jigsaw.pos.0, jigsaw.pos.2);
        let mut order: Vec<usize> = (0..pool.elements.len()).collect();
        shuffle(&mut order, self.rng);
        let step = match jigsaw.facing {
            Facing::Down => -1,
            Facing::Up => 1,
            _ => 0,
        };
        for i in order {
            let element = &pool.elements[i];
            // Élément vide : BDS rend « posé » sans rien poser.
            if matches!(element.kind, ElementKind::Empty) {
                return true;
            }
            for rot in shuffled_rotations(self.rng) {
                let mut candidates = element.jigsaws((0, 0, 0), rot);
                if candidates.len() > 1 {
                    shuffle(&mut candidates, self.rng);
                }
                for cj in &candidates {
                    if cj.attachment != jigsaw.attachment || cj.facing != jigsaw.facing.opposite() {
                        continue;
                    }
                    let rigid = parent.element.projection == Projection::Rigid
                        && element.projection == Projection::Rigid;
                    let base = if rigid { parent.bb.y0 } else { height - 1 };
                    let y0 = jigsaw.pos.1 - parent.bb.y0 - cj.pos.1 + base + step;
                    let origin = (
                        target.0 - cj.pos.0,
                        target.1 - cj.pos.1,
                        target.2 - cj.pos.2,
                    );
                    let mut piece = Piece::new(element.clone(), origin, rot, parent.depth + 1);
                    piece.shift_y(y0 - piece.bb.y0);
                    piece.ground_delta = cj.pos.1;
                    let fits = if inside {
                        piece.bb.inside_xz(&parent.bb)
                            && !inner.iter().any(|b| b.overlaps_xz(&piece.bb))
                    } else {
                        !self.pieces.iter().any(|p| p.bb.overlaps_xz(&piece.bb))
                    };
                    if !fits {
                        continue;
                    }
                    if inside {
                        inner.push(piece.bb);
                    }
                    self.pieces.push(piece);
                    let index = self.pieces.len() - 1;
                    self.expand(index);
                    return true;
                }
            }
        }
        false
    }
}

/// Pièces d'un départ : l'élément `start` posé en `pos` avec la rotation `rot`, descendu à la hauteur du
/// centre de sa boîte moins un, puis développé jusqu'à `max_depth` (0xd3b36d0). `height` donne la hauteur de
/// pose d'une pièce dans une colonne.
pub(super) fn assemble(
    data: &JigsawData,
    start: Arc<PoolElement>,
    pos: (i32, i32, i32),
    rot: Rotation,
    max_depth: i32,
    rng: &mut BedrockRandom,
    mut height: impl FnMut(i32, i32) -> i32,
) -> Vec<Piece> {
    let mut piece = Piece::new(start, pos, rot, 0);
    let (x, z) = piece.bb.center_xz();
    let y = height(x, z);
    piece.shift_y(y - 1 - piece.bb.y0);
    let mut assembly = Assembly {
        data,
        rng,
        height,
        max_depth,
        pieces: vec![piece],
    };
    assembly.expand(0);
    assembly.pieces
}

/// Position d'une entité de gabarit dans la pièce tournée de `rot`, relative à l'origine de la pièce. Elle
/// tourne comme les blocs : la case `x` va en `-x`, donc le point `x` en `1 - x` (`StructureTemplate.transform`
/// de Java, pivot à l'origine). Sans le décalage d'un bloc, la créature d'une pièce tournée tombait dans la case
/// voisine, hors du chunk qui la pose quand la pièce touche son bord : une brute manquait au bastion du trésor
/// relevé.
fn entity_offset(rot: Rotation, x: f32, z: f32) -> (f32, f32) {
    match rot {
        Rotation::None => (x, z),
        Rotation::Clockwise90 => (1.0 - z, x),
        Rotation::Clockwise180 => (1.0 - x, 1.0 - z),
        Rotation::CounterClockwise90 => (z, 1.0 - x),
    }
}

/// Pose dans le chunk du `canvas` la part de l'élément de gabarit de `piece`
/// (`StructurePoolElement::place`, 0xd337f90, pour un gabarit au format Java) et rend ses blocs de données
/// (position dans le monde, texte).
///
/// D'abord les blocs puzzle du chunk, remplacés par leur état final passé dans les règles de l'élément, chacun
/// avec un générateur neuf semé par `chunk_seed` (0xd33a770). Puis le gabarit
/// (`LegacyStructureTemplate::placeInWorld`, 0xd3b7a10) : un générateur semé par `chunk_seed` (graine du
/// générateur du chunk, champ « seed » des réglages) sert aux règles, dans l'ordre des blocs du fichier ; un
/// bloc hors du chunk ne tire rien. Projection `terrain_matching` : chaque bloc est posé à sa hauteur dans le
/// gabarit plus la hauteur de sa colonne moins un, colonne lue sur la grille au moment de le poser.
///
/// Chaque coffre posé dans le chunk tire sa graine de butin (`LootTableSeed`) dans `rng`, après le test de la
/// boîte du chunk (0xd3b7a10) : un coffre hors du chunk ne tire rien. Relevé sur les 11 coffres d'un bastion.
pub(super) fn place_element(
    canvas: &mut Canvas,
    data: &JigsawData,
    piece: &Piece,
    chunk_seed: u32,
    rng: &mut BedrockRandom,
) -> Vec<((i32, i32, i32), String)> {
    let ElementKind::Single(tpl) = &piece.element.kind else {
        // shortcut: les éléments de feature (arbres, tas de foin, cactus des villages) ne sont pas posés, à
        // reprendre avec les features de Bedrock (`minecraft:hay_pile_feature`…).
        return Vec::new();
    };
    let rules = data.rules(&piece.element);
    let terrain = piece.element.projection == Projection::TerrainMatching;
    let rot = piece.rot;
    // Position dans le monde d'une case locale, `None` hors du chunk.
    let at = |canvas: &Canvas, local: (i32, i32, i32)| -> Option<(i32, i32, i32)> {
        let (x, y, z) = world_pos(piece.pos, rot, local);
        if !canvas.contains(x, z) {
            return None;
        }
        let y = if terrain {
            local.1 + canvas.column_height(x, z)? - 1
        } else {
            y
        };
        canvas.get(x, y, z).map(|_| (x, y, z))
    };
    for j in &tpl.jigsaws {
        let Some((x, y, z)) = at(canvas, j.pos) else {
            continue;
        };
        let block = BLOCK_TABLE.block(j.final_state, rot, false);
        let world = canvas.get(x, y, z).unwrap_or(BLOCKS.air);
        let mut local_rng = BedrockRandom::new(chunk_seed);
        let block = apply_rules(rules, block, world, (x, y, z), piece.pos, &mut local_rng);
        canvas.set(x, y, z, block);
    }
    let mut local_rng = BedrockRandom::new(chunk_seed);
    for b in &tpl.blocks {
        let id = BLOCK_TABLE.block(b.state, rot, false);
        let Some((x, y, z)) = at(canvas, b.pos) else {
            continue;
        };
        let world = canvas.get(x, y, z).unwrap_or(BLOCKS.air);
        let id = apply_rules(rules, id, world, (x, y, z), piece.pos, &mut local_rng);
        canvas.set(x, y, z, id);
        if BLOCKS.name_for(id) == Some("minecraft:chest") {
            let seed = rng.next_int_unbounded() as u32;
            let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y, z]);
            if let Some(table) = &b.loot_table {
                fill_loot(&mut be, table, seed);
            }
            canvas.add_block_entity(be);
        }
        // Générateur de monstres du gabarit (cubes de magma de la salle du trésor des bastions).
        if BLOCKS.name_for(id) == Some("minecraft:mob_spawner") {
            if let Some(entity) = b.nbt.as_ref().and_then(spawner_entity) {
                canvas.add_block_entity(BlockEntity::new_spawner([x, y, z], &entity));
            }
        }
    }
    // Entités des gabarits `.mcstructure` (créatures des bastions), tournées avec la pièce.
    for e in &tpl.entities {
        let (dx, dz) = entity_offset(rot, e.pos[0], e.pos[2]);
        canvas.add_template_mob(
            &e.identifier,
            None,
            [
                piece.pos.0 as f32 + dx,
                piece.pos.1 as f32 + e.pos[1],
                piece.pos.2 as f32 + dz,
            ],
        );
    }
    tpl.markers
        .iter()
        .filter_map(|m| at(canvas, m.pos).map(|p| (p, m.metadata.clone())))
        .collect()
}

/// Entité d'un générateur de monstres de gabarit Java : `SpawnData.id` (format d'avant 1.18) ou
/// `SpawnData.entity.id`.
fn spawner_entity(nbt: &mc_rs_nbt::tag::NbtCompound) -> Option<String> {
    use mc_rs_nbt::tag::NbtTag;
    let Some(NbtTag::Compound(data)) = nbt.get("SpawnData") else {
        return None;
    };
    let data = match data.get("entity") {
        Some(NbtTag::Compound(e)) => e,
        _ => data,
    };
    match data.get("id") {
        Some(NbtTag::String(id)) => Some(id.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une entité reste dans la case de son bloc une fois la pièce tournée.
    #[test]
    fn entities_turn_with_their_cell() {
        for rot in [
            Rotation::None,
            Rotation::Clockwise90,
            Rotation::Clockwise180,
            Rotation::CounterClockwise90,
        ] {
            for (cx, cz) in [(0, 0), (2, 5), (7, 1)] {
                let (x, z) = entity_offset(rot, cx as f32 + 0.3, cz as f32 + 0.6);
                let (a, b) = rot.apply(cx, cz);
                assert_eq!((x.floor() as i32, z.floor() as i32), (a, b), "{rot:?}");
            }
        }
    }

    #[test]
    fn village_pools_load() {
        let data = &*VILLAGE;
        let centres = data.pool("minecraft:village/plains/town_centers").unwrap();
        assert_eq!(centres.elements.len(), 4);
        // Poids en doublons consécutifs : 4, 4, 7… pour les rues des plaines.
        let streets = data.pool("minecraft:village/plains/streets").unwrap();
        assert_eq!(
            streets.fallback.as_deref(),
            Some("minecraft:village/plains/terminators")
        );
        assert_eq!(streets.elements[0].name, "minecraft:plains_corner_1");
        assert_eq!(streets.elements[1].name, "minecraft:plains_corner_1");
        // Décor des plaines : lampadaire ×2, arbre, foin, puis l'élément vide ×3 (0xd328790).
        let decor = data.pool("minecraft:village/plains/decor").unwrap();
        assert_eq!(decor.elements.len(), 7);
        assert!(decor.elements[4..]
            .iter()
            .all(|e| matches!(e.kind, ElementKind::Empty)));
        // Chaque gabarit a été chargé, sauf les deux noms fautifs de BDS.
        let missing: Vec<&str> = data
            .pools
            .values()
            .flat_map(|p| &p.elements)
            .filter(|e| matches!(e.kind, ElementKind::Missing))
            .map(|e| e.name.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(
            missing,
            ["minecraft:plains_acessory_1", "minecraft:taiga_lamp"]
        );
    }

    #[test]
    fn rules_chain_like_bds() {
        let data = &*VILLAGE;
        let rules = &data.processors["minecraft:wheat_potato_farm"];
        let carrots = BLOCKS.get("minecraft:carrots");
        let mut rng = BedrockRandom::new(1);
        let out = apply_rules(rules, carrots, BLOCKS.air, (0, 0, 0), (0, 0, 0), &mut rng);
        assert_eq!(BLOCKS.name_for(out), Some("minecraft:potatoes"));
        assert_eq!(block_state_lookup::state_int(out, "growth"), Some(7));
        let campfire = &data.processors["minecraft:abandoned_taiga_decay"];
        let lit = BLOCKS.get("minecraft:campfire");
        let out = apply_rules(campfire, lit, BLOCKS.air, (0, 0, 0), (0, 0, 0), &mut rng);
        assert_eq!(BLOCKS.name_for(out), Some("minecraft:campfire"));
        assert_eq!(block_state_lookup::state_int(out, "extinguished"), Some(1));
    }

    #[test]
    fn rotations_shuffle_is_a_permutation() {
        let mut rng = BedrockRandom::new(42);
        for _ in 0..50 {
            let mut q: Vec<usize> = shuffled_rotations(&mut rng)
                .iter()
                .map(|r| r.quarters())
                .collect();
            q.sort();
            assert_eq!(q, vec![0, 1, 2, 3]);
        }
    }
}
