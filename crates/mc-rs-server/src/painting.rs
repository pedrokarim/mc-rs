//! Peintures : port de PMMP (`entity/object/Painting.php`, `PaintingMotive.php`,
//! `item/PaintingItem.php`) pour le choix du motif, la place occupée et la boîte envoyée au client.
//! Les paquets, leur ordre et le délai de la vérification du support sont relevés sur BDS 1.26.66.1
//! (scénario `objects2.json`) ; la pose, les coups et la casse sont dans
//! `entity_interact/paintings.rs`.

use std::collections::HashMap;

use mc_rs_nbt::{NbtCompound, NbtRoot};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{AddPainting, MetadataValue, SetActorData};
use rand::Rng;

/// Motif : nom envoyé au client et taille en blocs.
#[derive(Debug, PartialEq, Eq)]
pub struct Motive {
    pub name: &'static str,
    pub width: i32,
    pub height: i32,
}

const fn motive(width: i32, height: i32, name: &'static str) -> Motive {
    Motive {
        name,
        width,
        height,
    }
}

/// Motifs de PMMP `PaintingMotive::init`, dans son ordre (celui du tirage).
pub const MOTIVES: [Motive; 50] = [
    motive(1, 1, "Alban"),
    motive(1, 1, "Aztec"),
    motive(1, 1, "Aztec2"),
    motive(1, 1, "Bomb"),
    motive(1, 1, "Kebab"),
    motive(1, 1, "meditative"),
    motive(1, 1, "Plant"),
    motive(1, 1, "Wasteland"),
    motive(1, 2, "Graham"),
    motive(1, 2, "prairie_ride"),
    motive(1, 2, "Wanderer"),
    motive(2, 1, "Courbet"),
    motive(2, 1, "Creebet"),
    motive(2, 1, "Pool"),
    motive(2, 1, "Sea"),
    motive(2, 1, "Sunset"),
    motive(2, 2, "Bust"),
    motive(2, 2, "baroque"),
    motive(2, 2, "Earth"),
    motive(2, 2, "Fire"),
    motive(2, 2, "humble"),
    motive(2, 2, "Match"),
    motive(2, 2, "SkullAndRoses"),
    motive(2, 2, "Stage"),
    motive(2, 2, "Void"),
    motive(2, 2, "Water"),
    motive(2, 2, "Wind"),
    motive(2, 2, "Wither"),
    motive(3, 3, "bouquet"),
    motive(3, 3, "cavebird"),
    motive(3, 3, "cotan"),
    motive(3, 3, "endboss"),
    motive(3, 3, "fern"),
    motive(3, 3, "owlemons"),
    motive(3, 3, "sunflowers"),
    motive(3, 3, "tides"),
    motive(3, 4, "backyard"),
    motive(3, 4, "pond"),
    motive(4, 2, "changing"),
    motive(4, 2, "Fighters"),
    motive(4, 2, "finding"),
    motive(4, 2, "lowmist"),
    motive(4, 2, "passage"),
    motive(4, 3, "DonkeyKong"),
    motive(4, 3, "Skeleton"),
    motive(4, 4, "BurningSkull"),
    motive(4, 4, "orb"),
    motive(4, 4, "Pigscene"),
    motive(4, 4, "Pointer"),
    motive(4, 4, "unpacked"),
];

/// Faces (`Facing` de PMMP, mêmes valeurs que la face cliquée du protocole).
pub const NORTH: i32 = 2;
pub const SOUTH: i32 = 3;
pub const WEST: i32 = 4;
pub const EAST: i32 = 5;

/// Ticks de jeu entre deux vérifications du support (Java `HangingEntity.tick`, `checkInterval`
/// à 100) : sur BDS, une peinture privée de son mur tombe 105 ticks après sa pose.
const CHECK_INTERVAL: u32 = 100;

