//! Saved games: a pilot's record, a battle, or both, each in a file of its own.
use crate::{menu::Career, options::{replace, set_aside}};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::{BufRead, BufReader}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use thunder_brigade::sim::World;

/// Turns a save's head and battle of one version into the next one's. Added and
/// removed fields need no step: the structs have defaults for what is missing and
/// skip what is unknown. A renamed or retyped field does, or a renamed or removed
/// enum variant.
type Migration = fn(&mut Value, &mut Value);
/// The first turns version 1 into 2, and so on.
const MIGRATIONS: &[Migration] = &[];
const VERSION: u32 = 1 + MIGRATIONS.len() as u32;
/// The most characters a name can have, as in the original.
pub const NAME: usize = 31;

/// What can be told about a save without reading the battle itself.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Head {
    pub version: u32, pub name: String,
    /// When it was made, in seconds since 1970.
    pub date: u64,
    pub pilot: Option<Career>, pub battle: Option<Battle>,
    #[serde(skip)]
    path: PathBuf,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Battle {
    pub mission: String,
    /// Which mission of the campaign it is.
    pub campaign: Option<usize>,
    pub difficulty: usize, pub time: f32,
    /// Fingerprints of the mission file, and of the battle that follows.
    pub scenario: String, pub sum: String,
}
impl Head { pub fn named(name: String) -> Self { Head { name, ..Default::default() } } }
/// A battle on its way back into play.
pub struct Resume { pub battle: Battle, pub world: Box<World> }

fn first_line(p: &Path) -> std::io::Result<Vec<u8>> { let mut l = vec![]; BufReader::new(fs::File::open(p)?).read_until(b'\n', &mut l)?; Ok(l) }
pub fn sum(d: &[u8]) -> String { Sha256::digest(d).iter().take(16).map(|b| format!("{b:02x}")).collect() }

/// A name as part of a file's: letters and figures stay, the rest is spelled out.
pub fn safe(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || " _-".contains(c) { c.to_string() } else { format!("%{:02X}", c as u32) }).collect();
    // Names that differ only in capitals would share a file on some systems.
    let mark = if name.chars().any(|c| c.is_ascii_uppercase()) { format!(" {}", &sum(name.as_bytes())[..6]) } else { String::new() };
    safe + &mark
}
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// A folder of saves. Tests have their own.
pub struct Shelf(PathBuf);

impl Shelf {
    pub fn open() -> Self { Shelf(crate::player("saves")) }

    fn file(&self, name: &str) -> PathBuf { self.0.join(format!("save {}.save", safe(name))) }

    /// All saves that `want` picks, newest first. Damaged ones are always among
    /// them, by the name of their file, and say what's wrong when they are opened.
    pub fn list(&self, want: impl Fn(&Head) -> bool) -> Vec<Head> {
        let mut v: Vec<Head> = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "save")).filter_map(|path| {
            let read = || serde_json::from_slice::<Head>(&first_line(&path).ok()?).ok();
            match read() {
                Some(h) => want(&h).then_some(Head { path, ..h }),
                None => Some(Head { name: path.file_stem()?.to_string_lossy().trim_start_matches("save ").chars().take(NAME).collect(), path, ..Default::default() }),
            }
        }).collect();
        v.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.name.cmp(&b.name)));
        v
    }

    /// A name nobody has used yet, for players without a keyboard.
    pub fn fresh(&self, like: &str) -> String {
        let taken = self.list(|_| true);
        (1..).map(|n| { let end = format!(" {n}"); like.chars().take(NAME - end.len()).collect::<String>() + &end }).find(|n| !taken.iter().any(|t| t.name == *n) && !self.file(n).exists()).unwrap()
    }

    /// Puts a campaign that a new one is about to replace among the saves, under
    /// a name of its own. One with nothing won yet isn't kept.
    pub fn keep(&self, pilot: &Career) -> Result<(), String> {
        if !pilot.begun() { return Ok(()); }
        self.save(&self.fresh(&pilot.title()), Some(pilot.clone()), None)
    }

    /// Saves under a name, over any save that had it. The head is the first line
    /// of the file and the battle the second.
    pub fn save(&self, name: &str, pilot: Option<Career>, battle: Option<(Battle, &World)>) -> Result<(), String> {
        let (battle, body) = match battle {
            Some((mut b, w)) => { let body = serde_json::to_vec(w).map_err(|e| e.to_string())?; b.sum = sum(&body); (Some(b), body) }
            None => (None, vec![]),
        };
        let mut data = serde_json::to_vec(&Head { version: VERSION, name: name.into(), date: now(), pilot, battle, ..Default::default() }).map_err(|e| e.to_string())?;
        data.push(b'\n');
        data.extend(body);
        replace(&self.file(name), &data).map_err(|e| if e.kind() == std::io::ErrorKind::StorageFull { "Disk full".into() } else { eprintln!("{}: {e}", self.file(name).display()); "File write error".to_string() })
    }

    /// Reads a save. `scenario` gives the fingerprint of a mission as it is now.
    pub fn load(save: &Head, scenario: impl Fn(&str) -> Option<String>) -> Result<(Option<Career>, Option<Resume>), String> {
        let data = fs::read(&save.path).map_err(|_| "File read error")?;
        let cut = data.iter().position(|b| *b == b'\n').ok_or("File read error")?;
        let (head, body) = (&data[..cut], &data[cut + 1..]);
        #[derive(Deserialize)]
        struct Version { version: u32 }
        let v: Version = serde_json::from_slice(head).map_err(|_| "File read error")?;
        if v.version > VERSION { return Err("Bad savegame version".into()); }
        let mut raw: Value = serde_json::from_slice(head).map_err(|_| "File read error")?;
        // A pilot's record alone has no battle after the head.
        let mut state: Value = if body.is_empty() { Value::Null } else { serde_json::from_slice(body).unwrap_or_default() };
        for step in MIGRATIONS.iter().skip(v.version.saturating_sub(1) as usize) { step(&mut raw, &mut state); }
        let head = Head::deserialize(raw).map_err(|_| "File read error")?;
        let Some(battle) = head.battle else { return Ok((head.pilot, None)) };
        if sum(body) != battle.sum { return Err("File read error".into()); }
        // Missions can be edited, and a battle only fits the one it began in.
        if scenario(&battle.mission).as_ref() != Some(&battle.scenario) { return Err("Invalid scenario".into()); }
        let world = World::deserialize(state).map_err(|e| { eprintln!("{}: {e}", save.path.display()); "Bad savegame version" })?;
        // With every field optional, check there is still a player to be.
        if world.units.is_empty() { return Err("File read error".into()); }
        Ok((head.pilot, Some(Resume { battle, world: Box::new(world) })))
    }
}

