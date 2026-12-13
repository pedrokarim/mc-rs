//! Rassemblement des villageois (`minecraft:behavior.mingle` de `villager_v2.json` : `duration` 30,
//! `cooldown_time` 10, `mingle_distance` 2, partenaire `minecraft:villager_v2`).
//!
//! Relevé sur BDS 1.26.70.3 (`cx-mingle` : quatre villageois, quatre lits et une cloche, heure 9000 figée) :
//! les villageois ne restent pas à la cloche. Ils se mettent par deux, à 1,8 bloc l'un de l'autre et à 4
//! à 7 blocs de la cloche, et se regardent (écart de lacet de 0 à 4°). Le partenaire n'est pas le plus
//! proche : un villageois est allé retrouver un habitant à 17 blocs en passant devant deux autres. Arrêts
//! auprès du partenaire : 29,3, 34,4 et 34,6 s, puis promenade, et nouvelle paire environ 18 s après la
//! séparation.

use std::collections::BTreeMap;

use rand::seq::SliceRandom;

use super::{Activity, Outcome};
use crate::mob_entities::{MobEntityManager, MobKind};

/// Durée de la conversation, comptée depuis l'arrivée auprès du partenaire (`duration`, ticks de jeu).
const DURATION: u64 = 600;
/// Répit avant de chercher un autre partenaire (`cooldown_time`, ticks de jeu).
const COOLDOWN: u64 = 200;
/// Distance horizontale (carrée) à laquelle les deux partenaires s'arrêtent (`mingle_distance`).
pub(super) const REACH_SQ: f64 = 2.0 * 2.0;

/// État du rassemblement d'un villageois.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Mingle {
    /// Cherche un partenaire, et marche vers la cloche en attendant.
    #[default]
    Free,
    /// Marche vers le partenaire ou parle avec lui depuis le tick `met`.
    Partner {
        id: u64,
        at: [f64; 3],
        met: Option<u64>,
    },
    /// Répit : aucune cible, le villageois se promène.
    Cooldown { until: u64 },
}

struct Snapshot {
    gathering: bool,
    bell: Option<[i32; 3]>,
    pos: [f64; 3],
    state: Mingle,
}

fn horizontal_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)
}

