//! Flint and steel, fire, and working Nether portals.
use weft_sdk::*;

use crate::blocks::{BASE_LAVA, BASE_OBSIDIAN, FIRE, NETHERRACK, PORTAL, SPAWNER};
use crate::mobs::{GHAST, PIGLIN, WITHER_SKELETON};
use base_api::blocks::BED;
use crate::NETHER;
use base_api::entities;

/// Portal positions created by flint and steel, keyed by dimension. Used to link portals
/// across dimensions without cross-dimension block access.
static PORTAL_LINKS: std::sync::Mutex<Vec<(u32, i32, i32, i32)>> =
    std::sync::Mutex::new(Vec::new());
static PENDING_PORTAL: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
/// Marks a player whose portal arrival still needs a safe landing. Holds the destination dim id.
static PENDING_LANDING: Component<u32> = Component::named("nether:pending_landing");

/// A tiny spinning mob model shown inside a mob spawner. Its appearance is set from the
/// spawner's `mob` property; it keeps no AI and simply turns and gives off smoke.
pub static SPAWNER_DISPLAY: EntityKind = EntityKind::named("spawner_display");
/// The spawner block this display belongs to (block coordinates).
static SPAWNER_AT: Component<[i32; 3]> = Component::named("nether:spawner_at");
/// Full custom kind name on the display entity, so `spawner_tick` reads it directly.
static SPAWNER_MOB_NAME: Component<[u8; 64]> = Component::named("nether:spawner_mob_name");
/// Custom mob kind name stored **on the spawner block** so it survives leaving and rejoining,
/// including after a chunk reload. Zero-terminated UTF-8 bytes, up to 63 bytes long.
pub static SPAWNER_MOB_BYTES: Component<[u8; 64]> = Component::named("nether:spawner_mob_bytes");
/// When each spawner's next scheduled tick is due. Block ticks aren't saved across sessions.
static SPAWNER_NEXT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<[i32; 3], u64>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub static FLINT_AND_STEEL: Item = Item::named("flint_and_steel");
pub static GOLD_NUGGET: Item = Item::named("gold_nugget");
pub static NETHER_QUARTZ: Item = Item::named("nether_quartz");
pub static BONE_MEAL: Item = Item::named("bone_meal");
pub static GLOWSTONE_DUST: Item = Item::named("glowstone_dust");
pub static NETHERITE_SCRAP: Item = Item::named("netherite_scrap");
pub static NETHERITE_INGOT: Item = Item::named("netherite_ingot");
pub static BURNING: DamageCause = DamageCause::named("burn");
static CRAFTING: RecipeKind = RecipeKind::named("base:crafting");
static OVERWORLD: Dimension = Dimension::named("base:overworld");

