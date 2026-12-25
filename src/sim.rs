//! Fixed-step game simulation: no rendering, no device input, deterministic,
//! and serialisable so a battle can be saved.
use crate::{assets::scenario::{Condition, Scenario, Unit as Spawn}, input::Intent, terrain::Terrain};
use glam::{Vec2, Vec3, vec2, vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const DT: f32 = 1.0 / 120.0;
// Handling, damage and weapon numbers were measured by flying and shooting in
// the original with test missions; tank data is from its own information pages.
const RIDE: f32 = 6.0;
const DRAG: f32 = 0.22;
/// Thrust each second, as a share of top speed.
const THRUST: f32 = 0.505;
const CLIMB: f32 = 0.406;
/// Height above the ground, past the usual, where the lift gives out.
const CEILING: f32 = 85.0;
/// Keyboard turning: full rate, how fast it builds, and how fast it fades.
const TURN: f32 = 2.18;
const FADE: f32 = 2.5;
/// Thrusting forward dips the nose this far.
const LEAN: f32 = 0.0855;
/// Damage a piece of equipment takes before it fails, in thousands.
const GEAR: f32 = 44.4;
/// A tank is lost once this share of its equipment is.
const FATAL: f32 = 0.71;
const BUILDING: f32 = 1000.0;
/// How far a tank's sensors, and so its display and target lock, reach.
pub const REACH: f32 = 1280.0;
pub const DIFFICULTIES: [&str; 5] = ["Easiest", "Easy", "Normal", "Hard", "Hardest"];

pub struct Weapon {
    pub name: &'static str, pub label: &'static str, pub sound: &'static str,
    /// Speed on firing, then what it gains each second and where that stops.
    pub speed: f32, pub gain: f32, pub top: f32, pub life: f32,
    pub splash: f32, pub homing: f32,
    /// Effect on tanks, and on unarmoured buildings.
    pub vs_tank: f32, pub vs_building: f32,
}

pub const ROCKETS: usize = 0;
pub const RAIL: usize = 1;
pub const MISSILE: usize = 2;
pub const PLASMA: usize = 3;
pub const DESIGNATOR: usize = 4;
pub const MINE: usize = 5;

// Mines, the long-range missile, splash and homing are still estimates.
pub const WEAPONS: [Weapon; 6] = [
    Weapon { name: "Hyper-Velocity Rockets", label: "hv rockets", sound: "WeapHVR", speed: 350.0, gain: 330.0, top: 1100.0, life: 2.0, splash: 0.0, homing: 0.0, vs_tank: 1.0, vs_building: 1.0 },
    Weapon { name: "Rail Gun", label: "rail gun", sound: "WeapRail1", speed: 950.0, gain: 0.0, top: 950.0, life: 1.6, splash: 0.0, homing: 0.0, vs_tank: 1.17, vs_building: 1.0 },
    Weapon { name: "Missiles", label: "missiles", sound: "WeapSmartM8", speed: 60.0, gain: 220.0, top: 325.0, life: 7.0, splash: 10.0, homing: 1.9, vs_tank: 1.6, vs_building: 12.3 },
    Weapon { name: "Plasma Cannon", label: "plasma", sound: "WeapPlasma2", speed: 240.0, gain: 0.0, top: 240.0, life: 1.15, splash: 14.0, homing: 0.0, vs_tank: 1.0, vs_building: 12.3 },
    Weapon { name: "Laser Designator", label: "desig", sound: "WeapLaserSet", speed: 0.0, gain: 0.0, top: 0.0, life: 0.0, splash: 45.0, homing: 0.0, vs_tank: 1.0, vs_building: 12.3 },
    Weapon { name: "Mines", label: "mines", sound: "WeapMineC", speed: 0.0, gain: 0.0, top: 0.0, life: 90.0, splash: 18.0, homing: 0.0, vs_tank: 1.6, vs_building: 1.0 },
];

/// One weapon as fitted: its kind, damage in thousands, rounds (0 runs on
/// energy) and barrels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gun { pub kind: usize, pub power: f32, pub rounds: u32, pub barrels: u32 }
impl Gun {
    /// Seconds between shots, and the energy each shot takes.
    pub fn cycle(&self) -> (f32, f32) {
        let (wait, energy) = match self.kind {
            ROCKETS => (0.22, 0.0), MISSILE => (1.8, 0.0), DESIGNATOR => (12.0, 0.0), MINE => (0.8, 0.0),
            RAIL => match self.power as u32 { 0..=20 => (0.36, 12.0), 21..=25 => (0.33, 10.0), 26..=35 => (0.52, 14.7), _ => (0.42, 9.0) },
            _ => (2.0, match self.power as u32 { 0..=160 => 60.0, 161..=300 => 350.0, 301..=400 => 240.0, _ => 300.0 }),
        };
        (wait, energy * self.barrels as f32)
    }
}

pub struct Spec {
    pub kmh: f32, pub tons: u32, pub plate: f32,
    /// Whether the armour repairs itself.
    pub active: bool,
    pub battery: f32, pub refill: f32, pub engines: u8, pub plants: u8, pub sensors: u8, pub guns: Vec<Gun>,
}
/// Every tank, as the original's information pages describe it. None for
/// civilian vehicles.
pub fn spec(kind: &str) -> Option<Spec> {
    let gun = |kind, power, rounds| Gun { kind, power, rounds, barrels: 1 };
    let (hvr, msl, mine, plasma) = (|p, n| gun(ROCKETS, p, n), |p, n| gun(MISSILE, p, n), |p, n| gun(MINE, p, n), |p| gun(PLASMA, p, 0));
    let (rail, twin, desig) = (|p| gun(RAIL, p, 0), |power| Gun { kind: RAIL, power, rounds: 0, barrels: 2 }, gun(DESIGNATOR, 150.0, 0));
    let (kmh, tons, plate, active, battery, refill, engines, plants, sensors, guns) = match kind {
        "UTS1" => (498., 14, 20., true, 135., 19., 1, 1, 1, vec![hvr(15., 150), msl(35., 20), desig, mine(20., 30)]),
        "UTS1+" => (431., 16, 20., true, 135., 19., 1, 1, 1, vec![hvr(15., 300), msl(60., 20), desig, mine(50., 5)]),
        "UTS2" => (476., 14, 20., true, 135., 19., 1, 1, 2, vec![rail(25.), msl(35., 30), desig, mine(20., 10)]),
        "UTB" => (431., 20, 50., true, 135., 21., 1, 1, 1, vec![rail(25.), msl(60., 30)]),
        "UTB+" => (370., 18, 50., true, 135., 15., 1, 1, 1, vec![rail(25.), msl(35., 40), desig, mine(20., 30)]),
        "UTH" => (291., 29, 80., true, 270., 10., 1, 2, 1, vec![twin(25.), msl(60., 30), mine(50., 30)]),
        "UTD" => (179., 46, 50., true, 405., 9., 1, 3, 1, vec![hvr(15., 200), plasma(300.)]),
        "MTS" => (426., 13, 40., false, 120., 30., 1, 1, 1, vec![hvr(10., 200), msl(25., 20), desig, mine(30., 30)]),
        "MTB" => (426., 20, 80., false, 120., 20., 1, 1, 1, vec![rail(40.), msl(25., 50), desig, mine(30., 60)]),
        "MTH1" => (347., 24, 80., false, 120., 20., 1, 1, 1, vec![twin(40.), msl(80., 20), desig, mine(30., 60)]),
        "MTH1+" => (342., 33, 50., true, 240., 13., 2, 2, 1, vec![twin(40.), msl(80., 30)]),
        "MTH2" => (392., 43, 50., true, 240., 20., 2, 2, 1, vec![hvr(10., 300), msl(80., 20), plasma(160.), mine(30., 60)]),
        "MTD" => (235., 72, 80., false, 360., 10., 2, 3, 1, vec![hvr(10., 300), msl(80., 100), plasma(500.), mine(30., 60)]),
        "TTS" => (622., 9, 30., true, 100., 33., 1, 1, 1, vec![hvr(10., 50), msl(25., 10), desig, mine(20., 10)]),
        "TTS+" => (426., 13, 30., true, 200., 9., 1, 1, 2, vec![hvr(10., 100), msl(50., 30)]),
        "TTB1" => (364., 15, 70., true, 100., 10., 1, 1, 1, vec![rail(20.), msl(25., 20), desig, mine(20., 20)]),
        "TTB2" => (459., 22, 70., true, 200., 13., 1, 1, 1, vec![rail(20.), msl(50., 40)]),
        "TTH" => (353., 29, 70., true, 200., 13., 1, 1, 1, vec![twin(35.), msl(50., 60)]),
        "TTH+" => (330., 30, 100., true, 400., 16., 1, 1, 1, vec![twin(35.), msl(50., 60)]),
        "TTD" => (218., 47, 70., true, 400., 16., 1, 1, 1, vec![msl(50., 30), plasma(400.)]),
        _ => return None,
    };
    Some(Spec { kmh, tons, plate, active, battery, refill, engines, plants, sensors, guns })
}

/// What a tank is made of, besides its armour. A gun is known by its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gear { Engine, Plant, Sensor, Stealth, Gun(usize), Hull }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part { pub gear: Gear, pub left: f32, pub full: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Face { Front, Back, Left, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class { Vehicle, Turret, Building }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32, pub name: String, pub callsign: String, pub kind: String, pub team: u8, pub class: Class,
    pub target: bool, pub wingman: bool, pub decorative: bool, pub skill: i32,
    pub pos: Vec3, pub home: Vec3, pub vel: Vec3, pub yaw: f32, pub pitch: f32, pub radius: f32,
    /// What is left of each plate, by `Face`, and what they start with.
    pub armour: [f32; 4], pub plate: f32, repairs: f32, mending: [f32; 4],
    pub parts: Vec<Part>,
    pub top_speed: f32, pub guns: Vec<Gun>, pub slot: usize, pub cooldown: f32, pub ammo: [u32; 4],
    pub energy: f32, pub battery: f32, refill: f32,
    /// How far thrust has tipped the nose, and keyboard turning under way.
    lean: f32, spin: Vec2,
    /// Solid boxes, as (low, high) corners: x right, y up, z behind.
    #[serde(default)]
    pub boxes: Vec<(Vec3, Vec3)>,
    /// Counts down while a transport comes in to land.
    pub arriving: f32,
    /// Who last hit this unit, and when.
    pub hurt_by: Option<(u32, f32)>,
}

