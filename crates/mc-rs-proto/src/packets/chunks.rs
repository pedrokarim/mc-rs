use crate::io::ProtoWriter;

// ── LevelChunk (S→C, 0x3A) ──

pub struct LevelChunk {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub dimension_id: i32,
    pub sub_chunk_count: u32,
    /// Sub-chunk request mode: number of sub-chunks the client may request, from the bottom of the world up to the
    /// highest non-empty one (`sub_chunk_count` is then 0 and the payload holds no sub-chunk). `None`: every
    /// sub-chunk is in the payload.
    pub sub_chunk_limit: Option<i32>,
    pub cache_enabled: bool,
    pub payload: Vec<u8>, // serialized sub-chunks + biomes + borders + tiles
}

impl LevelChunk {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(self.payload.len() + 32);
        w.write_var_i32(self.chunk_x);
        w.write_var_i32(self.chunk_z);
        w.write_var_i32(self.dimension_id);
        // Protocole 2168 : nombre de sous-chunks sans sentinelle, limite de
        // requête client optionnelle (absente : pas de mode requête), liste des
        // blobs de cache toujours présente (vide sans cache).
        // Réf : gophertunnel `packet/level_chunk.go`, CloudburstProtocol
        // `LevelChunkSerializer_v2168`, schéma `LevelChunkPacketPayload.json`.
        w.write_var_u32(self.sub_chunk_count);
        // "Client Request SubChunk Limit", int32 with zigzag varint encoding (BDS 1.26.70.3: 10 for a column whose
        // highest non-empty sub-chunk is the tenth).
        w.write_bool(self.sub_chunk_limit.is_some());
        if let Some(limit) = self.sub_chunk_limit {
            w.write_var_i32(limit);
        }
        w.write_bool(self.cache_enabled);
        w.write_var_u32(0);
        w.write_byte_array(&self.payload);
        // Protocole 2225 : « Is Client Biome Update » (booléen, requis). Faux :
        // les biomes du chunk ne remplacent pas ceux que le client a déjà,
        // comme dragonfly. Réf : schéma `LevelChunkPacketPayload.json`
        // (ordinal 7), gophertunnel `ClientBiomeUpdate`, CloudburstProtocol
        // `LevelChunkSerializer_v2225`.
        w.write_bool(false);
        w.into_bytes()
    }
}

// ── SubChunkRequest (C→S, 175) and SubChunk (S→C, 174) ──
//
// Mojang `SubChunkRequestPacketPayload` and `SubChunkPacketPayload` (v1.26.70), gophertunnel
// `packet/sub_chunk_request.go` and `protocol/sub_chunk.go`; checked against the bytes of BDS 1.26.70.3 (suite
// `connexion`).

/// Sub-chunk position (three little-endian int32, not varints).
fn write_sub_chunk_pos(w: &mut ProtoWriter, pos: [i32; 3]) {
    for c in pos {
        w.write_i32_le(c);
    }
}

/// Sub-chunks the client asks for after a `LevelChunk` in request mode: offsets around a centre.
#[derive(Debug, Clone, PartialEq)]
pub struct SubChunkRequest {
    pub dimension: i32,
    pub offsets: Vec<[i8; 3]>,
    pub center: [i32; 3],
}

impl SubChunkRequest {
    pub fn decode(
        reader: &mut crate::io::ProtoReader,
    ) -> Result<Self, crate::io::reader::ProtoReadError> {
        let dimension = reader.read_var_i32()?;
        let count = reader.read_var_u32()? as usize;
        let mut offsets = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            offsets.push([reader.read_i8()?, reader.read_i8()?, reader.read_i8()?]);
        }
        let center = [
            reader.read_i32_le()?,
            reader.read_i32_le()?,
            reader.read_i32_le()?,
        ];
        Ok(Self {
            dimension,
            offsets,
            center,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32 + self.offsets.len() * 3);
        w.write_var_i32(self.dimension);
        w.write_var_u32(self.offsets.len() as u32);
        for o in &self.offsets {
            for c in o {
                w.write_i8(*c);
            }
        }
        write_sub_chunk_pos(&mut w, self.center);
        w.into_bytes()
    }
}

