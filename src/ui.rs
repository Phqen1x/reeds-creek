//! HUD, build bar, research ledger, letters from Abigail Reed, tooltips and floating numbers.
use crate::fac::{tile_center, Ev, Status};
use crate::play::{Build, Hover};
use crate::sim::{self, mdef, money, oz_str, tdef, tons_str, Kind, MKind, Tech, Tree, CONTRACTS, MACHINES, N_TECH, STRATA, TECHS};
use crate::view::play;
use crate::world::{MainCam, Sfx};
use crate::{Args, Evs, Game};
use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::Pressed,
    ui_widgets::{observe, Activate, Button},
};
use std::collections::VecDeque;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiState>()
            .init_resource::<Floats>()
            .add_systems(PreStartup, load_fonts)
            .add_systems(Startup, build_hud)
            .add_systems(Update, (pointer_check, story, hud, build_bar, tooltip, tech_panel, letters, toasts, floats).chain().after(crate::play::PlaySet));
    }
}

#[derive(Resource)]
pub struct Fonts {
    pub reg: Handle<Font>,
    pub bold: Handle<Font>,
}

#[derive(Resource, Default)]
pub struct UiState {
    pub pointer_over_ui: bool,
    pub right_cancels: bool,
    pub tech_open: bool,
    /// what a click or E does right now, shown under the crosshair
    pub prompt: String,
    toasts: VecDeque<(String, f32)>,
    letters: VecDeque<String>,
    letter: Option<String>,
    letter_t: f32,
    deepest: usize,
    deep_t: f32,
}

impl UiState {
    pub fn toast(&mut self, s: String) {
        if self.toasts.back().is_some_and(|(t, _)| *t == s) {
            return;
        }
        self.toasts.push_back((s, 0.0));
        while self.toasts.len() > 3 {
            self.toasts.pop_front();
        }
    }
    pub fn fold_letter(&mut self) {
        self.letter = None;
    }
    fn letter(&mut self, id: &str) {
        self.letters.push_back(id.into());
    }
}

/// World-anchored floating text: cash from the wagon, nuggets, spills.
#[derive(Resource, Default)]
pub struct Floats {
    list: Vec<(Vec3, String, u8, f32, Option<Entity>)>,
}

impl Floats {
    pub fn add(&mut self, at: Vec3, text: String, kind: u8) {
        self.list.push((at, text, kind, 0.0, None));
    }
}

#[derive(Component)]
struct CashText;
#[derive(Component)]
struct SubText;
#[derive(Component)]
struct EraText;
#[derive(Component)]
struct MoundText;
#[derive(Component)]
struct MoundBar;
#[derive(Component)]
struct MoundSub;
#[derive(Component)]
struct ContractTitle;
#[derive(Component)]
struct ContractText;
#[derive(Component)]
struct ContractBar;
#[derive(Component)]
struct WagonText;
#[derive(Component)]
struct WagonBar;
#[derive(Component)]
struct LetterCard;
#[derive(Component)]
struct LetterSubject;
#[derive(Component)]
struct LetterBody;
#[derive(Component)]
struct ToastText;
#[derive(Component)]
struct Tip;
#[derive(Component)]
struct TipText;
#[derive(Component)]
struct BuildBtn(MKind);
#[derive(Component)]
struct BuildName(MKind);
#[derive(Component)]
struct BuildCost(MKind);
#[derive(Component)]
struct ModeText;
#[derive(Component)]
struct TechPanel;
#[derive(Component)]
struct TechBtn(Tech);
#[derive(Component)]
struct TechTitle(Tech);
#[derive(Component)]
struct TechInfo(Tech);
#[derive(Component)]
struct ContractRow(usize);
#[derive(Component)]
struct LedgerHead;
#[derive(Component)]
struct Blocks;
#[derive(Component)]
struct FloatText;
#[derive(Component)]
struct Crosshair;
#[derive(Component)]
struct PromptText;
#[derive(Component)]
struct PromptBox;

const PANEL: Color = Color::srgba(0.13, 0.09, 0.06, 0.86);
const PAPER: Color = Color::srgba(0.93, 0.87, 0.74, 0.96);
const INK: Color = Color::srgb(0.2, 0.13, 0.08);
const GOLD: Color = Color::srgb(1.0, 0.8, 0.32);
const CREAM: Color = Color::srgb(0.96, 0.92, 0.82);
const DIM: Color = Color::srgb(0.68, 0.62, 0.52);
const GOOD: Color = Color::srgb(0.55, 0.9, 0.45);
const BAD: Color = Color::srgb(1.0, 0.45, 0.35);
const EDGE: Color = Color::srgb(0.55, 0.4, 0.22);

fn load_fonts(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Fonts { reg: assets.load("fonts/DejaVuSerif.ttf"), bold: assets.load("fonts/DejaVuSerif-Bold.ttf") });
}

fn tf(f: &Handle<Font>, px: f32) -> TextFont {
    TextFont { font: f.clone().into(), font_size: FontSize::Px(px), ..default() }
}

fn panel(left: Option<f32>, right: Option<f32>, top: f32, width: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: left.map(px).unwrap_or(Val::Auto),
        right: right.map(px).unwrap_or(Val::Auto),
        top: px(top),
        width: px(width),
        padding: UiRect::axes(px(14), px(10)),
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        border: UiRect::all(px(2)),
        border_radius: BorderRadius::all(px(8)),
        ..default()
    }
}

