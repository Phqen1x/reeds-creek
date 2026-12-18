//! Mouse and keyboard: building, rotating, demolishing, assaying pinged boulders and hand panning.
//! Also the screenshot tour used to check the game without anyone at the keys.
use crate::fac::{add, dvec, tile_center, tile_at, T2};
use crate::sim::{self, mdef, MKind, Mountain, MACHINES};
use crate::ui::{Floats, UiState};
use crate::view::{dir_rot, item_pos, play, tile_pos, Views};
use crate::world::{ground_height, ray_ground, CamRig, Fx, MainCam, Models, Sfx, Terrain};
use crate::{Args, Game};
use bevy::{
    light::NotShadowCaster,
    prelude::*,
    render::view::screenshot::{save_to_disk, Screenshot},
    world_serialization::WorldAssetRoot,
};

pub struct PlayPlugin;
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlaySet;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Build>()
            .init_resource::<Hover>()
            .add_systems(Startup, spawn_ghost)
            .add_systems(Update, (cursor_hit, keys, clicks, ghost, shots_mode).chain().after(crate::world::camera_control).in_set(PlaySet));
    }
}

#[derive(Resource, Default)]
pub struct Build {
    pub mode: Option<MKind>,
    pub dir: u8,
    pub demolish: bool,
    drag_last: Option<T2>,
    pan_cd: f32,
}

#[derive(Resource, Default)]
pub struct Hover {
    pub ground: Option<Vec3>,
    pub tile: Option<T2>,
    pub item: Option<u64>,
    pub cell: Option<usize>,
    pub forced_tile: Option<T2>,
    pub screen: Vec2,
}

#[derive(Component)]
struct Ghost;
#[derive(Component)]
struct GhostPad;
#[derive(Component)]
struct GhostModel;
#[derive(Component)]
struct GhostArrow;

fn spawn_ghost(mut commands: Commands, fx: Res<Fx>, models: Res<Models>) {
    commands
        .spawn((Ghost, Transform::default(), Visibility::Hidden))
        .with_children(|p| {
            p.spawn((GhostPad, Mesh3d(fx.cube.clone()), MeshMaterial3d(fx.ghost_ok.clone()), Transform::from_xyz(0.0, 0.03, 0.0).with_scale(Vec3::new(1.92, 0.04, 1.92)), NotShadowCaster));
            p.spawn((GhostArrow, WorldAssetRoot(models.get("arrow")), Transform::from_xyz(0.0, 0.12, -1.45).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))));
        });
}

fn cursor_hit(
    window: Single<&Window>,
    cam: Single<(&Camera, &GlobalTransform), With<MainCam>>,
    game: Res<Game>,
    mut hover: ResMut<Hover>,
    args: Res<Args>,
) {
    hover.ground = None;
    hover.tile = None;
    hover.item = None;
    hover.cell = None;
    if args.headless() {
        hover.tile = hover.forced_tile;
        if let Some(t) = hover.tile {
            let (x, z) = tile_center(t);
            if let Ok(p) = cam.0.world_to_viewport(cam.1, Vec3::new(x, game.m.height(x, z), z)) {
                hover.screen = p;
            }
        }
        return;
    }
    let Some(cursor) = window.cursor_position() else { return };
    hover.screen = cursor;
    let (camera, gt) = *cam;
    let Ok(ray) = camera.viewport_to_world(gt, cursor) else { return };
    let hit = ray_ground(&game.m, ray);
    hover.ground = hit;
    if let Some(p) = hit {
        hover.tile = tile_at(p.x, p.z);
        hover.cell = Mountain::cell_at(p.x, p.z).map(|(i, j)| j * sim::CELLS + i);
    }
    // loads on flumes, nearest the eye wins
    let max_t = hit.map(|p| p.distance(ray.origin) + 1.0).unwrap_or(500.0);
    let mut best: Option<(f32, u64)> = None;
    for (b, it) in game.f.all_items() {
        let p = item_pos(b.tile, b.dir, it.prog, it.id) + Vec3::Y * 0.2;
        let v = p - ray.origin;
        let t = v.dot(*ray.direction);
        if t < 0.0 || t > max_t {
            continue;
        }
        let d = (v - *ray.direction * t).length();
        let r = if it.load.tag == 1 { 0.75 } else { 0.4 };
        if d < r && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, it.id));
        }
    }
    hover.item = best.map(|b| b.1);
}

