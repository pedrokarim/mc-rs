//! Décoration du Nether de BDS (`NetherGenerator::decorateWorldGenPostProcess`, `0x51650f0` du
//! `bedrock_server` Linux 1.26.52.3), pour un chunk source.
//!
//! Un seul MT, initialisé avec la graine du chunk ([`ChunkSeeds`]), sert à toute la suite ; chaque
//! feature y tire ses propres valeurs. L'ordre et les tirages sont ceux du binaire :
//!
//! 1. 8 sources de lave (`0x49be520`, ouvertes) en `(+8 + nextInt(16), nextInt(120) + 4, +8 + nextInt(16))` ;
//! 2. du feu (`0x49bc4c0`) `nextInt(nextInt(10) + 1) + 1` fois, même tirage de position ;
//! 3. de la glowstone (`0x51c9160`) `nextInt(nextInt(10) + 1)` fois, puis 10 fois avec `y = nextInt(128)` ;
//! 4. un champignon brun puis un rouge (`0x49b9020`), chacun après un `nextInt(1)` toujours nul ;
//! 5. les filons nommés, posés depuis le coin du chunk (le filon ajoute lui-même 8) : or ×10, quartz
//!    ×16, lave enfermée ×16, magma ×9, gravier ×2, blackstone ×2 ;
//! 6. le MT est réinitialisé avec la même graine pour la passe des biomes ([`super::nether_biome_features`]),
//!    dont les `iterations` écrites en Molang (piliers de basalte) tirent dans ce MT ;
//! 7. après un tirage, les débris antiques (`NoSurfaceOreFeature`, `0x49bead0`) : ×2 profonds, ×2 hauts.
//!
//! Chaque feature d'un chunk source `S` écrit dans `[S·16, S·16 + 31]` en x et en z, et lit une case
//! de plus : la décoration reçoit un [`DimArea`] qui couvre les voisins.

use std::sync::LazyLock;

use super::block_registry::BLOCKS;
use super::dimension_grid::DimArea;
use super::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::worldgen::ore_features::OreBlob;

struct NetherBlocks {
    netherrack: u32,
    soul_soil: u32,
    basalt: u32,
    blackstone: u32,
    glowstone: u32,
    fire: u32,
    soul_fire: u32,
    brown_mushroom: u32,
    red_mushroom: u32,
    mycelium: u32,
    podzol: u32,
    crimson_nylium: u32,
    warped_nylium: u32,
    nether_gold_ore: u32,
    quartz_ore: u32,
    magma: u32,
    gravel: u32,
    ancient_debris: u32,
    soul_sand: u32,
}

static NB: LazyLock<NetherBlocks> = LazyLock::new(|| NetherBlocks {
    netherrack: BLOCKS.get("minecraft:netherrack"),
    soul_soil: BLOCKS.get("minecraft:soul_soil"),
    basalt: BLOCKS.get("minecraft:basalt"),
    blackstone: BLOCKS.get("minecraft:blackstone"),
    glowstone: BLOCKS.get("minecraft:glowstone"),
    fire: BLOCKS.get("minecraft:fire"),
    soul_fire: BLOCKS.get("minecraft:soul_fire"),
    brown_mushroom: BLOCKS.get("minecraft:brown_mushroom"),
    red_mushroom: BLOCKS.get("minecraft:red_mushroom"),
    mycelium: BLOCKS.get("minecraft:mycelium"),
    podzol: BLOCKS.get("minecraft:podzol"),
    crimson_nylium: BLOCKS.get("minecraft:crimson_nylium"),
    warped_nylium: BLOCKS.get("minecraft:warped_nylium"),
    nether_gold_ore: BLOCKS.get("minecraft:nether_gold_ore"),
    quartz_ore: BLOCKS.get("minecraft:quartz_ore"),
    magma: BLOCKS.get("minecraft:magma"),
    gravel: BLOCKS.get("minecraft:gravel"),
    ancient_debris: BLOCKS.get("minecraft:ancient_debris"),
    soul_sand: BLOCKS.get("minecraft:soul_sand"),
});

