//! Layout of the Nether fortress, lava lakes and lavafalls as plain functions: no engine calls, so
//! everything here is tested offline (`cargo test`). `lib.rs` turns the results into blocks.
//!
//! Worldgen must be the same on the server and on every client, so there are no floats beyond
//! `sqrt` (exact by IEEE) and everything random comes from the seed the engine hands over.

use std::collections::VecDeque;
use weft_sdk::noise::fixed::{fbm, perlin2, seed32};

pub type P = [i32; 3];

/// What a layout puts, by kind; `lib.rs` maps each to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mat {
    Air,
    Brick,
    Cracked,
    Chiseled,
    Magma,
    Lava,
    Spawner,
}

/// A box of one kind, both corners included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Op {
    pub from: P,
    pub to: P,
    pub mat: Mat,
}

impl Op {
    fn new(a: P, b: P, mat: Mat) -> Op {
        Op {
            from: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            to: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
            mat,
        }
    }
}

// ---- the fortress ---------------------------------------------------------------------------

/// Height of every walkway. The floor of the Nether tops out at y 70 and its ceiling is never lower
/// than y 86, so a deck at 72 clears every hill and the tallest tower (DECK + 12) fits under it.
pub const DECK: i32 = 72;
/// Nothing of a fortress is further than this from its start, sideways.
pub const BOUND: i32 = 100;
/// Pillars never go lower than this (bedrock is at 0, the lava floor up to 5).
pub const FLOOR_MIN: i32 = 6;
/// The highest block of any fortress.
pub const TOP: i32 = DECK + 12;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..n
    pub fn below(&mut self, n: u32) -> u32 {
        (((self.next() >> 32) * n as u64) >> 32) as u32
    }
    pub fn pct(&mut self, p: u32) -> bool {
        self.below(100) < p
    }
}

/// Local axes of a piece: `u` runs along `dir` (0 +x, 1 +z, 2 -x, 3 -z), `v` to its left.
#[derive(Clone, Copy)]
struct Frame {
    x: i32,
    z: i32,
    dir: u8,
}

impl Frame {
    fn at(&self, u: i32, v: i32) -> (i32, i32) {
        match self.dir {
            0 => (self.x + u, self.z + v),
            1 => (self.x - v, self.z + u),
            2 => (self.x - u, self.z - v),
            _ => (self.x + v, self.z - u),
        }
    }
}

#[cfg(test)]
const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 13 x 13, walls, battlements, a balcony reached by steps. The first piece is always one.
    Tower,
    /// 5 x 5 open crossing where bridges meet.
    Node,
    /// 9 x 9 closed room.
    Room,
    /// a room with a pit of lava in the middle.
    LavaRoom,
    /// a room with the spawner on a plinth.
    Throne,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: Kind,
    pub x: i32,
    pub z: i32,
    /// half size: the piece covers x - h ..= x + h and the same in z
    pub h: i32,
    /// which sides a bridge leaves by
    pub open: [bool; 4],
}

#[derive(Clone, Debug)]
pub struct Bridge {
    /// the centre of its first cell
    pub x: i32,
    pub z: i32,
    pub dir: u8,
    pub len: i32,
    pub roofed: bool,
    /// something stands at the other end
    pub joined: bool,
}

/// A pillar: its top is the layer under the bracket; it goes down to the ground at `x`, `z`.
#[derive(Clone, Copy, Debug)]
pub struct Pier {
    pub x: i32,
    pub z: i32,
    pub top: i32,
    pub hx: i32,
    pub hz: i32,
}

/// A pier of this shape down to `ground` (the top block of the ground under it): a bracket the
/// width of what it carries, then a 3 x 3 shaft that goes a block into the ground.
pub fn pier_ops(p: &Pier, ground: i32) -> Vec<Op> {
    let bottom = ground.max(FLOOR_MIN) - 1;
    let mut v = vec![Op::new([p.x - p.hx, p.top - 1, p.z - p.hz], [p.x + p.hx, p.top, p.z + p.hz], Mat::Brick)];
    if bottom <= p.top - 2 {
        v.push(Op::new([p.x - 1, bottom, p.z - 1], [p.x + 1, p.top - 2, p.z + 1], Mat::Brick));
    }
    v
}

#[allow(dead_code)]
pub struct Layout {
    /// in order: clear what is in the way, then walls and floors, then doors, windows and details
    pub ops: Vec<Op>,
    pub piers: Vec<Pier>,
    pub pieces: Vec<Piece>,
    pub bridges: Vec<Bridge>,
}

const CLEAR: u8 = 0;
const SOLID: u8 = 1;
const DETAIL: u8 = 2;

#[derive(Default)]
struct Out {
    clear: Vec<Op>,
    solid: Vec<Op>,
    detail: Vec<Op>,
    piers: Vec<Pier>,
}

impl Out {
    #[allow(clippy::too_many_arguments)]
    fn bx(&mut self, layer: u8, f: Frame, u0: i32, u1: i32, v0: i32, v1: i32, y0: i32, y1: i32, mat: Mat) {
        let (ax, az) = f.at(u0, v0);
        let (bx, bz) = f.at(u1, v1);
        let op = Op::new([ax, y0, az], [bx, y1, bz], mat);
        match layer {
            CLEAR => self.clear.push(op),
            SOLID => self.solid.push(op),
            _ => self.detail.push(op),
        }
    }
}

/// Which ground cells are taken, so pieces and bridges keep a block apart.
struct Grid {
    taken: Vec<bool>,
}

/// Free ground kept around every bridge and piece, so the arms of a fortress do not crowd.
const GAP: i32 = 4;
const SPAN: i32 = BOUND + 1;
const W: i32 = 2 * SPAN + 1;

impl Grid {
    fn new() -> Grid {
        Grid { taken: vec![false; (W * W) as usize] }
    }
    fn idx(x: i32, z: i32) -> Option<usize> {
        (x.abs() <= BOUND && z.abs() <= BOUND).then(|| ((z + SPAN) * W + x + SPAN) as usize)
    }
    fn free(&self, x0: i32, x1: i32, z0: i32, z1: i32) -> bool {
        for z in z0..=z1 {
            for x in x0..=x1 {
                match Grid::idx(x, z) {
                    Some(i) if !self.taken[i] => {}
                    _ => return false,
                }
            }
        }
        true
    }
    fn mark(&mut self, blocked: &dyn Fn(i32, i32) -> bool) {
        for z in -BOUND..=BOUND {
            for x in -BOUND..=BOUND {
                if blocked(x, z) {
                    if let Some(i) = Grid::idx(x, z) {
                        self.taken[i] = true;
                    }
                }
            }
        }
    }
    fn claim(&mut self, x0: i32, x1: i32, z0: i32, z1: i32) {
        for z in z0..=z1 {
            for x in x0..=x1 {
                if let Some(i) = Grid::idx(x, z) {
                    self.taken[i] = true;
                }
            }
        }
    }
}

fn rect(f: Frame, u0: i32, u1: i32, v0: i32, v1: i32) -> (i32, i32, i32, i32) {
    let (ax, az) = f.at(u0, v0);
    let (bx, bz) = f.at(u1, v1);
    (ax.min(bx), ax.max(bx), az.min(bz), az.max(bz))
}

fn pick(rng: &mut Rng, pieces: usize, throne: bool) -> Option<Kind> {
    let r = rng.below(100);
    let kind = match r {
        0..=39 => Some(Kind::Node),
        40..=53 => Some(Kind::Room),
        54..=63 => Some(Kind::Tower),
        64..=69 => Some(Kind::LavaRoom),
        70..=76 => Some(if !throne && pieces >= 5 { Kind::Throne } else { Kind::Node }),
        77..=88 => None,
        _ => Some(Kind::Node),
    };
    // early on, keep it growing
    if kind.is_none() && pieces < 10 { Some(Kind::Node) } else { kind }
}

fn half(kind: Kind) -> i32 {
    match kind {
        Kind::Tower => 6,
        Kind::Node => 2,
        _ => 4,
    }
}

/// A whole fortress around (0, 0) at height `DECK`. Pieces and bridges are grown from a tower, one
/// bridge at a time, on a plain grid that keeps them apart; everything stays within `BOUND`.
#[allow(dead_code)]
pub fn fortress(seed: u64) -> Layout {
    fortress_avoiding(seed, &|_, _| false)
}

