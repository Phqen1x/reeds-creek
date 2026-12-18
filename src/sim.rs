//! Pure game rules (no Bevy): the finite mountain, materials, machines, tech trees and contracts.
use serde::{Deserialize, Serialize};

pub const WORLD_HALF: f32 = 32.0;
pub const CELLS: usize = 128; // terrain cells per side
pub const CELL: f32 = 2.0 * WORLD_HALF / CELLS as f32; // 0.5 m
pub const TILES: i32 = 32; // 2 m building tiles per side
pub const TILE: f32 = 2.0;
pub const TOTAL_TONS: f64 = 25_000_000.0;
pub const TOTAL_OZ: f64 = 100_000.0;
pub const LOAD_M3: f64 = 0.12;
pub const PRICE_OZ: f64 = 19.39; // 1830s US Mint price per troy ounce

pub const STRATA: [&str; 5] = ["Creek Alluvium", "Saprolite Clay", "Hard Quartz Vein", "Sulfide Ore", "Motherlode Bedrock"];
const BANDS: [f64; 5] = [0.15, 0.20, 0.30, 0.25, 0.10];
const GOLD_SHARE: [f64; 5] = [0.06, 0.13, 0.31, 0.28, 0.22];

pub fn stratum_of(depth_frac: f64) -> usize {
    let mut acc = 0.0;
    for (i, b) in BANDS.iter().enumerate() {
        acc += b;
        if depth_frac < acc - 1e-9 {
            return i;
        }
    }
    4
}

fn band_top(s: usize) -> f64 {
    BANDS[..s].iter().sum()
}

/// The finite mountain as a heightmap. Strata are bands of each column's original depth,
/// so every stratum holds exactly the spec's share of the volume.
#[derive(Clone, Serialize, Deserialize)]
pub struct Mountain {
    pub orig: Vec<f32>,
    pub h: Vec<f32>,
    pub vol_total: f64,
    pub dug_vol: f64,
    pub dug_oz: f64,
}

