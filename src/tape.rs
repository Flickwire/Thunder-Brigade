//! What it takes to play a battle again: how it stood at the start, and then the
//! player's hand in every step. The rest follows, as a battle has no chance in it
//! but its own.
use super::{Command, DT, Event, Order, Outcome, World};
use crate::input::Intent;
use glam::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, PoisonError};

/// What the player does to a battle besides flying in it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Doing {
    Wing(Command), Send(u32, Order), Recall(u32), Sensors, Finish, Skip,
    /// The battle is about to be saved, which it notices; or it couldn't be.
    Save, Unsave,
}

/// Steps between two looks at whether a battle still goes as it was recorded.
const CHECK: u32 = (10.0 / DT) as u32;

/// Something on a tape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry { Step(Intent), Does(Doing), Check(u32) }

/// A recording under way. Only what differs from the step before is written.
#[derive(Default)]
pub struct Tape { last: Intent, steps: u32, data: Track }
/// What is on the tape and hasn't been written to a file yet. It is shared with
/// whoever does that, so that a crash doesn't lose the steps that led to it.
#[derive(Clone, Default)]
pub struct Track(Arc<Mutex<Vec<u8>>>);
impl Track {
    fn put(&self, d: &[u8]) { self.0.lock().unwrap_or_else(PoisonError::into_inner).extend(d); }
    /// What has been recorded since the last call.
    pub fn take(&self) -> Vec<u8> { std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner)) }
}

// Which parts of an intent follow. The last bit stands for the other entries.
const DRIVE: u8 = 1;
const RATE: u8 = 2;
const DELTA: u8 = 4;
const LIFT: u8 = 8;
const HELD: u8 = 16;
const WEAPON: u8 = 32;
const PICK: u8 = 64;
const OTHER: u8 = 128;

fn held(i: &Intent) -> u8 { i.fire as u8 | (i.precise as u8) << 1 | (i.keys as u8) << 2 | (i.next_target as u8) << 3 }

impl Tape {
    fn step(&mut self, i: &Intent) {
        let was = std::mem::replace(&mut self.last, *i);
        // The mask, and at most 34 bytes.
        let (mut d, mut mask) = (Vec::with_capacity(40), 0);
        d.push(0);
        let mut put = |bit: u8, differs: bool, bytes: &[u8]| if differs { mask |= bit; d.extend(bytes); };
        let two = |v: Vec2| { let ([a, b, c, d], [e, f, g, h]) = (v.x.to_le_bytes(), v.y.to_le_bytes()); [a, b, c, d, e, f, g, h] };
        // Compared by their bits: 0 and -0 aren't the same to a battle.
        put(DRIVE, two(i.drive) != two(was.drive), &two(i.drive));
        put(RATE, two(i.aim_rate) != two(was.aim_rate), &two(i.aim_rate));
        put(DELTA, two(i.aim_delta) != two(was.aim_delta), &two(i.aim_delta));
        put(LIFT, i.lift.to_bits() != was.lift.to_bits(), &i.lift.to_le_bytes());
        put(HELD, held(i) != held(&was), &[held(i)]);
        put(WEAPON, i.weapon_step != was.weapon_step, &i.weapon_step.to_le_bytes());
        put(PICK, i.pick != was.pick, &[i.pick.map_or(255, |p| p as u8)]);
        d[0] = mask;
        self.data.put(&d);
        self.steps += 1;
    }
    pub fn track(&self) -> Track { self.data.clone() }
}

/// Reads a tape. One that breaks off, as after a crash, is good up to there.
pub fn entries(d: &[u8]) -> Vec<Entry> {
    let (mut out, mut at, mut now) = (vec![], 0, Intent::default());
    while let Some(e) = next(d, &mut at, &mut now) { out.push(e); }
    out
}
fn next(d: &[u8], at: &mut usize, now: &mut Intent) -> Option<Entry> {
    let mut get = |n: usize| { let b = d.get(*at..at.checked_add(n)?)?; *at += n; Some(b) };
    let mask = get(1)?[0];
    if mask == OTHER { return Some(Entry::Check(u32::from_le_bytes(get(4)?.try_into().ok()?))); }
    if mask & OTHER != 0 { let n = get(1)?[0] as usize; return Some(Entry::Does(serde_json::from_slice(get(n)?).ok()?)); }
    let mut number = || Some(f32::from_le_bytes(get(4)?.try_into().ok()?)).filter(|v| v.is_finite());
    if mask & DRIVE != 0 { now.drive = vec2(number()?, number()?); }
    if mask & RATE != 0 { now.aim_rate = vec2(number()?, number()?); }
    if mask & DELTA != 0 { now.aim_delta = vec2(number()?, number()?); }
    if mask & LIFT != 0 { now.lift = number()?; }
    if mask & HELD != 0 { let b = get(1)?[0]; (now.fire, now.precise, now.keys, now.next_target) = (b & 1 != 0, b & 2 != 0, b & 4 != 0, b & 8 != 0); }
    if mask & WEAPON != 0 { now.weapon_step = i32::from_le_bytes(get(4)?.try_into().ok()?).clamp(-64, 64); }
    if mask & PICK != 0 { now.pick = Some(get(1)?[0] as usize).filter(|&p| p != 255); }
    Some(Entry::Step(*now))
}

