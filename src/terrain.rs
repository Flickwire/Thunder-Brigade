//! The ground, in engine space: x east, y up, z south, in metres.
//!
//! A map holds one height for every 16 metres. Like the original, the rest is
//! grown from it: five times over, each square is split in four and every new
//! point gets a little random roughness, set by its material. The same rules
//! always give the same ground, so nothing but the map needs storing.
use crate::assets::planet::Planet;
use glam::{Vec3, vec3};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// One cell is 1024 game units; heights are kept in game units, 64 a metre.
pub const CELL: f32 = 16.0;
/// How many times a cell is split; the finest points are half a metre apart.
pub const LEVELS: u8 = 5;
/// Squares along a patch's side.
pub const SIDE: i32 = 64;
/// Points kept below and above a patch, for its children and slopes.
const LOW: i32 = 2;
const HIGH: i32 = 3;
const SPAN: usize = (SIDE + 1 + LOW + HIGH) as usize;
/// The level that things rest on and hit: points two metres apart.
const SOLID: u8 = 3;

/// The random numbers used throughout the original.
pub fn next(x: u32) -> u32 { x.wrapping_mul(69069).wrapping_add(17009) }

/// A kind of ground: how rough each level is, in height and in shade, and the
/// colours it takes by height and slope.
#[derive(Clone)]
pub struct Material { height: [Rc<[i16; 256]>; 5], shade: [Rc<[i16; 256]>; 5], base: i32, shift: u32, ramp: Rc<Vec<[u8; 4]>> }

/// 256 random steps. Each byte gives how far they reach, up and down: every two
/// more halve it, and 26 means none.
fn steps(reach: [u8; 2]) -> [i16; 256] {
    let [up, down] = reach.map(|e| if e >= 26 { 1 } else { (if e & 1 == 1 { 11585u32 } else { 16384 }) >> (e / 2) });
    let mut x = 0x1234_5678u32;
    std::array::from_fn(|_| { let v = if x & 0x8000 == 0 { -(((x >> 8) % down) as i32) } else { ((x >> 8) % up) as i32 }; x = next(x); v as i16 })
}

/// A square of ground at one level: heights, shades and materials, with a margin.
pub struct Patch { h: Vec<i16>, shade: Vec<u8>, mat: Vec<u16> }
impl Patch {
    /// `x` and `y` count points east and north from the patch's corner.
    fn at(x: i32, y: i32) -> usize { (y + LOW) as usize * SPAN + (x + LOW) as usize }
}
/// A point ready to draw. The second set is where the next coarser level would
/// put it, so that levels can melt into each other. Alpha marks open water.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Point { pub height: f32, pub coarse: f32, pub color: [u8; 4], pub coarse_color: [u8; 4] }

pub struct Terrain {
    /// Size in cells, and the world position of the north-west corner.
    pub w: usize,
    pub h: usize,
    pub x0: f32,
    pub z0: f32,
    origin: (i32, i32),
    height: Vec<i16>, shade: Vec<u8>, mat: Vec<u16>,
    materials: Vec<Material>,
    /// Each row's own twist to the random numbers.
    rows: [u8; 256],
    made: RefCell<HashMap<(u8, i32, i32), Rc<Patch>>>,
}

impl Terrain {
    pub fn from_planet(p: &Planet) -> Self {
        let mut known: HashMap<[u8; 2], Rc<[i16; 256]>> = HashMap::new();
        let mut rough = |r: [u8; 2]| known.entry(r).or_insert_with(|| Rc::new(steps(r))).clone();
        let ramps: HashMap<u8, Rc<Vec<[u8; 4]>>> = p.looks.iter().map(|(&k, l)| (k, Rc::new(l.ramp()))).collect();
        let plain = Rc::new(vec![[128, 128, 128, 0]; 128 * 32]);
        let materials = p.kinds.iter().map(|k| {
            let look = p.looks.get(&k.look);
            Material { height: std::array::from_fn(|i| rough(k.rough[i])), shade: std::array::from_fn(|i| rough(k.rough[5 + i])), base: k.base, shift: look.map_or(8, |l| l.shift), ramp: ramps.get(&k.look).unwrap_or(&plain).clone() }
        }).collect();
        Self::new(p.w, p.h, p.origin, p.height.iter().map(|&h| h * 64).collect(), p.shade.clone(), p.kind.clone(), materials)
    }

    fn new(w: usize, h: usize, origin: (i32, i32), height: Vec<i16>, shade: Vec<u8>, mat: Vec<u16>, materials: Vec<Material>) -> Self {
        let mut x = 9999u32;
        let rows = std::array::from_fn(|i| { let v = (x + i as u32) & 0xFFFF; x = (x * 21301 + 17009) & 0xFFFF; (v ^ v >> 8) as u8 });
        // The file runs south to north; engine z runs the other way.
        Self { w, h, x0: origin.0 as f32 * CELL, z0: -(origin.1 + h as i32 - 1) as f32 * CELL, origin, height, shade, mat, materials, rows, made: RefCell::default() }
    }

