//! The HUD, laid out on the original's 640x480 screen from its own sprites.
//! On wider screens the left and right groups keep to their edges.
use crate::{options::Access, render::{Batch, Camera}};
use glam::{Vec2, Vec3, Vec4, vec2, vec3, vec4};
use thunder_brigade::{assets::ui::{APART, Atlas}, sim::{Class, Gear, REACH, Unit, WEAPONS, World, forward, right}, training::Training};

const HUD: Vec4 = vec4(0.69, 0.71, 0.73, 1.0);
const HOSTILE: Vec4 = vec4(1.0, 0.30, 0.12, 0.95);
const FRIEND: Vec4 = vec4(0.25, 0.85, 0.25, 0.95);
const AMBER: Vec4 = vec4(1.0, 0.75, 0.05, 1.0);
const SHADE: Vec4 = vec4(0.05, 0.07, 0.12, 0.55);
const ALERT: Vec4 = vec4(1.0, 0.39, 0.0, 1.0);

/// A colour of `APART`, for drawing.
pub const fn rgb([r, g, b]: [u8; 3]) -> Vec4 { vec4(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0) }

/// The shape of a foe, where colours aren't to be relied on.
fn diamond(r: f32) -> [Vec2; 4] { [vec2(0.0, -r), vec2(r, 0.0), vec2(0.0, r), vec2(-r, 0.0)] }

/// The corners of a mark on the radar, about its middle: a vehicle's points
/// along `heading`, a `foe` set apart is a diamond, and None is the round blob.
fn mark(foe: bool, heading: Option<Vec2>) -> Option<[Vec2; 4]> {
    if foe { return Some(diamond(if heading.is_some() { 3.5 } else { 4.0 })); }
    heading.map(|f| { let (tip, side) = (f * 4.5, f.perp() * 3.0); [tip, -f * 3.0 + side, -f * 3.0 - side, tip] })
}

/// Draws in 640x480 units, shifted so a group can follow a screen edge.
/// `glass` holds the see-through parts, which brighten what is behind them.
pub struct Pen<'a> { pub b: Batch, pub glass: Batch, pub a: &'a Atlas, pub s: f32, pub dx: f32, pub dy: f32 }
impl Pen<'_> {
    pub fn frame(&mut self, name: &str, i: usize, at: Vec2, c: Vec4) {
        let Some(f) = self.a.frames(name).get(i).copied() else { return };
        self.b.image((at.x + self.dx + f.x) * self.s, (at.y + self.dy + f.y) * self.s, f.w * self.s, f.h * self.s, f.uv, c);
    }
    fn pane(&mut self, name: &str, i: usize) {
        let Some(f) = self.a.frames(name).get(i).copied() else { return };
        self.glass.image((self.dx + f.x) * self.s, (self.dy + f.y) * self.s, f.w * self.s, f.h * self.s, f.uv, vec4(0.5, 0.5, 0.5, 1.0));
    }
    /// Part of a picture, given as x, y, width and height within it.
    pub fn part(&mut self, name: &str, at: Vec2, r: [f32; 4], c: Vec4) {
        let Some(f) = self.a.frames(name).first().copied() else { return };
        let (u, v) = ((f.uv[2] - f.uv[0]) / f.w, (f.uv[3] - f.uv[1]) / f.h);
        let uv = [f.uv[0] + r[0] * u, f.uv[1] + r[1] * v, f.uv[0] + (r[0] + r[2]) * u, f.uv[1] + (r[1] + r[3]) * v];
        self.b.image((at.x + self.dx) * self.s, (at.y + self.dy) * self.s, r[2] * self.s, r[3] * self.s, uv, c);
    }
    pub fn text(&mut self, font: &str, x: f32, y: f32, t: &str, c: Vec4) {
        let mut x = x + self.dx;
        // The fonts go by Latin-1, with a few signs of their own.
        for ch in t.chars() {
            let Some(g) = self.a.frames(font).get(ch as usize).copied() else { continue };
            if g.w > 0.0 { self.b.image(x * self.s, (y + self.dy) * self.s, g.w * self.s, g.h * self.s, g.uv, c); }
            x += g.w;
        }
    }
    /// `align` 0 is left, 0.5 centre, 1 right.
    pub fn aligned(&mut self, font: &str, x: f32, y: f32, align: f32, t: &str, c: Vec4) { let w = self.a.width(font, t); self.text(font, x - w * align, y, t, c); }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Vec4) { self.b.rect((x + self.dx) * self.s, (y + self.dy) * self.s, w * self.s, h * self.s, c); }
    pub fn quad(&mut self, p: [Vec2; 4], c: Vec4) { let (s, d) = (self.s, vec2(self.dx, self.dy)); self.b.quad(p.map(|v| ((v + d) * s).extend(0.0)), c); }
    pub fn line(&mut self, a: Vec2, b: Vec2, w: f32, c: Vec4) { let n = (b - a).perp().normalize_or_zero() * w / 2.0; self.quad([a + n, b + n, b - n, a - n], c); }
}

