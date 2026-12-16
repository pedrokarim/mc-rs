//! Panneaux : debout, muraux, suspendus au plafond (aux bords ou centrés) et suspendus au mur. Port de PMMP
//! (`BaseSign`, `FloorSign`, `WallSign`, `CeilingEdgesHangingSign`, `CeilingCenterHangingSign`, `WallHangingSign`,
//! `item\HangingSign`, tuile `Sign`), corrigé d'après BDS 1.26.70.3 (suite `panneaux` du banc de parité) :
//!
//! - tuile au format de BDS : `FrontText` et `BackText` (`Text`, `TextOwner`, `FilteredText`, `SignTextColor`,
//!   `IgnoreLighting`, `HideGlowOutline`, `PersistFormatting`), `IsWaxed`, `LockedForEditingBy`,
//!   `BlockEntityVersion` ;
//! - le panneau posé est verrouillé pour le joueur qui le pose, qui reçoit l'éditeur (`OpenSign`) ; le texte renvoyé
//!   par le client n'est accepté que de ce joueur, panneau non ciré, 512 caractères au plus ;
//! - teinture, encres et cire n'agissent que sur une face écrite et si elles changent quelque chose, sinon le clic
//!   ouvre l'éditeur ; un panneau ciré ne fait plus que son son d'échec ;
//! - suspendu au mur : orientation choisie d'après la direction du regard (règle de Java
//!   `WallHangingSignBlock::getStateForPlacement`), qui seule rend les relevés de BDS.

use mc_rs_nbt::{NbtCompound, NbtTag};

use super::behavior::{
    Behavior, InteractContext, ItemChange, PlaceContext, Transaction, UiRequest,
};
use super::facing::{horizontal_facing_from_yaw, Axis, Facing};
use super::world::{center, BlockWorld};
use super::{physics, state};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::dyes::DyeColor;

/// Couleur du texte d'un panneau neuf (noir opaque, `SignTextColor` -16777216 chez BDS).
pub const DEFAULT_TEXT_COLOR: i32 = 0xFF00_0000_u32 as i32;
/// `LockedForEditingBy` d'un panneau que personne n'édite.
pub const NO_EDITOR: i64 = -1;
/// Longueur maximale du texte d'une face : 512 caractères acceptés, 513 ignorés par BDS (`texte-longueurs`).
pub const MAX_TEXT_LEN: usize = 512;

/// LevelEvent de BDS : teinture (`SoundDyeUsed`), sac d'encre ou encre lumineuse (`SoundInkSacUsed`), cire
/// (`WaxOn`), noms de gophertunnel.
const EVENT_DYE_USED: i32 = 1065;
const EVENT_INK_SAC_USED: i32 = 1066;
const EVENT_WAX_ON: i32 = 2030;
const SOUND_WAXED_FAIL: &str = "block.sign.waxed_interact_fail";

/// Forme d'un panneau, d'après son bloc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Debout (`ground_sign_direction`).
    Standing,
    /// Contre un mur (`facing_direction`).
    Wall,
    /// Suspendu : au plafond (`hanging` 1, centré si `attached_bit`) ou au mur (`hanging` 0).
    Hanging,
}

/// Forme du panneau `short` (nom de bloc sans espace de noms), `None` pour un autre bloc.
pub fn kind(short: &str) -> Option<Kind> {
    if short.ends_with("_hanging_sign") {
        Some(Kind::Hanging)
    } else if short == "standing_sign" || short.ends_with("_standing_sign") {
        Some(Kind::Standing)
    } else if short == "wall_sign" || short.ends_with("_wall_sign") {
        Some(Kind::Wall)
    } else {
        None
    }
}

/// Le bloc `id` est un panneau.
pub fn is_sign(id: u32) -> bool {
    kind(state::short_name(id)).is_some()
}

/// Bloc posé par un objet panneau (`oak_sign` → `standing_sign`, `dark_oak_sign` → `darkoak_standing_sign`,
/// `<essence>_sign` → `<essence>_standing_sign` ; le panneau suspendu porte le nom de son bloc). La variante murale
/// est choisie à la pose.
pub fn block_for_item(item_short: &str) -> Option<String> {
    if item_short.ends_with("_hanging_sign") {
        return Some(item_short.to_string());
    }
    Some(match item_short.strip_suffix("_sign")? {
        "oak" => "standing_sign".to_string(),
        "dark_oak" => "darkoak_standing_sign".to_string(),
        wood => format!("{wood}_standing_sign"),
    })
}