pub fn register(r: &mut Registry) {
    r.damage_cause(&BURNING).death_message("death.nether.burned");
    r.entity_component(&PENDING_LANDING, 0u32, 0);

    // The little model that turns inside a placed spawner.
    r.entity_component(&SPAWNER_AT, [0i32; 3], 0);
    r.entity_component(&SPAWNER_MOB_NAME, [0u8; 64], abi::component_flags::SAVE);
    r.instance_component(&SPAWNER_MOB_BYTES, [0u8; 64], abi::component_flags::SAVE);
    r.set_model(
        &SPAWNER_DISPLAY,
        Model::from(vec![ModelPart::new("body", [0.0, 0.0, 0.0]).cuboid([-2.0, 0.0, -2.0], [2.0, 4.0, 2.0], [0.0, 0.0])]).uv_size(16, 16),
    );
    r.entity(&SPAWNER_DISPLAY)
        .size(0.9, 0.9)
        // Placeholder until `set_appearance` swaps in the spawner's mob model/texture.
        .texture("ghast")
        .no_egg()
        .invulnerable()
        .tag("entity.no_gravity")
        // A ghost: it moves only where the mod puts it (no block collision), nobody stands on
        // it, bumps into it or pushes it. Model/appearance changes don't change these tags.
        .tag("entity.kinematic")
        .tag("entity.unpushable")
        .on_tick(spawner_display_tick);

    // Restore the little models when a player joins or changes dimension: display entities and
    // scheduled block ticks don't survive a session, but the spawner and its mob name do.
    r.on_event(&PLAYER_JOINED, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            if let Some(st) = w.entity(e.player) {
                refresh_spawners(&w, st.pos);
            }
        }
    });
    r.on_event(&actions::ENTER_DIMENSION, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            if let Some(st) = w.entity(e.entity) {
                refresh_spawners(&w, st.pos);
            }
        }
    });
    // Any placement path (`/setblock`, pistons, hand) starts a spawner's cycle + display.
    r.on_event(&actions::PLACE_BLOCK, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            if block_of(e.state) == SPAWNER.id() {
                spawner_placed(&w, e.pos);
            }
        }
    });
    // Breaking a spawner removes its little model immediately.
    r.on_event(&actions::BREAK_BLOCK, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            if block_of(e.state) == SPAWNER.id() {
                weft_sdk::ai::Nearby::new(e.pos.center(), 2.5)
                    .kind(&SPAWNER_DISPLAY)
                    .visit(&w, |n| w.despawn(n.id));
            }
        }
    });
    // Some placement paths fire no block event and save no scheduled tick. Periodically refresh
    // spawners near players so they always run and show their model.
    r.world_tick(|w| {
        // Portal landings are handled every tick, in the destination region.
        for p in w.players() {
            if w.component(p, &PENDING_LANDING).unwrap_or(0) == w.dimension() {
                land_portal_arrival(w, p);
            }
        }
        // Arrivals at the spawn pad are never left in or over the lava sea: the saved world may
        // be older than the raised pad, and the engine's own `/dim` teleport has no landing.
        if w.dimension() == NETHER.id() {
            let top = crate::worldgen::spawn_y(w.seed());
            for p in w.players() {
                let Some(st) = w.entity(p) else { continue };
                let b = st.pos.block();
                if (b.x - crate::worldgen::SPAWN_X).abs() > 8 || (b.z - crate::worldgen::SPAWN_Z).abs() > 8 {
                    continue;
                }
                let supported = (1..=4).any(|dy| is_solid_block(w, b.offset(0, -dy, 0)));
                if is_liquid_block(w, b) || is_liquid_block(w, b.below()) || (!supported && b.y <= top + 1) {
                    let pos = BlockPos::new(crate::worldgen::SPAWN_X, top + 1, crate::worldgen::SPAWN_Z);
                    nether_ground(w, pos);
                    w.teleport(p, None, [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5]);
                }
            }
        }
        if w.game_time() % 100 != 0 {
            return;
        }
        for p in w.players() {
            if let Some(st) = w.entity(p) {
                refresh_spawners(w, st.pos);
            }
        }
    });

    r.item(&FLINT_AND_STEEL)
        .max_stack(1)
        .durability(64)
        .tab(&base_api::tabs::TOOLS)
        .on_use(ignite);

    r.item(&GOLD_NUGGET).tab(&base_api::tabs::INGREDIENTS);
    r.item(&NETHER_QUARTZ).tab(&base_api::tabs::INGREDIENTS);
    r.item(&BONE_MEAL).tab(&base_api::tabs::INGREDIENTS).on_use(bone_meal_use);
    r.item(&GLOWSTONE_DUST).tab(&base_api::tabs::INGREDIENTS);

    // Bone meal from bones or bone blocks.
    r.shapeless(&CRAFTING, "bone_meal", 1, &["base:bone"], 0);
    r.shapeless(&CRAFTING, "bone_meal", 9, &["bone_block"], 0);
    // Bone block from nine bones.
    r.shaped(
        &CRAFTING,
        "bone_block",
        1,
        &["bbb", "bbb", "bbb"],
        &[('b', "base:bone")],
    );

    // Beds explode in the Nether.
    r.before_event(&actions::USE_BLOCK, |q| {
        let w = q.world();
        if w.dimension() != NETHER.id() {
            return Verdict::Abstain;
        }
        if block_of(q.state()) != BED.id() {
            return Verdict::Abstain;
        }
        let pos = q.pos();
        // Damage players in blast radius.
        for player in w.players() {
            if let Some(st) = w.entity(player) {
                let dx = st.pos.x - pos.x as f64;
                let dy = st.pos.y - pos.y as f64;
                let dz = st.pos.z - pos.z as f64;
                if dx * dx + dy * dy + dz * dz <= 25.0 {
                    w.damage(player, Damage::new(5.0, &DamageCause::named("core:explosion")));
                }
            }
        }
        // Ignite blocks and remove the bed.
        for dx in -2..=2 {
            for dy in -1..=2 {
                for dz in -2..=2 {
                    let p = pos.offset(dx, dy, dz);
                    if w.block(p) == 0 {
                        w.set_block(p, FIRE.id());
                        w.schedule_tick(p, 100);
                    }
                }
            }
        }
        w.set_block(pos, 0);
        Verdict::Deny
    });

    // `ENTER_DIMENSION` is emitted from the SOURCE region, so its world is not the destination.
    // Mark portal arrivals; `world_tick` in the destination region does the landing there.
    r.on_event(&actions::ENTER_DIMENSION, |batch| {
        for e in batch.iter() {
            let mut pending = PENDING_PORTAL.lock().unwrap();
            if !pending.contains(&e.entity) {
                continue;
            }
            pending.retain(|&p| p != e.entity);
            drop(pending);
            batch.world().set_component(e.entity, &PENDING_LANDING, e.to);
        }
    });
    r.item(&NETHERITE_SCRAP).tab(&base_api::tabs::INGREDIENTS).tag("immune/lava").tag("immune/fire");
    r.item(&NETHERITE_INGOT).tab(&base_api::tabs::INGREDIENTS).tag("immune/lava").tag("immune/fire");

    // Netherite tools (mirroring base's tool pattern).
    for kind in ["pickaxe", "shovel", "sword", "axe", "hoe"] {
        let (damage, speed, mining_speed) = match kind {
            "pickaxe" => (6.0f32, 1.2f32, 9.0f32),
            "shovel" => (6.5, 1.0, 9.0),
            "sword" => (8.0, 1.6, 1.0),
            "axe" => (10.0, 1.0, 9.0),
            "hoe" => (1.0, 4.0, 9.0),
            _ => (1.0, 1.0, 1.0),
        };
        let mut b = r
            .item(Item::generated(format!("netherite_{}", kind)))
            .tool(kind, tool_tier::DIAMOND)
            .mining_speed(mining_speed)
            .durability(2031)
            .attack_damage(damage)
            .attack_speed(speed)
            .tag("immune/lava")
            .tag("immune/fire")
            .tag(&format!("{}s/netherite", kind))
            .set(&WEAR_PER_HIT, if kind == "sword" { 1 } else { 2 })
            .tab(if kind == "sword" {
                &base_api::tabs::COMBAT
            } else {
                &base_api::tabs::TOOLS
            });
        if kind == "sword" {
            b = b.sweeps().no_creative_break();
        } else if kind == "axe" {
            b = b.set(&comps::DISABLE_BLOCKING, 5.0);
        } else {
            b = b.tag(&format!("tools/netherite"));
        }
    }

    // Netherite armor.
    for (slot, piece, points) in [(0usize, "helmet", 3u32), (1, "chestplate", 8), (2, "leggings", 6), (3, "boots", 3)] {
        let dur = match piece {
            "helmet" => 407,
            "chestplate" => 592,
            "leggings" => 555,
            "boots" => 481,
            _ => 400,
        };
        let inflate = if slot == 2 { 0.5 } else { 0.75 };
        let layer = if slot == 2 { 2 } else { 1 };
        r.item(Item::generated(format!("netherite_{}", piece)))
            .durability(dur)
            .modifier(Modifier::add(&base_api::attributes::ARMOR, points as f64).worn())
            .modifier(Modifier::add(&base_api::attributes::ARMOR_TOUGHNESS, 3.0).worn())
            .tag("immune/lava")
            .tag("immune/fire")
            .tag("armor_piece")
            .tag(&format!("armor_{}/netherite", ["head", "chest", "legs", "feet"][slot]))
            .wearable(base_api::slots::EQUIPMENT[slot], inflate, &format!("armor/netherite_{}", layer))
            .tab(&base_api::tabs::COMBAT);
    }

    // Smelt ancient debris into netherite scrap, and a quartz block into smooth quartz.
    static SMELTING: RecipeKind = RecipeKind::named("base:smelting");
    r.shapeless(&SMELTING, "netherite_scrap", 1, &["ancient_debris"], 200);
    r.shapeless(&SMELTING, "smooth_quartz", 1, &["quartz_block"], 200);

    // One stem of either fungus crafts four planks, as in vanilla.
    r.shapeless(&CRAFTING, "warped_planks", 4, &["warped_stem"], 0);
    r.shapeless(&CRAFTING, "crimson_planks", 4, &["crimson_stem"], 0);

    // Quartz family, following Minecraft's recipes.
    // Four nether quartz in a 2x2 make one block of quartz.
    r.shaped(&CRAFTING, "quartz_block", 1, &["qq", "qq"], &[('q', "nether_quartz")]);
    // Two quartz blocks stacked make two pillars; side by side makes two chiseled blocks.
    r.shaped(&CRAFTING, "quartz_pillar", 2, &["q", "q"], &[('q', "quartz_block")]);
    r.shaped(&CRAFTING, "chiseled_quartz_block", 2, &["qq"], &[('q', "quartz_block")]);
    // Four quartz blocks in a 2x2 make four quartz bricks.
    r.shaped(&CRAFTING, "quartz_bricks", 4, &["qq", "qq"], &[('q', "quartz_block")]);

    // Four netherite scrap plus four gold ingots make a netherite ingot.
    r.shaped(
        &CRAFTING,
        "netherite_ingot",
        1,
        &["ss", "ss", "gg", "gg"],
        &[('s', "netherite_scrap"), ('g', "base:gold_ingot")],
    );

    // Upgrade diamond gear to netherite with one ingot.
    for (kind, dia) in [
        ("sword", "base:diamond_sword"),
        ("pickaxe", "base:diamond_pickaxe"),
        ("axe", "base:diamond_axe"),
        ("shovel", "base:diamond_shovel"),
        ("hoe", "base:diamond_hoe"),
        ("helmet", "base:diamond_helmet"),
        ("chestplate", "base:diamond_chestplate"),
        ("leggings", "base:diamond_leggings"),
        ("boots", "base:diamond_boots"),
    ] {
        r.shapeless(
            &CRAFTING,
            &format!("netherite_{}", kind),
            1,
            &[dia, "netherite_ingot"],
            0,
        );
    }

    // Nether gold ore breaks into gold nuggets instead of itself.
    r.loot(&crate::blocks::NETHER_GOLD_ORE)
        .pool(Pool::new().items("gold_nugget", 2, 6));
    // Nether quartz ore drops a single nether quartz.
    r.loot(&crate::blocks::NETHER_QUARTZ_ORE)
        .pool(Pool::new().items("nether_quartz", 1, 1));
    // Glowstone always breaks into six glowstone dust.
    r.loot(&crate::blocks::BASE_GLOWSTONE)
        .pool(Pool::new().items("glowstone_dust", 6, 6));
    // Nine glowstone dust reassemble one glowstone.
    r.shaped(
        &CRAFTING,
        "base:glowstone",
        1,
        &["ddd", "ddd", "ddd"],
        &[('d', "glowstone_dust")],
    );

    r.shaped(
        &CRAFTING,
        "flint_and_steel",
        1,
        &[" f", "i "],
        &[('f', "base:flint"), ('i', "base:iron_ingot")],
    );
    // One gold ingot becomes nine gold nuggets.
    r.shapeless(&CRAFTING, "gold_nugget", 9, &["base:gold_ingot"], 0);
    // Nine gold nuggets make one gold ingot.
    r.shaped(
        &CRAFTING,
        "base:gold_ingot",
        1,
        &["nnn", "nnn", "nnn"],
        &[('n', "gold_nugget")],
    );
}

