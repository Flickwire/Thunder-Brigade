// On Windows, no console opens beside the game; `os` joins one that's there.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
mod bar;
mod binds;
mod editor;
mod films;
mod helm;
mod holo;
mod hud;
mod import;
mod looks;
mod map;
mod menu;
mod mixer;
mod nav;
mod notice;
mod options;
mod os;
mod pages;
mod profile;
mod render;
mod report;
mod saves;
mod setup;
#[cfg(feature = "steam")]
mod steam;
mod tapes;

use glam::{Mat4, Vec3, vec2, vec3};
use thunder_brigade::{
    assets::{cach::Archive, jpeg::Tables, page::Book, planet::{self, Planet}, scenario::{Bonus, Scenario}, source::{Later, Source}, survey, ui::Atlas},
    input::{Intent, PadState},
    pads::Pads,
    shape::{AXES, Stock, placed, sections},
    sim::{PLASMA, Class, Command, DT, Doing, Event, Outcome, MISSILE, RAIL, Score, Standing, Unit, World, forward, right},
    terrain::{CELL, Terrain},
    training::{self, Training},
};
use import::{missing, missions, open_copy};
use helm::{Deed, Helm, Sortie};
use menu::{Career, Choice, Kind, Start};
use mixer::Audio;
use options::{Act, Options};
use saves::Resume;
use profile::{Facts, Part, Profile};
use tapes::{Free, Rack, Reel, Watch};
use render::{Batch, Camera, Layers, Renderer, Scene, perspective};
use sdl3::{event::{Event as Sdl, WindowEvent}, video::{GLContext, Window}};
use std::{fs, path::PathBuf, time::Instant};

const HELP: &str = "thunder-brigade: a native engine that plays from your own copy of the game

  thunder-brigade import <file or folder>         set up your copy: the ZOOM installer, an
                                             image of the original CD, or an installed folder
  thunder-brigade setup                           the same, on the screen
  thunder-brigade missions                        list the missions in it
  thunder-brigade [--window] [--nointro]         open the main menu
  thunder-brigade play <mission> [--window]       go straight to a mission
                  [--difficulty 0-4]         0 easiest, 2 normal, 4 hardest
  --profile with either of these              time every frame of a battle, in a file beside
                                             error.log
  --no-vsync with either of these             draw as many frames as possible, for tests
  thunder-brigade watch <file>                    play a recording, one of those in
                                             `recordings` beside error.log; with --check,
                                             only see if it still plays the same
  thunder-brigade survey                          show which files are understood

Developer options for play: --shot <file.ppm> --frames <n> --auto --chase --map <zoom> --point <x,y>
  --lesson <n> (of the training mission)
  --clip <frames.ppm> --clip-sound <sound.f32>";

type Res<T> = Result<T, String>;

fn main() {
    os::terminal();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Started for the menu, as from an icon or Steam, and not by a script.
    let menu = args.first().is_none_or(|a| matches!(a.as_str(), "setup" | "--window" | "--nointro" | "--profile" | "--no-vsync"));
    let r = match args.first().map(String::as_str) {
        Some("import") => import::command(args.get(1)),
        Some("setup") => guard(|| start(&args[1..], true)),
        Some("missions") => open_copy().map(|s| for m in missions(&s) { println!("{m}") }),
        Some("survey") => open_copy().map(|s| print!("{}", survey::report(&survey::run(&s)))),
        Some("play") => play(&args[1..]),
        Some("watch") if args.iter().any(|a| a == "--check") => open_copy().and_then(|s| args[1..].iter().filter(|a| *a != "--check").try_for_each(|f| tapes::check(&s, f.as_ref()).map(|t| println!("{t}")))),
        Some("watch") if args.len() > 1 => play(&[&["--watch".to_string()], &args[1..]].concat()),
        None => guard(|| start(&[], false)),
        Some("--window" | "--nointro" | "--profile" | "--no-vsync") => guard(|| start(&args, false)),
        // Windows: a copy was dropped on the program's icon.
        Some(a) if os::dropped(a) => os::with_console(|| import::command(args.first())).and_then(|_| guard(|| play(&[]))),
        _ => { println!("{HELP}"); Ok(()) }
    };
    if let Err(e) = r { log(&e); os::complain(&e, menu, || open_copy().is_ok()); std::process::exit(1); }
}

/// Where the last error is written down, for when nobody saw it.
fn log_file() -> PathBuf { data_dir().join("error.log") }
fn log(e: &str) {
    let _ = fs::create_dir_all(data_dir());
    let _ = fs::write(log_file(), format!("Thunder Brigade {}\n{e}\n", env!("CARGO_PKG_VERSION")));
}
/// Runs the game so that a crash is written down and reported like other errors.
fn guard(f: impl FnOnce() -> Res<()>) -> Res<()> {
    let what = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let (kept, usual) = (what.clone(), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |i| { if let Ok(mut k) = kept.lock() && k.is_empty() { *k = i.to_string(); } usual(i); }));
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(format!("Thunder Brigade has crashed. This is also in {}:\n\n{}", log_file().display(), what.lock().map(|w| w.clone()).unwrap_or_default())))
}

/// Opens the main menu. Without a copy that works, or if `ask`ed to, it first shows
/// the screens for setting one up.
fn start(args: &[String], ask: bool) -> Res<()> {
    let copy = open_copy().and_then(|s| missing(&s));
    let test = args.iter().any(|a| matches!(a.as_str(), "--shot" | "--clip"));
    if ask || (copy.is_err() && !test) {
        let trouble = copy.as_ref().err().filter(|_| import::copy_set()).cloned();
        match setup::run(copy.is_ok(), trouble, args.iter().any(|a| a == "--window")) {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            // Without a screen, there's still the terminal.
            Err(e) => return Err(copy.err().unwrap_or(e)),
        }
    }
    play(args)
}

pub fn data_dir() -> PathBuf { os::data() }

/// Where something of the player's is kept: the campaign, saves, scenarios. All of
/// it is in one folder, apart from what can be made again, so that it can be backed
/// up or synced as a whole.
pub fn player(name: &str) -> PathBuf { gathered(&data_dir(), name) }
/// Before 0.2.0 these were loose in the data folder. They stay in use there if they
/// can't be moved.
fn gathered(base: &std::path::Path, name: &str) -> PathBuf {
    let (new, old) = (base.join("player").join(name), base.join(name));
    if new.exists() || !old.exists() { return new; }
    match fs::create_dir_all(base.join("player")).and_then(|_| fs::rename(&old, &new)) { Ok(()) => new, Err(e) => { eprintln!("{}: {e}", old.display()); old } }
}

/// The window, sound output and controller, which outlast any one screen.
pub struct Shell {
    pub window: Window, pub video: sdl3::VideoSubsystem, pub events: sdl3::EventPump, pub sdl: sdl3::Sdl,
    pub pads: Pads, _speaker: Option<mixer::Speaker<mixer::Out>>,
    /// For taking a picture of a menu.
    pub shot: Option<String>,
    /// Whether battles are timed, and whether to wait for the screen.
    pub profile: bool, pub vsync: bool,
    #[cfg(feature = "steam")]
    steam: Option<steam::Steam>,
}