impl Mountain {
    pub fn new() -> Self {
        let mut orig = vec![0.0f32; CELLS * CELLS];
        for j in 0..CELLS {
            for i in 0..CELLS {
                let (x, z) = Self::cell_center(i, j);
                let main = bump(x, z, 0.0, -9.0, 15.0, 11.0);
                let shoulder = bump(x, z, 9.0, -14.0, 8.0, 5.5);
                let west = bump(x, z, -10.0, -12.0, 7.0, 4.0);
                let ridges = 0.35 * ((x * 0.7).sin() * (z * 0.55).cos() + (x * 0.23 + z * 0.31).sin());
                let mut hh = main.max(shoulder).max(west) + main.max(shoulder).max(west).min(1.0) * ridges;
                if hh < 0.05 {
                    hh = 0.0;
                }
                orig[j * CELLS + i] = hh;
            }
        }
        let vol_total = orig.iter().map(|&h| h as f64).sum::<f64>() * (CELL * CELL) as f64;
        Mountain { h: orig.clone(), orig, vol_total, dug_vol: 0.0, dug_oz: 0.0 }
    }
    pub fn cell_center(i: usize, j: usize) -> (f32, f32) {
        (-WORLD_HALF + (i as f32 + 0.5) * CELL, -WORLD_HALF + (j as f32 + 0.5) * CELL)
    }
    pub fn cell_at(x: f32, z: f32) -> Option<(usize, usize)> {
        let i = ((x + WORLD_HALF) / CELL).floor();
        let j = ((z + WORLD_HALF) / CELL).floor();
        if i < 0.0 || j < 0.0 || i >= CELLS as f32 || j >= CELLS as f32 {
            None
        } else {
            Some((i as usize, j as usize))
        }
    }
    pub fn height(&self, x: f32, z: f32) -> f32 {
        // bilinear over cell centres
        let fx = (x + WORLD_HALF) / CELL - 0.5;
        let fz = (z + WORLD_HALF) / CELL - 0.5;
        let i0 = fx.floor().clamp(0.0, (CELLS - 2) as f32) as usize;
        let j0 = fz.floor().clamp(0.0, (CELLS - 2) as f32) as usize;
        let tx = (fx - i0 as f32).clamp(0.0, 1.0);
        let tz = (fz - j0 as f32).clamp(0.0, 1.0);
        let g = |i: usize, j: usize| self.h[j * CELLS + i];
        let a = g(i0, j0) * (1.0 - tx) + g(i0 + 1, j0) * tx;
        let b = g(i0, j0 + 1) * (1.0 - tx) + g(i0 + 1, j0 + 1) * tx;
        a * (1.0 - tz) + b * tz
    }
    pub fn tons_per_m3(&self) -> f64 {
        TOTAL_TONS / self.vol_total
    }
    pub fn oz_per_m3(&self, s: usize) -> f64 {
        GOLD_SHARE[s] * TOTAL_OZ / (BANDS[s] * self.vol_total)
    }
    pub fn surface_stratum(&self, idx: usize) -> Option<usize> {
        let o = self.orig[idx] as f64;
        if o <= 0.0 || self.h[idx] <= 0.001 {
            return None;
        }
        Some(stratum_of(1.0 - self.h[idx] as f64 / o + 1e-4))
    }
    pub fn remaining_frac(&self) -> f64 {
        1.0 - self.dug_vol / self.vol_total
    }
    /// Dig up to `vol` m3 from one column, never below stratum `max_s`'s floor.
    /// Returns the material removed per stratum.
    pub fn dig_cell(&mut self, idx: usize, mut vol: f64, max_s: usize) -> [f64; 5] {
        let mut out = [0.0; 5];
        let o = self.orig[idx] as f64;
        if o <= 0.0 {
            return out;
        }
        let area = (CELL * CELL) as f64;
        let floor_h = o * (1.0 - band_top(max_s + 1).min(1.0));
        let h = self.h[idx] as f64;
        if h <= floor_h + 1e-6 {
            return out;
        }
        let h_new = (h - vol / area).max(floor_h).max(0.0);
        // split the removed slab [h_new, h] across the stratum bands analytically
        for st in 0..5 {
            let top = o * (1.0 - band_top(st));
            let bot = o * (1.0 - band_top(st + 1));
            let lo = h_new.max(bot);
            let hi = h.min(top);
            if hi > lo {
                out[st] += (hi - lo) * area;
            }
        }
        self.h[idx] = if h_new <= floor_h + 1e-6 { floor_h as f32 } else { h_new as f32 };
        let v: f64 = out.iter().sum();
        self.dug_vol += v;
        self.dug_oz += out.iter().enumerate().map(|(s, v)| v * self.oz_per_m3(s)).sum::<f64>();
        out
    }
    /// Pick the highest diggable column within `reach` of (x, z), with slope-aware jitter.
    pub fn pick_cell(&self, x: f32, z: f32, reach: f32, max_s: usize, seed: u32) -> Option<usize> {
        let r = (reach / CELL).ceil() as i32;
        let (ci, cj) = Self::cell_at(x, z)?;
        let mut best: Option<(f32, usize)> = None;
        for dj in -r..=r {
            for di in -r..=r {
                let i = ci as i32 + di;
                let j = cj as i32 + dj;
                if i < 0 || j < 0 || i >= CELLS as i32 || j >= CELLS as i32 {
                    continue;
                }
                let (px, pz) = Self::cell_center(i as usize, j as usize);
                let d = ((px - x).powi(2) + (pz - z).powi(2)).sqrt();
                if d > reach || d < 1.2 {
                    continue;
                }
                let idx = j as usize * CELLS + i as usize;
                match self.surface_stratum(idx) {
                    Some(s) if s <= max_s => {
                        let jitter = (((idx as u32).wrapping_mul(2654435761) ^ seed) % 1000) as f32 / 1000.0 * 0.4;
                        let score = self.h[idx] - d * 0.08 + jitter;
                        if best.is_none_or(|b| score > b.0) {
                            best = Some((score, idx));
                        }
                    }
                    _ => {}
                }
            }
        }
        best.map(|b| b.1)
    }
    /// Highest stratum still exposed anywhere a digger could reach, used for hints.
    pub fn any_diggable(&self, x: f32, z: f32, reach: f32) -> Option<usize> {
        let mut lo: Option<usize> = None;
        let r = (reach / CELL).ceil() as i32;
        let (ci, cj) = Self::cell_at(x, z)?;
        for dj in -r..=r {
            for di in -r..=r {
                let i = ci as i32 + di;
                let j = cj as i32 + dj;
                if i < 0 || j < 0 || i >= CELLS as i32 || j >= CELLS as i32 {
                    continue;
                }
                let idx = j as usize * CELLS + i as usize;
                if let Some(s) = self.surface_stratum(idx) {
                    lo = Some(lo.map_or(s, |l: usize| l.min(s)));
                }
            }
        }
        lo
    }
    pub fn max_height_in(&self, x0: f32, z0: f32, x1: f32, z1: f32) -> f32 {
        let mut m: f32 = 0.0;
        let mut x = x0;
        while x <= x1 {
            let mut z = z0;
            while z <= z1 {
                m = m.max(self.height(x, z));
                z += CELL * 0.5;
            }
            x += CELL * 0.5;
        }
        m
    }
}

