//! Looking around, roaming, panic, temptation and breeding.

use super::*;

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
pub(super) enum IdleTarget {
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
pub(super) const PANIC_RANGE: i32 = 5;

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
        _players: &[super::super::PlayerSnapshot],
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
        players: &[super::super::PlayerSnapshot],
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
        _players: &[super::super::PlayerSnapshot],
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
