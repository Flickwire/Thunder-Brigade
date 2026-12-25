//! A scenario being edited. It keeps the file it came from line by line, and
//! changes only the lines that it has to, so that nothing it doesn't know of is
//! lost.
use super::scenario::{Scenario, coords, quoted};
use glam::{Vec2, vec2};
use std::{collections::HashMap, ops::Range};

/// Stays the same for as long as the draft is open.
pub type Key = u32;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What { Pilot, Wingman, Tank, Building }
/// Something on the map. `at` is in the file's own units.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing { pub key: Key, pub what: What, pub kind: String, pub team: u8, pub at: Vec2, pub dir: f32, pub target: bool }

/// What Scenario Options shows for one side. The description belongs to all, and
/// has real quotes and line breaks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules { pub description: String, pub regen_tanks: bool, /// In seconds, or None for never.
    pub regen_buildings: Option<f32>, pub disclose_targets: bool, pub disclose_buildings: bool, pub disclose_vehicles: bool }

/// The original allows no more.
const WINGMEN: usize = 5;
/// What the original writes for a side.
const FEDERATION: [&str; 6] = ["DiscloseTargets=1", "DiscloseInstallations=0", "DiscloseVehicles=0", "RegenerateTanks=0", "EndIfDefeated=0", "InstallationRegenTime=-1"];
const TOC: [&str; 11] = ["Idle=1", "Patrol=5", "Recon=3", "DefensiveAttackTanks=6", "OffensiveAttackTanks=5", "AttackVehicles=1", "AttackBuildings=5", "Vengeance=2", "Target=1", "AttackPlayerOverpower=130", "AttackCpuOverpower=130"];
const TRUCKS: [&str; 6] = ["Truck", "Jeep", "Transport", "Freighter", "Cruiser", "Coupe"];
/// The longest line of a description that the original writes, inside its quotes.
const WIDTH: usize = 70;

/// A line with its ending, one character for each byte. It keeps its number for
/// as long as it lives.
#[derive(Clone)]
struct Line { id: u32, text: String }

impl Line {
    /// What it says, unless it's blank or a comment.
    fn content(&self) -> Option<&str> { let l = self.text.trim(); (!l.is_empty() && !l.starts_with("//")).then_some(l) }
    fn pair(&self) -> Option<(&str, &str)> {
        let l = self.content()?;
        if l.starts_with('"') || l.starts_with('#') { return None; }
        l.split_once('=').map(|(k, v)| (k.trim(), quoted(v)))
    }
}

#[derive(Clone)]
struct Section { kind: String, name: String, lines: Range<usize> }

/// A thing, with where it's written: the line that stands for it, and its place
/// among the tanks of a group.
#[derive(Clone)]
struct Spot { line: u32, rank: usize, thing: Thing }

#[derive(Clone, Default)]
pub struct Draft { lines: Vec<Line>, ids: u32, keys: HashMap<(u32, usize), Key>, /// Keys that have gone aren't used again.
    given: Key, spots: Vec<Spot>, saved: Vec<u8>, changed: bool }

fn side(name: &str) -> u8 { name.parse().unwrap_or(0).min(2) }
fn number(v: Option<&str>) -> Option<f32> { v.and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()) }
fn place(at: Vec2) -> String { format!("{},{}", at.x as i64, at.y as i64) }
fn whole(at: Vec2) -> Vec2 { at.round() + Vec2::ZERO }

/// A description as the box shows it.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() {
        if x != '\\' { out.push(x); continue; }
        // The original drops a backslash that stands for nothing.
        match c.next() { Some('n') => out.push('\n'), Some(y) => out.push(y), None => {} }
    }
    out
}

/// Quoted lines for a description, as the original writes it: `\"` and `\n`,
/// broken after spaces. It has no way to write a backslash, so those are left out,
/// and what Latin-1 lacks becomes something near it, or `?`.
fn wrap(text: &str) -> Vec<String> {
    let mut words: Vec<Vec<String>> = vec![vec![]];
    for c in text.chars() {
        let s: String = match c {
            '"' => "\\\"".into(), '\n' => "\\n".into(), '\t' => " ".into(), '\\' => continue,
            '\u{2018}' | '\u{2019}' => "'".into(), '\u{201c}' | '\u{201d}' => "\\\"".into(), '\u{2013}' | '\u{2014}' => "-".into(), '\u{2026}' => "...".into(),
            c if c.is_control() => continue, c if c as u32 > 255 => "?".into(), c => c.into(),
        };
        let space = s == " ";
        words.last_mut().unwrap().push(s);
        if space { words.push(vec![]); }
    }
    let (mut out, mut line) = (vec![], String::new());
    for w in words {
        if !line.is_empty() && line.chars().count() + w.iter().map(|s| s.chars().count()).sum::<usize>() > WIDTH { out.push(std::mem::take(&mut line)); }
        for s in w {
            if line.chars().count() + s.chars().count() > WIDTH { out.push(std::mem::take(&mut line)); }
            line.push_str(&s);
        }
    }
    if !line.is_empty() || out.is_empty() { out.push(line); }
    out.into_iter().map(|l| format!("\"{l}\"")).collect()
}

