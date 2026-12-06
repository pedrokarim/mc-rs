//! Assemblage par blocs puzzle à file de priorité de Bedrock (`JigsawPlacement`, BDS 1.26.52.3, Linux, adresses
//! de l'image), celui des cités antiques : construit en 0xd3b12c0, départ 0xd3ab0e0, développement d'une pièce
//! 0xd3b1720, essai d'un pool 0xd3b1d00. Les villages passent par l'assemblage plus ancien de [`super::jigsaw`].
//!
//! - Départ : la rotation et l'élément de départ sont tirés par l'appelant. Avec un nom d'ancrage, les blocs puzzle
//!   de l'élément posé au point de départ sont mélangés, et le premier qui porte ce nom donne le décalage : la pièce
//!   est posée pour que ce bloc tombe sur le point de départ en X et en Z. Elle est ensuite déplacée en hauteur de
//!   `hauteur - (y local de l'ancre + y0) - 1`, `hauteur` étant celle que donne la pièce au centre de sa boîte.
//! - Espaces libres : une liste d'espaces, chacun fait de boîtes permises et de boîtes prises. L'espace 0 permet
//!   la boîte de `distance` blocs autour du centre de la pièce de départ (centre en Y pris avant son déplacement,
//!   comme BDS) et prend la boîte de la pièce de départ. Une pièce n'est posée que si une boîte permise de son
//!   espace la contient et si elle ne touche aucune boîte prise (bornes comprises, sur les trois axes) ; sa boîte
//!   est alors prise dans cet espace.
//! - Une pièce raccordée hors de la boîte de sa mère utilise l'espace de sa mère. Pour un raccord qui part dans
//!   la boîte de la mère, chaque candidat qui se raccorde avance d'un cran l'indice d'espace, compté depuis
//!   celui de la mère sur tout l'essai du pool : l'espace de cet indice est créé avec la boîte de la mère comme
//!   seule boîte permise, ou reçoit cette boîte en plus s'il existe déjà.
//! - File : chaque pièce posée attend d'être développée dans une file à priorité (priorité de pose du bloc
//!   puzzle candidat, puis ordre d'arrivée). Développer une pièce : si sa profondeur ne dépasse pas la
//!   profondeur maximale, ses blocs puzzle sont mélangés, puis chacun essaie son pool (sauf à la profondeur
//!   maximale) et son pool de repli si le pool n'a rien posé.
//! - Essai d'un pool : indices mélangés, rotations mélangées, blocs puzzle de l'élément mélangés, comme
//!   [`super::jigsaw`] ; un élément vide arrête l'essai comme une pose réussie. Raccord (0xc656580) : nom visé
//!   égal au nom du candidat, faces avant opposées et, pour un raccord vertical non `rollable`, même face du
//!   haut. Hauteur : le bloc puzzle candidat se pose contre la cible, à la hauteur de la mère si les deux
//!   pièces sont rigides, sinon à `hauteur - 1`, plus ou moins un pour un raccord vertical.
//!
//! BDS trie ensuite les blocs puzzle mélangés d'une pièce par priorité de sélection (`std::sort`, 0xd3c6860) ;
//! aucun gabarit des cités n'en porte, toutes valent 0 et le tri ne change rien.

use std::collections::BinaryHeap;
use std::sync::Arc;

use super::jigsaw::{shuffle, shuffled_rotations, BoundingBox, ElementKind, JigsawData, Piece};
use super::jigsaw::{PlacedJigsaw, Pool, PoolElement, Projection};
use super::template::{Facing, Rotation};
use crate::world::worldgen::bedrock_random::BedrockRandom;

/// Espace libre : boîtes permises et boîtes prises.
struct Space {
    allowed: Vec<BoundingBox>,
    taken: Vec<BoundingBox>,
}

/// Pièce à développer : priorité de pose, ordre d'arrivée (décroissant, le plus ancien sort d'abord à priorité
/// égale), pièce, indice de son espace.
type Task = (i32, i32, usize, usize);

/// Raccord de deux blocs puzzle (0xc656580).
fn can_attach(source: &PlacedJigsaw, candidate: &PlacedJigsaw) -> bool {
    let vertical = matches!(source.facing, Facing::Up | Facing::Down);
    source.target == candidate.name
        && source.facing == candidate.facing.opposite()
        && (!vertical || source.rollable || source.top == candidate.top)
}

struct Placement<'a, H: FnMut(i32, i32) -> i32> {
    data: &'a JigsawData,
    rng: &'a mut BedrockRandom,
    /// Hauteur donnée par une pièce en `(x, z)` (vtable + 0x70 de la pièce).
    height: H,
    max_depth: i32,
    pieces: Vec<Piece>,
    spaces: Vec<Space>,
    queue: BinaryHeap<Task>,
    arrivals: i32,
}

