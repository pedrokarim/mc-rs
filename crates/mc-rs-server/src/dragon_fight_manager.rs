//! Combat de l'ender dragon, comme le `DragonFight` de BDS 1.26.66.1.
//!
//! État relevé dans la base d'un monde de BDS (clé `TheEnd`, compound `DragonFight`) avant l'arrivée, à
//! l'arrivée et après la mort du dragon : `DragonSpawned` passe à 1 et `ExitPortalLocation` est fixé à
//! l'arrivée du premier joueur, qui pose le portail de sortie éteint ; la mort du dragon met `DragonKilled`
//! et `PreviouslyKilled` à 1, rallume le portail, pose l'œuf et ouvre le dernier portail de la liste
//! `Gateways` (mélange de 0 à 19 par la graine, retiré par la fin). mc-rs garde cet état dans
//! `worlds/<monde>/dragon_fight.json`, avec les mêmes noms.
//!
//! Le vol et l'attaque du dragon viennent de son IA (`AiProfile::Dragon`). Ici : l'apparition du dragon
//! et des cristaux, le soin par les cristaux, la mort et ses blocs, la réapparition du dragon par quatre cristaux
//! posés autour du portail de sortie.
//!
//! Réapparition relevée sur BDS 1.26.66.1 (bot qui tue le dragon puis pose les quatre cristaux) :
//! dès le quatrième cristal, le portail s'éteint et les quatre cristaux visent (0, 128, 0)
//! (`BLOCK_TARGET`), le dragon grogne (son `mad`) aux ticks 0, 50 à 52 et 95 à 99, puis chaque pilier, dans
//! l'ordre de [`end_spikes::end_spikes`], est visé 39 ticks avant d'être refait (explosion de puissance 5 à
//! son sommet, cristal de puissance 6 s'il en restait un, nouveau cristal qui vise (0, 128, 0)), un toutes les
//! 40 ticks. Les cristaux visent ensuite à nouveau (0, 128, 0), le dragon grogne aux ticks 1 à 4 et 80 à 99,
//! et au tick 100 les quatre cristaux explosent sans casser de blocs et le dragon apparaît en (0, 128, 0).
//! Mêmes étapes et mêmes durées que `DragonRespawnAnimation` de Java.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tracing::warn;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use mc_rs_proto::packets::world::LevelSoundEvent;

use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::end_decorate::gateway_blocks;
use crate::world::end_gateway_exit;
use crate::world::end_podium;
use crate::world::end_spikes;

/// Apparition du dragon (`createNewDragon` de Java 1.12) ; BDS le montre en vol vers les piliers.
pub const DRAGON_SPAWN: [f32; 3] = [0.0, 128.0, 0.0];
/// Radius, in chunks around (0, 0), of the arena kept loaded while a player is in the End.
pub const ARENA_RADIUS: i32 = 8;
/// Portée du soin par un cristal (boîte de 32 blocs autour du dragon, Java 1.12).
const HEAL_RANGE: f32 = 32.0;
/// Le dragon reprend 1 point de vie tous les 10 ticks de jeu près d'un cristal (BDS 1.26.66.1 : 2 points par
/// seconde dans la barre de boss pendant le soin).
const HEAL_INTERVAL: u64 = 10;
/// Dégâts du dragon quand le cristal qui le soigne est détruit (BDS 1.26.66.1 : de 200 à 190 points).
pub const HEALING_CRYSTAL_DAMAGE: f32 = 10.0;
const FILE_NAME: &str = "dragon_fight.json";
/// Point visé par les cristaux pendant la réapparition (`DragonRespawnAnimation` de Java, BDS).
const SUMMON_TARGET: [i32; 3] = [0, 128, 0];
/// Grognement du dragon pendant la réapparition (Java `levelEvent(3001)`, son `mad` chez BDS).
const SOUND_GROWL: &str = "mad";
/// Puissance de l'explosion au sommet d'un pilier refait et de celle d'un cristal.
pub const SPIKE_EXPLOSION_POWER: f32 = 5.0;
pub const CRYSTAL_EXPLOSION_POWER: f32 = 6.0;
/// Boîte de collision d'un cristal (BDS : `BOUNDING_BOX_WIDTH` et `BOUNDING_BOX_HEIGHT` valent 2).
pub const CRYSTAL_SIZE: f32 = 2.0;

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
    /// Identifiant du dernier dragon (`DragonUUID` de BDS), gardé après sa mort : BDS le met dans le
    /// grognement de la réapparition.
    #[serde(rename = "DragonUUID", default)]
    pub dragon_uuid: Option<i64>,
    /// Cristaux posés par les joueurs, dans toutes les dimensions, que BDS sauvegarde avec les entités du monde.
    #[serde(default)]
    pub placed_crystals: Vec<PlacedCrystal>,
}

/// Cristal posé par un joueur, tel qu'il est sauvegardé.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PlacedCrystal {
    pub position: [f32; 3],
    pub dimension: i32,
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
            dragon_uuid: None,
            placed_crystals: Vec::new(),
        }
    }
}

/// Cristal de l'End : sur un pilier, ou posé par un joueur (`spike` à `None`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crystal {
    pub spike: Option<usize>,
    pub runtime_id: u64,
    pub position: [f32; 3],
    pub dimension: i32,
    /// Bloc visé par le rayon (`BLOCK_TARGET`).
    pub beam_target: Option<[i32; 3]>,
    /// Pilier refait par la réapparition : le cristal ne se casse pas avant l'apparition du dragon (Java
    /// `SpikeConfiguration`).
    pub invulnerable: bool,
}

