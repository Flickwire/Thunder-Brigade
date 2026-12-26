//! Checks against a real copy. Skipped unless these point at one:
//! THUNDER_BRIGADE_GAME (installed folder), THUNDER_BRIGADE_SETUP (ZOOM installer),
//! THUNDER_BRIGADE_CD (image of the CD) and THUNDER_BRIGADE_PROGRAM (its TBrigade.exe).
use thunder_brigade::{
    assets::{audio, cach::Archive, draft::{Draft, What}, film::Film, image, inno, model::Model, planet::Planet, scenario::Scenario, source::Source},
    input::Intent, shape::Stock, sim::{Class, DT, Event, Outcome, Standing, World, forward, right}, terrain::Terrain, training::{self, Training},
};
use glam::{Vec2, vec2};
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

/// The editor's drafts keep every byte, and show what the game reads, before and
/// after an edit of each kind.
#[test]
fn drafts_keep_and_agree() {
    let Some(s) = game() else { return };
    let agrees = |d: &Draft, f: &str| {
        let (sc, t) = (Scenario::parse(&d.bytes()).unwrap(), d.things());
        assert_eq!(t.len(), sc.units.len() + 1, "{f}");
        assert_eq!((t[0].at, t[0].team, &t[0].kind), (sc.player.pos, sc.player.team, &sc.player.kind), "{f}");
        for (t, u) in t[1..].iter().zip(&sc.units) {
            let at = u.base.as_ref().filter(|_| u.pos == Vec2::ZERO).map_or(u.pos, |b| sc.units.iter().find(|x| x.building && &x.name == b).map_or(Vec2::ZERO, |x| x.pos));
            assert_eq!((t.what == What::Wingman, t.what == What::Building, &t.kind, t.team, t.at, t.dir, t.target), (u.wingman, u.building, &u.kind, u.team, at, u.dir, u.target), "{f}: {}", u.name);
        }
    };
    let files: Vec<String> = s.list().map(|f| f.0.to_string()).filter(|f| f.ends_with(".sce") || f.ends_with(".sct")).collect();
    assert!(files.len() >= 62);
    for f in &files {
        let data = s.read(f).unwrap();
        let mut d = Draft::parse(&data).unwrap_or_else(|e| panic!("{f}: {e}"));
        assert!(d.bytes() == data, "{f}");
        agrees(&d, f);
        let first = |d: &Draft, what| d.things().into_iter().find(|t| t.what == what);
        for what in [What::Pilot, What::Wingman, What::Tank, What::Building] {
            let Some(t) = first(&d, what) else { continue };
            d.shift(t.key, t.at + vec2(512.0, -256.0));
            d.turn(t.key, 123.0);
            d.mark(t.key, !t.target);
            agrees(&d, f);
            if what != What::Pilot { assert!(d.remove(t.key), "{f}"); agrees(&d, f); }
        }
        d.add("TTurret", 2, Vec2::ZERO);
        d.add("Jeep", 1, Vec2::ONE);
        d.add_wingman("UTB", Vec2::ONE);
        d.set_pilot(1, "MTB");
        let mut r = d.rules();
        r.regen_tanks = !r.regen_tanks;
        r.description.push_str(" More.");
        d.set_rules(&r);
        assert_eq!(d.rules(), r, "{f}");
        agrees(&d, f);
    }
}

