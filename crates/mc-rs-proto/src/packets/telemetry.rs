//! Statistiques du jeu (`LegacyTelemetryEvent`, S→C, 65) que BDS 1.26.66.1 envoie au joueur concerné.
//!
//! En-tête commun (schéma Mojang `LegacyTelemetryEventPacketPayload`, gophertunnel `Event`) :
//!
//! ```text
//! VarInt64  acteur visé (ActorUniqueID)
//! VarInt32  type d'événement (`LegacyTelemetryEventPacketPayload::Type`)
//! bool      Use Player ID
//! VarUInt32 rang de la variante dans `Event Data`
//! ```
//!
//! puis les champs de la variante, dans l'ordre de leur `x-ordinal-index`.

use crate::io::ProtoWriter;

/// Écrit l'en-tête commun : `kind` est la valeur de l'énumération `Type`, `variant` le rang de la variante dans
/// la liste `oneOf` de `Event Data` (les deux diffèrent à partir de `SlashCommand`).
fn header(w: &mut ProtoWriter, actor_unique_id: i64, kind: i32, variant: u32) {
    w.write_var_i64(actor_unique_id);
    w.write_var_i32(kind);
    w.write_bool(true);
    w.write_var_u32(variant);
}

/// Statistique d'un passage de portail (variante `PortalUsed`, type et rang 3), que BDS 1.26.66.1 envoie au
/// joueur juste avant le ChangeDimension d'un portail du Nether, de l'entrée dans l'End et de sa sortie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalUsedEvent {
    pub actor_unique_id: i64,
    pub from_dimension: i32,
    pub to_dimension: i32,
}

impl PortalUsedEvent {
    const PORTAL_USED: u32 = 3;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        header(
            &mut w,
            self.actor_unique_id,
            Self::PORTAL_USED as i32,
            Self::PORTAL_USED,
        );
        w.write_var_i32(self.from_dimension);
        w.write_var_i32(self.to_dimension);
        w.into_bytes()
    }
}

/// Statistique d'un portail du Nether allumé (variante `PortalCreated`, type et rang 2) : VarInt32 de la
/// dimension. BDS 1.26.66.1 l'envoie au joueur qui allume le cadre, après les blocs du portail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalBuiltEvent {
    pub actor_unique_id: i64,
    pub dimension: i32,
}

impl PortalBuiltEvent {
    const PORTAL_CREATED: u32 = 2;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(12);
        header(
            &mut w,
            self.actor_unique_id,
            Self::PORTAL_CREATED as i32,
            Self::PORTAL_CREATED,
        );
        w.write_var_i32(self.dimension);
        w.into_bytes()
    }
}

/// Mort d'un joueur (variante `PlayerDied`, type et rang 6) : type d'acteur de l'instigateur (valeur de
/// `ActorType`, 1 `Undefined` sans instigateur), sa variante (-1 sans), cause des dégâts
/// (`SharedTypes::Legacy::ActorDamageCause`) et mort pendant un raid. Quatre champs compressés (VarInt32 pour les
/// entiers). BDS 1.26.66.1 l'envoie au mort juste avant le DeathInfo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerDiedEvent {
    pub actor_unique_id: i64,
    pub instigator_actor_type: i32,
    pub instigator_variant: i32,
    pub damage_cause: i32,
    pub in_raid: bool,
}

impl PlayerDiedEvent {
    const PLAYER_DIED: u32 = 6;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        header(
            &mut w,
            self.actor_unique_id,
            Self::PLAYER_DIED as i32,
            Self::PLAYER_DIED,
        );
        w.write_var_i32(self.instigator_actor_type);
        w.write_var_i32(self.instigator_variant);
        w.write_var_i32(self.damage_cause);
        w.write_bool(self.in_raid);
        w.into_bytes()
    }
}

/// Mob tué par un joueur (variante `MobKilled`, type et rang 4) : instigateur et victime (ActorUniqueID), type
/// d'acteur de l'enfant de l'instigateur (1 `Undefined` pour un coup porté à la main ou à l'arme), cause des
/// dégâts (`ActorDamageCause`), rang et nom du marchand (-1 et vide hors villageois). Entiers compressés, dans
/// l'ordre de `x-ordinal-index`. BDS 1.26.70.3 l'envoie au tueur juste après l'ActorEvent de mort (harnais
/// `survie-combat/coups-sur-zombie`) ; le client s'en sert pour ses succès.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobKilledEvent {
    pub actor_unique_id: i64,
    pub instigator_unique_id: i64,
    pub target_unique_id: i64,
    pub instigator_child_actor_type: i32,
    pub damage_cause: i32,
    pub trade_tier: i32,
    pub trader_name: String,
}