impl Crystal {
    /// Socle visible (drapeau `SHOWBASE` chez BDS) : les cristaux des piliers, pas ceux posés par un joueur.
    pub fn shows_base(&self) -> bool {
        self.spike.is_some()
    }

    /// Métadonnées réseau, clés relevées sur BDS 1.26.66.1 : collision, gravité, immunité au feu et socle pour les
    /// cristaux des piliers, bloc visé par le rayon, boîte de 2 × 2.
    // shortcut: BDS envoie 65 clés, mc-rs ces quatre, à compléter avec les autres entités quand les clés communes
    // auront un module partagé
    pub fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        /// `EntityMetadataFlags::SHOWBASE` et `FIRE_IMMUNE` (BedrockProtocol).
        const SHOWBASE: i64 = 1 << 38;
        const FIRE_IMMUNE: i64 = 1 << 50;
        let mut flags = entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY | FIRE_IMMUNE;
        if self.shows_base() {
            flags |= SHOWBASE;
        }
        vec![
            (0, 7, MetadataValue::Long(flags)),
            beam_metadata(self.beam_target),
            (53, 3, MetadataValue::Float(CRYSTAL_SIZE)),
            (54, 3, MetadataValue::Float(CRYSTAL_SIZE)),
        ]
    }

    /// La boîte du cristal touche-t-elle la boîte de `min` à `max` ? Bords exclus, comme `AABB::intersects`.
    pub fn intersects(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        let half = CRYSTAL_SIZE / 2.0;
        let lo = [
            self.position[0] - half,
            self.position[1],
            self.position[2] - half,
        ];
        let hi = [
            self.position[0] + half,
            self.position[1] + CRYSTAL_SIZE,
            self.position[2] + half,
        ];
        (0..3).all(|i| lo[i] < max[i] && hi[i] > min[i])
    }
}

/// Étape de la réapparition du dragon (`DragonRespawnAnimation` de Java).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RespawnStage {
    Start,
    PreparingToSummonPillars,
    SummoningPillars,
    SummoningDragon,
}

#[derive(Debug, Clone, PartialEq)]
struct Respawn {
    stage: RespawnStage,
    time: u32,
    /// Les quatre cristaux posés autour du portail.
    crystals: Vec<u64>,
}

/// Effet à appliquer par la boucle de jeu.
#[derive(Debug, Clone, PartialEq)]
pub enum DragonFightEffect {
    SpawnDragon {
        position: [f32; 3],
    },
    /// Cristal à faire apparaître (`runtime_id` à fixer par la boucle de jeu).
    SpawnCrystal(Crystal),
    /// Cristal retiré du monde.
    RemoveCrystal {
        runtime_id: u64,
    },
    /// Nouveau bloc visé par le rayon de chaque cristal (`None` : plus de rayon).
    Beams(Vec<(u64, Option<[i32; 3]>)>),
    /// Explosion dans l'End : `crystal`, le cristal qui explose ; `break_blocks` à faux pour les cristaux de la
    /// réapparition et les sommets refaits.
    Explode {
        position: [f32; 3],
        power: f32,
        crystal: Option<u64>,
        break_blocks: bool,
    },
    /// Paquet à diffuser dans l'End.
    Packet {
        id: u32,
        payload: Vec<u8>,
    },
    /// Soigner le dragon d'un point de vie.
    HealDragon {
        runtime_id: u64,
    },
    /// Blocs changés dans l'End, à diffuser.
    Blocks(Vec<([i32; 3], u32)>),
    /// Cristal pris dans l'explosion d'un autre, détruit au tick suivant comme par un coup (BDS 1.26.66.1 : les
    /// cristaux posés autour du portail sautent ensemble).
    DestroyCrystal {
        runtime_id: u64,
    },
}

pub struct DragonFightManager {
    data: DragonFightData,
    path: Option<PathBuf>,
    started: bool,
    dragon_runtime_id: Option<u64>,
    crystals: Vec<Crystal>,
    /// Cristal qui soigne le dragon : le plus proche à moins de 32 blocs sur chaque axe.
    healing_crystal: Option<u64>,
    respawn: Option<Respawn>,
    /// Un cristal vient d'être posé dans l'End : chercher au prochain tick les quatre de la réapparition.
    check_respawn: bool,
    /// Les cristaux posés sauvegardés ont été remis dans le monde.
    restored: bool,
    /// Cristaux pris dans une explosion de cristal, détruits au prochain tick.
    chained: Vec<u64>,
    /// Effets produits hors du tick (destruction d'un cristal), rendus par le tick suivant.
    pending: Vec<DragonFightEffect>,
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
            respawn: None,
            check_respawn: false,
            restored: false,
            chained: Vec::new(),
            pending: Vec::new(),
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

