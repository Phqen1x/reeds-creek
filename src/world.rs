//! Shared assets, the deformable terrain mesh, scenery, light and the overhead camera.
use crate::fac::{self, CABIN, CREEK_Z, ROAD_Z};
use crate::sim::{Mountain, CELL, CELLS, WORLD_HALF};
use crate::{Args, Evs, Game};
use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::tonemapping::Tonemapping,
    gltf::GltfAssetLabel,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    light::{CascadeShadowConfigBuilder, NotShadowCaster},
    mesh::{Indices, PrimitiveTopology},
    post_process::bloom::Bloom,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};
use std::collections::HashMap;

pub const SKY: Color = Color::srgb(0.62, 0.76, 0.9);
/// terrain mesh extends past the claim so the meadow and creek continue
const T_HALF: f32 = 48.0;
const T_N: usize = 192; // vertices per side, 0.5 m apart
const CLAIM_OFF: usize = ((T_HALF - WORLD_HALF) / CELL) as usize; // 32

#[derive(Resource)]
pub struct Models(pub HashMap<String, Handle<WorldAsset>>);

impl Models {
    pub fn get(&self, n: &str) -> Handle<WorldAsset> {
        self.0.get(n).cloned().unwrap_or_default()
    }
}

#[derive(Resource)]
pub struct Sfx(pub HashMap<&'static str, Handle<AudioSource>>);

#[derive(Resource)]
pub struct Fx {
    pub cube: Handle<Mesh>,
    pub sphere: Handle<Mesh>,
    pub quad: Handle<Mesh>,
    pub dust: Vec<Handle<StandardMaterial>>,
    pub gold: Handle<StandardMaterial>,
    pub ghost_ok: Handle<StandardMaterial>,
    pub ghost_bad: Handle<StandardMaterial>,
    pub alarm: Handle<StandardMaterial>,
    pub water: Handle<StandardMaterial>,
    pub splash: Handle<StandardMaterial>,
}

#[derive(Resource)]
pub struct Terrain {
    pub mesh: Handle<Mesh>,
    pub dirty: bool,
    pub t: f32,
}

#[derive(Component)]
pub struct CamRig {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
}

#[derive(Component)]
pub struct MainCam;

#[derive(Component)]
pub struct Spin {
    pub axis: Vec3,
    pub speed: f32,
}

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load_assets)
            .add_systems(Startup, setup)
            .add_systems(Update, (camera_control, terrain_update, spin));
    }
}

const MODEL_NAMES: [&str; 34] = [
    "amalgam_table", "arrow", "barrel", "cabin", "conveyor", "depot", "detector", "detector_needle", "dig_crew", "dredge",
    "fence", "flume", "item_clay", "item_dirt", "item_flakes", "item_ingot", "item_nugget", "item_quartz", "item_sulfide",
    "oak_tree", "pine", "rock", "rocker", "sluice_bridge", "smelter", "stamp_mill", "stamp_pestle", "steam_shovel",
    "steam_shovel_arm", "trommel", "trommel_drum", "wagon", "waterwheel", "waterwheel_wheel",
];

const SOUNDS: [&str; 12] = ["bell", "buy", "clink", "contract", "deny", "dig", "place", "smelt", "spill", "stamp", "wagon", "wash"];

