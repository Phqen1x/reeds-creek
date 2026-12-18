//! Shared assets, the deformable terrain mesh, scenery, light and the overhead camera.
use crate::cast::{spawn_actor, Props, Rigs};
use crate::fac::{self, CABIN, CREEK_Z, ROAD_Z};
use crate::sim::{Mountain, CELL, CELLS, WORLD_HALF};
use crate::{Args, Evs, Game};
use bevy::render::view::{ColorGrading, ColorGradingGlobal};
use bevy::{
    asset::RenderAssetUsages,
    core_pipeline::tonemapping::Tonemapping,
    gltf::GltfAssetLabel,
    light::{CascadeShadowConfigBuilder, NotShadowCaster},
    mesh::{Indices, PrimitiveTopology},
    post_process::bloom::Bloom,
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};
use std::collections::HashMap;

pub const SKY: Color = Color::srgb(0.52, 0.8, 1.0);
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

/// Things the player bumps into: tree trunks and rocks (circles) and boxes with a top height.
#[derive(Resource, Default)]
pub struct Obstacles {
    pub circles: Vec<(Vec2, f32)>,
    pub boxes: Vec<(Vec2, Vec2, f32)>,
}

/// Where Abigail Reed stands with the ledger, by the assay office door.
pub const ABIGAIL: Vec3 = Vec3::new(-18.6, 0.0, 11.4);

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
            .add_systems(Update, (terrain_update, spin, flicker));
    }
}

const MODEL_NAMES: [&str; 42] = [
    "abigail", "cowboy_hat", "fp_hammer", "fp_pan", "prospector_arm", "prospector_leg", "prospector_torso", "straw_hat",
    "amalgam_table", "arrow", "barrel", "cabin", "conveyor", "depot", "detector", "detector_needle", "dig_crew", "dredge",
    "fence", "flume", "item_clay", "item_dirt", "item_flakes", "item_ingot", "item_nugget", "item_quartz", "item_sulfide",
    "oak_tree", "pine", "rock", "rocker", "sluice_bridge", "smelter", "stamp_mill", "stamp_pestle", "steam_shovel",
    "steam_shovel_arm", "trommel", "trommel_drum", "wagon", "waterwheel", "waterwheel_wheel",
];

/// Kenney models (CC0) copied in by tools/import_kenney.py, loaded as "kit/name".
pub const KENNEY: [&str; 76] = [
    "nature/tree_pineTallA",
    "nature/tree_pineTallB",
    "nature/tree_pineTallC",
    "nature/tree_pineTallD",
    "nature/tree_pineRoundC",
    "nature/tree_pineRoundE",
    "nature/tree_oak",
    "nature/tree_default",
    "nature/tree_fat",
    "nature/tree_detailed",
    "nature/tree_cone",
    "nature/rock_largeA",
    "nature/rock_largeB",
    "nature/rock_largeC",
    "nature/rock_largeD",
    "nature/rock_largeE",
    "nature/rock_tallB",
    "nature/rock_tallE",
    "nature/rock_smallA",
    "nature/rock_smallC",
    "nature/rock_smallFlatA",
    "nature/plant_bush",
    "nature/plant_bushLarge",
    "nature/plant_bushSmall",
    "nature/grass",
    "nature/grass_large",
    "nature/grass_leafs",
    "nature/flower_redA",
    "nature/flower_redB",
    "nature/flower_yellowA",
    "nature/flower_yellowB",
    "nature/flower_purpleA",
    "nature/flower_purpleB",
    "nature/mushroom_red",
    "nature/mushroom_redGroup",
    "nature/mushroom_tanGroup",
    "nature/log",
    "nature/log_stack",
    "nature/stump_round",
    "nature/stump_old",
    "nature/lily_large",
    "nature/lily_small",
    "survival/tent-canvas",
    "survival/tent",
    "survival/campfire-pit",
    "survival/campfire-stand",
    "survival/barrel",
    "survival/barrel-open",
    "survival/box",
    "survival/box-large",
    "survival/box-large-open",
    "survival/bucket",
    "survival/chest",
    "survival/tool-pickaxe",
    "survival/tool-shovel",
    "survival/tool-axe",
    "survival/tool-hammer",
    "survival/workbench",
    "survival/workbench-anvil",
    "survival/bedroll-packed",
    "survival/resource-wood",
    "survival/resource-planks",
    "survival/resource-stone",
    "survival/signpost",
    "survival/signpost-single",
    "town/cart",
    "town/cart-high",
    "town/stall-red",
    "town/stall-green",
    "town/stall-bench",
    "town/lantern",
    "town/banner-red",
    "town/banner-green",
    "town/fence",
    "town/fence-gate",
    "town/wheel",
];

