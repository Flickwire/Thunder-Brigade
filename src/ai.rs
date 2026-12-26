//! The computer pilots, by the original's rules. Each side's commander shares out
//! tasks among its groups, a group gives orders to its members, and each pilot
//! does whatever scores best just then. Distances are in metres; the rules count
//! time in ticks of a tenth of a second.
use super::*;
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet, BinaryHeap}};

/// A terrain cell, which scores measure distance in.
const CELL: f32 = 16.0;
/// How long an attacker is remembered.
const GRUDGE: f32 = 15.0;
/// Room between neighbours in a formation, back and to the side.
const SPACING: f32 = 46.9;

/// What a group has been told to do. Buildings go by id, groups by index.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Errand { #[default] None, Land, Fly(Vec<Vec2>), Raze(Vec<u32>), Keep(Vec<u32>), Hunt(usize), Shield(usize) }
/// How a group is going about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Stance { #[default] Wait, Fight, Close, Fly, Near, Hide, Land }
/// Why a group is looked at: it has something new to do, four seconds have passed,
/// or its leader has got to where it was sent.
#[derive(Clone, Copy, PartialEq)]
enum Call { New, Beat, Arrived }
/// What a pilot has been told to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Duty { #[default] Wait, Go(Vec2), Fight, Close, Land(u32), Attack(u32), There(Vec2), Sentry(Vec2), Wing(Command) }
/// What a pilot is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum State { #[default] Wait, Follow, Move, Stay, There, Approach, Raze, Charge, BackOff, Flee, Land }

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Group {
    team: u8, name: String, members: Vec<u32>, lead: u32,
    task: u32, errand: Errand, stance: Stance,
    /// It has been told what its task asks of it; and which came to a task first.
    told: bool, order: u32,
    /// Whether it turns on whoever attacks it, or takes cover.
    fights: bool,
    /// The next point of its path, and where it was last sent.
    leg: usize, way: Option<Vec2>,
    /// The base it is to land at.
    base: Option<u32>,
    /// Its leader has got there; and since when it has had nothing to do.
    arrived: bool, free: f32,
    /// Enemies that come with the errand, by weight.
    foes: Vec<(u32, f32)>,
    /// Enemies that hit or came close to a member, newest first, and those that
    /// hit the leader, each with the time.
    raiders: Vec<(u32, f32)>, bites: Vec<(u32, f32)>,
    /// Hits it has scored, and the last one.
    hits: u32, last_hit: f32,
}

/// The neighbours of a search square.
const STEPS: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

/// A search for a way, as far as it has got. For each square: how hard it is to
/// reach, by which of `STEPS`, and the height of the ground, if looked up.
#[derive(Clone)]
struct Quest {
    begun: u64, from: Vec2, start: (i32, i32), end: (i32, i32), team: u8, wary: bool,
    /// The danger when it began, once that can have changed.
    danger: Option<Vec<u8>>,
    cost: Vec<u32>, came: Vec<u8>, ground: Vec<f32>,
    queue: BinaryHeap<Reverse<(u32, u32, (i32, i32))>>, tried: u64, done: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Pilot {
    group: usize, duty: Duty, wing: Command,
    /// The orders have changed since it last chose what to do.
    fresh: bool,
    state: State, foe: Option<u32>,
    /// When it took up its state, in ticks, and ticks spent fleeing and not.
    since: u64, fled: u32, stood: u32,
    /// How far off it is aiming, of the most it could be: sideways and up.
    error: Vec2,
    /// Way to the goal, how close is close enough, how far the next point was at
    /// first, and when a route that takes thinking about is ready.
    route: Vec<Vec2>, to: Vec2, close: f32, began: f32, ready: u64, there: bool,
    /// It has a new goal, and moves before it looks whether it's already there.
    off: bool,
    /// The goal has shifted to here, which can wait until it matters.
    next: Option<Vec2>,
    /// Which edition of the danger map the route is from.
    chart: u32,
    /// The search for a way, while it lasts.
    #[serde(skip)]
    quest: Option<Box<Quest>>,
    /// Shots at a building that hit nothing, and the point on it that the spot
    /// to shoot from was last judged by.
    wasted: u32, aim: Vec3,
    /// Holding fire after hitting a friend, and weaving after hitting a mine.
    sorry: f32, weave: f32,
    /// Controls stay as they are between decisions.
    drive: Vec2, turn: Vec2, lift: f32, slot: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Job { #[default] Idle, Roam, Patrol(Vec<u32>), Search(usize), Attack(usize), Raid(Vec<u32>), Plan { #[serde(default)] step: usize, #[serde(default)] since: f32, #[serde(default)] waiting: bool, #[serde(default)] lit: bool, #[serde(default)] docile: bool } }
/// Something a commander wants done.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Task {
    id: u32, job: Job, weight: f32, at: Vec2,
    /// One over the strength it takes, the most strength worth sending, and how
    /// much distance matters.
    need: f32, cap: f32, far: f32,
    /// Needs strength against buildings, not tanks.
    siege: bool,
    /// Can be done now, or never again.
    live: bool, over: bool,
    /// Its entry in the mission's list of plans.
    entry: Option<usize>,
    /// Its own group has been let go. And how much of it is up to the player.
    freed: bool, share: f32,
}

/// Where a side knows enemy bunkers reach, by square of the search grid.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Danger { known: Vec<(u32, Vec3)>, at: BTreeMap<u32, u32>, edition: u32,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai { groups: Vec<Group>, pilots: BTreeMap<u32, Pilot>, tasks: [Vec<Task>; 3], made: u32,
    /// The plans that have been taken up, by their place in the mission's list.
    begun: BTreeSet<usize>,
    /// Sides that something new has turned up for.
    pub(super) stirred: [bool; 3],
    danger: [Danger; 3],
    /// Buildings each side believes to stand, rightly or not.
    stands: [BTreeSet<u32>; 3],
    /// What each bunker can see, from where, as a share of the danger. The ground
    /// stays as it is, so this can always be worked out again.
    #[serde(skip)]
    shares: BTreeMap<u32, (Vec3, Vec<(u32, u32)>)>,
}

struct Contact { id: u32, weight: f32, cells: f32, clear: bool, building: bool }

fn flat(v: Vec3) -> Vec2 { vec2(v.x, v.z) }
fn nose(yaw: f32) -> Vec2 { flat(forward(yaw, 0.0)) }
fn blocks(v: Vec2) -> f32 { v.x.abs() + v.y.abs() }
/// How far apart two units are, the way most rules measure it.
fn apart(a: &Unit, b: &Unit) -> f32 { (a.pos - b.pos).abs().element_sum() - a.radius - b.radius }

/// Where a unit is, for pilots: a building's place is the origin of its model.
fn seat(u: &Unit) -> Vec3 { vec3(u.pos.x, u.seat(), u.pos.z) }

// ---- Where the pilots meet the rest of the game ------------------------------

fn armed(u: &Unit, kind: usize) -> Option<usize> { (0..u.guns.len()).find(|&s| u.guns[s].kind == kind && u.usable(s)) }
/// How much a building can take, for judging what it needs.
fn toughness(u: &Unit) -> f32 { building(&u.kind).1 }
/// Whether tanks can still land there.
fn is_base(u: &Unit) -> bool { u.class == Class::Building && building(&u.kind).0.iter().enumerate().any(|(i, s)| s.doors > 0 && u.stands(i)) }

impl World {
    /// Whether a side sees any of a group. Those inside a base can only be given away.
    fn spotted(&self, team: u8, g: usize) -> bool {
        self.out(g).any(|u| self.sees_now(team, u)) || self.parked.iter().any(|u| self.told(u) && self.ai.groups[g].members.contains(&u.id))
    }
    /// Whether a side sees a unit now. The sensors only start after the first update.
    fn sees_now(&self, team: u8, u: &Unit) -> bool { if self.tick / TICK == 0 { u.team == team || self.told(u) } else { self.known_to(team, u.id) > 0 } }
    /// Whether a side knows of a building and believes it stands.
    fn knows(&self, team: u8, u: &Unit) -> bool { self.ai.stands[team as usize % 3].contains(&u.id) }
    /// A unit on the field, or a fallen building that this side hasn't seen fall.
    fn held(&self, team: u8, id: u32) -> Option<&Unit> { self.unit(id).or_else(|| self.wrecks.iter().find(|u| u.id == id && u.class != Class::Vehicle && self.knows(team, u))) }
    /// Notes the buildings each side now sees, standing or fallen. Runs with every look.
    pub(super) fn survey(&mut self) {
        for side in 0..3u8 {
            let s = side as usize;
            let up: Vec<u32> = self.units.iter().filter(|u| u.class != Class::Vehicle && self.sees_now(side, u)).map(|u| u.id).collect();
            let down: Vec<u32> = self.wrecks.iter().filter(|u| u.class != Class::Vehicle && self.knows(side, u) && (u.team == side || self.surveys(side, u))).map(|u| u.id).collect();
            self.ai.stands[s].extend(up);
            for id in down { self.ai.stands[s].remove(&id); }
        }
    }
    /// Marks the buildings a mission says are known from the start.
    pub(super) fn informed(&mut self) {
        for (u, id) in self.mission.units.iter().zip(1..).filter(|(u, _)| u.seen && u.building) {
            for side in (0..3).filter(|&s| s != u.team) { self.ai.stands[side as usize].insert(id); }
        }
    }
    /// Seconds until a missile that follows this unit arrives.
    fn inbound(&self, id: u32) -> Option<f32> { self.shots.iter().filter(|s| s.weapon == MISSILE && s.mark.is_some_and(|m| m.id == id)).map(|s| s.life - s.age).reduce(f32::min) }
    /// Whether a launcher would answer a designator.
    fn launcher(&self, team: u8) -> bool { self.units.iter().any(|u| u.team == team && u.kind.ends_with("Launcher")) }
    /// Everything alive, wherever it is.
    fn all(&self) -> impl Iterator<Item = &Unit> { self.units.iter().chain(&self.away).chain(&self.parked).chain(&self.reserve).filter(|u| u.alive()) }

    /// Tells the pilots of a hit.
    pub(super) fn felt(&mut self, k: usize, by: u32) {
        let (id, team, now) = (self.units[k].id, self.units[k].team, self.time);
        let (side, vehicle, tank) = self.all().find(|u| u.id == by).map_or((None, false, false), |u| (Some(u.team), u.class == Class::Vehicle, u.tank()));
        if side == Some(team) { if by != id && let Some(p) = self.ai.pilots.get_mut(&by) { p.sorry = now + 3.5; } return; }
        if let Some(g) = self.group_of(by) { let g = &mut self.ai.groups[g]; (g.hits, g.last_hit) = (g.hits + 1, now); }
        let own = self.group_of(id);
        if let Some(g) = own {
            if tank { self.provoke(g, by); }
            let g = &mut self.ai.groups[g];
            if g.lead == id { g.bites.retain(|b| b.0 != by); g.bites.push((by, now)); }
        }
        // Whoever guards it takes note too, though not of bunkers.
        for g in self.ai.groups.iter_mut().filter(|g| g.team == team && vehicle) {
            if match &g.errand { Errand::Keep(v) => v.contains(&id), Errand::Shield(o) => own == Some(*o), _ => false } {
                if let Some(f) = g.foes.iter_mut().find(|f| f.0 == by) { f.1 = f.1.max(1.0); } else if g.foes.len() < 9 { g.foes.push((by, 1.0)); }
            }
        }
    }
    /// Tells a pilot of a mine that has just gone off under them.
    pub(super) fn mined(&mut self, k: usize) { let (id, now) = (self.units[k].id, self.time); if let Some(p) = self.ai.pilots.get_mut(&id) { p.weave = now + 4.0; } }
    /// Tells a pilot that a shot of theirs hit nothing.
    pub(super) fn missed(&mut self, by: u32) { if let Some(p) = self.ai.pilots.get_mut(&by) { p.wasted += 1; } }
    /// Whether a plan is under way, for the mission's triggers.
    pub(super) fn executing(&self, plan: &str) -> bool {
        self.ai.tasks.iter().flatten().any(|t| t.entry.is_some_and(|e| self.mission.orders[e].plan == plan) && self.ai.groups.iter().enumerate().any(|(i, g)| g.task == t.id && self.lives(i)))
    }
    /// Whether a tank inside a base has been sent for.
    pub(super) fn leaves(&self, u: &Unit) -> bool { self.ai.groups.iter().any(|g| g.team == u.team && g.name == u.name && !matches!(g.errand, Errand::None | Errand::Land)) }
    /// Sends a tank for a way into the base it is to land at: a free door in a
    /// standing part, or else a place in the line at any such door.
    fn call_door(&mut self, i: usize, base: u32) {
        let doors: Vec<usize> = (0..self.doors.len()).filter(|&k| self.doors[k].base == base && self.doorway(k).is_some()).collect();
        if doors.is_empty() { return; }
        let free = doors.iter().copied().find(|&k| { let d = &self.doors[k]; d.user.is_none() && d.queue.is_empty() && d.open == 0.0 });
        let k = free.unwrap_or_else(|| doors[(self.random() * doors.len() as f32) as usize % doors.len()]);
        let id = self.units[i].id;
        self.doors[k].queue.push(id);
        self.units[i].dock = Some(Dock::Make(k));
        // The order is spent: once inside, it has none until it's given another.
        self.instruct(id, Duty::Wait);
    }
    /// The controls of a tank on its way in, which nothing else now touches: to a
    /// point 78 metres out from the door, then round to face it. Once it does and
    /// the door is open, it is run in.
    fn dock(&mut self, i: usize) -> Intent {
        let mut c = Intent::default();
        let u = &self.units[i];
        let Some(dock) = u.dock else { return c };
        let k = dock.door();
        let Some((inside, out)) = self.doorway(k) else { self.units[i].dock = None; return c };
        match dock {
            Dock::Make(_) => {
                let d = flat(inside + out * 78.125 - u.pos);
                if d.length() < 15.625 { self.units[i].dock = Some(Dock::Turn(k)); }
                else if let Some(turn) = veer(d, flat(u.vel), u.yaw, u.top_speed(), 46.875) { (c.drive.y, c.aim_rate.x) = (0.5, turn); }
                else { (c.drive.y, c.aim_rate.x) = (BRAKE, d.dot(flat(right(u.yaw))).signum()); }
            }
            Dock::Turn(_) => {
                let off = (-flat(out).dot(flat(right(u.yaw)))).atan2f(-flat(out).dot(nose(u.yaw)));
                let d = &self.doors[k];
                if off.abs() < 5f32.to_radians() && d.user == Some(u.id) && d.open > 0.993 { self.units[i].dock = Some(Dock::Enter(k)); }
                else { (c.drive.y, c.aim_rate.x) = (BRAKE, (off * 0.917).clamp(-0.4, 0.4)); }
            }
            Dock::Enter(_) => {}
        }
        c
    }
    /// Takes in a tank that a door has shut behind.
    pub(super) fn take_in(&mut self, id: u32) {
        let Some(i) = self.units.iter().position(|u| u.id == id) else { return };
        let Some(b) = self.units[i].dock.and_then(|d| self.unit(self.doors[d.door()].base)) else { return };
        let (name, at) = (b.name.clone(), b.pos);
        let mut u = self.units.remove(i);
        u.mend();
        (u.base, u.pos, u.vel, u.dock) = (Some(name), at, Vec3::ZERO, None);
        self.parked.push(u);
    }

    // ---- Wingmen ---------------------------------------------------------------

    /// Gives an order to the wingmen in formation, and what the player hears back.
    pub fn order_wing(&mut self, c: Command) -> Event {
        self.command = c;
        let v: Vec<u32> = self.units.iter().filter(|u| u.wingman && !self.orders.contains_key(&u.id)).map(|u| u.id).collect();
        for id in &v { self.ai.pilots.entry(*id).or_default().wing = c; }
        if v.is_empty() { return Event::Message("There are no wingmen in formation".into(), "IngameNoWingmen.wav".into()); }
        Event::Message(c.label().into(), match c { Command::FireAtWill => "IngameFireAtWill.wav", Command::GroupFire => "IngameGroupFire.wav", Command::CoverMe => "IngameCoverMe.wav", Command::CeaseFire => "IngameCeaseFire.wav" }.into())
    }
    /// Calls one wingman back into formation.
    pub fn recall(&mut self, id: u32) {
        self.orders.remove(&id);
        self.ai.pilots.entry(id).or_default().wing = Command::FireAtWill;
    }
    /// A wingman's orders, as the map lists them.
    pub fn doing(&self, id: u32) -> &'static str {
        match self.orders.get(&id) {
            Some(Order::FlyTo(_)) => "Fly To", Some(Order::Sentry(_)) => "Sentry",
            Some(Order::Attack(t)) => match self.units.iter().chain(&self.wrecks).find(|u| u.id == *t) { Some(t) if t.class != Class::Vehicle => "Attack building", Some(t) if !t.tank() => "Attack vehicle", _ => "Attack tank" },
            None => match self.ai.pilots.get(&id).map_or(Command::FireAtWill, |p| p.wing) {
                Command::FireAtWill => "Formation, Fire at will", Command::GroupFire => "Formation, Group fire", Command::CoverMe => "Formation, Cover leader", Command::CeaseFire => "Formation, Cease fire",
            },
        }
    }