fn bar(marker: impl Component, color: Color) -> impl Bundle {
    (
        Node { width: percent(100), height: px(8), border_radius: BorderRadius::all(px(4)), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
        children![(marker, Node { width: percent(0), height: percent(100), border_radius: BorderRadius::all(px(4)), ..default() }, BackgroundColor(color))],
    )
}

fn build_hud(mut commands: Commands, fonts: Res<Fonts>) {
    let (r, b) = (&fonts.reg, &fonts.bold);
    // purse, top left
    commands.spawn((
        Blocks,
        Hovered::default(),
        panel(Some(14.0), None, 12.0, 340.0),
        BackgroundColor(PANEL),
        BorderColor::all(EDGE),
        children![
            (CashText, Text::new("$0"), tf(b, 34.0), TextColor(GOLD), TextShadow::default()),
            (SubText, Text::new(""), tf(r, 15.0), TextColor(CREAM)),
            (EraText, Text::new(""), tf(r, 14.0), TextColor(DIM)),
        ],
    ));
    // the mound, top centre
    commands.spawn((
        Node { position_type: PositionType::Absolute, top: px(12), width: percent(100), justify_content: JustifyContent::Center, ..default() },
        Pickable::IGNORE,
        children![(
            Blocks,
            Hovered::default(),
            Node {
                width: px(400),
                padding: UiRect::axes(px(14), px(8)),
                flex_direction: FlexDirection::Column,
                row_gap: px(4),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
            BorderColor::all(EDGE),
            children![
                (MoundText, Text::new(""), tf(b, 15.0), TextColor(CREAM)),
                bar(MoundBar, Color::srgb(0.74, 0.36, 0.18)),
                (MoundSub, Text::new(""), tf(r, 13.0), TextColor(DIM)),
            ],
        )],
    ));
    // Mint contract and wagon, top right
    commands.spawn((
        Blocks,
        Hovered::default(),
        panel(None, Some(14.0), 12.0, 320.0),
        BackgroundColor(PANEL),
        BorderColor::all(EDGE),
        children![
            (ContractTitle, Text::new(""), tf(b, 15.0), TextColor(GOLD)),
            (ContractText, Text::new(""), tf(r, 13.0), TextColor(CREAM)),
            bar(ContractBar, GOLD),
            (WagonText, Text::new(""), tf(r, 13.0), TextColor(DIM)),
            bar(WagonBar, Color::srgb(0.6, 0.5, 0.35)),
        ],
    ));
    // letter from Abigail, left
    commands.spawn((
        LetterCard,
        Blocks,
        Hovered::default(),
        Button,
        Node {
            position_type: PositionType::Absolute,
            left: px(14),
            top: px(128),
            width: px(340),
            padding: UiRect::all(px(14)),
            flex_direction: FlexDirection::Column,
            row_gap: px(6),
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        BackgroundColor(PAPER),
        BorderColor::all(Color::srgb(0.6, 0.47, 0.3)),
        Visibility::Hidden,
        observe(|_a: On<Activate>, mut ui: ResMut<UiState>| {
            ui.letter = None;
        }),
        children![
            (LetterSubject, Text::new(""), tf(b, 16.0), TextColor(INK), Pickable::IGNORE),
            (LetterBody, Text::new(""), tf(r, 14.0), TextColor(INK), Pickable::IGNORE),
            (Text::new("- Abigail Reed      [F] fold the letter away"), tf(r, 12.0), TextColor(Color::srgb(0.45, 0.35, 0.25)), Pickable::IGNORE),
        ],
    ));
    // toast line
    commands.spawn((
        Node { position_type: PositionType::Absolute, bottom: px(112), width: percent(100), justify_content: JustifyContent::Center, ..default() },
        Pickable::IGNORE,
        children![(ToastText, Text::new(""), tf(b, 17.0), TextColor(CREAM), TextShadow::default(), Pickable::IGNORE)],
    ));
    // crosshair and the action prompt under it
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Crosshair,
                Node { width: px(6), height: px(6), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(3)), ..default() },
                BackgroundColor(Color::srgba(1.0, 0.97, 0.9, 0.9)),
                BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                Pickable::IGNORE,
            ),
            (
                Node { position_type: PositionType::Absolute, top: percent(60), width: percent(100), justify_content: JustifyContent::Center, ..default() },
                Pickable::IGNORE,
                children![(
                    PromptBox,
                    Node { padding: UiRect::axes(px(12), px(5)), border_radius: BorderRadius::all(px(6)), ..default() },
                    BackgroundColor(Color::srgba(0.08, 0.06, 0.04, 0.72)),
                    Visibility::Hidden,
                    Pickable::IGNORE,
                    children![(PromptText, Text::new(""), tf(b, 15.0), TextColor(CREAM), Pickable::IGNORE)],
                )],
            ),
        ],
    ));
    // tooltip
    commands.spawn((
        Tip,
        Node {
            position_type: PositionType::Absolute,
            max_width: px(320),
            padding: UiRect::axes(px(10), px(7)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.08, 0.06, 0.04, 0.9)),
        GlobalZIndex(20),
        Pickable::IGNORE,
        Visibility::Hidden,
        children![(TipText, Text::new(""), tf(r, 13.0), TextColor(CREAM), Pickable::IGNORE)],
    ));
    // build bar
    let bar_root = commands
        .spawn((
            Blocks,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                bottom: px(0),
                width: percent(100),
                height: px(104),
                padding: UiRect::axes(px(10), px(8)),
                column_gap: px(6),
                align_items: AlignItems::Stretch,
                ..default()
            },
            BackgroundColor(Color::srgba(0.1, 0.07, 0.05, 0.9)),
        ))
        .id();
    for d in MACHINES.iter() {
        let k = d.kind;
        let btn = commands
            .spawn((
                BuildBtn(k),
                Button,
                Hovered::default(),
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::SpaceBetween,
                    padding: UiRect::all(px(6)),
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.05)),
                BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.12)),
                observe(move |_a: On<Activate>, mut build: ResMut<Build>, game: Res<Game>, mut ui: ResMut<UiState>, mut commands: Commands, sfx: Res<Sfx>| {
                    if game.econ.machine_ok(k) {
                        build.mode = if build.mode == Some(k) { None } else { Some(k) };
                        build.demolish = false;
                        ui.tech_open = false;
                    } else {
                        play(&mut commands, &sfx, "deny");
                        ui.toast(format!("Research {} first (T)", tdef(mdef(k).needs.unwrap()).name));
                    }
                }),
            ))
            .with_children(|p| {
                p.spawn((Text::new(d.key), tf(b, 12.0), TextColor(DIM), Pickable::IGNORE));
                p.spawn((BuildName(k), Text::new(d.name), tf(b, 13.0), TextColor(CREAM), Pickable::IGNORE));
                p.spawn((BuildCost(k), Text::new(money(d.cost)), tf(r, 11.5), TextColor(GOLD), Pickable::IGNORE));
            })
            .id();
        commands.entity(bar_root).add_child(btn);
    }
    let tools = commands
        .spawn((
            Node { width: px(150), flex_direction: FlexDirection::Column, row_gap: px(4), justify_content: JustifyContent::Center, ..default() },
            Pickable::IGNORE,
        ))
        .with_children(|p| {
            for (label, act) in [("Research ledger  (T)", 0u8), ("Mallet  (X)", 1), ("Rotate  (R)", 2)] {
                p.spawn((
                    Button,
                    Hovered::default(),
                    Node { padding: UiRect::axes(px(8), px(4)), border: UiRect::all(px(1)), border_radius: BorderRadius::all(px(4)), ..default() },
                    BorderColor::all(EDGE),
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.04)),
                    observe(move |_a: On<Activate>, mut ui: ResMut<UiState>, mut build: ResMut<Build>| match act {
                        0 => {
                            ui.tech_open = !ui.tech_open;
                            build.mode = None;
                        }
                        1 => {
                            build.demolish = !build.demolish;
                            build.mode = None;
                        }
                        _ => build.dir = (build.dir + 1) % 4,
                    }),
                    children![(Text::new(label), tf(r, 12.0), TextColor(CREAM), Pickable::IGNORE)],
                ));
            }
            p.spawn((ModeText, Text::new(""), tf(r, 11.0), TextColor(DIM), Pickable::IGNORE));
        })
        .id();
    commands.entity(bar_root).add_child(tools);
    build_ledger(&mut commands, &fonts);
}

