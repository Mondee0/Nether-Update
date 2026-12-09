//! Nether fortresses, big lava lakes and lavafalls for the `nether` mod.
//!
//! Everything is laid out by plain functions in `layout.rs` (tested offline); this file registers
//! them as features of the Nether and turns each material into a block.
//!
//! The only names it relies on from your nether mod are the dimension `nether:nether`, the biome
//! `nether:nether_wastes` and the blocks listed below. If any is spelled differently in your
//! source, change it here (they are all at the top).

use weft_sdk::*;

mod layout;
use layout::{Mat, Op, BOUND, TOP};
pub use layout::lava_top;

// Merged into the `nether` mod: `lib.rs` calls `fortress::register` from its `init`.

// ---- names from other mods: change these if your nether mod calls them something else ----------
static NETHER: Dimension = Dimension::named("nether:nether");
const WASTES: &str = "nether:nether_wastes";
static BRICKS: Block = Block::named("nether:nether_bricks");
static CRACKED: Block = Block::named("nether:cracked_nether_bricks");
static CHISELED: Block = Block::named("nether:chiseled_nether_bricks");
static MAGMA: Block = Block::named("nether:magma_block");
static SPAWNER: Block = Block::named("nether:spawner");
static LAVA: Block = Block::named("base:lava");
static ROCK: Block = Block::named("nether:netherrack");
static BEDROCK: Block = Block::named("nether:bedrock");
static QUARTZ_ORE: Block = Block::named("nether:nether_quartz_ore");
static GOLD_ORE: Block = Block::named("nether:nether_gold_ore");
static DEBRIS: Block = Block::named("nether:ancient_debris");

// ---- what this mod adds --------------------------------------------------------------------------
static FORTRESS: Feature = Feature::named("fortress");
static LAVA_LAKE: Feature = Feature::named("lava_lake");
static WASTES_BIOME: Biome = Biome::named(WASTES);

/// The whole floor of the Nether Wastes is a lava sea, so separate lakes would only be dug into
/// it. Set this to `true` to have the big lakes as well (they dig their own deeper bowls).
const LAKES: bool = false;
static LAVAFALL: Feature = Feature::named("lavafall");

pub fn register(r: &mut Registry) {
    // A much taller Nether: cubes 0 to TOP_CUBE (blocks 0 to 335 instead of 127). The generator of
    // your nether mod still makes its low roof and, above it, solid rock; the decoration below
    // cuts the old roof away, empties the space and builds the new roof far higher.
    r.edit(&NETHER).height_cubes(0, layout::TOP_CUBE);

    // One fortress per 420 x 420 square, six squares in ten. Starts anywhere: it floats at y 72
    // over lava, hills and caves alike, so no ground is asked for. It outranks the lava features,
    // so they keep clear of it.
    r.feature(&FORTRESS)
        .dimension(&NETHER)
        .spacing(420)
        .chance(0.6)
        .y(0, 127)
        .over_water()
        .over_caves()
        .priority(2)
        .reach(BOUND + 12)
        .reach_y(TOP - 32 + 4, 71 - layout::FLOOR_MIN + 2)
        .plan(fortress_plan);

    // Big lakes of lava standing on the floor of the Nether Wastes (off: see LAKES).
    if LAKES {
        r.feature(&LAVA_LAKE)
            .dimension(&NETHER)
            .biome(WASTES)
            .spacing(170)
            .chance(0.55)
            .y(0, 127)
            .over_water()
            .over_caves()
            .reach(100)
            .reach_y(48, 66)
            .plan(lake_plan);
    }

    // On every cube, after the other features, in this order: the high ceiling and the cliffs
    // hanging from it, the mountains, cliffs and pillars of the Nether Wastes, and the lava sea
    // over the floor of the whole Nether Wastes. One callback, so that the order is fixed.
    r.decoration(shape_world).dimension(&NETHER);

    // Lava pouring from the roof of the Nether Wastes.
    r.feature(&LAVAFALL)
        .dimension(&NETHER)
        .biome(WASTES)
        .spacing(64)
        .chance(0.35)
        .y(0, 127)
        .over_water()
        .over_caves()
        .reach(6)
        .reach_y(layout::ROOF_BASE + layout::ROOF_WOBBLE + 4 - 32, 4)
        .plan(lavafall_plan);
}

/// The block for a material; one that is missing in the loaded game falls back to nether bricks
/// (lava and air always exist) so a misspelled name shows up as plain bricks, not as a crash.
fn state(m: Mat) -> u32 {
    let or_bricks = |b: &Block| {
        let id = b.id();
        if id == u32::MAX { BRICKS.id() } else { id }
    };
    match m {
        Mat::Air => 0,
        Mat::Brick => BRICKS.id(),
        Mat::Cracked => or_bricks(&CRACKED),
        Mat::Chiseled => or_bricks(&CHISELED),
        Mat::Magma => or_bricks(&MAGMA),
        Mat::Spawner => or_bricks(&SPAWNER),
        Mat::Lava => LAVA.id(),
    }
}

