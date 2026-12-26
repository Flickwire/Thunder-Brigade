//! The main menu, briefings, debriefings and information pages, and the pilot's
//! record, drawn with the original's art in the original's places.
use crate::{Shell, editor::Editor, holo::{self, Desk, Go, Holo, Trouble}, hud::Pen, map, mixer::Audio, nav::{Hands, Nav}, options::{Options, replace, set_aside}, pages::{Inserts, inside, lay}, render::{Batch, Camera, Layers, Renderer, Scene, perspective}, report, saves::{Ratings, Resume, Shelf}, tapes::Reel};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3, vec4};
use sdl3::{event::{Event as Sdl, WindowEvent}, keyboard::Keycode};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}, time::{Duration, Instant}};
use thunder_brigade::{assets::{cach::Archive, page::{BACK, Book, VOICE, What}, scenario::{Bonus, Page, Scenario}, source::Source, ui::Atlas}, shape::{AXES, Stock, placed, sections}, sim::{Score, Standing}};

const RANKS: [&str; 8] = ["Recruit", "Private", "Corporal", "Sergeant", "Lieutenant", "Captain", "Major", "Colonel"];
const SHORT: [&str; 8] = ["Rct.", "Pvt.", "Cpl.", "Sgt.", "Lt.", "Cpt.", "Maj.", "Col."];
/// Medals by the names that mission files use, in the order of their pictures.
const MEDALS: [(&str, &str); 12] = [
    ("CombatI", "Combat Star First Degree"), ("CombatII", "Marksman Combat Star"), ("CombatIII", "Top Shot Combat Star"),
    ("CrossI", "Cross of Gratitude First Degree"), ("CrossII", "Cross of Gratitude Second Degree"), ("CrossIII", "Cross of Gratitude Third Degree"),
    ("HonorI", "Ruby Cross of Honor"), ("HonorII", "Emerald Cross of Honor"), ("HonorIII", "Diamond Cross of Honor"),
    ("Torch", "Torch of Freedom"), ("Claws", "Claws of Steel"), ("Wings", "Angel Wings"),
];

/// The pilot's record, kept between sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Career {
    pub done: usize, pub ratings: Vec<f32>, pub rank: String, pub medals: Vec<String>, pub difficulty: Option<usize>,
    pub name: String,
    /// Rank and number of medals before each mission, for going back to it.
    past: Vec<(String, usize)>,
}

impl Career {
    pub fn new(name: &str) -> Self { Career { name: name.into(), ..Default::default() } }
    fn file() -> PathBuf { crate::player("campaign.json") }
    pub fn exists() -> bool { Self::file().exists() }
    /// Whether nobody has begun a campaign here. One that couldn't be saved is
    /// still under way.
    pub fn unsigned(&self) -> bool { !Self::exists() && *self == Self::default() }
    /// A damaged file is reported, not silently replaced with a new career.
    pub fn load() -> Result<Self, String> { Self::load_from(&Self::file()) }
    fn load_from(file: &Path) -> Result<Self, String> {
        match fs::read(file) { Ok(d) => serde_json::from_slice(&d).map_err(|e| format!("Your campaign record ({}) can't be read: {e}", file.display())), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()), Err(e) => Err(e.to_string()) }
    }
    pub fn save(&self) -> Result<(), String> { self.save_to(&Self::file()) }
    fn save_to(&self, file: &Path) -> Result<(), String> {
        if Self::load_from(file).is_err() {
            set_aside(file).map_err(|e| { eprintln!("{}: {e}", file.display()); "File write error".to_string() })?;
        }
        replace(file, &serde_json::to_vec_pretty(self).unwrap()).map_err(|e| { eprintln!("{}: {e}", file.display()); "File write error".into() })
    }
    pub fn standing(&self) -> Standing { Standing { rating: self.ratings.iter().fold(0.0, |a, b| a + b) / self.ratings.len().max(1) as f32, rank: self.rank_name().into() } }
    pub fn rank_name(&self) -> &str { if self.rank.is_empty() { "Recruit" } else { &self.rank } }
    fn grade(&self) -> usize { RANKS.iter().position(|r| r.eq_ignore_ascii_case(self.rank_name())).unwrap_or(0) }
    /// Short rank and name, as at the top of the Campaign screen.
    pub fn title(&self) -> String { format!("{} {}", SHORT[self.grade()], self.name).trim_end().into() }
    pub fn level(&self) -> usize { self.difficulty.unwrap_or(2).min(4) }
    /// Records a win. Replaying a mission only ever improves its rating.
    pub fn won(&mut self, mission: usize, s: &Score, awards: &[Bonus]) {
        if mission < self.ratings.len() { self.ratings[mission] = self.ratings[mission].max(s.total); }
        else if mission == self.ratings.len() {
            self.ratings.push(s.total);
            // Records from before this was kept have no past to go back to.
            self.past.resize(mission, (self.rank.clone(), self.medals.len()));
            self.past.push((self.rank.clone(), self.medals.len()));
        }
        self.done = self.done.max(mission + 1);
        let at = |r: &str| RANKS.iter().position(|o| o.eq_ignore_ascii_case(r)).unwrap_or(0);
        for a in awards {
            if at(&a.rank) > at(self.rank_name()) { self.rank = a.rank.clone(); }
            if !a.medal.is_empty() && !self.medals.contains(&a.medal) { self.medals.push(a.medal.clone()); }
        }
    }
    /// Whether anything would be lost by starting over.
    pub fn begun(&self) -> bool { self.done > 0 || !self.rank.is_empty() || !self.medals.is_empty() }
    /// Goes back to the last mission, as if it had never been won.
    pub fn step_back(&mut self) {
        if self.done == 0 { return; }
        self.done -= 1;
        self.ratings.truncate(self.done);
        if let Some((rank, medals)) = self.past.get(self.done).cloned() { self.rank = rank; self.medals.truncate(medals); }
        self.past.truncate(self.done);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Single, Campaign(usize) }
