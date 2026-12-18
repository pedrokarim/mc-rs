//! Blocs dont l'objet et la tuile portent des données : lit (couleur), bannière (couleur, motifs), pot de fleurs
//! (plante), cadre (objet), pot décoré (tessons, objet), bibliothèque sculptée (livres). La pose copie les données
//! de l'objet dans la tuile ; la casse les remet dans l'objet lâché (PMMP `getDropsForCompatibleTool` de chaque
//! bloc, puis `Tile::onBlockDestroyed` pour le contenu). Formats relevés sur BDS 1.26.70.3 par les harnais
//! `casse-tuiles` du banc de parité.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::LevelEvent;
use rand::Rng;

use super::behavior::{Behavior, InteractContext, ItemChange, PlaceContext, Transaction};
use super::facing::{Axis, Facing};
use super::families::oriented;
use super::world::{center, BlockWorld};
use super::{bed, physics, state};
use crate::block_break::HeldTool;
use crate::block_entities::{item_compound, BlockEntity, BlockEntityKind};
use crate::item_extra_data::{edit_nbt, nbt_of};

/// Pile d'un objet, avec l'état de bloc des seuls objets blocs, comme `/give` (le pot de fleurs et le cadre n'en
/// ont pas, chez BDS comme ici).
fn stack(name: &str) -> Option<ItemStack> {
    let id = crate::item_registry::network_id(name)?;
    let block = crate::inventory::item_to_block(id).map_or(0, |b| b as i32);
    Some(ItemStack::new(id, 1, block))
}

/// Block entity de `pos` s'il est du type attendu.
fn tile(be: Option<&BlockEntity>, kind: BlockEntityKind) -> Option<&BlockEntity> {
    be.filter(|be| be.kind == kind)
}

/// Drops d'un bloc cassé avec `tool`, tuile comprise : `block_break::drop_stacks`, sauf pour les blocs dont l'objet
/// lâché se lit dans la tuile. `be` est la block entity de la position cassée, lue avant la casse.
pub fn drop_stacks(
    be: Option<&BlockEntity>,
    id: u32,
    tool: &HeldTool,
    rng: &mut impl Rng,
) -> Vec<ItemStack> {
    let mut drops = match state::short_name(id) {
        // Un lit cassé par l'une ou l'autre moitié rend un lit de la couleur de sa tuile (harnais `lit-bleu` : pied
        // cassé, méta 11 ; PMMP ne le rend que par la tête).
        "bed" => stack("minecraft:bed")
            .map(|mut s| {
                s.meta = bed::color(be) as u8 as u32;
                s
            })
            .into_iter()
            .collect(),
        // Le pied du lit de paille n'a pas de relevé (`setblock` pose toujours la tête au bloc visé, comme pour le
        // lit) : BDS rend le lit de la tête.
        "straw_bed" => {
            let head = state::with_bool(id, "head_piece_bit", true).unwrap_or(id);
            crate::block_break::drop_stacks(head, tool, rng)
        }
        "standing_banner" | "wall_banner" => banner_drop(tile(be, BlockEntityKind::Banner))
            .into_iter()
            .collect(),
        "flower_pot" => {
            let mut drops: Vec<ItemStack> = stack("minecraft:flower_pot").into_iter().collect();
            drops.extend(plant(tile(be, BlockEntityKind::FlowerPot)).and_then(plant_item));
            drops
        }
        // PMMP `ItemFrame::getDropsForCompatibleTool` : le cadre et son objet (chance de 1, celle de BDS).
        name @ ("frame" | "glow_frame") => {
            let mut drops: Vec<ItemStack> =
                stack(&format!("minecraft:{name}")).into_iter().collect();
            if let Some(be) = tile(be, BlockEntityKind::ItemFrame) {
                drops.extend(be.items.first().filter(|it| !it.is_air()).cloned());
            }
            drops
        }
        "decorated_pot" => {
            let mut drops = crate::block_break::drop_stacks(id, tool, rng);
            let sherds =
                tile(be, BlockEntityKind::DecoratedPot).and_then(|be| be.extra_nbt.get("sherds"));
            for drop in &mut drops {
                // BDS : `BlockEntityVersion` (0), puis les tessons de la tuile.
                edit_nbt(drop, |nbt| {
                    nbt.insert("BlockEntityVersion".into(), NbtTag::Int(0));
                    if let Some(sherds) = sherds {
                        nbt.insert("sherds".into(), sherds.clone());
                    }
                });
            }
            drops
        }
        // Statue de golem de cuivre : l'objet porte la tuile, golem (`minecraft:copper_golem<>`, sans données) et
        // pose (BDS 1.26.70.3, `blocs-masse/cuivre-*`).
        // shortcut: pose toujours 0, la statue posée ne garde pas sa pose (pas de tuile chez mc-rs), à reprendre
        // quand la statue aura sa tuile et ses poses
        name if name.ends_with("copper_golem_statue") => {
            let mut drops = crate::block_break::drop_stacks(id, tool, rng);
            for drop in &mut drops {
                edit_nbt(drop, |nbt| {
                    let mut actor = NbtCompound::new();
                    actor.insert(
                        "ActorIdentifier".into(),
                        NbtTag::String("minecraft:copper_golem<>".into()),
                    );
                    actor.insert("SaveData".into(), NbtTag::Compound(NbtCompound::new()));
                    nbt.insert("Actor".into(), NbtTag::Compound(actor));
                    nbt.insert("Pose".into(), NbtTag::Int(0));
                });
            }
            drops
        }
        _ => crate::block_break::drop_stacks(id, tool, rng),
    };
    crate::station::shulker::fill_drops(be, id, &mut drops);
    drops
}