fn build_ledger(commands: &mut Commands, fonts: &Fonts) {
    let (r, b) = (&fonts.reg, &fonts.bold);
    let overlay = commands
        .spawn((
            TechPanel,
            Blocks,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                top: px(0),
                bottom: px(104),
                width: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.015, 0.01, 0.55)),
            GlobalZIndex(10),
            Visibility::Hidden,
        ))
        .id();
    let book = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(18)),
                row_gap: px(10),
                border: UiRect::all(px(3)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BackgroundColor(PAPER),
            BorderColor::all(Color::srgb(0.45, 0.3, 0.15)),
        ))
        .id();
    commands.entity(overlay).add_child(book);
    let head = commands
        .spawn((
            Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::End, column_gap: px(30), ..default() },
            children![
                (Text::new("REED'S CREEK GOLD WORKS  -  LEDGER"), tf(b, 24.0), TextColor(INK)),
                (LedgerHead, Text::new(""), tf(b, 17.0), TextColor(Color::srgb(0.5, 0.33, 0.05))),
            ],
        ))
        .id();
    let row = commands.spawn(Node { column_gap: px(16), align_items: AlignItems::Start, ..default() }).id();
    for (tree, title) in [(Tree::Engineering, "Industrial Engineering  (paid in $)"), (Tree::Assay, "Metallurgy & Assay  (paid in nuggets)")] {
        let col = commands
            .spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(5), width: px(if tree == Tree::Engineering { 520.0 } else { 270.0 }), flex_wrap: FlexWrap::Wrap, ..default() })
            .with_children(|c| {
                c.spawn((Text::new(title), tf(b, 15.0), TextColor(INK)));
                let grid = Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(6),
                    row_gap: px(5),
                    ..default()
                };
                c.spawn(grid).with_children(|g| {
                    for d in TECHS.iter().filter(|d| d.tree == tree) {
                        let t = d.id;
                        g.spawn((
                            TechBtn(t),
                            Button,
                            Hovered::default(),
                            Node {
                                width: px(255),
                                flex_direction: FlexDirection::Column,
                                padding: UiRect::axes(px(8), px(5)),
                                row_gap: px(1),
                                border: UiRect::all(px(2)),
                                border_radius: BorderRadius::all(px(5)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.04)),
                            BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.2)),
                            observe(move |_a: On<Activate>, mut game: ResMut<Game>, mut commands: Commands, sfx: Res<Sfx>, mut ui: ResMut<UiState>| {
                                if game.econ.buy(t) {
                                    play(&mut commands, &sfx, "buy");
                                    if t == Tech::Tailings {
                                        ui.toast("The slag pile is re-washed: half the lost gold comes back".into());
                                    }
                                } else {
                                    play(&mut commands, &sfx, "deny");
                                }
                            }),
                        ))
                        .with_children(|bt| {
                            bt.spawn((TechTitle(t), Text::new(d.name), tf(b, 14.0), TextColor(INK), Pickable::IGNORE));
                            bt.spawn((Text::new(d.desc), tf(r, 12.0), TextColor(Color::srgb(0.35, 0.27, 0.18)), Pickable::IGNORE));
                            bt.spawn((TechInfo(t), Text::new(""), tf(b, 12.0), TextColor(Color::srgb(0.5, 0.33, 0.05)), Pickable::IGNORE));
                        });
                    }
                });
            })
            .id();
        commands.entity(row).add_child(col);
    }
    let contracts = commands
        .spawn(Node { flex_direction: FlexDirection::Column, row_gap: px(6), width: px(250), ..default() })
        .with_children(|c| {
            c.spawn((Text::new("Charlotte Mint Contracts"), tf(b, 15.0), TextColor(INK)));
            for (i, k) in CONTRACTS.iter().enumerate() {
                c.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(px(8), px(5)),
                        border: UiRect::all(px(2)),
                        border_radius: BorderRadius::all(px(5)),
                        ..default()
                    },
                    BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.2)),
                    children![
                        (Text::new(format!("{}  -  {}", k.name, oz_str(k.oz))), tf(b, 13.0), TextColor(INK)),
                        (Text::new(k.reward), tf(r, 12.0), TextColor(Color::srgb(0.35, 0.27, 0.18))),
                        (ContractRow(i), Text::new(""), tf(b, 12.0), TextColor(Color::srgb(0.5, 0.33, 0.05))),
                    ],
                ));
            }
            c.spawn((
                Text::new("Ship gold to the Mint to fill each contract. Each one rewards the whole works."),
                tf(r, 12.0),
                TextColor(Color::srgb(0.35, 0.27, 0.18)),
            ));
        })
        .id();
    commands.entity(row).add_child(contracts);
    let foot = commands.spawn((Text::new("Click to buy  |  T or Esc to close"), tf(r, 13.0), TextColor(Color::srgb(0.4, 0.3, 0.2)))).id();
    commands.entity(book).add_children(&[head, row, foot]);
}

