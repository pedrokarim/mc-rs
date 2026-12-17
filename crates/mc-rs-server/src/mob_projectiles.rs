//! Projectiles tirés par les mobs, lancés dans [`crate::projectile`] comme ceux des joueurs (une seule
//! mécanique de vol, d'impact et de dégâts). Relevés sur BDS 1.26.66.1 (`ranged.json`, `special.json` :
//! squelette, pillard et sorcière à 6 à 8 blocs d'un joueur en survie) :
//!
//! - flèche de mob à 1,6 bloc par tick (`power` de `minecraft:mob_arrow`), dégâts de PMMP
//!   (`ceil(vitesse × 2)`, `power_multiplier` 2) : 4 points pour le pillard, comme chez BDS ;
//! - sons du tir : `disappeared` au type du projectile, `undefined` sans type, puis le son du tireur
//!   (`bow` du squelette, `shoot` du pillard, `throw` de la sorcière) ; `reappeared` deux ticks après ;
//! - la sorcière jette une potion jetable à 0,75 bloc par tick, depuis 1,15 bloc devant elle et 1,42 au-dessus
//!   de ses pieds, choisie dans l'ordre de son `minecraft:shooter` : Lenteur si la cible est à 8 blocs ou plus
//!   et n'en a pas, Poison si elle a 8 points de vie ou plus et n'en a pas, Faiblesse une fois sur quatre à
//!   3 blocs ou moins, Dégâts instantanés sinon (BDS : poison, dégâts, dégâts, lenteur, dégâts).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::world::LevelSoundEvent;

use crate::ai::AiEffect;
use crate::connection::Connection;
use crate::effects::EffectKind;
use crate::mob_entities::MobEntityManager;
use crate::projectile::{Projectile, ProjectileKind, ProjectileManager};

/// `PotionTypeIds` des potions de la sorcière.
const POTION_SLOWNESS: u16 = 17;
const POTION_HARMING: u16 = 23;
const POTION_POISON: u16 = 25;
const POTION_WEAKNESS: u16 = 34;

