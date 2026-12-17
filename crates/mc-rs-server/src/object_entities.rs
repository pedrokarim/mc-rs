//! Entités non vivantes vues par les commandes : TNT amorcée et blocs qui tombent (`block::entities`), cristaux
//! de l'End (`dragon_fight_manager`), orbes d'XP (`passive_entities`), projectiles et fusées (`projectile`),
//! éclairs (`lightning`). Les wagonnets sont des mobs et passent par la liste des mobs.
//!
//! Les commandes ne tiennent pas ces gestionnaires : la boucle principale recopie à chaque tick la liste de ces
//! entités dans `CommandState::objects`, que les sélecteurs lisent, et applique au tick suivant ce que les
//! commandes ont demandé (`CommandState::object_actions`). BDS 1.26.66.1 : `@e[type=tnt]`, `/kill`, `/tp` et
//! `/execute as` les voient toutes ; `/kill` ne fait partir que le RemoveActor, sans explosion ni effet.

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_command::selector::SelectorEntity;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::MoveActorAbsolute;
use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;

/// Une entité non vivante, telle que les sélecteurs la voient.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectEntity {
    pub runtime_id: u64,
    pub actor_type: &'static str,
    /// Pieds.
    pub position: [f32; 3],
    pub dimension: i32,
    /// Largeur et hauteur de la boîte.
    pub size: [f32; 2],
}

/// Demande d'une commande sur une entité non vivante, appliquée par la boucle principale.
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectAction {
    Kill(u64),
    Teleport {
        runtime_id: u64,
        feet: [f32; 3],
    },
    /// `/damage` par le feu sur un wagonnet à TNT : la mèche s'allume (`tnt_minecart.rs`).
    PrimeTntMinecart(u64),
}

/// Nom anglais des entités non vivantes (`en_US.lang` de BDS 1.26.66.1), que BDS donne dans ses réponses
/// (« [Experience Orb] » devant le texte de `/execute as @e[type=xp_orb] run say`).
pub fn display_name(actor_type: &str) -> Option<&'static str> {
    Some(match actor_type.strip_prefix("minecraft:")? {
        "tnt" => "Block of TNT",
        "falling_block" => "Falling Block",
        "ender_crystal" => "Ender Crystal",
        "xp_orb" => "Experience Orb",
        "arrow" => "Arrow",
        "snowball" => "Snowball",
        "egg" => "Egg",
        "ender_pearl" => "Ender Pearl",
        "xp_bottle" => "Bottle o' Enchanting",
        "splash_potion" => "Potion",
        "lingering_potion" => "Lingering Potion",
        "thrown_trident" => "Trident",
        "fireworks_rocket" => "Firework Rocket",
        "lightning_bolt" => "Lightning Bolt",
        "ominous_item_spawner" => "Ominous Item Spawner",
        "wind_charge_projectile" | "breeze_wind_charge_projectile" => "Wind Charge",
        "fireball" => "Fireball",
        "small_fireball" => "Small Fireball",
        "dragon_fireball" => "Dragon Fireball",
        "shulker_bullet" => "Shulker Bullet",
        "wither_skull" | "wither_skull_dangerous" => "Wither Skull",
        _ => return None,
    })
}

/// L'entité vue par un sélecteur : type, familles et nom de sa définition.
pub fn selector_entity(object: &ObjectEntity) -> SelectorEntity {
    let mut entity = SelectorEntity::new(object.runtime_id, object.actor_type, object.position);
    entity.unique_id = object.runtime_id as i64;
    entity.dimension = object.dimension;
    entity.size = object.size;
    entity.families = crate::entities_vanilla::families(object.actor_type).to_vec();
    entity.display = display_name(object.actor_type).map(str::to_string);
    entity
}

/// Points de vie d'une orbe d'XP et d'un objet au sol (Java `ExperienceOrb`, `ItemEntity` : 5).
const BLASTABLE_HEALTH: f32 = 5.0;

