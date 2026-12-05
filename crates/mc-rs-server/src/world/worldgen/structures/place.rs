//! Pose d'un gabarit dans un chunk (`LegacyStructureTemplate::placeInWorld` de BDS) et remplissage des
//! coffres des structures.

use std::collections::HashMap;

use rand::{RngCore, SeedableRng};

use super::canvas::Canvas;
use super::template::{Rotation, Template, BLOCK_TABLE};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::block_state_lookup;
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Essences de bois de Bedrock, dans l'ordre de leur numéro (`wood_type`).
pub(crate) const WOODS: [&str; 6] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];

/// Réglages de pose d'un gabarit.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Placement {
    pub rotation: Rotation,
    /// Les cases d'air du gabarit ne remplacent pas le terrain.
    pub ignore_air: bool,
    /// Essences qui remplacent le chêne et le chêne noir (numéros de [`WOODS`]) : processeur des épaves
    /// de Bedrock.
    pub wood: Option<(usize, usize)>,
}

/// Destination d'un gabarit posé : la grille d'un chunk de l'overworld ([`Canvas`]) ou d'une autre dimension.
pub(crate) trait TemplateSink {
    /// La colonne touche-t-elle le chunk (chunk ou bande d'un bloc autour) ?
    fn near(&self, x: i32, z: i32) -> bool;
    /// La colonne appartient-elle au chunk ?
    fn contains(&self, x: i32, z: i32) -> bool;
    fn set(&mut self, x: i32, y: i32, z: i32, block: u32);
    fn add_block_entity(&mut self, be: BlockEntity);
    /// Un coffre du gabarit hors du chunk tire-t-il aussi sa graine de butin ? Oui pour les gabarits de
    /// l'overworld (épaves), non pour les pièces des cités de l'End.
    fn seeds_outside_chunk(&self) -> bool {
        true
    }
}

impl TemplateSink for Canvas<'_> {
    fn near(&self, x: i32, z: i32) -> bool {
        Canvas::near(self, x, z)
    }
    fn contains(&self, x: i32, z: i32) -> bool {
        Canvas::contains(self, x, z)
    }
    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        Canvas::set(self, x, y, z, block);
    }
    fn add_block_entity(&mut self, be: BlockEntity) {
        Canvas::add_block_entity(self, be);
    }
}

/// Miroir d'un gabarit, appliqué avant la rotation (`Mirror` de Java) : `LeftRight` inverse z (nord et sud
/// échangés), `FrontBack` inverse x (est et ouest échangés).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Mirror {
    #[default]
    None,
    LeftRight,
    FrontBack,
}

impl Mirror {
    /// Position locale passée au miroir, avant la rotation.
    pub(crate) fn apply(self, x: i32, z: i32) -> (i32, i32) {
        match self {
            Mirror::None => (x, z),
            Mirror::LeftRight => (x, -z),
            Mirror::FrontBack => (-x, z),
        }
    }

    /// État Bedrock de l'état `state` de la table, passé au miroir puis tourné de `rot`. La table donne le
    /// miroir est-ouest ; le miroir nord-sud est ce miroir suivi d'un demi-tour.
    pub(crate) fn block(self, state: usize, rot: Rotation) -> u32 {
        match self {
            Mirror::None => BLOCK_TABLE.block(state, rot, false),
            Mirror::FrontBack => BLOCK_TABLE.block(state, rot, true),
            Mirror::LeftRight => BLOCK_TABLE.block(state, rot.then(Rotation::Clockwise180), true),
        }
    }
}

/// Bloc de données d'un gabarit posé : position dans le monde et texte (`metadata`).
pub(crate) struct Marker {
    pub pos: (i32, i32, i32),
    pub metadata: String,
}

/// Position dans le monde de la case `local` d'un gabarit posé en `origin` avec la rotation `rot`
/// (rotation autour de l'origine, comme BDS).
pub(crate) fn world_pos(
    origin: (i32, i32, i32),
    rot: Rotation,
    local: (i32, i32, i32),
) -> (i32, i32, i32) {
    let (a, b) = rot.apply(local.0, local.2);
    (origin.0 + a, origin.1 + local.1, origin.2 + b)
}

