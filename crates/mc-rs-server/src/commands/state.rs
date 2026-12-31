//! État des commandes qui survit d'une commande à l'autre : fonctions des packs de comportement,
//! fonctions programmées (`/schedule`), zones toujours chargées (`/tickingarea`), permissions d'entrée
//! (`/inputpermission`).
//!
//! Packs de comportement lus : `behavior_packs/*/` du dossier d'exécution, puis
//! `worlds/<monde>/behavior_packs/*/`. Dans chaque pack, `functions/**/*.mcfunction` (nom de la
//! fonction : chemin relatif sans l'extension, `/` comme séparateur), `functions/tick.json`
//! (`{"values": ["fonction", …]}`, lancées à chaque tick de jeu) et `structures/**/*.mcstructure`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Dossier des packs de comportement, relatif au dossier d'exécution et au dossier du monde.
pub const BEHAVIOR_PACKS_DIR: &str = "behavior_packs";
/// Zones chargées, dans le dossier du monde.
pub const TICKING_AREAS_FILE: &str = "ticking_areas.json";
/// État de `/mobevent`, dans le dossier du monde.
pub const MOB_EVENTS_FILE: &str = "mob_events.json";

/// Une fonction : ses lignes de commande (commentaires et lignes vides retirés).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McFunction {
    pub lines: Vec<String>,
    pub source: PathBuf,
}

/// Fonction programmée par `/schedule`.
#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleTrigger {
    /// Tick de jeu auquel la lancer.
    At(u64),
    /// Dès que la zone est chargée (`on_area_loaded`).
    AreaLoaded {
        dimension: i32,
        from: [i32; 3],
        to: [i32; 3],
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledFunction {
    pub function: String,
    pub trigger: ScheduleTrigger,
    /// Lieu d'exécution (le monde, au point d'apparition, dans la dimension donnée).
    pub dimension: i32,
}

/// Zone toujours chargée.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickingArea {
    pub name: String,
    pub dimension: i32,
    /// Coins (blocs) ; un cercle garde ici son centre et son rayon en tronçons.
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub circle_radius: Option<i32>,
    pub preload: bool,
}

impl TickingArea {
    /// Tronçons couverts (x, z).
    pub fn chunks(&self) -> Vec<(i32, i32)> {
        if let Some(radius) = self.circle_radius {
            let (cx, cz) = (self.from[0].div_euclid(16), self.from[2].div_euclid(16));
            let mut out = Vec::new();
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if dx * dx + dz * dz <= radius * radius {
                        out.push((cx + dx, cz + dz));
                    }
                }
            }
            return out;
        }
        let (x0, x1) = (
            self.from[0].min(self.to[0]).div_euclid(16),
            self.from[0].max(self.to[0]).div_euclid(16),
        );
        let (z0, z1) = (
            self.from[2].min(self.to[2]).div_euclid(16),
            self.from[2].max(self.to[2]).div_euclid(16),
        );
        let mut out = Vec::new();
        for x in x0..=x1 {
            for z in z0..=z1 {
                out.push((x, z));
            }
        }
        out
    }

    pub fn contains_block(&self, pos: [i32; 3]) -> bool {
        let chunk = (pos[0].div_euclid(16), pos[2].div_euclid(16));
        self.chunks().contains(&chunk)
    }
}

/// Permissions d'entrée d'un joueur : bits `UpdateClientInputLocks` (1 = verrouillé).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputLocks(pub u32);

/// Nom de permission de `/inputpermission` → bit de `ClientInputLocks` (schéma Mojang
/// `UpdateClientInputLocksPacket`, relevé sur BDS : `jump` = 64).
pub fn input_lock_bit(permission: &str) -> Option<u32> {
    Some(match permission {
        "camera" => 1 << 1,
        "movement" => 1 << 2,
        "lateral_movement" => 1 << 4,
        "sneak" => 1 << 5,
        "jump" => 1 << 6,
        "mount" => 1 << 7,
        "dismount" => 1 << 8,
        "move_forward" => 1 << 9,
        "move_backward" => 1 << 10,
        "move_left" => 1 << 11,
        "move_right" => 1 << 12,
        _ => return None,
    })
}

