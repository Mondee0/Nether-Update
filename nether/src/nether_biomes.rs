//! Vanilla-scale Nether biome layout for a Weft mod (written against Weft SDK v26.11.8).
//!
//! # What this is
//! One pure function, [`biome_at`], that says which of the five Nether biomes a column belongs to.
//! It replaces the single-noise threshold chain your `worldgen.rs` uses now (one 360-block noise
//! cut into bands, which makes concentric ribbons) with the way vanilla Minecraft does it:
//!
//! * two independent climate noises, *temperature* and *humidity*, built like vanilla's (two
//!   octaves, each the sum of two noise copies) but [`SCALE_MULT`] times larger. Vanilla's first
//!   octave is 512 blocks; this file ships with `SCALE_MULT = 4`, so biomes are four times as wide
//!   and about four times as far apart as in vanilla. Set it to 1 for vanilla size,
//! * five fixed points in the (temperature, humidity) plane, one per biome, and each column takes
//!   the biome whose point is nearest, with a penalty ("offset") that makes Warped Forest and
//!   Basalt Deltas rarer, exactly as vanilla's `Climate.parameters` do.
//!
//! Vanilla's points (temperature, humidity, offset):
//! Nether Wastes (0, 0, 0), Soul Sand Valley (0, -0.5, 0), Crimson Forest (0.4, 0, 0),
//! Warped Forest (0, 0.5, 0.375), Basalt Deltas (-0.5, 0, 0.175).
//!
//! # Rules this follows
//! Worldgen must be a pure function of (seed, x, z) and may not use floats (Weft's worldgen guide),
//! so everything below is integer math on the engine's own `weft_noise::fixed` functions.
//!
//! # Using it
//! ```ignore
//! mod nether_biomes;
//! use nether_biomes::{biome_at, NetherBiome};
//!
//! // wherever you used to compare the 360-block noise against -300 / -150 / 400 / 151:
//! let biome = match biome_at(seed, x, z) {
//!     NetherBiome::Wastes         => &WASTES,
//!     NetherBiome::SoulSandValley => &SOUL_VALLEY,
//!     NetherBiome::CrimsonForest  => &CRIMSON,
//!     NetherBiome::WarpedForest   => &WARPED,
//!     NetherBiome::BasaltDeltas   => &BASALT_DELTAS,
//! };
//! ```
//! Every place that decides a biome (your `column` function *and* each spot in `generate` that
//! looks at a neighbouring column) has to call this same function, or the surface blocks and the
//! biome the engine reports will disagree.
//!
//! Not seed-for-seed vanilla: the noise is Weft's, not Mojang's. What matches is the recipe, how
//! common each biome is and which biomes can touch which; the size is yours to choose.

use weft_sdk::noise::fixed::{perlin2, seed32};

/// The five Nether biomes. Names are what `Biome::named(..)` is given in the nether mod.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetherBiome {
    Wastes,
    SoulSandValley,
    CrimsonForest,
    WarpedForest,
    BasaltDeltas,
}

impl NetherBiome {
    pub const ALL: [NetherBiome; 5] = [
        NetherBiome::Wastes,
        NetherBiome::SoulSandValley,
        NetherBiome::CrimsonForest,
        NetherBiome::WarpedForest,
        NetherBiome::BasaltDeltas,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            NetherBiome::Wastes => "nether_wastes",
            NetherBiome::SoulSandValley => "soul_sand_valley",
            NetherBiome::CrimsonForest => "crimson_forest",
            NetherBiome::WarpedForest => "warped_forest",
            NetherBiome::BasaltDeltas => "basalt_deltas",
        }
    }
}

// ---- tuning, all fixed point (Q4 = 1/16 block, Q12 = 1/4096) ---------------------------------

/// How many times larger than vanilla the biomes are. 1 = vanilla size (patches a few hundred
/// blocks across); 4 = patches about 900-1300 blocks across, and from a random spot the nearest
/// Warped Forest is typically ~900 blocks away (vanilla: ~230). Any whole number from 1 to 12 works.
pub const SCALE_MULT: i32 = 4;

