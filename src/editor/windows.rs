//! The editor's windows: lists of scenarios, options, the summary and information.
//! They are the white ones of the game's other screens, and each can be worked
//! with a pointer, with keys or with a controller.
use crate::{hud::Pen, menu, nav::{Hands, Nav, edit}, options::replace, pages::{Inserts, inside, lay}, report, saves::NAME};
use glam::{Vec2, Vec4, vec2, vec4};
use sdl3::keyboard::Keycode;
use std::fs;
use thunder_brigade::assets::{draft::{Draft, Rules}, page::{BACK, Book, What}, scenario::Scenario, source::{SINGLES, Source, file_name}, ui::Atlas};

/// The pictures that the windows need.
pub const PICTURES: [&str; 13] = ["CloseButton", "OkButton", "YesButton", "NoButton", "AbortButton", "SBUpArrow", "SBDownArrow", "SBVerThumb", "CheckBox", "TrackBar", "WrNextPageButton", "WrPrevPageButton", "ModelBackground"];

const NAVY: Vec4 = vec4(0.0, 0.0, 0.42, 1.0);
const INK: Vec4 = vec4(0.0, 0.0, 0.35, 1.0);
/// What is picked, or has the keys.
const BRIGHT: Vec4 = vec4(0.0, 0.0, 1.0, 1.0);
const GREY: Vec4 = vec4(0.52, 0.51, 0.52, 1.0);
const SHADOW: Vec4 = vec4(0.0, 0.0, 0.0, 0.5);
const TEMPLATES: &str = "scenario templates/";
/// Lines in the window that lists scenarios.
const ROWS: usize = 6;
/// The most that can be typed into a description.
const LONGEST: usize = 1000;
/// Where the slider can stop, in seconds; the last is never.
const STEPS: [Option<f32>; 34] = {
    let mut v = [None; 34];
    let mut i = 0;
    // Quarters of a minute up to the first, then whole ones up to 29.
    while i < 33 { v[i] = Some(if i < 4 { i as f32 * 15.0 } else { (i - 3) as f32 * 60.0 }); i += 1; }
    v
};

pub enum Sheet { New, Load, Save, Options, Summary, /// About a kind of object.
    Info(String), /// Save changes? What was asked for comes after.
    Warning(After), /// A message with an OK button.
    Note(String) }
/// What waits for the player to decide about unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum After { New, Load, Leave }
pub enum Said { /// Start afresh from this template.
    Fresh(Draft), /// Another scenario was opened, by name.
    Opened(String, Draft), /// It was saved under this name.
    Saved(String), /// Go on, whether it was saved or not.
    Go(After) }

#[derive(Default)]
pub struct Windows { open: Vec<Win>, /// What to do once a save has worked.
    after: Option<After>, /// What is still to be said.
    queued: Option<Said>, model: Option<(String, [f32; 4])> }

struct Win { kind: Kind, /// Input that brought a window up mustn't work it too.
    seen: bool }

enum Kind {
    /// Not yet shown, so not yet filled.
    Wanted(Sheet),
    Files(Files),
    Options(Box<Form>),
    Summary { fill: Inserts, table: bool },
    Info(String),
    Warning(After, usize),
    Note(String),
}

#[derive(Clone, Copy, PartialEq)]
enum List { New, Load, Save }
/// Scenarios to choose from. When saving, the last line is for a new one, and a
/// name can be typed.
struct Files { list: List, /// Names and paths.
    rows: Vec<(String, String)>, pick: usize, first: usize, typing: Option<String> }

/// Scenario Options. The focus is on the description, the tick for tanks, the
/// slider, the three ticks for disclosing, or OK.
struct Form { rules: Rules, focus: usize, text: Vec<char>, at: usize, first: usize, grip: bool }
const BOX: usize = 0;
const SLIDER: usize = 2;
const OK: usize = 6;

/// What a window leads to.
enum Step { Stay, Close, /// Open another in its place.
    Turn(Sheet), /// Open another over it.
    Over(Sheet), Say(Said) }

/// What a window works with for one frame.
struct Cx<'a, 'b> { d: &'a mut Pen<'b>, nav: &'a Nav, at: Vec2, held: bool, pad: bool }
impl Cx<'_, '_> {
    fn clicked(&self, r: [f32; 4]) -> bool { self.nav.click && inside(r, self.at) }
    /// A button of the game's, lit under the pointer or with the keys on it.
    /// Gives whether it was clicked.
    fn button(&mut self, picture: &str, at: Vec2, lit: bool) -> bool {
        let size = self.d.a.frames(picture).first().map_or(vec2(78.0, 32.0), |f| vec2(f.w, f.h));
        let r = [at.x, at.y, size.x, size.y];
        let on = inside(r, self.at);
        self.d.frame(picture, if on && self.held { 2 } else { (on || lit) as usize }, at, Vec4::ONE);
        self.clicked(r)
    }
    /// A white panel with a title, in the middle of the screen with its shadow.
    /// Gives where it starts.
    fn window(&mut self, w: f32, h: f32, title: &str) -> Vec2 {
        let o = vec2(((632.0 - w) / 2.0).floor(), ((472.0 - h) / 2.0).floor());
        let d = &mut *self.d;
        d.rect(o.x + w, o.y + 8.0, 8.0, h, SHADOW);
        d.rect(o.x + 8.0, o.y + h, w - 8.0, 8.0, SHADOW);
        d.rect(o.x, o.y, w, h, Vec4::ONE);
        d.rect(o.x + 2.0, o.y + 3.0, w - 4.0, 22.0, NAVY);
        d.aligned("BigFont", o.x + w / 2.0, o.y + 5.0, 0.5, title, Vec4::ONE);
        o
    }
}

impl Windows {
    pub fn show(&mut self, s: Sheet) { self.open.push(Win { kind: Kind::Wanted(s), seen: false }); }
    pub fn open(&self) -> bool { !self.open.is_empty() || self.queued.is_some() }
    pub fn typing(&self) -> bool {
        match self.open.last().map(|w| &w.kind) { Some(Kind::Files(f)) => f.typing.is_some(), Some(Kind::Options(f)) => f.focus == BOX, _ => false }
    }
    /// The turning model that the top window shows: its name and where it goes.
    pub fn model(&self) -> Option<(String, [f32; 4])> { self.model.clone() }

