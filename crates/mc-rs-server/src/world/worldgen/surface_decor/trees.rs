//! Trees of the surface rules: the legacy tree loop, trunks (straight, acacia, mega, fancy), canopies, the
//! decorations that hang on them, and the rocks of the mega taiga.

use super::*;

impl SurfaceDecor {
    /// Tree loop of `LegacyTreeFeature` (ELF `0x51d3d30`): for each of the `n` trees, the selector draws first, then
    /// z, then x.
    pub(super) fn legacy_tree_loop(
        &self,
        n: i32,
        selector: Selector,
        trees: &[usize],
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut placed = false;
        for _ in 0..n {
            let tree = match selector {
                Selector::First => trees[0],
                Selector::Forest if ctx.rng.next_int(5) == 0 => trees[0],
                Selector::Forest if ctx.rng.next_int(10) == 0 => trees[1],
                Selector::Forest => trees[2],
                Selector::OneInThree if ctx.rng.next_int(3) == 0 => trees[0],
                Selector::OneInThree => trees[1],
                Selector::FourInFive if ctx.rng.next_int(5) > 0 => trees[0],
                Selector::FourInFive => trees[1],
                Selector::Jungle if ctx.rng.next_int(10) == 0 => trees[0],
                Selector::Jungle if ctx.rng.next_int(2) == 0 => trees[1],
                Selector::Jungle if ctx.rng.next_int(3) == 0 => trees[2],
                Selector::Jungle => trees[3],
                Selector::BambooJungle if ctx.rng.next_int(20) == 0 => trees[0],
                Selector::BambooJungle if ctx.rng.next_int(20) < 3 => trees[1],
                Selector::BambooJungle if ctx.rng.next_int(10) < 7 => trees[2],
                Selector::BambooJungle => trees[3],
                Selector::JungleEdge if ctx.rng.next_int(10) == 0 => trees[0],
                Selector::JungleEdge if ctx.rng.next_int(2) == 0 => trees[1],
                Selector::JungleEdge => trees[2],
                Selector::Swamp if ctx.rng.next_int(20) == 0 => trees[0],
                Selector::Swamp => trees[1],
                Selector::MegaTaiga if ctx.rng.next_int(3) == 0 => {
                    if ctx.rng.next_int(13) == 0 {
                        trees[0]
                    } else {
                        trees[1]
                    }
                }
                Selector::MegaTaiga if ctx.rng.next_int(3) == 0 => trees[2],
                Selector::MegaTaiga => trees[3],
                Selector::RedwoodTaiga if ctx.rng.next_int(3) == 0 => trees[0],
                Selector::RedwoodTaiga if ctx.rng.next_int(3) == 0 => trees[1],
                Selector::RedwoodTaiga => trees[2],
            };
            let z = p[2] + ctx.rng.next_int(14) + 1;
            let x = p[0] + ctx.rng.next_int(14) + 1;
            let y = ctx.proxy.tree_height(x, z);
            placed |= self.run_feature(tree, [x, y, z], ctx);
        }
        placed
    }

