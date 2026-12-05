//! Pièces des forts (`StrongholdStart` et pièces `SH*` de BDS 1.26.52.3, Linux, adresses de l'image) :
//! création depuis l'escalier de départ, puis pose dans un chunk.
//!
//! Création (`createStructureStart` 0x4fa01a0, `generateAndAddPiece` 0x50b07e0, fabrique 0x50af3f0) :
//! l'escalier de départ tire son orientation (`nextInt(4)`) et occupe `(16 cx + 2, 64, 16 cz + 2)` à
//! `(16 cx + 6, 74, 16 cz + 6)`. Chaque pièce ajoute ses voisines par ses sorties (`addChildren`), puis les
//! pièces en attente sont développées dans un ordre tiré au hasard (`nextInt(attente)`). Une sortie tire
//! une pièce dans une liste pondérée, cinq essais au plus, sinon un couloir de remplissage ; la pièce est
//! abandonnée au-delà de 50 niveaux, à plus de 112 blocs du coin de départ, sous y = 11 ou si sa boîte en
//! recoupe une autre. Particularité de BDS : `generateAndAddPiece` travaille sur une copie du générateur,
//! si bien que ses tirages (choix de la pièce, constructeur) ne font pas avancer celui de la création ;
//! seuls les tirages de l'ordre d'attente le font. Sans salle du portail, la dernière pièce est remplacée
//! par une salle du portail posée contre l'avant-dernière (0x50b2150). Le fort est enfin descendu
//! (`moveBelowSeaLevel`) pour que son sommet tombe entre `hauteur + y min + 2` et le niveau de la mer moins
//! dix.
//!
//! Pose (`postProcess` des pièces) : BDS rejoue chaque pièce qui touche le chunk, dans l'ordre de création,
//! avec le générateur du chunk ; chaque écriture est bornée au chunk, sans regarder le bloc en place. Les
//! murs tirés au hasard (`generateBox` avec le sélecteur de pierres, 0xd360db0) tirent un `nextFloat()` pour
//! chaque bloc du bord de la boîte, dans le chunk ou non : moins de 0,2 brique fissurée, de 0,5 moussue, de
//! 0,55 infestée, sinon brique ; l'intérieur devient de l'air sans tirage.

use std::sync::LazyLock;

use super::canvas::Canvas;
use super::jigsaw::BoundingBox;
use super::piece::{block, next_boolean};
use super::place::fill_loot;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::BedrockRandom;
use crate::world::worldgen::noise_chunk::MIN_Y;

/// Profondeur au-delà de laquelle une sortie ne donne plus rien.
const MAX_DEPTH: i32 = 50;
/// Distance horizontale maximale (en blocs) entre une sortie et le coin de l'escalier de départ.
const MAX_DISTANCE: i32 = 112;
/// Niveau de la mer de l'Overworld, que lit `moveBelowSeaLevel`.
const SEA_LEVEL: i32 = 63;

/// Porte d'entrée d'une pièce (`randomSmallDoor` : 0 et 1 ouverture, 2 bois, 3 grille, 4 fer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    Opening,
    Wood,
    Grates,
    Iron,
}

fn random_door(rng: &mut BedrockRandom) -> Door {
    match rng.next_int(5) {
        2 => Door::Wood,
        3 => Door::Grates,
        4 => Door::Iron,
        _ => Door::Opening,
    }
}

/// Pièce de la liste pondérée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Straight,
    PrisonHall,
    LeftTurn,
    RightTurn,
    RoomCrossing,
    StraightStairsDown,
    StairsDown,
    FiveCrossing,
    ChestCorridor,
    Library,
    PortalRoom,
}

/// Liste pondérée de `createStructureStart` : pièce, poids, nombre maximal (0 sans limite), profondeur
/// minimale.
const WEIGHTS: [(Kind, i32, i32, i32); 11] = [
    (Kind::Straight, 40, 0, 0),
    (Kind::PrisonHall, 5, 5, 0),
    (Kind::LeftTurn, 20, 0, 0),
    (Kind::RightTurn, 20, 0, 0),
    (Kind::RoomCrossing, 10, 6, 0),
    (Kind::StraightStairsDown, 5, 5, 0),
    (Kind::StairsDown, 5, 5, 0),
    (Kind::FiveCrossing, 5, 4, 0),
    (Kind::ChestCorridor, 5, 4, 0),
    (Kind::Library, 10, 2, 5),
    (Kind::PortalRoom, 10, 1, 6),
];

/// Forme d'une pièce et ce que son constructeur a tiré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Escalier ; `source` pour celui du départ, qui impose un croisement à cinq sorties.
    StairsDown {
        source: bool,
    },
    Filler {
        steps: i32,
    },
    Straight {
        left: bool,
        right: bool,
    },
    ChestCorridor,
    LeftTurn,
    RightTurn,
    RoomCrossing {
        kind: i32,
    },
    PrisonHall,
    StraightStairsDown,
    FiveCrossing {
        left_low: bool,
        left_high: bool,
        right_low: bool,
        right_high: bool,
    },
    Library {
        tall: bool,
    },
    PortalRoom,
}

/// Pièce : boîte dans le monde, orientation Bedrock (0 sud, 1 ouest, 2 nord, 3 est), profondeur, porte.
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub bb: BoundingBox,
    orientation: u8,
    depth: i32,
    door: Door,
    shape: Shape,
}

impl Piece {
    /// `getWorldX` (0xd360440).
    fn wx(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            0 | 2 => self.bb.x0 + x,
            1 => self.bb.x1 - z,
            _ => self.bb.x0 + z,
        }
    }

    /// `getWorldZ` (0xd360470).
    fn wz(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            0 => self.bb.z0 + z,
            1 | 3 => self.bb.z0 + x,
            _ => self.bb.z1 - z,
        }
    }

    fn world(&self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        (self.wx(x, z), self.bb.y0 + y, self.wz(x, z))
    }
}

/// `BoundingBox::orientBox` : boîte de `w × h × d` posée au point `(x, y, z)` avec le décalage local
/// `(ox, oy, oz)`, tournée selon `dir`.
fn orient_box(
    (x, y, z): (i32, i32, i32),
    (ox, oy, oz): (i32, i32, i32),
    (w, h, d): (i32, i32, i32),
    dir: u8,
) -> BoundingBox {
    let (y0, y1) = (y + oy, y + h - 1 + oy);
    match dir {
        2 => BoundingBox {
            x0: x + ox,
            y0,
            z0: z - d + 1 + oz,
            x1: x + w - 1 + ox,
            y1,
            z1: z + oz,
        },
        0 => BoundingBox {
            x0: x + ox,
            y0,
            z0: z + oz,
            x1: x + w - 1 + ox,
            y1,
            z1: z + d - 1 + oz,
        },
        1 => BoundingBox {
            x0: x - d + 1 + oz,
            y0,
            z0: z + ox,
            x1: x + oz,
            y1,
            z1: z + w - 1 + ox,
        },
        _ => BoundingBox {
            x0: x + oz,
            y0,
            z0: z + ox,
            x1: x + d - 1 + oz,
            y1,
            z1: z + w - 1 + ox,
        },
    }
}

