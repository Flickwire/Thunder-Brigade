//! The menu bar over a battle, and the windows that open from it.
use crate::{binds::{self, Binds, Pad, Raw}, hud::Pen, nav::{Hands, Nav, edit}, options::{Act, Aid, Detail, Layout, Options, modes, tape_label}, pages::{self, INK, Inserts, Laid, inside, lay, panel, plain, window}, saves::{Head, NAME}};
use glam::{Vec2, Vec4, vec2, vec4};
use std::borrow::Cow;
use thunder_brigade::assets::page::{BACK, Bit, Book, EXIT, Element, LOAD, NEXT, Page, REPLAY, SAVE, What};

const FONT: &str = "BigHudFont";
const FAINT: Vec4 = vec4(0.718, 0.718, 0.718, 0.35);
const TICK: &str = "\u{ac}";
const DOT: &str = "\u{95}";
const MORE: &str = "\u{bb}";
const ROW: f32 = 16.0;

/// What the player decided.
pub enum Ask { Do(Act), Save(String), Open(Head),
    /// A recording: one of the list to play, and a name for the one that plays.
    Tape(usize), Keep(String),
    Again, Leave, Next }

/// What the menus depend on.
#[derive(Default)]
pub struct State { pub training: bool, pub done: bool, pub wingmen: bool, pub map: bool, /// A recording is being watched.
    pub tape: bool, pub guns: Vec<usize>, pub size: (u32, u32) }

