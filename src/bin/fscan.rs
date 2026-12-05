//! Temporary helper: list grid features near a point for a seed.
use weft_sdk::noise::{self, fixed};

#[path = "../nether_biomes.rs"]
mod nether_biomes;
use nether_biomes::{biome_at, NetherBiome};

const SALT_SURFACE: u64 = 0x53A1;
const SALT_BASIN: u64 = 0xBA51;
const SALT_CEIL: u64 = 0xCE11;
const SALT_FUNGUS: u64 = 0xF0F1;
const SALT_SPIRE: u64 = 0xF0F2;
const SALT_COLUMN: u64 = 0xF0F4;
const LAVA_SEA: i32 = 31;

fn biome_index(seed: u64, x: i32, z: i32) -> usize {
    match biome_at(seed, x, z) {
        NetherBiome::Wastes => 0,
        NetherBiome::CrimsonForest => 1,
        NetherBiome::WarpedForest => 2,
        NetherBiome::SoulSandValley => 3,
        NetherBiome::BasaltDeltas => 4,
    }
}

fn floor_y(seed: u64, x: i32, z: i32) -> i32 {
    let s = fixed::seed32(seed, SALT_SURFACE);
    let a = fixed::fbm(s, x * 16, z * 16, 16 * 140, 3);
    let b = fixed::fbm(s.wrapping_add(7919), x * 16, z * 16, 16 * 45, 2);
    let base = 46 + a / 420 + b / 700;
    let basin = fixed::fbm(fixed::seed32(seed, SALT_BASIN), x * 16, z * 16, 16 * 90, 2);
    (base - basin.max(0) / 110).clamp(LAVA_SEA, 70)
}

fn main() {
    let seed: u64 = std::env::args().nth(1).unwrap_or("12345".into()).parse().unwrap();
    let cx: i32 = std::env::args().nth(2).unwrap_or("-832".into()).parse().unwrap();
    let cz: i32 = std::env::args().nth(3).unwrap_or("-192".into()).parse().unwrap();
    let r: i32 = std::env::args().nth(4).unwrap_or("80".into()).parse().unwrap();
    println!("seed {seed} center {cx} {cz} biome {} floor {}", biome_index(seed, cx, cz), floor_y(seed, cx, cz));

    let mut fungi = 0;
    const S: i32 = 13;
    const M: i32 = 7;
    for gx in (cx - r - M).div_euclid(S)..=(cx + r + M).div_euclid(S) {
        for gz in (cz - r - M).div_euclid(S)..=(cz + r + M).div_euclid(S) {
            let h = noise::hash(seed ^ SALT_FUNGUS, gx as i64, 9, gz as i64);
            if h % 100 >= 70 { continue; }
            let ox = gx * S + 3 + ((h >> 8) % 7) as i32;
            let oz = gz * S + 3 + ((h >> 16) % 7) as i32;
            if (ox - cx).abs() > r || (oz - cz).abs() > r { continue; }
            let b = biome_index(seed, ox, oz);
            if b != 1 && b != 2 { continue; }
            let ground = floor_y(seed, ox, oz);
            if ground <= LAVA_SEA + 1 { continue; }
            let height = 9 + ((h >> 24) % 8) as i32;
            fungi += 1;
            println!("fungus at {ox:5} {oz:5} ground {ground:3} height {height:2} biome {b} (dx {:4} dz {:4})", ox - cx, oz - cz);
        }
    }
    println!("fungi: {fungi}");

    let mut spires = 0;
    const SS: i32 = 25;
    const SM: i32 = 3;
    for gx in (cx - r - SM).div_euclid(SS)..=(cx + r + SM).div_euclid(SS) {
        for gz in (cz - r - SM).div_euclid(SS)..=(cz + r + SM).div_euclid(SS) {
            let h = noise::hash(seed ^ SALT_SPIRE, gx as i64, 17, gz as i64);
            if h % 100 >= 48 { continue; }
            let ox = gx * SS + 4 + ((h >> 8) % 17) as i32;
            let oz = gz * SS + 4 + ((h >> 16) % 17) as i32;
            if (ox - cx).abs() > r || (oz - cz).abs() > r { continue; }
            if biome_index(seed, ox, oz) != 0 { continue; }
            let ground = floor_y(seed, ox, oz);
            if ground <= LAVA_SEA + 1 { continue; }
            let height = 10 + ((h >> 24) % 24) as i32;
            spires += 1;
            println!("spire at {ox:5} {oz:5} ground {ground:3} height {height:2} (dx {:4} dz {:4})", ox - cx, oz - cz);
        }
    }
    println!("spires: {spires}");
}
