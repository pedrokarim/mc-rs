//! Executors — la logique exécutée par les behaviors. Port de
//! `server/.../ai/executor/` d'Allay (MeleeAttack, FlatRandomRoam) + un Panic/Flee.

use rand::Rng;

use super::behavior::Executor;
use super::memory::Memory;
use super::{AiEffect, ExecCtx};
use crate::entity::EntityBase;

/// Distance² « cible atteinte » pour le roam.
const TARGET_REACHED_DIST_SQ: f64 = 1.0;
/// Ticks de jeu sans progrès avant d'abandonner une cible de roam.
const MAX_STUCK_TICKS: u32 = 40;
/// Intervalle d'errance : entre deux balades, le mob attend (chance 1/INTERVAL
/// par tick de jeu) avant de choisir une nouvelle destination. Fidèle à vanilla
/// `minecraft:behavior.random_stroll` (`interval` défaut 120 ticks).
const ROAM_INTERVAL: u32 = 120;

/// Position 3D d'un joueur par runtime id (cherchée dans le snapshot).
fn player_pos(players: &[super::PlayerSnapshot], runtime_id: u64) -> Option<[f32; 3]> {
    players
        .iter()
        .find(|p| p.runtime_id == runtime_id && p.is_attackable())
        .map(|p| p.position)
}

/// Distance² 3D entre deux positions.
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f64 {
    let dx = (a[0] - b[0]) as f64;
    let dy = (a[1] - b[1]) as f64;
    let dz = (a[2] - b[2]) as f64;
    dx * dx + dy * dy + dz * dz
}

// ---------------------------------------------------------------------------
// Attaque mêlée (chasse + frappe) — port `MeleeAttackExecutor`
// ---------------------------------------------------------------------------

pub struct MeleeAttackExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    attack_range_sq: f64,
    /// Boîte d'attaque de `minecraft:behavior.melee_box_attack` : (demi-largeur du mob plus
    /// `horizontal_reach`, hauteur du mob). `None` : portée sphérique `attack_range_sq`.
    attack_box: Option<(f32, f32)>,
    cooldown: u32,
    attack_tick: u32,
    last_target_block: Option<[i32; 3]>,
    /// Bondit sur la cible proche (`minecraft:behavior.leap_at_target`).
    leap: bool,
}

/// Distance horizontale de centre à centre sous laquelle l'araignée bondit (BDS 1.26.66.1,
/// `spider_web.json` et `spider_web2.json`, joueur tenu en place par une toile : aucun bond au-delà de 1,9 bloc
/// sur 160 ticks au sol entre 1,9 et 3 blocs ; 56 bonds sur 185 ticks entre 1,0 et 1,3).
const LEAP_DISTANCE: f32 = 1.3;
/// Distance sous laquelle elle ne bondit plus (même relevé : aucun bond sur 89 ticks sous 0,5 bloc).
const LEAP_MIN_DISTANCE: f32 = 0.5;
/// Chance de bondir à chaque tick au sol sous [`LEAP_DISTANCE`] (même relevé : 0,30).
// shortcut: déclencheur du bond approché par une distance et une chance mesurées (BDS bondit aussi, plus rarement, entre 0,5 et 0,9 bloc et entre 1,3 et 1,9), à reprendre si un relevé isole la règle exacte.
const LEAP_CHANCE: f64 = 0.3;

/// Demi-largeur et hauteur de la boîte d'un joueur.
pub(super) const PLAYER_HALF_WIDTH: f32 = 0.3;
const PLAYER_HEIGHT: f32 = 1.8;

/// La boîte d'attaque d'un mob en `mob` (pieds), élargie de `reach` à l'horizontale, touche-t-elle le
/// joueur dont les pieds sont en `target` ? Relevé sur BDS 1.26.66.1 (survie-combat) : le zombie
/// (0,6 de large, portée par défaut 0,8) frappe à 1,44 bloc du centre du joueur.
fn box_touches(mob: [f32; 3], half_reach: f32, height: f32, target: [f32; 3]) -> bool {
    let limit = half_reach + PLAYER_HALF_WIDTH;
    (mob[0] - target[0]).abs() <= limit
        && (mob[2] - target[2]).abs() <= limit
        && mob[1] <= target[1] + PLAYER_HEIGHT
        && target[1] <= mob[1] + height
}

impl MeleeAttackExecutor {
    pub fn new(speed: f32, max_sense_range: f64, attack_range: f64, cooldown: u32) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            attack_range_sq: attack_range * attack_range,
            attack_box: None,
            cooldown,
            attack_tick: 0,
            last_target_block: None,
            leap: false,
        }
    }

    /// Bondit sur la cible proche (`leap_at_target`). Le bond relevé sur BDS est un saut ordinaire
    /// (0,42 bloc par tick vers le haut, comme `jump.static`, pas le `yd` de 0,4 de la définition) pendant
    /// que la marche continue.
    pub fn with_leap(mut self) -> Self {
        self.leap = true;
        self
    }

    /// Frappe dans une boîte (`melee_box_attack`) plutôt que dans une sphère.
    pub fn with_attack_box(mut self, half_reach: f32, height: f32) -> Self {
        self.attack_box = Some((half_reach, height));
        self
    }
}

impl Executor for MeleeAttackExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
        self.last_target_block = None;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        self.attack_tick += 1;

        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };

        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        // Chasse : pose la cible de mouvement (le RouteFinder s'en occupe) + la
        // cible de regard (yeux du joueur, hauteur approximée).
        ctx.memory.move_target = Some([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);

        // Force un recalcul de route si la cible a changé de bloc.
        let tblock = [
            tpos[0].floor() as i32,
            tpos[1].floor() as i32,
            tpos[2].floor() as i32,
        ];
        if self.last_target_block != Some(tblock) {
            ctx.memory.route_update_required = true;
            self.last_target_block = Some(tblock);
        }

        if self.leap && ctx.base.on_ground {
            let (dx, dz) = (
                tpos[0] - ctx.base.position[0],
                tpos[2] - ctx.base.position[2],
            );
            let d2 = dx * dx + dz * dz;
            if (LEAP_MIN_DISTANCE * LEAP_MIN_DISTANCE..=LEAP_DISTANCE * LEAP_DISTANCE).contains(&d2)
                && rand::thread_rng().gen_bool(LEAP_CHANCE)
            {
                ctx.memory.leap = true;
            }
        }

        // Frappe si à portée et cooldown écoulé.
        let in_reach = match self.attack_box {
            Some((half_reach, height)) => box_touches(ctx.base.position, half_reach, height, tpos),
            None => d2 <= self.attack_range_sq,
        };
        // `attack_tick` vient d'être incrémenté : `>=` frappe toutes les `cooldown` ticks. Sur BDS
        // 1.26.66.1, le zombie frappe le joueur toutes les 20 ticks (survie-combat, zombie-attaque).
        if in_reach && self.attack_tick >= self.cooldown {
            let damage = ctx.kind.attack_damage();
            if damage > 0.0 {
                ctx.effects.push(AiEffect::Attack {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    attacker_position: ctx.base.position,
                    target_runtime_id: target_id,
                    damage,
                    kinetic: None,
                });
            }
            self.attack_tick = 0;
        }

        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
        self.last_target_block = None;
    }
}

// ---------------------------------------------------------------------------
// Creeper : chasse + amorçage (fuse) + explosion
// ---------------------------------------------------------------------------

/// Le creeper traque le joueur ; à portée d'amorçage il s'arrête et amorce
/// (fuse). Si le joueur s'éloigne, le fuse se réinitialise. À la fin du fuse, il
/// émet [`AiEffect::Explode`] (le mob est ensuite retiré par `main.rs`).
pub struct CreeperSwellExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    ignite_range_sq: f64,
    /// Distance au-delà de laquelle une mèche allumée s'éteint (`swell.stop_distance`).
    stop_range_sq: f64,
    fuse_max: u32,
    fuse_tick: u32,
}

impl CreeperSwellExecutor {
    pub fn new(speed: f32, max_sense_range: f64, ignite_range: f64, fuse_max: u32) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            ignite_range_sq: ignite_range * ignite_range,
            stop_range_sq: ignite_range * ignite_range,
            fuse_max,
            fuse_tick: 0,
        }
    }

    /// Distances de `minecraft:behavior.swell` : amorçage sous `start`, extinction au-delà de `stop`.
    pub fn with_distances(mut self, start: f64, stop: f64) -> Self {
        self.ignite_range_sq = start * start;
        self.stop_range_sq = stop.max(start) * stop.max(start);
        self
    }
}