/// Contenu rendu à la casse, quel que soit l'outil (PMMP `Tile::onBlockDestroyed`) : objet du pot décoré, livres de
/// la bibliothèque sculptée. Vide la tuile.
pub fn take_contents(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> Vec<ItemStack> {
    if !matches!(
        state::short_name(id),
        "decorated_pot" | "chiseled_bookshelf"
    ) && !crate::block::shelf::is_shelf(id)
    {
        return Vec::new();
    }
    let Some(be) = w.block_entity_mut(pos) else {
        return Vec::new();
    };
    std::mem::take(&mut be.items)
        .into_iter()
        .filter(|item| !item.is_air() && item.count > 0)
        .collect()
}

/// Données de l'objet posé copiées dans la tuile (PMMP `place` puis `writeStateToWorld` de chaque bloc) ; `pos` est
/// le premier bloc posé.
pub fn on_placed(w: &mut BlockWorld, pos: [i32; 3], item: &ItemStack) {
    let id = w.get(pos);
    let be = match state::short_name(id) {
        // Les deux moitiés portent la couleur, comme chez BDS (deux `BlockActorData` à `color` 11).
        "bed" => {
            let color = item.meta as i8;
            if let Some(other) = bed::other_half_pos(pos, id).filter(|&o| bed::pairs(id, w.get(o)))
            {
                w.set_block_entity(bed::block_entity(other, color));
                w.send_block_entity(other);
            }
            bed::block_entity(pos, color)
        }
        "standing_banner" | "wall_banner" => {
            let mut be = BlockEntity::new(BlockEntityKind::Banner, pos);
            let nbt = nbt_of(item).unwrap_or_default();
            be.extra_nbt
                .insert("Base".into(), NbtTag::Int(item.meta as i32));
            let banner_type = match nbt.get("Type") {
                Some(NbtTag::Int(t)) => *t,
                _ => 0,
            };
            be.extra_nbt.insert("Type".into(), NbtTag::Int(banner_type));
            if let Some(patterns @ NbtTag::List(list)) = nbt.get("Patterns") {
                if !list.is_empty() {
                    be.extra_nbt.insert("Patterns".into(), patterns.clone());
                }
            }
            be
        }
        "decorated_pot" => {
            let mut be = BlockEntity::new(BlockEntityKind::DecoratedPot, pos);
            be.items = vec![ItemStack::AIR];
            be.extra_nbt.insert("animation".into(), NbtTag::Byte(0));
            if let Some(sherds @ NbtTag::List(_)) =
                nbt_of(item).as_ref().and_then(|n| n.get("sherds"))
            {
                be.extra_nbt.insert("sherds".into(), sherds.clone());
            }
            be
        }
        "flower_pot" => BlockEntity::new(BlockEntityKind::FlowerPot, pos),
        "frame" | "glow_frame" => BlockEntity::new(BlockEntityKind::ItemFrame, pos),
        "chiseled_bookshelf" => BlockEntity::new(BlockEntityKind::ChiseledBookshelf, pos),
        // Tuile envoyée deux fois, comme BDS (pose puis `UpdateBlock` 19, suite `etageres`).
        short if super::shelf::is_shelf_name(short) => {
            w.set_block_entity(BlockEntity::new(BlockEntityKind::Shelf, pos));
            w.send_block_entity(pos);
            BlockEntity::new(BlockEntityKind::Shelf, pos)
        }
        _ => return,
    };
    w.set_block_entity(be);
    w.send_block_entity(pos);
}

/// Bannière lâchée : la couleur de fond en méta, et la NBT de la tuile sans elle (relevé BDS : `BlockEntityVersion`
/// et `Type`, puis les motifs s'il y en a ; PMMP `BaseBanner::getDropsForCompatibleTool`).
fn banner_drop(be: Option<&BlockEntity>) -> Option<ItemStack> {
    let mut banner = stack("minecraft:banner")?;
    let nbt = be.map(|be| &be.extra_nbt);
    let int = |key: &str| match nbt.and_then(|n| n.get(key)) {
        Some(NbtTag::Int(v)) => *v,
        _ => 0,
    };
    banner.meta = int("Base") as u32;
    let banner_type = int("Type");
    let patterns = nbt
        .and_then(|n| n.get("Patterns"))
        .filter(|p| matches!(p, NbtTag::List(list) if !list.is_empty()))
        .cloned();
    edit_nbt(&mut banner, |n| {
        n.insert("BlockEntityVersion".into(), NbtTag::Int(0));
        n.insert("Type".into(), NbtTag::Int(banner_type));
        if let Some(patterns) = patterns {
            n.insert("Patterns".into(), patterns);
        }
    });
    Some(banner)
}

/// Face qui porte la bannière : le bloc du dessous pour une bannière debout, celui de derrière pour une bannière
/// murale (PMMP `getSupportingFace`).
fn banner_support(id: u32) -> Option<Facing> {
    match state::short_name(id) {
        "standing_banner" => Some(Facing::Down),
        "wall_banner" => {
            Some(Facing::from_index(state::get_int(id, "facing_direction")?)?.opposite())
        }
        _ => None,
    }
}

/// PMMP `BaseBanner`, `FloorBanner`, `WallBanner` : l'objet `banner` donne une bannière debout sur le dessus d'un
/// bloc, murale sur un côté, rien dessous ; le bloc d'appui doit être solide.
pub struct Banner;

impl Behavior for Banner {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let id = match ctx.face {
            // PMMP `SignLikeRotationTrait::getRotationFromYaw`.
            Facing::Up => {
                let yaw = ctx.player.map_or(0.0, |p| p.yaw);
                let rotation = ((((yaw + 180.0) * 16.0 / 360.0) + 0.5).floor() as i32) & 0xf;
                let Some(standing) = state::default_state("minecraft:standing_banner") else {
                    return false;
                };
                state::with_int(standing, "ground_sign_direction", rotation)
            }
            Facing::Down => None,
            face => state::default_state("minecraft:wall_banner")
                .and_then(|wall| state::with_int(wall, "facing_direction", face.index() as i32)),
        };
        let Some(id) = id else {
            return false;
        };
        let support = banner_support(id).map(|f| w.get(f.side(ctx.replace_pos)));
        if !support.is_some_and(physics::is_solid) {
            return false;
        }
        tx.add(ctx.replace_pos, id);
        true
    }

    /// PMMP `BaseBanner::onNearbyBlockChange` : sans appui solide, la bannière se casse.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(face) = banner_support(id) {
            if !physics::is_solid(w.get(face.side(pos))) {
                w.break_naturally(pos);
            }
        }
    }
}

