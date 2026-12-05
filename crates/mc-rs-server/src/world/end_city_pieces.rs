//! Pièces des cités de l'End de BDS 1.26.52.3 (Linux), `EndCityPieces` : les `EndCityPieces` de Java 1.12,
//! avec le générateur aléatoire de Bedrock.
//!
//! Chaque pièce est un gabarit `endcity/<nom>` posé en `origin` avec une rotation autour de l'origine. Une
//! pièce enfant se place en ajoutant au point de sa mère un décalage tourné par la rotation de la mère
//! (`calculateConnectedPos`). Une pièce « recouvrante » pose aussi l'air de son gabarit ; les
//! autres (`second_floor`, `third_floor`, `second_floor_2`, `third_floor_c`, `second_roof`) laissent le
//! terrain à la place de leur air (bloc remplacé : air, 0x4f48460).
//!
//! Quatre générateurs (0x4f42570 tour, 0x4f43ef0 grosse tour, 0x4f45340 pont, 0x4f46930 maison) s'appellent
//! par `recursiveChildren` (0x4f41ea0) : au-delà de la profondeur 8, refus ; sinon le générateur pose ses
//! pièces dans une liste à part, puis toutes reçoivent le même numéro de groupe (`nextInt()`), et la première
//! pièce de la liste de la mère que coupe chacune doit être du groupe de la mère, sinon tout est refusé. Les
//! tirages, leur ordre et les tables des ponts ont été relus dans le code de BDS : ce sont ceux de Java.

use std::sync::Arc;

use super::worldgen::bedrock_random::BedrockRandom;
use super::worldgen::structures::template::{self, Rotation, Template};

/// Ponts d'une tour : rotation ajoutée à celle de la tour et décalage du bout de pont (`TOWER_BRIDGES`).
const TOWER_BRIDGES: [(Rotation, (i32, i32, i32)); 4] = [
    (Rotation::None, (1, -1, 0)),
    (Rotation::Clockwise90, (6, -1, 1)),
    (Rotation::CounterClockwise90, (0, -1, 5)),
    (Rotation::Clockwise180, (5, -1, 6)),
];

/// Ponts d'une grosse tour (`FAT_TOWER_BRIDGES`).
const FAT_TOWER_BRIDGES: [(Rotation, (i32, i32, i32)); 4] = [
    (Rotation::None, (4, -1, 0)),
    (Rotation::Clockwise90, (12, -1, 4)),
    (Rotation::CounterClockwise90, (0, -1, 8)),
    (Rotation::Clockwise180, (8, -1, 12)),
];

/// Profondeur au-delà de laquelle `recursiveChildren` refuse.
const MAX_DEPTH: i32 = 8;

/// Boîte d'une pièce, bornes comprises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Bounds {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

impl Bounds {
    pub fn intersects(&self, other: &Bounds) -> bool {
        (0..3).all(|i| self.min[i] <= other.max[i] && other.min[i] <= self.max[i])
    }

    pub fn touches_chunk(&self, cx: i32, cz: i32) -> bool {
        self.min[0] <= cx * 16 + 15
            && self.max[0] >= cx * 16
            && self.min[2] <= cz * 16 + 15
            && self.max[2] >= cz * 16
    }

    pub fn union(&self, other: &Bounds) -> Bounds {
        Bounds {
            min: [0, 1, 2].map(|i| self.min[i].min(other.min[i])),
            max: [0, 1, 2].map(|i| self.max[i].max(other.max[i])),
        }
    }
}

/// Une pièce de cité (`EndCityPiece`).
#[derive(Clone)]
pub(super) struct CityPiece {
    pub name: &'static str,
    pub template: Arc<Template>,
    pub origin: (i32, i32, i32),
    pub rotation: Rotation,
    /// Pose aussi l'air du gabarit.
    pub overwrite: bool,
    pub bounds: Bounds,
    /// Groupe (`genDepth`, champ 0x24) : numéro tiré par `recursiveChildren`, -1 pour les bouts de pont.
    group: i32,
}

impl CityPiece {
    pub fn new(
        name: &'static str,
        origin: (i32, i32, i32),
        rotation: Rotation,
        overwrite: bool,
    ) -> Self {
        let template = template::get(&format!("endcity/{name}"))
            .unwrap_or_else(|| panic!("gabarit endcity/{name} absent de data/structures"));
        let (sx, sy, sz) = template.size;
        let (ax, az) = rotation.apply(sx - 1, sz - 1);
        let corner = (origin.0 + ax, origin.1 + sy - 1, origin.2 + az);
        let bounds = Bounds {
            min: [
                origin.0.min(corner.0),
                origin.1.min(corner.1),
                origin.2.min(corner.2),
            ],
            max: [
                origin.0.max(corner.0),
                origin.1.max(corner.1),
                origin.2.max(corner.2),
            ],
        };
        Self {
            name,
            template,
            origin,
            rotation,
            overwrite,
            bounds,
            group: 0,
        }
    }

