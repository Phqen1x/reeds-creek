//! The factory simulation (no Bevy): buildings on a 2 m tile grid, loads riding flumes,
//! machines that dig, crush, wash, smelt and ship. The game layer only draws what this holds.
use crate::sim::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

pub type T2 = (i32, i32);

pub const SPACING: f32 = 0.34; // gap between loads on a flume, in tiles
pub const BUF: usize = 3; // machine input and output buffers
pub const ROAD_Z: f32 = 21.0;
pub const CREEK_Z: f32 = 25.5;

pub fn dvec(d: u8) -> T2 {
    match d % 4 {
        0 => (0, -1),
        1 => (1, 0),
        2 => (0, 1),
        _ => (-1, 0),
    }
}
pub fn add(a: T2, b: T2) -> T2 {
    (a.0 + b.0, a.1 + b.1)
}
pub fn tile_center(t: T2) -> (f32, f32) {
    (-WORLD_HALF + TILE * (t.0 as f32 + 0.5), -WORLD_HALF + TILE * (t.1 as f32 + 0.5))
}
pub fn tile_at(x: f32, z: f32) -> Option<T2> {
    let i = ((x + WORLD_HALF) / TILE).floor() as i32;
    let j = ((z + WORLD_HALF) / TILE).floor() as i32;
    in_bounds((i, j)).then_some((i, j))
}
pub fn in_bounds(t: T2) -> bool {
    t.0 >= 0 && t.1 >= 0 && t.0 < TILES && t.1 < TILES
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Idle,
    Working,
    Starved,
    Blocked,
    NoExit,
    Spilling,
    TooHard,
    Exhausted,
    Waiting,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::Idle => "Idle",
            Status::Working => "Working",
            Status::Starved => "Starved: nothing coming in",
            Status::Blocked => "Backed up: the next machine is full",
            Status::NoExit => "Nothing to unload onto",
            Status::Spilling => "Spilling off the end of the flume!",
            Status::TooHard => "Rock too hard: needs a bigger digger",
            Status::Exhausted => "Nothing left in reach",
            Status::Waiting => "Waiting for the next wagon",
        }
    }
    pub fn bad(self) -> bool {
        matches!(self, Status::Blocked | Status::NoExit | Status::Spilling | Status::TooHard | Status::Exhausted | Status::Starved)
    }
}

#[derive(Clone, Debug)]
pub struct BItem {
    pub id: u64,
    pub load: Load,
    pub prog: f32,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bld {
    pub kind: MKind,
    pub tile: T2,
    pub dir: u8,
    #[serde(default)]
    pub store_ingot: f64,
    #[serde(default)]
    pub store_loose: f64,
    #[serde(skip)]
    pub items: Vec<BItem>,
    #[serde(skip)]
    pub inq: VecDeque<Load>,
    #[serde(skip)]
    pub outq: VecDeque<Load>,
    #[serde(skip)]
    pub cur: Option<Load>,
    #[serde(skip)]
    pub t: f32,
    #[serde(skip)]
    pub idle: f32,
    #[serde(skip)]
    pub status: Status,
    /// tons handled per minute, smoothed
    #[serde(skip)]
    pub tpm: f64,
    #[serde(skip)]
    pub acc_tons: f64,
    #[serde(skip)]
    pub acc_t: f32,
    /// last dig target column (for the digger animation)
    #[serde(skip)]
    pub target: Option<usize>,
    /// seconds since the last visible action (stamp drop, ping, scoop)
    #[serde(skip)]
    pub kick: f32,
    #[serde(skip)]
    pub last_recovery: f64,
}

impl Bld {
    pub fn new(kind: MKind, tile: T2, dir: u8) -> Bld {
        Bld {
            kind,
            tile,
            dir: dir % 4,
            store_ingot: 0.0,
            store_loose: 0.0,
            items: vec![],
            inq: VecDeque::new(),
            outq: VecDeque::new(),
            cur: None,
            t: 0.0,
            idle: 0.0,
            status: Status::Idle,
            tpm: 0.0,
            acc_tons: 0.0,
            acc_t: 0.0,
            target: None,
            kick: 99.0,
            last_recovery: 0.0,
        }
    }
    pub fn accepts(&self, l: &Load) -> bool {
        use MKind::*;
        let ok = match self.kind {
            Flume | Detector => true,
            Rocker | Trommel | AmalgamTable | StampMill => !l.kind.is_gold(),
            Smelter => matches!(l.kind, Kind::Flakes | Kind::Nugget),
            Depot => l.kind.is_gold(),
            DigCrew | SteamShovel | Dredge => false,
        };
        ok && (self.kind.is_belt() || self.inq.len() < BUF)
    }
    fn count(&mut self, tons: f64) {
        self.acc_tons += tons;
    }
}

#[derive(Clone, Debug)]
pub enum Ev {
    Dig { tile: T2, cell: usize },
    Wash { tile: T2, nugget: bool },
    Stamp { tile: T2 },
    Ping { tile: T2 },
    Smelt { tile: T2 },
    Ship { tile: T2, oz: f64, cash: f64 },
    Spill { tile: T2, oz: f64 },
    Contract(usize),
    TerrainChanged,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Factory {
    pub blds: HashMap<T2, Bld>,
    #[serde(skip)]
    pub next_id: u64,
    pub wagon_t: f32,
    #[serde(skip)]
    pub rng: Option<fastrand::Rng>,
    #[serde(skip)]
    pub spilled_oz: f64,
}

impl Factory {
    fn rng(&mut self) -> &mut fastrand::Rng {
        self.rng.get_or_insert_with(|| fastrand::Rng::with_seed(7))
    }
    pub fn starting() -> Factory {
        let mut f = Factory::default();
        f.place(MKind::Depot, (16, 25), 2);
        f
    }

