//! Blocks of the Nether. Textures live in `assets/textures/block/` and are taken from the
//! Nether Update backport textures and the Minecraft Wiki textures supplied with this project.
use weft_sdk::*;

// Terrain
pub static BEDROCK: Block = Block::named("bedrock");
pub static NETHERRACK: Block = Block::named("netherrack");
pub static SOUL_SAND: Block = Block::named("soul_sand");
pub static SOUL_SOIL: Block = Block::named("soul_soil");
pub static MAGMA_BLOCK: Block = Block::named("magma_block");
pub static BASALT: Block = Block::named("basalt");
pub static POLISHED_BASALT: Block = Block::named("polished_basalt");
pub static BLACKSTONE: Block = Block::named("blackstone");
pub static POLISHED_BLACKSTONE: Block = Block::named("polished_blackstone");
pub static POLISHED_BLACKSTONE_BRICKS: Block = Block::named("polished_blackstone_bricks");
pub static CRACKED_POLISHED_BLACKSTONE_BRICKS: Block = Block::named("cracked_polished_blackstone_bricks");
pub static CHISELED_POLISHED_BLACKSTONE: Block = Block::named("chiseled_polished_blackstone");
pub static CRIMSON_NYLIUM: Block = Block::named("crimson_nylium");
pub static WARPED_NYLIUM: Block = Block::named("warped_nylium");

// Wart blocks
pub static WARPED_WART_BLOCK: Block = Block::named("warped_wart_block");

// Bone block
pub static BONE_BLOCK: Block = Block::named("bone_block");

// Mob spawner
pub static SPAWNER: Block = Block::named("spawner");

// Building blocks
pub static NETHER_BRICKS: Block = Block::named("nether_bricks");
pub static CRACKED_NETHER_BRICKS: Block = Block::named("cracked_nether_bricks");
pub static CHISELED_NETHER_BRICKS: Block = Block::named("chiseled_nether_bricks");
pub static NETHER_WART_BLOCK: Block = Block::named("nether_wart_block");
pub static CRIMSON_PLANKS: Block = Block::named("crimson_planks");
pub static WARPED_PLANKS: Block = Block::named("warped_planks");
pub static QUARTZ_BLOCK: Block = Block::named("quartz_block");
pub static CHISELED_QUARTZ_BLOCK: Block = Block::named("chiseled_quartz_block");
pub static SMOOTH_QUARTZ: Block = Block::named("smooth_quartz");
pub static QUARTZ_PILLAR: Block = Block::named("quartz_pillar");
pub static QUARTZ_BRICKS: Block = Block::named("quartz_bricks");
pub static CRYING_OBSIDIAN: Block = Block::named("crying_obsidian");

// Ores and treasures
pub static NETHER_QUARTZ_ORE: Block = Block::named("nether_quartz_ore");
pub static NETHER_GOLD_ORE: Block = Block::named("nether_gold_ore");
pub static ANCIENT_DEBRIS: Block = Block::named("ancient_debris");
pub static NETHERITE_BLOCK: Block = Block::named("netherite_block");

// Wood, plants and light
pub static CRIMSON_STEM: Block = Block::named("crimson_stem");
pub static WARPED_STEM: Block = Block::named("warped_stem");
pub static CRIMSON_FUNGUS: Block = Block::named("crimson_fungus");
pub static WARPED_FUNGUS: Block = Block::named("warped_fungus");
pub static CRIMSON_ROOTS: Block = Block::named("crimson_roots");
pub static WARPED_ROOTS: Block = Block::named("warped_roots");
pub static NETHER_SPROUTS: Block = Block::named("nether_sprouts");
pub static SHROOMLIGHT: Block = Block::named("shroomlight");
pub static CHAIN: Block = Block::named("chain");
pub static LODESTONE: Block = Block::named("lodestone");

// Lit by flint and steel
pub static FIRE: Block = Block::named("fire");
pub static SOUL_FIRE: Block = Block::named("soul_fire");
pub static PORTAL: Block = Block::named("portal");

/// Base's blocks that the Nether reuses.
pub static BASE_OBSIDIAN: Block = Block::named("base:obsidian");
pub static BASE_GLOWSTONE: Block = Block::named("base:glowstone");
pub static BASE_LAVA: Block = Block::named("base:lava");

