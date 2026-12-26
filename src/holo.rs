//! The Campaign and Scenario Setup screens: menus that open side by side on a
//! glass pane, with lists of saves, scenarios and ratings.
use crate::{hud::Pen, menu::{Career, short, title}, nav::{Hands, Nav, edit}, options::Options, pages::{inside, note}, report::{SIDES, sides}, saves::{Head, NAME, Ratings, Resume, Shelf, sum}, tapes::{self, Item, Rack, Reel}};
use glam::{Vec2, Vec4, vec2, vec4};
use thunder_brigade::{assets::{scenario::Scenario, source::Source}, sim::DIFFICULTIES};

/// Everything here is the glass with white on it, more or less of it. Letters on
/// a white bar show the glass again.
const BRIGHT: Vec4 = vec4(1.0, 1.0, 1.0, 0.62);
const FAINT: f32 = 0.6;
const BEHIND: f32 = 0.2;
const GLASS: Vec4 = vec4(0.12, 0.17, 0.39, 1.0);
const TOP: f32 = 200.0;
/// Rows of a list, and of a list of ratings.
const LINES: usize = 9;
const RATED: usize = 8;

/// The way to the recordings, which the original hasn't.
const TAPES: &str = "Recordings";

/// A message, and whether it was there before this frame's input.
pub type Trouble = Option<(String, bool)>;

/// Shows a message if there is one; true until it's put away.
pub fn trouble(t: &mut Trouble, d: &mut Pen, nav: &Nav, hands: &Hands) -> bool {
    let Some((text, seen)) = t else { return false };
    // What brought the message up mustn't also put it away.
    let known = std::mem::replace(seen, true);
    let at = hands.at / d.s - vec2(d.dx, d.dy);
    let [r, _] = note(d, 640.0, "Error", text, at, hands.held, false);
    if known && (nav.ok || nav.back || (nav.click && inside(r, at))) { *t = None; }
    true
}

/// What the player asked for that leaves this screen.
pub enum Go { Main, Edit(String), Decorations, Brief(usize), Play(String), Battle(Option<usize>, Resume), Watch(Box<Reel>) }

struct Column { items: Vec<(&'static str, bool)>, pick: usize }
enum Over {
    /// Saves or scenarios to choose from. When saving, the last row is for a new
    /// one, and a name can be typed.
    List { saves: bool, rows: Vec<Head>, pick: usize, first: usize, name: Option<String>, /// If they are recordings.
        tapes: Vec<Item> },
    Ratings { rows: Vec<(String, f32)>, first: usize },
    Pilot(String),
    Best { name: String, rating: f32, time: f32 },
}

pub struct Holo { pub campaign: bool, columns: Vec<Column>, over: Option<Over>, trouble: Trouble,
    /// A way out was refused once because the campaign couldn't be saved.
    warned: bool, info: Vec<(String, String)>, print: String }

/// What the screens work with.
pub struct Desk<'a> { pub src: &'a Source, pub career: &'a mut Career, pub options: &'a mut Options, pub missions: &'a [String], pub singles: Vec<String>, pub shelf: &'a Shelf, pub ratings: &'a mut Ratings }
impl Desk<'_> {
    pub fn print(&self, mission: &str) -> Option<String> { self.src.read(&format!("{mission}.sce")).ok().map(|d| sum(&d)) }
}

impl Holo {
    pub fn campaign(k: &Desk) -> Self {
        let mut h = Holo { campaign: true, columns: vec![], over: None, trouble: None, warned: false, info: vec![], print: String::new() };
        // Whoever comes here for the first time is asked for a name.
        if k.career.unsigned() { h.over = Some(Over::Pilot(String::new())); }
        h.refresh(k);
        h
    }
    /// `best` is a result that may be among the best ten.
    pub fn scenario(k: &Desk, best: Option<(f32, f32)>) -> Self {
        let mut h = Holo { campaign: false, columns: vec![], over: None, trouble: None, warned: false, info: vec![], print: String::new() };
        h.refresh(k);
        if let Some((rating, time)) = best && k.ratings.worthy(&k.options.scenario, &h.print, rating, time) { h.over = Some(Over::Best { name: String::new(), rating, time }); }
        h
    }