impl MobKilledEvent {
    const MOB_KILLED: u32 = 4;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32 + self.trader_name.len());
        header(
            &mut w,
            self.actor_unique_id,
            Self::MOB_KILLED as i32,
            Self::MOB_KILLED,
        );
        w.write_var_i64(self.instigator_unique_id);
        w.write_var_i64(self.target_unique_id);
        w.write_var_i32(self.instigator_child_actor_type);
        w.write_var_i32(self.damage_cause);
        w.write_var_i32(self.trade_tier);
        w.write_string(&self.trader_name);
        w.into_bytes()
    }
}

/// Commande lancée par un joueur (variante `SlashCommand`, type 11, rang 8) : réussites, nombre d'erreurs, nom
/// de la commande et clés des messages d'erreur jointes par « ; ». BDS 1.26.66.1 l'envoie au joueur juste avant
/// le CommandOutput.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCommandEvent {
    pub actor_unique_id: i64,
    pub success_count: i32,
    pub error_count: i32,
    pub command_name: String,
    pub error_list: String,
}

impl SlashCommandEvent {
    const SLASH_COMMAND: i32 = 11;
    const VARIANT: u32 = 8;

    pub fn encode(&self) -> Vec<u8> {
        let mut w =
            ProtoWriter::with_capacity(32 + self.command_name.len() + self.error_list.len());
        header(
            &mut w,
            self.actor_unique_id,
            Self::SLASH_COMMAND,
            Self::VARIANT,
        );
        w.write_var_i32(self.success_count);
        w.write_var_i32(self.error_count);
        w.write_string(&self.command_name);
        w.write_string(&self.error_list);
        w.into_bytes()
    }
}

/// Événement de définition d'acteur déclenché sur le joueur (variante `ActorDefinition`, type 18, rang 13) : nom de
/// l'événement. BDS 1.26.70.3 l'envoie au joueur pour les événements du présage de raid (`minecraft:gain_raid_omen`,
/// `minecraft:clear_add_raid_omen`, `minecraft:trigger_raid`, `minecraft:remove_raid_trigger`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorDefinitionEvent {
    pub actor_unique_id: i64,
    pub event_name: String,
}

impl ActorDefinitionEvent {
    const ACTOR_DEFINITION: i32 = 18;
    const VARIANT: u32 = 13;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16 + self.event_name.len());
        header(
            &mut w,
            self.actor_unique_id,
            Self::ACTOR_DEFINITION,
            Self::VARIANT,
        );
        w.write_string(&self.event_name);
        w.into_bytes()
    }
}

/// Avancée d'un raid (variante `RaidUpdate`, type 19, rang 14) : vague en cours (avant son apparition, à partir de
/// 0), nombre de vagues et victoire. BDS 1.26.70.3 l'envoie au joueur à chaque vague et à la victoire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaidUpdateEvent {
    pub actor_unique_id: i64,
    pub current_wave: i32,
    pub total_waves: i32,
    pub success: bool,
}

impl RaidUpdateEvent {
    const RAID_UPDATE: i32 = 19;
    const VARIANT: u32 = 14;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        header(
            &mut w,
            self.actor_unique_id,
            Self::RAID_UPDATE,
            Self::VARIANT,
        );
        w.write_var_i32(self.current_wave);
        w.write_var_i32(self.total_waves);
        w.write_bool(self.success);
        w.into_bytes()
    }
}

/// Achievement awarded by the server (variant `Achievement`, type and rank 0): `MinecraftEventing::AchievementIds`
/// value, one byte (gophertunnel `AchievementAwardedEvent`). BDS 1.26.70.3 sends `SpawnTheWither` (62) to the player
/// who places the last block of a wither (`succes/wither-construction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchievementEvent {
    pub actor_unique_id: i64,
    pub achievement_id: u8,
}

impl AchievementEvent {
    const ACHIEVEMENT: u32 = 0;
    /// `MinecraftEventing::AchievementIds::SpawnTheWither`.
    pub const SPAWN_THE_WITHER: u8 = 62;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(12);
        header(
            &mut w,
            self.actor_unique_id,
            Self::ACHIEVEMENT as i32,
            Self::ACHIEVEMENT,
        );
        w.write_u8(self.achievement_id);
        w.into_bytes()
    }
}

/// `MinecraftEventing::InteractionType` values sent by BDS 1.26.70.3 (`succes` suite).
pub mod interaction_type {
    pub const TAMING: u8 = 2;
    pub const CURING: u8 = 3;
    pub const FEEDING: u8 = 8;
    pub const COLORING: u8 = 10;
    pub const LEASHING: u8 = 12;
    pub const TRUSTING: u8 = 15;
    pub const EQUIPPING: u8 = 17;
}

