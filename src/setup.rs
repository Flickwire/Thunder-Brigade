//! Leads the player through setting up their copy, before the game has any art to
//! draw with: what was found in Downloads, the import, and what came of it. By
//! controller, mouse or keyboard, in one window, as in a handheld's gaming mode.
use crate::{Res, import::{self, Places, Ready}, notice::{LETTER, wrap}};
use sdl3::{dialog::{DialogError, DialogFileFilter, show_open_file_dialog}, event::Event, gamepad::{Axis, Button}, keyboard::Keycode, pixels::Color, render::{Canvas, FPoint, FRect}, video::Window};
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}, mpsc::{Receiver, channel}}, thread::JoinHandle, time::{Duration, Instant}};
use thunder_brigade::assets::find::{self, Found, Kind};

/// All that these screens say, apart from errors and notes from the import itself.
mod text {
    pub const TITLE: &str = "Thunder Brigade";
    pub const WELCOME: &str = "To play, you need your own copy of the game.";
    pub const HAVE: &str = "Your copy is set up. Choosing another replaces it.";
    pub const LOST: &str = "Your copy can't be used any more.";
    pub const LOOKING: &str = "Looking in {}...";
    pub const FOUND: &str = "Found in {}. Choose one to set it up:";
    pub const NOTHING: &str = "No copy was found in {}. Put one of these there, then choose Look again:\n- the ZOOM Platform installer (.exe)\n- a CD image (.cue with .bin, .img or .iso)\n- the folder of an installed game";
    pub const DESKTOP: &str = "To copy files there, switch to desktop mode.";
    pub const DOWNLOADS: &str = "Downloads";
    pub const INSTALLER: &str = "ZOOM installer";
    pub const DISC: &str = "Original CD";
    pub const PLAIN: &str = "Original CD, without music";
    pub const FOLDER: &str = "Installed game";
    pub const LOOK: &str = "Look again";
    pub const FILE: &str = "Choose a file";
    pub const PLAY: &str = "Play";
    pub const QUIT: &str = "Quit";
    pub const CANCEL: &str = "Cancel";
    pub const BACK: &str = "Back";
    pub const FILES: &str = "Copies of the game";
    pub const ALL: &str = "All files";
    pub const NO_DIALOG: &str = "Choosing a file doesn't work on this system. Put your copy in {} instead.";
    pub const WORKING: &str = "Setting up your copy";
    pub const STARTING: &str = "Starting";
    pub const CANCELLING: &str = "Cancelling";
    pub const FAILED: &str = "Your copy couldn't be set up.";
    pub const FULL: &str = "There isn't enough free space. About 1 GB is needed.";
    pub const PARTIAL: &str = "The file isn't complete. Please download or copy it again.";
    pub const CRASHED: &str = "Something went wrong while reading it.";
    pub const ONE_FILE: &str = "Only the file you choose can be read. Choose the .bin or .img instead, or put all of the files in {}.";
    pub const READY: &str = "Your copy is ready.";
    pub const KEEP: &str = "It is played from where it is, so keep it there:\n{}";
    pub const PAD: &str = "A: Select    B: Back";
    pub const KEYS: &str = "Enter: Select    Esc: Back";
}

/// The least that a screen holds, in points: a letter is 8 wide.
const LEAST: (f32, f32) = (424.0, 240.0);
const WIDE: usize = 50;
/// How long a new screen ignores presses, which may be meant for the last one.
const CALM: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item { Copy(usize), Look, File, Play, Quit, Cancel, Back }
#[derive(Clone, Copy, Debug, PartialEq)]
enum Press { Next, Previous, Select, Back }

/// An import on its thread.
struct Work { thread: JoinHandle<Res<Ready>>, at: Arc<Mutex<(String, f32)>>, stop: Arc<AtomicBool>, path: PathBuf }

enum Page { Choose, Work(Work), Failed(String), Done(Vec<String>) }

struct Screens {
    page: Page, focus: usize, since: Instant,
    downloads: Option<PathBuf>, to: Places,
    /// Whether there's a copy that works, or what's wrong with it.
    have: bool, trouble: Option<String>,
    found: Vec<Found>, more: Option<Receiver<Found>>, stop: Arc<AtomicBool>,
    /// Whether the player has moved, so that the best copy is no longer chosen for them.
    moved: bool,
    gaming: bool, dialog: bool, no_dialog: bool, wants_file: bool,
    /// Whether the game may start, or the program should end.
    end: Option<bool>, leaving: bool,
}

