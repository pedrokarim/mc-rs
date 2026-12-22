//! Mémoire IA d'un mob — port de `MemoryStorage` d'Allay
//! (`api/.../entity/ai/memory/`), mais **typée par champs** plutôt que par une
//! map hétérogène `MemoryType<T>` (plus simple et sûr en Rust).
//!
//! Contient les sorties des sensors (joueur le plus proche), les cibles de
//! déplacement/regard posées par les executors, et l'**état de route** géré
//! localement (le RouteFinder est sans état, comme `BehaviorGroupImpl`).

/// État IA persistant d'un mob entre deux ticks.
#[derive(Debug, Clone, Default)]
pub struct Memory {
    /// Runtime id du joueur le plus proche (sortie de `NearestPlayerSensor`).
    /// Équivalent `MemoryTypes.NEAREST_PLAYER`.
    pub nearest_player: Option<u64>,
    /// Ticks depuis lesquels `nearest_player` n'est plus en vue.
    pub target_unseen_ticks: u32,
    /// Cible de riposte : joueur ayant frappé le mob (`minecraft:behavior.hurt_by_target`).
    /// Prioritaire sur `nearest_player` et **ne requiert pas de ligne de vue** —
    /// le mob traque son agresseur même frappé en douce / de dos. Décrémenté par
    /// `aggro_ticks` (colère qui retombe).
    pub aggro_target: Option<u64>,
    /// Ticks de colère restants ; à 0 → `aggro_target` s'efface.
    pub aggro_ticks: u32,
    /// Fuite déclenchée par un coup (`minecraft:behavior.panic`) : ticks avant le départ, puis 0 pendant la
    /// course ; `None` hors panique.
    pub panic: Option<u32>,
    /// Attiré par la nourriture tenue d'un joueur (`minecraft:behavior.tempt`), recopié dans le drapeau
    /// TEMPTED.
    pub tempted: bool,
    /// Cible de déplacement absolue (centre de bloc monde) — alimente le
    /// RouteFinder. Équivalent `MemoryTypes.MOVE_TARGET`.
    pub move_target: Option<[f64; 3]>,
    /// Cible de regard (yaw/pitch) — alimente le `LookController`.
    pub look_target: Option<[f64; 3]>,
    /// Point regardé au repos (`look_at_player`, `random_look_around`), quand aucun comportement ne pose
    /// de `look_target`.
    pub idle_look: Option<[f64; 3]>,
    /// Partenaire en amour le plus proche (`minecraft:behavior.breed`), posé par le
    /// manager avant le tick d'IA.
    pub mate_target: Option<[f64; 3]>,
    /// Vitesse de déplacement courante (blocs/tick), posée par l'executor actif
    /// dans `on_start`. Équivalent `MemoryTypes.MOVEMENT_SPEED`.
    pub movement_speed: f32,

    // --- État de route (port de l'état local de `BehaviorGroupImpl`) ---
    /// Waypoints courants (centres de blocs monde) renvoyés par le RouteFinder.
    pub route: Vec<[f64; 3]>,
    /// Index du prochain waypoint à consommer dans `route`.
    pub node_index: usize,
    /// Compteur de ticks avant recalcul périodique forcé de la route.
    pub route_update_tick: u32,
    /// Demande explicite de recalcul de route au prochain tick.
    pub route_update_required: bool,
    /// Dernière recherche qui n'a pas atteint sa cible : bloc de départ et bloc visé. La même recherche
    /// n'est pas refaite avant [`Memory::failed_route_wait`] ticks.
    pub failed_route: Option<([i32; 3], [i32; 3])>,
    /// Ticks écoulés depuis l'échec de `failed_route`.
    pub failed_route_wait: u32,
    /// Segment de direction courant `(start, end)` suivi par le `WalkController`.
    pub move_dir_start: Option<[f64; 3]>,
    pub move_dir_end: Option<[f64; 3]>,
    /// Indique qu'il faut avancer au waypoint suivant (entité assez proche).
    pub should_update_move_dir: bool,
    /// Bloc de la dernière cible donnée à [`Memory::chase`] : la route n'est recalculée que s'il change.
    pub move_target_block: Option<[i32; 3]>,