    /// Pièce `name` placée au décalage `offset` de `self`, tourné par la rotation de `self` (`addPiece`).
    fn child(
        &self,
        offset: (i32, i32, i32),
        name: &'static str,
        rotation: Rotation,
        overwrite: bool,
    ) -> CityPiece {
        let (dx, dz) = self.rotation.apply(offset.0, offset.2);
        let origin = (
            self.origin.0 + dx,
            self.origin.1 + offset.1,
            self.origin.2 + dz,
        );
        CityPiece::new(name, origin, rotation, overwrite)
    }
}

/// Ajoute `piece` à `list` et la rend (`addHelper`).
fn add(list: &mut Vec<CityPiece>, piece: CityPiece) -> CityPiece {
    list.push(piece.clone());
    piece
}

#[derive(Clone, Copy)]
enum Generator {
    Tower,
    FatTower,
    Bridge,
    HouseTower,
}

/// `nextBoolean` de BDS (`Random`, entrée 0x28 de la table virtuelle) : bit 27 du tirage.
fn next_boolean(rng: &mut BedrockRandom) -> bool {
    (rng.next_u32() >> 27) & 1 != 0
}

/// Construction d'une cité.
struct Builder<'a> {
    rng: &'a mut BedrockRandom,
    /// Un seul navire par cité (`shipCreated` du générateur de ponts, créé avec la cité).
    ship_created: bool,
}

