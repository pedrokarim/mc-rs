//! Générateur d'épreuve (`trial_spawner`) des chambres d'épreuve. Comportement relevé sur BDS 1.26.70.3 (suite
//! `chambres-epreuve`), dans l'ordre de Java (`TrialSpawner`, `TrialSpawnerState`, `TrialSpawnerData`) quand la
//! mesure le confirme. États (`trial_spawner_state`) :
//!
//! 0. inactif : sans mob à faire apparaître ; un œuf d'apparition lui en donne un ;
//! 1. en attente : il cherche les joueurs à 14 blocs, hors créatif et spectateur, en vue du centre du bloc, toutes
//!    les 20 ticks ; un joueur trouvé donne l'événement 3611 (donnée : nombre de joueurs inscrits) ;
//! 2. actif : premier mob 40 ticks après l'activation, puis toutes les `ticks_between_spawn` ticks tant que le
//!    nombre de mobs en vie reste sous la limite ; l'événement 3612 part à la position du mob et à celle du
//!    générateur un tick avant l'apparition ;
//! 3. tous les mobs du cycle morts : volets ouverts (`trial_spawner.open_shutter`), recharge comptée ;
//! 4. 40 ticks plus tard, éjection : un tirage de la table choisie par joueur inscrit, toutes les 30 ticks à partir
//!    du 60e, l'événement 3613 un tick avant ;
//! 5. recharge (`target_cooldown_length`, 36 000 ticks), volets fermés ; à la fin, retour à l'attente.
//!
//! La tuile sauvegardée garde les clés de BDS ; la tuile réseau n'a que `spawn_data`.

pub mod config;
pub mod mobs;

use mc_rs_nbt::{NbtCompound, NbtTag};
use rand::Rng;

use self::config::{Config, Potential};
use super::behavior::{Behavior, InteractContext, ItemChange};
use super::state;
use super::world::{BlockWorld, EntityRequest, Omen};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use mc_rs_proto::packets::player::ItemStack;

const STATE: &str = "trial_spawner_state";

const INACTIVE: i32 = 0;
const WAITING_FOR_PLAYERS: i32 = 1;
const ACTIVE: i32 = 2;
const WAITING_FOR_REWARD: i32 = 3;
const EJECTING_REWARD: i32 = 4;
const COOLDOWN: i32 = 5;

/// Événements de niveau (gophertunnel `LevelEventAnimationTrialSpawner*`).
const EVENT_DETECT: i32 = 3611;
const EVENT_SPAWN: i32 = 3612;
const EVENT_EJECT: i32 = 3613;
/// Players detected by an ominous spawner (data: registered players).
const EVENT_DETECT_OMINOUS: i32 = 3615;
/// Spawner turning ominous.
const EVENT_BECOME_OMINOUS: i32 = 3616;

/// Portée de détection écrite dans la tuile (`required_player_range`).
const PLAYER_RANGE: i32 = 14;
/// Délai entre la détection et le premier mob (Java `tryDetectPlayers`).
const FIRST_SPAWN_DELAY: u64 = 40;
/// Ouverture des volets à l'éjection, puis un tirage toutes les 30 ticks à partir du 60e (relevés de BDS).
const OPEN_DELAY: u64 = 40;
const FIRST_EJECTION: u64 = 60;
const EJECTION_PERIOD: u64 = 30;
/// Distance au-delà de laquelle un mob n'est plus suivi (Java `MAX_MOB_TRACKING_DISTANCE`).
const MOB_TRACKING_DISTANCE: f32 = 47.0;
/// First ominous item spawner attempt after the switch, then one every 20 ticks (BDS 1.26.70.3).
const ITEM_SPAWNER_DELAY: u64 = 28;
const ITEM_SPAWNER_RETRY: u64 = 20;
/// Player box height (Java `Player.STANDING_DIMENSIONS`).
const PLAYER_HEIGHT: f32 = 1.8;

pub fn is_trial_spawner(id: u32) -> bool {
    state::short_name(id) == "trial_spawner"
}

/// Changement décidé, appliqué au tick suivant : BDS envoie son événement un tick avant.
#[derive(Debug, Clone)]
enum Action {
    State(i32),
    Spawn {
        entity: String,
        position: [f32; 3],
        baby: bool,
    },
    Eject,
    /// Ominous item spawner above a target (Java `TrialSpawner.spawnOminousOminousItemSpawner`).
    ItemSpawner {
        position: [f32; 3],
        item: ItemStack,
    },
    /// Turning ominous (Java `TrialSpawner.applyOminous`): `activate` when the detection also activates a waiting
    /// spawner, the mobs of the cycle are removed with their feet.
    BecomeOminous {
        activate: bool,
        mobs: Vec<(i64, [f32; 3])>,
    },
}

