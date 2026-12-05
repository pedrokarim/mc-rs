//! Pose des pièces des forteresses du Nether dans un chunk (`postProcess` des pièces `NB*` de BDS 1.26.52.3,
//! Linux).
//!
//! BDS appelle `postProcess` pour chaque pièce dont la boîte touche le chunk, dans l'ordre de création, et
//! chaque écriture est bornée à la boîte du chunk. Les primitives sont celles de `StructurePiece` :
//! - `getWorldX` / `getWorldZ` (0xd260440, 0xd260470) : sud (0) `x0 + x`, `z0 + z` ; ouest (1) `x1 - z`,
//!   `z0 + x` ; nord (2) `x0 + x`, `z1 - z` ; est (3) `x0 + z`, `z0 + x` ;
//! - `generateBox` (0xd260890) : `edge` sur les faces, `fill` dedans ;
//! - `placeBlock` (0xd2604a0) : le bloc tel quel, sans rotation ; les escaliers arrivent déjà tournés par
//!   `getOrientationData` (0xd254f10, table 0xd254b90 pour `weirdo_direction`) ;
//! - `fillColumnDown` (0xd255920) : descend en posant le bloc tant qu'il trouve de l'air, un liquide ou une
//!   plante, jusqu'à y = 2 compris ;
//! - `createChest` (0xd254ca0) : coffre à l'orientation brute 4 (les coffres ne passent pas par la table),
//!   graine de butin tirée par `nextInt()`.
//!
//! Chaque `postProcess` finit par une passe (0x4e537a0) qui prévient les voisins des liquides posés dans la
//! boîte ; elle ne change aucun bloc à la génération.

use super::dimension_grid::DimGrid;
use super::nether_fortress::{Kind, Piece};
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::BedrockRandom;
use crate::world::worldgen::structures::place::fill_loot;
use crate::world::worldgen::structures::shapes;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Hauteur du Nether (bas du monde à 0).
const HEIGHT: i32 = super::nether_terrain::HEIGHT;

/// Blocs des pièces (champs 8 à 11 de `NetherFortressPiece`, 0x4e51110), plus ceux posés en direct.
struct Blocks {
    brick: u32,
    fence: u32,
    wart: u32,
    soul_sand: u32,
    lava: u32,
    spawner: u32,
    chest: u32,
    grass: u32,
    dirt: u32,
}

static BLOCK: LazyLock<Blocks> = LazyLock::new(|| Blocks {
    brick: BLOCKS.get("minecraft:nether_brick"),
    fence: BLOCKS.get("minecraft:nether_brick_fence"),
    wart: BLOCKS.get("minecraft:nether_wart"),
    soul_sand: BLOCKS.get("minecraft:soul_sand"),
    lava: BLOCKS.get("minecraft:flowing_lava"),
    spawner: BLOCKS.get("minecraft:mob_spawner"),
    chest: BLOCKS.get("minecraft:chest"),
    grass: BLOCKS.get("minecraft:grass_block"),
    dirt: BLOCKS.get("minecraft:dirt"),
});

/// Table de butin des coffres (`loot_tables/chests/nether_bridge.json`).
const CHEST_LOOT: &str = "loot_tables/chests/nether_bridge.json";

/// Escalier de briques du Nether dont la donnée brute `data` est tournée pour l'orientation de la pièce
/// (0xd254b90) : sud échange 2 et 3, ouest donne (2, 3, 0, 1), nord laisse tel quel, est donne (2, 3, 1, 0).
fn stairs(orientation: u8, data: u8) -> u32 {
    let dir = match orientation {
        0 => [0, 1, 3, 2][data as usize],
        1 => [2, 3, 0, 1][data as usize],
        3 => [2, 3, 1, 0][data as usize],
        _ => data,
    };
    block_state_lookup::resolve(&format!(
        "minecraft:nether_brick_stairs[weirdo_direction={dir}]"
    ))
    .unwrap_or(BLOCKS.air)
}

fn is_liquid(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some(
            "minecraft:water"
                | "minecraft:flowing_water"
                | "minecraft:lava"
                | "minecraft:flowing_lava"
        )
    )
}