/// Pose `tpl` en `origin` et rend ses blocs de données. Seules les cases du chunk du `canvas` sont
/// écrites ; chaque coffre reçoit une block entity vide (le butin vient des blocs de données ou de la
/// table du gabarit).
///
/// Comme BDS, chaque coffre du gabarit tire sa graine de butin (`LootTableSeed`, `nextInt()`)
/// dans `rng`, le générateur de la structure, même s'il tombe hors du chunk : les tirages qui suivent la pose
/// en dépendent (relevé sur six épaves de BDS 1.26.66).
pub(crate) fn place_template(
    canvas: &mut impl TemplateSink,
    tpl: &Template,
    origin: (i32, i32, i32),
    placement: &Placement,
    rng: &mut BedrockRandom,
) -> Vec<Marker> {
    place_template_mirrored(canvas, tpl, origin, placement, Mirror::None, rng)
}

/// [`place_template`] avec un miroir appliqué avant la rotation.
pub(crate) fn place_template_mirrored(
    canvas: &mut impl TemplateSink,
    tpl: &Template,
    origin: (i32, i32, i32),
    placement: &Placement,
    mirror: Mirror,
    rng: &mut BedrockRandom,
) -> Vec<Marker> {
    let local = |(x, y, z): (i32, i32, i32)| {
        let (mx, mz) = mirror.apply(x, z);
        world_pos(origin, placement.rotation, (mx, y, mz))
    };
    let mut swapped: HashMap<u32, u32> = HashMap::new();
    for b in &tpl.blocks {
        let mut id = mirror.block(b.state, placement.rotation);
        if placement.ignore_air && id == BLOCKS.air {
            continue;
        }
        let kind = container_kind(id);
        let (x, y, z) = local(b.pos);
        // Seuls les coffres (type de block entity `Chest` de BDS, piégés compris) tirent une graine.
        let loot_seed = match kind {
            Some(BlockEntityKind::Chest | BlockEntityKind::TrappedChest)
                if canvas.seeds_outside_chunk() || canvas.contains(x, z) =>
            {
                Some(rng.next_int_unbounded() as u32)
            }
            Some(BlockEntityKind::Chest | BlockEntityKind::TrappedChest) => None,
            Some(_) => Some(0),
            None => None,
        };
        if !canvas.near(x, z) {
            continue;
        }
        if let Some((oak, dark_oak)) = placement.wood {
            id = *swapped
                .entry(id)
                .or_insert_with(|| swap_wood(id, oak, dark_oak));
        }
        canvas.set(x, y, z, id);
        if !canvas.contains(x, z) {
            continue;
        }
        if let (Some(kind), Some(seed)) = (kind, loot_seed) {
            let mut be = BlockEntity::new(kind, [x, y, z]);
            if let Some(table) = &b.loot_table {
                fill_loot(&mut be, table, seed);
            }
            canvas.add_block_entity(be);
        }
    }
    tpl.markers
        .iter()
        .map(|m| Marker {
            pos: local(m.pos),
            metadata: m.metadata.clone(),
        })
        .collect()
}

/// Conteneur à block entity posé par un gabarit.
fn container_kind(id: u32) -> Option<BlockEntityKind> {
    match BLOCKS.name_for(id)? {
        "minecraft:chest" => Some(BlockEntityKind::Chest),
        "minecraft:trapped_chest" => Some(BlockEntityKind::TrappedChest),
        "minecraft:barrel" => Some(BlockEntityKind::Barrel),
        _ => None,
    }
}

/// Blocs de chêne dont le nom Bedrock ne porte pas l'essence, avec le nom qu'ils auraient sinon.
const OAK_LEGACY: [(&str, &str); 5] = [
    ("trapdoor", "oak_trapdoor"),
    ("wooden_door", "oak_door"),
    ("fence_gate", "oak_fence_gate"),
    ("wooden_button", "oak_button"),
    ("wooden_pressure_plate", "oak_pressure_plate"),
];