impl Screens {
    fn new(downloads: Option<PathBuf>, to: Places, have: bool, trouble: Option<String>, gaming: bool) -> Self {
        let mut s = Self { page: Page::Choose, focus: 0, since: Instant::now(), downloads, to, have, trouble, found: vec![], more: None, stop: Arc::default(), moved: false, gaming, dialog: !gaming, no_dialog: false, wants_file: false, end: None, leaving: false };
        s.look();
        s
    }

    fn go(&mut self, page: Page) { (self.page, self.focus, self.moved, self.since) = (page, 0, false, Instant::now()); }

    /// Looks for copies on a thread of its own, however long that takes.
    fn look(&mut self) {
        self.stop.store(true, Relaxed);
        self.stop = Arc::default();
        (self.found, self.focus, self.moved, self.more) = (vec![], 0, false, None);
        let Some(dir) = self.downloads.clone() else { return };
        let ((tell, more), stop) = (channel(), self.stop.clone());
        self.more = Some(more);
        std::thread::spawn(move || find::look(&dir, &stop, |f| { let _ = tell.send(f); }));
    }

    fn set_up(&mut self, path: PathBuf) {
        let (at, stop) = (Arc::new(Mutex::new((text::STARTING.to_string(), 0.0))), Arc::new(AtomicBool::new(false)));
        let (told, halt, to, from) = (at.clone(), stop.clone(), self.to.clone(), path.clone());
        let thread = std::thread::spawn(move || import::import(&from, &to, &mut |what, f| {
            if let Ok(mut a) = told.lock() { *a = (what.into(), f); }
            if halt.load(Relaxed) { Err(text::CANCELLING.into()) } else { Ok(()) }
        }));
        self.go(Page::Work(Work { thread, at, stop, path }));
    }

    fn items(&self) -> Vec<Item> {
        match &self.page {
            Page::Choose => (0..self.found.len()).map(Item::Copy).chain([Item::Look]).chain(self.dialog.then_some(Item::File)).chain(self.have.then_some(Item::Play)).chain([Item::Quit]).collect(),
            Page::Work(_) => vec![Item::Cancel],
            Page::Failed(_) => vec![Item::Back],
            Page::Done(_) => vec![Item::Play],
        }
    }

    fn press(&mut self, p: Press) {
        let items = self.items();
        match p {
            Press::Next | Press::Previous => {
                self.focus = (self.focus + if p == Press::Next { 1 } else { items.len() - 1 }) % items.len();
                self.moved = true;
            }
            Press::Select if self.since.elapsed() >= CALM => self.select(items[self.focus]),
            Press::Back if self.since.elapsed() >= CALM => match &self.page {
                // The first press only goes to Quit, in case there's one too many.
                Page::Choose if items[self.focus] == Item::Quit => self.select(Item::Quit),
                Page::Choose => (self.focus, self.moved) = (items.len() - 1, true),
                Page::Work(_) => self.select(Item::Cancel),
                Page::Failed(_) => self.select(Item::Back),
                Page::Done(_) => {}
            },
            _ => {}
        }
    }

    fn select(&mut self, item: Item) {
        match item {
            Item::Copy(i) => self.set_up(self.found[i].path.clone()),
            Item::Look => self.look(),
            Item::File => self.wants_file = true,
            Item::Play => self.end = Some(true),
            Item::Quit => self.end = Some(false),
            Item::Cancel => if let Page::Work(w) = &self.page { w.stop.store(true, Relaxed); },
            Item::Back => { self.go(Page::Choose); self.look(); }
        }
    }

    /// The window was closed. An import is stopped first, so that it can tidy up.
    fn leave(&mut self) {
        self.leaving = true;
        if let Page::Work(w) = &self.page { w.stop.store(true, Relaxed); } else { self.end = Some(false); }
    }

