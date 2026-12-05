//! Nether mobs.
use weft_sdk::*;
use weft_sdk::noise::Rng;

use crate::NETHER;

pub static PIGLIN: EntityKind = EntityKind::named("piglin");
pub static WITHER_SKELETON: EntityKind = EntityKind::named("wither_skeleton");
pub static GHAST: EntityKind = EntityKind::named("ghast");
pub static GHAST_FIREBALL: EntityKind = EntityKind::named("ghast_fireball");

static INITIALIZED: Component<u8> = Component::named("nether:piglin_initialized");
static WITHER_INITIALIZED: Component<u8> = Component::named("nether:wither_initialized");

// ---- Ghast owned flying (vanilla Minecraft `GhastMoveControl` + `AIRandomFly` + `AILookAround`) ----

/// Vanilla `FOLLOW_RANGE`.
const GHAST_FOLLOW_RANGE: f64 = 100.0;
/// Vanilla `AIFireballAttack`/`ShootFireballGoal` range (and `<4096` squared distance = 64).
const GHAST_ATTACK_RANGE: f64 = 64.0;
/// Vanilla `AIRandomFly`/`FlyRandomlyGoal` wander distance.
const GHAST_WANDER: f64 = 16.0;
/// Vanilla `GhastMoveControl`/`GhastMoveHelper` velocity impulse per tick.
const GHAST_IMPULSE: f64 = 0.1;
/// Vanilla air friction retained per tick in `FlyingMob.travel`.
const GHAST_DRAG: f64 = 0.91;
/// Vanilla `AIRandomFly` re-pick when distance squared is below this.
const GHAST_REACHED: f64 = 1.0;
/// Vanilla `AIRandomFly` re-pick when distance squared is above this.
const GHAST_MAX_WANDER2: f64 = 3600.0;
/// Weft ticks per second; owned `motion` is per tick (vanilla `deltaMovement`), `vel` blocks/sec.
const GHAST_TPS: f64 = 20.0;

/// Current owned waypoint (blocks), vanilla `moveHelper` target.
static GHAST_WANT: Component<[f32; 3]> = Component::named("nether:ghast_want");
/// Whether a waypoint is set (vanilla `moveHelper.isUpdating`).
static GHAST_WANTED: Component<u8> = Component::named("nether:ghast_wanted");
/// Vanilla `courseChangeCooldown`.
static GHAST_COOLDOWN: Component<i32> = Component::named("nether:ghast_cooldown");

