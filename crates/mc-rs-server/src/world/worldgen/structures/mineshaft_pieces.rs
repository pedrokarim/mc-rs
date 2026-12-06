//! Pièces des mines abandonnées (`MineshaftRoom`, `MineshaftCorridor`, `MineshaftCrossing`, `MineshaftStairs`
//! de BDS 1.26.52.3, Linux) : création récursive depuis la salle de départ, puis pose dans un chunk.
//!
//! Création (`MineshaftFeature` 0x4e49990, `generateAndAddPiece` 0x4e4a190, `addChildren` 0x4e4ad40,
//! 0x4e4b6a0, 0x4e4e660, 0x4e4f5e0) : la salle tire sa boîte, puis chaque pièce ajoute ses voisines en
//! profondeur d'abord, à 8 niveaux et 80 blocs de la salle au plus ; une pièce qui en recoupe une autre est
//! abandonnée (le couloir se raccourcit d'abord). La mine est ensuite descendue d'un seul bloc vers une
//! hauteur tirée sous le niveau de la mer ; celle de mesa (bois de chêne noir) est centrée entre le niveau de
//! la mer et la surface préliminaire.
//!
//! Pose (`postProcess` 0x4e4b360, 0x4e4c0e0, 0x4e4e970, 0x4e4f670) : BDS rejoue chaque pièce qui touche le
//! chunk, dans l'ordre de création, avec le générateur du chunk, et chaque écriture est bornée au chunk. Les
//! chemins décrits ici sont ceux d'un monde créé en 1.18 ou après (`BaseGameVersion` >= 1.18.0) : sol en
//! planches sous les couloirs, piliers de bûches jusqu'au sol, chaînes jusqu'au plafond ; la salle n'a pas
//! de sol de terre.

use super::canvas::{Canvas, BDS_SEA_LEVEL};
use super::piece::{block, next_boolean};
use crate::block::physics;
use crate::block_entities::{BlockEntity, PendingLoot};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::BedrockRandom;
use crate::world::worldgen::noise_chunk::{BiomeProbe, MAX_Y, MIN_Y};

/// Biomes de l'étiquette `mesa` de Bedrock (mine en bois de chêne noir, plus haute).
const MESA: [&str; 3] = ["badlands", "eroded_badlands", "wooded_badlands"];

/// Profondeur maximale de la création récursive.
const MAX_DEPTH: i32 = 8;

/// Distance horizontale maximale (en blocs) entre une pièce et le coin de la salle.
const MAX_DISTANCE: i32 = 80;

/// Boîte englobante, bornes comprises.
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
    fn intersects(&self, o: &Bounds) -> bool {
        self.x1 >= o.x0
            && self.x0 <= o.x1
            && self.z1 >= o.z0
            && self.z0 <= o.z1
            && self.y1 >= o.y0
            && self.y0 <= o.y1
    }

    fn offset_y(&mut self, dy: i32) {
        self.y0 += dy;
        self.y1 += dy;
    }

    fn encapsulate(&mut self, o: &Bounds) {
        self.x0 = self.x0.min(o.x0);
        self.y0 = self.y0.min(o.y0);
        self.z0 = self.z0.min(o.z0);
        self.x1 = self.x1.max(o.x1);
        self.y1 = self.y1.max(o.y1);
        self.z1 = self.z1.max(o.z1);
    }

    /// La colonne du chunk `(cx, cz)` recoupe-t-elle la boîte ?
    pub(super) fn touches_chunk(&self, cx: i32, cz: i32) -> bool {
        self.x0 <= cx * 16 + 15
            && self.x1 >= cx * 16
            && self.z0 <= cz * 16 + 15
            && self.z1 >= cz * 16
    }
}

#[derive(Debug)]
enum Kind {
    /// Salle de départ ; `entrances` : ouvertures vers les pièces voisines.
    Room {
        entrances: Vec<Bounds>,
    },
    Corridor {
        rails: bool,
        spider: bool,
        sections: i32,
    },
    /// Croisement ; `direction` : direction d'arrivée (l'orientation de la pièce reste nulle).
    Crossing {
        direction: u8,
        two_floors: bool,
    },
    Stairs,
}

/// Pièce : boîte dans le monde, orientation Bedrock (0 sud, 1 ouest, 2 nord, 3 est ; `None` pour la salle et
/// le croisement, qui travaillent en coordonnées du monde).
#[derive(Debug)]
pub(super) struct Piece {
    pub bounds: Bounds,
    orientation: Option<u8>,
    depth: i32,
    kind: Kind,
}

impl Piece {
    fn offset_y(&mut self, dy: i32) {
        self.bounds.offset_y(dy);
        if let Kind::Room { entrances } = &mut self.kind {
            for e in entrances {
                e.offset_y(dy);
            }
        }
    }

    /// `getWorldX` (0xd260440).
    fn wx(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(0) | Some(2) => self.bounds.x0 + x,
            Some(1) => self.bounds.x1 - z,
            Some(_) => self.bounds.x0 + z,
            None => x,
        }
    }

    fn wy(&self, y: i32) -> i32 {
        match self.orientation {
            Some(_) => self.bounds.y0 + y,
            None => y,
        }
    }

    /// `getWorldZ` (0xd260470).
    fn wz(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(0) => self.bounds.z0 + z,
            Some(1) | Some(3) => self.bounds.z0 + x,
            Some(_) => self.bounds.z1 - z,
            None => z,
        }
    }

    fn world(&self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        (self.wx(x, z), self.wy(y), self.wz(x, z))
    }
}

/// Une mine : ses pièces dans l'ordre de création (la salle d'abord) et leur boîte commune.
#[derive(Debug)]
pub(super) struct Mineshaft {
    pub mesa: bool,
    pub pieces: Vec<Piece>,
    pub bounds: Bounds,
}

