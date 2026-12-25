//! Fills in the figures on the game's own pages: the summary during a battle and
//! the report after it.
use crate::pages::{Inserts, plain};
use thunder_brigade::{assets::{page::Book, scenario::{Bonus, Scenario}}, sim::{DIFFICULTIES, Outcome, Score, Tally, World}};

pub const SIDES: [&str; 3] = ["United", "Halon", "Earth"];

fn clock(t: f32) -> String { format!("{}:{:02}", t as u32 / 60, t as u32 % 60) }
fn of(n: (u32, u32)) -> String { format!("{} of {}", n.0, n.1) }

/// Which sides have anything in a mission.
pub fn sides(s: &Scenario) -> Vec<usize> { (0..3).filter(|&t| std::iter::once(&s.player).chain(&s.units).any(|u| u.team as usize == t)).collect() }

/// What a summary says of a mission as it begins: its text, what each side has
/// and the rules.
pub fn figures(book: &Book, s: &Scenario) -> Inserts {
    let here = sides(s);
    let units = || std::iter::once(&s.player).chain(&s.units).filter(|u| !u.destroyed && !u.decorative);
    let tank = |k: &str| matches!(k.get(1..3), Some("TS" | "TB" | "TH" | "TD")) && !k.starts_with("Tr") && k.len() <= 5;
    // Columns are as many as there are sides.
    let count = |want: &dyn Fn(&str, bool) -> bool| here.iter().map(|&t| units().filter(|u| u.team as usize == t && want(&u.kind, u.building)).count().to_string()).collect::<Vec<_>>().join("\t");
    let class = |c: &'static str| count(&move |k, b| !b && tank(k) && k.get(1..3) == Some(c));
    let built = |ends: &'static [&'static str]| count(&move |k, b| b && ends.iter().any(|e| k.ends_with(e)));
    let targets = here.iter().map(|&t| units().filter(|u| u.team as usize == t && u.target).count().to_string()).collect::<Vec<_>>().join("\t");
    // The original always shows the United System's settings here, and has
    // targets disclosed for a side that isn't there.
    let u = &s.federations[0];
    let on = |v: bool| if v { "On" } else { "Off" }.to_string();
    let regen = match u.regen_buildings { None => "Off".into(), Some(t) if t < 1.0 => "Instant".into(), Some(t) if t < 60.0 => format!("{t:.0} sec"), Some(t) => format!("{} min", t as u32 / 60) };
    let mut all = Inserts::new();
    all.insert(1, book.text(&s.description));
    let mut put = |n: i32, t: String| { all.insert(n, plain(&t)); };
    put(30, here.iter().map(|&t| SIDES[t]).collect::<Vec<_>>().join("\t"));
    for (n, t) in [(2, targets), (3, count(&|k, b| !b && tank(k))), (4, class("TS")), (5, class("TB")), (6, class("TH")), (7, class("TD")), (8, count(&|_, b| b)), (9, built(&["Depot", "Spaceship"])), (10, built(&["Sensor"])), (11, built(&["Turret"])), (12, built(&["Launcher"]))] { put(n, t); }
    for (n, t) in [(13, on(u.disclose_targets || !here.contains(&0))), (14, on(u.disclose_buildings)), (15, on(u.disclose_vehicles)), (16, regen), (17, on(u.regen_tanks))] { put(n, t); }
    all
}

/// The summary's pages: the mission's text, for single scenarios what each side
/// has, and how it goes so far.
pub fn summary(book: &Book, w: &World, campaign: bool) -> Inserts {
    let mut all = figures(book, &w.mission);
    let mut put = |n: i32, t: String| { all.insert(n, plain(&t)); };
    let r = w.score();
    put(18, clock(w.time));
    let other = |t: Tally| if t.destroyed.1 + t.lost.1 == 0 { String::new() } else { format!("Other Vehicles\t\r{}\t\r{}\n", of(t.destroyed), of(t.lost)) };
    if campaign { put(21, other(r.vehicles)); } else { put(19, of(r.targets.destroyed)); put(21, of(r.targets.lost)); }
    for (n, t) in [(20, of(r.tanks.destroyed)), (22, of(r.tanks.lost)), (23, of(r.buildings.destroyed)), (24, of(r.buildings.lost))] { put(n, t); }
    if r.wingmen.lost.1 > 0 { put(25, format!("Wingmen\t\t\r{}\n", of(r.wingmen.lost))); }
    all
}

/// What the report needs besides the battle.
#[derive(Default)]
pub struct Extra { pub why: String, pub pilot: Option<f32>, pub best: Option<f32> }

