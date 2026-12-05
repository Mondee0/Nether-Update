//! Flint and steel, fire, and working Nether portals.
use weft_sdk::*;

use crate::blocks::{BASE_LAVA, BASE_OBSIDIAN, FIRE, PORTAL, SPAWNER};
use base_api::blocks::BED;
use crate::NETHER;
use base_api::entities;

/// Portal positions created by flint and steel, keyed by dimension. Used to link portals
/// across dimensions without cross-dimension block access.
static PORTAL_LINKS: std::sync::Mutex<Vec<(u32, i32, i32, i32)>> =
    std::sync::Mutex::new(Vec::new());
static PENDING_PORTAL: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

pub static FLINT_AND_STEEL: Item = Item::named("flint_and_steel");
pub static GOLD_NUGGET: Item = Item::named("gold_nugget");
pub static NETHER_QUARTZ: Item = Item::named("nether_quartz");
pub static BONE_MEAL: Item = Item::named("bone_meal");
pub static NETHERITE_SCRAP: Item = Item::named("netherite_scrap");
pub static NETHERITE_INGOT: Item = Item::named("netherite_ingot");
pub static BURNING: DamageCause = DamageCause::named("burn");
static CRAFTING: RecipeKind = RecipeKind::named("base:crafting");
static OVERWORLD: Dimension = Dimension::named("base:overworld");

pub fn register(r: &mut Registry) {
    r.damage_cause(&BURNING).death_message("death.nether.burned");

    r.item(&FLINT_AND_STEEL)
        .max_stack(1)
        .durability(64)
        .tab(&base_api::tabs::TOOLS)
        .on_use(ignite);

    r.item(&GOLD_NUGGET).tab(&base_api::tabs::INGREDIENTS);
    r.item(&NETHER_QUARTZ).tab(&base_api::tabs::INGREDIENTS);
    r.item(&BONE_MEAL).tab(&base_api::tabs::INGREDIENTS).on_use(bone_meal_use);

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

    // When a portal teleports someone, clear space and place a portal behind them.
    r.on_event(&actions::ENTER_DIMENSION, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            let mut pending = PENDING_PORTAL.lock().unwrap();
            if !pending.contains(&e.entity) {
                continue;
            }
            pending.retain(|&p| p != e.entity);
            drop(pending);
            let Some(st) = w.entity(e.entity) else { continue };
            // `w` is the destination dimension on `ENTER_DIMENSION`. Snap to flat solid ground.
            let (x, z) = (st.pos.block().x, st.pos.block().z);
            let pos = match safe_ground_y(&w, x, z, st.pos.block().y) {
                Some(y) => BlockPos::new(x, y, z),
                None => st.pos.block(),
            };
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
            let behind = pos.offset(0, 0, -1);
            if w.block(behind) == 0 {
                let state = PORTAL.with(&[("facing", "north")]);
                let state = if state == u32::MAX { PORTAL.id() } else { state };
                w.set_block(behind, state);
                w.schedule_tick(behind, 20);
            }
            // Stand on top of the flat ground, not in the air above it.
            w.teleport(e.entity, None, [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5]);
        }
    });
    r.item(&NETHERITE_SCRAP).tab(&base_api::tabs::INGREDIENTS);
    r.item(&NETHERITE_INGOT).tab(&base_api::tabs::INGREDIENTS);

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
            .tag("armor_piece")
            .tag(&format!("armor_{}/netherite", ["head", "chest", "legs", "feet"][slot]))
            .wearable(base_api::slots::EQUIPMENT[slot], inflate, &format!("armor/netherite_{}", layer))
            .tab(&base_api::tabs::COMBAT);
    }

    // Smelt ancient debris into netherite scrap.
    static SMELTING: RecipeKind = RecipeKind::named("base:smelting");
    r.shapeless(&SMELTING, "netherite_scrap", 1, &["ancient_debris"], 200);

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
    // Arrive at the destination; `ENTER_DIMENSION` snaps down to flat solid ground there.
    let dest = [tx as f64 + 0.5, sy as f64, tz as f64 + 0.5];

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

/// A mob spawner: spawns its mob in the dark, stopped by nearby torches.
pub fn spawner_tick(e: &mut BlockEvent) {
    let w = e.world();
    let pos = e.pos();
    if w.block(pos) != SPAWNER.id() {
        return;
    }
    let mob = w.prop(pos, "mob").unwrap_or("none");
    if mob == "none" {
        w.schedule_tick(pos, 200);
        return;
    }
    // Torches (or any light above 11) stop spawning.
    if w.light(pos) > 11 {
        w.schedule_tick(pos, 200);
        return;
    }
    let h = noise::hash(w.seed(), pos.x as i64, pos.y as i64, pos.z as i64);
    if h % 4 != 0 {
        w.schedule_tick(pos, 200);
        return;
    }
    let offsets = [(-1i32, 0i32, -1i32), (-1, 0, 0), (-1, 0, 1), (0, 0, -1), (0, 0, 1), (1, 0, -1), (1, 0, 0), (1, 0, 1)];
    let (dx, _, dz) = offsets[(h % 8) as usize];
    let sp = pos.offset(dx, 0, dz);
    if w.block(sp) == 0 && w.block(sp.above()) == 0 && w.block(sp.below()) != 0 {
        let kind = match mob {
            "zombie" => &entities::ZOMBIE,
            "skeleton" => &entities::SKELETON,
            "spider" => &entities::SPIDER,
            "pig" => &entities::PIG,
            "sheep" => &entities::SHEEP,
            "cow" => &entities::COW,
            "chicken" => &entities::CHICKEN,
            _ => &entities::ZOMBIE,
        };
        w.spawn(kind, sp.center());
    }
    w.schedule_tick(pos, 200);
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