impl Shell {
    fn open(sound: &Audio, windowed: bool, offline: bool, size: Option<(u32, u32)>) -> Res<Self> {
        let err = |e: sdl3::Error| e.to_string();
        #[cfg(feature = "steam")]
        let steam = steam::Steam::open();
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
            Ok(mixer::Speaker(s))
        }).map_err(|e| eprintln!("No sound: {e}")).ok() };
        Ok(Self { window, pads: Pads::new(sdl.gamepad().map_err(err)?), events: sdl.event_pump().map_err(err)?, video, sdl, _speaker: speaker, shot: None, profile: false, vsync: true, #[cfg(feature = "steam")] steam })
    }
    /// The controller now, through Steam's own actions if they're in use.
    /// `was` is the last state read, and is replaced if another controller has
    /// taken over.
    fn read_pad(&mut self, was: &mut PadState) -> Option<PadState> {
        #[cfg(feature = "steam")]
        if let Some(p) = self.steam.as_mut().and_then(|s| s.read()) { return Some(p); }
        self.pads.read(was)
    }
    fn rumble(&mut self, (low, high, ms): (f32, f32, u32)) {
        #[cfg(feature = "steam")]
        if self.steam.as_mut().is_some_and(|s| s.rumble(low, high, ms)) { return; }
        self.pads.rumble((low * 65535.0) as u16, (high * 65535.0) as u16, ms);
    }
    /// A fresh context for each screen, so dropping it frees all it loaded.
    fn context(&self) -> Res<GLContext> {
        let c = self.window.gl_create_context().map_err(|e| e.to_string())?;
        let _ = self.video.gl_set_swap_interval(if self.vsync { sdl3::video::SwapInterval::VSync } else { sdl3::video::SwapInterval::Immediate });
        Ok(c)
    }
    fn gl(&self) -> glow::Context {
        // SAFETY: only called straight after `context`, which makes one current.
        unsafe { glow::Context::from_loader_function(|n| self.video.gl_get_proc_address(n).map_or(std::ptr::null(), |f| f as *const _)) }
    }
}

fn track(src: &Source, n: u32) -> Option<Later> { ["ogg", "wav"].iter().find_map(|e| src.later(&format!("music/track{n:02}.{e}")).ok()) }

fn play(args: &[String]) -> Res<()> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    let src = open_copy()?;
    let read = |p: &str| src.read(p).map_err(|e| e.to_string());
    let mut sound = Audio::load(&Archive::parse(read("sound.dat")?)?);
    sound.wait = value("--clip-sound").is_some();
    let mut options = Options::load();
    if flag("--window") { options.fullscreen = false; }
    sound.levels(&options);
    let mut sh = Shell::open(&sound, !options.fullscreen, value("--shot").is_some() || value("--clip").is_some(), value("--size").and_then(|s| { let (w, h) = s.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) }))?;
    sh.profile = flag("--profile");
    sh.vsync = !flag("--no-vsync");
    if let Some(f) = value("--watch") {
        let reel = tapes::read(f.as_ref(), |m| tapes::print(&src, m))?;
        return watched(battle(&mut sh, &src, &sound, &mut options, viewing(reel), args)?, |r| battle(&mut sh, &src, &sound, &mut options, viewing(r), &[]));
    }
    // Naming a mission goes straight to it.
    if let Some(want) = args.first().filter(|a| !a.starts_with("--")).map(|a| a.to_ascii_lowercase()) {
        let mission = missions(&src).into_iter().find(|m| m.contains(&want)).ok_or(format!("No mission matches '{want}'. Try: thunder-brigade missions"))?;
        let difficulty = value("--difficulty").map_or(Ok(2), |v| v.parse().ok().filter(|d| *d < 5).ok_or("--difficulty takes 0 to 4"))?;
        let sortie = Sortie { mission, kind: Kind::Single, difficulty, career: Career::default(), resume: None, reel: None };
        return watched(battle(&mut sh, &src, &sound, &mut options, sortie, args)?, |r| battle(&mut sh, &src, &sound, &mut options, viewing(r), &[]));
    }
    let wrapper = Archive::parse(read("wrapper.dat")?)?;
    // What goes wrong with saves is shown in the menu, and the game goes on.
    let (mut career, mut trouble) = match Career::load() { Ok(c) => (c, None), Err(e) => { eprintln!("{e}"); (Career::default(), Some("File read error".to_string())) } };
    let mut at = Start::Main;
    sh.shot = value("--shot").cloned();
    if let Some(m) = value("--brief") { at = Start::Brief(m.clone(), value("--page").and_then(|n| n.parse().ok()).unwrap_or(0)); } else if let Some(m) = value("--edit") { at = Start::Edit(m.clone()); } else if flag("--campaign") { at = Start::List(true, None); }
    let films = !flag("--nointro") && sh.shot.is_none();
    if films && matches!(at, Start::Main) && !films::no_opening(&src) && !films::play(&mut sh, &src, &sound, &films::OPENING)? { return Ok(()); }
    // A save made in battle goes straight back into it.
    let mut next: Option<Sortie> = None;
    loop {
        let sortie = match next.take() {
            Some(s) => s,
            None => {
                match menu::run(&mut sh, &src, &wrapper, &sound, &mut career, &mut options, at, trouble.take())? {
                    Choice::Play { mission, kind, difficulty, resume } => Sortie { mission, kind, difficulty, career: career.clone(), resume, reel: None },
                    Choice::Watch(r) => viewing(*r),
                    Choice::Ended => { if films && !films::play(&mut sh, &src, &sound, &films::ENDING)? { return Ok(()); } at = Start::List(true, None); continue }
                    Choice::Quit => return Ok(()),
                }
            }
        };
        let (mission, kind) = (sortie.mission.clone(), sortie.kind);
        let single = mission.starts_with("single") && !(mission.ends_with("instant action") && options.scenario != mission);
        let end = match battle(&mut sh, &src, &sound, &mut options, sortie, &[]) {
            Ok(end) => end,
            // A damaged mission: back to where it was asked for.
            Err(e) => { trouble = menu::unreadable(&e).map(|t| t.0); at = match kind { Kind::Campaign(_) => Start::List(true, None), _ if single => Start::List(false, None), _ => Start::Main }; continue }
        };
        at = match (end, kind) {
            // Nothing is left to show a failure on; `save` has logged it.
            (End::Quit(win), kind) => { if keep_win(&mut career, kind, win) { let _ = career.save(); } return Ok(()) }
            (End::Load(pilot, battle), kind) => {
                if let Some(p) = pilot { career = p; trouble = career.save().err(); }
                if let Some(r) = battle { next = Some(Sortie { mission: r.battle.mission.clone(), kind: r.battle.campaign.map_or(Kind::Single, Kind::Campaign), difficulty: r.battle.difficulty, career: career.clone(), resume: Some(r), reel: None }); }
                Start::List(kind != Kind::Single, None)
            }
            (End::Watch(r), kind) => { next = Some(viewing(*r)); Start::List(kind != Kind::Single, None) }
            (End::Won(score, awards), Kind::Campaign(i)) => {
                career.won(i, &score, &awards);
                trouble = career.save().err();
                match read(&format!("{mission}.sce")).and_then(|d| Scenario::parse(&d)) {
                    Ok(s) if !s.debriefing.is_empty() => Start::Debrief { art: s.end_backdrop, pages: s.debriefing, awards, last: i + 1 == menu::campaign(&src).len() },
                    s => { if let Err(e) = s { trouble = menu::unreadable(&e).map(|t| t.0); } Start::List(true, None) }
                }
            }
            (_, Kind::Campaign(_)) => Start::List(true, None),
            (End::Won(score, _), Kind::Single) if single => Start::List(false, Some((score.total, score.time))),
            (_, Kind::Single) if single => Start::List(false, None),
            _ => Start::Main,
        };
    }
}

