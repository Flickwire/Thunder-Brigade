//! Which key, mouse button or controller button does what, and how the player
//! changes that. The menus, the map and recordings keep their own fixed buttons.
use crate::options::{Act, Layout};
use glam::{Vec2, vec2};
use sdl3::{keyboard::{Keycode, Mod, Scancode}, mouse::MouseButton};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thunder_brigade::{input::{Intent, PadState}, training::Need};

/// What flies the tank for as long as it's held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fly { Forward, Back, Left, Right, Up, Down, TurnLeft, TurnRight, NoseUp, NoseDown, /// Makes the turning keys slide the tank.
    Slide, Fire, Zoom }

/// What a control is bound to on the keyboard and mouse. The original names its
/// keys by letter; keys to fly with, and those the player picks, go by their place,
/// so that they stay together on any keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Bind { #[default] None, Key(Keycode), Place(Scancode), Mouse(MouseButton), /// Away from the player, or towards.
    Wheel(bool) }

/// Something pressed just now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Raw { Key(Keycode, Option<Scancode>), Mouse(MouseButton), Wheel(bool) }

/// The controller's buttons, but for the one that opens the menu bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pad { #[default] None, A, B, X, Y, Lb, Rb, Lt, Rt, LeftStick, RightStick, View, Up, Right, Down, Left }
/// Their names, in the settings too.
const PADS: [(Pad, &str); 15] = [
    (Pad::A, "A"), (Pad::B, "B"), (Pad::X, "X"), (Pad::Y, "Y"), (Pad::Lb, "LB"), (Pad::Rb, "RB"), (Pad::Lt, "LT"), (Pad::Rt, "RT"), (Pad::LeftStick, "Left stick click"), (Pad::RightStick, "Right stick click"),
    (Pad::View, "View"), (Pad::Up, "Up"), (Pad::Right, "Right"), (Pad::Down, "Down"), (Pad::Left, "Left"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum What { Fly(Fly), Do(Act) }
/// A control: its name in the settings file and on the screen, and what it's bound
/// to at first in each layout and on a controller.
struct Control { id: &'static str, name: &'static str, what: What, wasd: [Bind; 2], original: [Bind; 2], pad: Pad }

const NO: Bind = Bind::None;
const fn key(k: Keycode) -> [Bind; 2] { [Bind::Key(k), NO] }
const fn place(s: Scancode) -> [Bind; 2] { [Bind::Place(s), NO] }
const fn fly(id: &'static str, name: &'static str, f: Fly, wasd: [Bind; 2], original: [Bind; 2], pad: Pad) -> Control { Control { id, name, what: What::Fly(f), wasd, original, pad } }
const fn act(id: &'static str, name: &'static str, a: Act, wasd: [Bind; 2], original: [Bind; 2], pad: Pad) -> Control { Control { id, name, what: What::Do(a), wasd, original, pad } }
const fn same(id: &'static str, name: &'static str, a: Act, k: Keycode, pad: Pad) -> Control { act(id, name, a, key(k), key(k), pad) }
const NONE: [Bind; 2] = [NO; 2];
const LEFT: Bind = Bind::Mouse(MouseButton::Left);

pub const COUNT: usize = 40;
const LIST: [Control; COUNT] = [
    fly("forward", "Thrust forwards", Fly::Forward, place(Scancode::W), [Bind::Place(Scancode::A), Bind::Mouse(MouseButton::Middle)], Pad::None),
    fly("back", "Thrust backwards", Fly::Back, place(Scancode::S), place(Scancode::Z), Pad::None),
    fly("left", "Strafe left", Fly::Left, place(Scancode::A), NONE, Pad::None),
    fly("right", "Strafe right", Fly::Right, place(Scancode::D), NONE, Pad::None),
    fly("up", "Strafe up", Fly::Up, place(Scancode::Space), NONE, Pad::A),
    fly("down", "Strafe down", Fly::Down, place(Scancode::LCtrl), NONE, Pad::B),
    // With this the arrows slide the tank; without, they turn it.
    fly("slide", "Turn keys strafe", Fly::Slide, NONE, [Bind::Place(Scancode::LAlt), Bind::Place(Scancode::RAlt)], Pad::None),
    fly("turn-left", "Turn left", Fly::TurnLeft, place(Scancode::Left), place(Scancode::Left), Pad::None),
    fly("turn-right", "Turn right", Fly::TurnRight, place(Scancode::Right), place(Scancode::Right), Pad::None),
    // In the original, up means nose down, as with a stick.
    fly("nose-up", "Nose up", Fly::NoseUp, place(Scancode::Up), place(Scancode::Down), Pad::None),
    fly("nose-down", "Nose down", Fly::NoseDown, place(Scancode::Down), place(Scancode::Up), Pad::None),
    act("mouse", "Mouse on / off", Act::Aim, NONE, [Bind::Mouse(MouseButton::Right), NO], Pad::None),
    fly("fire", "Fire", Fly::Fire, [LEFT, NO], [LEFT, Bind::Place(Scancode::Space)], Pad::Rt),
    fly("zoom", "Zoom", Fly::Zoom, [Bind::Mouse(MouseButton::Right), NO], NONE, Pad::Lt),
    act("previous-weapon", "Previous weapon", Act::Step(-1), key(Keycode::Q), NONE, Pad::Lb),
    act("next-weapon", "Next weapon", Act::Step(1), key(Keycode::E), NONE, Pad::Rb),
    same("rockets", "Rockets", Act::Weapon(0), Keycode::_1, Pad::None),
    same("rail-gun", "Rail Gun", Act::Weapon(1), Keycode::_2, Pad::None),
    same("missiles", "Missiles", Act::Weapon(2), Keycode::_3, Pad::None),
    same("plasma", "Plasma", Act::Weapon(3), Keycode::_4, Pad::None),
    same("designator", "Designator", Act::Weapon(4), Keycode::_5, Pad::None),
    same("mines", "Mines", Act::Weapon(5), Keycode::_6, Pad::None),
    same("target", "Lock Target", Act::Target, Keycode::T, Pad::Y),
    same("sensors", "Toggle Sensors", Act::Sensors, Keycode::Tab, Pad::X),
    act("view", "Toggle View", Act::View, [Bind::Key(Keycode::I), Bind::Key(Keycode::V)], key(Keycode::I), Pad::RightStick),
    same("map", "Toggle Map", Act::Map, Keycode::M, Pad::LeftStick),
    act("fire-at-will", "Fire at Will", Act::Order(0), key(Keycode::F5), key(Keycode::W), Pad::Up),
    act("group-fire", "Group Fire", Act::Order(1), key(Keycode::F6), key(Keycode::G), Pad::Right),
    act("cover-me", "Cover Me", Act::Order(2), key(Keycode::F7), key(Keycode::V), Pad::Down),
    act("cease-fire", "Cease Fire", Act::Order(3), key(Keycode::F8), key(Keycode::C), Pad::Left),
    same("save", "Save", Act::Save, Keycode::F2, Pad::None),
    same("load", "Load", Act::Load, Keycode::F3, Pad::None),
    same("restart", "Restart", Act::Restart, Keycode::F4, Pad::None),
    same("pause", "Pause", Act::Pause, Keycode::P, Pad::None),
    same("finish", "Finish Mission", Act::Finish, Keycode::F, Pad::View),
    same("summary", "Summary", Act::Summary, Keycode::U, Pad::None),
    act("volume", "Volume", Act::Volume, NONE, key(Keycode::F5), Pad::None),
    act("joystick", "Use Joystick", Act::Stick, NONE, key(Keycode::F6), Pad::None),
    act("fullscreen", "Fullscreen", Act::Fullscreen, NONE, NONE, Pad::None),
    same("help", "Help", Act::Help, Keycode::F1, Pad::None),
];

/// These always do the same, so that there's a way to the menus whatever is changed.
pub fn reserved(k: Keycode) -> bool { matches!(k, Keycode::Escape | Keycode::F10 | Keycode::Return | Keycode::KpEnter) }

impl Bind {
    fn is(self, r: Raw) -> bool {
        match (self, r) {
            (Bind::Key(a), Raw::Key(b, _)) => a == b, (Bind::Place(a), Raw::Key(_, b)) => Some(a) == b,
            (Bind::Mouse(a), Raw::Mouse(b)) => a == b, (Bind::Wheel(a), Raw::Wheel(b)) => a == b, _ => false,
        }
    }
    /// A key's name as this keyboard has it, shortened as the original does.
    pub fn label(self) -> String {
        let named = |k: Keycode| k.name();
        let t = match self {
            Bind::None => return String::new(),
            Bind::Mouse(b) => return match b { MouseButton::Left => "Left button", MouseButton::Right => "Right button", MouseButton::Middle => "Middle button", MouseButton::X1 => "Button 4", _ => "Button 5" }.into(),
            Bind::Wheel(up) => return if up { "Wheel up" } else { "Wheel down" }.into(),
            Bind::Key(k) => named(k),
            // The game's fonts only have the letters of western Europe.
            Bind::Place(s) => Keycode::from_scancode(s, Mod::NOMOD, false).map(named).filter(|t| !t.is_empty() && t.chars().all(|c| (' '..='\u{ff}').contains(&c))).unwrap_or_else(|| s.name().into()),
        };
        match t.as_str() { "Tab" => "TAB".into(), "Left Ctrl" => "Ctrl".into(), "Left Alt" => "Alt".into(), "Left Shift" => "Shift".into(), t => t.replace("Keypad", "Num") }
    }
    fn write(self) -> String {
        match self {
            Bind::None => String::new(), Bind::Key(k) => format!("key {}", k.name()), Bind::Place(s) => format!("place {}", s.name()),
            Bind::Mouse(b) => format!("mouse {}", b as u8), Bind::Wheel(up) => format!("wheel {}", if up { "up" } else { "down" }),
        }
    }
    fn read(t: &str) -> Option<Self> {
        if t.is_empty() { return Some(NO); }
        let (kind, name) = t.split_once(' ')?;
        match kind {
            "key" => Keycode::from_name(name).filter(|k| !reserved(*k)).map(Bind::Key),
            "place" => Scancode::from_name(name).map(Bind::Place),
            "mouse" => [MouseButton::Left, MouseButton::Middle, MouseButton::Right, MouseButton::X1, MouseButton::X2].into_iter().find(|b| (*b as u8).to_string() == name).map(Bind::Mouse),
            "wheel" => Some(Bind::Wheel(name == "up")),
            _ => None,
        }
    }
}

impl Pad {
    pub fn label(self) -> &'static str { PADS.iter().find(|p| p.0 == self).map_or("", |p| p.1) }
    pub fn down(self, p: &PadState) -> bool {
        match self {
            Pad::None => false, Pad::A => p.climb, Pad::B => p.descend, Pad::X => p.sensors, Pad::Y => p.target, Pad::Lb => p.prev, Pad::Rb => p.next, Pad::Lt => p.lt > 0.25, Pad::Rt => p.rt > 0.25,
            Pad::LeftStick => p.map, Pad::RightStick => p.camera, Pad::View => p.restart, Pad::Up => p.dpad[0], Pad::Right => p.dpad[1], Pad::Down => p.dpad[2], Pad::Left => p.dpad[3],
        }
    }
    /// The button that went down since `was`.
    pub fn pressed(now: &PadState, was: &PadState) -> Option<Self> { PADS.iter().map(|p| p.0).find(|p| p.down(now) && !p.down(was)) }
}

/// All that is bound, in the order of the list. Only what differs from the start
/// is written to the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub struct Binds { wasd: [[Bind; 2]; COUNT], original: [[Bind; 2]; COUNT], pad: [Pad; COUNT] }
impl Default for Binds { fn default() -> Self { Binds { wasd: LIST.each_ref().map(|c| c.wasd), original: LIST.each_ref().map(|c| c.original), pad: LIST.each_ref().map(|c| c.pad) } } }

/// As text, so that a name this version doesn't know costs nothing else.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved { wasd: BTreeMap<String, Vec<String>>, original: BTreeMap<String, Vec<String>>, controller: BTreeMap<String, String> }
impl From<Binds> for Saved {
    fn from(b: Binds) -> Self {
        let first = Binds::default();
        let keys = |now: &[[Bind; 2]; COUNT], was: &[[Bind; 2]; COUNT]| LIST.iter().zip(now.iter().zip(was)).filter(|(_, (a, b))| a != b).map(|(c, (a, _))| (c.id.to_string(), a.iter().map(|b| b.write()).collect())).collect();
        Saved { wasd: keys(&b.wasd, &first.wasd), original: keys(&b.original, &first.original), controller: LIST.iter().zip(b.pad.iter().zip(&first.pad)).filter(|(_, (a, b))| a != b).map(|(c, (a, _))| (c.id.into(), a.label().into())).collect() }
    }
}
impl From<Saved> for Binds {
    fn from(s: Saved) -> Self {
        let mut b = Binds::default();
        for (now, saved) in [(&mut b.wasd, &s.wasd), (&mut b.original, &s.original)] {
            for (c, k) in LIST.iter().zip(now) { if let Some(v) = saved.get(c.id) { *k = [0, 1].map(|i| v.get(i).and_then(|t| Bind::read(t)).unwrap_or_default()); } }
        }
        for (c, k) in LIST.iter().zip(&mut b.pad) { if let Some(t) = s.controller.get(c.id) { *k = PADS.iter().find(|p| p.1 == t).map_or(Pad::None, |p| p.0); } }
        b
    }
}

pub fn name(row: usize) -> &'static str { LIST[row].name }

/// What the controls that are held mean, whichever device they're on.
fn flying(l: Layout, down: impl Fn(Fly) -> bool) -> Intent {
    let pair = |a, b| down(a) as i32 as f32 - down(b) as i32 as f32;
    let turn = vec2(pair(Fly::TurnRight, Fly::TurnLeft), pair(Fly::NoseUp, Fly::NoseDown));
    let slide = down(Fly::Slide);
    // Sliding goes the way the arrow points, whatever that does to the nose.
    let rise = if l == Layout::Original { -turn.y } else { turn.y };
    let by = if slide { vec2(turn.x, rise) } else { Vec2::ZERO };
    Intent {
        drive: vec2((pair(Fly::Right, Fly::Left) + by.x).clamp(-1.0, 1.0), pair(Fly::Forward, Fly::Back)).clamp_length_max(1.0),
        aim_rate: if slide { Vec2::ZERO } else { turn }, lift: (pair(Fly::Up, Fly::Down) + by.y).clamp(-1.0, 1.0), fire: down(Fly::Fire), precise: down(Fly::Zoom), ..Default::default()
    }
}

impl Binds {
    fn table(&self, l: Layout) -> &[[Bind; 2]; COUNT] { match l { Layout::Wasd => &self.wasd, Layout::Original => &self.original } }
    fn row(what: What) -> Option<usize> { LIST.iter().position(|c| c.what == what) }
    pub fn keys(&self, l: Layout, row: usize) -> [Bind; 2] { self.table(l)[row] }
    pub fn pad(&self, row: usize) -> Pad { self.pad[row] }
    /// Whether the keys are still those the layout came with.
    pub fn fresh(&self, l: Layout) -> bool { *self.table(l) == *Self::default().table(l) }
    pub fn reset(&mut self, l: Layout) {
        let first = Self::default();
        match l { Layout::Wasd => self.wasd = first.wasd, Layout::Original => self.original = first.original }
        self.pad = first.pad;
    }

    /// Whether this can be put to that use: the wheel can't be held, and some keys
    /// are always the menus'.
    pub fn fits(row: usize, r: Raw) -> bool {
        match r {
            Raw::Wheel(_) => matches!(LIST[row].what, What::Do(_)),
            Raw::Key(k, s) => !reserved(k) && s.is_some_and(|s| !s.name().is_empty()),
            Raw::Mouse(b) => b != MouseButton::Unknown,
        }
    }
    /// Binds a key or mouse button. If something else had it, that loses it and is
    /// given back.
    pub fn set(&mut self, l: Layout, row: usize, slot: usize, r: Raw) -> Option<usize> {
        let t = match l { Layout::Wasd => &mut self.wasd, Layout::Original => &mut self.original };
        let mut lost = None;
        for (i, k) in t.iter_mut().enumerate() { for b in k { if b.is(r) { *b = NO; if i != row { lost = Some(i); } } } }
        t[row][slot] = match r { Raw::Key(_, Some(s)) => Bind::Place(s), Raw::Key(k, None) => Bind::Key(k), Raw::Mouse(b) => Bind::Mouse(b), Raw::Wheel(up) => Bind::Wheel(up) };
        lost
    }
    pub fn set_pad(&mut self, row: usize, p: Pad) -> Option<usize> {
        let lost = self.pad.iter().position(|o| *o == p).filter(|&i| i != row);
        if let Some(i) = lost { self.pad[i] = Pad::None; }
        self.pad[row] = p;
        lost
    }
    pub fn clear(&mut self, l: Layout, row: usize, slot: usize) { match (slot, l) { (2, _) => self.pad[row] = Pad::None, (s, Layout::Wasd) => self.wasd[row][s] = NO, (s, _) => self.original[row][s] = NO } }

    /// What a press asks for.
    pub fn act(&self, l: Layout, r: Raw, m: Mod) -> Option<Act> {
        if let Raw::Key(k, _) = r {
            if k == Keycode::X && m.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) { return Some(Act::Exit); }
            if k == Keycode::F12 && m.intersects(Mod::LALTMOD | Mod::RALTMOD) { return Some(Act::Skip); }
            match k { Keycode::Return | Keycode::KpEnter => return Some(Act::Onward), Keycode::Escape | Keycode::F10 => return Some(Act::Bar), _ => {} }
        }
        LIST.iter().zip(self.table(l)).find_map(|(c, k)| match c.what { What::Do(a) if k.iter().any(|b| b.is(r)) => Some(a), _ => None })
    }
    /// What the keys and buttons that are down mean for flying.
    pub fn held(&self, l: Layout, key: impl Fn(Scancode) -> bool, button: impl Fn(MouseButton) -> bool) -> Intent {
        let t = self.table(l);
        flying(l, |f| Self::row(What::Fly(f)).is_some_and(|i| t[i].iter().any(|b| match b { Bind::Place(s) => key(*s), Bind::Mouse(b) => button(*b), _ => false })))
    }
    /// The same for a controller, beside its sticks.
    pub fn held_pad(&self, l: Layout, now: &PadState) -> Intent { flying(l, |f| Self::row(What::Fly(f)).is_some_and(|i| self.pad[i].down(now))) }
    pub fn acts_pad(&self, now: &PadState, was: &PadState) -> impl Iterator<Item = Act> { LIST.iter().zip(&self.pad).filter_map(|(c, p)| match c.what { What::Do(a) if p.down(now) && !p.down(was) => Some(a), _ => None }) }
    pub fn down_pad(&self, a: Act, p: &PadState) -> bool { Self::row(What::Do(a)).is_some_and(|i| self.pad[i].down(p)) }

    /// The key's name, as the menu bar shows it.
    pub fn label(&self, l: Layout, a: Act) -> String { match a { Act::Exit => "Ctrl+X".into(), _ => Self::row(What::Do(a)).map_or(String::new(), |i| self.first(l, i)) } }
    pub fn label_pad(&self, a: Act) -> &'static str { Self::row(What::Do(a)).map_or("", |i| self.pad[i].label()) }
    fn first(&self, l: Layout, row: usize) -> String { self.table(l)[row].iter().find(|b| **b != NO).map_or(String::new(), |b| b.label()) }

    /// The controls that a lesson's exercise needs, unless they are the ones that
    /// the lesson names already.
    pub fn lesson(&self, l: Layout, pad: bool, need: Need) -> String {
        let rows: &[What] = match need {
            Need::Thrust => &[What::Fly(Fly::Forward)], Need::Reverse => &[What::Fly(Fly::Back)], Need::Fire => &[What::Fly(Fly::Fire)],
            Need::Strafe if !pad => &[What::Fly(Fly::Left), What::Fly(Fly::Right), What::Fly(Fly::Up), What::Fly(Fly::Down)], Need::Strafe => &[What::Fly(Fly::Up), What::Fly(Fly::Down)],
            Need::Weapon if !pad => &[What::Do(Act::Weapon(1))], Need::Weapon => &[What::Do(Act::Step(-1)), What::Do(Act::Step(1))],
            Need::Sensors => &[What::Do(Act::Sensors)], Need::Map => &[What::Do(Act::Map)],
        };
        let rows: Vec<usize> = rows.iter().filter_map(|w| Self::row(*w)).collect();
        if !pad && l == Layout::Original && need == Need::Strafe {
            let i = Self::row(What::Fly(Fly::Slide)).unwrap();
            if rows.iter().all(|&i| self.original[i] == NONE) { return if self.original[i] == LIST[i].original { String::new() } else { self.first(l, i) }; }
        }
        else if !pad && rows.iter().all(|&i| self.table(l)[i] == LIST[i].original) { return String::new(); }
        rows.chunks(2).map(|r| self.join(l, pad, r)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
    }
    fn join(&self, l: Layout, pad: bool, rows: &[usize]) -> String {
        rows.iter().map(|&i| if pad { self.pad[i].label().into() } else { self.first(l, i) }).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" / ")
    }

    /// The list of controls for the help window, in the words of the original's own.
    pub fn help(&self, l: Layout, pad: bool) -> Vec<(String, String)> {
        use {Act::*, Fly::*};
        let (f, d) = (What::Fly, What::Do);
        let turn = [TurnLeft, TurnRight, NoseUp, NoseDown].map(|x| Self::row(f(x)).unwrap());
        let arrows = turn.iter().all(|&i| self.table(l)[i][0] == if l == Layout::Wasd { LIST[i].wasd[0] } else { LIST[i].original[0] });
        let mut out: Vec<(String, String)> = vec![];
        let fixed: &[(&str, &str)] = if pad { &[("Right stick", "Turn"), ("Left stick", "Thrust and strafe")] } else if arrows { &[("Arrow keys or mouse", "Turn")] } else { &[] };
        out.extend(fixed.iter().map(|r| (r.0.into(), r.1.into())));
        let mut rows: Vec<(Vec<What>, &str)> = vec![];
        if pad || !arrows { rows.extend([(vec![f(TurnLeft), f(TurnRight)], "Turn"), (vec![f(NoseUp), f(NoseDown)], "Nose up / down")]); }
        rows.extend([(vec![f(Forward)], "Thrust forwards"), (vec![f(Back)], "Thrust backwards"), (vec![f(Left), f(Right)], "Strafe"), (vec![f(Slide)], "Strafe"), (vec![f(Up), f(Down)], "Strafe up / down"), (vec![f(Fire)], "Fire"), (vec![f(Zoom)], "Zoom"),
            (vec![d(Step(-1)), d(Step(1))], "Select weapon")]);
        rows.extend(if pad { [(d(Target), "Lock Target"), (d(Sensors), "Toggle Sensor Active/Passive")] } else { [(d(Sensors), "Toggle Sensor Active/Passive"), (d(Target), "Lock Target")] }.map(|r| (vec![r.0], r.1)));
        if pad { rows.extend((0..4).map(|i| (vec![d(Order(i))], crate::bar::ORDERS[i]))); }
        rows.extend([(vec![d(View)], "Toggle View"), (vec![d(Map)], "Toggle Map")]);
        if pad {
            rows.push((vec![d(Finish)], "Finish Mission"));
            // Whatever else the player has put on the controller.
            let told: Vec<What> = rows.iter().flat_map(|r| r.0.clone()).collect();
            rows.extend(LIST.iter().filter(|c| !told.contains(&c.what)).map(|c| (vec![c.what], c.name)));
        }
        for (what, text) in rows {
            let keys = self.join(l, pad, &what.into_iter().filter_map(Self::row).collect::<Vec<_>>());
            if !keys.is_empty() { out.push((keys, text.into())); }
        }
        if !pad { out.extend([("", ""), ("Esc", "Menu")].map(|r| (r.0.into(), r.1.into()))); }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: Layout = Layout::Wasd;
    const O: Layout = Layout::Original;
    fn typed(k: Keycode) -> Raw { Raw::Key(k, None) }
    fn at(s: Scancode) -> Raw { Raw::Key(Keycode::Unknown, Some(s)) }
    fn row(id: &str) -> usize { LIST.iter().position(|c| c.id == id).unwrap() }

    #[test]
    fn nothing_is_bound_twice_at_first() {
        let b = Binds::default();
        for l in [W, O] {
            let all: Vec<Bind> = b.table(l).iter().flatten().copied().filter(|b| *b != NO).collect();
            for (i, a) in all.iter().enumerate() { assert!(!all[..i].contains(a), "{l:?} {a:?}"); }
        }
        let pads: Vec<Pad> = b.pad.iter().copied().filter(|p| *p != Pad::None).collect();
        // Every button has a use.
        assert_eq!(pads.len(), PADS.len());
        assert!(PADS.iter().all(|p| pads.contains(&p.0)));
        for (i, c) in LIST.iter().enumerate() { assert_eq!((row(c.id), Binds::row(c.what)), (i, Some(i))); }
    }
    #[test]
    fn both_layouts_name_the_keys_they_use() {
        let b = Binds::default();
        let act = |l, k, m| b.act(l, typed(k), m);
        assert_eq!((act(O, Keycode::W, Mod::NOMOD), b.label(O, Act::Order(0)), b.label(O, Act::Volume)), (Some(Act::Order(0)), "W".into(), "F5".into()));
        // Flying keys don't give orders, and orders keep the keys they had.
        assert_eq!((act(W, Keycode::W, Mod::NOMOD), act(W, Keycode::F5, Mod::NOMOD), b.label(W, Act::Order(0)), b.label(W, Act::Volume)), (None, Some(Act::Order(0)), "F5".into(), "".into()));
        assert_eq!((act(W, Keycode::V, Mod::NOMOD), b.label(W, Act::View), act(W, Keycode::X, Mod::LCTRLMOD), act(W, Keycode::X, Mod::NOMOD)), (Some(Act::View), "I".into(), Some(Act::Exit), None));
        assert_eq!((b.act(O, Raw::Mouse(MouseButton::Right), Mod::NOMOD), b.act(W, Raw::Mouse(MouseButton::Right), Mod::NOMOD), b.label(W, Act::Sensors)), (Some(Act::Aim), None, "TAB".into()));
    }
    #[test]
    fn alt_turns_arrows_into_strafing() {
        let b = Binds::default();
        let keys = |l: Layout, d: &[Scancode]| b.held(l, |s| d.contains(&s), |_| false);
        let i = keys(O, &[Scancode::Up, Scancode::Right, Scancode::A]);
        assert_eq!((i.aim_rate, i.drive, i.lift), (vec2(1.0, -1.0), vec2(0.0, 1.0), 0.0));
        let i = keys(O, &[Scancode::Up, Scancode::Right, Scancode::LAlt, Scancode::Space]);
        assert_eq!((i.aim_rate, i.drive, i.lift, i.fire), (vec2(0.0, 0.0), vec2(1.0, 0.0), 1.0, true));
        let i = keys(W, &[Scancode::Up, Scancode::A]);
        assert_eq!((i.aim_rate, i.drive), (vec2(0.0, 1.0), vec2(-1.0, 0.0)));
        assert_eq!(keys(W, &[Scancode::W, Scancode::D, Scancode::LCtrl]).lift, -1.0);
    }
    #[test]
    fn a_key_moves_to_its_new_use() {
        let mut b = Binds::default();
        assert_eq!(b.set(W, row("rockets"), 1, Raw::Key(Keycode::T, Some(Scancode::T))), Some(row("target")));
        assert_eq!((b.act(W, Raw::Key(Keycode::T, Some(Scancode::T)), Mod::NOMOD), b.label(W, Act::Target), b.label(W, Act::Weapon(0))), (Some(Act::Weapon(0)), "".into(), "1".into()));
        // The other layout is as it was, and nothing is lost to itself.
        assert!(b.fresh(O) && !b.fresh(W));
        assert_eq!(b.set(W, row("rockets"), 0, Raw::Key(Keycode::T, Some(Scancode::T))), None);
        assert_eq!(b.keys(W, row("rockets")), [Bind::Place(Scancode::T), NO]);
        assert_eq!(b.set(W, row("fire"), 1, at(Scancode::W)), Some(row("forward")));
        assert!(b.held(W, |s| s == Scancode::W, |_| false).fire);
        assert_eq!(b.set(W, row("next-weapon"), 1, Raw::Wheel(true)), None);
        assert_eq!(b.act(W, Raw::Wheel(true), Mod::NOMOD), Some(Act::Step(1)));
        b.clear(W, row("next-weapon"), 1);
        assert_eq!(b.act(W, Raw::Wheel(true), Mod::NOMOD), None);
        assert!(!Binds::fits(row("fire"), Raw::Wheel(true)) && !Binds::fits(0, Raw::Key(Keycode::F10, Some(Scancode::F10))) && !Binds::fits(0, Raw::Key(Keycode::Return, Some(Scancode::Return))));
        b.reset(W);
        assert_eq!(b, Binds::default());
    }
    #[test]
    fn controller_buttons_move_too() {
        let mut b = Binds::default();
        let (up, a, x) = (PadState::default(), PadState { climb: true, ..Default::default() }, PadState { sensors: true, ..Default::default() });
        assert_eq!((b.held_pad(W, &a).lift, b.acts_pad(&x, &up).collect::<Vec<_>>()), (1.0, vec![Act::Sensors]));
        assert_eq!(b.set_pad(row("up"), Pad::X), Some(row("sensors")));
        assert_eq!((b.held_pad(W, &x).lift, b.held_pad(W, &a).lift, b.acts_pad(&x, &up).count(), b.label_pad(Act::Sensors)), (1.0, 0.0, 0, ""));
        assert_eq!((b.set_pad(row("mines"), Pad::A), b.acts_pad(&a, &up).collect::<Vec<_>>(), b.acts_pad(&a, &a).count()), (None, vec![Act::Weapon(5)], 0));
        assert_eq!(Pad::pressed(&PadState { rt: 0.5, ..a }, &a), Some(Pad::Rt));
        assert!(b.help(W, true).contains(&("A".into(), "Mines".into())));
    }
    #[test]
    fn only_changes_are_kept_and_odd_ones_cost_nothing_else() {
        let mut b = Binds::default();
        assert_eq!(serde_json::to_string(&b).unwrap(), r#"{"wasd":{},"original":{},"controller":{}}"#);
        b.set(W, row("up"), 1, at(Scancode::LShift));
        b.set(W, row("view"), 1, Raw::Mouse(MouseButton::X1));
        b.set(O, row("map"), 1, Raw::Wheel(false));
        b.set_pad(row("zoom"), Pad::LeftStick);
        let t = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Binds>(&t).unwrap(), b, "{t}");
        let b: Binds = serde_json::from_str(r#"{"wasd":{"up":["place Q"],"jump":["place J"],"down":["laser 1"]},"controller":{"fire":"A","zoom":"Z"},"more":1}"#).unwrap();
        assert_eq!((b.keys(W, row("up")), b.keys(W, row("down")), b.pad(row("fire")), b.pad(row("zoom")), b.fresh(O)), ([Bind::Place(Scancode::Q), NO], NONE, Pad::A, Pad::None, true));
    }
    #[test]
    fn help_names_what_is_bound() {
        let mut b = Binds::default();
        let show = |b: &Binds, l, pad| b.help(l, pad).into_iter().map(|r| format!("{}: {}", r.0, r.1)).collect::<Vec<_>>();
        assert_eq!(show(&b, W, false), ["Arrow keys or mouse: Turn", "W: Thrust forwards", "S: Thrust backwards", "A / D: Strafe", "Space / Ctrl: Strafe up / down", "Left button: Fire", "Right button: Zoom", "Q / E: Select weapon", "TAB: Toggle Sensor Active/Passive", "T: Lock Target", "I: Toggle View", "M: Toggle Map", ": ", "Esc: Menu"]);
        assert_eq!(show(&b, W, true), ["Right stick: Turn", "Left stick: Thrust and strafe", "A / B: Strafe up / down", "RT: Fire", "LT: Zoom", "LB / RB: Select weapon", "Y: Lock Target", "X: Toggle Sensor Active/Passive", "Up: Fire at Will", "Right: Group Fire", "Down: Cover Me", "Left: Cease Fire", "Right stick click: Toggle View", "Left stick click: Toggle Map", "View: Finish Mission"]);
        b.set(W, row("turn-left"), 0, at(Scancode::J));
        assert_eq!(show(&b, W, false)[..2], ["J / Right: Turn", "Up / Down: Nose up / down"]);
        // Lessons name the original's keys, so only others are told.
        let b = Binds::default();
        assert_eq!([Need::Thrust, Need::Strafe, Need::Fire, Need::Map, Need::Sensors].map(|n| b.lesson(O, false, n)), [""; 5]);
        assert_eq!([Need::Thrust, Need::Strafe, Need::Fire, Need::Map].map(|n| b.lesson(W, false, n)), ["W", "A / D, Space / Ctrl", "Left button", ""]);
        assert_eq!([Need::Strafe, Need::Weapon, Need::Map].map(|n| b.lesson(W, true, n)), ["A / B", "LB / RB", "Left stick click"]);
    }
}
