//! The guided training mission. The lessons are read from the player's own
//! `training.ini`; this carries them out: what each step locks or unlocks, and
//! what the player has to do before the next one opens.
use crate::{input::Intent, sim::{Class, DT, Event, MISSILE, RAIL, World}};
use glam::vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Switch { Controls, Radar, Map, Outside, Firing, FreeAmmo, TanksStill, BunkersOff, Checkpoint, Sensors }
/// What ends an exercise.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Test { Checkpoint, Sensors(bool), MissileToRail, Destroyed, Reversing, Strafing, MapClosed }
#[derive(Clone, Copy, Debug, PartialEq)]
enum Do { Set(Switch, bool), Wait(Test) }

#[derive(Debug, Default)]
pub struct Step { wait: bool, todo: Vec<Do>, text: Vec<String> }

/// How near the checkpoint counts as there, in metres along the ground.
const ARRIVED: f32 = 10240.0 / 64.0;
/// Input weaker than this doesn't count as reversing or strafing.
const FIRM: f32 = 0.2;
/// The original runs in tenths of a second, so its counts are kept in those.
const TENTH: u32 = (0.1 / DT + 0.5) as u32;
const REVERSE: u32 = 31 * TENTH;
const STRAFE: u32 = 41 * TENTH;

/// The original only takes a value as `=0` or `=1`, and names what it can't read.
fn option(o: &str) -> Result<Do, String> {
    let Some((name, on)) = o.strip_suffix("=0").map(|n| (n, false)).or(o.strip_suffix("=1").map(|n| (n, true))) else {
        return Ok(Do::Wait(match o {
            "wait_missile_to_railgun_switch" => Test::MissileToRail,
            "wait_some_enemies_destroyed" => Test::Destroyed,
            "wait_for_reversing" => Test::Reversing,
            "wait_for_strafing" => Test::Strafing,
            "wait_map_to_normal_switch" => Test::MapClosed,
            _ => return Err(format!("sim: training: invalid token \"{o}\"")),
        }));
    };
    let switch = match name {
        "tank_controls" => Switch::Controls, "radar" => Switch::Radar, "map" => Switch::Map, "third_person" => Switch::Outside,
        "weapon_firing" => Switch::Firing, "unlimited_human_ammo" => Switch::FreeAmmo, "cpus_immobile" => Switch::TanksStill,
        "turret_fire_disabled" => Switch::BunkersOff, "checkpoint" => Switch::Checkpoint, "set_human_sensors" => Switch::Sensors,
        "wait_for_sensor_value" => return Ok(Do::Wait(Test::Sensors(on))),
        _ => return Err(format!("sim: training: invalid value token \"{name}\"")),
    };
    Ok(Do::Set(switch, on))
}

/// `#` opens a step, `#!` one that waits for an exercise. Options follow on the
/// same line, and the text on the lines below.
pub fn parse(data: &[u8]) -> Result<Vec<Step>, String> {
    let all: String = data.iter().map(|&b| b as char).collect(); // Latin-1
    let mut steps: Vec<Step> = vec![];
    for line in all.lines() {
        let l = line.split_once("//").map_or(line, |l| l.0);
        // Comments vanish, but a line left empty on purpose stays.
        if l.len() < line.len() && l.trim().is_empty() { continue; }
        if let Some(h) = l.trim_start().strip_prefix('#') {
            let h = h.trim();
            let (wait, list) = h.strip_prefix('!').map_or((false, h), |h| (true, h));
            let todo = list.split(',').map(str::trim).filter(|o| !o.is_empty()).map(option).collect::<Result<_, _>>()?;
            steps.push(Step { wait, todo, text: vec![] });
        } else if let Some(s) = steps.last_mut() { s.text.push(l.into()); }
    }
    if steps.last().is_some_and(|s| s.text.is_empty()) { steps.pop(); }
    if steps.is_empty() { return Err("Invalid training script file training.ini".into()); }
    Ok(steps)
}

pub struct Training {
    steps: Vec<Step>, at: usize,
    /// Tests under way. One left unfinished carries on into later steps.
    tests: Vec<Test>,
    passed: bool,
    /// How long the player has been reversing and strafing, in ticks.
    back: u32, side: u32,
    weapon: Option<usize>,
    /// Whether the map is open; `None` while the game has no map view.
    map: Option<bool>, map_closed: bool,
    /// The last step is done, so the battle is too.
    pub over: bool,
}