/// Matériau « plante » de BDS (type 8 testé par `fillColumnDown`).
///
/// shortcut: assimilé aux blocs non solides qui ne sont ni air, ni liquide, ni feu (la table des matériaux de
/// BDS n'est pas relevée), à reprendre si une colonne de fondation s'arrête ailleurs que chez BDS.
fn is_plant(id: u32) -> bool {
    id != BLOCKS.air
        && !is_liquid(id)
        && !physics::is_solid(id)
        && !matches!(
            BLOCKS.name_for(id),
            Some("minecraft:fire" | "minecraft:soul_fire")
        )
}

/// Ce que les pièces d'un chunk ont posé et qui sert au recalcul des raccords : blocs à état de voisinage
/// posés dans le chunk, et blocs que les pièces posent juste au-delà de son bord.
#[derive(Default)]
pub(super) struct Shapes {
    shaped: Vec<(i32, i32, i32)>,
    border: HashMap<(i32, i32, i32), u32>,
}

impl Shapes {
    /// Pose `block` en `p` si le point est dans le chunk `chunk` (hauteurs `0..height`) et le note pour le
    /// recalcul des raccords ; juste au-delà du bord, il est seulement gardé comme voisin.
    pub(super) fn set(
        &mut self,
        grid: &mut DimGrid,
        chunk: (i32, i32),
        height: i32,
        p: (i32, i32, i32),
        block: u32,
    ) {
        let (x0, z0) = (chunk.0 * 16, chunk.1 * 16);
        if p.0 >> 4 == chunk.0 && p.2 >> 4 == chunk.1 && (0..height).contains(&p.1) {
            grid.set(p.0, p.1, p.2, block);
            if shapes::has_shape(block) {
                self.shaped.push(p);
            }
        } else if (x0 - 1..=x0 + 16).contains(&p.0) && (z0 - 1..=z0 + 16).contains(&p.2) {
            self.border.insert(p, block);
        }
    }

    /// Recalcule les raccords des barrières et le coude des escaliers posés (escaliers d'abord), comme BDS une
    /// fois la structure posée. Au-delà du bord, un voisin que les pièces n'y posent pas compte pour de l'air.
    ///
    /// shortcut: le terrain au-delà du bord du chunk n'est pas connu ici, à reprendre si des barrières de bord
    /// de chunk se raccordent au terrain chez BDS.
    pub(super) fn refresh(&self, grid: &mut DimGrid, cx: i32, cz: i32) {
        let neighbour = |grid: &DimGrid, x: i32, y: i32, z: i32| {
            if x >> 4 == cx && z >> 4 == cz {
                grid.get_world(x, y, z)
            } else {
                self.border.get(&(x, y, z)).copied().unwrap_or(BLOCKS.air)
            }
        };
        for stairs_pass in [true, false] {
            for &(x, y, z) in &self.shaped {
                let id = grid.get_world(x, y, z);
                if !shapes::has_shape(id) || shapes::is_stairs(id) != stairs_pass {
                    continue;
                }
                let new = shapes::refresh(id, |dx, dy, dz| neighbour(grid, x + dx, y + dy, z + dz));
                if new != id {
                    grid.set(x, y, z, new);
                }
            }
        }
    }
}

/// Une pièce en cours de pose dans le chunk `(cx, cz)`.
struct Pose<'a> {
    grid: &'a mut DimGrid,
    cx: i32,
    cz: i32,
    piece: &'a Piece,
    rng: &'a mut BedrockRandom,
    block_entities: &'a mut Vec<BlockEntity>,
    shapes: &'a mut Shapes,
}

