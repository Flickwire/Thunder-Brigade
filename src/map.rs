//! The map: over the whole screen in battle, and in a frame in briefings.
//!
//! Places are in cells here, x east and y north, and everything on the screen is
//! laid out as on the original's 640x480 one.
use crate::{hud::{Pen, face, rgb, title, zoomed}, render::{Batch, FLAT_VS, Program, Renderer, screen}};
use glam::{Vec2, Vec3, Vec4, ivec2, vec2, vec3, vec4};
use glow::HasContext;
use sdl3::{event::Event as Sdl, keyboard::Keycode, mouse::MouseButton, video::Window};
use thunder_brigade::{
    assets::{planet::Picture, scenario::{Page, Scenario, coords}, ui::{APART, Atlas}},
    input::PadState,
    sim::{Doing, Class, Order, Unit, World, to_engine},
    terrain::CELL,
};
use std::{sync::mpsc, thread};

/// At zoom 0 a cell is one of the original's pixels; every step doubles that.
pub(crate) const CLOSEST: i32 = 3;
const FARTHEST: i32 = -3;
const WHITE: Vec4 = Vec4::ONE;
const GREY: Vec4 = vec4(0.753, 0.753, 0.753, 1.0);
const BLACK: Vec4 = vec4(0.0, 0.0, 0.0, 1.0);
/// The small view of the battle: left, top, width and height.
const INSET: [f32; 4] = [16.0, 344.0, 160.0, 120.0];
/// Left edge of the lines about the wingmen, and how far apart they are.
const CREW: (f32, f32) = (198.0, 9.0);

pub fn cell(p: Vec3) -> Vec2 { vec2(p.x, -p.z) / CELL }

/// What part of the world is shown, and how large.
#[derive(Clone, Copy, Debug)]
pub struct View { pub(crate) mid: Vec2, pub(crate) zoom: i32, pub(crate) size: Vec2, s: f32 }
impl View {
    /// `s` is how many screen pixels make up one of the original's.
    pub fn new(mid: Vec2, zoom: i32, size: Vec2, s: f32) -> Self {
        // Whole pixels, so that the picture stays sharp as it slides.
        let k = (zoom as f32).exp2() * s;
        // The original's middle is a cell north of what it shows.
        Self { mid: vec2((mid.x * k).floor(), ((mid.y + 1.0) * k).round()) / k, zoom, size, s }
    }
    pub(crate) fn scale(&self) -> f32 { (self.zoom as f32).exp2() }
    pub fn place(&self, at: Vec2) -> Vec2 { self.size / 2.0 + (at - self.mid) * vec2(1.0, -1.0) * self.scale() }
    pub fn cell(&self, p: Vec2) -> Vec2 { self.mid + (p - self.size / 2.0) * vec2(1.0, -1.0) / self.scale() }
    /// Symbols get smaller as the map does.
    pub(crate) fn icons(&self) -> usize { (-self.zoom).clamp(0, 2) as usize }
}

/// The farthest zoom: the closest one that still shows the whole planet.
pub(crate) fn farthest(land: Vec2, size: Vec2) -> i32 { (FARTHEST..=CLOSEST).rev().find(|&z| (land * (z as f32).exp2()).cmple(size).all()).unwrap_or(FARTHEST) }

/// Whose symbol it is, which sets the colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Look { Own, Known, Foe(u8), Flag, Player(usize) }

/// A symbol on the map. Lists of them run from the bottom one to the top one.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    pub id: Option<u32>, pub at: Vec2, pub look: Look, pub kind: usize, pub target: bool, pub name: String,
    /// A wingman's name.
    pub crew: Option<String> }
impl Mark {
    pub(crate) fn frame(&self, size: usize, lit: bool) -> usize {
        let first = match self.look {
            Look::Flag => return 396 + size + 3 * lit as usize,
            Look::Player(dir) => return 402 + 32 * size + 16 * lit as usize + dir,
            Look::Own => 0, Look::Known => 78, Look::Foe(team) => 156 + 78 * (team as usize % 3),
        };
        first + 39 * lit as usize + 13 * size + self.kind
    }
    fn unit(u: &Unit, mine: u8, seen: bool) -> Self {
        Self {
            id: Some(u.id), at: cell(u.pos), look: if u.team == mine { Look::Own } else if seen { Look::Foe(u.team) } else { Look::Known }, kind: symbol(&u.kind, u.class == Class::Vehicle),
            target: u.target, crew: u.wingman.then(|| u.callsign.clone()),
            name: if u.callsign.is_empty() { title(&u.kind) } else { format!("{} ({})", title(&u.kind), u.callsign) },
        }
    }
    fn flag(at: Vec2) -> Self { Self { id: None, at, look: Look::Flag, kind: 0, target: false, name: String::new(), crew: None } }
}

/// Which symbol stands for a kind of object.
pub(crate) fn symbol(kind: &str, vehicle: bool) -> usize {
    let rest = kind.get(1..).unwrap_or("");
    if vehicle { return match rest.get(..2) { Some("TS") => 7, Some("TB") => 8, Some("TH") => 9, Some("TD") => 10, _ => 11 }; }
    match rest { "Command" => 0, "Depot" => 1, "Spaceship" => 2, "Sensor" => 3, "Turret" => 4, "Launcher" => 5, _ => 6 }
}

/// How far a unit uncovers the map, in cells: less than its sensors reach.
fn sight(u: &Unit) -> f32 { if u.class == Class::Vehicle && u.gear[2] == 0 { 0.0 } else { u.sight * 75.0 } }

