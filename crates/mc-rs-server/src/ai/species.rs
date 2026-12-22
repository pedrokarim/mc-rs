//! Assemblage du [`BehaviorGroup`] par espèce — équivalent des définitions
//! d'entités d'Allay qui listent sensors + behaviors + controllers.

use super::behavior::{AlwaysEvaluator, Behavior, ClosureEvaluator, FnEvaluator};
use super::controller::{FlyController, LookController, WalkController};
use super::executor::{
    AvoidMobExecutor, AvoidPlayerExecutor, BowAttackExecutor, BreedExecutor, CreakingExecutor,
    CreeperSwellExecutor, FlatRandomRoamExecutor, FlyAttackExecutor, FlyRoamExecutor,
    GuardianLaserExecutor, IdleLookExecutor, LookParams, MeleeAttackExecutor, PanicExecutor,
    RangedSpec, RoutineExecutor, TemptExecutor,
};
use super::sensor::NearestPlayerSensor;
use super::{BehaviorGroup, Controller, Sensor};
use crate::mob_entities::MobKind;

/// Priorités (plus grand = plus prioritaire). NB : bedrock-samples utilise la
/// convention INVERSE (petit numéro = prioritaire), on garde celle d'Allay
/// (grand = prioritaire) mais l'ORDRE sémantique est identique au vanilla :
/// panic > breed > tempt > follow_parent > random_stroll.
const PRIO_COMBAT: i32 = 4;
const PRIO_PANIC: i32 = 4;
const PRIO_BREED: i32 = 3;
const PRIO_TEMPT: i32 = 2;
/// Emploi du temps du villageois, sous la fuite et au-dessus de la balade.
const PRIO_ROUTINE: i32 = 2;
const PRIO_ROAM: i32 = 1;
/// Portée à laquelle un mob passif remarque la nourriture tenue (blocs).
const TEMPT_RANGE: f64 = 10.0;
/// Cooldown d'attaque mêlée : 20 ticks de jeu, relevé sur BDS (zombie, un coup par seconde).
const MELEE_COOLDOWN: u32 = 20;
/// Rayon d'errance (blocs) — vanilla `random_stroll.xz_dist` défaut 10.
const ROAM_RANGE: i32 = 10;

/// `max_dist` du `nearest_attackable_target` du vex.
const VEX_SEARCH_RANGE: f64 = 70.0;

/// Vitesse de marche d'un comportement : attribut `minecraft:movement` du mob × `speed_multiplier` du
/// premier comportement de `behaviors` déclaré dans sa définition vanilla (`mob_definitions`), 1 sinon.
/// C'est la vitesse `s` de `mob_physics::travel` : le mob croise à `0,98 × s² / 0,454` bloc par tick.
/// Ticks entre deux recherches de cible : `scan_interval` de `nearest_attackable_target` (10 par
/// défaut dans la documentation Mojang), chaque tick pour une espèce qui n'en a pas. Sur BDS 1.26.66.1
/// (survie-combat, trois zombies invoqués à 3 blocs du joueur), le zombie se met en marche de 250 à
/// 600 ms après son apparition ; chez mc-rs, il partait au tick suivant.
fn scan_interval(kind: MobKind) -> u32 {
    crate::mob_definitions::get(kind.actor_type())
        .and_then(|d| d.behaviors.get("nearest_attackable_target"))
        .map(|b| {
            b.get("scan_interval")
                .and_then(|v| v.as_u64())
                .unwrap_or(10) as u32
        })
        .unwrap_or(1)
}

/// Mean ticks between two target searches: the upper bound of `attack_interval` of `nearest_attackable_target`
/// (seconds, a number or `{min, max}`).
fn target_interval_ticks(kind: MobKind) -> Option<u32> {
    let interval = crate::mob_definitions::get(kind.actor_type())?
        .behaviors
        .get("nearest_attackable_target")?
        .get("attack_interval")?;
    let seconds = match interval {
        serde_json::Value::Object(o) => o.get("max")?.as_f64()?,
        v => v.as_f64()?,
    };
    Some((seconds * 20.0).round() as u32)
}

