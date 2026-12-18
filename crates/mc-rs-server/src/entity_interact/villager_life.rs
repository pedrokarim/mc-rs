//! Vie des villageois : points d'intérêt (lit, cloche, poste de travail), emploi du temps, sommeil et
//! réapprovisionnement au poste.
//!
//! Relevés sur BDS 1.26.66.1 (villageois invoqués sur un monde plat, avec et sans lit, poste et cloche) :
//! - recherche locale toutes les 3 à 5 s (`minecraft:dweller`), puis partage des points découverts
//!   dans le village (`poi`) ; un village a besoin d'un lit pour se former ;
//! - prise d'un point : cinq particules « villageois content » (`ParticleIds::VILLAGER_HAPPY`) autour du
//!   villageois et cinq sur le bloc ; prise d'un poste par un sans-métier : SetActorData {2 métier,
//!   102 niveau maximal 4, 68 partenaire de commerce 0} ; poste détruit : cinq particules « villageois
//!   fâché » autour du villageois, au même tick, et SetActorData {2: 0} si le villageois n'a jamais
//!   commercé ; celui qui a commercé garde son métier et reprend un poste du même métier ;
//! - lit pris par la tête (bloc visé par `/setblock bed`) ; un lit cassé donne les mêmes particules
//!   « fâché » qu'un poste ;
//! - coucher à moins de 1,6 bloc du centre d'une moitié du lit : téléporté (ForceMove) au centre de la tête
//!   reculé de 0,625 vers le pied, 0,6 au-dessus du bloc, lacet `direction × 90 + 180`, puis SetActorData
//!   {53: 1, 54: 0,3, drapeau SLEEPING} (`sleep_collider_width`, `sleep_collider_height`, `sleep_y_offset`) ;
//! - réveil au tick où l'emploi du temps quitte le lit (`/time set 1000`) : posé 0,5 au-dessus d'une case
//!   voisine de la tête, sur le côté, et SetActorData {53: 0,6, 54: 1,9, drapeau baissé} ;
//! - réapprovisionnement à l'arrivée au poste au début d'une période de travail (`minecraft:behavior.work`,
//!   `on_arrival` → `minecraft:resupply_trades`) : 8 échanges faits restent faits 20 s plus tard au poste,
//!   ils sont rendus après un rassemblement puis un retour au travail ;
//! - montée de niveau : clés 101 et 103 au tick de l'échange, aucun UpdateTrade, puis Régénération I de
//!   10 s environ 450 ms après la fermeture de l'écran (clé 131), précédée de l'ActorEvent 23 si le
//!   villageois a un lit.
//!
//! Rejoué sur mc-rs avec les mêmes scénarios (`vill1`, `vill2`, `vill3`, `vill5`) : mêmes paquets, mêmes
//! positions de sommeil et de réveil, mêmes délais à une seconde près (tirages au hasard des deux côtés).

mod births;
mod mingle;
pub(crate) mod poi;

pub(crate) use poi::{Kind as PoiKind, Point as PoiPoint, SavedDweller, SavedVillage, Villages};

use std::collections::BTreeMap;

use rand::seq::SliceRandom;
use rand::Rng;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::MetadataValue;
use mc_rs_proto::packets::world::LevelEvent;

use super::state::{keys, set_meta, types, Profession};
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};

/// `ParticleIds::VILLAGER_ANGRY` et `VILLAGER_HAPPY` (BedrockProtocol), envoyés en LevelEvent 2009.
const VILLAGER_ANGRY: i32 = 40;
const VILLAGER_HAPPY: i32 = 41;
/// Particules de chaque nuage (BDS : cinq).
const PARTICLES: usize = 5;

/// Délai maximal de l'emploi du temps (`minecraft:scheduler`, `max_delay_secs` 10), en ticks de jeu.
const SCHEDULE_MAX_DELAY: u32 = 200;

/// Distance (carrée) au centre d'une moitié du lit sous laquelle le villageois se couche.
const BED_REACH_SQ: f64 = 1.6 * 1.6;
/// Distance (carrée, horizontale) au centre du poste sous laquelle le villageois y est arrivé (BDS
/// s'arrête à 1,26 bloc du composteur).
const WORK_REACH_SQ: f64 = 1.3 * 1.3;
/// Multiplicateurs de vitesse des comportements de l'emploi du temps (`villager_v2.json`).
const WORK_SPEED: f32 = 0.5;
const SLEEP_SPEED: f32 = 0.6;
const MINGLE_SPEED: f32 = 0.5;

/// Recul du dormeur depuis le centre de la tête vers le pied, et hauteur au-dessus du bloc.
const SLEEP_BACK: f32 = 0.625;
const SLEEP_Y_OFFSET: f32 = 0.6;
/// Boîte du dormeur (`sleep_collider_width`, `sleep_collider_height`).
const SLEEP_COLLIDER: (f32, f32) = (1.0, 0.3);
/// Drapeau SLEEPING (gophertunnel `EntityDataFlagSleeping`, 76), bit 12 de la clé 92 chez BDS.
const SLEEPING_FLAG: u32 = 76;

/// Activité de l'emploi du temps (événements `minecraft:schedule_*` de `villager_v2.json`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Wander,
    Work,
    Gather,
    Home,
    Bed,
    Play,
}

