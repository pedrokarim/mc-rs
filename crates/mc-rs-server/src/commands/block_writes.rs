//! Écritures de blocs des commandes (`/setblock`, `/fill`, `/clone`, `/structure`), dans l'ordre où BDS 1.26.66.1
//! les envoie : en `destroy`, le bloc cassé passe à l'air avant le nouveau ; un lit cassé emporte son autre
//! moitié ; une moitié de lit remplacée par un autre bloc retire l'autre moitié, après toutes les poses de la
//! commande (relevés `bds_bedcmd` 1 à 5 de l'agent mobs, et `stone_destroy` pour un bloc ordinaire).

use crate::block::bed;
use crate::world::block_registry::BLOCKS;

/// Blocs lus et écrits par la commande.
pub trait BlockGrid {
    fn get(&mut self, pos: [i32; 3]) -> u32;
    fn set(&mut self, pos: [i32; 3], id: u32);
}

/// Bloc cassé en mode `destroy`.
#[derive(Debug, Clone, PartialEq)]
pub struct Broken {
    pub pos: [i32; 3],
    pub previous: u32,
    /// Autre moitié d'un lit cassé, retirée avec lui (position, état).
    pub other_half: Option<([i32; 3], u32)>,
}

/// Résultat d'une pose de blocs par commande.
#[derive(Debug, Default)]
pub struct BlockWrites {
    /// Écritures dans l'ordre d'envoi : position, état, drapeaux de l'UpdateBlock.
    pub entries: Vec<([i32; 3], u32, u32)>,
    pub broken: Vec<Broken>,
    /// Moitiés de lit posées, dans l'ordre (block entity rouge et BlockActorData).
    pub beds: Vec<[i32; 3]>,
    /// Positions dont un lit est parti (block entity à retirer).
    pub removed_beds: Vec<[i32; 3]>,
    /// Blocs changés, au sens du compte de `/fill` et `/clone`.
    pub changed: u32,
}

/// Pose `changes` dans l'ordre. Drapeaux comme BDS : 2 (réseau) pour un lot, 3 (voisins et réseau) pour le bloc
/// visé par `/setblock` et 2 pour le pied du lit qu'il pose, 3 pour l'air d'un bloc cassé ou d'une moitié de
/// lit retirée.
pub fn apply(
    grid: &mut impl BlockGrid,
    changes: &[([i32; 3], u32)],
    batch: bool,
    destroy: bool,
) -> BlockWrites {
    let air = BLOCKS.air;
    let mut out = BlockWrites::default();
    // Moitiés à retirer en fin de commande : position, état de la moitié remplacée.
    let mut orphans: Vec<([i32; 3], u32)> = Vec::new();
    for (i, &(pos, block)) in changes.iter().enumerate() {
        let mut previous = grid.get(pos);
        let broken = destroy && previous != air;
        if broken {
            let other_half = bed::other_half_pos(pos, previous)
                .map(|o| (o, grid.get(o)))
                .filter(|&(_, other)| bed::pairs(previous, other));
            grid.set(pos, air);
            out.entries.push((pos, air, 3));
            if bed::is_bed(previous) {
                out.removed_beds.push(pos);
            }
            if let Some((o, _)) = other_half {
                grid.set(o, air);
                out.entries.push((o, air, 3));
                out.removed_beds.push(o);
            }
            out.broken.push(Broken {
                pos,
                previous,
                other_half,
            });
            previous = air;
        }
        if previous == block {
            out.changed += broken as u32;
            continue;
        }
        // Un lit remplacé par un lit garde son autre moitié (relevé : lits vers l'est posés par `/fill`, chaque
        // pied écrase la tête précédente sans retirer son pied).
        if bed::has_halves(previous) && !bed::has_halves(block) {
            if let Some(o) = bed::other_half_pos(pos, previous) {
                orphans.push((o, previous));
            }
            out.removed_beds.push(pos);
        }
        grid.set(pos, block);
        let flags = if batch || i > 0 { 2 } else { 3 };
        out.entries.push((pos, block, flags));
        if bed::is_bed(block) {
            out.beds.push(pos);
        }
        out.changed += 1;
    }
    for (o, removed) in orphans {
        if bed::pairs(removed, grid.get(o)) {
            grid.set(o, air);
            out.entries.push((o, air, 3));
            out.removed_beds.push(o);
        }
    }
    out
}

impl BlockGrid for std::collections::HashMap<[i32; 3], u32> {
    fn get(&mut self, pos: [i32; 3]) -> u32 {
        std::collections::HashMap::get(self, &pos)
            .copied()
            .unwrap_or(BLOCKS.air)
    }

