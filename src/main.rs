mod hud;
mod map;
mod menu;
mod mixer;
mod render;

use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3, vec4};
use thunder_brigade::{
    assets::{cach::Archive, cd, inno, jpeg::Tables, model::{self, Model, Pose}, planet::{self, Planet}, scenario::{Page, Scenario}, source::Source, survey, ui::Atlas},
    input::{Intent, PadState, read_pad, steam_handle},
    sim::{BlastKind, PLASMA, Class, Command, DT, Event, Outcome, MISSILE, RAIL, Score, Standing, WEAPONS, World, forward, right},
    terrain::{CELL, Terrain},
};
use menu::{Career, Choice, Kind, Start};
use mixer::Audio;
use render::{Batch, Camera, Layers, Renderer, Scene, look, perspective};
use sdl3::{event::{Event as Sdl, WindowEvent}, gamepad::Gamepad, keyboard::{Keycode, Scancode}, mouse::MouseButton, video::{GLContext, Window}};
use std::{fs, path::PathBuf, time::Instant};

const HELP: &str = "thunder-brigade: a native engine that plays from your own copy of the game

  thunder-brigade import <file or folder>         set up your copy: the ZOOM installer, an
                                             image of the original CD, or an installed folder
  thunder-brigade missions                        list the missions in it
  thunder-brigade [--window]                      open the main menu
  thunder-brigade play <mission> [--window]       go straight to a mission
                  [--difficulty 0-4]         0 easiest, 2 normal, 4 hardest
  thunder-brigade survey                          show which files are understood

Developer options for play: --shot <file.ppm> --frames <n> --auto --chase --map <zoom> --point <x,y>
  --clip <frames.ppm> --clip-sound <sound.f32>";

type Res<T> = Result<T, String>;

fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")).join("thunder-brigade/source")
}

fn open_copy() -> Res<Source> {
    let p = fs::read_to_string(config()).map_err(|_| "No game copy set yet. Run: thunder-brigade import <installer, CD image or folder>")?;
    Source::open(p.trim_end_matches('\n').as_ref()).map_err(|e| format!("Can't open your copy at {}: {e}", p.trim()))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("import") => import(args.get(1)),
        Some("missions") => open_copy().map(|s| for m in missions(&s) { println!("{m}") }),
        Some("survey") => open_copy().map(|s| print!("{}", survey::report(&survey::run(&s)))),
        Some("play") => play(&args[1..]),
        None => play(&[]),
        Some(a) if a == "--window" => play(&args),
        _ => { println!("{HELP}"); Ok(()) }
    };
    if let Err(e) = r { eprintln!("{e}"); std::process::exit(1); }
}

fn import(p: Option<&String>) -> Res<()> {
    let mut p = fs::canonicalize(p.ok_or("Give the installer, folder or disc image to import")?).map_err(|e| e.to_string())?;
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")) { p = cue(&p)?; }
    if inno::is_installer(&p) || Source::open(&p).is_ok_and(|s| cd::is_original(&s)) { p = unpack(&p)?; }
    let s = Source::open(&p).map_err(|e| e.to_string())?;
    let planets = s.list().filter(|f| f.0.ends_with(".lcs")).count();
    if planets == 0 { return Err("No planets found there. Install the game first, then import the installed folder.".into()); }
    let c = config();
    fs::create_dir_all(c.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&c, format!("{}\n", p.to_str().ok_or("path is not valid UTF-8")?)).map_err(|e| e.to_string())?;
    println!("Ready: {planets} planets, {} missions.", missions(&s).len());
    Ok(())
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("thunder-brigade")
}

/// The image that a cue sheet describes.
fn cue(p: &std::path::Path) -> Res<PathBuf> {
    let t = fs::read(p).map_err(|e| e.to_string())?;
    let t = String::from_utf8_lossy(&t);
    let name = t.lines().find_map(|l| l.trim().strip_prefix("FILE")?.split('"').nth(1)).ok_or("this cue sheet doesn't name an image")?;
    Ok(p.with_file_name(std::path::Path::new(name).file_name().ok_or("this cue sheet doesn't name an image")?))
}

/// Unpacks an installer or CD into the user's data folder. The old copy is only
/// replaced once the new one is complete.
fn unpack(installer: &std::path::Path) -> Res<PathBuf> {
    let base = data_dir();
    let (new, done) = (base.join("game.part"), base.join("game"));
    let text = |e: std::io::Error| e.to_string();
    if new.exists() { fs::remove_dir_all(&new).map_err(text)?; }
    fs::create_dir_all(&new).map_err(text)?;
    let mut shown = (String::new(), 0);
    let mut show = |what: &str, f: f32| { let n = (what.to_string(), (f * 100.0) as u32); if n != shown { eprint!("{}\r{what} {}%", if n.0 != shown.0 && !shown.0.is_empty() { "\n" } else { "" }, n.1); shown = n; } };
    let r = if inno::is_installer(installer) { inno::unpack(installer, &new, |f| show("Unpacking", f)).map(|_| None) }
        else { Source::open(installer).map_err(text).and_then(|s| cd::unpack(&s, &new, &mut show)).map(|n| Some(n.1)) };
    eprintln!();
    match r {
        Err(e) => { let _ = fs::remove_dir_all(&new); return Err(e); }
        Ok(Some(0)) => println!("No music found: it's in the CD's audio tracks, so it needs a raw image (.bin or .img) of the whole disc."),
        _ => {}
    }
    if done.exists() { fs::remove_dir_all(&done).map_err(text)?; }
    fs::rename(&new, &done).map_err(text)?;
    Ok(done)
}

