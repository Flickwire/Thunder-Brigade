//! The player's settings, kept in the config folder, and what each key does.
use glam::vec2;
use sdl3::{keyboard::{Keycode, Mod, Scancode}, mouse::MouseButton};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use thunder_brigade::input::Intent;

/// `Wasd` steers with the mouse; `Original` has the keys of 1998.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout { #[default] Wasd, Original }

/// How finely the ground is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Detail { Low, Medium, #[default] High }

/// The sizes the world can be drawn at in a window of this one, besides its own:
/// the same shape, and lower.
pub fn modes((w, h): (u32, u32)) -> impl Iterator<Item = (u32, u32)> {
    [1080, 800, 720, 600, 480].into_iter().filter(move |&m| m < h).map(move |m| ((w as f32 * (m as f32 / h as f32)).round() as u32, m))
}

/// Help for seeing and hearing what goes on, all off as the original has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    /// Friend and foe in colours, and shapes, that don't rest on telling red from green.
    pub colors: bool,
    /// Larger letters on the battle's display.
    pub large: bool,
    /// Messages stay while they are spoken, on a dark ground, and alarms have words.
    pub captions: bool,
}
/// One of the above, to be switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aid { Colors, Large, Captions }
impl Access {
    pub fn switch(&mut self, a: Aid) { let v = match a { Aid::Colors => &mut self.colors, Aid::Large => &mut self.large, Aid::Captions => &mut self.captions }; *v = !*v; }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Volumes, out of 100.
    pub effects: u8, pub music: u8, pub voice: u8,
    /// Whether briefings are read aloud.
    pub read_aloud: bool,
    pub layout: Layout,
    pub detail: Detail,
    pub access: Access,
    /// The height the world is drawn at, or 0 for the window's own.
    pub video: u32,
    /// Speeds of the mouse and the stick, 50 being the usual, and how much to add
    /// to the stick's own dead zone.
    pub mouse: u8, pub stick: u8, pub dead: u8,
    pub invert: bool, pub joystick: bool, pub fullscreen: bool,
    /// Whether battles are recorded.
    pub record: bool,
    /// The last single scenario, and its difficulty.
    pub scenario: String, pub difficulty: usize,
}

impl Default for Options {
    fn default() -> Self { Options { effects: 100, music: 100, voice: 100, read_aloud: true, layout: Layout::Wasd, detail: Detail::High, access: Access::default(), video: 0, mouse: 50, stick: 50, dead: 0, invert: false, joystick: true, fullscreen: true, record: false, scenario: "single player scenarios/venetrop domination".into(), difficulty: 2 } }
}

/// Puts a damaged file aside, under a name not yet taken, in case the player can mend it.
pub fn set_aside(file: &std::path::Path) -> std::io::Result<()> {
    let aside = (1..).map(|n| file.with_extension(format!("damaged{n}"))).find(|p| !p.exists()).unwrap();
    fs::rename(file, aside)
}

/// Writes a file so that a crash or a full disk can't leave half of one.
pub fn replace(to: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let part = to.with_extension("part");
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    let mut f = fs::File::create(&part)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&part, to)
}

impl Options {
    fn file() -> PathBuf { crate::os::settings().join("options.json") }
    /// Settings are easily made again, so a damaged file only costs those.
    pub fn load() -> Self { fs::read(Self::file()).ok().and_then(|d| serde_json::from_slice::<Self>(&d).map_err(|e| eprintln!("{}: {e}", Self::file().display())).ok()).unwrap_or_default().tidy() }
    pub fn save(&self) { if let Err(e) = replace(&Self::file(), &serde_json::to_vec_pretty(self).unwrap()) { eprintln!("{}: {e}", Self::file().display()); } }
    fn tidy(mut self) -> Self {
        for v in [&mut self.effects, &mut self.music, &mut self.voice, &mut self.mouse, &mut self.dead, &mut self.stick] { *v = (*v).min(100); }
        self.difficulty = self.difficulty.min(4);
        self
    }
    /// From a quarter to four times the usual speed.
    pub fn pace(v: u8) -> f32 { 4f32.powf(v as f32 / 50.0 - 1.0) }
}

