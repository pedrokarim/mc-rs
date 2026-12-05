//! Combat de l'ender dragon, comme le `DragonFight` de BDS 1.26.66.1.
//!
//! État relevé dans la base d'un monde de BDS (clé `TheEnd`, compound `DragonFight`) avant l'arrivée, à
//! l'arrivée et après la mort du dragon : `DragonSpawned` passe à 1 et `ExitPortalLocation` est fixé à
//! l'arrivée du premier joueur, qui pose le portail de sortie éteint ; la mort du dragon met `DragonKilled`
//! et `PreviouslyKilled` à 1, rallume le portail, pose l'œuf et ouvre le dernier portail de la liste
//! `Gateways` (mélange de 0 à 19 par la graine, retiré par la fin). mc-rs garde cet état dans
//! `worlds/<monde>/dragon_fight.json`, avec les mêmes noms.
//!
//! Le vol et l'attaque du dragon viennent de son IA (`AiProfile::Dragon`). Ici : l'apparition du dragon
//! et des cristaux, le soin par les cristaux, la mort et ses blocs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::world::chunk_cache::ChunkCache;
use crate::world::end_decorate::gateway_blocks;
use crate::world::end_gateway_exit;
use crate::world::end_podium;
use crate::world::end_spikes;

/// Apparition du dragon (`createNewDragon` de Java 1.12) ; BDS le montre en vol vers les piliers.
pub const DRAGON_SPAWN: [f32; 3] = [0.0, 128.0, 0.0];
/// Portée du soin par un cristal (boîte de 32 blocs autour du dragon, Java 1.12).
const HEAL_RANGE: f32 = 32.0;
/// Le dragon reprend 1 point de vie tous les 10 ticks de jeu près d'un cristal (BDS 1.26.66.1 : 2 points par
/// seconde dans la barre de boss pendant le soin).
const HEAL_INTERVAL: u64 = 10;
/// Dégâts du dragon quand le cristal qui le soigne est détruit (BDS 1.26.66.1 : de 200 à 190 points).
pub const HEALING_CRYSTAL_DAMAGE: f32 = 10.0;
const FILE_NAME: &str = "dragon_fight.json";

/// État du combat sauvegardé, champs du `DragonFight` de BDS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DragonFightData {
    pub dragon_killed: bool,
    pub previously_killed: bool,
    pub dragon_spawned: bool,
    pub exit_portal_location: Option<[i32; 3]>,
    /// Portails de l'End restant à ouvrir, le prochain à la fin.
    pub gateways: Vec<i32>,
    /// Piliers dont le cristal a été détruit : BDS sauvegarde les cristaux comme entités, mc-rs ne
    /// sauvegarde pas les entités.
    #[serde(default)]
    pub destroyed_crystals: Vec<usize>,
}

impl DragonFightData {
    fn new(seed: u64) -> Self {
        Self {
            dragon_killed: false,
            previously_killed: false,
            dragon_spawned: false,
            exit_portal_location: None,
            gateways: end_spikes::shuffled(seed, 20)
                .into_iter()
                .map(|i| i as i32)
                .collect(),
            destroyed_crystals: Vec::new(),
        }
    }
}

/// Cristal de l'End sur un pilier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crystal {
    pub spike: usize,
    pub runtime_id: u64,
    pub position: [f32; 3],
}

/// Effet à appliquer par la boucle de jeu.
#[derive(Debug, Clone, PartialEq)]
pub enum DragonFightEffect {
    SpawnDragon {
        position: [f32; 3],
    },
    SpawnCrystal {
        spike: usize,
        position: [f32; 3],
    },
    /// Soigner le dragon d'un point de vie.
    HealDragon {
        runtime_id: u64,
    },
    /// Blocs changés dans l'End, à diffuser.
    Blocks(Vec<([i32; 3], u32)>),
}

pub struct DragonFightManager {
    data: DragonFightData,
    path: Option<PathBuf>,
    started: bool,
    dragon_runtime_id: Option<u64>,
    crystals: Vec<Crystal>,
    /// Cristal qui soigne le dragon : le plus proche à moins de 32 blocs sur chaque axe.
    healing_crystal: Option<u64>,
    ticks: u64,
    end_world: Arc<Mutex<ChunkCache>>,
    seed: u64,
}

