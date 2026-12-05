//! Base commune des bâtiments isolés de BDS 1.26.52.3 (`ScatteredFeaturePiece` et `StructurePiece`, Linux) :
//! pyramide du désert, temple de la jungle, cabane de sorcière.
//!
//! BDS appelle `postProcess` une fois pour chaque chunk que touche la boîte du bâtiment, avec le générateur
//! de ce chunk, et chaque écriture est bornée au chunk. mc-rs génère chaque chunk seul : le chunk en cours
//! rejoue donc le `postProcess` qui le concerne, avec son propre générateur ([`Canvas`] borne les
//! écritures). L'orientation de ces bâtiments vaut toujours 0 (sud, fixée par le constructeur) : les
//! coordonnées locales s'ajoutent au coin `(x0, y0, z0)` sans rotation, et les états d'orientation sont
//! ceux des tables de `getOrientationData` pour l'orientation 0 (0xd254f10).

use super::canvas::{Canvas, BDS_SEA_LEVEL};
use super::place::fill_loot;
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Bloc écrit `nom[états]` ; l'air si la palette ne le connaît pas (les tests vérifient chaque bloc).
pub(super) fn block(spec: &str) -> u32 {
    let id = block_state_lookup::resolve(spec);
    debug_assert!(id.is_some(), "bloc inconnu de la palette : {spec}");
    id.unwrap_or(BLOCKS.air)
}

/// Escalier `name` dont la donnée héritée est `data` (0 à 3), orienté comme BDS pour l'orientation 0
/// (0xd254b90 : 2 et 3 échangés, 0 et 1 inchangés). `weirdo_direction` vaut ensuite la donnée.
pub(super) fn stairs(name: &str, data: u8) -> u32 {
    let dir = match data {
        2 => 3,
        3 => 2,
        d => d,
    };
    block(&format!("{name}[weirdo_direction={dir}]"))
}

/// `Random::nextBoolean` de BDS (0x8a5aa20) : bit 27 d'un tirage 32 bits.
pub(super) fn next_boolean(rng: &mut BedrockRandom) -> bool {
    (rng.next_u32() >> 27) & 1 != 0
}

/// Bâtiment isolé : boîte dans le monde, orientation sud.
pub(super) struct Piece {
    pub x0: i32,
    pub y0: i32,
    pub z0: i32,
    pub width: i32,
    pub height: i32,
    pub depth: i32,
}

impl Piece {
    /// Boîte de `width × height × depth` au coin nord-ouest du chunk `(cx, cz)`, posée d'abord à
    /// y = 64 (`ScatteredFeaturePiece` 0x4e8b260 : niveau de la mer + 1).
    pub(super) fn new(cx: i32, cz: i32, width: i32, height: i32, depth: i32) -> Self {
        Self {
            x0: cx * 16,
            y0: BDS_SEA_LEVEL + 1,
            z0: cz * 16,
            width,
            height,
            depth,
        }
    }

    /// La boîte touche-t-elle le chunk `(cx, cz)` (seul critère d'appel de `postProcess`) ?
    pub(super) fn touches(&self, cx: i32, cz: i32) -> bool {
        let (x1, z1) = (self.x0 + self.width - 1, self.z0 + self.depth - 1);
        self.x0 >> 4 <= cx && cx <= x1 >> 4 && self.z0 >> 4 <= cz && cz <= z1 >> 4
    }

    /// Position dans le monde du point local `(x, y, z)`.
    pub(super) fn world(&self, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
        (self.x0 + x, self.y0 + y, self.z0 + z)
    }

    /// Le point local est-il dans le chunk en cours (boîte du `postProcess`) ?
    pub(super) fn in_chunk(&self, canvas: &Canvas, x: i32, y: i32, z: i32) -> bool {
        let (wx, wy, wz) = self.world(x, y, z);
        canvas.get(wx, wy, wz).is_some()
    }

    /// Bloc au point local ; l'air hors du chunk, comme `getBlock` borné de BDS.
    pub(super) fn get(&self, canvas: &Canvas, x: i32, y: i32, z: i32) -> u32 {
        let (wx, wy, wz) = self.world(x, y, z);
        canvas.get(wx, wy, wz).unwrap_or(BLOCKS.air)
    }

    /// `placeBlock` (0xd2604a0) : pose le bloc au point local (hors du chunk, [`Canvas`] ne le garde que
    /// comme voisin pour les états de voisinage).
    pub(super) fn place(&self, canvas: &mut Canvas, block: u32, x: i32, y: i32, z: i32) {
        let (wx, wy, wz) = self.world(x, y, z);
        canvas.set(wx, wy, wz, block);
    }

