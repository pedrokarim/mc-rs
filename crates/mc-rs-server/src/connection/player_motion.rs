//! The player moved by the server from its inputs, as BDS 1.26.70.3 does (`[movement] simulate_players`, survey in
//! dev-docs/44-MOUVEMENT-ET-SOUS-CHUNKS.md, « Joueur à pied »).
//!
//! BDS keeps its own copy of the player's body and moves it one step per `PlayerAuthInput` with the vanilla physics:
//! the move vector (at most 1 long) × 0.98 × the movement speed (0.1, × 1.3 sprinting) on the ground, × 0.02 in the
//! air, a jump of 0.42 when the jump key is held on the ground, collisions, gravity and friction (0.546 on stone,
//! 0.91 in the air, both from the ground state at the start of the step). Then it compares the body with the
//! position the client reports:
//!
//! - a horizontal axis closer to the client than [`TAKE_CLIENT_AXIS`] takes the client's coordinate, and the height
//!   does when the whole body is that close, unless a wall stopped the body on that axis in this input, or, for the
//!   height, the body is over the top of scaffolding that the client is under;
//! - farther than the acceptance threshold (compared with the squared distance), the client is corrected to the body
//!   at once, at most once every 6 inputs;
//! - an offset that lasts 10 inputs is corrected; an offset only counts from 6 inputs after a correction, so that a
//!   lasting one is corrected every 16 inputs;
//! - outside the 6 inputs after a correction, the body is drawn toward the client's position at the previous input
//!   by 0.005 block of velocity at most per input.
//!
//! The model gives every correction of the survey (walking, sprinting, sideways, diagonally, jump held) to the
//! ten-thousandth. In water the body follows the vanilla water physics (`LivingEntity.travel`): acceleration of 0.02,
//! friction of 0.8 on every axis, 0.04 up per input with the jump key held, 0.005 down; in lava the same with a
//! friction of 0.5 and 0.02 down. A player sprinting forward in water swims (`Player.travel`): its vertical velocity
//! goes toward the vertical of its look, with a horizontal friction of 0.9 and no sink. In scaffolding the body goes up
//! 0.15 per input with the jump key and down 0.15 with the sneak key; it stands on the top of a scaffolding block it is
//! above unless it sneaks, and passes through its sides. Where it is not measured, the body follows the client
//! (`trusts_client`).

use mc_rs_proto::packets::packet_id;

use super::Connection;
use crate::attribute::ids;
use crate::block::families::scaffolding;
use crate::block::state;
use crate::effects::EffectKind;
use crate::liquids;
use crate::mob_physics;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

use super::spawn::PLAYER_EYE_HEIGHT;

