//! Fixed-step game simulation: no rendering, no device input, deterministic,
//! and serialisable so a battle can be saved. The rules are the original's, which
//! ran ten times a second; this runs faster, so rates are per second here.
use crate::{assets::scenario::{Condition, Kind as When, Scenario, Unit as Spawn}, input::Intent, kit::{self, building, spec}, shape::Shape, terrain::Terrain};
pub use crate::kit::{DESIGNATOR, Gun, MINE, MISSILE, PLASMA, RAIL, ROCKETS, WEAPONS};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const DT: f32 = 1.0 / 120.0;
/// Steps in one of the original's ticks.
const TICK: u64 = 12;
const DRAG: f32 = 0.2225;
/// Thrust each second, as a share of top speed.
const THRUST: f32 = 0.5;
/// Full turning speed, and how fast the nose lifts.
const TURN: f32 = 2.18;
const TILT: f32 = 0.698;
/// Damage that gets past the armour until something breaks.
const BREAK: f32 = 30.0;
/// Seconds before a spent plate starts to renew itself.
const REST: f32 = 15.0;
/// What sensors reach, for a sight of one.
pub const REACH: f32 = 1600.0;
pub const DIFFICULTIES: [&str; 5] = ["Easiest", "Easy", "Normal", "Hard", "Hardest"];
/// Damage factors by difficulty: for the player and wingmen, then for the rest
/// of their side. They multiply what is taken and divide what is dealt.
const HARM: [[f32; 5]; 2] = [[0.2, 0.6, 0.9, 1.0, 1.5], [0.8, 1.0, 1.0, 1.0, 1.2]];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Face { Front, Back, Left, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class { Vehicle, Turret, Building }

/// What a tank is made of, besides its armour. A gun is known by its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gear { Plant, Engine, Sensor, Stealth, Gun(usize) }

/// A solid box within a unit, as low and high corners: x right, y up, z behind.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Solid { pub section: usize, pub low: Vec3, pub high: Vec3 }

/// The state of one section of a building.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Part { pub damage: f32, pub down: bool, pub since: f32 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32, pub name: String, pub callsign: String, pub kind: String, pub team: u8, pub class: Class,
    pub target: bool, pub wingman: bool, pub decorative: bool, pub skill: i32,
    /// The base it starts in, if any.
    pub base: Option<String>,
    pub pos: Vec3, pub home: Vec3, pub vel: Vec3, pub yaw: f32, pub pitch: f32, pub roll: f32, pub radius: f32,
    /// What is left of each plate, by `Face`, what they start with, and how long
    /// each still rests before it renews itself.
    pub armour: [f32; 4], pub plate: f32, renew: f32, rest: [f32; 4],
    /// Plants, engines, sensors and stealth units: working, and fitted.
    pub gear: [u8; 4], pub fitted: [u8; 4],
    /// Damage waiting to break something, and the share of equipment, out of 100,
    /// that this tank can't live without.
    inner: f32, limit: f32,
    pub dead: bool,
    pub sections: Vec<Part>,
    pub speed: f32, pub guns: Vec<Gun>, pub slot: usize,
    /// Seconds since the last shot.
    pub since_shot: f32,
    pub ammo: [u32; 4],
    pub energy: f32, battery: f32, net: f32,
    /// How well it sees, how much closer it must be to be seen, and whether its
    /// sensors are scanning.
    pub sight: f32, stealth: f32, pub active: bool,
    /// Keys being pressed in, and the turning they have built up.
    pressed: Vec2, spin: Vec2,
    /// Seconds since the nose was last raised or lowered on purpose.
    level: f32,
    /// Counts down after a collision, while thrust is off.
    stall: f32,
    /// What the bubble last felt: the push up, the slope sideways and the rise ahead.
    felt: Vec3,
    /// Where a turret points: turned from the building, and raised.
    pub barrel: Vec2,
    #[serde(default)]
    pub boxes: Vec<Solid>,
    /// Where each kind of weapon fires from, and which side is next.
    #[serde(default)]
    mounts: Vec<Vec3>, shots: u32,
    /// Counts down while running out of a base, when nothing can be steered.
    leaving: f32,
    /// Who last hit this unit, and when.
    pub hurt_by: Option<(u32, f32)>,
}

pub fn forward(yaw: f32, pitch: f32) -> Vec3 { vec3(-yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()) }
pub fn right(yaw: f32) -> Vec3 { vec3(yaw.cos(), 0.0, -yaw.sin()) }
/// Game units (x east, y north) to engine metres (x east, z south).
pub fn to_engine(p: Vec2) -> Vec2 { vec2(p.x, -p.y) / 64.0 }
fn flat(v: Vec3) -> f32 { v.x.hypot(v.z) }

impl Unit {
    fn spawn(id: u32, s: &Spawn, t: &Terrain, chance: f32) -> Self {
        let class = match (s.building, s.kind.ends_with("Turret")) { (false, _) => Class::Vehicle, (_, true) => Class::Turret, _ => Class::Building };
        let p = to_engine(s.pos);
        let pos = vec3(p.x, t.height(p.x, p.y) + if class == Class::Vehicle { 8.0 } else { 0.0 }, p.y);
        let mut u = Unit {
            id, name: s.name.clone(), callsign: s.callsign.clone(), kind: s.kind.clone(), team: s.team, class, target: s.target, wingman: s.wingman, decorative: s.decorative, skill: s.skill, base: s.base.clone(),
            pos, home: pos, vel: Vec3::ZERO, yaw: -s.dir.to_radians(), pitch: 0.0, roll: 0.0, radius: match class { Class::Vehicle => 9.0, Class::Turret => 15.0, Class::Building => 34.0 },
            armour: [0.0; 4], plate: 0.0, renew: 0.0, rest: [0.0; 4], gear: [0; 4], fitted: [0; 4], inner: 0.0, limit: (chance * 50.0).floor().min(49.0), dead: false, sections: vec![],
            speed: 40.0, guns: vec![], slot: 0, since_shot: 60.0, ammo: [0; 4], energy: 0.0, battery: 0.0, net: 0.0, sight: 0.0, stealth: 1.0, active: true,
            pressed: Vec2::ZERO, spin: Vec2::ZERO, level: 60.0, stall: 0.0, felt: Vec3::ZERO, barrel: Vec2::ZERO, boxes: vec![], mounts: vec![], shots: 0, leaving: 0.0, hurt_by: None,
        };
        if class == Class::Vehicle && let Some(t) = spec(&s.kind) {
            (u.speed, u.plate, u.renew, u.battery, u.net, u.sight, u.stealth) = (t.speed, t.plate, t.renew, t.battery, t.net, t.sight, t.stealth);
            u.fitted = [t.plants, t.engines, t.sensors, (t.stealth > 1.0) as u8];
            u.guns = t.guns;
        }
        if class == Class::Turret { u.guns = vec![kit::BUNKER]; }
        if class != Class::Vehicle { u.sections = vec![Part::default(); building(&s.kind).0.len().max(1)]; }
        if s.kind.ends_with("Sensor") { u.sight = 2.0; }
        u.mend();
        u.active = id == 0 || class != Class::Vehicle;
        u
    }
    /// As good as new.
    fn mend(&mut self) {
        (self.armour, self.rest, self.energy, self.gear, self.inner, self.dead) = ([self.plate; 4], [0.0; 4], self.battery, self.fitted, 0.0, false);
        if let Some(t) = spec(&self.kind).filter(|_| self.class == Class::Vehicle) { self.guns = t.guns; }
        for p in &mut self.sections { *p = Part::default(); }
        self.ammo = std::array::from_fn(|i| self.guns.get(i).map_or(0, |g| g.rounds));
    }
    /// The middle of what can be hit, and where shots should aim.
    pub fn centre(&self) -> Vec3 {
        if let Some((lo, hi)) = self.bounds() { return self.to_world((lo + hi) / 2.0); }
        self.pos + Vec3::Y * match self.class { Class::Vehicle => 1.0, Class::Turret => 14.0, Class::Building => 16.0 }
    }
    /// Corners around everything that still stands.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> { self.boxes.iter().filter(|b| self.stands(b.section)).map(|b| (b.low, b.high)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) }
    pub fn stands(&self, section: usize) -> bool { self.sections.get(section).is_none_or(|p| !p.down) }
    fn to_world(&self, v: Vec3) -> Vec3 { self.pos + right(self.yaw) * v.x + Vec3::Y * v.y - forward(self.yaw, 0.0) * v.z }
    fn to_local(&self, p: Vec3) -> Vec3 { let d = p - self.pos; vec3(d.dot(right(self.yaw)), d.y, -d.dot(forward(self.yaw, 0.0))) }
    /// How far a point is from the unit's surface, and the nearest section.
    fn nearest_part(&self, p: Vec3) -> (f32, usize) {
        if self.boxes.is_empty() { return (self.centre().distance(p) - self.radius, 0); }
        let p = self.to_local(p);
        self.boxes.iter().filter(|b| self.stands(b.section)).map(|b| { let o = (b.low - p).max(p - b.high); (o.max(Vec3::ZERO).length() + o.max_element().min(0.0), b.section) }).fold((f32::MAX, 0), |a, b| if b.0 < a.0 { b } else { a })
    }
    /// How far a point is from the unit's surface; below zero is inside.
    pub fn gap(&self, p: Vec3) -> f32 { self.nearest_part(p).0 }
    /// Whether a line comes within some distance of the unit.
    fn crossed(&self, a: Vec3, b: Vec3, wide: f32) -> bool {
        let ball = |a: Vec3, b: Vec3, c: Vec3, r: f32| { let seg = b - a; let u = ((c - a).dot(seg) / seg.length_squared().max(1e-6)).clamp(0.0, 1.0); (a + seg * u - c).length() < r };
        if self.boxes.is_empty() { return ball(a, b, self.centre(), self.radius + wide); }
        let (a, b) = (self.to_local(a), self.to_local(b));
        let d = b - a;
        self.boxes.iter().filter(|x| self.stands(x.section)).any(|x| {
            let (mut t0, mut t1) = (0.0f32, 1.0f32);
            for i in 0..3 {
                let (lo, hi) = (x.low[i] - wide, x.high[i] + wide);
                if d[i].abs() < 1e-6 { if a[i] < lo || a[i] > hi { return false; } continue; }
                let (p, q) = ((lo - a[i]) / d[i], (hi - a[i]) / d[i]);
                (t0, t1) = (t0.max(p.min(q)), t1.min(p.max(q)));
            }
            t0 <= t1
        })
    }
    /// Where it stands and how it leans. The nose points along -z.
    pub fn stance(&self) -> Mat4 { Mat4::from_translation(self.pos) * Mat4::from_rotation_y(self.yaw) * Mat4::from_rotation_x(self.pitch) * Mat4::from_rotation_z(-self.roll) }
    pub fn gun(&self) -> Option<Gun> { self.guns.get(self.slot).copied() }
    /// Whether a weapon is in one piece and has anything to fire.
    pub fn usable(&self, slot: usize) -> bool { self.guns.get(slot).is_some_and(|g| g.barrels > 0 && (g.rounds == 0 || self.ammo[slot] > 0)) }
    /// What the HUD shows for a slot: rounds left, or recharge out of 100.
    pub fn rounds(&self, slot: usize) -> f32 {
        let Some(g) = self.guns.get(slot) else { return 0.0 };
        if g.rounds > 0 { return self.ammo[slot] as f32; }
        if slot == self.slot { 100.0 * (self.since_shot / g.reload).clamp(0.0, 1.0) } else { 100.0 }
    }
    /// The share of a kind of equipment that still works.
    pub fn works(&self, gear: Gear) -> f32 {
        let i = match gear { Gear::Plant => 0, Gear::Engine => 1, Gear::Sensor => 2, Gear::Stealth => 3, Gear::Gun(i) => return self.guns.get(i).is_some_and(|g| g.barrels > 0) as u8 as f32 };
        if self.fitted[i] == 0 { 1.0 } else { self.gear[i] as f32 / self.fitted[i] as f32 }
    }
    pub fn stealthy(&self) -> bool { self.gear[3] > 0 }
    pub fn tank(&self) -> bool { self.class == Class::Vehicle && !self.guns.is_empty() }
    /// What is left of the equipment, out of 100. Empty weapons count as gone.
    fn left(&self) -> f32 {
        let all = self.fitted.iter().map(|&n| n as usize).sum::<usize>() + self.guns.len();
        let now = self.gear.iter().map(|&n| n as usize).sum::<usize>() + (0..self.guns.len()).filter(|&i| self.usable(i)).count();
        100.0 * (now as f32 - (self.inner / self.fragile()).min(1.0)) / all.max(1) as f32
    }
    fn fragile(&self) -> f32 { if self.guns.is_empty() { 3.0 } else { BREAK } }
    /// As the target display counts it: 40 for armour and 60 for what is inside.
    pub fn health(&self) -> f32 {
        if self.class != Class::Vehicle {
            let (total, n) = (building(&self.kind).1, self.sections.len() as f32);
            return 1.0 - self.sections.iter().map(|p| if p.down { 1.0 } else { (p.damage * n / total).min(1.0) }).sum::<f32>() / n;
        }
        (0.1 * self.armour.iter().map(|a| a / self.plate).sum::<f32>() + 0.006 * self.left()).max(0.0)
    }
    pub fn alive(&self) -> bool { !self.dead }
    /// The most energy the power plants can hold just now.
    pub fn capacity(&self) -> f32 { self.battery * self.power() }
    /// The plants' share of their full output. Without any, a little is left.
    fn power(&self) -> f32 { if self.gear[0] > 0 { self.works(Gear::Plant) } else { 0.5 / self.fitted[0].max(1) as f32 } }
    /// The top speed, in metres a second, with the engines and plants as they are.
    pub fn top_speed(&self) -> f32 { self.speed * (0.5 + 0.5 * self.power().min(1.0)) * (0.4 + 0.6 * self.works(Gear::Engine)) }
    /// The power plants refill the battery, once worn plates have had their share.
    fn recharge(&mut self) {
        self.since_shot += DT;
        if self.class != Class::Vehicle { return; }
        let made = self.net * self.power() * DT;
        for r in &mut self.rest { *r = (*r - DT).max(0.0); }
        let worn: Vec<usize> = (0..4).filter(|&i| self.renew > 0.0 && self.armour[i] < self.plate && self.rest[i] <= 0.0).collect();
        let want = worn.len() as f32 * 2.0 * DT;
        let given = want.min(self.energy + made);
        for &i in &worn { self.armour[i] = (self.armour[i] + given / worn.len() as f32 * self.plate / self.renew).min(self.plate); }
        if !worn.is_empty() && self.armour.iter().all(|a| *a >= 0.95 * self.plate) { self.inner = 0.0; }
        self.energy = (self.energy + made - given).clamp(0.0, self.capacity());
    }
    /// The plates that take a hit at some point: one, or the two nearest.
    fn faces(&self, at: Vec3, two: bool) -> Vec<Face> {
        let p = self.to_local(at) - self.to_local(self.centre());
        // Turned from the nose, to the right.
        let a = p.x.atan2(-p.z).to_degrees();
        let side = if a >= 0.0 { Face::Right } else { Face::Left };
        let end = if a.abs() < 90.0 { Face::Front } else { Face::Back };
        if two { vec![end, side] } else if !(36.0..=144.0).contains(&a.abs()) { vec![end] } else { vec![side] }
    }
    /// Shares damage between plates; what they can't take breaks things inside.
    /// `luck`, from 0 to 1, picks what breaks. Returns the bad news, in the
    /// original's words.
    pub fn damage(&mut self, faces: &[Face], amount: f32, luck: f32) -> Vec<String> {
        let mut news = vec![];
        let mut through = 0.0;
        for &f in faces {
            // The front is built twice as strong.
            let share = amount / faces.len() as f32 * if f == Face::Front { 0.5 } else { 1.0 };
            let plate = &mut self.armour[f as usize];
            let had = *plate;
            *plate = (had - share).max(0.0);
            if *plate > 0.0 { continue; }
            through += share - had;
            self.rest[f as usize] = REST;
            if had > 0.0 && self.tank() { news.push(format!("{} armor plate depleted", ["Front", "Rear", "Left", "Right"][f as usize])); }
        }
        if through <= 0.0 { return news; }
        self.inner += through;
        while self.inner >= self.fragile() {
            self.inner -= self.fragile();
            let Some(gear) = self.pick(luck) else { break };
            news.push(self.lose(gear));
        }
        self.energy = self.energy.min(self.capacity());
        if self.left() < self.limit + 0.07 { self.dead = true; }
        news
    }
    /// Something inside, at random. Big things are likelier to be hit, and the last
    /// plant or engine is less so.
    fn pick(&self, luck: f32) -> Option<Gear> {
        let last = |n: u8| if n <= 1 { 0.3 } else { 1.0 } * n as f32;
        let mut list = vec![(Gear::Plant, last(self.gear[0])), (Gear::Engine, last(self.gear[1])), (Gear::Sensor, self.gear[2] as f32), (Gear::Stealth, 2.0 * self.gear[3] as f32)];
        list.extend((0..self.guns.len()).filter(|&i| self.usable(i)).map(|i| (Gear::Gun(i), match self.guns[i].kind { ROCKETS => 0.4, RAIL => 0.4 * self.guns[i].barrels as f32, _ => 1.0 })));
        let mut at = luck * list.iter().map(|l| l.1).sum::<f32>();
        list.into_iter().find(|l| { at -= l.1; at < 0.0 }).map(|l| l.0)
    }
    fn lose(&mut self, gear: Gear) -> String {
        // The original words it by how many there were, and how many are left.
        let (name, left, had) = match gear {
            Gear::Gun(i) => {
                let had = spec(&self.kind).map_or(1, |s| s.guns[i].barrels);
                let g = &mut self.guns[i];
                g.barrels = if g.kind == RAIL { g.barrels - 1 } else { 0 };
                (WEAPONS[g.kind].lost, g.barrels, had)
            }
            _ => {
                let i = match gear { Gear::Plant => 0, Gear::Engine => 1, Gear::Sensor => 2, _ => 3 };
                self.gear[i] -= 1;
                if gear == Gear::Sensor && self.gear[2] == 0 { self.active = false; }
                (["Power plant", "Engine", "Sensor", "Stealth equipment"][i], self.gear[i] as u32, self.fitted[i] as u32)
            }
        };
        // The next best thing to fire, if this was in use.
        if !self.usable(self.slot) && let Some(i) = (0..self.guns.len()).filter(|&i| self.usable(i)).min_by_key(|&i| self.guns[i].kind) { self.slot = i; }
        if left > 0 { format!("Partial damage to {}s", name.to_lowercase()) } else if had > 1 { format!("{name}s destroyed") } else { format!("{name} destroyed") }
    }