impl Executor for CreeperSwellExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.fuse_tick = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);

        let in_range = if self.fuse_tick > 0 {
            d2 <= self.stop_range_sq
        } else {
            d2 <= self.ignite_range_sq
        };
        if in_range {
            // À portée : on s'arrête et on amorce. Sur BDS 1.26.66.1 (mobs_movement.json, étape
            // creeper), la clé 55 vaut 29 au tick de l'amorçage, descend d'un par tick jusqu'à 0, et
            // l'explosion a lieu au tick suivant : 30 ticks en tout.
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            self.fuse_tick += 1;
            if self.fuse_tick > self.fuse_max {
                ctx.memory.fuse = None;
                ctx.effects.push(AiEffect::Explode {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    center: ctx.base.position,
                });
                return false; // explose → le mob sera retiré
            }
            ctx.memory.fuse = Some(self.fuse_max - self.fuse_tick);
        } else {
            // Joueur hors de portée : on désamorce et on continue de traquer.
            self.fuse_tick = 0;
            ctx.memory.fuse = None;
            ctx.memory
                .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        }

        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.fuse_tick = 0;
        memory.fuse = None;
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Skeleton : tir à l'arc (kite + visée balistique)
// ---------------------------------------------------------------------------

/// Départ d'une flèche de mob : `eye_height` (0,9 × 1,9 pour le squelette et le pillard) moins 0,1
/// (`offset` de `arrow.json`), et un bloc devant le tireur. BDS 1.26.66.1 (`ranged.json`) : flèche du
/// squelette 1,03 bloc devant lui, du pillard 1,0, toutes deux à 1,61 au-dessus des pieds.
const SHOOTER_EYE: f32 = 1.61;
const SHOOTER_FORWARD: f32 = 1.0;
/// Gravité d'une flèche par tick de jeu (`projectile::ProjectileKind::gravity`), pour compenser la chute
/// lors de la visée balistique.
const ARROW_GRAVITY_COMP: f32 = 0.05;
/// Les vitesses des boules de feu sont réglées en blocs par tick serveur (100 par seconde) ; les
/// projectiles avancent par tick de jeu.
const SERVER_TICKS_PER_GAME_TICK: f32 = 5.0;

/// Le squelette garde ses distances (recule si trop près, s'approche si trop
/// loin), vise le joueur et tire des flèches via [`AiEffect::ShootArrow`].
pub struct BowAttackExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    min_range_sq: f64,
    shoot_range_sq: f64,
    arrow_speed: f32,
    damage: f32,
    cooldown: u32,
    draw_tick: u32,
    /// `Some(actor_type)` → lance ce projectile (ex potion de sorcière) au lieu
    /// d'une flèche.
    thrown: Option<&'static str>,
    /// Paramètres de `ranged_attack` ; `None` : ancien tir qui garde ses distances.
    ranged: Option<RangedSpec>,
    /// Ticks depuis la prise de cible (mode `ranged_attack`).
    see_time: u32,
    /// Ticks avant le prochain tir ; négatif tant que le délai n'est pas tiré (mode `ranged_attack`).
    attack_time: i32,
    /// Tir à l'arbalète (pillard) : chargement puis garde (`mob_crossbow`) au lieu du délai entre deux tirs.
    crossbow: bool,
}

/// Paramètres de `minecraft:behavior.ranged_attack`, en ticks de jeu et en blocs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangedSpec {
    pub min_ticks: f32,
    pub max_ticks: f32,
    pub radius: f32,
    pub sight_ticks: u32,
}

impl BowAttackExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        min_range: f64,
        shoot_range: f64,
        arrow_speed: f32,
        damage: f32,
        cooldown: u32,
    ) -> Self {
        Self::with_projectile(
            speed,
            max_sense_range,
            min_range,
            shoot_range,
            arrow_speed,
            damage,
            cooldown,
            None,
        )
    }

    /// Variante lançant un projectile nommé (ex sorcière qui jette des potions).
    #[allow(clippy::too_many_arguments)]
    pub fn with_projectile(
        speed: f32,
        max_sense_range: f64,
        min_range: f64,
        shoot_range: f64,
        arrow_speed: f32,
        damage: f32,
        cooldown: u32,
        thrown: Option<&'static str>,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            min_range_sq: min_range * min_range,
            shoot_range_sq: shoot_range * shoot_range,
            arrow_speed,
            damage,
            cooldown,
            draw_tick: 0,
            thrown,
            ranged: None,
            see_time: 0,
            attack_time: -1,
            crossbow: false,
        }
    }
}

impl BowAttackExecutor {
    /// Tir selon `minecraft:behavior.ranged_attack` de la définition (voir [`RangedSpec`]).
    pub fn with_ranged(mut self, spec: RangedSpec) -> Self {
        self.ranged = Some(spec);
        self
    }

    /// Tir à l'arbalète : la garde de l'arbalète chargée dure `attack_interval` (voir `mob_crossbow`).
    pub fn with_crossbow(mut self) -> Self {
        self.crossbow = true;
        self
    }

    /// Mode `ranged_attack` de Bedrock, relevé sur BDS 1.26.66.1 (survie-combat, squelette invoqué à
    /// 2 blocs du joueur) : le squelette marche vers sa cible tant qu'il ne la voit pas depuis
    /// `target_in_sight_time` (environ 1,1 s de marche relevée), puis s'arrête ; sa première flèche
    /// part 3,0 s après la prise de cible, la suivante 3,05 s plus tard (`attack_interval` de 3 s).
    /// Il ne recule pas devant le joueur.
    fn tick_ranged(&mut self, ctx: &mut ExecCtx, spec: RangedSpec, tpos: [f32; 3], d2: f64) {
        // shortcut: la cible tenue par le capteur (qui exige la ligne de vue à chaque balayage) vaut
        // vision ; à affiner quand l'exécuteur aura accès aux blocs.
        self.see_time += 1;
        let dist = d2.sqrt() as f32;
        if dist <= spec.radius && self.see_time >= spec.sight_ticks {
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
        } else {
            ctx.memory
                .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        }
        if self.crossbow {
            // Rien ne part hors de portée : l'arbalète abaissée attend.
            if ctx.memory.crossbow == Some(crate::mob_crossbow::Stage::Released)
                && dist > spec.radius
            {
                return;
            }
            let (stage, shoot) =
                crate::mob_crossbow::advance(ctx.memory.crossbow, spec.min_ticks as u32);
            ctx.memory.crossbow = Some(stage);
            if shoot {
                self.shoot(ctx, tpos);
            }
            return;
        }
        let ratio = dist / spec.radius;
        self.attack_time -= 1;
        if self.attack_time == 0 {
            let f = ratio.clamp(0.1, 1.0);
            self.attack_time =
                (f * (spec.max_ticks - spec.min_ticks) + spec.min_ticks).floor() as i32;
            if dist <= spec.radius {
                self.shoot(ctx, tpos);
            }
        } else if self.attack_time < 0 {
            let t = ratio.clamp(0.0, 1.0);
            self.attack_time =
                (spec.min_ticks + t * (spec.max_ticks - spec.min_ticks)).floor() as i32;
        }
    }

    fn shoot(&mut self, ctx: &mut ExecCtx, tpos: [f32; 3]) {
        let feet = ctx.base.position;
        let (to_x, to_z) = (tpos[0] - feet[0], tpos[2] - feet[2]);
        let horizontal = to_x.hypot(to_z).max(0.001);
        let forward = if self.thrown.is_none() {
            SHOOTER_FORWARD
        } else {
            0.0
        };
        let from = [
            feet[0] + to_x / horizontal * forward,
            feet[1] + SHOOTER_EYE,
            feet[2] + to_z / horizontal * forward,
        ];
        let target = [tpos[0], tpos[1] + 1.0, tpos[2]];
        let dx = target[0] - from[0];
        let dy = target[1] - from[1];
        let dz = target[2] - from[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
        let horiz = (dx * dx + dz * dz).sqrt();
        // Visée directe + compensation de la chute sur le temps de vol.
        let flight_ticks = horiz / self.arrow_speed;
        let vx = dx / dist * self.arrow_speed;
        let vz = dz / dist * self.arrow_speed;
        let vy = dy / dist * self.arrow_speed + 0.5 * ARROW_GRAVITY_COMP * flight_ticks;
        let [vx, vy, vz] = if self.thrown == Some("minecraft:splash_potion") {
            super::witch::potion_velocity(feet, tpos, self.arrow_speed)
        } else {
            [vx, vy, vz]
        };
        match self.thrown {
            Some(actor_type) => {
                // Le bullet du shulker poursuit sa cible (tête chercheuse).
                let homing_target = if actor_type == "minecraft:shulker_bullet" {
                    ctx.memory.nearest_player
                } else {
                    None
                };
                ctx.effects.push(AiEffect::ShootFireball {
                    shooter_runtime_id: ctx.base.entity_runtime_id,
                    from,
                    velocity: [vx, vy, vz],
                    damage: self.damage,
                    actor_type,
                    homing_target,
                    target: ctx.memory.target(),
                });
            }
            None => ctx.effects.push(AiEffect::ShootArrow {
                shooter_runtime_id: ctx.base.entity_runtime_id,
                from,
                velocity: [vx, vy, vz],
            }),
        }
    }
}

impl Executor for BowAttackExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.draw_tick = 0;
        self.see_time = 0;
        self.attack_time = -1;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);

        if let Some(spec) = self.ranged {
            self.tick_ranged(ctx, spec, tpos, d2);
            return true;
        }

        if d2 < self.min_range_sq {
            // Trop près : on recule (kite).
            let dx = (ctx.base.position[0] - tpos[0]) as f64;
            let dz = (ctx.base.position[2] - tpos[2]) as f64;
            let len = (dx * dx + dz * dz).sqrt().max(0.001);
            ctx.memory.chase([
                ctx.base.position[0] as f64 + dx / len * 6.0,
                ctx.base.position[1] as f64,
                ctx.base.position[2] as f64 + dz / len * 6.0,
            ]);
            self.draw_tick = 0;
        } else if d2 > self.shoot_range_sq {
            // Trop loin : on s'approche.
            ctx.memory
                .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
            self.draw_tick = 0;
        } else {
            // À bonne distance : on s'arrête, on bande l'arc, puis on tire.
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            self.draw_tick += 1;
            if self.draw_tick >= self.cooldown {
                self.draw_tick = 0;
                self.shoot(ctx, tpos);
            }
        }

        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.draw_tick = 0;
        // shortcut: perte de la cible en plein chargement non relevée sur BDS ; l'arbalète chargée le reste, le chargement en cours est perdu. À relever avec un pillard dont le joueur s'éloigne.
        if !matches!(
            memory.crossbow,
            Some(crate::mob_crossbow::Stage::Charged(_))
        ) {
            memory.crossbow = None;
        }
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Errance aléatoire — port `FlatRandomRoamExecutor`
// ---------------------------------------------------------------------------