/// Names from the printed manual.
pub fn title(kind: &str) -> String {
    let tank = match kind {
        "UTS1" => "SF 60 Pike", "UTS1+" => "SF 69 Pike 2", "UTS2" => "SF 42 Sting", "MTS" => "Strifer", "TTS" => "SMV Scout", "TTS+" => "SMV Scout XR",
        "UTB" => "BCC 110 Talon", "UTB+" => "BCC 120 Claws", "MTB" => "Charon", "TTB1" => "MAV Sentinel", "TTB2" => "MAV Centurion",
        "UTH" => "HF 200 Fangs", "MTH1" => "Throttler Mk I", "MTH1+" => "Throttler Mk II", "MTH2" => "Warden", "TTH" => "HMV Chieftain", "TTH+" => "HMV Chieftain XP",
        "UTD" => "D3 Shredder", "MTD" => "Annihilator", "TTD" => "MDP Torch",
        "Truck" => "Grav Truck", "Jeep" => "Grav Jeep", "Transport" => "Civil Transport", "Freighter" => "Grav Freighter", "Cruiser" => "Hover Cruiser", "Coupe" => "Heli Coupe",
        "MEmperorBase" => "Emperor Base", _ => "",
    };
    if !tank.is_empty() { return tank.into(); }
    let side = match kind.as_bytes().first() { Some(b'U') => "US", Some(b'M') => "Halon", Some(b'T') => "Earth", _ => "" };
    let thing = match kind.get(1..).unwrap_or("") {
        "Turret" => "Weapons Bunker", "Sensor" => "Sensor Tower", "Launcher" => "Missile Launcher", "Depot" => "Tank Depot",
        "Spaceship" => "Space Transport", "Command" => "Command Center", "Village" => "Village",
        "Industrial" => "Processing Center", "SpaceDef" => "Space Defense", "Production" => "Production Site", _ => return kind.into(),
    };
    format!("{side} {thing}")
}

pub struct View<'a> { pub world: &'a World, pub cam: &'a Camera, pub size: (u32, u32), pub primary: Option<&'a str>, pub secondary: Option<&'a str>, pub hint: Option<&'a str>,
    /// The map covers the instruments, but not the messages.
    pub map: bool,
    /// Damage reports, newest last, and the mission's own colours if any.
    pub alerts: &'a [(String, f32)], pub tint: Option<[u8; 3]>, pub alert_tint: Option<[u8; 3]>,
    pub lesson: Option<&'a Training>,
    /// What was used last: a controller, or keys as the original has them.
    pub pad: bool, pub original: bool,
    pub access: Access }