    /// What the system's dialog had to say.
    fn chosen(&mut self, r: Result<Vec<PathBuf>, DialogError>) {
        match r {
            Ok(p) => if let (Some(p), Page::Choose) = (p.into_iter().next(), &self.page) { self.set_up(p); },
            Err(DialogError::Canceled) => {}
            Err(e) => {
                eprintln!("{e}");
                (self.dialog, self.no_dialog) = (false, true);
                self.focus = self.focus.min(self.items().len() - 1);
            }
        }
    }

    /// Takes in what the threads have done.
    fn update(&mut self) {
        while let Some(more) = &self.more {
            match more.try_recv() {
                Ok(f) => {
                    let at = f.path.clone();
                    f.insert(&mut self.found);
                    // The best is chosen, until the player has moved: then what they were on.
                    let i = self.found.iter().position(|f| f.path == at).unwrap();
                    if self.moved && matches!(self.page, Page::Choose) && i <= self.focus { self.focus += 1; }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => self.more = None,
            }
        }
        if !matches!(&self.page, Page::Work(w) if w.thread.is_finished()) { return; }
        let Page::Work(w) = std::mem::replace(&mut self.page, Page::Choose) else { return };
        match w.thread.join().unwrap_or_else(|_| Err(text::CRASHED.into())) {
            Ok(r) => {
                let mut notes = r.notes;
                if !r.place.starts_with(&self.to.data) { notes.push(text::KEEP.replace("{}", &r.place.display().to_string())); }
                (self.have, self.trouble) = (true, None);
                if self.leaving { self.end = Some(false); } else if notes.is_empty() { self.end = Some(true); } else { self.go(Page::Done(notes)); }
            }
            Err(_) if self.leaving => self.end = Some(false),
            Err(_) if w.stop.load(Relaxed) => self.select(Item::Back),
            Err(e) => {
                let alone = w.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue")) && std::env::var_os("FLATPAK_ID").is_some() && !self.downloads.as_ref().is_some_and(|d| w.path.starts_with(d));
                self.go(Page::Failed(if alone { format!("{}\n\n{}", plain(&e), self.named(text::ONE_FILE)) } else { plain(&e) }));
            }
        }
    }

    /// Puts the name of the Downloads folder in a text, as it differs by language.
    fn named(&self, t: &str) -> String { t.replace("{}", &self.downloads.as_deref().and_then(Path::file_name).map_or(text::DOWNLOADS.into(), |n| n.to_string_lossy())) }

    fn label(&self, i: Item) -> &'static str {
        match i {
            Item::Copy(i) => match self.found[i].kind { Kind::Installer => text::INSTALLER, Kind::Sheet | Kind::Raw => text::DISC, Kind::Plain => text::PLAIN, Kind::Folder => text::FOLDER },
            Item::Look => text::LOOK, Item::File => text::FILE, Item::Play => text::PLAY, Item::Quit => text::QUIT, Item::Cancel => text::CANCEL, Item::Back => text::BACK,
        }
    }

    /// The text above the buttons.
    fn words(&self) -> String {
        match &self.page {
            Page::Choose => {
                let mut t = vec![if self.have { text::HAVE.to_string() } else if let Some(e) = &self.trouble { format!("{}\n{}", text::LOST, short(&plain(e), 2 * WIDE)) } else { text::WELCOME.into() }];
                if self.no_dialog { t.push(self.named(text::NO_DIALOG)); }
                t.push(self.named(if !self.found.is_empty() { text::FOUND } else if self.more.is_some() { text::LOOKING } else { text::NOTHING }));
                if self.gaming && self.found.is_empty() && self.more.is_none() { t.push(text::DESKTOP.into()); }
                t.join("\n\n")
            }
            Page::Work(_) => text::WORKING.into(),
            Page::Failed(e) => format!("{}\n\n{}", text::FAILED, short(e, 8 * WIDE)),
            Page::Done(notes) => format!("{}\n\n{}", text::READY, short(&notes.join("\n\n"), 10 * WIDE)),
        }
    }
}

/// An error without its number, or in better words.
fn plain(e: &str) -> String {
    // What a full disk is called, on Linux and Windows.
    if ["(os error 28)", "(os error 112)"].iter().any(|n| e.contains(n)) { return text::FULL.into(); }
    // What Rust says of a file that ends too early.
    if e.contains("failed to fill whole buffer") { return text::PARTIAL.into(); }
    let e = e.find(" (os error ").map_or(e, |i| &e[..i]);
    // The name of a file keeps its small letter.
    let word = e.split(' ').next().unwrap_or("");
    if word.contains('.') { e.into() } else { e.chars().take(1).flat_map(char::to_uppercase).chain(e.chars().skip(1)).collect() }
}

