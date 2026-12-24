//! Meshes and their textures from `3dmodels.dat`. See FORMATS.md.
use super::cach::Archive;
use glam::Vec3;

/// Game units to engine metres. A terrain cell is 256 units, or 4 m.
pub const SCALE: f32 = 1.0 / 64.0;

pub struct Texture { pub w: usize, pub h: usize, pub rgb: Vec<u8> }
#[derive(Clone, Copy)]
pub struct Vertex { pub pos: Vec3, pub normal: Vec3, pub uv: [f32; 2] }
/// Triangles that share one texture.
pub struct Mesh { pub texture: Texture, pub tris: Vec<Vertex> }
pub struct Model { pub meshes: Vec<Mesh>, pub min: Vec3, pub max: Vec3 }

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
        [32, 16, 0].map(|s| (v >> s & 0xFFFF).min(255) as u8)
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
        let mut meshes = Vec::with_capacity(nmats);
        for m in 0..nmats {
            let (w, hh) = (r.u16(mats + m * 18)?, r.u16(mats + m * 18 + 2)?);
            // Eight mip levels of (palette, pixels), each an (entry, offset).
            let at = |o: usize| -> Result<&[u8], String> {
                a.get(r.u16(refs + m * 96 + o)?).and_then(|d| d.get(r.u32(refs + m * 96 + o + 2).ok()?..)).ok_or_else(|| "texture reference out of range".into())
            };
            let pal = palette(at(0)?);
            let px = at(6)?.get(..w * hh).ok_or("short texture")?;
            meshes.push(Mesh { texture: Texture { w, h: hh, rgb: px.iter().map(|&p| pal.get(p as usize).copied().ok_or("colour out of range")).collect::<Result<Vec<_>, _>>()?.concat() }, tris: vec![] });
        }
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        for p in 0..nparts {
            let lod = parts + p * 50 + 16; // first level of detail
            let (first, count) = (r.u16(lod + 2)?, r.u16(lod + 4)?);
            for f in first..first + count {
                let o = faces + f * 8;
                let (mat, c0, n) = (r.u16(o + 2)?, r.u16(o + 4)?, r.u16(o + 6)?);
                let mut v = Vec::with_capacity(n);
                for c in c0..c0 + n {
                    let o = corners + c * 6;
                    v.push(Vertex { pos: vec3(r.u16(o)?)?, normal: Vec3::Y, uv: [r.u16(o + 2)? as f32 / 65536.0, r.u16(o + 4)? as f32 / 65536.0] });
                }
                if n < 3 { continue; }
                // Newell's method: stable for thin or nearly collinear faces.
                let normal = (0..n).map(|i| { let (a, b) = (v[i].pos, v[(i + 1) % n].pos); (a - b).cross(a + b) }).sum::<Vec3>().normalize_or(Vec3::Y);
                for q in &mut v { q.normal = normal; min = min.min(q.pos); max = max.max(q.pos); }
                let mesh = meshes.get_mut(mat).ok_or("material out of range")?;
                for i in 1..n - 1 { mesh.tris.extend([v[0], v[i], v[i + 1]]); }
            }
        }
        meshes.retain(|m| !m.tris.is_empty());
        Ok(Self { meshes, min, max })
    }
}