/// Directions de `Facing` : bas, haut, nord, sud, ouest, est (table `0x19b3c50`).
const FACING: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

/// Décore le chunk source `(chunk_x, chunk_z)`, de biome `biome` (celui de son coin bas), dans le carré
/// de chunks `area`.
pub fn decorate(area: &mut DimArea, chunk_x: i32, chunk_z: i32, seed: u64, biome: u32) {
    let nb = &*NB;
    let chunk_seed = ChunkSeeds::new(seed).at(chunk_x, chunk_z);
    let mut r = BedrockRandom::new(chunk_seed);
    let (x0, z0) = (chunk_x * 16, chunk_z * 16);
    let (cx, cz) = (x0 + 8, z0 + 8);

    for _ in 0..8 {
        let x = r.next_int(16) + cx;
        let y = r.next_int(120) + 4;
        let z = r.next_int(16) + cz;
        spring(area, (x, y, z), false);
    }
    let bound = r.next_int(10) + 1;
    let fires = r.next_int(bound) + 1;
    for _ in 0..fires {
        let x = r.next_int(16) + cx;
        let y = r.next_int(120) + 4;
        let z = r.next_int(16) + cz;
        fire(area, nb, &mut r, (x, y, z));
    }
    let bound = r.next_int(10) + 1;
    let glowstones = r.next_int(bound);
    for _ in 0..glowstones {
        let x = r.next_int(16) + cx;
        let y = r.next_int(120) + 4;
        let z = r.next_int(16) + cz;
        glowstone(area, nb, &mut r, (x, y, z));
    }
    for _ in 0..10 {
        let x = r.next_int(16) + cx;
        let y = r.next_int(128);
        let z = r.next_int(16) + cz;
        glowstone(area, nb, &mut r, (x, y, z));
    }
    for block in [nb.brown_mushroom, nb.red_mushroom] {
        if r.next_int(1) == 0 {
            let x = r.next_int(16) + cx;
            let y = r.next_int(128);
            let z = r.next_int(16) + cz;
            mushroom(area, nb, &mut r, (x, y, z), block);
        }
    }

    let rack = [nb.netherrack];
    for _ in 0..10 {
        let pos = corner_pos(&mut r, x0, z0, 108, 10);
        ore(area, &mut r, 10, pos, nb.nether_gold_ore, &rack);
    }
    for _ in 0..16 {
        let pos = corner_pos(&mut r, x0, z0, 108, 10);
        ore(area, &mut r, 14, pos, nb.quartz_ore, &rack);
    }
    for _ in 0..16 {
        let pos = corner_pos(&mut r, x0, z0, 108, 10);
        spring(area, pos, true);
    }
    for _ in 0..9 {
        let pos = corner_pos(&mut r, x0, z0, 14, 23);
        ore(
            area,
            &mut r,
            28,
            pos,
            nb.magma,
            &[nb.netherrack, nb.blackstone],
        );
    }
    for _ in 0..2 {
        let pos = corner_pos(&mut r, x0, z0, 32, 5);
        ore(area, &mut r, 33, pos, nb.gravel, &rack);
    }
    for _ in 0..2 {
        let pos = corner_pos(&mut r, x0, z0, 32, 5);
        ore(area, &mut r, 33, pos, nb.blackstone, &rack);
    }

    let mut r = BedrockRandom::new(chunk_seed);
    super::nether_biome_features::decorate(area, chunk_x, chunk_z, chunk_seed, biome, &mut r);
    // Les débris suivent le MT réinitialisé après un tirage : décalage mesuré sur les 77 chunks de
    // BDS qui en contiennent (friches et forêts carmin, toutes à un tirage) ; l'appel qui le consomme
    // dans la passe des biomes n'est pas encore localisé. La vallée des âmes en ajoute un, avant
    // celui-ci : le `Math.Random(10, 20)` des piliers de basalte (débris de la zone de mesure de 58,5 à
    // 87,1 %).
    r.next_u32();

    for _ in 0..2 {
        let pos = corner_pos(&mut r, x0, z0, 16, 8);
        debris(area, nb, &mut r, pos, 4);
    }
    for _ in 0..2 {
        let pos = corner_pos(&mut r, x0, z0, 112, 8);
        debris(area, nb, &mut r, pos, 3);
    }
}

