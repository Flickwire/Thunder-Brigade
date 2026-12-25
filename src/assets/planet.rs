//! Packed planets (`Planets/*.lcs`): heights, ground materials and the picture
//! for the map screen. See FORMATS.md.
use super::{cach::Archive, jpeg::Tables};
use crate::terrain::next;
use std::collections::HashMap;

pub struct Planet {
    /// Size in cells; multiples of 64.
    pub w: usize,
    pub h: usize,
    /// Cell coordinates of the north-west corner; the world origin is cell 0,0.
    pub origin: (i32, i32),
    /// Signed height steps, roughly -512..=511.
    pub height: Vec<i16>,
    /// Which of `kinds` each cell is.
    pub kind: Vec<u16>,
    pub kinds: Vec<Kind>,
    pub looks: HashMap<u8, Look>,
    /// Light and dark patches: 0 to 252, and 128 is even.
    pub shade: Vec<u8>,
    /// The picture for the map screen, RGB per cell.
    pub color: Vec<u8>,
}

/// A kind of ground: its look, the height that look is measured from in game
/// units, and how rough each of five levels is, in height and then in shade.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind { pub look: u8, pub base: i32, pub rough: [[u8; 2]; 10] }

/// Colours by height, from the top down, and how patchy they are.
#[derive(Clone, Debug)]
pub struct Look { pub name: String, keys: Vec<(u32, [f32; 3])>, patchy: [u32; 9], pub shift: u32, bright: f32 }

impl Look {
    fn all(d: &[u8]) -> Result<HashMap<u8, Self>, String> {
        let (mut at, mut out) = (0, HashMap::new());
        while at < d.len() {
            let end = at + 1 + d[at + 1..].iter().position(|&b| b == 0).ok_or("material name has no end")?;
            let r = d.get(end + 1..end + 301).ok_or("material ended early")?;
            let n = |i: usize| u32::from_le_bytes(r[i * 4..i * 4 + 4].try_into().unwrap());
            let mut keys: Vec<(u32, [f32; 3])> = vec![];
            for i in 0..32 {
                let c = n(i * 2 + 1);
                // The list ends where the heights stop rising.
                if keys.last().is_some_and(|k| n(i * 2) <= k.0 || k.0 >= 127) { break; }
                keys.push((n(i * 2), [16, 8, 0].map(|s| (c >> s & 255) as f32)));
            }
            out.insert(d[at], Self { name: String::from_utf8_lossy(&d[at + 1..end]).into(), keys, patchy: std::array::from_fn(|i| n(64 + i)), shift: n(73).min(15), bright: f32::from_bits(n(74)) });
            at = end + 301;
        }
        Ok(out)
    }

    /// Colours for 128 heights by 32 slopes. Pure black is a hole that shows
    /// the water, and is marked in the alpha.
    pub fn ramp(&self) -> Vec<[u8; 4]> {
        let mut out = vec![[0; 4]; 128 * 32];
        for row in 0..128u32 {
            let i = self.keys.iter().rposition(|k| k.0 <= row).unwrap_or(0);
            let (a, b) = (self.keys[i], *self.keys.get(i + 1).unwrap_or(&self.keys[i]));
            let t = if b.0 > a.0 { (row - a.0) as f32 / (b.0 - a.0) as f32 } else { 0.0 };
            let c: [f32; 3] = std::array::from_fn(|k| ((a.1[k] + (b.1[k] - a.1[k]) * t) * self.bright).round());
            let wet = c.iter().all(|v| *v <= 0.0);
            for col in 0..32 {
                let [r, g, b] = c.map(|v| (v * (33 + col) as f32 / 64.0).clamp(0.0, 255.0) as u8);
                out[(127 - row as usize) * 32 + col] = [r, g, b, if wet { 255 } else { 0 }];
            }
        }
        out
    }