    /// Ends map orders that are done, or can't be.
    fn hear_wingmen(&mut self, ev: &mut Vec<Event>) {
        let now = self.tick / TICK;
        for i in 1..self.units.len() {
            let u = &self.units[i];
            if !u.wingman || !(now + u.id as u64).is_multiple_of(16) { continue; }
            let (id, name) = (u.id, u.callsign.clone());
            // What they have to say; all but the first go with a return to formation.
            let news = match self.orders.get(&id) {
                Some(&Order::FlyTo(p)) if (now + id as u64).is_multiple_of(64) && flat(p - u.pos).length() < 1120.0 => { self.orders.insert(id, Order::Sentry(p)); ("Destination reached", "IngameDestination.wav") }
                Some(&Order::Attack(t)) => {
                    let news = match self.unit(t) {
                        None => ("Target destroyed", "IngameTargetDestroyedReturn.wav"),
                        Some(b) if b.class != Class::Vehicle => { if self.breach(u, b).is_some() { continue; } ("No weapons to attack building", "IngameNoWeapBuilding.wav") }
                        Some(_) if (ROCKETS..=PLASMA).any(|k| armed(u, k).is_some()) => continue,
                        Some(f) => if f.tank() { ("No weapons to attack tank", "IngameNoWeapTank.wav") } else { ("No weapons to attack vehicle", "IngameNoWeapVehicle.wav") },
                    };
                    self.orders.remove(&id);
                    news
                }
                _ => continue,
            };
            if name.is_empty() { continue; }
            ev.push(Event::Message(format!("{name}: {}", news.0), news.1.into()));
            if !self.orders.contains_key(&id) { ev.push(Event::Message("Returning to formation".into(), String::new())); }
        }
    }

    // ---- Groups ----------------------------------------------------------------

    /// Sorts vehicles into groups by name. The player leads the first.
    pub(super) fn muster(&mut self) {
        let v: Vec<(u32, u8, String, bool)> = self.units.iter().chain(&self.away).chain(&self.parked).filter(|u| u.alive() && u.class == Class::Vehicle).map(|u| (u.id, u.team, u.name.clone(), u.tank())).collect();
        for (id, team, name, tank) in v {
            let g = self.ai.groups.iter().position(|g| g.team == team && g.name == name).unwrap_or_else(|| { self.ai.groups.push(Group { team, name, last_hit: -110.7, ..Default::default() }); self.ai.groups.len() - 1 });
            self.ai.groups[g].fights |= tank;
            if !self.ai.groups[g].members.contains(&id) { self.ai.groups[g].members.push(id); }
        }
        for g in 0..self.ai.groups.len() { self.elect(g); }
    }
    fn group_of(&self, id: u32) -> Option<usize> { self.ai.groups.iter().position(|g| g.members.contains(&id)) }
    fn lives(&self, g: usize) -> bool { let m = &self.ai.groups[g].members; self.all().any(|u| m.contains(&u.id)) }
    /// Members on the field.
    fn out(&self, g: usize) -> impl Iterator<Item = &Unit> { let m = &self.ai.groups[g].members; self.units.iter().filter(move |u| m.contains(&u.id)) }
    fn leader(&self, g: usize) -> Option<&Unit> { let l = self.ai.groups[g].lead; self.all().find(|u| u.id == l) }
    /// The slowest leads, so that nobody is left behind. Whether that has changed.
    fn elect(&mut self, g: usize) -> bool {
        let q = &self.ai.groups[g];
        let find = |id: u32| self.units.iter().chain(&self.parked).find(|u| u.id == id);
        if q.members.contains(&q.lead) && find(q.lead).is_some() { return false; }
        let Some(lead) = q.members.iter().filter_map(|&id| find(id)).min_by(|a, b| a.top_speed().total_cmp(&b.top_speed())).map(|u| u.id) else { return false };
        self.ai.groups[g].lead = lead;
        true
    }

    /// Notes an enemy that hit or closed in on a group.
    fn provoke(&mut self, g: usize, by: u32) {
        let now = self.time;
        let g = &mut self.ai.groups[g];
        g.raiders.retain(|r| r.0 != by);
        g.raiders.insert(0, (by, now));
    }
    /// What a group has to deal with, ten at most: first what its errand is
    /// about, then whoever attacked it last.
    fn marks(&self, g: usize) -> Vec<(u32, f32)> {
        let g = &self.ai.groups[g];
        let mut v: Vec<(u32, f32)> = vec![];
        for (id, w) in g.foes.iter().copied().chain(g.raiders.iter().map(|r| (r.0, 0.5))) {
            if v.len() < 10 && !v.iter().any(|m| m.0 == id) && self.held(g.team, id).is_some() { v.push((id, w)); }
        }
        v
    }
    /// The middle of what a group's errand is about, and how far it spreads.
    fn objective(&self, g: usize) -> Option<(Vec3, f32)> {
        let g = &self.ai.groups[g];
        let from = self.all().find(|u| u.id == g.lead)?.pos;
        match &g.errand {
            Errand::Raze(v) | Errand::Keep(v) => {
                let at: Vec<Vec3> = v.iter().filter_map(|id| self.held(g.team, *id)).map(seat).collect();
                let (lo, hi) = (at.iter().copied().reduce(Vec3::min)?, at.iter().copied().reduce(Vec3::max)?);
                let mid = at.iter().sum::<Vec3>() / at.len() as f32;
                Some((mid, flat((mid - lo).max(hi - mid)).length()))
            }
            // Members in sight count as ten times nearer.
            Errand::Hunt(o) | Errand::Shield(o) => self.all().filter(|u| self.ai.groups[*o].members.contains(&u.id))
                .min_by(|a, b| { let d = |u: &Unit| flat(u.pos).distance(flat(from)) * if self.sees_now(g.team, u) { 0.1 } else { 1.0 }; d(a).total_cmp(&d(b)) }).map(|u| (u.pos, 0.0)),
            _ => None,
        }
    }
    fn send(&mut self, g: usize, e: Errand) {
        let here = self.leader(g).map(|l| flat(l.pos)).unwrap_or_default();
        // A path is joined at its nearest point, or the next if that is behind.
        let leg = if let Errand::Fly(p) = &e {
            let near = (0..p.len()).min_by(|&a, &b| p[a].distance(here).total_cmp(&p[b].distance(here))).unwrap_or(0);
            if near + 1 < p.len() && (here - p[near]).dot(p[near + 1] - p[near]) > 0.0 { near + 1 } else { near }
        } else { 0 };
        let now = self.time;
        let q = &mut self.ai.groups[g];
        (q.errand, q.stance, q.leg, q.way, q.arrived, q.free) = (e, Stance::Wait, leg, None, false, now);
        q.foes.clear();
        self.direct(g, Call::New);
    }
    fn tell(&mut self, g: usize, d: Duty) {
        let m = &self.ai.groups[g].members;
        for id in self.units.iter().chain(&self.parked).map(|u| u.id).filter(|id| m.contains(id)).collect::<Vec<_>>() { self.instruct(id, d); }
    }
    /// An order starts a pilot afresh, even if it's the same as the last.
    fn instruct(&mut self, id: u32, d: Duty) {
        let p = self.ai.pilots.entry(id).or_default();
        (p.duty, p.fresh) = (d, true);
    }
    fn done(&self, g: usize) -> bool {
        let q = &self.ai.groups[g];
        match &q.errand {
            Errand::None => false,
            Errand::Land => q.base.is_some_and(|b| self.unit(b).is_some_and(|b| !q.members.iter().any(|id| self.unit(*id).is_some() || self.parked.iter().any(|u| u.id == *id && u.base.as_ref() != Some(&b.name))))),
            Errand::Fly(p) => q.leg >= p.len(),
            Errand::Raze(v) => !v.iter().any(|id| self.held(q.team, *id).is_some()) || !self.parked.iter().chain(self.out(g)).any(|u| q.members.contains(&u.id) && self.can_raze(u)),
            Errand::Keep(v) => !v.iter().any(|id| self.held(q.team, *id).is_some()),
            Errand::Hunt(o) | Errand::Shield(o) => !self.lives(*o),
        }
    }
    fn can_raze(&self, u: &Unit) -> bool { armed(u, PLASMA).or(armed(u, MISSILE)).is_some() || (armed(u, DESIGNATOR).is_some() && self.launcher(u.team)) }

    /// Decides how a group goes about its errand, and gives orders: when that has
    /// changed, when the leader gets somewhere, and for some errands on each beat.
    fn direct(&mut self, g: usize, call: Call) {
        // The player leads the first group without help.
        if g == 0 { return; }
        let mut anew = call == Call::New;
        if self.done(g) { let now = self.time; let q = &mut self.ai.groups[g]; (q.errand, q.stance, q.free) = (Errand::None, Stance::Wait, now); q.foes.clear(); anew = true; }
        let q = &self.ai.groups[g];
        let Some(lead) = self.units.iter().chain(&self.parked).find(|u| u.id == q.lead) else { return };
        let team = q.team;
        let goal = self.objective(g);
        let mut foes = q.foes.clone();
        // How far the nearest thing it's after is.
        let mut near = f32::MAX;
        match &q.errand {
            Errand::Hunt(o) => {
                foes = self.out(*o).map(|u| (u.id, 1.0)).collect();
                if let Some((at, _)) = goal { near = flat(at).distance(flat(lead.pos)); }
            }
            Errand::Raze(v) => {
                let v = || v.iter().filter_map(|id| self.held(team, *id)).take(7);
                foes = v().map(|u| (u.id, if u.class == Class::Turret { 1.5 } else { 1.0 })).collect();
                near = v().map(|u| seat(u).distance(lead.pos)).fold(f32::MAX, f32::min);
            }
            // Tanks seen near what it guards count for more the nearer they are, and
            // are forgotten once they've been away for a while.
            Errand::Keep(_) | Errand::Shield(_) if call == Call::Beat && let Some((at, wide)) = goal => {
                let close = |u: &Unit| 1.0 - (u.pos.distance(at) - wide) / 1280.0;
                for u in self.units.iter().filter(|u| u.team != team && u.tank() && flat(u.pos).distance(flat(at)) < wide + 1280.0) {
                    let w = close(u);
                    if w >= 0.0 && foes.len() < 9 && self.sees_now(team, u) && !foes.iter().any(|f| f.0 == u.id) { foes.push((u.id, w)); }
                }
                foes.retain_mut(|f| self.unit(f.0).is_some_and(|u| { f.1 = (f.1 - 0.16).max(close(u)); f.1 >= 0.0 }));
            }
            _ => {}
        }
        let raider = q.raiders.iter().find_map(|r| self.unit(r.0));
        let resist = |calm| if raider.is_none() { calm } else if q.fights { Stance::Fight } else { Stance::Hide };
        let stance = match &q.errand {
            Errand::None => Stance::Wait,
            Errand::Land => resist(Stance::Land),
            Errand::Fly(_) => resist(Stance::Fly),
            Errand::Hunt(_) => if near <= 1280.0 { Stance::Fight } else { resist(Stance::Near) },
            Errand::Raze(_) => if near <= if q.stance == Stance::Fight { 2880.0 } else { 1920.0 } { Stance::Fight } else { resist(Stance::Near) },
            Errand::Keep(_) | Errand::Shield(_) => if q.stance == Stance::Close || !foes.is_empty() || raider.is_some() { Stance::Close }
                else { goal.map_or(Stance::Wait, |(at, wide)| if at.distance(lead.pos) <= wide + 1280.0 { Stance::Close } else { Stance::Near }) },
        };
        anew |= stance != q.stance;
        // Following a group that moves takes fresh directions while it's in sight.
        let tracks = match q.errand { Errand::Hunt(o) | Errand::Shield(o) => self.spotted(team, o), _ => false };
        let speaks = anew || match call { Call::Beat => matches!(stance, Stance::Hide | Stance::Land) || (stance == Stance::Near && tracks), _ => matches!(stance, Stance::Fly | Stance::Near | Stance::Hide) };
        let q = &mut self.ai.groups[g];
        (q.foes, q.stance) = (foes, stance);
        if !speaks { return; }
        let q = &self.ai.groups[g];
        let Some(lead) = self.units.iter().chain(&self.parked).find(|u| u.id == q.lead) else { return };
        let way = match stance {
            Stance::Fly => if let Errand::Fly(p) = &q.errand { p.get(q.leg).copied() } else { None },
            Stance::Near => goal.and_then(|(at, _)| self.vantage(lead, at)),
            Stance::Hide => q.raiders.iter().find_map(|r| self.unit(r.0)).map(|r| self.shelter(lead, r)),
            _ => None,
        };
        match stance {
            Stance::Wait => self.tell(g, Duty::Wait),
            Stance::Fight => self.tell(g, Duty::Fight),
            Stance::Close => self.tell(g, Duty::Close),
            Stance::Fly | Stance::Near | Stance::Hide => self.tell(g, way.map_or(Duty::Wait, Duty::Go)),
            Stance::Land => {
                let Some(b) = self.nearest_base(team, lead.pos) else { self.ai.groups[g].errand = Errand::None; return self.direct(g, Call::New) };
                let (id, at) = (b.id, flat(b.pos));
                // They're sent on their way once. Only tanks go inside, when they're
                // close, and whoever is on the way in is left to it.
                let sent = !anew && q.base == Some(id);
                let v: Vec<(u32, bool)> = self.out(g).map(|u| (u.id, u.dock.is_none() && u.tank() && u.leaving <= 0.0 && apart(u, b) < 320.0)).collect();
                self.ai.groups[g].base = Some(id);
                for (u, inside) in v { if inside { self.instruct(u, Duty::Land(id)); } else if !sent && self.unit(u).is_some_and(|u| u.dock.is_none()) { self.instruct(u, Duty::Go(at)); } }
            }
        }
        self.ai.groups[g].way = way;
    }
    fn nearest_base(&self, team: u8, from: Vec3) -> Option<&Unit> { self.units.iter().filter(|b| b.team == team && is_base(b)).min_by(|a, b| blocks(flat(a.pos - from)).total_cmp(&blocks(flat(b.pos - from)))) }

    /// Where to go to see a goal from; none if this will do.
    fn vantage(&self, lead: &Unit, goal: Vec3) -> Option<Vec2> {
        let far = lead.pos.distance(goal);
        if far <= 30.0 * CELL && self.open(goal, lead.pos) { return None; }
        let mut best = flat(goal);
        if far > 0.7 * CELL {
            let (way, high) = (flat(lead.pos - goal) / far, lead.pos.y - self.terrain.height(lead.pos.x, lead.pos.z));
            for back in [5.0 * CELL, 15.0 * CELL] {
                let p = flat(goal) + way * back;
                if !self.open(goal, vec3(p.x, self.terrain.height(p.x, p.y) + high, p.y)) { break; }
                best = p;
            }
        }
        Some(best)
    }
    /// The nearest spot that hills hide from an enemy, on the leader's side of it.
    fn shelter(&self, lead: &Unit, foe: &Unit) -> Vec2 {
        let (here, at) = (flat(lead.pos), flat(foe.pos));
        let far = foe.pos.distance(lead.pos);
        let away = (here - at).normalize_or(Vec2::NEG_Y);
        let mut best: Option<(f32, Vec2)> = None;
        if far > 96.0 { for k in -5..=5 {
            let dir = Vec2::from_angle((k as f32 * 18.0).to_radians()).rotate(away);
            // Walks outward, keeping the steepest line to the ground so far.
            let (mut rise, mut r) = (f32::MIN, 112.0);
            while r < far + 480.0 {
                let p = at + dir * r;
                let ground = self.terrain.height(p.x, p.y) - foe.pos.y;
                let d = p.distance(here);
                if rise * r - ground > lead.radius && best.is_none_or(|b| d < b.0) { best = Some((d, p)); }
                rise = rise.max(ground / r);
                r += 62.5;
            }
        } }
        // Failing that, away and to the side it's turned to.
        let side = vec2(-away.y, away.x);
        best.map_or_else(|| here + (away + side * if nose(lead.yaw).dot(side) > 0.0 { 1.0 } else { -1.0 }) * std::f32::consts::FRAC_1_SQRT_2 * 640.0, |b| b.1)
    }

    // ---- Commanders ------------------------------------------------------------

