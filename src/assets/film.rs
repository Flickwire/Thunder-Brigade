//! The game's films: AVI files with Cinepak or Motion JPEG pictures and PCM or
//! IMA ADPCM sound. The original CD's films use Indeo, which isn't supported, so
//! importing converts them to Motion JPEG.
use super::{audio::Sound, jpeg::Tables};

type Res<T> = Result<T, String>;
fn le16(d: &[u8], o: usize) -> Res<usize> { d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| "film ended early".into()) }
fn le32(d: &[u8], o: usize) -> Res<usize> { Ok(le16(d, o)? | le16(d, o + 2)? << 16) }
fn be16(d: &[u8], o: usize) -> Res<usize> { d.get(o..o + 2).map(|b| (b[0] as usize) << 8 | b[1] as usize).ok_or_else(|| "film picture ended early".into()) }

pub struct Film { pub w: usize, pub h: usize, pub fps: f32, pub sound: Option<Sound>, data: Vec<u8>, frames: Vec<(usize, usize)>, next: usize, video: Codec }

enum Codec { Cinepak(Cinepak), Jpeg(Tables, Vec<u8>) }

impl Film {
    pub fn open(data: Vec<u8>) -> Res<Self> {
        if data.get(..4) != Some(b"RIFF") || data.get(8..12) != Some(b"AVI ") { return Err("not an AVI film".into()); }
        let all = le32(&data, 4)?.saturating_add(8);
        if all > data.len() { return Err("film is cut short".into()); }
        let (mut frames, mut sound_at) = (vec![], vec![]);
        let (mut size, mut fps, mut fmt, mut kind, mut jpeg) = (None, 15.0, None, [0u8; 4], false);
        // Lists are walked in place, since what's in them is all that matters.
        let mut o = 12;
        while o + 8 <= all {
            let (id, n) = (&data[o..o + 4], le32(&data, o + 4)?);
            let at = o + 8;
            if id == b"LIST" { o = at + 4; continue; }
            let end = at.saturating_add(n);
            let d = data.get(at..end).ok_or("film ended early")?;
            match id {
                b"strh" => { kind.copy_from_slice(d.get(..4).ok_or("film header ended early")?); if &kind == b"vids" { fps = le32(d, 24)? as f32 / le32(d, 20)?.max(1) as f32; } }
                b"strf" if &kind == b"vids" => { jpeg = match d.get(16..20).map(|c| c.to_ascii_lowercase()).as_deref() { Some(b"cvid") => false, Some(b"mjpg") => true, _ => return Err("this film uses a codec I can't play".into()) }; size = Some((le32(d, 4)?, le32(d, 8)?)); }
                b"strf" if &kind == b"auds" => fmt = Some((le16(d, 0)?, le16(d, 2)?, le32(d, 4)?, le16(d, 12)?, le16(d, 14)?)),
                b"00dc" | b"00db" | b"01dc" => frames.push((at, end)),
                b"01wb" | b"00wb" => sound_at.push((at, end)),
                _ => {}
            }
            o = end + n % 2;
        }
        let (w, h) = size.ok_or("film has no pictures")?;
        if w == 0 || h == 0 || w > 2048 || h > 2048 || !(1.0..=120.0).contains(&fps) { return Err("implausible film header".into()); }
        if frames.is_empty() { return Err("film has no pictures".into()); }
        // Sound I don't know leaves a silent film.
        let sound = fmt.filter(|f| (1..=2).contains(&f.1) && (4000..=96000).contains(&f.2)).and_then(|(tag, ch, rate, align, bits)| {
            let raw: Vec<u8> = sound_at.iter().flat_map(|&(a, b)| &data[a..b]).copied().collect();
            let samples = match (tag, bits) { (1, 16) => raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect(), (0x11, 4) => ima(&raw, ch, align), _ => return None };
            Some(Sound { rate: rate as u32, channels: ch, samples, looped: false, range: f32::MAX, level: 0.0 })
        });
        Ok(Self { w, h, fps, sound, data, frames, next: 0, video: if jpeg { Codec::Jpeg(Tables::default(), vec![0; w * h * 3]) } else { Codec::Cinepak(Cinepak::new(w, h)) } })
    }
    pub fn len(&self) -> usize { self.frames.len() }
    pub fn is_empty(&self) -> bool { self.frames.is_empty() }
    /// How long it plays, in seconds. The intro's last picture is held while its
    /// sound finishes.
    pub fn seconds(&self) -> f32 { (self.len() as f32 / self.fps).max(self.sound.as_ref().map_or(0.0, |s| (s.samples.len() / s.channels) as f32 / s.rate as f32)) }
    /// Decodes up to frame `n`, returning the picture as RGB, top row first.
    pub fn frame(&mut self, n: usize) -> Res<&[u8]> {
        while self.next <= n && self.next < self.frames.len() {
            let (a, b) = self.frames[self.next];
            self.next += 1;
            match &mut self.video {
                // An empty chunk repeats the last picture.
                _ if a == b => {}
                Codec::Cinepak(c) => c.decode(&self.data[a..b])?,
                // Each stands alone, so any that are late can be left out.
                Codec::Jpeg(..) if self.next <= n && self.frames.get(self.next).is_some_and(|f| f.1 > f.0) => {}
                Codec::Jpeg(t, rgb) => {
                    let p = t.decode(&self.data[a..b])?.filter(|p| (p.w, p.h) == (self.w, self.h) && p.planes.len() == 3).ok_or("film picture has the wrong shape")?;
                    *rgb = p.rgb();
                }
            }
        }
        Ok(match &self.video { Codec::Cinepak(c) => &c.rgb, Codec::Jpeg(_, rgb) => rgb })
    }
}