    /// One frame of the top window's input, and drawing them all.
    #[allow(clippy::too_many_arguments)]
    pub fn run(&mut self, d: &mut Pen, book: &Book, nav: &Nav, hands: &Hands, src: &Source, draft: &mut Draft, name: &str) -> Option<Said> {
        self.model = None;
        let said = self.queued.take();
        for w in &mut self.open {
            if let Kind::Wanted(s) = &w.kind { w.kind = fill(s, book, src, draft, name); }
        }
        let at = hands.at / d.s - vec2(d.dx, d.dy);
        let (n, none) = (self.open.len(), Nav::default());
        let mut step = Step::Stay;
        for (i, w) in self.open.iter_mut().enumerate() {
            let top = i + 1 == n;
            let nav = if top && w.seen { nav } else { &none };
            w.seen = true;
            let mut cx = Cx { d, nav, at: if top { at } else { Vec2::splat(-1.0) }, held: top && hands.held, pad: hands.pad };
            let s = match &mut w.kind {
                Kind::Files(f) => f.run(&mut cx, src, draft),
                Kind::Options(f) => f.run(&mut cx, draft),
                Kind::Summary { fill, table } => summary(&mut cx, book, fill, table),
                Kind::Info(kind) => {
                    let (s, model) = info(&mut cx, book, kind);
                    if top { self.model = model; }
                    s
                }
                Kind::Warning(after, pick) => warning(&mut cx, *after, pick),
                Kind::Note(text) => note(&mut cx, text),
                Kind::Wanted(_) => Step::Stay,
            };
            if top { step = s; }
        }
        match step {
            Step::Stay => {}
            Step::Close => {
                // Closing the window that saves gives up what was to follow.
                if let Some(Win { kind: Kind::Files(Files { list: List::Save, .. }), .. }) = self.open.pop() { self.after = None; }
            }
            Step::Turn(s) => {
                if let Some(Win { kind: Kind::Warning(after, _), .. }) = self.open.pop() { self.after = Some(after); }
                self.show(s);
            }
            Step::Over(s) => self.show(s),
            Step::Say(s) => {
                self.open.pop();
                if matches!(s, Said::Saved(_)) { self.queued = self.after.take().map(Said::Go); }
                return Some(s);
            }
        }
        said
    }
}

/// Makes a window ready to be shown.
fn fill(s: &Sheet, book: &Book, src: &Source, draft: &Draft, name: &str) -> Kind {
    let files = |list| Kind::Files(Files { list, rows: scenarios(src, list), pick: 0, first: 0, typing: None });
    match s {
        Sheet::New => files(List::New),
        Sheet::Load => files(List::Load),
        Sheet::Save => {
            let mut f = Files { list: List::Save, rows: scenarios(src, List::Save), pick: 0, first: 0, typing: None };
            // As the original has it, the line for a new one is picked.
            f.pick = f.rows.len();
            Kind::Files(f)
        }
        Sheet::Options => {
            let rules = draft.rules();
            let text: Vec<char> = rules.description.chars().collect();
            Kind::Options(Box::new(Form { at: text.len(), text, rules, focus: 1, first: 0, grip: false }))
        }
        Sheet::Summary => match Scenario::parse(&draft.bytes()) {
            Ok(s) => Kind::Summary { fill: report::figures(book, &s), table: false },
            Err(e) => { eprintln!("{name}: {e}"); Kind::Note("File read error".into()) }
        },
        Sheet::Info(kind) => Kind::Info(kind.clone()),
        Sheet::Warning(a) => Kind::Warning(*a, 0),
        Sheet::Note(t) => Kind::Note(t.clone()),
    }
}

/// The names and paths that a list shows.
fn scenarios(src: &Source, list: List) -> Vec<(String, String)> {
    let (folder, end) = if list == List::New { (TEMPLATES, ".sct") } else { (SINGLES, ".sce") };
    src.list().filter(|f| f.0.starts_with(folder) && f.0.ends_with(end))
        .map(|f| (src.title(&f.0).unwrap_or_else(|| menu::short(f.0.trim_end_matches(end))), f.0.into_owned())).collect()
}

/// Reads a scenario or a template, and sees that its planet is there.
fn open(src: &Source, path: &str) -> Result<Draft, String> {
    let data = src.read(path).map_err(|e| e.to_string())?;
    let s = Scenario::parse(&data)?;
    src.later(&format!("planets/{}.lcs", s.terrain)).map_err(|e| e.to_string())?;
    Draft::parse(&data)
}

/// Writes a scenario into the player's folder, over one that had the name, and
/// gives the name it has now. The name of one of the game's own makes a file that
/// stands in front of it.
fn write(src: &Source, rows: &[(String, String)], name: &str, data: &[u8]) -> Result<String, String> {
    let failed = |e: std::io::Error| { eprintln!("{name}: {e}"); "File write error".to_string() };
    let folder = src.own.as_ref().ok_or("File write error")?;
    let same = rows.iter().find(|r| r.0.to_lowercase() == name.to_lowercase());
    let old = same.and_then(|r| src.own_file(&r.1));
    // A file that was put there by hand keeps its own way of spelling.
    let file = match &old { Some(p) if same.is_some_and(|r| r.0 == name) => p.clone(), _ => folder.join(file_name(name)) };
    // Capitals alone make no other file on some systems, so it's renamed first.
    if let Some(p) = old.filter(|p| *p != file) && p.file_name().map(|n| n.to_ascii_lowercase()) == file.file_name().map(|n| n.to_ascii_lowercase()) { fs::rename(&p, &file).map_err(failed)?; }
    replace(&file, data).map_err(failed)?;
    let path = format!("{SINGLES}{}", file.file_name().unwrap_or_default().to_string_lossy());
    Ok(src.title(&path).unwrap_or_else(|| name.into()))
}

/// A name to start from, for whoever can't type.
fn fresh(rows: &[(String, String)]) -> String {
    (1..).map(|n| format!("Untitled {n}")).find(|n| !rows.iter().any(|r| r.0.eq_ignore_ascii_case(n))).unwrap()
}

impl Files {
    fn run(&mut self, cx: &mut Cx, src: &Source, draft: &mut Draft) -> Step {
        let save = self.list == List::Save;
        let title = match self.list { List::New => "New Scenario", List::Load => "Load Scenario", List::Save => "Save Scenario" };
        let n = self.rows.len() + save as usize;
        let o = cx.window(331.0, 206.0, title);
        let (cross, up, down) = (vec2(o.x + 289.0, o.y + 8.0), vec2(o.x + 289.0, o.y + 46.0), vec2(o.x + 289.0, o.y + 164.0));
        let closed = cx.button("CloseButton", cross, false);
        let step = cx.button("SBDownArrow", down, false) as i32 - cx.button("SBUpArrow", up, false) as i32;
        let line = |i: usize| [o.x + 6.0, o.y + 45.0 + i as f32 * 25.0, 279.0, 25.0];
        let over = (0..ROWS).find(|&i| inside(line(i), cx.at) && self.first + i < n).map(|i| self.first + i);
        let clicked = over.filter(|_| cx.nav.click);
        let mut chosen = false;
        if let Some(t) = &mut self.typing {
            edit(t, cx.nav, NAME);
            if closed { return Step::Close; }
            // Another line takes its name; the same one again is as good as Enter.
            if let Some(i) = clicked && i != self.pick { self.pick = i; *t = self.rows.get(i).map_or(String::new(), |r| r.0.clone()); }
            else { chosen = cx.nav.ok || clicked.is_some(); }
            if cx.nav.back { self.typing = None; chosen = false; }
        } else {
            if closed || cx.nav.back { return Step::Close; }
            self.pick = (self.pick as i32 + cx.nav.y + cx.nav.wheel + step).clamp(0, n.max(1) as i32 - 1) as usize;
            if cx.nav.moved && let Some(i) = over { self.pick = i; }
            if let Some(i) = clicked { self.pick = i; }
            if n > 0 && (cx.nav.ok || clicked.is_some()) {
                match self.rows.get(self.pick) {
                    Some((name, path)) if !save => return match open(src, path) {
                        Ok(d) => Step::Say(if self.list == List::New { Said::Fresh(d) } else { Said::Opened(name.clone(), d) }),
                        Err(e) => { eprintln!("{path}: {e}"); Step::Over(Sheet::Note("File read error".into())) }
                    },
                    row => self.typing = Some(match row { Some(r) => r.0.clone(), None if cx.pad => fresh(&self.rows), None => String::new() }),
                }
            }
        }
        self.first = self.first.clamp((self.pick + 1).saturating_sub(ROWS), self.pick);
        for i in 0..ROWS.min(n - self.first) {
            let k = self.first + i;
            let y = o.y + 47.0 + i as f32 * 25.0;
            let typed = self.typing.as_deref().filter(|_| k == self.pick);
            let t = typed.or(self.rows.get(k).map(|r| r.0.as_str())).unwrap_or("<new>");
            let font = if cx.d.a.width("BigFont", t) <= 270.0 { "BigFont" } else { "SmallFont" };
            cx.d.text(font, o.x + 12.0, y, t, if k == self.pick { BRIGHT } else { INK });
            if typed.is_some() { let x = o.x + 13.0 + cx.d.a.width(font, t); cx.d.rect(x, y + 1.0, 1.0, 16.0, BRIGHT); }
        }
        let far = if n > ROWS { self.first as f32 / (n - ROWS) as f32 } else { 0.0 };
        cx.d.frame("SBVerThumb", 0, vec2(o.x + 289.0, o.y + 83.0 + far * 72.0), Vec4::ONE);
        if chosen && let Some(t) = self.typing.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            return match write(src, &self.rows, t, &draft.bytes()) {
                Ok(name) => { draft.saved(); Step::Say(Said::Saved(name)) }
                Err(e) => Step::Over(Sheet::Note(e)),
            };
        }
        Step::Stay
    }
}