    /// Everything decided above the level of a single pilot; runs each tick.
    pub(super) fn lead(&mut self, ev: &mut Vec<Event>) {
        if self.tick % TICK != 1 { return; }
        let (t, now) = (self.tick / TICK, self.time);
        for g in 0..self.ai.groups.len() {
            // Another leader starts it off again.
            if self.elect(g) { self.ai.groups[g].stance = Stance::Wait; self.direct(g, Call::New); }
            let q = &mut self.ai.groups[g];
            if std::mem::take(&mut q.arrived) { if q.stance == Stance::Fly { q.leg += 1; } self.direct(g, Call::Arrived); }
            if (t + g as u64).is_multiple_of(40) {
                self.ai.groups[g].raiders.retain(|r| now - r.1 < GRUDGE);
                self.direct(g, Call::Beat);
                if !self.lives(g) { let q = &mut self.ai.groups[g]; (q.task, q.errand) = (0, Errand::None); }
            }
        }
        if t.is_multiple_of(16) { for id in self.close_to(&self.units[0]) { self.provoke(0, id); } }
        self.hear_wingmen(ev);
        if t.is_multiple_of(40) {
            let keep: HashSet<u32> = self.all().map(|u| u.id).collect();
            self.ai.pilots.retain(|id, _| keep.contains(id));
            // Tanks that were made anew join their old group.
            self.muster();
        }
        if t.is_multiple_of(20) {
            for team in 0..3 { self.chart(team); }
            // At the start they already know which triggers are on, though nothing has
            // come of those yet.
            let lights = (t == 0).then(|| { let l = self.lights.clone(); self.foresee(); l });
            for team in 0..3 { if t == 0 || t / 20 % 3 == team as u64 { self.command_side(team); } }
            if let Some(l) = lights { self.lights = l; }
        }
    }
    /// Enemy tanks close enough to a unit to worry its group.
    fn close_to(&self, u: &Unit) -> Vec<u32> { self.units.iter().filter(|f| f.team != u.team && f.tank() && f.pos.distance(u.pos) < 240.0).map(|f| f.id).collect() }

    fn command_side(&mut self, team: u8) {
        if !self.mission.federations[team as usize].commander { return; }
        let mut tasks = std::mem::take(&mut self.ai.tasks[team as usize]);
        if tasks.is_empty() { self.begin(team, &mut tasks); }
        if std::mem::take(&mut self.ai.stirred[team as usize]) { self.join_patrols(team, &mut tasks); self.plan_ahead(team, &mut tasks); }
        self.review(team, &mut tasks);
        tasks.retain(|t| !t.over);
        self.assign(team, &mut tasks);
        let chased: Vec<(usize, Vec2)> = tasks.iter().filter_map(|t| if let Job::Attack(o) = t.job { Some((o, t.at)) } else { None }).collect();
        for t in &mut tasks {
            let mut v: Vec<usize> = (0..self.ai.groups.len()).filter(|&g| self.ai.groups[g].task == t.id).collect();
            v.sort_by_key(|&g| self.ai.groups[g].order);
            if !v.is_empty() && t.live { self.brief(team, t, &v, &chased); }
        }
        self.ai.tasks[team as usize] = tasks;
    }
    fn task(&mut self, job: Job, weight: f32) -> Task {
        self.ai.made += 1;
        Task { id: self.ai.made, job, weight, at: Vec2::ZERO, need: 1.0, cap: 1.0, far: 1.0, siege: false, live: true, over: false, entry: None, freed: false, share: 0.0 }
    }

    /// Tasks that are there from the start: resting, patrols and plans.
    fn begin(&mut self, team: u8, tasks: &mut Vec<Task>) {
        let toc = self.mission.federations[team as usize].tendencies;
        for job in [Job::Idle, Job::Roam] { let mut t = self.task(job, toc.idle as f32); (t.far, t.siege) = (0.0, true); tasks.push(t); }
        // Buildings near each other are patrolled together.
        let own: Vec<(u32, Vec2)> = self.units.iter().filter(|u| u.team == team && u.class != Class::Vehicle && !u.decorative && toc.patrol > 0).map(|u| (u.id, flat(u.pos))).collect();
        for v in cluster(&own, 2344.0) { tasks.push(self.task(Job::Patrol(v), toc.patrol as f32)); }
        self.plan_ahead(team, tasks);
    }
    /// Sets up patrols for buildings that have only now come into play.
    fn join_patrols(&mut self, team: u8, tasks: &mut Vec<Task>) {
        let weight = self.mission.federations[team as usize].tendencies.patrol;
        let new: Vec<(u32, Vec2)> = self.units.iter().filter(|u| u.team == team && u.class != Class::Vehicle && !u.decorative && weight > 0 && !tasks.iter().any(|t| matches!(&t.job, Job::Patrol(v) if v.contains(&u.id)))).map(|u| (u.id, flat(u.pos))).collect();
        for (id, at) in new {
            if let Some(v) = tasks.iter_mut().filter(|t| t.at.distance(at) < 2343.75).find_map(|t| if let Job::Patrol(v) = &mut t.job { (v.len() < 16).then_some(v) } else { None }) { v.push(id); continue; }
            let mut t = self.task(Job::Patrol(vec![id]), weight as f32);
            t.at = at;
            tasks.push(t);
        }
    }
    /// Adds the plans that aren't there yet. One for a group of its own waits until
    /// that has come into play.
    fn plan_ahead(&mut self, team: u8, tasks: &mut Vec<Task>) {
        for e in 0..self.mission.orders.len() {
            let o = &self.mission.orders[e];
            if o.team != team || self.ai.begun.contains(&e) || o.group.as_ref().is_some_and(|n| !self.ai.groups.iter().any(|g| g.team == team && g.name == *n)) { continue; }
            self.ai.begun.insert(e);
            let steps = self.mission.plans.get(&o.plan).cloned().unwrap_or_default();
            // A bare order to destroy something is open to any number of groups.
            let job = match (&o.group, o.trigger.as_str(), &steps[..]) {
                (None, "Default", [c]) => match self.errand(team, c) { Some(Errand::Raze(v)) => Some(Job::Raid(v)), Some(Errand::Hunt(o)) => Some(Job::Attack(o)), _ => None },
                _ => None,
            };
            let mut t = self.task(job.unwrap_or(Job::Plan { step: 0, since: 0.0, waiting: false, lit: false, docile: false }), self.mission.orders[e].importance as f32);
            t.entry = Some(e);
            if matches!(t.job, Job::Plan { .. }) { (t.need, t.cap, t.far, t.live) = (0.0025, 2.0, 0.0, false); }
            tasks.push(t);
        }
    }

    /// Brings the list up to date with what the side can see.
    fn review(&mut self, team: u8, tasks: &mut Vec<Task>) {
        let toc = self.mission.federations[team as usize].tendencies;
        let chased: Vec<usize> = tasks.iter().filter_map(|t| if let Job::Attack(o) = t.job { Some(o) } else { None }).collect();
        let player = if self.ai.groups[0].team == team { self.leader(0).map(|l| flat(l.pos)) } else { None };
        for t in tasks.iter_mut() {
            let plan = t.entry.map(|e| self.mission.orders[e].clone());
            let mean = |v: &[Vec2]| v.iter().sum::<Vec2>() / v.len().max(1) as f32;
            match &mut t.job {
                Job::Idle | Job::Roam => {}
                Job::Patrol(v) => {
                    let at: Vec<&Unit> = v.iter().filter_map(|id| self.unit(*id)).collect();
                    t.over = at.is_empty() || (at.len() < 4 && !at.iter().any(|u| u.target));
                    let p: Vec<Vec2> = at.iter().map(|u| flat(u.pos)).collect();
                    let wide = p.iter().copied().reduce(Vec2::max).unwrap_or_default().distance(p.iter().copied().reduce(Vec2::min).unwrap_or_default());
                    (t.at, t.cap, t.far) = (mean(&p), 2.0, 0.9);
                    t.need = 1.0 / (1.0 + 600.0 * (p.len() as f32 / 3.0 + 3.2e-4 * wide));
                    *v = at.iter().map(|u| u.id).collect();
                }
                // Over once somebody has been there, or it has been seen again.
                Job::Search(o) => {
                    t.over |= !self.lives(*o) || chased.contains(o) || self.ai.groups.iter().any(|g| g.task == t.id && g.told && g.errand == Errand::None);
                    t.need = 1.0 / (1.0 + self.might(*o).0);
                }
                Job::Attack(o) => {
                    let o = *o;
                    t.over = !self.lives(o);
                    t.at = self.leader(o).map_or(t.at, |l| flat(l.pos));
                    t.need = 1.0 / (1.0 + self.might(o).0);
                    t.cap = if o == 0 { toc.over_player } else { toc.over_others } as f32 / 100.0;
                    if plan.is_none() { t.weight = self.worth(team, o); }
                }
                Job::Raid(v) => {
                    v.retain(|id| self.held(team, *id).is_some());
                    let at: Vec<&Unit> = v.iter().filter_map(|id| self.held(team, *id)).collect();
                    let n = at.len() as f32;
                    (t.over, t.siege, t.cap) = (at.is_empty(), true, 1.3 * n);
                    t.need = n / (1.0 + at.iter().map(|u| toughness(u)).sum::<f32>());
                    t.at = mean(&at.iter().map(|u| flat(u.pos)).collect::<Vec<_>>());
                    if plan.is_none() { t.weight = toc.buildings as f32 + 0.5 * toc.target as f32 * at.iter().filter(|u| u.target).count() as f32; }
                }
                Job::Plan { lit, waiting, .. } => {
                    let plan = plan.as_ref().unwrap();
                    let on = self.on(&plan.trigger);
                    // When it goes off again, whoever is on it takes up where it was.
                    if on && !t.live {
                        *waiting = false;
                        if let Some(g) = self.ai.groups.iter_mut().filter(|g| g.task == t.id).min_by_key(|g| g.order) { g.told = false; }
                    }
                    t.live = on;
                    // Some triggers are spent once they go off again.
                    t.over |= *lit && !t.live && self.mission.triggers.iter().any(|g| g.name == plan.trigger && g.kind == When::FollowsOnce);
                    *lit |= t.live;
                }
            }
        }
        // The player goes where the player likes, so others leave what is near the
        // player's group to it, and all that has no place in equal parts.
        for t in tasks.iter_mut() {
            t.share = match player { Some(here) if t.live && !t.over && t.job != Job::Idle => ((1562.5 - (t.far * blocks(here - t.at)).max(78.125)) / 1484.375).max(0.0), _ => 0.0 };
        }
        let sum: f32 = tasks.iter().map(|t| t.share).sum();
        if sum > 1.0 { for t in tasks.iter_mut() { t.share /= sum; } }
        // New enemies in sight.
        for o in (0..self.ai.groups.len()).rev() {
            if self.ai.groups[o].team == team || tasks.iter().any(|t| !t.over && t.job == Job::Attack(o)) || !self.spotted(team, o) { continue; }
            let mut t = self.task(Job::Attack(o), self.worth(team, o));
            t.at = self.leader(o).map_or(Vec2::ZERO, |l| flat(l.pos));
            t.need = 1.0 / (1.0 + self.might(o).0);
            t.cap = if o == 0 { toc.over_player } else { toc.over_others } as f32 / 100.0;
            tasks.push(t);
        }
        // Whoever is after a group that's out of sight keeps at it; if nobody is,
        // it's looked for instead.
        for k in 0..tasks.len() {
            let Job::Attack(o) = tasks[k].job else { continue };
            if tasks[k].over || self.ai.groups.iter().any(|g| g.task == tasks[k].id) || self.spotted(team, o) { continue; }
            tasks[k].over = true;
            if toc.recon == 0 || tasks.iter().any(|t| t.job == Job::Search(o)) { continue; }
            let mut t = self.task(Job::Search(o), toc.recon as f32);
            (t.at, t.need) = (tasks[k].at, tasks[k].need);
            tasks.push(t);
        }
        // Enemy buildings: which, where, whether marked, worth going for, how tough.
        // Those that will be back soon aren't worth it unless they matter.
        let taken = |tasks: &[Task], id: u32| tasks.iter().any(|t| !t.over && matches!(&t.job, Job::Raid(v) if v.contains(&id)));
        let mut all: Vec<(u32, Vec2, bool, bool, f32)> = self.units.iter().chain(&self.wrecks).filter(|u| u.team != team && u.class != Class::Vehicle && !u.decorative && self.held(team, u.id).is_some())
            .map(|u| (u.id, flat(u.pos), u.target, self.knows(team, u) && (u.target || self.mission.federations[u.team as usize % 3].regen_buildings.is_none()), toughness(u))).collect();
        all.sort_by_key(|b| Reverse(b.0));
        for i in 0..all.len() {
            if !all[i].3 || taken(tasks, all[i].0) { continue; }
            let join = |t: &mut Task, b: &(u32, Vec2, bool, bool, f32)| {
                if t.over || t.at.distance(b.1) >= 1562.5 { return false; }
                let Job::Raid(v) = &mut t.job else { return false };
                if v.len() >= 16 { return false; }
                v.push(b.0);
                let n = v.len() as f32;
                t.at += (b.1 - t.at) / n;
                (t.need, t.cap) = (n / ((n - 1.0) / t.need + b.4), 1.3 * n);
                if b.2 && t.entry.is_none() { t.weight += 0.5 * toc.target as f32; }
                true
            };
            let k = tasks.iter_mut().position(|t| join(t, &all[i])).unwrap_or_else(|| {
                let b = all[i];
                let mut t = self.task(Job::Raid(vec![b.0]), toc.buildings as f32 + if b.2 { 0.5 * toc.target as f32 } else { 0.0 });
                (t.at, t.need, t.cap, t.siege) = (b.1, 1.0 / (1.0 + b.4), 1.3, true);
                tasks.push(t);
                tasks.len() - 1
            });
            // Whatever is near goes with it, known or not.
            for b in &all { if !taken(tasks, b.0) { join(&mut tasks[k], b); } }
            let id = tasks[k].id;
            for g in self.ai.groups.iter_mut().filter(|g| g.task == id) { g.told = false; }
        }
    }

    /// How much a side wants an enemy group gone.
    fn worth(&self, team: u8, o: usize) -> f32 {
        let toc = self.mission.federations[team as usize].tendencies;
        let foe = &self.ai.groups[o];
        if !self.all().any(|u| u.tank() && foe.members.contains(&u.id)) { return toc.vehicles as f32; }
        let at = self.leader(o).map_or(Vec2::ZERO, |l| flat(l.pos));
        let near = |marked: bool| self.units.iter().filter(|b| b.team == team && b.class != Class::Vehicle && !b.decorative && (b.target || !marked)).map(|b| { let d = (flat(b.pos) - at).abs(); d.max_element() + d.min_element() / 3.0 }).fold(f32::MAX, f32::min);
        let f = (near(false) / 1562.5).min(1.0);
        let mut w = toc.defend as f32 * (1.0 - f) + toc.attack as f32 * f + toc.target as f32 * (1.0 - near(true) / 1562.5).max(0.0);
        // Grows for two minutes after a hit and then stops, as in the original. Nobody
        // starts out quite forgiven, either.
        let since = (self.time - foe.last_hit) / 120.0;
        w += toc.vengeance as f32 * (((foe.hits as f32 + 1.0).lnf() + if since <= 1.0 { 2.0 * since } else { 0.0 }) / 7.0).min(1.0);
        if self.all().any(|u| u.target && foe.members.contains(&u.id)) { w += 0.5 * toc.target as f32; }
        w
    }

    /// A group's strength against tanks, and against buildings.
    fn might(&self, g: usize) -> (f32, f32) {
        let q = &self.ai.groups[g];
        let (mut tanks, mut walls, mut any, mut heavy) = (0.0, 0.0, false, false);
        for u in self.all().filter(|u| u.tank() && q.members.contains(&u.id)) {
            // A plate counts unless it has just been hit, whatever is left of it.
            let shield = u.plate * u.rest.iter().filter(|r| **r <= 0.0).count() as f32;
            (tanks, walls) = (tanks + 500.0 + 0.6 * shield, walls + 0.3 * shield);
            for k in ROCKETS..=MINE {
                let Some(s) = armed(u, k) else { continue };
                let (g, n) = (&u.guns[s], u.ammo[s] as f32);
                let hurt = g.damage;
                any |= k <= PLASMA;
                heavy |= k == MISSILE || k == PLASMA;
                match k {
                    ROCKETS => tanks += hurt * n.min(40.0),
                    RAIL => tanks += hurt * g.barrels as f32 * u.capacity() / g.energy,
                    MISSILE => { tanks += 0.5 * hurt * n.min(10.0); walls += hurt * n; }
                    PLASMA => walls += 10.0 * hurt,
                    // Commanders don't reckon with calling in missiles.
                    DESIGNATOR => {}
                    _ => tanks += 0.125 * hurt * n.min(10.0),
                }
            }
        }
        (if any { tanks } else { 0.0 }, if heavy { walls } else { 0.0 })
    }