/// Entrée de la liste pondérée en cours de création.
struct Weight {
    kind: Kind,
    weight: i32,
    count: i32,
    max: i32,
    min_depth: i32,
}

/// Un fort : ses pièces dans l'ordre de création et leur boîte commune.
#[derive(Debug)]
pub(super) struct Stronghold {
    pub pieces: Vec<Piece>,
    pub bounds: BoundingBox,
}

/// Création en cours.
struct Builder {
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    weights: Vec<Weight>,
    imposed: Option<Kind>,
    previous: Option<Kind>,
    portal_room: bool,
}

/// Création du fort du chunk de départ `(cx, cz)` avec `rng`, le générateur que BDS passe à
/// `createStructureStart`.
pub(super) fn create(rng: &mut BedrockRandom, cx: i32, cz: i32) -> Stronghold {
    let orientation = rng.next_int(4) as u8;
    let start = Piece {
        bb: BoundingBox {
            x0: cx * 16 + 2,
            y0: 64,
            z0: cz * 16 + 2,
            x1: cx * 16 + 6,
            y1: 74,
            z1: cz * 16 + 6,
        },
        orientation,
        depth: 0,
        door: Door::Opening,
        shape: Shape::StairsDown { source: true },
    };
    let mut b = Builder {
        pieces: vec![start],
        pending: Vec::new(),
        weights: WEIGHTS
            .iter()
            .map(|&(kind, weight, max, min_depth)| Weight {
                kind,
                weight,
                count: 0,
                max,
                min_depth,
            })
            .collect(),
        imposed: None,
        previous: None,
        portal_room: false,
    };
    b.add_children(0, rng);
    while !b.pending.is_empty() {
        let i = rng.next_int(b.pending.len() as i32) as usize;
        let p = b.pending.remove(i);
        b.add_children(p, rng);
    }
    if !b.portal_room {
        b.force_portal_room();
    }
    let mut bounds = b.pieces[0].bb;
    for p in &b.pieces[1..] {
        bounds.x0 = bounds.x0.min(p.bb.x0);
        bounds.y0 = bounds.y0.min(p.bb.y0);
        bounds.z0 = bounds.z0.min(p.bb.z0);
        bounds.x1 = bounds.x1.max(p.bb.x1);
        bounds.y1 = bounds.y1.max(p.bb.y1);
        bounds.z1 = bounds.z1.max(p.bb.z1);
    }
    // `moveBelowSeaLevel` (fin de 0x4fa01a0).
    let limit = SEA_LEVEL - 10;
    let mut top = bounds.y1 - bounds.y0 + MIN_Y + 2;
    if top < limit {
        top += rng.next_int(limit - top);
    }
    let dy = top - bounds.y1;
    bounds.shift_y(dy);
    for p in &mut b.pieces {
        p.bb.shift_y(dy);
    }
    Stronghold {
        pieces: b.pieces,
        bounds,
    }
}

impl Builder {
    /// Une boîte est-elle libre (au-dessus de y = 10, sans recouper une pièce) ?
    fn ok(&self, bb: &BoundingBox) -> bool {
        bb.y0 > 10 && !self.pieces.iter().any(|p| p.bb.intersects(bb))
    }

    /// Fabrique d'une pièce de la liste (0x50af3f0) : boîte, test, puis tirages du constructeur.
    fn make(
        &self,
        kind: Kind,
        rng: &mut BedrockRandom,
        at: (i32, i32, i32),
        dir: u8,
        depth: i32,
    ) -> Option<Piece> {
        let boxed = |o, s| orient_box(at, o, s, dir);
        let (bb, door, shape) = match kind {
            Kind::Straight => {
                let bb = boxed((-1, -1, 0), (5, 5, 7));
                if !self.ok(&bb) {
                    return None;
                }
                let door = random_door(rng);
                let left = rng.next_int(2) == 0;
                let right = rng.next_int(2) == 0;
                (bb, door, Shape::Straight { left, right })
            }
            Kind::PrisonHall => {
                let bb = boxed((-1, -1, 0), (9, 5, 11));
                if !self.ok(&bb) {
                    return None;
                }
                (bb, random_door(rng), Shape::PrisonHall)
            }
            Kind::LeftTurn | Kind::RightTurn => {
                let bb = boxed((-1, -1, 0), (5, 5, 5));
                if !self.ok(&bb) {
                    return None;
                }
                let shape = if kind == Kind::LeftTurn {
                    Shape::LeftTurn
                } else {
                    Shape::RightTurn
                };
                (bb, random_door(rng), shape)
            }
            Kind::RoomCrossing => {
                let bb = boxed((-4, -1, 0), (11, 7, 11));
                if !self.ok(&bb) {
                    return None;
                }
                let door = random_door(rng);
                let kind = rng.next_int(5);
                (bb, door, Shape::RoomCrossing { kind })
            }
            Kind::StraightStairsDown => {
                let bb = boxed((-1, -7, 0), (5, 11, 8));
                if !self.ok(&bb) {
                    return None;
                }
                (bb, random_door(rng), Shape::StraightStairsDown)
            }
            Kind::StairsDown => {
                let bb = boxed((-1, -7, 0), (5, 11, 5));
                if !self.ok(&bb) {
                    return None;
                }
                (bb, random_door(rng), Shape::StairsDown { source: false })
            }
            Kind::FiveCrossing => {
                let bb = boxed((-4, -3, 0), (10, 9, 11));
                if !self.ok(&bb) {
                    return None;
                }
                let door = random_door(rng);
                let left_low = next_boolean(rng);
                let left_high = next_boolean(rng);
                let right_low = next_boolean(rng);
                let right_high = rng.next_int(3) > 0;
                (
                    bb,
                    door,
                    Shape::FiveCrossing {
                        left_low,
                        left_high,
                        right_low,
                        right_high,
                    },
                )
            }
            Kind::ChestCorridor => {
                let bb = boxed((-1, -1, 0), (5, 5, 7));
                if !self.ok(&bb) {
                    return None;
                }
                (bb, random_door(rng), Shape::ChestCorridor)
            }
            Kind::Library => {
                let mut bb = boxed((-4, -1, 0), (14, 11, 15));
                if !self.ok(&bb) {
                    bb = boxed((-4, -1, 0), (14, 6, 15));
                    if !self.ok(&bb) {
                        return None;
                    }
                }
                let door = random_door(rng);
                let tall = bb.y1 - bb.y0 + 1 > 6;
                (bb, door, Shape::Library { tall })
            }
            Kind::PortalRoom => {
                let bb = boxed((-4, -1, 0), (11, 8, 16));
                if !self.ok(&bb) {
                    return None;
                }
                (bb, Door::Opening, Shape::PortalRoom)
            }
        };
        Some(Piece {
            bb,
            orientation: dir,
            depth,
            door,
            shape,
        })
    }

