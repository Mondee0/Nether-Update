//! A hand-written, deterministic Nether generator, plus its biomes and ores.
//! Everything here is a pure function of (seed, position), as Weft's generation requires.
use weft_sdk::*;
use weft_sdk::noise::{self, fixed};

use crate::blocks::*;
use crate::NETHER;

/// Top of the great lava ocean.
const LAVA_SEA: i32 = 31;

pub static WASTES: Biome = Biome::named("nether_wastes");
pub static CRIMSON: Biome = Biome::named("crimson_forest");
pub static WARPED: Biome = Biome::named("warped_forest");
pub static SOUL_VALLEY: Biome = Biome::named("soul_sand_valley");
pub static BASALT_DELTAS: Biome = Biome::named("basalt_deltas");

const SALT_SURFACE: u64 = 0x53A1;
const SALT_BASIN: u64 = 0xBA51;
const SALT_CEIL: u64 = 0xCE11;
const SALT_WALL: u64 = 0x7A11;
const SALT_ISLAND: u64 = 0x1A7A;
const SALT_GLOW: u64 = 0x6710;
const SALT_FUNGUS: u64 = 0xF0F1;
const SALT_SPIRE: u64 = 0xF0F2;
const SALT_FOSSIL: u64 = 0xF0F3;
const SALT_COLUMN: u64 = 0xF0F4;
const SALT_DELTA: u64 = 0xF0F5;
const SALT_SOUL: u64 = 0xF0F6;
const SALT_SPIKE: u64 = 0xF0F7;
const SALT_DEBRIS: u64 = 0xF0F8;

pub fn register(r: &mut Registry) {
    r.biome(&WASTES).tag("nether").tag("spawn_biome").surface("netherrack", "netherrack", 0);
    r.biome(&CRIMSON).tag("nether").tag("nylium").surface("crimson_nylium", "netherrack", 2);
    r.biome(&WARPED).tag("nether").tag("nylium").surface("warped_nylium", "netherrack", 2);
    r.biome(&SOUL_VALLEY).tag("nether").tag("soulsand").surface("soul_sand", "soul_soil", 3);
    r.biome(&BASALT_DELTAS).tag("nether").surface("basalt", "blackstone", 3);

    // Nether quartz is found all through the rock.
    r.ore(&NETHER_QUARTZ_ORE)
        .dimension(&NETHER)
        .y(33, 120)
        .per_cube(3)
        .vein_size(8)
        .replaces("nether:netherrack")
        .exposed(0.4);
    // Nether gold ore is a little rarer.
    r.ore(&NETHER_GOLD_ORE)
        .dimension(&NETHER)
        .y(33, 100)
        .per_cube(2)
        .vein_size(5)
        .replaces("nether:netherrack");
    // Ancient debris is placed directly by `generate` at a fixed per-block chance, so its
    // frequency is ~0.004% of a Nether chunk (about 1.3 blocks) rather than a per-cube vein.
}

/// Biomes come from the vanilla-style temperature/humidity layout in `nether_biomes.rs`.
/// Every biome decision (features, structures, the column callback) goes through this one
/// function, so the blocks and the biome the engine reports always agree. The returned index
/// is the generator's existing one: 0 wastes, 1 crimson, 2 warped, 3 soul, 4 deltas.
fn biome_index(seed: u64, x: i32, z: i32) -> usize {
    use crate::nether_biomes::{biome_at, NetherBiome};
    match biome_at(seed, x, z) {
        NetherBiome::Wastes => 0,
        NetherBiome::CrimsonForest => 1,
        NetherBiome::WarpedForest => 2,
        NetherBiome::SoulSandValley => 3,
        NetherBiome::BasaltDeltas => 4,
    }
}

/// The top solid block of the main cavern floor. Broad basins drop it to the lava ocean so
/// that lakes glow between the rocks, as they do in the Nether.
fn floor_y(seed: u64, x: i32, z: i32) -> i32 {
    let s = fixed::seed32(seed, SALT_SURFACE);
    let a = fixed::fbm(s, x * 16, z * 16, 16 * 140, 3);
    let b = fixed::fbm(s.wrapping_add(7919), x * 16, z * 16, 16 * 45, 2);
    let base = 46 + a / 420 + b / 700;
    let basin = fixed::fbm(fixed::seed32(seed, SALT_BASIN), x * 16, z * 16, 16 * 90, 2);
    (base - basin.max(0) / 110).clamp(LAVA_SEA, 70)
}

/// The underside of the great cavern's roof, high and uneven.
fn ceiling_y(seed: u64, x: i32, z: i32) -> i32 {
    let s = fixed::seed32(seed, SALT_CEIL);
    let a = fixed::fbm(s, x * 16, z * 16, 16 * 70, 3);
    let b = fixed::fbm(s.wrapping_add(331), x * 16, z * 16, 16 * 23, 2);
    (108 + a / 260 + b / 800).clamp(86, 124)
}

