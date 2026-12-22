//! Items given, cleared, replaced or dropped by a command.

use super::*;

impl ExecutionContext<'_> {
    pub(super) fn spawn_world_item_entity(&mut self, spawn: PendingItemEntitySpawn) {
        let entity = self.item_entities.spawn(spawn);
        let add_bytes = entity.add_actor_packet();
        // Culling : seuls les joueurs proches reçoivent l'Add ; les autres
        // entreront dans la vue via le scan périodique si le joueur s'en
        // approche.
        let entity_uid = entity.entity_unique_id;
        let entity_pos = entity.position;
        let targets: Vec<std::net::SocketAddr> = self
            .connections
            .iter_mut()
            .filter_map(|(addr, conn)| {
                if !conn.is_in_game() {
                    return None;
                }
                if !crate::entity_culling::is_within_view_for(conn, entity_pos) {
                    return None;
                }
                conn.visible_entities.insert(entity_uid);
                Some(*addr)
            })
            .collect();
        for addr in targets {
            self.send_compressed(addr, packet_id::ADD_ITEM_ACTOR, &add_bytes);
        }
    }

    pub(super) fn give_item(&mut self, addr: SocketAddr, item: ItemStack) -> Result<(), String> {
        if let Some(connection) = self.connections.get_mut(&addr) {
            let requested = item.count;
            if connection.inventory.add_item(item) == requested {
                return Err("Inventory is full.".to_string());
            }
            for packet in connection.prepared_inventory_sync_packets() {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
            Ok(())
        } else {
            Err("Player is offline.".to_string())
        }
    }

    pub(super) fn replace_player_slot(
        &mut self,
        addr: SocketAddr,
        inv_key: crate::inventory_manager::InvKey,
        slot_index: usize,
        item: ItemStack,
    ) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player not connected.".into());
        };
        if connection
            .inventory
            .slot_item(inv_key, slot_index)
            .is_none()
        {
            return Err(format!("Slot {slot_index} out of range for {inv_key:?}"));
        }
        connection
            .inventory_manager
            .set_slot(&mut connection.inventory, inv_key, slot_index, item);
        // `send_prepared` chiffre lui-même : chiffrer ici aussi fausse la somme de contrôle et le
        // client ferme la connexion.
        let sync_pkts = connection.tick_inventory_flush();
        for packet in sync_pkts {
            self.send_prepared(addr, packet);
        }
        Ok(())
    }

    pub(super) fn give_items(
        &mut self,
        addr: SocketAddr,
        item: ItemStack,
        total: u32,
    ) -> Result<(), String> {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return Err("Player is offline.".to_string());
        };
        let max_stack = crate::item_registry::item_name_by_id(item.id)
            .map(crate::stack_sizes::max_stack_size)
            .unwrap_or(64)
            .max(1) as u32;
        let mut left = total;
        // Compléter les piles existantes, puis les cases vides (barre d'abord).
        for entry in connection.inventory.slots.iter_mut().take(36) {
            if left == 0 {
                break;
            }
            let slot = &mut entry.item;
            if !slot.is_air()
                && slot.id == item.id
                && slot.meta == item.meta
                && slot.extra_data == item.extra_data
                && (slot.count as u32) < max_stack
            {
                let add = left.min(max_stack - slot.count as u32);
                slot.count += add as u16;
                left -= add;
            }
        }
        for i in 0..36 {
            if left == 0 {
                break;
            }
            if connection.inventory.slots[i].item.is_air() {
                let add = left.min(max_stack);
                let mut stack = item.clone();
                stack.count = add as u16;
                crate::bundle::assign_id(&mut stack);
                // BDS 1.26.70.3 sends each given bundle's (empty) content after the inventory (suite `sacs`).
                if let Some(id) = crate::bundle::id_of(&stack) {
                    connection.inventory_manager.request_bundle_content(id);
                }
                let stack_id = connection.inventory.next_stack_id();
                connection.inventory.slots[i] =
                    mc_rs_proto::packets::player::ItemStackWrapper::new(stack, stack_id);
                left -= add;
            }
        }
        for packet in connection.prepared_inventory_sync_packets() {
            self.raknet
                .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
        }
        // BDS 1.26.70.3 joue `pop` aux yeux du joueur servi, sans acteur (suite `objets`, harnais `pile-*`).
        let (eyes, unique_id) = (connection.position, connection.entity_unique_id);
        let pop = mc_rs_proto::packets::world::LevelSoundEvent::non_actor(
            mc_rs_proto::packets::world::LevelSoundEvent::POP,
            eyes,
        )
        .encode();
        self.send_compressed(addr, packet_id::LEVEL_SOUND_EVENT, &pop);
        self.send_to_viewers(unique_id, packet_id::LEVEL_SOUND_EVENT, &pop);
        // Ce qui ne rentre pas est perdu : BDS n'envoie aucun AddItemActor après un /give qui
        // dépasse la place libre (relevé, suite probe).
        Ok(())
    }

    pub(super) fn clear_items(
        &mut self,
        addr: SocketAddr,
        item: Option<(i32, Option<i32>)>,
        max: Option<i32>,
    ) -> u32 {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return 0;
        };
        let matches = |stack: &ItemStack| {
            !stack.is_air()
                && item.is_none_or(|(id, data)| {
                    stack.id == id && data.is_none_or(|d| d < 0 || stack.meta as i32 == d)
                })
        };
        let worn_before: [bool; 4] =
            std::array::from_fn(|i| !connection.inventory.armor[i].item.is_air());
        let inventory = &mut connection.inventory;
        let mut slots: Vec<&mut mc_rs_proto::packets::player::ItemStackWrapper> =
            inventory.slots.iter_mut().collect();
        slots.extend(inventory.armor.iter_mut());
        slots.push(&mut inventory.offhand);
        let count_only = max == Some(0);
        let mut budget = match max {
            Some(m) if m > 0 => m as u32,
            _ => u32::MAX,
        };
        let mut removed = 0u32;
        for slot in slots {
            if budget == 0 {
                break;
            }
            if !matches(&slot.item) {
                continue;
            }
            let have = slot.item.count as u32;
            if count_only {
                removed += have;
                continue;
            }
            let take = have.min(budget);
            removed += take;
            budget -= take;
            if take == have {
                slot.item = ItemStack::AIR;
            } else {
                slot.item.count -= take as u16;
            }
        }
        if removed > 0 && !count_only {
            let emptied: Vec<usize> = (0..4)
                .filter(|&i| worn_before[i] && connection.inventory.armor[i].item.is_air())
                .collect();
            for packet in connection.prepared_clear_sync_packets(&emptied) {
                self.raknet
                    .send_to_session(&addr, packet, Reliability::ReliableOrdered, true);
            }
        }
        removed
    }

    pub(super) fn set_held_item(&mut self, addr: SocketAddr, item: ItemStack) {
        let Some(connection) = self.connections.get_mut(&addr) else {
            return;
        };
        let slot = connection.inventory.held_slot as usize;
        connection.inventory_manager.set_slot(
            &mut connection.inventory,
            crate::inventory_manager::InvKey::Main,
            slot,
            item,
        );
        // `send_prepared` chiffre lui-même.
        let packets = connection.tick_inventory_flush();
        for packet in packets {
            self.send_prepared(addr, packet);
        }
    }
}
