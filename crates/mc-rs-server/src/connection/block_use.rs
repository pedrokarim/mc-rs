//! Clic droit sur un bloc (PMMP `World::useItemOn`) : branche le joueur sur le système de blocs
//! (`crate::block::interact`). Les blocs changés, sons et particules partent par la boucle principale
//! (`send_block_effects`), y compris vers ce joueur.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemInteractionData, ItemStack};
use tracing::{debug, info};

use crate::block::behavior::{InteractContext, ItemChange, PlayerView, UiRequest};
use crate::block::facing::Facing;
use crate::block::interact::{self, UseContext};
use crate::block::world::BlockWorld;
use crate::inventory_manager::InvKey;
use crate::item_entities::PendingItemEntitySpawn;

use super::Connection;

impl Connection {
    /// PMMP `World::useItemOn` : interaction du bloc cliqué, usage de l'item sur le bloc, puis pose. Appelé pour
    /// `ACTION_CLICK_BLOCK`, que l'action arrive par `PlayerAuthInput` ou par `InventoryTransaction`.
    pub(super) fn use_item_on(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let Some(face) = Facing::from_index(interaction.face) else {
            return;
        };
        let clicked = interaction.block_position;
        // PMMP : `PlayerInteractEvent` annulé pour un spectateur.
        if self.gamemode == 3 {
            self.sync_blocks_nearby(clicked, Some(interaction.face), responses);
            return;
        }
        // PMMP `handleUseItemTransaction` : `selectHotbarSlot` avec l'emplacement annoncé par le client.
        if (0..=8).contains(&interaction.hotbar_slot) {
            self.inventory.held_slot = interaction.hotbar_slot as u8;
        }
        let slot = self.inventory.held_slot as usize;
        let item = self.inventory.slots[slot].item.clone();
        let item_name = crate::item_registry::item_name_by_id(item.id)
            .unwrap_or("minecraft:air")
            .to_string();
        let use_ctx = UseContext {
            clicked,
            face,
            click: interaction.click_position,
            item: item.clone(),
            item_name: item_name.clone(),
            player: self.player_view(),
        };

        // 1. `Block::onInteract`.
        let (outcome, clicked_id) = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            let clicked_id = world.get(clicked);
            (interact::interact(&mut world, &use_ctx), clicked_id)
        };
        if outcome.handled {
            // BDS n'envoie pas au joueur la porte qu'il ouvre ou ferme : son client l'a prédite (banc de parité,
            // `survie-blocs/porte`). La trappe, le portillon, le levier et le bouton lui reviennent
            // (`survie-redstone/trappe-bois`, `portillon`, `bouton-pierre`).
            if crate::block::state::short_name(clicked_id).ends_with("_door") {
                let top =
                    crate::block::state::get_bool(clicked_id, "upper_block_bit").unwrap_or(false);
                let other = [
                    clicked[0],
                    clicked[1] + if top { -1 } else { 1 },
                    clicked[2],
                ];
                self.mark_predicted(&[clicked, other]);
            }
            // Livre posé sur un pupitre : BDS renvoie les blocs du clic (`capteurs/pupitre-livre`), comme pour un
            // disque posé dans un juke-box (`juke-box/pose-*`), pas pour un disque qui en sort (`retrait`), et pour
            // la clé qui ouvre un coffre-fort (`chambres-epreuve`).
            let short = crate::block::state::short_name(clicked_id);
            if matches!(short, "lectern" | "jukebox" | "vault")
                && matches!(outcome.ctx.item_change, ItemChange::Consume(_))
            {
                self.sync_used_blocks(clicked, interaction.face, responses);
            }
            self.apply_interaction(clicked, outcome.ctx, responses);
            return;
        }
        if item.is_air() || crate::block::state::short_name(clicked_id) == "vault" {
            // Objet tenu sur un coffre-fort qui ne le prend pas (inactif, joueur déjà récompensé) : BDS 1.26.70.3
            // renvoie les blocs du clic (`chambres-epreuve/coffre-recompense`).
            // Clic de la main vide sur un bloc sans interaction : BDS 1.26.70.3 renvoie les blocs du clic, comme
            // après une pose refusée (`blocs-masse/coraux-*`, objet d'éventail mural refusé par `/replaceitem`).
            self.sync_used_blocks(clicked, interaction.face, responses);
            return;
        }