/// Position tirée depuis le coin du chunk : `x`, `nextInt(y_range) + y_min`, puis `z`.
fn corner_pos(
    r: &mut BedrockRandom,
    x0: i32,
    z0: i32,
    y_range: i32,
    y_min: i32,
) -> (i32, i32, i32) {
    let x = r.next_int(16) + x0;
    let y = r.next_int(y_range) + y_min;
    let z = r.next_int(16) + z0;
    (x, y, z)
}

/// Source de lave (`HellSpringFeature`, `0x49be520`) : netherrack au-dessus, case vide ou de
/// netherrack, puis compte de la netherrack et de l'air sur les quatre côtés et dessous.
///
/// Après chaque essai, la décoration de BDS programme une mise à jour de lave sans délai à la position
/// (`0xc9d2c20`, délai 0 dans `r8d`), jouée quand le chunk tourne et seulement si le bloc y est encore de la
/// lave : la source pose ainsi sa cascade. Relevé dans un monde de BDS 1.26.66.1 où un joueur est resté
/// 35 s : toutes les sources ouvertes des chunks qui ont tourné ont coulé, et les coulées
/// arrivées au bord gardent leurs mises à jour dans la clé `PendingTicks` du chunk voisin, qui n'a pas tourné.
fn spring(area: &mut DimArea, (x, y, z): (i32, i32, i32), inside_rock: bool) {
    let rack = NB.netherrack;
    if area.get(x, y + 1, z) != rack {
        return;
    }
    let here = area.get(x, y, z);
    if here != BLOCKS.air && here != rack {
        return;
    }
    let sides = [
        (x - 1, y, z),
        (x + 1, y, z),
        (x, y, z - 1),
        (x, y, z + 1),
        (x, y - 1, z),
    ];
    let rock = sides
        .iter()
        .filter(|&&(sx, sy, sz)| area.get(sx, sy, sz) == rack)
        .count();
    let holes = sides
        .iter()
        .filter(|&&(sx, sy, sz)| area.get(sx, sy, sz) == BLOCKS.air)
        .count();
    if (rock == 4 && !inside_rock && holes == 1) || rock == 5 {
        area.set(x, y, z, BLOCKS.lava);
        area.schedule_tick(x, y, z);
    }
}

/// Feu (`0x49bc4c0`) : 64 essais autour de la position, sur la netherrack ou le sol des âmes.
fn fire(area: &mut DimArea, nb: &NetherBlocks, r: &mut BedrockRandom, (x, y, z): (i32, i32, i32)) {
    for _ in 0..64 {
        let dz = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        let dy = (r.next_u32() & 3) as i32 - (r.next_u32() & 3) as i32;
        let dx = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        let (px, py, pz) = (x + dx, y + dy, z + dz);
        if area.get(px, py, pz) != BLOCKS.air {
            continue;
        }
        let below = area.get(px, py - 1, pz);
        if below == nb.netherrack {
            area.set(px, py, pz, nb.fire);
        } else if below == nb.soul_soil {
            area.set(px, py, pz, nb.soul_fire);
        }
    }
}

/// Glowstone (`0x51c9160`) : sous un plafond de netherrack, de basalte ou de blackstone, une
/// première case puis 1 500 essais vers le bas, posés là où exactement une voisine est déjà de la
/// glowstone.
fn glowstone(
    area: &mut DimArea,
    nb: &NetherBlocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    if area.get(x, y, z) != BLOCKS.air {
        return;
    }
    let ceiling = area.get(x, y + 1, z);
    if ceiling != nb.netherrack && ceiling != nb.basalt && ceiling != nb.blackstone {
        return;
    }
    area.set(x, y, z, nb.glowstone);
    for _ in 0..1500 {
        let dz = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        let dy = r.next_int(12);
        let dx = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        let (px, py, pz) = (x + dx, y - dy, z + dz);
        if area.get(px, py, pz) != BLOCKS.air {
            continue;
        }
        let touching = FACING
            .iter()
            .filter(|&&(fx, fy, fz)| area.get(px + fx, py + fy, pz + fz) == nb.glowstone)
            .count();
        if touching == 1 {
            area.set(px, py, pz, nb.glowstone);
        }
    }
}

