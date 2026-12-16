//! Capitaines et suiveurs des illageois : événements `minecraft:promote_to_patrol_captain`,
//! `minecraft:spawn_as_illager_captain`, `minecraft:promote_to_illager_captain` et
//! `minecraft:spawn_as_patrol_follower` du pillard et du vindicateur.
//!
//! Relevé sur BDS 1.26.70.3 (suite `patrouilles`, harnais `capitaine-pillard`, `capitaine-vindicateur`,
//! `capitaine-butin`) : le capitaine a la variante 1 et le drapeau `Captain` (82), porte la bannière sinistre
//! sur la poitrine (MobArmourEquipment) et son arme en main ; à sa mort, la bannière tombe toujours (chance 1 de
//! `slot.armor.chest`) et la table `pillager_captain` donne une fiole sinistre s'il est tué par un joueur.

use mc_rs_proto::packets::player::{ItemStack, MetadataValue};

use crate::entity_interact::state::{keys, set_meta, types};
use crate::mob_entities::{MobEntity, MobKind};

/// Drapeau d'entité `Captain` (gophertunnel `EntityDataFlagCaptain`).
const FLAG_CAPTAIN: u32 = 82;

/// Rôle d'un illageois dans un groupe.
// shortcut: le rôle ne change pas encore la marche (capitaine vers un bloc à 512 blocs, `move_to_random_block` ;
// suiveurs à 5 blocs de lui, `follow_target_leader`), à brancher avec la marche des raids vers le village.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IllagerRole {
    /// Capitaine de patrouille (`minecraft:patrol_captain`) : il marche vers un bloc au hasard
    /// (`move_to_random_block`, 512 blocs) et ses suiveurs le suivent.
    PatrolCaptain,
    /// Capitaine d'escouade (`minecraft:illager_squad_captain`) : celui de l'avant-poste, qui reste sur place.
    SquadCaptain,
    /// Suiveur de patrouille (`minecraft:patrol_follower`) : il suit le capitaine le plus proche à 5 blocs.
    PatrolFollower,
}

impl IllagerRole {
    /// Groupe de composants de la définition, gardé dans `definitions` à la sauvegarde.
    pub fn component_group(self) -> &'static str {
        match self {
            Self::PatrolCaptain => "minecraft:patrol_captain",
            Self::SquadCaptain => "minecraft:illager_squad_captain",
            Self::PatrolFollower => "minecraft:patrol_follower",
        }
    }

    pub fn from_component_group(group: &str) -> Option<Self> {
        Some(match group {
            "minecraft:patrol_captain" => Self::PatrolCaptain,
            "minecraft:illager_squad_captain" => Self::SquadCaptain,
            "minecraft:patrol_follower" => Self::PatrolFollower,
            _ => return None,
        })
    }

    pub fn is_captain(self) -> bool {
        matches!(self, Self::PatrolCaptain | Self::SquadCaptain)
    }
}

/// Illageois qui ont des capitaines (événements de `pillager.json` et `vindicator.json`).
pub fn has_captains(kind: MobKind) -> bool {
    matches!(kind, MobKind::Pillager | MobKind::Vindicator)
}

/// Rôle donné par un événement d'apparition, `None` pour un autre événement.
pub fn role_for_event(event: &str) -> Option<IllagerRole> {
    Some(match event {
        "minecraft:promote_to_patrol_captain" => IllagerRole::PatrolCaptain,
        "minecraft:spawn_as_illager_captain" | "minecraft:promote_to_illager_captain" => {
            IllagerRole::SquadCaptain
        }
        "minecraft:spawn_as_patrol_follower" => IllagerRole::PatrolFollower,
        _ => return None,
    })
}

/// Applique l'événement d'apparition `event` d'un pillard ou d'un vindicateur, après le tirage de son équipement
/// ordinaire : un capitaine reçoit l'équipement de son groupe à la place.
pub fn apply_spawn_event(mob: &mut MobEntity, event: Option<&str>, difficulty: i32) {
    if !has_captains(mob.kind) {
        return;
    }
    if let Some(role) = event.and_then(role_for_event) {
        set_role(mob, role, difficulty, &mut rand::thread_rng());
    }
}