fn put(p: &mut Plan, op: &Op, dx: i32, dz: i32) {
    p.fill(
        [op.from[0] + dx, op.from[1], op.from[2] + dz],
        [op.to[0] + dx, op.to[1], op.to[2] + dz],
        state(op.mat),
    );
}

/// A block of rock this mod builds, with the ores that grow in it: the ore features have already
/// run when the roof and the masses are made, so they are scattered here (see `layout::ore_at`).
fn rock_at(seed: u64, x: i32, y: i32, z: i32, rock: u32) -> u32 {
    match layout::ore_at(seed, x, y, z) {
        Some(layout::Ore::Quartz) => QUARTZ_ORE.id(),
        Some(layout::Ore::Gold) => GOLD_ORE.id(),
        Some(layout::Ore::Debris) => DEBRIS.id(),
        None => rock,
    }
}

/// Everything that is done to every cube, in order.
fn shape_world(g: &mut Gen) {
    raise_roof(g);
    hang_cliffs(g);
    mountains(g);
    lava_sea(g);
    // last, so nothing can flood the spawn pad or leave it over lava
    crate::worldgen::safe_spawn(g);
}

/// The masses of the Nether Wastes in a box: those whose centre is in that biome, with the floor and
/// roof at their centres. `column` gives the height and biome of a column.
fn place_all(seed: u64, bx: (i32, i32, i32, i32), column: &dyn Fn(i32, i32) -> (i32, u32)) -> Vec<layout::Placed> {
    let wastes = WASTES_BIOME.id();
    layout::masses_in(seed, bx.0, bx.1, bx.2, bx.3)
        .into_iter()
        .filter_map(|m| {
            let (height, biome) = column(m.x, m.z);
            (biome == wastes).then(|| layout::place(m, height, layout::roof_bottom(seed, m.x, m.z)))
        })
        .collect()
}

/// The hanging cliffs of the Nether Wastes in a box, with the floor and roof at their centres:
/// those whose centre is in that biome. `column` gives the height and biome of a column.
fn hang_all(seed: u64, bx: (i32, i32, i32, i32), column: &dyn Fn(i32, i32) -> (i32, u32)) -> Vec<layout::Hanging> {
    let wastes = WASTES_BIOME.id();
    layout::hangs_in(seed, bx.0, bx.1, bx.2, bx.3)
        .into_iter()
        .filter_map(|h| {
            let (height, biome) = column(h.x, h.z);
            (biome == wastes).then(|| layout::hang(h, height, layout::roof_bottom(seed, h.x, h.z)))
        })
        .collect()
}

/// Mountains, cliffs and pillars: netherrack from the floor up (see `layout::rock_ranges`).
fn mountains(g: &mut Gen) {
    let o = g.origin();
    // they stand on the floor (y 31 and up) and end in the roof
    if o.y + 15 < 32 || o.y > layout::ROOF_BASE + layout::ROOF_WOBBLE + 2 {
        return;
    }
    let seed = g.seed();
    let placed = {
        let view = g.view();
        place_all(seed, (o.x, o.x + 15, o.z, o.z + 15), &|x, z| {
            let c = view.column(x, z);
            (c.height, c.biome)
        })
    };
    if placed.is_empty() {
        return;
    }
    let Some(&cols) = g.columns() else { return };
    let rock = ROCK.id();
    for z in 0..16usize {
        for x in 0..16usize {
            let (wx, wz) = (o.x + x as i32, o.z + z as i32);
            let roof = layout::roof_bottom(seed, wx, wz);
            for (lo, hi) in layout::rock_ranges(seed, &placed, wx, wz, cols[z * 16 + x].height, roof) {
                for y in lo.max(o.y)..=hi.min(o.y + 15) {
                    g.set(x, (y - o.y) as usize, z, rock_at(seed, wx, y, wz, rock));
                }
            }
        }
    }
}

/// The high ceiling: cuts the old roof of your nether mod away, empties the rock the generator makes
/// above it, and builds the new roof (see `layout::raise_cube`).
fn raise_roof(g: &mut Gen) {
    let o = g.origin();
    if o.y + 15 < layout::OLD_ROOF_MIN {
        return;
    }
    let ids = layout::Ids { lava: LAVA.id(), rock: ROCK.id(), bedrock: BEDROCK.id() };
    let seed = g.seed();
    let writes = {
        let read = |x: i32, y: i32, z: i32| g.read([x, y, z]);
        layout::raise_cube(seed, [o.x, o.y, o.z], &read, ids)
    };
    for (i, state) in writes {
        let (x, y, z) = (i & 15, i >> 8, (i >> 4) & 15);
        let state = if state == ids.rock {
            rock_at(seed, o.x + x as i32, o.y + y as i32, o.z + z as i32, state)
        } else {
            state
        };
        g.set(x, y, z, state);
    }
}

