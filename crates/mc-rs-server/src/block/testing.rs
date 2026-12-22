//! Outils de test : monde plat en mémoire et ticks de blocs.

use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Monde plat temporaire, zone de 5 × 5 chunks autour de l'origine chargée.
pub fn flat_cache(name: &str) -> ChunkCache {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("mc-rs-blocks-{name}-{unique}"));
    let mut cache = ChunkCache::new(&dir, 1, "flat");
    for cx in -2..=2 {
        for cz in -2..=2 {
            cache.get_block(cx * 16, 0, cz * 16);
        }
    }
    cache
}

/// Hauteur du sol du monde plat : premier bloc d'air au-dessus de la colonne (0, 0).
pub fn ground(cache: &mut ChunkCache) -> i32 {
    (-64..320)
        .find(|&y| cache.get_block(0, y, 0) == BLOCKS.air)
        .unwrap()
}

/// Nether with a walled stone floor of 19 × 19 blocks, clear of the terrain, and the height above it.
pub fn nether_floor() -> (ChunkCache, i32) {
    let mut cache = ChunkCache::with_shared_storage(None, 1, "flat", 1);
    let y = 100;
    for cx in -2..=2 {
        for cz in -2..=2 {
            cache.get_block(cx * 16, y, cz * 16);
        }
    }
    for x in -10i32..=10 {
        for z in -10i32..=10 {
            let wall = x.abs() == 10 || z.abs() == 10;
            let inside = if wall { BLOCKS.stone } else { BLOCKS.air };
            cache.set_block(x, y - 1, z, BLOCKS.stone);
            cache.set_block(x, y, z, inside);
            cache.set_block(x, y + 1, z, inside);
        }
    }
    run(&mut cache, 20);
    (cache, y)
}

/// `ticks` ticks de jeu sans joueur (pas de ticks aléatoires).
pub fn run(cache: &mut ChunkCache, ticks: u32) {
    for _ in 0..ticks {
        super::updater::tick(cache, &[]);
    }
}

/// Joueur debout, regard horizontal selon `yaw`.
pub fn player(yaw: f32) -> super::behavior::PlayerView {
    super::behavior::PlayerView {
        hungry: true,
        yaw,
        pitch: 0.0,
        eyes: [0.5, 100.0, 0.5],
        position: [0.5, 100.0 - crate::player::EYE_HEIGHT, 0.5],
        sneaking: false,
        creative: false,
        unique_id: -4_294_967_295,
    }
}

fn item(name: &str) -> mc_rs_proto::packets::player::ItemStack {
    super::world::item_stack(name, 1).unwrap_or(mc_rs_proto::packets::player::ItemStack::AIR)
}

/// Clic droit avec `item_name` sur la face `face` du bloc `clicked`, comme `Connection::use_item_on` (sans
/// l'inventaire) : interaction, puis pose. Rend le contexte de l'interaction si elle a eu lieu.
pub fn use_item(
    cache: &mut ChunkCache,
    item_name: &str,
    clicked: [i32; 3],
    face: super::facing::Facing,
    click: [f32; 3],
    yaw: f32,
) -> Option<super::behavior::InteractContext> {
    let use_ctx = super::interact::UseContext {
        clicked,
        face,
        click,
        item: item(item_name),
        item_name: item_name.to_string(),
        player: player(yaw),
    };
    let mut world = super::world::BlockWorld::new(cache);
    let outcome = super::interact::interact(&mut world, &use_ctx);
    if outcome.handled {
        return Some(outcome.ctx);
    }
    if let Some(block) = super::interact::block_for_item(item_name) {
        if let Some((_, tx)) = super::interact::placement_transaction(&world, &use_ctx, block) {
            super::interact::apply_placement(&mut world, &tx, block);
        }
    }
    None
}

/// Bloc à une position, sans chargement.
pub fn block(cache: &ChunkCache, pos: [i32; 3]) -> u32 {
    cache
        .peek_block(pos[0], pos[1], pos[2])
        .unwrap_or(BLOCKS.air)
}