/// Where each line of a text in a box begins and ends, broken at spaces to fit.
fn lines(t: &[char], wide: f32, width: impl Fn(char) -> f32) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut from = 0;
    loop {
        let (mut i, mut x, mut space) = (from, 0.0, None);
        while i < t.len() && t[i] != '\n' && (i == from || t[i] == ' ' || x + width(t[i]) <= wide) {
            if t[i] == ' ' { space = Some(i); }
            x += width(t[i]);
            i += 1;
        }
        if i == t.len() { out.push((from, i)); return out; }
        if t[i] == '\n' { out.push((from, i)); from = i + 1; continue; }
        let end = space.map_or(i, |s| s + 1);
        out.push((from, end));
        from = end;
    }
}
/// The line that the cursor is on.
fn line_of(lines: &[(usize, usize)], at: usize) -> usize { lines.iter().rposition(|l| l.0 <= at).unwrap_or(0) }
/// The place on a line that is nearest to `x` from its start.
fn place(t: &[char], lines: &[(usize, usize)], n: usize, x: f32, width: impl Fn(char) -> f32) -> usize {
    let (from, end) = lines[n];
    // The end of a line that was broken to fit belongs to the next one.
    let last = if lines.get(n + 1).is_some_and(|next| next.0 == end) { end.saturating_sub(1) } else { end };
    let (mut i, mut far) = (from, 0.0);
    while i < last && far + width(t[i]) / 2.0 < x { far += width(t[i]); i += 1; }
    i
}

