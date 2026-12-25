//! Meshes and their textures from `3dmodels.dat`. See FORMATS.md.
use super::cach::Archive;
use glam::{Mat4, Vec3};

/// Game units to engine metres. A terrain cell is 256 units, or 4 m.
pub const SCALE: f32 = 1.0 / 64.0;

pub struct Texture { pub w: usize, pub h: usize, pub rgb: Vec<u8> }
#[derive(Clone, Copy)]
pub struct Vertex { pub pos: Vec3, pub normal: Vec3, pub uv: [f32; 2] }
/// Triangles that share one texture.
pub struct Mesh { pub texture: usize, pub tris: Vec<Vertex> }
/// Where a hinged part is at one moment: metres, then turns about z and x.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Key { pub time: f32, pub shift: Vec3, pub yaw: f32, pub pitch: f32 }
/// Parts form a tree: each turns about its pivot and carries its children.
pub struct Part { pub child: usize, pub next: usize, pub pivot: Vec3, pub keys: [Key; 2], pub meshes: Vec<Mesh> }
pub struct Model { pub textures: Vec<Texture>, pub parts: Vec<Part>, pub min: Vec3, pub max: Vec3 }

/// How to pose a model's moving parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pose { Doors(f32), Aim { yaw: f32, pitch: f32 } }

impl Part {
    /// Turrets are the parts that can turn all the way round.
    pub fn turns(&self) -> bool { (self.keys[1].yaw - self.keys[0].yaw).abs() > 6.0 }
}

struct Rd<'a>(&'a [u8]);
impl Rd<'_> {
    fn u16(&self, o: usize) -> Result<usize, String> { Ok(u16::from_le_bytes(self.at(o)?) as usize) }
    fn u32(&self, o: usize) -> Result<usize, String> { Ok(u32::from_le_bytes(self.at(o)?) as usize) }
    fn f32(&self, o: usize) -> Result<f32, String> { Ok(f32::from_le_bytes(self.at(o)?)) }
    fn at<const N: usize>(&self, o: usize) -> Result<[u8; N], String> {
        self.0.get(o..o + N).map(|b| b.try_into().unwrap()).ok_or_else(|| "model data out of range".into())
    }
}

/// Up to 256 colours. Entries are doubles whose integer value packs three 16-bit
/// channels, which let the original shade all three in one FPU operation.
fn palette(d: &[u8]) -> Vec<[u8; 3]> {
    d[..d.len().min(2048)].chunks_exact(8).map(|b| {
        let v = f64::from_le_bytes(b.try_into().unwrap()) as u64;
        [16, 32, 0].map(|s| (v >> s & 0xFFFF).min(255) as u8)
    }).collect()
}

impl Model {
    pub fn parse(a: &Archive, name: &str) -> Result<Self, String> {
        let r = Rd(a.named(name)?);
        let h = |i: usize| r.u32(i * 4);
        let (parts, faces, corners, vectors) = (h(0)?, h(3)?, h(4)?, h(7)?);
        let (mats, refs, nparts, nmats, nvec) = (h(5)?, h(6)?, h(8)?, h(10)?, h(11)?);
        if nparts > 256 || nmats > 1024 { return Err("implausible model header".into()); }
        let vec3 = |i: usize| -> Result<Vec3, String> {
            if i >= nvec { return Err("vertex index out of range".into()); }
            let o = vectors + i * 12;
            Ok(Vec3::new(r.f32(o)?, r.f32(o + 4)?, r.f32(o + 8)?) * SCALE)
        };
        let mut textures = Vec::with_capacity(nmats);
        for m in 0..nmats {
            let (w, hh) = (r.u16(mats + m * 18)?, r.u16(mats + m * 18 + 2)?);
            // Eight mip levels of (palette, pixels), each an (entry, offset).
            let at = |o: usize| -> Result<&[u8], String> {
                a.get(r.u16(refs + m * 96 + o)?).and_then(|d| d.get(r.u32(refs + m * 96 + o + 2).ok()?..)).ok_or_else(|| "texture reference out of range".into())
            };
            let pal = palette(at(0)?);
            let px = at(6)?.get(..w * hh).ok_or("short texture")?;
            textures.push(Texture { w, h: hh, rgb: px.iter().map(|&p| pal.get(p as usize).copied().ok_or("colour out of range")).collect::<Result<Vec<_>, _>>()?.concat() });
        }
        let table = h(1)?;
        let key = |k: usize| -> Result<Key, String> {
            let o = table + k * 53 + 1;
            let f = |i: usize| r.f32(o + i * 4);
            Ok(Key { time: f(0)?, shift: Vec3::new(f(4)?, f(5)?, f(6)?) * SCALE, yaw: f(7)?, pitch: f(8)? })
        };
        let mut out = Vec::with_capacity(nparts);
        for p in 0..nparts {
            let o = parts + p * 50;
            // Only the kinds from 2 up have keys.
            let hinged = r.u16(o)? >= 2;
            let keys = if hinged { let k = r.u16(o + 2)?; [key(k)?, key(k + r.u16(o + 4)?.min(1))?] } else { [Key::default(); 2] };
            let pivot = if hinged { vec3(r.u16(o + 12)?)? } else { Vec3::ZERO };
            let links = (r.u16(o + 46)?, r.u16(o + 48)?);
            if links.0 >= nparts || links.1 >= nparts || [links.0, links.1].iter().any(|&l| l != 0 && l <= p) { return Err("model parts are linked wrongly".into()); }
            let (first, count) = (r.u16(o + 18)?, r.u16(o + 20)?);
            let mut meshes: Vec<Mesh> = vec![];
            for f in first..first + count {
                let o = faces + f * 8;
                let (mat, c0, n) = (r.u16(o + 2)?, r.u16(o + 4)?, r.u16(o + 6)?);
                if mat >= nmats { return Err("material out of range".into()); }
                let mut v = Vec::with_capacity(n);
                for c in c0..c0 + n {
                    let o = corners + c * 6;
                    v.push(Vertex { pos: vec3(r.u16(o)?)?, normal: Vec3::Y, uv: [r.u16(o + 2)? as f32 / 65536.0, r.u16(o + 4)? as f32 / 65536.0] });
                }
                if n < 3 { continue; }
                // Newell's method: stable for thin or nearly collinear faces.
                let normal = (0..n).map(|i| { let (a, b) = (v[i].pos, v[(i + 1) % n].pos); (a - b).cross(a + b) }).sum::<Vec3>().normalize_or(Vec3::Y);
                for q in &mut v { q.normal = normal; }
                let i = meshes.iter().position(|m| m.texture == mat).unwrap_or_else(|| { meshes.push(Mesh { texture: mat, tris: vec![] }); meshes.len() - 1 });
                for k in 1..n - 1 { meshes[i].tris.extend([v[0], v[k], v[k + 1]]); }
            }
            out.push(Part { child: links.0, next: links.1, pivot, keys, meshes });
        }
        let mut model = Self { textures, parts: out, min: Vec3::MAX, max: Vec3::MIN };
        for (m, meshes) in model.pose(Pose::Doors(0.0)).into_iter().zip(&model.parts).map(|(m, p)| (m, &p.meshes)) {
            for v in meshes.iter().flat_map(|m| &m.tris) { let p = m.transform_point3(v.pos); (model.min, model.max) = (model.min.min(p), model.max.max(p)); }
        }
        Ok(model)
    }

