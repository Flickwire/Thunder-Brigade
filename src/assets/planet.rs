//! Packed planets (`Planets/*.lcs`): height, material and colour maps.
//!
//! Worked out from the data files alone, and checked against the two planets
//! that ship both packed and unpacked. See FORMATS.md.
use super::{cach::Archive, jpeg::Tables};

pub struct Planet {
    /// Size in cells; multiples of 64.
    pub w: usize,
    pub h: usize,
    /// Cell coordinates of the north-west corner; the world origin is cell 0,0.
    pub origin: (i32, i32),
    /// Signed height steps, roughly -512..=511.
    pub height: Vec<i16>,
    /// Material number per cell.
    pub material: Vec<u8>,
    /// Baked colour, RGB per cell.
    pub color: Vec<u8>,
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

        let d = a.named("Packed Attributes")?;
        let (mut at, mut material) = (0, vec![0; w * h]);
        for (tx, tz) in tiles(a.get(1).ok_or("tile table missing")?, x0 / 64, z0 / 64, w / 64, h / 64)? {
            let n = *d.get(at).ok_or("material data ended early")? as usize;
            let list = d.get(at + 1..at + 1 + 4 * n).ok_or("material data ended early")?;
            at += 1 + 4 * n;
            let idx = if n > 1 { runs(d, &mut at, 4096)? } else { vec![0; 4096] };
            for (k, m) in idx.iter().enumerate() {
                material[(tz + k / 64) * w + tx + k % 64] = *list.get(*m as usize * 4).ok_or("material index out of range")?;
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
        Ok(Planet { w, h, origin: (x0, z0), height, material, color })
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