/// How a battle was left: for a save to go on with, or with a win and its awards.
/// Quitting the program may come with a win too.
enum End { Quit(Option<(Score, Vec<Bonus>)>), Left, Load(Option<Career>, Option<Resume>), Won(Score, Vec<Bonus>), Watch(Box<Reel>) }

/// Shows the recordings that are asked for, one after another.
fn watched(mut end: End, mut show: impl FnMut(Reel) -> Res<End>) -> Res<()> { while let End::Watch(r) = end { end = show(*r)?; } Ok(()) }
/// What there is to a recording besides the battle.
fn viewing(r: Reel) -> Sortie { Sortie { mission: r.head.mission.clone(), kind: r.head.campaign.map_or(Kind::Single, Kind::Campaign), difficulty: r.head.difficulty.min(4), career: Career::default(), resume: None, reel: Some(r) } }

/// Records a campaign mission won before the program was closed, with no button
/// of its report pressed. True if the record changed.
fn keep_win(career: &mut Career, kind: Kind, win: Option<(Score, Vec<Bonus>)>) -> bool {
    let (Kind::Campaign(i), Some((score, awards))) = (kind, win) else { return false };
    career.won(i, &score, &awards);
    true
}

/// Whether an event queued during loading still applies: presses and mouse movement don't.
fn keep_queued(e: &Sdl) -> bool {
    !matches!(e, Sdl::MouseMotion { .. } | Sdl::KeyDown { .. } | Sdl::MouseButtonDown { .. } | Sdl::GamepadButtonDown { .. })
}