impl Pose<'_> {
    /// Position dans le monde du point local `(x, y, z)`.
    fn world(&self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        let b = &self.piece.bounds;
        let (wx, wz) = match self.piece.orientation {
            0 => (b.x0 + x, b.z0 + z),
            1 => (b.x1 - z, b.z0 + x),
            2 => (b.x0 + x, b.z1 - z),
            _ => (b.x0 + z, b.z0 + x),
        };
        (wx, b.y0 + y, wz)
    }

    /// Le point du monde est-il dans la boîte du chunk ?
    fn inside(&self, (x, y, z): (i32, i32, i32)) -> bool {
        x >> 4 == self.cx && z >> 4 == self.cz && (0..HEIGHT).contains(&y)
    }

    fn place(&mut self, block: u32, x: i32, y: i32, z: i32) {
        let p = self.world(x, y, z);
        self.shapes
            .set(self.grid, (self.cx, self.cz), HEIGHT, p, block);
    }

    /// `generateBox` sans `skipAir` (aucune pièce de la forteresse ne s'en sert).
    #[allow(clippy::too_many_arguments)]
    fn fill_edged(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u32,
        fill: u32,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let on_edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, block: u32) {
        self.fill_edged(x0, y0, z0, x1, y1, z1, block, block);
    }

    fn brick(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill(x0, y0, z0, x1, y1, z1, BLOCK.brick);
    }

    fn fence(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill(x0, y0, z0, x1, y1, z1, BLOCK.fence);
    }

    fn air(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) {
        self.fill(x0, y0, z0, x1, y1, z1, BLOCKS.air);
    }

    /// `fillColumnDown` de briques depuis `(x, -1, z)`.
    fn column(&mut self, x: i32, z: i32) {
        let (wx, mut wy, wz) = self.world(x, -1, z);
        if !self.inside((wx, wy, wz)) {
            return;
        }
        let mut here = self.grid.get_world(wx, wy, wz);
        while here == BLOCKS.air || is_liquid(here) || is_plant(here) {
            if wy <= 1 {
                break;
            }
            self.grid.set(wx, wy, wz, BLOCK.brick);
            wy -= 1;
            here = self.grid.get_world(wx, wy, wz);
        }
        if here == BLOCK.grass {
            self.grid.set(wx, wy, wz, BLOCK.dirt);
        }
    }

    /// Colonnes de fondation sous `xs × zs`, `x` d'abord.
    fn columns(&mut self, xs: impl IntoIterator<Item = i32>, zs: &[i32]) {
        for x in xs {
            for &z in zs {
                self.column(x, z);
            }
        }
    }

    fn stairs(&mut self, data: u8, x: i32, y: i32, z: i32) {
        let block = stairs(self.piece.orientation, data);
        self.place(block, x, y, z);
    }

    /// `createChest` : rien hors du chunk ni sur un coffre ; sinon le coffre (orientation brute 4, ouest),
    /// puis la graine de butin.
    fn chest(&mut self, x: i32, y: i32, z: i32) {
        let p = self.world(x, y, z);
        if !self.inside(p) || self.grid.get_world(p.0, p.1, p.2) == BLOCK.chest {
            return;
        }
        let block =
            block_state_lookup::resolve("minecraft:chest[minecraft:cardinal_direction=west]")
                .unwrap_or(BLOCK.chest);
        self.grid.set(p.0, p.1, p.2, block);
        let mut be = BlockEntity::new(BlockEntityKind::Chest, [p.0, p.1, p.2]);
        fill_loot(&mut be, CHEST_LOOT, self.rng.next_int_unbounded() as u32);
        self.block_entities.push(be);
    }

    /// Générateur de blazes (`MonsterThrone`, 0x4e56d50 : acteur 0xb2b).
    fn spawner(&mut self, x: i32, y: i32, z: i32) {
        let p = self.world(x, y, z);
        if !self.inside(p) {
            return;
        }
        self.grid.set(p.0, p.1, p.2, BLOCK.spawner);
        self.block_entities
            .push(BlockEntity::new_spawner([p.0, p.1, p.2], "minecraft:blaze"));
    }
}