    /// Game tick. `end_has_players`: a player is in the End; `dragon_position`: the dragon's position if it is
    /// alive; `end`: the End world; `mob_spawning`: the `doMobSpawning` rule.
    pub fn tick(
        &mut self,
        end_has_players: bool,
        dragon_position: Option<[f32; 3]>,
        end: &mut ChunkCache,
        seed: u64,
        mob_spawning: bool,
    ) -> Vec<DragonFightEffect> {
        let mut effects = std::mem::take(&mut self.pending);
        self.ticks += 1;
        if !std::mem::replace(&mut self.restored, true) {
            for saved in &self.data.placed_crystals {
                effects.push(DragonFightEffect::SpawnCrystal(Crystal {
                    spike: None,
                    runtime_id: 0,
                    position: saved.position,
                    dimension: saved.dimension,
                    beam_target: None,
                    invulnerable: false,
                }));
            }
        }
        effects.extend(
            std::mem::take(&mut self.chained)
                .into_iter()
                .map(|runtime_id| DragonFightEffect::DestroyCrystal { runtime_id }),
        );
        // Arena kept loaded while a player is in the End: in `dragon/vol`, the BDS 1.26.70.3 dragon flies nearly 80
        // blocks from the player, beyond the simulation distance, without stopping. Java's radius
        // (`DragonFightManager::isArenaLoaded`, chunks -8 to 8).
        // shortcut: Java's radius, BDS's is not measured; revisit if a BDS dragon flies more than 128 blocks from
        // the centre.
        if end_has_players {
            for cx in -ARENA_RADIUS..=ARENA_RADIUS {
                for cz in -ARENA_RADIUS..=ARENA_RADIUS {
                    let priority = (cx * cx + cz * cz) as u32;
                    end.request_chunk(cx, cz, priority);
                }
            }
        }
        if !self.started && end_has_players {
            self.started = true;
            if self.data.exit_portal_location.is_none() {
                let location = end_podium::exit_portal_location(end);
                self.data.exit_portal_location = Some(location);
                let blocks = end_podium::exit_portal_blocks(location, self.data.dragon_killed);
                effects.push(DragonFightEffect::Blocks(end_podium::place(end, &blocks)));
            }
            for (spike, s) in end_spikes::end_spikes(seed).into_iter().enumerate() {
                // Measured on BDS 1.26.70.3 (`dragon/cristaux`): arriving in the End of a new world with
                // `doMobSpawning` false leaves the spikes without crystals, and none appear once the rule is set
                // back. These crystals therefore count as destroyed.
                if !mob_spawning && !self.data.destroyed_crystals.contains(&spike) {
                    self.data.destroyed_crystals.push(spike);
                }
                if !self.data.destroyed_crystals.contains(&spike) {
                    effects.push(DragonFightEffect::SpawnCrystal(spike_crystal(
                        spike, &s, false,
                    )));
                }
            }
            // A living dragon is not saved: a fight in progress resumes with a new dragon.
            if !self.data.dragon_killed {
                self.data.dragon_spawned = true;
                effects.push(DragonFightEffect::SpawnDragon {
                    position: DRAGON_SPAWN,
                });
            }
            self.save();
        }
        if std::mem::take(&mut self.check_respawn) {
            self.try_respawn(end, &mut effects);
        }
        self.tick_respawn(end, seed, &mut effects);
        self.light_crystal_fires(end, &mut effects);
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
            .filter(|c| c.dimension == 2)
            .filter(|c| (0..3).all(|i| (c.position[i] - pos[i]).abs() <= HEAL_RANGE))
            .min_by(|a, b| distance2(a).total_cmp(&distance2(b)))
            .map(|c| c.runtime_id)
    }

    /// Le cristal `runtime_id` soigne-t-il le dragon{N}? Sa destruction retire alors 10 points au dragon.
    pub fn is_healing_crystal(&self, runtime_id: u64) -> bool {
        self.healing_crystal == Some(runtime_id)
    }

    /// Le dragon d'un effet `SpawnDragon` est dans le monde : `unique_id` devient le `DragonUUID` du combat.
    pub fn on_dragon_spawned(&mut self, runtime_id: u64, unique_id: i64) {
        self.dragon_runtime_id = Some(runtime_id);
        self.data.dragon_uuid = Some(unique_id);
        self.save();
    }

    /// Effets produits hors du tick (interruption de la réapparition), à appliquer avant l'explosion du cristal
    /// qui les cause : BDS rallume le portail avant d'envoyer l'explosion.
    pub fn take_pending(&mut self) -> Vec<DragonFightEffect> {
        std::mem::take(&mut self.pending)
    }

    /// Explosion d'un cristal de puissance `power` en `center` : les autres cristaux destructibles de la
    /// dimension à moins de deux fois la puissance (portée des dégâts d'une explosion) sautent au tick suivant.
    pub fn on_crystal_explosion(&mut self, center: [f32; 3], power: f32, dimension: i32) {
        let explosion = crate::explosion::Explosion {
            radius: power,
            ..crate::explosion::Explosion::new(
                crate::explosion::ExplosionSource::EndCrystal,
                center,
            )
        };
        for crystal in &self.crystals {
            if crystal.dimension == dimension
                && !crystal.invulnerable
                && explosion.entity_damage(crystal.position).is_some()
                && !self.chained.contains(&crystal.runtime_id)
            {
                self.chained.push(crystal.runtime_id);
            }
        }
    }

    /// Le cristal d'un effet `SpawnCrystal` est dans le monde, sous l'identifiant `runtime_id`.
    pub fn on_crystal_spawned(&mut self, runtime_id: u64, crystal: Crystal) {
        self.crystals.push(Crystal {
            runtime_id,
            ..crystal
        });
    }

