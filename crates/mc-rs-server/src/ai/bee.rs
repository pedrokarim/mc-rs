//! Abeille relevée sur BDS 1.26.70.3 (`bee.json` de bedrock-samples, scénarios `bee-*` de 18-MOB-AI) : vol
//! d'errance, fleurs, retour à la ruche, colère de groupe et piqûre.
//!
//! Le contrôleur fait tout le travail, comme celui de la chauve-souris : il choisit le point visé, déplace la boîte
//! avec les collisions et dépose dans [`Memory::flight`] ce que seul le gestionnaire des mobs peut faire (entrer
//! dans la ruche, prévenir les autres abeilles, renvoyer des métadonnées, mourir).

use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use rand::Rng;

use super::controller::face_flight;
use super::{BehaviorGroup, ControlCtx, Controller};
use crate::entity::EntityBase;
use crate::world::chunk_cache::ChunkCache;

/// Vol relevé sur BDS (`bee-wander-bds`, `bee-pol-bds`, ticks consécutifs) : le déplacement horizontal garde 0,91
/// du précédent et gagne 0,0155 bloc vers le point visé (écart médian 0,0151 à 0,0159 sur trois abeilles) ; une
/// abeille en colère vole à 1,4 fois (0,0225 à 0,0252 relevé, `speed_multiplier` de `melee_box_attack`).
const HOVER_ACCEL: f64 = 0.0155;
const HOVER_DRAG: f64 = 0.91;
/// Le vertical suit un ressort amorti vers la hauteur visée : ajusté sur 53 ticks d'errance (écart quadratique
/// 0,0022 bloc), une oscillation de 0,8 s autour de la hauteur choisie.
const SPRING_DAMPING: f64 = 0.953;
const SPRING_STIFFNESS: f64 = 0.129;
/// Bornes du vertical : BDS ne change pas le pas vertical de plus de 0,03 bloc d'un tick à l'autre en errance, et
/// ne dépasse pas 0,16 bloc par tick (0,38 en colère) ; au-delà, le ressort seul faisait des pas de 0,96 bloc.
const SPRING_MAX_ACCEL: f64 = 0.03;
const VERTICAL_MAX: f64 = HOVER_ACCEL / (1.0 - HOVER_DRAG);
/// Multiplicateurs de vitesse : poursuite (`melee_box_attack`) et fuite après la piqûre (`panic`).
const ANGRY_SPEED: f64 = 1.4;
const PANIC_SPEED: f64 = 1.25;
/// Pas d'un tick sous lequel BDS ôte le drapeau MOVING (abeille posée sur la fleur : ôté à 0,025 bloc par tick).
const MOVING_STEP: f64 = 0.02;

/// `random_hover` : portée horizontale et hauteur de vol au-dessus du sol.
const HOVER_XZ: f64 = 8.0;
const HOVER_HEIGHT: [f64; 2] = [1.0, 4.0];
/// Point de vol atteint : l'abeille en choisit un autre.
const HOVER_REACHED: f64 = 1.0;

/// `look_for_food` (`move_to_block`) : recherche de fleurs, une chance sur deux par tick.
const FLOWER_RANGE: i32 = 6;
const FLOWER_HEIGHT: i32 = 4;
/// Rayon d'arrivée sur la fleur ; le séjour (20 s) compte à partir de là. Relevé : 19,7 s entre l'entrée dans le
/// rayon et la prise du nectar.
const FLOWER_GOAL: f64 = 1.0;
const FLOWER_STAY: u32 = 400;
/// Dans le rayon, BDS n'accélère plus : l'abeille glisse à 0,0376 bloc par tick vers le centre du bloc de la fleur
/// et s'arrête à mi-hauteur du bloc.
const SETTLE_STEP: f64 = 0.0376;
/// Minuterie de `look_for_food` : sans nectar au bout de 180 s, l'abeille rentre.
const FOOD_TIMEOUT: u32 = 3600;

/// `find_hive` : recherche d'une ruche (16 blocs, 10 en hauteur), rayon d'entrée 0,633 autour du centre de la case
/// libre voisine la plus proche. Relevé : l'abeille entre par le côté par lequel elle arrive.
const HIVE_RANGE: i32 = 16;
const HIVE_HEIGHT: i32 = 10;
const HIVE_GOAL: f64 = 0.633;
/// Nouvelle recherche de ruche (aucune trouvée, ruche pleine) : `hive_full` attend 5 à 20 s.
const HIVE_RETRY: [u32; 2] = [100, 400];