        // 2. `Item::onInteractBlock` : ce que fait l'item lui-même.
        match item_name.as_str() {
            "minecraft:flint_and_steel" => {
                self.try_light_nether_portal(interaction, responses);
                return;
            }
            "minecraft:ender_eye" => {
                self.try_form_end_portal_frame(interaction, responses);
                return;
            }
            "minecraft:fire_charge" => {
                self.light_fire_charge(interaction);
                return;
            }
            "minecraft:firework_rocket" => {
                self.launch_firework_on_block(interaction);
                return;
            }
            "minecraft:painting" => {
                self.entity_link.requests.push(
                    crate::entity_interact::PlayerRequest::PlacePainting {
                        block: clicked,
                        face: interaction.face,
                        slot,
                    },
                );
                return;
            }
            "minecraft:end_crystal" => {
                self.request_end_crystal(interaction, responses);
                return;
            }
            "minecraft:compass" | "minecraft:lodestone_compass"
                if crate::block::state::short_name(clicked_id) == "lodestone" =>
            {
                self.link_compass_to_lodestone(clicked, slot, responses);
                return;
            }
            "minecraft:brush" => {
                self.brush_block(clicked, interaction.face, responses);
                return;
            }
            _ => {}
        }
        if self.try_use_bucket(interaction, responses) || self.try_fill_bottle(interaction) {
            return;
        }
        // Bateau, wagonnet, porte-armure : entités posées par `entity_interact`.
        if let Some(request) = crate::entity_interact::objects::place_request(
            &self.chunk_cache,
            clicked,
            interaction.face,
            item.id,
            slot,
            self.yaw,
        ) {
            self.entity_link.requests.push(request);
            return;
        }
        if let Some(request) =
            crate::entity_interact::eggs::request(clicked, interaction.face, item.id, slot)
        {
            self.entity_link.requests.push(request);
            return;
        }