impl World {
    /// Starts recording from here on. Gives how the battle stands, to be kept with
    /// the tape.
    pub fn record(&mut self) -> Result<Vec<u8>, String> {
        // Thoughts half finished aren't written down.
        self.settle();
        let start = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        self.tape = Some(Tape::default());
        Ok(start)
    }

    /// Notes a step that is about to be taken, while there is still a battle.
    pub(super) fn tape_step(&mut self, i: &Intent) {
        if self.tape.is_none() || self.outcome != Outcome::Playing { return; }
        let mut t = self.tape.take().unwrap();
        if t.steps.is_multiple_of(CHECK) { let [a, b, c, d] = self.print().to_le_bytes(); t.data.put(&[OTHER, a, b, c, d]); }
        t.step(i);
        self.tape = Some(t);
    }

    /// Does something besides flying.
    pub fn does(&mut self, d: Doing) -> Vec<Event> {
        if let Some(t) = &mut self.tape && let Ok(j) = serde_json::to_vec(&d) && let Ok(n) = u8::try_from(j.len()) { t.data.put(&[vec![OTHER | 1, n], j].concat()); }
        match d {
            Doing::Wing(c) => return vec![self.order_wing(c)],
            Doing::Send(id, o) => { self.orders.insert(id, o); }
            Doing::Recall(id) => self.recall(id),
            Doing::Sensors => self.active_sensors = !self.active_sensors,
            Doing::Finish => return self.finish(),
            Doing::Skip => self.outcome = Outcome::Won,
            Doing::Save => { self.saves += 1; self.settle(); }
            Doing::Unsave => self.saves = self.saves.saturating_sub(1),
        }
        vec![]
    }

    /// A number that two battles share only if they stand the same.
    pub fn print(&self) -> u32 {
        let mut h = 0x811C_9DC5u32;
        let mut add = |v: u32| for b in v.to_le_bytes() { h = (h ^ b as u32).wrapping_mul(0x0100_0193); };
        for v in [self.tick as u32, self.seed, self.units.len() as u32, self.shots.len() as u32] { add(v); }
        for u in &self.units { for v in [u.id, u.pos.x.to_bits(), u.pos.y.to_bits(), u.pos.z.to_bits(), u.yaw.to_bits(), u.energy.to_bits()] { add(v); } }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tape_gives_back_what_was_put_on_it() {
        let mut t = Tape::default();
        let all = [
            Intent::default(), Intent { drive: vec2(0.5, -0.0), fire: true, ..Default::default() }, Intent { drive: vec2(0.5, -0.0), fire: true, ..Default::default() },
            Intent { aim_rate: vec2(-1.0, 0.25), aim_delta: vec2(0.01, 0.02), lift: -1.0, precise: true, keys: true, weapon_step: -2, pick: Some(3), next_target: true, ..Default::default() }, Intent::default(),
        ];
        for i in &all { t.step(i); }
        let d = t.track().take();
        let back: Vec<Intent> = entries(&d).into_iter().map(|e| if let Entry::Step(i) = e { i } else { panic!() }).collect();
        assert_eq!(back, all);
        assert!(back[1].drive.y.is_sign_negative());
        // Steps that are the same take a byte.
        assert_eq!(d[0], 0);
        for n in 0..d.len() { assert!(entries(&d[..n]).len() < all.len()); }
        assert!(t.track().take().is_empty());
    }
    #[test]
    fn nonsense_ends_a_tape() {
        assert!(entries(&[DRIVE, 0, 0, 192, 127, 0, 0, 0, 0]).is_empty());
        assert!(entries(&[OTHER | 1, 9, b'x']).is_empty());
        let all: Vec<u8> = (0..=255).cycle().take(4096).collect();
        for n in 0..256 { entries(&all[n..]); }
    }
}