const STEP: [i32; 89] = [7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767];
const SHIFT: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// Blocks start with a sample and step for each channel, then take turns with
/// eight samples each.
fn ima(d: &[u8], ch: usize, align: usize) -> Vec<i16> {
    let mut out = vec![];
    if align <= 4 * ch { return out; }
    for b in d.chunks(align) {
        if b.len() < 4 * ch { break; }
        let mut st: Vec<(i32, i32)> = (0..ch).map(|c| (i16::from_le_bytes([b[4 * c], b[4 * c + 1]]) as i32, (b[4 * c + 2] as i32).min(88))).collect();
        out.extend(st.iter().map(|s| s.0 as i16));
        for g in b[4 * ch..].chunks_exact(4 * ch) {
            let base = out.len();
            out.resize(base + 8 * ch, 0);
            for (c, s) in st.iter_mut().enumerate() { for k in 0..8 {
                let n = (g[4 * c + k / 2] >> (4 * (k % 2)) & 15) as i32;
                let step = STEP[s.1 as usize];
                let diff = (2 * (n & 7) + 1) * step >> 3;
                s.0 = (s.0 + if n & 8 != 0 { -diff } else { diff }).clamp(-32768, 32767);
                s.1 = (s.1 + SHIFT[(n & 7) as usize]).clamp(0, 88);
                out[base + k * ch + c] = s.0 as i16;
            } }
        }
    }
    out
}

/// Four brightnesses for a 2x2 block, sharing one colour.
type Book = Vec<[[u8; 3]; 4]>;
struct Cinepak { w: usize, h: usize, rgb: Vec<u8>, books: Vec<[Book; 2]> }

fn colour(y: u8, u: i32, v: i32) -> [u8; 3] { let c = |x: i32| (y as i32 + x).clamp(0, 255) as u8; [c(2 * v), c(-u / 2 - v), c(2 * u)] }

/// Hands out flag bits from big-endian words mixed in with the data.
struct Bits { word: u32, left: u32 }
impl Bits { fn next(&mut self, d: &[u8], at: &mut usize) -> Option<bool> { if self.left == 0 { self.word = u32::from_be_bytes(d.get(*at..*at + 4)?.try_into().unwrap()); *at += 4; self.left = 32; } self.left -= 1; Some(self.word >> self.left & 1 == 1) } }

impl Cinepak {
    fn new(w: usize, h: usize) -> Self { Self { w, h, rgb: vec![0; w * h * 3], books: vec![] } }

