//! Construction / détection des portails du Nether dans le monde.
//!
//! Réf : Allay `NetherPortalHelper.java` + vanilla. Un portail vit dans un plan
//! vertical (axe X-Y ou Z-Y), entouré d'un cadre d'obsidienne (les 4 coins sont
//! optionnels), intérieur 2..21 large × 3..21 haut rempli de blocs `portal`.
//!
//! - [`try_ignite`] : à partir du bloc d'air où le feu est posé (flint&steel sur
//!   obsidienne), détecte un cadre valide et remplit l'intérieur de portail.
//! - [`create_portal`] : pose un portail 4×5 (intérieur 2×3) à l'emplacement libre le plus proche de la
//!   destination, comme dragonfly.
//! - [`is_portal_block`] : utilitaire runtime.

use super::block_registry::BLOCKS;
use super::chunk_cache::ChunkCache;

const MIN_WIDTH: i32 = 2;
const MAX_WIDTH: i32 = 21;
const MIN_HEIGHT: i32 = 3;
const MAX_HEIGHT: i32 = 21;

#[derive(Clone, Copy)]
enum Axis {
    X,
    Z,
}

fn obsidian() -> u32 {
    BLOCKS.get("minecraft:obsidian")
}
fn portal() -> u32 {
    BLOCKS.get("minecraft:portal")
}

/// Bloc de portail orienté comme son cadre : `portal_axis` vaut « x » pour un cadre dans le plan X-Y et « z »
/// dans le plan Z-Y (BDS 1.26.66.1, harnais `survie-nether/allumage` de dev-docs/38-PARITE-BDS.md). L'état par
/// défaut (« unknown ») est un portail que le client dessine mal.
fn oriented_portal(axis: Axis) -> u32 {
    let value = match axis {
        Axis::X => "x",
        Axis::Z => "z",
    };
    crate::block::state::with_str(portal(), "portal_axis", value).unwrap_or_else(portal)
}

pub fn is_portal_block(cache: &mut ChunkCache, x: i32, y: i32, z: i32) -> bool {
    crate::player::blocks::state_name(cache.get_block(x, y, z)) == Some("minecraft:portal")
}

/// Tente d'allumer un portail depuis le bloc d'air `seed` (où le feu apparaît).
/// Remplit l'intérieur de blocs portail et renvoie ces cellules, ou `None` si
/// aucun cadre d'obsidienne valide n'entoure le seed.
pub fn try_ignite(cache: &mut ChunkCache, sx: i32, sy: i32, sz: i32) -> Option<Vec<[i32; 3]>> {
    for axis in [Axis::X, Axis::Z] {
        if let Some(cells) = detect_axis(cache, sx, sy, sz, axis) {
            let pid = oriented_portal(axis);
            for c in &cells {
                cache.set_block(c[0], c[1], c[2], pid);
            }
            return Some(cells);
        }
    }
    None
}

fn step(axis: Axis) -> (i32, i32) {
    match axis {
        Axis::X => (1, 0),
        Axis::Z => (0, 1),
    }
}

/// Détecte un cadre dans le plan donné par `axis` autour du bloc d'air seed.
fn detect_axis(
    cache: &mut ChunkCache,
    sx: i32,
    sy: i32,
    sz: i32,
    axis: Axis,
) -> Option<Vec<[i32; 3]>> {
    let obs = obsidian();
    let air = BLOCKS.air;
    let (ax, az) = step(axis);

    // 1. Descendre jusqu'à la rangée du bas (air avec obsidienne juste dessous).
    let mut by = sy;
    while cache.get_block(sx, by - 1, sz) == air {
        by -= 1;
        if sy - by > MAX_HEIGHT {
            return None;
        }
    }
    if cache.get_block(sx, by - 1, sz) != obs {
        return None;
    }

    // 2. Étendue gauche/droite sur la rangée du bas (jusqu'à l'obsidienne).
    let mut left = 0;
    while cache.get_block(sx - ax * (left + 1), by, sz - az * (left + 1)) == air {
        left += 1;
        if left > MAX_WIDTH {
            return None;
        }
    }
    if cache.get_block(sx - ax * (left + 1), by, sz - az * (left + 1)) != obs {
        return None;
    }
    let mut right = 0;
    while cache.get_block(sx + ax * (right + 1), by, sz + az * (right + 1)) == air {
        right += 1;
        if right > MAX_WIDTH {
            return None;
        }
    }
    if cache.get_block(sx + ax * (right + 1), by, sz + az * (right + 1)) != obs {
        return None;
    }
    let width = left + right + 1;
    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
        return None;
    }
    let ox = sx - ax * left; // colonne intérieure la plus à gauche
    let oz = sz - az * left;

    // 3. Hauteur : monter tant que toutes les colonnes intérieures sont air.
    let mut height = 0;
    'h: loop {
        if height > MAX_HEIGHT {
            return None;
        }
        let y = by + height;
        for w in 0..width {
            if cache.get_block(ox + ax * w, y, oz + az * w) != air {
                break 'h;
            }
        }
        height += 1;
    }
    if !(MIN_HEIGHT..=MAX_HEIGHT).contains(&height) {
        return None;
    }

    // 4. Cadre complet (coins exclus) : sol + plafond sous/au-dessus de chaque
    //    colonne intérieure, murs gauche/droite à chaque rangée intérieure.
    for w in 0..width {
        let fx = ox + ax * w;
        let fz = oz + az * w;
        if cache.get_block(fx, by - 1, fz) != obs {
            return None;
        }
        if cache.get_block(fx, by + height, fz) != obs {
            return None;
        }
    }
    for h in 0..height {
        let y = by + h;
        if cache.get_block(ox - ax, y, oz - az) != obs {
            return None;
        }
        if cache.get_block(ox + ax * width, y, oz + az * width) != obs {
            return None;
        }
    }

    // 5. Cellules intérieures à remplir.
    let mut cells = Vec::with_capacity((width * height) as usize);
    for w in 0..width {
        for h in 0..height {
            cells.push([ox + ax * w, by + h, oz + az * w]);
        }
    }
    Some(cells)
}