fn offset(face: i32) -> [i32; 3] {
    match face {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        NORTH => [0, 0, -1],
        SOUTH => [0, 0, 1],
        WEST => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

fn side(p: [i32; 3], face: i32, step: i32) -> [i32; 3] {
    let o = offset(face);
    [p[0] + o[0] * step, p[1] + o[1] * step, p[2] + o[2] * step]
}

fn opposite(face: i32) -> i32 {
    face ^ 1
}

/// PMMP `Facing::rotateY` : dans le sens des aiguilles, nord → est → sud → ouest.
fn rotate_y(face: i32, clockwise: bool) -> i32 {
    let order = [NORTH, EAST, SOUTH, WEST];
    let i = order.iter().position(|f| *f == face).unwrap_or(0);
    order[(i + if clockwise { 1 } else { 3 }) % 4]
}

/// Direction envoyée au client (PMMP `FACING_TO_DATA`).
pub fn direction(face: i32) -> i32 {
    match face {
        SOUTH => 0,
        WEST => 1,
        NORTH => 2,
        _ => 3,
    }
}

/// Boîte alignée : coins minimum et maximum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    /// PMMP `AxisAlignedBB::extend` : déplace la face `face` de `distance` vers l'extérieur.
    fn extend(mut self, face: i32, distance: f64) -> Self {
        let axis = match face {
            0 | 1 => 1,
            NORTH | SOUTH => 2,
            _ => 0,
        };
        if face & 1 == 0 {
            self.min[axis] -= distance;
        } else {
            self.max[axis] += distance;
        }
        self
    }

    fn intersects(&self, other: &Aabb) -> bool {
        const EPSILON: f64 = 1.0e-5;
        (0..3).all(|i| other.max[i] - self.min[i] > EPSILON && self.max[i] - other.min[i] > EPSILON)
    }

    pub fn center(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| ((self.min[i] + self.max[i]) / 2.0) as f32)
    }
}

fn start(size: i32) -> i32 {
    (size + 1) / 2 - 1
}

/// PMMP `Painting::getPaintingBB`, placée sur le bloc `block` que la peinture occupe.
pub fn painting_box(facing: i32, motive: &Motive, block: [i32; 3]) -> Aabb {
    let (hs, vs) = (start(motive.width), start(motive.height));
    let one = Aabb {
        min: block.map(f64::from),
        max: block.map(|v| f64::from(v) + 1.0),
    };
    one.extend(facing, -15.0 / 16.0)
        .extend(rotate_y(facing, true), f64::from(hs))
        .extend(rotate_y(facing, false), f64::from(-hs + motive.width - 1))
        .extend(0, f64::from(vs))
        .extend(1, f64::from(-vs + motive.height - 1))
}