/// Right click with flint and steel: light a fire, or light an obsidian portal frame.
fn ignite(u: &mut ItemUse) -> bool {
    let Some((pos, face)) = u.target_block() else { return false };
    let w = u.world();

    if light_portal(&w, pos) {
        // A portal was made; no stray fire on the frame.
    } else {
        let d = Dir::from_face(face).offset();
        let at = pos.offset(d.x, d.y, d.z);
        if w.block(at) != 0 {
            return false;
        }
        w.set_block(at, FIRE.id());
        w.schedule_tick(at, 100);
    }

    let stack = u.stack().add_wear(1);
    u.set_stack(stack);
    true
}

/// Try to find a valid obsidian frame that contains `clicked`, and fill it with portal blocks.
/// Both vertical planes are tried; the largest valid frame wins.
fn light_portal(w: &World, clicked: BlockPos) -> bool {
    let obsidian = BASE_OBSIDIAN.id();
    let portal = PORTAL.id();
    let mut best: Vec<BlockPos> = Vec::new();
    let mut best_plane_z = true;

    for plane_z in [true, false] {
        let cu = if plane_z { clicked.x } else { clicked.z };
        let cv = clicked.y;
        let fixed = if plane_z { clicked.z } else { clicked.x };

        for u0 in cu - 4..=cu {
            for u1 in u0 + 3..=u0 + 5 {
                if cu < u0 || cu > u1 {
                    continue;
                }
                for v0 in cv - 4..=cv {
                    for v1 in v0 + 4..=v0 + 6 {
                        if cv < v0 || cv > v1 {
                            continue;
                        }
                        // The clicked block must be part of this frame.
                        if cu != u0 && cu != u1 && cv != v0 && cv != v1 {
                            continue;
                        }
                        let at = |u: i32, v: i32| {
                            if plane_z { [u, v, fixed].into() } else { [fixed, v, u].into() }
                        };
                        // The whole perimeter must be obsidian.
                        let mut solid = true;
                        for u in u0..=u1 {
                            if w.block(at(u, v0)) != obsidian || w.block(at(u, v1)) != obsidian {
                                solid = false;
                            }
                        }
                        for v in v0 + 1..v1 {
                            if w.block(at(u0, v)) != obsidian || w.block(at(u1, v)) != obsidian {
                                solid = false;
                            }
                        }
                        if !solid {
                            continue;
                        }
                        // The inside must be empty or already a portal.
                        let mut inside = Vec::new();
                        let mut clear = true;
                        for v in v0 + 1..v1 {
                            for u in u0 + 1..u1 {
                                let p = at(u, v);
                                let s = w.block(p);
                                if s != 0 && block_of(s) != portal {
                                    clear = false;
                                }
                                inside.push(p);
                            }
                        }
                        if clear && inside.len() > best.len() {
                            best = inside;
                            best_plane_z = plane_z;
                        }
                    }
                }
            }
        }
    }

    if best.is_empty() {
        return false;
    }
    let facing = if best_plane_z { "north" } else { "east" };
    let state = PORTAL.with(&[("facing", facing)]);
    let state = if state == u32::MAX { PORTAL.id() } else { state };
    for p in &best {
        w.set_block(*p, state);
        w.schedule_tick(*p, 20);
    }
    if let Some(center) = best.first() {
        PORTAL_LINKS.lock().unwrap().push((w.dimension(), center.x, center.y, center.z));
    }
    true
}

