//! What there is to fight with: tanks, trucks, their weapons and the buildings,
//! with the original's numbers.
use serde::{Deserialize, Serialize};

pub struct Weapon {
    pub name: &'static str, pub label: &'static str, pub sound: &'static str,
    /// What the pilot is told when one breaks.
    pub lost: &'static str,
}

pub const ROCKETS: usize = 0;
pub const RAIL: usize = 1;
pub const MISSILE: usize = 2;
pub const PLASMA: usize = 3;
pub const DESIGNATOR: usize = 4;
pub const MINE: usize = 5;

pub const WEAPONS: [Weapon; 6] = [
    Weapon { name: "Hyper-Velocity Rockets", label: "hv rockets", sound: "WeapHVR", lost: "Rockets" },
    Weapon { name: "Rail Gun", label: "rail gun", sound: "WeapRail1", lost: "Rail gun" },
    Weapon { name: "Missiles", label: "missiles", sound: "WeapSmartM8", lost: "Missiles" },
    Weapon { name: "Plasma Cannon", label: "plasma", sound: "WeapPlasma2", lost: "Plasma cannon" },
    Weapon { name: "Laser Designator", label: "desig", sound: "WeapLaserSet", lost: "Laser designator" },
    Weapon { name: "Mines", label: "mines", sound: "WeapMineC", lost: "Mines" },
];

/// A weapon as fitted to one tank.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gun {
    pub kind: usize, pub damage: f32,
    /// Rounds carried; 0 means it runs on energy, or on nothing.
    pub rounds: u32,
    /// Barrels in working order. None left means the weapon is gone.
    pub barrels: u32,
    /// Seconds between shots, and energy for each barrel.
    pub reload: f32, pub energy: f32,
    /// Flight: top speed, the distance it takes to reach it, the tightest turn, and
    /// how far it goes.
    pub top: f32, pub run: f32, pub turn: f32, pub range: f32,
}

/// Shots give up after this far.
const FAR: f32 = 1600.0;
impl Default for Gun { fn default() -> Self { NONE } }
const NONE: Gun = Gun { kind: 0, damage: 0.0, rounds: 0, barrels: 1, reload: 1.7, energy: 0.0, top: 0.0, run: 0.0, turn: 0.0, range: FAR };
const fn hvr(damage: f32, rounds: u32) -> Gun { Gun { kind: ROCKETS, damage, rounds, reload: 0.2, top: 960.0, run: 640.0, ..NONE } }
const fn rail(barrels: u32, damage: f32, top: f32, energy: f32, reload: f32) -> Gun { Gun { kind: RAIL, damage, barrels, reload, energy, top, ..NONE } }
/// Light missiles are quick and nimble; heavy ones aren't.
const fn light(damage: f32, top: f32, rounds: u32) -> Gun { Gun { kind: MISSILE, damage, rounds, top, run: 208.0, turn: 224.0, ..NONE } }
const fn heavy(damage: f32, rounds: u32) -> Gun { Gun { kind: MISSILE, damage, rounds, top: 320.0, run: 320.0, turn: 320.0, ..NONE } }
const fn plasma(damage: f32, top: f32, range: f32, energy: f32) -> Gun { Gun { kind: PLASMA, damage, energy, top, range, ..NONE } }
const fn mines(damage: f32, rounds: u32) -> Gun { Gun { kind: MINE, damage, rounds, reload: 0.8, ..NONE } }
const fn laser() -> Gun { Gun { kind: DESIGNATOR, damage: 1e6, ..NONE } }
/// Every weapons bunker has the same gun, whoever built it.
pub const BUNKER: Gun = Gun { reload: 2.9, energy: 0.0, ..rail(1, 13.0, 960.0, 0.0, 3.0) };

impl Gun {
    /// How far a shot has gone after a time. It starts slower than it ends, but
    /// never slower than the fastest tank about.
    pub fn travelled(&self, t: f32, fastest: f32) -> f32 {
        if self.run == 0.0 { return self.top * t; }
        let from = (self.top / 4.0).max(fastest).min(self.top);
        let gain = (self.top * self.top - from * from) / (2.0 * self.run);
        let until = if gain > 0.0 { (self.top - from) / gain } else { 0.0 };
        if t < until { from * t + gain * t * t / 2.0 } else { from * until + gain * until * until / 2.0 + self.top * (t - until) }
    }
    /// The time it takes to go a distance.
    pub fn time(&self, d: f32, fastest: f32) -> f32 {
        if self.run == 0.0 { return d / self.top; }
        let from = (self.top / 4.0).max(fastest).min(self.top);
        let gain = (self.top * self.top - from * from) / (2.0 * self.run);
        if gain <= 0.0 { return d / self.top; }
        if d < self.run { ((from * from + 2.0 * gain * d).sqrt() - from) / gain } else { (self.top - from) / gain + (d - self.run) / self.top }
    }
}