/// Explosion en `center` : les orbes d'XP et les objets au sol que ses dégâts tuent disparaissent. BDS 1.26.66.1 :
/// orbe à 4,5 blocs d'une TNT et objet au sol sous un wagonnet à TNT retirés au tick de l'explosion (harnais
/// `invocations/selecteurs-objets` et `wagonnet-tnt-chute-4`).
pub fn blast(
    dimension: i32,
    center: [f32; 3],
    radius: f32,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
    item_entities: &mut crate::item_entities::ItemEntityManager,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
) {
    let explosion = crate::explosion::Explosion {
        radius,
        ..crate::explosion::Explosion::new(crate::explosion::ExplosionSource::Tnt, center)
    };
    let kills = |position: [f32; 3]| {
        explosion
            .entity_damage(position)
            .is_some_and(|damage| damage >= BLASTABLE_HEALTH)
    };
    let orbs: Vec<u64> = passive_entities
        .xp_orbs
        .values()
        .filter(|orb| orb.dimension == dimension && kills(orb.position))
        .map(|orb| orb.entity_runtime_id)
        .collect();
    for runtime_id in orbs {
        if let Some(orb) = passive_entities.xp_orbs.remove(&runtime_id) {
            crate::broadcast_entity_remove_culled(
                connections,
                raknet,
                orb.entity_unique_id,
                &orb.remove_packet(),
            );
        }
    }
    let items: Vec<u64> = item_entities
        .all()
        // Les drops de l'explosion elle-même, apparus dans le même tick, restent (harnais `evenements/summon-tnt`).
        .filter(|item| item.age_ticks > 0 && item.dimension == dimension && kills(item.position))
        .map(|item| item.entity_runtime_id)
        .collect();
    for runtime_id in items {
        if let Some(item) = item_entities.remove(runtime_id) {
            crate::broadcast_entity_remove_culled(
                connections,
                raknet,
                item.entity_unique_id,
                &item.remove_packet(),
            );
        }
    }
}

/// Les gestionnaires des entités non vivantes.
pub struct Stores<'a> {
    pub block_entities: &'a mut crate::block::entities::BlockEntities,
    pub dragon_fight: &'a mut crate::dragon_fight_manager::DragonFightManager,
    pub passive_entities: &'a mut crate::passive_entities::PassiveEntityManager,
    pub projectiles: &'a mut crate::projectile::ProjectileManager,
    pub lightning: &'a mut crate::lightning::Lightning,
    pub ominous_item_spawners: &'a mut crate::ominous_item_spawner::OminousItemSpawnerManager,
}