/// `resume` is a saved battle to go on with. The campaign has `Ended` once its
/// last debriefing has been read.
pub enum Choice { Play { mission: String, kind: Kind, difficulty: usize, resume: Option<Resume> }, Watch(Box<Reel>), Ended, Quit }

/// What to open the menus on. A scenario may come with a result for the list of
/// the best ones.
pub enum Start { Main, /// A mission's briefing, at one of its pages; for taking pictures.
    Brief(String, usize), /// The scenario editor; for taking pictures.
    Edit(String), List(bool, Option<(f32, f32)>), Debrief { art: String, pages: Vec<Page>, awards: Vec<Bonus>, /// After the campaign's final mission.
    last: bool } }

/// The game's pages, and what the player has open of them.
struct Reader {
    /// A mission's briefing, or its debriefing, which has no mission to start.
    brief: Option<Brief>,
    /// Information pages opened on top, by number.
    open: Vec<usize>, hot: Option<usize>,
    /// What goes over the map, once the page is laid out.
    edge: Option<Batch>,
    /// Recordings still to be played, and when to go on.
    queue: Vec<String>, wait: Instant, told: Option<(usize, usize)>,
}
struct Brief { art: String, pages: Vec<Page>, page: usize, next: Option<(String, Kind)>, awards: Vec<Bonus>, map: Option<map::Brief> }

enum At { Main { pick: usize, dot: Vec2, leave: Option<Instant> }, Holo(Box<Holo>), Read(Box<Reader>), Edit(Box<Editor>) }

/// The mission's own name, from its path.
pub fn short(path: &str) -> String {
    let n = path.rsplit('/').next().unwrap();
    let mut up = true;
    n.chars().map(|c| { let r = if up { c.to_ascii_uppercase() } else { c }; up = !c.is_alphanumeric(); r }).collect()
}

/// The same, with the capitals that its file has.
pub fn title(src: &Source, mission: &str) -> String { src.title(&format!("{mission}.sce")).unwrap_or_else(|| short(mission)) }

/// The single scenarios, the player's own among them.
pub fn singles(src: &Source) -> Vec<String> { crate::missions(src).into_iter().filter(|m| m.starts_with("single player")).collect() }

/// Whether a scenario can be read, and its planet is in the copy.
pub fn playable(src: &Source, mission: &str) -> Result<(), String> {
    let s = Scenario::parse(&src.read(&format!("{mission}.sce")).map_err(|e| e.to_string())?)?;
    src.later(&format!("planets/{}.lcs", s.terrain)).map(|_| ()).map_err(|e| e.to_string())
}

pub fn briefing(src: &Source, mission: &str) -> Result<(Scenario, Vec<Page>), String> {
    let s = Scenario::parse(&src.read(&format!("{mission}.sce")).map_err(|e| e.to_string())?)?;
    let pages = if s.briefing.is_empty() { vec![Page { text: s.description.clone(), ..Default::default() }] } else { s.briefing.clone() };
    Ok((s, pages))
}

pub fn campaign(src: &Source) -> Vec<String> { src.read("campaign.ini").map(|d| String::from_utf8_lossy(&d).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).map(|l| format!("campaign scenarios/{}", l.to_ascii_lowercase())).collect()).unwrap_or_default() }

/// Opens a mission's briefing.
fn brief(src: &Source, mission: &str, kind: Kind) -> Result<At, String> {
    let (s, pages) = briefing(src, mission)?;
    let map = src.read(&format!("planets/{}.lcs", s.terrain)).ok().and_then(|p| map::Brief::new(&s, &pages, p));
    Ok(At::Read(Box::new(Reader::new(Some(Brief { art: s.backdrop, pages, page: 0, next: Some((mission.into(), kind)), awards: vec![], map })))))
}

const INSTANT: &str = "single player scenarios/instant action";

