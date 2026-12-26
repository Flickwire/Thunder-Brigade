//! Mission files (`*.sce`): sections of `key=value` lines and conditions.
use glam::{Vec2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Section { pub kind: String, pub name: String, pub lines: Vec<String> }

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Unit {
    pub name: String, pub callsign: String, pub kind: String, pub team: u8, pub pos: Vec2, pub dir: f32,
    pub building: bool, pub target: bool, pub inactive: bool, pub destroyed: bool, pub decorative: bool, pub seen: bool,
    pub wingman: bool, pub skill: i32,
    /// The building it starts inside.
    pub base: Option<String>,
    /// Its place in its group, which lines up to the east of the group's point.
    pub rank: usize,
}

/// `Name(arg, arg)` as written in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition { pub call: String, pub args: Vec<String> }
#[derive(Debug, Clone)]
pub struct Trigger { pub name: String, pub kind: Kind, pub conditions: Vec<Condition> }
/// How a trigger behaves once its conditions have been met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Stays on, and acts once.
    Once,
    /// Stays on, and acts each time it's looked at.
    Always,
    /// Follows its conditions, acting while they hold.
    Follows,
    /// Follows its conditions, acts once, and never comes on again.
    FollowsOnce,
    /// On only at the moment its conditions become true.
    Edge,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Action { pub trigger: String, pub kind: String, pub param: String, pub voice: String }
#[derive(Debug, Clone, Default)]
pub struct Bonus { pub trigger: String, pub rank: String, pub medal: String, pub text: String, pub voice: String }
/// `location` is a place's name, or its coordinates.
#[derive(Debug, Clone, Default)]
pub struct Page { pub text: String, pub voice: String, pub location: String, pub zoom: i32 }
#[derive(Debug, Clone)]
pub struct Plan { pub team: u8, pub trigger: String, pub plan: String, pub importance: i32, pub group: Option<String>, /// Nobody takes over if the group is lost.
    pub fixed: bool }
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Tendencies { pub idle: u32, pub patrol: u32, pub recon: u32, pub defend: u32, pub attack: u32, pub vehicles: u32, pub buildings: u32, pub vengeance: u32, pub target: u32, /// Strength to send, in percent of the player's group and of others.
    pub over_player: u32, pub over_others: u32 }
#[derive(Debug, Clone, Default)]
pub struct Federation { /// Whether it has a commander at all.
    pub commander: bool, pub tendencies: Tendencies, pub disclose_targets: bool, pub disclose_buildings: bool, pub disclose_vehicles: bool, pub regen_tanks: bool, pub regen_buildings: Option<f32>, pub ends: bool }

#[derive(Debug, Clone, Default)]
pub struct Scenario {
    pub terrain: String, pub sky: String, pub water: Option<String>, pub fog: [u8; 3], pub fade: f32, pub hud: Option<[u8; 3]>, pub alert: Option<[u8; 3]>, pub lighting: f32, pub tracks: Vec<u32>,
    pub player: Unit, pub units: Vec<Unit>,
    pub locations: Vec<(String, Vec2)>, pub paths: HashMap<String, Vec<Vec2>>,
    pub triggers: Vec<Trigger>, pub actions: Vec<Action>, pub plans: HashMap<String, Vec<Condition>>, pub orders: Vec<Plan>,
    pub federations: [Federation; 3], pub bonuses: Vec<Bonus>, pub normal_score: f32,
    pub description: String, pub briefing: Vec<Page>, /// Paths that the maps show as a line and as flags.
    pub line: Vec<Vec2>, pub flags: Vec<Vec2>, pub debriefing: Vec<Page>, pub backdrop: String, pub end_backdrop: String,
}

pub(super) fn quoted(s: &str) -> &str { let s = s.trim(); s.strip_prefix('"').map_or(s, |s| s.strip_suffix('"').unwrap_or(s)) }

impl Section {
    fn get(&self, key: &str) -> Option<&str> { self.pairs().find(|(k, _)| *k == key).map(|(_, v)| v) }
    fn pairs(&self) -> impl Iterator<Item = (&str, &str)> { self.lines.iter().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v)) }
    fn calls(&self) -> Vec<Condition> {
        self.lines.iter().filter_map(|l| {
            let (call, rest) = l.split_once('(')?;
            if call.contains('=') { return None; }
            Some(Condition { call: call.trim().into(), args: rest.trim_end().trim_end_matches(')').split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect() })
        }).collect()
    }
}