const PLAYER_WIDTH: f32 = 0.6;
const PLAYER_HEIGHT: f32 = 1.8;
/// Factor of the move vector (`xxa`, `zza` × 0.98 in vanilla).
const INPUT_DAMPING: f32 = 0.98;
/// Acceleration in the air, per unit of move vector.
const AIR_SPEED: f32 = 0.02;
/// Acceleration in water, per unit of move vector (vanilla `LivingEntity.travel`).
const WATER_SPEED: f32 = 0.02;
/// Friction in water on every axis, horizontal friction when sprinting.
const WATER_FRICTION: f32 = 0.8;
const WATER_SPRINT_FRICTION: f32 = 0.9;
/// Velocity a held jump key adds in water (`jumpInLiquid`), and the sink of each input (gravity / 16).
const WATER_JUMP: f32 = 0.04;
const WATER_SINK: f32 = 0.005;
/// Water above the feet beyond which the jump key swims up even on the ground (`getFluidJumpThreshold`).
const WATER_JUMP_THRESHOLD: f32 = 0.4;
/// Vertical velocity of a swimmer pushing against a wall with free room 0.6 above (`travel`, `isFree`).
const WATER_WALL_CLIMB: f32 = 0.3;
/// Friction in lava on every axis (deeper than [`WATER_JUMP_THRESHOLD`]), and the sink of each input (gravity / 4).
const LAVA_FRICTION: f32 = 0.5;
const LAVA_SINK: f32 = 0.02;
/// On a ladder or a vine: largest horizontal speed and fall per input (BDS 1.26.70.3: a body that slides down is
/// corrected with a velocity of (−0.2 − 0.08) × 0.98).
const CLIMB_MAX_SPEED: f32 = 0.15;
const CLIMB_MAX_FALL: f32 = 0.2;
/// Vertical velocity of a player who pushes against a wall while on a ladder or a vine, after gravity: BDS moves it up
/// 0.2 per input and corrects it with that velocity.
const CLIMB_SPEED: f32 = 0.2;
/// In scaffolding: vertical velocity of a player holding the jump or the sneak key, and largest fall of the others.
const SCAFFOLDING_CLIMB_SPEED: f32 = 0.15;
/// Jump boost: 0.1 more jump velocity per level (vanilla `getJumpBoostPower`).
// shortcut: au saut II tenu par un client immobile, la troisième correction de BDS place le corps 0,35 plus haut que
// celle de mc-rs, à la même vitesse (suite `effets-mouvement`, `saut-2`) ; à reprendre avec la règle de reprise de la
// marche lente, qui décide aussi de la chute après une correction en l'air.
const JUMP_BOOST_PER_LEVEL: f32 = 0.1;
/// Levitation: the vertical velocity moves a fifth of the way to 0.05 per level instead of falling (vanilla
/// `travelInAir`).
const LEVITATION_PER_LEVEL: f32 = 0.05;
const LEVITATION_APPROACH: f32 = 0.2;
/// Slow falling: gravity while not rising (vanilla `getEffectiveGravity`).
const SLOW_FALL_GRAVITY: f32 = 0.01;
/// Inputs between two corrections, and after a correction before the body is drawn toward the client again.
const CORRECTION_INTERVAL: u64 = 6;
/// Block frictions the model covers, measured on BDS 1.26.70.3: most blocks (0.6), ice, packed and frosted ice (0.98),
/// blue ice (0.989). The acceleration on the ground is × 0.216 / friction³ and the ground friction friction × 0.91.
const SIMULATED_FRICTIONS: [f32; 4] = [0.6, 0.8, 0.98, 0.989];
/// Friction of the slime and honey blocks on BDS: a player walks on honey as on slime.
const STICKY_FRICTION: f32 = 0.8;
/// Slime and honey (`stepOn`, vtable slot 117 of BDS 1.26.52.3 for Linux): a player who is not sneaking and whose
/// vertical velocity is under 0.1 has its horizontal velocity × (0.4 + 0.2 |vy|).
const STEP_ON_SLOW: f32 = 0.4;
const STEP_ON_SLOW_PER_VY: f32 = 0.2;
const STEP_ON_MAX_VY: f32 = 0.1;
/// Jump from a honey block: × 0.6 of the jump (0.252, measured on BDS 1.26.70.3).
const HONEY_JUMP_FACTOR: f32 = 0.6;
/// Swimming (vanilla `Player.travel`): part of the way the vertical velocity goes to the vertical of the look in one
/// input, more when the swimmer looks down beyond [`SWIM_DIVE_LOOK`]; height above the feet of the block that must be
/// water for a swimmer looking up to rise. Measured on BDS 1.26.70.3: terminal velocities of 0.0966 looking 30° up and
/// 0.1675 looking 60° up, dives at 45° and 90° without a correction (doc 44, « Joueur à pied »).
const SWIM_LOOK_APPROACH: f32 = 0.06;
const SWIM_DIVE_APPROACH: f32 = 0.085;
const SWIM_DIVE_LOOK: f32 = -0.2;
const SWIM_CHEST_HEIGHT: f32 = 0.9;
/// The eyes are in a liquid when its surface is above them less this margin (vanilla `isEyeInFluid`).
const EYE_IN_FLUID_MARGIN: f32 = 0.111_111_11;
/// Margin around the player's box within which a block touches its side.
const SIDE_CONTACT: f32 = 0.01;
/// Inputs an offset lasts before it is corrected.
const OFFSET_LIFETIME: u64 = 10;
/// Velocity added at most per input to bring the body toward the client.
const PULL_TOWARD_CLIENT: f32 = 0.005;
/// Factor of the move vector when sneaking, applied by the server itself: an analogue vector of 1 with the sneak
/// flags moves the player as an analogue vector of 0.3 without them (BDS 1.26.70.3, suite `marche`).
const SNEAK_FACTOR: f32 = 0.3;
/// Distance on one horizontal axis under which the body takes the client's coordinate: a first sprinting step of
/// 0.09975 is taken, one of 0.10007 is not (BDS 1.26.70.3, suite `marche`, harnesses `seuil-*`). The height is taken
/// under this distance in 3D, as in the decision read in BDS: in a jump, BDS takes the client's x while y is more than
/// 0.1 away (suite `marche`), and a swimmer rising from the floor 0.07 per input while the client stands is not taken
/// back down (suite `nage`).
// shortcut: sous un pas d'environ 0,07 par entrée (vecteur analogique de 0,3, accroupi), BDS cesse de reprendre un
// client immobile après un nombre d'entrées qui dépend de la vitesse et du passé (17 depuis le repos à 0,3, 9 à 0,4,
// jamais à 0,2) ; mc-rs le reprend toujours, à reprendre quand la règle sera trouvée (doc 44, « Joueur à pied »).
const TAKE_CLIENT_AXIS: f32 = 0.1;

/// `PlayerAuthInputFlags` bits of the jump key (gophertunnel `InputFlagJumpDown`, `InputFlagJumping`) and of the
/// ground contact the client reports (`InputFlagVerticalCollision`).
const JUMP_DOWN: u32 = 3;
const JUMPING: u32 = 6;
const VERTICAL_COLLISION: u32 = 50;

/// The player's body as the server moves it.
pub(crate) struct PlayerBody {
    feet: [f32; 3],
    velocity: [f32; 3],
    on_ground: bool,
    /// Client position (feet) at the previous input.
    client_feet: [f32; 3],
    /// Eye position the server kept at the previous input: another one means that the server moved the player
    /// itself (teleport, respawn, dimension), and the body starts again from the client.
    kept_eyes: [f32; 3],
    /// Input tick of the last correction.
    last_correction: Option<u64>,
    /// Input tick from which the body and the client differ.
    offset_since: Option<u64>,
    /// Swimming: sprint forward in water, started with the eyes under water (vanilla `updateSwimming`). BDS swims a
    /// player that sprints in water without the client's `StartSwimming`, and stops at the first input without the
    /// forward key.
    swimming: bool,
}

/// Client input as the simulation reads it.
#[derive(Clone, Copy)]
pub(super) struct MotionInput {
    pub tick: u64,
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Analogue move vector: BDS reads neither `MoveVector` nor `RawMoveVector`.
    pub move_vector: Option<[f32; 2]>,
    pub input_flags: u128,
    pub delta: [f32; 3],
    pub riding: bool,
    /// Sent before the client received a server teleport: its position is not the player's.
    pub before_teleport: bool,
}

impl Connection {
    /// Teleport by the server: the body is placed at the destination, at rest, so that an input still sent from the
    /// old position is an offset and not the body's new place. `corrected`: input tick of the correction the
    /// teleport sent, which starts the 6 inputs without another one.
    pub(super) fn place_player_body(
        &mut self,
        eyes: [f32; 3],
        on_ground: bool,
        corrected: Option<u64>,
    ) {
        if !self.config.movement.simulate_players {
            return;
        }
        let feet = feet_of(eyes);
        let velocity = self.teleport_velocity(eyes);
        self.player_body = Some(PlayerBody {
            feet,
            velocity,
            on_ground,
            client_feet: feet,
            kept_eyes: eyes,
            last_correction: corrected,
            offset_since: None,
            swimming: false,
        });
    }