/// Rayon de la recherche d'un emplacement autour du point visé (dragonfly `CreateNetherPortal`).
const CREATE_RADIUS: i32 = 16;

/// Demande aux workers les chunks que la recherche et la pose peuvent toucher. Au-delà du carré de
/// recherche, la place large déborde de deux blocs au plus sur chaque axe, comme le cadre.
/// L'appelant garde le verrou du cache entre le dernier appel et la construction.
pub fn request_portal_site(cache: &mut ChunkCache, [x, z]: [i32; 2]) -> bool {
    let radius = CREATE_RADIUS + 2;
    let mut ready = true;
    for cx in (x - radius).div_euclid(16)..=(x + radius).div_euclid(16) {
        for cz in (z - radius).div_euclid(16)..=(z + radius).div_euclid(16) {
            ready &= cache.request_chunk(cx, cz, 0);
        }
    }
    ready
}

/// Bloc d'air exigé au-dessus d'un sol plein, pour la place d'un portail.
fn clear_at(cache: &mut ChunkCache, pos: [i32; 3], height: i32) -> bool {
    let id = cache.get_block(pos[0], pos[1], pos[2]);
    if height < 0 {
        crate::block::physics::is_full_cube(id)
    } else {
        id == BLOCKS.air
    }
}

/// Place large (quatre directions) : 3 rangs de 4 colonnes, sol plein sous chacune, 4 blocs d'air au-dessus.
fn roomy(cache: &mut ChunkCache, pos: [i32; 3], direction: u32) -> bool {
    let (mut c1, mut c2) = ((direction % 2) as i32, 1 - (direction % 2) as i32);
    if direction % 4 >= 2 {
        c1 = -c1;
        c2 = -c2;
    }
    for across in 0..3 {
        for along in -1..3 {
            for height in -1..4 {
                let at = [
                    pos[0] + along * c1 + across * c2,
                    pos[1] + height,
                    pos[2] + along * c2 - across * c1,
                ];
                if !clear_at(cache, at, height) {
                    return false;
                }
            }
        }
    }
    true
}

/// Place étroite (deux directions), quand aucune place large n'existe : 3 colonnes dans l'axe.
fn narrow(cache: &mut ChunkCache, pos: [i32; 3], direction: u32) -> bool {
    let (c1, c2) = ((direction % 2) as i32, 1 - (direction % 2) as i32);
    for along in 0..3 {
        for height in -1..4 {
            let at = [pos[0] + along * c1, pos[1] + height, pos[2] + along * c2];
            if !clear_at(cache, at, height) {
                return false;
            }
        }
    }
    true
}