impl Training {
    pub fn new(steps: Vec<Step>, w: &mut World) -> Self {
        let mut t = Self { steps, at: 0, tests: vec![], passed: false, back: 0, side: 0, weapon: None, map: None, map_closed: false, over: false };
        // There is nothing to win here, not even by destroying everything.
        w.rules.goals = false;
        t.open(w);
        t
    }

    /// Carries out the current step's options. Whatever they don't mention
    /// stays as it was.
    fn open(&mut self, w: &mut World) {
        let todo = self.steps[self.at].todo.clone();
        if !todo.is_empty() { self.passed = false; }
        for d in todo { match d {
            Do::Set(s, on) => match s {
                Switch::Controls => w.rules.movement = on, Switch::Radar => w.rules.radar = on, Switch::Map => w.rules.map = on,
                Switch::Outside => w.rules.outside = on, Switch::Firing => w.rules.firing = on, Switch::FreeAmmo => w.rules.free_ammo = on,
                Switch::TanksStill => w.rules.enemies_still = on, Switch::BunkersOff => w.rules.turrets_off = on, Switch::Sensors => w.active_sensors = on,
                Switch::Checkpoint => { checkpoint(w, on); if on { self.start(Test::Checkpoint) } else { self.tests.retain(|t| *t != Test::Checkpoint) } }
            },
            Do::Wait(t) => self.start(t),
        } }
    }
    fn start(&mut self, t: Test) {
        match t { Test::Reversing => self.back = 0, Test::Strafing => self.side = 0, Test::MapClosed => self.map_closed = false, _ => {} }
        if !self.tests.contains(&t) { self.tests.push(t); }
    }

    /// Call after each step of the simulation, with the same input.
    pub fn tick(&mut self, w: &mut World, i: &Intent, ev: &mut Vec<Event>) {
        if self.over { return; }
        let p = w.player();
        if w.rules.movement {
            self.back += (i.drive.y < -FIRM) as u32;
            self.side += (i.drive.x.abs().max(i.lift.abs()) > FIRM) as u32;
        }
        let weapon = p.gun().map(|g| g.kind);
        // Going by way of another weapon doesn't count.
        let switched = self.weapon == Some(MISSILE) && weapon == Some(RAIL);
        self.weapon = weapon;
        let near = w.rules.checkpoint.and_then(|id| w.unit(id)).is_none_or(|c| vec2(c.pos.x - p.pos.x, c.pos.z - p.pos.z).length() < ARRIVED);
        let lost = |tank: bool| w.wrecks.iter().any(|u| u.team != p.team && if tank { u.tank() } else { u.class != Class::Vehicle });
        let before = self.tests.len();
        self.tests.retain(|t| !match t {
            Test::Checkpoint => near,
            Test::Sensors(on) => w.active_sensors == *on,
            Test::MissileToRail => switched,
            Test::Destroyed => lost(true) && lost(false),
            Test::Reversing => self.back >= REVERSE,
            Test::Strafing => self.side >= STRAFE,
            Test::MapClosed => self.map_closed,
        });
        if self.tests.len() < before {
            if w.rules.checkpoint.is_some() && !self.tests.contains(&Test::Checkpoint) { checkpoint(w, false); }
            if !self.passed { ev.push(Event::Message("Exercise completed!".into(), "IngameExerciseCompleted.wav".into())); }
            self.passed = true;
        }
        if self.steps[self.at].wait && self.passed { self.next(w, ev); }
    }

    /// The map view calls this every frame, with whether it is open.
    pub fn map(&mut self, open: bool) {
        self.map_closed |= self.map == Some(true) && !open;
        self.map = Some(open);
    }
    /// UNTIL THERE IS A MAP VIEW: an exercise with it can't be done, so the
    /// player may move on from it. Ends by itself once `map` is being called.
    fn needs_missing_map(&self) -> bool { self.map.is_none() && self.tests.contains(&Test::MapClosed) }

    /// The player asks for the next step, which exercises don't allow.
    pub fn enter(&mut self, w: &mut World, ev: &mut Vec<Event>) { if self.takes_enter() { self.next(w, ev); } }
    fn takes_enter(&self) -> bool { !self.steps[self.at].wait || self.needs_missing_map() }

    pub fn next(&mut self, w: &mut World, ev: &mut Vec<Event>) {
        ev.push(Event::Sound("WrapperMenuSelect", w.player().pos));
        if self.at + 1 == self.steps.len() { self.over = true; return; }
        self.at += 1;
        self.open(w);
    }