/// Bone meal accelerates a plant's growth stage.
fn bone_meal_use(u: &mut ItemUse) -> bool {
    let Some((pos, _)) = u.target_block() else { return false };
    let w = u.world();
    if let Some(age) = w.prop(pos, "age") {
        if let Ok(n) = age.parse::<i32>() {
            if w.prop_set(pos, "age", &(n + 2).to_string()) {
                u.set_stack(u.stack().shrink(1));
                return true;
            }
        }
    }
    false
}

/// Fire burns out on its own after its scheduled tick.
pub fn fire_tick(e: &mut BlockEvent) {
    let w = e.world();
    if w.block(e.pos()) == FIRE.id() {
        w.set_block(e.pos(), 0);
    }
}

/// A portal checks for a player standing in it every tick, then sends them through.
pub fn portal_tick(e: &mut BlockEvent) {
    let w = e.world();
    let pos = e.pos();
    info!("portal_tick fired at {:?} dim {}", pos, w.dimension());
    if block_of(w.block(pos)) != PORTAL.id() {
        info!("portal_tick: block not portal, aborting");
        return;
    }
    let current_dim = w.dimension();
    let (dest_dim, dest_dim_id) = if current_dim == NETHER.id() {
        (&OVERWORLD, OVERWORLD.id())
    } else {
        (&NETHER, NETHER.id())
    };
    let (sx, sy, sz) = if current_dim == NETHER.id() {
        (pos.x * 8, pos.y, pos.z * 8)
    } else {
        (pos.x / 8, pos.y, pos.z / 8)
    };

    // Link to the nearest portal already recorded in the destination dimension.
    let mut best: Option<(i32, i32, i32)> = None;
    let mut best_dist = i64::MAX;
    for (d, x, y, z) in PORTAL_LINKS.lock().unwrap().iter() {
        if *d != dest_dim_id {
            continue;
        }
        let dx = (*x as i64) - (sx as i64);
        let dz = (*z as i64) - (sz as i64);
        let dist = dx * dx + dz * dz;
        if dist < best_dist {
            best_dist = dist;
            best = Some((*x, *y, *z));
        }
    }
    let (tx, tz) = if let Some((x, _, z)) = best {
        (x, z)
    } else {
        PORTAL_LINKS.lock().unwrap().push((dest_dim_id, sx, sy, sz));
        (sx, sz)
    };
    // Arrive above the destination; `ENTER_DIMENSION` snaps down to the nearest dry ground.
    // Starting high lets a portal at a low Y still find Nether land above the lava sea.
    let dest = [tx as f64 + 0.5, sy.max(100) as f64, tz as f64 + 0.5];

    for player in w.players() {
        if let Some(st) = w.entity(player) {
            info!("portal_tick: player {} at {:?} portal {:?}", player, st.pos.block(), pos);
            if st.pos.block() == pos {
                info!("portal_tick: teleporting to {:?}", dest);
                PENDING_PORTAL.lock().unwrap().push(player);
                w.teleport(player, Some(dest_dim), dest);
            }
        }
    }
    w.schedule_tick(pos, 10);
}

