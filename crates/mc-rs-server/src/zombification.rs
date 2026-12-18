//! Villageois tué par un zombie, puis zombie-villageois guéri. Relevé sur BDS 1.26.70.3 (sondes du chantier,
//! suite `zombification` du banc de parité) et dans `villager_v2.json` et `zombie_villager_v2.json` de
//! bedrock-samples 1.26.70.3.
//!
//! Conversion (`minecraft:damage_sensor` du villageois, coup fatal d'un mob de la famille `zombie`) :
//! - chance selon la difficulté : aucune en facile (0 sur 8), une sur deux en normal (5 sur 10), toujours en
//!   difficile (8 adultes et 4 petits sur 8 et 4) ;
//! - la mort se joue comme d'habitude (ActorEvent 3, équipement vidé), puis deux ticks plus tard le corps est
//!   retiré et le zombie-villageois apparaît à sa place, tourné comme lui, dans le même lot ;
//! - le zombie-villageois garde le métier (clé 2), le type de biome (43), le niveau maximal (102),
//!   l'expérience de commerce (103), l'apparence (104) et l'âge (petit : drapeau BABY et échelle 0,5).
//!
//! Guérison (`minecraft:interact` du zombie-villageois, groupe `to_villager`) :
//! - pomme d'or tenue, effet Faiblesse sur le zombie-villageois : la pomme est consommée, Faiblesse est
//!   retirée et Force ajoutée (clé 131 de 36 à 10, sans paquet MobEffect), les drapeaux SHAKING (40) et
//!   TRANSFORMING (55) sont levés, puis au tick suivant le son « remedy » est joué au centre du mob ;
//! - au terme du délai, le zombie-villageois est retiré, le villageois apparaît avec le même métier, et le son
//!   « unfect » est joué. Le villageois guéri porte les remises de guérison (clés 114 et 115 à −25 et −20,
//!   `cured_discount` des tables de commerce).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::player::MetadataValue;
use mc_rs_proto::packets::world::LevelSoundEvent;
use mc_rs_raknet::{RakNetServer, Reliability};
use rand::Rng;

use crate::connection::Connection;
use crate::effects::{EffectInstance, EffectKind};
use crate::entity_interact::state::{keys, set_meta, types, Profession, VillagerData};
use crate::mob_entities::{MobEntity, MobEntityManager, MobKind};
use crate::world::chunk_cache::ChunkCache;

/// Drapeaux levés par la guérison (gophertunnel `EntityDataFlagShaking` et `EntityDataFlagTransforming`).
pub const SHAKING: i64 = 1 << 40;
pub const TRANSFORMING: i64 = 1 << 55;

/// Remises de guérison portées par le villageois guéri (clés 114 et 115, `cured_discount` de `trade_table`).
/// Les prix les appliquent ensemble (`entity_interact::trading::Pricing`).
pub const LOW_TIER_CURED_DISCOUNT_KEY: u32 = 114;
pub const HIGH_TIER_CURED_DISCOUNT_KEY: u32 = 115;
const CURED_DISCOUNT: [i32; 2] = [-25, -20];

/// Ticks entre le coup fatal et l'apparition du zombie-villageois (13 cas sur 15 chez BDS, 0 pour les deux
/// autres).
pub const CONVERSION_DELAY_TICKS: u32 = 2;

/// Délai de la guérison (`minecraft:transformation`, `delay`) : `value` secondes, plus un tirage entre
/// `range_min` et `range_max` secondes.
const CURE_BASE_SECONDS: u32 = 100;
const CURE_EXTRA_SECONDS: std::ops::RangeInclusive<u32> = 80..=200;
/// Blocs qui accélèrent la guérison (`block_types`, `block_radius`, `block_assist_chance`,
/// `block_chance`).
const CURE_BLOCK_RADIUS: i32 = 4;
const CURE_ASSIST_CHANCE: f64 = 0.01;
const CURE_BLOCK_CHANCE: f64 = 0.3;
// shortcut: `block_max` absent de la définition, borné ici au rayon (4 blocs), à mesurer sur BDS avec une
// guérison entourée de barreaux si une partie le demande.
const CURE_BLOCK_MAX: u32 = 4;

/// Durée de la Force donnée par la guérison (`spell_effects`, 300 s).
const CURE_STRENGTH_TICKS: i32 = 300 * 20;

