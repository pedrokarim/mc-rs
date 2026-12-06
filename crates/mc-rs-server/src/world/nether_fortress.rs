//! Forteresses du Nether de BDS 1.26.52.3 (Linux) : placement, `/locate structure fortress`, création des
//! pièces, puis pose dans un chunk ([`super::nether_fortress_pieces`]).
//!
//! Placement (`NetherFortressFeature::isFeatureChunk`, 0x4fd0b70, commun avec les vestiges de bastion) :
//! grille de régions de 30 chunks, écart 4, sel 30084232, deux tirages `nextInt(26)` d'un MT19937 semé par la
//! région. Un test de biome suit (0x38 de la source de biomes, liste de la structure) : les forteresses
//! apparaissent dans les cinq biomes du Nether, il ne refuse rien. Le même générateur tire ensuite
//! `nextInt(6)` : sous 2, la région porte une forteresse, sinon un bastion. Relevé : les 17 forteresses et les
//! 34 bastions rendus par `/locate` de BDS autour de la graine de référence.
//!
//! Création (0x4e4ffb0) : le générateur du test continue. La pièce de départ (une croisée de ponts de 19 × 10
//! × 19) prend `nextInt(4)` pour orientation, au coin (16 cx + 2, 64, 16 cz + 2). Chaque pièce ajoute ses
//! voisines (`generateChildForward/Left/Right`, 0x4e535c0, 0x4e513b0, 0x4e536e0), puis BDS retire au hasard
//! (`nextInt(taille)`) la prochaine pièce de la liste d'attente, jusqu'à la vider. `generateAndAddPiece`
//! (0x4e513b0) suit `NetherBridgePieces` de Java 1.12 : poids des ponts (30, 10, 10, 10, 5, 5) et des
//! couloirs (25, 15, 5, 5, 10, 7, 5), cinq essais au plus, une pièce refusée (hauteur, collision) laisse
//! essayer les poids suivants, 30 niveaux et 112 blocs du départ au plus. Une différence avec Java : la pièce
//! de fin posée au-delà des 112 blocs est ajoutée à la forteresse. Enfin la forteresse est montée ou
//! descendue d'un bloc tiré entre le niveau de la mer + 16 et + 38 (48 et 70).
//!
//! Pose (`NetherGenerator::postProcess`, 0x5164a10, puis 0xc970f80) : les structures passent avant la
//! décoration ; pour chacune, le générateur est resemé par la graine du chunk ([`ChunkSeeds`]), puis chaque
//! pièce qui touche le chunk y est posée.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::dimension_grid::DimGrid;
use crate::block_entities::BlockEntity;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::structures::placement::Spread;

/// Grille du complexe du Nether (forteresses et bastions).
const SPREAD: Spread = Spread {
    spacing: 30,
    separation: 4,
    salt: 30_084_232,
    triangular: false,
    java: false,
};

/// Distance au départ, en blocs, au-delà de laquelle une branche se termine.
const MAX_DISTANCE: i32 = 112;
/// Rayon en chunks au-delà duquel aucune pièce ne peut tomber (112 blocs plus la plus grande pièce).
const REACH: i32 = 9;
/// Anneaux de régions parcourus par `/locate`.
const LOCATE_MAX_RING: i32 = 8;

/// Boîte d'une pièce, coins compris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Bounds {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
}