impl Draft {
    /// Reads a scenario or a template.
    pub fn parse(data: &[u8]) -> Result<Self, String> {
        Scenario::parse(data)?;
        let text: String = data.iter().map(|&b| b as char).collect();
        let lines: Vec<Line> = text.split_inclusive('\n').enumerate().map(|(i, l)| Line { id: i as u32, text: l.into() }).collect();
        let mut d = Self { ids: lines.len() as u32, lines, saved: data.to_vec(), ..Default::default() };
        d.scan();
        Ok(d)
    }
    pub fn bytes(&self) -> Vec<u8> { self.lines.iter().flat_map(|l| l.text.chars().map(|c| c as u8)).collect() }
    pub fn things(&self) -> Vec<Thing> { self.spots.iter().map(|s| s.thing.clone()).collect() }

    /// Adds a tank or a building of this side.
    pub fn add(&mut self, kind: &str, team: u8, at: Vec2) -> Key {
        let (team, at) = (team.min(2), whole(at));
        let building = !crate::kit::building(kind).0.is_empty();
        let ours = if building { "Installation" } else { "VehicleGroup" };
        if !self.sections().iter().any(|s| s.kind == "Federation" && side(&s.name) == team) { self.add_federation(team); }
        let all = self.sections();
        let mut n = all.iter().filter(|s| s.kind == ours).count();
        while all.iter().any(|s| s.name.eq_ignore_ascii_case(&format!("{kind}-{n}"))) { n += 1; }
        // Within the side: after its own like, or else after what comes before those.
        let from = all.iter().position(|s| s.kind == "Federation" && side(&s.name) == team).unwrap_or(0);
        let span: Vec<&Section> = all.iter().skip(from).enumerate().take_while(|(i, s)| *i == 0 || s.kind != "Federation").map(|x| x.1).collect();
        let order: &[&str] = if building { &["Installation", "TOC", "Federation"] } else { &["VehicleGroup", "Installation", "TOC", "Federation"] };
        let after = order.iter().find_map(|k| span.iter().rev().find(|s| s.kind == *k)).map_or(self.lines.len(), |s| self.last(&s.lines) + 1);
        let mut block = vec![format!("#{ours} {kind}-{n}"), format!("Coords={}", place(at))];
        if building { block.push(format!("Type={kind}")); }
        else { block.extend(["AILevel=0".into(), String::new(), format!("{}={kind}", if TRUCKS.contains(&kind) { "TruckType" } else { "TankType" }), "Number=1".into()]); }
        let header = self.add_block(after, block);
        self.scan();
        self.spots.iter().find(|s| s.line == header).map_or(0, |s| s.thing.key)
    }

    /// None when there are too many.
    pub fn add_wingman(&mut self, kind: &str, at: Vec2) -> Option<Key> {
        let count = self.spots.iter().filter(|s| s.thing.what == What::Wingman).count();
        if count >= WINGMEN { return None; }
        let at = whole(at);
        let pilot = self.spots.first()?.thing.at;
        let mut block = vec![format!("Tank={kind}"), "AILevel=0".into()];
        // The place it would have anyway needs no saying.
        if at != pilot + vec2(2000.0 * (count + 1) as f32, 0.0) { block.push(format!("Location={}", self.add_location(at))); }
        let all = self.sections();
        let tank = match all.iter().find(|s| s.kind == "Wingmen") {
            Some(s) => { let after = self.last(&s.lines) + 1; self.add_block(after, block) }
            None => {
                let after = all.iter().find(|s| s.kind == "Player").map_or(self.lines.len(), |s| self.last(&s.lines) + 1);
                block.insert(0, "#Wingmen".into());
                let header = self.add_block(after, block);
                self.lines[self.index(header) + 1].id
            }
        };
        self.scan();
        self.spots.iter().find(|s| s.line == tank).map(|s| s.thing.key)
    }

    pub fn shift(&mut self, key: Key, to: Vec2) {
        let to = whole(to);
        let Some(s) = self.spot(key) else { return };
        if !to.is_finite() || s.thing.at == to { return; }
        if s.thing.what == What::Wingman { self.shift_wingman(s.line, to); }
        else { let lines = self.section_at(s.line); self.set_line(lines, &["Coords", "Location", "Base"], Some(format!("Coords={}", place(to))), None); }
        self.scan();
    }

    /// Turns it to face this way, in the file's degrees. Only buildings and the
    /// pilot have a heading in the file; others stay as they are.
    pub fn turn(&mut self, key: Key, dir: f32) {
        let Some(s) = self.spot(key) else { return };
        if !matches!(s.thing.what, What::Pilot | What::Building) || !dir.is_finite() { return; }
        let dir = dir.round().rem_euclid(360.0);
        if dir == s.thing.dir.rem_euclid(360.0) { return; }
        let lines = self.section_at(s.line);
        // The original leaves it out when it's nothing, and puts it before the kind.
        let before = if s.thing.what == What::Building { Some("Type") } else { Some("Tank") };
        self.set_line(lines, &["Dir"], (dir != 0.0).then(|| format!("Dir={dir}")), before);
        self.scan();
    }

