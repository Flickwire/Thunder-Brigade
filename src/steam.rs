//! Steam Input's own actions, as an option, so that players rebind "Fire" and not
//! a button. Valve's library has its own licence and isn't part of this program:
//! it's used only if someone has put it beside the program. Without it, or without
//! Steam running, controllers work the ordinary way, through SDL.
use glam::{Vec2, vec2};
use sdl3_sys::loadso::{SDL_LoadFunction, SDL_LoadObject, SDL_SharedObject};
use std::{ffi::{CStr, CString, c_char, c_int, c_void}, fs, time::{Duration, Instant}};
use thunder_brigade::input::{PadState, deadzone};

const LIBRARY: &str = if cfg!(windows) { "steam_api64.dll" } else { "libsteam_api.so" };
/// Valve's public test app, until the game has an ID of its own. Setting SteamAppId overrides it.
const APP: &str = "480";
const ACTIONS: &str = include_str!("steam/actions.vdf");
const LAYOUT: &str = include_str!("steam/layout.vdf");

const STICKS: [&CStr; 2] = [c"drive", c"aim"];
const BUTTONS: [&CStr; 15] = [c"fire", c"precise_aim", c"climb", c"descend", c"next_target", c"weapon_previous", c"weapon_next", c"camera", c"pause", c"finish", c"sensors", c"fire_at_will", c"group_fire", c"cover_me", c"cease_fire"];

/// The library's own names for these have no padding, so neither do ours.
#[repr(C, packed)]
struct Stick { _mode: c_int, x: f32, y: f32, active: bool }
#[repr(C, packed)]
struct Button { down: bool, _active: bool }
type Input = *mut c_void;

