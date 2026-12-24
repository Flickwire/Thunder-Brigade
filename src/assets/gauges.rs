//! The HUD's round and slanted parts, as geometry.
//!
//! Centres, radii, angles and lines were measured from the original sprites,
//! in their 640x480 screen units, and are drawn here at any scale. Each shape
//! is a distance field, so edges are clean and joins never show.
use super::ui::Bitmap;
use glam::{Vec2, vec2};

enum Shape {
    /// Part of a ring: centre, inner and outer radius, from and to degrees.
    Arc(Vec2, f32, f32, f32, f32),
    Line(Vec2, Vec2, f32),
    Disc(Vec2, f32),
    Poly(Vec<Vec2>),
    /// Another shape, keeping only what's to the right of a to b.
    Trim(Box<Shape>, Vec2, Vec2),
}
use Shape::*;

/// Degrees anticlockwise from the right, as drawn on a screen with y down.
fn polar(c: Vec2, r: f32, deg: f32) -> Vec2 { let a = deg.to_radians(); c + vec2(a.cos(), -a.sin()) * r }

impl Shape {
    /// Signed distance, negative inside.
    fn distance(&self, p: Vec2) -> f32 {
        match self {
            Arc(c, r0, r1, a0, a1) => {
                let (d, mid) = (p - *c, (r0 + r1) / 2.0);
                let ring = (d.length() - mid).abs() - (r1 - r0) / 2.0;
                if a1 - a0 >= 360.0 { return ring; }
                // Inside is anticlockwise of the first edge, clockwise of the second.
                let edge = |a: f32| { let u = polar(Vec2::ZERO, 1.0, a); u.x * d.y - u.y * d.x };
                ring.max(edge(*a0)).max(-edge(*a1))
            }
            Line(a, b, w) => {
                let u = (*b - *a).normalize_or(Vec2::X);
                let d = p - (*a + *b) / 2.0;
                (d.dot(u).abs() - a.distance(*b) / 2.0).max(d.perp_dot(u).abs() - w / 2.0)
            }
            Disc(c, r) => p.distance(*c) - r,
            Trim(s, a, b) => s.distance(p).max(-(*b - *a).normalize_or(Vec2::X).perp_dot(p - *a)),
            Poly(v) => {
                let (mut d, mut inside) = (f32::MAX, false);
                for i in 0..v.len() {
                    let (a, b) = (v[i], v[(i + 1) % v.len()]);
                    let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    d = d.min(p.distance(a + (b - a) * t));
                    if (a.y <= p.y) != (b.y <= p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) { inside = !inside; }
                }
                if inside { -d } else { d }
            }
        }
    }
}

fn tick(c: Vec2, r0: f32, r1: f32, deg: f32) -> Shape { Line(polar(c, r0, deg), polar(c, r1, deg), 3.4) }

/// A 60 degree bracket: ring from `r0` to `r1`, with a radial tick each end.
fn bracket(c: Vec2, r0: f32, r1: f32, reach: f32, from: f32) -> Vec<Shape> {
    vec![Arc(c, r0, r1, from, from + 60.0), tick(c, r0, reach, from), tick(c, r0, reach, from + 60.0)]
}

/// What to fill, what to cut out of it, and the bounds: x, y, width, height.
type Drawing = (Vec<Shape>, Vec<Shape>, [i32; 4]);

