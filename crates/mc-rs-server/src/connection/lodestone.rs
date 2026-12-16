//! Boussole liée à une magnétite, et demande de sa position par le client.
//!
//! Relevé sur BDS 1.26.70.3 (suite `objets`, `sur-bloc-compass`), dans cet ordre : `PositionTrackingDBServerBroadcast`
//! (mise à jour de l'entrée), tout l'inventaire où la boussole est devenue `lodestone_compass` avec
//! `trackingHandle`, puis le son `lodestone_compass.link_compass_to_lodestone` au centre de la magnétite. Le
//! registre des positions est `world/position_tracking.rs`.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::tracking::PositionTrackingDbClientRequest;
use mc_rs_proto::packets::world::LevelSoundEvent;
use tracing::debug;

use super::Connection;

const LINK_SOUND: &str = "lodestone_compass.link_compass_to_lodestone";

impl Connection {
    /// Boussole, liée ou non, tenue en case `slot` et cliquée sur la magnétite `lodestone`.
    // shortcut: une boussole du tas devient liée, le reste du tas reste en main, en survie comme en créatif ;
    // BDS n'a été relevé qu'avec une boussole seule en survie, à relever avec un tas et en créatif
    pub(super) fn link_compass_to_lodestone(
        &mut self,
        lodestone: [i32; 3],
        slot: usize,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let Some(compass) = crate::item_registry::network_id("minecraft:lodestone_compass") else {
            return;
        };
        let Ok((tracking_id, update)) = self
            .worlds
            .position_tracking()
            .lock()
            .map(|mut tracking| tracking.link(self.current_dimension, lodestone))
        else {
            return;
        };
        responses.push(
            self.encode_compressed_packet(
                packet_id::POSITION_TRACKING_DB_SERVER_BROADCAST,
                &update,
            ),
        );

        let mut nbt = NbtCompound::new();
        nbt.insert("trackingHandle".into(), NbtTag::Int(tracking_id));
        let linked = ItemStack {
            id: compass,
            count: 1,
            meta: 0,
            block_runtime_id: 0,
            extra_data: crate::item_extra_data::with_nbt(&nbt),
        };
        let held = &mut self.inventory.slots[slot].item;
        if held.count <= 1 {
            *held = linked;
        } else {
            held.count -= 1;
            if self.inventory.add_item(linked.clone()) > 0 {
                self.pending_item_spawns.push(
                    crate::item_entities::PendingItemEntitySpawn::with_scatter(
                        linked,
                        self.position,
                    ),
                );
            }
        }
        self.push_inventory_sync(responses);

        let center = [
            lodestone[0] as f32 + 0.5,
            lodestone[1] as f32 + 0.5,
            lodestone[2] as f32 + 0.5,
        ];
        let mut sound = LevelSoundEvent::world_sound(LINK_SOUND, center);
        sound.actor_unique_id = self.entity_unique_id;
        let payload = sound.encode();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_SOUND_EVENT, &payload));
        self.broadcasts
            .push((packet_id::LEVEL_SOUND_EVENT, payload));
    }

    /// `PositionTrackingDBClientRequest` : le client demande où pointe une boussole liée.
    pub(super) fn handle_position_tracking_request(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        let request = match PositionTrackingDbClientRequest::decode(reader) {
            Ok(request) => request,
            Err(e) => {
                debug!(
                    "[{}] PositionTrackingDBClientRequest illisible : {e}",
                    self.addr
                );
                return Vec::new();
            }
        };
        let Ok(answer) = self
            .worlds
            .position_tracking()
            .lock()
            .map(|tracking| tracking.broadcast(request.tracking_id))
        else {
            return Vec::new();
        };
        vec![self
            .encode_compressed_packet(packet_id::POSITION_TRACKING_DB_SERVER_BROADCAST, &answer)]
    }
}