/// Result of one requested sub-chunk (`SubChunkRequestResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SubChunkResult {
    Success = 1,
    LevelChunkDoesntExist = 2,
    WrongDimension = 3,
    PlayerDoesntExist = 4,
    IndexOutOfBounds = 5,
    SuccessAllAir = 6,
}

/// Height map of a sub-chunk (`HeightMapDataType`): per column, the height relative to the bottom of the sub-chunk,
/// 16 when it is above, -1 when it is below.
#[derive(Debug, Clone, PartialEq)]
pub enum SubChunkHeightMap {
    NoData,
    HasData(Box<[[i8; 16]; 16]>),
    AllTooHigh,
    AllTooLow,
}

impl SubChunkHeightMap {
    fn type_id(&self) -> u8 {
        match self {
            Self::NoData => 0,
            Self::HasData(_) => 1,
            Self::AllTooHigh => 2,
            Self::AllTooLow => 3,
        }
    }
}

/// Height map type, then its 16 rows of 16 heights when it has data (each row prefixed by its length).
fn write_height_map(w: &mut ProtoWriter, type_id: u8, map: &SubChunkHeightMap) {
    w.write_u8(type_id);
    w.write_bool(matches!(map, SubChunkHeightMap::HasData(_)));
    if let SubChunkHeightMap::HasData(rows) = map {
        for row in rows.iter() {
            w.write_var_u32(16);
            for h in row {
                w.write_i8(*h);
            }
        }
    }
}

/// Render height map type "AllCopied": the render height map is the height map.
const RENDER_HEIGHT_MAP_ALL_COPIED: u8 = 4;

/// One entry of a `SubChunk` packet (blob cache off).
#[derive(Debug, Clone, PartialEq)]
pub struct SubChunkEntry {
    pub offset: [i8; 3],
    pub result: SubChunkResult,
    /// Serialized sub-chunk followed by the network NBT of its block entities; `None` for an entry without data
    /// (all air, error).
    pub payload: Option<Vec<u8>>,
    pub height_map: SubChunkHeightMap,
    /// Render height map when it differs from the height map; `None`: "AllCopied" next to a height map with data,
    /// the height map's own type otherwise, as BDS sends it.
    pub render_height_map: Option<SubChunkHeightMap>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubChunk {
    pub dimension: i32,
    pub center: [i32; 3],
    pub entries: Vec<SubChunkEntry>,
}

impl SubChunk {
    pub fn encode(&self) -> Vec<u8> {
        let size: usize = self
            .entries
            .iter()
            .map(|e| e.payload.as_ref().map_or(0, Vec::len) + 300)
            .sum();
        let mut w = ProtoWriter::with_capacity(32 + size);
        // Blob cache off, as BDS serves the bench.
        w.write_bool(false);
        w.write_var_i32(self.dimension);
        write_sub_chunk_pos(&mut w, self.center);
        w.write_var_u32(self.entries.len() as u32);
        for e in &self.entries {
            for c in e.offset {
                w.write_i8(c);
            }
            w.write_u8(e.result as u8);
            w.write_bool(e.payload.is_some());
            if let Some(payload) = &e.payload {
                w.write_byte_array(payload);
            }
            write_height_map(&mut w, e.height_map.type_id(), &e.height_map);
            match &e.render_height_map {
                Some(render) => write_height_map(&mut w, render.type_id(), render),
                None => {
                    let render = match e.height_map {
                        SubChunkHeightMap::HasData(_) => RENDER_HEIGHT_MAP_ALL_COPIED,
                        ref other => other.type_id(),
                    };
                    w.write_u8(render);
                    w.write_bool(false);
                }
            }
            // No blob identifier without the cache.
            w.write_bool(false);
        }
        w.into_bytes()
    }
}

// ── RequestChunkRadius (C→S, 0x45) ──

pub struct RequestChunkRadius {
    pub radius: i32,
}

impl RequestChunkRadius {
    pub fn decode(
        reader: &mut crate::io::ProtoReader,
    ) -> Result<Self, crate::io::reader::ProtoReadError> {
        let radius = reader.read_var_i32()?;
        Ok(Self { radius })
    }
}

// ── ChunkRadiusUpdated (S→C, 0x46) ──

pub struct ChunkRadiusUpdated {
    pub radius: i32,
}

impl ChunkRadiusUpdated {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_var_i32(self.radius);
        w.into_bytes()
    }
}