fn battle(sh: &mut Shell, src: &Source, sound: &Audio, options: &mut Options, mut sortie: Sortie, args: &[String]) -> Res<End> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    let read = |p: &str| src.read(p).map_err(|e| e.to_string());
    let sce = Scenario::parse(&read(&format!("{}.sce", sortie.mission))?)?;
    let mut planet = Planet::parse(read(&format!("planets/{}.lcs", sce.terrain))?)?;
    let models = Archive::parse(read("3dmodels.dat")?)?;
    let sky = Tables::default().decode(&read(&format!("planets/{}", sce.sky))?)?.ok_or("empty sky image")?;
    // Only the map screen wants the picture, and it gets it once.
    let picture = std::mem::take(&mut planet.picture);
    // Models are needed first: units take their solid shapes from them.
    let mut stock = Stock::default();
    for u in std::iter::once(&sce.player).chain(&sce.units) { stock.add(&models, &u.kind, u.team)?; }
    for n in looks::MODELS { stock.load(&models, n)?; }
    let (resume, reel) = (sortie.resume.take(), sortie.reel.take());
    let sortie = &sortie;
    let standing = if sortie.kind == Kind::Single { Standing::default() } else { sortie.career.standing() };
    let start = |stock: &Stock| { let mut w = World::new(Terrain::from_planet(&planet), sce.clone(), sortie.difficulty, standing.clone()); w.shape(|kind, team| stock.shape(kind, team)); w };
    let mut watch = None;
    let mut world = match (resume, reel) {
        (_, Some(r)) => {
            let (t, mut w) = Watch::new(r)?;
            w.resume(Terrain::from_planet(&planet), sce.clone());
            watch = Some(t);
            w
        }
        (Some(r), _) => { let mut w = *r.world; w.resume(Terrain::from_planet(&planet), sce.clone()); w.ease(sortie.difficulty); w }
        _ => start(&stock),
    };
    world.scout();
    // The training mission is led by the lessons in the player's copy.
    let mut lesson = if sortie.mission == "training" && watch.is_none() { Some(Training::new(training::parse(&read("training.ini")?)?, &mut world)) } else { None };
    if let Some(l) = &mut lesson { for _ in 1..value("--lesson").and_then(|n| n.parse().ok()).unwrap_or(1) { l.next(&mut world, &mut vec![]); } }
    if let Some(p) = value("--pitch").and_then(|p| p.parse::<f32>().ok()) { world.units[0].pitch = p.to_radians(); }
    let tune = sce.tracks.first().copied().unwrap_or(6);
    sound.music(track(src, tune));
    let offline = value("--shot").is_some() || value("--clip").is_some();
    let _ctx = sh.context()?;
    let wrapper = Archive::parse(read("wrapper.dat")?)?;
    let book = Book::parse(&wrapper)?;
    let mut atlas = Atlas::load(&Archive::parse(read("sprites.dat")?)?, &wrapper, &models, sh.window.size_in_pixels().1.div_ceil(480) as usize, hud::detail(sh.window.size_in_pixels().1))?;
    let mut clip = value("--clip").map(fs::File::create).transpose().map_err(|e| e.to_string())?;
    let mut clip_sound = value("--clip-sound").map(fs::File::create).transpose().map_err(|e| e.to_string())?;
    let mut r = Renderer::new(sh.gl())?;
    // Each wet planet has a surface of its own, unless the mission names one.
    let wat = sce.water.clone().unwrap_or(format!("{}.wat", sce.terrain)).to_ascii_lowercase();
    if let Ok(d) = src.read(&format!("planets/{wat}")) { let (w, h, px) = planet::water(&d)?; r.set_water(w, h, &px)?; }
    r.set_sky(&sky)?;
    r.set_atlas(atlas.size, &atlas.take_pixels())?;
    let mut map = map::Map::new(&r, &picture, &sce)?;
    if let Some(z) = value("--map") { map.show(z.parse().unwrap_or(0), value("--point").and_then(|p| thunder_brigade::assets::scenario::coords(p))); }
    for (name, m) in &stock.0 { r.add_model(name, m)?; }
    // All of this is on the graphics card, or read, and isn't looked at again.
    for t in stock.0.values_mut().flat_map(|m| &mut m.textures) { t.rgba = vec![]; }
    drop((picture, models, sky, wrapper));
    let fog = Vec3::from_array(sce.fog.map(|c| c as f32 / 255.0));
    let mut scene = Scene { fog, fade: ((sce.fade * CELL).min(2200.0), 2240.0), light: sce.lighting.clamp(0.0, 1.0), time: 0.0, beam: false, studio: false, lamps: vec![] };
    let (mut looks, mut turning, mut effort) = (looks::Looks::default(), std::collections::HashMap::new(), 0.0f32);

    let mut chase = flag("--chase");
    let mut eye = Eye { out: chase as u8 as f32, ..Default::default() };
    let mut helm = Helm::new(sh, src, &book, sortie, options);
    helm.tape = watch.is_some();
    // Where a recording is seen from, in case its tank goes.
    let mut spot = Free { at: Vec3::ZERO, yaw: 0.0, pitch: 0.0 };
    let (mut recorder, mut unable) = (None::<tapes::Recorder>, false);
    let mut alerts: Vec<(String, f32)> = vec![];
    let (mut primary, mut secondary) = ((String::new(), 0.0f32), (String::new(), 0.0f32));
    // Whether the message shown is the one being spoken.
    let mut spoken = false;
    let (mut shake, mut acc, mut last) = (0.0f32, 0.0f32, Instant::now());
    let frames: u32 = value("--frames").and_then(|v| v.parse().ok()).unwrap_or(120);
    let (mut frame, mut quiet) = (0, false);
    // Presses queued while loading are stale: drop them, but keep quits and window events.
    let mut carried: Vec<Sdl> = sh.events.poll_iter().filter(keep_queued).collect();
    helm.rest(sh);
    // Kept between frames, as a frame may be too short for a sim tick.
    let mut intent = Intent::default();
    // Frames that nobody sees, for the graphics card to get ready for the rest.
    let mut warmth = (!offline).then(Warmth::new);
    let timed = |sh: &Shell, r: &Renderer, helm: &Helm| sh.profile.then(|| time(sh, r, &sortie.mission, helm.looks())).transpose().unwrap_or_else(|e| { eprintln!("{e}"); None });
    let mut timer = if offline { timed(sh, &r, &helm) } else { None };

    loop {
        let warm = warmth.is_some();
        let (mut finish, mut sensors, mut command, mut onward) = (false, false, None, false);
        // What is pressed meanwhile waits, or is as stale as what came before.
        let events: Vec<Sdl> = if warm { vec![] } else { std::mem::take(&mut carried).into_iter().chain(sh.events.poll_iter()).collect() };
        for e in &events {
            // The map has the mouse to itself.
            let taken = !helm.open() && !offline && map.event(e, &sh.window);
            helm.event(e, &sh.window, taken || map.open);
            if sh.pads.event(e) { helm.ask(Act::Pause); }
            match e {
                Sdl::Quit { .. } => return Ok(End::Quit((world.outcome == Outcome::Won && !helm.tape).then(|| (helm.score(&world), helm::prizes(&world))))),
                // Also covers opening the Steam overlay.
                Sdl::Window { win_event: WindowEvent::FocusLost, .. } if !offline && watch.as_ref().is_none_or(|t| !t.hold) => helm.ask(Act::Pause),
                _ => {}
            }
        }
        let had_map = map.open;
        if !warm { intent = intent.then(helm.intent(sh, &mut map)); }
        for deed in helm.decide(sh, &mut world, sound) {
            match deed {
                Deed::Leave | Deed::Next => return Ok(if world.outcome == Outcome::Won && !helm.tape { End::Won(helm.score(&world), helm::prizes(&world)) } else { End::Left }),
                Deed::Load(pilot, battle) => return Ok(End::Load(pilot, battle)),
                Deed::Restart => {
                    (recorder, unable) = (None, false);
                    world = match &mut watch { Some(t) => { let mut w = t.restart()?; w.resume(Terrain::from_planet(&planet), sce.clone()); w } None => start(&stock) };
                    world.scout();
                    looks.clear();
                    map.close();
                    eye = Eye { out: chase as u8 as f32, ..Default::default() };
                    helm.restart();
                    intent = intent.held_only();
                    sound.say(None);
                    sound.music(track(src, tune));
                    (primary.1, secondary.1, spoken) = (0.0, 0.0, false);
                    alerts.clear();
                }
                Deed::Skip => { helm.skipped = true; world.does(Doing::Skip); }
                Deed::Watch(t) => {
                    // It may be of this very battle, so that is finished first.
                    if let Some(mut r) = recorder.take() { r.note(&world); }
                    match Rack::load(&t, |m| tapes::print(src, m)) { Ok(r) => return Ok(End::Watch(Box::new(r))), Err(e) => helm.note(&e) }
                }
                Deed::Keep(name) => if let Some(t) = &watch { helm.keep(&t.path, &name); },
                Deed::Hold => if let Some(t) = &mut watch { t.hold = !t.hold; },
                Deed::Tank(n) => if let Some(t) = &mut watch { t.turn(&world, n); eye = Eye { out: eye.out, ..Default::default() }; },
                Deed::Free => if let Some(t) = &mut watch { t.free = if t.free.is_some() { None } else { Some(spot) }; },
                Deed::Pace(n) => if let Some(t) = &mut watch { t.faster(n); },
                Deed::Finish => finish = true,
                Deed::Sensors => sensors = true,
                Deed::View => if helm.tape || (world.rules.outside && world.rules.movement) { chase = !chase },
                Deed::Map => map.toggle(!map.open),
                Deed::Onward => onward = true,
                Deed::Order(i) => command = Some(i),
                Deed::Tell(t) => secondary = (t.into(), 2.0),
            }
        }
        if map.open && !(world.rules.map && world.rules.movement) { map.close(); }
        if let Some(l) = &mut lesson { l.map(map.open); }
        if flag("--auto") { intent = autopilot(&world); }
        if world.outcome != Outcome::Playing && map.open { map.close(); }
        let paused = helm.paused();
        // What was done before the battle stopped, or the map came up, mustn't act later.
        if paused || (map.open && !had_map) { intent = intent.held_only(); }
        let hush = paused && world.outcome == Outcome::Playing;
        if quiet != hush { quiet = hush; sound.pause(hush); }

        let dt = if offline { 1.0 / 30.0 } else { last.elapsed().as_secs_f32().min(0.1) };
        last = Instant::now();
        // A recording can stand still while the camera moves on.
        let still = paused || watch.as_ref().is_some_and(|t| t.hold);
        if helm.records() != recorder.is_some() && !paused && !unable && world.outcome == Outcome::Playing {
            (recorder, world.tape) = (None, None);
            if helm.records() { match Rack::open().record(&mut world, helm.head()) { Ok(r) => recorder = Some(r), Err(e) => { unable = true; helm.note(&e); } } }
        }
        let dt = if warm { 0.0 } else { dt };
        if !still { acc += dt * watch.as_ref().map_or(1.0, Watch::speed); }
        let mut happened = vec![];
        let mut steps = 0;
        if let Some(t) = &mut timer { t.lap(Part::Input); }
        if finish && !paused { happened = world.does(Doing::Finish); }
        if onward && !paused && let Some(l) = &mut lesson { l.enter(&mut world, &mut happened); }
        if sensors && !paused && world.rules.movement { world.does(Doing::Sensors); }
        if let Some(i) = command && !paused {
            happened.extend(world.does(Doing::Wing([Command::FireAtWill, Command::GroupFire, Command::CoverMe, Command::CeaseFire][i])));
        }
        while acc >= DT || !happened.is_empty() {
            if happened.is_empty() {
                acc -= DT;
                happened = match &mut watch { Some(t) => t.step(&mut world), None => world.step(&intent) };
                if let Some(l) = &mut lesson { l.tick(&mut world, &intent, &mut happened); }
                if watch.is_none() { intent = intent.held_only(); }
                steps += 1;
                if let Some(t) = &mut timer { t.lap(Part::Step); }
            }
            let (ear, yaw) = if helm.tape { (spot.at, spot.yaw) } else { (world.player().pos, world.player().yaw) };
            if world.outcome == Outcome::Playing { helm.why.clear(); }
            let (mut worded, mut voiced) = (false, false);
            let captions = helm.access().captions;
            for e in std::mem::take(&mut happened) {
                let rumble = match &e {
                    Event::Fired(n, w) => { sound.play(n, 1.0); if matches!(*w, MISSILE | PLASMA) { (0.5, 0.3, 120) } else { (0.0, 0.25, 50) } }
                    Event::Sound(n, at) => {
                        sound.play_at(n, *at, ear, yaw, 0.0);
                        // The countdown of a long-range missile that lands close by.
                        if captions && *n == "WeapLaserCount2" && at.distance(ear) < 160.0 { warn(&mut alerts); }
                        continue
                    }
                    Event::Warning(n) => { sound.play(n, 1.0); if captions && *n == "Alarm05" { warn(&mut alerts); } continue }
                    Event::Crash(w, at) => {
                        let own = at.distance(ear) < 1.0;
                        if own || (at.distance(ear) < 320.0 && (*at - ear).dot(forward(yaw, 0.0)) > 0.0) { sound.play_at(if *w > 0.35 { "Collis01" } else if *w > 0.1 { "Collis02" } else { "Collis03" }, *at, ear, yaw, 15.0 * (w - 1.0) - if own { 0.0 } else { 10.0 }); }
                        if own { (0.6, 0.3, 150) } else { continue }
                    }
                    Event::Notice(t) => { secondary = (t.clone(), 4.0); continue }
                    // The mission's own words come just before this, if it has any.
                    Event::Accomplished => { if helm.why.is_empty() { primary = ("Mission completed!".into(), 5.0); sound.say(src.later("voiceover/IngameMissionCompleted.wav").ok()); (worded, voiced) = (true, true); } (0.3, 0.3, 250) }
                    Event::Hurt(d, jolt) => { shake = shake.max(*jolt); ((0.3 + d / 60.0).min(1.0), 0.4, 180) }
                    Event::Alert(t) => { alerts.push((t.clone(), 5.0)); if alerts.len() > 3 { alerts.remove(0); } continue }
                    Event::Killed(_) => (0.4, 0.0, 200),
                    Event::Message(m, voice) => { if !m.is_empty() { primary = (tidy(m), 7.0); helm.why = tidy(m); worded = true; } if !voice.is_empty() { sound.say(src.later(&format!("voiceover/{voice}")).ok()); voiced = true; } continue }
                    Event::Selected(n) => { secondary = (format!("{n} selected"), 2.5); sound.play("WrapperWeaponSel2", 0.5); (0.0, 0.12, 30) }
                    Event::Ended(_) => (0.8, 0.8, 500),
                };
                if !helm.tape { sh.rumble(rumble); }
            }
            spoken = speaks(spoken, worded, voiced);
            if let Some(t) = &mut timer { t.lap(Part::Events); }
        }
        if let Some(r) = &mut recorder { r.note(&world); }
        if let Some(t) = &mut watch && t.lost == Some(false) { t.lost = Some(true); helm.note("This recording plays differently in this version."); }
        if lesson.as_ref().is_some_and(|l| l.over) { return Ok(End::Left); }
        let p = world.player();
        // The engine follows the controls, not the speed.
        let hand = watch.as_ref().map_or(intent, |t| t.now);
        let work = hand.drive.length().hypot(hand.lift).min(1.0);
        effort += (work - effort).clamp(-0.667 * dt, 0.667 * dt);
        let own = watch.as_ref().is_none_or(|t| t.own(&world));
        sound.engine((world.outcome == Outcome::Playing && p.alive() && own && !warm).then_some((p.kind.as_str(), effort)));
        if !still && !warm { let (ear, yaw) = if helm.tape { (spot.at, spot.yaw) } else { (p.pos, p.yaw) }; sound.hums(&looks::hums(&world, ear, &mut turning, dt), ear, yaw); }
        shake = (shake - dt * 5.0).max(0.0);
        for t in [&mut primary.1, &mut secondary.1] { *t -= dt; }
        alerts.retain_mut(|a| { a.1 -= dt; a.1 > 0.0 });
        if !helm.tape && helm.wind_up(&world, dt) { sound.music(track(src, if world.outcome == Outcome::Won { 4 } else { 5 })); }

        let size = sh.window.size_in_pixels();
        // Shown between the last two steps, by the time left over.
        let real = world.blend(if offline { 1.0 } else { acc / DT });
        let precise = if watch.is_some() { hand.precise && own && !chase || intent.precise } else { intent.precise && world.rules.movement };
        if let Some(t) = &mut watch && !paused { t.fly(&world, &intent, dt, spot); intent = intent.held_only(); }
        let seen = watch.as_ref().and_then(|t| world.unit(t.who)).unwrap_or(world.player());
        eye.step(&world, seen, chase, if paused { 0.0 } else { dt });
        let cam = match watch.as_ref().and_then(|t| t.free) { Some(f) => free_camera(&f, size, precise), None => eye.camera(seen, world.time, size, if own { shake } else { 0.0 }, precise) };
        if watch.is_some() { let look = cam.view.inverse().transform_vector3(-Vec3::Z); spot = Free { at: cam.eye, yaw: (-look.x).atan2(-look.z), pitch: look.y.clamp(-1.0, 1.0).asin() }; }
        let mut items = vec![];
        looks.follow(&world, &cam);
        // What the eye is in can't be seen from there.
        let far = |u: &Unit| u.alive() && cam.eye.distance(u.pos) > u.radius;
        for u in world.units.iter().enumerate().filter(|(i, u)| (*i > 0 && u.id != seen.id) || far(u)).map(|(_, u)| u).chain(world.wrecks.iter().chain(&world.ruins).filter(|u| u.class != Class::Vehicle)) {
            if u.class == Class::Vehicle { items.push((u.kind.clone(), u.stance() * AXES, [0.0; 3])); continue; }
            let at = Mat4::from_translation(u.pos) * Mat4::from_rotation_y(u.yaw);
            let set = sections(&u.kind, u.team);
            for (i, s) in set.iter().enumerate() {
                // A ruin takes a building's place while the explosion hides it.
                let ruin = u.sections.get(i).is_some_and(|p| p.down && world.time - p.since > 0.75);
                let name = if ruin { s.wreck } else { s.model };
                let up = match stock.0.get(name) { Some(m) if ruin && set.len() == 1 => -m.min.z, _ => stock.rise(&u.kind, u.team) };
                let pose = if s.model == "TSensor" { [if ruin { 0.0 } else { (world.time / 4.096).fract() }, 0.0, 0.0] } else if s.doors > 0 { let mut p = [0.0; 3]; for d in world.doors.iter().filter(|d| d.base == u.id && d.section == i) { p[d.number as usize % 3] = d.open; } p } else { [(u.barrel.x / std::f32::consts::TAU).rem_euclid(1.0), if u.class == Class::Turret { (u.barrel.y.to_degrees() + 50.0) / 100.0 } else { u.barrel.y.to_degrees() / 90.0 }, 0.0] };
                items.push((name.to_string(), at * Mat4::from_translation(Vec3::Y * up) * placed(s), pose));
            }
        }
        items.extend(looks.models(&world));
        // Everything that may turn up later is drawn once, too small to matter.
        if warm { items.extend(stock.0.keys().map(|n| (n.clone(), Mat4::from_translation(cam.eye + cam.view.inverse().transform_vector3(-Vec3::Z) * 60.0) * Mat4::from_scale(Vec3::splat(0.01)), [0.0; 3]))); }
        let held = helm.access().captions && spoken && sound.talking();
        let own_keys = lesson.as_ref().map(|l| helm.lesson(l)).unwrap_or_default();
        // The instruments are the player's own.
        let screen = if !own { (Batch::new(atlas.white), Batch::new(atlas.white), 0.0) } else { hud::draw(&atlas, &hud::View {
            world: &world, cam: &cam, size, map: map.open, alerts: &alerts, tint: sce.hud, alert_tint: sce.alert, lesson: lesson.as_ref(), own: &own_keys, access: helm.access(),
            hint: (world.may_finish() && world.outcome == Outcome::Playing && !helm.tape).then(|| helm.finish()).flatten().as_deref(),
            primary: shows(&primary, held).then_some(&primary.0), secondary: shows(&secondary, false).then_some(&secondary.0),
        }) };
        scene.time = world.time;
        let below = screen.2;
        let s = size.1 as f32 / 480.0;
        let mut pen = hud::Pen { b: screen.1, glass: screen.0, a: &atlas, s, dx: 0.0, dy: 0.0 };
        if let Some(t) = &watch {
            let wide = size.0 as f32 / s;
            // On a dark ground, as the sky can be bright.
            let mut say = |x: f32, y: f32, part: f32, text: &str| {
                let w = atlas.width("SmallFont", text);
                pen.rect(x - w * part - 5.0, y - 3.0, w + 10.0, 19.0, glam::vec4(0.0, 0.0, 0.0, 0.45));
                pen.aligned("SmallFont", x, y, part, text, glam::Vec4::ONE);
            };
            say(wide - 10.0, 24.0, 1.0, &t.line(&world));
            if !own && t.free.is_none() { say(wide / 2.0, 456.0, 0.5, &if seen.callsign.is_empty() { hud::title(&seen.kind) } else { format!("{}, {}", seen.callsign, hud::title(&seen.kind)) }); }
        }
        helm.draw(sh, &mut pen, size.0 as f32 / s, &world, map.open);
        let (glass, screen) = (pen.glass, pen.b);
        scene.lamps = looks.lamps(&world, &cam, scene.light);
        scene.beam = own && world.active_sensors && world.player().alive() && scene.light < 1.0;
        let (detail, video) = helm.looks();
        (r.detail, r.scale) = (detail, if video > 0 && video < size.1 { video as f32 / size.1 as f32 } else { 1.0 });
        let (fx, none) = (looks.draw(&world, &cam, &atlas), Batch::new(atlas.white));
        if let Some(t) = &mut timer { t.lap(Part::Scene); t.draws(&r.gl); }
        if map.open {
            let (all, at) = ([0, 0, size.0 as i32, size.1 as i32], map::Map::inset(size));
            let small = (at[2] as u32, at[3] as u32);
            map.apart = helm.access().colors;
            let large = if helm.access().large { hud::big(s) } else { 1.0 };
            let [symbols, over, pointer] = map.frame(&mut world, &atlas, size, dt, !paused && !helm.open(), below, large);
            map.ground(&r, &world, size)?;
            r.over(size, &symbols, all);
            r.port = Some(at);
            r.draw(small, &eye.camera(world.player(), world.time, small, shake, precise), &scene, Some(&world.terrain), &items, &Layers { fx: &fx, glass: &none, hud: &none })?;
            r.port = None;
            for b in [&over, &screen, &pointer] { r.over(size, b, all); }
        } else {
            r.draw(size, &cam, &scene, Some(&world.terrain), &items, &Layers { fx: &fx, glass: &glass, hud: &screen })?;
        }
        world.unblend(real);
        if let Some(t) = &mut timer { t.drawn(&r.gl); t.lap(Part::Draw); t.shift(Part::Draw, Part::Ground, r.made.1); }
        frame += 1;
        if let Some(c) = &mut clip {
            use std::io::Write;
            c.write_all(&r.capture(size)).map_err(|e| e.to_string())?;
            if let Some(s) = &mut clip_sound {
                let mut b = vec![0.0f32; mixer::RATE as usize / 30 * 2];
                sound.mixer.lock().unwrap().mix(&mut b);
                s.write_all(&b.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
            }
            if frame >= frames { return Ok(End::Quit(None)); }
        }
        if let Some(f) = value("--shot") && frame >= frames {
            fs::write(f, r.capture(size)).map_err(|e| e.to_string())?;
            return Ok(End::Quit(None));
        }
        if let Some(w) = &mut warmth {
            if !w.done(&r) { continue; }
            // Now the battle can begin, and only now does its time run.
            warmth = None;
            carried.extend(sh.events.poll_iter().filter(keep_queued));
            helm.rest(sh);
            last = Instant::now();
            timer = timed(sh, &r, &helm);
            continue;
        }
        sh.window.gl_swap_window();
        if let Some(t) = &mut timer {
            let p = world.player();
            t.end(&r.gl, Facts { steps, patches: r.made.0, units: world.units.len(), shots: world.shots.len(), at: [p.pos.x, p.pos.z], speed: p.vel.length(), map: map.open, paused });
        }
    }
}

