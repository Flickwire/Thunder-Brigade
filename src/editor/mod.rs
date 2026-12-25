//! The scenario editor's screen: a map to put things on, with menus of its own.
mod menus;
mod pad;
mod plan;
mod windows;
use crate::{hud::Pen, map::{Chart, cells}, nav::{Hands, Nav}, render::{Batch, Renderer}};
use glam::{Vec2, Vec4, vec2};
use menus::{Act, Open, State};
use plan::{Carry, Deed, Frame, Grip, Plan, grounds, marks, movable, spots};
use sdl3::keyboard::Keycode;
use std::{sync::mpsc, thread};
use thunder_brigade::assets::{draft::{Draft, Key, Thing, What}, page::Book, planet::Picture, scenario::Scenario, source::Source, ui::Atlas};
use windows::{After, Said, Sheet, Windows};

/// What the original allows.
const WINGMEN: usize = 5;

/// The pointer for one frame, whatever moves it. All of the screen but the windows
/// goes by this alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer { /// In the 640x480 layout.
    pub at: Vec2, pub moved: bool, pub down: bool, pub pressed: bool, pub released: bool }
impl Pointer {
    /// `held` is whether its button was down in the last frame.
    fn read(d: &Pen, nav: &Nav, hands: &Hands, held: bool) -> Self {
        Self { at: hands.at / d.s - vec2(d.dx, d.dy), moved: nav.moved, down: hands.held, pressed: nav.click, released: (held || nav.click) && !hands.held }
    }
    /// While something else has it.
    fn away() -> Self { Self { at: Vec2::splat(-1000.0), ..Default::default() } }
}

/// What `run` leaves for `over` to draw.
struct Layers { frame: Frame, spots: Option<Vec<(Vec2, f32)>>, grounds: Vec<Vec<Vec2>>, under: Batch, top: Batch }

pub struct Editor { draft: Draft, /// As the title shows it: "Untitled" until it's saved.
    name: String, /// The side being edited.
    team: u8, windows: Windows, menu: Option<Open>, plan: Plan, disclosed: bool, down: bool, stick: pad::Stick,
    /// The planet, and its picture on its way here and then to the graphics card.
    terrain: String, wait: Option<mpsc::Receiver<Result<Picture, String>>>, picture: Option<Picture>, layers: Option<Layers> }

impl Editor {
    /// Opens a scenario, by its path without the ending.
    pub fn open(src: &Source, mission: &str) -> Result<Self, String> {
        let draft = Draft::parse(&src.read(&format!("{mission}.sce")).map_err(|e| e.to_string())?)?;
        let mut e = Self::blank();
        e.begin(src, draft, crate::menu::title(src, mission));
        Ok(e)
    }
    fn blank() -> Self {
        Self { draft: Draft::default(), name: String::new(), team: 0, windows: Windows::default(), menu: None, plan: Plan::new(Vec2::ZERO, None), disclosed: false, down: false, stick: Default::default(), terrain: String::new(), wait: None, picture: None, layers: None }
    }
    /// Starts on a scenario: its pilot is selected, in the middle and of the side to edit.
    fn begin(&mut self, src: &Source, draft: Draft, name: String) {
        let terrain = Scenario::parse(&draft.bytes()).map(|s| s.terrain).unwrap_or_default();
        (self.draft, self.name, self.team, self.menu) = (draft, name, 0, None);
        self.stick.forget();
        let (land, pilot) = (self.plan.land, self.pilot());
        self.team = self.draft.pilot().0.min(2);
        self.plan = Plan::new(pilot.as_ref().map_or(Vec2::ZERO, |t| cells(t.at)), pilot.map(|t| t.key));
        if terrain == self.terrain { self.plan.land = land; return; }
        // Reading a large planet takes most of a second.
        let file = src.read(&format!("planets/{terrain}.lcs")).map_err(|e| e.to_string());
        let (done, wait) = mpsc::channel();
        thread::spawn(move || done.send(file.and_then(Picture::parse)));
        (self.terrain, self.wait, self.picture) = (terrain, Some(wait), None);
    }
    pub fn pictures(&self) -> Vec<String> { ["ScenarioEditorBackground", "SBHorThumb", "SBVerThumb", "MapBitmaps"].into_iter().chain(plan::BUTTONS.map(|b| b.0)).chain(windows::PICTURES).map(Into::into).collect() }
    /// The turning model that a window shows, and where.
    pub fn model(&self) -> Option<(String, [f32; 4])> { self.windows.model() }
    pub fn typing(&self) -> bool { self.windows.typing() }
    /// Whether the controller is what points.
    pub fn pointing(&self) -> bool { self.stick.on }
    /// Whether the map is there to see.
    pub fn ready(&self) -> bool { self.wait.is_none() && self.picture.is_none() }

