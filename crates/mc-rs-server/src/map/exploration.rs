//! Cartes d'exploration (fonction `exploration_map` des tables de butin et d'échange, carte remplie de même valeur
//! donnée par `/give`) : carte d'échelle 2 centrée sur la structure visée, avec son repère.
//!
//! Relevé sur BDS 1.26.70.3 (suite `cartes`, graine 4817747595384169343) :
//! - la structure est celle que rend `/locate structure <type> true` depuis le lieu du tirage
//!   ([`crate::world::worldgen::structures::exploration`]) ;
//! - la carte est d'échelle 2, centrée sur la case de 512 blocs qui contient le point suivi, et suit le joueur sans
//!   limite (`unlimitedTracking`) ;
//! - le repère (rotation 8) est placé au point suivi, sauf pour les chambres d'épreuves, dont le repère est au
//!   centre du chunk de leur point de génération ; le point suivi est envoyé comme objet suivi de type bloc ;
//! - cinq identifiants sont pris au compteur des acteurs, un par échelle de 0 à 4 (voir
//!   [`super::create_with_scale_ids`]).

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use super::{center_for, create_with_scale_ids, MapData, MapMarker};
use crate::world::chunk_cache::SharedStorage;

/// Destinations des cartes d'exploration : nom de la fonction `exploration_map`, valeur auxiliaire de
/// `filled_map`, icône du repère et nom anglais (`item.map.exploration.<destination>.name` du pack de ressources
/// `vanilla`, que BDS donne dans la réponse de `/give`). Valeurs relevées sur BDS 1.26.70.3 (suites `echanges`,
/// `butin-*` et `cartes`) ; les icônes, toutes relevées par `/give filled_map 1 <valeur>` (suite `cartes`).
const DESTINATIONS: [(&str, i32, u8, &str); 23] = [
    ("monument", 3, 15, "Ocean Monument Map"),
    ("mansion", 4, 14, "Woodland Mansion Map"),
    ("buriedtreasure", 5, 4, "Treasure Map"),
    ("village_snowy", 7, 20, "Snowy Village Map"),
    ("village_taiga", 8, 21, "Taiga Village Map"),
    ("village_plains", 9, 18, "Plains Village Map"),
    ("village_savanna", 10, 19, "Savanna Village Map"),
    ("village_desert", 11, 17, "Desert Village Map"),
    ("jungle_temple", 12, 22, "Jungle Pyramid Map"),
    ("swamp_hut", 13, 23, "Swamp Hut Map"),
    ("trial_chambers", 14, 24, "Buried Trial Chambers Map"),
    ("abandoned_camp_bamboo_jungle", 15, 25, "Bamboo Camp Map"),
    (
        "abandoned_camp_birch_forest",
        16,
        25,
        "Birch Forest Camp Map",
    ),
    (
        "abandoned_camp_cherry_grove",
        17,
        25,
        "Cherry Grove Camp Map",
    ),
    (
        "abandoned_camp_dappled_forest",
        18,
        25,
        "Dappled Forest Camp Map",
    ),
    (
        "abandoned_camp_extreme_hills_plus_trees",
        19,
        25,
        "Windswept Forest Camp Map",
    ),
    (
        "abandoned_camp_flower_forest",
        20,
        25,
        "Flower Forest Camp Map",
    ),
    ("abandoned_camp_pale_garden", 21, 25, "Pale Garden Camp Map"),
    ("abandoned_camp_swampland", 22, 25, "Swamp Camp Map"),
    ("buried_ancient_city", 23, 26, "Buried Ancient City Map"),
    ("buried_mineshaft", 24, 27, "Buried Mineshaft Map"),
    ("desert_pyramid", 25, 28, "Desert Pyramid Map"),
    ("warm_ocean_ruins", 26, 29, "Warm Ocean Ruins Map"),
];

fn entry(destination: &str) -> Option<(&'static str, i32, u8, &'static str)> {
    let destination = match destination {
        "buried_treasure" => "buriedtreasure",
        other => other,
    };
    DESTINATIONS.into_iter().find(|(d, ..)| *d == destination)
}

/// Valeur auxiliaire de `filled_map` de la destination.
pub fn aux_of(destination: &str) -> Option<i32> {
    entry(destination).map(|(_, aux, ..)| aux)
}

/// Destination d'une carte remplie de valeur `aux`.
pub fn destination_of(aux: u32) -> Option<&'static str> {
    DESTINATIONS
        .into_iter()
        .find(|(_, a, ..)| *a as u32 == aux)
        .map(|(d, ..)| d)
}

/// Nom anglais d'une carte remplie de valeur `aux` (« Treasure Map ») ; `None` hors des cartes d'exploration.
pub fn name_of(aux: u32) -> Option<&'static str> {
    DESTINATIONS
        .into_iter()
        .find(|(_, a, ..)| *a as u32 == aux)
        .map(|(.., name)| name)
}

/// Monde dans lequel les cartes d'exploration cherchent leur structure (l'Overworld du serveur).
#[derive(Clone)]
struct World {
    seed: u64,
    actor_world_start: u32,
    storage: Option<SharedStorage>,
}

static WORLD: Mutex<Option<World>> = Mutex::new(None);
/// Chunks de l'Overworld générés pendant cette session (pas encore tous écrits dans la base).
static GENERATED: LazyLock<Mutex<HashSet<(i32, i32)>>> = LazyLock::new(Default::default);