/// Fait avancer les paires d'un tick de jeu, puis forme les nouvelles : partenaires tirés au hasard parmi les
/// villageois libres de la même cloche.
pub(super) fn update(mobs: &mut MobEntityManager, residents: &[(u64, Outcome)], tick: u64) {
    let mut snapshots = BTreeMap::new();
    for (id, _) in residents {
        let Some(mob) = mobs.get(*id) else { continue };
        let Some(data) = mob.state.villager.as_ref() else {
            continue;
        };
        let pos = mob.base.position.map(f64::from);
        snapshots.insert(
            *id,
            Snapshot {
                gathering: data.life.activity == Activity::Gather
                    && data.life.sleeping.is_none()
                    && !mob.baby,
                bell: data.bell,
                pos,
                state: data.life.mingle,
            },
        );
    }

    let mut next: BTreeMap<u64, Mingle> = BTreeMap::new();
    for (&id, me) in &snapshots {
        let state = if !me.gathering {
            Mingle::Free
        } else {
            match me.state {
                Mingle::Cooldown { until } if tick >= until => Mingle::Free,
                Mingle::Partner { id: other, met, .. } => {
                    let partner = snapshots.get(&other).filter(|p| {
                        p.gathering
                            && matches!(p.state, Mingle::Partner { id: back, .. } if back == id)
                    });
                    match partner {
                        Some(p) if met.is_none_or(|start| tick < start + DURATION) => {
                            let met = met.or_else(|| {
                                (horizontal_sq(me.pos, p.pos) <= REACH_SQ).then_some(tick)
                            });
                            Mingle::Partner {
                                id: other,
                                at: p.pos,
                                met,
                            }
                        }
                        _ => Mingle::Cooldown {
                            until: tick + COOLDOWN,
                        },
                    }
                }
                state => state,
            }
        };
        next.insert(id, state);
    }

    // Le partenaire d'un villageois en répit passe aussi en répit au même tick.
    let cooled: Vec<u64> = next
        .iter()
        .filter(|(_, s)| matches!(s, Mingle::Cooldown { .. }))
        .map(|(&id, _)| id)
        .collect();
    for id in cooled {
        if let Some(Mingle::Partner { id: other, .. }) = snapshots.get(&id).map(|s| s.state) {
            if let Some(state @ Mingle::Partner { .. }) = next.get_mut(&other) {
                *state = Mingle::Cooldown {
                    until: tick + COOLDOWN,
                };
            }
        }
    }

    let mut free: BTreeMap<[i32; 3], Vec<u64>> = BTreeMap::new();
    for (&id, state) in &next {
        let me = &snapshots[&id];
        if let (true, Some(bell), Mingle::Free) = (me.gathering, me.bell, state) {
            free.entry(bell).or_default().push(id);
        }
    }
    let mut rng = rand::thread_rng();
    for (_, mut group) in free {
        group.shuffle(&mut rng);
        for &[a, b] in group.as_chunks::<2>().0 {
            next.insert(
                a,
                Mingle::Partner {
                    id: b,
                    at: snapshots[&b].pos,
                    met: None,
                },
            );
            next.insert(
                b,
                Mingle::Partner {
                    id: a,
                    at: snapshots[&a].pos,
                    met: None,
                },
            );
        }
    }

    for (id, state) in next {
        if let Some(data) = mobs
            .get_mut(id)
            .filter(|mob| mob.kind == MobKind::Villager)
            .and_then(|mob| mob.state.villager.as_mut())
        {
            data.life.mingle = state;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn villager(mobs: &mut MobEntityManager, x: f32, bell: [i32; 3]) -> u64 {
        let mob = mobs.spawn(MobKind::Villager, [x, -60.0, 0.5]);
        let id = mob.base.entity_runtime_id;
        let data = mobs.get_mut(id).unwrap().state.villager.as_mut().unwrap();
        data.bell = Some(bell);
        data.life.activity = Activity::Gather;
        id
    }

    fn state(mobs: &MobEntityManager, id: u64) -> Mingle {
        mobs.get(id)
            .unwrap()
            .state
            .villager
            .as_ref()
            .unwrap()
            .life
            .mingle
    }

    fn tick(mobs: &mut MobEntityManager, ids: &[u64], tick: u64) {
        let residents: Vec<(u64, Outcome)> =
            ids.iter().map(|&id| (id, Outcome::default())).collect();
        update(mobs, &residents, tick);
    }

    /// Paire de la même cloche, conversation de 30 s depuis la rencontre, puis 10 s de répit pour les deux.
    #[test]
    fn pairs_talk_for_thirty_seconds_then_rest() {
        let mut mobs = MobEntityManager::new();
        let bell = [0, -60, 0];
        let a = villager(&mut mobs, 0.5, bell);
        let b = villager(&mut mobs, 12.5, bell);
        let other_village = villager(&mut mobs, 3.5, [40, -60, 0]);
        let ids = [a, b, other_village];
        tick(&mut mobs, &ids, 1);
        assert!(matches!(state(&mobs, a), Mingle::Partner { id, met: None, .. } if id == b));
        assert!(matches!(state(&mobs, b), Mingle::Partner { id, met: None, .. } if id == a));
        assert_eq!(state(&mobs, other_village), Mingle::Free);

        mobs.get_mut(b).unwrap().base.position = [2.0, -60.0, 0.5];
        tick(&mut mobs, &ids, 2);
        assert!(matches!(
            state(&mobs, a),
            Mingle::Partner { met: Some(2), .. }
        ));
        tick(&mut mobs, &ids, 2 + DURATION - 1);
        assert!(matches!(state(&mobs, a), Mingle::Partner { .. }));
        tick(&mut mobs, &ids, 2 + DURATION);
        let rest = Mingle::Cooldown {
            until: 2 + DURATION + COOLDOWN,
        };
        assert_eq!(state(&mobs, a), rest);
        assert_eq!(state(&mobs, b), rest);
        tick(&mut mobs, &ids, 2 + DURATION + COOLDOWN);
        assert!(matches!(state(&mobs, a), Mingle::Partner { id, .. } if id == b));

        // Fin du rassemblement : plus de partenaire.
        mobs.get_mut(a)
            .unwrap()
            .state
            .villager
            .as_mut()
            .unwrap()
            .life
            .activity = Activity::Work;
        tick(&mut mobs, &ids, 2 + DURATION + COOLDOWN + 1);
        assert_eq!(state(&mobs, a), Mingle::Free);
        assert!(matches!(state(&mobs, b), Mingle::Cooldown { .. }));
    }
}
