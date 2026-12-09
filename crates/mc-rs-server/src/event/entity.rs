//! Events entité — port sélectif de `.reference/PocketMine-MP/src/event/entity/*`.

use super::Event;
use crate::cancellable_event;

/// Port de `EntityDamageEvent.php`. Cancellable + éditable (damage, baseDamage, modifiers).
pub struct EntityDamageEvent {
    pub target_entity_id: u64,
    pub cause: DamageCause,
    pub base_damage: f32,
    pub final_damage: f32,
    pub knockback: f32,
    /// Si damage via attaque d'une autre entité, son runtime_id.
    pub attacker_entity_id: Option<u64>,
    pub cancelled: bool,
}
impl Event for EntityDamageEvent {}
cancellable_event!(EntityDamageEvent);

/// Port PMMP `EntityDamageEvent::CAUSE_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageCause {
    Contact,
    EntityAttack,
    Projectile,
    Suffocation,
    Fall,
    Fire,
    FireTick,
    Lava,
    Drowning,
    BlockExplosion,
    EntityExplosion,
    Void,
    Suicide,
    Magic,
    Custom,
    Starvation,
    FallingBlock,
    /// Gel dans la neige poudreuse (absent de PMMP ; règle `freezeDamage`).
    Freezing,
    /// Effet Wither (absent de PMMP, qui compte la Magie) : BDS 1.26.66.1 met 15 dans l'ActorEvent d'un mob.
    Wither,
    /// Éclair (absent de PMMP) : BDS 1.26.66.1 met 24 dans l'ActorEvent du coup (`lightning.rs`).
    Lightning,
    /// Coup écrasant de la masse (absent de PMMP) : BDS 1.26.66.1 met 34 dans l'ActorEvent du coup, 2
    /// pour un coup de masse qui n'écrase pas.
    MaceSmash,
}

impl DamageCause {
    /// Valeur de `SharedTypes::Legacy::ActorDamageCause` (schéma Mojang), que BDS 1.26.66.1 met dans la
    /// donnée de l'ActorEvent de coup : 14 pour le poison, -1 pour `/damage` sans cause.
    pub fn actor_damage_cause(self) -> i32 {
        match self {
            Self::Contact => 1,
            Self::EntityAttack => 2,
            Self::Projectile => 3,
            Self::Suffocation => 4,
            Self::Fall => 5,
            Self::Fire => 6,
            Self::FireTick => 7,
            Self::Lava => 8,
            Self::Drowning => 9,
            Self::BlockExplosion => 10,
            Self::EntityExplosion => 11,
            Self::Void => 12,
            Self::Suicide => 13,
            Self::Magic => 14,
            Self::Starvation => 16,
            Self::FallingBlock => 19,
            Self::Freezing => 27,
            Self::Wither => 15,
            Self::Lightning => 24,
            Self::MaceSmash => 34,
            Self::Custom => -1,
        }
    }

    /// `EntityDamageEvent::canBeReducedByArmor`, pour les joueurs comme pour les mobs. Le gel (hors
    /// PMMP) traverse l'armure comme en vanilla.
    pub fn reduced_by_armor(self) -> bool {
        !matches!(
            self,
            Self::FireTick
                | Self::Suffocation
                | Self::Drowning
                | Self::Starvation
                | Self::Fall
                | Self::Void
                | Self::Magic
                | Self::Suicide
                | Self::Freezing
                | Self::Wither
        )
    }
}

/// Port de `EntityDeathEvent.php`. Porte les drops et XP drop.
pub struct EntityDeathEvent {
    pub entity_id: u64,
    pub drops: Vec<mc_rs_proto::packets::player::ItemStack>,
    pub xp_drop: u32,
}
impl Event for EntityDeathEvent {}

/// Port de `EntitySpawnEvent.php`.
pub struct EntitySpawnEvent {
    pub entity_id: u64,
    pub entity_type: String,
    pub position: [f32; 3],
}
impl Event for EntitySpawnEvent {}

/// Port de `EntityDespawnEvent.php`.
pub struct EntityDespawnEvent {
    pub entity_id: u64,
}
impl Event for EntityDespawnEvent {}

/// Port de `EntityRegainHealthEvent.php`. Cancellable.
pub struct EntityRegainHealthEvent {
    pub entity_id: u64,
    pub amount: f32,
    pub reason: RegainReason,
    pub cancelled: bool,
}
impl Event for EntityRegainHealthEvent {}
cancellable_event!(EntityRegainHealthEvent);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegainReason {
    Eating,
    Magic,
    Saturation,
    Custom,
}

/// Port de `EntityMotionEvent.php`. Cancellable.
pub struct EntityMotionEvent {
    pub entity_id: u64,
    pub motion: [f32; 3],
    pub cancelled: bool,
}
impl Event for EntityMotionEvent {}
cancellable_event!(EntityMotionEvent);

#[cfg(test)]
mod tests {
    use super::DamageCause;

    #[test]
    fn actor_damage_cause_matches_bds() {
        // Donnée de l'ActorEvent de coup relevée sur BDS 1.26.66.1 : poison (magie) et `/damage`.
        assert_eq!(DamageCause::Magic.actor_damage_cause(), 14);
        assert_eq!(DamageCause::Custom.actor_damage_cause(), -1);
        assert_eq!(DamageCause::MaceSmash.actor_damage_cause(), 34);
    }
}
