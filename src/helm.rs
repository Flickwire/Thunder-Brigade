//! Between the player's hands and the battle: keys and buttons, the menu bar and
//! its windows, saving, and the report at the end.
use crate::{Shell, bar::{Ask, Dials, Front, State, Window}, binds::Raw, hud::Pen, map::Map, menu::{Career, Kind, short}, mixer::Audio, nav::{Hands, Nav}, options::{Access, Act, Detail, KEYS_TAPE, Layout, Options, PAD_TAPE, tape_act}, report::{self, Extra}, saves::{Battle, Head, Ratings, Resume, Shelf, sum}, tapes::{self, Item, Rack, Reel}};
use glam::{Vec2, vec2};
use sdl3::event::Event as Sdl;
use thunder_brigade::{assets::{page::Book, scenario::Bonus, source::Source}, input::{Intent, PadState, aim_curve, deadzone}, training::{Need, Training}, sim::{Doing, Outcome, Score, World}};

/// The battle at hand, as the menus or a save asked for it.
pub struct Sortie { pub mission: String, pub kind: Kind, pub difficulty: usize, pub career: Career, pub resume: Option<Resume>,
    /// A recording to watch instead of fighting.
    pub reel: Option<Reel> }

/// What is left for the battle itself to do.
pub enum Deed {
    Restart, Leave,
    /// Ends the mission, or goes on after its report.
    Finish, Next,
    View, Map, Sensors,
    /// Goes on with the lesson.
    Onward,
    Order(usize), Skip,
    /// A line for the player.
    Tell(&'static str),
    /// A save to go on with: a pilot, a battle or both.
    Load(Option<Career>, Option<Resume>),
    /// A recording to watch, or what to do with the one that plays.
    Watch(Item), Keep(String), Hold, Tank(i32), Free, Pace(i32),
}

pub struct Helm<'a> {
    src: &'a Source, book: &'a Book, sortie: &'a Sortie, options: &'a mut Options, kept: Options, shelf: Shelf, print: String,
    front: Front, hands: Hands, nav: Nav, asks: Vec<Ask>, keys: Intent,
    /// Settings that wait to be written until the mouse button is up.
    unsaved: bool,
    /// Whether the mouse steers, with the original's keys.
    aim: bool,
    /// The bar was opened with a controller, which stops the battle too.
    halt: bool, captured: Option<(bool, bool)>,
    /// Seconds since the battle was over, and whether the report has been opened.
    over: f32, told: bool,
    pub why: String, pub skipped: bool,
    best: Option<f32>,
    /// A recording is being watched, and those on the list.
    pub tape: bool, rack: Rack, tapes: Vec<Item>,
}

impl<'a> Helm<'a> {
    pub fn new(sh: &mut Shell, src: &'a Source, book: &'a Book, sortie: &'a Sortie, options: &'a mut Options) -> Self {
        let print = src.read(&format!("{}.sce", sortie.mission)).map(|d| sum(&d)).unwrap_or_default();
        let hands = Hands::new(sh.read_pad(&mut Default::default()));
        // Instant action has no list of best results.
        let single = sortie.kind == Kind::Single && sortie.mission.starts_with("single") && !(sortie.mission.ends_with("instant action") && sortie.difficulty == 0);
        let best = single.then(|| Ratings::load().of(&sortie.mission, &print).first().map_or(0.0, |r| r.rating));
        Helm { kept: options.clone(), aim: options.layout == Layout::Wasd, src, book, sortie, options, shelf: Shelf::open(), print, front: Front::default(), hands, nav: Nav::default(), asks: vec![], keys: Intent::default(), unsaved: false, halt: false, captured: None, over: 0.0, told: false, why: String::new(), skipped: false, best, tape: false, rack: Rack::open(), tapes: vec![] }
    }

    /// The pad as it is now, so a button held since loading isn't a new press.
    pub fn rest(&mut self, sh: &mut Shell) { self.hands.was = sh.read_pad(&mut Default::default()).unwrap_or_default(); }
    /// The battle stands still while a window is open.
    pub fn paused(&self) -> bool { !self.front.windows.is_empty() || (self.halt && self.front.open()) }
    pub fn open(&self) -> bool { self.front.open() }
    /// How the world is to be drawn.
    pub fn looks(&self) -> (Detail, u32) { (self.options.detail, self.options.video) }
    pub fn access(&self) -> Access { self.options.access }
    /// The controls that a lesson asks for.
    pub fn lesson(&self, l: &Training) -> String { let pad = self.hands.pad; l.controls(pad, |n: Need| self.options.binds.lesson(self.options.layout, pad, n)) }
    /// How to finish the mission, if anything does that.
    pub fn finish(&self) -> Option<String> {
        let (b, a) = (&self.options.binds, Act::Finish);
        let t = if self.hands.pad { b.label_pad(a).to_string() } else { b.label(self.options.layout, a) };
        (!t.is_empty()).then(|| format!("Press '{t}' to finish"))
    }
    pub fn ask(&mut self, a: Act) { self.asks.push(Ask::Do(a)); }
    fn training(&self) -> bool { self.sortie.mission == "training" }
    fn campaign(&self) -> Option<usize> { if let Kind::Campaign(i) = self.sortie.kind { Some(i) } else { None } }
    fn name(&self) -> String { short(&self.sortie.mission) }