    /// Couloir de remplissage (`FillerCorridor::findPieceBox`, en ligne dans 0x50b07e0) : il ne se pose que
    /// contre une pièce de même base qui coupe sa boîte de quatre blocs, raccourci à trois, deux ou un bloc
    /// (Java s'arrête à deux ; BDS essaie aussi une boîte vide, qui donne un couloir d'un bloc).
    fn filler(&self, at: (i32, i32, i32), dir: u8) -> Option<BoundingBox> {
        let full = orient_box(at, (-1, -1, 0), (5, 5, 4), dir);
        let other = self.pieces.iter().find(|p| p.bb.intersects(&full))?;
        if other.bb.y0 != full.y0 {
            return None;
        }
        (0..=2)
            .rev()
            .find(|&d| {
                !other
                    .bb
                    .intersects(&orient_box(at, (-1, -1, 0), (5, 5, d), dir))
            })
            .map(|d| orient_box(at, (-1, -1, 0), (5, 5, d + 1), dir))
    }

    /// `generateAndAddPiece` (0x50b07e0) : sortie de `parent` au point `at`, vers `dir`. Le générateur est
    /// copié : ses tirages ne reviennent pas à l'appelant.
    fn generate(&mut self, parent: usize, rng: &BedrockRandom, at: (i32, i32, i32), dir: u8) {
        let depth = self.pieces[parent].depth;
        let start = self.pieces[0].bb;
        if depth > MAX_DEPTH
            || (at.0 - start.x0).abs() > MAX_DISTANCE
            || (at.2 - start.z0).abs() > MAX_DISTANCE
        {
            return;
        }
        let mut rng = rng.clone();
        let depth = depth + 1;
        let piece = self.pick(&mut rng, at, dir, depth);
        if let Some(piece) = piece {
            if piece.shape == Shape::PortalRoom {
                self.portal_room = true;
            }
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    /// `generatePieceFromSmallDoor`, en ligne dans 0x50b07e0.
    fn pick(
        &mut self,
        rng: &mut BedrockRandom,
        at: (i32, i32, i32),
        dir: u8,
        depth: i32,
    ) -> Option<Piece> {
        if let Some(kind) = self.imposed.take() {
            if let Some(p) = self.make(kind, rng, at, dir, depth) {
                return Some(p);
            }
        }
        let open = self.weights.iter().any(|w| w.max > 0 && w.count < w.max);
        let total: i32 = self.weights.iter().map(|w| w.weight).sum();
        if !open || total <= 0 {
            return None;
        }
        for _ in 0..5 {
            let mut left = (rng.next_u32() % total as u32) as i32;
            for i in 0..self.weights.len() {
                let w = &self.weights[i];
                left -= w.weight;
                if left >= 0 {
                    continue;
                }
                if (w.max != 0 && w.max <= w.count) || depth < w.min_depth {
                    break;
                }
                if Some(w.kind) == self.previous && self.weights.len() > 1 {
                    break;
                }
                let kind = w.kind;
                if let Some(p) = self.make(kind, rng, at, dir, depth) {
                    let w = &mut self.weights[i];
                    w.count += 1;
                    self.previous = Some(kind);
                    if w.max != 0 && w.max <= w.count {
                        self.weights.remove(i);
                    }
                    return Some(p);
                }
            }
        }
        let bb = self.filler(at, dir)?;
        if bb.y0 <= 1 {
            return None;
        }
        let door = random_door(rng);
        let steps = if dir & 1 == 0 {
            bb.z1 - bb.z0 + 1
        } else {
            bb.x1 - bb.x0 + 1
        };
        Some(Piece {
            bb,
            orientation: dir,
            depth,
            door,
            shape: Shape::Filler { steps },
        })
    }

    /// Sortie droit devant (0x50b1fe0), à `off` blocs du bord gauche et un bloc au-dessus du sol.
    fn forward(&mut self, i: usize, rng: &BedrockRandom, off: i32) {
        let b = self.pieces[i].bb;
        let (at, dir) = match self.pieces[i].orientation {
            0 => ((b.x0 + off, b.y0 + 1, b.z1 + 1), 0),
            1 => ((b.x0 - 1, b.y0 + 1, b.z0 + off), 1),
            2 => ((b.x0 + off, b.y0 + 1, b.z0 - 1), 2),
            _ => ((b.x1 + 1, b.y0 + 1, b.z0 + off), 3),
        };
        self.generate(i, rng, at, dir);
    }

    /// Sortie à gauche, `dy` au-dessus du sol et `off` blocs en avant.
    fn left(&mut self, i: usize, rng: &BedrockRandom, dy: i32, off: i32) {
        let b = self.pieces[i].bb;
        let (at, dir) = match self.pieces[i].orientation {
            0 | 2 => ((b.x0 - 1, b.y0 + dy, b.z0 + off), 1),
            _ => ((b.x0 + off, b.y0 + dy, b.z0 - 1), 2),
        };
        self.generate(i, rng, at, dir);
    }

    /// Sortie à droite (0x50b20d0), `dy` au-dessus du sol et `off` blocs en avant.
    fn right(&mut self, i: usize, rng: &BedrockRandom, dy: i32, off: i32) {
        let b = self.pieces[i].bb;
        let (at, dir) = match self.pieces[i].orientation {
            0 | 2 => ((b.x1 + 1, b.y0 + dy, b.z0 + off), 3),
            _ => ((b.x0 + off, b.y0 + dy, b.z1 + 1), 0),
        };
        self.generate(i, rng, at, dir);
    }

    /// `addChildren` de la pièce `i`.
    fn add_children(&mut self, i: usize, rng: &BedrockRandom) {
        let ori = self.pieces[i].orientation;
        match self.pieces[i].shape {
            Shape::StairsDown { source } => {
                if source {
                    self.imposed = Some(Kind::FiveCrossing);
                }
                self.forward(i, rng, 1);
            }
            Shape::ChestCorridor | Shape::PrisonHall | Shape::StraightStairsDown => {
                self.forward(i, rng, 1);
            }
            Shape::Filler { .. } | Shape::Library { .. } | Shape::PortalRoom => {}
            Shape::LeftTurn => {
                if ori == 2 || ori == 3 {
                    self.left(i, rng, 1, 1);
                } else {
                    self.right(i, rng, 1, 1);
                }
            }
            Shape::RightTurn => {
                if ori == 2 || ori == 3 {
                    self.right(i, rng, 1, 1);
                } else {
                    self.left(i, rng, 1, 1);
                }
            }
            Shape::RoomCrossing { .. } => {
                self.forward(i, rng, 4);
                self.left(i, rng, 1, 4);
                self.right(i, rng, 1, 4);
            }
            Shape::Straight { left, right } => {
                self.forward(i, rng, 1);
                if left {
                    self.left(i, rng, 1, 2);
                }
                if right {
                    self.right(i, rng, 1, 2);
                }
            }
            Shape::FiveCrossing {
                left_low,
                left_high,
                right_low,
                right_high,
            } => {
                // Hauteurs des sorties basses et hautes, échangées vers l'ouest et le nord (0x50b3c70).
                let (low, high) = if ori == 1 || ori == 2 { (5, 3) } else { (3, 5) };
                self.forward(i, rng, 5);
                if left_low {
                    self.left(i, rng, low, 1);
                }
                if left_high {
                    self.left(i, rng, high, 7);
                }
                if right_low {
                    self.right(i, rng, low, 1);
                }
                if right_high {
                    self.right(i, rng, high, 7);
                }
            }
        }
    }

    /// Salle du portail de secours (0x50b2150) : la dernière pièce est retirée et la salle posée contre
    /// l'avant-dernière, dans l'orientation de la pièce retirée, si sa base est au-dessus de y = 10.
    fn force_portal_room(&mut self) {
        let Some(removed) = self.pieces.pop() else {
            return;
        };
        let Some(last) = self.pieces.last() else {
            return;
        };
        let (b, depth, y) = (last.bb, last.depth, last.bb.y0);
        if y <= 10 {
            return;
        }
        let (x0, z0, x1, z1) = match removed.orientation {
            0 => {
                let c = (b.x1 + b.x0) / 2;
                (c - 3, b.z1, c + 7, b.z1 + 15)
            }
            1 => {
                let c = (b.z1 + b.z0) / 2;
                (b.x0 - 15, c - 5, b.x0, c + 5)
            }
            2 => {
                let c = (b.x1 + b.x0) / 2;
                (c - 5, b.z0 - 15, c + 5, b.z0)
            }
            _ => {
                let c = (b.z1 + b.z0) / 2;
                (b.x1, c - 3, b.x1 + 15, c + 7)
            }
        };
        self.pieces.push(Piece {
            bb: BoundingBox {
                x0,
                y0: y,
                z0,
                x1,
                y1: y + 7,
                z1,
            },
            orientation: removed.orientation,
            depth,
            door: Door::Opening,
            shape: Shape::PortalRoom,
        });
        self.portal_room = true;
    }
}

/// `getOrientationData` (0xd354f10) des blocs tournés vers une face horizontale (`facing_direction` 2 à
/// 5 : échelle, bouton ; 0xd354ae0).
fn facing_data(ori: u8, d: u8) -> u8 {
    let i = (d - 2) as usize;
    match ori {
        3 => [5, 4, 2, 3][i],
        1 => [4, 5, 3, 2][i],
        0 => [3, 2, 5, 4][i],
        _ => d,
    }
}

/// `getOrientationData` des portes (direction 0 à 3, 0xd354b40).
fn direction_data(ori: u8, d: u8) -> u8 {
    let i = d as usize;
    match ori {
        3 => [1, 2, 3, 0][i],
        1 => [3, 0, 1, 2][i],
        0 => [2, 3, 0, 1][i],
        _ => d,
    }
}

/// `getOrientationData` des escaliers (0xd354b90).
fn stairs_data(ori: u8, d: u8) -> u8 {
    let i = d as usize;
    match ori {
        3 => [2, 3, 1, 0][i],
        1 => [2, 3, 0, 1][i],
        0 => [0, 1, 3, 2][i],
        _ => d,
    }
}

/// `getOrientationData` des torches murales (0xd354c30), donnée 0 à 3.
fn torch_data(ori: u8, d: u8) -> u8 {
    const TABLES: [[u8; 4]; 4] = [[3, 1, 4, 2], [2, 3, 1, 4], [4, 1, 3, 2], [1, 3, 2, 4]];
    TABLES[ori as usize & 3][d as usize]
}

/// Blocs des forts.
struct Blocks {
    air: u32,
    bricks: u32,
    mossy: u32,
    cracked: u32,
    infested: u32,
    brick_slab: u32,
    smooth_slab: u32,
    smooth_double_slab: u32,
    cobblestone: u32,
    planks: u32,
    fence: u32,
    bookshelf: u32,
    web: u32,
    iron_bars: u32,
    water: u32,
    lava: u32,
    end_portal: u32,
    spawner: u32,
    /// `stone_stairs` puis `stone_brick_stairs`, par `weirdo_direction`.
    stairs: [[u32; 4]; 2],
    /// Échelle et bouton de pierre par `facing_direction`.
    ladder: [u32; 6],
    button: [u32; 6],
    /// Torche par donnée héritée : 0 debout, 1 à 4 murale.
    torch: [u32; 5],
    /// Porte en bois puis en fer, par direction héritée (0 sud, 1 ouest, 2 nord, 3 est), bas puis haut.
    doors: [[[u32; 2]; 4]; 2],
    /// Cadre du portail par direction (0 sud, 1 ouest, 2 nord, 3 est), sans puis avec œil.
    frames: [[u32; 2]; 4],
}

static B: LazyLock<Blocks> = LazyLock::new(|| {
    const CARDINAL: [&str; 4] = ["south", "west", "north", "east"];
    let stairs =
        |name: &str| std::array::from_fn(|d| block(&format!("{name}[weirdo_direction={d}]")));
    let door = |name: &str| {
        std::array::from_fn(|d| {
            std::array::from_fn(|upper| {
                block(&format!(
                    "{name}[minecraft:cardinal_direction={},upper_block_bit={}]",
                    CARDINAL[d],
                    upper != 0
                ))
            })
        })
    };
    Blocks {
        air: BLOCKS.air,
        bricks: block("minecraft:stone_bricks"),
        mossy: block("minecraft:mossy_stone_bricks"),
        cracked: block("minecraft:cracked_stone_bricks"),
        infested: block("minecraft:infested_stone_bricks"),
        brick_slab: block("minecraft:stone_brick_slab"),
        smooth_slab: block("minecraft:smooth_stone_slab"),
        smooth_double_slab: block("minecraft:smooth_stone_double_slab"),
        cobblestone: block("minecraft:cobblestone"),
        planks: block("minecraft:oak_planks"),
        fence: block("minecraft:oak_fence"),
        bookshelf: block("minecraft:bookshelf"),
        web: block("minecraft:web"),
        iron_bars: block("minecraft:iron_bars"),
        water: block("minecraft:water"),
        lava: block("minecraft:lava"),
        end_portal: block("minecraft:end_portal"),
        spawner: block("minecraft:mob_spawner"),
        stairs: [
            stairs("minecraft:stone_stairs"),
            stairs("minecraft:stone_brick_stairs"),
        ],
        ladder: std::array::from_fn(|f| {
            block(&format!("minecraft:ladder[facing_direction={}]", f.max(2)))
        }),
        button: std::array::from_fn(|f| {
            block(&format!("minecraft:stone_button[facing_direction={f}]"))
        }),
        torch: [
            block("minecraft:torch[torch_facing_direction=top]"),
            block("minecraft:torch[torch_facing_direction=west]"),
            block("minecraft:torch[torch_facing_direction=east]"),
            block("minecraft:torch[torch_facing_direction=north]"),
            block("minecraft:torch[torch_facing_direction=south]"),
        ],
        doors: [door("minecraft:wooden_door"), door("minecraft:iron_door")],
        frames: std::array::from_fn(|d| {
            std::array::from_fn(|eye| {
                block(&format!(
                    "minecraft:end_portal_frame[minecraft:cardinal_direction={},end_portal_eye_bit={}]",
                    CARDINAL[d],
                    eye != 0
                ))
            })
        }),
    }
});

/// Pose des pièces dans le chunk du `canvas`.
struct Pose<'c, 'g> {
    canvas: &'c mut Canvas<'g>,
    rng: &'c mut BedrockRandom,
    b: &'static Blocks,
}

/// Pose dans le `canvas` les pièces du fort qui touchent son chunk, avec `rng`, le générateur du chunk.
pub(super) fn place(canvas: &mut Canvas, rng: &mut BedrockRandom, fort: &Stronghold) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut pose = Pose { canvas, rng, b: &B };
    for p in &fort.pieces {
        if p.bb.touches_chunk(cx, cz) {
            pose.piece(p);
        }
    }
}

impl Pose<'_, '_> {
    /// `placeBlock` (0xd3604a0) : écrit au point local, dans le chunk seulement.
    fn place(&mut self, p: &Piece, id: u32, x: i32, y: i32, z: i32) {
        let (wx, wy, wz) = p.world(x, y, z);
        self.canvas.set(wx, wy, wz, id);
    }