/// Regard au repos : `minecraft:behavior.look_at_player` puis `minecraft:behavior.random_look_around`.
/// Comportement « core » : il tourne en même temps que la marche et le combat, comme les buts de regard
/// de vanilla, et n'écrit que `Memory::idle_look`, que le `LookController` ne suit qu'en l'absence de
/// `look_target`.
///
/// Paramètres lus dans la définition vanilla de l'espèce (`mob_definitions`), valeurs par défaut du
/// schéma Mojang (`minecraft_behavior.look_at_player.json`) : chance de 0,02 par tick, joueur à moins de
/// `look_distance` (8), regard tenu `look_time` (2 à 4 s). Pour `random_look_around`, chance de 0,02 et
/// durée de 2 à 4 s (documentation de bedrock-samples ; le schéma donne 20 à 40 sans unité, et les
/// regards d'une vache de BDS tiennent environ 2 s).
pub struct IdleLookExecutor {
    look_at_player: Option<LookParams>,
    random_look_around: Option<LookParams>,
    current: Option<(IdleTarget, u32)>,
}

/// Paramètres d'un comportement de regard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookParams {
    pub probability: f32,
    pub distance: f32,
    /// Durée en ticks de jeu (minimum, maximum).
    pub ticks: (u32, u32),
}

#[derive(Clone, Copy)]
enum IdleTarget {
    Player(u64),
    /// Point fixe : direction tirée au hasard, à hauteur des yeux.
    Point([f64; 3]),
}

impl IdleLookExecutor {
    pub fn new(look_at_player: Option<LookParams>, random_look_around: Option<LookParams>) -> Self {
        Self {
            look_at_player,
            random_look_around,
            current: None,
        }
    }

    fn start<R: Rng>(&mut self, rng: &mut R, ctx: &ExecCtx) {
        let eye = |p: [f32; 3]| [p[0] as f64, p[1] as f64 + 1.62, p[2] as f64];
        let pos = ctx.base.position;
        if let Some(params) = self.look_at_player {
            if rng.gen::<f32>() < params.probability {
                let nearest = ctx
                    .players
                    .iter()
                    .filter(|p| p.alive && p.gamemode != 3)
                    .map(|p| {
                        let d2: f32 = (0..3).map(|i| (p.position[i] - pos[i]).powi(2)).sum();
                        (p, d2)
                    })
                    .filter(|(_, d2)| *d2 <= params.distance * params.distance)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((player, _)) = nearest {
                    let ticks = rng.gen_range(params.ticks.0..=params.ticks.1);
                    self.current = Some((IdleTarget::Player(player.runtime_id), ticks));
                    return;
                }
            }
        }
        if let Some(params) = self.random_look_around {
            if rng.gen::<f32>() < params.probability {
                let angle = rng.gen_range(0.0..std::f64::consts::TAU);
                let at = eye(pos);
                let point = [at[0] + angle.cos(), at[1], at[2] + angle.sin()];
                let ticks = rng.gen_range(params.ticks.0..=params.ticks.1);
                self.current = Some((IdleTarget::Point(point), ticks));
            }
        }
    }
}

impl Executor for IdleLookExecutor {
    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        if let Some((target, ticks)) = self.current {
            let point = match target {
                IdleTarget::Player(id) => ctx
                    .players
                    .iter()
                    .find(|p| p.runtime_id == id && p.alive && p.gamemode != 3)
                    .filter(|p| {
                        let d2: f32 = (0..3)
                            .map(|i| (p.position[i] - ctx.base.position[i]).powi(2))
                            .sum();
                        let max = self.look_at_player.map_or(0.0, |l| l.distance);
                        d2 <= max * max
                    })
                    .map(|p| {
                        [
                            p.position[0] as f64,
                            p.position[1] as f64 + 1.62,
                            p.position[2] as f64,
                        ]
                    }),
                IdleTarget::Point(point) => Some(point),
            };
            match point {
                Some(point) if ticks > 0 => {
                    self.current = Some((target, ticks - 1));
                    ctx.memory.idle_look = Some(point);
                    return true;
                }
                _ => self.current = None,
            }
        }
        ctx.memory.idle_look = None;
        let mut rng = rand::thread_rng();
        self.start(&mut rng, ctx);
        true
    }
}

pub struct FlatRandomRoamExecutor {
    speed: f32,
    max_roam_range: i32,
    has_target: bool,
    stuck_tick: u32,
    best_dist_sq: f64,
}

impl FlatRandomRoamExecutor {
    pub fn new(speed: f32, max_roam_range: i32) -> Self {
        Self {
            speed,
            max_roam_range,
            has_target: false,
            stuck_tick: 0,
            best_dist_sq: f64::MAX,
        }
    }

    /// Choisit une nouvelle destination aléatoire et déclenche **un** calcul de
    /// route ; le mob marchera tout le chemin (pas de re-tirage par tick). Le corps
    /// suit la route (`LookController`), la tête le rattrape. Port `findNewTarget` d'Allay.
    fn find_new_target(&mut self, base: &EntityBase, memory: &mut Memory) {
        let mut rng = rand::thread_rng();
        let dx = rng.gen_range(-self.max_roam_range..=self.max_roam_range) as f64;
        let dz = rng.gen_range(-self.max_roam_range..=self.max_roam_range) as f64;
        let target = [
            base.position[0] as f64 + dx,
            base.position[1] as f64,
            base.position[2] as f64 + dz,
        ];
        memory.move_target = Some(target);
        memory.route_update_required = true;
        self.has_target = true;
        self.stuck_tick = 0;
        self.best_dist_sq = f64::MAX;
    }

    /// Cible atteinte ou abandonnée : repasse en pause (le gate d'intervalle
    /// décidera quand repartir).
    fn release_target(&mut self) {
        self.has_target = false;
        self.stuck_tick = 0;
        self.best_dist_sq = f64::MAX;
    }
}

impl Executor for FlatRandomRoamExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        // Pas de pick immédiat (Allay `calNextTargetImmediately = false`) : le
        // mob commence à l'arrêt et part en balade après le gate d'intervalle.
        self.release_target();
        memory.movement_speed = self.speed;
        memory.move_target = None;
        memory.clear_move_direction();
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        // Progression vers la cible courante : atteinte ou abandon si coincé.
        if let Some(target) = ctx.memory.move_target {
            let dx = target[0] - ctx.base.position[0] as f64;
            let dz = target[2] - ctx.base.position[2] as f64;
            let d2 = dx * dx + dz * dz;
            if d2 < TARGET_REACHED_DIST_SQ {
                self.release_target(); // arrivé → pause
            } else if d2 + 0.0625 < self.best_dist_sq {
                self.best_dist_sq = d2;
                self.stuck_tick = 0;
            } else {
                self.stuck_tick += 1;
                if self.stuck_tick >= MAX_STUCK_TICKS {
                    self.release_target(); // coincé → pause
                }
            }
        } else if self.has_target {
            self.release_target();
        }

        // Pause entre deux balades : le mob s'arrête réellement, et on n'engage
        // une nouvelle destination qu'avec une chance 1/ROAM_INTERVAL par tick
        // (≈ vanilla random_stroll). C'est ce gate qui supprime le mouvement
        // erratique : sans lui, on re-tirait une direction chaque tick.
        if !self.has_target {
            ctx.memory.move_target = None;
            ctx.memory.look_target = None;
            ctx.memory.clear_move_direction();

            let mut rng = rand::thread_rng();
            if rng.gen_range(0..ROAM_INTERVAL) == 0 {
                self.find_new_target(ctx.base, ctx.memory);
            }
        }

        true // roam tourne indéfiniment (priorité basse)
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.clear_move_direction();
        self.has_target = false;
    }
}