    /// Moves groups between tasks for as long as it adds enough to the total score.
    fn assign(&mut self, team: u8, tasks: &mut [Task]) {
        // Last come, first served: the original goes through everything backwards.
        let own: Vec<usize> = (1..self.ai.groups.len()).rev().filter(|&g| self.ai.groups[g].team == team && self.lives(g)).collect();
        let idle = tasks[0].weight;
        let named = |t: &Task| t.entry.and_then(|e| { let o = &self.mission.orders[e]; o.group.as_ref().filter(|_| !t.freed || o.fixed).map(|n| (self.ai.groups.iter().position(|g| !t.freed && g.team == team && g.name == *n), o.fixed)) });
        let owners: Vec<_> = tasks.iter().map(named).collect();
        let tanks = |g: usize| self.all().filter(|u| u.tank() && self.ai.groups[g].members.contains(&u.id)).count() as f32;
        // How soon and how well a group could do each task.
        let fit = |g: usize, t: &Task, power: (f32, f32), share: f32| {
            let Some(l) = self.leader(g) else { return (15.0, 0.15f32 as f64) };
            let time = (t.far * blocks(flat(l.pos) - t.at) / l.top_speed().max(1.0)).round_ties_even().max(15.0);
            let c = (share * if t.siege { power.1 } else { power.0 }) as f64 * (0.75 + (125.0 - time as f64).max(0.0) / 480.0) * t.need as f64;
            (time, if c < 0.15 { 0.15f32 as f64 } else { c })
        };
        let power: Vec<(f32, f32)> = own.iter().map(|&g| self.might(g)).collect();
        let odds: Vec<Vec<(f32, f64)>> = tasks.iter().map(|t| own.iter().zip(&power).map(|(&g, &p)| fit(g, t, p, 1.0)).collect()).collect();
        let armed: Vec<bool> = own.iter().map(|&g| tanks(g) > 0.0).collect();
        let count = |g: usize| self.all().filter(|u| self.ai.groups[g].members.contains(&u.id)).count() as f32;
        let size: Vec<f32> = own.iter().map(|&g| count(g)).collect();
        let player: Vec<Option<((f32, f64), f32)>> = if self.ai.groups[0].team != team || !self.lives(0) { vec![None; tasks.len()] } else {
            let (p, n) = (self.might(0), count(0));
            tasks.iter().map(|t| Some((fit(0, t, p, t.share), n))).collect()
        };
        let foes: Vec<f32> = tasks.iter().map(|t| if let Job::Attack(o) = t.job { count(o) } else { 0.0 }).collect();
        // Plans whose own group is gone may take another, if they allow it.
        let taken = |k: usize| owners[k].filter(|(g, fixed)| *fixed || g.is_none_or(|g| self.lives(g)));
        // Worked out finely, but kept coarsely, as the original does it. That decides
        // which of several equals gets the job.
        const TENTH: f64 = 0.1f32 as f64;
        let score = |k: usize, on: &[usize], but: Option<usize>, and: Option<usize>| -> f64 {
            let t = &tasks[k];
            let (weight, v) = (t.weight as f64, || on.iter().copied().filter(|&g| Some(g) != but).chain(and));
            let heads = || v().map(|i| size[i]).sum::<f32>() as f64;
            match t.job { Job::Idle => return heads() * weight * TENTH, Job::Roam => return heads() * weight * 0.2f32 as f64, _ => {} }
            if let Some((g, _)) = taken(k) { return if g.is_some() && v().any(|i| Some(own[i]) == g) { 3.0 } else { 0.0 }; }
            let (mut n, mut sum, mut time, mut least, mut mine) = (0.0f64, 0.0f32, 0.0f64, f64::MAX, 0.0f32);
            for (o, tanks) in v().map(|i| (odds[k][i], size[i])).chain(player[k]) { n += 1.0; sum = (o.1 + sum as f64) as f32; time += o.0 as f64; least = least.min(o.0 as f64); mine += tanks; }
            if n == 0.0 { return 0.0; }
            if let Job::Attack(_) = t.job { if foes[k] == 0.0 { return 0.0; } sum = (0.25 * sum as f64 + 0.75 * mine as f64 / foes[k] as f64) as f32; }
            (sum.min(t.cap) as f64 - (n - 1.0) * TENTH + 2.0 * n / time + 10.0 / least).max(0.0) * weight
        };
        let bound: Vec<Option<f32>> = own.iter().map(|&g| (0..tasks.len()).filter(|&k| matches!(owners[k], Some((Some(o), _)) if o == g)).map(|k| tasks[k].weight).reduce(f32::max)).collect();
        let allowed = |i: usize, k: usize| {
            let t = &tasks[k];
            if !t.live { return false; }
            if armed[i] && (if t.siege { power[i].1 } else { power[i].0 }) == 0.0 { return false; }
            if let Some((g, _)) = taken(k) { return g == Some(own[i]); }
            if (t.weight < idle && !matches!(t.job, Job::Plan { .. })) || armed[i] == (t.job == Job::Roam) { return false; }
            if t.job == Job::Roam { return true; }
            bound[i].is_none_or(|w| t.weight > w)
        };
        // Everyone is somewhere: resting, if not on a task that still stands.
        let mut at: Vec<usize> = own.iter().map(|&g| tasks.iter().position(|t| t.id == self.ai.groups[g].task).unwrap_or(0)).collect();
        for i in 0..own.len() { if at[i] != 0 && !allowed(i, at[i]) { at[i] = 0; } }
        let sorted = |at: &[usize]| { let mut v = vec![vec![]; tasks.len()]; for (i, &k) in at.iter().enumerate() { v[k].push(i); } v };
        for _ in 0..20 {
            let (mut trial, mut moved, mut hole) = (at.clone(), vec![false; own.len()], None);
            let now: Vec<f32> = { let on = sorted(&trial); (0..tasks.len()).map(|k| score(k, &on[k], None, None) as f32).collect() };
            // A move that doesn't pay by itself may do so once others fill the gap.
            let pays = loop {
                let on = sorted(&trial);
                let leave: Vec<f32> = (0..own.len()).map(|i| if moved[i] { 0.0 } else { let from = trial[i]; (score(from, &on[from], Some(i), None) - now[from] as f64) as f32 }).collect();
                let mut best: Option<(f32, usize, usize)> = None;
                for k in (0..tasks.len()).filter(|&k| hole.is_none_or(|h| h == k)) {
                    let mut most: Option<(f32, usize)> = None;
                    for i in (0..own.len()).filter(|&i| !moved[i] && trial[i] != k) {
                        if !allowed(i, k) { continue; }
                        let d = score(k, &on[k], None, Some(i)) - now[k] as f64 + leave[i] as f64;
                        if most.is_none_or(|b| d > b.0 as f64) { most = Some((d as f32, i)); }
                    }
                    if let Some((d, i)) = most && best.is_none_or(|b| d > b.0) { best = Some((d, i, k)); }
                }
                let Some((_, i, k)) = best else { break false };
                hole = Some(trial[i]);
                (trial[i], moved[i]) = (k, true);
                let on = sorted(&trial);
                let gain: f64 = (0..tasks.len()).filter(|&k| on[k].iter().any(|&i| moved[i]) || moved.iter().enumerate().any(|(i, m)| *m && at[i] == k)).map(|k| (score(k, &on[k], None, None) - now[k] as f64) as f32 as f64).sum();
                if gain > 0.05 { break true; }
            };
            if !pays { break; }
            at = trial;
        }
        // They carry on with what they were doing until they're told otherwise.
        let new: Vec<(usize, u32)> = own.iter().zip(&at).map(|(&g, &k)| (g, tasks[k].id)).filter(|n| self.ai.groups[n.0].task != n.1).collect();
        for (g, id) in new {
            let armed = self.all().any(|u| u.tank() && self.ai.groups[g].members.contains(&u.id));
            self.ai.made += 1;
            let made = self.ai.made;
            let q = &mut self.ai.groups[g];
            (q.task, q.fights, q.told, q.order) = (id, armed, false, made);
        }
    }

    /// Has a task tell its groups what to do next, once each unless there is more to
    /// it. `chased` lists the enemy groups the side is after.
    fn brief(&mut self, team: u8, t: &mut Task, groups: &[usize], chased: &[(usize, Vec2)]) {
        let resting = |w: &Self, g: usize| w.ai.groups[g].errand == Errand::None;
        let once = |w: &mut Self, e: Errand| for &g in groups { if !w.ai.groups[g].told { w.ai.groups[g].told = true; w.send(g, e.clone()); } };
        match &t.job {
            // Resting means going home.
            Job::Idle => once(self, Errand::Land),
            Job::Search(_) => once(self, Errand::Fly(vec![t.at])),
            Job::Attack(o) => once(self, Errand::Hunt(*o)),
            Job::Raid(v) => once(self, Errand::Raze(v.clone())),
            Job::Roam => {
                let all: Vec<(Vec2, bool)> = self.units.iter().map(|u| (u, true)).chain(self.wrecks.iter().chain(&self.ruins).map(|u| (u, false)))
                    .filter(|(u, _)| u.team == team && u.class != Class::Vehicle && !u.decorative).map(|(u, up)| (flat(u.pos) + Vec2::X * u.radius, up)).collect();
                let up: Vec<(Vec2, bool)> = all.iter().copied().filter(|b| b.1).collect();
                if all.len() < 2 { return; }
                let to = if up.len() < 2 { all } else { up };
                for &g in groups {
                    if self.ai.groups[g].told && (!resting(self, g) || self.time - self.ai.groups[g].free < 10.0) { continue; }
                    self.ai.groups[g].told = true;
                    let k = (self.random() * to.len() as f32) as usize;
                    self.send(g, Errand::Fly(vec![to[k].0]));
                }
            }
            Job::Patrol(v) => {
                let (v, at) = (v.clone(), t.at);
                let count = |w: &Self, g: usize| w.all().filter(|u| w.ai.groups[g].members.contains(&u.id)).count();
                // Sees off whatever comes near, shared out evenly.
                let near: Vec<(usize, Vec2)> = chased.iter().copied().filter(|o| o.1.distance(at) < 2812.5).take(16).collect();
                let on = |w: &Self, g: usize| if let Errand::Hunt(o) = w.ai.groups[g].errand { near.iter().position(|n| n.0 == o) } else { None };
                let mut sent = vec![0; near.len()];
                for &g in groups { if let Some(k) = on(self, g) { sent[k] += count(self, g); } }
                for &g in groups {
                    if !near.is_empty() && self.might(g).0 > 0.0 {
                        let (n, old) = (count(self, g), on(self, g));
                        if let Some(k) = old { if n >= sent[k] { continue; } sent[k] -= n; }
                        let here = self.leader(g).map_or(at, |l| flat(l.pos));
                        let pick = (0..near.len()).filter(|&k| sent[k] <= count(self, near[k].0) * 3 / 2).min_by(|&a, &b| sent[a].cmp(&sent[b]).then(blocks(near[a].1 - here).total_cmp(&blocks(near[b].1 - here))));
                        if let Some(k) = pick {
                            sent[k] += n;
                            if old != pick { self.ai.groups[g].told = true; self.send(g, Errand::Hunt(near[k].0)); }
                            continue;
                        }
                    }
                    if self.ai.groups[g].told && !resting(self, g) && !matches!(self.ai.groups[g].errand, Errand::Hunt(_)) { continue; }
                    let all: Vec<(Vec2, bool)> = v.iter().filter_map(|id| self.unit(*id)).map(|u| (flat(u.pos), u.target)).collect();
                    let marked: Vec<(Vec2, bool)> = all.iter().copied().filter(|b| b.1).collect();
                    let from = if !marked.is_empty() && self.random() < 0.5 { marked } else { all };
                    if from.is_empty() { continue; }
                    let b = from[(self.random() * from.len() as f32) as usize].0;
                    let off = (vec2(self.random(), self.random()) * 2.0 - 1.0) * 781.25;
                    let mut p = vec3(b.x + off.x, 0.0, b.y + off.y);
                    self.terrain.clamp(&mut p);
                    self.ai.groups[g].told = true;
                    self.send(g, Errand::Fly(vec![flat(p)]));
                }
            }
            // Only the first to come is led; any other just stays with it.
            Job::Plan { .. } => self.follow_plan(t, groups[0]),
        }
    }

    /// The next step of a plan, if its group is ready for one. A group that has just
    /// come to it takes up the step it is at.
    fn follow_plan(&mut self, t: &mut Task, g: usize) {
        let entry = self.mission.orders[t.entry.unwrap()].clone();
        let steps = self.mission.plans.get(&entry.plan).cloned().unwrap_or_default();
        let Job::Plan { step, since, waiting, docile, .. } = &mut t.job else { return };
        if self.ai.groups[g].told {
            if self.ai.groups[g].errand != Errand::None { return; }
            if *waiting && let Some(c) = steps.get(*step) {
                let done = match c.args.first() { None => self.time - *since > 86400.0, Some(a) => a.parse::<f32>().map_or_else(|_| self.on(a), |s| self.time - *since >= s) };
                if !done { return; }
            }
        }
        *waiting = false;
        for _ in 0..=steps.len() * 2 {
            if std::mem::replace(&mut self.ai.groups[g].told, true) { *step = step.wrapping_add(1); }
            let Some(c) = steps.get(*step) else {
                // Triggers that stay on run a plan once; others start it over. Either
                // way it has now been finished, and its own group is let go.
                *step = 0;
                (t.live, t.freed) = (false, true);
                t.over |= self.mission.triggers.iter().find(|t| t.name == entry.trigger).is_none_or(|t| matches!(t.kind, When::Once | When::FollowsOnce));
                self.finished.insert(entry.plan);
                return;
            };
            let e = match c.call.as_str() {
                "Repeat" => { *step = usize::MAX; continue; }
                "Wait" => { (*waiting, *since) = (true, self.time); Some(Errand::None) }
                "FightBack" => { *docile = c.args.first().is_some_and(|a| a == "0"); continue; }
                // Whatever isn't there is passed over.
                _ => self.errand(entry.team, c),
            };
            if let Some(e) = e {
                let calm = *docile;
                self.send(g, e);
                self.ai.groups[g].fights = !calm;
                return;
            }
        }
    }
    /// A plan's command, if what it is about exists, or as far as its side knows
    /// still stands.
    fn errand(&self, team: u8, c: &Condition) -> Option<Errand> {
        let a = c.args.first().map(String::as_str);
        let names = |n: &str| c.args.iter().any(|a| matches(a, n));
        let buildings = || {
            let mut v: Vec<u32> = self.units.iter().chain(&self.wrecks).filter(|u| u.class != Class::Vehicle && names(&u.name) && self.held(team, u.id).is_some()).map(|u| u.id).collect();
            v.sort_unstable();
            (!v.is_empty()).then_some(v)
        };
        let group = || (0..self.ai.groups.len()).find(|&g| names(&self.ai.groups[g].name) && self.lives(g));
        let on = |plan: &str| self.ai.tasks.iter().flatten().filter(|t| t.entry.is_some_and(|e| self.mission.orders[e].plan == plan)).find_map(|t| (0..self.ai.groups.len()).find(|&g| self.ai.groups[g].task == t.id && self.lives(g)));
        match c.call.as_str() {
            "Land" => Some(Errand::Land),
            "FlyAlong" => self.mission.paths.get(a?).filter(|p| !p.is_empty()).map(|p| Errand::Fly(p.iter().map(|p| to_engine(*p)).collect())),
            // A building is flown to whether or not it still stands.
            "FlyTo" => {
                let b = self.units.iter().chain(&self.wrecks).chain(&self.ruins).find(|u| Some(u.name.as_str()) == a && u.class != Class::Vehicle);
                Some(Errand::Fly(vec![match b { Some(b) => flat(b.pos) + Vec2::X * b.radius, None => flat(self.place(a?)?) }]))
            }
            "DestroyInstallation" => buildings().map(Errand::Raze),
            "ProtectInstallation" => buildings().map(Errand::Keep),
            "DestroyGroup" => group().map(Errand::Hunt),
            "ProtectGroup" => group().map(Errand::Shield),
            "DestroyPlanGroup" => on(a?).map(Errand::Hunt),
            "ProtectPlanGroup" => on(a?).map(Errand::Shield),
            _ => None,
        }
    }

    // ---- Finding the way ---------------------------------------------------------

    /// The side of a search square. The grid is 128 squares wide, or less.
    fn square(&self) -> f32 { 2.0 * CELL * self.terrain.w.max(self.terrain.h).div_ceil(256) as f32 }
    fn grid(&self) -> (i32, i32) { let s = self.square() / CELL; ((self.terrain.w as f32 / s).ceil() as i32, (self.terrain.h as f32 / s).ceil() as i32) }
    fn cell_at(&self, p: Vec2) -> (i32, i32) { let (n, s) = (self.grid(), self.square()); ((((p.x - self.terrain.x0) / s).round() as i32).clamp(0, n.0 - 1), (((p.y - self.terrain.z0) / s).round() as i32).clamp(0, n.1 - 1)) }
    fn cell_pos(&self, c: (i32, i32)) -> Vec2 { vec2(self.terrain.x0, self.terrain.z0) + vec2(c.0 as f32, c.1 as f32) * self.square() }
    fn danger(&self, team: u8, c: (i32, i32)) -> u32 { self.ai.danger[team as usize].at.get(&((c.1 * self.grid().0 + c.0) as u32)).map_or(0, |d| (*d).min(255)) }