    /// Brings the four lines at the top and the first menu up to date.
    fn refresh(&mut self, k: &Desk) {
        let items = if self.campaign {
            let c = &*k.career;
            let next = k.missions.get(c.done).map_or(String::new(), |m| short(m));
            self.info = [("PILOT", c.title()), ("RATING", format!("{}%", c.standing().rating.round())), ("MISSION", next), ("DIFFIC.", DIFFICULTIES[c.level()].into())].map(|(a, b)| (a.to_string(), b)).into();
            vec![("Play Campaign", true), ("New Campaign", true), ("Load Campaign", !k.shelf.list(|h| h.pilot.is_some()).is_empty()), ("Save Campaign", true), ("Decorations", true), ("Mission Ratings", c.done > 0), ("Exit To Main Menu", true)]
        } else {
            let data = k.src.read(&format!("{}.sce", k.options.scenario)).unwrap_or_default();
            self.print = sum(&data);
            let s = Scenario::parse(&data).ok();
            let (mut who, mut mates) = (String::new(), 0);
            if let Some(s) = &s {
                let mine = s.player.team as usize % 3;
                let others: Vec<&str> = sides(s).into_iter().filter(|t| *t != mine).map(|t| SIDES[t]).collect();
                who = if others.is_empty() { SIDES[mine].into() } else { format!("{} vs {}", SIDES[mine], others.join(" & ")) };
                mates = s.units.iter().filter(|u| u.wingman).count();
            }
            let mates = match mates { 0 => "No wingmen".into(), n @ 1 => format!("{n} wingman"), n => format!("{n} wingmen") };
            self.info = [title(k.src, &k.options.scenario), who, mates, format!("Difficulty: {}", DIFFICULTIES[k.options.difficulty])].map(|t| (t, String::new())).into();
            vec![("Play Scenario", s.is_some()), ("Load Scenario", true), ("Edit Scenario", s.is_some()), ("Scenario Ratings", !k.ratings.of(&k.options.scenario, &self.print).is_empty()), ("Exit To Main Menu", true)]
        };
        let mut items = items;
        // Only for those who have asked for recordings.
        if k.options.record { items.insert(items.len() - 1, (TAPES, !Rack::open().list().is_empty())); }
        match self.columns.first_mut() { Some(c) => c.items = items, None => self.columns.push(Column { items, pick: 0 }) }
    }

    /// Whether a name is being typed.
    pub fn asks(&self) -> bool { matches!(self.over, Some(Over::Pilot(_) | Over::Best { .. } | Over::List { name: Some(_), .. })) }

    fn here(&self, k: &Desk) -> Vec<Head> { k.shelf.list(|h| h.battle.as_ref().is_some_and(|b| b.campaign.is_none() && b.mission == k.options.scenario)) }

    /// Saves on leaving the Campaign screen. If that fails it says so once, and
    /// the next try leaves anyway.
    fn leave(&mut self, career: &Career) -> Result<(), String> {
        match career.save() { Err(e) if !self.warned => { self.warned = true; Err(e) } _ => Ok(()) }
    }

    /// Acts on a menu item. `Err` is something to tell the player.
    fn choose(&mut self, i: usize, k: &mut Desk) -> Result<Option<Go>, String> {
        let list = |rows: Vec<Head>, pick: usize| Some(Over::List { saves: false, rows, pick, first: 0, name: None, tapes: vec![] });
        let name = self.columns.last().map_or("", |c| c.items[i].0);
        if name == TAPES {
            let tapes = Rack::open().list();
            if tapes.is_empty() { return Ok(None); }
            self.over = Some(Over::List { saves: false, rows: tapes.iter().map(|t| Head::named(t.label())).collect(), pick: 0, first: 0, name: None, tapes });
            return Ok(None);
        }
        match (self.campaign, self.columns.len(), i) {
            (true, 1, 0) => self.columns.push(Column { items: vec![("Play Mission", k.career.done < k.missions.len()), ("Replay Mission", k.career.done > 0), ("Difficulty Level", true), ("Exit", true)], pick: 0 }),
            (false, 1, 0) => self.columns.push(Column { items: vec![("Start Game", true), ("Load Game", !self.here(k).is_empty()), ("Difficulty Level", true), ("Exit", true)], pick: 0 }),
            (true, 1, 1) => self.over = Some(Over::Pilot(String::new())),
            (true, 1, 2) => self.over = list(k.shelf.list(|h| h.pilot.is_some()), 0),
            (true, 1, 3) => { let rows = k.shelf.list(|h| h.pilot.is_some()); self.over = Some(Over::List { saves: true, pick: rows.len(), rows, first: 0, name: None, tapes: vec![] }); }
            (true, 1, 4) => return Ok(Some(Go::Decorations)),
            (true, 1, 5) => self.over = Some(Over::Ratings { rows: k.missions.iter().map(|m| short(m)).zip(k.career.ratings.iter().copied()).collect(), first: 0 }),
            (true, 1, _) => { self.leave(k.career)?; return Ok(Some(Go::Main)); }
            (false, 1, 1) => {
                // The editor, or the player, may have added some.
                k.singles = crate::menu::singles(k.src);
                let pick = k.singles.iter().position(|m| *m == k.options.scenario).unwrap_or(0);
                self.over = list(k.singles.iter().map(|m| Head::named(title(k.src, m))).collect(), pick);
            }
            (false, 1, 2) => return Ok(Some(Go::Edit(k.options.scenario.clone()))),
            (false, 1, 3) => self.over = Some(Over::Ratings { rows: k.ratings.of(&k.options.scenario, &self.print).into_iter().map(|r| (r.name, r.rating)).collect(), first: 0 }),
            (false, 1, _) => return Ok(Some(Go::Main)),
            (true, 2, 0) => return Ok(Some(Go::Brief(k.career.done))),
            (true, 2, 1) => { k.career.step_back(); k.career.save()?; return Ok(Some(Go::Brief(k.career.done))); }
            (false, 2, 0) => return Ok(Some(Go::Play(k.options.scenario.clone()))),
            (false, 2, 1) => self.over = list(self.here(k), 0),
            (_, 2, 2) => self.columns.push(Column { items: DIFFICULTIES.map(|d| (d, true)).into(), pick: if self.campaign { k.career.level() } else { k.options.difficulty } }),
            (_, 2, _) => { self.columns.pop(); }
            (_, _, d) => {
                if self.campaign { k.career.difficulty = Some(d); k.career.save()?; } else { k.options.difficulty = d; k.options.save(); }
                self.columns.pop();
            }
        }
        Ok(None)
    }