    /// `generateBox` (0xd260890) : `edge` sur les faces de la boîte, `fill` dedans. Avec `skip_air`, seuls
    /// les blocs non vides du chunk sont remplacés.
    pub(super) fn fill(
        &self,
        canvas: &mut Canvas,
        (x0, y0, z0): (i32, i32, i32),
        (x1, y1, z1): (i32, i32, i32),
        edge: u32,
        fill: u32,
        skip_air: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && self.get(canvas, x, y, z) == BLOCKS.air {
                        continue;
                    }
                    let on_edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                    self.place(canvas, if on_edge { edge } else { fill }, x, y, z);
                }
            }
        }
    }

    /// `generateBox` avec sélecteur (0xd260db0) et le sélecteur de pierres moussues du temple de la jungle
    /// (0x4e4f830 : `nextFloat() < 0,4` donne la pierre, sinon la pierre moussue). Sans `skip_air`, un tirage
    /// par position de la boîte, dans le chunk ou non ; avec, un tirage par bloc non vide du chunk. Ordre :
    /// y, puis x, puis z.
    pub(super) fn fill_mossy(
        &self,
        canvas: &mut Canvas,
        rng: &mut BedrockRandom,
        (x0, y0, z0): (i32, i32, i32),
        (x1, y1, z1): (i32, i32, i32),
        skip_air: bool,
    ) {
        let (cobble, mossy) = (BLOCKS.get("minecraft:cobblestone"), mossy_cobblestone());
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if skip_air && self.get(canvas, x, y, z) == BLOCKS.air {
                        continue;
                    }
                    let b = if rng.next_float() < 0.4 {
                        cobble
                    } else {
                        mossy
                    };
                    self.place(canvas, b, x, y, z);
                }
            }
        }
    }

    /// `fillColumnDown` au point local (voir [`fill_column_down`]).
    pub(super) fn fill_column_down(&self, canvas: &mut Canvas, block: u32, x: i32, y: i32, z: i32) {
        let (wx, wy, wz) = self.world(x, y, z);
        fill_column_down(canvas, block, wx, wy, wz);
    }

    /// `createChest` (0xd254ca0) : coffre tourné vers `facing` (donnée brute 2 à 5, nord, sud, ouest, est),
    /// rempli avec la table `table` et une graine tirée par `nextInt()`. Rien hors du chunk ni sur un coffre.
    pub(super) fn chest(
        &self,
        canvas: &mut Canvas,
        rng: &mut BedrockRandom,
        (x, y, z): (i32, i32, i32),
        facing: u8,
        table: &str,
    ) {
        let block = block(&format!(
            "chest[minecraft:cardinal_direction={}]",
            cardinal(facing)
        ));
        self.container(canvas, rng, (x, y, z), block, BlockEntityKind::Chest, table);
    }

    /// `createDispenser` (0xd255620) : distributeur tourné vers `facing` (`facing_direction` brut), rempli
    /// avec la table `table`. Rien hors du chunk ni sur un distributeur.
    pub(super) fn dispenser(
        &self,
        canvas: &mut Canvas,
        rng: &mut BedrockRandom,
        (x, y, z): (i32, i32, i32),
        facing: u8,
        table: &str,
    ) {
        let block = block(&format!("dispenser[facing_direction={facing}]"));
        self.container(
            canvas,
            rng,
            (x, y, z),
            block,
            BlockEntityKind::Dispenser,
            table,
        );
    }

    fn container(
        &self,
        canvas: &mut Canvas,
        rng: &mut BedrockRandom,
        (x, y, z): (i32, i32, i32),
        block: u32,
        kind: BlockEntityKind,
        table: &str,
    ) {
        if !self.in_chunk(canvas, x, y, z) {
            return;
        }
        let name = BLOCKS.name_for(block);
        if BLOCKS.name_for(self.get(canvas, x, y, z)) == name {
            return;
        }
        self.place(canvas, block, x, y, z);
        let (wx, wy, wz) = self.world(x, y, z);
        let mut be = BlockEntity::new(kind, [wx, wy, wz]);
        fill_loot(&mut be, table, rng.next_int_unbounded() as u32);
        canvas.add_block_entity(be);
    }

    /// Hauteur d'une colonne telle que la lisent les bâtiments : juste au-dessus du plus haut bloc solide, eau
    /// comprise (`getAboveTopSolidBlock(…, includeWater = true, includeLeaves = false)`). La mer s'arrête à
    /// y = 62 : une colonne sous la mer vaut 63, le niveau de la mer de la dimension.
    ///
    /// shortcut: l'eau est comptée jusqu'au niveau de la mer seulement, pas les lacs ni les rivières perchés,
    /// à reprendre si un bâtiment mesuré contre BDS tombe au bord d'un lac.
    pub(super) fn ground(canvas: &mut Canvas, x: i32, z: i32) -> i32 {
        canvas.above_top_solid(x, z).max(BDS_SEA_LEVEL)
    }

    /// `updateAverageGroundHeight` (0x4e8b570) pendant le `postProcess` du chunk `(cx, cz)` : moyenne
    /// entière de la hauteur des colonnes de la boîte qui tombent dans ce chunk ([`Piece::ground`], qui vaut au
    /// moins le niveau de la mer de la dimension), plus `offset`. `false` si aucune colonne n'y tombe (BDS ne pose alors rien).
    pub(super) fn settle_average(
        &mut self,
        canvas: &mut Canvas,
        cx: i32,
        cz: i32,
        offset: i32,
    ) -> bool {
        let (mut sum, mut count) = (0i32, 0i32);
        for z in self.z0..self.z0 + self.depth {
            for x in self.x0..self.x0 + self.width {
                if x >> 4 == cx && z >> 4 == cz {
                    sum += Self::ground(canvas, x, z);
                    count += 1;
                }
            }
        }
        if count == 0 {
            return false;
        }
        self.y0 = sum / count + offset;
        true
    }
}

