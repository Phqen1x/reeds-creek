//! Draws what the factory simulation holds: buildings, loads on flumes, moving parts,
//! dust and sparkle, the Mint wagon, and alarm lamps over machines in trouble.
use crate::fac::{dvec, tile_center, Ev, Status, T2, ROAD_Z};
use crate::sim::{Kind, MKind, Mountain, CELLS, CELL, WORLD_HALF};
use crate::world::{ground_height, hash, Fx, Models, Sfx};
use crate::{Args, Evs, Game};
use crate::physics::{self, debris, fling, Pop, Shake};
use bevy::{
    light::NotShadowCaster,
    prelude::*,
    world_serialization::WorldAssetRoot,
};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

pub const BELT_Y: f32 = 0.72;

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Views>()
            .add_systems(Update, (sync_buildings, sync_items, animate, sim_effects, wagons, particles, sounds).chain());
    }
}

#[derive(Resource, Default)]
pub struct Views {
    pub blds: HashMap<T2, (Entity, MKind, u8)>,
    pub items: HashMap<u64, (Entity, u8)>,
    pub alarms: HashMap<T2, Entity>,
}

#[derive(Component)]
pub struct BldView(pub T2);

#[derive(Component)]
struct Pestle {
    tile: T2,
    slot: f32,
}
#[derive(Component)]
struct Drum(T2);
#[derive(Component)]
struct Arm {
    tile: T2,
    yaw: f32,
}
#[derive(Component)]
struct Needle {
    tile: T2,
    a: f32,
}
#[derive(Component)]
struct Rocking(T2);
#[derive(Component)]
struct Forge(T2);
#[derive(Component)]
struct Flash {
    tile: T2,
}
#[derive(Component)]
pub struct ItemView(pub u64);
#[derive(Component)]
struct PingMark;
#[derive(Component)]
struct Alarm;

#[derive(Component)]
pub struct Particle {
    pub vel: Vec3,
    pub life: f32,
    pub max: f32,
    pub size: f32,
    pub grav: f32,
}

#[derive(Component)]
struct Trip {
    path: Vec<Vec3>,
    seg: usize,
    t: f32,
}

pub fn dir_rot(d: u8) -> Quat {
    Quat::from_rotation_y(-(d as f32) * FRAC_PI_2)
}

pub fn tile_pos(t: T2) -> Vec3 {
    let (x, z) = tile_center(t);
    Vec3::new(x, 0.0, z)
}

/// Where a load on a flume sits in the world.
pub fn item_pos(tile: T2, dir: u8, prog: f32, id: u64) -> Vec3 {
    let d = dvec(dir);
    let c = tile_pos(tile);
    let wob = (hash(id as i32, 3) - 0.5) * 0.18;
    let side = Vec3::new(-d.1 as f32, 0.0, d.0 as f32) * wob;
    c + Vec3::new(d.0 as f32, 0.0, d.1 as f32) * (prog - 0.5) * 2.0 + side + Vec3::Y * BELT_Y
}