/// `minecraft:angry` : 25 s, colère portée aux abeilles à moins de 20 blocs.
pub const ANGER_TICKS: u32 = 500;
pub const ANGER_RANGE: f32 = 20.0;
/// `melee_box_attack` : la boîte de l'abeille élargie de 0,8 bloc touche celle du joueur. Relevé : piqûre à 1,35
/// bloc de centre à centre.
const ATTACK_REACH: f64 = 0.8;
const PLAYER_HALF_WIDTH: f64 = 0.3;
const PLAYER_HEIGHT: f64 = 1.8;
/// Dégâts de la piqûre (`easy_attack`, `normal_attack`, `hard_attack` : 2).
const STING_DAMAGE: f32 = 2.0;
/// `countdown_to_perish` : mort 10 à 60 s après la piqûre. Relevé : 24,9, 54,7 et 55,1 s.
const PERISH_TICKS: [u32; 2] = [200, 1200];

/// Clés de métadonnées que l'abeille change : cible, `MARK_VARIANT`, son d'ambiance (intervalle, portée, nom).
const TARGET_KEY: u32 = 6;
const MARK_VARIANT_KEY: u32 = 43;
const SOUND_VALUE_KEY: u32 = 108;
const SOUND_RANGE_KEY: u32 = 109;
const SOUND_EVENT_KEY: u32 = 110;

/// Ce que le contrôleur d'un volant (abeille, perroquet, vex) demande au gestionnaire des mobs, après son tick.
#[derive(Debug, Clone, PartialEq)]
pub enum FlightRequest {
    /// SetActorData des clés données ; avec les propriétés d'entité si `properties`.
    Sync { keys: Vec<u32>, properties: bool },
    /// Entrée dans la ruche `hive` (`minecraft:bee_returned_to_hive`), avec ou sans nectar.
    EnterHive { hive: [i32; 3], nectar: bool },
    /// Colère portée aux abeilles proches (`broadcastAnger`).
    BroadcastAnger { target: u64 },
    /// Coup porté au joueur `target` : piqûre de l’abeille (une seule, `attack_once`), charge du vex.
    Strike { target: u64, damage: f32 },
    /// Fin de `countdown_to_perish` (`hurt_on_condition`, cause `none`, 999 points).
    Perish,
}

enum Task {
    /// `random_hover`, avec la recherche de fleurs de `look_for_food`.
    Wander,
    /// `move_to_block` vers une fleur ; `stay` compte le séjour une fois dans le rayon.
    Flower { block: [i32; 3], stay: Option<u32> },
    /// `go_home` ou `find_hive` : la ruche et la case par laquelle entrer.
    Hive { block: [i32; 3], entry: [f64; 3] },
}

// shortcut: ruche, nectar et piqûre vivent dans l'IA et ne sont pas sauvegardés avec le monde (une abeille relue repart
// sans maison) ; à reprendre en écrivant `HivePos` et les groupes de composants de BDS dans `mob_storage`.
struct Bee {
    /// Premier tick joué : BDS ôte la gravité et lève BREATHING dans le SetActorData qui suit l'AddActor.
    started: bool,
    task: Task,
    target: Option<[f64; 3]>,
    nectar: bool,
    food_ticks: u32,
    hive_wait: u32,
    angry: bool,
    /// Ticks avant la mort, après la piqûre.
    perish: Option<u32>,
}

pub(super) fn behavior_group() -> BehaviorGroup {
    BehaviorGroup::new(
        vec![],
        vec![],
        vec![],
        vec![Box::new(Bee {
            task: Task::Wander,
            target: None,
            nectar: false,
            food_ticks: FOOD_TIMEOUT,
            hive_wait: 0,
            angry: false,
            perish: None,
            started: false,
        })],
        false,
    )
}

