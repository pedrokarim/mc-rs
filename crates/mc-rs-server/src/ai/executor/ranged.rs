//! Bow attack of the skeletons.

use super::*;

// ---------------------------------------------------------------------------
// Skeleton : tir à l'arc (kite + visée balistique)
// ---------------------------------------------------------------------------

/// Départ d'une flèche de mob : `eye_height` (0,9 × 1,9 pour le squelette et le pillard) moins 0,1
/// (`offset` de `arrow.json`), et un bloc devant le tireur. BDS 1.26.66.1 (`ranged.json`) : flèche du
/// squelette 1,03 bloc devant lui, du pillard 1,0, toutes deux à 1,61 au-dessus des pieds.
pub(super) const SHOOTER_EYE: f32 = 1.61;
pub(super) const SHOOTER_FORWARD: f32 = 1.0;
/// Gravité d'une flèche par tick de jeu (`projectile::ProjectileKind::gravity`), pour compenser la chute
/// lors de la visée balistique.
pub(super) const ARROW_GRAVITY_COMP: f32 = 0.05;
/// Les vitesses des boules de feu sont réglées en blocs par tick serveur (100 par seconde) ; les
/// projectiles avancent par tick de jeu.
pub(super) const SERVER_TICKS_PER_GAME_TICK: f32 = 5.0;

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
            super::super::witch::potion_velocity(feet, tpos, self.arrow_speed)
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
