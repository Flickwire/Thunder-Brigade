//! Fixed-step game simulation: no rendering, no device input, deterministic.
use crate::{assets::scenario::{Condition, Scenario, Unit as Spawn}, input::Intent, terrain::Terrain};
use glam::{Vec2, Vec3, vec2, vec3};
use std::collections::HashSet;

pub const DT: f32 = 1.0 / 120.0;
const RIDE: f32 = 6.0;
const DRAG: f32 = 0.9;
/// A full battery, and a whole armour plate.
pub const ENERGY: f32 = 150.0;
pub const PLATE: f32 = 70.0;

pub struct Weapon {
    pub name: &'static str,
    pub damage: f32,
    pub speed: f32,
    pub life: f32,
    pub cooldown: f32,
    pub splash: f32,
    pub homing: f32,
    /// Effect on unarmoured buildings, following the manual's descriptions.
    pub vs_building: f32,
    /// Rounds carried; 0 means it runs on energy instead.
    pub ammo: u32,
    pub energy: f32,
}

// Roles follow the manual; the numbers are placeholder tuning.
pub const WEAPONS: [Weapon; 4] = [
    Weapon { name: "Hyper-Velocity Rockets", damage: 14.0, speed: 420.0, life: 2.0, cooldown: 0.22, splash: 3.0, homing: 0.0, vs_building: 0.2, ammo: 150, energy: 0.0 },
    Weapon { name: "Rail Gun", damage: 24.0, speed: 900.0, life: 1.2, cooldown: 0.6, splash: 0.0, homing: 0.0, vs_building: 0.2, ammo: 0, energy: 9.0 },
    Weapon { name: "Missiles", damage: 60.0, speed: 260.0, life: 6.0, cooldown: 1.8, splash: 16.0, homing: 1.9, vs_building: 3.0, ammo: 20, energy: 0.0 },
    Weapon { name: "Plasma Cannon", damage: 150.0, speed: 300.0, life: 0.5, cooldown: 1.6, splash: 20.0, homing: 0.0, vs_building: 6.0, ammo: 0, energy: 45.0 },
];

