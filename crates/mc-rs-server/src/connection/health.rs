//! Santé du joueur : coups encaissés, mort, réapparition, effets, dégâts de l'environnement et
//! métadonnées. Port de PMMP `Player::attack`, `Living::attack`, `Entity::attack`,
//! `Living::applyPostDamageEffects`, `Human::applyPostDamageEffects`, `setHealth`,
//! `Player::onDeath`, `Player::actuallyRespawn`, `Entity::entityBaseTick`,
//! `Living::entityBaseTick`, `Human::entityBaseTick`, `Entity::updateFallState` et
//! `Living::onHitGround`. Le gel dans la neige poudreuse, absent de PMMP, suit Allay.

use rand::{seq::IteratorRandom, Rng};
use tracing::info;

use mc_rs_proto::packets::combat;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, player_metadata, AttributeModifier, ItemStack, ItemStackWrapper, MetadataValue,
    SetActorData,
};
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent, MobEffect};

use super::Connection;
use crate::attribute::ids;
use crate::combat_packets::{self, actor_event, respawn_state};
use crate::effects::{EffectAction, EffectInstance, EffectKind};
use crate::enchantments::EnchantmentKind;
use crate::inventory_manager::InvKey;
use crate::item_extra_data::enchantment_level;
use crate::player::damage::{
    self, Attacker, AttackerKind, DamageCause, DamageModifier, DamageSource, DefenseState,
};
use crate::player::{blocks, WorldRequest, EYE_HEIGHT, MAX_AIR_TICKS, MAX_DEAD_TICKS};
use crate::player::{PlayerState, MAX_FREEZE_TICKS};

/// Chute qui fait descendre les perroquets des épaules.
const SHOULDER_DROP_FALL: f32 = 2.0;

/// Largeur et hauteur de la boîte du joueur (PMMP `Human::getInitialSizeInfo`, 0.6 × 1.8).
const PLAYER_WIDTH: f32 = 0.6;
const PLAYER_HEIGHT: f32 = 1.8;

/// Ce qu'un joueur porte, lu pour les modificateurs de dégâts.
fn armor_piece_enchantments(stack: &ItemStack) -> Vec<(EnchantmentKind, u8)> {
    use EnchantmentKind as E;
    [
        E::Protection,
        E::FireProtection,
        E::FeatherFalling,
        E::BlastProtection,
        E::ProjectileProtection,
    ]
    .into_iter()
    .map(|kind| (kind, enchantment_level(stack, kind)))
    .filter(|(_, level)| *level > 0)
    .collect()
}

fn is_totem(stack: &ItemStack) -> bool {
    !stack.is_air()
        && crate::item_registry::item_name_by_id(stack.id) == Some("minecraft:totem_of_undying")
}

/// PMMP `Item::keepOnDeath` : NBT `minecraft:keep_on_death` non nul.
fn keeps_on_death(stack: &ItemStack) -> bool {
    crate::item_extra_data::nbt_int(stack, "minecraft:keep_on_death").unwrap_or(0) != 0
}

mod death;
mod effects;
mod hits;
mod metadata;
mod save;
mod tick;
mod vitals;

/// Hauteur de la boîte du joueur accroupi, relevée sur BDS 1.26.70.3.
const SNEAKING_HEIGHT: f32 = 1.49;
/// Modificateur de Vitesse des âmes : identifiant de Java, nom relevé tel quel sur BDS 1.26.70.3.
const SOUL_SPEED_MODIFIER_ID: &str = "87f46a96-686f-4796-b035-22e16ee9e038";
const SOUL_SPEED_MODIFIER_NAME: &str = "Sprinting speed boost";
/// Profondeur du bloc qui règle la marche (Java `getBlockPosBelowThatAffectsMyMovement`).
const SOUL_SPEED_PROBE: f32 = 0.500_001;

/// Bits de drapeaux d'entité (PMMP `EntityMetadataFlags`) ; au-delà de 63 ils vont dans `FLAGS2`.
mod flag {
    pub const ONFIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const SPRINTING: u32 = 3;
    pub const ACTION: u32 = 4;
    pub const INVISIBLE: u32 = 5;
    pub const GLIDING: u32 = 32;
    pub const BREATHING: u32 = 35;
    pub const AFFECTED_BY_GRAVITY: u32 = 49;
    pub const SPIN_ATTACK: u32 = 56;
    pub const SWIMMING: u32 = 57;
    pub const BLOCKING: u32 = 72;
}

/// `Living::syncNetworkData` : les 8 premiers effets visibles (avec bulles), triés par
/// identifiant, 6 bits d'identifiant et 1 bit « ambiant » chacun.
fn visible_effects_bits(player: &PlayerState) -> i64 {
    crate::effects::pack_visible_effects(
        player
            .effects
            .all()
            .iter()
            .filter(|e| e.visible && e.kind.has_bubbles())
            .map(|e| (e.kind.id(), e.ambient)),
    )
}

/// Hauteur annoncée par BDS 1.26.66.1 pour un point du monde dont il ne garde pas la hauteur.
const UNKNOWN_SPAWN_HEIGHT: i32 = 32_767;

/// Java `ServerPlayer::getCoprime` : un pas premier avec `count`, pour parcourir toutes les colonnes du carré
/// une fois chacune.
fn coprime_step(count: i64) -> i64 {
    if count <= 16 {
        count - 1
    } else {
        17
    }
}

/// Type complet (`ActorType`, drapeaux compris) de l'attaquant, tel que BDS l'envoie dans `SetLastHurtBy` et
/// dans la statistique `PlayerDied`.
fn attacker_actor_type(attacker: &crate::player::damage::Attacker) -> Option<i32> {
    use crate::player::damage::AttackerKind;
    match &attacker.kind {
        AttackerKind::Player { .. } => crate::actor_types::value("minecraft:player"),
        AttackerKind::Mob { actor_type } | AttackerKind::Object { actor_type } => {
            crate::actor_types::value(actor_type)
        }
        AttackerKind::Firework => crate::actor_types::value("minecraft:fireworks_rocket"),
    }
}

#[cfg(test)]
mod tests;
