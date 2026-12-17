//! Sensors — captent l'environnement et écrivent dans la [`Memory`].
//! Port de `server/.../ai/sensor/` d'Allay.

use super::memory::Memory;
use super::{PlayerSnapshot, Sensor};
use crate::entity::EntityBase;
use crate::projectile::ray::collision_boxes;
use crate::world::chunk_cache::ChunkCache;

/// Ligne de vue dégagée entre deux points (raycast voxel pas à pas) ?
/// Aucun bloc qui a une boîte de collision ne doit obstruer le segment (une toile ou une fleur laissent voir).
pub(crate) fn line_of_sight(cache: &mut ChunkCache, from: [f32; 3], to: [f32; 3]) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist < 0.001 {
        return true;
    }
    let steps = (dist / 0.5).ceil() as i32; // un échantillon tous les 0.5 bloc
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let x = (from[0] + d[0] * t).floor() as i32;
        let y = (from[1] + d[1] * t).floor() as i32;
        let z = (from[2] + d[2] * t).floor() as i32;
        // Un chunk absent cache la vue : le lire le chargerait sur la boucle principale.
        if !cache.readable(x, z) || !collision_boxes(cache.get_block(x, y, z)).is_empty() {
            return false;
        }
    }
    true
}

/// Détecte le joueur **attaquable** le plus proche dans `[min_range, range]` et
/// stocke son runtime id dans `memory.nearest_player`. Port de
/// `NearestPlayerSensor`.
///
/// On filtre dès le sensor sur `is_attackable` (vivant + survival/adventure)
/// pour que les mobs ignorent les joueurs creative/spectator — c.f.
/// `MeleeAttackExecutor.isTargetValid`.
pub struct NearestPlayerSensor {
    range_sq: f64,
    min_range_sq: f64,
    period: u32,
    /// Luminosité (0 à 1) à partir de laquelle le mob ne prend plus de nouvelle cible (araignée neutre le jour).
    brightness_limit: Option<f32>,
    /// Hauteur des yeux au-dessus des pieds, pour la ligne de vue (`must_see`).
    eye_height: f32,
    /// Ticks pendant lesquels une cible hors de vue reste tenue.
    forget_ticks: u32,
    /// Distance² au-delà de laquelle une cible tenue est perdue (`follow_range`) ; `None` : la portée de recherche.
    keep_range_sq: Option<f64>,
    /// Cible tenue contrôlée à chaque tick, nouvelle cible cherchée toutes les `period` ticks : compte des ticks
    /// depuis le dernier balayage (`None` : tout se fait toutes les `period` ticks).
    scan_clock: Option<u32>,
    /// Cibles qui sont des mobs (villageois, marchand) ; `None` : le mob les ignore.
    mob_targets: Option<MobTargets>,
    /// Recherche d'une nouvelle cible tirée au hasard, une fois toutes les `n` ticks en moyenne.
    random_interval: Option<u32>,
}

/// Entrée de `entity_types` de `nearest_attackable_target` pour des mobs : `max_dist` et `must_see`.
#[derive(Debug, Clone, Copy)]
struct MobTargets {
    range_sq: f64,
    must_see: bool,
}

impl NearestPlayerSensor {
    pub fn new(range: f64, min_range: f64, period: u32) -> Self {
        Self {
            range_sq: range * range,
            min_range_sq: min_range * min_range,
            period: period.max(1),
            brightness_limit: None,
            eye_height: DEFAULT_EYE_HEIGHT,
            forget_ticks: FORGET_TICKS,
            keep_range_sq: None,
            scan_clock: None,
            mob_targets: None,
            random_interval: None,
        }
    }

    /// Nouvelle cible cherchée en moyenne une fois toutes les `ticks` ticks de jeu, au hasard (`attack_interval`
    /// de `nearest_attackable_target`, en secondes dans les définitions).
    pub fn with_random_interval(mut self, ticks: u32) -> Self {
        self.random_interval = Some(ticks.max(1));
        self
    }

    /// Prend aussi pour cible les mobs que lui passe le tick (`PlayerSnapshot::mob`), jusqu'à `max_dist`, vus ou
    /// non selon `must_see` (zombie : villageois et marchand à 35 blocs, sans les voir).
    pub fn with_mob_targets(mut self, max_dist: f64, must_see: bool) -> Self {
        self.mob_targets = Some(MobTargets {
            range_sq: max_dist * max_dist,
            must_see,
        });
        self
    }

    /// Cible cherchée loin (`max_dist`) mais gardée seulement à moins de `range` (`follow_range`), contrôlée à
    /// chaque tick. Relevé sur BDS 1.26.70.3 (`vex-wall`) : le vex prend le joueur au balayage à 20 blocs et le perd
    /// au tick suivant, dès qu'il est à plus de 16 blocs (pieds à pieds).
    pub fn with_follow_range(mut self, range: f64) -> Self {
        self.keep_range_sq = Some(range * range);
        self.scan_clock = Some(0);
        self
    }