    /// Velocity of the body a teleport puts at `eyes`: the push of the bubble columns there, from rest. BDS 1.26.70.3
    /// applies it in the teleport's input and sends it in the correction (0.12 in an upward column, 2 blocks × 0.06,
    /// suite `bulles`); elsewhere it is zero.
    pub(super) fn teleport_velocity(&self, eyes: [f32; 3]) -> [f32; 3] {
        if !self.config.movement.simulate_players {
            return [0.0; 3];
        }
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return [0.0; 3];
        };
        [0.0, bubble_push(&mut cache, feet_of(eyes), 0.0), 0.0]
    }

    /// Input the client sent before it received a server teleport (`stale_teleport_input`). BDS 1.26.70.3 still moves
    /// the body by it, from the destination: in a bubble column, the first correction after the teleport is 6 moves
    /// away, this input included (suite `bulles`). Neither its position nor a correction comes into it.
    pub(super) fn player_motion_before_teleport(&mut self, input: &MotionInput) {
        let Some(eyes) = self.player_body.as_ref().map(|b| b.kept_eyes) else {
            return;
        };
        let _ = self.player_motion_input(&MotionInput {
            position: eyes,
            before_teleport: true,
            ..*input
        });
    }

    /// Input tick of the body's last correction when it falls within the inputs that follow it without any new
    /// correction (BDS 1.26.70.3: a `/tp` there is not corrected either, suite `echelles`).
    pub(super) fn recent_body_correction(&self) -> Option<u64> {
        let last = self.player_body.as_ref()?.last_correction?;
        (self.last_input_tick.saturating_sub(last) < CORRECTION_INTERVAL).then_some(last)
    }

    /// One input: the eye position and ground state the server keeps and the correction to send, if any. `None`
    /// keeps the client's position.
    pub(super) fn player_motion_input(
        &mut self,
        input: &MotionInput,
    ) -> Option<([f32; 3], bool, Vec<u8>)> {
        let client_feet = feet_of(input.position);
        let trusted = self.trusts_client(input);
        let cache = self.chunk_cache.clone();
        let mut cache = cache.lock().ok()?;
        let reported_ground = (input.input_flags >> VERTICAL_COLLISION) & 1 == 1;
        let moved_by_server = self
            .player_body
            .as_ref()
            .is_none_or(|b| b.kept_eyes != self.position);
        if trusted || moved_by_server || !around_is_loaded(&mut cache, client_feet) {
            if input.before_teleport {
                return None;
            }
            // The body follows the client where the model is not measured.
            let body = self.player_body.get_or_insert(PlayerBody {
                feet: client_feet,
                velocity: input.delta,
                on_ground: reported_ground,
                client_feet,
                kept_eyes: input.position,
                last_correction: None,
                offset_since: None,
                swimming: false,
            });
            body.feet = client_feet;
            body.velocity = input.delta;
            body.on_ground = reported_ground;
            body.client_feet = client_feet;
            body.kept_eyes = input.position;
            body.offset_since = None;
            body.swimming = false;
            return None;
        }
        let speed = self
            .attributes
            .get(ids::MOVEMENT_SPEED)
            .map_or(0.1, |a| a.current_value);
        let air_speed = if self.is_sprinting {
            AIR_SPEED * 1.3
        } else {
            AIR_SPEED
        };
        let threshold = self.config.movement.acceptance_threshold;
        let body = self.player_body.as_mut()?;
        let since_correction = body
            .last_correction
            .map_or(u64::MAX, |t| input.tick.saturating_sub(t));
        let fluid = fluid_above_feet(&mut cache, body.feet);
        let in_water = fluid.filter(|f| !f.lava);
        let forward = input.move_vector.is_some_and(|m| m[1] > 0.0);
        let water_sprint = self.is_sprinting && forward && in_water.is_some();
        body.swimming = water_sprint
            && in_water.is_some_and(|f| {
                body.swimming || f.height > PLAYER_EYE_HEIGHT - EYE_IN_FLUID_MARGIN
            });
        let feet_block = cache.get_block(
            body.feet[0].floor() as i32,
            body.feet[1].floor() as i32,
            body.feet[2].floor() as i32,
        );
        let effects = &self.player.effects;
        let effect_level = |kind| effects.get(kind).map(|e| e.effect_level() as f32);
        let motion = Motion {
            speed,
            air_speed,
            sprinting: self.is_sprinting,
            water_sprint,
            swimming: body.swimming,
            sneaking: self.is_sneaking,
            jumping: (input.input_flags >> JUMP_DOWN) & 1 == 1
                || (input.input_flags >> JUMPING) & 1 == 1,
            climbing: fluid.is_none() && is_climbable(feet_block),
            // BDS takes a sneaking player standing on the top of scaffolding down it from the first input.
            scaffolding: fluid.is_none()
                && (scaffolding::is_scaffolding(feet_block)
                    || (self.is_sneaking
                        && body.on_ground
                        && scaffolding::is_scaffolding(block_below(&mut cache, body.feet)))),
            jump_boost: effect_level(EffectKind::JumpBoost)
                .map_or(0.0, |level| level * JUMP_BOOST_PER_LEVEL),
            levitation: effect_level(EffectKind::Levitation),
            slow_falling: self.player.effects.has(EffectKind::SlowFalling),
            fluid,
        };
        step(&mut cache, body, input, motion);
        if since_correction > CORRECTION_INTERVAL {
            pull_toward(&mut body.velocity, body.feet, body.client_feet);
        }
        let mut blocked = move_body(&mut cache, body, motion);
        blocked[1] =
            !motion.sneaking && over_scaffolding_top(&mut cache, body.feet, client_feet[1]);
        drop(cache);
        if input.before_teleport {
            return None;
        }

        let offset_sq: f32 = (0..3)
            .map(|i| (client_feet[i] - body.feet[i]).powi(2))
            .sum();
        for axis in 0..3 {
            let close = if axis == 1 {
                offset_sq < TAKE_CLIENT_AXIS * TAKE_CLIENT_AXIS
            } else {
                (client_feet[axis] - body.feet[axis]).abs() < TAKE_CLIENT_AXIS
            };
            if !blocked[axis] && close {
                body.feet[axis] = client_feet[axis];
            }
        }
        let differs = body.feet != client_feet;
        if !differs {
            body.offset_since = None;
        } else if body.offset_since.is_none() && since_correction >= CORRECTION_INTERVAL {
            body.offset_since = Some(input.tick);
        }
        let distance_sq: f32 = (0..3)
            .map(|i| (client_feet[i] - body.feet[i]).powi(2))
            .sum();
        let lasting = body
            .offset_since
            .is_some_and(|t| input.tick.saturating_sub(t) >= OFFSET_LIFETIME);
        // shortcut: dans une colonne de bulles, BDS espace ses corrections de 7 à 26 entrées quand le corps saute hors
        // de l'eau et retarde de deux entrées celle de l'arrivée au fond (suite `bulles`, harnais monte-surface et
        // descend-haut) ; règle à relever avec un client qui bouge, quand le banc en aura un dans les colonnes.
        let correct = differs
            && ((distance_sq > threshold && since_correction >= CORRECTION_INTERVAL) || lasting);
        if correct {
            body.last_correction = Some(input.tick);
            body.offset_since = None;
            body.client_feet = body.feet;
            let eyes = eyes_of(body.feet);
            body.kept_eyes = eyes;
            let (velocity, on_ground) = (body.velocity, body.on_ground);
            let packet = self.encode_compressed_packet(
                packet_id::CORRECT_PLAYER_MOVE_PREDICTION,
                &super::corrections::correction_payload(eyes, velocity, on_ground, input.tick),
            );
            return Some((eyes, on_ground, packet));
        }
        body.client_feet = client_feet;
        body.kept_eyes = input.position;
        None
    }

    /// Situations the model does not cover yet: the server takes the client's position there, as before.
    fn trusts_client(&self, input: &MotionInput) -> bool {
        // shortcut: vol, vol plané, monture, accroupi au bord d'un vide, lianes du Nether et des grottes, toiles,
        // sable des âmes, rebond sur le slime et glissade contre le miel ne sont pas relevés sur BDS ; le serveur y suit
        // le client, à relever un par un (doc 44, « Joueur à pied »).
        input.riding
            || input.move_vector.is_none()
            || (self.is_sneaking && self.at_edge(feet_of(input.position)))
            || self.player.flying
            || self.player.gliding
            || !self.is_alive()
            || !matches!(self.gamemode, 0 | 2)
            || self.special_blocks_around(
                feet_of(input.position),
                (input.input_flags >> VERTICAL_COLLISION) & 1 == 0,
            )
    }

    /// Some side of the player has nothing under it down to a step: BDS holds back a sneaking player there, by a rule
    /// not measured yet (BDS stopped a player who did not move at x 21.2733 from the edge of a block at x 21).
    fn at_edge(&self, feet: [f32; 3]) -> bool {
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return true;
        };
        let on_scaffolding = [0.0, -mob_physics::STEP_HEIGHT].iter().any(|dy| {
            scaffolding::is_scaffolding(cache.get_block(
                feet[0].floor() as i32,
                (f64::from(feet[1]) + dy).floor() as i32,
                feet[2].floor() as i32,
            ))
        });
        // Over scaffolding, the sneaking player goes down it: BDS does not hold it back (suite `echafaudage-mouvement`).
        if on_scaffolding {
            return false;
        }
        let reach = f64::from(PLAYER_WIDTH) / 2.0;
        [(-reach, 0.0), (reach, 0.0), (0.0, -reach), (0.0, reach)]
            .iter()
            .any(|(dx, dz)| {
                let below = [
                    f64::from(feet[0]) + dx,
                    f64::from(feet[1]) - mob_physics::STEP_HEIGHT,
                    f64::from(feet[2]) + dz,
                ];
                mob_physics::fits(
                    &mut cache,
                    below,
                    f64::from(PLAYER_WIDTH),
                    f64::from(PLAYER_HEIGHT),
                )
            })
    }

    /// Climbable blocks and blocks that change the movement, at the feet, the head or under the player. Water, lava,
    /// ladders, vines, the ices, and slime and honey under a player on the ground are simulated. Over slime, a player
    /// the client reports in the air bounces, and against the side of a honey block it slides: neither is measured.
    fn special_blocks_around(&self, feet: [f32; 3], airborne: bool) -> bool {
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return true;
        };
        let (x0, x1) = (
            (feet[0] - PLAYER_WIDTH / 2.0).floor() as i32,
            (feet[0] + PLAYER_WIDTH / 2.0).floor() as i32,
        );
        let (z0, z1) = (
            (feet[2] - PLAYER_WIDTH / 2.0).floor() as i32,
            (feet[2] + PLAYER_WIDTH / 2.0).floor() as i32,
        );
        let (y0, y1) = (
            (feet[1] - 0.5).floor() as i32,
            (feet[1] + PLAYER_HEIGHT).floor() as i32,
        );
        for x in x0..=x1 {
            for z in z0..=z1 {
                for y in y0..=y1 {
                    let id = cache.get_block(x, y, z);
                    if id == BLOCKS.air
                        || water_height_percent(id).is_some()
                        || liquids::lava_height_percent(id).is_some()
                    {
                        continue;
                    }
                    let name = BLOCKS.name_for(id).unwrap_or("");
                    if is_special(name)
                        || !SIMULATED_FRICTIONS.contains(&ground_friction(id))
                        || (airborne && is_slime(id))
                    {
                        return true;
                    }
                }
            }
        }
        honey_beside(&mut cache, feet)
    }
}

