//! Fenêtres des blocs côté joueur : ouverture (conteneur, coffre de l'Ender, poste), fermeture (cases du poste
//! rendues, spectateurs du bloc, animation), cases recopiées entre le joueur et la block entity, valeurs des fours
//! et de l'alambic (`ContainerSetData`), effets d'une recette de poste (niveaux, graine d'enchantement, enclume
//! usée, balise, expérience), effets de balise reçus et cases du crafteur. La logique des postes est dans
//! `crate::station` ; ce fichier fait le lien avec la connexion (PMMP `Player::setCurrentWindow`,
//! `removeCurrentWindow`, `InventoryManager::syncData`).

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemStack, ItemStackWrapper};
use mc_rs_proto::packets::station::{ContainerSetData, PlayerToggleCrafterSlotRequest};
use rand::Rng;

use super::Connection;
use crate::attribute::ids;
use crate::block::behavior::UiRequest;
use crate::block::container;
use crate::block::world::BlockWorld;
use crate::block_entities::BlockEntityKind;
use crate::inventory_manager::{InvKey, PendingOpen};
use crate::item_entities::{PendingItemEntitySpawn, THROW_HEIGHT};
use crate::player::WorldRequest;
use crate::station::{self, chest, enchanting, OpenWindow, Station, WindowSource};

/// Chance qu'une enclume s'abîme à chaque usage (dragonfly `handleCraftRecipeOptional`).
const ANVIL_DAMAGE_CHANCE: f64 = 0.12;
/// `LevelEvent::SOUND_ANVIL_USED` et `SOUND_ANVIL_BROKEN` (gophertunnel `level_event.go`).
const LEVEL_EVENT_ANVIL_USED: i32 = 1021;
const LEVEL_EVENT_ANVIL_BROKEN: i32 = 1020;

impl Connection {
    /// Ouvre la fenêtre demandée par un clic sur le bloc en `pos` (PMMP `Player::setCurrentWindow`). La fenêtre
    /// courante est fermée d'abord : ses cases de poste reviennent au joueur avant d'en remplir de nouvelles.
    pub(super) fn open_block_window(
        &mut self,
        ui: UiRequest,
        pos: [i32; 3],
        responses: &mut Vec<Vec<u8>>,
    ) {
        let mut out = Vec::new();
        self.close_before_open(&mut out);

        let source = match ui {
            UiRequest::Container => {
                let Ok(mut cache) = self.chunk_cache.lock() else {
                    return;
                };
                let w = BlockWorld::new(&mut cache);
                let Some(kind) = container::kind_of(w.get(pos)) else {
                    return;
                };
                let parts = match kind {
                    BlockEntityKind::Chest | BlockEntityKind::TrappedChest => chest::parts(&w, pos),
                    _ => vec![pos],
                };
                WindowSource::Block { kind, parts }
            }
            UiRequest::EnderChest => WindowSource::EnderChest,
            UiRequest::Station(s) => WindowSource::Station(s),
            UiRequest::Lectern | UiRequest::SignEditor { .. } => return,
        };
        let mut window = OpenWindow {
            source,
            pos,
            window_id: 0,
            data: Vec::new(),
        };
        match &window.source {
            WindowSource::Block { kind, parts } => {
                let Ok(mut cache) = self.chunk_cache.lock() else {
                    return;
                };
                let Some(items) = station::read_block_window(&mut cache, &window) else {
                    return;
                };
                self.inventory.window = items.into_iter().map(ItemStackWrapper::legacy).collect();
                let mut w = BlockWorld::new(&mut cache);
                if let Some(be) = w.block_entity(pos) {
                    window.data = station::window_data(*kind, &be.data);
                }
                let mut before = 0;
                for &part in parts {
                    let count = container::change_viewers(&mut w, part, 1);
                    if part == pos {
                        before = count;
                    }
                }
                chest::animate(&mut w, pos, before, true);
            }
            WindowSource::EnderChest => {
                self.inventory.window = self
                    .inventory
                    .ender_chest
                    .iter()
                    .cloned()
                    .map(ItemStackWrapper::legacy)
                    .collect();
                if let Ok(mut cache) = self.chunk_cache.lock() {
                    let mut w = BlockWorld::new(&mut cache);
                    let before = container::change_viewers(&mut w, pos, 1);
                    chest::animate(&mut w, pos, before, true);
                }
            }
            WindowSource::Station(s) => {
                self.inventory.station = vec![ItemStackWrapper::air(); s.size()];
                if *s == Station::Enchanting {
                    // BDS 1.26.66.1 envoie une liste d'options vide juste avant d'ouvrir la table.
                    self.inventory_manager.sync_enchanting_options(
                        Vec::new(),
                        &ItemStack::AIR,
                        &mut out,
                    );
                    self.inventory_manager.enchant_offer.input = Some(ItemStack::AIR);
                }
            }
            // Ouverte par `open_entity_window`, jamais par un bloc.
            WindowSource::Entity { .. } => return,
        }
        self.inventory_manager
            .on_current_window_change(&self.inventory, window, &mut out);
        for (id, payload) in out {
            responses.push(self.encode_compressed_packet(id, &payload));
        }
    }