/// The same, but never on ground for which `blocked(x, z)` is true (coordinates relative to the
/// start): it grows around mountains and pillars. Empty (no pieces) if even the first tower will not fit.
pub fn fortress_avoiding(seed: u64, blocked: &dyn Fn(i32, i32) -> bool) -> Layout {
    let mut rng = Rng::new(seed);
    let mut grid = Grid::new();
    grid.mark(blocked);
    if !grid.free(-6 - GAP, 6 + GAP, -6 - GAP, 6 + GAP) {
        return Layout { ops: Vec::new(), piers: Vec::new(), pieces: Vec::new(), bridges: Vec::new() };
    }
    let mut pieces = vec![Piece { kind: Kind::Tower, x: 0, z: 0, h: 6, open: [false; 4] }];
    let mut bridges: Vec<Bridge> = Vec::new();
    grid.claim(-6, 6, -6, 6);
    let mut queue: VecDeque<(usize, u8)> = (0..4u8).map(|d| (0usize, d)).collect();
    let mut throne = false;
    // each fortress has its own size: from a small outpost to a sprawl of 30 pieces
    let cap = 10 + rng.below(21) as usize;

    while let Some((pi, d)) = queue.pop_front() {
        if pieces.len() >= cap {
            break;
        }
        if pieces.len() >= 9 && rng.pct(25) {
            continue;
        }
        let p = pieces[pi].clone();
        let f0 = Frame { x: p.x, z: p.z, dir: d };
        for _attempt in 0..4 {
            // long straight runs, as in the real thing: often two bridges' worth before anything else
            let mut len = 10 + rng.below(21) as i32;
            if rng.pct(45) {
                len += 12 + rng.below(18) as i32;
            }
            let kind = pick(&mut rng, pieces.len(), throne);
            // the bridge, with open air on both sides so the arms spread out
            let (x0, x1, z0, z1) = rect(f0, p.h + 1, p.h + len, -GAP - 2, GAP + 2);
            if !grid.free(x0, x1, z0, z1) {
                continue;
            }
            let roofed = rng.pct(35);
            let (bx, bz) = f0.at(p.h + 1, 0);
            match kind {
                None => {
                    let (a0, a1, b0, b1) = rect(f0, p.h + 1, p.h + len, -2, 2);
                    grid.claim(a0, a1, b0, b1);
                    bridges.push(Bridge { x: bx, z: bz, dir: d, len, roofed, joined: false });
                    pieces[pi].open[d as usize] = true;
                    break;
                }
                Some(kind) => {
                    let hc = half(kind);
                    let (cx, cz) = f0.at(p.h + len + 1 + hc, 0);
                    let cf = Frame { x: cx, z: cz, dir: 0 };
                    let (c0, c1, e0, e1) = rect(cf, -hc - GAP, hc + GAP, -hc - GAP, hc + GAP);
                    if !grid.free(c0, c1, e0, e1) {
                        continue;
                    }
                    let (a0, a1, b0, b1) = rect(f0, p.h + 1, p.h + len, -2, 2);
                    grid.claim(a0, a1, b0, b1);
                    grid.claim(cx - hc, cx + hc, cz - hc, cz + hc);
                    bridges.push(Bridge { x: bx, z: bz, dir: d, len, roofed, joined: true });
                    pieces[pi].open[d as usize] = true;
                    let mut open = [false; 4];
                    open[((d + 2) % 4) as usize] = true;
                    pieces.push(Piece { kind, x: cx, z: cz, h: hc, open });
                    let ci = pieces.len() - 1;
                    throne |= kind == Kind::Throne;
                    let more = match kind {
                        Kind::Node => 90,
                        Kind::Tower => 80,
                        _ => 50,
                    };
                    for nd in 0..4u8 {
                        if nd != (d + 2) % 4 && rng.pct(more) {
                            queue.push_back((ci, nd));
                        }
                    }
                    break;
                }
            }
        }
    }
    // the fortress has its spawner room
    if !throne {
        if let Some(r) = pieces.iter_mut().rev().find(|p| p.kind == Kind::Room) {
            r.kind = Kind::Throne;
        }
    }

    let mut out = Out::default();
    for p in &pieces {
        match p.kind {
            Kind::Tower => tower(&mut out, p, &mut rng),
            Kind::Node => node(&mut out, p, &mut rng),
            _ => room(&mut out, p, &mut rng),
        }
    }
    for b in &bridges {
        bridge(&mut out, b, &mut rng);
    }
    let mut ops = out.clear;
    ops.extend(out.solid);
    ops.extend(out.detail);
    Layout { ops, piers: out.piers, pieces, bridges }
}

fn sprinkle(o: &mut Out, rng: &mut Rng, f: Frame, h: i32, n: u32) {
    for _ in 0..n {
        let (u, v) = (rng.below(2 * h as u32 + 1) as i32 - h, rng.below(2 * h as u32 + 1) as i32 - h);
        o.bx(DETAIL, f, u, u, v, v, DECK, DECK, Mat::Cracked);
    }
}

fn node(o: &mut Out, p: &Piece, rng: &mut Rng) {
    let f = Frame { x: p.x, z: p.z, dir: 0 };
    o.bx(CLEAR, f, -2, 2, -2, 2, DECK + 1, DECK + 5, Mat::Air);
    o.bx(SOLID, f, -2, 2, -2, 2, DECK, DECK, Mat::Brick);
    o.bx(SOLID, f, -1, 1, -1, 1, DECK - 1, DECK - 1, Mat::Brick);
    for su in [-2, 2] {
        for sv in [-2, 2] {
            o.bx(SOLID, f, su, su, sv, sv, DECK + 1, DECK + 3, Mat::Brick);
            o.bx(SOLID, f, su, su, sv, sv, DECK + 4, DECK + 4, Mat::Chiseled);
        }
    }
    for d in 0..4u8 {
        if !p.open[d as usize] {
            let fd = Frame { x: p.x, z: p.z, dir: d };
            o.bx(SOLID, fd, 2, 2, -1, 1, DECK + 1, DECK + 1, Mat::Brick);
        }
    }
    sprinkle(o, rng, f, 2, 2);
    o.piers.push(Pier { x: p.x, z: p.z, top: DECK - 2, hx: 2, hz: 2 });
}

fn doors_and_windows(o: &mut Out, p: &Piece, door_h: i32, win: (i32, i32)) {
    for d in 0..4u8 {
        let fd = Frame { x: p.x, z: p.z, dir: d };
        if p.open[d as usize] {
            o.bx(DETAIL, fd, p.h, p.h, -1, 1, DECK + 1, DECK + door_h, Mat::Air);
        } else {
            for v in [-(p.h / 2), p.h / 2] {
                o.bx(DETAIL, fd, p.h, p.h, v, v, win.0, win.1, Mat::Air);
            }
        }
    }
}

fn tower(o: &mut Out, p: &Piece, rng: &mut Rng) {
    let f = Frame { x: p.x, z: p.z, dir: 0 };
    let h = p.h;
    o.bx(CLEAR, f, -h, h, -h, h, DECK + 1, DECK + 14, Mat::Air);
    o.bx(SOLID, f, -h, h, -h, h, DECK - 1, DECK, Mat::Brick);
    o.bx(SOLID, f, -h, -h, -h, h, DECK + 1, DECK + 11, Mat::Brick);
    o.bx(SOLID, f, h, h, -h, h, DECK + 1, DECK + 11, Mat::Brick);
    o.bx(SOLID, f, -h + 1, h - 1, -h, -h, DECK + 1, DECK + 11, Mat::Brick);
    o.bx(SOLID, f, -h + 1, h - 1, h, h, DECK + 1, DECK + 11, Mat::Brick);
    for i in (-h..=h).step_by(2) {
        for (u, v) in [(i, -h), (i, h), (-h, i), (h, i)] {
            o.bx(SOLID, f, u, u, v, v, DECK + 12, DECK + 12, Mat::Chiseled);
        }
    }
    // a balcony all round, two wide, reached by steps along one wall
    o.bx(SOLID, f, -5, 5, -5, -4, DECK + 6, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, -5, 5, 4, 5, DECK + 6, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, -5, -4, -3, 3, DECK + 6, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, 4, 5, -3, 3, DECK + 6, DECK + 6, Mat::Brick);
    for k in 0..6 {
        o.bx(SOLID, f, -5 + k, -5 + k, -3, -2, DECK + 1, DECK + 1 + k, Mat::Brick);
    }
    doors_and_windows(o, p, 4, (DECK + 7, DECK + 9));
    sprinkle(o, rng, f, 5, 8);
    for (u, v) in [(-4, -4), (-4, 0), (-4, 4), (0, -4), (0, 0), (0, 4), (4, -4), (4, 0), (4, 4)] {
        let (x, z) = f.at(u, v);
        o.piers.push(Pier { x, z, top: DECK - 2, hx: 2, hz: 2 });
    }
}

fn room(o: &mut Out, p: &Piece, rng: &mut Rng) {
    let f = Frame { x: p.x, z: p.z, dir: 0 };
    let h = p.h;
    o.bx(CLEAR, f, -h, h, -h, h, DECK + 1, DECK + 8, Mat::Air);
    o.bx(SOLID, f, -h, h, -h, h, DECK - 1, DECK, Mat::Brick);
    o.bx(SOLID, f, -h, -h, -h, h, DECK + 1, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, h, h, -h, h, DECK + 1, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, -h + 1, h - 1, -h, -h, DECK + 1, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, -h + 1, h - 1, h, h, DECK + 1, DECK + 6, Mat::Brick);
    o.bx(SOLID, f, -h, h, -h, h, DECK + 7, DECK + 7, Mat::Brick);
    match p.kind {
        Kind::LavaRoom => o.bx(DETAIL, f, -1, 1, -1, 1, DECK, DECK, Mat::Lava),
        Kind::Throne => {
            o.bx(SOLID, f, -1, 1, -1, 1, DECK + 1, DECK + 1, Mat::Chiseled);
            for (u, v) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
                o.bx(SOLID, f, u, u, v, v, DECK + 2, DECK + 3, Mat::Brick);
            }
            o.bx(DETAIL, f, 0, 0, 0, 0, DECK + 2, DECK + 2, Mat::Spawner);
        }
        _ => {}
    }
    doors_and_windows(o, p, 4, (DECK + 3, DECK + 4));
    sprinkle(o, rng, f, 3, 4);
    for (u, v) in [(-3, -3), (-3, 3), (3, -3), (3, 3)] {
        let (x, z) = f.at(u, v);
        o.piers.push(Pier { x, z, top: DECK - 2, hx: 2, hz: 2 });
    }
}

fn bridge(o: &mut Out, b: &Bridge, rng: &mut Rng) {
    let f = Frame { x: b.x, z: b.z, dir: b.dir };
    let n = b.len - 1;
    o.bx(CLEAR, f, 0, n, -2, 2, DECK + 1, DECK + 6, Mat::Air);
    o.bx(SOLID, f, 0, n, -2, 2, DECK, DECK, Mat::Brick);
    o.bx(SOLID, f, 0, n, -1, 1, DECK - 1, DECK - 1, Mat::Brick);
    if b.roofed {
        for v in [-2, 2] {
            o.bx(SOLID, f, 0, n, v, v, DECK + 1, DECK + 4, Mat::Brick);
        }
        o.bx(SOLID, f, 0, n, -2, 2, DECK + 5, DECK + 5, Mat::Brick);
        let mut u = 2;
        while u < n - 1 {
            for v in [-2, 2] {
                o.bx(DETAIL, f, u, u, v, v, DECK + 2, DECK + 3, Mat::Air);
            }
            u += 4;
        }
    } else {
        for v in [-2, 2] {
            o.bx(SOLID, f, 0, n, v, v, DECK + 1, DECK + 1, Mat::Brick);
            let mut u = 1;
            while u <= n {
                o.bx(SOLID, f, u, u, v, v, DECK + 2, DECK + 2, Mat::Brick);
                u += 3;
            }
        }
    }
    if !b.joined {
        // a bridge that just ends: a rail across and a post at each corner
        o.bx(SOLID, f, n, n, -2, 2, DECK + 1, DECK + 1, Mat::Brick);
        for v in [-2, 2] {
            o.bx(SOLID, f, n, n, v, v, DECK + 2, DECK + 3, Mat::Chiseled);
        }
    }
    for _ in 0..(b.len / 4) {
        let (u, v) = (rng.below(b.len as u32) as i32, rng.below(5) as i32 - 2);
        o.bx(DETAIL, f, u, u, v, v, DECK, DECK, Mat::Cracked);
    }
    let (hx, hz) = if b.dir % 2 == 0 { (1, 2) } else { (2, 1) };
    let mut piers = Vec::new();
    let mut u = 4;
    while u <= b.len - 3 {
        piers.push(u);
        u += 9;
    }
    if piers.is_empty() {
        piers.push(b.len / 2);
    }
    for u in piers {
        let (x, z) = f.at(u, 0);
        o.piers.push(Pier { x, z, top: DECK - 2, hx, hz });
    }
}