/// Pose la part de `piece` qui tombe dans le chunk `(cx, cz)`.
pub(super) fn place(
    grid: &mut DimGrid,
    cx: i32,
    cz: i32,
    piece: &Piece,
    rng: &mut BedrockRandom,
    block_entities: &mut Vec<BlockEntity>,
    shapes: &mut Shapes,
) {
    let mut p = Pose {
        grid,
        cx,
        cz,
        piece,
        rng,
        block_entities,
        shapes,
    };
    match piece.kind {
        Kind::BridgeStraight => bridge_straight(&mut p),
        Kind::BridgeEndFiller { seed } => bridge_end_filler(&mut p, seed),
        Kind::BridgeCrossing | Kind::Start => bridge_crossing(&mut p),
        Kind::RoomCrossing => room_crossing(&mut p),
        Kind::StairsRoom => stairs_room(&mut p),
        Kind::MonsterThrone => monster_throne(&mut p),
        Kind::CastleEntrance => castle_entrance(&mut p),
        Kind::CastleSmallCorridor => castle_small_corridor(&mut p),
        Kind::CastleSmallCorridorCrossing => castle_small_corridor_crossing(&mut p),
        Kind::CastleSmallCorridorRightTurn { chest } => castle_right_turn(&mut p, chest),
        Kind::CastleSmallCorridorLeftTurn { chest } => castle_left_turn(&mut p, chest),
        Kind::CastleCorridorStairs => castle_corridor_stairs(&mut p),
        Kind::CastleCorridorTBalcony => castle_corridor_t_balcony(&mut p),
        Kind::CastleStalkRoom => castle_stalk_room(&mut p),
    }
}

/// `NBBridgeStraight::postProcess` (0x4e55240).
fn bridge_straight(p: &mut Pose) {
    p.brick(0, 3, 0, 4, 4, 18);
    p.air(1, 5, 0, 3, 7, 18);
    p.brick(0, 5, 0, 0, 5, 18);
    p.brick(4, 5, 0, 4, 5, 18);
    p.brick(0, 2, 0, 4, 2, 5);
    p.brick(0, 2, 13, 4, 2, 18);
    p.brick(0, 0, 0, 4, 1, 3);
    p.brick(0, 0, 15, 4, 1, 18);
    p.columns(0..=4, &[0, 18, 1, 17, 2, 16]);
    p.fence(0, 1, 1, 0, 4, 1);
    p.fence(0, 3, 4, 0, 4, 4);
    p.fence(0, 3, 14, 0, 4, 14);
    p.fence(0, 1, 17, 0, 4, 17);
    p.fence(4, 1, 1, 4, 4, 1);
    p.fence(4, 3, 4, 4, 4, 4);
    p.fence(4, 3, 14, 4, 4, 14);
    p.fence(4, 1, 17, 4, 4, 17);
}

/// `NBBridgeEndFiller::postProcess` (0x4e55a20) : un MT19937 semé par la graine de la pièce donne la
/// longueur de chaque rangée (tirage brut `& 7`, `% 5` ou `% 3`).
fn bridge_end_filler(p: &mut Pose, seed: u32) {
    let mut rng = BedrockRandom::new(seed);
    for x in 0..=4 {
        for y in 3..=4 {
            let z1 = (rng.next_u32() & 7) as i32;
            p.brick(x, y, 0, x, y, z1);
        }
    }
    let z1 = (rng.next_u32() & 7) as i32;
    p.brick(0, 5, 0, 0, 5, z1);
    let z1 = (rng.next_u32() & 7) as i32;
    p.brick(4, 5, 0, 4, 5, z1);
    for x in 0..=4 {
        let z1 = (rng.next_u32() % 5) as i32;
        p.brick(x, 2, 0, x, 2, z1);
    }
    for x in 0..=4 {
        for y in 0..=1 {
            let z1 = (rng.next_u32() % 3) as i32;
            p.brick(x, y, 0, x, y, z1);
        }
    }
}

