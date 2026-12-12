//! Chunks d'un disque autour d'un centre, du plus proche au plus lointain : PMMP `ChunkSelector::selectChunks`.

/// Chunks à moins de `radius` chunks du coin nord-ouest du chunk `(center_x, center_z)`, anneau par anneau
/// depuis le centre, dans l'ordre de PMMP (`player/ChunkSelector.php`). Chaque anneau donne ses chunks par
/// huitièmes symétriques ; le disque est centré sur le coin du chunk, d'où les `- 1` des quadrants négatifs.
pub fn select_chunks(radius: i32, center_x: i32, center_z: i32) -> Vec<(i32, i32)> {
    let mut chunks = Vec::new();
    for sub_radius in 0..radius {
        let sub_radius_squared = sub_radius * sub_radius;
        let next_sub_radius_squared = (sub_radius + 1) * (sub_radius + 1);
        let min_x = (f64::from(sub_radius) / std::f64::consts::SQRT_2) as i32;
        let mut last_z = 0;
        let mut x = sub_radius;
        while x >= min_x {
            let mut z = last_z;
            while z <= x {
                let distance_squared = x * x + z * z;
                if distance_squared < sub_radius_squared {
                    z += 1;
                    continue;
                }
                if distance_squared >= next_sub_radius_squared {
                    break;
                }
                last_z = z;
                chunks.push((center_x + x, center_z + z));
                chunks.push((center_x - x - 1, center_z + z));
                chunks.push((center_x + x, center_z - z - 1));
                chunks.push((center_x - x - 1, center_z - z - 1));
                if x != z {
                    chunks.push((center_x + z, center_z + x));
                    chunks.push((center_x - z - 1, center_z + x));
                    chunks.push((center_x + z, center_z - x - 1));
                    chunks.push((center_x - z - 1, center_z - x - 1));
                }
                z += 1;
            }
            x -= 1;
        }
    }
    chunks
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Disque attendu : les chunks dont le coin le plus proche du centre est à moins de `radius` (même
    /// définition que PMMP, sur les décalages positifs puis par symétrie).
    fn disc(radius: i32, cx: i32, cz: i32) -> HashSet<(i32, i32)> {
        let mut set = HashSet::new();
        for x in 0..radius {
            for z in 0..radius {
                if x * x + z * z < radius * radius {
                    set.insert((cx + x, cz + z));
                    set.insert((cx - x - 1, cz + z));
                    set.insert((cx + x, cz - z - 1));
                    set.insert((cx - x - 1, cz - z - 1));
                }
            }
        }
        set
    }

    #[test]
    fn covers_the_disc_once_from_the_centre_outwards() {
        let chunks = select_chunks(8, 3, -5);
        let unique: HashSet<_> = chunks.iter().copied().collect();
        assert_eq!(unique.len(), chunks.len(), "chunk donné deux fois");
        assert_eq!(unique, disc(8, 3, -5));
        // Les anneaux sortent dans l'ordre : la distance au coin du centre ne recule jamais d'un anneau entier.
        let ring = |&(x, z): &(i32, i32)| {
            let (dx, dz) = (
                if x >= 3 { x - 3 } else { 2 - x },
                if z >= -5 { z + 5 } else { -6 - z },
            );
            f64::from(dx * dx + dz * dz).sqrt() as i32
        };
        assert!(chunks.windows(2).all(|w| ring(&w[0]) <= ring(&w[1])));
        assert_eq!(&chunks[..4], &[(3, -5), (2, -5), (3, -6), (2, -6)]);
    }
}
