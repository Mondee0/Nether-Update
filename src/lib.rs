//! A Weft 26.11.8 recreation of Minecraft's Nether as a custom dimension.
//!
//! It adds a `nether:nether` dimension with a bedrock shell, a lava ocean, cave systems,
//! five vanilla Nether biomes, glowstone, magma, nether fortresses, lava lakes and lavafalls,
//! nether ruins, ores and Nether Update blocks.
//! Flint and steel lights fires and obsidian portals; portals carry players between worlds.
//! Join it with `/dim nether:nether`, or use the convenience command `/nether` (`/nether back`).

use weft_sdk::*;

mod blocks;
mod fortress;
mod items;
mod mobs;
pub mod nether_biomes;
mod worldgen;

declare_mod!(deps: ["base"], init: init);

/// The custom dimension. Its full name is `nether:nether`.
pub static NETHER: Dimension = Dimension::named("nether");
static OVERWORLD: Dimension = Dimension::named("base:overworld");

fn init(r: &mut Registry) {
    items::register(r);
    blocks::register(r);
    mobs::register(r);
    worldgen::register(r);

    // No clouds of any kind in the Nether, even if another mod adds a global layer.
    // Hide clouds completely, even if another mod adds a global cloud layer or sky object.
    let mut no_clouds = Environment::new("no_clouds").priority(1000);
    no_clouds.values.cloud_opacity = 0.0;
    no_clouds = no_clouds.sky_object(&base_api::sky_objects::CLOUDS, 0.0);

    r.dimension(&NETHER)
        .generator(worldgen::generate)
        .column(worldgen::column)
        .spawn_point(|seed| [worldgen::SPAWN_X, worldgen::spawn_y(seed), worldgen::SPAWN_Z].into())
        .height_cubes(0, 7)
        .sky_above(8)
        .no_sky_light()
        .ambient_light(8)
        .sky_color(0x3A0A08, 0x7A1F12)
        .fixed_time(6000)
        .gravity(32.0)
        .environment(no_clouds);

    // Fortresses, lava sea/lakes, lavafalls and the raised roof (merged from `nether_fortress`).
    // After the dimension is registered, since it edits it.
    fortress::register(r);

    // Handy shortcut; the engine's built-in `/dim nether:nether` works too.
    r.command("nether", "[where:word]", |cmd: &mut ServerCommand| {
        let w = cmd.world();
        let player = cmd.player();
        if cmd.text("where") == Some("back") {
            w.teleport(player, Some(&OVERWORLD), [8.0, 70.0, 8.0]);
        } else {
            let y = (worldgen::spawn_y(w.seed()) + 1) as f64;
            w.teleport(player, Some(&NETHER), [worldgen::SPAWN_X as f64, y, worldgen::SPAWN_Z as f64]);
        }
    });
}