    // --- Sorties des controllers, lues par la physique (`mob_physics::travel`) ---
    /// Marche demandée pour ce tick (direction et vitesse visée).
    pub walk: Option<crate::mob_physics::WalkIntent>,
    /// Saut demandé pour ce tick.
    pub jump: bool,
    /// Bond vers la cible demandé par le combat (`leap_at_target`), repris en saut par le `WalkController`.
    pub leap: bool,
    /// Mèche du creeper : ticks restants avant l'explosion, `None` hors amorçage. Recopié par
    /// `mob_entities` dans les métadonnées (drapeau IGNITED, clé 55).
    pub fuse: Option<u32>,
    /// Lama en colère prêt à cracher (drapeau CHARGED, son `warn`), recopié par `mob_entities` (`ai::llama`).
    pub charged: bool,
    /// Ticks de jeu depuis le dernier tir du wither, comptés aussi sans cible (`FlyShootExecutor`).
    pub shot_clock: u32,
    /// Set by `FlyShootExecutor` when the alternate shot of a series leaves (the wither's blue skull), read and
    /// cleared by the wither's dash (`ai::wither`).
    pub series_done: bool,
    /// No shot while set: the wither waits for its dash, dashes or rests (`ai::wither`).
    pub shots_held: bool,
    /// Arbalète du pillard : étape du chargement et du tir, recopiée par `mob_entities`
    /// (`mob_crossbow::sync`).
    pub crossbow: Option<crate::mob_crossbow::Stage>,
    /// La lance agit depuis le zombie et fait marcher l'acteur qui le porte.
    pub(crate) kinetic_wielder: Option<super::kinetic::Wielder>,
    pub(crate) kinetic_using: bool,
    pub(crate) kinetic_look: Option<[f64; 3]>,
    /// Marche de l'emploi du temps d'un villageois (poste, cloche, lit), posée par
    /// `entity_interact::villager_life`.
    pub routine: Option<Routine>,
    /// Ruche de l'abeille (`minecraft:home`), connue après en être sortie.
    pub home: Option<[i32; 3]>,
    /// Alerte de l'abeille (`take_nearest_target`, ruche cassée ou dérangée) : ticks restants pour trouver un joueur.
    pub hive_alarm: u32,
    /// L'abeille sort de sa ruche : à son premier tick, `has_nectar` repasse à faux (`exited_hive`).
    pub left_hive: bool,
    /// Joueur sur l'épaule duquel le perroquet est posé, accordé par le gestionnaire des mobs.
    pub shoulder: Option<u64>,
    /// Demandes des volants qui se déplacent seuls (abeille, perroquet, vex) au gestionnaire des mobs, vidées après
    /// chaque tick (`ai::bee`).
    pub flight: Vec<super::bee::FlightRequest>,
    /// Villager: positions of the living mobs of its dimension that it flees (`avoid_mob_type` of
    /// `villager_v2.json`, [`super::species::villager_avoids`]), set before each tick by `MobEntityManager::tick`.
    pub threats: Vec<Threat>,
    /// Villager: ticks before it can flee again ([`super::executor::AvoidMobExecutor`]).
    pub flee_rest: u32,
    /// Ender dragon: spike crystals still standing; `None` outside the End (no fight).
    pub end_crystals: Option<u32>,
    /// `mobGriefing` rule (the dragon breaks the blocks it flies through).
    pub mob_griefing: bool,
}

/// Mob a villager flees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threat {
    pub position: [f32; 3],
    /// Distance under which the flight starts, for the species measured on BDS; `max_dist` of the behavior otherwise.
    pub start_distance: Option<f32>,
}