    /// `generateBox` (0xd360890) : `edge` sur les faces de la boîte, `fill` dedans. Ordre y, x, z.
    fn fill(&mut self, p: &Piece, a: (i32, i32, i32), b: (i32, i32, i32), edge: u32, fill: u32) {
        for y in a.1..=b.1 {
            for x in a.0..=b.0 {
                for z in a.2..=b.2 {
                    let face = y == a.1 || y == b.1 || x == a.0 || x == b.0 || z == a.2 || z == b.2;
                    self.place(p, if face { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    /// `generateBox` avec le sélecteur de pierres (0xd360db0, `skipAir` faux) : un `nextFloat()` par bloc
    /// du bord (0x50af390), de l'air dedans.
    fn stones(&mut self, p: &Piece, a: (i32, i32, i32), b: (i32, i32, i32)) {
        for y in a.1..=b.1 {
            for x in a.0..=b.0 {
                for z in a.2..=b.2 {
                    let face = y == a.1 || y == b.1 || x == a.0 || x == b.0 || z == a.2 || z == b.2;
                    let id = if !face {
                        self.b.air
                    } else {
                        let f = self.rng.next_float();
                        if f < 0.2 {
                            self.b.cracked
                        } else if f < 0.5 {
                            self.b.mossy
                        } else if f < 0.55 {
                            self.b.infested
                        } else {
                            self.b.bricks
                        }
                    };
                    self.place(p, id, x, y, z);
                }
            }
        }
    }

    /// Torche murale de donnée locale `d` (0 à 3).
    fn torch(&self, p: &Piece, d: u8) -> u32 {
        self.b.torch[torch_data(p.orientation, d) as usize]
    }

    /// `generateSmallDoor` (0x50b1330) : porte de trois blocs de large au point local.
    fn door(&mut self, p: &Piece, door: Door, x: i32, y: i32, z: i32) {
        let b = self.b;
        let frame = [
            (x, y),
            (x, y + 1),
            (x, y + 2),
            (x + 1, y + 2),
            (x + 2, y + 2),
            (x + 2, y + 1),
            (x + 2, y),
        ];
        match door {
            Door::Opening => self.fill(p, (x, y, z), (x + 2, y + 2, z), b.air, b.air),
            Door::Wood | Door::Iron => {
                for (fx, fy) in frame {
                    self.place(p, b.bricks, fx, fy, z);
                }
                let kind = usize::from(door == Door::Iron);
                let d = direction_data(p.orientation, 3) as usize;
                self.place(p, b.doors[kind][d][0], x + 1, y, z);
                self.place(p, b.doors[kind][d][1], x + 1, y + 1, z);
                if door == Door::Iron {
                    let front = b.button[facing_data(p.orientation, 2) as usize];
                    let back = b.button[facing_data(p.orientation, 3) as usize];
                    self.place(p, front, x + 2, y + 1, z + 1);
                    self.place(p, back, x + 2, y + 1, z - 1);
                }
            }
            Door::Grates => {
                self.place(p, b.air, x + 1, y, z);
                self.place(p, b.air, x + 1, y + 1, z);
                for (fx, fy) in frame {
                    self.place(p, b.iron_bars, fx, fy, z);
                }
            }
        }
    }

    /// `createChest` (0xd354ca0) : coffre de donnée brute `facing` (le coffre n'est pas tourné par
    /// `getOrientationData`), rempli avec la table `table` et une graine tirée par `nextInt()` ; rien hors
    /// du chunk ni sur un coffre.
    fn chest(&mut self, p: &Piece, (x, y, z): (i32, i32, i32), facing: u8, table: &str) {
        let (wx, wy, wz) = p.world(x, y, z);
        let Some(here) = self.canvas.get(wx, wy, wz) else {
            return;
        };
        if BLOCKS.name_for(here) == Some("minecraft:chest") {
            return;
        }
        let cardinal = ["north", "south", "west", "east"][(facing - 2) as usize];
        let id = block(&format!(
            "minecraft:chest[minecraft:cardinal_direction={cardinal}]"
        ));
        self.canvas.set(wx, wy, wz, id);
        let mut be = BlockEntity::new(BlockEntityKind::Chest, [wx, wy, wz]);
        fill_loot(&mut be, table, self.rng.next_int_unbounded() as u32);
        self.canvas.add_block_entity(be);
    }

    fn piece(&mut self, p: &Piece) {
        match p.shape {
            Shape::StairsDown { .. } => self.stairs_down(p),
            Shape::Filler { steps } => self.filler(p, steps),
            Shape::Straight { left, right } => self.straight(p, left, right),
            Shape::ChestCorridor => self.chest_corridor(p),
            Shape::LeftTurn | Shape::RightTurn => self.turn(p),
            Shape::RoomCrossing { kind } => self.room_crossing(p, kind),
            Shape::PrisonHall => self.prison_hall(p),
            Shape::StraightStairsDown => self.straight_stairs_down(p),
            Shape::FiveCrossing { .. } => self.five_crossing(p),
            Shape::Library { tall } => self.library(p, tall),
            Shape::PortalRoom => self.portal_room(p),
        }
    }

    /// Escalier (0x50b24d0).
    fn stairs_down(&mut self, p: &Piece) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (4, 10, 4));
        self.door(p, p.door, 1, 7, 0);
        self.door(p, Door::Opening, 1, 1, 4);
        for (id, x, y, z) in [
            (b.bricks, 2, 6, 1),
            (b.bricks, 1, 5, 1),
            (b.brick_slab, 1, 6, 1),
            (b.bricks, 1, 5, 2),
            (b.bricks, 1, 4, 3),
            (b.brick_slab, 1, 5, 3),
            (b.bricks, 2, 4, 3),
            (b.bricks, 3, 3, 3),
            (b.brick_slab, 3, 4, 3),
            (b.bricks, 3, 3, 2),
            (b.bricks, 3, 2, 1),
            (b.brick_slab, 3, 3, 1),
            (b.bricks, 2, 2, 1),
            (b.bricks, 1, 1, 1),
            (b.brick_slab, 1, 2, 1),
            (b.bricks, 1, 1, 2),
            (b.brick_slab, 1, 1, 3),
        ] {
            self.place(p, id, x, y, z);
        }
    }

    /// Couloir de remplissage (0x50b2e50) : tranches de briques creuses.
    fn filler(&mut self, p: &Piece, steps: i32) {
        let b = self.b;
        for z in 0..steps {
            for y in 0..=4 {
                for x in 0..=4 {
                    let hollow = (1..=3).contains(&x) && (1..=3).contains(&y);
                    self.place(p, if hollow { b.air } else { b.bricks }, x, y, z);
                }
            }
        }
    }

    /// Couloir droit (0x50ba9c0).
    fn straight(&mut self, p: &Piece, left: bool, right: bool) {
        let air = self.b.air;
        self.stones(p, (0, 0, 0), (4, 4, 6));
        self.door(p, p.door, 1, 1, 0);
        self.door(p, Door::Opening, 1, 1, 6);
        let (east, west) = (self.torch(p, 1), self.torch(p, 3));
        for (id, x, z) in [(east, 1, 1), (west, 3, 1), (east, 1, 5), (west, 3, 5)] {
            if self.rng.next_float() < 0.1 {
                self.place(p, id, x, 2, z);
            }
        }
        if left {
            self.fill(p, (0, 1, 2), (0, 3, 4), air, air);
        }
        if right {
            self.fill(p, (4, 1, 2), (4, 3, 4), air, air);
        }
    }

    /// Couloir au coffre (0x50b29c0).
    fn chest_corridor(&mut self, p: &Piece) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (4, 4, 6));
        self.door(p, p.door, 1, 1, 0);
        self.door(p, Door::Opening, 1, 1, 6);
        self.fill(p, (3, 1, 2), (3, 1, 4), b.bricks, b.air);
        for (x, y, z) in [
            (3, 1, 1),
            (3, 1, 5),
            (3, 2, 2),
            (3, 2, 4),
            (2, 1, 2),
            (2, 1, 3),
            (2, 1, 4),
        ] {
            self.place(p, b.brick_slab, x, y, z);
        }
        self.chest(
            p,
            (3, 2, 3),
            4,
            "loot_tables/chests/stronghold_corridor.json",
        );
    }

    /// Virage à gauche (0x50b3df0) ou à droite (0x50b4030).
    fn turn(&mut self, p: &Piece) {
        let air = self.b.air;
        self.stones(p, (0, 0, 0), (4, 4, 4));
        self.door(p, p.door, 1, 1, 0);
        let north_east = p.orientation == 2 || p.orientation == 3;
        let x = if north_east == (p.shape == Shape::LeftTurn) {
            0
        } else {
            4
        };
        self.fill(p, (x, 1, 1), (x, 3, 3), air, air);
    }

    /// Salle de croisement (0x50b8eb0) : pilier aux torches, fontaine, ou mezzanine au coffre.
    fn room_crossing(&mut self, p: &Piece, kind: i32) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (10, 6, 10));
        self.door(p, p.door, 4, 1, 0);
        self.fill(p, (4, 1, 10), (6, 3, 10), b.air, b.air);
        self.fill(p, (0, 1, 4), (0, 3, 6), b.air, b.air);
        self.fill(p, (10, 1, 4), (10, 3, 6), b.air, b.air);
        match kind {
            0 => {
                for y in 1..=3 {
                    self.place(p, b.bricks, 5, y, 5);
                }
                let torches = [(3, 4, 5), (1, 6, 5), (2, 5, 4), (0, 5, 6)];
                for (d, x, z) in torches {
                    let id = self.torch(p, d);
                    self.place(p, id, x, 3, z);
                }
                for (x, z) in [
                    (4, 4),
                    (4, 5),
                    (4, 6),
                    (6, 4),
                    (6, 5),
                    (6, 6),
                    (5, 4),
                    (5, 6),
                ] {
                    self.place(p, b.smooth_slab, x, 1, z);
                }
            }
            1 => {
                for i in 0..5 {
                    self.place(p, b.bricks, 3, 1, 3 + i);
                    self.place(p, b.bricks, 7, 1, 3 + i);
                    self.place(p, b.bricks, 3 + i, 1, 3);
                    self.place(p, b.bricks, 3 + i, 1, 7);
                }
                for y in 1..=3 {
                    self.place(p, b.bricks, 5, y, 5);
                }
                self.place(p, b.water, 5, 4, 5);
            }
            2 => {
                let c = b.cobblestone;
                for i in 1..=9 {
                    self.place(p, c, 1, 3, i);
                    self.place(p, c, 9, 3, i);
                }
                for i in 1..=9 {
                    self.place(p, c, i, 3, 1);
                    self.place(p, c, i, 3, 9);
                }
                for (x, y, z) in [
                    (5, 1, 4),
                    (5, 1, 6),
                    (5, 3, 4),
                    (5, 3, 6),
                    (4, 1, 5),
                    (6, 1, 5),
                    (4, 3, 5),
                    (6, 3, 5),
                ] {
                    self.place(p, c, x, y, z);
                }
                for y in 1..=3 {
                    self.place(p, c, 4, y, 4);
                    self.place(p, c, 6, y, 4);
                    self.place(p, c, 4, y, 6);
                    self.place(p, c, 6, y, 6);
                }
                self.place(p, b.torch[0], 5, 3, 5);
                for z in 2..=8 {
                    self.place(p, b.planks, 2, 3, z);
                    self.place(p, b.planks, 3, 3, z);
                    if z <= 3 || z >= 7 {
                        self.place(p, b.planks, 4, 3, z);
                        self.place(p, b.planks, 5, 3, z);
                        self.place(p, b.planks, 6, 3, z);
                    }
                    self.place(p, b.planks, 7, 3, z);
                    self.place(p, b.planks, 8, 3, z);
                }
                let ladder = b.ladder[facing_data(p.orientation, 4) as usize];
                for y in 1..=3 {
                    self.place(p, ladder, 9, y, 3);
                }
                self.chest(
                    p,
                    (3, 4, 8),
                    4,
                    "loot_tables/chests/stronghold_crossing.json",
                );
            }
            _ => {}
        }
    }