/// Is this a rocky island or wall inside the otherwise open cavern?
fn is_rock(seed: u64, x: i32, y: i32, z: i32, salt: u32) -> bool {
    let q = [x * 16, y * 16, z * 16];
    let blob = fixed::perlin3(fixed::seed32(seed, SALT_ISLAND), q[0], q[1], q[2], 16 * 24, 16 * 18, 16 * 24);
    if blob > 1300 {
        return true;
    }
    let wall = fixed::perlin3(salt, q[0], q[1], q[2], 16 * 46, 16 * 40, 16 * 46);
    wall > 1550
}

/// Where the spawn pad is, in the axis column of the world.
pub const SPAWN_X: i32 = 8;
pub const SPAWN_Z: i32 = 8;

/// Where the player first stands: on the floor at the axis point, or on a platform above the
/// lava sea - never inside it.
pub fn spawn_y(seed: u64) -> i32 {
    let floor = floor_y(seed, SPAWN_X, SPAWN_Z);
    let lava_top = crate::fortress::lava_top(floor).unwrap_or(floor);
    floor.max(LAVA_SEA + 1).max(lava_top + 1)
}

/// The spawn pad made safe after everything else has run: netherrack under the player from the
/// bottom up, and no lava over the pad. The generator carves the pad and a dome of air above it
/// early, but features (lavafalls) and decorations (the lava sea, mountains) run after that and
/// can flood the dome, so the guarantee is repeated last.
pub fn safe_spawn(g: &mut Gen) {
    let o = g.origin();
    // the 9 x 9 pad and the dome above it are all in the cube at column 0, 0
    if o.x != 0 || o.z != 0 {
        return;
    }
    let sy = spawn_y(g.seed());
    if o.y > sy + 28 {
        return;
    }
    let (rock, lava) = (NETHERRACK.id(), BASE_LAVA.id());
    for z in 0..16usize {
        for x in 0..16usize {
            let (dx, dz) = (x as i32 - SPAWN_X, z as i32 - SPAWN_Z);
            let pad = dx.abs() <= 4 && dz.abs() <= 4;
            let dome = dx * dx + dz * dz <= 7 * 7;
            if !pad && !dome {
                continue;
            }
            for y in 0..16usize {
                let wy = o.y + y as i32;
                let state = g.get(x, y, z);
                if pad && wy <= sy {
                    // the ground under the player is always netherrack (the pad's top too)
                    if state != rock {
                        g.set(x, y, z, rock);
                    }
                } else if dome && wy > sy && wy <= sy + 28 && state == lava {
                    // never lava anywhere over the pad, so arrivals never land in it
                    g.set(x, y, z, 0);
                }
            }
        }
    }
}

/// A block belonging to one of the Nether's structures, if `(wx,wy,wz)` is on its footprint.
fn structure_block(seed: u64, wx: i32, wy: i32, wz: i32) -> Option<u32> {
    let spacing = 128;
    let ox = wx.div_euclid(spacing) * spacing;
    let oz = wz.div_euclid(spacing) * spacing;
    let oy = floor_y(seed, ox, oz);
    if oy <= LAVA_SEA + 1 {
        return None;
    }
    let biome = biome_index(seed, ox, oz);
    // The lava sea of the Nether Wastes lies over its floor: no structure inside it.
    if biome == 0 && crate::fortress::lava_top(oy).is_some_and(|top| top > oy) {
        return None;
    }
    let rx = wx - ox;
    let ry = wy - oy;
    let rz = wz - oz;
    let h = noise::hash(seed, ox as i64, 9, oz as i64);

    // Pick a structure type allowed in this biome.
    let stype = match biome {
        3 => 2, // soul sand valley -> fossil
        4 => (h % 2) as i32 + 1, // basalt deltas -> fortress or bastion
        2 => 0, // warped forest -> ruined portal
        _ => (h % 3) as i32, // wastes/crimson -> ruin/fortress/bastion
    };

    match stype {
        // 0: Ruined portal (obsidian frame with portal inside).
        0 => {
            if !(0..=4).contains(&rx) || !(0..=4).contains(&rz) || !(0..=3).contains(&ry) {
                return None;
            }
            let frame = rx == 0 || rx == 4 || rz == 0 || rz == 4;
            let interior = (1..=3).contains(&rx) && (1..=2).contains(&rz) && (1..=2).contains(&ry);
            if frame && ry <= 3 {
                Some(BASE_OBSIDIAN.id())
            } else if interior {
                Some(PORTAL.id())
            } else {
                None
            }
        }
        // 1: Nether fortress (nether brick platform with pillars).
        1 => {
            if !(0..=6).contains(&rx) || !(0..=4).contains(&rz) || !(0..=4).contains(&ry) {
                return None;
            }
            let floor = ry == 0 && (0..=6).contains(&rx) && (0..=4).contains(&rz);
            let pillar = ry >= 1 && ry <= 4 && ((rx == 0 || rx == 6) && (rz == 0 || rz == 4));
            let corridor = ry == 0 && rz >= 1 && rz <= 3 && (rx == 0 || rx == 6);
            if floor || corridor {
                Some(NETHER_BRICKS.id())
            } else if pillar {
                Some(NETHER_BRICKS.id())
            } else {
                None
            }
        }
        // 2: Nether fossil (bone block ribcage).
        2 => {
            if !(0..=6).contains(&rx) || !(0..=4).contains(&rz) || !(0..=1).contains(&ry) {
                return None;
            }
            let spine = ry == 0 && rz == 2 && (0..=6).contains(&rx);
            let rib = ry <= 1 && (rx == 1 || rx == 3 || rx == 5) && (rz == 1 || rz == 3);
            if spine || rib {
                Some(BONE_BLOCK.id())
            } else {
                None
            }
        }
        // 3: Bastion remnant (blackstone building with gold).
        3 => {
            if !(0..=4).contains(&rx) || !(0..=4).contains(&rz) || !(0..=3).contains(&ry) {
                return None;
            }
            let wall = ry >= 1 && ry <= 3 && (rx == 0 || rx == 4 || rz == 0 || rz == 4);
            let floor = ry == 0;
            let gold = ry == 1 && rx == 2 && rz == 2;
            if wall || floor {
                Some(BLACKSTONE.id())
            } else if gold {
                Some(Block::named("base:gold_block").id())
            } else {
                None
            }
        }
        _ => None,
    }
}

