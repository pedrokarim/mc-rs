//! Raids sur les villages : présage de raid, vagues d'illageois, barre du raid, victoire et défaite.
//!
//! Relevé sur BDS 1.26.70.3 (suite de parité `raids`, `scripts/dev/bds_capture/harnesses/88-raids.json`) et dans
//! les définitions du pack (`player.json` pour le présage, `villager_v2.json` pour la fête, `pillager.json` et les
//! autres illageois pour `minecraft:spawn_for_raid`) :
//!
//! - un joueur sous `bad_omen` dans un village reçoit au tick suivant l'événement `minecraft:gain_raid_omen` :
//!   `bad_omen` retiré, `raid_omen` de 30 s ajouté avec son animation d'écran (36), puis le son
//!   `apply_effect.raid_omen` et l'événement `minecraft:clear_add_raid_omen` un tick plus tard ;
//! - à la fin du présage, `minecraft:trigger_raid`, puis un tick plus tard `minecraft:remove_raid_trigger` et la
//!   première barre du raid (`raid.name`, rouge, renvoyée toutes les secondes avec l'identifiant du joueur) ;
//! - préparation de 15 s (la barre se remplit), vague : sons `spawn`, statistique `RaidUpdate`, cor ; pendant le
//!   combat la barre suit la vie des pillards de la vague, et compte ceux qui restent quand il n'en reste que peu ;
//! - vague vaincue : 2 s de « %raid.progress 0 », puis la préparation suivante ou la victoire ;
//! - plus aucun villageois dans le village : défaite, barre « %raid.defeat » 30 s, pillards en fête.

use std::collections::{HashMap, HashSet};

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::telemetry::{ActorDefinitionEvent, RaidUpdateEvent};
use mc_rs_proto::packets::world::{LevelSoundEvent, OnScreenTextureAnimation};
use rand::Rng;

use super::celebration::Celebration;
use super::march::March;
use super::patrol_walk::Patrols;
use crate::connection::Connection;
use crate::effects::{EffectInstance, EffectKind};
use crate::entity_interact::villager_life::poi::VillageArea;
use crate::entity_interact::villager_life::saved::feet_of;
use crate::entity_interact::villager_life::{RaidStep, SavedRaid};
use crate::entity_interact::Ctx;
use crate::mob_entities::{MobEntity, MobKind};
use crate::world::worlds::Worlds;

/// Durée du présage de raid (`minecraft:add_raid_omen` de `player.json` : 30 s).
const RAID_OMEN_TICKS: i32 = 600;
/// Préparation d'une vague : la barre passe de 0 à 1 en 15 s, puis la vague apparaît (BDS 1.26.70.3, 15,05 à 15,1 s
/// entre le début du remplissage et les sons `spawn`).
const PREPARATION_TICKS: u32 = 300;
/// Pause après une vague vaincue, barre vide et titre « %raid.progress 0 » : 2 s avant la préparation suivante ou
/// la victoire.
const CLEARED_TICKS: u32 = 40;
/// Fête après la victoire : la barre « %raid.victory » est renvoyée 30 s (`celebrate_survive` des villageois,
/// `duration` 30), puis n'est plus envoyée ; BDS n'envoie pas de HIDE.
const VICTORY_TICKS: u32 = 600;
/// Cadence de la barre : un SHOW par seconde.
const BAR_PERIOD: u32 = 20;
/// Reach of the raid around the village bounds. BDS 1.26.70.3 keeps the bounds of the raid 32 blocks wider than those of
/// the village on each axis (`RX0` to `RZ1` of `VILLAGE_*_INFO`), and `raids-redemarrage/portee` agrees: with the bounds
/// ending at z = 32, the bar still comes at z = 60.5 and no longer at 70.5.
const PLAYER_REACH: i32 = 32;
/// Hero of the Village: 48,000 ticks at level 0 (`raids-joueur/heros`, easy, bad omen at level 0).
const HERO_TICKS: i32 = 48_000;

const EVENT_GAIN_RAID_OMEN: &str = "minecraft:gain_raid_omen";
const EVENT_CLEAR_ADD_RAID_OMEN: &str = "minecraft:clear_add_raid_omen";
const EVENT_TRIGGER_RAID: &str = "minecraft:trigger_raid";
const EVENT_REMOVE_RAID_TRIGGER: &str = "minecraft:remove_raid_trigger";

