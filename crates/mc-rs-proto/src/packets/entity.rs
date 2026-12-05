//! Paquets d'interaction avec les entités : liens de monture, clic sur une
//! entité, offres de commerce.
//!
//! Formats du protocole 2193 : gophertunnel (`protocol/entity_link.go`,
//! `packet/set_actor_link.go`, `packet/interact.go`, `packet/update_trade.go`),
//! recoupés avec les captures de BDS 1.26.52.3 (`dev-docs/07-ENTITY-SYSTEM.md`).

use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

/// Type d'un lien de monture (gophertunnel `EntityLinkRemove`, `EntityLinkRider`,
/// `EntityLinkPassenger`).
pub mod link_type {
    pub const REMOVE: u8 = 0;
    /// Conducteur (premier siège) : c'est lui qui dirige la monture.
    pub const RIDER: u8 = 1;
    pub const PASSENGER: u8 = 2;
}

/// Lien entre une monture et l'entité assise dessus.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityLink {
    pub ridden_unique_id: i64,
    pub rider_unique_id: i64,
    pub link_type: u8,
    /// Montée ou descente sans animation (téléportation).
    pub immediate: bool,
    /// Le passager a lui-même demandé la montée ou la descente.
    pub rider_initiated: bool,
    pub vehicle_angular_velocity: f32,
}

impl EntityLink {
    pub fn write(&self, w: &mut ProtoWriter) {
        w.write_var_i64(self.ridden_unique_id);
        w.write_var_i64(self.rider_unique_id);
        w.write_u8(self.link_type);
        w.write_bool(self.immediate);
        w.write_bool(self.rider_initiated);
        w.write_f32_le(self.vehicle_angular_velocity);
    }
}

/// SetActorLink (S→C, 0x29) : un lien unique.
pub struct SetActorLink {
    pub link: EntityLink,
}

impl SetActorLink {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        self.link.write(&mut w);
        w.into_bytes()
    }
}

/// Action d'un paquet Interact (gophertunnel `InteractAction*`).
pub mod interact_action {
    pub const LEAVE_VEHICLE: u8 = 3;
    pub const MOUSE_OVER_ENTITY: u8 = 4;
    pub const NPC_OPEN: u8 = 5;
    pub const OPEN_INVENTORY: u8 = 6;
}

/// Interact (C→S, 0x21).
#[derive(Clone, Debug, PartialEq)]
pub struct Interact {
    pub action: u8,
    pub target_runtime_id: u64,
    /// Point visé sur l'entité, relatif à elle (survol) ; absent sinon.
    pub position: Option<[f32; 3]>,
}

impl Interact {
    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let action = reader.read_u8()?;
        let target_runtime_id = reader.read_var_u64()?;
        let position = if reader.read_bool()? {
            Some([
                reader.read_f32_le()?,
                reader.read_f32_le()?,
                reader.read_f32_le()?,
            ])
        } else {
            None
        };
        Ok(Self {
            action,
            target_runtime_id,
            position,
        })
    }
}

/// UpdateTrade (S→C, 0x50) : ouvre l'écran de commerce d'un villageois.
pub struct UpdateTrade {
    pub window_id: u8,
    /// Type de fenêtre : 15 = commerce (BDS 1.26.52.3, gophertunnel
    /// `ContainerTypeTrade`).
    pub window_type: u8,
    pub size: i32,
    pub trade_tier: i32,
    pub villager_unique_id: i64,
    pub entity_unique_id: i64,
    /// Clé de traduction du métier (`entity.villager.mason`).
    pub display_name: String,
    pub new_trade_ui: bool,
    pub demand_based_prices: bool,
    /// Offres en NBT réseau (`Recipes`, `TierExpRequirements`).
    pub offers_nbt: Vec<u8>,
}

impl UpdateTrade {
    /// `ContainerTypeTrade` (gophertunnel) ; BDS envoie la même valeur.
    pub const WINDOW_TYPE_TRADE: u8 = 15;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64 + self.offers_nbt.len());
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        w.write_var_i32(self.size);
        w.write_var_i32(self.trade_tier);
        w.write_var_i64(self.villager_unique_id);
        w.write_var_i64(self.entity_unique_id);
        w.write_string(&self.display_name);
        w.write_bool(self.new_trade_ui);
        w.write_bool(self.demand_based_prices);
        w.write_raw(&self.offers_nbt);
        w.into_bytes()
    }
}

/// UpdateEquip (S→C, 0x51) : ouvre l'inventaire d'une monture (cheval, âne, mulet, lama). Champs dans
/// l'ordre de PMMP `UpdateEquipPacket`, du schéma Mojang `UpdateEquipPacketPayload.json` (protocole 2269)
/// et de gophertunnel `packet/update_equip.go` : fenêtre (u8), type (u8), taille (VarInt32), identifiant
/// unique de l'entité (VarInt64), puis les cases d'équipement en NBT réseau, racine comprise.
pub struct UpdateEquip {
    pub window_id: u8,
    /// 12, `ContainerType::HORSE`, chez BDS 1.26.66.1 pour toutes les montures.
    pub window_type: u8,
    /// BDS 1.26.66.1 envoie 0 (`horseinv.json`).
    pub size: i32,
    pub entity_unique_id: i64,
    pub equip_nbt: Vec<u8>,
}