// ---------------------------------------------------------------------------
// Panique : fuite après un coup (mobs passifs)
// ---------------------------------------------------------------------------

/// Fuite après un coup (`minecraft:behavior.panic`), relevée sur BDS 1.26.66.1 (`panic.json` : vache,
/// cochon, poule et mouton frappés une fois au poing) : après le recul, le mob reste immobile, puis part
/// 25 ticks après le coup vers un point tiré au hasard à moins de 5 blocs, dans n'importe quelle direction,
/// à la vitesse de son `panic` (vache 0,21 bloc par tick, poule 0,30), et s'arrête en y arrivant : une seule
/// course de 2 à 5 blocs, puis l'errance reprend. Un nouveau coup relance l'attente.
pub struct PanicExecutor {
    speed: f32,
    stuck_tick: u32,
    best_dist_sq: f64,
}

/// Délai entre le coup et le départ de la fuite (BDS : 1,26 s pour les quatre espèces).
pub const PANIC_DELAY_TICKS: u32 = 25;
/// Portée horizontale du point de fuite. BDS : courses de 2,2 à 4,9 blocs sur quatre relevés.
const PANIC_RANGE: i32 = 5;

impl PanicExecutor {
    pub fn new(speed: f32) -> Self {
        Self {
            speed,
            stuck_tick: 0,
            best_dist_sq: f64::MAX,
        }
    }

    /// Vrai entre un coup et la fin de la course qu'il déclenche.
    pub fn should_panic(
        memory: &Memory,
        _base: &EntityBase,
        _players: &[super::PlayerSnapshot],
    ) -> bool {
        memory.panic.is_some()
    }

    fn pick_destination(&mut self, ctx: &mut ExecCtx) {
        let mut rng = rand::thread_rng();
        let (dx, dz) = loop {
            let d = (
                rng.gen_range(-PANIC_RANGE..=PANIC_RANGE),
                rng.gen_range(-PANIC_RANGE..=PANIC_RANGE),
            );
            if d != (0, 0) && d.0 * d.0 + d.1 * d.1 <= PANIC_RANGE * PANIC_RANGE {
                break d;
            }
        };
        ctx.memory.move_target = Some([
            ctx.base.position[0] as f64 + f64::from(dx),
            ctx.base.position[1] as f64,
            ctx.base.position[2] as f64 + f64::from(dz),
        ]);
        ctx.memory.route_update_required = true;
        self.stuck_tick = 0;
        self.best_dist_sq = f64::MAX;
    }
}

impl Executor for PanicExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        memory.move_target = None;
        memory.clear_move_direction();
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(delay) = ctx.memory.panic else {
            return false;
        };
        if delay > 0 {
            // Immobile jusqu'au départ.
            ctx.memory.panic = Some(delay - 1);
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            if delay == 1 {
                self.pick_destination(ctx);
            }
            return true;
        }
        let Some(target) = ctx.memory.move_target else {
            ctx.memory.panic = None;
            return false;
        };
        let dx = target[0] - ctx.base.position[0] as f64;
        let dz = target[2] - ctx.base.position[2] as f64;
        let d2 = dx * dx + dz * dz;
        if d2 < TARGET_REACHED_DIST_SQ {
            ctx.memory.panic = None;
            return false;
        }
        if d2 + 0.0625 < self.best_dist_sq {
            self.best_dist_sq = d2;
            self.stuck_tick = 0;
        } else {
            self.stuck_tick += 1;
            if self.stuck_tick >= MAX_STUCK_TICKS {
                ctx.memory.panic = None;
                return false;
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Tempt : suivre un joueur tenant la nourriture du mob (passifs)
// ---------------------------------------------------------------------------

/// Le mob suit le joueur le plus proche (dans `range`) tenant un item tentant
/// (network id dans `food_ids`). Comportement passif vanilla.
pub struct TemptExecutor {
    speed: f32,
    food_ids: Vec<i32>,
    range_sq: f64,
    stop_distance: f64,
}

impl TemptExecutor {
    pub fn new(speed: f32, food_ids: Vec<i32>, range: f64, stop_distance: f64) -> Self {
        Self {
            speed,
            food_ids,
            range_sq: range * range,
            stop_distance,
        }
    }

    /// Position du joueur tentant le plus proche (vivant, item tentant, en portée).
    fn tempting_player(
        food_ids: &[i32],
        range_sq: f64,
        base: &EntityBase,
        players: &[super::PlayerSnapshot],
    ) -> Option<[f32; 3]> {
        players
            .iter()
            .filter(|p| p.alive && food_ids.contains(&p.held_item))
            .map(|p| (p.position, dist_sq(base.position, p.position)))
            .filter(|(_, d)| *d <= range_sq)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(pos, _)| pos)
    }
}

impl Executor for TemptExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(tpos) =
            Self::tempting_player(&self.food_ids, self.range_sq, ctx.base, ctx.players)
        else {
            return false;
        };
        ctx.memory.tempted = true;
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);
        // BDS 1.26.66.1 (`breed.json`) : la vache cesse de marcher quand l'écart entre sa boîte et celle du
        // joueur (demi-largeurs 0,45 et 0,3) tombe sous `stop_distance` (1,5 par défaut), à 2,07 blocs de
        // centre à centre, puis glisse jusqu'à 1,82.
        let dx = f64::from(tpos[0] - ctx.base.position[0]);
        let dz = f64::from(tpos[2] - ctx.base.position[2]);
        let gap = (dx * dx + dz * dz).sqrt()
            - f64::from(ctx.kind.size().0) / 2.0
            - f64::from(PLAYER_HALF_WIDTH);
        if gap <= self.stop_distance {
            ctx.memory.move_target = None;
            ctx.memory.move_target_block = None;
            ctx.memory.clear_move_direction();
        } else {
            ctx.memory
                .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.tempted = false;
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Reproduction : rejoindre le partenaire en amour (`minecraft:behavior.breed`)
// ---------------------------------------------------------------------------

/// Le mob en amour marche vers le partenaire posé dans `Memory::mate_target` ; la
/// naissance est décidée par le manager quand les deux sont assez proches.
pub struct BreedExecutor {
    speed: f32,
}

impl BreedExecutor {
    pub fn new(speed: f32) -> Self {
        Self { speed }
    }

    pub fn has_mate(
        memory: &Memory,
        _base: &EntityBase,
        _players: &[super::PlayerSnapshot],
    ) -> bool {
        memory.mate_target.is_some()
    }
}

impl Executor for BreedExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target) = ctx.memory.mate_target else {
            return false;
        };
        ctx.memory.chase(target);
        ctx.memory.look_target = Some([target[0], target[1] + 1.0, target[2]]);
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Errance volante 3D (mobs volants : chauve-souris, perroquet, allay, abeille)
// ---------------------------------------------------------------------------

/// Erre en 3D : choisit des cibles aléatoires autour de la position courante
/// (XZ dans `range`, Y légèrement variable). Le `FlyController` y déplace le mob.
pub struct FlyRoamExecutor {
    speed: f32,
    range: i32,
}

impl FlyRoamExecutor {
    pub fn new(speed: f32, range: i32) -> Self {
        Self { speed, range }
    }

    fn pick_target(&self, base: &EntityBase, memory: &mut Memory) {
        let mut rng = rand::thread_rng();
        let dx = rng.gen_range(-self.range..=self.range) as f64;
        let dz = rng.gen_range(-self.range..=self.range) as f64;
        let dy = rng.gen_range(-2..=4) as f64; // dérive verticale douce
        memory.move_target = Some([
            base.position[0] as f64 + dx,
            base.position[1] as f64 + dy,
            base.position[2] as f64 + dz,
        ]);
    }
}

impl Executor for FlyRoamExecutor {
    fn on_start(&mut self, memory: &mut Memory, base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        self.pick_target(base, memory);
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let reached = ctx
            .memory
            .move_target
            .map(|t| {
                let dx = t[0] - ctx.base.position[0] as f64;
                let dy = t[1] - ctx.base.position[1] as f64;
                let dz = t[2] - ctx.base.position[2] as f64;
                dx * dx + dy * dy + dz * dz < 1.0
            })
            .unwrap_or(true);
        if reached {
            self.pick_target(ctx.base, ctx.memory);
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
    }
}

// ---------------------------------------------------------------------------
// Tireur volant (ghast / blaze) : plane à distance et lance des boules de feu
// ---------------------------------------------------------------------------

pub struct FlyShootExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    shoot_range_sq: f64,
    fireball_speed: f32,
    damage: f32,
    cooldown: u32,
    fireball_type: &'static str,
    tick: u32,
    /// Ticks entre la prise de cible et le premier tir (`cooldown` par défaut).
    first_shot: u32,
    /// Hauteur du départ du projectile au-dessus des pieds.
    muzzle_height: f32,
    /// Un tir sur `every` part avec un autre projectile, à une autre vitesse (crâne bleu du wither).
    alternate: Option<AlternateShot>,
    /// Tirs depuis l'apparition, pour [`AlternateShot`].
    shots: u32,
    /// Ticks à attendre avant le prochain tir, comptés par `Memory::shot_clock` quand un [`AlternateShot`] est
    /// réglé (l'attente continue sans cible), sinon par `tick` depuis la prise de cible.
    wait: u32,
    /// Cible des tirs précédents, pour reporter le tir quand elle change.
    last_target: Option<u64>,
}