/// All there is to show in battle.
fn marks(w: &World, flags: &[Vec2]) -> Vec<Mark> {
    let p = w.player();
    let of = |own: bool, vehicle: bool| w.units[1..].iter().filter(move |u| (u.team == p.team) == own && (u.class == Class::Vehicle) == vehicle);
    let mut out: Vec<Mark> = flags.iter().map(|&f| Mark::flag(f)).collect();
    // Known buildings stay, even ones that nobody has seen fall.
    out.extend(of(false, false).chain(&w.wrecks).filter(|u| w.known.contains(&u.id)).map(|u| Mark::unit(u, p.team, w.visible.contains(&u.id))));
    out.extend(of(true, false).map(|u| Mark::unit(u, p.team, true)));
    out.extend(of(false, true).filter(|u| w.visible.contains(&u.id)).map(|u| Mark::unit(u, p.team, true)));
    out.extend(w.strikes.iter().filter(|s| s.team == p.team).map(|s| Mark { look: Look::Own, kind: 12, ..Mark::flag(cell(s.at)) }));
    out.extend(of(true, true).map(|u| Mark::unit(u, p.team, true)));
    // Bearings run clockwise from north.
    let dir = (-p.yaw / std::f32::consts::TAU * 16.0).round().rem_euclid(16.0) as usize % 16;
    out.push(Mark { look: Look::Player(dir), target: false, name: format!("{} (Player)", title(&p.kind)), ..Mark::unit(p, p.team, true) });
    out
}

/// The buildings that a briefing gives away.
fn plans(s: &Scenario) -> Vec<Mark> {
    let mine = s.player.team;
    let list = |own: bool| s.units.iter().filter(move |u| u.building && !u.decorative && !u.inactive && !u.destroyed && (u.team == mine) == own);
    let mark = |u: &thunder_brigade::assets::scenario::Unit| {
        let f = &s.federations[u.team as usize % 3];
        let look = if u.team == mine { Look::Own } else if f.disclose_buildings || (f.disclose_targets && u.target) { Look::Foe(u.team) } else if u.seen { Look::Known } else { return None };
        Some(Mark { look, kind: symbol(&u.kind, false), target: u.target, ..Mark::flag(cells(u.pos)) })
    };
    list(false).chain(list(true)).filter_map(mark).collect()
}

/// From game units.
pub(crate) fn cells(p: Vec2) -> Vec2 { let p = to_engine(p); cell(vec3(p.x, 0.0, p.y)) }

/// Where a symbol of this size goes, on whole pixels.
pub(crate) fn corner(v: &View, at: Vec2, w: f32, h: f32) -> Vec2 { (v.place(at) * v.s).floor() / v.s - (vec2(w, h) / 2.0).ceil() }

/// The topmost symbol at a point. `solid` tells whether a frame has a pixel
/// there; `slack` also takes the nearest one within that distance.
pub(crate) fn pick(v: &View, list: &[Mark], p: Vec2, slack: f32, size: impl Fn(usize) -> Vec2, solid: impl Fn(usize, Vec2) -> bool) -> Option<usize> {
    let hit = list.iter().rposition(|m| {
        let f = m.frame(v.icons(), false);
        let q = p - corner(v, m.at, size(f).x, size(f).y);
        q.cmpge(Vec2::ZERO).all() && q.cmplt(size(f)).all() && solid(f, q)
    });
    let near = |i: &usize| v.place(list[*i].at).distance(p);
    hit.or_else(|| (0..list.len()).rev().filter(|i| near(i) < slack).min_by(|a, b| near(a).total_cmp(&near(b))))
}

/// `lines` are drawn dotted, each from one place to another.
#[allow(clippy::too_many_arguments)]
pub(crate) fn symbols(d: &mut Pen, v: &View, list: &[Mark], lines: &[[Vec2; 2]], lit: Option<usize>, chosen: Option<u32>, k: f32, apart: bool) {
    let n = v.icons();
    let put = |d: &mut Pen, f: usize, at: Vec2| {
        let Some(g) = d.a.frames("MapBitmaps").get(f).copied() else { return };
        let at = corner(v, at, g.w, g.h);
        d.frame("MapBitmaps", f, at, WHITE);
        // The same symbol with other insides.
        if apart && let Some((f, c)) = recolour(f) { d.frame("MapFill", f, at, c); }
    };
    let shown = |at: Vec2| { let p = v.place(at); p.cmpgt(Vec2::splat(-40.0)).all() && p.cmplt(v.size + 40.0).all() };
    for m in list.iter().filter(|m| m.target && shown(m.at)) { put(d, 390 + n, m.at); }
    // Dots with gaps of their own size.
    for l in lines {
        let (a, b) = (v.place(l[0]), v.place(l[1]));
        let long = (b - a).abs().max_element();
        for i in (0..long as i32).step_by(2) {
            let p = ((a + (b - a) * i as f32 / long) * v.s).floor() / v.s;
            if p.cmpge(Vec2::ZERO).all() && p.cmplt(v.size).all() { d.rect(p.x, p.y, 1.0, 1.0, WHITE); }
        }
    }
    for (i, m) in list.iter().enumerate().filter(|(_, m)| shown(m.at)) {
        let f = m.frame(n, lit == Some(i));
        if apart && matches!(m.look, Look::Known | Look::Foe(_)) && let Some(g) = d.a.frames("MapBitmaps").get(f).copied() {
            let (mid, r) = (corner(v, m.at, g.w, g.h) + vec2(g.w, g.h) / 2.0, g.w.max(g.h) * 0.75 + 1.0);
            let c = if m.look == Look::Known { GREY } else { rgb(APART[1]) };
            let ends = [vec2(0.0, -r), vec2(r, 0.0), vec2(0.0, r), vec2(-r, 0.0)];
            for (w, c) in [(3.0, BLACK), (1.2, c)] { for k in 0..4 { d.line(mid + ends[k], mid + ends[(k + 1) % 4], w, c); } }
        }
        put(d, f, m.at);
        if m.id.is_some() && m.id == chosen { put(d, 393 + n, m.at); }
        if v.zoom >= 0 && let Some(name) = &m.crew {
            let p = corner(v, m.at, 0.0, 0.0);
            let (c, at) = (if apart { rgb(APART[0]) } else { vec4(0.106, 0.482, 0.0, 1.0) }, p + vec2(0.0, 13.0));
            if k == 1.0 { d.aligned("SmallHudFont", at.x, at.y, 0.5, name, c); }
            else { let half = (d.a.width("SmallHudFont", name) / 2.0).floor(); zoomed(d, at, k, |d| d.text(face("SmallHudFont", k), at.x - half, at.y, name, c)); }
        }
    }
}

