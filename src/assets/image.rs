//! Interface pictures in `Wrapper.dat`: a header, then frames that are raw
//! pixels, JPEG or small Photoshop files.
use super::{jpeg::Tables, ui::Bitmap};

fn u32s(d: &[u8], o: usize) -> Result<usize, String> { d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or_else(|| "picture ended early".into()) }

/// Flat Photoshop files, 8 bits a channel, run-length coded or raw.
fn photoshop(d: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let be = |o: usize, n: usize| d.get(o..o + n).map(|b| b.iter().fold(0usize, |v, &x| v << 8 | x as usize)).ok_or("photoshop data ended early");
    let (ch, h, w) = (be(12, 2)?, be(14, 4)?, be(18, 4)?);
    if !(3..=4).contains(&ch) || w * h == 0 || w * h > 1 << 24 || be(22, 2)? != 8 { return Err("unsupported photoshop layout".into()); }
    let mut o = 26;
    for _ in 0..3 { o += 4 + be(o, 4)?; }
    let packed = be(o, 2)? == 1;
    o += 2 + if packed { ch * h * 2 } else { 0 };
    let mut rgba = vec![255; w * h * 4];
    for c in 0..ch { for r in 0..h {
        let mut x = 0;
        while x < w {
            let (n, run) = if !packed { (w, None) } else {
                let b = be(o, 1)? as u8 as i8;
                o += 1;
                if b == -128 { continue; }
                if b >= 0 { (b as usize + 1, None) } else { o += 1; ((1 - b as i32) as usize, Some(be(o - 1, 1)? as u8)) }
            };
            if x + n > w { return Err("photoshop row overflow".into()); }
            for k in 0..n {
                let v = match run { Some(v) => v, None => { o += 1; be(o - 1, 1)? as u8 } };
                // The game keeps its masks the other way round.
                rgba[(r * w + x + k) * 4 + c] = if c == 3 { 255 - v } else { v };
            }
            x += n;
        }
    } }
    Ok((w, h, rgba))
}

pub fn frames(d: &[u8]) -> Result<Vec<Bitmap>, String> {
    let (x, y, n) = (u32s(d, 12)? as i32, u32s(d, 16)? as i32, u32s(d, 24)?);
    if n > 1024 { return Err("implausible picture count".into()); }
    (0..n).map(|f| {
        let o = 37 + f * 16;
        let (w, h, size, at) = (u32s(d, o)?, u32s(d, o + 4)?, u32s(d, o + 8)?, u32s(d, o + 12)?);
        let px = d.get(at..at + size).ok_or("picture ended early")?;
        let (w, h, rgba) = if px.starts_with(b"8BPS") { photoshop(px)? }
            else if px.starts_with(&[0xFF, 0xD8]) {
                let i = Tables::default().decode(px)?.ok_or("empty picture")?;
                (i.w, i.h, i.rgb().chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect())
            }
            else if size == w * h * 4 { (w, h, px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()) }
            else if size == w * h * 3 { (w, h, px.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect()) }
            else { return Err("unknown picture encoding".into()) };
        Ok(Bitmap { x, y, w, h, rgba })
    }).collect()
}