fn spawn_building(commands: &mut Commands, models: &Models, fx: &Fx, kind: MKind, t: T2, dir: u8) -> Entity {
    let def = crate::sim::mdef(kind);
    let pos = tile_pos(t);
    let mut e = commands.spawn((BldView(t), Transform::from_translation(pos).with_rotation(dir_rot(dir)), Visibility::default()));
    if matches!(kind, MKind::DigCrew | MKind::Rocker | MKind::Depot) {
        e.insert(crate::cast::Crew(kind));
    }
    e.with_children(|p| {
        match kind {
            MKind::Rocker => {
                p.spawn((Rocking(t), Transform::default(), Visibility::default())).with_children(|r| {
                    r.spawn(WorldAssetRoot(models.get(def.model)));
                });
            }
            MKind::Detector => {
                // the arch straddles a flume
                p.spawn(WorldAssetRoot(models.get("flume")));
                p.spawn(WorldAssetRoot(models.get(def.model)));
                p.spawn((
                    Needle { tile: t, a: 0.0 },
                    WorldAssetRoot(models.get("detector_needle")),
                    Transform::from_xyz(0.95, 1.05, 0.19),
                ));
                p.spawn((
                    Flash { tile: t },
                    PointLight { color: Color::srgb(1.0, 0.8, 0.35), intensity: 0.0, range: 6.0, ..default() },
                    Transform::from_xyz(0.0, 1.9, 0.0),
                ));
            }
            _ => {
                p.spawn(WorldAssetRoot(models.get(def.model)));
            }
        }
        match kind {
            MKind::StampMill => {
                // firing order 1-3-5-2-4
                let slots = [0.0, 3.0, 1.0, 4.0, 2.0];
                for (i, s) in slots.iter().enumerate() {
                    p.spawn((
                        Pestle { tile: t, slot: *s / 5.0 },
                        WorldAssetRoot(models.get("stamp_pestle")),
                        Transform::from_xyz(-0.6 + i as f32 * 0.3, 0.45, -0.05),
                    ));
                }
            }
            MKind::Trommel => {
                p.spawn((
                    Drum(t),
                    WorldAssetRoot(models.get("trommel_drum")),
                    Transform::from_xyz(0.0, 1.05, 0.0).with_rotation(Quat::from_rotation_x(-0.08)),
                ));
            }
            MKind::SteamShovel => {
                p.spawn((Arm { tile: t, yaw: 0.0 }, WorldAssetRoot(models.get("steam_shovel_arm")), Transform::from_xyz(0.0, 0.75, -0.2)));
            }
            MKind::Smelter => {
                p.spawn((
                    Forge(t),
                    PointLight { color: Color::srgb(1.0, 0.45, 0.12), intensity: 0.0, range: 7.0, ..default() },
                    Transform::from_xyz(0.0, 0.7, -1.3),
                ));
            }
            _ => {}
        }
    });
    let _ = fx;
    e.id()
}

fn sync_buildings(
    mut commands: Commands,
    game: Res<Game>,
    mut views: ResMut<Views>,
    models: Res<Models>,
    fx: Res<Fx>,
    mut shake: ResMut<Shake>,
    mut first: Local<bool>,
) {
    let f = &game.f;
    let stale: Vec<T2> = views
        .blds
        .iter()
        .filter(|(t, (_, k, d))| f.blds.get(*t).is_none_or(|b| b.kind != *k || b.dir != *d))
        .map(|(t, _)| *t)
        .collect();
    for t in stale {
        if let Some((e, _, _)) = views.blds.remove(&t) {
            if f.blds.contains_key(&t) {
                commands.entity(e).despawn();
            } else {
                // demolished: send it flying
                commands.entity(e).remove::<BldView>();
                fling(&mut commands, &fx, &mut shake, e, tile_pos(t));
            }
        }
    }
    for b in f.blds.values() {
        if !views.blds.contains_key(&b.tile) {
            let e = spawn_building(&mut commands, &models, &fx, b.kind, b.tile, b.dir);
            // buildings that were there when the game loaded just appear; new ones drop in
            if *first && !b.kind.is_belt() {
                commands.entity(e).insert(Pop::new(tile_pos(b.tile)));
            }
            views.blds.insert(b.tile, (e, b.kind, b.dir));
        }
    }
    *first = true;
    // alarm lamps over machines in trouble
    for b in f.blds.values() {
        let bad = b.status.bad() && !(b.kind.is_belt() && b.status == Status::Blocked) && !(b.status == Status::Starved && !b.kind.is_washer());
        let has = views.alarms.contains_key(&b.tile);
        if bad && !has {
            let e = commands
                .spawn((
                    Alarm,
                    Mesh3d(fx.sphere.clone()),
                    MeshMaterial3d(fx.alarm.clone()),
                    Transform::from_translation(tile_pos(b.tile) + Vec3::Y * 4.2).with_scale(Vec3::splat(0.35)),
                    NotShadowCaster,
                ))
                .id();
            views.alarms.insert(b.tile, e);
        } else if !bad && has {
            if let Some(e) = views.alarms.remove(&b.tile) {
                commands.entity(e).despawn();
            }
        }
    }
    let gone: Vec<T2> = views.alarms.keys().filter(|t| !f.blds.contains_key(*t)).copied().collect();
    for t in gone {
        if let Some(e) = views.alarms.remove(&t) {
            commands.entity(e).despawn();
        }
    }
}