    /// Ferme la fenêtre courante (et celle en attente d'ouverture) avant d'en ouvrir une autre.
    fn close_before_open(&mut self, out: &mut Vec<(u32, Vec<u8>)>) {
        self.inventory_manager.on_current_window_remove(out);
        if let Some(PendingOpen::Window(window)) = self.inventory_manager.pending_open.take() {
            self.inventory_manager.closed_windows.push(window);
        }
        self.finish_closed_windows();
    }

    /// Ouvre la fenêtre d'une entité (monture, bateau ou wagonnet à coffre) placée au bloc `pos`, avec
    /// ses cases `items` ; renvoie les paquets à envoyer au joueur.
    pub fn open_entity_window(
        &mut self,
        source: WindowSource,
        pos: [i32; 3],
        items: Vec<ItemStack>,
    ) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        self.close_before_open(&mut out);
        self.inventory.window = items.into_iter().map(ItemStackWrapper::legacy).collect();
        let window = OpenWindow {
            source,
            pos,
            window_id: 0,
            data: Vec::new(),
        };
        self.inventory_manager
            .on_current_window_change(&self.inventory, window, &mut out);
        out
    }

    /// Fermeture des fenêtres côté monde (PMMP `Player::removeCurrentWindow`, `TemporaryInventory::onClose`) :
    /// les cases d'un poste reviennent dans l'inventaire du joueur (le reste est lâché), le bloc compte un
    /// spectateur de moins et se referme au dernier.
    pub(super) fn finish_closed_windows(&mut self) {
        let closed = std::mem::take(&mut self.inventory_manager.closed_windows);
        for window in closed {
            match &window.source {
                WindowSource::Station(_) => {
                    let items = std::mem::take(&mut self.inventory.station);
                    for item in items.into_iter().map(|w| w.item) {
                        self.give_or_throw(item);
                    }
                }
                WindowSource::Block { parts, .. } => {
                    if let Ok(mut cache) = self.chunk_cache.lock() {
                        let mut w = BlockWorld::new(&mut cache);
                        let mut before = 0;
                        for &part in parts {
                            let count = container::change_viewers(&mut w, part, -1);
                            if part == window.pos {
                                before = count;
                            }
                        }
                        chest::animate(&mut w, window.pos, before, false);
                    }
                }
                WindowSource::EnderChest => {
                    if let Ok(mut cache) = self.chunk_cache.lock() {
                        let mut w = BlockWorld::new(&mut cache);
                        let before = container::change_viewers(&mut w, window.pos, -1);
                        chest::animate(&mut w, window.pos, before, false);
                    }
                }
                WindowSource::Entity { .. } => {}
            }
        }
    }

    /// Ferme la fenêtre ouverte par le serveur (changement de dimension, déconnexion, mort).
    pub fn close_current_window(&mut self, responses: &mut Vec<Vec<u8>>) {
        let mut out = Vec::new();
        self.inventory_manager.on_current_window_remove(&mut out);
        if let Some(PendingOpen::Window(window)) = self.inventory_manager.pending_open.take() {
            self.inventory_manager.closed_windows.push(window);
        }
        self.finish_closed_windows();
        for (id, payload) in out {
            responses.push(self.encode_compressed_packet(id, &payload));
        }
    }

    /// Objet rendu au joueur (PMMP `Inventory::addItem`), lâché devant lui s'il n'a plus de place
    /// (`Player::dropItem`).
    pub(super) fn give_or_throw(&mut self, item: ItemStack) {
        if let Some(rest) = self
            .inventory_manager
            .add_item_or_rest(&mut self.inventory, item)
        {
            self.throw_item(rest);
        }
    }

    /// `Player::dropItem` : l'objet part dans la direction du regard, depuis `THROW_HEIGHT` au-dessus des
    /// pieds, sans décalage vers l'avant (PMMP, et BDS 1.26.66.1 au relevé du 4 décembre 2026).
    pub(super) fn throw_item(&mut self, item: ItemStack) {
        if item.is_air() || item.count == 0 {
            return;
        }
        let feet = self.feet_position();
        let position = [feet[0], feet[1] + THROW_HEIGHT, feet[2]];
        let dir = crate::player::world::direction_vector(self.yaw, self.pitch);
        self.pending_item_spawns.push(
            PendingItemEntitySpawn::with_throw(item, position, dir)
                .thrown_by(self.entity_unique_id),
        );
    }

    /// Ce qu'un poste sait du joueur et du bloc avant une demande d'objets.
    pub(super) fn station_context(&mut self) -> station::CraftContext {
        let beacon_level = match &self.inventory_manager.window {
            Some(window) if window.station() == Some(Station::Beacon) => {
                self.chunk_cache.lock().map_or(0, |mut cache| {
                    station::beacon::level_at(&mut cache, window.pos)
                })
            }
            _ => 0,
        };
        station::CraftContext {
            xp_level: self
                .attributes
                .must_get(ids::EXPERIENCE_LEVEL)
                .current_value as i32,
            creative: !self.has_finite_resources(),
            beacon_level,
            actor_world_start: self
                .chunk_cache
                .lock()
                .map_or(0, |cache| cache.actor_world_start()),
            effects: Default::default(),
        }
    }

    /// Suite d'une demande d'objets : cases de la fenêtre recopiées dans le bloc ou le coffre de l'Ender, effets de
    /// la recette de poste, options de la table d'enchantement si son entrée a changé.
    pub(super) fn after_item_stack_request(
        &mut self,
        accepted: bool,
        station_touched: bool,
        effects: station::Effects,
        responses: &mut Vec<Vec<u8>>,
    ) {
        self.write_window_slots();
        if accepted {
            if effects.careful_restoration {
                let event = mc_rs_proto::packets::telemetry::careful_restoration_event(
                    self.entity_unique_id,
                );
                responses.push(self.encode_compressed_packet(
                    mc_rs_proto::packets::packet_id::LEGACY_TELEMETRY_EVENT,
                    &event,
                ));
            }
            self.apply_station_effects(effects);
        }
        if station_touched {
            self.refresh_enchanting_options(responses);
        }
    }

    /// Cases changées par le joueur, recopiées à leur place. Prendre la sortie d'un four rend l'expérience gardée
    /// par le four.
    fn write_window_slots(&mut self) {
        let writes = self.inventory_manager.drain_window_writes();
        if writes.is_empty() {
            return;
        }
        let Some(window) = self.inventory_manager.window.clone() else {
            return;
        };
        match &window.source {
            WindowSource::EnderChest => {
                for (slot, item) in writes {
                    if let Some(target) = self.inventory.ender_chest.get_mut(slot) {
                        *target = item;
                    }
                }
            }
            WindowSource::Block { kind, .. } => {
                let Ok(mut cache) = self.chunk_cache.lock() else {
                    return;
                };
                let mut xp = 0;
                for (slot, item) in writes {
                    let furnace = matches!(
                        kind,
                        BlockEntityKind::Furnace
                            | BlockEntityKind::BlastFurnace
                            | BlockEntityKind::Smoker
                    );
                    if furnace && slot == station::furnace::SLOT_RESULT {
                        let before = station::read_block_window(&mut cache, &window)
                            .and_then(|items| items.get(slot).map(|i| i.count))
                            .unwrap_or(0);
                        let after = if item.is_air() { 0 } else { item.count };
                        if after < before {
                            xp += station::furnace::take_stored_xp(&mut cache, window.pos);
                        }
                    }
                    station::write_block_window(&mut cache, &window, slot, item);
                }
                drop(cache);
                self.drop_xp(xp);
            }
            WindowSource::Station(_) => {}
            WindowSource::Entity { runtime_id, .. } => {
                self.entity_link.requests.push(
                    crate::entity_interact::PlayerRequest::EntitySlots {
                        runtime_id: *runtime_id,
                        writes,
                    },
                );
            }
        }
    }

    fn drop_xp(&mut self, amount: u32) {
        if amount > 0 {
            self.player.out.requests.push(WorldRequest::DropXp {
                position: self.feet_position(),
                amount,
            });
        }
    }

    /// Effets d'une recette de poste acceptée.
    fn apply_station_effects(&mut self, effects: station::Effects) {
        if effects.xp_levels_spent > 0 {
            // PMMP `ExperienceManager::subtractXpLevels`.
            let level = self.attributes.must_get_mut(ids::EXPERIENCE_LEVEL);
            let next = (level.current_value - effects.xp_levels_spent as f32).max(0.0);
            level.set_value(next, true);
        }
        if effects.regenerate_seed {
            // PMMP `Player::regenerateEnchantmentSeed` (`mt_rand` sur tout l'intervalle d'un int32).
            self.inventory.enchantment_seed = rand::thread_rng().gen();
        }
        let pos = self.inventory_manager.window.as_ref().map(|w| w.pos);
        if let (true, Some(pos)) = (effects.anvil_used, pos) {
            let creative = !self.has_finite_resources();
            if let Ok(mut cache) = self.chunk_cache.lock() {
                let mut w = BlockWorld::new(&mut cache);
                damage_anvil(&mut w, pos, creative);
            }
        }
        if let (Some((primary, secondary)), Some(pos)) = (effects.beacon, pos) {
            if let Ok(mut cache) = self.chunk_cache.lock() {
                station::beacon::set_effects(&mut cache, pos, primary, secondary);
            }
        }
        self.drop_xp(effects.xp_orbs);
    }

    /// Table d'enchantement : options recalculées quand l'objet d'entrée change, envoyées s'il y en a (PMMP
    /// `EnchantInventory::onSlotChange`).
    fn refresh_enchanting_options(&mut self, responses: &mut Vec<Vec<u8>>) {
        let Some(window) = self.inventory_manager.window.clone() else {
            return;
        };
        if window.station() != Some(Station::Enchanting) {
            return;
        }
        let input = self
            .inventory
            .station
            .get(enchanting::SLOT_INPUT)
            .map(|w| w.item.clone())
            .unwrap_or(ItemStack::AIR);
        if self.inventory_manager.enchant_offer.input.as_ref() == Some(&input) {
            return;
        }
        let options = match self.chunk_cache.lock() {
            Ok(mut cache) => enchanting::generate_options(
                &mut cache,
                window.pos,
                &input,
                self.inventory.enchantment_seed,
            ),
            Err(_) => return,
        };
        // PMMP n'envoie que des options non vides ; BDS 1.26.66.1 renvoie aussi la liste vide quand l'objet est
        // retiré ou enchanté, ce qui efface les options affichées.
        let mut out = Vec::new();
        self.inventory_manager
            .sync_enchanting_options(options, &input, &mut out);
        for (id, payload) in out {
            responses.push(self.encode_compressed_packet(id, &payload));
        }
        self.inventory_manager.enchant_offer.input = Some(input);
    }

    /// Un tick de jeu de la fenêtre ouverte : fermetures en attente, cases recopiées depuis le bloc (entonnoir,
    /// four), valeurs du four ou de l'alambic. La fenêtre se ferme si son bloc a disparu.
    pub(super) fn tick_window(&mut self) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        self.finish_closed_windows();
        let Some(window) = self.inventory_manager.window.clone() else {
            return responses;
        };
        let WindowSource::Block { kind, .. } = window.source else {
            return responses;
        };
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return responses;
        };
        let Some(items) = station::read_block_window(&mut cache, &window) else {
            drop(cache);
            self.close_current_window(&mut responses);
            return responses;
        };
        let data = BlockWorld::new(&mut cache)
            .block_entity(window.pos)
            .map(|be| be.data.clone())
            .unwrap_or_default();
        drop(cache);

        for (slot, item) in items.into_iter().enumerate() {
            let current = self
                .inventory
                .slot_ref(InvKey::Window, slot)
                .map(|w| &w.item);
            if current != Some(&item) {
                self.inventory_manager
                    .mirror_window_slot(&mut self.inventory, slot, item);
            }
        }
        self.inventory_manager.crafter_disabled = data.disabled_slots;
        for (property, value) in station::window_data(kind, &data) {
            let sent = &mut self.inventory_manager.window_data_sent;
            if sent.contains(&(property, value)) {
                continue;
            }
            sent.retain(|(p, _)| *p != property);
            sent.push((property, value));
            let payload = ContainerSetData {
                window_id: window.window_id,
                property,
                value,
            }
            .encode();
            responses.push(self.encode_compressed_packet(packet_id::CONTAINER_SET_DATA, &payload));
        }
        responses
    }

    /// Effets d'une balise (`EntityRequest::BeaconEffects`) : le joueur les reçoit s'il est dans la zone, un pavé
    /// de `radius` blocs autour de la balise qui monte jusqu'en haut du monde (vanilla `BeaconBlockEntity
    /// ::applyEffects`).
    pub fn receive_beacon_effects(
        &mut self,
        dimension: i32,
        position: [i32; 3],
        radius: i32,
        effects: &[crate::effects::EffectInstance],
    ) {
        if !self.is_in_game() || dimension != self.current_dimension || !self.is_alive() {
            return;
        }
        let feet = self.feet_position();
        let r = radius as f32;
        let inside = |axis: usize| {
            feet[axis] >= position[axis] as f32 - r && feet[axis] <= position[axis] as f32 + 1.0 + r
        };
        if !inside(0) || !inside(2) || feet[1] < position[1] as f32 - r {
            return;
        }
        for effect in effects {
            self.add_effect(effect.clone());
        }
    }

    /// `PlayerToggleCrafterSlotRequest` : case du crafteur activée ou désactivée depuis sa fenêtre.
    pub(super) fn handle_toggle_crafter_slot(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(request) = PlayerToggleCrafterSlotRequest::decode(reader) else {
            return Vec::new();
        };
        let open_here = self.inventory_manager.window.as_ref().is_some_and(|w| {
            w.pos == request.position
                && matches!(
                    w.source,
                    WindowSource::Block {
                        kind: BlockEntityKind::Crafter,
                        ..
                    }
                )
        });
        if !open_here {
            return Vec::new();
        }
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let mut w = BlockWorld::new(&mut cache);
            station::crafter::toggle_slot(&mut w, request.position, request.slot, request.disabled);
        }
        Vec::new()
    }
}

