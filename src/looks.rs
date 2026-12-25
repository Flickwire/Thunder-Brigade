//! What shots and explosions look like: trails of flame and smoke, balls of
//! plasma, pictures of fire, and the light all of them throw. None of this
//! changes the battle; it only follows it.
use crate::render::{Batch, Camera, Item, Lamp};
use glam::{Mat4, Vec3, Vec4};
use std::collections::{HashMap, HashSet};
use thunder_brigade::{assets::ui::Atlas, shape::AXES, sim::{BlastKind, Class, MISSILE, PLASMA, Shot, World}};

/// The models of missiles, long-range missiles and mines, by nation.
pub const MODELS: [&str; 13] = ["TH1", "TH2", "MH1", "MH2", "UH1", "UH2", "TR1", "MR1", "UR1", "TM1", "MM1", "UM1", "UM2"];
/// A thousand of the original's units, in metres: the length of most pieces.
const PIECE: f32 = 15.625;
/// How far behind a piece's start the shot is once the flame has gone through.
const FLAME: f32 = 4.0 * PIECE;
/// Nothing is shown of shots that stay further from the eye than this.
const FAR: f32 = 70.0 * 16.0;

#[derive(Clone, Copy, PartialEq)]
enum Shape { Near, Short, Long }
#[derive(Clone)]
struct Piece { shape: Shape, start: f32, from: Vec3, to: Vec3, wide: Vec3, laid: bool, passed: Option<f32> }
/// The trail of one shot, which outlives it.
struct Trail { shot: Shot, pieces: Vec<Piece>, hit: Option<f32>, clock: f32, flown: f32, balls: [f32; 7] }
/// The trail of a long-range missile, laid as it goes.
struct Long { last: Vec3, flown: f32, pieces: Vec<Piece>, gone: Option<f32> }

#[derive(Default)]
pub struct Looks { trails: HashMap<u32, Trail>, skip: HashSet<u32>, long: HashMap<u32, Long>, shown: usize, now: f32 }

/// See-through things have to be drawn from the back to the front.
struct Sheet { depth: f32, at: [Vec3; 4], uv: [f32; 4], color: Vec4 }

fn chance(n: u32) -> f32 { let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x5bd1; x ^= x >> 15; x = x.wrapping_mul(0x85EB_CA6B); x ^= x >> 13; (x >> 8) as f32 / (1 << 24) as f32 }

impl Looks {
    /// Starts afresh, for a new battle.
    pub fn clear(&mut self) { *self = Self::default(); }

    /// Follows the battle. Call it once for each picture.
    pub fn follow(&mut self, w: &World, cam: &Camera) {
        let dt = (w.time - self.now).max(0.0);
        self.now = w.time;
        // Crowded trails fade sooner.
        let hurry = 1.0 + ((self.shown as f32 - 30.0) / 30.0).clamp(0.0, 5.0);
        let mut here = HashSet::new();
        for s in &w.shots {
            here.insert(s.number);
            if self.skip.contains(&s.number) { continue; }
            if let Some(t) = self.trails.get_mut(&s.number) { t.shot = s.clone(); continue; }
            let (d, end) = (cam.eye - s.from, s.at(s.length) - s.from);
            let u = (d.dot(end) / end.length_squared().max(1.0)).clamp(0.0, 1.0);
            if (s.from + end * u).distance(cam.eye) > FAR { self.skip.insert(s.number); continue; }
            self.trails.insert(s.number, Trail::new(s, cam.eye));
        }
        self.skip.retain(|n| here.contains(n));
        for (n, t) in &mut self.trails {
            if !here.contains(n) && t.hit.is_none() { t.hit = Some(t.clock); }
            t.step(dt, if t.hit.is_some() { hurry } else { 1.0 }, cam.eye);
        }
        self.trails.retain(|_, t| t.hit.is_none_or(|h| t.clock < h + t.fade()));

        let flying: HashSet<u32> = w.strikes.iter().filter(|s| s.at != s.from).map(|s| s.owner).collect();
        for s in w.strikes.iter().filter(|s| s.at != s.from) {
            let l = self.long.entry(s.owner).or_insert(Long { last: s.from, flown: 0.0, pieces: vec![], gone: None });
            while l.gone.is_none() && l.last.distance(s.at) > 0.5 {
                // Pieces are laid ahead of the flame, the way it is heading.
                let way = (s.at - l.last).normalize_or(Vec3::Y);
                let step = (s.at - l.last).length().min(PIECE);
                if l.pieces.last().is_none_or(|p| l.flown >= p.start + PIECE) {
                    let shape = if l.last.distance(cam.eye) < 10.0 * PIECE * 1.024 { Shape::Near } else { Shape::Short };
                    l.pieces.push(Piece { shape, start: l.flown, from: l.last, to: l.last + way * PIECE, wide: across(way, cam.eye - l.last), laid: true, passed: None });
                    if l.pieces.len() > 64 { l.pieces.remove(0); }
                }
                l.last += way * step;
                l.flown += step;
            }
        }
        for (id, l) in &mut self.long {
            if !flying.contains(id) && l.gone.is_none() { l.gone = Some(w.time); }
            for p in &mut l.pieces { if p.passed.is_none() && (l.flown >= p.start + FLAME || l.gone.is_some()) { p.passed = Some(w.time); } }
        }
        self.long.retain(|_, l| l.gone.is_none_or(|g| w.time < g + 2.0));
    }