fn item_model(k: Kind) -> &'static str {
    k.model()
}

fn sync_items(
    mut commands: Commands,
    game: Res<Game>,
    mut views: ResMut<Views>,
    models: Res<Models>,
    fx: Res<Fx>,
    mut q: Query<&mut Transform, With<ItemView>>,
    time: Res<Time>,
) {
    let mut seen: HashMap<u64, ()> = HashMap::with_capacity(views.items.len());
    for (b, it) in game.f.all_items() {
        seen.insert(it.id, ());
        let pos = item_pos(b.tile, b.dir, it.prog, it.id);
        let tag = it.load.tag;
        match views.items.get(&it.id).copied() {
            Some((e, old_tag)) => {
                if let Ok(mut t) = q.get_mut(e) {
                    t.translation = t.translation.lerp(pos, 0.6);
                }
                if old_tag != tag {
                    views.items.insert(it.id, (e, tag));
                    if tag == 1 {
                        commands.entity(e).with_children(|p| {
                            p.spawn((
                                PingMark,
                                Mesh3d(fx.sphere.clone()),
                                MeshMaterial3d(fx.gold.clone()),
                                Transform::from_xyz(0.0, 0.85, 0.0).with_scale(Vec3::splat(0.22)),
                                NotShadowCaster,
                            ));
                        });
                    } else if tag == 2 {
                        commands.entity(e).despawn_related::<Children>();
                        commands.entity(e).with_children(|p| {
                            p.spawn(WorldAssetRoot(models.get(item_model(it.load.kind))));
                        });
                    }
                }
            }
            None => {
                let s = match it.load.kind {
                    Kind::Flakes => 1.5,
                    Kind::Ingot => 1.3,
                    Kind::Quartz if it.load.rich => 1.15,
                    _ => 1.0,
                };
                let e = commands
                    .spawn((
                        ItemView(it.id),
                        Transform::from_translation(pos)
                            .with_rotation(Quat::from_rotation_y(hash(it.id as i32, 9) * 6.28))
                            .with_scale(Vec3::splat(s)),
                        Visibility::default(),
                    ))
                    .with_children(|p| {
                        p.spawn(WorldAssetRoot(models.get(item_model(it.load.kind))));
                    })
                    .id();
                views.items.insert(it.id, (e, 0));
            }
        }
    }
    let gone: Vec<u64> = views.items.keys().filter(|id| !seen.contains_key(*id)).copied().collect();
    for id in gone {
        if let Some((e, _)) = views.items.remove(&id) {
            commands.entity(e).despawn();
        }
    }
    let _ = time;
}

