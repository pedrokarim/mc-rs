//! Cartes : données de chaque carte (échelle, centre, dimension, verrou, image), communes à tous les joueurs et
//! gardées avec le monde sous la clé LevelDB `map_<identifiant>`, comme BDS.
//!
//! Comportement relevé sur BDS 1.26.70.3 (suite `objets`, harnais `dans-le-vide-empty_map`, `pile-13`,
//! `ramassage-13`) :
//! - l'identifiant d'une carte est un `ActorUniqueID` pris au compteur des acteurs : `compteur − (démarrage <<
//!   32)`, comme une entité ; les échelles qui l'englobent (`MapsIncludedIn`) en prennent un chacune, à la
//!   création pour une carte vide utilisée, sinon la première fois que la carte est tenue en main, que le client
//!   demande son image, ou qu'elle est copiée ou verrouillée à la table de cartographie (suite des cartes) ;
//! - l'objet porte `map_uuid` (et `map_name_index`, le numéro « Carte n° N », quand il vient d'une carte vide) ;
//! - un joueur qui porte la carte reçoit au tick suivant l'image entière, vide tant qu'elle n'est pas dessinée,
//!   puis ses marqueurs tous les 5 ticks, et l'image dessinée 20 ticks après la première.

pub mod colors;
pub mod render;

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex};

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::maps::{
    ClientboundMapItemData, MapDecoration, MapTexture, MapTrackedObject,
};
use rusty_leveldb::LdbIterator;
use tracing::warn;

use crate::entity_storage::nbt::{self as n, put};
use crate::world::storage::WorldStorage;

/// Côté d'une carte, en pixels.
pub const SIZE: usize = 128;
/// Échelle la plus grande (un pixel couvre 16 blocs).
pub const MAX_SCALE: u8 = 4;

pub const FILLED_MAP: &str = "minecraft:filled_map";
pub const EMPTY_MAP: &str = "minecraft:empty_map";
/// Clé NBT de l'identifiant de la carte sur l'objet.
pub const TAG_MAP_UUID: &str = "map_uuid";
/// Clé NBT du numéro de la carte (« Carte n° N »).
pub const TAG_MAP_NAME_INDEX: &str = "map_name_index";
/// Clé NBT des cartes produites à la table de cartographie (agrandie, verrouillée).
pub const TAG_MAP_IS_INIT: &str = "map_is_init";

const KEY_PREFIX: &[u8] = b"map_";
/// Dernier numéro de carte donné, propre à mc-rs (petit-boutiste).
const NAME_INDEX_KEY: &[u8] = b"mcrs:map_name_index";

/// Données d'une carte.
#[derive(Debug, Clone, PartialEq)]
pub struct MapData {
    pub id: i64,
    /// Identifiants des échelles qui englobent la carte, de la plus proche à la plus grande ; vide tant qu'ils ne
    /// sont pas réservés.
    pub parents: Vec<i64>,
    pub scale: u8,
    /// Centre (x, z) en blocs.
    pub center: [i32; 2],
    pub dimension: u8,
    pub locked: bool,
    /// Pixels ARGB, ligne par ligne du nord au sud ; transparents tant que la carte n'est pas dessinée.
    pub pixels: Vec<u32>,
    /// Modifiée depuis la dernière sauvegarde.
    pub dirty: bool,
}

impl MapData {
    pub fn new(id: i64, scale: u8, center: [i32; 2], dimension: u8) -> Self {
        Self {
            id,
            parents: Vec::new(),
            scale,
            center,
            dimension,
            locked: false,
            pixels: vec![0; SIZE * SIZE],
            dirty: true,
        }
    }

    /// Coin nord-ouest (x, z) de la zone couverte.
    pub fn start(&self) -> [i32; 2] {
        let half = (SIZE as i32 / 2) << self.scale;
        [self.center[0] - half, self.center[1] - half]
    }

    fn origin(&self) -> [i32; 3] {
        [self.center[0], 0, self.center[1]]
    }