/// Block names whose movement the model does not cover.
fn is_special(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(
        name,
        "web"
            | "powder_snow"
            | "sweet_berry_bush"
            | "soul_sand"
            | "twisting_vines"
            | "weeping_vines"
            | "cave_vines"
            | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries"
            | "bed"
    ) || name.ends_with("_bed")
}

/// Ladder and vine, the climbable blocks the model covers (vanilla `onClimbable`: the block at the feet).
fn is_climbable(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some("minecraft:ladder" | "minecraft:vine")
    )
}

/// The player's state an input is simulated with.
#[derive(Clone, Copy)]
struct Motion {
    /// Movement speed attribute (0.1 walking).
    speed: f32,
    air_speed: f32,
    sprinting: bool,
    /// Sprint forward in water: horizontal friction of 0.9 and no sink.
    water_sprint: bool,
    swimming: bool,
    sneaking: bool,
    /// Jump key held.
    jumping: bool,
    /// On a ladder or a vine, out of any liquid.
    climbing: bool,
    /// In scaffolding (feet block), or sneaking on its top, out of a liquid: climbed with the jump key, gone down by
    /// sneaking.
    scaffolding: bool,
    /// Velocity added to a jump from the ground.
    jump_boost: f32,
    /// Level of the levitation effect.
    levitation: Option<f32>,
    slow_falling: bool,
    /// The liquid the body is in, if any.
    fluid: Option<InFluid>,
}