    /// Can `kind` go on tile `t`? Returns why not.
    pub fn can_place(&self, m: &Mountain, kind: MKind, t: T2) -> Result<(), &'static str> {
        if !in_bounds(t) || t.0 < 1 || t.0 >= TILES - 1 || t.1 < 1 {
            return Err("Too close to the edge of the claim");
        }
        let (x, z) = tile_center(t);
        if z + 1.0 > CREEK_Z {
            return Err("That's the creek");
        }
        if (z - ROAD_Z).abs() < 1.0 && !kind.is_belt() && kind != MKind::Depot {
            return Err("Keep the Charlotte road clear (flumes may cross)");
        }
        if near_cabin(x, z) {
            return Err("That's the assay office");
        }
        if self.blds.contains_key(&t) {
            return Err("Something is already built here");
        }
        if m.max_height_in(x - 0.95, z - 0.95, x + 0.95, z + 0.95) > 0.45 {
            return Err("Ground too steep: dig it out first");
        }
        Ok(())
    }

    pub fn place(&mut self, kind: MKind, t: T2, dir: u8) {
        self.blds.insert(t, Bld::new(kind, t, dir));
    }

    /// Remove a building and return the loads it held (they are lost).
    pub fn remove(&mut self, t: T2) -> Option<Bld> {
        self.blds.remove(&t)
    }

    pub fn all_items(&self) -> impl Iterator<Item = (&Bld, &BItem)> {
        self.blds.values().flat_map(|b| b.items.iter().map(move |i| (b, i)))
    }

    /// Click on a pinged boulder: the assayer chips off a specimen nugget.
    pub fn assay(&mut self, id: u64, econ: &mut Econ) -> Option<u32> {
        for b in self.blds.values_mut() {
            for it in b.items.iter_mut() {
                if it.id == id && it.load.tag == 1 {
                    it.load.tag = 2;
                    let n = if it.load.stratum >= 4 { 3 } else { 1 };
                    econ.nuggets += n;
                    // chipping out the specimen keeps the rest of the boulder's gold
                    return Some(n);
                }
            }
        }
        None
    }