// --- Pot de fleurs ---

/// Plante du pot (`PlantBlock` de la tuile).
fn plant(be: Option<&BlockEntity>) -> Option<u32> {
    match be?.extra_nbt.get("PlantBlock") {
        Some(NbtTag::Compound(c)) => state::from_nbt(c),
        _ => None,
    }
}

/// Objet d'une plante (PMMP `asItem`) : l'objet du même nom, avec son état de bloc.
fn plant_item(plant: u32) -> Option<ItemStack> {
    stack(state::name(plant))
}

/// PMMP `FlowerPot::isValidPlant` (`BlockTypeTags::POTTABLE_PLANTS`).
fn is_pottable(block: u32) -> bool {
    let short = state::short_name(block);
    matches!(
        short,
        "azalea"
            | "flowering_azalea"
            | "bamboo"
            | "brown_mushroom"
            | "red_mushroom"
            | "cactus"
            | "deadbush"
            | "fern"
            | "dandelion"
            | "poppy"
            | "allium"
            | "azure_bluet"
            | "blue_orchid"
            | "cornflower"
            | "lily_of_the_valley"
            | "orange_tulip"
            | "oxeye_daisy"
            | "pink_tulip"
            | "red_tulip"
            | "white_tulip"
            | "torchflower"
            | "wither_rose"
            | "crimson_roots"
            | "warped_roots"
            | "crimson_fungus"
            | "warped_fungus"
            | "oak_sapling"
            | "spruce_sapling"
            | "birch_sapling"
            | "jungle_sapling"
            | "acacia_sapling"
            | "dark_oak_sapling"
    )
    // shortcut: plantes en pot de Java absentes de PMMP (cerisier, chêne pâle, propagule, œillets), à relever sur BDS
    // avec un harnais qui les plante une à une
    || matches!(
        short,
        "cherry_sapling" | "pale_oak_sapling" | "mangrove_propagule" | "open_eyeblossom" | "closed_eyeblossom"
    )
}