/// État des événements de mobs (`/mobevent`) : interrupteur général et événements désactivés.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobEvents {
    pub enabled: bool,
    /// Événement → actif ; un événement absent est actif.
    pub events: BTreeMap<String, bool>,
}

impl Default for MobEvents {
    fn default() -> Self {
        Self {
            enabled: true,
            events: BTreeMap::new(),
        }
    }
}

impl MobEvents {
    pub fn is_enabled(&self, event: &str) -> bool {
        self.events.get(event).copied().unwrap_or(true)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandState {
    pub saved_identity: Option<mc_rs_nethernet::identity::SavedIdentity>,
    pub editor_allowlist: Vec<serde_json::Value>,
    pub(crate) diagnostics: Option<super::vanilla::Capture>,
    pub(crate) profiler: Option<super::vanilla::Capture>,

    pub functions: BTreeMap<String, McFunction>,
    /// Fonctions de `tick.json`.
    pub tick_functions: Vec<String>,
    /// Structures des packs : nom (`espace:nom` ou `nom`) → fichier.
    pub pack_structures: BTreeMap<String, PathBuf>,
    pub scheduled: Vec<ScheduledFunction>,
    pub ticking_areas: Vec<TickingArea>,
    /// Nom du joueur → verrous d'entrée.
    pub input_locks: HashMap<String, InputLocks>,
    /// Ticks de jeu écoulés depuis le démarrage (horloge de `/schedule`).
    pub game_tick: u64,
    pub mob_events: MobEvents,
    /// Structures enregistrées en mémoire (`/structure save … memory`), perdues à l'arrêt.
    pub memory_structures: HashMap<String, super::mcstructure::McStructure>,
    /// Pile de brouillards de `/fog` par joueur : (identifiant du brouillard, identifiant donné).
    pub fog_stacks: HashMap<String, Vec<(String, String)>>,
    /// Préréglage de caméra posé par `/camera … set`, par joueur (retiré par `clear`).
    pub active_cameras: HashMap<String, String>,
    /// Packs de ressources envoyés aux joueurs, dans l'ordre (`/packstack client`).
    pub resource_packs: Vec<PackSummary>,
    /// Entités non vivantes de `/summon`, créées par la boucle principale au tick de jeu suivant (`summon.rs`).
    pub summons: Vec<crate::summon::Summon>,
    /// Entités non vivantes (TNT, cristaux, orbes, projectiles, éclairs), recopiées à chaque tick pour les
    /// sélecteurs (`object_entities.rs`).
    pub objects: Vec<mc_rs_command::selector::SelectorEntity>,
    /// Ce que les commandes demandent sur ces entités, appliqué au tick suivant.
    pub object_actions: Vec<crate::object_entities::ObjectAction>,
    world_dir: PathBuf,
}

/// Nom, identifiant et version d'un pack, tels que `/packstack` les affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSummary {
    pub name: String,
    pub uuid: String,
    pub version: String,
}

impl PackSummary {
    pub fn of_resource_pack(pack: &crate::resource_pack::ResourcePack) -> Self {
        Self {
            name: pack.manifest.header.name.clone(),
            uuid: pack.uuid().to_string(),
            version: pack.version_string(),
        }
    }