fn pointer_check(
    q: Query<(&Hovered, &InheritedVisibility), With<Blocks>>,
    mut ui: ResMut<UiState>,
    player: Res<crate::player::Player>,
    mut cross: Single<&mut Visibility, With<Crosshair>>,
    mut prompt: Single<&mut Text, With<PromptText>>,
    mut pbox: Single<&mut Visibility, (With<PromptBox>, Without<Crosshair>)>,
) {
    **pbox = if ui.prompt.is_empty() || ui.tech_open { Visibility::Hidden } else { Visibility::Inherited };
    ui.pointer_over_ui = !player.captured && q.iter().any(|(h, v)| h.get() && v.get());
    **cross = if player.captured && !player.third { Visibility::Inherited } else { Visibility::Hidden };
    if prompt.0 != ui.prompt {
        prompt.0 = ui.prompt.clone();
    }
}

pub fn era(e: &sim::Econ, play_min: f64) -> (&'static str, u32) {
    let (name, base, next) = if e.has(Tech::DeepDredging) {
        ("Industrial Era", 1840, 1850)
    } else if e.has(Tech::HardRock) {
        ("Hard Rock Era", 1831, 1839)
    } else if e.has(Tech::SteamPower) {
        ("Steam Era", 1825, 1830)
    } else {
        ("Placer Era", 1799, 1824)
    };
    (name, (base + (play_min / 6.0) as u32).min(next))
}

