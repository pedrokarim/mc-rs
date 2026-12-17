//! Cartes du joueur : carte vide utilisée dans le vide, demande d'image du client (`MapInfoRequest`), et à chaque
//! tick les cartes portées (image, marqueur, dessin du terrain). Données et formats : `crate::map`.

use mc_rs_proto::packets::maps::{ClientboundMapItemData, MapInfoRequest, MapTrackedObject};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::item_use::{popped, UseResult};
use super::Connection;
use crate::inventory_manager::InvKey;
use crate::map::{self, MapData};
use crate::player::items::item_name;

/// Marqueurs envoyés tous les 5 ticks, le premier un tick après l'image (BDS 1.26.70.3, suites `objets` et des
/// cartes).
const DECORATION_INTERVAL: u32 = 5;
/// Image dessinée 21 ticks après la première, puis redessinée à ce rythme si elle a changé.
const RENDER_INTERVAL: u32 = 20;
/// Son de la carte vide utilisée (BDS : `ui.cartography_table.take_result`).
const CREATE_MAP_SOUND: &str = "ui.cartography_table.take_result";

impl Connection {
    fn send_map(&mut self, packet: &ClientboundMapItemData) {
        self.player
            .out
            .to_self
            .push((packet_id::CLIENTBOUND_MAP_ITEM_DATA, packet.encode()));
    }

    fn center_here(&self) -> [i32; 2] {
        let feet = self.feet_position();
        [map::center_for(feet[0], 0), map::center_for(feet[2], 0)]
    }

    fn actor_world_start(&self) -> u32 {
        self.chunk_cache
            .lock()
            .map(|c| c.actor_world_start())
            .unwrap_or(0)
    }

    /// Nouvelle carte d'échelle 0 centrée sur le joueur, identifiant pris au compteur des acteurs.
    fn create_map_here(&self) -> MapData {
        map::create(
            self.actor_world_start(),
            0,
            self.center_here(),
            self.current_dimension as u8,
        )
    }

    /// Carte `id` avec les identifiants des échelles qui l'englobent, réservés au besoin.
    fn map_with_parents(&self, id: i64) -> Option<MapData> {
        map::ensure_parents(self.actor_world_start(), id)
    }

    /// Marqueur du joueur et joueur suivi, avec l'image entière si `with_texture`.
    fn map_update(&self, data: &MapData, with_texture: bool) -> ClientboundMapItemData {
        let marker = (i32::from(data.dimension) == self.current_dimension)
            .then(|| data.player_marker(self.feet_position(), self.yaw))
            .flatten();
        data.update_packet(
            marker.into_iter().collect(),
            vec![MapTrackedObject::Entity(self.entity_unique_id)],
            with_texture,
        )
    }

    /// Carte vide utilisée dans le vide : nouvelle carte centrée sur le joueur, cinq identifiants (la carte et
    /// les quatre échelles qui l'englobent), son, puis la carte remplie remplace la carte vide (ou rejoint
    /// l'inventaire s'il en reste). BDS 1.26.70.3, suite `objets`, `dans-le-vide-empty_map`.
    pub(super) fn use_empty_map(
        &mut self,
        item: &mut ItemStack,
        returned: &mut Vec<ItemStack>,
    ) -> UseResult {
        let Some(network_id) = crate::item_registry::network_id(map::FILLED_MAP) else {
            return UseResult::None;
        };
        let created = self.create_map_here();
        let Some(data) = self.map_with_parents(created.id) else {
            return UseResult::None;
        };
        self.send_map(&data.creation_packet());

        let mut filled = ItemStack::new(network_id, 1, 0);
        map::set_map_id(&mut filled, data.id, Some(map::next_name_index()));
        let eyes = self.position.map(f32::floor);
        self.broadcast_sound_all(LevelSoundEvent::non_actor(CREATE_MAP_SOUND, eyes));
        // BDS renvoie l'inventaire en entier (InventoryContent), jamais la case seule : suite `objets`,
        // `dans-le-vide-empty_map`.
        // shortcut: BDS renvoie aussi les fenêtres 120, 124 et 119, et les quatre encore au relâcher ; seul
        // l'inventaire principal est renvoyé, à compléter si un harnais compare ces fenêtres.
        self.inventory_manager.request_sync_contents(InvKey::Main);
        // Java `EmptyMapItem::use` : la carte vide est consommée hors créatif ; la carte remplie la remplace
        // s'il n'en restait qu'une, sinon elle rejoint l'inventaire.
        if self.has_finite_resources() {
            if item.count <= 1 {
                *item = filled;
                return UseResult::Success;
            }
            *item = popped(item);
        }
        returned.push(filled);
        UseResult::Success
    }

    /// `MapInfoRequest` : le client affiche une carte dont il n'a pas l'image. BDS 1.26.70.3 (suite des cartes)
    /// renvoie la création de la carte, puis l'image entière avec le marqueur et le joueur suivi.
    pub(super) fn handle_map_info_request(&mut self, request: MapInfoRequest) {
        let Some(data) = self.map_with_parents(request.map_id) else {
            return;
        };
        self.send_map(&data.creation_packet());
        let packet = self.map_update(&data, true);
        self.send_map(&packet);
    }

