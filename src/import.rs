//! Sets up the player's copy, for the `import` command and the screens in `setup`.
use crate::{Res, data_dir, options::replace, os, player};
use std::{fs, io, path::{Path, PathBuf}};
use thunder_brigade::assets::{cd, find, inno, source::Source};

/// Without these the game can't start.
const NEEDED: [&str; 4] = ["3dmodels.dat", "sound.dat", "sprites.dat", "wrapper.dat"];

/// Where things go: unpacked copies, and the file that says which copy is in use.
#[derive(Clone)]
pub struct Places { pub data: PathBuf, pub source: PathBuf }
impl Places { pub fn usual() -> Self { Self { data: data_dir(), source: os::settings().join("source") } } }

/// A copy that has been set up. The notes say what was left out.
pub struct Ready { pub place: PathBuf, pub planets: usize, pub missions: usize, pub notes: Vec<String> }

/// Is told what is being done and how far along it is. An error stops it.
pub type Report<'a> = dyn FnMut(&str, f32) -> Res<()> + 'a;

pub fn copy_set() -> bool { Places::usual().source.exists() }

pub fn open_copy() -> Res<Source> {
    let p = fs::read_to_string(Places::usual().source).map_err(|_| format!("No game copy set yet. Run: {} import <installer, CD image or folder>", os::command()))?;
    Source::open(p.trim_end_matches('\n').as_ref()).map(|mut s| { s.own = Some(player("scenarios")); s }).map_err(|e| format!("Can't open your copy at {}: {e}", p.trim()))
}

pub fn missions(s: &Source) -> Vec<String> { s.list().filter(|f| f.0.ends_with(".sce") && !f.0.starts_with("multi")).map(|f| f.0.trim_end_matches(".sce").to_string()).collect() }

/// An error if the copy lacks something that the game can't start without.
pub fn missing(s: &Source) -> Res<()> {
    let gone: Vec<&str> = NEEDED.into_iter().filter(|n| s.later(n).is_err()).collect();
    if gone.is_empty() { Ok(()) } else { Err(format!("Files are missing from the copy at {}: {}", s.root.display(), gone.join(", "))) }
}

/// The `import` command.
pub fn command(p: Option<&String>) -> Res<()> {
    let p = os::full_path(p.ok_or("Give the installer, folder or disc image to import")?).map_err(|e| e.to_string())?;
    let mut shown = (String::new(), 0);
    let r = import(&p, &Places::usual(), &mut |what, f| {
        let n = (what.to_string(), (f * 100.0) as u32);
        if n != shown { eprint!("{}\r{what} {}%", if n.0 != shown.0 && !shown.0.is_empty() { "\n" } else { "" }, n.1); shown = n; }
        Ok(())
    });
    if !shown.0.is_empty() { eprintln!(); }
    let r = r?;
    for n in &r.notes { println!("{n}"); }
    println!("Ready: {} planets, {} missions.", r.planets, r.missions);
    Ok(())
}

/// Sets up a copy. Until the new one is complete, the old one stays as it was.
pub fn import(p: &Path, to: &Places, report: &mut Report) -> Res<Ready> {
    let ends = |p: &Path, e: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    let mut p = p.to_path_buf();
    let sheet = if ends(&p, "cue") { Some(cd::Sheet::open(&p)?) } else { None };
    if let Some(s) = &sheet { p = s.image.clone(); }
    // The game's own program stands for the folder it's in.
    if ends(&p, "exe") && p.parent().is_some_and(find::installed) && !inno::is_ours(&p) { p.pop(); }
    if !inno::is_installer(&p) && !Source::open(&p).is_ok_and(|s| cd::is_original(&s)) {
        let r = check(&p)?;
        choose(&r.place, to)?;
        return Ok(r);
    }
    let (new, done) = (to.data.join("game.part"), to.data.join("game"));
    let r = unpack(&p, sheet.as_ref(), &new, report).and_then(|notes| Ok(Ready { notes, ..check(&new)? }));
    let mut r = match r { Ok(r) => r, Err(e) => { let _ = fs::remove_dir_all(&new); return Err(e); } };
    swap(&new, &done, &to.data.join("game.old")).map_err(|e| e.to_string())?;
    r.place = match r.place.strip_prefix(&new) { Ok(inner) if inner != Path::new("") => done.join(inner), _ => done };
    choose(&r.place, to)?;
    Ok(r)
}

/// What there is in a folder or an image with the game's files, which may be further in.
fn check(p: &Path) -> Res<Ready> {
    let text = |e: io::Error| e.to_string();
    let mut s = Source::open(p).map_err(text)?;
    if let Some(inner) = s.game_folder().filter(|f| f != p) { s = Source::open(&inner).map_err(text)?; }
    let planets = s.list().filter(|f| f.0.ends_with(".lcs")).count();
    if planets == 0 { return Err("No planets found there. Install the game first, then import the installed folder.".into()); }
    missing(&s)?;
    Ok(Ready { planets, missions: missions(&s).len(), place: s.root, notes: vec![] })
}

fn choose(place: &Path, to: &Places) -> Res<()> {
    // Paths can have a space at the end, but not two lines.
    let p = place.to_str().filter(|p| !p.contains('\n')).ok_or("path is not valid UTF-8")?;
    replace(&to.source, format!("{p}\n").as_bytes()).map_err(|e| e.to_string())
}

/// Puts `new` in the place of `done`. If that fails, the old one goes back.
fn swap(new: &Path, done: &Path, old: &Path) -> io::Result<()> {
    // Left by a program that was stopped halfway through this.
    if old.exists() { if done.exists() { fs::remove_dir_all(old)?; } else { fs::rename(old, done)?; } }
    // Virus scanners on Windows can hold on to new files for a moment.
    let go = |from: &Path, to: &Path| {
        let mut tries = 0;
        while let Err(e) = fs::rename(from, to) {
            tries += 1;
            if !cfg!(windows) || tries > 20 { return Err(e); }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Ok(())
    };
    if done.exists() { go(done, old)?; }
    if let Err(e) = go(new, done) { let _ = go(old, done); let _ = fs::remove_dir_all(new); return Err(e); }
    let _ = fs::remove_dir_all(old);
    Ok(())
}

/// Unpacks an installer or CD into a new folder. Says what had to be left out.
fn unpack(from: &Path, sheet: Option<&cd::Sheet>, new: &Path, report: &mut Report) -> Res<Vec<String>> {
    let text = |e: io::Error| e.to_string();
    if new.exists() { fs::remove_dir_all(new).map_err(text)?; }
    fs::create_dir_all(new).map_err(text)?;
    let mut notes = vec![];
    if inno::is_installer(from) { inno::unpack(from, new, |f| report("Unpacking", f))?; return Ok(notes); }
    let s = Source::open(from).map_err(text)?;
    let music = cd::unpack(&s, sheet, new, &mut *report)?.1;
    if music == 0 && sheet.is_none() && cd::other_tracks(from) { notes.push("No music found: it's in the other track files. To have it, import the .cue file.".into()); }
    else if music == 0 { notes.push("No music found: it's in the CD's audio tracks, so it needs a raw image (.bin or .img) of the whole disc.".into()); }
    match cd::films(&s, new, "ffmpeg", report)? {
        cd::Films::NoConverter => notes.push("Films left out: the CD's need converting. To have them, install FFmpeg and import again.".into()),
        cd::Films::Failed => notes.push("Some films were left out: FFmpeg couldn't convert them.".into()),
        _ => {}
    }
    Ok(notes)
}
