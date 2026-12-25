//! Pictures of the moments between two steps of a battle. Everything that moves is
//! put part of the way from where it was to where it is, drawn, and put back, so
//! the battle itself never knows.
use super::{Class, DT, World};
use glam::{Vec2, Vec3};
use std::{collections::HashMap, f32::consts::{PI, TAU}};

/// Further than anything goes in one step: it has been put there.
const LEAP: f32 = 5.0;

#[derive(Clone, Copy)]
struct Pose { pos: Vec3, yaw: f32, pitch: f32, roll: f32, barrel: Vec2 }

/// Where things were before the last step.
#[derive(Default)]
pub(super) struct Before { time: f32, units: HashMap<u32, Pose>, doors: Vec<f32>, strays: HashMap<u32, Vec3>, strikes: HashMap<u32, Vec3> }

/// How things really stand while they are shown as they were a moment before.
#[must_use = "has to be put back"]
pub struct Real { time: f32, units: Vec<Pose>, doors: Vec<f32>, shots: Vec<(f32, Vec3)>, strikes: Vec<Vec3>, mines: Vec<f32>, blasts: Vec<f32> }

/// Part of the way from one angle to another, the short way round.
fn turn(a: f32, b: f32, t: f32) -> f32 { a + ((b - a + PI).rem_euclid(TAU) - PI) * t }

impl World {
    /// Notes where everything is, before a step.
    pub(super) fn note(&mut self) {
        let mut b = self.before.take().unwrap_or_default();
        b.time = self.time;
        b.units.clear();
        b.units.extend(self.units.iter().filter(|u| u.class != Class::Building).map(|u| (u.id, Pose { pos: u.pos, yaw: u.yaw, pitch: u.pitch, roll: u.roll, barrel: u.barrel })));
        b.doors.clear();
        b.doors.extend(self.doors.iter().map(|d| d.open));
        b.strays.clear();
        b.strays.extend(self.shots.iter().map(|s| (s.number, s.stray)));
        b.strikes.clear();
        b.strikes.extend(self.strikes.iter().map(|s| (s.owner, s.at)));
        self.before = Some(b);
    }

    /// Shows the battle `t` of the way from before the last step, 0, to after it, 1.
    pub fn blend(&mut self, t: f32) -> Real {
        let real = Real {
            time: self.time, units: self.units.iter().map(|u| Pose { pos: u.pos, yaw: u.yaw, pitch: u.pitch, roll: u.roll, barrel: u.barrel }).collect(), doors: self.doors.iter().map(|d| d.open).collect(),
            shots: self.shots.iter().map(|s| (s.age, s.stray)).collect(), strikes: self.strikes.iter().map(|s| s.at).collect(), mines: self.mines.iter().map(|m| m.pos.y).collect(), blasts: self.blasts.iter().map(|b| b.age).collect(),
        };
        // Nothing has moved yet, or it's all as it should be.
        let Some(b) = self.before.as_ref().filter(|_| t < 1.0) else { return real };
        let t = t.max(0.0);
        let ago = DT * (1.0 - t);
        let moved = self.time != b.time;
        self.time = b.time + (self.time - b.time) * t;
        for u in &mut self.units {
            let Some(p) = b.units.get(&u.id).filter(|p| p.pos.distance(u.pos) < LEAP) else { continue };
            u.pos = p.pos.lerp(u.pos, t);
            (u.yaw, u.pitch, u.roll) = (turn(p.yaw, u.yaw, t), turn(p.pitch, u.pitch, t), turn(p.roll, u.roll, t));
            u.barrel = Vec2::new(turn(p.barrel.x, u.barrel.x, t), turn(p.barrel.y, u.barrel.y, t));
        }
        for (d, was) in self.doors.iter_mut().zip(&b.doors) { d.open = was + (d.open - was) * t; }
        // Fire goes on after the battle has ended; nothing else does.
        for f in &mut self.blasts { f.age -= ago; }
        if !moved { return real; }
        for s in &mut self.shots {
            s.age = (s.age - ago).max(0.0);
            if let Some(was) = b.strays.get(&s.number) { s.stray = was.lerp(s.stray, t); }
        }
        for s in &mut self.strikes { if let Some(was) = b.strikes.get(&s.owner) { s.at = was.lerp(s.at, t); } }
        // Falling, or lying where it has landed.
        for m in &mut self.mines { let age = (m.age - ago).max(0.0); m.pos.y = m.pos.y.max(m.fall - 30.7 * age * age); }
        real
    }

