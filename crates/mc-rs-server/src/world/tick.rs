use mc_rs_proto::io::ProtoWriter;

/// Le jour, d'après l'heure (0 à 23 999) : la nuit va de 13 000 à 22 999, comme pour les morts-vivants qui
/// brûlent et les abeilles qui rentrent (`is_daytime`).
pub fn is_daytime(time_of_day: i32) -> bool {
    !(13000..23000).contains(&time_of_day.rem_euclid(24000))
}

/// World state that ticks every server tick.
pub struct WorldState {
    /// Heure du monde en ticks, sans retour à zéro (comme BDS : `/time query time` et `SetTime`
    /// donnent la valeur absolue). L'heure du jour est `time % 24000` (0 lever, 6000 midi,
    /// 12000 coucher, 18000 minuit).
    pub time: i32,
    /// Ticks serveur depuis le dernier état d'horloge diffusé (SyncWorldClocks).
    time_broadcast_counter: u32,
    /// Whether the day/night cycle advances
    pub do_daylight_cycle: bool,
    /// Horloge suspendue par `/time pause` (indépendant de la règle `doDayLightCycle`).
    pub time_paused: bool,

    // Weather
    pub is_raining: bool,
    pub is_thundering: bool,
    pub rain_level: f32, // 0.0 - 1.0 (smooth transition)
    pub rain_target: f32,
    pub lightning_level: f32, // 0.0 - 1.0
    pub lightning_target: f32,
    pub weather_duration: i32, // ticks remaining for current weather
    pub do_weather_cycle: bool,
    /// LevelEvent de météo produits par le cycle automatique, diffusés au prochain tick.
    pending_weather_events: Vec<(i32, i32)>,
    /// Âge du monde en ticks de jeu (`currentTick` de BDS), qui avance même heure figée ; sauvegardé dans
    /// `level.dat.json`. Lu par `minecraft:world_age_filter`.
    pub age: u64,
    /// Minuteurs des `minecraft:delay_filter` des règles d'apparition (patrouilles).
    pub spawn_delays: crate::raid::patrol::DelayTimers,
    /// Présages et raids en cours (`crate::raid::raids`).
    pub raids: crate::raid::Raids,
}

/// LevelEvent de météo (PMMP `LevelEvent::START_RAIN`…).
pub const LEVEL_EVENT_START_RAIN: i32 = 3001;
pub const LEVEL_EVENT_START_THUNDER: i32 = 3002;
pub const LEVEL_EVENT_STOP_RAIN: i32 = 3003;
pub const LEVEL_EVENT_STOP_THUNDER: i32 = 3004;
/// Intensité envoyée par BDS avec le début de la pluie et de l'orage.
const WEATHER_FULL_INTENSITY: i32 = 65_535;
/// Pas d’intensité déduit des transitions mesurées sur BDS.
const WEATHER_STEP_PER_GAME_TICK: f32 = 0.01;

impl WorldState {
    pub fn new(do_daylight_cycle: bool, do_weather_cycle: bool) -> Self {
        Self {
            time: 0,
            time_broadcast_counter: 0,
            do_daylight_cycle,
            time_paused: false,
            is_raining: false,
            is_thundering: false,
            rain_level: 0.0,
            rain_target: 0.0,
            lightning_level: 0.0,
            lightning_target: 0.0,
            weather_duration: 12000, // 10 minutes
            do_weather_cycle,
            pending_weather_events: Vec::new(),
            age: 0,
            spawn_delays: Default::default(),
            raids: Default::default(),
        }
    }

    /// Tick the world. Returns packets to broadcast to all players.
    /// Call this every server tick (10ms = 100 TPS).
    /// World time advances every 5 server ticks to match Minecraft's 20 TPS game tick rate.
    /// Vrai au tick serveur qui porte un tick de jeu (un sur cinq), après `tick`.
    pub fn is_game_tick(&self) -> bool {
        self.time_broadcast_counter.is_multiple_of(5)
    }

    pub fn tick(&mut self) -> Vec<WorldPacket> {
        let mut packets = Vec::new();

        // Day/night cycle — advance 1 game tick every 5 server ticks
        // Server runs at 100 TPS, Minecraft game logic at 20 TPS
        // 24000 game ticks / 20 TPS = 1200 seconds = 20 minutes (correct MC cycle)
        self.time_broadcast_counter += 1;
        if self.time_broadcast_counter.is_multiple_of(5) {
            self.age += 1;
        }
        if self.do_daylight_cycle
            && !self.time_paused
            && self.time_broadcast_counter.is_multiple_of(5)
        {
            self.time = self.time.wrapping_add(1);
        }

        crate::world_clock::publish_time(self.time);
        crate::world_clock::publish_paused(self.time_paused);
        // État de l'horloge toutes les 256 ticks de jeu, comme BDS (5 ticks serveur par tick de jeu).
        if self.time_broadcast_counter >= crate::world_clock::SYNC_PERIOD_GAME_TICKS * 5 {
            self.time_broadcast_counter = 0;
            packets.push(WorldPacket::ClockSync(self.time, self.time_paused));
        }

        // Weather transitions (smooth)
        if self.do_weather_cycle {
            self.weather_duration -= 1;
            if self.weather_duration <= 0 {
                self.cycle_weather();
            }
        }
        for (event, data) in self.pending_weather_events.drain(..) {
            packets.push(WorldPacket::LevelEvent(event, data));
        }

        if self.is_game_tick() {
            for (level, target) in [
                (&mut self.rain_level, self.rain_target),
                (&mut self.lightning_level, self.lightning_target),
            ] {
                *level += (target - *level)
                    .clamp(-WEATHER_STEP_PER_GAME_TICK, WEATHER_STEP_PER_GAME_TICK);
            }
        }

        packets
    }