/// Coin du bloc : BDS 1.26.66.1 place le LevelEvent de l'enclume aux coordonnées entières du bloc.
fn corner(pos: [i32; 3]) -> [f32; 3] {
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

/// L'enclume sert : son, et hors créatif 12 % de chances de passer à l'état suivant (abîmée, très abîmée, cassée).
fn damage_anvil(w: &mut BlockWorld, pos: [i32; 3], creative: bool) {
    use crate::block::state;
    let id = w.get(pos);
    let next = match state::short_name(id) {
        "anvil" => Some("minecraft:chipped_anvil"),
        "chipped_anvil" => Some("minecraft:damaged_anvil"),
        "damaged_anvil" => None,
        _ => return,
    };
    if creative || !rand::thread_rng().gen_bool(ANVIL_DAMAGE_CHANCE) {
        w.level_event(LEVEL_EVENT_ANVIL_USED, corner(pos), 0);
        return;
    }
    match next.and_then(|name| state::convert(id, name)) {
        Some(damaged) => {
            w.level_event(LEVEL_EVENT_ANVIL_USED, corner(pos), 0);
            w.set(pos, damaged);
        }
        None => {
            w.level_event(LEVEL_EVENT_ANVIL_BROKEN, corner(pos), 0);
            w.remove(pos);
        }
    }
}
