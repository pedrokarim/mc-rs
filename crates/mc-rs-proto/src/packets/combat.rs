//! Paquets de la santé du joueur : message de mort traduit, écran de mort, recharge d'objet.
//!
//! Formats vérifiés pour le protocole 2193 dans le schéma Mojang (`TextPacketPayload`,
//! `DeathInfoPacketPayload`, tag `v1.26.51`), gophertunnel (`text.go`, `death_info.go`,
//! `client_start_item_cooldown.go`) et PMMP (`TextPacket`, `DeathInfoPacket`,
//! `PlayerStartItemCooldownPacket`).

use crate::io::ProtoWriter;
use crate::packets::player::ItemStackWrapper;

/// Nombre maximal de paramètres d'un TextPacket traduit (gophertunnel : « too many parameters »).
pub const MAX_TEXT_PARAMETERS: usize = 4;

/// TextPacket « translate » (variante `MessageAndParams` du schéma) :
///
/// ```text
/// bool   localize (needsTranslation) = vrai
/// u8     catégorie = 2 (MessageWithParameters)
/// u8     type = 2 (translate)
/// string clé de traduction
/// varu32 n + n × string paramètres (4 au plus)
/// bool   file d'attente (2259, faux : affichage immédiat)
/// string XUID (vide), string identifiant de plateforme (vide)
/// bool   message filtré absent
/// ```
pub fn text_translation(key: &str, params: &[String]) -> Vec<u8> {
    text_with_parameters(2, key, params)
}

/// Message du juke-box au-dessus de la barre d'objets (type 4, `JukeboxPopup`), même forme que
/// [`text_translation`] : BDS 1.26.70.3 envoie « record.nowPlaying » avec le nom du morceau (suite `juke-box`).
pub fn text_jukebox_popup(key: &str, params: &[String]) -> Vec<u8> {
    text_with_parameters(4, key, params)
}

fn text_with_parameters(text_type: u8, key: &str, params: &[String]) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(32 + key.len());
    w.write_bool(true);
    w.write_u8(2);
    w.write_u8(text_type);
    w.write_string(key);
    let params = &params[..params.len().min(MAX_TEXT_PARAMETERS)];
    w.write_var_u32(params.len() as u32);
    for p in params {
        w.write_string(p);
    }
    w.write_bool(false);
    w.write_string("");
    w.write_string("");
    w.write_bool(false);
    w.into_bytes()
}

/// DeathInfo (S→C) : clé du message de mort puis ses paramètres (`string` + `varu32 n` + `n × string`).
pub fn death_info(cause_key: &str, params: &[String]) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(16 + cause_key.len());
    w.write_string(cause_key);
    w.write_var_u32(params.len() as u32);
    for p in params {
        w.write_string(p);
    }
    w.into_bytes()
}

/// PlayerStartItemCooldown (S→C) : catégorie de recharge (`ender_pearl`, `chorusfruit`…) puis
/// durée en ticks (VarInt32).
pub fn player_start_item_cooldown(category: &str, ticks: i32) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(8 + category.len());
    w.write_string(category);
    w.write_var_i32(ticks);
    w.into_bytes()
}

/// CompletedUsingItem (S→C) : le serveur termine l'usage en cours de l'objet tenu (repas, potion, lait).
/// Identifiant réseau de l'objet (int16 LE) puis méthode d'usage (int32 LE) : PMMP
/// `CompletedUsingItemPacket`, gophertunnel `CompletedUsingItem`, schéma Mojang 1.26.60
/// (`CompletedUsingItemPacketPayload` : `Item Id` int16, `Item Use Method` int32).
pub fn completed_using_item(item_id: i16, use_method: i32) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(6);
    w.write_i16_le(item_id);
    w.write_i32_le(use_method);
    w.into_bytes()
}

/// Méthodes d'usage de CompletedUsingItem (PMMP `CompletedUsingItemPacket::ACTION_*`, gophertunnel
/// `UseItem*`, qui concordent).
pub mod use_method {
    /// `ACTION_UNKNOWN` : celle que BDS envoie pour le seau de lait.
    pub const UNKNOWN: i32 = -1;
    pub const EAT: i32 = 1;
    pub const CONSUME: i32 = 3;
}