// The larger, repetitive features (huge fungi, spires, fossils, basalt columns) are laid on
// grids and tested analytically, so each cube can place its share without reading neighbours.
const F_CRIMSON: u8 = 0;
const F_WARPED: u8 = 1;
const F_SPIRE: u8 = 2;
const F_SOUL_SPIRE: u8 = 3;
const F_FOSSIL: u8 = 4;
const F_COLUMN: u8 = 5;

#[derive(Clone, Copy)]
struct Feat {
    kind: u8,
    x: i32,
    z: i32,
    ground: i32,
    height: i32,
    /// Half-width for spires and columns; length for fossils.
    len: i32,
    hash: u64,
    along_x: bool,
}

/// Every grid feature whose bounding box can touch the cube at `o`.
fn features(seed: u64, o: BlockPos) -> Vec<Feat> {
    let mut out = Vec::new();
    let (x0, x1) = (o.x, o.x + 15);
    let (z0, z1) = (o.z, o.z + 15);

    // Huge crimson and warped fungi fill their forests.
    {
        const S: i32 = 13;
        const M: i32 = 7;
        for cx in (x0 - M).div_euclid(S)..=(x1 + M).div_euclid(S) {
            for cz in (z0 - M).div_euclid(S)..=(z1 + M).div_euclid(S) {
                let h = noise::hash(seed ^ SALT_FUNGUS, cx as i64, 9, cz as i64);
                if h % 100 >= 70 {
                    continue;
                }
                let ox = cx * S + 3 + ((h >> 8) % 7) as i32;
                let oz = cz * S + 3 + ((h >> 16) % 7) as i32;
                if ox + 6 < x0 || ox - 6 > x1 || oz + 6 < z0 || oz - 6 > z1 {
                    continue;
                }
                let b = biome_index(seed, ox, oz);
                if b != 1 && b != 2 {
                    continue;
                }
                let ground = floor_y(seed, ox, oz);
                if ground <= LAVA_SEA + 1 {
                    continue;
                }
                let height = 9 + ((h >> 24) % 8) as i32;
                out.push(Feat {
                    kind: if b == 1 { F_CRIMSON } else { F_WARPED },
                    x: ox,
                    z: oz,
                    ground,
                    height,
                    len: 0,
                    hash: h,
                    along_x: false,
                });
            }
        }
    }

    // Tall netherrack spires, the landmarks of the Nether Wastes.
    {
        const S: i32 = 25;
        const M: i32 = 3;
        for cx in (x0 - M).div_euclid(S)..=(x1 + M).div_euclid(S) {
            for cz in (z0 - M).div_euclid(S)..=(z1 + M).div_euclid(S) {
                let h = noise::hash(seed ^ SALT_SPIRE, cx as i64, 17, cz as i64);
                if h % 100 >= 48 {
                    continue;
                }
                let ox = cx * S + 4 + ((h >> 8) % 17) as i32;
                let oz = cz * S + 4 + ((h >> 16) % 17) as i32;
                if ox + 3 < x0 || ox - 3 > x1 || oz + 3 < z0 || oz - 3 > z1 {
                    continue;
                }
                if biome_index(seed, ox, oz) != 0 {
                    continue;
                }
                let ground = floor_y(seed, ox, oz);
                if ground <= LAVA_SEA + 1 {
                    continue;
                }
                let height = 10 + ((h >> 24) % 24) as i32;
                let len = if (h >> 32) % 4 == 0 { 3 } else { 1 + ((h >> 35) % 2) as i32 };
                out.push(Feat { kind: F_SPIRE, x: ox, z: oz, ground, height, len, hash: h, along_x: false });
            }
        }
    }

    // Thin basalt pillars and long bone fossils of the Soul Sand Valley.
    {
        const S: i32 = 17;
        const M: i32 = 2;
        for cx in (x0 - M).div_euclid(S)..=(x1 + M).div_euclid(S) {
            for cz in (z0 - M).div_euclid(S)..=(z1 + M).div_euclid(S) {
                let h = noise::hash(seed ^ SALT_SPIRE, cx as i64, 33, cz as i64);
                if h % 100 >= 42 {
                    continue;
                }
                let ox = cx * S + 3 + ((h >> 8) % 11) as i32;
                let oz = cz * S + 3 + ((h >> 16) % 11) as i32;
                if ox + 2 < x0 || ox - 2 > x1 || oz + 2 < z0 || oz - 2 > z1 {
                    continue;
                }
                if biome_index(seed, ox, oz) != 3 {
                    continue;
                }
                let ground = floor_y(seed, ox, oz);
                if ground <= LAVA_SEA + 1 {
                    continue;
                }
                let height = 7 + ((h >> 24) % 18) as i32;
                let len = if (h >> 32) % 5 == 0 { 2 } else { 1 };
                out.push(Feat { kind: F_SOUL_SPIRE, x: ox, z: oz, ground, height, len, hash: h, along_x: false });
            }
        }
    }
    {
        const S: i32 = 42;
        const M: i32 = 12;
        for cx in (x0 - M).div_euclid(S)..=(x1 + M).div_euclid(S) {
            for cz in (z0 - M).div_euclid(S)..=(z1 + M).div_euclid(S) {
                let h = noise::hash(seed ^ SALT_FOSSIL, cx as i64, 23, cz as i64);
                if h % 100 >= 52 {
                    continue;
                }
                let ox = cx * S + 10 + ((h >> 8) % 22) as i32;
                let oz = cz * S + 10 + ((h >> 16) % 22) as i32;
                if ox + 12 < x0 || ox - 12 > x1 || oz + 12 < z0 || oz - 12 > z1 {
                    continue;
                }
                if biome_index(seed, ox, oz) != 3 {
                    continue;
                }
                let ground = floor_y(seed, ox, oz);
                if ground <= LAVA_SEA + 1 {
                    continue;
                }
                let len = 8 + ((h >> 24) % 5) as i32;
                out.push(Feat {
                    kind: F_FOSSIL,
                    x: ox,
                    z: oz,
                    ground,
                    height: 4,
                    len,
                    hash: h,
                    along_x: (h >> 32) & 1 == 0,
                });
            }
        }
    }

    // Jagged basalt columns of every height across the deltas.
    {
        const S: i32 = 6;
        const M: i32 = 2;
        for cx in (x0 - M).div_euclid(S)..=(x1 + M).div_euclid(S) {
            for cz in (z0 - M).div_euclid(S)..=(z1 + M).div_euclid(S) {
                let h = noise::hash(seed ^ SALT_COLUMN, cx as i64, 41, cz as i64);
                if h % 100 >= 68 {
                    continue;
                }
                let ox = cx * S + (h % 6) as i32;
                let oz = cz * S + ((h >> 4) % 6) as i32;
                if ox + 2 < x0 || ox - 2 > x1 || oz + 2 < z0 || oz - 2 > z1 {
                    continue;
                }
                if biome_index(seed, ox, oz) != 4 {
                    continue;
                }
                let ground = floor_y(seed, ox, oz);
                if ground <= LAVA_SEA + 1 {
                    continue;
                }
                let width = 1 + ((h >> 8) % 2) as i32;
                let height = 2 + ((h >> 12) % 18) as i32;
                out.push(Feat { kind: F_COLUMN, x: ox, z: oz, ground, height, len: width, hash: h, along_x: false });
            }
        }
    }

    out
}