impl Form {
    /// Keys for the text box. Gives false once they have left it.
    fn write(&mut self, nav: &Nav, wide: f32, width: impl Fn(char) -> f32 + Copy) -> bool {
        if nav.back || nav.key == Some(Keycode::Tab) { return false; }
        for _ in 0..nav.erase { if self.at > 0 { self.at -= 1; self.text.remove(self.at); } }
        if nav.key == Some(Keycode::Delete) && self.at < self.text.len() { self.text.remove(self.at); }
        // The fonts only have the characters of western Europe, and a scenario
        // file has no way to hold a backslash.
        // A controller can't take a line break away again, so it mustn't put one in.
        for c in nav.text.chars().chain((nav.ok && !nav.pad.2).then_some('\n')).filter(|&c| (c == '\n' || !c.is_control()) && (c as u32) < 256 && c != '\\') {
            if self.text.len() < LONGEST { self.text.insert(self.at, c); self.at += 1; }
        }
        self.at = (self.at as i32 + nav.x).clamp(0, self.text.len() as i32) as usize;
        let l = lines(&self.text, wide, width);
        let n = line_of(&l, self.at);
        if nav.key == Some(Keycode::Home) { self.at = l[n].0; }
        if nav.key == Some(Keycode::End) { self.at = place(&self.text, &l, n, f32::MAX, width); }
        let step = nav.y + nav.wheel;
        if step > 0 && n + 1 == l.len() { return false; }
        if step != 0 {
            let x = self.text[l[n].0..self.at].iter().map(|&c| width(c)).sum();
            self.at = place(&self.text, &l, (n as i32 + step).clamp(0, l.len() as i32 - 1) as usize, x, width);
        }
        true
    }

    /// Moves the slider to the next stop one way or the other.
    fn nudge(&mut self, by: i32) {
        let v = |s: Option<f32>| s.unwrap_or(f32::INFINITY);
        let now = v(self.rules.regen_buildings);
        let next = if by > 0 { STEPS.iter().find(|&&s| v(s) > now) } else if by < 0 { STEPS.iter().rfind(|&&s| v(s) < now) } else { None };
        if let Some(&s) = next { self.rules.regen_buildings = s; }
    }