    fn packet(&self) -> ClientboundMapItemData {
        ClientboundMapItemData {
            map_id: self.id,
            dimension: self.dimension,
            locked: self.locked,
            origin: self.origin(),
            included_in: None,
            scale: Some(self.scale),
            tracked: None,
            decorations: None,
            texture: None,
        }
    }

    /// La carte et les échelles qui l'englobent.
    pub fn included_in(&self) -> Vec<i64> {
        std::iter::once(self.id)
            .chain(self.parents.iter().copied())
            .collect()
    }

    /// Création de la carte : identifiants de la carte et des échelles qui l'englobent.
    pub fn creation_packet(&self) -> ClientboundMapItemData {
        ClientboundMapItemData {
            included_in: Some(self.included_in()),
            ..self.packet()
        }
    }

    /// Marqueurs et objets suivis, avec l'image entière si `with_texture`.
    pub fn update_packet(
        &self,
        decorations: Vec<MapDecoration>,
        tracked: Vec<MapTrackedObject>,
        with_texture: bool,
    ) -> ClientboundMapItemData {
        ClientboundMapItemData {
            tracked: Some(tracked),
            decorations: Some(decorations),
            texture: with_texture.then(|| MapTexture {
                width: SIZE as i32,
                height: SIZE as i32,
                x_offset: 0,
                y_offset: 0,
                pixels: self.pixels.clone(),
            }),
            ..self.packet()
        }
    }

    /// Marqueur blanc du joueur en `feet`, tourné selon `yaw` ; `None` hors de la carte.
    // shortcut: position relevée sur BDS à l'échelle 0 seulement (X = 2 × (bloc − centre + 1)) ; à l'échelle 1,
    // BDS donne -64 pour x = 0,5 et un centre en 64, mc-rs -63 : à relever en plusieurs points d'une carte agrandie,
    // avec le marqueur hors carte.
    pub fn player_marker(&self, feet: [f32; 3], yaw: f32) -> Option<MapDecoration> {
        let axis = |pos: f32, center: i32| -> Option<u8> {
            let offset = ((pos.floor() as i32 - center + 1) * 2) >> self.scale;
            i8::try_from(offset).ok().map(|v| v as u8)
        };
        // Octet signé, sans le masque `& 15` de Java : BDS envoie 252 (-4) pour un joueur tourné vers +x.
        let yaw = (f64::from(yaw) + 180.0).rem_euclid(360.0) - 180.0;
        let turned = if yaw < 0.0 { yaw - 8.0 } else { yaw + 8.0 };
        Some(MapDecoration {
            kind: 0,
            rotation: (turned * 16.0 / 360.0) as i32 as i8 as u8,
            x: axis(feet[0], self.center[0])?,
            y: axis(feet[2], self.center[1])?,
            label: String::new(),
            color: 0xFFFF_FFFF,
        })
    }
}

/// Valeur auxiliaire de `filled_map` d'une carte d'exploration (fonction `exploration_map` des tables de butin et
/// d'échange). Relevé sur BDS 1.26.70.3 (suites `echanges` et `butin-*`) : monument 3, manoir 4, trésor 5,
/// villages de taïga 8 et de savane 10, chambres des épreuves 14 ; les huit camps abandonnés du coffre commun
/// prennent 15 à 22, les sept destinations du coffre secret 4, 12, 14 et 23 à 26. Les valeurs qu'aucune table ne
/// sépare (village enneigé 7, cabane des marais 13, ordre des camps entre eux et des quatre dernières) suivent
/// l'ordre des noms `item.map.exploration.*` du pack de ressources.
pub fn exploration_map_aux(destination: &str) -> Option<i32> {
    Some(match destination {
        "monument" => 3,
        "mansion" => 4,
        "buriedtreasure" | "buried_treasure" => 5,
        "village_snowy" => 7,
        "village_taiga" => 8,
        "village_plains" => 9,
        "village_savanna" => 10,
        "village_desert" => 11,
        "jungle_temple" => 12,
        "swamp_hut" => 13,
        "trial_chambers" => 14,
        "abandoned_camp_dappled_forest" => 15,
        "abandoned_camp_bamboo_jungle" => 16,
        "abandoned_camp_birch_forest" => 17,
        "abandoned_camp_cherry_grove" => 18,
        "abandoned_camp_extreme_hills_plus_trees" => 19,
        "abandoned_camp_flower_forest" => 20,
        "abandoned_camp_pale_garden" => 21,
        "abandoned_camp_swampland" => 22,
        "buried_ancient_city" => 23,
        "buried_mineshaft" => 24,
        "desert_pyramid" => 25,
        "warm_ocean_ruins" => 26,
        _ => return None,
    })
}

