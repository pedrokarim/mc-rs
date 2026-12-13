//! Panneaux côté joueur : éditeur ouvert (`OpenSign`), texte renvoyé par le client (`BlockActorData`), verrou libéré
//! au départ du joueur. Règles du bloc et de la tuile : `block::sign`.

use bytes::Bytes;
use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::OpenSign;
use tracing::debug;

use super::Connection;
use crate::block::sign::{self, EditOutcome};
use crate::block::world::BlockWorld;

/// PMMP `InGamePacketHandler::handleBlockActorData` : bloc à plus de 100 blocs du joueur ignoré.
const MAX_EDIT_DISTANCE_SQ: f32 = 10_000.0;

impl Connection {
    /// Verrouille le panneau en `pos` pour ce joueur et lui ouvre l'éditeur de la face `front` (PMMP
    /// `Player::openSignEditor`). `resend` renvoie la tuile d'abord, comme BDS juste après la pose.
    pub(super) fn open_sign_editor(
        &mut self,
        pos: [i32; 3],
        front: bool,
        resend: bool,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let opened = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            let mut world = BlockWorld::new(&mut cache);
            sign::open_editor(&mut world, pos, self.entity_unique_id, resend)
        };
        if !opened {
            return;
        }
        self.editing_sign = Some(pos);
        let open = OpenSign {
            position: pos,
            front,
        };
        responses.push(self.encode_compressed_packet(packet_id::OPEN_SIGN, &open.encode()));
    }

    /// BlockActorData du client (0x38) : position en trois VarInt32, puis la NBT réseau de la tuile éditée. Seuls les
    /// panneaux y répondent ; un texte refusé renvoie la tuile au joueur, comme BDS.
    pub(super) fn handle_block_actor_data(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let (Ok(x), Ok(y), Ok(z)) = (
            reader.read_var_i32(),
            reader.read_var_i32(),
            reader.read_var_i32(),
        ) else {
            return Vec::new();
        };
        let pos = [x, y, z];
        let mut buf = Bytes::copy_from_slice(reader.remaining_bytes());
        let Ok(root) = mc_rs_nbt::read_nbt_network(&mut buf) else {
            debug!("[{}] BlockActorData illisible en {pos:?}", self.addr);
            return Vec::new();
        };
        let feet = self.feet_position();
        let dist_sq: f32 = (0..3)
            .map(|i| (pos[i] as f32 + 0.5 - feet[i]).powi(2))
            .sum();
        if dist_sq > MAX_EDIT_DISTANCE_SQ {
            return Vec::new();
        }
        let owner = self.xuid.clone().unwrap_or_default();
        let (outcome, tile) = {
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return Vec::new();
            };
            let mut world = BlockWorld::new(&mut cache);
            let outcome = sign::edit(
                &mut world,
                pos,
                &root.compound,
                self.entity_unique_id,
                &owner,
            );
            let tile = (outcome == EditOutcome::Refused)
                .then(|| world.block_entity(pos).map(|be| be.network_nbt()))
                .flatten();
            (outcome, tile)
        };
        debug!("[{}] texte de panneau en {pos:?} : {outcome:?}", self.addr);
        if outcome == EditOutcome::Applied && self.editing_sign == Some(pos) {
            self.editing_sign = None;
        }
        let Some(nbt) = tile else {
            return Vec::new();
        };
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
        for v in pos {
            writer.write_var_i32(v);
        }
        writer.write_raw(&nbt);
        vec![self.encode_compressed_packet(packet_id::BLOCK_ACTOR_DATA, &writer.into_bytes())]
    }

    /// Libère le panneau que le joueur éditait encore (déconnexion sans fermer l'éditeur).
    pub fn release_sign(&mut self) {
        let Some(pos) = self.editing_sign.take() else {
            return;
        };
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let mut world = BlockWorld::new(&mut cache);
            sign::release(&mut world, pos, self.entity_unique_id);
        }
    }
}