fn load_assets(mut commands: Commands, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut map = HashMap::new();
    for n in MODEL_NAMES {
        map.insert(n.to_string(), assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{n}.glb"))));
    }
    commands.insert_resource(Models(map));
    let mut sfx = HashMap::new();
    for n in SOUNDS {
        sfx.insert(n, assets.load(format!("sounds/{n}.wav")));
    }
    commands.insert_resource(Sfx(sfx));
    let glow = |mats: &mut Assets<StandardMaterial>, c: Color, k: f32| {
        mats.add(StandardMaterial { base_color: c, emissive: LinearRgba::from(c) * k, unlit: true, ..default() })
    };
    let ghost = |mats: &mut Assets<StandardMaterial>, c: Color| {
        mats.add(StandardMaterial { base_color: c, emissive: LinearRgba::from(c) * 0.6, unlit: true, alpha_mode: AlphaMode::Blend, ..default() })
    };
    let dust = [(0.55, 0.42, 0.3), (0.68, 0.32, 0.18), (0.82, 0.8, 0.75), (0.36, 0.33, 0.28), (0.3, 0.31, 0.34)]
        .iter()
        .map(|&(r, g, b)| mats.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: 1.0, ..default() }))
        .collect();
    let fx = Fx {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        sphere: meshes.add(Sphere::new(0.5).mesh().ico(2).unwrap()),
        quad: meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5))),
        dust,
        gold: glow(&mut mats, Color::srgb(1.0, 0.78, 0.25), 6.0),
        ghost_ok: ghost(&mut mats, Color::srgba(0.3, 1.0, 0.45, 0.35)),
        ghost_bad: ghost(&mut mats, Color::srgba(1.0, 0.25, 0.2, 0.4)),
        alarm: glow(&mut mats, Color::srgb(1.0, 0.25, 0.15), 4.0),
        water: mats.add(StandardMaterial {
            base_color: Color::srgba(0.18, 0.36, 0.42, 0.82),
            perceptual_roughness: 0.08,
            reflectance: 0.6,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        splash: mats.add(StandardMaterial { base_color: Color::srgba(0.75, 0.88, 0.95, 0.8), alpha_mode: AlphaMode::Blend, unlit: true, ..default() }),
    };
    commands.insert_resource(fx);
}

