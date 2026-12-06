//! Les mobs qui se chevauchent se poussent (`minecraft:pushable`), comme `LivingEntity.pushEntities` de
//! Java, que BDS 1.26.66.1 suit au chiffre près.
//!
//! Relevé (`push1.json`, monde plat, mobs invoqués à quelques centimètres l'un de l'autre, positions lues
//! dans les MoveActorDelta) : deux vaches à 0,2 bloc s'écartent de 0,045, 0,078, 0,109, 0,142 puis
//! 0,173 bloc par tick, deux cochons à 0,1 bloc de 0,032, deux moutons à 0,8 bloc de 0,089. Pour une
//! distance `d` (le plus grand écart sur x ou z), chaque mob reçoit deux fois (il pousse l'autre, l'autre
//! le pousse) `0,05 × écart / √d`, écart ramené à √d au plus, puis le frottement du sol (0,546) ; la
//! poussée tient tant que les boîtes se chevauchent. Le dernier tick poussé situe le seuil entre 0,948 et
//! 0,978 bloc pour deux boîtes de 0,9 : la somme des demi-largeurs plus [`PUSH_MARGIN`].
//!
//! shortcut: le joueur ne pousse ni n'est poussé par les mobs (poussée calculée par le client), à relever
//! sur BDS avec un joueur immobile au milieu d'un troupeau.

use std::collections::HashMap;

use crate::mob_entities::{AiProfile, MobEntityManager, MobKind};

/// Marge ajoutée à la somme des demi-largeurs (BDS : seuil entre 0,948 et 0,978 pour 0,9).
const PUSH_MARGIN: f32 = 0.05;
/// Poussée par contact (Java `push` : 0,05).
const PUSH_FACTOR: f32 = 0.05;
/// Taille des cases de la grille de recherche (blocs) : plus large que deux demi-largeurs de mob courant.
const CELL: f32 = 2.0;

/// Le mob pousse-t-il et se laisse-t-il pousser ? Les objets (bateaux, wagonnets, supports d'armure)
/// ont leur propre physique, et le vex traverse tout (`has_collision` faux dans `vex.json`).
fn pushable(kind: MobKind) -> bool {
    !matches!(kind.ai_profile(), AiProfile::Inert) && kind != MobKind::Vex
}

/// Poussée reçue par `a` de la part de `b` (pieds), Java `Entity.push`.
fn push_between(a: [f32; 3], b: [f32; 3]) -> Option<(f32, f32)> {
    let (mut dx, mut dz) = (b[0] - a[0], b[2] - a[2]);
    let d = dx.abs().max(dz.abs());
    if d < 0.01 {
        return None;
    }
    let d = d.sqrt();
    dx /= d;
    dz /= d;
    let f = (1.0 / d).min(1.0);
    Some((-dx * f * PUSH_FACTOR, -dz * f * PUSH_FACTOR))
}

impl MobEntityManager {
    /// Poussées entre les mobs de `dimension`, ajoutées à leur vitesse après le déplacement du tick.
    pub(crate) fn push_entities(&mut self, dimension: i32) {
        struct Body {
            id: u64,
            pos: [f32; 3],
            half: f32,
            height: f32,
        }
        let bodies: Vec<Body> = self
            .all()
            .filter(|m| m.base.dimension == dimension && pushable(m.kind) && m.health() > 0.0)
            // Un passager suit sa monture : il ne pousse pas et n'est pas poussé (Java `isPassenger`).
            .filter(|m| !m.state.player_controlled && m.state.vehicle.is_none())
            .map(|m| {
                let (width, height) = m.box_size();
                Body {
                    id: m.base.entity_runtime_id,
                    pos: m.base.position,
                    half: width / 2.0,
                    height,
                }
            })
            .collect();
        if bodies.len() < 2 {
            return;
        }
        let cell = |p: [f32; 3]| ((p[0] / CELL).floor() as i32, (p[2] / CELL).floor() as i32);
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, b) in bodies.iter().enumerate() {
            grid.entry(cell(b.pos)).or_default().push(i);
        }
        let mut pushes: HashMap<u64, (f32, f32)> = HashMap::new();
        for (i, a) in bodies.iter().enumerate() {
            let (cx, cz) = cell(a.pos);
            for gx in cx - 1..=cx + 1 {
                for gz in cz - 1..=cz + 1 {
                    for &j in grid.get(&(gx, gz)).map_or(&[][..], |v| v.as_slice()) {
                        let b = &bodies[j];
                        let reach = a.half + b.half + PUSH_MARGIN;
                        if j == i
                            || (a.pos[0] - b.pos[0]).abs() >= reach
                            || (a.pos[2] - b.pos[2]).abs() >= reach
                            || a.pos[1] >= b.pos[1] + b.height
                            || b.pos[1] >= a.pos[1] + a.height
                        {
                            continue;
                        }
                        // `a` pousse `b` et recule d'autant ; le tour de `b` fera la même chose.
                        let Some((px, pz)) = push_between(a.pos, b.pos) else {
                            continue;
                        };
                        let pa = pushes.entry(a.id).or_default();
                        pa.0 += px;
                        pa.1 += pz;
                        let pb = pushes.entry(b.id).or_default();
                        pb.0 -= px;
                        pb.1 -= pz;
                    }
                }
            }
        }
        for (id, (px, pz)) in pushes {
            if let Some(mob) = self.get_mut(id) {
                mob.base.velocity[0] += px;
                mob.base.velocity[2] += pz;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deux vaches invoquées à 0,2 bloc : écart par tick relevé sur BDS 1.26.66.1.
    #[test]
    fn two_cows_part_like_on_bds() {
        let mut mobs = MobEntityManager::new();
        let a = mobs
            .spawn(MobKind::Cow, [0.5, -60.0, 0.5])
            .base
            .entity_runtime_id;
        let b = mobs
            .spawn(MobKind::Cow, [0.7, -60.0, 0.5])
            .base
            .entity_runtime_id;
        // Vaches immobiles : pas d'IA, seulement la physique et la poussée.
        for id in [a, b] {
            mobs.get_mut(id).unwrap().base.on_ground = true;
        }
        mobs.push_entities(0);
        let bds = [0.745, 0.823, 0.932, 1.074, 1.247];
        for expected in bds {
            for id in [a, b] {
                let mob = mobs.get_mut(id).unwrap();
                let v = mob.base.velocity;
                mob.base.position[0] += v[0];
                mob.base.position[2] += v[2];
                mob.base.velocity[0] *= 0.546;
                mob.base.velocity[2] *= 0.546;
            }
            let x = mobs.get(b).unwrap().base.position[0];
            assert!((x - expected).abs() < 0.002, "{x} au lieu de {expected}");
            let xa = mobs.get(a).unwrap().base.position[0];
            assert!((xa + x - 1.2).abs() < 1e-4);
            mobs.push_entities(0);
        }
    }

    #[test]
    fn close_pigs_and_sheep_get_the_bds_first_push() {
        // Cochons à 0,1 bloc : 0,032 chacun ; moutons à 0,8 : 0,089 (deux poussées par tick).
        let (px, _) = push_between([0.0; 3], [0.1, 0.0, 0.0]).unwrap();
        assert!((2.0 * px + 0.0316).abs() < 5e-4);
        let (px, _) = push_between([0.0; 3], [0.8, 0.0, 0.0]).unwrap();
        assert!((2.0 * px + 0.0894).abs() < 5e-4);
    }
}