/// Something the player can ask for with a key or from the menu bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Bar, Save, Load, Restart, Pause, Finish, Summary, Exit, View, Map, Volume, Fullscreen, Joystick, Stick, Keys(Layout), Detail(Detail), Video(u32), Aid(Aid), Mouse, Weapon(usize), Order(usize), Help, Sensors, Target,
    /// The next or the last weapon, and switching the mouse on and off.
    Step(i32), Aim,
    /// Skipping a mission, first asked and then done.
    Skip, Skipped,
    /// Goes on with a lesson.
    Onward,
    /// Recordings: whether to make them, and the list of them.
    Record, Tapes,
    /// While one plays: another tank, the free camera, and slower or faster.
    Tank(i32), Free, Pace(i32),
}

/// The keys while a recording plays. The rest is for the free camera.
const TAPE: [(Act, Keycode, &str); 13] = [
    (Act::Save, Keycode::F2, "F2"), (Act::Restart, Keycode::F4, "F4"), (Act::Pause, Keycode::P, "P"), (Act::View, Keycode::I, "I"), (Act::View, Keycode::V, "I"), (Act::Free, Keycode::F, "F"),
    (Act::Tank(1), Keycode::N, "N"), (Act::Tank(-1), Keycode::B, "B"), (Act::Pace(-1), Keycode::Comma, ","), (Act::Pace(1), Keycode::Period, "."),
    (Act::Help, Keycode::F1, "F1"), (Act::Bar, Keycode::Escape, "Esc"), (Act::Bar, Keycode::F10, "F10"),
];
pub fn tape_act(k: Keycode, m: Mod) -> Option<Act> {
    if k == Keycode::X && m.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) { return Some(Act::Exit); }
    TAPE.iter().find(|e| e.1 == k).map(|e| e.0)
}
pub fn tape_label(a: Act) -> &'static str { if a == Act::Exit { "Ctrl+X" } else { TAPE.iter().find(|e| e.0 == a).map_or("", |e| e.2) } }

/// Keys of the original, and what differs with `Wasd`. Letters used for flying
/// there keep their place, so some items of the menu bar go without a key.
const KEYS: [(Act, Keycode, &str); 27] = [
    (Act::Save, Keycode::F2, "F2"), (Act::Load, Keycode::F3, "F3"), (Act::Restart, Keycode::F4, "F4"), (Act::Pause, Keycode::P, "P"), (Act::Finish, Keycode::F, "F"), (Act::Summary, Keycode::U, "U"),
    (Act::View, Keycode::I, "I"), (Act::Map, Keycode::M, "M"), (Act::Volume, Keycode::F5, "F5"), (Act::Stick, Keycode::F6, "F6"),
    (Act::Weapon(0), Keycode::_1, "1"), (Act::Weapon(1), Keycode::_2, "2"), (Act::Weapon(2), Keycode::_3, "3"), (Act::Weapon(3), Keycode::_4, "4"), (Act::Weapon(4), Keycode::_5, "5"), (Act::Weapon(5), Keycode::_6, "6"),
    (Act::Order(0), Keycode::W, "W"), (Act::Order(1), Keycode::G, "G"), (Act::Order(2), Keycode::V, "V"), (Act::Order(3), Keycode::C, "C"),
    (Act::Help, Keycode::F1, "F1"), (Act::Sensors, Keycode::Tab, "TAB"), (Act::Target, Keycode::T, "T"),
    (Act::Bar, Keycode::Escape, "Esc"), (Act::Bar, Keycode::F10, "F10"), (Act::Step(-1), Keycode::Unknown, ""), (Act::Step(1), Keycode::Unknown, ""),
];
const WASD: [(Act, Keycode, &str); 7] = [
    (Act::Order(0), Keycode::F5, "F5"), (Act::Order(1), Keycode::F6, "F6"), (Act::Order(2), Keycode::F7, "F7"), (Act::Order(3), Keycode::F8, "F8"),
    (Act::View, Keycode::V, "I"), (Act::Step(-1), Keycode::Q, "Q"), (Act::Step(1), Keycode::E, "E"),
];

