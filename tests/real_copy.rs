//! Checks against a real copy. Skipped unless these point at one:
//! THUNDER_BRIGADE_GAME (installed folder), THUNDER_BRIGADE_SETUP (ZOOM installer),
//! THUNDER_BRIGADE_CD (image of the CD) and THUNDER_BRIGADE_PROGRAM (its TBrigade.exe).
use thunder_brigade::assets::{audio, cach::Archive, film::Film, image, inno, model::Model, planet::Planet, scenario::Scenario, source::Source};
use std::path::Path;

fn game() -> Option<Source> { std::env::var_os("THUNDER_BRIGADE_GAME").map(|p| Source::open(Path::new(&p)).unwrap()) }

#[test]
fn everything_decodes() {
    let Some(s) = game() else { return };
    let files: Vec<String> = s.list().map(|f| f.0.to_string()).collect();
    let of = |ext: &str| files.iter().filter(move |f| f.ends_with(ext)).cloned().collect::<Vec<_>>();
    for f in of(".lcs") { Planet::parse(s.read(&f).unwrap()).unwrap_or_else(|e| panic!("{f}: {e}")); }
    for f in of(".sce") { Scenario::parse(&s.read(&f).unwrap()).unwrap_or_else(|e| panic!("{f}: {e}")); }
    for f in of(".wav") { assert!(audio::wav(&s.read(&f).unwrap()).unwrap_or_else(|e| panic!("{f}: {e}")).samples.len() > 1000); }
    let a = |n: &str| Archive::parse(s.read(n).unwrap()).unwrap();
    let m = a("3dmodels.dat");
    for n in m.names.keys().filter(|n| *n != "Header Block") { Model::parse(&m, n).unwrap_or_else(|e| panic!("{n}: {e}")); }
    let m = a("sound.dat");
    for n in m.names.keys() { audio::effect(m.named(n).unwrap()).unwrap_or_else(|e| panic!("{n}: {e}")); }
    let m = a("wrapper.dat");
    for n in m.names.keys().filter(|n| !n.starts_with("HyperText") && !n.ends_with("Font") && *n != "LaserDot") { image::frames(m.named(n).unwrap()).unwrap_or_else(|e| panic!("{n}: {e}")); }
}

/// All four films must play to the end. The CD's use a codec we don't have, and
/// a copy may have none at all.
#[test]
fn films_decode() {
    let Some(s) = game() else { return };
    for f in s.list().map(|f| f.0).filter(|f| f.ends_with(".avi")) {
        let d = s.read(f).unwrap();
        // Losing the end is noticed, rather than played up to.
        assert!(Film::open(d[..d.len() - 1000].to_vec()).is_err(), "{f}");
        let mut film = match Film::open(d) { Err(e) if e.contains("codec") => continue, r => r.unwrap_or_else(|e| panic!("{f}: {e}")) };
        assert_eq!((film.w, film.h, film.fps), (512, 384, 15.0), "{f}");
        let sound = film.sound.as_ref().unwrap_or_else(|| panic!("{f} is silent"));
        let (pictures, heard) = (film.len() as f32 / film.fps, (sound.samples.len() / sound.channels) as f32 / sound.rate as f32);
        assert!(heard > pictures - 0.1 && heard < pictures + 3.0, "{f}: {pictures}s of pictures, {heard}s of sound");
        // A wrong turn in decoding sound soon drifts to one side.
        let mean = sound.samples.iter().map(|&v| v as f64).sum::<f64>() / sound.samples.len() as f64;
        assert!(mean.abs() < 200.0 && sound.samples.iter().any(|v| v.abs() > 8000), "{f}: {mean}");
        let mut changes = 0;
        let mut last = vec![];
        for i in 0..film.len() {
            let px = film.frame(i).unwrap_or_else(|e| panic!("{f}, picture {i}: {e}"));
            if px != last { changes += 1; last = px.to_vec(); }
        }
        assert!(changes > film.len() / 2, "{f}: only {changes} of {} pictures differ", film.len());
    }
}

#[test]
fn installer_matches_the_installed_folder() {
    let (Some(s), Some(setup)) = (game(), std::env::var_os("THUNDER_BRIGADE_SETUP")) else { return };
    let out = std::env::temp_dir().join(format!("thunder-brigade-setup-{}", std::process::id()));
    let n = inno::unpack(Path::new(&setup), &out, |_| {}).unwrap();
    let t = Source::open(&out).unwrap();
    assert!(n >= 600);
    for (f, _) in s.list().filter(|f| !f.0.ends_with(".exe")) { assert!(t.read(f).is_ok_and(|d| d == s.read(f).unwrap()), "{f}"); }
    std::fs::remove_dir_all(out).unwrap();
}