/// Guérison en cours d'un zombie-villageois.
#[derive(Clone, Debug)]
pub struct Cure {
    /// Ticks de jeu restants.
    pub ticks_left: u32,
    /// Le son « remedy » part au tick qui suit la pomme.
    pub remedy_due: bool,
    /// Joueur qui a donné la pomme (identifiant unique).
    pub by: i64,
}

/// Mob qui prend la place d'un corps ou d'un mob transformé : il apparaît juste après le RemoveActor, puis
/// son son éventuel est joué.
pub struct Replacement {
    pub mob: MobEntity,
    pub sound: Option<Vec<u8>>,
}

/// Famille `zombie` des définitions vanilla : zombie, momie, noyé et zombie-villageois.
pub fn zombie_family(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::ZombieVillager
    )
}

/// Chance qu'un villageois tué par un zombie se relève en zombie-villageois, par difficulté (0 paisible à
/// 3 difficile).
pub fn conversion_chance(difficulty: i32) -> f64 {
    match difficulty {
        2 => 0.5,
        3 => 1.0,
        _ => 0.0,
    }
}

/// Clés de métadonnées gardées d'une forme à l'autre.
const KEPT_KEYS: [u32; 5] = [
    keys::VARIANT,
    keys::MARK_VARIANT,
    keys::MAX_TRADE_TIER,
    keys::TRADE_EXPERIENCE,
    keys::SKIN_ID,
];

fn metadata(mob: &MobEntity, key: u32) -> Option<(u32, MetadataValue)> {
    mob.base
        .metadata
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, ty, value)| (*ty, value.clone()))
}

/// Nouveau mob à la place de `old` : même position, même orientation, même dimension, même âge.
fn successor(old: &MobEntity, kind: MobKind) -> MobEntity {
    let mut mob = if old.baby {
        MobEntity::spawn_baby(kind, old.base.position)
    } else {
        MobEntity::spawn(kind, old.base.position)
    };
    mob.base.yaw = old.base.yaw;
    mob.base.head_yaw = old.base.head_yaw;
    mob.base.body_yaw = old.base.body_yaw;
    mob.base.dimension = old.base.dimension;
    mob
}

/// Zombie-villageois qui remplace le villageois `villager` tué par un zombie. Il garde les données de
/// commerce du villageois pour les lui rendre à la guérison (`keep_level`).
pub fn zombie_from_villager(villager: &MobEntity) -> MobEntity {
    let mut zombie = successor(villager, MobKind::ZombieVillager);
    for key in KEPT_KEYS {
        if let Some((ty, value)) = metadata(villager, key) {
            set_meta(&mut zombie.base, key, ty, value);
        }
    }
    zombie.state.former_villager = villager.state.villager.clone().map(|mut data| {
        // Le lit, le poste et la cloche sont perdus avec la vie de villageois.
        let fresh = VillagerData::new(data.profession, data.wandering);
        data.workstation = None;
        data.bed = None;
        data.bell = None;
        data.trading_with = None;
        data.life = fresh.life;
        Box::new(data)
    });
    zombie
}

/// Villageois rendu par la guérison de `zombie`, avec son métier (données gardées à la conversion, sinon la
/// variante du zombie-villageois) et les remises de guérison.
pub fn cured_villager(zombie: &MobEntity) -> MobEntity {
    let mut villager = successor(zombie, MobKind::Villager);
    let variant = match metadata(zombie, keys::VARIANT) {
        Some((_, MetadataValue::Int(v))) => v,
        _ => 0,
    };
    let profession = Profession::from_variant(variant).unwrap_or(Profession::Unskilled);
    if let Some(data) = zombie.state.former_villager.as_deref() {
        villager.state.villager = Some(data.clone());
    }
    crate::entity_interact::villager_life::set_profession(&mut villager, profession);
    for key in [keys::MARK_VARIANT, keys::SKIN_ID, keys::TRADE_EXPERIENCE] {
        if let Some((ty, value)) = metadata(zombie, key) {
            set_meta(&mut villager.base, key, ty, value);
        }
    }
    if let Some(data) = villager.state.villager.as_ref() {
        let tier = MetadataValue::Int(i32::from(data.tier));
        let experience = MetadataValue::Int(data.experience);
        set_meta(&mut villager.base, keys::TRADE_TIER, types::INT, tier);
        set_meta(
            &mut villager.base,
            keys::TRADE_EXPERIENCE,
            types::INT,
            experience,
        );
    }
    for (key, discount) in [LOW_TIER_CURED_DISCOUNT_KEY, HIGH_TIER_CURED_DISCOUNT_KEY]
        .into_iter()
        .zip(CURED_DISCOUNT)
    {
        set_meta(
            &mut villager.base,
            key,
            types::INT,
            MetadataValue::Int(discount),
        );
    }
    villager
}