impl UpdateEquip {
    pub const WINDOW_TYPE_HORSE: u8 = 12;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16 + self.equip_nbt.len());
        w.write_u8(self.window_id);
        w.write_u8(self.window_type);
        w.write_var_i32(self.size);
        w.write_var_i64(self.entity_unique_id);
        w.write_raw(&self.equip_nbt);
        w.into_bytes()
    }
}

/// SyncActorProperty (S→C, 0xA5) : propriétés d'entité d'un type, envoyées au client avant ses
/// entités. Charge utile : un compound en NBT réseau, racine comprise (schéma Mojang
/// `SyncActorPropertyPacketPayload.json`, gophertunnel `packet/sync_actor_property.go`
/// `io.NBT(&pk.PropertyData, nbt.NetworkLittleEndian)`, CloudburstProtocol
/// `SyncEntityPropertySerializer_v440`). BDS 1.26.66.1 en envoie un par type juste après StartGame.
pub struct SyncActorProperty {
    pub nbt: Vec<u8>,
}

impl SyncActorProperty {
    pub fn encode(&self) -> Vec<u8> {
        self.nbt.clone()
    }
}

/// Valeurs des propriétés d'une entité (`PropertySyncData` du schéma Mojang, gophertunnel
/// `protocol.EntityProperties`) : indice dans la liste du type, VarUInt32, puis la valeur,
/// VarInt32 pour un entier, un booléen ou une énumération, f32 pour un flottant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActorProperties {
    pub ints: Vec<(u32, i32)>,
    pub floats: Vec<(u32, f32)>,
}

impl ActorProperties {
    pub fn write(&self, w: &mut ProtoWriter) {
        w.write_var_u32(self.ints.len() as u32);
        for (index, value) in &self.ints {
            w.write_var_u32(*index);
            w.write_var_i32(*value);
        }
        w.write_var_u32(self.floats.len() as u32);
        for (index, value) in &self.floats {
            w.write_var_u32(*index);
            w.write_f32_le(*value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_equip_header_matches_bds() {
        // Âne de `horseinv2.json` (BDS 1.26.66.1) : fenêtre 3, type 12, taille 0.
        let bytes = UpdateEquip {
            window_id: 3,
            window_type: UpdateEquip::WINDOW_TYPE_HORSE,
            size: 0,
            entity_unique_id: -171798691835,
            equip_nbt: vec![0x0A, 0x00, 0x00],
        }
        .encode();
        let mut r = crate::io::ProtoReader::new(&bytes);
        assert_eq!(r.read_u8().unwrap(), 3);
        assert_eq!(r.read_u8().unwrap(), 12);
        assert_eq!(r.read_var_i32().unwrap(), 0);
        assert_eq!(r.read_var_i64().unwrap(), -171798691835);
        assert_eq!(&bytes[bytes.len() - 3..], &[0x0A, 0x00, 0x00]);
    }

    #[test]
    fn actor_properties_layout() {
        let props = ActorProperties {
            ints: vec![(0, 1), (1, -1)],
            floats: vec![(2, 1.0)],
        };
        let mut w = ProtoWriter::with_capacity(16);
        props.write(&mut w);
        // 2 entiers : (0, 1) → 00 02 (zigzag), (1, -1) → 01 01 ; 1 flottant : 02 puis 1.0 LE.
        assert_eq!(
            w.into_bytes(),
            vec![2, 0, 2, 1, 1, 1, 2, 0x00, 0x00, 0x80, 0x3F]
        );
    }

    #[test]
    fn set_actor_link_bytes() {
        // Montée relevée sur BDS : bateau -25769803770, joueur -4294967295.
        let bytes = SetActorLink {
            link: EntityLink {
                ridden_unique_id: -25769803770,
                rider_unique_id: -4294967295,
                link_type: link_type::RIDER,
                immediate: false,
                rider_initiated: true,
                vehicle_angular_velocity: 0.0,
            },
        }
        .encode();
        let mut r = ProtoReader::new(&bytes);
        assert_eq!(r.read_var_i64().unwrap(), -25769803770);
        assert_eq!(r.read_var_i64().unwrap(), -4294967295);
        assert_eq!(r.read_u8().unwrap(), 1);
        assert!(!r.read_bool().unwrap());
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_f32_le().unwrap(), 0.0);
        assert!(r.read_remaining().is_empty());
    }

    #[test]
    fn interact_with_and_without_position() {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_u8(interact_action::MOUSE_OVER_ENTITY);
        w.write_var_u64(15);
        w.write_bool(true);
        w.write_f32_le(0.0);
        w.write_f32_le(0.5);
        w.write_f32_le(0.0);
        let bytes = w.into_bytes();
        let pk = Interact::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(pk.action, 4);
        assert_eq!(pk.target_runtime_id, 15);
        assert_eq!(pk.position, Some([0.0, 0.5, 0.0]));

        let bytes = [interact_action::LEAVE_VEHICLE, 15, 0];
        let pk = Interact::decode(&mut ProtoReader::new(&bytes)).unwrap();
        assert_eq!(pk.position, None);
    }
}