fn missions(s: &Source) -> Vec<String> { s.list().filter(|f| f.0.ends_with(".sce") && !f.0.starts_with("multi")).map(|f| f.0.trim_end_matches(".sce").to_string()).collect() }

/// Archive models that make up a mission object, with where each goes: game
/// units east and north of the middle, and a half turn for some. The offsets
/// come from matching up the edges that sections share.
fn parts(kind: &str, team: u8, wreck: bool) -> Vec<(String, f32, f32, bool)> {
    // Towers, bunkers and launchers are always of their owner's design.
    let own = ["U", "M", "T"][team as usize % 3];
    let base = match kind.get(1..).unwrap_or("") { k @ ("Sensor" | "Turret" | "Launcher") => format!("{own}{k}"), _ => kind.into() };
    let set: &[(&str, f32, f32, bool)] = match base.as_str() {
        "MCommand" => &[("MCC", 0., 0., false)], "UCommand" => &[("UCC", 0., 0., false)], "TCommand" => &[("TCC", 0., 0., false)],
        "USpaceship" => &[("USpaceship-1", -1500., 1124., false), ("USpaceship-2", -1500., -1124., false), ("USpaceship-3", 1500., 1124., false), ("USpaceship-4", 1500., -1124., false)],
        "MSpaceship" => &[("MSpaceship-1", 0., 0., false), ("MSpaceship-2", 0., 0., false), ("MSpaceship-3", 0., -7540., false), ("MSpaceship-4", 0., 6500., false), ("MSpaceship-5", 0., 0., false)],
        "TSpaceship" => &[("TSpaceship-1", 0., 0., false), ("TSpaceship-2", 0., 0., false), ("TSpaceship-3", 0., 3752., false), ("TSpaceship-4", 0., -3300., false)],
        "UDepot" => &[("UDepot-1", -2848., 600., false), ("UDepot-2", 2848., 600., false), ("UDepot-3", 0., 0., false), ("UDepot-4", 0., -3448., false)],
        "MDepot" => &[("MDepot", 0., 0., false), ("MDepot", -4096., 0., false), ("MDepot", 4096., 0., false)],
        "TDepot" => &[("TDepot-1", 0., 0., false), ("TDepot-2", 0., 0., true), ("TDepot-3", -2700., 0., false), ("TDepot-4", 2700., 0., false)],
        "MEmperorBase" => &[("HalonFort0", 0., 0., false), ("HalonFort1", -5500., 3000., false), ("HalonFort2", 5000., 4500., false), ("HalonFort3", 500., -7500., false)],
        "TSpaceDef" => &[("AstDefenceCenter", 0., 0., false), ("AstDefence1", 0., 0., false), ("AstDefence2", 0., 0., false)],
        "TProduction" => &[("Production1", 0., 0., false), ("Production2", 0., 0., false), ("Production3", 0., 0., false)],
        "UIndustrial" => &[("Processing0", 0., 0., false), ("Processing1", 0., -4672., false), ("Processing2", 0., 0., false), ("Processing3", 0., 0., false)],
        "UVillage" => &[("Village-1", 0., 0., false), ("Village-2", 0., 0., false), ("Village-3", 0., 0., false), ("Village-6", 0., 0., false)],
        k => return vec![(format!("{k}{}", if wreck { "-Wreck" } else { "" }), 0.0, 0.0, false)],
    };
    set.iter().map(|&(n, x, y, r)| (format!("{n}{}", if wreck { "-Wreck" } else { "" }), x, y, r)).collect()
}

/// Boxes around a building or tank, in the simulation's axes. Each section is cut
/// into layers, so that a tower isn't as wide as its dish all the way down.
fn solid(models: &std::collections::HashMap<String, Model>, kind: &str, team: u8) -> Vec<(Vec3, Vec3)> {
    let set: Vec<_> = parts(kind, team, false).into_iter().filter_map(|(n, x, y, half)| Some((models.get(&n)?, x, y, half))).collect();
    let building = !matches!(kind.get(1..2), Some("T")) || kind.len() > 5;
    let floor = if building { set.iter().map(|s| s.0.min.z).fold(0.0, f32::min) } else { 0.0 };
    let mut out = vec![];
    for (m, x, y, half) in set {
        let turn = if half { -1.0 } else { 1.0 };
        let layers = if building { 5 } else { 1 };
        let (low, tall) = (m.min.z, (m.max.z - m.min.z).max(0.01) / layers as f32);
        let mut boxes = vec![(Vec3::MAX, Vec3::MIN); layers];
        for (at, part) in m.pose(Pose::Doors(0.0)).iter().zip(&m.parts) { for t in part.meshes.iter().flat_map(|m| m.tris.chunks_exact(3)) {
            let v = [0, 1, 2].map(|i| at.transform_point3(t[i].pos));
            for (i, b) in boxes.iter_mut().enumerate() {
                let (z0, z1) = (low + i as f32 * tall, low + (i + 1) as f32 * tall);
                for (p, q) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                    let (p, q) = if p.z <= q.z { (p, q) } else { (q, p) };
                    if q.z < z0 || p.z > z1 { continue; }
                    let on = |z: f32| if q.z - p.z < 1e-4 { p } else { p.lerp(q, ((z - p.z) / (q.z - p.z)).clamp(0.0, 1.0)) };
                    for e in [on(z0), on(z1)].into_iter().chain((q.z - p.z < 1e-4).then_some(q)) { *b = (b.0.min(e), b.1.max(e)); }
                }
            }
        } }
        for (lo, hi) in boxes.into_iter().filter(|b| b.0.x <= b.1.x) {
            let c = [lo, hi].map(|p| vec3(p.x * turn + x * model::SCALE, p.z - floor, -(p.y * turn + y * model::SCALE)));
            out.push((c[0].min(c[1]), c[0].max(c[1])));
        }
    }
    out
}