/// The page for how a battle ended, and its figures.
pub fn after(w: &World, campaign: bool, r: &Score, x: &Extra) -> (&'static str, Inserts) {
    let won = w.outcome == Outcome::Won;
    let page = match (campaign, won) { (true, true) => "CampaignCompleted", (true, _) => "CampaignFailed", (_, true) => "ScenarioCompleted", _ => "ScenarioFailed" };
    let mut all = Inserts::new();
    let mut put = |n: i32, t: String| { all.insert(n, plain(&t)); };
    let whole = |v: f32| format!("{}", v as i32);
    for (n, t) in [(1, r.targets), (2, r.tanks), (3, r.buildings)] { put(n, of(t.destroyed)); if n > 1 || !campaign { put(n + 3, of(t.lost)); } put(n + 7, whole(t.rating)); }
    put(7, clock(r.time));
    if campaign {
        let t = r.vehicles;
        put(4, if t.destroyed.1 + t.lost.1 == 0 { String::new() } else if won { format!("Other Vehicles\t\t\r{}\t\r{}\t\r{}\n", of(t.destroyed), of(t.lost), whole(t.rating)) } else { format!("Other Vehicles\t\t\r{}\t\r{}\n", of(t.destroyed), of(t.lost)) });
    }
    if r.wingmen.lost.1 > 0 { put(30, if won { format!("Wingmen\t\t\t\r{}\t\r{}\n", of(r.wingmen.lost), whole(r.wingmen.rating)) } else { format!("Wingmen\t\t\t\r{}\n", of(r.wingmen.lost)) }); }
    if r.difficulty != 0.0 { put(11, format!("Bonus for \"{}\" difficulty level ({}%)\r{}\n", DIFFICULTIES[w.difficulty], w.difficulty * 50, whole(r.difficulty))); }
    if r.saving != 0.0 { put(12, if w.saves == 0 { format!("Bonus for not saving ({}%)\r{}\n", 50, whole(r.saving)) } else { format!("Bonus for saving once ({}%)\r{}\n", 25, whole(r.saving)) }); }
    put(13, whole(r.total));
    if let Some(b) = x.best { put(14, format!("Current Top Rating\r{}\n", whole(b))); }
    if let Some(p) = x.pilot { put(15, whole(p.round())); }
    if !x.why.is_empty() { put(16, format!("{}\n\n", x.why)); }
    (page, all)
}

/// Texts of medals and promotions, as a debriefing's first page takes them in:
/// each has a place there, and what has none joins the first.
pub fn awards(book: &Book, first: &str, awards: &[Bonus]) -> Inserts {
    let texts: Vec<&str> = awards.iter().map(|a| a.text.as_str()).filter(|t| !t.is_empty()).collect();
    let mut all = Inserts::new();
    for (i, t) in texts.iter().enumerate() {
        let i = i as i32;
        let slot = if first.contains(&format!("<usertext={i}>")) { i } else { 0 };
        all.entry(slot).or_default().extend(book.text(t));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunder_brigade::{assets::page::Bit, sim::Standing, terrain::Terrain};
    fn text(i: &Inserts, n: i32) -> String { i.get(&n).into_iter().flatten().map(|b| match b { Bit::Text(t) => t.clone(), Bit::Tab => "|".into(), Bit::Right => ">".into(), Bit::Line => "/".into(), _ => "?".into() }).collect() }
    fn world(more: &str) -> World {
        let s = Scenario::parse(format!("#Description\n\"Go<br>on\"\n#Map\nTerrain=\"a.dat\"\nSky=\"a.sky\"\n#Player\nCoords=0,0\nTank=TTH+\nFederation=2\n#Wingmen\nTank=TTB1\nName=\"A\"\n#Federation 1\nInstallationRegenTime=240\n#Installation Gun\nCoords=9000,9000\nType=MTurret\nTarget=1\n#VehicleGroup T\nCoords=-90000,9000\nTankType=MTD\nNumber=3\nTruckType=Truck\n{more}").as_bytes()).unwrap();
        World::new(Terrain::flat(256), s, 2, Standing::default())
    }
    #[test]
    fn a_summary_counts_both_sides() {
        let i = summary(&Book::default(), &world(""), false);
        assert_eq!([1, 30, 2, 3, 4, 5, 6, 7, 8, 9, 11].map(|n| text(&i, n)), ["Go/on", "Halon|Earth", "1|0", "3|2", "0|0", "0|1", "0|1", "3|0", "1|0", "0|0", "1|0"]);
        // The original shows the first side's settings, whoever fights.
        assert_eq!([13, 14, 16, 17, 18, 19, 25].map(|n| text(&i, n)), ["On", "Off", "Off", "Off", "0:00", "0 of 1", "Wingmen||>0 of 1/"]);
    }
    #[test]
    fn reports_leave_out_what_was_not_there() {
        let mut w = world("");
        w.outcome = Outcome::Won;
        let r = w.score();
        let (page, i) = after(&w, false, &r, &Extra { best: Some(0.0), ..Default::default() });
        assert_eq!((page, text(&i, 14).as_str(), text(&i, 12).starts_with("Bonus for not saving (50%)>"), text(&i, 16).as_str()), ("ScenarioCompleted", "Current Top Rating>0/", true, ""));
        assert!(text(&i, 11).starts_with("Bonus for \"Normal\" difficulty level (100%)>"));
        w.outcome = Outcome::Lost;
        w.saves = 2;
        let (page, i) = after(&w, true, &w.score(), &Extra { why: "All tanks destroyed".into(), ..Default::default() });
        assert_eq!((page, text(&i, 16).as_str(), text(&i, 12).as_str(), text(&i, 30).as_str()), ("CampaignFailed", "All tanks destroyed//", "", "Wingmen|||>0 of 1/"));
        assert!(text(&i, 4).starts_with("Other Vehicles||>0 of 1|>"));
    }
    #[test]
    fn awards_find_their_place() {
        let b = |t: &str| Bonus { text: t.into(), ..Default::default() };
        let all = [b("one "), b(""), b("two ")];
        let i = awards(&Book::default(), "<usertext=0><usertext=1>Done", &all);
        assert_eq!((text(&i, 0), text(&i, 1)), ("one ".into(), "two ".into()));
        assert_eq!(text(&awards(&Book::default(), "Done <usertext=0>", &all), 0), "one two ");
    }
}