#[allow(clippy::too_many_arguments)]
pub fn run(sh: &mut Shell, src: &Source, wrapper: &Archive, sound: &Audio, career: &mut Career, options: &mut Options, start: Start, trouble: Option<String>) -> Result<Choice, String> {
    let mut trouble: Trouble = trouble.map(|t| (t, false));
    let _gl = sh.context()?;
    let mut r = Renderer::new(sh.gl())?;
    let book = Book::parse(wrapper)?;
    let (missions, shelf, mut ratings) = (campaign(src), Shelf::open(), Ratings::load());
    let list = singles(src);
    if !list.contains(&options.scenario) && let Some(m) = list.first() { options.scenario = m.clone(); }
    let mut desk = Desk { src, career, options, missions: &missions, singles: list, shelf: &shelf, ratings: &mut ratings };
    let last = matches!(start, Start::Debrief { last: true, .. });
    let home = |pick: usize| At::Main { pick, dot: ROWS[pick], leave: None };
    let mut at = match start {
        Start::Main => home(0),
        Start::Brief(mission, n) => { let mut b = brief(src, &mission, Kind::Single)?; if let At::Read(r) = &mut b && let Some(b) = &mut r.brief { b.page = n.min(b.pages.len() - 1); } b }
        Start::Edit(mission) => At::Edit(Box::new(Editor::open(src, &mission)?)),
        Start::List(true, _) => At::Holo(Box::new(Holo::campaign(&desk))),
        Start::List(_, best) => At::Holo(Box::new(Holo::scenario(&desk, best))),
        Start::Debrief { art, pages, awards, .. } => At::Read(Box::new(Reader::new(Some(Brief { art, pages, page: 0, next: None, awards, map: None })))),
    };
    sound.engine(None);
    sound.pause(false);
    sound.levels(desk.options);
    let mut tune = 0;
    sh.sdl.mouse().set_relative_mouse_mode(&sh.window, false);
    let typing = sh.video.text_input();
    let mut hidden = false;
    let mut hands = Hands::new(sh.read_pad(&mut Default::default()));
    let (mut loaded, mut atlas, mut models) = ((vec![], 0), None::<Atlas>, std::collections::HashMap::<String, (f32, f32, f32, f32)>::new());
    let mut chart = map::Chart::new(&r)?;
    let (mut frame, mut clock, begun) = (0, Instant::now(), Instant::now());
    loop {
        // One screen's art at a time keeps the picture memory small.
        let art = at.pictures(&book, wrapper);
        let size = sh.window.size_in_pixels();
        let s = size.1.div_ceil(480) as usize;
        if loaded != (art.clone(), s) {
            let mut a = Atlas::pictures(wrapper, &art.iter().map(String::as_str).collect::<Vec<_>>(), s)?;
            r.set_atlas(a.size, &a.take_pixels())?;
            (atlas, loaded) = (Some(a), (art, s));
        }
        let a = atlas.as_ref().unwrap();
        let want = if matches!(&at, At::Read(p) if p.brief.is_some()) { 3 } else { 2 };
        if tune != want { tune = want; sound.music(crate::track(src, want)); }

        let mut nav = Nav::default();
        for e in sh.events.poll_iter() {
            hands.event(&mut nav, &e, &sh.window);
            sh.pads.event(&e);
            match e {
                Sdl::Quit { .. } => return Ok(Choice::Quit),
                Sdl::Window { win_event: WindowEvent::FocusLost, .. } => hands.held = false,
                _ => {}
            }
        }
        // With none connected, nothing is held.
        let pad = sh.read_pad(&mut hands.was).unwrap_or_default();
        hands.pad(&mut nav, pad);
        // A message has the input to itself until it's put away.
        let (nav, real) = if trouble.is_some() { (Nav::default(), nav) } else { (nav, Nav::default()) };
        let dt = clock.elapsed().as_secs_f32().min(0.1);
        clock = Instant::now();

        // The original's whole screen is in sight, in the middle of wider ones.
        let fit = (size.0 as f32 / 640.0).min(size.1 as f32 / 480.0);
        let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s: fit, dx: (size.0 as f32 / fit - 640.0) / 2.0, dy: (size.1 as f32 / fit - 480.0) / 2.0 };
        let click = |t: &str| sound.play(t, 0.6);
        let mut go: Option<At> = None;
        let mut play: Option<(String, Kind, Option<Resume>)> = None;
        let mut reel = None;
        let (mut model, mut asks, mut over) = (None, false, None);
        match &mut at {
            At::Main { pick, dot, leave } => {
                // This picture has nothing at its edges, so it can fill the screen.
                let k = (size.0 as f32 / 640.0).max(size.1 as f32 / 480.0);
                (d.s, d.dx, d.dy) = (k, (size.0 as f32 / k - 640.0) / 2.0, (size.1 as f32 / k - 480.0) / 2.0);
                d.frame("MainScreenBackground", 0, Vec2::ZERO, Vec4::ONE);
                let old = *pick;
                let mut chosen = nav.ok;
                if leave.is_none() {
                    if nav.y != 0 { *pick = (*pick as i32 + nav.y).rem_euclid(6) as usize; if *pick == MULTIPLAYER { *pick = (*pick as i32 + nav.y) as usize; } }
                    let p = hands.at / k - vec2(d.dx, d.dy);
                    if nav.moved { *pick = ROWS.iter().take(5).position(|r| p.y < r.y + 21.0).unwrap_or(5); }
                    chosen |= nav.click;
                    if let Some(i) = [Keycode::T, Keycode::I, Keycode::C, Keycode::S, Keycode::M, Keycode::E].iter().position(|k| Some(*k) == nav.key) { *pick = i; chosen = true; }
                    if *pick != old { click("WrapperMenuMove"); }
                }
                // The dot glides to the choice.
                let way = ROWS[*pick] - *dot;
                *dot += way.clamp_length_max(dt * 600.0);
                d.frame("LaserDot", 0, *dot, Vec4::ONE);
                for i in 0..6 { d.part("MainScreenText", vec2(205.0, 94.0 + i as f32 * 34.0), [0.0, i as f32 * 34.0, 293.0, 34.0], vec4(1.0, 1.0, 1.0, if i == MULTIPLAYER { 0.4 } else { 1.0 })); }
                if leave.is_none() && chosen && *pick != MULTIPLAYER { click("WrapperMainSelect"); *leave = Some(Instant::now()); }
                if leave.is_some_and(|t| t.elapsed() >= Duration::from_millis(800)) {
                    match *pick {
                        0 => play = Some(("training".into(), Kind::Single, None)),
                        1 => play = Some((INSTANT.into(), Kind::Single, None)),
                        2 => go = Some(At::Holo(Box::new(Holo::campaign(&desk)))),
                        3 => go = Some(At::Holo(Box::new(Holo::scenario(&desk, None)))),
                        _ => return Ok(Choice::Quit),
                    }
                }
            }
            At::Holo(h) => {
                backdrop(&mut d, "HoloScreen", size);
                d.frame("HoloAnim", (begun.elapsed().as_secs_f32() * 15.0) as usize % a.frames("HoloAnim").len().max(1), Vec2::ZERO, Vec4::ONE);
                let next = h.run(&mut d, &nav, &hands, &mut desk, &click);
                h.trouble(&mut d, &nav, &hands);
                asks = h.asks();
                match next {
                    None => {}
                    Some(Go::Main) => go = Some(home(if h.campaign { 2 } else { 3 })),
                    Some(Go::Decorations) => go = Some(At::Read(Box::new(Reader { open: book.find("Decorations").into_iter().collect(), ..Reader::new(None) }))),
                    Some(Go::Brief(i)) => match brief(src, &missions[i], Kind::Campaign(i)) { Ok(b) => go = Some(b), Err(e) => trouble = unreadable(&e) },
                    Some(Go::Edit(m)) => match playable(src, &m).and_then(|_| Editor::open(src, &m)) { Ok(e) => go = Some(At::Edit(Box::new(e))), Err(e) => trouble = unreadable(&e) },
                    Some(Go::Watch(r)) => reel = Some(r),
                    Some(Go::Play(m)) => play = Some((m, Kind::Single, None)),
                    Some(Go::Battle(c, r)) => play = Some((r.battle.mission.clone(), c.map_or(Kind::Single, Kind::Campaign), Some(r))),
                }
            }
            At::Edit(e) => {
                backdrop(&mut d, "ScenarioEditorBackground", size);
                // The last scenario that was saved or opened there is selected.
                if let Some(name) = e.run(&mut d, &book, &nav, &hands, src, dt, desk.options.access.colors, &click) {
                    if let Some(m) = singles(src).into_iter().find(|m| title(src, m).to_lowercase() == name.to_lowercase()) { desk.options.scenario = m; desk.options.save(); }
                    go = Some(At::Holo(Box::new(Holo::scenario(&desk, None))));
                }
                asks = e.typing();
            }
            At::Read(p) => {
                let next = p.run(&mut d, &book, &nav, &hands, desk.career, desk.options, size, &click);
                over = p.over(&mut d);
                p.speak(src, &book, sound, desk.options.read_aloud);
                model = p.model(&book);
                match next {
                    None => {}
                    Some(Turn::Leave) => { sound.say(None); go = Some(At::Holo(Box::new(Holo::campaign(&desk)))); }
                    Some(Turn::On) => {
                        sound.say(None);
                        match p.brief.as_mut().and_then(|b| b.next.take()) {
                            Some((m, k)) => play = Some((m, k, None)),
                            // A debriefing leads to the next mission.
                            None if last => return Ok(Choice::Ended),
                            None if p.brief.is_some() && desk.career.done < missions.len() => match brief(src, &missions[desk.career.done], Kind::Campaign(desk.career.done)) { Ok(b) => go = Some(b), Err(e) => (go, trouble) = (Some(At::Holo(Box::new(Holo::campaign(&desk)))), unreadable(&e)) },
                            None => go = Some(At::Holo(Box::new(Holo::campaign(&desk)))),
                        }
                    }
                }
            }
        }
        holo::trouble(&mut trouble, &mut d, &real, &hands);
        // The editor draws a pointer of its own for a controller.
        let hide = matches!(&at, At::Edit(e) if e.pointing());
        if hide != hidden { sh.sdl.mouse().show_cursor(!hide); hidden = hide; }
        if asks != typing.is_active(&sh.window) { if asks { typing.start(&sh.window) } else { typing.stop(&sh.window) } }

        // A model turns in front of the page, so the page goes far behind it.
        let none = Batch::new(a.white);
        let mut cam = Camera { eye: Vec3::ZERO, view: Mat4::IDENTITY, proj: Mat4::IDENTITY };
        let (mut items, mut behind) = (vec![], None);
        if let Some((name, at)) = model {
            let (wide, rise, ..) = load(&mut r, src, &mut models, &name)?;
            if wide > 0.0 {
                let (w, h) = (size.0 as f32, size.1 as f32);
                let mid = (vec2(at[0] + at[2] / 2.0 + d.dx, at[1] + at[3] / 2.0 + d.dy) * fit / vec2(w, h) * 2.0 - Vec2::ONE) * vec2(1.0, -1.0);
                let dist = wide * 3.4;
                let view = Mat4::from_rotation_x(0.105) * Mat4::from_translation(Vec3::Y * dist * -0.105);
                let scale = vec3(at[2] * fit / w, at[3] * fit / h, 1.0);
                let proj = Mat4::from_translation(mid.extend(0.0)) * Mat4::from_scale(scale) * perspective(0.628, at[2] / at[3], dist * 0.1, dist * 4.0);
                cam = Camera { eye: Vec3::Y * dist * 0.105, view, proj };
                items = turning(name, dist, rise, begun.elapsed().as_secs_f32());
                behind = Some(d.b.sent_back((cam.proj * cam.view).inverse(), size));
            }
        }
        let front = if behind.is_some() { &none } else { &d.b };
        let laid = (d.s, d.dx, d.dy);
        r.draw(size, &cam, &studio(), None, &items, &Layers { fx: behind.as_ref().unwrap_or(&none), glass: &none, hud: front })?;
        // The map, and the edge of its frame.
        if let (Some((page, edge)), At::Read(p)) = (&over, &mut at) && let Some(m) = p.brief.as_mut().and_then(|b| b.map.as_mut()) {
            m.draw(&r, &mut chart, a, size, MAP, laid, *page, dt, desk.options.access.colors)?;
            r.over(size, edge, [0, 0, size.0 as i32, size.1 as i32]);
        }
        if let At::Edit(e) = &mut at {
            e.over(&r, &mut chart, a, size, laid)?;
            // A window's model goes over the map, in a frame of its own.
            if let Some((name, at)) = e.model() {
                let (wide, rise, mid, tall) = load(&mut r, src, &mut models, &name)?;
                let (s, dx, dy) = laid;
                let [x, y, w, h] = [(at[0] + dx) * s, (at[1] + dy) * s, at[2] * s, at[3] * s].map(|v| v.round() as i32);
                if wide > 0.0 && w > 0 && h > 0 {
                    // As on a page, but the picture is only the middle of the view.
                    // Far enough for a tall building to fit too.
                    let dist = (wide * 3.4).max(tall * 3.4);
                    let view = Mat4::from_rotation_x(0.105) * Mat4::from_translation(Vec3::Y * dist * -0.105);
                    let proj = perspective(2.0 * (0.314f32.tan() * at[3] / 240.0).atan(), at[2] / at[3], dist * 0.1, dist * 4.0);
                    let cam = Camera { eye: Vec3::Y * dist * 0.105, view, proj };
                    let mut picture = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s, dx: 0.0, dy: 0.0 };
                    picture.frame("ModelBackground", 0, Vec2::ZERO, Vec4::ONE);
                    let behind = picture.b.sent_back((cam.proj * cam.view).inverse(), (w as u32, h as u32));
                    let none = Batch::new(a.white);
                    r.port = Some([x, size.1 as i32 - y - h, w, h]);
                    // A building's origin is at its foot, and the picture's middle is for its middle.
                    let mut items = turning(name, dist, rise, begun.elapsed().as_secs_f32());
                    if mid > tall / 4.0 { for i in &mut items { i.1 = Mat4::from_translation(Vec3::Y * -mid) * i.1; } }
                    r.draw(size, &cam, &studio(), None, &items, &Layers { fx: &behind, glass: &none, hud: &none })?;
                    r.port = None;
                }
            }
        }
        frame += 1;
        if let Some(f) = &sh.shot && frame >= 3 && !matches!(&at, At::Edit(e) if !e.ready()) && (over.is_none() || matches!(&at, At::Read(p) if p.brief.as_ref().and_then(|b| b.map.as_ref()).is_none_or(|m| m.ready()))) { fs::write(f, r.capture(size)).map_err(|e| e.to_string())?; return Ok(Choice::Quit); }
        sh.window.gl_swap_window();
        if let Some(r2) = reel {
            typing.stop(&sh.window);
            loading(sh, &mut r, wrapper)?;
            return Ok(Choice::Watch(r2));
        }
        if let Some((mission, kind, resume)) = play {
            typing.stop(&sh.window);
            loading(sh, &mut r, wrapper)?;
            let difficulty = match (&resume, kind) { (Some(r), _) => r.battle.difficulty, (_, Kind::Campaign(_)) => desk.career.level(), _ if mission == INSTANT => 0, _ if mission == "training" => 2, _ => desk.options.difficulty };
            return Ok(Choice::Play { mission, kind, difficulty, resume });
        }
        if let Some(n) = go { at = n; }
    }
}

