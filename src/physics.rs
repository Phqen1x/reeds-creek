//! Cartoon physics: whatever breaks loose tumbles, bounces and squashes, machines drop in with a
//! wobble, demolished ones get flung, and big moments shake the camera.
use crate::world::{ground_height, Fx, MainCam};
use crate::{Args, Game};
use bevy::{light::NotShadowCaster, prelude::*, transform::TransformSystems};

pub struct PhysicsPlugin;

impl Plugin for PhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shake>()
            .add_systems(Update, (chunks, pops, flung))
            .add_systems(PostUpdate, shake.before(TransformSystems::Propagate));
    }
}

const GRAVITY: f32 = 22.0;

/// Camera shake: add trauma on big events; it wears off on its own.
#[derive(Resource, Default)]
pub struct Shake {
    trauma: f32,
    t: f32,
}

impl Shake {
    pub fn add(&mut self, a: f32) {
        self.trauma = (self.trauma + a).min(1.0);
    }
}

fn shake(mut s: ResMut<Shake>, mut cam: Single<&mut Transform, With<MainCam>>, time: Res<Time<Real>>, args: Res<Args>) {
    let dt = time.delta_secs().min(0.05);
    s.t += dt;
    s.trauma = (s.trauma - dt * 1.4).max(0.0);
    if args.shots.is_some() || s.trauma <= 0.0 {
        return;
    }
    let k = s.trauma * s.trauma;
    let t = s.t * 31.0;
    let off = Vec3::new((t * 1.3).sin() + (t * 2.9).sin() * 0.5, (t * 1.7 + 1.0).sin() + (t * 3.3).sin() * 0.5, 0.0) * 0.22 * k;
    let right = cam.right();
    let up = cam.up();
    cam.translation += *right * off.x + *up * off.y;
    cam.rotate_local_z((t * 1.1 + 2.0).sin() * 0.05 * k);
}

/// A loose bit of something: dirt clod, gold, plank.
#[derive(Component)]
pub struct Chunk {
    vel: Vec3,
    spin: Vec3,
    life: f32,
    max: f32,
    size: f32,
    squash: f32,
    bounce: f32,
}

/// The material for a dust/stratum index, or gold for 99 (the same convention as `view::burst`).
pub fn mat(fx: &Fx, m: usize) -> Handle<StandardMaterial> {
    if m == 99 { fx.gold.clone() } else { fx.dust[m.min(fx.dust.len() - 1)].clone() }
}

/// Throw `n` chunks out of `at`, mostly upward, with `power` m/s.
pub fn debris(commands: &mut Commands, fx: &Fx, at: Vec3, n: usize, m: Handle<StandardMaterial>, power: f32, size: f32) {
    let mut rng = fastrand::Rng::with_seed((at.x * 1000.0) as u64 ^ ((at.z * 777.0) as u64).rotate_left(17) ^ n as u64);
    for _ in 0..n {
        let a = rng.f32() * std::f32::consts::TAU;
        let out = 0.3 + rng.f32() * 0.7;
        let vel = Vec3::new(a.cos() * out, 0.8 + rng.f32() * 0.9, a.sin() * out) * power;
        let spin = Vec3::new(rng.f32() - 0.5, rng.f32() - 0.5, rng.f32() - 0.5) * 24.0;
        let s = size * (0.6 + rng.f32() * 0.8);
        commands.spawn((
            Chunk { vel, spin, life: 0.0, max: 1.6 + rng.f32() * 1.0, size: s, squash: 0.0, bounce: 0.45 + rng.f32() * 0.25 },
            Mesh3d(fx.cube.clone()),
            MeshMaterial3d(m.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(s)),
            NotShadowCaster,
        ));
    }
}