/// The block of `(wx, wy, wz)` for the first feature covering it, if any.
fn feature_block(feats: &[Feat], seed: u64, wx: i32, wy: i32, wz: i32, id: &Ids) -> Option<u32> {
    for f in feats {
        let dx = wx - f.x;
        let dz = wz - f.z;
        let dy = wy - f.ground - 1;
        match f.kind {
            F_CRIMSON | F_WARPED => {
                if dy < 0 || dy > f.height + 4 || dx.abs() > 6 || dz.abs() > 6 {
                    continue;
                }
                let (stem, wart) = if f.kind == F_CRIMSON {
                    (id.crimson_stem, id.nether_wart_block)
                } else {
                    (id.warped_stem, id.warped_wart_block)
                };
                if dy < f.height - 2 {
                    if dx * dx + dz * dz <= 2 {
                        return Some(stem);
                    }
                    continue;
                }
                let ly = dy - (f.height - 2);
                if !(0..=6).contains(&ly) {
                    continue;
                }
                let base = [3, 5, 5, 5, 4, 3, 1][ly as usize];
                let hw = base + ((f.hash >> (8 + ly as u32 * 2)) & 1) as i32;
                let ax = dx.abs();
                let az = dz.abs();
                if ax > hw || az > hw {
                    continue;
                }
                // Ragged edges and clipped corners make the wart caps look grown.
                if (ax == hw || az == hw)
                    && noise::hash(seed ^ SALT_FUNGUS, wx as i64, wy as i64, wz as i64) % 3 == 0
                {
                    continue;
                }
                if ax == hw && az == hw {
                    continue;
                }
                let glow = noise::hash(seed ^ SALT_GLOW, (wx >> 1) as i64, (wy >> 1) as i64, (wz >> 1) as i64);
                return Some(if glow % 19 == 0 { id.shroomlight } else { wart });
            }
            F_SPIRE => {
                if dy < 0 || dy >= f.height || dx.abs() > f.len || dz.abs() > f.len {
                    continue;
                }
                let w = if dy < f.height / 3 {
                    f.len
                } else if dy < 2 * f.height / 3 {
                    (f.len + 1) / 2
                } else {
                    1
                };
                let ax = dx.abs();
                let az = dz.abs();
                if ax <= w && az <= w && !(ax == w && az == w && dy >= f.height / 3) {
                    return Some(id.netherrack);
                }
            }
            F_SOUL_SPIRE => {
                if dy < 0 || dy >= f.height || dx.abs() > 1 || dz.abs() > 1 {
                    continue;
                }
                if dx.abs() + dz.abs() <= f.len - 1 {
                    return Some(id.basalt);
                }
            }
            F_FOSSIL => {
                let dy = wy - f.ground;
                if dy < 0 || dy > 5 {
                    continue;
                }
                let (a, b) = if f.along_x { (dx, dz) } else { (dz, dx) };
                if a < -1 || a > f.len + 1 || b.abs() > 4 {
                    continue;
                }
                // Skull at the far end.
                if a >= f.len - 1 && a <= f.len + 1 && b.abs() <= 1 && (1..=4).contains(&dy) {
                    return Some(id.bone_block);
                }
                if a >= 0 && a < f.len {
                    // Spine.
                    if b == 0 && (dy == 1 || dy == 2) {
                        return Some(id.bone_block);
                    }
                    // Ribs arch up and out from the spine.
                    if a % 3 == 0 && b.abs() >= 1 {
                        let r = 5 - b.abs();
                        if dy >= 1 && dy <= r {
                            return Some(id.bone_block);
                        }
                    }
                }
            }
            F_COLUMN => {
                if dy < 0 || dy >= f.height || dx < 0 || dz < 0 || dx >= f.len || dz >= f.len {
                    continue;
                }
                return Some(if (f.hash >> 44) & 15 == 0 { id.polished_basalt } else { id.basalt });
            }
            _ => {}
        }
    }
    None
}