/// Fait de `stack` la carte d'exploration de `destination` : `filled_map` à la valeur de la destination, avec
/// `map_display_players` et `map_regenerate` comme chez BDS. Faux pour une destination inconnue.
// shortcut: carte sans `map_uuid` ni repère, faute de recherche des structures (BDS 1.26.70.3 lui donne une carte
// centrée sur la structure la plus proche) ; à reprendre quand le monde saura trouver ses structures.
pub fn make_exploration_map(
    stack: &mut mc_rs_proto::packets::player::ItemStack,
    destination: &str,
) -> bool {
    let Some(aux) = exploration_map_aux(destination) else {
        return false;
    };
    let Some(map) = crate::item_registry::network_id("minecraft:filled_map") else {
        return false;
    };
    stack.id = map;
    stack.meta = aux as u32;
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        nbt.insert("map_display_players".into(), NbtTag::Byte(1));
        nbt.insert("map_regenerate".into(), NbtTag::Byte(1));
    });
    true
}

/// Centre d'une carte d'échelle `scale` qui contient `pos` (Java `MapItemSavedData::calculateMapCenter`).
pub fn center_for(pos: f32, scale: u8) -> i32 {
    let size = (SIZE as i32) << scale;
    let cell = ((f64::from(pos) + 64.0) / f64::from(size)).floor() as i32;
    cell * size + size / 2 - 64
}

static MAPS: LazyLock<Mutex<HashMap<i64, MapData>>> = LazyLock::new(Default::default);
static NAME_INDEX: AtomicI32 = AtomicI32::new(0);

/// Exécute `f` sur le registre des cartes.
pub fn with_maps<R>(f: impl FnOnce(&mut HashMap<i64, MapData>) -> R) -> R {
    let mut maps = MAPS.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut maps)
}

/// Copie de la carte `id`.
pub fn get(id: i64) -> Option<MapData> {
    with_maps(|maps| maps.get(&id).cloned())
}

/// Enregistre `map`, en remplaçant celle de même identifiant.
pub fn insert(map: MapData) {
    with_maps(|maps| {
        maps.insert(map.id, map);
    });
}

fn next_id(actor_world_start: u32) -> i64 {
    crate::entity_storage::keys::qualified_id(
        actor_world_start,
        crate::player_registry::next_entity_id(),
    )
}

/// Nouvelle carte d'échelle `scale`, enregistrée, identifiant pris au compteur des acteurs.
pub fn create(actor_world_start: u32, scale: u8, center: [i32; 2], dimension: u8) -> MapData {
    let map = MapData::new(next_id(actor_world_start), scale, center, dimension);
    insert(map.clone());
    map
}

/// Réserve, s'ils ne le sont pas encore, les identifiants des échelles qui englobent la carte `id` (quatre pour
/// une carte d'échelle 0), pris de suite au compteur des acteurs ; renvoie la carte.
pub fn ensure_parents(actor_world_start: u32, id: i64) -> Option<MapData> {
    with_maps(|maps| {
        let map = maps.get_mut(&id)?;
        if map.parents.is_empty() && !map.locked {
            map.parents = (map.scale..MAX_SCALE)
                .map(|_| next_id(actor_world_start))
                .collect();
            map.dirty = true;
        }
        Some(map.clone())
    })
}

