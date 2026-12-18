//! The prospector: walking the claim in first person (or over the shoulder with V),
//! mouse look, collisions with the land, machines and scenery, and the hands you see in view.
use crate::fac::{tile_center, CABIN, CREEK_Z};
use crate::play::Build;
use crate::sim::MKind;
use crate::ui::UiState;
use crate::view::play;
use crate::world::{ground_height, MainCam, Models, Obstacles, Sfx};
use crate::{Args, Game};
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    light::NotShadowCaster,
    prelude::*,
    window::{CursorGrabMode, CursorOptions},
    world_serialization::WorldAssetRoot,
};

pub const EYE: f32 = 1.66;
const RADIUS: f32 = 0.3;
const STEP_UP: f32 = 0.5;
const BOUND: f32 = 46.0;

pub struct PlayerPlugin;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Player::start())
            .add_systems(PostStartup, spawn_body)
            .add_systems(Update, (cursor_capture, walk, body, hands, hands_no_shadow).chain().before(crate::play::PlaySet));
    }
}

#[derive(Resource)]
pub struct Player {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    vy: f32,
    grounded: bool,
    pub third: bool,
    pub cam_dist: f32,
    /// the cursor is locked for mouse look; false while menus are open
    pub captured: bool,
    /// player pressed Tab or Esc to get the mouse back
    pub free: bool,
    phase: f32,
    speed: f32,
    /// counts down while the gold pan is being swirled
    pub pan_anim: f32,
    /// counts down after a hammer blow
    pub swing: f32,
}

impl Player {
    fn start() -> Self {
        Player {
            pos: Vec3::new(-15.5, 0.0, 9.5),
            yaw: -0.69,
            pitch: -0.08,
            vy: 0.0,
            grounded: true,
            third: false,
            cam_dist: 4.0,
            captured: false,
            free: false,
            phase: 0.0,
            speed: 0.0,
            pan_anim: 0.0,
            swing: 0.0,
        }
    }
    pub fn forward(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.pos + Vec3::Y * EYE
    }
    /// Put the player at a spot, standing on the ground there (used by the screenshot tour and H).
    pub fn teleport(&mut self, game: &Game, x: f32, z: f32, yaw: f32, pitch: f32) {
        self.pos = Vec3::new(x, support(game, &Obstacles::default(), Vec2::new(x, z), 99.0), z);
        self.yaw = yaw;
        self.pitch = pitch;
        self.vy = 0.0;
    }
    pub fn view_dir(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), -self.yaw.cos() * self.pitch.cos())
    }
}

#[derive(Component)]
pub struct Npc;
#[derive(Component)]
struct Body;
#[derive(Component)]
struct Limb {
    side: f32,
    leg: bool,
}
#[derive(Component)]
struct Hands;
#[derive(Component)]
struct HandModel(u8);

fn spawn_body(mut commands: Commands, models: Res<Models>, cam: Single<Entity, With<MainCam>>) {
    commands
        .spawn((Body, Transform::default(), Visibility::Hidden))
        .with_children(|p| {
            p.spawn((WorldAssetRoot(models.get("prospector_torso")), Transform::from_xyz(0.0, 0.88, 0.0)));
            for side in [-1.0f32, 1.0] {
                p.spawn((Limb { side, leg: true }, WorldAssetRoot(models.get("prospector_leg")), Transform::from_xyz(side * 0.09, 0.88, 0.0)));
                p.spawn((Limb { side, leg: false }, WorldAssetRoot(models.get("prospector_arm")), Transform::from_xyz(side * 0.22, 1.42, 0.0)));
            }
        });
    // what you see in your own hands, attached to the camera
    commands.entity(*cam).with_children(|c| {
        c.spawn((Hands, Transform::default(), Visibility::Inherited)).with_children(|h| {
            h.spawn((HandModel(0), WorldAssetRoot(models.get("fp_pan")), Transform::from_xyz(0.0, -0.32, -0.55), Visibility::Hidden));
            h.spawn((HandModel(1), WorldAssetRoot(models.get("fp_hammer")), Transform::from_xyz(0.26, -0.3, -0.5), Visibility::Hidden));
        });
    });
}