/// `NBBridgeCrossing::postProcess` (0x4e54430), aussi celui de la pièce de départ.
fn bridge_crossing(p: &mut Pose) {
    p.brick(7, 3, 0, 11, 4, 18);
    p.brick(0, 3, 7, 18, 4, 11);
    p.air(8, 5, 0, 10, 7, 18);
    p.air(0, 5, 8, 18, 7, 10);
    p.brick(7, 5, 0, 7, 5, 7);
    p.brick(7, 5, 11, 7, 5, 18);
    p.brick(11, 5, 0, 11, 5, 7);
    p.brick(11, 5, 11, 11, 5, 18);
    p.brick(0, 5, 7, 7, 5, 7);
    p.brick(11, 5, 7, 18, 5, 7);
    p.brick(0, 5, 11, 7, 5, 11);
    p.brick(11, 5, 11, 18, 5, 11);
    p.brick(7, 2, 0, 11, 2, 5);
    p.brick(7, 2, 13, 11, 2, 18);
    p.brick(7, 0, 0, 11, 1, 3);
    p.brick(7, 0, 15, 11, 1, 18);
    p.columns(7..=11, &[0, 18, 1, 17, 2, 16]);
    p.brick(0, 2, 7, 5, 2, 11);
    p.brick(13, 2, 7, 18, 2, 11);
    p.brick(0, 0, 7, 3, 1, 11);
    p.brick(15, 0, 7, 18, 1, 11);
    for x in 0..=2 {
        for z in 7..=11 {
            p.column(x, z);
            p.column(18 - x, z);
        }
    }
}

/// `NBRoomCrossing::postProcess` (0x4e56380).
fn room_crossing(p: &mut Pose) {
    p.brick(0, 0, 0, 6, 1, 6);
    p.air(0, 2, 0, 6, 7, 6);
    p.brick(0, 2, 0, 1, 6, 0);
    p.brick(0, 2, 6, 1, 6, 6);
    p.brick(5, 2, 0, 6, 6, 0);
    p.brick(5, 2, 6, 6, 6, 6);
    p.brick(0, 2, 0, 0, 6, 1);
    p.brick(0, 2, 5, 0, 6, 6);
    p.brick(6, 2, 0, 6, 6, 1);
    p.brick(6, 2, 5, 6, 6, 6);
    p.brick(2, 6, 0, 4, 6, 0);
    p.fence(2, 5, 0, 4, 5, 0);
    p.brick(2, 6, 6, 4, 6, 6);
    p.fence(2, 5, 6, 4, 5, 6);
    p.brick(0, 6, 2, 0, 6, 4);
    p.fence(0, 5, 2, 0, 5, 4);
    p.brick(6, 6, 2, 6, 6, 4);
    p.fence(6, 5, 2, 6, 5, 4);
    p.columns(0..=6, &[0, 1, 2, 3, 4, 5, 6]);
}

/// `NBStairsRoom::postProcess` (0x4e56860).
fn stairs_room(p: &mut Pose) {
    p.brick(0, 0, 0, 6, 1, 6);
    p.air(0, 2, 0, 6, 10, 6);
    p.brick(0, 2, 0, 1, 8, 0);
    p.brick(5, 2, 0, 6, 8, 0);
    p.brick(0, 2, 1, 0, 8, 6);
    p.brick(6, 2, 1, 6, 8, 6);
    p.brick(1, 2, 6, 5, 8, 6);
    p.fence(0, 3, 2, 0, 5, 4);
    p.fence(6, 3, 2, 6, 5, 2);
    p.fence(6, 3, 4, 6, 5, 4);
    p.place(BLOCK.brick, 5, 2, 5);
    p.brick(4, 2, 5, 4, 3, 5);
    p.brick(3, 2, 5, 3, 4, 5);
    p.brick(2, 2, 5, 2, 5, 5);
    p.brick(1, 2, 5, 1, 6, 5);
    p.brick(1, 7, 1, 5, 7, 4);
    p.air(6, 8, 2, 6, 8, 4);
    p.brick(2, 6, 0, 4, 8, 0);
    p.fence(2, 5, 0, 4, 5, 0);
    p.columns(0..=6, &[0, 1, 2, 3, 4, 5, 6]);
}