/// Returns the see-through layer and the solid one, and where a line fits below
/// what is at the top.
pub fn draw(a: &Atlas, v: &View) -> (Batch, Batch, f32) {
    let (w, p) = (v.world, v.world.player());
    let s = v.size.1 as f32 / 480.0;
    let wide = v.size.0 as f32 / s;
    let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s, dx: 0.0, dy: 0.0 };
    let colour = |c: Option<[u8; 3]>, or: Vec4| c.map_or(or, |c| vec4(c[0] as f32, c[1] as f32, c[2] as f32, 255.0) / 255.0);
    let (ink, alert) = (colour(v.tint, HUD), colour(v.alert_tint, ALERT));
    let apart = v.access.colors;
    let [friend, foe, amber] = if apart { APART.map(rgb) } else { [FRIEND, HOSTILE, AMBER] };
    let vp = v.cam.proj * v.cam.view;
    let project = |at: Vec3| { let c = vp * at.extend(1.0); (c.w > 1.0).then(|| vec2((c.x / c.w * 0.5 + 0.5) * wide, (0.5 - c.y / c.w * 0.5) * 480.0)) };

    // Crosshair along the gun line, so it is right in both views.
    if let Some(at) = project(p.centre() + forward(p.yaw, p.aim()) * 900.0) { d.frame("crosshair", 0, at, HOSTILE); }
    if let Some(t) = w.units.iter().find(|u| Some(u.id) == w.target) && let Some(at) = project(t.centre()) {
        let c = if t.team == p.team { friend } else { foe };
        if apart && t.team != p.team { d.quad(diamond(5.0).map(|q| q + at + vec2(0.0, 40.0)), c); }
        if t.class == Class::Vehicle && t.team != p.team && !t.stealthy() { for i in 0..4 { d.frame("missile_lock", i, at, c); } } else { d.frame("lock", 0, at, c); }
        let name = title(&t.kind);
        let n = a.width("SmallHudFont", &name);
        d.text("SmallHudFont", at.x - 34.0 - n, at.y - 51.0, &name, c);
        d.rect(at.x - 34.0 - n, at.y - 41.5, n + 4.0, 1.0, c);
        d.text("NumHudFont", at.x + 8.0, at.y - 54.0, &format!("{:.0}%", (t.health() * 100.0).max(1.0)), c);
    }

    // Sensor display.
    let c = vec2(128.5, 395.5);
    for i in 0..3 { d.pane("rdr_frame", i); }
    d.frame("rdr_center", 0, Vec2::ZERO, ink);
    d.frame("rdr_tag", w.active_sensors as usize, Vec2::ZERO, ink);
    d.pane("map_frame", 0);
    d.frame("map_tag", 0, Vec2::ZERO, ink);
    // The display goes dark with the sensors.
    let sees = p.works(Gear::Sensor) > 0.0 && w.rules.radar;
    let local = |at: Vec3| { let o = at - p.pos; vec2(o.dot(right(p.yaw)), -o.dot(forward(p.yaw, 0.0))) };
    for u in &w.units[1..] {
        let o = local(u.pos) * (52.0 / REACH);
        if o.length() > 52.0 || !(sees && w.visible.contains(&u.id) || w.rules.checkpoint == Some(u.id)) { continue; }
        let (chosen, own, at) = (Some(u.id) == w.target, u.team == p.team, c + o);
        let col = if chosen { Vec4::ONE } else if own { friend } else { foe };
        // Only active sensors tell which way a vehicle points.
        let heading = (u.class == Class::Vehicle && w.active_sensors).then(|| local(p.pos + forward(u.yaw, 0.0)));
        match mark(apart && !own, heading) { Some(q) => d.quad(q.map(|q| q + at), col), None => d.frame("rdr_blob", 0, at - vec2(24.0, 32.0), col) }
        // A foe's diamond has its heading on a stick.
        if apart && !own && let Some(f) = heading { d.line(at, at + f * 7.0, 1.4, col); }
        // Corners round the target.
        if apart && chosen { for q in [vec2(1.0, 1.0), vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(-1.0, -1.0)] { d.line(at + q * 6.0, at + q * vec2(6.0, 2.5), 1.0, col); d.line(at + q * 6.0, at + q * vec2(2.5, 6.0), 1.0, col); } }
    }
    for m in &w.shots { let o = local(m.pos) * (52.0 / REACH); if m.weapon == 2 && o.length() < 52.0 { d.rect(c.x + o.x - 1.0, c.y + o.y - 1.0, 2.0, 2.0, amber); } }
    for m in &w.mines { let o = local(m.pos) * (52.0 / REACH); if m.team == p.team && o.length() < 52.0 { d.rect(c.x + o.x - 0.5, c.y + o.y - 0.5, 1.0, 1.0, friend); } }
    if let Some(wp) = w.waypoint {
        let o = local(wp);
        let n = a.frames("rdr_arrow").len().max(1);
        d.frame("rdr_arrow", (o.x.atan2(-o.y) / std::f32::consts::TAU * n as f32).round().rem_euclid(n as f32) as usize % n, Vec2::ZERO, amber);
    }
    // Compass: blue points north, red south.
    let ends = if apart { [foe, friend] } else { [vec4(1.0, 0.25, 0.15, 0.9), vec4(0.25, 0.35, 1.0, 0.9)] };
    for (at, col) in [1.0, -1.0].into_iter().zip(ends) {
        let n = local(p.pos + vec3(0.0, 0.0, at));
        d.line(c + n * 34.0, c + n * 55.0, 1.2, col);
        // North has an arrowhead besides.
        if apart && at < 0.0 { let (tip, base, side) = (c + n * 60.0, c + n * 52.0, n.perp() * 4.0); d.quad([tip, base + side, base - side, tip], col); }
    }

    // Weapon selector: the original's four tabs, filled in slot order, with a
    // line from the one in use down to its count.
    d.dx = (wide - 640.0) / 2.0;
    for (i, g) in p.guns.iter().enumerate().take(4) {
        let on = i == p.slot;
        let broken = p.works(Gear::Gun(i)) == 0.0;
        let col = if broken { foe } else { ink };
        d.frame(["wep1_tag", "wep2_tag", "wep3_tag", "wep4_tag"][i], on as usize, Vec2::ZERO, col);
        let (y, reach) = if i < 2 { (415.0, 87.0) } else { (432.0, 73.0) };
        let name = WEAPONS[g.kind].label;
        if i % 2 == 0 {
            d.aligned("SmallHudFont", 306.0, y, 1.0, &format!("{name} {:.0}", p.rounds(i)), col);
            d.rect(309.0 - reach, y + 8.0, reach, 1.0, col);
        } else {
            d.text("SmallHudFont", 313.0, y, &format!("{:.0}  {name}", p.rounds(i)), col);
            d.rect(313.0 - if on { 4.0 } else { 0.0 }, y + 8.0, reach + 7.0 + if on { 4.0 } else { 0.0 }, 1.0, col);
        }
        if on { d.rect(309.0, y + 8.0, 1.0, 442.0 - y, col); }
        // Struck through, not just another colour.
        if broken && apart { d.rect(if i % 2 == 0 { 309.0 - reach } else { 313.0 }, y + 4.0, reach - 4.0, 1.0, col); }
    }
    d.frame("ammo_frame", 0, Vec2::ZERO, ink);
    if !p.guns.is_empty() { d.aligned("NumHudFont", 326.0, 453.0, 1.0, &format!("{:.0}", p.rounds(p.slot)), ink); }

    // Speed, status and energy.
    d.dx = wide - 640.0;
    let kmh = p.vel.length() * 3.6;
    for (tag, value, full, x) in [("spd", kmh, p.top_speed() * 3.6, 403.0), ("nrg", p.energy, p.capacity(), 577.0)] {
        d.frame(&format!("{tag}_frame"), 0, Vec2::ZERO, ink);
        d.frame(&format!("{tag}_tag"), 0, Vec2::ZERO, ink);
        d.aligned("NumHudFont", x + 39.0, 389.0, 1.0, &format!("{value:.0}"), ink);
        for i in 0..10 { if value / full.max(1.0) > i as f32 / 10.0 + 0.02 { d.frame(&format!("{tag}_lids"), i, Vec2::ZERO, ink); } }
    }
    for i in 0..3 { d.pane("stat_frame", i); }
    d.pane("stat_frame", 3);
    d.frame("stat_tag", 0, Vec2::ZERO, ink);
    status(&mut d, p, apart);

    if v.map { (d.b, d.glass) = (Batch::new(a.white), Batch::new(a.white)); }

    // Messages, in the original's three places.
    d.dx = 0.0;
    let mut top = 0.0;
    if let Some(l) = v.lesson {
        let font = "MediumFont";
        let lines: Vec<(String, Vec4)> = l.panel().into_iter().flat_map(|(t, task)| fold(a, font, t, wide - 10.0).into_iter().map(move |l| (l, if task { vec4(0.957, 0.702, 0.145, 1.0) } else { vec4(0.714, 0.718, 0.718, 1.0) }))).collect();
        top = lines.len() as f32 * 12.0 + 6.0;
        d.rect(0.0, 0.0, wide, top, vec4(0.0, 0.0, 0.0, 0.42));
        for (i, (l, ink)) in lines.iter().enumerate() { d.text(font, 5.0, 3.0 + i as f32 * 12.0, l, *ink); }
        for (i, g) in [0.69, 0.59, 0.32, 0.12].into_iter().enumerate() { d.rect(0.0, top + i as f32, wide, 1.0, vec4(g, g, g, 1.0)); }
        // Our note on the controls has a strip of its own below.
        let own = l.controls(v.pad, v.original);
        if !own.is_empty() { d.rect(0.0, top + 4.0, a.width(font, &own) + 10.0, 16.0, SHADE); d.text(font, 5.0, top + 6.0, &own, vec4(0.55, 0.80, 1.0, 1.0)); top += 16.0; }
        top += 2.0;
    }
    if let Some(t) = v.secondary { d.text("BigHudFont", 10.0, if top > 0.0 { top + 4.0 } else { 3.0 }, t, AMBER); }
    if let Some(t) = v.primary { for (i, l) in wrap(a, "BigHudFont", t, wide - 80.0).iter().enumerate() { d.aligned("BigHudFont", wide / 2.0, 157.0 + (v.alerts.len() + i) as f32 * 14.0, 0.5, l, alert); } }
    for (i, t) in v.alerts.iter().enumerate() { d.aligned("BigHudFont", wide / 2.0, 157.0 + i as f32 * 14.0, 0.5, &t.0, alert); }

    if let Some(t) = v.hint { d.aligned("BigHudFont", wide / 2.0, 340.0, 0.5, t, friend); }
    (d.glass, d.b, if top > 0.0 { top + 4.0 } else { 10.0 })
}