/// PlayerArmorDamage (S→C, 0x95) : liste (VarUInt32, 5 au plus) de paires case d'armure (VarInt32 :
/// 0 tête, 1 torse, 2 jambes, 3 pieds, 4 corps) et usure (int16 LE). Schéma Mojang
/// `PlayerArmorDamagePacketPayload` et `ArmorSlotAndDamagePair`, gophertunnel
/// `player_armour_damage.go`. L'usure est la valeur `Damage` atteinte par la pièce, pas l'écart : BDS
/// 1.26.66.1 envoie 1, 2, 3 puis 4 pour quatre coups de zombie sur un plastron neuf.
pub fn player_armor_damage(pairs: &[(i32, i16)]) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(1 + pairs.len() * 7);
    w.write_var_u32(pairs.len() as u32);
    for &(slot, damage) in pairs {
        w.write_var_i32(slot);
        w.write_i16_le(damage);
    }
    w.into_bytes()
}

/// Actions d'AnimatePacket : valeurs de PMMP (`AnimatePacket::ACTION_*`), gophertunnel v1.62.0 et
/// CloudburstProtocol (`AnimateSerializer_v291`), qui concordent. Le schéma Mojang ne liste que les
/// noms (`NoAction`, `Swing`, `WakeUp`, `CriticalHit`, `MagicCriticalHit`) sans leurs valeurs, et
/// la valeur 2 n'existe pas.
pub mod animate_action {
    pub const SWING_ARM: u8 = 1;
    pub const STOP_SLEEP: u8 = 3;
    pub const CRITICAL_HIT: u8 = 4;
    pub const MAGIC_CRITICAL_HIT: u8 = 5;
}

/// Animate (S→C) sans source du geste.
pub fn animate(action: u8, actor_runtime_id: u64) -> Vec<u8> {
    animate_from(action, actor_runtime_id, None)
}

/// Animate (S→C, protocole 2225) : u8 action, VarU64 acteur, f32 donnée, source du geste optionnelle
/// (chaîne : « interact », « attack »…), puis la main qui s'anime (`HandSlot`, u8, 0 = main principale),
/// ajoutée en 2225. Schéma Mojang `AnimatePacketPayload.json` (tag `v1.26.66`), gophertunnel
/// `packet/animate.go`, CloudburstProtocol `AnimateSerializer_v2225`. Sans la main, gophertunnel et le
/// client lisent au-delà de la fin du paquet.
pub fn animate_from(action: u8, actor_runtime_id: u64, source: Option<&str>) -> Vec<u8> {
    encode_animate(action, actor_runtime_id, 0.0, source)
}

/// Animate avec une donnée : BDS 1.26.66.1 met 55 dans celle du coup critique (épée comme masse).
pub fn animate_with_data(action: u8, actor_runtime_id: u64, data: f32) -> Vec<u8> {
    encode_animate(action, actor_runtime_id, data, None)
}

fn encode_animate(action: u8, actor_runtime_id: u64, data: f32, source: Option<&str>) -> Vec<u8> {
    const HAND_SLOT_MAIN: u8 = 0;
    let mut w = ProtoWriter::with_capacity(24);
    w.write_u8(action);
    w.write_var_u64(actor_runtime_id);
    w.write_f32_le(data);
    w.write_bool(source.is_some());
    if let Some(source) = source {
        w.write_string(source);
    }
    w.write_u8(HAND_SLOT_MAIN);
    w.into_bytes()
}

/// MobArmorEquipment (S→C, 0x20) : acteur puis tête, torse, jambes, pieds et corps
/// (`ItemStackWrapper`), PMMP `MobArmorEquipmentPacket`, gophertunnel v1.62.0
/// `mob_armour_equipment.go`. Le corps (armure de cheval, de loup) est vide pour un joueur.
pub fn mob_armor_equipment(actor_runtime_id: u64, armor: &[ItemStackWrapper; 4]) -> Vec<u8> {
    mob_armor_equipment_with_body(actor_runtime_id, armor, &ItemStackWrapper::air())
}

/// MobArmorEquipment avec la case du corps : armure de cheval, tapis de lama (BDS 1.26.66.1,
/// `llamainv.json`).
pub fn mob_armor_equipment_with_body(
    actor_runtime_id: u64,
    armor: &[ItemStackWrapper; 4],
    body: &ItemStackWrapper,
) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(64);
    w.write_var_u64(actor_runtime_id);
    for piece in armor {
        piece.encode_descriptor(&mut w);
    }
    body.encode_descriptor(&mut w);
    w.into_bytes()
}

