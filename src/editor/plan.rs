//! The editor's map: what is shown of the planet, the buttons around it, and
//! picking things up and putting them down.
use super::Pointer;
use crate::{hud::{Pen, title}, map::{CLOSEST, Look, Mark, View, cells, corner, farthest, symbol, symbols}, pages::inside};
use glam::{Vec2, Vec4, vec2, vec4};
use thunder_brigade::assets::draft::{Key, Thing, What};

/// Left, top, width and height of the map.
pub const MAP: [f32; 4] = [44.0, 110.0, 475.0, 325.0];
/// The round buttons, 32 across, by their top left corners.
pub const BUTTONS: [(&str, Vec2); 8] = [
    ("SBLeftArrow", vec2(375.0, 80.0)), ("SBRightArrow", vec2(498.0, 80.0)), ("SBUpArrow", vec2(531.0, 112.0)), ("SBDownArrow", vec2(531.0, 236.0)),
    ("MapCenter", vec2(531.0, 80.0)), ("MapInfo", vec2(521.0, 336.0)), ("MapZoomIn", vec2(521.0, 369.0)), ("MapZoomOut", vec2(521.0, 401.0)),
];
const WAYS: [Vec2; 4] = [vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)];
const CENTRE: usize = 4;
const INFO: usize = 5;
const CLOSER: usize = 6;
/// The frame of the map covers what is above it from here down.
const EDGE: f32 = 105.0;
/// Where the thumbs start, and how far they go.
const THUMBS: (Vec2, f32) = (vec2(412.0, 149.0), 72.0);
/// How much of what is shown one press of a scroll button moves on, and how long
/// until the next while it's held.
const STEP: f32 = 0.02;
const AGAIN: f32 = 0.073;

/// What a drag has hold of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Grip { #[default] None, /// The ground, by where the pointer was last.
    Ground(Vec2), /// Something, by how far from its middle; and whether it has been moved.
    Thing(Key, Vec2, bool), /// A thumb: 0 is the one along the top.
    Thumb(usize, f32), Button(usize) }

/// What the player did on the map that the scenario or a window has to know of.
/// Places are in cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed { Shift(Key, Vec2), Put(Vec2), Info }

/// A new object that hangs on the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carry { pub kind: &'static str, pub what: What }

pub struct Plan {
    /// The middle of what is shown, in cells, and how large: see `map::View`.
    pub mid: Vec2, pub zoom: i32,
    /// The planet's south-west and north-east corners, once its picture has been read.
    pub land: Option<[Vec2; 2]>,
    pub chosen: Option<Key>, pub carry: Option<Carry>, pub grip: Grip,
    /// Until a held button scrolls again.
    wait: f32,
}

/// The view for one frame, and where it is on the screen.
#[derive(Clone, Copy)]
pub struct Frame { pub view: View, /// Its top left corner in the 640x480 layout.
    pub from: Vec2, /// Left, top, width and height in the screen's own pixels.
    pub port: [i32; 4] }

pub fn movable(t: &Thing, team: u8) -> bool { matches!(t.what, What::Pilot | What::Wingman) || t.team == team }
pub fn name(t: &Thing) -> String { match t.what { What::Pilot => "Player".into(), What::Wingman => "Wingman".into(), _ => title(&t.kind) } }

/// The symbols, from the bottom one to the top one.
pub fn marks(things: &[Thing], team: u8) -> Vec<Mark> {
    let layer = |t: &Thing| match (t.what, t.team == team) { (What::Pilot, _) => 4, (What::Building, own) => own as u8, (_, own) => 2 + own as u8 };
    let mut all: Vec<&Thing> = things.iter().collect();
    all.sort_by_key(|t| layer(t));
    all.into_iter().map(|t| Mark {
        id: Some(t.key), at: cells(t.at), kind: symbol(&t.kind, t.what != What::Building), target: t.target && t.what != What::Pilot, name: name(t), crew: None,
        look: match t.what { What::Pilot => Look::Player((t.dir / 22.5).round().rem_euclid(16.0) as usize % 16), _ if t.team == team => Look::Own, _ => Look::Foe(t.team) },
    }).collect()
}