/// A stalactite hanging from the main ceiling, in the spikier biomes.
fn ceiling_spike(seed: u64, x: i32, y: i32, z: i32, ceil: i32, biome: usize) -> Option<u32> {
    if biome != 0 && biome != 3 && biome != 4 {
        return None;
    }
    let dist = ceil - y;
    if dist < 1 {
        return None;
    }
    let h = noise::hash(seed ^ SALT_SPIKE, x.div_euclid(2) as i64, 5, z.div_euclid(2) as i64);
    if h % 7 != 0 {
        return None;
    }
    let len = 1 + ((h >> 8) % 6) as i32;
    if dist <= len {
        return Some(if biome == 0 { NETHERRACK.id() } else { BASALT.id() });
    }
    None
}

/// Surface height and biome of a column, for features and the spawn search.
pub fn column(seed: u64, x: i32, z: i32) -> (i32, u32) {
    let height = floor_y(seed, x, z);
    let biome = match biome_index(seed, x, z) {
        1 => &CRIMSON,
        2 => &WARPED,
        3 => &SOUL_VALLEY,
        4 => &BASALT_DELTAS,
        _ => &WASTES,
    };
    (height, biome.id())
}

/// All block ids resolved once per cube.
struct Ids {
    bedrock: u32,
    lava: u32,
    netherrack: u32,
    soul_sand: u32,
    soul_soil: u32,
    soul_fire: u32,
    basalt: u32,
    blackstone: u32,
    polished_basalt: u32,
    magma: u32,
    ancient_debris: u32,
    glowstone: u32,
    obsidian: u32,
    nether_bricks: u32,
    cracked_bricks: u32,
    chiseled_bricks: u32,
    crimson_nylium: u32,
    warped_nylium: u32,
    crimson_fungus: u32,
    warped_fungus: u32,
    crimson_roots: u32,
    warped_roots: u32,
    nether_sprouts: u32,
    bone_block: u32,
    crimson_stem: u32,
    warped_stem: u32,
    nether_wart_block: u32,
    warped_wart_block: u32,
    shroomlight: u32,
}