/// What goes over a frame of `MapBitmaps` for those who can't tell red from
/// green: a frame of `MapFill`, and its colour.
fn recolour(f: usize) -> Option<(usize, Vec4)> {
    // Sets of 39, each plain then lit, own, known and three foes; then the discs.
    let (to, c, lit) = match f { 0..390 => (f % 39, match f / 78 { 0 => rgb(APART[0]), 1 => vec4(0.45, 0.45, 0.45, 1.0), _ => rgb(APART[1]) }, f / 39 % 2), 390..393 => (f - 351, rgb(APART[2]), 0), _ => return None };
    Some((to, c.lerp(WHITE, lit as f32 / 3.0)))
}

/// What a click with a wingman selected would do.
fn action(m: Option<&Mark>) -> &'static str {
    match m { Some(Mark { look: Look::Player(_), .. }) => "return", Some(Mark { id: Some(_), look: Look::Known | Look::Foe(_), .. }) => "attack", _ => "fly to" }
}

/// A click on the map: selects a wingman, or sends the selected one off.
fn order(w: &mut World, chosen: &mut Option<u32>, m: Option<&Mark>, at: Vec2) {
    if let Some(m) = m && m.crew.is_some() { *chosen = m.id; return; }
    let Some(id) = chosen.take() else { return };
    match (action(m), m.and_then(|m| m.id)) {
        ("return", _) => { w.does(Doing::Recall(id)); }
        ("attack", Some(foe)) => { w.does(Doing::Send(id, Order::Attack(foe))); }
        _ => { let (x, z) = (at.x * CELL, -at.y * CELL); let to = vec3(x, w.terrain.height(x, z), z); w.does(Doing::Send(id, Order::FlyTo(to))); }
    }
}

/// A path's stretches.
fn stretches(p: &[Vec2]) -> Vec<[Vec2; 2]> { p.windows(2).map(|l| [cells(l[0]), cells(l[1])]).collect() }

/// The battle's map and how the player left it.
pub struct Map {
    pub open: bool,
    /// Colours and shapes that don't rest on telling red from green.
    pub apart: bool,
    zoom: i32, land: Vec2,
    /// The pointer, in the 640x480 layout, and what moves it.
    at: Vec2, push: Vec2, pad: bool,
    click: bool, held: bool, step: i32,
    chosen: Option<u32>,
    line: Vec<[Vec2; 2]>, flags: Vec<Vec2>, told: bool,
    /// None only in tests, which have no graphics card.
    chart: Option<Chart>,
}

impl Map {
    pub fn new(r: &Renderer, p: &Picture, s: &Scenario) -> Result<Self, String> {
        let mut chart = Chart::new(r)?;
        chart.load(r, p)?;
        Ok(Self { chart: Some(chart), ..Self::blank(vec2(p.w as f32, p.h as f32), s) })
    }

    fn blank(land: Vec2, s: &Scenario) -> Self {
        // Nothing is dark once every enemy shows all it has.
        let told = s.units.iter().filter(|u| u.team != s.player.team).all(|u| { let f = &s.federations[u.team as usize % 3]; f.disclose_buildings && f.disclose_vehicles });
        Self { open: false, apart: false, zoom: 0, land, at: Vec2::ZERO, push: Vec2::ZERO, pad: false, click: false, held: false, step: 0, chosen: None, line: stretches(&s.line), flags: s.flags.iter().map(|&p| cells(p)).collect(), told, chart: None }
    }

    pub fn toggle(&mut self, open: bool) { (self.open, self.chosen, self.click, self.held, self.at) = (open, None, false, false, Vec2::splat(f32::NAN)); }
    pub fn close(&mut self) { self.toggle(false); }
    /// For taking pictures.
    pub fn show(&mut self, zoom: i32, at: Option<Vec2>) { self.toggle(true); self.zoom = zoom; if let Some(p) = at { self.at = p; } }

    /// True if the event was for the map.
    pub fn event(&mut self, e: &Sdl, win: &Window) -> bool {
        let to = |x: f32, y: f32| vec2(x, y) * 480.0 / win.size().1.max(1) as f32;
        match e {
            _ if !self.open => return false,
            Sdl::KeyDown { keycode: Some(Keycode::Plus | Keycode::Equals | Keycode::KpPlus), .. } => self.step = 1,
            Sdl::KeyDown { keycode: Some(Keycode::Minus | Keycode::KpMinus), .. } => self.step = -1,
            Sdl::MouseWheel { y, .. } => self.step = y.signum() as i32,
            Sdl::MouseMotion { x, y, .. } => (self.at, self.pad) = (to(*x, *y), false),
            Sdl::MouseButtonDown { x, y, mouse_btn: MouseButton::Left, .. } => (self.at, self.pad, self.click, self.held) = (to(*x, *y), false, true, true),
            Sdl::MouseButtonUp { mouse_btn: MouseButton::Left, .. } => self.held = false,
            _ => return false,
        }
        true
    }

