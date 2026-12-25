//! The editor's own menus, with a list below the open one and another beside it.
use super::Pointer;
use crate::{hud::{Pen, title}, nav::Nav, pages::inside};
use glam::{Vec2, Vec4, vec4};
use sdl3::keyboard::Keycode;

const FONT: &str = "SmallFont";
const INK: Vec4 = vec4(0.0, 0.0, 0.353, 1.0);
const HOT: Vec4 = vec4(0.0, 0.0, 1.0, 1.0);
const FAINT: Vec4 = vec4(0.518, 0.518, 0.518, 1.0);
/// An item that can't be used, under the pointer.
const FAINT_HOT: Vec4 = vec4(0.776, 0.776, 0.776, 1.0);
const TICK: &str = "\u{ac}";
const DOT: &str = "\u{95}";
const MORE: &str = "\u{bb}";
const ROW: f32 = 20.0;
const TITLES: [(&str, f32); 5] = [("File", 56.0), ("Edit", 92.0), ("View", 132.0), ("Object", 177.0), ("Pilot", 235.0)];

pub const SIDES: [&str; 3] = ["United System", "Halon Empire", "Earth Alliance"];
pub const TANKS: [&[&str]; 3] = [&["UTS1", "UTS1+", "UTS2", "UTB", "UTB+", "UTH", "UTD"], &["MTS", "MTB", "MTH1", "MTH1+", "MTH2", "MTD"], &["TTS", "TTS+", "TTB1", "TTB2", "TTH", "TTH+", "TTD"]];
const BUILDINGS: [[&str; 6]; 3] = [["USensor", "UTurret", "UCommand", "ULauncher", "UDepot", "USpaceship"], ["MSensor", "MTurret", "MCommand", "MLauncher", "MDepot", "MSpaceship"], ["TSensor", "TTurret", "TCommand", "TLauncher", "TDepot", "TSpaceship"]];
const NUMBERS: [Keycode; 7] = [Keycode::_1, Keycode::_2, Keycode::_3, Keycode::_4, Keycode::_5, Keycode::_6, Keycode::_7];

/// The tank that a pilot who changes sides gets: the first of the same class.
pub fn alike(kind: &str, team: u8) -> &'static str {
    let all = TANKS[team as usize % 3];
    all.iter().find(|k| k.get(1..3) == kind.get(1..3)).unwrap_or(&all[0])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act { New, Load, Save, Summary, Exit, /// The side to edit.
    Edit(u8), Disclose, Options, Build(&'static str), Tank(&'static str), Target, Info, Delete, /// The pilot's side.
    Side(u8), Drive(&'static str), Wingman(&'static str) }

/// What the menus depend on. The last three are about what is selected.
#[derive(Clone, Default)]
pub struct State { pub team: u8, pub disclosed: bool, pub pilot: (u8, String), pub target: Option<bool>, pub info: bool, pub delete: bool }