    pub fn mark(&mut self, key: Key, target: bool) {
        let Some(s) = self.spot(key) else { return };
        if !matches!(s.thing.what, What::Tank | What::Building) || s.thing.target == target { return; }
        let lines = self.section_at(s.line);
        let end = self.last(&lines) + 1;
        self.set_line(lines.start..end, &["Target"], target.then(|| "Target=1".into()), None);
        self.scan();
    }

    /// False for the pilot, who has to stay.
    pub fn remove(&mut self, key: Key) -> bool {
        let Some(s) = self.spot(key) else { return false };
        match s.thing.what {
            What::Pilot => return false,
            What::Building => { let lines = self.section_at(s.line); self.cut(lines); }
            What::Wingman => self.remove_wingman(s.line),
            What::Tank => {
                let lines = self.section_at(s.line);
                let tanks = self.tanks(lines.clone());
                let mut rank = s.rank;
                let Some(&(kind, count, amount)) = tanks.iter().find(|t| if rank < t.2 { true } else { rank -= t.2; false }) else { return false };
                if tanks.iter().map(|t| t.2).sum::<usize>() <= 1 { self.cut(lines); }
                else if amount > 1 && let Some(n) = count { self.set(n, &format!("Number={}", amount - 1)); }
                else {
                    // One of several kinds goes, with its count and the gap before it.
                    if let Some(n) = count { self.lines.remove(n); }
                    self.lines.remove(kind);
                    if kind > 0 && self.lines[kind - 1].text.trim().is_empty() && self.lines.get(kind).is_none_or(|l| l.text.trim().is_empty()) { self.lines.remove(kind - 1); }
                }
                // Those after it in the group move up, and keep their keys.
                self.keys.remove(&(s.line, s.rank));
                let mut i = s.rank + 1;
                while let Some(k) = self.keys.remove(&(s.line, i)) { self.keys.insert((s.line, i - 1), k); i += 1; }
            }
        }
        self.scan();
        true
    }

    pub fn pilot(&self) -> (u8, String) { self.spots.first().map_or((0, "UTB".into()), |s| (s.thing.team, s.thing.kind.clone())) }
    /// Wingmen go over to the new side in the tanks they have, as in the original.
    pub fn set_pilot(&mut self, team: u8, kind: &str) {
        let (was, tank) = self.pilot();
        let Some(header) = self.spots.first().map(|s| s.line) else { return };
        if kind != tank { let lines = self.section_at(header); self.set_line(lines, &["Tank"], Some(format!("Tank={kind}")), None); }
        if team.min(2) != was { let lines = self.section_at(header); self.set_line(lines, &["Federation"], Some(format!("Federation={}", team.min(2))), None); }
        self.scan();
    }

    pub fn rules(&self, team: u8) -> Rules {
        let all = self.sections();
        let mut description = String::new();
        if let Some(s) = all.iter().find(|s| s.kind == "Description") {
            for l in self.lines[s.lines.start + 1..s.lines.end].iter().filter_map(Line::content) { description.push_str(quoted(l)); }
        }
        let mut r = Rules { description: unescape(&description), disclose_targets: true, ..Default::default() };
        // A side that isn't there yet starts with what the others have.
        let of = |s: &&Section| s.kind == "Federation" && side(&s.name) == team.min(2);
        if let Some(s) = all.iter().rfind(of).or_else(|| all.iter().rfind(|s| s.kind == "Federation")) {
            let num = |k: &str| number(self.get(s.lines.clone(), k));
            let yes = |k: &str| num(k).is_some_and(|v| v != 0.0);
            (r.disclose_targets, r.disclose_buildings, r.disclose_vehicles) = (num("DiscloseTargets") != Some(0.0), yes("DiscloseInstallations"), yes("DiscloseVehicles"));
            r.regen_tanks = yes("RegenerateTanks");
            r.regen_buildings = num("InstallationRegenTime").filter(|t| *t >= 0.0);
        }
        r
    }

    pub fn set_rules(&mut self, team: u8, r: &Rules) {
        let (team, old) = (team.min(2), self.rules(team));
        if r.description != old.description { self.describe(&r.description); }
        let flag = |v: bool| if v { "1" } else { "0" }.to_string();
        let keys = [
            ("DiscloseTargets", r.disclose_targets != old.disclose_targets, flag(r.disclose_targets)),
            ("DiscloseInstallations", r.disclose_buildings != old.disclose_buildings, flag(r.disclose_buildings)),
            ("DiscloseVehicles", r.disclose_vehicles != old.disclose_vehicles, flag(r.disclose_vehicles)),
            ("RegenerateTanks", r.regen_tanks != old.regen_tanks, flag(r.regen_tanks)),
            ("InstallationRegenTime", r.regen_buildings != old.regen_buildings, r.regen_buildings.map_or("-1".into(), |t| format!("{}", t.max(0.0)))),
        ];
        for (k, differs, v) in keys {
            if !differs { continue; }
            if !self.sections().iter().any(|s| s.kind == "Federation" && side(&s.name) == team) { self.add_federation(team); }
            let Some(s) = self.sections().into_iter().rfind(|s| s.kind == "Federation" && side(&s.name) == team) else { continue };
            self.set_line(s.lines, &[k], Some(format!("{k}={v}")), None);
        }
        self.scan();
    }