    /// Cartes portées dans l'inventaire ou la seconde main : identifiant donné à une carte qui n'en a pas,
    /// image entière à la prise, marqueurs tous les 5 ticks, terrain dessiné tant que la carte est en main.
    // shortcut: seul le marqueur du joueur qui porte la carte est envoyé (ni les autres porteurs ni les cadres),
    // à relever avec un second joueur et un cadre dans la suite des cartes.
    pub(super) fn tick_maps(&mut self) {
        let held_slot = self.inventory.held_slot as usize;
        let mut carried: Vec<(i64, bool)> = Vec::new();
        let mut to_regenerate = Vec::new();
        for slot in 0..self.inventory.slots.len() {
            let item = &self.inventory.slots[slot].item;
            if item_name(item) != Some(map::FILLED_MAP) {
                continue;
            }
            let id = match map::map_id_of(item) {
                Some(id) => {
                    if map::has_regenerate_flag(item) {
                        to_regenerate.push(slot);
                    }
                    id
                }
                None => {
                    // Carte remplie sans identifiant (`/give`, inventaire créatif) : nouvelle carte ici ; carte
                    // d'exploration de la structure visée depuis le joueur pour une valeur de destination, avec
                    // `map_display_players`, comme BDS 1.26.70.3 (suite `cartes`, harnais `give-<valeur>`).
                    // shortcut: BDS donne l'identifiant dès le `/give` (InventoryContent), mc-rs au tick suivant
                    // (InventorySlot), à reprendre si un harnais compare ces paquets d'inventaire.
                    let mut item = item.clone();
                    match self.create_exploration_map_here(item.meta) {
                        Some(id) => {
                            map::set_map_id(&mut item, id, None);
                            map::set_display_players(&mut item);
                        }
                        None => map::set_map_id(&mut item, self.create_map_here().id, None),
                    }
                    let id = map::map_id_of(&item).unwrap_or_default();
                    self.inventory_manager
                        .set_slot(&mut self.inventory, InvKey::Main, slot, item);
                    id
                }
            };
            carried.push((id, slot == held_slot));
        }
        if let Some(id) = Some(&self.inventory.offhand.item)
            .filter(|item| item_name(item) == Some(map::FILLED_MAP))
            .and_then(map::map_id_of)
        {
            carried.push((id, true));
        }
        carried.sort_unstable();
        carried.dedup_by(|later, kept| {
            let same = later.0 == kept.0;
            if same {
                kept.1 |= later.1;
            }
            same
        });

        self.player
            .map_views
            .retain(|id, _| carried.iter().any(|(c, _)| c == id));
        for (id, held) in carried {
            self.tick_map(id, held);
        }
        for slot in to_regenerate {
            self.regenerate_map(slot);
        }
    }

    /// Carte d'exploration de la destination de valeur `aux` cherchée depuis le joueur ; son identifiant.
    fn create_exploration_map_here(&self, aux: u32) -> Option<i64> {
        let destination = map::exploration::destination_of(aux)?;
        let feet = self.feet_position();
        let origin = [feet[0].floor() as i32, feet[2].floor() as i32];
        map::exploration::create(destination, origin).map(|map| map.id)
    }

    /// Carte tirée dans un coffre ou un échange (`map_regenerate`), au premier tick dans l'inventaire : BDS
    /// 1.26.70.3 envoie encore l'image de la carte du tirage, puis la remplace par une nouvelle carte cherchée
    /// depuis le joueur (nouvel identifiant, cinq de plus au compteur) et retire `map_regenerate` (suite `cartes`,
    /// harnais `tresor-naufrage`).
    // shortcut: sans structure trouvée depuis le joueur, l'objet garde sa carte et perd seulement l'indicateur ; à
    // relever sur BDS avec une destination introuvable.
    fn regenerate_map(&mut self, slot: usize) {
        let mut item = self.inventory.slots[slot].item.clone();
        if let Some(id) = self.create_exploration_map_here(item.meta) {
            map::set_map_id(&mut item, id, None);
        }
        map::clear_regenerate_flag(&mut item);
        self.inventory_manager
            .set_slot(&mut self.inventory, InvKey::Main, slot, item);
    }

    fn tick_map(&mut self, id: i64, held: bool) {
        // BDS réserve les échelles englobantes la première fois que la carte est tenue (suite des cartes).
        let known = if held {
            self.map_with_parents(id)
        } else {
            map::get(id)
        };
        let data = match known {
            Some(data) => data,
            None => {
                // Carte dont les données manquent (monde d'une autre version) : recréée ici.
                let data = MapData::new(id, 0, self.center_here(), self.current_dimension as u8);
                map::insert(data.clone());
                data
            }
        };
        let age = match self.player.map_views.get_mut(&id) {
            Some(age) => {
                *age += 1;
                *age
            }
            None => {
                self.player.map_views.insert(id, 0);
                self.send_map(&data.update_packet(Vec::new(), Vec::new(), true));
                return;
            }
        };
        let same_dimension = i32::from(data.dimension) == self.current_dimension;
        let rendered = held
            && same_dimension
            && !data.locked
            && age > RENDER_INTERVAL
            && age % RENDER_INTERVAL == 1
            && self.render_map(id);
        if !rendered && age % DECORATION_INTERVAL != 1 {
            return;
        }
        let Some(data) = map::get(id) else {
            return;
        };
        let packet = self.map_update(&data, rendered);
        self.send_map(&packet);
    }

    /// Dessine la carte `id` depuis les chunks en mémoire ; vrai si l'image a changé.
    fn render_map(&mut self, id: i64) -> bool {
        let Some(data) = map::get(id) else {
            return false;
        };
        let pixels = match self.chunk_cache.lock() {
            Ok(cache) => map::render::render(&cache, data.start(), data.scale),
            Err(_) => return false,
        };
        if pixels == data.pixels {
            return false;
        }
        map::with_maps(|maps| {
            if let Some(map) = maps.get_mut(&id) {
                map.pixels = pixels;
                map.dirty = true;
            }
        });
        true
    }
}
