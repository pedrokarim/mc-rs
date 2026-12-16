//! Échafaudage, relevé sur BDS 1.26.70.3 (banc de parité, suite `echafaudage`, et `appui/echafaudage*`).
//!
//! États : `stability` (0 à 7, distance à l'appui), `bottom` (rien qui le porte dessous), `stability_check`
//! (vérification faite après la pose). La stabilité suit la règle de l'édition Java (`ScaffoldingBlock::getDistance`) :
//! 0 sur un bloc à face pleine, celle de l'échafaudage du dessous, sinon un de plus que le moins stable des quatre
//! voisins, au plus 7.
//!
//! - Pose : par le joueur, dans l'état calculé ; par `/setblock`, l'état demandé avec `bottom` recalculé, puis
//!   l'état calculé, envoyé deux fois dans le même tick s'il diffère ; par `/fill`, `bottom` puis la stabilité,
//!   bloc après bloc, et le paquet du `/fill` avec l'état final. Deux ticks après, la vérification pose
//!   `stability_check`, ou fait tomber l'échafaudage (entité `falling_block`) s'il est à 7.
//! - Voisin changé : `bottom` suit tout de suite ; une nouvelle stabilité est posée au tick suivant et se propage
//!   ainsi de proche en proche ; un échafaudage qui passe à 7 tombe comme un bloc sans appui (particule tout de
//!   suite, stabilité 7 puis air au tick suivant, objet lâché).
//! - Arrivée de l'entité : l'état avec `bottom` recalculé, puis l'état calculé, renvoyé lié à l'entité.
//! - Clic sur le dessus d'un échafaudage couvert par un autre : la colonne monte d'un bloc.

