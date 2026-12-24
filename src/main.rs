mod hud;
mod render;

use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3, vec4};
use hoverfront::{
    assets::{cach::Archive, jpeg::Tables, model::Model, planet::Planet, scenario::Scenario, source::Source, survey, ui::Atlas},
    input::{Intent, PadState, read_pad, steam_handle},
    sim::{BlastKind, Class, DT, Event, Outcome, WEAPONS, World, forward, right},
    terrain::Terrain,
};
use render::{Batch, Camera, Renderer, Scene, look, perspective};
use sdl3::{event::{Event as Sdl, WindowEvent}, gamepad::Gamepad, keyboard::{Keycode, Scancode}, mouse::MouseButton};
use std::{fs, path::PathBuf, time::Instant};

const HELP: &str = "hoverfront: a native engine that plays from your own copy of the game

  hoverfront import <folder or disc image>   remember where your copy is
  hoverfront missions                        list the missions in it
  hoverfront play [mission] [--window]       play (default: Instant Action)
  hoverfront survey                          show which files are understood

Developer options for play: --shot <file.ppm> --frames <n> --auto --chase";

type Res<T> = Result<T, String>;

fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")).join("hoverfront/source")
}

fn open_copy() -> Res<Source> {
    let p = fs::read_to_string(config()).map_err(|_| "No game copy set yet. Run: hoverfront import <folder or disc image>")?;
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
        _ => { println!("{HELP}"); Ok(()) }
    };
    if let Err(e) = r { eprintln!("{e}"); std::process::exit(1); }
}

fn import(p: Option<&String>) -> Res<()> {
    let p = fs::canonicalize(p.ok_or("Give the folder or disc image to import")?).map_err(|e| e.to_string())?;
    let s = Source::open(&p).map_err(|e| e.to_string())?;
    let planets = s.list().filter(|f| f.0.ends_with(".lcs")).count();
    if planets == 0 { return Err("No planets found there. Install the game first, then import the installed folder.".into()); }
    let c = config();
    fs::create_dir_all(c.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&c, format!("{}\n", p.to_str().ok_or("path is not valid UTF-8")?)).map_err(|e| e.to_string())?;
    println!("Ready: {planets} planets, {} missions. Nothing was copied.", missions(&s).len());
    Ok(())
}

fn missions(s: &Source) -> Vec<String> { s.list().filter(|f| f.0.ends_with(".sce") && !f.0.starts_with("multi")).map(|f| f.0.trim_end_matches(".sce").to_string()).collect() }

/// Archive models that make up a mission object.
fn parts(kind: &str, wreck: bool) -> Vec<String> {
    let base = match kind {
        "MCommand" => "MCC", "UCommand" => "UCC", "TCommand" => "TCC", "MEmperorBase" => "HalonFort0", "TSpaceDef" => "AstDefenceCenter",
        "MTH1" | "UTS1" => return vec![if kind == "MTH1" { "MTH1" } else { "UTS1" }.into()],
        "TProduction" => "Production1", "UIndustrial" => "Processing0", "UVillage" => "Village-1",
        // Ships are modelled in two halves about one origin.
        k if k.ends_with("Spaceship") => return [1, 2].map(|n| format!("{k}-{n}{}", if wreck { "-Wreck" } else { "" })).into(),
        k if k.ends_with("Depot") => return vec![format!("{k}-1{}", if wreck { "-Wreck" } else { "" })],
        k => k,
    };
    vec![format!("{base}{}", if wreck { "-Wreck" } else { "" })]
}