/// Création de la mine du chunk de départ `(cx, cz)` ; `rng` est le générateur du test de départ, repris là
/// où ce test l'a laissé (BDS passe le même objet de `isFeatureChunk` à la création).
pub(super) fn create(rng: &mut BedrockRandom, probe: &BiomeProbe, cx: i32, cz: i32) -> Mineshaft {
    let mesa = MESA.contains(&probe.name(cx * 16, 0, cz * 16));
    let (x0, z0) = (cx * 16 + 2, cz * 16 + 2);
    // Les trois tirages servent dans l'ordre z, y, x.
    let dz = rng.next_int(6);
    let dy = rng.next_int(6);
    let dx = rng.next_int(6);
    let room = Bounds {
        x0,
        y0: 50,
        z0,
        x1: x0 + 7 + dx,
        y1: 54 + dy,
        z1: z0 + 7 + dz,
    };
    let mut b = Builder {
        rng,
        pieces: vec![Piece {
            bounds: room,
            orientation: None,
            depth: 0,
            kind: Kind::Room {
                entrances: Vec::new(),
            },
        }],
        room_chance: if mesa { 0.5 } else { 1.0 },
    };
    b.room_children();
    let Builder {
        rng, mut pieces, ..
    } = b;
    let mut bounds = pieces[0].bounds;
    for p in &pieces[1..] {
        bounds.encapsulate(&p.bounds);
    }
    let dy = if mesa {
        // Hauteur tirée entre le niveau de la mer et la surface préliminaire au centre, puis centrée.
        let cx = bounds.x0 + ((bounds.x1 - bounds.x0 + 1) >> 1);
        let cz = bounds.z0 + ((bounds.z1 - bounds.z0 + 1) >> 1);
        let surface = probe.surface_y((cx >> 2) << 2, (cz >> 2) << 2);
        let mut y = BDS_SEA_LEVEL;
        if BDS_SEA_LEVEL < surface {
            y += rng.next_int(surface - BDS_SEA_LEVEL + 1);
        }
        y - (((bounds.y1 - bounds.y0 + 1) >> 1) + bounds.y0)
    } else {
        // `moveBelowSeaLevel` : sommet tiré entre le bas du monde + la hauteur et le niveau de la mer - 10.
        let mut top = MIN_Y + (bounds.y1 - bounds.y0 + 1) + 1;
        let limit = BDS_SEA_LEVEL - 10;
        if top < limit {
            top += rng.next_int(limit - top);
        }
        top - bounds.y1
    };
    for p in &mut pieces {
        p.offset_y(dy);
    }
    bounds.offset_y(dy);
    Mineshaft {
        mesa,
        pieces,
        bounds,
    }
}

struct Builder<'a> {
    rng: &'a mut BedrockRandom,
    pieces: Vec<Piece>,
    room_chance: f32,
}

