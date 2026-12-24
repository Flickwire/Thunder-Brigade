//! Fixed-step game simulation: no rendering, no device input, deterministic,
//! and serialisable so a battle can be saved.
use crate::{assets::scenario::{Condition, Scenario, Unit as Spawn}, input::Intent, terrain::Terrain};
use glam::{Vec2, Vec3, vec2, vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const DT: f32 = 1.0 / 120.0;
const RIDE: f32 = 6.0;
const DRAG: f32 = 0.9;
/// A full battery, and a whole armour plate.
pub const ENERGY: f32 = 150.0;
pub const PLATE: f32 = 70.0;
pub const DIFFICULTIES: [&str; 5] = ["Easiest", "Easy", "Normal", "Hard", "Hardest"];

pub struct Weapon {
    pub name: &'static str, pub label: &'static str, pub sound: &'static str,
    pub damage: f32, pub speed: f32, pub life: f32, pub cooldown: f32, pub splash: f32, pub homing: f32,
    /// Effect on unarmoured buildings, following the manual's descriptions.
    pub vs_building: f32,
    /// Rounds carried; 0 means it runs on energy instead.
    pub ammo: u32, pub energy: f32,
}

pub const ROCKETS: usize = 0;
pub const RAIL: usize = 1;
pub const MISSILE: usize = 2;
pub const PLASMA: usize = 3;
pub const DESIGNATOR: usize = 4;
pub const MINE: usize = 5;

// Roles follow the manual; the numbers are placeholder tuning.
pub const WEAPONS: [Weapon; 6] = [
    Weapon { name: "Hyper-Velocity Rockets", label: "hv rockets", sound: "WeapHVR", damage: 14.0, speed: 420.0, life: 2.0, cooldown: 0.22, splash: 3.0, homing: 0.0, vs_building: 0.2, ammo: 150, energy: 0.0 },
    Weapon { name: "Rail Gun", label: "rail gun", sound: "WeapRail1", damage: 24.0, speed: 900.0, life: 1.2, cooldown: 0.6, splash: 0.0, homing: 0.0, vs_building: 0.2, ammo: 0, energy: 9.0 },
    Weapon { name: "Missiles", label: "missiles", sound: "WeapSmartM8", damage: 60.0, speed: 260.0, life: 6.0, cooldown: 1.8, splash: 16.0, homing: 1.9, vs_building: 3.0, ammo: 20, energy: 0.0 },
    Weapon { name: "Plasma Cannon", label: "plasma", sound: "WeapPlasma2", damage: 150.0, speed: 300.0, life: 0.5, cooldown: 1.6, splash: 20.0, homing: 0.0, vs_building: 6.0, ammo: 0, energy: 45.0 },
    Weapon { name: "Laser Designator", label: "desig", sound: "WeapLaserSet", damage: 420.0, speed: 0.0, life: 0.0, cooldown: 12.0, splash: 70.0, homing: 0.0, vs_building: 3.0, ammo: 0, energy: 0.0 },
    Weapon { name: "Mines", label: "mines", sound: "WeapMineC", damage: 110.0, speed: 0.0, life: 90.0, cooldown: 0.8, splash: 26.0, homing: 0.0, vs_building: 1.0, ammo: 30, energy: 0.0 },
];

/// Top speed in km/h and weapons, from the printed manual.
fn tank_stats(kind: &str) -> (f32, &'static [usize]) {
    match kind {
        "UTS1" => (498.0, &[0, 2, 4, 5]), "UTS1+" => (431.0, &[0, 2, 4, 5]), "UTS2" => (476.0, &[1, 2, 4, 5]),
        "MTS" => (426.0, &[0, 2, 4, 5]), "TTS" => (622.0, &[0, 2, 4, 5]), "TTS+" => (426.0, &[0, 2]),
        "UTB" => (431.0, &[1, 2]), "UTB+" => (370.0, &[1, 2, 4, 5]), "MTB" => (426.0, &[1, 2, 4, 5]),
        "TTB1" => (364.0, &[1, 2, 4, 5]), "TTB2" => (459.0, &[1, 2]),
        "UTH" => (291.0, &[1, 2, 5]), "MTH1" => (347.0, &[1, 2, 4, 5]), "MTH1+" => (342.0, &[1, 2]),
        "MTH2" => (392.0, &[0, 2, 3, 5]), "TTH" => (353.0, &[1, 2]), "TTH+" => (330.0, &[1, 2]),
        "UTD" => (179.0, &[0, 3]), "MTD" => (235.0, &[0, 2, 3, 5]), "TTD" => (218.0, &[2, 3]),
        _ => (150.0, &[]), // civilian vehicles are unarmed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Face { Front, Back, Left, Right }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class { Vehicle, Turret, Building }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32, pub name: String, pub callsign: String, pub kind: String, pub team: u8, pub class: Class,
    pub target: bool, pub wingman: bool, pub decorative: bool, pub skill: i32,
    pub pos: Vec3, pub home: Vec3, pub vel: Vec3, pub yaw: f32, pub pitch: f32, pub radius: f32,
    pub armour: [f32; 4], pub core: f32, pub full: f32,
    pub top_speed: f32, pub weapons: Vec<usize>, pub slot: usize, pub cooldown: f32, pub ammo: [u32; 4], pub energy: f32,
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
        let (kmh, weapons) = match class { Class::Vehicle => tank_stats(&s.kind), Class::Turret => (0.0, &[RAIL][..]), Class::Building => (0.0, &[][..]) };
        let (radius, plate, core) = match class {
            Class::Vehicle if weapons.is_empty() => (9.0, 0.0, 30.0),
            Class::Vehicle => (9.0, PLATE, 60.0),
            Class::Turret => (15.0, 0.0, 120.0),
            Class::Building => (34.0, 0.0, 320.0),
        };
        let pos = vec3(p.x, t.height(p.x, p.y) + if class == Class::Vehicle { RIDE } else { 0.0 }, p.y);
        Unit {
            id, name: s.name.clone(), callsign: s.callsign.clone(), kind: s.kind.clone(), team: s.team, class, target: s.target, wingman: s.wingman, decorative: s.decorative, skill: s.skill,
            pos, home: pos, vel: Vec3::ZERO, yaw: -s.dir.to_radians(), pitch: 0.0, radius, armour: [plate; 4], core, full: core,
            top_speed: kmh / 3.6, weapons: weapons.to_vec(), slot: 0, cooldown: 0.0,
            ammo: std::array::from_fn(|i| weapons.get(i).map_or(0, |&w| WEAPONS[w].ammo)), energy: ENERGY, arriving: 0.0, hurt_by: None,
        }
    }
    /// Where shots should aim, and the centre of the hit sphere.
    pub fn centre(&self) -> Vec3 { self.pos + Vec3::Y * match self.class { Class::Vehicle => 1.0, Class::Turret => 14.0, Class::Building => 16.0 } }
    pub fn weapon(&self) -> Option<&'static Weapon> { self.weapons.get(self.slot).map(|&w| &WEAPONS[w]) }
    /// What the HUD shows for a slot: rounds left, or recharge out of 100.
    pub fn rounds(&self, slot: usize) -> f32 {
        let Some(w) = self.weapons.get(slot).map(|&w| &WEAPONS[w]) else { return 0.0 };
        if w.ammo > 0 { return self.ammo[slot] as f32; }
        if slot == self.slot { 100.0 * (1.0 - self.cooldown / w.cooldown).clamp(0.0, 1.0) } else { 100.0 }
    }
    pub fn stealthy(&self) -> bool { self.kind.get(1..3) == Some("TS") }
    pub fn tank(&self) -> bool { self.class == Class::Vehicle && self.kind.get(1..2) == Some("T") && !self.weapons.is_empty() }
    pub fn health(&self) -> f32 { let plates: f32 = self.armour.iter().sum(); let max = if self.tank() { PLATE * 4.0 } else { 0.0 }; (self.core.max(0.0) + plates) / (self.full + max) }
    pub fn alive(&self) -> bool { self.core > 0.0 }
    /// The power plant refills the battery; repairs draw on it. The manual
    /// says Halon armour doesn't regenerate.
    fn recharge(&mut self) {
        self.energy = (self.energy + 14.0 * DT).min(ENERGY);
        if !self.tank() || self.kind.starts_with('M') { return; }
        for p in &mut self.armour {
            if *p < PLATE && self.energy > ENERGY * 0.4 { *p = (*p + 1.6 * DT).min(PLATE); self.energy -= 2.0 * DT; }
        }
    }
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
        self.arriving = (self.arriving - DT).max(0.0);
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

#[derive(Clone, Serialize, Deserialize)]
pub struct Shot { pub pos: Vec3, pub vel: Vec3, pub team: u8, pub owner: u32, pub weapon: usize, pub life: f32, pub target: Option<u32> }
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlastKind { Hit, Ground, Wreck }
#[derive(Clone, Serialize, Deserialize)]
pub struct Blast { pub pos: Vec3, pub age: f32, pub size: f32, pub kind: BlastKind }
#[derive(Clone, Serialize, Deserialize)]
pub struct Mine { pub pos: Vec3, pub team: u8, pub owner: u32, pub age: f32 }
/// A long-range missile on its way to a designated point.
#[derive(Clone, Serialize, Deserialize)]
pub struct Strike { pub pos: Vec3, pub from: Vec3, pub team: u8, pub owner: u32, pub eta: f32, pub total: f32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Outcome { #[default] Playing, Won, Lost }
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Fired(usize), Selected(&'static str), Hurt(f32), Killed(String),
    /// Text for the player, with an optional voice recording.
    Message(String, String), Notice(String),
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
            seen: mission.units.iter().filter(|u| u.seen).map(|u| u.name.clone()).collect(),
            terrain, mission, units, wrecks: vec![], ruins, reserve, away: vec![], returning: vec![], shots: vec![], mines: vec![], strikes: vec![], blasts: vec![],
            target: None, target_locked: false, waypoint: None, outcome: Outcome::Playing, accomplished: false, boarding: false, time: 0.0, difficulty: difficulty.min(4), saves: 0,
            active_sensors: true, command: Command::FireAtWill, orders: HashMap::new(), rules: Rules { free_ammo: difficulty == 0, ..Default::default() }, standing,
            visible: HashSet::new(), lights: HashMap::new(), squads: vec![], finished: HashSet::new(), totals, tick: 0, seed: 0x2F6E_2B1,
        };
        w.muster();
        w.look();
        w
    }

    /// Restores what isn't kept in a save.
    pub fn resume(&mut self, terrain: Terrain, mission: Scenario) { (self.terrain, self.mission) = (terrain, mission); }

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
        match u.class { Class::Turret => 1200.0, Class::Building => 700.0, Class::Vehicle if u.id == 0 && !self.active_sensors => 900.0, Class::Vehicle => 1700.0 }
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
        self.visible = visible;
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
        if lead.weapons.is_empty() { return if roll < 0.6 { Goal::Hold } else { Goal::Go(lead.home + vec3(a.cos(), 0.0, a.sin()) * r * 0.4) }; }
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
            if to.length() > near { let e = steer(to); cmd.aim_rate.x = (e * 2.0).clamp(-0.8, 0.8); cmd.drive.y = (to.length() / 200.0).min(1.0) * if e.abs() < 1.2 { 1.0 } else { 0.25 }; }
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

        if !u.weapons.is_empty() && !hold_fire {
            let reach = match (u.class, goal) { (Class::Turret, _) => 800.0, (_, Goal::Go(_) | Goal::Leave(_)) => 450.0, _ => 950.0 };
            let hunted = if let Goal::Hunt(id) = goal { self.unit(id) } else { None };
            let foe = only.or(self.orders.get(&u.id).and(hunted).map(|h| h.id)).and_then(|id| self.unit(id)).filter(|f| f.pos.distance(u.pos) < 1400.0)
                .or_else(|| if only.is_some() { None } else { self.nearest(u.pos, |f| f.team != u.team && f.pos.distance_squared(u.pos) < reach * reach && f.class != Class::Building && self.detects(u, f)) })
                .or_else(|| hunted.filter(|h| h.pos.distance(u.pos) < 700.0));
            if let Some(f) = foe {
                let dist = f.pos.distance(u.pos).max(1.0);
                // Heavy weapons for buildings, missiles at range, guns close in.
                let has = |k: usize| u.weapons.iter().position(|&w| w == k).filter(|&s| WEAPONS[k].ammo == 0 || u.ammo[s] > 0);
                let slot = if f.class != Class::Vehicle { has(PLASMA).filter(|_| dist < 160.0).or(has(MISSILE)) } else if dist > 260.0 && !f.stealthy() && (self.time * 0.21 + u.id as f32 * 0.7).fract() < 0.3 { has(MISSILE) } else { None }.or(has(RAIL)).or(has(ROCKETS)).or(has(MISSILE)).unwrap_or(0);
                let w = &WEAPONS[u.weapons[slot]];
                let to = f.centre() + f.vel * (dist / w.speed.max(200.0)) - u.centre();
                let (err, perr) = (steer(to), (to.y / to.length().max(1.0)).asin() - u.pitch);
                let side = if (self.time * 0.3 + u.id as f32 * 1.7).sin() > 0.0 { 0.6 } else { -0.6 };
                let stand = if f.class == Class::Vehicle { 220.0 } else { 140.0 };
                cmd.drive = vec2(side, ((dist - stand) / 120.0).clamp(-0.6, 0.8)).clamp_length_max(1.0);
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
        let (w, k) = (u.weapon()?, u.weapons[u.slot]);
        if u.cooldown > 0.0 || u.energy < w.energy || (w.ammo > 0 && u.ammo[u.slot] == 0) { return None; }
        let dir = forward(u.yaw, u.pitch);
        let (id, team, muzzle, back) = (u.id, u.team, u.centre() + dir * u.radius, u.pos - forward(u.yaw, 0.0) * 14.0);
        if k == DESIGNATOR {
            let Some(from) = self.units.iter().find(|l| l.team == team && l.kind.ends_with("Launcher")).map(|l| l.pos) else {
                self.units[i].cooldown = 1.0;
                if i == 0 { ev.push(Event::Notice("No missile launcher available".into())); }
                return None;
            };
            let mut p = muzzle;
            while p.distance(muzzle) < 5000.0 && p.y > self.terrain.height(p.x, p.z) && !self.units.iter().any(|t| t.team != team && t.centre().distance(p) < t.radius) { p += dir * 8.0; }
            let eta = 6.0 + from.distance(p) / 900.0;
            self.strikes.push(Strike { pos: p, from, team, owner: id, eta, total: eta });
            ev.push(Event::Sound("WeapSurfMiss8", from));
        } else if k == MINE {
            self.mines.push(Mine { pos: back, team, owner: id, age: 0.0 });
        } else {
            let vel = dir * w.speed + self.units[i].vel;
            self.shots.push(Shot { pos: muzzle, vel, team, owner: id, weapon: k, life: w.life, target });
        }
        let u = &mut self.units[i];
        u.cooldown = w.cooldown * if i == 0 { 1.0 } else { 2.2 };
        u.energy -= w.energy;
        // Computer pilots aren't held to a count, so long missions stay lively.
        if i == 0 && w.ammo > 0 && !self.rules.free_ammo { u.ammo[u.slot] -= 1; }
        if i != 0 { ev.push(Event::Sound(w.sound, muzzle)); }
        Some(k)
    }

    pub fn hostile(&self, u: &Unit) -> bool { u.team != self.units[0].team }
    fn pick_target(&self, cycle: bool) -> Option<u32> {
        let p = self.player();
        let f = forward(p.yaw, p.pitch);
        let mut v: Vec<(f32, u32)> = self.units[1..].iter().filter(|u| self.hostile(u) && self.visible.contains(&u.id) && u.pos.distance(p.pos) < 3000.0)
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
        if intent.weapon_step != 0 && !p.weapons.is_empty() { p.slot = (p.slot as i32 + intent.weapon_step).rem_euclid(p.weapons.len() as i32) as usize; ev.extend(p.weapon().map(|w| Event::Selected(w.name))); }
        if self.tick % 30 == 7 { self.look(); }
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
            if u.class == Class::Vehicle && !u.wingman && let Some(Goal::Leave(p)) = self.squads.iter().find(|s| s.team == u.team && s.name == u.name).map(|s| s.goal) && vec2(p.x - u.pos.x, p.z - u.pos.z).length() < 75.0 { let u = self.units.remove(i); self.away.push(u); }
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
                (n.core, n.armour, n.pos, n.vel, n.energy) = (n.full, if n.tank() { [PLATE; 4] } else { [0.0; 4] }, n.home, Vec3::ZERO, ENERGY);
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
        let (ours, theirs) = ([3.0, 1.4, 1.0, 0.9, 0.75][self.difficulty], [0.08, 0.5, 0.8, 1.1, 1.5][self.difficulty]);
        let now = self.time;
        let u = &mut self.units[k];
        let dmg = amount * if team == mine { ours } else if u.team == mine { theirs } else { 1.0 };
        u.damage(dir, dmg);
        u.hurt_by = Some((owner, now));
        if k == 0 { ev.push(Event::Hurt(dmg)); }
    }

    fn burst(&mut self, at: Vec3, dir: Option<Vec3>, weapon: usize, team: u8, owner: u32, direct: Option<usize>, ev: &mut Vec<Event>) {
        let w = &WEAPONS[weapon];
        for k in 0..self.units.len() {
            let t = &self.units[k];
            if t.team == team { continue; }
            let d = (t.centre() - at).length() - t.radius;
            let share = if Some(k) == direct { 1.0 } else if d < w.splash { 0.6 * (1.0 - d.max(0.0) / w.splash) } else { continue };
            let amount = w.damage * share * if t.class == Class::Vehicle { 1.0 } else { w.vs_building };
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
            let a = s.pos;
            s.pos += s.vel * DT;
            s.life -= DT;
            let seg = s.pos - a;
            // Swept test, so fast shots can't pass through a unit between ticks.
            let hit = self.units.iter().position(|t| {
                if t.team == s.team || t.arriving > 0.0 { return false; }
                let c = t.centre();
                let u = ((c - a).dot(seg) / seg.length_squared()).clamp(0.0, 1.0);
                (a + seg * u - c).length() < t.radius
            });
            if hit.is_none() && s.pos.y >= self.terrain.height(s.pos.x, s.pos.z) { if s.life > 0.0 { self.shots.push(s); } continue; }
            self.burst(s.pos, Some(s.vel.normalize()), s.weapon, s.team, s.owner, hit, ev);
        }
    }

    fn run_mines_and_strikes(&mut self, ev: &mut Vec<Event>) {
        for mut m in std::mem::take(&mut self.mines) {
            m.age += DT;
            m.pos.y += (self.terrain.height(m.pos.x, m.pos.z) + 3.0 - m.pos.y) * 2.0 * DT;
            let hit = if m.age < 1.0 { None } else { self.units.iter().position(|t| t.team != m.team && t.class == Class::Vehicle && t.centre().distance(m.pos) < 18.0) };
            if hit.is_some() { self.burst(m.pos, None, MINE, m.team, m.owner, hit, ev); } else if m.age < WEAPONS[MINE].life { self.mines.push(m); }
        }
        for mut s in std::mem::take(&mut self.strikes) {
            s.eta -= DT;
            if s.eta <= 0.0 { self.burst(s.pos, None, DESIGNATOR, s.team, s.owner, None, ev); } else { self.strikes.push(s); }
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
    const FIRE: Intent = Intent { drive: Vec2::ZERO, aim_rate: Vec2::ZERO, aim_delta: Vec2::ZERO, lift: 0.0, fire: true, precise: false, weapon_step: 0, next_target: false };

    #[test]
    fn plates_are_directional_then_core() {
        let mut u = world("").units.remove(0); // faces north, -z
        assert_eq!(u.face(vec3(0.0, 0.0, 1.0)), Face::Front);
        assert_eq!(u.face(vec3(-1.0, 0.0, 0.0)), Face::Right);
        let core = u.core;
        u.damage(vec3(0.0, 0.0, 1.0), PLATE + 10.0);
        assert_eq!((u.armour[0], u.armour[1], u.core), (0.0, PLATE, core - 10.0));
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
        assert_eq!(w.units[0].weapons, [1, 2, 4, 5]);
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
        assert!(w.player().rounds(0) < 5.0 && w.player().energy < ENERGY);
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