// ---- the lava sea of the Nether Wastes ------------------------------------------------------

/// How deep the lava lies over the floor of the Nether Wastes.
pub const LAVA_DEPTH: i32 = 16;
/// The lava never reaches higher than this, so it stays well under the fortress walkways (y 72).
/// Only the highest hilltops (floor above 52) get less than the full depth, and none above 67.
pub const LAVA_TOP: i32 = DECK - 4;

/// The lava over the floor of a column whose top ground block is at `height`: from the block above
/// the floor, `LAVA_DEPTH` blocks up, no higher than `LAVA_TOP`. `None` where the floor is too high.
pub fn lava_column(height: i32) -> Option<(i32, i32)> {
    let (lo, hi) = (height + 1, (height + LAVA_DEPTH).min(LAVA_TOP));
    (lo <= hi).then_some((lo, hi))
}

/// The top of the lava over a floor at `height`, if any lava lies there.
pub fn lava_top(height: i32) -> Option<i32> {
    lava_column(height).map(|(_, hi)| hi)
}

/// The part of that inside the cube whose lowest block is at `cube_y`, in the cube's own 0..16.
pub fn lava_in_cube(height: i32, cube_y: i32) -> Option<(usize, usize)> {
    let (lo, hi) = lava_column(height)?;
    let (lo, hi) = (lo.max(cube_y), hi.min(cube_y + 15));
    (lo <= hi).then(|| ((lo - cube_y) as usize, (hi - cube_y) as usize))
}

// ---- the high ceiling ------------------------------------------------------------------------
//
// Your generator makes a roof whose underside is at y 86 to 113 and tops it with bedrock at y 127,
// and above that (if asked) it makes solid rock. So: the dimension is made taller, the old roof is
// cut away, the space above it is emptied, and a new roof is built far higher by the rules below.
// What the old generator really does in those places was measured by running it, not guessed.

/// The Nether is cubes `0..=TOP_CUBE` tall, 16 blocks each. 20 gives blocks 0 to 335 (it was 127).
/// The roof's height is `ROOF_BASE`, below; what is above it is solid rock up to `TOP_Y`.
pub const TOP_CUBE: i32 = 20;
/// The highest block, a layer of bedrock.
pub const TOP_Y: i32 = TOP_CUBE * 16 + 15;
/// Where the nether mod's own roof ends: its bedrock layer is here.
pub const OLD_TOP: i32 = 127;
/// Its roof is never lower than this (the generator clamps it at 86).
pub const OLD_ROOF_MIN: i32 = 86;
/// How far the new roof's underside wanders either way, in blocks.
pub const ROOF_WOBBLE: i32 = 24;
/// The new roof's underside is this high on average. From there up to the bedrock cap at `TOP_Y` it
/// is solid netherrack: with the defaults 111 to 159 blocks of it. Lower this for a lower, thicker
/// roof, raise it for a higher, thinner one (at least 24 blocks must remain under `TOP_Y`).
pub const ROOF_BASE: i32 = 200;

// the roof must stay clear above the old one and under the top, whatever the constants above are
const _: () = assert!(ROOF_BASE - ROOF_WOBBLE > OLD_TOP + 8);
const _: () = assert!(TOP_Y - (ROOF_BASE + ROOF_WOBBLE) >= 23);

/// The lowest block of the new roof in column (`x`, `z`): `ROOF_BASE` give or take `ROOF_WOBBLE`, in
/// slow swells about 110 blocks across. Everything from there up to `TOP_Y` is rock.
pub fn roof_bottom(seed: u64, x: i32, z: i32) -> i32 {
    let n = fbm(seed32(seed, 0x7001), x << 4, z << 4, 110 * 16, 3) as i64;
    ROOF_BASE + (n * ROOF_WOBBLE as i64 / 1500).clamp(-ROOF_WOBBLE as i64, ROOF_WOBBLE as i64) as i32
}

/// The lowest block of the old roof of a column, given whether each block is solid: the roof is
/// whatever solid hangs from the top, down to the first gap. Never lower than `OLD_ROOF_MIN`.
pub fn old_roof_bottom(solid: &dyn Fn(i32) -> bool) -> i32 {
    let mut y = OLD_TOP;
    while y >= OLD_ROOF_MIN && solid(y) {
        y -= 1;
    }
    y + 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Keep,
    Air,
    Rock,
    Bedrock,
}

/// What block `y` of a column becomes. `old_bottom` is where its old roof began.
pub fn raise_cell(y: i32, roof_bottom: i32, old_bottom: i32) -> Cell {
    if y > OLD_TOP {
        if y < roof_bottom {
            Cell::Air
        } else if y == TOP_Y {
            Cell::Bedrock
        } else {
            Cell::Rock
        }
    } else if y >= old_bottom {
        Cell::Air
    } else {
        Cell::Keep
    }
}

/// Block states the roof work needs.
#[derive(Clone, Copy)]
pub struct Ids {
    pub lava: u32,
    pub rock: u32,
    pub bedrock: u32,
}

/// The blocks of the cube whose lowest corner is `o` that the roof work changes, as (index in the
/// cube's 4096, new state). `read` gives the state at a world position as the generator and the
/// features left it.
///
/// Lava is never touched: a lavafall runs up through the old roof and into the new one, and the
/// generator's rock above y 127 is the only thing it can have replaced. Where the whole stretch of
/// a column in this cube is one thing, a single block says whether the lavafall is there.
pub fn raise_cube(seed: u64, o: [i32; 3], read: &dyn Fn(i32, i32, i32) -> u32, ids: Ids) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    if o[1] + 15 < OLD_ROOF_MIN {
        return out;
    }
    for z in 0..16 {
        for x in 0..16 {
            let (wx, wz) = (o[0] + x, o[2] + z);
            let rb = roof_bottom(seed, wx, wz);
            let high = o[1] > OLD_TOP;
            let old = if high {
                OLD_TOP + 1
            } else {
                old_roof_bottom(&|y| {
                    let s = read(wx, y, wz);
                    s != 0 && s != ids.lava
                })
            };
            // Above the old roof lava can only be a lavafall: a full-height column up to its mouth, which
            // reaches two blocks into the new roof. In a stretch that is all air one look says whether
            // the lavafall is here; in the thin band where the mouth can be, look at each block.
            let all_air = high && o[1] + 15 < rb;
            if all_air && read(wx, o[1] + 8, wz) == ids.lava {
                continue;
            }
            for yl in 0..16 {
                let y = o[1] + yl;
                let state = match raise_cell(y, rb, old) {
                    Cell::Keep => continue,
                    Cell::Air => 0,
                    Cell::Rock => ids.rock,
                    Cell::Bedrock => ids.bedrock,
                };
                if high && !all_air && y <= rb + 3 && read(wx, y, wz) == ids.lava {
                    continue;
                }
                out.push((((yl * 16 + z) * 16 + x) as usize, state));
            }
        }
    }
    out
}

// ---- mountains, cliffs and pillars of the Nether Wastes ---------------------------------------
//
// Three kinds of solid netherrack standing on the floor, laid out on grids of their own by pure
// functions of the world seed (no engine placement), so that the fortress can steer around them and
// the roof work can leave them alone. Each is "placed" once its centre is known to be in the Nether
// Wastes and its floor and roof there are known.
//
//  * Mountain: a broad dome up to 105 blocks from the middle to the foot (so a thick trunk where it
//    meets the roof), 65 in 100 tall enough to reach the roof; half of them terraced, with sheer
//    steps 22 to 38 blocks high.
//  * Mesa: a plateau 45 to 110 blocks high (one in five reaches the roof) with vertical cliff
//    faces all round, half of them in two tiers.
//  * Pillar: a column 8 to 16 blocks in radius from the floor to the roof, wider at both ends.
//
// Per 1000 x 1000 blocks that is about 5 mountains, 7 mesas and 18 pillars.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MassKind {
    Mountain,
    Mesa,
    Pillar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mass {
    pub kind: MassKind,
    pub x: i32,
    pub z: i32,
    /// radius of the foot (mountain, mesa) or of the shaft (pillar)
    pub r: i32,
    variant: u32,
    salt: u32,
}

/// A mass whose centre is in the Nether Wastes: the floor and the roof of the Nether at its centre.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub m: Mass,
    pub base: i32,
    pub roof: i32,
}

/// (grid cell in blocks, chance in 100) of each kind.
const GRIDS: [(MassKind, i32, u32); 3] = [(MassKind::Mountain, 340, 40), (MassKind::Mesa, 300, 45), (MassKind::Pillar, 150, 40)];

fn mix(seed: u64, kind: u64, cx: i32, cz: i32) -> u64 {
    let mut r = Rng::new(seed ^ (kind + 1).wrapping_mul(0xA24B_AED4_963E_E407) ^ (cx as u64).wrapping_mul(0x9FB2_1C65_1E98_DF25) ^ (cz as u64).wrapping_mul(0xD1B5_4A32_D192_ED03));
    r.next();
    r.next()
}

/// How far from its centre a mass can reach, with all its wobble.
pub fn footprint(m: &Mass) -> i32 {
    match m.kind {
        MassKind::Mountain => m.r * 136 / 100 + 3,
        MassKind::Mesa => m.r * 130 / 100 + 3,
        MassKind::Pillar => m.r * 232 / 100 + 2,
    }
}

