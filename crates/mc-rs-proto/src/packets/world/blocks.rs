//! Block update packets.

// ── UpdateBlock (S→C, 0x15) ──

pub struct UpdateBlock {
    pub position: [i32; 3], // BlockPos gophertunnel 944 : VarInt32 signé X/Y/Z
    pub runtime_id: u32,    // VarUInt32
    pub flags: u32,         // VarUInt32 (FLAG_NETWORK=2 | FLAG_NEIGHBORS=1 = 3)
    pub layer: u32,         // VarUInt32 (0 = main)
}

impl UpdateBlock {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(20);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_u32(self.runtime_id);
        w.write_var_u32(self.flags);
        w.write_var_u32(self.layer);
        w.into_bytes()
    }
}

// ── UpdateBlockSynced (S→C, 0x6E) ──

/// Bloc changé avec la transition bloc ↔ entité qui l'accompagne (Mojang `UpdateBlockSyncedPacket`, gophertunnel
/// `update_block_synced.go`) : BDS 1.26.70.3 l'envoie quand un bloc devient une entité qui tombe (échafaudage, banc
/// de parité, suite `echafaudage`).
pub struct UpdateBlockSynced {
    pub position: [i32; 3],
    pub runtime_id: u32,
    pub flags: u32,
    pub layer: u32,
    /// Entité qui tombe, d'où vient ou où va le bloc.
    pub entity_unique_id: u64,
    /// `BLOCK_TO_ENTITY` ou `ENTITY_TO_BLOCK`.
    pub transition: u64,
}

impl UpdateBlockSynced {
    /// Le bloc devient une entité qui tombe.
    pub const BLOCK_TO_ENTITY: u64 = 1;
    /// L'entité qui tombe redevient un bloc.
    pub const ENTITY_TO_BLOCK: u64 = 2;

    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_u32(self.runtime_id);
        w.write_var_u32(self.flags);
        w.write_var_u32(self.layer);
        w.write_var_u64(self.entity_unique_id);
        w.write_var_u64(self.transition);
        w.into_bytes()
    }
}

// ── UpdateSubChunkBlocks (S→C, 172) ──

/// Un bloc changé dans un sous-chunk (Mojang `UpdateSubChunkNetworkBlockInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChunkBlockChange {
    pub position: [i32; 3],
    pub runtime_id: u32,
    pub flags: u32,
    /// Entité de la transition bloc ↔ entité (bloc qui tombe), sinon `NO_SYNCED_ENTITY` comme BDS 1.26.66.1.
    pub synced_entity_unique_id: u64,
    pub synced_type: u32,
}

/// `synced_entity_unique_id` d'un changement sans entité : -1 (tous les bits à 1) chez BDS 1.26.66.1, banc de
/// parité, suite `survie-liquides`.
pub const NO_SYNCED_ENTITY: u64 = u64::MAX;

/// Blocs changés d'un même sous-chunk, en un paquet (Mojang `UpdateSubChunkBlocksPacket`, gophertunnel
/// `update_sub_chunk_blocks.go`) : origine du sous-chunk en coordonnées de bloc, puis les changements de
/// la couche principale et ceux de la seconde couche (eau des blocs immergés). BDS l'envoie pour
/// `/fill` et `/clone`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateSubChunkBlocks {
    pub sub_chunk_origin: [i32; 3],
    pub standard: Vec<SubChunkBlockChange>,
    pub extra: Vec<SubChunkBlockChange>,
}

impl UpdateSubChunkBlocks {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(16 + self.standard.len() * 12);
        for v in self.sub_chunk_origin {
            w.write_var_i32(v);
        }
        for list in [&self.standard, &self.extra] {
            w.write_var_u32(list.len() as u32);
            for change in list {
                for v in change.position {
                    w.write_var_i32(v);
                }
                w.write_var_u32(change.runtime_id);
                w.write_var_u32(change.flags);
                w.write_var_u64(change.synced_entity_unique_id);
                w.write_var_u32(change.synced_type);
            }
        }
        w.into_bytes()
    }
}