impl<H: FnMut(i32, i32) -> i32> Placement<'_, H> {
    fn enqueue(&mut self, priority: i32, piece: usize, space: usize) {
        self.arrivals -= 1;
        self.queue.push((priority, self.arrivals, piece, space));
    }

    /// Développe la pièce `index` (0xd3b1720).
    fn expand(&mut self, index: usize, space: usize) {
        let parent = self.pieces[index].clone();
        if parent.depth > self.max_depth {
            return;
        }
        let mut jigsaws = parent.element.jigsaws(parent.pos, parent.rot);
        shuffle(&mut jigsaws, self.rng);
        let data = self.data;
        for jigsaw in &jigsaws {
            let Some(pool) = data.pool(&jigsaw.target_pool) else {
                continue;
            };
            let fallback = pool.fallback.as_deref().and_then(|f| data.pool(f));
            let (dx, dy, dz) = jigsaw.facing.offset();
            let target = (jigsaw.pos.0 + dx, jigsaw.pos.1 + dy, jigsaw.pos.2 + dz);
            let placed = parent.depth != self.max_depth
                && self.try_pool(&parent, jigsaw, target, pool, space);
            if !placed {
                if let Some(fallback) = fallback {
                    self.try_pool(&parent, jigsaw, target, fallback, space);
                }
            }
        }
    }

    /// Essaie de raccorder au bloc puzzle `jigsaw` de `parent` une pièce du pool `pool` (0xd3b1d00) ; rend vrai
    /// si une pièce est posée.
    fn try_pool(
        &mut self,
        parent: &Piece,
        jigsaw: &PlacedJigsaw,
        target: (i32, i32, i32),
        pool: &Pool,
        space: usize,
    ) -> bool {
        let inside = parent.bb.contains(target);
        let height = (self.height)(jigsaw.pos.0, jigsaw.pos.2);
        let step = match jigsaw.facing {
            Facing::Down => -1,
            Facing::Up => 1,
            _ => 0,
        };
        let mut order: Vec<usize> = (0..pool.elements.len()).collect();
        shuffle(&mut order, self.rng);
        let mut index = space;
        for i in order {
            let element = &pool.elements[i];
            if matches!(element.kind, ElementKind::Empty) {
                return true;
            }
            for rot in shuffled_rotations(self.rng) {
                let mut candidates = element.jigsaws((0, 0, 0), rot);
                if candidates.len() > 1 {
                    shuffle(&mut candidates, self.rng);
                }
                for c in &candidates {
                    if !can_attach(jigsaw, c) {
                        continue;
                    }
                    let rigid = parent.element.projection == Projection::Rigid
                        && element.projection == Projection::Rigid;
                    let base = if rigid { parent.bb.y0 } else { height - 1 };
                    let origin = (target.0 - c.pos.0, target.1 - c.pos.1, target.2 - c.pos.2);
                    let mut piece = Piece::new(element.clone(), origin, rot, parent.depth + 1);
                    let y0 = jigsaw.pos.1 - (parent.bb.y0 + c.pos.1) + base + step;
                    piece.shift_y(y0 - piece.bb.y0);
                    piece.ground_delta = c.pos.1;
                    if inside {
                        index += 1;
                        if index >= self.spaces.len() {
                            self.spaces.push(Space {
                                allowed: vec![parent.bb],
                                taken: Vec::new(),
                            });
                        } else {
                            self.spaces[index].allowed.push(parent.bb);
                        }
                    }
                    let s = &mut self.spaces[index];
                    if !s.allowed.iter().any(|a| a.contains_box(&piece.bb))
                        || s.taken.iter().any(|t| t.intersects(&piece.bb))
                    {
                        continue;
                    }
                    s.taken.push(piece.bb);
                    self.pieces.push(piece);
                    let new = self.pieces.len() - 1;
                    self.enqueue(c.placement_priority, new, index);
                    return true;
                }
            }
        }
        false
    }
}

/// Réglages d'un assemblage (constructeur 0xd3b12c0) : nom du bloc puzzle d'ancrage de la pièce de départ,
/// profondeur maximale et distance permise autour du centre de la pièce de départ.
pub(super) struct Limits<'a> {
    pub anchor: &'a str,
    pub max_depth: i32,
    pub distance: i32,
}

/// Pièces d'un départ (0xd3ab0e0) : l'élément `start` avec la rotation `rot`, ancré par son bloc puzzle
/// d'ancrage sur `(pos.0, pos.2)`, puis développé selon `limits`. `height` donne la hauteur d'une pièce dans une
/// colonne.
pub(super) fn assemble(
    data: &JigsawData,
    start: Arc<PoolElement>,
    pos: (i32, i32, i32),
    rot: Rotation,
    limits: &Limits,
    rng: &mut BedrockRandom,
    mut height: impl FnMut(i32, i32) -> i32,
) -> Vec<Piece> {
    let Limits {
        anchor,
        max_depth,
        distance,
    } = *limits;
    // Sans nom d'ancrage (bastions), BDS ne mélange pas les blocs puzzle du départ et ne le décale pas.
    let offset = if anchor.is_empty() {
        (0, 0, 0)
    } else {
        let mut jigsaws = start.jigsaws(pos, rot);
        shuffle(&mut jigsaws, rng);
        jigsaws
            .iter()
            .find(|j| j.name == anchor)
            .map_or((0, 0, 0), |j| {
                (j.pos.0 - pos.0, j.pos.1 - pos.1, j.pos.2 - pos.2)
            })
    };
    let mut piece = Piece::new(start, (pos.0 - offset.0, 0, pos.2 - offset.2), rot, 0);
    let before = piece.bb;
    let (cx, cz) = before.center_xz();
    let cy = before.y0 + (before.y1 - before.y0 + 1) / 2;
    let h = height(cx, cz);
    piece.shift_y(h - (offset.1 + before.y0) - 1);
    let mut placement = Placement {
        data,
        rng,
        height,
        max_depth,
        spaces: vec![Space {
            allowed: vec![BoundingBox {
                x0: cx - distance,
                y0: cy - distance,
                z0: cz - distance,
                x1: cx + distance,
                y1: cy + distance,
                z1: cz + distance,
            }],
            taken: vec![piece.bb],
        }],
        pieces: vec![piece],
        queue: BinaryHeap::new(),
        arrivals: 0,
    };
    placement.enqueue(0, 0, 0);
    while let Some((_, _, index, space)) = placement.queue.pop() {
        placement.expand(index, space);
    }
    placement.pieces
}