/// Emplacement le plus proche de `target` dans un carré de 33 blocs : dans chaque colonne, de haut en bas, chaque
/// bloc d'air posé sur un bloc qui n'est pas de l'air, essayé dans `directions` directions à partir de `start`.
/// La première direction refusée arrête l'essai de la colonne, et la distance compte la hauteur.
fn search_site(
    cache: &mut ChunkCache,
    target: [i32; 3],
    (min_y, top): (i32, i32),
    start: u32,
    directions: u32,
    fits: fn(&mut ChunkCache, [i32; 3], u32) -> bool,
) -> Option<([i32; 3], u32)> {
    let mut best: Option<(f64, [i32; 3], u32)> = None;
    for x in target[0] - CREATE_RADIUS..=target[0] + CREATE_RADIUS {
        let dx = f64::from(x - target[0]) + 0.5;
        for z in target[2] - CREATE_RADIUS..=target[2] + CREATE_RADIUS {
            let dz = f64::from(z - target[2]) + 0.5;
            let mut y = top - 1;
            while y >= min_y {
                if cache.get_block(x, y, z) != BLOCKS.air {
                    y -= 1;
                    continue;
                }
                while y > min_y && cache.get_block(x, y - 1, z) == BLOCKS.air {
                    y -= 1;
                }
                for direction in start..start + directions {
                    if !fits(cache, [x, y, z], direction) {
                        break;
                    }
                    let dy = f64::from(y - target[1]) + 0.5;
                    let distance = dx * dx + dy * dy + dz * dz;
                    if best.is_none_or(|(d, _, _)| distance < d) {
                        best = Some((distance, [x, y, z], direction % directions));
                    }
                }
                y -= 1;
            }
        }
    }
    best.map(|(_, pos, direction)| (pos, direction))
}