impl Layout {
    fn keys(self) -> impl Iterator<Item = &'static (Act, Keycode, &'static str)> {
        let new: &[_] = if self == Layout::Wasd { &WASD } else { &[] };
        let taken = |k: &(Act, Keycode, &str)| new.iter().any(|n| n.1 == k.1 || (matches!(k.0, Act::Order(_)) && n.0 == k.0));
        new.iter().chain(KEYS.iter().filter(move |k| !taken(k)))
    }
    pub fn act(self, k: Keycode, m: Mod) -> Option<Act> {
        if k == Keycode::X && m.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) { return Some(Act::Exit); }
        if k == Keycode::F12 && m.intersects(Mod::LALTMOD | Mod::RALTMOD) { return Some(Act::Skip); }
        if matches!(k, Keycode::Return | Keycode::KpEnter) { return Some(Act::Onward); }
        self.keys().find(|e| e.1 == k).map(|e| e.0)
    }
    /// The key's name, as the menu bar shows it.
    pub fn label(self, a: Act) -> &'static str { if a == Act::Exit { "Ctrl+X" } else { self.keys().find(|e| e.0 == a).map_or("", |e| e.2) } }

    /// What the keys and buttons that are down mean for flying.
    pub fn held(self, key: impl Fn(Scancode) -> bool, button: impl Fn(MouseButton) -> bool) -> Intent {
        let down = |s| key(s) as i32 as f32;
        let arrows = vec2(down(Scancode::Right) - down(Scancode::Left), down(Scancode::Up) - down(Scancode::Down));
        let fire = button(MouseButton::Left);
        match self {
            Layout::Wasd => Intent {
                drive: vec2(down(Scancode::D) - down(Scancode::A), down(Scancode::W) - down(Scancode::S)).clamp_length_max(1.0),
                aim_rate: arrows, lift: down(Scancode::Space) - down(Scancode::LCtrl), fire, precise: button(MouseButton::Right), ..Default::default()
            },
            Layout::Original => {
                // With Alt the arrows slide the tank; without, they turn it, and up
                // means nose down, as with a stick.
                let slide = key(Scancode::LAlt) || key(Scancode::RAlt);
                let ahead = (down(Scancode::A) + button(MouseButton::Middle) as i32 as f32).min(1.0) - down(Scancode::Z);
                Intent {
                    drive: vec2(if slide { arrows.x } else { 0.0 }, ahead).clamp_length_max(1.0),
                    aim_rate: if slide { vec2(0.0, 0.0) } else { vec2(arrows.x, -arrows.y) },
                    lift: if slide { arrows.y } else { 0.0 }, fire: fire || key(Scancode::Space), ..Default::default()
                }
            }
        }
    }
}

/// The control list for a controller, in the words of the original's own.
pub const PAD: [(&str, &str); 15] = [
    ("Right stick", "Turn"), ("Left stick", "Thrust and strafe"), ("A / B", "Strafe up / down"), ("RT", "Fire"), ("LT", "Zoom"), ("LB / RB", "Select weapon"), ("Y", "Lock Target"), ("X", "Toggle Sensor Active/Passive"),
    ("Up", "Fire at Will"), ("Right", "Group Fire"), ("Down", "Cover Me"), ("Left", "Cease Fire"), ("Right stick click", "Toggle View"), ("Left stick click", "Toggle Map"), ("View", "Finish Mission"),
];
/// The same for the keyboard, where it isn't as the original's own list has it.
pub const WASD_HELP: [(&str, &str); 14] = [
    ("Arrow keys or mouse", "Turn"), ("W", "Thrust forwards"), ("S", "Thrust backwards"), ("A / D", "Strafe"), ("Space / Ctrl", "Strafe up / down"), ("Left button", "Fire"), ("Right button", "Zoom"), ("Q / E", "Select weapon"), ("Tab", "Toggle Sensor Active/Passive"),
    ("T", "Lock Target"), ("I", "Toggle View"), ("M", "Toggle Map"), ("", ""), ("Esc", "Menu"),
];

