//! Resource pack delivery.

use crate::io::ProtoWriter;

// ── ResourcePack delivery (0x52, 0x53, 0x54) ──

/// ResourcePackDataInfo (S→C, 0x52). Annonce métadata d'un pack au client.
///
/// PMMP envoie `$sha256` via `hash_file("sha256", path, true)` → RAW bytes
/// (32 bytes), pas hex. Le `CommonTypes::putString` côté PMMP est juste un
/// `var_u32 length + raw bytes` (string Bedrock, pas UTF-8 contraint).
pub struct ResourcePackDataInfo {
    pub pack_id: String, // UUID
    pub max_chunk_size: u32,
    pub chunk_count: u32,
    pub compressed_pack_size: u64,
    pub sha256: [u8; 32], // RAW SHA-256 bytes
    pub is_premium: bool,
    pub pack_type: u8, // enum ResourcePackType : 4 = comportements, 6 = ressources (0 n'existe pas)
}

impl ResourcePackDataInfo {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_string(&self.pack_id);
        w.write_u32_le(self.max_chunk_size);
        w.write_u32_le(self.chunk_count);
        w.write_u64_le(self.compressed_pack_size);
        // var_u32 length + 32 raw bytes (PMMP CommonTypes::putString sur raw sha).
        w.write_byte_array(&self.sha256);
        w.write_bool(self.is_premium);
        w.write_u8(self.pack_type);
        w.into_bytes()
    }
}

/// ResourcePackChunkData (S→C, 0x53). Envoie un chunk d'un pack au client.
pub struct ResourcePackChunkData {
    pub pack_id: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub data: Vec<u8>,
}

impl ResourcePackChunkData {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(self.data.len() + 32);
        w.write_string(&self.pack_id);
        w.write_u32_le(self.chunk_index);
        w.write_u64_le(self.offset);
        // PMMP utilise putString → le client attend une string PRECEDED par
        // VarUInt32 length puis raw bytes.
        w.write_byte_array(&self.data);
        w.into_bytes()
    }
}

/// ResourcePackChunkRequest (C→S, 0x54). Le client demande un chunk.
pub struct ResourcePackChunkRequest {
    pub pack_id: String,
    pub chunk_index: u32,
}

impl ResourcePackChunkRequest {
    pub fn decode(
        reader: &mut crate::io::ProtoReader,
    ) -> Result<Self, crate::io::reader::ProtoReadError> {
        let pack_id = reader.read_string()?;
        let chunk_index = reader.read_u32_le()?;
        Ok(Self {
            pack_id,
            chunk_index,
        })
    }
}