    fn run(&mut self, cx: &mut Cx, draft: &mut Draft) -> Step {
        const WIDE: f32 = 242.0;
        const PITCH: f32 = 15.0;
        const SHOWN: usize = 6;
        /// The middle of each tick's line, and of the slider's.
        const Y: [f32; 7] = [88.0, 141.0, 181.0, 201.0, 221.0, 241.0, 269.0];
        let o = cx.window(271.0, 295.0, "Scenario Options");
        let cross = cx.button("CloseButton", vec2(o.x + 229.0, o.y + 6.0), false);
        let frame = [o.x + 11.0, o.y + 43.0, 250.0, 90.0];
        let a: &Atlas = cx.d.a;
        let glyphs = a.frames("SmallFont");
        let width = |c: char| glyphs.get(c as usize).map_or(0.0, |g| g.w);
        let (nav, at) = (cx.nav, cx.at);
        if self.focus == BOX {
            if !self.write(nav, WIDE, width) { self.focus = 1; }
        } else {
            if nav.back { return Step::Close; }
            if nav.key == Some(Keycode::Tab) { self.focus = (self.focus + 1) % (OK + 1); }
            else { self.focus = (self.focus as i32 + nav.y).clamp(0, OK as i32) as usize; }
            if self.focus == SLIDER { self.nudge(nav.x); }
        }
        if cross { return Step::Close; }
        if cx.clicked(frame) {
            self.focus = BOX;
            let l = lines(&self.text, WIDE, width);
            let n = (self.first + ((at.y - frame[1] - 3.0) / PITCH).max(0.0) as usize).min(l.len() - 1);
            self.at = place(&self.text, &l, n, at.x - frame[0] - 4.0, width);
        }
        let track = [o.x + 9.0, o.y + 172.0, 100.0, 19.0];
        if !cx.held { self.grip = false; }
        if cx.clicked(track) { (self.focus, self.grip) = (SLIDER, true); }
        if self.grip {
            let n = ((at.x - o.x - 16.0) / 83.0 * (STEPS.len() - 1) as f32).round().clamp(0.0, (STEPS.len() - 1) as f32);
            self.rules.regen_buildings = STEPS[n as usize];
        }
        // The first press of a key that leaves the box mustn't also act.
        let pressed = nav.ok && self.focus != BOX;
        let r = &mut self.rules;
        let ticks = [(1, "Regenerate tanks", &mut r.regen_tanks), (3, "Disclose targets", &mut r.disclose_targets), (4, "Disclose installations", &mut r.disclose_buildings), (5, "Disclose vehicles", &mut r.disclose_vehicles)];
        for (i, text, v) in ticks {
            let line = [o.x + 9.0, o.y + Y[i] - 10.0, 253.0, 20.0];
            if cx.clicked(line) { self.focus = i; }
            if cx.clicked(line) || (pressed && self.focus == i) { *v = !*v; }
            cx.d.frame("CheckBox", *v as usize, vec2(o.x + 9.0, o.y + Y[i] - 8.0), Vec4::ONE);
            cx.d.text("SmallFont", o.x + 31.0, o.y + Y[i] - 7.0, text, if self.focus == i { BRIGHT } else { INK });
        }
        let lit = |i: usize| if self.focus == i { BRIGHT } else { INK };
        cx.d.text("SmallFont", o.x + 11.0, o.y + 156.0, "Installation regeneration time", lit(SLIDER));
        cx.d.rect(o.x + 11.0, o.y + 180.0, 93.0, 2.0, GREY);
        let v = self.rules.regen_buildings;
        let stop = match v { None => STEPS.len() - 1, Some(v) => STEPS.iter().rposition(|s| s.is_some_and(|s| s <= v)).unwrap_or(0) };
        cx.d.frame("TrackBar", 0, vec2(o.x + 11.0 + (stop as f32 / (STEPS.len() - 1) as f32 * 83.0).round(), o.y + 171.0), Vec4::ONE);
        cx.d.text("SmallFont", o.x + 119.0, o.y + 174.0, &time(v), lit(SLIDER));

        let [x, y, w, h] = frame;
        let edge = if self.focus == BOX { BRIGHT } else { GREY };
        for r in [[x, y, w, 1.0], [x, y + h - 1.0, w, 1.0], [x, y, 1.0, h], [x + w - 1.0, y, 1.0, h]] { cx.d.rect(r[0], r[1], r[2], r[3], edge); }
        let l = lines(&self.text, WIDE, width);
        let now = line_of(&l, self.at);
        if self.focus == BOX { self.first = self.first.clamp((now + 1).saturating_sub(SHOWN), now); }
        self.first = self.first.min(l.len() - 1);
        for (i, &(from, end)) in l.iter().enumerate().skip(self.first).take(SHOWN) {
            let ly = y + 2.0 + (i - self.first) as f32 * PITCH;
            cx.d.text("SmallFont", x + 4.0, ly, &self.text[from..end].iter().collect::<String>(), INK);
            if self.focus == BOX && i == now { let cursor: f32 = self.text[from..self.at].iter().map(|&c| width(c)).sum(); cx.d.rect(x + 4.0 + cursor.min(WIDE), ly, 1.0, 14.0, BRIGHT); }
        }

        let ok = cx.button("OkButton", vec2(o.x + 97.0, o.y + Y[OK] - 16.0), self.focus == OK);
        if ok || (pressed && self.focus == OK) {
            self.rules.description = self.text.iter().collect();
            draft.set_rules(&self.rules);
            return Step::Close;
        }
        Step::Stay
    }
}

/// The slider's figure.
fn time(v: Option<f32>) -> String {
    match v {
        None => "Off".into(),
        Some(t) if t < 1.0 => "Instant".into(),
        Some(60.0) => " 1 minute".into(),
        Some(t) if t > 60.0 && t % 60.0 == 0.0 => format!(" {} minutes", t as u32 / 60),
        Some(t) => format!(" {} seconds", t as u32),
    }
}

/// The description, and past *More* the table of figures.
fn summary(cx: &mut Cx, book: &Book, fill: &Inserts, table: &mut bool) -> Step {
    let Some(page) = book.find(if *table { "WrapperScenarioSummary1" } else { "WrapperScenarioSummary" }).map(|p| &book.pages[p]) else { return Step::Close };
    let l = lay(book, page, cx.d.a, fill);
    let o = cx.window(416.0, 55.0 + l.size.y, "Scenario Summary");
    let at = o + vec2(8.0, 43.0);
    // The one button turns the page.
    let button = l.spots.iter().rposition(|s| s.link >= 0 && s.link < BACK || s.link == BACK);
    let over = l.spot(cx.at - at);
    let hot = over.or(button.filter(|_| cx.pad));
    l.draw(cx.d, book, page, 0..page.elements.len(), at, hot, cx.held, false);
    if cx.button("CloseButton", o + vec2(374.0, 8.0), false) || cx.nav.back { return Step::Close; }
    if cx.nav.ok || cx.nav.x != 0 || (cx.nav.click && over.is_some() && over == button) { *table = !*table; }
    Step::Stay
}

/// The name of the information page about a kind of object. Command centres' go
/// by their initials.
fn page_of(kind: &str) -> String { format!("{}Info", kind.replace("Command", "CC")) }