/// Height the player stands at in column p: the ground, or the top of a flume or platform
/// they are already level with.
fn support(game: &Game, obs: &Obstacles, p: Vec2, feet: f32) -> f32 {
    let mut h = ground_height(&game.m, p.x, p.y);
    if let Some(t) = crate::fac::tile_at(p.x, p.y) {
        if let Some(b) = game.f.blds.get(&t) {
            let top = bld_top(b.kind);
            let (cx, cz) = tile_center(t);
            let half = bld_half(b.kind);
            if (p.x - cx).abs() < half && (p.y - cz).abs() < half && feet >= top - STEP_UP - 0.05 {
                h = h.max(ground_height(&game.m, cx, cz).max(0.0) + top);
            }
        }
    }
    for (a, b, top) in &obs.boxes {
        if p.x > a.x && p.x < b.x && p.y > a.y && p.y < b.y && feet >= top - STEP_UP {
            h = h.max(*top);
        }
    }
    h
}

fn bld_top(k: MKind) -> f32 {
    match k {
        MKind::Flume => 0.82,
        MKind::Depot | MKind::Rocker | MKind::AmalgamTable => 1.15,
        _ => 4.5,
    }
}

fn bld_half(k: MKind) -> f32 {
    match k {
        MKind::Flume => 0.5,
        _ => 0.92,
    }
}

/// Is a body at column p with feet at `feet` stuck inside something?
fn blocked(game: &Game, obs: &Obstacles, p: Vec2, feet: f32) -> bool {
    if p.x.abs() > BOUND || p.y.abs() > BOUND {
        return true;
    }
    for (c, r) in &obs.circles {
        if c.distance(p) < r + RADIUS {
            return true;
        }
    }
    for (a, b, top) in &obs.boxes {
        if feet < top - STEP_UP && p.x > a.x - RADIUS && p.x < b.x + RADIUS && p.y > a.y - RADIUS && p.y < b.y + RADIUS {
            return true;
        }
    }
    // machines on the tiles around
    if let Some((ti, tj)) = crate::fac::tile_at(p.x, p.y) {
        for dj in -1..=1 {
            for di in -1..=1 {
                let t = (ti + di, tj + dj);
                let Some(b) = game.f.blds.get(&t) else { continue };
                let (cx, cz) = tile_center(t);
                let base = ground_height(&game.m, cx, cz).max(0.0);
                let half = bld_half(b.kind) + RADIUS;
                if feet < base + bld_top(b.kind) - STEP_UP && (p.x - cx).abs() < half && (p.y - cz).abs() < half {
                    return true;
                }
            }
        }
    }
    // a wall of earth too tall to step up
    ground_height(&game.m, p.x, p.y) > feet + STEP_UP
}

fn cursor_capture(
    mut player: ResMut<Player>,
    mut cursor: Single<&mut CursorOptions>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut ui: ResMut<UiState>,
    mut build: ResMut<Build>,
    args: Res<Args>,
    window: Single<&Window>,
) {
    if args.headless() {
        player.captured = true;
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        if ui.tech_open {
            ui.tech_open = false;
        } else if build.mode.is_some() || build.demolish {
            build.mode = None;
            build.demolish = false;
        } else {
            player.free = !player.free;
        }
    }
    if keys.just_pressed(KeyCode::Tab) {
        player.free = !player.free;
    }
    // clicking the world takes the mouse back for looking around
    if player.free && !ui.tech_open && mouse.just_pressed(MouseButton::Left) && !ui.pointer_over_ui {
        player.free = false;
    }
    let want = !player.free && !ui.tech_open && window.focused;
    if want != player.captured {
        player.captured = want;
        cursor.grab_mode = if want { CursorGrabMode::Locked } else { CursorGrabMode::None };
        cursor.visible = !want;
    }
}

