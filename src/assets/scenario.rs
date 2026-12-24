//! Mission files (`*.sce`): sections of `key=value` lines and conditions.
use glam::{Vec2, vec2};

#[derive(Debug, Clone, Default)]
pub struct Section { pub kind: String, pub name: String, pub lines: Vec<String> }

#[derive(Debug, Clone, PartialEq)]
pub struct Unit { pub name: String, pub kind: String, pub team: u8, pub pos: Vec2, pub dir: f32, pub building: bool, pub target: bool }

/// `Name(arg, arg)` as written in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition { pub call: String, pub args: Vec<String> }
#[derive(Debug, Clone)]
pub struct Trigger { pub name: String, pub conditions: Vec<Condition> }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Action { pub trigger: String, pub kind: String, pub param: String }

#[derive(Debug, Clone)]
pub struct Scenario {
    pub terrain: String,
    pub sky: String,
    pub fog: [u8; 3],
    pub player: Unit,
    pub units: Vec<Unit>,
    pub locations: Vec<(String, Vec2)>,
    pub triggers: Vec<Trigger>,
    pub actions: Vec<Action>,
    pub description: String,
}

fn quoted(s: &str) -> &str { s.trim().trim_matches('"') }

impl Section {
    fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| quoted(v)))
    }
}

fn coords(s: &str) -> Option<Vec2> {
    let (x, y) = s.split_once(',')?;
    let v = vec2(x.trim().parse().ok()?, y.trim().parse().ok()?);
    v.is_finite().then_some(v)
}

pub fn sections(text: &str) -> Vec<Section> {
    let mut out: Vec<Section> = vec![];
    for l in text.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("//") { continue; }
        if let Some(h) = l.strip_prefix('#') {
            let (k, n) = h.split_once(' ').unwrap_or((h, ""));
            out.push(Section { kind: k.into(), name: n.trim().into(), lines: vec![] });
        } else if let Some(s) = out.last_mut() {
            s.lines.push(l.into());
        }
    }
    out
}

impl Scenario {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        let text: String = data.iter().map(|&b| b as char).collect(); // Latin-1
        let all = sections(&text);
        let find = |k: &str| all.iter().find(|s| s.kind == k);
        let map = find("Map").ok_or("mission has no #Map")?;
        let locations: Vec<_> = all.iter().filter(|s| s.kind == "Location")
            .filter_map(|s| Some((s.name.clone(), coords(s.lines.first()?)?))).collect();
        let place = |s: &Section| s.get("Coords").and_then(coords)
            .or_else(|| { let n = s.get("Location")?; locations.iter().find(|l| l.0 == n).map(|l| l.1) });