/// Change la plante du pot : tuile (`PlantBlock` ou rien), puis `update_bit` à vrai si le pot est garni, comme BDS.
fn set_plant(w: &mut BlockWorld, pos: [i32; 3], id: u32, plant: Option<u32>) {
    let mut be = BlockEntity::new(BlockEntityKind::FlowerPot, pos);
    if let Some(plant) = plant {
        be.extra_nbt
            .insert("PlantBlock".into(), NbtTag::Compound(state::to_nbt(plant)));
    }
    w.set_block_entity(be);
    if let Some(next) = state::with_bool(id, "update_bit", plant.is_some()) {
        if next != id {
            w.set(pos, next);
        }
    }
    w.send_block_entity(pos);
}

/// PMMP `FlowerPot`.
pub struct FlowerPot;

impl Behavior for FlowerPot {
    /// PMMP `FlowerPot::canBeSupportedAt` (`StaticSupportTrait`) : un appui au centre du bloc du dessous, sinon le
    /// pot tombe (BDS 1.26.70.3, harnais `appui/pot-de-fleurs`).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !physics::support(w.side(pos, Facing::Down), Facing::Up).has_center_support() {
            w.break_naturally(pos);
        }
    }

    /// PMMP `FlowerPot::onInteract` : une plante tenue se plante dans un pot vide ; un pot garni rend sa plante au
    /// joueur, sauf si l'objet tenu est lui-même une plante (le clic devient alors une pose).
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let held =
            crate::block::interact::block_for_item(&ctx.item_name).filter(|&b| is_pottable(b));
        if let Some(current) = plant(w.block_entity(pos)) {
            if held.is_some() {
                return false;
            }
            ctx.returned.extend(plant_item(current));
            set_plant(w, pos, id, None);
            return true;
        }
        let Some(new) = held else {
            return false;
        };
        set_plant(w, pos, id, Some(new));
        ctx.item_change = ItemChange::Consume(1);
        true
    }
}

// --- Cadre ---

/// Le bloc du côté `face` porte-t-il le cadre (PMMP `ItemFrame::canBeSupportedAt`) ?
fn frame_supported(w: &BlockWorld, pos: [i32; 3], facing: Facing) -> bool {
    let support = facing.opposite();
    physics::support(w.get(support.side(pos)), facing) != physics::Support::NONE
}

fn frame_facing(id: u32) -> Option<Facing> {
    Facing::from_index(state::get_int(id, "facing_direction")?)
}

