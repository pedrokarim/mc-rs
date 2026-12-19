//! Effets de statut sur les mobs (`/effect`), relevés sur BDS 1.26.66.1 (`effects.json` : une vache puis un
//! zombie reçoivent Vitesse, Poison, Régénération, Invisibilité, Dégâts et Soin instantanés, Wither) :
//!
//! - tout effet actif apparaît dans la métadonnée 131 (`VISIBLE_MOB_EFFECTS`), effets instantanés compris
//!   pendant le tick où ils agissent ; Invisibilité lève en plus le drapeau INVISIBLE ;
//! - Vitesse et Lenteur donnent un paquet MobEffect (ajout, retrait) et un UpdateAttributes de
//!   `minecraft:movement` qui porte le modificateur de Java (« MovementSpeed » +0,2 par niveau,
//!   « MovementSlowdown » −0,15 par niveau, multiplication du total) ; Poison, Régénération, Invisibilité
//!   et Wither n'en donnent aucun. Les sondes `cx-chute-bds` et `cx-reactions-bds` relèvent aussi
//!   MobEffect pour Chute lente et Tissage.
//! - Poison, Wither et Régénération agissent au rythme de PMMP (`EffectManager::tick`) : poison I toutes les
//!   25 ticks dès le 20e, 1 point avec l'ActorEvent HURT de cause 14 ; Wither de cause 15, armure ignorée ;
//!   Régénération II dès le premier tick puis toutes les 25 ticks, sans ActorEvent ;
//! - un mort-vivant (famille `undead`) ignore Poison et Régénération (aucune métadonnée), Dégâts
//!   instantanés le soignent et Soin instantané lui retire 4 points par niveau, sans ActorEvent.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, AttributeModifier, MetadataValue, PlayerAttribute, UpdateAttributes,
};
use mc_rs_proto::packets::world::MobEffect;

use crate::effects::{EffectAction, EffectInstance, EffectKind};
use crate::event::entity::DamageCause;
use crate::mob_entities::{MobEntity, MobKind};

/// Métadonnée des effets visibles.
pub const VISIBLE_EFFECTS_KEY: u32 = 131;
/// Identifiants des modificateurs de vitesse, ceux de Java, relevés tels quels chez BDS.
const SPEED_MODIFIER_ID: &str = "91aeaa56-376b-4498-935b-2f7f68070635";
const SLOWNESS_MODIFIER_ID: &str = "7107de5e-7ce8-4030-940e-514c1f160890";
/// `AttributeModifierOperation::OPERATION_MULTIPLY_TOTAL`, opérande relevée sur BDS.
const MULTIPLY_TOTAL: i32 = 2;
const MODIFIER_OPERAND: i32 = 2;

/// Ce qu'un ajout, un retrait ou un tick d'effet demande au propriétaire du mob.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Paquet pour les joueurs qui voient le mob.
    Packet(u32, Vec<u8>),
    /// Coup, avec son ActorEvent HURT.
    Damage(f32, DamageCause),
    /// Perte de vie sans ActorEvent (Soin instantané sur un mort-vivant).
    Harm(f32),
    Heal(f32),
}

/// Effet refusé par l'espèce.
fn immune(mob: &MobEntity, kind: EffectKind) -> bool {
    match (mob.kind, kind) {
        (MobKind::Slime, EffectKind::Oozing) | (MobKind::Silverfish, EffectKind::Infested) => true,
        (kind, EffectKind::Poison | EffectKind::Regeneration) => kind.is_undead(),
        _ => false,
    }
}

/// `/effect` on a mob. `None` if the species is immune to the effect.
pub fn add(mob: &mut MobEntity, effect: EffectInstance) -> Option<Vec<Step>> {
    add_scaled(mob, effect, 1.0)
}