use crate::block::behavior::{self, Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;
use mc_rs_proto::packets::world::UpdateBlockSynced;

/// Stabilité d'un échafaudage trop loin de tout appui.
const UNSTABLE: i32 = 7;
/// Ticks entre la pose et la vérification (`stability_check`), BDS 1.26.70.3.
const CHECK_DELAY: u64 = 2;
/// Même délai après l'arrivée d'un échafaudage qui tombait : l'entité se pose après le tick des blocs, que
/// `schedule` compte déjà comme le suivant (`echafaudage/commande-bras`, vérification deux ticks après l'arrivée).
const CHECK_DELAY_AFTER_LANDING: u64 = CHECK_DELAY - 1;

pub fn is_scaffolding(id: u32) -> bool {
    state::short_name(id) == "scaffolding"
}

fn stability(id: u32) -> i32 {
    state::get_int(id, "stability").unwrap_or(0)
}

fn bottom(id: u32) -> bool {
    state::get_bool(id, "bottom").unwrap_or(false)
}

fn checked(id: u32) -> bool {
    state::get_bool(id, "stability_check").unwrap_or(false)
}

fn with_state(id: u32, bottom: bool, stability: i32, checked: bool) -> u32 {
    let id = state::with_bool(id, "bottom", bottom).unwrap_or(id);
    let id = state::with_int(id, "stability", stability).unwrap_or(id);
    state::with_bool(id, "stability_check", checked).unwrap_or(id)
}

/// Rien ne le porte dessous : ni échafaudage, ni face pleine.
fn bottom_over(below: u32) -> bool {
    !(is_scaffolding(below) || physics::support(below, Facing::Up).is_full())
}

fn bottom_at(w: &BlockWorld, pos: [i32; 3]) -> bool {
    bottom_over(w.side(pos, Facing::Down))
}

/// Java `ScaffoldingBlock::getDistance`.
fn stability_at(w: &BlockWorld, pos: [i32; 3]) -> i32 {
    let below = w.side(pos, Facing::Down);
    let mut stability = if is_scaffolding(below) {
        stability(below)
    } else if physics::support(below, Facing::Up).is_full() {
        return 0;
    } else {
        UNSTABLE
    };
    for face in Facing::HORIZONTAL {
        let side = w.side(pos, face);
        if is_scaffolding(side) {
            stability = stability.min(self::stability(side) + 1);
        }
    }
    stability.min(UNSTABLE)
}

/// État posé par `/setblock` : celui demandé, `bottom` recalculé d'après le bloc du dessous (`appui/echafaudage-bas-0`).
pub fn command_state(id: u32, below: u32) -> u32 {
    if !is_scaffolding(id) {
        return id;
    }
    with_state(id, bottom_over(below), stability(id), checked(id))
}

/// Mise à jour d'un échafaudage posé par commande : l'état calculé, envoyé deux fois s'il diffère de celui posé
/// (`echafaudage/commande-bras`), puis la vérification deux ticks plus tard.
pub fn on_command_placed(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let computed = with_state(id, bottom_at(w, pos), stability_at(w, pos), checked(id));
    if computed != id {
        w.set(pos, computed);
        w.resend(pos, None);
    }
    w.schedule(pos, CHECK_DELAY);
}

/// Échafaudages posés par `/fill` : dans l'ordre du `/fill`, `bottom` recalculé puis la stabilité, chacun gardé s'il
/// change. Un échafaudage voit la stabilité des précédents ; ceux que le `/fill` n'a pas encore traités ne le portent
/// pas (`blocs-restes/fill-echafaudage` : pont à 1, 2 et 3 au même tick). Rend, pour chaque bloc changé, les états
/// intermédiaires : BDS les envoie aux drapeaux 3 dans le paquet du `/fill`, juste avant l'état final aux drapeaux 2.
pub fn after_fill(w: &mut BlockWorld, changes: &[([i32; 3], u32)]) -> Vec<([i32; 3], Vec<u32>)> {
    let mut pending: Vec<[i32; 3]> = changes
        .iter()
        .map(|&(pos, _)| pos)
        .filter(|&pos| is_scaffolding(w.get(pos)))
        .collect();
    let mut steps = Vec::new();
    for &(pos, _) in changes {
        let Some(index) = pending.iter().position(|&p| p == pos) else {
            continue;
        };
        pending.swap_remove(index);
        let mut id = w.get(pos);
        let mut states = Vec::new();
        let below = bottom_at(w, pos);
        if below != bottom(id) {
            id = with_state(id, below, stability(id), checked(id));
            states.push(id);
            w.set_silently(pos, id);
            notify_filled(w, pos, &pending);
        }
        let computed = stability_among(w, pos, &pending);
        if computed != stability(id) && computed != UNSTABLE {
            id = with_state(id, below, computed, checked(id));
            states.push(id);
            w.set_silently(pos, id);
            notify_filled(w, pos, &pending);
        }
        if !states.is_empty() {
            steps.push((pos, states));
        }
    }
    steps
}

/// Voisins déjà traités par le `/fill` d'un échafaudage qui vient de changer : BDS les prévient à chaque état
/// intermédiaire, et un voisin dont la stabilité calculée diffère alors de la sienne se vérifie au tick suivant
/// (`Scaffolding::on_nearby_block_change`). Au pont de `blocs-restes/fill-echafaudage`, le bloc du milieu voit son
/// voisin encore à la stabilité 0 et se vérifie un tick avant les deux autres.
fn notify_filled(w: &mut BlockWorld, pos: [i32; 3], pending: &[[i32; 3]]) {
    for face in Facing::ALL {
        let side = face.side(pos);
        let id = w.get(side);
        if is_scaffolding(id)
            && !pending.contains(&side)
            && stability_among(w, side, pending) != stability(id)
        {
            w.schedule(side, 1);
        }
    }
}

/// [`stability_at`], sans compter les échafaudages de `ignored` comme appui.
fn stability_among(w: &BlockWorld, pos: [i32; 3], ignored: &[[i32; 3]]) -> i32 {
    let carries = |side: [i32; 3], id: u32| is_scaffolding(id) && !ignored.contains(&side);
    let below_pos = Facing::Down.side(pos);
    let below = w.get(below_pos);
    let mut stability = if carries(below_pos, below) {
        stability(below)
    } else if !is_scaffolding(below) && physics::support(below, Facing::Up).is_full() {
        return 0;
    } else {
        UNSTABLE
    };
    for face in Facing::HORIZONTAL {
        let side_pos = face.side(pos);
        let side = w.get(side_pos);
        if carries(side_pos, side) {
            stability = stability.min(self::stability(side) + 1);
        }
    }
    stability.min(UNSTABLE)
}

/// Bloc du dessus d'un bloc cassé par le joueur : BDS change son `bottom` dans le tick de la casse, avant de renvoyer
/// les blocs au joueur (`echafaudage/casse-bas`).
pub fn on_broken_below(w: &mut BlockWorld, broken: [i32; 3]) {
    let pos = Facing::Up.side(broken);
    let id = w.get(pos);
    if is_scaffolding(id) && bottom(id) != bottom_at(w, pos) {
        w.set(
            pos,
            with_state(id, bottom_at(w, pos), stability(id), checked(id)),
        );
    }
}

/// Juste avant d'être retiré faute d'appui, l'échafaudage passe à la stabilité 7 (`echafaudage/chute-appui`).
pub fn before_pop(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if is_scaffolding(id) {
        w.set_without_update(pos, with_state(id, bottom(id), UNSTABLE, checked(id)));
    }
}

/// Arrivée d'un échafaudage qui tombait, entité `entity` (`echafaudage/commande-bras`, `joueur-air`).
pub fn land(w: &mut BlockWorld, pos: [i32; 3], block: u32, entity: u64) {
    let synced = (entity, UpdateBlockSynced::ENTITY_TO_BLOCK);
    let placed = with_state(block, bottom_at(w, pos), stability(block), false);
    let computed = with_state(placed, bottom_at(w, pos), stability_at(w, pos), false);
    if computed == placed {
        w.set_synced(pos, placed, synced.0, synced.1);
    } else {
        w.set(pos, placed);
        w.set(pos, computed);
        w.resend(pos, Some(synced));
    }
    w.schedule(pos, CHECK_DELAY_AFTER_LANDING);
}

pub struct Scaffolding;

impl Behavior for Scaffolding {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, is_clicked: bool) -> bool {
        behavior::can_be_replaced(ctx.replace_id) || (!is_clicked && column_top(w, ctx).is_some())
    }

    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let pos = if behavior::can_be_replaced(ctx.replace_id) {
            ctx.replace_pos
        } else {
            match column_top(w, ctx) {
                Some(pos) => pos,
                None => return false,
            }
        };
        let id = with_state(ctx.block, bottom_at(w, pos), stability_at(w, pos), false);
        tx.add(pos, id);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let below = bottom_at(w, pos);
        let mut id = id;
        if below != bottom(id) {
            id = with_state(id, below, stability(id), checked(id));
            w.set(pos, id);
        }
        let computed = stability_at(w, pos);
        if computed == UNSTABLE && stability(id) != UNSTABLE {
            w.break_naturally(pos);
            return;
        }
        if computed != stability(id) {
            w.schedule(pos, 1);
        }
        if !checked(id) {
            w.schedule(pos, CHECK_DELAY);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let below = bottom_at(w, pos);
        let computed = stability_at(w, pos);
        if computed == UNSTABLE {
            if stability(id) == UNSTABLE {
                super::gravity::fall(w, pos, with_state(id, below, UNSTABLE, checked(id)));
            } else {
                w.break_naturally(pos);
            }
            return;
        }
        let next = with_state(id, below, computed, true);
        if next != id {
            w.set(pos, next);
        }
    }
}