/// Lava from the floor up, `layout::LAVA_DEPTH` blocks, in every column of the Nether Wastes.
fn lava_sea(g: &mut Gen) {
    let o = g.origin();
    // the floor is at y 31..=70, so no cube outside 32..=LAVA_TOP has anything to do
    if o.y > layout::LAVA_TOP || o.y + 15 < 32 {
        return;
    }
    let Some(&cols) = g.columns() else { return };
    let (wastes, lava) = (WASTES_BIOME.id(), LAVA.id());
    for z in 0..16usize {
        for x in 0..16usize {
            let col = cols[z * 16 + x];
            if col.biome != wastes {
                continue;
            }
            if let Some((lo, hi)) = layout::lava_in_cube(col.height, o.y) {
                for y in lo..=hi {
                    if g.get(x, y, z) == 0 {
                        g.set(x, y, z, lava);
                    }
                }
            }
        }
    }
}

/// Cliffs hanging from the raised roof of the Nether Wastes (see `layout::hang_covers`).
fn hang_cliffs(g: &mut Gen) {
    let o = g.origin();
    // they hang from the roof, whose underside is ROOF_BASE give or take ROOF_WOBBLE, and their
    // tips never go under the floor
    if o.y + 15 < 32 || o.y > layout::ROOF_BASE + layout::ROOF_WOBBLE + 2 {
        return;
    }
    let seed = g.seed();
    let hangs = {
        let view = g.view();
        hang_all(seed, (o.x, o.x + 15, o.z, o.z + 15), &|x, z| {
            let c = view.column(x, z);
            (c.height, c.biome)
        })
    };
    if hangs.is_empty() {
        return;
    }
    let rock = ROCK.id();
    for z in 0..16usize {
        for x in 0..16usize {
            let (wx, wz) = (o.x + x as i32, o.z + z as i32);
            let roof = layout::roof_bottom(seed, wx, wz);
            for y in o.y..=o.y + 15 {
                if hangs.iter().any(|p| layout::hang_covers(seed, p, wx, wz, roof, y)) {
                    g.set(x, (y - o.y) as usize, z, rock_at(seed, wx, y, wz, rock));
                }
            }
        }
    }
}

fn fortress_plan(p: &mut Plan) {
    let at = p.pos();
    let seed = p.seed();
    // mountains, cliffs and pillars of the Nether Wastes in reach: the fortress grows around them
    let placed = place_all(seed, (at.x - BOUND - 4, at.x + BOUND + 4, at.z - BOUND - 4, at.z + BOUND + 4), &|x, z| {
        let c = p.ground(x, z);
        (c.height, c.biome)
    });
    // and under the cliffs hanging from the roof, which would bury it
    let hangs = hang_all(seed, (at.x - BOUND - 4, at.x + BOUND + 4, at.z - BOUND - 4, at.z + BOUND + 4), &|x, z| {
        let c = p.ground(x, z);
        (c.height, c.biome)
    });
    let blocked = |x: i32, z: i32| {
        layout::blocks_column(seed, &placed, at.x + x, at.z + z)
            || layout::hang_blocks_column(seed, &hangs, at.x + x, at.z + z, TOP)
    };
    let l = layout::fortress_avoiding(p.random(), &blocked);
    if l.pieces.is_empty() {
        return; // the first tower would stand inside a mountain
    }
    // pillars stand on the terrain's reference ground (trees and the like do not count)
    let piers: Vec<Vec<Op>> = l
        .piers
        .iter()
        .map(|pier| layout::pier_ops(pier, p.ground(at.x + pier.x, at.z + pier.z).height))
        .collect();
    for op in &l.ops {
        put(p, op, at.x, at.z);
    }
    for ops in &piers {
        for op in ops {
            put(p, op, at.x, at.z);
        }
    }
}

fn lake_plan(p: &mut Plan) {
    let at = p.pos();
    let ops = {
        let ground = |x: i32, z: i32| p.ground(x, z).height;
        layout::lake(p.random(), at.x, at.z, &ground)
    };
    for op in ops.iter().flatten() {
        put(p, op, 0, 0);
    }
}

fn lavafall_plan(p: &mut Plan) {
    let at = p.pos();
    let g = at.y - 1; // the start is the block above the ground
    let roof = layout::roof_bottom(p.seed(), at.x, at.z);
    let ops = {
        let ground = |x: i32, z: i32| p.ground(x, z).height;
        layout::lavafall(p.random(), at.x, at.z, g, roof - 1, &ground)
    };
    for op in ops.iter().flatten() {
        put(p, op, 0, 0);
    }
}