impl Builder<'_> {
    fn collides(&self, b: &Bounds) -> bool {
        self.pieces.iter().any(|p| p.bounds.intersects(b))
    }

    /// `generateAndAddPiece` : pièce tirée au hasard à l'entrée `(x, y, z)`, ajoutée puis développée.
    fn generate(&mut self, x: i32, y: i32, z: i32, dir: u8, depth: i32) -> Option<usize> {
        if depth > MAX_DEPTH {
            return None;
        }
        let start = self.pieces[0].bounds;
        if (start.x0 - x).abs() > MAX_DISTANCE || (start.z0 - z).abs() > MAX_DISTANCE {
            return None;
        }
        let depth = depth + 1;
        let r = self.rng.next_int(100);
        let piece = if r >= 80 {
            self.crossing(x, y, z, dir, depth)
        } else if r >= 70 {
            self.stairs(x, y, z, dir, depth)
        } else {
            self.corridor(x, y, z, dir, depth)
        }?;
        self.pieces.push(piece);
        let idx = self.pieces.len() - 1;
        match self.pieces[idx].kind {
            Kind::Corridor { .. } => self.corridor_children(idx),
            Kind::Crossing { .. } => self.crossing_children(idx),
            Kind::Stairs => self.stairs_children(idx),
            Kind::Room { .. } => {}
        }
        Some(idx)
    }

    fn crossing(&mut self, x: i32, y: i32, z: i32, dir: u8, depth: i32) -> Option<Piece> {
        let two_floors = self.rng.next_int(4) == 0;
        let (x0, x1, z0, z1) = match dir {
            0 => (x - 1, x + 3, z, z + 4),
            1 => (x - 4, x, z - 1, z + 3),
            2 => (x - 1, x + 3, z - 4, z),
            _ => (x, x + 4, z - 1, z + 3),
        };
        let bounds = Bounds {
            x0,
            y0: y,
            z0,
            x1,
            y1: y + 2 + if two_floors { 4 } else { 0 },
            z1,
        };
        if self.collides(&bounds) {
            return None;
        }
        Some(Piece {
            bounds,
            orientation: None,
            depth,
            kind: Kind::Crossing {
                direction: dir,
                two_floors,
            },
        })
    }

    fn stairs(&mut self, x: i32, y: i32, z: i32, dir: u8, depth: i32) -> Option<Piece> {
        let (x0, x1, z0, z1) = match dir {
            0 => (x, x + 2, z, z + 8),
            1 => (x - 8, x, z, z + 2),
            2 => (x, x + 2, z - 8, z),
            _ => (x, x + 8, z, z + 2),
        };
        let bounds = Bounds {
            x0,
            y0: y - 5,
            z0,
            x1,
            y1: y + 2,
            z1,
        };
        if self.collides(&bounds) {
            return None;
        }
        Some(Piece {
            bounds,
            orientation: Some(dir),
            depth,
            kind: Kind::Stairs,
        })
    }

    fn corridor(&mut self, x: i32, y: i32, z: i32, dir: u8, depth: i32) -> Option<Piece> {
        let mut count = self.rng.next_int(3) + 2;
        let bounds = loop {
            let len = count * 5;
            let (x0, x1, z0, z1) = match dir {
                0 => (x, x + 2, z, z + len - 1),
                1 => (x - len + 1, x, z, z + 2),
                2 => (x, x + 2, z - len + 1, z),
                _ => (x, x + len - 1, z, z + 2),
            };
            let b = Bounds {
                x0,
                y0: y,
                z0,
                x1,
                y1: y + 2,
                z1,
            };
            if !self.collides(&b) {
                break b;
            }
            if count < 2 {
                return None;
            }
            count -= 1;
        };
        let rails = self.rng.next_int(3) == 0;
        let spider = !rails && self.rng.next_int(23) == 0;
        let length = if dir & !2 == 0 {
            bounds.z1 - bounds.z0 + 1
        } else {
            bounds.x1 - bounds.x0 + 1
        };
        Some(Piece {
            bounds,
            orientation: Some(dir),
            depth,
            kind: Kind::Corridor {
                rails,
                spider,
                sections: length / 5,
            },
        })
    }

    /// Voisines de la salle (0x4e4ad40) : ouvertures tirées le long de chaque côté, nord, sud, ouest, est.
    fn room_children(&mut self) {
        let room = self.pieces[0].bounds;
        let depth = self.pieces[0].depth;
        if self.rng.next_float() > self.room_chance {
            return;
        }
        let y_range = (room.y1 - room.y0 + 1).max(5) - 4;
        let x_span = room.x1 - room.x0 + 1;
        let z_span = room.z1 - room.z0 + 1;
        let mut entrances = Vec::new();
        // Côtés nord puis sud : le long de x.
        for north in [true, false] {
            let mut k = 0;
            while k < x_span {
                let r = self.rng.next_int(x_span);
                if k + r + 3 > x_span {
                    break;
                }
                let dy = self.rng.next_int(y_range);
                let (z, dir) = if north {
                    (room.z0 - 1, 2)
                } else {
                    (room.z1 + 1, 0)
                };
                if let Some(c) = self.generate(room.x0 + r + k, room.y0 + dy + 1, z, dir, depth) {
                    let cb = self.pieces[c].bounds;
                    let (z0, z1) = if north {
                        (room.z0, room.z0 + 1)
                    } else {
                        (room.z1 - 1, room.z1)
                    };
                    entrances.push(Bounds {
                        x0: cb.x0,
                        y0: cb.y0,
                        z0,
                        x1: cb.x1,
                        y1: cb.y1,
                        z1,
                    });
                }
                k += r + 4;
            }
        }
        // Côtés ouest puis est : le long de z.
        for west in [true, false] {
            let mut k = 0;
            while k < z_span {
                let r = self.rng.next_int(z_span);
                if k + r + 3 > z_span {
                    break;
                }
                let dy = self.rng.next_int(y_range);
                let (x, dir) = if west {
                    (room.x0 - 1, 1)
                } else {
                    (room.x1 + 1, 3)
                };
                if let Some(c) = self.generate(x, room.y0 + dy + 1, room.z0 + r + k, dir, depth) {
                    let cb = self.pieces[c].bounds;
                    let (x0, x1) = if west {
                        (room.x0, room.x0 + 1)
                    } else {
                        (room.x1 - 1, room.x1)
                    };
                    entrances.push(Bounds {
                        x0,
                        y0: cb.y0,
                        z0: cb.z0,
                        x1,
                        y1: cb.y1,
                        z1: cb.z1,
                    });
                }
                k += r + 4;
            }
        }
        if let Kind::Room { entrances: e } = &mut self.pieces[0].kind {
            *e = entrances;
        }
    }

    /// Voisines d'un couloir (0x4e4b6a0) : une suite au bout, puis des embranchements latéraux.
    fn corridor_children(&mut self, idx: usize) {
        let (b, depth) = (self.pieces[idx].bounds, self.pieces[idx].depth);
        let orient = self.pieces[idx].orientation.unwrap_or(0);
        let j = self.rng.next_int(4);
        let (x, y, z, dir) = match orient {
            0 => match j {
                0 | 1 => (b.x0, b.y0 - 1 + self.rng.next_int(3), b.z1 + 1, 0),
                2 => (b.x0 - 1, b.y0 - 1 + self.rng.next_int(3), b.z1 - 3, 1),
                _ => (b.x1 + 1, b.y0 - 1 + self.rng.next_int(3), b.z1 - 3, 3),
            },
            1 => match j {
                0 | 1 => (b.x0 - 1, b.y0 - 1 + self.rng.next_int(3), b.z0, 1),
                2 => (b.x0, b.y0 - 1 + self.rng.next_int(3), b.z0 - 1, 2),
                _ => (b.x0, b.y0 - 1 + self.rng.next_int(3), b.z1 + 1, 0),
            },
            2 => match j {
                0 | 1 => (b.x0, b.y0 - 1 + self.rng.next_int(3), b.z0 - 1, 2),
                2 => (b.x0 - 1, b.y0 - 1 + self.rng.next_int(3), b.z0, 1),
                _ => (b.x1 + 1, b.y0 - 1 + self.rng.next_int(3), b.z0, 3),
            },
            _ => match j {
                0 | 1 => (b.x1 + 1, b.y0 - 1 + self.rng.next_int(3), b.z0, 3),
                2 => (b.x1 - 3, b.y0 - 1 + self.rng.next_int(3), b.z0 - 1, 2),
                _ => (b.x1 - 3, b.y0 - 1 + self.rng.next_int(3), b.z1 + 1, 0),
            },
        };
        self.generate(x, y, z, dir, depth);
        if depth >= MAX_DEPTH {
            return;
        }
        if orient & !2 == 0 {
            let mut k = b.z0 + 6;
            while k <= b.z1 {
                match self.rng.next_int(5) {
                    1 => {
                        self.generate(b.x1 + 1, b.y0, k - 3, 3, depth + 1);
                    }
                    0 => {
                        self.generate(b.x0 - 1, b.y0, k - 3, 1, depth + 1);
                    }
                    _ => {}
                }
                k += 5;
            }
        } else {
            let mut k = b.x0 + 6;
            while k <= b.x1 {
                match self.rng.next_int(5) {
                    1 => {
                        self.generate(k - 3, b.y0, b.z1 + 1, 0, depth + 1);
                    }
                    0 => {
                        self.generate(k - 3, b.y0, b.z0 - 1, 2, depth + 1);
                    }
                    _ => {}
                }
                k += 5;
            }
        }
    }

    /// Voisines d'un croisement (0x4e4e660) : trois sorties selon la direction d'arrivée, et quatre sorties
    /// tirées à l'étage d'un croisement double.
    fn crossing_children(&mut self, idx: usize) {
        let (b, depth) = (self.pieces[idx].bounds, self.pieces[idx].depth);
        let Kind::Crossing {
            direction,
            two_floors,
        } = self.pieces[idx].kind
        else {
            return;
        };
        let north = (b.x0 + 1, b.y0, b.z0 - 1, 2);
        let south = (b.x0 + 1, b.y0, b.z1 + 1, 0);
        let west = (b.x0 - 1, b.y0, b.z0 + 1, 1);
        let east = (b.x1 + 1, b.y0, b.z0 + 1, 3);
        let exits = match direction {
            0 => [south, west, east],
            1 => [north, south, west],
            2 => [north, west, east],
            _ => [north, south, east],
        };
        for (x, y, z, dir) in exits {
            self.generate(x, y, z, dir, depth);
        }
        if two_floors {
            let up = b.y0 + 4;
            for (x, z, dir) in [
                (b.x0 + 1, b.z0 - 1, 2),
                (b.x0 - 1, b.z0 + 1, 1),
                (b.x1 + 1, b.z0 + 1, 3),
                (b.x0 + 1, b.z1 + 1, 0),
            ] {
                if next_boolean(self.rng) {
                    self.generate(x, up, z, dir, depth);
                }
            }
        }
    }

    /// Voisine d'un escalier (0x4e4f5e0) : la suite au pied de la descente.
    fn stairs_children(&mut self, idx: usize) {
        let (b, depth) = (self.pieces[idx].bounds, self.pieces[idx].depth);
        let (x, z, dir) = match self.pieces[idx].orientation.unwrap_or(0) {
            0 => (b.x0, b.z1 + 1, 0),
            1 => (b.x0 - 1, b.z0, 1),
            2 => (b.x0, b.z0 - 1, 2),
            _ => (b.x1 + 1, b.z0, 3),
        };
        self.generate(x, b.y0, z, dir, depth);
    }
}

