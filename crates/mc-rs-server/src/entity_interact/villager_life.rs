//! Vie des villageois : points d'intérêt (lit, cloche, poste de travail), emploi du temps, sommeil et
//! réapprovisionnement au poste.
//!
//! Relevés sur BDS 1.26.66.1 (villageois invoqués sur un monde plat, avec et sans lit, poste et cloche) :
//! - recherche des points d'intérêt toutes les 3 à 5 s (`minecraft:dweller`, `update_interval_base` 60 et
//!   `update_interval_variant` 40 ticks) : le premier lit est pris 4,4 s après l'invocation ;
//! - sans lit réservé, ni poste ni cloche : un armurier invoqué près d'un haut fourneau ne le prend pas en
//!   100 s, il le prend 0,14 s après son lit quand un lit est posé ;
//! - prise d'un point : cinq particules « villageois content » (`ParticleIds::VILLAGER_HAPPY`) autour du
//!   villageois et cinq sur le bloc ; prise d'un poste par un sans-métier : SetActorData {2 métier,
//!   102 niveau maximal 4, 68 partenaire de commerce 0} ; poste détruit : cinq particules « villageois
//!   fâché » autour du villageois, au même tick, et SetActorData {2: 0} si le villageois n'a jamais
//!   commercé ; celui qui a commercé garde son métier et reprend un poste du même métier ;
//! - lit pris par la tête (bloc visé par `/setblock bed`), le plus proche d'abord, dans une boîte de 15
//!   blocs à l'horizontale, 3 vers le haut et 4 vers le bas ; un lit cassé donne les mêmes particules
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

use rand::seq::SliceRandom;
use rand::Rng;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::MetadataValue;
use mc_rs_proto::packets::world::LevelEvent;

use super::state::{keys, set_meta, types, Profession};
use super::Ctx;
use crate::mob_entities::{MobEntity, MobKind};
use crate::world::block_registry::BLOCKS;

/// `ParticleIds::VILLAGER_ANGRY` et `VILLAGER_HAPPY` (BedrockProtocol), envoyés en LevelEvent 2009.
const VILLAGER_ANGRY: i32 = 40;
const VILLAGER_HAPPY: i32 = 41;
/// Particules de chaque nuage (BDS : cinq).
const PARTICLES: usize = 5;

/// Intervalle de recherche des points d'intérêt, en ticks de jeu : base et part aléatoire.
const SEARCH_BASE: u32 = 60;
const SEARCH_VARIANT: u32 = 40;
/// Après une prise, le point suivant vient vite : 3, 5 et 30 ticks de jeu entre deux prises relevés sur
/// BDS (lit puis haut fourneau, lit puis cloche, cloche puis composteur).
// shortcut: délai tiré uniformément entre 1 et 30 ticks d'après trois relevés, loi exacte inconnue ; à reprendre avec les villages de BDS, qui distribuent les points d'intérêt.
const AFTER_CLAIM_MAX: u32 = 30;
/// Boîte de recherche autour du bloc des pieds, relevée sur BDS avec un villageois enfermé seul
/// (`vill8` à `vill11`) : lit pris à 15 blocs en x, à (15, 15) en diagonale, pas à 16 ; pris 3 blocs plus
/// haut, pas 4 ; pris 4 blocs plus bas.
// shortcut: plus bas que 4 blocs non relevé (fond du monde plat), la boîte s'arrête à 4.
const SEARCH_RADIUS: i32 = 15;
const SEARCH_UP: i32 = 3;
const SEARCH_DOWN: i32 = 4;

/// Délai maximal de l'emploi du temps (`minecraft:scheduler`, `max_delay_secs` 10), en ticks de jeu.
const SCHEDULE_MAX_DELAY: u32 = 200;

/// Distance (carrée) au centre d'une moitié du lit sous laquelle le villageois se couche.
const BED_REACH_SQ: f64 = 1.6 * 1.6;
/// Distance (carrée, horizontale) au centre du poste sous laquelle le villageois y est arrivé (BDS
/// s'arrête à 1,26 bloc du composteur).
const WORK_REACH_SQ: f64 = 1.3 * 1.3;
/// Distance (carrée) à la cloche du rassemblement (`minecraft:behavior.mingle`, `mingle_distance` 2).
const GATHER_REACH_SQ: f64 = 2.0 * 2.0;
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
    /// Ticks de jeu avant la prochaine recherche des points d'intérêt.
    search: u32,
    /// Première recherche programmée (3 à 5 s après l'apparition : 4,5 s et 3,7 s relevés sur BDS).
    started: bool,
    /// Tête du lit où le villageois dort.
    pub sleeping: Option<[i32; 3]>,
    /// Arrivé au poste pendant la période de travail en cours.
    at_work: bool,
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
pub fn summoned_baby(kind: MobKind, event: Option<&str>, rng: &mut impl Rng) -> bool {
    kind == MobKind::Villager
        && matches!(event, None | Some("minecraft:entity_spawned"))
        && rng.gen_range(0..100) < 5
}

