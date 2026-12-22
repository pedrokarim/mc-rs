//! Mobs dans l'eau : flottaison, nage au fond et noyade, relevées sur BDS 1.26.66.1.
//!
//! Relevés (`swim.json`, `drown.json`, bassins de 3 et 2 blocs d'eau sur un monde plat) :
//! - dans l'eau, le déplacement vertical d'un tick vaut 0,8 fois celui du tick précédent, plus 0,02
//!   quand le mob nage vers le haut (`minecraft:behavior.float`) et moins 0,02 sinon. La vache lâchée au
//!   fond monte jusqu'à 0,1 bloc par tick, le zombie (sans `float`) coule à 0,1 bloc par tick ;
//! - la vache nage vers le haut 8 ticks sur 10 environ (164 fois sur 196 ticks à plus de 0,5 bloc de
//!   profondeur), seulement quand ses pieds sont à plus de 0,4 bloc sous la surface ; entre 0,35 et
//!   0,4, l'eau la freine sans la porter, au-dessus de 0,34 elle retombe comme dans l'air ;
//! - sous l'eau, sa réserve d'air (clé 7, 300 au départ) baisse d'un point par tick ; à 0, elle prend
//!   2 points de noyade (ActorEvent HURT, donnée 9) toutes les 10 ticks, le délai d'invulnérabilité ;
//!   dès que ses yeux sortent, la réserve repart à 300 et le drapeau BREATHING se lève, dans le même
//!   SetActorData. Les yeux sont à 0,85 fois la hauteur du mob : la vache (1,3 de haut) respire dès que
//!   ses pieds passent au-dessus de 1,1 bloc sous le haut du bloc d'eau.

use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use rand::Rng;

use crate::block::families::bubble::is_column;
use crate::entity::EntityBase;
use crate::mob_entities::MobKind;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Profondeur des pieds sous laquelle l'eau porte le mob (en dessus, il retombe comme dans l'air).
const WATER_PHYSICS_DEPTH: f32 = 0.35;
/// Profondeur des pieds à partir de laquelle un mob qui flotte nage vers le haut.
const FLOAT_DEPTH: f32 = 0.4;
/// Chance de nager vers le haut à chaque tick (BDS : 164 sur 196).
const FLOAT_CHANCE: f64 = 0.8;
/// Clé de métadonnée de la réserve d'air (PMMP `EntityMetadataProperties::AIR`).
pub const AIR_KEY: u32 = 7;
/// Dégâts de noyade d'un tick sans air ; le délai d'invulnérabilité les espace de 10 ticks.
pub const DROWNING_DAMAGE: f32 = 2.0;

/// Eau à cette position ; jamais dans un chunk pas encore chargé, qui n'est pas généré ici (un mob au bord du
/// terrain chargé respire et nage dans la boucle principale).
// shortcut: flowing water does not carry a mob, a bubble column does; to extend with a BDS record of a mob in a current.
pub fn is_water(cache: &ChunkCache, x: i32, y: i32, z: i32) -> bool {
    cache
        .peek_block(x, y, z)
        .is_some_and(|id| id == BLOCKS.water || is_column(id))
}

/// Profondeur des pieds sous le haut de la colonne d'eau où ils se trouvent, `None` hors de l'eau.
pub fn water_depth(cache: &mut ChunkCache, feet: [f32; 3]) -> Option<f32> {
    let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
    let mut y = feet[1].floor() as i32;
    if !is_water(cache, x, y, z) {
        return None;
    }
    while is_water(cache, x, y + 1, z) {
        y += 1;
    }
    Some((y + 1) as f32 - feet[1])
}

/// L'eau porte-t-elle le mob à cette profondeur ?
pub fn carried_by_water(depth: Option<f32>) -> bool {
    depth.is_some_and(|d| d > WATER_PHYSICS_DEPTH)
}

/// Nage vers le haut de ce tick : mob qui flotte, assez profond, et tirage de [`FLOAT_CHANCE`].
pub fn swims_up(kind: MobKind, depth: Option<f32>) -> bool {
    kind.floats()
        && depth.is_some_and(|d| d > FLOAT_DEPTH)
        && rand::thread_rng().gen_bool(FLOAT_CHANCE)
}

/// Déplacement vertical d'un tick dans l'eau : 0,8 fois celui du tick précédent, plus 0,02 en nageant vers le
/// haut, moins 0,02 sinon (vitesse limite de 0,1 bloc par tick dans les deux sens).
pub fn vertical_step(previous: f32, swimming_up: bool) -> f32 {
    previous * 0.8 + if swimming_up { 0.02 } else { -0.02 }
}

/// Réserve d'air pleine du mob, en ticks (`total_supply` de `minecraft:breathable`, en secondes).
pub fn max_air(kind: MobKind) -> i16 {
    kind.breathable()
        .map_or(300, |b| (b.total_supply * 20.0) as i16)
}

