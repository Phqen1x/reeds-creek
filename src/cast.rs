//! The people on the claim: Kenney's rigged Mini Characters (CC0) with their built-in animations,
//! hats and tools hung on their bones. The prospector, Abigail Reed and the hired crews all use it.
use bevy::{
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
use std::{collections::HashMap, time::Duration};

pub struct CastPlugin;

impl Plugin for CastPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load_rigs).add_systems(Update, (staff, pace, drive).chain());
    }
}

/// Character models shipped in assets/kenney/characters.
pub const CHARACTERS: [&str; 10] = [
    "character-male-a",
    "character-male-b",
    "character-male-c",
    "character-male-d",
    "character-male-e",
    "character-male-f",
    "character-female-a",
    "character-female-b",
    "character-female-c",
    "character-female-d",
];

/// Clips in the order they sit in every Mini Characters file.
const CLIPS: [&str; 25] = [
    "static", "idle", "walk", "sprint", "jump", "fall", "crouch", "sit", "drive", "die", "pick-up", "emote-yes",
    "emote-no", "holding-right", "holding-left", "holding-both", "holding-right-shoot", "holding-left-shoot",
    "holding-both-shoot", "attack-melee-right", "attack-melee-left", "attack-kick-right", "attack-kick-left",
    "interact-right", "interact-left",
];

/// Characters are 0.67 m tall as shipped; this makes them about 1.75 m.
pub const SCALE: f32 = 2.6;

struct Rig {
    graph: Handle<AnimationGraph>,
    nodes: HashMap<&'static str, AnimationNodeIndex>,
    scene: Handle<WorldAsset>,
}

#[derive(Resource)]
pub struct Rigs(HashMap<&'static str, Rig>);

fn load_rigs(mut commands: Commands, assets: Res<AssetServer>, mut graphs: ResMut<Assets<AnimationGraph>>) {
    let mut map = HashMap::new();
    for c in CHARACTERS {
        let path = format!("kenney/characters/{c}.glb");
        let clips: Vec<Handle<AnimationClip>> = (0..CLIPS.len()).map(|i| assets.load(GltfAssetLabel::Animation(i).from_asset(path.clone()))).collect();
        let (graph, idx) = AnimationGraph::from_clips(clips);
        let nodes = CLIPS.iter().copied().zip(idx).collect();
        map.insert(c, Rig { graph: graphs.add(graph), nodes, scene: assets.load(GltfAssetLabel::Scene(0).from_asset(path)) });
    }
    commands.insert_resource(Rigs(map));
}

/// What a character is doing. Change `clip` and the animation blends over.
#[derive(Component)]
pub struct Actor {
    pub model: &'static str,
    pub clip: &'static str,
    pub speed: f32,
    playing: Option<&'static str>,
    player: Option<Entity>,
}

impl Actor {
    pub fn new(model: &'static str, clip: &'static str) -> Self {
        Actor { model, clip, speed: 1.0, playing: None, player: None }
    }
}

/// Something to hang on a bone once the character has loaded: (bone name, model, local transform).
#[derive(Component, Default)]
pub struct Props(pub Vec<(&'static str, Handle<WorldAsset>, Transform)>);

/// Spawn a character. The returned entity is the feet; it faces Bevy -Z like everything else.
pub fn spawn_actor(commands: &mut Commands, rigs: &Rigs, model: &'static str, clip: &'static str, tf: Transform, props: Props) -> Entity {
    let rig = &rigs.0[model];
    commands
        .spawn((tf, Visibility::default(), Actor::new(model, clip)))
        .with_children(|p| {
            p.spawn((
                WorldAssetRoot(rig.scene.clone()),
                // the models face +Z as shipped
                Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::PI)).with_scale(Vec3::splat(SCALE)),
                props,
            ))
            .observe(on_ready);
        })
        .id()
}

fn on_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    players: Query<(), With<AnimationPlayer>>,
    props: Query<&Props>,
    mut actors: Query<&mut Actor>,
    rigs: Res<Rigs>,
) {
    let root = ready.entity;
    let Ok(owner) = parents.get(root).map(|c| c.parent()) else { return };
    let Ok(mut actor) = actors.get_mut(owner) else { return };
    for e in children.iter_descendants(root) {
        if players.contains(e) {
            commands.entity(e).insert((AnimationGraphHandle(rigs.0[actor.model].graph.clone()), AnimationTransitions::new()));
            actor.player = Some(e);
            actor.playing = None;
        }
    }
    if let Ok(p) = props.get(root) {
        for (bone, model, tf) in &p.0 {
            if let Some(b) = children.iter_descendants(root).find(|e| names.get(*e).is_ok_and(|n| n.as_str() == *bone)) {
                commands.entity(b).with_children(|c| {
                    c.spawn((WorldAssetRoot(model.clone()), *tf));
                });
            }
        }
    }
}