/// Paramètres de `minecraft:behavior.ranged_attack` dans la définition de l'espèce. Les définitions
/// vanilla écrivent l'intervalle de trois façons (`attack_interval` nombre ou `{min, max}`,
/// `attack_interval_min`/`_max`) et la portée de deux (`attack_range.max`, `attack_radius`).
fn ranged_spec(kind: MobKind) -> Option<RangedSpec> {
    let b = crate::mob_definitions::get(kind.actor_type())?
        .behaviors
        .get("ranged_attack")?;
    let num = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_f64()).map(|x| x as f32);
    let (min_s, max_s) = match b.get("attack_interval") {
        Some(serde_json::Value::Object(o)) => (num(o.get("min")), num(o.get("max"))),
        Some(v) => (num(Some(v)), num(Some(v))),
        None => (
            num(b.get("attack_interval_min")),
            num(b.get("attack_interval_max")),
        ),
    };
    let radius = num(b.get("attack_range").and_then(|r| r.get("max")))
        .or_else(|| num(b.get("attack_radius")))?;
    // shortcut: valeur par défaut de `target_in_sight_time` prise à 1 s d'après la marche du squelette
    // relevée sur BDS ; à confirmer sur une espèce qui ne la précise pas, autre que le squelette.
    let sight = num(b.get("target_in_sight_time")).unwrap_or(1.0);
    let min_s = min_s.unwrap_or(1.0);
    Some(RangedSpec {
        min_ticks: min_s * 20.0,
        max_ticks: max_s.unwrap_or(min_s) * 20.0,
        radius,
        sight_ticks: (sight * 20.0).round() as u32,
    })
}

fn with_ranged_spec(kind: MobKind, exec: BowAttackExecutor) -> BowAttackExecutor {
    match ranged_spec(kind) {
        Some(spec) => exec.with_ranged(spec),
        None => exec,
    }
}

/// Melee attack of the species: the box of `melee_box_attack` when its definition uses it (`horizontal_reach`, 0.8 by
/// default), otherwise a spherical reach.
///
/// Time between two hits: `cooldown_time` of the behavior, one second when absent (BDS 1.26.70.3, `sons-melee`: the
/// adult hoglin, at 2 s, hits every 40 ticks, the zombie every 20).
// shortcut: a baby takes the adult's behaviors (baby hoglin: 0.75 s in `minecraft:hoglin_baby`); revisit with the
// behaviors of the baby groups in `mob_definitions.json`.
// shortcut: the ravager's `delayed_attack` (0.75 s, hit halfway, `attack.strong` at its feet six ticks before each hit,
// a hit every 31 ticks on BDS, `sons-melee/ravager`) is played as an ordinary melee attack; revisit with that behavior.
fn melee(kind: MobKind) -> MeleeAttackExecutor {
    let definition = crate::mob_definitions::get(kind.actor_type());
    let cooldown = definition
        .and_then(|d| {
            d.behavior("melee_box_attack")
                .or_else(|| d.behavior("melee_attack"))
        })
        .and_then(|b| b.get("cooldown_time"))
        .and_then(|v| v.as_f64())
        .map_or(MELEE_COOLDOWN, |seconds| (seconds * 20.0).round() as u32);
    let exec = MeleeAttackExecutor::new(
        beh_speed(kind, &["melee_attack", "melee_box_attack"]),
        kind.sight_range(),
        kind.attack_range(),
        cooldown,
    );
    let exec = match definition.and_then(|d| d.behavior("leap_at_target")) {
        Some(_) => exec.with_leap(),
        None => exec,
    };
    let box_attack = definition.and_then(|d| d.behavior("melee_box_attack"));
    match box_attack {
        Some(b) => {
            let reach = b
                .get("horizontal_reach")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.8) as f32;
            let (width, height) = kind.size();
            exec.with_attack_box(width / 2.0 + reach, height)
        }
        None => exec,
    }
}

/// Paramètre numérique d'un comportement de la définition vanilla de l'espèce.
fn behavior_number(kind: MobKind, behavior: &str, key: &str) -> Option<f64> {
    crate::mob_definitions::get(kind.actor_type())?
        .behaviors
        .get(behavior)?
        .get(key)?
        .as_f64()
}

/// First entry of `minecraft:behavior.avoid_mob_type` in the vanilla definition of the species.
fn avoid_entry(kind: MobKind) -> Option<&'static serde_json::Value> {
    crate::mob_definitions::get(kind.actor_type())
        .and_then(|d| d.behaviors.get("avoid_mob_type"))
        .and_then(|b| b.get("entity_types"))
        .and_then(|t| t.as_array())
        .and_then(|t| t.first())
}

/// `max_dist` and `walk_speed_multiplier` of the species' `avoid_mob_type` (8 blocks and × 1 if absent).
fn avoid_params(kind: MobKind) -> (f64, f64) {
    let avoid = avoid_entry(kind);
    let num = |key: &str, default: f64| {
        avoid
            .and_then(|a| a.get(key))
            .and_then(|v| v.as_f64())
            .unwrap_or(default)
    };
    (num("max_dist", 8.0), num("walk_speed_multiplier", 1.0))
}