/// Pose un portail neuf près de `target` (bloc des pieds dans la dimension d'arrivée) et renvoie le bloc des
/// pieds de son premier bloc de portail. Algorithme de dragonfly `CreateNetherPortal`, repris de Java 1.12
/// (`Teleporter::makePortal`) : place large la plus proche, sinon place étroite, sinon plateforme d'obsidienne
/// en l'air (y entre 70 et le haut de la dimension moins 10). Cadre de 4 × 5, intérieur de 2 × 3, orienté par la
/// direction retenue. `start` (0 à 3) est la direction essayée en premier, tirée au hasard par l'appelant.
// shortcut: algorithme de dragonfly, cohérent avec les portails de BDS posés à 14 et 16 blocs de la cible, mais
// pas relevé sur BDS (direction de départ tirée par BDS, sol « plein » pris comme cube complet) ; à mesurer en
// comparant la place choisie par BDS et par mc-rs sur un même terrain
pub fn create_portal(cache: &mut ChunkCache, dim: i32, target: [i32; 3], start: u32) -> [i32; 3] {
    let (min_y, max_y) = crate::dimensions::DimensionId::from_id(dim)
        .map(|d| (d.min_y(), d.max_y()))
        .unwrap_or((-64, 320));
    // `max_y` est exclu chez mc-rs, inclus chez dragonfly (`Range::Max`).
    let top = max_y - 1;
    let target = [target[0], target[1].clamp(min_y, top), target[2]];
    let found = search_site(cache, target, (min_y, top), start, 4, roomy)
        .or_else(|| search_site(cache, target, (min_y, top), start, 2, narrow));

    let (mut base, direction) = found.unwrap_or((target, 0));
    let (mut c1, mut c2) = ((direction % 2) as i32, 1 - (direction % 2) as i32);
    if direction % 4 >= 2 {
        c1 = -c1;
        c2 = -c2;
    }
    let axis = if c1 == 0 { Axis::Z } else { Axis::X };
    let obs = obsidian();

    if found.is_none() {
        base[1] = base[1].max(70).min(top - 10);
        for side in -1..=1 {
            for along in 0..2 {
                for height in -1..3 {
                    let at = [
                        base[0] + along * c1 + side * c2,
                        base[1] + height,
                        base[2] + along * c2 - side * c1,
                    ];
                    let id = if height < 0 { obs } else { BLOCKS.air };
                    cache.set_block(at[0], at[1], at[2], id);
                }
            }
        }
    }

    let portal = oriented_portal(axis);
    for along in -1..3 {
        for height in -1..4 {
            let at = [base[0] + along * c1, base[1] + height, base[2] + along * c2];
            let frame = along == -1 || along == 2 || height == -1 || height == 3;
            cache.set_block(at[0], at[1], at[2], if frame { obs } else { portal });
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk_cache::ChunkCache;

    /// Construit un cadre d'obsidienne 4×5 (intérieur 2×3) dans un cache génératif
    /// flat, puis vérifie que `try_ignite` détecte le cadre et remplit 6 cellules.
    #[test]
    fn ignite_detects_valid_frame() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let obs = obsidian();
        // Cadre plan X-Y au niveau y=70, intérieur x∈{0,1}, y∈{70,71,72}.
        let (fx, fz) = (0, 0);
        let floor = 70;
        for w in -1..=2 {
            cache.set_block(fx + w, floor - 1, fz, obs); // sol
            cache.set_block(fx + w, floor + 3, fz, obs); // plafond
        }
        for h in 0..3 {
            cache.set_block(fx - 1, floor + h, fz, obs); // mur gauche
            cache.set_block(fx + 2, floor + h, fz, obs); // mur droit
        }
        // Seed : un bloc d'air intérieur.
        let cells = try_ignite(&mut cache, fx, floor, fz).expect("frame should ignite");
        assert_eq!(cells.len(), 6, "2×3 interior = 6 portal cells");
        assert!(is_portal_block(&mut cache, fx, floor, fz));
        let id = cache.get_block(fx, floor, fz);
        assert_eq!(crate::block::state::get_str(id, "portal_axis"), Some("x"));
    }

    #[test]
    fn ignite_rejects_incomplete_frame() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let obs = obsidian();
        // Cadre sans murs → invalide.
        for w in -1..=2 {
            cache.set_block(w, 69, 0, obs);
        }
        assert!(try_ignite(&mut cache, 0, 70, 0).is_none());
    }

    /// Sol plat : la colonne la plus proche est essayée la première à distance égale, soit celle de -0,5 bloc.
    fn flat_ground(cache: &mut ChunkCache, x: i32, z: i32) -> i32 {
        let mut y = 100;
        while cache.get_block(x, y - 1, z) == BLOCKS.air {
            y -= 1;
        }
        y
    }

    #[test]
    fn create_portal_picks_the_nearest_site() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let ground = flat_ground(&mut cache, 10, 10);
        // Direction 0 : cadre le long de +Z, portail « z ».
        let base = create_portal(&mut cache, 0, [10, ground, 10], 0);
        assert_eq!(base, [9, ground, 9]);
        assert!(is_portal_block(&mut cache, 9, ground, 10));
        assert!(is_portal_block(&mut cache, 9, ground + 2, 9));
        assert_eq!(cache.get_block(9, ground, 8), obsidian());
        assert_eq!(cache.get_block(9, ground, 11), obsidian());
        assert_eq!(cache.get_block(9, ground + 3, 9), obsidian());
        let id = cache.get_block(9, ground, 9);
        assert_eq!(crate::block::state::get_str(id, "portal_axis"), Some("z"));
    }

    #[test]
    fn create_portal_follows_the_start_direction() {
        let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let ground = flat_ground(&mut cache, 40, 40);
        // Direction 1 : cadre le long de +X, portail « x ».
        let base = create_portal(&mut cache, 0, [40, ground + 5, 40], 1);
        assert_eq!(base, [39, ground, 39]);
        assert!(is_portal_block(&mut cache, 40, ground, 39));
        assert_eq!(cache.get_block(38, ground, 39), obsidian());
        let id = cache.get_block(39, ground, 39);
        assert_eq!(crate::block::state::get_str(id, "portal_axis"), Some("x"));
    }

    #[test]
    fn portal_site_workers_preserve_position_and_frame_across_chunks() {
        use crate::world::chunk_workers::ChunkWorkers;
        use std::sync::{mpsc, Arc, Mutex};
        use std::time::{Duration, Instant};

        let mut reference = ChunkCache::with_shared_storage(None, 1, "flat", 0);
        let ground = flat_ground(&mut reference, 15, -1);
        let target = [15, ground, -1];
        let expected = create_portal(&mut reference, 0, target, 1);
        assert_eq!(expected, [14, ground, -2]);

        let cache = Arc::new(Mutex::new(ChunkCache::with_shared_storage(
            None, 1, "flat", 0,
        )));
        let workers = ChunkWorkers::start(1);
        let (release, gate) = mpsc::channel::<()>();
        assert!(workers.submit(Box::new(move || {
            let _ = gate.recv();
        })));
        ChunkCache::attach_workers(&cache, workers);
        {
            let mut cache = cache.lock().unwrap();
            assert!(!request_portal_site(&mut cache, [15, -1]));
            assert_eq!(cache.pending_requests(), 16);
            assert!(!cache.is_loaded(15, -1));
        }
        release.send(()).unwrap();
        // Le worker est en basse priorité face aux tests de génération du workspace.
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut cache = loop {
            let mut cache = cache.lock().unwrap();
            if request_portal_site(&mut cache, [15, -1]) {
                break cache;
            }
            drop(cache);
            assert!(
                Instant::now() < deadline,
                "les chunks attendus sont absents"
            );
            std::thread::sleep(Duration::from_millis(2));
        };
        let actual = create_portal(&mut cache, 0, target, 1);
        assert_eq!(actual, expected);
        // Le bord du cadre est dans le chunk voisin, en x = 16. Comparer aussi l'air qui entoure le cadre.
        for x in 12..=17 {
            for z in -3..=-1 {
                for y in ground - 2..=ground + 4 {
                    assert_eq!(
                        cache.peek_block(x, y, z),
                        Some(reference.get_block(x, y, z)),
                        "bloc ({x}, {y}, {z})"
                    );
                }
            }
        }
        assert_eq!(cache.get_block(16, ground, -2), obsidian());
    }
}