impl Controller for Bee {
    fn control(&mut self, ctx: &mut ControlCtx) {
        let flags = [
            entity_flags::MOVING,
            entity_flags::ANGRY,
            entity_flags::HAS_GRAVITY,
            entity_flags::BREATHING,
        ];
        let flags_before = flags.map(|bit| ctx.base.has_entity_flag(bit));
        if !std::mem::replace(&mut self.started, true) {
            ctx.base.set_entity_flag(entity_flags::HAS_GRAVITY, false);
            ctx.base.set_entity_flag(entity_flags::BREATHING, true);
        }
        let mut keys = Vec::new();
        let mut properties = false;
        // Une abeille frappée ne fuit pas (pas de `panic` hors du feu et de la piqûre).
        ctx.memory.panic = None;

        let speed = if let Some(left) = self.perish.as_mut() {
            *left = left.saturating_sub(1);
            if *left == 0 {
                ctx.memory.flight.push(FlightRequest::Perish);
            }
            self.wander(ctx);
            PANIC_SPEED
        } else if let Some(target) = ctx.memory.aggro_target {
            if !self.angry {
                // `on_target_acquired` → `attacked` : colère, cible affichée, colère portée au groupe.
                self.angry = true;
                ctx.memory.aggro_ticks = ANGER_TICKS;
                ctx.base.set_entity_flag(entity_flags::ANGRY, true);
                set_target(ctx.base, Some(target));
                keys.push(TARGET_KEY);
                ctx.memory
                    .flight
                    .push(FlightRequest::BroadcastAnger { target });
            }
            self.chase(ctx, target, &mut keys);
            ANGRY_SPEED
        } else {
            if self.angry {
                // `calmed_down` : la colère retombe, l'abeille rentre.
                self.angry = false;
                ctx.base.set_entity_flag(entity_flags::ANGRY, false);
                set_target(ctx.base, None);
                keys.push(TARGET_KEY);
                self.go_home(ctx);
            }
            self.forage(ctx, &mut keys, &mut properties);
            1.0
        };

        let settling = matches!(self.task, Task::Flower { stay: Some(_), .. });
        let moved = if settling {
            self.settle(ctx)
        } else if self.perish.is_none() && !self.angry && self.entering(ctx) {
            0.0
        } else {
            self.fly(ctx, speed)
        };
        ctx.base
            .set_entity_flag(entity_flags::MOVING, moved > MOVING_STEP);
        if flags.map(|bit| ctx.base.has_entity_flag(bit)) != flags_before {
            keys.insert(0, 0);
        }
        if !keys.is_empty() || properties {
            ctx.memory
                .flight
                .push(FlightRequest::Sync { keys, properties });
        }
    }
}

impl Bee {
    /// Errance, fleurs et ruche (`look_for_food`, `return_to_home`, `find_hive`).
    fn forage(&mut self, ctx: &mut ControlCtx, keys: &mut Vec<u32>, properties: &mut bool) {
        if !self.nectar {
            self.food_ticks = self.food_ticks.saturating_sub(1);
            if self.food_ticks == 0 && matches!(self.task, Task::Wander) {
                // `find_flower_timeout` : retour à la ruche, puis nouvelle recherche de fleurs.
                self.food_ticks = FOOD_TIMEOUT;
                self.go_home(ctx);
            }
        }
        match &mut self.task {
            Task::Wander => {
                if self.hive_wait > 0 {
                    self.hive_wait -= 1;
                    if self.hive_wait == 0 && self.nectar {
                        self.go_home(ctx);
                    }
                }
                let mut rng = rand::thread_rng();
                if !self.nectar && rng.gen_bool(0.5) {
                    if let Some(block) = find_flower(ctx.chunk_cache, ctx.base.position, &mut rng) {
                        self.task = Task::Flower { block, stay: None };
                        self.target = Some(flower_point(block));
                        return;
                    }
                }
                self.wander(ctx);
            }
            Task::Flower { block, stay } => {
                let block = *block;
                if !is_flower(ctx.chunk_cache, block) {
                    self.task = Task::Wander;
                    self.target = None;
                    return;
                }
                match stay {
                    None => {
                        let point = flower_point(block);
                        self.target = Some(point);
                        if distance(ctx.base, point) < FLOWER_GOAL {
                            *stay = Some(FLOWER_STAY);
                        }
                    }
                    Some(left) => {
                        *left -= 1;
                        if *left == 0 {
                            // `collected_nectar` : propriété `has_nectar`, son par défaut, retour à la ruche.
                            self.nectar = true;
                            set_nectar_property(ctx.base);
                            set_sound(ctx.base, 0.0, 0.0, "ambient");
                            keys.extend([SOUND_VALUE_KEY, SOUND_RANGE_KEY, SOUND_EVENT_KEY]);
                            *properties = true;
                            self.go_home(ctx);
                        }
                    }
                }
            }
            Task::Hive { block, .. } => {
                if !is_hive(ctx.chunk_cache, *block) {
                    ctx.memory.home = None;
                    self.go_home(ctx);
                }
            }
        }
    }