/// Branche les cartes d'exploration sur l'Overworld ouvert.
pub fn set_world(seed: u64, actor_world_start: u32, storage: Option<SharedStorage>) {
    *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(World {
        seed,
        actor_world_start,
        storage,
    });
    GENERATED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Note un chunk que le cache de la dimension `dimension` vient de générer.
pub fn note_generated(dimension: i32, cx: i32, cz: i32) {
    if dimension == 0 {
        GENERATED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((cx, cz));
    }
}

/// Vrai si le chunk `(cx, cz)` de l'Overworld existe déjà (généré pendant la session ou enregistré).
fn known(world: &World, cx: i32, cz: i32) -> bool {
    if GENERATED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&(cx, cz))
    {
        return true;
    }
    world.storage.as_ref().is_some_and(|storage| {
        storage
            .lock()
            .map(|mut db| db.has_chunk(0, cx, cz))
            .unwrap_or(false)
    })
}

/// Vrai si le chunk `(cx, cz)` de l'Overworld existe déjà ; faux sans monde ouvert.
pub fn chunk_known(cx: i32, cz: i32) -> bool {
    let world = WORLD.lock().unwrap_or_else(|e| e.into_inner()).clone();
    world.is_some_and(|world| known(&world, cx, cz))
}

/// Nouvelle carte d'exploration de `destination` cherchée depuis `origin` (x, z), enregistrée ; `None` sans monde,
/// pour une destination inconnue ou sans structure trouvée.
pub fn create(destination: &str, origin: [i32; 2]) -> Option<MapData> {
    let (destination, _, kind, _) = entry(destination)?;
    let world = WORLD.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let block = crate::world::worldgen::structures::exploration::find(
        world.seed,
        destination,
        origin[0],
        origin[1],
        &|cx, cz| known(&world, cx, cz),
    )?;
    // Chambres d'épreuves : point suivi (89, -24, 647), repère en (-52, -28) sur la carte centrée en (192, 704),
    // soit le centre du chunk (88, 648). Les structures de Bedrock ont leur point suivi au centre du chunk, ou au
    // coin pour la mine, dont le repère est au coin.
    // shortcut: camp marker at the followed point, as BDS for 5 camps out of 8 (suite `cartes`, `give-15` to
    // `give-22`); BDS moves the other three by one map cell (camp of the pale garden: point z = 7454, marker
    // z = 7456 or 7457), two camps of the same shape assembled by mc-rs moving differently. Revisit with the
    // placement of the camps, by comparing the blocks of a camp generated by BDS.
    let at = if destination == "trial_chambers" {
        [(block[0] >> 4) * 16 + 8, (block[2] >> 4) * 16 + 8]
    } else {
        [block[0], block[2]]
    };
    Some(create_with_scale_ids(
        world.actor_world_start,
        map_for(block, at, kind),
    ))
}

/// Carte d'échelle 2 qui contient `block`, avec son repère `kind` en `at` (x, z), sans identifiant.
fn map_for(block: [i32; 3], at: [i32; 2], kind: u8) -> MapData {
    const SCALE: u8 = 2;
    let center = [
        center_for(block[0] as f32, SCALE),
        center_for(block[2] as f32, SCALE),
    ];
    let offset = |pos: i32, center: i32| (((pos - center) * 2) >> SCALE).clamp(-128, 127) as i8;
    let mut map = MapData::new(0, SCALE, center, 0);
    map.unlimited_tracking = true;
    map.markers.push(MapMarker {
        kind,
        rotation: 8,
        x: offset(at[0], center[0]),
        y: offset(at[1], center[1]),
        block,
    });
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Point suivi, lieu du repère, icône, centre de la carte et repère relevés sur BDS.
    type Case = ([i32; 3], [i32; 2], u8, [i32; 2], (i8, i8));

    /// Centres et repères des cartes données à l'origine sur BDS 1.26.70.3 (suite `cartes`).
    #[test]
    fn maps_match_bds() {
        let cases: [Case; 7] = [
            ([216, 64, -104], [216, -104], 4, [192, -320], (12, 108)),
            ([-120, 64, -808], [-120, -808], 15, [-320, -832], (100, 12)),
            ([5640, 64, 1832], [5640, 1832], 14, [5824, 1728], (-92, 52)),
            ([72, 64, -440], [72, -440], 19, [192, -320], (-60, -60)),
            ([89, -24, 647], [88, 648], 24, [192, 704], (-52, -28)),
            ([288, 64, -304], [288, -304], 27, [192, -320], (48, 8)),
            (
                [3709, 104, 5732],
                [3709, 5732],
                25,
                [3776, 5824],
                (-34, -46),
            ),
        ];
        for (block, at, kind, center, (x, y)) in cases {
            let map = map_for(block, at, kind);
            assert_eq!((map.scale, map.center), (2, center), "{block:?}");
            let marker = map.markers[0];
            assert_eq!(
                (marker.kind, marker.rotation, marker.x, marker.y),
                (kind, 8, x, y)
            );
        }
    }

    #[test]
    fn aux_values_round_trip() {
        assert_eq!(aux_of("buried_treasure"), Some(5));
        assert_eq!(destination_of(5), Some("buriedtreasure"));
        assert_eq!(destination_of(6), None);
        assert_eq!(destination_of(0), None);
    }
}