impl Bounds {
    /// `BoundingBox::orientBox` : boîte de `size` décalée de `off` depuis `(x, y, z)` pour l'orientation.
    fn orient(
        (x, y, z): (i32, i32, i32),
        off: (i32, i32, i32),
        size: (i32, i32, i32),
        o: u8,
    ) -> Self {
        let (ox, oy, oz) = off;
        let (sx, sy, sz) = size;
        let (y0, y1) = (y + oy, y + oy + sy - 1);
        match o {
            0 => Self {
                x0: x + ox,
                y0,
                z0: z + oz,
                x1: x + ox + sx - 1,
                y1,
                z1: z + oz + sz - 1,
            },
            1 => Self {
                x0: x - sz + 1 + oz,
                y0,
                z0: z + ox,
                x1: x + oz,
                y1,
                z1: z + ox + sx - 1,
            },
            2 => Self {
                x0: x + ox,
                y0,
                z0: z - sz + 1 + oz,
                x1: x + ox + sx - 1,
                y1,
                z1: z + oz,
            },
            _ => Self {
                x0: x + oz,
                y0,
                z0: z + ox,
                x1: x + oz + sz - 1,
                y1,
                z1: z + ox + sx - 1,
            },
        }
    }

    fn intersects(&self, o: &Self) -> bool {
        self.x1 >= o.x0
            && self.x0 <= o.x1
            && self.z1 >= o.z0
            && self.z0 <= o.z1
            && self.y1 >= o.y0
            && self.y0 <= o.y1
    }

    fn encapsulate(&mut self, o: &Self) {
        self.x0 = self.x0.min(o.x0);
        self.y0 = self.y0.min(o.y0);
        self.z0 = self.z0.min(o.z0);
        self.x1 = self.x1.max(o.x1);
        self.y1 = self.y1.max(o.y1);
        self.z1 = self.z1.max(o.z1);
    }

    fn touches_chunk(&self, cx: i32, cz: i32) -> bool {
        self.x0 >> 4 <= cx && cx <= self.x1 >> 4 && self.z0 >> 4 <= cz && cz <= self.z1 >> 4
    }
}

/// Type d'une pièce, avec ce que son constructeur tire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Pièce de départ (`NBStartPiece`) : une croisée de ponts.
    Start,
    BridgeStraight,
    /// Bout de pont effondré ; `seed` vient d'un `nextInt()` à la création.
    BridgeEndFiller {
        seed: u32,
    },
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    MonsterThrone,
    CastleEntrance,
    CastleSmallCorridor,
    CastleSmallCorridorCrossing,
    /// `chest` : `nextInt(3) == 0` à la création.
    CastleSmallCorridorRightTurn {
        chest: bool,
    },
    CastleSmallCorridorLeftTurn {
        chest: bool,
    },
    CastleCorridorStairs,
    CastleCorridorTBalcony,
    CastleStalkRoom,
}

/// Pièce placée : type, boîte, orientation (0 sud, 1 ouest, 2 nord, 3 est), profondeur dans l'arbre.
#[derive(Debug, Clone, Copy)]
pub(super) struct Piece {
    pub kind: Kind,
    pub bounds: Bounds,
    pub orientation: u8,
    depth: i32,
}

/// Pièces tirées par poids. L'ordre est celui des tables de BDS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeightKind {
    BridgeStraight,
    BridgeCrossing,
    RoomCrossing,
    StairsRoom,
    MonsterThrone,
    CastleEntrance,
    CastleSmallCorridor,
    CastleSmallCorridorCrossing,
    CastleSmallCorridorRightTurn,
    CastleSmallCorridorLeftTurn,
    CastleCorridorStairs,
    CastleCorridorTBalcony,
    CastleStalkRoom,
}