/// How a model on a page is lit.
fn studio() -> Scene { Scene { fog: Vec3::ZERO, fade: (1e6, 2e6), light: 0.4, time: 0.0, beam: false, studio: true, lamps: vec![] } }

/// Gets a model ready for a page, and gives its radius, how far it rises, and
/// the height of its middle and of all of it.
fn load(r: &mut Renderer, src: &Source, models: &mut std::collections::HashMap<String, (f32, f32, f32, f32)>, name: &str) -> Result<(f32, f32, f32, f32), String> {
    if let Some(m) = models.get(name) { return Ok(*m); }
    let store = Archive::parse(src.read("3dmodels.dat").map_err(|e| e.to_string())?)?;
    let mut stock = Stock::default();
    stock.add(&store, name, side(name))?;
    for (n, m) in &stock.0 { r.add_model(n, m)?; }
    let rise = stock.rise(name, side(name));
    let (set, up) = (sections(name, side(name)), |n: &str, z: fn(&thunder_brigade::assets::model::Model) -> f32| stock.0.get(n).map_or(0.0, z));
    let (low, high) = if set.is_empty() { (up(name, |m| m.min.z), up(name, |m| m.max.z)) } else { (0.0, set.iter().map(|s| rise + up(s.model, |m| m.max.z)).fold(0.0, f32::max)) };
    let m = (stock.shape(name, side(name)).radius, rise, (low + high) / 2.0, high - low);
    models.insert(name.into(), m);
    Ok(m)
}