/// État de vie d'un villageois.
#[derive(Clone, Debug, Default)]
pub struct Life {
    pub activity: Activity,
    /// Activité suivante et ticks de jeu avant qu'elle commence (délai de l'emploi du temps).
    pending: Option<(Activity, u32)>,
    dweller: poi::Dweller,
    /// Partenaire ou répit du rassemblement.
    mingle: mingle::Mingle,
    /// Tête du lit où le villageois dort.
    pub sleeping: Option<[i32; 3]>,
    /// Arrivé au poste pendant la période de travail en cours.
    at_work: bool,
    /// Game ticks spent at the job site since arriving, for the work records of the village (`births`).
    work_ticks: u32,
    /// Montée de niveau pendant le commerce en cours.
    levelled: bool,
    /// Ticks de jeu avant la Régénération de la montée de niveau.
    regen_in: Option<u32>,
}

/// Délai entre la fermeture de l'écran de commerce et la Régénération d'un villageois monté de niveau,
/// en ticks de jeu : 450, 429 et 453 ms relevés sur BDS 1.26.66.1 (`vill3.json`, `vill5.json`), que
/// l'écran ait été fermé 1 s ou 30 s après l'échange qui fait monter.
const LEVEL_UP_REGEN_DELAY: u32 = 9;
/// Régénération I de 10 s (clé 131 à 20 puis 0 après 9,98 s).
const LEVEL_UP_REGEN_TICKS: i32 = 200;
/// `ActorEvent::VILLAGER_HAPPY` (BedrockProtocol).
const ACTOR_EVENT_VILLAGER_HAPPY: u32 = 23;

/// Village dont le villageois est habitant.
pub(crate) fn village_of(data: &super::state::VillagerData) -> Option<u64> {
    data.life.dweller.village()
}

/// Échange qui fait monter le villageois de niveau.
pub fn on_level_up(data: &mut super::state::VillagerData) {
    data.life.levelled = true;
}

/// Écran de commerce fermé : un villageois monté de niveau pendant le commerce reçoit Régénération I
/// peu après.
pub fn on_trade_closed(data: &mut super::state::VillagerData) {
    if std::mem::take(&mut data.life.levelled) {
        data.life.regen_in = Some(LEVEL_UP_REGEN_DELAY);
    }
}

/// Activité de l'emploi du temps à l'heure `time` (0 à 23 999, `hourly_clock_time`). Groupes de
/// `villager_v2.json` : `child_schedule` pour le petit, `jobless_schedule` pour le simplet,
/// `work_schedule` (et ceux du fermier, du pêcheur, du bibliothécaire, aux mêmes heures) pour un villageois
/// qui a pris un poste, `basic_schedule` sinon.
pub fn activity_at(time: i32, baby: bool, profession: Profession, employed: bool) -> Activity {
    let t = time.rem_euclid(24_000);
    if baby {
        return match t {
            0..11_000 => Activity::Play,
            11_000..12_000 => Activity::Home,
            _ => Activity::Bed,
        };
    }
    if profession == Profession::Nitwit {
        return match t {
            2_000..13_000 => Activity::Wander,
            13_000..14_000 => Activity::Home,
            _ => Activity::Bed,
        };
    }
    let day = if employed {
        Activity::Work
    } else {
        Activity::Wander
    };
    match t {
        0..8_000 | 10_000..11_000 => day,
        8_000..10_000 => Activity::Gather,
        11_000..12_000 => Activity::Home,
        _ => Activity::Bed,
    }
}

/// Métier donné par un événement `minecraft:become_<métier>` de `villager_v2.json`.
fn profession_for_event(event: &str) -> Option<Profession> {
    Some(match event.strip_prefix("minecraft:become_")? {
        "unskilled" => Profession::Unskilled,
        "farmer" => Profession::Farmer,
        "fisherman" => Profession::Fisherman,
        "sheperd" => Profession::Shepherd,
        "fletcher" => Profession::Fletcher,
        "librarian" => Profession::Librarian,
        "cartographer" => Profession::Cartographer,
        "cleric" => Profession::Cleric,
        "armorer" => Profession::Armorer,
        "weaponsmith" => Profession::Weaponsmith,
        "toolsmith" => Profession::Toolsmith,
        "butcher" => Profession::Butcher,
        "leatherworker" => Profession::Leatherworker,
        "mason" => Profession::Mason,
        _ => return None,
    })
}

/// Tirage de `minecraft:entity_spawned` pour l'adulte : treize métiers et le simplet, de même poids.
const SPAWN_PROFESSIONS: [Profession; 14] = [
    Profession::Farmer,
    Profession::Fisherman,
    Profession::Shepherd,
    Profession::Fletcher,
    Profession::Librarian,
    Profession::Cartographer,
    Profession::Cleric,
    Profession::Armorer,
    Profession::Weaponsmith,
    Profession::Toolsmith,
    Profession::Butcher,
    Profession::Leatherworker,
    Profession::Mason,
    Profession::Nitwit,
];

