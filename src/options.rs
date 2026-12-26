//! The player's settings, kept in the config folder.
use crate::binds::Binds;
use sdl3::keyboard::{Keycode, Mod};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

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
    /// The keys and buttons, where the player has changed them.
    pub binds: Binds,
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
    fn default() -> Self { Options { effects: 100, music: 100, voice: 100, read_aloud: true, layout: Layout::Wasd, binds: Binds::default(), detail: Detail::High, access: Access::default(), video: 0, mouse: 50, stick: 50, dead: 0, invert: false, joystick: true, fullscreen: true, record: false, scenario: "single player scenarios/venetrop domination".into(), difficulty: 2 } }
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
    /// Changing the keys and buttons, and setting them all back, once asked.
    Controls, Reset(bool),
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