    fn decode(&mut self, d: &[u8]) -> Res<()> {
        let (flags, strips) = (*d.first().ok_or("empty film picture")?, be16(d, 8)?);
        if strips > 64 { return Err("implausible film picture".into()); }
        let (mut o, mut top) = (10, 0);
        for s in 0..strips {
            let (size, y0, y1) = (be16(d, o + 2)?, be16(d, o + 4)?, be16(d, o + 8)?);
            // A top of 0 means the strip carries on from the last.
            let (y0, y1) = if y0 == 0 { (top, top + y1) } else { (y0, y1) };
            if self.books.len() <= s { self.books.push([vec![[[0; 3]; 4]; 256], vec![[[0; 3]; 4]; 256]]); }
            if s > 0 && flags & 1 == 0 { self.books[s] = self.books[s - 1].clone(); }
            let end = o + size;
            if end > d.len() { return Err("film picture ended early".into()); }
            let mut p = o + 12;
            while p + 4 <= end {
                let (id, n) = (be16(d, p)?, be16(d, p + 2)?);
                let c = d.get(p + 4..(p + n.max(4)).min(end)).ok_or("film picture ended early")?;
                match id >> 8 {
                    0x20..=0x27 => book(&mut self.books[s][id >> 9 & 1], id, c),
                    0x30..=0x32 => self.blocks(s, id, c, y0, y1.min(self.h)).ok_or("film picture ended early")?,
                    _ => {}
                }
                p += n.max(4);
            }
            (o, top) = (o + size.max(12), y1);
        }
        Ok(())
    }

    fn blocks(&mut self, s: usize, id: usize, d: &[u8], y0: usize, y1: usize) -> Option<()> {
        let [four, one] = &self.books[s];
        let (mut bits, mut at) = (Bits { word: 0, left: 0 }, 0);
        for y in (y0..y1).step_by(4) { for x in (0..self.w).step_by(4) {
            if id & 0x100 != 0 && !bits.next(d, &mut at)? { continue; }
            let split = id & 0x200 == 0 && bits.next(d, &mut at)?;
            let v = d.get(at..at + if split { 4 } else { 1 })?;
            at += v.len();
            for py in 0..4 { for px in 0..4 {
                if x + px >= self.w || y + py >= self.h { continue; }
                let c = if split { four[v[py / 2 * 2 + px / 2] as usize][py % 2 * 2 + px % 2] } else { one[v[0] as usize][py / 2 * 2 + px / 2] };
                let to = ((y + py) * self.w + x + px) * 3;
                self.rgb[to..to + 3].copy_from_slice(&c);
            } }
        } }
        Some(())
    }
}