/// Donne au villageois le métier `profession` et les métadonnées qui vont avec. Relevé sur BDS 1.26.66.1 :
/// un villageois qui commerce (`minecraft:economy_trade_table`) porte la clé 102 à 4 et la clé 68 ; le
/// sans-métier et le simplet ont 102 à 0 et pas de clé 68. Renvoie les clés changées : BDS n'envoie
/// qu'elles (`{2: 1}` quand un fermier reprend son composteur).
pub fn set_profession(mob: &mut MobEntity, profession: Profession) -> Vec<u32> {
    const KEYS: [u32; 3] = [keys::VARIANT, keys::MAX_TRADE_TIER, keys::TRADE_TARGET];
    let snapshot = |mob: &MobEntity| {
        KEYS.map(|key| {
            mob.base
                .metadata
                .iter()
                .find(|(k, _, _)| *k == key)
                .map(|(_, _, v)| v.clone())
        })
    };
    let before = snapshot(mob);
    let Some(data) = mob.state.villager.as_mut() else {
        return Vec::new();
    };
    if data.profession != profession {
        data.offers.clear();
        data.generated_tiers = 0;
    }
    data.profession = profession;
    let base = &mut mob.base;
    let variant = MetadataValue::Int(profession as i32);
    set_meta(base, keys::VARIANT, types::INT, variant);
    if matches!(profession, Profession::Unskilled | Profession::Nitwit) {
        set_meta(
            base,
            keys::MAX_TRADE_TIER,
            types::INT,
            MetadataValue::Int(0),
        );
        base.metadata.retain(|(k, _, _)| *k != keys::TRADE_TARGET);
    } else {
        set_meta(
            base,
            keys::MAX_TRADE_TIER,
            types::INT,
            MetadataValue::Int(4),
        );
        let partner = MetadataValue::Long(0);
        if !base
            .metadata
            .iter()
            .any(|(k, _, _)| *k == keys::TRADE_TARGET)
        {
            set_meta(base, keys::TRADE_TARGET, types::LONG, partner);
        }
    }
    let after = snapshot(mob);
    KEYS.into_iter()
        .zip(before.into_iter().zip(after))
        .filter(|(_, (b, a))| b != a)
        .map(|(key, _)| key)
        .collect()
}

/// Sans événement, l'invocation d'un villageois joue `minecraft:entity_spawned`, qui fait un petit une
/// fois sur vingt (poids 5 contre 95). À tirer avant l'apparition.
///
/// `minecraft:entity_born` (et `minecraft:as_baby` du zombie-villageois) donne toujours un petit. Le
/// zombie-villageois invoqué sans événement est petit 500 fois sur 10 000 (425 petits et 75 petits
/// chevaucheurs, `zombie_villager_v2.json`).
// shortcut: le petit zombie-villageois chevaucheur (`jockey`) est invoqué sans monture, à faire avec les
// chevaucheurs des zombies.
pub fn summoned_baby(kind: MobKind, event: Option<&str>, rng: &mut impl Rng) -> bool {
    match (kind, event) {
        (MobKind::Villager | MobKind::ZombieVillager, Some("minecraft:entity_born")) => true,
        (MobKind::ZombieVillager, Some("minecraft:as_baby")) => true,
        (MobKind::Villager, None | Some("minecraft:entity_spawned")) => rng.gen_range(0..100) < 5,
        (MobKind::ZombieVillager, None | Some("minecraft:entity_spawned")) => {
            rng.gen_range(0..10_000) < 500
        }
        // skeleton_horse.json de bedrock-samples 1.26.70.3 : petit 9 fois sur 45 (36 adultes) ; un petit relevé sur BDS
        // (`entites/invocation-skeleton_horse`).
        (MobKind::SkeletonHorse, None | Some("minecraft:entity_spawned")) => {
            rng.gen_range(0..45) < 9
        }
        // wolf.json de bedrock-samples 1.26.70.3 (`minecraft:spawn_wild_baby_or_adult`) : petit une fois sur dix ; un
        // louveteau relevé sur BDS (`objets/equipement-de-monture-wolf_armor`).
        (MobKind::Wolf, None | Some("minecraft:entity_spawned")) => rng.gen_range(0..10) < 1,
        // Any other species whose `minecraft:entity_born` adds a young's group (chicken, cow…): BDS 1.26.70.3 gives a
        // chick at scale 0.5 (`butin-petits/poussin`).
        (_, Some("minecraft:entity_born")) => crate::mob_definitions::get(kind.actor_type())
            .and_then(|d| d.baby.as_ref())
            .is_some_and(|baby| baby.born),
        _ => false,
    }
}

/// Événement d'apparition d'un villageois invoqué (`/summon villager … <événement>`). Sans événement, BDS
/// joue `minecraft:entity_spawned` : apparence tirée parmi six, et pour l'adulte un métier tiré parmi
/// quatorze (dix villageois invoqués sur BDS 1.26.66.1 : dix adultes, neuf métiers différents, clé 102
/// à 4). Un événement `minecraft:become_<métier>` remplace ce tirage (apparence 0).
pub fn apply_spawn_event(
    mob: &mut MobEntity,
    event: Option<&str>,
    biome_tags: &[String],
    rng: &mut impl Rng,
) {
    if matches!(event, None | Some("minecraft:entity_spawned")) {
        set_biome_mark(mob, biome_tags);
    }
    if mob.kind == MobKind::ZombieVillager {
        zombie_villager_spawn_event(mob, event, rng);
        return;
    }
    if mob.kind != MobKind::Villager {
        return;
    }
    match event {
        None | Some("minecraft:entity_spawned") => {
            let skin = MetadataValue::Int(rng.gen_range(0..6));
            set_meta(&mut mob.base, keys::SKIN_ID, types::INT, skin);
            if !mob.baby {
                let profession = SPAWN_PROFESSIONS[rng.gen_range(0..SPAWN_PROFESSIONS.len())];
                let _ = set_profession(mob, profession);
            }
        }
        Some(event) => {
            if let Some(profession) = profession_for_event(event) {
                let _ = set_profession(mob, profession);
            }
        }
    }
}

