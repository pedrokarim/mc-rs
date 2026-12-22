//! Seaux d'eau et de lave : PMMP `item/Bucket.php` (remplir) et `item/LiquidBucket.php` (vider), avec le
//! waterlogging de dragonfly (`item/bucket.go`) que PMMP ne gère pas : un seau d'eau vidé sur un bloc qui peut
//! contenir de l'eau la met dans sa seconde couche, un seau vide reprend l'eau d'un bloc gorgé d'eau.
//! L'écoulement qui suit est l'affaire de `liquid_flow` (le changement de bloc le déclenche).
//!
//! Seaux à créature et seau de neige poudreuse : relevés sur BDS 1.26.70.3 (suite `objets`, `seau-*`). Le seau de
//! poisson, d'axolotl ou de têtard pose une source d'eau puis la créature au centre de ce bloc, regard à 0, avec son
//! « spawn » ; le seau de cube de soufre pose la créature sans eau ni « spawn » ; le seau de neige poudreuse pose le
//! bloc. Le joueur en survie garde un seau vide.

use tracing::info;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{ItemInteractionData, ItemStack};
use mc_rs_proto::packets::world::LevelSoundEvent;

use crate::liquid_flow::{Kind, Liquid};
use crate::mob_entities::MobKind;
use crate::world::block_registry::BLOCKS;

use super::Connection;

/// Contenu d'un seau.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Empty,
    Liquid(Kind),
    Creature(Creature),
    PowderSnow,
}

/// Créature d'un seau : son espèce, l'eau posée avec elle et le son du seau vidé (BDS 1.26.70.3).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Creature {
    item: &'static str,
    kind: MobKind,
    in_water: bool,
    sound: &'static str,
}

const BUCKET_EMPTY_FISH: &str = "bucket.empty.fish";
const BUCKET_EMPTY_LAND_ANIMAL: &str = "bucket.empty.land_animal";
const BUCKET_EMPTY_POWDER_SNOW: &str = "bucket.empty.powder_snow";

/// Seaux à créature, avec le son que BDS 1.26.70.3 joue quand on les vide.
const CREATURES: [Creature; 7] = [
    fish("minecraft:cod_bucket", MobKind::Cod),
    fish("minecraft:salmon_bucket", MobKind::Salmon),
    fish("minecraft:pufferfish_bucket", MobKind::Pufferfish),
    fish("minecraft:tropical_fish_bucket", MobKind::TropicalFish),
    Creature {
        item: "minecraft:axolotl_bucket",
        kind: MobKind::Axolotl,
        in_water: true,
        sound: LevelSoundEvent::BUCKET_EMPTY_WATER,
    },
    Creature {
        item: "minecraft:tadpole_bucket",
        kind: MobKind::Tadpole,
        in_water: true,
        sound: LevelSoundEvent::BUCKET_EMPTY_WATER,
    },
    Creature {
        item: "minecraft:sulfur_cube_bucket",
        kind: MobKind::SulfurCube,
        in_water: false,
        sound: BUCKET_EMPTY_LAND_ANIMAL,
    },
];

const fn fish(item: &'static str, kind: MobKind) -> Creature {
    Creature {
        item,
        kind,
        in_water: true,
        sound: BUCKET_EMPTY_FISH,
    }
}

fn content_of(item_name: &str) -> Option<Content> {
    match item_name {
        "minecraft:bucket" => Some(Content::Empty),
        "minecraft:water_bucket" => Some(Content::Liquid(Kind::Water)),
        "minecraft:lava_bucket" => Some(Content::Liquid(Kind::Lava)),
        "minecraft:powder_snow_bucket" => Some(Content::PowderSnow),
        _ => CREATURES
            .iter()
            .find(|c| c.item == item_name)
            .map(|c| Content::Creature(*c)),
    }
}

fn bucket_name(content: Content) -> &'static str {
    match content {
        Content::Empty => "minecraft:bucket",
        Content::Liquid(Kind::Water) => "minecraft:water_bucket",
        Content::Liquid(Kind::Lava) => "minecraft:lava_bucket",
        Content::Creature(creature) => creature.item,
        Content::PowderSnow => "minecraft:powder_snow_bucket",
    }
}

const NETHER: i32 = 1;

/// Décalage du bloc voisin par la face cliquée.
fn face_offset(face: i32) -> Option<[i32; 3]> {
    Some(match face {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        5 => [1, 0, 0],
        _ => return None,
    })
}

