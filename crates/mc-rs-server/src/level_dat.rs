//! Persistance des métadonnées du monde dans `worlds/<name>/level.dat.json`.
//!
//! Conserve la graine, le générateur, l’heure, la météo, le spawn, la difficulté et les règles de jeu du monde.
//! Format JSON simple (pas de NBT comme Bedrock vanilla, pour simplicité).
//!
//! Chargé au boot du monde (si présent) → restaure le state.
//! Sauvé périodiquement + au shutdown.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::game_rules::GameRuleValue;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LevelData {
    pub seed: u64,
    pub generator: String,
    pub time: i32,
    /// Spawn du monde fixé par `/setworldspawn` ; absent, il est calculé sur le terrain. Les anciens champs
    /// `spawn_x`/`spawn_y`/`spawn_z` (toujours 0,5 / 64 / 0,5, jamais relus) sont ignorés à la lecture.
    #[serde(default)]
    pub world_spawn: Option<[f32; 3]>,
    #[serde(default)]
    pub difficulty: Option<i32>,
    /// Règles de jeu, sous leur nom réseau. Absentes (monde créé avant leur sauvegarde, ou neuf), les règles
    /// partent des valeurs de BDS et de `server.toml`. Les anciens champs `do_daylight_cycle` et
    /// `do_weather_cycle`, jamais relus, sont ignorés à la lecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_rules: Option<BTreeMap<String, GameRuleValue>>,
    #[serde(default)]
    pub is_raining: bool,
    #[serde(default)]
    pub is_thundering: bool,
    #[serde(default)]
    pub last_played_unix: u64,
    #[serde(default)]
    pub world_name: String,
    /// Âge du monde en ticks de jeu (`currentTick` du level.dat de BDS).
    #[serde(default)]
    pub current_tick: u64,
}

impl LevelData {
    pub fn path_for_world(world_dir: &Path) -> PathBuf {
        world_dir.join("level.dat.json")
    }

    pub fn load(world_dir: &Path) -> Option<Self> {
        let path = Self::path_for_world(world_dir);
        let raw = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// Fixe le spawn du monde dans le fichier existant (ou dans un nouveau), sans toucher au reste.
    pub fn save_world_spawn(world_dir: &Path, spawn: Option<[f32; 3]>) -> std::io::Result<()> {
        Self::update(world_dir, |data| data.world_spawn = spawn)
    }

    pub fn save_difficulty(world_dir: &Path, difficulty: i32) -> std::io::Result<()> {
        Self::update(world_dir, |data| data.difficulty = Some(difficulty))
    }

    pub fn save_game_rules(
        world_dir: &Path,
        rules: &crate::game_rules::GameRules,
    ) -> std::io::Result<()> {
        Self::update(world_dir, |data| data.game_rules = Some(rules.saved()))
    }

    fn update(world_dir: &Path, update: impl FnOnce(&mut Self)) -> std::io::Result<()> {
        let mut data = Self::load(world_dir).unwrap_or_default();
        update(&mut data);
        data.save(world_dir)
    }

    pub fn save(&self, world_dir: &Path) -> std::io::Result<()> {
        let path = Self::path_for_world(world_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, json)?;
        std::fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let tmp = std::env::temp_dir().join(format!("mc-rs-leveldat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let data = LevelData {
            seed: 42,
            generator: "normal".into(),
            time: 6000,
            world_spawn: Some([0.5, 65.0, 0.5]),
            difficulty: Some(2),
            game_rules: None,
            is_raining: false,
            is_thundering: false,
            last_played_unix: 1234567890,
            world_name: "world".into(),
            current_tick: 120_000,
        };
        data.save(&tmp).unwrap();
        let loaded = LevelData::load(&tmp).unwrap();
        assert_eq!(loaded.seed, 42);
        assert_eq!(loaded.time, 6000);
        assert_eq!(loaded.world_name, "world");
        assert_eq!(loaded.world_spawn, Some([0.5, 65.0, 0.5]));
        assert_eq!(loaded.difficulty, Some(2));

        // Les anciens fichiers portent spawn_x/y/z et pas de world_spawn : spawn calculé sur le terrain.
        std::fs::write(
            LevelData::path_for_world(&tmp),
            r#"{"seed":1,"generator":"noise","time":0,"spawn_x":0.5,"spawn_y":64.0,"spawn_z":0.5,"do_daylight_cycle":true}"#,
        )
        .unwrap();
        let legacy = LevelData::load(&tmp).unwrap();
        assert_eq!(legacy.world_spawn, None);
        assert_eq!(legacy.difficulty, None);
        assert_eq!(legacy.game_rules, None);
        LevelData::save_world_spawn(&tmp, Some([1.0, 2.0, 3.0])).unwrap();
        LevelData::save_difficulty(&tmp, 0).unwrap();
        let mut rules = crate::game_rules::GameRules::vanilla_defaults();
        rules.set("pvp", GameRuleValue::Bool(false));
        LevelData::save_game_rules(&tmp, &rules).unwrap();
        let loaded = LevelData::load(&tmp).unwrap();
        let saved = loaded.game_rules.as_ref().unwrap();
        assert_eq!(saved.get("pvp"), Some(&GameRuleValue::Bool(false)));
        assert_eq!(saved.len(), 40);
        assert_eq!(loaded.world_spawn, Some([1.0, 2.0, 3.0]));
        assert_eq!(loaded.difficulty, Some(0));
        assert_eq!(loaded.generator, "noise");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