/// Événement d'apparition d'un villageois invoqué (`/summon villager … <événement>`). Sans événement, BDS
/// joue `minecraft:entity_spawned` : apparence tirée parmi six, et pour l'adulte un métier tiré parmi
/// quatorze (dix villageois invoqués sur BDS 1.26.66.1 : dix adultes, neuf métiers différents, clé 102
/// à 4). Un événement `minecraft:become_<métier>` remplace ce tirage (apparence 0).
pub fn apply_spawn_event(mob: &mut MobEntity, event: Option<&str>, rng: &mut impl Rng) {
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

/// Point d'intérêt trouvé autour d'un villageois.
#[derive(Default)]
struct Found {
    bed: Option<[i32; 3]>,
    bell: Option<[i32; 3]>,
    workstation: Option<([i32; 3], Profession)>,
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
    use crate::block::state;
    if BLOCKS.name_for(id) != Some("minecraft:bed") {
        return None;
    }
    state::get_bool(id, "head_piece_bit")
        .unwrap_or(false)
        .then(|| state::get_int(id, "direction"))
        .flatten()
}

/// Cherche les points d'intérêt manquants, chacun au plus près (distance au carré entre blocs).
fn scan(
    cache: &crate::world::chunk_cache::ChunkCache,
    feet: [f32; 3],
    want: [bool; 3],
    taken: &[[i32; 3]],
    profession: Profession,
) -> Found {
    let c = feet.map(|v| v.floor() as i32);
    let mut found = Found::default();
    let mut best = [i32::MAX; 3];
    for dy in -SEARCH_DOWN..=SEARCH_UP {
        for dx in -SEARCH_RADIUS..=SEARCH_RADIUS {
            for dz in -SEARCH_RADIUS..=SEARCH_RADIUS {
                let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                let Some(id) = cache.peek_block(p[0], p[1], p[2]) else {
                    continue;
                };
                let d = dx * dx + dy * dy + dz * dz;
                if want[0] && d < best[0] && bed_head(id).is_some() && !taken.contains(&p) {
                    best[0] = d;
                    found.bed = Some(p);
                    continue;
                }
                let Some(name) = BLOCKS.name_for(id) else {
                    continue;
                };
                if want[1] && d < best[1] && name == "minecraft:bell" {
                    best[1] = d;
                    found.bell = Some(p);
                } else if want[2] && d < best[2] && !taken.contains(&p) {
                    let Some(job) = super::trading::profession_for_block(name) else {
                        continue;
                    };
                    if profession == Profession::Unskilled || job == profession {
                        best[2] = d;
                        found.workstation = Some((p, job));
                    }
                }
            }
        }
    }
    found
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
    happy_at: Vec<[i32; 3]>,
    happy: bool,
    angry: bool,
}

/// Un tick de jeu de la vie des villageois.
pub fn tick(ctx: &mut Ctx) {
    let time = crate::world_clock::current_time();
    let ids: Vec<(u64, i32)> = ctx
        .mobs
        .all()
        .filter(|m| m.kind == MobKind::Villager && m.state.villager.is_some())
        .map(|m| (m.base.entity_runtime_id, m.base.dimension))
        .collect();
    if ids.is_empty() {
        return;
    }
    let taken: Vec<[i32; 3]> = ctx
        .mobs
        .all()
        .filter_map(|m| m.state.villager.as_ref())
        .flat_map(|d| [d.bed, d.workstation].into_iter().flatten())
        .collect();
    let mut taken = taken;
    for (id, dimension) in ids {
        let Some(cache) = ctx
            .connections
            .values()
            .find(|c| c.is_in_game() && c.current_dimension == dimension)
            .map(|c| c.chunk_cache_handle())
        else {
            continue;
        };
        let Ok(cache) = cache.lock() else {
            continue;
        };
        let Some(mob) = ctx.mobs.get_mut(id) else {
            continue;
        };
        let outcome = step(mob, &cache, time, &mut taken);
        let routine = routine(mob, &cache);
        drop(cache);
        ctx.mobs.set_routine(id, routine);
        level_up_regen(ctx, id);
        let Some(mob) = ctx.mobs.get(id) else {
            continue;
        };
        let at = (dimension, mob.base.position);
        if outcome.happy {
            around_villager(ctx, at, VILLAGER_HAPPY);
        }
        for block in &outcome.happy_at {
            on_block(ctx, dimension, *block);
        }
        if outcome.angry {
            around_villager(ctx, at, VILLAGER_ANGRY);
        }
        if !outcome.keys.is_empty() {
            ctx.sync_mob(id, &outcome.keys);
        }
    }
}

/// Régénération de la montée de niveau, à son tick.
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
    // ActorEvent VILLAGER_HAPPY avant l'effet quand le villageois a un lit : vu trois fois sur BDS
    // (lit et poste, lit seul), jamais pour un villageois sans lit (`vill3`, `vill5`, `vill7`).
    if data.bed.is_some() {
        ctx.actor_event(id, ACTOR_EVENT_VILLAGER_HAPPY, 0);
    }
    let effect = crate::effects::EffectInstance::new(
        crate::effects::EffectKind::Regeneration,
        LEVEL_UP_REGEN_TICKS,
        0,
    );
    let Some(outcome) = ctx.mobs.add_effect(id, effect) else {
        return;
    };
    let Some(unique) = ctx.mobs.get(id).map(|m| m.base.entity_unique_id) else {
        return;
    };
    for (packet, bytes) in &outcome.packets {
        ctx.send_viewers(unique, *packet, bytes);
    }
}