/// Player interaction with an entity (variant `Interaction`, type and rank 1): entity (ActorUniqueID, compressed),
/// interaction type (one byte), low byte of the entity's `ActorType`, its `Variant` metadata, colour (one byte), in
/// `x-ordinal-index` order (gophertunnel `EntityInteractEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntityInteractEvent {
    pub actor_unique_id: i64,
    pub interacted_unique_id: i64,
    pub interaction_type: u8,
    pub actor_type: i32,
    pub variant: i32,
    pub colour: u8,
}

impl EntityInteractEvent {
    const INTERACTION: u32 = 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        header(
            &mut w,
            self.actor_unique_id,
            Self::INTERACTION as i32,
            Self::INTERACTION,
        );
        w.write_var_i64(self.interacted_unique_id);
        w.write_u8(self.interaction_type);
        w.write_var_i32(self.actor_type);
        w.write_var_i32(self.variant);
        w.write_u8(self.colour);
        w.into_bytes()
    }
}

/// Target block hit by a player's projectile (variant `TargetBlockHit`, type 23, rank 15): redstone level given
/// by the hit, compressed. BDS 1.26.70.3 sends it to the shooter (`succes/cible-fleche`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetBlockHitEvent {
    pub actor_unique_id: i64,
    pub redstone_level: i32,
}

impl TargetBlockHitEvent {
    const TARGET_BLOCK_HIT: i32 = 23;
    const VARIANT: u32 = 15;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(12);
        header(
            &mut w,
            self.actor_unique_id,
            Self::TARGET_BLOCK_HIT,
            Self::VARIANT,
        );
        w.write_var_i32(self.redstone_level);
        w.into_bytes()
    }
}

/// Copper block waxed with honeycomb or unwaxed with an axe (variant `PlayerWaxedOrUnwaxedCopper`, type 25, rank
/// 17): numeric block ID of the block before the change, compressed (595 for `copper_block`, 599 for
/// `waxed_copper`, `succes/cire-*` and `succes/decire-hache`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaxedOrUnwaxedCopperEvent {
    pub actor_unique_id: i64,
    pub block_id: i32,
}

impl WaxedOrUnwaxedCopperEvent {
    const WAXED_OR_UNWAXED_COPPER: i32 = 25;
    const VARIANT: u32 = 17;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(12);
        header(
            &mut w,
            self.actor_unique_id,
            Self::WAXED_OR_UNWAXED_COPPER,
            Self::VARIANT,
        );
        w.write_var_i32(self.block_id);
        w.into_bytes()
    }
}

/// Item used (variant `ItemUsed`, type 31, rank 20): item network ID (int16), aux value, use method and count
/// (int32), none compressed (gophertunnel `ItemUsedEvent`). BDS 1.26.70.3 sends it with method 16 when a trial key
/// opens a vault (`succes/cle-coffre-fort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemUsedEvent {
    pub actor_unique_id: i64,
    pub item_id: i16,
    pub item_aux: i32,
    pub use_method: i32,
    pub count: i32,
}

impl ItemUsedEvent {
    const ITEM_USED: i32 = 31;
    const VARIANT: u32 = 20;
    /// Use method of a key opening a vault.
    pub const VAULT_KEY: i32 = 16;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        header(&mut w, self.actor_unique_id, Self::ITEM_USED, Self::VARIANT);
        w.write_i16_le(self.item_id);
        w.write_i32_le(self.item_aux);
        w.write_i32_le(self.use_method);
        w.write_i32_le(self.count);
        w.into_bytes()
    }
}