    /// Whether anything was changed since it was opened or saved.
    pub fn changed(&self) -> bool { self.changed }
    pub fn saved(&mut self) { (self.saved, self.changed) = (self.bytes(), false); }

    fn sections(&self) -> Vec<Section> {
        let mut out: Vec<Section> = vec![];
        for (i, l) in self.lines.iter().enumerate() {
            let Some(h) = l.content().and_then(|l| l.strip_prefix('#')) else { continue };
            let (k, n) = h.split_once(' ').unwrap_or((h, ""));
            if let Some(s) = out.last_mut() { s.lines.end = i; }
            out.push(Section { kind: k.trim().into(), name: n.trim().into(), lines: i..self.lines.len() });
        }
        out
    }
    fn index(&self, id: u32) -> usize { self.lines.iter().position(|l| l.id == id).unwrap_or(0) }
    /// The lines of the section that starts here, up to the next one.
    fn section_at(&self, header: u32) -> Range<usize> {
        let at = self.index(header);
        let end = (at + 1..self.lines.len()).find(|&i| self.lines[i].content().is_some_and(|l| l.starts_with('#'))).unwrap_or(self.lines.len());
        at..end
    }
    /// The last line in these that says something.
    fn last(&self, lines: &Range<usize>) -> usize { lines.clone().rev().find(|&i| self.lines[i].content().is_some()).unwrap_or(lines.start) }
    fn get(&self, lines: Range<usize>, key: &str) -> Option<&str> { self.lines[lines].iter().filter_map(Line::pair).find(|p| p.0 == key).map(|p| p.1) }
    fn ending(&self) -> &'static str { if self.lines.first().is_some_and(|l| l.text.ends_with('\n') && !l.text.ends_with("\r\n")) { "\n" } else { "\r\n" } }
    fn set(&mut self, i: usize, text: &str) {
        let old = &self.lines[i].text;
        self.lines[i].text = format!("{text}{}", &old[old.trim_end_matches(['\r', '\n']).len()..]);
    }
    fn insert(&mut self, at: usize, texts: Vec<String>) {
        let end = self.ending();
        if at > 0 && !self.lines[at - 1].text.ends_with('\n') { self.lines[at - 1].text.push_str(end); }
        for (i, t) in texts.into_iter().enumerate() {
            self.lines.insert(at + i, Line { id: self.ids, text: t + end });
            self.ids += 1;
        }
    }
    /// Puts a section, or a wingman, before this line with blank lines about it,
    /// and gives the number of its first line.
    fn add_block(&mut self, at: usize, mut block: Vec<String>) -> u32 {
        let before = at > 0 && !self.lines[at - 1].text.trim().is_empty();
        if before { block.insert(0, String::new()); }
        if self.lines.get(at).is_some_and(|l| !l.text.trim().is_empty()) { block.push(String::new()); }
        self.insert(at, block);
        self.lines[at + before as usize].id
    }
    /// Takes out what these lines say, and the blank lines after it.
    fn cut(&mut self, lines: Range<usize>) {
        let mut end = self.last(&lines) + 1;
        while self.lines.get(end).is_some_and(|l| l.text.trim().is_empty()) { end += 1; }
        self.lines.drain(lines.start..end);
    }
    /// Makes the first line with one of these keys read so, and takes out any
    /// others, or all of them when there's nothing to say. A new line goes before
    /// the key named, or else after the last line.
    fn set_line(&mut self, lines: Range<usize>, keys: &[&str], text: Option<String>, before: Option<&str>) {
        let has = |d: &Self, i: usize, keys: &[&str]| d.lines[i].pair().is_some_and(|p| keys.contains(&p.0));
        // The first key is the one that counts, when there are several.
        let found: Vec<usize> = keys.iter().flat_map(|&k| { let d = &*self; lines.clone().filter(move |&i| has(d, i, &[k])) }).collect();
        let kept = found.first().copied().filter(|_| text.is_some());
        if let (Some(i), Some(t)) = (kept, &text) { self.set(i, t); }
        let mut gone: Vec<usize> = found.into_iter().filter(|&i| Some(i) != kept).collect();
        gone.sort_unstable();
        for &i in gone.iter().rev() { self.lines.remove(i); }
        if kept.is_none() && let Some(t) = text {
            let end = lines.end - gone.len();
            let at = before.and_then(|k| (lines.start..end).find(|&i| has(self, i, &[k]))).unwrap_or_else(|| self.last(&(lines.start..end)) + 1);
            self.insert(at, vec![t]);
        }
    }