    /// Takes the buttons that work the map, and leaves the tank the rest.
    pub fn buttons(&mut self, now: PadState, was: &PadState) -> PadState {
        if now.map && !was.map { self.toggle(!self.open); self.pad = true; }
        if !self.open { return now; }
        self.push = now.right;
        if now.right != Vec2::ZERO { self.pad = true; }
        let zoom = |p: &PadState| ((p.next || p.rt > 0.5) as i32, (p.prev || p.lt > 0.5) as i32);
        let (a, b) = (zoom(&now), zoom(was));
        if a != b { self.step = (a.0 - b.0).max(0) - (a.1 - b.1).max(0); }
        if now.climb && !was.climb { (self.click, self.pad) = (true, true); }
        self.held = if self.pad { now.climb } else { self.held };
        if now.descend && !was.descend && self.chosen.take().is_none() { self.close(); }
        PadState { left: now.left, pause: now.pause, restart: now.restart, sensors: now.sensors, target: now.target, dpad: now.dpad, ..Default::default() }
    }

    fn view(&self, w: &World, size: (u32, u32)) -> View {
        let s = size.1 as f32 / 480.0;
        View::new(cell(w.player().pos), self.zoom, vec2(size.0 as f32 / s, 480.0), s)
    }

    /// The picture that everything else goes on.
    pub fn ground(&mut self, r: &Renderer, w: &World, size: (u32, u32)) -> Result<(), String> {
        let mine = w.player().team;
        let spots: Vec<_> = w.units.iter().filter(|u| u.team == mine).map(|u| (cell(u.pos), sight(u))).filter(|s| s.1 > 0.0).collect();
        let v = self.view(w, size);
        self.chart.as_mut().map_or(Ok(()), |c| c.draw(r, [0, 0, size.0 as i32, size.1 as i32], &v, (!self.told).then_some(&spots)))
    }

    /// Where the small view of the battle goes: left, bottom, width and height.
    pub fn inset(size: (u32, u32)) -> [i32; 4] {
        let s = size.1 as f32 / 480.0;
        let [x, y, w, h] = INSET.map(|v| (v * s).round() as i32);
        [x, size.1 as i32 - y - h, w, h]
    }

    /// Acts on what the player did, and draws the symbols, then what goes over
    /// the small view, and the pointer. Without `live` nothing can be clicked.
    /// `below` is where there is room for the name of what is pointed at, and `k`
    /// how large the names and the wingmen's lines are.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, w: &mut World, a: &Atlas, size: (u32, u32), dt: f32, live: bool, below: f32, k: f32) -> [Batch; 3] {
        let wide = size.0 as f32 / size.1 as f32 * 480.0;
        if self.at.is_nan() { self.at = vec2(wide, 480.0) / 2.0; }
        self.at = (self.at + self.push * vec2(1.0, -1.0) * self.push.length() * 420.0 * dt).clamp(Vec2::ZERO, vec2(wide, 480.0) - 1.0);
        self.push = Vec2::ZERO;
        let least = farthest(self.land, vec2(wide, 480.0));
        let (click, mut step) = (std::mem::take(&mut self.click) && live, std::mem::take(&mut self.step) * live as i32);

        let within = |x: f32, y: f32, w: f32, h: f32| self.at.cmpge(vec2(x, y)).all() && self.at.cmplt(vec2(x + w, y + h)).all();
        let buttons = [("GameMapZoomOut", wide - 80.0, -1, self.zoom > least), ("GameMapZoomIn", wide - 48.0, 1, self.zoom < CLOSEST)];
        let button = buttons.iter().find(|b| b.3 && within(b.1, 432.0, 32.0, 32.0)).map(|b| b.2);
        let mut wide_line = [0.0, a.width("SmallHudFont", "100%")];
        let crew: Vec<(u32, [String; 3])> = w.units.iter().filter(|u| u.wingman).map(|u| (u.id, [u.callsign.clone(), format!("{:.0}%", (u.health() * 100.0).max(1.0)), w.doing(u.id).into()])).collect();
        for (_, l) in &crew { wide_line[0] = a.width("SmallHudFont", &l[0]).max(wide_line[0]); }
        let columns = [CREW.0, CREW.0 + wide_line[0] + 10.0, CREW.0 + wide_line[0] + wide_line[1] + 20.0];
        let row = |i: usize| 468.0 - (crew.len() - i) as f32 * CREW.1;
        // Large lines grow up and right from the foot of the first column.
        let foot = vec2(CREW.0, 468.0);
        let line = (0..crew.len()).find(|&i| within(CREW.0, foot.y + (row(i) - foot.y) * k, (columns[2] + a.width("SmallHudFont", &crew[i].1[2]) - CREW.0) * k, CREW.1 * k));

        let list = marks(w, &self.flags);
        let v = self.view(w, size);
        let shape = |f: usize| a.frames("MapBitmaps").get(f).copied().unwrap_or_default();
        let covered = within(INSET[0] - 2.0, INSET[1] - 1.0, 164.0, 125.0);
        let hit = if button.is_some() || covered || line.is_some() { None } else {
            pick(&v, &list, self.at, if self.pad { 14.0 } else { 0.0 }, |f| vec2(shape(f).w, shape(f).h), |f, q| a.solid(&shape(f), q))
        };
        if click {
            if let Some(b) = button { step = b; }
            else if covered { self.close(); }
            else if let Some(i) = line { self.chosen = Some(crew[i].0); }
            else { order(w, &mut self.chosen, hit.map(|i| &list[i]), v.cell(self.at)); }
        }
        self.zoom = (self.zoom + step).clamp(least, CLOSEST);
        if self.chosen.is_some_and(|id| w.unit(id).is_none()) { self.chosen = None; }