fn play(args: &[String]) -> Res<()> {
    let flag = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1));
    let want = args.first().filter(|a| !a.starts_with("--")).map_or("instant action".into(), |a| a.to_ascii_lowercase());
    let src = open_copy()?;
    let mission = missions(&src).into_iter().find(|m| m.contains(&want)).ok_or(format!("No mission matches '{want}'. Try: hoverfront missions"))?;
    let read = |p: &str| src.read(p).map_err(|e| e.to_string());
    let sce = Scenario::parse(&read(&format!("{mission}.sce"))?)?;
    let planet = Planet::parse(read(&format!("planets/{}.lcs", sce.terrain))?)?;
    let models = Archive::parse(read("3dmodels.dat")?)?;
    let sky = Tables::default().decode(&read(&format!("planets/{}", sce.sky))?)?.ok_or("empty sky image")?;
    let atlas = Atlas::load(&Archive::parse(read("sprites.dat")?)?, &Archive::parse(read("wrapper.dat")?)?)?;
    let start = || World::new(Terrain::from_planet(&planet), sce.clone());
    let mut world = start();
    let gaps = world.unsupported();
    if !gaps.is_empty() { eprintln!("Mission logic not supported yet: {}", gaps.join(", ")); }

    let err = |e: sdl3::Error| e.to_string();
    // Lets Steam's own controller layer stay in charge of the pads it manages.
    sdl3::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0");
    let sdl = sdl3::init().map_err(err)?;
    let video = sdl.video().map_err(err)?;
    let pads = sdl.gamepad().map_err(err)?;
    let attr = video.gl_attr();
    attr.set_context_profile(sdl3::video::GLProfile::Core);
    attr.set_context_version(3, 3);
    attr.set_depth_size(24);
    let mut b = video.window("Hoverfront", 1280, 720);
    b.opengl().resizable().high_pixel_density();
    if !flag("--window") && value("--shot").is_none() { b.fullscreen(); }
    let window = b.build().map_err(|e| e.to_string())?;
    let _ctx = window.gl_create_context().map_err(err)?;
    let _ = video.gl_set_swap_interval(sdl3::video::SwapInterval::VSync);
    // SAFETY: the context created above is current on this thread.
    let gl = unsafe { glow::Context::from_loader_function(|n| video.gl_get_proc_address(n).map_or(std::ptr::null(), |f| f as *const _)) };
    let mut r = Renderer::new(gl)?;
    r.set_terrain(&world.terrain)?;
    r.set_sky(&sky)?;
    r.set_atlas(atlas.size, &atlas.rgba)?;
    for u in &world.units { for wreck in [false, true] { for name in parts(&u.kind, wreck) {
        if r.has_model(&name) || !models.names.contains_key(&name) { continue; }
        r.add_model(&name, &Model::parse(&models, &name).map_err(|e| format!("{name}: {e}"))?)?;
    } } }
    let fog = Vec3::from_array(sce.fog.map(|c| c as f32 / 255.0));
    let scene = Scene { fog, far: 5200.0, light: if fog.length() < 0.6 { 0.8 } else { 1.0 } };

    let mut pad: Option<Gamepad> = None;
    let (mut was, mut paused, mut chase) = (PadState::default(), false, flag("--chase"));
    let mut briefing = (tidy(&sce.description), 10.0f32);
    let (mut primary, mut secondary) = ((String::new(), 0.0f32), (String::new(), 0.0f32));
    let (mut shake, mut acc, mut last) = (0.0f32, 0.0f32, Instant::now());
    let frames: u32 = value("--frames").and_then(|v| v.parse().ok()).unwrap_or(120);
    let mut frame = 0;
    let mut events = sdl.event_pump().map_err(err)?;
    let mut keys = Intent::default();
    let mut prompt_pad = false;
    sdl.mouse().set_relative_mouse_mode(&window, true);

    loop {
        let mut toggle = false;
        let mut restart = false;
        for e in events.poll_iter() {
            match e {
                Sdl::Quit { .. } => return Ok(()),
                Sdl::KeyDown { keycode: Some(k), repeat: false, .. } => { prompt_pad = false; match k {
                    Keycode::Escape if paused => return Ok(()),
                    Keycode::Escape | Keycode::P => toggle = true,
                    Keycode::R => restart = paused || world.outcome != Outcome::Playing,
                    Keycode::I | Keycode::V => chase = !chase,
                    Keycode::T => keys.next_target = true,
                    Keycode::Q => keys.weapon_step = -1,
                    Keycode::E => keys.weapon_step = 1,
                    Keycode::_1 | Keycode::_2 | Keycode::_3 | Keycode::_4 => {
                        // The original's numbers: rockets, rail gun, missiles, plasma.
                        let want = [Keycode::_1, Keycode::_2, Keycode::_3, Keycode::_4].iter().position(|&n| n == k);
                        let p = world.player();
                        if let Some(i) = p.weapons.iter().position(|&w| Some(w) == want) { keys.weapon_step = i as i32 - p.slot as i32; }
                    }
                    _ => {}
                } }
                Sdl::MouseMotion { xrel, yrel, .. } if !paused => keys.aim_delta += vec2(xrel, -yrel) * 0.0022,
                Sdl::GamepadAdded { which, .. } if pad.is_none() => {
                    pad = pads.open(which).ok();
                    if let Some(p) = &pad { eprintln!("Controller: {}{}", p.name().unwrap_or_default(), if steam_handle(p) != 0 { " (through Steam Input)" } else { "" }); }
                }
                Sdl::GamepadRemoved { which, .. } if pad.as_ref().and_then(|p| p.id().ok()) == Some(which) => {
                    pad = pads.gamepads().ok().and_then(|l| l.into_iter().find(|i| *i != which)).and_then(|i| pads.open(i).ok());
                    toggle = !paused;
                }
                // Also covers opening the Steam overlay.
                Sdl::Window { win_event: WindowEvent::FocusLost, .. } if value("--shot").is_none() => toggle = !paused,
                _ => {}
            }
        }
        let k = events.keyboard_state();
        let down = |s| k.is_scancode_pressed(s) as i32 as f32;
        keys.drive = vec2(down(Scancode::D) - down(Scancode::A), down(Scancode::W) - down(Scancode::S)).clamp_length_max(1.0);
        keys.aim_rate = vec2(down(Scancode::Right) - down(Scancode::Left), down(Scancode::Up) - down(Scancode::Down));
        keys.lift = down(Scancode::Space) - down(Scancode::LCtrl);
        let mouse = events.mouse_state();
        keys.fire = mouse.is_mouse_button_pressed(MouseButton::Left);
        keys.precise = mouse.is_mouse_button_pressed(MouseButton::Right);

        let mut intent = keys;
        if let Some(p) = &pad {
            let now = read_pad(p);
            if now != PadState::default() { prompt_pad = true; }
            intent = intent.merge(now.intent(&was));
            toggle |= now.pause && !was.pause;
            if now.camera && !was.camera { chase = !chase; }
            restart |= now.restart && !was.restart && (paused || world.outcome != Outcome::Playing);
            was = now;
        }
        if flag("--auto") { intent = autopilot(&world); }
        (keys.aim_delta, keys.next_target, keys.weapon_step) = (Vec2::ZERO, false, 0);
        if toggle { paused = !paused; sdl.mouse().set_relative_mouse_mode(&window, !paused); }
        if restart { world = start(); paused = false; (briefing.1, primary.1, secondary.1) = (0.0, 0.0, 0.0); sdl.mouse().set_relative_mouse_mode(&window, true); }

        let dt = if value("--shot").is_some() { 1.0 / 60.0 } else { last.elapsed().as_secs_f32().min(0.1) };
        last = Instant::now();
        if !paused { acc += dt; }
        while acc >= DT {
            acc -= DT;
            for e in world.step(&intent) {
                let rumble = match &e {
                    Event::PlayerFired(w) => if WEAPONS[*w].cooldown > 1.0 { (0.5, 0.3, 120) } else { (0.0, 0.25, 50) },
                    Event::PlayerHit(d) => { shake = (shake + d / 40.0).min(1.0); ((0.3 + d / 60.0).min(1.0), 0.4, 180) }
                    Event::Killed(_) => (0.4, 0.0, 200),
                    Event::Message(m) => { primary = (tidy(m), 5.0); continue }
                    Event::Selected(n) => { secondary = (format!("{n} selected"), 2.5); (0.0, 0.12, 30) }
                    Event::Ended(_) => (0.8, 0.8, 500),
                };
                if let Some(p) = &mut pad { let _ = p.set_rumble((rumble.0 * 65535.0) as u16, (rumble.1 * 65535.0) as u16, rumble.2); }
            }
            intent = intent.held_only();
        }
        shake = (shake - dt * 2.5).max(0.0);
        for t in [&mut briefing.1, &mut primary.1, &mut secondary.1] { *t -= dt; }

        let size = window.size_in_pixels();
        let cam = camera(&world, size, chase, shake, intent.precise);
        let mut items = vec![];
        for (list, wreck) in [(&world.units, false), (&world.wrecks, true)] {
            for (i, u) in list.iter().enumerate() {
                if (wreck && u.class == Class::Vehicle) || (!wreck && i == 0 && !chase) { continue; }
                let bank = if u.class == Class::Vehicle { -u.vel.dot(right(u.yaw)) * 0.004 } else { 0.0 };
                let m = Mat4::from_translation(u.pos) * Mat4::from_rotation_y(u.yaw) * Mat4::from_rotation_x(if u.class == Class::Vehicle { u.pitch } else { 0.0 }) * Mat4::from_rotation_z(bank.clamp(-0.4, 0.4));
                items.extend(parts(&u.kind, wreck).into_iter().map(|n| (n, m)));
            }
        }
        let on = |m: &'_ (String, f32)| m.1 > 0.0 && !m.0.is_empty();
        let screen = hud::draw(&atlas, &hud::View {
            world: &world, cam: &cam, size, paused, pad: prompt_pad,
            briefing: on(&briefing).then_some(&briefing.0), primary: on(&primary).then_some(&primary.0), secondary: on(&secondary).then_some(&secondary.0),
        });
        r.draw(size, &cam, &scene, &items, &effects(&world, &cam, &atlas), &screen);
        frame += 1;
        if let Some(f) = value("--shot") && frame >= frames {
            fs::write(f, r.capture(size)).map_err(|e| e.to_string())?;
            return Ok(());
        }
        window.gl_swap_window();
    }
}

