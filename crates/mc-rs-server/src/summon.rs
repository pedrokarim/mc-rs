//! Entités non vivantes de `/summon` : la commande réserve l'identifiant et met la demande de côté
//! (`CommandState::summons`), la boucle principale crée l'entité au tick de jeu suivant, là où vivent la TNT
//! amorcée (`block::entities`), les cristaux de l'End (`dragon_fight_manager`) et les orbes d'XP
//! (`passive_entities`). Paquets relevés sur BDS 1.26.66.1 (scénario `/summon` de chaque type, harnais
//! `evenements/summon-*`).

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_raknet::RakNetServer;

use crate::connection::Connection;

/// Type d'entité non vivante que mc-rs sait invoquer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummonKind {
    Tnt,
    EnderCrystal,
    XpOrb,
}

impl SummonKind {
    /// `minecraft:tnt`, `minecraft:ender_crystal`, `minecraft:xp_orb` ; `None` pour les autres types.
    pub fn parse(entity_type: &str) -> Option<Self> {
        match entity_type {
            "minecraft:tnt" => Some(Self::Tnt),
            "minecraft:ender_crystal" => Some(Self::EnderCrystal),
            "minecraft:xp_orb" => Some(Self::XpOrb),
            _ => None,
        }
    }
}

/// Entité demandée par `/summon`, créée au tick de jeu suivant.
// shortcut: les sélecteurs (`@e`) ne voient que joueurs, mobs et objets au sol : une TNT amorcée, un cristal ou une
// orbe invoqués ne sont pas des cibles de `/kill` ni de `/tp`, à brancher quand ces entités auront une liste
// commune lisible par les commandes
#[derive(Debug, Clone)]
pub struct Summon {
    pub kind: SummonKind,
    pub unique_id: i64,
    pub feet: [f32; 3],
    pub dimension: i32,
}

/// Valeur d'une orbe invoquée : 1 chez BDS 1.26.66.1 (clé 15 de l'AddActor).
const SUMMONED_ORB_VALUE: u32 = 1;

/// Crée les entités demandées par `/summon` depuis le dernier tick et envoie leurs paquets d'apparition.
#[allow(clippy::too_many_arguments)]
pub fn spawn_pending(
    summons: Vec<Summon>,
    connections: &mut HashMap<SocketAddr, Connection>,
    raknet: &mut RakNetServer,
    block_entities: &mut crate::block::entities::BlockEntities,
    dragon_fight: &mut crate::dragon_fight_manager::DragonFightManager,
    passive_entities: &mut crate::passive_entities::PassiveEntityManager,
) {
    for summon in summons {
        match summon.kind {
            SummonKind::Tnt => {
                let spawned =
                    block_entities.summon_tnt(summon.dimension, summon.unique_id, summon.feet);
                crate::send_to_dimension(connections, raknet, spawned.dimension, &spawned.packets);
            }
            // L'AddActor part avec les autres cristaux (`show_end_crystals`), plus loin dans le même tick.
            SummonKind::EnderCrystal => {
                dragon_fight.summon_crystal(summon.unique_id as u64, summon.feet, summon.dimension)
            }
            SummonKind::XpOrb => crate::spawn_xp_orb_as(
                summon.unique_id,
                connections,
                raknet,
                passive_entities,
                summon.dimension,
                summon.feet,
                SUMMONED_ORB_VALUE,
            ),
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
        assert_eq!(SummonKind::parse("minecraft:zombie"), None);
    }
}