/// Fits a text, such as a file's name, by leaving out its middle.
fn short(t: &str, most: usize) -> String {
    let c: Vec<char> = t.chars().collect();
    if c.len() <= most { return t.into(); }
    let end = (most - 3) / 2;
    c[..most - 3 - end].iter().chain(&['.'; 3]).chain(&c[c.len() - end..]).collect()
}

/// Whether this is a handheld's gaming mode, which shows one window and no dialogs.
fn gaming() -> bool {
    ["GAMESCOPE_WAYLAND_DISPLAY", "SteamGamepadUI"].iter().any(|v| std::env::var_os(v).is_some()) || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_lowercase().contains("gamescope"))
}

/// The Downloads folder, whatever it's called and wherever it is.
fn downloads() -> Option<PathBuf> {
    // SAFETY: SDL keeps the text. Its wrapper crashes if there isn't any.
    let p = unsafe { sdl3_sys::filesystem::SDL_GetUserFolder(sdl3_sys::filesystem::SDL_FOLDER_DOWNLOADS) };
    if p.is_null() { return Some(std::env::home_dir()?.join("Downloads")); }
    Some(unsafe { std::ffi::CStr::from_ptr(p) }.to_str().ok()?.into())
}

/// Shows the screens. True if there's a copy to play now, false if the player left.
pub fn run(have: bool, trouble: Option<String>, windowed: bool) -> Res<bool> {
    let gaming = gaming();
    show(Screens::new(downloads(), Places::usual(), have, trouble, gaming), gaming && !windowed)
}

fn show(mut s: Screens, fullscreen: bool) -> Res<bool> {
    fn err(e: impl ToString) -> String { e.to_string() }
    // As in the game: Steam's own controller layer stays in charge.
    sdl3::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "0");
    let sdl = sdl3::init().map_err(err)?;
    let (pads, video) = (sdl.gamepad().map_err(err)?, sdl.video().map_err(err)?);
    let mut b = video.window(text::TITLE, 1280, 720);
    b.resizable().high_pixel_density();
    if fullscreen { b.fullscreen(); }
    let (mut canvas, mut events, mut open) = (b.build().map_err(err)?.into_canvas(), sdl.event_pump().map_err(err)?, vec![]);
    let (tell, chosen) = channel();
    // Where the buttons are, whether a controller was used last, and which way its stick is over.
    let (mut spots, mut pad, mut over): (Vec<(usize, FRect)>, bool, bool) = (vec![], false, false);
    loop {
        let events: Vec<Event> = events.poll_iter().collect();
        for e in events {
            let (w, h) = canvas.window().size();
            let out = canvas.output_size().map_err(err)?;
            let on = |x: f32, y: f32| { let (x, y) = (x * out.0 as f32 / w.max(1) as f32, y * out.1 as f32 / h.max(1) as f32); spots.iter().find(|(_, r)| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)).map(|s| s.0) };
            match e {
                Event::Quit { .. } => s.leave(),
                Event::GamepadAdded { which, .. } => { open.extend(pads.open(which)); pad = true; }
                Event::GamepadButtonDown { button, .. } => {
                    pad = true;
                    match button {
                        Button::DPadUp | Button::DPadLeft => s.press(Press::Previous),
                        Button::DPadDown | Button::DPadRight => s.press(Press::Next),
                        Button::South | Button::Start => s.press(Press::Select),
                        Button::East => s.press(Press::Back),
                        _ => {}
                    }
                }
                Event::GamepadAxisMotion { axis: Axis::LeftY, value, .. } => {
                    if value.unsigned_abs() > 20000 && !over { (over, pad) = (true, true); s.press(if value > 0 { Press::Next } else { Press::Previous }); }
                    else if value.unsigned_abs() < 10000 { over = false; }
                }
                Event::KeyDown { keycode: Some(k), repeat, .. } => {
                    pad = false;
                    match k {
                        Keycode::Up | Keycode::Left => s.press(Press::Previous),
                        Keycode::Down | Keycode::Right | Keycode::Tab => s.press(Press::Next),
                        Keycode::Return | Keycode::KpEnter | Keycode::Space if !repeat => s.press(Press::Select),
                        Keycode::Escape if !repeat => s.press(Press::Back),
                        _ => {}
                    }
                }
                Event::MouseMotion { x, y, .. } => if let Some(i) = on(x, y) && i != s.focus { (s.focus, s.moved) = (i, true); },
                Event::MouseButtonDown { x, y, .. } => { pad = false; if let Some(i) = on(x, y) { (s.focus, s.moved) = (i, true); s.press(Press::Select); } }
                _ => {}
            }
            // These are for the buttons as they were.
            s.focus = s.focus.min(s.items().len() - 1);
        }
        if std::mem::take(&mut s.wants_file) {
            let (filters, tell) = ([DialogFileFilter { name: text::FILES, pattern: "exe;cue;bin;img;iso" }, DialogFileFilter { name: text::ALL, pattern: "*" }], tell.clone());
            // SDL can't be given a path that isn't UTF-8.
            let from = s.downloads.as_ref().filter(|d| d.to_str().is_some_and(|d| !d.contains('\0')));
            if let Err(e) = show_open_file_dialog(&filters, from, false, canvas.window(), Box::new(move |r, _| { let _ = tell.send(r); })) { s.chosen(Err(e)); }
        }
        if let Ok(r) = chosen.try_recv() { s.chosen(r); }
        s.update();
        if let Some(end) = s.end { return Ok(end); }
        spots = draw(&mut canvas, &s, pad).map_err(err)?;
        std::thread::sleep(Duration::from_millis(16));
    }
}