/// The information page about a kind of object, and where its model goes.
fn info(cx: &mut Cx, book: &Book, kind: &str) -> (Step, Option<(String, [f32; 4])>) {
    let Some(page) = book.find(&page_of(kind)).map(|p| &book.pages[p]) else { return (Step::Close, None) };
    let l = lay(book, page, cx.d.a, &Inserts::new());
    // The model's own rectangle reaches below its picture, and may below the text.
    let tall = page.elements.iter().enumerate().filter(|(_, e)| !matches!(e.what, What::Model(_))).filter_map(|(i, _)| l.rect(i)).map(|r| r[1] + r[3]).fold(0.0, f32::max);
    let o = cx.window(350.0, 55.0 + tall, "Object Info");
    let at = o + vec2(8.0, 43.0);
    l.draw(cx.d, book, page, 0..page.elements.len(), at, None, false, false);
    let picture = page.elements.iter().position(|e| matches!(&e.what, What::Picture(n, _) if n == "ModelBackground")).and_then(|i| l.rect(i));
    let model = page.elements.iter().find_map(|e| if let What::Model(m) = e.what { book.models.get(m) } else { None });
    let model = model.zip(picture).map(|(m, [x, y, w, h])| (m.clone(), [at.x + x, at.y + y, w, h]));
    if cx.button("CloseButton", o + vec2(310.0, 6.0), false) || cx.nav.back || cx.nav.ok { return (Step::Close, None); }
    (Step::Stay, model)
}

fn warning(cx: &mut Cx, after: After, pick: &mut usize) -> Step {
    let o = cx.window(293.0, 116.0, "Warning");
    cx.d.aligned("SmallFont", o.x + 146.0, o.y + 44.0, 0.5, "Save changes?", INK);
    *pick = (*pick as i32 + cx.nav.x + cx.nav.y).clamp(0, 2) as usize;
    let mut chosen = cx.nav.ok.then_some(*pick);
    for (i, picture) in ["YesButton", "NoButton", "AbortButton"].into_iter().enumerate() {
        let at = o + vec2(9.0 + i as f32 * 98.0, 74.0);
        if cx.nav.moved && inside([at.x, at.y, 78.0, 32.0], cx.at) { *pick = i; }
        if cx.button(picture, at, *pick == i) { chosen = Some(i); }
    }
    if cx.button("CloseButton", o + vec2(251.0, 8.0), false) || cx.nav.back { return Step::Close; }
    match chosen {
        Some(0) => Step::Turn(Sheet::Save),
        Some(1) => Step::Say(Said::Go(after)),
        Some(_) => Step::Close,
        None => Step::Stay,
    }
}