/// Every mass of the world whose foot could touch the box `x0..=x1`, `z0..=z1`. Where the box is does
/// not change which masses there are.
pub fn masses_in(seed: u64, x0: i32, x1: i32, z0: i32, z1: i32) -> Vec<Mass> {
    let mut out = Vec::new();
    for (ki, &(kind, cell, chance)) in GRIDS.iter().enumerate() {
        let reach = match kind {
            MassKind::Mountain => 105 * 136 / 100 + 3,
            MassKind::Mesa => 95 * 130 / 100 + 3,
            MassKind::Pillar => 16 * 232 / 100 + 2,
        };
        for cz in (z0 - reach).div_euclid(cell)..=(z1 + reach).div_euclid(cell) {
            for cx in (x0 - reach).div_euclid(cell)..=(x1 + reach).div_euclid(cell) {
                let h = mix(seed, ki as u64, cx, cz);
                if (h % 100) as u32 >= chance {
                    continue;
                }
                let margin = cell * 15 / 100;
                let span = (cell - 2 * margin) as u64;
                let x = cx * cell + margin + ((h >> 8) % span) as i32;
                let z = cz * cell + margin + ((h >> 24) % span) as i32;
                let v = (h >> 40) as u32;
                let r = match kind {
                    MassKind::Mountain => 55 + (v % 51) as i32,
                    MassKind::Mesa => 45 + (v % 51) as i32,
                    MassKind::Pillar => 8 + (v % 9) as i32,
                };
                let m = Mass { kind, x, z, r, variant: (h >> 20) as u32 ^ v.rotate_left(7), salt: (h >> 32) as u32 & 0xffff };
                let f = footprint(&m);
                if x + f >= x0 && x - f <= x1 && z + f >= z0 && z - f <= z1 {
                    out.push(m);
                }
            }
        }
    }
    out
}

pub fn place(m: Mass, base: i32, roof: i32) -> Placed {
    Placed { m, base, roof }
}

/// 0 to 99, a stable draw for one property of a mass.
fn draw(m: &Mass, i: u32) -> u32 {
    (m.variant.rotate_left(i * 5) ^ m.salt.wrapping_mul(2654435761)) % 100
}

/// Steps with flat treads and sheer risers: the first 3/4 of each `step` stays flat, the rest climbs fast.
fn terrace(h: i32, step: i32) -> i32 {
    if step <= 0 || h <= 0 {
        return h;
    }
    let (q, r) = (h / step, h % step);
    let flat = step * 3 / 4;
    q * step + if r > flat { (r - flat) * 4 } else { 0 }
}

/// The wobbled radius of the foot at (`x`, `z`), in blocks.
fn foot_radius(seed: u64, p: &Placed, x: i32, z: i32, wobble: i64) -> f64 {
    let n = perlin2(seed32(seed, 0x6d00 ^ p.m.salt as u64), x << 4, z << 4, 40 * 16) as i64;
    let n2 = perlin2(seed32(seed, 0x6d01 ^ p.m.salt as u64), x << 4, z << 4, 15 * 16) as i64;
    let warp = (n * wobble + n2 * wobble / 3) / 100;
    p.m.r as f64 * (4096 + warp) as f64 / 4096.0
}

/// Distance from the centre in units of the foot's radius, in Q12, after wobbling the edge.
fn edge_q12(seed: u64, p: &Placed, x: i32, z: i32, wobble: i64) -> i64 {
    let (dx, dz) = ((x - p.m.x) as i64, (z - p.m.z) as i64);
    let d = ((dx * dx + dz * dz) as f64).sqrt();
    (d / foot_radius(seed, p, x, z, wobble) * 4096.0) as i64
}

/// The top block of the mountain or mesa in column (`x`, `z`), `None` outside its foot. Pillars have
/// their own rule (`pillar_covers`).
pub fn mass_top(seed: u64, p: &Placed, x: i32, z: i32) -> Option<i32> {
    let span = (p.roof - p.base).max(60);
    match p.m.kind {
        MassKind::Pillar => None,
        MassKind::Mountain => {
            let t = edge_q12(seed, p, x, z, 30);
            if t >= 4096 {
                return None;
            }
            let r = foot_radius(seed, p, x, z, 30);
            let tall = draw(&p.m, 1) < 65;
            let hh = if tall { span + 70 } else { span * (50 + draw(&p.m, 2) as i32 % 40) / 100 };
            // A massif, not a single cone: the main summit at the middle, and one or two lower
            // shoulders near it, each a smooth bell. A max of profiles is never steeper than its
            // steepest part, so the slopes stay as gentle as one bell's.
            let peaks = 1 + draw(&p.m, 5) % 3;
            let dirs = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
            let mut h = 0i32;
            for k in 0..peaks {
                let (px, pz, ph) = if k == 0 {
                    (p.m.x, p.m.z, hh)
                } else {
                    let (ux, uz) = dirs[(draw(&p.m, 5 + k) % 8) as usize];
                    let off = p.m.r * (30 + draw(&p.m, 7 + k) as i32 % 35) / 100;
                    (p.m.x + ux * off, p.m.z + uz * off, hh * (55 + draw(&p.m, 9 + k) as i32 % 30) / 100)
                };
                let (dx, dz) = ((x - px) as i64, (z - pz) as i64);
                let tk = ((((dx * dx + dz * dz) as f64).sqrt() / r * 4096.0) as i64).clamp(0, 4096);
                let (t2, t3) = (tk * tk >> 12, (tk * tk >> 12) * tk >> 12);
                h = h.max((ph as i64 * (4096 - (3 * t2 - 2 * t3)) / 4096) as i32);
            }
            let rough = fbm(seed32(seed, 0x6d02 ^ p.m.salt as u64), x << 4, z << 4, 26 * 16, 2) as i64;
            h += (rough * (hh as i64 / 10) / 4096 * (4096 - t) / 4096) as i32;
            if draw(&p.m, 3) < 50 {
                // terraced; lifted by one tread so the steps never leave it lower than it would be
                let step = [22, 30, 38][draw(&p.m, 4) as usize % 3];
                h = terrace(h + step * 3 / 4, step);
            }
            if !tall {
                h = h.min(span * 96 / 100); // the ones that do not reach the roof stay clear of it
            }
            (h > 0).then_some(p.base + h)
        }
        MassKind::Mesa => {
            let t = edge_q12(seed, p, x, z, 25);
            if t >= 4096 {
                return None;
            }
            let tall = draw(&p.m, 1) < 20;
            let hm = if tall { span + 45 } else { 45 + draw(&p.m, 2) as i32 * 65 / 100 };
            let tiered = draw(&p.m, 3) < 50;
            let h = if tiered && t >= 2250 { hm * 55 / 100 } else { hm };
            let bump = (4096 * 4096 - t * t) / (4096 * 4096 / 5);
            Some(p.base + h + bump as i32)
        }
    }
}

/// Whether block `y` of column (`x`, `z`) is inside a pillar, whose floor is `floor` and roof `roof`
/// there: a shaft whose edge wobbles, flaring out over the last 40 blocks under the roof and the last
/// 18 above the floor.
pub fn pillar_covers(seed: u64, p: &Placed, x: i32, z: i32, y: i32, floor: i32, roof: i32) -> bool {
    if p.m.kind != MassKind::Pillar || y <= floor || y >= roof {
        return false;
    }
    let (dx, dz) = ((x - p.m.x) as f64, (z - p.m.z) as f64);
    let n = perlin2(seed32(seed, 0x6d03 ^ p.m.salt as u64), x << 4, z << 4, 9 * 16) as f64 / 4096.0;
    let dt = (y - (roof - 40)).max(0) as f64;
    let db = (floor + 18 - y).max(0) as f64;
    let flare = 1.0 + 0.9 * (dt * dt / 1600.0) + 0.6 * (db * db / 324.0);
    let r = p.m.r as f64 * (1.0 + 0.30 * n) * flare;
    (dx * dx + dz * dz).sqrt() <= r
}

/// True where something stands in column (`x`, `z`) at any height: what a fortress must keep clear of.
pub fn blocks_column(seed: u64, placed: &[Placed], x: i32, z: i32) -> bool {
    placed.iter().any(|p| {
        let (dx, dz) = ((x - p.m.x) as i64, (z - p.m.z) as i64);
        let f = footprint(&p.m) as i64;
        if dx * dx + dz * dz > f * f {
            return false;
        }
        match p.m.kind {
            MassKind::Pillar => true,
            _ => mass_top(seed, p, x, z).is_some(),
        }
    })
}

/// The runs of blocks (lowest, highest) of column (`x`, `z`) that are rock because of these masses:
/// above the floor, no higher than two blocks into the roof (which is rock anyway).
pub fn rock_ranges(seed: u64, placed: &[Placed], x: i32, z: i32, floor: i32, roof: i32) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let cap = roof + 2;
    for p in placed {
        let (dx, dz) = ((x - p.m.x) as i64, (z - p.m.z) as i64);
        let f = footprint(&p.m) as i64;
        if dx * dx + dz * dz > f * f {
            continue;
        }
        if p.m.kind == MassKind::Pillar {
            let mut run: Option<i32> = None;
            for y in floor + 1..=cap {
                let inside = y < roof && pillar_covers(seed, p, x, z, y, floor, roof) || y >= roof;
                match (inside, run) {
                    (true, None) => run = Some(y),
                    (false, Some(a)) => {
                        out.push((a, y - 1));
                        run = None;
                    }
                    _ => {}
                }
            }
            if let Some(a) = run {
                out.push((a, cap));
            }
        } else if let Some(top) = mass_top(seed, p, x, z) {
            if top > floor {
                out.push((floor + 1, top.min(cap)));
            }
        }
    }
    out
}

// ---- hanging cliffs under the roof of the Nether Wastes ---------------------------------------
//
// Stalactites of netherrack hanging from the raised roof: small drips up to great cliffs that
// almost reach the floor. They lie on a grid of their own, by pure functions of the world seed
// like the mountains, so the fortress can steer around them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hang {
    pub x: i32,
    pub z: i32,
    /// radius where it meets the roof
    pub r: i32,
    /// how far it reaches down from the roof
    pub len: i32,
    variant: u32,
    salt: u32,
}

/// A hanging cliff with the roof and floor under it known: `len` is cut to fit the gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hanging {
    pub h: Hang,
    pub base: i32,
    pub roof: i32,
}

const HANG_CELL: i32 = 72;
const HANG_CHANCE: u32 = 60;
/// The largest radius a hanging cliff can have (`hangs_in`).
const HANG_MAX_R: i32 = 39;

/// How far from its centre a hanging cliff can reach, with all its wobble.
pub fn hang_footprint(h: &Hang) -> i32 {
    h.r * 165 / 100 + 3
}

