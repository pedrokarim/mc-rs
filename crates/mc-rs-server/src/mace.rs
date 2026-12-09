//! Masse (`minecraft:mace`) : coup écrasant, Densité, Brèche et Charge venteuse.
//!
//! Tout est relevé sur BDS 1.26.66.1 avec l'étape `fall` de `scripts/dev/bds_capture/scenario.go` : le bot
//! tombe et frappe en pleine chute une cible posée sur un pilier, à la hauteur qu'il atteint au tick voulu.
//! Séries `cx-mace-damage`, `density`, `enchant`, `knockback` et `wind` (décembre 2026).

/// Dégâts de base : un coup au sol retire 6 points à un golem de fer.
pub const ATTACK_POINTS: f32 = 6.0;
/// Usure d'un coup, écrasant ou non.
pub const ATTACK_WEAR: u32 = 1;
/// Chute au-delà de laquelle le coup est écrasant : 2,69 blocs écrasent, 0,77 donnent un coup critique simple.
pub const SMASH_MIN_FALL: f32 = 1.5;
/// Au-delà de cette chute, le son est `mace.heavy_smash_ground` (4,84 blocs : son léger, 5,69 : lourd).
const HEAVY_SMASH_FALL: f32 = 5.0;
/// Brèche : la part des dégâts retenue par l'armure baisse de 0,15 par niveau (coup au sol sur un zombie
/// en diamant : 1,56, 2,46, 3,36, 4,26 puis 5,16 points du niveau 0 au niveau 4).
const BREACH_PER_LEVEL: f32 = 0.15;
/// Recul des voisins : un zombie décalé de (2,6 ; 2,6) bouge, un autre à 3,55 blocs sur un seul axe non.
/// BDS prend donc un cube de 3,5 blocs autour de la cible, sans tester la distance.
const KNOCKBACK_RANGE: f32 = 3.5;
/// Vitesse verticale des voisins, la même à toutes les distances et à toutes les hauteurs de chute.
const KNOCKBACK_VERTICAL: f32 = 0.5216;
/// Rayon de la rafale de Charge venteuse sur les entités proches : la poussée s'annule à 6,32 blocs des
/// pieds (`cx-mace-wind4`, douze zombies hors de portée du recul de la masse, écart moyen 1,4 %).
pub const WIND_BURST_RADIUS: f32 = 3.16;
/// Donnée du LevelEvent `ParticlesWindExplosion` de la rafale, la même à chaque niveau.
pub const WIND_BURST_PARTICLE_DATA: i32 = 3;

pub fn is_mace(name: Option<&str>) -> bool {
    name == Some("minecraft:mace")
}

pub fn can_smash(fall_distance: f32) -> bool {
    fall_distance > SMASH_MIN_FALL
}

/// Bonus du coup écrasant : 4 points par bloc de chute jusqu'à 3 blocs, 2 jusqu'à 8, puis 1. Relevé de
/// 1,59 à 20,28 blocs ; le coup reste critique (le tout × 1,5).
pub fn smash_bonus(fall: f32) -> f32 {
    if fall <= 3.0 {
        4.0 * fall
    } else if fall <= 8.0 {
        12.0 + 2.0 * (fall - 3.0)
    } else {
        22.0 + (fall - 8.0)
    }
}

/// Densité : partie entière d'un demi-point par niveau et par bloc de chute, ajoutée avant le critique
/// (niveaux 1 à 5 à 5,69 blocs : 2, 5, 8, 11 et 14 points). Sans effet sur un coup qui n'écrase pas.
pub fn density_bonus(level: u8, fall: f32) -> f32 {
    (0.5 * f32::from(level) * fall).floor()
}

/// Part de l'armure que Brèche retire de la réduction des dégâts.
pub fn breach(level: u8) -> f32 {
    BREACH_PER_LEVEL * f32::from(level)
}

/// Son du coup écrasant, joué à la position des yeux de l'attaquant.
pub fn smash_sound(target_on_ground: bool, fall: f32) -> &'static str {
    if !target_on_ground {
        // shortcut: son de Java (cible en l'air), jamais relevé sur BDS ; à mesurer avec une cible qui saute
        "mace.smash_air"
    } else if fall > HEAVY_SMASH_FALL {
        "mace.heavy_smash_ground"
    } else {
        "mace.smash_ground"
    }
}

/// Vitesse donnée à une entité proche de la cible d'un coup écrasant. `offset` : position de l'entité
/// moins celle de la cible. La poussée horizontale vaut 0,6 × (2,5 − distance) : au-delà de 2,5 blocs, BDS
/// attire l'entité vers la cible (huit zombies de 2 à 3,68 blocs, écart sous le millième).
pub fn neighbour_knockback(offset: [f32; 3], resistance: f32) -> Option<[f32; 3]> {
    if offset.iter().any(|axis| axis.abs() > KNOCKBACK_RANGE) {
        return None;
    }
    // shortcut: résistance au recul partielle non mesurée (le hoglin de cx-mace-knockback3 bougeait déjà),
    // appliquée comme Java ; à mesurer sur un mob immobile qui en a une
    let scale = 1.0 - resistance.clamp(0.0, 1.0);
    if scale <= 0.0 {
        return None;
    }
    let distance = offset.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
    let power = if distance > 1.0e-4 {
        0.6 * (2.5 - distance) / distance * scale
    } else {
        0.0
    };
    Some([
        offset[0] * power,
        KNOCKBACK_VERTICAL * scale,
        offset[2] * power,
    ])
}

