//! HUD sprites (`sprites.dat`) and fonts (`Wrapper.dat`), packed in an atlas.
use super::{cach::Archive, image, scale};
use std::collections::HashMap;

#[derive(Clone)]
pub struct Bitmap { pub x: i32, pub y: i32, pub w: usize, pub h: usize, pub rgba: Vec<u8> }

fn u16s(d: &[u8], o: usize) -> Result<usize, String> { d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| "sprite data ended early".into()) }
fn u32s(d: &[u8], o: usize) -> Result<usize, String> { Ok(u16s(d, o)? | u16s(d, o + 2)? << 16) }

/// Frames carry their own position on the original 640x480 screen. Pixels run
/// in columns, bottom up: for each, how many to skip, how many follow, then the pixels.
pub fn sprite(d: &[u8]) -> Result<Vec<Bitmap>, String> {
    let pal = d.get(..1024).ok_or("short sprite palette")?;
    let n = u32s(d, 1028)?;
    if n > 256 { return Err("implausible frame count".into()); }
    (0..n).map(|f| {
        let mut o = u32s(d, 1036 + f * 4)?;
        let v: Vec<usize> = (0..6).map(|k| u16s(d, o + k * 2)).collect::<Result<_, _>>()?;
        let (w, h, first, cols) = (v[2], v[3], v[4], v[5]);
        if w > 1024 || h > 1024 || first + cols > w { return Err("bad sprite size".to_string()); }
        let mut rgba = vec![0; w * h * 4];
        o += 12;
        for c in first..first + cols {
            let (skip, len) = (u16s(d, o)?, u16s(d, o + 2)?);
            let run = d.get(o + 4..o + 4 + len).ok_or("sprite data ended early")?;
            if skip + len > h { return Err("sprite column too long".into()); }
            for (r, &p) in run.iter().enumerate() {
                let (to, from) = (((h - 1 - skip - r) * w + c) * 4, p as usize * 4);
                // Colours are stored blue first.
                for k in 0..3 { rgba[to + k] = pal[from + 2 - k]; }
                // Alpha is 0..=32; pure black is the original's see-through colour.
                rgba[to + 3] = if pal[from..from + 3] == [0; 3] { 0 } else { (pal[from + 3] as usize * 8).min(255) as u8 };
            }
            o += 4 + len;
        }
        Ok(Bitmap { x: v[0] as i16 as i32, y: v[1] as i16 as i32, w, h, rgba })
    }).collect()
}

/// One bitmap per character: a coverage strip cut up by a table of offsets.
pub fn font(d: &[u8]) -> Result<Vec<Bitmap>, String> {
    let (w, h) = (u32s(d, 4)?, u32s(d, 8)?);
    if w > 8192 || h > 64 { return Err("implausible font size".into()); }
    let px = d.get(528..528 + w * h).ok_or("short font")?;
    (0..256).map(|c| {
        let (a, b) = (u16s(d, 16 + c * 2)?, if c == 255 { w } else { u16s(d, 18 + c * 2)? });
        if b < a || b > w || a > w { return Err("bad font offsets".into()); }
        let rgba = (0..h).flat_map(|r| px[r * w + a..r * w + b].iter().flat_map(|&v| [255, 255, 255, v])).collect();
        Ok(Bitmap { x: 0, y: 0, w: b - a, h, rgba })
    }).collect()
}

/// The main menu's red glow, drawn at full size with the falloff of the original.
fn laser(s: usize) -> Bitmap {
    let (n, s) = (87 * s, s as f32);
    let rgba = (0..n * n).flat_map(|i| {
        let r = ((i % n) as f32 + 0.5 - n as f32 / 2.0).hypot((i / n) as f32 + 0.5 - n as f32 / 2.0) / s;
        [248, 79, 6, ((-(r / 22.9).powf(3.4)).exp() * 255.0) as u8]
    }).collect();
    Bitmap { x: -45, y: -43, w: n, h: n, rgba }
}