    /// Where the guns point.
    pub fn aim(&self) -> f32 { self.pitch }
    /// One step of flight. `hop` is a height to clear, for buildings in the way, and
    /// `feel` is whether to sense the ground afresh, which is slow work.
    fn drive(&mut self, i: &Intent, t: &Terrain, hop: Option<f32>, feel: bool) {
        self.stall = (self.stall - DT).max(0.0);
        let slow = if i.precise { 0.35 } else { 1.0 };
        let ease = |v: &mut f32, to: f32, rate: f32| *v += (to - *v) * (rate * DT).min(1.0);
        if i.keys {
            // A key counts for more the longer it's held, and turns build up.
            let want = i.aim_rate;
            if want.x == 0.0 { self.pressed.x = 0.0; } else { ease(&mut self.pressed.x, want.x, 1.63); }
            if want.y == 0.0 { self.pressed.y = 0.0; } else { ease(&mut self.pressed.y, want.y, 3.29); }
            ease(&mut self.spin.x, self.pressed.x, 2.49);
            ease(&mut self.spin.y, self.pressed.y, 5.98);
        } else { self.spin = i.aim_rate; self.pressed = Vec2::ZERO; }
        self.level = if i.aim_rate.y.abs() > 0.4 || i.aim_delta.y != 0.0 || (i.aim_rate.y != 0.0 && !i.keys) { 0.0 } else { self.level + DT };
        self.yaw -= self.spin.x * TURN * slow * DT + i.aim_delta.x;
        self.pitch = (self.pitch + self.spin.y * TILT * slow * DT + i.aim_delta.y).clamp(-0.87, 0.87);
        if self.class != Class::Vehicle { return; }

        let top = self.top_speed();
        let pace = self.vel.length();
        let nose = forward(self.yaw, self.pitch);
        self.vel *= 1.0 - DRAG * DT;
        if self.stall <= 0.0 { self.vel += (nose * i.drive.y + right(self.yaw) * i.drive.x) * top * THRUST * DT; }
        if i.lift != 0.0 { self.vel.y += i.lift * top * THRUST * DT; }
        let now = self.vel.length();
        // Too fast, it slows to its top speed over a few moments.
        if now > top { self.vel *= top.max(pace * (1.0 - 1.05 * DT)).min(now) / now; }
        if feel { self.hover(t, i.lift != 0.0); }
        self.vel.y += self.felt.x * DT;
        if let Some(clear) = hop {
            let short = clear - (self.pos.y + self.belly() + self.vel.y * 0.4);
            if short > 0.0 { self.vel.y += short * 0.25 / 0.1 * 10.0 * DT; if self.vel.y > 30.0 { self.vel *= 30.0 / self.vel.y; } }
        }
        self.pos += self.vel * DT;
        self.lean(t, i.lift != 0.0, hop.is_some(), feel);
        t.clamp(&mut self.pos);
        let floor = t.height(self.pos.x, self.pos.z) - self.belly() + 0.3;
        if self.pos.y < floor { self.pos.y = floor; self.vel.y = self.vel.y.max(0.0); }
    }
    /// The lowest part, measured from the middle.
    pub fn belly(&self) -> f32 { self.boxes.first().map_or(-2.4, |b| b.low.y) }
    /// The highest ground under it.
    fn over(&self, t: &Terrain) -> f32 {
        let (r, f, n) = (right(self.yaw) * 7.0, forward(self.yaw, 0.0) * 9.0, 1);
        (-n..=n).flat_map(|x| (-n..=n).map(move |z| (x as f32, z as f32))).map(|(x, z)| { let p = self.pos + r * x + f * z; t.height(p.x, p.z) }).fold(f32::MIN, f32::max)
    }
    /// The bubble keeps the belly clear of the ground: high at rest, and skimming
    /// at speed. It feels the ground under eight points, up to 1.6 seconds ahead.
    fn hover(&mut self, t: &Terrain, lifting: bool) {
        let clear = 0.78 + 5.47 * (1.0 - self.vel.length() / 31.25).max(0.0);
        let (lo, hi) = self.boxes.first().map_or((vec3(-7.0, -2.4, -11.0), vec3(7.0, 3.5, 9.0)), |b| (b.low, b.high));
        let (r, f) = (right(self.yaw), forward(self.yaw, 0.0));
        let (mx, mz) = ((lo.x + hi.x) / 2.0, (lo.z + hi.z) / 2.0);
        let (mut up, mut sum) = (f32::MIN, 0.0);
        for (x, z) in [(lo.x, lo.z), (mx, lo.z), (hi.x, lo.z), (lo.x, mz), (hi.x, mz), (lo.x, hi.z), (mx, hi.z), (hi.x, hi.z)] {
            let p = self.pos + r * x - f * z + Vec3::Y * lo.y;
            for (n, ahead) in [0.1, 0.2, 0.4, 0.8, 1.6].into_iter().enumerate() {
                let q = p + self.vel * ahead;
                let need = (t.height(q.x, q.z) + clear - q.y) / ahead;
                up = up.max(need);
                // While climbing, nothing pulls down until 47 metres.
                if lifting { if n == 0 { sum += need + 468.75; } } else { sum += need; }
            }
        }
        let pull = (0.05 * sum / if lifting { 8.0 } else { 40.0 }).min(0.0);
        self.felt.x = pull.max(up) * 10.0;
    }
    /// Banks into turns, and levels the nose with the ground when left alone.
    fn lean(&mut self, t: &Terrain, lifting: bool, near: bool, feel: bool) {
        if feel {
            let r = right(self.yaw) * self.radius;
            let (a, b) = (t.height(self.pos.x + r.x, self.pos.z + r.z), t.height(self.pos.x - r.x, self.pos.z - r.z));
            let high = self.pos.y - (a + b) / 2.0;
            // Close to the ground it lies along it.
            self.felt.y = ((a - b) / (2.0 * self.radius)).atan() * (1.0 - (high - 4.7) / 10.9).clamp(0.0, 1.0);
        }
        self.roll += (0.436 * self.spin.x.clamp(-1.0, 1.0) - self.felt.y - self.roll).clamp(-0.42, 0.42) * 1.25 * DT;
        self.roll = self.roll.clamp(-0.436, 0.436);
        let pace = flat(self.vel);
        if lifting || pace < 0.6 { return; }
        let way = self.vel * vec3(1.0, 0.0, 1.0) / pace;
        if feel { self.felt.z = if near { 0.0 } else { (1..10).map(|n| { let d = n as f32 * 7.8125; let p = self.pos + way * d; ((t.height(p.x, p.z) - self.pos.y) / d).atan() }).fold(f32::MIN, f32::max) }; }
        let want = (self.felt.z * way.dot(forward(self.yaw, 0.0))).clamp(-0.87, 0.87);
        // The pilot's own aim holds for three seconds, then lets go over four.
        let hold = (1.0 - (self.level - 3.0) / 4.0).clamp(0.0, 1.0);
        let k = (1.0 - pace / (0.3 * self.top_speed())).max(hold).clamp(0.0, 1.0);
        self.pitch += (want - self.pitch) * 1.63 * (1.0 - 0.9 * k) * DT;
    }
}