    /// Puts everything back after `blend`, exactly.
    pub fn unblend(&mut self, r: Real) {
        self.time = r.time;
        for (u, p) in self.units.iter_mut().zip(r.units) { (u.pos, u.yaw, u.pitch, u.roll, u.barrel) = (p.pos, p.yaw, p.pitch, p.roll, p.barrel); }
        for (d, v) in self.doors.iter_mut().zip(r.doors) { d.open = v; }
        for (s, v) in self.shots.iter_mut().zip(r.shots) { (s.age, s.stray) = v; }
        for (s, v) in self.strikes.iter_mut().zip(r.strikes) { s.at = v; }
        for (m, v) in self.mines.iter_mut().zip(r.mines) { m.pos.y = v; }
        for (b, v) in self.blasts.iter_mut().zip(r.blasts) { b.age = v; }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::*, turn};
    use crate::{assets::scenario::Scenario, terrain::Terrain};

    fn world() -> World {
        let s = "#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=UTB\nFederation=0\n#Federation 1\n#VehicleGroup T\nCoords=0,20000\nTankType=UTB\nNumber=2\n#Installation G\nCoords=9000,20000\nType=MTurret\n";
        World::new(Terrain::flat(256), Scenario::parse(s.as_bytes()).unwrap(), 2, Standing::default())
    }
    /// Drives, turns and fires for a while.
    fn step(w: &mut World) { w.step(&Intent { drive: vec2(0.3, 1.0), aim_rate: vec2(0.05, 0.0), fire: true, ..Default::default() }); }

    #[test]
    fn halfway_is_halfway_and_the_battle_goes_on_as_if_unseen() {
        let (mut seen, mut unseen) = (world(), world());
        for i in 0..1500 {
            let was = (seen.player().pos, seen.player().yaw, seen.time);
            step(&mut seen);
            step(&mut unseen);
            let now = (seen.player().pos, seen.player().yaw, seen.time);
            let real = seen.blend(0.5);
            let p = seen.player();
            assert!(p.pos.distance((was.0 + now.0) / 2.0) < 1e-3 && (p.yaw - turn(was.1, now.1, 0.5)).abs() < 1e-4 && (seen.time - (was.2 + now.2) / 2.0).abs() < 1e-3, "{i}");
            seen.unblend(real);
        }
        assert!(seen.player().pos.length() > 100.0 && seen.fired > 3);
        assert_eq!(serde_json::to_string(&seen.units).unwrap(), serde_json::to_string(&unseen.units).unwrap());
        assert_eq!(serde_json::to_string(&(&seen.shots, &seen.blasts, &seen.mines, seen.time)).unwrap(), serde_json::to_string(&(&unseen.shots, &unseen.blasts, &unseen.mines, unseen.time)).unwrap());
    }
    #[test]
    fn what_is_put_elsewhere_does_not_slide_there() {
        let mut w = world();
        step(&mut w);
        w.units[0].pos.x += 500.0;
        let to = w.units[0].pos;
        let real = w.blend(0.3);
        assert_eq!(w.units[0].pos, to);
        w.unblend(real);
        // Across north, it's the short way.
        assert!((turn(3.1, -3.1, 0.5).abs() - std::f32::consts::PI).abs() < 1e-4);
    }
}