/// What BDS keeps in memory without saving it.
#[derive(Debug, Clone, Default)]
pub struct Runtime {
    /// Changes decided on a tick, applied on the tick they name.
    pending: Vec<(u64, Action)>,
    /// An ominous item spawner already came out during this active phase.
    item_spawner_done: bool,
}

/// Tuile neuve, aux clés que BDS sauvegarde.
pub fn new_tile(pos: [i32; 3]) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::TrialSpawner, pos);
    let t = &mut be.extra_nbt;
    t.insert("BlockEntityVersion".into(), NbtTag::Int(0));
    t.insert("cooldown_end_at".into(), NbtTag::Long(0));
    t.insert("current_mobs".into(), NbtTag::List(Vec::new()));
    t.insert("next_mob_spawns_at".into(), NbtTag::Long(0));
    t.insert("registered_players".into(), NbtTag::List(Vec::new()));
    t.insert("required_player_range".into(), NbtTag::Int(PLAYER_RANGE));
    t.insert("total_mobs_spawned".into(), NbtTag::Int(0));
    be
}

/// Tuile réseau : `spawn_data` seul, ou un compound vide (BDS 1.26.70.3).
pub fn network_compound(be: &BlockEntity) -> NbtCompound {
    let mut c = NbtCompound::new();
    if let Some(data @ NbtTag::Compound(_)) = be.extra_nbt.get("spawn_data") {
        c.insert("spawn_data".into(), data.clone());
    }
    c
}

fn long(be: &BlockEntity, key: &str) -> i64 {
    match be.extra_nbt.get(key) {
        Some(NbtTag::Long(v)) => *v,
        _ => 0,
    }
}

fn set_long(be: &mut BlockEntity, key: &str, v: u64) {
    be.extra_nbt.insert(key.into(), NbtTag::Long(v as i64));
}

fn int(be: &BlockEntity, key: &str) -> i32 {
    match be.extra_nbt.get(key) {
        Some(NbtTag::Int(v)) => *v,
        _ => 0,
    }
}

