//! Clés LevelDB des acteurs, relevées sur une sauvegarde de BDS 1.26.66.1.
//!
//! - `digp` + index du chunk (8 octets, 12 hors de l'Overworld, comme les autres clés de chunk) : la
//!   liste des clés d'acteurs du chunk, 8 octets chacune, mises bout à bout. BDS écrit une liste vide
//!   pour un chunk sauvegardé sans acteur.
//! - `actorprefix` + clé de l'acteur (8 octets) : le NBT little-endian de l'acteur.
//!
//! La clé d'un acteur, ce sont deux entiers de 32 bits gros-boutistes : le numéro du démarrage du monde
//! (1 au premier lancement, 2 au suivant…) et le compteur d'identifiants de ce démarrage, remis à 1 à
//! chaque lancement. L'`UniqueID` du NBT porte les mêmes nombres : `compteur − (démarrage << 32)`
//! (relevé : clé `00000001 00000017` pour l'`UniqueID` −4294967273, clé `00000002 00000001` pour
//! −8589934591 au deuxième lancement).

use rusty_leveldb::LdbIterator;

pub const DIGEST_PREFIX: &[u8] = b"digp";
pub const ACTOR_PREFIX: &[u8] = b"actorprefix";
/// Numéro du dernier démarrage, propre à mc-rs (BDS le garde dans `level.dat`, `worldStartCount`).
const WORLD_START_KEY: &[u8] = b"mcrs:world_start_count";

/// Clé d'un acteur : démarrage puis compteur, en gros-boutiste.
pub type ActorKey = [u8; 8];

/// Chunk d'un acteur : dimension, x et z du chunk.
pub type ChunkPos = (i32, i32, i32);

/// Index d'un chunk dans les clés LevelDB (dragonfly `mcdb/db.go`) : x, z, puis la dimension hors de
/// l'Overworld.
pub fn chunk_index((dim, cx, cz): ChunkPos) -> Vec<u8> {
    let mut key = Vec::with_capacity(12);
    key.extend_from_slice(&cx.to_le_bytes());
    key.extend_from_slice(&cz.to_le_bytes());
    if dim != 0 {
        key.extend_from_slice(&(dim as u32).to_le_bytes());
    }
    key
}

pub fn digest_key(chunk: ChunkPos) -> Vec<u8> {
    [DIGEST_PREFIX, &chunk_index(chunk)].concat()
}

pub fn actor_key(key: &ActorKey) -> Vec<u8> {
    [ACTOR_PREFIX, key].concat()
}

/// Clé d'un acteur dont l'identifiant de la session est `unique`, au démarrage `start`.
pub fn storage_key(start: u32, unique: i64) -> ActorKey {
    let mut key = [0u8; 8];
    key[..4].copy_from_slice(&start.to_be_bytes());
    key[4..].copy_from_slice(&(unique as u32).to_be_bytes());
    key
}

/// `UniqueID` écrit dans le NBT pour un identifiant de la session : `compteur − (démarrage << 32)`.
/// Un identifiant déjà négatif vient d'une sauvegarde (propriétaire d'un animal relu) et reste tel quel.
pub fn qualified_id(start: u32, id: i64) -> i64 {
    if id < 0 {
        id
    } else {
        i64::from(id as u32) - (i64::from(start) << 32)
    }
}

/// Clés d'une liste `digp`.
pub fn parse_digest(bytes: &[u8]) -> Vec<ActorKey> {
    bytes.as_chunks::<8>().0.to_vec()
}

/// Numéro de ce démarrage, enregistré dans la base. Un monde qui n'en a pas encore (monde neuf, ou écrit
/// par BDS) part après le plus grand démarrage de ses clés d'acteurs, pour ne jamais en réutiliser une.
pub fn next_world_start(db: &mut rusty_leveldb::DB) -> u32 {
    let previous = db
        .get(WORLD_START_KEY)
        .and_then(|v| <[u8; 4]>::try_from(v.as_slice()).ok())
        .map(u32::from_le_bytes)
        .unwrap_or_else(|| highest_start(db));
    let start = previous.saturating_add(1);
    db.put(WORLD_START_KEY, &start.to_le_bytes()).ok();
    start
}

fn highest_start(db: &mut rusty_leveldb::DB) -> u32 {
    let Ok(mut it) = db.new_iter() else {
        return 0;
    };
    it.seek(ACTOR_PREFIX);
    let (mut key, mut value) = (Vec::new(), Vec::new());
    let mut highest = 0;
    while it.valid() && it.current(&mut key, &mut value) && key.starts_with(ACTOR_PREFIX) {
        if let Some(high) = key.get(ACTOR_PREFIX.len()..ACTOR_PREFIX.len() + 4) {
            highest = highest.max(u32::from_be_bytes(high.try_into().unwrap_or_default()));
        }
        if !it.advance() {
            break;
        }
    }
    highest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_follow_bds() {
        // BDS 1.26.66.1, premier lancement : zombie d'`UniqueID` −4294967273, clé 00000001 00000017.
        assert_eq!(storage_key(1, 0x17), [0, 0, 0, 1, 0, 0, 0, 0x17]);
        assert_eq!(qualified_id(1, 0x17), -4_294_967_273);
        // Deuxième lancement : vache −8589934591, clé 00000002 00000001.
        assert_eq!(storage_key(2, 1), [0, 0, 0, 2, 0, 0, 0, 1]);
        assert_eq!(qualified_id(2, 1), -8_589_934_591);
        assert_eq!(qualified_id(3, -4_294_967_295), -4_294_967_295);
        assert_eq!(
            &digest_key((0, 0, -1))[4..],
            &[0, 0, 0, 0, 255, 255, 255, 255]
        );
        assert_eq!(digest_key((1, 2, 3)).len(), 16);
    }
}