impl Default for Mountain {
    fn default() -> Self {
        Self::new()
    }
}

fn bump(x: f32, z: f32, cx: f32, cz: f32, r: f32, h: f32) -> f32 {
    let d = ((x - cx).powi(2) + (z - cz).powi(2)).sqrt() / r;
    if d >= 1.0 {
        0.0
    } else {
        h * (1.0 - d * d).powf(1.6)
    }
}

// ---------------- materials ----------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Dirt,
    Clay,
    Quartz,
    Sulfide,
    Crushed,
    Flakes,
    Nugget,
    Ingot,
}

impl Kind {
    pub fn model(self) -> &'static str {
        match self {
            Kind::Dirt => "item_dirt",
            Kind::Clay => "item_clay",
            Kind::Quartz => "item_quartz",
            Kind::Sulfide => "item_sulfide",
            Kind::Crushed => "item_clay",
            Kind::Flakes => "item_flakes",
            Kind::Nugget => "item_nugget",
            Kind::Ingot => "item_ingot",
        }
    }
    pub fn is_gold(self) -> bool {
        matches!(self, Kind::Flakes | Kind::Nugget | Kind::Ingot)
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Dirt => "pay dirt",
            Kind::Clay => "saprolite clay",
            Kind::Quartz => "quartz boulder",
            Kind::Sulfide => "sulfide ore",
            Kind::Crushed => "crushed ore",
            Kind::Flakes => "gold flakes",
            Kind::Nugget => "nugget",
            Kind::Ingot => "ingot",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Load {
    pub kind: Kind,
    pub tons: f64,
    pub oz: f64,
    pub stratum: u8,
    /// quartz boulder that carries most of the vein's gold (what the arches listen for)
    pub rich: bool,
    /// 0 untouched, 1 pinged by an arch, 2 already assayed for a specimen nugget
    pub tag: u8,
}

impl Load {
    pub fn gold(kind: Kind, oz: f64) -> Load {
        Load { kind, tons: 0.0, oz, stratum: 0, rich: false, tag: 0 }
    }
    /// how the washers treat it: sulfide ore stays refractory even once crushed
    pub fn wash_kind(&self) -> Kind {
        if self.stratum == 3 { Kind::Sulfide } else { self.kind }
    }
}

/// Turn one scoop of dug material into a belt load. In the quartz strata 40% of boulders are
/// rich and hold twice the average gold; the rest hold a third (so the average is unchanged).
pub fn load_from(m: &Mountain, dug: [f64; 5], rng: f32) -> Option<Load> {
    let vol: f64 = dug.iter().sum();
    if vol <= 1e-9 {
        return None;
    }
    let tons = vol * m.tons_per_m3();
    let mut oz: f64 = dug.iter().enumerate().map(|(s, v)| v * m.oz_per_m3(s)).sum();
    let s = (0..5).max_by(|&a, &b| dug[a].partial_cmp(&dug[b]).unwrap()).unwrap();
    let mut rich = false;
    let kind = match s {
        0 => Kind::Dirt,
        1 => Kind::Clay,
        3 => Kind::Sulfide,
        _ => {
            rich = rng < 0.4;
            oz *= if rich { 2.0 } else { 1.0 / 3.0 };
            Kind::Quartz
        }
    };
    Some(Load { kind, tons, oz, stratum: s as u8, rich, tag: 0 })
}

// ---------------- machines ----------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum MKind {
    DigCrew,
    SteamShovel,
    Dredge,
    Flume,
    Detector,
    Rocker,
    Trommel,
    AmalgamTable,
    StampMill,
    Smelter,
    Depot,
}

