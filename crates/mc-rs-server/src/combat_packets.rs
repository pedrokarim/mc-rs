//! Packets combat S→C : ActorEvent (hurt animation), SetActorMotion (knockback),
//! Respawn. Ports PMMP `vendor/pocketmine/bedrock-protocol/src/*`.

use mc_rs_proto::io::ProtoWriter;

// ── ActorEvent (S→C, 0x1B) ──────────────────────────────────────────────────

/// PMMP `ActorEvent::*` (bedrock-protocol `types/ActorEvent.php`).
pub mod actor_event {
    pub const HURT_ANIMATION: u32 = 2;
    pub const DEATH_ANIMATION: u32 = 3;
    pub const ARM_SWING: u32 = 4;
    pub const TAME_FAIL: u32 = 6;
    pub const TAME_SUCCESS: u32 = 7;
    pub const SHAKE_WET: u32 = 8;
    pub const FISH_HOOK_BUBBLE: u32 = 11;
    pub const FISH_HOOK_POSITION: u32 = 12;
    pub const FISH_HOOK_HOOK: u32 = 13;
    pub const FISH_HOOK_TEASE: u32 = 14;
    pub const RESPAWN: u32 = 18;
    pub const FIREWORK_PARTICLES: u32 = 25;
    pub const ARROW_SHAKE: u32 = 39;
    pub const EATING_ITEM: u32 = 57;
    pub const COMPLETE_TRADE: u32 = 62;
    pub const CONSUME_TOTEM: u32 = 65;
    pub const CHARGED_ITEM: u32 = 74;
    pub const DRINK_MILK: u32 = 78;
}

/// `ActorEventPacket` encoding : VarU64 actorRuntimeId, u8 eventId, VarI32 data,
/// `Optional<Vec3>` firePosition (BedrockProtocol `ActorEventPacket::encodePayload`
/// `writeOptional`, gophertunnel `actor_event.go` `OptionalFunc`). On n'envoie
/// jamais de position : octet de présence à `false`.
pub fn encode_actor_event(runtime_entity_id: u64, event_id: u32, data: i32) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(16);
    w.write_var_u64(runtime_entity_id);
    w.write_u8(event_id as u8);
    w.write_var_i32(data);
    w.write_bool(false); // firePosition absente
    w.into_bytes()
}

/// Hurt animation = `ActorEvent::HURT_ANIMATION`.
pub fn hurt_animation(runtime_entity_id: u64) -> Vec<u8> {
    encode_actor_event(runtime_entity_id, actor_event::HURT_ANIMATION, 0)
}

/// Death animation.
pub fn death_animation(runtime_entity_id: u64) -> Vec<u8> {
    encode_actor_event(runtime_entity_id, actor_event::DEATH_ANIMATION, 0)
}

// BossEvent (S→C, 0x4A) : encodeur unique dans `crate::visuals::BossEvent`.

// ── Animate (S→C, 0x2C) ─────────────────────────────────────────────────────

/// `AnimatePacket` (protocole 2225) : u8 action, VarU64 actorRuntimeId, f32 LE
/// data, swingSource optionnel (chaîne), puis main qui s'anime (`HandSlot`,
/// u8, 0 = main principale), ajoutée en 2225. Réf : PMMP
/// `AnimatePacket::encodePayload` (jusqu'à 1001), schéma Mojang
/// `AnimatePacketPayload.json`, gophertunnel `packet/animate.go`,
/// CloudburstProtocol `AnimateSerializer_v2225`.
pub fn arm_swing(runtime_entity_id: u64) -> Vec<u8> {
    arm_swing_from(runtime_entity_id, None)
}

/// Bras qui s'anime, avec la source du geste (gophertunnel `swingSourceToString` : « interact »
/// pour un clic droit sur une entité, que BDS 1.26.66.1 envoie après l'habillage d'un porte-armure).
pub fn arm_swing_from(runtime_entity_id: u64, source: Option<&str>) -> Vec<u8> {
    const ACTION_SWING_ARM: u8 = 1;
    const HAND_SLOT_MAIN: u8 = 0;
    let mut w = ProtoWriter::with_capacity(24);
    w.write_u8(ACTION_SWING_ARM);
    w.write_var_u64(runtime_entity_id);
    w.write_f32_le(0.0);
    w.write_bool(source.is_some());
    if let Some(source) = source {
        w.write_string(source);
    }
    w.write_u8(HAND_SLOT_MAIN);
    w.into_bytes()
}

// ── Respawn (S→C, 0x2D) ─────────────────────────────────────────────────────

/// PMMP `RespawnPacket::STATE_*`.
pub mod respawn_state {
    pub const SEARCHING_FOR_SPAWN: u8 = 0;
    pub const READY_TO_SPAWN: u8 = 1;
    pub const CLIENT_READY_TO_SPAWN: u8 = 2;
}

/// `RespawnPacket` : Vec3 position, u8 state, VarU64 runtime_entity_id. L'identifiant vaut 0, comme chez
/// BDS 1.26.66.1 pour les deux états envoyés (PMMP y mettait l'identifiant du joueur).
pub fn encode_respawn(position: [f32; 3], state: u8) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(16);
    w.write_f32_le(position[0]);
    w.write_f32_le(position[1]);
    w.write_f32_le(position[2]);
    w.write_u8(state);
    w.write_var_u64(0);
    w.into_bytes()
}

// ── SetActorMotion (S→C, 0x28) ──────────────────────────────────────────────
// Used to apply knockback after a hit. Protocol 944 ajoute un champ `tick` (VarU64).

/// `SetActorMotionPacket` 944 : VarU64 runtime_id, Vec3 motion, VarU64 tick.
pub fn encode_set_actor_motion(runtime_entity_id: u64, motion: [f32; 3], tick: u64) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(24);
    w.write_var_u64(runtime_entity_id);
    w.write_f32_le(motion[0]);
    w.write_f32_le(motion[1]);
    w.write_f32_le(motion[2]);
    w.write_var_u64(tick);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_event_hurt_exact_bytes() {
        // runtime_id VarU64(1) + event_id u8(2) + data VarI32(0) + firePosition
        // absente (bool false).
        assert_eq!(hurt_animation(1), vec![0x01, 0x02, 0x00, 0x00]);
    }

    #[test]
    fn respawn_len_is_correct() {
        let bytes = encode_respawn([1.0, 64.0, 2.0], respawn_state::READY_TO_SPAWN);
        // 3 f32 (12) + u8 (1) + VarU64(1) (1) = 14
        assert_eq!(bytes.len(), 14);
    }
}
