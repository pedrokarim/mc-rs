//! /ride: mounting and dismounting.

use super::*;

impl ExecutionContext<'_> {
    /// Fait descendre le mob `rider` de sa monture (`/ride … stop_riding`, `evict_riders`).
    pub(super) fn dismount_mob(&mut self, rider: u64) -> bool {
        let Some(vehicle) =
            crate::entity_interact::mob_riding::vehicle_of(self.mob_entities, rider)
        else {
            return false;
        };
        let Some(link) = crate::entity_interact::mob_riding::dismount(
            self.mob_entities,
            rider,
            self.chunk_cache.lock().ok().as_deref_mut(),
        ) else {
            return false;
        };
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::mob_riding::announce(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            rider,
            vehicle,
            link,
        );
        true
    }

    pub(super) fn start_riding(&mut self, rider: u64, ride: u64) -> bool {
        let Some(addr) = self.player_addr_by_entity(rider) else {
            // Mob passager (`entity_interact::mob_riding`).
            let Some(link) =
                crate::entity_interact::mob_riding::mount(self.mob_entities, rider, ride)
            else {
                return false;
            };
            let mut passive = crate::passive_entities::PassiveEntityManager::new();
            crate::entity_interact::mob_riding::announce(
                &mut crate::entity_interact::Ctx {
                    connections: self.connections,
                    raknet: self.raknet,
                    mobs: self.mob_entities,
                    items: self.item_entities,
                    passive: &mut passive,
                    server_state: self.server_state,
                },
                rider,
                ride,
                link,
            );
            return true;
        };
        if self
            .connections
            .get(&addr)
            .is_none_or(|c| c.entity_link.vehicle.is_some())
        {
            return false;
        }
        let Some(mob) = self.mob_entities.get(ride) else {
            return false;
        };
        let has_seat = mob.state.riders.len() < crate::entity_interact::plan::seat_count(mob.kind);
        if crate::entity_interact::plan::ride_text(mob).is_none() || !has_seat {
            return false;
        }
        // La monte n'utilise pas les entités passives : un gestionnaire vide suffit.
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::riding::mount(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            addr,
            ride,
        );
        self.connections
            .get(&addr)
            .is_some_and(|c| c.entity_link.vehicle == Some(ride))
    }

    pub(super) fn stop_riding(&mut self, rider: u64) -> bool {
        let Some(addr) = self.player_addr_by_entity(rider) else {
            return self.dismount_mob(rider);
        };
        if self
            .connections
            .get(&addr)
            .is_none_or(|c| c.entity_link.vehicle.is_none())
        {
            return false;
        }
        let mut passive = crate::passive_entities::PassiveEntityManager::new();
        crate::entity_interact::riding::dismount(
            &mut crate::entity_interact::Ctx {
                connections: self.connections,
                raknet: self.raknet,
                mobs: self.mob_entities,
                items: self.item_entities,
                passive: &mut passive,
                server_state: self.server_state,
            },
            addr,
        );
        true
    }

    pub(super) fn evict_riders(&mut self, ride: u64) -> bool {
        let mob_riders = crate::entity_interact::mob_riding::mob_riders(self.mob_entities, ride);
        // Tous descendent (pas de `any`, qui s'arrêterait au premier).
        let evicted_mobs = mob_riders
            .into_iter()
            .map(|rider| self.dismount_mob(rider))
            .filter(|done| *done)
            .count()
            > 0;
        let riders: Vec<SocketAddr> = self
            .connections
            .iter()
            .filter(|(_, c)| c.entity_link.vehicle == Some(ride))
            .map(|(addr, _)| *addr)
            .collect();
        for addr in &riders {
            let mut passive = crate::passive_entities::PassiveEntityManager::new();
            crate::entity_interact::riding::dismount(
                &mut crate::entity_interact::Ctx {
                    connections: self.connections,
                    raknet: self.raknet,
                    mobs: self.mob_entities,
                    items: self.item_entities,
                    passive: &mut passive,
                    server_state: self.server_state,
                },
                *addr,
            );
        }
        !riders.is_empty() || evicted_mobs
    }
}