    /// Recopie les cristaux posés dans l'état sauvegardé.
    fn save_placed_crystals(&mut self) {
        let placed: Vec<PlacedCrystal> = self
            .crystals
            .iter()
            .filter(|c| c.spike.is_none())
            .map(|c| PlacedCrystal {
                position: c.position,
                dimension: c.dimension,
            })
            .collect();
        if placed != self.data.placed_crystals {
            self.data.placed_crystals = placed;
            self.save();
        }
    }

    /// Cristal posé par un joueur (`EndCrystalItem`) : dans l'End, il peut compléter les quatre de la réapparition.
    pub fn place_crystal(&mut self, runtime_id: u64, position: [f32; 3], dimension: i32) {
        self.crystals.push(Crystal {
            spike: None,
            runtime_id,
            position,
            dimension,
            beam_target: None,
            invulnerable: false,
        });
        self.save_placed_crystals();
        if dimension == 2 {
            self.check_respawn = true;
        }
    }

    /// Cristal invoqué par `/summon ender_crystal`, aux pieds donnés : pas de vérification de la réapparition,
    /// que seul l'objet déclenche (Java `EndCrystalItem::useOn`).
    pub fn summon_crystal(&mut self, runtime_id: u64, position: [f32; 3], dimension: i32) {
        self.crystals.push(Crystal {
            spike: None,
            runtime_id,
            position,
            dimension,
            beam_target: None,
            invulnerable: false,
        });
        self.save_placed_crystals();
    }

    /// `/tp` d'un cristal : nouvelle position, gardée dans l'état sauvegardé pour un cristal posé. Renvoie sa
    /// dimension, `None` pour un identifiant inconnu.
    pub fn teleport_crystal(&mut self, runtime_id: u64, feet: [f32; 3]) -> Option<i32> {
        let crystal = self
            .crystals
            .iter_mut()
            .find(|c| c.runtime_id == runtime_id)?;
        crystal.position = feet;
        let dimension = crystal.dimension;
        self.save_placed_crystals();
        Some(dimension)
    }

    /// Un cristal est détruit : celui d'un pilier n'apparaîtra plus, celui de la réapparition l'interrompt. Renvoie
    /// le cristal (position de l'explosion) ; `None` pour un cristal inconnu ou indestructible.
    pub fn on_crystal_destroyed(&mut self, runtime_id: u64) -> Option<Crystal> {
        let index = self
            .crystals
            .iter()
            .position(|c| c.runtime_id == runtime_id && !c.invulnerable)?;
        let crystal = self.crystals.remove(index);
        if self.healing_crystal == Some(runtime_id) {
            self.healing_crystal = None;
        }
        self.chained.retain(|&id| id != runtime_id);
        match crystal.spike {
            Some(spike) if !self.data.destroyed_crystals.contains(&spike) => {
                self.data.destroyed_crystals.push(spike);
                self.save();
            }
            Some(_) => {}
            None => self.save_placed_crystals(),
        }
        if self
            .respawn
            .as_ref()
            .is_some_and(|r| r.crystals.contains(&runtime_id))
        {
            self.abort_respawn();
        }
        Some(crystal)
    }

    /// Java `EndDragonFight::onCrystalDestroyed` pendant la réapparition, relevé sur BDS 1.26.66.1 (bot qui
    /// frappe un des quatre cristaux pendant que le premier pilier est refait) : la réapparition s'arrête, le
    /// portail se rallume sur-le-champ, avant l'explosion du cristal, et le pilier refait perd son rayon.
    fn abort_respawn(&mut self) {
        self.respawn = None;
        if let (Some(location), Ok(mut end)) =
            (self.data.exit_portal_location, self.end_world.lock())
        {
            let blocks = portal_without_egg(location, true);
            self.pending
                .push(DragonFightEffect::Blocks(end_podium::place(
                    &mut end, &blocks,
                )));
        }
        let mut beams = Vec::new();
        self.reset_spike_crystals(&mut beams);
        self.pending.push(DragonFightEffect::Beams(beams));
    }