/// Models are z-up with the nose along +y.
const MODEL_AXES: Mat4 = Mat4::from_cols(vec4(1., 0., 0., 0.), vec4(0., 0., -1., 0.), vec4(0., 1., 0., 0.), vec4(0., 0., 0., 1.));

/// The window, sound output and controller, which outlast any one screen.
pub struct Shell {
    pub window: Window, pub video: sdl3::VideoSubsystem, pub pads: sdl3::GamepadSubsystem, pub events: sdl3::EventPump, pub sdl: sdl3::Sdl,
    pub pad: Option<Gamepad>, _speaker: Option<sdl3::audio::AudioStreamWithCallback<mixer::Out>>,
    /// For taking a picture of a menu.
    pub shot: Option<String>,
}

impl Shell {
    fn open(sound: &Audio, windowed: bool, offline: bool, size: Option<(u32, u32)>) -> Res<Self> {
        let err = |e: sdl3::Error| e.to_string();
        // Lets Steam's own controller layer stay in charge of the pads it manages.
        sdl3::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0");
        let sdl = sdl3::init().map_err(err)?;
        let video = sdl.video().map_err(err)?;
        let attr = video.gl_attr();
        attr.set_context_profile(sdl3::video::GLProfile::Core);
        attr.set_context_version(3, 3);
        attr.set_depth_size(24);
        let mut b = video.window("Thunder Brigade", size.map_or(1280, |s| s.0), size.map_or(720, |s| s.1));
        b.opengl().resizable().high_pixel_density();
        if !windowed && !offline { b.fullscreen(); }
        let window = b.build().map_err(|e| e.to_string())?;
        // A machine without working sound can still play.
        let speaker = if offline { None } else { sdl.audio().and_then(|a| {
            let spec = sdl3::audio::AudioSpec { freq: Some(mixer::RATE as i32), channels: Some(2), format: Some(sdl3::audio::AudioFormat::f32_sys()) };
            let s = a.open_playback_stream(&spec, mixer::Out(sound.mixer.clone(), vec![]))?;
            s.resume()?;
            Ok(s)
        }).map_err(|e| eprintln!("No sound: {e}")).ok() };
        Ok(Self { window, pads: sdl.gamepad().map_err(err)?, events: sdl.event_pump().map_err(err)?, video, sdl, pad: None, _speaker: speaker, shot: None })
    }
    /// A fresh context for each screen, so dropping it frees all it loaded.
    fn context(&self) -> Res<GLContext> {
        let c = self.window.gl_create_context().map_err(|e| e.to_string())?;
        let _ = self.video.gl_set_swap_interval(sdl3::video::SwapInterval::VSync);
        Ok(c)
    }
    fn gl(&self) -> glow::Context {
        // SAFETY: only called straight after `context`, which makes one current.
        unsafe { glow::Context::from_loader_function(|n| self.video.gl_get_proc_address(n).map_or(std::ptr::null(), |f| f as *const _)) }
    }
}

fn track(src: &Source, n: u32) -> Option<Vec<u8>> { ["ogg", "wav"].iter().find_map(|e| src.read(&format!("music/track{n:02}.{e}")).ok()) }