/// Donne le rôle `role` : drapeau, variante et équipement d'un capitaine ; un suiveur promu perd son rôle de
/// suiveur (`remove` de l'événement).
pub fn set_role(mob: &mut MobEntity, role: IllagerRole, difficulty: i32, rng: &mut impl rand::Rng) {
    mob.state.illager_role = Some(role);
    if !role.is_captain() {
        return;
    }
    set_meta(
        &mut mob.base,
        keys::VARIANT,
        types::INT,
        MetadataValue::Int(1),
    );
    mob.base.set_flag_two(FLAG_CAPTAIN, true);
    let table = match mob.kind {
        MobKind::Vindicator => "minecraft:vindicator_captain_equipment",
        _ => "minecraft:pillager_captain_equipment",
    };
    mob.equipment = crate::mob_equipment::roll_equipment_table(table, difficulty, rng);
}

/// Rend le rôle d'un illageois chargé d'une sauvegarde : drapeau du capitaine, sans retirer l'équipement gardé.
pub fn restore_role(mob: &mut MobEntity, role: IllagerRole) {
    mob.state.illager_role = Some(role);
    if role.is_captain() {
        mob.base.set_flag_two(FLAG_CAPTAIN, true);
    }
}

/// Capitaine (patrouille ou escouade) ?
pub fn is_captain(mob: &MobEntity) -> bool {
    mob.state.illager_role.is_some_and(IllagerRole::is_captain)
}

/// Table de butin d'un capitaine ou d'un pillard de raid mort (`minecraft:loot` de son groupe), `None` pour un autre
/// mob. `minecraft:raid_configuration` du pillard et du vindicateur ajoute aux leurs `raider_drops` (émeraudes).
pub fn loot_table(mob: &MobEntity) -> Option<&'static str> {
    if is_captain(mob) {
        return Some("minecraft:pillager_captain");
    }
    match (mob.kind, mob.state.raid) {
        (MobKind::Pillager, Some(_)) => Some("minecraft:pillager_raid"),
        (MobKind::Vindicator, Some(_)) => Some("minecraft:vindicator_raid"),
        _ => None,
    }
}

/// Objets que le capitaine lâche toujours à sa mort : la bannière de la poitrine (`slot_drop_chance` 1), après son
/// arme (`capitaine-butin` : arbalète, bannière, puis fiole sinistre). BDS la laisse dans l'équipement envoyé à la
/// mort (MobArmourEquipment), elle est donc copiée.
pub fn death_drops(mob: &MobEntity) -> Vec<ItemStack> {
    if !is_captain(mob) {
        return Vec::new();
    }
    mob.equipment.armor[1].clone().into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captain_flag(mob: &MobEntity) -> bool {
        mob.base.metadata.iter().any(|(key, _, value)| {
            *key == keys::FLAGS_TWO
                && matches!(value, MetadataValue::Long(bits) if bits & (1 << (FLAG_CAPTAIN - 64)) != 0)
        })
    }

    #[test]
    fn patrol_captain_wears_the_banner_and_survives_a_reload() {
        let mut mob = MobEntity::spawn(MobKind::Pillager, [0.5, -60.0, 0.5]);
        apply_spawn_event(&mut mob, Some("minecraft:promote_to_patrol_captain"), 2);
        assert!(is_captain(&mob));
        assert!(captain_flag(&mob));
        assert_eq!(
            crate::entity_interact::state::meta_int(&mob.base, keys::VARIANT),
            Some(1)
        );
        let banner = mob.equipment.armor[1]
            .as_ref()
            .expect("bannière sur la poitrine");
        assert_eq!(
            crate::item_registry::item_name_by_id(banner.id),
            Some("minecraft:banner")
        );
        assert_eq!(loot_table(&mob), Some("minecraft:pillager_captain"));
        assert_eq!(death_drops(&mob).len(), 1);

        let saved = mob.save_nbt(0);
        let loaded = MobEntity::load_nbt(&saved, 0).expect("capitaine relu");
        assert_eq!(loaded.state.illager_role, Some(IllagerRole::PatrolCaptain));
        assert!(captain_flag(&loaded));
        assert!(loaded.equipment.armor[1].is_some());
    }

    #[test]
    fn follower_keeps_its_ordinary_equipment() {
        let mut mob = MobEntity::spawn(MobKind::Pillager, [0.5, -60.0, 0.5]);
        apply_spawn_event(&mut mob, Some("minecraft:spawn_as_patrol_follower"), 2);
        assert_eq!(mob.state.illager_role, Some(IllagerRole::PatrolFollower));
        assert!(!captain_flag(&mob));
        assert!(loot_table(&mob).is_none());
        assert!(death_drops(&mob).is_empty());
    }
}