impl WeightKind {
    /// Décalage et taille de la boîte (`createPiece` de chaque pièce).
    fn shape(self) -> ((i32, i32, i32), (i32, i32, i32)) {
        match self {
            Self::BridgeStraight => ((-1, -3, 0), (5, 10, 19)),
            Self::BridgeCrossing => ((-8, -3, 0), (19, 10, 19)),
            Self::RoomCrossing => ((-2, 0, 0), (7, 9, 7)),
            Self::StairsRoom => ((-2, 0, 0), (7, 11, 7)),
            Self::MonsterThrone => ((-2, 0, 0), (7, 8, 9)),
            Self::CastleEntrance | Self::CastleStalkRoom => ((-5, -3, 0), (13, 14, 13)),
            Self::CastleSmallCorridor
            | Self::CastleSmallCorridorCrossing
            | Self::CastleSmallCorridorRightTurn
            | Self::CastleSmallCorridorLeftTurn => ((-1, 0, 0), (5, 7, 5)),
            Self::CastleCorridorStairs => ((-1, -7, 0), (5, 14, 10)),
            Self::CastleCorridorTBalcony => ((-3, 0, 0), (9, 7, 9)),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Weight {
    kind: WeightKind,
    weight: i32,
    placed: i32,
    max: i32,
    allow_in_row: bool,
}

const fn weight(kind: WeightKind, weight: i32, max: i32, allow_in_row: bool) -> Weight {
    Weight {
        kind,
        weight,
        placed: 0,
        max,
        allow_in_row,
    }
}

/// Poids des ponts (0x4e4ffb0 : poids, déjà posés, maximum, profondeur minimale nulle, à la suite).
const BRIDGE_WEIGHTS: [Weight; 6] = [
    weight(WeightKind::BridgeStraight, 30, 0, true),
    weight(WeightKind::BridgeCrossing, 10, 4, false),
    weight(WeightKind::RoomCrossing, 10, 4, false),
    weight(WeightKind::StairsRoom, 10, 3, false),
    weight(WeightKind::MonsterThrone, 5, 2, false),
    weight(WeightKind::CastleEntrance, 5, 1, false),
];

/// Poids des couloirs du château.
const CASTLE_WEIGHTS: [Weight; 7] = [
    weight(WeightKind::CastleSmallCorridor, 25, 0, true),
    weight(WeightKind::CastleSmallCorridorCrossing, 15, 5, false),
    weight(WeightKind::CastleSmallCorridorRightTurn, 5, 10, false),
    weight(WeightKind::CastleSmallCorridorLeftTurn, 5, 10, false),
    weight(WeightKind::CastleCorridorStairs, 10, 3, true),
    weight(WeightKind::CastleCorridorTBalcony, 7, 2, false),
    weight(WeightKind::CastleStalkRoom, 5, 2, false),
];

/// Forteresse créée : pièces dans l'ordre de création et boîte totale.
pub(super) struct Fortress {
    pub pieces: Vec<Piece>,
    pub bounds: Bounds,
}

/// Générateur de la région `(rx, rz)` après le test, si elle porte une forteresse, avec son chunk de départ.
fn start_random(seed: u64, rx: i32, rz: i32) -> Option<((i32, i32), BedrockRandom)> {
    let ((cx, cz), mut rng) = SPREAD.bedrock_candidate_random(seed, rx, rz);
    (rng.next_int(6) < 2).then_some(((cx, cz), rng))
}

/// Chunk de départ et générateur de la région `(rx, rz)` après le test, si le tirage de la région donne un
/// vestige de bastion (`worldgen::structures::bastion`, qui teste ensuite le biome).
pub(crate) fn bastion_start(seed: u64, rx: i32, rz: i32) -> Option<((i32, i32), BedrockRandom)> {
    let ((cx, cz), mut rng) = SPREAD.bedrock_candidate_random(seed, rx, rz);
    (rng.next_int(6) >= 2).then_some(((cx, cz), rng))
}

/// Région de la grille du complexe du Nether qui contient le chunk `c` (sur un axe).
pub(crate) fn region_of(c: i32) -> i32 {
    SPREAD.region_of(c)
}

/// `/locate structure fortress` : coin nord-ouest du chunk de départ (BDS ne centre pas, contrairement aux
/// bastions). BDS rend le départ le plus proche en anneaux de chunks (écart maximal sur x ou z avec le chunk
/// de l'origine) ; à égalité, le plus petit écart en x, puis en z, comme un parcours d'anneau x d'abord.
/// Relevé : les 49 réponses de BDS depuis le centre des régions -3 à 3.
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let (ocx, ocz) = (x >> 4, z >> 4);
    let (orx, orz) = (SPREAD.region_of(ocx), SPREAD.region_of(ocz));
    // (écart maximal, dx, dz) puis coin du chunk.
    type Found = ((i32, i32, i32), (i32, i32));
    let mut best: Option<Found> = None;
    for ring in 0..=LOCATE_MAX_RING {
        // Les départs d'un anneau de régions sont à plus de (anneau - 1) × 30 chunks de l'origine.
        if best.is_some_and(|((d, _, _), _)| d < (ring - 1) * SPREAD.spacing) {
            break;
        }
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                if let Some(((cx, cz), _)) = start_random(seed, rx, rz) {
                    let (dx, dz) = (cx - ocx, cz - ocz);
                    let key = (dx.abs().max(dz.abs()), dx, dz);
                    if best.is_none_or(|(k, _)| key < k) {
                        best = Some((key, (cx * 16, cz * 16)));
                    }
                }
            }
        }
    }
    best.map(|(_, found)| found)
}