/// The model's parts, `dist` away and turned as far as `time` has it.
fn turning(name: String, dist: f32, rise: f32, time: f32) -> Vec<(String, Mat4, [f32; 3])> {
    let turn = Mat4::from_translation(vec3(0.0, 0.0, -dist)) * Mat4::from_rotation_y(time * 0.6);
    let set = sections(&name, side(&name));
    if set.is_empty() { vec![(name, turn * AXES, [0.0; 3])] } else { set.iter().map(|s| (s.model.to_string(), turn * Mat4::from_translation(Vec3::Y * rise) * placed(s), [0.0; 3])).collect() }
}

/// For a file that a screen can't do without; what's wrong with it is logged.
pub fn unreadable(e: &str) -> Trouble { eprintln!("{e}"); Some(("File read error".into(), false)) }

/// Where briefings have their map.
const MAP: [f32; 4] = [41.0, 57.0, 310.0, 382.0];
/// Where the dot stands for each line of the main menu, and the one that isn't
/// here yet.
const ROWS: [Vec2; 6] = [vec2(210.0, 109.0), vec2(210.0, 141.0), vec2(210.0, 176.0), vec2(210.0, 210.0), vec2(210.0, 244.0), vec2(210.0, 278.0)];
const MULTIPLAYER: usize = 4;