/// La pomme d'or soigne-t-elle ce mob : zombie-villageois sous Faiblesse, pas déjà en guérison.
pub fn can_cure(mob: &MobEntity, held: &str) -> bool {
    mob.kind == MobKind::ZombieVillager
        && held == "minecraft:golden_apple"
        && mob.effects.has(EffectKind::Weakness)
        && mob.state.cure.is_none()
}

/// Début de la guérison : Faiblesse retirée, Force ajoutée, drapeaux de tremblement. Renvoie le
/// SetActorData à diffuser (drapeaux et effets visibles dans un seul paquet, comme BDS).
pub fn start_cure(mob: &mut MobEntity, by: i64) -> Vec<u8> {
    // Les paquets propres à chaque effet sont remplacés par le SetActorData commun ci-dessous.
    let _ = crate::mob_effects::remove(mob, EffectKind::Weakness);
    let strength = EffectInstance::new(EffectKind::Strength, CURE_STRENGTH_TICKS, 0);
    let _ = crate::mob_effects::add(mob, strength);
    // shortcut: le Soin de `spell_effects` n'est pas appliqué (aucun paquet de vie chez BDS pour un
    // zombie-villageois en pleine santé), à reprendre si une guérison d'un zombie blessé est mesurée.
    mob.base.set_entity_flag(SHAKING, true);
    mob.base.set_entity_flag(TRANSFORMING, true);
    let seconds = CURE_BASE_SECONDS + rand::thread_rng().gen_range(CURE_EXTRA_SECONDS);
    mob.state.cure = Some(Cure {
        ticks_left: seconds * 20,
        remedy_due: true,
        by,
    });
    mob.base
        .metadata_delta_packet(&[keys::FLAGS, crate::mob_effects::VISIBLE_EFFECTS_KEY])
}

/// Clic d'un joueur qui tient une pomme d'or sur un zombie-villageois sous Faiblesse : la pomme est consommée
/// (`use_item`) et la guérison commence.
pub fn on_cure(ctx: &mut crate::entity_interact::Ctx, addr: SocketAddr, target: u64) {
    let Some(by) = ctx.connections.get(&addr).map(|c| c.entity_unique_id) else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let bytes = start_cure(mob, by);
    let unique = mob.base.entity_unique_id;
    ctx.consume_held(addr, 1);
    // Curing statistic, with the zombie villager's profession as variant (BDS 1.26.70.3,
    // `succes/guerison-zombie-villageois`).
    ctx.send_interaction(
        addr,
        target,
        mc_rs_proto::packets::telemetry::interaction_type::CURING,
    );
    ctx.send_viewers(
        unique,
        mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
        &bytes,
    );
}

/// Issue d'un tick de guérison.
pub enum CureTick {
    Wait,
    /// Son « remedy » à jouer dans la dimension du mob.
    Remedy(Vec<u8>),
    /// Délai écoulé : le zombie-villageois devient villageois.
    Done,
}

/// Centre du mob, où BDS joue les sons de la guérison (pieds + 0,95 pour un adulte).
fn center(mob: &MobEntity) -> [f32; 3] {
    let mut position = mob.base.position;
    position[1] += mob.box_size().1 * 0.5;
    position
}

/// Un tick de jeu d'une guérison en cours.
pub fn tick_cure(mob: &mut MobEntity, cache: &mut ChunkCache) -> CureTick {
    let position = mob.base.position;
    let sound = center(mob);
    let Some(cure) = mob.state.cure.as_mut() else {
        return CureTick::Wait;
    };
    if cure.remedy_due {
        cure.remedy_due = false;
        return CureTick::Remedy(LevelSoundEvent::world_sound("remedy", sound).encode());
    }
    let mut rng = rand::thread_rng();
    let mut step = 1;
    if rng.gen_bool(CURE_ASSIST_CHANCE) {
        step += helping_blocks(cache, position, &mut rng);
    }
    cure.ticks_left = cure.ticks_left.saturating_sub(step);
    if cure.ticks_left == 0 {
        CureTick::Done
    } else {
        CureTick::Wait
    }
}

