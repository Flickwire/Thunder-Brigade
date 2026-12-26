//! Recordings of battles: writing them down as they are fought, the list of them,
//! and playing one, seen from any tank or from anywhere.
use crate::{menu::short, options::replace, saves::{NAME, now, safe, sum}};
use glam::{Vec3, vec3};
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::{Path, PathBuf}, sync::mpsc::{RecvTimeoutError, Sender, channel}, thread::JoinHandle, time::Duration};
use thunder_brigade::{assets::{planet::Planet, scenario::Scenario, source::Source}, input::Intent, terrain::Terrain, sim::{DIFFICULTIES, DT, Event, Outcome, World, forward, right, tape::{Entry, entries}}};

const VERSION: u32 = 1;
/// How many recordings that nobody has named are kept.
const KEPT: usize = 10;
/// The most that a part of a file may unpack to.
const MOST: usize = 64 << 20;

/// The first line of a recording's file. After it come the start of the battle and
/// then the tape, in packed parts that each have their length in front.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Head {
    pub version: u32,
    /// The version of the game that made it.
    pub engine: String,
    /// Empty until the player gives it one.
    pub name: String,
    pub mission: String, pub campaign: Option<usize>, pub difficulty: usize,
    /// When it was made, in seconds since 1970.
    pub date: u64,
    /// How long the battle went on, and whether it was won. Not known if the game
    /// was closed in the middle of it.
    pub seconds: f32, pub won: Option<bool>,
    /// A fingerprint of the mission file.
    pub scenario: String,
}
#[derive(Clone, Debug)]
pub struct Item { pub head: Head, path: PathBuf }
impl Item {
    pub fn label(&self) -> String {
        if !self.head.name.is_empty() { return self.head.name.clone(); }
        let name: String = short(&self.head.mission).chars().take(NAME - 6).collect();
        if self.head.seconds > 0.0 { format!("{name} {}", clock(self.head.seconds)) } else { name }
    }
}

pub fn clock(s: f32) -> String { format!("{}:{:02}", s as u32 / 60, s as u32 % 60) }

/// A recording that has been read, ready to play.
pub struct Reel { pub head: Head, start: Vec<u8>, entries: Vec<Entry>, path: PathBuf }
/// The battle as it stood when a recording began.
fn begin(start: &[u8]) -> Result<World, String> {
    let w: World = serde_json::from_slice(start).map_err(|e| e.to_string())?;
    if w.units.is_empty() { return Err("nobody is in it".into()); }
    Ok(w)
}

pub struct Rack(PathBuf);

impl Rack {
    pub fn open() -> Self { Rack(crate::data_dir().join("recordings")) }

    /// All recordings, newest first.
    pub fn list(&self) -> Vec<Item> {
        let mut v: Vec<Item> = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "tape")).filter_map(|path| {
            let mut line = vec![];
            std::io::BufRead::read_until(&mut std::io::BufReader::new(fs::File::open(&path).ok()?), b'\n', &mut line).ok()?;
            Some(Item { head: serde_json::from_slice(&line).ok()?, path })
        }).collect();
        v.sort_by(|a, b| b.head.date.cmp(&a.head.date).then_with(|| b.path.cmp(&a.path)));
        v
    }

    /// Starts recording a battle as it stands.
    pub fn record(&self, w: &mut World, head: Head) -> Result<Recorder, String> {
        let start = w.record()?;
        let track = w.tape.as_ref().map(|t| t.track()).unwrap_or_default();
        for old in self.list().into_iter().filter(|i| i.head.name.is_empty()).skip(KEPT - 1) { let _ = fs::remove_file(old.path); }
        let head = Head { version: VERSION, engine: env!("CARGO_PKG_VERSION").into(), date: now(), ..head };
        let err = |e: std::io::Error| { eprintln!("{}: {e}", self.0.display()); "File write error".to_string() };
        fs::create_dir_all(&self.0).map_err(err)?;
        let path = (0..).map(|n| self.0.join(format!("battle {}-{n:02}.tape", head.date))).find(|p| !p.exists()).unwrap();
        let mut file = fs::File::create(&path).map_err(err)?;
        let first = [serde_json::to_vec(&head).map_err(|e| e.to_string())?, vec![b'\n']].concat();
        let (send, ends) = channel::<(f32, Option<bool>)>();
        let to = path.clone();
        // Packing and writing take longer than a frame has to spare.
        let thread = std::thread::Builder::new().name("recording".into()).spawn(move || {
            let work = || -> std::io::Result<()> {
                file.write_all(&first)?;
                file.write_all(&pack(&start))?;
                loop {
                    // Little is lost if the program is ended without warning.
                    let end = ends.recv_timeout(Duration::from_secs(5));
                    let new = track.take();
                    if !new.is_empty() { file.write_all(&pack(&new))?; file.flush()?; }
                    match end {
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(_) => return Ok(()),
                        Ok((seconds, won)) => {
                            drop(file);
                            let d = fs::read(&to)?;
                            let mut all = serde_json::to_vec(&Head { seconds, won, ..head })?;
                            all.extend(&d[first.len() - 1..]);
                            return replace(&to, &all);
                        }
                    }
                }
            };
            if let Err(e) = work() { eprintln!("{}: {e}", to.display()); }
        }).map_err(err)?;
        Ok(Recorder { send: Some(send), thread: Some(thread), end: (0.0, None), began: w.time })
    }

    pub fn load(item: &Item, scenario: impl Fn(&str) -> Option<String>) -> Result<Reel, String> { read(&item.path, scenario) }

    /// Keeps a recording under a name, over any that had it.
    pub fn keep(&self, reel: &Path, name: &str) -> Result<(), String> {
        let d = fs::read(reel).map_err(|_| "File read error")?;
        let cut = d.iter().position(|b| *b == b'\n').ok_or("File read error")?;
        let head = Head { name: name.into(), ..serde_json::from_slice(&d[..cut]).map_err(|_| "File read error")? };
        let to = self.0.join(format!("named {}.tape", safe(name)));
        let all = [&serde_json::to_vec(&head).map_err(|e| e.to_string())?, &d[cut..]].concat();
        replace(&to, &all).map_err(|e| { eprintln!("{}: {e}", to.display()); "File write error".into() })
    }
}