/// Schedule a spawner tick and remember when it is due, so a rejoin can tell a stopped spawner
/// from one that is already ticking.
fn schedule_spawner(w: &World, pos: BlockPos, ticks: u32) {
    w.schedule_tick(pos, ticks);
    SPAWNER_NEXT
        .lock()
        .unwrap()
        .insert([pos.x, pos.y, pos.z], w.game_time() + ticks as u64);
}

fn spawner_due(w: &World, pos: BlockPos) -> bool {
    let at = [pos.x, pos.y, pos.z];
    SPAWNER_NEXT
        .lock()
        .unwrap()
        .get(&at)
        .map_or(true, |&due| w.game_time() >= due)
}

/// A mob spawner: spawns its mob in the dark, stopped by nearby torches.
pub fn spawner_tick(e: &mut BlockEvent) {
    let w = e.world();
    let pos = e.pos();
    if block_of(w.block(pos)) != SPAWNER.id() {
        return;
    }
    // Vanilla's spawner delay: 200..=799 ticks (10..39.95 s), average ~500 ticks = 25 s.
    let delay = 200 + (noise::hash(w.seed(), pos.x as i64, pos.y as i64, w.game_time() as i64 ^ pos.z as i64) % 600) as u32;
    // Re-create the little spinning model if it is gone: this happens after leaving and
    // rejoining, since display entities aren't kept across sessions. The display itself carries
    // the full mob name, with the spawner block as a persistent fallback.
    let displays = weft_sdk::ai::Nearby::new(pos.center(), 2.5)
        .kind(&SPAWNER_DISPLAY)
        .list(&w);
    let mob = w.prop(pos, "mob").unwrap_or("none");
    // The block property is authoritative when set; only a cleared (`none`) property uses the
    // custom name carried by the display/block (from a third-party mod's spawn egg).
    let custom = if mob == "none" {
        displays.iter().find_map(|n| entity_name(&w, n.id)).or_else(|| custom_name(&w, pos))
    } else {
        None
    };
    if custom.is_some() || mob != "none" {
        if displays.is_empty() {
            spawn_spawner_display(&w, pos, custom.as_deref());
        }
    }
    if mob == "none" && custom.is_none() {
        schedule_spawner(&w, pos, delay);
        return;
    }
    // Only spawn in very low light: no strong sky or block light (vanilla's <=7 rule).
    if w.sky_light(pos) > 7 || w.block_light(pos) > 7 {
        schedule_spawner(&w, pos, delay);
        return;
    }
    let h = noise::hash(w.seed(), pos.x as i64, pos.y as i64, pos.z as i64);
    let offsets = [(-1i32, 0i32, -1i32), (-1, 0, 0), (-1, 0, 1), (0, 0, -1), (0, 0, 1), (1, 0, -1), (1, 0, 0), (1, 0, 1)];
    let (dx, _, dz) = offsets[(h % 8) as usize];
    let sp = pos.offset(dx, 0, dz);
    if w.block(sp) == 0 && w.block(sp.above()) == 0 && w.block(sp.below()) != 0 {
        if let Some(name) = custom {
            // Resolve the custom kind (and its registered model, including another mod's
            // `.geo.json`) by the full name from the spawn egg.
            if let Some(id) = EntityKind::lookup(&name) {
                w.spawn(Id::from(id), sp.center());
            }
        } else {
            let kind = match mob {
                "skeleton" => &entities::SKELETON,
                "spider" => &entities::SPIDER,
                "pig" => &entities::PIG,
                "sheep" => &entities::SHEEP,
                "cow" => &entities::COW,
                "chicken" => &entities::CHICKEN,
                "ghast" => &GHAST,
                "piglin" => &PIGLIN,
                "wither_skeleton" => &WITHER_SKELETON,
                _ => &entities::ZOMBIE,
            };
            w.spawn(kind, sp.center());
        }
    }
    schedule_spawner(&w, pos, delay);
}


