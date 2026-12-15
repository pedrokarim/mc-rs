//! Rassemblement des villageois (`minecraft:behavior.mingle` de `villager_v2.json` : `duration` 30,
//! `cooldown_time` 10, `mingle_distance` 2, partenaire `minecraft:villager_v2`).
//!
//! Relevé sur BDS 1.26.70.3 (`cx-mingle`, puis des scénarios à deux, quatre et six villageois, lits à l'écart de
//! la cloche) : un villageois du village marche vers la cloche et coupe sa marche à 7 blocs de son centre (il
//! glisse jusqu'à 6,7 à 6,8 blocs, 21 arrêts relevés). Il y attend un partenaire. Un villageois qui attend
//! prend le plus proche des autres qui attendent, marche jusqu'à 2 blocs de lui (il s'arrête à 1,74 à 1,87 bloc)
//! pendant que l'autre reste sur place et se tourne vers lui ; celui qui attendait le premier se déplace. Arrêts
//! auprès du partenaire : 29,3, 34,4 et 34,6 s, puis promenade, et retour à la cloche après le répit.

use std::collections::BTreeMap;

use super::{Activity, Outcome};
use crate::mob_entities::{MobEntityManager, MobKind};

/// Durée de la conversation, comptée depuis l'arrivée auprès du partenaire (`duration`, ticks de jeu).
const DURATION: u64 = 600;
/// Répit avant de chercher un autre partenaire (`cooldown_time`, ticks de jeu).
const COOLDOWN: u64 = 200;
/// Distance horizontale (carrée) à laquelle les deux partenaires s'arrêtent (`mingle_distance`).
pub(super) const REACH_SQ: f64 = 2.0 * 2.0;
/// Distance horizontale (carrée) au centre de la cloche sous laquelle le villageois est arrivé au rassemblement :
/// BDS coupe la marche à 7 blocs (relevé : dernier pas complet à 7,00, arrêt à 6,7 à 6,8 après la glissade).
const BELL_REACH_SQ: f64 = 7.0 * 7.0;

/// État du rassemblement d'un villageois.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Mingle {
    /// Marche vers la cloche.
    #[default]
    Free,
    /// Arrivé près de la cloche au tick `since`, attend un partenaire.
    Waiting { since: u64 },
    /// Partenaire choisi ; `walker` : ce villageois marche vers lui (l'autre reste sur place). Parle avec lui
    /// depuis le tick `met`.
    Partner {
        id: u64,
        at: [f64; 3],
        met: Option<u64>,
        walker: bool,
    },
    /// Répit : aucune cible, le villageois se promène.
    Cooldown { until: u64 },
}