    fn pilot(&self) -> Option<Thing> { self.draft.things().into_iter().find(|t| t.what == What::Pilot) }
    /// The pilot is what is selected when nothing else is.
    fn deselect(&mut self) { self.plan.chosen = self.pilot().map(|t| t.key); }
    fn chosen(&self) -> Option<Thing> { let k = self.plan.chosen?; self.draft.things().into_iter().find(|t| t.key == k) }
    fn show(&mut self, s: Sheet) { (self.menu, self.plan.carry, self.plan.grip) = (None, None, Grip::None); self.windows.show(s); }
    /// Asks about unsaved changes first.
    fn ask(&mut self, what: After) -> bool {
        if self.draft.changed() { self.show(Sheet::Warning(what)); return false; }
        self.go(what)
    }
    /// True if it's time to leave.
    fn go(&mut self, what: After) -> bool {
        match what { After::New => self.show(Sheet::New), After::Load => self.show(Sheet::Load), After::Leave => return true }
        false
    }

    /// Only what is hostile to the pilot can be a target.
    fn state(&self) -> State {
        let (t, pilot) = (self.chosen(), self.draft.pilot());
        let is = |f: fn(What) -> bool| t.as_ref().is_some_and(|t| f(t.what));
        State { team: self.team, disclosed: self.disclosed, pilot: pilot.clone(), target: t.as_ref().filter(|t| matches!(t.what, What::Tank | What::Building) && t.team != pilot.0).map(|t| t.target), info: is(|w| w != What::Pilot), delete: is(|w| w != What::Pilot) }
    }
    /// True if it's time to leave.
    fn act(&mut self, a: Act) -> bool {
        let t = self.chosen();
        match a {
            Act::New => return self.ask(After::New), Act::Load => return self.ask(After::Load), Act::Exit => return self.ask(After::Leave),
            Act::Save => self.show(Sheet::Save), Act::Summary => self.show(Sheet::Summary), Act::Options => self.show(Sheet::Options),
            Act::Info => if let Some(t) = t { self.show(Sheet::Info(t.kind)); },
            Act::Edit(team) => { (self.team, self.plan.carry) = (team, None); if !t.is_some_and(|t| movable(&t, team)) { self.deselect(); } }
            Act::Disclose => self.disclosed = !self.disclosed,
            Act::Build(kind) => self.plan.carry = Some(Carry { kind, what: What::Building }),
            Act::Tank(kind) => self.plan.carry = Some(Carry { kind, what: What::Tank }),
            Act::Wingman(kind) => if self.draft.things().iter().filter(|t| t.what == What::Wingman).count() >= WINGMEN { self.crowded(); } else { self.plan.carry = Some(Carry { kind, what: What::Wingman }); },
            Act::Target => if let Some(t) = t { self.draft.mark(t.key, !t.target); },
            Act::Delete => if let Some(t) = t && self.draft.remove(t.key) { self.deselect(); },
            Act::Side(team) => { let (was, kind) = self.draft.pilot(); if team != was { self.draft.set_pilot(team, menus::alike(&kind, team)); } }
            Act::Drive(kind) => { let (team, was) = self.draft.pilot(); if was != kind { self.draft.set_pilot(team, kind); } }
        }
        false
    }
    fn crowded(&mut self) { self.show(Sheet::Note("Too many wingmen".into())); }

