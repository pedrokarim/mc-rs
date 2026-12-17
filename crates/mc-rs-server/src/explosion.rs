//! Explosion — port de `.reference/PocketMine-MP/src/world/Explosion.php`.
//!
//! Calcule les blocs détruits + damage radial. Utilisé par PrimedTNT,
//! creeper, bed (nether), respawn anchor (overworld), ghast fireball, wither.

/// Source d'explosion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplosionSource {
    Tnt,
    Creeper,
    Bed,
    RespawnAnchor,
    Ghast,
    Wither,
    EndCrystal,
    Custom,
}

impl ExplosionSource {
    /// Rayon d'explosion PMMP `PrimedTNT::RADIUS` / Bedrock values.
    pub fn default_radius(&self) -> f32 {
        match self {
            Self::Tnt => 4.0,
            Self::Creeper => 3.0,
            Self::Bed => 5.0,
            Self::RespawnAnchor => 5.0,
            Self::Ghast => 1.0,
            Self::Wither => 7.0,
            Self::EndCrystal => 6.0,
            Self::Custom => 4.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Explosion {
    pub source: ExplosionSource,
    pub center: [f32; 3],
    pub radius: f32,
    pub break_blocks: bool,
    pub fire_chance: f32,
}

#[derive(Debug, Clone, Default)]
pub struct ExplosionResult {
    /// Positions des blocs détruits (à remplacer par air).
    pub blocks_destroyed: Vec<[i32; 3]>,
    /// Entités impactées avec leur damage.
    pub entity_damages: Vec<(u64, f32)>,
    /// Positions où du feu doit être placé.
    pub fire_positions: Vec<[i32; 3]>,
}

impl Explosion {
    pub fn new(source: ExplosionSource, center: [f32; 3]) -> Self {
        Self {
            source,
            center,
            radius: source.default_radius(),
            break_blocks: true,
            fire_chance: match source {
                // `causes_fire` de `fireball.json` ; faux pour les crânes du wither (`wither_skull*.json`).
                ExplosionSource::Ghast => 1.0 / 3.0,
                _ => 0.0,
            },
        }
    }

    /// Explosion damage to an entity whose feet are at `feet`, BDS formula (Java's `Explosion::explode`, without
    /// rounding): `(i² + i) / 2 × 7 × 2r + 1`, `i` being the impact at the feet's distance over twice the radius.
    /// Measured in `dragon/cristal-frappe` on BDS 1.26.70.3: crystal 3 blocks away, 56.125 points.
    // shortcut: exposure taken as 1 and formula wired to the end crystal only; TNT and creeper keep PMMP's until a BDS
    // capture gives their damage.
    pub fn bds_entity_damage(&self, feet: [f32; 3]) -> Option<f32> {
        let size = self.radius * 2.0;
        let distance = ((feet[0] - self.center[0]).powi(2)
            + (feet[1] - self.center[1]).powi(2)
            + (feet[2] - self.center[2]).powi(2))
        .sqrt();
        let impact = 1.0 - distance / size;
        (impact > 0.0).then(|| (impact * impact + impact) / 2.0 * 7.0 * size + 1.0)
    }

    /// Test si une entité à `position` est dans la zone d'explosion.
    /// Retourne `Some(damage)` avec le damage calculé selon la distance.
    pub fn entity_damage(&self, position: [f32; 3]) -> Option<f32> {
        let dx = position[0] - self.center[0];
        let dy = position[1] - self.center[1];
        let dz = position[2] - self.center[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > self.radius * 2.0 {
            return None;
        }
        // PMMP formule simplifiée (entity_attack damage).
        let impact = (1.0 - dist / (self.radius * 2.0)).max(0.0);
        let base_damage = (impact * impact * 7.0 + impact) * self.radius * 2.0;
        if base_damage > 0.0 {
            Some(base_damage)
        } else {
            None
        }
    }

    /// Blocs touchés : PMMP `Explosion::explodeA`. 16 × 16 × 16 rayons partent du centre (ceux des faces du
    /// cube), chacun avec une force de `radius` × 0,7 à 1,3 qui avance par pas de 0,3 bloc, perd 0,225 par pas et
    /// `(résistance / 5 + 0,3) × 0,3` dans chaque bloc traversé ; un bloc est touché tant que la force reste
    /// positive. `blast_resistance(x, y, z)` donne la résistance du bloc à l'échelle de PMMP, `None` hors des
    /// chunks chargés. L'air fait partie du résultat, comme chez PMMP : l'appelant écarte ce qu'il ne casse pas.
    // shortcut: `Block::getAffectedBlocks` (deuxième moitié d'un lit ou d'une porte) n'est pas suivi, la moitié
    // restante tombe par la mise à jour de ses voisins ; à reprendre si un harnais montre un écart
    pub fn compute_result<F>(&self, mut blast_resistance: F) -> ExplosionResult
    where
        F: FnMut(i32, i32, i32) -> Option<f32>,
    {
        use rand::Rng;
        let mut result = ExplosionResult::default();
        if !self.break_blocks || self.radius < 0.1 {
            return result;
        }
        let mut rng = rand::thread_rng();
        let mut affected = std::collections::HashSet::new();
        let last = (RAYS - 1) as f32;
        for i in 0..RAYS {
            for j in 0..RAYS {
                for k in 0..RAYS {
                    let on_face = i == 0
                        || i == RAYS - 1
                        || j == 0
                        || j == RAYS - 1
                        || k == 0
                        || k == RAYS - 1;
                    if !on_face {
                        continue;
                    }
                    let shift = [
                        i as f32 / last * 2.0 - 1.0,
                        j as f32 / last * 2.0 - 1.0,
                        k as f32 / last * 2.0 - 1.0,
                    ];
                    let len =
                        (shift[0] * shift[0] + shift[1] * shift[1] + shift[2] * shift[2]).sqrt();
                    let shift = shift.map(|v| v / len * STEP_LEN);
                    let mut pointer = self.center;
                    let mut force = self.radius * (rng.gen_range(700..=1300) as f32 / 1000.0);
                    while force > 0.0 {
                        let block = pointer.map(|v| v.floor() as i32);
                        pointer = [
                            pointer[0] + shift[0],
                            pointer[1] + shift[1],
                            pointer[2] + shift[2],
                        ];
                        if let Some(resistance) = blast_resistance(block[0], block[1], block[2]) {
                            if resistance >= 0.0 {
                                force -= (resistance / 5.0 + 0.3) * STEP_LEN;
                                if force > 0.0 && affected.insert(block) {
                                    result.blocks_destroyed.push(block);
                                    if self.fire_chance > 0.0
                                        && rng.gen::<f32>() <= self.fire_chance
                                    {
                                        result.fire_positions.push(block);
                                    }
                                }
                            }
                        }
                        force -= STEP_LEN * 0.75;
                    }
                }
            }
        }
        result
    }
}

/// Résistance d'un état de bloc à l'échelle de PMMP (`RuntimeBlockStateRegistry::$blastResistance`), 0 pour un
/// bloc inconnu des données de cassage.
pub fn blast_resistance(id: u32) -> f32 {
    crate::block_break::profile(id).map_or(0.0, |p| p.blast_resistance)
}

/// Le bloc touché part (PMMP `Explosion::explodeB` le remplace par de l'air) : ni air, ni liquide, ni bloc
/// incassable.
pub fn breaks(id: u32) -> bool {
    id != crate::world::block_registry::BLOCKS.air
        && !matches!(
            crate::block::state::short_name(id),
            "water" | "flowing_water" | "lava" | "flowing_lava"
        )
        && crate::block_break::profile(id).is_some_and(|p| p.is_breakable())
}

/// Casse `blocks` (déjà triés par [`breaks`]) : contenu des conteneurs vidé, objets du bloc ajoutés à `drops` avec
/// la probabilité `drop_chance` (outil d'une explosion), regroupés par [`merge_drop`] si `merge`, puis bloc mis à
/// l'air. Sert aux explosions et aux blocs que le wither casse après un coup.
pub fn destroy_blocks(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    blocks: &[[i32; 3]],
    drop_chance: f32,
    merge: bool,
    drops: &mut Vec<([f32; 3], mc_rs_proto::packets::player::ItemStack)>,
) {
    let do_tile_drops = cache.block_updates.rules.do_tile_drops;
    let mut rng = rand::thread_rng();
    for b in blocks {
        let id = cache.get_block(b[0], b[1], b[2]);
        if do_tile_drops && rand::Rng::gen::<f32>(&mut rng) < drop_chance {
            let tool = crate::block::entities::explosion_tool(id);
            let stacks =
                crate::block::tiles::drop_stacks(cache.block_entity(*b), id, &tool, &mut rng);
            for item in stacks {
                let position = crate::block::world::center(*b);
                if merge {
                    merge_drop(drops, position, item);
                } else {
                    drops.push((position, item));
                }
            }
        }
        // PMMP `Explosion::explodeB` : `Tile::onBlockDestroyed` (contenu des conteneurs) avant que le bloc parte.
        let mut w = crate::block::world::BlockWorld::new(cache);
        crate::block::behavior::on_tile_destroyed(&mut w, *b, id);
        cache.set_block(b[0], b[1], b[2], crate::world::block_registry::BLOCKS.air);
    }
}

/// Plus grande pile d'objets lâchés par une explosion.
const DROP_STACK_LIMIT: u16 = 16;

/// Objets lâchés par une explosion, regroupés comme chez BDS 1.26.70.3 : un objet rejoint les piles déjà formées
/// du même objet jusqu'à 16 (ou sa pile maximale si elle est plus petite), le reste forme une nouvelle pile à la
/// position de son bloc (121 terres en 8 piles, 25 en 16 + 9 ; harnais `survie-regles/tnt-sans-decroissance` et
/// `creeper-decroissance`). Même règle que Java `Explosion::addOrAppendStack`.
pub fn merge_drop(
    drops: &mut Vec<([f32; 3], mc_rs_proto::packets::player::ItemStack)>,
    position: [f32; 3],
    mut item: mc_rs_proto::packets::player::ItemStack,
) {
    let limit = crate::player::items::max_stack(&item).min(DROP_STACK_LIMIT);
    for (_, stack) in drops.iter_mut() {
        if item.count == 0 {
            return;
        }
        if !crate::player::items::stacks_with(stack, &item) || stack.count >= limit {
            continue;
        }
        let moved = (limit - stack.count).min(item.count);
        stack.count += moved;
        item.count -= moved;
    }
    if item.count > 0 {
        drops.push((position, item));
    }
}

/// PMMP `Explosion::DEFAULT_FIRE_CHANCE` : chance de feu d'une explosion incendiaire, par bloc touché.
pub const DEFAULT_FIRE_CHANCE: f32 = 1.0 / 3.0;

/// PMMP `Explosion` : nombre de rayons par arête du cube et longueur d'un pas.
const RAYS: i32 = 16;
const STEP_LEN: f32 = 0.3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crystal_damage_matches_bds() {
        // `dragon/cristal-frappe`: player 3 blocks from the crystal, 56.125 points before Resistance.
        let blast = Explosion::new(ExplosionSource::EndCrystal, [0.5, 150.0, 3.5]);
        let damage = blast.bds_entity_damage([0.5, 150.0, 0.5]).unwrap();
        assert!((damage - 56.125).abs() < 1e-4, "{damage}");
        assert_eq!(blast.bds_entity_damage([0.5, 150.0, 20.0]), None);
    }

    #[test]
    fn explosion_drops_merge_in_stacks_of_sixteen() {
        let dirt = crate::player::items::plain_stack("minecraft:dirt").unwrap();
        let saddle = crate::player::items::plain_stack("minecraft:saddle").unwrap();
        let mut drops = Vec::new();
        for i in 0..25 {
            merge_drop(&mut drops, [i as f32, 0.0, 0.0], dirt.clone());
        }
        merge_drop(&mut drops, [30.0, 0.0, 0.0], saddle.clone());
        merge_drop(&mut drops, [31.0, 0.0, 0.0], saddle);
        let counts: Vec<(f32, u16)> = drops.iter().map(|(p, s)| (p[0], s.count)).collect();
        // 25 terres : une pile de 16 à la position du premier bloc, puis 9 ; une selle ne se cumule pas.
        assert_eq!(counts, vec![(0.0, 16), (16.0, 9), (30.0, 1), (31.0, 1)]);
    }

    #[test]
    fn tnt_radius_4() {
        let e = Explosion::new(ExplosionSource::Tnt, [0.0, 64.0, 0.0]);
        assert_eq!(e.radius, 4.0);
    }

    #[test]
    fn damage_decreases_with_distance() {
        let e = Explosion::new(ExplosionSource::Tnt, [0.0, 0.0, 0.0]);
        let close = e.entity_damage([1.0, 0.0, 0.0]).unwrap();
        let far = e.entity_damage([5.0, 0.0, 0.0]).unwrap();
        assert!(close > far);
    }

    #[test]
    fn breaks_blocks_in_radius() {
        let e = Explosion::new(ExplosionSource::Tnt, [0.5, 0.5, 0.5]);
        // Pierre partout (résistance 30 chez PMMP) : quelques blocs autour du centre, aucun au-delà du rayon.
        let result = e.compute_result(|_x, _y, _z| Some(30.0));
        assert!(!result.blocks_destroyed.is_empty());
        assert!(result
            .blocks_destroyed
            .iter()
            .all(|b| b.iter().all(|v| v.abs() <= 3)));
        // Obsidienne (6 000) : rien.
        assert!(e
            .compute_result(|_x, _y, _z| Some(6000.0))
            .blocks_destroyed
            .is_empty());
    }
}