/// Blocs de la mine.
struct Blocks {
    air: u32,
    log: u32,
    planks: u32,
    fence: u32,
    web: u32,
    chain: u32,
    bedrock: u32,
    spawner: u32,
    /// Rail nord-sud puis est-ouest.
    rails: [u32; 2],
    /// Torche par donnée héritée 1 à 4 (indice 0 inutilisé).
    torches: [u32; 5],
}

impl Blocks {
    fn new(mesa: bool) -> Self {
        let wood = if mesa { "dark_oak" } else { "oak" };
        Self {
            air: BLOCKS.air,
            log: block(&format!("minecraft:{wood}_log[pillar_axis=y]")),
            planks: block(&format!("minecraft:{wood}_planks")),
            fence: block(&format!("minecraft:{wood}_fence")),
            web: block("minecraft:web"),
            chain: block("minecraft:iron_chain[pillar_axis=y]"),
            bedrock: block("minecraft:bedrock"),
            spawner: block("minecraft:mob_spawner"),
            rails: [
                block("minecraft:rail[rail_direction=0]"),
                block("minecraft:rail[rail_direction=1]"),
            ],
            torches: [
                BLOCKS.air,
                block("minecraft:torch[torch_facing_direction=west]"),
                block("minecraft:torch[torch_facing_direction=east]"),
                block("minecraft:torch[torch_facing_direction=north]"),
                block("minecraft:torch[torch_facing_direction=south]"),
            ],
        }
    }
}

fn is_liquid(id: u32) -> bool {
    is_water(id) || is_lava(id)
}

fn is_water(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some("minecraft:water" | "minecraft:flowing_water")
    )
}

fn is_lava(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some("minecraft:lava" | "minecraft:flowing_lava")
    )
}

/// `isReplaceableByStructures` (0xd261ff0) : air, liquide, lichen lumineux, herbe marine, herbe.
///
/// shortcut: le dernier bloc de la liste de BDS (0xf70db80) n'est pas identifié, à reprendre si un pilier
/// s'arrête sur une plante où BDS le prolonge.
fn see_through(id: u32) -> bool {
    id == BLOCKS.air
        || is_liquid(id)
        || matches!(
            BLOCKS.name_for(id),
            Some("minecraft:glow_lichen" | "minecraft:seagrass" | "minecraft:short_grass")
        )
}

/// Résultat de `isInInvalidLocation` pour une pièce dans un chunk.
enum Validity {
    Valid,
    /// Liquide sur une face de la boîte de la pièce (bornée au chunk).
    Liquid,
    /// Biome de la deep dark (identifiant Bedrock 190) au centre de la boîte bornée au chunk.
    DeepDark,
}

/// Pose de la mine dans le chunk du `canvas`.
struct Pose<'c, 'g> {
    canvas: &'c mut Canvas<'g>,
    probe: &'c BiomeProbe,
    rng: &'c mut BedrockRandom,
    b: Blocks,
}

/// Pose dans le `canvas` les pièces de `mine` qui touchent son chunk, avec `rng`, le générateur du chunk.
///
/// shortcut: BDS garde sur la pièce l'araignée déjà posée (`hasPlacedSpider`) d'un chunk à l'autre, dans un
/// ordre de chunks qui dépend du chargement ; ici chaque chunk part d'un couloir sans araignée, à reprendre si
/// un générateur de mine mal placé ou en double est relevé.
pub(super) fn place(
    canvas: &mut Canvas,
    probe: &BiomeProbe,
    rng: &mut BedrockRandom,
    mine: &Mineshaft,
) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let mut pose = Pose {
        canvas,
        probe,
        rng,
        b: Blocks::new(mine.mesa),
    };
    for p in &mine.pieces {
        if !p.bounds.touches_chunk(cx, cz) {
            continue;
        }
        match pose.validity(p) {
            Validity::Valid => {}
            Validity::Liquid => {
                // Liquide au bord de la pièce dans ce chunk : seul reste le sol, que BDS écrit depuis les
                // autres chunks de la pièce.
                //
                // shortcut: la pièce est supposée valide dans au moins un autre de ses chunks dès qu'elle
                // en touche un autre (leurs liquides ne sont pas lus), à reprendre si des sols de planches
                // apparaissent sous une pièce entièrement noyée.
                if p.bounds.x0 >> 4 != p.bounds.x1 >> 4 || p.bounds.z0 >> 4 != p.bounds.z1 >> 4 {
                    pose.floor(p);
                }
                continue;
            }
            Validity::DeepDark => continue,
        }
        match &p.kind {
            Kind::Room { entrances } => pose.room(p, entrances),
            Kind::Corridor {
                rails,
                spider,
                sections,
            } => pose.corridor(p, *rails, *spider, *sections),
            Kind::Crossing { two_floors, .. } => pose.crossing(p, *two_floors),
            Kind::Stairs => pose.stairs(p),
        }
    }
}