    /// Set time directly (from /time set command). L'appelant diffuse l'état de l'horloge.
    pub fn set_time(&mut self, time: i32) {
        self.time = time;
        crate::world_clock::publish_time(self.time);
    }

    /// Time and pause of the clock set by a command; `false` when neither changes (BDS 1.26.70.3 sends
    /// nothing then, suite commandes-time).
    pub fn set_clock(&mut self, time: i32, paused: bool) -> bool {
        if time == self.time && paused == self.time_paused {
            return false;
        }
        self.set_time(time);
        self.time_paused = paused;
        crate::world_clock::publish_paused(paused);
        true
    }

    /// Heure du jour (0 à 23999).
    pub fn day_time(&self) -> i32 {
        self.time.rem_euclid(24000)
    }

    /// Seuil de Canalisation observé sur BDS pendant la montée et la baisse de l’orage.
    pub fn is_thunderstorm(&self) -> bool {
        self.rain_level * self.lightning_level > 0.9
    }

    /// La sauvegarde contient les états de pluie et d’orage. On les restaure à leur intensité cible.
    pub fn restore_weather(&mut self, rain: bool, thunder: bool) {
        self.set_weather_targets(rain, thunder);
        self.rain_level = self.rain_target;
        self.lightning_level = self.lightning_target;
    }

    fn set_weather_targets(&mut self, rain: bool, thunder: bool) {
        self.is_raining = rain;
        self.is_thundering = thunder;
        self.rain_target = if rain { 1.0 } else { 0.0 };
        self.lightning_target = if thunder { 1.0 } else { 0.0 };
    }

    /// Change la météo et renvoie les LevelEvent relevés sur BDS 1.26.66.1.
    pub fn set_weather(&mut self, rain: bool, thunder: bool) -> Vec<(i32, i32)> {
        // BDS 1.26.70.3 sends an event for each intensity that is not at its new target yet: rain asked again
        // while it still rises, storm still fading when the weather is cleared (suite `commandes-weather`).
        let mut events = Vec::new();
        if rain && self.rain_level < 1.0 {
            events.push((LEVEL_EVENT_START_RAIN, WEATHER_FULL_INTENSITY));
        } else if !rain && self.rain_level > 0.0 {
            events.push((LEVEL_EVENT_STOP_RAIN, 0));
        }
        if thunder && self.lightning_level < 1.0 {
            events.push((LEVEL_EVENT_START_THUNDER, WEATHER_FULL_INTENSITY));
        } else if !thunder && self.lightning_level > 0.0 {
            events.push((LEVEL_EVENT_STOP_THUNDER, 0));
        }

        // Un premier pas de baisse dès la commande reproduit les bornes
        // de Canalisation mesurées sur BDS.
        if self.is_raining && !rain {
            self.rain_level = (self.rain_level - WEATHER_STEP_PER_GAME_TICK).max(0.0);
        }
        if self.is_thundering && !thunder {
            self.lightning_level = (self.lightning_level - WEATHER_STEP_PER_GAME_TICK).max(0.0);
        }

        self.set_weather_targets(rain, thunder);
        self.weather_duration = 6000 + (rand::random::<i32>() % 6000).abs(); // 1-2 minutes
        events
    }

    fn cycle_weather(&mut self) {
        // Random next weather state
        let roll: u8 = rand::random::<u8>() % 10;
        let events = if roll < 6 {
            // 60% clear
            self.set_weather(false, false)
        } else if roll < 9 {
            // 30% rain
            self.set_weather(true, false)
        } else {
            // 10% thunder
            self.set_weather(true, true)
        };
        self.pending_weather_events.extend(events);
    }
}

/// Packets generated by world tick.
pub enum WorldPacket {
    /// État de l'horloge de l'Overworld (SyncWorldClocks).
    /// Time and pause of the clock.
    ClockSync(i32, bool),
    /// LevelEvent à la position (0, 0, 0) : événement, donnée (météo).
    LevelEvent(i32, i32),
}