    /// `go_home` vers la ruche connue, sinon `find_hive` ; sans ruche, errance et nouvel essai plus tard.
    fn go_home(&mut self, ctx: &mut ControlCtx) {
        let position = ctx.base.position;
        let home = ctx
            .memory
            .home
            .filter(|&block| is_hive(ctx.chunk_cache, block))
            .or_else(|| find_hive(ctx.chunk_cache, position));
        let entry = home.and_then(|block| hive_entry(ctx.chunk_cache, block, position));
        match (home, entry) {
            (Some(block), Some(entry)) => {
                self.task = Task::Hive { block, entry };
                self.target = Some(entry);
            }
            _ => {
                self.task = Task::Wander;
                self.target = None;
                self.hive_wait = rand::thread_rng().gen_range(HIVE_RETRY[0]..=HIVE_RETRY[1]);
            }
        }
    }

    /// Arrivée devant la ruche : l'abeille y entre (le gestionnaire la retire du monde).
    fn entering(&mut self, ctx: &mut ControlCtx) -> bool {
        let Task::Hive { block, entry } = self.task else {
            return false;
        };
        if distance(ctx.base, entry) >= HIVE_GOAL {
            return false;
        }
        ctx.memory.flight.push(FlightRequest::EnterHive {
            hive: block,
            nectar: self.nectar,
        });
        // Si la ruche refuse (pleine), le gestionnaire remet l'attente de `hive_full`.
        self.task = Task::Wander;
        self.target = None;
        self.hive_wait = rand::thread_rng().gen_range(HIVE_RETRY[0]..=HIVE_RETRY[1]);
        true
    }

    /// Point de vol de `random_hover`, tiré quand le précédent est atteint.
    fn wander(&mut self, ctx: &mut ControlCtx) {
        let reached = self.target.is_none_or(|target| {
            let [dx, _, dz] = offset(ctx.base, target);
            dx.hypot(dz) < HOVER_REACHED
        });
        if reached {
            self.target = Some(hover_point(ctx.chunk_cache, ctx.base));
        }
    }

    /// Poursuite du joueur et piqûre au contact.
    fn chase(&mut self, ctx: &mut ControlCtx, target: u64, keys: &mut Vec<u32>) {
        let Some(player) = ctx
            .players
            .iter()
            .find(|player| player.runtime_id == target && player.alive)
        else {
            ctx.memory.aggro_target = None;
            ctx.memory.aggro_ticks = 0;
            return;
        };
        let feet = player.position.map(f64::from);
        self.target = Some([feet[0], feet[1] + 1.0, feet[2]]);
        let (width, height) = ctx.kind.size();
        let half = f64::from(width) / 2.0 + ATTACK_REACH;
        let position = ctx.base.position.map(f64::from);
        let horizontal = (position[0] - feet[0])
            .abs()
            .max((position[2] - feet[2]).abs());
        let vertical =
            position[1] < feet[1] + PLAYER_HEIGHT && position[1] + f64::from(height) > feet[1];
        if horizontal <= half + PLAYER_HALF_WIDTH && vertical {
            // `attack_once` puis `countdown_to_perish` : plus de colère, `MARK_VARIANT` 1, fuite, mort à terme.
            ctx.memory.flight.push(FlightRequest::Strike {
                target,
                damage: STING_DAMAGE,
            });
            ctx.memory.aggro_target = None;
            ctx.memory.aggro_ticks = 0;
            self.angry = false;
            self.perish = Some(rand::thread_rng().gen_range(PERISH_TICKS[0]..=PERISH_TICKS[1]));
            self.task = Task::Wander;
            self.target = None;
            ctx.base.set_entity_flag(entity_flags::ANGRY, false);
            set_target(ctx.base, None);
            ctx.base
                .set_metadata(MARK_VARIANT_KEY, 2, MetadataValue::Int(1));
            // Relevé : la clé 108 passe à 6 dans le même SetActorData, sans 109 ni 110.
            ctx.base
                .set_metadata(SOUND_VALUE_KEY, 3, MetadataValue::Float(6.0));
            keys.extend([TARGET_KEY, MARK_VARIANT_KEY, SOUND_VALUE_KEY]);
        }
    }