fn note(cx: &mut Cx, text: &str) -> Step {
    let w = (cx.d.a.width("SmallFont", text) + 40.0).max(220.0);
    let o = cx.window(w, 116.0, "Error");
    cx.d.aligned("SmallFont", o.x + w / 2.0, o.y + 44.0, 0.5, text, INK);
    let ok = cx.button("OkButton", vec2((o.x + w / 2.0 - 39.0).floor(), o.y + 74.0), true);
    if ok || cx.nav.ok || cx.nav.back { Step::Close } else { Step::Stay }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Batch;
    use std::path::{Path, PathBuf};
    use thunder_brigade::assets::ui::Frame;

    const SCE: &[u8] = b"#Description\n\"d\"\n#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n";

    /// A game copy with two scenarios, a template and a planet, and no folder of
    /// the player's yet.
    fn copy(name: &str) -> (PathBuf, Source) {
        let top = std::env::temp_dir().join(format!("thunder-brigade-windows-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let put = |p: &str, d: &[u8]| { let p = top.join("game").join(p); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, d).unwrap(); };
        put("Single Player Scenarios/Kerpe I Rescue.sce", SCE);
        put("Single Player Scenarios/Yazz Offense.sce", SCE);
        put("Scenario Templates/Arakhos (day).sct", SCE);
        put("Planets/a.lcs", b"");
        let mut src = Source::open(&top.join("game")).unwrap();
        src.own = Some(top.join("own"));
        (top, src)
    }

    /// The windows, with letters 8 wide and no pictures.
    struct Screen { w: Windows, atlas: Atlas, book: Book, draft: Draft, hands: Hands, src: Source }
    impl Screen {
        fn new(src: Source) -> Self {
            let font = vec![Frame { w: 8.0, h: 14.0, ..Default::default() }; 256];
            let atlas = Atlas::blank(["SmallFont", "BigFont"].map(|n| (n.to_string(), font.clone())).into());
            Screen { w: Windows::default(), atlas, book: Book::default(), draft: Draft::parse(SCE).unwrap(), hands: Hands::default(), src }
        }
        fn frame(&mut self, nav: Nav) -> Option<Said> {
            let mut d = Pen { b: Batch::new([0.0; 2]), glass: Batch::new([0.0; 2]), a: &self.atlas, s: 1.0, dx: 0.0, dy: 0.0 };
            if nav.moved { self.hands.held = nav.click; }
            self.w.run(&mut d, &self.book, &nav, &self.hands, &self.src, &mut self.draft, "Untitled")
        }
        /// Opens a window and lets it be seen.
        fn show(&mut self, s: Sheet) { self.w.show(s); assert!(self.frame(Nav { ok: true, ..Default::default() }).is_none()); }
        fn ok(&mut self) -> Option<Said> { self.frame(Nav { ok: true, ..Default::default() }) }
        fn back(&mut self) -> Option<Said> { self.frame(Nav { back: true, ..Default::default() }) }
        fn y(&mut self, y: i32) { self.frame(Nav { y, ..Default::default() }); }
        fn x(&mut self, x: i32) { self.frame(Nav { x, ..Default::default() }); }
        fn types(&mut self, t: &str) { self.frame(Nav { text: t.into(), ..Default::default() }); }
        fn click(&mut self, x: f32, y: f32) -> Option<Said> { self.hands.at = vec2(x, y); self.frame(Nav { moved: true, click: true, ..Default::default() }) }
        fn names(&self) -> Vec<String> { match &self.w.open.last().unwrap().kind { Kind::Files(f) => f.rows.iter().map(|r| r.0.clone()).collect(), _ => vec![] } }
    }
    #[test]
    fn a_controller_leaves_the_description_as_it_was() {
        let (_, src) = copy("pad-box");
        let mut s = Screen::new(src);
        s.show(Sheet::Options);
        s.y(-1);
        assert!(s.w.typing());
        // A puts no line break in; B leaves the box, and then the window.
        s.frame(Nav { ok: true, pad: (0, 0, true, false), ..Default::default() });
        assert!(s.w.typing());
        s.back();
        assert!(!s.w.typing() && s.w.open());
        for _ in 0..9 { s.y(1); }
        s.ok();
        assert!(!s.w.open() && s.draft.rules().description == "d" && s.draft.rules().regen_tanks == Draft::parse(SCE).unwrap().rules().regen_tanks);
    }
    fn saved(s: Option<Said>) -> String { match s { Some(Said::Saved(n)) => n, _ => panic!("not saved") } }

    #[test]
    fn lists_show_templates_and_scenarios() {
        let (top, src) = copy("lists");
        let mut s = Screen::new(src);
        s.show(Sheet::New);
        assert_eq!(s.names(), ["Arakhos (day)"]);
        assert!(matches!(s.ok(), Some(Said::Fresh(_))) && !s.w.open());
        s.show(Sheet::Load);
        assert_eq!(s.names(), ["Kerpe I Rescue", "Yazz Offense"]);
        s.y(1);
        assert!(matches!(s.ok(), Some(Said::Opened(n, _)) if n == "Yazz Offense"));
        // One put there by hand is listed at once, in its place.
        fs::create_dir_all(top.join("own")).unwrap();
        fs::write(top.join("own/mine.sce"), "not a scenario").unwrap();
        s.show(Sheet::Load);
        assert_eq!(s.names(), ["Kerpe I Rescue", "mine", "Yazz Offense"]);
        s.y(1);
        assert!(s.ok().is_none());
        assert!(matches!(&s.w.open.last().unwrap().kind, Kind::Wanted(Sheet::Note(t)) if t == "File read error"));
        s.frame(Nav::default());
        s.ok();
        s.back();
        assert!(!s.w.open());
        // So is one whose planet the copy lacks.
        fs::write(top.join("own/mine.sce"), String::from_utf8_lossy(SCE).replace("a.dat", "b.dat")).unwrap();
        assert!(open(&s.src, "single player scenarios/mine.sce").is_err());
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn saving_takes_a_name_and_writes_to_the_players_folder() {
        let (top, src) = copy("save");
        let mut s = Screen::new(src);
        s.show(Sheet::Save);
        // The line for a new one is picked, and nothing is no name.
        assert!(s.ok().is_none() && s.w.typing());
        s.types("  ");
        assert!(s.ok().is_none() && s.w.open());
        s.types("Ab: c?");
        assert_eq!(saved(s.ok()), "Ab: c?");
        assert_eq!(fs::read(top.join("own/Ab%3A c%3F.sce")).unwrap(), SCE);
        // Over one of the game's, which stays as it was.
        s.show(Sheet::Save);
        assert_eq!(s.names(), ["Ab: c?", "Kerpe I Rescue", "Yazz Offense"]);
        s.y(-1);
        s.ok();
        assert_eq!(saved(s.ok()), "Yazz Offense");
        assert_eq!(s.src.read("single player scenarios/yazz offense.sce").unwrap(), SCE);
        assert_eq!(fs::read_dir(top.join("own")).unwrap().count(), 2);
        // Other capitals are the same scenario.
        s.show(Sheet::Save);
        s.ok();
        s.types("aB: C?");
        assert_eq!(saved(s.ok()), "aB: C?");
        assert_eq!(fs::read_dir(top.join("own")).unwrap().count(), 2);
        // A controller has a name to start from.
        s.hands.pad = true;
        s.show(Sheet::Save);
        s.ok();
        assert_eq!(saved(s.ok()), "Untitled 1");
        // A folder that can't be made says so, and the list stays.
        fs::remove_dir_all(top.join("own")).unwrap();
        fs::write(top.join("own"), "").unwrap();
        s.show(Sheet::Save);
        s.ok();
        assert!(s.ok().is_none() && s.w.open.len() == 2);
        assert!(matches!(&s.w.open.last().unwrap().kind, Kind::Wanted(Sheet::Note(t)) if t == "File write error"));
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn the_warning_saves_first_or_goes_on() {
        let (top, src) = copy("warning");
        let mut s = Screen::new(src);
        s.show(Sheet::Warning(After::Load));
        s.x(1);
        assert!(matches!(s.ok(), Some(Said::Go(After::Load))) && !s.w.open());
        for abort in [false, true] {
            s.show(Sheet::Warning(After::New));
            if abort { s.x(1); s.x(1); s.ok(); } else { s.back(); }
            assert!(!s.w.open());
        }
        // Giving up the save gives up leaving too.
        s.show(Sheet::Warning(After::Leave));
        s.ok();
        s.frame(Nav::default());
        s.back();
        assert!(!s.w.open() && s.w.after.is_none());
        s.show(Sheet::Warning(After::Leave));
        s.ok();
        s.frame(Nav::default());
        s.ok();
        s.types("x");
        assert_eq!(saved(s.ok()), "x");
        assert!(s.w.open() && matches!(s.frame(Nav::default()), Some(Said::Go(After::Leave))) && !s.w.open());
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn options_are_reached_without_a_pointer() {
        let (top, src) = copy("options");
        let mut s = Screen::new(src);
        s.show(Sheet::Options);
        let form = |s: &Screen| match &s.w.open.last().unwrap().kind { Kind::Options(f) => (f.focus, f.rules.clone(), f.text.iter().collect::<String>(), f.at), _ => panic!() };
        assert!(!s.w.typing());
        s.y(-1);
        assert!(s.w.typing());
        s.types("ab\\漢c");
        s.x(-1);
        s.x(-1);
        s.ok();
        let old = s.draft.rules().description;
        assert_eq!((form(&s).2, form(&s).3), (format!("{old}a\nbc"), old.chars().count() + 2));
        // Back leaves the box, not the window.
        s.back();
        assert_eq!((form(&s).0, s.w.typing()), (1, false));
        s.ok();
        assert!(form(&s).1.regen_tanks);
        s.y(1);
        for _ in 0..40 { s.x(1); }
        assert_eq!(form(&s).1.regen_buildings, None);
        s.x(-1);
        s.x(-1);
        assert_eq!(form(&s).1.regen_buildings, Some(28.0 * 60.0));
        for i in 3..6 { s.y(1); let old = form(&s).1; s.ok(); assert!(form(&s).1 != old && form(&s).0 == i); }
        s.y(1);
        s.y(1);
        assert_eq!(form(&s).0, OK);
        s.ok();
        assert!(!s.w.open());
        // Tab leaves the box too, and the pointer works it all.
        s.show(Sheet::Options);
        s.y(-1);
        s.frame(Nav { key: Some(Keycode::Tab), ..Default::default() });
        assert_eq!(form(&s).0, 1);
        let o = vec2(180.0, 88.0);
        s.click(o.x + 20.0, o.y + 201.0);
        assert_eq!((form(&s).0, form(&s).1.disclose_targets), (3, true));
        s.click(o.x + 17.0, o.y + 181.0);
        assert_eq!(form(&s).1.regen_buildings, Some(0.0));
        s.click(o.x + 30.0, o.y + 50.0);
        assert!(s.w.typing());
        s.click(o.x + 240.0, o.y + 15.0);
        assert!(!s.w.open());
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn a_description_wraps_and_the_cursor_follows() {
        let t: Vec<char> = "one two three\n\nabcdefghij".chars().collect();
        let w = |_| 1.0;
        let l = lines(&t, 8.0, w);
        assert_eq!(l, [(0, 8), (8, 13), (14, 14), (15, 23), (23, 25)]);
        assert_eq!((line_of(&l, 8), line_of(&l, 13), line_of(&l, 14), line_of(&l, 25)), (1, 1, 2, 4));
        assert_eq!((place(&t, &l, 0, 100.0, w), place(&t, &l, 1, 100.0, w), place(&t, &l, 1, 2.0, w)), (7, 13, 10));
        assert_eq!((lines(&[], 8.0, w), lines(&['\n'], 8.0, w)), (vec![(0, 0)], vec![(0, 0), (1, 1)]));
        let mut f = Form { rules: Rules::default(), focus: BOX, text: t.clone(), at: 2, first: 0, grip: false };
        let key = |f: &mut Form, nav: Nav| f.write(&nav, 8.0, w);
        assert!(key(&mut f, Nav { y: 1, ..Default::default() }) && f.at == 10);
        assert!(key(&mut f, Nav { y: -1, ..Default::default() }) && f.at == 2);
        assert!(key(&mut f, Nav { key: Some(Keycode::End), ..Default::default() }) && f.at == 7);
        assert!(key(&mut f, Nav { erase: 1, ..Default::default() }) && f.at == 6);
        f.at = f.text.len();
        assert!(!key(&mut f, Nav { y: 1, ..Default::default() }));
    }
    #[test]
    fn the_slider_reads_as_the_original_words_it() {
        let want = ["Instant", " 15 seconds", " 30 seconds", " 45 seconds", " 1 minute", " 2 minutes"];
        assert_eq!(STEPS[..6].iter().map(|&s| time(s)).collect::<Vec<_>>(), want);
        assert_eq!((time(None), time(STEPS[32]), time(Some(90.0))), ("Off".into(), " 29 minutes".into(), " 90 seconds".into()));
        // A time between two stops goes to the next one either way.
        let mut f = Form { rules: Rules { regen_buildings: Some(90.0), ..Default::default() }, focus: SLIDER, text: vec![], at: 0, first: 0, grip: false };
        f.nudge(1);
        assert_eq!(f.rules.regen_buildings, Some(120.0));
        f.rules.regen_buildings = Some(90.0);
        f.nudge(-1);
        assert_eq!(f.rules.regen_buildings, Some(60.0));
    }
    #[test]
    fn a_real_copy_has_the_pages_and_pictures() {
        let Ok(game) = std::env::var("THUNDER_BRIGADE_GAME") else { return };
        let src = Source::open(Path::new(&game)).unwrap();
        let wrapper = thunder_brigade::assets::cach::Archive::parse(src.read("wrapper.dat").unwrap()).unwrap();
        for p in PICTURES { assert!(wrapper.names.contains_key(p), "{p}"); }
        let book = Book::parse(&wrapper).unwrap();
        for k in ["UTB", "TTH+", "UTS1+", "MTurret", "TSpaceship", "UCommand"] { assert!(book.find(&page_of(k)).is_some(), "{k}"); }
        assert!(book.find("WrapperScenarioSummary").is_some() && book.find("WrapperScenarioSummary1").is_some());
        for f in scenarios(&src, List::New).into_iter().chain(scenarios(&src, List::Load)) { open(&src, &f.1).unwrap(); }
    }
}