/// `NBMonsterThrone::postProcess` (0x4e56d50) : le générateur de blazes est posé à chaque passage dans son
/// chunk (pas de drapeau « déjà posé » comme en Java).
fn monster_throne(p: &mut Pose) {
    p.air(0, 2, 0, 6, 7, 7);
    p.brick(1, 0, 0, 5, 1, 7);
    p.brick(1, 2, 1, 5, 2, 7);
    p.brick(1, 3, 2, 5, 3, 7);
    p.brick(1, 4, 3, 5, 4, 7);
    p.brick(1, 2, 0, 1, 4, 2);
    p.brick(5, 2, 0, 5, 4, 2);
    p.brick(1, 5, 2, 1, 5, 3);
    p.brick(5, 5, 2, 5, 5, 3);
    p.brick(0, 5, 3, 0, 5, 8);
    p.brick(6, 5, 3, 6, 5, 8);
    p.brick(1, 5, 8, 5, 5, 8);
    p.place(BLOCK.fence, 1, 6, 3);
    p.place(BLOCK.fence, 5, 6, 3);
    p.fence(0, 6, 3, 0, 6, 8);
    p.fence(6, 6, 3, 6, 6, 8);
    p.fence(1, 6, 8, 5, 7, 8);
    p.fence(2, 8, 8, 4, 8, 8);
    p.spawner(3, 5, 5);
    p.columns(0..=6, &[0, 1, 2, 3, 4, 5, 6]);
}

/// Murs, toit et créneaux communs à l'entrée et à la salle des verrues (0x4e57580, 0x4e58800).
fn castle_shell(p: &mut Pose) {
    p.brick(0, 3, 0, 12, 4, 12);
    p.air(0, 5, 0, 12, 13, 12);
    p.brick(0, 5, 0, 1, 12, 12);
    p.brick(11, 5, 0, 12, 12, 12);
    p.brick(2, 5, 11, 4, 12, 12);
    p.brick(8, 5, 11, 10, 12, 12);
    p.brick(5, 9, 11, 7, 12, 12);
    p.brick(2, 5, 0, 4, 12, 1);
    p.brick(8, 5, 0, 10, 12, 1);
    p.brick(5, 9, 0, 7, 12, 1);
    p.brick(2, 11, 2, 10, 12, 10);
}

/// Créneaux du toit ; BDS pose deux fois le coin (0, 13, 0) et jamais (12, 13, 12) ici (0x4f57a02).
fn castle_battlements(p: &mut Pose) {
    for i in (1..=11).step_by(2) {
        p.fence(i, 10, 0, i, 11, 0);
        p.fence(i, 10, 12, i, 11, 12);
        p.fence(0, 10, i, 0, 11, i);
        p.fence(12, 10, i, 12, 11, i);
        p.place(BLOCK.brick, i, 13, 0);
        p.place(BLOCK.brick, i, 13, 12);
        p.place(BLOCK.brick, 0, 13, i);
        p.place(BLOCK.brick, 12, 13, i);
        p.place(BLOCK.fence, i + 1, 13, 0);
        p.place(BLOCK.fence, i + 1, 13, 12);
        p.place(BLOCK.fence, 0, 13, i + 1);
        p.place(BLOCK.fence, 12, 13, i + 1);
    }
    p.place(BLOCK.fence, 0, 13, 0);
    p.place(BLOCK.fence, 0, 13, 12);
    p.place(BLOCK.fence, 0, 13, 0);
    p.place(BLOCK.fence, 12, 13, 0);
    for j in [3, 5, 7, 9] {
        p.fence(1, 7, j, 1, 8, j);
        p.fence(11, 7, j, 11, 8, j);
    }
}

/// Pont en croix sous l'entrée et la salle des verrues, avec ses fondations.
fn castle_base(p: &mut Pose) {
    p.brick(4, 2, 0, 8, 2, 12);
    p.brick(0, 2, 4, 12, 2, 8);
    p.brick(4, 0, 0, 8, 1, 3);
    p.brick(4, 0, 9, 8, 1, 12);
    p.brick(0, 0, 4, 3, 1, 8);
    p.brick(9, 0, 4, 12, 1, 8);
    p.columns(4..=8, &[0, 12, 1, 11, 2, 10]);
    for x in 0..=2 {
        for z in 4..=8 {
            p.column(x, z);
            p.column(12 - x, z);
        }
    }
}

