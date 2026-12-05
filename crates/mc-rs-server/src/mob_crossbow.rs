//! Arbalète des mobs (pillard), relevée sur BDS 1.26.66.1 (`ranged.json`, pillard invoqué à 8 blocs d'un
//! joueur en survie, la nuit) :
//!
//! - le chargement commence au tick de la prise de cible et dure 25 ticks : drapeau USING_ITEM (bit 4) levé,
//!   métadonnée 22 (`ChargeAmount`, octet) à `127 × t / 25` arrondi vers le bas, soit 5, 10, 15… ;
//! - sons `crossbow.loading.start`, `middle` et `end` aux ticks 4, 14 et 24, sans type d'entité, 0,95 bloc
//!   au-dessus des pieds ;
//! - au tick 25 : métadonnée 22 à 127, drapeau CHARGED (bit 27) levé, MobEquipment de l'arbalète avec
//!   `chargedItem` ; au tick suivant, USING_ITEM baissé et métadonnée 22 à 0 ;
//! - il garde la flèche une seconde (`attack_interval` de son `ranged_attack`), puis un MobEquipment sans
//!   `chargedItem` et CHARGED baissé ; au tick suivant, la flèche part et le chargement suivant commence.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use mc_rs_proto::packets::world::LevelSoundEvent;

use crate::entity::EntityBase;
use crate::mob_equipment::Equipment;

/// Durée du chargement (arbalète sans Charge rapide).
pub const CHARGE_TICKS: u32 = 25;
/// Métadonnée `ChargeAmount` (gophertunnel `EntityDataKeyChargeAmount`).
const CHARGE_AMOUNT_KEY: u32 = 22;
const TYPE_BYTE: u32 = 0;
/// Nom de la flèche chargée dans l'arbalète.
const CHARGED_ITEM: &str = "chargedItem";

/// Où en est l'arbalète.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Tick du chargement, de 1 à [`CHARGE_TICKS`].
    Charging(u32),
    /// Ticks passés arbalète chargée.
    Charged(u32),
    /// Arbalète abaissée, la flèche part au tick suivant.
    Released,
}

/// Un tick de tir : l'étape suivante, et vrai si la flèche part à ce tick. `hold` : ticks de garde de
/// l'arbalète chargée.
pub fn advance(stage: Option<Stage>, hold: u32) -> (Stage, bool) {
    match stage {
        None => (Stage::Charging(1), false),
        Some(Stage::Charging(t)) if t < CHARGE_TICKS => (Stage::Charging(t + 1), false),
        Some(Stage::Charging(_)) => (Stage::Charged(1), false),
        Some(Stage::Charged(t)) if t < hold => (Stage::Charged(t + 1), false),
        Some(Stage::Charged(_)) => (Stage::Released, false),
        Some(Stage::Released) => (Stage::Charging(1), true),
    }
}

/// Ce qu'une étape change chez les joueurs qui voient le mob.
#[derive(Default)]
pub struct Sync {
    pub packets: Vec<(u32, Vec<u8>)>,
    /// Son de chargement, à diffuser dans la dimension.
    pub sound: Option<Vec<u8>>,
}

/// Recopie l'étape dans les métadonnées et l'équipement du mob.
pub fn sync(base: &mut EntityBase, equipment: &mut Equipment, stage: Option<Stage>) -> Sync {
    let mut out = Sync::default();
    let (using, charged, amount) = match stage {
        Some(Stage::Charging(t)) => (true, t >= CHARGE_TICKS, (127 * t / CHARGE_TICKS) as u8),
        Some(Stage::Charged(_)) => (false, true, 0),
        Some(Stage::Released) | None => (false, false, 0),
    };
    let loaded = charged;
    if is_loaded(equipment) != loaded {
        if let Some(item) = equipment.mainhand.as_mut() {
            set_loaded(item, loaded);
            out.packets.push((
                packet_id::MOB_EQUIPMENT,
                equipment.mainhand_packet(base.entity_runtime_id),
            ));
        }
    }
    let mut flags_changed = base.set_entity_flag(entity_flags::USING_ITEM, using);
    flags_changed |= base.set_entity_flag(entity_flags::CHARGED, charged);
    let has_amount = base
        .metadata
        .iter()
        .any(|(k, _, _)| *k == CHARGE_AMOUNT_KEY);
    let amount_changed = (stage.is_some() || has_amount)
        && base.set_metadata(CHARGE_AMOUNT_KEY, TYPE_BYTE, MetadataValue::Byte(amount));
    let keys: &[u32] = match (flags_changed, amount_changed) {
        (false, false) => &[],
        (true, false) => &[0],
        (false, true) => &[CHARGE_AMOUNT_KEY],
        (true, true) => &[0, CHARGE_AMOUNT_KEY],
    };
    if !keys.is_empty() {
        out.packets
            .push((packet_id::SET_ACTOR_DATA, base.metadata_delta_packet(keys)));
    }
    let sound = match stage {
        Some(Stage::Charging(4)) => Some(LevelSoundEvent::CROSSBOW_LOADING_START),
        Some(Stage::Charging(14)) => Some(LevelSoundEvent::CROSSBOW_LOADING_MIDDLE),
        Some(Stage::Charging(24)) => Some(LevelSoundEvent::CROSSBOW_LOADING_END),
        _ => None,
    };
    if let (Some(sound), true) = (sound, amount_changed) {
        let feet = base.position;
        out.sound =
            Some(LevelSoundEvent::world_sound(sound, [feet[0], feet[1] + 0.95, feet[2]]).encode());
    }
    out
}

fn is_loaded(equipment: &Equipment) -> bool {
    equipment.mainhand.as_ref().is_some_and(|item| {
        crate::item_extra_data::ItemExtraData::parse(&item.extra_data).is_some_and(|d| {
            d.nbt
                .as_ref()
                .is_some_and(|nbt| nbt.contains_key(CHARGED_ITEM))
        })
    })
}

/// Flèche chargée (`chargedItem`) au format de BDS 1.26.66.1, pour un mob (`special.json`) comme
/// pour un joueur (`pcrossbow.json`) : nombre, méta, nom, `WasPickedUp`.
pub fn charged_arrow() -> NbtTag {
    let mut arrow = NbtCompound::new();
    arrow.insert("Count".into(), NbtTag::Byte(1));
    arrow.insert("Damage".into(), NbtTag::Short(0));
    arrow.insert("Name".into(), NbtTag::String("minecraft:arrow".into()));
    arrow.insert("WasPickedUp".into(), NbtTag::Byte(0));
    NbtTag::Compound(arrow)
}

fn set_loaded(item: &mut mc_rs_proto::packets::player::ItemStack, loaded: bool) {
    crate::item_extra_data::edit_nbt(item, |nbt| {
        if loaded {
            nbt.insert(CHARGED_ITEM.into(), charged_arrow());
        } else {
            nbt.remove(CHARGED_ITEM);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_follows_bds() {
        let mut stage = None;
        let mut shots = Vec::new();
        for tick in 1..=100 {
            let (next, shoot) = advance(stage, 20);
            if shoot {
                shots.push(tick);
            }
            stage = Some(next);
        }
        // 25 ticks de chargement, 20 de garde, un d'arbalète abaissée, la flèche au suivant : 2,35 s par tir.
        assert_eq!(shots, vec![47, 93]);
    }

    #[test]
    fn charge_amount_matches_bds() {
        let amounts: Vec<u32> = [1, 4, 13, 14, 24, 25]
            .iter()
            .map(|t| 127 * t / CHARGE_TICKS)
            .collect();
        assert_eq!(amounts, vec![5, 20, 66, 71, 121, 127]);
    }
}