        let pen = || Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s: v.s, dx: 0.0, dy: 0.0 };
        let mut under = pen();
        symbols(&mut under, &v, &list, &self.line, hit.filter(|_| live), self.chosen, k, self.apart);

        let mut d = pen();
        frame(&mut d);
        zoomed(&mut d, foot, k, |d| for (i, (_, l)) in crew.iter().enumerate() { for (x, t) in columns.iter().zip(l) { d.text(face("SmallHudFont", k), *x, row(i), t, if line == Some(i) && live { WHITE } else { GREY }); } });
        for (name, x, step, on) in buttons { if on { let over = button == Some(step) && live; d.frame(name, if over && self.held { 2 } else { over as usize }, vec2(x, 432.0), WHITE); } }
        let named = vec2(10.0, if k == 1.0 { below } else { below.floor() });
        if let Some(i) = hit && live { zoomed(&mut d, named, k, |d| d.text(face("SmallFont", k), named.x, named.y, &list[i].name, WHITE)); }

        let mut top = pen();
        if live { pointer(&mut top, self.at, self.chosen.map(|_| action(hit.map(|i| &list[i])))); }
        [under.b, d.b, top.b]
    }
}

/// A raised edge around the small view.
fn frame(d: &mut Pen) {
    let c = |v: f32| vec4(v, v, v - 0.03, 1.0);
    let [x, y, w, h] = INSET;
    for (x, y, w, h, c) in [
        (x - 2.0, y - 1.0, w + 2.0, 1.0, c(0.7)), (x - 2.0, y - 1.0, 1.0, h + 3.0, c(0.7)), (x - 1.0, y, 1.0, h, c(0.7).with_w(0.5)),
        (x - 1.0, y + h, w + 2.0, 1.0, c(0.6)), (x - 2.0, y + h + 1.0, w + 2.0, 1.0, c(0.7)),
        (x + w, y - 1.0, 2.0, 1.0, c(0.42)), (x + w, y, 1.0, h, c(0.32)), (x - 2.0, y + h + 2.0, w + 3.0, 1.0, c(0.32)),
        (x - 2.0, y + h + 3.0, w + 4.0, 1.0, c(0.125)), (x + w + 1.0, y, 1.0, h + 4.0, c(0.125)),
    ] { d.rect(x, y, w, h, c); }
}

/// An arrow, with what a click would do below it.
pub(crate) fn pointer(d: &mut Pen, at: Vec2, says: Option<&str>) {
    const HEAD: [Vec2; 4] = [vec2(0.0, 0.0), vec2(4.5, 14.5), vec2(7.0, 11.0), vec2(12.5, 7.5)];
    const TAIL: [Vec2; 4] = [vec2(6.0, 9.5), vec2(11.5, 16.0), vec2(14.5, 13.0), vec2(9.0, 7.5)];
    let round = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].map(|(x, y)| ivec2(x, y).as_vec2());
    for (o, c) in round.into_iter().map(|o| (o, BLACK)).chain([(Vec2::ZERO, WHITE)]) {
        for shape in [HEAD, TAIL] { d.quad(shape.map(|p| at + p + o), c); }
        if let Some(t) = says { let w = d.a.width("SmallHudFont", t); d.text("SmallHudFont", at.x + 11.0 - (w / 2.0).floor() + o.x, at.y + 18.0 + o.y, t, c); }
    }
}

/// The map in a briefing, which glides from page to page.
pub struct Brief { stops: Vec<(Vec2, i32)>, mid: Option<Vec2>, list: Vec<Mark>, line: Vec<[Vec2; 2]>, wait: mpsc::Receiver<Result<Picture, String>>, ready: bool }
impl Brief {
    /// `planet` is the planet's file. None if no page says where to look.
    pub fn new(s: &Scenario, pages: &[Page], planet: Vec<u8>) -> Option<Self> {
        let mut last = None;
        let find = |n: &str| s.locations.iter().find(|l| l.0 == n).map(|l| l.1).or_else(|| coords(n)).map(cells);
        let first = pages.iter().find_map(|p| find(&p.location))?;
        let stops = pages.iter().map(|p| { let at = find(&p.location).or(last).unwrap_or(first); last = Some(at); (at, p.zoom.clamp(FARTHEST, CLOSEST)) }).collect();
        // Reading a large planet takes most of a second.
        let (done, wait) = mpsc::channel();
        thread::spawn(move || done.send(Picture::parse(planet)));
        let list = s.flags.iter().map(|&p| Mark::flag(cells(p))).chain(plans(s)).collect();
        Some(Self { stops, mid: None, list, line: stretches(&s.line), wait, ready: false })
    }

    /// Fast at first, then slower towards the end.
    fn glide(&mut self, page: usize, dt: f32) -> (Vec2, i32) {
        let (to, zoom) = self.stops[page.min(self.stops.len() - 1)];
        let mid = self.mid.get_or_insert(to);
        let left = mid.distance(to);
        *mid = mid.move_towards(to, left.max(100000.0 / 1024.0) * dt);
        (*mid, zoom)
    }

    pub fn ready(&self) -> bool { self.ready }

    /// Draws into a rectangle of a screen laid out by `d`: left, top, width and height.
    pub fn draw(&mut self, r: &Renderer, chart: &mut Chart, a: &Atlas, size: (u32, u32), at: [f32; 4], (s, dx, dy): (f32, f32, f32), page: usize, dt: f32, apart: bool) -> Result<(), String> {
        if !self.ready && let Ok(p) = self.wait.try_recv() { chart.load(r, &p?)?; self.ready = true; }
        if !self.ready { return Ok(()); }
        let [x, y, w, h] = [(at[0] + dx) * s, (at[1] + dy) * s, at[2] * s, at[3] * s].map(|v| v.round() as i32);
        let (mid, zoom) = self.glide(page, dt);
        let v = View::new(mid, zoom, vec2(at[2], at[3]), s);
        let port = [x, size.1 as i32 - y - h, w, h];
        chart.draw(r, port, &v, None)?;
        let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s, dx: at[0] + dx, dy: at[1] + dy };
        symbols(&mut d, &v, &self.list, &self.line, None, None, 1.0, apart);
        r.over(size, &d.b, port);
        Ok(())
    }
}