/// Projectile tiré un coup sur `every`, à `speed_factor` fois la vitesse du tir normal, suivi d'une pause de
/// `pause` ticks avant le tir suivant.
#[derive(Clone, Copy, Debug)]
pub struct AlternateShot {
    pub every: u32,
    pub projectile: &'static str,
    pub speed_factor: f32,
    pub pause: u32,
}

impl FlyShootExecutor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        shoot_range: f64,
        fireball_speed: f32,
        damage: f32,
        cooldown: u32,
        fireball_type: &'static str,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            shoot_range_sq: shoot_range * shoot_range,
            fireball_speed,
            damage,
            cooldown,
            fireball_type,
            tick: 0,
            first_shot: cooldown,
            muzzle_height: 0.5,
            alternate: None,
            shots: 0,
            wait: cooldown,
            last_target: None,
        }
    }

    /// Premier tir `ticks` après la prise de cible, puis toutes les `cooldown`.
    pub fn with_first_shot(mut self, ticks: u32) -> Self {
        self.first_shot = ticks.min(self.cooldown);
        self
    }

    pub fn with_muzzle_height(mut self, height: f32) -> Self {
        self.muzzle_height = height;
        self
    }

    pub fn with_alternate(mut self, alternate: AlternateShot) -> Self {
        self.alternate = Some(alternate);
        self
    }
}

impl Executor for FlyShootExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.tick = 0;
        if self.alternate.is_none() || self.shots == 0 {
            self.wait = self.first_shot;
            memory.shot_clock = 0;
        }
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        self.tick += 1;
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        // With an alternate shot (wither), the shots follow a fixed clock, as BDS's skull timer (update 0xbbbd900)
        // restarts every `cooldown` ticks whether a skull leaves or not. A target taken on the tick of a slot misses
        // it: BDS takes its targets after the skulls (`wither/attaque`: cow killed at tick 452, the next one taken at
        // tick 459, skull at tick 479 and not 459).
        let switched =
            self.alternate.is_some() && self.last_target.replace(target_id) != Some(target_id);
        let mut elapsed = if self.alternate.is_some() {
            ctx.memory.shot_clock
        } else {
            self.tick
        };
        if self.alternate.is_some() && elapsed > self.wait {
            // Slots passed without a target: back on the clock's grid.
            let late = (elapsed - self.wait) % self.cooldown;
            ctx.memory.shot_clock = if late == 0 { self.cooldown } else { late };
            self.wait = self.cooldown;
            elapsed = ctx.memory.shot_clock;
        }
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        // Plane : approche si trop loin, sinon reste sur place (vol stationnaire).
        if d2 > self.shoot_range_sq {
            ctx.memory.move_target = Some([tpos[0] as f64, (tpos[1] + 3.0) as f64, tpos[2] as f64]);
        } else {
            // Vol stationnaire à hauteur de tir.
            ctx.memory.move_target = Some([
                ctx.base.position[0] as f64,
                ctx.base.position[1] as f64,
                ctx.base.position[2] as f64,
            ]);
            // Held shot (wither dash): the slot passes, the clock starts again for the next one, as BDS resets its
            // skull timer every 20 ticks whether a skull leaves or not.
            if elapsed >= self.wait && (ctx.memory.shots_held || (switched && self.shots > 0)) {
                ctx.memory.shot_clock = 0;
                self.wait = self.cooldown;
            } else if elapsed >= self.wait {
                self.tick = 0;
                ctx.memory.shot_clock = 0;
                self.wait = self.cooldown;
                let from = [
                    ctx.base.position[0],
                    ctx.base.position[1] + self.muzzle_height,
                    ctx.base.position[2],
                ];
                let target = [tpos[0], tpos[1] + 1.0, tpos[2]];
                let dx = target[0] - from[0];
                let dy = target[1] - from[1];
                let dz = target[2] - from[2];
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
                self.shots += 1;
                let (actor_type, factor) = match self.alternate {
                    Some(a) if self.shots.is_multiple_of(a.every) => {
                        self.wait = a.pause;
                        ctx.memory.series_done = true;
                        (a.projectile, a.speed_factor)
                    }
                    _ => (self.fireball_type, 1.0),
                };
                let f = self.fireball_speed * factor * SERVER_TICKS_PER_GAME_TICK / dist;
                ctx.effects.push(AiEffect::ShootFireball {
                    shooter_runtime_id: ctx.base.entity_runtime_id,
                    from,
                    velocity: [dx * f, dy * f, dz * f],
                    damage: self.damage,
                    actor_type,
                    homing_target: None,
                    target: ctx.memory.target(),
                });
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.tick = 0;
        memory.move_target = None;
    }
}

// ---------------------------------------------------------------------------
// Fonceur volant (phantom / vex) : vole vers le joueur et frappe au contact
// ---------------------------------------------------------------------------

pub struct FlyAttackExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    attack_range_sq: f64,
    damage: f32,
    cooldown: u32,
    attack_tick: u32,
}

impl FlyAttackExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        attack_range: f64,
        damage: f32,
        cooldown: u32,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            attack_range_sq: attack_range * attack_range,
            damage,
            cooldown,
            attack_tick: 0,
        }
    }
}

impl Executor for FlyAttackExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        self.attack_tick += 1;
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }
        // Fonce en 3D vers le centre de masse du joueur (le FlyController y va).
        ctx.memory.move_target = Some([tpos[0] as f64, (tpos[1] + 1.0) as f64, tpos[2] as f64]);
        // Frappe au contact.
        if d2 <= self.attack_range_sq && self.attack_tick > self.cooldown {
            self.attack_tick = 0;
            ctx.effects.push(AiEffect::Attack {
                attacker_runtime_id: ctx.base.entity_runtime_id,
                attacker_position: ctx.base.position,
                target_runtime_id: target_id,
                damage: self.damage,
                kinetic: None,
            });
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
        memory.move_target = None;
    }
}

// ---------------------------------------------------------------------------
// Creaking : immobile tant qu'un joueur le regarde, sinon fonce et frappe
// ---------------------------------------------------------------------------

/// Seuil de produit scalaire pour « le joueur me regarde » (~30° de demi-angle).
const CREAKING_LOOK_DOT: f32 = 0.86;

pub struct CreakingExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    attack_range_sq: f64,
    damage: f32,
    cooldown: u32,
    attack_tick: u32,
}

impl CreakingExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        attack_range: f64,
        damage: f32,
        cooldown: u32,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            attack_range_sq: attack_range * attack_range,
            damage,
            cooldown,
            attack_tick: 0,
        }
    }

    /// Un joueur (en portée) regarde-t-il le creaking ?
    fn is_watched(base: &EntityBase, players: &[super::PlayerSnapshot], range_sq: f64) -> bool {
        let center = [base.position[0], base.position[1] + 1.3, base.position[2]];
        for p in players {
            if !p.alive {
                continue;
            }
            let to = [
                center[0] - p.position[0],
                center[1] - (p.position[1] + 1.62),
                center[2] - p.position[2],
            ];
            let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
            if (len * len) as f64 > range_sq || len < 0.001 {
                continue;
            }
            let dot = (to[0] * p.look_dir[0] + to[1] * p.look_dir[1] + to[2] * p.look_dir[2]) / len;
            if dot > CREAKING_LOOK_DOT {
                return true;
            }
        }
        false
    }
}

impl Executor for CreakingExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.attack_tick = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        self.attack_tick += 1;
        let Some(target_id) = ctx.memory.target() else {
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }

        // Figé tant qu'un joueur le regarde (mécanique signature du creaking).
        if Self::is_watched(ctx.base, ctx.players, self.max_sense_range_sq) {
            ctx.memory.move_target = None;
            ctx.memory.clear_move_direction();
            return true;
        }

        // Sinon : fonce et frappe au contact.
        ctx.memory
            .chase([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.62) as f64, tpos[2] as f64]);
        if d2 <= self.attack_range_sq && self.attack_tick > self.cooldown {
            self.attack_tick = 0;
            ctx.effects.push(AiEffect::Attack {
                attacker_runtime_id: ctx.base.entity_runtime_id,
                attacker_position: ctx.base.position,
                target_runtime_id: target_id,
                damage: self.damage,
                kinetic: None,
            });
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.look_target = None;
        memory.clear_move_direction();
    }
}