    /// The light and dark patches of one 64 by 64 tile, by splitting squares.
    /// Tiles count from the far corner of the largest possible map.
    fn patches(&self, tx: u32, tz: u32) -> Vec<u8> {
        const N: usize = 65;
        let run = |x: u32, z: u32, edge: u32| {
            let mut v = (x << 16 ^ z ^ edge).wrapping_mul(0x1C58_7629).wrapping_add(0x4606_33EE);
            move || { v = next(v); v as i32 as f32 / 2147483648.0 }
        };
        // Neighbours draw their shared edges from the same numbers.
        let mut g: Vec<f32> = std::iter::repeat_with(run(tx, tz, 0)).take(N * N).collect();
        for (x, at) in [(tx, 0), (tx + 1, 64)] {
            let mut v = run(x, tz, 0x8000);
            for r in 1..64 { g[r * N + at] = v(); }
        }
        let mut v = run(tx, tz + 1, 0);
        for c in 0..64 { g[64 * N + c] = v(); }
        for c in [0, 64, 64 * N, 64 * N + 64] { g[c] = 0.0; }
        // Rounded to single precision only when stored, as the original does.
        let mean = |g: &[f32], a: usize, b: usize| (g[a] as f64 + g[b] as f64) * 0.5;
        for i in 0..6 {
            let (s, half) = (64 >> i, 32 >> i);
            let e = (27 + 2 * i as i32 - 4 - if i < 2 { 0 } else { self.patchy[i - 2] as i32 }).max(14);
            let size = if i < 2 { 0.0 } else { ((if e & 1 == 1 { 46340 } else { 65536 }) >> (e / 2)) as f64 / 8.0 };
            for r in (0..N).step_by(s) { for c in (half..N).step_by(s) { let k = r * N + c; g[k] = (g[k] as f64 * size + mean(&g, k - half, k + half)) as f32; } }
            for r in (half..N).step_by(s) {
                let (up, down) = (half * N, r * N);
                for c in (0..N).step_by(s) { let k = down + c; g[k] = (g[k] as f64 * size + mean(&g, k - up, k + up)) as f32; }
                // The middle follows the level's two upright sides only.
                for c in (half..N).step_by(s) { let k = down + c; let side = |k: usize| mean(&g, k - up, k + up); g[k] = (g[k] as f64 * size + (side(k - half) + side(k + half)) * 0.5) as f32; }
            }
        }
        (0..64).flat_map(|r| (0..64).map(move |c| r * N + c)).map(|i| (((g[i] as f64 + 64.5) as i32 >> 1).clamp(0, 63) * 4) as u8).collect()
    }
}

/// Run-length code: below 0x80, that many + 1 literals; then runs of b - 126;
/// 0xFC to 0xFF are runs of 256, 512, 1024 and 2048.
pub fn runs(d: &[u8], at: &mut usize, count: usize) -> Result<Vec<u8>, String> {
    let mut o = Vec::with_capacity(count);
    while o.len() < count {
        let b = *d.get(*at).ok_or("run data ended early")? as usize;
        if b < 128 {
            o.extend(d.get(*at + 1..*at + 2 + b).ok_or("run data ended early")?);
            *at += b + 2;
        } else {
            let v = *d.get(*at + 1).ok_or("run data ended early")?;
            let n = if b < 252 { b - 126 } else { 256 << (b - 252) };
            o.resize(o.len() + n, v);
            *at += 2;
        }
    }
    if o.len() == count { Ok(o) } else { Err("run crosses the end of its block".into()) }
}

/// Cell corner of each stored tile. Rows can be shorter than the map is wide.
fn tiles(d: &[u8], x0: i32, z0: i32, tw: usize, th: usize) -> Result<Vec<(usize, usize)>, String> {
    let i = |k: usize| d.get(k * 4..k * 4 + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).ok_or("tile table too short");
    let (mut k, mut o) = (3, vec![]);
    if (i(1)?, i(2)?) != (z0, th as i32) { return Err("tile table does not match map bounds".into()); }
    for z in 0..th {
        let (x, n) = (i(k)? - x0, i(k + 1)?);
        if x < 0 || n < 0 || (x + n) as usize > tw { return Err("tile row out of bounds".into()); }
        o.extend((x..x + n).map(|x| (x as usize * 64, z * 64)));
        k += 2 + n as usize;
    }
    Ok(o)
}