/// Lits et barreaux de fer autour du mob qui accélèrent ce tick.
fn helping_blocks(cache: &mut ChunkCache, position: [f32; 3], rng: &mut impl Rng) -> u32 {
    let [x, y, z] = position.map(|v| v.floor() as i32);
    let mut found = 0;
    for dx in -CURE_BLOCK_RADIUS..=CURE_BLOCK_RADIUS {
        for dy in -CURE_BLOCK_RADIUS..=CURE_BLOCK_RADIUS {
            for dz in -CURE_BLOCK_RADIUS..=CURE_BLOCK_RADIUS {
                if found >= CURE_BLOCK_MAX {
                    return found;
                }
                let id = cache.get_block(x + dx, y + dy, z + dz);
                let helps = matches!(
                    crate::player::blocks::state_name(id),
                    Some("minecraft:bed" | "minecraft:iron_bars")
                );
                if helps && rng.gen_bool(CURE_BLOCK_CHANCE) {
                    found += 1;
                }
            }
        }
    }
    found
}

/// Son « unfect » de la fin de guérison, émis par le zombie-villageois.
pub fn unfect_sound(zombie: &MobEntity) -> Vec<u8> {
    LevelSoundEvent::actor_sound(
        "unfect",
        center(zombie),
        zombie.kind.actor_type(),
        zombie.base.entity_unique_id,
        zombie.baby,
    )
    .encode()
}