macro_rules! api { ($($f:ident = $name:literal: ($($a:ty),*) $(-> $r:ty)?;)*) => {
    struct Api { $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
    impl Api {
        /// None if any is missing, as in a library older than 2024.
        fn find(lib: *mut SDL_SharedObject) -> Option<Self> {
            // SAFETY: the types are those in Valve's steam_api_flat.h.
            Some(Self { $($f: unsafe { std::mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn($($a),*) $(-> $r)?>(SDL_LoadFunction(lib, $name.as_ptr())?) },)* })
        }
    }
} }
api! {
    init = c"SteamAPI_InitFlat": (*mut c_char) -> c_int;
    run = c"SteamAPI_RunCallbacks": ();
    shutdown = c"SteamAPI_Shutdown": ();
    input = c"SteamAPI_SteamInput_v006": () -> Input;
    input_init = c"SteamAPI_ISteamInput_Init": (Input, bool) -> bool;
    input_shutdown = c"SteamAPI_ISteamInput_Shutdown": (Input) -> bool;
    manifest = c"SteamAPI_ISteamInput_SetInputActionManifestFilePath": (Input, *const c_char) -> bool;
    pads = c"SteamAPI_ISteamInput_GetConnectedControllers": (Input, *mut u64) -> c_int;
    find_set = c"SteamAPI_ISteamInput_GetActionSetHandle": (Input, *const c_char) -> u64;
    use_set = c"SteamAPI_ISteamInput_ActivateActionSet": (Input, u64, u64);
    find_stick = c"SteamAPI_ISteamInput_GetAnalogActionHandle": (Input, *const c_char) -> u64;
    find_button = c"SteamAPI_ISteamInput_GetDigitalActionHandle": (Input, *const c_char) -> u64;
    stick = c"SteamAPI_ISteamInput_GetAnalogActionData": (Input, u64, u64) -> Stick;
    button = c"SteamAPI_ISteamInput_GetDigitalActionData": (Input, u64, u64) -> Button;
    rumble = c"SteamAPI_ISteamInput_TriggerVibration": (Input, u64, u16, u16);
}

pub struct Steam { api: Api, input: Input, set: u64, sticks: [u64; 2], buttons: [u64; 15], pads: Vec<u64>, still: Option<Instant> }

impl Steam {
    /// Must run before anything starts a thread, as it changes the environment.
    pub fn open() -> Option<Self> {
        let lib = std::env::current_exe().ok()?.with_file_name(LIBRARY);
        if !lib.exists() { return None; }
        Self::start(&lib).map_err(|e| eprintln!("Not using Steam Input's actions: {e}")).ok()
    }

    fn start(lib: &std::path::Path) -> Result<Self, String> {
        let path = |p: &std::path::Path| CString::new(p.to_str().ok_or("path is not valid UTF-8")?).map_err(|e| e.to_string());
        // SAFETY: SDL copes with any file here, and says if it isn't a library.
        let lib = unsafe { SDL_LoadObject(path(lib)?.as_ptr()) };
        if lib.is_null() { return Err(sdl3::get_error().to_string()); }
        let api = Api::find(lib).ok_or(format!("this {LIBRARY} is too old"))?;
        // Steam gives 0 to programs that players add to their library themselves.
        if std::env::var("SteamAppId").map_or(true, |id| id.is_empty() || id == "0") {
            // SAFETY: there's only this thread so far.
            unsafe { std::env::set_var("SteamAppId", APP); std::env::set_var("SteamGameId", APP); }
        }
        let mut why = [0 as c_char; 1024];
        // SAFETY: `why` has the size Valve gives, and is still zero-ended after.
        if unsafe { (api.init)(why.as_mut_ptr()) } != 0 { return Err(unsafe { CStr::from_ptr(why.as_ptr()) }.to_string_lossy().into_owned()); }
        // SAFETY, from here on: `input` stays valid until shutdown, in `drop`.
        let input = unsafe { (api.input)() };
        let s = Self { api, input, set: 0, sticks: [0; 2], buttons: [0; 15], pads: vec![], still: None };
        if input.is_null() || !unsafe { (s.api.input_init)(input, false) } { return Err("this version of Steam doesn't have them".into()); }
        let manifest = write_files(&crate::data_dir().join("steam")).map_err(|e| e.to_string())?;
        if !unsafe { (s.api.manifest)(input, path(&manifest)?.as_ptr()) } { return Err("Steam didn't accept the list of actions".into()); }
        Ok(s)
    }

    /// All of Steam's controllers as one. None while Steam has none for us, or uses
    /// some other layout, so that SDL's view of the controller counts instead.
    pub fn read(&mut self) -> Option<PadState> {
        if self.still.is_some_and(|t| t <= Instant::now()) { self.rumble(0.0, 0.0, 0); }
        let (api, input) = (&self.api, self.input);
        unsafe {
            (api.run)();
            // Steam may only know the names some moments after it starts.
            if self.set == 0 {
                self.set = (api.find_set)(input, c"Battle".as_ptr());
                self.sticks = STICKS.map(|n| (api.find_stick)(input, n.as_ptr()));
                self.buttons = BUTTONS.map(|n| (api.find_button)(input, n.as_ptr()));
                if self.set == 0 { return None; }
            }
            let mut pads = [0; 16];
            let n = (api.pads)(input, pads.as_mut_ptr()).clamp(0, 16) as usize;
            for &p in &pads[..n] { (api.use_set)(input, p, self.set); }
            self.pads = pads[..n].iter().copied().filter(|&p| (api.stick)(input, p, self.sticks[0]).active).collect();
            if self.pads.is_empty() { return None; }
            // Steam has already applied the player's own deadzone.
            let [left, right] = self.sticks.map(|a| deadzone(self.pads.iter().map(|&p| { let s = (api.stick)(input, p, a); vec2(s.x, s.y) }).sum::<Vec2>(), 0.04));
            let [fire, precise, climb, descend, target, prev, next, camera, pause, restart, sensors, dpad @ ..] = self.buttons.map(|a| self.pads.iter().any(|&p| (api.button)(input, p, a).down));
            Some(PadState { left, right, rt: fire as u8 as f32, lt: precise as u8 as f32, climb, descend, target, prev, next, camera, pause, restart, sensors, dpad, ..Default::default() })
        }
    }

    /// Whether a Steam controller shook; it goes on until told to stop.
    pub fn rumble(&mut self, low: f32, high: f32, ms: u32) -> bool {
        for &p in &self.pads { unsafe { (self.api.rumble)(self.input, p, (low * 65535.0) as u16, (high * 65535.0) as u16) } }
        self.still = (ms > 0).then(|| Instant::now() + Duration::from_millis(ms as u64));
        !self.pads.is_empty()
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        self.rumble(0.0, 0.0, 0);
        unsafe { if !self.input.is_null() { (self.api.input_shutdown)(self.input); } (self.api.shutdown)(); }
    }
}

/// Steam reads the actions, and a layout for each kind of controller, from files.
fn write_files(dir: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    fs::create_dir_all(dir)?;
    for (name, text) in layouts() { fs::write(dir.join(name), text)?; }
    fs::write(dir.join("actions.vdf"), ACTIONS).map(|_| dir.join("actions.vdf"))
}

fn layouts() -> impl Iterator<Item = (&'static str, String)> {
    // A layout repeats the actions it's for.
    let actions = &ACTIONS[ACTIONS.find("\t\"actions\"").unwrap()..ACTIONS.rfind('}').unwrap()];
    ACTIONS.split('"').filter(|w| w.ends_with(".vdf")).map(move |f| (f, LAYOUT.replace("\t// (the actions go here)\n", actions).replace("controller_neptune", f.trim_end_matches(".vdf"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Steam says nothing about a name that doesn't match, so check them here.
    #[test]
    fn files_name_the_same_actions() {
        let all: Vec<_> = layouts().collect();
        assert_eq!(all.len(), 9);
        for (name, text) in &all {
            assert!(text.contains(&format!("\"controller_type\" \"{}\"", name.trim_end_matches(".vdf"))));
            assert_eq!(text.matches('{').count(), text.matches('}').count(), "{name}");
            for b in BUTTONS { assert_eq!(text.matches(&format!("game_action Battle {}\"", b.to_str().unwrap())).count(), 1, "{b:?}"); }
            for s in STICKS { assert_eq!(text.matches(&format!("\"Battle\" \"{}\"", s.to_str().unwrap())).count(), 1, "{s:?}"); }
        }
        assert_eq!(ACTIONS.matches('{').count(), ACTIONS.matches('}').count());
        for n in STICKS.iter().chain(&BUTTONS) { let n = n.to_str().unwrap(); assert!(ACTIONS.contains(&format!("\"#{n}\"")) && ACTIONS.contains(&format!("\t\t\t\"{n}\" \"")), "{n}"); }
    }
}