fn ids() -> Ids {
    Ids {
        bedrock: BEDROCK.id(),
        lava: BASE_LAVA.id(),
        netherrack: NETHERRACK.id(),
        soul_sand: SOUL_SAND.id(),
        soul_soil: SOUL_SOIL.id(),
        soul_fire: SOUL_FIRE.id(),
        basalt: BASALT.id(),
        blackstone: BLACKSTONE.id(),
        polished_basalt: POLISHED_BASALT.id(),
        magma: MAGMA_BLOCK.id(),
        ancient_debris: ANCIENT_DEBRIS.id(),
        glowstone: BASE_GLOWSTONE.id(),
        obsidian: BASE_OBSIDIAN.id(),
        nether_bricks: NETHER_BRICKS.id(),
        cracked_bricks: CRACKED_NETHER_BRICKS.id(),
        chiseled_bricks: CHISELED_NETHER_BRICKS.id(),
        crimson_nylium: CRIMSON_NYLIUM.id(),
        warped_nylium: WARPED_NYLIUM.id(),
        crimson_fungus: CRIMSON_FUNGUS.id(),
        warped_fungus: WARPED_FUNGUS.id(),
        crimson_roots: CRIMSON_ROOTS.id(),
        warped_roots: WARPED_ROOTS.id(),
        nether_sprouts: NETHER_SPROUTS.id(),
        bone_block: BONE_BLOCK.id(),
        crimson_stem: CRIMSON_STEM.id(),
        warped_stem: WARPED_STEM.id(),
        nether_wart_block: NETHER_WART_BLOCK.id(),
        warped_wart_block: WARPED_WART_BLOCK.id(),
        shroomlight: SHROOMLIGHT.id(),
    }
}

/// The deltas' floor: basalt shelves broken by blackstone and pools of lava.
fn delta_floor(seed: u64, x: i32, z: i32, id: &Ids) -> u32 {
    let v = fixed::fbm(fixed::seed32(seed, SALT_DELTA), x * 16, z * 16, 16 * 22, 2);
    if v > 950 {
        id.lava
    } else if v < -500 {
        id.blackstone
    } else {
        id.basalt
    }
}