const SOUNDS: [&str; 14] = ["bell", "buy", "clink", "contract", "deny", "dig", "place", "smelt", "spill", "stamp", "step", "swish", "wagon", "wash"];

fn load_assets(mut commands: Commands, assets: Res<AssetServer>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut map = HashMap::new();
    for n in MODEL_NAMES {
        map.insert(n.to_string(), assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{n}.glb"))));
    }
    for n in KENNEY {
        map.insert(n.to_string(), assets.load(GltfAssetLabel::Scene(0).from_asset(format!("kenney/{n}.glb"))));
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
    let dust = [(0.8, 0.58, 0.36), (0.93, 0.36, 0.17), (0.97, 0.94, 0.84), (0.62, 0.5, 0.2), (0.42, 0.44, 0.58)]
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
            base_color: Color::srgba(0.12, 0.55, 0.85, 0.85),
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
    let strata = [lin(0.8, 0.58, 0.36), lin(0.93, 0.36, 0.17), lin(0.97, 0.94, 0.84), lin(0.62, 0.5, 0.2), lin(0.42, 0.44, 0.58)];
    let grass = lin(0.36, 0.68, 0.18);
    let forest = lin(0.27, 0.55, 0.15);
    let road = lin(0.84, 0.64, 0.38);
    let mud = lin(0.52, 0.36, 0.2);
    let pit = lin(0.4, 0.36, 0.34);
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
    rigs: Res<Rigs>,
) {
    // terrain
    let mesh = meshes.add(build_terrain(&game.m));
    commands.insert_resource(Terrain { mesh: mesh.clone(), dirty: false, t: 0.0 });
    let ground_mat = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, reflectance: 0.2, ..default() });
    commands.spawn((Mesh3d(mesh), MeshMaterial3d(ground_mat), Name::new("terrain")));
    // far meadow beyond the terrain mesh
    let far = mats.add(StandardMaterial { base_color: Color::srgb(0.36, 0.66, 0.2), perceptual_roughness: 1.0, ..default() });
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
    let mut obs = Obstacles::default();
    let rot = |a: f32| Quat::from_rotation_y(a);
    obs.boxes.push((Vec2::new(CABIN.0 - 2.25, CABIN.1 - 1.7), Vec2::new(CABIN.0 + 2.25, CABIN.1 + 1.7), 3.6));
    obs.boxes.push((Vec2::new(-26.4, 17.45), Vec2::new(-15.0, 17.75), 1.1));
    let props = Props(vec![("head", models.get("straw_hat"), crate::cast::hat_tf())]);
    let ab = spawn_actor(&mut commands, &rigs, "character-female-a", "idle", Transform::from_translation(ABIGAIL).with_rotation(rot(-0.9)), props);
    commands.entity(ab).insert(crate::player::Npc);
    obs.circles.push((ABIGAIL.xz(), 0.45));
    commands.spawn((WorldAssetRoot(models.get("cabin")), Transform::from_xyz(CABIN.0, 0.0, CABIN.1).with_rotation(rot(std::f32::consts::PI))));
    // the camp around the cabin (Kenney Survival, Fantasy Town and Nature kits)
    let mut deco = |name: &str, x: f32, z: f32, a: f32, s: f32, r: f32, obs: &mut Obstacles| {
        if r > 0.0 {
            obs.circles.push((Vec2::new(x, z), r));
        }
        commands.spawn((WorldAssetRoot(models.get(name)), Transform::from_xyz(x, 0.0, z).with_rotation(rot(a)).with_scale(Vec3::splat(s))));
    };
    for (x, z, a) in [(-16.5, 12.0, 0.3), (-17.2, 12.6, 1.1), (-23.6, 16.4, 0.2)] {
        deco("survival/barrel", x, z, a, 3.0, 0.45, &mut obs);
    }
    deco("survival/barrel-open", -16.0, 12.9, 2.0, 3.0, 0.45, &mut obs);
    deco("survival/tent-canvas", -27.6, 11.6, -1.3, 5.0, 1.4, &mut obs);
    deco("survival/bedroll-packed", -26.0, 13.6, 0.4, 3.5, 0.0, &mut obs);
    deco("survival/campfire-pit", -24.9, 9.2, 0.0, 5.0, 0.6, &mut obs);
    deco("nature/log", -24.8, 7.6, 0.1, 3.0, 0.5, &mut obs);
    deco("nature/stump_round", -26.6, 8.7, 0.0, 3.0, 0.35, &mut obs);
    deco("survival/workbench-anvil", -23.9, 12.0, 1.57, 3.0, 0.6, &mut obs);
    deco("survival/box-large", -23.9, 15.2, 0.0, 3.2, 0.5, &mut obs);
    deco("survival/box", -24.2, 15.8, 0.6, 3.2, 0.0, &mut obs);
    deco("nature/log_stack", -16.0, 15.6, 1.57, 3.5, 0.9, &mut obs);
    deco("survival/tool-pickaxe", -16.6, 13.6, 0.2, 3.0, 0.0, &mut obs);
    deco("survival/tool-shovel", -16.4, 14.4, 0.0, 3.0, 0.0, &mut obs);
    deco("town/cart", -28.0, 16.4, 0.4, 2.2, 1.3, &mut obs);
    deco("survival/signpost", -14.0, 19.6, 0.0, 4.0, 0.25, &mut obs);
    for i in 0..5 {
        deco("town/fence", -25.8 + i as f32 * 2.4, 17.6 + 0.46 * 2.4, std::f32::consts::FRAC_PI_2, 2.4, 0.0, &mut obs);
    }
    commands.spawn((
        Flicker,
        PointLight { color: Color::srgb(1.0, 0.55, 0.2), intensity: 60000.0, range: 9.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(-24.9, 0.8, 9.2),
    ));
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
    // trees, rocks and wildflowers around the claim, never on the mound or in the way
    const TREES: [(&str, f32); 10] = [
        ("nature/tree_pineTallA", 5.5),
        ("nature/tree_pineTallB", 5.5),
        ("nature/tree_pineTallC", 5.5),
        ("nature/tree_pineTallD", 5.5),
        ("nature/tree_pineRoundC", 5.5),
        ("nature/tree_pineRoundE", 5.5),
        ("nature/tree_oak", 6.5),
        ("nature/tree_default", 5.0),
        ("nature/tree_fat", 6.0),
        ("nature/tree_detailed", 5.5),
    ];
    let free = |x: f32, z: f32, claim_open: f32, rng: &mut fastrand::Rng| {
        let claim = x.abs() < WORLD_HALF - 1.0 && z.abs() < WORLD_HALF - 1.0;
        if (claim && x.abs() < 25.0 && z < 20.0) || (z - ROAD_Z).abs() < 3.6 || (z - CREEK_Z - 2.5).abs() < 4.2 || fac::near_cabin(x, z) {
            return false;
        }
        if (x + 25.0).abs() < 5.0 && (z - 12.0).abs() < 6.0 {
            return false; // the camp
        }
        if claim && game.m.height(x, z) > 0.02 {
            return false;
        }
        !(claim && rng.f32() < claim_open)
    };
    let mut rng = fastrand::Rng::with_seed(11);
    let mut placed = 0;
    while placed < 150 {
        let x = rng.f32() * 92.0 - 46.0;
        let z = rng.f32() * 92.0 - 46.0;
        if !free(x, z, 0.75, &mut rng) {
            continue;
        }
        let (model, base) = TREES[rng.usize(..TREES.len())];
        let s = base * (0.8 + rng.f32() * 0.45);
        obs.circles.push((Vec2::new(x, z), 0.07 * s));
        commands.spawn((
            WorldAssetRoot(models.get(model)),
            Transform::from_xyz(x, ground_height(&game.m, x, z) - 0.05, z).with_rotation(rot(rng.f32() * 6.28)).with_scale(Vec3::splat(s)),
        ));
        placed += 1;
    }
    const SMALL: [(&str, f32); 14] = [
        ("nature/flower_redA", 3.0),
        ("nature/flower_redB", 3.0),
        ("nature/flower_yellowA", 3.0),
        ("nature/flower_yellowB", 3.0),
        ("nature/flower_purpleA", 3.0),
        ("nature/flower_purpleB", 3.0),
        ("nature/grass", 3.0),
        ("nature/grass_large", 3.0),
        ("nature/grass_leafs", 3.0),
        ("nature/plant_bush", 3.0),
        ("nature/plant_bushSmall", 3.0),
        ("nature/plant_bushLarge", 3.0),
        ("nature/mushroom_redGroup", 3.0),
        ("nature/mushroom_tanGroup", 3.0),
    ];
    let mut placed = 0;
    while placed < 420 {
        let x = rng.f32() * 94.0 - 47.0;
        let z = rng.f32() * 94.0 - 47.0;
        if !free(x, z, 0.4, &mut rng) {
            continue;
        }
        let (model, base) = SMALL[rng.usize(..SMALL.len())];
        let s = base * (0.75 + rng.f32() * 0.5);
        commands.spawn((
            WorldAssetRoot(models.get(model)),
            Transform::from_xyz(x, ground_height(&game.m, x, z) - 0.03, z).with_rotation(rot(rng.f32() * 6.28)).with_scale(Vec3::splat(s)),
            NotShadowCaster,
        ));
        placed += 1;
    }
    // lily pads on the creek
    for i in 0..18 {
        let x = -44.0 + i as f32 * 5.1 + rng.f32() * 2.0;
        let z = CREEK_Z + 2.5 + (rng.f32() - 0.5) * 3.0;
        let lily = if i % 2 == 0 { "nature/lily_large" } else { "nature/lily_small" };
        commands.spawn((WorldAssetRoot(models.get(lily)), Transform::from_xyz(x, -0.31, z).with_rotation(rot(rng.f32() * 6.28)).with_scale(Vec3::splat(3.0))));
    }
    // boulders ringing the mound
    const ROCKS: [&str; 5] = ["nature/rock_largeA", "nature/rock_largeB", "nature/rock_largeC", "nature/rock_largeD", "nature/rock_largeE"];
    for i in 0..14 {
        let a = i as f32 * 2.4;
        let r = 17.5 + (i % 3) as f32 * 1.3;
        let (x, z) = (a.cos() * r, -9.0 + a.sin() * r);
        if z > 14.0 || fac::tile_at(x, z).is_none() {
            continue;
        }
        let s = 2.4 + (i % 4) as f32 * 0.5;
        obs.circles.push((Vec2::new(x, z), 0.38 * s));
        commands.spawn((WorldAssetRoot(models.get(ROCKS[i % 5])), Transform::from_xyz(x, -0.1, z).with_rotation(rot(a)).with_scale(Vec3::splat(s))));
    }
    obs.circles.push((Vec2::new(wx, wz), 1.6));
    commands.insert_resource(obs);
    // light: late-morning Piedmont sun
    commands.spawn((
        DirectionalLight { illuminance: 13000.0, shadow_maps_enabled: true, color: Color::srgb(1.0, 0.93, 0.8), ..default() },
        Transform::from_xyz(-30.0, 50.0, 25.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder { maximum_distance: 140.0, first_cascade_far_bound: 30.0, ..default() }.build(),
    ));
    // camera: the player's eyes (moved every frame by the player module)
    commands.spawn((
        MainCam,
        Camera3d::default(),
        Projection::from(PerspectiveProjection { fov: 72f32.to_radians(), near: 0.05, far: 600.0, ..default() }),
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        DistanceFog { color: SKY, falloff: FogFalloff::Linear { start: 90.0, end: 300.0 }, ..default() },
        ColorGrading { global: ColorGradingGlobal { post_saturation: 1.1, ..default() }, ..default() },
        Transform::from_xyz(0.0, 2.0, 20.0),
        Visibility::default(),
    ));
    let _ = args;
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

/// A campfire light that dances.
#[derive(Component)]
pub struct Flicker;

fn flicker(mut q: Query<&mut PointLight, With<Flicker>>, time: Res<Time>) {
    let t = time.elapsed_secs();
    for mut l in &mut q {
        l.intensity = 60000.0 * (0.8 + 0.12 * (t * 13.0).sin() + 0.08 * (t * 29.0 + 1.3).sin());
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