#[allow(clippy::too_many_arguments)]
fn walk(
    mut player: ResMut<Player>,
    game: Res<Game>,
    obs: Res<Obstacles>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time<Real>>,
    args: Res<Args>,
    mut cam: Single<&mut Transform, With<MainCam>>,
    mut commands: Commands,
    sfx: Res<Sfx>,
    ui: Res<UiState>,
) {
    let dt = time.delta_secs().min(0.05);
    let p = &mut *player;
    if !args.headless() {
        if p.captured {
            p.yaw -= motion.delta.x * 0.0024;
            p.pitch = (p.pitch - motion.delta.y * 0.0024).clamp(-1.45, 1.45);
        }
        if keys.just_pressed(KeyCode::KeyV) {
            p.third = !p.third;
        }
        if p.third && !ui.tech_open {
            let s = match scroll.unit {
                MouseScrollUnit::Line => scroll.delta.y,
                MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
            };
            p.cam_dist = (p.cam_dist * (1.0 - s * 0.1)).clamp(2.0, 12.0);
        }
        if keys.just_pressed(KeyCode::KeyH) {
            let (x, z) = (CABIN.0 + 2.0, CABIN.1 - 3.0);
            p.teleport(&game, x, z, -0.69, -0.08);
            p.pos.y = support(&game, &obs, Vec2::new(x, z), 99.0);
        }
        let fwd = p.forward();
        let right = Vec3::new(-fwd.z, 0.0, fwd.x);
        let mut mv = Vec3::ZERO;
        if !ui.tech_open {
            if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
                mv += fwd;
            }
            if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
                mv -= fwd;
            }
            if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
                mv += right;
            }
            if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
                mv -= right;
            }
        }
        let wading = (p.pos.z - (CREEK_Z + 2.5)).abs() < 2.2 && p.pos.y < -0.1;
        let mut speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) { 8.5 } else { 4.6 };
        if wading {
            speed *= 0.5;
        }
        if p.pan_anim > 0.0 {
            speed *= 0.3;
        }
        let step = mv.normalize_or_zero() * speed * dt;
        // move each axis on its own so the player slides along walls
        let mut moved = 0.0;
        for axis in [Vec3::X, Vec3::Z] {
            let d = step.dot(axis);
            if d == 0.0 {
                continue;
            }
            let np = p.pos + axis * d;
            if !blocked(&game, &obs, np.xz(), p.pos.y) {
                p.pos = np;
                moved += d.abs();
            }
        }
        // gravity, jumping and stepping up
        let floor = support(&game, &obs, p.pos.xz(), p.pos.y);
        if p.grounded && keys.just_pressed(KeyCode::Space) && !ui.tech_open {
            p.vy = 6.2;
            p.grounded = false;
        }
        p.vy -= 18.0 * dt;
        p.pos.y += p.vy * dt;
        if p.pos.y <= floor {
            if !p.grounded && p.vy < -6.0 {
                play(&mut commands, &sfx, "step");
            }
            p.pos.y = floor;
            p.vy = 0.0;
            p.grounded = true;
        } else if p.pos.y > floor + 0.08 {
            p.grounded = false;
        } else if p.vy <= 0.0 {
            // walking downhill: stick to the ground
            p.pos.y = floor;
            p.vy = 0.0;
            p.grounded = true;
        }
        p.speed = if dt > 0.0 { moved / dt } else { 0.0 };
        if p.grounded && moved > 0.0 {
            let before = p.phase;
            p.phase += moved * 2.0;
            if (before / std::f32::consts::PI).floor() != (p.phase / std::f32::consts::PI).floor() {
                play(&mut commands, &sfx, if wading { "wash" } else { "step" });
            }
        } else {
            p.phase *= 0.9;
        }
    }
    p.pan_anim = (p.pan_anim - dt).max(0.0);
    p.swing = (p.swing - dt).max(0.0);
    // the camera
    let bob = if p.third { 0.0 } else { (p.phase * 2.0).sin().abs() * 0.035 * (p.speed / 4.6).min(1.0) };
    let eye = p.eye() + Vec3::Y * bob;
    let look = p.view_dir();
    let tf = &mut **cam;
    if p.third {
        let shoulder = eye + Vec3::new(-p.forward().z, 0.0, p.forward().x) * 0.45;
        let mut c = shoulder - look * p.cam_dist;
        // keep the camera out of the ground
        let g = ground_height(&game.m, c.x, c.z) + 0.4;
        if c.y < g {
            c.y = g;
        }
        *tf = Transform::from_translation(c).looking_to(look, Vec3::Y);
    } else {
        *tf = Transform::from_translation(eye).looking_to(look, Vec3::Y);
    }
}