    /// Takes one frame of input and draws the screen. `sound` plays by name.
    pub fn run(&mut self, d: &mut Pen, nav: &Nav, hands: &Hands, k: &mut Desk, sound: &dyn Fn(&str)) -> Option<Go> {
        let at = hands.at / d.s - vec2(d.dx, d.dy);
        let none = Nav::default();
        let busy = self.trouble.is_some();
        let nav = if busy { &none } else { nav };
        let mut go = None;
        let done = if self.over.is_some() { self.over(d, nav, hands, at, k, sound) } else { self.menu(d, nav, at, k, sound) };
        match done { Ok(g) => go = g, Err(e) => self.trouble = Some((e, false)), }
        // Only these change anything, and looking takes time: it reads the disk.
        if go.is_none() && (nav.ok || nav.back || nav.click || nav.x != 0) { self.refresh(k); }
        self.lines(d);
        go
    }
    /// Shows this screen's message, if it has one.
    pub fn trouble(&mut self, d: &mut Pen, nav: &Nav, hands: &Hands) -> bool { trouble(&mut self.trouble, d, nav, hands) }

    fn lines(&self, d: &mut Pen) {
        const Y: [f32; 4] = [50.0, 79.0, 109.0, 139.0];
        let typed = |d: &mut Pen, t: &str, y: f32, x: f32, w: f32| {
            d.rect(x, y, w, 20.0, vec4(1.0, 1.0, 1.0, 0.8));
            d.text("SmallFont", x + 4.0, y + 5.0, t, GLASS);
            d.rect(x + 5.0 + d.a.width("SmallFont", t), y + 3.0, 1.0, 13.0, GLASS);
        };
        match &self.over {
            Some(Over::Pilot(name)) => { for (l, y) in self.info.iter().zip(Y) { d.text("SmallFont", 340.0, y, &l.0, BRIGHT); } typed(d, name, 45.0, 417.0, 120.0); }
            Some(Over::Best { name, rating, .. }) => {
                d.text("SmallFont", 340.0, Y[1], "HISCORE", BRIGHT);
                d.text("SmallFont", 420.0, Y[1], &format!("{rating:.0}"), BRIGHT);
                d.text("SmallFont", 340.0, Y[2], "PILOT", BRIGHT);
                typed(d, name, 104.0, 416.0, 140.0);
            }
            _ => for (l, y) in self.info.iter().zip(Y) { d.text("SmallFont", 340.0, y, &l.0, BRIGHT); d.text("SmallFont", 420.0, y, &l.1, BRIGHT); },
        }
    }