/// Construction de l'arbre des pièces.
struct Builder<'a> {
    rng: &'a mut BedrockRandom,
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    bridge: Vec<Weight>,
    castle: Vec<Weight>,
    last: Option<WeightKind>,
}

impl Builder<'_> {
    /// Ajoute les voisines de la pièce `i` (`addChildren` de chaque pièce).
    fn add_children(&mut self, i: usize) {
        let p = self.pieces[i];
        match p.kind {
            Kind::Start | Kind::BridgeCrossing => {
                self.forward(&p, 8, 3, false);
                self.left(&p, 3, 8, false);
                self.right(&p, 3, 8, false);
            }
            Kind::BridgeStraight => self.forward(&p, 1, 3, false),
            Kind::RoomCrossing => {
                self.forward(&p, 2, 0, false);
                self.left(&p, 0, 2, false);
                self.right(&p, 0, 2, false);
            }
            Kind::StairsRoom => self.right(&p, 6, 2, false),
            Kind::CastleEntrance => self.forward(&p, 5, 3, true),
            Kind::CastleSmallCorridor | Kind::CastleCorridorStairs => self.forward(&p, 1, 0, true),
            Kind::CastleSmallCorridorCrossing => {
                self.forward(&p, 1, 0, true);
                self.left(&p, 0, 1, true);
                self.right(&p, 0, 1, true);
            }
            Kind::CastleSmallCorridorRightTurn { .. } => self.right(&p, 0, 1, true),
            Kind::CastleSmallCorridorLeftTurn { .. } => self.left(&p, 0, 1, true),
            Kind::CastleCorridorTBalcony => {
                // 0x4e5cf40 : décalage 5 vers l'ouest ou le nord, 1 sinon ; un tirage par côté.
                let x_off = if matches!(p.orientation, 1 | 2) { 5 } else { 1 };
                let castle = self.rng.next_int(8) > 0;
                self.left(&p, 0, x_off, castle);
                let castle = self.rng.next_int(8) > 0;
                self.right(&p, 0, x_off, castle);
            }
            Kind::CastleStalkRoom => {
                self.forward(&p, 5, 3, true);
                self.forward(&p, 5, 11, true);
            }
            Kind::MonsterThrone | Kind::BridgeEndFiller { .. } => {}
        }
    }

    /// `generateChildForward` (0x4e535c0).
    fn forward(&mut self, p: &Piece, x_off: i32, y_off: i32, castle: bool) {
        let b = &p.bounds;
        let y = b.y0 + y_off;
        let (x, z) = match p.orientation {
            0 => (b.x0 + x_off, b.z1 + 1),
            1 => (b.x0 - 1, b.z0 + x_off),
            2 => (b.x0 + x_off, b.z0 - 1),
            _ => (b.x1 + 1, b.z0 + x_off),
        };
        self.generate_and_add((x, y, z), p.orientation, p.depth, castle);
    }

    /// `generateChildLeft` (en ligne dans les `addChildren`).
    fn left(&mut self, p: &Piece, y_off: i32, x_off: i32, castle: bool) {
        let b = &p.bounds;
        let y = b.y0 + y_off;
        match p.orientation {
            0 | 2 => self.generate_and_add((b.x0 - 1, y, b.z0 + x_off), 1, p.depth, castle),
            _ => self.generate_and_add((b.x0 + x_off, y, b.z0 - 1), 2, p.depth, castle),
        }
    }

    /// `generateChildRight` (0x4e536e0).
    fn right(&mut self, p: &Piece, y_off: i32, x_off: i32, castle: bool) {
        let b = &p.bounds;
        let y = b.y0 + y_off;
        match p.orientation {
            0 | 2 => self.generate_and_add((b.x1 + 1, y, b.z0 + x_off), 3, p.depth, castle),
            _ => self.generate_and_add((b.x0 + x_off, y, b.z1 + 1), 0, p.depth, castle),
        }
    }

    /// `generateAndAddPiece` (0x4e513b0) : la pièce créée rejoint la forteresse et la liste d'attente.
    fn generate_and_add(&mut self, pos: (i32, i32, i32), o: u8, depth: i32, castle: bool) {
        let start = self.pieces[0].bounds;
        let piece = if (pos.0 - start.x0).abs() <= MAX_DISTANCE
            && (pos.2 - start.z0).abs() <= MAX_DISTANCE
        {
            self.generate_piece(pos, o, depth + 1, castle)
        } else {
            self.end_filler(pos, o, depth)
        };
        if let Some(piece) = piece {
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    /// Tirage pondéré, cinq essais, puis une pièce de fin.
    fn generate_piece(
        &mut self,
        pos: (i32, i32, i32),
        o: u8,
        depth: i32,
        castle: bool,
    ) -> Option<Piece> {
        let weights = if castle { &self.castle } else { &self.bridge };
        let open = weights.iter().any(|w| w.max > 0 && w.placed < w.max);
        let total: i32 = weights.iter().map(|w| w.weight).sum();
        let total = if open { total } else { -1 };
        if total > 0 && depth <= 30 {
            for _ in 0..5 {
                let mut k = self.rng.next_int(total);
                let len = if castle {
                    self.castle.len()
                } else {
                    self.bridge.len()
                };
                for i in 0..len {
                    let w = if castle {
                        self.castle[i]
                    } else {
                        self.bridge[i]
                    };
                    k -= w.weight;
                    if k >= 0 {
                        continue;
                    }
                    if (w.max != 0 && w.placed >= w.max)
                        || (self.last == Some(w.kind) && !w.allow_in_row)
                    {
                        break;
                    }
                    if let Some(piece) = self.create(w.kind, pos, o, depth) {
                        let list = if castle {
                            &mut self.castle
                        } else {
                            &mut self.bridge
                        };
                        list[i].placed += 1;
                        self.last = Some(w.kind);
                        if list[i].max != 0 && list[i].placed >= list[i].max {
                            list.remove(i);
                        }
                        return Some(piece);
                    }
                }
            }
        }
        self.end_filler(pos, o, depth)
    }

    /// La boîte est-elle acceptable : au-dessus de y = 10 et sans recouvrir une pièce ?
    fn fits(&self, b: &Bounds) -> bool {
        b.y0 > 10 && !self.pieces.iter().any(|p| p.bounds.intersects(b))
    }

    /// `createPiece` d'une pièce tirée ; les tirages du constructeur suivent l'acceptation.
    fn create(
        &mut self,
        kind: WeightKind,
        pos: (i32, i32, i32),
        o: u8,
        depth: i32,
    ) -> Option<Piece> {
        let (off, size) = kind.shape();
        let bounds = Bounds::orient(pos, off, size, o);
        if !self.fits(&bounds) {
            return None;
        }
        let kind = match kind {
            WeightKind::BridgeStraight => Kind::BridgeStraight,
            WeightKind::BridgeCrossing => Kind::BridgeCrossing,
            WeightKind::RoomCrossing => Kind::RoomCrossing,
            WeightKind::StairsRoom => Kind::StairsRoom,
            WeightKind::MonsterThrone => Kind::MonsterThrone,
            WeightKind::CastleEntrance => Kind::CastleEntrance,
            WeightKind::CastleSmallCorridor => Kind::CastleSmallCorridor,
            WeightKind::CastleSmallCorridorCrossing => Kind::CastleSmallCorridorCrossing,
            WeightKind::CastleSmallCorridorRightTurn => Kind::CastleSmallCorridorRightTurn {
                chest: self.rng.next_int(3) == 0,
            },
            WeightKind::CastleSmallCorridorLeftTurn => Kind::CastleSmallCorridorLeftTurn {
                chest: self.rng.next_int(3) == 0,
            },
            WeightKind::CastleCorridorStairs => Kind::CastleCorridorStairs,
            WeightKind::CastleCorridorTBalcony => Kind::CastleCorridorTBalcony,
            WeightKind::CastleStalkRoom => Kind::CastleStalkRoom,
        };
        Some(Piece {
            kind,
            bounds,
            orientation: o,
            depth,
        })
    }

    /// `NBBridgeEndFiller::createPiece` (0x4e51210).
    fn end_filler(&mut self, pos: (i32, i32, i32), o: u8, depth: i32) -> Option<Piece> {
        let bounds = Bounds::orient(pos, (-1, -3, 0), (5, 10, 8), o);
        if !self.fits(&bounds) {
            return None;
        }
        let seed = self.rng.next_int_unbounded() as u32;
        Some(Piece {
            kind: Kind::BridgeEndFiller { seed },
            bounds,
            orientation: o,
            depth,
        })
    }
}

/// Crée la forteresse du chunk de départ `(cx, cz)` avec le générateur laissé par le test.
fn create(rng: &mut BedrockRandom, cx: i32, cz: i32) -> Fortress {
    let orientation = rng.next_int(4) as u8;
    let (x, z) = (cx * 16 + 2, cz * 16 + 2);
    let start = Piece {
        kind: Kind::Start,
        bounds: Bounds {
            x0: x,
            y0: 64,
            z0: z,
            x1: x + 18,
            y1: 73,
            z1: z + 18,
        },
        orientation,
        depth: 0,
    };
    let mut b = Builder {
        rng,
        pieces: vec![start],
        pending: Vec::new(),
        bridge: BRIDGE_WEIGHTS.to_vec(),
        castle: CASTLE_WEIGHTS.to_vec(),
        last: None,
    };
    b.add_children(0);
    while !b.pending.is_empty() {
        let i = b.rng.next_int(b.pending.len() as i32) as usize;
        let piece = b.pending.remove(i);
        b.add_children(piece);
    }
    let Builder {
        rng, mut pieces, ..
    } = b;
    let mut bounds = pieces[0].bounds;
    for p in &pieces[1..] {
        bounds.encapsulate(&p.bounds);
    }
    // Hauteur tirée entre le niveau de la mer du Nether (32) + 16 et + 38.
    let (low, high) = (48, 70);
    let range = high - low - (bounds.y1 - bounds.y0);
    let y = if range > 1 {
        low + rng.next_int(range)
    } else {
        low
    };
    let dy = y - bounds.y0;
    for p in &mut pieces {
        p.bounds.y0 += dy;
        p.bounds.y1 += dy;
    }
    bounds.y0 += dy;
    bounds.y1 += dy;
    Fortress { pieces, bounds }
}

/// Forteresse du chunk de départ `(cx, cz)` d'une région, gardée en mémoire : chaque chunk de son emprise la
/// redemande.
fn fortress(seed: u64, rx: i32, rz: i32) -> Option<Arc<Fortress>> {
    type Cache = HashMap<(u64, i32, i32), Option<Arc<Fortress>>>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let key = (seed, rx, rz);
    if let Some(found) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&key)) {
        return found.clone();
    }
    let built =
        start_random(seed, rx, rz).map(|((cx, cz), mut rng)| Arc::new(create(&mut rng, cx, cz)));
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(HashMap::new);
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(key, built.clone());
    built
}