/// All four films must play to the end. The CD's own use a codec we don't have,
/// until they are converted, and a copy may have none at all.
#[test]
fn films_decode() {
    let Some(s) = game() else { return };
    for f in s.list().map(|f| f.0).filter(|f| f.ends_with(".avi")) {
        let d = s.read(&f).unwrap();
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
    let n = inno::unpack(Path::new(&setup), &out, |_| Ok(())).unwrap();
    let t = Source::open(&out).unwrap();
    assert!(n >= 600);
    for (f, _) in s.list().filter(|f| !f.0.ends_with(".exe")) { assert!(t.read(&f).is_ok_and(|d| d == s.read(&f).unwrap()), "{f}"); }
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
    let (files, tracks) = cd::unpack(&disc, None, &out, |_, _| Ok(())).unwrap();
    let got = Source::open(&out).unwrap();
    let differ: Vec<String> = got.list().filter(|f| !f.0.starts_with("music/")).filter(|f| have.read(&f.0).unwrap() != got.read(&f.0).unwrap()).map(|f| f.0.to_string()).collect();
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
    const OURS: &[&str] = &[
        // Settings, and the lists of controls for the newer key layout and controllers.
        "Accessibility", "Distinct Colors", "Large Text", "Captions", "Mouse Options", "Invert:", "Voice:", "Arrow keys or mouse", "Left button", "Right button", "Space / Ctrl", "Strafe up / down",
        "Left stick", "Right stick", "Left stick click", "Right stick click", "Thrust and strafe",
        // The same for lessons, beside the original's text.
        "Turn: right stick", "left stick back", "left stick", "ENTER: D-pad right",
        // Changing the controls.
        "Strafe left", "Strafe right", "Strafe up", "Strafe down", "Turn keys strafe", "Turn left", "Turn right", "Nose up", "Nose down", "Nose up / down", "Mouse on / off", "Previous weapon", "Next weapon",
        "Middle button", "Button 4", "Button 5", "Wheel up", "Wheel down", "Press a key or mouse button", "Press a controller button", "Taken from", "Reset these controls?", "A: Change    Y: Clear", "Enter: Change    Delete: Clear",
        // What SDL calls some keys.
        "Left Ctrl", "Left Alt", "Left Shift",
        // The original has these, but puts them together or draws them in a picture.
        "Press ENTER to continue", "Press ENTER to finish", "fly to",
        // Only printed in a terminal.
        "Your campaign record (", ") can't be read:", "Invalid training script file training.ini",
        // Recordings.
        "Record Battles", "Save Recording", "Next Tank", "Previous Tank", "Free Camera", "Slower / Faster", "Previous / next tank", "Move the free camera", "Free camera up / down", "Move faster", "Flying keys", "Left / Right", "B / N", ", / .", "This recording plays differently in this version.",
        // Files.
        "instant action", "scenario templates/", "campaign scenarios/", "single player", "single player scenarios/instant action", "single player scenarios/venetrop domination",
    ];
    // ZOOM's TBrigade.exe is packed, so this needs the one from the CD.
    let (Some(s), Some(exe)) = (game(), std::env::var_os("THUNDER_BRIGADE_PROGRAM")) else { return };
    let mut theirs = std::fs::read(exe).unwrap();
    theirs.extend(s.read("wrapper.dat").unwrap());
    let known: std::collections::HashSet<&[u8]> = theirs.split(|b| !(32..127).contains(b)).filter(|t| !t.is_empty()).collect();
    let mut missing = vec![];
    for file in ["editor/mod", "editor/menus", "editor/plan", "editor/pad", "editor/windows", "ai", "bar", "binds", "helm", "holo", "hud", "kit", "map", "menu", "options", "pages", "report", "saves", "sim", "training"] {
        let Ok(text) = std::fs::read_to_string(format!("{}/src/{file}.rs", env!("CARGO_MANIFEST_DIR"))) else { continue };
        let code = text.split("#[cfg(test)]").next().unwrap();
        for line in code.lines().map(|l| l.split("//").next().unwrap()) {
            for (i, t) in line.replace("\\\"", "\u{1}").split('"').enumerate().filter(|(i, _)| i % 2 == 1) {
                // Names of pictures, sounds and files have no spaces; formatted text is
                // checked piece by piece.
                let _ = i;
                for piece in t.split(['{', '}']).step_by(2).flat_map(|p| p.split("\\t")).flat_map(|p| p.split("\\r")).flat_map(|p| p.split('\u{1}')).flat_map(|p| p.split("\\n")).map(str::trim) {
                    // Programs for the graphics card.
                    if piece.contains("vec4 o;") || piece.starts_with("out vec2") { continue; }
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

/// Flies the whole training mission the way its lessons ask.
#[test]
fn training_can_be_finished() {
    let Some(s) = game() else { return };
    let mission = Scenario::parse(&s.read("training.sce").unwrap()).unwrap();
    let planet = Planet::parse(s.read(&format!("planets/{}.lcs", mission.terrain)).unwrap()).unwrap();
    let steps = training::parse(&s.read("training.ini").unwrap()).unwrap();
    let (models, mut stock) = (Archive::parse(s.read("3dmodels.dat").unwrap()).unwrap(), Stock::default());
    for u in std::iter::once(&mission.player).chain(&mission.units) { stock.add(&models, &u.kind, u.team).unwrap(); }
    let mut w = World::new(Terrain::from_planet(&planet), mission, 2, Standing::default());
    w.shape(|k, t| stock.shape(k, t));
    let mut t = Training::new(steps, &mut w);
    assert!(s.read("voiceover/ingameexercisecompleted.wav").is_ok());
    let rest = Intent::default();
    // Holds an input until an exercise is done, and gives the seconds it took.
    fn until(w: &mut World, t: &mut Training, limit: f32, mut fly: impl FnMut(&World) -> Intent) -> f32 {
        let from = w.time;
        while w.time - from < limit {
            let i = fly(w);
            let mut ev = w.step(&i);
            t.tick(w, &i, &mut ev);
            if ev.iter().any(|e| matches!(e, Event::Message(m, _) if m == "Exercise completed!")) { return w.time - from; }
        }
        panic!("not done after {limit} seconds, with {:?} destroyed", w.wrecks.iter().map(|u| &u.name).collect::<Vec<_>>());
    }
    fn head(w: &World, to: glam::Vec3, near: f32) -> Intent {
        let p = w.player();
        let d = to - p.centre();
        let turn = d.dot(right(p.yaw)).atan2(d.dot(forward(p.yaw, 0.0)));
        let nose = (d.y / d.length()).asin() - p.aim();
        // Rises until no hill is in the way of a shot.
        let blocked = (1..20).any(|k| { let q = p.centre() + d * (k as f32 / 20.0); q.y < w.terrain.height(q.x, q.z) + 2.0 });
        Intent { drive: vec2(0.0, if turn.abs() > 0.5 { 0.0 } else if d.length() > near { 1.0 } else { -p.vel.length() / 40.0 }).clamp_length_max(1.0), aim_rate: vec2(turn * 3.0, nose * 3.0).clamp(-Vec2::ONE, Vec2::ONE), lift: blocked as i32 as f32, fire: !blocked && turn.abs() < 0.03 && nose.abs() < 0.03 && d.length() < near * 1.3, ..Default::default() }
    }
    // Two pages to read, with everything locked.
    for _ in 0..2 {
        let at = w.player().pos;
        for _ in 0..240 { let i = Intent { drive: Vec2::Y, fire: true, ..rest }; w.step(&i); t.tick(&mut w, &i, &mut vec![]); }
        assert!(w.player().pos.distance(at) < 1.0 && w.shots.is_empty() && !w.rules.radar && !w.rules.map && !w.rules.outside);
        t.enter(&mut w, &mut vec![]);
    }
    let goal = w.waypoint.unwrap();
    assert_eq!(w.unit(w.rules.checkpoint.unwrap()).unwrap().kind, "UTurret");
    println!("checkpoint: {:.0} s", until(&mut w, &mut t, 60.0, |w| { assert!(w.target.is_none()); head(w, goal, 100.0) }));
    assert!(w.rules.radar && w.waypoint.is_none() && !w.active_sensors && w.shots.is_empty());
    w.active_sensors = true;
    until(&mut w, &mut t, 0.1, |_| rest);
    // Two weapons, so one step on is missiles and another the rail gun again.
    let mut n = 0;
    until(&mut w, &mut t, 2.0, |_| { n += 1; Intent { weapon_step: (n % 60 == 0) as i32, ..rest } });
    assert!(w.rules.firing && w.player().slot == 0);
    let ammo = w.player().ammo;
    for class in [Class::Vehicle, Class::Building] {
        let foe = w.units.iter().filter(|u| u.team != 0 && u.class == class).min_by(|a, b| a.pos.distance(w.player().pos).total_cmp(&b.pos.distance(w.player().pos))).unwrap();
        let (id, spot) = (foe.id, foe.centre());
        let slot = (class == Class::Building) as i32;
        let fight = |w: &World| Intent { weapon_step: slot - w.player().slot as i32, ..head(w, w.unit(id).map_or(spot, |u| u.centre()), 200.0) };
        if class == Class::Building { println!("building: {:.0} s", until(&mut w, &mut t, 240.0, fight)); break; }
        let from = w.time;
        while w.unit(id).is_some() { let i = fight(&w); assert!(w.time - from < 240.0, "the tank is still there"); w.step(&i); t.tick(&mut w, &i, &mut vec![]); }
        println!("tank: {:.0} s", w.time - from);
    }
    assert_eq!(w.player().ammo, ammo);
    let time = until(&mut w, &mut t, 4.0, |_| Intent { drive: -Vec2::Y, ..rest });
    assert!((time - 3.1).abs() < 0.02, "{time}");
    let time = until(&mut w, &mut t, 5.0, |_| Intent { lift: 1.0, ..rest });
    assert!((time - 4.1).abs() < 0.02, "{time}");
    for _ in 0..2 { assert!(!w.rules.map); t.enter(&mut w, &mut vec![]); }
    assert!(w.rules.map && !w.rules.outside);
    for open in [false, true] { t.map(open); w.step(&rest); t.tick(&mut w, &rest, &mut vec![]); }
    t.map(false);
    until(&mut w, &mut t, 0.1, |_| rest);
    assert!(!t.over && !w.accomplished);
    t.enter(&mut w, &mut vec![]);
    assert!(t.over && w.outcome == Outcome::Playing);
}

/// A recording has to play out as the battle did, in any mission.
#[test]
fn every_recording_plays_the_same() {
    use thunder_brigade::{input::Intent, sim::{Command, Doing, Order, tape::{Entry, entries}}};
    let Some(s) = game() else { return };
    let only = std::env::var("THUNDER_BRIGADE_ONLY").unwrap_or_default();
    let list: Vec<String> = s.list().map(|f| f.0.to_string()).filter(|f| f.ends_with(".sce") && !f.starts_with("training") && f.contains(&only)).collect();
    let models = &Archive::parse(s.read("3dmodels.dat").unwrap()).unwrap();
    std::thread::scope(|t| for part in list.chunks(list.len().div_ceil(2).max(1)) { let s = &s; t.spawn(move || for f in part {
        let m = Scenario::parse(&s.read(f).unwrap()).unwrap();
        let p = Planet::parse(s.read(&format!("planets/{}.lcs", m.terrain)).unwrap()).unwrap();
        let mut stock = Stock::default();
        for u in std::iter::once(&m.player).chain(&m.units) { stock.add(models, &u.kind, u.team).unwrap(); }
        let mut a = World::new(Terrain::from_planet(&p), m.clone(), 2, Standing::default());
        a.shape(|k, t| stock.shape(k, t));
        a.scout();
        // From a little way in, as a battle that was saved.
        for _ in 0..777 { a.step(&Intent::default()); }
        let start = a.record().unwrap();
        a.units[0].armour = [1e9; 4];
        let mate = a.units.iter().find(|u| u.wingman).map(|u| u.id);
        let foe = a.units.iter().find(|u| u.team != a.units[0].team).map(|u| u.id);
        for n in 0..(90.0 / DT) as u32 {
            let k = n as f32 * 0.01;
            a.step(&Intent { drive: glam::vec2(k.sin() * 0.3, 1.0), aim_rate: glam::vec2((k * 0.3).sin(), (k * 0.7).cos() * 0.2), aim_delta: glam::vec2((n % 7) as f32 * 1e-4, 0.0), fire: n % 300 < 200, weapon_step: (n % 500 == 0) as i32, next_target: n % 700 == 0, ..Default::default() });
            match n { 1000 => { a.does(Doing::Wing(Command::CoverMe)); } 2000 => { a.does(Doing::Sensors); } 3000 => if let (Some(i), Some(t)) = (mate, foe) { a.does(Doing::Send(i, Order::Attack(t))); }, 4001 => { a.does(Doing::Save); } 5000 => if let Some(i) = mate { a.does(Doing::Recall(i)); }, _ => {} }
        }
        let tape = a.tape.as_ref().unwrap().track().take();
        let mut b: World = serde_json::from_slice(&start).unwrap();
        b.resume(Terrain::from_planet(&p), m);
        b.units[0].armour = [1e9; 4];
        let mut checks = 0;
        for e in entries(&tape) { match e { Entry::Step(i) => { b.step(&i); } Entry::Does(d) => { b.does(d); } Entry::Check(n) => { assert_eq!(n, b.print(), "{f}: differs at {:.0}s", b.time); checks += 1; } } }
        assert_eq!((a.print(), a.time.to_bits()), (b.print(), b.time.to_bits()), "{f}");
        if std::env::var_os("THUNDER_BRIGADE_VERBOSE").is_some() { println!("{f}: start {} KB, tape {} KB, {checks} checks, {:.0}s", start.len() / 1024, tape.len() / 1024, b.time); }
    }); });
}