/// Panneau mural de la même essence qu'un panneau debout.
fn wall_variant(standing: u32) -> Option<u32> {
    let name = state::short_name(standing).replace("standing_sign", "wall_sign");
    state::default_state(&format!("minecraft:{name}"))
}

// --- Tuile ---

fn face_nbt() -> NbtCompound {
    let mut face = NbtCompound::new();
    face.insert("FilteredText".into(), NbtTag::String(String::new()));
    face.insert("HideGlowOutline".into(), NbtTag::Byte(0));
    face.insert("IgnoreLighting".into(), NbtTag::Byte(0));
    face.insert("PersistFormatting".into(), NbtTag::Byte(1));
    face.insert("SignTextColor".into(), NbtTag::Int(DEFAULT_TEXT_COLOR));
    face.insert("Text".into(), NbtTag::String(String::new()));
    face.insert("TextOwner".into(), NbtTag::String(String::new()));
    face
}

/// Tuile d'un panneau neuf, verrouillée pour `editor` (identifiant unique de l'entité du joueur, ou [`NO_EDITOR`]).
pub fn new_tile(kind: BlockEntityKind, pos: [i32; 3], editor: i64) -> BlockEntity {
    let mut be = BlockEntity::new(kind, pos);
    complete(&mut be);
    be.extra_nbt
        .insert("LockedForEditingBy".into(), NbtTag::Long(editor));
    be
}

/// Ajoute à une tuile chargée les champs que BDS envoie toujours (tuile d'un ancien monde, de PMMP ou de dragonfly).
pub fn complete(be: &mut BlockEntity) {
    for key in ["FrontText", "BackText"] {
        let mut face = face_nbt();
        if let Some(NbtTag::Compound(old)) = be.extra_nbt.get(key) {
            for (k, v) in old {
                face.insert(k.clone(), v.clone());
            }
        }
        be.extra_nbt.insert(key.into(), NbtTag::Compound(face));
    }
    be.extra_nbt
        .entry("BlockEntityVersion".into())
        .or_insert(NbtTag::Int(0));
    be.extra_nbt
        .entry("IsWaxed".into())
        .or_insert(NbtTag::Byte(0));
    // Le verrou ne survit pas à un rechargement : son joueur n'est plus là.
    be.extra_nbt
        .insert("LockedForEditingBy".into(), NbtTag::Long(NO_EDITOR));
}

fn face_key(front: bool) -> &'static str {
    if front {
        "FrontText"
    } else {
        "BackText"
    }
}

fn face(be: &BlockEntity, front: bool) -> Option<&NbtCompound> {
    match be.extra_nbt.get(face_key(front)) {
        Some(NbtTag::Compound(c)) => Some(c),
        _ => None,
    }
}

fn face_mut(be: &mut BlockEntity, front: bool) -> &mut NbtCompound {
    let key = face_key(front);
    if !matches!(be.extra_nbt.get(key), Some(NbtTag::Compound(_))) {
        be.extra_nbt
            .insert(key.into(), NbtTag::Compound(face_nbt()));
    }
    match be.extra_nbt.get_mut(key) {
        Some(NbtTag::Compound(c)) => c,
        _ => unreachable!("face insérée juste avant"),
    }
}

/// Texte d'une face.
pub fn text(be: &BlockEntity, front: bool) -> &str {
    match face(be, front).and_then(|f| f.get("Text")) {
        Some(NbtTag::String(s)) => s,
        _ => "",
    }
}

fn color(be: &BlockEntity, front: bool) -> i32 {
    match face(be, front).and_then(|f| f.get("SignTextColor")) {
        Some(NbtTag::Int(c)) => *c,
        _ => DEFAULT_TEXT_COLOR,
    }
}

fn glowing(be: &BlockEntity, front: bool) -> bool {
    matches!(face(be, front).and_then(|f| f.get("IgnoreLighting")), Some(NbtTag::Byte(b)) if *b != 0)
}

pub fn is_waxed(be: &BlockEntity) -> bool {
    matches!(be.extra_nbt.get("IsWaxed"), Some(NbtTag::Byte(b)) if *b != 0)
}