fn play(args: &[String]) -> Res<()> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    let src = open_copy()?;
    let read = |p: &str| src.read(p).map_err(|e| e.to_string());
    let sound = Audio::load(&Archive::parse(read("sound.dat")?)?);
    let mut sh = Shell::open(&sound, flag("--window"), value("--shot").is_some() || value("--clip").is_some(), value("--size").and_then(|s| { let (w, h) = s.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) }))?;
    // Naming a mission goes straight to it.
    if let Some(want) = args.first().filter(|a| !a.starts_with("--")).map(|a| a.to_ascii_lowercase()) {
        let mission = missions(&src).into_iter().find(|m| m.contains(&want)).ok_or(format!("No mission matches '{want}'. Try: thunder-brigade missions"))?;
        let difficulty = value("--difficulty").map_or(Ok(2), |v| v.parse().ok().filter(|d| *d < 5).ok_or("--difficulty takes 0 to 4"))?;
        return battle(&mut sh, &src, &sound, &mission, difficulty, Standing::default(), args).map(|_| ());
    }
    let wrapper = Archive::parse(read("wrapper.dat")?)?;
    let mut career = Career::load()?;
    let mut at = Start::Main;
    sh.shot = value("--shot").cloned();
    if let Some(m) = value("--brief") { let (s, pages) = menu::briefing(&src, m)?; at = Start::Debrief { title: menu::short(m), art: s.backdrop, pages }; } else if flag("--campaign") { at = Start::List(true); }
    loop {
        let Choice::Play { mission, kind, difficulty } = menu::run(&mut sh, &src, &wrapper, &sound, &mut career, at)? else { return Ok(()) };
        let standing = if matches!(kind, Kind::Campaign(_)) { career.standing() } else { Standing::default() };
        let end = battle(&mut sh, &src, &sound, &mission, difficulty, standing, &[])?;
        at = match (end, kind) {
            (End::Quit, _) => return Ok(()),
            (End::Won(score, awards), Kind::Campaign(i)) => {
                career.won(i, &score, &awards);
                career.save()?;
                let s = Scenario::parse(&read(&format!("{mission}.sce"))?)?;
                let mut pages = s.debriefing;
                pages.extend(awards.into_iter().filter(|a| !a.2.is_empty()).map(|a| Page { text: a.2, ..Default::default() }));
                if pages.is_empty() { Start::List(true) } else { Start::Debrief { title: menu::short(&mission), art: s.end_backdrop, pages } }
            }
            (_, Kind::Campaign(_)) => Start::List(true),
            (_, Kind::Single) if mission.starts_with("single") && !mission.ends_with("instant action") => Start::List(false),
            _ => Start::Main,
        };
    }
}

/// How a battle was left: a win carries its score, and (rank, medal, text) awards.
enum End { Quit, Left, Won(Score, Vec<(String, String, String)>) }

