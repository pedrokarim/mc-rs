//! Image d'une carte : couleur de chaque colonne de terrain, portée d'Allay
//! (`ItemFilledMapBaseComponentImpl::getMapColor`, `getMapColoredBlock`, `computeMapColor`).
//!
//! Une colonne prend la couleur de son plus haut bloc visible (l'eau et les blocs transparents sans teinte sont
//! traversés), teintée par le biome pour l'herbe et le feuillage, mêlée à la couleur de l'eau du biome si de
//! l'eau la recouvre, puis éclaircie ou assombrie selon la hauteur de la colonne au nord. Une colonne dont le
//! chunk n'est pas en mémoire reste transparente : le rendu ne charge ni ne génère aucun chunk.

use super::colors::{Tint, TABLE};
use super::SIZE;
use crate::world::chunk_cache::ChunkCache;
use crate::world::light::{highest_block_in, Bounds};

/// Allay `SEA_LEVEL` : hauteur de référence de la profondeur de l'eau.
const SEA_LEVEL: i32 = 62;
/// Facteur du relief (Allay `darker` / `brighter` avec 0,85).
const RELIEF: f64 = 0.85;

/// Plus haut bloc visible d'une colonne : position Y, état et couleur ; `None` si le chunk n'est pas en mémoire
/// ou si la colonne est vide.
fn colored_block(cache: &ChunkCache, x: i32, z: i32) -> Option<(i32, u32)> {
    let sections = cache.chunk_sections((x.div_euclid(16), z.div_euclid(16)))?;
    let bounds = Bounds::for_dimension(cache.dimension());
    let mut y = highest_block_in(sections, bounds, x, z)?;
    while y >= bounds.min_y {
        let block = cache.peek_block(x, y, z)?;
        let (color, tint) = TABLE.state(block);
        if tint == Tint::Water || (color >> 24 == 0 && tint == Tint::None) {
            y -= 1;
            continue;
        }
        return Some((y, block));
    }
    None
}

fn channels(argb: u32) -> [i32; 4] {
    [
        ((argb >> 24) & 0xFF) as i32,
        ((argb >> 16) & 0xFF) as i32,
        ((argb >> 8) & 0xFF) as i32,
        (argb & 0xFF) as i32,
    ]
}

fn argb([a, r, g, b]: [i32; 4]) -> u32 {
    (a.clamp(0, 255) as u32) << 24
        | (r.clamp(0, 255) as u32) << 16
        | (g.clamp(0, 255) as u32) << 8
        | b.clamp(0, 255) as u32
}

/// Allay `darker` : chaque canal multiplié par le facteur, tronqué.
fn darker(color: u32) -> u32 {
    let [a, r, g, b] = channels(color);
    let scale = |c: i32| (f64::from(c) * RELIEF) as i32;
    argb([a, scale(r), scale(g), scale(b)])
}

/// Allay `brighter` : chaque canal divisé par le facteur, plafonné à 255 ; le noir et les canaux très sombres
/// partent d'un plancher pour pouvoir s'éclaircir.
fn brighter(color: u32) -> u32 {
    let [a, mut r, mut g, mut b] = channels(color);
    let floor = (1.0 / (1.0 - RELIEF)) as i32;
    if r == 0 && g == 0 && b == 0 {
        return argb([a, floor, floor, floor]);
    }
    for c in [&mut r, &mut g, &mut b] {
        if *c > 0 && *c < floor {
            *c = floor;
        }
    }
    let scale = |c: i32| ((f64::from(c) / RELIEF) as i32).min(255);
    argb([a, scale(r), scale(g), scale(b)])
}

/// Allay `computeMapColor` et `getPlantColor` : couleur du bloc selon sa teinte.
fn block_color(cache: &ChunkCache, block: u32, pos: [i32; 3]) -> u32 {
    let (color, tint) = TABLE.state(block);
    let biome = || TABLE.biome(cache.biome_identifier_at(pos[0], pos[1], pos[2]));
    match tint {
        Tint::None | Tint::Stem | Tint::Water => color,
        Tint::RedStoneWire => 0xFFFF_0000,
        Tint::BirchFoliage => TABLE.birch_foliage,
        Tint::EvergreenFoliage => TABLE.evergreen_foliage,
        Tint::Grass => biome().grass,
        Tint::DryFoliage => biome().dry_foliage,
        Tint::DefaultFoliage => biome().foliage,
    }
}

fn is_water(block: Option<u32>) -> bool {
    block.is_some_and(|b| TABLE.state(b).1 == Tint::Water)
}

/// Allay `getMapColor` : couleur d'une colonne ; `north` est la colonne qui sert au relief.
fn column_color(cache: &ChunkCache, x: i32, z: i32, north: i32) -> u32 {
    let Some((y, block)) = colored_block(cache, x, z) else {
        return 0;
    };
    let mut color = block_color(cache, block, [x, y, z]);
    if is_water(cache.peek_block(x, y + 1, z)) || is_water(cache.peek_liquid(x, y + 1, z)) {
        let water = TABLE.biome(cache.biome_identifier_at(x, y, z)).water;
        let [_, wr, wg, wb] = channels(water);
        let [_, mut r, mut g, _] = channels(color);
        let ratio = if y < SEA_LEVEL {
            let depth = SEA_LEVEL - y;
            if depth > 15 {
                return water;
            }
            (depth as f32 / 15.0).max(0.5)
        } else {
            0.5
        };
        r += ((wr - r) as f32 * ratio) as i32;
        g += ((wg - g) as f32 * ratio) as i32;
        color = argb([255, r, g, wb]);
    }
    let Some((north_y, _)) = colored_block(cache, x, north) else {
        return color;
    };
    match y.cmp(&north_y) {
        std::cmp::Ordering::Less => darker(color),
        std::cmp::Ordering::Greater => brighter(color),
        std::cmp::Ordering::Equal => color,
    }
}

/// Image de la carte dont le coin nord-ouest est `start` (x, z), à l'échelle `scale` (un pixel couvre
/// `2^scale` blocs de côté ; la colonne échantillonnée est le coin nord-ouest de ce carré). Pixels ARGB, ligne
/// par ligne du nord au sud.
// shortcut: le relief d'une carte agrandie compare la colonne `2^scale` blocs au nord, sans moyenne du carré, et
// l'eau suit la règle d'Allay alors que les couleurs relevées chez BDS (suite `objets`) n'en sortent pas ; à relever
// sur un terrain posé par commandes, le même chez BDS et mc-rs, avant de comparer les pixels dans la suite `cartes`.
pub fn render(cache: &ChunkCache, start: [i32; 2], scale: u8) -> Vec<u32> {
    let step = 1i32 << scale;
    let mut pixels = vec![0u32; SIZE * SIZE];
    for (pz, row) in pixels.as_chunks_mut::<SIZE>().0.iter_mut().enumerate() {
        let z = start[1] + pz as i32 * step;
        for (px, pixel) in row.iter_mut().enumerate() {
            let x = start[0] + px as i32 * step;
            *pixel = column_color(cache, x, z, z - step);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_follows_allay() {
        // Allay `darker(0x707070, 0.85)` : 112 × 0,85 = 95 ; `brighter` : 112 / 0,85 = 131.
        assert_eq!(darker(0xFF70_7070), 0xFF5F_5F5F);
        assert_eq!(brighter(0xFF70_7070), 0xFF83_8383);
        assert_eq!(brighter(0xFF00_0000), 0xFF06_0606);
        assert_eq!(brighter(0xFF03_0000), 0xFF07_0000);
    }
}