/// What a shot will do. That is settled as it leaves the barrel, reckoning that its
/// target keeps going the same way.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Mark { pub id: u32, at: Vec3, luck: f32, follow: bool }
/// A missile's way: a turn, then straight on.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Arc { side: Vec3, radius: f32, angle: f32 }

#[derive(Clone, Serialize, Deserialize)]
pub struct Shot {
    /// Counts up, so that no two in a battle share one.
    pub number: u32,
    pub pos: Vec3, pub vel: Vec3, pub team: u8, pub owner: u32, pub weapon: usize, pub gun: Gun, pub twin: bool,
    pub age: f32, pub life: f32,
    pub from: Vec3, pub dir: Vec3, arc: Option<Arc>, fastest: f32,
    /// How long its path is, how far what it will hit has strayed from where that
    /// was expected, and half the way between the two barrels of a double shot.
    pub length: f32, stray: Vec3, pub apart: Vec3,
    pub mark: Option<Mark>,
    /// Whether it ends against something rather than in the air.
    strikes: bool,
}
impl Shot {
    /// How far it has gone after some time.
    pub fn flown(&self, t: f32) -> f32 { self.gun.travelled(t, self.fastest) }
    /// Where it is after some distance, bent towards what it will hit.
    pub fn at(&self, d: f32) -> Vec3 { self.place(d) + self.stray * (d / self.length.max(1.0)) }
    /// How far it goes before its path is straight.
    pub fn bend(&self) -> f32 { self.arc.map_or(0.0, |a| a.radius * a.angle) }
    fn place(&self, d: f32) -> Vec3 {
        let Some(a) = self.arc else { return self.from + self.dir * d };
        let turn = a.radius * a.angle;
        let on = |t: f32| self.from + self.dir * (a.radius * t.sin()) + a.side * (a.radius * (1.0 - t.cos()));
        if d < turn { on(d / a.radius) } else { on(a.angle) + (self.dir * a.angle.cos() + a.side * a.angle.sin()) * (d - turn) }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlastKind { Fire, Ground, Building, Regen }
impl BlastKind {
    /// How many seconds it is seen for.
    pub fn time(self) -> f32 { match self { Self::Fire => 2.3, Self::Ground => 1.8, Self::Building => 4.0, Self::Regen => 3.2 } }
}
/// An explosion: `size` is half its width, and `age` is below zero until it starts.
#[derive(Clone, Serialize, Deserialize)]
pub struct Blast { pub pos: Vec3, pub age: f32, pub size: f32, pub kind: BlastKind }
#[derive(Clone, Serialize, Deserialize)]
pub struct Mine { pub pos: Vec3, fall: f32, pub team: u8, pub owner: u32, pub damage: f32, pub age: f32 }
/// A long-range missile on its way to a designated point.
#[derive(Clone, Serialize, Deserialize)]
pub struct Strike {
    /// Where it is going, where the laser first pointed, where it is and was fired.
    pub pos: Vec3, first: Vec3, pub at: Vec3, pub from: Vec3,
    pub team: u8, pub owner: u32, pub eta: f32, pub total: f32,
    /// Seconds the launcher still needs to turn, and the height it cruises at.
    wait: f32, high: f32,
    /// How much of the way it gets before enemy satellites destroy it.
    caught: Option<f32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Outcome { #[default] Playing, Won, Lost }
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Fired(&'static str, usize), Selected(&'static str), /// The player was hit: how badly, and how far that throws the view, in degrees.
    Hurt(f32, f32), Killed(String),
    /// Text for the player, with an optional voice recording.
    Message(String, String), Notice(String),
    /// Something of the player's broke.
    Alert(String),
    Sound(&'static str, Vec3),
    /// A sound in the player's own cockpit.
    Warning(&'static str),
    /// Two vehicles met, this hard from 0 to 1.
    Crash(f32, Vec3),
    Accomplished, Ended(Outcome),
}

/// Formation orders, as on the manual's wingman menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Command { #[default] FireAtWill, GroupFire, CoverMe, CeaseFire }
impl Command { pub fn label(self) -> &'static str { match self { Self::FireAtWill => "Fire at will", Self::GroupFire => "Group fire", Self::CoverMe => "Cover me", Self::CeaseFire => "Cease fire" } } }
/// Orders to a single wingman, given from the map.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Order { FlyTo(Vec3), Sentry(Vec3), Attack(u32) }

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Light { on: bool, fired: bool, since: f32, spent: bool }

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) enum Goal { Hold, Go(Vec3), Hunt(u32), Guard(Vec3), Leave(Vec3) }

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Squad { team: u8, name: String, plan: Option<String>, step: usize, since: f32, goal: Goal, until: f32, waypoint: usize }

/// Limits used by the training mission.
#[derive(Clone, Serialize, Deserialize)]
pub struct Rules {
    pub movement: bool, pub firing: bool, pub enemies_still: bool, pub turrets_off: bool, pub free_ammo: bool,
    /// Whether the sensor display shows anything, and the map and the outside
    /// view can be opened.
    pub radar: bool, pub map: bool, pub outside: bool,
    /// Whether clearing the field wins.
    pub goals: bool,
    /// A building that the sensor display shows even with `radar` off.
    pub checkpoint: Option<u32>,
}
impl Default for Rules { fn default() -> Self { Self { movement: true, firing: true, enemies_still: false, turrets_off: false, free_ammo: false, radar: true, map: true, outside: true, goals: true, checkpoint: None } } }

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Tally { pub destroyed: (u32, u32), pub lost: (u32, u32), pub rating: f32 }
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
pub struct Score { pub targets: Tally, pub wingmen: Tally, pub tanks: Tally, pub vehicles: Tally, pub buildings: Tally, pub difficulty: f32, pub saving: f32, pub total: f32, pub time: f32 }

/// The pilot's standing in the campaign, which some triggers ask about.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Standing { pub rating: f32, pub rank: String }

/// A way out of a base. Tanks leave one at a time.
#[derive(Clone, Serialize, Deserialize)]
pub struct Door { pub base: u32, pub section: usize, pub number: u8, pub open: f32, user: Option<u32>, closing: bool, inside: Vec3, outside: Vec3 }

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
    pub(crate) reserve: Vec<Unit>,
    pub(crate) away: Vec<Unit>,
    /// Inside a base, waiting for a door.
    pub(crate) parked: Vec<Unit>,
    pub doors: Vec<Door>,
    pub shots: Vec<Shot>, pub mines: Vec<Mine>, pub strikes: Vec<Strike>, pub blasts: Vec<Blast>,
    pub target: Option<u32>, pub target_locked: bool,
    pub waypoint: Option<Vec3>,
    pub outcome: Outcome,
    /// Objectives met; the player chooses when to finish.
    pub accomplished: bool,
    /// The player may leave, though the mission can still go wrong.
    boarding: bool,
    /// When the player's tank was lost.
    pub fallen: Option<f32>,
    pub time: f32,
    pub difficulty: usize,
    pub saves: u32,
    pub active_sensors: bool,
    pub command: Command,
    pub orders: HashMap<u32, Order>,
    pub rules: Rules,
    pub standing: Standing,
    /// How well each side sees each unit: 0 not at all, 1 as a contact, 2 fully.
    sight: HashMap<u32, [u8; 3]>,
    /// Units that gave themselves away, to whom and until when.
    shown: HashMap<u32, (u8, f32)>,
    /// Units the player's side can currently see.
    pub visible: HashSet<u32>,
    /// Enemy buildings the player's side has seen, and thinks still stand.
    #[serde(default)]
    pub known: HashSet<u32>,
    /// Whether the enemy can see the player.
    pub tracked: bool,
    pub(crate) seen: HashSet<String>,
    lights: HashMap<String, Light>,
    pub(crate) squads: Vec<Squad>,
    pub(crate) finished: HashSet<String>,
    /// At the start: tanks, trucks, buildings and targets, for the enemy and then us.
    totals: [[u32; 4]; 2],
    wingmen: u32,
    /// The top speed of the fastest vehicle so far, which rockets must outrun.
    fastest: f32,
    pub(crate) tick: u64,
    fired: u32,
    seed: u32,
}

pub(crate) fn matches(pattern: &str, name: &str) -> bool { pattern.strip_suffix('*').map_or(pattern == name, |p| name.starts_with(p)) }
fn category(u: &Unit) -> usize { if u.tank() { 0 } else if u.class == Class::Vehicle { 1 } else { 2 } }

impl World {
    pub fn new(terrain: Terrain, mission: Scenario, difficulty: usize, standing: Standing) -> Self {
        let (mut units, mut ruins, mut reserve, mut parked) = (vec![], vec![], vec![], vec![]);
        let mut seed = 0x2F6E_2B1;
        for (i, s) in std::iter::once(&mission.player).chain(&mission.units).enumerate() {
            let u = Unit::spawn(i as u32, s, &terrain, chance(&mut seed));
            if s.destroyed { ruins.push(u) } else if s.inactive { reserve.push(u) } else if s.base.is_some() && i > 0 { parked.push(u) } else { units.push(u) }
        }
        for u in &mut ruins { u.dead = true; for p in &mut u.sections { (p.down, p.since) = (true, -10.0); } }
        let mine = mission.player.team;
        let mut totals = [[0; 4]; 2];
        for u in units.iter().chain(&reserve).chain(&parked).filter(|u| !u.decorative) {
            let ours = &mut totals[(u.team == mine) as usize];
            ours[category(u)] += 1;
            ours[3] += u.target as u32;
        }
        let fastest = units.iter().chain(&parked).filter(|u| u.class == Class::Vehicle).map(|u| u.speed).fold(0.0, f32::max);
        let mut w = World {
            wingmen: units.iter().filter(|u| u.wingman).count() as u32,
            known: mission.units.iter().zip(1..).filter(|(u, _)| u.seen && u.building && u.team != mine).map(|(_, id)| id).collect(),
            seen: mission.units.iter().filter(|u| u.seen).map(|u| u.name.clone()).collect(),
            terrain, mission, units, wrecks: vec![], ruins, reserve, away: vec![], parked, doors: vec![], shots: vec![], mines: vec![], strikes: vec![], blasts: vec![],
            target: None, target_locked: false, waypoint: None, outcome: Outcome::Playing, accomplished: false, boarding: false, fallen: None, time: 0.0, difficulty: difficulty.min(4), saves: 0,
            active_sensors: true, command: Command::FireAtWill, orders: HashMap::new(), rules: Rules { free_ammo: difficulty == 0, ..Default::default() }, standing,
            sight: HashMap::new(), shown: HashMap::new(), visible: HashSet::new(), tracked: false, lights: HashMap::new(), squads: vec![], finished: HashSet::new(), totals, fastest, tick: 0, fired: 0, seed,
        };
        w.enter_bases();
        w.muster();
        w.look();
        w
    }

    /// Restores what isn't kept in a save.
    pub fn resume(&mut self, terrain: Terrain, mission: Scenario) {
        (self.terrain, self.mission) = (terrain, mission);
        self.level_ground();
    }

    /// Gives every unit its solid shape, by kind and owner, and puts it in its place:
    /// buildings on levelled ground, and groups in line.
    pub fn shape(&mut self, of: impl Fn(&str, u8) -> Shape) {
        for u in self.units.iter_mut().chain(&mut self.ruins).chain(&mut self.reserve).chain(&mut self.parked) {
            let s = of(&u.kind, u.team);
            for (section, number, inside, outside) in s.doors { self.doors.push(Door { base: u.id, section, number, open: 0.0, user: None, closing: false, inside, outside }); }
            if s.boxes.is_empty() { continue; }
            (u.boxes, u.radius, u.mounts) = (s.boxes, s.radius, s.mounts);
        }
        for (id, y) in self.level_ground() {
            for u in self.units.iter_mut().chain(&mut self.ruins).chain(&mut self.reserve).filter(|u| u.id == id) { u.pos.y = y; u.home.y = y; }
        }
        // Each member stands to the east of the one before, by twice its size.
        let mut line: HashMap<(u8, String), f32> = HashMap::new();
        for u in self.units[1..].iter_mut().chain(&mut self.reserve).filter(|u| u.class == Class::Vehicle && !u.wingman) {
            let off = line.entry((u.team, u.name.clone())).or_insert(0.0);
            u.pos.x += *off;
            *off += u.radius * 2.0;
        }
        for u in self.units.iter_mut().chain(&mut self.reserve).filter(|u| u.class == Class::Vehicle) {
            u.pos.y = u.over(&self.terrain) + 6.25 - u.belly();
            u.home = u.pos;
        }
        self.enter_bases();
        self.look();
    }
    /// Levels the ground under each building. Gives the heights, by unit.
    fn level_ground(&mut self) -> Vec<(u32, f32)> {
        let mut list: Vec<&Unit> = self.units.iter().chain(&self.wrecks).chain(&self.ruins).chain(&self.reserve).filter(|u| u.class != Class::Vehicle && !u.boxes.is_empty()).collect();
        list.sort_by_key(|u| u.id);
        list.into_iter().filter_map(|u| {
            let covers = |x: f32, z: f32| { let p = u.to_local(vec3(x, u.pos.y, z)); u.boxes.iter().any(|b| p.x >= b.low.x && p.x <= b.high.x && p.z >= b.low.z && p.z <= b.high.z) };
            Some((u.id, self.terrain.flatten(u.pos.x, u.pos.z, u.radius * 1.5, covers)?))
        }).collect()
    }
    /// Places what starts in a base there.
    fn enter_bases(&mut self) {
        for i in (0..self.parked.len()).rev() {
            let p = &self.parked[i];
            let Some(b) = self.units.iter().find(|b| b.class != Class::Vehicle && Some(&b.name) == p.base.as_ref()) else {
                // Its base isn't here yet, or never was.
                if !self.reserve.iter().any(|r| Some(&r.name) == p.base.as_ref()) { self.parked.remove(i); }
                continue;
            };
            let at = b.pos;
            (self.parked[i].pos, self.parked[i].home) = (at, at);
        }
    }

    pub(crate) fn random(&mut self) -> f32 { chance(&mut self.seed) }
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

    /// How far one unit's sensors find another. Quiet ones reach half as far.
    pub(crate) fn sensor_range(&self, by: &Unit, u: &Unit) -> f32 {
        let size = match u.class { Class::Vehicle if u.stealthy() => 1.0 / u.stealth, Class::Vehicle if !u.tank() => 1.5, Class::Vehicle => 1.0, _ if u.kind.ends_with("Sensor") => 0.8, _ => 1.0 };
        REACH * by.sight * size * if by.active { 1.0 } else { 0.5 }
    }
    /// Whether the ground leaves a clear line between two units.
    pub(crate) fn clear(&self, a: &Unit, b: &Unit) -> bool { self.open(a.pos + Vec3::Y * a.radius * 0.5, b.pos + Vec3::Y * b.radius * 0.5) }
    pub(crate) fn open(&self, a: Vec3, b: Vec3) -> bool {
        let n = (a.distance(b) / 46.875).ceil().max(1.0);
        (1..=n as u32).all(|i| { let p = a.lerp(b, i as f32 / n); p.y > self.terrain.rough(p.x, p.z) })
    }
    /// How well one unit makes out another. Something that scans gives itself away
    /// through hills; the rest must be in the open.
    fn sees(&self, by: &Unit, u: &Unit) -> u8 {
        if by.sight == 0.0 || (by.class == Class::Vehicle && by.gear[2] == 0) || flat(by.pos - u.pos) > self.sensor_range(by, u) { return 0; }
        let loud = if u.class == Class::Vehicle { u.active && u.gear[2] > 0 } else { u.kind.ends_with("Sensor") };
        if loud || self.clear(by, u) { 1 + by.active as u8 } else { 0 }
    }
    pub(crate) fn detects(&self, by: &Unit, u: &Unit) -> bool { self.sees(by, u) > 0 }
    /// How well a side sees a unit: 0 not at all, 1 as a contact, 2 fully.
    pub fn known_to(&self, side: u8, id: u32) -> u8 { self.sight.get(&id).map_or(0, |s| s[side as usize % 3]) }
    fn look(&mut self) {
        self.units[0].active = self.active_sensors && self.units[0].gear[2] > 0;
        let (mine, range) = (self.units[0].team, REACH * self.units[0].sight);
        let mut sight = HashMap::new();
        for u in &self.units {
            let side = &self.mission.federations[u.team as usize % 3];
            let told = (side.disclose_targets && u.target) || (side.disclose_buildings && u.class != Class::Vehicle) || (side.disclose_vehicles && u.class == Class::Vehicle);
            let levels: [u8; 3] = std::array::from_fn(|s| {
                if u.team as usize == s || told { return 2; }
                let mut best = self.shown.get(&u.id).is_some_and(|x| x.0 as usize == s && x.1 > self.time) as u8;
                for by in self.units.iter().filter(|b| b.team as usize == s && b.sight > 0.0) { best = best.max(self.sees(by, u)); if best == 2 { break; } }
                best
            });
            if (0..3).any(|s| s != u.team as usize && levels[s] > 0) { self.seen.insert(u.name.clone()); }
            sight.insert(u.id, levels);
        }
        // On the easiest setting the display shows everything within range.
        let p = self.units[0].pos;
        self.visible = self.units.iter().filter(|u| sight[&u.id][mine as usize % 3] > 0 || (self.difficulty == 0 && u.pos.distance(p) < range)).map(|u| u.id).collect();
        let told = self.mission.federations[mine as usize % 3].disclose_vehicles;
        self.tracked = !told && (0..3).any(|s| s != mine as usize && sight[&0][s] > 0);
        self.sight = sight;
        let mine_sees = |x: &Unit| { let f = &self.mission.federations[x.team as usize % 3]; f.disclose_buildings || (f.disclose_targets && x.target) || self.units.iter().any(|b| b.team == mine && self.detects(b, x)) };
        // One lost out of sight stays on the map until someone looks.
        let gone: Vec<u32> = self.wrecks.iter().filter(|x| self.known.contains(&x.id) && mine_sees(x)).map(|x| x.id).collect();
        self.known.extend(self.units.iter().filter(|u| u.team != mine && u.class != Class::Vehicle && self.visible.contains(&u.id)).map(|u| u.id));
        for id in gone { self.known.remove(&id); }
    }

    // ---- Mission logic ---------------------------------------------------

    pub(crate) fn members(&self, pattern: &str) -> impl Iterator<Item = &Unit> { let p = pattern.to_string(); self.units.iter().chain(&self.away).chain(&self.parked).filter(move |u| u.alive() && matches(&p, &u.name)) }
    fn known(&self, pattern: &str) -> bool { self.members(pattern).next().is_some() || self.wrecks.iter().chain(&self.ruins).any(|u| matches(pattern, &u.name)) }

    /// `None` when a condition isn't understood, so that it can't misfire.
    pub(crate) fn check(&self, c: &Condition, since: f32) -> Option<bool> {
        let a = |i: usize| c.args.get(i).map(String::as_str);
        let n = |i: usize| a(i).and_then(|v| v.parse::<f32>().ok());
        // Names, and how many of them are wanted at least.
        let names = || c.args.iter().filter(|x| x.parse::<f32>().is_err());
        let least = c.args.iter().find_map(|x| x.parse::<usize>().ok()).unwrap_or(1);
        let whole = |armed: bool| names().flat_map(|x| self.members(x)).filter(|u| !armed || u.class != Class::Vehicle || (0..u.guns.len()).any(|i| u.usable(i))).count() >= least;
        // Things not on the field yet can't have been destroyed.
        let gone = |now: bool| names().any(|x| self.known(x)) && !names().any(|x| self.reserve.iter().any(|u| matches(x, &u.name))) && !now;
        let near = || self.place(a(1).unwrap_or("")).map(|p| self.members(a(0).unwrap_or("")).next().is_some_and(|u| flat(u.pos - p) < n(2).unwrap_or(50000.0) / 64.0));
        let seen = || self.seen.iter().filter(|s| matches(a(0).unwrap_or(""), s)).count() >= least;
        let together = || { let mut v = self.members(a(0).unwrap_or("")).map(|u| u.pos); v.next().is_some_and(|p| v.all(|q| flat(p - q) < n(1).unwrap_or(10000.0) / 64.0)) };
        Some(match c.call.as_str() {
            "IsIntact" => whole(false), "IsFunctional" => whole(true),
            "NotIntact" => gone(whole(false)), "NotFunctional" => gone(whole(true)),
            "IsTrue" => self.on(a(0)?),
            "NotTrue" => !self.on(a(0)?),
            "IsSeen" => seen(),
            "NotSeen" => !seen(),
            "IsGroupAtLocation" => near()?,
            "NotGroupAtLocation" => !near()?,
            "IsGroupTogether" => together(),
            "NotGroupTogether" => !together(),
            "IsPassed" => self.time >= n(0)?,
            "NotPassed" => self.time < n(0)?,
            "Wait" => match n(0) { Some(t) => self.time - since >= t, None => self.on(a(0)?) },
            "IsFinished" => self.finished.contains(a(0)?),
            "IsExecuting" => self.squads.iter().any(|s| s.plan.as_deref() == a(0) && self.members(&s.name).next().is_some()),
            "IsMissionScore" => self.accomplished && self.score().total >= n(0)?,
            "IsCampaignScore" => self.standing.rating >= n(0)?,
            "IsRank" => self.standing.rank.eq_ignore_ascii_case(a(0)?),
            _ => return None,
        })
    }
    pub(crate) fn on(&self, trigger: &str) -> bool { trigger == "Default" || self.lights.get(trigger).is_some_and(|l| l.on) }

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
        if !self.lights.contains_key("Default") { self.lights.insert("Default".into(), Light { on: true, fired: true, ..Default::default() }); now.push("Default".to_string()); }
        for i in 0..self.mission.triggers.len() {
            let t = &self.mission.triggers[i];
            let was = self.lights.get(&t.name).copied().unwrap_or(Light { since: self.time, ..Default::default() });
            let holds = self.holds(&t.conditions, was.since);
            let mut l = was;
            let act = match t.kind {
                When::Once => { l.on |= holds; l.on && !was.fired }
                When::Always => { l.on |= holds; l.on }
                When::Follows => { l.on = holds; holds && !was.on }
                When::FollowsOnce => { l.on = holds && !was.spent; l.spent |= was.on && !holds; l.on && !was.fired }
                // `spent` remembers that the conditions already held.
                When::Edge => { l.on = holds && !was.spent; l.spent = holds; l.on }
            };
            l.fired |= act;
            if act { now.push(t.name.clone()); }
            self.lights.insert(t.name.clone(), l);
        }
        for name in now { for a in self.mission.actions.clone().into_iter().filter(|a| a.trigger == name) { self.act(&a.kind, &a.param, &a.voice, ev); } }
        if self.rules.goals && self.outcome == Outcome::Playing && !self.mission.actions.iter().any(|a| matches!(a.kind.as_str(), "Win" | "Retreat")) { self.judge(ev); }
    }

    /// Without a script, a side is beaten once all its targets are gone, or all its
    /// tanks if it had no targets.
    fn judge(&mut self, ev: &mut Vec<Event>) {
        let mine = self.units[0].team;
        let left = |t: u8, want: &dyn Fn(&Unit) -> bool| self.units.iter().chain(&self.reserve).chain(&self.parked).chain(&self.away).any(|u| u.team == t && u.alive() && want(u));
        let had = |t: u8, want: &dyn Fn(&Unit) -> bool| self.wrecks.iter().any(|u| u.team == t && want(u));
        let (goal, tank) = (|u: &Unit| u.target, |u: &Unit| u.tank());
        let marked = |t: u8| left(t, &goal) || had(t, &goal);
        let beaten = |t: u8| if marked(t) { !left(t, &goal) } else { !self.mission.federations[t as usize].regen_tanks && had(t, &tank) && !left(t, &tank) };
        let there: Vec<u8> = (0..3).filter(|&t| left(t, &|_| true) || had(t, &|_| true)).collect();
        if beaten(mine) { let why = if marked(mine) { "All targets destroyed" } else { "All tanks destroyed" }; self.end(Outcome::Lost, why, "", ev); return; }
        let standing = there.iter().filter(|&&t| !beaten(t)).count();
        let ends = there.iter().any(|&t| t != mine && self.mission.federations[t as usize].ends && beaten(t));
        let foes = there.iter().filter(|&&t| t != mine);
        // Or once nothing that can fight is left, and no target either.
        let harmless = foes.clone().next().is_some() && foes.clone().all(|&t| !self.mission.federations[t as usize].regen_tanks && !left(t, &goal) && !left(t, &|u| u.tank() && (0..u.guns.len()).any(|i| u.usable(i)))) && self.wrecks.iter().any(|u| u.team != mine);
        if (standing < 2 && there.len() > 1) || ends || harmless { self.accomplish(ev); }
    }

    fn act(&mut self, kind: &str, param: &str, voice: &str, ev: &mut Vec<Event>) {
        match kind {
            "SetWaypoint" => self.waypoint = self.place(param).or(self.waypoint),
            "Text" => ev.push(Event::Message(param.into(), voice.into())),
            "Voice" => ev.push(Event::Message(String::new(), if voice.is_empty() { param.into() } else { voice.into() })),
            // The player may leave, but the mission can still be lost.
            "Retreat" => if !self.boarding { self.boarding = true; self.report(param, voice, ev); }
            "Win" => if !self.accomplished { self.report(param, voice, ev); self.accomplish(ev); }
            "Defeat" => self.end(Outcome::Lost, param, voice, ev),
            "Activate" => {
                let names: Vec<&str> = param.split(',').map(str::trim).collect();
                let (go, stay) = std::mem::take(&mut self.reserve).into_iter().partition(|u: &Unit| names.iter().any(|n| matches(n, &u.name)));
                self.reserve = stay;
                for u in go {
                    self.fastest = self.fastest.max(if u.class == Class::Vehicle { u.speed } else { 0.0 });
                    if u.base.is_some() { self.parked.push(u); } else { self.units.push(u); }
                }
                self.enter_bases();
                self.muster();
            }
            _ => {}
        }
    }
    fn report(&self, text: &str, voice: &str, ev: &mut Vec<Event>) {
        if text.is_empty() && voice.is_empty() { ev.push(Event::Message("Mission completed!".into(), "IngameMissionCompleted.wav".into())); } else { ev.push(Event::Message(text.into(), voice.into())); }
    }
    fn accomplish(&mut self, ev: &mut Vec<Event>) { if !self.accomplished && self.outcome == Outcome::Playing { self.accomplished = true; ev.push(Event::Accomplished); } }
    fn end(&mut self, o: Outcome, why: &str, voice: &str, ev: &mut Vec<Event>) {
        if self.outcome != Outcome::Playing || (o == Outcome::Lost && self.accomplished && !why.is_empty()) { return; }
        self.outcome = o;
        if !why.is_empty() { ev.push(Event::Message(why.into(), voice.into())); }
        ev.push(Event::Ended(o));
    }
    /// Whether the player could end the mission now.
    pub fn may_finish(&self) -> bool { self.accomplished || self.boarding }
    /// Ends a mission that's done, unless the player's group is in a fight.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut ev = vec![];
        if !self.may_finish() || self.outcome != Outcome::Playing { return ev; }
        if self.units.iter().any(|u| (u.id == 0 || u.wingman) && u.hurt_by.is_some_and(|h| self.time - h.1 < 15.0 && self.unit(h.0).is_some_and(|e| e.tank() && e.team != u.team))) {
            ev.push(Event::Notice("Can't engage autopilot while still in battle!".into()));
            return ev;
        }
        self.run_triggers(&mut ev);
        self.end(Outcome::Won, "", "", &mut ev);
        ev
    }

    /// What the mission awards, going by which triggers are on.
    pub fn awards(&self) -> Vec<&crate::assets::scenario::Bonus> { self.mission.bonuses.iter().filter(|b| self.on(&b.trigger)).collect() }

    /// The original's rating. Each kind of loss or success has a weight, and only
    /// kinds that the mission has count.
    pub fn score(&self) -> Score {
        let mine = self.units[0].team;
        let count = |ours: bool, want: &dyn Fn(&Unit) -> bool| self.wrecks.iter().chain(self.units.first().filter(|u| u.dead)).filter(|u| !u.decorative && (u.team == mine) == ours && want(u)).count() as u32;
        let mut weights = 0.0;
        let mut tally = |c: usize, win: f32, keep: f32| {
            let is = |u: &Unit| if c == 3 { u.target } else { category(u) == c };
            let (of, ours) = (self.totals[0][c], self.totals[1][c]);
            let (d, l) = (count(false, &is).min(of), count(true, &is).min(ours));
            if of > 0 { weights += win; }
            if ours > 0 { weights += keep; }
            let share = |a: u32, b: u32| a as f32 / b.max(1) as f32;
            Tally { destroyed: (d, of), lost: (l, ours), rating: win * share(d, of) + keep * share(ours - l, ours) }
        };
        let (mut targets, mut buildings, mut tanks, mut vehicles) = (tally(3, 2.0, 25.0), tally(2, 7.0, 15.0), tally(0, 15.0, 10.0), tally(1, 3.0, 3.0));
        let gone = self.wrecks.iter().filter(|u| u.wingman).count() as u32;
        let mut wingmen = Tally { destroyed: (0, 0), lost: (gone, self.wingmen), rating: 20.0 * (self.wingmen - gone.min(self.wingmen)) as f32 / self.wingmen.max(1) as f32 };
        if self.wingmen > 0 { weights += 20.0; }
        let k = 5000.0 / weights.max(1.0) / self.mission.normal_score;
        let mut base = 0.0;
        for t in [&mut targets, &mut buildings, &mut tanks, &mut vehicles, &mut wingmen] { t.rating *= k; base += t.rating; }
        let difficulty = base * 0.5 * self.difficulty as f32;
        let saving = (base + difficulty) * match self.saves { 0 => 0.5, 1 => 0.25, _ => 0.0 };
        Score { targets, wingmen, tanks, vehicles, buildings, difficulty, saving, total: (base + difficulty + saving).floor(), time: self.time }
    }

    // ---- Computer pilots -------------------------------------------------

    fn nearest(&self, from: Vec3, want: impl Fn(&Unit) -> bool) -> Option<&Unit> { self.units.iter().filter(|u| want(u)).min_by(|a, b| a.pos.distance_squared(from).total_cmp(&b.pos.distance_squared(from))) }

    fn plan_ahead(&mut self) { if self.tick % 60 == 13 { self.command_squads(); } }
    /// Whether a vehicle has reached the base it was told to land at.
    fn landed(&self, u: &Unit) -> bool {
        u.class == Class::Vehicle && !u.wingman && matches!(self.squads.iter().find(|s| s.team == u.team && s.name == u.name).map(|s| s.goal), Some(Goal::Leave(p)) if flat(p - u.pos) < 110.0)
    }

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
                let base = self.nearest(lead.pos, |u| u.team == lead.team && (u.kind.ends_with("Spaceship") || u.kind.ends_with("Depot")));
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
                let drift = u.vel.dot(right(u.yaw)) / u.top_speed();
                cmd.drive.x = (-drift * 1.5).clamp(-0.8, 0.8);
                if u.vel.dot(to.normalize()) > 6.0 + to.length() * 0.35 { cmd.drive.y = -0.6; }
                cmd.drive = cmd.drive.clamp_length_max(1.0);
            } else { cmd.drive = -vec2(u.vel.dot(right(u.yaw)), u.vel.dot(forward(u.yaw, 0.0))) / u.top_speed() * 2.0; cmd.drive = cmd.drive.clamp_length_max(1.0); }
            // Hop over anything solid in the way.
            let ahead = u.pos + vec3(u.vel.x, 0.0, u.vel.z) * 0.9;
            if self.units.iter().any(|b| b.class != Class::Vehicle && b.gap(ahead) < 9.0 && !(b.team == u.team && b.kind.ends_with("Spaceship"))) { cmd.lift = 1.0; }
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
                let has = |k: usize| (0..u.guns.len()).find(|&s| u.guns[s].kind == k && u.usable(s));
                let slot = if f.class != Class::Vehicle { has(PLASMA).filter(|_| dist < 240.0).or(has(MISSILE)) } else if dist > 260.0 && !f.stealthy() && (self.time * 0.21 + u.id as f32 * 0.7).fract() < 0.3 { has(MISSILE) } else { None }.or(has(RAIL)).or(has(ROCKETS)).or(has(MISSILE)).unwrap_or(0);
                let w = &u.guns[slot];
                let to = f.centre() + f.vel * (dist / w.top.max(200.0)) - u.centre();
                let (err, perr) = (steer(to), (to.y / to.length().max(1.0)).asin() - u.aim());
                let side = if (self.time * 0.3 + u.id as f32 * 1.7).sin() > 0.0 { 0.6 } else { -0.6 };
                let stand = if f.class == Class::Vehicle { 220.0 } else { 140.0 };
                // Counter the glide, or it would sail straight past.
                let (across, closing) = (u.vel.dot(right(u.yaw)) / u.top_speed(), u.vel.dot(forward(u.yaw, 0.0)) / u.top_speed());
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

    /// Fires if it can.
    fn fire(&mut self, i: usize, target: Option<u32>, ev: &mut Vec<Event>) -> Option<()> {
        let u = &self.units[i];
        let g = u.gun()?;
        if u.since_shot < g.reload || !u.usable(u.slot) { return None; }
        // A twin gun with energy for one barrel fires one.
        let barrels = if g.energy > 0.0 { g.barrels.min(2).min((u.energy / g.energy) as u32) } else { 1 };
        if barrels == 0 { return None; }
        let (yaw, pitch) = if u.class == Class::Turret { (u.yaw - u.barrel.x, u.barrel.y) } else { (u.yaw, u.aim()) };
        let dir = forward(yaw, pitch);
        let (id, team) = (u.id, u.team);
        // Barrels and racks take turns, and a double shot leaves between the two.
        let n = match g.kind { MISSILE => 2 + (u.shots & 1) as usize, PLASMA => 5, MINE => 4, _ => (u.shots & 1) as usize };
        let mount = |n: usize| u.mounts.get(n.min(u.mounts.len().wrapping_sub(1))).copied().unwrap_or(vec3(0.0, 1.0, -8.0));
        let at = if u.class == Class::Turret { mount(0) } else if barrels == 2 { (mount(0) + mount(1)) / 2.0 } else { mount(n) };
        let from = if u.class == Class::Turret { u.pos + right(yaw) * at.x + Vec3::Y * at.y - forward(yaw, 0.0) * at.z } else { u.stance().transform_point3(at) };
        match g.kind {
            DESIGNATOR => {
                // Only one missile at a time answers to each laser.
                if self.strikes.iter().any(|s| s.owner == id) { return None; }
                let Some(p) = self.spot(i) else { return None };
                let launcher = self.units.iter().filter(|l| l.team == team && l.kind.ends_with("Launcher")).min_by(|a, b| { let d = |u: &Unit| (u.pos.x - p.x).abs() + (u.pos.z - p.z).abs(); d(a).total_cmp(&d(b)) });
                let Some(l) = launcher else {
                    self.units[i].since_shot = 0.0;
                    if i == 0 { ev.push(Event::Notice("No missile launchers available".into())); }
                    return None;
                };
                let strike = self.launch(l, p, team, id);
                ev.push(Event::Sound("WeapSurfMiss8", l.pos));
                self.strikes.push(strike);
            }
            MINE => { self.mines.push(Mine { pos: from, fall: from.y, team, owner: id, damage: g.damage, age: 0.0 }); }
            _ => {
                let mut s = self.shoot(i, g, barrels == 2, from, dir, target);
                s.length = s.flown(s.life);
                if barrels == 2 { s.apart = right(yaw) * (mount(1).x - mount(0).x) / 2.0; }
                // Nothing goes off with something right in front of the muzzle.
                if s.strikes && s.life * s.gun.top < 16.0 && s.mark.is_none() { return None; }
                self.fired += 1;
                self.shots.push(s);
            }
        }
        let u = &mut self.units[i];
        u.since_shot = 0.0;
        u.shots = u.shots.wrapping_add(1);
        u.energy -= g.energy * barrels as f32;
        if g.rounds > 0 && !(i == 0 && self.rules.free_ammo) { u.ammo[u.slot] -= 1; }
        let sound = match g.kind { RAIL if u.class == Class::Turret => "WeapRail3", RAIL if barrels == 2 => "WeapRail2", k => WEAPONS[k].sound };
        ev.push(if i == 0 { Event::Fired(sound, g.kind) } else { Event::Sound(sound, from) });
        // The pilot is warned of missiles, if anything is there to see them.
        if g.kind == MISSILE && target == Some(self.units[0].id) && i != 0 && self.units[0].active { ev.push(Event::Warning("Alarm05")); }
        let u = &mut self.units[i];
        if i == 0 && !u.usable(u.slot) && let Some(n) = (0..u.guns.len()).filter(|&n| u.usable(n)).min_by_key(|&n| u.guns[n].kind) { u.slot = n; ev.push(Event::Selected(WEAPONS[u.guns[n].kind].name)); }
        Some(())
    }
    /// Where a tank's laser meets the ground or a building.
    fn spot(&self, i: usize) -> Option<Vec3> {
        let u = &self.units[i];
        let (from, dir) = (u.centre(), forward(u.yaw, u.aim()));
        (1..=200).map(|n| from + dir * n as f32 * 8.0).find(|p| p.y < self.terrain.height(p.x, p.z) || self.units.iter().any(|b| b.class != Class::Vehicle && b.gap(*p) < 0.0))
    }
    fn launch(&self, l: &Unit, to: Vec3, team: u8, owner: u32) -> Strike {
        let from = l.pos + Vec3::Y * 10.0;
        let way = to - from;
        // Turning takes a while, and the path must clear the hills.
        let turn = { let a = right(l.yaw - l.barrel.x).dot(way).atan2(forward(l.yaw - l.barrel.x, 0.0).dot(way)); a.abs().to_degrees() / 25.0 };
        let n = (flat(way) / 100.0).ceil().max(1.0) as u32;
        let ridge = (0..=n).map(|i| { let p = from + way * (i as f32 / n as f32); self.terrain.rough(p.x, p.z) }).fold(f32::MIN, f32::max);
        let high = (from.y.max(self.terrain.height(to.x, to.z) + 23.4) + 234.4).max(ridge + 78.1);
        let total = ((flat(way) + (high - from.y) + (high - to.y)) / 320.0).min(65.5);
        // Any enemy sensor tower near the way calls a satellite down on it.
        let caught = self.units.iter().filter(|s| s.team != team && s.kind.ends_with("Sensor")).filter_map(|s| {
            let (a, d) = (vec2(from.x - s.pos.x, from.z - s.pos.z), vec2(way.x, way.z));
            let (qa, qb, qc) = (d.length_squared().max(1.0), a.dot(d), a.length_squared() - 3200.0 * 3200.0);
            if qc <= 0.0 { return Some(0.0); }
            let root = qb * qb - qa * qc;
            let t = (-qb - root.max(0.0).sqrt()) / qa;
            (root >= 0.0 && (0.0..=1.0).contains(&t)).then_some(t)
        }).reduce(f32::min).map(|t| t.clamp(0.08, 0.92));
        Strike { pos: to, first: to, at: from, from, team, owner, eta: total + turn, total, wait: turn, high, caught }
    }

    /// Works out a shot's whole flight, and what it will meet.
    fn shoot(&self, i: usize, gun: Gun, twin: bool, from: Vec3, dir: Vec3, target: Option<u32>) -> Shot {
        let u = &self.units[i];
        let easy = i == 0 && self.difficulty == 0;
        let mut s = Shot { number: self.fired, length: gun.range, stray: Vec3::ZERO, apart: Vec3::ZERO, pos: from, vel: dir * gun.top, team: u.team, owner: u.id, weapon: gun.kind, gun, twin, age: 0.0, life: gun.time(gun.range, self.fastest), from, dir, arc: None, fastest: self.fastest, mark: None, strikes: false };
        // Missiles turn towards where a locked target will be, but no further once
        // they are off. Stealth tanks and buildings can't be locked.
        if gun.kind == MISSILE && let Some(t) = target.and_then(|id| self.unit(id)).filter(|t| t.class == Class::Vehicle && t.team != u.team && !t.stealthy()) {
            let (mut when, mut length) = (0.0, 0.0);
            for _ in 0..9 {
                let to = t.centre() + t.vel * when - from;
                let side = (to - dir * to.dot(dir)).normalize_or(Vec3::Y);
                let (x, y) = (to.dot(dir), to.dot(side).max(1e-3));
                let r = gun.turn.min(0.98 * (x * x + y * y) / (2.0 * y));
                let angle = (x.atan2(r - y) - (r / x.hypot(r - y)).min(1.0).acos()).rem_euclid(std::f32::consts::TAU);
                s.arc = Some(Arc { side, radius: r, angle });
                length = r * angle + (to - dir * (r * angle.sin()) - side * (r * (1.0 - angle.cos()))).length();
                let next = gun.time(length, self.fastest);
                let done = (next - when).abs() < 0.05;
                when = next;
                if done { break; }
            }
            (s.life, s.length) = (when, length);
            s.mark = Some(Mark { id: t.id, at: Vec3::ZERO, luck: 0.0, follow: easy });
        }
        let step = 1.0 / 60.0;
        let near: Vec<&Unit> = self.units.iter().filter(|t| t.id != u.id && t.alive() && Some(t.id) != s.mark.map(|m| m.id) && t.centre().distance(from) - t.radius < gun.range + t.vel.length() * s.life + 50.0)
            .filter(|t| s.arc.is_some() || { let d = t.centre() - from; (d - dir * d.dot(dir)).length() < t.radius * 1.6 + t.vel.length() * s.life + 30.0 }).collect();
        let (mut t, mut a) = (0.0, from);
        while t < s.life {
            let b = s.place(gun.travelled(t + step, self.fastest));
            let mut hit = None;
            for o in &near {
                let wide = if easy && o.team != u.team && (o.class == Class::Vehicle || o.radius < 0.105 * o.centre().distance(from)) { (o.centre().distance(from) * 0.0524).min(1.5 * o.radius) } else { 0.0 };
                let close = if wide > 0.0 { o.centre().distance((a + b) / 2.0 - o.vel * t) < o.radius + wide } else { o.crossed(a - o.vel * t, b - o.vel * (t + step), 0.3) };
                if close { hit = Some(o); break; }
            }
            if let Some(o) = hit {
                let p = b - o.vel * (t + step);
                (s.life, s.mark, s.strikes) = (t + step, Some(Mark { id: o.id, at: p - o.pos, luck: 0.0, follow: false }), true);
                break;
            }
            if b.y < self.terrain.height(b.x, b.z) { (s.life, s.mark, s.strikes) = (t + step, None, true); break; }
            (a, t) = (b, t + step);
        }
        s
    }

    pub fn hostile(&self, u: &Unit) -> bool { u.team != self.units[0].team }
    /// The best thing to aim at: near the middle of the view, and hostile.
    fn pick_target(&self, cycle: bool) -> Option<u32> {
        if !self.rules.radar { return None; }
        let p = self.player();
        let (f, r) = (forward(p.yaw, p.pitch), right(p.yaw));
        let up = r.cross(f);
        let mut v: Vec<(f32, u32)> = self.units[1..].iter().filter(|u| self.visible.contains(&u.id) && u.pos.distance(p.pos) < REACH * p.sight).filter_map(|u| {
            let d = u.centre() - p.centre();
            let ahead = d.dot(f);
            // The view is 80 degrees across and 64 high.
            let (x, y) = (d.dot(r) / ahead / 0.839, d.dot(up) / ahead / 0.629);
            if ahead < 1.0 || x.abs() > 1.0 || y.abs() > 1.0 { return None; }
            Some((x.abs() + y.abs() + d.length() / 640.0 - if u.class == Class::Vehicle { 0.5 } else { 0.0 } - if self.hostile(u) { 100.0 } else { 0.0 }, u.id))
        }).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        if cycle && let Some(o) = v.iter().find(|t| Some(t.1) != self.target) { return Some(o.1); }
        v.first().map(|t| t.1)
    }

    pub fn step(&mut self, intent: &Intent) -> Vec<Event> {
        let mut ev = vec![];
        self.blasts.retain_mut(|b| { b.age += DT; b.age < b.kind.time() });
        if self.outcome != Outcome::Playing { return ev; }
        self.time += DT;
        self.tick += 1;
        let idle = Intent::default();
        let intent = if self.rules.movement { intent } else { &idle };

        let p = &mut self.units[0];
        if let Some(i) = intent.pick.and_then(|k| p.guns.iter().position(|g| g.kind == k)) {
            if p.usable(i) { p.slot = i; ev.push(Event::Selected(WEAPONS[p.guns[i].kind].name)); }
            else { ev.push(Event::Notice(match p.guns[i].kind { ROCKETS => "There are no Hyper-Velocity Rockets left", MISSILE => "There are no missiles left", MINE => "There are no mines left", RAIL => "Rail Gun is not functional", PLASMA => "Plasma Cannon is not functional", _ => "Laser Designator is not functional" }.into())); }
        }
        if intent.weapon_step != 0 && !p.guns.is_empty() {
            let n = p.guns.len() as i32;
            // Skips whatever is broken or empty.
            let step = intent.weapon_step;
            for k in 0..n { let to = (p.slot as i32 + step + k * step.signum()).rem_euclid(n) as usize; if p.usable(to) { p.slot = to; break; } }
            ev.extend(p.gun().map(|g| Event::Selected(WEAPONS[g.kind].name)));
        }
        if self.tick % (8 * TICK) == 7 { self.look(); }
        if self.tick % (256 * TICK) == 9 && self.tracked { ev.push(Event::Notice("Enemy sensors are tracking you".into())); ev.push(Event::Warning("Alarm04")); }
        self.plan_ahead();
        let live = self.target.is_some_and(|id| self.visible.contains(&id) && self.unit(id).is_some());
        if !live { self.target_locked = false; }
        if intent.next_target { self.target = self.pick_target(true); self.target_locked = true; } else if !self.target_locked && (self.tick % 24 == 0 || !live) { self.target = self.pick_target(false); }

        for i in 0..self.units.len() {
            self.units[i].recharge();
            if self.units[i].dead || self.units[i].class == Class::Building { continue; }
            if self.units[i].class == Class::Turret { self.man_bunker(i, &mut ev); continue; }
            let (mut cmd, target, slot) = if i == 0 { (*intent, self.target, self.units[0].slot) } else { self.think(i) };
            if i == 0 { cmd.fire &= self.rules.firing; } else { self.units[i].slot = slot; }
            if self.units[i].leaving > 0.0 {
                let u = &mut self.units[i];
                u.leaving -= DT;
                u.pos += u.vel * DT;
                u.pos.y = u.pos.y.max(self.terrain.height(u.pos.x, u.pos.z) - u.belly() + 0.5);
                continue;
            }
            // The player's tank feels the ground all the time. The others make do with
            // the original's ten times a second.
            let feel = i == 0 || (self.tick + self.units[i].id as u64).is_multiple_of(TICK);
            let hop = self.hop(i);
            self.units[i].drive(&cmd, &self.terrain, hop, feel);
            if cmd.fire { self.fire(i, target, &mut ev); }
        }
        self.run_doors();
        self.bump(&mut ev);
        self.move_shots(&mut ev);
        self.run_mines(&mut ev);
        self.run_strikes(&mut ev);
        self.clear_up(&mut ev);
        if self.tick % (16 * TICK) == 5 { self.rebuild(&mut ev); }
        // The end comes a moment after the player's tank does.
        if self.units[0].dead && self.fallen.is_none() { self.fallen = Some(self.time); }
        if self.fallen.is_some_and(|t| self.time > t + 2.5) { self.end(Outcome::Lost, "", "", &mut ev); }
        else if self.tick % 30 == 1 { self.run_triggers(&mut ev); }
        ev
    }

    /// Tanks don't run into buildings: the bubble carries them over. This is the
    /// height it asks for, for the building most in the way.
    fn hop(&self, i: usize) -> Option<f32> {
        let u = &self.units[i];
        let pace = u.vel.length();
        self.units.iter().filter(|b| b.class != Class::Vehicle).filter_map(|b| {
            // Not over the base it has just left.
            if u.base.as_ref() == Some(&b.name) && b.gap(u.pos) < 40.0 { return None; }
            let (lo, hi) = b.bounds()?;
            let tall = hi.y - lo.y.max(0.0);
            let to = vec3(b.pos.x - u.pos.x, 0.0, b.pos.z - u.pos.z);
            let gap = to.length() - b.radius - u.radius;
            if gap > (pace + 0.4 * u.speed) * tall / 23.4 + 1.8 * pace { return None; }
            // Speeds are in units a tick here, as the original counts them.
            let closing = (u.vel.dot(to.normalize_or_zero())).max(0.25 * flat(u.vel)) * 6.4;
            let reach = closing * tall / 150.0;
            let part = if gap <= 0.0 { 1.0 } else { (reach - gap) / reach.max(1e-3) };
            (part > 0.0).then_some(b.pos.y + tall * part)
        }).reduce(f32::max)
    }

    /// Bunkers fire together, every three seconds, at the nearest thing they see.
    fn man_bunker(&mut self, i: usize, ev: &mut Vec<Event>) {
        if self.rules.turrets_off && self.units[i].team != self.units[0].team { return; }
        let u = &self.units[i];
        let muzzle = u.centre();
        let foe = self.units.iter().filter(|f| f.class == Class::Vehicle && f.alive() && f.team != u.team).filter(|f| {
            flat(f.pos - u.pos) < 960.0 && (!f.stealthy() || f.pos.distance(muzzle) < 960.0 / f.stealth)
        }).min_by(|a, b| a.pos.distance_squared(muzzle).total_cmp(&b.pos.distance_squared(muzzle)));
        let Some(f) = foe else { return };
        // It guesses how far the target will have moved, and is up to half out.
        let volley = self.tick / (30 * TICK);
        let guess = { let mut x = (volley as u32).wrapping_mul(0x9E37_79B9) ^ u.id.wrapping_mul(0x85EB_CA6B) ^ 0x5bd1; chance(&mut x) * 2.0 - 1.0 };
        let time = f.centre().distance(muzzle) / kit::BUNKER.top;
        let to = f.centre() + f.vel * time * (1.0 + 0.5 * guess) - muzzle;
        let bearing = -(right(u.yaw).dot(to)).atan2(forward(u.yaw, 0.0).dot(to));
        let want = vec2(-bearing, (to.y / to.length().max(1.0)).asin().clamp(-0.873, 0.873));
        let turn = 0.436 * DT;
        let mut off = want - u.barrel;
        off.x = (off.x + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        let ready = off.x.abs() + off.y.abs() < 0.14 && flat(to) > 11.0 && self.tick.is_multiple_of(30 * TICK) && self.open(muzzle, f.centre());
        self.units[i].barrel += off.clamp(Vec2::splat(-turn), Vec2::splat(turn));
        if ready { self.fire(i, None, ev); }
    }

    /// Lets tanks out of their bases, one to a door.
    fn run_doors(&mut self) {
        for k in 0..self.doors.len() {
            let d = &self.doors[k];
            let Some(b) = self.units.iter().find(|u| u.id == d.base) else { continue };
            if !b.stands(d.section) { continue; }
            let (inside, outside) = (b.to_world(d.inside), b.to_world(d.outside));
            let out = (vec3(outside.x - inside.x, 0.0, outside.z - inside.z)).normalize_or(forward(b.yaw, 0.0));
            let (name, team) = (b.name.clone(), b.team);
            let d = &mut self.doors[k];
            match d.user {
                // The queue is looked at every 1.6 seconds.
                None => d.user = self.parked.iter().find(|u| u.team == team && u.base.as_ref() == Some(&name)).map(|u| u.id).filter(|_| self.tick.is_multiple_of(16 * TICK)),
                Some(_) if d.closing => { d.open -= DT / 2.5; if d.open <= 0.0 { (d.open, d.closing, d.user) = (0.0, false, None); } }
                Some(id) if d.open < 1.0 => {
                    d.open += DT / 2.5;
                    if d.open >= 1.0 && let Some(i) = self.parked.iter().position(|u| u.id == id) {
                        // It runs straight out for 1.4 seconds before it can be steered.
                        let mut u = self.parked.remove(i);
                        (u.pos, u.yaw, u.vel, u.leaving) = (inside, (-out.x).atan2(-out.z), out * 31.25, 1.4);
                        self.units.push(u);
                        self.muster();
                    }
                }
                Some(id) => d.closing = self.units.iter().find(|u| u.id == id).is_none_or(|u| u.leaving <= 0.0),
            }
            // Someone else may have gone out meanwhile.
            let d = &mut self.doors[k];
            if d.open == 0.0 && !d.closing && let Some(id) = d.user && !self.parked.iter().any(|u| u.id == id) { d.user = None; }
        }
        // No two doors for one tank.
        let mut taken = HashSet::new();
        for d in &mut self.doors { if let Some(id) = d.user && !taken.insert(id) { d.user = None; } }
    }

    /// Buildings and tanks that a side renews.
    fn rebuild(&mut self, ev: &mut Vec<Event>) {
        let now = self.time;
        let down = |w: &Self| w.units.iter().chain(&w.wrecks).filter(|u| u.class != Class::Vehicle).flat_map(|u| u.sections.iter().enumerate().filter(|p| p.1.down).map(|p| (u.id, p.0))).collect::<Vec<_>>();
        let was = down(self);
        let after = |f: &crate::assets::scenario::Federation| f.regen_buildings;
        let mut back = vec![];
        for (i, u) in self.wrecks.iter_mut().enumerate().filter(|(_, u)| u.class != Class::Vehicle && !u.target) {
            let Some(t) = after(&self.mission.federations[u.team as usize % 3]) else { continue };
            for p in u.sections.iter_mut().filter(|p| p.down && now - p.since > t.max(1.5)) { *p = Part::default(); }
            if u.sections.iter().any(|p| !p.down) { u.dead = false; back.push(i); }
        }
        for i in back.into_iter().rev() { let u = self.wrecks.remove(i); self.units.push(u); }
        for u in self.units.iter_mut().filter(|u| u.class != Class::Vehicle && !u.target) {
            let Some(t) = after(&self.mission.federations[u.team as usize % 3]) else { continue };
            for p in u.sections.iter_mut().filter(|p| p.down && now - p.since > t.max(1.5)) { *p = Part::default(); }
        }
        let still = down(self);
        for (id, i) in was.into_iter().filter(|x| !still.contains(x)) {
            let Some(u) = self.unit(id) else { continue };
            let Some((lo, hi)) = u.boxes.iter().filter(|b| b.section == i).map(|b| (b.low, b.high)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { continue };
            let (mut pos, size) = (u.to_world((lo + hi) / 2.0), (hi - lo).max_element() * 1.9);
            pos.y = self.terrain.height(pos.x, pos.z) + 0.2 * size;
            self.blasts.push(Blast { pos, age: 0.0, size, kind: BlastKind::Regen });
            ev.push(Event::Sound("Teleport", pos));
        }
    }

    fn clear_up(&mut self, ev: &mut Vec<Event>) {
        // Those told to land leave the field once they reach a base.
        for i in (1..self.units.len()).rev() {
            if self.landed(&self.units[i]) { let u = self.units.remove(i); self.away.push(u); }
        }
        let mine = self.units[0].team;
        for i in (0..self.units.len()).rev() {
            if self.units[i].alive() || (i == 0 && self.fallen.is_some()) { continue; }
            let u = self.units[i].clone();
            if u.class == Class::Vehicle {
                self.blasts.push(Blast { pos: u.pos, age: 0.0, size: u.radius * 2.6, kind: BlastKind::Fire });
                ev.push(Event::Sound(if i == 0 { "ExplPlayersTank4" } else { "ExplEnemyTank3" }, u.pos));
            }
            if i == 0 { self.fallen = Some(self.time); continue; } // it stays, for the camera
            if u.team != mine { ev.push(Event::Killed(u.kind.clone())); } else if u.wingman { ev.push(Event::Notice(format!("{} was killed", if u.callsign.is_empty() { "Wingman" } else { &u.callsign }))); }
            self.units.remove(i);
            self.orders.remove(&u.id);
            // A lost tank comes back out of one of its side's bases.
            if u.tank() && !u.wingman && self.mission.federations[u.team as usize % 3].regen_tanks {
                let bases: Vec<String> = self.units.iter().filter(|b| b.team == u.team && self.doors.iter().any(|d| d.base == b.id && b.stands(d.section))).map(|b| b.name.clone()).collect();
                if !bases.is_empty() {
                    let n = (self.random() * bases.len() as f32) as usize % bases.len();
                    let mut n = Unit { base: Some(bases[n].clone()), hurt_by: None, vel: Vec3::ZERO, ..u.clone() };
                    n.mend();
                    n.id = 10_000 + self.tick as u32 + i as u32;
                    self.parked.push(n);
                }
            }
            self.wrecks.push(u);
        }
    }

    /// Vehicles knock each other back, without harm, and lose thrust for a moment.
    fn bump(&mut self, ev: &mut Vec<Event>) {
        for i in 0..self.units.len() { for j in i + 1..self.units.len() {
            let (a, b) = (&self.units[i], &self.units[j]);
            if a.class != Class::Vehicle || b.class != Class::Vehicle || a.pos.distance(b.pos) > a.radius + b.radius { continue; }
            let corner = |u: &Unit, o: &Unit| { let (lo, hi) = u.bounds().unwrap_or((Vec3::splat(-6.0), Vec3::splat(6.0))); (0..8).any(|c| o.gap(u.to_world(vec3(if c & 1 == 0 { lo.x } else { hi.x }, if c & 2 == 0 { lo.y } else { hi.y }, if c & 4 == 0 { lo.z } else { hi.z }))) < 0.0) };
            if !(corner(a, b) || corner(b, a) || a.gap(b.centre()) < 0.0) { continue; }
            let n = (vec3(b.pos.x - a.pos.x, 0.0, b.pos.z - a.pos.z)).normalize_or(Vec3::X);
            let push = ((a.vel - b.vel).dot(n) * 1.3).max(4.7);
            if a.stall <= 0.0 { ev.push(Event::Crash((push / 122.0).min(1.0), if i == 0 { a.pos } else { (a.pos + b.pos) / 2.0 })); }
            for (k, sign) in [(i, -1.0), (j, 1.0)] {
                let u = &mut self.units[k];
                if u.stall > 1.0 { u.pos += n * sign * 2.0 * DT; continue; }
                u.vel += n * sign * push;
                (u.vel.y, u.stall) = (0.0, 1.1);
            }
        } }
    }

    /// How much more or less harm the difficulty setting makes a hit do.
    fn harm(&self, team: u8, close: bool, u: &Unit) -> f32 {
        let mine = self.units[0].team;
        let row = |a: bool| HARM[!a as usize][self.difficulty];
        if team == u.team { 1.0 } else if u.team == mine { row(u.id == 0 || u.wingman) } else if team == mine { 1.0 / row(close) } else { 1.0 }
    }
    /// Whether a unit counts as the player's own, for `harm`.
    fn close(&self, id: u32, team: u8) -> bool { id == 0 || self.unit(id).is_some_and(|u| u.wingman || (u.class == Class::Turret && team == self.units[0].team)) }

    fn hurt(&mut self, k: usize, faces: &[Face], amount: f32, owner: u32, jolt: f32, ev: &mut Vec<Event>) {
        if amount <= 0.0 || (self.outcome == Outcome::Won) { return; }
        let (luck, now) = (self.random(), self.time);
        let u = &mut self.units[k];
        let news = u.damage(faces, amount, luck);
        u.hurt_by = Some((owner, now));
        if k == 0 { ev.push(Event::Hurt(amount * 2.0, jolt)); ev.extend(news.into_iter().map(Event::Alert)); }
    }
    /// Damage to one section of a building, and what falls with it.
    fn hurt_building(&mut self, k: usize, section: usize, amount: f32, owner: u32, ev: &mut Vec<Event>) {
        let (now, mine) = (self.time, self.units[0].team);
        let u = &mut self.units[k];
        let (sections, total, share) = building(&u.kind);
        let n = u.sections.len();
        let Some(p) = u.sections.get_mut(section).filter(|p| !p.down) else { return };
        p.damage += amount;
        u.hurt_by = Some((owner, now));
        if p.damage * n as f32 <= total { return; }
        let mut fallen = vec![section];
        (u.sections[section].down, u.sections[section].since) = (true, now);
        let dead = u.sections.iter().filter(|p| p.down).count();
        let doors = sections.iter().any(|s| s.doors > 0);
        let shut = doors && !sections.iter().zip(&u.sections).any(|(s, p)| s.doors > 0 && !p.down);
        if shut || dead as f32 * share >= 0.993 || dead == n {
            for i in 0..n { if !u.sections[i].down { (u.sections[i].down, u.sections[i].since) = (true, now); fallen.push(i); } }
        }
        u.dead = u.sections.iter().all(|p| p.down);
        let (name, team, standing) = (u.name.clone(), u.team, n - dead + 1);
        for i in fallen {
            let u = &self.units[k];
            let near = u.boxes.iter().filter(|b| b.section == i).map(|b| (b.low, b.high)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            let size = near.map_or(u.radius, |(lo, hi)| (hi - lo).max_element()) * 1.9;
            let mut at = near.map_or(u.pos, |(lo, hi)| u.to_world((lo + hi) / 2.0));
            at.y = self.terrain.height(at.x, at.z) + 0.2 * size;
            self.blasts.push(Blast { pos: at, age: 0.0, size, kind: BlastKind::Building });
            ev.push(Event::Sound("ExplBuilding1", at));
        }
        // Whatever is parked there may be lost with it.
        if doors {
            for i in (0..self.parked.len()).rev() {
                if self.parked[i].base.as_ref() == Some(&name) && self.parked[i].team == team && (self.units[k].dead || i % standing == 0) {
                    let mut u = self.parked.remove(i);
                    u.dead = true;
                    if u.team != mine { ev.push(Event::Killed(u.kind.clone())); }
                    self.wrecks.push(u);
                }
            }
        }
    }

    fn move_shots(&mut self, ev: &mut Vec<Event>) {
        for mut s in std::mem::take(&mut self.shots) {
            let was = s.pos;
            let before = s.age;
            s.age += DT;
            // It was settled what this meets, so it's drawn to end up there.
            if let Some(m) = s.mark && let Some(t) = self.unit(m.id) && (m.follow || s.strikes) {
                let end = if m.follow { t.centre() } else { t.pos + m.at };
                s.stray = end - s.place(s.length);
            }
            let p = s.at(s.flown(s.age.min(s.life)));
            s.pos = p;
            if p != was { s.vel = (p - was) / DT; }
            // Plasma scorches whatever it passes, twice a second.
            if s.weapon == PLASMA && (s.age * 2.0) as u32 != (before * 2.0) as u32 && s.age < s.life {
                for k in 0..self.units.len() {
                    let u = &self.units[k];
                    if u.id == s.owner || Some(u.id) == s.mark.map(|m| m.id) || u.class != Class::Vehicle || u.dead { continue; }
                    let f = 1.0 - u.centre().distance(s.pos) / (u.radius + 28.1);
                    if f > 0.0 { let (faces, amount) = (u.faces(s.pos, true), self.strength(&s, u) * f); self.hurt(k, &faces, amount.floor(), s.owner, 0.0, ev); }
                }
            }
            if s.age < s.life { self.shots.push(s); continue; }
            let hit = s.mark.and_then(|m| self.units.iter().position(|u| u.id == m.id && u.alive()));
            if let Some(k) = hit {
                let u = &self.units[k];
                let amount = self.strength(&s, u);
                let two = matches!(s.weapon, MISSILE | PLASMA);
                if u.class == Class::Vehicle {
                    // A missile that guessed wrong still hurts a little.
                    let miss = if s.weapon == MISSILE { (2.0 - s.pos.distance(u.centre()) / (1.2 * u.radius)).clamp(0.15, 1.0) } else { 1.0 };
                    let faces = u.faces(s.pos, two);
                    self.hurt(k, &faces, (amount * miss).floor(), s.owner, match s.weapon { MISSILE => 1.8, PLASMA => 0.0, _ => 0.5 }, ev);
                } else {
                    // Rail guns and rockets go straight through anything unarmoured.
                    let section = u.nearest_part(s.pos).1;
                    let (id, team) = (s.owner, u.team);
                    let k2 = match s.weapon { RAIL | ROCKETS => 0.2, MISSILE => 0.3 + 1.4 * self.random(), _ => 1.0 };
                    if s.team != team { self.shown.insert(id, (team, self.time + 6.0)); }
                    self.hurt_building(k, section, (amount * k2).floor(), id, ev);
                }
            }
            let low = s.pos.y - self.terrain.height(s.pos.x, s.pos.z) < 7.8;
            let aimed = s.arc.is_some();
            let (look, sound) = match s.weapon {
                PLASMA => continue,
                MISSILE if hit.is_some() || aimed => (Some(BlastKind::Fire), "ExplMissTarget"),
                MISSILE if low => (Some(BlastKind::Ground), "ExplMissGround2"),
                MISSILE => (Some(BlastKind::Fire), "ExplMissAir"),
                _ if hit.is_some() => (None, "ExplHitTarget"),
                _ if low => (None, "ExplHitGround"),
                _ => continue,
            };
            if let Some(kind) = look { self.blasts.push(Blast { pos: s.pos, age: 0.0, size: 23.4, kind }); }
            ev.push(Event::Sound(sound, s.pos));
        }
    }
    /// What a shot does to a unit, before armour.
    fn strength(&self, s: &Shot, u: &Unit) -> f32 {
        // Plasma fades over the second half of its range.
        let fade = if s.weapon == PLASMA { let x = s.age / s.gun.time(s.gun.range, s.fastest); 0.5 + 0.5 * (2.0 * (1.0 - x)).clamp(0.0, 1.0) } else { 1.0 };
        let from_building = self.unit(s.owner).is_some_and(|o| o.class != Class::Vehicle);
        (s.gun.damage * fade * if s.twin { 2.0 } else { 1.0 } * if from_building { 1.5 } else { 1.0 } * self.harm(s.team, self.close(s.owner, s.team), u)).floor()
    }

    fn run_mines(&mut self, ev: &mut Vec<Event>) {
        for mut m in std::mem::take(&mut self.mines) {
            m.age += DT;
            m.pos.y = (m.fall - 30.7 * m.age * m.age).max(self.terrain.height(m.pos.x, m.pos.z) + 0.5);
            let hit = self.units.iter().position(|t| t.team != m.team && t.class == Class::Vehicle && t.alive() && t.centre().distance(m.pos) < t.radius + 34.3);
            if hit.is_none() && m.age < 30.0 { self.mines.push(m); continue; }
            self.blasts.push(Blast { pos: m.pos, age: 0.0, size: 12.5, kind: BlastKind::Ground });
            ev.push(Event::Sound("ExplMine", m.pos));
            if let Some(k) = hit {
                let amount = (m.damage * self.harm(m.team, self.close(m.owner, m.team), &self.units[k])).floor();
                self.hurt(k, &[Face::Front, Face::Right, Face::Back, Face::Left], amount, m.owner, 1.8, ev);
            }
        }
    }

    fn run_strikes(&mut self, ev: &mut Vec<Event>) {
        for mut s in std::mem::take(&mut self.strikes) {
            // A countdown is heard at the target for the last seconds.
            if s.eta > 3.71 && s.eta - DT <= 3.71 && s.caught.is_none() { ev.push(Event::Sound("WeapLaserCount2", s.pos)); }
            s.eta -= DT;
            if s.wait > 0.0 { s.wait -= DT; self.strikes.push(s); continue; }
            // It goes where the laser points, if that stays near the first mark.
            if self.tick.is_multiple_of(8 * TICK) {
                let laser = self.units.iter().position(|u| u.id == s.owner && u.alive() && u.gun().is_some_and(|g| g.kind == DESIGNATOR && g.barrels > 0)).and_then(|i| self.spot(i)).filter(|p| p.distance(s.first) < 560.0);
                s.pos = match laser { Some(p) => s.pos + (p - s.pos).clamp_length_max(37.5), None => s.pos + vec3(37.5, 0.0, 37.5) };
                if laser.is_none() { s.pos.y = self.terrain.height(s.pos.x, s.pos.z); }
            }
            let done = (1.0 - s.eta / s.total).clamp(0.0, 1.0);
            let climb = |f: f32| f * f * (3.0 - 2.0 * f);
            let (near, far) = ((done / 0.25).min(1.0), ((1.0 - done) / 0.25).min(1.0));
            s.at = s.from.lerp(s.pos, done);
            s.at.y = if done < 0.5 { s.from.y + (s.high - s.from.y) * climb(near) } else { s.pos.y + (s.high - s.pos.y) * climb(far) };
            if s.caught.is_some_and(|c| done >= c) {
                self.blasts.push(Blast { pos: s.at, age: 0.0, size: 46.9, kind: BlastKind::Fire });
                ev.push(Event::Sound("ExplMissAir", s.at));
                if s.owner == 0 { ev.push(Event::Message("Missile destroyed by enemy satellite".into(), "IngameMissileDestroyed.wav".into())); }
                continue;
            }
            if s.eta > 0.0 { self.strikes.push(s); continue; }
            // Nothing within 80 metres survives, whoever it belongs to.
            self.blasts.push(Blast { pos: s.pos, age: 0.0, size: 80.0, kind: BlastKind::Building });
            for (x, z) in [(-53.3, -53.3), (53.3, -53.3), (-53.3, 53.3), (53.3, 53.3)] {
                let (x, z) = (s.pos.x + x, s.pos.z + z);
                let age = -0.25 * self.random();
                self.blasts.push(Blast { pos: vec3(x, self.terrain.height(x, z), z), age, size: 64.0, kind: BlastKind::Building });
            }
            ev.push(Event::Sound("ExplSSImpact", s.pos));
            for k in 0..self.units.len() {
                if self.units[k].dead || self.units[k].gap(s.pos) > 80.0 { continue; }
                if self.units[k].class == Class::Vehicle { self.hurt(k, &[Face::Front, Face::Right, Face::Back, Face::Left], 1e6, s.owner, 1.8, ev); self.units[k].dead = true; continue; }
                for n in 0..self.units[k].sections.len() {
                    let u = &self.units[k];
                    let p = u.to_local(s.pos);
                    let near = u.boxes.is_empty() || u.boxes.iter().any(|b| b.section == n && (b.low - p).max(p - b.high).max(Vec3::ZERO).length() < 80.0);
                    if near { self.hurt_building(k, n, 1e6, s.owner, ev); }
                }
            }
        }
        // Wingmen sent somewhere stand watch once they arrive.
        let done: Vec<(u32, Order)> = self.orders.iter().filter_map(|(id, o)| match (o, self.unit(*id)) {
            (Order::FlyTo(p), Some(u)) if flat(*p - u.pos) < 96.0 => Some((*id, Order::Sentry(*p))),
            _ => None,
        }).collect();
        self.orders.extend(done);
        let gone: Vec<u32> = self.orders.iter().filter(|(_, o)| matches!(o, Order::Attack(t) if self.unit(*t).is_none())).map(|(id, _)| *id).collect();
        for id in gone { self.orders.remove(&id); }
    }
}

/// A random number from 0 to 1.
fn chance(seed: &mut u32) -> f32 { *seed ^= *seed << 13; *seed ^= *seed >> 17; *seed ^= *seed << 5; (*seed >> 8) as f32 / (1 << 24) as f32 }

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
    const FIRE: Intent = Intent { drive: Vec2::ZERO, aim_rate: Vec2::ZERO, aim_delta: Vec2::ZERO, lift: 0.0, fire: true, precise: false, keys: false, weapon_step: 0, pick: None, next_target: false };
    const HULL: Solid = Solid { section: 0, low: vec3(-6.0, -2.4, -11.0), high: vec3(6.0, 3.0, 9.0) };

    #[test]
    fn plates_take_hits_before_what_is_inside() {
        let mut u = world("").units.remove(0); // faces north, -z
        let at = u.centre();
        assert_eq!(u.faces(at + vec3(1.0, 0.0, -5.0), false), [Face::Front]);
        assert_eq!(u.faces(at + vec3(5.0, 0.0, 1.0), false), [Face::Right]);
        assert_eq!(u.faces(at + vec3(-5.0, 0.0, 4.0), true), [Face::Back, Face::Left]);
        // The front counts double.
        let plate = u.plate;
        assert!(u.damage(&[Face::Front], plate, 0.0).is_empty() && u.armour == [plate / 2.0, plate, plate, plate]);
        assert_eq!(u.damage(&[Face::Front], plate, 0.0), ["Front armor plate depleted"]);
        assert_eq!((u.armour[0], u.gear), (0.0, u.fitted));
        // Then every 30 points break something: here the first on the list.
        let had = u.gear[0];
        u.damage(&[Face::Front], 2.0 * BREAK, 0.0);
        assert_eq!(u.gear[0], had - 1);
        for _ in 0..40 { u.damage(&[Face::Front], 2.0 * BREAK, 0.5); }
        assert!(!u.alive());
    }
    #[test]
    fn reaches_the_manuals_top_speed_close_to_the_ground() {
        let mut w = world("");
        (w.units[0].pos.z, w.units[0].boxes) = (1500.0, vec![HULL]);
        run(&mut w, 4.0, Intent::default());
        let rest = w.player().pos.y + w.player().belly();
        assert!((rest - 6.25).abs() < 0.5, "{rest}");
        run(&mut w, 8.0, Intent { drive: vec2(0.0, 1.0), ..Default::default() });
        let p = w.player();
        assert!((p.vel.length() / p.speed - 1.0).abs() < 0.03, "{} of {}", p.vel.length(), p.speed);
        assert!(p.pos.y + p.belly() < 1.5, "{}", p.pos.y + p.belly());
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
        assert_eq!(w.units.len(), 2);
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
        // Its plates would only just hold.
        w.units[1].armour = [0.0; 4];
        assert!(run(&mut w, 1.5, Intent::default()).contains(&Event::Killed("Jeep".into())));
        w.units[0].slot = 2;
        w.units[0].since_shot = 60.0;
        w.units[0].pitch = -0.2;
        run(&mut w, 0.1, FIRE);
        assert_eq!(w.strikes.len(), 1);
        run(&mut w, 30.0, Intent::default());
        assert!(w.strikes.is_empty());
    }
    #[test]
    fn missiles_run_out_and_the_rail_gun_recharges() {
        let mut w = world("");
        w.units[0].slot = 1;
        w.units[0].ammo[1] = 1;
        run(&mut w, 5.0, FIRE);
        assert_eq!(w.player().rounds(1), 0.0);
        // The next best gun takes over by itself.
        assert_eq!(w.player().slot, 0);
        run(&mut w, 1.0, Intent::default());
        w.step(&FIRE);
        assert!(w.player().rounds(0) < 5.0 && w.player().energy < w.player().capacity());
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