/// Joueur qui édite le panneau ([`NO_EDITOR`] si personne).
pub fn editor(be: &BlockEntity) -> i64 {
    match be.extra_nbt.get("LockedForEditingBy") {
        Some(NbtTag::Long(id)) => *id,
        _ => NO_EDITOR,
    }
}

pub fn set_editor(be: &mut BlockEntity, editor: i64) {
    be.extra_nbt
        .insert("LockedForEditingBy".into(), NbtTag::Long(editor));
}

/// Tuile du bloc panneau `id` : `HangingSign` pour un panneau suspendu, `Sign` sinon (identifiants de BDS).
pub fn tile_kind(id: u32) -> BlockEntityKind {
    match kind(state::short_name(id)) {
        Some(Kind::Hanging) => BlockEntityKind::HangingSign,
        _ => BlockEntityKind::Sign,
    }
}

/// Tuile du panneau en `pos`, créée si elle manque (bloc posé par commande).
fn tile_mut<'a>(w: &'a mut BlockWorld, pos: [i32; 3]) -> &'a mut BlockEntity {
    if !w.block_entity(pos).is_some_and(|be| be.kind.is_sign()) {
        let kind = tile_kind(w.get(pos));
        w.set_block_entity(new_tile(kind, pos, NO_EDITOR));
    }
    w.block_entity_mut(pos).expect("tuile posée juste avant")
}

/// Une position a changé d'état : un panneau remplacé par un autre bloc (commande, piston) perd sa tuile, qui
/// sinon resterait sauvegardée avec le chunk et serait renvoyée à son prochain chargement (`refresh_tiles`).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    let new = w.get(pos);
    if !is_sign(old) || (is_sign(new) && tile_kind(new) == tile_kind(old)) {
        return;
    }
    if w.block_entity(pos).is_some_and(|be| be.kind.is_sign()) {
        w.remove_block_entity(pos);
    }
}

/// Panneau posé par commande (`/setblock`, `/fill`) : tuile neuve sans éditeur, envoyée deux fois comme BDS
/// 1.26.70.3 (sonde de la suite `panneaux` : panneau debout et suspendu, même tuile que la pose sans texte).
pub fn on_command_set(w: &mut BlockWorld, pos: [i32; 3]) {
    let id = w.get(pos);
    if !is_sign(id) {
        return;
    }
    w.set_block_entity(new_tile(tile_kind(id), pos, NO_EDITOR));
    w.send_block_entity(pos);
    w.resend_with_tile_next_tick(pos);
}

/// Panneau posé par un joueur : tuile verrouillée pour lui et envoyée (PMMP `BaseSign::place`, puis la tuile créée
/// avec le bloc). L'éditeur s'ouvre ensuite (`open_editor`).
pub fn on_placed(w: &mut BlockWorld, pos: [i32; 3], editor: i64) {
    let kind = tile_kind(w.get(pos));
    w.set_block_entity(new_tile(kind, pos, editor));
    w.send_block_entity(pos);
}

/// Verrouille le panneau pour `editor` avant l'ouverture de son éditeur (PMMP `Player::openSignEditor`) ; `resend`
/// renvoie la tuile, comme BDS juste après la pose (second BlockActorData avec `OpenSign`). Rend `false` si un autre
/// joueur l'édite déjà.
pub fn open_editor(w: &mut BlockWorld, pos: [i32; 3], editor: i64, resend: bool) -> bool {
    if !is_sign(w.get(pos)) {
        return false;
    }
    let be = tile_mut(w, pos);
    let current = self::editor(be);
    if current != NO_EDITOR && current != editor {
        return false;
    }
    set_editor(be, editor);
    if resend {
        w.send_block_entity(pos);
    }
    true
}

/// Libère le panneau que `editor` éditait (joueur parti sans fermer l'éditeur).
pub fn release(w: &mut BlockWorld, pos: [i32; 3], editor: i64) {
    if let Some(be) = w.block_entity_mut(pos) {
        if be.kind.is_sign() && self::editor(be) == editor {
            set_editor(be, NO_EDITOR);
        }
    }
}

/// Issue du texte renvoyé par le client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditOutcome {
    /// Texte écrit, tuile envoyée à tous.
    Applied,
    /// Refusé : la tuile est à renvoyer au seul joueur (ciré, ou pas son éditeur), comme BDS.
    Refused,
    /// Ignoré sans réponse (pas de panneau, NBT invalide, texte trop long).
    Ignored,
}