    /// The paragraphs to show, exactly as the original words them, and which
    /// say what to do now.
    pub fn panel(&self) -> Vec<(&str, bool)> {
        let s = &self.steps[self.at];
        let mut out: Vec<_> = s.text.iter().map(|t| (t.as_str(), false)).collect();
        if s.wait && let Some(l) = out.last_mut() { l.1 = true; }
        if self.takes_enter() { out.push((if self.at + 1 == self.steps.len() { "  Press ENTER to finish" } else { "  Press ENTER to continue" }, true)); }
        out
    }

    /// The player's own controls, where they aren't the ones the lesson names.
    /// Not in the original; the labels are those of its Joystick Options.
    pub fn controls(&self, pad: bool) -> String {
        let test = self.steps[self.at].todo.iter().find_map(|d| match d { Do::Wait(t) => Some(*t), Do::Set(Switch::Checkpoint, true) => Some(Test::Checkpoint), _ => None });
        let (keys, buttons) = match test {
            Some(Test::Checkpoint) => ("Thrust: W", "Thrust: left stick    Turn: right stick"),
            Some(Test::Sensors(_)) => ("", "Toggle sensors: X"),
            Some(Test::MissileToRail) => ("", "Select weapon: LB / RB"),
            Some(Test::Destroyed) => ("Fire: LEFT mouse button", "Fire: RT    Select weapon: LB / RB"),
            Some(Test::Reversing) => ("Reverse thrust: S", "Reverse thrust: left stick back"),
            Some(Test::Strafing) => ("Strafe: A / D, SPACE / CTRL", "Strafe: left stick, A / B"),
            Some(Test::MapClosed) => ("", ""), // the map view's button goes here
            // Only until ESC opens the original's menu.
            None if self.at == 0 => ("Exit: ESC, then ESC again", "Exit: Menu, then B"),
            None => ("", ""),
        };
        let enter = if pad && self.takes_enter() { "ENTER: D-pad right" } else { "" };
        [if pad { buttons } else { keys }, enter].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("    ")
    }
}