    /// Un tick de vol vers le point visé, avec les collisions. Renvoie la longueur du pas.
    fn fly(&mut self, ctx: &mut ControlCtx, speed: f64) -> f64 {
        let base = &mut *ctx.base;
        let mut step = base.velocity.map(f64::from);
        if let Some(target) = self.target {
            let [dx, dy, dz] = offset(base, target);
            let horizontal = dx.hypot(dz);
            if horizontal > f64::EPSILON {
                let accel = HOVER_ACCEL * speed / horizontal;
                step[0] = step[0] * HOVER_DRAG + dx * accel;
                step[2] = step[2] * HOVER_DRAG + dz * accel;
            }
            let spring =
                (dy * SPRING_STIFFNESS).clamp(-SPRING_MAX_ACCEL * speed, SPRING_MAX_ACCEL * speed);
            step[1] = (step[1] * SPRING_DAMPING + spring)
                .clamp(-VERTICAL_MAX * speed, VERTICAL_MAX * speed);
        } else {
            step = [
                step[0] * HOVER_DRAG,
                step[1] * SPRING_DAMPING,
                step[2] * HOVER_DRAG,
            ];
        }
        move_box(ctx.chunk_cache, base, ctx.kind, step)
    }

    /// Séjour sur la fleur : glissement à vitesse constante vers le point de repos, puis immobile.
    fn settle(&mut self, ctx: &mut ControlCtx) -> f64 {
        let Task::Flower { block, .. } = self.task else {
            return 0.0;
        };
        let rest = [
            f64::from(block[0]) + 0.5,
            f64::from(block[1]) + 0.5,
            f64::from(block[2]) + 0.5,
        ];
        let delta = offset(ctx.base, rest);
        let length = delta[0].hypot(delta[1]).hypot(delta[2]);
        let step = if length > SETTLE_STEP {
            delta.map(|value| value * SETTLE_STEP / length)
        } else {
            delta
        };
        let moved = move_box(ctx.chunk_cache, ctx.base, ctx.kind, step);
        ctx.base.velocity = [0.0; 3];
        moved
    }
}

/// Déplace la boîte de `step` avec les collisions ; la vitesse gardée est le pas fait, à zéro sur un axe bloqué.
pub(super) fn move_box(
    cache: &mut ChunkCache,
    base: &mut EntityBase,
    kind: crate::mob_entities::MobKind,
    step: [f64; 3],
) -> f64 {
    let (width, height) = kind.size();
    let result = crate::mob_physics::fly_with_collisions(
        cache,
        base.position.map(f64::from),
        f64::from(width),
        f64::from(height),
        step,
    );
    base.position = result.position.map(|value| value as f32);
    base.on_ground = result.on_ground;
    base.velocity = std::array::from_fn(|axis| {
        if result.moved[axis] == step[axis] {
            step[axis] as f32
        } else {
            0.0
        }
    });
    if step[0] != 0.0 || step[2] != 0.0 {
        face_flight(base, step[0], step[2]);
    }
    result.moved[0]
        .hypot(result.moved[1])
        .hypot(result.moved[2])
}

fn offset(base: &EntityBase, target: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| target[axis] - f64::from(base.position[axis]))
}

fn distance(base: &EntityBase, target: [f64; 3]) -> f64 {
    let [dx, dy, dz] = offset(base, target);
    dx.hypot(dy).hypot(dz)
}