/// Écrit l'objet du cadre (tuile) et la renvoie aux joueurs.
fn set_framed(w: &mut BlockWorld, pos: [i32; 3], item: Option<ItemStack>, rotation: f32) {
    let mut be = BlockEntity::new(BlockEntityKind::ItemFrame, pos);
    be.items = item.into_iter().collect();
    be.extra_nbt
        .insert("ItemRotation".into(), NbtTag::Float(rotation));
    w.set_block_entity(be);
    w.send_block_entity(pos);
}

fn framed(w: &BlockWorld, pos: [i32; 3]) -> Option<(ItemStack, f32)> {
    let be = tile(w.block_entity(pos), BlockEntityKind::ItemFrame)?;
    let item = be.items.first().filter(|it| !it.is_air())?.clone();
    let rotation = match be.extra_nbt.get("ItemRotation") {
        Some(NbtTag::Float(r)) => *r,
        _ => 0.0,
    };
    Some((item, rotation))
}

/// Son d'un cadre, à la position entière du bloc comme BDS (`LevelEvent` 1040 et 1043 relevés).
fn frame_sound(w: &mut BlockWorld, pos: [i32; 3], event: i32) {
    w.level_event(event, [pos[0] as f32, pos[1] as f32, pos[2] as f32], 0);
}

/// PMMP `ItemFrame` (cadre et cadre lumineux).
pub struct ItemFrame;

impl Behavior for ItemFrame {
    /// PMMP `ItemFrame::place` : face cliquée, appui du bloc derrière.
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !frame_supported(w, ctx.replace_pos, ctx.face) {
            return false;
        }
        let Some(id) = state::with_int(ctx.block, "facing_direction", ctx.face.index() as i32)
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    /// PMMP `ItemFrame::onNearbyBlockChange` : sans appui, le cadre se casse.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(facing) = frame_facing(id) {
            if !frame_supported(w, pos, facing) {
                w.break_naturally(pos);
            }
        }
    }

    /// PMMP `ItemFrame::onInteract` : un cadre garni tourne son objet d'un huitième ; un cadre vide prend un objet
    /// de la main.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if let Some((item, rotation)) = framed(w, pos) {
            set_framed(w, pos, Some(item), (rotation + 45.0) % 360.0);
            frame_sound(w, pos, LevelEvent::SOUND_ITEMFRAME_ROTATE_ITEM);
        } else if !ctx.item.is_air() {
            let item = ItemStack {
                count: 1,
                ..ctx.item.clone()
            };
            set_framed(w, pos, Some(item), 0.0);
            ctx.item_change = ItemChange::Consume(1);
            frame_sound(w, pos, LevelEvent::SOUND_ITEMFRAME_ADD_ITEM);
        }
        true
    }

    /// PMMP `ItemFrame::onAttack` : le coup fait tomber l'objet. BDS commence quand même le cassage (relevé : début
    /// de cassage puis son 1043 au même tick), d'où `false`.
    fn on_attack(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32, _creative: bool) -> bool {
        if let Some((item, _)) = framed(w, pos) {
            w.drop_item(center(pos), item);
            frame_sound(w, pos, LevelEvent::SOUND_ITEMFRAME_REMOVE_ITEM);
            set_framed(w, pos, None, 0.0);
        }
        false
    }
}

// --- Pot décoré ---

/// Pot décoré : orientation face au joueur, objets glissés dedans (Allay `BlockDecoratedPotBaseComponentImpl`).
pub struct DecoratedPot;

impl Behavior for DecoratedPot {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        oriented::place_facing_opposite(ctx, tx)
    }

    /// Allay `onInteract` : l'objet tenu rejoint celui du pot s'il est du même type et que la pile n'est pas pleine
    /// (un par clic) ; relevé BDS : tuile renvoyée avec `animation` 2, son `block.decorated_pot.insert`.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if ctx.item.is_air() {
            return false;
        }
        let max = crate::block::container::max_stack(&ctx.item);
        let Some(be) = w
            .block_entity_mut(pos)
            .filter(|be| be.kind == BlockEntityKind::DecoratedPot)
        else {
            return false;
        };
        if be.items.is_empty() {
            be.items.push(ItemStack::AIR);
        }
        let content = &mut be.items[0];
        let inserted = if content.is_air() {
            *content = ItemStack {
                count: 1,
                ..ctx.item.clone()
            };
            true
        } else if content.id == ctx.item.id
            && content.meta == ctx.item.meta
            && content.extra_data == ctx.item.extra_data
            && content.count < max
        {
            content.count += 1;
            true
        } else {
            false
        };
        if !inserted {
            // shortcut: son d'insertion refusée non relevé sur BDS, à mesurer avec un pot plein
            return true;
        }
        be.extra_nbt.insert("animation".into(), NbtTag::Byte(2));
        ctx.item_change = ItemChange::Consume(1);
        w.send_block_entity(pos);
        w.world_block_sound("block.decorated_pot.insert", pos, id);
        true
    }
}