const TITLE: &str = "raid.name";
const TITLE_VICTORY: &str = "%raid.name - %raid.victory";
const TITLE_DEFEAT: &str = "%raid.name - %raid.defeat";

/// Présage et raids de tous les villages.
// shortcut: the raid omen of a player and the party after a raid are not saved, only a raid in progress is; to revisit
// with a restart recorded during each of them.
#[derive(Default)]
pub struct Raids {
    list: Vec<Raid>,
    /// Joueurs suivis, par identifiant unique.
    watches: HashMap<i64, Watch>,
    next_id: u32,
    tick: u64,
    patrols: Patrols,
}

/// Ce que le raid suit d'un joueur d'un tick à l'autre.
#[derive(Default)]
struct Watch {
    /// Effets de présage vus au tick précédent : le son `apply_effect.*` part au tick qui suit l'ajout.
    bad_omen: bool,
    raid_omen: bool,
    trial_omen: bool,
    /// Événement de définition à envoyer au tick suivant (`clear_add_raid_omen`, `remove_raid_trigger`).
    follow_up: Option<&'static str>,
    /// Présage de raid en cours : tick de sa fin naturelle.
    omen: Option<u64>,
    /// Raid à ouvrir au tick suivant, où le joueur se trouvait au déclenchement.
    start: Option<(i32, [f32; 3])>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Preparing,
    Fighting,
    Cleared,
    Victory,
    Defeat,
}

struct Raid {
    id: u32,
    dimension: i32,
    village: u64,
    /// Centre des bornes du village au déclenchement.
    center: [f32; 3],
    /// Bornes du village, gardées si le village disparaît avec son dernier villageois.
    area: VillageArea,
    total_waves: u32,
    /// Vagues déjà apparues.
    spawned: u32,
    phase: Phase,
    /// Ticks passés dans la phase.
    ticks: u32,
    /// Ticks depuis le déclenchement, pour la cadence de la barre.
    age: u32,
    /// Pillards de la vague en cours (identifiants d'exécution) et leur vie maximale totale.
    raiders: Vec<u64>,
    /// Raiders of the wave out of the world: saved `UniqueID` and block.
    // shortcut: no longest duration for a raid. A raider whose chunk is not loaded again keeps the wave going; the
    // vanilla definitions give no limit and BDS was not measured. To revisit with a raid left alone on BDS.
    absent: Vec<(i64, [i32; 3])>,
    /// Where the wave spawned.
    spawn: [f32; 3],
    /// Players that struck a raider since dead.
    heroes: HashSet<i64>,
    wave_health: f32,
    /// Raiders on their way to the village.
    march: March,
    /// Remplissage de la barre gardé pendant la défaite.
    defeat_fill: f32,
    celebration: Option<Celebration>,
}

impl Raids {
    /// Un tick de jeu des raids.
    pub fn tick(
        &mut self,
        ctx: &mut Ctx,
        projectiles: &mut crate::projectile::ProjectileManager,
        worlds: &Worlds,
    ) {
        self.tick += 1;
        self.watch_players(ctx);
        let difficulty = ctx.server_state.effective_difficulty();
        let mut rng = rand::thread_rng();
        self.patrols.tick(ctx, worlds, &mut rng);
        self.resume(ctx);
        self.follow_chunks(ctx, &mut rng);
        for raid in &mut self.list {
            if let Ok(cache) = worlds.get(raid.dimension).lock() {
                raid.forget_lost(|[x, _, z]| cache.actors_returned(x, z));
            }
        }
        let mut ended = Vec::new();
        for index in 0..self.list.len() {
            let raid = &mut self.list[index];
            if raid.tick(ctx, projectiles, worlds, difficulty, &mut rng) {
                ended.push(raid.id);
            }
        }
        self.list.retain(|raid| !ended.contains(&raid.id));
        self.record(ctx);
        // `InRaid` of `PlayerDied`: same value as BDS in `raids-joueur/mort`.
        for conn in ctx.connections.values_mut() {
            conn.player.in_raid = self.list.iter().any(|raid| raid.involves(conn));
        }
    }