/// A book may stop early, leaving the rest as it was.
fn book(b: &mut Book, id: usize, d: &[u8]) {
    let n = if id & 0x400 != 0 { 4 } else { 6 };
    let (mut bits, mut at) = (Bits { word: 0, left: 0 }, 0);
    for e in b.iter_mut() {
        if id & 0x100 != 0 { match bits.next(d, &mut at) { Some(true) => {} Some(false) => continue, None => return } }
        let Some(v) = d.get(at..at + n) else { return };
        at += n;
        let (u, w) = if n == 6 { (v[4] as i8 as i32, v[5] as i8 as i32) } else { (0, 0) };
        *e = std::array::from_fn(|k| colour(v[k], u, w));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A 4x4 picture: one book entry, then one block that uses it.
    fn picture() -> Vec<u8> {
        let mut d = vec![0, 0, 0, 0, 0, 4, 0, 4, 0, 1];
        let strip = [&[0x22, 0, 0, 10, 10, 20, 30, 40, 0, 0][..], &[0x32, 0, 0, 5, 0]].concat();
        d.extend([0x10, 0, 0, 12 + strip.len() as u8, 0, 0, 0, 0, 0, 4, 0, 4]);
        d.extend(strip);
        d
    }
    fn chunk(id: &[u8], d: &[u8]) -> Vec<u8> { [id, &(d.len() as u32).to_le_bytes(), d, &vec![0; d.len() % 2]].concat() }
    /// Two pictures a tenth of a second apart, the second a repeat, with `sound`.
    fn film(codec: &[u8], tag: u16, bits: u16, sound: &[u8]) -> Vec<u8> {
        let words = |v: &[u32]| v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
        let mut vids = [&b"vidscvid"[..], &words(&[0, 0, 0, 1, 10, 0, 2])].concat();
        vids.resize(56, 0);
        let mut size = words(&[40, 4, 4, 1 | 24 << 16]);
        size.extend(codec);
        let fmt = words(&[tag as u32 | 1 << 16, 8000, 16000, 12 | (bits as u32) << 16]);
        let list = |kind: &[u8], parts: Vec<Vec<u8>>| chunk(b"LIST", &[kind, &parts.concat()].concat());
        let head = list(b"hdrl", vec![list(b"strl", vec![chunk(b"strh", &vids), chunk(b"strf", &size)]), list(b"strl", vec![chunk(b"strh", &[&b"auds"[..], &[0; 52]].concat()), chunk(b"strf", &fmt)])]);
        chunk(b"RIFF", &[&b"AVI "[..], &head, &list(b"movi", vec![chunk(b"00dc", &picture()), chunk(b"01wb", sound), chunk(b"00dc", &[])])].concat())
    }
    #[test]
    fn a_film_opens_and_plays() {
        let mut f = Film::open(film(b"cvid", 1, 16, &[1, 0, 2, 0])).unwrap();
        assert_eq!((f.w, f.h, f.fps, f.len()), (4, 4, 10.0, 2));
        assert_eq!((f.sound.as_ref().unwrap().rate, &f.sound.as_ref().unwrap().samples[..]), (8000, &[1, 2][..]));
        assert!((f.seconds() - 0.2).abs() < 1e-6);
        assert_eq!(f.frame(1).unwrap()[..3], [10; 3]);
        // Sound that outlasts the pictures makes the film longer.
        assert!((Film::open(film(b"CVID", 1, 16, &[0; 8000])).unwrap().seconds() - 0.5).abs() < 1e-6);
        // Unknown sound is left out, but an unknown picture can't be.
        assert!(Film::open(film(b"cvid", 85, 0, &[0; 8])).unwrap().sound.is_none());
        assert!(Film::open(film(b"IV50", 1, 16, &[])).is_err());
    }
    #[test]
    fn damaged_films_fail_politely() {
        let good = film(b"cvid", 0x11, 4, &[0, 1, 5, 0, 0x7F, 0xF7, 0x12, 0x34, 9, 9, 9, 9, 0, 0, 200, 0]);
        assert_eq!(Film::open(good.clone()).unwrap().sound.unwrap().samples.len(), 18);
        for n in 0..good.len() { assert!(Film::open(good[..n].to_vec()).is_err(), "{n}"); }
        for i in 0..good.len() { for v in [0, 1, 0x7F, 0x80, 0xFF] {
            let mut b = good.clone();
            b[i] = v;
            if let Ok(mut f) = Film::open(b) { f.seconds(); let _ = f.frame(f.len()); }
        } }
    }
    #[test]
    fn converted_films_must_hold_jpegs() {
        // Cinepak data that claims to be Motion JPEG opens, but doesn't play.
        assert!(Film::open(film(b"MJPG", 1, 16, &[])).unwrap().frame(0).is_err());
    }
    #[test]
    fn a_picture_of_one_block() {
        let d = picture();
        let mut c = Cinepak::new(4, 4);
        c.decode(&d).unwrap();
        assert_eq!((c.rgb[0], c.rgb[9], c.rgb[36], c.rgb[47]), (10, 20, 30, 40));
        for n in 0..d.len() { assert!(Cinepak::new(4, 4).decode(&d[..n]).is_err(), "{n}"); }
        for i in 0..d.len() { for v in [0, 1, 0x7F, 0xFF] { let mut b = d.clone(); b[i] = v; let _ = Cinepak::new(4, 4).decode(&b); } }
    }
}