    fn set(&mut self, pos: [i32; 3], id: u32) {
        self.insert(pos, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::state;
    use std::collections::HashMap;

    fn bed_state(direction: i32, head: bool) -> u32 {
        state::default_state("minecraft:bed")
            .and_then(|id| state::with_int(id, "direction", direction))
            .and_then(|id| state::with_bool(id, "head_piece_bit", head))
            .unwrap()
    }

    fn stone() -> u32 {
        state::default_state("minecraft:stone").unwrap()
    }

    fn placed_bed(grid: &mut HashMap<[i32; 3], u32>, head: [i32; 3]) {
        let halves = bed::command_halves(head, bed_state(0, false)).unwrap();
        apply(grid, &halves, false, false);
    }

    /// `/setblock 0 -60 6 bed` : tête en drapeaux 3, pied en drapeaux 2, comme BDS.
    #[test]
    fn setblock_bed_sends_head_then_foot() {
        let mut grid = HashMap::new();
        let halves = bed::command_halves([0, -60, 6], bed_state(0, false)).unwrap();
        let out = apply(&mut grid, &halves, false, false);
        assert_eq!(
            out.entries,
            vec![
                ([0, -60, 6], bed_state(0, true), 3),
                ([0, -60, 5], bed_state(0, false), 2)
            ]
        );
        assert_eq!(out.beds, vec![[0, -60, 6], [0, -60, 5]]);
    }

    /// Pierre sur la tête (`replace_head_stone`) puis air sur le pied (`foot_air`) : l'autre moitié part en
    /// drapeaux 3, après le bloc posé.
    #[test]
    fn replacing_a_half_removes_the_other_after_the_writes() {
        let mut grid = HashMap::new();
        placed_bed(&mut grid, [0, -60, 6]);
        let out = apply(&mut grid, &[([0, -60, 6], stone())], false, false);
        assert_eq!(
            out.entries,
            vec![([0, -60, 6], stone(), 3), ([0, -60, 5], BLOCKS.air, 3)]
        );
        placed_bed(&mut grid, [8, -60, 10]);
        let out = apply(&mut grid, &[([8, -60, 9], BLOCKS.air)], false, false);
        assert_eq!(
            out.entries,
            vec![([8, -60, 9], BLOCKS.air, 3), ([8, -60, 10], BLOCKS.air, 3)]
        );
        // `/fill … stone replace bed` sur trois têtes : les pierres d'abord, puis les pieds.
        let mut grid = HashMap::new();
        for x in 44..=46 {
            placed_bed(&mut grid, [x, -60, 6]);
        }
        let heads: Vec<_> = (44..=46).map(|x| ([x, -60, 6], stone())).collect();
        let out = apply(&mut grid, &heads, true, false);
        let flags: Vec<_> = out.entries.iter().map(|e| (e.0[0], e.0[2], e.2)).collect();
        assert_eq!(
            flags,
            vec![
                (44, 6, 2),
                (45, 6, 2),
                (46, 6, 2),
                (44, 5, 3),
                (45, 5, 3),
                (46, 5, 3)
            ]
        );
    }

    /// `fill 50 -60 6 52 -60 6 bed ["direction"=3]` : chaque pied écrase la tête précédente, qui garde son pied.
    #[test]
    fn bed_over_bed_keeps_the_other_half() {
        let mut grid = HashMap::new();
        let mut changes = Vec::new();
        for x in 50..=52 {
            changes.extend(bed::command_halves([x, -60, 6], bed_state(3, false)).unwrap());
        }
        apply(&mut grid, &changes, true, false);
        for (x, head) in [(49, false), (50, false), (51, false), (52, true)] {
            assert_eq!(grid[&[x, -60, 6]], bed_state(3, head), "{x}");
        }
    }

    /// `setblock … destroy` : air puis bloc, en drapeaux 3 (`stone_destroy`) ; sur la tête d'un lit, les deux
    /// moitiés passent à l'air avant le nouveau lit (`destroy_again`).
    #[test]
    fn destroy_writes_air_first() {
        let mut grid = HashMap::new();
        grid.insert([0, -60, 10], stone());
        let out = apply(&mut grid, &[([0, -60, 10], stone())], false, true);
        assert_eq!(
            out.entries,
            vec![([0, -60, 10], BLOCKS.air, 3), ([0, -60, 10], stone(), 3)]
        );
        assert_eq!(out.changed, 1);

        let mut grid = HashMap::new();
        placed_bed(&mut grid, [40, -60, 6]);
        let halves = bed::command_halves([40, -60, 6], bed_state(0, false)).unwrap();
        let out = apply(&mut grid, &halves, false, true);
        assert_eq!(
            out.entries,
            vec![
                ([40, -60, 6], BLOCKS.air, 3),
                ([40, -60, 5], BLOCKS.air, 3),
                ([40, -60, 6], bed_state(0, true), 3),
                ([40, -60, 5], bed_state(0, false), 2),
            ]
        );
        assert_eq!(
            out.broken,
            vec![Broken {
                pos: [40, -60, 6],
                previous: bed_state(0, true),
                other_half: Some(([40, -60, 5], bed_state(0, false))),
            }]
        );
    }
}