    /// `map` says that the map is open and has the mouse.
    pub fn event(&mut self, e: &Sdl, window: &sdl3::video::Window, map: bool) {
        let open = self.front.open();
        self.hands.event(&mut self.nav, e, window);
        // What opens the bar mustn't also work in it.
        if !open { self.nav = Nav { moved: self.nav.moved, ..Default::default() }; }
        match e {
            // The bar takes the arrows, Enter and Escape; other keys keep working.
            Sdl::KeyDown { keycode: Some(k), scancode, keymod, repeat: false, .. } if self.front.windows.is_empty() && !(open && *k == sdl3::keyboard::Keycode::Escape) => {
                if let Some(a) = if self.tape { tape_act(*k, *keymod) } else { self.options.binds.act(self.options.layout, Raw::Key(*k, *scancode), *keymod) } { self.halt = false; self.ask(a); }
            }
            Sdl::MouseMotion { xrel, yrel, .. } if !open && !map && self.aim => {
                self.keys.keys = false;
                let pace = 0.0022 * Options::pace(self.options.mouse);
                self.keys.aim_delta += vec2(*xrel, if self.options.invert { *yrel } else { -*yrel }) * pace;
            }
            Sdl::MouseButtonDown { mouse_btn, .. } if !open && !map => self.click(Raw::Mouse(*mouse_btn)),
            Sdl::MouseWheel { y, .. } if !open && !map && *y != 0.0 => self.click(Raw::Wheel(*y > 0.0)),
            _ => {}
        }
    }

    /// What a mouse button asks for. While a recording plays, that's only the pointer.
    fn click(&mut self, r: Raw) {
        if let Some(a) = self.options.binds.act(self.options.layout, r, sdl3::keyboard::Mod::NOMOD).filter(|a| !self.tape || *a == Act::Aim) { self.ask(a); }
    }

    /// How the player flies in this frame.
    pub fn intent(&mut self, sh: &mut Shell, map: &mut Map) -> Intent {
        let open = self.front.open();
        let (keys, mouse) = (sh.events.keyboard_state(), sh.events.mouse_state());
        let held = self.options.binds.held(self.options.layout, |s| keys.is_scancode_pressed(s), |b| !map.open && mouse.is_mouse_button_pressed(b));
        // Turning with keys takes the mouse out of play, as in the original.
        if held.aim_rate != Vec2::ZERO { self.keys.keys = true; if self.options.layout == Layout::Original { self.aim = false; } }
        if self.options.layout == Layout::Original { self.keys.keys = !self.aim; }
        // The pointer opens the bar from the top of the screen, where it's free.
        if !open && !map.open && self.nav.moved && !self.aim && self.hands.at.y >= 0.0 && self.hands.at.y < sh.window.size_in_pixels().1 as f32 / 40.0 { self.front.peek(); self.halt = false; }
        let one = std::mem::take(&mut self.keys);
        self.keys.keys = one.keys;
        let mut intent = Intent { aim_delta: one.aim_delta, weapon_step: one.weapon_step, pick: one.pick, next_target: one.next_target, keys: one.keys, ..held };
        if open { intent = Intent { drive: held.drive, keys: one.keys, ..Default::default() }; }
        if let Some(all) = sh.read_pad(&mut self.hands.was) {
            let was = self.hands.was;
            // The map has buttons of its own, and only the one that opens it can change.
            let b = &self.options.binds;
            let own = |p: PadState| PadState { map: b.down_pad(Act::Map, &p), ..p };
            let mut now = if open { all } else if self.tape || !self.options.joystick { map.buttons(all, &was) } else { PadState { map: all.map, ..map.buttons(own(all), &own(was)) } };
            for v in [&mut now.left, &mut now.right] { *v = deadzone(*v, self.options.dead as f32 * 0.004); }
            let pressed = |f: fn(&PadState) -> bool| f(&now) && !f(&was);
            if open {
                self.hands.pad(&mut self.nav, now);
                self.nav.back |= pressed(|p| p.pause);
            } else {
                if all != PadState::default() { self.hands.pad = true; }
                if pressed(|p| p.pause) { self.asks.push(Ask::Do(Act::Bar)); self.halt = true; }
                if self.tape {
                    let i = Intent { aim_rate: now.intent(&was).aim_rate * Options::pace(self.options.stick), drive: now.left, lift: now.climb as i32 as f32 - now.descend as i32 as f32, fire: now.rt > 0.25, precise: now.lt > 0.25, ..Default::default() };
                    intent = intent.merge(i);
                    for (f, a) in [(pressed(|p| p.sensors), Act::Pause), (pressed(|p| p.dpad[3]), Act::Pace(-1)), (pressed(|p| p.dpad[1]), Act::Pace(1)), (pressed(|p| p.prev), Act::Tank(-1)), (pressed(|p| p.next), Act::Tank(1)), (pressed(|p| p.camera), Act::View), (pressed(|p| p.target), Act::Free)] { if f { self.ask(a); } }
                } else if self.options.joystick {
                    let mut i = Intent { drive: now.left, aim_rate: aim_curve(now.right), ..Default::default() }.merge(self.options.binds.held_pad(self.options.layout, &now));
                    i.aim_rate = (i.aim_rate * Options::pace(self.options.stick)).clamp(Vec2::NEG_ONE, Vec2::ONE);
                    intent = intent.merge(i);
                    // The map sees to its own button.
                    let acts: Vec<Act> = self.options.binds.acts_pad(&now, &was).filter(|a| *a != Act::Map).collect();
                    for a in acts { self.ask(a); }
                    if self.training() && pressed(|p| p.dpad[1]) { self.ask(Act::Onward); }
                }
                self.hands.was = all;
            }
        }
        intent
    }