#[allow(clippy::type_complexity)]
fn animate(
    game: Res<Game>,
    time: Res<Time>,
    mut pestles: Query<(&mut Transform, &Pestle), (Without<Drum>, Without<Arm>, Without<Needle>, Without<Rocking>, Without<PingMark>)>,
    mut drums: Query<(&mut Transform, &Drum), (Without<Arm>, Without<Needle>, Without<Rocking>, Without<PingMark>)>,
    mut arms: Query<(&mut Transform, &mut Arm), (Without<Needle>, Without<Rocking>, Without<PingMark>)>,
    mut needles: Query<(&mut Transform, &mut Needle), (Without<Rocking>, Without<PingMark>)>,
    mut rockers: Query<(&mut Transform, &Rocking), Without<PingMark>>,
    mut forges: Query<(&mut PointLight, &Forge), Without<Flash>>,
    mut flashes: Query<(&mut PointLight, &Flash), Without<Forge>>,
    mut marks: Query<&mut Transform, With<PingMark>>,
    mut alarms: Query<&mut Transform, (With<Alarm>, Without<PingMark>, Without<Pestle>, Without<Drum>, Without<Arm>, Without<Needle>, Without<Rocking>)>,
) {
    let now = time.elapsed_secs();
    let dt = time.delta_secs();
    let f = &game.f;
    let working = |t: &T2| f.blds.get(t).is_some_and(|b| b.status == Status::Working);
    for (mut tf, p) in &mut pestles {
        let busy = f.blds.get(&p.tile).is_some_and(|b| b.status == Status::Working && b.cur.is_some_and(|l| matches!(l.kind, Kind::Quartz | Kind::Sulfide)));
        let phase = if busy { now * 1.6 } else { now * 0.25 };
        let u = (phase - p.slot).rem_euclid(1.0);
        let lift = if u < 0.75 { 0.34 * u / 0.75 } else { 0.34 * (1.0 - (u - 0.75) / 0.25).powi(3) };
        tf.translation.y = 0.45 + if busy { lift } else { lift * 0.15 };
    }
    for (mut tf, d) in &mut drums {
        let k = if working(&d.0) { 3.0 } else { 0.3 };
        tf.rotate_local_y(k * dt);
    }
    for (mut tf, mut a) in &mut arms {
        let Some(b) = f.blds.get(&a.tile) else { continue };
        let my = tile_pos(b.tile);
        let base_yaw = -(b.dir as f32) * FRAC_PI_2;
        let mut want = 0.0;
        let mut dip = 0.0;
        if let Some(cell) = b.target {
            let (cx, cz) = Mountain::cell_center(cell % CELLS, cell / CELLS);
            let world = (-(cx - my.x)).atan2(-(cz - my.z));
            if b.kick < 0.55 && b.status == Status::Working {
                want = world - base_yaw;
                dip = (b.kick / 0.55 * PI).sin() * 0.35;
            }
        }
        let mut diff = (want - a.yaw).rem_euclid(2.0 * PI);
        if diff > PI {
            diff -= 2.0 * PI;
        }
        a.yaw += diff * (dt * 6.0).min(1.0);
        tf.rotation = Quat::from_rotation_y(a.yaw) * Quat::from_rotation_x(-dip);
    }
    for (mut tf, mut n) in &mut needles {
        let kick = f.blds.get(&n.tile).map(|b| b.kick).unwrap_or(99.0);
        let target = if kick < 0.8 { 1.1 * (1.0 - kick / 0.8) } else { -0.5 + 0.05 * (now * 3.0).sin() };
        n.a += (target - n.a) * (dt * 10.0).min(1.0);
        tf.rotation = Quat::from_rotation_z(-n.a);
    }
    for (mut tf, r) in &mut rockers {
        let a = if working(&r.0) { (now * 7.0).sin() * 0.07 } else { 0.0 };
        tf.rotation = Quat::from_rotation_x(a);
    }
    for (mut l, fg) in &mut forges {
        let on = f.blds.get(&fg.0).map(|b| b.store_loose > 0.0 || b.kick < 1.0).unwrap_or(false);
        let flicker = 0.85 + 0.15 * (now * 13.0).sin() * (now * 7.3).cos();
        l.intensity = if on { 90_000.0 * flicker } else { 18_000.0 * flicker };
    }
    for (mut l, fl) in &mut flashes {
        let kick = f.blds.get(&fl.tile).map(|b| b.kick).unwrap_or(99.0);
        l.intensity = if kick < 0.6 { 120_000.0 * (1.0 - kick / 0.6) } else { 0.0 };
    }
    for mut t in &mut marks {
        t.translation.y = 0.85 + 0.1 * (now * 5.0).sin();
        t.rotate_y(dt * 3.0);
    }
    for mut t in &mut alarms {
        t.scale = Vec3::splat(0.3 + 0.08 * (now * 6.0).sin());
    }
}

