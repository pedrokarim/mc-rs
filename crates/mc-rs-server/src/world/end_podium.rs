//! Portail de sortie de l'End (`EndPodiumFeature`) et portails de l'End du combat, relevés sur BDS 1.26.66.1.
//!
//! Le portail de sortie est posé à l'arrivée du premier joueur, éteint (de l'air dans l'anneau), au-dessus
//! du bloc le plus haut de la colonne (0, 0) : `ExitPortalLocation` du `DragonFight` vaut (0, 60, 0) pour
//! un relief dont la pierre de l'End s'arrête à y = 59. La mort du dragon le rallume (blocs `end_portal`),
//! pose l'œuf au premier dragon tué et un portail de l'End sur le cercle de rayon 96. Formes relevées dans
//! la base du monde de BDS après chacune de ces étapes.

use super::block_registry::BLOCKS;
use super::block_state_lookup;
use super::chunk_cache::ChunkCache;

/// Distance horizontale au centre en dessous de laquelle le socle est en bedrock et l'anneau en portail.
const INNER: f64 = 2.5;
/// Distance horizontale maximale du portail de sortie.
const OUTER: f64 = 3.5;

/// Bedrock où le feu ne s'éteint pas (`infiniburn_bit`) : portail de sortie et sommet des piliers, relevés sur BDS.
pub fn infiniburn_bedrock() -> u32 {
    block_state_lookup::with_states(BLOCKS.bedrock, &[("infiniburn_bit", "1")])
        .unwrap_or(BLOCKS.bedrock)
}

/// Blocs du portail de sortie centré sur `center` (sa couche de portail), allumé ou éteint : un socle de
/// bedrock (pierre de l'End au bord), l'anneau de portail entouré de bedrock, l'air au-dessus sur 32 blocs,
/// la colonne de bedrock de 4 blocs et ses quatre torches.
pub fn exit_portal_blocks(center: [i32; 3], active: bool) -> Vec<([i32; 3], u32)> {
    let bedrock = infiniburn_bedrock();
    let end_stone = BLOCKS.get("minecraft:end_stone");
    let portal = if active {
        BLOCKS.get("minecraft:end_portal")
    } else {
        BLOCKS.air
    };
    let [cx, cy, cz] = center;
    let mut blocks = Vec::new();
    for dy in -1..=32 {
        for dx in -4..=4i32 {
            for dz in -4..=4i32 {
                let distance = ((dx * dx + dz * dz) as f64).sqrt();
                if distance > OUTER {
                    continue;
                }
                let block = match dy {
                    -1 if distance <= INNER => bedrock,
                    -1 => end_stone,
                    0 if distance > INNER => bedrock,
                    0 => portal,
                    _ => BLOCKS.air,
                };
                blocks.push(([cx + dx, cy + dy, cz + dz], block));
            }
        }
    }
    for dy in 0..4 {
        blocks.push(([cx, cy + dy, cz], bedrock));
    }
    let torch = BLOCKS.get("minecraft:torch");
    for (dx, dz, facing) in [
        (1, 0, "west"),
        (-1, 0, "east"),
        (0, 1, "north"),
        (0, -1, "south"),
    ] {
        let block = block_state_lookup::with_states(torch, &[("torch_facing_direction", facing)])
            .unwrap_or(torch);
        blocks.push(([cx + dx, cy + 2, cz + dz], block));
    }
    blocks
}

/// Position du portail de sortie : au-dessus du bloc le plus haut de la colonne (0, 0).
pub fn exit_portal_location(cache: &mut ChunkCache) -> [i32; 3] {
    let y = (0..256)
        .rev()
        .find(|&y| cache.get_block(0, y, 0) != BLOCKS.air)
        .map_or(64, |y| y + 1);
    [0, y, 0]
}

/// Position de l'œuf de dragon : sur la colonne du portail de sortie.
pub fn dragon_egg_position(center: [i32; 3]) -> [i32; 3] {
    [center[0], center[1] + 4, center[2]]
}

/// Position du portail de l'End numéro `index` (0 à 19) ouvert par la mort d'un dragon : sur un cercle
/// de rayon 96 à y = 75, coordonnées tronquées vers zéro. Le numéro 6 donne (-29, 75, 91), comme BDS.
pub fn gateway_position(index: i32) -> [i32; 3] {
    let angle = 2.0 * (-std::f64::consts::PI + std::f64::consts::FRAC_PI_2 / 10.0 * index as f64);
    [(96.0 * angle.cos()) as i32, 75, (96.0 * angle.sin()) as i32]
}

/// Pose des blocs dans le monde ; renvoie les positions changées.
pub fn place(cache: &mut ChunkCache, blocks: &[([i32; 3], u32)]) -> Vec<([i32; 3], u32)> {
    let mut changed = Vec::new();
    for &(p, block) in blocks {
        if cache.get_block(p[0], p[1], p[2]) != block {
            cache.set_block(p[0], p[1], p[2], block);
            changed.push((p, block));
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(blocks: &[([i32; 3], u32)], y: i32, block: u32) -> usize {
        // Dernière écriture gagnante, comme dans le monde.
        let mut map = std::collections::HashMap::new();
        for &(p, b) in blocks {
            map.insert(p, b);
        }
        map.iter()
            .filter(|(p, b)| p[1] == y && **b == block)
            .count()
    }

    #[test]
    fn exit_portal_matches_bds() {
        // Relevé de BDS : socle de 21 blocs de bedrock à y = 59, anneau de 16 blocs de bedrock et colonne
        // à y = 60, 20 blocs de portail, colonne jusqu'à y = 63.
        let blocks = exit_portal_blocks([0, 60, 0], true);
        let bedrock = infiniburn_bedrock();
        assert_eq!(count(&blocks, 59, bedrock), 21);
        assert_eq!(count(&blocks, 60, bedrock), 17);
        assert_eq!(count(&blocks, 60, BLOCKS.get("minecraft:end_portal")), 20);
        assert_eq!(count(&blocks, 63, bedrock), 1);
        let inactive = exit_portal_blocks([0, 60, 0], false);
        assert_eq!(count(&inactive, 60, BLOCKS.get("minecraft:end_portal")), 0);
    }

    #[test]
    fn gateway_positions_match_bds() {
        assert_eq!(gateway_position(6), [-29, 75, 91]);
        assert_eq!(gateway_position(0), [96, 75, 0]);
    }
}