fn side(kind: &str) -> u8 { match kind.as_bytes().first() { Some(b'M') => 1, Some(b'T') => 2, _ => 0 } }

/// Shown while a battle loads.
fn loading(sh: &Shell, r: &mut Renderer, wrapper: &Archive) -> Result<(), String> {
    let size = sh.window.size_in_pixels();
    let mut a = Atlas::pictures(wrapper, &["LoadingBackground", "LoadingText", "LaserDot"], size.1.div_ceil(480) as usize)?;
    r.set_atlas(a.size, &a.take_pixels())?;
    let k = (size.0 as f32 / 640.0).max(size.1 as f32 / 480.0);
    let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a: &a, s: k, dx: (size.0 as f32 / k - 640.0) / 2.0, dy: (size.1 as f32 / k - 480.0) / 2.0 };
    d.frame("LoadingBackground", 0, Vec2::ZERO, Vec4::ONE);
    d.frame("LaserDot", 0, vec2(275.0, 331.0), Vec4::ONE);
    d.frame("LoadingText", 0, Vec2::ZERO, Vec4::ONE);
    let none = Batch::new(a.white);
    r.draw(size, &Camera { eye: Vec3::ZERO, view: Mat4::IDENTITY, proj: Mat4::IDENTITY }, &Scene { fog: Vec3::ZERO, fade: (0.0, 1.0), light: 1.0, time: 0.0, beam: false, studio: false, lamps: vec![] }, None, &[], &Layers { fx: &none, glass: &none, hud: &d.b })?;
    sh.window.gl_swap_window();
    Ok(())
}

/// A whole-screen picture. Wider screens show a dim, larger copy at the sides,
/// except for landscapes, which fill the screen.
fn backdrop(d: &mut Pen, name: &str, size: (u32, u32)) {
    let Some(f) = d.a.frames(name).first().copied() else { return };
    let (w, h) = (size.0 as f32, size.1 as f32);
    let k = (w / 640.0).max(h / 480.0);
    let land = name.ends_with("Bkgr");
    d.b.image((w - 640.0 * k) / 2.0, (h - 480.0 * k) / 2.0, 640.0 * k, 480.0 * k, f.uv, if land { Vec4::ONE } else { vec4(0.35, 0.35, 0.35, 1.0) });
    if !land { d.frame(name, 0, Vec2::ZERO, Vec4::ONE); }
}

impl At {
    fn pictures(&self, book: &Book, wrapper: &Archive) -> Vec<String> {
        let mut v: Vec<String> = match self {
            At::Main { .. } => ["MainScreenBackground", "MainScreenText", "LaserDot", "GameDoneButton"].map(Into::into).into(),
            At::Edit(e) => e.pictures(),
            At::Holo(_) => ["HoloScreen", "HoloAnim", "HoloSBUpArrow", "HoloSBDownArrow", "HoloSBVerThumb", "HoloExit", "GameDoneButton"].map(Into::into).into(),
            At::Read(p) => {
                let mut v = vec!["BackButton".to_string(), "MoreButton".into(), "StartButton".into(), "NextButton".into(), "GameDoneButton".into()];
                if let Some(b) = &p.brief { v.extend([b.art.clone(), "MapBitmaps".into()]); }
                if let Some(p) = p.page(book) { for e in &book.pages[p].elements { match &e.what { What::Picture(n, _) => v.push(n.clone()), What::Medals => v.extend(["Medals", "RankBadge", "LoRankCap", "HiRankCap1", "HiRankCap2", "HiRankCap3"].map(Into::into)), _ => {} } } }
                v
            }
        };
        v.retain(|n| wrapper.names.contains_key(n));
        v.sort();
        v.dedup();
        v
    }
}

/// How a reader leaves the pages.
enum Turn { Leave, On }

impl Reader {
    fn new(brief: Option<Brief>) -> Self { Reader { brief, open: vec![], hot: None, edge: None, queue: vec![], wait: Instant::now(), told: None } }

    /// The page to show, by number.
    fn page(&self, book: &Book) -> Option<usize> { self.open.last().copied().or_else(|| book.find(if self.brief.as_ref()?.next.is_some() { "Briefing" } else { "Debriefing" })) }