/// Liquid around the body: water first, as vanilla `travel` tests it before lava.
#[derive(Clone, Copy)]
struct InFluid {
    lava: bool,
    /// Height of the liquid above the feet.
    height: f32,
}

/// Velocity of one input before the move: jump, then the move keys.
fn step(cache: &mut ChunkCache, body: &mut PlayerBody, input: &MotionInput, motion: Motion) {
    let Motion {
        speed,
        air_speed,
        sprinting,
        sneaking,
        jumping: jump,
        fluid,
        ..
    } = motion;
    let yaw = input.yaw.to_radians();
    let forward = [-yaw.sin(), yaw.cos()];
    let swims_up = fluid.is_some_and(|f| !body.on_ground || f.height > WATER_JUMP_THRESHOLD);
    if jump && motion.scaffolding {
        // Climbed at the move (move_body), in place of the jump.
    } else if jump && swims_up {
        body.velocity[1] += WATER_JUMP;
    } else if jump && body.on_ground {
        let jump_factor = if is_honey(block_below(cache, body.feet)) {
            HONEY_JUMP_FACTOR
        } else {
            1.0
        };
        body.velocity[1] = mob_physics::JUMP_VELOCITY * jump_factor + motion.jump_boost;
        if sprinting {
            body.velocity[0] += forward[0] * 0.2;
            body.velocity[2] += forward[1] * 0.2;
        }
    }
    // shortcut: le nageur garde ici 1,8 de haut (0,6 chez BDS, qui l'annonce aussi en métadonnée) et un départ du fond
    // regard vers le haut, où BDS monte moins vite, n'est pas relevé ; à reprendre avec un tunnel d'un bloc de haut sous
    // l'eau et des départs du fond (doc 44, « Joueur à pied »).
    if motion.swimming {
        // Vanilla `Player.travel`: the vertical velocity goes part of the way to the vertical of the look, unless the
        // swimmer looks up with its chest out of the water and the jump key released.
        let look_y = -input.pitch.to_radians().sin();
        let chest = [
            body.feet[0].floor() as i32,
            (body.feet[1] + SWIM_CHEST_HEIGHT).floor() as i32,
            body.feet[2].floor() as i32,
        ];
        let chest_in_water = [
            cache.get_block(chest[0], chest[1], chest[2]),
            cache.get_liquid(chest[0], chest[1], chest[2]),
        ]
        .into_iter()
        .any(|id| water_height_percent(id).is_some());
        if look_y <= 0.0 || jump || chest_in_water {
            let approach = if look_y < SWIM_DIVE_LOOK {
                SWIM_DIVE_APPROACH
            } else {
                SWIM_LOOK_APPROACH
            };
            body.velocity[1] += (look_y - body.velocity[1]) * approach;
        }
    }
    let speed = if fluid.is_some() {
        WATER_SPEED
    } else if body.on_ground {
        let friction = ground_friction(block_below(cache, body.feet));
        speed * (0.216 / (friction * friction * friction))
    } else {
        air_speed
    };
    let mut move_vector = input.move_vector.unwrap_or_default();
    if sneaking {
        move_vector = move_vector.map(|c| c * SNEAK_FACTOR);
    }
    let [ax, az] = input_acceleration(move_vector, input.yaw, speed);
    body.velocity[0] += ax;
    body.velocity[2] += az;
}

/// Horizontal velocity the move keys add in one input: the move vector (x to the left, z forward), at most 1 long,
/// × 0.98 × `speed`, turned by the yaw.
fn input_acceleration(move_vector: [f32; 2], yaw: f32, speed: f32) -> [f32; 2] {
    let [mut x, mut z] = move_vector;
    let length = x.hypot(z);
    if length > 1.0 {
        x /= length;
        z /= length;
    }
    let yaw = yaw.to_radians();
    let forward = [-yaw.sin(), yaw.cos()];
    let left = [yaw.cos(), yaw.sin()];
    let a = speed * INPUT_DAMPING;
    [
        (forward[0] * z + left[0] * x) * a,
        (forward[1] * z + left[1] * x) * a,
    ]
}

