//! What differs between systems: where files are kept and, on Windows, how a
//! program without a console window of its own still talks to a terminal.
use std::{io, path::PathBuf};

#[cfg(not(windows))]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod unix {
    use super::*;
    use std::io::IsTerminal;
    fn base(var: &str, home: &str) -> PathBuf {
        std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(home)).join("thunder-brigade")
    }
    pub fn settings() -> PathBuf { base("XDG_CONFIG_HOME", ".config") }
    pub fn data() -> PathBuf { base("XDG_DATA_HOME", ".local/share") }
    pub fn full_path(p: &str) -> io::Result<PathBuf> { std::fs::canonicalize(p) }
    pub fn terminal() {}
    pub fn dropped(_: &str) -> bool { false }
    pub fn with_console<T>(f: impl FnOnce() -> T) -> T { f() }
    /// How to run this program from a terminal.
    pub fn command() -> String {
        if let Ok(id) = std::env::var("FLATPAK_ID") { return format!("flatpak run {id}"); }
        std::env::current_exe().map_or("thunder-brigade".into(), |p| { let p = p.display().to_string(); if p.contains(' ') { format!("'{p}'") } else { p } })
    }
    /// Reports why the program has to stop: in a window too, if it was started for
    /// the `menu` and not from a terminal.
    pub fn complain(e: &str, menu: bool, _: impl FnOnce() -> bool) {
        eprintln!("{e}");
        if !menu || io::stderr().is_terminal() { return; }
        if let Err(e) = crate::notice::show(e) { eprintln!("{e}"); }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{ffi::c_void, fs::OpenOptions, os::windows::io::IntoRawHandle, path::Path};

    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn AllocConsole() -> i32;
        fn FreeConsole() -> i32;
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetStdHandle(which: u32, to: *mut c_void) -> i32;
        fn GetFileType(h: *mut c_void) -> u32;
    }
    const OUTPUT: u32 = -11i32 as u32;
    const ERRORS: u32 = -12i32 as u32;

    fn base(var: &str, home: &str) -> PathBuf {
        std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join("AppData").join(home)).join("thunder-brigade")
    }
    pub fn settings() -> PathBuf { base("APPDATA", "Roaming") }
    pub fn data() -> PathBuf { base("LOCALAPPDATA", "Local") }

    /// Not `canonicalize`: its `\\?\` paths look odd in messages, and it fails on
    /// some network and virtual drives. A quote is left over when a folder is
    /// given as "C:\Games\", as the last backslash then escapes it.
    pub fn full_path(p: &str) -> io::Result<PathBuf> {
        let p = std::path::absolute(p.trim_end_matches('"'))?;
        std::fs::metadata(&p).map(|_| p)
    }

    // SAFETY, for all below: plain Win32 calls on this process's own handles.
    fn works(which: u32) -> bool { unsafe { GetFileType(GetStdHandle(which)) != 0 } }

    /// Joins or makes a console, for whatever output isn't already redirected.
    fn connect(console: impl FnOnce() -> i32) -> bool {
        let old = [OUTPUT, ERRORS].map(|h| works(h).then(|| unsafe { GetStdHandle(h) }));
        if old.iter().all(Option::is_some) || console() == 0 { return false; }
        for (h, old) in [OUTPUT, ERRORS].into_iter().zip(old) {
            let to = old.or_else(|| Some(OpenOptions::new().read(true).write(true).open("CONOUT$").ok()?.into_raw_handle()));
            unsafe { SetStdHandle(h, to.unwrap_or(std::ptr::null_mut())); }
        }
        true
    }

    /// Uses the terminal we were started from, if there is one.
    pub fn terminal() { connect(|| unsafe { AttachConsole(u32::MAX) }); }

    /// Whether this is a file or folder that was dragged onto the program.
    pub fn dropped(a: &str) -> bool { Path::new(a).is_absolute() && Path::new(a).exists() }

    /// Shows a console while something slow runs, if there's nowhere else to report it.
    pub fn with_console<T>(f: impl FnOnce() -> T) -> T {
        if works(ERRORS) || !connect(|| unsafe { AllocConsole() }) { return f(); }
        let r = f();
        unsafe { FreeConsole(); for h in [OUTPUT, ERRORS] { SetStdHandle(h, std::ptr::null_mut()); } }
        r
    }

    /// How to run this program from a terminal.
    pub fn command() -> String { "thunder-brigade".into() }
    /// Reports why the program has to stop: without a terminal, in a message box.
    pub fn complain(e: &str, _: bool, have_copy: impl FnOnce() -> bool) {
        if works(ERRORS) { eprintln!("{e}"); return; }
        let text = match std::env::args().nth(1).filter(|a| dropped(a)) {
            Some(a) => format!("Unable to open {a}\n\n{e}"),
            None if have_copy() => format!("Unable to open Thunder Brigade\n\n{e}"),
            None => "Please drag your Thunder Brigade installer, CD image or folder onto this program".into(),
        };
        let _ = sdl3::messagebox::show_simple_message_box(sdl3::messagebox::MessageBoxFlag::ERROR, "Thunder Brigade", &text, None);
    }
}