/// Peau du biome (`minecraft:mark_variant`, clé 43) que posent `minecraft:entity_spawned` de `villager_v2.json` et
/// `minecraft:add_biome_and_skin` de `zombie_villager_v2.json` : désert ou mesa 1, jungle 2, savane 3, froid 4,
/// marais 5, taïga 6 ; les plaines gardent la valeur par défaut 0, jamais envoyée. Un événement de métier
/// (`minecraft:become_<métier>`) ne la pose pas.
fn set_biome_mark(mob: &mut MobEntity, biome_tags: &[String]) {
    if !matches!(mob.kind, MobKind::Villager | MobKind::ZombieVillager) {
        return;
    }
    if let Some(mark) = crate::structure_mobs::villager_biome_type(biome_tags) {
        set_meta(
            &mut mob.base,
            keys::MARK_VARIANT,
            types::INT,
            MetadataValue::Int(mark),
        );
    }
}

/// Événement d'apparition d'un zombie-villageois invoqué (`zombie_villager_v2.json`) : sans événement,
/// `minecraft:entity_spawned` tire pour l'adulte un métier parmi quinze de même poids (sans métier et simplet
/// compris), puis `minecraft:add_biome_and_skin` une apparence parmi six ; `minecraft:become_cleric` donne le
/// métier de prêtre (variante 7 relevée sur BDS 1.26.70.3, apparence 0).
fn zombie_villager_spawn_event(mob: &mut MobEntity, event: Option<&str>, rng: &mut impl Rng) {
    let profession = match event {
        None | Some("minecraft:entity_spawned") => {
            let skin = MetadataValue::Int(rng.gen_range(0..6));
            set_meta(&mut mob.base, keys::SKIN_ID, types::INT, skin);
            if mob.baby {
                return;
            }
            ZOMBIE_SPAWN_PROFESSIONS[rng.gen_range(0..ZOMBIE_SPAWN_PROFESSIONS.len())]
        }
        // Seul événement de métier de la définition.
        Some("minecraft:become_cleric") => Profession::Cleric,
        Some(_) => return,
    };
    let variant = MetadataValue::Int(profession as i32);
    set_meta(&mut mob.base, keys::VARIANT, types::INT, variant);
}

/// Tirage de `minecraft:entity_spawned` du zombie-villageois adulte : les quinze métiers, même poids.
const ZOMBIE_SPAWN_PROFESSIONS: [Profession; 15] = [
    Profession::Unskilled,
    Profession::Nitwit,
    Profession::Farmer,
    Profession::Fisherman,
    Profession::Shepherd,
    Profession::Fletcher,
    Profession::Librarian,
    Profession::Cartographer,
    Profession::Cleric,
    Profession::Armorer,
    Profession::Weaponsmith,
    Profession::Toolsmith,
    Profession::Butcher,
    Profession::Leatherworker,
    Profession::Mason,
];

/// Nuage de cinq particules du villageois. Autour du villageois : ±largeur à l'horizontale, de 1 à
/// 1 + hauteur au-dessus des pieds (relevé : −0,57 à +0,55 et 1,25 à 2,87 pour un villageois de 0,6 × 1,9) ;
/// sur un bloc : ±0,6 autour du centre et de 1 à 2 au-dessus (relevé : 0,24 à 1,18 et 1,0 à 1,94).
fn particles(
    ctx: &mut Ctx,
    dimension: i32,
    center: [f32; 3],
    spread: f32,
    height: f32,
    particle: i32,
) {
    let mut rng = rand::thread_rng();
    for _ in 0..PARTICLES {
        let position = [
            center[0] + rng.gen_range(-spread..=spread),
            center[1] + 1.0 + rng.gen_range(0.0..=height),
            center[2] + rng.gen_range(-spread..=spread),
        ];
        let payload = LevelEvent {
            event_id: LevelEvent::PARTICLE_PROJECTILE_HIT,
            position,
            event_data: particle,
        }
        .encode();
        ctx.send_dimension(dimension, packet_id::LEVEL_EVENT, &payload);
    }
}

fn around_villager(ctx: &mut Ctx, mob: (i32, [f32; 3]), particle: i32) {
    let (width, height) = MobKind::Villager.size();
    particles(ctx, mob.0, mob.1, width, height, particle);
}

fn on_block(ctx: &mut Ctx, dimension: i32, block: [i32; 3]) {
    let center = [
        block[0] as f32 + 0.5,
        block[1] as f32,
        block[2] as f32 + 0.5,
    ];
    particles(ctx, dimension, center, 0.6, 1.0, VILLAGER_HAPPY);
}

/// Direction de la tête depuis le pied, valeur `direction` du lit (0 sud, 1 ouest, 2 nord, 3 est).
fn bed_direction(direction: i32) -> [i32; 2] {
    match direction.rem_euclid(4) {
        0 => [0, 1],
        1 => [-1, 0],
        2 => [0, -1],
        _ => [1, 0],
    }
}

/// Tête de lit : sa direction.
fn bed_head(id: u32) -> Option<i32> {
    use crate::block::{bed, state};
    (bed::is_bed(id) && bed::is_head(id))
        .then(|| state::get_int(id, "direction"))
        .flatten()
}