// ---------------------------------------------------------------------------
// Guardian : se tient à distance, charge un rayon, puis frappe à distance
// ---------------------------------------------------------------------------

pub struct GuardianLaserExecutor {
    speed: f32,
    max_sense_range_sq: f64,
    hold_range_sq: f64,
    damage: f32,
    charge_ticks: u32,
    charge: u32,
}

impl GuardianLaserExecutor {
    pub fn new(
        speed: f32,
        max_sense_range: f64,
        hold_range: f64,
        damage: f32,
        charge_ticks: u32,
    ) -> Self {
        Self {
            speed,
            max_sense_range_sq: max_sense_range * max_sense_range,
            hold_range_sq: hold_range * hold_range,
            damage,
            charge_ticks,
            charge: 0,
        }
    }
}

impl Executor for GuardianLaserExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.charge = 0;
        memory.movement_speed = self.speed;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target_id) = ctx.memory.nearest_player else {
            self.charge = 0;
            return false;
        };
        let Some(tpos) = player_pos(ctx.players, target_id) else {
            return false;
        };
        let d2 = dist_sq(ctx.base.position, tpos);
        if d2 > self.max_sense_range_sq {
            return false;
        }
        ctx.memory.look_target = Some([tpos[0] as f64, (tpos[1] + 1.0) as f64, tpos[2] as f64]);

        if d2 > self.hold_range_sq {
            // Trop loin : s'approche à portée de tir (la ligne de vue est déjà
            // garantie par le sensor, qui n'a posé nearest_player que si LOS OK).
            ctx.memory.move_target = Some([tpos[0] as f64, tpos[1] as f64, tpos[2] as f64]);
            self.charge = 0;
        } else {
            // À portée : reste en place et charge le rayon, puis frappe.
            ctx.memory.move_target = Some([
                ctx.base.position[0] as f64,
                ctx.base.position[1] as f64,
                ctx.base.position[2] as f64,
            ]);
            self.charge += 1;
            if self.charge >= self.charge_ticks {
                self.charge = 0;
                ctx.effects.push(AiEffect::Attack {
                    attacker_runtime_id: ctx.base.entity_runtime_id,
                    attacker_position: ctx.base.position,
                    target_runtime_id: target_id,
                    damage: self.damage,
                    kinetic: None,
                });
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.charge = 0;
        memory.move_target = None;
        memory.look_target = None;
    }
}

// ---------------------------------------------------------------------------
// Fuite devant le joueur (`minecraft:behavior.avoid_mob_type`)
// ---------------------------------------------------------------------------

/// Emploi du temps du villageois : marche vers la case posée dans `memory.routine`, puis reste sur
/// place tant qu'elle est atteinte (`minecraft:behavior.work`, `mingle`, `sleep`).
#[derive(Default)]
pub struct RoutineExecutor {
    target: Option<[f64; 3]>,
    looking: bool,
}

impl RoutineExecutor {
    pub fn active(memory: &Memory, _base: &EntityBase, _players: &[super::PlayerSnapshot]) -> bool {
        memory.routine.is_some()
    }
}

impl Executor for RoutineExecutor {
    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(routine) = ctx.memory.routine else {
            return false;
        };
        ctx.memory.movement_speed = routine.speed;
        let mut target = routine.target;
        let mut look = routine.look;
        if let (Some(t), Some(stop_sq)) = (target, routine.stop_sq) {
            let p = ctx.base.position;
            let d2 = (f64::from(p[0]) - t[0]).powi(2) + (f64::from(p[2]) - t[2]).powi(2);
            if d2 <= stop_sq {
                target = None;
            } else {
                look = None;
            }
        }
        if let Some(look) = look {
            ctx.memory.look_target = Some(look);
            self.looking = true;
        } else if std::mem::take(&mut self.looking) {
            ctx.memory.look_target = None;
        }
        match target {
            None => {
                if self.target.take().is_some() {
                    ctx.memory.move_target = None;
                    ctx.memory.clear_move_direction();
                }
            }
            Some(target) => {
                // Une cible mobile ne relance la route que lorsqu'elle change de bloc.
                let block = |t: [f64; 3]| t.map(|v| v.floor() as i64);
                if self.target.map(block) != Some(block(target)) || ctx.memory.move_target.is_none()
                {
                    ctx.memory.route_update_required = true;
                }
                ctx.memory.move_target = Some(target);
                self.target = Some(target);
            }
        }
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        self.target = None;
        memory.move_target = None;
        memory.clear_move_direction();
        if std::mem::take(&mut self.looking) {
            memory.look_target = None;
        }
    }
}

/// Le mob s'éloigne du joueur le plus proche tant qu'il est à moins de `max_dist` blocs (évocateur :
/// 8 blocs, `walk_speed_multiplier` 0,6). Il vise un point à `FLEE_STEP` blocs à l'opposé du joueur,
/// recalculé quand il l'atteint ou toutes les secondes.
pub struct AvoidPlayerExecutor {
    speed: f32,
    max_dist_sq: f64,
    repick: u32,
}

/// Distance du point de fuite (blocs).
const FLEE_STEP: f32 = 7.0;
/// Ticks entre deux choix du point de fuite.
const FLEE_REPICK_TICKS: u32 = 20;

impl AvoidPlayerExecutor {
    pub fn new(speed: f32, max_dist: f64) -> Self {
        Self {
            speed,
            max_dist_sq: max_dist * max_dist,
            repick: 0,
        }
    }

    fn nearest(&self, base: &EntityBase, players: &[super::PlayerSnapshot]) -> Option<[f32; 3]> {
        players
            .iter()
            .filter(|p| p.is_attackable())
            .map(|p| (dist_sq(base.position, p.position), p.position))
            .filter(|(d, _)| *d <= self.max_dist_sq)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, p)| p)
    }

    /// Lançable si un joueur attaquable est à portée.
    pub fn should_flee(
        max_dist: f64,
    ) -> impl Fn(&Memory, &EntityBase, &[super::PlayerSnapshot]) -> bool {
        let probe = Self::new(0.0, max_dist);
        move |_m, base, players| probe.nearest(base, players).is_some()
    }
}

impl Executor for AvoidPlayerExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        self.repick = 0;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(player) = self.nearest(ctx.base, ctx.players) else {
            return false;
        };
        steer_away(ctx, player, &mut self.repick);
        true
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.clear_move_direction();
    }
}

/// Aims the mob at a point `FLEE_STEP` blocks away from `threat`, on the opposite side, picked again when the mob
/// reaches it or every second (`repick` counts the ticks down).
fn steer_away(ctx: &mut ExecCtx, threat: [f32; 3], repick: &mut u32) {
    let reached = ctx.memory.move_target.is_none_or(|t| {
        let dx = t[0] - ctx.base.position[0] as f64;
        let dz = t[2] - ctx.base.position[2] as f64;
        dx * dx + dz * dz < TARGET_REACHED_DIST_SQ
    });
    if *repick == 0 || reached {
        let (dx, dz) = (
            ctx.base.position[0] - threat[0],
            ctx.base.position[2] - threat[2],
        );
        let len = (dx * dx + dz * dz).sqrt().max(1e-3);
        ctx.memory.move_target = Some([
            (ctx.base.position[0] + dx / len * FLEE_STEP) as f64,
            ctx.base.position[1] as f64,
            (ctx.base.position[2] + dz / len * FLEE_STEP) as f64,
        ]);
        ctx.memory.route_update_required = true;
        *repick = FLEE_REPICK_TICKS;
    }
    *repick -= 1;
}

/// The villager walks away from the nearest mob of `memory.threats` closer than `max_dist`
/// (`minecraft:behavior.avoid_mob_type` of `villager_v2.json`: zombie, zombie_villager, illager, vex and zoglin
/// families, 8 blocks, walk and sprint speed × 0.6). Each flight aims at one point drawn as Java's
/// `DefaultRandomPos.getPosAway` with the defaults of `avoid_target_xz` (16) and `avoid_target_y` (7): within 90° of
/// the direction away from the threat, up to 16 blocks on each axis, and farther from the threat than the mob. The
/// flight ends at that point or when its route fails; the behavior then starts again with a new draw while the
/// threat is in range, as `AvoidMobTypeGoal::canContinueToUse` of BDS 1.26.52.3 chains them. Measured on BDS
/// 1.26.70.3 by `villages-restes/poursuite-noye` and `poursuite-zombie`: villager at 3.1 blocks/s, undead at 2.2.
// shortcut: no line of sight required and no vertical draw (the point stays at the mob's height), where BDS needs
// to see the threat and falls back on a point twice as far from it when no draw fits; to revisit with a chase
// behind a wall or on uneven ground.
// shortcut: the BDS villager stops now and then between two flights with the undead within 5 blocks and takes its
// first hit after 7 s on average, while this one is not hit in 12 s; the goal itself has no delay, the pause comes
// from another villager behavior. To find with the night behaviors of `villager_v2.json` (sleep, indoors).
pub struct AvoidMobExecutor {
    speed: f32,
    max_dist_sq: f32,
}

