//! Reed's Creek: The Carolina Gold Works.
//! Dig a finite mountain, belt it through crushers and washers, smelt the gold and ship it to the Charlotte Mint.
mod cast;
mod fac;
mod physics;
mod play;
mod player;
mod sim;
mod ui;
mod view;
mod world;

use bevy::prelude::*;
use bevy::window::WindowResolution;
use fac::{Bld, Bot, Ev, Factory};
use serde::{Deserialize, Serialize};
use sim::{Econ, Mountain};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Resource, Clone)]
pub struct Args {
    pub fresh: bool,
    pub shots: Option<PathBuf>,
    pub bot_secs: Option<f32>,
    pub warp_min: f32,
    pub speed: f32,
    pub no_save: bool,
}

impl Args {
    pub fn headless(&self) -> bool {
        self.shots.is_some() || self.bot_secs.is_some()
    }
}

fn parse_args() -> Args {
    let mut a = Args { fresh: false, shots: None, bot_secs: None, warp_min: 0.0, speed: 1.0, no_save: false };
    let v: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < v.len() {
        let next = |i: usize| v.get(i + 1).cloned().unwrap_or_default();
        match v[i].as_str() {
            "--fresh" => a.fresh = true,
            "--no-save" => a.no_save = true,
            "--shots" => {
                a.shots = Some(PathBuf::from(next(i)));
                a.no_save = true;
                a.fresh = true;
                i += 1;
            }
            "--bot" => {
                a.bot_secs = next(i).parse().ok();
                a.no_save = true;
                a.fresh = true;
                i += 1;
            }
            "--warp" => {
                a.warp_min = next(i).parse().unwrap_or(0.0);
                i += 1;
            }
            "--speed" => {
                a.speed = next(i).parse().unwrap_or(1.0);
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    a
}

/// Everything that changes while playing.
#[derive(Resource)]
pub struct Game {
    pub econ: Econ,
    pub m: Mountain,
    pub f: Factory,
    pub play_time: f64,
    pub save_t: f32,
    pub bot: Option<Bot>,
    pub bot_t: f32,
    pub bot_logged: usize,
}

/// Simulation events: filled by the fixed-rate sim, handed to the frame's systems once.
#[derive(Resource, Default)]
pub struct Evs {
    pending: Vec<Ev>,
    pub frame: Vec<Ev>,
}

#[derive(Serialize, Deserialize)]
struct SaveFile {
    econ: Econ,
    heights_mm: Vec<u16>,
    dug_vol: f64,
    dug_oz: f64,
    blds: Vec<Bld>,
    wagon_t: f32,
    play_time: f64,
}

pub fn save_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("reeds-creek").join("save.json")
}

pub fn save_game(g: &Game, args: &Args) {
    if args.no_save {
        return;
    }
    let s = SaveFile {
        econ: g.econ.clone(),
        heights_mm: g.m.h.iter().map(|h| (h * 1000.0).round().clamp(0.0, 65535.0) as u16).collect(),
        dug_vol: g.m.dug_vol,
        dug_oz: g.m.dug_oz,
        blds: g.f.blds.values().cloned().collect(),
        wagon_t: g.f.wagon_t,
        play_time: g.play_time,
    };
    let p = save_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(txt) = serde_json::to_string(&s) {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, txt).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
}

fn new_game() -> Game {
    Game { econ: Econ::default(), m: Mountain::new(), f: Factory::starting(), play_time: 0.0, save_t: 0.0, bot: None, bot_t: 0.0, bot_logged: 0 }
}

fn load_game(args: &Args) -> Game {
    let mut g = new_game();
    if args.fresh {
        return g;
    }
    let Ok(txt) = std::fs::read_to_string(save_path()) else { return g };
    let Ok(s) = serde_json::from_str::<SaveFile>(&txt) else { return g };
    if s.heights_mm.len() != g.m.h.len() {
        return g;
    }
    g.econ = s.econ;
    g.econ.tech.resize(sim::N_TECH, 0);
    for (h, mm) in g.m.h.iter_mut().zip(&s.heights_mm) {
        *h = *mm as f32 / 1000.0;
    }
    g.m.dug_vol = s.dug_vol;
    g.m.dug_oz = s.dug_oz;
    g.f.blds.clear();
    for b in s.blds {
        g.f.place(b.kind, b.tile, b.dir);
        let nb = g.f.blds.get_mut(&b.tile).unwrap();
        nb.store_ingot = b.store_ingot;
        nb.store_loose = b.store_loose;
    }
    g.f.wagon_t = s.wagon_t;
    g.play_time = s.play_time;
    g
}

/// Run the scripted owner for `minutes` of game time before the window opens.
fn warp(g: &mut Game, minutes: f32) {
    let mut bot = Bot::default();
    let mut ev = vec![];
    let dt = 1.0 / 30.0;
    for _ in 0..(minutes * 60.0) as usize {
        bot.tick(&mut g.f, &mut g.econ, &g.m);
        for _ in 0..30 {
            g.f.step(dt, &mut g.econ, &mut g.m, &mut ev);
        }
        ev.clear();
    }
    g.play_time += minutes as f64 * 60.0;
    for s in ["welcome", "crew", "rocker", "depot", "first_ship"] {
        g.econ.flag(s);
    }
}

/// Pick Wayland only when its socket actually answers; otherwise fall back to X11.
/// winit chooses Wayland whenever WAYLAND_DISPLAY is set and panics (NoCompositor) if the
/// socket can't be reached, which happens inside a snap whose runtime dir is private.
#[cfg(target_os = "linux")]
fn pick_window_system() {
    use std::os::unix::{fs::MetadataExt, net::UnixStream};
    use std::path::PathBuf;
    let x11 = |why: &str| {
        // SAFETY: called first thing in main, before any other thread exists.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
        eprintln!("reeds-creek: using X11 ({why})");
    };
    if std::env::var_os("REEDS_CREEK_X11").is_some() {
        return x11("REEDS_CREEK_X11 is set");
    }
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return;
    }
    let Some(name) = std::env::var_os("WAYLAND_DISPLAY").map(PathBuf::from) else { return };
    let mut tries = Vec::new();
    if name.is_absolute() {
        tries.push(name.clone());
    } else {
        if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
            tries.push(rt.join(&name));
            if let Some(real) = rt.to_str().and_then(|r| r.split("/snap.").next()) {
                tries.push(PathBuf::from(real).join(&name));
            }
        }
        if let Ok(m) = std::fs::metadata("/proc/self") {
            tries.push(PathBuf::from(format!("/run/user/{}", m.uid())).join(&name));
        }
    }
    for path in &tries {
        match UnixStream::connect(path) {
            Ok(_) => {
                // SAFETY: as above, still single-threaded.
                unsafe { std::env::set_var("WAYLAND_DISPLAY", path) };
                eprintln!("reeds-creek: using Wayland at {}", path.display());
                return;
            }
            Err(e) => eprintln!("reeds-creek: Wayland socket {} not usable: {e}", path.display()),
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        x11("no reachable Wayland socket");
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    pick_window_system();
    let args = parse_args();
    let mut game = load_game(&args);
    if args.warp_min > 0.0 {
        warp(&mut game, args.warp_min);
    }
    if args.bot_secs.is_some() {
        game.bot = Some(Bot::default());
    }
    let (w, h) = if args.headless() { (1280, 720) } else { (1600, 900) };
    let mut app = App::new();
    app.insert_resource(ClearColor(world::SKY))
        .insert_resource(GlobalAmbientLight { color: Color::srgb(0.85, 0.9, 1.0), brightness: 520.0, ..default() })
        .insert_resource(Time::<Fixed>::from_hz(30.0))
        .insert_resource(game)
        .insert_resource(args.clone())
        .init_resource::<Evs>()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Reed's Creek: The Carolina Gold Works".into(),
                        resolution: WindowResolution::new(w, h),
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin { file_path: asset_dir(), ..default() }),
        )
        .add_plugins((cast::CastPlugin, physics::PhysicsPlugin, world::WorldPlugin, view::ViewPlugin, player::PlayerPlugin, play::PlayPlugin, ui::UiPlugin))
        .add_systems(Startup, set_speed)
        .add_systems(FixedUpdate, sim_step)
        .add_systems(PreUpdate, hand_out_events)
        .add_systems(Update, autosave);
    app.run();
}