        let mut team = 0;
        let mut units = vec![];
        let p = find("Player").ok_or("mission has no #Player")?;
        let num = |s: &Section, k: &str| s.get(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        let player = Unit {
            name: "Player".into(), kind: p.get("Tank").unwrap_or("UTB").into(), team: num(p, "Federation").unwrap_or(0.0) as u8,
            pos: place(p).ok_or("player has no position")?, dir: num(p, "Dir").unwrap_or(0.0), building: false, target: false,
        };
        if let Some(w) = find("Wingmen") {
            for (i, l) in w.lines.iter().filter(|l| l.starts_with("Tank=")).enumerate() {
                // Behind the leader, alternating sides.
                let (side, back) = (if i % 2 == 0 { -1.0 } else { 1.0 }, (i / 2 + 1) as f32);
                let a = player.dir.to_radians();
                let (f, r) = (vec2(a.sin(), a.cos()), vec2(a.cos(), -a.sin()));
                units.push(Unit { name: "Wingmen".into(), kind: quoted(&l[5..]).into(), pos: player.pos + r * side * 2600.0 * back - f * 2200.0 * back, ..player.clone() });
            }
        }
        for s in &all {
            match s.kind.as_str() {
                "Federation" => team = s.name.parse().unwrap_or(0),
                "Installation" => if let (Some(pos), Some(kind)) = (place(s), s.get("Type")) {
                    units.push(Unit { name: s.name.clone(), kind: kind.into(), team, pos, dir: num(s, "Dir").unwrap_or(0.0), building: true, target: s.get("Target") == Some("1") });
                },
                "VehicleGroup" => if let Some(pos) = place(s) {
                    let mut kind = None;
                    let mut n = 0;
                    let mut add = |kind: &str, count: usize| for _ in 0..count.min(64) {
                        // A loose grid around the group's point.
                        let off = vec2((n % 4) as f32 - 1.5, (n / 4) as f32) * 2400.0 * (n > 0) as u8 as f32;
                        units.push(Unit { name: s.name.clone(), kind: kind.into(), team, pos: pos + off, dir: num(s, "Dir").unwrap_or(0.0), building: false, target: s.get("Target") == Some("1") });
                        n += 1;
                    };
                    for l in &s.lines {
                        let Some((k, v)) = l.split_once('=') else { continue };
                        match k.trim() {
                            "TankType" | "TruckType" => { if let Some(k) = kind.replace(quoted(v)) { add(k, 1) } }
                            "Number" => if let Some(k) = kind.take() { add(k, quoted(v).parse().unwrap_or(1)) },
                            _ => {}
                        }
                    }
                    if let Some(k) = kind { add(k, 1); }
                },
                _ => {}
            }
        }
        let triggers = all.iter().filter(|s| s.kind == "Trigger").map(|s| Trigger {
            name: s.name.clone(),
            conditions: s.lines.iter().filter_map(|l| {
                let (call, rest) = l.split_once('(')?;
                Some(Condition { call: call.trim().into(), args: rest.trim_end_matches(')').split(',').map(|a| a.trim().into()).collect() })
            }).collect(),
        }).collect();
        let mut actions: Vec<Action> = vec![];
        for l in all.iter().filter(|s| s.kind == "Action").flat_map(|s| &s.lines) {
            let Some((k, v)) = l.split_once('=') else { continue };
            match (k.trim(), actions.last_mut()) {
                ("Trigger", _) => actions.push(Action { trigger: quoted(v).into(), ..Default::default() }),
                ("Action", Some(a)) => a.kind = quoted(v).into(),
                ("Param", Some(a)) => a.param = quoted(v).into(),
                _ => {}
            }
        }
        let fog: Vec<u8> = map.get("FadeColor").unwrap_or("0,0,0").split(',').filter_map(|v| v.trim().parse().ok()).collect();
        Ok(Self {
            terrain: map.get("Terrain").ok_or("map has no terrain")?.trim_end_matches(".dat").to_ascii_lowercase(),
            sky: map.get("Sky").ok_or("map has no sky")?.into(),
            fog: fog.try_into().map_err(|_| "bad FadeColor")?,
            player, units, locations, triggers, actions,
            description: find("Description").map(|s| s.lines.iter().map(|l| quoted(l)).collect()).unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Written for this test; not taken from the game.
    const TEXT: &str = "#Description\r\n\"Test \"\r\n\"mission\"\r\n#Map\r\nTerrain=\"rock.dat\"\r\nSky=\"rock.sky\"\r\nFadeColor=1,2,3\r\n#Location Start\r\n100,-200\r\n#Player\r\nLocation=Start\r\nDir=90\r\nTank=UTB\r\nFederation=0\r\n#Wingmen\r\nTank=UTH\r\nName=\"A\"\r\n#Action\r\nTrigger=Won\r\nAction=Win\r\n#Trigger Won\r\nType=Disposable\r\nNotIntact(Foe*,1)\r\n// note\r\n#Federation 1\r\n#Installation Gun\r\nCoords=5,6\r\nType=MTurret\r\nTarget=1\r\n#VehicleGroup Foe1\r\nCoords=7,8\r\nTankType=MTB\r\nNumber=2\r\nTruckType=Jeep\r\n";
    #[test]
    fn parses_a_mission() {
        let s = Scenario::parse(TEXT.as_bytes()).unwrap();
        assert_eq!((s.terrain.as_str(), s.fog, s.description.as_str()), ("rock", [1, 2, 3], "Test mission"));
        assert_eq!((s.player.pos, s.player.dir), (vec2(100.0, -200.0), 90.0));
        let kinds: Vec<_> = s.units.iter().map(|u| (u.kind.as_str(), u.team, u.building)).collect();
        assert_eq!(kinds, [("UTH", 0, false), ("MTurret", 1, true), ("MTB", 1, false), ("MTB", 1, false), ("Jeep", 1, false)]);
        assert!(s.units[1].target);
        assert_eq!(s.triggers[0].conditions, [Condition { call: "NotIntact".into(), args: vec!["Foe*".into(), "1".into()] }]);
        assert_eq!(s.actions, [Action { trigger: "Won".into(), kind: "Win".into(), param: "".into() }]);
    }
}