    /// En-tête d'un `manifest.json` ; la version est un tableau `[1, 0, 0]` ou une chaîne.
    fn from_manifest(text: &str) -> Option<Self> {
        let manifest: serde_json::Value = serde_json::from_str(text).ok()?;
        let header = manifest.get("header")?;
        let version = match header.get("version")? {
            serde_json::Value::Array(parts) => parts
                .iter()
                .map(|p| p.as_u64().unwrap_or(0).to_string())
                .collect::<Vec<_>>()
                .join("."),
            serde_json::Value::String(text) => text.clone(),
            _ => return None,
        };
        Some(Self {
            name: header.get("name")?.as_str()?.to_string(),
            uuid: header.get("uuid")?.as_str()?.to_string(),
            version,
        })
    }
}

impl CommandState {
    pub fn load(world_dir: &Path) -> Self {
        let mut state = Self {
            world_dir: world_dir.to_path_buf(),
            ..Self::default()
        };
        state.reload_packs();
        if let Ok(text) = std::fs::read_to_string(world_dir.join(TICKING_AREAS_FILE)) {
            match serde_json::from_str(&text) {
                Ok(areas) => state.ticking_areas = areas,
                Err(error) => tracing::warn!("{TICKING_AREAS_FILE} illisible : {error}"),
            }
        }
        if let Ok(text) = std::fs::read_to_string(world_dir.join(MOB_EVENTS_FILE)) {
            match serde_json::from_str(&text) {
                Ok(events) => state.mob_events = events,
                Err(error) => tracing::warn!("{MOB_EVENTS_FILE} illisible : {error}"),
            }
        }
        state
    }

    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// Dossiers des packs de comportement, dans l'ordre de chargement (le monde l'emporte).
    pub fn pack_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        for root in [
            PathBuf::from(BEHAVIOR_PACKS_DIR),
            self.world_dir.join(BEHAVIOR_PACKS_DIR),
        ] {
            let Ok(entries) = std::fs::read_dir(&root) else {
                continue;
            };
            let mut packs: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            packs.sort();
            dirs.extend(packs);
        }
        dirs
    }

    /// Packs de comportement chargés, dans l'ordre (`/packstack server`).
    pub fn behavior_packs(&self) -> Vec<PackSummary> {
        self.pack_dirs()
            .iter()
            .filter_map(|dir| std::fs::read_to_string(dir.join("manifest.json")).ok())
            .filter_map(|text| PackSummary::from_manifest(&text))
            .collect()
    }

    /// Relit fonctions et structures des packs (`/reload`). Renvoie le nombre de fonctions.
    pub fn reload_packs(&mut self) -> usize {
        self.functions.clear();
        self.tick_functions.clear();
        self.pack_structures.clear();
        for pack in self.pack_dirs() {
            let functions = pack.join("functions");
            for file in files_with_extension(&functions, "mcfunction") {
                let Some(name) = relative_name(&functions, &file, ".mcfunction") else {
                    continue;
                };
                match std::fs::read_to_string(&file) {
                    Ok(text) => {
                        self.functions.insert(
                            name,
                            McFunction {
                                lines: parse_function(&text),
                                source: file,
                            },
                        );
                    }
                    Err(error) => tracing::warn!("{} illisible : {error}", file.display()),
                }
            }
            if let Ok(text) = std::fs::read_to_string(functions.join("tick.json")) {
                #[derive(Deserialize)]
                struct TickJson {
                    values: Vec<String>,
                }
                match serde_json::from_str::<TickJson>(&text) {
                    Ok(tick) => self.tick_functions.extend(tick.values),
                    Err(error) => {
                        tracing::warn!("tick.json de {} illisible : {error}", pack.display())
                    }
                }
            }
            let structures = pack.join("structures");
            for file in files_with_extension(&structures, "mcstructure") {
                if let Some(name) = relative_name(&structures, &file, ".mcstructure") {
                    // `structures/espace/nom.mcstructure` → `espace:nom`, comme le jeu.
                    let id = match name.split_once('/') {
                        Some((namespace, rest)) => format!("{namespace}:{rest}"),
                        None => name,
                    };
                    self.pack_structures.insert(id, file);
                }
            }
        }
        if !self.functions.is_empty() {
            tracing::info!(
                "{} fonction(s) chargée(s) des packs de comportement",
                self.functions.len()
            );
        }
        self.functions.len()
    }