impl Stores<'_> {
    /// Toutes les entités non vivantes, puis celles que `/summon` a demandées et qui n'existent pas encore.
    pub fn snapshot(&self, summons: &[crate::summon::Summon]) -> Vec<SelectorEntity> {
        let mut objects = self.block_entities.objects();
        objects.extend(self.dragon_fight.crystals().iter().map(|c| ObjectEntity {
            runtime_id: c.runtime_id,
            actor_type: "minecraft:ender_crystal",
            position: c.position,
            dimension: c.dimension,
            size: [2.0, 2.0],
        }));
        objects.extend(
            self.passive_entities
                .xp_orbs
                .values()
                .map(|orb| ObjectEntity {
                    runtime_id: orb.entity_runtime_id,
                    actor_type: "minecraft:xp_orb",
                    position: orb.position,
                    dimension: orb.dimension,
                    size: [0.25, 0.25],
                }),
        );
        objects.extend(self.projectiles.objects());
        objects.extend(self.lightning.objects());
        objects.extend(self.ominous_item_spawners.objects());
        objects.extend(summons.iter().map(crate::summon::Summon::object));
        objects.iter().map(selector_entity).collect()
    }

    /// Applique les demandes des commandes depuis le dernier tick.
    pub fn apply(
        &mut self,
        actions: Vec<ObjectAction>,
        connections: &mut HashMap<SocketAddr, Connection>,
        raknet: &mut RakNetServer,
        tnt_minecarts: &mut crate::tnt_minecart::TntMinecarts,
    ) {
        for action in actions {
            match action {
                ObjectAction::Kill(runtime_id) => self.kill(runtime_id, connections, raknet),
                ObjectAction::Teleport { runtime_id, feet } => {
                    self.teleport(runtime_id, feet, connections, raknet)
                }
                ObjectAction::PrimeTntMinecart(runtime_id) => {
                    tnt_minecarts.request_prime(runtime_id)
                }
            }
        }
    }

    fn kill(
        &mut self,
        runtime_id: u64,
        connections: &mut HashMap<SocketAddr, Connection>,
        raknet: &mut RakNetServer,
    ) {
        if let Some(out) = self.block_entities.remove(runtime_id) {
            crate::send_to_dimension(connections, raknet, out.dimension, &out.packets);
        } else if self.dragon_fight.on_crystal_destroyed(runtime_id).is_some() {
            let remove = mc_rs_proto::packets::player::RemoveEntity {
                entity_unique_id: runtime_id as i64,
            }
            .encode();
            crate::broadcast_entity_remove_culled(connections, raknet, runtime_id as i64, &remove);
        } else if let Some(orb) = self.passive_entities.xp_orbs.remove(&runtime_id) {
            crate::broadcast_entity_remove_culled(
                connections,
                raknet,
                orb.entity_unique_id,
                &orb.remove_packet(),
            );
        } else if self.projectiles.remove(runtime_id) {
            // RemoveActor au prochain tick des projectiles.
        } else if let Some((dimension, packet)) = self.lightning.remove(runtime_id) {
            crate::send_to_dimension(connections, raknet, dimension, &[packet]);
        } else if let Some((dimension, packet)) = self.ominous_item_spawners.remove(runtime_id) {
            crate::send_to_dimension(connections, raknet, dimension, &[packet]);
        }
    }

    fn teleport(
        &mut self,
        runtime_id: u64,
        feet: [f32; 3],
        connections: &mut HashMap<SocketAddr, Connection>,
        raknet: &mut RakNetServer,
    ) {
        let moved = |position: [f32; 3]| {
            MoveActorAbsolute {
                runtime_entity_id: runtime_id,
                position,
                pitch: 0.0,
                yaw: 0.0,
                head_yaw: 0.0,
                flags: MoveActorAbsolute::FLAG_TELEPORT,
            }
            .encode()
        };
        if let Some(out) = self.block_entities.teleport(runtime_id, feet) {
            crate::send_to_dimension(connections, raknet, out.dimension, &out.packets);
        } else if self
            .dragon_fight
            .teleport_crystal(runtime_id, feet)
            .is_some()
        {
            crate::broadcast_entity_packet_culled(
                connections,
                raknet,
                runtime_id as i64,
                packet_id::MOVE_ACTOR_ABSOLUTE,
                &moved(feet),
            );
        } else if let Some(orb) = self.passive_entities.xp_orbs.get_mut(&runtime_id) {
            orb.position = feet;
            orb.motion = [0.0; 3];
            crate::broadcast_entity_packet_culled(
                connections,
                raknet,
                orb.entity_unique_id,
                packet_id::MOVE_ACTOR_ABSOLUTE,
                &moved(feet),
            );
        } else if self.projectiles.teleport(runtime_id, feet) {
            // MoveActorAbsolute au prochain tick des projectiles.
        } else if let Some((dimension, packet)) = self.lightning.teleport(runtime_id, feet) {
            crate::send_to_dimension(connections, raknet, dimension, &[packet]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_bds_language() {
        assert_eq!(display_name("minecraft:xp_orb"), Some("Experience Orb"));
        assert_eq!(display_name("minecraft:tnt"), Some("Block of TNT"));
        assert_eq!(
            display_name("minecraft:xp_bottle"),
            Some("Bottle o' Enchanting")
        );
        assert_eq!(display_name("minecraft:pig"), None);
    }

    #[test]
    fn selector_sees_type_and_families() {
        let entity = selector_entity(&ObjectEntity {
            runtime_id: 7,
            actor_type: "minecraft:arrow",
            position: [1.0, 2.0, 3.0],
            dimension: 1,
            size: [0.25, 0.25],
        });
        assert_eq!(entity.entity_type, "minecraft:arrow");
        assert_eq!(entity.dimension, 1);
        assert_eq!(entity.display.as_deref(), Some("Arrow"));
        assert!(!entity.is_player);
    }
}