/// [`add`] with an instant effect at `potency` (0.5 from an effect cloud, as for a player).
pub fn add_scaled(
    mob: &mut MobEntity,
    mut effect: EffectInstance,
    potency: f32,
) -> Option<Vec<Step>> {
    if immune(mob, effect.kind) {
        return None;
    }
    if effect.kind.is_instant() {
        // Visible un tick, le temps d'agir (`tick` le retire sans le rejouer).
        effect.duration_ticks = 1;
    }
    let action = mob.effects.add(effect.clone());
    let mut steps = Vec::new();
    if effect.kind.is_instant() {
        instant(mob, &effect, potency, &mut steps);
    }
    match action {
        EffectAction::Added {
            effect,
            replaced: None,
        } => changed(mob, &effect, Some(MobEffect::EVENT_ADD), &mut steps),
        // An effect given again is announced even when it did not change (BDS 1.26.70.3, suite
        // `commandes-effect`: `/effect @e speed 5` on an armor stand with 28 s of speed left).
        EffectAction::Added { effect, .. } | EffectAction::Refreshed(effect) => {
            changed(mob, &effect, Some(MobEffect::EVENT_MODIFY), &mut steps)
        }
        _ => {}
    }
    Some(steps)
}

/// Puts an effect on a mob from the world (splash potion, effect cloud with an instant effect at `potency`) and
/// broadcasts what follows: packets to the players who see it, then hits. True if a hit landed.
pub fn apply_from_world(
    world: &mut crate::player::world::World,
    runtime_id: u64,
    effect: EffectInstance,
    potency: f32,
) -> bool {
    let Some(outcome) = world.mob_entities.add_effect(runtime_id, effect, potency) else {
        return false;
    };
    for (id, bytes) in &outcome.packets {
        crate::broadcast_entity_packet_culled(
            world.connections,
            world.raknet,
            runtime_id as i64,
            *id,
            bytes,
        );
    }
    let mut landed = false;
    for (amount, cause) in outcome.damage {
        landed |= crate::apply_mob_damage_broadcast(
            world.mob_entities,
            world.connections,
            world.raknet,
            world.item_entities,
            runtime_id,
            amount,
            None,
            cause,
        );
    }
    landed
}

/// Retire un effet ; `None` s'il n'était pas actif.
pub fn remove(mob: &mut MobEntity, kind: EffectKind) -> Option<Vec<Step>> {
    let Some(EffectAction::Removed(effect)) = mob.effects.remove(kind) else {
        return None;
    };
    let mut steps = Vec::new();
    changed(mob, &effect, Some(MobEffect::EVENT_REMOVE), &mut steps);
    Some(steps)
}

/// Un tick de jeu : effets instantanés retirés, puis décompte et action des autres.
pub fn tick(mob: &mut MobEntity) -> Vec<Step> {
    let mut steps = Vec::new();
    if mob.effects.all().is_empty() {
        return steps;
    }
    let instants: Vec<EffectKind> = mob
        .effects
        .all()
        .iter()
        .filter(|e| e.kind.is_instant())
        .map(|e| e.kind)
        .collect();
    for kind in instants {
        if let Some(mut s) = remove(mob, kind) {
            steps.append(&mut s);
        }
    }
    let (health, max) = health(mob);
    for action in mob.effects.tick(health, max) {
        match action {
            EffectAction::Damage { amount, wither, .. } => {
                let cause = if wither {
                    DamageCause::Wither
                } else {
                    DamageCause::Magic
                };
                steps.push(Step::Damage(amount, cause));
            }
            EffectAction::Heal(amount) => steps.push(Step::Heal(amount)),
            EffectAction::Removed(effect) => {
                changed(mob, &effect, Some(MobEffect::EVENT_REMOVE), &mut steps)
            }
            // A hidden effect takes over.
            EffectAction::Added { effect, .. } => {
                changed(mob, &effect, Some(MobEffect::EVENT_MODIFY), &mut steps)
            }
            _ => {}
        }
    }
    steps
}

/// Facteur de vitesse de marche des effets actifs (multiplication du total, comme le modificateur de BDS).
pub fn speed_factor(mob: &MobEntity) -> f32 {
    modifiers(mob)
        .iter()
        .fold(1.0, |f, m| f * (1.0 + m.amount))
        .max(0.0)
}