// ---- portal arrival ground snapping ---------------------------------------------------------

fn is_solid_block(w: &World, p: BlockPos) -> bool {
    let s = w.block(p);
    s != 0 && s != u32::MAX && block_info(s).is_some_and(|i| i.solid() && i.liquid.is_none())
}

fn is_liquid_block(w: &World, p: BlockPos) -> bool {
    let s = w.block(p);
    s != 0 && s != u32::MAX && block_info(s).is_some_and(|i| i.liquid.is_some())
}

/// A safe spot in the Nether at `pos`: clear the feet and head (lava too, never the portal
/// frame's obsidian) and lay a netherrack platform under it when there is no solid ground - the
/// saved world may be older than the raised spawn pad, and a portal may land over lava.
fn nether_ground(w: &World, pos: BlockPos) {
    for dx in -1..=1 {
        for dy in 0..=2 {
            for dz in -1..=1 {
                let p = pos.offset(dx, dy, dz);
                let s = w.block(p);
                if s != 0 && block_of(s) != BASE_OBSIDIAN.id() {
                    w.set_block(p, 0);
                }
            }
        }
    }
    if !is_solid_block(w, pos.below()) {
        for dx in -2..=2 {
            for dz in -2..=2 {
                let p = pos.offset(dx, -1, dz);
                if !is_solid_block(w, p) {
                    w.set_block(p, NETHERRACK.id());
                }
            }
        }
    }
}

/// First flat standing spot at `(x,z)`, scanning down from `start_y`: solid non-liquid ground
/// directly below and clear non-solid, non-liquid room for feet and head. `None` if none.
fn safe_ground_y(w: &World, x: i32, z: i32, start_y: i32) -> Option<i32> {
    let mut y = start_y;
    while y > 0 {
        let feet = BlockPos::new(x, y, z);
        let head = BlockPos::new(x, y + 1, z);
        if is_solid_block(w, BlockPos::new(x, y - 1, z))
            && !is_solid_block(w, feet)
            && !is_solid_block(w, head)
            && !is_liquid_block(w, feet)
            && !is_liquid_block(w, head)
        {
            return Some(y);
        }
        y -= 1;
    }
    None
}