    /// Carries out what concerns menus, settings and saves, and gives the rest to
    /// the battle.
    pub fn decide(&mut self, sh: &mut Shell, w: &mut World, sound: &Audio) -> Vec<Deed> {
        let mut out = vec![];
        for ask in std::mem::take(&mut self.asks) {
            match ask {
                Ask::Again => out.push(Deed::Restart),
                Ask::Leave => out.push(Deed::Leave),
                Ask::Next => out.push(Deed::Next),
                Ask::Save(name) => if let Err(e) = self.save(&name, w) { self.note(&e); },
                Ask::Open(h) => match self.load(&h) { Ok(d) => out.push(d), Err(e) => self.note(&e) },
                Ask::Tape(i) => out.extend(self.tapes.get(i).cloned().map(Deed::Watch)),
                Ask::Keep(name) => out.push(Deed::Keep(name)),
                Ask::Do(a) => out.extend(self.act(a, w)),
            }
        }
        if *self.options != self.kept {
            sound.levels(self.options);
            if self.options.fullscreen != self.kept.fullscreen { let _ = sh.window.set_fullscreen(self.options.fullscreen); }
            if self.options.layout != self.kept.layout { self.aim = self.options.layout == Layout::Wasd; }
            self.unsaved = true;
            self.kept = self.options.clone();
        }
        if self.unsaved && !self.hands.held { self.options.save(); self.unsaved = false; }
        out
    }
    /// Whether to record this battle: the lessons aren't.
    pub fn records(&self) -> bool { self.options.record && !self.tape && !self.training() }
    /// What a recording's file says of this battle.
    pub fn head(&self) -> tapes::Head { tapes::Head { mission: self.sortie.mission.clone(), campaign: self.campaign(), difficulty: self.sortie.difficulty, scenario: self.print.clone(), ..Default::default() } }
    pub fn note(&mut self, t: &str) { self.front.show(Window::Note { text: t.into(), ok: None, cross: false }); }