pub struct MDef {
    pub kind: MKind,
    pub name: &'static str,
    pub model: &'static str,
    pub cost: f64,
    pub desc: &'static str,
    pub needs: Option<Tech>,
    pub key: &'static str,
}

pub const MACHINES: [MDef; 11] = [
    MDef { kind: MKind::Flume, name: "Wooden Flume", model: "flume", cost: 4.0, desc: "Carries loads one tile. Drag to lay a line.", needs: None, key: "1" },
    MDef { kind: MKind::DigCrew, name: "Dig Crew", model: "dig_crew", cost: 35.0, desc: "Digs clay and alluvium within 6 m. Place it beside the mound.", needs: None, key: "2" },
    MDef { kind: MKind::Rocker, name: "Log Rocker", model: "rocker", cost: 25.0, desc: "Washes gold out of dirt. 45% recovery, chokes on clay.", needs: None, key: "3" },
    MDef { kind: MKind::Smelter, name: "Smelter", model: "smelter", cost: 140.0, desc: "Pours flakes into ingots, which sell at full Mint price.", needs: None, key: "4" },
    MDef { kind: MKind::Depot, name: "Mint Depot", model: "depot", cost: 50.0, desc: "Gold loaded here rides the wagon to the Charlotte Mint.", needs: None, key: "5" },
    MDef { kind: MKind::SteamShovel, name: "Steam Shovel", model: "steam_shovel", cost: 650.0, desc: "Fast digger that bites into quartz and sulfide.", needs: Some(Tech::SteamPower), key: "6" },
    MDef { kind: MKind::Trommel, name: "Trommel Washer", model: "trommel", cost: 420.0, desc: "Rotating drum: 70% recovery, handles clay.", needs: Some(Tech::SteamPower), key: "7" },
    MDef { kind: MKind::StampMill, name: "10-Stamp Mill", model: "stamp_mill", cost: 1100.0, desc: "Crushes quartz boulders so washers can reach the gold.", needs: Some(Tech::HardRock), key: "8" },
    MDef { kind: MKind::Detector, name: "Induction Arch", model: "detector", cost: 380.0, desc: "Belt tile that pings boulders. Click pinged ones for nuggets.", needs: Some(Tech::HardRock), key: "9" },
    MDef { kind: MKind::AmalgamTable, name: "Amalgam Table", model: "amalgam_table", cost: 2600.0, desc: "Quicksilver plates: 90% recovery, catches sulfide dust.", needs: Some(Tech::Quicksilver), key: "0" },
    MDef { kind: MKind::Dredge, name: "Bucket Dredge", model: "dredge", cost: 12000.0, desc: "Chews through everything, bedrock included.", needs: Some(Tech::DeepDredging), key: "-" },
];

pub fn mdef(k: MKind) -> &'static MDef {
    MACHINES.iter().find(|d| d.kind == k).unwrap()
}

impl MKind {
    pub fn is_belt(self) -> bool {
        matches!(self, MKind::Flume | MKind::Detector)
    }
    pub fn is_digger(self) -> bool {
        matches!(self, MKind::DigCrew | MKind::SteamShovel | MKind::Dredge)
    }
    pub fn is_washer(self) -> bool {
        matches!(self, MKind::Rocker | MKind::Trommel | MKind::AmalgamTable)
    }
}

// ---------------- tech ----------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum Tech {
    // engineering ($)
    BeltSpeed,
    DigSpeed,
    WashSpeed,
    WagonSpeed,
    SteamPower,
    HardRock,
    SmartDiverters,
    StampSync,
    DeepDredging,
    // metallurgy & assay (nuggets)
    Recovery,
    Sensitivity,
    Quicksilver,
    Tailings,
    BigIngots,
}

pub const N_TECH: usize = 14;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tree {
    Engineering,
    Assay,
}

pub struct TDef {
    pub id: Tech,
    pub tree: Tree,
    pub name: &'static str,
    pub desc: &'static str,
    pub base: f64,
    pub growth: f64,
    pub max: u32,
    pub req: Option<(Tech, u32)>,
}