/// Point de `random_hover` : vers l'avant (demi-plan du regard, comme `HoverRandomPos` de Java, d'où la dérive de
/// 72 blocs en 44 s relevée sur BDS sans ruche), à 1 à 4 blocs au-dessus du sol de la colonne choisie.
fn hover_point(cache: &ChunkCache, base: &EntityBase) -> [f64; 3] {
    let mut rng = rand::thread_rng();
    let position = base.position.map(f64::from);
    let heading = f64::from(base.yaw).to_radians();
    let angle = heading + rng.gen_range(-1.0..1.0) * std::f64::consts::FRAC_PI_2;
    let reach = rng.gen::<f64>().sqrt() * HOVER_XZ;
    // Lacet de Bedrock : 0 vers +Z, 90 vers -X.
    let x = position[0] - angle.sin() * reach;
    let z = position[2] + angle.cos() * reach;
    let height = rng.gen_range(HOVER_HEIGHT[0]..HOVER_HEIGHT[1]);
    let ground = ground_below(cache, x, position[1] + HOVER_XZ, z).unwrap_or(position[1] - height);
    [x, ground + height, z]
}

/// Dessus du premier bloc plein sous `y` dans la colonne, sur 24 blocs au plus.
pub(super) fn ground_below(cache: &ChunkCache, x: f64, y: f64, z: f64) -> Option<f64> {
    let [bx, by, bz] = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
    (0..24).map(|depth| by - depth).find_map(|block_y| {
        let id = cache.peek_block(bx, block_y, bz)?;
        crate::projectile::ray::collision_boxes(id)
            .iter()
            .map(|bounds| bounds.max[1])
            .fold(None, |top: Option<f64>, value| {
                Some(top.map_or(value, |t| t.max(value)))
            })
            .map(|top| f64::from(block_y) + top)
    })
}

/// Fleurs de `look_for_food` (`target_blocks` de `bee.json`), hors blocs immergés.
const FLOWERS: &[&str] = &[
    "poppy",
    "blue_orchid",
    "allium",
    "azure_bluet",
    "red_tulip",
    "orange_tulip",
    "white_tulip",
    "pink_tulip",
    "oxeye_daisy",
    "cornflower",
    "lily_of_the_valley",
    "dandelion",
    "wither_rose",
    "sunflower",
    "lilac",
    "rose_bush",
    "peony",
    "flowering_azalea",
    "azalea_leaves_flowered",
    "mangrove_propagule",
    "pitcher_plant",
    "torchflower",
    "cherry_leaves",
    "pink_petals",
    "open_eyeblossom",
    "wildflowers",
    "cactus_flower",
    "chorus_flower",
    "spore_blossom",
];

fn is_flower(cache: &ChunkCache, block: [i32; 3]) -> bool {
    cache
        .peek_block(block[0], block[1], block[2])
        .is_some_and(|id| FLOWERS.contains(&crate::block::state::short_name(id)))
        && cache
            .peek_liquid(block[0], block[1], block[2])
            .is_none_or(|id| crate::block::state::short_name(id) == "air")
}

/// Point visé sur une fleur : centre du bloc plus `target_offset` (0, 0,25, 0).
fn flower_point(block: [i32; 3]) -> [f64; 3] {
    [
        f64::from(block[0]) + 0.5,
        f64::from(block[1]) + 0.75,
        f64::from(block[2]) + 0.5,
    ]
}

/// `target_selection_method` « random » : une fleur au hasard parmi celles de la zone.
fn find_flower(cache: &ChunkCache, position: [f32; 3], rng: &mut impl Rng) -> Option<[i32; 3]> {
    let [x, y, z] = position.map(|value| value.floor() as i32);
    let mut found = Vec::new();
    for dy in -FLOWER_HEIGHT..=FLOWER_HEIGHT {
        for dx in -FLOWER_RANGE..=FLOWER_RANGE {
            for dz in -FLOWER_RANGE..=FLOWER_RANGE {
                let block = [x + dx, y + dy, z + dz];
                if is_flower(cache, block) {
                    found.push(block);
                }
            }
        }
    }
    (!found.is_empty()).then(|| found[rng.gen_range(0..found.len())])
}

pub(crate) fn is_hive(cache: &ChunkCache, block: [i32; 3]) -> bool {
    cache
        .peek_block(block[0], block[1], block[2])
        .is_some_and(|id| matches!(crate::block::state::short_name(id), "beehive" | "bee_nest"))
}