/// Recette multiple du pot décoré (UUID envoyé par le client dans `CraftRecipe`, Allay `ComplexRecipeIds`).
pub const DECORATED_POT_RECIPE: &str = "685a742a-c42e-4a4e-88ea-5eb83fc98e5b";

/// Allay `DecoratedPotRecipe` : quatre briques ou tessons en croix dans la grille 3 × 3, coins et centre vides. Les
/// tessons suivent l'ordre de la grille (haut, gauche, droite, bas), relevé sur BDS 1.26.70.3 (harnais
/// `casse-tuiles/pot-a-tessons` : quatre tessons différents rendus dans cet ordre ; Allay met le bas en tête).
// shortcut: une face de brique est écrite `""` comme chez Allay, non relevée sur BDS ; à mesurer avec un pot à
// deux tessons et deux briques
/// The four sides of a decorated pot recipe are pottery sherds: BDS 1.26.70.3 then sends the CarefulRestoration
/// statistic, and nothing for a side made of brick (`succes/pot-quatre-tessons`, `succes/pot-quatre-briques`).
pub fn all_sherds(grid: &[ItemStack]) -> bool {
    grid.len() == 9
        && [1, 3, 5, 7].iter().all(|&i| {
            crate::item_registry::item_name_by_id(grid[i].id)
                .is_some_and(|name| name.ends_with("_pottery_sherd"))
        })
}

pub fn decorated_pot_craft(grid: &[ItemStack]) -> Option<ItemStack> {
    if grid.len() != 9 || [0, 2, 4, 6, 8].iter().any(|&i| !grid[i].is_air()) {
        return None;
    }
    let mut faces = Vec::with_capacity(4);
    for i in [1, 3, 5, 7] {
        let name = crate::item_registry::item_name_by_id(grid[i].id)?;
        let face = match name {
            "minecraft:brick" => "",
            sherd if sherd.ends_with("_pottery_sherd") => sherd,
            _ => return None,
        };
        faces.push(NbtTag::String(face.into()));
    }
    let mut pot = stack("minecraft:decorated_pot")?;
    edit_nbt(&mut pot, |nbt| {
        nbt.insert("sherds".into(), NbtTag::List(faces));
    });
    Some(pot)
}

// --- Bibliothèque sculptée ---

/// Livres acceptés (PMMP `ChiseledBookshelf::onInteract`).
fn is_book(name: &str) -> bool {
    matches!(
        name,
        "minecraft:book"
            | "minecraft:writable_book"
            | "minecraft:written_book"
            | "minecraft:enchanted_book"
    )
}

/// PMMP `ChiseledBookshelfSlot::fromBlockFaceCoordinates` : rangée du haut (0 à 2) ou du bas (3 à 5), colonne
/// alignée sur la grille de 16 pixels.
fn bookshelf_slot(x: f32, y: f32) -> usize {
    let row = if y < 0.5 { 3 } else { 0 };
    let column = if x < 6.0 / 16.0 {
        0
    } else if x < 11.0 / 16.0 {
        1
    } else {
        2
    };
    row + column
}

/// PMMP `ChiseledBookshelf`.
pub struct ChiseledBookshelf;