fn pack(d: &[u8]) -> Vec<u8> { let p = compress_to_vec(d, 6); [&(p.len() as u32).to_le_bytes()[..], &p].concat() }

/// The parts of a file, up to where it breaks off.
fn parts(mut d: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![];
    while let Some((n, rest)) = d.split_at_checked(4) {
        let Some((p, rest)) = rest.split_at_checked(u32::from_le_bytes(n.try_into().unwrap()) as usize) else { break };
        let Ok(p) = decompress_to_vec_with_limit(p, MOST) else { break };
        (d, _) = (rest, out.push(p));
        if out.iter().map(Vec::len).sum::<usize>() > MOST { break; }
    }
    out
}

/// Reads a recording. `scenario` gives the fingerprint of a mission as it is now.
pub fn read(path: &Path, scenario: impl Fn(&str) -> Option<String>) -> Result<Reel, String> {
    let bad = |e: String| { eprintln!("{}: {e}", path.display()); "File read error".to_string() };
    let d = fs::read(path).map_err(|e| bad(e.to_string()))?;
    let cut = d.iter().position(|b| *b == b'\n').ok_or_else(|| bad("not a recording".into()))?;
    let head: Head = serde_json::from_slice(&d[..cut]).map_err(|e| bad(e.to_string()))?;
    if head.version > VERSION { return Err(bad(format!("made with a newer version, {}", head.engine))); }
    if scenario(&head.mission).as_ref() != Some(&head.scenario) { return Err("Invalid scenario".into()); }
    let mut p = parts(&d[cut + 1..]).into_iter();
    let start = p.next().ok_or_else(|| bad("it has no battle".into()))?;
    begin(&start).map_err(bad)?;
    // The parts are cut anywhere, even in the middle of a step.
    Ok(Reel { head, start, entries: entries(&p.flatten().collect::<Vec<u8>>()), path: path.into() })
}

/// Plays a recording without showing it, and says how it went.
pub fn check(src: &Source, path: &Path) -> Result<String, String> {
    let reel = read(path, |m| print(src, m))?;
    let (head, get) = (reel.head.clone(), |p: String| src.read(&p).map_err(|e| e.to_string()));
    let mission = Scenario::parse(&get(format!("{}.sce", head.mission))?)?;
    let planet = Planet::parse(get(format!("planets/{}.lcs", mission.terrain))?)?;
    let (mut t, mut w) = Watch::new(reel)?;
    w.resume(Terrain::from_planet(&planet), mission);
    w.scout();
    while !t.over() && t.lost.is_none() { t.step(&mut w); }
    let end = match w.outcome { Outcome::Playing => "left", Outcome::Won => "won", _ => "lost" };
    if t.lost.is_some() { return Err(format!("{}: plays differently from {}. It was made with {}, and this is {}.", path.display(), clock(w.time), head.engine, env!("CARGO_PKG_VERSION"))); }
    Ok(format!("{}: plays the same. {}, {}, {end} after {}.", path.display(), short(&head.mission), DIFFICULTIES[w.difficulty.min(4)], clock(w.time - t.began)))
}

