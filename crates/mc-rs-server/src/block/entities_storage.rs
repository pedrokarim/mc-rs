//! TNT amorcée et blocs qui tombent dans la sauvegarde du monde, aux champs de BDS 1.26.66.1 (relevé : TNT
//! invoquée, sable lâché de 35 blocs, serveur arrêté pendant la mèche et la chute, puis relu).
//!
//! - `minecraft:tnt` : `Fuse` (ticks restants, octet), `IsFuseLit` (1), `AllowUnderwater`, `Pos` à la position
//!   réseau (pieds + 0,49 : TNT invoquée en y −60, AddActor et sauvegarde en −59,51). Relue, elle explose à la
//!   fin de la mèche restante.
//! - `minecraft:falling_block` : `FallingBlock` (nom, états, version), `FallDistance`, `Pos` à la position
//!   réseau. BDS écrit aussi `Time` (ticks de chute) et `Variant` (identifiant réseau haché du bloc), que mc-rs
//!   ne suit pas et n'écrit pas.
//!
//! Seule la sauvegarde est ici ; le comportement reste dans `entities.rs`.

use mc_rs_nbt::{NbtCompound, NbtTag};

use super::{BlockEntities, Body, Broadcast, FallingBlock, PrimedTnt, NETWORK_OFFSET};
use crate::entity_storage::keys::qualified_id;
use crate::entity_storage::nbt::{self as n, put};
use crate::world::block_state_lookup;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};

impl Body {
    /// Corps relu : pieds sous la position réseau sauvegardée, mouvement et sol de la sauvegarde.
    fn load(c: &NbtCompound) -> Option<Body> {
        let [x, y, z] = n::floats::<3>(c, "Pos")?;
        let motion = n::floats::<3>(c, "Motion").unwrap_or_default();
        let mut body = Body::new([x, y - NETWORK_OFFSET, z], motion);
        body.on_ground = n::flag(c, "OnGround");
        body.fall_distance = n::float(c, "FallDistance").unwrap_or(0.0).max(0.0);
        Some(body)
    }

    fn actor_nbt(&self, identifier: &str, start: u32, definitions: &[&str]) -> NbtCompound {
        let mut c = n::actor(
            identifier,
            qualified_id(start, self.unique_id),
            self.network_position(),
        );
        n::motion(&mut c, self.motion, self.on_ground, definitions);
        c
    }
}

impl BlockEntities {
    /// Dimension et pieds de chaque TNT amorcée et de chaque bloc qui tombe (chunks à garder chargés).
    pub fn positions(&self) -> impl Iterator<Item = (i32, [f32; 3])> + '_ {
        let tnt = self.tnt.iter().map(|t| (t.dimension, t.body.position));
        tnt.chain(self.falling.iter().map(|f| (f.dimension, f.body.position)))
    }

    /// TNT et blocs qui tombent à sauvegarder : (dimension, pieds, identifiant unique, NBT).
    pub fn saved(&self, start: u32) -> Vec<(i32, [f32; 3], i64, NbtCompound)> {
        let tnt = self.tnt.iter().map(|t| {
            let mut c = t
                .body
                .actor_nbt("minecraft:tnt", start, &["+minecraft:tnt"]);
            put(
                &mut c,
                "Fuse",
                NbtTag::Byte(t.fuse.min(i8::MAX as u32) as i8),
            );
            put(&mut c, "IsFuseLit", NbtTag::Byte(1));
            // shortcut: `AllowUnderwater` toujours à 0 (la TNT sous-marine de l'édition Éducation n'est pas
            // gardée après l'apparition), à reprendre si mc-rs active les blocs de chimie.
            put(&mut c, "AllowUnderwater", NbtTag::Byte(0));
            (t.dimension, t.body.position, t.body.unique_id, c)
        });
        let falling = self.falling.iter().map(|f| {
            let mut c = f.body.actor_nbt("minecraft:falling_block", start, &[]);
            put(
                &mut c,
                "FallingBlock",
                NbtTag::Compound(block_state_lookup::description(f.block)),
            );
            put(&mut c, "FallDistance", NbtTag::Float(f.body.fall_distance));
            (f.dimension, f.body.position, f.body.unique_id, c)
        });
        tnt.chain(falling).collect()
    }

    /// Remet dans le monde une TNT amorcée relue ; renvoie son AddActor, avec les métadonnées de `spawn`.
    pub fn load_tnt(&mut self, c: &NbtCompound, dimension: i32) -> Option<Broadcast> {
        let body = Body::load(c)?;
        let fuse = n::byte(c, "Fuse").unwrap_or(80).max(1) as u32;
        let underwater = n::flag(c, "AllowUnderwater");
        let flags = entity_flags::HAS_GRAVITY | entity_flags::HAS_COLLISION | (1 << 10);
        let metadata = vec![
            (0, 7, MetadataValue::Long(flags)),
            (2, 2, MetadataValue::Int(underwater as i32)),
            (55, 2, MetadataValue::Int(fuse as i32)),
        ];
        let add = body.add_packet("minecraft:tnt", metadata);
        self.tnt.push(PrimedTnt {
            dimension,
            body,
            fuse,
            flags,
            moving: false,
        });
        Some(Broadcast {
            dimension,
            packets: vec![add],
        })
    }

    /// Remet dans le monde un bloc qui tombe relu ; renvoie son AddActor, avec les métadonnées de `spawn`.
    pub fn load_falling_block(&mut self, c: &NbtCompound, dimension: i32) -> Option<Broadcast> {
        let block =
            n::compound(c, "FallingBlock").and_then(block_state_lookup::from_description)?;
        let body = Body::load(c)?;
        let flags = entity_flags::HAS_GRAVITY | entity_flags::HAS_COLLISION;
        let metadata = vec![
            (0, 7, MetadataValue::Long(flags)),
            (2, 2, MetadataValue::Int(block as i32)),
        ];
        let add = body.add_packet("minecraft:falling_block", metadata);
        self.falling.push(FallingBlock {
            dimension,
            body,
            block,
            landing: None,
            remove_in: None,
        });
        Some(Broadcast {
            dimension,
            packets: vec![add],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::world::EntityRequest;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn primed_tnt_and_falling_sand_read_back() {
        let mut entities = BlockEntities::new();
        entities.spawn(
            0,
            EntityRequest::PrimedTnt {
                position: [12.5, -60.0, 0.5],
                fuse: 56,
                works_underwater: false,
            },
        );
        entities.spawn(
            0,
            EntityRequest::FallingBlock {
                position: [15, -25, 0],
                block: BLOCKS.get("minecraft:sand"),
                unique_id: crate::player_registry::next_entity_id(),
            },
        );
        let saved = entities.saved(1);
        assert_eq!(saved.len(), 2);
        let tnt = &saved[0].3;
        // BDS : TNT aux pieds en −60, `Pos` en −59,51.
        assert_eq!(n::floats::<3>(tnt, "Pos").map(|p| p[1]), Some(-59.51));
        assert_eq!(n::byte(tnt, "Fuse"), Some(56));
        let sand = &saved[1].3;
        assert_eq!(
            n::compound(sand, "FallingBlock").and_then(|b| n::string(b, "name")),
            Some("minecraft:sand")
        );

        let mut back = BlockEntities::new();
        assert!(back.load_tnt(tnt, 0).is_some());
        assert!(back.load_falling_block(sand, 0).is_some());
        assert_eq!(back.tnt[0].fuse, 56);
        assert!((back.tnt[0].body.position[1] - -60.0).abs() < 1e-4);
        assert_eq!(back.falling[0].block, BLOCKS.get("minecraft:sand"));
    }
}