    /// Keeps a side's map of enemy bunkers up to date.
    fn chart(&mut self, team: u8) {
        let known: Vec<(u32, Vec3)> = self.units.iter().chain(&self.wrecks).filter(|u| u.class == Class::Turret && u.team != team && self.knows(team, u)).map(|u| (u.id, u.centre())).collect();
        if known == self.ai.danger[team as usize].known { return; }
        let mut d = std::mem::take(&mut self.ai.danger[team as usize]);
        for b in d.known.iter().filter(|b| !known.contains(b)) {
            self.overlook(b.0, b.1);
            for &(c, bad) in &self.ai.shares[&b.0].1 {
                if let Some(v) = d.at.get_mut(&c) { *v -= bad; if *v == 0 { d.at.remove(&c); } }
            }
        }
        for b in known.iter().filter(|b| !d.known.contains(b)) {
            self.overlook(b.0, b.1);
            for &(c, bad) in &self.ai.shares[&b.0].1 { *d.at.entry(c).or_default() += bad; }
        }
        (d.known, d.edition) = (known, d.edition + 1);
        self.ai.danger[team as usize] = d;
    }
    fn overlook(&mut self, id: u32, from: Vec3) {
        if self.ai.shares.get(&id).is_none_or(|s| s.0 != from) { let share = self.threat(from); self.ai.shares.insert(id, (from, share)); }
    }
    /// Looks around from every bunker. It takes a while, so it's best done while
    /// loading; otherwise the first step does it.
    pub fn scout(&mut self) {
        let all: Vec<(u32, Vec3)> = self.units.iter().filter(|u| u.class == Class::Turret).map(|u| (u.id, u.centre())).collect();
        for (id, from) in all { self.overlook(id, from); }
    }
    /// What one bunker can see: less with distance, to under a third at its reach.
    fn threat(&self, from: Vec3) -> Vec<(u32, u32)> {
        let mut out = vec![];
        let (n, c, r) = (self.grid(), self.cell_at(flat(from)), (960.0 / self.square()).ceil() as i32);
        for y in (c.1 - r).max(0)..=(c.1 + r).min(n.1 - 1) { for x in (c.0 - r).max(0)..=(c.0 + r).min(n.0 - 1) {
            let p = self.cell_pos((x, y));
            let d = p.distance(flat(from)) / 960.0;
            let bad = if (x, y) == c { 160 } else if d <= 1.0 && self.open(vec3(p.x, self.terrain.height(p.x, p.y) + 31.0, p.y), from) { (160.0 * (1.0 - 0.7 * d)) as u32 } else { 0 };
            if bad > 0 { out.push(((y * n.0 + x) as u32, bad)); }
        } }
        out
    }

    /// Sets out to find the easiest way over the hills and round known bunkers.
    fn quest(&self, me: &Unit, to: Vec2) -> Quest {
        let (n, start, end) = (self.grid(), self.cell_at(flat(me.pos)), self.cell_at(to));
        let all = (n.0 * n.1) as usize;
        let mut q = Quest { begun: self.tick / TICK, from: flat(me.pos), start, end, team: me.team, wary: me.skill >= -3, danger: None, cost: vec![u32::MAX; all], came: vec![8; all], ground: vec![f32::NAN; all], queue: BinaryHeap::new(), tried: 0, done: false };
        q.cost[(start.1 * n.0 + start.0) as usize] = 0;
        // Any estimate will do for the first, which is alone.
        q.queue.push(Reverse((0, 0, start)));
        q
    }
    /// Goes on until this many squares have been tried in all, or it's done.
    fn seek(&self, q: &mut Quest, limit: u64) {
        let (n, end, square) = (self.grid(), q.end, self.square());
        let at = |c: (i32, i32)| (c.1 * n.0 + c.0) as usize;
        let Quest { cost, came, queue, tried, done, danger, ground, .. } = q;
        // Looking up the height of the ground is slow, and squares come up again.
        let mut ground = |c: (i32, i32)| { let h = &mut ground[at(c)]; if h.is_nan() { let p = self.cell_pos(c); *h = self.terrain.rough(p.x, p.y); } *h };
        let left = |c: (i32, i32)| { let (x, y) = ((c.0 - end.0).unsigned_abs(), (c.1 - end.1).unsigned_abs()); 256 * x.max(y) + 106 * x.min(y) };
        while !*done && *tried < limit {
            let Some(Reverse((_, so_far, c))) = queue.pop() else { *done = true; break };
            if so_far > cost[at(c)] { continue; }
            *tried += 1;
            if c == end { *done = true; break; }
            let h = ground(c);
            for (k, s) in STEPS.iter().enumerate() {
                let d = (c.0 + s.0, c.1 + s.1);
                if d.0 < 0 || d.1 < 0 || d.0 >= n.0 || d.1 >= n.1 { continue; }
                let slant = if k < 4 { 1.0 } else { std::f32::consts::SQRT_2 };
                // Slopes beyond 15 degrees cost more, up to four times at 40.
                let steep = ((((ground(d) - h) / (slant * square)).atanf().to_degrees() - 15.0) / 25.0).clamp(0.0, 1.0);
                let bad = if !q.wary { 0 } else if let Some(m) = danger { m[at(d)] as u32 } else { self.danger(q.team, d) };
                // Eighths, to keep whole numbers.
                let new = so_far + (8.0 * (32.0 * slant * (1.0 + 3.0 * steep) + bad as f32)) as u32;
                if new < cost[at(d)] { cost[at(d)] = new; came[at(d)] = k as u8; queue.push(Reverse((new + left(d), new, d))); }
            }
        }
    }
    /// The way that was found, ending at `to`.
    fn way(&self, q: &Quest, to: Vec2) -> Vec<Vec2> {
        let n = self.grid();
        let (mut way, mut c) = (vec![to], q.end);
        while c != q.start {
            let Some(s) = STEPS.get(q.came[(c.1 * n.0 + c.0) as usize] as usize) else { break };
            c = (c.0 - s.0, c.1 - s.1);
            if c != q.start { way.push(self.cell_pos(c)); }
        }
        way.reverse();
        way
    }
    /// Goes on with a pilot's search as far as it should be by now. Like the
    /// original's, it takes 1000 squares at each decision, so none holds up the game.
    fn ponder(&self, p: &mut Pilot, all: bool) {
        let Some(mut q) = p.quest.take() else { return };
        let limit = if all { u64::MAX } else { ((self.tick / TICK).saturating_sub(q.begun) / 4 + 1) * 1000 };
        self.seek(&mut q, limit);
        if !q.done {
            // What is learnt meanwhile is for the next search.
            if q.danger.is_none() { let n = self.grid(); q.danger = Some((0..n.0 * n.1).map(|i| self.danger(q.team, (i % n.0, i / n.0)) as u8).collect()); }
            p.quest = Some(q);
            return;
        }
        p.ready = q.begun + q.tried / 1000 * 4;
        // It may have been called off.
        if !p.route.is_empty() { p.route = self.way(&q, p.to); p.began = q.from.distance(p.route[0]); }
    }
    /// Finishes every search. Pilots still wait as long, so nothing else changes;
    /// needed before saving, which leaves searches out.
    pub fn settle(&mut self) {
        let mut pilots = std::mem::take(&mut self.ai.pilots);
        for p in pilots.values_mut() { self.ponder(p, true); }
        self.ai.pilots = pilots;
    }

    fn go(&self, me: &Unit, p: &mut Pilot, to: Vec2, close: f32) {
        let here = flat(me.pos);
        // A goal that shifts a little, far away, can wait until it's nearer.
        if !p.route.is_empty() && here.distance(to) >= 4.0 * p.to.distance(to) { p.next = Some(to); return; }
        p.next = None;
        (p.to, p.close, p.there, p.ready, p.quest, p.off) = (to, close, false, 0, None, true);
        let (a, b) = (self.cell_at(here), self.cell_at(to));
        if here.distance(to) <= 640.0 || (a.0 - b.0).abs().max((a.1 - b.1).abs()) <= 1 { p.route = vec![to]; }
        else {
            // Until the way is found, only the goal.
            (p.route, p.chart, p.quest) = (vec![to], self.ai.danger[me.team as usize].edition, Some(Box::new(self.quest(me, to))));
            self.ponder(p, false);
            return;
        }
        p.began = here.distance(p.route[0]);
    }
    /// How near a point on the way counts as reached.
    fn pass(&self, p: &Pilot) -> f32 { if p.route.len() == 1 { p.close } else { self.square() * std::f32::consts::FRAC_1_SQRT_2 } }

    /// Follows the way to the goal.
    fn steer(&self, me: &Unit, p: &mut Pilot, t: u64) -> Intent {
        let here = flat(me.pos);
        let mut c = Intent::default();
        if let Some(n) = p.next && here.distance(n) < 4.0 * p.to.distance(n) { p.route.clear(); let close = p.close; self.go(me, p, n, close); }
        self.ponder(p, false);
        let thinks = |p: &Pilot| p.quest.is_some() || self.tick / TICK < p.ready;
        if thinks(p) { c.drive.y = BRAKE; return c; }
        if t.is_multiple_of(32) && p.route.len() > 1 && p.chart != self.ai.danger[me.team as usize].edition { let (to, close) = (p.to, p.close); p.route.clear(); self.go(me, p, to, close); if thinks(p) { c.drive.y = BRAKE; return c; } }
        let next = |p: &mut Pilot, n: usize| { p.route.drain(..n); p.began = p.route.first().map_or(0.0, |w| w.distance(here)); };
        let off = std::mem::take(&mut p.off);
        while let Some(w) = p.route.first().filter(|_| !off) {
            if w.distance(here) > self.pass(p) { break; }
            // At the old goal, it goes on to where that has shifted.
            if p.route.len() == 1 && let Some(n) = p.next { p.route.clear(); let close = p.close; self.go(me, p, n, close); p.off = false; break; }
            p.there = p.route.len() == 1;
            next(p, 1);
        }
        // Cuts corners when that still passes near enough to every point.
        if p.route.len() > 1 && t.is_multiple_of(8) && let Some(k) = [2, 1].into_iter().find(|&k| k < p.route.len() && self.sweeps(me, &p.route[..=k])) { next(p, k); }
        // Past it and drawing away: on to the next, or back to the goal.
        if p.route.first().is_some_and(|w| w.distance(here) > p.began + self.pass(p)) { let last = p.route.len() == 1; next(p, !last as usize); }
        let Some(&w) = p.route.first() else { return c };
        let d = w - here;
        if let Some(turn) = veer(d, flat(me.vel), me.yaw, me.top_speed(), self.pass(p)) { (c.drive.y, c.aim_rate.x) = (1.0, turn); }
        else { (c.drive.y, c.aim_rate.x) = (BRAKE, d.dot(flat(right(me.yaw))).signum()); }
        c
    }
    /// Whether making for the last of these points still takes in the others.
    fn sweeps(&self, me: &Unit, way: &[Vec2]) -> bool {
        let (aim, rest) = way.split_last().unwrap();
        let (near, top) = (self.square() * std::f32::consts::FRAC_1_SQRT_2, me.top_speed());
        let (mut at, mut vel, mut yaw, mut done, mut last) = (flat(me.pos), flat(me.vel), me.yaw, 0, f32::MAX);
        for _ in 0..300 {
            let far = at.distance(*aim);
            if far > last { return false; }
            last = far;
            while done < rest.len() && at.distance(rest[done]) < 0.8 * near { done += 1; }
            if done == rest.len() { return true; }
            let Some(turn) = veer(*aim - at, vel, yaw, top, near) else { return false };
            yaw -= turn * 0.218;
            vel = (vel * 0.978 + nose(yaw) * top * 0.05).clamp_length_max(top);
            at += vel * 0.1;
        }
        false
    }

    // ---- Pilots ------------------------------------------------------------------

    /// A pilot's skill, which harder settings raise for the player's enemies and
    /// lower for the player's side.
    fn skill(&self, u: &Unit) -> i32 { let by = [-5, -3, 0, 2, 5][self.difficulty]; u.skill + if u.team == self.units[0].team { -by } else { by } }

    /// Whether a wingman is about to run into another of the player's group.
    fn crowded(&self, me: &Unit) -> bool {
        me.wingman && flat(me.vel).length() > 15.6 && self.out(0).any(|o| {
            let (d, v) = (flat(o.pos - me.pos), flat(o.vel - me.vel));
            let when = (-d.dot(v) / v.length_squared().max(1e-3)).clamp(0.0, 80.0);
            o.id != me.id && v.length() >= 15.6 && (d + v * when).length() < me.radius + o.radius
        })
    }

    /// The controls for one vehicle, its target, and its weapon.
    pub(super) fn think(&mut self, i: usize) -> (Intent, Option<u32>, usize) {
        let u = &self.units[i];
        let (id, t, slot) = (u.id, self.tick / TICK + u.id as u64, u.slot);
        if self.rules.enemies_still && u.team != self.units[0].team { return (Intent::default(), None, slot); }
        if u.dock.is_none() && u.tank() && u.leaving <= 0.0 && let Some(Duty::Land(b)) = self.ai.pilots.get(&id).map(|p| p.duty) { self.call_door(i, b); }
        // Going in, it does nothing else, whatever it's told meanwhile.
        if self.units[i].dock.is_some() {
            self.units[i].active = false;
            return (self.dock(i), None, slot);
        }
        let mut p = self.ai.pilots.remove(&id).unwrap_or_default();
        let out = if self.tick % TICK == 1 && t.is_multiple_of(4) { self.decide(i, &mut p, t) }
            // The trigger is let go, all else stays as it was.
            else { (Intent { drive: p.drive, aim_rate: p.turn, lift: p.lift, ..Default::default() }, None, if p.since == 0 { slot } else { p.slot }) };
        let mut out = out;
        // Wingmen climb out of each other's way, and look out for that all the time.
        if self.tick % TICK == 1 && self.crowded(&self.units[i]) { (p.lift, p.turn) = (1.0, Vec2::ZERO); (out.0.lift, out.0.aim_rate) = (1.0, Vec2::ZERO); }
        let u = &mut self.units[i];
        // Quiet unless attacking or on watch; the clumsiest never think of it.
        u.active = u.gear[2] > 0 && (u.skill <= -7 || p.state == State::Charge || matches!(p.duty, Duty::Sentry(_)));
        self.ai.pilots.insert(id, p);
        out
    }

    fn duty(&self, u: &Unit, p: &mut Pilot) -> Duty {
        if !u.wingman { return p.duty; }
        let order = self.orders.get(&u.id);
        // Whoever comes back into formation starts afresh.
        if order.is_some() { p.wing = Command::FireAtWill; }
        match order { Some(Order::FlyTo(at)) => Duty::There(flat(*at)), Some(Order::Sentry(at)) => Duty::Sentry(flat(*at)), Some(Order::Attack(id)) => Duty::Attack(*id), None => Duty::Wing(p.wing) }
    }

    /// What a pilot may pick from, and whether it's time for buildings.
    fn contacts(&self, me: &Unit, p: &Pilot) -> (Vec<Contact>, bool) {
        let look = |id: u32, weight: f32| self.held(me.team, id).map(|f| Contact { id, weight, cells: flat(f.pos).distance(flat(me.pos)) / CELL, clear: self.spots(me, f), building: f.class != Class::Vehicle });
        let mut v: Vec<Contact> = if matches!(p.duty, Duty::Wait | Duty::Go(_) | Duty::Land(_)) { vec![] } else { self.marks(p.group).into_iter().filter_map(|m| look(m.0, m.1)).collect() };
        let siege = match p.duty {
            Duty::Fight | Duty::Close => v.iter().any(|c| c.building) && !v.iter().any(|c| !c.building && c.clear && c.cells < 30.0),
            Duty::Attack(id) => {
                let calm = !v.iter().any(|c| c.id != id && c.cells < 30.0);
                v.retain(|c| c.id != id && c.cells < 75.0);
                let first = self.unit(id).filter(|f| apart(me, f) < 1440.0 || (p.state == State::Raze && p.foe == Some(id))).and_then(|_| look(id, 1.0));
                let siege = calm && first.as_ref().is_some_and(|c| c.building);
                v.splice(0..0, first);
                siege
            }
            Duty::There(_) | Duty::Sentry(_) => { v.retain(|c| c.cells < 75.0); false }
            Duty::Wing(c) => {
                let q = &self.ai.groups[p.group];
                v.retain(|c| self.unit(c.id).is_some_and(|f| apart(self.player(), f) <= 1600.0));
                if c == Command::CoverMe { for c in v.iter_mut().filter(|c| !c.building) { c.weight = q.bites.iter().find(|b| b.0 == c.id).map_or(0.0, |b| (2.3 - (self.time - b.1) / 15.0).max(0.0)); } }
                let first = if c == Command::GroupFire { self.target.filter(|&id| self.unit(id).is_some_and(|f| f.team != me.team)).and_then(|id| look(id, 2.0)) } else { None };
                if let Some(f) = &first { let id = f.id; v.retain(|c| c.id != id); }
                let siege = first.as_ref().is_some_and(|c| c.building);
                v.splice(0..0, first);
                siege
            }
            _ => false,
        };
        (v, siege)
    }

    /// Whether no hill stands between a pilot and something it knows of.
    fn spots(&self, me: &Unit, f: &Unit) -> bool { self.open(me.pos, seat(f)) }