impl Behavior for ChiseledBookshelf {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        oriented::place_facing_opposite(ctx, tx)
    }

    /// PMMP `ChiseledBookshelf::onInteract` : sur la face avant, la case visée rend son livre au joueur ou prend le
    /// livre tenu ; `books_stored` suit les cases garnies.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if oriented::read_horizontal(id) != Some(ctx.face) {
            return false;
        }
        let face = ctx.face;
        let x = if face.axis() == Axis::X {
            ctx.click[2]
        } else {
            ctx.click[0]
        };
        let x = if face.rotate_y(true).is_positive() {
            1.0 - x
        } else {
            x
        };
        let slot = bookshelf_slot(x.clamp(0.0, 1.0), ctx.click[1].clamp(0.0, 1.0));
        if tile(w.block_entity(pos), BlockEntityKind::ChiseledBookshelf).is_none() {
            w.set_block_entity(BlockEntity::new(BlockEntityKind::ChiseledBookshelf, pos));
        }
        let Some(be) = w.block_entity_mut(pos) else {
            return true;
        };
        let current = be.items.get(slot).filter(|it| !it.is_air()).cloned();
        if let Some(book) = current {
            be.items[slot] = ItemStack::AIR;
            ctx.returned.push(book);
        } else if is_book(&ctx.item_name) {
            be.items[slot] = ItemStack {
                count: 1,
                ..ctx.item.clone()
            };
            ctx.item_change = ItemChange::Consume(1);
        } else {
            return true;
        }
        let stored = be
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.is_air())
            .fold(0, |mask, (i, _)| mask | (1 << i));
        if let Some(next) = state::with_int(id, "books_stored", stored) {
            w.set(pos, next);
        }
        w.send_block_entity(pos);
        true
    }
}

/// Liste `Items` d'une tuile à cases fixes, vides comprises, sans `Slot`, comme BDS : six cases de la bibliothèque
/// sculptée, trois de l'étagère. Un objet-bloc porte son état (`Block` : `name`, `states`, `version`), relevé sur
/// l'étagère (`etageres/bloc-en-main`).
pub fn positional_items_nbt(be: &BlockEntity) -> NbtTag {
    let empty = || {
        let mut tag = NbtCompound::new();
        tag.insert("Count".into(), NbtTag::Byte(0));
        tag.insert("Damage".into(), NbtTag::Short(0));
        tag.insert("Name".into(), NbtTag::String(String::new()));
        tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
        tag
    };
    NbtTag::List(
        (0..be.items.len())
            .map(|slot| {
                let tag = be
                    .items
                    .get(slot)
                    .filter(|it| !it.is_air())
                    .and_then(|it| item_compound(it, 0))
                    .map(|mut tag| {
                        tag.remove("Slot");
                        tag.insert("WasPickedUp".into(), NbtTag::Byte(0));
                        let item = &be.items[slot];
                        let block = u32::try_from(item.block_runtime_id)
                            .ok()
                            .filter(|&id| id != 0)
                            .or_else(|| crate::inventory::item_to_block(item.id));
                        if let Some(block) = block {
                            tag.insert("Block".into(), NbtTag::Compound(state::to_nbt(block)));
                        }
                        tag
                    })
                    .unwrap_or_else(empty);
                NbtTag::Compound(tag)
            })
            .collect(),
    )
}

static BANNER: Banner = Banner;
static FLOWER_POT: FlowerPot = FlowerPot;
static ITEM_FRAME: ItemFrame = ItemFrame;
static DECORATED_POT: DecoratedPot = DecoratedPot;
static CHISELED_BOOKSHELF: ChiseledBookshelf = ChiseledBookshelf;

pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    Some(match short {
        "standing_banner" | "wall_banner" => &BANNER,
        "flower_pot" => &FLOWER_POT,
        "frame" | "glow_frame" => &ITEM_FRAME,
        "decorated_pot" => &DECORATED_POT,
        "chiseled_bookshelf" => &CHISELED_BOOKSHELF,
        short if super::shelf::is_shelf_name(short) => &super::shelf::SHELF,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;
    use rand::SeedableRng;

    fn names(drops: &[ItemStack]) -> Vec<&'static str> {
        drops
            .iter()
            .map(|d| crate::item_registry::item_name_by_id(d.id).unwrap())
            .collect()
    }

    fn drops(be: Option<&BlockEntity>, block: &str) -> Vec<ItemStack> {
        let mut rng = rand::rngs::StdRng::seed_from_u64(3);
        drop_stacks(be, BLOCKS.get(block), &HeldTool::hand(), &mut rng)
    }

    /// Harnais `casse-tuiles/lit-bleu` : le pied cassé rend un lit de la couleur de la tuile, sans état de bloc.
    #[test]
    fn a_bed_drops_one_bed_of_its_colour() {
        let be = bed::block_entity([0, 0, 0], 11);
        let drops = drops(Some(&be), "minecraft:bed");
        assert_eq!(names(&drops), vec!["minecraft:bed"]);
        assert_eq!((drops[0].meta, drops[0].block_runtime_id), (11, 0));
    }

    /// Harnais `casse-tuiles/banniere-unie` : méta 4, NBT `BlockEntityVersion` et `Type`.
    #[test]
    fn a_banner_drops_its_base_colour_and_type() {
        let mut be = BlockEntity::new(BlockEntityKind::Banner, [0, 0, 0]);
        be.extra_nbt.insert("Base".into(), NbtTag::Int(4));
        be.extra_nbt.insert("Type".into(), NbtTag::Int(0));
        let drops = drops(Some(&be), "minecraft:standing_banner");
        assert_eq!(names(&drops), vec!["minecraft:banner"]);
        assert_eq!(drops[0].meta, 4);
        let nbt = nbt_of(&drops[0]).unwrap();
        assert_eq!(nbt.get("Type"), Some(&NbtTag::Int(0)));
        assert_eq!(nbt.get("BlockEntityVersion"), Some(&NbtTag::Int(0)));
        assert!(!nbt.contains_key("Patterns"));
    }

    /// Harnais `casse-tuiles/pot-de-fleurs` : le pot (sans état de bloc) et sa plante.
    #[test]
    fn a_flower_pot_drops_its_plant() {
        let mut be = BlockEntity::new(BlockEntityKind::FlowerPot, [0, 0, 0]);
        be.extra_nbt.insert(
            "PlantBlock".into(),
            NbtTag::Compound(state::to_nbt(BLOCKS.get("minecraft:poppy"))),
        );
        let drops = drops(Some(&be), "minecraft:flower_pot");
        assert_eq!(
            names(&drops),
            vec!["minecraft:flower_pot", "minecraft:poppy"]
        );
        assert_eq!(drops[0].block_runtime_id, 0);
        assert!(is_pottable(BLOCKS.get("minecraft:poppy")));
        assert!(!is_pottable(BLOCKS.get("minecraft:stone")));
    }

    /// Harnais `casse-tuiles/pot-a-tessons` : tessons dans l'ordre de la grille (cases 1, 3, 5, 7).
    #[test]
    fn decorated_pot_craft_keeps_sherds_in_grid_order() {
        let item =
            |name: &str| ItemStack::new(crate::item_registry::network_id(name).unwrap(), 1, 0);
        let mut grid = vec![ItemStack::AIR; 9];
        grid[1] = item("minecraft:angler_pottery_sherd");
        grid[3] = item("minecraft:archer_pottery_sherd");
        grid[5] = item("minecraft:brick");
        grid[7] = item("minecraft:blade_pottery_sherd");
        let pot = decorated_pot_craft(&grid).unwrap();
        let sherds = match nbt_of(&pot).unwrap().get("sherds") {
            Some(NbtTag::List(list)) => list.clone(),
            other => panic!("{other:?}"),
        };
        let names: Vec<String> = sherds
            .into_iter()
            .map(|t| match t {
                NbtTag::String(s) => s,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            names,
            [
                "minecraft:angler_pottery_sherd",
                "minecraft:archer_pottery_sherd",
                "",
                "minecraft:blade_pottery_sherd"
            ]
        );
        grid[4] = item("minecraft:brick");
        assert!(decorated_pot_craft(&grid).is_none(), "centre occupé");
    }

    #[test]
    fn bookshelf_slots_follow_the_pixel_grid() {
        assert_eq!(bookshelf_slot(0.1, 0.9), 0);
        assert_eq!(bookshelf_slot(0.5, 0.9), 1);
        assert_eq!(bookshelf_slot(0.7, 0.9), 2);
        assert_eq!(bookshelf_slot(0.1, 0.2), 3);
        assert_eq!(bookshelf_slot(0.99, 0.0), 5);
    }
}