/// Fill one 16x16x16 cube. The same cube is produced on the server and on every client.
pub fn generate(g: &mut Gen) {
    let t0 = std::time::Instant::now();
    let seed = g.seed();
    let o = g.origin();
    let cube = g.cube();
    let id = ids();
    let feats = features(seed, o);
    let feats_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let biome_ids = [WASTES.id(), CRIMSON.id(), WARPED.id(), SOUL_VALLEY.id(), BASALT_DELTAS.id()];
    let salt_island = fixed::seed32(seed, SALT_ISLAND);
    let salt_wall = fixed::seed32(seed, SALT_WALL);
    let salt_glow = fixed::seed32(seed, SALT_GLOW);
    let salt_delta = fixed::seed32(seed, SALT_DELTA);
    let salt_soul = fixed::seed32(seed, SALT_SOUL);
    let spawn_floor = spawn_y(seed);

    // Work out the per-column values once, instead of for every block of the column.
    let mut floors = [[0i32; 16]; 16];
    let mut ceilings = [[0i32; 16]; 16];
    let mut biomes = [[0usize; 16]; 16];
    for z in 0..16usize {
        for x in 0..16usize {
            let (wx, wz) = (o.x + x as i32, o.z + z as i32);
            floors[z][x] = floor_y(seed, wx, wz);
            ceilings[z][x] = ceiling_y(seed, wx, wz);
            biomes[z][x] = biome_index(seed, wx, wz);
        }
    }

    {
        let blocks = g.blocks();
        for y in 0..16usize {
            for z in 0..16usize {
                for x in 0..16usize {
                    let (wx, wy, wz) = (o.x + x as i32, o.y + y as i32, o.z + z as i32);
                    let at = (y * 16 + z) * 16 + x;
                    let floor = floors[z][x];
                    let ceil = ceilings[z][x];
                    let biome = biomes[z][x];
                    let below = if y > 0 { blocks[at - 256] } else { 0 };
                    let mut block: u32;

                    if wy == 0 || wy == 127 {
                        // The Nether's unbreakable floor and roof.
                        block = id.bedrock;
                    } else if wy <= LAVA_SEA {
                        // The great lava ocean, with the odd island of netherrack.
                        block = id.lava;
                        if wy >= 6
                            && fixed::perlin3(salt_island, wx * 16, wy * 16, wz * 16, 16 * 40, 16 * 22, 16 * 40) > 950
                        {
                            block = id.netherrack;
                        }
                    } else if wy <= floor {
                        // The cavern floor and the rock under it.
                        block = id.netherrack;

                        if wy == floor {
                            block = match biome {
                                1 => id.crimson_nylium,
                                2 => id.warped_nylium,
                                3 => {
                                    let s = fixed::fbm(salt_soul, wx * 16, wz * 16, 16 * 28, 2);
                                    if s > 700 { id.soul_soil } else { id.soul_sand }
                                }
                                4 => delta_floor(seed, wx, wz, &id),
                                _ => id.netherrack,
                            };
                        } else if wy == floor - 1 && biome == 3 {
                            block = id.soul_soil;
                        } else if wy == floor - 1 && biome == 4 {
                            block = id.blackstone;
                        }

                        // Magma around the lava lakes.
                        if (LAVA_SEA + 2..=42).contains(&wy)
                            && floor <= wy + 2
                            && noise::hash(seed, wx as i64, wy as i64, wz as i64) % 12 == 0
                        {
                            block = id.magma;
                        }
                        // Ancient debris: one block per ~3300 deep netherrack blocks, which is
                        // about 1.3 per 16x16x128 chunk = 0.004% of all its blocks. It only
                        // replaces rock below the surface, never a nylium/soul-sand floor.
                        if wy >= 33
                            && wy < floor
                            && block == id.netherrack
                            && noise::hash(seed ^ SALT_DEBRIS, wx as i64, wy as i64, wz as i64) % 500 == 0
                        {
                            block = id.ancient_debris;
                        }
                    } else if wy < ceil {
                        // The great open cavern: air, with rocky islands and walls.
                        if is_rock(seed, wx, wy, wz, salt_wall) {
                            block = id.netherrack;
                            // Glowstone grows on the undersides of the rock.
                            if below == 0
                                && fixed::perlin3(
                                    salt_glow,
                                    wx * 16,
                                    wy * 16,
                                    wz * 16,
                                    16 * 10,
                                    16 * 7,
                                    16 * 10,
                                ) > 1500
                            {
                                block = id.glowstone;
                            }
                        } else {
                            block = 0;
                        }
                    } else {
                        // The cavern roof, and glowstone clusters under it.
                        block = id.netherrack;
                        if wy == ceil
                            && below == 0
                            && fixed::perlin3(salt_glow, wx * 16, wy * 16, wz * 16, 16 * 10, 16 * 7, 16 * 10) > 1500
                        {
                            block = id.glowstone;
                        }
                    }

                    // Structures (ruined portals, fortresses, fossils, bastions) overwrite
                    // empty or stone cells on their footprints.
                    if block != id.bedrock && block != id.lava && block != id.obsidian {
                        if let Some(s) = structure_block(seed, wx, wy, wz) {
                            block = s;
                        }
                    }

                    // The deltas have stepped basalt shelves above their floors.
                    if block == 0 && biome == 4 && wy > floor && wy <= floor + 2 {
                        let t = fixed::perlin2(salt_delta, wx * 16, wz * 16, 16 * 6);
                        let bump = if t > 1400 { 2 } else if t > 400 { 1 } else { 0 };
                        if wy <= floor + bump {
                            block = id.basalt;
                        }
                    }

                    // Huge fungi, spires, fossils and basalt columns.
                    if block == 0 {
                        if let Some(s) = feature_block(&feats, seed, wx, wy, wz, &id) {
                            block = s;
                        }
                    }

                    // Stalactites from the ceiling, in the spikier biomes.
                    if block == 0 {
                        if let Some(s) = ceiling_spike(seed, wx, wy, wz, ceil, biome) {
                            block = s;
                        }
                    }

                    // Roots, fungi and sprouts grow on cave floors in their own biomes.
                    if block == 0 && wy == floor + 1 {
                        let h = noise::hash(seed, wx as i64, 1, wz as i64);
                        match biome {
                            1 => {
                                if h % 5 == 0 {
                                    block = id.crimson_roots;
                                } else if h % 11 == 0 {
                                    block = id.crimson_fungus;
                                } else if h % 17 == 0 {
                                    block = id.nether_sprouts;
                                }
                            }
                            2 => {
                                if h % 5 == 0 {
                                    block = id.warped_roots;
                                } else if h % 11 == 0 {
                                    block = id.warped_fungus;
                                } else if h % 17 == 0 {
                                    block = id.nether_sprouts;
                                }
                            }
                            3 if h % 150 == 0 => block = id.soul_fire,
                            _ => {}
                        }
                    }

                    // A safe platform and a ruined portal frame at spawn. A wide dome of clear
                    // air keeps arrivals out of rock islands and fungi; `safe_spawn` repeats the
                    // guarantee last, after the features and decorations that can flood it.
                    let (sx, sz) = (SPAWN_X, SPAWN_Z);
                    let (sdx, sdz) = ((wx - sx).abs(), (wz - sz).abs());
                    let pad = sdx <= 4 && sdz <= 4;
                    let open = (wx - sx) * (wx - sx) + (wz - sz) * (wz - sz) <= 7 * 7;
                    if pad && wy <= spawn_floor {
                        // netherrack all the way up: the player arrives on solid ground
                        block = id.netherrack;
                    }
                    if open && wy > spawn_floor && wy <= spawn_floor + 28 {
                        block = 0;
                    }
                    let edge = (wx == sx - 4 || wx == sx + 4 || wz == sz - 4 || wz == sz + 4)
                        && (wx - sx).abs() <= 4
                        && (wz - sz).abs() <= 4;
                    let corner = (wx == sx - 4 || wx == sx + 4) && (wz == sz - 4 || wz == sz + 4);
                    if (edge && wy == spawn_floor + 3)
                        || (corner && wy > spawn_floor && wy <= spawn_floor + 3)
                    {
                        block = id.obsidian;
                    }

                    blocks[at] = block;
                }
            }
        }

        // Nether ruins: one small brick ruin per 64x64 area, kept inside a single cube.
        if cube.y == 2 && cube.x.rem_euclid(4) == 0 && cube.z.rem_euclid(4) == 0 {
            if noise::hash(seed, cube.x as i64, 3, cube.z as i64) % 3 == 0 {
                ruin(blocks, &id);
            }
        }
    }
    let loop_ms = t0.elapsed().as_secs_f64() * 1000.0;

    {
        let biomes_out = g.biomes();
        for z in 0..16usize {
            for x in 0..16usize {
                biomes_out[z * 16 + x] = biome_ids[biomes[z][x]] as u16;
            }
        }
    }

    static GEN_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = GEN_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if total_ms > 20.0 || n % 64 == 0 {
        weft_sdk::info!(
            "gen #{n} at {} {} {}: feats {} ({:.1} ms), loop {:.1} ms, total {:.1} ms",
            o.x,
            o.y,
            o.z,
            feats.len(),
            feats_ms,
            loop_ms,
            total_ms
        );
    }
}