    /// Stands in while a saved battle is being loaded.
    pub fn empty() -> Self { Self::flat(2) }

    pub fn flat(n: usize) -> Self {
        let none = Rc::new([0; 256]);
        let plain = Material { height: std::array::from_fn(|_| none.clone()), shade: std::array::from_fn(|_| none.clone()), base: 0, shift: 8, ramp: Rc::new(vec![[120, 120, 120, 0]; 128 * 32]) };
        let o = -(n as i32) / 2;
        Self::new(n, n, (o, o), vec![0; n * n], vec![128; n * n], vec![0; n * n], vec![plain])
    }

    /// Levels the ground a building covers, and a little around it, to the average
    /// height along that area's edge. Gives the new height in metres.
    pub fn flatten(&mut self, x: f32, z: f32, reach: f32, covers: impl Fn(f32, f32) -> bool) -> Option<f32> {
        let (mx, my, n) = ((x / CELL).round() as i32, (-z / CELL).round() as i32, (reach / CELL).ceil() as i32 + 1);
        // One span for each row, without gaps and one wider at each end.
        let row = |y: i32| { let mut v = (mx - n..=mx + n).filter(|&x| covers(x as f32 * CELL, -y as f32 * CELL)); let a = v.next()?; Some((a - 1, v.last().unwrap_or(a) + 1)) };
        let spans: Vec<Option<(i32, i32)>> = (my - n..=my + n).map(row).collect();
        let near = |i: i32| usize::try_from(i).ok().and_then(|i| spans.get(i).copied().flatten());
        let rows: Vec<(i32, i32, i32)> = (-1..=spans.len() as i32).filter_map(|i| [near(i - 1), near(i), near(i + 1)].into_iter().flatten().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).map(|s| (my - n + i, s.0, s.1))).collect();
        let cell = |x: i32, y: i32| { let (c, r) = (x - self.origin.0, y - self.origin.1); (c >= 0 && r >= 0 && c < self.w as i32 && r < self.h as i32).then(|| r as usize * self.w + c as usize) };
        let mut edge = vec![];
        for (i, &(y, a, b)) in rows.iter().enumerate() {
            if i == 0 || i + 1 == rows.len() { edge.extend((a..=b).filter_map(|x| cell(x, y))); } else { edge.extend([a, b].into_iter().filter_map(|x| cell(x, y))); }
        }
        if edge.is_empty() { return None; }
        let mean = edge.iter().map(|&i| self.height[i] as f32).sum::<f32>() / edge.len() as f32;
        let to = (mean / 64.0).round() as i16 * 64;
        let all: Vec<usize> = rows.iter().flat_map(|&(y, a, b)| (a..=b).map(move |x| (x, y))).filter_map(|(x, y)| cell(x, y)).collect();
        for i in all { self.height[i] = to; }
        self.made.borrow_mut().clear();
        Some(to as f32 / 64.0)
    }

    /// The patch of a level that starts `x` and `y` whole patches from the origin.
    pub fn patch(&self, level: u8, x: i32, y: i32) -> Rc<Patch> {
        if let Some(p) = self.made.borrow().get(&(level, x, y)) { return p.clone(); }
        let p = Rc::new(if level == 0 { self.cells(x, y) } else { self.split(level, x, y) });
        let mut made = self.made.borrow_mut();
        // Plenty for all that's near; old ones are quick to make again.
        if made.len() > 2000 { made.clear(); }
        made.insert((level, x, y), p.clone());
        p
    }

    fn cells(&self, x: i32, y: i32) -> Patch {
        let n = SPAN * SPAN;
        let mut p = Patch { h: vec![0; n], shade: vec![128; n], mat: vec![0; n] };
        for r in -LOW..=SIDE + HIGH { for c in -LOW..=SIDE + HIGH {
            let (cx, cy) = ((x * SIDE + c - self.origin.0).clamp(0, self.w as i32 - 1), (y * SIDE + r - self.origin.1).clamp(0, self.h as i32 - 1));
            let (from, to) = (cy as usize * self.w + cx as usize, Patch::at(c, r));
            (p.h[to], p.shade[to], p.mat[to]) = (self.height[from], self.shade[from], self.mat[from]);
        } }
        p
    }

    /// Four points for every one in the level above.
    fn split(&self, level: u8, x: i32, y: i32) -> Patch {
        let up = self.patch(level - 1, x >> 1, y >> 1);
        let n = SPAN * SPAN;
        let mut p = Patch { h: vec![0; n], shade: vec![0; n], mat: vec![0; n] };
        // Where this patch starts within the one above.
        let (ox, oy) = ((x & 1) * SIDE / 2, (y & 1) * SIDE / 2);
        let l = level as usize - 1;
        for r in -LOW / 2..=(SIDE + HIGH) / 2 { for c in -LOW / 2..=(SIDE + HIGH) / 2 {
            let i = Patch::at(c + ox, r + oy);
            let m = &self.materials[up.mat[i] as usize];
            // The random step for each point depends on its place and on the
            // values around it.
            let (gx, gy) = (x * SIDE / 2 + c, y * SIDE / 2 + r);
            let mut k = (gx ^ gx >> 8) as u8 ^ self.rows[(gy & 255) as usize];
            let (s, h) = (|d: usize| up.shade[i + d] as i32, |d: isize| up.h[i.wrapping_add_signed(d)] as i32);
            let shade = |mean: i32, k: u8| (mean + m.shade[l][k as usize] as i8 as i32).clamp(0, 255);
            let e = shade((s(0) + s(1)) >> 1, k);
            k ^= s(0) as u8;
            let n = shade((s(0) + s(SPAN)) >> 1, k);
            k ^= n as u8;
            let ne = shade((3 * (e + n) + 2 * s(SPAN + 1)) >> 3, k);
            let row = SPAN as isize;
            let rough = |k: u8| m.height[l][k as usize] as i32;
            let far = h(-1) + h(2);
            let he = ((9 * (h(0) + h(1)) - far) >> 4) + rough(k);
            k ^= far as u8;
            let far = h(-row) + h(2 * row);
            let hn = ((9 * (h(0) + h(row)) - far) >> 4) + rough(k);
            k ^= far as u8;
            let hne = h(row + 1) + ((21 * (((he + hn) >> 1) - h(row + 1))) >> 5) + rough(k);
            for (j, (dx, dy, height, shade)) in [(0, 0, h(0), s(0)), (1, 0, he, e), (0, 1, hn, n), (1, 1, hne, ne)].into_iter().enumerate() {
                let (fx, fy) = (c * 2 + dx, r * 2 + dy);
                if fx > SIDE + HIGH || fy > SIDE + HIGH { continue; }
                let to = Patch::at(fx, fy);
                (p.h[to], p.shade[to]) = (height as i16, shade as u8);
                // Where materials meet, each point takes one of its neighbours'.
                let near = [up.mat[i], up.mat[i + 1], up.mat[i + SPAN], up.mat[i + SPAN + 1]];
                let pick = next((k as u32) << 8 ^ (gx as u32) ^ (gy as u32) << 16) >> 20;
                p.mat[to] = match j { 0 => near[0], 1 => near[(pick & 1) as usize], 2 => near[(pick & 1) as usize * 2], _ => near[(pick & 3) as usize] };
            }
        } }
        p
    }

    /// A point's colour, by its height, shade and slope. The sun is in the
    /// north-east.
    fn color(&self, level: u8, p: &Patch, x: i32, y: i32) -> [u8; 4] {
        const LIT: [u8; 32] = [2, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5, 6, 7, 8, 8, 9, 10, 10, 11, 11, 12, 12, 13, 13, 13, 14, 14, 14, 14, 15, 15];
        let i = Patch::at(x, y);
        let m = &self.materials[p.mat[i] as usize];
        let slope = |a: usize, b: usize| LIT[(((p.h[a] as i32 - p.h[b] as i32) >> (7 - level)) + 16).clamp(0, 31) as usize] as usize;
        let row = (((p.h[i] as i32 - m.base) >> m.shift) + (p.shade[i] as i32 >> 1)).clamp(0, 127) as usize;
        m.ramp[row * 32 + slope(i - 1, i + 1) + slope(i - SPAN, i + SPAN)]
    }

    /// A patch's points, row by row from the south-west corner.
    pub fn points(&self, level: u8, x: i32, y: i32) -> Vec<Point> {
        let p = self.patch(level, x, y);
        let up = (level > 0).then(|| (self.patch(level - 1, x >> 1, y >> 1), (x & 1) * SIDE / 2, (y & 1) * SIDE / 2));
        let mut out = Vec::with_capacity(((SIDE + 1) * (SIDE + 1)) as usize);
        for r in 0..=SIDE { for c in 0..=SIDE {
            let (height, color) = (p.h[Patch::at(c, r)] as f32 / 64.0, self.color(level, &p, c, r));
            let (coarse, coarse_color) = up.as_ref().map_or((height, color), |(u, ox, oy)| {
                // Between two of its points, or on the slope from corner to corner.
                let (a, b) = ((c / 2 + ox, r / 2 + oy), ((c + 1) / 2 + ox, (r + 1) / 2 + oy));
                let (ca, cb) = (self.color(level - 1, u, a.0, a.1), self.color(level - 1, u, b.0, b.1));
                ((u.h[Patch::at(a.0, a.1)] as f32 + u.h[Patch::at(b.0, b.1)] as f32) / 128.0, std::array::from_fn(|i| ((ca[i] as u16 + cb[i] as u16) / 2) as u8))
            });
            out.push(Point { height, coarse, color, coarse_color });
        } }
        out
    }

    pub fn height(&self, x: f32, z: f32) -> f32 { self.height_at(SOLID, x, z) }
    /// Between the map's own points alone: quick, for things far away.
    pub fn rough(&self, x: f32, z: f32) -> f32 { self.height_at(0, x, z) }
    /// The height as drawn close up.
    pub fn surface(&self, x: f32, z: f32) -> f32 { self.height_at(LEVELS, x, z) }
    fn height_at(&self, level: u8, x: f32, z: f32) -> f32 {
        let s = (1 << level) as f32 / CELL;
        let (x, y) = (x.clamp(self.x0, self.x0 + (self.w - 1) as f32 * CELL) * s, -z.clamp(self.z0, self.z0 + (self.h - 1) as f32 * CELL) * s);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        if level == 0 {
            // The map's own points, straight from the map.
            let h = |dx: i32, dy: i32| { let (c, r) = ((ix + dx - self.origin.0).clamp(0, self.w as i32 - 1), (iy + dy - self.origin.1).clamp(0, self.h as i32 - 1)); self.height[r as usize * self.w + c as usize] as f32 };
            let (fx, fy) = (x - x.floor(), y - y.floor());
            return ((h(0, 0) * (1.0 - fx) + h(1, 0) * fx) * (1.0 - fy) + (h(0, 1) * (1.0 - fx) + h(1, 1) * fx) * fy) / 64.0;
        }
        let p = self.patch(level, ix.div_euclid(SIDE), iy.div_euclid(SIDE));
        let (i, fx, fy) = (Patch::at(ix.rem_euclid(SIDE), iy.rem_euclid(SIDE)), x - x.floor(), y - y.floor());
        let h = |d: usize| p.h[i + d] as f32;
        ((h(0) * (1.0 - fx) + h(1) * fx) * (1.0 - fy) + (h(SPAN) * (1.0 - fx) + h(SPAN + 1) * fx) * fy) / 64.0
    }

    /// Keeps a position on the map; true if it had to move.
    pub fn clamp(&self, p: &mut Vec3) -> bool {
        let m = vec3(CELL * 2.0, 0.0, CELL * 2.0);
        let lo = vec3(self.x0, f32::MIN, self.z0) + m;
        let hi = vec3(self.x0 + (self.w - 1) as f32 * CELL, f32::MAX, self.z0 + (self.h - 1) as f32 * CELL) - m;
        let q = p.clamp(lo, hi);
        std::mem::replace(p, q) != q
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bumpy() -> Terrain {
        let mut t = Terrain::flat(128);
        for i in 0..t.height.len() { t.height[i] = ((i * 37 % 101) as i16 - 50) * 64; }
        t.materials[0].height = std::array::from_fn(|i| Rc::new(steps([14 + 2 * i as u8; 2])));
        t
    }
    #[test]
    fn north_is_negative_z() {
        let mut t = Terrain::flat(8);
        for c in 0..8 { t.height[4 * 8 + c] = 640; }
        // Row 4 is the world's middle, and the rows after it are further north.
        assert!((t.height(0.0, 0.0) - 10.0).abs() < 0.1 && t.height(0.0, -48.0).abs() < 1.0);
        for c in 0..8 { t.height[6 * 8 + c] = 1280; }
        t.made.borrow_mut().clear();
        assert!((t.height(0.0, -32.0) - 20.0).abs() < 0.1);
    }
    #[test]
    fn neighbouring_patches_agree_along_their_edges() {
        let t = bumpy();
        for l in 1..=LEVELS {
            let (a, b, c) = (t.points(l, 0, 0), t.points(l, 1, 0), t.points(l, 0, 1));
            for i in 0..=SIDE as usize {
                assert_eq!(a[i * 65 + 64].height, b[i * 65].height, "level {l} east {i}");
                assert_eq!(a[64 * 65 + i].height, c[i].height, "level {l} north {i}");
            }
        }
    }
    #[test]
    fn each_level_keeps_the_points_above_it() {
        let t = bumpy();
        let (a, b) = (t.points(2, 0, 0), t.points(3, 0, 0));
        for r in 0..=32 { for c in 0..=32 { assert_eq!(a[r * 65 + c].height, b[2 * r * 65 + 2 * c].height); } }
        assert!(b.iter().any(|p| (p.height - p.coarse).abs() > 0.05));
        assert!((t.height(8.0, -8.0) - t.surface(8.0, -8.0)).abs() < 0.01);
    }
}