    fn add_federation(&mut self, team: u8) {
        let r = self.rules(team);
        let all = self.sections();
        // Before the next side, or else before what follows the sides.
        let next = all.iter().position(|s| s.kind == "Federation" && side(&s.name) > team).or_else(|| {
            let from = all.iter().rposition(|s| s.kind == "Federation").or_else(|| all.iter().position(|s| s.kind == "Player")).unwrap_or(0);
            (from..all.len()).find(|&i| matches!(all[i].kind.as_str(), "Path" | "Location" | "Savegame") && i > from)
        });
        let after = match next { Some(i) if i > 0 => self.last(&all[i - 1].lines) + 1, Some(_) => 0, None => self.lines.len() };
        let mut block = vec![format!("#Federation {team}")];
        block.extend(FEDERATION.map(String::from));
        let flag = |v: bool| if v { "1" } else { "0" };
        (block[1], block[2], block[3], block[4]) = (format!("DiscloseTargets={}", flag(r.disclose_targets)), format!("DiscloseInstallations={}", flag(r.disclose_buildings)), format!("DiscloseVehicles={}", flag(r.disclose_vehicles)), format!("RegenerateTanks={}", flag(r.regen_tanks)));
        if let Some(t) = r.regen_buildings { block[6] = format!("InstallationRegenTime={t}"); }
        block.extend(["".into(), "#TOC".into()]);
        block.extend(TOC.map(String::from));
        self.add_block(after, block);
    }

    fn describe(&mut self, text: &str) {
        let text = wrap(text);
        let Some(s) = self.sections().into_iter().find(|s| s.kind == "Description") else {
            let mut block = vec!["#Description".to_string()];
            block.extend(text);
            self.add_block(0, block);
            return;
        };
        let old: Vec<usize> = (s.lines.start + 1..s.lines.end).filter(|&i| self.lines[i].content().is_some()).collect();
        let at = old.first().copied().unwrap_or(s.lines.start + 1);
        for &i in old.iter().rev() { self.lines.remove(i); }
        self.insert(at, text);
    }