/// One entry in a scenario's list of best results.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rating { pub name: String, pub rating: f32, pub time: f32, scenario: String }

/// The best results in single scenarios. The original keeps them in the scenario
/// files; yours stay as they are.
#[derive(Default, Serialize, Deserialize)]
pub struct Ratings(BTreeMap<String, Vec<Rating>>);

impl Ratings {
    fn file() -> PathBuf { crate::player("ratings.json") }
    pub fn load() -> Self { Self::load_from(&Self::file()) }
    fn read(file: &Path) -> Result<Self, String> {
        match fs::read(file) { Ok(d) => serde_json::from_slice(&d).map_err(|e| e.to_string()), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()), Err(e) => Err(e.to_string()) }
    }
    fn load_from(file: &Path) -> Self { Self::read(file).unwrap_or_else(|e| { eprintln!("{}: {e}", file.display()); Self::default() }) }
    pub fn save(&self) { self.save_to(&Self::file()) }
    fn save_to(&self, file: &Path) {
        // A damaged file is put aside first, and left alone if that fails.
        let aside = if Self::read(file).is_err() { set_aside(file) } else { Ok(()) };
        if let Err(e) = aside.and_then(|_| replace(file, &serde_json::to_vec_pretty(self).unwrap())) { eprintln!("{}: {e}", file.display()); }
    }
    /// Best first. Results from before a scenario was changed don't count.
    pub fn of(&self, mission: &str, scenario: &str) -> Vec<Rating> { self.0.get(mission).into_iter().flatten().filter(|r| r.scenario == scenario).cloned().collect() }
    /// Whether a result is among the best ten.
    pub fn worthy(&self, mission: &str, scenario: &str, rating: f32, time: f32) -> bool { let v = self.of(mission, scenario); v.len() < 10 || v.iter().any(|r| better((rating, time), (r.rating, r.time))) }
    pub fn add(&mut self, mission: &str, scenario: &str, name: &str, rating: f32, time: f32) {
        let mut v = self.of(mission, scenario);
        let at = v.iter().position(|r| better((rating, time), (r.rating, r.time))).unwrap_or(v.len());
        v.insert(at, Rating { name: name.into(), rating, time, scenario: scenario.into() });
        v.truncate(10);
        self.0.insert(mission.into(), v);
    }
}
fn better(a: (f32, f32), b: (f32, f32)) -> bool { a.0 > b.0 || (a.0 == b.0 && a.1 < b.1) }

