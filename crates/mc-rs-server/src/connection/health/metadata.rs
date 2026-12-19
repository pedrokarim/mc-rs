//! Player metadata.

use super::*;

impl Connection {
    // ── Métadonnées ────────────────────────────────────────────────────────

    /// SetActorData complet du joueur (PMMP `Entity`, `Living`, `Human` et
    /// `Player::syncNetworkData`).
    pub fn metadata_packet(&self) -> Vec<u8> {
        SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: self.player_metadata(),
            tick: 0,
        }
        .encode()
    }

    pub(crate) fn player_metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let name = self.display_name.clone().unwrap_or_default();
        let player = &self.player;
        // Spectateur : drapeaux du joueur sans collision, comme BDS 1.26.70.3 (`commandes/gamemode-spectator`).
        let mut flags = if self.gamemode == 3 {
            entity_flags::PLAYER_BASE & !entity_flags::HAS_COLLISION
        } else {
            entity_flags::PLAYER_BASE
        };
        let invisible = player.effects.has(EffectKind::Invisibility);
        let set = |flags: &mut i64, bit: u32, on: bool| {
            if on {
                *flags |= 1 << bit;
            } else {
                *flags &= !(1 << bit);
            }
        };
        set(&mut flags, flag::ONFIRE, player.fire_ticks > 0);
        set(&mut flags, flag::SNEAKING, self.is_sneaking);
        set(&mut flags, flag::SPRINTING, self.is_sprinting);
        set(&mut flags, flag::ACTION, player.is_using_item());
        set(&mut flags, flag::INVISIBLE, invisible);
        set(&mut flags, flag::BREATHING, player.breathing);
        set(&mut flags, flag::GLIDING, player.gliding);
        set(&mut flags, flag::SWIMMING, self.is_swimming);
        set(&mut flags, flag::SPIN_ATTACK, player.spin_attack_ticks > 0);
        set(
            &mut flags,
            flag::AFFECTED_BY_GRAVITY,
            !player.effects.has(EffectKind::Levitation),
        );
        let mut flags2 = entity_flags::PLAYER_BASE_2;
        set(&mut flags2, flag::BLOCKING - 64, player.blocking);

        let mut md = player_metadata(&name, flags, self.player_index);
        let mut put = |key: u32, ty: u32, value: MetadataValue| match md
            .iter_mut()
            .find(|(k, _, _)| *k == key)
        {
            Some(entry) => *entry = (key, ty, value),
            None => md.push((key, ty, value)),
        };
        put(7, 1, MetadataValue::Short(player.air_ticks as i16));
        // Joueur accroupi : boîte haute de 1,49 bloc ; relevé, BDS renvoie 1,8 (BDS 1.26.70.3,
        // `effets/furtivite-rapide`). Absente des métadonnées tant qu'elle n'a pas changé, comme à la connexion.
        if self.is_sneaking {
            put(54, 3, MetadataValue::Float(SNEAKING_HEIGHT));
        } else if self.player.box_height_sent {
            put(54, 3, MetadataValue::Float(PLAYER_HEIGHT));
        }
        // Attaque tournoyante : boîte haute de 0,6 bloc (BDS 1.26.70.3, `armes/trident-impulsion`).
        if player.spin_attack_ticks > 0 {
            put(54, 3, MetadataValue::Float(0.6));
        }
        // `Player::syncNetworkData` : `PLAYER_FLAGS` (bit `SLEEP`) et `PLAYER_BED_POSITION`.
        put(
            26,
            0,
            MetadataValue::Byte(if player.sleeping.is_some() { 1 << 1 } else { 0 }),
        );
        put(28, 6, MetadataValue::Pos(player.sleeping.unwrap_or([0; 3])));
        put(92, 7, MetadataValue::Long(flags2));
        put(
            120,
            3,
            MetadataValue::Float(player.freeze_ticks as f32 / MAX_FREEZE_TICKS as f32),
        );
        let (death_pos, has_died) = match player.death_position {
            Some((pos, dim)) if dim == self.current_dimension => (pos, 1),
            _ => ([0; 3], 0),
        };
        put(127, 6, MetadataValue::Pos(death_pos));
        put(128, 2, MetadataValue::Int(self.current_dimension));
        put(129, 0, MetadataValue::Byte(has_died));
        put(131, 7, MetadataValue::Long(visible_effects_bits(player)));
        md
    }

    /// Paquets d'équipement vus par les autres : main (MobEquipment) et armure
    /// (MobArmorEquipment), comme PMMP à chaque changement de ces inventaires.
    pub(crate) fn equipment_packets(&self) -> Vec<(u32, Vec<u8>)> {
        let held = self.inventory.held_slot;
        let item = ItemStackWrapper::new(self.inventory.held_item().item.clone(), 0);
        let armor =
            std::array::from_fn(|i| ItemStackWrapper::new(self.inventory.armor[i].item.clone(), 0));
        vec![
            (
                packet_id::MOB_EQUIPMENT,
                mc_rs_proto::packets::player::MobEquipment::encode_item(
                    self.entity_runtime_id,
                    &item,
                    held,
                ),
            ),
            (
                packet_id::MOB_ARMOR_EQUIPMENT,
                combat::mob_armor_equipment(self.entity_runtime_id, &armor),
            ),
        ]
    }

    /// Son de pose d'une pièce d'armure, quel que soit le chemin qui l'a posée (demande d'inventaire,
    /// clic dans le vide, commande). BDS 1.26.66.1 le joue pour toute pièce d'un autre type que la
    /// précédente, rien pour la même pièce reposée ni pour une case vidée, au type `minecraft:player`
    /// avec l'identifiant du joueur, à une hauteur propre à la case : 1,52 au-dessus des pieds pour la
    /// tête, 0,9 pour le torse et les jambes, les pieds pour les bottes (harnais
    /// `survie-combat/armure` et `armure-pose`).
    ///
    /// La case changée part aussi aux autres joueurs : un MobArmourEquipment par pièce changée, dans l'ordre
    /// des changements, chacun avec l'armure telle qu'elle est après ce changement (BDS 1.26.70.3 : plastron
    /// puis casque posés par deux `/replaceitem`, deux paquets ; `/clear` retire le casque, puis le plastron ;
    /// harnais `survie-regles/armure-visible`). Une case vidée sans passer par `slot_mut` (`/clear`) se range
    /// dans l'ordre des cases.
    ///
    /// En main secondaire, seul le bouclier sonne (`armor.equip_generic` à 0,9) ; le totem et les
    /// flèches posés au même endroit ne jouent rien (`armure-pose`).
    fn announce_armor_changes(&mut self) {
        const HEIGHTS: [f32; 5] = [1.52, 0.9, 0.9, 0.0, 0.9];
        let writes = self.inventory.take_armor_writes();
        let current: [ItemStack; 4] = std::array::from_fn(|i| self.inventory.armor[i].item.clone());
        let shown = self.player.shown_armor.replace(current.clone());
        let worn: [i32; 5] = std::array::from_fn(|i| self.equipped_item(i).id);
        let Some(previous) = self.player.worn_armor.replace(worn) else {
            return;
        };
        let mut state = shown.unwrap_or_else(|| current.clone());
        let mut order: Vec<usize> = writes.into_iter().filter(|&slot| slot < 4).collect();
        let rest: Vec<usize> = (0..5).filter(|slot| !order.contains(slot)).collect();
        order.extend(rest);
        for slot in order {
            if slot < 4 && state[slot] != current[slot] {
                state[slot] = current[slot].clone();
                let armor = std::array::from_fn(|i| ItemStackWrapper::new(state[i].clone(), 0));
                self.player.out.to_viewers.push((
                    packet_id::MOB_ARMOR_EQUIPMENT,
                    combat::mob_armor_equipment(self.entity_runtime_id, &armor),
                ));
            }
            if worn[slot] == previous[slot] {
                continue;
            }
            let item = self.equipped_item(slot).clone();
            if item.is_air()
                || (slot == 4 && crate::player::items::item_name(&item) != Some("minecraft:shield"))
            {
                continue;
            }
            let feet = self.feet_position();
            let sound = LevelSoundEvent::actor_sound(
                crate::player::items::armor_equip_sound(
                    crate::player::items::item_name(&item).unwrap_or_default(),
                ),
                [feet[0], feet[1] + HEIGHTS[slot], feet[2]],
                "minecraft:player",
                self.entity_unique_id,
                false,
            );
            self.broadcast_sound_all(sound);
        }
    }

    /// Les quatre cases d'armure, puis la main secondaire.
    fn equipped_item(&self, index: usize) -> &ItemStack {
        match self.inventory.armor.get(index) {
            Some(slot) => &slot.item,
            None => &self.inventory.offhand.item,
        }
    }

    /// Fin de tick : métadonnées et équipement changés partent à tous ceux qui voient le joueur.
    pub(crate) fn flush_player_state(&mut self) {
        self.announce_armor_changes();
        if self.player.metadata_dirty && self.is_in_game() {
            self.player.metadata_dirty = false;
            let data = self.metadata_packet();
            self.player.box_height_sent |= self.is_sneaking || self.player.spin_attack_ticks > 0;
            self.broadcast(packet_id::SET_ACTOR_DATA, data);
        }
        if self.player.held_item_dirty {
            self.player.held_item_dirty = false;
            let packet = self.equipment_packets().swap_remove(0);
            self.player.out.to_viewers.push(packet);
        }
    }
}