/// Starts timing a battle, and notes what it runs on.
fn time(sh: &Shell, r: &Renderer, mission: &str, (detail, video): (options::Detail, u32)) -> Res<Profile> {
    use glow::HasContext;
    let (w, h) = sh.window.size_in_pixels();
    let hz = sh.window.get_display().and_then(|d| d.get_mode()).map_or("unknown".into(), |m| format!("{:.0} Hz", m.refresh_rate));
    // SAFETY: the battle's context is current.
    let [card, driver] = [glow::RENDERER, glow::VERSION].map(|n| unsafe { r.gl.get_parameter_string(n) });
    Profile::new(&data_dir().join("profiles"), mission, &[
        ("Thunder Brigade", env!("CARGO_PKG_VERSION").into()), ("mission", mission.into()), ("system", format!("{} {}{}", std::env::consts::OS, sh.video.current_video_driver(), if std::env::var_os("FLATPAK_ID").is_some() { ", Flatpak" } else { "" })),
        ("graphics card", card), ("driver", driver), ("screen", format!("{w}x{h}, {hz}")), ("drawn at", if video > 0 && video < h { format!("{video} lines") } else { "full size".into() }), ("detail", format!("{detail:?}")),
    ])
}

/// Mission text carries a few escapes and tags meant for other screens.
fn tidy(s: &str) -> String { s.replace("<br>", " ").replace("\\n", " ").replace("\\/", "/").replace("\\\"", "\"").trim().into() }