/// Marche de l'emploi du temps : case visée (`None` une fois arrivé, le mob reste sur place) et vitesse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Routine {
    pub target: Option<[f64; 3]>,
    pub speed: f32,
    /// Point regardé une fois arrivé (partenaire du rassemblement).
    pub look: Option<[f64; 3]>,
    /// Distance horizontale (carrée) à la cible sous laquelle le mob s'arrête : cible mobile suivie pas à pas.
    pub stop_sq: Option<f64>,
}

impl Memory {
    /// Mémoire neuve avec une vitesse de déplacement par défaut.
    pub fn new(default_speed: f32) -> Self {
        Self {
            movement_speed: default_speed,
            ..Default::default()
        }
    }

    /// Cible de combat effective : l'agresseur (riposte) prime sur le joueur
    /// visible le plus proche.
    pub fn target(&self) -> Option<u64> {
        self.aggro_target.or(self.nearest_player)
    }

    /// Pose une cible de riposte pour `ticks` ticks (colère).
    pub fn set_aggro(&mut self, attacker: u64, ticks: u32) {
        self.aggro_target = Some(attacker);
        self.aggro_ticks = ticks;
    }

    /// Oublie un joueur qui n'est plus là (départ, mort, changement de dimension). Sans cela, la colère
    /// visait encore l'absent jusqu'à son expiration et masquait le joueur le plus proche.
    pub fn forget_player(&mut self, player: u64) {
        if self.aggro_target == Some(player) {
            self.aggro_target = None;
            self.aggro_ticks = 0;
        }
        if self.nearest_player == Some(player) {
            self.nearest_player = None;
        }
    }

    /// Décrémente la colère ; efface la cible de riposte à expiration.
    pub fn tick_aggro(&mut self) {
        if self.aggro_ticks > 0 {
            self.aggro_ticks -= 1;
            if self.aggro_ticks == 0 {
                self.aggro_target = None;
            }
        }
    }

    /// Pose une cible de déplacement qui bouge (joueur poursuivi, fuite, partenaire) : la route n'est
    /// recalculée que quand la cible change de bloc, pas à chaque tick.
    pub fn chase(&mut self, target: [f64; 3]) {
        let block = target.map(|v| v.floor() as i32);
        if self.move_target_block != Some(block) {
            self.move_target_block = Some(block);
            self.route_update_required = true;
        }
        self.move_target = Some(target);
    }

    /// Le mob a-t-il un segment de direction actif ?
    pub fn has_move_direction(&self) -> bool {
        self.move_dir_start.is_some() && self.move_dir_end.is_some()
    }

    /// Réinitialise le segment de direction (mob immobile).
    pub fn clear_move_direction(&mut self) {
        self.move_dir_start = None;
        self.move_dir_end = None;
    }

    /// Reste-t-il des waypoints à consommer dans la route courante ?
    pub fn has_next_node(&self) -> bool {
        self.node_index < self.route.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggro_prioritizes_attacker_and_decays() {
        let mut m = Memory::new(0.1);
        m.nearest_player = Some(1);
        // Sans colère : cible = joueur visible.
        assert_eq!(m.target(), Some(1));
        // Frappé par le joueur 2 : la riposte prime, même sur nearest_player.
        m.set_aggro(2, 3);
        assert_eq!(m.target(), Some(2));
        // La colère retombe après N ticks → retour au joueur visible.
        m.tick_aggro();
        m.tick_aggro();
        assert_eq!(m.target(), Some(2));
        m.tick_aggro(); // 3e tick → expire
        assert_eq!(m.aggro_target, None);
        assert_eq!(m.target(), Some(1));
    }

    #[test]
    fn forgetting_a_departed_attacker_falls_back_to_nearest_player() {
        let mut m = Memory::new(0.25);
        m.nearest_player = Some(1);
        m.set_aggro(2, 100);
        m.forget_player(2);
        assert_eq!(m.target(), Some(1));
        m.forget_player(1);
        assert_eq!(m.target(), None);
    }
}