/// Un tick de respiration. Rend le SetActorData à diffuser et vrai si le mob se noie ce tick.
pub fn breathe(
    base: &mut EntityBase,
    air: &mut i16,
    kind: MobKind,
    height: f32,
    cache: &mut ChunkCache,
) -> (Option<Vec<u8>>, bool) {
    let Some(breathable) = kind.breathable() else {
        return (None, false);
    };
    let eye = [
        base.position[0],
        base.position[1] + 0.85 * height,
        base.position[2],
    ];
    let eye_in_water = is_water(
        cache,
        eye[0].floor() as i32,
        eye[1].floor() as i32,
        eye[2].floor() as i32,
    );
    // shortcut: seuls les mobs qui respirent l'air se noient ; les poissons hors de l'eau (`breathes_air` faux) ne sont pas relevés sur BDS, à mesurer avec une morue posée au sec.
    let suffocating = eye_in_water && !breathable.breathes_water;
    let flag_changed = base.set_entity_flag(entity_flags::BREATHING, !suffocating);
    let full = max_air(kind);
    let next = if suffocating { (*air - 1).max(0) } else { full };
    let air_changed = next != *air;
    *air = next;
    if air_changed {
        base.set_metadata(AIR_KEY, 1, MetadataValue::Short(next));
    }
    let packet = match (flag_changed, air_changed) {
        (false, false) => None,
        (true, true) => Some(base.metadata_delta_packet(&[0, AIR_KEY])),
        (true, false) => Some(base.metadata_delta_packet(&[0])),
        (false, true) => Some(base.metadata_delta_packet(&[AIR_KEY])),
    };
    (packet, suffocating && next == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(tag: &str) -> (ChunkCache, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc-rs-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        for y in 64..67 {
            cache.set_block(0, y, 0, BLOCKS.water);
        }
        (cache, dir)
    }

    #[test]
    fn depth_counts_from_the_top_of_the_column() {
        let (mut cache, dir) = pool("water-depth");
        assert_eq!(water_depth(&mut cache, [0.5, 64.0, 0.5]), Some(3.0));
        let shallow = water_depth(&mut cache, [0.5, 66.7, 0.5]).unwrap();
        assert!((shallow - 0.3).abs() < 1e-4);
        assert_eq!(water_depth(&mut cache, [0.5, 67.0, 0.5]), None);
        assert!(!carried_by_water(Some(0.3)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vertical_step_matches_the_cow_and_the_zombie_of_bds() {
        // Vache lâchée au fond (BDS : +0,020, +0,036, +0,049) et zombie qui coule (−0,020, −0,036).
        let up: Vec<f32> = (0..3)
            .scan(0.0, |d, _| {
                *d = vertical_step(*d, true);
                Some(*d)
            })
            .collect();
        assert!((up[0] - 0.02).abs() < 1e-6 && (up[1] - 0.036).abs() < 1e-6);
        assert!((up[2] - 0.0488).abs() < 1e-6);
        assert!((vertical_step(-0.02, false) + 0.036).abs() < 1e-6);
        let terminal = (0..200).fold(0.0, |d, _| vertical_step(d, false));
        assert!((terminal + 0.1).abs() < 1e-4);
    }

    #[test]
    fn cow_under_water_loses_one_air_per_tick_then_drowns() {
        let (mut cache, dir) = pool("water-breath");
        let mut base = crate::mob_entities::MobEntity::spawn(MobKind::Cow, [0.5, 64.0, 0.5]).base;
        let mut air = max_air(MobKind::Cow);
        assert_eq!(air, 300);
        let (packet, drowning) = breathe(&mut base, &mut air, MobKind::Cow, 1.3, &mut cache);
        assert!(packet.is_some() && !drowning);
        assert_eq!(air, 299);
        assert!(!base.has_entity_flag(entity_flags::BREATHING));
        for _ in 0..298 {
            breathe(&mut base, &mut air, MobKind::Cow, 1.3, &mut cache);
        }
        assert_eq!(air, 1);
        let (_, drowning) = breathe(&mut base, &mut air, MobKind::Cow, 1.3, &mut cache);
        assert!(drowning);
        // La tête sort : réserve pleine et drapeau levé dans le même paquet.
        base.position[1] = 66.0;
        let (packet, drowning) = breathe(&mut base, &mut air, MobKind::Cow, 1.3, &mut cache);
        assert!(packet.is_some() && !drowning);
        assert_eq!(air, 300);
        assert!(base.has_entity_flag(entity_flags::BREATHING));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zombie_breathes_water_and_does_not_float() {
        let (mut cache, dir) = pool("water-zombie");
        let mut base =
            crate::mob_entities::MobEntity::spawn(MobKind::Zombie, [0.5, 64.0, 0.5]).base;
        let mut air = max_air(MobKind::Zombie);
        let (_, drowning) = breathe(&mut base, &mut air, MobKind::Zombie, 1.9, &mut cache);
        assert!(!drowning);
        assert_eq!(air, 300);
        assert!(!MobKind::Zombie.floats());
        assert!(MobKind::Cow.floats());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