/// Every hanging cliff of the world whose edge could touch the box `x0..=x1`, `z0..=z1`. Where the
/// box is does not change which ones there are.
pub fn hangs_in(seed: u64, x0: i32, x1: i32, z0: i32, z1: i32) -> Vec<Hang> {
    let mut out = Vec::new();
    let reach = HANG_MAX_R * 165 / 100 + 3;
    for cz in (z0 - reach).div_euclid(HANG_CELL)..=(z1 + reach).div_euclid(HANG_CELL) {
        for cx in (x0 - reach).div_euclid(HANG_CELL)..=(x1 + reach).div_euclid(HANG_CELL) {
            // a kind of its own, so they do not line up with the mountains
            let h = mix(seed, 3, cx, cz);
            if (h % 100) as u32 >= HANG_CHANCE {
                continue;
            }
            let margin = HANG_CELL * 12 / 100;
            let span = (HANG_CELL - 2 * margin) as u64;
            let x = cx * HANG_CELL + margin + ((h >> 8) % span) as i32;
            let z = cz * HANG_CELL + margin + ((h >> 24) % span) as i32;
            let v = (h >> 40) as u32;
            // many small ones, a few of the largest
            let size = (v % 100) as i32;
            let r = 2 + size * size * (HANG_MAX_R - 2) / 10000;
            let len = r * (3 + ((v >> 7) % 10) as i32);
            let m = Hang { x, z, r, len, variant: (h >> 20) as u32 ^ v.rotate_left(3), salt: (h >> 32) as u32 & 0xffff };
            let f = hang_footprint(&m);
            if x + f >= x0 && x - f <= x1 && z + f >= z0 && z - f <= z1 {
                out.push(m);
            }
        }
    }
    out
}

/// A hanging cliff whose roof and floor at its centre are known: cut short so it stays out of
/// the floor.
pub fn hang(h: Hang, base: i32, roof: i32) -> Hanging {
    let len = h.len.min((roof - base - 2).max(6));
    Hanging { h: Hang { len, ..h }, base, roof }
}

/// Whether block `y` of column (`x`, `z`) is inside hanging cliff `p`, with the roof's lowest
/// block there at `roof`: a shape hanging from the roof that narrows with depth, its edge
/// wobbling with noise. It starts at the roof of that very column, so it is always joined to it.
pub fn hang_covers(seed: u64, p: &Hanging, x: i32, z: i32, roof: i32, y: i32) -> bool {
    let d = roof - y;
    if d <= 0 || d > p.h.len {
        return false;
    }
    let (dx, dz) = ((x - p.h.x) as i64, (z - p.h.z) as i64);
    if dx * dx + dz * dz > (hang_footprint(&p.h) as i64).pow(2) {
        return false;
    }
    let t = d * 4096 / p.h.len; // 0 at the roof, 4096 at the tip
    let prof = match p.h.variant % 3 {
        0 => 4096 - t,                     // a cone
        1 => 4096 - (t * t >> 12),          // a bell: fat, then a point
        _ => (4096 - t) * (4096 - t) >> 12, // thin, a spike
    };
    let n = perlin2(seed32(seed, 0x6e00 ^ p.h.salt as u64), x << 4, z << 4, 30 * 16) as i64;
    let n2 = perlin2(seed32(seed, 0x6e01 ^ p.h.salt as u64), x << 4, z << 4, 11 * 16) as i64;
    let warp = (n * 35 + n2 * 12) / 10;
    let rr = (p.h.r as i64 * prof as i64 / 4096) * (4096 + warp) / 4096;
    dx * dx + dz * dz <= rr * rr
}

/// True where hanging cliff `p` covers `y` in column (`x`, `z`): what a fortress at that height
/// must keep clear of.
pub fn hang_blocks_column(seed: u64, hangs: &[Hanging], x: i32, z: i32, y: i32) -> bool {
    let roof = roof_bottom(seed, x, z);
    hangs.iter().any(|p| hang_covers(seed, p, x, z, roof, y))
}

// ---- ores in what the world shaper builds -----------------------------------------------------
//
// The ore features run before decorations, so the rock the decoration makes (the raised roof, the
// mountains, mesas and pillars) would have no ores at all. It gets them as it is written instead,
// at about the density of the ore features.

/// An ore in a block of built rock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ore {
    Quartz,
    Gold,
    Debris,
}

/// The ore in the block at (`x`, `y`, `z`) of the rock the world shaper builds, if any: about as
/// common as the ore features make them (roughly 0.6% quartz, 0.2% gold, 0.03% ancient debris).
pub fn ore_at(seed: u64, x: i32, y: i32, z: i32) -> Option<Ore> {
    let h = weft_sdk::noise::hash(seed ^ 0x0DE5, x as i64, y as i64, z as i64) % 10_000;
    match h {
        0..=58 => Some(Ore::Quartz),
        59..=82 => Some(Ore::Gold),
        83..=85 => Some(Ore::Debris),
        _ => None,
    }
}

// ---- lava lakes -----------------------------------------------------------------------------

/// A lake 60 to 120 blocks across the middle, round but wobbly, centred on (`cx`, `cz`). `ground`
/// gives the height of the top block of the floor. The surface goes 2 blocks under the lowest
/// part of the rim, so the shore holds it in everywhere, and the bowl is up to 6 deep. `None` where
/// the ground is too uneven or too low (the Nether's own lava sea is at y 31).
pub fn lake(seed: u64, cx: i32, cz: i32, ground: &dyn Fn(i32, i32) -> i32) -> Option<Vec<Op>> {
    let mut rng = Rng::new(seed ^ 0x1a4e);
    let r = 30 + rng.below(31) as i32;
    let (s1, s2) = (seed32(seed, 0x1a4e), seed32(seed, 0x1a4f));
    let ext = r * 3 / 2 + 3;
    let n = (2 * ext + 1) as usize;
    let at = |x: i32, z: i32| ((z - cz + ext) as usize) * n + (x - cx + ext) as usize;
    let mut edge = vec![-1.0f64; n * n];
    for dz in -ext..=ext {
        for dx in -ext..=ext {
            let (x, z) = (cx + dx, cz + dz);
            let a = perlin2(s1, x << 4, z << 4, 14 * 16) as i64;
            let b = perlin2(s2, x << 4, z << 4, 34 * 16) as i64;
            let warp = (a * 28 + b * 32) / 100;
            let lim = r as f64 * (4096 + warp) as f64 / 4096.0;
            let dist = ((dx * dx + dz * dz) as f64).sqrt();
            if dist <= lim {
                edge[at(x, z)] = lim - dist;
            }
        }
    }
    let inside = |x: i32, z: i32| edge[at(x, z)] >= 0.0;
    let (mut rmin, mut rmax, mut imax) = (i32::MAX, i32::MIN, i32::MIN);
    let mut ring = Vec::new();
    let mut count = 0;
    for dz in -ext + 1..ext {
        for dx in -ext + 1..ext {
            let (x, z) = (cx + dx, cz + dz);
            if inside(x, z) {
                imax = imax.max(ground(x, z));
                count += 1;
            } else if inside(x + 1, z) || inside(x - 1, z) || inside(x, z + 1) || inside(x, z - 1) {
                let g = ground(x, z);
                rmin = rmin.min(g);
                rmax = rmax.max(g);
                ring.push((x, z));
            }
        }
    }
    if count < 100 {
        return None;
    }
    let level = rmin - 2;
    if level < 34 || rmax - rmin > 26 || imax - level > 20 {
        return None;
    }

    let mut air = Vec::new();
    let mut lava = Vec::new();
    for dz in -ext..=ext {
        let z = cz + dz;
        let mut run: Option<(i32, i32, i32, i32)> = None; // x0, x1, ground above level (or level), lava bottom
        let flush = |run: &mut Option<(i32, i32, i32, i32)>, air: &mut Vec<Op>, lava: &mut Vec<Op>| {
            if let Some((x0, x1, g, bottom)) = run.take() {
                lava.push(Op::new([x0, bottom, z], [x1, level, z], Mat::Lava));
                if g > level {
                    air.push(Op::new([x0, level + 1, z], [x1, g, z], Mat::Air));
                }
            }
        };
        for dx in -ext..=ext {
            let x = cx + dx;
            if !inside(x, z) {
                flush(&mut run, &mut air, &mut lava);
                continue;
            }
            let g = ground(x, z);
            let depth = 1 + ((edge[at(x, z)] / 3.0) as i32).min(5);
            let bottom = (g.min(level) - depth + 1).max(8);
            let key_g = g.max(level);
            match run {
                Some((x0, _, rg, rb)) if rg == key_g && rb == bottom => run = Some((x0, x, rg, rb)),
                _ => {
                    flush(&mut run, &mut air, &mut lava);
                    run = Some((x, x, key_g, bottom));
                }
            }
        }
        flush(&mut run, &mut air, &mut lava);
    }
    let mut ops = air;
    ops.extend(lava);
    // magma in the shore at the waterline
    for (x, z) in ring {
        if rng.pct(30) {
            ops.push(Op::new([x, level + 1, z], [x, level + 1, z], Mat::Magma));
        }
    }
    Some(ops)
}