/// Horizontal reach of the flee point (`avoid_target_xz`).
const AVOID_TARGET_XZ: f64 = 16.0;
/// Draws of the flee point before the flight is given up (`RandomPos` tries ten times).
const AVOID_TRIES: u32 = 10;

impl AvoidMobExecutor {
    pub fn new(speed: f32, max_dist: f32) -> Self {
        Self {
            speed,
            max_dist_sq: max_dist * max_dist,
        }
    }

    fn nearest(max_dist_sq: f32, memory: &Memory, base: &EntityBase) -> Option<[f32; 3]> {
        memory
            .threats
            .iter()
            .map(|t| (dist_sq(base.position, *t), *t))
            .filter(|(d, _)| *d <= f64::from(max_dist_sq))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, t)| t)
    }

    /// Lançable si une menace est à portée.
    pub fn should_flee(
        max_dist: f32,
    ) -> impl Fn(&Memory, &EntityBase, &[super::PlayerSnapshot]) -> bool {
        let max_dist_sq = max_dist * max_dist;
        move |memory, base, _players| Self::nearest(max_dist_sq, memory, base).is_some()
    }

    /// Flee point away from `threat` (`getPosAway`), `None` if no draw fits.
    fn flee_point(position: [f32; 3], threat: [f32; 3], rng: &mut impl Rng) -> Option<[f64; 3]> {
        let (px, pz) = (f64::from(position[0]), f64::from(position[2]));
        let (away_x, away_z) = (px - f64::from(threat[0]), pz - f64::from(threat[2]));
        let threat_sq = |x: f64, z: f64| {
            (x - f64::from(threat[0])).powi(2) + (z - f64::from(threat[2])).powi(2)
        };
        let current = threat_sq(px, pz);
        for _ in 0..AVOID_TRIES {
            let angle = away_z.atan2(away_x)
                + f64::from(2.0 * rng.gen::<f32>() - 1.0) * std::f64::consts::FRAC_PI_2;
            let reach = rng.gen::<f64>().sqrt() * std::f64::consts::SQRT_2 * AVOID_TARGET_XZ;
            let (dx, dz) = (reach * angle.cos(), reach * angle.sin());
            if dx.abs() > AVOID_TARGET_XZ || dz.abs() > AVOID_TARGET_XZ {
                continue;
            }
            let (x, z) = ((px + dx).floor() + 0.5, (pz + dz).floor() + 0.5);
            if threat_sq(x, z) > current {
                return Some([x, f64::from(position[1]), z]);
            }
        }
        None
    }
}

impl Executor for AvoidMobExecutor {
    fn on_start(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.movement_speed = self.speed;
        memory.move_target = None;
    }

    fn execute(&mut self, ctx: &mut ExecCtx) -> bool {
        let Some(target) = ctx.memory.move_target else {
            let Some(threat) = Self::nearest(self.max_dist_sq, ctx.memory, ctx.base) else {
                return false;
            };
            let Some(point) = Self::flee_point(ctx.base.position, threat, &mut rand::thread_rng())
            else {
                return false;
            };
            ctx.memory.move_target = Some(point);
            ctx.memory.route_update_required = true;
            return true;
        };
        let dx = target[0] - ctx.base.position[0] as f64;
        let dz = target[2] - ctx.base.position[2] as f64;
        let failed = ctx
            .memory
            .failed_route
            .is_some_and(|(_, goal)| goal == target.map(|v| v.floor() as i32));
        !failed && dx * dx + dz * dz >= TARGET_REACHED_DIST_SQ
    }

    fn on_stop(&mut self, memory: &mut Memory, _base: &mut EntityBase) {
        memory.move_target = None;
        memory.clear_move_direction();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn villager_flee_point_is_away_from_the_threat() {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let (mob, threat) = ([0.5_f32, 64.0, 0.5], [5.5_f32, 64.0, 0.5]);
        for _ in 0..200 {
            let p = AvoidMobExecutor::flee_point(mob, threat, &mut rng).expect("a draw fits");
            let d = |x: f64, z: f64| (x - 5.5).powi(2) + (z - 0.5).powi(2);
            assert!(d(p[0], p[2]) > d(0.5, 0.5));
            assert!((p[0] - 0.5).abs() <= 16.5 && (p[2] - 0.5).abs() <= 16.5);
            assert_eq!(p[1], 64.0);
        }
    }

    #[test]
    fn zombie_box_reaches_like_bds() {
        // Zombie : demi-largeur 0,3 + portée 0,8, hauteur 1,9 ; BDS frappe à 1,44 bloc.
        let feet = [0.5, 200.0, 0.5];
        assert!(box_touches([1.9, 200.0, 0.5], 1.1, 1.9, feet));
        assert!(!box_touches([2.0, 200.0, 0.5], 1.1, 1.9, feet));
        assert!(!box_touches([1.0, 202.5, 0.5], 1.1, 1.9, feet));
    }
    use crate::ai::{ExecCtx, PlayerSnapshot};
    use crate::mob_entities::MobKind;

    fn zombie_base(pos: [f32; 3]) -> EntityBase {
        use crate::entity::{health_attributes, living_metadata};
        EntityBase::new(
            "minecraft:zombie",
            "zombie",
            "Zombie",
            pos,
            health_attributes(20.0),
            living_metadata(0.6, 1.9, None),
        )
    }

    #[test]
    fn skeleton_walks_in_then_shoots_every_three_seconds() {
        let spec = RangedSpec {
            min_ticks: 60.0,
            max_ticks: 60.0,
            radius: 15.0,
            sight_ticks: 20,
        };
        let mut exec =
            BowAttackExecutor::new(0.25, 16.0, 4.0, 12.0, 0.28, 3.0, 30).with_ranged(spec);
        let mut base = zombie_base([2.5, 64.0, 0.5]);
        let mut memory = Memory::new(0.25);
        memory.nearest_player = Some(7);
        let players = vec![PlayerSnapshot {
            runtime_id: 7,
            position: [0.5, 64.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();
        exec.on_start(&mut memory, &mut base);
        let mut shots = Vec::new();
        for tick in 1..=130 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Skeleton,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
            // À 2 blocs, il marche vers le joueur au lieu de reculer, puis s'arrête.
            if tick == 10 {
                assert!(memory.move_target.is_some(), "marche vers la cible");
            }
            if tick == 25 {
                assert!(memory.move_target.is_none(), "arrêté après 20 ticks de vue");
            }
            if !effects.is_empty() {
                shots.push(tick);
                effects.clear();
            }
        }
        assert_eq!(shots, vec![61, 121]);
    }

    #[test]
    fn melee_emits_attack_when_in_range_after_cooldown() {
        let mut exec = MeleeAttackExecutor::new(0.23, 16.0, 2.0, 5);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.23);
        memory.nearest_player = Some(7);
        let players = vec![PlayerSnapshot {
            runtime_id: 7,
            position: [1.0, 64.0, 0.0], // distance 1 < portée 2
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();

        // Avant la fin du cooldown : pas d'attaque.
        for _ in 0..4 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Zombie,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
        }
        assert!(effects.is_empty(), "pas d'attaque avant la fin du cooldown");

        // Cinquième tick : le cooldown de 5 ticks est écoulé, le mob frappe.
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Zombie,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
        assert_eq!(effects.len(), 1, "une attaque émise");
        match effects[0] {
            AiEffect::Attack {
                damage,
                target_runtime_id,
                ..
            } => {
                assert_eq!(target_runtime_id, 7);
                assert_eq!(damage, 3.0);
            }
            _ => panic!("attendu une attaque mêlée"),
        }
    }

    /// Fuite après un coup : immobile 25 ticks, puis une course vers un point à moins de 5 blocs, finie à
    /// l'arrivée.
    #[test]
    fn panic_waits_then_runs_once_within_five_blocks() {
        let mut exec = PanicExecutor::new(0.3);
        let mut base = zombie_base([0.5, 64.0, 0.5]);
        let mut memory = Memory::new(0.25);
        memory.panic = Some(PANIC_DELAY_TICKS);
        let mut effects = Vec::new();
        exec.on_start(&mut memory, &mut base);
        for tick in 1..=PANIC_DELAY_TICKS {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &[],
                effects: &mut effects,
            };
            assert!(exec.execute(&mut ctx));
            assert_eq!(memory.move_target.is_some(), tick == PANIC_DELAY_TICKS);
        }
        let target = memory.move_target.unwrap();
        let (dx, dz) = (target[0] - 0.5, target[2] - 0.5);
        assert!(dx * dx + dz * dz <= 25.0 && (dx, dz) != (0.0, 0.0));
        // Arrivée : la panique s'arrête.
        base.position = [target[0] as f32, 64.0, target[2] as f32];
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &[],
            effects: &mut effects,
        };
        assert!(!exec.execute(&mut ctx));
        assert_eq!(memory.panic, None);
    }

    /// `look_at_player` : un joueur à portée est regardé pendant `look_time`, puis le regard se libère ;
    /// hors de portée, rien.
    #[test]
    fn idle_look_follows_a_near_player_for_its_look_time() {
        let params = LookParams {
            probability: 1.0,
            distance: 6.0,
            ticks: (3, 3),
        };
        let mut exec = IdleLookExecutor::new(Some(params), None);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.25);
        let mut effects = Vec::new();
        let mut players = vec![PlayerSnapshot {
            runtime_id: 4,
            position: [3.0, 64.0, 0.0],
            gamemode: 1,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut looks = Vec::new();
        for _ in 0..6 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            assert!(exec.execute(&mut ctx));
            looks.push(memory.idle_look);
        }
        // Tick 1 : choix du joueur ; ticks 2 à 4 : regard (à hauteur des yeux) ; tick 5 : fin, nouveau
        // choix ; tick 6 : regard.
        assert_eq!(looks[0], None);
        assert_eq!(looks[1], Some([3.0, 64.0 + 1.62, 0.0]));
        assert!(looks[1..4].iter().all(|l| l.is_some()));
        assert_eq!(looks[4], None);
        assert!(looks[5].is_some());

        players[0].position = [10.0, 64.0, 0.0];
        let mut exec = IdleLookExecutor::new(Some(params), None);
        for _ in 0..3 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
            assert_eq!(memory.idle_look, None, "joueur à 10 blocs, portée 6");
        }
    }

