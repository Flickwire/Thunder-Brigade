//! Heightfield in engine space: x east, y up, z south, in metres.
use crate::assets::planet::Planet;
use glam::{Vec3, vec3};

/// One cell is 1024 game units; one height step is 64.
pub const CELL: f32 = 16.0;

pub struct Terrain {
    pub w: usize,
    pub h: usize,
    /// World position of vertex 0,0 (north-west).
    pub x0: f32,
    pub z0: f32,
    pub height: Vec<f32>,
    pub color: Vec<[u8; 3]>,
    /// Whether each cell is open water.
    pub wet: Vec<bool>,
}

impl Terrain {
    pub fn from_planet(p: &Planet) -> Self {
        // The file runs south to north; engine z runs the other way.
        let rows = || (0..p.h).rev().flat_map(|r| r * p.w..(r + 1) * p.w);
        Self {
            w: p.w,
            h: p.h,
            x0: p.origin.0 as f32 * CELL,
            z0: -(p.origin.1 + p.h as i32 - 1) as f32 * CELL,
            height: rows().map(|i| p.height[i] as f32).collect(),
            color: rows().map(|i| [p.color[i * 3], p.color[i * 3 + 1], p.color[i * 3 + 2]]).collect(),
            wet: rows().map(|i| p.material[i] == 0).collect(),
        }
    }

    /// Stands in while a saved battle is being loaded.
    pub fn empty() -> Self { Self::flat(2) }

    pub fn flat(n: usize) -> Self {
        let o = -(n as f32) * CELL / 2.0;
        Self { w: n, h: n, x0: o, z0: o, height: vec![0.0; n * n], color: vec![[120; 3]; n * n], wet: vec![false; n * n] }
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let g = |v: f32, n: usize| {
            let v = (v / CELL).clamp(0.0, (n - 1) as f32 - 0.001);
            (v as usize, v.fract())
        };
        let ((ix, fx), (iz, fz)) = (g(x - self.x0, self.w), g(z - self.z0, self.h));
        let at = |x: usize, z: usize| self.height[z * self.w + x];
        let a = at(ix, iz) * (1.0 - fx) + at(ix + 1, iz) * fx;
        let b = at(ix, iz + 1) * (1.0 - fx) + at(ix + 1, iz + 1) * fx;
        a * (1.0 - fz) + b * fz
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
    #[test]
    fn north_is_negative_z() {
        // Two by two cells, with the northern (second) row higher.
        let p = Planet { w: 2, h: 2, origin: (0, 0), height: vec![0, 0, 10, 10], material: vec![0; 4], color: vec![0; 12] };
        let t = Terrain::from_planet(&p);
        assert!(t.height(8.0, 0.0) < 0.1);
        assert!((t.height(8.0, -16.0) - 10.0).abs() < 0.1);
        assert!((t.height(8.0, -8.0) - 5.0).abs() < 0.1);
    }
}