    /// Fonction par nom (avec ou sans `/` de tête, sans tenir compte de la casse).
    pub fn function(&self, name: &str) -> Option<&McFunction> {
        let name = name.trim_start_matches('/');
        self.functions.get(name).or_else(|| {
            self.functions
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v)
        })
    }

    pub fn save_ticking_areas(&self) {
        self.write_world_file(TICKING_AREAS_FILE, &self.ticking_areas);
    }

    pub fn save_mob_events(&self) {
        self.write_world_file(MOB_EVENTS_FILE, &self.mob_events);
    }

    /// Écrit un fichier d'état dans le dossier du monde. Un état sans monde (`Default`, tests)
    /// n'écrit rien.
    fn write_world_file(&self, file: &str, value: &impl serde::Serialize) {
        if self.world_dir.as_os_str().is_empty() {
            return;
        }
        if let Err(error) = std::fs::create_dir_all(&self.world_dir).and_then(|_| {
            let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
            std::fs::write(self.world_dir.join(file), text)
        }) {
            tracing::warn!("{file} non écrit : {error}");
        }
    }

    /// Fichier d'une structure enregistrée sur disque (`espace:nom` → `structures/espace/nom.mcstructure`
    /// dans le dossier du monde).
    pub fn structure_file(&self, id: &str) -> PathBuf {
        let (namespace, name) = id.split_once(':').unwrap_or(("mystructure", id));
        self.world_dir
            .join("structures")
            .join(namespace)
            .join(format!("{name}.mcstructure"))
    }

    /// Structure d'un nom complet : mémoire, puis monde, puis packs de comportement.
    pub fn find_structure(&self, id: &str) -> Option<super::mcstructure::McStructure> {
        if let Some(structure) = self.memory_structures.get(id) {
            return Some(structure.clone());
        }
        let short = id.strip_prefix("mystructure:").unwrap_or(id);
        [
            Some(self.structure_file(id)),
            self.pack_structures.get(id).cloned(),
            self.pack_structures.get(short).cloned(),
        ]
        .into_iter()
        .flatten()
        .find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            super::mcstructure::McStructure::decode(&bytes)
        })
    }

    pub fn input_locks(&self, player: &str) -> InputLocks {
        self.input_locks.get(player).copied().unwrap_or_default()
    }
}

/// Lignes utiles d'un `.mcfunction`.
pub fn parse_function(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.trim_start_matches('/').to_string())
        .collect()
}

fn files_with_extension(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn relative_name(root: &Path, file: &Path, suffix: &str) -> Option<String> {
    let relative = file.strip_prefix(root).ok()?;
    let text = relative.to_string_lossy().replace('\\', "/");
    Some(text.strip_suffix(suffix).unwrap_or(&text).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_function_lines() {
        assert_eq!(
            parse_function("# commentaire\n\nsay a\n  /tp @s ~ ~1 ~  \n"),
            vec!["say a".to_string(), "tp @s ~ ~1 ~".to_string()]
        );
    }

    #[test]
    fn loads_functions_and_structures_from_world_packs() {
        let world = std::env::temp_dir().join(format!("mcrs-cmdstate-{}", std::process::id()));
        let pack = world.join(BEHAVIOR_PACKS_DIR).join("demo");
        std::fs::create_dir_all(pack.join("functions/sub")).unwrap();
        std::fs::create_dir_all(pack.join("structures/mystructure")).unwrap();
        std::fs::write(pack.join("functions/sub/hello.mcfunction"), "say hello\n").unwrap();
        std::fs::write(
            pack.join("functions/tick.json"),
            "{\"values\":[\"sub/hello\"]}",
        )
        .unwrap();
        std::fs::write(pack.join("structures/mystructure/house.mcstructure"), [0u8]).unwrap();
        let state = CommandState::load(&world);
        assert_eq!(
            state.function("sub/hello").unwrap().lines,
            vec!["say hello"]
        );
        assert_eq!(state.tick_functions, vec!["sub/hello"]);
        assert!(state.pack_structures.contains_key("mystructure:house"));
        std::fs::remove_dir_all(&world).unwrap();
    }

    #[test]
    fn ticking_area_chunks() {
        let area = TickingArea {
            name: "a".into(),
            dimension: 0,
            from: [0, 0, 0],
            to: [31, 0, 15],
            circle_radius: None,
            preload: false,
        };
        assert_eq!(area.chunks(), vec![(0, 0), (1, 0)]);
        assert!(area.contains_block([20, 64, 3]));
    }
}