    /// Everything see-through in the battle, ready to draw.
    pub fn draw(&mut self, w: &World, cam: &Camera, a: &Atlas) -> Batch {
        let mut out: Vec<Sheet> = vec![];
        self.shown = 0;
        for t in self.trails.values() {
            if t.shot.weapon == PLASMA { t.balls(a, cam, &mut out); continue; }
            for p in &t.pieces {
                let Some(f) = stage(t.flown - p.start, p.passed.map(|at| t.clock - at), t.fade()) else { continue };
                self.shown += 1;
                if t.shot.twin { for side in [-1.0, 1.0] { strip(a, cam, p, f, t.shot.apart * side, &mut out); } } else { strip(a, cam, p, f, Vec3::ZERO, &mut out); }
            }
        }
        for l in self.long.values() { for p in &l.pieces {
            let Some(f) = stage(l.flown - p.start, p.passed.map(|at| w.time - at), 2.0) else { continue };
            self.shown += 1;
            strip(a, cam, p, f, Vec3::ZERO, &mut out);
        } }
        for b in w.blasts.iter().filter(|b| b.age >= 0.0 && b.pos.distance(cam.eye) < 2080.0) {
            let name = match b.kind { BlastKind::Fire => "RExplosion", BlastKind::Ground => "ground", BlastKind::Building => "building_explosion", BlastKind::Regen => "regen" };
            picture(a, cam, name, b.age / b.kind.time(), b.pos, b.size, &mut out);
        }
        out.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        let mut b = Batch::new(a.white);
        for s in out { b.sprite(s.at, s.uv, s.color); }
        b
    }