pub fn register(r: &mut Registry) {
    r.entity_component(&INITIALIZED, 0u8, 0);
    r.entity_component(&WITHER_INITIALIZED, 0u8, 0);
    r.entity_component(&GHAST_WANT, [0.0f32; 3], 0);
    r.entity_component(&GHAST_WANTED, 0u8, 0);
    r.entity_component(&GHAST_COOLDOWN, 0i32, 0);
    r.set_model(&PIGLIN, "piglin");
    r.set_model(&WITHER_SKELETON, "wither_skeleton");
    r.entity(&PIGLIN)
        .size(0.6, 1.95)
        .max_health(16.0)
        .walk_speed(2.6)
        .attack_damage(5.0)
        .reach(1.3)
        .equipment()
        .sound("ambient")
        .sound("hurt")
        .sound("death")
        // Death smoke is spawned at the entity's last position; if that cube has unloaded the
        // engine's particle spawn indexes an invalid state (the stock crash). Keep the sound.
        .effect("death", "", "none")
        .brain(
            ai::Brain::new()
                .rule(ai::Rule::sensor("piglin:sight", |ctx| {
                    let w = ctx.world();
                    let id = ctx.id();
                    if let Some(st) = w.entity(id) {
                        if let Some((source, _)) = ai::nearest_player(w, &st, 16.0) {
                            if !wears_gold_armor(w, source) {
                                w.set_component(
                                    id,
                                    &ai::ANGER,
                                    abi::BrainMemory {
                                        source,
                                        time: w.game_time().saturating_add(40),
                                    },
                                );
                            }
                        }
                    }
                })
                .every(5))
                .rule(ai::chase(20.0, 1.0))
                .rule(ai::melee())
                .rule(ai::wander(0.6, 10.0))
                .neutral(),
        );

    r.entity(&WITHER_SKELETON)
        .size(0.7, 2.4)
        .max_health(20.0)
        .walk_speed(2.0)
        .attack_damage(4.0)
        .reach(1.5)
        .equipment()
        .sound("ambient")
        .sound("hurt")
        .sound("death")
        .effect("death", "", "none")
        .tag("immune/fire")
        .tag("immune/lava")
        .tag("immune/drown")
        .tag("immune/base:withered")
        .tag("immune_effect/base:wither")
        .tag("immune_effect/base:poison")
        .brain(
            ai::Brain::new()
                .rule(ai::chase(20.0, 1.2))
                .rule(ai::melee())
                .rule(ai::wander(0.5, 10.0))
                .neutral(),
        );

    // Drops.
    r.loot(WITHER_SKELETON.loot())
        .pool(Pool::new().items("base:bone", 0, 2))
        .pool(Pool::new().items("base:coal", 0, 1))
        .pool(Pool::new().items("base:stone_sword", 0, 1));

    r.natural_spawn(&WITHER_SKELETON)
        .dimension(&NETHER)
        .ground("nether_bricks")
        .biome("#nether")
        .light(0, 7)
        .pack_size(1, 3)
        .weight(4);

    r.set_model(&GHAST, "ghast");
    r.entity(&GHAST)
        .size(4.0, 4.0)
        .max_health(10.0)
        .walk_speed(1.0)
        .modifier(Modifier::add(&attribute::CAN_FLY, 1.0))
        .tag("immune/fire")
        .tag("immune/lava")
        .tag("entity.no_gravity")
        .sound("ambient")
        .sound("hurt")
        .sound("death")
        .effect("death", "", "none")
        .brain(
            ai::Brain::new()
                .aggressive(GHAST_FOLLOW_RANGE)
                .rule(
                    ai::Rule::action(
                        "shoot",
                        ai::USE,
                        |ctx| {
                            ai::follow_memory(ctx, &ai::ANGER, 4)?;
                            let w = ctx.world();
                            let st = w.entity(ctx.id())?;
                            let (id, _) = ai::target(w, ctx.id(), &st, GHAST_ATTACK_RANGE)?;
                            Some(ai::Offer::new(id, 50.0))
                        },
                        |ctx, phase, offer| {
                            let w = ctx.world();
                            if phase == ai::Phase::Step
                                && let (Some(st), Some(target)) = (w.entity(ctx.id()), w.entity(offer.target()))
                            {
                                let eye = st.eye();
                                let d = [
                                    target.pos.x - st.pos.x,
                                    target.pos.y + target.size.eye as f64 * 0.7 - eye.y,
                                    target.pos.z - st.pos.z,
                                ];
                                let flat = (d[0] * d[0] + d[2] * d[2]).sqrt();
                                let len = (flat * flat + d[1] * d[1]).sqrt().max(0.1);
                                const SPEED: f64 = 1.0;
                                let v = [d[0] / len * SPEED, d[1] / len * SPEED, d[2] / len * SPEED];
                                w.spawn_with(
                                    &GHAST_FIREBALL,
                                    [st.pos.x, eye.y, st.pos.z],
                                    &Spawn::new()
                                        .owner(ctx.id())
                                        .velocity(v)
                                        .inherit_velocity()
                                        .yaw(yaw_toward([0.0; 3], d)),
                                );
                            }
                        },
                    )
                    .reads(&ai::ANGER)
                    .step_every(60),
                )
        )
        // The ghast owns its flying instead of the engine's navigation (see `ghast_fly`).
        .on_tick(ghast_fly);

    // Fireball projectile.
    r.set_model(&GHAST_FIREBALL, Model::from(vec![
        ModelPart::new("core", [0.0, 0.0, 0.0]).cuboid([-2.0, -2.0, -2.0], [4.0, 4.0, 4.0], [0.0, 0.0]),
    ]).uv_size(16, 16));
    r.entity(&GHAST_FIREBALL)
        .size(1.0, 1.0)
        .max_health(1.0)
        .texture("fireball")
        .tag("no_breath_bubbles")
        .projectile(Projectile::new().damage(6.0).drag(0.99, 0.8))
        .no_egg();

    r.natural_spawn(&GHAST)
        .dimension(&NETHER)
        .biome("#nether")
        .ground("#piglin_spawnable")
        .light(0, 15)
        .pack_size(1, 2)
        .weight(1);

    // Fireball explosions.
    r.on_event(&actions::PROJECTILE_HIT, |batch| {
        let w = batch.world();
        for e in batch.iter() {
            // Check if projectile is a ghast fireball.
            let Some(st) = w.entity(e.projectile) else { continue };
            if st.kind != GHAST_FIREBALL.id() {
                continue;
            }
            let pos = e.pos;
            // Damage players in blast radius.
            for player in w.players() {
                if let Some(pst) = w.entity(player) {
                    let dx = pst.pos.x - pos.x as f64;
                    let dy = pst.pos.y - pos.y as f64;
                    let dz = pst.pos.z - pos.z as f64;
                    if dx * dx + dy * dy + dz * dz <= 16.0 {
                        w.damage(player, Damage::new(6.0, &DamageCause::named("core:explosion")));
                    }
                }
            }
            // Ignite blocks in a small radius.
            for dx in -2..=2 {
                for dy in -2..=2 {
                    for dz in -2..=2 {
                        let p = pos.offset(dx, dy, dz);
                        if w.block(p) == 0 {
                            w.set_block(p, crate::blocks::FIRE.id());
                            w.schedule_tick(p, 100);
                        }
                    }
                }
            }
        }
    });

    r.on_event(&actions::SPAWN, |batch| {
        let w = batch.world();
        for spawned in batch.iter() {
            if spawned.kind == PIGLIN.id() {
                if let Some(g) = w.inventory(spawned.entity).find_group(EQUIPMENT_GROUP) {
                    let mut rng = Rng(w.seed() ^ spawned.entity);
                    if rng.float() < 0.45 && g.len() > 4 {
                        g.set(4, ItemStack::new(Item::named("base:gold_sword").id(), 1));
                    }
                    for slot in 0u32..4 {
                        if rng.float() < 0.10 && slot < g.len() {
                            let item = match slot {
                                0 => "base:gold_helmet",
                                1 => "base:gold_chestplate",
                                2 => "base:gold_leggings",
                                _ => "base:gold_boots",
                            };
                            g.set(slot, ItemStack::new(Item::named(item).id(), 1));
                        }
                    }
                }
            } else if spawned.kind == WITHER_SKELETON.id() {
                if let Some(g) = w.inventory(spawned.entity).find_group(EQUIPMENT_GROUP) {
                    if g.len() > 0 {
                        g.set(0, ItemStack::new(Item::named("base:stone_sword").id(), 1));
                    }
                }
            }
        }
    });

    r.natural_spawn(&PIGLIN)
        .dimension(&NETHER)
        .biome("#nether")
        .ground("#piglin_spawnable")
        .light(0, 11)
        .pack_size(3, 4)
        .weight(5);
}