impl Builder<'_> {
    /// `recursiveChildren` (0x4f41ea0).
    fn children(
        &mut self,
        generator: Generator,
        depth: i32,
        parent: &CityPiece,
        offset: (i32, i32, i32),
        list: &mut Vec<CityPiece>,
    ) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let mut local = Vec::new();
        if !self.generate(generator, depth, parent, offset, &mut local) {
            return false;
        }
        let group = self.rng.next_int_unbounded();
        for piece in &mut local {
            piece.group = group;
            if let Some(hit) = list.iter().find(|p| p.bounds.intersects(&piece.bounds)) {
                if hit.group != parent.group {
                    return false;
                }
            }
        }
        list.extend(local);
        true
    }

    fn generate(
        &mut self,
        generator: Generator,
        depth: i32,
        parent: &CityPiece,
        offset: (i32, i32, i32),
        list: &mut Vec<CityPiece>,
    ) -> bool {
        match generator {
            Generator::Tower => self.tower(depth, parent, list),
            Generator::FatTower => self.fat_tower(depth, parent, list),
            Generator::Bridge => self.bridge(depth, parent, list),
            Generator::HouseTower => self.house_tower(depth, parent, offset, list),
        }
    }

    /// Tour (0x4f42570).
    fn tower(&mut self, depth: i32, parent: &CityPiece, list: &mut Vec<CityPiece>) -> bool {
        let rot = parent.rotation;
        let x = 3 + self.rng.next_int(2);
        let z = 3 + self.rng.next_int(2);
        let mut t = add(list, parent.child((x, -3, z), "tower_base", rot, true));
        t = add(list, t.child((0, 7, 0), "tower_piece", rot, true));
        let mut bridged = (self.rng.next_int(3) == 0).then(|| t.clone());
        let floors = 1 + self.rng.next_int(3);
        for j in 0..floors {
            t = add(list, t.child((0, 4, 0), "tower_piece", rot, true));
            if j < floors - 1 && next_boolean(self.rng) {
                bridged = Some(t.clone());
            }
        }
        if let Some(from) = bridged {
            for (turn, at) in TOWER_BRIDGES {
                if next_boolean(self.rng) {
                    let end = add(list, from.child(at, "bridge_end", rot.then(turn), true));
                    self.children(Generator::Bridge, depth + 1, &end, (0, 0, 0), list);
                }
            }
        } else if depth != 7 {
            return self.children(Generator::FatTower, depth + 1, &t, (0, 0, 0), list);
        }
        add(list, t.child((-1, 4, -1), "tower_top", rot, true));
        true
    }

    /// Pont (0x4f45340).
    fn bridge(&mut self, depth: i32, parent: &CityPiece, list: &mut Vec<CityPiece>) -> bool {
        let rot = parent.rotation;
        let steps = self.rng.next_int(4) + 1;
        let mut first = parent.child((0, 0, -4), "bridge_piece", rot, true);
        first.group = -1;
        let mut t = add(list, first);
        let mut y = 0;
        for _ in 0..steps {
            if next_boolean(self.rng) {
                t = add(list, t.child((0, y, -4), "bridge_piece", rot, true));
                y = 0;
            } else {
                t = if next_boolean(self.rng) {
                    add(list, t.child((0, y, -4), "bridge_steep_stairs", rot, true))
                } else {
                    add(list, t.child((0, y, -8), "bridge_gentle_stairs", rot, true))
                };
                y = 4;
            }
        }
        if !self.ship_created && self.rng.next_int(10 - depth) == 0 {
            let x = -8 + self.rng.next_int(8);
            let z = -70 + self.rng.next_int(10);
            add(list, t.child((x, y, z), "ship", rot, true));
            self.ship_created = true;
        } else if !self.children(Generator::HouseTower, depth + 1, &t, (-3, y + 1, -11), list) {
            return false;
        }
        let mut end = t.child(
            (4, y, 0),
            "bridge_end",
            rot.then(Rotation::Clockwise180),
            true,
        );
        end.group = -1;
        list.push(end);
        true
    }

    /// Grosse tour (0x4f43ef0).
    fn fat_tower(&mut self, depth: i32, parent: &CityPiece, list: &mut Vec<CityPiece>) -> bool {
        let rot = parent.rotation;
        let mut t = add(list, parent.child((-3, 4, -3), "fat_tower_base", rot, true));
        t = add(list, t.child((0, 4, 0), "fat_tower_middle", rot, true));
        let mut floor = 0;
        while floor < 2 && self.rng.next_int(3) != 0 {
            t = add(list, t.child((0, 8, 0), "fat_tower_middle", rot, true));
            for (turn, at) in FAT_TOWER_BRIDGES {
                if next_boolean(self.rng) {
                    let end = add(list, t.child(at, "bridge_end", rot.then(turn), true));
                    self.children(Generator::Bridge, depth + 1, &end, (0, 0, 0), list);
                }
            }
            floor += 1;
        }
        add(list, t.child((-2, 8, -2), "fat_tower_top", rot, true));
        true
    }

    /// Maison (0x4f46930), posée au décalage `offset` de la fin du pont.
    fn house_tower(
        &mut self,
        depth: i32,
        parent: &CityPiece,
        offset: (i32, i32, i32),
        list: &mut Vec<CityPiece>,
    ) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        let rot = parent.rotation;
        let mut t = add(list, parent.child(offset, "base_floor", rot, true));
        match self.rng.next_int(3) {
            0 => {
                add(list, t.child((-1, 4, -1), "base_roof", rot, true));
            }
            1 => {
                t = add(list, t.child((-1, 0, -1), "second_floor_2", rot, false));
                t = add(list, t.child((-1, 8, -1), "second_roof", rot, false));
                self.children(Generator::Tower, depth + 1, &t, (0, 0, 0), list);
            }
            _ => {
                t = add(list, t.child((-1, 0, -1), "second_floor_2", rot, false));
                t = add(list, t.child((-1, 4, -1), "third_floor_c", rot, false));
                t = add(list, t.child((-1, 8, -1), "third_roof", rot, true));
                self.children(Generator::Tower, depth + 1, &t, (0, 0, 0), list);
            }
        }
        true
    }
}

/// Pièces d'une cité dont la première pièce est en `origin` avec la rotation `rotation`, tirées par `rng`
/// (création du départ, 0x4f40a30, puis `startHouseTower`).
pub(super) fn create(
    rng: &mut BedrockRandom,
    origin: (i32, i32, i32),
    rotation: Rotation,
) -> Vec<CityPiece> {
    let mut pieces = Vec::new();
    let base = add(
        &mut pieces,
        CityPiece::new("base_floor", origin, rotation, true),
    );
    let floor = add(
        &mut pieces,
        base.child((-1, 0, -1), "second_floor", rotation, false),
    );
    let floor = add(
        &mut pieces,
        floor.child((-1, 4, -1), "third_floor", rotation, false),
    );
    let roof = add(
        &mut pieces,
        floor.child((-1, 8, -1), "third_roof", rotation, true),
    );
    let mut builder = Builder {
        rng,
        ship_created: false,
    };
    builder.children(Generator::Tower, 1, &roof, (0, 0, 0), &mut pieces);
    pieces
}