pub fn coords(s: &str) -> Option<Vec2> {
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
            out.push(Section { kind: k.trim().into(), name: n.trim().into(), lines: vec![] });
            continue;
        }
        let Some(s) = out.last_mut() else { continue };
        if l.starts_with('"') {
            // Text runs on over several quoted lines.
            match s.lines.last_mut() { Some(p) => p.push_str(quoted(l)), None => s.lines.push(quoted(l).into()) }
        } else if let Some((k, v)) = l.split_once('=') { s.lines.push(format!("{}={}", k.trim(), quoted(v))); } else { s.lines.push(l.into()); }
    }
    out
}

fn pages(s: Option<&Section>) -> Vec<Page> {
    let (mut out, mut p) = (vec![], Page::default());
    for (k, v) in s.into_iter().flat_map(Section::pairs) {
        let v = v.to_string();
        // A text ends its page; a second voice before one starts another.
        if k == "Voiceover" && !p.voice.is_empty() { out.push(std::mem::take(&mut p)); }
        match k {
            "Voiceover" => p.voice = v, "MapLocation" | "MapCoords" => p.location = v, "MapZoom" => p.zoom = v.trim().parse().unwrap_or(0),
            "Text" => { p.text = v; out.push(std::mem::take(&mut p)); }
            _ => {}
        }
    }
    if !p.voice.is_empty() { out.push(p); }
    out
}

impl Scenario {
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        let text: String = data.iter().map(|&b| b as char).collect(); // Latin-1
        let all = sections(&text);
        let find = |k: &str| all.iter().find(|s| s.kind == k);
        let of = |k: &'static str| all.iter().filter(move |s| s.kind == k);
        let map = find("Map").ok_or("mission has no #Map")?;
        let locations: Vec<_> = of("Location").filter_map(|s| Some((s.name.clone(), coords(s.lines.first()?)?))).collect();
        let place = |s: &Section| s.get("Coords").and_then(coords).or_else(|| { let n = s.get("Location")?; locations.iter().find(|l| l.0 == n).map(|l| l.1) });
        let num = |s: &Section, k: &str| s.get(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite());
        let yes = |s: &Section, k: &str| num(s, k).is_some_and(|v| v != 0.0);

        let bases: Vec<&str> = of("Installation").map(|s| s.name.as_str()).collect();