    fn act(&mut self, a: Act, w: &World) -> Option<Deed> {
        let playing = w.outcome == Outcome::Playing;
        // Lessons can't be saved, repeated or finished.
        if self.training() && matches!(a, Act::Save | Act::Load | Act::Restart | Act::Finish | Act::Summary | Act::Skip | Act::Order(_)) { return None; }
        if self.tape {
            match a {
                Act::Save => {
                    let named = self.rack.list().into_iter().filter(|t| !t.head.name.is_empty()).map(|t| Head::named(t.head.name)).collect::<Vec<_>>();
                    let name = self.name();
                    let fresh = (1..).map(|n| { let end = format!(" {n}"); name.chars().take(crate::saves::NAME - end.len()).collect::<String>() + &end }).find(|n| !named.iter().any(|h| h.name == *n)).unwrap();
                    self.front.show(Window::files(true, true, named, fresh));
                    return None;
                }
                Act::Pause => return Some(Deed::Hold),
                Act::Tank(n) => return Some(Deed::Tank(n)),
                Act::Free => return Some(Deed::Free),
                Act::Pace(n) => return Some(Deed::Pace(n)),
                Act::Help => { self.front.show(Window::Help((if self.hands.pad { &PAD_TAPE[..] } else { &KEYS_TAPE }).iter().map(|r| (r.0.into(), r.1.into())).collect())); return None; }
                Act::Bar | Act::Restart | Act::Exit | Act::View | Act::Volume | Act::Mouse | Act::Joystick | Act::Fullscreen | Act::Stick | Act::Keys(_) | Act::Controls | Act::Reset(_) | Act::Detail(_) | Act::Video(_) | Act::Aid(_) | Act::Aim | Act::Record => {}
                _ => return None,
            }
        }
        match a {
            Act::Bar => self.front.toggle(),
            Act::Record => self.options.record = !self.options.record,
            Act::Tapes => {
                self.tapes = self.rack.list();
                self.front.show(Window::files(false, true, self.tapes.iter().map(|t| Head::named(t.label())).collect(), String::new()));
            }
            Act::Save | Act::Load => {
                let save = a == Act::Save;
                let heads = match self.campaign() { Some(_) => self.shelf.list(|h| h.pilot.is_some()), None => self.shelf.list(|h| h.battle.as_ref().is_some_and(|b| b.campaign.is_none() && b.mission == self.sortie.mission)) };
                self.front.show(Window::files(save, false, heads, self.shelf.fresh(&self.name())));
            }
            Act::Pause => if self.front.windows.is_empty() && playing { self.note("Game Paused"); },
            Act::Summary => {
                let page = if self.campaign().is_some() { "CampaignScenarioSummary" } else { "SingeScenarioSummary" };
                let open = self.book.find(page).into_iter().collect::<Vec<_>>();
                if !open.is_empty() { self.front.show(Window::Book { title: format!("{} Summary", self.name()), open, fill: report::summary(self.book, w, self.campaign().is_some()), report: false }); }
            }
            Act::Help => match (self.hands.pad, self.options.layout, self.book.find("IngameHelpSingle")) {
                // The original's own page, as long as it's true.
                (false, Layout::Original, Some(p)) if self.options.binds.fresh(Layout::Original) => self.front.show(Window::Book { title: "Help".into(), open: vec![p], fill: Default::default(), report: false }),
                (pad, l, _) => self.front.show(Window::Help(self.options.binds.help(l, pad))),
            },
            Act::Controls => self.front.show(Window::Controls { pick: (0, if self.hands.pad { 2 } else { 0 }), first: 0, wait: false, lost: None }),
            Act::Reset(false) => self.front.show(Window::Note { text: "Reset these controls?".into(), ok: Some(Act::Reset(true)), cross: true }),
            Act::Reset(true) => self.options.binds.reset(self.options.layout),
            Act::Volume => self.front.show(Window::Dials(Dials::Volume, 0)),
            Act::Mouse => self.front.show(Window::Dials(Dials::Mouse, 0)),
            Act::Joystick => self.front.show(Window::Dials(Dials::Joystick, 0)),
            Act::Fullscreen => self.options.fullscreen = !self.options.fullscreen,
            Act::Stick => { self.options.joystick = !self.options.joystick; return Some(Deed::Tell(if self.options.joystick { "Joystick" } else { "Keyboard" })); }
            Act::Keys(l) => self.options.layout = l,
            Act::Detail(v) => self.options.detail = v,
            Act::Video(v) => self.options.video = v,
            Act::Aid(a) => self.options.access.switch(a),
            Act::Aim => self.aim = !self.aim,
            Act::Weapon(k) => self.keys.pick = Some(k),
            Act::Step(n) => self.keys.weapon_step += n,
            Act::Target => self.keys.next_target = true,
            Act::Skip => if playing && self.campaign().is_some() { self.front.show(Window::Note { text: "Skip mission?".into(), ok: Some(Act::Skipped), cross: true }); },
            Act::Map if playing => return Some(Deed::Map),
            Act::Onward => return Some(Deed::Onward),
            Act::Exit => return Some(Deed::Leave),
            Act::Restart => return Some(Deed::Restart),
            Act::Skipped => return Some(Deed::Skip),
            Act::Finish if playing => return Some(Deed::Finish),
            Act::View => return Some(Deed::View),
            Act::Sensors => return Some(Deed::Sensors),
            Act::Order(i) => return Some(Deed::Order(i)),
            _ => {}
        }
        None
    }