#[derive(Clone, Copy, Default)]
pub struct Frame { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub uv: [f32; 4] }

pub struct Atlas {
    pub size: usize, pub rgba: Vec<u8>, frames: HashMap<String, Vec<Frame>>, pub white: [f32; 2],
    /// Which pixels can be seen, a bit each: all that is needed once `rgba` is gone.
    seen: Vec<u8>,
}

/// For those who can't tell red from green: Okabe and Ito's sky blue for
/// friend, vermilion for foe and yellow for what to steer by or dodge.
pub const APART: [[u8; 3]; 3] = [[86, 180, 233], [213, 94, 0], [240, 228, 66]];

/// The coloured insides alone of one of the map's symbols, white so as to take
/// any colour. Outlines, shadows and the yellow dot of a strike are left out.
fn fill(b: &Bitmap) -> Bitmap {
    let mut b = b.clone();
    for p in b.rgba.chunks_exact_mut(4) {
        let coloured = (p[0] != p[1] || p[1] != p[2]) && p[..3] != [255, 255, 0];
        p.copy_from_slice(&[255, 255, 255, if coloured { p[3] } else { 0 }]);
    }
    b
}

pub const WINDOWS: [&str; 7] = ["GameCloseButton", "GameDoneButton", "GameSBUpArrow", "GameSBDownArrow", "GameSBVerThumb", "TrackBar", "CheckBox"];
/// Pictures drawn at any size as they are, which would gain nothing from tracing.
const TRAILS: [(&str, &str, usize); 4] = [("trail", "RailgunShort", 0), ("trail long", "RailgunLong", 0), ("trail near", "RailgunComplex", 0), ("puff", "RailgunComplex", 1)];

impl Atlas {
    /// `s` is how many screen pixels one original pixel covers, rounded up, and
    /// `large` how much the copies for large letters are enlarged.
    pub fn load(sprites: &Archive, wrapper: &Archive, models: &Archive, s: usize, large: usize) -> Result<Self, String> {
        let mut all = vec![];
        // The trails of shots, which the original keeps as models.
        for (name, model, material) in TRAILS {
            all.push((name.to_string(), super::model::frames(models, model, material)?.into_iter().map(|t| Bitmap { x: 0, y: 0, w: t.w, h: t.h, rgba: t.rgba }).collect()));
        }
        for name in sprites.names.keys().filter(|n| n.as_str() != "Header Block") {
            all.push((name.clone(), sprite(sprites.named(name)?).map_err(|e| format!("{name}: {e}"))?));
        }
        for name in ["SmallHudFont", "BigHudFont", "NumHudFont", "ChatFont", "SmallFont", "MediumFont"] { all.push((name.into(), font(wrapper.named(name)?)?)); }
        for name in ["MapBitmaps", "GameMapZoomIn", "GameMapZoomOut"] { all.push((name.into(), image::frames(wrapper.named(name)?).map_err(|e| format!("{name}: {e}"))?)); }
        // Buttons of the windows that open over a battle.
        for name in wrapper.names.keys().filter(|n| WINDOWS.contains(&n.as_str()) || (n.starts_with("Scenario") || n.ends_with("PageButton")) && n.ends_with("Button")) { all.push((name.clone(), image::frames(wrapper.named(name)?).map_err(|e| format!("{name}: {e}"))?)); }
        // Copies for large letters, and the numbers' boxes that grow with them.
        let big: Vec<_> = all.iter().filter(|a| a.0.ends_with("HudFont") || matches!(a.0.as_str(), "MediumFont" | "SmallFont" | "spd_frame" | "nrg_frame" | "ammo_frame")).map(|(n, v)| (format!("{n}+"), v.iter().map(|b| scale::enlarge(n, 0, b, large.clamp(1, 8))).collect::<Vec<_>>(), large.clamp(1, 8))).collect();
        Self::build(all, s, big)
    }