/// Encode LevelEvent packet (0x19).
/// Used for weather events (rain start/stop, thunder).
pub fn encode_level_event(event_id: i32, position: [f32; 3], data: i32) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(20);
    w.write_var_i32(event_id);
    w.write_f32_le(position[0]);
    w.write_f32_le(position[1]);
    w.write_f32_le(position[2]);
    w.write_var_i32(data);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tick_clock::SERVER_TICKS_PER_GAME_TICK;

    fn advance_game_ticks(weather: &mut WorldState, ticks: u64) {
        for _ in 0..ticks * SERVER_TICKS_PER_GAME_TICK {
            weather.tick();
        }
    }

    #[test]
    fn weather_intensity_rises_only_on_game_ticks() {
        let mut weather = WorldState::new(false, false);
        weather.set_weather(true, true);
        for _ in 1..SERVER_TICKS_PER_GAME_TICK {
            weather.tick();
            assert_eq!(weather.rain_level, 0.0);
            assert_eq!(weather.lightning_level, 0.0);
        }
        weather.tick();
        assert_eq!(weather.rain_level, 0.01);
        assert_eq!(weather.lightning_level, 0.01);

        assert_eq!(
            weather.set_weather(false, false),
            [(LEVEL_EVENT_STOP_RAIN, 0), (LEVEL_EVENT_STOP_THUNDER, 0)]
        );
        advance_game_ticks(&mut weather, 1);
        assert_eq!(weather.rain_level, 0.0);
        assert_eq!(weather.lightning_level, 0.0);
    }

    #[test]
    fn thunderstorm_threshold_depends_on_current_rain() {
        let mut weather = WorldState::new(false, false);
        weather.set_weather(true, true);
        advance_game_ticks(&mut weather, 94);
        assert!(!weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 1);
        assert!(weather.is_thunderstorm());

        let mut weather = WorldState::new(false, false);
        weather.set_weather(true, false);
        advance_game_ticks(&mut weather, 101);
        assert_eq!(weather.rain_level, 1.0);
        assert_eq!(weather.lightning_level, 0.0);
        weather.set_weather(true, true);
        advance_game_ticks(&mut weather, 90);
        assert!(!weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 1);
        assert!(weather.is_thunderstorm());
    }

    #[test]
    fn thunderstorm_to_rain_channels_through_ninth_tick() {
        let mut weather = WorldState::new(false, false);
        weather.restore_weather(true, true);
        assert_eq!(
            weather.set_weather(true, false),
            [(LEVEL_EVENT_STOP_THUNDER, 0)]
        );
        assert!(weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 9);
        assert_eq!(weather.rain_level, 1.0);
        assert!(weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 1);
        assert!(!weather.is_thunderstorm());
    }

    #[test]
    fn events_follow_the_intensity_not_the_state() {
        // BDS 1.26.70.3, suite `commandes-weather`: commands seven ticks apart.
        let mut weather = WorldState::new(false, false);
        assert!(weather.set_weather(false, false).is_empty());
        let start_rain = (LEVEL_EVENT_START_RAIN, WEATHER_FULL_INTENSITY);
        assert_eq!(weather.set_weather(true, false), [start_rain]);
        advance_game_ticks(&mut weather, 7);
        assert_eq!(weather.set_weather(true, false), [start_rain]);
        weather.set_weather(true, true);
        advance_game_ticks(&mut weather, 7);
        weather.set_weather(false, false);
        advance_game_ticks(&mut weather, 7);
        assert_eq!(
            weather.set_weather(false, false),
            [(LEVEL_EVENT_STOP_RAIN, 0)]
        );
    }

    #[test]
    fn rain_during_rain_sends_nothing() {
        let mut weather = WorldState::new(false, false);
        weather.restore_weather(true, false);
        assert!(weather.set_weather(true, false).is_empty());
        assert!(weather.is_raining);
        assert_eq!(weather.rain_level, 1.0);
    }

    #[test]
    fn thunderstorm_to_clear_channels_through_fourth_tick() {
        let mut weather = WorldState::new(false, false);
        weather.restore_weather(true, true);
        assert_eq!(
            weather.set_weather(false, false),
            [(LEVEL_EVENT_STOP_RAIN, 0), (LEVEL_EVENT_STOP_THUNDER, 0)]
        );
        assert!(weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 4);
        assert!(weather.is_thunderstorm());
        advance_game_ticks(&mut weather, 1);
        assert!(!weather.is_thunderstorm());
    }

    #[test]
    fn restored_storm_starts_at_full_intensity() {
        let mut weather = WorldState::new(false, false);
        weather.restore_weather(true, true);
        advance_game_ticks(&mut weather, 1);
        assert!(weather.is_thundering);
        assert!(weather.is_thunderstorm());
        assert_eq!(weather.rain_level, 1.0);
        assert_eq!(weather.lightning_level, 1.0);
    }
}