/// Clic sur le dessus d'un échafaudage couvert par un autre : premier bloc remplaçable au-dessus de la colonne
/// (`echafaudage/joueur-dessus-bas`).
// shortcut: seule la montée par la face du dessus est relevée ; clic sur une face de côté couverte, à relever
// (`echafaudage/joueur-cote-couvert`), et hauteur de colonne sans limite
fn column_top(w: &BlockWorld, ctx: &PlaceContext) -> Option<[i32; 3]> {
    if ctx.face != Facing::Up || !is_scaffolding(ctx.clicked_id) || !is_scaffolding(ctx.replace_id)
    {
        return None;
    }
    let (min_y, height) = w.cache.y_bounds();
    let mut pos = ctx.replace_pos;
    while is_scaffolding(w.get(pos)) {
        pos = Facing::Up.side(pos);
        if pos[1] >= min_y + height {
            return None;
        }
    }
    (behavior::can_be_replaced(w.get(pos)) && w.is_loaded(pos)).then_some(pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    fn scaffolding() -> u32 {
        BLOCKS.get("minecraft:scaffolding")
    }

    #[test]
    fn stability_grows_away_from_the_column() {
        let mut cache = flat_cache("stone");
        let y = ground(&mut cache);
        let base = with_state(scaffolding(), false, 0, true);
        cache.set_block(0, y, 0, base);
        cache.set_block(0, y + 1, 0, base);
        let w = BlockWorld::new(&mut cache);
        assert_eq!(stability_at(&w, [0, y + 1, 0]), 0);
        // À côté du haut de la colonne, au-dessus de l'air : un de plus.
        assert_eq!(stability_at(&w, [1, y + 1, 0]), 1);
        assert_eq!(stability_at(&w, [1, y + 2, 0]), UNSTABLE);
    }

    #[test]
    fn command_state_sets_bottom_from_below() {
        let air = command_state(scaffolding(), BLOCKS.air);
        assert!(bottom(air));
        let on_stone = command_state(scaffolding(), BLOCKS.stone);
        assert!(!bottom(on_stone));
    }

    #[test]
    fn unsupported_scaffolding_falls_after_its_check() {
        let mut cache = flat_cache("stone");
        let y = ground(&mut cache);
        let pos = [0, y + 4, 0];
        let id = with_state(scaffolding(), true, UNSTABLE, false);
        cache.set_block(pos[0], pos[1], pos[2], id);
        run(&mut cache, 4);
        assert_eq!(block(&cache, pos), BLOCKS.air);
    }
}