/// The move with collisions, then gravity and friction from the ground state at the start of the input; in a liquid
/// (`fluid`, from the start of the input too) its friction and sink; on a ladder or a vine the climb (vanilla
/// `handleOnClimbable`, with the speeds of BDS) and the scaffolding. Returns the horizontal axes on which a wall stopped
/// the body: BDS keeps its own coordinate there even within [`TAKE_CLIENT_AXIS`] of the client (a player pushing against
/// a ladder stays 0.0125 from where the client stands, suite `echelles`).
fn move_body(cache: &mut ChunkCache, body: &mut PlayerBody, motion: Motion) -> [bool; 3] {
    let Motion {
        fluid,
        water_sprint,
        ..
    } = motion;
    // shortcut: dans l'échafaudage, le joueur qui pousse contre un mur, le saut depuis le haut d'une tour et les blocs
    // sans appui (forme du bas de Java) ne sont pas relevés sur BDS ; à reprendre avec des harnais de la suite
    // `echafaudage-mouvement` (doc 44, « Joueur à pied »).
    if motion.scaffolding {
        // BDS 1.26.70.3 moves a player in scaffolding 0.15 per input up with the jump key and down with the sneak
        // key, and caps any other fall there at 0.15 (suite `echafaudage-mouvement`); it does not slow it on the
        // horizontal as it does on a ladder.
        body.velocity[1] = if motion.jumping {
            SCAFFOLDING_CLIMB_SPEED
        } else if motion.sneaking {
            -SCAFFOLDING_CLIMB_SPEED
        } else {
            body.velocity[1].max(-SCAFFOLDING_CLIMB_SPEED)
        };
    } else if motion.climbing {
        for axis in [0, 2] {
            body.velocity[axis] = body.velocity[axis].clamp(-CLIMB_MAX_SPEED, CLIMB_MAX_SPEED);
        }
        body.velocity[1] = body.velocity[1].max(-CLIMB_MAX_FALL);
        // A sneaking player holds on.
        if body.velocity[1] < 0.0 && motion.sneaking {
            body.velocity[1] = 0.0;
        }
    }
    let was_on_ground = body.on_ground;
    let gravity = if motion.slow_falling && body.velocity[1] <= 0.0 {
        SLOW_FALL_GRAVITY
    } else {
        mob_physics::GRAVITY
    };
    let friction = match fluid {
        Some(f) if f.lava => LAVA_FRICTION,
        Some(_) if water_sprint => WATER_SPRINT_FRICTION,
        Some(_) => WATER_FRICTION,
        None if was_on_ground => {
            ground_friction(block_below(cache, body.feet)) * mob_physics::AIR_FRICTION
        }
        None => mob_physics::AIR_FRICTION,
    };
    let v = body.velocity;
    let outcome = mob_physics::move_player_with_collisions(
        cache,
        body.feet.map(f64::from),
        PLAYER_WIDTH as f64,
        PLAYER_HEIGHT as f64,
        was_on_ground,
        v.map(f64::from),
        mob_physics::PlayerContext {
            feet_y: body.feet[1] as f64,
            descending: motion.sneaking,
        },
    );
    body.feet = outcome.position.map(|c| c as f32);
    // In a liquid, a body on the ground that does not move vertically stays on it: BDS 1.26.70.3 reports a swimmer
    // looking straight ahead on the pool's floor (vertical velocity 0, no collision) on the ground (suite `nage`). On a
    // vine held still, it does not (suite `echelles`).
    body.on_ground = outcome.on_ground || (was_on_ground && v[1] == 0.0 && fluid.is_some());
    let blocked = [
        outcome.moved[0] != v[0] as f64,
        false,
        outcome.moved[2] != v[2] as f64,
    ];
    if blocked[0] {
        body.velocity[0] = 0.0;
    }
    if blocked[2] {
        body.velocity[2] = 0.0;
    }
    if outcome.vertical_collision {
        body.velocity[1] = 0.0;
    }
    body.velocity[0] *= friction;
    body.velocity[2] *= friction;
    let Some(fluid) = fluid else {
        body.velocity[1] = match motion.levitation {
            Some(level) => {
                body.velocity[1]
                    + (LEVITATION_PER_LEVEL * level - body.velocity[1]) * LEVITATION_APPROACH
            }
            None => body.velocity[1] - gravity,
        } * mob_physics::VERTICAL_DRAG;
        push_by_bubble_columns(cache, body);
        if motion.scaffolding && motion.sneaking && !motion.jumping {
            // BDS corrects a player going down scaffolding with a velocity of −0.15 × 0.98: no gravity.
            body.velocity[1] = v[1] * mob_physics::VERTICAL_DRAG;
        } else if motion.climbing && (outcome.horizontal_collision || motion.jumping) {
            body.velocity[1] = CLIMB_SPEED;
        }
        if body.on_ground && !motion.sneaking && body.velocity[1] < STEP_ON_MAX_VY {
            let below = block_below(cache, body.feet);
            if is_slime(below) || is_honey(below) {
                let slow = STEP_ON_SLOW + body.velocity[1].abs() * STEP_ON_SLOW_PER_VY;
                body.velocity[0] *= slow;
                body.velocity[2] *= slow;
            }
        }
        return blocked;
    };
    if fluid.lava && fluid.height > WATER_JUMP_THRESHOLD {
        body.velocity[1] *= LAVA_FRICTION;
    } else {
        // Water, and lava up to the jump threshold, whose horizontal friction stays that of lava (`travel`).
        body.velocity[1] *= WATER_FRICTION;
        if !water_sprint {
            body.velocity[1] -= WATER_SINK;
        }
    }
    if fluid.lava {
        body.velocity[1] -= LAVA_SINK;
    }
    push_by_bubble_columns(cache, body);
    // Against a wall with room above, the swimmer climbs out (`travel`: `horizontalCollision && isFree`).
    if outcome.horizontal_collision {
        let above = [
            f64::from(body.feet[0] + body.velocity[0]),
            f64::from(body.feet[1] + body.velocity[1]) + 0.6 - (outcome.moved[1] - f64::from(v[1])),
            f64::from(body.feet[2] + body.velocity[2]),
        ];
        if mob_physics::fits(
            cache,
            above,
            f64::from(PLAYER_WIDTH),
            f64::from(PLAYER_HEIGHT),
        ) {
            body.velocity[1] = WATER_WALL_CLIMB;
        }
    }
    blocked
}

