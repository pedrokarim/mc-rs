//! Pistons et pistons collants : poussée de 12 blocs au plus, blocs qui cassent, blocs qui ne bougent pas, blocs
//! de slime et de miel qui entraînent leurs voisins, retrait qui tire un bloc (piston collant).
//!
//! Le calcul du mouvement est celui d'Allay (`PistonPushCalculator`, `BlockPistonBaseComponentImpl`,
//! `BlockEntityPistonArmBaseComponentImpl`). Les réactions de chaque bloc (pousser, casser, immobile, tiré ou non)
//! sont relevées sur BDS 1.26.66.1 (`data/piston_reactions.json`, `scripts/dev/build_piston_reactions.py`).
//!
//! Déroulé, relevé sur BDS (un pas = un tick de jeu) :
//! 1. le piston voit le changement de puissance et envoie son block entity `PistonArm` (`State` 1 ou 3,
//!    `AttachedBlocks`, `BreakBlocks`) ;
//! 2. les blocs à casser cassent, les autres quittent leur place et deviennent des `moving_block` à leur arrivée (block entity `MovingBlock`
//!    qui porte l'état d'origine), la tête `piston_arm_collision` se pose (ou se retire) ;
//! 3. le bras a fini : `State` 2 ou 0, son `piston.out` ou `piston.in` ;
//! 4. les `moving_block` redeviennent les blocs d'origine.
//!
//! Le client anime le bras et les blocs lui-même à partir de `State` : rien n'est envoyé entre les pas 1 et 3.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use mc_rs_nbt::{NbtCompound, NbtTag};

use super::power_from;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::{self, Facing};
use crate::block::state;
use crate::block::world::BlockWorld;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;

/// Blocs qu'un piston déplace au plus (Allay `MAX_PUSH_BLOCKS`, vérifié sur BDS : 12 blocs de pierre poussés,
/// 13 refusés).
pub const MAX_PUSH_BLOCKS: usize = 12;

// ------------------------------------------------------------------------------------- Block entities

/// Étape du mouvement d'un piston (non sauvegardée).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// Au repos : le piston suit sa puissance.
    #[default]
    Idle,
    /// Mouvement annoncé (pas 1), les blocs bougent au tick suivant.
    Started,
    /// Blocs en mouvement (pas 2), le bras finit au tick suivant.
    Moving,
    /// Bras arrivé (pas 3), les blocs se posent au tick suivant.
    Settling,
}

/// Block entity `PistonArm` d'un piston.
#[derive(Debug, Clone, Default)]
pub struct Arm {
    pub sticky: bool,
    /// `State` / `NewState` : 0 rentré, 1 sort, 2 sorti, 3 rentre.
    pub state: u8,
    pub step: Step,
    /// Blocs déplacés par le mouvement en cours (positions de départ, du plus proche au plus loin).
    pub attached: Vec<[i32; 3]>,
    /// Blocs cassés par le dernier mouvement (BDS les garde dans `BreakBlocks` jusqu'au suivant).
    pub breaks: Vec<[i32; 3]>,
}

/// Block entity `MovingBlock` d'un bloc en mouvement.
#[derive(Debug, Clone)]
pub struct Moving {
    /// État d'origine du bloc.
    pub block: u32,
    /// Block entity du bloc d'origine (coffre…), reposé avec lui.
    pub entity: Option<Box<BlockEntity>>,
    pub piston: [i32; 3],
    pub expanding: bool,
}

fn int_list(positions: impl Iterator<Item = [i32; 3]>) -> NbtTag {
    NbtTag::List(positions.flatten().map(NbtTag::Int).collect())
}

/// Champs de `PistonArm`, comme BDS les envoie.
pub fn write_arm(arm: Option<&Arm>, c: &mut NbtCompound) {
    let default = Arm::default();
    let arm = arm.unwrap_or(&default);
    let progress = if arm.state == 2 || arm.state == 3 {
        1.0
    } else {
        0.0
    };
    let moving = arm.state == 1 || arm.state == 3;
    let attached = if moving { arm.attached.as_slice() } else { &[] };
    // BDS liste les blocs du plus loin au plus proche.
    c.insert(
        "AttachedBlocks".into(),
        int_list(attached.iter().rev().copied()),
    );
    c.insert("BreakBlocks".into(), int_list(arm.breaks.iter().copied()));
    c.insert("Progress".into(), NbtTag::Float(progress));
    c.insert("LastProgress".into(), NbtTag::Float(progress));
    c.insert("State".into(), NbtTag::Byte(arm.state as i8));
    c.insert("NewState".into(), NbtTag::Byte(arm.state as i8));
    c.insert("Sticky".into(), NbtTag::Byte(arm.sticky as i8));
    c.insert("isMovable".into(), NbtTag::Byte((arm.state == 0) as i8));
}