    /// Ne prend une nouvelle cible que sous la luminosité `limit` (`environment_sensor` de l'araignée :
    /// hostile sous 0,49, neutre au-dessus). Une cible déjà prise est gardée.
    pub fn with_brightness_limit(mut self, limit: f32) -> Self {
        self.brightness_limit = Some(limit);
        self
    }

    /// Yeux à `height` au-dessus des pieds (mob plus petit qu'un joueur).
    pub fn with_eye_height(mut self, height: f32) -> Self {
        self.eye_height = height;
        self
    }

    /// Raccourci : portée `range`, sans distance minimale, échantillonné chaque tick.
    pub fn with_range(range: f64) -> Self {
        Self::new(range, 0.0, 1)
    }
}

impl NearestPlayerSensor {
    /// Distance² au joueur s'il est une cible valide à portée.
    fn in_range(&self, pos: [f32; 3], player: &PlayerSnapshot) -> Option<f64> {
        let range_sq = if player.mob {
            self.mob_targets.filter(|_| player.alive)?.range_sq
        } else if player.is_attackable() {
            self.range_sq
        } else {
            return None;
        };
        let dx = (player.position[0] - pos[0]) as f64;
        let dy = (player.position[1] - pos[1]) as f64;
        let dz = (player.position[2] - pos[2]) as f64;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        (dist_sq >= self.min_range_sq && dist_sq <= range_sq).then_some(dist_sq)
    }

    /// Ligne de vue exigée vers cette cible, et dégagée ?
    fn visible(&self, cache: &mut ChunkCache, pos: [f32; 3], target: &PlayerSnapshot) -> bool {
        let blind = target.mob && self.mob_targets.is_some_and(|t| !t.must_see);
        blind || sees(cache, pos, self.eye_height, target)
    }

    /// La luminosité au bloc des pieds interdit-elle de prendre une cible ?
    fn too_bright(&self, pos: [f32; 3], chunk_cache: &ChunkCache) -> bool {
        // Araignée au jour (relevé sur BDS 1.26.66.1, `spider.json`) : à 4 blocs du joueur, aucune attaque en
        // 15 s ; la nuit, cible prise 1,4 s après l'apparition.
        // shortcut: luminosité lue comme la lumière la plus forte du bloc des pieds sur 15, et colère gardée tant que la cible reste valide (BDS : `minecraft:angry` de 10 ± 3 s), à reprendre en relevant l'araignée à la lumière d'une torche et au lever du jour.
        self.brightness_limit.is_some_and(|limit| {
            let reduction = chunk_cache.block_updates.rules.sky_light_reduction;
            let light = chunk_cache.full_light_at(
                pos[0].floor() as i32,
                pos[1].floor() as i32,
                pos[2].floor() as i32,
                reduction,
            );
            f32::from(light) / 15.0 >= limit
        })
    }
}

// shortcut: yeux à 1,4 bloc pour tous les mobs sauf le vex ; à reprendre espèce par espèce en relevant sur BDS la
// cible prise derrière un muret de la hauteur des yeux.
const DEFAULT_EYE_HEIGHT: f32 = 1.4;

/// Ligne de vue des yeux du mob à ceux du joueur.
fn sees(cache: &mut ChunkCache, pos: [f32; 3], eye_height: f32, player: &PlayerSnapshot) -> bool {
    let eye = [pos[0], pos[1] + eye_height, pos[2]];
    let target_eye = [
        player.position[0],
        player.position[1] + 1.62,
        player.position[2],
    ];
    line_of_sight(cache, eye, target_eye)
}

/// Ticks de jeu pendant lesquels une cible hors de vue reste tenue (`must_see_forget_duration` de
/// `nearest_attackable_target`, 3 s par défaut dans la documentation des entités).
const FORGET_TICKS: u32 = 60;

impl Sensor for NearestPlayerSensor {
    fn sense(
        &mut self,
        memory: &mut Memory,
        base: &EntityBase,
        players: &[PlayerSnapshot],
        chunk_cache: &mut ChunkCache,
    ) {
        let pos = base.position;
        let step = if self.scan_clock.is_some() {
            1
        } else {
            self.period
        };
        // Cible tenue : gardée tant qu'elle reste valide et à portée, et qu'elle n'est pas restée hors de vue plus
        // de `FORGET_TICKS` (Bedrock ne change pas de cible sans `reselect_targets`, faux par défaut).
        let held = memory
            .nearest_player
            .and_then(|id| players.iter().find(|p| p.runtime_id == id))
            .filter(|p| {
                self.in_range(pos, p)
                    .is_some_and(|dist_sq| self.keep_range_sq.is_none_or(|keep| dist_sq <= keep))
            });
        if let Some(player) = held {
            if self.visible(chunk_cache, pos, player) {
                memory.target_unseen_ticks = 0;
                return;
            }
            memory.target_unseen_ticks += step;
            if memory.target_unseen_ticks < self.forget_ticks {
                return;
            }
        }
        memory.target_unseen_ticks = 0;
        memory.nearest_player = None;
        if let Some(clock) = self.scan_clock.as_mut() {
            *clock += 1;
            if *clock < self.period {
                return;
            }
            *clock = 0;
        }
        if self.too_bright(pos, chunk_cache) {
            return;
        }
        if let Some(ticks) = self.random_interval {
            let step = self.period().max(1);
            if rand::random::<u32>() % ticks >= step {
                return;
            }
        }
        let mut nearest_dist_sq = f64::MAX;
        for player in players {
            let Some(dist_sq) = self.in_range(pos, player) else {
                continue;
            };
            if dist_sq < nearest_dist_sq && self.visible(chunk_cache, pos, player) {
                nearest_dist_sq = dist_sq;
                memory.nearest_player = Some(player.runtime_id);
            }
        }
    }