    /// Prison (0x50b89a0) : deux cellules derrière des barreaux.
    fn prison_hall(&mut self, p: &Piece) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (8, 4, 10));
        self.door(p, p.door, 1, 1, 0);
        self.fill(p, (1, 1, 10), (3, 3, 10), b.air, b.air);
        for z in [1, 3, 7, 9] {
            self.stones(p, (4, 1, z), (4, 3, z));
        }
        self.fill(p, (4, 1, 4), (4, 3, 6), b.iron_bars, b.iron_bars);
        self.fill(p, (5, 1, 5), (7, 3, 5), b.iron_bars, b.iron_bars);
        self.place(p, b.iron_bars, 4, 3, 2);
        self.place(p, b.iron_bars, 4, 3, 8);
    }

    /// Escalier droit (0x50bb030).
    fn straight_stairs_down(&mut self, p: &Piece) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (4, 10, 7));
        self.door(p, p.door, 1, 7, 0);
        self.door(p, Door::Opening, 1, 1, 7);
        let stairs = b.stairs[0][stairs_data(p.orientation, 2) as usize];
        for i in 0..6 {
            for x in 1..=3 {
                self.place(p, stairs, x, 6 - i, 1 + i);
            }
            if i < 5 {
                for x in 1..=3 {
                    self.place(p, b.bricks, x, 5 - i, 1 + i);
                }
            }
        }
    }

    /// Croisement à cinq sorties (0x50b3300).
    fn five_crossing(&mut self, p: &Piece) {
        let b = self.b;
        let Shape::FiveCrossing {
            left_low,
            left_high,
            right_low,
            right_high,
        } = p.shape
        else {
            return;
        };
        let air = b.air;
        self.stones(p, (0, 0, 0), (9, 8, 10));
        self.door(p, p.door, 4, 3, 0);
        if left_low {
            self.fill(p, (0, 3, 1), (0, 5, 3), air, air);
        }
        if right_low {
            self.fill(p, (9, 3, 1), (9, 5, 3), air, air);
        }
        if left_high {
            self.fill(p, (0, 5, 7), (0, 7, 9), air, air);
        }
        if right_high {
            self.fill(p, (9, 5, 7), (9, 7, 9), air, air);
        }
        self.fill(p, (5, 1, 10), (7, 3, 10), air, air);
        self.stones(p, (1, 2, 1), (8, 2, 6));
        self.stones(p, (4, 1, 5), (4, 4, 9));
        self.stones(p, (8, 1, 5), (8, 4, 9));
        self.stones(p, (1, 4, 7), (3, 4, 9));
        self.stones(p, (1, 3, 5), (3, 3, 6));
        self.fill(p, (1, 3, 4), (3, 3, 4), b.brick_slab, air);
        self.fill(p, (1, 4, 6), (3, 4, 6), b.brick_slab, air);
        self.stones(p, (5, 1, 7), (7, 1, 8));
        self.fill(p, (5, 1, 9), (7, 1, 9), b.brick_slab, air);
        self.fill(p, (5, 2, 7), (7, 2, 7), b.brick_slab, air);
        self.fill(p, (4, 5, 7), (4, 5, 9), b.brick_slab, air);
        self.fill(p, (8, 5, 7), (8, 5, 9), b.brick_slab, air);
        self.fill(p, (5, 5, 7), (7, 5, 9), b.smooth_double_slab, air);
        let torch = self.torch(p, 2);
        self.place(p, torch, 6, 5, 6);
    }

    /// Bibliothèque (0x50b4280), à une ou deux galeries.
    fn library(&mut self, p: &Piece, tall: bool) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (13, if tall { 10 } else { 5 }, 14));
        self.door(p, p.door, 4, 1, 0);
        // `generateMaybeBox` (0xd361200) : un tirage par bloc, toile si le tirage vaut au plus 0,07.
        for y in 1..=4 {
            for x in 2..=11 {
                for z in 1..=13 {
                    if self.rng.next_float() <= 0.07 {
                        self.place(p, b.web, x, y, z);
                    }
                }
            }
        }
        let (east, west) = (self.torch(p, 1), self.torch(p, 3));
        for z in 1..=13 {
            let wall = if (z - 1) % 4 == 0 {
                b.planks
            } else {
                b.bookshelf
            };
            self.fill(p, (1, 1, z), (1, 4, z), wall, wall);
            self.fill(p, (12, 1, z), (12, 4, z), wall, wall);
            if wall == b.planks {
                self.place(p, east, 2, 3, z);
                self.place(p, west, 11, 3, z);
            }
            if tall {
                self.fill(p, (1, 6, z), (1, 9, z), wall, wall);
                self.fill(p, (12, 6, z), (12, 9, z), wall, wall);
            }
        }
        for z in (3..12).step_by(2) {
            for x in [3, 6, 9] {
                self.fill(p, (x, 1, z), (x + 1, 3, z), b.bookshelf, b.bookshelf);
            }
        }
        if tall {
            let (planks, fence) = (b.planks, b.fence);
            self.fill(p, (1, 5, 1), (3, 5, 13), planks, planks);
            self.fill(p, (10, 5, 1), (12, 5, 13), planks, planks);
            self.fill(p, (4, 5, 1), (9, 5, 2), planks, planks);
            self.fill(p, (4, 5, 12), (9, 5, 13), planks, planks);
            for (x, z) in [(9, 11), (8, 11), (9, 10)] {
                self.place(p, planks, x, 5, z);
            }
            self.fill(p, (3, 6, 2), (3, 6, 12), fence, fence);
            self.fill(p, (10, 6, 2), (10, 6, 10), fence, fence);
            self.fill(p, (4, 6, 2), (9, 6, 2), fence, fence);
            self.fill(p, (4, 6, 12), (8, 6, 12), fence, fence);
            for (x, z) in [(9, 11), (8, 11), (9, 10)] {
                self.place(p, fence, x, 6, z);
            }
            let ladder = b.ladder[facing_data(p.orientation, 3) as usize];
            for y in 1..=7 {
                self.place(p, ladder, 10, y, 13);
            }
            for (x, y, z) in [
                (6, 9, 7),
                (7, 9, 7),
                (6, 8, 7),
                (7, 8, 7),
                (6, 7, 7),
                (7, 7, 7),
                (5, 7, 7),
                (8, 7, 7),
                (6, 7, 6),
                (6, 7, 8),
                (7, 7, 6),
                (7, 7, 8),
            ] {
                self.place(p, fence, x, y, z);
            }
            for (x, z) in [(5, 7), (8, 7), (6, 6), (6, 8), (7, 6), (7, 8)] {
                self.place(p, b.torch[0], x, 8, z);
            }
        }
        let table = "loot_tables/chests/stronghold_library.json";
        self.chest(p, (3, 3, 5), 4, table);
        if tall {
            self.chest(p, (12, 8, 1), 2, table);
        }
    }

    /// Salle du portail (0x50b6180).
    fn portal_room(&mut self, p: &Piece) {
        let b = self.b;
        self.stones(p, (0, 0, 0), (10, 7, 15));
        self.door(p, Door::Grates, 4, 1, 0);
        self.stones(p, (1, 6, 1), (1, 6, 14));
        self.stones(p, (9, 6, 1), (9, 6, 14));
        self.stones(p, (2, 6, 1), (8, 6, 2));
        self.stones(p, (2, 6, 14), (8, 6, 14));
        self.stones(p, (1, 1, 1), (2, 1, 4));
        self.stones(p, (8, 1, 1), (9, 1, 4));
        self.fill(p, (1, 1, 1), (1, 1, 3), b.lava, b.lava);
        self.fill(p, (9, 1, 1), (9, 1, 3), b.lava, b.lava);
        self.stones(p, (3, 1, 8), (7, 1, 12));
        self.fill(p, (4, 1, 9), (6, 1, 11), b.lava, b.lava);
        for z in (3..14).step_by(2) {
            self.fill(p, (0, 3, z), (0, 4, z), b.iron_bars, b.iron_bars);
            self.fill(p, (10, 3, z), (10, 4, z), b.iron_bars, b.iron_bars);
        }
        for x in (2..9).step_by(2) {
            self.fill(p, (x, 3, 15), (x, 4, 15), b.iron_bars, b.iron_bars);
        }
        self.stones(p, (4, 1, 5), (6, 1, 7));
        self.stones(p, (4, 2, 6), (6, 2, 7));
        self.stones(p, (4, 3, 7), (6, 3, 7));
        let stairs = b.stairs[1][stairs_data(p.orientation, 3) as usize];
        for x in 4..=6 {
            self.place(p, stairs, x, 1, 4);
            self.place(p, stairs, x, 2, 5);
            self.place(p, stairs, x, 3, 6);
        }
        let eyes: [bool; 12] = std::array::from_fn(|_| self.rng.next_float() > 0.9);
        // Directions des cadres, tournés vers le centre de la salle : rangée de z = 8, de z = 12, de x = 3,
        // de x = 7.
        let ori = p.orientation as usize & 3;
        let rows = [
            (ori, [(4, 8), (5, 8), (6, 8)]),
            ([2, 3, 0, 1][ori], [(4, 12), (5, 12), (6, 12)]),
            ([3, 0, 3, 0][ori], [(3, 9), (3, 10), (3, 11)]),
            ([1, 2, 1, 2][ori], [(7, 9), (7, 10), (7, 11)]),
        ];
        let mut i = 0;
        for (dir, cells) in rows {
            for (x, z) in cells {
                self.place(p, b.frames[dir][usize::from(eyes[i])], x, 3, z);
                i += 1;
            }
        }
        if eyes.iter().all(|&e| e) {
            for z in 9..=11 {
                for x in 4..=6 {
                    self.place(p, b.end_portal, x, 3, z);
                }
            }
        }
        let (wx, wy, wz) = p.world(5, 3, 6);
        if self.canvas.get(wx, wy, wz).is_some() {
            self.canvas.set(wx, wy, wz, b.spawner);
            self.canvas.add_block_entity(BlockEntity::new_spawner(
                [wx, wy, wz],
                "minecraft:silverfish",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stronghold_blocks_exist() {
        let b = &*B;
        for id in [
            b.bricks,
            b.mossy,
            b.cracked,
            b.infested,
            b.brick_slab,
            b.smooth_slab,
            b.smooth_double_slab,
            b.cobblestone,
            b.planks,
            b.fence,
            b.bookshelf,
            b.web,
            b.iron_bars,
            b.water,
            b.lava,
            b.end_portal,
            b.spawner,
        ] {
            assert_ne!(id, BLOCKS.air);
        }
        for id in b.torch.iter().chain(b.button[2..].iter()) {
            assert_ne!(*id, BLOCKS.air);
        }
    }

    #[test]
    fn oriented_boxes_follow_bds() {
        // Couloir droit (5 × 5 × 7) vers le sud puis vers l'ouest, relevé dans la fabrique 0x50af3f0.
        let s = orient_box((10, 20, 30), (-1, -1, 0), (5, 5, 7), 0);
        assert_eq!((s.x0, s.x1, s.z0, s.z1), (9, 13, 30, 36));
        let w = orient_box((10, 20, 30), (-1, -1, 0), (5, 5, 7), 1);
        assert_eq!((w.x0, w.x1, w.z0, w.z1), (4, 10, 29, 33));
    }
}