/// Copie verrouillée de `source`, enregistrée. BDS lui donne un identifiant positif hors du compteur des acteurs
/// (3216705013 dans la suite des cartes) : tiré au hasard ici.
pub fn create_locked_copy(source: &MapData) -> MapData {
    let id = with_maps(|maps| loop {
        let id = i64::from(rand::random::<u32>());
        if !maps.contains_key(&id) {
            break id;
        }
    });
    let map = MapData {
        id,
        parents: Vec::new(),
        locked: true,
        dirty: true,
        ..source.clone()
    };
    insert(map.clone());
    map
}

/// Numéro de la prochaine carte (« Carte n° N »), à partir de 1.
pub fn next_name_index() -> i32 {
    NAME_INDEX.fetch_add(1, Ordering::Relaxed) + 1
}

/// Identifiant de carte porté par un objet.
pub fn map_id_of(item: &mc_rs_proto::packets::player::ItemStack) -> Option<i64> {
    match crate::item_extra_data::nbt_of(item)?.get(TAG_MAP_UUID)? {
        NbtTag::Long(id) => Some(*id),
        NbtTag::Int(id) => Some(i64::from(*id)),
        _ => None,
    }
}

/// Donne l'identifiant `id` (et le numéro `name_index`) à l'objet.
pub fn set_map_id(
    item: &mut mc_rs_proto::packets::player::ItemStack,
    id: i64,
    name_index: Option<i32>,
) {
    crate::item_extra_data::edit_nbt(item, |nbt| {
        if let Some(index) = name_index {
            nbt.insert(TAG_MAP_NAME_INDEX.into(), NbtTag::Int(index));
        }
        nbt.insert(TAG_MAP_UUID.into(), NbtTag::Long(id));
    });
}

// ── Sauvegarde ────────────────────────────────────────────────────────────

fn key(id: i64) -> Vec<u8> {
    [KEY_PREFIX, id.to_string().as_bytes()].concat()
}

/// NBT d'une carte au format de BDS (`colors` en octets RGBA).
fn encode(map: &MapData) -> Vec<u8> {
    let mut c = NbtCompound::new();
    put(&mut c, "mapId", NbtTag::Long(map.id));
    put(
        &mut c,
        "parentMapId",
        NbtTag::Long(map.parents.first().copied().unwrap_or(-1)),
    );
    put(&mut c, "dimension", NbtTag::Byte(map.dimension as i8));
    put(&mut c, "fullyExplored", NbtTag::Byte(0));
    put(&mut c, "mapLocked", NbtTag::Byte(i8::from(map.locked)));
    put(&mut c, "scale", NbtTag::Byte(map.scale as i8));
    put(&mut c, "height", NbtTag::Short(SIZE as i16));
    put(&mut c, "width", NbtTag::Short(SIZE as i16));
    put(&mut c, "unlimitedTracking", NbtTag::Byte(0));
    put(&mut c, "xCenter", NbtTag::Int(map.center[0]));
    put(&mut c, "zCenter", NbtTag::Int(map.center[1]));
    let colors = map
        .pixels
        .iter()
        .flat_map(|argb| {
            let [a, r, g, b] = argb.to_be_bytes();
            [r, g, b, a].map(|v| v as i8)
        })
        .collect();
    put(&mut c, "colors", NbtTag::ByteArray(colors));
    put(&mut c, "decorations", NbtTag::List(Vec::new()));
    let mut bytes = Vec::new();
    mc_rs_nbt::write_nbt_le(&mut bytes, &NbtRoot::new("", c));
    bytes
}