pub const TECHS: [TDef; N_TECH] = [
    TDef { id: Tech::BeltSpeed, tree: Tree::Engineering, name: "Iron Conveyors", desc: "Belts run 30% faster", base: 60.0, growth: 2.2, max: 6, req: None },
    TDef { id: Tech::DigSpeed, tree: Tree::Engineering, name: "Bigger Buckets", desc: "Diggers work 25% faster", base: 80.0, growth: 2.0, max: 8, req: None },
    TDef { id: Tech::WashSpeed, tree: Tree::Engineering, name: "Wider Troughs", desc: "Washers and smelters work 25% faster", base: 70.0, growth: 2.0, max: 8, req: None },
    TDef { id: Tech::WagonSpeed, tree: Tree::Engineering, name: "Fresh Teams", desc: "The Mint wagon leaves 20% sooner", base: 90.0, growth: 2.3, max: 5, req: None },
    TDef { id: Tech::SteamPower, tree: Tree::Engineering, name: "Steam Power", desc: "Unlocks the Steam Shovel and Trommel Washer", base: 450.0, growth: 1.0, max: 1, req: None },
    TDef { id: Tech::HardRock, tree: Tree::Engineering, name: "Hard Rock Mining", desc: "Unlocks the Stamp Mill and Induction Arch", base: 1800.0, growth: 1.0, max: 1, req: Some((Tech::SteamPower, 1)) },
    TDef { id: Tech::SmartDiverters, tree: Tree::Engineering, name: "Smart Diverters", desc: "Arches kick pinged boulders out their left side", base: 1500.0, growth: 1.0, max: 1, req: Some((Tech::HardRock, 1)) },
    TDef { id: Tech::StampSync, tree: Tree::Engineering, name: "Stamp Synchronizing", desc: "Stamp mills crush 30% faster", base: 1200.0, growth: 2.2, max: 5, req: Some((Tech::HardRock, 1)) },
    TDef { id: Tech::DeepDredging, tree: Tree::Engineering, name: "Deep Dredging", desc: "Unlocks the Bucket Dredge for bedrock", base: 20000.0, growth: 1.0, max: 1, req: Some((Tech::HardRock, 1)) },
    TDef { id: Tech::Recovery, tree: Tree::Assay, name: "Finer Riffles", desc: "+4% gold recovery on every washer", base: 2.0, growth: 1.6, max: 8, req: None },
    TDef { id: Tech::Sensitivity, tree: Tree::Assay, name: "Detector Sensitivity", desc: "Arches ping more boulders", base: 4.0, growth: 1.8, max: 4, req: None },
    TDef { id: Tech::Quicksilver, tree: Tree::Assay, name: "Quicksilver Amalgamation", desc: "Unlocks the Amalgam Table", base: 10.0, growth: 1.0, max: 1, req: None },
    TDef { id: Tech::Tailings, tree: Tree::Assay, name: "Tailings Reprocessing", desc: "Re-wash the slag pile: recover half the gold you lost", base: 15.0, growth: 1.0, max: 1, req: Some((Tech::Quicksilver, 1)) },
    TDef { id: Tech::BigIngots, tree: Tree::Assay, name: "Multi-Ingot Molds", desc: "Smelters pour bigger ingots, faster", base: 6.0, growth: 2.0, max: 3, req: None },
];

pub fn tdef(t: Tech) -> &'static TDef {
    &TECHS[t as usize]
}

pub struct Contract {
    pub oz: f64,
    pub name: &'static str,
    pub reward: &'static str,
}