    /// Présage des joueurs : sons des effets reçus, présage de raid gagné dans un village, raid déclenché à sa fin.
    fn watch_players(&mut self, ctx: &mut Ctx) {
        let now = self.tick;
        let mut starts = Vec::new();
        let online: Vec<i64> = ctx
            .connections
            .values()
            .filter(|c| c.is_in_game())
            .map(|c| c.entity_unique_id)
            .collect();
        self.watches.retain(|unique, _| online.contains(unique));
        for conn in ctx.connections.values_mut() {
            if !conn.is_in_game() || !conn.is_alive() {
                continue;
            }
            let unique = conn.entity_unique_id;
            let watch = self.watches.entry(unique).or_default();
            if let Some(event) = watch.follow_up.take() {
                send_event(conn, event);
            }
            if let Some(start) = watch.start.take() {
                starts.push(start);
            }
            let bad_omen = conn.player.effects.get(EffectKind::BadOmen).is_some();
            let raid_omen = conn
                .player
                .effects
                .get(EffectKind::RaidOmen)
                .map(|e| e.duration_ticks);
            if bad_omen && !watch.bad_omen {
                play_effect_sound(conn, LevelSoundEvent::APPLY_EFFECT_BAD_OMEN);
            }
            if raid_omen.is_some() && !watch.raid_omen {
                play_effect_sound(conn, LevelSoundEvent::APPLY_EFFECT_RAID_OMEN);
            }
            let trial_omen = conn.player.effects.get(EffectKind::TrialOmen).is_some();
            if trial_omen && !watch.trial_omen {
                conn.play_trial_omen_sound();
            }
            watch.bad_omen = bad_omen;
            watch.raid_omen = raid_omen.is_some();
            watch.trial_omen = trial_omen;

            let feet = conn.feet_position().map(|v| v.floor() as i32);
            let dimension = conn.current_dimension;
            let in_village = ctx
                .mobs
                .villages
                .get(&dimension)
                .and_then(|villages| villages.village_at(feet))
                .is_some();
            if bad_omen && in_village {
                // `minecraft:gain_raid_omen` (capteur `has_mob_effect bad_omen` et `is_in_village` de `player.json`,
                // raid en cours ou non) : `bad_omen` retiré ; `raid_omen` ajouté, au niveau 0 et avec son animation,
                // seulement si le joueur ne l'a pas déjà (BDS 1.26.70.3 ne renvoie alors aucun MobEffect d'ajout).
                send_event(conn, EVENT_GAIN_RAID_OMEN);
                conn.remove_effect(EffectKind::BadOmen);
                if raid_omen.is_none() {
                    conn.add_effect(EffectInstance::new(
                        EffectKind::RaidOmen,
                        RAID_OMEN_TICKS,
                        0,
                    ));
                    conn.player.out.to_self.push((
                        packet_id::ON_SCREEN_TEXTURE_ANIMATION,
                        OnScreenTextureAnimation {
                            effect_id: u32::from(EffectKind::RaidOmen.id()),
                        }
                        .encode(),
                    ));
                    watch.omen = Some(now + RAID_OMEN_TICKS as u64);
                }
                watch.bad_omen = false;
                watch.follow_up = Some(EVENT_CLEAR_ADD_RAID_OMEN);
                continue;
            }
            // Fin du présage de raid : à son dernier tick (avant son retrait) le raid est déclenché ; retiré plus tôt
            // (lait, commande), il ne déclenche rien.
            match (watch.omen, raid_omen) {
                (Some(_), Some(remaining)) if remaining <= 1 => {
                    send_event(conn, EVENT_TRIGGER_RAID);
                    watch.omen = None;
                    watch.follow_up = Some(EVENT_REMOVE_RAID_TRIGGER);
                    watch.start = Some((dimension, conn.feet_position()));
                }
                (Some(expires), None) => {
                    watch.omen = None;
                    if now >= expires {
                        send_event(conn, EVENT_TRIGGER_RAID);
                        watch.follow_up = Some(EVENT_REMOVE_RAID_TRIGGER);
                        watch.start = Some((dimension, conn.feet_position()));
                    }
                }
                _ => {}
            }
        }
        for (dimension, feet) in starts {
            self.start(ctx, dimension, feet);
        }
    }