// ── NetworkChunkPublisherUpdate (S→C, 0x79) ──

pub struct NetworkChunkPublisherUpdate {
    pub position: [i32; 3], // BlockPos (varint32 x3)
    pub radius: u32,        // varuint32 (in blocks)
}

impl NetworkChunkPublisherUpdate {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        // SignedBlockPosition: 3x VarInt32 (signed) — matches PMMP putSignedBlockPosition
        w.write_var_i32(self.position[0]);
        w.write_var_i32(self.position[1]);
        w.write_var_i32(self.position[2]);
        w.write_var_u32(self.radius);
        // Saved chunks — empty list
        w.write_u32_le(0);
        w.into_bytes()
    }
}

#[cfg(test)]
mod sub_chunk_tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// First `SubChunkRequest` of the bench bot to BDS 1.26.70.3 (suite `connexion`): column (1, -6), 24 offsets
    /// from y -4 to 19.
    #[test]
    fn sub_chunk_request_round_trips_bds_bytes() {
        let bytes = hex("001800fc0000fd0000fe0000ff00000000000100000200000300000400000500000600000700000800000900000a00000b00000c00000d00000e00000f000010000011000012000013000100000000000000faffffff");
        let pkt = SubChunkRequest::decode(&mut crate::io::ProtoReader::new(&bytes)).unwrap();
        assert_eq!(pkt.dimension, 0);
        assert_eq!(pkt.center, [1, 0, -6]);
        assert_eq!(pkt.offsets.len(), 24);
        assert_eq!(pkt.offsets[0], [0, -4, 0]);
        assert_eq!(pkt.offsets[23], [0, 19, 0]);
        assert_eq!(pkt.encode(), bytes);
    }

    /// Header of the `LevelChunk` BDS 1.26.70.3 sends for the same column in request mode: no sub-chunk, limit 10,
    /// cache off, 1 066 bytes of payload.
    #[test]
    fn level_chunk_request_mode_header_matches_bds() {
        let pkt = LevelChunk {
            chunk_x: 1,
            chunk_z: -6,
            dimension_id: 0,
            sub_chunk_count: 0,
            sub_chunk_limit: Some(10),
            cache_enabled: false,
            payload: vec![0; 1066],
        };
        let bytes = pkt.encode();
        assert_eq!(bytes[..10], hex("020b000001140000aa08")[..]);
        assert_eq!(bytes.len(), 1077);
    }

    #[test]
    fn sub_chunk_entries_follow_the_bds_layout() {
        let mut rows = Box::new([[16i8; 16]; 16]);
        rows[3][4] = 7;
        let pkt = SubChunk {
            dimension: 0,
            center: [1, 0, -6],
            entries: vec![
                SubChunkEntry {
                    offset: [0, 4, 0],
                    result: SubChunkResult::Success,
                    payload: Some(vec![9, 1, 4]),
                    height_map: SubChunkHeightMap::HasData(rows),
                    render_height_map: None,
                },
                SubChunkEntry {
                    offset: [0, 6, 0],
                    result: SubChunkResult::SuccessAllAir,
                    payload: None,
                    height_map: SubChunkHeightMap::AllTooLow,
                    render_height_map: None,
                },
            ],
        };
        let bytes = pkt.encode();
        // Cache off, dimension 0, centre (1, 0, -6), two entries.
        assert_eq!(bytes[..15], hex("00000100000000000000faffffff02")[..]);
        // First entry: offset, Success, payload present (3 bytes), height map type 1 with data, then 16 rows of 16.
        assert_eq!(bytes[15..27], hex("000400010103090104010110")[..]);
        let second = 15 + 3 + 1 + 1 + 1 + 3 + 1 + 1 + 16 * 17 + 1 + 1 + 1;
        assert_eq!(bytes[second..], hex("00060006000300030000")[..]);
    }
}