pub struct Spec {
    /// Metres a second.
    pub speed: f32,
    /// Armour in each plate, and the energy to renew one: 0 if it can't be.
    pub plate: f32, pub renew: f32,
    pub plants: u8, pub engines: u8, pub sensors: u8,
    pub battery: f32,
    /// Energy gained each second.
    pub net: f32,
    /// How many times closer sensors must be to find it, for stealth tanks.
    pub stealth: f32,
    /// How far its own sensors reach, in units of 1600 metres.
    pub sight: f32,
    pub guns: Vec<Gun>,
}

pub fn spec(kind: &str) -> Option<Spec> {
    let us = |barrels| rail(barrels, 16.0, 1120.0, 10.0, 0.3);
    let halon = |barrels| rail(barrels, 26.0, 1440.0, 9.0, 0.4);
    let earth = |barrels| rail(barrels, 23.0, 1440.0, 15.0, 0.5);
    let (speed, plate, renew, plants, engines, battery, net, stealth, guns) = match kind {
        "TTS" => (621., 20., 100., 1, 1, 100., 3.0, 2.6, vec![hvr(6., 50), light(25., 640., 10), laser(), mines(20., 10)]),
        "TTS+" => (425., 20., 100., 1, 1, 200., 23.0, 2.6, vec![hvr(6., 100), heavy(50., 30)]),
        "TTB1" => (364., 46., 140., 1, 1, 100., 10.0, 1., vec![rail(1, 13., 960., 12., 0.3), light(25., 640., 20), laser(), mines(20., 20)]),
        "TTB2" => (459., 46., 140., 1, 1, 200., 15.0, 1., vec![rail(1, 13., 960., 12., 0.3), heavy(50., 40)]),
        "TTH" => (352., 46., 140., 1, 1, 200., 15.0, 1., vec![earth(2), heavy(50., 60)]),
        "TTH+" => (330., 66., 300., 1, 1, 400., 25.0, 1., vec![earth(2), heavy(50., 60)]),
        "TTD" => (218., 46., 140., 1, 1, 400., 25.0, 1., vec![heavy(50., 30), plasma(400., 240., 240., 240.)]),
        "MTS" => (425., 26., 0., 1, 1, 120., 4.0, 2.0, vec![hvr(6., 200), light(25., 480., 20), laser(), mines(30., 30)]),
        "MTB" => (425., 53., 0., 1, 1, 120., 6.0, 1., vec![halon(1), light(25., 480., 50), laser(), mines(30., 60)]),
        "MTH1" => (347., 53., 0., 1, 1, 120., 6.0, 1., vec![halon(2), heavy(80., 20), laser(), mines(30., 60)]),
        "MTH1+" => (341., 33., 160., 2, 2, 240., 18.0, 1., vec![halon(2), heavy(80., 30)]),
        "MTH2" => (392., 33., 160., 2, 2, 240., 12.0, 1., vec![hvr(6., 300), heavy(80., 20), plasma(160., 320., 400., 60.), mines(30., 60)]),
        "MTD" => (235., 53., 0., 3, 2, 360., 37.0, 1., vec![hvr(6., 300), heavy(80., 100), plasma(500., 240., 240., 300.), mines(30., 60)]),
        "UTS1" => (498., 13., 70., 1, 1, 135., 7.0, 2.3, vec![hvr(10., 150), light(35., 480., 20), laser(), mines(20., 30)]),
        "UTS1+" => (431., 13., 70., 1, 1, 135., 7.0, 2.3, vec![hvr(10., 300), heavy(60., 20), laser(), mines(50., 5)]),
        "UTS2" => (476., 13., 70., 1, 1, 135., 7.0, 2.3, vec![us(1), light(35., 480., 30), laser(), mines(20., 10)]),
        "UTB" => (431., 33., 90., 1, 1, 135., 6.5, 1., vec![us(1), heavy(60., 30)]),
        "UTB+" => (369., 33., 90., 1, 1, 135., 9.0, 1., vec![us(1), light(35., 480., 40), laser(), mines(20., 30)]),
        "UTH" => (291., 53., 200., 2, 1, 270., 26.5, 1., vec![us(2), heavy(60., 30), mines(50., 30)]),
        "UTD" => (179., 33., 90., 3, 1, 405., 46.5, 1., vec![hvr(10., 200), plasma(300., 240., 240., 350.)]),
        // Civilian vehicles.
        "Coupe" => (448., 5., 0., 1, 1, 100., 0., 1., vec![]),
        "Cruiser" => (168., 5., 0., 1, 1, 100., 0., 1., vec![]),
        "Freighter" => (196., 5., 0., 1, 1, 100., 0., 1., vec![]),
        "Jeep" => (280., 5., 0., 1, 1, 100., 0., 1., vec![]),
        "Transport" => (224., 5., 0., 1, 1, 100., 0., 1., vec![]),
        "Truck" => (212., 5., 0., 1, 1, 100., 0., 1., vec![]),
        _ => return None,
    };
    let sight = match kind { "TTS+" => 1.8, "UTS1" | "UTS1+" | "UTS2" => 1.5, _ if guns.is_empty() => 0.39, k if k.starts_with('M') => 1.2, k if k.starts_with('U') => 0.9, _ => 1.0 } / 1.3;
    // The original counts in units for each tenth of a second.
    Some(Spec { speed: speed * 10.0 / 64.0, plate, renew, plants, engines, sensors: if matches!(kind, "TTS+" | "UTS2") { 2 } else { 1 }, battery, net, stealth, sight, guns })
}