/// A column of lava from the ceiling (its lowest solid block at `ceiling`) down to the ground
/// at (`x`, `z`) (top block `g`), 1 block wide or now and then 2, with a shallow pool where it lands.
pub fn lavafall(seed: u64, x: i32, z: i32, g: i32, ceiling: i32, ground: &dyn Fn(i32, i32) -> i32) -> Option<Vec<Op>> {
    if ceiling - g < 8 {
        return None;
    }
    let mut rng = Rng::new(seed ^ 0xfa11);
    let w = if rng.pct(18) { 1 } else { 0 };
    let mut ops = vec![
        // the mouth, up in the rock
        Op::new([x - 1, ceiling + 1, z - 1], [x + 1 + w, ceiling + 2, z + 1 + w], Mat::Lava),
        Op::new([x, g + 1, z], [x + w, ceiling, z + w], Mat::Lava),
    ];
    for dz in -2..=2 + w {
        for dx in -2..=2 + w {
            let (qx, qz) = (x + dx, z + dz);
            let d2 = (dx - w.min(dx.max(0))).pow(2) + (dz - w.min(dz.max(0))).pow(2);
            if d2 <= 5 && ground(qx, qz) >= g {
                ops.push(Op::new([qx, g, qz], [qx, g, qz], Mat::Lava));
            }
        }
    }
    Some(ops)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A world to test against: the Nether's floor, 31..70, rolling like the real one.
    fn ground(x: i32, z: i32) -> i32 {
        use weft_sdk::noise::fixed::fbm;
        let (px, pz) = (x << 4, z << 4);
        let a = fbm(11, px, pz, 140 * 16, 3) / 420;
        let b = fbm(12, px, pz, 45 * 16, 2) / 700;
        let c = fbm(13, px, pz, 90 * 16, 2).max(0) / 110;
        (46 + a + b - c).clamp(31, 70)
    }

    #[derive(Default)]
    struct Vox(HashMap<(i32, i32, i32), Mat>);
    impl Vox {
        fn apply(&mut self, ops: &[Op]) {
            for op in ops {
                for y in op.from[1]..=op.to[1] {
                    for z in op.from[2]..=op.to[2] {
                        for x in op.from[0]..=op.to[0] {
                            self.0.insert((x, y, z), op.mat);
                        }
                    }
                }
            }
        }
        fn get(&self, x: i32, y: i32, z: i32) -> Option<Mat> {
            self.0.get(&(x, y, z)).copied()
        }
        fn solid(&self, x: i32, y: i32, z: i32) -> bool {
            matches!(self.get(x, y, z), Some(Mat::Brick | Mat::Cracked | Mat::Chiseled | Mat::Magma | Mat::Spawner))
        }
        fn air(&self, x: i32, y: i32, z: i32) -> bool {
            matches!(self.get(x, y, z), None | Some(Mat::Air))
        }
    }

    fn full(l: &Layout) -> Vox {
        let mut v = Vox::default();
        v.apply(&l.ops);
        for p in &l.piers {
            v.apply(&pier_ops(p, ground(p.x, p.z)));
        }
        v
    }

    #[test]
    fn same_seed_same_fortress() {
        let (a, b) = (fortress(42), fortress(42));
        assert_eq!(a.ops, b.ops);
        assert_ne!(fortress(1).ops.len(), 0);
        assert_ne!(fortress(1).ops, fortress(2).ops);
    }

    #[test]
    fn stays_inside_its_bounds() {
        for seed in 0..200 {
            let l = fortress(seed);
            for op in l.ops.iter() {
                for i in [0, 2] {
                    assert!(op.from[i].abs() <= BOUND + 1 && op.to[i].abs() <= BOUND + 1, "seed {seed}: {op:?}");
                }
                assert!(op.from[1] >= DECK - 1 && op.to[1] <= DECK + 14, "seed {seed}: {op:?}");
                if op.mat != Mat::Air {
                    assert!(op.to[1] <= TOP, "seed {seed}: solid above {TOP}: {op:?}");
                }
            }
            for p in &l.piers {
                assert!(p.x.abs() <= BOUND + 2 && p.z.abs() <= BOUND + 2, "seed {seed}: pier {p:?}");
            }
        }
    }

    #[test]
    fn big_enough_and_has_its_spawner() {
        let (mut total, mut thrones, mut widest) = (0, 0, 0);
        let (mut smallest, mut largest) = (usize::MAX, 0);
        for seed in 0..100 {
            let l = fortress(seed);
            total += l.pieces.len();
            smallest = smallest.min(l.pieces.len());
            largest = largest.max(l.pieces.len());
            thrones += l.pieces.iter().any(|p| p.kind == Kind::Throne) as i32;
            let span = l.pieces.iter().map(|p| p.x.abs().max(p.z.abs())).max().unwrap();
            widest = widest.max(span);
            assert!(l.pieces.len() >= 4, "seed {seed}: only {} pieces", l.pieces.len());
        }
        println!("pieces: smallest {smallest}, average {}, largest {largest}; with a spawner room {thrones}/100; furthest piece {widest}", total / 100);
        assert!(total / 100 >= 14, "too small: {} pieces on average", total / 100);
        assert!(thrones >= 80, "only {thrones}/100 have a spawner room");
        assert!(widest >= 80);
    }

    /// Walk from the middle of the first tower: every piece can be reached on foot at deck height.
    #[test]
    fn every_piece_can_be_walked_to() {
        for seed in 0..60 {
            let l = fortress(seed);
            let v = full(&l);
            let walk = |x: i32, z: i32| v.solid(x, DECK, z) && v.air(x, DECK + 1, z) && v.air(x, DECK + 2, z);
            let mut seen = std::collections::HashSet::new();
            let mut q = VecDeque::from([(0, 0)]);
            assert!(walk(0, 0), "seed {seed}: the first tower's middle is not walkable");
            seen.insert((0, 0));
            while let Some((x, z)) = q.pop_front() {
                for (dx, dz) in DIRS {
                    let n = (x + dx, z + dz);
                    if walk(n.0, n.1) && seen.insert(n) {
                        q.push_back(n);
                    }
                }
            }
            for p in &l.pieces {
                let cell = if p.kind == Kind::Tower || p.kind == Kind::Node { (p.x, p.z) } else { (p.x + p.h - 1, p.z) };
                assert!(seen.contains(&cell), "seed {seed}: {:?} at ({}, {}) cannot be reached", p.kind, p.x, p.z);
            }
        }
    }

    #[test]
    fn bridges_have_headroom_and_rails() {
        for seed in 0..40 {
            let l = fortress(seed);
            let v = full(&l);
            for b in &l.bridges {
                let f = Frame { x: b.x, z: b.z, dir: b.dir };
                for u in 0..b.len {
                    let (x, z) = f.at(u, 0);
                    assert!(v.solid(x, DECK, z), "seed {seed}: hole in a bridge at ({x}, {z})");
                    // a bridge that just ends has a rail across its last cell on purpose
                    if !b.joined && u == b.len - 1 {
                        continue;
                    }
                    for y in DECK + 1..=DECK + 4 {
                        assert!(v.air(x, y, z), "seed {seed}: bridge blocked at ({x}, {y}, {z})");
                    }
                    for s in [-2, 2] {
                        let (x, z) = f.at(u, s);
                        assert!(v.solid(x, DECK, z) && v.solid(x, DECK + 1, z), "seed {seed}: rail missing at u={u}");
                    }
                }
            }
        }
    }

    #[test]
    fn pillars_are_solid_from_the_deck_to_the_ground() {
        for seed in 0..30 {
            let l = fortress(seed);
            let v = full(&l);
            assert!(!l.piers.is_empty());
            for p in &l.piers {
                let g = ground(p.x, p.z);
                for y in g..=DECK - 2 {
                    assert!(v.solid(p.x, y, p.z), "seed {seed}: pier at ({}, {}) has a gap at y {y}", p.x, p.z);
                }
            }
        }
    }

    #[test]
    fn spawner_stands_on_its_plinth() {
        for seed in 0..60 {
            let l = fortress(seed);
            let v = full(&l);
            for p in l.pieces.iter().filter(|p| p.kind == Kind::Throne) {
                assert_eq!(v.get(p.x, DECK + 2, p.z), Some(Mat::Spawner));
                assert!(v.solid(p.x, DECK + 1, p.z));
                assert!(v.air(p.x, DECK + 3, p.z));
            }
        }
    }

    /// Whatever the lake puts must hold: no lava next to air, sideways or below.
    #[test]
    fn lakes_hold_their_lava() {
        let (mut made, mut tried, mut biggest) = (0, 0, 0);
        for seed in 0..80u64 {
            let (cx, cz) = ((seed as i32 * 733) % 4000 - 2000, (seed as i32 * 1291) % 4000 - 2000);
            tried += 1;
            let Some(ops) = lake(seed, cx, cz, &ground) else { continue };
            made += 1;
            let mut v = Vox::default();
            v.apply(&ops);
            let held = |x: i32, y: i32, z: i32| match v.get(x, y, z) {
                Some(Mat::Lava) => true,
                Some(Mat::Air) => false,
                Some(_) => true,
                None => y <= ground(x, z),
            };
            let mut lava = 0;
            let mut level = i32::MIN;
            for (&(x, y, z), &m) in v.0.iter() {
                if m != Mat::Lava {
                    continue;
                }
                lava += 1;
                level = level.max(y);
                for (dx, dz) in DIRS {
                    assert!(held(x + dx, y, z + dz), "seed {seed}: lava at ({x}, {y}, {z}) has air beside it");
                }
                assert!(held(x, y - 1, z), "seed {seed}: lava at ({x}, {y}, {z}) has air under it");
                assert!(y >= 8);
            }
            assert!(level >= 34, "seed {seed}: lake surface at {level}");
            biggest = biggest.max(lava);
        }
        println!("lakes made {made} of {tried}, most lava blocks in one: {biggest}");
        assert!(made * 100 / tried >= 55, "only {made}/{tried} lakes found a place");
        assert!(biggest >= 2500);
    }

    #[test]
    fn the_wastes_floor_gets_the_full_depth_of_lava() {
        for h in 31..=52 {
            let (lo, hi) = lava_column(h).unwrap();
            assert_eq!((lo, hi - lo + 1), (h + 1, LAVA_DEPTH), "floor at {h}");
        }
    }

    #[test]
    fn the_lava_sea_stays_under_the_walkways() {
        for h in 0..=127 {
            if let Some((lo, hi)) = lava_column(h) {
                assert!(hi <= LAVA_TOP && hi < DECK - 1 && lo == h + 1, "floor at {h}");
            }
        }
        assert!(lava_column(67).is_some() && lava_column(68).is_none());
        // the highest of the Nether's floors are short of the full depth, none above 67
        assert_eq!(lava_column(63).map(|(lo, hi)| hi - lo + 1), Some(5));
        assert_eq!(lava_top(31), Some(47));
        assert_eq!(lava_top(67), Some(68));
        assert_eq!(lava_top(68), None);
    }

    /// Cube by cube the lava adds up to exactly the column, with no block twice or missed.
    #[test]
    fn the_lava_sea_is_the_same_whichever_cube_it_is_cut_into() {
        for h in 25..=75 {
            let mut got = Vec::new();
            for cube in 0..8 {
                if let Some((lo, hi)) = lava_in_cube(h, cube * 16) {
                    assert!(hi < 16);
                    got.extend((lo..=hi).map(|y| cube * 16 + y as i32));
                }
            }
            let want: Vec<i32> = lava_column(h).map(|(lo, hi)| (lo..=hi).collect()).unwrap_or_default();
            assert_eq!(got, want, "floor at {h}");
        }
    }

    #[test]
    fn the_new_roof_is_high_and_wavy() {
        let (mut lo, mut hi, mut sum, mut n) = (i32::MAX, i32::MIN, 0i64, 0i64);
        for i in 0..4000 {
            let (x, z) = ((i % 80) * 23 - 900, (i / 80) * 23 - 500);
            let b = roof_bottom(7, x, z);
            assert!(b >= ROOF_BASE - ROOF_WOBBLE && b <= ROOF_BASE + ROOF_WOBBLE);
            assert!(TOP_Y - b >= 111, "less than 111 blocks of rock over the roof at ({x}, {z})");
            assert!(b > OLD_TOP + 40, "the new roof is not far above the old one");
            assert_eq!(b, roof_bottom(7, x, z));
            lo = lo.min(b);
            hi = hi.max(b);
            sum += b as i64;
            n += 1;
        }
        println!("new roof underside: {lo} to {hi}, average {}", sum / n);
        assert!(hi - lo >= 20, "the roof is nearly flat ({lo}..{hi})");
        // smooth: next to each other, columns differ by a block or two at most
        for x in -300..300 {
            assert!((roof_bottom(3, x, 40) - roof_bottom(3, x + 1, 40)).abs() <= 3, "a cliff in the roof at x {x}");
        }
        assert_ne!(roof_bottom(1, 0, 0), roof_bottom(2, 5000, 5000));
    }

    const IDS: Ids = Ids { lava: 9, rock: 5, bedrock: 7 };

    /// A column as the old generator leaves it: floor, a tree standing on it, a roof with a stalactite,
    /// bedrock on top, and rock above that; plus a lavafall running up through the roof.
    fn old_column(y: i32, floor: i32, roof: i32) -> u32 {
        if y <= floor { return 5; }
        if (78..=84).contains(&y) { return 11; }       // a tree: its own thing, clear of the roof (which is never below 86)
        if y == OLD_TOP { return 7; }
        if y > OLD_TOP || y >= roof { return 5; }
        0
    }

    fn run_column(seed: u64, floor: i32, roof: i32, _lavafall: bool) -> Vec<u32> {
        // the whole column, cube by cube, through the same function the mod uses
        let mut col: Vec<u32> = (0..=TOP_Y).map(|y| old_column(y, floor, roof)).collect();
        let before = col.clone();
        for cube in 0..=TOP_CUBE {
            let read = |_: i32, y: i32, _: i32| if (0..=TOP_Y).contains(&y) { before[y as usize] } else { 0 };
            for (i, state) in raise_cube(seed, [0, cube * 16, 0], &read, IDS) {
                if i % 16 == 0 && (i / 16) % 16 == 0 {
                    col[(cube * 16 + (i / 256) as i32) as usize] = state;
                }
            }
        }
        col
    }

    #[test]
    fn the_old_roof_goes_and_the_new_one_stands() {
        for (floor, roof) in [(40, 100), (60, 88), (31, 113), (70, 90)] {
            let col = run_column(4, floor, roof, false);
            let rb = roof_bottom(4, 0, 0);
            for y in 0..=floor { assert_eq!(col[y as usize], 5, "floor lost at {y}"); }
            for y in 78..=84 { assert_eq!(col[y as usize], if y <= floor { 5 } else { 11 }, "tree changed at {y}"); }
            for y in 85..rb { assert_eq!(col[y as usize], 0, "floor {floor} roof {roof}: not empty at y {y}"); }
            for y in rb..TOP_Y { assert_eq!(col[y as usize], 5, "new roof missing at {y}"); }
            assert_eq!(col[TOP_Y as usize], 7, "no bedrock on top");
            assert_eq!(col.iter().filter(|&&s| s == 7).count(), 1, "bedrock anywhere but the top");
        }
    }

    #[test]
    fn a_lavafall_through_the_old_roof_and_the_air_above_is_left_alone() {
        // as the lavafall feature writes it: from the floor to its mouth, two blocks into the new roof
        let rb = roof_bottom(4, 0, 0);
        let mut col: Vec<u32> = (0..=TOP_Y).map(|y| old_column(y, 40, 100)).collect();
        for y in 41..=rb + 1 { col[y as usize] = 9; }
        let before = col.clone();
        for cube in 0..=TOP_CUBE {
            let read = |_: i32, y: i32, _: i32| if (0..=TOP_Y).contains(&y) { before[y as usize] } else { 0 };
            for (i, state) in raise_cube(4, [0, cube * 16, 0], &read, IDS) {
                if i % 16 == 0 && (i / 16) % 16 == 0 { col[(cube * 16 + (i / 256) as i32) as usize] = state; }
            }
        }
        for y in 41..=rb + 1 { assert_eq!(col[y as usize], 9, "lava lost at {y} (roof under {rb})"); }
        for y in rb + 2..TOP_Y { assert_eq!(col[y as usize], 5, "rock over the mouth missing at {y}"); }
        assert_eq!(col[TOP_Y as usize], 7);
    }

    /// A column beside the lavafall must still get its air, whatever the lavafall does.
    #[test]
    fn the_columns_beside_a_lavafall_are_emptied_as_usual() {
        let rb = roof_bottom(4, 1, 0);
        let read = |x: i32, y: i32, _: i32| if x == 0 && y > 41 && y <= 300 { 9 } else if y > OLD_TOP { 5 } else { 0 };
        let w = raise_cube(4, [0, 160, 0], &read, IDS);
        let lava_col = w.iter().filter(|(i, _)| i % 16 == 0).count();
        let next_col = w.iter().filter(|(i, _)| i % 16 == 1).count();
        assert_eq!(lava_col, 0, "wrote into the lavafall column");
        assert!(next_col > 0 && rb > 175, "nothing done beside it");
    }

    #[test]
    fn roof_scan_stops_at_the_first_gap_and_never_goes_lower_than_86() {
        assert_eq!(old_roof_bottom(&|y| y >= 100), 100);
        assert_eq!(old_roof_bottom(&|y| y >= 100 || (90..95).contains(&y)), 100, "a block under a gap is not roof");
        assert_eq!(old_roof_bottom(&|_| true), OLD_ROOF_MIN);
        assert_eq!(old_roof_bottom(&|_| false), OLD_TOP + 1);
    }

    // ---- mountains, cliffs and pillars ----

    fn placed_in(seed: u64, x0: i32, x1: i32, z0: i32, z1: i32) -> Vec<Placed> {
        masses_in(seed, x0, x1, z0, z1)
            .into_iter()
            .map(|m| place(m, ground(m.x, m.z), roof_bottom(seed, m.x, m.z)))
            .collect()
    }

    fn of_kind(v: &[Placed], k: MassKind) -> Vec<Placed> {
        v.iter().filter(|p| p.m.kind == k).copied().collect()
    }

    #[test]
    fn the_masses_do_not_depend_on_the_window_you_ask_with() {
        let big = masses_in(5, -2000, 2000, -2000, 2000);
        assert!(big.len() > 50);
        for (x0, x1, z0, z1) in [(-300, -100, 50, 400), (1000, 1010, -20, 20), (-1990, -1500, -1990, 100)] {
            let small = masses_in(5, x0, x1, z0, z1);
            for m in &big {
                let f = footprint(m);
                let touches = m.x + f >= x0 && m.x - f <= x1 && m.z + f >= z0 && m.z - f <= z1;
                assert_eq!(touches, small.contains(m), "{m:?} in window {x0}..{x1} x {z0}..{z1}");
            }
        }
        assert_eq!(masses_in(5, 0, 50, 0, 50), masses_in(5, 0, 50, 0, 50));
        assert_ne!(masses_in(5, -2000, 2000, -2000, 2000), masses_in(6, -2000, 2000, -2000, 2000));
    }

    #[test]
    fn mountains_are_thick_and_most_reach_the_roof() {
        let all = placed_in(3, -6000, 6000, -6000, 6000);
        let mts = of_kind(&all, MassKind::Mountain);
        assert!(mts.len() >= 40, "only {} mountains", mts.len());
        let (mut tall, mut widest_trunk, mut narrowest_trunk) = (0, 0, i32::MAX);
        for p in &mts {
            let rb = roof_bottom(3, p.m.x, p.m.z);
            let top = mass_top(3, p, p.m.x, p.m.z).expect("a mountain has a top");
            assert!(top - p.base >= (rb - p.base) * 45 / 100, "a mountain only {} high of {}", top - p.base, rb - p.base);
            let meant_to_reach = draw(&p.m, 1) < 65;
            assert_eq!(top >= rb, meant_to_reach, "mountain at ({}, {}): top {top}, roof {rb}", p.m.x, p.m.z);
            if meant_to_reach {
                tall += 1;
                // where it meets the roof it is a trunk, not a spike
                let w = (-130..=130).filter(|dx| {
                    let x = p.m.x + dx;
                    mass_top(3, p, x, p.m.z).is_some_and(|t| t >= roof_bottom(3, x, p.m.z))
                }).count() as i32;
                assert!(w >= 30, "a mountain reaches the roof but only {w} blocks wide there");
                widest_trunk = widest_trunk.max(w);
                narrowest_trunk = narrowest_trunk.min(w);
            }
        }
        println!("mountains {}: {} reach the roof, trunk at the roof {}..{} blocks wide", mts.len(), tall, narrowest_trunk, widest_trunk);
        assert!(tall * 100 / mts.len() as i32 >= 50, "only {tall}/{} reach the roof", mts.len());
    }

    #[test]
    fn mountains_slope_and_the_terraced_ones_have_steep_steps() {
        let all = placed_in(3, -4000, 4000, -4000, 4000);
        let (mut smooth_worst, mut steep_worst, mut n_steep) = (0, 0, 0);
        for p in of_kind(&all, MassKind::Mountain) {
            let terraced = draw(&p.m, 3) < 50;
            let mut worst = 0;
            let mut prev: Option<i32> = None;
            for dx in -150..=150 {
                let t = mass_top(3, &p, p.m.x + dx, p.m.z);
                if let (Some(a), Some(b)) = (prev, t) { worst = worst.max((a - b).abs()); }
                prev = t;
            }
            if terraced { steep_worst = steep_worst.max(worst); n_steep += 1; } else { smooth_worst = smooth_worst.max(worst); }
        }
        println!("steepest step between neighbouring columns: smooth mountains {smooth_worst}, terraced {steep_worst} ({n_steep} terraced)");
        assert!(smooth_worst <= 9, "a smooth mountain has a {smooth_worst}-block step");
        assert!(steep_worst >= 12, "terraced mountains are not steep enough ({steep_worst})");
    }

    #[test]
    fn mesas_have_large_cliffs() {
        let all = placed_in(3, -5000, 5000, -5000, 5000);
        let mesas = of_kind(&all, MassKind::Mesa);
        assert!(mesas.len() >= 40);
        let mut sheer = 0;
        let mut biggest = 0;
        for p in &mesas {
            let top = mass_top(3, p, p.m.x, p.m.z).unwrap();
            assert!(top - p.base >= 45, "a mesa only {} high", top - p.base);
            let mut worst = 0;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let mut prev = top;
                for k in 1..=footprint(&p.m) + 2 {
                    let t = mass_top(3, p, p.m.x + dx * k, p.m.z + dz * k).unwrap_or(p.base);
                    worst = worst.max(prev - t);
                    prev = t;
                }
            }
            assert!(worst >= 20, "a mesa with no cliff bigger than {worst}");
            if worst >= 45 { sheer += 1; }
            biggest = biggest.max(worst);
        }
        println!("mesas {}: tallest single drop {biggest}, {sheer} with a drop of 45 or more", mesas.len());
        assert!(sheer * 100 / mesas.len() >= 35, "only {sheer}/{} have a sheer drop of 45", mesas.len());
        assert!(biggest >= 100);
    }

    #[test]
    fn pillars_are_thick_run_floor_to_roof_and_flare() {
        let all = placed_in(3, -4000, 4000, -4000, 4000);
        let pillars = of_kind(&all, MassKind::Pillar);
        assert!(pillars.len() >= 100, "only {} pillars", pillars.len());
        let (mut mid_sum, mut top_sum, mut bot_sum) = (0, 0, 0);
        for p in &pillars {
            let (floor, roof) = (ground(p.m.x, p.m.z), roof_bottom(3, p.m.x, p.m.z));
            for y in floor + 1..roof {
                assert!(pillar_covers(3, p, p.m.x, p.m.z, y, floor, roof), "gap in a pillar at y {y}");
            }
            assert!(!pillar_covers(3, p, p.m.x, p.m.z, floor, floor, roof), "the pillar goes into the floor");
            let width = |y: i32| (-60..=60).filter(|dx| pillar_covers(3, p, p.m.x + dx, p.m.z, y, floor, roof)).count() as i32;
            let mid = width((floor + roof) / 2);
            assert!(mid >= 11, "a pillar only {mid} wide");
            mid_sum += mid; top_sum += width(roof - 2); bot_sum += width(floor + 2);
        }
        let n = pillars.len() as i32;
        println!("pillars {n}: width mid-way {}, near the roof {}, near the floor {}", mid_sum / n, top_sum / n, bot_sum / n);
        assert!(mid_sum / n >= 18, "pillars are thin: {} wide on average", mid_sum / n);
        assert!(top_sum * 10 / mid_sum >= 15, "pillars do not flare at the roof");
        assert!(bot_sum * 10 / mid_sum >= 11, "pillars do not flare at the floor");
    }

    #[test]
    fn a_fair_part_of_the_wastes_is_mountain_cliff_or_pillar() {
        let placed = placed_in(7, -1300, 1300, -1300, 1300);
        let (mut any, mut total) = (0, 0);
        let mut by = [0; 3];
        for iz in 0..210 {
            for ix in 0..210 {
                let (x, z) = (ix * 12 - 1260, iz * 12 - 1260);
                let (floor, roof) = (ground(x, z), roof_bottom(7, x, z));
                let r = rock_ranges(7, &placed, x, z, floor, roof);
                total += 1;
                if !r.is_empty() { any += 1; }
                for p in &placed {
                    let k = match p.m.kind { MassKind::Mountain => 0, MassKind::Mesa => 1, MassKind::Pillar => 2 };
                    if mass_top(7, p, x, z).is_some() || (p.m.kind == MassKind::Pillar && pillar_covers(7, p, x, z, roof - 2, floor, roof)) { by[k] = 1.max(by[k]); }
                }
            }
        }
        let pct = any * 100 / total;
        println!("{pct}% of the columns carry a mountain, cliff or pillar; kinds seen {by:?}");
        assert!((10..=40).contains(&pct), "{pct}% of the land is covered");
        assert_eq!(by, [1, 1, 1]);
    }

    #[test]
    fn the_fortress_grows_around_them() {
        let (mut empty, mut made, mut pieces) = (0, 0, 0);
        for seed in 0..14u64 {
            let (ox, oz) = ((seed as i32 * 713) % 1500 - 700, (seed as i32 * 1129) % 1500 - 700);
            let placed = placed_in(9, ox - BOUND - 160, ox + BOUND + 160, oz - BOUND - 160, oz + BOUND + 160);
            let blocked = |x: i32, z: i32| blocks_column(9, &placed, ox + x, oz + z);
            let l = fortress_avoiding(seed, &blocked);
            if l.pieces.is_empty() { empty += 1; continue; }
            made += 1;
            pieces += l.pieces.len();
            let mut all_ops: Vec<Op> = l.ops.iter().filter(|o| o.mat != Mat::Air).copied().collect();
            for pier in &l.piers { all_ops.extend(pier_ops(pier, ground(ox + pier.x, oz + pier.z))); }
            for op in all_ops {
                for z in op.from[2]..=op.to[2] {
                    for x in op.from[0]..=op.to[0] {
                        assert!(!blocked(x, z), "seed {seed}: fortress {:?} on a mountain at ({x}, {z})", op.mat);
                    }
                }
            }
        }
        println!("fortresses: {made} made, {empty} left out (start inside a mountain); {} pieces on average", pieces / made.max(1));
        assert!(made >= 8, "only {made} of 14 fortresses found room");
        assert!(pieces / made.max(1) >= 8);
    }

    #[test]
    fn nothing_blocks_a_fortress_where_there_are_no_masses() {
        let l = fortress_avoiding(3, &|_, _| false);
        assert_eq!(l.ops, fortress(3).ops);
        let none = fortress_avoiding(3, &|x, z| x.abs() < 8 && z.abs() < 8);
        assert!(none.pieces.is_empty(), "a tower on blocked ground");
    }

    #[test]
    fn ores_are_scattered_through_built_rock() {        let (mut quartz, mut gold, mut debris, mut n) = (0i32, 0i32, 0i32, 0i32);
        for y in 0..64 {
            for z in 0..16 {
                for x in 0..16 {
                    n += 1;
                    match ore_at(9, x, y, z) {
                        Some(Ore::Quartz) => quartz += 1,
                        Some(Ore::Gold) => gold += 1,
                        Some(Ore::Debris) => debris += 1,
                        None => {}
                    }
                }
            }
        }
        println!("ore in {n} blocks: {quartz} quartz, {gold} gold, {debris} ancient debris");
        assert!(quartz > gold && gold > debris && debris > 0);
        // about the density of the ore features
        assert!((quartz * 1000 / n - 6).abs() <= 1, "quartz {quartz} in {n}");
        assert!((gold * 1000 / n - 2).abs() <= 1, "gold {gold} in {n}");
    }

    // ---- hanging cliffs ----

    fn hanging_in(seed: u64, x0: i32, x1: i32, z0: i32, z1: i32) -> Vec<Hanging> {
        hangs_in(seed, x0, x1, z0, z1)
            .into_iter()
            .map(|m| hang(m, ground(m.x, m.z), roof_bottom(seed, m.x, m.z)))
            .collect()
    }

    #[test]
    fn hanging_cliffs_do_not_depend_on_the_window_you_ask_with() {
        let big = hangs_in(5, -3000, 3000, -3000, 3000);
        assert!(big.len() > 100);
        for (x0, x1, z0, z1) in [(-300, -100, 50, 400), (1000, 1010, -20, 20), (-2900, -2500, -2900, 100)] {
            let small = hangs_in(5, x0, x1, z0, z1);
            for m in &big {
                let f = hang_footprint(m);
                let touches = m.x + f >= x0 && m.x - f <= x1 && m.z + f >= z0 && m.z - f <= z1;
                assert_eq!(touches, small.contains(m), "{m:?} in window {x0}..{x1} x {z0}..{z1}");
            }
        }
        assert_ne!(hangs_in(5, -2000, 2000, -2000, 2000), hangs_in(6, -2000, 2000, -2000, 2000));
    }

    #[test]
    fn hanging_cliffs_come_in_every_size() {
        let all = hanging_in(5, -4000, 4000, -4000, 4000);
        let (mut smallest, mut largest, mut longest) = (i32::MAX, 0, 0);
        for p in &all {
            smallest = smallest.min(p.h.r);
            largest = largest.max(p.h.r);
            longest = longest.max(p.h.len);
        }
        println!("hanging cliffs {}: radius {}..{}, longest {}", all.len(), smallest, largest, longest);
        assert!(smallest <= 4, "nothing small");
        assert!(largest >= 30, "nothing big: {largest}");
        assert!(longest >= 90, "nothing long: {longest}");
    }

    #[test]
    fn a_hanging_cliff_is_joined_to_the_roof_and_narrows_with_depth() {
        let all = hanging_in(5, -3000, 3000, -3000, 3000);
        let p = all.iter().find(|p| p.h.r > 25 && p.h.len > 40).expect("a big one");
        let roof = p.roof;
        assert!(hang_covers(5, p, p.h.x, p.h.z, roof, roof - 1), "it does not touch the roof");
        // no gap: it runs from the roof down to its lowest block
        let mut lowest = roof - 1;
        while hang_covers(5, p, p.h.x, p.h.z, roof, lowest - 1) {
            lowest -= 1;
        }
        for y in lowest..roof {
            assert!(hang_covers(5, p, p.h.x, p.h.z, roof, y), "gap at {y}");
        }
        // and it is wider just under the roof than half-way down
        let width = |d: i32| {
            (-80..=80)
                .filter(|dx| {
                    let x = p.h.x + dx;
                    let r = roof_bottom(5, x, p.h.z);
                    hang_covers(5, p, x, p.h.z, r, r - d)
                })
                .count()
        };
        let (top, mid) = (width(2), width(p.h.len / 2));
        println!("a hanging cliff r {} len {}: {top} wide at the roof, {mid} half-way", p.h.r, p.h.len);
        assert!(top > mid, "it does not narrow: {top} at the roof, {mid} half-way");
        assert!(top >= 20);
    }

    #[test]
    fn lavafalls_run_from_roof_to_floor() {
        for seed in 0..40u64 {
            let (x, z) = ((seed as i32 * 97) % 500, (seed as i32 * 61) % 500);
            let g = ground(x, z);
            let ops = lavafall(seed, x, z, g, 100, &ground).unwrap();
            let mut v = Vox::default();
            v.apply(&ops);
            for y in g + 1..=100 {
                assert_eq!(v.get(x, y, z), Some(Mat::Lava), "seed {seed}: gap at y {y}");
            }
            assert_eq!(v.get(x, g, z), Some(Mat::Lava));
        }
        assert!(lavafall(1, 0, 0, 60, 64, &ground).is_none(), "no room for a fall");
    }
}
