//! The HUD, laid out on the original's 640x480 screen from its own sprites.
//! On wider screens the left and right groups keep to their edges.
use crate::{options::Access, render::{Batch, Camera}};
use glam::{Vec2, Vec3, Vec4, vec2, vec3, vec4};
use thunder_brigade::{assets::ui::{APART, Atlas}, sim::{Class, DESIGNATOR, Gear, REACH, Unit, WEAPONS, World, forward, right}, training::Training};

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

/// How much larger "Large Text" makes letters at `s` screen pixels to one of the
/// original's: about 1.5, so that each font pixel covers a whole or half number.
pub fn big(s: f32) -> f32 {
    let p = (3.0 * s - 0.5).ceil() / 2.0;
    (if p > 4.0 { p.floor() } else { p }) / s
}

/// The enlargement of the atlas's large letters that samples cleanly then, for a
/// screen this high.
pub fn detail(height: u32) -> usize {
    let s = height as f32 / 480.0;
    let p = big(s) * s;
    (if p.fract() == 0.0 { p } else { p * 2.0 }).round() as usize
}

/// The large copy of a font or a number's box, if it's to be drawn larger.
pub fn face(name: &'static str, k: f32) -> &'static str {
    if k == 1.0 { return name; }
    match name {
        "SmallHudFont" => "SmallHudFont+", "BigHudFont" => "BigHudFont+", "NumHudFont" => "NumHudFont+", "MediumFont" => "MediumFont+", "SmallFont" => "SmallFont+",
        "spd_frame" => "spd_frame+", "nrg_frame" => "nrg_frame+", "ammo_frame" => "ammo_frame+", _ => name,
    }
}

/// Draws `f` `k` times as large about `at`, which stays put, on a whole pixel.
pub fn zoomed<T>(d: &mut Pen, at: Vec2, k: f32, f: impl FnOnce(&mut Pen) -> T) -> T {
    if k == 1.0 { return f(d); }
    let was = (d.s, d.dx, d.dy);
    d.s *= k;
    (d.dx, d.dy) = (((at.x + was.1) * was.0).round() / d.s - at.x, ((at.y + was.2) * was.0).round() / d.s - at.y);
    let out = f(d);
    (d.s, d.dx, d.dy) = was;
    out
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
    /// The controls it asks for, where the lesson doesn't name them.
    pub own: &'a str,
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
    let k = if v.access.large { big(s) } else { 1.0 };
    let project = |at: Vec3| { let c = vp * at.extend(1.0); (c.w > 1.0).then(|| vec2((c.x / c.w * 0.5 + 0.5) * wide, (0.5 - c.y / c.w * 0.5) * 480.0)) };

    // The crosshair is always in the middle, as in the original, in the outside view
    // too. The laser designator has a mark of its own in its place.
    {
        let at = vec2(wide / 2.0, 240.0);
        if p.gun().is_some_and(|g| g.kind == DESIGNATOR) {
            designator(&mut d, at, w.awaited(p.id), ink, k);
        } else {
            // Red is lost on some eyes, so it's white there, with a dark edge.
            if apart { for o in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] { d.frame("crosshair", 0, at + o, vec4(0.0, 0.0, 0.0, 0.8)); } }
            d.frame("crosshair", 0, at, if apart { Vec4::ONE } else { HOSTILE });
        }
    }
    if let Some(t) = w.units.iter().find(|u| Some(u.id) == w.target) && let Some(at) = project(t.centre()) {
        let c = if t.team == p.team { friend } else { foe };
        if apart && t.team != p.team { d.quad(diamond(5.0).map(|q| q + at + vec2(0.0, 40.0)), c); }
        if t.class == Class::Vehicle && t.team != p.team && !t.stealthy() { for i in 0..4 { d.frame("missile_lock", i, at, c); } } else { d.frame("lock", 0, at, c); }
        let name = title(&t.kind);
        let n = a.width("SmallHudFont", &name);
        let health = format!("{:.0}%", (t.health() * 100.0).max(1.0));
        if k == 1.0 {
            d.text("SmallHudFont", at.x - 34.0 - n, at.y - 51.0, &name, c);
            d.rect(at.x - 34.0 - n, at.y - 41.5, n + 4.0, 1.0, c);
            d.text("NumHudFont", at.x + 8.0, at.y - 54.0, &health, c);
        } else {
            let [name_at, health_at] = tags(at, wide, n * k, a.width("NumHudFont", &health) * k, k);
            zoomed(&mut d, name_at, k, |d| d.text(face("SmallHudFont", k), name_at.x, name_at.y, &name, c));
            d.rect(name_at.x, name_at.y + 8.0 * k + 1.5, n * k + 4.0, 1.0, c);
            zoomed(&mut d, health_at, k, |d| d.text(face("NumHudFont", k), health_at.x, health_at.y, &health, c));
        }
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
    let weapon = |i: usize| { let (name, n) = (WEAPONS[p.guns[i].kind].label, p.rounds(i)); if i % 2 == 0 { format!("{name} {n:.0}") } else { format!("{n:.0}  {name}") } };
    let shown = p.guns.len().min(4);
    let labels: Vec<(usize, f32)> = (0..shown).map(|i| (i, a.width("SmallHudFont", &weapon(i)))).collect();
    let places = selector(&labels, wide, k);
    for i in 0..shown {
        let on = i == p.slot;
        let broken = p.works(Gear::Gun(i)) == 0.0;
        let col = if broken { foe } else { ink };
        d.frame(["wep1_tag", "wep2_tag", "wep3_tag", "wep4_tag"][i], on as usize, Vec2::ZERO, col);
        let (y, reach) = if i < 2 { (415.0, 87.0) } else { (432.0, 73.0) };
        if k == 1.0 {
            if i % 2 == 0 { d.aligned("SmallHudFont", 306.0, y, 1.0, &weapon(i), col); } else { d.text("SmallHudFont", 313.0, y, &weapon(i), col); }
        } else {
            // With more than a row, the one in use stands out, and a dark ground
            // keeps the others readable over the tank.
            let (at, align) = places[i];
            let col = if align != 0.5 || broken { col } else if on { Vec4::ONE } else { col.lerp(Vec4::ONE, 0.25) };
            if align == 0.5 { let w = labels[i].1 * k + 8.0; d.rect(at.x - w / 2.0, at.y - 1.0, w, 8.0 * k + 1.0, SHADE); }
            let at = if align == 0.5 { vec2((at.x - labels[i].1 * k / 2.0).floor(), at.y) } else { at };
            zoomed(&mut d, at, k, |d| d.aligned(face("SmallHudFont", k), at.x, at.y, if align == 1.0 { 1.0 } else { 0.0 }, &weapon(i), col));
        }
        if i % 2 == 0 { d.rect(309.0 - reach, y + 8.0, reach, 1.0, col); } else { d.rect(313.0 - if on { 4.0 } else { 0.0 }, y + 8.0, reach + 7.0 + if on { 4.0 } else { 0.0 }, 1.0, col); }
        if on { d.rect(309.0, y + 8.0, 1.0, 442.0 - y, col); }
        // Struck through, not just another colour.
        if broken && apart { d.rect(if i % 2 == 0 { 309.0 - reach } else { 313.0 }, y + 4.0, reach - 4.0, 1.0, col); }
    }
    // The number and its box grow together.
    let ammo = vec2(308.0, 460.0);
    zoomed(&mut d, ammo, k, |d| {
        d.frame(face("ammo_frame", k), 0, Vec2::ZERO, ink);
        if !p.guns.is_empty() { d.aligned(face("NumHudFont", k), 326.0, 453.0, 1.0, &format!("{:.0}", p.rounds(p.slot)), ink); }
    });

    // Speed, status and energy.
    d.dx = wide - 640.0;
    let kmh = p.vel.length() * 3.6;
    for (tag, value, full, x) in [("spd", kmh, p.top_speed() * 3.6, 403.0), ("nrg", p.energy, p.capacity(), 577.0)] {
        // Each box grows clear of the bars beside it.
        let middle = vec2(x + if tag == "spd" { 21.0 } else { 18.0 }, 395.0);
        zoomed(&mut d, middle, k, |d| d.frame(face(if tag == "spd" { "spd_frame" } else { "nrg_frame" }, k), 0, Vec2::ZERO, ink));
        d.frame(&format!("{tag}_tag"), 0, Vec2::ZERO, ink);
        zoomed(&mut d, middle, k, |d| d.aligned(face("NumHudFont", k), x + 39.0, 389.0, 1.0, &format!("{value:.0}"), ink));
        for i in 0..10 { if value / full.max(1.0) > i as f32 / 10.0 + 0.02 { d.frame(&format!("{tag}_lids"), i, Vec2::ZERO, ink); } }
    }
    for i in 0..3 { d.pane("stat_frame", i); }
    d.pane("stat_frame", 3);
    d.frame("stat_tag", 0, Vec2::ZERO, ink);
    status(&mut d, p, apart);

    if v.map { (d.b, d.glass) = (Batch::new(a.white), Batch::new(a.white)); }

    // Messages, in the original's three places.
    d.dx = 0.0;
    let below = messages(&mut d, &Messages { lesson: v.lesson.map(|l| l.panel()).unwrap_or_default(), own: v.own, secondary: v.secondary, primary: v.primary, alerts: v.alerts, hint: v.hint, ink: alert, friend, amber }, wide, k, v.access.captions);
    (d.glass, d.b, below)
}

/// The designator's mark about `at`. Once a missile is asked for it grows a
/// line to "--", and then to the seconds until it hits.
fn designator(d: &mut Pen, at: Vec2, awaited: Option<Option<u32>>, ink: Vec4, k: f32) {
    for i in 0..if awaited.is_some() { 5 } else { 4 } { d.frame("desig_frame", i, at, ink); }
    let Some(left) = awaited else { return };
    let text = left.map_or("--".to_string(), |n| n.to_string());
    let (font, high) = (face("NumHudFont", k), d.a.frames("NumHudFont").get(b'0' as usize).map_or(0.0, |g| g.h));
    // The bottom right corner stays put when the letters are large.
    let end = at + vec2(72.0, -28.0);
    zoomed(d, end, k, |d| d.aligned(font, end.x, end.y - high, 1.0, &text, ink));
}

/// Where a target's name and its health go when large: kept on the screen and
/// off each other. `n` and `h` are their widths.
fn tags(at: Vec2, wide: f32, n: f32, h: f32, k: f32) -> [Vec2; 2] {
    let health = (at.x + 8.0).min(wide - 2.0 - h);
    let name = (at.x - 34.0 - n).min(health - n - 6.0).max(2.0);
    [vec2(name, (at.y - 43.0 - 8.0 * k).max(2.0)).floor(), vec2(health.max(name + n + 6.0), (at.y - 41.0 - 13.0 * k).max(2.0)).floor()]
}

/// Where each large weapon name goes, from their widths, and by which point of it:
/// 1 the right end, 0 the left, 0.5 the middle. Two go beside each other as ever,
/// if they fit between the radar and the speed's box. Otherwise they stack in one
/// list in the middle, above the tabs, in slot order.
fn selector(labels: &[(usize, f32)], wide: f32, k: f32) -> Vec<(Vec2, f32)> {
    let off = (wide - 640.0) / 2.0;
    let beside = labels.len() < 3 && labels.iter().all(|&(i, w)| w * k <= off + if i % 2 == 0 { 106.0 } else { 123.0 });
    let row = 8.0 * k + 1.0;
    labels.iter().map(|&(i, _)| if beside {
        (vec2(if i % 2 == 0 { 306.0 } else { 313.0 }, (423.0 - row).floor()), if i % 2 == 0 { 1.0 } else { 0.0 })
    } else { (vec2(309.0, (423.0 - (labels.len() - i) as f32 * row).floor()), 0.5) }).collect()
}

struct Messages<'a> { lesson: Vec<(&'a str, bool)>, own: &'a str, secondary: Option<&'a str>, primary: Option<&'a str>, alerts: &'a [(String, f32)], hint: Option<&'a str>, ink: Vec4, friend: Vec4, amber: Vec4 }