/// What the side being edited sees, in cells. In the editor only sensor towers
/// count, with the reach that they have on the battle's map.
pub fn spots(things: &[Thing], team: u8) -> Vec<(Vec2, f32)> { things.iter().filter(|t| t.what == What::Building && t.team == team && t.kind.ends_with("Sensor")).map(|t| (cells(t.at), 150.0)).collect() }

/// The ground of each other side: the outline around its buildings.
pub fn grounds(things: &[Thing], team: u8) -> Vec<Vec<Vec2>> {
    (0..3).filter(|&t| t != team).map(|side| outline(things.iter().filter(|t| t.what == What::Building && t.team == side).map(|t| cells(t.at)).collect())).filter(|o| o.len() > 2).collect()
}

/// The corners of the smallest convex shape around some points.
fn outline(mut p: Vec<Vec2>) -> Vec<Vec2> {
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup();
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = vec![];
        for &q in points {
            while let [.., a, b] = out[..] && (b - a).perp_dot(q - b) <= 0.0 { out.pop(); }
            out.push(q);
        }
        out.pop();
        out
    };
    [half(&mut p.iter()), half(&mut p.iter().rev())].concat()
}

impl Plan {
    pub fn new(mid: Vec2, chosen: Option<Key>) -> Self { Self { mid, zoom: 0, land: None, chosen, carry: None, grip: Grip::None, wait: 0.0 } }

    /// `s` is the scale of the screen and `d` where its 640x480 middle starts.
    pub fn frame(&self, s: f32, d: Vec2) -> Frame {
        let [a, b] = [vec2(MAP[0], MAP[1]), vec2(MAP[0] + MAP[2], MAP[1] + MAP[3])].map(|p| ((p + d) * s).round());
        let mut view = View::new(self.mid, self.zoom, (b - a) / s, s);
        // An odd number of pixels has one in the middle.
        view.mid += (b - a) % 2.0 / 2.0 / (view.scale() * s);
        Frame { view, from: a / s - d, port: [a.x, a.y, b.x - a.x, b.y - a.y].map(|v| v as i32) }
    }

    fn least(&self) -> i32 { self.land.map_or(0, |[a, b]| farthest(b - a, vec2(MAP[2], MAP[3])).min(CLOSEST)) }
    pub fn zoom(&mut self, by: i32) { self.zoom = (self.zoom + by).clamp(self.least(), CLOSEST); }
    /// Looks somewhere, as far as the planet's edge.
    pub fn look(&mut self, at: Vec2) { self.mid = self.land.map_or(at, |[a, b]| at.clamp(a, b)); }
    /// Looks at what is selected.
    pub fn centre(&mut self, things: &[Thing]) { if let Some(t) = things.iter().find(|t| Some(t.key) == self.chosen) { self.look(cells(t.at)); } }
    /// Moves the view by parts of what it shows.
    pub fn scroll(&mut self, way: Vec2, steps: f32) { self.look(self.mid + way * steps * STEP * vec2(MAP[2], MAP[3]) / (self.zoom as f32).exp2()); }

    /// Where a thumb is: 0 is the one along the top, which goes from left to right.
    pub fn thumb(&self, i: usize) -> f32 {
        let f = self.land.map_or(Vec2::splat(0.5), |[a, b]| (self.mid - a) / (b - a));
        THUMBS.0[i] + THUMBS.1 * if i == 0 { f.x } else { 1.0 - f.y }
    }
    fn slide(&mut self, i: usize, to: f32) {
        let Some([a, b]) = self.land else { return };
        let f = (to - THUMBS.0[i]) / THUMBS.1;
        let mut at = self.mid;
        if i == 0 { at.x = a.x + (b.x - a.x) * f; } else { at.y = b.y - (b.y - a.y) * f; }
        self.look(at);
    }

    /// Whether a button can be used. `info` is whether there is any on what is selected.
    fn works(&self, i: usize, info: bool) -> bool { match i { INFO => info, CLOSER => self.zoom < CLOSEST, 7 => self.zoom > self.least(), _ => true } }
    fn button(&self, at: Vec2, info: bool) -> Option<usize> { BUTTONS.iter().position(|b| at.distance(b.1 + 16.0) < 14.0 && (b.1.y != 80.0 || b.1.x > 530.0 || at.y < EDGE)).filter(|&i| self.works(i, info)) }
    /// The thumb at a point.
    fn hold(&self, at: Vec2) -> Option<usize> { (0..2).find(|&i| inside(if i == 0 { [self.thumb(0), 80.0, 9.0, EDGE - 80.0] } else { [531.0, self.thumb(1), 32.0, 9.0] }, at)) }

