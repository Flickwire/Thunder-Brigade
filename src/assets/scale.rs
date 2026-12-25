//! Enlarges low-resolution art for high-resolution screens.
//!
//! Lettering, labels and icons keep their pixel look, scaled up sharp. Round
//! and slanted gauge parts, where stair-steps only distract, are drawn from
//! their underlying geometry (see `gauges`). Photographic art is resampled.
use super::{gauges, ui::Bitmap};

/// Catmull-Rom enlargement of premultiplied channels.
fn cubic(px: &[u8], w: usize, h: usize, s: usize) -> Vec<f32> {
    let k = |t: f32| { let (t2, t3) = (t * t, t * t * t); [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2] };
    let src: Vec<f32> = px.chunks_exact(4).flat_map(|p| { let a = p[3] as f32 / 255.0; [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32] }).collect();
    let taps = |o: usize, n: usize| { let c = (o as f32 + 0.5) / s as f32 - 0.5; let f = c.floor(); (std::array::from_fn::<usize, 4, _>(|i| (f as i32 - 1 + i as i32).clamp(0, n as i32 - 1) as usize), k(c - f)) };
    let mut mid = vec![0.0; w * s * h * 4];
    for x in 0..w * s { let (i, c) = taps(x, w); for y in 0..h { for ch in 0..4 { mid[(y * w * s + x) * 4 + ch] = (0..4).map(|t| src[(y * w + i[t]) * 4 + ch] * c[t]).sum(); } } }
    let mut out = vec![0.0; w * s * h * s * 4];
    let row = w * s * 4;
    for y in 0..h * s { let (i, c) = taps(y, h); for x in 0..row { out[y * row + x] = (0..4).map(|t| mid[i[t] * row + x] * c[t]).sum(); } }
    out
}

/// `s` times larger. `x` and `y` stay in source units.
pub fn enlarge(name: &str, frame: usize, b: &Bitmap, s: usize) -> Bitmap {
    let (w, h, s) = (b.w, b.h, s.max(1));
    if let Some(g) = gauges::draw(name, frame, s) { return g; }
    let photo = matches!(name, "RExplosion" | "building_explosion" | "plasma" | "ground" | "regen" | "HoloScreen" | "HoloAnim" | "RankBadge" | "Medals")
        || ["Bkgr", "Background", "BackgroundImage", "Back"].iter().any(|e| name.ends_with(e)) || name.contains("RankCap") || name.starts_with("GameMapZoom");
    let rgba = if s == 1 || w * h == 0 { b.rgba.clone() } else if photo {
        cubic(&b.rgba, w, h, s).chunks_exact(4).flat_map(|p| {
            let a = (p[3] / 255.0).clamp(0.0, 1.0);
            let c = |k: usize| if a > 0.004 { (p[k] / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
            [c(0), c(1), c(2), (a * 255.0).round() as u8]
        }).collect()
    } else {
        (0..h * s).flat_map(|y| (0..w * s).flat_map(move |x| { let i = (y / s * w + x / s) * 4; &b.rgba[i..i + 4] })).copied().collect()
    };
    Bitmap { x: b.x, y: b.y, w: w * s, h: h * s, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_art_is_copied_exactly() {
        let b = Bitmap { x: 3, y: 4, w: 2, h: 1, rgba: vec![1, 2, 3, 255, 9, 8, 7, 100] };
        let e = enlarge("MapBitmaps", 0, &b, 3);
        assert_eq!((e.x, e.w, e.h), (3, 6, 3));
        for (i, p) in e.rgba.chunks(4).enumerate() { assert_eq!(p, if i % 6 < 3 { &b.rgba[..4] } else { &b.rgba[4..] }); }
    }
    #[test]
    fn photos_keep_flat_areas_flat() {
        let b = Bitmap { x: 0, y: 0, w: 4, h: 4, rgba: [80, 90, 100, 255].repeat(16) };
        assert!(enlarge("KeldaPlanetBkgr", 0, &b, 4).rgba.chunks(4).all(|p| p == [80, 90, 100, 255]));
    }
}