    /// The turning model on the page: its name, and where it stands.
    fn model(&self, book: &Book) -> Option<(String, [f32; 4])> { book.pages[self.page(book)?].elements.iter().find_map(|e| if let What::Model(m) = e.what { Some((book.models.get(m)?.clone(), e.at)) } else { None }) }

    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, d: &mut Pen, book: &Book, nav: &Nav, hands: &Hands, career: &Career, options: &mut Options, size: (u32, u32), click: &dyn Fn(&str)) -> Option<Turn> {
        let Some(number) = self.page(book) else { return Some(Turn::Leave) };
        let page = &book.pages[number];
        let mut fill = Inserts::new();
        // The buttons that turn the pages of a briefing: a picture, where, and by
        // how much, or 0 to go on from the last page.
        let mut turns: Vec<(&str, [f32; 4], i32)> = vec![];
        if let Some(b) = &self.brief && self.open.is_empty() {
            let p = &b.pages[b.page];
            fill = report::awards(book, &p.text, if b.page == 0 { &b.awards } else { &[] });
            fill.insert(31, book.text(&p.text));
            backdrop(d, if d.a.frames(&b.art).is_empty() { "HoloScreen" } else { &b.art }, size);
        } else if let Some(b) = &self.brief { backdrop(d, &b.art, size); }
        let l = lay(book, page, d.a, &fill);
        for (i, e) in page.elements.iter().enumerate() {
            let r = l.rect(i).unwrap();
            match &e.what {
                What::Picture(n, _) if r[2] >= 640.0 => backdrop(d, n, size),
                What::Turn => if let Some(b) = &self.brief {
                    let w = |n: &str| d.a.frames(n).first().map_or(0.0, |f| f.w);
                    if b.page > 0 { turns.push(("BackButton", [r[0], r[1], w("BackButton"), r[3]], -1)); }
                    let (n, by) = if b.page + 1 < b.pages.len() { ("MoreButton", 1) } else if b.next.is_some() { ("StartButton", 0) } else { ("NextButton", 0) };
                    turns.push((n, [r[0] + r[2] - w(n), r[1], w(n), r[3]], by));
                },
                _ => {}
            }
        }
        // Links come first when moving through a page with keys or a controller.
        let p = hands.at / d.s - vec2(d.dx, d.dy);
        let n = l.spots.len();
        let over = turns.iter().position(|t| inside(t.1, p)).map(|i| n + i).or_else(|| l.spot(p));
        if nav.moved { self.hot = over; }
        else if nav.y != 0 { let all = (n + turns.len()) as i32; self.hot = (all > 0).then(|| self.hot.map_or(if nav.y > 0 { 0 } else { all - 1 }, |h| (h as i32 + nav.y).rem_euclid(all)) as usize); }
        self.hot = self.hot.filter(|h| *h < n + turns.len());
        let plain = |n: &str| page.elements.iter().any(|e| matches!(&e.what, What::Picture(p, _) if p == n));
        // The map is drawn between what stands before it on the page and after.
        let map = page.elements.iter().position(|e| e.what == What::Map).map_or(page.elements.len(), |i| i + 1);
        l.draw(d, book, page, 0..map, Vec2::ZERO, self.hot, hands.held, options.read_aloud);
        let mut edge = Pen { b: Batch::new(d.a.white), glass: Batch::new(d.a.white), ..*d };
        l.draw(&mut edge, book, page, map..page.elements.len(), Vec2::ZERO, self.hot, hands.held, options.read_aloud);
        self.edge = (map < page.elements.len()).then_some(edge.b);
        for (i, t) in turns.iter().enumerate() { d.frame(t.0, (self.hot == Some(n + i)) as usize * (1 + hands.held as usize), vec2(t.1[0], t.1[1]), Vec4::ONE); }
        if page.elements.iter().any(|e| e.what == What::Medals) { medals(d, career, p); }

        // Keys, as the original has them: Enter starts, Escape leaves, and the
        // arrows turn pages.
        let find = |to: &dyn Fn(i32) -> bool| l.spots.iter().find(|s| to(s.link)).map(|s| s.link);
        let mut link = None;
        let mut turn = None;
        let mut pick = |h: usize| if h < n { link = Some(l.spots[h].link) } else { turn = Some(turns[h - n].2) };
        if nav.click { if let Some(h) = over { pick(h); } }
        else if nav.ok && let Some(h) = self.hot { pick(h); }
        else if nav.ok && hands.pad && let Some(t) = turns.last() { turn = Some(t.2); }
        else if nav.ok { link = find(&|l| l == START || l == NEXT_MISSION); }
        else if nav.back || nav.erase > 0 { link = Some(if self.open.is_empty() { LEAVE } else { BACK }); }
        else if nav.x > 0 { turn = turns.iter().find(|t| t.2 > 0).map(|t| t.2); if turns.is_empty() { link = find(&|l| (0..BACK).contains(&l)).filter(|_| page.elements.iter().any(|e| matches!(&e.what, What::Picture(n, Some(_)) if n.ends_with("More")))); } }
        else if nav.x < 0 { turn = turns.iter().find(|t| t.2 < 0).map(|t| t.2); if turns.is_empty() && plain("BriefBackButton") { link = Some(BACK); } }
        if let Some(by) = turn {
            if by == 0 { click("WrapperMainSelect"); return Some(Turn::On); }
            click("WrapperMenuMove");
            let b = self.brief.as_mut().unwrap();
            b.page = (b.page as i32 + by) as usize;
            self.hot = None;
        }
        match link? {
            LEAVE => { click("WrapperMenuBack"); return Some(Turn::Leave); }
            START | NEXT_MISSION => { click("WrapperMainSelect"); return Some(Turn::On); }
            VOICE => { options.read_aloud = !options.read_aloud; options.save(); click("WrapperMenuSelect"); self.told = None; }
            to if to >= BACK => {
                click("WrapperMenuBack");
                for _ in BACK..=to { self.open.pop(); }
                self.hot = None;
                if self.open.is_empty() && self.brief.is_none() { return Some(Turn::Leave); }
            }
            to if (0..book.pages.len() as i32).contains(&to) => { click("WrapperMenuSelect"); self.open.push(to as usize); self.hot = None; }
            _ => {}
        }
        None
    }

    /// The briefing's page, and what goes over its map. Without a map it's drawn
    /// with the rest.
    fn over(&mut self, d: &mut Pen) -> Option<(usize, Batch)> {
        let edge = self.edge.take()?;
        let b = self.brief.as_ref()?;
        if b.map.is_some() { return Some((b.page, edge)); }
        d.b.join(edge);
        None
    }

    /// Plays the page's recordings, one after another, a moment after it opens.
    fn speak(&mut self, src: &Source, book: &Book, sound: &Audio, on: bool) {
        let now = (self.open.len() * 1000 + self.open.last().copied().unwrap_or(0), self.brief.as_ref().map_or(0, |b| b.page));
        if self.told != Some(now) {
            self.told = Some(now);
            sound.say(None);
            self.wait = Instant::now() + Duration::from_secs(1);
            self.queue.clear();
            if let Some(p) = self.open.last() { self.queue.extend(book.pages[*p].elements.iter().filter_map(|e| if let What::Voice(v) = e.what { book.voices.get(v).cloned() } else { None })); }
            else if let Some(b) = &self.brief {
                let p = &b.pages[b.page];
                let own = [p.voice.clone()];
                let more: Vec<String> = if b.page == 0 { b.awards.iter().map(|a| a.voice.clone()).collect() } else { vec![] };
                // Awards are read first if their text comes first.
                if p.text.trim_start().starts_with("<usertext") { self.queue.extend(more.into_iter().chain(own)); } else { self.queue.extend(own.into_iter().chain(more)); }
            }
            self.queue.retain(|v| !v.is_empty());
            if !on { self.queue.clear(); }
        }
        if !self.queue.is_empty() && Instant::now() >= self.wait && !sound.talking() { let v = self.queue.remove(0); sound.say(src.later(&format!("voiceover/{v}")).ok()); }
    }
}