fn drive(mut actors: Query<&mut Actor>, mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>, rigs: Res<Rigs>) {
    for mut a in &mut actors {
        let Some(pe) = a.player else { continue };
        let Ok((mut player, mut tr)) = players.get_mut(pe) else { continue };
        let rig = &rigs.0[a.model];
        if a.playing != Some(a.clip) {
            let Some(&node) = rig.nodes.get(a.clip) else { continue };
            let once = matches!(a.clip, "jump" | "pick-up" | "emote-yes" | "emote-no");
            let anim = tr.play(&mut player, node, Duration::from_millis(180));
            if !once {
                anim.repeat();
            }
            a.playing = Some(a.clip);
        }
        let speed = a.speed;
        if let Some(&node) = rig.nodes.get(a.clip) {
            if let Some(anim) = player.animation_mut(node) {
                anim.set_speed(speed);
            }
        }
    }
}

/// Where a hat sits on the "head" bone.
pub fn hat_tf() -> Transform {
    Transform::from_xyz(0.0, 0.29, 0.0).with_scale(Vec3::splat(1.3))
}

/// A tool gripped in the right hand, on the "arm-right" bone (the arm points along -X in the rest pose).
pub fn hand_tf() -> Transform {
    Transform::from_xyz(-0.27, 0.0, -0.1).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)).with_scale(Vec3::splat(1.6))
}

/// Marks a building that needs hands: the crew shows up once the building is placed.
#[derive(Component)]
pub struct Crew(pub crate::sim::MKind);

fn staff(mut commands: Commands, q: Query<(Entity, &Crew), Added<Crew>>, rigs: Res<Rigs>, models: Res<crate::world::Models>) {
    use crate::sim::MKind;
    for (e, crew) in &q {
        let seed = e.to_bits();
        let mut rng = fastrand::Rng::with_seed(seed);
        let mut hat = || models.get(if rng.bool() { "straw_hat" } else { "cowboy_hat" });
        let jobs: Vec<(Vec3, f32, &'static str, bool)> = match crew.0 {
            MKind::DigCrew => vec![(Vec3::new(-0.95, 0.0, 0.95), 0.5, "attack-melee-right", true), (Vec3::new(0.95, 0.0, 0.95), -0.5, "attack-melee-right", true)],
            MKind::Rocker => vec![(Vec3::new(0.65, 0.0, 1.25), 0.2, "interact-right", false)],
            MKind::Depot => vec![(Vec3::new(0.45, 0.3, 0.45), 0.0, "idle", false)],
            _ => vec![],
        };
        let mut rng = fastrand::Rng::with_seed(seed ^ 0x9e37);
        for (pos, yaw, clip, pick) in jobs {
            let model = CHARACTERS[rng.usize(..CHARACTERS.len())];
            let mut props = vec![("head", hat(), hat_tf())];
            if pick {
                props.push(("arm-right", models.get("survival/tool-pickaxe"), hand_tf()));
            }
            let tf = Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)).with_scale(Vec3::splat(0.85));
            let w = spawn_actor(&mut commands, &rigs, model, clip, tf, Props(props));
            commands.entity(w).insert(Worker(0.8 + rng.f32() * 0.4));
            commands.entity(e).add_child(w);
        }
    }
}

/// A hired hand; the number is how fast they work.
#[derive(Component)]
pub struct Worker(f32);

fn pace(mut q: Query<(&Worker, &mut Actor), Added<Worker>>) {
    for (w, mut a) in &mut q {
        a.speed = w.0;
    }
}