/// Pseudo-random in [0,1) from integers, for colour variation that doesn't flicker on rebuild.
pub fn hash(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(374761393) ^ (b as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

fn lin(r: f32, g: f32, b: f32) -> Vec3 {
    let c = Color::srgb(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

/// Channel depth of the creek below the meadow.
fn creek_drop(z: f32) -> f32 {
    let c = CREEK_Z + 2.5;
    let d = ((z - c).abs() / 2.6).min(1.0);
    0.75 * (1.0 - d * d).max(0.0)
}

/// World height of the ground (the mound inside the claim, the meadow and creek outside).
pub fn ground_height(m: &Mountain, x: f32, z: f32) -> f32 {
    let base = if x.abs() < WORLD_HALF && z.abs() < WORLD_HALF { m.height(x, z) } else { meadow(x, z) };
    base - creek_drop(z)
}

fn meadow(x: f32, z: f32) -> f32 {
    if x.abs() < WORLD_HALF + 1.0 && z.abs() < WORLD_HALF + 1.0 {
        return 0.0;
    }
    let k = ((x.abs() - WORLD_HALF).max(z.abs() - WORLD_HALF) / 6.0).clamp(0.0, 1.0);
    let e = ((x.abs().max(z.abs()) - (T_HALF - 5.0)) / 4.0).clamp(0.0, 1.0);
    k * (0.4 + (1.0 - e) * 0.35 * (x * 0.13).sin() * (z * 0.11).cos())
}

pub fn build_terrain(m: &Mountain) -> Mesh {
    let n = T_N;
    let mut pos = Vec::with_capacity(n * n);
    let mut col = Vec::with_capacity(n * n);
    let mut uv = Vec::with_capacity(n * n);
    let strata = [lin(0.66, 0.53, 0.36), lin(0.74, 0.32, 0.17), lin(0.86, 0.83, 0.77), lin(0.44, 0.38, 0.24), lin(0.33, 0.35, 0.39)];
    let grass = lin(0.34, 0.47, 0.19);
    let forest = lin(0.3, 0.38, 0.17);
    let road = lin(0.6, 0.5, 0.36);
    let mud = lin(0.36, 0.29, 0.2);
    let pit = lin(0.3, 0.29, 0.28);
    for k in 0..n {
        for i in 0..n {
            let x = -T_HALF + (i as f32 + 0.5) * CELL;
            let z = -T_HALF + (k as f32 + 0.5) * CELL;
            let ci = i as i32 - CLAIM_OFF as i32;
            let ck = k as i32 - CLAIM_OFF as i32;
            let inside = ci >= 0 && ck >= 0 && (ci as usize) < CELLS && (ck as usize) < CELLS;
            let (h, c) = if inside {
                let idx = ck as usize * CELLS + ci as usize;
                let h = m.h[idx];
                let o = m.orig[idx];
                let c = if o > 0.0 && h < o - 0.02 {
                    match m.surface_stratum(idx) {
                        Some(s) => strata[s],
                        None => pit,
                    }
                } else if o > 0.3 {
                    // untouched mound: forest floor with red clay showing on the steep bits
                    let slope = (m.height(x + 0.5, z) - m.height(x - 0.5, z)).abs() + (m.height(x, z + 0.5) - m.height(x, z - 0.5)).abs();
                    forest.lerp(strata[1], (slope * 0.45).clamp(0.0, 0.55))
                } else {
                    grass
                };
                (h, c)
            } else {
                (meadow(x, z), grass)
            };
            let mut c = c;
            if (z - ROAD_Z).abs() < 1.1 && x > -26.0 {
                c = c.lerp(road, ((1.1 - (z - ROAD_Z).abs()) * 1.6).clamp(0.0, 1.0));
            }
            let cd = creek_drop(z);
            if cd > 0.0 {
                c = c.lerp(mud, (cd * 3.0).clamp(0.0, 1.0));
            }
            let v = 0.88 + 0.24 * hash(i as i32, k as i32);
            let c = c * v;
            pos.push([x, h - cd, z]);
            col.push([c.x, c.y, c.z, 1.0]);
            uv.push([x * 0.25, z * 0.25]);
        }
    }
    let mut idx: Vec<u32> = Vec::with_capacity((n - 1) * (n - 1) * 6);
    for k in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (k * n + i) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(idx));
    mesh.compute_smooth_normals();
    mesh
}

fn setup(
    mut commands: Commands,
    models: Res<Models>,
    game: Res<Game>,
    fx: Res<Fx>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    args: Res<Args>,
) {
    // terrain
    let mesh = meshes.add(build_terrain(&game.m));
    commands.insert_resource(Terrain { mesh: mesh.clone(), dirty: false, t: 0.0 });
    let ground_mat = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, reflectance: 0.2, ..default() });
    commands.spawn((Mesh3d(mesh), MeshMaterial3d(ground_mat), Name::new("terrain")));
    // far meadow beyond the terrain mesh
    let far = mats.add(StandardMaterial { base_color: Color::srgb(0.32, 0.44, 0.2), perceptual_roughness: 1.0, ..default() });
    for (x, z, w, d) in [(0.0, -T_HALF - 150.0, 400.0, 300.0), (0.0, T_HALF + 150.0, 400.0, 300.0), (-T_HALF - 150.0, 0.0, 300.0, 96.0), (T_HALF + 150.0, 0.0, 300.0, 96.0)] {
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::new(Vec3::Y, Vec2::new(w / 2.0, d / 2.0)))),
            MeshMaterial3d(far.clone()),
            Transform::from_xyz(x, 0.39, z),
            NotShadowCaster,
        ));
    }
    // creek water
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::new(Vec3::Y, Vec2::new(T_HALF, 2.4)))),
        MeshMaterial3d(fx.water.clone()),
        Transform::from_xyz(0.0, -0.32, CREEK_Z + 2.5),
        NotShadowCaster,
    ));
    // scenery
    let rot = |a: f32| Quat::from_rotation_y(a);
    commands.spawn((WorldAssetRoot(models.get("cabin")), Transform::from_xyz(CABIN.0, 0.0, CABIN.1).with_rotation(rot(std::f32::consts::PI))));
    for (x, z, a) in [(-16.5, 12.0, 0.3), (-17.2, 12.6, 1.1), (-23.6, 16.4, 0.2)] {
        commands.spawn((WorldAssetRoot(models.get("barrel")), Transform::from_xyz(x, 0.0, z).with_rotation(rot(a))));
    }
    for i in 0..6 {
        commands.spawn((WorldAssetRoot(models.get("fence")), Transform::from_xyz(-26.0 + i as f32 * 2.0, 0.0, 17.6)));
    }
    // waterwheel and the sluice that feeds it
    let wx = 24.0;
    let wz = CREEK_Z + 1.2;
    commands.spawn((WorldAssetRoot(models.get("waterwheel")), Transform::from_xyz(wx, -0.6, wz)));
    commands.spawn((
        WorldAssetRoot(models.get("waterwheel_wheel")),
        Transform::from_xyz(wx, 1.0, wz),
        Spin { axis: Vec3::X, speed: -0.6 },
    ));
    commands.spawn((WorldAssetRoot(models.get("sluice_bridge")), Transform::from_xyz(wx, -0.6, wz + 3.4)));
    // trees around the claim, never on the mound or in the way
    let mut rng = fastrand::Rng::with_seed(11);
    let mut placed = 0;
    while placed < 140 {
        let x = rng.f32() * 92.0 - 46.0;
        let z = rng.f32() * 92.0 - 46.0;
        let claim = x.abs() < WORLD_HALF - 1.0 && z.abs() < WORLD_HALF - 1.0;
        if (claim && x.abs() < 25.0 && z < 20.0) || (z - ROAD_Z).abs() < 3.0 || (z - CREEK_Z - 2.5).abs() < 4.0 || fac::near_cabin(x, z) {
            continue;
        }
        if claim && game.m.height(x, z) > 0.02 {
            continue;
        }
        if claim && rng.f32() < 0.75 {
            continue; // keep the claim mostly open for building
        }
        let model = if rng.f32() < 0.6 { "pine" } else { "oak_tree" };
        let s = 0.8 + rng.f32() * 0.5;
        commands.spawn((
            WorldAssetRoot(models.get(model)),
            Transform::from_xyz(x, ground_height(&game.m, x, z) - 0.05, z).with_rotation(rot(rng.f32() * 6.28)).with_scale(Vec3::splat(s)),
        ));
        placed += 1;
    }
    for i in 0..14 {
        let a = i as f32 * 2.4;
        let r = 17.5 + (i % 3) as f32 * 1.3;
        let (x, z) = (a.cos() * r, -9.0 + a.sin() * r);
        if z > 14.0 || fac::tile_at(x, z).is_none() {
            continue;
        }
        commands.spawn((
            WorldAssetRoot(models.get("rock")),
            Transform::from_xyz(x, 0.0, z).with_rotation(rot(a)).with_scale(Vec3::splat(0.5 + (i % 4) as f32 * 0.15)),
        ));
    }
    // light: late-morning Piedmont sun
    commands.spawn((
        DirectionalLight { illuminance: 11000.0, shadow_maps_enabled: true, color: Color::srgb(1.0, 0.95, 0.85), ..default() },
        Transform::from_xyz(-30.0, 50.0, 25.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder { maximum_distance: 140.0, first_cascade_far_bound: 30.0, ..default() }.build(),
    ));
    // camera
    let start = if args.warp_min > 0.0 { Vec3::new(1.0, 0.0, 9.0) } else { Vec3::new(1.0, 0.0, 10.0) };
    commands.spawn((
        CamRig { focus: start, yaw: 0.0, pitch: 0.78, dist: 34.0 },
        MainCam,
        Camera3d::default(),
        Projection::from(PerspectiveProjection { fov: 50f32.to_radians(), near: 0.3, far: 600.0, ..default() }),
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        DistanceFog { color: SKY, falloff: FogFalloff::Linear { start: 90.0, end: 260.0 }, ..default() },
        Transform::from_xyz(0.0, 30.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

pub fn rig_transform(r: &CamRig) -> Transform {
    let off = Vec3::new(r.yaw.sin() * r.pitch.cos(), r.pitch.sin(), r.yaw.cos() * r.pitch.cos()) * r.dist;
    Transform::from_translation(r.focus + off).looking_at(r.focus, Vec3::Y)
}

#[allow(clippy::too_many_arguments)]
pub fn camera_control(
    mut q: Single<(&mut CamRig, &mut Transform)>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time<Real>>,
    ui: Res<crate::ui::UiState>,
    args: Res<Args>,
) {
    let (ref mut rig, ref mut tf) = *q;
    let dt = time.delta_secs();
    if !args.headless() {
        let fwd = Vec3::new(-rig.yaw.sin(), 0.0, -rig.yaw.cos());
        let right = Vec3::new(fwd.z * -1.0, 0.0, fwd.x);
        let mut mv = Vec3::ZERO;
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
        let fast = if keys.pressed(KeyCode::ShiftLeft) { 2.2 } else { 1.0 };
        let step = dt * (8.0 + rig.dist * 0.6) * fast;
        rig.focus += mv.normalize_or_zero() * step;
        if keys.pressed(KeyCode::KeyQ) {
            rig.yaw += dt * 1.6;
        }
        if keys.pressed(KeyCode::KeyE) {
            rig.yaw -= dt * 1.6;
        }
        if mouse.pressed(MouseButton::Middle) || (mouse.pressed(MouseButton::Right) && !ui.right_cancels) {
            rig.yaw -= motion.delta.x * 0.005;
            rig.pitch = (rig.pitch + motion.delta.y * 0.004).clamp(0.25, 1.45);
        }
        if !ui.pointer_over_ui {
            let s = match scroll.unit {
                MouseScrollUnit::Line => scroll.delta.y,
                MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
            };
            rig.dist = (rig.dist * (1.0 - s * 0.1)).clamp(7.0, 85.0);
        }
        rig.focus.x = rig.focus.x.clamp(-40.0, 40.0);
        rig.focus.z = rig.focus.z.clamp(-40.0, 36.0);
    }
    **tf = rig_transform(rig);
}

fn terrain_update(mut terrain: ResMut<Terrain>, evs: Res<Evs>, game: Res<Game>, mut meshes: ResMut<Assets<Mesh>>, time: Res<Time<Real>>) {
    if evs.frame.iter().any(|e| matches!(e, crate::fac::Ev::TerrainChanged)) {
        terrain.dirty = true;
    }
    terrain.t += time.delta_secs();
    if terrain.dirty && terrain.t > 0.25 {
        terrain.t = 0.0;
        terrain.dirty = false;
        if let Some(mut m) = meshes.get_mut(&terrain.mesh) {
            *m = build_terrain(&game.m);
        }
    }
}

fn spin(mut q: Query<(&mut Transform, &Spin)>, time: Res<Time>) {
    for (mut t, s) in &mut q {
        t.rotate_local(Quat::from_axis_angle(s.axis, s.speed * time.delta_secs()));
    }
}

/// Where the cursor ray meets the ground.
pub fn ray_ground(m: &Mountain, ray: Ray3d) -> Option<Vec3> {
    let mut prev = 0.0;
    let mut t = 0.0;
    let d = *ray.direction;
    while t < 400.0 {
        let p = ray.origin + d * t;
        if p.y <= ground_height(m, p.x, p.z) {
            let (mut a, mut b) = (prev, t);
            for _ in 0..10 {
                let mid = (a + b) * 0.5;
                let q = ray.origin + d * mid;
                if q.y <= ground_height(m, q.x, q.z) {
                    b = mid;
                } else {
                    a = mid;
                }
            }
            return Some(ray.origin + d * b);
        }
        prev = t;
        t += 0.25;
    }
    None
}