/// Bloc en bois de chêne ou de chêne noir passé dans une autre essence, mêmes états.
fn swap_wood(id: u32, oak: usize, dark_oak: usize) -> u32 {
    let Some(name) = BLOCKS.name_for(id) else {
        return id;
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    // Le chêne garde des noms sans essence pour quelques blocs (`trapdoor`, `wooden_door`…).
    let short = OAK_LEGACY
        .iter()
        .find(|(legacy, _)| *legacy == short)
        .map_or(short, |(_, modern)| modern);
    let (rest, target) = if let Some(r) = short.strip_prefix("dark_oak_") {
        (format!("{{}}_{r}"), dark_oak)
    } else if let Some(r) = short.strip_prefix("stripped_dark_oak_") {
        (format!("stripped_{{}}_{r}"), dark_oak)
    } else if let Some(r) = short.strip_prefix("oak_") {
        (format!("{{}}_{r}"), oak)
    } else if let Some(r) = short.strip_prefix("stripped_oak_") {
        (format!("stripped_{{}}_{r}"), oak)
    } else {
        return id;
    };
    let modern = rest.replace("{}", WOODS[target]);
    let new = OAK_LEGACY
        .iter()
        .find(|(_, m)| *m == modern)
        .map_or(modern.as_str(), |(legacy, _)| legacy);
    block_state_lookup::with_name(id, &format!("minecraft:{new}")).unwrap_or(id)
}

/// Remplit un conteneur avec la table de butin `table` (`minecraft:shipwreck` ou chemin de Bedrock
/// `loot_tables/chests/shipwreck.json`), tirée avec la graine `seed`.
///
/// shortcut: BDS ne tire le butin qu'à l'ouverture du coffre (graine de butin enregistrée dans la block
/// entity) ; mc-rs le tire à la génération, à reprendre quand les block entities garderont une table de butin.
pub(crate) fn fill_loot(be: &mut BlockEntity, table: &str, seed: u32) {
    let name = table
        .trim_start_matches("loot_tables/chests/")
        .trim_start_matches("minecraft:chests/")
        .trim_end_matches(".json");
    let name = if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    };
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed as u64);
    // Objets complets : enchant_with_levels et enchant_randomly de la table appliqués (livres, armes, armures).
    let drops = crate::loot_table::roll_chest_items_with(&name, &mut rng);
    let slots = be.items.len();
    if slots == 0 {
        return;
    }
    for item in drops {
        for _ in 0..8 {
            let s = (rng.next_u32() as usize) % slots;
            if be.items[s].is_air() {
                be.items[s] = item;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les fonctions d'objet de la table passent dans le coffre : le livre d'une mine abandonnée sort enchanté.
    #[test]
    fn chest_loot_keeps_enchantments() {
        use crate::block_entities::BlockEntityKind;
        let mut books = 0;
        for seed in 0..300 {
            let mut be = BlockEntity::new(BlockEntityKind::Chest, [0, 64, 0]);
            fill_loot(&mut be, "loot_tables/chests/abandoned_mineshaft.json", seed);
            for item in be.items.iter().filter(|i| !i.is_air()) {
                if crate::item_registry::item_name_by_id(item.id)
                    == Some("minecraft:enchanted_book")
                {
                    assert!(crate::enchantments::has_enchantments(item));
                    books += 1;
                }
            }
        }
        assert!(books > 0);
    }

    #[test]
    fn wood_swap_keeps_states() {
        let stairs = block_state_lookup::resolve(
            "minecraft:oak_stairs[weirdo_direction=2,upside_down_bit=true]",
        )
        .unwrap();
        let spruce = swap_wood(stairs, 1, 5);
        assert_eq!(BLOCKS.name_for(spruce), Some("minecraft:spruce_stairs"));
        assert_eq!(
            block_state_lookup::state_int(spruce, "weirdo_direction"),
            Some(2)
        );
        let trapdoor = BLOCKS.get("minecraft:trapdoor");
        assert_eq!(
            BLOCKS.name_for(swap_wood(trapdoor, 3, 5)),
            Some("minecraft:jungle_trapdoor")
        );
        let door = BLOCKS.get("minecraft:wooden_door");
        assert_eq!(
            BLOCKS.name_for(swap_wood(door, 1, 5)),
            Some("minecraft:spruce_door")
        );
        let dark_door = BLOCKS.get("minecraft:dark_oak_door");
        assert_eq!(
            BLOCKS.name_for(swap_wood(dark_door, 1, 0)),
            Some("minecraft:wooden_door")
        );
        let dark = BLOCKS.get("minecraft:dark_oak_planks");
        assert_eq!(
            BLOCKS.name_for(swap_wood(dark, 3, 0)),
            Some("minecraft:oak_planks")
        );
    }
}