/// Force de la Charge venteuse : vitesse verticale de l'attaquant, au centre de la rafale (BDS envoie 1,1,
/// 1,63 puis 2,06, quelle que soit la hauteur de la chute). Les entités proches reçoivent la même force,
/// atténuée par la distance (voir [`WIND_BURST_RADIUS`]).
pub fn wind_burst_launch(level: u8) -> f32 {
    // shortcut: au-delà du niveau 3 (hors survie), valeur du niveau 3 ; à mesurer si un plugin en donne
    match level {
        1 => 1.1,
        2 => 1.63,
        _ => 2.06,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dégâts relevés sur un golem de fer (`cx-mace-damage-v8`) : (6 + bonus) × 1,5. La chute est celle du
    /// tick où BDS traite le coup, parfois le tick suivant celui de l'envoi.
    #[test]
    fn smash_damage_matches_bds() {
        for (fall, damage) in [
            (1.5926, 18.5556),
            (2.1096, 21.6573),
            (2.6946, 25.1674),
            (3.3463, 28.0388),
            (4.0633, 30.19),
            (5.6884, 35.0652),
            (9.6671, 44.5006),
            (10.8065, 46.2098),
            (13.2512, 49.8767),
            (20.2791, 60.4186),
        ] {
            let total = (ATTACK_POINTS + smash_bonus(fall)) * 1.5;
            assert!(
                (total - damage).abs() < 2e-3,
                "{fall} : {total} au lieu de {damage}"
            );
        }
        assert!(!can_smash(0.7685));
        assert!(can_smash(2.6946));
    }

    #[test]
    fn density_matches_bds() {
        let at =
            |level, fall| (ATTACK_POINTS + smash_bonus(fall) + density_bonus(level, fall)) * 1.5;
        for (level, damage) in [
            (1, 38.0652),
            (2, 42.5652),
            (3, 47.0652),
            (4, 51.5652),
            (5, 56.0652),
        ] {
            assert!((at(level, 5.6884) - damage).abs() < 2e-3, "niveau {level}");
        }
        assert!((at(5, 10.8065) - 86.7098).abs() < 2e-3);
    }

    #[test]
    fn breach_matches_bds() {
        for (level, damage) in [(0, 1.56), (1, 2.46), (2, 3.36), (3, 4.26), (4, 5.16)] {
            let dealt = crate::armor::armor_reduction_with_breach(6.0, 20.0, 8.0, breach(level));
            assert!((dealt - damage).abs() < 1e-3, "niveau {level} : {dealt}");
        }
        // Coups écrasants : 28,0388 points avant l'armure, puis 25,1674 (chute d'un tick plus courte).
        for (hit, level, damage) in [
            (28.0388, 0, 13.4695),
            (28.0388, 1, 17.6753),
            (25.1674, 2, 18.9177),
        ] {
            let dealt = crate::armor::armor_reduction_with_breach(hit, 20.0, 8.0, breach(level));
            assert!((dealt - damage).abs() < 2e-3, "niveau {level} : {dealt}");
        }
    }

    #[test]
    fn smash_sound_follows_fall() {
        assert_eq!(smash_sound(true, 4.8445), "mace.smash_ground");
        assert_eq!(smash_sound(true, 5.6884), "mace.heavy_smash_ground");
    }

    /// Premier déplacement des zombies autour du golem (`cx-mace-knockback2` et `knockback3`).
    #[test]
    fn neighbour_knockback_matches_bds() {
        for (offset, moved) in [
            ([2.0, 0.0], [0.3, 0.0]),
            ([-3.0, 0.0], [0.3, 0.0]),
            ([0.0, 3.2], [0.0, -0.42]),
            ([-2.5, -1.5], [0.214, 0.128]),
            ([3.4, 0.4], [-0.55, -0.065]),
            ([1.5, 1.5], [0.161, 0.161]),
            ([2.6, 2.6], [-0.499, -0.499]),
        ] {
            let push = neighbour_knockback([offset[0], 0.0, offset[1]], 0.0).unwrap();
            assert!((push[0] - moved[0]).abs() < 2e-3, "{offset:?} : {push:?}");
            assert!((push[2] - moved[1]).abs() < 2e-3, "{offset:?} : {push:?}");
            assert_eq!(push[1], KNOCKBACK_VERTICAL);
        }
        assert!(neighbour_knockback([-3.55, 0.0, 0.0], 0.0).is_none());
        assert!(neighbour_knockback([0.0, 0.0, 3.9], 0.0).is_none());
        assert!(neighbour_knockback([2.0, 0.0, 0.0], 1.0).is_none());
    }

    #[test]
    fn wind_burst_launch_matches_bds() {
        assert_eq!(wind_burst_launch(1), 1.1);
        assert_eq!(wind_burst_launch(2), 1.63);
        assert_eq!(wind_burst_launch(3), 2.06);
    }
}