    /// Ouvre un raid sur le village où se trouve `feet`, s'il y en a un sans raid. Déclenché sur un village déjà en
    /// raid, le présage ne change rien de visible chez BDS 1.26.70.3 (même nombre de vagues).
    fn start(&mut self, ctx: &mut Ctx, dimension: i32, feet: [f32; 3]) {
        let block = feet.map(|v| v.floor() as i32);
        let Some(village) = ctx
            .mobs
            .villages
            .get(&dimension)
            .and_then(|villages| villages.village_at(block))
        else {
            return;
        };
        if self.list.iter().any(|raid| raid.village == village.id) {
            return;
        }
        self.next_id += 1;
        let difficulty = ctx.server_state.effective_difficulty();
        let raid = Raid {
            id: self.next_id,
            dimension,
            village: village.id,
            center: village.center(),
            area: village,
            total_waves: super::waves::total_waves(difficulty),
            spawned: 0,
            phase: Phase::Preparing,
            ticks: 0,
            age: 0,
            raiders: Vec::new(),
            absent: Vec::new(),
            spawn: [0.0; 3],
            heroes: HashSet::new(),
            wave_health: 0.0,
            march: March::default(),
            defeat_fill: 0.0,
            celebration: None,
        };
        raid.show_bar(ctx);
        self.list.push(raid);
    }
}

/// Raids across a restart and an unloaded chunk (BDS 1.26.70.3, `raids-redemarrage/redemarrage`: the raid goes on with
/// its raiders and its bar).
impl Raids {
    /// Takes over the raids read with the world.
    fn resume(&mut self, ctx: &mut Ctx) {
        for (&dimension, villages) in &mut ctx.mobs.villages {
            for (village, saved) in villages.raids_mut().take_loaded() {
                let Some(area) = villages.area(village) else {
                    continue;
                };
                self.next_id += 1;
                self.list.push(Raid {
                    id: self.next_id,
                    dimension,
                    village,
                    center: area.center(),
                    area,
                    total_waves: saved.total_waves,
                    spawned: saved.spawned,
                    phase: match saved.step {
                        RaidStep::Preparing => Phase::Preparing,
                        RaidStep::Fighting => Phase::Fighting,
                        RaidStep::Cleared => Phase::Cleared,
                    },
                    ticks: saved.ticks,
                    age: 0,
                    raiders: Vec::new(),
                    absent: saved.raiders,
                    spawn: saved.spawn,
                    heroes: HashSet::new(),
                    wave_health: saved.wave_health,
                    march: March::default(),
                    defeat_fill: 0.0,
                    celebration: None,
                });
            }
        }
    }

    /// Raiders that left with their chunk since the last tick, and those that came back.
    fn follow_chunks(&mut self, ctx: &mut Ctx, rng: &mut impl Rng) {
        let mut back = Vec::new();
        for (dimension, villages) in &mut ctx.mobs.villages {
            let records = villages.raids_mut();
            let gone = std::mem::take(&mut records.gone);
            back.extend(records.back.drain(..).map(|entry| (*dimension, entry)));
            for raid in self.list.iter_mut().filter(|r| r.dimension == *dimension) {
                let absent = &mut raid.absent;
                raid.raiders.retain(|id| match gone.get(id) {
                    Some(saved) => {
                        absent.push(*saved);
                        false
                    }
                    None => true,
                });
            }
        }
        for (dimension, (village, saved, id)) in back {
            let raid = self
                .list
                .iter_mut()
                .find(|raid| raid.dimension == dimension && raid.village == village);
            let (Some(raid), Some(mob)) = (raid, ctx.mobs.get_mut(id)) else {
                continue;
            };
            mob.state.raid = Some(raid.id);
            raid.absent.retain(|(absent, _)| *absent != saved);
            raid.raiders.push(id);
            raid.march.add(id, rng);
        }
    }

    /// Leaves the raids in progress to their villages, which save them.
    fn record(&self, ctx: &mut Ctx) {
        let records: Vec<_> = self
            .list
            .iter()
            .filter_map(|raid| {
                let live = raid
                    .raiders
                    .iter()
                    .filter_map(|id| ctx.mobs.get(*id))
                    .map(|mob| (mob.base.entity_unique_id, feet_of(mob)))
                    .collect::<Vec<_>>();
                Some((raid.dimension, (raid.village, raid.saved()?, live)))
            })
            .collect();
        for (dimension, villages) in &mut ctx.mobs.villages {
            let own = records.iter().filter(|(d, _)| d == dimension);
            villages.raids_mut().replace(own.map(|(_, r)| r.clone()));
        }
    }
}