    /// The state that scores best, and its target.
    fn choose(&self, me: &Unit, p: &Pilot) -> (State, Option<u32>) {
        let (list, siege) = self.contacts(me, p);
        let mut best = (State::Wait, 0.007, None);
        let mut put = |s: State, score: f32, foe: Option<u32>| if score > best.1 { best = (s, score, foe); };
        let drift = |to: Vec2, wide: f32| 0.3 + (to.distance(flat(me.pos)) - wide) / 1333.3;
        if let Some(l) = self.unit(self.ai.groups[p.group].lead).filter(|l| l.id != me.id) {
            let leash = 4.0 * ((apart(me, l) - 240.0) / 400.0).clamp(0.0, 1.0);
            match p.duty {
                Duty::Go(_) => put(State::Follow, 1.0, None),
                Duty::Wing(c) => put(State::Follow, if list.is_empty() || c == Command::CeaseFire { 3.0 } else { leash }, None),
                Duty::Fight if !siege => put(State::Follow, leash, None),
                _ => {}
            }
        } else if let Duty::Go(_) = p.duty { put(State::Move, 1.0, None); }
        match p.duty {
            Duty::Land(_) => put(State::Land, 1.0, None),
            Duty::Close => if let Some((at, wide)) = self.objective(p.group) { put(State::Stay, 0.3 + (at.distance(me.pos) - wide) / 1333.3, None); },
            Duty::There(_) => put(State::There, 2.0, None),
            Duty::Sentry(at) => put(State::There, drift(at, 0.0), None),
            Duty::Attack(id) if list.first().is_none_or(|c| c.id != id) => put(State::Approach, 2.0, Some(id)),
            _ => {}
        }
        let top = |v: &mut dyn Iterator<Item = (f32, f32, u32)>| v.max_by(|a, b| a.0.total_cmp(&b.0));
        if siege {
            if let Some(c) = top(&mut list.iter().filter(|c| c.building).map(|c| (c.weight - 0.02 * c.cells + if c.clear { 0.6 } else { 0.0 }, 0.0, c.id))) { put(State::Raze, 0.7, Some(c.2)); }
            return (best.0, best.2);
        }
        if let Some(c) = top(&mut list.iter().filter(|c| !c.building).map(|c| (c.weight + 0.7 - 0.05 * c.cells, c.weight + 0.7, c.id))) { put(State::Charge, c.1, Some(c.2)); }
        // Plates by what is left of them: front, back, left, right.
        let left = me.armour.map(|a| if me.plate > 0.0 { a / me.plate } else { 1.0 });
        let plasma = |u: &Unit| armed(u, PLASMA).is_some();
        let tanks = || list.iter().filter_map(|c| self.unit(c.id).filter(|f| f.tank()).map(|f| (c, f)));
        // Backs away from a tank that faces it, keeping its front to it.
        let back = top(&mut tanks().filter_map(|(c, f)| {
            let brute = !plasma(me) && plasma(f);
            let (a, b) = (1.0 - 0.05 * c.cells, 1.0 - nose(f.yaw).angle_to(flat(me.pos - f.pos)).abs() / std::f32::consts::FRAC_PI_2);
            ((brute || c.clear) && a >= 0.0 && b >= 0.0).then_some((c.weight + 0.6 + a.min(b) + if brute { 1.0 } else { 0.0 }, if brute { 1.0 } else { 0.0 }, c.id))
        }));
        if let Some((score, brute, id)) = back && (brute > 0.0 || left[1..].iter().any(|r| *r <= 0.3)) && (left[0] > 0.0 || left[1] <= 0.0) { put(State::BackOff, score, Some(id)); }
        if let Some(c) = top(&mut tanks().filter(|(c, _)| c.cells <= 34.0).map(|(c, _)| (c.weight + 0.75 - 0.05 * c.cells, c.weight + 0.75, c.id))) {
            // Fifteen seconds of running away is all a pilot gets.
            let weak = left.iter().any(|r| *r > 0.0 && *r <= 0.3) && p.fled <= p.stood && p.fled <= 150;
            put(State::Flee, if weak { c.1 } else { 0.014 }, Some(c.2));
        }
        (best.0, best.2)
    }

    /// One decision, every four ticks: what to do, and the controls for it.
    fn decide(&mut self, i: usize, p: &mut Pilot, t: u64) -> (Intent, Option<u32>, usize) {
        if t.is_multiple_of(32) || p.since == 0 { p.error = vec2(self.random(), self.random()) * 2.0 - 1.0; }
        let id = self.units[i].id;
        if p.since == 0 { p.group = self.group_of(id).unwrap_or(0); }
        let now = self.tick / TICK + 1;
        if t.is_multiple_of(16) && p.duty != Duty::Close { for f in self.close_to(&self.units[i]) { self.provoke(p.group, f); } }
        let me = &self.units[i];
        let duty = self.duty(me, p);
        // Becoming a sentry on arrival isn't a new order.
        let same = matches!((p.duty, duty), (Duty::There(a), Duty::Sentry(b)) if a == b);
        if duty != p.duty { (p.duty, p.fresh) = (duty, p.fresh || !same); }
        let mut start = false;
        let fresh = std::mem::take(&mut p.fresh) || p.since == 0;
        if t.is_multiple_of(16) || fresh {
            let (state, foe) = self.choose(me, p);
            // Another target alone isn't a new start.
            if state != p.state || fresh { (start, p.wasted, p.there, p.next) = (true, 0, false, None); p.route.clear(); }
            if state != p.state || p.since == 0 { p.since = now; }
            (p.state, p.foe) = (state, foe);
        }
        if p.state == State::Flee { p.fled += 4; } else { p.stood += 4; }

        let s = self.skill(me);
        let foe = p.foe.and_then(|id| self.held(me.team, id));
        let (mut c, mut slot, mut lock, mut arrived) = (Intent::default(), me.slot, None, false);
        // Stands in formation; takes aim, which leaves no time to dodge.
        let (mut parked, mut aiming) = (false, false);
        // Travels go wrong only when the way runs out short of the goal.
        let lost = |p: &Pilot| p.route.is_empty() && !p.there;
        match (p.state, foe) {
            (State::Follow, _) => if let Some(l) = self.unit(self.ai.groups[p.group].lead) {
                let g = &self.ai.groups[p.group];
                let k = 1 + g.members.iter().filter(|m| **m != g.lead).take_while(|m| **m != id).filter(|m| self.unit(**m).is_some()).count();
                let (row, side) = ((k as f32 / 2.0).ceil() * SPACING, if k % 2 == 1 { 1.0 } else { -1.0 });
                let off = (flat(right(l.yaw)) * side - nose(l.yaw)) * row;
                let place = flat(l.pos) + off;
                let gap = place.distance(flat(me.pos));
                let (pace, near) = (l.vel.length() / 15.6, gap.min(l.pos.distance(me.pos)) / 320.0);
                let keep = |p: &mut Pilot| {
                    if pace < 1.0 && pace + near < 1.0 { p.route.clear(); return; }
                    let ahead = (gap / me.top_speed()).clamp(1.5, 30.0);
                    self.go(me, p, place + flat(l.vel) * ahead, 0.11);
                };
                if start || t.is_multiple_of(16) { keep(p); }
                parked = p.route.is_empty();
                if parked { c.drive.y = BRAKE; } else { c = self.steer(me, p, t); if p.route.is_empty() { keep(p); } }
            },
            (State::Move, _) => if let Duty::Go(to) = p.duty {
                if p.to != to { p.route.clear(); p.there = false; }
                if start || lost(p) { self.go(me, p, to, 96.0); }
                c = self.steer(me, p, t);
                if p.there { p.duty = Duty::Wait; p.fresh = true; arrived = true; }
            },
            (State::Stay | State::There | State::Approach, _) => {
                let (to, close, every) = match (p.state, p.duty) {
                    (State::Stay, _) => {
                        let k = self.ai.groups[p.group].members.iter().position(|m| *m == id).unwrap_or(0);
                        (self.objective(p.group).map(|o| flat(o.0) + Vec2::X * (109.0 + 31.0 * k as f32)), 96.0, 64)
                    }
                    (_, Duty::There(at) | Duty::Sentry(at)) => (Some(at), 96.0, u64::MAX),
                    _ => (foe.map(|f| flat(f.pos)), 96.0, 128),
                };
                if let Some(to) = to {
                    if start || lost(p) || (every < u64::MAX && t.is_multiple_of(every)) { self.go(me, p, to, close); }
                    c = self.steer(me, p, t);
                    // Someone sent to a point keeps making for it, and so moves about there.
                    if p.state == State::There && p.route.is_empty() { self.go(me, p, to, close); }
                }
            }
            (State::Raze, Some(b)) => (c, slot, aiming) = self.besiege(me, b, p, t, start),
            (State::Charge | State::BackOff, Some(f)) => {
                let (turn, gun, fire) = self.duel(me, f, p);
                (c.aim_rate, c.fire) = (turn, fire);
                if let Some(g) = gun { slot = g; }
                aiming = p.state == State::Charge && gun.is_some();
                c.drive.y = -1.0;
                if p.state == State::Charge {
                    // Holds 128 metres, judged by where both will be in two seconds.
                    let to = f.pos + f.vel * 2.0 - me.pos - me.vel * 2.0;
                    let d = to.length().max(1.0);
                    c.drive.y = (forward(me.yaw, me.aim()).dot(to) * (d - 128.0) / d / 48.0).clamp(-1.0, 1.0);
                } else if t.is_multiple_of(16) && s >= 0 && let Some(m) = armed(me, MINE) { (slot, c.fire) = (m, true); }
            }
            (State::Flee, Some(f)) => {
                c.aim_rate = point(me, me.centre() * 2.0 - f.centre());
                c.drive.y = 1.0;
                if s >= -5 && f.pos.distance(me.pos) < 400.0 && let Some(m) = armed(me, MINE) { (slot, c.fire) = (m, true); }
            }
            _ => {}
        }
        let travels = matches!(p.state, State::Move | State::Stay | State::Approach) || (p.state == State::Follow && !parked) || matches!(p.duty, Duty::There(_)) && p.state == State::There;
        // Mines for whoever is on its tail.
        if travels && t.is_multiple_of(16) && !c.fire && let Some(m) = armed(me, MINE) && self.marks(p.group).iter().filter_map(|m| self.unit(m.0)).any(|f| {
            let d = flat(me.pos - f.pos);
            let n = d.normalize_or_zero();
            d.length() <= 400.0 && flat(f.vel).dot(n) >= 23.4 && flat(me.vel).dot(n) >= 23.4
        }) { (slot, c.fire) = (m, true); }
        // A guided missile at anything that wanders into view, whatever it's doing.
        else if t.is_multiple_of(16) && !c.fire && p.duty != Duty::Wing(Command::CeaseFire) && (p.state != State::Wait || self.ai.groups[p.group].fights)
            && let Some(m) = armed(me, MISSILE) && me.ammo[m] > 6 && let Some(f) = self.units.iter().filter(|f| f.team != me.team && f.class == Class::Vehicle && !f.stealthy())
                .filter(|f| { let d = f.centre() - me.centre(); d.length() < 640.0 && d.normalize_or_zero().dot(forward(me.yaw, me.aim())) > 0.866 && self.open(me.pos, f.pos) }).min_by(|a, b| a.pos.distance(me.pos).total_cmp(&b.pos.distance(me.pos))) { (slot, c.fire, lock) = (m, true, Some(f.id)); }
        // Weaves after a mine whatever it's doing, but dodges missiles only when it
        // isn't taking aim.
        let sway = |n: u64| if (t / n).is_multiple_of(2) { -1.0 } else { 1.0 };
        if s >= -3 && self.time < p.weave { c.drive.x = sway(64); }
        else if !aiming && s >= 3 && !me.stealthy() && self.inbound(id).is_some_and(|s| s < 3.0) {
            c.drive.x = sway(64);
            if t % 128 < 32 { c.lift = 1.0; } else { (c.drive.y, c.aim_rate.x) = (1.0, sway(32)); }
        }
        // Climbs off whatever it has just run into; one of the two does.
        if me.stall > 0.1 && id < me.met { c.lift = 1.0; }
        // Climbing leaves the guns where they are.
        if c.lift != 0.0 { c.aim_rate.y = 0.0; }

        (p.drive, p.turn, p.lift, p.slot) = (c.drive, c.aim_rate, c.lift, slot);
        if arrived && self.ai.groups[p.group].lead == id { self.ai.groups[p.group].arrived = true; }
        (c, lock, slot)
    }

    /// Aims at a vehicle: how to turn, which weapon to use and whether to fire.
    fn duel(&self, me: &Unit, f: &Unit, p: &Pilot) -> (Vec2, Option<usize>, bool) {
        let to = f.centre() - me.centre();
        let d = to.length();
        // The first that reaches: plasma, rockets, rail gun, missiles.
        let gun = armed(me, PLASMA).filter(|&s| d <= 0.8 * me.guns[s].range).or(armed(me, ROCKETS).filter(|_| d < 480.0)).or(armed(me, RAIL).filter(|_| d < 480.0)).or(armed(me, MISSILE).filter(|_| d < 1600.0));
        // With nothing that reaches, it doesn't take aim either.
        if gun.is_none() { return (Vec2::ZERO, None, false); }
        let mut at = f.centre();
        // Nobody leads a target, but for a missile that can't follow it.
        if let Some(g) = gun.map(|s| &me.guns[s]) && g.kind == MISSILE && f.stealthy() && self.skill(me) >= 0 { at += f.vel * g.time(d, self.fastest); }
        let wide = self.spread(me, f);
        if to.x.abs() <= to.z.abs() { at.x += p.error.x * wide } else { at.z += p.error.x * wide }
        at.y += p.error.y * wide;
        let on = me.centre() + forward(me.yaw, me.aim()) * d;
        (point(me, at), gun, on.distance(at) < f.radius + wide && self.time >= p.sorry && self.sighted(me.pos, f.pos, 31.25))
    }
    /// The most a pilot's aim can be off: a degree and three ticks of movement for
    /// an average one, nothing for a perfect one.
    fn spread(&self, me: &Unit, f: &Unit) -> f32 {
        let x = (self.harm(me.team, self.close(me.id, me.team), f) - 1.0 + 0.1 * me.skill as f32).clamp(-1.0, 1.0);
        (if x >= 0.0 { 1.0 - x } else { 1.0 - 1.5 * x }) * (0.0174533 * f.pos.distance(me.pos) + 0.3 * (f.vel - me.vel).length())
    }

    /// The weapon for a building, and how near it needs to be.
    fn breach(&self, me: &Unit, b: &Unit) -> Option<(usize, f32)> {
        let plasma = armed(me, PLASMA).map(|s| (s, 0.8 * me.guns[s].range));
        plasma.filter(|p| b.bullseye().unwrap_or(b.pos).distance(me.centre()) < p.1).or(armed(me, DESIGNATOR).filter(|_| self.launcher(me.team)).map(|s| (s, 1440.0)))
            .or(plasma.filter(|_| b.class != Class::Turret)).or(armed(me, MISSILE).map(|s| (s, 1440.0))).or(plasma)
    }
    /// Finds a spot to shoot at a building from, and does so.
    fn besiege(&self, me: &Unit, b: &Unit, p: &mut Pilot, t: u64, start: bool) -> (Intent, usize, bool) {
        let mut c = Intent::default();
        let Some((slot, reach)) = self.breach(me, b) else { return (c, me.slot, false) };
        // With nothing left standing, it makes for the spot to see for itself.
        let Some(at) = b.bullseye() else {
            if start || (p.route.is_empty() && !p.there) { self.go(me, p, flat(b.pos), 96.0); }
            return (self.steer(me, p, t), slot, false);
        };
        let laser = me.guns[slot].kind == DESIGNATOR;
        let good = at.distance(me.centre()) <= reach && self.open(me.centre(), at);
        // A missile that has been called for needs watching until it lands.
        let called = laser && self.strikes.iter().any(|s| s.owner == me.id);
        let seek = |p: &mut Pilot| { let to = self.stand(me, b, at, reach, laser).unwrap_or(flat(b.pos)); self.go(me, p, to, 96.0); p.wasted = 0; };
        let look = t.is_multiple_of(32) && !called;
        // When the part it aimed at has fallen, or another weapon is called for, it
        // judges its spot again at once. Now and then it looks if it can stop here.
        let anew = start || (p.aim != at && p.route.is_empty()) || (look && p.slot != slot);
        if anew || look { p.aim = at; }
        if (anew || look) && good { p.route.clear(); p.there = true; }
        else if anew { seek(p); }
        if p.route.is_empty() {
            c.drive.y = BRAKE;
            c.aim_rate = point(me, at);
            let on = me.centre() + forward(me.yaw, me.aim()) * at.distance(me.centre());
            let aimed = on.distance(at) < b.radius;
            let clear = !aimed || self.sighted(me.centre(), at, 31.25);
            c.fire = aimed && clear && !called && self.time >= p.sorry;
            // Facing it with something in the way, or having missed, it tries elsewhere.
            if p.wasted < 3 && clear { return (c, slot, true); }
            seek(p);
        }
        // A near spot is reached in a step or two, and if it's no good leads to the
        // next, which brings the pilot on bit by bit until it can see.
        (self.steer(me, p, t), slot, false)
    }
    /// The best place to shoot at a building from: safer than the last one looked at
    /// that was any good, or nearer. The original means to put safety first, but
    /// lets a nearer spot win however dangerous it is.
    fn stand(&self, me: &Unit, b: &Unit, at: Vec3, reach: f32, laser: bool) -> Option<Vec2> {
        let c = flat(at);
        let to = flat(me.pos) - c;
        let far = to.length().max(1.0);
        let bunker = b.class == Class::Turret;
        let mut near = if bunker { 1008.0 } else { b.radius };
        if laser { near = near.max(240.0); }
        let most = if bunker && far < near { 1344.0 } else { far.max(b.radius + 48.0) }.min(reach);
        if near >= most { near = 0.0; }
        let mut best: Option<(u32, f32, Vec2)> = None;
        for k in 0..20 {
            let angle = ((k + 1) / 2) as f32 * 18f32.to_radians() * if k % 2 == 1 { -1.0 } else { 1.0 };
            if best.is_some_and(|b| b.0 == 0 && k % 2 == 1 && angle.abs() * most > b.1) { break; }
            let dir = Vec2::from_angle(angle).rotate(to / far);
            // Walks outward, keeping the steepest line to the ground so far.
            let (mut rise, mut r) = (f32::MIN, 17.5);
            while r <= most {
                let p = c + dir * r;
                let ground = self.terrain.height(p.x, p.y) - at.y;
                if r >= 80.0 && (ground + 1.1) / r >= rise {
                    let cost = most - r + r * angle.abs();
                    // Another place means somewhere else.
                    let cost = if cost < 48.0 { 96.0 - cost } else { cost };
                    let danger = if r <= near { 256 } else { self.danger(me.team, self.cell_at(p)) };
                    if best.is_none_or(|b| danger < b.0 || cost < b.1) { best = Some((danger, cost, p)); }
                }
                rise = rise.max(ground / r);
                r += 31.25;
            }
        }
        best.map(|b| b.2)
    }
}