/// Case libre (sol solide, pieds et tête libres) voisine de `block` la plus proche de `from`, centre et
/// pieds.
fn free_neighbour(
    cache: &crate::world::chunk_cache::ChunkCache,
    blocks: &[[i32; 3]],
    from: [f32; 3],
) -> Option<[f64; 3]> {
    let solid = |p: [i32; 3]| {
        cache
            .peek_block(p[0], p[1], p[2])
            .is_none_or(crate::block::physics::is_solid)
    };
    let mut best: Option<(f64, [f64; 3])> = None;
    for block in blocks {
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let p = [block[0] + dx, block[1], block[2] + dz];
            if blocks.contains(&p)
                || solid(p)
                || solid([p[0], p[1] + 1, p[2]])
                || !solid([p[0], p[1] - 1, p[2]])
            {
                continue;
            }
            let center = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
            let d = (center[0] - from[0] as f64).powi(2) + (center[2] - from[2] as f64).powi(2);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, center));
            }
        }
    }
    best.map(|(_, c)| c)
}

fn horizontal_sq(a: [f32; 3], block: [i32; 3]) -> f64 {
    let dx = a[0] as f64 - (block[0] as f64 + 0.5);
    let dz = a[2] as f64 - (block[2] as f64 + 0.5);
    dx * dx + dz * dz
}

/// Pied du lit dont `head` est la tête.
fn bed_foot(head: [i32; 3], direction: i32) -> [i32; 3] {
    let [dx, dz] = bed_direction(direction);
    [head[0] - dx, head[1], head[2] - dz]
}

/// Couche le villageois dans le lit `head`.
fn lie_down(mob: &mut MobEntity, head: [i32; 3], direction: i32) {
    let [dx, dz] = bed_direction(direction);
    mob.base.position = [
        head[0] as f32 + 0.5 - dx as f32 * SLEEP_BACK,
        head[1] as f32 + SLEEP_Y_OFFSET,
        head[2] as f32 + 0.5 - dz as f32 * SLEEP_BACK,
    ];
    let yaw = (direction.rem_euclid(4) * 90 + 180).rem_euclid(360) as f32;
    mob.base.yaw = yaw;
    mob.base.head_yaw = yaw;
    mob.base.body_yaw = yaw;
    mob.base.velocity = [0.0; 3];
    mob.net.force_move = true;
    set_collider(mob, SLEEP_COLLIDER, true);
    if let Some(data) = mob.state.villager.as_mut() {
        data.life.sleeping = Some(head);
    }
}

/// Réveille le villageois : posé 0,5 au-dessus d'une case libre sur le côté de la tête du lit.
fn wake_up(mob: &mut MobEntity, cache: &crate::world::chunk_cache::ChunkCache) {
    let Some(head) = mob
        .state
        .villager
        .as_mut()
        .and_then(|d| d.life.sleeping.take())
    else {
        return;
    };
    let direction = cache
        .peek_block(head[0], head[1], head[2])
        .and_then(bed_head)
        .unwrap_or(0);
    let [dx, dz] = bed_direction(direction);
    let mut sides = [[dz, -dx], [-dz, dx]];
    sides.shuffle(&mut rand::thread_rng());
    let free = |p: [i32; 3]| {
        cache
            .peek_block(p[0], p[1], p[2])
            .is_some_and(|id| !crate::block::physics::is_solid(id))
    };
    let side = sides
        .into_iter()
        .map(|[sx, sz]| [head[0] + sx, head[1], head[2] + sz])
        .find(|p| free(*p) && free([p[0], p[1] + 1, p[2]]))
        .unwrap_or([head[0], head[1] + 1, head[2]]);
    mob.base.position = [
        side[0] as f32 + 0.5,
        side[1] as f32 + 0.5,
        side[2] as f32 + 0.5,
    ];
    let size = mob.kind.size();
    set_collider(mob, size, false);
}

/// Boîte de collision (clés 53 et 54) et drapeau SLEEPING.
fn set_collider(mob: &mut MobEntity, (width, height): (f32, f32), sleeping: bool) {
    let base = &mut mob.base;
    set_meta(base, 53, types::FLOAT, MetadataValue::Float(width));
    set_meta(base, 54, types::FLOAT, MetadataValue::Float(height));
    let bit = 1_i64 << (SLEEPING_FLAG - 64);
    let flags = base
        .metadata
        .iter()
        .find_map(|(k, _, v)| match (k, v) {
            (&keys::FLAGS_TWO, MetadataValue::Long(f)) => Some(*f),
            _ => None,
        })
        .unwrap_or(0);
    let flags = if sleeping { flags | bit } else { flags & !bit };
    set_meta(
        base,
        keys::FLAGS_TWO,
        types::LONG,
        MetadataValue::Long(flags),
    );
}

/// Remet à zéro les échanges faits : `minecraft:resupply_trades`.
fn resupply(mob: &mut MobEntity) {
    if let Some(data) = mob.state.villager.as_mut() {
        for offer in &mut data.offers {
            offer.uses = 0;
        }
    }
}

/// Ce qu'un tick a changé pour un villageois.
#[derive(Default)]
struct Outcome {
    keys: Vec<u32>,
    claimed: Option<[i32; 3]>,
    angry: bool,
    /// The villager worked at its job site this tick (`births`).
    worked: bool,
}