pub fn burst(commands: &mut Commands, fx: &Fx, at: Vec3, n: usize, mat: usize, speed: f32, size: f32) {
    for i in 0..n {
        let a = hash(i as i32, (at.x * 97.0) as i32 + (at.z * 13.0) as i32) * 6.28 + i as f32;
        let up = 0.6 + hash(i as i32 * 7, 5 + (at.y * 10.0) as i32);
        let vel = Vec3::new(a.cos() * speed * 0.5, up * speed, a.sin() * speed * 0.5);
        let m = if mat == 99 { fx.gold.clone() } else { fx.dust[mat.min(fx.dust.len() - 1)].clone() };
        commands.spawn((
            Particle { vel, life: 0.0, max: 0.7 + up * 0.3, size, grav: 9.0 },
            Mesh3d(fx.cube.clone()),
            MeshMaterial3d(m),
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
            NotShadowCaster,
        ));
    }
}

fn sim_effects(
    mut commands: Commands,
    evs: Res<Evs>,
    game: Res<Game>,
    fx: Res<Fx>,
    models: Res<Models>,
    mut floats: ResMut<crate::ui::Floats>,
    mut shake: ResMut<Shake>,
    player: Res<crate::player::Player>,
) {
    let near = |p: Vec3| (1.0 - p.distance(player.pos) / 14.0).max(0.0);
    for e in &evs.frame {
        match e {
            Ev::Dig { cell, .. } => {
                let (x, z) = Mountain::cell_center(cell % CELLS, cell / CELLS);
                let y = ground_height(&game.m, x, z);
                let s = game.m.surface_stratum(*cell).unwrap_or(4);
                debris(&mut commands, &fx, Vec3::new(x, y + 0.25, z), 4, physics::mat(&fx, s), 5.0, 0.18);
            }
            Ev::Wash { tile, nugget } => {
                let p = tile_pos(*tile) + Vec3::Y * 1.0;
                for i in 0..5 {
                    let a = i as f32 * 1.3;
                    commands.spawn((
                        Particle { vel: Vec3::new(a.cos() * 0.8, 1.6, a.sin() * 0.8), life: 0.0, max: 0.5, size: 0.08, grav: 6.0 },
                        Mesh3d(fx.cube.clone()),
                        MeshMaterial3d(fx.splash.clone()),
                        Transform::from_translation(p),
                        NotShadowCaster,
                    ));
                }
                if *nugget {
                    floats.add(p + Vec3::Y * 1.5, "+1 specimen nugget".into(), 1);
                    burst(&mut commands, &fx, p + Vec3::Y * 0.5, 8, 99, 2.5, 0.07);
                }
            }
            Ev::Ping { tile } => {
                burst(&mut commands, &fx, tile_pos(*tile) + Vec3::Y * 1.8, 10, 99, 2.0, 0.06);
            }
            Ev::Stamp { tile } => {
                burst(&mut commands, &fx, tile_pos(*tile) + Vec3::Y * 0.6, 4, 2, 2.0, 0.09);
                shake.add(0.06 * near(tile_pos(*tile)));
            }
            Ev::Smelt { tile } => {
                burst(&mut commands, &fx, tile_pos(*tile) + Vec3::new(0.0, 1.0, 0.0), 8, 99, 2.0, 0.06);
            }
            Ev::Spill { tile, oz } => {
                let b = game.f.blds.get(tile);
                let p = b.map(|b| tile_pos(b.tile) + { let d = dvec(b.dir); Vec3::new(d.0 as f32, 0.0, d.1 as f32) * 1.1 }).unwrap_or(tile_pos(*tile));
                // the load tumbles off the end of the flume
                debris(&mut commands, &fx, p + Vec3::Y * 0.8, 10, fx.dust[0].clone(), 3.5, 0.16);
                debris(&mut commands, &fx, p + Vec3::Y * 0.8, 3, fx.gold.clone(), 3.0, 0.1);
                shake.add(0.2 * near(p));
                floats.add(p + Vec3::Y * 1.6, format!("Spilled! -{:.1} oz", oz), 2);
            }
            Ev::Ship { tile, oz, cash } => {
                let p = tile_pos(*tile);
                floats.add(p + Vec3::Y * 3.4, format!("+{}  ({})", crate::sim::money(*cash), crate::sim::oz_str(*oz)), 0);
                debris(&mut commands, &fx, p + Vec3::Y * 1.2, 14, fx.gold.clone(), 6.5, 0.09);
                shake.add(0.15 * near(p));
                let road = Vec3::new(p.x, 0.0, ROAD_Z);
                let path = vec![p + Vec3::Z * 1.2, road, Vec3::new(60.0, 0.0, ROAD_Z)];
                commands.spawn((
                    Trip { path, seg: 0, t: 0.0 },
                    WorldAssetRoot(models.get("wagon")),
                    Transform::from_translation(p),
                ));
            }
            Ev::Contract(_) => {
                // a gold fountain where the prospector stands
                debris(&mut commands, &fx, player.pos + player.forward() * 2.5 + Vec3::Y * 0.5, 40, fx.gold.clone(), 9.0, 0.11);
                shake.add(0.7);
            }
            _ => {}
        }
    }
}