    /// Light from fire on the ground and models, and the shadows under tanks.
    pub fn lamps(&self, w: &World, cam: &Camera, day: f32) -> Vec<Lamp> {
        let mut out = vec![];
        for b in w.blasts.iter().filter(|b| b.age >= 0.0) {
            let power = 1.0 - 1.5 * b.age / b.kind.time();
            let reach = b.size * match b.kind { BlastKind::Building if b.size > 79.0 && b.size < 81.0 => 3.0, _ => 1.5 };
            if power > 0.0 { out.push(Lamp { at: b.pos, reach, power, tall: false }); }
        }
        for t in self.trails.values().filter(|t| t.shot.weapon == PLASMA) {
            let x = t.clock / t.shot.life.max(0.1);
            let power = (1.7 - x).clamp(0.0, 1.0);
            if power > 0.0 { out.push(Lamp { at: t.shot.from + t.shot.dir * t.flown * 0.75, reach: 46.9, power, tall: false }); }
        }
        let flat = |a: Vec3, b: Vec3| (a.x - b.x).hypot(a.z - b.z) / 16.0;
        for (i, u) in w.units.iter().enumerate().filter(|(_, u)| u.class == Class::Vehicle && u.alive()) {
            let c = flat(u.pos, cam.eye);
            // The player's own tank has no shadow, not even from outside.
            if i > 0 && day >= 0.51 && c < 30.0 { out.push(Lamp { at: u.pos, reach: 24.0, power: -0.5 * day * ((900.0 - c * c) / 611.0).min(1.0), tall: true }); }
            // Sensors that scan come with a headlight.
            let power = (1.0 - day) * ((6400.0 - c * c) / 2800.0).clamp(0.0, 1.0);
            if i > 0 && u.active && power > 0.1 { out.push(Lamp { at: u.pos + thunder_brigade::sim::forward(u.yaw, u.pitch) * 112.0, reach: 112.0, power, tall: true }); }
        }
        out
    }

    /// Missiles and mines, which are models.
    pub fn models(&self, w: &World) -> Vec<Item> {
        let nation = |id: u32| match w.units.iter().chain(&w.wrecks).find(|u| u.id == id).and_then(|u| u.kind.bytes().next()) { Some(b'T') => "T", Some(b'M') => "M", _ => "U" };
        let along = |at: Vec3, d: Vec3| { let d = d.normalize_or(Vec3::NEG_Z); Mat4::from_translation(at) * Mat4::from_rotation_y((-d.x).atan2(-d.z)) * Mat4::from_rotation_x(d.y.clamp(-1.0, 1.0).asin()) * AXES };
        let mut out = vec![];
        for t in self.trails.values().filter(|t| t.shot.weapon == MISSILE && t.hit.is_none()) {
            let s = &t.shot;
            // It rides at the tip of its flame.
            let d = t.flown + PIECE / 2.0;
            out.push((format!("{}H{}", nation(s.owner), if s.gun.damage > 40.0 { 2 } else { 1 }), along(s.at(d), s.at(d + 0.2) - s.at(d)), [0.0; 3]));
        }
        for s in w.strikes.iter().filter(|s| s.at != s.from) {
            let Some(l) = self.long.get(&s.owner) else { continue };
            let way = l.pieces.last().map_or(Vec3::Y, |p| p.to - p.from);
            out.push((format!("{}R1", ["U", "M", "T"][s.team as usize % 3]), along(s.at + way.normalize_or(Vec3::Y) * PIECE / 2.0, way), [0.0; 3]));
        }
        for m in &w.mines { let n = nation(m.owner); out.push((format!("{n}M{}", if n == "U" && m.damage > 30.0 { 2 } else { 1 }), Mat4::from_translation(m.pos) * AXES, [0.0; 3])); }
        out
    }
}

/// How far along its 32 pictures a piece of a trail is, if it can be seen. First the
/// flame runs through it, and then the smoke fades.
fn stage(gone: f32, since: Option<f32>, fade: f32) -> Option<usize> {
    let p = match since { _ if gone <= 0.0 => return None, Some(t) => 0.25 + 0.75 * t / fade, None => 0.25 * (gone / FLAME).min(1.0) };
    (p <= 1.0).then(|| (p * 31.0).round() as usize)
}
/// The width of a strip that shows its flat side to the eye.
fn across(way: Vec3, eye: Vec3) -> Vec3 { way.cross(eye).normalize_or(way.any_orthonormal_vector()) * PIECE / 10.0 }