/// What there is to do while a recording plays, with a controller and with keys.
pub const PAD_TAPE: [(&str, &str); 9] = [
    ("X", "Pause"), ("Left / Right", "Slower / Faster"), ("LB / RB", "Previous / next tank"), ("Right stick click", "Toggle View"), ("Y", "Free Camera"), ("Sticks", "Move the free camera"), ("A / B", "Free camera up / down"), ("RT", "Move faster"), ("LT", "Zoom"),
];
pub const KEYS_TAPE: [(&str, &str); 8] = [
    ("P", "Pause"), (", / .", "Slower / Faster"), ("B / N", "Previous / next tank"), ("I", "Toggle View"), ("F", "Free Camera"), ("Flying keys", "Move the free camera"), ("Fire", "Move faster"), ("Right button", "Zoom"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_layouts_name_the_keys_they_use() {
        for (l, k) in [Layout::Wasd, Layout::Original].into_iter().flat_map(|l| l.keys().map(move |k| (l, k))) { if k.1 != Keycode::Unknown { assert_eq!(l.act(k.1, Mod::NOMOD), Some(k.0)); } }
        let (o, w) = (Layout::Original, Layout::Wasd);
        assert_eq!((o.act(Keycode::W, Mod::NOMOD), o.label(Act::Order(0)), o.label(Act::Volume)), (Some(Act::Order(0)), "W", "F5"));
        // Flying keys don't give orders, and orders keep the keys they had.
        assert_eq!((w.act(Keycode::W, Mod::NOMOD), w.act(Keycode::F5, Mod::NOMOD), w.label(Act::Order(0)), w.label(Act::Volume)), (None, Some(Act::Order(0)), "F5", ""));
        assert_eq!((w.act(Keycode::V, Mod::NOMOD), w.label(Act::View), w.act(Keycode::X, Mod::LCTRLMOD), w.act(Keycode::X, Mod::NOMOD)), (Some(Act::View), "I", Some(Act::Exit), None));
    }
    #[test]
    fn alt_turns_arrows_into_strafing() {
        let keys = |l: Layout, d: &[Scancode]| { let d = d.to_vec(); l.held(move |s| d.contains(&s), |_| false) };
        let i = keys(Layout::Original, &[Scancode::Up, Scancode::Right, Scancode::A]);
        assert_eq!((i.aim_rate, i.drive, i.lift), (vec2(1.0, -1.0), vec2(0.0, 1.0), 0.0));
        let i = keys(Layout::Original, &[Scancode::Up, Scancode::Right, Scancode::LAlt, Scancode::Space]);
        assert_eq!((i.aim_rate, i.drive, i.lift, i.fire), (vec2(0.0, 0.0), vec2(1.0, 0.0), 1.0, true));
        let i = keys(Layout::Wasd, &[Scancode::Up, Scancode::A]);
        assert_eq!((i.aim_rate, i.drive), (vec2(0.0, 1.0), vec2(-1.0, 0.0)));
    }
    #[test]
    fn video_modes_keep_the_windows_shape() {
        assert_eq!(modes((2560, 1440)).collect::<Vec<_>>(), [(1920, 1080), (1422, 800), (1280, 720), (1067, 600), (853, 480)]);
        assert_eq!(modes((1280, 800)).collect::<Vec<_>>(), [(1152, 720), (960, 600), (768, 480)]);
    }
    #[test]
    fn old_and_odd_settings_still_load() {
        let o: Options = serde_json::from_str::<Options>(r#"{"music": 250, "difficulty": 9, "layout": "Original", "later": 1}"#).unwrap().tidy();
        assert_eq!((o.music, o.effects, o.difficulty, o.layout, o.detail, o.video), (100, 100, 4, Layout::Original, Detail::High, 0));
        assert_eq!(serde_json::from_str::<Options>(&serde_json::to_string(&o).unwrap()).unwrap(), o);
        assert!((Options::pace(50) - 1.0).abs() < 1e-6 && Options::pace(100) == 4.0);
    }
}