const CHART_VS: &str = "out vec2 q; void main(){ q=vec2(gl_VertexID%2*4-1, gl_VertexID/2*4-1); gl_Position=vec4(q,0,1); }";
// The original's own sums: ground out of sight is a dark grey, a little green.
const CHART_FS: &str = "in vec2 q; out vec4 o; uniform vec4 view; uniform vec4 land; uniform vec2 tile; uniform float lod; uniform float told; uniform sampler2D pic; uniform sampler2D edge; uniform sampler2D seen;
void main(){ vec2 p=view.xy+q*view.zw-land.xy; vec2 t=p/land.zw; bool on=t.x>=0.0&&t.y>=0.0&&t.x<1.0&&t.y<1.0;
 vec3 c=(on?textureLod(pic,t,lod):textureLod(edge,p/tile,lod)).rgb*63.75; float v=max(told,texture(seen,q*0.5+0.5).r);
 float g=(c.r+c.g+c.b)/3.0*(1.0-v)*0.96875; o=vec4((c*v*4.0+g*vec3(1.0,1.5,1.0))/255.0,1); }";
const SPOT_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; void main(){ o=vec4(clamp(2.0-2.0*length(uv),0.0,1.0)); }";
const TINT_FS: &str = "in vec4 col; in vec2 uv; out vec4 o; void main(){ o=col; }";

/// The picture of a planet on the graphics card.
pub struct Chart { chart: Program, spot: Program, tint: Program, pic: glow::Texture, edge: glow::Texture, seen: glow::Texture, target: glow::Framebuffer, mask: (i32, i32), none: glow::VertexArray, land: Vec4, tile: Vec2 }