    /// A name for a place of our own that nothing else has.
    fn add_location(&mut self, at: Vec2) -> String {
        let all = self.sections();
        let name = (1..).map(|n| format!("Wingman-{n}")).find(|n| !all.iter().any(|s| s.name.eq_ignore_ascii_case(n)) && !self.named(n, None)).unwrap_or_default();
        let after = all.iter().rfind(|s| s.kind == "Location").map(|s| self.last(&s.lines) + 1)
            .or_else(|| all.iter().position(|s| s.kind == "Player").filter(|&i| i > 0).map(|i| self.last(&all[i - 1].lines) + 1))
            .unwrap_or(self.lines.len());
        self.add_block(after, vec![format!("#Location {name}"), place(at)]);
        name
    }
    /// Whether any line, but for the place's own heading and this one, names it.
    fn named(&self, name: &str, but: Option<usize>) -> bool {
        self.lines.iter().enumerate().filter(|(i, _)| Some(*i) != but).filter_map(|(_, l)| l.content())
            .filter(|l| !l.strip_prefix('#').is_some_and(|h| h.starts_with("Location")))
            .any(|l| l.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-')).any(|w| w == name))
    }
    /// The `Location=` of a wingman, if it's one that we made and only they use.
    fn own_location(&self, lines: Range<usize>) -> Option<Section> {
        let (i, name) = lines.rev().find_map(|i| self.lines[i].pair().filter(|p| p.0 == "Location").map(|p| (i, p.1)))?;
        if !name.starts_with("Wingman-") || self.named(name, Some(i)) { return None; }
        self.sections().into_iter().find(|s| s.kind == "Location" && s.name == name)
    }
    /// A wingman's lines: from its `Tank=` to the next one.
    fn wingman(&self, tank: u32) -> Range<usize> {
        let at = self.index(tank);
        let end = (at + 1..self.lines.len()).find(|&i| self.lines[i].content().is_some_and(|l| l.starts_with('#')) || self.lines[i].pair().is_some_and(|p| p.0 == "Tank")).unwrap_or(self.lines.len());
        at..end
    }
    /// The original takes no `Coords=` here, so a wingman gets a place by name.
    fn shift_wingman(&mut self, tank: u32, to: Vec2) {
        let lines = self.wingman(tank);
        if let Some(s) = self.own_location(lines)
            && let Some(i) = (s.lines.start + 1..s.lines.end).find(|&i| self.lines[i].content().is_some()) {
            self.set(i, &place(to));
            return;
        }
        let name = self.add_location(to);
        let lines = self.wingman(tank);
        self.set_line(lines, &["Location"], Some(format!("Location={name}")), None);
    }
    fn remove_wingman(&mut self, tank: u32) {
        let lines = self.wingman(tank);
        let own = self.own_location(lines.clone()).map(|s| self.lines[s.lines.start].id);
        self.cut(lines);
        if let Some(header) = own { let lines = self.section_at(header); self.cut(lines); }
        // Nor is an empty heading left behind.
        if let Some(s) = self.sections().into_iter().find(|s| s.kind == "Wingmen")
            && self.last(&s.lines) == s.lines.start { self.cut(s.lines); }
    }

    /// The kinds of tank in a group: the line of each, that of its count, and how
    /// many of it there are.
    fn tanks(&self, lines: Range<usize>) -> Vec<(usize, Option<usize>, usize)> {
        let mut out = vec![];
        let mut kind = None;
        for i in lines {
            match self.lines[i].pair() {
                Some(("TankType" | "TruckType", _)) => if let Some(k) = kind.replace(i) { out.push((k, None, 1)) },
                Some(("Number", v)) => if let Some(k) = kind.take() { out.push((k, Some(i), v.trim().parse().unwrap_or(1).min(64))) },
                _ => {}
            }
        }
        if let Some(k) = kind { out.push((k, None, 1)); }
        out
    }

    /// Reads what is on the map, as `Scenario::parse` does.
    fn scan(&mut self) {
        let all = self.sections();
        let find = |k: &str| all.iter().find(|s| s.kind == k);
        let locations: Vec<(&str, Vec2)> = all.iter().filter(|s| s.kind == "Location")
            .filter_map(|s| Some((s.name.as_str(), coords(self.lines[s.lines.start + 1..s.lines.end].iter().find_map(Line::content)?)?))).collect();
        let location = |n: &str| locations.iter().find(|l| l.0 == n).map(|l| l.1);
        let at = |s: &Section| self.get(s.lines.clone(), "Coords").and_then(coords).or_else(|| location(self.get(s.lines.clone(), "Location")?));
        let text = |s: &Section, k: &str| self.get(s.lines.clone(), k).map(str::to_string);
        let num = |s: &Section, k: &str| number(self.get(s.lines.clone(), k));
        let yes = |s: &Section, k: &str| num(s, k).is_some_and(|v| v != 0.0);
        let thing = |what, kind: String, team, at, dir, target| Thing { key: 0, what, kind, team, at, dir, target };
        let mut out: Vec<Spot> = vec![];
        let mut team = 0;
        if let Some(p) = find("Player") {
            let pilot = thing(What::Pilot, text(p, "Tank").unwrap_or("UTB".into()), num(p, "Federation").unwrap_or(0.0) as u8, at(p).unwrap_or_default(), num(p, "Dir").unwrap_or(0.0), false);
            out.push(Spot { line: self.lines[p.lines.start].id, rank: 0, thing: pilot.clone() });
            if let Some(w) = find("Wingmen") {
                let mut n = 0;
                for i in w.lines.clone() {
                    match self.lines[i].pair() {
                        Some(("Tank", v)) => {
                            n += 1;
                            out.push(Spot { line: self.lines[i].id, rank: 0, thing: thing(What::Wingman, v.into(), pilot.team, pilot.at + vec2(2000.0 * n as f32, 0.0), 0.0, false) });
                        }
                        Some(("Location", v)) => if n > 0 && let (Some(u), Some(l)) = (out.last_mut(), location(v)) { u.thing.at = l },
                        _ => {}
                    }
                }
            }
        }
        for s in &all {
            let line = self.lines[s.lines.start].id;
            match s.kind.as_str() {
                "Federation" => team = side(&s.name),
                "Installation" => if let (Some(at), Some(kind)) = (at(s), text(s, "Type")) {
                    out.push(Spot { line, rank: 0, thing: thing(What::Building, kind, team, at, num(s, "Dir").unwrap_or(0.0), yes(s, "Target")) });
                },
                "VehicleGroup" => {
                    // One inside a base is shown where the base is.
                    let base = || self.get(s.lines.clone(), "Base").map(|b| all.iter().find(|x| x.kind == "Installation" && x.name == b).and_then(at).unwrap_or_default());
                    let Some(at) = at(s).or_else(base) else { continue };
                    let mut rank = 0;
                    for (k, _, amount) in self.tanks(s.lines.clone()) {
                        let kind = self.lines[k].pair().map_or("", |p| p.1);
                        for _ in 0..amount {
                            out.push(Spot { line, rank, thing: thing(What::Tank, kind.into(), team, at, 0.0, yes(s, "Target")) });
                            rank += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        for s in &mut out {
            s.thing.key = *self.keys.entry((s.line, s.rank)).or_insert_with(|| { self.given += 1; self.given - 1 });
        }
        self.spots = out;
        self.changed = self.bytes() != self.saved;
    }
    fn spot(&self, key: Key) -> Option<Spot> { self.spots.iter().find(|s| s.thing.key == key).cloned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Written for this test; not taken from the game.
    const TEXT: &str = "// kept\r\n#Description\r\n\"Old \"\r\n\"words.\\nMore.\"\r\n\r\n#Map\r\nTerrain=rock.dat\r\nSky=rock.sky\r\n\r\n#Location Start\r\n100,200\r\n\r\n#Player\r\nLocation=Start\r\nTank=UTB\r\nFederation=0\r\n\r\n#Wingmen\r\nTank=UTH\r\nName=\"A\"\r\n\r\nTank=UTB\r\nLocation=Start\r\n\r\n#Federation 0\r\nRegenerateTanks=1\r\n\r\n#TOC\r\nPatrol=5\r\nTrigger=T\r\n\r\n#Installation Gun\r\n\tCoords = 5,6\r\n\tType=UTurret\r\n\r\n#VehicleGroup Pack\r\nBase=Gun\r\nAILevel=2\r\n\r\nTankType=MTB\r\nNumber=2\r\n\r\nTruckType=Jeep\r\nNumber=1\r\n\r\n// banner\r\n#Path P\r\n1,2";

    fn draft() -> Draft { Draft::parse(TEXT.as_bytes()).unwrap() }
    fn text(d: &Draft) -> String { d.bytes().iter().map(|&b| b as char).collect() }
    /// What the draft shows is what the game would read back.
    fn agrees(d: &Draft) {
        let (s, t) = (Scenario::parse(&d.bytes()).unwrap(), d.things());
        assert_eq!(t.len(), s.units.len() + 1);
        assert_eq!((t[0].at, t[0].dir, t[0].team, &t[0].kind), (s.player.pos, s.player.dir, s.player.team, &s.player.kind));
        for (t, u) in t[1..].iter().zip(&s.units) {
            let what = if u.wingman { What::Wingman } else if u.building { What::Building } else { What::Tank };
            let at = u.base.as_ref().map_or(u.pos, |b| s.units.iter().find(|x| x.building && &x.name == b).map_or(Vec2::ZERO, |x| x.pos));
            assert_eq!((t.what, &t.kind, t.team, t.at, t.dir, t.target), (what, &u.kind, u.team, at, u.dir, u.target));
        }
    }
    fn of(d: &Draft, what: What) -> Vec<Thing> { d.things().into_iter().filter(|t| t.what == what).collect() }

    #[test]
    fn keeps_every_byte() {
        for t in [TEXT.to_string(), TEXT.replace("\r\n", "\n"), format!("{TEXT}\r\n\r\n\t// \u{e9}\r")] {
            let data: Vec<u8> = t.chars().map(|c| c as u8).collect();
            let d = Draft::parse(&data).unwrap();
            assert_eq!(d.bytes(), data);
            assert!(!d.changed());
            agrees(&d);
        }
        assert!(Draft::parse(b"#Map").is_err());
    }

    #[test]
    fn edits_touch_only_their_own_lines() {
        let mut d = draft();
        let (pilot, gun) = (of(&d, What::Pilot)[0].key, of(&d, What::Building)[0].key);
        d.shift(gun, vec2(7.4, -8.0));
        d.turn(gun, -90.0);
        d.mark(gun, true);
        assert!(text(&d).contains("#Installation Gun\r\nCoords=7,-8\r\nDir=270\r\n\tType=UTurret\r\nTarget=1\r\n\r\n#Vehicle"));
        agrees(&d);
        d.shift(gun, vec2(5.0, 6.0));
        d.turn(gun, 0.0);
        d.mark(gun, false);
        assert_eq!(text(&d), TEXT.replace("\tCoords = 5,6", "Coords=5,6"));
        d.saved();
        d.shift(pilot, vec2(1.0, 2.0));
        assert!(d.changed() && text(&d).contains("#Location Start\r\n100,200") && text(&d).contains("#Player\r\nCoords=1,2\r\nTank=UTB"));
        d.turn(pilot, 45.0);
        assert!(text(&d).contains("Coords=1,2\r\nDir=45\r\nTank=UTB"));
        assert!(!d.remove(pilot));
        agrees(&d);
    }

    #[test]
    fn groups_stay_together() {
        let mut d = draft();
        let tanks = of(&d, What::Tank);
        assert_eq!(tanks.iter().map(|t| (t.kind.as_str(), t.at)).collect::<Vec<_>>(), [("MTB", vec2(5.0, 6.0)), ("MTB", vec2(5.0, 6.0)), ("Jeep", vec2(5.0, 6.0))]);
        d.shift(tanks[1].key, vec2(9.0, 9.0));
        d.mark(tanks[2].key, true);
        d.turn(tanks[0].key, 90.0);
        assert!(text(&d).contains("#VehicleGroup Pack\r\nCoords=9,9\r\nAILevel=2\r\n") && !text(&d).contains("Base="));
        assert!(of(&d, What::Tank).iter().all(|t| t.at == vec2(9.0, 9.0) && t.target && t.dir == 0.0));
        agrees(&d);
        assert!(d.remove(tanks[0].key));
        assert_eq!(of(&d, What::Tank).iter().map(|t| t.key).collect::<Vec<_>>(), [tanks[1].key, tanks[2].key]);
        assert!(text(&d).contains("TankType=MTB\r\nNumber=1\r\n"));
        assert!(d.remove(tanks[1].key));
        assert!(text(&d).contains("AILevel=2\r\n\r\nTruckType=Jeep\r\nNumber=1\r\nTarget=1\r\n"), "{}", text(&d));
        agrees(&d);
        assert!(d.remove(tanks[2].key));
        assert!(!text(&d).contains("Pack") && text(&d).contains("\tType=UTurret\r\n\r\n// banner"));
        agrees(&d);
    }

    #[test]
    fn adds_as_the_original_does() {
        let mut d = draft();
        let gun = d.add("MTurret", 1, vec2(3.0, 4.0));
        let tank = d.add("MTB", 1, vec2(5.0, 4.0));
        let jeep = d.add("Jeep", 0, vec2(5.0, 4.0));
        let t = text(&d);
        assert!(t.contains("Number=1\r\n\r\n#VehicleGroup Jeep-2\r\nCoords=5,4\r\nAILevel=0\r\n\r\nTruckType=Jeep\r\nNumber=1\r\n\r\n#Federation 1\r\nDiscloseTargets=1\r\n"), "{t}");
        assert!(t.contains("RegenerateTanks=1\r\nEndIfDefeated=0\r\nInstallationRegenTime=-1\r\n\r\n#TOC\r\nIdle=1\r\n"));
        assert!(t.contains("AttackCpuOverpower=130\r\n\r\n#Installation MTurret-1\r\nCoords=3,4\r\nType=MTurret\r\n\r\n#VehicleGroup MTB-1\r\n"), "{t}");
        assert!(t.ends_with("// banner\r\n#Path P\r\n1,2"));
        agrees(&d);
        for k in [jeep, tank, gun] { assert!(d.remove(k)); }
        agrees(&d);
        assert_eq!(of(&d, What::Tank).len(), 3);
    }

    #[test]
    fn wingmen_move_by_places_of_their_own() {
        let mut d = draft();
        let w = of(&d, What::Wingman);
        d.shift(w[0].key, vec2(10.0, 20.0));
        d.shift(w[1].key, vec2(30.0, 40.0));
        let t = text(&d);
        assert!(t.contains("#Location Start\r\n100,200\r\n\r\n#Location Wingman-1\r\n10,20\r\n\r\n#Location Wingman-2\r\n30,40\r\n\r\n#Player"), "{t}");
        assert!(t.contains("Name=\"A\"\r\nLocation=Wingman-1\r\n\r\nTank=UTB\r\nLocation=Wingman-2\r\n"));
        d.shift(w[0].key, vec2(11.0, 21.0));
        assert!(text(&d).contains("#Location Wingman-1\r\n11,21") && !text(&d).contains("Wingman-3"));
        agrees(&d);
        let more: Vec<Key> = (0..3).map(|i| d.add_wingman("UTD", vec2(i as f32, 1.0)).unwrap()).collect();
        assert_eq!(d.add_wingman("UTD", Vec2::ZERO), None);
        agrees(&d);
        for k in more.into_iter().chain([w[1].key]) { assert!(d.remove(k)); }
        assert!(!text(&d).contains("Wingman-2") && text(&d).contains("Wingman-1"));
        assert!(d.remove(w[0].key));
        assert!(!text(&d).contains("#Wingmen") && !text(&d).contains("Wingman-"));
        agrees(&d);
        // One where it would be anyway needs no place.
        d.add_wingman("UTH", vec2(2100.0, 200.0)).unwrap();
        assert!(text(&d).contains("#Wingmen\r\nTank=UTH\r\nAILevel=0\r\n\r\n#Federation") && !text(&d).contains("Wingman-"));
        agrees(&d);
    }

    #[test]
    fn side_and_options() {
        let mut d = draft();
        d.set_pilot(2, "TTB1");
        assert_eq!((d.pilot(), of(&d, What::Wingman)[0].team, of(&d, What::Wingman)[0].kind.as_str()), ((2, "TTB1".into()), 2, "UTH"));
        agrees(&d);
        d.set_pilot(0, "UTB");
        assert!(!d.changed());
        let old = d.rules(0);
        assert_eq!((old.description.as_str(), old.regen_tanks, old.regen_buildings), ("Old words.\nMore.", true, None));
        d.set_rules(0, &old);
        d.set_rules(2, &d.rules(2));
        assert!(!d.changed());
        d.set_rules(0, &Rules { disclose_vehicles: true, regen_buildings: Some(60.0), ..old.clone() });
        assert_eq!(text(&d), TEXT.replace("RegenerateTanks=1\r\n", "RegenerateTanks=1\r\nDiscloseVehicles=1\r\nInstallationRegenTime=60\r\n"));
        let long = format!("Say \"go\" \\ \u{2014} \u{e9}\u{4e00}\n{}{}", "word ".repeat(30), "x".repeat(150));
        d.set_rules(0, &Rules { description: long, ..d.rules(0) });
        assert_eq!(d.rules(0).description, format!("Say \"go\"  - \u{e9}?\n{}{}", "word ".repeat(30), "x".repeat(150)));
        let t = text(&d);
        assert!(t.starts_with("// kept\r\n#Description\r\n\"Say \\\"go\\\"  - \u{e9}?\\nword "), "{t}");
        assert!(t.split("#Map").next().unwrap().lines().skip(2).all(|l| l.chars().count() <= WIDTH + 2), "{t}");
        assert_eq!(Scenario::parse(&d.bytes()).unwrap().federations[0].regen_buildings, Some(60.0));
    }

    #[test]
    fn damaged_files_do_no_harm() {
        for n in 0..TEXT.len() {
            for t in [TEXT[..n].to_string(), format!("{}{}", &TEXT[..n / 2], &TEXT[n..])] {
                let Ok(mut d) = Draft::parse(t.as_bytes()) else { continue };
                for thing in d.things() {
                    d.shift(thing.key, vec2(1.0, f32::NAN));
                    d.shift(thing.key, vec2(1.0, 1.0));
                    d.turn(thing.key, 10.0);
                    d.mark(thing.key, true);
                    d.remove(thing.key);
                }
                d.add("UTB", 2, Vec2::ONE);
                d.add_wingman("UTB", Vec2::ONE);
                d.set_rules(1, &Rules::default());
                d.set_pilot(1, "MTB");
                d.bytes();
            }
        }
    }
}