    /// A transform for each part, in the model's own axes.
    pub fn pose(&self, pose: Pose) -> Vec<Mat4> { pose_parts(&self.joints(), pose) }
    pub fn joints(&self) -> Vec<Joint> { self.parts.iter().map(|p| Joint { child: p.child, next: p.next, pivot: p.pivot, keys: p.keys, turns: p.turns(), solid: !p.meshes.is_empty() }).collect() }
}

/// What posing needs to know about a part.
pub struct Joint { pub child: usize, pub next: usize, pub pivot: Vec3, pub keys: [Key; 2], pub turns: bool, pub solid: bool }

pub fn pose_parts(j: &[Joint], pose: Pose) -> Vec<Mat4> {
    let mut out = vec![Mat4::IDENTITY; j.len()];
    if j.is_empty() { return out; }
    // (part, parent's transform, whether it is mounted on the turret)
    let mut todo = vec![(0, Mat4::IDENTITY, false)];
    while let Some((i, parent, mounted)) = todo.pop() {
        let p = &j[i];
        let [a, b] = p.keys;
        let (mut shift, mut yaw, mut pitch) = (a.shift, a.yaw, a.pitch);
        match pose {
            Pose::Doors(t) if !p.turns => { let t = t.clamp(0.0, 1.0); shift = a.shift.lerp(b.shift, t); yaw += (b.yaw - a.yaw) * t; pitch += (b.pitch - a.pitch) * t; }
            Pose::Aim { yaw: y, .. } if p.turns => yaw = y,
            // Guns hang from bare joints; the solid parts just follow along.
            Pose::Aim { pitch: q, .. } if mounted && !p.solid => pitch = q,
            _ => {}
        }
        let m = parent * Mat4::from_translation(p.pivot + shift) * Mat4::from_rotation_z(yaw) * Mat4::from_rotation_x(pitch) * Mat4::from_translation(-p.pivot);
        out[i] = m;
        if p.next != 0 { todo.push((p.next, parent, mounted)); }
        if p.child != 0 { todo.push((p.child, m, mounted || p.turns)); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn children_follow_their_parents() {
        let still = [Key::default(); 2];
        let spin = [Key::default(), Key { yaw: 6.283, ..Default::default() }];
        let j = [Joint { child: 1, next: 0, pivot: Vec3::ZERO, keys: still, turns: false, solid: true }, Joint { child: 2, next: 0, pivot: Vec3::ZERO, keys: spin, turns: true, solid: false }, Joint { child: 0, next: 0, pivot: Vec3::new(0.0, 2.0, 0.0), keys: still, turns: false, solid: false }];
        let m = pose_parts(&j, Pose::Aim { yaw: std::f32::consts::FRAC_PI_2, pitch: std::f32::consts::FRAC_PI_2 });
        assert_eq!(m[0], Mat4::IDENTITY);
        // A gun tip ahead of its hinge points up, then swings round to -x.
        assert!((m[2].transform_point3(Vec3::new(0.0, 3.0, 0.0)) - Vec3::new(-2.0, 0.0, 1.0)).length() < 1e-5);
    }
}