/// Letters and toasts triggered by what happened.
fn story(mut game: ResMut<Game>, evs: Res<Evs>, mut ui: ResMut<UiState>, time: Res<Time<Real>>, args: Res<Args>) {
    let g = &mut *game;
    let e = &mut g.econ;
    let mut wants: Vec<&str> = vec![];
    wants.push("welcome");
    if g.f.blds.values().any(|b| b.kind.is_digger()) {
        wants.push("crew");
    }
    if g.f.blds.values().any(|b| b.kind.is_washer()) {
        wants.push("rocker");
    }
    if e.shipped_oz > 0.0 {
        wants.push("first_ship");
    }
    if e.has(Tech::SteamPower) {
        wants.push("steam");
    }
    if e.has(Tech::HardRock) {
        wants.push("hardrock");
    }
    if e.has(Tech::Quicksilver) {
        wants.push("quicksilver");
    }
    if g.f.blds.values().any(|b| b.status == Status::TooHard) {
        wants.push("too_hard");
    }
    if g.f.blds.values().any(|b| b.status == Status::Exhausted) {
        wants.push("exhausted");
    }
    ui.deep_t += time.delta_secs();
    if ui.deep_t > 1.0 {
        ui.deep_t = 0.0;
        let m = &g.m;
        ui.deepest = (0..m.h.len()).filter(|&i| m.h[i] < m.orig[i] - 0.02).filter_map(|i| m.surface_stratum(i)).max().unwrap_or(0);
    }
    if ui.deepest >= 1 {
        wants.push("clay");
    }
    if ui.deepest >= 2 {
        wants.push("quartz");
    }
    if ui.deepest >= 3 {
        wants.push("sulfide");
    }
    if ui.deepest >= 4 {
        wants.push("bedrock");
    }
    for ev in &evs.frame {
        match ev {
            Ev::Ping { .. } => wants.push("ping"),
            Ev::Spill { .. } => wants.push("spill"),
            Ev::Contract(i) => {
                let s: &'static str = ["contract0", "contract1", "contract2", "contract3"][*i];
                wants.push(s);
                ui.toast(format!("Contract filled: {}! {}", CONTRACTS[*i].name, CONTRACTS[*i].reward));
            }
            Ev::Ship { oz, cash, .. } => ui.toast(format!("The wagon took {} to the Charlotte Mint: +{}", oz_str(*oz), money(*cash))),
            _ => {}
        }
    }
    if args.shots.is_some() && args.warp_min > 0.0 {
        return;
    }
    for w in wants {
        if e.flag(w) {
            ui.letter(w);
        }
    }
}

fn letter_text(id: &str) -> (&'static str, &'static str) {
    match id {
        "welcome" => ("Little Meadow Creek, 1799", "Brother, the claim is ours and the red mound holds the gold. Walk up to it (WASD, Shift to run) and hold the mouse button on the loose dirt to pan. When you have $35, press 2 for a Dig Crew, look at the foot of the mound and click. The arrow shows where the dirt comes out. Find me by the assay office door when you want the ledger."),
        "crew" => ("The crew is digging", "Now give the dirt somewhere to go. Lay Wooden Flumes (1, drag to draw a line) from the crew's front, and put a Log Rocker (3) on the line to wash out the gold."),
        "rocker" => ("Wash, then ship", "Run the rocker's front out along flumes to the Mint Depot by the road. A wagon leaves for the Charlotte Mint every 40 seconds with whatever sits in the depot. Watch the flumes: a load that runs off an open end is lost."),
        "first_ship" => ("Our first gold at the Mint!", "Press T to open the ledger. Steam Power buys us a shovel that bites hard rock and a trommel that eats clay. A Smelter (4) before the depot pours ingots, which sell for the full Mint price."),
        "clay" => ("Red clay", "We're into the saprolite. It's richer, but sticky: a rocker takes three times as long on clay. A Trommel Washer handles it fine."),
        "steam" => ("Steam!", "The Steam Shovel (6) reaches further and digs down through quartz and sulfide. The Trommel (7) washes clay without choking. Swap them in where the crews have stalled."),
        "too_hard" => ("The crews hit rock", "A red lamp means a machine is stuck. The crews can't dig the quartz under the clay; only steam can. Hover a machine to see what's wrong."),
        "exhausted" => ("Out of reach", "A digger has scraped clean everything it can reach. Demolish it (X, half refund) and set it closer to the face."),
        "quartz" => ("The quartz vein", "Quartz boulders hold most of the vein's gold, but they bounce off a washer's screens. Research Hard Rock Mining for a Stamp Mill to crush them first."),
        "hardrock" => ("Stamps and arches", "Put the Stamp Mill (8) on the line before the washer. An Induction Arch (9) on a flume rings for rich boulders: click a glowing one to chip a specimen nugget for the assayer."),
        "ping" => ("The bell rang!", "That boulder is rich. Click it while it rides the flume for a specimen nugget. Nuggets pay for Metallurgy & Assay research."),
        "sulfide" => ("Black sulfide ore", "The gold here is locked in sulfide, and plain washers lose most of it. Quicksilver Amalgamation (nuggets) gives us tables that catch it."),
        "quicksilver" => ("Quicksilver tables", "The Amalgam Table (0) recovers 90% and handles sulfide. Mind the price; it's worth it on the main line."),
        "bedrock" => ("Motherlode bedrock", "We've reached the bedrock. Only a Bucket Dredge (Deep Dredging) can chew it, and the boulders down here carry three specimen nuggets each."),
        "spill" => ("A spill!", "A load ran off the end of a flume and washed into the tailings. Point every flume into another flume or a machine."),
        "contract0" => ("Federal Assay Seal", "The Mint stamped our first delivery. Our gold now sells for 25% more."),
        "contract1" => ("A railroad spur", "The Bulk Order is filled and the company has laid a spur to the claim. The Mint wagon now runs three times as often."),
        "contract2" => ("Cornish engineers", "With the Mint Reserve filled, a crew of Cornish engineers has come to tune every machine: 25% faster across the works."),
        "contract3" => ("National Coinage", "The Charlotte Mint is striking coin from Reed's Creek gold. The Motherlode Charter adds 50% to every ounce."),
        "assayed" => ("", ""),
        _ => ("", ""),
    }
}