/// The original has no name for its checkpoint: it takes the building with the
/// largest heading.
fn checkpoint(w: &mut World, on: bool) {
    let heading = |yaw: f32| (-yaw).rem_euclid(std::f32::consts::TAU);
    let to = w.units.iter().filter(|u| on && u.class != Class::Vehicle).max_by(|a, b| heading(a.yaw).total_cmp(&heading(b.yaw))).map(|u| (u.id, u.pos));
    (w.rules.checkpoint, w.waypoint) = (to.map(|t| t.0), to.map(|t| t.1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assets::scenario::Scenario, sim::{Outcome, Standing}, terrain::Terrain};
    use glam::Vec2;

    /// A tank with rail gun and missiles, two buildings and an enemy truck and tank.
    fn world() -> World {
        let s = "#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n#Federation 0\n#Installation Here\nCoords=0,60000\nDir=300\nType=UTurret\n#Federation 1\n#Installation There\nCoords=-30000,0\nDir=20\nType=MSensor\n#VehicleGroup Foe\nCoords=0,-30000\nTankType=MTB\nNumber=1\n#VehicleGroup Truck\nCoords=30000,-30000\nTankType=Jeep\nNumber=1\n";
        World::new(Terrain::flat(256), Scenario::parse(s.as_bytes()).unwrap(), 2, Standing::default())
    }
    fn start(script: &str) -> (World, Training) { let mut w = world(); let t = Training::new(parse(script.as_bytes()).unwrap(), &mut w); (w, t) }
    fn run(w: &mut World, t: &mut Training, secs: f32, i: Intent) -> Vec<Event> { (0..(secs / DT).round() as usize).flat_map(|_| { let mut ev = w.step(&i); t.tick(w, &i, &mut ev); ev }).collect() }
    fn done(e: &[Event]) -> usize { e.iter().filter(|e| matches!(e, Event::Message(m, v) if m == "Exercise completed!" && v == "IngameExerciseCompleted.wav")).count() }
    fn clicks(e: &[Event]) -> usize { e.iter().filter(|e| matches!(e, Event::Sound("WrapperMenuSelect", _))).count() }
    const REST: Intent = Intent { drive: Vec2::ZERO, aim_rate: Vec2::ZERO, aim_delta: Vec2::ZERO, lift: 0.0, fire: false, precise: false, keys: false, weapon_step: 0, pick: None, next_target: false };

    #[test]
    fn reads_steps_options_and_text() {
        let s = parse(b"lost\r\n// note\r\n# map=0 , radar=1 // why\r\n  One.\r\n//\r\n\r\n  Two. // hm\r\n \t#! checkpoint=1,wait_for_reversing \r\nGo\r\n#\r\n").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].wait, s[0].todo.clone(), s[0].text.clone()), (false, vec![Do::Set(Switch::Map, false), Do::Set(Switch::Radar, true)], vec!["  One.".to_string(), "".into(), "  Two. ".into()]));
        assert_eq!((s[1].wait, s[1].todo.clone(), s[1].text.clone()), (true, vec![Do::Set(Switch::Checkpoint, true), Do::Wait(Test::Reversing)], vec!["Go".to_string()]));
        for (bad, why) in [("#tea", "token \"tea\""), ("#!tea=1", "value token \"tea\""), ("#map=2", "token \"map=2\""), ("#map", "token \"map\"")] { assert_eq!(parse(bad.as_bytes()).unwrap_err(), format!("sim: training: invalid {why}")); }
        for empty in ["no steps", "#map=0\n"] { assert_eq!(parse(empty.as_bytes()).unwrap_err(), "Invalid training script file training.ini"); }
    }

    #[test]
    fn switches_last_until_changed() {
        let (mut w, mut t) = start("#tank_controls=0, map=0, third_person=0, radar=0, weapon_firing=0, unlimited_human_ammo=1, cpus_immobile=1, turret_fire_disabled=1, set_human_sensors=0\na\n#\nb\n#tank_controls=1\nc\n#radar=1, weapon_firing=1, set_human_sensors=1\nd");
        let r = &w.rules;
        assert!(!r.movement && !r.map && !r.outside && !r.radar && !r.firing && r.free_ammo && r.enemies_still && r.turrets_off && !w.active_sensors);
        let busy = Intent { drive: vec2(0.0, 1.0), aim_rate: vec2(1.0, 0.0), fire: true, weapon_step: 1, next_target: true, ..REST };
        let (at, yaw) = (w.player().pos, w.player().yaw);
        let gone = |w: &World| vec2(w.player().pos.x - at.x, w.player().pos.z - at.z).length();
        for _ in 0..2 {
            run(&mut w, &mut t, 1.0, busy);
            assert!(gone(&w) < 0.1 && w.player().yaw == yaw && w.player().slot == 0 && w.shots.is_empty() && w.target.is_none());
            t.enter(&mut w, &mut vec![]);
        }
        run(&mut w, &mut t, 0.5, Intent { weapon_step: 0, ..busy });
        assert!(gone(&w) > 1.0 && w.shots.is_empty() && w.target.is_none());
        t.enter(&mut w, &mut vec![]);
        w.units[0].yaw = std::f32::consts::PI; // towards the tank
        let ev = run(&mut w, &mut t, 0.5, Intent { fire: true, ..REST });
        assert!(ev.contains(&Event::Fired(RAIL)) && w.target.is_some() && w.active_sensors && !w.rules.map);
    }

    #[test]
    fn enter_moves_on_but_not_past_an_exercise() {
        let (mut w, mut t) = start("#\na\n#!wait_for_sensor_value=0\nb\n#\nc");
        let mut ev = vec![];
        t.enter(&mut w, &mut ev);
        assert_eq!((t.at, clicks(&ev)), (1, 1));
        t.enter(&mut w, &mut ev);
        assert_eq!((t.at, done(&run(&mut w, &mut t, 1.0, REST))), (1, 0));
        w.active_sensors = false;
        let e = run(&mut w, &mut t, 1.0, REST);
        assert_eq!((t.at, done(&e), clicks(&e), t.over), (2, 1, 1, false));
        t.enter(&mut w, &mut ev);
        assert!(t.over && w.outcome == Outcome::Playing);
    }

    #[test]
    fn the_checkpoint_is_the_building_with_the_largest_heading() {
        let (mut w, mut t) = start("#!checkpoint=1, radar=0\na\n#\nb");
        let id = w.units.iter().find(|u| u.name == "Here").unwrap().id;
        assert_eq!((w.rules.checkpoint, w.waypoint), (Some(id), Some(w.unit(id).unwrap().pos)));
        w.units[0].pos.z = w.waypoint.unwrap().z + 161.0;
        w.units[0].pos.y = 60.0;
        assert_eq!(done(&run(&mut w, &mut t, DT, REST)), 0);
        w.units[0].pos.z -= 2.0;
        assert_eq!(done(&run(&mut w, &mut t, DT, REST)), 1);
        assert_eq!((t.at, w.rules.checkpoint, w.waypoint), (1, None, None));
    }

    #[test]
    fn the_rail_gun_must_follow_missiles_directly() {
        let (mut w, mut t) = start("#!wait_missile_to_railgun_switch\na\n#\nb");
        let step = |n| Intent { weapon_step: n, ..REST };
        assert_eq!(done(&run(&mut w, &mut t, DT, step(1))), 0); // on missiles
        let mines = crate::sim::Gun { kind: crate::sim::MINE, ..w.player().guns[1] };
        w.units[0].guns.push(mines);
        w.units[0].ammo[2] = 5;
        assert_eq!(done(&run(&mut w, &mut t, DT, step(1))), 0); // on mines
        assert_eq!(done(&run(&mut w, &mut t, DT, step(1))), 0); // back on the rail gun
        assert_eq!(done(&run(&mut w, &mut t, DT, step(1))), 0);
        assert_eq!(done(&run(&mut w, &mut t, DT, Intent { pick: Some(RAIL), ..REST })), 1);
    }

    #[test]
    fn a_tank_and_a_building_must_go_and_winning_is_off() {
        let (mut w, mut t) = start("#wait_some_enemies_destroyed, cpus_immobile=1\na\n#\nb");
        let wreck = |w: &mut World, name: &str| { let u = w.units.iter().position(|u| u.name == name).unwrap(); w.units[u].dead = true; };
        for (name, want) in [("Truck", 0), ("There", 0), ("Foe", 1)] {
            wreck(&mut w, name);
            assert_eq!(done(&run(&mut w, &mut t, 1.0, REST)), want, "{name}");
        }
        // This step doesn't wait, so it stays open; and nothing was won.
        assert!(t.at == 0 && !w.accomplished && w.outcome == Outcome::Playing);
    }

    #[test]
    fn reversing_and_strafing_add_up() {
        let (mut w, mut t) = start("#!wait_for_reversing\na\n#!wait_for_strafing\nb\n#\nc");
        let (back, side, up) = (Intent { drive: vec2(0.0, -0.5), ..REST }, Intent { drive: vec2(0.5, 0.0), ..REST }, Intent { lift: -1.0, ..REST });
        run(&mut w, &mut t, 9.0, Intent { drive: vec2(0.0, -0.15), ..REST });
        run(&mut w, &mut t, 2.0, back);
        run(&mut w, &mut t, 2.0, REST);
        assert_eq!((done(&run(&mut w, &mut t, 1.0, back)), done(&run(&mut w, &mut t, 0.2, back)), t.at), (0, 1, 1));
        run(&mut w, &mut t, 2.0, side);
        run(&mut w, &mut t, 9.0, back);
        assert_eq!((done(&run(&mut w, &mut t, 2.0, up)), done(&run(&mut w, &mut t, 0.2, up)), t.at), (0, 1, 2));
    }

    #[test]
    fn the_map_must_be_opened_and_closed() {
        let script = "#!map=1, wait_map_to_normal_switch\na\n#\nb";
        let (mut w, mut t) = start(script);
        for (open, want) in [(false, 0), (true, 0), (false, 1)] { t.map(open); assert_eq!(done(&run(&mut w, &mut t, 0.1, REST)), want); }
        assert_eq!(t.at, 1);
        // With a map, Enter doesn't skip it; without one it has to.
        let (mut w, mut t) = start(script);
        t.map(false);
        t.enter(&mut w, &mut vec![]);
        assert_eq!((t.at, t.panel().len()), (0, 1));
        let (mut w, mut t) = start(script);
        assert_eq!(t.panel()[1], ("  Press ENTER to continue", true));
        t.enter(&mut w, &mut vec![]);
        assert_eq!(t.at, 1);
    }

    #[test]
    fn the_panel_keeps_the_originals_words_apart_from_ours() {
        let (mut w, mut t) = start("#\n  Hello.\n#!wait_for_reversing\n  Why.\n\n  Now you.\n#\n  Bye.");
        assert_eq!(t.panel(), [("  Hello.", false), ("  Press ENTER to continue", true)]);
        assert_eq!((t.controls(false), t.controls(true)), ("Exit: ESC, then ESC again".into(), "Exit: Menu, then B    ENTER: D-pad right".into()));
        t.enter(&mut w, &mut vec![]);
        assert_eq!(t.panel(), [("  Why.", false), ("", false), ("  Now you.", true)]);
        assert_eq!((t.controls(false), t.controls(true)), ("Reverse thrust: S".into(), "Reverse thrust: left stick back".into()));
        t.next(&mut w, &mut vec![]);
        assert_eq!(t.panel(), [("  Bye.", false), ("  Press ENTER to finish", true)]);
        assert_eq!((t.controls(false), t.controls(true)), ("".into(), "ENTER: D-pad right".into()));
    }
}