fn decode(bytes: &[u8]) -> Option<MapData> {
    let mut buf = bytes;
    let c = mc_rs_nbt::read_nbt_le(&mut buf).ok()?.compound;
    let colors = match c.get("colors") {
        Some(NbtTag::ByteArray(bytes)) if bytes.len() == SIZE * SIZE * 4 => bytes,
        _ => return None,
    };
    let pixels = colors
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u32::from_be_bytes([p[3] as u8, p[0] as u8, p[1] as u8, p[2] as u8]))
        .collect();
    Some(MapData {
        id: n::long(&c, "mapId")?,
        // shortcut: seule la première échelle englobante est gardée (`parentMapId`), les suivantes sont supposées
        // consécutives ; à reprendre si une carte sauvegardée par BDS en a d'autres.
        parents: match n::long(&c, "parentMapId") {
            Some(parent) if parent != -1 => {
                let scale = n::byte(&c, "scale").unwrap_or(0).clamp(0, MAX_SCALE as i8) as u8;
                (0..i64::from(MAX_SCALE - scale))
                    .map(|k| parent + k)
                    .collect()
            }
            _ => Vec::new(),
        },
        scale: n::byte(&c, "scale").unwrap_or(0).clamp(0, MAX_SCALE as i8) as u8,
        center: [n::int(&c, "xCenter")?, n::int(&c, "zCenter")?],
        dimension: n::byte(&c, "dimension").unwrap_or(0) as u8,
        locked: n::flag(&c, "mapLocked"),
        pixels,
        dirty: false,
    })
}

/// Clés et valeurs des cartes modifiées depuis la dernière sauvegarde, et le dernier numéro de carte.
pub fn records() -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = with_maps(|maps| {
        maps.values_mut()
            .filter(|m| m.dirty)
            .map(|m| {
                m.dirty = false;
                (key(m.id), encode(m))
            })
            .collect::<Vec<_>>()
    });
    out.push((
        NAME_INDEX_KEY.to_vec(),
        NAME_INDEX.load(Ordering::Relaxed).to_le_bytes().to_vec(),
    ));
    out
}

/// Écrit `records` dans la base.
pub fn write(storage: &mut WorldStorage, records: Vec<(Vec<u8>, Vec<u8>)>) {
    let mut batch = rusty_leveldb::WriteBatch::default();
    for (k, v) in &records {
        batch.put(k, v);
    }
    if let Err(e) = storage.db_mut().write(batch, false) {
        warn!("cartes non sauvegardées : {e}");
    }
}

/// Lit les cartes de la base dans le registre.
pub fn load(storage: &mut WorldStorage) {
    let db = storage.db_mut();
    let index = db
        .get(NAME_INDEX_KEY)
        .and_then(|v| <[u8; 4]>::try_from(v.as_slice()).ok())
        .map_or(0, i32::from_le_bytes);
    NAME_INDEX.store(index, Ordering::Relaxed);
    let Ok(mut it) = db.new_iter() else {
        return;
    };
    it.seek(KEY_PREFIX);
    let (mut k, mut v) = (Vec::new(), Vec::new());
    let mut loaded = Vec::new();
    while it.valid() && it.current(&mut k, &mut v) && k.starts_with(KEY_PREFIX) {
        if let Some(map) = decode(&v) {
            loaded.push(map);
        }
        if !it.advance() {
            break;
        }
    }
    with_maps(|maps| {
        for map in loaded {
            maps.insert(map.id, map);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_follows_vanilla_grid() {
        assert_eq!(center_for(0.5, 0), 0);
        assert_eq!(center_for(63.9, 0), 0);
        assert_eq!(center_for(64.0, 0), 128);
        assert_eq!(center_for(-64.5, 0), -128);
        assert_eq!(center_for(0.5, 1), 64);
    }

    #[test]
    fn marker_matches_bds_at_scale_zero() {
        // BDS 1.26.70.3, suite `objets` : joueur en z = 0,5, 2 et 4 → Y = 2, 6 et 10 ; x = 0,5 → X = 2.
        let map = MapData::new(1, 0, [0, 0], 0);
        for (z, y) in [(0.5, 2), (2.0, 6), (4.0, 10)] {
            let marker = map.player_marker([0.5, 200.0, z], 0.0).unwrap();
            assert_eq!((marker.x, marker.y, marker.rotation), (2, y, 0));
        }
    }

    #[test]
    fn saved_map_reads_back() {
        let mut map = MapData::new(-4_294_967_294, 2, [192, -64], 1);
        map.pixels[5] = 0xFF11_2233;
        map.locked = true;
        map.parents = vec![-4_294_967_293, -4_294_967_292];
        let back = decode(&encode(&map)).unwrap();
        assert_eq!(
            back,
            MapData {
                dirty: false,
                ..map
            }
        );
    }
}