impl Raid {
    /// Drops the absent raiders whose chunk gave its entities back without them (dead, unreadable or missing on the
    /// disk): the wave would never end.
    fn forget_lost(&mut self, returned: impl Fn([i32; 3]) -> bool) {
        self.absent.retain(|(id, block)| {
            let lost = returned(*block);
            if lost {
                tracing::warn!(
                    "raider {id} last seen at {block:?} no longer exists, left out of the raid"
                );
            }
            !lost
        });
    }

    /// What the village saves of the raid, `None` once it is won or lost. Its raiders in the world are added apart.
    fn saved(&self) -> Option<SavedRaid> {
        let step = match self.phase {
            Phase::Preparing => RaidStep::Preparing,
            Phase::Fighting => RaidStep::Fighting,
            Phase::Cleared => RaidStep::Cleared,
            Phase::Victory | Phase::Defeat => return None,
        };
        Some(SavedRaid {
            spawned: self.spawned,
            total_waves: self.total_waves,
            raiders: self.absent.clone(),
            spawn: self.spawn,
            wave_health: self.wave_health,
            step,
            ticks: self.ticks,
        })
    }

    /// Un tick du raid ; vrai quand il est terminé.
    fn tick(
        &mut self,
        ctx: &mut Ctx,
        projectiles: &mut crate::projectile::ProjectileManager,
        worlds: &Worlds,
        difficulty: i32,
        rng: &mut impl Rng,
    ) -> bool {
        self.age += 1;
        self.ticks += 1;
        if let Some(area) = ctx
            .mobs
            .villages
            .get(&self.dimension)
            .and_then(|villages| villages.area(self.village))
        {
            self.area = area;
        }
        let attacking = matches!(
            self.phase,
            Phase::Preparing | Phase::Fighting | Phase::Cleared
        );
        let villages = ctx.mobs.villages.get(&self.dimension);
        let villager_away = villages.is_some_and(|villages| {
            worlds.get(self.dimension).lock().is_ok_and(|cache| {
                villages.has_villager_away(self.village, |[x, _, z]| cache.actors_returned(x, z))
            })
        });
        if attacking
            && !villager_away
            && !super::celebration::has_villagers(ctx, self.dimension, self.village)
        {
            self.lose(ctx, rng);
        }
        if let Ok(mut cache) = worlds.get(self.dimension).lock() {
            self.march.tick(ctx, self.area, &mut cache, rng);
        }
        match self.phase {
            Phase::Preparing => {
                if self.ticks >= PREPARATION_TICKS && self.spawn_wave(ctx, worlds, difficulty, rng)
                {
                    self.phase = Phase::Fighting;
                    self.ticks = 0;
                }
            }
            Phase::Fighting => {
                let (alive, dead) = std::mem::take(&mut self.raiders)
                    .into_iter()
                    .partition::<Vec<_>, _>(|id| {
                        ctx.mobs.get(*id).is_some_and(|m| m.health() > 0.0)
                    });
                self.raiders = alive;
                if let Some(villages) = ctx.mobs.villages.get_mut(&self.dimension) {
                    let struck = &mut villages.raids_mut().struck;
                    self.heroes
                        .extend(dead.iter().filter_map(|id| struck.remove(id)));
                }
                if self.raiders.is_empty() && self.absent.is_empty() {
                    self.phase = Phase::Cleared;
                    self.ticks = 0;
                }
            }
            Phase::Cleared => {
                if self.ticks >= CLEARED_TICKS {
                    self.ticks = 0;
                    if self.spawned >= self.total_waves {
                        self.phase = Phase::Victory;
                        self.win(ctx, rng);
                    } else {
                        self.phase = Phase::Preparing;
                    }
                }
            }
            Phase::Victory => {
                if let Some(celebration) = self.celebration.as_mut() {
                    celebration.tick(ctx, projectiles, rng);
                }
                if self.ticks >= VICTORY_TICKS {
                    if let Some(celebration) = self.celebration.take() {
                        celebration.stop(ctx);
                    }
                    return true;
                }
            }
            Phase::Defeat => {
                if self.ticks < VICTORY_TICKS {
                    self.raiders_arrive(ctx, rng);
                }
                if let Some(celebration) = self.celebration.as_mut() {
                    celebration.tick(ctx, projectiles, rng);
                }
                let done = self
                    .celebration
                    .as_ref()
                    .is_none_or(Celebration::raiders_done);
                if self.ticks >= VICTORY_TICKS && done {
                    return true;
                }
            }
        }
        let bar_over = matches!(self.phase, Phase::Defeat) && self.ticks >= VICTORY_TICKS;
        if self.age.is_multiple_of(BAR_PERIOD) && !bar_over {
            self.show_bar(ctx);
        }
        false
    }