fn battle(sh: &mut Shell, src: &Source, sound: &Audio, mission: &str, difficulty: usize, standing: Standing, args: &[String]) -> Res<End> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    let read = |p: &str| src.read(p).map_err(|e| e.to_string());
    let sce = Scenario::parse(&read(&format!("{mission}.sce"))?)?;
    let planet = Planet::parse(read(&format!("planets/{}.lcs", sce.terrain))?)?;
    let models = Archive::parse(read("3dmodels.dat")?)?;
    let sky = Tables::default().decode(&read(&format!("planets/{}", sce.sky))?)?.ok_or("empty sky image")?;
    // Models are needed first: units take their solid shapes from them.
    let mut loaded = std::collections::HashMap::new();
    for u in std::iter::once(&sce.player).chain(&sce.units) { for wreck in [false, true] { for (name, ..) in parts(&u.kind, u.team, wreck) {
        if loaded.contains_key(&name) || !models.names.contains_key(&name) { continue; }
        let m = Model::parse(&models, &name).map_err(|e| format!("{name}: {e}"))?;
        loaded.insert(name, m);
    } } }
    let start = || { let mut w = World::new(Terrain::from_planet(&planet), sce.clone(), difficulty, standing.clone()); w.shape(|kind, team| solid(&loaded, kind, team)); w };
    let mut world = start();
    if let Some(p) = value("--pitch").and_then(|p| p.parse::<f32>().ok()) { world.units[0].pitch = p.to_radians(); }
    sound.music(track(src, sce.tracks.first().copied().unwrap_or(2)));
    let offline = value("--shot").is_some() || value("--clip").is_some();
    let _ctx = sh.context()?;
    let atlas = Atlas::load(&Archive::parse(read("sprites.dat")?)?, &Archive::parse(read("wrapper.dat")?)?, sh.window.size_in_pixels().1.div_ceil(480) as usize)?;
    let mut clip = value("--clip").map(fs::File::create).transpose().map_err(|e| e.to_string())?;
    let mut clip_sound = value("--clip-sound").map(fs::File::create).transpose().map_err(|e| e.to_string())?;
    let mut r = Renderer::new(sh.gl())?;
    // Each wet planet has a surface of its own, unless the mission names one.
    let wat = sce.water.clone().unwrap_or(format!("{}.wat", sce.terrain)).to_ascii_lowercase();
    if let Ok(d) = src.read(&format!("planets/{wat}")) { let (w, h, px) = planet::water(&d)?; r.set_water(w, h, &px)?; }
    r.set_sky(&sky)?;
    r.set_atlas(atlas.size, &atlas.rgba)?;
    let mut map = map::Map::new(&r, &planet.picture, &sce)?;
    if let Some(z) = value("--map") { map.show(z.parse().unwrap_or(0), value("--point").and_then(|p| thunder_brigade::assets::scenario::coords(p))); }
    let mut floors = std::collections::HashMap::new();
    for (name, m) in &loaded { floors.insert(name.clone(), m.min.z); r.add_model(name, m)?; }
    let fog = Vec3::from_array(sce.fog.map(|c| c as f32 / 255.0));
    let mut scene = Scene { fog, fade: ((sce.fade * CELL).min(2200.0), 2240.0), light: sce.lighting.clamp(0.0, 1.0), time: 0.0 };

    let (mut was, mut paused, mut chase) = (sh.pad.as_ref().map(read_pad).unwrap_or_default(), false, flag("--chase"));
    let mut briefing = (tidy(&sce.description), 10.0f32);
    let mut alerts: Vec<(String, f32)> = vec![];
    let (mut primary, mut secondary) = ((String::new(), 0.0f32), (String::new(), 0.0f32));
    let (mut shake, mut acc, mut last) = (0.0f32, 0.0f32, Instant::now());
    let frames: u32 = value("--frames").and_then(|v| v.parse().ok()).unwrap_or(120);
    let mut frame = 0;
    let mut keys = Intent::default();
    let mut prompt_pad = false;
    let mut free = None;

    loop {
        let mut toggle = false;
        let (mut restart, mut leave) = (false, false);
        let (mut finish, mut sensors, mut command) = (false, false, None);
        for e in sh.events.poll_iter() {
            if !paused && !offline && map.event(&e, &sh.window) { continue; }
            match e {
                Sdl::Quit { .. } => return Ok(End::Quit),
                Sdl::KeyDown { keycode: Some(k), repeat: false, .. } => { prompt_pad = false; match k {
                    Keycode::Escape if paused || world.outcome != Outcome::Playing => leave = true,
                    Keycode::Escape | Keycode::P => toggle = true,
                    Keycode::R => restart = paused || world.outcome != Outcome::Playing,
                    Keycode::I | Keycode::V => chase = !chase,
                    Keycode::T => keys.next_target = true,
                    Keycode::F => finish = true,
                    Keycode::Tab => sensors = true,
                    Keycode::F5 | Keycode::F6 | Keycode::F7 | Keycode::F8 => command = [Keycode::F5, Keycode::F6, Keycode::F7, Keycode::F8].iter().position(|&n| n == k),
                    Keycode::Q => keys.weapon_step = -1,
                    Keycode::E => keys.weapon_step = 1,
                    Keycode::_1 | Keycode::_2 | Keycode::_3 | Keycode::_4 | Keycode::_5 | Keycode::_6 => {
                        // The original's numbers, one for each kind of weapon.
                        let want = [Keycode::_1, Keycode::_2, Keycode::_3, Keycode::_4, Keycode::_5, Keycode::_6].iter().position(|&n| n == k);
                        let p = world.player();
                        if let Some(i) = p.guns.iter().position(|g| Some(g.kind) == want) { keys.weapon_step = i as i32 - p.slot as i32; }
                    }
                    _ => {}
                } }
                Sdl::MouseMotion { xrel, yrel, .. } if !paused => { keys.keys = false; keys.aim_delta += vec2(xrel, -yrel) * 0.0022 }
                Sdl::GamepadAdded { which, .. } if sh.pad.is_none() => {
                    sh.pad = sh.pads.open(which).ok();
                    if let Some(p) = &sh.pad { eprintln!("Controller: {}{}", p.name().unwrap_or_default(), if steam_handle(p) != 0 { " (through Steam Input)" } else { "" }); }
                }
                Sdl::GamepadRemoved { which, .. } if sh.pad.as_ref().and_then(|p| p.id().ok()) == Some(which) => {
                    sh.pad = sh.pads.gamepads().ok().and_then(|l| l.into_iter().find(|i| *i != which)).and_then(|i| sh.pads.open(i).ok());
                    toggle = !paused;
                }
                // Also covers opening the Steam overlay.
                Sdl::Window { win_event: WindowEvent::FocusLost, .. } if !offline => toggle = !paused,
                _ => {}
            }
        }
        let k = sh.events.keyboard_state();
        let down = |s| k.is_scancode_pressed(s) as i32 as f32;
        keys.drive = vec2(down(Scancode::D) - down(Scancode::A), down(Scancode::W) - down(Scancode::S)).clamp_length_max(1.0);
        keys.aim_rate = vec2(down(Scancode::Right) - down(Scancode::Left), down(Scancode::Up) - down(Scancode::Down));
        if keys.aim_rate != Vec2::ZERO { keys.keys = true; }
        keys.lift = down(Scancode::Space) - down(Scancode::LCtrl);
        let mouse = sh.events.mouse_state();
        // The map has the mouse to itself.
        keys.fire = !map.open && mouse.is_mouse_button_pressed(MouseButton::Left);
        keys.precise = !map.open && mouse.is_mouse_button_pressed(MouseButton::Right);

        let mut intent = keys;
        if let Some(p) = &sh.pad {
            let now = read_pad(p);
            if now != PadState::default() { prompt_pad = true; }
            let all = now;
            let now = if paused { now } else { map.buttons(now, &was) };
            intent = intent.merge(now.intent(&was));
            toggle |= now.pause && !was.pause;
            if now.camera && !was.camera { chase = !chase; }
            restart |= now.restart && !was.restart && (paused || world.outcome != Outcome::Playing);
            sensors |= now.sensors && !was.sensors;
            finish |= now.restart && !was.restart && !paused;
            command = command.or((0..4).find(|&i| now.dpad[i] && !was.dpad[i]));
            leave |= now.descend && !was.descend && (paused || world.outcome != Outcome::Playing);
            was = all;
        }
        if leave { return Ok(if world.outcome == Outcome::Won { End::Won(world.score(), world.awards().iter().map(|b| (b.rank.clone(), b.medal.clone(), b.text.clone())).collect()) } else { End::Left }); }
        if flag("--auto") { intent = autopilot(&world); }
        (keys.aim_delta, keys.next_target, keys.weapon_step) = (Vec2::ZERO, false, 0);
        if toggle { paused = !paused; sound.pause(paused); }
        if restart { world = start(); paused = false; sound.pause(false); sound.say(None); (briefing.1, primary.1, secondary.1) = (0.0, 0.0, 0.0); alerts.clear(); map.close(); }
        if world.outcome != Outcome::Playing && map.open { map.close(); }
        if free != Some(paused || map.open) {
            free = Some(paused || map.open);
            sh.sdl.mouse().set_relative_mouse_mode(&sh.window, free == Some(false));
            // The map draws a pointer of its own.
            sh.sdl.mouse().show_cursor(paused || !map.open);
        }

        let dt = if offline { 1.0 / 30.0 } else { last.elapsed().as_secs_f32().min(0.1) };
        last = Instant::now();
        if !paused { acc += dt; }
        let mut happened = vec![];
        if finish && !paused { happened = world.finish(); }
        if sensors && !paused { world.active_sensors = !world.active_sensors; secondary = (format!("Sensors {}", if world.active_sensors { "active" } else { "passive" }), 2.5); }
        if let Some(i) = command && !paused {
            world.command = [Command::FireAtWill, Command::GroupFire, Command::CoverMe, Command::CeaseFire][i];
            world.orders.clear();
            secondary = (format!("Wingmen: {}", world.command.label()), 2.5);
            sound.play("WrapperMenuSelect", 0.5);
        }
        while acc >= DT || !happened.is_empty() {
            if happened.is_empty() { acc -= DT; happened = world.step(&intent); }
            let (ear, yaw) = (world.player().pos, world.player().yaw);
            for e in std::mem::take(&mut happened) {
                let rumble = match &e {
                    Event::Fired(w) => { sound.play(WEAPONS[*w].sound, 0.8); if matches!(*w, MISSILE | PLASMA) { (0.5, 0.3, 120) } else { (0.0, 0.25, 50) } }
                    Event::Sound(n, at) => { sound.play_at(n, *at, ear, yaw); continue }
                    Event::Notice(t) => { secondary = (t.clone(), 4.0); continue }
                    Event::Accomplished => (0.3, 0.3, 250),
                    Event::Hurt(d) => { shake = (shake + d / 40.0).min(1.0); ((0.3 + d / 60.0).min(1.0), 0.4, 180) }
                    Event::Alert(t) => { alerts.push((t.clone(), 5.0)); if alerts.len() > 3 { alerts.remove(0); } continue }
                    Event::Killed(_) => (0.4, 0.0, 200),
                    Event::Message(m, voice) => { if !m.is_empty() { primary = (tidy(m), 7.0); } if !voice.is_empty() { sound.say(read(&format!("voiceover/{voice}")).ok()); } continue }
                    Event::Selected(n) => { secondary = (format!("{n} selected"), 2.5); sound.play("WrapperWeaponSel2", 0.5); (0.0, 0.12, 30) }
                    Event::Ended(_) => (0.8, 0.8, 500),
                };
                if let Some(p) = &mut sh.pad { let _ = p.set_rumble((rumble.0 * 65535.0) as u16, (rumble.1 * 65535.0) as u16, rumble.2); }
            }
            intent = intent.held_only();
        }
        let p = world.player();
        sound.engine((world.outcome == Outcome::Playing).then(|| (p.vel.length() / p.top_speed.max(1.0)).min(1.2)));
        shake = (shake - dt * 2.5).max(0.0);
        for t in [&mut briefing.1, &mut primary.1, &mut secondary.1] { *t -= dt; }
        alerts.retain_mut(|a| { a.1 -= dt; a.1 > 0.0 });

        let size = sh.window.size_in_pixels();
        let cam = camera(&world, size, chase, shake, intent.precise);
        let mut items = vec![];
        for (list, wreck) in [(&world.units, false), (&world.wrecks, true), (&world.ruins, true)] {
            for (i, u) in list.iter().enumerate() {
                if (wreck && u.class == Class::Vehicle) || (!wreck && i == 0 && !chase) { continue; }
                let bank = if u.class == Class::Vehicle { -u.vel.dot(right(u.yaw)) * 0.004 } else { 0.0 };
                // Transports come down out of the sky.
                let m = Mat4::from_translation(u.pos + Vec3::Y * u.arriving * u.arriving * 4.0) * Mat4::from_rotation_y(u.yaw) * Mat4::from_rotation_x(if u.class == Class::Vehicle { u.aim() } else { 0.0 }) * Mat4::from_rotation_z(bank.clamp(-0.4, 0.4));
                let set = parts(&u.kind, u.team, wreck);
                // Buildings stand with their lowest point on the ground.
                let sink = if u.class == Class::Vehicle { 0.0 } else { set.iter().filter_map(|p| floors.get(&p.0)).copied().fold(0.0, f32::min) };
                let pose = if u.class == Class::Turret { Pose::Aim { yaw: 0.0, pitch: 0.0 } } else { Pose::Doors(0.0) };
                items.extend(set.into_iter().map(|(n, x, y, r)| (n, m * Mat4::from_translation(Vec3::Y * -sink) * MODEL_AXES * Mat4::from_translation(vec3(x, y, 0.0) * model::SCALE) * Mat4::from_rotation_z(if r { std::f32::consts::PI } else { 0.0 }), pose)));
            }
        }
        let on = |m: &'_ (String, f32)| m.1 > 0.0 && !m.0.is_empty();
        let screen = hud::draw(&atlas, &hud::View {
            world: &world, cam: &cam, size, paused, map: map.open, pad: prompt_pad, alerts: &alerts, tint: sce.hud, alert_tint: sce.alert,
            hint: (world.accomplished && world.outcome == Outcome::Playing).then_some(if prompt_pad { "Mission objectives met. Press View to finish" } else { "Mission objectives met. Press F to finish" }),
            briefing: (on(&briefing) && !map.open).then_some(&briefing.0), primary: on(&primary).then_some(&primary.0), secondary: on(&secondary).then_some(&secondary.0),
        });
        scene.time = world.time;
        let (glass, screen) = screen;
        let (dark, fx, none) = (shadows(&world, &atlas, chase), effects(&world, &cam, &atlas), Batch::new(atlas.white));
        if map.open {
            let (all, at) = ([0, 0, size.0 as i32, size.1 as i32], map::Map::inset(size));
            let small = (at[2] as u32, at[3] as u32);
            let [symbols, over, pointer] = map.frame(&mut world, &atlas, size, dt, !paused);
            map.ground(&r, &world, size)?;
            r.over(size, &symbols, all);
            r.port = Some(at);
            r.draw(small, &camera(&world, small, chase, shake, intent.precise), &scene, Some(&world.terrain), &items, &Layers { shadows: &dark, fx: &fx, glass: &none, hud: &none })?;
            r.port = None;
            for b in [&over, &screen, &pointer] { r.over(size, b, all); }
        } else {
            r.draw(size, &cam, &scene, Some(&world.terrain), &items, &Layers { shadows: &dark, fx: &fx, glass: &glass, hud: &screen })?;
        }
        frame += 1;
        if let Some(c) = &mut clip {
            use std::io::Write;
            c.write_all(&r.capture(size)).map_err(|e| e.to_string())?;
            if let Some(s) = &mut clip_sound {
                let mut b = vec![0.0f32; mixer::RATE as usize / 30 * 2];
                sound.mixer.lock().unwrap().mix(&mut b);
                s.write_all(&b.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
            }
            if frame >= frames { return Ok(End::Quit); }
        }
        if let Some(f) = value("--shot") && frame >= frames {
            fs::write(f, r.capture(size)).map_err(|e| e.to_string())?;
            return Ok(End::Quit);
        }
        sh.window.gl_swap_window();
    }
}