impl Trail {
    fn new(s: &Shot, eye: Vec3) -> Self {
        let mut pieces = vec![];
        let mut d = 0.0;
        while s.weapon != PLASMA && pieces.len() < 50 {
            let shape = if s.at(d).distance(eye) < 160.0 { Shape::Near } else if d >= s.bend() && d + 4.0 * PIECE <= s.length { Shape::Long } else { Shape::Short };
            let long = if shape == Shape::Long { 4.0 * PIECE } else { PIECE };
            if d + long > s.length { break; }
            pieces.push(Piece { shape, start: d, from: s.at(d), to: s.at(d + long), wide: Vec3::ZERO, laid: false, passed: None });
            d += long;
        }
        Trail { shot: s.clone(), pieces, hit: None, clock: 0.0, flown: 0.0, balls: std::array::from_fn(|i| 0.75 + 0.5 * chance(s.number * 7 + i as u32)) }
    }
    /// How long the smoke lasts.
    fn fade(&self) -> f32 { match self.shot.weapon { MISSILE => 2.0, PLASMA => 2.3, _ => 0.7 } }
    fn step(&mut self, dt: f32, hurry: f32, eye: Vec3) {
        self.clock = if self.hit.is_none() { self.shot.age } else { self.clock + dt * hurry };
        // Once it has hit, what is behind it burns on.
        self.flown = match self.hit {
            Some(h) if self.shot.weapon == PLASMA => { let t = (self.clock - h).min(1.0); self.shot.length + self.shot.gun.top * (t - t * t / 2.0) }
            Some(h) => self.shot.length + self.shot.gun.top * (self.clock - h),
            None => self.shot.flown(self.shot.age),
        };
        for p in &mut self.pieces {
            if !p.laid {
                let long = if p.shape == Shape::Long { 4.0 * PIECE } else { PIECE };
                (p.from, p.to) = (self.shot.at(p.start), self.shot.at(p.start + long));
                p.wide = across((p.to - p.from).normalize_or(Vec3::Y), eye - p.from);
                p.laid = self.flown > p.start;
            }
            if p.passed.is_none() && self.flown >= p.start + FLAME { p.passed = Some(self.clock - (self.flown - p.start - FLAME) / self.shot.gun.top); }
        }
    }
    /// Seven balls strung out along the way, small behind and big in front.
    fn balls(&self, a: &Atlas, cam: &Camera, out: &mut Vec<Sheet>) {
        let x = self.clock / self.shot.life.max(0.1);
        for (i, k) in self.balls.iter().enumerate() {
            let s = i as f32 * 0.15;
            if x < s { continue; }
            let size = 28.1 * (1.0 - 0.7 * (1.0 - 2.0 * s).max(0.0));
            picture(a, cam, "plasma", (x - s) * k, self.shot.from + self.shot.dir * self.flown * (0.2 + 0.8 * s), size, out);
        }
    }
}

/// A picture that always faces the eye, part way through its frames.
fn picture(a: &Atlas, cam: &Camera, name: &str, part: f32, at: Vec3, half: f32, out: &mut Vec<Sheet>) {
    let f = a.frames(name);
    if !(0.0..1.0).contains(&part) || f.is_empty() { return; }
    let (r, u, ahead) = (cam.view.row(0).truncate(), cam.view.row(1).truncate(), -cam.view.row(2).truncate());
    let depth = (at - cam.eye).dot(ahead);
    if depth <= 0.25 { return; }
    // The original puts the whole picture as near as its front, so nothing within
    // it cuts it.
    let near = (depth - half).max(1.1);
    let k = near / depth;
    let mid = cam.eye + (at - cam.eye) * k;
    // Frames are cut down to what is in them, so each keeps its own place.
    let whole = f.iter().map(|g| (g.x + g.w).max(g.y + g.h)).fold(1.0, f32::max);
    let t = part * f.len() as f32;
    let mix = ((t.fract() * 4.0).floor() / 4.0, t as usize);
    for (i, strength) in [(mix.1, 1.0 - mix.0), (mix.1 + 1, mix.0)] {
        let Some(g) = f.get(i.min(f.len() - 1)).filter(|g| g.w > 0.0 && strength > 0.0) else { continue };
        let on = |x: f32, y: f32| mid + (r * (x / whole * 2.0 - 1.0) + u * (1.0 - y / whole * 2.0)) * half * k;
        out.push(Sheet { depth: near, at: [on(g.x, g.y), on(g.x + g.w, g.y), on(g.x + g.w, g.y + g.h), on(g.x, g.y + g.h)], uv: g.uv, color: Vec4::new(1.0, 1.0, 1.0, strength) });
    }
}