/// `SetLastHurtBy` (S→C, 96) : type de l'entité qui vient de blesser le joueur, envoyé par BDS 1.26.70.3 juste
/// avant le recul (suites `survie-combat`, `entites`, `survie-deux-joueurs`). C'est le type complet, drapeaux
/// compris (zombie 199456, joueur 319), et pour un projectile celui du tireur (blaze pour sa boule de feu).
/// Schéma Mojang `SetLastHurtByPacketPayload.json` (`ActorType`, entier « Compression »), gophertunnel
/// `set_last_hurt_by.go` (VarInt signé).
pub fn set_last_hurt_by(actor_type: i32) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(5);
    w.write_var_i32(actor_type);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::ProtoReader;

    /// Octets de BDS 1.26.70.3 : zombie (`c0 ac 18`), joueur (`fe 04`), squelette (`c4 ac 88 01`).
    #[test]
    fn set_last_hurt_by_matches_bds_bytes() {
        assert_eq!(set_last_hurt_by(199_456), [0xc0, 0xac, 0x18]);
        assert_eq!(set_last_hurt_by(319), [0xfe, 0x04]);
        assert_eq!(set_last_hurt_by(1_116_962), [0xc4, 0xac, 0x88, 0x01]);
    }

    #[test]
    fn translation_layout() {
        let bytes = text_translation("death.attack.player", &["Steve".into(), "Alex".into()]);
        let mut r = ProtoReader::new(&bytes);
        assert!(r.read_bool().unwrap());
        assert_eq!(r.read_u8().unwrap(), 2);
        assert_eq!(r.read_u8().unwrap(), 2);
        assert_eq!(r.read_string().unwrap(), "death.attack.player");
        assert_eq!(r.read_var_u32().unwrap(), 2);
        assert_eq!(r.read_string().unwrap(), "Steve");
        assert_eq!(r.read_string().unwrap(), "Alex");
        assert!(!r.read_bool().unwrap(), "file d'attente (2259)");
        assert_eq!(r.read_string().unwrap(), "");
        assert_eq!(r.read_string().unwrap(), "");
        assert!(!r.read_bool().unwrap());
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn translation_caps_parameters() {
        let params: Vec<String> = (0..6).map(|i| i.to_string()).collect();
        let bytes = text_translation("k", &params);
        let mut r = ProtoReader::new(&bytes);
        r.read_bool().unwrap();
        r.read_u8().unwrap();
        r.read_u8().unwrap();
        r.read_string().unwrap();
        assert_eq!(r.read_var_u32().unwrap(), 4);
    }

    #[test]
    fn player_armor_damage_layout() {
        let bytes = player_armor_damage(&[(0, 1)]);
        let mut r = ProtoReader::new(&bytes);
        assert_eq!(r.read_var_u32().unwrap(), 1);
        assert_eq!(r.read_var_i32().unwrap(), 0);
        assert_eq!(r.read_i16_le().unwrap(), 1);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn death_info_layout() {
        let bytes = death_info("death.fell.accident.generic", &["Steve".into()]);
        let mut r = ProtoReader::new(&bytes);
        assert_eq!(r.read_string().unwrap(), "death.fell.accident.generic");
        assert_eq!(r.read_var_u32().unwrap(), 1);
        assert_eq!(r.read_string().unwrap(), "Steve");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn animate_ends_with_the_hand() {
        for (source, expected) in [(None, None), (Some("interact"), Some("interact"))] {
            let bytes = animate_from(animate_action::STOP_SLEEP, 7, source);
            let mut r = ProtoReader::new(&bytes);
            assert_eq!(r.read_u8().unwrap(), animate_action::STOP_SLEEP);
            assert_eq!(r.read_var_u64().unwrap(), 7);
            assert_eq!(r.read_f32_le().unwrap(), 0.0);
            let has_source = r.read_bool().unwrap();
            assert_eq!(has_source, expected.is_some());
            if has_source {
                assert_eq!(r.read_string().unwrap(), "interact");
            }
            assert_eq!(r.read_u8().unwrap(), 0, "main principale");
            assert_eq!(r.remaining(), 0);
        }
    }
}