impl Connection {
    /// Vrai si l'objet tenu est un seau géré ici (il a alors été utilisé, ou l'action est sans effet).
    pub(super) fn try_use_bucket(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        let held = &self.inventory.slots[self.inventory.held_slot as usize].item;
        let Some(content) = crate::item_registry::item_name_by_id(held.id).and_then(content_of)
        else {
            return false;
        };
        let clicked = interaction.block_position;
        let used = match content {
            Content::Empty => self.fill_bucket(clicked, responses),
            Content::Liquid(kind) => self.empty_bucket(interaction, kind, responses),
            Content::Creature(creature) => {
                self.empty_creature_bucket(interaction, creature, responses)
            }
            Content::PowderSnow => self.empty_powder_snow_bucket(interaction, responses),
        };
        if used && (0..6).contains(&interaction.face) {
            self.sync_used_blocks(clicked, interaction.face, responses);
        }
        true
    }

    /// PMMP `Bucket::onInteractBlock` : une source de liquide (ou l'eau d'un bloc gorgé d'eau) passe dans le
    /// seau.
    fn fill_bucket(&mut self, pos: [i32; 3], responses: &mut Vec<Vec<u8>>) -> bool {
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return false;
        };
        let block = cache.get_block(pos[0], pos[1], pos[2]);
        let waterlogged = Liquid::from_id(cache.get_liquid(pos[0], pos[1], pos[2]));
        let (kind, layer) = match (Liquid::from_id(block), waterlogged) {
            (Some(l), _) if l.is_source() => (l.kind, 0),
            (None, Some(l)) if l.is_source() => (l.kind, 1),
            _ => return false,
        };
        if crate::block::families::bubble::is_column(block) {
            // The bucket takes the column with its water (BDS 1.26.70.3, `colonnes-de-bulles/seau`).
            crate::block::world::BlockWorld::new(&mut cache).set_with_liquid(
                pos,
                BLOCKS.air,
                &[(BLOCKS.air, 3)],
            );
            drop(cache);
        } else if layer == 0 {
            cache.set_block(pos[0], pos[1], pos[2], BLOCKS.air);
            drop(cache);
            self.broadcast_block_layer(pos, BLOCKS.air, layer, responses);
        } else {
            // Seconde couche : envoyée en fin de tick, après les blocs renvoyés au joueur, comme BDS 1.26.66.1
            // (banc de parité, `survie-liquides/dalle-videe`) ; l'eau qui coulait autour sèche.
            crate::block::world::BlockWorld::new(&mut cache).set_liquid(pos, BLOCKS.air);
            drop(cache);
        }
        let sound = match kind {
            Kind::Water => LevelSoundEvent::BUCKET_FILL_WATER,
            Kind::Lava => LevelSoundEvent::BUCKET_FILL_LAVA,
        };
        self.broadcast_bucket_sound(sound, responses);
        self.swap_held_bucket(Content::Liquid(kind));
        info!("[{}] Seau rempli ({:?}) en {:?}", self.addr, kind, pos);
        true
    }

    /// PMMP `LiquidBucket::onInteractBlock` : le liquide est posé (source, forme `water` ou `lava` comme chez
    /// BDS) à la place du bloc cliqué s'il est remplaçable, sinon à côté selon la face ; l'eau entre dans un
    /// bloc qui peut la contenir.
    fn empty_bucket(
        &mut self,
        interaction: &ItemInteractionData,
        kind: Kind,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        let Some((pos, layer)) = self.place_liquid(interaction, kind, responses) else {
            return false;
        };
        let sound = match kind {
            // The water of a bucket evaporates in the Nether: only the sizzle of `place_liquid` is heard.
            Kind::Water if self.current_dimension == NETHER => None,
            Kind::Water => Some(LevelSoundEvent::BUCKET_EMPTY_WATER),
            Kind::Lava => Some(LevelSoundEvent::BUCKET_EMPTY_LAVA),
        };
        if let Some(sound) = sound {
            self.broadcast_bucket_sound(sound, responses);
        }
        self.swap_held_bucket(Content::Empty);
        info!(
            "[{}] Seau vidé ({:?}) en {:?}, couche {}",
            self.addr, kind, pos, layer
        );
        true
    }

    /// Seau à créature : l'eau d'abord (comme un seau d'eau), puis la créature au centre du bloc, demandée à
    /// `entity_interact` ; le cube de soufre se pose sans eau, là où irait un bloc.
    fn empty_creature_bucket(
        &mut self,
        interaction: &ItemInteractionData,
        creature: Creature,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        let pos = if creature.in_water {
            self.place_liquid(interaction, Kind::Water, responses)
                .map(|(pos, _)| pos)
        } else {
            self.replaceable_target(interaction)
        };
        let Some(pos) = pos else {
            return false;
        };
        self.broadcast_bucket_sound(creature.sound, responses);
        self.swap_held_bucket(Content::Empty);
        self.entity_link
            .requests
            .push(crate::entity_interact::PlayerRequest::SpawnFromBucket {
                kind: creature.kind,
                position: [pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5],
                spawn_sound: creature.in_water,
            });
        info!("[{}] Seau vidé ({}) en {:?}", self.addr, creature.item, pos);
        true
    }

    /// Seau de neige poudreuse : le bloc est posé à la place du bloc cliqué s'il est remplaçable, sinon à côté.
    fn empty_powder_snow_bucket(
        &mut self,
        interaction: &ItemInteractionData,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        let Some(pos) = self.replaceable_target(interaction) else {
            return false;
        };
        let block = BLOCKS.get("minecraft:powder_snow");
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.set_block(pos[0], pos[1], pos[2], block);
        } else {
            return false;
        }
        self.broadcast_block_layer(pos, block, 0, responses);
        self.broadcast_bucket_sound(BUCKET_EMPTY_POWDER_SNOW, responses);
        self.swap_held_bucket(Content::Empty);
        true
    }

    /// Bloc cliqué s'il est remplaçable (sans être un liquide), sinon son voisin par la face cliquée s'il l'est.
    fn replaceable_target(&mut self, interaction: &ItemInteractionData) -> Option<[i32; 3]> {
        let clicked = interaction.block_position;
        let side = face_offset(interaction.face)?;
        let adjacent = [
            clicked[0] + side[0],
            clicked[1] + side[1],
            clicked[2] + side[2],
        ];
        let mut cache = self.chunk_cache.lock().ok()?;
        let mut free = |p: [i32; 3]| {
            let id = cache.get_block(p[0], p[1], p[2]);
            Liquid::from_id(id).is_none()
                && crate::block_attachment::is_replaceable(BLOCKS.name_for(id).unwrap_or(""))
        };
        if free(clicked) {
            Some(clicked)
        } else if free(adjacent) {
            Some(adjacent)
        } else {
            None
        }
    }

    /// Pose la source de liquide d'un seau vidé ; rend le bloc et la couche, ou `None` si rien ne la reçoit.
    fn place_liquid(
        &mut self,
        interaction: &ItemInteractionData,
        kind: Kind,
        responses: &mut Vec<Vec<u8>>,
    ) -> Option<([i32; 3], u32)> {
        let clicked = interaction.block_position;
        let side = face_offset(interaction.face)?;
        let adjacent = [
            clicked[0] + side[0],
            clicked[1] + side[1],
            clicked[2] + side[2],
        ];
        let source = Liquid::new(kind, 0, false).id();
        let mut cache = self.chunk_cache.lock().ok()?;
        // A bubble column is already full: the bucket empties into it and nothing changes (BDS 1.26.70.3,
        // `colonnes-de-bulles/seau`).
        let column = cache.get_block(clicked[0], clicked[1], clicked[2]);
        if kind == Kind::Water && crate::block::families::bubble::is_column(column) {
            return Some((clicked, 1));
        }
        let accepts_water = |cache: &mut crate::world::chunk_cache::ChunkCache, p: [i32; 3]| {
            kind == Kind::Water
                && crate::block_liquid::can_contain_liquid(cache.get_block(p[0], p[1], p[2]))
                && cache.get_block(p[0], p[1], p[2]) != BLOCKS.air
                && cache.get_liquid(p[0], p[1], p[2]) == BLOCKS.air
        };
        let replaceable = |cache: &mut crate::world::chunk_cache::ChunkCache, p: [i32; 3]| {
            let id = cache.get_block(p[0], p[1], p[2]);
            crate::block_attachment::is_replaceable(BLOCKS.name_for(id).unwrap_or(""))
        };
        // Ordre de dragonfly : bloc cliqué (gorgé d'eau ou remplacé), puis bloc voisin. BDS ne remplace pas un
        // liquide cliqué : le seau d'eau vidé sur une source de lave pose l'eau au-dessus, et la lave durcit.
        let clicked_liquid =
            Liquid::from_id(cache.get_block(clicked[0], clicked[1], clicked[2])).is_some();
        let (pos, layer) = if accepts_water(&mut cache, clicked) {
            (clicked, 1)
        } else if !clicked_liquid && replaceable(&mut cache, clicked) {
            (clicked, 0)
        } else if accepts_water(&mut cache, adjacent) {
            (adjacent, 1)
        } else if replaceable(&mut cache, adjacent) {
            (adjacent, 0)
        } else {
            return None;
        };
        if kind == Kind::Water && cache.dimension() == NETHER {
            // Nothing is placed, in a slab either (BDS 1.26.70.3, `liquides-nether/eau-seau` and `dalle-noyee`).
            drop(cache);
            let center = pos.map(|v| v as f32 + 0.5);
            let payload = LevelSoundEvent::world_sound("fizz", center).encode();
            responses.push(self.encode_compressed_packet(packet_id::LEVEL_SOUND_EVENT, &payload));
            self.broadcasts
                .push((packet_id::LEVEL_SOUND_EVENT, payload));
            return Some((pos, layer));
        }
        if layer == 1 {
            // Seconde couche : envoyée en fin de tick, après les blocs renvoyés au joueur, puis l'eau coule hors du
            // bloc noyé, comme chez BDS 1.26.66.1 (banc de parité, `survie-liquides/dalle-noyee`).
            crate::block::world::BlockWorld::new(&mut cache).set_liquid(pos, source);
            drop(cache);
        } else {
            cache.set_block(pos[0], pos[1], pos[2], source);
            drop(cache);
            self.broadcast_block_layer(pos, source, layer, responses);
        }
        Some((pos, layer))
    }

    /// Son du seau aux pieds du joueur, là où BDS 1.26.66.1 le place (banc de parité, `survie-liquides` et
    /// `survie-blocs/seau-d-eau`) ; PMMP le joue au centre du bloc.
    fn broadcast_bucket_sound(&mut self, sound: &'static str, responses: &mut Vec<Vec<u8>>) {
        let center = self.feet_position();
        let payload = LevelSoundEvent::world_sound(sound, center).encode();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_SOUND_EVENT, &payload));
        self.broadcasts
            .push((packet_id::LEVEL_SOUND_EVENT, payload));
    }

    /// Fiole vide cliquée sur de l'eau (bloc d'eau ou bloc gorgé d'eau) : une fiole du tas devient une fiole
    /// d'eau, sans son pour le joueur (BDS 1.26.70.3, suite `objets`, `sur-bloc-glass_bottle`).
    // shortcut: le créatif garde la fiole vide comme le seau, et la visée d'une eau derrière un bloc n'est pas
    // tracée ; à relever sur BDS en créatif et en visant l'eau à travers des herbes.
    pub(super) fn try_fill_bottle(&mut self, interaction: &ItemInteractionData) -> bool {
        let held = &self.inventory.slots[self.inventory.held_slot as usize].item;
        if crate::item_registry::item_name_by_id(held.id) != Some("minecraft:glass_bottle") {
            return false;
        }
        let pos = interaction.block_position;
        let water = self.chunk_cache.lock().is_ok_and(|mut cache| {
            let is_water = |id| Liquid::from_id(id).is_some_and(|l| l.kind == Kind::Water);
            is_water(cache.get_block(pos[0], pos[1], pos[2]))
                || is_water(cache.get_liquid(pos[0], pos[1], pos[2]))
        });
        if water {
            self.swap_one_held("minecraft:potion");
        }
        water
    }

    /// Survie : un seau du tas tenu devient `content` (PMMP `pop()` + objet rendu) ; en créatif, rien ne change.
    fn swap_held_bucket(&mut self, content: Content) {
        self.swap_one_held(bucket_name(content));
    }

    /// Survie : un exemplaire du tas tenu devient l'objet `name`, rangé dans l'inventaire (ou lâché s'il est plein)
    /// quand il en reste d'autres ; en créatif, rien ne change.
    fn swap_one_held(&mut self, name: &str) {
        if self.gamemode != 0 {
            return;
        }
        let Some(new_id) = crate::item_registry::network_id(name) else {
            return;
        };
        let slot = self.inventory.held_slot as usize;
        let held = self.inventory.slots[slot].item.clone();
        let filled = ItemStack {
            id: new_id,
            count: 1,
            meta: 0,
            ..held.clone()
        };
        if held.count <= 1 {
            self.inventory_manager.set_slot(
                &mut self.inventory,
                crate::inventory_manager::InvKey::Main,
                slot,
                filled,
            );
            return;
        }
        let mut rest = held;
        rest.count -= 1;
        self.inventory_manager.set_slot(
            &mut self.inventory,
            crate::inventory_manager::InvKey::Main,
            slot,
            rest,
        );
        if !self
            .inventory_manager
            .add_item_to_main(&mut self.inventory, filled.clone())
        {
            // Inventaire plein : l'objet tombe aux pieds du joueur (PMMP `dropItem`).
            self.pending_item_spawns.push(
                crate::item_entities::PendingItemEntitySpawn::with_scatter(filled, self.position),
            );
        }
    }
}