/// Finish a portal arrival in the destination region: put the player on dry ground, clear a
/// small space and place the portal behind them. This runs from `world_tick`, not from
/// `ENTER_DIMENSION`, because that event's world is still the source dimension.
fn land_portal_arrival(w: &World, player: u64) {
    let Some(target) = w.component(player, &PENDING_LANDING) else { return };
    if target == 0 || target != w.dimension() {
        return;
    }
    let Some(st) = w.entity(player) else { return };
    let (x, z) = (st.pos.block().x, st.pos.block().z);
    let pos = safe_ground_near(w, x, z, st.pos.block().y).unwrap_or_else(|| {
        if w.dimension() == NETHER.id() {
            // Last resort: the safe obsidian spawn pad.
            let sy = crate::worldgen::spawn_y(w.seed());
            BlockPos::new(crate::worldgen::SPAWN_X, sy + 1, crate::worldgen::SPAWN_Z)
        } else {
            st.pos.block()
        }
    });
    if w.dimension() == NETHER.id() {
        nether_ground(w, pos);
    } else {
        for dx in -1..=1 {
            // Clear feet/head space but never the ground block at `pos.y - 1`.
            for dy in 0..=2 {
                for dz in -1..=1 {
                    let p = pos.offset(dx, dy, dz);
                    let s = w.block(p);
                    if s != 0 && block_of(s) != BASE_OBSIDIAN.id() && block_of(s) != BASE_LAVA.id() {
                        w.set_block(p, 0);
                    }
                }
            }
        }
    }
    let behind = pos.offset(0, 0, -1);
    if w.block(behind) == 0 {
        let state = PORTAL.with(&[("facing", "north")]);
        let state = if state == u32::MAX { PORTAL.id() } else { state };
        w.set_block(behind, state);
        w.schedule_tick(behind, 20);
    }
    w.teleport(player, None, [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5]);
    w.set_component(player, &PENDING_LANDING, 0u32);
}

/// Find a safe landing spot near `(x, z)`, searching outward in rings. A portal may land over a
/// lava lake, where the exact column has no standing spot; the nearest dry ground is used instead.
fn safe_ground_near(w: &World, x: i32, z: i32, start_y: i32) -> Option<BlockPos> {
    for radius in 0i32..=24 {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if radius > 0 && dx.abs().max(dz.abs()) != radius {
                    continue;
                }
                if let Some(y) = safe_ground_y(w, x + dx, z + dz, start_y) {
                    return Some(BlockPos::new(x + dx, y, z + dz));
                }
            }
        }
    }
    None
}


// ---- mob spawner: eggs, the spinning model inside, and light -----------------------------------

/// Egg name (no namespace, no `_spawn_egg`) -> the spawner `mob` property value.
fn mob_prop(name: &str) -> Option<&'static str> {
    match name {
        "zombie" => Some("zombie"),
        "skeleton" => Some("skeleton"),
        "spider" => Some("spider"),
        "pig" => Some("pig"),
        "sheep" => Some("sheep"),
        "cow" => Some("cow"),
        "chicken" => Some("chicken"),
        "ghast" => Some("ghast"),
        "piglin" => Some("piglin"),
        "wither_skeleton" => Some("wither_skeleton"),
        _ => None,
    }
}

/// The entity kind name a spawner's `mob` property draws as.
fn mob_full_name(mob: &str) -> &'static str {
    match mob {
        "zombie" => "base:zombie",
        "skeleton" => "base:skeleton",
        "spider" => "base:spider",
        "pig" => "base:pig",
        "sheep" => "base:sheep",
        "cow" => "base:cow",
        "chicken" => "base:chicken",
        "ghast" => "nether:ghast",
        "piglin" => "nether:piglin",
        "wither_skeleton" => "nether:wither_skeleton",
        _ => "base:zombie",
    }
}

fn name_bytes(name: Option<&str>) -> [u8; 64] {
    let mut bytes = [0u8; 64];
    if let Some(name) = name {
        let name = &name.as_bytes()[..name.len().min(63)];
        bytes[..name.len()].copy_from_slice(name);
    }
    bytes
}

fn read_name(bytes: [u8; 64]) -> Option<String> {
    let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    if n == 0 {
        return None;
    }
    std::str::from_utf8(&bytes[..n]).ok().map(str::to_string)
}

/// Read the custom mob kind name stored on a spawner block (survives leaving/rejoining).
fn custom_name(w: &World, pos: BlockPos) -> Option<String> {
    read_name(w.component(pos, &SPAWNER_MOB_BYTES)?)
}

/// Read the custom mob kind name carried by the little display entity.
fn entity_name(w: &World, id: u64) -> Option<String> {
    read_name(w.component(id, &SPAWNER_MOB_NAME)?)
}

/// Store (or clear) a custom mob kind name on the spawner block.
fn set_custom_name(w: &World, pos: BlockPos, name: Option<&str>) {
    w.set_component(pos, &SPAWNER_MOB_BYTES, name_bytes(name));
}

/// Replace the little model in a placed spawner. `custom` is the full kind name from any mod's
/// spawn egg; `None` uses the spawner's built-in `mob` property. The name is stored on the block
/// so the model can be recreated after a rejoin or chunk reload.
fn spawn_spawner_display(w: &World, pos: BlockPos, custom: Option<&str>) {
    set_custom_name(w, pos, custom);
    let near = weft_sdk::ai::Nearby::new(pos.center(), 2.5).kind(&SPAWNER_DISPLAY);
    near.visit(w, |n| w.despawn(n.id));
    let mob = w.prop(pos, "mob").unwrap_or("none");
    let name: Option<String> = custom
        .map(str::to_string)
        .or_else(|| (mob != "none").then(|| mob_full_name(mob).to_string()));
    let Some(name) = name else { return };
    let where_at = pos.center().offset(0.0, 0.5, 0.0);
    let id = w.spawn_with(&SPAWNER_DISPLAY, where_at, &Spawn::new());
    w.set_component(id, &SPAWNER_AT, [pos.x, pos.y, pos.z]);
    w.set_component(id, &SPAWNER_MOB_NAME, name_bytes(Some(&name)));
    w.set_appearance(id, Some(&name));
}