impl Chart {
    pub fn new(r: &Renderer) -> Result<Self, String> {
        let gl = &r.gl;
        let texture = |min: u32, wrap: u32| unsafe {
            let t = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            for (k, v) in [(glow::TEXTURE_MIN_FILTER, min), (glow::TEXTURE_MAG_FILTER, glow::LINEAR), (glow::TEXTURE_WRAP_S, wrap), (glow::TEXTURE_WRAP_T, wrap)] { gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32); }
            Ok::<_, String>(t)
        };
        Ok(Self {
            chart: Program::new(gl, CHART_VS, CHART_FS, &["view", "land", "tile", "lod", "told", "pic", "edge", "seen"])?, spot: Program::new(gl, FLAT_VS, SPOT_FS, &["vp"])?, tint: Program::new(gl, FLAT_VS, TINT_FS, &["vp"])?,
            pic: texture(glow::LINEAR_MIPMAP_NEAREST, glow::CLAMP_TO_EDGE)?, edge: texture(glow::LINEAR_MIPMAP_NEAREST, glow::REPEAT)?, seen: texture(glow::LINEAR, glow::CLAMP_TO_EDGE)?,
            target: unsafe { gl.create_framebuffer()? }, none: unsafe { gl.create_vertex_array()? }, mask: (0, 0), land: Vec4::ONE, tile: Vec2::ONE,
        })
    }

    pub fn load(&mut self, r: &Renderer, p: &Picture) -> Result<(), String> { unsafe {
        let gl = &r.gl;
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        for (t, levels, (w, h)) in [(self.pic, &p.levels, (p.w, p.h)), (self.edge, &p.edge, p.tile)] {
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, levels.len() as i32 - 1);
            for (l, px) in levels.iter().enumerate() { gl.tex_image_2d(glow::TEXTURE_2D, l as i32, glow::RGB8 as i32, (w >> l) as i32, (h >> l) as i32, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(px))); }
        }
        self.land = vec4(p.origin.0 as f32, p.origin.1 as f32, p.w as f32, p.h as f32);
        self.tile = vec2(p.tile.0 as f32, p.tile.1 as f32);
        Ok(())
    } }

    /// `spots` are places the player's side sees, with how far; None is all.
    pub(crate) fn draw(&mut self, r: &Renderer, port: [i32; 4], v: &View, spots: Option<&Vec<(Vec2, f32)>>) -> Result<(), String> { unsafe {
        let gl = &r.gl;
        gl.disable(glow::DEPTH_TEST);
        if let Some(spots) = spots {
            // A soft shape needs no more than the original's own pixels.
            let mask = (v.size.x.ceil() as i32, v.size.y as i32);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.target));
            if mask != self.mask {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.seen));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, mask.0, mask.1, 0, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.seen), 0);
                self.mask = mask;
            }
            gl.viewport(0, 0, mask.0, mask.1);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            let mut b = Batch::new([0.0; 2]);
            for &(at, far) in spots {
                let (p, n) = (v.place(at), far * v.scale());
                b.sprite([vec2(-n, -n), vec2(n, -n), vec2(n, n), vec2(-n, n)].map(|o| (p + o).extend(0.0)), [-1.0, -1.0, 1.0, 1.0], WHITE);
            }
            r.triangles(&b, &self.spot, screen(v.size.x, v.size.y), (glow::ONE, glow::ONE));
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
        let p = &self.chart;
        gl.viewport(port[0], port[1], port[2], port[3]);
        gl.scissor(port[0], port[1], port[2], port[3]);
        gl.enable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.use_program(Some(p.id));
        let half = v.size / 2.0 / v.scale();
        gl.uniform_4_f32(p.at["view"].as_ref(), v.mid.x, v.mid.y, half.x, half.y);
        gl.uniform_4_f32(p.at["land"].as_ref(), self.land.x, self.land.y, self.land.z, self.land.w);
        gl.uniform_2_f32(p.at["tile"].as_ref(), self.tile.x, self.tile.y);
        gl.uniform_1_f32(p.at["lod"].as_ref(), (-(v.scale() * v.s).log2()).round().max(0.0));
        gl.uniform_1_f32(p.at["told"].as_ref(), spots.is_none() as i32 as f32);
        for (i, (name, t)) in [("pic", self.pic), ("edge", self.edge), ("seen", self.seen)].into_iter().enumerate() {
            gl.active_texture(glow::TEXTURE0 + i as u32);
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.uniform_1_i32(p.at[name].as_ref(), i as i32);
        }
        gl.active_texture(glow::TEXTURE0);
        gl.bind_vertex_array(Some(self.none));
        gl.draw_arrays(glow::TRIANGLES, 0, 3);
        gl.disable(glow::SCISSOR_TEST);
        Ok(())
    } }

    /// Makes other sides' ground, given by its corners in order, three times as red.
    pub(crate) fn redden(&self, r: &Renderer, port: [i32; 4], v: &View, areas: &[Vec<Vec2>]) { unsafe {
        r.gl.viewport(port[0], port[1], port[2], port[3]);
        r.gl.scissor(port[0], port[1], port[2], port[3]);
        r.gl.enable(glow::SCISSOR_TEST);
        for a in areas {
            // What is there already, added to itself in two steps.
            for more in [1.0, 0.5] {
                let mut b = Batch::new([0.0; 2]);
                for i in 2..a.len() { b.quad([a[0], a[i - 1], a[i], a[i]].map(|p| v.place(p).extend(0.0)), vec4(more, 0.0, 0.0, 0.0)); }
                r.triangles(&b, &self.tint, screen(v.size.x, v.size.y), (glow::DST_COLOR, glow::ONE));
            }
        }
        r.gl.disable(glow::SCISSOR_TEST);
    } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunder_brigade::{sim::{Command, Standing}, terrain::Terrain};

    fn world(extra: &str) -> World {
        let s = format!("#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n{extra}");
        World::new(Terrain::flat(256), Scenario::parse(s.as_bytes()).unwrap(), 2, Standing::default())
    }
    const CREW: &str = "#Wingmen\nTank=UTB\nName=\"A\"\n\nTank=UTS2\nName=\"B\"\n";
    const FOES: &str = "#Federation 1\n#Installation Gun\nCoords=20480,0\nType=MTurret\n#VehicleGroup T\nCoords=0,20480\nTankType=MTB\n#VehicleGroup J\nCoords=0,-20480\nTruckType=Jeep\n";
    const SIZE: Vec2 = vec2(640.0, 480.0);
    fn find(list: &[Mark], kind: usize, foe: bool) -> usize { list.iter().position(|m| m.kind == kind && matches!(m.look, Look::Foe(_) | Look::Known) == foe).unwrap() }

    #[test]
    fn places_and_pixels_agree() {
        for (zoom, s) in [(0, 1.0), (2, 1.5), (-3, 4.5)] {
            let v = View::new(vec2(-816.3, 815.7), zoom, SIZE, s);
            let at = vec2(-790.0, 800.0);
            assert!(v.cell(v.place(at)).distance(at) < 0.01);
            // East is right, north is up, and a step of zoom doubles the size.
            let d = v.place(at + vec2(1.0, 1.0)) - v.place(at);
            assert!((d - vec2(1.0, -1.0) * (zoom as f32).exp2()).length() < 0.01, "{d}");
        }
        // One cell is 16 metres, and north is minus z.
        assert_eq!(cell(vec3(32.0, 5.0, -48.0)), vec2(2.0, 3.0));
        assert_eq!(cells(vec2(2048.0, -1024.0)), vec2(2.0, -1.0));
    }
    #[test]
    fn zoom_stops_where_the_planet_fits() {
        assert_eq!(farthest(vec2(1792.0, 1792.0), SIZE), -2);
        assert_eq!(farthest(vec2(640.0, 640.0), SIZE), -1);
        assert_eq!(farthest(vec2(300.0, 200.0), SIZE), 1);
        assert_eq!(farthest(vec2(9000.0, 9000.0), SIZE), FARTHEST);
    }
    #[test]
    fn sides_are_recoloured_apart() {
        // The same symbol of each side, then flags and arrows, left as they are.
        let c = |f| recolour(f).unwrap();
        assert!(c(4).0 == 4 && c(82).0 == 4 && c(160).0 == 4 && c(4).1 != c(82).1 && c(4).1 != c(160).1 && c(82).1 != c(160).1);
        assert_eq!((c(392).0, recolour(396), recolour(402)), (41, None, None));
    }
    #[test]
    fn frames_follow_the_sheet() {
        let m = |look, kind| Mark { look, kind, ..Mark::flag(Vec2::ZERO) };
        assert_eq!((m(Look::Own, 4).frame(0, false), m(Look::Known, 4).frame(1, false), m(Look::Foe(2), 11).frame(2, true)), (4, 95, 312 + 39 + 26 + 11));
        assert_eq!((m(Look::Flag, 0).frame(2, false), m(Look::Player(4), 0).frame(1, true)), (398, 402 + 32 + 16 + 4));
        assert_eq!(["UTS2", "MTB", "TTH+", "UTD", "Truck", "Transport"].map(|k| symbol(k, true)), [7, 8, 9, 10, 11, 11]);
        assert_eq!(["UCommand", "TDepot", "MSpaceship", "USensor", "TTurret", "MLauncher", "UVillage"].map(|k| symbol(k, false)), [0, 1, 2, 3, 4, 5, 6]);
    }
    #[test]
    fn the_topmost_solid_symbol_is_picked() {
        let v = View::new(Vec2::ZERO, 0, SIZE, 1.0);
        let list = [vec2(10.0, 0.0), vec2(14.0, 0.0)].map(Mark::flag);
        let hit = |p: Vec2, slack| pick(&v, &list, p, slack, |_| Vec2::splat(20.0), |_, q| q.x >= 2.0);
        let (a, b) = (v.place(list[0].at), v.place(list[1].at));
        assert_eq!((hit(b, 0.0), hit(a, 0.0)), (Some(1), Some(1)));
        // The top one can be seen through here.
        assert_eq!(hit(corner(&v, list[1].at, 20.0, 20.0) + vec2(1.0, 5.0), 0.0), Some(0));
        assert_eq!((hit(a - vec2(15.0, 0.0), 0.0), hit(a - vec2(15.0, 0.0), 16.0)), (None, Some(0)));
    }
    #[test]
    fn clicks_give_orders() {
        let mut w = world(&format!("{CREW}{FOES}"));
        w.visible.extend(w.units.iter().map(|u| u.id));
        w.known.extend(w.units.iter().filter(|u| u.class != Class::Vehicle).map(|u| u.id));
        let list = marks(&w, &[]);
        let (a, b) = (w.units[1].id, w.units[2].id);
        let man = |id| list.iter().find(|m| m.id == Some(id)).unwrap();
        let mut chosen = None;
        // Nothing happens until a wingman is selected.
        order(&mut w, &mut chosen, Some(&list[find(&list, 4, true)]), Vec2::ZERO);
        assert!(w.orders.is_empty() && chosen.is_none());
        order(&mut w, &mut chosen, Some(man(a)), Vec2::ZERO);
        order(&mut w, &mut chosen, Some(man(b)), Vec2::ZERO);
        assert_eq!(chosen, Some(b));
        for (kind, says) in [(8, "Attack tank"), (11, "Attack vehicle"), (4, "Attack building")] {
            let foe = &list[find(&list, kind, true)];
            assert_eq!(action(Some(foe)), "attack");
            chosen = Some(a);
            order(&mut w, &mut chosen, Some(foe), Vec2::ZERO);
            assert_eq!((w.orders[&a], w.doing(a), chosen), (Order::Attack(foe.id.unwrap()), says, None));
        }
        chosen = Some(b);
        assert_eq!(action(None), "fly to");
        order(&mut w, &mut chosen, None, vec2(5.0, 7.0));
        assert!(matches!(w.orders[&b], Order::FlyTo(p) if cell(p) == vec2(5.0, 7.0)) && w.doing(b) == "Fly To");
        // Clicking the player calls one back; the other keeps its order.
        w.order_wing(Command::CeaseFire);
        chosen = Some(a);
        let player = list.last().unwrap();
        assert_eq!(action(Some(player)), "return");
        order(&mut w, &mut chosen, Some(player), Vec2::ZERO);
        assert!(w.orders.len() == 1 && w.doing(a) == "Formation, Fire at will");
    }
    #[test]
    fn a_controller_works_the_map() {
        let mut m = Map::blank(Vec2::splat(1792.0), &world("").mission);
        let (none, drive) = (PadState::default(), PadState { left: vec2(0.0, 1.0), right: vec2(1.0, 0.0), rt: 1.0, climb: true, next: true, ..Default::default() });
        // Closed, it leaves everything to the tank.
        assert!(m.buttons(drive, &none) == drive && !m.open);
        assert_eq!(m.buttons(PadState { map: true, ..none }, &none), none);
        assert!(m.open);
        assert_eq!(m.buttons(drive, &none), PadState { left: drive.left, ..none });
        assert_eq!((m.step, m.click, m.push), (1, true, drive.right));
        // Held buttons act once.
        (m.step, m.click) = (0, false);
        m.buttons(drive, &drive);
        assert_eq!((m.step, m.click), (0, false));
        // The first press lets go of the wingman, the second closes the map.
        m.chosen = Some(1);
        let back = PadState { descend: true, ..none };
        m.buttons(back, &none);
        assert!(m.open && m.chosen.is_none());
        m.buttons(back, &none);
        assert!(!m.open);
    }
    #[test]
    fn only_what_is_known_is_shown() {
        let mut w = world(&format!("#Installation Base\nCoords=-9000,0\nType=UDepot\n{FOES}"));
        w.visible.clear();
        w.known.clear();
        assert_eq!(marks(&w, &[Vec2::ONE]).iter().map(|m| m.look).collect::<Vec<_>>(), [Look::Flag, Look::Own, Look::Player(0)]);
        let gun = w.units.iter().find(|u| u.kind == "MTurret").unwrap().id;
        w.known.insert(gun);
        assert_eq!(marks(&w, &[])[0].look, Look::Known);
        w.visible.insert(gun);
        assert_eq!(marks(&w, &[])[0].look, Look::Foe(1));
    }
    #[test]
    fn briefings_show_buildings_and_glide() {
        let s = Scenario::parse(format!("#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n#Location L\n0,0\n#Briefing\nMapLocation=L\nVoiceover=\"a\"\nText=\"One\"\nMapCoords=1024000,0\nMapZoom=-1\nVoiceover=\"b\"\nText=\"Two\"\nVoiceover=\"c\"\nText=\"Three\"\n#Installation D\nCoords=1,1\nType=UDepot\n#Installation Off\nCoords=1,1\nType=UDepot\nInactive=1\n#Federation 1\nDiscloseTargets=1\n#Installation A\nCoords=1,1\nType=MDepot\nSeen=1\n#Installation B\nCoords=1,1\nType=MDepot\nTarget=1\n#Installation C\nCoords=1,1\nType=MDepot\n").as_bytes()).unwrap();
        assert_eq!(plans(&s).iter().map(|m| m.look).collect::<Vec<_>>(), [Look::Known, Look::Foe(1), Look::Own]);
        let mut b = Brief::new(&s, &s.briefing, vec![]).unwrap();
        assert_eq!(b.glide(0, 0.1), (Vec2::ZERO, 0));
        // A tenth of a second covers a tenth of the 1000 cells; the zoom jumps.
        let (at, zoom) = b.glide(1, 0.1);
        assert!((at.x - 100.0).abs() < 0.1 && zoom == -1);
        for _ in 0..200 { b.glide(1, 0.1); }
        // A page that names no place stays where the last one was.
        assert_eq!(b.glide(2, 0.1), (vec2(1000.0, 0.0), 0));
    }
}
