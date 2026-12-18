//! Mouse and keyboard: building, rotating, demolishing, assaying pinged boulders and hand panning.
//! Also the screenshot tour used to check the game without anyone at the keys.
use crate::fac::{add, dvec, tile_center, tile_at, T2};
use crate::sim::{self, mdef, MKind, Mountain, MACHINES};
use crate::ui::{Floats, UiState};
use crate::view::{dir_rot, item_pos, play, tile_pos, Views};
use crate::player::Player;
use crate::world::{ground_height, ray_ground, Fx, MainCam, Models, Sfx, Terrain, ABIGAIL};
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
            .add_systems(Update, (cursor_hit, keys, clicks, ghost, prompt, shots_mode).chain().in_set(PlaySet));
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
    /// looking at Abigail or the assay office door
    pub npc: bool,
    /// distance from the eye to the ground point looked at
    pub dist: f32,
}

/// How far the prospector can reach to build, pan, and chip boulders.
const BUILD_REACH: f32 = 18.0;
const PAN_REACH: f32 = 3.6;
const ASSAY_REACH: f32 = 7.0;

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
    player: Res<Player>,
    build: Res<Build>,
) {
    hover.ground = None;
    hover.tile = None;
    hover.item = None;
    hover.cell = None;
    hover.npc = false;
    let (camera, gt) = *cam;
    let size = window.size();
    // aim from the crosshair while looking around; from the mouse pointer while it is free
    let (ray, screen) = if player.captured {
        let r = Ray3d::new(gt.translation(), gt.forward());
        (r, size * 0.5)
    } else {
        let Some(cursor) = window.cursor_position() else { return };
        let Ok(r) = camera.viewport_to_world(gt, cursor) else { return };
        (r, cursor)
    };
    hover.screen = screen + if player.captured { Vec2::new(26.0, -66.0) } else { Vec2::ZERO };
    let eye = player.eye();
    if let Some(t) = hover.forced_tile {
        hover.tile = Some(t);
        let (x, z) = tile_center(t);
        hover.ground = Some(Vec3::new(x, game.m.height(x, z), z));
        return;
    }
    let hit = ray_ground(&game.m, ray);
    if let Some(p) = hit {
        hover.dist = p.distance(eye);
        if hover.dist <= BUILD_REACH {
            hover.ground = hit;
            hover.tile = tile_at(p.x, p.z);
            hover.cell = Mountain::cell_at(p.x, p.z).map(|(i, j)| j * sim::CELLS + i);
            // a machine's body stands up off the ground: let the aim catch it too
            if build.mode.is_none() {
                if let Some(t) = aim_building(&game, ray) {
                    hover.tile = Some(t);
                }
            }
        }
    } else if build.mode.is_none() {
        hover.tile = aim_building(&game, ray);
    }
    // Abigail and the assay office
    let to_npc = ABIGAIL + Vec3::Y * 1.1 - ray.origin;
    let tn = to_npc.dot(*ray.direction);
    if tn > 0.0 && (to_npc - *ray.direction * tn).length() < 0.6 && ABIGAIL.distance(player.pos) < 4.5 {
        hover.npc = true;
    }
    // loads on flumes, nearest the eye wins
    let max_t = hit.map(|p| p.distance(ray.origin) + 1.0).unwrap_or(500.0);
    let mut best: Option<(f32, u64)> = None;
    for (b, it) in game.f.all_items() {
        let p = item_pos(b.tile, b.dir, it.prog, it.id) + Vec3::Y * 0.2;
        if p.distance(eye) > ASSAY_REACH {
            continue;
        }
        let v = p - ray.origin;
        let t = v.dot(*ray.direction);
        if t < 0.0 || t > max_t {
            continue;
        }
        let d = (v - *ray.direction * t).length();
        let r = if it.load.tag == 1 { 0.5 } else { 0.3 };
        if d < r && best.is_none_or(|(bt, _)| t < bt) {
            best = Some((t, it.id));
        }
    }
    hover.item = best.map(|b| b.1);
}