/// Mission text carries a few escapes and tags meant for other screens.
fn tidy(s: &str) -> String { s.replace("<br>", " ").replace("\\n", " ").replace("\\/", "/").replace("\\\"", "\"").trim().into() }

/// Test driver: chases the current target, else the waypoint, else ahead.
fn autopilot(w: &World) -> Intent {
    let p = w.player();
    let foe = w.units.iter().find(|u| Some(u.id) == w.target);
    let to = foe.map(|u| u.centre()).or(w.waypoint).map_or(forward(p.yaw, 0.0), |t| t - p.centre());
    let err = to.dot(right(p.yaw)).atan2(to.dot(forward(p.yaw, 0.0)));
    let pitch = (to.y / to.length().max(1.0)).asin() - p.aim();
    let far = to.length();
    let slot = p.guns.iter().position(|g| g.kind == if far > 380.0 { MISSILE } else { RAIL }).unwrap_or(p.slot);
    let side = if foe.is_some() && far < 420.0 { if (w.time * 0.45).sin() > 0.0 { 0.8 } else { -0.8 } } else { 0.0 };
    Intent { weapon_step: if foe.is_some() && p.cooldown <= 0.0 { slot as i32 - p.slot as i32 } else { 0 }, drive: vec2(side, if far > 260.0 { 1.0 } else if far < 140.0 { -0.5 } else { 0.25 }).clamp_length_max(1.0), aim_rate: vec2((err * 3.0).clamp(-1.0, 1.0), (pitch * 3.0).clamp(-1.0, 1.0)), fire: foe.is_some() && err.abs() < 0.05 && to.length() < 900.0, ..Default::default() }
}