/// Points d'intérêt, emploi du temps et sommeil d'un villageois pour un tick de jeu.
fn step(
    mob: &mut MobEntity,
    cache: &crate::world::chunk_cache::ChunkCache,
    time: i32,
    taken: &mut Vec<[i32; 3]>,
) -> Outcome {
    let mut out = Outcome::default();
    let baby = mob.baby;
    let feet = mob.base.position;
    let Some(data) = mob.state.villager.as_mut() else {
        return out;
    };
    if data.wandering {
        return out;
    }
    // Points d'intérêt détruits.
    if let Some(bed) = data.bed {
        if cache
            .peek_block(bed[0], bed[1], bed[2])
            .is_some_and(|id| bed_head(id).is_none())
        {
            // Lit cassé : mêmes particules « fâché » que pour le poste (`vill8.json`).
            data.bed = None;
            taken.retain(|p| *p != bed);
            out.angry = true;
        }
    }
    if let Some(bell) = data.bell {
        if cache
            .peek_block(bell[0], bell[1], bell[2])
            .is_some_and(|id| BLOCKS.name_for(id) != Some("minecraft:bell"))
        {
            data.bell = None;
        }
    }
    if let Some(ws) = data.workstation {
        let still = cache.peek_block(ws[0], ws[1], ws[2]).is_none_or(|id| {
            BLOCKS
                .name_for(id)
                .and_then(super::trading::profession_for_block)
                .is_some()
        });
        if !still {
            data.workstation = None;
            taken.retain(|p| *p != ws);
            // Particules « fâché » dans tous les cas ; le villageois qui n'a jamais commercé perd son
            // métier, celui qui a commercé le garde et reprend un poste du même métier (relevés : fermier
            // invoqué sans métier, `vill1.json` ; armurier après un échange, `vill6.json`).
            out.angry = true;
            if data.experience == 0 {
                data.profession = Profession::Unskilled;
                data.offers.clear();
                data.generated_tiers = 0;
                set_meta(
                    &mut mob.base,
                    keys::VARIANT,
                    types::INT,
                    MetadataValue::Int(0),
                );
                out.keys.push(keys::VARIANT);
            }
        }
    }
    let Some(data) = mob.state.villager.as_mut() else {
        return out;
    };
    // Recherche des points d'intérêt manquants.
    // shortcut: BDS rattache lits, cloches et postes à un village ; ici le village se réduit au lit du villageois (sans lit, ni poste ni cloche), à reprendre avec les villages.
    // Premier passage, et perte d'un lit ou d'un poste : l'intervalle repart de zéro. BDS reprend un lit
    // 3,7 à 7,4 s après la casse du précédent (16 relevés, `vill8` à `vill11`), jamais avant.
    // shortcut: intervalle de 3 à 5 s après une perte, BDS tarde parfois jusqu'à 7,4 s sans cause trouvée ; à reprendre avec les villages.
    if !data.life.started || out.angry {
        data.life.started = true;
        data.life.search = SEARCH_BASE + rand::thread_rng().gen_range(0..=SEARCH_VARIANT);
    }
    data.life.search = data.life.search.saturating_sub(1);
    let needs_job =
        !baby && data.workstation.is_none() && !matches!(data.profession, Profession::Nitwit);
    let want = [data.bed.is_none(), data.bell.is_none(), needs_job];
    if data.life.search == 0 && want.iter().any(|w| *w) {
        let mut rng = rand::thread_rng();
        data.life.search = SEARCH_BASE + rng.gen_range(0..=SEARCH_VARIANT);
        let has_bed = data.bed.is_some();
        let want = [want[0], want[1] && has_bed, want[2] && has_bed];
        let found = scan(cache, feet, want, taken, data.profession);
        if found.bed.is_some() || found.bell.is_some() || found.workstation.is_some() {
            data.life.search = rng.gen_range(1..=AFTER_CLAIM_MAX);
        }
        if let Some(bed) = found.bed {
            data.bed = Some(bed);
            taken.push(bed);
            out.happy = true;
            out.happy_at.push(bed);
        } else if let Some(bell) = found.bell {
            data.bell = Some(bell);
            out.happy = true;
            out.happy_at.push(bell);
        } else if let Some((ws, job)) = found.workstation {
            data.workstation = Some(ws);
            taken.push(ws);
            out.happy = true;
            out.happy_at.push(ws);
            if data.profession != job {
                let changed = set_profession(mob, job);
                out.keys.extend(changed);
            }
        }
    }
    let Some(data) = mob.state.villager.as_mut() else {
        return out;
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
        return out;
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
                    }
                }
            }
        }
        _ => {}
    }
    out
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
        Activity::Gather => (vec![data.bell?], GATHER_REACH_SQ, MINGLE_SPEED),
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
        });
    }
    Some(crate::ai::memory::Routine {
        target: free_neighbour(cache, &blocks, feet),
        speed: speed(multiplier),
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
        apply_spawn_event(&mut mob, Some("minecraft:become_unskilled"), &mut rng);
        assert_eq!(
            meta(&mob, keys::MAX_TRADE_TIER),
            Some(MetadataValue::Int(0))
        );
        assert_eq!(meta(&mob, keys::TRADE_TARGET), None);
        apply_spawn_event(&mut mob, Some("minecraft:become_armorer"), &mut rng);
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
        apply_spawn_event(&mut mob, Some("minecraft:become_unskilled"), &mut rng);
        assert_eq!(
            set_profession(&mut mob, Profession::Farmer),
            vec![keys::VARIANT, keys::MAX_TRADE_TIER, keys::TRADE_TARGET]
        );
        // Perte du poste (`step`) : métier et variante seuls.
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

    /// Boîte de recherche relevée sur BDS (`vill8` à `vill11`), villageois au bloc (0, -60, 0).
    #[test]
    fn bed_search_box_matches_bds() {
        use crate::block::state;
        use crate::world::chunk_cache::ChunkCache;
        let dir = std::env::temp_dir().join(format!("mc-rs-villager-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        let head = state::default_state("minecraft:bed")
            .and_then(|id| state::with_bool(id, "head_piece_bit", true))
            .and_then(|id| state::with_int(id, "direction", 3))
            .expect("tête de lit");
        let feet = [0.5, -60.0, 0.5];
        let found = |cache: &mut ChunkCache, p: [i32; 3]| {
            cache.set_block(p[0], p[1], p[2], head);
            let bed = scan(
                cache,
                feet,
                [true, false, false],
                &[],
                Profession::Unskilled,
            )
            .bed;
            cache.set_block(p[0], p[1], p[2], BLOCKS.air);
            bed == Some(p)
        };
        for (p, taken) in [
            ([15, -60, 0], true),
            ([16, -60, 0], false),
            ([15, -60, 15], true),
            ([4, -57, 0], true),
            ([5, -56, 0], false),
            ([4, -64, 0], true),
        ] {
            assert_eq!(found(&mut cache, p), taken, "{p:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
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
