//! Blaze : marche au sol, monte ou descend vers sa cible, tire des salves de trois petites boules de feu.
//!
//! Relevé sur BDS 1.26.70.3 (`volants-restes/blaze-tirs`, `blaze-haut`, `blaze-sans-cible`) :
//!
//! - sans cible, il se promène au sol (`random_stroll`) ;
//! - avec une cible, il monte ou descend d'exactement 0,1 bloc par tick, puis tient sa hauteur sans tomber : ses yeux
//!   vont à la hauteur des yeux de la cible moins un écart tiré toutes les 100 ticks, comme `allowedHeightOffset` de
//!   Java (`Blaze::customServerAiStep`, `triangle(0,5 ; 6,891)`). Joueur 6 blocs plus haut : montée de 5 blocs, tenue,
//!   descente de 2,4 blocs au tirage suivant, tenue ;
//! - tirs : voir [`super::charged_shot`].

use rand::Rng;

use super::charged_shot::{ChargedShotExecutor, ShotSpec};

use super::{Behavior, BehaviorGroup, ControlCtx, Controller, Sensor};
use crate::mob_entities::MobKind;

/// Montée et descente vers la hauteur voulue, en blocs par tick.
const LIFT_SPEED: f32 = 0.1;
/// Ticks entre deux tirages de l'écart de hauteur.
const OFFSET_INTERVAL: u32 = 100;
/// Hauteur des yeux du joueur visé.
const TARGET_EYE: f32 = 1.62;
/// Yeux du blaze, à 0,85 de sa hauteur (son `spawn` relevé à 1,53 bloc au-dessus de ses pieds).
const EYE_FRACTION: f32 = 0.85;
/// Hauteurs des sons du tir au-dessus des pieds : `disappeared` (relevé à 0,156), `undefined` et `shoot` au milieu.
pub const SHOT_SOUND_HEIGHTS: (f32, f32) = (0.156, 0.9);

/// Salve du blaze (`ranged_mode` de `blaze.json`, `small_fireball.json`).
const SHOT: ShotSpec = ShotSpec {
    projectile: crate::projectile::SMALL_FIREBALL,
    power: 1.3,
    uncertainty: 10.0,
    muzzle: 0.5,
    damage: 5.0,
    first_charge: 0,
    charge: 81,
    burst: 3,
    burst_interval: 6,
    rest: 80,
    range: 48.0,
};

/// Le blaze marche, avec la physique des mobs au sol et sa montée propre.
pub fn walks(kind: MobKind) -> bool {
    kind == MobKind::Blaze
}

// shortcut: coup au contact (`melee_mode`, capteur à 2 et 3 blocs) non porté, le blaze tire à toute distance. Sur BDS, un blaze invoqué à 4 blocs est venu frapper une fois par seconde sur un relevé et a tiré sur un autre ; à reprendre avec plusieurs relevés au contact.
pub(super) fn behavior_group(
    sensors: Vec<Box<dyn Sensor>>,
    roam: Box<dyn super::behavior::Executor>,
    roam_priority: i32,
    mut controllers: Vec<Box<dyn Controller>>,
) -> BehaviorGroup {
    controllers.push(Box::new(Lift::default()));
    BehaviorGroup::new(
        vec![],
        vec![
            super::species::combat_behavior(Box::new(ChargedShotExecutor::new(SHOT))),
            Behavior::new(
                Box::new(super::behavior::AlwaysEvaluator),
                roam,
                roam_priority,
                1,
            ),
        ],
        sensors,
        controllers,
        true,
    )
}

/// Vitesse verticale qui amène les yeux du blaze à `goal`, ou qui l'y tient.
pub fn lift(eye: f32, goal: f32) -> f32 {
    let gap = goal - eye;
    if gap > 0.0 {
        LIFT_SPEED
    } else if gap < -LIFT_SPEED {
        -LIFT_SPEED
    } else {
        0.0
    }
}

/// Écart de hauteur tiré toutes les 100 ticks (Java `RandomSource::triangle(0.5, 6.891)`).
fn draw_offset(rng: &mut impl Rng) -> f32 {
    0.5 + 6.891 * (rng.gen::<f32>() - rng.gen::<f32>())
}

#[derive(Default)]
struct Lift {
    offset: f32,
    until_draw: u32,
}

impl Controller for Lift {
    fn control(&mut self, ctx: &mut ControlCtx) {
        if self.until_draw == 0 {
            self.until_draw = OFFSET_INTERVAL;
            self.offset = draw_offset(&mut rand::thread_rng());
        }
        self.until_draw -= 1;
        let Some(target) = ctx
            .memory
            .target()
            .and_then(|id| ctx.players.iter().find(|p| p.runtime_id == id))
            .filter(|p| p.is_attackable())
            .map(|p| p.position)
        else {
            // shortcut: blaze sans cible resté en l'air : il retombe avec la gravité, non relevé sur BDS ; à reprendre avec un joueur qui passe en créatif sous un blaze monté.
            return;
        };
        let (_, height) = ctx.kind.size();
        let eye = ctx.base.position[1] + height * EYE_FRACTION;
        ctx.base.velocity[1] = lift(eye, target[1] + TARGET_EYE - self.offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lift_moves_a_tenth_of_a_block_and_holds() {
        assert_eq!(lift(200.0, 205.0), 0.1);
        assert_eq!(lift(205.0, 200.0), -0.1);
        assert_eq!(lift(205.0, 204.95), 0.0);
        assert_eq!(lift(205.0, 205.0), 0.0);
    }

    #[test]
    fn offset_stays_in_the_java_triangle() {
        let mut rng = rand::thread_rng();
        for _ in 0..1000 {
            let offset = draw_offset(&mut rng);
            assert!((0.5 - 6.891..=0.5 + 6.891).contains(&offset));
        }
    }
}
