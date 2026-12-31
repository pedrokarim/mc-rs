//! Assemble a structure in memory before changing any of the player's chunks.
use super::*;
use crate::block_entities::BlockEntity;
use std::collections::BTreeMap;

pub(crate) enum Request<'a> {
    Structure(&'a str, bool),
    Pool(&'a str, &'a str, i32),
}

type Pos = [i32; 3];
type Changes = (Vec<(Pos, u32)>, Vec<BlockEntity>);

fn qualified(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

fn plan(
    seed: u64,
    [x, y, z]: Pos,
    request: Request,
) -> Result<(&'static JigsawData, Layout), &'static str> {
    let failed = "commands.place.generation.error";
    let (cx, cz) = (x >> 4, z >> 4);
    let (structure, start) = match request {
        Request::Structure(name, ignore) => {
            let s = ALL
                .iter()
                .copied()
                .find(|s| {
                    s.kind.locate_name().trim_start_matches("minecraft:")
                        == name.trim_start_matches("minecraft:")
                })
                .ok_or("commands.place.invalidstructure.error")?;
            let mut start = s.start(seed, cx, cz).ok_or(failed)?;
            let target_y = if ignore { y } else { start.piece.pos.1 };
            let pos = (x, target_y, z);
            start.piece = Piece::new(start.piece.element, pos, start.piece.rot, 0);
            start.aliases = aliases(s.data, seed, pos);
            start.point = pos;
            (s.clone(), start)
        }
        Request::Pool(pool, target, depth) => {
            if !(1..=20).contains(&depth) {
                return Err("commands.place.maxdepth.error");
            }
            let pool = qualified(pool);
            let mut s = ALL
                .iter()
                .copied()
                .find(|s| s.data.pools.contains_key(&pool))
                .ok_or(failed)?
                .clone();
            s.max_depth = depth;
            let mut rng = JavaRandom::new(0);
            rng.set_large_feature_seed(seed, cx, cz);
            let rot = Rotation::from_quarters(rng.next_int(4) as usize);
            let choices = &s.data.pools[&pool].elements;
            let (element, joint) = choices
                .iter()
                .find_map(|e| {
                    e.jigsaws((0, 0, 0), rot)
                        .into_iter()
                        .find(|j| qualified(&j.name) == qualified(target))
                        .map(|j| (e.clone(), j))
                })
                .ok_or(failed)?;
            let pos = (x - joint.pos.0, y - joint.pos.1, z - joint.pos.2);
            let start = Start {
                rng,
                piece: Piece::new(element, pos, rot, 0),
                aliases: aliases(s.data, seed, pos),
                point: (x, y, z),
            };
            (s, start)
        }
    };
    let layout = structure.expand(seed, start).ok_or(failed)?;
    Ok((structure.data, layout))
}

// shortcut: only the two integrated structure libraries, revisit with camp pools and entity placement.
pub(crate) fn placement(
    seed: u64,
    at: Pos,
    request: Request,
    mut read: impl FnMut(Pos) -> Option<u32>,
) -> Result<Changes, &'static str> {
    let bounds_error = "commands.place.outofbounds.error";
    if at[0].unsigned_abs() > 30_000_000
        || at[2].unsigned_abs() > 30_000_000
        || !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&at[1])
    {
        return Err(bounds_error);
    }
    let (data, layout) = plan(seed, at, request)?;
    let mut chunks = BTreeMap::<_, Vec<&Piece>>::new();
    for piece in &layout.pieces {
        let b = piece.bb;
        if b.y0 < WORLD_MIN_Y || b.y1 >= WORLD_MAX_Y {
            return Err(bounds_error);
        }
        for cx in (b.x0 >> 4)..=(b.x1 >> 4) {
            for cz in (b.z0 >> 4)..=(b.z1 >> 4) {
                chunks.entry((cx, cz)).or_default().push(piece);
            }
        }
    }
    let mut changes = Vec::new();
    let mut tiles = Vec::new();
    let mut grid = vec![BLOCKS.air; ((WORLD_MAX_Y - WORLD_MIN_Y) * 256) as usize];
    for ((cx, cz), pieces) in chunks {
        grid.fill(BLOCKS.air);
        let mut canvas = Canvas::new(&mut grid, seed, cx, cz);
        let mut before = BTreeMap::new();
        for piece in &pieces {
            let b = piece.bb;
            for x in b.x0.max(cx * 16)..=b.x1.min(cx * 16 + 15) {
                for z in b.z0.max(cz * 16)..=b.z1.min(cz * 16 + 15) {
                    for y in b.y0..=b.y1 {
                        let p = [x, y, z];
                        let old = read(p).ok_or("commands.place.chunknotloaded.error")?;
                        before.insert(p, old);
                        canvas.set(x, y, z, old);
                    }
                }
            }
        }
        for piece in pieces {
            place_piece(&mut canvas, data, piece);
        }
        canvas.finish_shapes();
        for (p @ [x, y, z], old) in before {
            if let Some(new) = canvas.get(x, y, z).filter(|v| *v != old) {
                changes.push((p, new));
            }
        }
        tiles.extend(canvas.block_entities);
    }
    Ok((changes, tiles))
}