    fn put(&mut self, at: Vec2) {
        let Some(c) = self.plan.carry.take() else { return };
        let at = file(at);
        let key = if c.what == What::Wingman { self.draft.add_wingman(c.kind, at) } else { Some(self.draft.add(c.kind, self.team, at)) };
        match key { Some(k) => self.plan.chosen = Some(k), None => self.crowded() }
    }

    /// Turns the pilot or a building by sixteenths, as the pilot's arrow has them.
    fn turn(&mut self, by: f32) {
        if let Some(t) = self.chosen().filter(|t| matches!(t.what, What::Pilot | What::Building)) { self.draft.turn(t.key, (((t.dir / 22.5).round() + by) * 22.5).rem_euclid(360.0)); }
    }

    /// Keys that work without the menus. True if it's time to leave.
    fn keys(&mut self, nav: &Nav) -> bool {
        if nav.back {
            if self.plan.carry.take().is_some() { return false; }
            if self.chosen().is_some_and(|t| t.what != What::Pilot) { self.deselect(); return false; }
            return self.act(Act::Exit);
        }
        self.plan.scroll(vec2(nav.x as f32, -nav.y as f32), 1.0);
        if nav.wheel != 0 { self.plan.zoom(-nav.wheel.signum()); }
        match nav.key {
            Some(Keycode::Plus | Keycode::Equals | Keycode::KpPlus) => self.plan.zoom(1),
            Some(Keycode::Minus | Keycode::KpMinus) => self.plan.zoom(-1),
            Some(Keycode::Period) => self.plan.centre(&self.draft.things()),
            Some(Keycode::F10) => self.menu = Some(Open { item: Some(0), ..Default::default() }),
            Some(Keycode::R) => self.turn(if nav.shift { -1.0 } else { 1.0 }),
            _ => if let Some(a) = menus::shortcut(&self.state(), nav) { return self.act(a); },
        }
        false
    }

    /// What the menus and the map make of one frame's input; `busy` is while a window
    /// has it. Gives whether it's time to leave, what is pointed at and the pointer.
    #[allow(clippy::too_many_arguments)]
    fn input(&mut self, a: &Atlas, nav: &Nav, hands: &Hands, mouse: Pointer, screen: (f32, Vec2), busy: bool, dt: f32) -> (bool, Option<Key>, Pointer) {
        let (s, d) = screen;
        self.wake(nav, hands, mouse.at);
        let mut leave = false;
        let none = Nav::default();
        let nav = if busy { &none } else { nav };
        if busy || self.menu.is_some() { self.stick.forget(); } else { self.roam(hands, dt); }
        // A controller's pointer is for the map; menus and windows go by its buttons.
        let mut p = if busy || (self.stick.on && self.menu.is_some()) { Pointer::away() } else if self.stick.on { self.stick.pointer(hands) } else { mouse };

        // The menus come before what is under them.
        let wide = |t: &str| a.width("SmallFont", t);
        if let Some(o) = self.menu {
            if !self.skim(o, hands) {
                let (next, act) = menus::steer(o, &menus::menus(&self.state()), nav, &p, &wide);
                self.menu = next;
                if let Some(a) = act { leave |= self.act(a); }
            }
            p = Pointer::away();
        } else if p.pressed && let Some(menu) = menus::over(&wide, p.at) { self.menu = Some(Open { menu, ..Default::default() }); p = Pointer::away(); }
        else if !busy {
            // What the controller put there is dealt with apart.
            let keys = Nav { x: nav.x - nav.pad.0, y: nav.y - nav.pad.1, back: nav.back && !nav.pad.3, wheel: nav.wheel, key: nav.key, alt: nav.alt, shift: nav.shift, ..Default::default() };
            leave |= self.keys(&keys);
            if !self.windows.open() && self.menu.is_none() { leave |= self.buttons(hands, screen, dt); }
        }
        // Only now, as a key may have opened a window or a menu.
        if self.windows.open() || self.menu.is_some() { p = Pointer::away(); }

        let things = self.draft.things();
        let list = marks(&things, self.team);
        let f = self.plan.frame(s, d);
        let under = crate::pages::inside(plan::MAP, p.at) && self.plan.carry.is_none();
        let hit = under.then(|| self.under(a, &f, &things, &list, p.at - f.from)).flatten();
        match self.plan.step(&p, &f, &things, self.team, hit, dt) {
            None => {}
            Some(Deed::Shift(key, at)) => self.draft.shift(key, file(at)),
            Some(Deed::Put(at)) => self.put(at),
            Some(Deed::Info) => { self.act(Act::Info); }
        }
        (leave, hit, p)
    }