pub fn forward(yaw: f32, pitch: f32) -> Vec3 { vec3(-yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()) }
pub fn right(yaw: f32) -> Vec3 { vec3(yaw.cos(), 0.0, -yaw.sin()) }
/// Game units (x east, y north) to engine metres (x east, z south).
pub fn to_engine(p: Vec2) -> Vec2 { vec2(p.x, -p.y) / 64.0 }

impl Unit {
    fn spawn(id: u32, s: &Spawn, t: &Terrain) -> Self {
        let class = match (s.building, s.kind.ends_with("Turret")) { (false, _) => Class::Vehicle, (_, true) => Class::Turret, _ => Class::Building };
        let p = to_engine(s.pos);
        let tank = (class == Class::Vehicle).then(|| spec(&s.kind)).flatten();
        let whole = |gear, full| Part { gear, left: full, full };
        let mut parts = vec![];
        if let Some(t) = &tank {
            for (gear, n) in [(Gear::Sensor, t.sensors), (Gear::Plant, t.plants), (Gear::Engine, t.engines), (Gear::Stealth, (s.kind.get(1..3) == Some("TS")) as u8)] { parts.extend((0..n).map(|_| whole(gear, GEAR))); }
            parts.extend((0..t.guns.len()).map(|i| whole(Gear::Gun(i), GEAR)));
        } else { parts.push(whole(Gear::Hull, match class { Class::Vehicle if s.kind == "Jeep" => 36.0, Class::Vehicle => 42.0, _ => BUILDING })); }
        let radius = match class { Class::Vehicle => 9.0, Class::Turret => 15.0, Class::Building => 34.0 };
        let pos = vec3(p.x, t.height(p.x, p.y) + if class == Class::Vehicle { RIDE } else { 0.0 }, p.y);
        // Bunkers carry their owner's heaviest rail gun.
        let bunker = Gun { kind: RAIL, power: [25.0, 40.0, 35.0][s.team as usize % 3], rounds: 0, barrels: 2 };
        let mut u = Unit {
            id, name: s.name.clone(), callsign: s.callsign.clone(), kind: s.kind.clone(), team: s.team, class, target: s.target, wingman: s.wingman, decorative: s.decorative, skill: s.skill,
            pos, home: pos, vel: Vec3::ZERO, yaw: -s.dir.to_radians(), pitch: 0.0, radius,
            armour: [0.0; 4], plate: 0.0, repairs: 0.0, mending: [0.0; 4], parts, top_speed: 150.0 / 3.6, guns: vec![], slot: 0, cooldown: 0.0, ammo: [0; 4],
            energy: 400.0, battery: 400.0, refill: 40.0, lean: 0.0, spin: Vec2::ZERO, boxes: vec![], arriving: 0.0, hurt_by: None,
        };
        if class == Class::Turret { u.guns = vec![bunker]; }
        // Trucks have thin armour; only tanks have plates worth showing.
        if class == Class::Vehicle && tank.is_none() && s.kind != "Jeep" { u.plate = 10.0; }
        if let Some(t) = tank {
            (u.plate, u.top_speed, u.battery, u.refill) = (t.plate, t.kmh / 3.6, t.battery, t.battery / t.refill);
            // United System armour mends faster than the others'.
            u.repairs = if !t.active { 0.0 } else if s.kind.starts_with('U') { 1.11 } else { 0.64 };
            u.guns = t.guns;
        }
        u.mend();
        u
    }
    /// As good as new.
    fn mend(&mut self) {
        (self.armour, self.mending, self.energy) = ([self.plate; 4], [0.0; 4], self.battery);
        for p in &mut self.parts { p.left = p.full; }
        self.ammo = std::array::from_fn(|i| self.guns.get(i).map_or(0, |g| g.rounds));
    }
    /// The middle of what can be hit, and where shots should aim.
    pub fn centre(&self) -> Vec3 {
        if let Some((lo, hi)) = self.bounds() { return self.to_world((lo + hi) / 2.0); }
        self.pos + Vec3::Y * match self.class { Class::Vehicle => 1.0, Class::Turret => 14.0, Class::Building => 16.0 }
    }
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> { self.boxes.iter().copied().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) }
    fn to_world(&self, v: Vec3) -> Vec3 { self.pos + right(self.yaw) * v.x + Vec3::Y * v.y - forward(self.yaw, 0.0) * v.z }
    fn to_local(&self, p: Vec3) -> Vec3 { let d = p - self.pos; vec3(d.dot(right(self.yaw)), d.y, -d.dot(forward(self.yaw, 0.0))) }
    /// How far a point is from the unit's surface; below zero is inside.
    pub fn gap(&self, p: Vec3) -> f32 {
        if self.boxes.is_empty() { return self.centre().distance(p) - self.radius; }
        let p = self.to_local(p);
        self.boxes.iter().map(|b| { let o = (b.0 - p).max(p - b.1); o.max(Vec3::ZERO).length() + o.max_element().min(0.0) }).fold(f32::MAX, f32::min)
    }
    /// How to move something round that overlaps this unit until it doesn't.
    fn push_out(&self, p: Vec3, r: f32) -> Option<Vec3> {
        let mut at = self.to_local(p);
        let from = at;
        for b in &self.boxes {
            let near = at.clamp(b.0, b.1);
            let d = at - near;
            if d.length() >= r { continue; }
            if d.length() > 1e-3 { at = near + d.normalize() * r; continue; }
            // Inside: leave by the closest wall, or the roof.
            let ways = [(at.x - b.0.x, Vec3::NEG_X), (b.1.x - at.x, Vec3::X), (at.z - b.0.z, Vec3::NEG_Z), (b.1.z - at.z, Vec3::Z), (b.1.y - at.y, Vec3::Y)];
            let w = ways.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            at += w.1 * (w.0 + r);
        }
        let d = at - from;
        (d != Vec3::ZERO).then(|| right(self.yaw) * d.x + Vec3::Y * d.y - forward(self.yaw, 0.0) * d.z)
    }
    /// Whether a shot of the given width meets the unit between two points.
    fn crossed(&self, a: Vec3, b: Vec3, wide: f32) -> bool {
        if self.boxes.is_empty() {
            let (c, seg) = (self.centre(), b - a);
            let u = ((c - a).dot(seg) / seg.length_squared().max(1e-6)).clamp(0.0, 1.0);
            return (a + seg * u - c).length() < self.radius + wide;
        }
        let (a, b) = (self.to_local(a), self.to_local(b));
        let d = b - a;
        self.boxes.iter().any(|x| {
            let (mut t0, mut t1) = (0.0f32, 1.0f32);
            for i in 0..3 {
                let (lo, hi) = (x.0[i] - wide, x.1[i] + wide);
                if d[i].abs() < 1e-6 { if a[i] < lo || a[i] > hi { return false; } continue; }
                let (p, q) = ((lo - a[i]) / d[i], (hi - a[i]) / d[i]);
                (t0, t1) = (t0.max(p.min(q)), t1.min(p.max(q)));
            }
            t0 <= t1
        })
    }
    /// The kind of weapon in a slot, and the one selected.
    pub fn kind_at(&self, slot: usize) -> Option<usize> { self.guns.get(slot).map(|g| g.kind) }
    pub fn gun(&self) -> Option<Gun> { self.guns.get(self.slot).copied() }
    pub fn weapon(&self) -> Option<&'static Weapon> { self.gun().map(|g| &WEAPONS[g.kind]) }
    /// What the HUD shows for a slot: rounds left, or recharge out of 100.
    pub fn rounds(&self, slot: usize) -> f32 {
        let Some(g) = self.guns.get(slot) else { return 0.0 };
        if g.rounds > 0 { return self.ammo[slot] as f32; }
        if slot == self.slot { 100.0 * (1.0 - self.cooldown / g.cycle().0).clamp(0.0, 1.0) } else { 100.0 }
    }
    /// The share of a kind of equipment that still works. Damage weakens it
    /// before it fails.
    pub fn works(&self, gear: Gear) -> f32 {
        let (n, sum) = self.parts.iter().filter(|p| p.gear == gear).fold((0, 0.0), |a, p| (a.0 + 1, a.1 + if p.left <= 0.0 { 0.0 } else { 0.5 + 0.5 * p.left / p.full }));
        if n == 0 { 1.0 } else { sum / n as f32 }
    }
    pub fn stealthy(&self) -> bool { self.parts.iter().any(|p| p.gear == Gear::Stealth && p.left > 0.0) }
    pub fn tank(&self) -> bool { self.class == Class::Vehicle && !self.guns.is_empty() }
    /// The share of the equipment that is gone.
    fn lost(&self) -> f32 { let (l, f) = self.parts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.left.max(0.0), a.1 + p.full)); 1.0 - l / f }
    /// As the target display counts it: ten points a plate, and the rest for
    /// what is inside.
    pub fn health(&self) -> f32 {
        if !self.tank() { return 1.0 - self.lost(); }
        1.0 - self.armour.iter().map(|a| 0.1 * (1.0 - a / self.plate)).sum::<f32>() - 0.6 * self.lost()
    }
    pub fn alive(&self) -> bool { self.lost() < if self.class == Class::Vehicle { FATAL } else { 0.999 } }
    /// The most energy the power plants can hold just now.
    pub fn capacity(&self) -> f32 { self.battery * self.works(Gear::Plant) }
    /// The power plants refill the battery; self-repairing armour draws on it.
    fn recharge(&mut self) {
        let works = self.works(Gear::Plant);
        self.energy = (self.energy + self.refill * works * DT).min(self.capacity());
        if self.repairs == 0.0 { return; }
        for (p, wait) in self.armour.iter_mut().zip(&mut self.mending) {
            // A plate that is quite gone takes a while to start again.
            if *p <= 0.0 && *wait < 17.0 { *wait += DT; continue; }
            if *p < self.plate && self.energy > 1.0 { *p = (*p + self.repairs * works * DT).min(self.plate); self.energy -= DT; }
        }
    }
    /// Which plate is hit by something travelling along `dir`.
    pub fn face(&self, dir: Vec3) -> Face {
        let (f, r) = (-dir.dot(forward(self.yaw, 0.0)), -dir.dot(right(self.yaw)));
        if f.abs() >= r.abs() { if f >= 0.0 { Face::Front } else { Face::Back } } else if r >= 0.0 { Face::Right } else { Face::Left }
    }
    /// A plate soaks damage until spent; the rest reaches the equipment behind
    /// it. Returns what this broke, in the original's words.
    pub fn damage(&mut self, dir: Vec3, amount: f32) -> Vec<String> {
        let face = self.face(dir);
        let plate = &mut self.armour[face as usize];
        let (had, soaked) = (*plate, amount.min(*plate));
        *plate -= soaked;
        let mut rest = amount - soaked;
        let mut news = vec![];
        if had > 0.0 && *plate <= 0.0 { self.mending[face as usize] = 0.0; if self.tank() { news.push(format!("{} armor plate depleted", ["Front", "Rear", "Left", "Right"][face as usize])); } }
        // Equipment nearest the hit goes first.
        let near = |g: Gear| match (face, g) {
            (Face::Front, Gear::Sensor) | (Face::Back, Gear::Engine) => 0, (Face::Left | Face::Right, Gear::Plant) => 0,
            (_, Gear::Gun(i)) => 1 + (i as i32 & 1) * 2, (_, Gear::Plant) => 2, (_, Gear::Stealth) => 4, _ => 5,
        };
        let mut order: Vec<usize> = (0..self.parts.len()).collect();
        order.sort_by_key(|&i| near(self.parts[i].gear));
        for i in order {
            let p = &mut self.parts[i];
            if rest <= 0.0 { break; }
            if p.left <= 0.0 { continue; }
            let took = rest.min(p.left);
            p.left -= took;
            rest -= took;
            if p.left > 0.0 { continue; }
            let gear = p.gear;
            let all = self.parts.iter().filter(|p| p.gear == gear).count() > 1 && self.parts.iter().all(|p| p.gear != gear || p.left <= 0.0);
            let name = match gear {
                Gear::Sensor => "Sensor", Gear::Engine => "Engine", Gear::Plant => "Power plant", Gear::Stealth => "Stealth equipment", Gear::Hull => continue,
                Gear::Gun(i) => match self.guns[i] { Gun { kind: RAIL, barrels: 2, .. } => "Rail guns", g => ["Rockets", "Rail gun", "Missiles", "Plasma cannon", "Laser designator", "Mines"][g.kind] },
            };
            news.push(format!("{name}{} destroyed", if all { "s" } else { "" }));
        }
        news
    }
    /// Where the guns point: thrust tips the nose, and the aim with it.
    pub fn aim(&self) -> f32 { self.pitch - self.lean }
    fn drive(&mut self, i: &Intent, t: &Terrain) {
        self.cooldown = (self.cooldown - DT).max(0.0);
        self.arriving = (self.arriving - DT).max(0.0);
        self.recharge();
        let slow = if i.precise { 0.35 } else { 1.0 };
        if i.keys {
            // Keys build up a turn that fades once they are let go.
            for (spin, want) in [(&mut self.spin.x, i.aim_rate.x), (&mut self.spin.y, i.aim_rate.y * 0.6)] {
                if want == 0.0 || want * *spin < 0.0 { *spin *= 1.0 - (FADE * DT).min(1.0); }
                if want != 0.0 { *spin = (*spin + want * TURN * DT).clamp(-TURN * want.abs(), TURN * want.abs()); }
            }
            if i.aim_rate.y == 0.0 { self.pitch *= 1.0 - (0.15 + 0.6 * self.vel.length() / self.top_speed) * DT; }
        } else { self.spin = i.aim_rate * vec2(TURN, 1.3); }
        self.yaw -= self.spin.x * slow * DT + i.aim_delta.x;
        self.pitch = (self.pitch + self.spin.y * slow * DT + i.aim_delta.y).clamp(-0.8, 0.8);
        if self.class != Class::Vehicle { return; }
        self.lean += (i.drive.y * LEAN - self.lean) * 3.0 * DT;
        let works = self.works(Gear::Engine);
        let top = self.top_speed * works;
        self.vel += (forward(self.yaw, 0.0) * i.drive.y + right(self.yaw) * i.drive.x) * top * THRUST * DT;
        // Look ahead so fast tanks rise over ridges instead of ramming them.
        let ground = [0.0, 0.2, 0.45].map(|s| { let p = self.pos + self.vel * s; t.height(p.x, p.z) }).into_iter().fold(f32::MIN, f32::max);
        let high = self.pos.y - ground - RIDE;
        if i.lift < 0.0 && high > 0.0 || i.lift > 0.0 && high < CEILING {
            self.vel.y += i.lift * top * CLIMB * DT;
        } else {
            // Left alone it settles back to its usual height.
            let want = if high < 0.0 { high * -5.0 } else { high.min(if i.lift > 0.0 { high - CEILING } else { high }) * -0.75 };
            self.vel.y += ((want - self.vel.y) * 8.0).clamp(-140.0, 420.0) * DT;
        }
        let flat = vec2(self.vel.x, self.vel.z) * (1.0 - DRAG * DT);
        let flat = flat.clamp_length_max(top.max(flat.length() - self.top_speed * THRUST * DT));
        (self.vel.x, self.vel.z) = (flat.x, flat.y);
        self.vel.y *= 1.0 - DRAG * DT;
        self.pos += self.vel * DT;
        let floor = t.height(self.pos.x, self.pos.z) + 3.0;
        if self.pos.y < floor { self.pos.y = floor; self.vel.y = self.vel.y.max(0.0); }
        if t.clamp(&mut self.pos) { self.vel.x = 0.0; self.vel.z = 0.0; }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Shot { pub pos: Vec3, pub vel: Vec3, pub team: u8, pub owner: u32, pub weapon: usize, pub power: f32, pub life: f32, pub target: Option<u32> }
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlastKind { Hit, Ground, Wreck }
#[derive(Clone, Serialize, Deserialize)]
pub struct Blast { pub pos: Vec3, pub age: f32, pub size: f32, pub kind: BlastKind }
#[derive(Clone, Serialize, Deserialize)]
pub struct Mine { pub pos: Vec3, pub team: u8, pub owner: u32, pub power: f32, pub age: f32 }
/// A long-range missile on its way to a designated point.
#[derive(Clone, Serialize, Deserialize)]
pub struct Strike { pub pos: Vec3, pub from: Vec3, pub team: u8, pub owner: u32, pub power: f32, pub eta: f32, pub total: f32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Outcome { #[default] Playing, Won, Lost }
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Fired(usize), Selected(&'static str), Hurt(f32), Killed(String),
    /// Text for the player, with an optional voice recording.
    Message(String, String), Notice(String),
    /// Something of the player's broke.
    Alert(String),
    Sound(&'static str, Vec3), Accomplished, Ended(Outcome),
}

/// Formation orders, as on the manual's wingman menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Command { #[default] FireAtWill, GroupFire, CoverMe, CeaseFire }
impl Command { pub fn label(self) -> &'static str { match self { Self::FireAtWill => "Fire at will", Self::GroupFire => "Group fire", Self::CoverMe => "Cover me", Self::CeaseFire => "Cease fire" } } }
/// Orders to a single wingman, given from the map.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Order { FlyTo(Vec3), Sentry(Vec3), Attack(u32) }

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Light { on: bool, fired: bool, since: f32 }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Goal { Hold, Go(Vec3), Hunt(u32), Guard(Vec3), Leave(Vec3) }

#[derive(Clone, Serialize, Deserialize)]
struct Squad { team: u8, name: String, plan: Option<String>, step: usize, since: f32, goal: Goal, until: f32, waypoint: usize }

/// Limits used by the training mission.
#[derive(Clone, Serialize, Deserialize)]
pub struct Rules { pub movement: bool, pub firing: bool, pub enemies_still: bool, pub turrets_off: bool, pub free_ammo: bool }
impl Default for Rules { fn default() -> Self { Self { movement: true, firing: true, enemies_still: false, turrets_off: false, free_ammo: false } } }

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Tally { pub destroyed: (u32, u32), pub lost: (u32, u32), pub rating: f32 }
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Score { pub wingmen: Tally, pub tanks: Tally, pub vehicles: Tally, pub buildings: Tally, pub difficulty: f32, pub saving: f32, pub total: f32, pub time: f32 }

/// The pilot's standing in the campaign, which some triggers ask about.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Standing { pub rating: f32, pub rank: String }

#[derive(Serialize, Deserialize)]
pub struct World {
    #[serde(skip, default = "Terrain::empty")]
    pub terrain: Terrain,
    #[serde(skip)]
    pub mission: Scenario,
    /// Index 0 is always the player.
    pub units: Vec<Unit>,
    pub wrecks: Vec<Unit>,
    /// Ruins that were there from the start.
    pub ruins: Vec<Unit>,
    reserve: Vec<Unit>,
    away: Vec<Unit>,
    returning: Vec<(f32, Unit)>,
    pub shots: Vec<Shot>, pub mines: Vec<Mine>, pub strikes: Vec<Strike>, pub blasts: Vec<Blast>,
    pub target: Option<u32>, pub target_locked: bool,
    pub waypoint: Option<Vec3>,
    pub outcome: Outcome,
    /// Objectives met; the player chooses when to finish.
    pub accomplished: bool,
    boarding: bool,
    pub time: f32,
    pub difficulty: usize,
    pub saves: u32,
    pub active_sensors: bool,
    pub command: Command,
    pub orders: HashMap<u32, Order>,
    pub rules: Rules,
    pub standing: Standing,
    /// Units the player's side can currently see.
    pub visible: HashSet<u32>,
    /// Enemy buildings the player's side has seen, and thinks still stand.
    #[serde(default)]
    pub known: HashSet<u32>,
    /// Whether the enemy can see the player.
    pub tracked: bool,
    seen: HashSet<String>,
    lights: HashMap<String, Light>,
    squads: Vec<Squad>,
    finished: HashSet<String>,
    totals: [[u32; 3]; 2],
    wingmen: u32,
    tick: u64,
    seed: u32,
}

fn matches(pattern: &str, name: &str) -> bool { pattern.strip_suffix('*').map_or(pattern == name, |p| name.starts_with(p)) }
fn category(u: &Unit) -> usize { if u.tank() { 0 } else if u.class == Class::Vehicle { 1 } else { 2 } }

impl World {
    pub fn new(terrain: Terrain, mission: Scenario, difficulty: usize, standing: Standing) -> Self {
        let (mut units, mut ruins, mut reserve) = (vec![], vec![], vec![]);
        for (i, s) in std::iter::once(&mission.player).chain(&mission.units).enumerate() {
            let u = Unit::spawn(i as u32, s, &terrain);
            if s.destroyed { ruins.push(u) } else if s.inactive { reserve.push(u) } else { units.push(u) }
        }
        let mine = mission.player.team;
        let mut totals = [[0; 3]; 2];
        for u in units[1..].iter().chain(&reserve).filter(|u| !u.wingman && !u.decorative) { totals[(u.team == mine) as usize][category(u)] += 1; }
        let mut w = World {
            wingmen: units.iter().filter(|u| u.wingman).count() as u32,
            known: mission.units.iter().zip(1..).filter(|(u, _)| u.seen && u.building && u.team != mine).map(|(_, id)| id).collect(),
            seen: mission.units.iter().filter(|u| u.seen).map(|u| u.name.clone()).collect(),
            terrain, mission, units, wrecks: vec![], ruins, reserve, away: vec![], returning: vec![], shots: vec![], mines: vec![], strikes: vec![], blasts: vec![],
            target: None, target_locked: false, waypoint: None, outcome: Outcome::Playing, accomplished: false, boarding: false, time: 0.0, difficulty: difficulty.min(4), saves: 0,
            active_sensors: true, command: Command::FireAtWill, orders: HashMap::new(), rules: Rules { free_ammo: difficulty == 0, ..Default::default() }, standing,
            visible: HashSet::new(), tracked: false, lights: HashMap::new(), squads: vec![], finished: HashSet::new(), totals, tick: 0, seed: 0x2F6E_2B1,
        };
        w.muster();
        w.look();
        w
    }

    /// Restores what isn't kept in a save.
    pub fn resume(&mut self, terrain: Terrain, mission: Scenario) { (self.terrain, self.mission) = (terrain, mission); }

    /// Gives every unit its solid shape, by kind and owner.
    pub fn shape(&mut self, of: impl Fn(&str, u8) -> Vec<(Vec3, Vec3)>) {
        for u in self.units.iter_mut().chain(&mut self.ruins).chain(&mut self.reserve) { u.boxes = of(&u.kind, u.team); }
    }

    fn random(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; (self.seed >> 8) as f32 / (1 << 24) as f32 }
    pub fn player(&self) -> &Unit { &self.units[0] }
    pub fn unit(&self, id: u32) -> Option<&Unit> { self.units.iter().find(|u| u.id == id) }
    pub fn place(&self, name: &str) -> Option<Vec3> {
        if let Some(u) = self.units.iter().find(|u| u.name == name) { return Some(u.pos); }
        let p = to_engine(self.mission.locations.iter().find(|l| l.0 == name)?.1);
        Some(vec3(p.x, self.terrain.height(p.x, p.y), p.y))
    }

    /// Groups vehicles by name, so that each group can follow a plan.
    fn muster(&mut self) {
        for u in self.units.iter().filter(|u| u.class == Class::Vehicle && !u.wingman && u.id != 0) {
            if !self.squads.iter().any(|s| s.team == u.team && s.name == u.name) {
                self.squads.push(Squad { team: u.team, name: u.name.clone(), plan: None, step: 0, since: 0.0, goal: Goal::Hold, until: 0.0, waypoint: 0 });
            }
        }
    }

    // ---- Sensors ---------------------------------------------------------

    fn sensor_range(&self, u: &Unit) -> f32 {
        if u.kind.ends_with("Sensor") { return 3600.0; }
        match u.class { Class::Turret => 1200.0, Class::Building => 700.0, Class::Vehicle => REACH * u.works(Gear::Sensor) * if u.id == 0 && !self.active_sensors { 0.5 } else { 1.0 } }
    }
    fn detects(&self, by: &Unit, u: &Unit) -> bool {
        // Active sensors give their user away; stealth tanks hide well.
        let hidden = if u.stealthy() { 0.45 } else { 1.0 } * if u.id == 0 && !self.active_sensors { 0.7 } else { 1.0 };
        let r = self.sensor_range(by) * hidden;
        by.pos.distance_squared(u.pos) < r * r
    }
    fn look(&mut self) {
        let mine = self.units[0].team;
        let f = &self.mission.federations;
        let mut visible = HashSet::new();
        for u in &self.units {
            let side = &f[u.team as usize % 3];
            let told = (side.disclose_targets && u.target) || (side.disclose_buildings && u.class != Class::Vehicle) || (side.disclose_vehicles && u.class == Class::Vehicle);
            if u.team == mine || told || self.difficulty == 0 || self.units.iter().any(|b| b.team == mine && self.detects(b, u)) { visible.insert(u.id); }
            if !self.seen.contains(&u.name) && self.units.iter().any(|b| b.team != u.team && self.detects(b, u)) { self.seen.insert(u.name.clone()); }
        }
        self.known.extend(self.units.iter().filter(|u| u.team != mine && u.class != Class::Vehicle && visible.contains(&u.id)).map(|u| u.id));
        // One lost out of sight stays on the map until someone looks.
        let gone: Vec<u32> = self.wrecks.iter().filter(|x| self.known.contains(&x.id) && (self.difficulty == 0 || f[x.team as usize % 3].disclose_buildings || self.units.iter().any(|b| b.team == mine && self.detects(b, x)))).map(|x| x.id).collect();
        for id in gone { self.known.remove(&id); }
        self.visible = visible;
        self.tracked = self.units[1..].iter().any(|b| b.team != mine && b.class != Class::Building && self.detects(b, &self.units[0]));
    }

    // ---- Mission logic ---------------------------------------------------

    fn members(&self, pattern: &str) -> impl Iterator<Item = &Unit> { let p = pattern.to_string(); self.units.iter().chain(&self.away).filter(move |u| u.alive() && matches(&p, &u.name)) }
    fn known(&self, pattern: &str) -> bool { self.members(pattern).next().is_some() || self.wrecks.iter().chain(&self.ruins).any(|u| matches(pattern, &u.name)) }

    /// `None` when a condition isn't understood, so that it can't misfire.
    fn check(&self, c: &Condition, since: f32) -> Option<bool> {
        let a = |i: usize| c.args.get(i).map(String::as_str);
        let n = |i: usize| a(i).and_then(|v| v.parse::<f32>().ok());
        // "Is" conditions want at least this many; "Not" is the opposite.
        let count = |least: usize| self.members(a(0).unwrap_or("")).count() >= least;
        let many = || if c.args.len() > 2 { c.args.iter().all(|x| self.members(x).next().is_some()) } else { count(n(1).map_or(1, |v| v as usize)) };
        let near = |r: f32| self.place(a(1).unwrap_or("")).map(|p| self.members(a(0).unwrap_or("")).any(|u| vec2(u.pos.x - p.x, u.pos.z - p.z).length() < r / 64.0));
        let seen = || { let least = n(1).map_or(1, |v| v as usize); self.seen.iter().filter(|s| matches(a(0).unwrap_or(""), s)).count() >= least };
        let together = |r: f32| { let v: Vec<Vec3> = self.members(a(0).unwrap_or("")).map(|u| u.pos).collect(); v.iter().all(|p| v.iter().all(|q| p.distance(*q) < r / 64.0)) };
        Some(match c.call.as_str() {
            "IsIntact" | "IsFunctional" => many(),
            // Things not on the field yet can't have been destroyed.
            "NotIntact" | "NotFunctional" => if c.args.len() > 2 { c.args.iter().all(|x| self.known(x) && self.members(x).next().is_none()) } else { self.known(a(0)?) && !self.reserve.iter().any(|u| matches(a(0).unwrap(), &u.name)) && !many() },
            "IsTrue" => self.on(a(0)?),
            "NotTrue" => !self.on(a(0)?),
            "IsSeen" => seen(),
            "NotSeen" => !seen(),
            "IsGroupAtLocation" => near(n(2)?)?,
            "NotGroupAtLocation" => !near(n(2)?)?,
            "IsGroupTogether" => together(n(1)?),
            "NotGroupTogether" => !together(n(1)?),
            "IsPassed" => self.time >= n(0)?,
            "Wait" => match n(0) { Some(t) => self.time - since >= t, None => self.on(a(0)?) },
            "IsFinished" => self.finished.contains(a(0)?),
            "IsExecuting" => self.squads.iter().any(|s| s.plan.as_deref() == a(0) && self.members(&s.name).next().is_some()),
            "IsMissionScore" => self.accomplished && self.score().total >= n(0)?,
            "IsCampaignScore" => self.standing.rating >= n(0)?,
            "IsRank" => self.standing.rank.eq_ignore_ascii_case(a(0)?),
            _ => return None,
        })
    }
    fn on(&self, trigger: &str) -> bool { trigger == "Default" || self.lights.get(trigger).is_some_and(|l| l.on) }

    /// Conditions are all needed, except that Or() starts an alternative.
    fn holds(&self, c: &[Condition], since: f32) -> bool {
        c.split(|c| c.call == "Or").any(|part| !part.is_empty() && part.iter().all(|c| self.check(c, since) == Some(true)))
    }

    /// Names of condition forms this mission uses that aren't understood.
    pub fn unsupported(&self) -> Vec<String> {
        let mut v: Vec<String> = self.mission.triggers.iter().flat_map(|t| &t.conditions).filter(|c| c.call != "Or" && self.check(c, 0.0).is_none()).map(|c| format!("{}({})", c.call, c.args.join(","))).collect();
        v.sort();
        v.dedup();
        v
    }

    fn run_triggers(&mut self, ev: &mut Vec<Event>) {
        let mut now = vec![];
        if !self.lights.contains_key("Default") { self.lights.insert("Default".into(), Light { on: true, fired: true, since: 0.0 }); now.push("Default".to_string()); }
        for i in 0..self.mission.triggers.len() {
            let t = &self.mission.triggers[i];
            let l = self.lights.get(&t.name).copied().unwrap_or(Light { since: self.time, ..Default::default() });
            let on = (l.on && t.latched) || self.holds(&t.conditions, l.since);
            // Repeating triggers act each time they come on.
            if on && !l.on && !(t.latched && l.fired) { now.push(t.name.clone()); }
            self.lights.insert(t.name.clone(), Light { on, fired: l.fired || on, since: l.since });
        }
        for name in now { for a in self.mission.actions.clone().into_iter().filter(|a| a.trigger == name) { self.act(&a.kind, &a.param, &a.voice, ev); } }
        if self.boarding && !self.accomplished && self.units[1..].iter().any(|u| u.team == self.units[0].team && u.kind.ends_with("Spaceship") && u.pos.distance(self.units[0].pos) < 260.0) { self.accomplish(ev); }
        // Scenarios without a script are won by clearing the enemy's marked
        // targets, or all of its tanks if none are marked.
        if !self.mission.actions.iter().any(|a| matches!(a.kind.as_str(), "Win" | "Retreat")) && self.outcome == Outcome::Playing {
            let mine = self.units[0].team;
            let left = |ours: bool, want: &dyn Fn(&Unit) -> bool| self.units[1..].iter().chain(&self.reserve).any(|u| (u.team == mine) == ours && want(u));
            let had = |ours: bool, want: &dyn Fn(&Unit) -> bool| self.wrecks.iter().any(|u| (u.team == mine) == ours && want(u));
            let (goal, tank) = (|u: &Unit| u.target, |u: &Unit| u.tank());
            let marked = left(false, &goal) || had(false, &goal);
            let done = if marked { !left(false, &goal) } else { had(false, &tank) && !left(false, &tank) };
            let lost = had(true, &goal) && !left(true, &goal);
            if done && !self.accomplished { self.accomplish(ev); }
            if lost { self.end(Outcome::Lost, "All friendly targets have been destroyed", "", ev); }
        }
    }

    fn act(&mut self, kind: &str, param: &str, voice: &str, ev: &mut Vec<Event>) {
        match kind {
            "SetWaypoint" => self.waypoint = self.place(param).or(self.waypoint),
            "Text" => ev.push(Event::Message(param.into(), voice.into())),
            "Retreat" => { self.boarding = true; ev.push(Event::Message(param.into(), voice.into())); }
            "Win" => { if !param.is_empty() || !voice.is_empty() { ev.push(Event::Message(param.into(), voice.into())); } self.accomplish(ev); }
            "Defeat" => self.end(Outcome::Lost, param, voice, ev),
            "Activate" => {
                let names: Vec<&str> = param.split(',').map(str::trim).collect();
                let (go, stay) = std::mem::take(&mut self.reserve).into_iter().partition(|u: &Unit| names.iter().any(|n| matches(n, &u.name)));
                self.reserve = stay;
                for mut u in go {
                    if u.kind.ends_with("Spaceship") { u.arriving = 14.0; ev.push(Event::Sound("Teleport", u.pos)); }
                    self.units.push(u);
                }
                self.muster();
            }
            _ => {}
        }
    }
    fn accomplish(&mut self, ev: &mut Vec<Event>) { if !self.accomplished && self.outcome == Outcome::Playing { self.accomplished = true; ev.push(Event::Accomplished); } }
    fn end(&mut self, o: Outcome, why: &str, voice: &str, ev: &mut Vec<Event>) {
        if self.outcome != Outcome::Playing || (o == Outcome::Lost && self.accomplished && !why.is_empty()) { return; }
        self.outcome = o;
        if !why.is_empty() { ev.push(Event::Message(why.into(), voice.into())); }
        ev.push(Event::Ended(o));
    }
    /// Ends an accomplished mission, unless the player is in a fight.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut ev = vec![];
        if !self.accomplished { return ev; }
        let p = &self.units[0];
        if p.hurt_by.is_some_and(|h| self.time - h.1 < 5.0) { ev.push(Event::Notice("You can't leave while under fire".into())); return ev; }
        self.run_triggers(&mut ev);
        self.end(Outcome::Won, "", "", &mut ev);
        ev
    }

    /// What the mission awards, going by which triggers are on.
    pub fn awards(&self) -> Vec<&crate::assets::scenario::Bonus> { self.mission.bonuses.iter().filter(|b| self.on(&b.trigger)).collect() }

    /// The original's exact formula isn't known; this has the same parts and
    /// a similar scale, with 100 being an average result.
    pub fn score(&self) -> Score {
        let mine = self.units[0].team;
        let tally = |c: usize, weight: f32| {
            let n = |ours: bool| self.wrecks.iter().filter(|u| u.id != 0 && !u.wingman && !u.decorative && (u.team == mine) == ours && category(u) == c).count() as u32;
            let (d, l, of, ours) = (n(false), n(true), self.totals[0][c], self.totals[1][c]);
            let share = |a: u32, b: u32| if b == 0 { 0.0 } else { a as f32 / b as f32 };
            Tally { destroyed: (d, of.max(d)), lost: (l, ours.max(l)), rating: weight * share(d, of).min(1.0) * (1.0 - 0.5 * share(l, ours).min(1.0)) }
        };
        let gone = self.wrecks.iter().filter(|u| u.wingman).count() as u32;
        let wingmen = Tally { destroyed: (0, 0), lost: (gone, self.wingmen), rating: if self.wingmen == 0 { 15.0 } else { 30.0 * (1.0 - gone as f32 / self.wingmen as f32) } };
        let (tanks, vehicles, buildings) = (tally(0, 35.0), tally(1, 12.0), tally(2, 28.0));
        let k = 93.0 / self.mission.normal_score;
        let raw = (wingmen.rating + tanks.rating + vehicles.rating + buildings.rating) * k;
        let difficulty = raw * [0.0, 0.5, 1.0, 1.5, 2.0][self.difficulty];
        let saving = raw * match self.saves { 0 => 0.5, 1 => 0.25, _ => 0.0 };
        Score { wingmen, tanks, vehicles, buildings, difficulty, saving, total: raw + difficulty + saving, time: self.time }
    }

    // ---- Computer pilots -------------------------------------------------

    fn nearest(&self, from: Vec3, want: impl Fn(&Unit) -> bool) -> Option<&Unit> { self.units.iter().filter(|u| want(u)).min_by(|a, b| a.pos.distance_squared(from).total_cmp(&b.pos.distance_squared(from))) }

    fn command_squads(&mut self) {
        for i in 0..self.squads.len() {
            let s = self.squads[i].clone();
            let Some(lead) = self.units.iter().find(|u| u.team == s.team && u.name == s.name).cloned() else {
                // A squad that is gone has nothing left to do.
                if let Some(p) = &s.plan && self.away.iter().any(|u| u.name == s.name) { self.finished.insert(p.clone()); }
                continue;
            };
            let best = self.mission.orders.iter().filter(|o| o.team == s.team && self.on(&o.trigger) && o.group.as_deref().is_none_or(|g| matches(g, &s.name)) && !self.finished.contains(&o.plan)).max_by_key(|o| (o.group.is_some(), o.importance)).map(|o| o.plan.clone());
            let mut n = s.clone();
            if best != s.plan { (n.plan, n.step, n.since, n.waypoint) = (best, 0, self.time, 0); }
            if let Some(plan) = n.plan.clone() {
                let steps = self.mission.plans.get(&plan).cloned().unwrap_or_default();
                match steps.get(n.step) {
                    None => { self.finished.insert(plan); n.goal = Goal::Guard(lead.pos); n.plan = None; }
                    Some(c) => match self.carry_out(c, &mut n, &lead, i) { Some(g) => n.goal = g, None => { n.step = if c.call == "Repeat" { 0 } else { n.step + 1 }; n.since = self.time; n.waypoint = 0; } },
                }
            } else if self.time >= n.until || matches!(n.goal, Goal::Hunt(id) if self.unit(id).is_none()) {
                n.until = self.time + 25.0 + self.random() * 25.0;
                n.goal = self.improvise(&lead);
            }
            self.squads[i] = n;
        }
    }

    /// The goal for one step of a plan, or `None` once it is done.
    fn carry_out(&self, c: &Condition, s: &mut Squad, lead: &Unit, salt: usize) -> Option<Goal> {
        let a = c.args.first().map(String::as_str);
        let flat = |p: Vec3| vec2(p.x - lead.pos.x, p.z - lead.pos.z).length();
        match c.call.as_str() {
            "FlyTo" => { let p = self.place(a?)?; (flat(p) > 150.0).then_some(Goal::Go(p)) }
            "FlyAlong" => {
                let path = self.mission.paths.get(a?)?;
                loop {
                    let p = to_engine(*path.get(s.waypoint)?);
                    let p = vec3(p.x, self.terrain.height(p.x, p.y), p.y);
                    if flat(p) > 150.0 { return Some(Goal::Go(p)); }
                    s.waypoint += 1;
                }
            }
            "DestroyGroup" | "DestroyInstallation" => {
                let t = self.nearest(lead.pos, |u| u.team != lead.team && c.args.iter().any(|n| matches(n, &u.name)))?;
                Some(Goal::Hunt(t.id))
            }
            "ProtectGroup" | "ProtectInstallation" => {
                if self.time - s.since > 120.0 { return None; }
                let v: Vec<Vec3> = c.args.iter().filter_map(|n| self.members(n).next()).map(|u| u.pos).collect();
                v.get((salt + s.step) % v.len().max(1)).map(|p| Goal::Guard(*p))
            }
            "Land" => {
                let base = self.nearest(lead.pos, |u| u.team == lead.team && u.arriving <= 0.0 && (u.kind.ends_with("Spaceship") || u.kind.ends_with("Depot")));
                Some(base.map_or(Goal::Guard(lead.pos), |b| Goal::Leave(b.pos)))
            }
            "Wait" => match a { None => Some(Goal::Guard(lead.home)), Some(_) => (self.check(c, s.since) != Some(true)).then_some(Goal::Guard(lead.pos)) },
            "FightBack" => (self.time - s.since < a?.parse::<f32>().unwrap_or(30.0)).then_some(Goal::Guard(lead.pos)),
            _ => None,
        }
    }

    /// With no plan, squads choose for themselves by their side's leanings.
    fn improvise(&mut self, lead: &Unit) -> Goal {
        let t = self.mission.federations[lead.team as usize % 3].tendencies;
        let roll = self.random();
        let (a, r) = (self.random() * std::f32::consts::TAU, 200.0 + self.random() * 900.0);
        if lead.guns.is_empty() { return if roll < 0.6 { Goal::Hold } else { Goal::Go(lead.home + vec3(a.cos(), 0.0, a.sin()) * r * 0.4) }; }
        let foe = |far: f32, want: &dyn Fn(&Unit) -> bool| self.nearest(lead.pos, |u| u.team != lead.team && want(u) && self.seen.contains(&u.name)).filter(|u| u.pos.distance(lead.pos) < far).map(|u| Goal::Hunt(u.id));
        let weights = [t.idle, t.patrol, t.recon, t.defend, t.attack, t.vehicles, t.buildings];
        let mut pick = roll * weights.iter().sum::<u32>().max(1) as f32;
        let choice = weights.iter().position(|&w| { pick -= w as f32; pick < 0.0 }).unwrap_or(1);
        let patrol = Goal::Go(lead.home + vec3(a.cos(), 0.0, a.sin()) * r);
        match choice {
            0 => Goal::Guard(lead.home),
            2 => Goal::Go(lead.home + vec3(a.cos(), 0.0, a.sin()) * r * 2.5),
            3 => foe(1800.0, &|u| u.tank()).unwrap_or(patrol),
            4 => foe(9000.0, &|u| u.tank()).unwrap_or(patrol),
            5 => foe(6000.0, &|u| u.class == Class::Vehicle && !u.tank()).unwrap_or(patrol),
            6 => foe(9000.0, &|u| u.class != Class::Vehicle).unwrap_or(patrol),
            _ => patrol,
        }
    }

    fn think(&self, i: usize) -> (Intent, Option<u32>, usize) {
        let u = &self.units[i];
        let mut cmd = Intent::default();
        let steer = |to: Vec3| to.dot(right(u.yaw)).atan2(to.dot(forward(u.yaw, 0.0)));
        let fly = |cmd: &mut Intent, p: Vec3, near: f32| {
            let to = vec3(p.x - u.pos.x, 0.0, p.z - u.pos.z);
            if to.length() > near { let e = steer(to); cmd.aim_rate.x = (e * 2.0).clamp(-0.8, 0.8); cmd.drive.y = (to.length() / 200.0).min(1.0) * if e.abs() < 1.2 { 1.0 } else { 0.25 };
                // The bubble glides a long way, so shed speed that leads elsewhere.
                let drift = u.vel.dot(right(u.yaw)) / u.top_speed;
                cmd.drive.x = (-drift * 1.5).clamp(-0.8, 0.8);
                if u.vel.dot(to.normalize()) > 6.0 + to.length() * 0.35 { cmd.drive.y = -0.6; }
                cmd.drive = cmd.drive.clamp_length_max(1.0);
            } else { cmd.drive = -vec2(u.vel.dot(right(u.yaw)), u.vel.dot(forward(u.yaw, 0.0))) / u.top_speed * 2.0; cmd.drive = cmd.drive.clamp_length_max(1.0); }
            // Hop over anything solid in the way.
            let ahead = u.pos + vec3(u.vel.x, 0.0, u.vel.z) * 0.9;
            if self.units.iter().any(|b| b.class != Class::Vehicle && b.arriving <= 0.0 && b.gap(ahead) < 9.0 && !(b.team == u.team && b.kind.ends_with("Spaceship"))) { cmd.lift = 1.0; }
        };
        let still = (self.rules.enemies_still && u.team != self.units[0].team) || (self.rules.turrets_off && u.class == Class::Turret);
        if u.class == Class::Building || still { return (cmd, None, 0); }

        // Members spread out around their squad's goal.
        let spread = { let k = u.id as f32 * 2.4; vec3(k.cos(), 0.0, k.sin()) * 45.0 };
        let (mut goal, mut hold_fire, mut only) = (Goal::Hold, false, None);
        if u.wingman {
            let p = &self.units[0];
            let slot = self.units[1..i].iter().filter(|w| w.wingman).count();
            let side = if slot % 2 == 0 { -1.0 } else { 1.0 } * (slot / 2 + 1) as f32;
            goal = Goal::Guard(p.pos + right(p.yaw) * side * 46.0 - forward(p.yaw, 0.0) * 34.0 * side.abs());
            match self.orders.get(&u.id) {
                Some(Order::FlyTo(at)) => { goal = Goal::Go(*at); hold_fire = true; }
                Some(Order::Sentry(at)) => goal = Goal::Guard(*at),
                Some(Order::Attack(id)) => goal = Goal::Hunt(*id),
                None => match self.command {
                    Command::FireAtWill => {}
                    Command::GroupFire => only = self.target,
                    Command::CoverMe => only = p.hurt_by.filter(|h| self.time - h.1 < 12.0).map(|h| h.0),
                    Command::CeaseFire => hold_fire = true,
                },
            }
            if only.is_none() && matches!(self.command, Command::GroupFire | Command::CoverMe) && self.orders.get(&u.id).is_none() { hold_fire = true; }
        } else if u.class == Class::Vehicle && let Some(s) = self.squads.iter().find(|s| s.team == u.team && s.name == u.name) {
            goal = match s.goal { Goal::Go(p) => Goal::Go(p + spread), Goal::Guard(p) => Goal::Guard(p + spread), g => g };
        }

        if !u.guns.is_empty() && !hold_fire {
            let reach = match (u.class, goal) { (Class::Turret, _) => 800.0, (_, Goal::Go(_) | Goal::Leave(_)) => 450.0, _ => 950.0 };
            let hunted = if let Goal::Hunt(id) = goal { self.unit(id) } else { None };
            let foe = only.or(self.orders.get(&u.id).and(hunted).map(|h| h.id)).and_then(|id| self.unit(id)).filter(|f| f.pos.distance(u.pos) < 1400.0)
                .or_else(|| if only.is_some() { None } else { self.nearest(u.pos, |f| f.team != u.team && f.pos.distance_squared(u.pos) < reach * reach && f.class != Class::Building && self.detects(u, f)) })
                .or_else(|| hunted.filter(|h| h.pos.distance(u.pos) < 700.0));
            if let Some(f) = foe {
                let dist = f.pos.distance(u.pos).max(1.0);
                // Heavy weapons for buildings, missiles at range, guns close in.
                let has = |k: usize| (0..u.guns.len()).find(|&s| u.guns[s].kind == k && u.works(Gear::Gun(s)) > 0.0 && (u.guns[s].rounds == 0 || u.ammo[s] > 0));
                let slot = if f.class != Class::Vehicle { has(PLASMA).filter(|_| dist < 240.0).or(has(MISSILE)) } else if dist > 260.0 && !f.stealthy() && (self.time * 0.21 + u.id as f32 * 0.7).fract() < 0.3 { has(MISSILE) } else { None }.or(has(RAIL)).or(has(ROCKETS)).or(has(MISSILE)).unwrap_or(0);
                let w = &WEAPONS[u.guns[slot].kind];
                let to = f.centre() + f.vel * (dist / w.top.max(200.0)) - u.centre();
                let (err, perr) = (steer(to), (to.y / to.length().max(1.0)).asin() - u.aim());
                let side = if (self.time * 0.3 + u.id as f32 * 1.7).sin() > 0.0 { 0.6 } else { -0.6 };
                let stand = if f.class == Class::Vehicle { 220.0 } else { 140.0 };
                // Counter the glide, or it would sail straight past.
                let (across, closing) = (u.vel.dot(right(u.yaw)) / u.top_speed, u.vel.dot(forward(u.yaw, 0.0)) / u.top_speed);
                cmd.drive = vec2((side * 0.7 - across) * 1.5, (((dist - stand) / 250.0).clamp(-0.4, 0.7) - closing) * 1.5).clamp_length_max(1.0);
                let skill = 0.55 + 0.05 * (u.skill + if u.team == self.units[0].team { 2 } else { self.difficulty as i32 }).clamp(-5, 6) as f32;
                cmd.aim_rate = vec2((err * 2.2).clamp(-skill, skill), (perr * 3.0).clamp(-skill, skill));
                let steady = (f.radius * 0.7 / dist).clamp(0.02, 0.12);
                cmd.fire = err.abs() < steady && perr.abs() < steady && (self.time * 0.8 + u.id as f32).sin() > -0.1;
                return (cmd, Some(f.id), slot);
            }
        }
        match goal {
            Goal::Hold => {}
            Goal::Go(p) => fly(&mut cmd, p, 40.0),
            Goal::Guard(p) => fly(&mut cmd, p, if u.wingman { 22.0 } else { 90.0 }),
            Goal::Leave(p) => fly(&mut cmd, p, 5.0),
            Goal::Hunt(id) => if let Some(t) = self.unit(id) { fly(&mut cmd, t.pos, 200.0) },
        }
        cmd.aim_rate.y = (-u.pitch * 2.0).clamp(-0.5, 0.5);
        (cmd, None, u.slot)
    }

    // ---- Combat ----------------------------------------------------------

    fn fire(&mut self, i: usize, target: Option<u32>, ev: &mut Vec<Event>) -> Option<usize> {
        let u = &mut self.units[i];
        let g = u.gun()?;
        let (w, k, (wait, energy)) = (&WEAPONS[g.kind], g.kind, g.cycle());
        if u.cooldown > 0.0 || u.energy < energy || (g.rounds > 0 && u.ammo[u.slot] == 0) || u.works(Gear::Gun(u.slot)) == 0.0 { return None; }
        let dir = forward(u.yaw, u.aim());
        let reach = if u.class == Class::Vehicle { 8.0 } else { u.radius + 4.0 };
        let (id, team, muzzle, back, across) = (u.id, u.team, u.centre() + dir * reach, u.pos - forward(u.yaw, 0.0) * 14.0, right(u.yaw));
        if k == DESIGNATOR {
            let Some(from) = self.units.iter().find(|l| l.team == team && l.kind.ends_with("Launcher")).map(|l| l.pos) else {
                self.units[i].cooldown = 1.0;
                if i == 0 { ev.push(Event::Notice("No missile launchers available".into())); }
                return None;
            };
            let mut p = muzzle;
            while p.distance(muzzle) < 5000.0 && p.y > self.terrain.height(p.x, p.z) && !self.units.iter().any(|t| t.team != team && t.gap(p) < 0.0) { p += dir * 6.0; }
            let eta = 6.0 + from.distance(p) / 900.0;
            self.strikes.push(Strike { pos: p, from, team, owner: id, power: g.power, eta, total: eta });
            ev.push(Event::Sound("WeapSurfMiss8", from));
        } else if k == MINE {
            self.mines.push(Mine { pos: back, team, owner: id, power: g.power, age: 0.0 });
        } else {
            let vel = dir * w.speed + self.units[i].vel;
            for b in 0..g.barrels {
                let side = if g.barrels == 1 { 0.0 } else { b as f32 * 3.0 - 1.5 };
                self.shots.push(Shot { pos: muzzle + across * side, vel, team, owner: id, weapon: k, power: g.power, life: w.life, target });
            }
        }
        let u = &mut self.units[i];
        // Bunkers fire a volley about every three seconds.
        u.cooldown = if u.class == Class::Turret { 3.0 } else { wait * if i == 0 { 1.0 } else { 1.6 } };
        u.energy -= energy;
        // Computer pilots aren't held to a count, so long missions stay lively.
        if i == 0 && g.rounds > 0 && !self.rules.free_ammo { u.ammo[u.slot] -= 1; }
        if i != 0 { ev.push(Event::Sound(w.sound, muzzle)); }
        Some(k)
    }

    pub fn hostile(&self, u: &Unit) -> bool { u.team != self.units[0].team }
    fn pick_target(&self, cycle: bool) -> Option<u32> {
        let p = self.player();
        let f = forward(p.yaw, p.aim());
        let mut v: Vec<(f32, u32)> = self.units[1..].iter().filter(|u| self.hostile(u) && self.visible.contains(&u.id) && u.pos.distance(p.pos) < REACH)
            .map(|u| { let d = u.centre() - p.centre(); (1.0 - d.normalize_or_zero().dot(f) + d.length() * 0.0002, u.id) }).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        if cycle && let Some(o) = v.iter().find(|t| Some(t.1) != self.target) { return Some(o.1); }
        v.first().map(|t| t.1)
    }

    pub fn step(&mut self, intent: &Intent) -> Vec<Event> {
        let mut ev = vec![];
        self.blasts.retain_mut(|b| { b.age += DT; b.age < 1.0 });
        if self.outcome != Outcome::Playing { return ev; }
        self.time += DT;
        self.tick += 1;

        let p = &mut self.units[0];
        if intent.weapon_step != 0 && !p.guns.is_empty() { p.slot = (p.slot as i32 + intent.weapon_step).rem_euclid(p.guns.len() as i32) as usize; ev.extend(p.weapon().map(|w| Event::Selected(w.name))); }
        if self.tick % 30 == 7 { let was = self.tracked; self.look(); if self.tracked && !was { ev.push(Event::Notice("Enemy sensors are tracking you".into())); } }
        if self.tick % 60 == 13 { self.command_squads(); }
        let live = self.target.is_some_and(|id| self.visible.contains(&id) && self.unit(id).is_some());
        if !live { self.target_locked = false; }
        if intent.next_target { self.target = self.pick_target(true); self.target_locked = false; } else if !self.target_locked && (self.tick % 24 == 0 || !live) { self.target = self.pick_target(false); }

        for i in 0..self.units.len() {
            let (mut cmd, target, slot) = if i == 0 { (*intent, self.target, self.units[0].slot) } else { self.think(i) };
            if i == 0 { if !self.rules.movement { (cmd.drive, cmd.aim_rate, cmd.aim_delta, cmd.lift) = (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO, 0.0); } if !self.rules.firing { cmd.fire = false; } } else { self.units[i].slot = slot; }
            self.units[i].drive(&cmd, &self.terrain);
            if cmd.fire && let Some(w) = self.fire(i, target, &mut ev) && i == 0 { ev.push(Event::Fired(w)); }
        }
        self.separate(&mut ev);
        self.move_shots(&mut ev);
        self.run_mines_and_strikes(&mut ev);
        self.clear_up(&mut ev);
        if !self.units[0].alive() { self.end(Outcome::Lost, "", "", &mut ev); }
        else if self.tick % 30 == 1 { self.run_triggers(&mut ev); }
        ev
    }

    fn clear_up(&mut self, ev: &mut Vec<Event>) {
        // Those told to land leave the field once they reach a base.
        for i in (1..self.units.len()).rev() {
            let u = &self.units[i];
            if u.class == Class::Vehicle && !u.wingman && let Some(Goal::Leave(p)) = self.squads.iter().find(|s| s.team == u.team && s.name == u.name).map(|s| s.goal) && vec2(p.x - u.pos.x, p.z - u.pos.z).length() < 110.0 { let u = self.units.remove(i); self.away.push(u); }
        }
        let mine = self.units[0].team;
        for i in (0..self.units.len()).rev() {
            if self.units[i].alive() { continue; }
            let u = self.units[i].clone();
            self.blasts.push(Blast { pos: u.centre(), age: 0.0, size: u.radius * 2.8, kind: BlastKind::Wreck });
            ev.push(Event::Sound(if i == 0 { "ExplPlayersTank4" } else if u.class == Class::Vehicle { "ExplEnemyTank3" } else { "ExplBuilding1" }, u.pos));
            if i == 0 { continue; } // the player's tank stays, for the camera
            if u.team != mine { ev.push(Event::Killed(u.kind.clone())); } else if u.wingman { ev.push(Event::Notice(format!("{} has been lost", if u.callsign.is_empty() { "A wingman" } else { &u.callsign }))); }
            self.units.remove(i);
            self.orders.remove(&u.id);
            let side = &self.mission.federations[u.team as usize % 3];
            let back = if u.target || u.wingman { None } else if u.class == Class::Vehicle { side.regen_tanks.then_some(20.0) } else { side.regen_buildings };
            if let Some(t) = back {
                let mut n = u.clone();
                n.mend();
                (n.pos, n.vel) = (n.home, Vec3::ZERO);
                self.returning.push((self.time + t, n));
            }
            self.wrecks.push(u);
        }
        let now = self.time;
        let (ready, wait) = std::mem::take(&mut self.returning).into_iter().partition(|r: &(f32, Unit)| r.0 <= now);
        self.returning = wait;
        for (_, u) in ready { self.wrecks.retain(|w| w.id != u.id); self.units.push(u); }
    }

    fn separate(&mut self, ev: &mut Vec<Event>) {
        for i in 0..self.units.len() {
            if self.units[i].class != Class::Vehicle { continue; }
            for j in 0..self.units.len() {
                let (a, b) = (&self.units[i], &self.units[j]);
                let both = b.class == Class::Vehicle;
                if i == j || (both && j < i) || b.arriving > 0.0 { continue; }
                // Vehicles can fly in under a transport to board it.
                if b.kind.ends_with("Spaceship") && b.team == a.team { continue; }
                if !both && !b.boxes.is_empty() {
                    if let Some(out) = b.push_out(a.pos, 7.0) {
                        let n = out.normalize_or(Vec3::Y);
                        let hit = -a.vel.dot(n);
                        if hit > 25.0 && i == 0 { ev.push(Event::Sound("Collis02", a.pos)); }
                        self.units[i].pos += out;
                        if hit > 0.0 { self.units[i].vel += n * hit; }
                    }
                    continue;
                }
                let (d, min) = (b.centre() - a.centre(), a.radius + b.radius);
                let l = d.length();
                if l < min && l > 0.001 {
                    let n = d / l;
                    let hit = (a.vel - b.vel).dot(n);
                    if hit > 25.0 && (i == 0 || j == 0) { ev.push(Event::Sound("Collis02", self.units[0].pos)); }
                    let push = n * (min - l) * if both { 0.5 } else { 1.0 };
                    self.units[i].pos -= push;
                    if hit > 0.0 { self.units[i].vel -= n * hit * if both { 0.6 } else { 1.1 }; }
                    if both { self.units[j].pos += push; if hit > 0.0 { self.units[j].vel += n * hit * 0.6; } }
                }
            }
        }
    }

    fn strike(&mut self, k: usize, amount: f32, dir: Vec3, team: u8, owner: u32, ev: &mut Vec<Event>) {
        let mine = self.units[0].team;
        // Harder settings favour the enemy, as in the manual.
        let (ours, theirs) = ([2.0, 1.6, 4.0 / 3.0, 1.2, 1.0][self.difficulty], [0.04, 0.5, 1.0, 1.4, 2.0][self.difficulty]);
        let now = self.time;
        let u = &mut self.units[k];
        let dmg = amount * if team == mine { ours } else if u.team == mine { theirs } else { 1.0 };
        // Buildings take the same whatever the setting.
        let dmg = if u.class == Class::Vehicle { dmg } else { amount };
        let news = u.damage(dir, dmg);
        u.hurt_by = Some((owner, now));
        if k == 0 { ev.push(Event::Hurt(dmg)); ev.extend(news.into_iter().map(Event::Alert)); }
    }

    fn burst(&mut self, at: Vec3, dir: Option<Vec3>, (weapon, power): (usize, f32), team: u8, owner: u32, direct: Option<usize>, ev: &mut Vec<Event>) {
        let w = &WEAPONS[weapon];
        for k in 0..self.units.len() {
            let t = &self.units[k];
            if t.team == team { continue; }
            let d = t.gap(at);
            let share = if Some(k) == direct { 1.0 } else if d < w.splash { 0.6 * (1.0 - d.max(0.0) / w.splash) } else { continue };
            let amount = power * share * if t.class == Class::Vehicle { w.vs_tank } else { w.vs_building };
            let dir = dir.unwrap_or((t.centre() - at).normalize_or(Vec3::Y));
            self.strike(k, amount, dir, team, owner, ev);
        }
        self.blasts.push(Blast { pos: at, age: 0.0, size: 6.0 + w.splash, kind: if direct.is_some() { BlastKind::Hit } else { BlastKind::Ground } });
        ev.push(Event::Sound(match weapon { MINE => "ExplMine", MISSILE | DESIGNATOR => "ExplMissTarget", _ if direct.is_some() => "ExplHitTarget", _ => "ExplHitGround" }, at));
    }

    fn move_shots(&mut self, ev: &mut Vec<Event>) {
        for mut s in std::mem::take(&mut self.shots) {
            let w = &WEAPONS[s.weapon];
            // Per the manual, missiles don't track buildings or stealth tanks.
            if w.homing > 0.0 && let Some(t) = s.target.and_then(|id| self.unit(id)).filter(|t| t.class == Class::Vehicle && !t.stealthy()) {
                let speed = s.vel.length();
                s.vel = (s.vel / speed + (t.centre() - s.pos).normalize_or_zero() * w.homing * DT).normalize() * speed;
            }
            let speed = s.vel.length();
            if speed < w.top { s.vel *= (speed + w.gain * DT).min(w.top) / speed.max(1.0); }
            let a = s.pos;
            s.pos += s.vel * DT;
            s.life -= DT;
            // Swept test, so fast shots can't pass through a unit between ticks.
            // Plasma is a ball several metres across.
            let wide = if s.weapon == PLASMA { 6.0 } else { 0.5 };
            let hit = self.units.iter().position(|t| t.team != s.team && t.arriving <= 0.0 && t.crossed(a, s.pos, wide));
            if hit.is_none() && s.pos.y >= self.terrain.height(s.pos.x, s.pos.z) { if s.life > 0.0 { self.shots.push(s); } continue; }
            self.burst(s.pos, Some(s.vel.normalize()), (s.weapon, s.power), s.team, s.owner, hit, ev);
        }
    }

    fn run_mines_and_strikes(&mut self, ev: &mut Vec<Event>) {
        for mut m in std::mem::take(&mut self.mines) {
            m.age += DT;
            m.pos.y += (self.terrain.height(m.pos.x, m.pos.z) + 3.0 - m.pos.y) * 2.0 * DT;
            let hit = if m.age < 1.0 { None } else { self.units.iter().position(|t| t.team != m.team && t.class == Class::Vehicle && t.gap(m.pos) < 9.0) };
            if hit.is_some() { self.burst(m.pos, None, (MINE, m.power), m.team, m.owner, hit, ev); } else if m.age < WEAPONS[MINE].life { self.mines.push(m); }
        }
        for mut s in std::mem::take(&mut self.strikes) {
            s.eta -= DT;
            if s.eta <= 0.0 { self.burst(s.pos, None, (DESIGNATOR, s.power), s.team, s.owner, None, ev); } else { self.strikes.push(s); }
        }
        // Wingmen sent somewhere stand watch once they arrive.
        let done: Vec<(u32, Order)> = self.orders.iter().filter_map(|(id, o)| match (o, self.unit(*id)) {
            (Order::FlyTo(p), Some(u)) if vec2(p.x - u.pos.x, p.z - u.pos.z).length() < 60.0 => Some((*id, Order::Sentry(*p))),
            _ => None,
        }).collect();
        self.orders.extend(done);
        let gone: Vec<u32> = self.orders.iter().filter(|(_, o)| matches!(o, Order::Attack(t) if self.unit(*t).is_none())).map(|(id, _)| *id).collect();
        for id in gone { self.orders.remove(&id); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world(extra: &str) -> World {
        let s = format!("#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB+\nFederation=0\n{extra}");
        World::new(Terrain::flat(256), Scenario::parse(s.as_bytes()).unwrap(), 2, Standing::default())
    }
    const FOE: &str = "#Federation 1\n#VehicleGroup Foe1\nCoords=0,12800\nTankType=Jeep\nNumber=1\n";
    fn run(w: &mut World, secs: f32, i: Intent) -> Vec<Event> { (0..(secs / DT) as usize).flat_map(|_| w.step(&i)).collect() }
    fn msg(e: &[Event], m: &str) -> bool { e.iter().any(|e| matches!(e, Event::Message(t, _) if t == m)) }
    const FIRE: Intent = Intent { drive: Vec2::ZERO, aim_rate: Vec2::ZERO, aim_delta: Vec2::ZERO, lift: 0.0, fire: true, precise: false, keys: false, weapon_step: 0, next_target: false };

    #[test]
    fn plates_are_directional_then_core() {
        let mut u = world("").units.remove(0); // faces north, -z
        assert_eq!(u.face(vec3(0.0, 0.0, 1.0)), Face::Front);
        assert_eq!(u.face(vec3(-1.0, 0.0, 0.0)), Face::Right);
        assert_eq!(u.damage(vec3(0.0, 0.0, 1.0), 60.0), ["Front armor plate depleted"]);
        assert_eq!((u.armour[0], u.armour[1]), (0.0, 50.0));
        // The sensors sit at the front, so they take what is left.
        let sensor = u.parts.iter().find(|p| p.gear == Gear::Sensor).unwrap();
        assert!((sensor.left - (GEAR - 10.0)).abs() < 1e-3 && u.works(Gear::Engine) == 1.0);
        assert_eq!(u.damage(vec3(0.0, 0.0, 1.0), 40.0), ["Sensor destroyed"]);
        assert!(u.alive() && u.works(Gear::Sensor) == 0.0);
        u.damage(vec3(0.0, 0.0, 1.0), GEAR * 4.0);
        assert!(!u.alive());
    }
    #[test]
    fn reaches_the_manuals_top_speed_at_ride_height() {
        let mut w = world("");
        w.units[0].pos.z = 1500.0;
        run(&mut w, 8.0, Intent { drive: vec2(0.0, 1.0), ..Default::default() });
        let p = w.player();
        assert!((p.vel.length() * 3.6 - 370.0).abs() < 8.0, "{}", p.vel.length() * 3.6);
        assert!((p.pos.y - RIDE).abs() < 1.0);
    }
    #[test]
    fn winning_waits_for_the_player_to_finish() {
        let mut w = world(&format!("{FOE}#Trigger T\nType=Disposable\nNotIntact(Foe*)\n#Action\nTrigger=T\nAction=Win\n"));
        assert!(w.unsupported().is_empty());
        let ev = run(&mut w, 10.0, FIRE);
        assert!(ev.contains(&Event::Accomplished) && w.outcome == Outcome::Playing);
        assert!(w.finish().contains(&Event::Ended(Outcome::Won)));
        assert!(w.score().total > 0.0 && w.score().vehicles.destroyed == (1, 1));
    }
    #[test]
    fn or_counts_locations_and_repeating_triggers() {
        let mut w = world(&format!("{FOE}#Location Here\n0,0\n#Trigger A\nType=Disposable\nIsPassed(9999)\nOr()\nIsIntact(Foe*,1)\nIsGroupAtLocation(Player,Here,5000)\n#Trigger B\nType=DynamicRamp\nNotGroupAtLocation(Player,Here,20000)\n#Trigger C\nIsIntact(Foe*,2)\n#Action\nTrigger=A\nAction=Text\nParam=a\nTrigger=B\nAction=Text\nParam=b\nTrigger=C\nAction=Text\nParam=c\n"));
        let e = run(&mut w, 1.0, Intent::default());
        assert!(msg(&e, "a") && !msg(&e, "b") && !msg(&e, "c"));
        for _ in 0..2 {
            w.units[0].pos.x = 600.0;
            assert!(msg(&run(&mut w, 1.0, Intent::default()), "b"));
            w.units[0].pos.x = 0.0;
            run(&mut w, 1.0, Intent::default());
        }
    }
    #[test]
    fn reserves_arrive_and_count_as_neither_lost_nor_present() {
        let mut w = world("#Federation 0\n#Installation Ship\nCoords=60000,0\nType=USpaceship\nInactive=1\n#Trigger Gone\nNotIntact(Ship)\n#Trigger Late\nIsPassed(2)\n#Action\nTrigger=Gone\nAction=Text\nParam=gone\nTrigger=Late\nAction=Activate\nParam=Ship\n");
        assert!(!msg(&run(&mut w, 1.5, Intent::default()), "gone") && w.units.len() == 1);
        run(&mut w, 1.5, Intent::default());
        assert!(w.units.len() == 2 && w.units[1].arriving > 10.0);
    }
    #[test]
    fn squads_follow_plans_and_land() {
        let mut w = world("#Federation 0\n#TOC\nTrigger=Default\nPlan=Go\nImportance=1\nFixedGroup=Trucks\n#Installation Ship\nCoords=0,60000\nType=USpaceship\n#VehicleGroup Trucks\nCoords=30000,0\nTruckType=Jeep\nNumber=2\n#Plan Go\nFlyAlong(P)\nLand()\n#Path P\n30000,30000\n#Trigger Safe\nIsFinished(Go)\nIsIntact(Trucks,2)\n#Action\nTrigger=Safe\nAction=Win\n");
        let ev = run(&mut w, 120.0, Intent::default());
        assert!(w.units.len() == 2 && w.away.len() == 2, "{} {}", w.units.len(), w.away.len());
        assert!(ev.contains(&Event::Accomplished));
    }
    #[test]
    fn wingmen_follow_and_obey() {
        let mut w = world("#Wingmen\nTank=UTB\nName=\"A\"\n");
        run(&mut w, 6.0, Intent { drive: vec2(0.0, 1.0), ..Default::default() });
        run(&mut w, 8.0, Intent::default());
        assert!(w.units[1].pos.distance(w.units[0].pos) < 150.0);
        let id = w.units[1].id;
        w.orders.insert(id, Order::FlyTo(vec3(900.0, 0.0, 900.0)));
        run(&mut w, 40.0, Intent::default());
        assert!(matches!(w.orders[&id], Order::Sentry(_)));
    }
    #[test]
    fn mines_and_designated_strikes_hurt() {
        let mut w = world(&format!("{FOE}#Federation 0\n#Installation L\nCoords=0,-60000\nType=ULauncher\n"));
        assert_eq!(w.units[0].guns.iter().map(|g| g.kind).collect::<Vec<_>>(), [RAIL, MISSILE, DESIGNATOR, MINE]);
        w.units[0].slot = 3;
        run(&mut w, 0.1, FIRE);
        assert!(w.mines.len() == 1 && w.player().rounds(3) == 29.0);
        w.units[1].pos = w.mines[0].pos;
        assert!(run(&mut w, 1.5, Intent::default()).contains(&Event::Killed("Jeep".into())));
        w.units[0].slot = 2;
        w.units[0].cooldown = 0.0;
        w.units[0].pitch = -0.05;
        run(&mut w, 0.1, FIRE);
        assert_eq!(w.strikes.len(), 1);
        run(&mut w, 12.0, Intent::default());
        assert!(w.strikes.is_empty());
    }
    #[test]
    fn missiles_run_out_and_the_rail_gun_recharges() {
        let mut w = world("");
        w.units[0].slot = 1;
        w.units[0].ammo[1] = 1;
        run(&mut w, 5.0, FIRE);
        assert_eq!(w.player().rounds(1), 0.0);
        w.units[0].slot = 0;
        w.step(&FIRE);
        assert!(w.player().rounds(0) < 5.0 && w.player().energy < w.player().battery);
        run(&mut w, 1.0, Intent::default());
        assert_eq!(w.player().rounds(0), 100.0);
    }
    #[test]
    fn a_saved_battle_plays_on_identically() {
        let text = format!("{FOE}#Installation G\nCoords=9000,40000\nType=MTurret\n#VehicleGroup T\nCoords=-20000,50000\nTankType=MTB\nNumber=3\n");
        let mut a = world(&text);
        let go = Intent { drive: vec2(0.3, 0.8), fire: true, ..Default::default() };
        run(&mut a, 6.0, go);
        let mut b: World = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        b.resume(Terrain::flat(256), a.mission.clone());
        run(&mut a, 6.0, go);
        run(&mut b, 6.0, go);
        assert_eq!(a.units.iter().map(|u| (u.id, u.pos)).collect::<Vec<_>>(), b.units.iter().map(|u| (u.id, u.pos)).collect::<Vec<_>>());
        assert_eq!((a.time, a.shots.len(), a.wrecks.len()), (b.time, b.shots.len(), b.wrecks.len()));
    }
}