fn chunks(mut commands: Commands, mut q: Query<(Entity, &mut Transform, &mut Chunk)>, time: Res<Time>, game: Res<Game>) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut t, mut c) in &mut q {
        c.life += dt;
        if c.life >= c.max {
            commands.entity(e).despawn();
            continue;
        }
        c.vel.y -= GRAVITY * dt;
        let v = c.vel;
        t.translation += v * dt;
        let spin = c.spin * dt;
        t.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        let floor = ground_height(&game.m, t.translation.x, t.translation.z) + c.size * 0.5;
        if t.translation.y < floor {
            t.translation.y = floor;
            if c.vel.y < -2.0 {
                // bounce, lose some speed, squash on impact
                c.vel.y = -c.vel.y * c.bounce;
                c.vel.x *= 0.7;
                c.vel.z *= 0.7;
                c.spin *= 0.6;
                c.squash = 1.0;
            } else {
                c.vel = Vec3::new(c.vel.x * (1.0 - 6.0 * dt), 0.0, c.vel.z * (1.0 - 6.0 * dt));
                c.spin *= 1.0 - 5.0 * dt;
            }
        }
        c.squash = (c.squash - dt * 8.0).max(0.0);
        let fade = ((c.max - c.life) / 0.4).clamp(0.0, 1.0);
        let q = c.squash * 0.55;
        t.scale = Vec3::new(1.0 + q, 1.0 - q, 1.0 + q) * c.size * fade;
    }
}

/// A newly placed machine: drops from the sky, lands with a thump and wobbles.
#[derive(Component)]
pub struct Pop {
    t: f32,
    base: Vec3,
    landed: bool,
}

impl Pop {
    pub fn new(base: Vec3) -> Self {
        Pop { t: 0.0, base, landed: false }
    }
}

const DROP: f32 = 0.32;

fn pops(mut commands: Commands, mut q: Query<(Entity, &mut Transform, &mut Pop)>, time: Res<Time<Real>>, fx: Res<Fx>, mut shake: ResMut<Shake>) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut t, mut p) in &mut q {
        p.t += dt;
        if p.t < DROP {
            let k = p.t / DROP;
            t.translation = p.base + Vec3::Y * 6.0 * (1.0 - k * k);
            t.scale = Vec3::new(0.85, 1.25, 0.85);
            continue;
        }
        if !p.landed {
            p.landed = true;
            t.translation = p.base;
            debris(&mut commands, &fx, p.base + Vec3::Y * 0.2, 10, fx.dust[0].clone(), 3.5, 0.14);
            shake.add(0.3);
        }
        let s = p.t - DROP;
        let w = (-6.0 * s).exp() * (17.0 * s).cos();
        t.scale = Vec3::new(1.0 + 0.28 * w, 1.0 - 0.42 * w, 1.0 + 0.28 * w);
        if s > 0.9 {
            t.scale = Vec3::ONE;
            commands.entity(e).remove::<Pop>();
        }
    }
}

/// A demolished machine, flung off tumbling.
#[derive(Component)]
pub struct Flung {
    vel: Vec3,
    spin: Vec3,
    life: f32,
}

/// Blow a building entity off its tile: it keeps its model and flies.
pub fn fling(commands: &mut Commands, fx: &Fx, shake: &mut Shake, e: Entity, at: Vec3) {
    let mut rng = fastrand::Rng::with_seed((at.x * 31.0 + at.z * 17.0) as u64);
    let a = rng.f32() * std::f32::consts::TAU;
    commands.entity(e).insert(Flung {
        vel: Vec3::new(a.cos() * 4.0, 13.0, a.sin() * 4.0),
        spin: Vec3::new(rng.f32() - 0.5, rng.f32() - 0.5, rng.f32() - 0.5).normalize_or_zero() * 9.0,
        life: 0.0,
    });
    debris(commands, fx, at + Vec3::Y * 0.6, 18, fx.dust[3].clone(), 7.0, 0.2);
    debris(commands, fx, at + Vec3::Y * 0.6, 8, fx.dust[0].clone(), 5.0, 0.3);
    shake.add(0.55);
}

fn flung(mut commands: Commands, mut q: Query<(Entity, &mut Transform, &mut Flung)>, time: Res<Time<Real>>) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut t, mut f) in &mut q {
        f.life += dt;
        if f.life > 1.8 {
            commands.entity(e).despawn();
            continue;
        }
        f.vel.y -= GRAVITY * dt;
        let v = f.vel;
        t.translation += v * dt;
        let s = f.spin * dt;
        t.rotate(Quat::from_euler(EulerRot::XYZ, s.x, s.y, s.z));
        t.scale = Vec3::splat(((1.8 - f.life) / 0.6).clamp(0.0, 1.0));
    }
}