/// PMMP `Painting::canFit` sans le contrôle de chevauchement : chaque case est libre et adossée à
/// un bloc solide. `solid` renvoie `None` pour un bloc hors des tronçons chargés.
pub fn can_fit(
    solid: &mut impl FnMut([i32; 3]) -> Option<bool>,
    block: [i32; 3],
    facing: i32,
    motive: &Motive,
) -> Option<bool> {
    let rotated = rotate_y(facing, false);
    let behind = opposite(facing);
    let origin = side(
        side(block, opposite(rotated), start(motive.width)),
        0,
        start(motive.height),
    );
    for w in 0..motive.width {
        for h in 0..motive.height {
            let p = side(side(origin, rotated, w), 1, h);
            if solid(p)? || !solid(side(p, behind, 1))? {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// PMMP `PaintingItem::onInteractBlock` : parmi les motifs qui tiennent sans chevaucher une autre
/// peinture (`occupied`), garde ceux de plus grande largeur + hauteur et en tire un.
pub fn choose_motive<R: Rng>(
    solid: &mut impl FnMut([i32; 3]) -> Option<bool>,
    block: [i32; 3],
    facing: i32,
    occupied: &[Aabb],
    rng: &mut R,
) -> Option<&'static Motive> {
    let mut best = 0;
    let mut candidates: Vec<&'static Motive> = Vec::new();
    for motive in &MOTIVES {
        let total = motive.width + motive.height;
        if total < best || can_fit(solid, block, facing, motive) != Some(true) {
            continue;
        }
        let bb = painting_box(facing, motive, block);
        if occupied.iter().any(|o| o.intersects(&bb)) {
            continue;
        }
        if total > best {
            best = total;
            candidates.clear();
        }
        candidates.push(motive);
    }
    if candidates.is_empty() {
        return None;
    }
    Some(candidates[rng.gen_range(0..candidates.len())])
}

/// Peinture accrochée.
#[derive(Debug)]
pub struct Painting {
    pub unique_id: i64,
    pub runtime_id: u64,
    pub dimension: i32,
    /// Bloc occupé (le bloc remplacé de PMMP), devant le mur.
    pub block: [i32; 3],
    /// Face du mur sur laquelle elle est accrochée.
    pub facing: i32,
    pub motive: &'static Motive,
    /// Ticks de jeu depuis la dernière vérification du support.
    since_check: u32,
}

impl Painting {
    pub fn new(dimension: i32, block: [i32; 3], facing: i32, motive: &'static Motive) -> Self {
        let id = crate::player_registry::next_entity_id();
        Self {
            unique_id: id,
            runtime_id: id as u64,
            dimension,
            block,
            facing,
            motive,
            since_check: 0,
        }
    }

    pub fn bounding_box(&self) -> Aabb {
        painting_box(self.facing, self.motive, self.block)
    }

    /// Centre de la boîte : position de l'AddPainting, des sons et de l'objet lâché.
    pub fn position(&self) -> [f32; 3] {
        self.bounding_box().center()
    }

    /// Ce que BDS envoie à un joueur qui découvre la peinture : AddPainting, puis ses métadonnées.
    pub fn spawn_packets(&self) -> Vec<(u32, Vec<u8>)> {
        let add = AddPainting {
            entity_unique_id: self.unique_id,
            entity_runtime_id: self.runtime_id,
            position: self.position(),
            direction: direction(self.facing),
            motive: self.motive.name.to_string(),
        };
        let data = SetActorData {
            runtime_entity_id: self.runtime_id,
            metadata: metadata(),
            tick: 0,
        };
        vec![
            (packet_id::ADD_PAINTING, add.encode()),
            (packet_id::SET_ACTOR_DATA, data.encode()),
        ]
    }

    /// Un tick de jeu : vrai quand le support doit être vérifié (tous les 100 ticks).
    pub fn check_due(&mut self) -> bool {
        self.since_check += 1;
        if self.since_check < CHECK_INTERVAL {
            return false;
        }
        self.since_check = 0;
        true
    }
}

/// Métadonnées du SetActorData qui suit l'AddPainting sur BDS 1.26.66.1, sans drapeaux ni taille :
/// `(clé, type réseau, valeur)` pour les types numériques.
const NUMERIC_METADATA: [(u32, u32, f64); 50] = [
    (1, 2, 1.0),
    (2, 2, 0.0),
    (3, 0, 0.0),
    (5, 7, -1.0),
    (7, 1, 300.0),
    (22, 0, 0.0),
    (37, 7, 0.0),
    (39, 0, 0.0),
    (42, 1, 300.0),
    (43, 2, 0.0),
    (44, 0, 0.0),
    (45, 2, 0.0),
    (46, 2, 0.0),
    (55, 2, -1.0),
    (57, 0, 0.0),
    (58, 3, 0.0),
    (59, 0, 0.0),
    (60, 3, 0.0),
    (70, 0, 0.0),
    (73, 0, 1.0),
    (75, 2, 0.0),
    (76, 2, 0.0),
    (77, 2, 0.0),
    (78, 2, -1.0),
    (81, 0, 255.0),
    (82, 0, 0.0),
    (101, 2, 0.0),
    (102, 2, 0.0),
    (103, 2, 0.0),
    (104, 2, 0.0),
    (106, 2, 3.0),
    (107, 0, 1.0),
    (108, 3, 8.0),
    (109, 3, 16.0),
    (111, 3, 1.0),
    (114, 2, 0.0),
    (115, 2, 0.0),
    (116, 2, 0.0),
    (117, 2, 0.0),
    (119, 0, 0.0),
    (120, 3, 0.0),
    (124, 3, 1.0),
    (125, 2, 20.0),
    (126, 2, 615.0),
    (134, 3, 0.0),
    (135, 3, 0.0),
    (136, 2, -1.0),
    (137, 2, -1.0),
    (138, 2, -1.0),
    (140, 3, 64.0),
];

/// Les chaînes du même SetActorData (nom, textes, catégorie de son).
const STRING_METADATA: [(u32, &str); 5] =
    [(4, ""), (71, ""), (72, ""), (110, "ambient"), (132, "")];

/// Clé 118 : compound vide.
const EMPTY_COMPOUND_KEY: u32 = 118;

fn metadata() -> Vec<(u32, u32, MetadataValue)> {
    let mut out: Vec<(u32, u32, MetadataValue)> = NUMERIC_METADATA
        .iter()
        .map(|&(key, ty, v)| {
            let value = match ty {
                0 => MetadataValue::Byte(v as u8),
                1 => MetadataValue::Short(v as i16),
                2 => MetadataValue::Int(v as i32),
                3 => MetadataValue::Float(v as f32),
                _ => MetadataValue::Long(v as i64),
            };
            (key, ty, value)
        })
        .collect();
    out.extend(
        STRING_METADATA
            .iter()
            .map(|&(key, s)| (key, 4, MetadataValue::String(s.to_string()))),
    );
    let mut compound = Vec::new();
    mc_rs_nbt::write_nbt_network(&mut compound, &NbtRoot::new("", NbtCompound::new()));
    out.push((EMPTY_COMPOUND_KEY, 5, MetadataValue::Compound(compound)));
    out.sort_by_key(|(k, _, _)| *k);
    out
}

/// Peintures du serveur, par identifiant d'exécution.
// shortcut: les peintures ne sont pas sauvegardées (comme les mobs), à faire avec la persistance des entités.
#[derive(Debug, Default)]
pub struct Paintings {
    pub by_id: HashMap<u64, Painting>,
}

impl Paintings {
    /// Boîtes des peintures d'une dimension (contrôle de chevauchement à la pose).
    pub fn boxes(&self, dimension: i32) -> Vec<Aabb> {
        self.by_id
            .values()
            .filter(|p| p.dimension == dimension)
            .map(Painting::bounding_box)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mur plein en x = 503 (de y = −60 à −56), sol en y = −61 : le décor du scénario de BDS.
    fn wall(p: [i32; 3]) -> Option<bool> {
        Some(p[1] <= -61 || (p[0] == 503 && (-60..=-56).contains(&p[1])))
    }

    #[test]
    fn box_center_matches_bds() {
        // BDS : « Pointer » (4 × 4) posé sur la face ouest du bloc (503, −59, −1), en
        // (502,96875 ; −58 ; 0), direction 1.
        let pointer = MOTIVES.iter().find(|m| m.name == "Pointer").unwrap();
        let block = side([503, -59, -1], WEST, 1);
        assert_eq!(
            painting_box(WEST, pointer, block).center(),
            [502.96875, -58.0, 0.0]
        );
        assert_eq!(direction(WEST), 1);
        // « Wasteland » (1 × 1) sur la face ouest de (502, −60, 3) : (501,96875 ; −59,5 ; 3,5).
        let wasteland = MOTIVES.iter().find(|m| m.name == "Wasteland").unwrap();
        assert_eq!(
            painting_box(WEST, wasteland, [501, -60, 3]).center(),
            [501.96875, -59.5, 3.5]
        );
    }

    #[test]
    fn largest_fitting_motives_win() {
        let mut rng = rand::thread_rng();
        let block = [502, -59, -1];
        for _ in 0..20 {
            let m = choose_motive(&mut wall, block, WEST, &[], &mut rng).unwrap();
            assert_eq!((m.width, m.height), (4, 4), "{}", m.name);
        }
        // Une peinture déjà là : plus rien ne tient à cet endroit.
        let taken = painting_box(WEST, &MOTIVES[48], block);
        assert!(choose_motive(&mut wall, block, WEST, &[taken], &mut rng).is_none());
    }

    #[test]
    fn needs_a_solid_wall_behind_every_cell() {
        let alban = &MOTIVES[0];
        assert_eq!(can_fit(&mut wall, [502, -60, 0], WEST, alban), Some(true));
        assert_eq!(can_fit(&mut wall, [504, -60, 0], EAST, alban), Some(true));
        // Tournée vers l'est devant le mur : de l'air derrière elle.
        assert_eq!(can_fit(&mut wall, [501, -60, 0], EAST, alban), Some(false));
        // Case occupée par le mur lui-même.
        assert_eq!(can_fit(&mut wall, [503, -60, 0], WEST, alban), Some(false));
        // Tronçon non chargé : pas de verdict.
        assert_eq!(can_fit(&mut |_| None, [502, -60, 0], WEST, alban), None);
    }

    #[test]
    fn metadata_has_the_fifty_six_bds_keys() {
        let m = metadata();
        assert_eq!(m.len(), 56);
        assert!(m.iter().all(|(k, _, _)| *k != 0 && *k != 53 && *k != 54));
    }
}