    /// Interface pictures, with the fonts to go over them.
    pub fn pictures(wrapper: &Archive, names: &[&str], s: usize) -> Result<Self, String> {
        let mut all = vec![];
        for name in names { all.push((name.to_string(), if *name == "LaserDot" { vec![laser(s.clamp(1, 6))] } else { image::frames(wrapper.named(name)?).map_err(|e| format!("{name}: {e}"))? })); }
        for name in ["SmallFont", "BigFont", "MediumFont", "SmallHudFont", "BigHudFont"] { all.push((name.into(), font(wrapper.named(name)?)?)); }
        Self::build(all, s, vec![])
    }

    /// `ready` are enlarged already, each with by how much.
    fn build(all: Vec<(String, Vec<Bitmap>)>, s: usize, ready: Vec<(String, Vec<Bitmap>, usize)>) -> Result<Self, String> {
        let mut all = all;
        // All sides share their shapes: one of each size and kind will do, then
        // the discs behind targets.
        if let Some(m) = all.iter().find(|a| a.0 == "MapBitmaps" && a.1.len() >= 393) { let v = (0..39).chain(390..393).map(|i| fill(&m.1[i])).collect(); all.push(("MapFill".into(), v)); }
        // Explosions are blurry and drawn at any size, so they gain nothing.
        let all: Vec<_> = all.into_iter().map(|(n, v)| {
            let s = if matches!(n.as_str(), "RExplosion" | "building_explosion" | "plasma" | "ground" | "regen" | "trail" | "trail long" | "trail near" | "puff") { 1 } else { s.clamp(1, 6) };
            if n == "LaserDot" { return (n, s, v); }
            let v: Vec<Bitmap> = v.iter().enumerate().map(|(i, b)| scale::enlarge(&n, i, b, s)).collect();
            (n, s, v)
        }).chain(ready.into_iter().map(|(n, v, s)| (n, s, v))).collect();
        [2048, 4096, 8192].into_iter().find_map(|size| Self::pack(&all, size)).ok_or_else(|| "interface art doesn't fit the atlas".into())
    }

    fn pack(all: &[(String, usize, Vec<Bitmap>)], size: usize) -> Option<Self> {
        let mut order: Vec<(usize, usize)> = all.iter().enumerate().flat_map(|(i, a)| (0..a.2.len()).map(move |k| (i, k))).collect();
        order.sort_by_key(|&(i, k)| std::cmp::Reverse(all[i].2[k].h));
        let mut rgba = vec![0; size * size * 4];
        rgba[..4].fill(255);
        let mut frames: Vec<Vec<Frame>> = all.iter().map(|a| vec![Frame::default(); a.2.len()]).collect();
        let (mut x, mut y, mut row) = (4, 0, 0);
        for (i, k) in order {
            let (b, z) = (&all[i].2[k], all[i].1 as f32);
            if b.w == 0 || b.h == 0 { continue; }
            if x + b.w + 2 > size { x = 0; y += row + 2; row = 0; }
            if y + b.h > size || b.w > size { return None; }
            for r in 0..b.h { let to = ((y + r) * size + x) * 4; rgba[to..to + b.w * 4].copy_from_slice(&b.rgba[r * b.w * 4..][..b.w * 4]); }
            let s = size as f32;
            frames[i][k] = Frame { x: b.x as f32, y: b.y as f32, w: b.w as f32 / z, h: b.h as f32 / z, uv: [x as f32 / s, y as f32 / s, (x + b.w) as f32 / s, (y + b.h) as f32 / s] };
            x += b.w + 2;
            row = row.max(b.h);
        }
        let seen = rgba.chunks(32).map(|c| c.chunks(4).enumerate().fold(0, |m, (i, p)| m | ((p[3] > 127) as u8) << i)).collect();
        Some(Self { size, rgba, seen, white: [0.5 / size as f32; 2], frames: all.iter().map(|a| a.0.clone()).zip(frames).collect() })
    }