    /// One frame of the pointer. `hit` is what is under it on the map.
    pub fn step(&mut self, p: &Pointer, f: &Frame, things: &[Thing], team: u8, hit: Option<Key>, dt: f32) -> Option<Deed> {
        let here = f.view.cell(p.at - f.from);
        let find = |k: Key| things.iter().find(|t| t.key == k);
        let info = self.chosen.and_then(find).is_some_and(|t| t.what != What::Pilot);
        let mut deed = None;
        if p.pressed {
            self.grip = Grip::None;
            if let Some(i) = self.button(p.at, info) {
                self.grip = Grip::Button(i);
                match i {
                    0..4 => { self.scroll(WAYS[i], 1.0); self.wait = AGAIN; }
                    CENTRE => self.centre(things),
                    INFO => deed = Some(Deed::Info),
                    _ => self.zoom(if i == CLOSER { 1 } else { -1 }),
                }
            } else if let Some(i) = self.hold(p.at) { self.grip = Grip::Thumb(i, p.at[i] - self.thumb(i)); }
            else if inside(MAP, p.at) {
                if self.carry.is_some() { deed = Some(Deed::Put(here)); }
                else if let Some(t) = hit.and_then(find).filter(|t| movable(t, team)) {
                    self.chosen = Some(t.key);
                    self.grip = Grip::Thing(t.key, cells(t.at) - here, false);
                } else { self.grip = Grip::Ground(p.at); }
            }
        } else if p.down || p.released {
            match self.grip {
                Grip::Ground(from) => { self.look(self.mid - (p.at - from) * vec2(1.0, -1.0) / (self.zoom as f32).exp2()); self.grip = Grip::Ground(p.at); }
                Grip::Thumb(i, off) => self.slide(i, p.at[i] - off),
                // Things stay on what can be seen of the map.
                Grip::Thing(key, off, moved) if p.moved && let Some(t) = find(key) => {
                    let edge = vec2(MAP[0], MAP[1]);
                    let to = f.view.cell(p.at.clamp(edge, edge + vec2(MAP[2], MAP[3])) - f.from) + off;
                    if moved || to.distance(cells(t.at)) * f.view.scale() >= 1.0 { self.grip = Grip::Thing(key, off, true); deed = Some(Deed::Shift(key, to)); }
                }
                Grip::Button(i @ 0..4) if p.down && self.button(p.at, info) == Some(i) => { self.wait -= dt; while self.wait < 0.0 { self.scroll(WAYS[i], 1.0); self.wait += AGAIN; } }
                _ => {}
            }
        }
        if !p.down { self.grip = Grip::None; }
        deed
    }

    /// The buttons and thumbs around the map.
    pub fn controls(&self, d: &mut Pen, at: Vec2, down: bool, info: bool) {
        let cut = |d: &mut Pen, name: &str, i: usize, p: Vec2, foot: f32| {
            let Some(f) = d.a.frames(name).get(i).copied() else { return };
            let h = f.h.min(foot - p.y);
            // Blended sizes would mix in what surrounds the picture, so its rim is left out.
            let rim = if d.s.fract() == 0.0 { 0.0 } else { 0.5 / d.a.size as f32 };
            let uv = [f.uv[0] + rim, f.uv[1] + rim, f.uv[2] - rim, f.uv[1] + (f.uv[3] - f.uv[1]) * h / f.h - rim];
            d.b.image((p.x + d.dx) * d.s, (p.y + d.dy) * d.s, f.w * d.s, h * d.s, uv, Vec4::ONE);
        };
        if self.land.is_some() {
            cut(d, "SBHorThumb", 0, vec2(self.thumb(0).round(), 80.0), EDGE);
            cut(d, "SBVerThumb", 0, vec2(531.0, self.thumb(1).round()), 480.0);
        }
        let hot = self.button(at, info);
        for (i, (name, p)) in BUTTONS.iter().enumerate() {
            let held = down && self.grip == Grip::Button(i);
            let look = if !self.works(i, info) { 3 } else if hot != Some(i) || (down && !held) { 0 } else { 1 + held as usize };
            if i < 2 { cut(d, name, look, *p, EDGE); } else { d.frame(name, look, *p, Vec4::ONE); }
        }
    }