    /// `VanillaTreeFeature::place` (ELF `0xd2e8de0`): the trunk draws its height, then places itself and its canopy.
    pub(super) fn place_tree(
        &self,
        index: usize,
        tree: &Tree,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let push = |ctx: &mut Context, pos: [i32; 3], block: u32, write: Write| {
            ctx.out.push(Attempt {
                pos,
                block,
                feature: index as u32,
                write,
            });
            if write != Write::Base {
                ctx.proxy.put(pos, block, true);
            }
        };
        match &tree.trunk {
            Trunk::Simple {
                min,
                max,
                modifier,
                log,
                decoration,
            } => {
                let height = draw_range(ctx.rng, *min, *max);
                if !fits(tree, p, height, ctx.proxy) {
                    return false;
                }
                let height = height + modifier.map_or(0, |(a, b)| draw_range(ctx.rng, a, b));
                for dy in 0..height {
                    let q = [p[0], p[1] + dy, p[2]];
                    if ctx.proxy.replaceable(q, &tree.may_replace) {
                        push(ctx, q, *log, Write::Log);
                        if let Some(d) = decoration {
                            self.decorate(index, d, q, [true; 4], 0, ctx);
                        }
                    }
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                let top = [p[0], p[1] + height, p[2]];
                if let Some(canopy) = &tree.canopy {
                    self.place_canopy(index, tree, canopy, top, ctx);
                }
                *ctx.given = Some(top);
                true
            }
            Trunk::Fallen {
                min,
                max,
                logs,
                log_decoration,
                decoration,
            } => {
                let length = draw_range(ctx.rng, *min, *max);
                if !fits(tree, p, length, ctx.proxy) {
                    return false;
                }
                // North, south, west, east (facings 2 to 5), then a gap of two or three blocks.
                const DIRS: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
                let (dx, dz) = DIRS[ctx.rng.next_int(4) as usize];
                let gap = ctx.rng.next_int(2) + 2;
                let log = if dx != 0 { logs[1] } else { logs[2] };
                // The log starts one block above the stump and drops to the first block that holds it.
                let (sx, sz) = (p[0] + dx * gap, p[2] + dz * gap);
                let mut sy = p[1] + 1;
                while sy > MIN_Y && ctx.proxy.takes_leaf([sx, sy - 1, sz]) {
                    sy -= 1;
                }
                let count = length - 2;
                let mut fits_path = true;
                let mut unsupported = 0;
                for k in 0..count {
                    let q = [sx + dx * k, sy, sz + dz * k];
                    if !ctx.proxy.takes_leaf(q) {
                        fits_path = false;
                    }
                    let held = ctx.proxy.holds([q[0], q[1] - 1, q[2]]);
                    fits_path &= unsupported < 2 || held;
                    unsupported = if held { 0 } else { unsupported + 1 };
                }
                if fits_path {
                    for k in 0..count {
                        let q = [sx + dx * k, sy, sz + dz * k];
                        push(ctx, q, log, Write::Log);
                        if let Some(d) = log_decoration {
                            self.run_feature(*d, q, ctx);
                        }
                    }
                }
                // The stump, decorated like a standing trunk (ELF `0xd2d39f0`, decoration at `+0xe0`).
                if ctx.proxy.replaceable(p, &tree.may_replace) {
                    push(ctx, p, logs[0], Write::Log);
                    if let Some(d) = decoration {
                        self.decorate(index, d, p, [true; 4], 0, ctx);
                    }
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                true
            }
            Trunk::Acacia(acacia) => self.place_acacia(index, tree, acacia, p, ctx),
            Trunk::Mega(mega) => self.place_mega(index, tree, mega, p, ctx),
            Trunk::Fancy(fancy) => self.place_fancy(index, tree, fancy, p, ctx),
        }
    }

    /// `AcaciaTreeTrunk::placeTrunk` (ELF `0xd2d0ae0`). The trunk leans `lean_steps` blocks toward a direction drawn
    /// with `nextInt(4)` from `lean_height` blocks under its top, its canopy sits on the last log, then a branch grows
    /// from `branch_position` blocks under the lean toward a second direction, when it differs from the first.
    fn place_acacia(
        &self,
        index: usize,
        tree: &Tree,
        acacia: &AcaciaTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        // x and z steps of the four directions (ELF `0x1adfed0` and `0x1adfee0`).
        const DX: [i32; 4] = [0, -1, 0, 1];
        const DZ: [i32; 4] = [1, 0, -1, 0];
        let mut height = acacia.base;
        for &interval in &acacia.intervals {
            height += ctx.rng.next_int(interval);
        }
        if !fits(tree, p, height, ctx.proxy) {
            return false;
        }
        let log_at = |ctx: &mut Context, q: [i32; 3], write: Write| {
            ctx.out.push(Attempt {
                pos: q,
                block: if write == Write::Base {
                    tree.base
                } else {
                    acacia.log
                },
                feature: index as u32,
                write,
            });
            if write != Write::Base {
                ctx.proxy.put(q, acacia.log, true);
            }
        };
        log_at(ctx, [p[0], p[1] - 1, p[2]], Write::Base);
        let dir = ctx.rng.next_int(4) as usize;
        let lean_height = draw_range(ctx.rng, acacia.lean_height.0, acacia.lean_height.1);
        let mut steps = draw_range(ctx.rng, acacia.lean_steps.0, acacia.lean_steps.1);
        let lean_start = height - lean_height;
        let (mut x, mut z) = (p[0], p[2]);
        let mut top = None;
        for i in 0..height {
            if i >= lean_start && steps > 0 {
                x += DX[dir];
                z += DZ[dir];
                steps -= 1;
            }
            let q = [x, p[1] + i, z];
            if ctx.proxy.replaceable(q, &tree.may_replace) {
                log_at(ctx, q, Write::Log);
                top = Some(q);
            }
        }
        // shortcut: with no log placed BDS puts the canopy at the origin of the world; skipped here, to revisit if a
        // measured acacia shows leaves without a trunk.
        if let (Some(top), Some(Canopy::Acacia(canopy))) = (top, &tree.canopy) {
            self.place_acacia_canopy(index, tree, canopy, top, ctx);
        }
        let branch = ctx.rng.next_int(4) as usize;
        if branch == dir {
            return true;
        }
        let chance = acacia.branch_chance;
        if chance < 100.0 && !(chance > 0.0 && ctx.rng.next_float() * 100.0 < chance) {
            return true;
        }
        let position = draw_range(ctx.rng, acacia.branch_position.0, acacia.branch_position.1);
        let mut length = draw_range(ctx.rng, acacia.branch_length.0, acacia.branch_length.1);
        let mut i = lean_start - position;
        if i >= height || length <= 0 {
            return true;
        }
        let (mut x, mut z) = (p[0], p[2]);
        let mut last = None;
        loop {
            if i >= 1 {
                x += DX[branch];
                z += DZ[branch];
                let q = [x, p[1] + i, z];
                if ctx.proxy.replaceable(q, &tree.may_replace) {
                    log_at(ctx, q, Write::Log);
                    last = Some(q[1]);
                }
            }
            if i + 1 >= height || length < 2 {
                break;
            }
            length -= 1;
            i += 1;
        }
        if let Some(y) = last {
            self.place_acacia_canopy(index, tree, &acacia.branch_canopy, [x, y, z], ctx);
        }
        true
    }

    /// `MegaTreeTrunk::placeTrunk` (ELF `0xd2d9a00`). After the volume check, the canopy on top of the trunk, then the
    /// branches from the top down, then the logs: a full layer at the foot, decorated layers on their outer sides,
    /// and the last log alone on the first column; the base blocks last.
    fn place_mega(
        &self,
        index: usize,
        tree: &Tree,
        mega: &MegaTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut height = mega.base;
        for &interval in &mega.intervals {
            height += ctx.rng.next_int(interval);
        }
        if !(MIN_Y < p[1] && p[1] + height < MAX_Y)
            || !ctx
                .proxy
                .grows_on([p[0], p[1] - 1, p[2]], &tree.may_grow_on)
        {
            return false;
        }
        // The volume: radius `max(|width − 1|, 1)` at the foot, `width` above, up to two blocks over the top.
        for dy in 0..height + 2 {
            let r = if dy == 0 {
                (mega.width - 1).abs().max(1)
            } else {
                mega.width
            };
            for dx in -r..=r {
                for dz in -r..=r {
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    if !ctx
                        .proxy
                        .passable(q, &tree.may_replace, &tree.may_grow_through)
                    {
                        return false;
                    }
                }
            }
        }
        let log_at = |ctx: &mut Context, q: [i32; 3]| {
            ctx.out.push(Attempt {
                pos: q,
                block: mega.log,
                feature: index as u32,
                write: Write::Log,
            });
            ctx.proxy.put(q, mega.log, true);
        };
        let top = [p[0], p[1] + height, p[2]];
        match &tree.canopy {
            Some(Canopy::Mega(canopy)) => {
                self.place_mega_canopy(index, tree, canopy, top, mega.width, ctx)
            }
            Some(Canopy::MegaPine {
                height: (min, max),
                base_radius,
                step,
                core_width,
                leaf,
            }) => {
                let (min, max, base_radius, step, leaf) = (*min, *max, *base_radius, *step, *leaf);
                let layers = draw_range(ctx.rng, min, max);
                let core = core_width.unwrap_or(mega.width);
                let mut previous = 0;
                for y in top[1] - layers..=top[1] {
                    let depth = top[1] - y;
                    let r = (depth as f32 / layers as f32 * step).floor() as i32 + base_radius;
                    let wider = depth > 0 && r == previous && y & 1 == 0;
                    let center = [top[0], y, top[2]];
                    self.mega_layer(
                        index,
                        tree,
                        center,
                        r + wider as i32,
                        core,
                        false,
                        leaf,
                        ctx,
                    );
                    previous = r;
                }
            }
            _ => {}
        }
        if let Some(branches) = &mega.branches {
            let h = height as f32;
            let floor = p[1] + (branches.altitude.0 * h) as i32;
            let mut y = p[1] + (branches.altitude.1 * h) as i32
                - draw_range(ctx.rng, branches.interval.0, branches.interval.1);
            while floor < y {
                let f = ctx.rng.next_float();
                let angle = (f * std::f32::consts::PI + f * std::f32::consts::PI) * 10430.378;
                let (cos, sin) = (sin_table((angle + 16384.0) as i32), sin_table(angle as i32));
                let base_y =
                    ((y - 1) as f32 - (branches.length - 1) as f32 * branches.slope) as i32 as f32;
                let mut end = [p[0] + 1, y, p[2] + 1];
                for i in 0..branches.length {
                    let i = i as f32;
                    end = [
                        (cos * i + 1.5) as i32 + p[0],
                        (i * branches.slope + base_y) as i32,
                        (sin * i + 1.5) as i32 + p[2],
                    ];
                    log_at(ctx, end);
                }
                let at = [end[0], y, end[2]];
                self.place_mega_canopy(index, tree, &branches.canopy, at, 1, ctx);
                y -= draw_range(ctx.rng, branches.interval.0, branches.interval.1);
            }
        }
        let w = mega.width;
        for dx in 0..w {
            for dz in 0..w {
                let q = [p[0] + dx, p[1], p[2] + dz];
                if ctx.proxy.replaceable(q, &tree.may_replace) {
                    log_at(ctx, q);
                }
            }
        }
        for dy in 1..height - 1 {
            for dx in 0..w {
                for dz in 0..w {
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    if ctx.proxy.replaceable(q, &tree.may_replace) {
                        log_at(ctx, q);
                        if let Some(d) = &mega.decoration {
                            let sides = [dx == 0, dx == w - 1, dz == 0, dz == w - 1];
                            self.decorate(index, d, q, sides, 0, ctx);
                        }
                    }
                }
            }
        }
        let q = [p[0], p[1] + height - 1, p[2]];
        if ctx.proxy.replaceable(q, &tree.may_replace) {
            log_at(ctx, q);
        }
        for dx in 0..w {
            for dz in 0..w {
                ctx.out.push(Attempt {
                    pos: [p[0] + dx, p[1] - 1, p[2] + dz],
                    block: tree.base,
                    feature: index as u32,
                    write: Write::Base,
                });
            }
        }
        if let Some(cluster) = &tree.base_cluster {
            let r = cluster.radius;
            let disc = |ctx: &mut Context, cx: i32, cz: i32| {
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() != r || dz.abs() != r {
                            ctx.out.push(Attempt {
                                pos: [cx + dx, p[1], cz + dz],
                                block: tree.base,
                                feature: index as u32,
                                write: Write::Cluster,
                            });
                        }
                    }
                }
            };
            for (cx, cz) in [(-1, -1), (w, -1), (-1, w), (w, w)] {
                disc(ctx, p[0] + cx, p[2] + cz);
            }
            for _ in 0..cluster.count {
                let n = ctx.rng.next_int(64);
                let (i, j) = (n % 8, n / 8);
                if i == 0 || i == 7 || j == 0 || j == 7 {
                    disc(ctx, p[0] + i - 3, p[2] + j - 3);
                }
            }
        }
        true
    }