/// Un tick de jeu de la vie des villageois.
pub fn tick(ctx: &mut Ctx, game_tick: u64) {
    let time = crate::world_clock::current_time();
    let mut dimensions = BTreeMap::<i32, Vec<(u64, Outcome)>>::new();
    for mob in ctx.mobs.all() {
        if mob.kind == MobKind::Villager && mob.state.villager.is_some() && mob.health() > 0.0 {
            dimensions
                .entry(mob.base.dimension)
                .or_default()
                .push((mob.base.entity_runtime_id, Outcome::default()));
        }
    }
    // A village without villagers still ticks: BDS removes it once its beds are gone and keeps its cat clock.
    for dimension in ctx.mobs.villages.keys() {
        dimensions.entry(*dimension).or_default();
    }
    for (dimension, mut residents) in dimensions {
        let Some(cache) = ctx
            .connections
            .values()
            .find(|c| c.is_in_game() && c.current_dimension == dimension)
            .map(|c| c.chunk_cache_handle())
        else {
            continue;
        };
        let Ok(cache_guard) = cache.lock() else {
            continue;
        };
        residents.sort_unstable_by_key(|(id, _)| *id);
        let mut villages = ctx.mobs.villages.remove(&dimension).unwrap_or_default();
        poi::update(
            ctx.mobs,
            &mut villages,
            &cache_guard,
            &mut residents,
            game_tick,
        );
        let births = births::update(
            &mut villages,
            ctx.mobs,
            &cache_guard,
            dimension,
            game_tick,
            &mut rand::thread_rng(),
        );
        let difficulty = cache_guard.block_updates.rules.difficulty;
        ctx.mobs.villages.insert(dimension, villages);
        for (id, outcome) in &mut residents {
            if let Some(mob) = ctx.mobs.get_mut(*id) {
                update_schedule(mob, &cache_guard, time, outcome);
            }
            let village = ctx
                .mobs
                .get(*id)
                .and_then(|mob| mob.state.villager.as_ref())
                .and_then(|data| data.life.dweller.village());
            if let (true, Some(village)) = (outcome.worked, village) {
                if let Some(villages) = ctx.mobs.villages.get_mut(&dimension) {
                    villages.record_work(village, *id, game_tick);
                }
            }
        }
        mingle::update(ctx.mobs, &residents, game_tick);
        for (id, _) in &residents {
            let Some(mob) = ctx.mobs.get(*id) else {
                continue;
            };
            let routine = routine(mob, &cache_guard);
            ctx.mobs.set_routine(*id, routine);
        }
        drop(cache_guard);
        for birth in births {
            spawn_birth(ctx, dimension, birth, difficulty);
        }
        for (id, outcome) in residents {
            level_up_regen(ctx, id);
            let Some(mob) = ctx.mobs.get(id) else {
                continue;
            };
            let at = (dimension, mob.base.position);
            if outcome.angry {
                around_villager(ctx, at, VILLAGER_ANGRY);
            }
            if let Some(block) = outcome.claimed {
                around_villager(ctx, at, VILLAGER_HAPPY);
                on_block(ctx, dimension, block);
            }
            if !outcome.keys.is_empty() {
                ctx.sync_mob(id, &outcome.keys);
            }
        }
    }
}

/// A golem or a cat the village spawns (`births`); a cat takes the coat of its spawn event, a golem joins the
/// village as its defender.
fn spawn_birth(ctx: &mut Ctx, dimension: i32, birth: births::Birth, difficulty: i32) {
    let mut mob = MobEntity::spawn(birth.kind, birth.feet);
    mob.base.dimension = dimension;
    mob.spawned_in_world(&[], difficulty);
    if birth.kind == MobKind::Cat {
        let variant = crate::structure_mobs::cat_variant(birth.midnight, &mut rand::thread_rng());
        set_meta(
            &mut mob.base,
            keys::VARIANT,
            types::INT,
            MetadataValue::Int(variant),
        );
    }
    let id = mob.base.entity_runtime_id;
    ctx.mobs.insert(mob);
    ctx.mobs.set_dimension(id, dimension);
    if birth.kind == MobKind::IronGolem {
        if let Some(villages) = ctx.mobs.villages.get_mut(&dimension) {
            villages.add_golem(birth.village, id);
        }
    }
}

/// Regeneration from a level up, on its tick.
fn level_up_regen(ctx: &mut Ctx, id: u64) {
    let Some(data) = ctx.mobs.get_mut(id).and_then(|m| m.state.villager.as_mut()) else {
        return;
    };
    match data.life.regen_in {
        Some(n) if n > 1 => {
            data.life.regen_in = Some(n - 1);
            return;
        }
        Some(_) => data.life.regen_in = None,
        None => return,
    }
    // ActorEvent VILLAGER_HAPPY before the effect when the villager has a bed: seen three times on BDS (bed
    // and workstation, bed alone), never for a villager without a bed (`vill3`, `vill5`, `vill7`).
    if data.bed.is_some() {
        ctx.actor_event(id, ACTOR_EVENT_VILLAGER_HAPPY, 0);
    }
    let effect = crate::effects::EffectInstance::new(
        crate::effects::EffectKind::Regeneration,
        LEVEL_UP_REGEN_TICKS,
        0,
    );
    let Some(outcome) = ctx.mobs.add_effect(id, effect, 1.0) else {
        return;
    };
    let Some(unique) = ctx.mobs.get(id).map(|m| m.base.entity_unique_id) else {
        return;
    };
    for (packet, bytes) in &outcome.packets {
        ctx.send_viewers(unique, *packet, bytes);
    }
}