fn select(build: &mut Build, k: Option<MKind>) {
    build.mode = k;
    build.demolish = false;
    build.drag_last = None;
}

#[allow(clippy::too_many_arguments)]
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut build: ResMut<Build>,
    mut ui: ResMut<UiState>,
    game: Res<Game>,
    args: Res<Args>,
    mut commands: Commands,
    sfx: Res<Sfx>,
) {
    if args.headless() {
        return;
    }
    let codes = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
        KeyCode::Minus,
    ];
    for (i, c) in codes.iter().enumerate() {
        if keys.just_pressed(*c) {
            let k = MACHINES[i].kind;
            if game.econ.machine_ok(k) {
                let next = if build.mode == Some(k) { None } else { Some(k) };
                select(&mut build, next);
                ui.tech_open = false;
            } else {
                play(&mut commands, &sfx, "deny");
                ui.toast(format!("Research {} first (T)", sim::tdef(mdef(k).needs.unwrap()).name));
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyR) {
        build.dir = (build.dir + 1) % 4;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        let d = !build.demolish;
        select(&mut build, None);
        build.demolish = d;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        ui.tech_open = !ui.tech_open;
        select(&mut build, None);
    }
    if keys.just_pressed(KeyCode::Escape) {
        if build.mode.is_some() || build.demolish {
            select(&mut build, None);
        } else {
            ui.tech_open = false;
        }
    }
    if mouse.just_pressed(MouseButton::Right) && (build.mode.is_some() || build.demolish) {
        select(&mut build, None);
    }
    ui.right_cancels = build.mode.is_some() || build.demolish;
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    mut build: ResMut<Build>,
    hover: Res<Hover>,
    mut game: ResMut<Game>,
    mut ui: ResMut<UiState>,
    mut floats: ResMut<Floats>,
    mut terrain: ResMut<Terrain>,
    mut commands: Commands,
    sfx: Res<Sfx>,
    fx: Res<Fx>,
    time: Res<Time<Real>>,
    args: Res<Args>,
) {
    build.pan_cd -= time.delta_secs();
    if args.headless() {
        return;
    }
    if !mouse.pressed(MouseButton::Left) {
        build.drag_last = None;
    }
    if ui.pointer_over_ui {
        return;
    }
    let g = &mut *game;
    let Some(tile) = hover.tile else { return };
    // demolish
    if build.demolish {
        if mouse.just_pressed(MouseButton::Left) {
            if let Some(b) = g.f.remove(tile) {
                let refund = mdef(b.kind).cost * 0.5;
                g.econ.cash += refund + b.store_ingot * g.econ.price() + b.store_loose * g.econ.price() * 0.8;
                floats.add(tile_pos(tile) + Vec3::Y * 2.0, format!("+{} refund", sim::money(refund)), 0);
                play(&mut commands, &sfx, "place");
            }
        }
        return;
    }
    // building
    if let Some(k) = build.mode {
        let place_here = |g: &mut Game, t: T2, dir: u8, ui: &mut UiState, floats: &mut Floats, commands: &mut Commands| -> bool {
            let cost = mdef(k).cost;
            if let Err(why) = g.f.can_place(&g.m, k, t) {
                ui.toast(why.into());
                play(commands, &sfx, "deny");
                return false;
            }
            if g.econ.cash < cost {
                floats.add(tile_pos(t) + Vec3::Y * 1.5, format!("Need {}", sim::money(cost)), 2);
                play(commands, &sfx, "deny");
                return false;
            }
            g.econ.cash -= cost;
            g.f.place(k, t, dir);
            play(commands, &sfx, "place");
            true
        };
        if mouse.just_pressed(MouseButton::Left) {
            if place_here(g, tile, build.dir, &mut ui, &mut floats, &mut commands) || g.f.blds.get(&tile).is_some_and(|b| b.kind == k) {
                build.drag_last = Some(tile);
            }
        } else if mouse.pressed(MouseButton::Left) && k == MKind::Flume {
            // drag to lay a line of flumes that follows the cursor
            if let Some(last) = build.drag_last {
                if last != tile {
                    let d = (tile.0 - last.0, tile.1 - last.1);
                    if d.0.abs() + d.1.abs() == 1 {
                        let dir = (0..4u8).find(|&i| dvec(i) == d).unwrap();
                        if let Some(b) = g.f.blds.get_mut(&last) {
                            if b.kind == MKind::Flume {
                                b.dir = dir;
                            }
                        }
                        build.dir = dir;
                        if g.f.blds.get(&tile).is_none() {
                            place_here(g, tile, dir, &mut ui, &mut floats, &mut commands);
                        }
                        build.drag_last = Some(tile);
                    } else {
                        build.drag_last = None;
                    }
                }
            }
        }
        return;
    }
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    // assay a pinged boulder
    if let Some(id) = hover.item {
        if let Some(n) = g.f.assay(id, &mut g.econ) {
            let p = g.f.all_items().find(|(_, i)| i.id == id).map(|(b, i)| item_pos(b.tile, b.dir, i.prog, i.id)).unwrap_or(Vec3::ZERO);
            floats.add(p + Vec3::Y * 1.2, format!("+{n} specimen nugget{}", if n > 1 { "s" } else { "" }), 1);
            crate::view::burst(&mut commands, &fx, p + Vec3::Y * 0.5, 12, 99, 3.0, 0.07);
            play(&mut commands, &sfx, "clink");
            g.econ.flag("assayed");
            return;
        }
    }
    // pan by hand at the foot of the mound
    if g.f.blds.contains_key(&tile) || build.pan_cd > 0.0 {
        return;
    }
    if let (Some(cell), Some(p)) = (hover.cell, hover.ground) {
        match g.m.surface_stratum(cell) {
            Some(s) if s <= 1 => {
                build.pan_cd = 0.12;
                let dug = g.m.dig_cell(cell, 0.03, 1);
                if let Some(l) = sim::load_from(&g.m, dug, 0.5) {
                    let oz = l.oz * 0.45;
                    let cash = oz * g.econ.price() * 0.8;
                    g.econ.cash += cash;
                    g.econ.lost_oz += l.oz - oz;
                    let nugget = fastrand::f32() < 0.04;
                    if nugget {
                        g.econ.nuggets += 1;
                    }
                    let txt = if nugget { format!("+{} and a nugget!", sim::money(cash.max(1.0))) } else { format!("+{}", sim::money(cash.max(1.0))) };
                    floats.add(p + Vec3::Y * 0.8, txt, if nugget { 1 } else { 0 });
                    crate::view::burst(&mut commands, &fx, p + Vec3::Y * 0.2, 5, s, 2.5, 0.1);
                    play(&mut commands, &sfx, if nugget { "clink" } else { "dig" });
                    terrain.dirty = true;
                    g.econ.flag("panned");
                }
            }
            Some(_) => {
                ui.toast("Too hard to pan here: that's rock".into());
            }
            None => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ghost(
    mut commands: Commands,
    build: Res<Build>,
    hover: Res<Hover>,
    game: Res<Game>,
    ui: Res<UiState>,
    models: Res<Models>,
    fx: Res<Fx>,
    mut root: Single<(Entity, &mut Transform, &mut Visibility), With<Ghost>>,
    mut pad: Single<(&mut MeshMaterial3d<StandardMaterial>, &mut Transform), (With<GhostPad>, Without<Ghost>)>,
    mut arrow: Single<&mut Visibility, (With<GhostArrow>, Without<Ghost>)>,
    model: Query<Entity, With<GhostModel>>,
    mut shown: Local<Option<MKind>>,
    views: Res<Views>,
) {
    let (root_e, ref mut tf, ref mut vis) = *root;
    let active = build.mode.is_some() || build.demolish;
    let Some(tile) = hover.tile.filter(|_| active && !ui.pointer_over_ui) else {
        **vis = Visibility::Hidden;
        return;
    };
    **vis = Visibility::Inherited;
    let (x, z) = tile_center(tile);
    let y = ground_height(&game.m, x, z).max(0.0);
    tf.translation = Vec3::new(x, y, z);
    tf.rotation = dir_rot(build.dir);
    let ok = match build.mode {
        Some(k) => game.f.can_place(&game.m, k, tile).is_ok() && game.econ.cash >= mdef(k).cost,
        None => game.f.blds.contains_key(&tile),
    };
    pad.0 .0 = if ok && build.mode.is_some() { fx.ghost_ok.clone() } else { fx.ghost_bad.clone() };
    pad.1.scale = if build.demolish { Vec3::new(2.05, 4.0, 2.05) } else { Vec3::new(1.92, 0.04, 1.92) };
    **arrow = if build.mode.is_some() { Visibility::Inherited } else { Visibility::Hidden };
    if *shown != build.mode {
        for e in &model {
            commands.entity(e).despawn();
        }
        if let Some(k) = build.mode {
            commands.entity(root_e).with_children(|p| {
                p.spawn((GhostModel, WorldAssetRoot(models.get(mdef(k).model)), Transform::default()));
            });
        }
        *shown = build.mode;
    }
    let _ = (views, add);
}

/// Screenshot tour: move the camera through a few poses and save a picture at each.
#[allow(clippy::too_many_arguments)]
fn shots_mode(
    mut commands: Commands,
    args: Res<Args>,
    mut step: Local<usize>,
    mut t: Local<f32>,
    time: Res<Time<Real>>,
    mut rig: Single<&mut CamRig>,
    mut ui: ResMut<UiState>,
    mut build: ResMut<Build>,
    mut hover: ResMut<Hover>,
    mut exit: MessageWriter<AppExit>,
    game: Res<Game>,
) {
    let Some(dir) = args.shots.clone() else { return };
    *t += time.delta_secs();
    let late = args.warp_min > 0.0;
    // focus, yaw, pitch, dist, name, tech panel, build mode
    let poses: Vec<(Vec3, f32, f32, f32, &str, bool, Option<MKind>)> = if late {
        vec![
            (Vec3::new(0.0, 0.0, -2.0), 0.35, 0.78, 62.0, "late_01_overview", false, None),
            (Vec3::new(16.0 * 2.0 - 31.0, 0.0, 12.0), 0.7, 0.55, 15.0, "late_02_line", false, None),
            (Vec3::new(1.0, 1.0, 2.0), -0.5, 0.62, 24.0, "late_03_pit", false, None),
            (Vec3::new(1.0, 0.0, 14.0), 0.2, 0.7, 30.0, "late_04_research", true, None),
            (Vec3::new(1.0, 0.0, 16.0), -1.1, 0.42, 13.0, "late_05_depot", false, None),
            (Vec3::new(1.0, 0.0, 8.0), 2.6, 0.5, 22.0, "late_06_reverse", false, None),
        ]
    } else {
        vec![
            (Vec3::new(1.0, 0.0, 6.0), 0.0, 0.78, 40.0, "start_01_claim", false, None),
            (Vec3::new(1.0, 0.0, 12.0), 0.5, 0.65, 18.0, "start_02_build", false, Some(MKind::DigCrew)),
            (Vec3::new(-20.0, 0.0, 16.0), -0.6, 0.45, 18.0, "start_03_cabin_creek", false, None),
        ]
    };
    if *step >= poses.len() {
        if *t > 5.0 {
            println!("SHOTS DONE shipped={} cash={} blds={}", sim::oz_str(game.econ.shipped_oz), sim::money(game.econ.cash), game.f.blds.len());
            exit.write(AppExit::Success);
        }
        return;
    }
    let (focus, yaw, pitch, dist, name, tech, mode) = poses[*step];
    rig.focus = focus;
    rig.yaw = yaw;
    rig.pitch = pitch;
    rig.dist = dist;
    ui.tech_open = tech;
    build.mode = mode;
    hover.forced_tile = mode.map(|_| (16, 19));
    let wait = if *step == 0 { 14.0 } else { 4.0 };
    if *t >= wait {
        let path = dir.join(format!("{name}.png"));
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        *t = 0.0;
        *step += 1;
    }
}