/// `cardinal_direction` d'un coffre pour la donnée brute 2 à 5.
fn cardinal(facing: u8) -> &'static str {
    match facing {
        2 => "north",
        3 => "south",
        4 => "west",
        _ => "east",
    }
}

fn mossy_cobblestone() -> u32 {
    BLOCKS.get("minecraft:mossy_cobblestone")
}

/// `fillColumnDown` (0xd255920) : depuis le point `(x, y, z)` du monde, descend en posant `block` tant que le
/// bloc est de l'air, un liquide ou une plante, jusqu'à la hauteur minimale + 1 exclue ; un bloc d'herbe sous
/// la colonne devient de la terre. Seulement si le point de départ est dans le chunk.
pub(super) fn fill_column_down(canvas: &mut Canvas, block: u32, x: i32, y: i32, z: i32) {
    let mut wy = y;
    let Some(mut here) = canvas.get(x, wy, z) else {
        return;
    };
    while here == BLOCKS.air || is_liquid(here) || is_plant(here) {
        if wy <= crate::world::worldgen::noise_chunk::MIN_Y + 1 {
            break;
        }
        canvas.set(x, wy, z, block);
        wy -= 1;
        here = canvas.get(x, wy, z).unwrap_or(BLOCKS.air);
    }
    if here == BLOCKS.get("minecraft:grass_block") {
        canvas.set(x, wy, z, BLOCKS.get("minecraft:dirt"));
    }
}

pub(super) fn is_liquid(id: u32) -> bool {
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
/// shortcut: assimilé aux blocs non solides qui ne sont ni air ni liquide (herbe, fleurs, neige en couche…),
/// la table des matériaux de BDS n'étant pas relevée, à reprendre si une colonne de fondation s'arrête
/// ailleurs que chez BDS.
fn is_plant(id: u32) -> bool {
    id != BLOCKS.air && !is_liquid(id) && !physics::is_solid(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stairs_orientation_swaps_north_south() {
        let s = stairs("minecraft:stone_stairs", 3);
        assert_eq!(
            block_state_lookup::state_int(s, "weirdo_direction"),
            Some(2)
        );
        let s = stairs("minecraft:stone_stairs", 1);
        assert_eq!(
            block_state_lookup::state_int(s, "weirdo_direction"),
            Some(1)
        );
    }

    #[test]
    fn piece_touches_its_chunks() {
        let p = Piece::new(3, -2, 21, 15, 21);
        assert!(p.touches(3, -2) && p.touches(4, -1));
        assert!(!p.touches(5, -2) && !p.touches(3, 0));
        let hut = Piece::new(3, -2, 7, 7, 9);
        assert!(hut.touches(3, -2) && !hut.touches(4, -2));
    }

    #[test]
    fn chest_and_dispenser_states_exist() {
        for f in 2..=5 {
            assert!(block_state_lookup::resolve(&format!(
                "chest[minecraft:cardinal_direction={}]",
                cardinal(f)
            ))
            .is_some());
            assert!(
                block_state_lookup::resolve(&format!("dispenser[facing_direction={f}]")).is_some()
            );
        }
    }
}
