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
pub mod exploration;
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
/// Clé NBT d'une carte d'exploration tirée dans un coffre ou un échange : refaite depuis le joueur qui la reçoit.
pub const TAG_MAP_REGENERATE: &str = "map_regenerate";
/// Clé NBT des cartes produites à la table de cartographie (agrandie, verrouillée).
pub const TAG_MAP_IS_INIT: &str = "map_is_init";

const KEY_PREFIX: &[u8] = b"map_";
/// Dernier numéro de carte donné, propre à mc-rs (petit-boutiste).
const NAME_INDEX_KEY: &[u8] = b"mcrs:map_name_index";

/// Repère fixe d'une carte d'exploration : icône `kind` en `(x, y)` (demi-pixels depuis le centre), et bloc suivi
/// `block` (BDS l'envoie comme objet suivi de type bloc et le garde dans `decorations`, clé `key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapMarker {
    pub kind: u8,
    pub rotation: u8,
    pub x: i8,
    pub y: i8,
    pub block: [i32; 3],
}

impl MapMarker {
    fn decoration(&self) -> MapDecoration {
        MapDecoration {
            kind: self.kind,
            rotation: self.rotation,
            x: self.x as u8,
            y: self.y as u8,
            label: String::new(),
            color: 0xFFFF_FFFF,
        }
    }
}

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
    /// Marqueur réduit du joueur loin de la carte (`unlimitedTracking`, cartes d'exploration).
    pub unlimited_tracking: bool,
    /// Repères fixes (structure d'une carte d'exploration).
    pub markers: Vec<MapMarker>,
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
            unlimited_tracking: false,
            markers: Vec::new(),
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

    /// Repères fixes de la carte suivis de `decorations`, blocs suivis suivis de `tracked`, avec l'image entière si
    /// `with_texture` (ordre de BDS 1.26.70.3, suite `cartes`).
    pub fn update_packet(
        &self,
        decorations: Vec<MapDecoration>,
        tracked: Vec<MapTrackedObject>,
        with_texture: bool,
    ) -> ClientboundMapItemData {
        let fixed = self.markers.iter().map(MapMarker::decoration);
        let blocks = self
            .markers
            .iter()
            .map(|m| MapTrackedObject::Block(m.block));
        ClientboundMapItemData {
            tracked: Some(blocks.chain(tracked).collect()),
            decorations: Some(fixed.chain(decorations).collect()),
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

    /// Marqueur blanc du joueur en `feet`, tourné selon `yaw`. Hors de la carte (relevé sur BDS 1.26.70.3, cartes
    /// d'exploration de la suite `cartes`) : carré blanc (6) au bord tant que le joueur est à moins de 320 pixels
    /// de carte du centre sur chaque axe (règle de Java), petit carré (13) au-delà si la carte suit le joueur sans
    /// limite, rien sinon ; rotation 0, coordonnée hors carte bornée à -128 ou 127.
    // shortcut: position relevée sur BDS à l'échelle 0 (X = 2 × (bloc − centre + 1)) et sur des cartes d'échelle 2
    // dont le joueur est hors du cadre ; à l'échelle 1, BDS donne -64 pour x = 0,5 et un centre en 64, mc-rs -63 :
    // à relever en plusieurs points d'une carte agrandie, et au bord exact du cadre.
    pub fn player_marker(&self, feet: [f32; 3], yaw: f32) -> Option<MapDecoration> {
        let raw = |pos: f32, center: i32| ((pos.floor() as i32 - center + 1) * 2) >> self.scale;
        let (x, y) = (raw(feet[0], self.center[0]), raw(feet[2], self.center[1]));
        let clamp = |v: i32| v.clamp(-128, 127) as i8 as u8;
        if i8::try_from(x).is_err() || i8::try_from(y).is_err() {
            let pixels = |pos: f32, center: i32| {
                ((f64::from(pos) - f64::from(center)) / f64::from(1 << self.scale)).abs()
            };
            let near =
                pixels(feet[0], self.center[0]) < 320.0 && pixels(feet[2], self.center[1]) < 320.0;
            let kind = match (near, self.unlimited_tracking) {
                (true, _) => 6,
                (false, true) => 13,
                (false, false) => return None,
            };
            return Some(MapDecoration {
                kind,
                rotation: 0,
                x: clamp(x),
                y: clamp(y),
                label: String::new(),
                color: 0xFFFF_FFFF,
            });
        }
        // Octet signé, sans le masque `& 15` de Java : BDS envoie 252 (-4) pour un joueur tourné vers +x.
        let yaw = (f64::from(yaw) + 180.0).rem_euclid(360.0) - 180.0;
        let turned = if yaw < 0.0 { yaw - 8.0 } else { yaw + 8.0 };
        Some(MapDecoration {
            kind: 0,
            rotation: (turned * 16.0 / 360.0) as i32 as i8 as u8,
            x: clamp(x),
            y: clamp(y),
            label: String::new(),
            color: 0xFFFF_FFFF,
        })
    }
}

/// Fait de `stack` la carte d'exploration de `destination` tirée en `origin` (x, z) : `filled_map` à la valeur de
/// la destination, avec `map_display_players` et `map_regenerate`, et la carte de la structure visée
/// (`map_uuid`), comme BDS 1.26.70.3 dans ses tables de butin et ses échanges (suites `butin-*`, `echanges`,
/// `cartes`). Sans lieu ou sans structure trouvée, l'objet n'a pas de `map_uuid`. Faux pour une destination
/// inconnue.
pub fn make_exploration_map(
    stack: &mut mc_rs_proto::packets::player::ItemStack,
    destination: &str,
    origin: Option<[i32; 2]>,
) -> bool {
    let Some(aux) = exploration::aux_of(destination) else {
        return false;
    };
    let Some(map) = crate::item_registry::network_id(FILLED_MAP) else {
        return false;
    };
    stack.id = map;
    stack.meta = aux as u32;
    let created = origin.and_then(|origin| exploration::create(destination, origin));
    crate::item_extra_data::edit_nbt(stack, |nbt| {
        nbt.insert("map_display_players".into(), NbtTag::Byte(1));
        nbt.insert(TAG_MAP_REGENERATE.into(), NbtTag::Byte(1));
        if let Some(created) = &created {
            nbt.insert(TAG_MAP_UUID.into(), NbtTag::Long(created.id));
        }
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

/// Enregistre `map`, carte d'exploration sans identifiant : comme BDS, cinq identifiants pris de suite au compteur
/// des acteurs, un par échelle de 0 à 4 ; la carte garde celui de son échelle, les échelles au-dessus sont ses
/// parents (suite `cartes` : identifiants 32 à 36 pour une carte d'échelle 2, carte 34, parents 35 et 36).
pub fn create_with_scale_ids(actor_world_start: u32, mut map: MapData) -> MapData {
    let ids: Vec<i64> = (0..=MAX_SCALE)
        .map(|_| next_id(actor_world_start))
        .collect();
    let scale = usize::from(map.scale.min(MAX_SCALE));
    map.id = ids[scale];
    map.parents = ids[scale + 1..].to_vec();
    map.dirty = true;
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

/// Vrai si l'objet porte `map_regenerate` (carte d'exploration à refaire depuis le joueur qui la reçoit).
pub fn has_regenerate_flag(item: &mc_rs_proto::packets::player::ItemStack) -> bool {
    crate::item_extra_data::nbt_of(item).is_some_and(|nbt| nbt.contains_key(TAG_MAP_REGENERATE))
}

/// Retire `map_regenerate` de l'objet.
pub fn clear_regenerate_flag(item: &mut mc_rs_proto::packets::player::ItemStack) {
    crate::item_extra_data::edit_nbt(item, |nbt| {
        nbt.remove(TAG_MAP_REGENERATE);
    });
}

/// Pose `map_display_players` (carte d'exploration donnée par `/give`, comme BDS).
pub fn set_display_players(item: &mut mc_rs_proto::packets::player::ItemStack) {
    crate::item_extra_data::edit_nbt(item, |nbt| {
        nbt.insert("map_display_players".into(), NbtTag::Byte(1));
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
    put(
        &mut c,
        "unlimitedTracking",
        NbtTag::Byte(i8::from(map.unlimited_tracking)),
    );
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
    // Format de BDS 1.26.70.3 (carte d'exploration lue dans sa base) : `data` (icône) et `key` (bloc suivi, type 1).
    let decorations = map
        .markers
        .iter()
        .map(|m| {
            let mut data = NbtCompound::new();
            put(&mut data, "rot", NbtTag::Int(i32::from(m.rotation)));
            put(&mut data, "type", NbtTag::Int(i32::from(m.kind)));
            put(&mut data, "x", NbtTag::Int(i32::from(m.x)));
            put(&mut data, "y", NbtTag::Int(i32::from(m.y)));
            let mut key = NbtCompound::new();
            put(&mut key, "blockX", NbtTag::Int(m.block[0]));
            put(&mut key, "blockY", NbtTag::Int(m.block[1]));
            put(&mut key, "blockZ", NbtTag::Int(m.block[2]));
            put(&mut key, "type", NbtTag::Int(1));
            let mut entry = NbtCompound::new();
            put(&mut entry, "data", NbtTag::Compound(data));
            put(&mut entry, "key", NbtTag::Compound(key));
            NbtTag::Compound(entry)
        })
        .collect();
    put(&mut c, "decorations", NbtTag::List(decorations));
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
        unlimited_tracking: n::flag(&c, "unlimitedTracking"),
        markers: decode_markers(&c),
        pixels,
        dirty: false,
    })
}

/// Repères gardés dans `decorations` (format de [`encode`]) ; une entrée incomplète est ignorée.
fn decode_markers(c: &NbtCompound) -> Vec<MapMarker> {
    let Some(NbtTag::List(list)) = c.get("decorations") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let NbtTag::Compound(entry) = entry else {
                return None;
            };
            let (Some(NbtTag::Compound(data)), Some(NbtTag::Compound(key))) =
                (entry.get("data"), entry.get("key"))
            else {
                return None;
            };
            Some(MapMarker {
                kind: n::int(data, "type")? as u8,
                rotation: n::int(data, "rot")? as u8,
                x: n::int(data, "x")? as i8,
                y: n::int(data, "y")? as i8,
                block: [
                    n::int(key, "blockX")?,
                    n::int(key, "blockY")?,
                    n::int(key, "blockZ")?,
                ],
            })
        })
        .collect()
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

    /// Cartes d'exploration données à l'origine (suite `cartes`) : joueur en (0,5, 0,5), carré blanc au bord tant
    /// qu'il est à moins de 320 pixels de carte, petit carré au-delà.
    #[test]
    fn off_map_marker_matches_bds() {
        let mut map = MapData::new(1, 2, [192, -320], 0);
        map.unlimited_tracking = true;
        let m = map.player_marker([0.5, 200.0, 0.5], 90.0).unwrap();
        assert_eq!((m.kind, m.x, m.y, m.rotation), (6, 160, 127, 0));
        map.center = [192, 704];
        let m = map.player_marker([0.5, 200.0, 0.5], 0.0).unwrap();
        assert_eq!((m.kind, m.x, m.y), (6, 160, 128));
        map.center = [-320, -832];
        let m = map.player_marker([0.5, 200.0, 0.5], 0.0).unwrap();
        assert_eq!((m.kind, m.x, m.y), (6, 127, 127));
        map.center = [5824, 1728];
        let m = map.player_marker([0.5, 200.0, 0.5], 0.0).unwrap();
        assert_eq!((m.kind, m.x, m.y), (13, 128, 128));
        map.center = [1728, -832];
        let m = map.player_marker([0.5, 200.0, 0.5], 0.0).unwrap();
        assert_eq!((m.kind, m.x, m.y), (13, 128, 127));
        map.unlimited_tracking = false;
        assert_eq!(map.player_marker([0.5, 200.0, 0.5], 0.0), None);
    }

    #[test]
    fn saved_map_reads_back() {
        let mut map = MapData::new(-4_294_967_294, 2, [192, -64], 1);
        map.pixels[5] = 0xFF11_2233;
        map.locked = true;
        map.unlimited_tracking = true;
        map.markers.push(MapMarker {
            kind: 24,
            rotation: 8,
            x: -52,
            y: -28,
            block: [89, -24, 647],
        });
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