fn health(mob: &MobEntity) -> (f32, f32) {
    mob.base
        .attributes
        .iter()
        .find(|a| a.name == "minecraft:health")
        .map_or((0.0, 0.0), |a| (a.current, a.max))
}

/// Dégâts et Soin instantanés, inversés pour un mort-vivant (`Effect::applyEffect`).
fn instant(mob: &MobEntity, effect: &EffectInstance, potency: f32, steps: &mut Vec<Step>) {
    let amp = u32::from(effect.amplifier).min(24);
    let undead = mob.kind.is_undead();
    let harm = (6u32 << amp) as f32 * potency;
    let heal = (4u32 << amp) as f32 * potency;
    match (effect.kind, undead) {
        (EffectKind::InstantDamage, false) => steps.push(Step::Damage(harm, DamageCause::Magic)),
        (EffectKind::InstantDamage, true) | (EffectKind::InstantHealth, false) => {
            steps.push(Step::Heal(heal))
        }
        (EffectKind::InstantHealth, true) => steps.push(Step::Harm(heal)),
        _ => {}
    }
}

/// Modificateurs de vitesse des effets actifs.
fn modifiers(mob: &MobEntity) -> Vec<AttributeModifier> {
    mob.effects
        .all()
        .iter()
        .filter_map(|e| {
            let level = e.effect_level() as f32;
            let (id, name, amount) = match e.kind {
                EffectKind::Speed => (SPEED_MODIFIER_ID, "MovementSpeed", 0.2 * level),
                EffectKind::Slowness => (SLOWNESS_MODIFIER_ID, "MovementSlowdown", -0.15 * level),
                _ => return None,
            };
            Some(AttributeModifier {
                id: id.to_string(),
                name: name.to_string(),
                amount,
                operation: MULTIPLY_TOTAL,
                operand: MODIFIER_OPERAND,
                serializable: false,
            })
        })
        .collect()
}