    /// One rock of `ForestRockFeature` (ELF `0x4987380`) at `q`: three balls of `block` (see `Feature::ForestRock`).
    pub(super) fn forest_rock(
        &self,
        index: usize,
        block: u32,
        r: i32,
        mut q: [i32; 3],
        ctx: &mut Context,
    ) {
        // shortcut: the list of blocks that stop the walk (ELF `0xf60d690`) is filled at start-up and not read; the
        // walk stops on the noise, where the origin is, which leaves the rocks of BDS that sink through a gravel bed;
        // to revisit with that list.
        for _ in 0..3 {
            let e: [i32; 3] = std::array::from_fn(|_| r + ctx.rng.next_int(2));
            let f = (e[0] + e[1] + e[2]) as f32 * 0.333 + 0.5;
            for dx in -e[0]..=e[0] {
                for dy in -e[1]..=e[1] {
                    for dz in -e[2]..=e[2] {
                        if ((dx * dx + dy * dy + dz * dz) as f32) <= f * f {
                            let at = [q[0] + dx, q[1] + dy, q[2] + dz];
                            ctx.out.push(Attempt {
                                pos: at,
                                block,
                                feature: index as u32,
                                write: Write::Overwrite,
                            });
                            ctx.proxy.put(at, block, false);
                        }
                    }
                }
            }
            q[0] += ctx.rng.next_int(2 * r + 2) - r - 1;
            q[1] -= ctx.rng.next_int(2);
            q[2] += ctx.rng.next_int(2 * r + 2) - r - 1;
        }
    }