/// The drawn gauges must cover the original sprites, give or take edge pixels.
#[test]
fn gauges_match_the_original_sprites() {
    let Some(s) = game() else { return };
    let a = Archive::parse(s.read("sprites.dat").unwrap()).unwrap();
    for name in ["rdr_frame", "rdr_center", "rdr_arrow", "rdr_blob", "throttle", "stat_frame", "spd_lids", "nrg_lids", "lock", "missile_lock", "map_frame", "wep1_tag", "wep2_tag", "wep3_tag", "wep4_tag"] { // not the crosshair: ours is moved a pixel, to centre it on the gun line
        for (f, b) in thunder_brigade::assets::ui::sprite(a.named(name).unwrap()).unwrap().iter().enumerate() {
            let Some(g) = thunder_brigade::assets::gauges::draw(name, f, 1) else { continue };
            let at = |b: &thunder_brigade::assets::ui::Bitmap, x: i32, y: i32| { let (x, y) = (x - b.x, y - b.y); if x < 0 || y < 0 || x as usize >= b.w || y as usize >= b.h { 0.0 } else { b.rgba[(y as usize * b.w + x as usize) * 4 + 3] as f32 / 255.0 } };
            // Distance of one pixel is tolerated in either direction.
            let near = |b: &_, x: i32, y: i32| (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))).map(|(i, j)| at(b, x + i, y + j)).fold(0.0, f32::max);
            let (mut area, mut miss) = (0.0, 0.0);
            for y in b.y - 6..b.y + b.h as i32 + 6 { for x in b.x - 6..b.x + b.w as i32 + 6 {
                let (o, n) = (at(b, x, y), at(&g, x, y));
                area += o;
                if o > 0.5 && near(&g, x, y) < 0.3 { miss += 1.0; }
                if n > 0.6 && near(b, x, y) < 0.5 { miss += 1.0; }
            } }
            assert!(miss <= 3.0 + area * 0.03, "{name} {f}: {miss} of {area} pixels are out of place");
        }
    }
}

/// Every mission's logic must be understood, and ten minutes must run cleanly.
#[test]
fn every_mission_runs() {
    use thunder_brigade::{input::Intent, shape::Stock, sim::{DT, Standing, World}, terrain::Terrain};
    let Some(s) = game() else { return };
    let list: Vec<String> = s.list().map(|f| f.0.to_string()).filter(|f| f.ends_with(".sce")).collect();
    // One mission can be picked out, and its progress shown.
    let only = std::env::var("THUNDER_BRIGADE_ONLY").unwrap_or_default();
    let list: Vec<String> = list.into_iter().filter(|f| f.contains(&only)).collect();
    let verbose = std::env::var_os("THUNDER_BRIGADE_VERBOSE").is_some();
    let models = &Archive::parse(s.read("3dmodels.dat").unwrap()).unwrap();
    std::thread::scope(|t| for part in list.chunks(list.len().div_ceil(2)) { let s = &s; t.spawn(move || for f in part {
        let m = Scenario::parse(&s.read(f).unwrap()).unwrap();
        let p = Planet::parse(s.read(&format!("planets/{}.lcs", m.terrain)).unwrap()).unwrap();
        let mut stock = Stock::default();
        for u in std::iter::once(&m.player).chain(&m.units) { stock.add(models, &u.kind, u.team).unwrap(); }
        let mut w = World::new(Terrain::from_planet(&p), m, 2, Standing::default());
        w.shape(|k, t| stock.shape(k, t));
        assert!(w.unsupported().is_empty(), "{f}: {:?}", w.unsupported());
        let (n, now) = (w.units.len(), std::time::Instant::now());
        w.units[0].armour = [1e9; 4];
        for _ in 0..(600.0 / DT) as usize { w.step(&Intent::default()); }
        assert!(w.units.iter().all(|u| u.pos.is_finite()), "{f}");
        if verbose { println!("{f}: {n} units, {} left, {} lost, won {} {:?} at {:.0}s, {:.1}s to run", w.units.len(), w.wrecks.len(), w.accomplished, w.outcome, w.time, now.elapsed().as_secs_f32()); }
    }); });
}