pub struct Item { text: String, key: String, act: Option<Act>, on: bool, mark: &'static str, sub: Vec<Item> }
fn item(text: &str, act: Act) -> Item { Item { text: text.into(), key: String::new(), act: Some(act), on: true, mark: "", sub: vec![] } }
fn more(text: &str, sub: Vec<Item>) -> Item { Item { text: text.into(), key: String::new(), act: None, on: true, mark: MORE, sub } }
impl Item {
    fn key(self, key: impl Into<String>) -> Self { Item { key: key.into(), ..self } }
    fn on(self, on: bool) -> Self { Item { on, ..self } }
    fn mark(self, mark: &'static str, on: bool) -> Self { Item { mark: if on { mark } else { "" }, ..self } }
}

pub fn menus(s: &State) -> [Vec<Item>; 5] {
    let sides = |act: fn(u8) -> Act, now: u8| (0..3).map(|i| item(SIDES[i as usize], act(i)).mark(DOT, i == now)).collect::<Vec<_>>();
    let (mine, his) = (s.team as usize % 3, s.pilot.0 as usize % 3);
    [
        vec![item("New", Act::New), item("Load", Act::Load), item("Save", Act::Save), item("Summary", Act::Summary), item("Exit", Act::Exit)],
        sides(Act::Edit, s.team),
        vec![item("Disclose Map", Act::Disclose).key("D").mark(TICK, s.disclosed), item("Options", Act::Options).key("O")],
        vec![
            more("New Installation", BUILDINGS[mine].iter().enumerate().map(|(i, k)| item(&title(k), Act::Build(k)).key(format!("Alt+{}", i + 1))).collect()),
            more("New Tank", TANKS[mine].iter().enumerate().map(|(i, k)| item(&title(k), Act::Tank(k)).key((i + 1).to_string())).collect()),
            item("Target", Act::Target).key("T").on(s.target.is_some()).mark(TICK, s.target == Some(true)), item("Info", Act::Info).key("I").on(s.info), item("Delete", Act::Delete).key("Del").on(s.delete),
        ],
        vec![
            more("Federation", sides(Act::Side, s.pilot.0)),
            more("Tank", TANKS[his].iter().map(|k| item(&title(k), Act::Drive(k)).mark(DOT, s.pilot.1 == *k)).collect()),
            more("New Wingman", TANKS[his].iter().map(|k| item(&title(k), Act::Wingman(k))).collect()),
        ],
    ]
}

/// What a key does without the menus.
pub fn shortcut(s: &State, nav: &Nav) -> Option<Act> {
    let list = match nav.key? {
        Keycode::D => return Some(Act::Disclose), Keycode::O => return Some(Act::Options),
        Keycode::T => return s.target.map(|_| Act::Target), Keycode::I => return s.info.then_some(Act::Info), Keycode::Delete => return s.delete.then_some(Act::Delete),
        k => NUMBERS.iter().position(|n| *n == k)?,
    };
    let team = s.team as usize % 3;
    if nav.alt { BUILDINGS[team].get(list).map(|k| Act::Build(k)) } else { TANKS[team].get(list).map(|k| Act::Tank(k)) }
}

/// The open menu, the item that is lit, whether its own list is out, and the item
/// lit in that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Open { pub menu: usize, pub item: Option<usize>, pub out: bool, pub sub: Option<usize> }

/// Where a list is drawn: its panel, where names start and where keys do.
struct Place { r: [f32; 4], text: f32, key: f32 }
/// `wide` is how wide some letters are.
fn place(wide: &dyn Fn(&str) -> f32, x: f32, y: f32, items: &[Item]) -> Place {
    let most = |f: fn(&Item) -> &str| items.iter().map(|i| wide(f(i))).fold(0.0, f32::max);
    let (names, keys) = (most(|i| &i.text), most(|i| &i.key));
    let text = x + 17.0;
    let key = text + names + if keys > 0.0 { 7.0 } else { 0.0 };
    Place { r: [x, y, key + keys + 11.0 - x, items.len() as f32 * ROW + 1.0], text, key }
}
struct Places { titles: [[f32; 4]; 5], list: Place, sub: Option<Place> }
fn places(wide: &dyn Fn(&str) -> f32, menus: &[Vec<Item>; 5], o: Open) -> Places {
    let list = place(wide, TITLES[o.menu].1, 103.0, &menus[o.menu]);
    let sub = o.item.filter(|_| o.out).map(|i| place(wide, list.r[0] + list.r[2] - 1.0, list.r[1] + i as f32 * ROW + 2.0, &menus[o.menu][i].sub));
    Places { titles: titles(wide), list, sub }
}
fn titles(wide: &dyn Fn(&str) -> f32) -> [[f32; 4]; 5] { TITLES.map(|(t, x)| [x, 86.0, wide(t), 18.0]) }
fn row(p: &Place, at: Vec2, n: usize) -> Option<usize> { inside(p.r, at).then(|| ((at.y - p.r[1] - 1.0) / ROW).max(0.0) as usize).filter(|i| *i < n) }

/// The menu whose title is at a point.
pub fn over(wide: &dyn Fn(&str) -> f32, at: Vec2) -> Option<usize> { titles(wide).iter().position(|r| inside(*r, at)) }

/// Moves through the open menu; gives what is open afterwards and what was chosen.
pub fn steer(mut o: Open, menus: &[Vec<Item>; 5], nav: &Nav, p: &Pointer, wide: &dyn Fn(&str) -> f32) -> (Option<Open>, Option<Act>) {
    let around = |i: usize, by: i32, n: usize| (i as i32 + by).rem_euclid(n.max(1) as i32) as usize;
    let items = &menus[o.menu];
    let own = |i: Option<usize>| i.map_or(0, |i| menus[o.menu][i].sub.len());
    if nav.back { return (o.sub.is_some().then_some(Open { out: false, sub: None, ..o }), None); }
    let mut choose = nav.ok;
    if nav.x > 0 && o.sub.is_none() && own(o.item) > 0 { (o.out, o.sub) = (true, Some(0)); }
    else if nav.x < 0 && o.sub.is_some() { (o.out, o.sub) = (false, None); }
    else if nav.x != 0 { return (Some(Open { menu: around(o.menu, nav.x, 5), item: Some(0), ..Default::default() }), None); }
    if nav.y != 0 {
        if let Some(s) = o.sub { o.sub = Some(around(s, nav.y, own(o.item))); }
        else { (o.item, o.out) = (Some(match o.item { Some(i) => around(i, nav.y, items.len()), None if nav.y > 0 => 0, None => items.len() - 1 }), false); }
    }
    if p.moved || p.pressed {
        let all = places(wide, menus, o);
        if let Some(t) = all.titles.iter().position(|r| inside(*r, p.at)) {
            // Titles follow the pointer once a menu is open.
            if t != o.menu { return (Some(Open { menu: t, ..Default::default() }), None); }
        } else if let Some(s) = all.sub.as_ref().and_then(|s| row(s, p.at, own(o.item))) { o.sub = Some(s); choose |= p.pressed; }
        else if let Some(i) = row(&all.list, p.at, items.len()) { o = Open { item: Some(i), out: !items[i].sub.is_empty(), sub: None, ..o }; choose |= p.pressed && !o.out; }
        else if p.pressed { return (None, None); }
    }
    if choose && let Some(i) = o.item {
        let i = &items[i];
        if !i.on { return (Some(o), None); }
        if i.sub.is_empty() { return (None, i.act); }
        match o.sub { Some(s) => return (None, i.sub[s].act), None => (o.out, o.sub) = (true, Some(0)) }
    }
    (Some(o), None)
}

/// The names of the menus, always there.
pub fn bar(d: &mut Pen, open: Option<Open>) { for (i, (t, x)) in TITLES.iter().enumerate() { d.text(FONT, *x + 1.0, 90.0, t, if open.is_some_and(|o| o.menu == i) { HOT } else { INK }); } }

pub fn draw(d: &mut Pen, menus: &[Vec<Item>; 5], o: Open) {
    let a = d.a;
    let p = places(&|t| a.width(FONT, t), menus, o);
    let mut list = |p: &Place, items: &[Item], pick: Option<usize>| {
        let [x, y, w, h] = p.r;
        let shade = vec4(0.0, 0.0, 0.0, 0.27);
        d.rect(x + w, y + 6.0, 6.0, h, shade);
        d.rect(x + 6.0, y + h, w - 6.0, 6.0, shade);
        d.rect(x, y, w, h, vec4(0.827, 0.827, 0.827, 1.0));
        d.rect(x + 1.0, y + 1.0, w - 1.0, h - 1.0, Vec4::ONE);
        for (i, it) in items.iter().enumerate() {
            let y = y + 4.0 + i as f32 * ROW;
            let c = match (it.on, Some(i) == pick) { (true, true) => HOT, (true, _) => INK, (_, true) => FAINT_HOT, _ => FAINT };
            d.text(FONT, p.text, y, &it.text, c);
            d.text(FONT, p.key, y, &it.key, c);
            match it.mark { "" => {} MORE => d.aligned(FONT, x + w - 4.0, y, 1.0, MORE, c), m => d.aligned(FONT, p.text - 1.0, y, 1.0, m, c) }
        }
    };
    let items = &menus[o.menu];
    list(&p.list, items, o.item);
    if let Some((s, i)) = p.sub.as_ref().zip(o.item) { list(s, &items[i].sub, o.sub); }
}

/// The line at the top: what is edited, by name and by side.
pub fn heading(d: &mut Pen, name: &str, team: u8) {
    let faint = vec4(0.612, 0.827, 0.871, 1.0);
    for (x, label, t) in [(45.0, "Scenario: ", name), (414.0, "Edit: ", SIDES[team as usize % 3])] {
        d.text(FONT, x + 1.0, 58.0, label, faint);
        d.text(FONT, x + d.a.width(FONT, label), 58.0, t, Vec4::ONE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    /// Letters are 7 wide.
    fn wide(t: &str) -> f32 { t.chars().count() as f32 * 7.0 }
    fn state() -> State { State { pilot: (1, "MTB".into()), ..Default::default() } }
    fn key(o: Open, nav: Nav) -> (Option<Open>, Option<Act>) { steer(o, &menus(&state()), &nav, &Pointer::default(), &wide) }
    fn point(o: Open, x: f32, y: f32, pressed: bool) -> (Option<Open>, Option<Act>) { steer(o, &menus(&state()), &Nav::default(), &Pointer { at: vec2(x, y), moved: true, pressed, down: pressed, ..Default::default() }, &wide) }
    fn at(menu: usize, item: usize) -> Open { Open { menu, item: Some(item), ..Default::default() } }

    #[test]
    fn what_cant_be_used_is_off() {
        let on = |s: &State| menus(s)[3].iter().map(|i| i.on).collect::<Vec<_>>();
        assert_eq!(on(&state()), [true, true, false, false, false]);
        let s = State { target: Some(true), info: true, delete: true, disclosed: true, ..state() };
        assert_eq!(on(&s), [true; 5]);
        assert_eq!((menus(&s)[3][2].mark, menus(&s)[2][0].mark, menus(&state())[2][0].mark), (TICK, TICK, ""));
        // A dot marks the edited side, the pilot's, and the pilot's tank.
        let dots = |v: &[Item]| v.iter().map(|i| i.mark == DOT).collect::<Vec<_>>();
        let m = menus(&state());
        assert_eq!((dots(&m[1]), dots(&m[4][0].sub), dots(&m[4][1].sub)), (vec![true, false, false], vec![false, true, false], vec![false, true, false, false, false, false]));
        assert_eq!((m[3][0].sub[4].text.as_str(), m[3][0].sub[4].key.as_str(), m[3][1].sub[6].key.as_str(), m[4][2].sub.len()), ("US Tank Depot", "Alt+5", "7", 6));
    }
    #[test]
    fn keys_work_without_the_menu() {
        let go = |s: &State, key, alt| shortcut(s, &Nav { key: Some(key), alt, ..Default::default() });
        let (none, some) = (state(), State { target: Some(false), info: true, delete: true, team: 1, ..state() });
        assert_eq!([Keycode::T, Keycode::I, Keycode::Delete].map(|k| go(&none, k, false)), [None; 3]);
        assert_eq!([Keycode::T, Keycode::I, Keycode::Delete].map(|k| go(&some, k, false)), [Some(Act::Target), Some(Act::Info), Some(Act::Delete)]);
        assert_eq!((go(&none, Keycode::_7, false), go(&none, Keycode::_6, true), go(&none, Keycode::_7, true)), (Some(Act::Tank("UTD")), Some(Act::Build("USpaceship")), None));
        // The Halon Empire has six tanks.
        assert_eq!((go(&some, Keycode::_7, false), go(&some, Keycode::D, false)), (None, Some(Act::Disclose)));
    }
    #[test]
    fn arrows_walk_the_menus() {
        assert_eq!(key(Open::default(), Nav { y: 1, ..Default::default() }).0, Some(at(0, 0)));
        assert_eq!(key(at(0, 0), Nav { y: -1, ..Default::default() }).0, Some(at(0, 4)));
        assert_eq!(key(at(0, 1), Nav { x: -1, ..Default::default() }).0, Some(at(4, 0)));
        assert_eq!(key(at(0, 1), Nav { ok: true, ..Default::default() }), (None, Some(Act::Load)));
        assert_eq!(key(at(3, 2), Nav { ok: true, ..Default::default() }), (Some(at(3, 2)), None));
        let deep = |s| Open { out: true, sub: Some(s), ..at(3, 1) };
        for nav in [Nav { x: 1, ..Default::default() }, Nav { ok: true, ..Default::default() }] { assert_eq!(key(at(3, 1), nav).0, Some(deep(0))); }
        assert_eq!(key(deep(0), Nav { y: -1, ..Default::default() }).0, Some(deep(6)));
        assert_eq!(key(deep(2), Nav { ok: true, ..Default::default() }), (None, Some(Act::Tank("UTS2"))));
        // Escape and left put away one list at a time.
        assert_eq!((key(deep(2), Nav { back: true, ..Default::default() }).0, key(deep(2), Nav { x: -1, ..Default::default() }).0, key(at(3, 1), Nav { back: true, ..Default::default() }).0), (Some(at(3, 1)), Some(at(3, 1)), None));
        assert_eq!(key(deep(2), Nav { x: 1, ..Default::default() }).0, Some(at(4, 0)));
    }
    #[test]
    fn the_pointer_opens_lists_and_chooses() {
        assert_eq!((over(&wide, vec2(140.0, 95.0)), over(&wide, vec2(300.0, 95.0)), over(&wide, vec2(140.0, 120.0))), (Some(2), None, None));
        // Another title opens its menu; the same one leaves it open.
        assert_eq!((point(at(0, 1), 140.0, 95.0, false).0, point(at(2, 1), 140.0, 95.0, true).0), (Some(Open { menu: 2, ..Default::default() }), Some(at(2, 1))));
        // The lists of the last menu: x 235, items 20 high.
        let out = Open { out: true, ..at(4, 1) };
        assert_eq!((point(at(4, 0), 250.0, 130.0, false).0, point(at(4, 0), 250.0, 130.0, true)), (Some(out), (Some(out), None)));
        let x = 235.0 + 17.0 + wide("New Wingman") + 11.0 + 20.0;
        assert_eq!(point(out, x, 126.0 + 45.0, false).0, Some(Open { sub: Some(2), ..out }));
        assert_eq!(point(out, x, 126.0 + 45.0, true), (None, Some(Act::Drive("MTH1"))));
        // Away from it all, only a click closes.
        assert_eq!((point(out, 50.0, 300.0, false).0, point(out, 50.0, 300.0, true).0), (Some(out), None));
        assert_eq!(point(Open { menu: 3, ..Default::default() }, 200.0, 150.0, true), (Some(at(3, 2)), None));
    }
    #[test]
    fn changing_sides_keeps_the_class() {
        assert_eq!([("UTD", 1), ("MTD", 2), ("TTS+", 0), ("UTB", 1), ("MTH2", 2)].map(|(k, t)| alike(k, t)), ["MTD", "TTD", "UTS1", "MTB", "TTH"]);
    }
}