    /// `MegaTreeCanopy::placeCanopy` (ELF `0xd2d9880`) on `top`, for a trunk `width` wide.
    fn place_mega_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &MegaCanopy,
        top: [i32; 3],
        width: i32,
        ctx: &mut Context,
    ) {
        let height = draw_range(ctx.rng, canopy.height.0, canopy.height.1);
        let core = canopy.core_width.unwrap_or(width);
        for i in 0..height {
            let r = canopy.core_width.unwrap_or(0) / 2 + canopy.base_radius + height - 1 - i;
            let center = [top[0], top[1] - height + 1 + i, top[2]];
            self.mega_layer(
                index,
                tree,
                center,
                r,
                core,
                canopy.simplify,
                canopy.leaf,
                ctx,
            );
        }
    }

    /// One layer of `MegaTreeCanopy` (ELF `0xd299860`) at `center`: the disc `dx² + dz² ≤ r²`, widened unless
    /// `simplify` by the same disc from the other corners of a `core` wide square.
    #[allow(clippy::too_many_arguments)]
    fn mega_layer(
        &self,
        index: usize,
        tree: &Tree,
        center: [i32; 3],
        r: i32,
        core: i32,
        simplify: bool,
        leaf: u32,
        ctx: &mut Context,
    ) {
        for dx in -r..core + r {
            for dz in -r..core + r {
                let disc = |a: i32, b: i32| a * a + b * b <= r * r;
                let inside = disc(dx, dz)
                    || (!simplify
                        && (disc(dx - 1, dz - 1) || disc(dx, dz - 1) || disc(dx - 1, dz)));
                let q = [center[0] + dx, center[1], center[2] + dz];
                if inside && ctx.proxy.replaceable(q, &tree.may_replace) {
                    ctx.out.push(Attempt {
                        pos: q,
                        block: leaf,
                        feature: index as u32,
                        write: Write::Leaf,
                    });
                    ctx.proxy.put(q, leaf, true);
                }
            }
        }
    }

    /// `AcaciaTreeCanopy::placeCanopy` (ELF `0xd2d0440`).
    fn place_acacia_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &AcaciaCanopy,
        top: [i32; 3],
        ctx: &mut Context,
    ) {
        let mut cells = Vec::new();
        // The upper square: radius `max(size, 1) - 1` when simplified, otherwise `max(size, 2) - 2` and four leaves
        // `max(size, 1) - 1` blocks away.
        let r = if canopy.simplify {
            canopy.size.max(1) - 1
        } else {
            canopy.size.max(2) - 2
        };
        for dx in -r..=r {
            for dz in -r..=r {
                cells.push([top[0] + dx, top[1] + 1, top[2] + dz]);
            }
        }
        if !canopy.simplify {
            let far = canopy.size.max(1) - 1;
            cells.push([top[0] + far, top[1] + 1, top[2]]);
            cells.push([top[0] - far, top[1] + 1, top[2]]);
            cells.push([top[0], top[1] + 1, top[2] + far]);
            cells.push([top[0], top[1] + 1, top[2] - far]);
        }
        let size = canopy.size;
        for dx in -size..=size {
            for dz in -size..=size {
                if dx.abs() != size || dz.abs() != size {
                    cells.push([top[0] + dx, top[1], top[2] + dz]);
                }
            }
        }
        for q in cells {
            if ctx.proxy.replaceable(q, &tree.may_replace) {
                ctx.out.push(Attempt {
                    pos: q,
                    block: canopy.leaf,
                    feature: index as u32,
                    write: Write::Leaf,
                });
                ctx.proxy.put(q, canopy.leaf, true);
            }
        }
    }

    /// `FancyTreeTrunk::place` (ELF `0xd2d4490`), the old branched tree of Java: the height (`base +
    /// nextInt(variance)`, ELF `0xd2d5750`) is cut where the column above the origin is blocked; each layer from
    /// `height - 4` down to `foliage_altitude × height` draws two floats per branch (length, then angle), whatever the
    /// checks of the branch give. Then the foliage of each node, the trunk and the branches.
    fn place_fancy(
        &self,
        index: usize,
        tree: &Tree,
        f: &FancyTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut h = f.base
            + if f.variance > 0 {
                ctx.rng.next_int(f.variance)
            } else {
                0
            };
        if !(MIN_Y < p[1] && p[1] + h < MAX_Y)
            || !ctx
                .proxy
                .grows_on([p[0], p[1] - 1, p[2]], &tree.may_grow_on)
        {
            return false;
        }
        let passable = |proxy: &Proxy, q: [i32; 3]| {
            proxy.passable(q, &tree.may_replace, &tree.may_grow_through)
        };
        if let Some(blocked) = (0..h).find(|&i| !passable(ctx.proxy, [p[0], p[1] + i, p[2]])) {
            if blocked <= f.base {
                return false;
            }
            h = blocked;
        }
        let hf = h as f32;
        let trunk_height = ((f.scale * hf) as i32).min(h - 1);
        let ratio = f.density * hf / (f.variance + 1) as f32;
        let branches = ((ratio * ratio + 1.382) as i32).max(1);
        let leaf_distance = (f.variance + 1) / 3;
        let top = p[1] + trunk_height;
        // Foliage nodes and the height where their branch leaves the trunk.
        let mut nodes = vec![([p[0], p[1] + h - leaf_distance, p[2]], top)];
        let half = hf * 0.5;
        for k in (0..=h - leaf_distance).rev() {
            if f.foliage_altitude * hf > k as f32 {
                continue;
            }
            let off = half - k as f32;
            let size = if off == 0.0 {
                half
            } else if off.abs() < half {
                (half * half - off * off).sqrt()
            } else {
                0.0
            } * 0.5;
            for _ in 0..branches {
                let length = ctx.rng.next_float();
                let angle = ctx.rng.next_float();
                let angle = (angle + angle) * std::f32::consts::PI * 10_430.378;
                let length = (length + 0.328) * f.width_scale * size;
                let bx = (sin_table(angle as i32) * length + 0.5) as i32 + p[0];
                let bz = (length * sin_table((angle + 16_384.0) as i32) + 0.5) as i32 + p[2];
                let by = p[1] + k - 1;
                if (0..=leaf_distance).any(|i| !passable(ctx.proxy, [bx, by + i, bz])) {
                    continue;
                }
                let (ddx, ddz) = (p[0] - bx, p[2] - bz);
                let reach = (((ddx * ddx + ddz * ddz) as f64).sqrt() as i32) as f32;
                let base = by as f32 - reach * f.slope;
                let base = if top as f32 > base { base as i32 } else { top };
                let start = [p[0], base, p[2]];
                if line(start, [bx, by, bz]).any(|q| !passable(ctx.proxy, q)) {
                    continue;
                }
                nodes.push(([bx, by, bz], base));
            }
        }
        let push = |ctx: &mut Context, pos: [i32; 3], block: u32, write: Write| {
            ctx.out.push(Attempt {
                pos,
                block,
                feature: index as u32,
                write,
            });
            ctx.proxy.put(pos, block, true);
        };
        if let Some(Canopy::Fancy {
            height,
            radius,
            leaf,
        }) = &tree.canopy
        {
            for (node, _) in &nodes {
                for i in 0..*height {
                    let r = if i == 0 {
                        radius - 1
                    } else {
                        radius - i32::from(i == height - 1)
                    };
                    let rr = (r * r) as f32;
                    for dx in -r..=r {
                        for dz in -r..=r {
                            let (ax, az) = (dx.abs() as f32 + 0.5, dz.abs() as f32 + 0.5);
                            let q = [node[0] + dx, node[1] + i, node[2] + dz];
                            if az * az + ax * ax <= rr
                                && ctx.proxy.replaceable(q, &tree.may_replace)
                            {
                                push(ctx, q, *leaf, Write::Leaf);
                            }
                        }
                    }
                }
            }
        }
        for i in 0..f.width {
            for j in 0..f.width {
                for y in p[1]..=top {
                    push(ctx, [p[0] + i, y, p[2] + j], f.logs[0], Write::Log);
                }
            }
        }
        // Branches above `min_altitude × height`; a log lies along the axis where it moved most from the trunk.
        for (node, base) in &nodes {
            let start = [p[0], *base, p[2]];
            if start == *node || ((base - p[1]) as f32) < f.min_altitude * hf {
                continue;
            }
            for q in line(start, *node) {
                let (ox, oz) = ((q[0] - start[0]).abs(), (q[2] - start[2]).abs());
                let log = match (ox, oz) {
                    (0, 0) => f.logs[0],
                    _ if ox < oz => f.logs[2],
                    _ => f.logs[1],
                };
                push(ctx, q, log, Write::Log);
            }
        }
        ctx.out.push(Attempt {
            pos: [p[0], p[1] - 1, p[2]],
            block: tree.base,
            feature: index as u32,
            write: Write::Base,
        });
        true
    }

    /// `trunk_decoration` beside the log at `q` (ELF `0xd399270`): for x − 1, x + 1, z − 1 and z + 1, the chance
    /// (no draw at 100 or more), then the block where the side is air. Leaves placed later cover it, as on BDS where
    /// the vines of an oak stay only below its canopy.
    ///
    /// `extra` blocks hang below the steps: 1 for a canopy, whose free vines are five blocks long on BDS 1.26.70.3
    /// with `num_steps` 4 (125 of 132 in a swamp, 168 of 199 in a jungle) where the 1.26.52.3 code (ELF `0xd299070`)
    /// places four; 0 for a trunk, whose vines (`num_steps` 1) hang one block (710 free jungle vines of one block
    /// against 318 of two).
    fn decorate(
        &self,
        index: usize,
        d: &Decoration,
        q: [i32; 3],
        sides: [bool; 4],
        extra: i32,
        ctx: &mut Context,
    ) {
        const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        if let DecorationChance::Ratio(_, 0) = d.chance {
            return;
        }
        for (side, (dx, dz)) in SIDES.iter().enumerate() {
            if !sides[side] {
                continue;
            }
            let passes = match d.chance {
                DecorationChance::Percent(p) => {
                    p >= 100.0 || (p > 0.0 && ctx.rng.next_float() * 100.0 < p)
                }
                DecorationChance::Ratio(num, den) => num == den || ctx.rng.next_u32() % den < num,
            };
            let mut at = [q[0] + dx, q[1], q[2] + dz];
            if !passes || !ctx.proxy.air(at) {
                continue;
            }
            let (min, max) = d.steps;
            let mut steps = min;
            if max != min && min <= max {
                steps += ctx.rng.next_int(max - min + 1);
            }
            steps += extra;
            while steps > 0 {
                ctx.out.push(Attempt {
                    pos: at,
                    block: d.states[side],
                    feature: index as u32,
                    write: Write::Beside,
                });
                ctx.proxy.put(at, d.states[side], false);
                at[1] -= 1;
                if !ctx.proxy.air(at) {
                    break;
                }
                steps -= 1;
            }
        }
    }

    /// `SimpleTreeCanopy::place` (ELF `0xd2dd1b0`), the canopy of a simple trunk whose top log is under `top`: layers
    /// from `top + min` to `top + max`, of radius `min_width + trunc(max × rise / run) − trunc(dy × rise / run)`; a
    /// corner draws its variation chance of its layer and is left out when `nextInt(den) < num` (always when
    /// `num == den`, without a draw). The canopy decoration then hangs its block beside the leaves, layer by layer
    /// from the lowest.
    fn place_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &Canopy,
        top: [i32; 3],
        ctx: &mut Context,
    ) {
        let leaf_at = |ctx: &mut Context, q: [i32; 3], leaf: u32| {
            ctx.out.push(Attempt {
                pos: q,
                block: leaf,
                feature: index as u32,
                write: Write::Leaf,
            });
            ctx.proxy.put(q, leaf, true);
        };
        // A square ring of radius `r` without its corners (all of it when `r` is 0).
        let ring = |r: i32| {
            (-r..=r).flat_map(move |dx| {
                (-r..=r)
                    .filter(move |dz| r == 0 || dx.abs() != r || dz.abs() != r)
                    .map(move |dz| (dx, dz))
            })
        };
        let (min, max, variation, leaf, min_width, slope, decoration) = match canopy {
            Canopy::Simple {
                min,
                max,
                variation,
                leaf,
                min_width,
                slope,
                decoration,
            } => (min, max, variation, leaf, min_width, slope, decoration),
            Canopy::Pine {
                min,
                max,
                base_radius,
                leaf,
            } => {
                let height = draw_range(ctx.rng, *min, *max);
                let max_radius = base_radius + ctx.rng.next_int(height + 1);
                let mut r = 0;
                for dy in (1 - height..=1).rev() {
                    for (dx, dz) in ring(r) {
                        let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                        if ctx.proxy.replaceable(q, &tree.may_replace) {
                            leaf_at(ctx, q, *leaf);
                        }
                    }
                    let grown = if r >= max_radius { r } else { r + 1 };
                    r = if r >= 1 && dy == 2 - height {
                        r - 1
                    } else {
                        grown
                    };
                }
                return;
            }
            Canopy::Spruce {
                lower,
                upper,
                radius,
                leaf,
            } => {
                // The foot: down from the top to the first block standing on one of `may_grow_on`.
                let mut foot = top[1];
                while !ctx
                    .proxy
                    .grows_on([top[0], foot - 1, top[2]], &tree.may_grow_on)
                {
                    if foot <= MIN_Y {
                        return;
                    }
                    foot -= 1;
                }
                let lower = draw_range(ctx.rng, lower.0, lower.1);
                let upper = draw_range(ctx.rng, upper.0, upper.1);
                let max_radius = draw_range(ctx.rng, radius.0, radius.1);
                // The first radius and cap come from the width of the `max_radius` range (`nextInt(2)` and 1 for the
                // spruce, like Java).
                let mut r = ctx.rng.next_int(radius.1 - radius.0);
                let mut cap = radius.1 - radius.0 - 1;
                let mut floor = 0;
                for y in (foot + lower..=top[1] + upper).rev() {
                    for (dx, dz) in ring(r) {
                        let q = [top[0] + dx, y, top[2] + dz];
                        if ctx.proxy.takes_leaf(q) {
                            leaf_at(ctx, q, *leaf);
                        }
                    }
                    if r >= cap {
                        r = floor;
                        floor = 1;
                        cap = (cap + 1).min(max_radius);
                    } else {
                        r += 1;
                    }
                }
                return;
            }
            Canopy::Fancy { .. }
            | Canopy::Acacia(_)
            | Canopy::Mega(_)
            | Canopy::MegaPine { .. } => {
                unreachable!("fancy, acacia and mega canopies go with their own trunks")
            }
        };
        // The slope is an integer `+0x18` and a float `+0x14` of `SimpleTreeCanopy`, 1 and 0.5 on a birch of BDS (rise 1,
        // run 2) and 1 and 1 on the jungle bush (rise 1, run 1): read as the rise and the inverse of the run, the
        // other reading giving the same values while every rise of the pack is 1.
        let (rise, run) = (slope.0, 1.0 / slope.1 as f32);
        let radius = |dy: i32| {
            *min_width + ((*max * rise) as f32 * run) as i32 - ((rise * dy) as f32 * run) as i32
        };
        for dy in *min..=*max {
            let r = radius(dy);
            let (num, den) = variation[(dy - min) as usize];
            for dx in -r..=r {
                for dz in -r..=r {
                    let corner = dx.abs() == r && dz.abs() == r && den != 0;
                    if corner && (num == den || ctx.rng.next_u32() % den < num) {
                        continue;
                    }
                    let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                    if ctx.proxy.takes_leaf(q) {
                        leaf_at(ctx, q, *leaf);
                    }
                }
            }
        }
        // `canopy_decoration`: from the lowest layer up, beside each leaf of this canopy's block.
        let Some(d) = decoration else {
            return;
        };
        let name = state::name(*leaf);
        for dy in *min..=*max {
            let r = *min_width + (((*max - dy) * rise) as f32 * run) as i32;
            for dx in -r..=r {
                for dz in -r..=r {
                    let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                    if ctx
                        .proxy
                        .placed
                        .get(&q)
                        .is_some_and(|b| state::name(b.block) == name)
                    {
                        self.decorate(index, d, q, [true; 4], 1, ctx);
                    }
                }
            }
        }
    }
}