/// Le villageois est à moins de 7 blocs (horizontaux) du centre de la cloche.
pub(super) fn at_bell(pos: [f64; 3], bell: [i32; 3]) -> bool {
    let centre = [f64::from(bell[0]) + 0.5, 0.0, f64::from(bell[2]) + 0.5];
    horizontal_sq(pos, centre) <= BELL_REACH_SQ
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

/// Fait avancer les paires d'un tick de jeu, puis forme les nouvelles : chaque villageois qui attend à la cloche,
/// du plus ancien au plus récent, prend le plus proche des autres qui attendent à la même cloche.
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
        let arrival = |since: Option<u64>| match me.bell {
            Some(bell) if at_bell(me.pos, bell) => Mingle::Waiting {
                since: since.unwrap_or(tick),
            },
            _ => Mingle::Free,
        };
        let state = if !me.gathering {
            Mingle::Free
        } else {
            match me.state {
                Mingle::Cooldown { until } if tick >= until => arrival(None),
                Mingle::Free => arrival(None),
                Mingle::Waiting { since } => arrival(Some(since)),
                Mingle::Partner {
                    id: other,
                    met,
                    walker,
                    ..
                } => {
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
                                walker,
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

    let mut waiting: BTreeMap<[i32; 3], Vec<(u64, u64)>> = BTreeMap::new();
    for (&id, state) in &next {
        if let (Some(bell), Mingle::Waiting { since }) = (snapshots[&id].bell, state) {
            waiting.entry(bell).or_default().push((*since, id));
        }
    }
    for (_, mut group) in waiting {
        group.sort_unstable();
        let mut taken = vec![false; group.len()];
        for i in 0..group.len() {
            if taken[i] {
                continue;
            }
            let me = group[i].1;
            let pos = snapshots[&me].pos;
            let partner = (0..group.len())
                .filter(|&j| j != i && !taken[j])
                .min_by(|&a, &b| {
                    let d = |j: usize| horizontal_sq(pos, snapshots[&group[j].1].pos);
                    d(a).total_cmp(&d(b))
                });
            let Some(j) = partner else { continue };
            taken[i] = true;
            taken[j] = true;
            let other = group[j].1;
            next.insert(
                me,
                Mingle::Partner {
                    id: other,
                    at: snapshots[&other].pos,
                    met: None,
                    walker: true,
                },
            );
            next.insert(
                other,
                Mingle::Partner {
                    id: me,
                    at: pos,
                    met: None,
                    walker: false,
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

    fn set_x(mobs: &mut MobEntityManager, id: u64, x: f32) {
        mobs.get_mut(id).unwrap().base.position = [x, -60.0, 0.5];
    }

    /// Arrivée à 7 blocs de la cloche, partenaire le plus proche pris par celui qui attendait le premier, qui
    /// marche seul ; conversation de 30 s depuis la rencontre, puis 10 s de répit pour les deux.
    #[test]
    fn first_waiting_walks_to_nearest_then_both_rest() {
        let mut mobs = MobEntityManager::new();
        let bell = [0, -60, 0];
        let a = villager(&mut mobs, 0.5, bell);
        let b = villager(&mut mobs, 12.5, bell);
        let c = villager(&mut mobs, -12.5, bell);
        let other_village = villager(&mut mobs, 3.5, [40, -60, 0]);
        let ids = [a, b, c, other_village];
        tick(&mut mobs, &ids, 1);
        assert_eq!(state(&mobs, a), Mingle::Waiting { since: 1 });
        assert_eq!(state(&mobs, b), Mingle::Free);
        // Le villageois d'une autre cloche, à 36 blocs de la sienne, y marche ; il n'est jamais pris ici.
        assert_eq!(state(&mobs, other_village), Mingle::Free);

        // b à 6,9 blocs du centre de la cloche, c à 6 : a prend c, le plus proche, et marche vers lui.
        set_x(&mut mobs, b, 7.4);
        set_x(&mut mobs, c, -5.5);
        tick(&mut mobs, &ids, 2);
        assert!(matches!(
            state(&mobs, a),
            Mingle::Partner { id, met: None, walker: true, .. } if id == c
        ));
        assert!(matches!(
            state(&mobs, c),
            Mingle::Partner { id, met: None, walker: false, .. } if id == a
        ));
        assert_eq!(state(&mobs, b), Mingle::Waiting { since: 2 });

        set_x(&mut mobs, a, -3.6);
        tick(&mut mobs, &ids, 3);
        assert!(matches!(
            state(&mobs, a),
            Mingle::Partner { met: Some(3), .. }
        ));
        tick(&mut mobs, &ids, 3 + DURATION - 1);
        assert!(matches!(state(&mobs, c), Mingle::Partner { .. }));
        tick(&mut mobs, &ids, 3 + DURATION);
        let rest = Mingle::Cooldown {
            until: 3 + DURATION + COOLDOWN,
        };
        assert_eq!(state(&mobs, a), rest);
        assert_eq!(state(&mobs, c), rest);
        // b, seul à attendre, reste sans partenaire.
        assert_eq!(state(&mobs, b), Mingle::Waiting { since: 2 });
        tick(&mut mobs, &ids, 3 + DURATION + COOLDOWN);
        assert!(matches!(
            state(&mobs, b),
            Mingle::Partner { walker: true, .. }
        ));

        // Fin du rassemblement : plus de partenaire.
        mobs.get_mut(b)
            .unwrap()
            .state
            .villager
            .as_mut()
            .unwrap()
            .life
            .activity = Activity::Work;
        tick(&mut mobs, &ids, 3 + DURATION + COOLDOWN + 1);
        assert_eq!(state(&mobs, b), Mingle::Free);
    }
}