    pub fn gold_waiting(&self) -> f64 {
        self.blds.values().filter(|b| b.kind == MKind::Depot).map(|b| b.store_ingot + b.store_loose).sum()
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// Put a load onto tile `t` coming from direction `from_dir` (the direction it travels).
    /// Returns false if it can't go there yet. `spill` is set when nothing is there at all.
    fn offer(&mut self, t: T2, from_dir: u8, load: Load, spill: &mut bool) -> bool {
        let id = self.next_id + 1;
        let Some(b) = self.blds.get_mut(&t) else {
            *spill = true;
            return false;
        };
        if !b.accepts(&load) {
            return false;
        }
        if b.kind.is_belt() {
            if b.dir == (from_dir + 2) % 4 {
                return false; // can't feed a flume head-on
            }
            let entry = if b.dir == from_dir { 0.0 } else { 0.3 };
            if b.items.iter().any(|i| (i.prog - entry).abs() < SPACING) {
                return false;
            }
            b.items.push(BItem { id, load, prog: entry });
            self.next_id = id;
        } else {
            b.inq.push_back(load);
        }
        true
    }

    pub fn step(&mut self, dt: f32, econ: &mut Econ, m: &mut Mountain, ev: &mut Vec<Ev>) {
        let mut keys: Vec<T2> = self.blds.keys().copied().collect();
        keys.sort();
        for k in keys {
            let Some(mut b) = self.blds.remove(&k) else { continue };
            b.kick += dt;
            if b.kind.is_belt() {
                self.step_belt(&mut b, dt, econ, ev);
            } else {
                self.step_machine(&mut b, dt, econ, m, ev);
            }
            b.acc_t += dt;
            if b.acc_t >= 2.0 {
                let inst = b.acc_tons / b.acc_t as f64 * 60.0;
                b.tpm = b.tpm * 0.6 + inst * 0.4;
                b.acc_t = 0.0;
                b.acc_tons = 0.0;
            }
            self.blds.insert(k, b);
        }
        self.wagon(dt, econ, ev);
    }

    fn step_belt(&mut self, b: &mut Bld, dt: f32, econ: &mut Econ, ev: &mut Vec<Ev>) {
        let speed = econ.belt_speed();
        b.items.sort_by(|a, c| c.prog.partial_cmp(&a.prog).unwrap());
        let mut limit = 1.0f32;
        let mut moving = false;
        for it in b.items.iter_mut() {
            let before = it.prog;
            it.prog = (it.prog + speed * dt).min(limit).max(it.prog);
            if it.prog > before + 1e-5 {
                moving = true;
            }
            if b.kind == MKind::Detector && before < 0.5 && it.prog >= 0.5 && it.load.kind == Kind::Quartz && it.load.rich && it.load.tag == 0 {
                let roll = self.rng.get_or_insert_with(|| fastrand::Rng::with_seed(7)).f32();
                if roll < econ.ping_chance() {
                    it.load.tag = 1;
                    b.kick = 0.0;
                    ev.push(Ev::Ping { tile: b.tile });
                }
            }
            limit = it.prog - SPACING;
        }
        b.status = if b.items.is_empty() { Status::Idle } else if moving { Status::Working } else { Status::Blocked };
        // hand the lead load on
        if let Some(first) = b.items.first().cloned() {
            if first.prog >= 1.0 - 1e-4 {
                let out_dir = if b.kind == MKind::Detector && first.load.tag >= 1 && econ.has(Tech::SmartDiverters) {
                    (b.dir + 3) % 4
                } else {
                    b.dir
                };
                let target = add(b.tile, dvec(out_dir));
                let mut spill = false;
                if self.offer(target, out_dir, first.load, &mut spill) {
                    b.count(first.load.tons);
                    b.items.remove(0);
                } else if spill {
                    // off the end of the flume: the load is lost to the tailings
                    econ.lost_oz += first.load.oz;
                    econ.tailings_tons += first.load.tons;
                    self.spilled_oz += first.load.oz;
                    b.items.remove(0);
                    b.status = Status::Spilling;
                    b.kick = 0.0;
                    ev.push(Ev::Spill { tile: b.tile, oz: first.load.oz });
                } else {
                    b.status = Status::Blocked;
                }
            }
        }
    }

    fn step_machine(&mut self, b: &mut Bld, dt: f32, econ: &mut Econ, m: &mut Mountain, ev: &mut Vec<Ev>) {
        use MKind::*;
        let rng = self.rng().f32();
        let rng2 = self.rng().f32();
        let seed = self.rng().u32(..);
        match b.kind {
            DigCrew | SteamShovel | Dredge => {
                if b.outq.len() >= BUF {
                    b.status = Status::Blocked;
                } else {
                    b.t += dt * econ.dig_rate(b.kind);
                    b.status = Status::Working;
                    if b.t >= 1.0 {
                        let (x, z) = tile_center(b.tile);
                        let reach = econ.dig_reach(b.kind);
                        let max_s = econ.dig_max_stratum(b.kind);
                        match m.pick_cell(x, z, reach, max_s, seed) {
                            Some(cell) => {
                                let dug = m.dig_cell(cell, LOAD_M3, max_s);
                                if let Some(l) = load_from(m, dug, rng) {
                                    b.count(l.tons);
                                    b.outq.push_back(l);
                                }
                                b.target = Some(cell);
                                b.kick = 0.0;
                                b.t -= 1.0;
                                ev.push(Ev::Dig { tile: b.tile, cell });
                                ev.push(Ev::TerrainChanged);
                            }
                            None => {
                                b.t = 1.0;
                                b.status = if m.any_diggable(x, z, reach).is_some() { Status::TooHard } else { Status::Exhausted };
                            }
                        }
                    }
                }
            }
            Rocker | Trommel | AmalgamTable | StampMill => {
                if b.cur.is_none() && b.outq.len() < BUF {
                    b.cur = b.inq.pop_front();
                    b.t = 0.0;
                }
                if let Some(l) = b.cur {
                    b.status = Status::Working;
                    b.idle = 0.0;
                    let need = if b.kind == StampMill {
                        if matches!(l.kind, Kind::Quartz | Kind::Sulfide) { econ.stamp_time() } else { 0.25 }
                    } else {
                        econ.wash_time(b.kind, l.kind)
                    };
                    b.t += dt;
                    if b.t >= need {
                        b.cur = None;
                        b.count(l.tons);
                        b.kick = 0.0;
                        if b.kind == StampMill {
                            let mut o = l;
                            if o.kind == Kind::Quartz {
                                o.kind = Kind::Crushed;
                                ev.push(Ev::Stamp { tile: b.tile });
                            } else if o.kind == Kind::Sulfide {
                                ev.push(Ev::Stamp { tile: b.tile });
                            }
                            b.outq.push_back(o);
                        } else {
                            let r = econ.recovery(b.kind, l.wash_kind());
                            b.last_recovery = r;
                            let got = l.oz * r;
                            econ.lost_oz += l.oz - got;
                            econ.tailings_tons += l.tons;
                            if got > 1e-6 {
                                b.outq.push_back(Load::gold(Kind::Flakes, got));
                            }
                            let nugget = rng < 0.03;
                            if nugget {
                                econ.nuggets += 1;
                            }
                            ev.push(Ev::Wash { tile: b.tile, nugget });
                        }
                    }
                } else {
                    b.idle += dt;
                    b.status = if b.outq.len() >= BUF { Status::Blocked } else if b.idle > 3.0 { Status::Starved } else { Status::Idle };
                }
            }
            Smelter => {
                while let Some(l) = b.inq.pop_front() {
                    b.store_loose += l.oz;
                    b.idle = 0.0;
                }
                b.idle += dt;
                let size = econ.ingot_oz();
                let flush = b.store_loose > 1e-6 && b.idle > 12.0;
                if (b.store_loose >= size || flush) && b.outq.len() < BUF {
                    b.t += dt;
                    b.status = Status::Working;
                    if b.t >= econ.smelt_time() {
                        b.t = 0.0;
                        let oz = b.store_loose.min(size);
                        b.store_loose -= oz;
                        b.outq.push_back(Load::gold(Kind::Ingot, oz));
                        b.kick = 0.0;
                        ev.push(Ev::Smelt { tile: b.tile });
                    }
                } else {
                    b.status = if b.outq.len() >= BUF { Status::Blocked } else if b.store_loose > 0.0 { Status::Working } else { Status::Idle };
                }
                let _ = rng2;
            }
            Depot => {
                while let Some(l) = b.inq.pop_front() {
                    if l.kind == Kind::Ingot {
                        b.store_ingot += l.oz;
                    } else {
                        b.store_loose += l.oz;
                    }
                }
                b.status = if b.store_ingot + b.store_loose > 0.0 { Status::Waiting } else { Status::Idle };
            }
            Flume | Detector => {}
        }
        // unload onto whatever is in front
        if let Some(l) = b.outq.front().copied() {
            let t = add(b.tile, dvec(b.dir));
            let mut spill = false;
            if self.offer(t, b.dir, l, &mut spill) {
                b.outq.pop_front();
            } else if spill {
                b.status = Status::NoExit;
            } else if b.outq.len() >= BUF && b.status != Status::TooHard {
                b.status = Status::Blocked;
            }
        }
    }

    fn wagon(&mut self, dt: f32, econ: &mut Econ, ev: &mut Vec<Ev>) {
        self.wagon_t += dt;
        if self.wagon_t < econ.wagon_interval() {
            return;
        }
        let before = econ.contracts_done();
        let mut any = false;
        let mut depots: Vec<T2> = self.blds.values().filter(|b| b.kind == MKind::Depot).map(|b| b.tile).collect();
        depots.sort();
        for t in depots {
            let b = self.blds.get_mut(&t).unwrap();
            let (ingot, loose) = (b.store_ingot, b.store_loose);
            if ingot + loose <= 1e-6 {
                continue;
            }
            b.store_ingot = 0.0;
            b.store_loose = 0.0;
            let cash = econ.sell(ingot, loose);
            ev.push(Ev::Ship { tile: t, oz: ingot + loose, cash });
            any = true;
        }
        if any {
            self.wagon_t = 0.0;
            let after = econ.contracts_done();
            for c in before..after {
                ev.push(Ev::Contract(c));
            }
        }
    }
}


/// A scripted owner used by the pacing test and the in-game `--bot` demo.
/// Builds one long line down column 16 and upgrades it greedily.
#[derive(Default)]
pub struct Bot {
    pub log: Vec<String>,
}

impl Bot {
    fn buy_place(&mut self, f: &mut Factory, e: &mut Econ, m: &Mountain, k: MKind, t: T2, dir: u8, replace: bool, reserve: f64) -> bool {
        if !e.machine_ok(k) {
            return false;
        }
        let refund = if replace { f.blds.get(&t).map(|b| mdef(b.kind).cost * 0.5).unwrap_or(0.0) } else { 0.0 };
        if e.cash + refund < mdef(k).cost + reserve {
            return false;
        }
        if f.blds.get(&t).is_some_and(|b| b.kind == k) {
            return false;
        }
        if f.blds.contains_key(&t) {
            if !replace {
                return false;
            }
            f.remove(t);
            e.cash += refund;
        } else if k != MKind::DigCrew && k != MKind::SteamShovel && k != MKind::Dredge && f.can_place(m, k, t).is_err() {
            return false;
        }
        e.cash -= mdef(k).cost;
        f.place(k, t, dir);
        self.log.push(format!("built {}", mdef(k).name));
        true
    }