/// Top speed in km/h and weapons (indices above), from the printed manual.
fn tank_stats(kind: &str) -> (f32, &'static [usize]) {
    match kind {
        "UTS1" => (498.0, &[0, 2]), "UTS1+" => (431.0, &[0, 2]), "UTS2" => (476.0, &[1, 2]),
        "MTS" => (426.0, &[0, 2]), "TTS" => (622.0, &[0, 2]), "TTS+" => (426.0, &[0, 2]),
        "UTB" => (431.0, &[1, 2]), "UTB+" => (370.0, &[1, 2]), "MTB" => (426.0, &[1, 2]),
        "TTB1" => (364.0, &[1, 2]), "TTB2" => (459.0, &[1, 2]),
        "UTH" => (291.0, &[1, 2]), "MTH1" => (347.0, &[1, 2]), "MTH1+" => (342.0, &[1, 2]),
        "MTH2" => (392.0, &[0, 2, 3]), "TTH" => (353.0, &[1, 2]), "TTH+" => (330.0, &[1, 2]),
        "UTD" => (179.0, &[0, 3]), "MTD" => (235.0, &[0, 2, 3]), "TTD" => (218.0, &[2, 3]),
        _ => (150.0, &[]), // civilian vehicles are unarmed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face { Front, Back, Left, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class { Vehicle, Turret, Building }

#[derive(Clone, Debug)]
pub struct Unit {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub team: u8,
    pub class: Class,
    pub target: bool,
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub radius: f32,
    pub armour: [f32; 4],
    pub core: f32,
    pub full: f32,
    pub top_speed: f32,
    pub weapons: &'static [usize],
    pub slot: usize,
    pub cooldown: f32,
    pub ammo: [u32; 4],
    pub energy: f32,
}

pub fn forward(yaw: f32, pitch: f32) -> Vec3 { vec3(-yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()) }
pub fn right(yaw: f32) -> Vec3 { vec3(yaw.cos(), 0.0, -yaw.sin()) }
/// Game units (x east, y north) to engine metres (x east, z south).
pub fn to_engine(p: Vec2) -> Vec2 { vec2(p.x, -p.y) / 64.0 }

impl Unit {
    fn spawn(id: u32, s: &Spawn, t: &Terrain) -> Self {
        let class = match (s.building, s.kind.ends_with("Turret")) { (false, _) => Class::Vehicle, (_, true) => Class::Turret, _ => Class::Building };
        let p = to_engine(s.pos);
        let ground = t.height(p.x, p.y);
        let (kmh, weapons) = if class == Class::Vehicle { tank_stats(&s.kind) } else if class == Class::Turret { (0.0, &[1][..]) } else { (0.0, &[][..]) };
        let (radius, plate, core) = match class {
            Class::Vehicle if weapons.is_empty() => (9.0, 0.0, 30.0),
            Class::Vehicle => (9.0, PLATE, 60.0),
            Class::Turret => (15.0, 0.0, 120.0),
            Class::Building => (34.0, 0.0, 320.0),
        };
        Unit {
            id, name: s.name.clone(), kind: s.kind.clone(), team: s.team, class, target: s.target,
            pos: vec3(p.x, ground + if class == Class::Vehicle { RIDE } else { 0.0 }, p.y), vel: Vec3::ZERO,
            yaw: -s.dir.to_radians(), pitch: 0.0, radius, armour: [plate; 4], core, full: core,
            top_speed: kmh / 3.6, weapons, slot: 0, cooldown: 0.0,
            ammo: std::array::from_fn(|i| weapons.get(i).map_or(0, |&w| WEAPONS[w].ammo)), energy: ENERGY,
        }
    }
    /// Where shots should aim, and the centre of the hit sphere.
    pub fn centre(&self) -> Vec3 {
        self.pos + Vec3::Y * match self.class { Class::Vehicle => 1.0, Class::Turret => 14.0, Class::Building => 16.0 }
    }
    pub fn weapon(&self) -> Option<&'static Weapon> { self.weapons.get(self.slot).map(|&w| &WEAPONS[w]) }
    /// What the HUD shows for a slot: rounds left, or recharge out of 100.
    pub fn rounds(&self, slot: usize) -> f32 {
        let Some(w) = self.weapons.get(slot).map(|&w| &WEAPONS[w]) else { return 0.0 };
        if w.ammo > 0 { return self.ammo[slot] as f32; }
        if slot == self.slot { 100.0 * (1.0 - self.cooldown / w.cooldown).clamp(0.0, 1.0) } else { 100.0 }
    }
    /// The power plant refills the battery; repairs draw on it. The manual
    /// says Halon armour doesn't regenerate.
    fn recharge(&mut self) {
        self.energy = (self.energy + 14.0 * DT).min(ENERGY);
        if self.class != Class::Vehicle || self.weapons.is_empty() || self.kind.starts_with('M') { return; }
        for p in &mut self.armour {
            if *p < PLATE && self.energy > ENERGY * 0.4 { *p = (*p + 1.6 * DT).min(PLATE); self.energy -= 2.0 * DT; }
        }
    }
    pub fn alive(&self) -> bool { self.core > 0.0 }
    /// Which plate is hit by something travelling along `dir`.
    pub fn face(&self, dir: Vec3) -> Face {
        let (f, r) = (-dir.dot(forward(self.yaw, 0.0)), -dir.dot(right(self.yaw)));
        if f.abs() >= r.abs() { if f >= 0.0 { Face::Front } else { Face::Back } } else if r >= 0.0 { Face::Right } else { Face::Left }
    }
    /// A plate soaks damage until spent; the remainder reaches the core.
    pub fn damage(&mut self, dir: Vec3, amount: f32) {
        let plate = &mut self.armour[self.face(dir) as usize];
        let soaked = amount.min(*plate);
        *plate -= soaked;
        self.core -= amount - soaked;
    }
    fn drive(&mut self, i: &Intent, t: &Terrain) {
        self.cooldown = (self.cooldown - DT).max(0.0);
        self.recharge();
        let slow = if i.precise { 0.35 } else { 1.0 };
        self.yaw -= i.aim_rate.x * 1.9 * slow * DT + i.aim_delta.x;
        self.pitch = (self.pitch + i.aim_rate.y * 1.3 * slow * DT + i.aim_delta.y).clamp(-0.8, 0.8);
        if self.class != Class::Vehicle { return; }
        let push = self.top_speed * DRAG;
        self.vel += (forward(self.yaw, 0.0) * i.drive.y + right(self.yaw) * i.drive.x * 0.7) * push * DT;
        // Look ahead so fast tanks rise over ridges instead of ramming them.
        let ground = [0.0, 0.2, 0.45].map(|s| { let p = self.pos + self.vel * s; t.height(p.x, p.z) }).into_iter().fold(f32::MIN, f32::max);
        let above = self.pos.y - ground;
        if i.lift != 0.0 {
            let room = if i.lift > 0.0 { ((160.0 - above) / 60.0).clamp(0.0, 1.0) } else { 1.0 };
            self.vel.y += i.lift * 70.0 * room * DT;
        } else {
            let want = RIDE - above;
            self.vel.y += if want > 0.0 { (want * 22.0).min(420.0) } else { (want * 2.0).max(-26.0) } * DT;
        }
        self.vel.x *= 1.0 - DRAG * DT;
        self.vel.z *= 1.0 - DRAG * DT;
        self.vel.y *= 1.0 - 3.0 * DT;
        self.pos += self.vel * DT;
        let floor = t.height(self.pos.x, self.pos.z) + 3.0;
        if self.pos.y < floor { self.pos.y = floor; self.vel.y = self.vel.y.max(0.0); }
        if t.clamp(&mut self.pos) { self.vel.x = 0.0; self.vel.z = 0.0; }
    }
}

pub struct Shot { pub pos: Vec3, pub vel: Vec3, pub team: u8, pub weapon: usize, pub life: f32, pub target: Option<u32> }
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlastKind { Hit, Ground, Wreck }
pub struct Blast { pub pos: Vec3, pub age: f32, pub size: f32, pub kind: BlastKind }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome { Playing, Won, Lost }
#[derive(Clone, Debug, PartialEq)]
pub enum Event { PlayerFired(usize), Selected(&'static str), PlayerHit(f32), Killed(String), Message(String), Ended(Outcome) }

pub struct World {
    pub terrain: Terrain,
    /// Index 0 is always the player.
    pub units: Vec<Unit>,
    pub wrecks: Vec<Unit>,
    pub shots: Vec<Shot>,
    pub blasts: Vec<Blast>,
    pub target: Option<u32>,
    pub waypoint: Option<Vec3>,
    pub outcome: Outcome,
    pub time: f32,
    mission: Scenario,
    fired: HashSet<String>,
    tick: u64,
}

fn matches(pattern: &str, name: &str) -> bool {
    pattern.strip_suffix('*').map_or(pattern == name, |p| name.starts_with(p))
}

impl World {
    pub fn new(terrain: Terrain, mission: Scenario) -> Self {
        let units = std::iter::once(&mission.player).chain(&mission.units).enumerate().map(|(i, s)| Unit::spawn(i as u32, s, &terrain)).collect();
        World { terrain, units, wrecks: vec![], shots: vec![], blasts: vec![], target: None, waypoint: None, outcome: Outcome::Playing, time: 0.0, mission, fired: HashSet::new(), tick: 0 }
    }
    pub fn player(&self) -> &Unit { &self.units[0] }

    /// `None` when a condition isn't supported yet, so it can't misfire.
    fn check(&self, c: &Condition) -> Option<bool> {
        let name = c.args.first()?;
        let alive = || self.units.iter().filter(|u| u.alive() && matches(name, &u.name)).count();
        let dead = || self.wrecks.iter().filter(|u| matches(name, &u.name)).count();
        match (c.call.as_str(), c.args.len()) {
            ("NotIntact", 1) => Some(alive() == 0 && dead() > 0),
            ("IsIntact", 1) => Some(dead() == 0 && alive() > 0),
            ("IsTrue", 1) => Some(self.fired.contains(name)),
            ("NotTrue", 1) => Some(!self.fired.contains(name)),
            _ => None,
        }
    }

    /// Names of condition forms this mission uses that aren't supported yet.
    pub fn unsupported(&self) -> Vec<String> {
        let mut v: Vec<String> = self.mission.triggers.iter().flat_map(|t| &t.conditions).filter(|c| self.check(c).is_none()).map(|c| format!("{}/{}", c.call, c.args.len())).collect();
        v.sort();
        v.dedup();
        v
    }

    fn run_triggers(&mut self, ev: &mut Vec<Event>) {
        let mut now: Vec<String> = self.mission.triggers.iter()
            .filter(|t| !self.fired.contains(&t.name) && !t.conditions.is_empty() && t.conditions.iter().all(|c| self.check(c) == Some(true)))
            .map(|t| t.name.clone()).collect();
        if !self.fired.contains("Default") { now.push("Default".into()); }
        for name in now {
            self.fired.insert(name.clone());
            for a in self.mission.actions.iter().filter(|a| a.trigger == name) {
                match a.kind.as_str() {
                    "SetWaypoint" => {
                        let unit = self.units.iter().find(|u| u.name == a.param).map(|u| u.pos);
                        let spot = self.mission.locations.iter().find(|l| l.0 == a.param).map(|l| { let p = to_engine(l.1); vec3(p.x, self.terrain.height(p.x, p.y), p.y) });
                        self.waypoint = unit.or(spot).or(self.waypoint);
                    }
                    "Text" => ev.push(Event::Message(a.param.clone())),
                    "Win" | "Defeat" if self.outcome == Outcome::Playing => {
                        self.outcome = if a.kind == "Win" { Outcome::Won } else { Outcome::Lost };
                        if !a.param.is_empty() { ev.push(Event::Message(a.param.clone())); }
                        ev.push(Event::Ended(self.outcome));
                    }
                    _ => {}
                }
            }
        }
        // Scenarios without a win trigger are won by clearing marked targets.
        let scripted = self.mission.actions.iter().any(|a| a.kind == "Win");
        let marked = |u: &&Unit| u.target && u.team != self.units[0].team;
        if !scripted && self.outcome == Outcome::Playing && self.wrecks.iter().any(|u| marked(&u)) && !self.units.iter().any(|u| marked(&u)) {
            self.outcome = Outcome::Won;
            ev.push(Event::Ended(self.outcome));
        }
    }

    fn think(&self, i: usize) -> (Intent, Option<u32>) {
        let u = &self.units[i];
        if u.weapons.is_empty() { return Default::default(); }
        let range = if u.class == Class::Turret { 700.0 } else { 900.0 };
        let foe = self.units.iter().filter(|f| f.team != u.team && f.class != Class::Building)
            .map(|f| (f.pos.distance_squared(u.pos), f)).filter(|f| f.0 < range * range).min_by(|a, b| a.0.total_cmp(&b.0));
        let mut cmd = Intent::default();
        let steer = |to: Vec3| to.dot(right(u.yaw)).atan2(to.dot(forward(u.yaw, 0.0)));
        if let Some((d2, f)) = foe {
            let dist = d2.sqrt().max(1.0);
            let to = f.centre() + f.vel * (dist / 900.0) - u.centre();
            let (err, perr) = (steer(to), (to.y / to.length().max(1.0)).asin() - u.pitch);
            let side = if (self.time * 0.3 + u.id as f32 * 1.7).sin() > 0.0 { 0.6 } else { -0.6 };
            cmd.drive = vec2(side, ((dist - 220.0) / 120.0).clamp(-0.6, 0.8)).clamp_length_max(1.0);
            cmd.aim_rate = vec2((err * 2.2).clamp(-0.55, 0.55), (perr * 3.0).clamp(-0.55, 0.55));
            cmd.fire = err.abs() < 0.04 && perr.abs() < 0.06 && (self.time * 0.8 + u.id as f32).sin() > 0.0;
            return (cmd, Some(f.id));
        }
        if u.name == "Wingmen" {
            let to = self.units[0].pos - u.pos;
            if to.length() > 70.0 {
                cmd.aim_rate.x = (steer(to) * 2.0).clamp(-0.7, 0.7);
                cmd.drive.y = (to.length() / 200.0).min(1.0);
            }
        }
        (cmd, None)
    }

    fn fire(&mut self, i: usize, target: Option<u32>) -> Option<usize> {
        let u = &mut self.units[i];
        let w = u.weapon()?;
        if u.cooldown > 0.0 || u.energy < w.energy || (w.ammo > 0 && u.ammo[u.slot] == 0) { return None; }
        u.energy -= w.energy;
        // Only the player's stock is counted, so long missions stay lively.
        if i == 0 && w.ammo > 0 { u.ammo[u.slot] -= 1; }
        u.cooldown = w.cooldown * if i == 0 { 1.0 } else { 2.2 };
        let index = u.weapons[u.slot];
        let dir = forward(u.yaw, u.pitch);
        let pos = u.centre() + dir * u.radius;
        let (vel, team) = (dir * w.speed + u.vel, u.team);
        self.shots.push(Shot { pos, vel, team, weapon: index, life: w.life, target });
        Some(index)
    }

    fn pick_target(&self, cycle: bool) -> Option<u32> {
        let p = self.player();
        let f = forward(p.yaw, p.pitch);
        let mut v: Vec<(f32, u32)> = self.units.iter().filter(|u| u.team != p.team && u.pos.distance(p.pos) < 3000.0)
            .map(|u| { let d = u.centre() - p.centre(); (1.0 - d.normalize_or_zero().dot(f) + d.length() * 0.0002, u.id) }).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        if cycle && let Some(o) = v.iter().find(|t| Some(t.1) != self.target) { return Some(o.1); }
        v.first().map(|t| t.1)
    }

    pub fn step(&mut self, intent: &Intent) -> Vec<Event> {
        let mut ev = vec![];
        self.time += DT;
        self.tick += 1;
        self.blasts.retain_mut(|b| { b.age += DT; b.age < 1.0 });
        if self.outcome != Outcome::Playing { return ev; }

        let p = &mut self.units[0];
        if intent.weapon_step != 0 && !p.weapons.is_empty() { p.slot = (p.slot as i32 + intent.weapon_step).rem_euclid(p.weapons.len() as i32) as usize; ev.extend(p.weapon().map(|w| Event::Selected(w.name))); }
        let live = self.target.is_some_and(|id| self.units.iter().any(|t| t.id == id));
        if intent.next_target || (!live && self.tick % 30 == 0) { self.target = self.pick_target(intent.next_target); }

        for i in 0..self.units.len() {
            let (cmd, target) = if i == 0 { (*intent, self.target) } else { self.think(i) };
            self.units[i].drive(&cmd, &self.terrain);
            if cmd.fire && let Some(w) = self.fire(i, target) && i == 0 { ev.push(Event::PlayerFired(w)); }
        }
        self.separate();
        self.move_shots(&mut ev);

        let player_team = self.units[0].team;
        let (mut keep, mut i) = (vec![], 0);
        for u in std::mem::take(&mut self.units) {
            if u.alive() || i == 0 { keep.push(u); } else {
                self.blasts.push(Blast { pos: u.centre(), age: 0.0, size: u.radius * 2.8, kind: BlastKind::Wreck });
                if u.team != player_team { ev.push(Event::Killed(u.kind.clone())); }
                self.wrecks.push(u);
            }
            i += 1;
        }
        self.units = keep;
        if !self.units[0].alive() { self.outcome = Outcome::Lost; ev.push(Event::Ended(Outcome::Lost)); }
        else if self.tick % 30 == 1 { self.run_triggers(&mut ev); }
        ev
    }

    fn separate(&mut self) {
        for i in 0..self.units.len() {
            for j in i + 1..self.units.len() {
                let (a, b) = (&self.units[i], &self.units[j]);
                let (ma, mb) = (a.class == Class::Vehicle, b.class == Class::Vehicle);
                if !ma && !mb { continue; }
                let (d, min) = (b.centre() - a.centre(), a.radius + b.radius);
                let l = d.length();
                if l < min && l > 0.001 {
                    let push = d / l * (min - l) * if ma && mb { 0.5 } else { 1.0 };
                    if ma { self.units[i].pos -= push; }
                    if mb { self.units[j].pos += push; }
                }
            }
        }
    }

    fn move_shots(&mut self, ev: &mut Vec<Event>) {
        let mut shots = std::mem::take(&mut self.shots);
        shots.retain_mut(|s| {
            let w = &WEAPONS[s.weapon];
            // Per the manual, missiles don't track buildings.
            if w.homing > 0.0 && let Some(t) = s.target.and_then(|id| self.units.iter().find(|t| t.id == id && t.class == Class::Vehicle)) {
                let speed = s.vel.length();
                s.vel = (s.vel / speed + (t.centre() - s.pos).normalize_or_zero() * w.homing * DT).normalize() * speed;
            }
            let a = s.pos;
            s.pos += s.vel * DT;
            s.life -= DT;
            let seg = s.pos - a;
            // Swept test, so fast shots can't pass through a unit between ticks.
            let hit = self.units.iter().position(|t| {
                let c = t.centre();
                let u = ((c - a).dot(seg) / seg.length_squared()).clamp(0.0, 1.0);
                t.team != s.team && (a + seg * u - c).length() < t.radius
            });
            if hit.is_none() && s.pos.y >= self.terrain.height(s.pos.x, s.pos.z) { return s.life > 0.0; }
            let dir = s.vel.normalize();
            for (k, t) in self.units.iter_mut().enumerate().filter(|(_, t)| t.team != s.team) {
                let d = (t.centre() - s.pos).length() - t.radius;
                let share = if Some(k) == hit { 1.0 } else if d < w.splash { 0.6 * (1.0 - d.max(0.0) / w.splash) } else { continue };
                let dmg = w.damage * share * if t.class == Class::Vehicle { 1.0 } else { w.vs_building };
                t.damage(dir, dmg);
                if k == 0 { ev.push(Event::PlayerHit(dmg)); }
            }
            self.blasts.push(Blast { pos: s.pos, age: 0.0, size: 6.0 + w.splash, kind: if hit.is_some() { BlastKind::Hit } else { BlastKind::Ground } });
            false
        });
        self.shots = shots;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world(extra: &str) -> World {
        let s = format!("#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n#Federation 1\n{extra}");
        World::new(Terrain::flat(128), Scenario::parse(s.as_bytes()).unwrap())
    }
    const FOE: &str = "#VehicleGroup Foe1\nCoords=0,12800\nTankType=Jeep\nNumber=1\n";

    #[test]
    fn plates_are_directional_then_core() {
        let mut u = world("").units.remove(0); // faces north, -z
        assert_eq!(u.face(vec3(0.0, 0.0, 1.0)), Face::Front);
        assert_eq!(u.face(vec3(0.0, 0.0, -1.0)), Face::Back);
        assert_eq!(u.face(vec3(-1.0, 0.0, 0.0)), Face::Right);
        let (plate, core) = (u.armour[0], u.core);
        u.damage(vec3(0.0, 0.0, 1.0), plate + 10.0);
        assert_eq!((u.armour[0], u.armour[1], u.core), (0.0, plate, core - 10.0));
    }
    #[test]
    fn reaches_the_manuals_top_speed_at_ride_height() {
        let mut w = world("");
        w.units[0].pos.z = 900.0;
        for _ in 0..(8.0 / DT) as usize { w.step(&Intent { drive: vec2(0.0, 1.0), ..Default::default() }); }
        let p = w.player();
        assert!((p.vel.length() * 3.6 - 431.0).abs() < 8.0, "{}", p.vel.length() * 3.6);
        assert!(p.pos.z < 200.0 && (p.pos.y - RIDE).abs() < 1.0);
    }
    #[test]
    fn missiles_run_out_and_the_rail_gun_recharges() {
        let mut w = world("");
        w.step(&Intent { weapon_step: 1, ..Default::default() });
        assert_eq!(w.player().rounds(1), 20.0);
        w.units[0].ammo[1] = 1;
        for _ in 0..600 { w.step(&Intent { fire: true, ..Default::default() }); }
        assert_eq!(w.player().rounds(1), 0.0);
        w.step(&Intent { weapon_step: -1, fire: true, ..Default::default() });
        assert!(w.player().rounds(0) < 5.0 && w.player().energy < ENERGY);
        for _ in 0..120 { w.step(&Intent::default()); }
        assert_eq!(w.player().rounds(0), 100.0);
    }
    #[test]
    fn stick_right_turns_right() {
        let mut w = world("");
        for _ in 0..30 { w.step(&Intent { aim_rate: vec2(1.0, 0.0), ..Default::default() }); }
        assert!(forward(w.player().yaw, 0.0).x > 0.1);
    }
    #[test]
    fn killing_the_group_fires_the_win_trigger() {
        let mut w = world(&format!("{FOE}#Trigger T\nNotIntact(Foe*)\n#Action\nTrigger=T\nAction=Win\n"));
        assert!(w.unsupported().is_empty());
        let mut seen = vec![];
        for _ in 0..1200 { seen.extend(w.step(&Intent { fire: true, ..Default::default() })); }
        assert!(seen.contains(&Event::Killed("Jeep".into())), "{seen:?}");
        assert!(seen.contains(&Event::Ended(Outcome::Won)));
    }
    #[test]
    fn unsupported_conditions_never_fire() {
        let mut w = world("#Trigger T\nIsRank(9)\n#Action\nTrigger=T\nAction=Win\n");
        for _ in 0..200 { w.step(&Intent::default()); }
        assert_eq!((w.outcome, w.unsupported()), (Outcome::Playing, vec!["IsRank/1".to_string()]));
    }
}