fn body(
    player: Res<Player>,
    mut root: Single<(&mut Transform, &mut Visibility), With<Body>>,
    mut limbs: Query<(&Limb, &mut Transform), Without<Body>>,
    time: Res<Time<Real>>,
) {
    let (ref mut tf, ref mut vis) = *root;
    **vis = if player.third { Visibility::Inherited } else { Visibility::Hidden };
    tf.translation = player.pos;
    tf.rotation = Quat::from_rotation_y(player.yaw);
    let amp = (player.speed / 4.6).min(1.6) * 0.55;
    let s = (player.phase * 1.0).sin();
    for (l, mut t) in &mut limbs {
        let mut a = s * amp * l.side * if l.leg { 1.0 } else { -0.8 };
        if !l.leg && l.side > 0.0 && player.swing > 0.0 {
            a = -1.6 + (0.35 - player.swing) * 6.0;
        }
        if !l.leg && player.pan_anim > 0.0 {
            a = -1.1 + (time.elapsed_secs() * 9.0).sin() * 0.1;
        }
        t.rotation = Quat::from_rotation_x(a);
    }
}

fn hands(
    player: Res<Player>,
    build: Res<Build>,
    mut q: Query<(&HandModel, &mut Transform, &mut Visibility)>,
    time: Res<Time<Real>>,
) {
    let tool = if build.mode.is_some() || build.demolish { 1 } else { 0 };
    let t = time.elapsed_secs();
    let walk = (player.speed / 4.6).min(1.5);
    for (h, mut tf, mut vis) in &mut q {
        *vis = if h.0 == tool && !player.third { Visibility::Inherited } else { Visibility::Hidden };
        let sway = Vec3::new((player.phase).sin() * 0.012 * walk, -(player.phase * 2.0).sin().abs() * 0.012 * walk, 0.0);
        if h.0 == 0 {
            let swirl = if player.pan_anim > 0.0 { 1.0 } else { 0.0 };
            let lift = swirl * 0.08;
            tf.scale = Vec3::splat(0.5);
            tf.translation = Vec3::new(0.2, -0.24 + lift, -0.6) + sway + Vec3::new((t * 10.0).sin(), 0.0, (t * 10.0).cos()) * 0.02 * swirl;
            tf.rotation = Quat::from_rotation_x(0.35 + swirl * 0.25) * Quat::from_rotation_z((t * 10.0).sin() * 0.12 * swirl);
        } else {
            let k = if player.swing > 0.0 { (player.swing / 0.35).clamp(0.0, 1.0) } else { 0.0 };
            let blow = (k * std::f32::consts::PI).sin();
            tf.scale = Vec3::splat(0.55);
            tf.translation = Vec3::new(0.3, -0.24, -0.55) + sway;
            tf.rotation = Quat::from_rotation_x(-0.25 - blow * 0.9) * Quat::from_rotation_z(-0.25);
        }
    }
}

/// The hand models and the player's body shouldn't throw shadows onto the world from odd places.
fn hands_no_shadow(
    mut commands: Commands,
    roots: Query<Entity, With<Hands>>,
    children: Query<&Children>,
    meshes: Query<(), (With<Mesh3d>, Without<NotShadowCaster>)>,
    mut t: Local<f32>,
    time: Res<Time<Real>>,
) {
    *t += time.delta_secs();
    if *t < 0.5 {
        return;
    }
    *t = 0.0;
    for r in &roots {
        for e in children.iter_descendants(r) {
            if meshes.contains(e) {
                commands.entity(e).insert(NotShadowCaster);
            }
        }
    }
}
