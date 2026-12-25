//! A scenario being edited. It keeps the file it came from line by line, and
//! changes only the lines that it has to, so that nothing it doesn't know of is
//! lost.
use glam::Vec2;

/// Stays the same for as long as the draft is open.
pub type Key = u32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What { Pilot, Wingman, Tank, Building }
/// Something on the map. `at` is in the file's own units.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing { pub key: Key, pub what: What, pub kind: String, pub team: u8, pub at: Vec2, pub dir: f32, pub target: bool }

/// What Scenario Options shows for one side. The description belongs to all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules { pub description: String, pub regen_tanks: bool, /// In seconds, or None for never.
    pub regen_buildings: Option<f32>, pub disclose_targets: bool, pub disclose_buildings: bool, pub disclose_vehicles: bool }

#[derive(Clone, Default)]
pub struct Draft { text: Vec<u8> }

#[allow(unused_variables)]
impl Draft {
    /// Reads a scenario or a template.
    pub fn parse(data: &[u8]) -> Result<Self, String> { super::scenario::Scenario::parse(data)?; Ok(Self { text: data.to_vec() }) }
    pub fn bytes(&self) -> Vec<u8> { self.text.clone() }
    pub fn things(&self) -> Vec<Thing> { vec![] }
    /// Adds a tank or a building of this side.
    pub fn add(&mut self, kind: &str, team: u8, at: Vec2) -> Key { 0 }
    /// None when there are too many.
    pub fn add_wingman(&mut self, kind: &str, at: Vec2) -> Option<Key> { None }
    pub fn shift(&mut self, key: Key, to: Vec2) {}
    /// Turns it to face this way, in the file's degrees.
    pub fn turn(&mut self, key: Key, dir: f32) {}
    pub fn mark(&mut self, key: Key, target: bool) {}
    /// False for the pilot, who has to stay.
    pub fn remove(&mut self, key: Key) -> bool { false }
    pub fn pilot(&self) -> (u8, String) { (0, String::new()) }
    pub fn set_pilot(&mut self, team: u8, kind: &str) {}
    pub fn rules(&self, team: u8) -> Rules { Rules::default() }
    pub fn set_rules(&mut self, team: u8, r: &Rules) {}
    /// Whether anything was changed since it was opened or saved.
    pub fn changed(&self) -> bool { false }
    pub fn saved(&mut self) {}
}
