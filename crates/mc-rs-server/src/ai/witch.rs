//! Visée de la potion de la sorcière, relevée sur BDS 1.26.70.3 (`mobs-restes/sorciere-angle-*`, joueur à 2,3 à
//! 7,3 blocs, première potion de chaque sorcière).
//!
//! La potion part à 0,75 bloc par tick (`power` de son `minecraft:shooter`) sur la trajectoire balistique basse qui
//! atteint, sans frottement de l'air et avec une gravité de 0,05, un point 0,568 bloc sous son point de départ, à la
//! distance horizontale qui sépare le centre de la sorcière de celui du joueur. Les angles de BDS (−8,4°, −1,5°,
//! 7,4°, 11,2° et 14,9° de 2,3 à 7,3 blocs) sont retrouvés à 0,2° près.

/// Gravité supposée par la visée (`gravity` de `splash_potion.json`).
const AIM_GRAVITY: f32 = 0.05;
/// Point visé, sous le point de départ de la potion (ajusté sur les angles relevés).
const AIM_DROP: f32 = 0.568;

/// Vitesse de départ de la potion lancée par une sorcière en `feet` sur un joueur en `target` (pieds).
// shortcut: un joueur à 1,3 bloc donne −23,0° chez BDS, à 0,718 bloc par tick, contre −21,2° à 0,75 ici, et la
// hauteur du joueur n'a pas varié dans les relevés ; à reprendre avec des tirs sur un joueur tout proche ou surélevé.
pub fn potion_velocity(feet: [f32; 3], target: [f32; 3], speed: f32) -> [f32; 3] {
    let (dx, dz) = (target[0] - feet[0], target[2] - feet[2]);
    let x = dx.hypot(dz).max(0.001);
    let y = target[1] - feet[1] - AIM_DROP;
    let v2 = speed * speed;
    let disc = v2 * v2 - AIM_GRAVITY * (AIM_GRAVITY * x * x + 2.0 * y * v2);
    // Hors de portée : l'angle de plus longue portée (45°).
    let tan = if disc >= 0.0 {
        (v2 - disc.sqrt()) / (AIM_GRAVITY * x)
    } else {
        1.0
    };
    let cos = 1.0 / (1.0 + tan * tan).sqrt();
    let horizontal = speed * cos;
    [dx / x * horizontal, horizontal * tan, dz / x * horizontal]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn potion_angles_follow_bds() {
        // (distance horizontale, angle relevé sur BDS)
        for (distance, bds) in [
            (2.271, -8.37),
            (3.271, -1.52),
            (5.271, 7.44),
            (6.271, 11.22),
            (7.271, 14.91),
        ] {
            let v = potion_velocity([distance, 200.0, 0.5], [0.0, 200.0, 0.5], 0.75);
            let angle = v[1].atan2(v[0].hypot(v[2])).to_degrees();
            assert!(
                (angle - bds).abs() < 0.25,
                "{distance} : {angle} contre {bds}"
            );
            assert!(v[0] < 0.0);
            assert!((v.iter().map(|c| c * c).sum::<f32>().sqrt() - 0.75).abs() < 1e-4);
        }
    }
}