/// What a placed spawner does when placed: start its scheduled spawning and its little model.
pub fn spawner_placed(w: &World, pos: BlockPos) {
    schedule_spawner(w, pos, 200);
    spawn_spawner_display(w, pos, None);
}

/// Reset the spinning models around a player after a join/dimension change. Scheduled block
/// ticks and display entities may be gone, but each spawner keeps its mob name on the block.
fn refresh_spawners(w: &World, center: Vec3) {
    let c = center.block();
    for dx in -24..=24 {
        for dz in -24..=24 {
            for dy in -12..=12 {
                let p = c.offset(dx, dy, dz);
                if block_of(w.block(p)) != SPAWNER.id() {
                    continue;
                }
                let custom = custom_name(w, p);
                if custom.is_none() && w.prop(p, "mob").unwrap_or("none") == "none" {
                    continue;
                }
                let has_display = weft_sdk::ai::Nearby::new(p.center(), 2.5)
                    .kind(&SPAWNER_DISPLAY)
                    .count(w) > 0;
                if !has_display {
                    spawn_spawner_display(w, p, custom.as_deref());
                }
                // A rejoin loses scheduled ticks even though the block and its display survive.
                if spawner_due(w, p) {
                    schedule_spawner(w, p, 200);
                }
            }
        }
    }
}

/// Right-click on a spawner. Any mod's `<mob>_spawn_egg` sets which mob it makes (and is
/// consumed); with an empty hand it cycles through the built-in mob list as before.
pub fn spawner_use(u: &mut Use) -> bool {
    let w = u.world();
    let pos = u.pos();
    let player = u.player();
    let slot = w.selected_slot(player);
    let inv = w.inventory(player);
    let stack = inv.get(slot);
    let name = name_of(abi::entry_kind::ITEM, stack.item);
    if let Some(kind) = name.strip_suffix("_spawn_egg") {
        // Set the built-in property when we know the mob; custom mobs ride on the display entity.
        let prop = kind.rsplit(':').next().and_then(mob_prop);
        w.prop_set(pos, "mob", prop.unwrap_or("none"));
        if stack.count > 1 {
            inv.set(slot, ItemStack::new(stack.item, stack.count - 1));
        } else {
            inv.set(slot, ItemStack::EMPTY);
        }
        spawn_spawner_display(&w, pos, Some(kind));
        // Egg insertion starts a fresh cycle; a previously scheduled tick may already have run.
        schedule_spawner(&w, pos, 200);
        return true;
    }
    let cur = w.prop(pos, "mob").unwrap_or("none");
    let opts = ["zombie", "skeleton", "spider", "pig", "sheep", "cow", "chicken", "ghast", "piglin", "wither_skeleton", "none"];
    let next = opts
        .iter()
        .position(|&m| m == cur)
        .map_or(opts[0], |i| opts[(i + 1) % opts.len()]);
    w.prop_set(pos, "mob", next);
    spawn_spawner_display(&w, pos, None);
    schedule_spawner(&w, pos, 200);
    true
}

/// Tick the tiny model inside a spawner: spin it, match the spawner's mob, give off smoke.
fn spawner_display_tick(t: &EntityTick) {
    let w = t.world();
    let now = w.game_time();
    for &id in t.ids() {
        let Some(at) = w.component(id, &SPAWNER_AT) else { continue };
        let p = BlockPos::new(at[0], at[1], at[2]);
        if block_of(w.block(p)) != SPAWNER.id() {
            w.despawn(id);
            continue;
        }
        let mob = w.prop(p, "mob").unwrap_or("none");
        let name = if mob != "none" {
            mob_full_name(mob).to_string()
        } else {
            entity_name(&w, id).or_else(|| custom_name(&w, p)).unwrap_or_default()
        };
        if name.is_empty() {
            w.despawn(id);
            continue;
        }
        // Keep the display's remembered name in sync with the spawner's current setting.
        w.set_component(id, &SPAWNER_MOB_NAME, name_bytes(Some(&name)));
        w.set_appearance(id, Some(&name));
        // Vanilla's spawner model slowly turns, a full circle every ~30 seconds.
        let yaw = (now as f32 * 0.012) % std::f32::consts::TAU;
        w.entity_modify(id).yaw(yaw).pos(p.center().offset(0.0, 0.5, 0.0));
        // A wisp of smoke now and then, as vanilla's spawner does.
        if now % 20 == (id % 20) as u64 {
            w.spawn_particles(&Particle::named("core:smoke"), p.center().offset(0.0, 0.6, 0.0))
                .count(1)
                .spread(0.35)
                .speed(0.15);
        }
    }
}