/// `NBCastleEntrance::postProcess` (0x4e57580).
fn castle_entrance(p: &mut Pose) {
    castle_shell(p);
    p.fence(5, 8, 0, 7, 8, 0);
    castle_battlements(p);
    castle_base(p);
    p.brick(5, 5, 5, 7, 5, 7);
    p.air(6, 1, 6, 6, 4, 6);
    p.place(BLOCK.brick, 6, 0, 6);
    p.place(BLOCK.lava, 6, 5, 6);
}

/// `NBCastleStalkRoom::postProcess` (0x4e58800).
fn castle_stalk_room(p: &mut Pose) {
    castle_shell(p);
    castle_battlements(p);
    for j in 0..=6 {
        let k = j + 4;
        for x in 5..=7 {
            p.stairs(3, x, 5 + j, k);
        }
        if (1..=4).contains(&j) {
            p.brick(5, 5, k, 7, k, k);
        } else if j > 4 {
            p.brick(5, 8, k, 7, k, k);
        }
        if j >= 1 {
            p.air(5, j + 6, k, 7, j + 9, k);
        }
    }
    for x in 5..=7 {
        p.stairs(3, x, 12, 11);
    }
    p.fence(5, 6, 7, 5, 7, 7);
    p.fence(7, 6, 7, 7, 7, 7);
    p.air(5, 13, 12, 7, 13, 12);
    p.brick(2, 5, 2, 3, 5, 3);
    p.brick(2, 5, 9, 3, 5, 10);
    p.brick(2, 5, 4, 2, 5, 8);
    p.brick(9, 5, 2, 10, 5, 3);
    p.brick(9, 5, 9, 10, 5, 10);
    p.brick(10, 5, 4, 10, 5, 8);
    for z in [2, 3, 9, 10] {
        p.stairs(1, 4, 5, z);
    }
    for z in [2, 3, 9, 10] {
        p.stairs(0, 8, 5, z);
    }
    p.fill(3, 4, 4, 4, 4, 8, BLOCK.soul_sand);
    p.fill(8, 4, 4, 9, 4, 8, BLOCK.soul_sand);
    p.fill(3, 5, 4, 4, 5, 8, BLOCK.wart);
    p.fill(8, 5, 4, 9, 5, 8, BLOCK.wart);
    castle_base(p);
}

/// Plancher, vide et plafond d'un couloir de 5 × 7 × 5, avec ses fondations.
fn corridor_floor(p: &mut Pose) {
    p.brick(0, 0, 0, 4, 1, 4);
    p.air(0, 2, 0, 4, 5, 4);
}

fn corridor_roof(p: &mut Pose) {
    p.brick(0, 6, 0, 4, 6, 4);
    p.columns(0..=4, &[0, 1, 2, 3, 4]);
}

/// `NBCastleSmallCorridorPiece::postProcess` (0x4e5ad60).
fn castle_small_corridor(p: &mut Pose) {
    corridor_floor(p);
    p.brick(0, 2, 0, 0, 5, 4);
    p.brick(4, 2, 0, 4, 5, 4);
    p.fence(0, 3, 1, 0, 4, 1);
    p.fence(0, 3, 3, 0, 4, 3);
    p.fence(4, 3, 1, 4, 4, 1);
    p.fence(4, 3, 3, 4, 4, 3);
    corridor_roof(p);
}

/// `NBCastleSmallCorridorCrossingPiece::postProcess` (0x4e5b3d0).
fn castle_small_corridor_crossing(p: &mut Pose) {
    corridor_floor(p);
    p.brick(0, 2, 0, 0, 5, 0);
    p.brick(4, 2, 0, 4, 5, 0);
    p.brick(0, 2, 4, 0, 5, 4);
    p.brick(4, 2, 4, 4, 5, 4);
    corridor_roof(p);
}

/// `NBCastleSmallCorridorRightTurnPiece::postProcess` (0x4e5b940).
fn castle_right_turn(p: &mut Pose, chest: bool) {
    corridor_floor(p);
    p.brick(0, 2, 0, 0, 5, 4);
    p.fence(0, 3, 1, 0, 4, 1);
    p.fence(0, 3, 3, 0, 4, 3);
    p.brick(4, 2, 0, 4, 5, 0);
    p.brick(1, 2, 4, 4, 5, 4);
    p.fill_edged(1, 3, 4, 1, 4, 4, BLOCK.fence, BLOCK.brick);
    p.fill_edged(3, 3, 4, 3, 4, 4, BLOCK.fence, BLOCK.brick);
    if chest {
        p.chest(1, 2, 3);
    }
    corridor_roof(p);
}