/// The first machine the view ray passes through, as boxes standing on their tiles.
fn aim_building(game: &Game, ray: Ray3d) -> Option<T2> {
    let mut best: Option<(f32, T2)> = None;
    for (t, b) in &game.f.blds {
        let (x, z) = tile_center(*t);
        let base = ground_height(&game.m, x, z).max(0.0);
        let h = if b.kind == MKind::Flume { 1.0 } else { 3.0 };
        let min = Vec3::new(x - 0.95, base, z - 0.95);
        let max = Vec3::new(x + 0.95, base + h, z + 0.95);
        let inv = Vec3::ONE / *ray.direction;
        let t0 = (min - ray.origin) * inv;
        let t1 = (max - ray.origin) * inv;
        let tmin = t0.min(t1).max_element();
        let tmax = t0.max(t1).min_element();
        if tmax >= tmin.max(0.0) && tmin < BUILD_REACH && best.is_none_or(|(bt, _)| tmin < bt) {
            best = Some((tmin, *t));
        }
    }
    best.map(|b| b.1)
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
    hover: Res<Hover>,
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
    if keys.just_pressed(KeyCode::KeyQ) {
        select(&mut build, None);
    }
    if keys.just_pressed(KeyCode::KeyE) && hover.npc {
        ui.tech_open = true;
        select(&mut build, None);
    }
    if keys.just_pressed(KeyCode::KeyF) {
        ui.fold_letter();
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
    mut player: ResMut<Player>,
    mut shake: ResMut<crate::physics::Shake>,
) {
    build.pan_cd -= time.delta_secs();
    if args.headless() {
        return;
    }
    if !mouse.pressed(MouseButton::Left) {
        build.drag_last = None;
    }
    if !player.captured || ui.tech_open {
        return;
    }
    if mouse.just_pressed(MouseButton::Left) && (build.mode.is_some() || build.demolish) {
        player.swing = 0.35;
    }
    let g = &mut *game;
    // pan the creek gravel: a little gold, forever, slowly
    if build.mode.is_none() && !build.demolish && mouse.pressed(MouseButton::Left) && build.pan_cd <= 0.0 && hover.item.is_none() {
        if let Some(p) = hover.ground.filter(|p| p.distance(player.eye()) < PAN_REACH && in_creek(*p)) {
            build.pan_cd = 0.9;
            player.pan_anim = 0.8;
            play(&mut commands, &sfx, "swish");
            let oz = 0.01 + fastrand::f64() * 0.03;
            let cash = oz * g.econ.price() * 0.8;
            g.econ.cash += cash;
            let nugget = fastrand::f32() < 0.01;
            if nugget {
                g.econ.nuggets += 1;
            }
            let txt = if nugget { format!("+{} and a nugget!", sim::money(cash)) } else { format!("+{} of creek color", sim::money(cash)) };
            floats.add(p + Vec3::Y * 0.8, txt, if nugget { 1 } else { 0 });
            g.econ.flag("panned");
            return;
        }
    }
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
    if !mouse.pressed(MouseButton::Left) {
        return;
    }
    // assay a pinged boulder
    if let Some(id) = hover.item.filter(|_| mouse.just_pressed(MouseButton::Left)) {
        if let Some(n) = g.f.assay(id, &mut g.econ) {
            player.swing = 0.35;
            let p = g.f.all_items().find(|(_, i)| i.id == id).map(|(b, i)| item_pos(b.tile, b.dir, i.prog, i.id)).unwrap_or(Vec3::ZERO);
            floats.add(p + Vec3::Y * 1.2, format!("+{n} specimen nugget{}", if n > 1 { "s" } else { "" }), 1);
            crate::physics::debris(&mut commands, &fx, p + Vec3::Y * 0.5, 14, fx.gold.clone(), 5.5, 0.08);
            crate::physics::debris(&mut commands, &fx, p + Vec3::Y * 0.5, 6, fx.dust[2].clone(), 4.5, 0.12);
            shake.add(0.3);
            play(&mut commands, &sfx, "clink");
            g.econ.flag("assayed");
            return;
        }
    }
    // pan by hand at the foot of the mound
    if g.f.blds.contains_key(&tile) || build.pan_cd > 0.0 {
        return;
    }
    if let (Some(cell), Some(p)) = (hover.cell, hover.ground.filter(|p| p.distance(player.eye()) < PAN_REACH)) {
        match g.m.surface_stratum(cell) {
            Some(s) if s <= 1 => {
                build.pan_cd = 0.55;
                player.pan_anim = 0.5;
                play(&mut commands, &sfx, "swish");
                let dug = g.m.dig_cell(cell, 0.05, 1);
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
                    crate::physics::debris(&mut commands, &fx, p + Vec3::Y * 0.3, 5, crate::physics::mat(&fx, s), 3.8, 0.13);
                    if nugget {
                        play(&mut commands, &sfx, "clink");
                    }
                    terrain.dirty = true;
                    g.econ.flag("panned");
                }
            }
            Some(_) => {
                if mouse.just_pressed(MouseButton::Left) {
                    ui.toast("Too hard to pan here: that's rock".into());
                }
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

pub fn in_creek(p: Vec3) -> bool {
    (p.z - (crate::fac::CREEK_Z + 2.5)).abs() < 2.3 && p.y < -0.05
}

/// The line under the crosshair that says what a click or E will do.
fn prompt(hover: Res<Hover>, build: Res<Build>, game: Res<Game>, player: Res<Player>, mut ui: ResMut<UiState>) {
    let g = &*game;
    let s: String = if !player.captured || ui.tech_open {
        String::new()
    } else if hover.npc {
        "[E] Talk to Abigail: open the ledger".into()
    } else if build.demolish {
        match hover.tile.and_then(|t| g.f.blds.get(&t)) {
            Some(b) => format!("[Click] Pull down the {} (half refund)", mdef(b.kind).name),
            None => "Look at a machine to pull it down   [Q] put the mallet away".into(),
        }
    } else if let Some(k) = build.mode {
        let d = mdef(k);
        match hover.tile {
            Some(t) => match g.f.can_place(&g.m, k, t) {
                Ok(()) if g.econ.cash >= d.cost => format!(
                    "[Click] Build {} ({})   [R] turn{}   [Q] put away",
                    d.name,
                    sim::money(d.cost),
                    if k == MKind::Flume { "   hold and sweep to lay a line" } else { "" }
                ),
                Ok(()) => format!("{} costs {}", d.name, sim::money(d.cost)),
                Err(why) => why.to_string(),
            },
            None => format!("Look at the ground nearby to place the {}", d.name),
        }
    } else if let Some(id) = hover.item {
        match g.f.all_items().find(|(_, i)| i.id == id) {
            Some((_, it)) if it.load.tag == 1 => "[Click] Chip a specimen nugget from the rich boulder".into(),
            _ => String::new(),
        }
    } else if let Some(p) = hover.ground.filter(|p| p.distance(player.eye()) < PAN_REACH) {
        if in_creek(p) {
            "[Hold click] Pan the creek gravel".into()
        } else {
            match hover.cell.and_then(|c| g.m.surface_stratum(c)) {
                Some(st) if st <= 1 && !hover.tile.is_some_and(|t| g.f.blds.contains_key(&t)) => "[Hold click] Pan the mound dirt for gold".into(),
                Some(_) if !hover.tile.is_some_and(|t| g.f.blds.contains_key(&t)) => "Too hard to pan: that's rock".into(),
                _ => String::new(),
            }
        }
    } else {
        String::new()
    };
    ui.prompt = s;
}

/// Screenshot tour: stand the prospector in a few spots and save a picture at each.
#[allow(clippy::too_many_arguments)]
fn shots_mode(
    mut commands: Commands,
    args: Res<Args>,
    mut step: Local<usize>,
    mut posed: Local<Option<usize>>,
    mut t: Local<f32>,
    time: Res<Time<Real>>,
    mut player: ResMut<Player>,
    mut ui: ResMut<UiState>,
    mut build: ResMut<Build>,
    mut hover: ResMut<Hover>,
    mut exit: MessageWriter<AppExit>,
    game: Res<Game>,
) {
    let Some(dir) = args.shots.clone() else { return };
    *t += time.delta_secs();
    let late = args.warp_min > 0.0;
    // x, z, yaw, pitch, third person, name, ledger open, build mode, aim tile, panning
    type Pose<'a> = (f32, f32, f32, f32, bool, &'a str, bool, Option<MKind>, Option<T2>, bool);
    let poses: Vec<Pose> = if late {
        vec![
            (1.0, -3.0, 3.1, -0.38, false, "late_01_mound_top", false, None, None, false),
            (-4.0, 16.0, -1.25, -0.22, false, "late_02_line", false, None, None, false),
            (-12.0, 22.0, -1.9, -0.12, false, "late_03_works", false, None, None, false),
            (-6.0, 19.5, -1.2, -0.3, true, "late_04_third_person", false, None, None, false),
            (-17.0, 9.0, 2.6, -0.08, false, "late_05_ledger", true, None, None, false),
            (8.0, 24.5, 1.9, -0.15, false, "late_06_depot_road", false, None, None, false),
            (1.0, -1.5, 3.1, -0.42, true, "late_07_overview", false, None, None, false),
        ]
    } else {
        vec![
            (-15.5, 9.5, -0.69, -0.08, false, "start_01_arrival", false, None, None, false),
            (-16.6, 9.0, 2.5, -0.1, false, "start_02_abigail", false, None, None, false),
            (0.0, 11.5, 0.0, -0.45, false, "start_03_place_crew", false, Some(MKind::DigCrew), Some((16, 19)), false),
            (-3.0, 4.5, -0.58, -0.5, false, "start_04_panning", false, None, None, true),
            (-8.0, 14.0, -0.5, -0.18, true, "start_05_third_person", false, None, None, false),
        ]
    };
    if *step >= poses.len() {
        if *t > 5.0 {
            println!("SHOTS DONE shipped={} cash={} blds={}", sim::oz_str(game.econ.shipped_oz), sim::money(game.econ.cash), game.f.blds.len());
            exit.write(AppExit::Success);
        }
        return;
    }
    let (x, z, yaw, pitch, third, name, tech, mode, aim, pan) = poses[*step];
    if *posed != Some(*step) {
        // slow software renders can skip far past any time window, so pose once per step
        player.teleport(&game, x, z, yaw, pitch);
        *posed = Some(*step);
        *t = 0.0;
    }
    player.third = third;
    player.pan_anim = if pan { 0.4 } else { 0.0 };
    ui.tech_open = tech;
    build.mode = mode;
    hover.forced_tile = aim;
    let wait = if *step == 0 { 14.0 } else { 4.0 };
    if *t >= wait {
        let path = dir.join(format!("{name}.png"));
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        *t = 0.0;
        *step += 1;
    }
}