#[allow(clippy::type_complexity)]
fn hud(
    game: Res<Game>,
    mut texts: ParamSet<(
        Single<&mut Text, With<CashText>>,
        Single<&mut Text, With<SubText>>,
        Single<&mut Text, With<EraText>>,
        Single<&mut Text, With<MoundText>>,
        Single<&mut Text, With<MoundSub>>,
        Single<&mut Text, With<ContractTitle>>,
        Single<&mut Text, With<ContractText>>,
        Single<&mut Text, With<WagonText>>,
    )>,
    mut bars: ParamSet<(Single<&mut Node, With<MoundBar>>, Single<&mut Node, With<ContractBar>>, Single<&mut Node, With<WagonBar>>)>,
    ui: Res<UiState>,
) {
    let e = &game.econ;
    let m = &game.m;
    texts.p0().0 = money(e.cash);
    texts.p1().0 = format!("{} specimen nuggets  |  {} shipped", e.nuggets, oz_str(e.shipped_oz));
    let (era_name, year) = era(e, game.play_time / 60.0);
    texts.p2().0 = format!("{year}  |  {era_name}");
    let left = m.remaining_frac();
    texts.p3().0 = format!("REED'S CREEK MOUND  -  {:.1}% left", left * 100.0);
    texts.p4().0 = format!(
        "{} of ore, {} of gold still in the ground  |  deepest: {}",
        tons_str(sim::TOTAL_TONS * left),
        oz_str(sim::TOTAL_OZ - m.dug_oz),
        STRATA[ui.deepest]
    );
    bars.p0().width = percent(left as f32 * 100.0);
    let done = e.contracts_done();
    if done < CONTRACTS.len() {
        let c = &CONTRACTS[done];
        let prev = if done == 0 { 0.0 } else { CONTRACTS[done - 1].oz };
        texts.p5().0 = format!("MINT CONTRACT {}/4: {}", done + 1, c.name);
        texts.p6().0 = format!("{} / {} delivered\nReward: {}", oz_str(e.shipped_oz), oz_str(c.oz), c.reward);
        bars.p1().width = percent((((e.shipped_oz - prev) / (c.oz - prev)).clamp(0.0, 1.0) * 100.0) as f32);
    } else {
        texts.p5().0 = "ALL MINT CONTRACTS FILLED".into();
        texts.p6().0 = format!("{} delivered. The Charlotte Mint runs on Reed's Creek gold.", oz_str(e.shipped_oz));
        bars.p1().width = percent(100);
    }
    let waiting = game.f.gold_waiting();
    let iv = e.wagon_interval();
    let left_s = (iv - game.f.wagon_t).max(0.0);
    texts.p7().0 = if waiting > 0.0 {
        format!("Mint wagon leaves in {:.0}s with {} (ingots full price, loose gold 80%)", left_s, oz_str(waiting))
    } else if game.f.wagon_t >= iv {
        "Mint wagon is waiting at the depot for gold".into()
    } else {
        format!("Mint wagon leaves in {:.0}s. Nothing at the depot yet.", left_s)
    };
    bars.p2().width = percent((game.f.wagon_t / iv).clamp(0.0, 1.0) * 100.0);
}

#[allow(clippy::type_complexity)]
fn build_bar(
    game: Res<Game>,
    build: Res<Build>,
    mut btns: Query<(&BuildBtn, &Hovered, Has<Pressed>, &mut BackgroundColor, &mut BorderColor)>,
    mut names: Query<(&BuildName, &mut TextColor), Without<BuildCost>>,
    mut costs: Query<(&BuildCost, &mut Text, &mut TextColor), Without<BuildName>>,
    mut mode: Single<&mut Text, (With<ModeText>, Without<BuildCost>)>,
) {
    let e = &game.econ;
    for (b, hov, pressed, mut bg, mut border) in &mut btns {
        let k = b.0;
        let sel = build.mode == Some(k);
        let ok = e.machine_ok(k);
        let afford = e.cash >= mdef(k).cost;
        border.set_all(if sel {
            GOLD
        } else if ok && afford {
            Color::srgba(1.0, 0.85, 0.5, 0.45)
        } else {
            Color::srgba(1.0, 1.0, 1.0, 0.1)
        });
        bg.0 = Color::srgba(1.0, 0.9, 0.7, if sel { 0.22 } else if pressed { 0.2 } else if hov.get() { 0.12 } else { 0.04 });
    }
    for (n, mut c) in &mut names {
        c.0 = if e.machine_ok(n.0) { CREAM } else { DIM };
    }
    for (n, mut t, mut c) in &mut costs {
        let d = mdef(n.0);
        if e.machine_ok(n.0) {
            t.0 = money(d.cost);
            c.0 = if e.cash >= d.cost { GOLD } else { BAD };
        } else {
            t.0 = format!("needs {}", short(d.needs.unwrap()));
            c.0 = DIM;
        }
    }
    let dirs = ["north", "east", "south", "west"];
    mode.0 = if build.demolish {
        "Mallet out: click a machine to pull it down".into()
    } else if let Some(k) = build.mode {
        format!("Placing {} facing {}. Q or right click to stop.", mdef(k).name, dirs[build.dir as usize])
    } else {
        "WASD walk, Space jump, V view, Tab mouse, H go home".into()
    };
}

