//! Sounds from `sound.dat`, and WAV speech in PCM or Microsoft ADPCM.
#[derive(Default)]
pub struct Sound { pub rate: u32, pub channels: usize, pub samples: Vec<i16>, pub looped: bool, /// Metres within which it is at full volume, and how loud that is in decibels.
    pub range: f32, pub level: f32 }

fn u16s(d: &[u8], o: usize) -> Result<usize, String> { d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| "sound ended early".into()) }
fn u32s(d: &[u8], o: usize) -> Result<usize, String> { Ok(u16s(d, o)? | u16s(d, o + 2)? << 16) }

/// 27-byte header: stereo, 16-bit and loop flags, frames, rate, and so on.
pub fn effect(d: &[u8]) -> Result<Sound, String> {
    let (stereo, wide, looped) = match d { [a, b, c, ..] => (*a == 1, *b == 1, *c == 1), _ => return Err("sound ended early".into()) };
    let (n, rate, channels) = (u32s(d, 3)?, u32s(d, 7)?, 1 + stereo as usize);
    let (level, range) = (u32s(d, 15)? as u32 as i32 as f32 / 100.0, f32::from_bits(u32s(d, 19)? as u32) / 64.0);
    if !(4000..=48000).contains(&rate) || n > 1 << 24 { return Err("implausible sound header".into()); }
    let px = d.get(27..27 + n * channels * (1 + wide as usize)).ok_or("sound ended early")?;
    let samples = if wide { px.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect() } else { px.iter().map(|&b| (b as i16 - 128) << 8).collect() };
    Ok(Sound { rate: rate as u32, channels, samples, looped, range: if range > 1.0 && range < 1e4 { range } else { 78.0 }, level: level.clamp(-100.0, 0.0) })
}

const ADAPT: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];

fn adpcm(d: &[u8], ch: usize, align: usize, coef: &[(i32, i32)]) -> Vec<i16> {
    let mut out = vec![];
    for b in d.chunks(align) {
        if b.len() < 7 * ch { break; }
        let i16s = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]) as i32;
        let mut st: Vec<(i32, i32, (i32, i32), i32)> = (0..ch).map(|c| (i16s(3 * ch + 2 * c), i16s(5 * ch + 2 * c), coef.get(b[c] as usize).copied().unwrap_or((256, 0)), i16s(ch + 2 * c))).collect();
        out.extend(st.iter().map(|s| s.1 as i16));
        out.extend(st.iter().map(|s| s.0 as i16));
        for (k, n) in b[7 * ch..].iter().flat_map(|v| [v >> 4, v & 15]).enumerate() {
            let s = &mut st[k % ch];
            let signed = if n > 7 { n as i32 - 16 } else { n as i32 };
            let v = ((s.0 * s.2.0 + s.1 * s.2.1) / 256 + signed * s.3).clamp(-32768, 32767);
            (s.1, s.0) = (s.0, v);
            s.3 = (ADAPT[n as usize] * s.3 / 256).max(16);
            out.push(v as i16);
        }
    }
    out
}

pub fn wav(d: &[u8]) -> Result<Sound, String> {
    if d.get(..4) != Some(b"RIFF") || d.get(8..12) != Some(b"WAVE") { return Err("not a WAV file".into()); }
    let (mut o, mut fmt) = (12, None);
    while o + 8 <= d.len() {
        let n = u32s(d, o + 4)?.min(d.len() - o - 8);
        let b = &d[o + 8..o + 8 + n];
        match &d[o..o + 4] {
            b"fmt " => {
                let coef = if u16s(b, 0)? == 2 { (0..u16s(b, 20)?.min(32)).map(|i| Ok((u16s(b, 22 + i * 4)? as i16 as i32, u16s(b, 24 + i * 4)? as i16 as i32))).collect::<Result<_, String>>()? } else { vec![] };
                fmt = Some((u16s(b, 0)?, u16s(b, 2)?, u32s(b, 4)?, u16s(b, 12)?, u16s(b, 14)?, coef));
            }
            b"data" => {
                let (kind, ch, rate, align, bits, coef) = fmt.ok_or("WAV data before its format")?;
                if !(1..=2).contains(&ch) || rate == 0 || align == 0 { return Err("unsupported WAV layout".into()); }
                let samples = match (kind, bits) {
                    (1, 8) => b.iter().map(|&b| (b as i16 - 128) << 8).collect(),
                    (1, 16) => b.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect(),
                    (2, 4) => adpcm(b, ch, align, &coef),
                    _ => return Err("unsupported WAV encoding".into()),
                };
                return Ok(Sound { rate: rate as u32, channels: ch, samples, looped: false, range: f32::MAX, level: 0.0 });
            }
            _ => {}
        }
        o += 8 + n + n % 2;
    }
    Err("WAV has no sound in it".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effect_header() {
        let mut d = vec![0, 0, 1];
        for v in [2u32, 22050, 60000, 0, 0] { d.extend(v.to_le_bytes()); }
        d.truncate(15);
        d.extend((-600i32).to_le_bytes());
        d.extend(6400f32.to_le_bytes());
        d.extend([0; 4]);
        d.extend([128, 255]);
        let s = effect(&d).unwrap();
        assert_eq!((s.rate, s.channels, s.looped, s.range, s.level, &s.samples[..]), (22050, 1, true, 100.0, -6.0, &[0, 127 << 8][..]));
        assert!(effect(&d[..28]).is_err());
    }
}