/// The recording being made. It ends when this goes.
pub struct Recorder { send: Option<Sender<(f32, Option<bool>)>>, thread: Option<JoinHandle<()>>, end: (f32, Option<bool>), began: f32 }
impl Recorder {
    pub fn note(&mut self, w: &World) { self.end = (w.time - self.began, match w.outcome { Outcome::Playing => None, o => Some(o == Outcome::Won) }); }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(s) = self.send.take() { let _ = s.send(self.end); }
        // The lists that come next should have it.
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

/// A camera that goes where it's told.
#[derive(Clone, Copy)]
pub struct Free { pub at: Vec3, pub yaw: f32, pub pitch: f32 }

/// A recording as it is watched.
pub struct Watch {
    start: Vec<u8>, entries: Vec<Entry>, next: usize, pub path: PathBuf,
    /// The player's hand, as it was recorded.
    pub now: Intent,
    /// The tank that is watched, and the free camera, when that's in use.
    pub who: u32, pub free: Option<Free>,
    pub hold: bool,
    /// Twice as fast for every one, or half as fast below 0.
    pace: i32,
    began: f32, total: f32,
    /// Steps since it ended.
    after: u32,
    /// It no longer goes as it did, and whether the player has been told.
    pub lost: Option<bool>,
}
const SLOWEST: i32 = -3;
const FASTEST: i32 = 3;

impl Watch {
    /// The battle still lacks its ground and mission.
    pub fn new(r: Reel) -> Result<(Self, World), String> {
        let (w, entries) = (begin(&r.start)?, r.entries);
        let total = entries.iter().filter(|e| matches!(e, Entry::Step(_))).count() as f32 * DT;
        let me = Watch { start: r.start, entries, next: 0, path: r.path, now: Intent::default(), who: w.units[0].id, free: None, hold: false, pace: 0, began: w.time, total, after: 0, lost: None };
        Ok((me, w))
    }
    pub fn restart(&mut self) -> Result<World, String> {
        let w = begin(&self.start)?;
        (self.next, self.after, self.hold, self.lost, self.now, self.began) = (0, 0, false, None, Intent::default(), w.time);
        if self.free.is_none() && w.unit(self.who).is_none() { self.who = w.units[0].id; }
        Ok(w)
    }
    pub fn speed(&self) -> f32 { 2f32.powi(self.pace) }
    pub fn faster(&mut self, by: i32) { self.pace = (self.pace + by).clamp(SLOWEST, FASTEST); }
    pub fn over(&self) -> bool { self.next >= self.entries.len() && self.after as f32 * DT >= 3.0 }

    /// Goes on by a step.
    pub fn step(&mut self, w: &mut World) -> Vec<Event> {
        let mut ev = vec![];
        while let Some(e) = self.entries.get(self.next).copied() {
            self.next += 1;
            match e {
                Entry::Step(i) => { self.now = i; ev.extend(w.step(&i)); return ev; }
                Entry::Does(d) => ev.extend(w.does(d)),
                Entry::Check(n) => if n != w.print() && self.lost.is_none() { eprintln!("The recording differs from here, {}", clock(w.time)); self.lost = Some(false); },
            }
        }
        // The last explosion burns out.
        self.now = Intent::default();
        if !self.over() { self.after += 1; if w.outcome != Outcome::Playing { ev.extend(w.step(&self.now)); } }
        ev
    }

    /// Whether the player's own tank is watched, from its own seat or behind.
    pub fn own(&self, w: &World) -> bool { self.free.is_none() && self.who == w.units[0].id }

    /// The next tank, or the one before.
    pub fn turn(&mut self, w: &World, by: i32) {
        let tanks: Vec<u32> = w.units.iter().enumerate().filter(|(i, u)| *i == 0 || u.tank()).map(|(_, u)| u.id).collect();
        let at = tanks.iter().position(|t| *t == self.who).unwrap_or(0) as i32;
        // From the free camera it goes back to the tank it came from.
        if self.free.take().is_none() || !tanks.contains(&self.who) { self.who = tanks[(at + by).rem_euclid(tanks.len() as i32) as usize]; }
    }