fn shapes(name: &str, f: usize) -> Option<Drawing> {
    let (radar, dial) = (vec2(128.5, 395.5), vec2(511.0, 395.5));
    let whole = |s, b| Some((s, vec![], b));
    match (name, f) {
        ("rdr_frame", 0) => whole(bracket(radar, 55.5, 63.5, 75.0, 90.0), [58, 317, 76, 60]),
        ("rdr_frame", 1) => {
            let mut s = bracket(radar, 55.5, 63.5, 75.0, -30.0);
            s.push(Line(polar(radar, 60.0, 0.0), polar(radar, 71.0, 0.0), 3.0));
            whole(s, [172, 353, 32, 84])
        }
        ("rdr_frame", 2) => {
            let mut s = bracket(radar, 55.5, 63.5, 75.0, 210.0);
            s.push(Line(polar(radar, 62.0, 240.0), polar(radar, 71.5, 240.0), 2.0));
            whole(s, [58, 415, 76, 60])
        }
        ("rdr_center", 0) => whole(vec![Poly(vec![vec2(128.0, 390.5), vec2(132.2, 399.2), vec2(123.8, 399.2)])], [121, 388, 14, 14]),
        ("rdr_arrow", 0..=23) => {
            let a = 90.0 - f as f32 * 15.0;
            let side = polar(Vec2::ZERO, 5.6, a + 90.0);
            let base = polar(radar, 47.3, a);
            let at = polar(radar, 50.0, a);
            whole(vec![Poly(vec![polar(radar, 54.0, a), base + side, base - side])], [at.x as i32 - 8, at.y as i32 - 8, 17, 17])
        }
        ("rdr_blob", 0) => whole(vec![Disc(vec2(24.0, 32.0), 3.0)], [20, 28, 8, 8]),
        ("throttle", 0) => whole(vec![Disc(vec2(474.0, 446.0), 3.0)], [470, 442, 8, 8]),
        ("stat_frame", 0 | 1) => {
            let left = f == 0;
            let a = |d: f32| if left { 180.0 - d } else { d };
            let (lo, hi) = (a(14.8), a(53.4));
            whole(vec![Arc(dial, 60.2, 69.2, lo.min(hi), lo.max(hi)), tick(dial, 60.2, 81.7, lo), tick(dial, 60.2, 76.5, hi)], [if left { 427 } else { 541 }, 329, 54, 54])
        }
        ("stat_frame", 2) => {
            // The ring's lower ends are cut along the lines to the labels.
            let (l0, l1, r0, r1) = (vec2(479.9, 445.6), vec2(470.2, 468.6), vec2(542.1, 445.6), vec2(551.8, 468.6));
            let ring = Trim(Box::new(Trim(Box::new(Arc(dial, 60.0, 69.5, 230.0, 310.0)), l1, l0)), r0, r1);
            whole(vec![ring, Line(vec2(511.0, 464.0), vec2(511.0, 477.0), 4.0), Line(l0.lerp(l1, 0.13), l1, 2.0), Line(r0.lerp(r1, 0.13), r1, 2.0), Line(vec2(438.0, 468.5), vec2(470.6, 468.5), 1.2), Line(vec2(551.4, 468.5), vec2(590.0, 468.5), 1.2)], [434, 442, 160, 38])
        }
        ("spd_lids" | "nrg_lids", 0..=9) => {
            // Ten equal steps; each edge is pulled in by half the gap.
            let a = 58.8 - 7.85 * f as f32;
            let left = name == "spd_lids";
            let mid = if left { 180.0 + a } else { -a };
            let edge = |d: f32, k: f32| { let n = polar(Vec2::ZERO, 0.55, mid + d + 90.0 * k); [polar(dial, 36.5, mid + d) + n, polar(dial, 57.3, mid + d) + n] };
            let ([p, q], [t, u]) = (edge(-3.925, 1.0), edge(3.925, -1.0));
            let at = polar(dial, 47.0, mid);
            whole(vec![Poly(vec![p, q, u, t])], [at.x as i32 - 15, at.y as i32 - 15, 31, 31])
        }
        ("lock" | "missile_lock", 0) => {
            let c = vec2(1.0, 0.0);
            let mut s = vec![Arc(c, 19.0, 21.0, 0.0, 360.0), Line(vec2(-32.0, -40.5), vec2(-20.6, -40.5), 1.2), Line(vec2(-21.2, -40.7), vec2(-9.2, -17.4), 1.8)];
            s.extend([90.0, 270.0, 27.0, 153.0, 207.0, 333.0].map(|a| Line(polar(c, 13.0, a), polar(c, 20.0, a), 2.0)));
            whole(s, [-34, -43, 58, 66])
        }
        ("missile_lock", 1) => whole(bracket(vec2(1.0, 0.0), 25.0, 33.0, 41.0, 150.0), [-40, -26, 24, 52]),
        ("missile_lock", 2) => whole(bracket(vec2(1.0, 0.0), 25.0, 33.0, 41.0, 30.0), [-3, -44, 44, 36]),
        ("missile_lock", 3) => whole(bracket(vec2(1.0, 0.0), 25.0, 33.0, 41.0, 270.0), [-3, 8, 44, 36]),
        ("crosshair", _) => whole([90.0, 270.0, 27.0, 153.0, 207.0, 333.0].map(|a| Line(polar(Vec2::ZERO, 6.0, a), polar(Vec2::ZERO, 15.5, a), 1.8)).into(), [-18, -18, 36, 36]),
        ("desig_frame", 3) => {
            let c = vec2(1.0, 1.0);
            let mut s = vec![Arc(c, 19.0, 21.0, 0.0, 360.0)];
            s.extend([0.0, 90.0].map(|a| Line(polar(c, 20.0, a), polar(c, 20.0, a + 180.0), 1.8)));
            whole(s, [-22, -22, 46, 46])
        }
        ("map_frame", 0) => whole(vec![Line(vec2(155.8, 443.4), vec2(170.2, 468.7), 2.0), Line(vec2(169.6, 468.5), vec2(201.0, 468.5), 1.2)], [152, 440, 52, 32]),
        ("wep1_tag" | "wep2_tag" | "wep3_tag" | "wep4_tag", on @ 0..=1) => {
            let (x, y) = if matches!(name, "wep1_tag" | "wep2_tag") { (202.0, 423.0) } else { (216.0, 430.0) };
            let left = matches!(name, "wep1_tag" | "wep3_tag");
            // The right-hand tabs mirror the left across the ammunition box.
            let p = |dx: f32, dy: f32| vec2(if left { x + dx } else { 616.0 - x - dx }, y + dy);
            let rim = vec![p(6.6, 0.4), p(20.7, 0.4), p(20.7, 2.4), p(11.0, 20.6), p(0.4, 15.2)];
            let dot = Disc(p(6.0, 13.0), 3.2);
            let bounds = [p(if left { -2.0 } else { 23.0 }, 0.0).x as i32, y as i32 - 2, 25, 25];
            if on == 1 { return Some((vec![Poly(rim)], vec![dot], bounds)); }
            let mut s: Vec<Shape> = (0..5).map(|i| { let (a, b) = (rim[i], rim[(i + 1) % 5]); let e = (b - a).normalize() * 0.6; Line(a - e, b + e, 1.2) }).collect();
            s.push(dot);
            whole(s, bounds)
        }
        _ => None,
    }
}