/// Whether a message is up: until its time is over, or for as long as it's held.
fn shows(m: &(String, f32), held: bool) -> bool { !m.0.is_empty() && (m.1 > 0.0 || held) }

/// Whether the message shown is the one being spoken, after things that happened
/// together gave words, a voice, both or neither.
fn speaks(was: bool, worded: bool, voiced: bool) -> bool { if voiced { worded } else { was && !worded } }

/// Says in words what an alarm says in sound. The original has no words for it.
fn warn(alerts: &mut Vec<(String, f32)>) {
    const SAYS: &str = "Missile incoming";
    alerts.retain(|a| a.0 != SAYS);
    alerts.push((SAYS.into(), 5.0));
    if alerts.len() > 3 { alerts.remove(0); }
}

/// Test driver: chases the current target, else the waypoint, else ahead.
fn autopilot(w: &World) -> Intent {
    let p = w.player();
    let foe = w.units.iter().find(|u| Some(u.id) == w.target && w.hostile(u));
    let to = foe.map(|u| u.centre()).or(w.waypoint).map_or(forward(p.yaw, 0.0), |t| t - p.centre());
    let err = to.dot(right(p.yaw)).atan2(to.dot(forward(p.yaw, 0.0)));
    let pitch = (to.y / to.length().max(1.0)).asin() - p.aim();
    let far = to.length();
    let slot = p.guns.iter().position(|g| g.kind == if far > 380.0 { MISSILE } else { RAIL }).unwrap_or(p.slot);
    let side = if foe.is_some() && far < 420.0 { if (w.time * 0.45).sin() > 0.0 { 0.8 } else { -0.8 } } else { 0.0 };
    Intent { weapon_step: if foe.is_some() { slot as i32 - p.slot as i32 } else { 0 }, drive: vec2(side, if far > 260.0 { 1.0 } else if far < 140.0 { -0.5 } else { 0.25 }).clamp_length_max(1.0), aim_rate: vec2((err * 3.0).clamp(-1.0, 1.0), (pitch * 3.0).clamp(-1.0, 1.0)), fire: foe.is_some() && err.abs() < 0.05 && to.length() < 900.0, ..Default::default() }
}