impl DragonFightManager {
    /// État du monde `world_dir` (nouveau combat si le fichier manque) ; `None` : pas de sauvegarde.
    /// `end_world` : le monde de l'End, où explosent les cristaux.
    pub fn load(world_dir: Option<&Path>, seed: u64, end_world: Arc<Mutex<ChunkCache>>) -> Self {
        let path = world_dir.map(|d| d.join(FILE_NAME));
        let data = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_else(|| DragonFightData::new(seed));
        Self {
            data,
            path,
            started: false,
            dragon_runtime_id: None,
            crystals: Vec::new(),
            healing_crystal: None,
            ticks: 0,
            end_world,
            seed,
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        match serde_json::to_string_pretty(&self.data) {
            Ok(json) => {
                if let Err(e) = std::fs::write(path, json) {
                    warn!("[dragon] sauvegarde du combat impossible : {e}");
                }
            }
            Err(e) => warn!("[dragon] sauvegarde du combat impossible : {e}"),
        }
    }

    pub fn end_world(&self) -> Arc<Mutex<ChunkCache>> {
        self.end_world.clone()
    }

    pub fn data(&self) -> &DragonFightData {
        &self.data
    }

    pub fn dragon_runtime_id(&self) -> Option<u64> {
        self.dragon_runtime_id
    }

    pub fn crystals(&self) -> &[Crystal] {
        &self.crystals
    }

    pub fn is_crystal(&self, id: u64) -> bool {
        self.crystals.iter().any(|c| c.runtime_id == id)
    }

    /// Tick de jeu. `end_has_players` : un joueur est dans l'End ; `dragon_position` : position du dragon
    /// s'il est en vie ; `end` : le monde de l'End.
    pub fn tick(
        &mut self,
        end_has_players: bool,
        dragon_position: Option<[f32; 3]>,
        end: &mut ChunkCache,
        seed: u64,
    ) -> Vec<DragonFightEffect> {
        let mut effects = Vec::new();
        self.ticks += 1;
        if !self.started && end_has_players {
            self.started = true;
            if self.data.exit_portal_location.is_none() {
                let location = end_podium::exit_portal_location(end);
                self.data.exit_portal_location = Some(location);
                let blocks = end_podium::exit_portal_blocks(location, self.data.dragon_killed);
                effects.push(DragonFightEffect::Blocks(end_podium::place(end, &blocks)));
            }
            for (spike, s) in end_spikes::end_spikes(seed).into_iter().enumerate() {
                if !self.data.destroyed_crystals.contains(&spike) {
                    effects.push(DragonFightEffect::SpawnCrystal {
                        spike,
                        position: [s.x as f32 + 0.5, s.crystal_y() as f32, s.z as f32 + 0.5],
                    });
                }
            }
            // Le dragon vivant n'est pas sauvegardé : un combat en cours reprend avec un nouveau dragon.
            if !self.data.dragon_killed {
                self.data.dragon_spawned = true;
                effects.push(DragonFightEffect::SpawnDragon {
                    position: DRAGON_SPAWN,
                });
            }
            self.save();
        }
        self.healing_crystal = match (self.dragon_runtime_id, dragon_position) {
            (Some(_), Some(pos)) => self.nearest_crystal(pos),
            _ => None,
        };
        if let (Some(runtime_id), Some(_)) = (self.dragon_runtime_id, self.healing_crystal) {
            if self.ticks.is_multiple_of(HEAL_INTERVAL) {
                effects.push(DragonFightEffect::HealDragon { runtime_id });
            }
        }
        effects
    }

    /// Cristal le plus proche de `pos` parmi ceux à moins de 32 blocs sur chaque axe.
    // shortcut: le cristal est recalculé à chaque tick ; Java ne le recherche qu'une fois sur dix au hasard, BDS
    // n'a pas été observé d'assez près pour trancher, à revoir si un relevé montre un soin décalé
    fn nearest_crystal(&self, pos: [f32; 3]) -> Option<u64> {
        let distance2 = |c: &Crystal| {
            (0..3)
                .map(|i| (c.position[i] - pos[i]).powi(2))
                .sum::<f32>()
        };
        self.crystals
            .iter()
            .filter(|c| (0..3).all(|i| (c.position[i] - pos[i]).abs() <= HEAL_RANGE))
            .min_by(|a, b| distance2(a).total_cmp(&distance2(b)))
            .map(|c| c.runtime_id)
    }

    /// Le cristal `runtime_id` soigne-t-il le dragon{N}? Sa destruction retire alors 10 points au dragon.
    pub fn is_healing_crystal(&self, runtime_id: u64) -> bool {
        self.healing_crystal == Some(runtime_id)
    }

    pub fn on_dragon_spawned(&mut self, runtime_id: u64) {
        self.dragon_runtime_id = Some(runtime_id);
    }

    pub fn on_crystal_spawned(&mut self, spike: usize, runtime_id: u64, position: [f32; 3]) {
        self.crystals.push(Crystal {
            spike,
            runtime_id,
            position,
        });
    }

    /// Un cristal est détruit : il n'apparaîtra plus. Renvoie le cristal (position de l'explosion).
    pub fn on_crystal_destroyed(&mut self, runtime_id: u64) -> Option<Crystal> {
        let index = self
            .crystals
            .iter()
            .position(|c| c.runtime_id == runtime_id)?;
        let crystal = self.crystals.remove(index);
        if self.healing_crystal == Some(runtime_id) {
            self.healing_crystal = None;
        }
        if !self.data.destroyed_crystals.contains(&crystal.spike) {
            self.data.destroyed_crystals.push(crystal.spike);
            self.save();
        }
        Some(crystal)
    }

    /// Le dragon a disparu du monde (tué) : portail rallumé, œuf au premier dragon tué, prochain portail
    /// de l'End ouvert. Renvoie les blocs changés.
    pub fn on_dragon_died(&mut self, end: &mut ChunkCache) -> Vec<DragonFightEffect> {
        if self.dragon_runtime_id.take().is_none() {
            return Vec::new();
        }
        let location = *self
            .data
            .exit_portal_location
            .get_or_insert_with(|| end_podium::exit_portal_location(end));
        let mut blocks = end_podium::exit_portal_blocks(location, true);
        if !self.data.previously_killed {
            blocks.push((
                end_podium::dragon_egg_position(location),
                crate::world::block_registry::BLOCKS.get("minecraft:dragon_egg"),
            ));
        }
        let gateway = self.data.gateways.pop().map(end_podium::gateway_position);
        if let Some(gateway) = gateway {
            blocks.extend(gateway_blocks(gateway));
        }
        self.data.dragon_killed = true;
        self.data.previously_killed = true;
        self.save();
        let mut changed = end_podium::place(end, &blocks);
        if let Some(gateway) = gateway {
            changed.extend(self.pair_gateway(end, gateway));
        }
        vec![DragonFightEffect::Blocks(changed)]
    }

    /// Sortie du portail ouvert : portail de retour et `ExitPortal` des deux, comme la file du `DragonFight`
    /// de BDS (`world::end_gateway_exit`). BDS la traite quelques ticks plus tard, quand les zones des deux
    /// bouts sont chargées ; mc-rs génère les chunks qui manquent sur-le-champ. Renvoie les blocs posés.
    fn pair_gateway(&self, end: &mut ChunkCache, gateway: [i32; 3]) -> Vec<([i32; 3], u32)> {
        // shortcut: chunks de la cible générés dans la boucle principale ; à passer par les threads de
        // `chunk_workers` si la mort du dragon fait sauter un tick.
        let terrain = crate::world::end_generator::terrain(self.seed);
        let mut placed = Vec::new();
        let pair = end_gateway_exit::pair(end, &terrain, gateway, &mut placed);
        end_gateway_exit::store_pair(end, gateway, &pair);
        placed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    const SEED: u64 = 4_817_747_595_384_169_343;

    fn end_cache() -> ChunkCache {
        ChunkCache::with_shared_storage(None, SEED, "flat", 2)
    }

    fn started() -> (DragonFightManager, ChunkCache) {
        let mut m = DragonFightManager::load(None, SEED, Arc::new(Mutex::new(end_cache())));
        let mut end = end_cache();
        let effects = m.tick(true, None, &mut end, SEED);
        let crystals = effects
            .iter()
            .filter(|e| matches!(e, DragonFightEffect::SpawnCrystal { .. }))
            .count();
        assert_eq!(crystals, 10);
        assert!(effects.contains(&DragonFightEffect::SpawnDragon {
            position: DRAGON_SPAWN
        }));
        m.on_dragon_spawned(1000);
        for (i, e) in effects.iter().enumerate() {
            if let DragonFightEffect::SpawnCrystal { spike, position } = e {
                m.on_crystal_spawned(*spike, 2000 + i as u64, *position);
            }
        }
        (m, end)
    }

    #[test]
    fn new_fight_matches_bds_state() {
        let (m, _) = started();
        // `DragonFight` de BDS à l'arrivée du premier joueur, même graine.
        assert!(m.data().dragon_spawned && !m.data().dragon_killed);
        assert_eq!(m.data().gateways.len(), 20);
        assert_eq!(m.data().gateways.last(), Some(&6));
    }

    #[test]
    fn crystals_heal_the_dragon_nearby() {
        let (mut m, mut end) = started();
        let near = m.crystals()[0].position;
        let heals = (0..10)
            .flat_map(|_| m.tick(true, Some(near), &mut end, SEED))
            .filter(|e| matches!(e, DragonFightEffect::HealDragon { .. }))
            .count();
        assert_eq!(heals, 1);
        let far = (0..10)
            .flat_map(|_| m.tick(true, Some([0.0, 300.0, 0.0]), &mut end, SEED))
            .filter(|e| matches!(e, DragonFightEffect::HealDragon { .. }))
            .count();
        assert_eq!(far, 0);
    }

    #[test]
    fn nearest_crystal_is_the_healing_one() {
        let (mut m, mut end) = started();
        let target = m.crystals()[2];
        let beside = [
            target.position[0] + 2.0,
            target.position[1],
            target.position[2],
        ];
        m.tick(true, Some(beside), &mut end, SEED);
        assert!(m.is_healing_crystal(target.runtime_id));
        let other = m.crystals()[5].runtime_id;
        assert!(!m.is_healing_crystal(other));
        m.on_crystal_destroyed(target.runtime_id);
        assert!(!m.is_healing_crystal(target.runtime_id));
        m.tick(true, Some([0.0, 300.0, 0.0]), &mut end, SEED);
        assert!(!m.is_healing_crystal(other));
    }

    #[test]
    fn destroyed_crystal_stays_destroyed() {
        let (mut m, _) = started();
        let id = m.crystals()[3].runtime_id;
        let spike = m.on_crystal_destroyed(id).unwrap().spike;
        assert!(!m.is_crystal(id));
        assert_eq!(m.data().destroyed_crystals, vec![spike]);
    }

    #[test]
    fn dragon_death_opens_portal_egg_and_gateway() {
        let (mut m, mut end) = started();
        let location = m.data().exit_portal_location.unwrap();
        m.on_dragon_died(&mut end);
        assert!(m.data().dragon_killed && m.data().previously_killed);
        assert_eq!(m.data().gateways.len(), 19);
        let egg = end_podium::dragon_egg_position(location);
        assert_eq!(
            end.get_block(egg[0], egg[1], egg[2]),
            BLOCKS.get("minecraft:dragon_egg")
        );
        assert_eq!(
            end.get_block(-29, 75, 91),
            BLOCKS.get("minecraft:end_gateway")
        );
        assert_eq!(
            end.get_block(location[0] + 1, location[1], location[2]),
            BLOCKS.get("minecraft:end_portal")
        );
        // Le portail ouvert a sa sortie (les valeurs de BDS sont vérifiées dans `end_gateway_exit`).
        let exit = end
            .block_entity([-29, 75, 91])
            .and_then(|be| be.exit_portal);
        assert!(exit.is_some());
    }
}