pub fn register(r: &mut Registry) {
    use base_api::tabs::{BUILDING, FUNCTIONAL, INGREDIENTS, NATURAL};
    use tool_tier::{DIAMOND, IRON, STONE};

    // Bedrock is the unbreakable shell of the Nether.
    r.block(&BEDROCK).texture("base:bedrock").unbreakable().tab(&NATURAL);

    // Ground
    r.block(&NETHERRACK).texture("netherrack").hardness(0.7).mined_by("pickaxe", STONE).tag("piglin_spawnable").tab(&NATURAL);
    // Weft's `friction` is slipperiness: lower = faster acceleration (0.216 / slip^3).
    // 0.9 makes walking on soul sand noticeably slower than normal ground (0.6).
    r.block(&SOUL_SAND).texture("soul_sand").hardness(0.5).mined_by("shovel", STONE).friction(0.9).tag("piglin_spawnable").tab(&NATURAL);
    r.block(&SOUL_SOIL).texture("soul_soil").hardness(0.5).mined_by("shovel", STONE).tag("piglin_spawnable").tab(&NATURAL);
    r.block(&MAGMA_BLOCK).texture("magma_block").hardness(1.0).mined_by("pickaxe", STONE).light(1).tab(&NATURAL)
        .hazard(Hazard::on(1.0, &crate::items::BURNING).every(20));

    r.block(&BASALT).texture("basalt_side").top("basalt_top").bottom("basalt_top")
        .hardness(1.5).mined_by("pickaxe", STONE).tag("piglin_spawnable").tab(&NATURAL);
    r.block(&POLISHED_BASALT).texture("polished_basalt_side").ends("polished_basalt_top")
        .hardness(1.5).mined_by("pickaxe", STONE).tab(&BUILDING);

    r.block(&BLACKSTONE).texture("blackstone").top("blackstone_top")
        .hardness(1.5).mined_by("pickaxe", STONE).tag("piglin_spawnable").tab(&NATURAL);
    r.block(&POLISHED_BLACKSTONE).texture("polished_blackstone")
        .hardness(1.5).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&POLISHED_BLACKSTONE_BRICKS).texture("polished_blackstone_bricks")
        .hardness(1.5).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CRACKED_POLISHED_BLACKSTONE_BRICKS).texture("cracked_polished_blackstone_bricks")
        .hardness(1.5).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CHISELED_POLISHED_BLACKSTONE).texture("chiseled_polished_blackstone")
        .hardness(1.5).mined_by("pickaxe", STONE).tab(&BUILDING);

    // Nylium: the surface of the two forest biomes, and the soil of their fungi.
    r.block(&CRIMSON_NYLIUM).texture("crimson_nylium_side").top("crimson_nylium")
        .hardness(0.7).mined_by("pickaxe", STONE).tag("nylium").tag("piglin_spawnable").tab(&NATURAL);
    r.block(&WARPED_NYLIUM).texture("warped_nylium_side").top("warped_nylium")
        .hardness(0.7).mined_by("pickaxe", STONE).tag("nylium").tag("piglin_spawnable").tab(&NATURAL);

    // Brick family
    r.block(&NETHER_BRICKS).texture("nether_bricks").hardness(2.0).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CRACKED_NETHER_BRICKS).texture("cracked_nether_bricks").hardness(2.0).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CHISELED_NETHER_BRICKS).texture("chiseled_nether_bricks").hardness(2.0).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&NETHER_WART_BLOCK).texture("nether_wart_block").hardness(1.0).mined_by("hoe", IRON).tab(&BUILDING);
    r.block(&WARPED_WART_BLOCK).texture("warped_wart_block").hardness(1.0).mined_by("hoe", IRON).tab(&BUILDING);
    r.block(&BONE_BLOCK).texture("bone_block_side").top("bone_block_top").bottom("bone_block_top")
        .hardness(2.0).mined_by("pickaxe", STONE).tab(&BUILDING);

    r.block(&SPAWNER).texture("spawner").cutout().hardness(5.0).mined_by("pickaxe", STONE).tab(&BUILDING)
        .prop("mob", ["zombie", "skeleton", "spider", "pig", "sheep", "cow", "chicken", "ghast", "piglin", "wither_skeleton", "none"])
        .attach(&crate::items::SPAWNER_MOB_BYTES)
        .on_use(crate::items::spawner_use)
        .on_scheduled(crate::items::spawner_tick);
    r.block(&CRIMSON_PLANKS).texture("crimson_planks").hardness(2.0).mined_by("axe", IRON).tab(&BUILDING);
    r.block(&WARPED_PLANKS).texture("warped_planks").hardness(2.0).mined_by("axe", IRON).tab(&BUILDING);
    // The quartz family: four nether quartz make a block; the other blocks follow Minecraft's recipes.
    r.block(&QUARTZ_BLOCK).texture("quartz_block_side").top("quartz_block_top").bottom("quartz_block_top")
        .hardness(0.8).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CHISELED_QUARTZ_BLOCK).texture("chiseled_quartz_block_side").ends("chiseled_quartz_block_top")
        .hardness(0.8).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&SMOOTH_QUARTZ).texture("smooth_quartz")
        .hardness(0.8).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&QUARTZ_PILLAR).texture("quartz_pillar_side").ends("quartz_pillar_top").axis()
        .hardness(0.8).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&QUARTZ_BRICKS).texture("quartz_bricks").hardness(1.0).mined_by("pickaxe", STONE).tab(&BUILDING);
    r.block(&CRYING_OBSIDIAN).texture("crying_obsidian").hardness(1.5).mined_by("pickaxe", DIAMOND).tab(&BUILDING);

    // Ore and loot
    r.block(&NETHER_QUARTZ_ORE).texture("nether_quartz_ore").hardness(3.0).mined_by("pickaxe", STONE).tab(&NATURAL);
    r.block(&NETHER_GOLD_ORE).texture("nether_gold_ore").hardness(3.0).mined_by("pickaxe", IRON).tab(&NATURAL);
    r.block(&ANCIENT_DEBRIS).texture("ancient_debris_side").ends("ancient_debris_top")
        .hardness(30.0).mined_by("pickaxe", DIAMOND).tab(&INGREDIENTS);
    r.block(&NETHERITE_BLOCK).texture("netherite_block").hardness(50.0).mined_by("pickaxe", DIAMOND).tab(&BUILDING);

    // Stems turn like vanilla nether stems: the side texture wraps around, ends on top and bottom.
    r.block(&CRIMSON_STEM).texture("crimson_stem").ends("crimson_stem_top")
        .hardness(2.0).mined_by("axe", IRON).axis().tab(&NATURAL);
    r.block(&WARPED_STEM).texture("warped_stem").ends("warped_stem_top")
        .hardness(2.0).mined_by("axe", IRON).axis().tab(&NATURAL);

    // Fungi, roots and sprouts
    for (b, tex) in [
        (&CRIMSON_FUNGUS, "crimson_fungus"),
        (&WARPED_FUNGUS, "warped_fungus"),
        (&CRIMSON_ROOTS, "crimson_roots"),
        (&WARPED_ROOTS, "warped_roots"),
        (&NETHER_SPROUTS, "nether_sprouts"),
    ] {
        r.block(b).texture(tex).plant().replaceable().needs_below("#nylium").tab(&NATURAL);
    }

    // Light and decoration
    r.block(&SHROOMLIGHT).texture("shroomlight").light(15).tab(&NATURAL);
    r.block(&CHAIN).texture("chain").hardness(1.0).mined_by("pickaxe", IRON)
        .model_box([6.0, 0.0, 6.0], [10.0, 16.0, 10.0])
        .hitbox([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]).tab(&BUILDING);
    r.block(&LODESTONE).texture("lodestone_side").ends("lodestone_top")
        .hardness(3.0).mined_by("pickaxe", IRON).tab(&FUNCTIONAL);

    // Fire burns out on a scheduled tick and sets whatever stands in it alight.
    r.block(&FIRE).texture("Fire_1_texture").cutout().not_solid().light(15).no_item()
        .model_file("fire")
        .model_texture("0", "Fire_1_texture")
        .model_texture("particle", "Fire_1_texture")
        .hazard(Hazard::touch(1.0, &crate::items::BURNING).fire(100).every(20))
        .on_scheduled(crate::items::fire_tick);
    // Soul fire burns without spreading; it is made by the generator, not by flint and steel.
    r.block(&SOUL_FIRE).texture("soul_fire").cutout().not_solid().light(10).no_item()
        .model_file("fire")
        .model_texture("0", "soul_fire")
        .model_texture("particle", "soul_fire")
        .hazard(Hazard::touch(2.0, &crate::items::BURNING).fire(100).every(20));
    // A portal sends whoever stands in it to the other dimension.
    r.block(&PORTAL).texture("nether_portal").cutout().not_solid().light(15).no_item()
        .facing(Facings::HORIZONTAL, Toward::Face)
        .states(|_, s| s)
        .model_file("nether_portal")
        .model_texture("portal", "nether_portal")
        .on_scheduled(crate::items::portal_tick);
}