    /// Titre et remplissage de la barre selon la phase.
    fn bar(&self, ctx: &Ctx) -> (String, f32) {
        match self.phase {
            Phase::Preparing => (TITLE.into(), self.ticks as f32 / PREPARATION_TICKS as f32),
            Phase::Fighting => {
                let alive: Vec<&MobEntity> = self
                    .raiders
                    .iter()
                    .filter_map(|id| ctx.mobs.get(*id))
                    .filter(|m| m.health() > 0.0)
                    .collect();
                let health: f32 = alive.iter().map(|m| m.health()).sum();
                let fill = if self.wave_health > 0.0 {
                    (health / self.wave_health).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (
                    super::waves::fighting_title(alive.len() + self.absent.len()),
                    fill,
                )
            }
            Phase::Cleared => (super::waves::fighting_title(0), 0.0),
            Phase::Victory => (TITLE_VICTORY.into(), 0.0),
            Phase::Defeat => (TITLE_DEFEAT.into(), self.defeat_fill),
        }
    }

    /// SHOW de la barre aux joueurs du raid, chacun sous son propre identifiant comme chez BDS.
    fn show_bar(&self, ctx: &mut Ctx) {
        let (title, fill) = self.bar(ctx);
        for conn in ctx.connections.values_mut() {
            if !self.involves(conn) {
                continue;
            }
            let bytes = crate::visuals::boss_show(
                conn.entity_unique_id,
                &title,
                fill,
                crate::visuals::boss_color::RED,
            );
            conn.player.out.to_self.push((packet_id::BOSS_EVENT, bytes));
        }
    }

    /// Joueur pris dans le raid : dans la dimension, à portée du village.
    fn involves(&self, conn: &Connection) -> bool {
        conn.is_in_game()
            && conn.current_dimension == self.dimension
            && self
                .area
                .contains(conn.feet_position().map(|c| c.floor() as i32), PLAYER_REACH)
    }

    /// Fait apparaître la vague suivante autour d'un point tiré à distance du village : sons `spawn`, statistique
    /// `RaidUpdate` aux joueurs du raid, puis le cor au point d'apparition.
    /// Fails, to be tried again on the next tick, while the drawn column is not loaded.
    fn spawn_wave(
        &mut self,
        ctx: &mut Ctx,
        worlds: &Worlds,
        difficulty: i32,
        rng: &mut impl Rng,
    ) -> bool {
        let wave = self.spawned;
        let members = super::waves::composition(wave);
        let Ok(mut cache) = worlds.get(self.dimension).lock() else {
            return false;
        };
        let Some(origin) = spawn_origin(&mut cache, self.center, rng) else {
            return false;
        };
        self.spawned += 1;
        self.raiders.clear();
        self.spawn = origin.map(|v| v as f32);
        let mut sounds = Vec::new();
        for member in members {
            let Some(feet) = spawn_feet(&mut cache, origin, rng) else {
                continue;
            };
            let Some(id) = self.spawn_raider(ctx, member.kind, feet, difficulty, rng) else {
                continue;
            };
            if let Some(mob) = ctx.mobs.get(id) {
                sounds.push(mob.spawn_sound_packet());
            }
            if let Some(rider) = member.rider {
                // `minecraft:spawn_for_raid_with_pillager_rider` : SetActorLink et son `mount` dès l'apparition.
                if let Some(rider_id) = self.spawn_raider(ctx, rider, feet, difficulty, rng) {
                    match crate::entity_interact::mob_riding::mount(ctx.mobs, rider_id, id) {
                        Some(link) => {
                            crate::entity_interact::mob_riding::announce(ctx, rider_id, id, link)
                        }
                        None => {
                            ctx.mobs.remove(rider_id);
                            self.raiders.retain(|r| *r != rider_id);
                        }
                    }
                }
            }
        }
        drop(cache);
        self.wave_health = self
            .raiders
            .iter()
            .filter_map(|id| ctx.mobs.get(*id))
            .map(MobEntity::max_health)
            .sum();
        for bytes in sounds {
            ctx.send_dimension(self.dimension, packet_id::LEVEL_SOUND_EVENT, &bytes);
        }
        let total = self.total_waves as i32;
        for conn in ctx.connections.values_mut() {
            if !self.involves(conn) {
                continue;
            }
            let event = RaidUpdateEvent {
                actor_unique_id: conn.entity_unique_id,
                current_wave: wave as i32,
                total_waves: total,
                success: false,
            };
            conn.player
                .out
                .to_self
                .push((packet_id::LEGACY_TELEMETRY_EVENT, event.encode()));
        }
        let horn = LevelSoundEvent::non_actor(LevelSoundEvent::RAID_HORN, origin.map(|v| v as f32));
        ctx.send_dimension(self.dimension, packet_id::LEVEL_SOUND_EVENT, &horn.encode());
        true
    }

    /// Raider of the wave (`minecraft:spawn_for_raid`): it walks to the village (`super::march`) and does not despawn
    /// while the raid lasts.
    fn spawn_raider(
        &mut self,
        ctx: &mut Ctx,
        kind: MobKind,
        feet: [f32; 3],
        difficulty: i32,
        rng: &mut impl Rng,
    ) -> Option<u64> {
        let mut mob = MobEntity::spawn(kind, feet);
        mob.base.dimension = self.dimension;
        mob.spawned_in_world(&[], difficulty);
        mob.state.raid = Some(self.id);
        let id = mob.base.entity_runtime_id;
        ctx.mobs.insert(mob);
        ctx.mobs.set_dimension(id, self.dimension);
        self.march.add(id, rng);
        self.raiders.push(id);
        Some(id)
    }

    /// Victoire : statistique et animation du Héros du village aux joueurs du raid, fête des villageois.
    // shortcut: Hero of the Village goes to a player who struck at least one raider since dead. On BDS 1.26.70.3 a player
    // who strikes one raider to death in each wave gets it (`raids-joueur/heros`) and a player who strikes none does not
    // (`raids/raid-normal`); the condition between the two is not established. To revisit with a player who strikes a
    // single raider, and with one who strikes without killing.
    fn win(&mut self, ctx: &mut Ctx, rng: &mut impl Rng) {
        let total = self.total_waves as i32;
        for conn in ctx.connections.values_mut() {
            if !self.involves(conn) {
                continue;
            }
            let event = RaidUpdateEvent {
                actor_unique_id: conn.entity_unique_id,
                current_wave: total,
                total_waves: total,
                success: true,
            };
            conn.player
                .out
                .to_self
                .push((packet_id::LEGACY_TELEMETRY_EVENT, event.encode()));
            conn.player.out.to_self.push((
                packet_id::ON_SCREEN_TEXTURE_ANIMATION,
                OnScreenTextureAnimation {
                    effect_id: u32::from(EffectKind::HeroOfTheVillage.id()),
                }
                .encode(),
            ));
            if self.heroes.contains(&conn.entity_unique_id) {
                let mut hero = EffectInstance::new(EffectKind::HeroOfTheVillage, HERO_TICKS, 0);
                hero.visible = false;
                conn.add_effect(hero);
            }
        }
        self.celebration = Some(Celebration::start(ctx, self.dimension, self.village, rng));
    }

    /// Défaite, au tick où le dernier villageois du village meurt (BDS 1.26.70.3, suite `raids`) : la barre passe à
    /// « %raid.defeat » en gardant son remplissage pendant 30 s, sans statistique `RaidUpdate`.
    fn lose(&mut self, ctx: &mut Ctx, rng: &mut impl Rng) {
        self.defeat_fill = self.bar(ctx).1;
        self.phase = Phase::Defeat;
        self.ticks = 0;
        self.celebration = Some(Celebration::default());
        self.march.hurry();
        self.raiders_arrive(ctx, rng);
        self.show_bar(ctx);
    }

    /// Lost raid: each living raider parties (`minecraft:start_celebrating`) once its march is over, wherever it
    /// stopped. On BDS 1.26.70.3 (`raids/defaite`, `raids/seuil`) the flag rises on the tick a raider stops, 12 to
    /// 30 s after the defeat: `celebrate` and `move_to_village` share the priority 5, so the march ends first.
    fn raiders_arrive(&mut self, ctx: &mut Ctx, rng: &mut impl Rng) {
        let Some(celebration) = self.celebration.as_mut() else {
            return;
        };
        let arrived: Vec<u64> = ctx
            .mobs
            .all()
            .filter(|mob| mob.state.raid == Some(self.id) && mob.health() > 0.0)
            .map(|mob| mob.base.entity_runtime_id)
            .filter(|&id| !celebration.has_raider(id) && !self.march.is_marching(id))
            .collect();
        for id in arrived {
            celebration.add_raider(ctx, id, rng);
        }
    }
}

/// Statistique d'événement de définition, envoyée au joueur.
fn send_event(conn: &mut Connection, event: &str) {
    let bytes = ActorDefinitionEvent {
        actor_unique_id: conn.entity_unique_id,
        event_name: event.to_string(),
    }
    .encode();
    conn.player
        .out
        .to_self
        .push((packet_id::LEGACY_TELEMETRY_EVENT, bytes));
}

/// Son d'un effet de présage reçu, joué par le joueur pour lui et ceux qui le voient.
fn play_effect_sound(conn: &mut Connection, sound: &'static str) {
    let bytes = LevelSoundEvent::player_sound(sound, conn.position).encode();
    conn.player.out.to_all(packet_id::LEVEL_SOUND_EVENT, bytes);
}

/// Point d'apparition d'une vague : colonne tirée à distance du centre du village, sur sa surface. `None` si la
/// colonne n'est pas chargée.
fn spawn_origin(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    center: [f32; 3],
    rng: &mut impl Rng,
) -> Option<[i32; 3]> {
    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
    let distance = rng.gen_range(super::waves::SPAWN_DISTANCE);
    let x = (center[0] + angle.cos() * distance).floor() as i32;
    let z = (center[2] + angle.sin() * distance).floor() as i32;
    surface(cache, x, z).map(|y| [x, y, z])
}

/// Pieds d'un pillard : à quelques blocs du point d'apparition, au coin du bloc comme chez BDS.
fn spawn_feet(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    origin: [i32; 3],
    rng: &mut impl Rng,
) -> Option<[f32; 3]> {
    let spread = super::waves::SPAWN_SPREAD;
    let x = origin[0] + rng.gen_range(-spread..=spread);
    let z = origin[2] + rng.gen_range(-spread..=spread);
    surface(cache, x, z).map(|y| [x as f32, y as f32, z as f32])
}

/// Hauteur des pieds sur la colonne, si elle est chargée.
pub(super) fn surface(
    cache: &mut crate::world::chunk_cache::ChunkCache,
    x: i32,
    z: i32,
) -> Option<i32> {
    if !cache.is_loaded(x, z) {
        return None;
    }
    crate::world::default_spawn::find_surface_in_loaded_world(cache, x, z).map(|y| y + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A raider that no longer exists leaves the wave, one whose chunk is not loaded stays in it.
    #[test]
    fn lost_raider_leaves_the_wave() {
        let mut raid = Raid {
            id: 1,
            dimension: 0,
            village: 1,
            center: [0.0; 3],
            area: VillageArea {
                id: 1,
                min: [-32, -72, -32],
                max: [32, -48, 32],
            },
            total_waves: 5,
            spawned: 1,
            phase: Phase::Fighting,
            ticks: 0,
            age: 0,
            raiders: Vec::new(),
            absent: vec![(-1, [4, -60, 4]), (-2, [90, -60, 4])],
            spawn: [0.0; 3],
            heroes: HashSet::new(),
            wave_health: 48.0,
            march: March::default(),
            defeat_fill: 0.0,
            celebration: None,
        };
        raid.forget_lost(|[x, _, _]| x < 16);
        assert_eq!(raid.absent, vec![(-2, [90, -60, 4])]);
    }
}