    #[test]
    fn melee_stops_without_target() {
        let mut exec = MeleeAttackExecutor::new(0.23, 16.0, 2.0, 5);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.23); // nearest_player = None
        let mut effects = Vec::new();
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Zombie,
            memory: &mut memory,
            players: &[],
            effects: &mut effects,
        };
        assert!(!exec.execute(&mut ctx), "sans cible → behavior terminé");
    }

    #[test]
    fn creeper_explodes_after_fuse_in_range() {
        let mut exec = CreeperSwellExecutor::new(0.25, 16.0, 3.0, 3); // fuse 3 ticks
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.25);
        memory.nearest_player = Some(9);
        let players = vec![PlayerSnapshot {
            runtime_id: 9,
            position: [1.0, 64.0, 0.0], // distance 1 < portée d'amorçage 3
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();
        let mut alive = true;
        let mut fuses = Vec::new();
        for _ in 0..4 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Creeper,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            alive = exec.execute(&mut ctx);
            fuses.push(memory.fuse);
        }
        // Comme BDS : mèche de 2 à 0, explosion au tick suivant.
        assert_eq!(fuses, vec![Some(2), Some(1), Some(0), None]);
        assert!(!alive, "explose à la fin du fuse → behavior terminé");
        assert_eq!(effects.len(), 1, "un effet Explode émis");
        assert!(matches!(effects[0], AiEffect::Explode { .. }));
    }

    #[test]
    fn creeper_does_not_explode_out_of_range() {
        let mut exec = CreeperSwellExecutor::new(0.25, 16.0, 3.0, 3);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.25);
        memory.nearest_player = Some(9);
        let players = vec![PlayerSnapshot {
            runtime_id: 9,
            position: [8.0, 64.0, 0.0], // hors portée d'amorçage → traque, pas de fuse
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();
        for _ in 0..10 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Creeper,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            assert!(exec.execute(&mut ctx), "continue de traquer hors de portée");
        }
        assert!(
            effects.is_empty(),
            "pas d'explosion hors de portée d'amorçage"
        );
    }

    #[test]
    fn roam_waits_then_eventually_picks_a_target() {
        let mut exec = FlatRandomRoamExecutor::new(0.2, 8);
        let mut base = zombie_base([100.0, 64.0, 100.0]);
        let mut memory = Memory::new(0.2);
        exec.on_start(&mut memory, &mut base);
        // Pas de pick immédiat (fidèle à Allay `calNextTargetImmediately=false`) :
        // le mob démarre à l'arrêt.
        assert!(
            memory.move_target.is_none(),
            "le roam démarre à l'arrêt, sans cible immédiate"
        );

        // Le gate 1/ROAM_INTERVAL finit par engager une balade (P(jamais sur
        // 20000 ticks) ≈ (1-1/120)^20000, négligeable).
        let players: Vec<PlayerSnapshot> = Vec::new();
        let mut effects = Vec::new();
        let mut picked = false;
        for _ in 0..20000 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
            if memory.move_target.is_some() {
                picked = true;
                break;
            }
        }
        assert!(
            picked,
            "le roam finit par choisir une destination après le gate d'intervalle"
        );
        // Le regard reste libre : le corps suit la route, la tête le rattrape (LookController).
        assert_eq!(memory.look_target, None);
    }

    #[test]
    fn creaking_freezes_when_watched_else_chases() {
        let mut exec = CreakingExecutor::new(0.4, 16.0, 2.0, 4.0, 20);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.4);
        memory.nearest_player = Some(1);

        // Joueur en x=5 regardant vers -X (donc vers le creaking) → figé.
        let watching = vec![PlayerSnapshot {
            runtime_id: 1,
            position: [5.0, 64.0, 0.0],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [-1.0, 0.0, 0.0],
            mob: false,
        }];
        {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Creaking,
                memory: &mut memory,
                players: &watching,
                effects: &mut Vec::new(),
            };
            exec.execute(&mut ctx);
        }
        assert!(
            memory.move_target.is_none(),
            "figé quand un joueur le regarde"
        );

        // Même joueur mais regardant ailleurs (+X) → le creaking fonce.
        let away = vec![PlayerSnapshot {
            look_dir: [1.0, 0.0, 0.0],
            mob: false,
            ..watching[0]
        }];
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Creaking,
            memory: &mut memory,
            players: &away,
            effects: &mut Vec::new(),
        };
        exec.execute(&mut ctx);
        assert!(
            memory.move_target.is_some(),
            "fonce quand on ne le regarde pas"
        );
    }

    #[test]
    fn guardian_fires_laser_after_charge() {
        let mut exec = GuardianLaserExecutor::new(0.3, 16.0, 10.0, 6.0, 3); // charge 3 ticks
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.3);
        memory.nearest_player = Some(5);
        let players = vec![PlayerSnapshot {
            runtime_id: 5,
            position: [3.0, 64.0, 0.0], // distance 3 < portée de tir 10 → charge
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();
        for _ in 0..4 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Guardian,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
        }
        assert!(
            effects.iter().any(|e| matches!(e, AiEffect::Attack { .. })),
            "le rayon frappe une fois la charge écoulée"
        );
    }

    #[test]
    fn fly_shooter_emits_fireball_in_range() {
        let mut exec =
            FlyShootExecutor::new(0.25, 20.0, 14.0, 0.8, 5.0, 3, "minecraft:small_fireball");
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.25);
        memory.nearest_player = Some(2);
        let players = vec![PlayerSnapshot {
            runtime_id: 2,
            position: [5.0, 64.0, 0.0], // distance 5 < portée 14
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let mut effects = Vec::new();
        for _ in 0..4 {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Blaze,
                memory: &mut memory,
                players: &players,
                effects: &mut effects,
            };
            exec.execute(&mut ctx);
        }
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, AiEffect::ShootFireball { .. })),
            "tire une boule de feu une fois en portée + cooldown écoulé"
        );
    }

    #[test]
    fn tempt_follows_player_holding_food() {
        let wheat = crate::item_registry::network_id("minecraft:wheat").expect("wheat existe");
        let mut exec = TemptExecutor::new(0.2, vec![wheat], 10.0, 1.5);
        let mut base = zombie_base([0.0, 64.0, 0.0]);
        let mut memory = Memory::new(0.2);
        let mut effects = Vec::new();

        // Joueur tenant du blé à 4 blocs → le mob le suit.
        let holding = vec![PlayerSnapshot {
            runtime_id: 3,
            position: [4.0, 64.0, 0.0],
            gamemode: 0,
            alive: true,
            held_item: wheat,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &holding,
                effects: &mut effects,
            };
            assert!(
                exec.execute(&mut ctx),
                "suit le joueur tenant la nourriture"
            );
        }
        assert!(
            memory.move_target.is_some(),
            "cible de déplacement posée vers le joueur"
        );
        assert!(memory.tempted);

        // À 2 blocs de centre à centre (écart de boîtes 1,25 sous 1,5), la vache s'arrête.
        base.position = [2.0, 64.0, 0.0];
        {
            let mut ctx = ExecCtx {
                base: &mut base,
                kind: MobKind::Cow,
                memory: &mut memory,
                players: &holding,
                effects: &mut effects,
            };
            assert!(exec.execute(&mut ctx));
        }
        assert!(memory.move_target.is_none());

        // Joueur sans nourriture → le tempt s'arrête.
        let empty = vec![PlayerSnapshot {
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
            ..holding[0]
        }];
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &empty,
            effects: &mut effects,
        };
        assert!(
            !exec.execute(&mut ctx),
            "sans nourriture tenue → pas de tempt"
        );
    }
}
