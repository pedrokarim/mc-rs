//! Vagues d'un raid : nombre, composition et titre de la barre pendant le combat.

use crate::mob_entities::MobKind;

/// Membre d'une vague : son espèce et, pour un ravageur, l'illageois qui le monte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    pub kind: MobKind,
    pub rider: Option<MobKind>,
}

/// Distance du point d'apparition d'une vague au centre du village, en blocs : de 40,8 à 63,8 sur 25 vagues relevées
/// sur BDS 1.26.70.3 (village d'un lit, bornes de 64 sur 64), dans toutes les directions.
// shortcut: loi supposée uniforme entre 40 et 64 blocs ; à revoir si un village plus grand donne d'autres distances.
pub const SPAWN_DISTANCE: std::ops::Range<f32> = 40.0..64.0;
/// Écart des pillards autour du point d'apparition, en blocs sur chaque axe : de -4 à 4 (25 vagues relevées), le cor
/// sonnant au point d'apparition.
pub const SPAWN_SPREAD: i32 = 4;

/// Espèces qui marchent vers le village pendant un raid (`move_to_village` de `minecraft:raid_configuration`).
pub fn marches_to_village(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Pillager
            | MobKind::Vindicator
            | MobKind::Evoker
            | MobKind::Witch
            | MobKind::Ravager
    )
}

/// Multiplicateur de vitesse de `move_to_village` (pillard, vindicateur, ravageur 1 ; évocateur 0,7 ; sorcière 1,2).
pub fn march_speed(kind: MobKind) -> f32 {
    match kind {
        MobKind::Evoker => 0.7,
        MobKind::Witch => 1.2,
        _ => 1.0,
    }
}

/// Nombre de vagues selon la difficulté (1 facile, 2 normal, 3 difficile).
pub fn total_waves(difficulty: i32) -> u32 {
    match difficulty {
        1 => 3,
        3 => 7,
        _ => 5,
    }
}

/// Titre de la barre pendant le combat. Relevé sur BDS 1.26.70.3 en tuant une vague un pillard à la fois : « raid.name »
/// jusqu'à trois pillards en vie, puis « %raid.progress 2 », « %raid.progress 1 » et « %raid.progress 0 ».
pub fn fighting_title(alive: usize) -> String {
    if alive <= 2 {
        format!("%raid.name - %raid.progress {alive}")
    } else {
        "raid.name".into()
    }
}

/// Groupe d'une vague : espèce, nombre, et l'illageois qui monte chacun (ravageur).
type Group = (MobKind, u32, Option<MobKind>);

use MobKind::{Evoker as E, Pillager as P, Ravager as R, Vindicator as V, Witch as W};

/// Vagues relevées sur BDS 1.26.70.3 (suites d'échantillons : cinq raids en normal, trois en facile, un en
/// difficile), identiques d'un raid à l'autre. Le facile joue les trois premières, le normal les cinq premières. Un
/// ravageur monté porte son cavalier dès l'apparition (`spawn_for_raid_with_pillager_rider`, `..._evoker_rider`).
const WAVES: [&[Group]; 7] = [
    &[(P, 4, None)],
    &[(P, 3, None), (V, 2, None)],
    &[(P, 3, None), (R, 1, None)],
    &[(W, 3, None), (P, 3, None)],
    &[(V, 4, None), (E, 1, None), (R, 1, None), (R, 1, Some(P))],
    &[(P, 5, None), (V, 2, None), (E, 1, None)],
    &[
        (V, 6, None),
        (W, 1, None),
        (E, 2, None),
        (R, 1, Some(P)),
        (R, 1, Some(E)),
    ],
];

/// Composition de la vague `wave` (à partir de 0).
pub fn composition(wave: u32) -> Vec<Member> {
    WAVES
        .get(wave as usize)
        .into_iter()
        .flat_map(|groups| groups.iter())
        .flat_map(|&(kind, count, rider)| (0..count).map(move |_| Member { kind, rider }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_waves_match_bds() {
        assert_eq!(composition(0).len(), 4);
        let fifth = composition(4);
        assert_eq!(fifth.len(), 7);
        assert_eq!(fifth.iter().filter(|m| m.rider == Some(P)).count(), 1);
        let seventh = composition(6);
        assert_eq!(seventh.len(), 11);
        assert_eq!(seventh.iter().filter(|m| m.rider.is_some()).count(), 2);
        assert!(composition(7).is_empty());
    }

    #[test]
    fn progress_title_from_two_raiders() {
        assert_eq!(fighting_title(3), "raid.name");
        assert_eq!(fighting_title(2), "%raid.name - %raid.progress 2");
    }
}