// What a briefing's own buttons do; `page` has the rest.
const LEAVE: i32 = -1;
const START: i32 = -2;
const NEXT_MISSION: i32 = -3;

fn medals(d: &mut Pen, c: &Career, at: Vec2) {
    let grade = c.grade();
    d.frame(["LoRankCap", "LoRankCap", "LoRankCap", "LoRankCap", "LoRankCap", "HiRankCap1", "HiRankCap2", "HiRankCap3"][grade], 0, Vec2::ZERO, Vec4::ONE);
    d.frame("RankBadge", grade, Vec2::ZERO, Vec4::ONE);
    let mut say = (at.x > 340.0 && at.y > 270.0 || inside([312.0, 395.0, 171.0, 79.0], at)).then(|| format!("{} {}", RANKS[grade], c.name));
    for (i, m) in c.medals.iter().filter_map(|m| MEDALS.iter().position(|k| k.0.eq_ignore_ascii_case(m))).enumerate().take(12) {
        let p = vec2((i % 4) as f32 * 76.0 + 46.0, (i / 4) as f32 * 115.0 + 85.0);
        d.frame("Medals", m, p, Vec4::ONE);
        if inside([p.x, p.y, 72.0, 95.0], at) { say = Some(MEDALS[m].1.into()); }
    }
    if let Some(t) = say { d.aligned("SmallFont", 196.0, 64.0, 0.5, t.trim_end(), Vec4::ONE); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prize(rank: &str, medal: &str) -> Bonus { Bonus { rank: rank.into(), medal: medal.into(), ..Default::default() } }
    fn score(t: f32) -> Score { Score { total: t, ..Default::default() } }
    #[test]
    fn missions_have_readable_names() { assert_eq!(short("campaign scenarios/l-brus peace talks"), "L-Brus Peace Talks"); }
    #[test]
    fn careers_only_improve() {
        let mut c = Career::default();
        c.won(0, &score(80.0), &[prize("Private", "")]);
        c.won(1, &score(120.0), &[prize("Captain", "Wings")]);
        c.won(0, &score(40.0), &[prize("Private", "Wings")]);
        assert_eq!((c.done, c.rank_name(), c.medals.len(), c.standing().rating), (2, "Captain", 1, 100.0));
    }
    #[test]
    fn going_back_undoes_the_last_mission() {
        let mut c = Career { name: "Ann".into(), ..Default::default() };
        assert_eq!(c.title(), "Rct. Ann");
        c.won(0, &score(80.0), &[prize("Private", "Torch")]);
        let before = c.clone();
        c.won(1, &score(20.0), &[prize("Captain", "Wings")]);
        assert_eq!((c.title().as_str(), c.past.len()), ("Cpt. Ann", 2));
        c.step_back();
        assert_eq!(c, before);
        c.step_back();
        c.step_back();
        assert_eq!((c.done, c.rank_name(), c.medals.len()), (0, "Recruit", 0));
    }
    #[test]
    fn records_that_cant_be_saved_or_read_are_reported() {
        let dir = std::env::temp_dir().join(format!("thunder-brigade-career-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, c) = (dir.join("campaign.json"), Career::new("Ann"));
        fs::write(&file, "half a rec").unwrap();
        assert!(Career::load_from(&file).is_err());
        c.save_to(&file).unwrap();
        assert_eq!(fs::read(dir.join("campaign.damaged1")).unwrap(), b"half a rec");
        // A file where the folder should be can't be written to.
        assert!(c.save_to(&file.join("campaign.json")).is_err());
        fs::remove_file(&file).unwrap();
        c.save_to(&file).unwrap();
        assert_eq!(Career::load_from(&file), Ok(c));
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn records_from_older_versions_still_load() {
        let mut c: Career = serde_json::from_str(r#"{"done": 3, "ratings": [90.0, 80.0, 70.0], "rank": "Corporal", "medals": ["Torch"], "difficulty": 1}"#).unwrap();
        assert_eq!((c.title().as_str(), c.level(), c.standing().rating), ("Cpl.", 1, 80.0));
        // Nothing is known of what came before, so rank and medals stay.
        c.step_back();
        assert_eq!((c.done, c.ratings.len(), c.rank_name(), c.medals.len()), (2, 2, "Corporal", 1));
        c.won(2, &score(50.0), &[prize("Sergeant", "Wings")]);
        c.step_back();
        assert_eq!((c.rank_name(), c.medals.len()), ("Corporal", 1));
    }
}