/// Effet ajouté ou retiré : métadonnées, et pour la vitesse MobEffect puis attribut.
fn changed(mob: &mut MobEntity, effect: &EffectInstance, event: Option<u8>, steps: &mut Vec<Step>) {
    let runtime_id = mob.base.entity_runtime_id;
    let speed = matches!(effect.kind, EffectKind::Speed | EffectKind::Slowness);
    let send_effect = speed || matches!(effect.kind, EffectKind::SlowFalling | EffectKind::Weaving);
    if let (true, Some(event_id)) = (send_effect, event) {
        // A REMOVE keeps the remaining duration, as for a player (BDS 1.26.70.3, suite `commandes-effect`).
        let packet = effect.packet(runtime_id, event_id, 0);
        steps.push(Step::Packet(packet_id::MOB_EFFECT, packet.encode()));
    }
    let bits = crate::effects::pack_visible_effects(
        mob.effects
            .all()
            .iter()
            .filter(|e| e.visible)
            .map(|e| (e.kind.id(), e.ambient)),
    );
    mob.base
        .set_metadata(VISIBLE_EFFECTS_KEY, 7, MetadataValue::Long(bits));
    let invisible = mob.effects.has(EffectKind::Invisibility);
    let keys: &[u32] = if mob.base.set_entity_flag(entity_flags::INVISIBLE, invisible) {
        &[0, VISIBLE_EFFECTS_KEY]
    } else {
        &[VISIBLE_EFFECTS_KEY]
    };
    steps.push(Step::Packet(
        packet_id::SET_ACTOR_DATA,
        mob.base.metadata_delta_packet(keys),
    ));
    if speed {
        let base = mob.kind.movement_speed();
        let value = base * speed_factor(mob);
        if let Some(attr) = mob
            .base
            .attributes
            .iter_mut()
            .find(|a| a.name == "minecraft:movement")
        {
            attr.current = value;
        }
        let packet = UpdateAttributes {
            runtime_entity_id: runtime_id,
            attributes: vec![PlayerAttribute {
                name: "minecraft:movement".to_string(),
                min: 0.0,
                max: f32::MAX,
                current: value,
                default: base,
                modifiers: modifiers(mob),
            }],
            tick: 0,
        };
        steps.push(Step::Packet(packet_id::UPDATE_ATTRIBUTES, packet.encode()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_entities::MobKind;

    fn has_packet(steps: &[Step], id: u32) -> bool {
        steps
            .iter()
            .any(|s| matches!(s, Step::Packet(p, _) if *p == id))
    }

    #[test]
    fn speed_sends_mob_effect_and_modified_movement() {
        let mut cow = MobEntity::spawn(MobKind::Cow, [0.5, 64.0, 0.5]);
        let steps = add(&mut cow, EffectInstance::new(EffectKind::Speed, 80, 1)).unwrap();
        assert!(has_packet(&steps, packet_id::MOB_EFFECT));
        assert!(has_packet(&steps, packet_id::UPDATE_ATTRIBUTES));
        // Vitesse II : 0,25 × 1,4 = 0,35, comme chez BDS.
        assert!((speed_factor(&cow) - 1.4).abs() < 1e-6);
        assert!(cow
            .base
            .metadata
            .iter()
            .any(|(k, _, v)| *k == VISIBLE_EFFECTS_KEY && *v == MetadataValue::Long(2)));
        for _ in 0..79 {
            assert!(!has_packet(&tick(&mut cow), packet_id::MOB_EFFECT));
        }
        assert!(has_packet(&tick(&mut cow), packet_id::MOB_EFFECT));
        assert_eq!(speed_factor(&cow), 1.0);
    }

    #[test]
    fn poison_ticks_like_bds_without_mob_effect_packet() {
        let mut cow = MobEntity::spawn(MobKind::Cow, [0.5, 64.0, 0.5]);
        let steps = add(&mut cow, EffectInstance::new(EffectKind::Poison, 120, 0)).unwrap();
        assert!(!has_packet(&steps, packet_id::MOB_EFFECT));
        let hits: Vec<usize> = (1..=120)
            .filter(|_| tick(&mut cow).contains(&Step::Damage(1.0, DamageCause::Magic)))
            .collect();
        // BDS : premier coup 20 ticks après l'ajout, puis toutes les 25 ticks, 4 coups en 6 s.
        assert_eq!(hits, vec![21, 46, 71, 96]);
    }

    #[test]
    fn undead_ignores_poison_and_inverts_instant_effects() {
        let mut zombie = MobEntity::spawn(MobKind::Zombie, [0.5, 64.0, 0.5]);
        assert!(add(&mut zombie, EffectInstance::new(EffectKind::Poison, 60, 0)).is_none());
        assert!(add(
            &mut zombie,
            EffectInstance::new(EffectKind::Regeneration, 60, 1)
        )
        .is_none());
        let harm = add(
            &mut zombie,
            EffectInstance::new(EffectKind::InstantDamage, 20, 0),
        )
        .unwrap();
        assert!(harm.contains(&Step::Heal(4.0)));
        let heal = add(
            &mut zombie,
            EffectInstance::new(EffectKind::InstantHealth, 20, 0),
        )
        .unwrap();
        assert!(heal.contains(&Step::Harm(4.0)));
        // Visibles un tick, puis retirés sans agir de nouveau.
        let next = tick(&mut zombie);
        assert!(!next
            .iter()
            .any(|s| matches!(s, Step::Heal(_) | Step::Harm(_))));
        assert!(zombie.effects.all().is_empty());
        let wither = add(&mut zombie, EffectInstance::new(EffectKind::Wither, 60, 0)).unwrap();
        assert!(!has_packet(&wither, packet_id::MOB_EFFECT));
        let first = (1..=60)
            .position(|_| tick(&mut zombie).contains(&Step::Damage(1.0, DamageCause::Wither)))
            .unwrap();
        assert_eq!(
            first, 20,
            "premier coup de Wither 1 s après l'ajout, comme chez BDS"
        );
    }
}