/// Buildings that lie together, sixteen at most.
fn cluster(all: &[(u32, Vec2)], wide: f32) -> Vec<Vec<u32>> {
    let mut v: Vec<(Vec2, Vec<u32>)> = vec![];
    for (id, p) in all {
        match v.iter_mut().find(|c| c.1.len() < 16 && c.0.distance(*p) < wide) { Some(c) => { c.1.push(*id); c.0 += (*p - c.0) / c.1.len() as f32; } None => v.push((*p, vec![*id])) }
    }
    v.into_iter().map(|c| c.1).collect()
}
/// How to turn and tilt to point at something: most of the way in one go.
fn point(me: &Unit, at: Vec3) -> Vec2 {
    let d = at - me.centre();
    let (side, up) = (d.dot(right(me.yaw)).atan2f(d.dot(forward(me.yaw, 0.0))), d.y.atan2f(flat(d).length()) - me.aim());
    vec2(side * 3.211 / 4.0, up * 2.865 / 4.0).clamp(Vec2::NEG_ONE, Vec2::ONE)
}
/// How to turn so as to pass a point no further off than `near`, at full thrust;
/// none if it's too far off the nose for that.
fn veer(d: Vec2, vel: Vec2, yaw: f32, top: f32, near: f32) -> Option<f32> {
    let (f, r) = (nose(yaw), flat(right(yaw)));
    let (ahead, side, pace, push) = (d.dot(f), d.dot(r), vel.dot(f), 0.5 * top);
    if ahead <= 0.5 * side.abs() { return None; }
    let when = ((pace * pace + 2.0 * push * ahead).sqrt() - pace) / push;
    Some(0.5 * ((side - vel.dot(r) * when) / near).clamp(-1.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world(extra: &str) -> World {
        let s = format!("#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB+\nFederation=0\n{extra}");
        World::new(Terrain::flat(1024), Scenario::parse(s.as_bytes()).unwrap(), 2, Standing::default())
    }
    /// A side with a commander, and what follows its settings.
    fn side(n: u8, toc: &str, rest: &str) -> String { format!("#Federation {n}\n#TOC\n{toc}{rest}") }
    fn run(w: &mut World, secs: f32) -> Vec<Event> { (0..(secs / DT) as usize).flat_map(|_| w.step(&Intent::default())).collect() }
    fn msg(e: &[Event], m: &str, voice: &str) -> bool { e.iter().any(|e| matches!(e, Event::Message(t, v) if t == m && v == voice)) }
    fn group(w: &World, name: &str) -> usize { w.ai.groups.iter().position(|g| g.name == name).unwrap() }
    fn first(w: &World, name: &str) -> usize { w.units.iter().position(|u| u.name == name).unwrap() }

    #[test]
    fn plans_are_followed_step_by_step() {
        let mut w = world(&side(0, "Trigger=Default\nPlan=Go\nImportance=10\nFixedGroup=T\n", "#Installation Ship\nCoords=0,120000\nType=USpaceship\n#VehicleGroup T\nCoords=30000,0\nTankType=UTB\nNumber=2\n#Plan Go\nDestroyGroup(Nobody)\nFlyAlong(P)\nWait(10)\nLand()\n#Path P\n30000,-90000\n30000,30000\n30000,60000\n#Trigger Done\nIsFinished(Go)\nIsIntact(T,2)\n#Action\nTrigger=Done\nAction=Win\n"));
        w.shape(|k, _| Shape { doors: if k == "USpaceship" { vec![(0, 0, Vec3::ZERO, vec3(0.0, 0.0, -20.0))] } else { vec![] }, ..Default::default() });
        w.step(&Intent::default());
        let g = group(&w, "T");
        // What isn't there is skipped, and the path is joined where it's nearest.
        assert!(matches!(&w.ai.groups[g].errand, Errand::Fly(p) if p.len() == 3) && w.ai.groups[g].leg == 1 && w.executing("Go"));
        let mut order = vec![];
        for _ in 0..150 {
            run(&mut w, 1.0);
            let s = w.ai.groups[g].stance;
            if order.last() != Some(&s) {
                if s == Stance::Wait && order.len() == 1 { assert!(flat(w.leader(g).unwrap().pos).distance(vec2(468.75, -937.5)) < 200.0); }
                order.push(s);
            }
            if w.accomplished { break; }
        }
        assert_eq!(order, [Stance::Fly, Stance::Wait, Stance::Land, Stance::Wait]);
        assert!(w.accomplished && w.parked.len() == 2 && w.units.len() == 2);
    }
    #[test]
    fn tanks_leave_a_base_only_when_sent_for() {
        let plan = |g: &str, p: &str| format!("Trigger=Default\nPlan={p}\nImportance=10\nFixedGroup={g}\n");
        let mut w = world(&side(0, &(plan("A", "Go") + &plan("B", "Rest")), "#Installation D\nCoords=0,60000\nType=UDepot\n#VehicleGroup A\nBase=D\nTankType=UTB\nNumber=2\n#VehicleGroup B\nBase=D\nTankType=UTB\nNumber=1\n#Plan Go\nFlyTo(Far)\n#Plan Rest\nWait()\n#Location Far\n0,200000\n"));
        w.shape(|k, _| Shape { doors: if k == "UDepot" { vec![(1, 0, Vec3::ZERO, vec3(0.0, 0.0, -20.0))] } else { vec![] }, ..Default::default() });
        run(&mut w, 25.0);
        assert!(w.units.iter().filter(|u| u.name == "A").count() == 2 && w.parked.len() == 1 && w.parked[0].name == "B");
    }
    #[test]
    fn tanks_go_into_a_base_by_its_door() {
        let toc = "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=T\n";
        let mut w = world(&side(0, toc, "#Installation D\nCoords=0,60000\nType=UDepot\n#VehicleGroup T\nCoords=10000,70000\nTankType=UTB\nNumber=2\n#Plan P\nLand()\n"));
        // The door faces away from where they come.
        w.shape(|k, _| Shape { doors: if k == "UDepot" { vec![(0, 0, Vec3::ZERO, vec3(0.0, 0.0, -20.0))] } else { vec![] }, ..Default::default() });
        let (mut order, mut last, mut seen) = (vec![], None, false);
        for _ in 0..(120.0 / DT) as usize {
            w.step(&Intent::default());
            let Some((inside, out)) = w.doorway(0) else { panic!() };
            for u in w.units.iter().filter(|u| u.name == "T") {
                // Only the door's own tank runs in, once it is open and the tank faces it.
                if let Some(Dock::Enter(_)) = u.dock {
                    assert!(w.doors[0].user == Some(u.id));
                    if last != Some(u.id) { assert!(w.doors[0].open > 0.99 && nose(u.yaw).dot(-flat(out)) > 0.99); last = Some(u.id); }
                    seen |= u.pos.distance(inside) < 6.0 && w.doors[0].closing;
                }
            }
            if order.last() != Some(&w.parked.len()) { order.push(w.parked.len()); }
        }
        // One at a time, and the door shuts behind each.
        assert!(seen && order == [0, 1, 2] && w.units.iter().all(|u| u.name != "T"), "{order:?}");
        assert!(w.doors[0].open == 0.0 && w.doors[0].queue.is_empty() && w.parked.iter().all(|u| u.dock.is_none()));
    }
    #[test]
    fn a_fallen_part_is_left_for_the_next_at_once() {
        let mut w = world(&(side(1, "", "#Installation D\nCoords=0,30000\nType=UDepot\n") + "#VehicleGroup Q\nCoords=60000,0\nTankType=UTB\nNumber=1\n"));
        // The second part is on the far side, hidden from here.
        let hubs = vec![vec3(0.0, 8.0, 0.0), vec3(0.0, -50.0, 0.0)];
        w.shape(|k, _| if k == "UDepot" { Shape { boxes: hubs.iter().enumerate().map(|(i, h)| Solid { section: i, low: *h - 5.0, high: *h + 5.0 }).collect(), hubs: hubs.clone(), radius: 34.0, ..Default::default() } } else { Default::default() });
        let (k, b) = (first(&w, "Q"), first(&w, "D"));
        w.units[k].pos = w.units[b].pos + vec3(100.0, 4.0, 0.0);
        let mut p = Pilot::default();
        let judge = |w: &World, p: &mut Pilot, t: u64, start: bool| { w.besiege(&w.units[k], &w.units[b], p, t, start); };
        judge(&w, &mut p, 1, true);
        assert!(p.route.is_empty() && p.there);
        judge(&w, &mut p, 5, false);
        assert!(p.route.is_empty());
        w.units[b].sections[0].down = true;
        judge(&w, &mut p, 9, false);
        assert!(!p.route.is_empty() && p.aim == w.units[b].bullseye().unwrap());
    }
    #[test]
    fn plans_count_unseen_ruins_and_converted_ones_are_never_finished() {
        let entry = "Trigger=Default\nPlan=Raze\nImportance=10\n";
        let mut w = world(&(side(0, entry, "#Installation H\nCoords=0,-90000\nType=UDepot\n") + &side(1, "", "#Installation G\nCoords=0,900000\nType=MDepot\nSeen=1\n#Plan Raze\nDestroyInstallation(G)\n")));
        w.step(&Intent::default());
        let k = first(&w, "G");
        let raze = Condition { call: "DestroyInstallation".into(), args: vec!["G".into()] };
        let id = w.units[k].id;
        let mut ruin = w.units.remove(k);
        ruin.dead = true;
        w.wrecks.push(ruin);
        // Its side knew of it and hasn't seen it fall; the other never knew.
        w.ai.stands[2].remove(&id);
        assert!(w.errand(0, &raze) == Some(Errand::Raze(vec![id])) && w.errand(2, &raze).is_none());
        w.ai.stands[0].remove(&id);
        assert!(w.errand(0, &raze).is_none());
        run(&mut w, 20.0);
        assert!(w.ai.tasks[0].iter().all(|t| !matches!(t.job, Job::Raid(_))) && !w.finished.contains("Raze"));
    }
    #[test]
    fn a_waiting_group_does_not_fight_back() {
        let foe = |plan: &str| side(1, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=F\n", &format!("#VehicleGroup F\nCoords=0,12000\nTankType=MTB\nNumber=1\n#Plan P\n{plan}\n"));
        for (plan, fights) in [("Wait()", false), ("DestroyGroup(Player)", true)] {
            let mut w = world(&foe(plan));
            // Facing away, so that no missile is tempted either.
            let k = first(&w, "F");
            w.units[k].yaw = 0.0;
            let mut shots = 0;
            for _ in 0..1200 { let by = w.units[k].id; if w.tick % 60 == 0 { w.felt(k, 0); } w.step(&Intent::default()); shots += w.shots.iter().filter(|s| s.owner == by).count(); }
            assert_eq!(shots > 0, fights, "{plan}");
        }
    }
    #[test]
    fn whoever_is_hit_on_the_way_turns_to_fight_or_hides() {
        let mut w = world(&side(1, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=F\nTrigger=Default\nPlan=Q\nImportance=10\nFixedGroup=J\n", "#VehicleGroup F\nCoords=0,40000\nTankType=MTB\nNumber=1\n#VehicleGroup J\nCoords=9000,40000\nTruckType=Jeep\nNumber=1\n#Plan P\nFlyTo(Far)\n#Plan Q\nFightBack(0)\nFlyTo(Far)\n#Location Far\n400000,40000\n"));
        run(&mut w, 1.0);
        let (f, j) = (group(&w, "F"), group(&w, "J"));
        assert!(w.ai.groups[f].stance == Stance::Fly && w.ai.groups[j].stance == Stance::Fly);
        for n in ["F", "J"] { let k = first(&w, n); w.felt(k, 0); }
        run(&mut w, 4.5);
        assert!(w.ai.groups[f].stance == Stance::Fight && w.ai.groups[j].stance == Stance::Hide);
        // Fifteen seconds later it's forgotten, unless they met again.
        w.units[0].pos.x = -5000.0;
        run(&mut w, 25.0);
        assert!(w.ai.groups[f].stance == Stance::Fly && w.ai.groups[j].stance == Stance::Fly);
    }
    #[test]
    fn a_search_goes_to_the_nearest_able_group() {
        let mut w = world(&side(1, "Patrol=0\nRecon=5\nOffensiveAttackTanks=5\nDefensiveAttackTanks=5\n", "#VehicleGroup Near\nCoords=0,150000\nTankType=MTB\nNumber=2\n#VehicleGroup Far\nCoords=0,400000\nTankType=MTB\nNumber=2\n#VehicleGroup Truck\nCoords=0,120000\nTruckType=Jeep\nNumber=1\n"));
        w.step(&Intent::default());
        let mut t = w.task(Job::Search(0), 5.0);
        t.need = 1.0 / (1.0 + w.might(0).0);
        let id = t.id;
        w.ai.tasks[1].push(t);
        let mut tasks = std::mem::take(&mut w.ai.tasks[1]);
        w.assign(1, &mut tasks);
        let on: Vec<&str> = w.ai.groups.iter().filter(|g| g.task == id).map(|g| g.name.as_str()).collect();
        assert_eq!(on, ["Near"]);
    }
    #[test]
    fn enough_groups_go_after_the_player_and_no_more() {
        let foes: String = (0..5).map(|i| format!("#VehicleGroup F{i}\nCoords={},40000\nTankType=MTB\nNumber=2\n", i * 9000)).collect();
        let mut w = world(&side(1, "Patrol=0\nRecon=0\n", &foes));
        run(&mut w, 7.0);
        let sent = w.ai.groups.iter().filter(|g| g.errand == Errand::Hunt(0)).count();
        assert!((1..=3).contains(&sent), "{sent}");
    }
    #[test]
    fn wingmen_keep_formation_on_the_move() {
        let mut w = world("#Wingmen\nTank=UTB\nName=A\nTank=UTB\nName=B\n");
        let go = Intent { drive: vec2(0.0, 0.5), ..Default::default() };
        let (mut worst, mut mean) = (0.0f32, 0.0);
        for k in 0..(75.0 / DT) as usize {
            w.step(&go);
            // They cross and may knock each other back on the way to their places.
            if k as f32 * DT < 45.0 { continue; }
            for (i, side) in [(1, 1.0), (2, -1.0)] {
                let p = w.player();
                let gap = flat(w.units[i].pos - p.pos - (right(p.yaw) * side - forward(p.yaw, 0.0)) * SPACING).length();
                worst = worst.max(gap);
                mean += gap / 7200.0;
            }
        }
        assert!(worst < 160.0 && mean < 80.0, "{worst} {mean}");
        run(&mut w, 25.0);
        for u in &w.units[1..] { assert!(u.vel.length() < 5.0 && u.pos.distance(w.player().pos) < 160.0, "{} {}", u.vel.length(), u.pos.distance(w.player().pos)); }
    }
    const FOE: &str = "#Federation 1\n#VehicleGroup F\nCoords=0,60000\nTankType=MTD\nNumber=1\n";
    #[test]
    fn wingmen_obey_each_order() {
        let team = format!("#Wingmen\nTank=UTB\nName=A\n{FOE}");
        let mut w = world(&team);
        run(&mut w, 1.0);
        let (id, foe) = (w.units[1].id, w.units[2].id);
        let state = |w: &World| (w.ai.pilots[&id].state, w.ai.pilots[&id].foe);
        // Nothing has come near or hit anyone, so they stay.
        assert_eq!((state(&w), w.doing(id)), ((State::Follow, None), "Formation, Fire at will"));
        w.target = Some(foe);
        w.target_locked = true;
        assert_eq!(w.order_wing(Command::GroupFire), Event::Message("Group Fire".into(), "IngameGroupFire.wav".into()));
        run(&mut w, 2.0);
        assert_eq!((state(&w), w.doing(id)), ((State::Charge, Some(foe)), "Formation, Group fire"));
        w.order_wing(Command::CeaseFire);
        w.felt(0, foe);
        run(&mut w, 2.0);
        assert_eq!(state(&w).0, State::Follow);
        w.order_wing(Command::CoverMe);
        run(&mut w, 2.0);
        assert_eq!(state(&w), (State::Charge, Some(foe)));

        let mut w = world(&team);
        w.orders.insert(id, Order::FlyTo(vec3(3000.0, 0.0, 0.0)));
        let ev = run(&mut w, 70.0);
        assert!(msg(&ev, "A: Destination reached", "IngameDestination.wav") && w.doing(id) == "Sentry");
        assert_eq!(w.order_wing(Command::CoverMe), Event::Message("There are no wingmen in formation".into(), "IngameNoWingmen.wav".into()));
        w.orders.insert(id, Order::Attack(foe));
        run(&mut w, 2.0);
        assert_eq!((state(&w), w.doing(id)), ((State::Approach, Some(foe)), "Attack tank"));
        w.units.retain(|u| u.id != foe);
        let ev = run(&mut w, 2.0);
        assert!(msg(&ev, "A: Target destroyed", "IngameTargetDestroyedReturn.wav") && msg(&ev, "Returning to formation", ""));
        assert!(w.orders.is_empty() && state(&w).0 == State::Follow);
    }
    #[test]
    fn pilots_hold_their_distance() {
        let mut w = world(&side(1, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=F\n", "#VehicleGroup F\nCoords=0,60000\nTankType=MTB\nNumber=1\n#Plan P\nDestroyGroup(Player)\n"));
        w.units[0].armour = [1e9; 4];
        let k = first(&w, "F");
        run(&mut w, 40.0);
        let mut gaps = vec![];
        for _ in 0..40 { run(&mut w, 1.0); gaps.push(w.units[k].pos.distance(w.player().pos)); }
        let mean = gaps.iter().sum::<f32>() / 40.0;
        assert!((90.0..170.0).contains(&mean) && gaps.iter().all(|g| (40.0..300.0).contains(g)), "{mean} {gaps:?}");
    }
    #[test]
    fn aim_gets_worse_with_less_skill() {
        let mut w = world(FOE);
        let mut off = |skill: i32, level: usize| { w.units[1].skill = skill; w.difficulty = level; w.spread(&w.units[1], &w.units[0]) };
        // A degree at this distance for an average pilot, seen from the enemy side.
        let one = 0.0174533 * (60000.0f32 / 64.0);
        assert!((off(0, 3) - one).abs() < 0.5);
        assert!(off(5, 3) < off(0, 3) && off(0, 3) < off(-5, 3) && off(0, 4) < off(0, 2) && off(0, 2) < off(0, 0));
        assert!(off(10, 3) < 0.01 && (off(-20, 2) - 2.5 * one).abs() < 1.0);
    }
    #[test]
    fn routes_go_round_known_bunkers() {
        let mut w = world("#Federation 1\n#Installation G\nCoords=0,120000\nType=MTurret\nTarget=1\n#Federation 0\n#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n");
        let near = |w: &World| { let u = &w.units[first(w, "T")]; let g = flat(w.units[first(w, "G")].pos); { let to = vec2(0.0, -3800.0); let mut q = w.quest(u, to); w.seek(&mut q, u64::MAX); w.way(&q, to) }.iter().map(|p| p.distance(g)).fold(f32::MAX, f32::min) };
        assert!(near(&w) < 100.0);
        w.mission.federations[1].disclose_targets = true;
        w.chart(0);
        assert!(near(&w) > 600.0, "{}", near(&w));
        let k = first(&w, "T");
        w.units[k].skill = -5;
        assert!(near(&w) < 100.0);
    }
    #[test]
    fn a_search_in_parts_finds_the_same_way() {
        let mut w = world("#Federation 0\n#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n");
        // Danger all round the goal makes it look everywhere else first.
        let (goal, n) = (vec2(6000.0, -6000.0), w.grid());
        let g = w.cell_at(goal);
        w.ai.danger[0].at = (0..n.0 * n.1).filter(|i| ((i % n.0 - g.0).pow(2) + (i / n.0 - g.1).pow(2)).isqrt() < 30).map(|i| (i as u32, 255)).collect();
        let me = w.units[first(&w, "T")].clone();
        let mut whole = w.quest(&me, goal);
        w.seek(&mut whole, u64::MAX);
        assert!(whole.tried > 2000, "{}", whole.tried);
        let mut p = Pilot::default();
        w.go(&me, &mut p, goal, 10.0);
        for k in 0..=whole.tried / 1000 {
            assert!(p.quest.is_some() == (k < whole.tried / 1000), "{k}");
            w.tick += 4 * TICK;
            // News comes too late for this search.
            w.ai.danger[0].at.clear();
            w.ponder(&mut p, false);
        }
        assert_eq!((p.route, p.ready), (w.way(&whole, goal), whole.begun + whole.tried / 1000 * 4));
    }
    #[test]
    fn a_lost_bunker_takes_its_danger_along() {
        let bunkers = "#Federation 1\n#Installation G\nCoords=0,60000\nType=MTurret\nTarget=1\n#Installation H\nCoords=20000,60000\nType=MTurret\nTarget=1\n";
        let mut w = world(bunkers);
        w.mission.federations[1].disclose_targets = true;
        w.chart(0);
        let (g, h) = (w.units[first(&w, "G")].centre(), w.units[first(&w, "H")].centre());
        assert_eq!(w.ai.danger[0].known.len(), 2);
        // Also after loading, when the shares aren't known.
        for loaded in [false, true] {
            let d = w.ai.danger[0].clone();
            if loaded { w.ai.shares.clear(); }
            w.ai.danger[1] = std::mem::replace(&mut w.ai.danger[0], d);
            let i = first(&w, "G");
            let gone = w.units.remove(i);
            w.chart(0);
            assert_eq!(w.ai.danger[0].at, w.threat(h).into_iter().collect());
            w.units.insert(i, gone);
            w.ai.danger[0] = std::mem::take(&mut w.ai.danger[1]);
        }
        assert!(!w.threat(g).is_empty());
    }
    #[test]
    fn buildings_are_shot_at_from_out_of_their_reach() {
        let mut w = world(&side(0, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=T\n", "#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n#Plan P\nDestroyInstallation(G)\n#Federation 1\n#Installation G\nCoords=0,130000\nType=MTurret\n"));
        let k = first(&w, "T");
        w.units[0].pos.x = 5000.0;
        let (mut least, full) = (f32::MAX, w.units[k].armour);
        for _ in 0..100 { run(&mut w, 1.0); if let Some(g) = w.units.iter().find(|u| u.name == "G") { least = least.min(flat(g.pos - w.units[first(&w, "T")].pos).length()); } }
        assert!(least > 960.0 && w.units.iter().all(|u| u.name != "G"), "{least}");
        assert_eq!(w.units[first(&w, "T")].armour, full);
    }
    #[test]
    fn a_fallen_building_is_believed_in_until_seen() {
        let mut w = world(&side(0, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=T\n", "#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n#Plan P\nDestroyInstallation(G)\n#Federation 1\n#Installation G\nCoords=0,600000\nType=MCommand\nSeen=1\n"));
        w.step(&Intent::default());
        let (g, k) = (group(&w, "T"), first(&w, "G"));
        // It falls 9 km off.
        w.units[k].dead = true;
        for p in &mut w.units[k].sections { p.down = true; }
        run(&mut w, 8.0);
        assert!(w.unit(w.wrecks[0].id).is_none() && w.ai.groups[g].errand == Errand::Raze(vec![w.wrecks[0].id]) && w.ai.groups[g].stance == Stance::Near);
        let t = first(&w, "T");
        // Brought close and held there, it sees.
        for _ in 0..960 { w.units[t].pos = w.wrecks[0].pos + vec3(0.0, 8.0, 300.0); w.step(&Intent::default()); }
        assert!(!matches!(w.ai.groups[g].errand, Errand::Raze(_)) && w.ai.stands[0].is_empty());
    }
    #[test]
    fn guards_pay_no_heed_to_bunkers() {
        let mut w = world(&side(0, "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=T\n", "#Installation D\nCoords=0,0\nType=UDepot\n#VehicleGroup T\nCoords=0,9000\nTankType=UTB\nNumber=1\n#Plan P\nProtectInstallation(D)\n#Federation 1\n#Installation G\nCoords=0,600000\nType=MTurret\n#VehicleGroup F\nCoords=0,600000\nTankType=MTB\nNumber=1\n"));
        w.step(&Intent::default());
        let (g, d) = (group(&w, "T"), first(&w, "D"));
        let (gun, tank) = (w.units[first(&w, "G")].id, w.units[first(&w, "F")].id);
        w.felt(d, gun);
        assert!(w.ai.groups[g].foes.is_empty());
        w.felt(d, tank);
        assert_eq!(w.ai.groups[g].foes, [(tank, 1.0)]);
        let t = first(&w, "T");
        w.felt(t, gun);
        assert!(w.ai.groups[g].raiders.is_empty());
    }
    /// A plan's own group is let go once it's through: anyone may go on with it then,
    /// or nobody if the group was fixed.
    #[test]
    fn a_plan_that_repeats_is_done_once_by_its_own_group() {
        for (key, goes_on) in [("DefaultGroup", true), ("FixedGroup", false)] {
            let mut w = world(&side(0, &format!("Trigger=Again\nPlan=Rest\nImportance=10\n{key}=T\n"), "#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n#Plan Rest\nWait(5)\n#Trigger Again\nType=Permanent\nIsPassed(0)\n"));
            run(&mut w, 30.0);
            assert!(w.finished.contains("Rest") && w.executing("Rest") == goes_on, "{key}");
        }
    }
    #[test]
    fn a_plan_goes_on_from_the_step_it_was_at() {
        let mut w = world(&side(0, "Trigger=Near\nPlan=Go\nImportance=10\nDefaultGroup=T\n", "#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n#Plan Go\nWait(1)\nFlyTo(Far)\n#Location Far\n0,900000\n#Trigger Near\nType=Dynamic\nIsPassed(0)\n"));
        run(&mut w, 15.0);
        let g = group(&w, "T");
        let step = |w: &World| w.ai.tasks[0].iter().find_map(|t| if let Job::Plan { step, .. } = t.job { Some(step) } else { None });
        assert!(step(&w) == Some(1) && matches!(w.ai.groups[g].errand, Errand::Fly(_)));
        // Someone who comes to it now isn't made to wait again.
        w.ai.groups[g].task = 0;
        run(&mut w, 13.0);
        assert!(step(&w) == Some(1) && matches!(w.ai.groups[g].errand, Errand::Fly(_)));
    }
    #[test]
    fn a_group_with_a_base_starts_inside_whatever_else_it_says() {
        let w = world("#Installation D\nCoords=0,60000\nType=UDepot\n#VehicleGroup A\nCoords=5000,60000\nBase=D\nTankType=UTB\nNumber=2\n#VehicleGroup B\nCoords=5000,60000\nBase=Nowhere\nTankType=UTB\nNumber=1\n");
        assert!(w.parked.len() == 2 && w.parked.iter().all(|u| u.name == "A") && w.units.iter().any(|u| u.name == "B"));
    }
    /// Whatever stands near a building that's known is attacked along with it.
    #[test]
    fn a_raid_takes_in_the_neighbours() {
        let mut w = world(&side(0, "Idle=1\n", "#VehicleGroup T\nCoords=0,0\nTankType=UTB\nNumber=1\n#Federation 1\n#Installation A\nCoords=0,400000\nType=USensor\nSeen=1\n#Installation B\nCoords=40000,400000\nType=USensor\n#Installation C\nCoords=300000,400000\nType=USensor\n"));
        run(&mut w, 1.0);
        let raids: Vec<usize> = w.ai.tasks[0].iter().filter_map(|t| if let Job::Raid(v) = &t.job { Some(v.len()) } else { None }).collect();
        assert_eq!(raids, [2]);
    }
    #[test]
    fn buildings_are_aimed_at_by_their_first_standing_section() {
        let mut w = world("#Federation 1\n#Installation D\nCoords=0,120000\nType=UDepot\n");
        let hubs = [vec3(0.0, 1.0, 0.0), vec3(20.0, 1.0, 0.0), vec3(-20.0, 1.0, 0.0), vec3(0.0, 1.0, 30.0)];
        w.shape(|k, _| if k == "UDepot" { Shape { boxes: hubs.iter().enumerate().map(|(i, h)| Solid { section: i, low: *h - 5.0, high: *h + 5.0 }).collect(), hubs: hubs.to_vec(), ..Default::default() } } else { Default::default() });
        let k = first(&w, "D");
        let at = |w: &World| w.units[k].bullseye().map(|p| p - w.units[k].pos);
        assert_eq!(at(&w), Some(hubs[0]));
        w.units[k].sections[0].down = true;
        assert_eq!(at(&w), Some(hubs[1]));
        for p in &mut w.units[k].sections { p.down = true; }
        w.units[k].dead = true;
        assert_eq!(at(&w), None);
    }
    #[test]
    fn a_saved_battle_goes_on_the_same() {
        let toc = "Trigger=Default\nPlan=P\nImportance=10\nFixedGroup=F0\n";
        let text = side(0, "", "#Installation D\nCoords=-60000,-40000\nType=UDepot\n#VehicleGroup T\nCoords=-30000,0\nTankType=UTD\nNumber=3\n") + &side(1, toc, "#Installation G\nCoords=60000,140000\nType=MTurret\n#VehicleGroup F0\nCoords=0,90000\nTankType=MTS\nNumber=2\n#VehicleGroup F1\nCoords=-30000,90000\nTankType=MTB\nNumber=3\n#Plan P\nWait(8)\nDestroyGroup(Player)\n") + "#Wingmen\nTank=UTB\nName=A\n";
        let mut a = world(&text);
        run(&mut a, 21.3);
        let mut b: World = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        b.resume(Terrain::flat(1024), a.mission.clone());
        run(&mut a, 40.0);
        run(&mut b, 40.0);
        assert!(!a.wrecks.is_empty() || a.units.iter().any(|u| u.hurt_by.is_some()));
        // Saved again, both must read the same but for the order of sets.
        let look = |w: &World| (w.units.clone().into_iter().map(|u| serde_json::to_string(&u).unwrap()).collect::<Vec<_>>(), serde_json::to_string(&w.ai).unwrap(), w.seed);
        assert_eq!(look(&a), look(&b));
    }
    #[test]
    fn a_far_goal_that_shifts_a_little_waits_until_it_is_near() {
        let w = world("#Wingmen\nTank=UTB\nName=A\n");
        let mut me = w.units[1].clone();
        let mut p = Pilot::default();
        let (to, moved) = (flat(me.pos) + vec2(0.0, -800.0), flat(me.pos) + vec2(40.0, -800.0));
        w.go(&me, &mut p, to, 10.0);
        w.go(&me, &mut p, moved, 10.0);
        assert!(p.to == to && p.next == Some(moved));
        w.steer(&me, &mut p, 1);
        assert!(p.to == to);
        // Within four times the shift, it makes for the new place.
        (me.pos.x, me.pos.z) = (to.x, to.y + 150.0);
        w.steer(&me, &mut p, 2);
        assert!(p.to == moved && p.next.is_none());
    }
    #[test]
    fn with_nothing_that_reaches_a_pilot_does_not_take_aim() {
        let w = world("#Federation 1\n#VehicleGroup F\nCoords=20000,60000\nTankType=MTD\nNumber=1\n");
        let (mut me, mut foe) = (w.units[0].clone(), w.units[1].clone());
        foe.pos = me.pos + vec3(100.0, 0.0, -100.0);
        let p = Pilot::default();
        let (turn, gun, _) = w.duel(&me, &foe, &p);
        assert!(gun.is_some() && turn.x != 0.0);
        me.ammo = [0; 4];
        foe.pos = me.pos + vec3(3000.0, 0.0, -3000.0);
        assert_eq!(w.duel(&me, &foe, &p), (Vec2::ZERO, None, false));
    }
    #[test]
    fn a_pilot_climbs_off_what_it_ran_into() {
        let mut w = world("#Wingmen\nTank=UTB\nName=A\nTank=UTB\nName=B\n");
        run(&mut w, 2.0);
        let (a, b) = (w.units[1].id, w.units[2].id);
        for (i, met) in [(1, b), (2, a)] { (w.units[i].stall, w.units[i].met) = (1.0, met); }
        for i in [1, 2] {
            let mut p = w.ai.pilots[&w.units[i].id].clone();
            let c = w.decide(i, &mut p, 4).0;
            assert_eq!(c.lift, if a.min(b) == w.units[i].id { 1.0 } else { 0.0 });
            assert!(c.lift == 0.0 || c.aim_rate.y == 0.0);
        }
    }
    /// A better spot is often nearer than what counts as arrived. The way there still
    /// has to begin, or a tank that can't see its target would stay put for ever.
    #[test]
    fn even_a_near_goal_is_set_out_for() {
        let mut w = world("");
        w.units[0].yaw = 0.0;
        let me = w.units[0].clone();
        let to = flat(me.pos) + nose(me.yaw) * 50.0;
        let mut p = Pilot::default();
        w.go(&me, &mut p, to, 96.0);
        let c = w.steer(&me, &mut p, 1);
        assert!(c.drive.y == 1.0 && !p.route.is_empty() && !p.there);
        w.steer(&me, &mut p, 2);
        assert!(p.route.is_empty() && p.there);
    }
}