/// Lattice cell of the first octave, in Q4: 544 blocks times [`SCALE_MULT`]. Vanilla's is 512;
/// Weft's gradient noise makes slightly smaller patches than Mojang's at the same size, and 544
/// was the value whose patch counts and sizes matched a simulation of vanilla best (see README).
const SCALE_A: i32 = 544 * 16 * SCALE_MULT;
/// The second noise copy, 544 / 1.0181268882175227 blocks, vanilla's slight detuning.
const SCALE_B: i32 = 8549 * SCALE_MULT;
/// Weight of the second octave out of 4096 (1/4; plain `fbm` would use 1/3).
const SECOND_OCTAVE: i64 = 1024;
/// Gain in Q12 that brings the sum of two copies to vanilla's strength: a standard deviation of
/// about 0.32 for both climate fields, measured on a model of vanilla.
const GAIN: i64 = 6549;

const SALT_TEMPERATURE: u64 = 0x7e11;
const SALT_HUMIDITY: u64 = 0x4a3d;
const SALT_COPY: u64 = 0x5bd1;

struct Point {
    temperature: i64,
    humidity: i64,
    offset: i64,
}

/// Vanilla's five points in Q12, in the order of [`NetherBiome::ALL`].
const POINTS: [Point; 5] = [
    Point { temperature: 0, humidity: 0, offset: 0 },
    Point { temperature: 0, humidity: -2048, offset: 0 },
    Point { temperature: 1638, humidity: 0, offset: 0 },
    Point { temperature: 0, humidity: 2048, offset: 1536 },
    Point { temperature: -2048, humidity: 0, offset: 717 },
];

/// One of the two noise copies a climate value is made of, Q12, about -1..1.
#[inline]
fn copy(seed: u32, px: i32, pz: i32, scale: i32) -> i64 {
    let o0 = perlin2(seed, px, pz, scale) as i64;
    let o1 = perlin2(seed.wrapping_add(7919), px, pz, scale >> 1) as i64;
    (o0 * (4096 - SECOND_OCTAVE) + o1 * SECOND_OCTAVE) >> 12
}

#[inline]
fn field(seed: u64, salt: u64, px: i32, pz: i32) -> i32 {
    let a = copy(seed32(seed, salt), px, pz, SCALE_A);
    let b = copy(seed32(seed, salt ^ SALT_COPY), px, pz, SCALE_B);
    (((a + b) * GAIN) >> 12) as i32
}

/// The climate at block column (`x`, `z`) as (temperature, humidity), Q12 (4096 is 1.0). Normal
/// values run about -1.2..1.2; vanilla's biome points sit at -0.5..0.5.
pub fn climate(seed: u64, x: i32, z: i32) -> (i32, i32) {
    let (px, pz) = (x << 4, z << 4);
    (field(seed, SALT_TEMPERATURE, px, pz), field(seed, SALT_HUMIDITY, px, pz))
}