/// Lit un `PistonArm` sauvegardé. Un mouvement interrompu par la sauvegarde reprend à son état d'arrivée : le
/// piston se recale sur sa tête et sa puissance à sa prochaine mise à jour.
pub fn read_arm(c: &NbtCompound) -> Arm {
    let byte = |key: &str| match c.get(key) {
        Some(NbtTag::Byte(v)) => *v as u8,
        _ => 0,
    };
    let state = match byte("State") {
        1 => 2,
        3 => 0,
        s => s.min(2),
    };
    Arm {
        sticky: byte("Sticky") != 0,
        state,
        ..Arm::default()
    }
}

/// Champs de `MovingBlock`, comme BDS les envoie.
pub fn write_moving(moving: &Moving, c: &mut NbtCompound) {
    c.insert(
        "movingBlock".into(),
        NbtTag::Compound(state::to_nbt(moving.block)),
    );
    c.insert(
        "movingBlockExtra".into(),
        NbtTag::Compound(state::to_nbt(BLOCKS.air)),
    );
    if let Some(entity) = &moving.entity {
        c.insert(
            "movingEntity".into(),
            NbtTag::Compound(entity.to_compound()),
        );
    }
    c.insert("pistonPosX".into(), NbtTag::Int(moving.piston[0]));
    c.insert("pistonPosY".into(), NbtTag::Int(moving.piston[1]));
    c.insert("pistonPosZ".into(), NbtTag::Int(moving.piston[2]));
    c.insert("expanding".into(), NbtTag::Byte(moving.expanding as i8));
}

/// Lit un `MovingBlock` sauvegardé.
pub fn read_moving(c: &NbtCompound) -> Option<Moving> {
    let Some(NbtTag::Compound(block)) = c.get("movingBlock") else {
        return None;
    };
    let int = |key: &str| match c.get(key) {
        Some(NbtTag::Int(v)) => *v,
        _ => 0,
    };
    Some(Moving {
        block: state::from_nbt(block)?,
        entity: match c.get("movingEntity") {
            Some(NbtTag::Compound(e)) => BlockEntity::from_compound(e).map(Box::new),
            _ => None,
        },
        piston: [int("pistonPosX"), int("pistonPosY"), int("pistonPosZ")],
        expanding: matches!(c.get("expanding"), Some(NbtTag::Byte(v)) if *v != 0),
    })
}

// ------------------------------------------------------------------------------------- Réactions des blocs

/// Réaction d'un bloc poussé par un piston.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    /// Air, ou bloc que le bloc poussé remplace : la ligne s'arrête là.
    Empty,
    /// Poussé, et tiré par un piston collant.
    Normal,
    /// Poussé, jamais tiré (terracotta émaillée).
    PushOnly,
    /// Cassé, avec ses drops.
    Break,
    /// Ne bouge pas, et bloque le piston.
    Block,
}