/// Texte d'une face renvoyé par le client à la fermeture de l'éditeur (BlockActorData). PMMP
/// `InGamePacketHandler::handleBlockActorData` puis `BaseSign::updateFaceText` : recto s'il a changé, sinon verso ;
/// règles de BDS (suite `panneaux`) : seul le joueur qui tient le verrou écrit, panneau non ciré, texte gardé tel
/// quel (lignes et codes de format) jusqu'à 512 caractères.
pub fn edit(
    w: &mut BlockWorld,
    pos: [i32; 3],
    nbt: &NbtCompound,
    editor: i64,
    owner: &str,
) -> EditOutcome {
    if !is_sign(w.get(pos)) {
        return EditOutcome::Ignored;
    }
    let side_text = |key: &str| match nbt.get(key) {
        Some(NbtTag::Compound(c)) => match c.get("Text") {
            Some(NbtTag::String(s)) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    };
    let (Some(front), back) = (side_text("FrontText"), side_text("BackText")) else {
        return EditOutcome::Ignored;
    };
    let be = tile_mut(w, pos);
    if is_waxed(be) || self::editor(be) != editor {
        return EditOutcome::Refused;
    }
    let (is_front, new_text) = if front != text(be, true) {
        (true, front)
    } else if let Some(back) = back.filter(|b| b != text(be, false)) {
        (false, back)
    } else {
        set_editor(be, NO_EDITOR);
        return EditOutcome::Ignored;
    };
    if new_text.chars().count() > MAX_TEXT_LEN {
        return EditOutcome::Ignored;
    }
    let face = face_mut(be, is_front);
    face.insert("Text".into(), NbtTag::String(new_text));
    face.insert("TextOwner".into(), NbtTag::String(owner.to_string()));
    set_editor(be, NO_EDITOR);
    w.send_block_entity(pos);
    EditOutcome::Applied
}

// --- Orientation ---

/// PMMP `SignLikeRotationTrait::getRotationFromYaw`.
fn rotation_from_yaw(yaw: f32) -> i32 {
    ((((yaw + 180.0) * 16.0 / 360.0) + 0.5).floor() as i32) & 0xf
}

/// Angle de la face avant d'un panneau orienté par `facing_direction` (PMMP `WallSign::getFacingDegrees`).
fn facing_degrees(facing: Facing) -> f32 {
    match facing {
        Facing::South => 0.0,
        Facing::West => 90.0,
        Facing::North => 180.0,
        Facing::East => 270.0,
        _ => 0.0,
    }
}

fn facing_of(id: u32) -> Option<Facing> {
    Facing::from_index(state::get_int(id, "facing_direction")?)
}

fn hanging(id: u32) -> bool {
    state::get_bool(id, "hanging").unwrap_or(false)
}

fn attached(id: u32) -> bool {
    state::get_bool(id, "attached_bit").unwrap_or(false)
}

/// Angle de la face avant et centre de la boîte de sélection (PMMP `getFacingDegrees`, `getHitboxCenter`).
fn front_geometry(id: u32, pos: [i32; 3]) -> (f32, [f32; 3]) {
    let base = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    let rotation = || state::get_int(id, "ground_sign_direction").unwrap_or(0) as f32 * 22.5;
    match kind(state::short_name(id)) {
        Some(Kind::Standing) => (rotation(), center(pos)),
        Some(Kind::Wall) => {
            let facing = facing_of(id).unwrap_or(Facing::South);
            let (dx, dz) = match facing {
                Facing::North => (0.0, 15.0 / 16.0),
                Facing::South => (0.0, 1.0 / 16.0),
                Facing::West => (15.0 / 16.0, 0.0),
                _ => (1.0 / 16.0, 0.0),
            };
            (
                facing_degrees(facing),
                [base[0] + dx, base[1] + 0.5, base[2] + dz],
            )
        }
        Some(Kind::Hanging) if hanging(id) && attached(id) => (rotation(), center(pos)),
        _ => (
            facing_degrees(facing_of(id).unwrap_or(Facing::South)),
            center(pos),
        ),
    }
}

/// Le joueur (pieds en `player`) est devant la face avant (PMMP `BaseSign::interactsFront`, angle ramené dans
/// [-180, 180[ quel que soit son signe).
fn interacts_front(id: u32, pos: [i32; 3], player: [f32; 3]) -> bool {
    let (degrees, hitbox) = front_geometry(id, pos);
    let dx = player[0] - hitbox[0];
    let dz = player[2] - hitbox[2];
    let toward = dz.atan2(dx).to_degrees() - 90.0;
    let diff = (degrees - toward + 180.0).rem_euclid(360.0) - 180.0;
    diff.abs() <= 90.0
}

/// Directions horizontales de la plus proche à la plus éloignée du regard (Java `Direction::orderedByNearest`,
/// composantes horizontales), en flottants 32 bits comme le lacet reçu du client.
fn nearest_horizontal(yaw: f32) -> [Facing; 4] {
    let angle = (-yaw).to_radians();
    let (sin, cos) = (angle.sin(), angle.cos());
    let x = if sin > 0.0 {
        Facing::East
    } else {
        Facing::West
    };
    let z = if cos > 0.0 {
        Facing::South
    } else {
        Facing::North
    };
    let (first, second) = if sin.abs() > cos.abs() {
        (x, z)
    } else {
        (z, x)
    };
    [first, second, second.opposite(), first.opposite()]
}

/// Le bloc `id` peut porter, par sa face `face`, un panneau suspendu au mur orienté selon l'axe `axis` : face pleine,
/// ou autre panneau suspendu au mur de même axe (PMMP `WallHangingSign::canBeSupportedAt`, Java `canAttachTo`).
fn wall_hanging_support(id: u32, face: Facing, axis: Axis) -> bool {
    if kind(state::short_name(id)) == Some(Kind::Hanging) && !hanging(id) {
        return facing_of(id).is_some_and(|f| f.axis() == axis);
    }
    physics::support(id, face).is_full()
}

/// Le panneau suspendu au mur orienté `facing` tient en `pos` : appui d'un côté ou de l'autre, le long de son axe
/// (Java `WallHangingSignBlock::canSurvive`).
fn wall_hanging_survives(w: &BlockWorld, pos: [i32; 3], facing: Facing) -> bool {
    [facing.rotate_y(true), facing.rotate_y(false)]
        .into_iter()
        .any(|side| wall_hanging_support(w.get(side.side(pos)), side.opposite(), facing.axis()))
}

/// Le panneau suspendu aux bords tient sous `above` : face inférieure pleine, ou panneau suspendu (au mur ou aux
/// bords) de même axe (PMMP `CeilingEdgesHangingSign::canBeSupportedAt`).
fn edges_supported(above: u32, facing: Facing) -> bool {
    if kind(state::short_name(above)) == Some(Kind::Hanging) && !attached(above) {
        return facing_of(above).is_some_and(|f| f.axis() == facing.axis());
    }
    physics::support(above, Facing::Down).is_full()
}

/// Le panneau suspendu centré tient sous `above` : appui central, ou tout panneau suspendu (PMMP
/// `CeilingCenterHangingSign::canBeSupportedAt`).
fn center_supported(above: u32) -> bool {
    kind(state::short_name(above)) == Some(Kind::Hanging)
        || physics::support(above, Facing::Down).has_center_support()
}

fn with_hanging_state(
    id: u32,
    hanging: bool,
    attached: bool,
    facing: i32,
    rotation: i32,
) -> Option<u32> {
    let id = state::with_bool(id, "hanging", hanging)?;
    let id = state::with_bool(id, "attached_bit", attached)?;
    let id = state::with_int(id, "facing_direction", facing)?;
    state::with_int(id, "ground_sign_direction", rotation)
}

/// Pose d'un panneau suspendu (PMMP `item\HangingSign::getPlacementTransaction`) : sous un bloc, aux bords sauf en
/// se baissant ou sans appui plein, sinon centré ; contre un côté ou sur le dessus, au mur.
fn place_hanging(w: &BlockWorld, ctx: &PlaceContext) -> Option<u32> {
    let player = ctx.player?;
    let pos = ctx.replace_pos;
    if ctx.face == Facing::Down {
        let above = w.get(Facing::Up.side(pos));
        let facing = horizontal_facing_from_yaw(player.yaw).opposite();
        if !player.sneaking && edges_supported(above, facing) {
            return with_hanging_state(ctx.block, true, false, facing.index() as i32, 0);
        }
        if center_supported(above) {
            // `facing_direction` 0 chez BDS (`suspendu-centre`), 2 chez PMMP.
            return with_hanging_state(ctx.block, true, true, 0, rotation_from_yaw(player.yaw));
        }
        return None;
    }
    // Java `WallHangingSignBlock::getStateForPlacement` : première direction du regard, hors de l'axe de la face
    // cliquée, dont l'opposée donne un panneau qui tient.
    nearest_horizontal(player.yaw)
        .into_iter()
        .filter(|dir| ctx.face.axis() == Axis::Y || dir.axis() != ctx.face.axis())
        .map(Facing::opposite)
        .find(|&facing| wall_hanging_survives(w, pos, facing))
        .and_then(|facing| with_hanging_state(ctx.block, false, false, facing.index() as i32, 0))
}

/// Face qui porte le panneau (PMMP `getSupportingFace`).
fn supporting_face(id: u32) -> Option<Facing> {
    match kind(state::short_name(id))? {
        Kind::Standing => Some(Facing::Down),
        Kind::Wall => Some(facing_of(id)?.opposite()),
        Kind::Hanging => hanging(id).then_some(Facing::Up),
    }
}

// --- Interaction ---

/// Couleur d'une teinture sur un panneau : celle de PMMP (`BaseSign::onInteract`), le noir étant le noir par défaut
/// du texte (teinture noire sans effet sur un texte neuf chez BDS, `teinture-black-dye`). La poudre d'os, le
/// lapis-lazuli et les fèves de cacao ne teignent pas un panneau chez BDS.
fn dye_color(item_name: &str) -> Option<i32> {
    let dye = DyeColor::from_dye_item(item_name)?;
    if dye == DyeColor::Black {
        return Some(DEFAULT_TEXT_COLOR);
    }
    let (r, g, b) = dye.rgb();
    Some((0xFF00_0000_u32 | (r as u32) << 16 | (g as u32) << 8 | b as u32) as i32)
}

/// Effet de l'objet tenu sur une face : teinture, encre lumineuse, sac d'encre, cire. `None` si l'objet n'agit pas
/// (teinture ou encre sur une face sans texte, état déjà atteint, autre objet) : le clic ouvre alors l'éditeur. La
/// cire prend aussi sur une face vide (`cire-verso-vide`, Java `HoneycombItem::canApplyToSign`).
fn apply_item(be: &mut BlockEntity, front: bool, item_name: &str) -> Option<(i32, bool)> {
    if item_name == "minecraft:honeycomb" {
        be.extra_nbt.insert("IsWaxed".into(), NbtTag::Byte(1));
        return Some((EVENT_WAX_ON, true));
    }
    if text(be, front).is_empty() {
        return None;
    }
    if let Some(dye) = dye_color(item_name) {
        if dye == color(be, front) {
            return None;
        }
        face_mut(be, front).insert("SignTextColor".into(), NbtTag::Int(dye));
        return Some((EVENT_DYE_USED, false));
    }
    match item_name {
        "minecraft:glow_ink_sac" | "minecraft:ink_sac" => {
            let glow = item_name == "minecraft:glow_ink_sac";
            if glowing(be, front) == glow {
                return None;
            }
            face_mut(be, front).insert("IgnoreLighting".into(), NbtTag::Byte(glow as i8));
            Some((EVENT_INK_SAC_USED, false))
        }
        _ => None,
    }
}

/// PMMP `BaseSign`, `FloorSign`, `WallSign`, panneaux suspendus.
pub struct Sign;

impl Behavior for Sign {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let id = match kind(state::short_name(ctx.block)) {
            Some(Kind::Hanging) => place_hanging(w, ctx),
            Some(Kind::Standing | Kind::Wall) => match ctx.face {
                // PMMP `FloorSign::place`.
                Facing::Up => {
                    let yaw = ctx.player.map_or(0.0, |p| p.yaw);
                    state::with_int(ctx.block, "ground_sign_direction", rotation_from_yaw(yaw))
                }
                Facing::Down => None,
                // PMMP `WallSign::place`.
                face => wall_variant(ctx.block).and_then(|wall| {
                    state::with_int(wall, "facing_direction", face.index() as i32)
                }),
            },
            None => None,
        };
        let Some(id) = id else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    /// PMMP `BaseSign::onNearbyBlockChange` (appui devenu de l'air), `CeilingEdgesHangingSign` et
    /// `CeilingCenterHangingSign` (appui du dessus perdu) ; le panneau suspendu au mur reste (`casse-support`).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let Some(face) = supporting_face(id) else {
            return;
        };
        let support = w.get(face.side(pos));
        let falls = match kind(state::short_name(id)) {
            Some(Kind::Hanging) if attached(id) => !center_supported(support),
            Some(Kind::Hanging) => {
                !edges_supported(support, facing_of(id).unwrap_or(Facing::South))
            }
            _ => support == crate::world::block_registry::BLOCKS.air,
        };
        if falls {
            w.break_naturally(pos);
        }
    }

    /// PMMP `BaseSign::onInteract`, règles de BDS : panneau ciré, son d'échec ; panneau en cours d'édition, rien ;
    /// objet qui agit sur la face vue, événement puis tuile ; sinon éditeur de cette face.
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        let Some(player) = ctx.player else {
            return false;
        };
        let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
        let front = interacts_front(id, pos, player.position);
        let be = tile_mut(w, pos);
        if is_waxed(be) {
            w.world_sound(SOUND_WAXED_FAIL, corner);
            return true;
        }
        // Éditeur encore ouvert (le sien ou celui d'un autre) : BDS ignore le clic, objet compris (`cire-face-vide`,
        // `teinture-face-vide` juste après la pose).
        if editor(be) != NO_EDITOR {
            return true;
        }
        if let Some((event, at_center)) = apply_item(be, front, &ctx.item_name) {
            w.level_event(event, if at_center { center(pos) } else { corner }, 0);
            w.send_block_entity(pos);
            ctx.item_change = ItemChange::Consume(1);
            return true;
        }
        ctx.ui = Some(UiRequest::SignEditor { front });
        true
    }
}