/// Pose dans `grid` (chunk `(cx, cz)`) les pièces des forteresses qui le touchent ; rend leurs coffres et
/// leurs générateurs de blazes. Appelé avant la décoration, comme chez BDS.
pub fn place_in_chunk(
    grid: &mut DimGrid,
    cx: i32,
    cz: i32,
    seed: u64,
    block_entities: &mut Vec<BlockEntity>,
) {
    let mut rng: Option<BedrockRandom> = None;
    let mut shapes = super::nether_fortress_pieces::Shapes::default();
    for rx in SPREAD.region_of(cx - REACH)..=SPREAD.region_of(cx + REACH) {
        for rz in SPREAD.region_of(cz - REACH)..=SPREAD.region_of(cz + REACH) {
            let Some(fortress) = fortress(seed, rx, rz) else {
                continue;
            };
            if !fortress.bounds.touches_chunk(cx, cz) {
                continue;
            }
            // Un générateur par type de structure, semé par la graine du chunk (0xc970f80).
            let rng =
                rng.get_or_insert_with(|| BedrockRandom::new(ChunkSeeds::new(seed).at(cx, cz)));
            for piece in fortress
                .pieces
                .iter()
                .filter(|p| p.bounds.touches_chunk(cx, cz))
            {
                super::nether_fortress_pieces::place(
                    grid,
                    cx,
                    cz,
                    piece,
                    rng,
                    block_entities,
                    &mut shapes,
                );
            }
        }
    }
    shapes.refresh(grid, cx, cz);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Chunks de départ rendus par `/locate structure fortress` de BDS 1.26.66.1 sur la graine de référence.
    const BDS_STARTS: [(i32, i32); 17] = [
        (-208, -208),
        (480, 1072),
        (-608, -400),
        (816, -320),
        (-752, 816),
        (-1120, -576),
        (-1520, -176),
        (-1536, -1200),
        (-1664, 1344),
        (-384, -1360),
        (-688, 48),
        (1088, -912),
        (1344, 112),
        (1520, -1120),
        (2160, 1712),
        (2272, 384),
        (640, 1840),
    ];

    #[test]
    fn bds_starts_are_fortresses() {
        for (x, z) in BDS_STARTS {
            let (cx, cz) = (x >> 4, z >> 4);
            let (rx, rz) = (SPREAD.region_of(cx), SPREAD.region_of(cz));
            let found = start_random(SEED, rx, rz).map(|(c, _)| c);
            assert_eq!(found, Some((cx, cz)), "départ {x}, {z}");
        }
    }

    #[test]
    fn locate_from_origin_matches_bds() {
        assert_eq!(locate(SEED, 0, 0), Some((-208, -208)));
    }

    /// Réponses de `/locate structure fortress` de BDS depuis le centre de chaque région `(rx, rz)`, rx et rz de
    /// -3 à 3 (ligne rx, colonne rz).
    const BDS_LOCATE: [[(i32, i32); 7]; 7] = [
        [
            (-1536, -1200),
            (-1120, -576),
            (-1520, -176),
            (-1520, -176),
            (-752, 816),
            (-752, 816),
            (-1664, 1344),
        ],
        [
            (-384, -1360),
            (-608, -400),
            (-608, -400),
            (-688, 48),
            (-752, 816),
            (-752, 816),
            (-752, 816),
        ],
        [
            (-384, -1360),
            (-608, -400),
            (-208, -208),
            (-688, 48),
            (-752, 816),
            (-752, 816),
            (480, 1072),
        ],
        [
            (-384, -1360),
            (-208, -208),
            (-208, -208),
            (-208, -208),
            (480, 1072),
            (480, 1072),
            (640, 1840),
        ],
        [
            (1088, -912),
            (1088, -912),
            (816, -320),
            (816, -320),
            (480, 1072),
            (480, 1072),
            (640, 1840),
        ],
        [
            (1088, -912),
            (1088, -912),
            (1344, 112),
            (1344, 112),
            (1344, 112),
            (640, 1840),
            (640, 1840),
        ],
        [
            (1520, -1120),
            (1520, -1120),
            (1344, 112),
            (1344, 112),
            (2272, 384),
            (2160, 1712),
            (2160, 1712),
        ],
    ];

    #[test]
    fn locate_matches_bds_from_49_regions() {
        for (a, row) in BDS_LOCATE.iter().enumerate() {
            for (b, &expected) in row.iter().enumerate() {
                let (rx, rz) = (a as i32 - 3, b as i32 - 3);
                let got = locate(SEED, rx * 480 + 240, rz * 480 + 240);
                assert_eq!(got, Some(expected), "région {rx}, {rz}");
            }
        }
    }

    #[test]
    fn orient_box_matches_bds_end_filler() {
        // Cas de 0x4f51210 pour une pièce de fin de 5 × 10 × 8 décalée de (-1, -3, 0).
        let at = (100, 60, 200);
        let b = |o| Bounds::orient(at, (-1, -3, 0), (5, 10, 8), o);
        assert_eq!((b(0).x0, b(0).x1, b(0).z0, b(0).z1), (99, 103, 200, 207));
        assert_eq!((b(1).x0, b(1).x1, b(1).z0, b(1).z1), (93, 100, 199, 203));
        assert_eq!((b(2).x0, b(2).x1, b(2).z0, b(2).z1), (99, 103, 193, 200));
        assert_eq!((b(3).x0, b(3).x1, b(3).z0, b(3).z1), (100, 107, 199, 203));
        assert_eq!((b(0).y0, b(0).y1), (57, 66));
    }

    #[test]
    fn fortress_is_built_without_overlaps() {
        let f = fortress(SEED, -1, -1).expect("forteresse de la région (-1, -1)");
        assert!(f.pieces.len() > 20, "{} pièces", f.pieces.len());
        assert!((48..=70).contains(&f.bounds.y0));
        for (i, a) in f.pieces.iter().enumerate() {
            for b in &f.pieces[i + 1..] {
                assert!(!a.bounds.intersects(&b.bounds), "{a:?} recouvre {b:?}");
            }
        }
    }

    #[test]
    fn fortress_chunks_get_bricks_and_a_blaze_spawner() {
        let f = fortress(SEED, -1, -1).unwrap();
        let brick = BLOCKS.get("minecraft:nether_brick");
        let (mut bricks, mut spawners) = (0, 0);
        for cx in f.bounds.x0 >> 4..=f.bounds.x1 >> 4 {
            for cz in f.bounds.z0 >> 4..=f.bounds.z1 >> 4 {
                let mut grid = DimGrid::new(cx * 16, cz * 16, 0, 128);
                let mut bes = Vec::new();
                place_in_chunk(&mut grid, cx, cz, SEED, &mut bes);
                bricks += grid.count(brick);
                spawners += bes
                    .iter()
                    .filter(|b| b.spawn_entity.as_deref() == Some("minecraft:blaze"))
                    .count();
            }
        }
        assert!(bricks > 1000, "{bricks} briques");
        let thrones = f
            .pieces
            .iter()
            .filter(|p| p.kind == Kind::MonsterThrone)
            .count();
        assert_eq!(spawners, thrones);
    }
}