/// A small, roofless ruin of nether bricks, drawn directly into the cube's block buffer.
fn ruin(blocks: &mut [u32; 4096], id: &Ids) {
    let put = |blocks: &mut [u32; 4096], x: usize, y: usize, z: usize, s: u32| {
        blocks[(y * 16 + z) * 16 + x] = s;
    };
    // Floor.
    for z in 2..=13usize {
        for x in 2..=13usize {
            put(blocks, x, 0, z, if noise::hash(0, x as i64, 0, z as i64) % 5 == 0 { id.cracked_bricks } else { id.nether_bricks });
        }
    }
    // Walls with two doorways.
    for y in 1..=4usize {
        for x in 2..=13usize {
            let door = y <= 2 && (x == 7 || x == 8);
            if !door {
                put(blocks, x, y, 2, id.nether_bricks);
                put(blocks, x, y, 13, id.nether_bricks);
            }
        }
        for z in 3..=12usize {
            let door = y <= 2 && (z == 7 || z == 8);
            if !door {
                put(blocks, 2, y, z, id.nether_bricks);
                put(blocks, 13, y, z, id.nether_bricks);
            }
        }
    }
    // Chiseled corners, a central altar and a little light.
    for x in [2usize, 13] {
        for z in [2usize, 13] {
            put(blocks, x, 4, z, id.chiseled_bricks);
        }
    }
    put(blocks, 7, 1, 7, id.chiseled_bricks);
    put(blocks, 8, 1, 7, id.chiseled_bricks);
    put(blocks, 7, 2, 7, id.glowstone);
    put(blocks, 8, 2, 7, id.glowstone);
}