#[cfg(test)]
mod tests {
    use super::*;
    use thunder_brigade::{assets::scenario::Scenario, input::Intent, sim::Standing, terrain::Terrain};
    fn shelf(n: &str) -> Shelf { let p = std::env::temp_dir().join(format!("thunder-brigade-saves-{n}-{}", std::process::id())); let _ = fs::remove_dir_all(&p); Shelf(p) }
    fn world() -> World {
        let s = Scenario::parse(b"#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n").unwrap();
        let mut w = World::new(Terrain::flat(256), s, 3, Standing::default());
        for _ in 0..200 { w.step(&Intent { fire: true, ..Default::default() }); }
        w
    }
    fn battle(m: &str) -> Battle { Battle { mission: m.into(), difficulty: 3, time: 1.0, scenario: "s".into(), ..Default::default() } }

    fn open(s: &Shelf, n: &str, scenario: &str) -> Result<(Option<Career>, Option<Resume>), String> { Shelf::load(&s.list(|_| true).into_iter().find(|h| h.name == n).unwrap(), |_| Some(scenario.into())) }

    #[test]
    fn slots_keep_pilots_and_battles_apart() {
        let (s, w) = (shelf("slots"), world());
        let pilot = { let mut c = Career::new("Ann"); (c.done, c.ratings) = (4, vec![90.0; 4]); c };
        s.save("one", Some(pilot.clone()), None).unwrap();
        s.save("Two: é/..", Some(pilot), Some((battle("a"), &w))).unwrap();
        s.save("ONE", None, Some((battle("b"), &w))).unwrap();
        s.save("one", Some({ let mut c = Career::new("Bob"); c.done = 5; c }), None).unwrap();
        assert_eq!((s.list(|_| true).len(), s.list(|h| h.pilot.is_some()).len(), s.list(|h| h.battle.as_ref().is_some_and(|b| b.mission == "b")).len()), (3, 2, 1));
        let (p, r) = open(&s, "Two: é/..", "s").unwrap();
        let r = r.unwrap();
        assert_eq!((p.unwrap().done, r.battle.difficulty, r.world.time), (4, 3, w.time));
        assert_eq!(serde_json::to_string(&r.world.units).unwrap(), serde_json::to_string(&w.units).unwrap());
        assert_eq!(open(&s, "one", "-").unwrap().0.unwrap().done, 5);
        assert_eq!(s.fresh("one"), "one 1");
        assert!(fs::read_dir(&s.0).unwrap().flatten().all(|f| f.path().extension().unwrap() == "save"));
        fs::remove_dir_all(&s.0).unwrap();
    }
    #[test]
    fn a_replaced_campaign_is_kept_among_the_saves() {
        let s = shelf("keep");
        s.keep(&Career::new("Ann")).unwrap();
        assert!(s.list(|_| true).is_empty());
        let mut old = Career::new("Ann");
        old.done = 3;
        // A damaged save that has the name it would take is left alone.
        fs::create_dir_all(&s.0).unwrap();
        fs::write(s.file("Rct. Ann 1"), "x").unwrap();
        s.keep(&old).unwrap();
        s.keep(&old).unwrap();
        assert_eq!(fs::read(s.file("Rct. Ann 1")).unwrap(), b"x");
        for n in ["Rct. Ann 2", "Rct. Ann 3"] { assert_eq!(open(&s, n, "s").unwrap().0, Some(old.clone())); }
        // A file where the folder should be can't be written to.
        fs::remove_dir_all(&s.0).unwrap();
        fs::write(&s.0, "").unwrap();
        assert_eq!(s.keep(&old).unwrap_err(), "File write error");
        fs::remove_file(&s.0).unwrap();
    }
    #[test]
    fn bad_files_are_told_apart() {
        let (s, w) = (shelf("bad"), world());
        s.save("x", None, Some((battle("a"), &w))).unwrap();
        assert_eq!(open(&s, "x", "other").err().unwrap(), "Invalid scenario");
        let good = fs::read(s.file("x")).unwrap();
        fs::write(s.file("x"), &good[..good.len() - 9]).unwrap();
        assert_eq!(open(&s, "x", "s").err().unwrap(), "File read error");
        fs::write(s.file("x"), String::from_utf8(good).unwrap().replacen("\"version\":1", "\"version\":99", 1)).unwrap();
        assert_eq!(open(&s, "x", "s").err().unwrap(), "Bad savegame version");
        fs::write(s.file("x"), "").unwrap();
        assert_eq!((open(&s, "x", "s").err().unwrap(), s.list(|h| h.pilot.is_some()).len()), ("File read error".into(), 1));
        fs::remove_dir_all(&s.0).unwrap();
    }
    /// The made-up battle of sim.rs's tests, which the fixture was saved from.
    fn skirmish() -> Scenario {
        Scenario::parse(b"#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB+\nFederation=0\n#Federation 1\n#VehicleGroup Foe1\nCoords=0,12800\nTankType=Jeep\nNumber=1\n#Installation G\nCoords=9000,40000\nType=MTurret\n#VehicleGroup T\nCoords=-20000,50000\nTankType=MTB\nNumber=3\n#Federation 0\n#Installation L\nCoords=0,-60000\nType=ULauncher\n").unwrap()
    }
    /// Loads a save of the skirmish and plays a second of it.
    fn play_on(path: PathBuf) -> World {
        let (_, r) = Shelf::load(&Head { path, ..Default::default() }, |_| Some("s".into())).unwrap();
        let mut w = *r.unwrap().world;
        w.resume(Terrain::flat(256), skirmish());
        for _ in 0..120 { w.step(&Intent { fire: true, ..Default::default() }); }
        w
    }
    /// Writes a save over with its head and battle changed, and a sum to match.
    fn rewrite(p: &Path, change: impl Fn(&mut Value, &mut Value)) {
        let data = fs::read(p).unwrap();
        let mut lines = data.split(|b| *b == b'\n').map(|l| serde_json::from_slice::<Value>(l).unwrap());
        let (mut head, mut body) = (lines.next().unwrap(), lines.next().unwrap());
        change(&mut head, &mut body);
        let body = serde_json::to_vec(&body).unwrap();
        head["battle"]["sum"] = sum(&body).into();
        fs::write(p, [serde_json::to_vec(&head).unwrap(), vec![b'\n'], body].concat()).unwrap();
    }
    #[test]
    fn saves_from_other_versions_of_the_game_load() {
        let (s, mut w) = (shelf("fields"), World::new(Terrain::flat(256), skirmish(), 2, Standing::default()));
        for _ in 0..600 { w.step(&Intent { fire: true, ..Default::default() }); }
        s.save("x", Some(Career::new("Ann")), Some((battle("a"), &w))).unwrap();
        let cut = |v: &mut Value, keys: &[&str]| { let o = v.as_object_mut().unwrap(); for k in keys { assert!(o.remove(*k).is_some(), "{k}"); } o.insert("later".into(), 1.into()); };
        rewrite(&s.file("x"), |head, body| {
            cut(&mut head["pilot"], &["medals", "difficulty"]);
            cut(&mut head["battle"], &["campaign", "time"]);
            cut(body, &["blasts", "rules", "seed", "known", "lights", "fastest"]);
            cut(&mut body["units"][0], &["stealth", "mounts", "hurt_by"]);
            cut(&mut body["units"][0]["guns"][0], &["range"]);
            cut(&mut body["ai"], &["danger"]);
            cut(&mut body["ai"]["groups"][0], &["fights", "bites"]);
        });
        assert!(play_on(s.file("x")).time > w.time + 0.9);
        // A battle with nothing in it is damaged, however well it parses.
        rewrite(&s.file("x"), |_, body| *body = Value::Object(Default::default()));
        assert_eq!(open(&s, "x", "s").err().unwrap(), "File read error");
        fs::remove_dir_all(&s.0).unwrap();
    }
    /// tests/battle.save is a battle as version 1 wrote it. Never regenerate it to
    /// make this pass: add a step to `MIGRATIONS` that turns it into what is read now.
    #[test]
    fn the_first_versions_battle_still_loads() {
        let w = play_on(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/battle.save"));
        assert!(w.units.len() > 4 && w.time > 1.0);
    }
    #[test]
    fn damaged_ratings_are_set_aside() {
        let dir = shelf("ratings").0;
        let file = dir.join("ratings.json");
        // No file yet is no damage.
        Ratings::load_from(&file).save_to(&file);
        assert!(!dir.join("ratings.damaged1").exists());
        fs::write(&file, "half a li").unwrap();
        let mut r = Ratings::load_from(&file);
        r.add("m", "s", "Ann", 1.0, 1.0);
        r.save_to(&file);
        assert_eq!(fs::read(dir.join("ratings.damaged1")).unwrap(), b"half a li");
        assert_eq!(Ratings::load_from(&file).of("m", "s").len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn ratings_rank_by_score_then_time() {
        let mut r = Ratings::default();
        for i in 0..12 { r.add("m", "s", &i.to_string(), (i % 6) as f32, 100.0 - i as f32); }
        let v = r.of("m", "s");
        assert_eq!((v.len(), v[0].name.as_str(), v[1].name.as_str(), v[9].rating), (10, "11", "5", 1.0));
        assert!(r.worthy("m", "s", 9.0, 1.0) && !r.worthy("m", "s", 0.0, 1.0) && r.worthy("m", "changed", 0.0, 1.0));
    }
}