    fn menu(&mut self, d: &mut Pen, nav: &Nav, at: Vec2, k: &mut Desk, sound: &dyn Fn(&str)) -> Result<Option<Go>, String> {
        let level = self.columns.len() - 1;
        let c = self.columns.last_mut().unwrap();
        let (old, n) = (c.pick, c.items.len());
        c.pick = (c.pick as i32 + nav.y + nav.wheel).clamp(0, n as i32 - 1) as usize;
        let r = span(d, c, level);
        let over = (0..n).find(|&i| inside([r[0], TOP + i as f32 * 25.0, r[1], 25.0], at));
        if nav.moved && let Some(i) = over { c.pick = i; }
        if c.pick != old { sound("WrapperMenuMove"); }
        let (pick, on) = (c.pick, c.items[c.pick].1);
        self.draw(d);
        if nav.back || nav.erase > 0 || (nav.x < 0 && level > 0) {
            sound("WrapperMenuBack");
            if level > 0 { self.columns.pop(); return Ok(None); }
            if self.campaign { self.leave(k.career)?; }
            return Ok(Some(Go::Main));
        }
        if on && (nav.ok || nav.x > 0 && level == 0 && pick == 0 || nav.click && over == Some(pick)) { sound("WrapperMenuSelect"); return self.choose(pick, k); }
        Ok(None)
    }

    fn draw(&self, d: &mut Pen) {
        let top = self.columns.len() - 1;
        for (level, c) in self.columns.iter().enumerate() {
            let behind = level < top || self.over.is_some();
            // The third menu stands where the first was.
            let shade = if !behind { 1.0 } else if level == 0 && top == 2 { BEHIND * 0.5 } else { BEHIND };
            let r = span(d, c, level);
            for (i, (t, on)) in c.items.iter().enumerate() {
                let (y, ink) = (TOP + i as f32 * 25.0, BRIGHT.with_w(BRIGHT.w * shade * if *on { 1.0 } else { FAINT }));
                if i == c.pick { d.rect(r[0], y, r[1], 25.0, ink); }
                let ink = if i == c.pick { GLASS.with_w(if behind { 0.8 } else { 0.95 }) } else { ink };
                if level % 2 == 0 { d.aligned("BigFont", 331.0, y + 3.0, 1.0, t, ink); } else { d.text("BigFont", 360.0, y + 3.0, t, ink); }
            }
        }
    }