#[allow(clippy::type_complexity)]
fn tooltip(
    game: Res<Game>,
    hover: Res<Hover>,
    build: Res<Build>,
    ui: Res<UiState>,
    mut tip: Single<(&mut Node, &mut Visibility), With<Tip>>,
    mut text: Single<&mut Text, With<TipText>>,
    window: Single<&Window>,
) {
    let (ref mut node, ref mut vis) = *tip;
    let mut s = String::new();
    if !ui.pointer_over_ui && !ui.tech_open {
        let g = &*game;
        if let Some(k) = build.mode {
            let d = mdef(k);
            s = format!("{}  ({})\n{}", d.name, money(d.cost), d.desc);
            if let Some(t) = hover.tile {
                if let Err(why) = g.f.can_place(&g.m, k, t) {
                    s += &format!("\nCan't build here: {why}");
                } else if g.econ.cash < d.cost {
                    s += &format!("\nNeed {} more", money(d.cost - g.econ.cash));
                }
            }
            if k.is_digger() {
                s += &format!("\nReach {:.0} m. The arrow shows where it unloads.", g.econ.dig_reach(k));
            }
        } else if let Some(id) = hover.item {
            if let Some((_, it)) = g.f.all_items().find(|(_, i)| i.id == id) {
                let l = it.load;
                s = format!("{}  -  {} of gold", cap(l.kind.name()), oz_str(l.oz));
                if l.tons > 0.0 {
                    s += &format!(", {}", tons_str(l.tons));
                }
                if l.kind == Kind::Quartz {
                    s += if l.tag == 1 {
                        "\nThe arch rang for this one! Click it for a specimen nugget."
                    } else if l.tag == 2 {
                        "\nAssayed. Crush it to free the rest of its gold."
                    } else {
                        "\nCrush it in a Stamp Mill, or most of its gold is lost in the washer."
                    };
                }
            }
        } else if let Some(t) = hover.tile.and_then(|t| g.f.blds.get(&t)) {
            let d = mdef(t.kind);
            s = format!("{}\n{}", d.name, t.status.text());
            let e = &g.econ;
            match t.kind {
                k if k.is_digger() => {
                    s += &format!("\n{:.0} tons/min  |  reach {:.0} m  |  digs down to {}", t.tpm, e.dig_reach(k), STRATA[e.dig_max_stratum(k)]);
                }
                k if k.is_washer() => {
                    s += &format!(
                        "\n{:.0} tons/min  |  recovery {:.0}% on dirt, {:.0}% on sulfide  |  {} waiting",
                        t.tpm,
                        e.recovery(k, Kind::Dirt) * 100.0,
                        e.recovery(k, Kind::Sulfide) * 100.0,
                        t.inq.len()
                    );
                }
                MKind::StampMill => {
                    s += &format!("\n{:.0} tons/min  |  {:.0} drops/min  |  {} waiting", t.tpm, 60.0 / e.stamp_time() * 5.0, t.inq.len());
                }
                MKind::Smelter => {
                    s += &format!("\n{} in the crucible  |  pours {} ingots", oz_str(t.store_loose), oz_str(e.ingot_oz()));
                }
                MKind::Depot => {
                    s += &format!("\nIngots {}  |  loose gold {}", oz_str(t.store_ingot), oz_str(t.store_loose));
                }
                MKind::Flume | MKind::Detector => {
                    s += &format!("\n{:.0} tons/min  |  belt speed {:.1} tiles/s", t.tpm, e.belt_speed());
                    if t.kind == MKind::Detector {
                        s += &format!("\nPings {:.0}% of rich boulders", e.ping_chance().min(1.0) * 100.0);
                    }
                }
                _ => {}
            }
        } else if let (Some(cell), Some(_)) = (hover.cell, hover.ground) {
            if let Some(st) = g.m.surface_stratum(cell) {
                s = format!("{}  ({:.1} m of mound here)", STRATA[st], g.m.h[cell]);
            }
        }
    }
    if s.is_empty() {
        **vis = Visibility::Hidden;
        return;
    }
    **vis = Visibility::Inherited;
    text.0 = s;
    let p = hover.screen;
    let w = window.width();
    node.left = px(if p.x > w - 340.0 { p.x - 330.0 } else { p.x + 18.0 });
    node.top = px((p.y + 18.0).min(window.height() - 190.0));
}

