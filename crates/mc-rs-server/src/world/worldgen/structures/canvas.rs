//! Pose des structures dans la grille d'un chunk.
//!
//! BDS construit une structure pendant le `postProcess` d'un chunk et écrit aussi dans les chunks voisins
//! (une épave entière est posée depuis le chunk de son origine). mc-rs génère chaque chunk seul : chaque
//! chunk rejoue donc les structures qui le touchent, avec le même générateur que BDS (celui du chunk qui
//! les construit), et ne garde que les blocs qui tombent chez lui. [`Canvas`] fait ce découpage.

use std::collections::HashMap;

use crate::block_entities::BlockEntity;
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::noise_chunk::{MAX_Y, MIN_Y};

/// Niveau de la mer de la dimension chez BDS (champ lu par les structures : épaves échouées posées au moins
/// à cette hauteur, eau à la place des blocs de données jusqu'à cette hauteur comprise).
pub(crate) const BDS_SEA_LEVEL: i32 = 63;

/// Bloc du terrain avant la décoration : BDS pose ses structures avant les arbres, la végétation et les
/// coraux (portail en ruine : herbe et fleurs jamais posées sur le netherrack, coraux et herbiers posés dessus ;
/// manoir : fondations de pierre taillée là où mc-rs a des arbres). Le générateur de mc-rs décore d'abord ; une
/// structure lit donc la décoration comme de l'air, ou de l'eau pour la flore aquatique.
/// shortcut: décoration reconnue à son nom et à l'absence de collision, sans l'eau sous les arbres ni les
/// blocs que la décoration a remplacés (terre sous les troncs), à reprendre quand le générateur exposera sa
/// grille d'avant la décoration.
pub(crate) fn undecorated(b: u32) -> u32 {
    if b == BLOCKS.air || b == BLOCKS.water || b == BLOCKS.lava {
        return b;
    }
    let name = BLOCKS
        .name_for(b)
        .map_or("", |n| n.strip_prefix("minecraft:").unwrap_or(n));
    let aquatic = name.contains("coral") || matches!(name, "kelp" | "seagrass" | "sea_pickle");
    if aquatic {
        return BLOCKS.water;
    }
    let decoration = name.ends_with("_log")
        || name.ends_with("_wood")
        || name.ends_with("leaves")
        || name.ends_with("mushroom_block")
        || name.ends_with("mangrove_roots")
        || matches!(
            name,
            "vine"
                | "cocoa"
                | "bee_nest"
                | "pumpkin"
                | "melon_block"
                | "cactus"
                | "bamboo"
                | "azalea"
                | "flowering_azalea"
                | "snow_layer"
        )
        || (name != "flowing_water"
            && name != "flowing_lava"
            && !crate::block::physics::is_solid(b));
    if decoration {
        BLOCKS.air
    } else {
        b
    }
}

/// Créature posée par une structure (`postProcessMobsAt` des pièces de BDS, blocs de données des gabarits),
/// créée par la boucle principale à l'arrivée du chunk généré (`structure_mobs`).
#[derive(Debug, Clone, PartialEq)]
pub struct StructureMob {
    /// Identifiant de l'entité (`minecraft:witch`).
    pub identifier: String,
    /// Événement d'apparition de la définition (`minecraft:spawn_from_village`) ; `None` pour
    /// `minecraft:entity_spawned`.
    pub event: Option<String>,
    /// Position des pieds.
    pub position: [f32; 3],
    /// Wagonnet à coffre : table de butin et graine de son contenu.
    pub loot: Option<crate::block_entities::PendingLoot>,
    /// Créature d'un gabarit de pièce jigsaw (blocs de données des villages, entités des bastions) : BDS la
    /// crée à la pose des blocs, et la perd si `doMobSpawning` est faux. Les autres viennent du passage
    /// `postProcessMobs` (0xd351430), qui attend que la règle redevienne vraie.
    pub template: bool,
    /// Chunk `(cx, cz)` dont la boîte ne doit pas déjà contenir une créature du même type, sinon celle-ci
    /// n'apparaît pas (gardien du bâtiment du monument, 0x4f6be60).
    pub unique_in_chunk: Option<(i32, i32)>,
}