    pub fn tick(&mut self, f: &mut Factory, e: &mut Econ, m: &Mountain) {
        use MKind::*;
        // the starter line
        let spine: [(MKind, T2); 5] = [(DigCrew, (16, 19)), (Flume, (16, 20)), (Flume, (16, 21)), (Rocker, (16, 22)), (Flume, (16, 23))];
        for (k, t) in spine {
            if !f.blds.contains_key(&t) {
                self.buy_place(f, e, m, k, t, 2, false, 0.0);
            }
        }
        if !f.blds.contains_key(&(16, 24)) {
            self.buy_place(f, e, m, Flume, (16, 24), 2, false, 0.0);
        }
        // assay every pinged boulder (a player clicking them)
        let ids: Vec<u64> = f.all_items().filter(|(_, i)| i.load.tag == 1).map(|(_, i)| i.id).collect();
        for id in ids {
            f.assay(id, e);
        }
        // research
        for t in [Tech::SteamPower, Tech::HardRock, Tech::DeepDredging] {
            if e.unlocked(t) && !e.has(t) && e.cash >= e.cost(t) * 1.15 {
                e.buy(t);
                self.log.push(format!("researched {}", tdef(t).name));
            }
        }
        for t in [Tech::Quicksilver, Tech::Recovery, Tech::BigIngots, Tech::Sensitivity, Tech::Tailings] {
            if e.can_buy(t) {
                e.buy(t);
                self.log.push(format!("researched {}", tdef(t).name));
            }
        }
        // better washers and crushers on the spine
        let washer = if e.has(Tech::Quicksilver) { AmalgamTable } else if e.has(Tech::SteamPower) { Trommel } else { Rocker };
        self.buy_place(f, e, m, washer, (16, 22), 2, true, 50.0);
        if e.has(Tech::HardRock) {
            self.buy_place(f, e, m, StampMill, (16, 21), 2, true, 100.0);
            self.buy_place(f, e, m, Detector, (16, 20), 2, true, 100.0);
        }
        if e.cash > 300.0 {
            self.buy_place(f, e, m, Smelter, (16, 23), 2, true, 100.0);
        }
        // feeders: a collector row with diggers above it
        let wash_rate = 1.0 / e.wash_time(washer, Kind::Dirt);
        let dig_rate: f32 = f.blds.values().filter(|b| b.kind.is_digger() && !matches!(b.status, Status::TooHard | Status::Exhausted)).map(|b| e.dig_rate(b.kind)).sum();
        let slots = [15, 17, 14, 18, 13, 19, 12, 20];
        if dig_rate < wash_rate * 1.1 {
            for c in slots {
                let col = (c, 20);
                let d = if c < 16 { 1 } else { 3 };
                if !f.blds.contains_key(&col) {
                    if self.buy_place(f, e, m, Flume, col, d, false, 0.0) {
                        break;
                    }
                }
                if f.blds.contains_key(&col) && !f.blds.contains_key(&(c, 19)) {
                    let k = if e.has(Tech::SteamPower) { SteamShovel } else { DigCrew };
                    if self.buy_place(f, e, m, k, (c, 19), 2, false, 20.0) {
                        break;
                    }
                }
            }
        }
        // swap tired diggers for stronger ones
        let tired: Vec<(T2, MKind)> = f.blds.values().filter(|b| b.kind.is_digger() && matches!(b.status, Status::TooHard | Status::Exhausted)).map(|b| (b.tile, b.kind)).collect();
        for (t, k) in tired {
            let up = match k {
                DigCrew if e.has(Tech::SteamPower) => SteamShovel,
                SteamShovel if e.has(Tech::DeepDredging) => Dredge,
                _ => continue,
            };
            if self.buy_place(f, e, m, up, t, 2, true, 50.0) {
                break;
            }
        }
        // speed upgrades with spare cash
        let ups = [Tech::DigSpeed, Tech::WashSpeed, Tech::BeltSpeed, Tech::WagonSpeed, Tech::StampSync];
        if let Some(t) = ups.iter().copied().filter(|&t| e.unlocked(t) && !e.maxed(t)).min_by(|a, b| e.cost(*a).partial_cmp(&e.cost(*b)).unwrap()) {
            if e.cash > e.cost(t) * 2.5 {
                e.buy(t);
                self.log.push(format!("upgraded {} to {}", tdef(t).name, e.lv(t)));
            }
        }
    }
}

pub const CABIN: (f32, f32) = (-20.0, 14.0);

pub fn near_cabin(x: f32, z: f32) -> bool {
    (x - CABIN.0).abs() < 3.4 && (z - CABIN.1).abs() < 2.9
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(f: &mut Factory, e: &mut Econ, m: &mut Mountain, secs: f32) -> Vec<Ev> {
        let mut ev = vec![];
        let dt = 1.0 / 30.0;
        let n = (secs / dt) as usize;
        for _ in 0..n {
            f.step(dt, e, m, &mut ev);
        }
        ev
    }

    #[test]
    fn starter_line_ships_gold() {
        let mut m = Mountain::new();
        let mut e = Econ::default();
        let mut f = Factory::starting();
        for (k, t) in [(MKind::DigCrew, (16, 19)), (MKind::Flume, (16, 20)), (MKind::Flume, (16, 21)), (MKind::Rocker, (16, 22)), (MKind::Flume, (16, 23)), (MKind::Flume, (16, 24))] {
            assert!(f.can_place(&m, k, t).is_ok() || k == MKind::DigCrew, "{k:?} {t:?} {:?}", f.can_place(&m, k, t));
            f.place(k, t, 2);
        }
        run(&mut f, &mut e, &mut m, 120.0);
        let crew = &f.blds[&(16, 19)];
        println!("crew {:?} rocker {:?} shipped {:.2} cash {:.0} lost {:.2}", crew.status, f.blds[&(16, 22)].status, e.shipped_oz, e.cash, e.lost_oz);
        assert!(e.shipped_oz > 1.0);
    }

    #[test]
    fn pacing() {
        let mut m = Mountain::new();
        let mut e = Econ::default();
        let mut f = Factory::starting();
        let mut bot = Bot::default();
        let mut logged = 0;
        for sec in 0..(90 * 60) {
            bot.tick(&mut f, &mut e, &m);
            let ev = run(&mut f, &mut e, &mut m, 1.0);
            for x in ev {
                if let Ev::Contract(c) = x {
                    bot.log.push(format!("CONTRACT {} done", CONTRACTS[c].name));
                }
            }
            while logged < bot.log.len() {
                println!("{:>3}:{:02} {}", sec / 60, sec % 60, bot.log[logged]);
                logged += 1;
            }
            if sec % 300 == 299 {
                let digs = f.blds.values().filter(|b| b.kind.is_digger()).count();
                let stuck = f.blds.values().filter(|b| b.kind.is_digger() && matches!(b.status, Status::TooHard | Status::Exhausted)).count();
                println!("  == {} min: cash {} shipped {} nuggets {} lost {} mountain {:.1}% diggers {} stuck {}", (sec + 1) / 60, money(e.cash), oz_str(e.shipped_oz), e.nuggets, oz_str(e.lost_oz), m.remaining_frac() * 100.0, digs, stuck);
            }
        }
    }
}