/// Drawing a battle before it is shown. Graphics drivers put off much of their work
/// until something is first drawn, which would hold up the first half second.
struct Warmth { begun: Instant, times: Vec<f32>, last: Instant }
impl Warmth {
    fn new() -> Self { Warmth { begun: Instant::now(), times: vec![], last: Instant::now() } }
    /// Waits for the frame, and says whether they have settled.
    fn done(&mut self, r: &Renderer) -> bool {
        use glow::HasContext;
        // SAFETY: the battle's context is current.
        unsafe { r.gl.finish(); }
        self.times.push(self.last.elapsed().as_secs_f32() * 1000.0);
        self.last = Instant::now();
        // On slow cards all take long, so there is an end to it.
        settled(&self.times) || self.begun.elapsed().as_secs_f32() > 0.4
    }
}
/// Whether the last few of these are much the same.
fn settled(ms: &[f32]) -> bool {
    let Some(l) = ms.len().checked_sub(6).filter(|n| *n >= 6).map(|n| &ms[n..]) else { return false };
    let (low, high) = l.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
    high <= low * 1.5 + 0.5
}

fn free_camera(f: &Free, size: (u32, u32), precise: bool) -> Camera {
    let turn = Mat4::from_rotation_y(f.yaw) * Mat4::from_rotation_x(f.pitch);
    Camera { eye: f.at, view: (Mat4::from_translation(f.at) * turn).inverse(), proj: lens(size, precise) }
}
/// 80 degrees across on the original's 4:3 screen; wider screens see more.
fn lens(size: (u32, u32), precise: bool) -> Mat4 {
    let fov: f32 = if precise { 34.0 } else { 64.4 };
    perspective(fov.to_radians(), size.0 as f32 / size.1.max(1) as f32, 1.0, 16000.0)
}

/// Where the player looks from: the nose of the tank, or behind it. Changing
/// between the two takes a second.
#[derive(Default)]
struct Eye { out: f32, lift: f32,
    /// How far the outside view is raised to keep it out of the ground.
    rise: f32 }