fn wears_gold_armor(w: &World, player: u64) -> bool {
    if let Some(g) = w.inventory(player).find_group(EQUIPMENT_GROUP) {
        for slot in 0..g.len() {
            let s = g.get(slot);
            let name = name_of(abi::entry_kind::ITEM, s.item);
            if name.contains("gold_") {
                return true;
            }
        }
    }
    false
}

// ---- Ghast owned flying ---------------------------------------------------------------------

/// A random in [0,1) from the world seed, entity, tick and a salt.
fn rand01(w: &World, id: u64, now: u64, k: i64) -> f64 {
    (weft_sdk::noise::hash(w.seed(), id as i64, now as i64, k) % 10000) as f64 / 10000.0
}

/// A random in [-1,1).
fn rand_unit(w: &World, id: u64, now: u64, k: i64) -> f64 {
    rand01(w, id, now, k) * 2.0 - 1.0
}

/// Vanilla `GhastMoveControl.isNotColliding` / `willCollide`: would a box move `dir * steps` hit
/// a block? Approximated with a center ray (the engine also clips on collision).
fn will_collide(w: &World, id: u64, st: &EntityState, dir: [f64; 3], steps: f64) -> bool {
    if steps <= 1.0 {
        return false;
    }
    let h = st.size.height as f64;
    let from = st.pos.offset(0.0, h * 0.5, 0.0);
    w.raycast(from, Vec3::new(dir[0], dir[1], dir[2]), steps, Ray::blocks().skip(id))
        .is_some_and(|hit| hit.distance + 1e-3 < steps)
}