    /// Moves the free camera, and lets go of a tank that is gone. `eye` is where the
    /// view is from now.
    pub fn fly(&mut self, w: &World, hand: &Intent, dt: f32, eye: Free) {
        if self.free.is_none() && w.unit(self.who).is_none() { self.free = Some(eye); }
        let Some(f) = &mut self.free else { return };
        f.yaw -= hand.aim_rate.x * 1.6 * dt + hand.aim_delta.x;
        f.pitch = (f.pitch + hand.aim_rate.y * 1.2 * dt + hand.aim_delta.y).clamp(-1.5, 1.5);
        let go = forward(f.yaw, f.pitch) * hand.drive.y + right(f.yaw) * hand.drive.x + vec3(0.0, hand.lift, 0.0);
        f.at += go * dt * if hand.fire { 480.0 } else { 120.0 };
        f.at.y = f.at.y.clamp(w.terrain.surface(f.at.x, f.at.z) + 2.0, 4000.0);
    }

    /// What the top of the screen says.
    pub fn line(&self, w: &World) -> String {
        let speed = match self.pace { 0 => String::new(), p if p > 0 => format!("  x{}", 1 << p), p => format!("  x1/{}", 1 << -p) };
        format!("{} / {}{speed}", clock((w.time - self.began).min(self.total)), clock(self.total))
    }
}

/// The fingerprint of a mission in the player's copy.
pub fn print(src: &Source, mission: &str) -> Option<String> { src.read(&format!("{mission}.sce")).ok().map(|d| sum(&d)) }

#[cfg(test)]
mod tests {
    use super::*;
    use thunder_brigade::sim::{Command, Doing, Standing};

    fn world() -> World { World::new(Terrain::flat(256), scenario(), 2, Standing::default()) }
    fn scenario() -> Scenario { Scenario::parse(b"#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n").unwrap() }
    fn rack(n: &str) -> Rack { let p = std::env::temp_dir().join(format!("thunder-brigade-tapes-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&p); Rack(p) }
    fn head() -> Head { Head { mission: "single player scenarios/a b".into(), scenario: "x".into(), ..Default::default() } }
    fn drive(w: &mut World, n: usize) { for k in 0..n { w.step(&Intent { drive: glam::vec2(0.0, 1.0), aim_rate: glam::vec2((k as f32 * 0.01).sin(), 0.0), ..Default::default() }); } }

    #[test]
    fn a_battle_is_written_down_and_plays_again() {
        let r = rack("play");
        let mut w = world();
        let mut rec = r.record(&mut w, head()).unwrap();
        drive(&mut w, 2000);
        w.does(Doing::Wing(Command::CoverMe));
        drive(&mut w, 500);
        rec.note(&w);
        // It can be read while it's being made, as far as it has got.
        assert_eq!(r.list().len(), 1);
        drop(rec);
        let i = r.list().remove(0);
        assert_eq!(i.label(), "A B 0:20");
        assert!(Rack::load(&i, |_| Some("y".into())).is_err());
        let reel = Rack::load(&i, |_| Some("x".into())).unwrap();
        let (mut t, mut again) = Watch::new(reel).unwrap();
        again.resume(Terrain::flat(256), scenario());
        assert_eq!(t.line(&again), "0:00 / 0:20");
        while !t.over() { t.step(&mut again); }
        assert_eq!((again.print(), t.lost), (w.print(), None));
        // Given a name, it's kept beside the first.
        r.keep(&t.path, "Best / one").unwrap();
        assert!(r.list().iter().any(|i| i.label() == "Best / one"));
        fs::remove_dir_all(&r.0).unwrap();
    }
    #[test]
    fn a_recording_that_breaks_off_is_good_up_to_there() {
        let r = rack("cut");
        let mut w = world();
        let rec = r.record(&mut w, head()).unwrap();
        drive(&mut w, 1000);
        drop(rec);
        let p = r.list().remove(0).path;
        let d = fs::read(&p).unwrap();
        for n in 0..d.len() { fs::write(&p, &d[..n]).unwrap(); if let Ok(r) = read(&p, |_| Some("x".into())) { assert!(r.entries.len() <= 1001); } }
        fs::remove_dir_all(&r.0).unwrap();
    }
    #[test]
    fn only_the_last_few_are_kept_but_for_named_ones() {
        let r = rack("few");
        for n in 0..KEPT + 3 {
            let mut w = world();
            let rec = r.record(&mut w, head()).unwrap();
            drop(rec);
            if n == 0 { r.keep(&r.list()[0].path, "first").unwrap(); }
        }
        assert_eq!(r.list().len(), KEPT + 1);
        assert!(r.list().iter().any(|i| i.head.name == "first"));
        fs::remove_dir_all(&r.0).unwrap();
    }
}
