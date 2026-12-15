//! Entités non vivantes de `/summon` : la commande réserve l'identifiant et met la demande de côté
//! (`CommandState::summons`), la boucle principale crée l'entité au tick de jeu suivant, là où vivent la TNT
//! amorcée (`block::entities`), les cristaux de l'End (`dragon_fight_manager`), les orbes d'XP
//! (`passive_entities`), les projectiles et fusées (`projectile`) et les éclairs (`lightning`). Les wagonnets
//! sont des mobs (`MobKind`). Paquets relevés sur BDS 1.26.66.1 (scénario `/summon` de chaque type, harnais
//! `evenements/summon-*` et suite `invocations`).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;
use crate::projectile::firework::Firework;
use crate::projectile::{Projectile, ProjectileKind};

/// Ce que la création des entités de `/summon` touche.
pub struct World<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub block_entities: &'a mut crate::block::entities::BlockEntities,
    pub dragon_fight: &'a mut crate::dragon_fight_manager::DragonFightManager,
    pub passive_entities: &'a mut crate::passive_entities::PassiveEntityManager,
    pub projectiles: &'a mut crate::projectile::ProjectileManager,
    pub lightning: &'a mut crate::lightning::Lightning,
}

/// Type d'entité non vivante que mc-rs sait invoquer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummonKind {
    Tnt,
    EnderCrystal,
    XpOrb,
    /// Flèche, boule de neige, œuf, fiole d'expérience, potion jetable, charge de vent (`Projectile::summoned`).
    Projectile(ProjectileKind),
    FireworksRocket,
    LightningBolt,
}

impl SummonKind {
    /// Type réseau de l'entité ; `None` pour les types que `/summon` crée ailleurs (mobs, wagonnets).
    pub fn parse(entity_type: &str) -> Option<Self> {
        Some(match entity_type {
            "minecraft:tnt" => Self::Tnt,
            "minecraft:ender_crystal" => Self::EnderCrystal,
            "minecraft:xp_orb" => Self::XpOrb,
            "minecraft:arrow" => Self::Projectile(ProjectileKind::Arrow),
            "minecraft:snowball" => Self::Projectile(ProjectileKind::Snowball),
            "minecraft:ice_ball" => Self::Projectile(ProjectileKind::IceBall),
            "minecraft:egg" => Self::Projectile(ProjectileKind::Egg),
            "minecraft:xp_bottle" => Self::Projectile(ProjectileKind::ExperienceBottle),
            "minecraft:splash_potion" => Self::Projectile(ProjectileKind::SplashPotion),
            "minecraft:wind_charge_projectile" => {
                Self::Projectile(ProjectileKind::Charge(WIND_CHARGE))
            }
            "minecraft:fireworks_rocket" => Self::FireworksRocket,
            "minecraft:lightning_bolt" => Self::LightningBolt,
            _ => return None,
        })
    }

    fn actor_type(self) -> &'static str {
        match self {
            Self::Tnt => "minecraft:tnt",
            Self::EnderCrystal => "minecraft:ender_crystal",
            Self::XpOrb => "minecraft:xp_orb",
            Self::Projectile(kind) => kind.actor_type(),
            Self::FireworksRocket => "minecraft:fireworks_rocket",
            Self::LightningBolt => "minecraft:lightning_bolt",
        }
    }
}

/// Charge de vent invoquée : immobile, sans gravité, elle reste en place (BDS 1.26.66.1 : encore là après 15 s).
const WIND_CHARGE: &str = "minecraft:wind_charge_projectile";

/// Entité demandée par `/summon`, créée au tick de jeu suivant.
#[derive(Debug, Clone)]
pub struct Summon {
    pub kind: SummonKind,
    pub unique_id: i64,
    pub feet: [f32; 3],
    pub dimension: i32,
}

impl Summon {
    /// L'entité telle que les sélecteurs la verront, avant qu'elle n'existe (`/summon` puis `/kill` dans le même
    /// tick).
    pub fn object(&self) -> crate::object_entities::ObjectEntity {
        crate::object_entities::ObjectEntity {
            runtime_id: self.unique_id as u64,
            actor_type: self.kind.actor_type(),
            position: self.feet,
            dimension: self.dimension,
            size: [0.25, 0.25],
        }
    }
}

/// Valeur d'une orbe invoquée : 1 chez BDS 1.26.66.1 (clé 15 de l'AddActor).
const SUMMONED_ORB_VALUE: u32 = 1;

/// Crée les entités demandées par `/summon` depuis le dernier tick et envoie leurs paquets d'apparition.
pub fn spawn_pending(summons: Vec<Summon>, world: &mut World) {
    for summon in summons {
        match summon.kind {
            SummonKind::Tnt => {
                let spawned = world.block_entities.summon_tnt(
                    summon.dimension,
                    summon.unique_id,
                    summon.feet,
                );
                crate::send_to_dimension(
                    world.connections,
                    world.raknet,
                    spawned.dimension,
                    &spawned.packets,
                );
            }
            // L'AddActor part avec les autres cristaux (`show_end_crystals`), plus loin dans le même tick.
            SummonKind::EnderCrystal => world.dragon_fight.summon_crystal(
                summon.unique_id as u64,
                summon.feet,
                summon.dimension,
            ),
            SummonKind::XpOrb => crate::summon_xp_orb(
                summon.unique_id,
                world.connections,
                world.raknet,
                world.passive_entities,
                summon.dimension,
                summon.feet,
                SUMMONED_ORB_VALUE,
            ),
            // AddActor au prochain tick des projectiles, dans le même tick du serveur.
            SummonKind::Projectile(kind) => world.projectiles.summon(Projectile::summoned(
                kind,
                summon.unique_id,
                summon.feet,
                summon.dimension,
            )),
            SummonKind::FireworksRocket => world.projectiles.summon_firework(Firework::summoned(
                summon.unique_id,
                summon.feet,
                summon.dimension,
            )),
            SummonKind::LightningBolt => {
                world
                    .lightning
                    .spawn(summon.unique_id, summon.feet, summon.dimension)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_non_living_types() {
        assert_eq!(SummonKind::parse("minecraft:tnt"), Some(SummonKind::Tnt));
        assert_eq!(
            SummonKind::parse("minecraft:ender_crystal"),
            Some(SummonKind::EnderCrystal)
        );
        assert_eq!(
            SummonKind::parse("minecraft:xp_orb"),
            Some(SummonKind::XpOrb)
        );
        assert_eq!(
            SummonKind::parse("minecraft:wind_charge_projectile"),
            Some(SummonKind::Projectile(ProjectileKind::Charge(WIND_CHARGE)))
        );
        assert_eq!(
            SummonKind::parse("minecraft:lightning_bolt"),
            Some(SummonKind::LightningBolt)
        );
        assert_eq!(SummonKind::parse("minecraft:zombie"), None);
        assert_eq!(SummonKind::parse("minecraft:tnt_minecart"), None);
    }
}