    fn over(&mut self, d: &mut Pen, nav: &Nav, hands: &Hands, at: Vec2, k: &mut Desk, sound: &dyn Fn(&str)) -> Result<Option<Go>, String> {
        self.draw(d);
        let campaign = self.campaign;
        match self.over.as_mut().unwrap() {
            Over::Pilot(name) => {
                edit(name, nav, NAME);
                if nav.back {
                    sound("WrapperMenuBack");
                    self.over = None;
                    if k.career.unsigned() { return Ok(Some(Go::Main)); }
                } else if nav.ok {
                    sound("WrapperMenuSelect");
                    let new = Career::new(name.trim());
                    self.over = None;
                    // The automatic save is overwritten at once, as in the
                    // original, so what was won is put among the saves first.
                    k.shelf.keep(k.career)?;
                    *k.career = new;
                    k.career.save()?;
                }
            }
            Over::Best { name, rating, time } => {
                edit(name, nav, NAME);
                if nav.ok || nav.back {
                    sound("WrapperMenuSelect");
                    k.ratings.add(&k.options.scenario, &self.print, name.trim(), *rating, *time);
                    k.ratings.save();
                    self.over = Some(Over::Ratings { rows: k.ratings.of(&k.options.scenario, &self.print).into_iter().map(|r| (r.name, r.rating)).collect(), first: 0 });
                }
            }
            Over::Ratings { rows, first } => {
                let (step, out) = arrows(d, nav, hands, at, 521.0, 366.0, rows.len(), RATED, *first);
                *first = (*first as i32 + nav.y + step).clamp(0, rows.len().saturating_sub(RATED) as i32) as usize;
                for (i, (n, v)) in rows.iter().skip(*first).take(RATED).enumerate() {
                    let y = TOP + 3.0 + i as f32 * 25.0;
                    d.text("BigFont", 131.0, y, n, BRIGHT);
                    d.aligned("BigFont", 512.0, y, 1.0, &format!("{}%", *v as i32), BRIGHT);
                }
                if out || nav.back || nav.ok { sound("WrapperMenuBack"); self.over = None; }
            }
            Over::List { saves, rows, pick, first, name, tapes } => {
                let n = rows.len() + *saves as usize;
                let row = |i: usize| [350.0, TOP + i as f32 * 20.0, 175.0, 20.0];
                let (step, out) = arrows(d, nav, hands, at, 525.0, 346.0, n, LINES, *first);
                let mut chosen = false;
                if let Some(t) = name { edit(t, nav, NAME); chosen = nav.ok; }
                else {
                    let old = *pick;
                    let over = (0..LINES).find(|&i| *first + i < n && inside(row(i), at));
                    *pick = (*pick as i32 + nav.y + step).clamp(0, n.max(1) as i32 - 1) as usize;
                    if nav.moved && let Some(i) = over { *pick = *first + i; }
                    if *pick != old { sound("WrapperMenuMove"); }
                    chosen |= n > 0 && (nav.ok || (nav.click && over.is_some()));
                    *first = (*first).clamp((*pick + 1).saturating_sub(LINES), *pick);
                }
                for i in 0..LINES.min(n - *first) {
                    let (j, r) = (*first + i, row(i));
                    let on = j == *pick;
                    if on { d.rect(r[0], r[1], r[2], r[3], BRIGHT); }
                    let t = match &*name { Some(t) if on => t.as_str(), _ => rows.get(j).map_or("<new>", |h| &h.name) };
                    d.text("SmallFont", 360.0, r[1] + 3.0, t, if on { GLASS } else { BRIGHT });
                    if on && name.is_some() { let x = 361.0 + d.a.width("SmallFont", t); d.rect(x, r[1] + 3.0, 1.0, 13.0, GLASS); }
                }
                if nav.back || out {
                    sound("WrapperMenuBack");
                    if name.take().is_none() || out { self.over = None; }
                    return Ok(None);
                }
                if !chosen { return Ok(None); }
                sound("WrapperMenuSelect");
                if let Some(t) = tapes.get(*pick).cloned() {
                    self.over = None;
                    return Ok(Some(Go::Watch(Box::new(Rack::load(&t, |m| tapes::print(k.src, m))?))));
                }
                if *saves {
                    let Some(t) = name else { *name = Some(match rows.get(*pick) { Some(h) => h.name.clone(), None if hands.pad => k.shelf.fresh(&k.career.title()), None => String::new() }); return Ok(None) };
                    let t = if t.trim().is_empty() { k.shelf.fresh(&k.career.title()) } else { t.trim().into() };
                    self.over = None;
                    k.shelf.save(&t, Some(k.career.clone()), None)?;
                } else if !campaign && self.columns.len() == 1 {
                    let m = k.singles[*pick].clone();
                    self.over = None;
                    // A file of the player's own may be anything.
                    if let Err(e) = crate::menu::playable(k.src, &m) { eprintln!("{m}: {e}"); return Err("File read error".into()); }
                    k.options.scenario = m;
                    k.options.save();
                } else {
                    let head = rows[*pick].clone();
                    self.over = None;
                    let (pilot, battle) = Shelf::load(&head, |m| k.print(m))?;
                    if let Some(p) = pilot { *k.career = p; k.career.save()?; }
                    if let Some(mut r) = battle {
                        // The lower of the two settings counts.
                        if !campaign { r.battle.difficulty = r.battle.difficulty.min(k.options.difficulty); }
                        return Ok(Some(Go::Battle(r.battle.campaign, r)));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// Where a menu starts, and how wide it is.
fn span(d: &Pen, c: &Column, level: usize) -> [f32; 2] {
    let w = c.items.iter().map(|i| d.a.width("BigFont", i.0)).fold(0.0, f32::max);
    if level.is_multiple_of(2) { [321.0 - w, w + 19.0] } else { [350.0, w + 19.0] }
}

/// The arrows, thumb and exit beside a list: how far to move, and whether to go.
#[allow(clippy::too_many_arguments)]
fn arrows(d: &mut Pen, nav: &Nav, hands: &Hands, at: Vec2, x: f32, exit: f32, n: usize, rows: usize, first: usize) -> (i32, bool) {
    let mut step = nav.wheel;
    let button = |d: &mut Pen, pic: &str, y: f32| { let on = inside([x, y, 34.0, 34.0], at); d.frame(pic, on as usize * (1 + hands.held as usize), vec2(x, y), Vec4::ONE); on && nav.click };
    if n > rows {
        let down = exit - 34.0;
        if button(d, "HoloSBUpArrow", TOP) { step -= 1; }
        if button(d, "HoloSBDownArrow", down) { step += 1; }
        let far = first as f32 / (n - rows) as f32;
        d.frame("HoloSBVerThumb", 0, vec2(x, 239.0 + far * (down - 33.0 - 239.0)), Vec4::ONE);
    }
    (step, button(d, "HoloExit", exit))
}