    /// Java `EndDragonFight::tryRespawn` : le dragon est mort et un cristal touche chacun des quatre blocs à deux
    /// blocs du centre, un bloc au-dessus du portail de sortie. Le portail s'éteint (l'œuf reste, BDS n'y touche
    /// pas) et la réapparition commence.
    fn try_respawn(&mut self, end: &mut ChunkCache, effects: &mut Vec<DragonFightEffect>) {
        if !self.data.dragon_killed || self.respawn.is_some() {
            return;
        }
        let Some([x, y, z]) = self.data.exit_portal_location else {
            return;
        };
        let mut found = Vec::new();
        for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
            let block = [(x + 2 * dx) as f32, (y + 1) as f32, (z + 2 * dz) as f32];
            let max = [block[0] + 1.0, block[1] + 1.0, block[2] + 1.0];
            let near: Vec<u64> = self
                .crystals
                .iter()
                .filter(|c| c.dimension == 2 && c.intersects(block, max))
                .map(|c| c.runtime_id)
                .collect();
            if near.is_empty() {
                return;
            }
            found.extend(near);
        }
        let blocks = portal_without_egg([x, y, z], false);
        effects.push(DragonFightEffect::Blocks(end_podium::place(end, &blocks)));
        self.respawn = Some(Respawn {
            stage: RespawnStage::Start,
            time: 0,
            crystals: found,
        });
    }

    /// Un tick de la réapparition (`DragonRespawnAnimation::tick` de Java, durées relevées sur BDS).
    fn tick_respawn(
        &mut self,
        end: &mut ChunkCache,
        seed: u64,
        effects: &mut Vec<DragonFightEffect>,
    ) {
        let Some(respawn) = self.respawn.as_mut() else {
            return;
        };
        let time = respawn.time;
        respawn.time += 1;
        let stage = respawn.stage;
        let crystals = respawn.crystals.clone();
        let mut next = None;
        match stage {
            RespawnStage::Start => {
                effects.push(self.aim(&crystals, SUMMON_TARGET));
                next = Some(RespawnStage::PreparingToSummonPillars);
            }
            RespawnStage::PreparingToSummonPillars => {
                if time >= 100 {
                    next = Some(RespawnStage::SummoningPillars);
                } else if time == 0 || (50..=52).contains(&time) || time >= 95 {
                    effects.push(growl(self.data.dragon_uuid));
                }
            }
            RespawnStage::SummoningPillars => {
                let (first, last) = (time % 40 == 0, time % 40 == 39);
                if first || last {
                    let index = (time / 40) as usize;
                    match end_spikes::end_spikes(seed).get(index) {
                        Some(spike) if first => {
                            effects
                                .push(self.aim(&crystals, [spike.x, spike.crystal_y(), spike.z]));
                        }
                        Some(spike) => self.rebuild_spike(end, index, spike, effects),
                        None if first => next = Some(RespawnStage::SummoningDragon),
                        None => {}
                    }
                }
            }
            RespawnStage::SummoningDragon => {
                if time >= 100 {
                    self.finish_respawn(effects);
                } else if time >= 80 || (1..5).contains(&time) {
                    effects.push(growl(self.data.dragon_uuid));
                } else if time == 0 {
                    effects.push(self.aim(&crystals, SUMMON_TARGET));
                }
            }
        }
        if let (Some(stage), Some(respawn)) = (next, self.respawn.as_mut()) {
            respawn.stage = stage;
            respawn.time = 0;
        }
    }

    /// Les cristaux `ids` visent `target` ; l'effet qui l'annonce aux joueurs qui les voient.
    fn aim(&mut self, ids: &[u64], target: [i32; 3]) -> DragonFightEffect {
        for crystal in self
            .crystals
            .iter_mut()
            .filter(|c| ids.contains(&c.runtime_id))
        {
            crystal.beam_target = Some(target);
        }
        DragonFightEffect::Beams(ids.iter().map(|&id| (id, Some(target))).collect())
    }

    /// Pilier refait (Java `SUMMONING_PILLARS`) : blocs retirés sur 10 blocs autour du sommet, explosion de
    /// puissance 5 au sommet, qui fait sauter le cristal resté sur le pilier, puis pilier et cristal neufs.
    // shortcut: les blocs du pilier sont posés avant les explosions (qui ne cassent donc rien) pour n'envoyer que
    // la différence ; chez Java, l'explosion du cristal restant peut entamer le sol sous un pilier bas, à
    // reprendre si un relevé de BDS montre des blocs cassés hors de la boîte du pilier
    fn rebuild_spike(
        &mut self,
        end: &mut ChunkCache,
        index: usize,
        spike: &end_spikes::EndSpike,
        effects: &mut Vec<DragonFightEffect>,
    ) {
        let mut blocks = Vec::new();
        for dx in -10..=10 {
            for dy in -10..=10 {
                for dz in -10..=10 {
                    blocks.push(([spike.x + dx, spike.height + dy, spike.z + dz], BLOCKS.air));
                }
            }
        }
        blocks.extend(end_spikes::spike_blocks(spike));
        let changed = place_net(end, &blocks);
        effects.push(DragonFightEffect::Explode {
            position: [
                spike.x as f32 + 0.5,
                spike.height as f32,
                spike.z as f32 + 0.5,
            ],
            power: SPIKE_EXPLOSION_POWER,
            crystal: None,
            break_blocks: false,
        });
        if let Some(old) = self.crystals.iter().position(|c| c.spike == Some(index)) {
            let old = self.crystals.remove(old);
            effects.push(DragonFightEffect::Explode {
                position: old.position,
                power: CRYSTAL_EXPLOSION_POWER,
                crystal: Some(old.runtime_id),
                break_blocks: false,
            });
            effects.push(DragonFightEffect::RemoveCrystal {
                runtime_id: old.runtime_id,
            });
        }
        effects.push(DragonFightEffect::Blocks(changed));
        effects.push(DragonFightEffect::SpawnCrystal(spike_crystal(
            index, spike, true,
        )));
        self.data.destroyed_crystals.retain(|&s| s != index);
    }

    /// Fin de la réapparition (Java `SUMMONING_DRAGON` au tick 100, puis `END`) : les piliers perdent leur rayon et
    /// redeviennent destructibles, les quatre cristaux explosent sans casser de blocs, le dragon apparaît.
    fn finish_respawn(&mut self, effects: &mut Vec<DragonFightEffect>) {
        let Some(respawn) = self.respawn.take() else {
            return;
        };
        let mut beams = Vec::new();
        self.reset_spike_crystals(&mut beams);
        for id in respawn.crystals {
            let Some(index) = self.crystals.iter().position(|c| c.runtime_id == id) else {
                continue;
            };
            let crystal = self.crystals.remove(index);
            effects.push(DragonFightEffect::Explode {
                position: crystal.position,
                power: CRYSTAL_EXPLOSION_POWER,
                crystal: Some(id),
                break_blocks: false,
            });
            effects.push(DragonFightEffect::RemoveCrystal { runtime_id: id });
        }
        self.save_placed_crystals();
        self.data.dragon_killed = false;
        self.data.dragon_spawned = true;
        self.save();
        effects.push(DragonFightEffect::SpawnDragon {
            position: DRAGON_SPAWN,
        });
        effects.push(DragonFightEffect::Beams(beams));
    }

    /// Java `resetSpikeCrystals` : les cristaux des piliers redeviennent destructibles et perdent leur rayon.
    fn reset_spike_crystals(&mut self, beams: &mut Vec<(u64, Option<[i32; 3]>)>) {
        for crystal in self.crystals.iter_mut().filter(|c| c.spike.is_some()) {
            crystal.invulnerable = false;
            if crystal.beam_target.take().is_some() {
                beams.push((crystal.runtime_id, None));
            }
        }
    }

    /// Le cristal allume du feu sur son bloc s'il est vide, à chaque tick, dans l'End (BDS : dès le tick qui
    /// suit la pose, et de nouveau quand le portail éteint l'a retiré).
    // shortcut: feu limité à l'End comme chez Java ; BDS n'a pas été observé ailleurs, à vérifier par un
    // cristal posé dans l'overworld
    fn light_crystal_fires(&self, end: &mut ChunkCache, effects: &mut Vec<DragonFightEffect>) {
        let fire = BLOCKS.get("minecraft:fire");
        let mut blocks = Vec::new();
        for crystal in self.crystals.iter().filter(|c| c.dimension == 2) {
            let [x, y, z] = crystal.position.map(|v| v.floor() as i32);
            if end.get_block(x, y, z) == BLOCKS.air {
                end.set_block(x, y, z, fire);
                blocks.push(([x, y, z], fire));
            }
        }
        if !blocks.is_empty() {
            effects.push(DragonFightEffect::Blocks(blocks));
        }
    }

    /// La réapparition est-elle en cours ?
    pub fn is_respawning(&self) -> bool {
        self.respawn.is_some()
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
        let mut blocks = portal_without_egg(location, true);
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

/// Clé `BLOCK_TARGET` (47, position de bloc) : bloc visé par le rayon d'un cristal, (0, 0, 0) pour aucun, comme
/// BDS.
pub fn beam_metadata(target: Option<[i32; 3]>) -> (u32, u32, MetadataValue) {
    (47, 6, MetadataValue::Pos(target.unwrap_or([0, 0, 0])))
}

/// Pose les cristaux demandés par les joueurs ce tick (Java `EndCrystalItem::useOn`, seconde moitié) : aucune
/// entité dans la boîte d'un bloc de large et deux de haut au-dessus du bloc cliqué, puis cristal au centre de cette
/// boîte, sans socle, et objet retiré.
// shortcut: joueurs, mobs et cristaux bloquent la pose, pas les objets au sol ni les flèches ; à compléter quand
// les entités auront des boîtes de collision communes
pub fn place_requested_crystals(
    connections: &mut std::collections::HashMap<
        std::net::SocketAddr,
        crate::connection::Connection,
    >,
    mobs: &crate::mob_entities::MobEntityManager,
    fight: &mut DragonFightManager,
) {
    let requests: Vec<(std::net::SocketAddr, i32, [i32; 3])> = connections
        .iter_mut()
        .flat_map(|(addr, conn)| {
            let dimension = conn.current_dimension;
            std::mem::take(&mut conn.player.crystal_placements)
                .into_iter()
                .map(move |block| (*addr, dimension, block))
        })
        .collect();
    for (addr, dimension, [x, y, z]) in requests {
        let min = [x as f32, (y + 1) as f32, z as f32];
        let max = [min[0] + 1.0, min[1] + 2.0, min[2] + 1.0];
        let touches = |feet: [f32; 3], width: f32, height: f32| {
            let lo = [feet[0] - width / 2.0, feet[1], feet[2] - width / 2.0];
            let hi = [
                feet[0] + width / 2.0,
                feet[1] + height,
                feet[2] + width / 2.0,
            ];
            (0..3).all(|i| lo[i] < max[i] && hi[i] > min[i])
        };
        let player = connections.values().any(|c| {
            c.is_in_game()
                && c.current_dimension == dimension
                && touches(c.feet_position(), 0.6, 1.8)
        });
        let mob = mobs.all().any(|m| {
            let (width, height) = m.kind.size();
            m.base.dimension == dimension && touches(m.base.position, width, height)
        });
        let crystal = fight
            .crystals()
            .iter()
            .any(|c| c.dimension == dimension && c.intersects(min, max));
        if player || mob || crystal {
            continue;
        }
        let runtime_id = crate::player_registry::next_entity_id() as u64;
        fight.place_crystal(runtime_id, [min[0] + 0.5, min[1], min[2] + 0.5], dimension);
        if let Some(conn) = connections.get_mut(&addr) {
            conn.finish_end_crystal();
        }
    }
}

/// Cristal neuf sur le pilier `index` : rayon vers (0, 128, 0) et indestructible quand il est refait par la
/// réapparition (`respawned`).
fn spike_crystal(index: usize, spike: &end_spikes::EndSpike, respawned: bool) -> Crystal {
    Crystal {
        spike: Some(index),
        runtime_id: 0,
        position: [
            spike.x as f32 + 0.5,
            spike.crystal_y() as f32,
            spike.z as f32 + 0.5,
        ],
        dimension: 2,
        beam_target: respawned.then_some(SUMMON_TARGET),
        invulnerable: respawned,
    }
}

/// Grognement du dragon, depuis (0, 128, 0), sous l'identifiant du dernier dragon (`DragonUUID`) : relevé sur
/// BDS 1.26.66.1, celui du dragon tué avant la réapparition, -1 si le combat n'en a jamais eu.
fn growl(dragon_uuid: Option<i64>) -> DragonFightEffect {
    let position = SUMMON_TARGET.map(|v| v as f32);
    DragonFightEffect::Packet {
        id: packet_id::LEVEL_SOUND_EVENT,
        payload: LevelSoundEvent::actor_sound(
            SOUND_GROWL,
            position,
            "minecraft:ender_dragon",
            dragon_uuid.unwrap_or(-1),
            false,
        )
        .encode(),
    }
}

/// Portail de sortie sans la case de l'œuf : BDS ne touche pas à l'œuf quand il éteint ou rallume le portail.
fn portal_without_egg(location: [i32; 3], active: bool) -> Vec<([i32; 3], u32)> {
    let egg = end_podium::dragon_egg_position(location);
    end_podium::exit_portal_blocks(location, active)
        .into_iter()
        .filter(|(p, _)| *p != egg)
        .collect()
}

/// Pose `blocks` dans l'ordre et renvoie les cases dont le bloc final diffère du bloc de départ.
fn place_net(end: &mut ChunkCache, blocks: &[([i32; 3], u32)]) -> Vec<([i32; 3], u32)> {
    let mut before = std::collections::HashMap::new();
    for &(p, block) in blocks {
        before
            .entry(p)
            .or_insert_with(|| end.get_block(p[0], p[1], p[2]));
        end.set_block(p[0], p[1], p[2], block);
    }
    let mut changed: Vec<([i32; 3], u32)> = before
        .into_iter()
        .filter_map(|(p, old)| {
            let new = end.get_block(p[0], p[1], p[2]);
            (new != old).then_some((p, new))
        })
        .collect();
    changed.sort_by_key(|&(p, _)| (p[1], p[0], p[2]));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    const SEED: u64 = 4_817_747_595_384_169_343;

    fn end_cache() -> ChunkCache {
        ChunkCache::with_shared_storage(None, SEED, "flat", 2)
    }

    #[test]
    fn no_spike_crystal_without_mob_spawning() {
        let mut m = DragonFightManager::load(None, SEED, Arc::new(Mutex::new(end_cache())));
        let mut end = end_cache();
        let effects = m.tick(true, None, &mut end, SEED, false);
        assert!(!effects
            .iter()
            .any(|e| matches!(e, DragonFightEffect::SpawnCrystal { .. })));
        assert!(effects.contains(&DragonFightEffect::SpawnDragon {
            position: DRAGON_SPAWN
        }));
        assert_eq!(m.data().destroyed_crystals.len(), 10);
        let later = m.tick(true, None, &mut end, SEED, true);
        assert!(!later
            .iter()
            .any(|e| matches!(e, DragonFightEffect::SpawnCrystal { .. })));
    }

    fn started() -> (DragonFightManager, ChunkCache) {
        let mut m = DragonFightManager::load(None, SEED, Arc::new(Mutex::new(end_cache())));
        let mut end = end_cache();
        let effects = m.tick(true, None, &mut end, SEED, true);
        let crystals = effects
            .iter()
            .filter(|e| matches!(e, DragonFightEffect::SpawnCrystal { .. }))
            .count();
        assert_eq!(crystals, 10);
        assert!(effects.contains(&DragonFightEffect::SpawnDragon {
            position: DRAGON_SPAWN
        }));
        m.on_dragon_spawned(1000, -1000);
        for (i, e) in effects.iter().enumerate() {
            if let DragonFightEffect::SpawnCrystal(crystal) = e {
                m.on_crystal_spawned(2000 + i as u64, *crystal);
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
            .flat_map(|_| m.tick(true, Some(near), &mut end, SEED, true))
            .filter(|e| matches!(e, DragonFightEffect::HealDragon { .. }))
            .count();
        assert_eq!(heals, 1);
        let far = (0..10)
            .flat_map(|_| m.tick(true, Some([0.0, 300.0, 0.0]), &mut end, SEED, true))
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
        m.tick(true, Some(beside), &mut end, SEED, true);
        assert!(m.is_healing_crystal(target.runtime_id));
        let other = m.crystals()[5].runtime_id;
        assert!(!m.is_healing_crystal(other));
        m.on_crystal_destroyed(target.runtime_id);
        assert!(!m.is_healing_crystal(target.runtime_id));
        m.tick(true, Some([0.0, 300.0, 0.0]), &mut end, SEED, true);
        assert!(!m.is_healing_crystal(other));
    }

    #[test]
    fn destroyed_crystal_stays_destroyed() {
        let (mut m, _) = started();
        let id = m.crystals()[3].runtime_id;
        let spike = m.on_crystal_destroyed(id).unwrap().spike.unwrap();
        assert!(!m.is_crystal(id));
        assert_eq!(m.data().destroyed_crystals, vec![spike]);
    }

    /// Combat terminé, puis un cristal posé à chacun des `sides` bords du portail (est, ouest, sud, nord).
    fn killed_with_crystals(sides: usize) -> (DragonFightManager, ChunkCache, [i32; 3]) {
        let (mut m, mut end) = started();
        let location = m.data().exit_portal_location.unwrap();
        m.on_dragon_died(&mut end);
        let [x, y, z] = location.map(|v| v as f32);
        let sides_at = [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)];
        for (i, (dx, dz)) in sides_at.into_iter().take(sides).enumerate() {
            m.place_crystal(3000 + i as u64, [x + dx + 0.5, y + 1.0, z + dz + 0.5], 2);
        }
        (m, end, location)
    }

    #[test]
    fn respawn_needs_the_four_crystals() {
        let (mut m, mut end, _) = killed_with_crystals(3);
        m.tick(true, None, &mut end, SEED, true);
        assert!(!m.is_respawning());
        let (mut m, mut end, location) = killed_with_crystals(4);
        m.tick(true, None, &mut end, SEED, true);
        assert!(m.is_respawning());
        // Portail éteint, œuf gardé (BDS).
        let [x, y, z] = location;
        assert_eq!(end.get_block(x + 1, y, z), BLOCKS.air);
        let egg = end_podium::dragon_egg_position(location);
        assert_eq!(
            end.get_block(egg[0], egg[1], egg[2]),
            BLOCKS.get("minecraft:dragon_egg")
        );
    }

    #[test]
    fn respawn_timeline_matches_bds() {
        // Relevé BDS 1.26.66.1 : le dragon apparaît 30,16 s (603 ticks) après la pose du quatrième cristal, le
        // premier pilier est refait 7,01 s (140 ticks) après, puis un pilier toutes les 40 ticks ; 33 grognements.
        let (mut m, mut end, _) = killed_with_crystals(4);
        let mut growls = 0;
        let mut rebuilt = Vec::new();
        let mut dragon = None;
        for t in 0..700 {
            for effect in m.tick(true, None, &mut end, SEED, true) {
                match effect {
                    DragonFightEffect::Packet { .. } => growls += 1,
                    DragonFightEffect::Explode { power, .. } if power == SPIKE_EXPLOSION_POWER => {
                        rebuilt.push(t)
                    }
                    DragonFightEffect::SpawnDragon { .. } => dragon = Some(t),
                    DragonFightEffect::SpawnCrystal(c) => m.on_crystal_spawned(4000 + t, c),
                    _ => {}
                }
            }
        }
        assert_eq!(dragon, Some(603));
        assert_eq!(rebuilt, (0..10).map(|k| 141 + 40 * k).collect::<Vec<_>>());
        assert_eq!(growls, 33);
        assert!(!m.is_respawning() && !m.data().dragon_killed);
        // Les dix piliers ont un cristal destructible, sans rayon, et les quatre cristaux posés ont sauté.
        let spikes: Vec<&Crystal> = m.crystals().iter().filter(|c| c.spike.is_some()).collect();
        assert_eq!(spikes.len(), 10);
        assert!(spikes
            .iter()
            .all(|c| !c.invulnerable && c.beam_target.is_none()));
        assert_eq!(m.crystals().len(), 10);
        assert!(m.data().destroyed_crystals.is_empty());
    }

    #[test]
    fn destroying_a_respawn_crystal_aborts() {
        let (mut m, mut end, location) = killed_with_crystals(4);
        for _ in 0..200 {
            for effect in m.tick(true, None, &mut end, SEED, true) {
                if let DragonFightEffect::SpawnCrystal(c) = effect {
                    m.on_crystal_spawned(5000, c);
                }
            }
        }
        // Le pilier refait pendant la réapparition ne se casse pas.
        assert!(m.on_crystal_destroyed(5000).is_none());
        assert!(m.on_crystal_destroyed(3001).is_some());
        assert!(!m.is_respawning());
        // Portail rallumé tout de suite, avant l'explosion du cristal (BDS 1.26.66.1).
        let pending = m.take_pending();
        assert!(matches!(pending[0], DragonFightEffect::Blocks(_)));
        let [x, y, z] = location;
        assert_eq!(
            m.end_world().lock().unwrap().get_block(x + 1, y, z),
            BLOCKS.get("minecraft:end_portal")
        );
        assert!(m.on_crystal_destroyed(5000).is_some());
    }

    #[test]
    fn crystal_explosion_chains_nearby_crystals() {
        let (mut m, _end, _) = killed_with_crystals(4);
        // Les quatre cristaux posés autour du portail sont à moins de 12 blocs les uns des autres.
        let first = m.on_crystal_destroyed(3000).unwrap();
        m.on_crystal_explosion(first.position, CRYSTAL_EXPLOSION_POWER, first.dimension);
        let mut end = end_cache();
        let chained: Vec<u64> = m
            .tick(true, None, &mut end, SEED, true)
            .into_iter()
            .filter_map(|e| match e {
                DragonFightEffect::DestroyCrystal { runtime_id } => Some(runtime_id),
                _ => None,
            })
            .collect();
        assert_eq!(chained, [3001, 3002, 3003]);
    }

    #[test]
    fn placed_crystals_and_dragon_uuid_are_saved() {
        let (m, _end, _) = killed_with_crystals(4);
        assert_eq!(m.data().placed_crystals.len(), 4);
        assert_eq!(m.data().dragon_uuid, Some(-1000));
        let json = serde_json::to_string(m.data()).unwrap();
        assert!(json.contains("\"DragonUUID\":-1000"));
        let back: DragonFightData = serde_json::from_str(&json).unwrap();
        assert_eq!(back.placed_crystals, m.data().placed_crystals);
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
