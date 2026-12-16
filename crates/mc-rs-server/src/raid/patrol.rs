//! Patrouilles de pillards : filtres des conditions d'apparition déclenchées par un événement (règle
//! `minecraft:pillager_patrol`), appliqués par le spawner naturel (`crate::mob_spawner`).
//!
//! Relevé sur BDS 1.26.70.3 (suite `patrouilles-apparition`, condition « normal » copiée dans un pack avec un délai
//! de 2 s et une chance de 100) : une fois le délai écoulé, la patrouille naît sur un point de surface à 24 à
//! 48 blocs du joueur, tous ses membres au même endroit ; le premier est capitaine
//! (`minecraft:promote_to_patrol_captain`), les autres suiveurs. Deux conditions de même identifiant de délai
//! partagent le minuteur : celui de `minecraft:pillager_patrol_normal` reste celui de la règle du jeu.

use std::collections::HashMap;

use rand::Rng;

use crate::spawn_rules_vanilla::{Condition, DelayFilter};

/// Ticks de jeu par seconde.
const TICKS_PER_SECOND: u64 = 20;

/// Minuteur d'un identifiant de `minecraft:delay_filter`.
#[derive(Clone, Copy, Debug)]
struct Timer {
    /// Âge du monde (ticks) où le délai en cours s'achève.
    due: u64,
    /// Délai écoulé et chance tirée : la condition est ouverte jusqu'à la prochaine apparition.
    open: bool,
}

/// Minuteurs des `minecraft:delay_filter`, par identifiant.
// shortcut: minuteurs gardés en mémoire seulement (un redémarrage relance chaque délai), à sauvegarder avec le
// monde quand l'état de BDS aura été relevé dans son level.dat.
#[derive(Debug, Default)]
pub struct DelayTimers {
    timers: HashMap<String, Timer>,
}

fn delay_ticks<R: Rng>(rng: &mut R, filter: &DelayFilter) -> u64 {
    let (min, max) = (filter.min.min(filter.max), filter.max.max(filter.min));
    u64::from(rng.gen_range(min..=max)) * TICKS_PER_SECOND
}

impl DelayTimers {
    /// Fait avancer le minuteur de `filter` à l'âge `age` et dit si la condition est ouverte. Le premier appel arme
    /// le minuteur ; à chaque délai écoulé, la chance `spawn_chance` ouvre la condition ou relance le délai.
    pub fn is_open<R: Rng>(&mut self, rng: &mut R, filter: &DelayFilter, age: u64) -> bool {
        let timer = self
            .timers
            .entry(filter.identifier.clone())
            .or_insert_with(|| Timer {
                due: age + delay_ticks(rng, filter),
                open: false,
            });
        if !timer.open && age >= timer.due {
            timer.open = rng.gen_range(0..100) < filter.spawn_chance;
            timer.due = age + delay_ticks(rng, filter);
        }
        timer.open
    }

    /// Referme la condition après une apparition et relance son délai.
    pub fn restart<R: Rng>(&mut self, rng: &mut R, filter: &DelayFilter, age: u64) {
        self.timers.insert(
            filter.identifier.clone(),
            Timer {
                due: age + delay_ticks(rng, filter),
                open: false,
            },
        );
    }
}

/// État du monde que lisent les filtres déclenchés par un événement.
pub struct EventContext<'a> {
    pub mob_events: &'a crate::commands::MobEvents,
    /// Âge du monde, en ticks de jeu.
    pub age: u64,
    pub timers: &'a mut DelayTimers,
}

impl EventContext<'static> {
    /// Contexte des tests du spawner : événements par défaut, monde neuf.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self {
            mob_events: Box::leak(Box::default()),
            age: 0,
            timers: Box::leak(Box::default()),
        }
    }
}

impl EventContext<'_> {
    fn event_active(&self, event: &str) -> bool {
        self.mob_events.enabled && self.mob_events.events.get(event) != Some(&false)
    }

    /// Referme la condition du délai `filter` après une apparition.
    pub fn consume<R: Rng>(&mut self, rng: &mut R, filter: &DelayFilter) {
        self.timers.restart(rng, filter, self.age);
    }

    /// Filtres de l'événement, de l'âge du monde et du délai. Le filtre du village dépend du joueur
    /// ([`player_in_village`]).
    pub fn opens<R: Rng>(&mut self, rng: &mut R, condition: &Condition) -> bool {
        if condition
            .mob_event
            .as_deref()
            .is_some_and(|event| !self.event_active(event))
        {
            return false;
        }
        if condition
            .world_age_min
            .is_some_and(|min| self.age < min * TICKS_PER_SECOND)
        {
            return false;
        }
        match &condition.delay {
            Some(filter) => self.timers.is_open(rng, filter, self.age),
            None => true,
        }
    }
}

/// Le joueur placé en `player` est-il dans un village au sens de `minecraft:player_in_village_filter` ? Dans les
/// bornes d'un village élargies de `village_border_tolerance`.
// shortcut: la portée `distance` du filtre n'est pas lue, seules les bornes élargies comptent ; à mesurer sur BDS
// avec un joueur à 40 à 80 blocs d'un village si une patrouille y naît ou non.
pub fn player_in_village(
    villages: Option<&crate::entity_interact::villager_life::Villages>,
    player: [f32; 3],
    filter: crate::spawn_rules_vanilla::VillageFilter,
) -> bool {
    let pos = player.map(|v| v.floor() as i32);
    villages.is_some_and(|v| v.within_border(pos, filter.border_tolerance.round() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn filter(chance: u32) -> DelayFilter {
        DelayFilter {
            identifier: "test".to_owned(),
            min: 2,
            max: 2,
            spawn_chance: chance,
        }
    }

    #[test]
    fn delay_opens_after_its_time_then_closes_on_spawn() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let mut timers = DelayTimers::default();
        let f = filter(100);
        assert!(!timers.is_open(&mut rng, &f, 0));
        assert!(!timers.is_open(&mut rng, &f, 39));
        assert!(timers.is_open(&mut rng, &f, 40));
        assert!(timers.is_open(&mut rng, &f, 200));
        timers.restart(&mut rng, &f, 200);
        assert!(!timers.is_open(&mut rng, &f, 239));
        assert!(timers.is_open(&mut rng, &f, 240));
    }

    #[test]
    fn failed_chance_restarts_the_delay() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let mut timers = DelayTimers::default();
        let f = filter(0);
        for age in (0..2000).step_by(10) {
            assert!(!timers.is_open(&mut rng, &f, age));
        }
    }
}