/// `NBCastleSmallCorridorLeftTurnPiece::postProcess` (0x4e5c110).
fn castle_left_turn(p: &mut Pose, chest: bool) {
    corridor_floor(p);
    p.brick(4, 2, 0, 4, 5, 4);
    p.fence(4, 3, 1, 4, 4, 1);
    p.fence(4, 3, 3, 4, 4, 3);
    p.brick(0, 2, 0, 0, 5, 0);
    p.brick(0, 2, 4, 3, 5, 4);
    p.fill_edged(1, 3, 4, 1, 4, 4, BLOCK.fence, BLOCK.brick);
    p.fill_edged(3, 3, 4, 3, 4, 4, BLOCK.fence, BLOCK.brick);
    if chest {
        p.chest(3, 2, 3);
    }
    corridor_roof(p);
}

/// `NBCastleCorridorStairsPiece::postProcess` (0x4e5c8a0) : escaliers de donnée 2, tournés.
fn castle_corridor_stairs(p: &mut Pose) {
    for i in 0..=9 {
        let j = (7 - i).max(1);
        let k = (14 - i).max(j + 5).min(13);
        p.brick(0, 0, i, 4, j, i);
        p.air(1, j + 1, i, 3, k - 1, i);
        if i <= 6 {
            for x in 1..=3 {
                p.stairs(2, x, j + 1, i);
            }
        }
        p.brick(0, k, i, 4, k, i);
        p.brick(0, j + 1, i, 0, k - 1, i);
        p.brick(4, j + 1, i, 4, k - 1, i);
        if i & 1 == 0 {
            p.fence(0, j + 2, i, 0, j + 3, i);
            p.fence(4, j + 2, i, 4, j + 3, i);
        }
        p.columns(0..=4, &[i]);
    }
}

/// `NBCastleCorridorTBalconyPiece::postProcess` (0x4e5d030).
fn castle_corridor_t_balcony(p: &mut Pose) {
    p.brick(0, 0, 0, 8, 1, 8);
    p.air(0, 2, 0, 8, 5, 8);
    p.brick(0, 6, 0, 8, 6, 5);
    p.brick(0, 2, 0, 2, 5, 0);
    p.brick(6, 2, 0, 8, 5, 0);
    p.fence(1, 3, 0, 1, 4, 0);
    p.fence(7, 3, 0, 7, 4, 0);
    p.brick(0, 2, 4, 8, 2, 8);
    p.air(1, 1, 4, 2, 2, 4);
    p.air(6, 1, 4, 7, 2, 4);
    p.fence(0, 3, 8, 8, 3, 8);
    p.fence(0, 3, 6, 0, 3, 7);
    p.fence(8, 3, 6, 8, 3, 7);
    p.brick(0, 3, 4, 0, 5, 5);
    p.brick(8, 3, 4, 8, 5, 5);
    p.brick(1, 3, 5, 2, 5, 5);
    p.brick(6, 3, 5, 7, 5, 5);
    p.fence(1, 4, 5, 1, 5, 5);
    p.fence(7, 4, 5, 7, 5, 5);
    for z in 0..=5 {
        p.columns(0..=8, &[z]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_stairs_exist() {
        for o in 0..4 {
            for d in 0..4 {
                assert_ne!(stairs(o, d), BLOCKS.air, "orientation {o}, donnée {d}");
            }
        }
        let s = stairs(0, 2);
        assert_eq!(
            block_state_lookup::state_int(s, "weirdo_direction"),
            Some(3)
        );
    }

    #[test]
    fn west_chest_exists() {
        assert!(
            block_state_lookup::resolve("minecraft:chest[minecraft:cardinal_direction=west]")
                .is_some()
        );
    }
}