/// Draws the lesson `k` times as large, and returns how far down it reaches.
fn teach(d: &mut Pen, m: &Messages, wide: f32, k: f32) -> f32 {
    let (a, font) = (d.a, "MediumFont");
    // A long lesson in large letters would run into the instruments, so it takes
    // the size that keeps it to the top half.
    let fit = |k: f32| {
        let wide = wide / k - 10.0;
        let lines: Vec<(String, Vec4)> = m.lesson.iter().flat_map(|&(t, task)| fold(a, font, t, wide).into_iter().map(move |l| (l, if task { vec4(0.957, 0.702, 0.145, 1.0) } else { vec4(0.714, 0.718, 0.718, 1.0) }))).collect();
        let own = if m.own.is_empty() { vec![] } else if k == 1.0 { vec![m.own.to_string()] } else { fold(a, font, m.own, wide) };
        (lines, own)
    };
    let (mut k, s) = (k, d.s);
    let (lines, own) = loop {
        let (lines, own) = fit(k);
        if k <= 1.0 || k * (lines.len() as f32 * 12.0 + own.len() as f32 * 16.0 + 8.0) <= 240.0 { break (lines, own); }
        // Down by a whole or half pixel.
        k = (((k * s * 2.0).round() - 1.0) / 2.0 / s).max(1.0);
    };
    zoomed(d, Vec2::ZERO, k, |d| {
        let wide = wide / k;
        let mut top = lines.len() as f32 * 12.0 + 6.0;
        d.rect(0.0, 0.0, wide, top, vec4(0.0, 0.0, 0.0, 0.42));
        for (i, (l, ink)) in lines.iter().enumerate() { d.text(face(font, k), 5.0, 3.0 + i as f32 * 12.0, l, *ink); }
        for (i, g) in [0.69, 0.59, 0.32, 0.12].into_iter().enumerate() { d.rect(0.0, top + i as f32, wide, 1.0, vec4(g, g, g, 1.0)); }
        // Our note on the controls has a strip of its own below.
        for l in &own {
            d.rect(0.0, top + 4.0, a.width(font, l) + 10.0, 16.0, SHADE);
            d.text(face(font, k), 5.0, top + 6.0, l, vec4(0.55, 0.80, 1.0, 1.0));
            top += 16.0;
        }
        (top + 2.0) * k
    })
}