/// Table de butin des wagonnets à coffre des couloirs.
const MINECART_LOOT: &str = "loot_tables/chests/abandoned_mineshaft.json";

/// Wagonnets à coffre de la mine `mine` qui tombent dans le chunk du `canvas` (`postProcessMobsAt` des couloirs,
/// 0x4f4bd40), tirés dans `rng`, le générateur des créatures du chunk. Chaque section `n` d'un couloir tire deux
/// `nextInt(100)`, pour les cases locales (2, 0, 5n + 1) puis (0, 0, 5n + 3), et pose un wagonnet sur un tirage
/// nul. Tous les couloirs de la mine tirent, même hors du chunk. Les dix wagonnets relevés sur BDS autour d'une
/// chambre d'épreuves sont sur ces cases.
pub(super) fn place_minecarts(canvas: &mut Canvas, rng: &mut BedrockRandom, mine: &Mineshaft) {
    let rails = [
        block("minecraft:rail[rail_direction=0]"),
        block("minecraft:rail[rail_direction=1]"),
    ];
    for p in &mine.pieces {
        let Kind::Corridor { sections, .. } = p.kind else {
            continue;
        };
        for n in 0..sections {
            let z = 5 * n + 3;
            for (x, z) in [(2, z - 2), (0, z)] {
                if rng.next_int(100) == 0 {
                    chest_minecart(canvas, rng, p, &rails, x, z);
                }
            }
        }
    }
}

/// `createChestMinecart` (0xd355060) : case d'air dans le chunk, bloc dessous non vide, rail droit d'axe tiré
/// (`nextBoolean`, tourné d'un quart pour une pièce est-ouest, 0xd354f10), wagonnet aux coordonnées entières de
/// la case, graine de butin (`nextInt`).
///
/// shortcut: BDS accepte aussi la colonne x ou z qui suit le chunk (borne incluse, 0xd351430) et lit son bloc
/// chez le voisin ; ici le wagonnet doit tomber dans le chunk, à reprendre si un wagonnet de bord manque.
fn chest_minecart(
    canvas: &mut Canvas,
    rng: &mut BedrockRandom,
    p: &Piece,
    rails: &[u32; 2],
    x: i32,
    z: i32,
) {
    let (wx, wy, wz) = p.world(x, 0, z);
    if canvas.get(wx, wy, wz) != Some(BLOCKS.air) {
        return;
    }
    if canvas.get(wx, wy - 1, wz).is_none_or(|b| b == BLOCKS.air) {
        return;
    }
    let axis = next_boolean(rng) as usize ^ (p.orientation.unwrap_or(0) as usize & 1);
    canvas.set(wx, wy, wz, rails[axis]);
    canvas
        .mobs
        .push(crate::world::worldgen::structures::StructureMob {
            identifier: "minecraft:chest_minecart".to_string(),
            event: None,
            position: [wx as f32, wy as f32, wz as f32],
            loot: Some(PendingLoot {
                table: MINECART_LOOT.to_string(),
                seed: rng.next_int_unbounded(),
            }),
            template: false,
            unique_in_chunk: None,
        });
}