    fn period(&self) -> u32 {
        if self.scan_clock.is_some() {
            1
        } else {
            self.period
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    fn base_at(pos: [f32; 3]) -> EntityBase {
        EntityBase::new("minecraft:zombie", "zombie", "Zombie", pos, vec![], vec![])
    }

    fn player(runtime_id: u64, pos: [f32; 3], gamemode: i32) -> PlayerSnapshot {
        PlayerSnapshot {
            runtime_id,
            position: pos,
            gamemode,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }
    }

    /// Cache "flat" : air au-dessus de la surface basse → ligne de vue dégagée.
    fn temp_cache(tag: &str) -> (ChunkCache, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc-rs-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (ChunkCache::new(&dir, 1, "flat"), dir)
    }

    #[test]
    fn picks_nearest_attackable_player_in_range() {
        let mut sensor = NearestPlayerSensor::with_range(16.0);
        let mut memory = Memory::default();
        let base = base_at([0.0, 64.0, 0.0]);
        let players = vec![
            player(1, [10.0, 64.0, 0.0], 0), // survival, distance 10
            player(2, [3.0, 64.0, 0.0], 0),  // survival, distance 3 → le plus proche
        ];
        let (mut cache, dir) = temp_cache("sensor-near");
        sensor.sense(&mut memory, &base, &players, &mut cache);
        assert_eq!(memory.nearest_player, Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_creative_and_out_of_range() {
        let mut sensor = NearestPlayerSensor::with_range(16.0);
        let mut memory = Memory::default();
        let base = base_at([0.0, 64.0, 0.0]);
        let players = vec![
            player(1, [2.0, 64.0, 0.0], 1),   // creative, proche → ignoré
            player(2, [100.0, 64.0, 0.0], 0), // hors portée → ignoré
        ];
        let (mut cache, dir) = temp_cache("sensor-ignore");
        sensor.sense(&mut memory, &base, &players, &mut cache);
        assert_eq!(memory.nearest_player, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blocked_line_of_sight_prevents_targeting() {
        let mut sensor = NearestPlayerSensor::with_range(16.0);
        let mut memory = Memory::default();
        let base = base_at([0.0, 64.0, 0.0]);
        let players = vec![player(1, [6.0, 64.0, 0.0], 0)];
        let (mut cache, dir) = temp_cache("sensor-los");
        // Mur de pierre entre le mob (x=0) et le joueur (x=6).
        for y in 64..=66 {
            cache.set_block(3, y, 0, BLOCKS.stone);
        }
        sensor.sense(&mut memory, &base, &players, &mut cache);
        assert_eq!(
            memory.nearest_player, None,
            "mur → pas de ligne de vue → pas de cible"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn held_target_survives_three_seconds_out_of_sight() {
        let mut sensor = NearestPlayerSensor::with_range(16.0);
        let mut memory = Memory {
            nearest_player: Some(1),
            ..Memory::default()
        };
        let base = base_at([0.0, 64.0, 0.0]);
        let players = vec![player(1, [6.0, 64.0, 0.0], 0)];
        let (mut cache, dir) = temp_cache("sensor-forget");
        for y in 64..=66 {
            cache.set_block(3, y, 0, BLOCKS.stone);
        }
        for _ in 0..FORGET_TICKS - 1 {
            sensor.sense(&mut memory, &base, &players, &mut cache);
            assert_eq!(memory.nearest_player, Some(1));
        }
        sensor.sense(&mut memory, &base, &players, &mut cache);
        assert_eq!(memory.nearest_player, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cobweb_does_not_block_sight() {
        let mut sensor = NearestPlayerSensor::with_range(16.0);
        let mut memory = Memory::default();
        let base = base_at([0.0, 64.0, 0.0]);
        let players = vec![player(1, [6.0, 64.0, 0.0], 0)];
        let (mut cache, dir) = temp_cache("sensor-web");
        let web = BLOCKS.get("minecraft:web");
        for y in 64..=66 {
            cache.set_block(3, y, 0, web);
        }
        sensor.sense(&mut memory, &base, &players, &mut cache);
        assert_eq!(memory.nearest_player, Some(1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