fn short(t: Tech) -> &'static str {
    match t {
        Tech::SteamPower => "Steam",
        Tech::HardRock => "Hard Rock",
        Tech::Quicksilver => "Quicksilver",
        Tech::DeepDredging => "Dredging",
        _ => tdef(t).name,
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[allow(clippy::type_complexity)]
fn tech_panel(
    game: Res<Game>,
    ui: Res<UiState>,
    mut panel: Single<&mut Visibility, With<TechPanel>>,
    mut btns: Query<(&TechBtn, &Hovered, &mut BackgroundColor, &mut BorderColor)>,
    mut titles: Query<(&TechTitle, &mut TextColor), (Without<TechInfo>, Without<ContractRow>)>,
    mut infos: Query<(&TechInfo, &mut Text), (Without<ContractRow>, Without<LedgerHead>)>,
    mut rows: Query<(&ContractRow, &mut Text), (Without<TechInfo>, Without<LedgerHead>)>,
    mut head: Single<&mut Text, (With<LedgerHead>, Without<TechInfo>, Without<ContractRow>)>,
) {
    **panel = if ui.tech_open { Visibility::Inherited } else { Visibility::Hidden };
    if !ui.tech_open {
        return;
    }
    let e = &game.econ;
    head.0 = format!("{}   |   {} nuggets", money(e.cash), e.nuggets);
    for (b, hov, mut bg, mut border) in &mut btns {
        let t = b.0;
        let (c, a) = if !e.unlocked(t) {
            (Color::srgba(0.0, 0.0, 0.0, 0.12), 0.02)
        } else if e.maxed(t) {
            (Color::srgb(0.6, 0.45, 0.1), 0.1)
        } else if e.can_buy(t) {
            (Color::srgb(0.2, 0.5, 0.15), if hov.get() { 0.2 } else { 0.1 })
        } else {
            (Color::srgba(0.0, 0.0, 0.0, 0.25), if hov.get() { 0.08 } else { 0.04 })
        };
        border.set_all(c);
        bg.0 = Color::srgba(0.4, 0.28, 0.1, a);
    }
    for (t, mut c) in &mut titles {
        c.0 = if e.unlocked(t.0) { INK } else { Color::srgba(0.2, 0.13, 0.08, 0.45) };
    }
    for (t, mut text) in &mut infos {
        let d = tdef(t.0);
        let price = |v: f64| if d.tree == Tree::Engineering { money(v) } else { format!("{v:.0} nuggets") };
        text.0 = if !e.unlocked(t.0) {
            format!("Needs {}", tdef(d.req.unwrap().0).name)
        } else if e.maxed(t.0) {
            if d.max == 1 { "Owned".into() } else { format!("Max level {}", d.max) }
        } else if d.max == 1 {
            price(e.cost(t.0))
        } else {
            format!("{}  |  level {}/{}", price(e.cost(t.0)), e.lv(t.0), d.max)
        };
    }
    for (r, mut text) in &mut rows {
        let c = &CONTRACTS[r.0];
        text.0 = if e.shipped_oz >= c.oz { "Filled".into() } else { format!("{} / {}", oz_str(e.shipped_oz), oz_str(c.oz)) };
    }
    let _ = N_TECH;
}

fn letters(
    mut ui: ResMut<UiState>,
    mut card: Single<&mut Visibility, With<LetterCard>>,
    mut subj: Single<&mut Text, (With<LetterSubject>, Without<LetterBody>)>,
    mut body: Single<&mut Text, (With<LetterBody>, Without<LetterSubject>)>,
    time: Res<Time<Real>>,
    mut commands: Commands,
    sfx: Res<Sfx>,
    args: Res<Args>,
) {
    ui.letter_t += time.delta_secs();
    let ready = ui.letter.is_none() || ui.letter_t > 6.0;
    if ready {
        while let Some(next) = ui.letters.pop_front() {
            if letter_text(&next).0.is_empty() {
                continue;
            }
            ui.letter = Some(next);
            ui.letter_t = 0.0;
            if !args.headless() {
                play(&mut commands, &sfx, "bell");
            }
            break;
        }
    }
    match &ui.letter {
        Some(id) => {
            let (s, b) = letter_text(id);
            subj.0 = s.into();
            body.0 = b.into();
            **card = Visibility::Inherited;
        }
        None => **card = Visibility::Hidden,
    }
}

fn toasts(mut ui: ResMut<UiState>, mut text: Single<(&mut Text, &mut TextColor), With<ToastText>>, time: Res<Time<Real>>) {
    let dt = time.delta_secs();
    for t in ui.toasts.iter_mut() {
        t.1 += dt;
    }
    while ui.toasts.front().is_some_and(|t| t.1 > 5.0) {
        ui.toasts.pop_front();
    }
    let (ref mut t, ref mut c) = *text;
    match ui.toasts.back() {
        Some((s, age)) => {
            t.0 = s.clone();
            c.0 = CREAM.with_alpha((5.0 - age).clamp(0.0, 1.0));
        }
        None => t.0.clear(),
    }
}

fn floats(
    mut commands: Commands,
    mut fl: ResMut<Floats>,
    cam: Single<(&Camera, &GlobalTransform), With<MainCam>>,
    mut q: Query<(&mut Node, &mut TextColor), With<FloatText>>,
    time: Res<Time<Real>>,
    fonts: Res<Fonts>,
) {
    let dt = time.delta_secs();
    let (camera, gt) = *cam;
    for f in fl.list.iter_mut() {
        f.3 += dt;
        if f.4.is_none() {
            let col = [GOLD, Color::srgb(1.0, 0.92, 0.55), BAD][f.2 as usize % 3];
            let e = commands
                .spawn((
                    FloatText,
                    Text::new(f.1.clone()),
                    tf(&fonts.bold, if f.2 == 0 { 20.0 } else { 17.0 }),
                    TextColor(col),
                    TextShadow::default(),
                    Node { position_type: PositionType::Absolute, ..default() },
                    GlobalZIndex(5),
                    Pickable::IGNORE,
                ))
                .id();
            f.4 = Some(e);
        }
        let Some(e) = f.4 else { continue };
        let at = f.0 + Vec3::Y * f.3 * 0.9;
        if let Ok((mut node, mut c)) = q.get_mut(e) {
            match camera.world_to_viewport(gt, at) {
                Ok(p) => {
                    node.left = px(p.x - 40.0);
                    node.top = px(p.y);
                    node.display = Display::Flex;
                }
                Err(_) => node.display = Display::None,
            }
            c.0 = c.0.with_alpha((2.2 - f.3).clamp(0.0, 1.0));
        }
    }
    fl.list.retain(|f| {
        let keep = f.3 < 2.2;
        if !keep {
            if let Some(e) = f.4 {
                commands.entity(e).despawn();
            }
        }
        keep
    });
    let _ = tile_center;
}