/// The original CD must give the same game as the installed release.
#[test]
fn original_disc_matches_the_installed_folder() {
    use thunder_brigade::assets::cd;
    let (Some(have), Some(img)) = (game(), std::env::var_os("THUNDER_BRIGADE_CD")) else { return };
    let out = std::env::temp_dir().join(format!("thunder-brigade-cd-{}", std::process::id()));
    let disc = Source::open(img.as_ref()).unwrap();
    assert!(cd::is_original(&disc));
    let (files, tracks) = cd::unpack(&disc, &out, |_, _| ()).unwrap();
    let got = Source::open(&out).unwrap();
    let differ: Vec<String> = got.list().filter(|f| !f.0.starts_with("music/")).filter(|f| have.read(f.0).unwrap() != got.read(f.0).unwrap()).map(|f| f.0.to_string()).collect();
    std::fs::remove_dir_all(&out).unwrap();
    assert_eq!((files, tracks), (570, 9));
    // Two editor maps and one art archive were revised between releases.
    assert_eq!(differ, ["planets/flonares.dat", "planets/venetrop.dat", "wrapper.dat"]);
}

/// Some planets ship unpacked as well, which shows what the ground should be.
#[test]
fn ground_matches_the_unpacked_maps() {
    let Some(dir) = std::env::var_os("THUNDER_BRIGADE_GAME") else { return };
    let src = Source::open(dir.as_ref()).unwrap();
    let (mut checked, mut near) = (0, 0);
    for name in ["flonares", "venetrop"] {
        let Ok(d) = src.read(&format!("planets/{name}.dat")) else { continue };
        let Ok(a) = Archive::parse(d) else { continue };
        let Some(table) = a.get(1).filter(|t| t.len() > 12) else { continue };
        let p = Planet::parse(src.read(&format!("planets/{name}.lcs")).unwrap()).unwrap();
        let int = |k: usize| i32::from_le_bytes(table[k * 4..k * 4 + 4].try_into().unwrap());
        let mut k = 3;
        for row in 0..int(2) {
            let (first, n) = (int(k), int(k + 1));
            for i in 0..n {
                let Some(t) = a.get(int(k + 2 + i as usize) as usize).filter(|t| t.len() > 12288) else { continue };
                let (x, y) = (((first + i) * 64 - p.origin.0) as usize, ((int(1) + row) * 64 - p.origin.1) as usize);
                for c in 0..4096 {
                    let (v, at) = (i16::from_le_bytes([t[c * 2], t[c * 2 + 1]]), (y + c / 64) * p.w + x + c % 64);
                    assert_eq!(((v as u8 & 63) ^ 32) * 4, p.shade[at], "{name} cell {at}");
                    // The two decoders sometimes round a height differently.
                    let off = (v >> 6) - p.height[at];
                    assert!(off.abs() <= 1, "{name} cell {at}: {off}");
                    near += (off != 0) as usize;
                }
                checked += 1;
            }
            k += 2 + n as usize;
        }
    }
    println!("{checked} tiles match; {near} heights a step off");
    assert!(near * 50 < checked * 4096);
}

/// What we say must be what the original says, letter for letter. Anything the
/// original has no words for is listed here.
#[test]
fn wording_matches_the_original() {
    // Controllers, widescreen, importing and the like came later.
    const OURS: &[&str] = &[];
    // ZOOM's TBrigade.exe is packed, so this needs the one from the CD.
    let (Some(s), Some(exe)) = (game(), std::env::var_os("THUNDER_BRIGADE_PROGRAM")) else { return };
    let mut theirs = std::fs::read(exe).unwrap();
    theirs.extend(s.read("wrapper.dat").unwrap());
    let known: std::collections::HashSet<&[u8]> = theirs.split(|b| !(32..127).contains(b)).filter(|t| !t.is_empty()).collect();
    let mut missing = vec![];
    for file in ["ai", "bar", "helm", "holo", "hud", "kit", "map", "menu", "options", "pages", "report", "saves", "sim", "training"] {
        let Ok(text) = std::fs::read_to_string(format!("{}/src/{file}.rs", env!("CARGO_MANIFEST_DIR"))) else { continue };
        let code = text.split("#[cfg(test)]").next().unwrap();
        for line in code.lines().map(|l| l.split("//").next().unwrap()) {
            for (i, t) in line.split('"').enumerate().filter(|(i, _)| i % 2 == 1) {
                // Names of pictures, sounds and files have no spaces; formatted text is
                // checked piece by piece.
                let _ = i;
                for piece in t.split(['{', '}']).step_by(2).map(str::trim) {
                    let words = piece.split_whitespace().count() > 1 || (piece.len() > 3 && piece.ends_with([':', '.', '!', '?']));
                    if !words || !piece.contains(|c: char| c.is_ascii_lowercase()) || OURS.contains(&piece) { continue; }
                    if !known.iter().any(|k| k.windows(piece.len()).any(|w| w == piece.as_bytes())) { missing.push(format!("{file}: {piece}")); }
                }
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "not in the original:\n{}", missing.join("\n"));
}