pub struct Item { text: Cow<'static, str>, key: Cow<'static, str>, act: Option<Act>, on: bool, mark: &'static str, sub: Vec<Item> }

fn item(o: &Options, text: &'static str, act: Act, on: bool) -> Item { Item { text: text.into(), key: o.binds.label(o.layout, act).into(), act: Some(act), on, mark: "", sub: vec![] } }
fn marked(i: Item, mark: &'static str, on: bool) -> Item { Item { mark: if on { mark } else { "" }, ..i } }
/// An item that opens a list of its own.
fn more(text: &'static str, sub: Vec<Item>) -> Item { Item { text: text.into(), key: "".into(), act: None, on: true, mark: MORE, sub } }

pub fn menus(s: &State, o: &Options) -> Vec<(&'static str, Vec<Item>)> {
    let i = |text, act, on| if s.tape { Item { key: tape_label(act).into(), ..item(o, text, act, on) } } else { item(o, text, act, on) };
    let mut game = vec![i("Exit", Act::Exit, true)];
    if !s.training { game.splice(0..0, [i("Save", Act::Save, true), i("Load", Act::Load, true), i("Restart", Act::Restart, true), i("Pause", Act::Pause, true), i("Finish Mission", Act::Finish, s.done), i("Summary", Act::Summary, true)]); }
    if !s.training && o.record { game.insert(6, i("Recordings", Act::Tapes, true)); }
    if s.tape { game = vec![i("Save", Act::Save, true), i("Restart", Act::Restart, true), i("Exit", Act::Exit, true)]; }
    let keys = [("Original", Layout::Original), ("WASD", Layout::Wasd)].map(|(t, l)| marked(i(t, Act::Keys(l), true), DOT, o.layout == l));
    let detail = [("Low", Detail::Low), ("Medium", Detail::Medium), ("High", Detail::High)].map(|(t, v)| marked(i(t, Act::Detail(v), true), DOT, o.detail == v));
    let aids = [("Distinct Colors", Aid::Colors, o.access.colors), ("Large Text", Aid::Large, o.access.large), ("Captions", Aid::Captions, o.access.captions)].map(|(t, a, on)| marked(i(t, Act::Aid(a), true), TICK, on));
    // The window's own size first, which also stands for any that is no smaller.
    let video = [(s.size, 0)].into_iter().chain(modes(s.size).map(|m| (m, m.1))).map(|((w, h), v)| {
        let text = format!("{w}x{h}").into();
        marked(Item { text, ..i("", Act::Video(v), true) }, DOT, o.video == v || (v == 0 && o.video >= s.size.1))
    }).collect();
    let mut v = vec![
        ("Game", game),
        ("View", vec![i("Toggle View", Act::View, true), i("Toggle Map", Act::Map, s.map)]),
        ("Options", vec![
            i("Volume", Act::Volume, true), more("Detail Level", detail.into()), more("Video Mode", video), marked(i("Fullscreen", Act::Fullscreen, true), TICK, o.fullscreen),
            i("Joystick Options", Act::Joystick, true), marked(i("Use Joystick", Act::Stick, true), TICK, o.joystick),
            more("Keyboard", keys.into()), i("Controls", Act::Controls, true), i("Mouse Options", Act::Mouse, true), more("Accessibility", aids.into()), marked(i("Record Battles", Act::Record, true), TICK, o.record),
        ]),
        ("Weapon", ["Rockets", "Rail Gun", "Missiles", "Plasma", "Designator", "Mines"].into_iter().enumerate().map(|(n, t)| i(t, Act::Weapon(n), s.guns.contains(&n))).collect()),
    ];
    if s.tape {
        v[1].1 = vec![i("Toggle View", Act::View, true), i("Next Tank", Act::Tank(1), true), i("Previous Tank", Act::Tank(-1), true), i("Free Camera", Act::Free, true)];
        v[3] = ("Speed", vec![i("Pause", Act::Pause, true), i("Slower", Act::Pace(-1), true), i("Faster", Act::Pace(1), true)]);
        v.push(("Misc", vec![i("Help", Act::Help, true)]));
        return v;
    }
    if s.wingmen { v.push(("Wingmen", ORDERS.iter().enumerate().map(|(n, t)| i(t, Act::Order(n), true)).collect())); }
    v.push(("Misc", vec![i("Help", Act::Help, true), i("Toggle Sensors", Act::Sensors, true), i("Lock Target", Act::Target, true)]));
    v
}
pub const ORDERS: [&str; 4] = ["Fire at Will", "Group Fire", "Cover Me", "Cease Fire"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bar { menu: usize, item: Option<usize>, sub: Option<usize> }

#[derive(Clone, Copy, PartialEq)]
pub enum Dials { Volume, Mouse, Joystick }

pub enum Window {
    /// A message, and what its button does besides closing it.
    Note { text: String, ok: Option<Act>, cross: bool },
    /// Pages of the game's own, the last one showing. A report stays until one of
    /// its buttons is chosen.
    Book { title: String, open: Vec<usize>, fill: Inserts, report: bool },
    /// Lines of what a key does.
    Help(Vec<(String, String)>),
    /// What each key and button does: the row and column chosen, the first row in
    /// view, whether a press is awaited, and which control has just lost its own.
    Controls { pick: (usize, usize), first: usize, wait: bool, lost: Option<usize> },
    Dials(Dials, usize),
    /// Saves to choose from. When saving, the last line is for a new one, and a
    /// name can be typed. They may be recordings.
    Files { save: bool, tapes: bool, heads: Vec<Head>, pick: usize, first: usize, name: Option<String>, fresh: String },
}

/// The bar and the windows, the last one on top.
#[derive(Default)]
pub struct Front { bar: Option<Bar>, pub windows: Vec<Window>, hot: Option<usize>, grip: bool }

impl Front {
    pub fn open(&self) -> bool { self.bar.is_some() || !self.windows.is_empty() }
    /// A name is being typed, so letters aren't shortcuts.
    pub fn typing(&self) -> bool { matches!(self.windows.last(), Some(Window::Files { name: Some(_), .. })) }
    pub fn toggle(&mut self) { self.bar = if self.bar.is_some() { None } else { Some(Bar { item: Some(0), ..Default::default() }) }; }
    /// The bar alone, as when the pointer touches the top of the screen.
    pub fn peek(&mut self) { if self.bar.is_none() { self.bar = Some(Bar::default()); } }
    pub fn show(&mut self, w: Window) { self.bar = None; self.hot = None; self.windows.push(w); }

    /// Takes one frame of input and draws what's open. `book` has the game's
    /// pages, `wide` the width of the screen in the original's pixels.
    pub fn run(&mut self, d: &mut Pen, wide: f32, nav: &Nav, hands: &Hands, book: &Book, s: &State, o: &mut Options) -> Option<Ask> {
        let at = hands.at / d.s;
        if let Some(b) = self.bar {
            let menus = menus(s, o);
            let (next, act) = steer(b, &menus, nav, |b| places(d, &menus, b), at);
            self.bar = next;
            if let Some(b) = next { draw_bar(d, wide, &menus, b); }
            return act.map(Ask::Do);
        }
        let n = self.windows.len();
        let mut ask = None;
        for i in 0..n {
            let top = i + 1 == n;
            let none = Nav::default();
            let mut keep = true;
            let w = &mut self.windows[i];
            let mut cx = Cx { d, wide, nav: if top { nav } else { &none }, at: if top { at } else { Vec2::splat(-1.0) }, held: hands.held, pad: hands.pad, press: Pad::pressed(&hands.was, &hands.before), stop: hands.was.pause && !hands.before.pause, hot: if top { &mut self.hot } else { &mut None }, grip: &mut self.grip };
            let a = w.run(&mut cx, book, o, &mut keep);
            if !keep { self.windows.truncate(i); self.hot = None; }
            ask = ask.or(a);
        }
        ask
    }
}

// ---- The bar --------------------------------------------------------------

/// Where a list of items is drawn: its panel, where names start and where keys do.
struct Place { r: [f32; 4], text: f32, key: f32 }
fn place(d: &Pen, x: f32, y: f32, items: &[Item]) -> Place {
    let w = |f: fn(&Item) -> &str| items.iter().map(|i| d.a.width(FONT, f(i))).fold(0.0, f32::max);
    let (names, keys) = (w(|i| &i.text), w(|i| &i.key));
    let text = x + 17.0;
    let key = text + names + if keys > 0.0 { 7.0 } else { 0.0 };
    Place { r: [x, y, key + keys + 15.0 - x, items.len() as f32 * ROW + 5.0], text, key }
}
/// The titles, the open menu and the open sub-menu.
struct Places { titles: Vec<[f32; 4]>, list: Place, sub: Option<Place> }
fn places(d: &Pen, menus: &[(&'static str, Vec<Item>)], b: Bar) -> Places {
    let mut x = 20.0;
    let titles: Vec<[f32; 4]> = menus.iter().map(|m| { let w = d.a.width(FONT, m.0); let r = [x, 0.0, w, 18.0]; x += w + 10.0; r }).collect();
    let list = place(d, titles[b.menu][0] - 18.0, 21.0, &menus[b.menu].1);
    let sub = b.sub.and(b.item).map(|i| place(d, list.r[0] + list.r[2] - 4.0, list.r[1] + i as f32 * ROW + 2.0, &menus[b.menu].1[i].sub));
    Places { titles, list, sub }
}
fn row(p: &Place, at: Vec2, n: usize) -> Option<usize> { (inside(p.r, at)).then(|| ((at.y - p.r[1] - 2.0) / ROW).max(0.0) as usize).filter(|i| *i < n) }

/// Moves through the menus; gives what is open afterwards and what was chosen.
fn steer(mut b: Bar, menus: &[(&'static str, Vec<Item>)], nav: &Nav, places: impl Fn(Bar) -> Places, at: Vec2) -> (Option<Bar>, Option<Act>) {
    let around = |i: usize, by: i32, n: usize| (i as i32 + by).rem_euclid(n.max(1) as i32) as usize;
    let mut choose = nav.ok;
    if nav.back { return (if b.sub.is_some() { Some(Bar { sub: None, ..b }) } else { None }, None); }
    if nav.x != 0 {
        if let Some(i) = b.item.filter(|&i| nav.x > 0 && b.sub.is_none() && menus[b.menu].1[i].on && !menus[b.menu].1[i].sub.is_empty()) { (b.item, b.sub) = (Some(i), Some(0)); }
        else if b.sub.is_some() && nav.x < 0 { b.sub = None; }
        else { b = Bar { menu: around(b.menu, nav.x, menus.len()), item: Some(0), sub: None }; }
    }
    if nav.y != 0 {
        let items = &menus[b.menu].1;
        match (b.item, b.sub) {
            (Some(i), Some(s)) => b.sub = Some(around(s, nav.y, items[i].sub.len())),
            (Some(i), None) => b.item = Some(around(i, nav.y, items.len())),
            _ => b.item = Some(0),
        }
    }
    if nav.moved {
        let p = places(b);
        let over = |p: &Place, n| row(p, at, n);
        if let Some(t) = p.titles.iter().position(|r| inside(*r, at)) {
            // Titles follow the pointer once a menu is open.
            if t != b.menu || (nav.click && b.item.is_none()) { b = Bar { menu: t, item: (nav.click || b.item.is_some()).then_some(0), sub: None }; }
            else if nav.click { return (None, None); }
            choose = false;
        } else if let Some(s) = p.sub.as_ref().zip(b.item).and_then(|(p, i)| over(p, menus[b.menu].1[i].sub.len())) { b.sub = Some(s); choose |= nav.click; }
        else if let Some(i) = b.item.and_then(|_| over(&p.list, menus[b.menu].1.len())) { if b.item != Some(i) { b.sub = None; } b.item = Some(i); choose |= nav.click; }
        else if nav.click || (b.item.is_none() && at.y > 24.0) { return (None, None); }
    }
    if choose && let Some(i) = b.item {
        let i = &menus[b.menu].1[i];
        if !i.on { return (Some(b), None); }
        if i.sub.is_empty() { return (None, i.act); }
        // The window, and with it the list of sizes, can change while open.
        match b.sub { Some(s) => return (None, i.sub.get(s).and_then(|i| i.act)), None => b.sub = Some(0) }
    }
    (Some(b), None)
}

fn draw_bar(d: &mut Pen, wide: f32, menus: &[(&'static str, Vec<Item>)], b: Bar) {
    let p = places(d, menus, b);
    pages::strip(d, wide);
    for (i, (m, r)) in menus.iter().zip(&p.titles).enumerate() { d.text(FONT, r[0], 2.0, m.0, if i == b.menu { Vec4::ONE } else { INK }); }
    let mut list = |p: &Place, items: &[Item], pick: Option<usize>| {
        panel(d, p.r[0], p.r[1], p.r[2], p.r[3]);
        for (i, it) in items.iter().enumerate() {
            let y = p.r[1] + 3.0 + i as f32 * ROW;
            let c = match (it.on, Some(i) == pick) { (true, true) => Vec4::ONE, (true, _) => INK, (_, true) => vec4(1.0, 1.0, 1.0, 0.5), _ => FAINT };
            d.text(FONT, p.text, y, &it.text, c);
            d.text(FONT, p.key, y, &it.key, c);
            match it.mark { "" => {} MORE => d.text(FONT, p.r[0] + p.r[2] - 14.0, y, MORE, c), m => d.aligned(FONT, p.text, y, 1.0, m, c) }
        }
    };
    if let Some(i) = b.item {
        let items = &menus[b.menu].1;
        list(&p.list, items, Some(i));
        if let Some(s) = &p.sub { list(s, &items[i].sub, b.sub); }
    }
}

// ---- Windows --------------------------------------------------------------

/// What a window works with for one frame.
struct Cx<'a, 'b> { d: &'a mut Pen<'b>, wide: f32, nav: &'a Nav, at: Vec2, held: bool, pad: bool, /// The controller's button pressed now, and whether it was the one for the menu.
    press: Option<Pad>, stop: bool, hot: &'a mut Option<usize>, grip: &'a mut bool }

/// Lines in the window that lists saves, and how far apart they are.
const LINES: usize = 7;
const PITCH: f32 = 21.0;

impl Window {
    pub fn files(save: bool, tapes: bool, heads: Vec<Head>, fresh: String) -> Self { Window::Files { save, tapes, pick: 0, first: 0, name: None, heads, fresh } }

    fn run(&mut self, cx: &mut Cx, book: &Book, o: &mut Options, keep: &mut bool) -> Option<Ask> {
        let (nav, at) = (cx.nav, cx.at);
        // The cross closes any window that has one.
        let mut close = |cross: [f32; 4]| if nav.click && inside(cross, at) { *keep = false; };
        let near = |r: [f32; 4]| Some(inside(r, at));
        match self {
            Window::Note { text, ok, cross } => {
                let [b, r] = pages::note(cx.d, cx.wide, "Game", text, at, cx.held, *cross);
                if nav.ok || (nav.click && inside(b, at)) { *keep = false; return ok.map(Ask::Do); }
                if *cross { close(r); }
                if nav.back { *keep = false; }
                None
            }
            Window::Book { title, open, fill, report } => {
                let page = &book.pages[*open.last()?];
                let l = lay(book, page, cx.d.a, fill);
                let o = pages::origin(cx.wide, l.size);
                let hot = pointed(&l, cx, o);
                let cross = [o.x + l.size.x - 20.0, o.y - 32.0, 20.0, 20.0];
                let (o, r) = window(cx.d, cx.wide, l.size, title, if *report { None } else { near(cross) });
                l.draw(cx.d, book, page, 0..page.elements.len(), o, hot, cx.held, false);
                if !*report { close(r); if nav.back { *keep = false; } }
                let link = |to: i32| l.spots.iter().find(|s| s.link == to).map(|s| s.link);
                let forward = l.spots.iter().find(|s| (0..BACK).contains(&s.link)).map(|s| s.link);
                let picked = if nav.click { hot.map(|h| l.spots[h].link) } else if *report {
                    // Enter goes on, or tries again; Escape gives up.
                    if nav.ok { if cx.pad || hot.is_some() { hot.map(|h| l.spots[h].link) } else { link(NEXT).or(link(REPLAY)) } } else if nav.back { link(EXIT) } else { None }
                } else if nav.ok || nav.x > 0 { forward } else if nav.x < 0 { link(BACK) } else { None };
                match picked? {
                    REPLAY => Some(Ask::Again), EXIT => Some(Ask::Leave), NEXT => Some(Ask::Next), SAVE => Some(Ask::Do(Act::Save)), LOAD => Some(Ask::Do(Act::Load)),
                    to if to >= BACK => { for _ in BACK..=to { if open.len() > 1 { open.pop(); } } None }
                    to => { if (to as usize) < book.pages.len() { open.push(to as usize); } None }
                }
            }
            Window::Help(rows) => {
                let text = rows.iter().map(|r| format!("{}\r{}\n", r.0, r.1)).collect::<String>();
                let style = book.styles.iter().position(|s| s.name == "IngameNoTabs").unwrap_or(0);
                let page = Page { name: String::new(), elements: vec![Element { what: What::Text([vec![Bit::Style(style)], plain(&text)].concat()), at: [0.0, 0.0, 350.0, 0.0], near: [None; 4], edge: [0, 0] }] };
                let l = lay(book, &page, cx.d.a, &Inserts::new());
                let o = pages::origin(cx.wide, l.size);
                let hit = [o.x + l.size.x - 20.0, o.y - 32.0, 20.0, 20.0];
                let (o, r) = window(cx.d, cx.wide, l.size, "Help", near(hit));
                l.draw(cx.d, book, &page, 0..1, o, None, false, false);
                close(r);
                if nav.ok || nav.back { *keep = false; }
                None
            }
            Window::Controls { pick, first, wait, lost } => controls(cx, o, (pick, first), wait, lost, keep),
            Window::Dials(kind, pick) => { dials(cx, *kind, pick, o, keep); None }
            Window::Files { save, tapes, heads, pick, first, name, fresh } => files(cx, (*save, *tapes), heads, (pick, first), name, fresh, keep),
        }
    }
}

/// The spot under the pointer, or the one that keys or a controller moved to.
fn pointed(l: &Laid, cx: &mut Cx, o: Vec2) -> Option<usize> {
    let n = l.spots.len();
    if cx.nav.moved { *cx.hot = l.spot(cx.at - o); }
    else if cx.pad && n > 0 { *cx.hot = Some(match *cx.hot { None => 0, Some(h) => (h as i32 + cx.nav.x + cx.nav.y).rem_euclid(n as i32) as usize }); }
    cx.hot.filter(|h| *h < n)
}

fn dials(cx: &mut Cx, kind: Dials, pick: &mut usize, set: &mut Options, keep: &mut bool) {
    enum Dial<'a> { Slide(&'a mut u8), Tick(&'a mut bool) }
    let (title, mut rows) = match kind {
        Dials::Volume => ("Volume", vec![("Effects: ", Dial::Slide(&mut set.effects)), ("Music: ", Dial::Slide(&mut set.music)), ("Voice: ", Dial::Slide(&mut set.voice))]),
        Dials::Mouse => ("Mouse Options", vec![("Sensitivity: ", Dial::Slide(&mut set.mouse)), ("Invert: ", Dial::Tick(&mut set.invert))]),
        Dials::Joystick => ("Joystick Options", vec![("Dead zone: ", Dial::Slide(&mut set.dead)), ("Sensitivity: ", Dial::Slide(&mut set.stick))]),
    };
    let (nav, at) = (cx.nav, cx.at);
    let label = rows.iter().map(|r| cx.d.a.width(FONT, r.0)).fold(0.0, f32::max);
    let size = vec2(label + 109.0, rows.len() as f32 * 30.0 - 5.0);
    let o = pages::origin(cx.wide, size);
    let hit = [o.x + size.x - 20.0, o.y - 32.0, 20.0, 20.0];
    let (org, r) = window(cx.d, cx.wide, size, title, Some(inside(hit, at)));
    let n = rows.len();
    if !cx.held { *cx.grip = false; }
    *pick = (*pick as i32 + nav.y).rem_euclid(n as i32) as usize;
    for (i, (name, dial)) in rows.iter_mut().enumerate() {
        let y = org.y + 5.0 + i as f32 * 30.0;
        let x = org.x + label;
        let zone = [x + 2.0, y - 5.0, 104.0, 25.0];
        if nav.click && inside(zone, at) { *pick = i; *cx.grip = true; }
        cx.d.aligned(FONT, x, y, 1.0, name, INK);
        let on = i == *pick;
        if on { let c = vec4(0.1, 0.12, 0.1, 0.6); for r in [[zone[0], zone[1], 104.0, 1.0], [zone[0], zone[1] + 24.0, 104.0, 1.0], [zone[0], zone[1], 1.0, 25.0], [zone[0] + 103.0, zone[1], 1.0, 25.0]] { cx.d.rect(r[0], r[1], r[2], r[3], c); } }
        match dial {
            Dial::Slide(v) => {
                if on && *cx.grip { **v = ((at.x - x - 10.0) / 88.0 * 100.0).round().clamp(0.0, 100.0) as u8; }
                if on { **v = (**v as i32 + nav.x * 5).clamp(0, 100) as u8; }
                cx.d.rect(x + 5.0, y + 4.0, 98.0, 4.0, vec4(0.1, 0.12, 0.1, 0.65));
                cx.d.frame("TrackBar", 0, vec2(x + 4.0 + **v as f32 * 0.88, y - 3.0), Vec4::ONE);
            }
            Dial::Tick(v) => {
                if on && (nav.x != 0 || nav.ok || (nav.click && inside(zone, at))) { **v = !**v; }
                cx.d.frame("CheckBox", **v as usize, vec2(x + 5.0, y - 1.0), Vec4::ONE);
            }
        }
    }
    let ticked = matches!(rows[*pick].1, Dial::Tick(_));
    if nav.back || (nav.ok && !ticked) || (nav.click && inside(r, at)) { *keep = false; }
}

fn files(cx: &mut Cx, (save, tapes): (bool, bool), heads: &[Head], (pick, first): (&mut usize, &mut usize), name: &mut Option<String>, fresh: &str, keep: &mut bool) -> Option<Ask> {
    let (nav, at) = (cx.nav, cx.at);
    let n = heads.len() + save as usize;
    let size = vec2(334.0, 147.0);
    let o = pages::origin(cx.wide, size);
    let hit = [o.x + size.x - 20.0, o.y - 32.0, 20.0, 20.0];
    let (o, r) = window(cx.d, cx.wide, size, match (save, tapes) { (true, false) => "Save Game", (false, false) => "Load Game", (true, _) => "Save Recording", _ => "Recordings" }, Some(inside(hit, at)));
    let (up, down) = ([o.x + 300.0, o.y, 34.0, 34.0], [o.x + 300.0, o.y + 113.0, 34.0, 34.0]);
    let line = |i: usize| [o.x, o.y + i as f32 * PITCH, 298.0, PITCH];
    if let Some(t) = name {
        edit(t, nav, NAME);
        if nav.back { *name = None; }
        else if nav.ok { let t = t.trim().to_string(); *keep = false; let t = if t.is_empty() { fresh.into() } else { t }; return Some(if tapes { Ask::Keep(t) } else { Ask::Save(t) }); }
    } else {
        let step = nav.y + nav.wheel + (nav.click && inside(down, at)) as i32 - (nav.click && inside(up, at)) as i32;
        *pick = (*pick as i32 + step).clamp(0, n.max(1) as i32 - 1) as usize;
        let over = (0..LINES).find(|&i| inside(line(i), at) && *first + i < n);
        if nav.click && let Some(i) = over { *pick = *first + i; }
        if nav.back || (nav.click && inside(r, at)) { *keep = false; }
        else if n > 0 && (nav.ok || (nav.click && over.is_some())) {
            if !save { *keep = false; return Some(if tapes { Ask::Tape(*pick) } else { Ask::Open(heads[*pick].clone()) }); }
            // A controller can't type, so it gets a name to start from.
            *name = Some(match heads.get(*pick) { Some(h) => h.name.clone(), None if cx.pad => fresh.into(), None => String::new() });
        }
        *first = (*first).clamp((*pick + 1).saturating_sub(LINES), *pick);
    }
    for i in 0..LINES.min(n - *first) {
        let k = *first + i;
        let y = o.y + 1.0 + i as f32 * PITCH;
        let c = if k == *pick { Vec4::ONE } else { INK };
        let t = match &*name { Some(t) if k == *pick => t.as_str(), _ => heads.get(k).map_or("<new>", |h| &h.name) };
        cx.d.text(FONT, o.x + 3.0, y, t, c);
        if name.is_some() && k == *pick { let x = o.x + 4.0 + cx.d.a.width(FONT, t); cx.d.rect(x, y, 1.0, 13.0, vec4(0.1, 0.1, 0.1, 1.0)); }
    }
    scroller(cx, [up, down], if n > LINES { *first as f32 / (n - LINES) as f32 } else { 0.0 });
    None
}

/// The arrows beside a list, and between them how far down it is, from 0 to 1.
fn scroller(cx: &mut Cx, [up, down]: [[f32; 4]; 2], far: f32) {
    for (pic, r) in [("GameSBUpArrow", up), ("GameSBDownArrow", down)] { cx.d.frame(pic, inside(r, cx.at) as usize * (1 + cx.held as usize), vec2(r[0], r[1]), Vec4::ONE); }
    cx.d.frame("GameSBVerThumb", 0, vec2(up[0], up[1] + 39.0 + far * (down[1] - up[1] - 54.0)), Vec4::ONE);
}

/// Rows of controls in view.
const ROWS: usize = 14;
/// The controls, each with two keys and a button. The last row sets them all back.
fn controls(cx: &mut Cx, o: &mut Options, (pick, first): (&mut (usize, usize), &mut usize), wait: &mut bool, lost: &mut Option<usize>, keep: &mut bool) -> Option<Ask> {
    const STOPS: [f32; 4] = [150.0, 248.0, 346.0, 460.0];
    let (nav, at, n) = (cx.nav, cx.at, binds::COUNT + 1);
    let size = vec2(500.0, (ROWS + 1) as f32 * ROW + 28.0);
    let org = pages::origin(cx.wide, size);
    let (org, cross) = window(cx.d, cx.wide, size, "Controls", Some(inside([org.x + size.x - 20.0, org.y - 32.0, 20.0, 20.0], at)));
    let top = org.y + ROW + 4.0;
    let end = top + ROWS as f32 * ROW;
    let (up, down) = ([org.x + 466.0, top, 34.0, 34.0], [org.x + 466.0, end - 34.0, 34.0, 34.0]);
    let l = o.layout;
    let mut ask = None;
    if *wait {
        let (row, col) = *pick;
        let press = cx.press;
        if cx.stop || matches!(nav.raw, Some(Raw::Key(sdl3::keyboard::Keycode::Escape, _))) || (col < 2 && press.is_some()) { *wait = false; }
        else if col == 2 { if let Some(p) = press { (*lost, *wait) = (o.binds.set_pad(row, p), false); } else if nav.click { *wait = false; } }
        else if let Some(r) = nav.raw.filter(|r| Binds::fits(row, *r)) { (*lost, *wait) = (o.binds.set(l, row, col, r), false); }
    } else {
        let step = nav.y + nav.wheel + (nav.click && inside(down, at)) as i32 - (nav.click && inside(up, at)) as i32;
        pick.0 = (pick.0 as i32 + step).clamp(0, n as i32 - 1) as usize;
        pick.1 = (pick.1 as i32 + nav.x).clamp(0, 2) as usize;
        if step != 0 || nav.x != 0 { *lost = None; }
        // Where the pointer is: a row, and one of its columns.
        let over = (0..ROWS).find(|&i| inside([org.x, top + i as f32 * ROW, STOPS[3], ROW], at)).map(|i| *first + i).filter(|i| *i < n);
        let chosen = if nav.click { over.is_some_and(|i| {
            let col = (0..3).find(|&c| at.x - org.x >= STOPS[c] && at.x - org.x < STOPS[c + 1]);
            *pick = (i, col.unwrap_or(pick.1));
            col.is_some() || i + 1 == n
        }) } else { nav.ok };
        if nav.back || (nav.click && inside(cross, at)) { *keep = false; }
        else if pick.0 + 1 == n { if chosen { (*lost, ask) = (None, Some(Ask::Do(Act::Reset(false)))); } }
        else if chosen { (*wait, *lost) = (true, None); }
        else if cx.press == Some(Pad::Y) || matches!(nav.raw, Some(Raw::Key(sdl3::keyboard::Keycode::Delete | sdl3::keyboard::Keycode::Backspace, _))) { o.binds.clear(l, pick.0, pick.1); *lost = None; }
    }
    *first = (*first).clamp((pick.0 + 1).saturating_sub(ROWS), pick.0).min(n - ROWS);

    for (x, t) in [(STOPS[0], "Keyboard"), (STOPS[2], "Joystick")] { cx.d.text(FONT, org.x + x + 4.0, org.y, t, pages::TITLE); }
    for i in *first..*first + ROWS {
        let y = top + (i - *first) as f32 * ROW;
        let on = i == pick.0;
        cx.d.text(FONT, org.x + 3.0, y + 1.0, if i + 1 == n { "Default" } else { binds::name(i) }, if on { Vec4::ONE } else { INK });
        if i + 1 == n { continue; }
        let keys = o.binds.keys(l, i);
        for (c, t) in [keys[0].label(), keys[1].label(), o.binds.pad(i).label().into()].into_iter().enumerate() {
            let here = on && c == pick.1;
            if here { cx.d.rect(org.x + STOPS[c], y - 1.0, STOPS[c + 1] - STOPS[c] - 2.0, ROW, vec4(0.1, 0.12, 0.1, 0.6)); }
            let t = if here && *wait { "..." } else if t.is_empty() { "-" } else { &t };
            cx.d.text(FONT, org.x + STOPS[c] + 4.0, y + 1.0, t, if here { Vec4::ONE } else { INK });
        }
    }
    let foot: Cow<str> = match (*wait, *lost) {
        (true, _) if pick.1 == 2 => "Press a controller button".into(),
        (true, _) => "Press a key or mouse button".into(),
        (_, Some(i)) => format!("Taken from {}", binds::name(i)).into(),
        _ if cx.pad => "A: Change    Y: Clear".into(),
        _ => "Enter: Change    Delete: Clear".into(),
    };
    cx.d.aligned(FONT, org.x + size.x / 2.0, end + 9.0, 0.5, &foot, if *wait || lost.is_some() { Vec4::ONE } else { INK });
    scroller(cx, [up, down], *first as f32 / (n - ROWS) as f32);
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all() -> Vec<(&'static str, Vec<Item>)> { menus(&State { wingmen: true, guns: vec![1, 2], ..Default::default() }, &Options::default()) }
    fn go(b: Bar, nav: Nav) -> (Option<Bar>, Option<Act>) { steer(b, &all(), &nav, |_| Places { titles: vec![], list: Place { r: [0.0; 4], text: 0.0, key: 0.0 }, sub: None }, Vec2::ZERO) }
    fn names(s: &State) -> Vec<&'static str> { menus(s, &Options::default()).iter().map(|m| m.0).collect() }

    #[test]
    fn menus_suit_the_battle() {
        assert_eq!(names(&State::default()), ["Game", "View", "Options", "Weapon", "Misc"]);
        assert_eq!(names(&State { wingmen: true, ..Default::default() })[4], "Wingmen");
        let m = menus(&State { training: true, ..Default::default() }, &Options::default());
        assert_eq!(m[0].1.iter().map(|i| &*i.text).collect::<Vec<_>>(), ["Exit"]);
        // Recordings are only heard of once they are wanted.
        let lists = |tape, record| menus(&State { tape, ..Default::default() }, &Options { record, ..Default::default() })[0].1.iter().any(|i| i.text == "Recordings");
        assert_eq!([lists(false, false), lists(false, true), lists(true, true)], [false, true, false]);
        assert_eq!(names(&State { tape: true, wingmen: true, ..Default::default() }), ["Game", "View", "Options", "Speed", "Misc"]);
        let m = all();
        assert_eq!(m[3].1.iter().map(|i| i.on).collect::<Vec<_>>(), [false, true, true, false, false, false]);
        assert!(!m[0].1[4].on && menus(&State { done: true, ..Default::default() }, &Options::default())[0].1[4].on);
    }
    #[test]
    fn keys_walk_the_bar() {
        let at = |menu, item, sub| Bar { menu, item: Some(item), sub };
        assert_eq!(go(at(0, 0, None), Nav { y: -1, ..Default::default() }).0, Some(at(0, 6, None)));
        assert_eq!(go(at(0, 3, None), Nav { x: -1, ..Default::default() }).0, Some(at(5, 0, None)));
        assert_eq!(go(at(0, 1, None), Nav { ok: true, ..Default::default() }), (None, Some(Act::Load)));
        // Items that can't be used now do nothing.
        assert_eq!(go(at(0, 4, None), Nav { ok: true, ..Default::default() }), (Some(at(0, 4, None)), None));
        // The key layout has a menu of its own.
        assert_eq!(go(at(2, 6, None), Nav { x: 1, ..Default::default() }).0, Some(at(2, 6, Some(0))));
        assert_eq!(go(at(2, 6, Some(0)), Nav { ok: true, ..Default::default() }), (None, Some(Act::Keys(Layout::Original))));
        assert_eq!(go(at(2, 6, Some(0)), Nav { back: true, ..Default::default() }).0, Some(at(2, 6, None)));
        assert_eq!(go(at(2, 6, None), Nav { back: true, ..Default::default() }), (None, None));
    }
    #[test]
    fn a_controller_can_change_its_own_buttons() {
        use crate::render::Batch;
        use thunder_brigade::{assets::ui::Atlas, input::PadState};
        let (a, book, mut o, mut hands) = (Atlas::blank(vec![]), Book::default(), Options::default(), Hands::new(Some(PadState::default())));
        let mut f = Front::default();
        f.show(Window::Controls { pick: (0, 2), first: 0, wait: false, lost: None });
        let rest = PadState::default();
        // Presses a button and lets go; gives what was asked for.
        let mut press = |f: &mut Front, o: &mut Options, p: PadState| [p, rest].into_iter().filter_map(|p| {
            let mut nav = Nav::default();
            hands.pad(&mut nav, p);
            let mut d = Pen { b: Batch::new([0.0; 2]), glass: Batch::new([0.0; 2]), a: &a, s: 1.0, dx: 0.0, dy: 0.0 };
            f.run(&mut d, 640.0, &nav, &hands, &book, &State::default(), o)
        }).count();
        let (ok, back, down) = (PadState { climb: true, ..rest }, PadState { descend: true, ..rest }, PadState { dpad: [false, false, true, false], ..rest });
        for _ in 0..4 { press(&mut f, &mut o, down); }
        // The button that goes back can be chosen too, and the one for the menu can't.
        for p in [ok, back] { press(&mut f, &mut o, p); }
        assert_eq!((o.binds.pad(4), o.binds.pad(5), f.open()), (Pad::B, Pad::None, true));
        for p in [ok, PadState { pause: true, ..rest }] { press(&mut f, &mut o, p); }
        assert_eq!((o.binds.pad(4), f.open()), (Pad::B, true));
        press(&mut f, &mut o, PadState { target: true, ..rest });
        assert_eq!(o.binds.pad(4), Pad::None);
        for _ in 0..binds::COUNT { press(&mut f, &mut o, down); }
        assert_eq!(press(&mut f, &mut o, ok), 1);
        press(&mut f, &mut o, back);
        assert!(!f.open());
    }
    #[test]
    fn the_pointer_opens_and_chooses() {
        let place = |_| Places { titles: vec![[20.0, 0.0, 42.0, 18.0], [72.0, 0.0, 38.0, 18.0]], list: Place { r: [2.0, 21.0, 196.0, 117.0], text: 19.0, key: 133.0 }, sub: None };
        let go = |b, click, at| steer(b, &all(), &Nav { moved: true, click, ..Default::default() }, place, at);
        assert_eq!(go(Bar::default(), true, vec2(80.0, 8.0)).0, Some(Bar { menu: 1, item: Some(0), sub: None }));
        assert_eq!(go(Bar::default(), false, vec2(300.0, 200.0)).0, None);
        let open = Bar { menu: 0, item: Some(0), sub: None };
        assert_eq!(go(open, false, vec2(50.0, 45.0)).0, Some(Bar { item: Some(1), ..open }));
        assert_eq!(go(open, true, vec2(50.0, 45.0)), (None, Some(Act::Load)));
        assert_eq!(go(open, true, vec2(400.0, 300.0)), (None, None));
    }
}