/// Liste `[{uuid: long}]` (`current_mobs`, `registered_players`).
fn uuids(be: &BlockEntity, key: &str) -> Vec<i64> {
    match be.extra_nbt.get(key) {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                NbtTag::Compound(c) => match c.get("uuid") {
                    Some(NbtTag::Long(v)) => Some(*v),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn set_uuids(be: &mut BlockEntity, key: &str, ids: &[i64]) {
    let list = ids
        .iter()
        .map(|&id| {
            let mut c = NbtCompound::new();
            c.insert("uuid".into(), NbtTag::Long(id));
            NbtTag::Compound(c)
        })
        .collect();
    be.extra_nbt.insert(key.into(), NbtTag::List(list));
}

/// Configuration du mode courant du bloc.
fn config(be: &BlockEntity, ominous: bool) -> Option<Config> {
    let key = if ominous {
        "ominous_config"
    } else {
        "normal_config"
    };
    Config::from_tag(be.extra_nbt.get(key)?)
}

/// Mob de `spawn_data` (`TypeId`).
fn spawn_data(be: &BlockEntity) -> Option<String> {
    match be.extra_nbt.get("spawn_data") {
        Some(NbtTag::Compound(c)) => match c.get("TypeId") {
            Some(NbtTag::String(id)) if !id.is_empty() => Some(id.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn set_spawn_data(be: &mut BlockEntity, entity: &str) {
    let mut c = NbtCompound::new();
    c.insert("TypeId".into(), NbtTag::String(entity.into()));
    c.insert("Weight".into(), NbtTag::Int(1));
    be.extra_nbt
        .insert("spawn_data".into(), NbtTag::Compound(c));
}

/// Tirage pondéré (Java `SimpleWeightedRandomList.getRandom`).
fn weighted<'a, T>(entries: &'a [(T, i32)], rng: &mut impl Rng) -> Option<&'a T> {
    let total: i32 = entries.iter().map(|e| e.1.max(0)).sum();
    if total <= 0 {
        return None;
    }
    let mut roll = rng.gen_range(0..total);
    for (value, weight) in entries {
        roll -= weight.max(&0);
        if roll < 0 {
            return Some(value);
        }
    }
    None
}

fn pick_potential(config: &Config, rng: &mut impl Rng) -> Option<Potential> {
    let entries: Vec<(Potential, i32)> = config
        .spawn_potentials
        .iter()
        .map(|p| (p.clone(), p.weight))
        .collect();
    weighted(&entries, rng).cloned()
}

/// Tuile du générateur de `pos`, créée si le bloc en est un et qu'elle manque.
fn tile<'a>(w: &'a mut BlockWorld, pos: [i32; 3]) -> Option<&'a mut BlockEntity> {
    if !is_trial_spawner(w.get(pos)) {
        return None;
    }
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::TrialSpawner)
    {
        w.set_block_entity(new_tile(pos));
    }
    let be = w.block_entity_mut(pos)?;
    if be.trial_spawner.is_none() {
        be.trial_spawner = Some(Box::default());
    }
    Some(be)
}

/// Générateur posé ou retiré : tuile neuve pour un générateur, retirée quand il part (`updater::state_changes`).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    let id = w.get(pos);
    if is_trial_spawner(id) {
        tile(w, pos);
    } else if is_trial_spawner(old)
        && w.block_entity(pos)
            .is_some_and(|be| be.kind == BlockEntityKind::TrialSpawner)
    {
        w.remove_block_entity(pos);
    }
}

/// Tick de détection : Java cherche les joueurs quand `(BlockPos.asLong() + temps) % 20 == 0`.
fn detection_tick(pos: [i32; 3], now: u64) -> bool {
    let packed = ((pos[0] as i64 & 0x3FF_FFFF) << 38)
        | ((pos[2] as i64 & 0x3FF_FFFF) << 12)
        | (pos[1] as i64 & 0xFFF);
    packed.wrapping_add(now as i64).rem_euclid(20) == 0
}

/// Joueurs détectés (Java `PlayerDetector.NO_CREATIVE_PLAYERS`) : hors créatif et spectateur, bloc des pieds à moins
/// de 14 blocs du générateur, yeux en vue du centre du bloc.
fn detect(w: &mut BlockWorld, pos: [i32; 3], range: i32) -> Vec<(i64, Option<Omen>)> {
    let players = w.cache.block_updates.players.clone();
    let center = super::world::center(pos);
    players
        .iter()
        .filter(|p| !p.creative && !p.spectator)
        .filter(|p| {
            let feet = [
                p.eyes[0].floor() as i32,
                (p.eyes[1] - crate::player::EYE_HEIGHT).floor() as i32,
                p.eyes[2].floor() as i32,
            ];
            let d: i64 = (0..3).map(|i| ((feet[i] - pos[i]) as i64).pow(2)).sum();
            (d as f64) < (range as f64).powi(2)
        })
        .filter(|p| crate::projectile::ray::line_of_sight(w.cache, center, p.eyes, Some(pos)))
        .map(|p| (p.unique_id, p.omen))
        .collect()
}

/// Feet of a tracked mob, from the entity boxes of the tick.
fn mob_feet(w: &BlockWorld, unique_id: i64) -> Option<[f32; 3]> {
    let e = w
        .cache
        .block_updates
        .redstone
        .entities
        .iter()
        .find(|e| e.unique_id == Some(unique_id))?;
    Some([
        (e.min[0] + e.max[0]) / 2.0,
        e.min[1],
        (e.min[2] + e.max[2]) / 2.0,
    ])
}

/// Mob encore suivi : vivant dans la dimension et à moins de 47 blocs (Java `shouldMobBeUntracked`).
fn alive_mobs(w: &BlockWorld, pos: [i32; 3], tracked: &[i64]) -> Vec<i64> {
    let center = super::world::center(pos);
    tracked
        .iter()
        .copied()
        .filter(|id| {
            w.cache.block_updates.redstone.entities.iter().any(|e| {
                e.unique_id == Some(*id) && {
                    let d: f32 = (0..3).map(|i| (e.min[i] - center[i]).powi(2)).sum();
                    d <= MOB_TRACKING_DISTANCE * MOB_TRACKING_DISTANCE
                }
            })
        })
        .collect()
}

/// Position d'apparition (Java `TrialSpawner.spawnMob`) : dans `spawn_range` autour du centre, de y − 1 à y + 1,
/// sans collision pour la boîte du mob et en vue du centre du générateur. `None` : nouvel essai au tick suivant.
fn spawn_position(
    w: &mut BlockWorld,
    pos: [i32; 3],
    entity: &str,
    range: i32,
    rng: &mut impl Rng,
) -> Option<[f32; 3]> {
    let x = pos[0] as f64 + (rng.gen::<f64>() - rng.gen::<f64>()) * range as f64 + 0.5;
    let y = (pos[1] + rng.gen_range(0..3) - 1) as f64;
    let z = pos[2] as f64 + (rng.gen::<f64>() - rng.gen::<f64>()) * range as f64 + 0.5;
    let (width, height) = crate::mob_entities::MobKind::parse(entity)?.size();
    let half = width as f64 / 2.0;
    let min = [x - half, y, z - half];
    let max = [x + half, y + height as f64, z + half];
    for bx in min[0].floor() as i32..=max[0].floor() as i32 {
        for by in min[1].floor() as i32..=max[1].floor() as i32 {
            for bz in min[2].floor() as i32..=max[2].floor() as i32 {
                if !w.is_loaded([bx, by, bz]) {
                    return None;
                }
                let block = w.get([bx, by, bz]);
                let origin = [bx as f64, by as f64, bz as f64];
                let blocked = crate::projectile::ray::collision_boxes(block)
                    .iter()
                    .any(|b| {
                        (0..3)
                            .all(|i| origin[i] + b.min[i] < max[i] && origin[i] + b.max[i] > min[i])
                    });
                if blocked {
                    return None;
                }
            }
        }
    }
    let position = [x as f32, y as f32, z as f32];
    let center = super::world::center(pos);
    crate::projectile::ray::line_of_sight(w.cache, center, position, Some(pos)).then_some(position)
}

fn set_state(w: &mut BlockWorld, pos: [i32; 3], id: u32, state: i32) {
    let new_id = state::with_int(id, STATE, state).unwrap_or(id);
    w.set(pos, new_id);
    w.send_block_entity(pos);
}

/// Générateurs des chunks actifs, un tick de jeu.
pub fn tick(cache: &mut crate::world::chunk_cache::ChunkCache, chunks: &[(i32, i32)]) {
    for pos in cache.block_entity_positions(chunks, &[BlockEntityKind::TrialSpawner]) {
        let mut w = BlockWorld::new(cache);
        tick_one(&mut w, pos);
    }
}

fn tick_one(w: &mut BlockWorld, pos: [i32; 3]) {
    let id = w.get(pos);
    let Some(current) = state::get_int(id, STATE) else {
        w.remove_block_entity(pos);
        return;
    };
    let ominous = state::get_bool(id, "ominous").unwrap_or(false);
    let now = w.now_tick();
    let mut rng = rand::thread_rng();
    let Some(be) = tile(w, pos) else {
        return;
    };
    let tracked = uuids(be, "current_mobs");
    let pending: Vec<Action> = match be.trial_spawner.as_deref_mut() {
        Some(r) => {
            let (due, later) = std::mem::take(&mut r.pending)
                .into_iter()
                .partition(|(at, _)| now >= *at);
            r.pending = later;
            due.into_iter().map(|(_, action)| action).collect()
        }
        None => Vec::new(),
    };
    let alive = alive_mobs(w, pos, &tracked);
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    if alive.len() != tracked.len() {
        set_uuids(be, "current_mobs", &alive);
    }
    let cfg = config(be, ominous);
    if !pending.is_empty() {
        for action in pending {
            let id = w.get(pos);
            apply(w, pos, id, action, cfg.as_ref(), &mut rng);
        }
        return;
    }
    if be
        .trial_spawner
        .as_deref()
        .is_some_and(|r| !r.pending.is_empty())
    {
        return;
    }
    let has_mob =
        spawn_data(be).is_some() || cfg.as_ref().is_some_and(|c| !c.spawn_potentials.is_empty());
    let rules = w.rules().clone();
    let can_spawn = rules.difficulty != 0 && rules.do_mob_spawning;
    match current {
        INACTIVE => {
            if has_mob {
                schedule(w, pos, now + 1, Action::State(WAITING_FOR_PLAYERS));
            }
        }
        WAITING_FOR_PLAYERS | ACTIVE => {
            if !has_mob {
                set_state(w, pos, id, INACTIVE);
                return;
            }
            if !can_spawn {
                if current == ACTIVE {
                    if let Some(be) = w.block_entity_mut(pos) {
                        be.extra_nbt
                            .insert("total_mobs_spawned".into(), NbtTag::Int(0));
                        set_long(be, "next_mob_spawns_at", 0);
                    }
                    set_state(w, pos, id, WAITING_FOR_PLAYERS);
                }
                return;
            }
            let detected = if detection_tick(pos, now) {
                let range = w.block_entity(pos).map_or(PLAYER_RANGE, |be| {
                    match int(be, "required_player_range") {
                        0 => PLAYER_RANGE,
                        r => r,
                    }
                });
                detect(w, pos, range)
            } else {
                Vec::new()
            };
            let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
            // Java `TrialSpawnerData.tryDetectPlayers`: a detected player with an omen turns the spawner ominous
            // first (trial omen before bad omen), then the new players register.
            let omen_player = if ominous {
                None
            } else {
                detected
                    .iter()
                    .find(|(_, omen)| *omen == Some(Omen::Trial))
                    .or_else(|| {
                        detected
                            .iter()
                            .find(|(_, omen)| matches!(omen, Some(Omen::Bad { .. })))
                    })
                    .copied()
            };
            let became_ominous = omen_player.is_some();
            let mut removed_mobs = Vec::new();
            if let Some((player, omen)) = omen_player {
                if let Some(Omen::Bad { amplifier }) = omen {
                    w.spawn(EntityRequest::TrialOmen {
                        player,
                        duration: 18_000 * (amplifier as i32 + 1),
                    });
                }
                w.level_event(EVENT_BECOME_OMINOUS, corner, 0);
                for mob in alive.iter().copied() {
                    if let Some(feet) = mob_feet(w, mob) {
                        w.level_event(EVENT_SPAWN, feet, 0);
                        removed_mobs.push((mob, feet));
                    }
                }
                let ominous_cfg = w.block_entity(pos).and_then(|be| config(be, true));
                let ticks = ominous_cfg.as_ref().map_or(20, |c| c.ticks_between_spawn) as u64;
                let picked = ominous_cfg
                    .as_ref()
                    .and_then(|c| pick_potential(c, &mut rng));
                if let Some(be) = w.block_entity_mut(pos) {
                    // Java `TrialSpawnerData.resetAfterBecomingOminous`.
                    be.extra_nbt
                        .insert("total_mobs_spawned".into(), NbtTag::Int(0));
                    set_uuids(be, "current_mobs", &[]);
                    set_long(be, "next_mob_spawns_at", now + ticks);
                    set_long(be, "cooldown_end_at", now + ITEM_SPAWNER_DELAY);
                    if let Some(r) = be.trial_spawner.as_deref_mut() {
                        r.item_spawner_done = false;
                    }
                    if let Some(p) = picked {
                        set_spawn_data(be, &p.entity);
                    }
                }
            }
            let Some(be) = w.block_entity_mut(pos) else {
                return;
            };
            let mut registered = uuids(be, "registered_players");
            let before = registered.len();
            for (player, _) in detected {
                if !registered.contains(&player) {
                    registered.push(player);
                }
            }
            let new_players = registered.len() > before;
            if new_players {
                set_uuids(be, "registered_players", &registered);
                let next =
                    (long(be, "next_mob_spawns_at").max(0) as u64).max(now + FIRST_SPAWN_DELAY);
                set_long(be, "next_mob_spawns_at", next);
                let event = if ominous || became_ominous {
                    EVENT_DETECT_OMINOUS
                } else {
                    EVENT_DETECT
                };
                w.level_event(event, corner, registered.len() as i32);
            }
            if became_ominous {
                schedule(
                    w,
                    pos,
                    now + 1,
                    Action::BecomeOminous {
                        activate: current == WAITING_FOR_PLAYERS,
                        mobs: removed_mobs,
                    },
                );
                return;
            }
            if new_players {
                if current == WAITING_FOR_PLAYERS {
                    schedule(w, pos, now + 1, Action::State(ACTIVE));
                }
                return;
            }
            if current == ACTIVE {
                active(w, pos, id, ominous, cfg.as_ref(), now, &mut rng);
            }
        }
        WAITING_FOR_REWARD => {
            let Some(cfg) = cfg else { return };
            let Some(be) = w.block_entity(pos) else {
                return;
            };
            let start = long(be, "cooldown_end_at") - cfg.target_cooldown_length as i64;
            if now as i64 >= start + OPEN_DELAY as i64 {
                set_state(w, pos, id, EJECTING_REWARD);
            }
        }
        EJECTING_REWARD => {
            let Some(cfg) = cfg else { return };
            let Some(be) = w.block_entity_mut(pos) else {
                return;
            };
            let start = long(be, "cooldown_end_at") - cfg.target_cooldown_length as i64;
            let elapsed = now as i64 - start;
            let players = uuids(be, "registered_players");
            let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
            if !players.is_empty() {
                if elapsed + 1 >= FIRST_EJECTION as i64
                    && (elapsed + 1) % EJECTION_PERIOD as i64 == 0
                {
                    if !matches!(
                        be.extra_nbt.get("selected_loot_table"),
                        Some(NbtTag::String(_))
                    ) {
                        if let Some(table) = weighted(&cfg.loot_tables_to_eject, &mut rng) {
                            be.extra_nbt.insert(
                                "selected_loot_table".into(),
                                NbtTag::String(table.clone()),
                            );
                        }
                    }
                    w.level_event(EVENT_EJECT, corner, 0);
                    schedule(w, pos, now + 1, Action::Eject);
                }
            } else if elapsed >= FIRST_EJECTION as i64 && elapsed % EJECTION_PERIOD as i64 == 0 {
                set_state(w, pos, id, COOLDOWN);
                w.world_sound("trial_spawner.close_shutter", corner);
            }
        }
        COOLDOWN => {
            let Some(be) = w.block_entity_mut(pos) else {
                return;
            };
            // shortcut: un joueur nouveau pendant la recharge ne relance pas le générateur (seul le joueur du cycle a
            // été relevé sur BDS), à relever par un harnais à deux joueurs.
            if now as i64 >= long(be, "cooldown_end_at") {
                be.extra_nbt
                    .insert("total_mobs_spawned".into(), NbtTag::Int(0));
                set_long(be, "next_mob_spawns_at", 0);
                set_uuids(be, "registered_players", &[]);
                be.extra_nbt.remove("selected_loot_table");
                // Java `TrialSpawner.removeOminous` at the end of the cooldown.
                // shortcut: end of an ominous cooldown taken from Java, not measured (36,000 ticks), to measure with a
                // harness that shortens target_cooldown_length once the bench can write a tile.
                let id = state::with_bool(id, "ominous", false).unwrap_or(id);
                set_state(w, pos, id, WAITING_FOR_PLAYERS);
            }
        }
        _ => {}
    }
}

fn schedule(w: &mut BlockWorld, pos: [i32; 3], at: u64, action: Action) {
    if let Some(r) = w
        .block_entity_mut(pos)
        .and_then(|be| be.trial_spawner.as_deref_mut())
    {
        r.pending.push((at, action));
    }
}

/// État actif (Java `TrialSpawnerState.ACTIVE`).
fn active(
    w: &mut BlockWorld,
    pos: [i32; 3],
    id: u32,
    ominous: bool,
    cfg: Option<&Config>,
    now: u64,
    rng: &mut impl Rng,
) {
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    let fallback = Config::base(Vec::new());
    let cfg = cfg.unwrap_or(&fallback);
    let registered = uuids(be, "registered_players");
    let additional = registered.len().saturating_sub(1);
    let spawned = int(be, "total_mobs_spawned").max(0) as u32;
    let current = uuids(be, "current_mobs");
    let item_due = ominous
        && now as i64 >= long(be, "cooldown_end_at")
        && !be
            .trial_spawner
            .as_deref()
            .is_some_and(|r| r.item_spawner_done);
    if item_due {
        set_long(be, "cooldown_end_at", now + ITEM_SPAWNER_RETRY);
        let table = cfg.items_to_drop_when_ominous.clone();
        try_item_spawner(w, pos, &registered, &current, &table, now, rng);
    }
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    if spawned >= cfg.target_total(additional) {
        if current.is_empty() {
            set_long(
                be,
                "cooldown_end_at",
                now + cfg.target_cooldown_length as u64,
            );
            set_state(w, pos, id, WAITING_FOR_REWARD);
            w.world_sound(
                "trial_spawner.open_shutter",
                [pos[0] as f32, pos[1] as f32, pos[2] as f32],
            );
        }
        return;
    }
    let next = long(be, "next_mob_spawns_at").max(0) as u64;
    if now < next || current.len() >= cfg.target_simultaneous(additional) {
        return;
    }
    let baby = cfg.spawn_potentials.first().is_some_and(|p| p.baby);
    let entity = match spawn_data(be) {
        Some(entity) => entity,
        None => match pick_potential(cfg, rng) {
            Some(p) => p.entity,
            None => return,
        },
    };
    let Some(position) = spawn_position(w, pos, &entity, cfg.spawn_range, rng) else {
        return;
    };
    w.level_event(EVENT_SPAWN, position, ominous as i32);
    w.level_event(
        EVENT_SPAWN,
        [pos[0] as f32, pos[1] as f32, pos[2] as f32],
        ominous as i32,
    );
    schedule(
        w,
        pos,
        now + 1,
        Action::Spawn {
            entity,
            position,
            baby,
        },
    );
}

/// Ominous item spawner attempt. Measured on BDS 1.26.70.3 (`chambres-epreuve`): the first one comes 28, 68 or
/// 128 ticks after the spawner turned ominous, on a 20-tick slot; it stands on the x and z of a player or a mob of
/// the spawner, 2.72 or 4.72 blocks above its head. The target is a mob or a player with even odds and the attempt
/// fails when the chosen side has nobody in range (Java `selectEntityToSpawnItemAbove`).
// shortcut: one item spawner per active phase; BDS made the next one 160 ticks later in one capture, 2,080 in
// another, none in 8,000 in a third, and the rule is not known; to read in bedrock_server.exe.
fn try_item_spawner(
    w: &mut BlockWorld,
    pos: [i32; 3],
    registered: &[i64],
    mobs: &[i64],
    table: &str,
    now: u64,
    rng: &mut impl Rng,
) {
    let center = super::world::center(pos);
    let range =
        w.block_entity(pos)
            .map_or(PLAYER_RANGE, |be| match int(be, "required_player_range") {
                0 => PLAYER_RANGE,
                r => r,
            }) as f32;
    let in_range = |feet: [f32; 3]| {
        (0..3).map(|i| (feet[i] - center[i]).powi(2)).sum::<f32>() <= range * range
    };
    // Feet and height of each candidate.
    let targets: Vec<([f32; 3], f32)> = if rng.gen::<bool>() {
        mobs.iter()
            .filter_map(|&id| {
                let e = w
                    .cache
                    .block_updates
                    .redstone
                    .entities
                    .iter()
                    .find(|e| e.unique_id == Some(id))?;
                let feet = [
                    (e.min[0] + e.max[0]) / 2.0,
                    e.min[1],
                    (e.min[2] + e.max[2]) / 2.0,
                ];
                Some((feet, e.max[1] - e.min[1]))
            })
            .filter(|(feet, _)| in_range(*feet))
            .collect()
    } else {
        w.cache
            .block_updates
            .players
            .iter()
            .filter(|p| registered.contains(&p.unique_id) && !p.creative && !p.spectator)
            .map(|p| {
                let feet = [p.eyes[0], p.eyes[1] - crate::player::EYE_HEIGHT, p.eyes[2]];
                (feet, PLAYER_HEIGHT)
            })
            .filter(|(feet, _)| in_range(*feet))
            .collect()
    };
    let Some(&(feet, height)) = targets.get(rng.gen_range(0..targets.len().max(1))) else {
        return;
    };
    // shortcut: height above the head fitted on six BDS samples (2.72 or 4.72 blocks), to refine with more captures.
    let lift = 2.72 + 2.0 * rng.gen_range(0..2) as f32;
    let position = [feet[0], feet[1] + height + lift, feet[2]];
    let block = position.map(|v| v.floor() as i32);
    if !w.is_loaded(block)
        || !crate::projectile::ray::collision_boxes(w.get(block)).is_empty()
        || !crate::projectile::ray::line_of_sight(
            w.cache,
            [feet[0], feet[1] + height, feet[2]],
            position,
            None,
        )
    {
        return;
    }
    // Java `TrialSpawnerData.getDispensingItems(...).getRandomValue`: one of the items the table gives.
    let ctx = crate::loot_table::LootContext::default();
    let items = crate::loot_table::roll_items(table, &ctx, rng);
    if items.is_empty() {
        return;
    }
    let item = items[rng.gen_range(0..items.len())].clone();
    if let Some(r) = w
        .block_entity_mut(pos)
        .and_then(|be| be.trial_spawner.as_deref_mut())
    {
        r.item_spawner_done = true;
    }
    w.level_event(
        EVENT_SPAWN,
        [pos[0] as f32, pos[1] as f32, pos[2] as f32],
        1,
    );
    schedule(w, pos, now + 1, Action::ItemSpawner { position, item });
}

/// Changement décidé au tick précédent.
fn apply(
    w: &mut BlockWorld,
    pos: [i32; 3],
    id: u32,
    action: Action,
    cfg: Option<&Config>,
    rng: &mut impl Rng,
) {
    let now = w.now_tick();
    match action {
        Action::State(state) => {
            if state == WAITING_FOR_PLAYERS {
                // Tuile envoyée avec le mob choisi (Java `getOrCreateNextSpawnData`).
                if let Some(be) = w.block_entity_mut(pos) {
                    if spawn_data(be).is_none() {
                        if let Some(p) = cfg.and_then(|c| pick_potential(c, rng)) {
                            set_spawn_data(be, &p.entity);
                        }
                    }
                }
            }
            set_state(w, pos, id, state);
        }
        Action::Spawn {
            entity,
            position,
            baby,
        } => {
            let ticks = cfg.map_or(20, |c| c.ticks_between_spawn).max(0) as u64;
            if let Some(be) = w.block_entity_mut(pos) {
                let spawned = int(be, "total_mobs_spawned");
                be.extra_nbt
                    .insert("total_mobs_spawned".into(), NbtTag::Int(spawned + 1));
                // Délai compté depuis le tick de la décision, un tick avant l'apparition : deux `AddActor` à
                // `ticks_between_spawn` d'écart chez BDS.
                set_long(be, "next_mob_spawns_at", (now + ticks).saturating_sub(1));
            }
            w.spawn(EntityRequest::TrialMob {
                spawner: pos,
                entity,
                position,
                baby,
            });
        }
        Action::ItemSpawner { position, item } => {
            w.spawn(EntityRequest::OminousItemSpawner { position, item });
        }
        Action::BecomeOminous { activate, mobs } => {
            let ominous_id = state::with_bool(id, "ominous", true).unwrap_or(id);
            w.set(pos, ominous_id);
            w.send_block_entity(pos);
            if activate {
                set_state(w, pos, ominous_id, ACTIVE);
            }
            for (unique_id, feet) in mobs {
                w.spawn(EntityRequest::DiscardMob { unique_id });
                w.world_sound("trial_spawner.spawn_mob", feet);
            }
        }
        Action::Eject => {
            let Some(be) = w.block_entity_mut(pos) else {
                return;
            };
            let mut players = uuids(be, "registered_players");
            if players.is_empty() {
                return;
            }
            players.remove(0);
            set_uuids(be, "registered_players", &players);
            let table = match be.extra_nbt.get("selected_loot_table") {
                Some(NbtTag::String(t)) => t.clone(),
                _ => return,
            };
            let ctx = crate::loot_table::LootContext::default();
            let items = crate::loot_table::roll_items(&table, &ctx, rng);
            // Son à 1 bloc au-dessus du bas du générateur, centré ; position réseau de l'objet au même point, ses pieds
            // 0,125 plus bas (BDS 1.26.70.3).
            let position = [
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 1.0,
                pos[2] as f32 + 0.5,
            ];
            let feet = [position[0], position[1] - 0.125, position[2]];
            for item in items {
                // shortcut: élan relevé sur un seul objet éjecté par BDS (0,07 ; 0,20 ; 0,08), pris comme le jet d'un
                // bloc (± 0,1 à l'horizontale, 0,2 vers le haut), à reprendre avec plus d'éjections relevées.
                let motion = [rng.gen_range(-0.1..0.1), 0.2, rng.gen_range(-0.1..0.1)];
                w.spawn(EntityRequest::ThrowItem {
                    position: feet,
                    item,
                    motion,
                });
            }
            w.world_sound_with_data("trial_spawner.eject_item", position, w.get(pos) as i32);
        }
    }
}

/// Œuf d'apparition sur le générateur (Java `SpawnEggItem.useOn`, `TrialSpawner.overrideEntityToSpawn`) : les deux
/// configurations deviennent celles de BDS par défaut pour ce mob, `spawn_data` le désigne. BDS renvoie aussitôt une
/// tuile vide ; l'état passe en attente au tick qui suit le suivant.
pub struct TrialSpawnerBehavior;

impl Behavior for TrialSpawnerBehavior {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let Some(entity) = crate::spawn_egg_list::entity_for_egg(&ctx.item_name) else {
            return false;
        };
        let Some(be) = tile(w, pos) else {
            return false;
        };
        let cfg = Config::base(vec![Potential {
            entity: entity.to_string(),
            weight: 1,
            baby: false,
        }]);
        be.extra_nbt
            .insert("normal_config".into(), NbtTag::Compound(cfg.to_compound()));
        be.extra_nbt
            .insert("ominous_config".into(), NbtTag::Compound(cfg.to_compound()));
        set_spawn_data(be, entity);
        let mut empty = Vec::new();
        mc_rs_nbt::write_nbt_network(&mut empty, &mc_rs_nbt::NbtRoot::new("", NbtCompound::new()));
        w.send_block_entity_nbt(pos, &empty);
        ctx.item_change = ItemChange::Consume(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_follows_java_phase() {
        let pos = [0, 200, 5];
        let ticks: Vec<u64> = (0..60).filter(|&t| detection_tick(pos, t)).collect();
        assert_eq!(ticks.len(), 3);
        assert_eq!(ticks[1] - ticks[0], 20);
    }

    #[test]
    fn network_tile_holds_spawn_data_only() {
        let mut be = new_tile([0, 0, 0]);
        assert!(network_compound(&be).is_empty());
        set_spawn_data(&mut be, "minecraft:zombie");
        let c = network_compound(&be);
        assert_eq!(c.len(), 1);
        assert!(c.contains_key("spawn_data"));
    }

    #[test]
    fn weighted_draw_respects_weights() {
        let entries = [("a", 3), ("b", 0), ("c", 7)];
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            assert_ne!(weighted(&entries, &mut rng), Some(&"b"));
        }
    }
}