    /// The symbols, in a pen of the map's own, and the name of what is pointed at.
    /// `lit` is its place in `list`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, d: &mut Pen, f: &Frame, things: &[Thing], list: &[Mark], lit: Option<usize>, at: Vec2, apart: bool) {
        let v = &f.view;
        let held = if let Grip::Thing(k, _, true) = self.grip { Some(k) } else { None };
        // Lines are left out while either end is on the move.
        let pilot = things.iter().find(|t| t.what == What::Pilot).filter(|t| held != Some(t.key));
        let lines: Vec<[Vec2; 2]> = pilot.into_iter().flat_map(|p| things.iter().filter(|t| t.what == What::Wingman && held != Some(t.key)).map(|t| [cells(t.at), cells(p.at)])).collect();
        let lit = held.map_or(lit, |k| list.iter().position(|m| m.id == Some(k)));
        symbols(d, v, list, &lines, lit, self.chosen, 1.0, apart);
        if let Some(t) = self.chosen.and_then(|k| things.iter().find(|t| t.key == k)).filter(|t| t.what == What::Building) {
            // The way it faces, clockwise from north.
            let way = vec2(t.dir.to_radians().sin(), -t.dir.to_radians().cos());
            let mid = corner(v, cells(t.at), 0.0, 0.0);
            let far = d.a.frames("MapBitmaps").get(393 + v.icons()).map_or(17.0, |g| g.w / 2.0);
            for (w, more, c) in [(4.0, 1.0, vec4(0.0, 0.0, 0.0, 1.0)), (2.0, 0.0, Vec4::ONE)] { d.line(mid + way * (far - 3.0 - more), mid + way * (far + 9.0 + more), w, c); }
        }
        let mut says = lit.map(|i| list[i].name.clone());
        if let Some(c) = self.carry {
            if inside(MAP, at) {
                let m = Mark { id: None, at: v.cell(at - f.from), look: Look::Own, kind: symbol(c.kind, c.what != What::Building), target: false, name: String::new(), crew: None };
                symbols(d, v, &[m], &[], Some(0), None, 1.0, apart);
            }
            says = Some(if c.what == What::Wingman { "Wingman".into() } else { title(c.kind) });
        }
        if let Some(t) = says { d.text("SmallFont", 53.0 - f.from.x, 415.0 - f.from.y, &t, Vec4::ONE); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn thing(key: Key, what: What, kind: &str, team: u8, x: f32, y: f32) -> Thing { Thing { key, what, kind: kind.into(), team, at: vec2(x, y) * 1024.0, dir: 0.0, target: false } }
    fn things() -> Vec<Thing> { vec![thing(1, What::Pilot, "UTB", 0, 0.0, 0.0), thing(2, What::Wingman, "UTB", 0, 20.0, 0.0), thing(3, What::Building, "USensor", 0, 40.0, 0.0), thing(4, What::Tank, "MTB", 1, 60.0, 0.0)] }
    fn plan() -> Plan { Plan { land: Some([vec2(-640.0, -512.0), vec2(704.0, 704.0)]), ..Plan::new(Vec2::ZERO, Some(1)) } }
    /// The view's own frame at the original's size.
    fn frame(p: &Plan) -> Frame { p.frame(1.0, Vec2::ZERO) }
    fn at(p: &Plan, cell: Vec2) -> Vec2 { let f = frame(p); f.view.place(cell) + f.from }
    fn push(p: &mut Plan, to: Vec2, hit: Option<Key>) -> Option<Deed> { let f = frame(p); p.step(&Pointer { at: to, moved: true, down: true, pressed: true, released: false }, &f, &things(), 0, hit, 0.0) }
    fn pull(p: &mut Plan, to: Vec2) -> Option<Deed> { let f = frame(p); p.step(&Pointer { at: to, moved: true, down: true, ..Default::default() }, &f, &things(), 0, None, 0.0) }
    fn let_go(p: &mut Plan, to: Vec2) -> Option<Deed> { let f = frame(p); p.step(&Pointer { at: to, released: true, ..Default::default() }, &f, &things(), 0, None, 0.0) }
    fn hold(p: &mut Plan, to: Vec2, dt: f32) { let f = frame(p); p.step(&Pointer { at: to, down: true, ..Default::default() }, &f, &things(), 0, None, dt); }
    fn button(name: &str) -> Vec2 { BUTTONS.iter().find(|b| b.0 == name).unwrap().1 + 12.0 }

    #[test]
    fn symbols_go_by_the_side_being_edited() {
        let look = |team| marks(&things(), team).iter().map(|m| (m.id.unwrap(), m.look)).collect::<Vec<_>>();
        // Others below, buildings below tanks, and the pilot on top.
        assert_eq!(look(0), [(3, Look::Own), (4, Look::Foe(1)), (2, Look::Own), (1, Look::Player(0))]);
        assert_eq!(look(1), [(3, Look::Foe(0)), (2, Look::Foe(0)), (4, Look::Own), (1, Look::Player(0))]);
        let turned = Thing { dir: 350.0, ..things()[0].clone() };
        assert_eq!((marks(&[turned], 0)[0].look, marks(&[Thing { dir: -45.0, ..things()[0].clone() }], 0)[0].look), (Look::Player(0), Look::Player(14)));
        assert_eq!(things().iter().map(name).collect::<Vec<_>>(), ["Player", "Wingman", "US Sensor Tower", "Charon"]);
        // Only a sensor tower of the side's own sees anything.
        assert_eq!((spots(&things(), 0), spots(&things(), 1)), (vec![(vec2(40.0, 0.0), 150.0)], vec![]));
    }
    #[test]
    fn grounds_are_the_outlines_of_other_sides() {
        let spots = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0), (4.0, 5.0), (4.0, 0.0), (9.0, 9.0)];
        let mut all: Vec<Thing> = spots.iter().enumerate().map(|(i, p)| thing(i as Key, What::Building, "MDepot", 1, p.0, p.1)).collect();
        let g = grounds(&all, 0);
        assert_eq!(g, [[vec2(0.0, 0.0), vec2(9.0, 0.0), vec2(9.0, 9.0), vec2(0.0, 9.0)]]);
        assert!(grounds(&all, 1).is_empty());
        // Two make no ground, nor do three in a line, nor tanks.
        all.truncate(2);
        assert!(grounds(&all, 0).is_empty());
        all.push(thing(9, What::Building, "MDepot", 1, 4.0, 0.0));
        all.push(thing(10, What::Tank, "MTB", 1, 4.0, 9.0));
        assert!(grounds(&all, 0).is_empty());
    }
    #[test]
    fn dragging_moves_what_can_be_moved() {
        let mut p = plan();
        let from = at(&p, vec2(40.0, 0.0));
        // Taken a little off its middle, it keeps that distance.
        assert_eq!(push(&mut p, from + 3.0, Some(3)), None);
        assert_eq!(p.chosen, Some(3));
        // A click alone doesn't move it.
        assert_eq!(pull(&mut p, from + 3.0), None);
        let Some(Deed::Shift(3, to)) = pull(&mut p, from + vec2(13.0, -7.0)) else { panic!() };
        assert!(to.distance(vec2(50.0, 10.0)) < 0.01, "{to}");
        // It can't leave what is shown.
        let Some(Deed::Shift(3, to)) = pull(&mut p, vec2(5000.0, 300.0)) else { panic!() };
        assert!((to.x - (frame(&p).view.cell(vec2(MAP[2], 0.0)).x - 3.0)).abs() < 0.01);
        let_go(&mut p, from);
        assert_eq!((p.grip, pull(&mut p, from)), (Grip::None, None));
        // Another side's can't be taken; the ground goes along instead.
        let foe = at(&p, vec2(60.0, 0.0));
        push(&mut p, foe, Some(4));
        assert_eq!((p.chosen, p.grip), (Some(3), Grip::Ground(foe)));
        pull(&mut p, foe + vec2(10.0, 20.0));
        assert_eq!(p.mid, vec2(-10.0, 20.0));
        // The last bit counts even if the button is let go in the same frame.
        let_go(&mut p, foe + vec2(12.0, 20.0));
        assert_eq!((p.mid, p.grip), (vec2(-12.0, 20.0), Grip::None));
        // Wingmen and the pilot belong to all.
        assert!(movable(&things()[0], 2) && movable(&things()[1], 2) && !movable(&things()[2], 2));
    }
    #[test]
    fn a_new_object_is_put_down_on_the_map_only() {
        let mut p = plan();
        p.carry = Some(Carry { kind: "UTB", what: What::Tank });
        assert_eq!(push(&mut p, vec2(580.0, 300.0), None), None);
        let_go(&mut p, vec2(580.0, 300.0));
        let to = at(&p, vec2(-30.0, 12.0));
        // Even on top of something else.
        let Some(Deed::Put(at)) = push(&mut p, to, Some(3)) else { panic!() };
        assert!(at.distance(vec2(-30.0, 12.0)) < 0.01 && p.chosen == Some(1) && p.grip == Grip::None);
    }
    #[test]
    fn the_view_stays_on_the_planet() {
        let mut p = plan();
        p.look(vec2(5000.0, -5000.0));
        assert_eq!((p.mid, p.thumb(0), p.thumb(1)), (vec2(704.0, -512.0), 484.0, 221.0));
        p.look(vec2(-5000.0, 5000.0));
        assert_eq!((p.mid, p.thumb(0), p.thumb(1)), (vec2(-640.0, 704.0), 412.0, 149.0));
        // 1344 cells across go into 475 pixels at a quarter, but not at a half.
        for _ in 0..9 { p.zoom(-1); }
        assert_eq!(p.zoom, -2);
        for _ in 0..9 { p.zoom(1); }
        assert_eq!(p.zoom, CLOSEST);
        // A thumb follows the pointer from where it was taken.
        push(&mut p, vec2(415.0, 90.0), None);
        assert_eq!(p.grip, Grip::Thumb(0, 3.0));
        pull(&mut p, vec2(451.0, 300.0));
        assert!((p.mid - vec2(32.0, 704.0)).length() < 0.01, "{}", p.mid);
        pull(&mut p, vec2(5000.0, 90.0));
        assert_eq!(p.mid.x, 704.0);
    }
    #[test]
    fn buttons_scroll_zoom_and_centre() {
        let mut p = plan();
        let right = button("SBRightArrow");
        push(&mut p, right, None);
        assert_eq!((p.mid, p.grip), (vec2(9.5, 0.0), Grip::Button(1)));
        // Held, it goes on, but not once the pointer is off it.
        hold(&mut p, right, AGAIN * 2.5);
        assert_eq!(p.mid.x, 28.5);
        hold(&mut p, vec2(300.0, 300.0), 1.0);
        assert_eq!(p.mid.x, 28.5);
        let_go(&mut p, right);
        push(&mut p, button("SBUpArrow"), None);
        assert_eq!(p.mid, vec2(28.5, 6.5));
        p.chosen = Some(4);
        push(&mut p, button("MapCenter"), None);
        push(&mut p, button("MapZoomIn"), None);
        assert_eq!((p.mid, p.zoom), (vec2(60.0, 0.0), 1));
        assert_eq!(push(&mut p, button("MapInfo"), None), Some(Deed::Info));
        // There is nothing to say about the pilot; what is grey does nothing.
        p.chosen = Some(1);
        assert_eq!(push(&mut p, button("MapInfo"), None), None);
        p.zoom = CLOSEST;
        push(&mut p, button("MapZoomIn"), None);
        assert_eq!((p.zoom, p.grip), (CLOSEST, Grip::None));
        // The map's frame covers the lower part of the two at the top.
        assert_eq!((p.button(vec2(391.0, 100.0), true), p.button(vec2(391.0, 107.0), true)), (Some(0), None));
    }
    #[test]
    fn the_map_keeps_to_whole_pixels() {
        for (s, d) in [(1.0, Vec2::ZERO), (1.5, vec2(106.6667, 0.0)), (2.25, vec2(106.6667, 0.0)), (1.6667, vec2(0.0, 24.0))] {
            let p = Plan { mid: vec2(-122.87, 33.3), ..plan() };
            let f = p.frame(s, d);
            // A cell's corner is a corner of a pixel, counted from the map's own.
            let at = f.view.place(vec2(10.0, 10.0)) * s;
            let whole = |v: f32| (v - v.round()).abs() < 0.02;
            if s.fract() == 0.0 { assert!(whole(at.x) && whole(at.y), "{s}: {at}"); }
            assert_eq!(f.view.size * s, vec2(f.port[2] as f32, f.port[3] as f32));
            assert!((f.view.size - vec2(MAP[2], MAP[3])).abs().max_element() < 1.0);
        }
    }
}