/// [`liquids::water_height_percent`], with a bubble column as a water source: it is one in vanilla, and BDS 1.26.70.3
/// slows a body in it as in water (suite `bulles`).
fn water_height_percent(id: u32) -> Option<f32> {
    liquids::water_height_percent(id)
        .or_else(|| is_bubble_column(id).then_some(SOURCE_HEIGHT_PERCENT))
}

/// [`liquids::water_height_percent`] of a source, (0 + 1) / 9: the water fills 8/9 of its block.
const SOURCE_HEIGHT_PERCENT: f32 = 1.0 / 9.0;

fn is_bubble_column(id: u32) -> bool {
    BLOCKS.name_for(id) == Some("minecraft:bubble_column")
}

/// Each bubble column block the body overlaps after the move pushes it once (vanilla `BubbleColumnBlock.entityInside`),
/// after the friction and the sink of the input: BDS 1.26.70.3 moves an armor stand that way, three column blocks at a
/// time (0.8 × v − 0.02 + 3 × 0.06 per input in an upward column, suite `bulles`). A column whose block above is air
/// pushes harder up and lets the body fall faster down.
fn push_by_bubble_columns(cache: &mut ChunkCache, body: &mut PlayerBody) {
    body.velocity[1] = bubble_push(cache, body.feet, body.velocity[1]);
}

/// Vertical velocity `vy` of a body at `feet` after the bubble columns it overlaps ([`push_by_bubble_columns`]).
fn bubble_push(cache: &mut ChunkCache, feet: [f32; 3], mut vy: f32) -> f32 {
    let half = PLAYER_WIDTH / 2.0 - BUBBLE_BOX_DEFLATE;
    let blocks = |from: f32, to: f32| (from.floor() as i32)..=(to.floor() as i32);
    let [x, y, z] = feet;
    for bx in blocks(x - half, x + half) {
        for bz in blocks(z - half, z + half) {
            for by in blocks(
                y + BUBBLE_BOX_DEFLATE,
                y + PLAYER_HEIGHT - BUBBLE_BOX_DEFLATE,
            ) {
                let id = cache.get_block(bx, by, bz);
                if !is_bubble_column(id) {
                    continue;
                }
                let top = cache.get_block(bx, by + 1, bz) == BLOCKS.air;
                let down = state::get_bool(id, "drag_down") == Some(true);
                vy = match (down, top) {
                    (false, false) => (vy + BUBBLE_UP).min(BUBBLE_UP_MAX),
                    (false, true) => (vy + BUBBLE_UP_TOP).min(BUBBLE_UP_TOP_MAX),
                    (true, false) => (vy - BUBBLE_DOWN).max(-BUBBLE_DOWN_MAX),
                    (true, true) => (vy - BUBBLE_DOWN).max(-BUBBLE_DOWN_TOP_MAX),
                };
            }
        }
    }
    vy
}

/// Bubble columns (vanilla `BubbleColumnBlock`): push per input and its bound, up in a column, up at its top (air above),
/// down in a column and down at its top; the body's box is 1e-5 smaller on every side (`checkInsideBlocks`).
const BUBBLE_UP: f32 = 0.06;
const BUBBLE_UP_MAX: f32 = 0.7;
const BUBBLE_UP_TOP: f32 = 0.1;
const BUBBLE_UP_TOP_MAX: f32 = 1.8;
const BUBBLE_DOWN: f32 = 0.03;
const BUBBLE_DOWN_MAX: f32 = 0.3;
const BUBBLE_DOWN_TOP_MAX: f32 = 0.9;
const BUBBLE_BOX_DEFLATE: f32 = 1.0e-5;

/// The liquid around the body: water, then lava, as [`liquid_above_feet`] finds them.
fn fluid_above_feet(cache: &mut ChunkCache, feet: [f32; 3]) -> Option<InFluid> {
    if let Some(height) = liquid_above_feet(cache, feet, water_height_percent) {
        return Some(InFluid {
            lava: false,
            height,
        });
    }
    liquid_above_feet(cache, feet, liquids::lava_height_percent)
        .map(|height| InFluid { lava: true, height })
}

/// Height of a liquid above the feet when the body (0.001 smaller on every side, as vanilla `updateFluidHeight`)
/// touches it with its surface above the feet: each liquid block, in either layer, fills its block up to
/// (8 − decay) / 9 (`height_percent` gives the part left empty).
fn liquid_above_feet(
    cache: &mut ChunkCache,
    feet: [f32; 3],
    height_percent: fn(u32) -> Option<f32>,
) -> Option<f32> {
    let half = PLAYER_WIDTH / 2.0 - 0.001;
    let bottom = feet[1] + 0.001;
    let (x0, x1) = (
        (feet[0] - half).floor() as i32,
        (feet[0] + half).floor() as i32,
    );
    let (z0, z1) = (
        (feet[2] - half).floor() as i32,
        (feet[2] + half).floor() as i32,
    );
    let (y0, y1) = (
        bottom.floor() as i32,
        (feet[1] + PLAYER_HEIGHT - 0.001).floor() as i32,
    );
    let mut height: Option<f32> = None;
    for x in x0..=x1 {
        for z in z0..=z1 {
            for y in y0..=y1 {
                let missing = height_percent(cache.get_block(x, y, z))
                    .or_else(|| height_percent(cache.get_liquid(x, y, z)));
                let Some(missing) = missing else {
                    continue;
                };
                let surface = y as f32 + 1.0 - missing;
                if surface >= bottom {
                    let above = surface - bottom;
                    height = Some(height.map_or(above, |h| h.max(above)));
                }
            }
        }
    }
    height
}