    /// One frame: takes the input, and draws all that goes under the map. Gives the
    /// scenario to go back to once it's time to leave. `apart` is for those who
    /// can't tell red from green.
    #[allow(clippy::too_many_arguments)]
    pub fn run(&mut self, d: &mut Pen, book: &Book, nav: &Nav, hands: &Hands, src: &Source, dt: f32, apart: bool, _sound: &dyn Fn(&str)) -> Option<String> {
        if let Some(Ok(p)) = self.wait.as_ref().map(|w| w.try_recv()) {
            self.wait = None;
            match p {
                Ok(p) => { let a = vec2(p.origin.0 as f32, p.origin.1 as f32); (self.plan.land, self.picture) = (Some([a, a + vec2(p.w as f32, p.h as f32)]), Some(p)); }
                Err(e) => { eprintln!("{e}"); self.plan.land = None; self.show(Sheet::Note("File read error".into())); }
            }
        }
        let a = d.a;
        let mut leave = false;
        // A window has the input to itself.
        let mut front = pen(d);
        let busy = self.windows.open();
        if busy {
            match self.windows.run(&mut front, book, nav, hands, src, &mut self.draft, &self.name) {
                None => {}
                Some(Said::Fresh(draft)) => self.begin(src, draft, "Untitled".into()),
                Some(Said::Opened(name, draft)) => self.begin(src, draft, name),
                Some(Said::Saved(name)) => { self.name = name; self.draft.saved(); }
                Some(Said::Go(what)) => leave = self.go(what),
            }
        }
        let mouse = Pointer::read(d, nav, hands, self.down);
        self.down = hands.held;
        let (went, hit, p) = self.input(a, nav, hands, mouse, (d.s, vec2(d.dx, d.dy)), busy, dt);
        leave |= went;

        // What was done shows at once.
        let things = self.draft.things();
        let list = marks(&things, self.team);
        let state = self.state();
        let f = self.plan.frame(d.s, vec2(d.dx, d.dy));
        menus::heading(d, &self.name, self.team);
        menus::bar(d, self.menu);
        self.plan.controls(d, p.at, p.down, state.info);
        let mut on = Pen { dx: d.dx + f.from.x, dy: d.dy + f.from.y, ..pen(d) };
        // What is about to be deleted is lit and named, over a bar that fills.
        let doomed = self.stick.doomed();
        let lit = doomed.map(|d| d.0).or(hit).and_then(|k| list.iter().position(|m| m.id == Some(k)));
        self.plan.draw(&mut on, &f, &things, &list, lit, p.at, apart);
        if let Some((_, part)) = doomed { on.rect(53.0 - f.from.x, 431.0 - f.from.y, 60.0 * part, 2.0, Vec4::ONE); }
        let mut top = pen(d);
        if let Some(o) = self.menu { menus::draw(&mut top, &menus::menus(&state), o); }
        else if self.stick.on && !self.windows.open() { crate::map::pointer(&mut top, self.stick.at, None); }
        top.b.join(front.b);
        self.layers = Some(Layers { frame: f, spots: (!self.disclosed).then(|| spots(&things, self.team)), grounds: grounds(&things, self.team), under: on.b, top: top.b });
        leave.then(|| self.name.clone())
    }

    /// The map, and what goes over it: menus and windows.
    pub fn over(&mut self, r: &Renderer, chart: &mut Chart, _: &Atlas, size: (u32, u32), _: (f32, f32, f32)) -> Result<(), String> {
        if let Some(p) = self.picture.take() { chart.load(r, &p)?; }
        let Some(l) = &self.layers else { return Ok(()) };
        if self.plan.land.is_some() && self.wait.is_none() {
            let [x, y, w, h] = l.frame.port;
            let port = [x, size.1 as i32 - y - h, w, h];
            chart.draw(r, port, &l.frame.view, l.spots.as_ref())?;
            chart.redden(r, port, &l.frame.view, &l.grounds);
            r.over(size, &l.under, port);
        }
        r.over(size, &l.top, [0, 0, size.0 as i32, size.1 as i32]);
        Ok(())
    }
}