fn camera(w: &World, size: (u32, u32), chase: bool, shake: f32, precise: bool) -> Camera {
    let p = w.player();
    let mut dir = forward(p.yaw, p.aim());
    // The original's eye sits in the nose, half a map cell ahead of the middle.
    let mut eye = p.pos + dir * 8.0 + vec3(0.0, 0.6, 0.0);
    if chase {
        eye = p.pos - forward(p.yaw, p.pitch * 0.5) * 46.0 + vec3(0.0, 17.0, 0.0);
        eye.y = eye.y.max(w.terrain.height(eye.x, eye.z) + 4.0);
        // Lift over buildings and wrecks instead of looking out from inside.
        for u in w.units[1..].iter().chain(&w.wrecks).filter(|u| u.class != Class::Vehicle) {
            if vec2(eye.x - u.pos.x, eye.z - u.pos.z).length() < u.radius + 6.0 { eye.y = eye.y.max(u.pos.y + u.radius * 2.0 + 12.0); }
        }
        dir = (p.pos + vec3(0.0, 8.0, 0.0) + dir * 120.0 - eye).normalize();
    }
    let t = w.time * 60.0;
    dir += vec3(t.sin(), (t * 1.3).cos(), (t * 0.9).sin()) * shake * 0.02;
    // 80 degrees across on the original's 4:3 screen; wider screens see more.
    let fov: f32 = if precise { 34.0 } else { 64.4 };
    Camera { eye, view: look(eye, dir.normalize()), proj: perspective(fov.to_radians(), size.0 as f32 / size.1.max(1) as f32, 1.0, 16000.0) }
}