/// One piece of a trail: a ribbon, or up close a cross of ribbons and a puff.
fn strip(a: &Atlas, cam: &Camera, p: &Piece, frame: usize, shift: Vec3, out: &mut Vec<Sheet>) {
    let ahead = -cam.view.row(2).truncate();
    let depth = |v: Vec3| (v - cam.eye).dot(ahead);
    let (from, to) = (p.from + shift, p.to + shift);
    if depth(from) < 0.0 && depth(to) < 0.0 { return; }
    let get = |name: &str| a.frames(name).get(frame).copied().filter(|g| g.w > 0.0);
    let mid = depth((from + to) / 2.0);
    // Pictures run along the path from their top row.
    let mut ribbon = |g: thunder_brigade::assets::ui::Frame, l: Vec3, r: Vec3| out.push(Sheet { depth: mid, at: [from + l, from + r, to + r, to + l], uv: g.uv, color: Vec4::ONE });
    match p.shape {
        Shape::Near => {
            let way = (to - from).normalize_or(Vec3::Y);
            let right = way.cross(Vec3::Y).normalize_or(Vec3::X);
            let up = right.cross(way);
            let w = PIECE / 10.0 * std::f32::consts::FRAC_1_SQRT_2;
            if let Some(g) = get("trail near") { for (x, y) in [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)] { ribbon(g, (right * x + up * y) * w, Vec3::ZERO); } }
            if let Some(g) = get("puff") {
                let (x, y) = (right * PIECE / 10.0, up * PIECE / 10.0);
                out.push(Sheet { depth: depth(from), at: [from - x + y, from + x + y, from + x - y, from - x - y], uv: g.uv, color: Vec4::ONE });
            }
        }
        shape => if let Some(g) = get(if shape == Shape::Long { "trail long" } else { "trail" }) { ribbon(g, -p.wide, p.wide); },
    }
}

/// Sounds that go on: what is flying, turning, opening or scanning near the ear.
/// Each comes with a key of its own, a place and a change in decibels.
pub fn hums(w: &World, was: &mut HashMap<u32, glam::Vec2>, dt: f32) -> Vec<(u64, &'static str, Vec3, f32)> {
    let ear = w.player().pos;
    let mut out = vec![];
    for s in w.shots.iter().filter(|s| s.weapon == MISSILE && s.pos.distance(ear) < FAR) { out.push((1 << 40 | s.number as u64, "MissileFly01", s.pos, 0.0)); }
    for s in w.strikes.iter().filter(|s| s.at != s.from) { out.push((2 << 40 | s.owner as u64, "MissileFly01", s.at, 0.0)); }
    for u in w.units.iter().filter(|u| u.class != Class::Vehicle) {
        let d = u.pos.distance(ear);
        if u.kind == "TSensor" && d < 640.0 { out.push((3 << 40 | u.id as u64, "MoveRadarLoop", u.pos, 0.0)); }
        if !(u.class == Class::Turret || u.kind.ends_with("Launcher")) { continue; }
        let old = was.insert(u.id, u.barrel).unwrap_or(u.barrel);
        let speed = ((u.barrel - old).abs().max_element() / dt.max(1e-3)).to_degrees() / 25.0;
        if speed > 0.01 && d < 560.0 { out.push((4 << 40 | u.id as u64, match u.team { 0 => "MoveTurret09L", 1 => "MoveTurret08L", _ => "MoveTurret06L" }, u.pos, -30.0 + 30.0 * speed.min(1.0))); }
    }
    for (i, d) in w.doors.iter().enumerate().filter(|(_, d)| d.open > 0.0 && d.open < 1.0) {
        if let Some(b) = w.unit(d.base).filter(|b| b.pos.distance(ear) < 800.0) { out.push((5 << 40 | i as u64, "MoveTurret06L", b.pos, 0.0)); }
    }
    out
}