/// Variantes d'état que le relevé n'a pas pu poser seules (`/setblock` les change aussitôt) : elles réagissent
/// comme le bloc relevé dont elles sont un état.
const VARIANTS: &[(&str, &str)] = &[
    ("flowing_water", "water"),
    ("flowing_lava", "lava"),
    ("bubble_column", "water"),
    ("unlit_redstone_torch", "redstone_torch"),
    ("powered_repeater", "unpowered_repeater"),
    ("soul_fire", "fire"),
    ("cave_vines_body_with_berries", "cave_vines"),
    ("underwater_torch", "torch"),
    ("brain_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("bubble_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("fire_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("horn_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("tube_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("dead_bubble_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("dead_fire_coral_wall_fan", "dead_brain_coral_wall_fan"),
    ("dead_brain_coral_fan", "dead_bubble_coral_fan"),
    ("bubble_coral", "brain_coral"),
    ("fire_coral", "brain_coral"),
    ("horn_coral", "brain_coral"),
    ("tube_coral", "brain_coral"),
];

#[derive(serde::Deserialize)]
struct ReactionData {
    #[serde(rename = "break")]
    breaks: Vec<String>,
    immovable: Vec<String>,
    push_only: Vec<String>,
    replaced: Vec<String>,
}

static REACTIONS: LazyLock<Vec<Reaction>> = LazyLock::new(|| {
    let data: ReactionData =
        serde_json::from_str(include_str!("../../../data/piston_reactions.json"))
            .expect("piston_reactions.json valide");
    let mut by_name: HashMap<&str, Reaction> = HashMap::new();
    for (list, reaction) in [
        (&data.breaks, Reaction::Break),
        (&data.immovable, Reaction::Block),
        (&data.push_only, Reaction::PushOnly),
        (&data.replaced, Reaction::Empty),
    ] {
        for name in list {
            by_name.insert(name.as_str(), reaction);
        }
    }
    for (variant, measured) in VARIANTS {
        if let Some(&reaction) = by_name.get(measured) {
            by_name.insert(variant, reaction);
        }
    }
    (0..state::state_count())
        .map(|id| {
            if id == BLOCKS.air {
                return Reaction::Empty;
            }
            let short = state::short_name(id);
            match short {
                "moving_block" | "piston_arm_collision" | "sticky_piston_arm_collision" => {
                    Reaction::Block
                }
                _ => by_name.get(short).copied().unwrap_or(Reaction::Normal),
            }
        })
        .collect()
});

/// Réaction du bloc `id` à un piston.
pub fn reaction(id: u32) -> Reaction {
    REACTIONS
        .get(id as usize)
        .copied()
        .unwrap_or(Reaction::Block)
}

fn is_empty(id: u32) -> bool {
    reaction(id) == Reaction::Empty
}

fn should_break(id: u32) -> bool {
    reaction(id) == Reaction::Break
}

fn is_sticky_block(id: u32) -> bool {
    matches!(state::short_name(id), "slime" | "honey_block")
}

/// Deux blocs restent collés : l'un au moins est collant, et deux blocs collants doivent être du même type (le
/// slime ne colle pas au miel).
fn stick_together(a: u32, b: u32) -> bool {
    match (is_sticky_block(a), is_sticky_block(b)) {
        (false, false) => false,
        (true, true) => state::same_type(a, b),
        _ => true,
    }
}

pub fn is_piston(id: u32) -> bool {
    matches!(state::short_name(id), "piston" | "sticky_piston")
}

pub fn is_arm(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "piston_arm_collision" | "sticky_piston_arm_collision"
    )
}

/// Face vers laquelle sort le bras. `facing_direction` des pistons et de leur tête est inversé à l'horizontale
/// (Allay `getPistonFace`, vérifié sur BDS : `facing_direction` 4, ouest, pousse vers l'est).
pub fn push_face(id: u32) -> Facing {
    let face = state::get_int(id, "facing_direction")
        .and_then(Facing::from_index)
        .unwrap_or(Facing::Up);
    if face.is_horizontal() {
        face.opposite()
    } else {
        face
    }
}

// --------------------------------------------------------------------------------------------- Calcul

/// Plan d'un mouvement (Allay `PistonPushCalculator`) : blocs déplacés dans l'ordre du calcul, blocs cassés.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Plan {
    pub moves: Vec<[i32; 3]>,
    pub breaks: Vec<[i32; 3]>,
}

struct Calculator<'a, 'w> {
    w: &'a BlockWorld<'w>,
    piston: [i32; 3],
    push: Facing,
    movement: Facing,
    extending: bool,
    plan: Plan,
    visited: HashSet<[i32; 3]>,
}

fn offset(pos: [i32; 3], face: Facing, n: i32) -> [i32; 3] {
    let o = face.offset();
    [pos[0] + o[0] * n, pos[1] + o[1] * n, pos[2] + o[2] * n]
}

impl Calculator<'_, '_> {
    /// Le bloc peut bouger dans ce sens (un piston sorti ne bouge pas).
    fn can_move(&self, pos: [i32; 3], id: u32) -> bool {
        match reaction(id) {
            Reaction::Block => false,
            Reaction::PushOnly => self.extending,
            _ => {
                !is_piston(id)
                    || self
                        .w
                        .block_entity(pos)
                        .and_then(|be| be.piston.as_ref())
                        .is_none_or(|arm| arm.state == 0)
            }
        }
    }

    fn add_break(&mut self, pos: [i32; 3]) {
        if !self.plan.breaks.contains(&pos) {
            self.plan.breaks.push(pos);
        }
    }

    fn calculate(mut self) -> Option<Plan> {
        let start = if self.extending {
            self.push.side(self.piston)
        } else {
            offset(self.piston, self.push, 2)
        };
        let id = self.w.get(start);
        if is_empty(id) {
            return Some(self.plan);
        }
        if !self.can_move(start, id) {
            return None;
        }
        if should_break(id) {
            self.plan.breaks.push(start);
            return Some(self.plan);
        }
        if !self.add_line(start, true) {
            return None;
        }
        let mut i = 0;
        while i < self.plan.moves.len() {
            let pos = self.plan.moves[i];
            if is_sticky_block(self.w.get(pos)) && !self.add_branches(pos) {
                return None;
            }
            i += 1;
        }
        Some(self.plan)
    }

    /// Allay `addBlockLine` : le bloc, les blocs collés derrière lui, puis la ligne devant.
    fn add_line(&mut self, origin: [i32; 3], main_line: bool) -> bool {
        let mut id = self.w.get(origin);
        if is_empty(id) || self.visited.contains(&origin) {
            return true;
        }
        if !self.can_move(origin, id) {
            return !main_line;
        }
        if should_break(id) {
            self.add_break(origin);
            return true;
        }
        if origin == self.piston {
            return true;
        }
        if self.plan.moves.len() >= MAX_PUSH_BLOCKS {
            return false;
        }
        self.visited.insert(origin);
        self.plan.moves.push(origin);

        let behind_face = self.movement.opposite();
        let mut behind = Vec::new();
        let mut count = 1;
        while is_sticky_block(id) {
            let pos = offset(origin, behind_face, count);
            let next = self.w.get(pos);
            if is_sticky_block(next) && !stick_together(id, next) {
                break;
            }
            if is_empty(next) || !self.can_move(pos, next) || pos == self.piston {
                break;
            }
            if should_break(next) {
                self.add_break(pos);
                break;
            }
            if self.plan.moves.len() + behind.len() >= MAX_PUSH_BLOCKS {
                return false;
            }
            self.visited.insert(pos);
            behind.push(pos);
            id = next;
            count += 1;
        }
        behind.reverse();
        let behind_count = behind.len();
        self.plan.moves.extend(behind);

        let mut step = 1;
        loop {
            let pos = offset(origin, self.movement, step);
            if let Some(index) = self.plan.moves.iter().position(|p| *p == pos) {
                self.reorder(behind_count, index);
                return true;
            }
            if !self.extending && pos == self.push.side(self.piston) {
                return true;
            }
            let next = self.w.get(pos);
            if is_empty(next) {
                return true;
            }
            if !self.can_move(pos, next) {
                return false;
            }
            if should_break(next) {
                self.add_break(pos);
                return true;
            }
            if self.plan.moves.len() >= MAX_PUSH_BLOCKS {
                return false;
            }
            self.visited.insert(pos);
            self.plan.moves.push(pos);
            step += 1;
        }
    }

    /// Allay `addBranchingBlocks` : les voisins collés d'un bloc collant, hors de l'axe du piston.
    fn add_branches(&mut self, pos: [i32; 3]) -> bool {
        let id = self.w.get(pos);
        for face in Facing::ALL {
            if face.axis() == self.push.axis() {
                continue;
            }
            let side = face.side(pos);
            if self.visited.contains(&side) {
                continue;
            }
            let side_id = self.w.get(side);
            if is_empty(side_id) || !stick_together(id, side_id) {
                continue;
            }
            if !self.add_line(side, false) {
                return false;
            }
        }
        true
    }

    /// Allay `reorderListAtCollision`.
    fn reorder(&mut self, behind_count: usize, collision: usize) {
        let moves = &mut self.plan.moves;
        let len = moves.len();
        let mut reordered = moves[..collision].to_vec();
        reordered.extend_from_slice(&moves[len - behind_count..]);
        reordered.extend_from_slice(&moves[collision..len - behind_count]);
        *moves = reordered;
    }
}

/// Plan du mouvement d'un piston : sortie (`extending`) ou retrait d'un piston collant. `None` si un bloc
/// immobile ou plus de 12 blocs bloquent la sortie.
pub fn plan(
    w: &BlockWorld,
    piston: [i32; 3],
    push: Facing,
    sticky: bool,
    extending: bool,
) -> Option<Plan> {
    if !extending && !sticky {
        return Some(Plan::default());
    }
    Calculator {
        w,
        piston,
        push,
        movement: if extending { push } else { push.opposite() },
        extending,
        plan: Plan::default(),
        visited: HashSet::new(),
    }
    .calculate()
}

// ------------------------------------------------------------------------------------------- Piston

/// Allay `BlockPistonBaseComponentImpl::place` et `BlockDispenserBaseComponentImpl::calculateFacing` : vers le
/// haut quand le joueur, à moins de 2 blocs à l'horizontale, a les yeux plus de 2 blocs au-dessus du bloc, vers le
/// bas quand ils sont sous le bloc, sinon la direction horizontale où il regarde.
pub fn placement_facing(ctx: &PlaceContext) -> Facing {
    let pos = ctx.replace_pos;
    match ctx.player {
        Some(p) => {
            let dx = p.eyes[0] as f64 - (pos[0] as f64 + 0.5);
            let dz = p.eyes[2] as f64 - (pos[2] as f64 + 0.5);
            let dy = p.eyes[1] as f64 - (pos[1] as f64 + 0.5);
            let near = (dx * dx + dz * dz).sqrt() < 2.0;
            if near && dy > 2.0 {
                Facing::Up
            } else if near && dy < 0.0 {
                Facing::Down
            } else {
                facing::horizontal_facing_from_yaw(p.yaw)
            }
        }
        None => Facing::Up,
    }
}

/// `piston` et `sticky_piston`.
pub struct Piston;

fn sticky(id: u32) -> bool {
    state::short_name(id) == "sticky_piston"
}

/// Le piston reçoit de la puissance par l'une de ses faces sauf celle du bras (Bedrock n'a pas la
/// quasi-connectivité de Java).
fn powered(w: &BlockWorld, pos: [i32; 3], push: Facing) -> bool {
    Facing::ALL
        .into_iter()
        .any(|face| face != push && power_from(w, pos, face) > 0)
}

/// Le bras est sorti : sa tête est devant le piston.
fn extended(w: &BlockWorld, pos: [i32; 3], push: Facing) -> bool {
    is_arm(w.get(push.side(pos)))
}

/// Block entity du piston, créé s'il manque (piston posé par commande).
fn arm(w: &mut BlockWorld, pos: [i32; 3], id: u32) -> Arm {
    if let Some(arm) = w.block_entity(pos).and_then(|be| be.piston.as_deref()) {
        return arm.clone();
    }
    let arm = Arm {
        sticky: sticky(id),
        state: if extended(w, pos, push_face(id)) {
            2
        } else {
            0
        },
        ..Arm::default()
    };
    store(w, pos, &arm, false);
    arm
}

fn store(w: &mut BlockWorld, pos: [i32; 3], arm: &Arm, send: bool) {
    let mut be = BlockEntity::new(BlockEntityKind::PistonArm, pos);
    be.piston = Some(Box::new(arm.clone()));
    w.set_block_entity(be);
    if send {
        w.send_block_entity(pos);
    }
}

fn position(pos: [i32; 3]) -> [f32; 3] {
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

impl Piston {
    /// Pas 1 : le piston suit sa puissance.
    fn check(w: &mut BlockWorld, pos: [i32; 3], id: u32, mut arm: Arm) {
        let push = push_face(id);
        let powered = powered(w, pos, push);
        let extended = extended(w, pos, push);
        let extending = if powered && !extended && arm.state != 2 {
            true
        } else if !powered && extended {
            false
        } else {
            return;
        };
        let plan = match plan(w, pos, push, arm.sticky, extending) {
            Some(plan) => plan,
            // Retrait d'un piston collant dont le bloc ne peut pas suivre : le bras rentre seul.
            None if !extending => Plan::default(),
            None => return,
        };
        arm.state = if extending { 1 } else { 3 };
        arm.step = Step::Started;
        arm.attached = plan.moves;
        // BDS 1.26.70.3 envoie la particule d'un bloc fragile devant le piston au tick où celui-ci démarre, et le
        // retire au tick suivant, avec les blocs qui partent (`echafaudage/piston-bloc-accroche`).
        for &broken in &plan.breaks {
            let id = w.get(broken);
            if id != BLOCKS.air {
                let event = mc_rs_proto::packets::world::LevelEvent::PARTICLE_DESTROY;
                w.level_event(event, crate::block::world::center(broken), id as i32);
            }
        }
        arm.breaks = plan.breaks;
        store(w, pos, &arm, true);
        w.schedule(pos, 1);
    }

    /// Pas 2 : les blocs partent, la tête sort ou rentre.
    fn start_moving(w: &mut BlockWorld, pos: [i32; 3], id: u32, mut arm: Arm) {
        let push = push_face(id);
        let extending = arm.state == 1;
        let movement = if extending { push } else { push.opposite() };
        let head = push.side(pos);
        // BDS 1.26.66.1 casse les blocs fragiles au tick où les autres partent (une torche devant le bloc poussé
        // devient directement `moving_block`), pas au tick où le piston reçoit la puissance ; la particule est
        // partie au pas précédent.
        for &broken in &arm.breaks {
            w.destroy_naturally(broken);
        }
        let mut carried = Vec::with_capacity(arm.attached.len());
        for &from in &arm.attached {
            let block = w.get(from);
            let entity = w.block_entity(from).cloned().map(Box::new);
            if entity.is_some() {
                w.remove_block_entity(from);
            }
            carried.push((from, block, entity));
        }
        // Départs vidés du plus loin au plus proche, puis arrivées (Allay `executePush`).
        for &(from, _, _) in carried.iter().rev() {
            w.set(from, BLOCKS.air);
        }
        if !extending {
            w.set(head, BLOCKS.air);
        }
        let moving_id = BLOCKS.get("minecraft:moving_block");
        let mut arrived = Vec::with_capacity(carried.len());
        for (from, block, entity) in carried {
            let to = movement.side(from);
            w.set(to, moving_id);
            let mut be = BlockEntity::new(BlockEntityKind::MovingBlock, to);
            be.moving = Some(Box::new(Moving {
                block,
                entity,
                piston: pos,
                expanding: extending,
            }));
            w.set_block_entity(be);
            w.send_block_entity(to);
            arrived.push(from);
        }
        if extending {
            let head_name = if arm.sticky {
                "minecraft:sticky_piston_arm_collision"
            } else {
                "minecraft:piston_arm_collision"
            };
            let facing = state::get_int(id, "facing_direction").unwrap_or(0);
            let head_id = state::with_int(BLOCKS.get(head_name), "facing_direction", facing)
                .unwrap_or_else(|| BLOCKS.get(head_name));
            w.set(head, head_id);
        }
        arm.attached = arrived;
        arm.step = Step::Moving;
        store(w, pos, &arm, false);
        w.schedule(pos, 1);
    }

    /// Pas 3 : le bras est arrivé.
    fn arrive(w: &mut BlockWorld, pos: [i32; 3], mut arm: Arm) {
        let extending = arm.state == 1;
        arm.state = if extending { 2 } else { 0 };
        arm.step = Step::Settling;
        store(w, pos, &arm, true);
        w.world_sound(
            if extending { "piston.out" } else { "piston.in" },
            position(pos),
        );
        w.schedule(pos, 1);
    }

    /// Pas 4 : les blocs en mouvement se posent ; le piston revoit sa puissance au tick suivant.
    fn settle(w: &mut BlockWorld, pos: [i32; 3], id: u32, mut arm: Arm) {
        let push = push_face(id);
        let movement = if arm.state == 2 {
            push
        } else {
            push.opposite()
        };
        for from in std::mem::take(&mut arm.attached) {
            settle_block(w, movement.side(from));
        }
        arm.step = Step::Idle;
        store(w, pos, &arm, false);
        w.schedule(pos, 1);
    }
}

/// Un `moving_block` redevient le bloc qu'il porte (Allay `finishAnimation`).
fn settle_block(w: &mut BlockWorld, pos: [i32; 3]) {
    if state::short_name(w.get(pos)) != "moving_block" {
        return;
    }
    let moving = w.block_entity(pos).and_then(|be| be.moving.clone());
    w.remove_block_entity(pos);
    let Some(moving) = moving else {
        w.set(pos, BLOCKS.air);
        return;
    };
    w.set(pos, moving.block);
    if let Some(mut entity) = moving.entity {
        entity.position = pos;
        w.set_block_entity(*entity);
        w.send_block_entity(pos);
    }
}

/// Pose les blocs encore en mouvement d'un piston retiré en plein mouvement.
fn settle_all(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let Some(arm) = w.block_entity(pos).and_then(|be| be.piston.clone()) else {
        return;
    };
    if arm.step != Step::Moving && arm.step != Step::Settling {
        return;
    }
    let push = push_face(id);
    let movement = if arm.state == 1 || arm.state == 2 {
        push
    } else {
        push.opposite()
    };
    for &from in &arm.attached {
        settle_block(w, movement.side(from));
    }
}

impl Behavior for Piston {
    /// Allay `getPlacementFacing` : tourné vers le joueur ; vers le haut ou le bas quand il est à moins de deux
    /// blocs à l'horizontale et que ses yeux sont plus de deux blocs au-dessus ou plus bas que le centre du bloc.
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let id = state::with_int(
            ctx.block,
            "facing_direction",
            placement_facing(ctx).index() as i32,
        )
        .unwrap_or(ctx.block);
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let arm = arm(w, pos, id);
        store(w, pos, &arm, true);
        if powered(w, pos, push_face(id)) {
            w.schedule(pos, 1);
        }
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        let idle = w
            .block_entity(pos)
            .and_then(|be| be.piston.as_ref())
            .is_none_or(|arm| arm.step == Step::Idle);
        if idle {
            w.schedule(pos, 1);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let arm = arm(w, pos, id);
        match arm.step {
            Step::Idle => Self::check(w, pos, id, arm),
            Step::Started => Self::start_moving(w, pos, id, arm),
            Step::Moving => Self::arrive(w, pos, arm),
            Step::Settling => Self::settle(w, pos, id, arm),
        }
    }

    /// Allay `onBreak` : la tête sortie part avec le piston, et les blocs en mouvement se posent.
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        settle_all(w, pos, id);
        let head = push_face(id).side(pos);
        let head_id = w.get(head);
        if is_arm(head_id) && push_face(head_id) == push_face(id) {
            w.set(head, BLOCKS.air);
        }
        w.remove_block_entity(pos);
        w.remove(pos);
    }
}

/// Tête du piston (`piston_arm_collision`, `sticky_piston_arm_collision`).
pub struct ArmCollision;

impl Behavior for ArmCollision {
    /// Allay `BlockPistonArmCollisionBaseComponentImpl::onBreak` : casser la tête casse le piston (avec son drop).
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        w.remove(pos);
        let base = push_face(id).opposite().side(pos);
        let base_id = w.get(base);
        if is_piston(base_id) && push_face(base_id) == push_face(id) {
            w.break_naturally_now(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::chunk_cache::ChunkCache;

    /// Piston tourné vers l'est (`facing_direction` 4, inversé).
    fn piston_east(cache: &mut ChunkCache, name: &str, pos: [i32; 3]) {
        let id = state::with_int(BLOCKS.get(name), "facing_direction", 4).unwrap();
        cache.set_block(pos[0], pos[1], pos[2], id);
    }

    fn name_at(cache: &ChunkCache, pos: [i32; 3]) -> &'static str {
        state::short_name(block(cache, pos))
    }

    #[test]
    fn pushes_twelve_blocks_and_refuses_thirteen() {
        let mut cache = flat_cache("piston_push");
        let y = ground(&mut cache);
        let stone = BLOCKS.get("minecraft:stone");
        for (z, count) in [(0, 12), (4, 13)] {
            piston_east(&mut cache, "minecraft:piston", [0, y, z]);
            for x in 1..=count {
                cache.set_block(x, y, z, stone);
            }
            cache.set_block(-1, y, z, BLOCKS.get("minecraft:redstone_block"));
        }
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [1, y, 0]), "piston_arm_collision");
        assert_eq!(name_at(&cache, [13, y, 0]), "stone");
        assert_eq!(name_at(&cache, [1, y, 4]), "stone");
        assert_eq!(name_at(&cache, [14, y, 4]), "air");

        cache.set_block(-1, y, 0, BLOCKS.air);
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [1, y, 0]), "air");
        assert_eq!(name_at(&cache, [2, y, 0]), "stone");
    }

    #[test]
    fn follows_the_bds_timeline() {
        let mut cache = flat_cache("piston_steps");
        let y = ground(&mut cache);
        piston_east(&mut cache, "minecraft:piston", [0, y, 0]);
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:stone"));
        cache.set_block(-1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        // Tick 1 : mise à jour du voisin ; tick 2 : `State` 1 ; tick 3 : blocs en mouvement ; tick 4 : bras
        // sorti ; tick 5 : bloc posé.
        run(&mut cache, 3);
        assert_eq!(name_at(&cache, [2, y, 0]), "moving_block");
        assert_eq!(name_at(&cache, [1, y, 0]), "piston_arm_collision");
        run(&mut cache, 2);
        assert_eq!(name_at(&cache, [2, y, 0]), "stone");
        let arm = cache
            .block_entity([0, y, 0])
            .unwrap()
            .piston
            .clone()
            .unwrap();
        assert_eq!(arm.state, 2);
    }

    #[test]
    fn sticky_piston_pulls_and_breaks_torches() {
        let mut cache = flat_cache("piston_sticky");
        let y = ground(&mut cache);
        piston_east(&mut cache, "minecraft:sticky_piston", [0, y, 0]);
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:stone"));
        piston_east(&mut cache, "minecraft:piston", [0, y, 3]);
        cache.set_block(1, y, 3, BLOCKS.get("minecraft:torch"));
        for z in [0, 3] {
            cache.set_block(-1, y, z, BLOCKS.get("minecraft:redstone_block"));
        }
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [2, y, 0]), "stone");
        assert_eq!(name_at(&cache, [1, y, 3]), "piston_arm_collision");
        assert_eq!(name_at(&cache, [2, y, 3]), "air");
        cache.set_block(-1, y, 0, BLOCKS.air);
        cache.set_block(-1, y, 3, BLOCKS.air);
        run(&mut cache, 6);
        // La torche devant le bloc poussé tient jusqu'au départ des blocs (tick 3).
        cache.set_block(1, y, 3, BLOCKS.get("minecraft:stone"));
        cache.set_block(2, y, 3, BLOCKS.get("minecraft:torch"));
        cache.set_block(-1, y, 3, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 2);
        assert_eq!(name_at(&cache, [2, y, 3]), "torch");
        run(&mut cache, 1);
        assert_eq!(name_at(&cache, [2, y, 3]), "moving_block");
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [1, y, 0]), "stone");
        assert_eq!(name_at(&cache, [2, y, 0]), "air");
    }

    #[test]
    fn slime_carries_its_neighbours_but_not_honey() {
        let mut cache = flat_cache("piston_slime");
        let y = ground(&mut cache) + 1;
        piston_east(&mut cache, "minecraft:piston", [0, y, 0]);
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:slime"));
        cache.set_block(1, y + 1, 0, BLOCKS.get("minecraft:stone"));
        cache.set_block(1, y, 1, BLOCKS.get("minecraft:honey_block"));
        cache.set_block(-1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [2, y, 0]), "slime");
        assert_eq!(name_at(&cache, [2, y + 1, 0]), "stone");
        assert_eq!(name_at(&cache, [1, y, 1]), "honey_block");
    }

    #[test]
    fn obsidian_blocks_the_piston() {
        let mut cache = flat_cache("piston_obsidian");
        let y = ground(&mut cache);
        piston_east(&mut cache, "minecraft:piston", [0, y, 0]);
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:stone"));
        cache.set_block(2, y, 0, BLOCKS.get("minecraft:obsidian"));
        cache.set_block(-1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 6);
        assert_eq!(name_at(&cache, [1, y, 0]), "stone");
        assert_eq!(name_at(&cache, [2, y, 0]), "obsidian");
    }
}
