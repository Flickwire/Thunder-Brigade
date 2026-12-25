//! Meshes and their textures from `3dmodels.dat`. See FORMATS.md.
use super::cach::Archive;
use glam::{Mat4, Vec3};

/// Game units to engine metres. A terrain cell is 256 units, or 4 m.
pub const SCALE: f32 = 1.0 / 64.0;

/// `clear` ones let what is behind show through, and take no light or haze.
pub struct Texture { pub w: usize, pub h: usize, pub rgba: Vec<u8>, pub clear: bool }
#[derive(Clone, Copy)]
pub struct Vertex { pub pos: Vec3, pub normal: Vec3, pub uv: [f32; 2] }
/// Triangles that share one texture.
pub struct Mesh { pub texture: usize, pub tris: Vec<Vertex> }
/// Where a moving part is at one moment: metres moved, then turns clockwise, up
/// and to the right, then its size along each axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key { pub time: f32, pub smooth: bool, pub at: [f32; 9] }
/// Parts form a tree: each moves about its pivot and carries its children.
/// `channel` says which of the model's movements it follows.
#[derive(Clone, Debug)]
pub struct Joint { pub child: usize, pub next: usize, pub pivot: Vec3, pub keys: Vec<Key>, pub channel: usize, pub length: f32, pub always: bool }
pub struct Part { pub joint: Joint, pub meshes: Vec<Mesh> }
pub struct Model {
    pub textures: Vec<Texture>, pub parts: Vec<Part>, pub min: Vec3, pub max: Vec3,
    /// The size of a ball that holds it.
    pub radius: f32,
    /// Numbered places such as muzzles and doorways, with the part each is on.
    points: Vec<Option<(usize, Vec3)>>,
}

/// How far along each of a model's movements is: a turret's turn and climb, or
/// how far each door is open.
pub type Pose = [f32; 3];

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
/// channels, which let the original shade all three in one FPU operation. The
/// lowest byte says how much shows through, out of 32, where that is wanted.
fn palette(d: &[u8], clear: bool) -> Vec<[u8; 4]> {
    d[..d.len().min(2048)].chunks_exact(8).map(|b| {
        let v = f64::from_le_bytes(b.try_into().unwrap()) as u64;
        let [red, green, blue] = [16, 32, 0].map(|s| (v >> s & 0xFFFF).min(255) as u8);
        [red, green, blue, if clear { ((32 - b[0].min(32) as usize) * 255 / 32) as u8 } else { 255 }]
    }).collect()
}

/// One frame of a material. Most have only the one.
fn texture(a: &Archive, r: &Rd, material: usize, frame: usize) -> Result<Texture, String> {
    let (mats, refs) = (r.u32(20)? + material * 18, r.u32(24)?);
    let (w, h) = (r.u16(mats)?, r.u16(mats + 2)?);
    if frame > 0 && frame >= r.u16(mats + 6)? { return Err("texture frame out of range".into()); }
    let clear = r.u16(mats + 4)? >> 1 == 2;
    // Eight mip levels of (palette, pixels), each an (entry, offset).
    let refs = refs + (r.u16(mats + 8)? + frame) * 96;
    let at = |o: usize| -> Result<&[u8], String> {
        a.get(r.u16(refs + o)?).and_then(|d| d.get(r.u32(refs + o + 2).ok()?..)).ok_or_else(|| "texture reference out of range".into())
    };
    let pal = palette(at(0)?, clear);
    let px = at(6)?.get(..w * h).ok_or("short texture")?;
    Ok(Texture { w, h, clear, rgba: px.iter().map(|&p| pal.get(p as usize).copied().ok_or("colour out of range")).collect::<Result<Vec<_>, _>>()?.concat() })
}
/// All the frames of a model's material.
pub fn frames(a: &Archive, name: &str, material: usize) -> Result<Vec<Texture>, String> {
    let r = Rd(a.named(name)?);
    let n = r.u16(r.u32(20)? + material * 18 + 6)?;
    (0..n).map(|f| texture(a, &r, material, f)).collect()
}

impl Model {
    pub fn parse(a: &Archive, name: &str) -> Result<Self, String> {
        let r = Rd(a.named(name)?);
        let h = |i: usize| r.u32(i * 4);
        let (parts, faces, corners, vectors) = (h(0)?, h(3)?, h(4)?, h(7)?);
        let (nparts, nmats, nvec) = (h(8)?, h(10)?, h(11)?);
        if nparts > 256 || nmats > 1024 { return Err("implausible model header".into()); }
        let vec3 = |i: usize| -> Result<Vec3, String> {
            if i >= nvec { return Err("vertex index out of range".into()); }
            let o = vectors + i * 12;
            Ok(Vec3::new(r.f32(o)?, r.f32(o + 4)?, r.f32(o + 8)?) * SCALE)
        };
        let mut textures = Vec::with_capacity(nmats);
        for m in 0..nmats { textures.push(texture(a, &r, m, 0)?); }
        let table = h(1)?;
        let key = |k: usize| -> Result<Key, String> {
            let o = table + k * 53 + 1;
            // After the time come three numbers for curves, which are all zero.
            let f = |i: usize| r.f32(o + i * 4);
            let mut at = [0.0; 9];
            for (i, v) in at.iter_mut().enumerate() { *v = f(4 + i)? * if i < 3 { SCALE } else { 1.0 }; }
            Ok(Key { time: f(0)?, smooth: r.at::<1>(o - 1)?[0] == 0, at })
        };
        let mut out = Vec::with_capacity(nparts);
        for p in 0..nparts {
            let o = parts + p * 50;
            let first = r.u16(o + 2)?;
            let keys = (first..first + r.u16(o)?).map(key).collect::<Result<Vec<_>, _>>()?;
            let pivot = if keys.is_empty() { Vec3::ZERO } else { vec3(r.u16(o + 12)?)? };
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
            out.push(Part { joint: Joint { child: links.0, next: links.1, pivot, keys, channel: r.u16(o + 6)?.min(2), length: r.f32(o + 8)?.max(1e-3), always: r.u16(o + 4)? & 1 == 1 }, meshes });
        }
        // A record shared by all models has their sizes and numbered places.
        let head = Rd(a.named("Header Block")?);
        let entry = 4 + 108 * *a.names.get(name).ok_or("model has no number")? as usize;
        let (n, at) = (head.u32(entry + 0x5C)?.min(64), head.u32(entry + 0x60)?);
        let points = (0..n).map(|i| {
            let o = at + i * 16;
            let part = head.u16(o + 2)?;
            Ok((head.u16(o)? != 0 && part < nparts).then_some((part, Vec3::new(head.f32(o + 4)?, head.f32(o + 8)?, head.f32(o + 12)?) * SCALE)))
        }).collect::<Result<Vec<_>, String>>()?;
        let mut model = Self { textures, parts: out, min: Vec3::MAX, max: Vec3::MIN, radius: head.f32(entry)? * SCALE, points };
        for (m, meshes) in model.pose([0.0; 3]).into_iter().zip(&model.parts).map(|(m, p)| (m, &p.meshes)) {
            for v in meshes.iter().flat_map(|m| &m.tris) { let p = m.transform_point3(v.pos); (model.min, model.max) = (model.min.min(p), model.max.max(p)); }
        }
        Ok(model)
    }