fn wagons(mut commands: Commands, mut q: Query<(Entity, &mut Transform, &mut Trip)>, time: Res<Time>, game: Res<Game>) {
    let dt = time.delta_secs();
    for (e, mut tf, mut trip) in &mut q {
        if trip.seg + 1 >= trip.path.len() {
            commands.entity(e).despawn();
            continue;
        }
        let a = trip.path[trip.seg];
        let b = trip.path[trip.seg + 1];
        let len = a.distance(b).max(0.01);
        trip.t += dt * 4.5 / len;
        let p = a.lerp(b, trip.t.min(1.0));
        let dir = (b - a).normalize_or_zero();
        tf.translation = Vec3::new(p.x, ground_height(&game.m, p.x, p.z).max(0.0), p.z);
        if dir.length_squared() > 0.0 {
            // the wagon model's horse faces Bevy +Z
            tf.rotation = Quat::from_rotation_y(dir.x.atan2(dir.z));
        }
        if trip.t >= 1.0 {
            trip.t = 0.0;
            trip.seg += 1;
        }
    }
}

fn particles(mut commands: Commands, mut q: Query<(Entity, &mut Transform, &mut Particle)>, time: Res<Time>) {
    let dt = time.delta_secs();
    for (e, mut t, mut p) in &mut q {
        p.life += dt;
        if p.life >= p.max {
            commands.entity(e).despawn();
            continue;
        }
        p.vel.y -= p.grav * dt;
        let v = p.vel;
        t.translation += v * dt;
        t.scale = Vec3::splat(p.size * (1.0 - p.life / p.max).max(0.05));
    }
}

fn sounds(mut commands: Commands, evs: Res<Evs>, sfx: Res<Sfx>, args: Res<Args>, mut last: Local<HashMap<&'static str, f32>>, time: Res<Time<Real>>) {
    if args.headless() {
        return;
    }
    let now = time.elapsed_secs();
    for e in &evs.frame {
        let (name, gap) = match e {
            Ev::Dig { .. } => ("dig", 0.35),
            Ev::Wash { nugget: true, .. } => ("clink", 0.1),
            Ev::Wash { .. } => ("wash", 0.6),
            Ev::Stamp { .. } => ("stamp", 0.25),
            Ev::Ping { .. } => ("bell", 0.15),
            Ev::Smelt { .. } => ("smelt", 0.5),
            Ev::Spill { .. } => ("spill", 0.5),
            Ev::Ship { .. } => ("wagon", 0.5),
            Ev::Contract(_) => ("contract", 0.0),
            Ev::TerrainChanged => continue,
        };
        if now - last.get(name).copied().unwrap_or(-9.0) < gap {
            continue;
        }
        last.insert(name, now);
        play(&mut commands, &sfx, name);
    }
}

pub fn play(commands: &mut Commands, sfx: &Sfx, name: &str) {
    if let Some(h) = sfx.0.get(name) {
        commands.spawn((AudioPlayer::new(h.clone()), PlaybackSettings::DESPAWN));
    }
}

#[allow(dead_code)]
pub fn cell_world(cell: usize) -> Vec3 {
    let (x, z) = Mountain::cell_center(cell % CELLS, cell / CELLS);
    let _ = (CELL, WORLD_HALF);
    Vec3::new(x, 0.0, z)
}