pub const CONTRACTS: [Contract; 4] = [
    Contract { oz: 150.0, name: "First Delivery", reward: "Federal Assay Seal: +25% sale price" },
    Contract { oz: 1500.0, name: "Bulk Order", reward: "Railroad Spur: wagon leaves 3x as often" },
    Contract { oz: 8000.0, name: "Mint Reserve", reward: "Cornish Engineering Grant: every machine +25% speed" },
    Contract { oz: 30000.0, name: "National Coinage", reward: "Motherlode Charter: +50% sale price" },
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Econ {
    pub cash: f64,
    pub nuggets: u32,
    pub tech: Vec<u32>,
    pub shipped_oz: f64,
    pub lost_oz: f64,
    pub tailings_tons: f64,
    pub flags: Vec<String>,
}

impl Default for Econ {
    fn default() -> Self {
        Econ { cash: 100.0, nuggets: 0, tech: vec![0; N_TECH], shipped_oz: 0.0, lost_oz: 0.0, tailings_tons: 0.0, flags: vec![] }
    }
}

impl Econ {
    pub fn lv(&self, t: Tech) -> u32 {
        self.tech.get(t as usize).copied().unwrap_or(0)
    }
    pub fn has(&self, t: Tech) -> bool {
        self.lv(t) > 0
    }
    pub fn cost(&self, t: Tech) -> f64 {
        let d = tdef(t);
        (d.base * d.growth.powi(self.lv(t) as i32)).round()
    }
    pub fn unlocked(&self, t: Tech) -> bool {
        tdef(t).req.is_none_or(|(r, n)| self.lv(r) >= n)
    }
    pub fn maxed(&self, t: Tech) -> bool {
        self.lv(t) >= tdef(t).max
    }
    pub fn can_buy(&self, t: Tech) -> bool {
        if !self.unlocked(t) || self.maxed(t) {
            return false;
        }
        match tdef(t).tree {
            Tree::Engineering => self.cash >= self.cost(t),
            Tree::Assay => self.nuggets as f64 >= self.cost(t),
        }
    }
    pub fn buy(&mut self, t: Tech) -> bool {
        if !self.can_buy(t) {
            return false;
        }
        let c = self.cost(t);
        match tdef(t).tree {
            Tree::Engineering => self.cash -= c,
            Tree::Assay => self.nuggets -= c as u32,
        }
        self.tech[t as usize] += 1;
        if t == Tech::Tailings {
            // re-wash the slag pile once: half of everything lost so far comes back
            let back = self.lost_oz * 0.5;
            self.lost_oz -= back;
            self.cash += back * self.price() * 0.8;
        }
        true
    }
    pub fn machine_ok(&self, k: MKind) -> bool {
        mdef(k).needs.is_none_or(|t| self.has(t))
    }
    pub fn contracts_done(&self) -> usize {
        CONTRACTS.iter().filter(|c| self.shipped_oz >= c.oz).count()
    }
    pub fn grant(&self) -> f32 {
        if self.contracts_done() >= 3 { 1.25 } else { 1.0 }
    }
    pub fn price(&self) -> f64 {
        let mut p = PRICE_OZ;
        if self.contracts_done() >= 1 {
            p *= 1.25;
        }
        if self.contracts_done() >= 4 {
            p *= 1.5;
        }
        p
    }
    pub fn belt_speed(&self) -> f32 {
        1.1 * (1.0 + 0.3 * self.lv(Tech::BeltSpeed) as f32) * self.grant()
    }
    /// loads per second
    pub fn dig_rate(&self, k: MKind) -> f32 {
        let base = match k {
            MKind::DigCrew => 0.28,
            MKind::SteamShovel => 0.8,
            _ => 1.8,
        };
        base * (1.0 + 0.25 * self.lv(Tech::DigSpeed) as f32) * self.grant()
    }
    pub fn dig_max_stratum(&self, k: MKind) -> usize {
        match k {
            MKind::DigCrew => 1,
            MKind::SteamShovel => 3,
            _ => 4,
        }
    }
    pub fn dig_reach(&self, k: MKind) -> f32 {
        match k {
            MKind::DigCrew => 6.0,
            MKind::SteamShovel => 8.0,
            _ => 10.0,
        }
    }
    pub fn wash_time(&self, k: MKind, kind: Kind) -> f32 {
        let base = match k {
            MKind::Rocker => 2.2,
            MKind::Trommel => 0.9,
            _ => 0.7,
        };
        let clay = if kind == Kind::Clay && k == MKind::Rocker { 3.0 } else { 1.0 };
        base * clay / (1.0 + 0.25 * self.lv(Tech::WashSpeed) as f32) / self.grant()
    }
    pub fn recovery(&self, k: MKind, kind: Kind) -> f64 {
        let base = match k {
            MKind::Rocker => 0.45,
            MKind::Trommel => 0.70,
            _ => 0.90,
        };
        let r = (base + 0.04 * self.lv(Tech::Recovery) as f64).min(0.998);
        let r = if self.has(Tech::Tailings) { r + (1.0 - r) * 0.5 } else { r };
        match kind {
            Kind::Quartz => r * 0.1, // boulders bounce off the screens
            Kind::Sulfide if k != MKind::AmalgamTable => r * 0.35,
            _ => r,
        }
    }
    pub fn stamp_time(&self) -> f32 {
        1.6 / (1.0 + 0.3 * self.lv(Tech::StampSync) as f32) / self.grant()
    }
    pub fn ingot_oz(&self) -> f64 {
        5.0 * (1.0 + self.lv(Tech::BigIngots) as f64)
    }
    pub fn smelt_time(&self) -> f32 {
        1.5 / (1.0 + 0.25 * self.lv(Tech::WashSpeed) as f32) / (1.0 + 0.3 * self.lv(Tech::BigIngots) as f32)
    }
    pub fn wagon_interval(&self) -> f32 {
        let base = 40.0 * 0.8f32.powi(self.lv(Tech::WagonSpeed) as i32);
        if self.contracts_done() >= 2 { base / 3.0 } else { base }
    }
    pub fn ping_chance(&self) -> f32 {
        0.55 + 0.11 * self.lv(Tech::Sensitivity) as f32
    }
    /// Cash for gold delivered: ingots at full price, loose gold at 80%.
    pub fn sell(&mut self, ingot_oz: f64, loose_oz: f64) -> f64 {
        let got = (ingot_oz + loose_oz * 0.8) * self.price();
        self.cash += got;
        self.shipped_oz += ingot_oz + loose_oz;
        got
    }
    pub fn flag(&mut self, f: &str) -> bool {
        if self.flags.iter().any(|x| x == f) {
            false
        } else {
            self.flags.push(f.into());
            true
        }
    }
}

pub fn money(v: f64) -> String {
    if v.abs() < 10_000.0 {
        format!("${:.0}", v.floor())
    } else if v.abs() < 1e6 {
        format!("${:.1}K", v / 1e3)
    } else {
        format!("${:.2}M", v / 1e6)
    }
}

pub fn oz_str(v: f64) -> String {
    if v < 100.0 {
        format!("{:.1} oz", v)
    } else {
        format!("{:.0} oz", v)
    }
}

pub fn tons_str(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.2}M tons", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0}K tons", v / 1e3)
    } else {
        format!("{:.0} tons", v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mountain_totals() {
        let mut m = Mountain::new();
        assert!(m.vol_total > 1000.0, "vol {}", m.vol_total);
        println!("volume {:.0} m3, loads {:.0}, tons/load {:.0}", m.vol_total, m.vol_total / LOAD_M3, m.tons_per_m3() * LOAD_M3);
        // digging every column to bedrock returns exactly the advertised gold and tonnage
        let mut oz = 0.0;
        let mut vol = 0.0;
        for i in 0..m.h.len() {
            let d = m.dig_cell(i, 1e9, 4);
            for s in 0..5 {
                oz += d[s] * m.oz_per_m3(s);
                vol += d[s];
            }
        }
        assert!((oz - TOTAL_OZ).abs() < 1.0, "oz {oz}");
        assert!((vol * m.tons_per_m3() - TOTAL_TONS).abs() < 10.0);
        assert!(m.remaining_frac().abs() < 1e-6);
    }

    #[test]
    fn digging_respects_hardness() {
        let mut m = Mountain::new();
        let idx = m.orig.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
        let d = m.dig_cell(idx, 1e9, 1);
        assert!(d[2] == 0.0 && d[0] > 0.0 && d[1] > 0.0);
        assert_eq!(m.surface_stratum(idx), Some(2));
        assert_eq!(m.dig_cell(idx, 1.0, 1).iter().sum::<f64>(), 0.0);
    }

    #[test]
    fn strata_boundaries() {
        assert_eq!(stratum_of(0.0), 0);
        assert_eq!(stratum_of(0.149), 0);
        assert_eq!(stratum_of(0.151), 1);
        assert_eq!(stratum_of(0.36), 2);
        assert_eq!(stratum_of(0.95), 4);
    }
}