/// A new layer over the same screen.
fn pen<'a>(d: &Pen<'a>) -> Pen<'a> { Pen { b: Batch::new(d.a.white), glass: Batch::new(d.a.white), ..*d } }

/// From cells to the file's own units.
fn file(at: Vec2) -> Vec2 { (at * 1024.0).round() }

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn editor() -> Editor {
        let draft = Draft::parse(b"#Map\r\nTerrain=\"a.dat\"\r\nSky=\"a.sky\"\r\n#Player\r\nCoords=0,0\r\nTank=UTB\r\nFederation=0\r\n#Federation 0\r\n#Federation 1\r\n").unwrap();
        let mut e = Editor { draft, ..Editor::blank() };
        e.deselect();
        e
    }
    fn press(e: &mut Editor, nav: Nav) -> bool { e.keys(&nav) }
    fn key(k: Keycode) -> Nav { Nav { key: Some(k), ..Default::default() } }
    fn back() -> Nav { Nav { back: true, ..Default::default() } }

    #[test]
    fn escape_undoes_one_thing_at_a_time() {
        let mut e = editor();
        let pilot = e.plan.chosen;
        press(&mut e, key(Keycode::_3));
        e.put(vec2(10.0, -5.0));
        assert!(e.chosen().is_some_and(|t| t.kind == "UTS2" && t.team == 0 && t.at == vec2(10240.0, -5120.0)));
        press(&mut e, Nav { alt: true, ..key(Keycode::_5) });
        assert_eq!(e.plan.carry, Some(Carry { kind: "UDepot", what: What::Building }));
        assert!(!press(&mut e, back()) && e.plan.carry.is_none() && e.plan.chosen != pilot);
        assert!(!press(&mut e, back()) && e.plan.chosen == pilot && !e.windows.open());
        // There are changes to ask about.
        assert!(!press(&mut e, back()) && e.windows.open());
        assert!(press(&mut editor(), back()));
    }
    #[test]
    fn only_foes_of_the_pilot_can_be_targets() {
        let mut e = editor();
        e.act(Act::Tank("UTB"));
        e.put(Vec2::ZERO);
        assert!(e.state().target.is_none() && e.state().info && e.state().delete);
        e.act(Act::Edit(1));
        // What belongs to a side that isn't edited can't stay selected.
        assert_eq!(e.chosen().map(|t| t.what), Some(What::Pilot));
        e.act(Act::Tank("MTB"));
        e.put(Vec2::ZERO);
        press(&mut e, key(Keycode::T));
        assert_eq!(e.state().target, Some(true));
        press(&mut e, key(Keycode::Delete));
        assert!(e.chosen().is_some_and(|t| t.what == What::Pilot) && !e.state().delete);
        e.act(Act::Side(1));
        assert_eq!(e.draft.pilot(), (1, "MTB".into()));
    }
    #[test]
    fn wingmen_and_turning() {
        let mut e = editor();
        for i in 0..WINGMEN { e.act(Act::Wingman("UTB")); e.put(vec2(i as f32, 0.0)); }
        assert!(e.chosen().is_some_and(|t| t.what == What::Wingman) && !e.windows.open());
        // Tanks other than the pilot's have no heading.
        let was = e.draft.bytes();
        press(&mut e, key(Keycode::R));
        assert_eq!(e.draft.bytes(), was);
        e.act(Act::Wingman("UTB"));
        assert!(e.windows.open() && e.plan.carry.is_none());
        e.deselect();
        press(&mut e, Nav { shift: true, ..key(Keycode::R) });
        // Files hold whole degrees; that doesn't add up over many turns.
        assert!((e.chosen().unwrap().dir - 337.5).abs() <= 0.5);
        press(&mut e, key(Keycode::R));
        assert_eq!(e.chosen().unwrap().dir, 0.0);
    }
}