    /// A transform for each part, in the model's own axes.
    pub fn pose(&self, pose: Pose) -> Vec<Mat4> { pose_parts(&self.joints(), pose) }
    pub fn joints(&self) -> Vec<Joint> { self.parts.iter().map(|p| p.joint.clone()).collect() }
    /// A numbered place, or the next lower one there is.
    pub fn point(&self, number: usize, pose: Pose) -> Option<Vec3> {
        let (part, at) = self.points.iter().take(number + 1).rev().flatten().next()?;
        Some(self.pose(pose)[*part].transform_point3(*at))
    }
}

impl Joint {
    fn moved(&self, pose: Pose) -> Mat4 {
        let v = pose[self.channel].clamp(0.0, self.length);
        let Some(last) = self.keys.last() else { return Mat4::IDENTITY };
        if v == 0.0 && !self.always { return Mat4::IDENTITY; }
        let t = v / self.length * last.time;
        let i = self.keys.iter().rposition(|k| k.time <= t).unwrap_or(0);
        let (a, b) = (&self.keys[i], &self.keys[(i + 1).min(self.keys.len() - 1)]);
        let x = if b.time > a.time { ((t - a.time) / (b.time - a.time)).clamp(0.0, 1.0) } else { 0.0 };
        // Smooth stretches pass through their ends without a corner.
        let (before, after) = (&self.keys[i.saturating_sub(1)], &self.keys[(i + 2).min(self.keys.len() - 1)]);
        let at: [f32; 9] = std::array::from_fn(|n| {
            let (p, q) = (a.at[n], b.at[n]);
            if !b.smooth { return p + (q - p) * x; }
            let (m, o) = ((q - before.at[n]) / 2.0, (after.at[n] - p) / 2.0);
            let (x2, x3) = (x * x, x * x * x);
            p * (2.0 * x3 - 3.0 * x2 + 1.0) + m * (x3 - 2.0 * x2 + x) + q * (3.0 * x2 - 2.0 * x3) + o * (x3 - x2)
        });
        let v = |i: usize| Vec3::new(at[i], at[i + 1], at[i + 2]);
        Mat4::from_translation(self.pivot + v(0)) * Mat4::from_rotation_z(-at[3]) * Mat4::from_rotation_x(at[4]) * Mat4::from_rotation_y(at[5]) * Mat4::from_scale(v(6)) * Mat4::from_translation(-self.pivot)
    }
}

pub fn pose_parts(j: &[Joint], pose: Pose) -> Vec<Mat4> {
    let mut out = vec![Mat4::IDENTITY; j.len()];
    if j.is_empty() { return out; }
    let mut todo = vec![(0, Mat4::IDENTITY)];
    while let Some((i, parent)) = todo.pop() {
        out[i] = parent * j[i].moved(pose);
        if j[i].next != 0 { todo.push((j[i].next, parent)); }
        if j[i].child != 0 { todo.push((j[i].child, out[i])); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn children_follow_their_parents() {
        let key = |time: f32, at: [f32; 6]| { let mut v = [1.0; 9]; v[..6].copy_from_slice(&at); Key { time, smooth: false, at: v } };
        let joint = |child, channel, pivot, keys| Joint { child, next: 0, pivot, keys, channel, length: 1.0, always: true };
        let j = [
            joint(1, 0, Vec3::ZERO, vec![key(0.0, [0.0; 6]), key(1.0, [0.0, 0.0, 0.0, 6.2832, 0.0, 0.0])]),
            joint(0, 1, Vec3::new(0.0, 2.0, 0.0), vec![key(0.0, [0.0; 6]), key(1.0, [0.0, 0.0, 0.0, 0.0, 1.5708, 0.0])]),
        ];
        // A gun tip ahead of its hinge points up, then swings round to the right.
        let m = pose_parts(&j, [0.25, 1.0, 0.0]);
        assert!((m[1].transform_point3(Vec3::new(0.0, 3.0, 0.0)) - Vec3::new(2.0, 0.0, 1.0)).length() < 1e-3);
        assert_eq!(pose_parts(&j, [0.0; 3])[1], Mat4::IDENTITY);
    }
}