    /// A large copy, named with a "+", falls back to the plain one.
    pub fn frames(&self, name: &str) -> &[Frame] { self.frames.get(name).or_else(|| self.frames.get(name.strip_suffix('+')?)).map_or(&[], |f| f) }
    pub fn width(&self, font: &str, text: &str) -> f32 { let f = self.frames(font); text.chars().filter_map(|c| f.get(c as usize)).map(|g| g.w).sum() }
    /// Sizes without pictures, for trying out layouts.
    pub fn blank(frames: Vec<(String, Vec<Frame>)>) -> Self { Self { size: 1, rgba: vec![255; 4], seen: vec![1], white: [0.5; 2], frames: frames.into_iter().collect() } }
    /// The pixels, to hand to the graphics card; they aren't kept.
    pub fn take_pixels(&mut self) -> Vec<u8> { std::mem::take(&mut self.rgba) }
    /// Whether a frame has something to see at a point inside it.
    pub fn solid(&self, f: &Frame, p: glam::Vec2) -> bool {
        let at = |k: usize, d: f32| ((f.uv[k] + (f.uv[k + 2] - f.uv[k]) * d) * self.size as f32) as usize;
        let i = at(1, p.y / f.h) * self.size + at(0, p.x / f.w);
        self.seen.get(i / 8).is_some_and(|m| m & 1 << (i % 8) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What each of the three kinds of colour blindness sees (Machado and others, 2009), in Lab.
    fn seen_as(c: [u8; 3]) -> [[f32; 3]; 3] {
        let l = c.map(|v| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
        [[[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
         [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
         [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]]].map(|m: [[f32; 3]; 3]| {
            let c = m.map(|r| (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).clamp(0.0, 1.0));
            let [x, y, z] = [([0.4124, 0.3576, 0.1805], 0.95047), ([0.2126, 0.7152, 0.0722], 1.0), ([0.0193, 0.1192, 0.9505], 1.08883)].map(|(r, white): ([f32; 3], f32)| {
                let t = (r[0] * c[0] + r[1] * c[1] + r[2] * c[2]) / white;
                if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 }
            });
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        })
    }
    #[test]
    fn colours_apart_stay_apart() {
        // Friend, foe, what to steer by, and the white of the target.
        let all = [APART[0], APART[1], APART[2], [255; 3]].map(seen_as);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                for (a, b) in a.iter().zip(b) {
                    let far = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
                    assert!(far > 20.0 && (a[0] - b[0]).abs() > 9.0, "{far} {a:?} {b:?}");
                }
            }
        }
    }
    #[test]
    fn what_can_be_seen_is_known_without_the_pixels() {
        let b = Bitmap { x: 0, y: 0, w: 2, h: 1, rgba: vec![0, 0, 0, 255, 0, 0, 0, 0] };
        let mut a = Atlas::pack(&[("a".into(), 1, vec![b])], 16).unwrap();
        assert_eq!(a.take_pixels().len(), 16 * 16 * 4);
        let f = a.frames("a")[0];
        assert!(a.solid(&f, glam::vec2(0.5, 0.5)) && !a.solid(&f, glam::vec2(1.5, 0.5)));
    }
    #[test]
    fn sprite_columns_are_transposed() {
        let mut d = vec![0u8; 1024];
        d[4..8].copy_from_slice(&[10, 20, 30, 32]);
        for v in [0u32, 1, 0, 1040] { d.extend(v.to_le_bytes()); }
        for v in [5i16, -6, 2, 3, 0, 2] { d.extend(v.to_le_bytes()); }
        d.extend([0, 0, 1, 0, 1]); // column 0: one pixel at the bottom
        d.extend([1, 0, 2, 0, 1, 1]); // column 1: two, one up
        let s = sprite(&d).unwrap();
        assert_eq!((s[0].x, s[0].y, s[0].w, s[0].h), (5, -6, 2, 3));
        let alpha: Vec<u8> = s[0].rgba.chunks(4).map(|p| p[3]).collect();
        assert_eq!(alpha, [0, 255, 0, 255, 255, 0]);
        assert!(sprite(&d[..d.len() - 1]).is_err());
    }
}