/// Vanilla Minecraft Ghast flight, owned by the mob rather than the engine's navigation:
/// `GhastMoveControl`, `AIRandomFly` and `AILookAround`, matching vanilla constants.
///
/// * Motion `motion` is per-tick like vanilla `deltaMovement`; `World::entity_modify.velocity`
///   is blocks/sec, so `motion` is scaled by [`GHAST_TPS`].
/// * `GhastMoveControl`: every `courseChangeCooldown` ticks add a `GHAST_IMPULSE` toward the
///   waypoint if the path is clear (`will_collide` false), else drop it (`WAIT`).
/// * `motion *= GHAST_DRAG` every tick (vanilla air friction 0.91).
/// * `AIRandomFly`: pick a random waypoint `GHAST_WANDER` blocks around, re-picking when no
///   waypoint, within `GHAST_REACHED`, or beyond `GHAST_MAX_WANDER2`.
/// * `AILookAround`: face the target within range, else face the direction of travel.
///
/// Fire/lava immune, no gravity, `CAN_FLY` are unchanged; fireball combat is separate.
fn ghast_fly(t: &EntityTick) {
    let w = t.world();
    let now = w.game_time();
    for &id in t.ids() {
        let Some(st) = w.entity(id) else { continue };
        let pos = st.pos;

        let mut want = w.component(id, &GHAST_WANT).unwrap_or([0.0; 3]);
        let mut wanted = w.component(id, &GHAST_WANTED).unwrap_or(0);
        let mut cooldown = w.component(id, &GHAST_COOLDOWN).unwrap_or(0);

        // `AIRandomFly`: pick a fresh waypoint.
        let (mut dxw, mut dyw, mut dzw) = (want[0] as f64 - pos.x, want[1] as f64 - pos.y, want[2] as f64 - pos.z);
        let d2 = dxw * dxw + dyw * dyw + dzw * dzw;
        if wanted == 0 || d2 < GHAST_REACHED || d2 > GHAST_MAX_WANDER2 {
            let rx = rand_unit(&w, id, now, 0);
            let ry = rand_unit(&w, id, now, 1);
            let rz = rand_unit(&w, id, now, 2);
            want = [
                (pos.x + rx * GHAST_WANDER) as f32,
                (pos.y + ry * GHAST_WANDER) as f32,
                (pos.z + rz * GHAST_WANDER) as f32,
            ];
            wanted = 1;
            dxw = want[0] as f64 - pos.x;
            dyw = want[1] as f64 - pos.y;
            dzw = want[2] as f64 - pos.z;
        }

        // Owned per-tick motion, converted to/from blocks/sec.
        let mut motion = [st.vel.x / GHAST_TPS, st.vel.y / GHAST_TPS, st.vel.z / GHAST_TPS];

        // `GhastMoveControl.onUpdateMoveHelper`: `if (courseChangeCooldown-- <= 0)`.
        let d3sq = dxw * dxw + dyw * dyw + dzw * dzw;
        let c0 = cooldown;
        cooldown -= 1;
        if c0 <= 0 {
            cooldown += ((weft_sdk::noise::hash(w.seed(), id as i64, now as i64, 4) % 5) + 2) as i32;
            let d3 = d3sq.sqrt();
            if d3 > 1e-4 {
                let dir = [dxw / d3, dyw / d3, dzw / d3];
                if !will_collide(&w, id, &st, dir, d3) {
                    motion[0] += dir[0] * GHAST_IMPULSE;
                    motion[1] += dir[1] * GHAST_IMPULSE;
                    motion[2] += dir[2] * GHAST_IMPULSE;
                } else {
                    wanted = 0; // vanilla `action = WAIT`
                }
            }
        }

        // Vanilla `FlyingMob.travel` air friction.
        motion[0] *= GHAST_DRAG;
        motion[1] *= GHAST_DRAG;
        motion[2] *= GHAST_DRAG;

        // `AILookAround`: face target if one is in range, else face travel direction.
        let yaw = if let Some((_, target)) = ai::target(&w, id, &st, GHAST_ATTACK_RANGE) {
            let dx = target.pos.x - pos.x;
            let dz = target.pos.z - pos.z;
            yaw_toward(Vec3::new(0.0, 0.0, 0.0), Vec3::new(dx, 0.0, dz))
        } else {
            yaw_toward(Vec3::new(0.0, 0.0, 0.0), Vec3::new(motion[0], 0.0, motion[2]))
        };

        w.entity_modify(id)
            .velocity(Vec3::new(motion[0] * GHAST_TPS, motion[1] * GHAST_TPS, motion[2] * GHAST_TPS))
            .yaw(yaw);

        w.set_component(id, &GHAST_WANT, want);
        w.set_component(id, &GHAST_WANTED, wanted);
        w.set_component(id, &GHAST_COOLDOWN, cooldown);
    }
}
