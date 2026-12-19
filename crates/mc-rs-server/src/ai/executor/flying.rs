//! Flying mobs: roaming, shooting and charging.

use super::*;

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
