//! Fête de fin de raid, événement `minecraft:start_celebrating` des définitions du pack.
//!
//! - Raid gagné, les villageois (`villager_v2.json`, `celebrate_survive` : 30 s, une fusée toutes les 2 à 7 s). Relevé
//!   sur BDS 1.26.70.3 (suite `raids`) : au tick de la victoire, SetActorData de la clé 92 avec le drapeau
//!   `Celebrating` (93) levé ; première fusée 3,6 s plus tard, puis à 5,7, 2,2, 4,7, 6,7 et 4,5 s d'intervalle.
//! - Raid perdu, les pillards (`minecraft:behavior.celebrate` de `pillager.json` et des autres illageois : 30 s, son
//!   `celebrate` toutes les 2 à 7 s, un saut toutes les 1 à 3,5 s). Relevé sur BDS : chaque pillard lève le drapeau 93
//!   en entrant dans les bornes du village (dès la défaite s'il y est déjà, 6 à 13 s plus tard pour une vague qui
//!   arrivait), sons à 1,8 à 6,2 s d'intervalle pour chaque pillard.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::LevelSoundEvent;
use rand::Rng;

use crate::entity_interact::Ctx;
use crate::mob_entities::MobKind;

/// Drapeau `Celebrating` (gophertunnel `EntityDataFlagCelebrating`).
const FLAG_CELEBRATING: u32 = 93;
/// `fireworks_interval` de `celebrate_survive`, en ticks de jeu.
const FIREWORKS_INTERVAL: std::ops::RangeInclusive<u32> = 40..=140;
/// `sound_interval` de `minecraft:behavior.celebrate`, en ticks de jeu.
const SOUND_INTERVAL: std::ops::RangeInclusive<u32> = 40..=140;
/// `jump_interval` de `minecraft:behavior.celebrate`, en ticks de jeu.
const JUMP_INTERVAL: std::ops::RangeInclusive<u32> = 20..=70;

/// `duration` de `minecraft:behavior.celebrate`, en ticks de jeu.
const RAIDER_PARTY_TICKS: u32 = 600;

/// Pillard en fête : ticks avant son prochain son, son prochain saut et la fin de sa fête.
struct Raider {
    id: u64,
    sound: u32,
    jump: u32,
    left: u32,
}

/// Villageois en fête et ticks avant leur prochaine fusée, ou pillards en fête.
#[derive(Default)]
pub struct Celebration {
    villagers: Vec<(u64, u32)>,
    raiders: Vec<Raider>,
}

/// Villageois en vie rattachés au village `village`.
fn villagers_of<'a>(
    ctx: &'a Ctx<'_>,
    dimension: i32,
    village: u64,
) -> impl Iterator<Item = u64> + 'a {
    ctx.mobs
        .all()
        .filter(move |mob| {
            mob.kind == MobKind::Villager
                && mob.base.dimension == dimension
                && mob.health() > 0.0
                && mob
                    .state
                    .villager
                    .as_ref()
                    .and_then(crate::entity_interact::villager_life::village_of)
                    == Some(village)
        })
        .map(|mob| mob.base.entity_runtime_id)
}

/// Le village a encore au moins un villageois en vie (sinon le raid est perdu).
pub fn has_villagers(ctx: &Ctx, dimension: i32, village: u64) -> bool {
    villagers_of(ctx, dimension, village).next().is_some()
}

impl Celebration {
    /// Les habitants du village `village` commencent la fête.
    pub fn start(ctx: &mut Ctx, dimension: i32, village: u64, rng: &mut impl Rng) -> Self {
        let villagers: Vec<u64> = villagers_of(ctx, dimension, village).collect();
        for &id in &villagers {
            set_celebrating(ctx, id, true);
        }
        Self {
            villagers: villagers
                .into_iter()
                .map(|id| (id, rng.gen_range(FIREWORKS_INTERVAL)))
                .collect(),
            raiders: Vec::new(),
        }
    }

    /// Le pillard `id` d'un raid perdu commence sa fête (30 s).
    pub fn add_raider(&mut self, ctx: &mut Ctx, id: u64, rng: &mut impl Rng) {
        set_celebrating(ctx, id, true);
        self.raiders.push(Raider {
            id,
            sound: rng.gen_range(SOUND_INTERVAL),
            jump: rng.gen_range(JUMP_INTERVAL),
            left: RAIDER_PARTY_TICKS,
        });
    }

    /// Le pillard `id` fête déjà, ou a fini.
    pub fn has_raider(&self, id: u64) -> bool {
        self.raiders.iter().any(|raider| raider.id == id)
    }

    /// Plus aucun pillard en fête.
    pub fn raiders_done(&self) -> bool {
        self.raiders.iter().all(|raider| raider.left == 0)
    }

    /// Un tick de la fête : chaque villageois encore là tire une fusée quand son délai arrive à zéro, chaque pillard
    /// joue `celebrate` ou saute quand le sien y arrive.
    pub fn tick(
        &mut self,
        ctx: &mut Ctx,
        projectiles: &mut crate::projectile::ProjectileManager,
        rng: &mut impl Rng,
    ) {
        self.villagers.retain(|(id, _)| ctx.mobs.get(*id).is_some());
        for (id, wait) in &mut self.villagers {
            *wait = wait.saturating_sub(1);
            if *wait > 0 {
                continue;
            }
            *wait = rng.gen_range(FIREWORKS_INTERVAL);
            let Some(mob) = ctx.mobs.get(*id) else {
                continue;
            };
            projectiles.summon_firework(crate::projectile::firework::Firework::celebration(
                mob.base.position,
                mob.base.dimension,
                rng,
            ));
        }
        self.raiders
            .retain(|raider| ctx.mobs.get(raider.id).is_some_and(|m| m.health() > 0.0));
        for raider in &mut self.raiders {
            if raider.left == 0 {
                continue;
            }
            raider.left -= 1;
            if raider.left == 0 {
                // `minecraft:stop_celebrating`.
                set_celebrating(ctx, raider.id, false);
                continue;
            }
            raider.sound = raider.sound.saturating_sub(1);
            raider.jump = raider.jump.saturating_sub(1);
            if raider.jump == 0 {
                raider.jump = rng.gen_range(JUMP_INTERVAL);
                ctx.mobs.request_jump(raider.id);
            }
            if raider.sound > 0 {
                continue;
            }
            raider.sound = rng.gen_range(SOUND_INTERVAL);
            let Some(mob) = ctx.mobs.get(raider.id) else {
                continue;
            };
            let bytes = mob.sound_packet(LevelSoundEvent::CELEBRATE);
            let dimension = mob.base.dimension;
            ctx.send_dimension(dimension, packet_id::LEVEL_SOUND_EVENT, &bytes);
        }
    }

    /// Fin de la fête (`minecraft:stop_celebrating`) : drapeau baissé.
    pub fn stop(self, ctx: &mut Ctx) {
        let ids = self.villagers.into_iter().map(|(id, _)| id);
        let raiders = self.raiders.into_iter().filter(|raider| raider.left > 0);
        for id in ids.chain(raiders.map(|raider| raider.id)) {
            set_celebrating(ctx, id, false);
        }
    }
}

fn set_celebrating(ctx: &mut Ctx, id: u64, on: bool) {
    let Some(mob) = ctx.mobs.get_mut(id) else {
        return;
    };
    mob.base.set_flag_two(FLAG_CELEBRATING, on);
    ctx.sync_mob(id, &[crate::entity_interact::state::keys::FLAGS_TWO]);
}