static SIGN: Sign = Sign;

pub fn behavior_for(short: &str) -> Option<&'static dyn Behavior> {
    kind(short).map(|_| &SIGN as &'static dyn Behavior)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_items_map_to_their_blocks() {
        assert_eq!(block_for_item("oak_sign").as_deref(), Some("standing_sign"));
        assert_eq!(
            block_for_item("dark_oak_sign").as_deref(),
            Some("darkoak_standing_sign")
        );
        assert_eq!(
            block_for_item("pale_oak_sign").as_deref(),
            Some("pale_oak_standing_sign")
        );
        assert_eq!(
            block_for_item("cherry_hanging_sign").as_deref(),
            Some("cherry_hanging_sign")
        );
        assert_eq!(block_for_item("oak_planks"), None);
    }

    #[test]
    fn standing_rotation_follows_yaw() {
        // `debout-rotations` : regard au nord (lacet 180) → 0, au sud (lacet 0) → 8, à l'ouest (90) → 12.
        assert_eq!(rotation_from_yaw(180.0), 0);
        assert_eq!(rotation_from_yaw(-180.0), 0);
        assert_eq!(rotation_from_yaw(0.0), 8);
        assert_eq!(rotation_from_yaw(90.0), 12);
        assert_eq!(rotation_from_yaw(-90.0), 4);
    }

    #[test]
    fn nearest_direction_breaks_ties_like_bds() {
        // Relevés de `suspendu-mural` et `essences-suspendu-mural` : regard au nord exact (lacet -180) → ouest
        // d'abord ; à l'ouest exact (lacet 90) → nord d'abord.
        assert_eq!(nearest_horizontal(-180.0)[0], Facing::North);
        assert_eq!(nearest_horizontal(-180.0)[1], Facing::West);
        assert_eq!(nearest_horizontal(90.0)[0], Facing::West);
        assert_eq!(nearest_horizontal(90.0)[1], Facing::North);
    }

    #[test]
    fn dyes_use_bds_colours() {
        assert_eq!(dye_color("minecraft:red_dye"), Some(-5231066));
        assert_eq!(dye_color("minecraft:white_dye"), Some(-986896));
        assert_eq!(dye_color("minecraft:black_dye"), Some(DEFAULT_TEXT_COLOR));
        assert_eq!(dye_color("minecraft:bone_meal"), None);
    }
}