/// Lance le projectile d'un tir de mob et rend les sons du tir, à diffuser dans la dimension.
/// `damage_multiplier` : facteur de difficulté des charges (boules de feu…).
pub fn launch(
    projectiles: &mut ProjectileManager,
    mobs: &MobEntityManager,
    connections: &HashMap<SocketAddr, Connection>,
    effect: &AiEffect,
    dimension: i32,
    damage_multiplier: f32,
) -> Vec<Vec<u8>> {
    match *effect {
        AiEffect::ShootArrow {
            shooter_runtime_id,
            from,
            velocity,
        } => {
            let mut arrow = Projectile::from_mob(
                ProjectileKind::Arrow,
                from,
                velocity,
                shooter_runtime_id,
                dimension,
            );
            if let Some(bow) = mobs
                .get(shooter_runtime_id)
                .and_then(|m| m.equipment.mainhand.as_ref())
            {
                arrow.apply_bow(bow);
            }
            // shortcut: dégâts de la flèche fixés par la vitesse (4 à 8 blocs) ; BDS donne 4 en facile, 3 ou 4 en normal, 4 ou 5 en difficile (`difficulty_randomization` de `minecraft:mob_arrow`, 20 tirs relevés), loi à établir sur plus de tirs.
            projectiles.launch(arrow);
            mobs.get(shooter_runtime_id)
                .map(|shooter| {
                    let feet = shooter.base.position;
                    shot_sounds(
                        "minecraft:arrow",
                        [feet[0], feet[1] + 0.9, feet[2]],
                        shooter.kind.actor_type(),
                        feet,
                    )
                })
                .unwrap_or_default()
        }
        AiEffect::ShootFireball {
            shooter_runtime_id,
            from,
            velocity,
            damage,
            actor_type,
            homing_target,
            target,
        } => {
            if actor_type == "minecraft:splash_potion" {
                return throw_potion(
                    projectiles,
                    mobs,
                    connections,
                    shooter_runtime_id,
                    velocity,
                    target,
                    dimension,
                );
            }
            let mut charge = Projectile::from_mob(
                ProjectileKind::Charge(actor_type),
                from,
                velocity,
                shooter_runtime_id,
                dimension,
            )
            .with_homing(homing_target);
            charge.damage = f64::from(damage * damage_multiplier);
            projectiles.launch(charge);
            mobs.get(shooter_runtime_id)
                .map(|shooter| {
                    let feet = shooter.base.position;
                    let heights = match shooter.kind {
                        crate::mob_entities::MobKind::Blaze => {
                            Some(crate::ai::blaze::SHOT_SOUND_HEIGHTS)
                        }
                        crate::mob_entities::MobKind::Ghast => {
                            Some(crate::ai::ghast::SHOT_SOUND_HEIGHTS)
                        }
                        _ => None,
                    };
                    if shooter.kind == crate::mob_entities::MobKind::Wither {
                        crate::mob_wither::shot_sounds(shooter, actor_type)
                    } else if let Some((start, at)) = heights {
                        // Blaze et ghast (BDS 1.26.70.3, `volants-restes`) : sons à l'aplomb du tireur.
                        shot_sounds_at(
                            actor_type,
                            [feet[0], feet[1] + start, feet[2]],
                            shooter.kind.actor_type(),
                            [feet[0], feet[1] + at, feet[2]],
                        )
                    } else if actor_type == crate::projectile::LLAMA_SPIT {
                        // BDS 1.26.70.3 (`monstres/lama`) : `disappeared` à 0,5 bloc au-dessus des pieds du lama, les
                        // deux autres à 0,935.
                        shot_sounds_at(
                            actor_type,
                            [feet[0], feet[1] + 0.5, feet[2]],
                            shooter.kind.actor_type(),
                            [feet[0], feet[1] + 0.935, feet[2]],
                        )
                    } else {
                        Vec::new()
                    }
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Potion de la sorcière : choix selon la cible, lancer depuis le point relevé sur BDS.
fn throw_potion(
    projectiles: &mut ProjectileManager,
    mobs: &MobEntityManager,
    connections: &HashMap<SocketAddr, Connection>,
    shooter: u64,
    velocity: [f32; 3],
    target: Option<u64>,
    dimension: i32,
) -> Vec<Vec<u8>> {
    let Some(witch) = mobs.get(shooter) else {
        return Vec::new();
    };
    let feet = witch.base.position;
    let target = target.and_then(|id| connections.values().find(|c| c.entity_runtime_id == id));
    let potion = target.map_or(POTION_HARMING, |c| {
        let target_feet = c.feet_position();
        let distance = (0..3)
            .map(|i| (target_feet[i] - feet[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        choose_potion(
            distance,
            c.health(),
            |kind| c.player.effects.has(kind),
            rand::random::<f32>(),
        )
    });
    // Direction horizontale du lancer, celle de la vitesse demandée par l'IA.
    let horizontal = velocity[0].hypot(velocity[2]).max(1e-6);
    let (ux, uz) = (velocity[0] / horizontal, velocity[2] / horizontal);
    let at = |forward: f32, up: f32| [feet[0] + ux * forward, feet[1] + up, feet[2] + uz * forward];
    // shortcut: visée de l'IA (droite et compensée de la chute) ; celle de BDS lève le tir de 3 à 19° selon la distance, formule non retrouvée ; à reprendre avec plus de lancers relevés.
    let mut thrown = Projectile::from_mob(
        ProjectileKind::SplashPotion,
        at(1.15, 1.42),
        velocity,
        shooter,
        dimension,
    );
    thrown.potion = potion;
    projectiles.launch(thrown);
    shot_sounds(
        "minecraft:splash_potion",
        at(0.15, 1.54),
        witch.kind.actor_type(),
        feet,
    )
}

/// Potion choisie dans l'ordre du `minecraft:shooter` de `witch.json` (les branches des raiders, soin et
/// régénération d'un allié, ne visent jamais un joueur). `roll` : tirage dans `[0, 1)` pour la Faiblesse.
fn choose_potion(distance: f32, health: f32, has: impl Fn(EffectKind) -> bool, roll: f32) -> u16 {
    if distance >= 8.0 && !has(EffectKind::Slowness) {
        POTION_SLOWNESS
    } else if health >= 8.0 && !has(EffectKind::Poison) {
        POTION_POISON
    } else if distance <= 3.0 && !has(EffectKind::Weakness) && roll < 0.25 {
        POTION_WEAKNESS
    } else {
        POTION_HARMING
    }
}

/// Les trois sons d'un tir, dans l'ordre de BDS : `disappeared` au type du projectile en `start`, puis
/// `undefined` sans type et le son du tireur à 0,95 bloc au-dessus de ses pieds.
fn shot_sounds(
    projectile_type: &'static str,
    start: [f32; 3],
    shooter_type: &'static str,
    feet: [f32; 3],
) -> Vec<Vec<u8>> {
    shot_sounds_at(
        projectile_type,
        start,
        shooter_type,
        [feet[0], feet[1] + 0.95, feet[2]],
    )
}

/// Flame cloud of the perched dragon `dragon` at `at` (`SittingFlaming`, harming potion, the dragon spared).
pub fn dragon_flame(
    projectiles: &mut ProjectileManager,
    dragon: u64,
    at: [f64; 3],
    dimension: i32,
) {
    use crate::projectile::cloud;
    let effects = crate::player::items::potion_effects(u32::from(cloud::DRAGON_BREATH_POTION));
    projectiles.spawn_cloud(cloud::EffectCloud::new(
        at,
        dimension,
        Some(dragon),
        cloud::DRAGON_FLAME,
        cloud::DRAGON_BREATH_POTION,
        effects,
    ));
}

/// Ender dragon shot sounds, measured on BDS 1.26.70.3 (`dragon/vol`): `disappeared` 0.5 blocks above the position
/// `origin` the dragon had at the start of the tick, the other two 2 blocks above it.
pub fn dragon_shot_sounds(origin: [f32; 3]) -> Vec<Vec<u8>> {
    shot_sounds_at(
        crate::projectile::DRAGON_FIREBALL,
        [origin[0], origin[1] + 0.5, origin[2]],
        "minecraft:ender_dragon",
        [origin[0], origin[1] + 2.0, origin[2]],
    )
}

/// [`shot_sounds`], les deux derniers sons en `at`.
fn shot_sounds_at(
    projectile_type: &'static str,
    start: [f32; 3],
    shooter_type: &'static str,
    at: [f32; 3],
) -> Vec<Vec<u8>> {
    let sound = match shooter_type {
        "minecraft:skeleton" | "minecraft:stray" | "minecraft:bogged" => LevelSoundEvent::BOW,
        "minecraft:witch" => LevelSoundEvent::THROW,
        _ => LevelSoundEvent::SHOOT,
    };
    vec![
        LevelSoundEvent::actor_sound(
            LevelSoundEvent::DISAPPEARED,
            start,
            projectile_type,
            -1,
            false,
        )
        .encode(),
        LevelSoundEvent::world_sound(LevelSoundEvent::UNDEFINED, at).encode(),
        LevelSoundEvent::actor_sound(sound, at, shooter_type, -1, false).encode(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn witch_picks_potions_in_the_order_seen_on_bds() {
        let none = |_| false;
        // Joueur en pleine vie à 4 blocs : poison ; empoisonné : dégâts ; repoussé à 8 blocs : lenteur.
        assert_eq!(choose_potion(4.3, 20.0, none, 0.9), POTION_POISON);
        let poisoned = |k| k == EffectKind::Poison;
        assert_eq!(choose_potion(6.2, 20.0, poisoned, 0.9), POTION_HARMING);
        assert_eq!(choose_potion(8.1, 20.0, poisoned, 0.9), POTION_SLOWNESS);
        let both = |k| matches!(k, EffectKind::Poison | EffectKind::Slowness);
        assert_eq!(choose_potion(8.1, 20.0, both, 0.9), POTION_HARMING);
        // Faiblesse une fois sur quatre au contact.
        assert_eq!(choose_potion(2.0, 5.0, none, 0.1), POTION_WEAKNESS);
        assert_eq!(choose_potion(2.0, 5.0, none, 0.5), POTION_HARMING);
    }
}