/// Fait apparaître le remplaçant d'un mob retiré : AddActor, attributs et équipement aux joueurs qui le
/// voient, sans le son « spawn » d'une invocation, puis son son à lui.
pub fn spawn_replacement(
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    mob_entities: &mut MobEntityManager,
    replacement: Replacement,
) {
    let Replacement { mob, sound } = replacement;
    let (targets, packets) = crate::mob_network::announce_spawn(connections, &mob);
    let dimension = mob.base.dimension;
    mob_entities.insert(mob);
    let packets: Vec<_> = packets
        .into_iter()
        .filter(|(id, _)| *id != mc_rs_proto::packets::packet_id::LEVEL_SOUND_EVENT)
        .collect();
    for addr in targets {
        let Some(conn) = connections.get_mut(&addr) else {
            continue;
        };
        for (id, payload) in &packets {
            let pkt = conn.encode_compressed_packet(*id, payload);
            let prepared = conn.prepare_for_send(pkt);
            raknet.send_to_session(&addr, prepared, Reliability::ReliableOrdered, true);
        }
    }
    if let Some(bytes) = sound {
        let payload = [(mc_rs_proto::packets::packet_id::LEVEL_SOUND_EVENT, bytes)];
        crate::send_to_dimension(connections, raknet, dimension, &payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::packets::player::entity_flags;

    fn villager(profession: Profession) -> MobEntity {
        let mut mob = MobEntity::spawn(MobKind::Villager, [0.5, 64.0, 0.5]);
        crate::entity_interact::villager_life::set_profession(&mut mob, profession);
        mob.base.yaw = 90.0;
        mob
    }

    fn int(mob: &MobEntity, key: u32) -> Option<i32> {
        match metadata(mob, key) {
            Some((_, MetadataValue::Int(v))) => Some(v),
            _ => None,
        }
    }

    #[test]
    fn chance_follows_difficulty() {
        assert_eq!(conversion_chance(0), 0.0);
        assert_eq!(conversion_chance(1), 0.0);
        assert_eq!(conversion_chance(2), 0.5);
        assert_eq!(conversion_chance(3), 1.0);
        assert!(zombie_family(MobKind::Husk) && !zombie_family(MobKind::Skeleton));
    }

    #[test]
    fn zombie_keeps_profession_and_trades_and_cure_gives_them_back() {
        let mut cleric = villager(Profession::Cleric);
        cleric.state.villager.as_mut().unwrap().experience = 12;
        cleric.state.villager.as_mut().unwrap().bed = Some([1, 64, 1]);
        let zombie = zombie_from_villager(&cleric);
        assert_eq!(zombie.kind, MobKind::ZombieVillager);
        assert_eq!(int(&zombie, keys::VARIANT), Some(7));
        assert_eq!(int(&zombie, keys::MAX_TRADE_TIER), Some(4));
        assert_eq!(zombie.base.yaw, 90.0);
        let kept = zombie.state.former_villager.as_deref().unwrap();
        assert_eq!((kept.experience, kept.bed), (12, None));

        let cured = cured_villager(&zombie);
        assert_eq!(cured.kind, MobKind::Villager);
        assert_eq!(int(&cured, keys::VARIANT), Some(7));
        assert_eq!(int(&cured, LOW_TIER_CURED_DISCOUNT_KEY), Some(-25));
        assert_eq!(int(&cured, HIGH_TIER_CURED_DISCOUNT_KEY), Some(-20));
        let data = cured.state.villager.as_ref().unwrap();
        assert_eq!((data.profession, data.experience), (Profession::Cleric, 12));
    }

    #[test]
    fn offers_cure_and_discounts_survive_a_reload() {
        let mut cleric = villager(Profession::Cleric);
        let data = cleric.state.villager.as_mut().unwrap();
        crate::entity_interact::trading::ensure_offers(data);
        let offers = data.offers.len();
        assert!(offers > 0);
        let mut zombie = zombie_from_villager(&cleric);
        zombie.state.cure = Some(Cure {
            ticks_left: 3000,
            remedy_due: false,
            by: 7,
        });
        let zombie = MobEntity::load_nbt(&zombie.save_nbt(1), 0).expect("zombie-villageois relu");
        let kept = zombie
            .state
            .former_villager
            .as_deref()
            .expect("offres gardées");
        assert_eq!(
            (kept.profession, kept.offers.len()),
            (Profession::Cleric, offers)
        );
        // BDS finit la guérison au rechargement du monde.
        let cure = zombie.state.cure.as_ref().expect("guérison gardée");
        assert_eq!((cure.ticks_left, cure.by), (1, 7));

        let cured =
            MobEntity::load_nbt(&cured_villager(&zombie).save_nbt(1), 0).expect("villageois relu");
        assert_eq!(int(&cured, LOW_TIER_CURED_DISCOUNT_KEY), Some(-25));
        assert_eq!(int(&cured, HIGH_TIER_CURED_DISCOUNT_KEY), Some(-20));
        assert_eq!(cured.state.villager.as_ref().unwrap().offers.len(), offers);
    }

    #[test]
    fn baby_stays_baby_both_ways() {
        let baby = MobEntity::spawn_baby(MobKind::Villager, [0.5, 64.0, 0.5]);
        let zombie = zombie_from_villager(&baby);
        assert!(zombie.baby && zombie.base.has_entity_flag(entity_flags::BABY));
        assert!(cured_villager(&zombie).baby);
    }

    #[test]
    fn summoned_zombie_villager_is_cured_into_its_variant() {
        let mut zombie = MobEntity::spawn(MobKind::ZombieVillager, [0.5, 64.0, 0.5]);
        set_meta(
            &mut zombie.base,
            keys::VARIANT,
            types::INT,
            MetadataValue::Int(5),
        );
        let cured = cured_villager(&zombie);
        let data = cured.state.villager.as_ref().unwrap();
        assert_eq!(data.profession, Profession::Librarian);
        assert_eq!(int(&cured, keys::MAX_TRADE_TIER), Some(4));
    }

    #[test]
    fn cure_needs_weakness_then_shakes_and_takes_three_to_five_minutes() {
        let mut zombie = MobEntity::spawn(MobKind::ZombieVillager, [0.5, 64.0, 0.5]);
        assert!(!can_cure(&zombie, "minecraft:golden_apple"));
        let weakness = EffectInstance::new(EffectKind::Weakness, 600, 0);
        let _ = crate::mob_effects::add(&mut zombie, weakness);
        assert!(can_cure(&zombie, "minecraft:golden_apple"));
        assert!(!can_cure(&zombie, "minecraft:apple"));
        start_cure(&mut zombie, -5);
        assert!(zombie.base.has_entity_flag(SHAKING));
        assert!(zombie.base.has_entity_flag(TRANSFORMING));
        assert!(!zombie.effects.has(EffectKind::Weakness));
        assert!(zombie.effects.has(EffectKind::Strength));
        let ticks = zombie.state.cure.as_ref().unwrap().ticks_left;
        assert!((3600..=6000).contains(&ticks), "{ticks}");
        assert!(!can_cure(&zombie, "minecraft:golden_apple"));
    }
}