        let mut team = 0u8;
        let mut units = vec![];
        let p = find("Player").ok_or("mission has no #Player")?;
        let player = Unit {
            name: "Player".into(), kind: p.get("Tank").unwrap_or("UTB").into(), team: num(p, "Federation").unwrap_or(0.0) as u8,
            pos: place(p).ok_or("player has no position")?, dir: num(p, "Dir").unwrap_or(0.0), ..Default::default()
        };
        if let Some(w) = find("Wingmen") {
            let mut mine: Vec<Unit> = vec![];
            for (k, v) in w.pairs() {
                if k == "Tank" {
                    let i = mine.len();
                    // In a line to the east, whichever way the player faces.
                    let name = ["Alpha", "Beta", "Gamma", "Delta", "Omega"][i.min(4)];
                    mine.push(Unit { kind: v.into(), callsign: name.into(), pos: player.pos + vec2(2000.0 * (i + 1) as f32, 0.0), dir: 0.0, wingman: true, ..player.clone() });
                } else if let Some(u) = mine.last_mut() {
                    match k { "Name" => if !v.is_empty() { u.callsign = v.into() }, "AILevel" => u.skill = v.trim().parse().unwrap_or(0), "Location" => if let Some(l) = locations.iter().find(|l| l.0 == v) { u.pos = l.1 }, _ => {} }
                }
            }
            units.extend(mine);
        }
        let mut federations: [Federation; 3] = Default::default();
        let mut orders: Vec<Plan> = vec![];
        for s in &all {
            match s.kind.as_str() {
                "Federation" => {
                    team = s.name.parse().unwrap_or(0).min(2);
                    let f = &mut federations[team as usize];
                    (f.disclose_targets, f.disclose_buildings, f.disclose_vehicles) = (num(s, "DiscloseTargets") != Some(0.0), yes(s, "DiscloseInstallations"), yes(s, "DiscloseVehicles"));
                    f.regen_tanks = yes(s, "RegenerateTanks");
                    f.ends = yes(s, "EndIfDefeated");
                    f.regen_buildings = num(s, "InstallationRegenTime").filter(|t| *t >= 0.0);
                }
                "TOC" => {
                    let w = |k, usual: u32| num(s, k).map_or(usual, |v| v.clamp(0.0, 1000.0) as u32);
                    federations[team as usize].commander = true;
                    federations[team as usize].tendencies = Tendencies { idle: w("Idle", 1), patrol: w("Patrol", 5), recon: w("Recon", 3), defend: w("DefensiveAttackTanks", 6), attack: w("OffensiveAttackTanks", 5), vehicles: w("AttackVehicles", 1), buildings: w("AttackBuildings", 5), vengeance: w("Vengeance", 2), target: w("Target", 1), over_player: w("AttackPlayerOverpower", 130), over_others: w("AttackCpuOverpower", 130) };
                    for (k, v) in s.pairs() {
                        if k == "Trigger" { orders.push(Plan { team, trigger: v.into(), plan: String::new(), importance: 0, group: None, fixed: false }); continue; }
                        let Some(o) = orders.last_mut().filter(|o| o.team == team) else { continue };
                        match k { "Plan" => o.plan = v.into(), "Importance" => o.importance = v.trim().parse().unwrap_or(0), "FixedGroup" | "DefaultGroup" => (o.group, o.fixed) = (Some(v.into()), k == "FixedGroup"), _ => {} }
                    }
                }
                "Installation" => if let (Some(pos), Some(kind)) = (place(s), s.get("Type")) {
                    units.push(Unit { name: s.name.clone(), kind: kind.into(), team, pos, dir: num(s, "Dir").unwrap_or(0.0), building: true, target: yes(s, "Target"), inactive: yes(s, "Inactive"), destroyed: yes(s, "Destroyed"), decorative: yes(s, "Decorative"), seen: yes(s, "Seen"), ..Default::default() });
                },
                // A group with a base starts inside, even if it says where, too.
                "VehicleGroup" => if let (at, base) = (place(s), s.get("Base").filter(|b| bases.contains(b)).map(String::from)) && (at.is_some() || s.get("Base").is_some()) {
                    let (pos, base) = (at.unwrap_or_default(), if at.is_none() { s.get("Base").map(String::from) } else { base });
                    let mut kind = None;
                    let mut n = 0;
                    let mut add = |kind: &str, count: usize| for _ in 0..count.min(64) {
                        units.push(Unit { name: s.name.clone(), kind: kind.into(), team, pos, base: base.clone(), rank: n, dir: 0.0, target: yes(s, "Target"), inactive: yes(s, "Inactive"), skill: num(s, "AILevel").unwrap_or(0.0) as i32, ..Default::default() });
                        n += 1;
                    };
                    for (k, v) in s.pairs() {
                        match k {
                            "TankType" | "TruckType" => { if let Some(k) = kind.replace(v) { add(k, 1) } }
                            "Number" => if let Some(k) = kind.take() { add(k, v.trim().parse().unwrap_or(1)) },
                            _ => {}
                        }
                    }
                    if let Some(k) = kind { add(k, 1); }
                },
                _ => {}
            }
        }
        let paths: HashMap<String, Vec<Vec2>> = of("Path").map(|s| (s.name.clone(), s.lines.iter().filter_map(|l| coords(l)).collect())).collect();
        let shown = |k: &str| find("Briefing").and_then(|s| s.get(k)).and_then(|n| paths.get(n)).cloned().unwrap_or_default();
        let mut actions: Vec<Action> = vec![];
        for (k, v) in of("Action").flat_map(Section::pairs) {
            let v = v.to_string();
            match (k, actions.last_mut()) {
                ("Trigger", _) => actions.push(Action { trigger: v, ..Default::default() }),
                ("Action", Some(a)) => a.kind = v,
                ("Param", Some(a)) => a.param = v,
                ("Voiceover", Some(a)) => a.voice = v,
                _ => {}
            }
        }
        let mut bonuses: Vec<Bonus> = vec![];
        for (k, v) in of("Bonuses").flat_map(Section::pairs) {
            let v = v.to_string();
            match (k, bonuses.last_mut()) {
                ("Rank", _) => bonuses.push(Bonus { rank: v, ..Default::default() }),
                ("Medal", _) => bonuses.push(Bonus { medal: v, ..Default::default() }),
                ("Trigger", Some(b)) => b.trigger = v,
                ("Text", Some(b)) => b.text = v,
                ("Voiceover", Some(b)) => b.voice = v,
                _ => {}
            }
        }
        let list = |k: &str| map.get(k).unwrap_or("").split(',').filter_map(|v| v.trim().parse::<u32>().ok()).collect::<Vec<_>>();
        let fog = list("FadeColor");
        Ok(Self {
            terrain: map.get("Terrain").ok_or("map has no terrain")?.trim_end_matches(".dat").to_ascii_lowercase(),
            sky: map.get("Sky").ok_or("map has no sky")?.into(),
            water: map.get("WaterTexture").map(Into::into),
            fog: match fog[..] { [r, g, b] => [r, g, b].map(|v| v.min(255) as u8), [] => [0; 3], _ => return Err("bad FadeColor".into()) },
            // In cells; the original starts its haze here.
            fade: num(map, "FadeDistance").unwrap_or(15.0).max(0.0),
            hud: { let c = list("HUDColor"); (c.len() >= 3).then(|| { let c = &c[c.len() - 3..]; [c[0], c[1], c[2]].map(|v| v.min(255) as u8) }) },
            alert: { let c = list("PrimaryMsgColor"); (c.len() >= 3).then(|| { let c = &c[c.len() - 3..]; [c[0], c[1], c[2]].map(|v| v.min(255) as u8) }) },
            lighting: num(map, "Lighting").unwrap_or(100.0) / 100.0,
            tracks: list("CDTracks"),
            triggers: of("Trigger").map(|s| Trigger { name: s.name.clone(), kind: match s.get("Type").unwrap_or("Disposable") { "Permanent" => Kind::Always, "Dynamic" => Kind::Follows, "DynamicDisposable" => Kind::FollowsOnce, "DynamicRamp" => Kind::Edge, _ => Kind::Once }, conditions: s.calls() }).collect(),
            plans: of("Plan").map(|s| (s.name.clone(), s.calls())).collect(),
            line: shown("LinePath"), flags: shown("FlagsPath"), paths,
            normal_score: num(p, "NormalScore").unwrap_or(100.0).max(1.0),
            description: find("Description").map(|s| s.lines.concat()).unwrap_or_default(),
            briefing: pages(find("Briefing")), debriefing: pages(find("Debriefing")),
            backdrop: find("Briefing").and_then(|s| s.get("BackgroundImage")).unwrap_or("").into(),
            end_backdrop: find("Debriefing").and_then(|s| s.get("BackgroundImage")).unwrap_or("").into(),
            player, units, locations, actions, bonuses, orders, federations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Written for this test; not taken from the game.
    const TEXT: &str = "#Description\r\n\"Test \"\r\n\"mission\"\r\n#Briefing\r\nBackgroundImage=Rock\r\nLinePath=P\r\nMapLocation=Start\r\nMapZoom=-1\r\nVoiceover=\"a.wav\"\r\nText=\"One \"\r\n     \"page\"\r\nMapCoords=5,6\r\nVoiceover=\"b.wav\"\r\nText=\"Two\"\r\n#Map\r\nTerrain=\"rock.dat\"\r\nSky=\"rock.sky\"\r\nFadeColor=1,2,3\r\nCDTracks=4,5\r\n#Location Start\r\n100,-200\r\n#Player\r\nLocation=Start\r\nDir=90\r\nTank=UTB\r\nFederation=0\r\n#Wingmen\r\nTank=UTH\r\nName=\"A\"\r\n#Action\r\nTrigger=Won\r\nAction=Win\r\nVoiceover=\"w.wav\"\r\n#Trigger Won\r\nType=Dynamic\r\nNotIntact(Foe*,1)\r\nOr()\r\nIsPassed(9)\r\n// note\r\n#Federation 1\r\nRegenerateTanks=1\r\nInstallationRegenTime=-1\r\n#TOC\r\nPatrol=5\r\nTrigger=Default\r\nPlan=Go\r\nImportance=10\r\nFixedGroup=Foe1\r\n#Installation Gun\r\nCoords=5,6\r\nType=MTurret\r\nTarget=1\r\nInactive=1\r\n#VehicleGroup Foe1\r\nCoords=7,8\r\nTankType=MTB\r\nNumber=2\r\nTruckType=Jeep\r\n#Plan Go\r\nFlyTo(Start)\r\nWait()\r\n#Path P\r\n1,2\r\n3,4\r\n";
    #[test]
    fn parses_a_mission() {
        let s = Scenario::parse(TEXT.as_bytes()).unwrap();
        assert_eq!((s.terrain.as_str(), s.fog, s.description.as_str(), &s.tracks[..]), ("rock", [1, 2, 3], "Test mission", &[4, 5][..]));
        assert_eq!((s.player.pos, s.player.dir), (vec2(100.0, -200.0), 90.0));
        let kinds: Vec<_> = s.units.iter().map(|u| (u.kind.as_str(), u.team, u.building)).collect();
        assert_eq!(kinds, [("UTH", 0, false), ("MTurret", 1, true), ("MTB", 1, false), ("MTB", 1, false), ("Jeep", 1, false)]);
        assert_eq!((s.units[0].callsign.as_str(), s.units[0].wingman, s.units[1].target, s.units[1].inactive), ("A", true, true, true));
        assert_eq!(s.triggers[0].conditions.iter().map(|c| c.call.as_str()).collect::<Vec<_>>(), ["NotIntact", "Or", "IsPassed"]);
        assert_eq!(s.triggers[0].kind, Kind::Follows);
        assert_eq!(s.actions, [Action { trigger: "Won".into(), kind: "Win".into(), param: "".into(), voice: "w.wav".into() }]);
        assert_eq!(s.briefing.iter().map(|p| (p.text.as_str(), p.voice.as_str(), p.location.as_str())).collect::<Vec<_>>(), [("One page", "a.wav", "Start"), ("Two", "b.wav", "5,6")]);
        assert_eq!(s.briefing.iter().map(|p| p.zoom).collect::<Vec<_>>(), [-1, 0]);
        assert_eq!((s.line.len(), s.flags.len()), (2, 0));
        assert_eq!((s.orders[0].plan.as_str(), s.orders[0].team, s.orders[0].group.as_deref()), ("Go", 1, Some("Foe1")));
        assert_eq!((s.plans["Go"].len(), s.plans["Go"][1].args.len(), s.paths["P"].len()), (2, 0, 2));
        assert!(s.federations[1].regen_tanks && s.federations[1].regen_buildings.is_none() && s.federations[1].tendencies.patrol == 5);
    }
}