/// A dark patch on the ground beneath each tank and truck.
fn shadows(w: &World, a: &Atlas, chase: bool) -> Batch {
    let mut b = Batch::new(a.white);
    for u in w.units.iter().skip(!chase as usize).filter(|u| u.class == Class::Vehicle) {
        let high = (u.pos.y - w.terrain.height(u.pos.x, u.pos.z)).max(0.0);
        let on = |p: Vec3| vec3(p.x, w.terrain.surface(p.x, p.z) + 0.12, p.z);
        let (long, wide) = u.bounds().map_or((7.0, 5.0), |b| ((b.1.z - b.0.z) / 2.0, (b.1.x - b.0.x) / 2.0));
        let ring: Vec<Vec3> = (0..20).map(|i| { let (s, c) = (i as f32 / 20.0 * std::f32::consts::TAU).sin_cos(); on(u.pos + forward(u.yaw, 0.0) * c * long + right(u.yaw) * s * wide) }).collect();
        b.fan(on(u.pos), &ring, vec4(0.0, 0.0, 0.0, 0.55 * (1.0 - high / 60.0).clamp(0.0, 1.0)));
    }
    b
}

fn effects(w: &World, cam: &Camera, a: &Atlas) -> Batch {
    let mut b = Batch::new(a.white);
    let (r, u) = (cam.view.row(0).truncate(), cam.view.row(1).truncate());
    for s in &w.shots {
        let (len, wide, c): (f32, f32, Vec4) = match s.weapon { 0 => (14.0, 0.6, vec4(1.0, 0.8, 0.4, 0.9)), 1 => (40.0, 0.35, vec4(0.5, 0.9, 1.0, 0.9)), 2 => (22.0, 0.9, vec4(1.0, 0.55, 0.2, 0.9)), _ => (18.0, 3.0, vec4(0.5, 1.0, 0.4, 0.8)) };
        let d = s.vel.normalize();
        // Tracers start clear of the camera, or they would fill the view.
        let len = len.min(((s.pos - cam.eye).dot(d) - 25.0).max(0.0));
        if len == 0.0 { continue; }
        let side = d.cross(cam.eye - s.pos).normalize_or(r) * wide;
        b.quad([s.pos + side, s.pos - side, s.pos - side * 0.2 - d * len, s.pos + side * 0.2 - d * len], c);
    }
    for m in &w.mines { let s = 2.0 + (w.time * 6.0).sin() * 0.4; b.quad([m.pos + r * s, m.pos + u * s, m.pos - r * s, m.pos - u * s], vec4(1.0, 0.35, 0.15, 0.9)); }
    for s in &w.strikes {
        // The long-range missile falls on its mark in the last seconds.
        let at = s.pos + Vec3::Y * s.eta * 260.0 + (s.from - s.pos).normalize_or_zero() * s.eta * 160.0;
        if s.eta < 4.0 { b.quad([at + r * 3.0, at + u * 40.0 + r, at + u * 40.0 - r, at - r * 3.0], vec4(1.0, 0.7, 0.3, 0.9)); }
        b.quad([s.pos + r * 0.8, s.pos + r * 0.8 + u * 60.0, s.pos - r * 0.8 + u * 60.0, s.pos - r * 0.8], vec4(1.0, 0.1, 0.1, 0.5));
    }
    for x in &w.blasts {
        let f = a.frames(match x.kind { BlastKind::Hit => "RExplosion", BlastKind::Ground => "ground", BlastKind::Wreck => "building_explosion" });
        let (Some(g), Some(big)) = (f.get((x.age * f.len() as f32) as usize), f.iter().map(|g| g.w.max(g.h)).reduce(f32::max)) else { continue };
        // Frames are offset from a shared centre, so keep that when scaling.
        let k = x.size * 2.0 / big;
        let at = |px: f32, py: f32| x.pos + r * (px * k) - u * (py * k);
        b.sprite([at(g.x, g.y), at(g.x + g.w, g.y), at(g.x + g.w, g.y + g.h), at(g.x, g.y + g.h)], g.uv, Vec4::ONE);
    }
    b
}
