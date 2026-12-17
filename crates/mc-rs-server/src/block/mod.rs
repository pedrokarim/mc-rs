//! Système de blocs, port du modèle de PMMP (`block/Block.php`, `world/World.php`, `world/BlockTransaction.php`,
//! `block/utils/*`) : état des blocs lu dans la palette (`state`), données physiques de BDS (`physics`),
//! comportements par bloc (`behavior`, `families`), pose et interaction (`interact`), mises à jour programmées,
//! des voisins et aléatoires (`updater`), accès au monde (`world`).
//!
//! Documentation : `dev-docs/06-BLOCK-SYSTEM.md`.

pub mod bed;
pub mod behavior;
pub mod brushable;
pub mod command_tiles;
pub mod container;
pub mod entities;
pub mod facing;
pub mod families;
pub mod interact;
pub mod jukebox;
pub mod physics;
pub mod projectile_hit;
pub mod redstone;
pub mod server;
pub mod shelf;
pub mod sign;
pub mod state;
pub mod support;
pub mod tiles;
pub mod trial_spawner;
pub mod updater;
pub mod vault;
pub mod world;

#[cfg(test)]
pub mod testing;