/// One of the models that make up a building: where it stands in game units, x to
/// the right and y ahead, its turn clockwise in degrees, and its doors.
#[derive(Clone, Copy, Debug)]
pub struct Section { pub model: &'static str, pub wreck: &'static str, pub x: f32, pub y: f32, pub turn: f32, pub doors: u8 }

/// A building's sections, how much damage it takes in all, and how much of it the
/// loss of one section counts for. It falls once that adds up.
pub fn building(kind: &str) -> (Vec<Section>, f32, f32) {
    macro_rules! set { ($points:expr, $share:expr, $(($m:literal, $x:expr, $y:expr, $t:expr, $d:expr)),*) => { (vec![$(Section { model: $m, wreck: concat!($m, "-Wreck"), x: $x as f32, y: $y as f32, turn: $t as f32, doors: $d }),*], $points as f32, $share as f32) } }
    match kind {
        "UDepot" => set!(1200, 0, ("UDepot-3", 0, 1200, 0, 0), ("UDepot-1", -2850, 1800, 0, 1), ("UDepot-2", 2850, 1800, 0, 1), ("UDepot-4", 0, -2250, 0, 0)),
        "MDepot" => set!(1200, 0, ("MDepot", 0, 2250, 180, 1), ("MDepot", 0, -2250, 0, 1), ("MDepot", -6000, 2250, 180, 1), ("MDepot", -6000, -2250, 0, 1), ("MDepot", 6000, 2250, 180, 1), ("MDepot", 6000, -2250, 0, 1)),
        "TDepot" => set!(1200, 0, ("TDepot-1", 0, -1500, 0, 3), ("TDepot-2", 0, 1500, 0, 3), ("TDepot-3", -2700, 0, 0, 0), ("TDepot-4", 2700, 0, 0, 0)),
        "USpaceship" => set!(800, 0.444, ("USpaceship-1", -1500, 2250, 0, 2), ("USpaceship-2", -1500, 0, 0, 1), ("USpaceship-3", 1500, 2250, 0, 2), ("USpaceship-4", 1500, 0, 0, 1)),
        "MSpaceship" => set!(800, 0.375, ("MSpaceship-1", -1820, 0, 0, 3), ("MSpaceship-2", 1820, 0, 0, 3), ("MSpaceship-3", 0, -7540, 0, 0), ("MSpaceship-4", 0, 6500, 0, 0), ("MSpaceship-5", 0, 0, 0, 0)),
        "TSpaceship" => set!(800, 0.4, ("TSpaceship-1", 1050, 0, 0, 3), ("TSpaceship-2", -1050, 0, 0, 3), ("TSpaceship-3", 0, 3750, 0, 0), ("TSpaceship-4", 0, -3300, 0, 0)),
        "UVillage" => {
            let mut v = set!(1050, 0.154, ("Village-6", 0, 0, 0, 0), ("Village-3", -12000, -6000, 0, 0), ("Village-4", 12000, 0, 0, 0), ("Village-5", 6000, -12000, 0, 0), ("Village-2", -6000, 12000, -45, 0), ("Village-2", 6000, 12000, 0, 0), ("Village-1", -6000, -18000, 45, 0), ("Village-1", 18000, -12000, -45, 0));
            // These share one ruin.
            for i in [2, 3] { v.0[i].wreck = "Village-3-Wreck"; }
            v
        }
        "UIndustrial" => set!(1200, 0.4, ("Processing0", 0, 0, 0, 0), ("Processing1", 4800, 3000, -45, 0), ("Processing1", 6600, -1200, -45, 0), ("Processing1", 0, -7200, 0, 0), ("Processing2", -3300, 6900, 0, 0), ("Processing3", -5400, 2100, 0, 0), ("Processing3", 0, 8100, 90, 0), ("Processing3", 5100, 4800, 135, 0)),
        "MEmperorBase" => set!(1200, 0.25, ("HalonFort0", 0, 0, 0, 0), ("HalonFort1", -6000, 3000, 0, 0), ("HalonFort2", 4500, 4500, 0, 0), ("HalonFort3", 0, -7500, 0, 0)),
        "TSpaceDef" => set!(1050, 0.6, ("AstDefenceCenter", 0, 0, 0, 0), ("AstDefence1", -4900, -2800, 0, 0), ("AstDefence1", 4900, -2800, -120, 0), ("AstDefence1", 20, 5640, 120, 0), ("AstDefence2", -4900, -2800, 0, 0), ("AstDefence2", 4900, -2800, -120, 0), ("AstDefence2", 20, 5640, 120, 0)),
        "TProduction" => set!(900, 0.4, ("Production1", -8000, 0, 0, 0), ("Production2", 10800, 0, 0, 0), ("Production3", -4800, 8800, 90, 0), ("Production3", 4800, 8800, 90, 0), ("Production3", -4800, -8800, -90, 0), ("Production3", 4800, -8800, -90, 0)),
        "UCommand" => set!(200, 1, ("UCC", 0, 0, 0, 0)), "MCommand" => set!(200, 1, ("MCC", 0, 0, 0, 0)), "TCommand" => set!(200, 1, ("TCC", 0, 0, 0, 0)),
        "USensor" => set!(200, 1, ("USensor", 0, 0, 0, 0)), "MSensor" => set!(200, 1, ("MSensor", 0, 0, 0, 0)), "TSensor" => set!(200, 1, ("TSensor", 0, 0, 0, 0)),
        "UTurret" => set!(200, 1, ("UTurret", 0, 0, 0, 0)), "MTurret" => set!(200, 1, ("MTurret", 0, 0, 0, 0)), "TTurret" => set!(200, 1, ("TTurret", 0, 0, 0, 0)),
        "ULauncher" => set!(200, 1, ("ULauncher", 0, 0, 0, 0)), "MLauncher" => set!(200, 1, ("MLauncher", 0, 0, 0, 0)), "TLauncher" => set!(200, 1, ("TLauncher", 0, 0, 0, 0)),
        _ => (vec![], 200.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shots_speed_up_and_the_two_sums_agree() {
        let g = hvr(6.0, 1);
        assert!((g.time(640.0, 0.0) - 1.0667).abs() < 0.001);
        for d in [10.0, 300.0, 640.0, 1500.0] { assert!((g.travelled(g.time(d, 100.0), 100.0) - d).abs() < 0.1, "{d}"); }
        assert!((rail(1, 1.0, 960.0, 0.0, 1.0).time(960.0, 0.0) - 1.0).abs() < 1e-6);
    }
    #[test]
    fn every_tank_and_building_is_known() {
        for k in ["UTS1", "UTS1+", "UTS2", "UTB", "UTB+", "UTH", "UTD", "MTS", "MTB", "MTH1", "MTH1+", "MTH2", "MTD", "TTS", "TTS+", "TTB1", "TTB2", "TTH", "TTH+", "TTD"] { assert!(!spec(k).unwrap().guns.is_empty(), "{k}"); }
        for k in ["UDepot", "MSpaceship", "UVillage", "TTurret"] { assert!(!building(k).0.is_empty(), "{k}"); }
    }
}