/// Draws the messages `k` times as large, on dark ground with `captions`, and
/// returns where a line fits below what is at the top.
fn messages(d: &mut Pen, m: &Messages, wide: f32, k: f32, captions: bool) -> f32 {
    let (a, large) = (d.a, k != 1.0);
    let taught = if m.lesson.is_empty() { 0.0 } else { teach(d, m, wide, k) };
    zoomed(d, Vec2::ZERO, k, |d| {
        // All in the letters' own units from here.
        let (wide, top) = (wide / k, (taught / k).ceil());
        let font = "BigHudFont";
        // Only large letters need more than the original's own breaks.
        let lines = |t: &str, max: f32| if large { wrap(a, font, t, max) } else { vec![t.to_string()] };
        let line = |d: &mut Pen, x: f32, y: f32, t: &str, c: Vec4| {
            let x = if large { x.floor() } else { x };
            // Dark enough for orange letters even before a white sky.
            if captions { d.rect(x - 4.0, y, a.width(font, t) + 8.0, 14.0, SHADE.with_w(0.82)); }
            d.text(face(font, k), x, y, t, c);
        };
        let centred = |d: &mut Pen, y: f32, t: &str, c: Vec4| line(d, wide / 2.0 - a.width(font, t) * 0.5, y, t, c);
        let mut under = if top > 0.0 { top + 4.0 } else { 10.0 };
        let mut y = if top > 0.0 { top + 4.0 } else { 3.0 };
        if let Some(t) = m.secondary {
            for l in lines(t, wide - 20.0) { line(d, 10.0, y, &l, m.amber); y += 14.0; }
            if large || captions { under = y + 2.0; }
        }
        let middle: Vec<String> = m.alerts.iter().flat_map(|t| lines(&t.0, wide - 40.0)).chain(m.primary.iter().flat_map(|t| wrap(a, font, t, wide - if large { 40.0 } else { 80.0 }))).collect();
        // Many large lines start higher, to keep off the crosshair.
        let first = (157.0 / k).floor();
        let mut mid = if large { first.min((232.0 / k).floor() - middle.len() as f32 * 14.0) } else { first };
        if large || captions { mid = mid.max(y + 2.0); }
        for l in &middle { centred(d, mid, l, m.ink); mid += 14.0; }
        if let Some(t) = m.hint {
            // Between the radar and the status, ending where one line does.
            let l = lines(t, wide - 420.0 / k);
            let y = (354.0 / k).floor() - l.len() as f32 * 14.0;
            for (i, l) in l.iter().enumerate() { centred(d, y + i as f32 * 14.0, l, m.friend); }
        }
        under * k
    })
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
    use thunder_brigade::assets::ui::Frame;

    const SHAPES: [(f32, f32); 3] = [(640.0, 480.0), (1280.0, 800.0), (1920.0, 1080.0)];

    /// Letters about as wide as the widest of the original's usual ones.
    fn atlas() -> Atlas {
        Atlas::blank([("SmallHudFont", 6.0, 8.0), ("BigHudFont", 10.0, 14.0), ("MediumFont", 7.0, 12.0)].map(|(n, w, h)| (n.into(), vec![Frame { w, h, ..Default::default() }; 256])).into())
    }

    /// Lays out messages and returns what they cover, in 640x480 units.
    fn laid(a: &Atlas, m: &Messages, size: (f32, f32), k: f32, captions: bool) -> (Vec<[f32; 4]>, f32) {
        let s = size.1 / 480.0;
        let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s, dx: 0.0, dy: 0.0 };
        let below = messages(&mut d, m, size.0 / s, k, captions);
        (d.b.boxes().into_iter().map(|b| b.map(|v| v / s)).collect(), below)
    }

    #[test]
    fn large_letters_cover_whole_or_half_pixels() {
        for h in [480, 720, 800, 1080, 1440, 2160] {
            let s = h as f32 / 480.0;
            let (k, z) = (big(s), detail(h) as f32);
            assert!((1.3..=1.6).contains(&k), "{h}: {k}");
            assert!((k * s * 2.0 - (k * s * 2.0).round()).abs() < 1e-3 && (z / (k * s) - (z / (k * s)).round()).abs() < 1e-3 && z <= 8.0, "{h}: {k} {z}");
        }
    }

    #[test]
    fn long_messages_fit_at_every_shape() {
        let a = atlas();
        let long = "Targets destroyed. Finish the mission or go defend the US depot";
        let alerts = [("Partial damage to laser designators".to_string(), 1.0), ("Front armor plate depleted".into(), 1.0), ("Missile incoming".into(), 1.0)];
        let m = Messages { lesson: vec![], own: "", secondary: Some("Can't engage autopilot while still in battle!"), primary: Some(long), alerts: &alerts, hint: Some("Press 'View' to finish"), ink: ALERT, friend: FRIEND, amber: AMBER };
        for size in SHAPES {
            let wide = size.0 / size.1 * 480.0;
            for (k, captions) in [(big(size.1 / 480.0), false), (big(size.1 / 480.0), true), (1.0, true)] {
                let (boxes, below) = laid(&a, &m, size, k, captions);
                // On the screen, the top ones clear of each other, and all above
                // the instruments but the hint, which keeps between them.
                for b in &boxes { assert!(b[0] >= 0.0 && b[2] <= wide + 0.01 && b[1] >= 0.0 && b[3] <= 356.0, "{size:?} {k}: {b:?}"); }
                for b in boxes.iter().filter(|b| b[3] > 300.0) { assert!(b[0] >= 199.0 && b[2] <= wide - 199.0, "{size:?} {k}: {b:?}"); }
                assert!(below >= 3.0 + 14.0 * k && below < 100.0);
                // Without grounds, every box is a letter.
                if !captions { for (i, p) in boxes.iter().enumerate() { for q in &boxes[..i] { assert!(p[2] <= q[0] + 0.5 || q[2] <= p[0] + 0.5 || p[3] <= q[1] + 0.5 || q[3] <= p[1] + 0.5, "{size:?}: {p:?} {q:?}"); } } }
            }
        }
    }

    #[test]
    fn with_both_off_messages_stay_where_they_were() {
        let a = atlas();
        let alerts = [("Damage".to_string(), 1.0)];
        let m = Messages { lesson: vec![], own: "", secondary: Some("Two"), primary: Some("Primary"), alerts: &alerts, hint: Some("Hint"), ink: ALERT, friend: FRIEND, amber: AMBER };
        let (boxes, below) = laid(&a, &m, (640.0, 480.0), 1.0, false);
        let starts: Vec<[f32; 2]> = [0, 3, 9, 16].map(|i| [boxes[i][0], boxes[i][1]]).into();
        assert_eq!((starts, boxes.len(), below), (vec![[10.0, 3.0], [290.0, 157.0], [285.0, 171.0], [300.0, 340.0]], 20, 10.0));
    }

    #[test]
    fn large_weapon_names_and_target_labels_fit() {
        // The widest names, from the original's letters.
        let labels = [(0, 75.0), (1, 75.0), (2, 59.0), (3, 59.0)];
        for size in SHAPES {
            let (s, wide) = (size.1 / 480.0, size.0 / size.1 * 480.0);
            let off = (wide - 640.0) / 2.0;
            for n in 1..=4 {
                let k = big(s);
                let places = selector(&labels[..n], wide, k);
                for (i, &(p, align)) in places.iter().enumerate() {
                    let w = labels[i].1 * k;
                    let l = p.x - w * align;
                    // Clear of the radar and the speed, above the line and tabs, and
                    // below the hint.
                    assert!(l + off >= 199.0 && l + w + off <= wide - 204.0 && p.y + 8.0 * k <= 423.0 && p.y > 356.0, "{size:?} {n}: {l} {w} {}", p.y);
                    for &(q, _) in &places[..i] { assert!(q.x != p.x || p.y - q.y >= 8.0 * k); }
                }
            }
            for at in [vec2(0.0, 0.0), vec2(wide, 0.0), vec2(wide / 2.0, 200.0), vec2(20.0, 470.0)] {
                let k = big(s);
                let [name, health] = tags(at, wide, 140.0 * k, 52.0 * k, k);
                assert!(name.x >= 0.0 && name.y >= 0.0 && health.x >= name.x + 140.0 * k && health.x + 52.0 * k <= wide, "{size:?} {at:?}");
            }
        }
    }

    /// Every message and lesson of a real copy, in its own letters.
    #[test]
    fn a_real_copys_longest_messages_fit() {
        use thunder_brigade::assets::{cach::Archive, scenario::Scenario, source::Source};
        let Some(game) = std::env::var_os("THUNDER_BRIGADE_GAME") else { return };
        let src = Source::open(std::path::Path::new(&game)).unwrap();
        let a = Atlas::pictures(&Archive::parse(src.read("wrapper.dat").unwrap()).unwrap(), &[], 1).unwrap();
        let mut said = vec![];
        for f in src.list().map(|f| f.0.to_string()).filter(|f| f.ends_with(".sce")) {
            let s = Scenario::parse(&src.read(&f).unwrap()).unwrap();
            said.extend(s.actions.into_iter().filter(|a| matches!(a.kind.as_str(), "Text" | "Win" | "Defeat" | "Retreat") && !a.param.is_empty()).map(|a| a.param));
        }
        let steps = thunder_brigade::training::parse(&src.read("training.ini").unwrap()).unwrap();
        let mut w = World::new(thunder_brigade::terrain::Terrain::flat(64), Scenario::parse(b"#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n").unwrap(), 2, Default::default());
        let mut lesson = Training::new(steps, &mut w);
        let alerts = [("Partial damage to laser designators".to_string(), 1.0), ("Missile incoming".into(), 1.0)];
        for size in SHAPES {
            let (k, wide) = (big(size.1 / 480.0), size.0 / size.1 * 480.0);
            for t in &said {
                let m = Messages { lesson: vec![], own: "", secondary: Some("Enemy sensors are tracking you"), primary: Some(t), alerts: &alerts, hint: Some("Press 'View' to finish"), ink: ALERT, friend: FRIEND, amber: AMBER };
                for b in laid(&a, &m, size, k, true).0 { assert!(b[0] >= 0.0 && b[2] <= wide + 0.01 && b[3] <= 356.0, "{size:?} {t}: {b:?}"); }
            }
        }
        while !lesson.over {
            for size in SHAPES {
                for pad in [false, true] {
                    let (own, k) = (lesson.controls(pad, |n| crate::binds::Binds::default().lesson(crate::options::Layout::Wasd, pad, n)), big(size.1 / 480.0));
                    let m = Messages { lesson: lesson.panel(), own: &own, secondary: Some("Enemy sensors are tracking you"), primary: Some("Exercise completed!"), alerts: &alerts, hint: None, ink: ALERT, friend: FRIEND, amber: AMBER };
                    // A lesson's line may end in spaces, which don't show.
                    let wide = size.0 / size.1 * 480.0;
                    for b in laid(&a, &m, size, k, true).0 { assert!(b[0] >= 0.0 && b[2] <= wide + if b[3] < 250.0 { 12.0 } else { 0.01 } && b[3] <= 334.0, "{size:?} {:?}: {b:?}", lesson.panel()[0]); }
                }
            }
            lesson.next(&mut w, &mut vec![]);
        }
    }
    #[test]
    fn a_foe_set_apart_has_a_shape_of_its_own() {
        for heading in [None, Some(vec2(0.0, -1.0)), Some(vec2(0.6, 0.8))] { assert_ne!(mark(true, heading), mark(false, heading)); }
        // Without a heading a friend is the round blob, and a foe is not.
        assert!(mark(false, None).is_none() && mark(true, None).is_some());
    }
}