        // 3. Pose.
        let Some(block) = interact::block_for_item(&item_name) else {
            return;
        };
        let placement = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let world = BlockWorld::new(&mut cache);
            interact::placement_transaction(&world, &use_ctx, block)
        };
        let Some((ctx, tx)) = placement else {
            debug!(
                "[{}] pose de {item_name} refusée en {clicked:?} face {face:?}",
                self.addr
            );
            // BDS renvoie les mêmes blocs qu'après une pose réussie (`appui/joueur-sol-echelle`, `joueur-mur-cacao`).
            self.sync_used_blocks(clicked, interaction.face, responses);
            return;
        };
        // shortcut: pas de refus quand une entité occupe la place du bloc (PMMP `collidesWithBB`), à faire quand les entités auront des boîtes de collision communes
        let main = tx.blocks[0];
        let mut ev = crate::event::block::BlockPlaceEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            position: main.0,
            block_runtime_id: main.1,
            replaced_block_runtime_id: ctx.replace_id,
            cancelled: false,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }
        if ev.cancelled {
            self.sync_blocks_nearby(clicked, Some(interaction.face), responses);
            return;
        }
        let placed = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            let placed = interact::apply_placement(&mut world, &tx, block);
            crate::block::redstone::sculk::vibrate(
                &mut world,
                main.0,
                crate::block::redstone::sculk::BLOCK_PLACE,
            );
            crate::station::on_placed(&mut world, main.0, &item, ctx.face);
            let wither = crate::mob_wither::on_player_placed(&mut world, main.0);
            if wither.is_none() {
                crate::block::command_tiles::on_player_placed(
                    &mut world,
                    main.0,
                    ctx.player.as_ref().map(|p| p.yaw),
                );
            }
            // PMMP `BaseSign::place` : le panneau est verrouillé pour le joueur qui le pose.
            if crate::block::sign::is_sign(main.1) {
                crate::block::sign::on_placed(&mut world, main.0, self.entity_unique_id);
            }
            (placed, wither)
        };
        let (placed, wither) = placed;
        // Lit et porte : BDS n'envoie pas au joueur les blocs de la pose (son client l'a prédite), hormis ceux que
        // renvoie `sync_used_blocks` (`survie-blocs/porte`, `lit-et-nuit`). Les blocs simples lui reviennent.
        if tx.blocks.len() > 1 {
            let positions: Vec<[i32; 3]> = tx.blocks.iter().map(|(p, _)| *p).collect();
            self.mark_predicted(&positions);
        }
        // `Item::pop` : survie et aventure.
        if self.gamemode != 1 {
            self.remove_held_items(1);
        }
        // Citrouille sur un corps de neige ou de fer : golem (`entity_interact::golems`).
        let golem = self.chunk_cache.lock().ok().and_then(|mut cache| {
            crate::entity_interact::golems::on_block_placed(&mut cache, main.0)
        });
        if let Some((packets, request)) = golem {
            for (id, payload) in packets {
                responses.push(self.encode_compressed_packet(id, &payload));
                self.broadcasts.push((id, payload));
            }
            self.entity_link.requests.push(request);
        }
        // Dernier crâne de wither squelette sur un T de sable des âmes : wither (`mob_wither`).
        if let Some(position) = wither {
            // SpawnTheWither achievement to the player who placed the last skull (BDS 1.26.70.3,
            // `succes/wither-construction`).
            // shortcut: other players near the wither get nothing, not measured; to measure with a second player.
            let achievement = mc_rs_proto::packets::telemetry::AchievementEvent {
                actor_unique_id: self.entity_unique_id,
                achievement_id: mc_rs_proto::packets::telemetry::AchievementEvent::SPAWN_THE_WITHER,
            };
            self.player
                .out
                .to_self
                .push((packet_id::LEGACY_TELEMETRY_EVENT, achievement.encode()));
            self.entity_link
                .requests
                .push(crate::entity_interact::PlayerRequest::SpawnGolem {
                    kind: crate::mob_entities::MobKind::Wither,
                    position,
                });
        }
        info!(
            "[{}] bloc posé en {:?} : {} (remplace {})",
            self.addr,
            main.0,
            crate::block::state::name(main.1),
            crate::block::state::name(placed.replaced)
        );
        self.sync_used_blocks(clicked, interaction.face, responses);
        // PMMP `BaseSign::onPostPlace` : éditeur du recto, tuile renvoyée avec lui (BDS, `debout-rotations`).
        if crate::block::sign::is_sign(main.1) {
            self.open_sign_editor(main.0, true, true, responses);
        }
    }

    /// Java `EndCrystalItem::useOn`, première moitié : le bloc cliqué (quelle que soit la face) est de l'obsidienne
    /// ou de la bedrock et le bloc au-dessus est vide. La boucle principale vérifie qu'aucune entité n'occupe la
    /// place, pose le cristal et retire l'objet ([`Connection::finish_end_crystal`]).
    fn request_end_crystal(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let [x, y, z] = interaction.block_position;
        let fits = self.chunk_cache.lock().ok().is_some_and(|mut cache| {
            let base = crate::block::state::short_name(cache.get_block(x, y, z));
            (base == "obsidian" || base == "bedrock")
                && cache.get_block(x, y + 1, z) == crate::world::block_registry::BLOCKS.air
        });
        if fits {
            self.player.crystal_placements.push([x, y, z]);
        } else {
            self.sync_blocks_nearby(
                interaction.block_position,
                Some(interaction.face),
                responses,
            );
        }
    }

    /// Cristal posé par la boucle principale : l'objet tenu est retiré, sauf en créatif.
    pub(crate) fn finish_end_crystal(&mut self) {
        if self.gamemode != 1 {
            self.remove_held_items(1);
        }
    }

    /// Positions dont ce joueur a prédit le changement : la boucle principale ne lui en renverra pas la mise à jour
    /// (`block::world::Effects::predicted`).
    fn mark_predicted(&self, positions: &[[i32; 3]]) {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            for &p in positions {
                cache.block_updates.effects.predicted.push((p, self.addr));
            }
        }
    }

    /// Joueur vu par les comportements de blocs.
    pub(super) fn player_view(&self) -> PlayerView {
        PlayerView {
            yaw: self.yaw,
            pitch: self.pitch,
            eyes: self.position,
            position: self.feet_position(),
            sneaking: self.is_sneaking,
            creative: self.gamemode == 1,
            hungry: self
                .attributes
                .must_get(crate::attribute::ids::HUNGER)
                .current_value
                < 20.0,
            unique_id: self.entity_unique_id,
        }
    }

    /// Étagères alimentées échangées avec la barre (`block::shelf::swap_with_hotbar`) : seules les cases de barre
    /// changées sont réécrites.
    fn swap_shelves_with_hotbar(&mut self, members: &[[i32; 3]]) {
        let before: [ItemStack; 9] = std::array::from_fn(|i| self.inventory.slots[i].item.clone());
        let mut hotbar = before.clone();
        {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            crate::block::shelf::swap_with_hotbar(&mut world, members, &mut hotbar);
        }
        for (slot, (item, old)) in hotbar.into_iter().zip(before.iter()).enumerate() {
            if &item != old {
                self.inventory_manager
                    .set_slot(&mut self.inventory, InvKey::Main, slot, item);
            }
        }
        self.player.held_item_dirty = true;
    }

    /// Applique ce qu'une interaction demande au joueur : fenêtre à ouvrir, message, lit où se coucher, item tenu
    /// consommé, usé ou remplacé, items rendus.
    fn apply_interaction(
        &mut self,
        pos: [i32; 3],
        ctx: InteractContext,
        responses: &mut Vec<Vec<u8>>,
    ) {
        match ctx.ui {
            Some(ui @ (UiRequest::Container | UiRequest::EnderChest | UiRequest::Station(_))) => {
                self.open_block_window(ui, pos, responses)
            }
            // Allay `encodeLectern` : fenêtre -1, type `WindowTypes::LECTERN` (25).
            Some(UiRequest::Lectern) => {
                let open = mc_rs_proto::packets::world::ContainerOpen {
                    window_id: 0xFF,
                    window_type: 25,
                    position: pos,
                    actor_unique_id: -1,
                };
                responses.push(self.encode_compressed_packet(
                    mc_rs_proto::packets::packet_id::CONTAINER_OPEN,
                    &open.encode(),
                ));
            }
            Some(UiRequest::SignEditor { front }) => {
                self.open_sign_editor(pos, front, false, responses)
            }
            None => {}
        }
        if let Some(statistic) = ctx.statistic {
            use mc_rs_proto::packets::telemetry::{ItemUsedEvent, WaxedOrUnwaxedCopperEvent};
            let actor_unique_id = self.entity_unique_id;
            let event = match statistic {
                crate::block::behavior::Statistic::WaxedOrUnwaxedCopper(block_id) => {
                    WaxedOrUnwaxedCopperEvent {
                        actor_unique_id,
                        block_id,
                    }
                    .encode()
                }
                crate::block::behavior::Statistic::ItemUsed {
                    item_id,
                    aux,
                    use_method,
                    count,
                } => ItemUsedEvent {
                    actor_unique_id,
                    item_id,
                    item_aux: aux,
                    use_method,
                    count,
                }
                .encode(),
            };
            responses
                .push(self.encode_compressed_packet(packet_id::LEGACY_TELEMETRY_EVENT, &event));
        }
        if let Some(title) = ctx.jukebox_title {
            let popup = mc_rs_proto::packets::combat::text_jukebox_popup(
                crate::block::jukebox::NOW_PLAYING,
                &[title.to_string()],
            );
            responses
                .push(self.encode_compressed_packet(mc_rs_proto::packets::packet_id::TEXT, &popup));
        }
        if let Some(message) = ctx.message {
            let text = match message.strip_prefix('%') {
                Some(key) => super::sleep::bed_message(key),
                None => {
                    mc_rs_proto::packets::combat::text_translation(&format!("§7{message}"), &[])
                }
            };
            responses.push(self.encode_compressed_packet(packet_id::TEXT, &text));
        }
        if let Some(head) = ctx.sleep_on {
            self.sleep_on(head, responses);
        }
        if let Some(members) = &ctx.hotbar_swap {
            self.swap_shelves_with_hotbar(members);
        }
        if let Some(anchor) = ctx.respawn_anchor {
            self.set_anchor_spawn(anchor, ctx.face.index() as i32, responses);
        }
        let creative = self.gamemode == 1;
        match ctx.item_change {
            ItemChange::None => {}
            ItemChange::Consume(n) => {
                if !creative {
                    self.remove_held_items(n as u16);
                }
            }
            ItemChange::Damage(amount) => {
                if !creative {
                    let unbreaking = self.held_tool().unbreaking;
                    self.wear_held_tool(amount, unbreaking);
                }
            }
            ItemChange::Replace(stack) => {
                if !creative {
                    self.set_held_item(stack);
                }
            }
        }
        // PMMP `Human::applyConsumptionResults` : faim, puis saturation bornée par la faim.
        if let Some((food, saturation)) = ctx.food {
            self.hunger.add_food(&mut self.attributes, food as f32);
            self.hunger.add_saturation(&mut self.attributes, saturation);
        }
        for item in ctx.returned {
            self.give_or_drop(item);
        }
    }

    /// Retire `n` items de la pile tenue.
    fn remove_held_items(&mut self, n: u16) {
        let slot = self.inventory.held_slot as usize;
        let current = &self.inventory.slots[slot].item;
        if current.is_air() {
            return;
        }
        let new_item = if current.count <= n {
            ItemStack::AIR
        } else {
            let mut item = current.clone();
            item.count -= n;
            item
        };
        self.set_held_item(new_item);
    }

    /// Donne un item au joueur, ou le fait tomber à ses pieds si l'inventaire est plein.
    // shortcut: une pile ajoutée en partie puis refusée tombe en entier (doublon possible), à corriger quand l'inventaire saura dire ce qu'il a pris
    fn give_or_drop(&mut self, item: ItemStack) {
        if item.is_air() {
            return;
        }
        if !self
            .inventory_manager
            .add_item_to_main(&mut self.inventory, item.clone())
        {
            let feet = [self.position[0], self.position[1] - 1.0, self.position[2]];
            self.pending_item_spawns
                .push(PendingItemEntitySpawn::with_scatter(item, feet));
        }
    }

    /// Brush stroke on the clicked block, as BDS 1.26.70.3 answers each use of a brush (suite `pinceau`): sound
    /// `brush` at the block centre whatever the block, then a stroke on suspicious sand or gravel
    /// (`block::brushable`). The stroke that ends the brushing sends back the blocks of the click and wears the
    /// brush by one point.
    // shortcut: BDS also sends the whole inventory after each use and ends the brush's use after 200 ticks
    // (`CompletedUsingItem`), which the bench doesn't compare; the strokes come from the bot's clicks, never checked
    // with a real client holding the button. To do with the item use of the real client.
    fn brush_block(&mut self, clicked: [i32; 3], face: i32, responses: &mut Vec<Vec<u8>>) {
        let completed = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            let id = world.get(clicked);
            world.world_sound_with_data("brush", crate::block::world::center(clicked), id as i32);
            crate::block::brushable::brush(&mut world, clicked, face)
        };
        if completed {
            self.sync_used_blocks(clicked, face, responses);
            self.damage_held_item(1);
        }
    }
}