    pub fn keep(&mut self, reel: &std::path::Path, name: &str) { if let Err(e) = self.rack.keep(reel, name) { self.note(&e); } }
    fn save(&self, name: &str, w: &mut World) -> Result<(), String> {
        let mut pilot = self.campaign().map(|_| self.sortie.career.clone());
        // After a win the record is what counts, not the battle.
        if let (Outcome::Won, Some(p), Some(i)) = (w.outcome, &mut pilot, self.campaign()) { p.won(i, &self.score(w), &prizes(w)); return self.shelf.save(name, pilot, None); }
        w.does(Doing::Save);
        let battle = Battle { mission: self.sortie.mission.clone(), campaign: self.campaign(), difficulty: w.difficulty, time: w.time, scenario: self.print.clone(), sum: String::new() };
        self.shelf.save(name, pilot, Some((battle, w))).inspect_err(|_| { w.does(Doing::Unsave); })
    }
    fn load(&self, h: &Head) -> Result<Deed, String> {
        let (pilot, mut battle) = Shelf::load(h, |m| self.src.read(&format!("{m}.sce")).ok().map(|d| sum(&d)))?;
        // The lower of the two settings counts.
        if let Some(r) = &mut battle { r.battle.difficulty = r.battle.difficulty.min(pilot.as_ref().map_or(self.sortie.difficulty, Career::level)); }
        Ok(Deed::Load(pilot, battle))
    }

    /// The result; a skipped mission counts for nothing.
    pub fn score(&self, w: &World) -> Score {
        let mut s = w.score();
        if self.skipped { (s.difficulty, s.saving, s.total) = (0.0, 0.0, 0.0); for t in [&mut s.targets, &mut s.wingmen, &mut s.tanks, &mut s.vehicles, &mut s.buildings] { t.rating = 0.0; } }
        s
    }

    /// Opens the report once the battle is over; true at that moment. The player's
    /// own end is in view for a while first.
    pub fn wind_up(&mut self, w: &World, dt: f32) -> bool {
        if w.outcome == Outcome::Playing || self.told { return false; }
        self.over += dt;
        if !w.player().alive() && self.over < 2.5 { return false; }
        self.told = true;
        self.front.windows.clear();
        if self.training() { self.asks.push(Ask::Leave); return true; }
        let r = self.score(w);
        let pilot = self.campaign().map(|i| { let mut c = self.sortie.career.clone(); c.won(i, &r, &[]); c.standing().rating });
        let (page, fill) = report::after(w, pilot.is_some(), &r, &Extra { why: self.why.clone(), pilot, best: self.best });
        let end = if w.outcome == Outcome::Won { "Completed" } else { "Failed" };
        match self.book.find(page) { Some(p) => self.front.show(Window::Book { title: format!("{} {end}", self.name()), open: vec![p], fill, report: true }), None => self.asks.push(Ask::Leave) }
        true
    }

    pub fn restart(&mut self) { self.front = Front::default(); self.keys = self.keys.held_only(); (self.over, self.told, self.skipped) = (0.0, false, false); self.why.clear(); }

    /// Draws the bar or the top windows, and works them.
    pub fn draw(&mut self, sh: &Shell, d: &mut Pen, wide: f32, w: &World, map: bool) {
        let playing = w.outcome == Outcome::Playing;
        let s = State { training: self.training(), done: w.may_finish() && playing, wingmen: w.mission.units.iter().any(|u| u.wingman), map: playing, tape: self.tape, guns: w.player().guns.iter().map(|g| g.kind).collect(), size: sh.window.size_in_pixels() };
        let nav = std::mem::take(&mut self.nav);
        let was = self.front.open();
        (d.dx, d.dy) = (0.0, 0.0);
        if was { self.asks.extend(self.front.run(d, wide, &nav, &self.hands, self.book, &s, self.options)); }
        let text = sh.video.text_input();
        if self.front.typing() != text.is_active(&sh.window) { if self.front.typing() { text.start(&sh.window) } else { text.stop(&sh.window) } }
        // The mouse is the pointer in menus, and steers otherwise.
        // The map draws a pointer of its own.
        let open = self.front.open();
        let hold = (!open && !map && self.aim, open || !map);
        if self.captured != Some(hold) { sh.sdl.mouse().set_relative_mouse_mode(&sh.window, hold.0); sh.sdl.mouse().show_cursor(hold.1); self.captured = Some(hold); }
    }
}

/// What a battle awards.
pub fn prizes(w: &World) -> Vec<Bonus> { w.awards().into_iter().cloned().collect() }