fn set_speed(mut t: ResMut<Time<Virtual>>, args: Res<Args>) {
    t.set_max_delta(Duration::from_millis(if args.speed > 1.0 { 4000 } else { 250 }));
    t.set_relative_speed(args.speed.max(0.01));
}

/// Assets sit next to the executable in a release zip, or in the crate when run with cargo.
fn asset_dir() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("assets");
            if p.is_dir() {
                return p.to_string_lossy().into_owned();
            }
        }
    }
    "assets".into()
}

fn sim_step(mut g: ResMut<Game>, time: Res<Time>, mut evs: ResMut<Evs>, args: Res<Args>, mut exit: MessageWriter<AppExit>) {
    let dt = time.delta_secs();
    let g = &mut *g;
    g.f.step(dt, &mut g.econ, &mut g.m, &mut evs.pending);
    g.play_time += dt as f64;
    if let Some(bot) = g.bot.as_mut() {
        g.bot_t += dt;
        if g.bot_t >= 1.0 {
            g.bot_t -= 1.0;
            bot.tick(&mut g.f, &mut g.econ, &g.m);
            let assay: Vec<u64> = g.f.all_items().filter(|(_, i)| i.load.tag == 1).map(|(_, i)| i.id).collect();
            for id in assay {
                g.f.assay(id, &mut g.econ);
            }
            while g.bot_logged < bot.log.len() {
                let s = g.play_time as u32;
                println!("{:>3}:{:02} {}", s / 60, s % 60, bot.log[g.bot_logged]);
                g.bot_logged += 1;
            }
        }
        if let Some(limit) = args.bot_secs {
            if g.play_time as f32 >= limit && args.shots.is_none() && g.bot.is_some() {
                println!(
                    "BOT DONE t={:.0}s cash={} shipped={} nuggets={} mountain={:.1}% buildings={}",
                    g.play_time,
                    sim::money(g.econ.cash),
                    sim::oz_str(g.econ.shipped_oz),
                    g.econ.nuggets,
                    g.m.remaining_frac() * 100.0,
                    g.f.blds.len()
                );
                exit.write(AppExit::Success);
                g.bot = None;
            }
        }
    }
}

fn hand_out_events(mut evs: ResMut<Evs>) {
    let p = std::mem::take(&mut evs.pending);
    evs.frame = p;
}

fn autosave(mut game: ResMut<Game>, time: Res<Time<Real>>, args: Res<Args>, mut exit: MessageReader<AppExit>) {
    game.save_t += time.delta_secs();
    if game.save_t > 20.0 || exit.read().next().is_some() {
        game.save_t = 0.0;
        save_game(&game, &args);
    }
}