/// The biome of block column (`x`, `z`): the one whose point is nearest in climate.
pub fn biome_at(seed: u64, x: i32, z: i32) -> NetherBiome {
    let (t, h) = climate(seed, x, z);
    let (mut best, mut index) = (i64::MAX, 0usize);
    for (i, p) in POINTS.iter().enumerate() {
        let (dt, dh) = (t as i64 - p.temperature, h as i64 - p.humidity);
        let d = dt * dt + dh * dh + p.offset * p.offset;
        if d < best {
            best = d;
            index = i;
        }
    }
    NetherBiome::ALL[index]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(b: NetherBiome) -> usize {
        NetherBiome::ALL.iter().position(|&x| x == b).unwrap()
    }

    #[test]
    fn same_input_same_answer() {
        for s in [0u64, 1, 0xdead_beef_cafe] {
            for (x, z) in [(0, 0), (-1, -1), (12345, -9876), (-500_000, 700_000)] {
                assert_eq!(biome_at(s, x, z), biome_at(s, x, z));
            }
        }
    }

    #[test]
    fn scale_is_in_the_supported_range() {
        assert!((1..=12).contains(&SCALE_MULT), "SCALE_MULT {SCALE_MULT} outside 1..=12");
    }

    #[test]
    fn seeds_give_different_worlds() {
        let differ = (0..200).filter(|i| biome_at(1, i * 97, i * 31) != biome_at(2, i * 97, i * 31)).count();
        assert!(differ > 20, "two seeds nearly identical ({differ}/200 differ)");
    }

    /// Shares measured on a simulation of vanilla's noise (3 seeds, 8192 x 8192 blocks each):
    /// 35.2 / 17.7 / 22.3 / 9.1 / 15.8 %. Allow a few points for sampling noise. They do not depend
    /// on `SCALE_MULT`.
    #[test]
    fn shares_match_vanilla() {
        let mut count = [0u64; 5];
        let step = 40 * SCALE_MULT; // keeps the sampled area at ~30 first-octave cells per seed
        for seed in 1..=6u64 {
            for iz in 0..400 {
                for ix in 0..400 {
                    count[index(biome_at(seed, (ix - 200) * step, (iz - 200) * step))] += 1;
                }
            }
        }
        let total: u64 = count.iter().sum();
        let share: Vec<f64> = count.iter().map(|&c| c as f64 * 100.0 / total as f64).collect();
        let vanilla = [35.2, 17.7, 22.3, 9.1, 15.8];
        for i in 0..5 {
            assert!(
                (share[i] - vanilla[i]).abs() < 4.0,
                "{}: {:.1}% against vanilla's {:.1}%",
                NetherBiome::ALL[i].name(), share[i], vanilla[i]
            );
        }
        // the order players know: Wastes > Crimson > Soul Sand Valley > Basalt Deltas > Warped
        assert!(share[0] > share[2] && share[2] > share[1] && share[1] > share[4] && share[4] > share[3], "{share:?}");
    }

    /// In vanilla's layout Soul Sand Valley never touches Warped Forest, and Crimson Forest never
    /// touches Basalt Deltas, because the points are on opposite sides of Nether Wastes.
    #[test]
    fn opposite_biomes_never_touch() {
        let (w, v) = (index(NetherBiome::WarpedForest), index(NetherBiome::SoulSandValley));
        let (c, b_d) = (index(NetherBiome::CrimsonForest), index(NetherBiome::BasaltDeltas));
        for seed in 1..=3u64 {
            let n: usize = 500;
            let grid: Vec<usize> = (0..n * n)
                .map(|i| index(biome_at(seed, (i % n) as i32 * 4 * SCALE_MULT, (i / n) as i32 * 4 * SCALE_MULT)))
                .collect();
            let forbidden = |a: usize, b: usize| {
                let pair = (a.min(b), a.max(b));
                pair == (v.min(w), v.max(w)) || pair == (c.min(b_d), c.max(b_d))
            };
            for i in 0..n * n {
                // right neighbour (not across a row end) and the one below
                let right = if (i + 1) % n != 0 { Some(i + 1) } else { None };
                let below = if i + n < n * n { Some(i + n) } else { None };
                for j in [right, below].into_iter().flatten() {
                    assert!(!forbidden(grid[i], grid[j]), "opposite biomes touch at cell {i}");
                }
            }
        }
    }

    #[test]
    fn climate_has_vanilla_strength() {
        let (mut st, mut sh, mut n) = (0f64, 0f64, 0f64);
        for seed in 1..=4u64 {
            for i in 0..40_000i32 {
                let (t, h) = climate(seed, ((i % 200) * 80 - 8000) * SCALE_MULT, ((i / 200) * 80 - 8000) * SCALE_MULT);
                st += (t as f64 / 4096.0).powi(2);
                sh += (h as f64 / 4096.0).powi(2);
                n += 1.0;
            }
        }
        for (name, s) in [("temperature", st), ("humidity", sh)] {
            let sd = (s / n).sqrt();
            assert!((0.28..0.37).contains(&sd), "{name} std {sd:.3}");
        }
    }
}