/// Champignon (feature de buisson, `0x49b9020`) : 64 essais, le premier à la position même, les
/// suivants décalés ; les six tirages de chaque décalage ont lieu à chaque tour.
fn mushroom(
    area: &mut DimArea,
    nb: &NetherBlocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    block: u32,
) {
    let (mut px, mut py, mut pz) = (x, y, z);
    for _ in 0..64 {
        if area.get(px, py, pz) == BLOCKS.air {
            let below = area.get(px, py - 1, pz);
            // shortcut: hors mycélium, podzol et nylium, BDS demande au bloc s'il survit
            // (`vtable + 0x220`, lumière comprise) ; mc-rs accepte tout bloc plein du Nether, à
            // reprendre si la comparaison des champignons avec BDS s'écarte.
            let soil = [nb.mycelium, nb.podzol, nb.crimson_nylium, nb.warped_nylium];
            if soil.contains(&below) || is_full_nether_block(nb, below) {
                area.set(px, py, pz, block);
            }
        }
        let dz = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        let dy = (r.next_u32() & 3) as i32 - (r.next_u32() & 3) as i32;
        let dx = (r.next_u32() & 7) as i32 - (r.next_u32() & 7) as i32;
        (px, py, pz) = (x + dx, y + dy, z + dz);
    }
}

/// Bloc plein du terrain du Nether, sur lequel un champignon tient.
fn is_full_nether_block(nb: &NetherBlocks, block: u32) -> bool {
    [
        nb.netherrack,
        nb.soul_soil,
        nb.basalt,
        nb.blackstone,
        nb.nether_gold_ore,
        nb.quartz_ore,
        nb.magma,
        nb.gravel,
        nb.glowstone,
        nb.soul_sand,
    ]
    .contains(&block)
}

/// Filon (`OreFeature::place`) tiré avec le MT du chunk : remplace les blocs de `replace`.
fn ore(
    area: &mut DimArea,
    r: &mut BedrockRandom,
    count: i32,
    pos: (i32, i32, i32),
    block: u32,
    replace: &[u32],
) {
    let Some(blob) = OreBlob::new(r, count, pos, (0, 127)) else {
        return;
    };
    for x in blob.x0..=blob.x1 {
        for z in blob.z0..=blob.z1 {
            for y in blob.y0..=blob.y1 {
                if blob.contains(x, y, z) && replace.contains(&area.get(x, y, z)) {
                    area.set(x, y, z, block);
                }
            }
        }
    }
}

/// Débris antiques (`NoSurfaceOreFeature`, `0x49bead0`) : `nextInt(max)` blocs, le `k`-ième au bout
/// d'une marche de `2k` pas au hasard depuis l'origine, à moins de √37 d'elle, dans la netherrack et
/// sans face à l'air.
fn debris(
    area: &mut DimArea,
    nb: &NetherBlocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    max: i32,
) {
    let count = if max - 1 > 0 { r.next_int(max) } else { 0 };
    for k in 0..count {
        let (mut px, mut py, mut pz) = (x, y, z);
        if k > 0 {
            for _ in 0..2 * k {
                let (fx, fy, fz) = FACING[r.next_int(6) as usize];
                (px, py, pz) = (px + fx, py + fy, pz + fz);
            }
        }
        let d2 = (px - x).pow(2) + (py - y).pow(2) + (pz - z).pow(2);
        if d2 >= 37 || area.get(px, py, pz) != nb.netherrack {
            continue;
        }
        let exposed = FACING
            .iter()
            .any(|&(fx, fy, fz)| area.get(px + fx, py + fy, pz + fz) == BLOCKS.air);
        if !exposed {
            area.set(px, py, pz, nb.ancient_debris);
        }
    }
}