/// Ruche la plus proche (`find_hive`).
fn find_hive(cache: &ChunkCache, position: [f32; 3]) -> Option<[i32; 3]> {
    let [x, y, z] = position.map(|value| value.floor() as i32);
    let mut best: Option<(i32, [i32; 3])> = None;
    for dy in -HIVE_HEIGHT..=HIVE_HEIGHT {
        for dx in -HIVE_RANGE..=HIVE_RANGE {
            for dz in -HIVE_RANGE..=HIVE_RANGE {
                let block = [x + dx, y + dy, z + dz];
                let distance = dx * dx + dy * dy + dz * dz;
                if best.is_none_or(|(d, _)| distance < d) && is_hive(cache, block) {
                    best = Some((distance, block));
                }
            }
        }
    }
    best.map(|(_, block)| block)
}

/// Centre de la case libre voisine de la ruche la plus proche de l'abeille (côtés et dessus).
fn hive_entry(cache: &ChunkCache, hive: [i32; 3], position: [f32; 3]) -> Option<[f64; 3]> {
    let position = position.map(f64::from);
    [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0]]
        .into_iter()
        .map(|[dx, dy, dz]| [hive[0] + dx, hive[1] + dy, hive[2] + dz])
        .filter(|&[x, y, z]| {
            cache
                .peek_block(x, y, z)
                .is_some_and(|id| crate::projectile::ray::collision_boxes(id).is_empty())
        })
        .map(|block| block.map(|value| f64::from(value) + 0.5))
        .min_by(|a, b| {
            let da = (0..3).map(|i| (a[i] - position[i]).powi(2)).sum::<f64>();
            let db = (0..3).map(|i| (b[i] - position[i]).powi(2)).sum::<f64>();
            da.total_cmp(&db)
        })
}

/// Case devant la ruche (`direction` : 0 sud, 1 ouest, 2 nord, 3 est), où l'abeille ressort. Relevé : ruche en
/// (10, -60, 0) tournée vers l'ouest, abeille ressortie en (9,5, -59,5, 0,5).
pub(crate) fn hive_exit(hive: [i32; 3], direction: i32) -> [f32; 3] {
    let [dx, dz] = match direction {
        0 => [0, 1],
        1 => [-1, 0],
        2 => [0, -1],
        _ => [1, 0],
    };
    [
        (hive[0] + dx) as f32 + 0.5,
        hive[1] as f32 + 0.5,
        (hive[2] + dz) as f32 + 0.5,
    ]
}

fn set_target(base: &mut EntityBase, target: Option<u64>) {
    let value = target.map_or(0, crate::player_registry::unique_id_of);
    base.set_metadata(TARGET_KEY, 7, MetadataValue::Long(value));
}

fn set_sound(base: &mut EntityBase, value: f32, range: f32, event: &str) {
    base.set_metadata(SOUND_VALUE_KEY, 3, MetadataValue::Float(value));
    base.set_metadata(SOUND_RANGE_KEY, 3, MetadataValue::Float(range));
    base.set_metadata(SOUND_EVENT_KEY, 4, MetadataValue::String(event.into()));
}

/// Propriété `minecraft:has_nectar` (indice 0, seule propriété de l'abeille).
fn set_nectar_property(base: &mut EntityBase) {
    match base
        .properties
        .ints
        .iter_mut()
        .find(|(index, _)| *index == 0)
    {
        Some(entry) => entry.1 = 1,
        None => base.properties.ints.push((0, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_is_in_front_of_the_hive() {
        assert_eq!(hive_exit([10, -60, 0], 1), [9.5, -59.5, 0.5]);
        assert_eq!(hive_exit([10, -60, 0], 0), [10.5, -59.5, 1.5]);
    }

    #[test]
    fn cruise_speed_matches_bds() {
        // Ligne droite : le pas horizontal tend vers 0,0155 / 0,09 = 0,172 bloc par tick ; BDS va de 0,15 à 0,16
        // en errance parce que le point visé change de direction.
        let mut step = 0.0;
        for _ in 0..60 {
            step = step * HOVER_DRAG + HOVER_ACCEL;
        }
        assert!((step - HOVER_ACCEL / (1.0 - HOVER_DRAG)).abs() < 0.001);
    }
}