/// Decorated pot crafted from four pottery sherds (type 30 `CarefulRestoration`, rank 21 `Empty`): no field. BDS
/// 1.26.70.3 sends it before the crafting response, and nothing for a pot made of bricks (`succes/pot-*`).
pub fn careful_restoration_event(actor_unique_id: i64) -> Vec<u8> {
    const CAREFUL_RESTORATION: i32 = 30;
    const EMPTY: u32 = 21;
    let mut w = ProtoWriter::with_capacity(12);
    header(&mut w, actor_unique_id, CAREFUL_RESTORATION, EMPTY);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::dimension::dimension_ids;

    /// Octets d'un passage de portail relevé sur BDS 1.26.66.1 (Overworld vers Nether, 10 octets).
    #[test]
    fn portal_used_event_matches_bds() {
        let event = PortalUsedEvent {
            actor_unique_id: -17179869183,
            from_dimension: dimension_ids::OVERWORLD,
            to_dimension: dimension_ids::NETHER,
        };
        assert_eq!(
            event.encode(),
            [0xfd, 0xff, 0xff, 0xff, 0x7f, 0x06, 0x01, 0x03, 0x00, 0x02]
        );
    }

    #[test]
    fn mob_killed_event_layout() {
        let event = MobKilledEvent {
            actor_unique_id: -1,
            instigator_unique_id: -1,
            target_unique_id: 2,
            instigator_child_actor_type: 1,
            damage_cause: 2,
            trade_tier: -1,
            trader_name: String::new(),
        };
        // En-tête (acteur -1, type 4, Use Player ID, rang 4), tueur -1, victime 2, enfant 1, cause 2, rang -1,
        // nom vide.
        assert_eq!(
            event.encode(),
            [0x01, 0x08, 0x01, 0x04, 0x01, 0x04, 0x02, 0x04, 0x01, 0x00]
        );
    }

    #[test]
    fn portal_built_event_layout() {
        let event = PortalBuiltEvent {
            actor_unique_id: -1,
            dimension: dimension_ids::NETHER,
        };
        assert_eq!(event.encode(), [0x01, 0x04, 0x01, 0x02, 0x02]);
    }

    /// `/kill @s` chez BDS 1.26.66.1 : sans instigateur (1, -1), cause 13 `SelfDestruct`.
    #[test]
    fn player_died_event_layout() {
        let event = PlayerDiedEvent {
            actor_unique_id: -1,
            instigator_actor_type: 1,
            instigator_variant: -1,
            damage_cause: 13,
            in_raid: false,
        };
        assert_eq!(
            event.encode(),
            [0x01, 0x0c, 0x01, 0x06, 0x02, 0x01, 0x1a, 0x00]
        );
    }

    /// `/fill` hors du monde chez BDS 1.26.66.1 : aucune réussite, une erreur.
    #[test]
    fn slash_command_event_layout() {
        let event = SlashCommandEvent {
            actor_unique_id: -1,
            success_count: 0,
            error_count: 1,
            command_name: "fill".into(),
            error_list: "commands.fill.outOfWorld".into(),
        };
        let mut expected = vec![0x01, 0x16, 0x01, 0x08, 0x00, 0x02, 0x04];
        expected.extend_from_slice(b"fill");
        expected.push(24);
        expected.extend_from_slice(b"commands.fill.outOfWorld");
        assert_eq!(event.encode(), expected);
    }
    /// En-tête puis champs dans l'ordre du schéma Mojang 1.26.70 (`RaidUpdate.json`, `ActorDefinition.json`).
    #[test]
    fn raid_events_layout() {
        let update = RaidUpdateEvent {
            actor_unique_id: -1,
            current_wave: 2,
            total_waves: 5,
            success: false,
        };
        assert_eq!(update.encode(), [0x01, 0x26, 0x01, 0x0e, 0x04, 0x0a, 0x00]);
        let event = ActorDefinitionEvent {
            actor_unique_id: -1,
            event_name: "ab".into(),
        };
        assert_eq!(event.encode(), [0x01, 0x24, 0x01, 0x0d, 0x02, b'a', b'b']);
    }

    /// Header then fields in the order of the Mojang 1.26.70 schema and of gophertunnel.
    #[test]
    fn achievement_events_layout() {
        let interact = EntityInteractEvent {
            actor_unique_id: -1,
            interacted_unique_id: -3,
            interaction_type: interaction_type::CURING,
            actor_type: 116,
            variant: 7,
            colour: 0,
        };
        assert_eq!(
            interact.encode(),
            [0x01, 0x02, 0x01, 0x01, 0x05, 0x03, 0xe8, 0x01, 0x0e, 0x00]
        );
        let wither = AchievementEvent {
            actor_unique_id: -1,
            achievement_id: AchievementEvent::SPAWN_THE_WITHER,
        };
        assert_eq!(wither.encode(), [0x01, 0x00, 0x01, 0x00, 62]);
        let target = TargetBlockHitEvent {
            actor_unique_id: -1,
            redstone_level: 13,
        };
        assert_eq!(target.encode(), [0x01, 0x2e, 0x01, 0x0f, 0x1a]);
        let copper = WaxedOrUnwaxedCopperEvent {
            actor_unique_id: -1,
            block_id: 595,
        };
        assert_eq!(copper.encode(), [0x01, 0x32, 0x01, 0x11, 0xa6, 0x09]);
        let key = ItemUsedEvent {
            actor_unique_id: -1,
            item_id: 885,
            item_aux: 0,
            use_method: ItemUsedEvent::VAULT_KEY,
            count: 1,
        };
        assert_eq!(
            key.encode(),
            [0x01, 0x3e, 0x01, 0x14, 0x75, 0x03, 0, 0, 0, 0, 16, 0, 0, 0, 1, 0, 0, 0]
        );
        assert_eq!(careful_restoration_event(-1), [0x01, 0x3c, 0x01, 0x15]);
    }
}