/// White art with soft-edged coverage, `s` pixels to the source unit.
pub fn draw(name: &str, frame: usize, s: usize) -> Option<Bitmap> {
    let (add, cut, [x, y, w, h]) = shapes(name, frame)?;
    let (ow, oh) = (w as usize * s, h as usize * s);
    let mut rgba = Vec::with_capacity(ow * oh * 4);
    for r in 0..oh { for c in 0..ow {
        let p = vec2(x as f32 + (c as f32 + 0.5) / s as f32, y as f32 + (r as f32 + 0.5) / s as f32);
        let d = add.iter().map(|q| q.distance(p)).fold(f32::MAX, f32::min);
        let d = cut.iter().map(|q| -q.distance(p)).fold(d, f32::max);
        rgba.extend([255, 255, 255, ((0.5 - d * s as f32).clamp(0.0, 1.0) * 255.0).round() as u8]);
    } }
    Some(Bitmap { x, y, w: ow, h: oh, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [(&str, usize); 16] = [("rdr_frame", 3), ("rdr_center", 1), ("rdr_arrow", 24), ("rdr_blob", 1), ("throttle", 1), ("stat_frame", 3), ("spd_lids", 10), ("nrg_lids", 10), ("lock", 1), ("missile_lock", 4), ("crosshair", 1), ("map_frame", 1), ("wep1_tag", 2), ("wep2_tag", 2), ("wep3_tag", 2), ("wep4_tag", 2)];
    #[test]
    fn nothing_is_empty_or_cut_off() {
        for (n, f) in ALL.iter().flat_map(|&(n, k)| (0..k).map(move |f| (n, f))) {
            let b = draw(n, f, 3).unwrap_or_else(|| panic!("{n} {f}"));
            let a = |x: usize, y: usize| b.rgba[(y * b.w + x) * 4 + 3];
            assert!((0..b.w * b.h).any(|i| b.rgba[i * 4 + 3] == 255), "{n} {f} is empty");
            assert!((0..b.w).all(|x| a(x, 0) == 0 && a(x, b.h - 1) == 0) && (0..b.h).all(|y| a(0, y) == 0 && a(b.w - 1, y) == 0), "{n} {f} touches its bounds");
        }
    }
    #[test]
    fn gauge_segments_are_all_alike() {
        let area = |n, f| draw(n, f, 6).unwrap().rgba.chunks(4).map(|p| p[3] as f32).sum::<f32>();
        let first = area("spd_lids", 0);
        for f in 0..10 { for n in ["spd_lids", "nrg_lids"] { assert!((area(n, f) / first - 1.0).abs() < 0.01, "{n} {f}"); } }
    }
}