/// Friction of the block a player stands on: that of [`mob_physics::block_friction`], with honey at
/// [`STICKY_FRICTION`] as on BDS.
fn ground_friction(id: u32) -> f32 {
    if is_honey(id) {
        STICKY_FRICTION
    } else {
        mob_physics::block_friction(id)
    }
}

fn is_honey(id: u32) -> bool {
    BLOCKS.name_for(id) == Some("minecraft:honey_block")
}

fn is_slime(id: u32) -> bool {
    BLOCKS.name_for(id) == Some("minecraft:slime")
}

/// A honey block touches the side of the player's box (box widened by [`SIDE_CONTACT`]), from the feet to the head.
fn honey_beside(cache: &mut ChunkCache, feet: [f32; 3]) -> bool {
    let reach = PLAYER_WIDTH / 2.0 + SIDE_CONTACT;
    let (x0, x1) = (
        (feet[0] - reach).floor() as i32,
        (feet[0] + reach).floor() as i32,
    );
    let (z0, z1) = (
        (feet[2] - reach).floor() as i32,
        (feet[2] + reach).floor() as i32,
    );
    let (y0, y1) = (
        feet[1].floor() as i32,
        (feet[1] + PLAYER_HEIGHT).floor() as i32,
    );
    (x0..=x1).any(|x| (z0..=z1).any(|z| (y0..=y1).any(|y| is_honey(cache.get_block(x, y, z)))))
}

/// The body is over the top of a scaffolding block that the client's feet are under: BDS 1.26.70.3 keeps the body's
/// height there, even within [`TAKE_CLIENT_AXIS`] of the client, and lands it on the top (suite
/// `echafaudage-mouvement`). Over the top, that client would stand in the board that holds the body up.
fn over_scaffolding_top(cache: &mut ChunkCache, feet: [f32; 3], client_y: f32) -> bool {
    let top = (feet[1] + SCAFFOLDING_TOP_MARGIN).floor();
    client_y < top
        && scaffolding::is_scaffolding(cache.get_block(
            feet[0].floor() as i32,
            top as i32 - 1,
            feet[2].floor() as i32,
        ))
}

/// How far under the top of scaffolding a body's feet still count as on it: the rounding of the f32 positions.
const SCAFFOLDING_TOP_MARGIN: f32 = 1.0e-3;

fn block_below(cache: &mut ChunkCache, feet: [f32; 3]) -> u32 {
    cache.get_block(
        feet[0].floor() as i32,
        (feet[1] - 0.5).floor() as i32,
        feet[2].floor() as i32,
    )
}

/// The chunks under the player's box and around it are loaded: elsewhere the collisions would treat them as walls,
/// and BDS lets a client move into a chunk it has not loaded.
fn around_is_loaded(cache: &mut ChunkCache, feet: [f32; 3]) -> bool {
    [-1.0f32, 1.0].iter().all(|dx| {
        [-1.0f32, 1.0]
            .iter()
            .all(|dz| cache.is_loaded((feet[0] + dx).floor() as i32, (feet[2] + dz).floor() as i32))
    })
}

fn feet_of(eyes: [f32; 3]) -> [f32; 3] {
    [eyes[0], eyes[1] - PLAYER_EYE_HEIGHT, eyes[2]]
}

fn eyes_of(feet: [f32; 3]) -> [f32; 3] {
    [feet[0], feet[1] + PLAYER_EYE_HEIGHT, feet[2]]
}

/// Adds to `velocity` the step from `body` toward `client`, at most [`PULL_TOWARD_CLIENT`] long.
fn pull_toward(velocity: &mut [f32; 3], body: [f32; 3], client: [f32; 3]) {
    let d = [
        client[0] - body[0],
        client[1] - body[1],
        client[2] - body[2],
    ];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length <= f32::EPSILON {
        return;
    }
    let scale = length.min(PULL_TOWARD_CLIENT) / length;
    for i in 0..3 {
        velocity[i] += d[i] * scale;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_1_SQRT_2;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    /// BDS 1.26.70.3, suite `marche`, player facing east (yaw −90): 0.098 per input forward, 0.1274 sprinting, to the
    /// left toward −z, and 0.0693 on each axis diagonally.
    #[test]
    fn keys_accelerate_as_measured_on_bds() {
        assert!(close(
            input_acceleration([0.0, 1.0], -90.0, 0.1),
            [0.098, 0.0]
        ));
        assert!(close(
            input_acceleration([0.0, 1.0], -90.0, 0.13),
            [0.1274, 0.0]
        ));
        assert!(close(
            input_acceleration([1.0, 0.0], -90.0, 0.1),
            [0.0, -0.098]
        ));
        assert!(close(
            input_acceleration([FRAC_1_SQRT_2, FRAC_1_SQRT_2], -90.0, 0.1),
            [0.0693, -0.0693]
        ));
        // A vector longer than 1 is brought back to 1.
        assert!(close(
            input_acceleration([1.0, 1.0], -90.0, 0.1),
            [0.0693, -0.0693]
        ));
    }

    #[test]
    fn pull_never_overshoots_the_client() {
        let mut velocity = [0.0f32; 3];
        pull_toward(&mut velocity, [0.0; 3], [0.001, 0.0, 0.0]);
        assert_eq!(velocity, [0.001, 0.0, 0.0]);
        let mut velocity = [0.0f32; 3];
        pull_toward(&mut velocity, [0.0; 3], [0.0, -0.42, 0.0]);
        assert_eq!(velocity, [0.0, -PULL_TOWARD_CLIENT, 0.0]);
    }
}