/// Mission text carries a few escapes and tags meant for other screens.
fn tidy(s: &str) -> String { s.replace("<br>", " ").replace("\\n", " ").replace("\\/", "/").trim().into() }

/// Test driver: chases the current target, else the waypoint, else ahead.
fn autopilot(w: &World) -> Intent {
    let p = w.player();
    let foe = w.units.iter().find(|u| Some(u.id) == w.target);
    let to = foe.map(|u| u.centre()).or(w.waypoint).map_or(forward(p.yaw, 0.0), |t| t - p.centre());
    let err = to.dot(right(p.yaw)).atan2(to.dot(forward(p.yaw, 0.0)));
    let pitch = (to.y / to.length().max(1.0)).asin() - p.pitch;
    Intent { drive: vec2(0.0, if to.length() > 250.0 { 1.0 } else { 0.0 }), aim_rate: vec2((err * 3.0).clamp(-1.0, 1.0), (pitch * 3.0).clamp(-1.0, 1.0)), fire: foe.is_some() && err.abs() < 0.05 && to.length() < 900.0, ..Default::default() }
}

fn camera(w: &World, size: (u32, u32), chase: bool, shake: f32, precise: bool) -> Camera {
    let p = w.player();
    let mut dir = forward(p.yaw, p.pitch);
    let mut eye = p.pos + vec3(0.0, 4.5, 0.0);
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
    let fov: f32 = if precise { 34.0 } else { 62.0 };
    Camera { eye, view: look(eye, dir.normalize()), proj: perspective(fov.to_radians(), size.0 as f32 / size.1.max(1) as f32, 1.0, 16000.0) }
}

fn effects(w: &World, cam: &Camera, a: &Atlas) -> Batch {
    let mut b = Batch::new(a.white);
    let (r, u) = (cam.view.row(0).truncate(), cam.view.row(1).truncate());
    for s in &w.shots {
        let (len, wide, c) = match s.weapon { 0 => (14.0, 0.6, vec4(1.0, 0.8, 0.4, 0.9)), 1 => (40.0, 0.35, vec4(0.5, 0.9, 1.0, 0.9)), 2 => (22.0, 0.9, vec4(1.0, 0.55, 0.2, 0.9)), _ => (18.0, 3.0, vec4(0.5, 1.0, 0.4, 0.8)) };
        let d = s.vel.normalize();
        let side = d.cross(cam.eye - s.pos).normalize_or(r) * wide;
        b.quad([s.pos + side, s.pos - side, s.pos - side * 0.2 - d * len, s.pos + side * 0.2 - d * len], c);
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