/// Draws the screen, and says where its buttons are.
fn draw(canvas: &mut Canvas<Window>, s: &Screens, pad: bool) -> Result<Vec<(usize, FRect)>, sdl3::Error> {
    const BACK: Color = Color::RGB(12, 16, 28);
    const WORDS: Color = Color::RGB(225, 230, 240);
    const FAINT: Color = Color::RGB(150, 160, 180);
    const PLATE: Color = Color::RGB(28, 36, 58);
    const CHOSEN: Color = Color::RGB(44, 78, 138);
    const EDGE: Color = Color::RGB(150, 190, 255);
    let (w, h) = canvas.output_size()?;
    let k = (w as f32 / LEAST.0).min(h as f32 / LEAST.1);
    // Whole sizes look best, if it isn't too small for them.
    let k = if k >= 1.0 { k.floor() } else { k };
    let (wide, tall) = (w as f32 / k, h as f32 / k);
    // From the middle of the screen, but on whole pixels.
    let left = ((wide - WIDE as f32 * LETTER.0) / 2.0 * k).round() / k;
    let (top, bottom) = (((tall - LEAST.1) / 2.0 * k).round() / k + 10.0, ((tall + LEAST.1) / 2.0 * k).round() / k - 8.0);
    canvas.set_scale(1.0, 1.0)?;
    canvas.set_draw_color(BACK);
    canvas.clear();
    let write = |c: &mut Canvas<Window>, t: &str, x: f32, y: f32, size: f32, color: Color| {
        c.set_scale(k * size, k * size)?;
        c.set_draw_color(color);
        // Names of files can have anything in them.
        c.draw_debug_text(&t.replace(char::is_control, "?"), FPoint::new(x / size, y / size))
    };
    let block = |c: &mut Canvas<Window>, r: FRect, color: Color| { c.set_scale(k, k)?; c.set_draw_color(color); c.fill_rect(r) };
    write(canvas, text::TITLE, left, top, 2.0, WORDS)?;
    let mut y = top + 28.0;
    for l in wrap(&s.words(), WIDE) { write(canvas, &l, left, y, 1.0, WORDS)?; y += LETTER.1; }
    y += 4.0;
    write(canvas, if pad { text::PAD } else { text::KEYS }, left, bottom - 8.0, 1.0, FAINT)?;
    if let Page::Work(w) = &s.page {
        let (what, f) = w.at.lock().map(|a| a.clone()).unwrap_or_default();
        let what = if w.stop.load(Relaxed) { text::CANCELLING.into() } else { format!("{what} {}%", (f * 100.0) as u32) };
        write(canvas, &what, left, y + 16.0, 1.0, WORDS)?;
        let bar = FRect::new(left, y + 30.0, WIDE as f32 * LETTER.0, 14.0);
        block(canvas, bar, PLATE)?;
        block(canvas, FRect { w: bar.w * f.clamp(0.0, 1.0), ..bar }, EDGE)?;
    }
    // The copies are in a list, as many as there's room for, and the rest in a row below.
    let (items, row, each) = (s.items(), bottom - 38.0, 28.0);
    let copies = items.iter().filter(|i| matches!(i, Item::Copy(_))).count();
    let room = (((row - 6.0 - y) / each) as usize).max(1);
    let first = if s.focus < copies { s.focus.saturating_sub(room - 1) } else { copies.saturating_sub(room).min(if s.moved { usize::MAX } else { 0 }) };
    let (mut spots, mut x) = (vec![], left);
    for (i, &item) in items.iter().enumerate() {
        let label = s.label(item);
        let r = match item {
            Item::Copy(_) if i < first || i >= first + room => continue,
            Item::Copy(_) => FRect::new(left, y + (i - first) as f32 * each, WIDE as f32 * LETTER.0, each - 3.0),
            _ => { let r = FRect::new(x, row, label.len() as f32 * LETTER.0 + 16.0, 20.0); x += r.w + 6.0; r }
        };
        if i == s.focus { block(canvas, FRect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), EDGE)?; }
        block(canvas, r, if i == s.focus { CHOSEN } else { PLATE })?;
        if let Item::Copy(n) = item {
            write(canvas, label, r.x + 6.0, r.y + 3.0, 1.0, WORDS)?;
            let name = s.found[n].path.file_name().unwrap_or_default().to_string_lossy();
            write(canvas, &short(&name, WIDE - 2), r.x + 6.0, r.y + 14.0, 1.0, if i == s.focus { WORDS } else { FAINT })?;
        } else { write(canvas, label, r.x + 8.0, r.y + 6.0, 1.0, WORDS)?; }
        spots.push((i, FRect::new(r.x * k, r.y * k, r.w * k, r.h * k)));
    }
    // More than fits, above or below.
    canvas.set_scale(1.0, 1.0)?;
    canvas.set_draw_color(FAINT);
    let (x, bar) = ((left + WIDE as f32 * LETTER.0 + 3.0) * k, room as f32 * each * k);
    if copies > room { canvas.fill_rect(FRect::new(x, y * k + bar * first as f32 / copies as f32, 3.0 * k, bar * room as f32 / copies as f32))?; }
    canvas.present();
    Ok(spots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("thunder-brigade-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn game(dir: &Path) {
        fs::create_dir_all(dir.join("Planets")).unwrap();
        for f in ["3dModels.dat", "sound.dat", "sprites.dat", "Wrapper.dat", "Planets/A.lcs", "a.sce"] { fs::write(dir.join(f), b"x").unwrap(); }
    }
    /// An installer of a kind that can't be read, known by its name.
    fn installer(dir: &Path) {
        let p = dir.join("Thunder Brigade.exe");
        fs::write(&p, [&b"MZrDlPtS\xCD\xE6\xD7\x7B\x0B\x2A\x02\0\0\0"[..], &[0; 200]].concat()).unwrap();
        fs::File::options().write(true).open(p).unwrap().set_len(16 << 20).unwrap();
    }
    /// A disc's files, with a cabinet that has one planet and nothing else.
    fn disc(dir: &Path) {
        let mut d = vec![0u8; 304];
        for (o, v) in [(4, 0x0100_0004u32), (12, 20), (32, 60), (48, 1), (60, 1), (80, 100), (84, 20), (100, 110), (110, 4), (114, 4), (138, 300)] { d[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
        d[..4].copy_from_slice(b"ISc(");
        d[180..187].copy_from_slice(b"Planets");
        d[190..195].copy_from_slice(b"a.lcs");
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("data1.cab"), d).unwrap();
    }

    fn screens(d: &Path) -> Screens {
        fs::create_dir_all(d.join("Downloads")).unwrap();
        Screens::new(Some(d.join("Downloads")), places(d), false, None, false)
    }
    fn places(d: &Path) -> Places { Places { data: d.join("data"), source: d.join("config/source") } }
    /// Lets the threads finish, and presses count at once.
    fn settle(s: &mut Screens) {
        while s.more.is_some() || matches!(s.page, Page::Work(_)) { s.update(); std::thread::sleep(Duration::from_millis(1)); }
        s.since -= CALM;
    }

    #[test]
    fn a_found_copy_is_set_up_with_one_press() {
        let d = temp("setup-one");
        game(&d.join("Downloads/My Game"));
        let mut s = screens(&d);
        // The press that started the program does nothing.
        s.press(Press::Select);
        assert!(matches!(s.page, Page::Choose) && s.end.is_none());
        settle(&mut s);
        assert_eq!((s.found.len(), s.items()[s.focus]), (1, Item::Copy(0)));
        s.press(Press::Select);
        settle(&mut s);
        // It is played from where it is, which is said first.
        assert!(matches!(&s.page, Page::Done(n) if n.len() == 1) && s.end.is_none());
        assert_eq!(fs::read_to_string(d.join("config/source")).unwrap(), format!("{}\n", d.join("Downloads").join("My Game").display()));
        s.press(Press::Select);
        assert_eq!(s.end, Some(true));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn failing_or_cancelling_keeps_the_old_copy() {
        let d = temp("setup-fail");
        let old = d.join("data/game");
        game(&old);
        import::import(&old, &places(&d), &mut |_, _| Ok(())).ok().unwrap();
        let kept = || assert!(find::installed(&old) && !d.join("data/game.part").exists() && fs::read_to_string(d.join("config/source")).unwrap() == format!("{}\n", old.display()));
        disc(&d.join("disc"));
        fs::create_dir_all(d.join("Downloads")).unwrap();
        installer(&d.join("Downloads"));
        let mut s = screens(&d);
        settle(&mut s);
        assert_eq!(s.found.len(), 1);
        // One can't be unpacked, and the other can but turns out not to be complete.
        for (p, says) in [("Downloads/Thunder Brigade.exe", "installer version"), ("disc", "sound.dat")] {
            s.set_up(d.join(p));
            settle(&mut s);
            assert!(matches!(&s.page, Page::Failed(e) if e.contains(says)), "{}", s.words());
            kept();
            s.press(Press::Select);
            assert!(matches!(s.page, Page::Choose));
            settle(&mut s);
        }
        // Cancelled as the first file is done.
        let r = import::import(&d.join("disc"), &places(&d), &mut |_, _| Err("stop".into()));
        assert_eq!(r.err().as_deref(), Some("stop"));
        kept();
        s.set_up(d.join("disc"));
        s.since -= CALM;
        s.press(Press::Back);
        settle(&mut s);
        assert!(matches!(s.page, Page::Choose) && s.end.is_none());
        kept();
        // Nor does closing the window halfway.
        s.set_up(d.join("disc"));
        s.leave();
        settle(&mut s);
        assert_eq!(s.end, Some(false));
        kept();
        // A folder that isn't the game changes nothing either.
        fs::create_dir_all(d.join("empty")).unwrap();
        assert!(import::import(&d.join("empty"), &places(&d), &mut |_, _| Ok(())).is_err());
        kept();
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn the_games_own_program_stands_for_its_folder() {
        let d = temp("setup-exe");
        game(&d.join("game"));
        fs::write(d.join("game/TBrigade.exe"), b"MZ").unwrap();
        let r = import::import(&d.join("game/TBrigade.exe"), &places(&d), &mut |_, _| Ok(())).ok().unwrap();
        assert_eq!((r.place, r.planets, r.missions), (d.join("game"), 1, 1));
        // Without all it needs, a copy is refused.
        fs::remove_file(d.join("game/sound.dat")).unwrap();
        assert!(import::import(&d.join("game"), &places(&d), &mut |_, _| Ok(())).err().unwrap().ends_with("sound.dat"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn the_players_choice_stays_as_more_is_found() {
        let d = temp("setup-focus");
        let mut s = screens(&d);
        settle(&mut s);
        assert_eq!(s.items(), [Item::Look, Item::File, Item::Quit]);
        let (tell, more) = channel();
        s.more = Some(more);
        let find = |s: &mut Screens, kind, name: &str| { tell.send(Found { kind, path: name.into(), time: None }).unwrap(); s.update(); };
        find(&mut s, Kind::Plain, "b");
        find(&mut s, Kind::Installer, "a");
        assert_eq!((s.focus, s.found[0].path.to_str()), (0, Some("a")));
        s.press(Press::Next);
        find(&mut s, Kind::Sheet, "c");
        assert_eq!(s.found[s.focus].path.to_str(), Some("b"));
        s.press(Press::Next);
        assert_eq!(s.items()[s.focus], Item::Look);
        find(&mut s, Kind::Folder, "d");
        assert_eq!(s.items()[s.focus], Item::Look);
        // Without a dialog there's no item for it, and Back goes to Quit first.
        s.chosen(Err(DialogError::Canceled));
        assert!(s.items().contains(&Item::File));
        s.chosen(Err(DialogError::SdlError(sdl3::get_error())));
        assert!(!s.items().contains(&Item::File) && s.words().contains("Downloads"));
        s.press(Press::Back);
        assert_eq!((s.items()[s.focus], s.end), (Item::Quit, None));
        s.press(Press::Back);
        assert_eq!(s.end, Some(false));
        fs::remove_dir_all(d).unwrap();
    }
    /// SDL keeps to one thread, and another test has it, so this is a program of its own.
    #[test]
    fn a_controller_goes_all_the_way() {
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "setup::tests::by_controller", "--ignored"]).env("SDL_VIDEO_DRIVER", "dummy").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    }
    #[test]
    #[ignore = "run by the one above"]
    fn by_controller() {
        use sdl3_sys::{gamepad::*, joystick::*};
        let d = temp("setup-pad");
        game(&d.join("Downloads/My Game"));
        installer(&d.join("Downloads"));
        let s = screens(&d);
        let sdl = sdl3::init().unwrap();
        let _pads = sdl.gamepad().unwrap();
        let mut desc = SDL_VirtualJoystickDesc::default();
        (desc.r#type, desc.naxes, desc.nbuttons) = (SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16, SDL_GAMEPAD_AXIS_COUNT.0 as u16, SDL_GAMEPAD_BUTTON_COUNT.0 as u16);
        // SAFETY: SDL is running, and its joystick calls take a lock of their own.
        let id = unsafe { SDL_AttachVirtualJoystick(&desc) };
        let hand = std::thread::spawn(move || {
            let joy = unsafe { SDL_OpenJoystick(id) } as usize;
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            let press = |b: SDL_GamepadButton| for down in [true, false] { unsafe { SDL_SetJoystickVirtualButton(joy as *mut _, b.0, down) }; wait(100); };
            let stick = |v| { unsafe { SDL_SetJoystickVirtualAxis(joy as *mut _, SDL_GAMEPAD_AXIS_LEFTY.0, v) }; wait(100); };
            // The installer comes first, and fails. Back, then the stick goes on to the folder.
            wait(1200);
            press(SDL_GAMEPAD_BUTTON_SOUTH);
            wait(1200);
            press(SDL_GAMEPAD_BUTTON_EAST);
            wait(1200);
            for v in [32767, 0] { stick(v); }
            press(SDL_GAMEPAD_BUTTON_SOUTH);
            wait(1200);
            press(SDL_GAMEPAD_BUTTON_SOUTH);
        });
        assert_eq!(show(s, false), Ok(true));
        hand.join().unwrap();
        assert!(fs::read_to_string(d.join("config/source")).unwrap().ends_with("My Game\n"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn long_names_and_errors_are_shortened() {
        assert_eq!((short("abcdefghij", 10), short("abcdefghijk", 10)), ("abcdefghij".into(), "abcd...ijk".into()));
        assert_eq!((plain("Can't read x: gone (os error 2)"), plain("no")), ("Can't read x: gone".into(), "No".into()));
        assert_eq!((plain("a.bin is missing"), plain("installer is incomplete: failed to fill whole buffer")), ("a.bin is missing".into(), text::PARTIAL.into()));
        assert_eq!(plain("couldn't write a: No space left on device (os error 28)"), text::FULL);
    }
}