/// Distance at which a villager starts to flee `kind`, `None` for a species not measured (`max_dist`, 8 blocks).
/// BDS 1.26.70.3, `villages-restes/poursuite-zombie` and `poursuite-noye` (32 trials): the villager turned away with
/// the undead 3.56 to 3.67 blocks from it in 24 of them. The other trials started at 3.7 to 5 blocks, some of them
/// before the undead moved, as another behavior would.
// shortcut: why BDS waits so long under a `max_dist` of 8 is not known, and only the zombie and the drowned are
// measured; to extend when a chase by an illager, a vex or a zoglin is recorded.
pub fn flight_start_distance(kind: MobKind) -> Option<f32> {
    matches!(kind, MobKind::Zombie | MobKind::Drowned).then_some(3.65)
}

/// Whether the villager flees `kind`: one of the families of the `any_of` filter of its `avoid_mob_type`
/// (`villager_v2.json`: zombie, zombie_villager, illager, vex, zoglin).
pub fn villager_avoids(kind: MobKind) -> bool {
    static FAMILIES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let families = FAMILIES.get_or_init(|| {
        avoid_entry(MobKind::Villager)
            .and_then(|a| a.pointer("/filters/any_of"))
            .and_then(|f| f.as_array())
            .map(|tests| {
                tests
                    .iter()
                    .filter(|t| t.get("test").and_then(|v| v.as_str()) == Some("is_family"))
                    .filter_map(|t| t.get("value").and_then(|v| v.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    });
    families.iter().any(|f| kind.has_family(f))
}

fn beh_speed(kind: MobKind, behaviors: &[&str]) -> f32 {
    kind.movement_speed() * crate::mob_definitions::speed_multiplier(kind.actor_type(), behaviors)
}

/// Regard au repos de l'espèce (`look_at_player`, `random_look_around` de sa définition vanilla), en
/// comportement « core ». Aucun si la définition n'en déclare pas.
fn idle_look(kind: MobKind) -> Vec<Behavior> {
    let Some(definition) = crate::mob_definitions::get(kind.actor_type()) else {
        return vec![];
    };
    let params = |name: &str, distance: f32| {
        let b = definition.behaviors.get(name)?;
        let num = |key: &str, default: f64| b.get(key).and_then(|v| v.as_f64()).unwrap_or(default);
        let (lo, hi) = b
            .get("look_time")
            .map(|t| {
                (
                    t.get("min").and_then(|v| v.as_f64()).unwrap_or(2.0),
                    t.get("max").and_then(|v| v.as_f64()).unwrap_or(4.0),
                )
            })
            .unwrap_or((2.0, 4.0));
        Some(LookParams {
            probability: num("probability", 0.02) as f32,
            distance: num("look_distance", f64::from(distance)) as f32,
            ticks: ((lo * 20.0) as u32, (hi * 20.0).max(lo * 20.0) as u32),
        })
    };
    let look_at_player = params("look_at_player", 8.0);
    let random_look_around = params("random_look_around", 0.0);
    if look_at_player.is_none() && random_look_around.is_none() {
        return vec![];
    }
    vec![Behavior::new(
        Box::new(AlwaysEvaluator),
        Box::new(IdleLookExecutor::new(look_at_player, random_look_around)),
        0,
        1,
    )]
}

/// Rayon d'errance des volants (blocs).
const FLY_ROAM_RANGE: i32 = 10;
/// Ticks moyens entre deux recherches de cible d'une araignée hostile (`attack_interval` de 5 s).
const SPIDER_TARGET_INTERVAL: u32 = 100;
/// Guardian : distance de tir et durée de charge du rayon, en ticks de jeu.
const GUARDIAN_HOLD_RANGE: f64 = 10.0;
const GUARDIAN_CHARGE_TICKS: u32 = 60;
/// Creeper : portée d'amorçage et durée de la mèche (1,5 s, 30 ticks de jeu).
const CREEPER_IGNITE_RANGE: f64 = 3.0;
const CREEPER_FUSE_TICKS: u32 = 30;
/// Skeleton (arc) : on recule sous `MIN`, on s'approche au-delà de `SHOOT`,
/// on tire entre les deux. Vitesse de flèche et dégâts/cooldown.
const BOW_MIN_RANGE: f64 = 4.0;
const BOW_SHOOT_RANGE: f64 = 12.0;
/// Vitesse de la flèche par tick de jeu : `power` du groupe `minecraft:mob_arrow` de `arrow.json` ; BDS
/// 1.26.66.1 (`ranged.json`) : 1,64 à 1,77 pour le squelette, 1,63 pour le pillard.
const BOW_ARROW_SPEED: f32 = 1.6;
/// Vitesse des potions de la sorcière (`power` de son `minecraft:shooter`, 0,75 relevé sur BDS).
const WITCH_POTION_SPEED: f32 = 0.75;
/// Vitesse des autres projectiles lancés (charge de vent, balle du shulker), par tick de jeu.
// shortcut: valeur de l'ancien tir, sans référence ; à relever sur BDS avec un breeze et un shulker.
const THROWN_SPEED: f32 = 1.4;
const BOW_ARROW_DAMAGE: f32 = 3.0;
const BOW_COOLDOWN: u32 = 30;

/// Contrôleurs standard (marche + regard cible/route) communs à tous les profils.
fn standard_controllers() -> Vec<Box<dyn Controller>> {
    vec![
        Box::new(WalkController::new()),
        Box::new(LookController::new(true, true)),
    ]
}

/// Behavior de combat (lançable si une cible est en mémoire : joueur visible OU
/// agresseur à riposter via `hurt_by_target`).
pub(super) fn combat_behavior(executor: Box<dyn super::behavior::Executor>) -> Behavior {
    Behavior::new(
        Box::new(FnEvaluator(|m, _, _| m.target().is_some())),
        executor,
        PRIO_COMBAT,
        1,
    )
}

fn kinetic_behavior() -> Behavior {
    use super::kinetic::KineticExecutor;
    Behavior::new(
        Box::new(FnEvaluator(KineticExecutor::ready)),
        Box::new(KineticExecutor::default()),
        PRIO_COMBAT + 1,
        1,
    )
}

/// Distances d'amorçage et d'extinction de la mèche, de centre à centre. Celles de `swell` (2,5 et 6
/// pour le creeper) se comptent entre les bords des deux boîtes : sur BDS 1.26.66.1
/// (`creeper_dist.json`, creeper immobilisé, joueur téléporté par paliers de 5 cm), l'amorçage part à
/// 3,10 blocs de centre à centre, et la mèche tient à 6,55 puis s'éteint à 6,65 ; soit 2,5 et 6 plus les
/// demi-largeurs du creeper et du joueur (0,3 chacune).
fn swell_distances(kind: MobKind) -> Option<(f64, f64)> {
    let b = crate::mob_definitions::get(kind.actor_type())?
        .behaviors
        .get("swell")?;
    let start = b.get("start_distance")?.as_f64()?;
    let stop = b.get("stop_distance")?.as_f64()?;
    let edges = f64::from(kind.size().0 / 2.0 + super::executor::PLAYER_HALF_WIDTH);
    Some((start + edges, stop + edges))
}

/// Villageois et marchand ambulant comme cibles (`entity_types` de `nearest_attackable_target`, bedrock-samples
/// 1.26.70.3) : `max_dist` et `must_see`. Zombie et momie les cherchent à 35 blocs sans les voir, le noyé à 20 ; le
/// zombie-villageois `_v2` les range avec les joueurs, à 35 blocs, et les voit donc comme il voit un joueur. Le noyé
/// ne les vise que dans l'eau ou la nuit (liste de cibles filtrée par `MobEntityManager::tick`).
/// Les illageois les voient à `max_dist` blocs (16 par défaut) : pillard et ravageur 16, vindicateur 12,
/// évocateur 20.
// shortcut: le vex (70 blocs) ne les vise pas encore, son capteur est celui de `ai::vex` ; à brancher avec ses cibles.
// shortcut: aucun de ces zombies ni illageois ne vise encore les golems ni les bébés tortues, à ajouter quand les mobs
// se battront entre eux hors des villageois.
pub fn villager_target(kind: MobKind) -> Option<(f64, bool)> {
    match kind {
        MobKind::Zombie | MobKind::Husk => Some((35.0, false)),
        MobKind::Drowned => Some((20.0, false)),
        MobKind::ZombieVillager => Some((35.0, true)),
        MobKind::Pillager | MobKind::Ravager => Some((16.0, true)),
        MobKind::Vindicator => Some((12.0, true)),
        MobKind::Evoker => Some((20.0, true)),
        _ => None,
    }
}

/// Espèces qui prennent pour cible tout mob vivant ni mort-vivant ni inanimé (`nearest_attackable_target` de
/// `wither.json` : 70 blocs, vu) ; la boucle des mobs leur passe ces mobs (`MobEntity::is_wither_prey`).
pub fn mob_target(kind: MobKind) -> Option<(f64, bool)> {
    (kind == MobKind::Wither).then_some((70.0, true))
}

/// `max_dist` de l'entrée « joueur » de `nearest_prioritized_attackable_target` dans la définition vanilla.
fn player_search_range(kind: MobKind) -> Option<f64> {
    let behavior = crate::mob_definitions::get(kind.actor_type())?
        .behaviors
        .get("nearest_prioritized_attackable_target")?;
    behavior
        .get("entity_types")?
        .as_array()?
        .iter()
        .find(|entry| {
            entry
                .get("filters")
                .is_some_and(|f| f.to_string().contains("\"player\""))
        })?
        .get("max_dist")?
        .as_f64()
}

/// Construit le groupe de behaviors adapté à l'espèce, dispatché par profil d'IA. Les illageois des raids marchent
/// en plus vers le village (`move_to_village`, posé par `crate::raid::raids`).
pub fn build_behavior_group(kind: MobKind) -> BehaviorGroup {
    let group = species_behavior_group(kind);
    if crate::raid::waves::marches_to_village(kind) {
        group.with_behavior(Behavior::new(
            Box::new(FnEvaluator(RoutineExecutor::active)),
            Box::new(RoutineExecutor::default()),
            PRIO_ROUTINE,
            1,
        ))
    } else {
        group
    }
}

fn species_behavior_group(kind: MobKind) -> BehaviorGroup {
    use crate::mob_entities::AiProfile;
    if kind == MobKind::Bat {
        return super::bat::behavior_group();
    }
    if kind == MobKind::Bee {
        return super::bee::behavior_group();
    }
    if kind == MobKind::Parrot {
        return super::parrot::behavior_group();
    }
    if kind == MobKind::Allay {
        return super::allay::behavior_group();
    }
    let speed = kind.movement_speed();
    let target_kind = if kind == MobKind::ZombieHorse {
        MobKind::Zombie
    } else {
        kind
    };
    let mut sensor =
        NearestPlayerSensor::new(target_kind.sight_range(), 0.0, scan_interval(target_kind));
    if let Some(limit) = kind.hostile_below_brightness() {
        // Araignées hostiles : `attack_interval` de 5 s dans `minecraft:spider_hostile`. Un tirage à chaque tick, une
        // chance sur 100 : sur 48 araignées et araignées des cavernes invoquées de nuit chez BDS 1.26.70.3
        // (`mobs-restes/araignees-cible`, `araignees-cavernes-cible`), 19 % ont pris leur cible avant 1 s, 33 % avant
        // 2 s et 63 % avant 5 s (loi exponentielle de moyenne 5 s : 18, 33 et 63 %).
        sensor = sensor
            .with_brightness_limit(limit)
            .with_random_interval(SPIDER_TARGET_INTERVAL);
    }
    if kind == MobKind::Silverfish {
        // `attack_interval` of `nearest_attackable_target`, `{max: 10}` seconds: a draw at each tick, one chance in
        // 200. On BDS 1.26.70.3 (`mobs-restes/poissons-argent-cible`, silverfish summoned one at a time, each killed
        // after 4 s), a few in each run take their target within 4 s, at 1.5 to 4.2 s.
        // shortcut: the range read as a mean, like the spider's 5 s, since the runs cannot tell it from a uniform
        // draw in [0, 10] s; revisit with longer-lived silverfish on BDS. Only the silverfish takes it, the other
        // species with an `attack_interval` (enderman, llama, guardian, nautilus) are not measured.
        // shortcut: no `broadcast_anger` (BDS: silverfish summoned together all take the target within a tick of the
        // first, 20 blocks around), no `silverfish_wake_up_friends` nor `silverfish_merge_with_stone` (a silverfish
        // without target goes into the stone floor); revisit with those behaviors in `ai/`.
        sensor = sensor.with_random_interval(target_interval_ticks(kind).unwrap_or(1));
    }
    if let Some((max_dist, must_see)) = villager_target(kind).or_else(|| mob_target(kind)) {
        sensor = sensor.with_mob_targets(max_dist, must_see);
    }
    if kind == MobKind::Vex {
        // Yeux à 0,85 de la hauteur (0,8 bloc) : sur BDS, un muret de deux blocs entre le vex et le joueur l'empêche
        // de prendre sa cible (`vex-wall`), un muret d'un bloc non (`vex-low`). `nearest_attackable_target` cherche à
        // 70 blocs (`max_dist`), la cible tenue est perdue au-delà de 16 (`follow_range` par défaut).
        let sensor = NearestPlayerSensor::new(VEX_SEARCH_RANGE, 0.0, scan_interval(target_kind))
            .with_eye_height(0.68)
            .with_follow_range(target_kind.sight_range());
        return super::vex::behavior_group(vec![Box::new(sensor)]);
    }
    if kind == MobKind::Witch {
        // `max_dist` de 10 blocs pour le joueur dans `nearest_prioritized_attackable_target` : chez BDS 1.26.70.3
        // (`mobs-restes/sorciere-angle-11`), la sorcière invoquée à 11 blocs ne prend sa cible qu'à 9,4 blocs.
        if let Some(search) = player_search_range(kind) {
            sensor = NearestPlayerSensor::new(search, 0.0, scan_interval(target_kind))
                .with_follow_range(target_kind.sight_range());
        }
    }
    let sensors: Vec<Box<dyn Sensor>> = vec![Box::new(sensor)];
    if super::slime::moves_by_jumps(kind) {
        return super::slime::behavior_group(sensors);
    }
    if super::wither::walks(kind) {
        return super::wither::behavior_group(
            sensors,
            speed,
            kind.sight_range(),
            Box::new(FlatRandomRoamExecutor::new(
                beh_speed(kind, &["random_stroll"]),
                ROAM_RANGE,
            )),
            PRIO_ROAM,
            standard_controllers(),
        );
    }
    let roam = || -> Behavior {
        Behavior::new(
            Box::new(AlwaysEvaluator),
            Box::new(FlatRandomRoamExecutor::new(
                beh_speed(kind, &["random_stroll"]),
                ROAM_RANGE,
            )),
            PRIO_ROAM,
            1,
        )
    };

    match kind.ai_profile() {
        AiProfile::Melee => {
            let combat = combat_behavior(Box::new(melee(kind)));
            let mut normal = vec![combat, roam()];
            if kind == MobKind::Zombie {
                normal.push(kinetic_behavior());
            }
            BehaviorGroup::new(
                idle_look(kind),
                normal,
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::Bow => {
            // Certains lancent un projectile (potion, wind charge, bullet) au lieu
            // d'une flèche ; ceux-là frappent un peu plus fort, moins vite.
            let combat = match kind.thrown_projectile() {
                Some(proj) => {
                    // La wind charge du breeze repousse fort mais blesse peu.
                    let dmg = if matches!(kind, MobKind::Breeze) {
                        1.0
                    } else {
                        6.0
                    };
                    let projectile_speed = if matches!(kind, MobKind::Witch) {
                        WITCH_POTION_SPEED
                    } else {
                        THROWN_SPEED
                    };
                    combat_behavior(Box::new(with_ranged_spec(
                        kind,
                        BowAttackExecutor::with_projectile(
                            speed,
                            kind.sight_range(),
                            BOW_MIN_RANGE,
                            BOW_SHOOT_RANGE,
                            projectile_speed,
                            dmg,
                            BOW_COOLDOWN + 20,
                            Some(proj),
                        ),
                    )))
                }
                None => {
                    let bow = with_ranged_spec(
                        kind,
                        BowAttackExecutor::new(
                            speed,
                            kind.sight_range(),
                            BOW_MIN_RANGE,
                            BOW_SHOOT_RANGE,
                            BOW_ARROW_SPEED,
                            BOW_ARROW_DAMAGE,
                            BOW_COOLDOWN,
                        ),
                    );
                    let bow = if matches!(kind, MobKind::Pillager) {
                        bow.with_crossbow()
                    } else {
                        bow
                    };
                    combat_behavior(Box::new(bow))
                }
            };
            BehaviorGroup::new(
                idle_look(kind),
                vec![combat, roam()],
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::CreeperSwell => {
            let mut swell = CreeperSwellExecutor::new(
                beh_speed(kind, &["melee_attack"]),
                kind.sight_range(),
                CREEPER_IGNITE_RANGE,
                CREEPER_FUSE_TICKS,
            );
            if let Some((start, stop)) = swell_distances(kind) {
                swell = swell.with_distances(start, stop);
            }
            let combat = combat_behavior(Box::new(swell));
            BehaviorGroup::new(
                idle_look(kind),
                vec![combat, roam()],
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::Neutral => {
            // Neutre : erre, mais RIPOSTE quand on le frappe (`hurt_by_target`) —
            // loup, zombified piglin, golem de fer, chèvre… foncent alors et
            // frappent leur agresseur au corps-à-corps jusqu'à ce que la colère
            // retombe. (Provocation par groupe/village = follow-up.)
            let fight: Box<dyn super::behavior::Executor> = if super::llama::spits(kind) {
                Box::new(super::llama::SpitExecutor::default())
            } else {
                Box::new(melee(kind))
            };
            let retaliate = Behavior::new(
                Box::new(FnEvaluator(|m, _, _| m.aggro_target.is_some())),
                fight,
                PRIO_COMBAT,
                1,
            );
            BehaviorGroup::new(
                idle_look(kind),
                vec![retaliate, roam()],
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::Flying => {
            // Vol 3D : errance volante + FlyController (pas de route au sol).
            let normal = vec![Behavior::new(
                Box::new(AlwaysEvaluator),
                Box::new(FlyRoamExecutor::new(speed, FLY_ROAM_RANGE)),
                PRIO_ROAM,
                1,
            )];
            let controllers: Vec<Box<dyn Controller>> = vec![Box::new(FlyController::new())];
            BehaviorGroup::new(vec![], normal, sensors, controllers, false)
        }
        // Blaze au sol et ghast en vol libre, relevés sur BDS 1.26.70.3 (`ai/blaze.rs`, `ai/ghast.rs`).
        AiProfile::FlyingShooter if kind == MobKind::Ghast => super::ghast::behavior_group(sensors),
        AiProfile::FlyingShooter => super::blaze::behavior_group(
            sensors,
            Box::new(FlatRandomRoamExecutor::new(
                beh_speed(kind, &["random_stroll"]),
                ROAM_RANGE,
            )),
            PRIO_ROAM,
            standard_controllers(),
        ),
        AiProfile::Passive => {
            // Fuit après un coup (prio haute), suit la nourriture (tempt), sinon erre.
            let mut normal = vec![Behavior::new(
                Box::new(FnEvaluator(PanicExecutor::should_panic)),
                Box::new(PanicExecutor::new(beh_speed(kind, &["panic"]))),
                PRIO_PANIC,
                1,
            )];
            if kind == MobKind::ZombieHorse {
                normal.push(kinetic_behavior());
            }
            // shortcut: seul le profil passif cherche son partenaire ; le loup et le lama (profil
            // neutre) doivent être côte à côte, à ajouter au profil neutre avec l'apprivoisement.
            normal.push(Behavior::new(
                Box::new(FnEvaluator(BreedExecutor::has_mate)),
                Box::new(BreedExecutor::new(beh_speed(kind, &["breed"]))),
                PRIO_BREED,
                1,
            ));
            let food_ids: Vec<i32> = kind
                .tempting_items()
                .iter()
                .filter_map(|name| crate::item_registry::network_id(name))
                .collect();
            if !food_ids.is_empty() {
                let range_sq = TEMPT_RANGE * TEMPT_RANGE;
                let food_eval = food_ids.clone();
                normal.push(Behavior::new(
                    Box::new(ClosureEvaluator(Box::new(move |_m, base, players| {
                        players.iter().any(|p| {
                            if !p.alive || !food_eval.contains(&p.held_item) {
                                return false;
                            }
                            let dx = (p.position[0] - base.position[0]) as f64;
                            let dy = (p.position[1] - base.position[1]) as f64;
                            let dz = (p.position[2] - base.position[2]) as f64;
                            dx * dx + dy * dy + dz * dz <= range_sq
                        })
                    }))),
                    Box::new(TemptExecutor::new(
                        beh_speed(kind, &["tempt"]),
                        food_ids,
                        TEMPT_RANGE,
                        behavior_number(kind, "tempt", "stop_distance").unwrap_or(1.5),
                    )),
                    PRIO_TEMPT,
                    1,
                ));
            }
            if kind == MobKind::Villager {
                let (max_dist, multiplier) = avoid_params(kind);
                normal.push(Behavior::new(
                    Box::new(ClosureEvaluator(Box::new(AvoidMobExecutor::should_flee(
                        max_dist as f32,
                    )))),
                    Box::new(AvoidMobExecutor::new(
                        kind.movement_speed() * multiplier as f32,
                        max_dist as f32,
                    )),
                    PRIO_PANIC,
                    1,
                ));
                normal.push(Behavior::new(
                    Box::new(FnEvaluator(RoutineExecutor::active)),
                    Box::new(RoutineExecutor::default()),
                    PRIO_ROUTINE,
                    1,
                ));
            }
            normal.push(roam());
            BehaviorGroup::new(
                idle_look(kind),
                normal,
                sensors,
                standard_controllers(),
                true,
            )
        }
        // Phantom : cercles, piqués et vol plané relevés sur BDS 1.26.70.3 (`ai/phantom.rs`).
        AiProfile::FlyingMelee if kind == MobKind::Phantom => {
            super::phantom::behavior_group(sensors)
        }
        AiProfile::FlyingMelee => {
            // Vol + fonce sur le joueur (frappe au contact), sinon erre en vol.
            let combat = combat_behavior(Box::new(FlyAttackExecutor::new(
                speed,
                kind.sight_range(),
                kind.attack_range(),
                kind.attack_damage(),
                MELEE_COOLDOWN,
            )));
            let normal = vec![
                combat,
                Behavior::new(
                    Box::new(AlwaysEvaluator),
                    Box::new(FlyRoamExecutor::new(speed, FLY_ROAM_RANGE)),
                    PRIO_ROAM,
                    1,
                ),
            ];
            let controllers: Vec<Box<dyn Controller>> = vec![Box::new(FlyController::new())];
            BehaviorGroup::new(vec![], normal, sensors, controllers, false)
        }
        AiProfile::Creaking => {
            // Figé quand regardé, sinon fonce + frappe.
            let combat = combat_behavior(Box::new(CreakingExecutor::new(
                speed,
                kind.sight_range(),
                kind.attack_range(),
                kind.attack_damage(),
                MELEE_COOLDOWN,
            )));
            BehaviorGroup::new(
                idle_look(kind),
                vec![combat, roam()],
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::Dragon => {
            // Flight, phases and attacks of the ender dragon, run by its controller (`ai/dragon.rs`).
            let controllers: Vec<Box<dyn Controller>> =
                vec![Box::new(super::dragon::DragonFlight::new())];
            BehaviorGroup::new(vec![], vec![], Vec::new(), controllers, false)
        }
        AiProfile::Inert => {
            // Objet (bateau, wagonnet, porte-armure) : ni comportement, ni
            // contrôleur ; seule la physique de `MobEntityManager::tick` s'applique.
            BehaviorGroup::new(vec![], vec![], sensors, vec![], false)
        }
        AiProfile::Spellcaster => {
            // Évocateur : fuit le joueur à moins de `max_dist` (`avoid_mob_type`), sinon erre. Les sorts sont
            // lancés par `mob_spells`, qui l'immobilise pendant le sort.
            let (max_dist, multiplier) = avoid_params(kind);
            let flee = Behavior::new(
                Box::new(ClosureEvaluator(Box::new(
                    AvoidPlayerExecutor::should_flee(max_dist),
                ))),
                Box::new(AvoidPlayerExecutor::new(
                    speed * multiplier as f32,
                    max_dist,
                )),
                PRIO_PANIC,
                1,
            );
            BehaviorGroup::new(
                idle_look(kind),
                vec![flee, roam()],
                sensors,
                standard_controllers(),
                true,
            )
        }
        AiProfile::GuardianLaser => {
            // Aquatique : se tient à distance, charge un rayon, frappe. Nage 3D.
            let combat = combat_behavior(Box::new(GuardianLaserExecutor::new(
                speed,
                kind.sight_range(),
                GUARDIAN_HOLD_RANGE,
                kind.attack_damage(),
                GUARDIAN_CHARGE_TICKS,
            )));
            let controllers: Vec<Box<dyn Controller>> = vec![Box::new(FlyController::new())];
            BehaviorGroup::new(vec![], vec![combat], sensors, controllers, false)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn villager_flees_the_families_of_its_definition() {
        for kind in [
            MobKind::Zombie,
            MobKind::Drowned,
            MobKind::Husk,
            MobKind::ZombieVillager,
            MobKind::Vindicator,
            MobKind::Pillager,
            MobKind::Vex,
            MobKind::Zoglin,
        ] {
            assert!(villager_avoids(kind), "{kind:?}");
        }
        for kind in [
            MobKind::Skeleton,
            MobKind::Creeper,
            MobKind::Cow,
            MobKind::Villager,
        ] {
            assert!(!villager_avoids(kind), "{kind:?}");
        }
        assert_eq!(avoid_params(MobKind::Villager), (8.0, 0.6));
    }

    use super::*;

    #[test]
    fn creeper_swell_distances_count_from_box_edges() {
        let (start, stop) = super::swell_distances(MobKind::Creeper).unwrap();
        assert!((start - 3.1).abs() < 1e-6, "{start}");
        assert!((stop - 6.6).abs() < 1e-6, "{stop}");
    }

    #[test]
    fn skeleton_ranged_attack_reads_its_definition() {
        let spec = ranged_spec(MobKind::Skeleton).expect("ranged_attack du squelette");
        assert_eq!(spec.min_ticks, 60.0);
        assert_eq!(spec.max_ticks, 60.0);
        assert_eq!(spec.radius, 15.0);
        assert_eq!(spec.sight_ticks, 20);
        let witch = ranged_spec(MobKind::Witch).expect("ranged_attack de la sorcière");
        assert_eq!((witch.min_ticks, witch.radius), (60.0, 10.0));
    }

    #[test]
    fn witch_searches_players_within_ten_blocks() {
        assert_eq!(player_search_range(MobKind::Witch), Some(10.0));
    }
}