impl Planet {
    pub fn parse(data: Vec<u8>) -> Result<Self, String> {
        let a = Archive::parse(data)?;
        let info = a.named("Map Info")?;
        if info.len() < 32 || &info[..4] != b"0PAM" { return Err("unexpected Map Info".into()); }
        let i = |k: usize| i32::from_le_bytes(info[k * 4..k * 4 + 4].try_into().unwrap());
        let (x0, z0, x1, z1) = (i(2), i(3), i(4), i(5));
        if [x0, z0, x1, z1].iter().any(|v| v.abs() > 8192 || v % 64 != 0) || x1 <= x0 || z1 <= z0 { return Err("bad map bounds".into()); }
        let (w, h) = ((x1 - x0) as usize, (z1 - z0) as usize);

        let img = Tables::default().decode(a.named("Packed Height")?)?.ok_or("empty height image")?;
        if (img.w, img.h) != (w, h) { return Err("height size does not match map bounds".into()); }
        let fix = runs(a.named("Height Correction")?, &mut 0, w * h)?;
        let height = img.planes[0].iter().zip(&fix).map(|(v, f)| v - 512 + (*f as i16 - 128)).collect();

        let looks = Look::all(a.named("Texture Info")?)?;
        // Ten pairs of roughness for each number.
        let rough = a.get(0).ok_or("roughness table missing")?;
        let d = a.named("Packed Attributes")?;
        let (mut at, mut kind, mut shade) = (0, vec![0u16; w * h], vec![128u8; w * h]);
        let (mut kinds, mut known): (Vec<Kind>, HashMap<u32, u16>) = (vec![], HashMap::new());
        for (tx, tz) in tiles(a.get(1).ok_or("tile table missing")?, x0 / 64, z0 / 64, w / 64, h / 64)? {
            let n = *d.get(at).ok_or("material data ended early")? as usize;
            let mut list = vec![];
            for b in d.get(at + 1..at + 1 + 4 * n).ok_or("material data ended early")?.chunks_exact(4) {
                let v = u32::from_le_bytes(b.try_into().unwrap());
                let next = known.len() as u16;
                list.push(*known.entry(v).or_insert_with(|| {
                    let r = rough.get((v as usize & 0x1FFF) * 20..).and_then(|r| r.get(..20));
                    // Ten bits of height, with a sign, in steps of a metre.
                    kinds.push(Kind { look: (v >> 23) as u8, base: ((v >> 13) << 6) as u16 as i16 as i32, rough: std::array::from_fn(|i| r.map_or([26; 2], |r| [r[i * 2], r[i * 2 + 1]])) });
                    next
                }));
            }
            at += 1 + 4 * n;
            let idx = if n > 1 { runs(d, &mut at, 4096)? } else { vec![0; 4096] };
            let mut drawn: HashMap<u8, Vec<u8>> = HashMap::new();
            for (k, m) in idx.iter().enumerate() {
                let to = (tz + k / 64) * w + tx + k % 64;
                kind[to] = *list.get(*m as usize).ok_or("material index out of range")?;
                let look = kinds[kind[to] as usize].look;
                if let Some(l) = looks.get(&look) { shade[to] = drawn.entry(look).or_insert_with(|| l.patches((x0 / 64 + (tx / 64) as i32 + 32) as u32, (z0 / 64 + (tz / 64) as i32 + 32) as u32))[k]; }
            }
        }

        // First level: overview image, shared tables, then 128x128 blocks.
        let base = i(6);
        let get = |k: usize| a.get(base as usize + k).ok_or("colour image missing");
        if base < 0 { return Err("bad colour index".into()); }
        let mut t = Tables::default();
        t.decode(get(1)?)?;
        let (bw, bh) = (w.div_ceil(128), h.div_ceil(128));
        let mut color = vec![0; w * h * 3];
        for b in 0..bw * bh {
            let img = t.decode(get(2 + b)?)?.ok_or("empty colour block")?;
            let rgb = img.rgb();
            let (ox, oz) = (b % bw * 128, b / bw * 128);
            for z in 0..img.h.min(h - oz) {
                let n = img.w.min(w - ox) * 3;
                // Unlike the heights, the pictures have north at the top.
                let to = ((h - 1 - oz - z) * w + ox) * 3;
                color[to..to + n].copy_from_slice(&rgb[z * img.w * 3..][..n]);
                // The images were encoded with blue in the red channel.
                color[to..to + n].chunks_exact_mut(3).for_each(|p| p.swap(0, 2));
            }
        }
        Ok(Planet { w, h, origin: (x0, z0), height, kind, kinds, looks, shade, color })
    }
}

/// A water surface (`.wat`): an 8-bit picture with a palette. Returns its size
/// and RGB pixels.
pub fn water(d: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    if d.len() < 32 || &d[..6] != b"mhwanh" { return Err("not a water picture".into()); }
    let n = |i: usize| u16::from_be_bytes([d[8 + i * 2], d[9 + i * 2]]) as usize;
    let (w, h, colours) = (n(0), n(1), n(2));
    let (pal, px) = d[32..].split_at_checked(colours * 3).ok_or("short water palette")?;
    let px = px.get(..w * h).ok_or("short water picture")?;
    let rgb = px.iter().map(|&p| pal.get(p as usize * 3..p as usize * 3 + 3)).collect::<Option<Vec<_>>>().ok_or("water colour out of range")?.concat();
    Ok((w, h, rgb))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn water_pictures() {
        let mut d = b"mhwanh\0\x04\0\x02\0\x01\0\x02".to_vec();
        d.resize(32, 0);
        d.extend([1, 2, 3, 4, 5, 6, 1, 0]);
        assert_eq!(water(&d).unwrap(), (2, 1, vec![4, 5, 6, 1, 2, 3]));
        d.pop();
        assert!(water(&d).is_err());
    }
    #[test]
    fn run_codes() {
        let mut at = 0;
        // 3 literals, a run of 4, then a run of 256.
        assert_eq!(runs(&[2, 7, 8, 9, 130, 5, 252, 1], &mut at, 263).unwrap()[..8], [7, 8, 9, 5, 5, 5, 5, 1]);
        assert_eq!(at, 8);
        assert!(runs(&[252, 1], &mut 0, 100).is_err());
        assert!(runs(&[130], &mut 0, 4).is_err());
    }
}