/// Grille du chunk en cours et ce qu'y ajoutent les structures.
pub(crate) struct Canvas<'a> {
    grid: &'a mut [u32],
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub seed: u64,
    pub block_entities: Vec<BlockEntity>,
    /// Créatures posées dans le chunk.
    pub mobs: Vec<StructureMob>,
    surfaces: HashMap<(i32, i32), Box<[[i32; 16]; 16]>>,
    /// Blocs de structure posés juste au-delà du bord du chunk : voisins des blocs du chunk.
    border: HashMap<(i32, i32, i32), u32>,
    /// Blocks placed in the chunk whose neighbour states are still to compute, each with whether its connections
    /// towards the neighbouring chunks stay those of its template (see [`Canvas::keep_template_edges`]).
    shaped: Vec<(i32, i32, i32, bool)>,
    /// Do the fences and panes placed now keep their template connections towards the neighbouring chunks?
    template_edges: bool,
    /// Hauteurs de la grille : plancher compris, plafond exclu.
    min_y: i32,
    max_y: i32,
    /// Grille du Nether : pas de surface de l'Overworld à estimer au-delà du bord.
    nether: bool,
}

impl<'a> Canvas<'a> {
    pub(crate) fn new(grid: &'a mut [u32], seed: u64, chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            grid,
            chunk_x,
            chunk_z,
            seed,
            block_entities: Vec::new(),
            mobs: Vec::new(),
            surfaces: HashMap::new(),
            border: HashMap::new(),
            shaped: Vec::new(),
            template_edges: false,
            min_y: MIN_Y,
            max_y: MAX_Y,
            nether: false,
        }
    }

    /// Canvas sur la grille d'un chunk du Nether (`DimGrid`, hauteurs `min_y` à `min_y + height`, même
    /// disposition que la grille de l'Overworld : 256 blocs par couche, `x * 16 + z`).
    pub(crate) fn nether(
        grid: &'a mut [u32],
        seed: u64,
        chunk_x: i32,
        chunk_z: i32,
        min_y: i32,
        height: i32,
    ) -> Self {
        Self {
            min_y,
            max_y: min_y + height,
            nether: true,
            ..Self::new(grid, seed, chunk_x, chunk_z)
        }
    }

    /// Plancher (compris) et plafond (exclu) de la grille.
    pub(crate) fn heights(&self) -> (i32, i32) {
        (self.min_y, self.max_y)
    }

    /// La colonne `(x, z)` (coordonnées du monde) appartient-elle au chunk en cours ?
    pub(crate) fn contains(&self, x: i32, z: i32) -> bool {
        x >> 4 == self.chunk_x && z >> 4 == self.chunk_z
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        (self.contains(x, z) && (self.min_y..self.max_y).contains(&y))
            .then(|| (y - self.min_y) as usize * 256 + ((x & 15) * 16 + (z & 15)) as usize)
    }

    /// Bloc en `(x, y, z)`, `None` hors du chunk.
    pub(crate) fn get(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        self.index(x, y, z).map(|i| self.grid[i])
    }

    /// La colonne `(x, z)` touche-t-elle le chunk (chunk ou bande d'un bloc autour) ?
    pub(crate) fn near(&self, x: i32, z: i32) -> bool {
        let (x0, z0) = (self.chunk_x * 16, self.chunk_z * 16);
        (x0 - 1..=x0 + 16).contains(&x) && (z0 - 1..=z0 + 16).contains(&z)
    }

    /// Pose un bloc de structure. Dans le chunk, une block entity déjà posée à cet endroit disparaît ; juste
    /// au-delà du bord, le bloc est seulement gardé comme voisin ; plus loin, il est ignoré.
    pub(crate) fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        if let Some(i) = self.index(x, y, z) {
            self.grid[i] = block;
            self.block_entities.retain(|b| b.position != [x, y, z]);
            if super::shapes::has_shape(block) {
                self.shaped.push((x, y, z, self.template_edges));
            }
        } else if self.near(x, z) {
            self.border.insert((x, y, z), block);
        }
    }

    /// Bloc voisin d'un bloc du chunk, au besoin au-delà du bord : bloc de structure posé là, sinon terrain
    /// estimé par sa hauteur (pierre sous la surface, air au-dessus).
    ///
    /// shortcut: au-delà du bord, le terrain est réduit à pierre ou air (ni eau, ni arbres, ni grottes), à
    /// reprendre si un écart de raccord des barrières ou des escaliers apparaît aux bords des chunks.
    fn neighbour(&mut self, x: i32, y: i32, z: i32) -> u32 {
        if let Some(b) = self.get(x, y, z) {
            return b;
        }
        if let Some(&b) = self.border.get(&(x, y, z)) {
            return b;
        }
        // shortcut: au-delà du bord d'un chunk du Nether, le terrain est lu comme de l'air, à reprendre si un
        // écart de raccord des escaliers ou des barrières des bastions apparaît aux bords des chunks.
        if self.nether {
            return BLOCKS.air;
        }
        if y < self.above_top_solid(x, z) {
            BLOCKS.stone
        } else {
            BLOCKS.air
        }
    }

    /// Calcule les états de voisinage des blocs posés, une fois toutes les structures du chunk posées : les
    /// angles des escaliers d'abord, puis les raccords des barrières et des vitres, qui dépendent de la face
    /// que présente un escalier voisin, puis les murets de haut en bas (le poteau d'un muret dépend de celui
    /// du muret posé dessus).
    pub(crate) fn finish_shapes(&mut self) {
        let mut shaped = std::mem::take(&mut self.shaped);
        shaped.sort_by_key(|&(_, y, _, _)| std::cmp::Reverse(y));
        for pass in 0..3 {
            for &(x, y, z, template_edges) in &shaped {
                let Some(id) = self.get(x, y, z) else {
                    continue;
                };
                let kind = if super::shapes::is_stairs(id) {
                    0
                } else if super::shapes::is_wall(id) {
                    2
                } else {
                    1
                };
                if kind != pass {
                    continue;
                }
                let mut around = [[BLOCKS.air; 3]; 3];
                for (dx, row) in around.iter_mut().enumerate() {
                    for (dz, cell) in row.iter_mut().enumerate() {
                        if dx != 1 || dz != 1 {
                            *cell = self.neighbour(x + dx as i32 - 1, y, z + dz as i32 - 1);
                        }
                    }
                }
                let above = self.neighbour(x, y + 1, z);
                let new = super::shapes::refresh(id, |dx, dy, dz| {
                    if dy == 1 {
                        above
                    } else {
                        around[(dx + 1) as usize][(dz + 1) as usize]
                    }
                });
                let new = if kind == 1 && template_edges {
                    self.template_edge_connections(id, new, x, z)
                } else {
                    new
                };
                if new != id {
                    let i = self.index(x, y, z).expect("bloc du chunk");
                    self.grid[i] = new;
                }
            }
        }
    }

    /// Fences and panes placed from now on keep their template connections towards the neighbouring chunks: in BDS,
    /// the neighbour in another chunk is not placed yet when the fence is.
    ///
    /// Measured on four villages of the `structures` suite (plains, savanna, taiga, abandoned snowy): 21 fences and
    /// panes with states that differ from BDS instead of 29. Two edge fences there still follow their neighbour.
    ///
    /// shortcut: rule measured on villages only, extend it to other structures (mansion, bastions) once their edge
    /// fences and panes are measured.
    pub(crate) fn keep_template_edges(&mut self, keep: bool) {
        self.template_edges = keep;
    }

    /// `new` (recomputed connections of the fence or pane `id` at `(x, z)`), with the connections of `id` on the sides
    /// facing neighbouring chunks.
    fn template_edge_connections(&self, id: u32, new: u32, x: i32, z: i32) -> u32 {
        let mut keep = Vec::with_capacity(2);
        for (key, dx, dz) in [
            ("minecraft:connection_east", 1, 0),
            ("minecraft:connection_west", -1, 0),
            ("minecraft:connection_south", 0, 1),
            ("minecraft:connection_north", 0, -1),
        ] {
            if !self.contains(x + dx, z + dz) {
                if let Some(v) = block_state_lookup::state_int(id, key) {
                    keep.push((key, if v != 0 { "1" } else { "0" }));
                }
            }
        }
        block_state_lookup::with_states(new, &keep).unwrap_or(new)
    }

    /// Hauteur de la colonne `(x, z)` du chunk (juste au-dessus du plus haut bloc qui n'est pas de l'air),
    /// lue sur la grille telle que les structures déjà posées l'ont laissée ; `None` hors du chunk.
    pub(crate) fn column_height(&self, x: i32, z: i32) -> Option<i32> {
        if !self.contains(x, z) {
            return None;
        }
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let top = (self.min_y..self.max_y)
            .rev()
            .find(|&y| self.grid[(y - self.min_y) as usize * 256 + lx * 16 + lz] != BLOCKS.air);
        Some(top.map_or(self.min_y, |y| y + 1))
    }

    /// Ajoute une créature `identifier` aux pieds en `position` si elle tombe dans le chunk : chaque chunk rejoue
    /// la structure entière, seul celui qui contient la créature la garde.
    pub(crate) fn add_mob(&mut self, identifier: &str, event: Option<&str>, position: [f32; 3]) {
        self.push_mob(identifier, event, position, false);
    }

    /// Comme [`Self::add_mob`], pour une créature d'un gabarit de pièce jigsaw ([`StructureMob::template`]).
    pub(crate) fn add_template_mob(
        &mut self,
        identifier: &str,
        event: Option<&str>,
        position: [f32; 3],
    ) {
        self.push_mob(identifier, event, position, true);
    }

    fn push_mob(
        &mut self,
        identifier: &str,
        event: Option<&str>,
        position: [f32; 3],
        template: bool,
    ) {
        if self.contains(position[0].floor() as i32, position[2].floor() as i32) {
            self.mobs.push(StructureMob {
                identifier: identifier.to_string(),
                event: event.map(str::to_string),
                position,
                loot: None,
                template,
                unique_in_chunk: None,
            });
        }
    }

    /// Ajoute une block entity (coffre, générateur) si elle tombe dans le chunk.
    pub(crate) fn add_block_entity(&mut self, be: BlockEntity) {
        let [x, y, z] = be.position;
        if self.index(x, y, z).is_some() {
            self.block_entities.retain(|b| b.position != be.position);
            self.block_entities.push(be);
        }
    }

    /// Hauteur juste au-dessus du plus haut bloc solide de la colonne `(x, z)` (l'eau ne compte pas),
    /// lue sur le terrain avant décoration, identique quel que soit le chunk qui la demande.
    pub(crate) fn above_top_solid(&mut self, x: i32, z: i32) -> i32 {
        let key = (x >> 4, z >> 4);
        let seed = self.seed;
        let s = self
            .surfaces
            .entry(key)
            .or_insert_with(|| super::super::noise_chunk::surfaces_of(seed, key.0, key.1));
        s[(x & 15) as usize][(z & 15) as usize] + 1
    }

    /// Air ou eau selon l'altitude : ce que BDS laisse à la place d'un bloc de données d'un gabarit (eau
    /// jusqu'au niveau de la mer de la dimension, 63, compris).
    pub(crate) fn air_or_water(y: i32) -> u32 {
        if y <= BDS_SEA_LEVEL {
            BLOCKS.water
        } else {
            BLOCKS.air
        }
    }
}