/// Emploi du temps et sommeil d'un villageois pour un tick de jeu.
fn update_schedule(
    mob: &mut MobEntity,
    cache: &crate::world::chunk_cache::ChunkCache,
    time: i32,
    out: &mut Outcome,
) {
    let baby = mob.baby;
    let feet = mob.base.position;
    let Some(data) = mob.state.villager.as_mut() else {
        return;
    };
    // Emploi du temps : changement après le délai du `minecraft:scheduler`, réveil immédiat.
    let wanted = activity_at(time, baby, data.profession, data.workstation.is_some());
    if wanted != data.life.activity {
        match data.life.pending {
            Some((next, 0)) if next == wanted => {
                data.life.activity = wanted;
                data.life.pending = None;
                data.life.at_work = false;
            }
            Some((next, delay)) if next == wanted => data.life.pending = Some((next, delay - 1)),
            _ => {
                let delay = rand::thread_rng().gen_range(0..=SCHEDULE_MAX_DELAY);
                data.life.pending = Some((wanted, delay));
            }
        }
    } else {
        data.life.pending = None;
    }
    let sleeping = data.life.sleeping;
    let activity = data.life.activity;
    if let Some(head) = sleeping {
        let bed_gone = data.bed != Some(head);
        if wanted != Activity::Bed || bed_gone {
            data.life.activity = wanted;
            data.life.pending = None;
            wake_up(mob, cache);
            out.keys.extend([53, 54, keys::FLAGS_TWO]);
        }
        return;
    }
    let (bed, workstation, at_work) = (data.bed, data.workstation, data.life.at_work);
    match activity {
        Activity::Bed => {
            if let Some(head) = bed {
                let direction = cache
                    .peek_block(head[0], head[1], head[2])
                    .and_then(bed_head)
                    .unwrap_or(0);
                let foot = bed_foot(head, direction);
                let near = [head, foot].iter().any(|half| {
                    let dy = feet[1] as f64 - half[1] as f64;
                    horizontal_sq(feet, *half) + dy * dy <= BED_REACH_SQ
                });
                if near && mob.base.on_ground {
                    lie_down(mob, head, direction);
                    out.keys.extend([53, 54, keys::FLAGS_TWO]);
                }
            }
        }
        Activity::Work => {
            if let Some(ws) = workstation {
                if !at_work && horizontal_sq(feet, ws) <= WORK_REACH_SQ {
                    resupply(mob);
                    if let Some(data) = mob.state.villager.as_mut() {
                        data.life.at_work = true;
                        data.life.work_ticks = 0;
                    }
                    out.worked = true;
                } else if at_work {
                    if let Some(data) = mob.state.villager.as_mut() {
                        data.life.work_ticks += 1;
                        out.worked = data
                            .life
                            .work_ticks
                            .is_multiple_of(births::WORK_RECORD_INTERVAL);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Cible de marche de l'emploi du temps : case libre voisine du poste, de la cloche ou du lit, et vitesse.
fn routine(
    mob: &MobEntity,
    cache: &crate::world::chunk_cache::ChunkCache,
) -> Option<crate::ai::memory::Routine> {
    let data = mob.state.villager.as_ref()?;
    if data.life.sleeping.is_some() {
        return None;
    }
    let feet = mob.base.position;
    let speed = |multiplier: f32| mob.kind.movement_speed() * multiplier;
    let (blocks, reach_sq, multiplier) = match data.life.activity {
        Activity::Work => (vec![data.workstation?], WORK_REACH_SQ, WORK_SPEED),
        Activity::Gather => match data.life.mingle {
            mingle::Mingle::Cooldown { .. } => return None,
            mingle::Mingle::Partner { at, walker, .. } => {
                let eye = f64::from(crate::ai::controller::eye_height(mob.kind));
                // Celui qui attendait le premier marche vers l'autre ; l'autre reste sur place et le regarde.
                return Some(crate::ai::memory::Routine {
                    target: walker.then_some(at),
                    speed: speed(MINGLE_SPEED),
                    look: Some([at[0], at[1] + eye, at[2]]),
                    stop_sq: walker.then_some(mingle::REACH_SQ),
                });
            }
            mingle::Mingle::Free | mingle::Mingle::Waiting { .. } => {
                let bell = data.bell?;
                // Arrivé à 7 blocs du centre de la cloche : la marche s'arrête, il glisse puis attend.
                if mingle::at_bell(feet.map(f64::from), bell) {
                    return Some(crate::ai::memory::Routine {
                        target: None,
                        speed: speed(MINGLE_SPEED),
                        look: None,
                        stop_sq: None,
                    });
                }
                (vec![bell], 0.0, MINGLE_SPEED)
            }
        },
        Activity::Bed => {
            let head = data.bed?;
            let direction = cache
                .peek_block(head[0], head[1], head[2])
                .and_then(bed_head)
                .unwrap_or(0);
            (vec![head, bed_foot(head, direction)], 0.0, SLEEP_SPEED)
        }
        _ => return None,
    };
    if reach_sq > 0.0 && horizontal_sq(feet, blocks[0]) <= reach_sq {
        return Some(crate::ai::memory::Routine {
            target: None,
            speed: speed(multiplier),
            look: None,
            stop_sq: None,
        });
    }
    Some(crate::ai::memory::Routine {
        target: free_neighbour(cache, &blocks, feet),
        speed: speed(multiplier),
        look: None,
        stop_sq: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_follow_the_definition() {
        let adult = |t, employed| activity_at(t, false, Profession::Farmer, employed);
        assert_eq!(adult(1_000, true), Activity::Work);
        assert_eq!(adult(1_000, false), Activity::Wander);
        assert_eq!(adult(9_000, true), Activity::Gather);
        assert_eq!(adult(10_500, true), Activity::Work);
        assert_eq!(adult(11_500, true), Activity::Home);
        assert_eq!(adult(13_000, true), Activity::Bed);
        assert_eq!(adult(23_999, false), Activity::Bed);
        let nitwit = |t| activity_at(t, false, Profession::Nitwit, false);
        assert_eq!(nitwit(1_000), Activity::Bed);
        assert_eq!(nitwit(13_500), Activity::Home);
        assert_eq!(nitwit(12_000), Activity::Wander);
        assert_eq!(
            activity_at(5_000, true, Profession::Unskilled, false),
            Activity::Play
        );
    }

    /// Positions relevées sur BDS 1.26.66.1 pour les quatre directions (`/setblock` vise la tête).
    #[test]
    fn sleeper_lies_where_bds_puts_it() {
        for (head, direction, spot, yaw) in [
            ([0, -60, 10], 0, [0.5, -59.4, 9.875], 180.0),
            ([16, -60, 10], 1, [17.125, -59.4, 10.5], 270.0),
            ([0, -60, 26], 2, [0.5, -59.4, 27.125], 0.0),
            ([16, -60, 26], 3, [15.875, -59.4, 26.5], 90.0),
        ] {
            let mut mob = MobEntity::spawn(MobKind::Villager, [0.0, -60.0, 0.0]);
            lie_down(&mut mob, head, direction);
            for (got, want) in mob.base.position.iter().zip(spot) {
                assert!((got - want).abs() < 1e-4, "{direction}");
            }
            assert_eq!(mob.base.yaw, yaw);
            assert!(mob.state.sleeping());
        }
        assert_eq!(bed_foot([0, -60, 10], 0), [0, -60, 9]);
        assert_eq!(bed_foot([16, -60, 10], 1), [17, -60, 10]);
    }

    #[test]
    fn spawned_villagers_take_the_biome_mark() {
        let mark = |mob: &MobEntity| super::super::state::meta_int(&mob.base, keys::MARK_VARIANT);
        let desert = ["desert".to_string(), "overworld".to_string()];
        let mut rng = rand::thread_rng();
        let mut mob = MobEntity::spawn(MobKind::Villager, [0.0, 64.0, 0.0]);
        apply_spawn_event(&mut mob, None, &desert, &mut rng);
        assert_eq!(mark(&mob), Some(1));
        let mut zombie = MobEntity::spawn(MobKind::ZombieVillager, [0.0, 64.0, 0.0]);
        apply_spawn_event(&mut zombie, None, &desert, &mut rng);
        assert_eq!(mark(&zombie), Some(1));
        let mut librarian = MobEntity::spawn(MobKind::Villager, [0.0, 64.0, 0.0]);
        apply_spawn_event(
            &mut librarian,
            Some("minecraft:become_librarian"),
            &desert,
            &mut rng,
        );
        assert_eq!(mark(&librarian).unwrap_or(0), 0);
    }

    #[test]
    fn professions_carry_bds_trade_keys() {
        let meta = |mob: &MobEntity, key| {
            mob.base
                .metadata
                .iter()
                .find(|(k, _, _)| *k == key)
                .map(|(_, _, v)| v.clone())
        };
        let mut mob = MobEntity::spawn(MobKind::Villager, [0.0, 64.0, 0.0]);
        let mut rng = rand::thread_rng();
        apply_spawn_event(&mut mob, Some("minecraft:become_unskilled"), &[], &mut rng);
        assert_eq!(
            meta(&mob, keys::MAX_TRADE_TIER),
            Some(MetadataValue::Int(0))
        );
        assert_eq!(meta(&mob, keys::TRADE_TARGET), None);
        apply_spawn_event(&mut mob, Some("minecraft:become_armorer"), &[], &mut rng);
        assert_eq!(meta(&mob, keys::VARIANT), Some(MetadataValue::Int(8)));
        assert_eq!(
            meta(&mob, keys::MAX_TRADE_TIER),
            Some(MetadataValue::Int(4))
        );
        assert_eq!(meta(&mob, keys::TRADE_TARGET), Some(MetadataValue::Long(0)));
    }

    /// BDS (`vill1.json`) : poste cassé, {2: 0} seul ; poste reposé et repris, {2: 1} seul.
    #[test]
    fn regained_workstation_sends_only_the_variant() {
        let mut mob = MobEntity::spawn(MobKind::Villager, [0.0, 64.0, 0.0]);
        let mut rng = rand::thread_rng();
        apply_spawn_event(&mut mob, Some("minecraft:become_unskilled"), &[], &mut rng);
        assert_eq!(
            set_profession(&mut mob, Profession::Farmer),
            vec![keys::VARIANT, keys::MAX_TRADE_TIER, keys::TRADE_TARGET]
        );
        // Perte du poste : métier et variante seuls.
        mob.state.villager.as_mut().unwrap().profession = Profession::Unskilled;
        set_meta(
            &mut mob.base,
            keys::VARIANT,
            types::INT,
            MetadataValue::Int(0),
        );
        assert_eq!(
            set_profession(&mut mob, Profession::Farmer),
            vec![keys::VARIANT]
        );
    }

    /// BDS (`vill3.json`, `vill5.json`) : Régénération 9 ticks après la fermeture de l'écran, seulement si
    /// le villageois est monté de niveau pendant le commerce.
    #[test]
    fn level_up_regeneration_waits_for_the_screen_to_close() {
        let mut data = super::super::state::VillagerData::new(Profession::Armorer, false);
        on_trade_closed(&mut data);
        assert_eq!(data.life.regen_in, None);
        on_level_up(&mut data);
        assert_eq!(data.life.regen_in, None, "rien tant que l'écran est ouvert");
        on_trade_closed(&mut data);
        assert_eq!(data.life.regen_in, Some(LEVEL_UP_REGEN_DELAY));
        assert!(!data.life.levelled);
    }
}