/// How far to raise an eye `behind` a tank at `inside` for it to stand `room` above
/// the ground, all around, and for no hill to stand between them.
fn headroom(ground: impl Fn(f32, f32) -> f32, behind: Vec3, inside: Vec3, room: f32) -> f32 {
    let around = [(0.0, 0.0), (3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)].map(|(x, z)| ground(behind.x + x, behind.z + z) + room - behind.y);
    // Raising the eye lifts what is seen halfway to the tank by half as much.
    let between = [0.125, 0.25, 0.375, 0.5].map(|t| { let p = behind.lerp(inside, t); (ground(p.x, p.z) - p.y) / (1.0 - t) });
    around.into_iter().chain(between).fold(0.0, f32::max)
}
impl Eye {
    fn step(&mut self, w: &World, p: &Unit, chase: bool, dt: f32) {
        // It stays where it was when the tank was lost, or just behind.
        if !p.alive() { return; }
        self.out = (self.out + if chase { dt } else { -dt }).clamp(0.0, 1.0);
        // The eye sits below the gun, so it looks up a little at what is near.
        let want = w.target.and_then(|id| w.unit(id)).filter(|_| self.out == 0.0 && p.id == w.player().id).map_or(0.0, |t| ((-p.belly() - 0.8) / (t.centre().distance(p.pos) - t.radius).max(1.0)).atan().clamp(0.0, 0.0873));
        self.lift += (want - self.lift).clamp(-0.0087 * dt, 0.0262 * dt);
        // The original lets the outside view sink into hills. Here it eases up in
        // time, and at worst is pushed out at once.
        let (inside, behind) = Self::places(p);
        let ground = |x, z| w.terrain.surface(x, z);
        let want = headroom(ground, behind, inside, 4.0);
        self.rise += (want - self.rise) * (1.0 - (-dt * if want > self.rise { 10.0 } else { 3.0 }).exp());
        self.rise = self.rise.max(headroom(ground, behind, inside, 1.5));
    }
    /// The eye's place inside the tank, and behind it as in the original.
    fn places(p: &Unit) -> (Vec3, Vec3) {
        let nose = p.bounds().map_or(-8.0, |b| b.0.z);
        let inside = p.stance().transform_point3(vec3(0.0, p.belly() + 0.78, 0.7 * nose));
        (inside, inside - forward(p.yaw, (p.pitch - 0.5236).atan()) * 5.0 * p.radius)
    }
    fn camera(&self, p: &Unit, time: f32, size: (u32, u32), shake: f32, precise: bool) -> Camera {
        // Behind, it stays level sideways, so that the tank can be seen to lean.
        let (inside, behind) = Self::places(p);
        let behind = behind + Vec3::Y * self.rise;
        let flat = vec2(inside.x - behind.x, inside.z - behind.z).length();
        let down = ((inside.y - behind.y) / (flat + 0.078) + 0.3057).atan().clamp(-0.873, 0.873);
        let near = if p.alive() { inside } else { p.pos - forward(p.yaw, p.pitch) * p.radius };
        let (eye, pitch, roll) = (near.lerp(behind, self.out), (p.pitch + self.lift) * (1.0 - self.out) + down * self.out, p.roll * 0.5 * (1.0 - self.out));
        // It is thrown from side to side ten times a second.
        let jolt = shake.to_radians() * if (time * 10.0) as i64 % 2 == 0 { 1.0 } else { -1.0 };
        let turn = Mat4::from_rotation_y(p.yaw - jolt) * Mat4::from_rotation_x(pitch + jolt) * Mat4::from_rotation_z(-roll - jolt);
        Camera { eye, view: (Mat4::from_translation(eye) * turn).inverse(), proj: lens(size, precise) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warming_up_ends_when_frames_settle() {
        assert!(!settled(&[1.0; 11]) && settled(&[1.0; 12]));
        let mut v = vec![30.0, 25.0, 1.0, 8.0, 1.0, 7.0, 1.0, 1.1, 0.9, 1.0, 6.0, 1.0];
        assert!(!settled(&v));
        v.extend([1.0, 1.2, 0.8, 1.0, 1.0, 1.1]);
        assert!(settled(&v));
    }

    #[test]
    fn the_players_files_are_gathered_once() {
        let base = std::env::temp_dir().join(format!("thunder-brigade-player-{}", std::process::id()));
        fs::create_dir_all(base.join("saves")).unwrap();
        fs::write(base.join("saves/a"), "1").unwrap();
        let to = super::gathered(&base, "saves");
        assert!(to == base.join("player/saves") && fs::read(to.join("a")).unwrap() == b"1" && !base.join("saves").exists());
        // What is there already is never replaced, and new things start there.
        fs::write(base.join("campaign.json"), "old").unwrap();
        fs::write(base.join("player/campaign.json"), "new").unwrap();
        assert_eq!(fs::read(super::gathered(&base, "campaign.json")).unwrap(), b"new");
        assert!(super::gathered(&base, "ratings.json") == base.join("player/ratings.json"));
        // If moving fails, the old place goes on being used.
        fs::remove_dir_all(base.join("player")).unwrap();
        fs::write(base.join("player"), "").unwrap();
        assert_eq!(super::gathered(&base, "campaign.json"), base.join("campaign.json"));
        fs::remove_dir_all(&base).unwrap();
    }
    #[test]
    fn a_spoken_message_stays_while_the_voice_does() {
        let message = |left| ("Words".to_string(), left);
        // Spoken: it outlasts its time for as long as there's talking.
        let spoken = super::speaks(false, true, true);
        assert!(super::shows(&message(-3.0), spoken));
        assert!(!super::shows(&message(-3.0), spoken && false));
        // Its time comes first, though, and nothing else is kept.
        assert!(super::shows(&message(1.0), false) && !super::shows(&message(0.0), false) && !super::shows(&(String::new(), 1.0), true));
        // Other things happening don't change that; another voice or message does.
        assert!(super::speaks(true, false, false));
        assert!(!super::speaks(true, false, true) && !super::speaks(true, true, false) && !super::speaks(false, false, false));
        let mut alerts = vec![("Damage".to_string(), 1.0)];
        super::warn(&mut alerts);
        super::warn(&mut alerts);
        assert_eq!(alerts, [("Damage".to_string(), 1.0), ("Missile incoming".into(), 5.0)]);
    }
    use sdl3::event::WindowEvent;
    #[test]
    fn queued_presses_are_dropped_but_quit_and_window_kept() {
        assert!(keep_queued(&Sdl::Quit { timestamp: 0 }));
        assert!(keep_queued(&Sdl::Window { timestamp: 0, window_id: 1, win_event: WindowEvent::FocusLost }));
    }
    #[test]
    fn a_win_is_kept_when_the_program_is_closed() {
        let mut c = Career::new("Ann");
        let win = || Some((Score { total: 60.0, ..Default::default() }, vec![]));
        assert!(!keep_win(&mut c, Kind::Single, win()) && !keep_win(&mut c, Kind::Campaign(0), None));
        assert_eq!(c, Career::new("Ann"));
        assert!(keep_win(&mut c, Kind::Campaign(0), win()));
        assert_eq!((c.done, c.ratings.as_slice()), (1, &[60.0][..]));
    }
    #[test]
    fn crashes_become_errors() {
        assert_eq!(guard(|| Ok(())), Ok(()));
        assert!(guard(|| panic!("out of fuel")).unwrap_err().contains("out of fuel"));
    }
    #[test]
    fn the_outside_view_stays_out_of_the_ground() {
        let (behind, inside) = (vec3(0.0, 18.0, 35.0), vec3(0.0, 5.0, 0.0));
        // Clear ground changes nothing.
        assert_eq!(headroom(|_, _| 0.0, behind, inside, 4.0), 0.0);
        // A slope rising behind the tank.
        let slope = |_: f32, z: f32| z * 0.8;
        let up = headroom(slope, behind, inside, 4.0);
        assert!((behind.y + up - slope(0.0, behind.z + 3.0) - 4.0).abs() < 1e-3);
        // A ridge halfway along no longer hides the tank.
        let ridge = |_: f32, z: f32| if (15.0..20.0).contains(&z) { 14.0 } else { 0.0 };
        let eye = behind + Vec3::Y * headroom(ridge, behind, inside, 4.0);
        assert!(eye.lerp(inside, 0.5).y >= 14.0 - 1e-3 && eye.y > behind.y);
    }
}
