//! What units look like and take up, from the models of the user's copy.
use crate::{assets::{cach::Archive, model::{Model, Pose, SCALE}}, kit::{Section, building}, sim::Solid};
use glam::{Mat4, Vec3, Vec4, vec3, vec4};
use std::collections::HashMap;

/// Models are z-up with the nose along +y.
pub const AXES: Mat4 = Mat4::from_cols(vec4(1., 0., 0., 0.), vec4(0., 0., -1., 0.), vec4(0., 1., 0., 0.), Vec4::W);

/// A unit's solid shape, in its own axes: x right, y up and z behind.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub boxes: Vec<Solid>, pub radius: f32,
    /// The origin of each section of a building.
    pub hubs: Vec<Vec3>,
    /// Where each kind of weapon fires from.
    pub mounts: Vec<Vec3>,
    /// For each doorway its section and number, then points inside and outside.
    pub doors: Vec<(usize, u8, Vec3, Vec3)>,
}

/// The models a mission needs.
#[derive(Default)]
pub struct Stock(pub HashMap<String, Model>);

/// The sections of a unit, and what each is drawn with. Towers, bunkers and
/// launchers are always of their owner's design.
pub fn sections(kind: &str, team: u8) -> Vec<Section> {
    let own = ["U", "M", "T"][team as usize % 3];
    match kind.get(1..).unwrap_or("") { k @ ("Sensor" | "Turret" | "Launcher") => building(&format!("{own}{k}")).0, _ => building(kind).0 }
}
/// Where a section stands within its building.
pub fn placed(s: &Section) -> Mat4 { AXES * Mat4::from_translation(vec3(s.x, s.y, 0.0) * SCALE) * Mat4::from_rotation_z(-s.turn.to_radians()) }

impl Stock {
    /// Adds whatever a unit is made of, whole or wrecked.
    pub fn add(&mut self, a: &Archive, kind: &str, team: u8) -> Result<(), String> {
        let set = sections(kind, team);
        let names = if set.is_empty() { vec![kind] } else { set.iter().flat_map(|s| [s.model, s.wreck]).collect() };
        for n in names { self.load(a, n)?; }
        Ok(())
    }
    pub fn load(&mut self, a: &Archive, n: &str) -> Result<(), String> {
        if !self.0.contains_key(n) && a.names.contains_key(n) { self.0.insert(n.into(), Model::parse(a, n).map_err(|e| format!("{n}: {e}"))?); }
        Ok(())
    }
    /// How far a building's models must rise for its first section to stand on the
    /// ground.
    pub fn rise(&self, kind: &str, team: u8) -> f32 { sections(kind, team).first().and_then(|s| self.0.get(s.model)).map_or(0.0, |m| -m.min.z) }

    pub fn shape(&self, kind: &str, team: u8) -> Shape {
        let set = sections(kind, team);
        if set.is_empty() {
            let Some(m) = self.0.get(kind) else { return Shape::default() };
            let mounts = (0..6).map(|i| AXES.transform_point3(m.point(i, [0.0; 3]).unwrap_or(Vec3::ZERO))).collect();
            return Shape { boxes: solid(m, AXES, 0, 1), radius: m.radius, mounts, ..Default::default() };
        }
        let up = Mat4::from_translation(Vec3::Y * self.rise(kind, team));
        let mut out = Shape::default();
        for (i, s) in set.iter().enumerate() {
            let at = up * placed(s);
            out.hubs.push(at.w_axis.truncate());
            let Some(m) = self.0.get(s.model) else { continue };
            out.boxes.extend(solid(m, at, i, 6));
            out.radius = out.radius.max(vec3(s.x, s.y, 0.0).length() * SCALE + m.radius);
            // Halfway up its climb, for turrets and launchers.
            if i == 0 { out.mounts = (0..2).filter_map(|n| m.point(n, [0.0, 0.5, 0.0])).map(|p| at.transform_point3(p)).collect(); }
            for d in 0..s.doors { if let (Some(a), Some(b)) = (m.point(d as usize * 2, [0.0; 3]), m.point(d as usize * 2 + 1, [0.0; 3])) { out.doors.push((i, d, at.transform_point3(a), at.transform_point3(b))); } }
        }
        out
    }
}

/// Boxes around a model, one to a layer, so that a tower isn't as wide as its dish
/// all the way down.
fn solid(m: &Model, at: Mat4, section: usize, layers: usize) -> Vec<Solid> {
    let pose: Pose = [0.0; 3];
    let (low, tall) = (m.min.z, (m.max.z - m.min.z).max(0.01) / layers as f32);
    let mut out = vec![Solid { section, low: Vec3::MAX, high: Vec3::MIN }; layers];
    for (part, p) in m.pose(pose).iter().zip(&m.parts) { for t in p.meshes.iter().flat_map(|m| m.tris.chunks_exact(3)) {
        let v = [0, 1, 2].map(|i| part.transform_point3(t[i].pos));
        for (i, b) in out.iter_mut().enumerate() {
            let (z0, z1) = (low + i as f32 * tall, low + (i + 1) as f32 * tall);
            for (p, q) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                let (p, q) = if p.z <= q.z { (p, q) } else { (q, p) };
                if q.z < z0 || p.z > z1 { continue; }
                let level = q.z - p.z < 1e-4;
                let on = |z: f32| if level { p } else { p.lerp(q, ((z - p.z) / (q.z - p.z)).clamp(0.0, 1.0)) };
                for e in [on(z0), on(z1)].into_iter().chain(level.then_some(q)) { let e = at.transform_point3(e); (b.low, b.high) = (b.low.min(e), b.high.max(e)); }
            }
        }
    } }
    out.retain(|b| b.low.x <= b.high.x);
    out
}