/// The plan of the tank: see-through where all is well, green to red as armour
/// wears off, and red where equipment is gone. A spent plate vanishes. Apart, a
/// plate goes from dim blue to bright yellow, so that brightness alone tells.
fn status(d: &mut Pen, p: &Unit, apart: bool) {
    let worn = |f: f32| { let t = 1.0 - f; if apart { vec4(t, 0.35 + 0.45 * t, 0.6 - 0.4 * t, 0.85) } else { vec4(0.15 + 0.55 * t, 0.50 * f, 0.02, 0.85) } };
    let lost = if apart { rgb(APART[1]).with_w(0.85) } else { vec4(0.70, 0.04, 0.02, 0.85) };
    for (i, frame) in [14, 17, 15, 16].into_iter().enumerate() {
        let f = p.armour[i] / p.plate.max(1.0);
        if f > 0.99 { d.pane("touch_pads", frame); } else if f > 0.0 { d.frame("touch_pads", frame, Vec2::ZERO, worn(f)); }
    }
    // Pictures depend on how many of each piece there are.
    let [plants, engines, sensors, stealth] = p.fitted.map(usize::from);
    let pick = |n: usize, one: usize, two: usize, three: usize| match n { 0 | 1 => one, 2 => two, _ => three };
    let first = if stealth == 0 && sensors < 2 { 30 } else { pick(sensors, 27, 28, 28) };
    for (i, first) in [pick(plants, 18, 19, 21), pick(engines, 24, 25, 25), first, 32].into_iter().enumerate() {
        for k in 0..p.fitted[i] as usize {
            if k < p.gear[i] as usize { d.pane("touch_pads", first + k); } else { d.frame("touch_pads", first + k, Vec2::ZERO, lost); }
        }
    }
}

/// Breaks a line where the original does, keeping every space.
fn fold(a: &Atlas, font: &str, t: &str, max: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in t.split_inclusive(' ') {
        let (l, bare) = (lines.last_mut().unwrap(), word.trim_end());
        if !l.is_empty() && !bare.is_empty() && a.width(font, &format!("{l}{bare}")) > max { lines.push(word.into()); } else { l.push_str(word); }
    }
    lines
}

pub fn wrap(a: &Atlas, font: &str, t: &str, max: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in t.split_whitespace() {
        let l = lines.last_mut().unwrap();
        let next = if l.is_empty() { word.to_string() } else { format!("{l} {word}") };
        if a.width(font, &next) > max && !l.is_empty() { lines.push(word.into()); } else { *l = next; }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_foe_set_apart_has_a_shape_of_its_own() {
        for heading in [None, Some(vec2(0.0, -1.0)), Some(vec2(0.6, 0.8))] { assert_ne!(mark(true, heading), mark(false, heading)); }
        // Without a heading a friend is the round blob, and a foe is not.
        assert!(mark(false, None).is_none() && mark(true, None).is_some());
    }
}