impl Pose<'_, '_> {
    /// Bloc du chunk, l'air au-delà (lecture bornée de BDS).
    fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        self.canvas.get(x, y, z).unwrap_or(self.b.air)
    }

    /// Bloc du monde, au besoin au-delà du chunk (lecture non bornée de BDS).
    ///
    /// shortcut: au-delà du chunk, le terrain est réduit à pierre sous la surface et air au-dessus (sans
    /// grottes ni pièces des autres chunks), à reprendre si des soutènements manquent ou sont en trop aux
    /// bords des chunks.
    fn world_block(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if let Some(id) = self.canvas.get(x, y, z) {
            return id;
        }
        if y < self.canvas.above_top_solid(x, z) {
            BLOCKS.stone
        } else {
            self.b.air
        }
    }

    /// Hauteur de la colonne (carte des hauteurs du chunk de BDS : au-dessus du plus haut bloc non vide, eau
    /// comprise).
    ///
    /// shortcut: lue sur la surface du terrain avant grottes, l'eau comptée jusqu'au niveau de la mer
    /// seulement, à reprendre si une mine de mesa affleurante diffère de BDS par ses toiles ou ses rails.
    fn height(&mut self, x: i32, z: i32) -> i32 {
        self.canvas.above_top_solid(x, z).max(BDS_SEA_LEVEL)
    }

    /// Le bloc `(x, y, z)` du monde est-il sous la carte des hauteurs (`isInterior` de BDS) ?
    fn under_sky(&mut self, x: i32, y: i32, z: i32) -> bool {
        y < MAX_Y && (y < MIN_Y || y < self.height(x, z))
    }

    /// `isInInvalidLocation` (0x4e4bf70 puis 0xd2601f0), sur la boîte de la pièce élargie d'un bloc et bornée
    /// au chunk : biome de la deep dark en son centre, ou liquide sur l'une de ses faces.
    fn validity(&self, p: &Piece) -> Validity {
        let (cx0, cz0) = (self.canvas.chunk_x * 16, self.canvas.chunk_z * 16);
        let b = &p.bounds;
        let (x0, y0, z0) = (
            (b.x0 - 1).max(cx0),
            (b.y0 - 1).max(MIN_Y),
            (b.z0 - 1).max(cz0),
        );
        let (x1, y1, z1) = (
            (b.x1 + 1).min(cx0 + 15),
            (b.y1 + 1).min(MAX_Y - 1),
            (b.z1 + 1).min(cz0 + 15),
        );
        if self.probe.name((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2) == "deep_dark" {
            return Validity::DeepDark;
        }
        for x in x0.min(x1)..=x0.max(x1) {
            for y in y0.min(y1)..=y0.max(y1) {
                for z in z0.min(z1)..=z0.max(z1) {
                    let face = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                    if face && is_liquid(self.get(x, y, z)) {
                        return Validity::Liquid;
                    }
                }
            }
        }
        Validity::Valid
    }

    /// `placeBlock` (0xd2604a0) au point local, si le bloc en place n'est pas du bois, une barrière, une
    /// chaîne ou de la bedrock (`canBeReplaced` de la mine, 0x4e4ab30).
    fn place(&mut self, p: &Piece, id: u32, x: i32, y: i32, z: i32) {
        let (wx, wy, wz) = p.world(x, y, z);
        let Some(cur) = self.canvas.get(wx, wy, wz) else {
            return;
        };
        let b = &self.b;
        if cur == b.planks || cur == b.log || cur == b.fence || cur == b.chain || cur == b.bedrock {
            return;
        }
        self.canvas.set(wx, wy, wz, id);
    }

    /// `generateBox` (0xd260890) sans sélecteur : `edge` sur les faces, `fill` dedans.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &mut self,
        p: &Piece,
        (x0, y0, z0): (i32, i32, i32),
        (x1, y1, z1): (i32, i32, i32),
        edge: u32,
        fill: u32,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let on_edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(p, if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    /// `generateMaybeBox` (0xd261200) : un `nextFloat()` par position de la boîte, dans le chunk ou non ; le
    /// bloc est posé si le tirage vaut au plus `chance` (et, avec `under_sky`, si le bloc du dessus est sous
    /// la carte des hauteurs). Ordre : y, puis x, puis z.
    #[allow(clippy::too_many_arguments)]
    fn maybe_fill(
        &mut self,
        p: &Piece,
        chance: f32,
        (x0, y0, z0): (i32, i32, i32),
        (x1, y1, z1): (i32, i32, i32),
        edge: u32,
        fill: u32,
        under_sky: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if self.rng.next_float() > chance {
                        continue;
                    }
                    if under_sky {
                        let (wx, wy, wz) = p.world(x, y + 1, z);
                        if !self.under_sky(wx, wy, wz) {
                            continue;
                        }
                    }
                    let on_edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(p, if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    /// Salle (0x4e4b360) : vide sur trois blocs, ouvertures, puis voûte en demi-sphère.
    fn room(&mut self, p: &Piece, entrances: &[Bounds]) {
        let b = p.bounds;
        let air = self.b.air;
        self.fill(
            p,
            (b.x0, b.y0 + 1, b.z0),
            (b.x1, (b.y0 + 3).min(b.y1), b.z1),
            air,
            air,
        );
        for e in entrances {
            self.fill(p, (e.x0, e.y1 - 2, e.z0), (e.x1, e.y1, e.z1), air, air);
        }
        self.upper_half_sphere(p, (b.x0, b.y0 + 4, b.z0), (b.x1, b.y1, b.z1), air);
    }

    /// `generateUpperHalfSphere` (0xd261ba0), calcul en flottants 32 bits comme BDS.
    fn upper_half_sphere(
        &mut self,
        p: &Piece,
        (x0, y0, z0): (i32, i32, i32),
        (x1, y1, z1): (i32, i32, i32),
        id: u32,
    ) {
        if y0 > y1 || x0 > x1 || z0 > z1 {
            return;
        }
        let height = (y1 - y0 + 1) as f32;
        let hx = (x1 - x0 + 1) as f32 * 0.5;
        let hz = (z1 - z0 + 1) as f32 * 0.5;
        for y in y0..=y1 {
            let fy = (y - y0) as f32 / height;
            for x in x0..=x1 {
                let fx = (x as f32 - (x0 as f32 + hx)) / hx;
                for z in z0..=z1 {
                    let fz = (z as f32 - (z0 as f32 + hz)) / hz;
                    if fz * fz + fx * fx + fy * fy <= 1.05 {
                        self.place(p, id, x, y, z);
                    }
                }
            }
        }
    }

    /// Couloir (0x4e4c0e0).
    fn corridor(&mut self, p: &Piece, rails: bool, spider: bool, sections: i32) {
        let m = sections * 5 - 1;
        let air = self.b.air;
        self.fill(p, (0, 0, 0), (2, 1, m), air, air);
        self.maybe_fill(p, 0.8, (0, 2, 0), (2, 2, m), air, air, false);
        if spider {
            let web = self.b.web;
            self.maybe_fill(p, 0.6, (0, 0, 0), (2, 1, m), web, air, true);
        }
        let orient = p.orientation.unwrap_or(0) as usize;
        let mut spider_placed = false;
        for n in 0..sections {
            let o = n * 5 + 2;
            self.support(p, o, orient);
            // Toiles : le test « sous le ciel » porte sur la colonne `z`, la toile sur `z - 1` (BDS).
            for (chance, x, z) in [
                (0.1, 0, o),
                (0.1, 2, 5 * n + 1),
                (0.1, 0, 5 * n + 3),
                (0.1, 2, 5 * n + 3),
                (0.05, 0, 5 * n),
                (0.05, 2, 5 * n),
                (0.05, 0, 5 * n + 4),
                (0.05, 2, 5 * n + 4),
            ] {
                let (wx, wy, wz) = p.world(x, 3, z);
                if self.under_sky(wx, wy, wz) {
                    self.maybe_web(p, chance, x, 2, z - 1);
                }
            }
            if spider && !spider_placed {
                let q = 5 * n + 1 + self.rng.next_int(3);
                let (wx, wy, wz) = p.world(1, 0, q);
                if self.canvas.get(wx, wy, wz).is_some() && self.under_sky(wx, wy, wz) {
                    spider_placed = true;
                    self.canvas.set(wx, wy, wz, self.b.spawner);
                    self.canvas.add_block_entity(BlockEntity::new_spawner(
                        [wx, wy, wz],
                        "minecraft:cave_spider",
                    ));
                }
            }
        }
        self.floor(p);
        let mut pillars = vec![(0, 2), (2, 2)];
        if sections > 1 {
            pillars.extend([(0, m - 2), (2, m - 2)]);
        }
        for (x, z) in pillars {
            let (wx, wy, wz) = p.world(x, -1, z);
            if self.get(wx, wy, wz) == self.b.planks {
                self.pillar(wx, wy, wz);
            }
        }
        if rails && sections > 0 {
            let rail = self.b.rails[orient & 1];
            for z in 0..sections * 5 {
                let (wx, wy, wz) = p.world(1, -1, z);
                let below = self.get(wx, wy, wz);
                if below == self.b.air || !physics::is_solid(below) {
                    continue;
                }
                let chance = if self.under_sky(wx, wy + 1, wz) {
                    0.7
                } else {
                    0.9
                };
                if self.rng.next_float() < chance {
                    self.place(p, rail, 1, 0, z);
                }
            }
        }
    }

    /// Soutènement d'une section : rien si l'un des trois blocs au-dessus du plafond est de l'air (lecture
    /// non bornée) ; sinon deux poteaux de barrière, une traverse (entière trois fois sur quatre, avec deux
    /// torches tirées), ou ses deux bouts seulement.
    fn support(&mut self, p: &Piece, o: i32, orient: usize) {
        let air = self.b.air;
        for x in 0..=2 {
            let (wx, wy, wz) = p.world(x, 3, o);
            if self.world_block(wx, wy, wz) == air {
                return;
            }
        }
        let (fence, planks) = (self.b.fence, self.b.planks);
        self.fill(p, (0, 0, o), (0, 1, o), fence, air);
        self.fill(p, (2, 0, o), (2, 1, o), fence, air);
        if self.rng.next_int(4) == 0 {
            self.fill(p, (0, 2, o), (0, 2, o), planks, air);
            self.fill(p, (2, 2, o), (2, 2, o), planks, air);
            return;
        }
        self.fill(p, (0, 2, o), (2, 2, o), planks, air);
        // Données de torche des tables de BDS (0x14e1830 et 0x16411c0) selon l'orientation.
        const BEFORE: [usize; 4] = [4, 1, 3, 2];
        const AFTER: [usize; 4] = [3, 2, 4, 1];
        let torch = self.b.torches[BEFORE[orient]];
        if self.rng.next_float() < 0.05 {
            self.place(p, torch, 1, 2, o - 1);
        }
        let torch = self.b.torches[AFTER[orient]];
        if self.rng.next_float() < 0.05 {
            self.place(p, torch, 1, 2, o + 1);
        }
    }

    /// `maybePlaceCobWeb` (0xd2617a0) : un tirage ; la toile est posée si au moins deux de ses six voisins
    /// sont des blocs non vides du chunk.
    fn maybe_web(&mut self, p: &Piece, chance: f32, x: i32, y: i32, z: i32) {
        if self.rng.next_float() >= chance {
            return;
        }
        let (wx, wy, wz) = p.world(x, y, z);
        let solid = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ]
        .iter()
        .filter(|(dx, dy, dz)| {
            self.canvas
                .get(wx + dx, wy + dy, wz + dz)
                .is_some_and(|id| id != self.b.air)
        })
        .count();
        if solid >= 2 {
            let web = self.b.web;
            self.place(p, web, x, y, z);
        }
    }

    /// `fillPillarDownOrChainUp` (0x4e4e1f0) sous la planche `(x, y, z)` : pilier de bûches jusqu'au premier
    /// bloc porteur à 11 blocs au plus, sinon barrière et chaînes jusqu'au premier bloc où s'accrocher à 20
    /// blocs au plus.
    fn pillar(&mut self, x: i32, y: i32, z: i32) {
        let (mut down, mut up) = (true, true);
        let mut j = 1;
        while down || up {
            if down {
                let cur = self.get(x, y - j, z);
                if !see_through(cur) || is_lava(cur) {
                    down = false;
                    if BLOCKS.name_for(cur) != Some("minecraft:rail") && !is_lava(cur) {
                        for yy in y - j + 1..y {
                            self.canvas.set(x, yy, z, self.b.log);
                        }
                        return;
                    }
                } else if j > 10 {
                    down = false;
                } else {
                    down = MIN_Y + 1 < y - j;
                }
            }
            if up {
                let cur = self.get(x, y + j, z);
                let open = see_through(cur);
                if !open && hangs_chain(cur) {
                    self.canvas.set(x, y + 1, z, self.b.fence);
                    for yy in y + 2..y + j {
                        self.canvas.set(x, yy, z, self.b.chain);
                    }
                    return;
                }
                up = open && y + j < MAX_Y - 1 && j < 21;
            }
            j += 1;
        }
    }

    /// Croisement (0x4e4e970).
    fn crossing(&mut self, p: &Piece, two_floors: bool) {
        let b = p.bounds;
        let air = self.b.air;
        if two_floors {
            self.fill(
                p,
                (b.x0 + 1, b.y0, b.z0),
                (b.x1 - 1, b.y0 + 2, b.z1),
                air,
                air,
            );
            self.fill(
                p,
                (b.x0, b.y0, b.z0 + 1),
                (b.x1, b.y0 + 2, b.z1 - 1),
                air,
                air,
            );
            self.fill(
                p,
                (b.x0 + 1, b.y1 - 2, b.z0),
                (b.x1 - 1, b.y1, b.z1),
                air,
                air,
            );
            self.fill(
                p,
                (b.x0, b.y1 - 2, b.z0 + 1),
                (b.x1, b.y1, b.z1 - 1),
                air,
                air,
            );
            self.fill(
                p,
                (b.x0 + 1, b.y0 + 3, b.z0 + 1),
                (b.x1 - 1, b.y0 + 3, b.z1 - 1),
                air,
                air,
            );
        } else {
            self.fill(p, (b.x0 + 1, b.y0, b.z0), (b.x1 - 1, b.y1, b.z1), air, air);
            self.fill(p, (b.x0, b.y0, b.z0 + 1), (b.x1, b.y1, b.z1 - 1), air, air);
        }
        let planks = self.b.planks;
        for (x, z) in [
            (b.x0 + 1, b.z0 + 1),
            (b.x0 + 1, b.z1 - 1),
            (b.x1 - 1, b.z0 + 1),
            (b.x1 - 1, b.z1 - 1),
        ] {
            if self.get(x, b.y1 + 1, z) != air {
                self.fill(p, (x, b.y0, z), (x, b.y1, z), planks, air);
            }
        }
        self.floor(p);
    }

    /// Sol d'un couloir ou d'un croisement : planche sous chaque case du bas de la pièce qui est sous la
    /// carte des hauteurs et n'a dessous que de l'air ou une chaîne. BDS l'écrit sans borne de chunk : le
    /// chunk voisin qui pose la pièce pose aussi le sol de celui-ci, même là où la pièce est invalide.
    fn floor(&mut self, p: &Piece) {
        let b = p.bounds;
        let cells: Vec<(i32, i32, i32)> = match p.kind {
            Kind::Corridor { sections, .. } => (0..=2)
                .flat_map(|x| (0..sections * 5).map(move |z| (x, z)))
                .map(|(x, z)| p.world(x, 0, z))
                .collect(),
            Kind::Crossing { .. } => (b.x0..=b.x1)
                .flat_map(|x| (b.z0..=b.z1).map(move |z| (x, b.y0, z)))
                .collect(),
            _ => return,
        };
        let (cx, cz) = (self.canvas.chunk_x, self.canvas.chunk_z);
        for (x, y, z) in cells {
            if x >> 4 != cx || z >> 4 != cz || !self.under_sky(x, y, z) {
                continue;
            }
            if let Some(cur) = self.canvas.get(x, y - 1, z) {
                if cur == self.b.air || cur == self.b.chain {
                    self.canvas.set(x, y - 1, z, self.b.planks);
                }
            }
        }
    }

    /// Escalier (0x4e4f670) : palier haut, palier bas et marches de vide.
    fn stairs(&mut self, p: &Piece) {
        let air = self.b.air;
        for (a, b) in [
            ((0, 5, 0), (2, 7, 1)),
            ((0, 0, 7), (2, 2, 8)),
            ((0, 4, 2), (2, 7, 2)),
            ((0, 3, 3), (2, 6, 3)),
            ((0, 2, 4), (2, 5, 4)),
            ((0, 1, 5), (2, 4, 5)),
            ((0, 1, 6), (2, 3, 6)),
        ] {
            self.fill(p, a, b, air, air);
        }
    }
}

/// Une chaîne peut-elle pendre sous ce bloc (face inférieure pleine, ni feuillage ni bloc qui tombe) ?
///
/// shortcut: approché par un bloc solide hors feuillage, sable, gravier et poudre de béton, BDS testant la
/// face inférieure et des drapeaux du matériau non relevés, à reprendre si une chaîne de BDS manque ou
/// dépasse.
fn hangs_chain(id: u32) -> bool {
    let name = BLOCKS.name_for(id).unwrap_or("");
    physics::is_solid(id)
        && !name.ends_with("leaves")
        && !name.ends_with("sand")
        && !name.ends_with("gravel")
        && !name.ends_with("concrete_powder")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mine_blocks_exist() {
        for mesa in [false, true] {
            let b = Blocks::new(mesa);
            for id in [b.log, b.planks, b.fence, b.web, b.chain, b.spawner] {
                assert_ne!(id, BLOCKS.air);
            }
            for id in b.rails.iter().chain(&b.torches[1..]) {
                assert_ne!(*id, BLOCKS.air);
            }
        }
    }

    #[test]
    fn world_coordinates_follow_orientation() {
        let mut p = Piece {
            bounds: Bounds {
                x0: 10,
                y0: 20,
                z0: 30,
                x1: 12,
                y1: 22,
                z1: 44,
            },
            orientation: Some(2),
            depth: 1,
            kind: Kind::Stairs,
        };
        assert_eq!(p.world(0, 0, 0), (10, 20, 44));
        p.orientation = Some(1);
        assert_eq!(p.world(2, 1, 3), (9, 21, 32));
        p.orientation = None;
        assert_eq!(p.world(5, 6, 7), (5, 6, 7));
    }

    /// Export des chunks listés dans `MCRS_DUMP_CHUNKS`, de y = -64 à 63 (les mines descendent sous 0, que
    /// `dump_chunk_states` ne couvre pas) : `{"cx,cz": {"palette": [...], "ids": [...]}}`, ordre y, x, z.
    #[test]
    #[ignore]
    fn dump_mine_chunks() {
        use crate::world::worldgen::noise_chunk::{generate_chunk_grid, grid_index};
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").unwrap();
        let out = std::env::var("MCRS_DUMP_OUT").unwrap();
        let mut result = serde_json::Map::new();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (grid, ..) = generate_chunk_grid(cx.parse().unwrap(), cz.parse().unwrap(), seed);
            let mut palette: Vec<u32> = Vec::new();
            let mut ids = Vec::with_capacity(128 * 256);
            for y in MIN_Y..64 {
                for x in 0..16usize {
                    for z in 0..16usize {
                        let b = grid[grid_index(x, y, z)];
                        let i = palette.iter().position(|&p| p == b).unwrap_or_else(|| {
                            palette.push(b);
                            palette.len() - 1
                        });
                        ids.push(i);
                    }
                }
            }
            let names: Vec<String> = palette
                .iter()
                .map(|&b| {
                    let name = BLOCKS.name_for(b).unwrap_or("?");
                    let mut states: Vec<String> = crate::world::block_state_lookup::states_nbt(b)
                        .iter()
                        .map(|(k, v)| match v {
                            mc_rs_nbt::NbtTag::Byte(v) => format!("{k}={v}"),
                            mc_rs_nbt::NbtTag::Int(v) => format!("{k}={v}"),
                            mc_rs_nbt::NbtTag::String(v) => format!("{k}={v}"),
                            _ => format!("{k}=?"),
                        })
                        .collect();
                    states.sort();
                    if states.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name}[{}]", states.join(","))
                    }
                })
                .collect();
            result.insert(
                key.to_string(),
                serde_json::json!({ "palette": names, "ids": ids }),
            );
        }
        std::fs::write(out, serde_json::Value::Object(result).to_string()).unwrap();
    }
}
