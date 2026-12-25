//! Menus, briefings and campaign progress, drawn with the original's art.
use crate::{Shell, hud::{Pen, wrap}, map, mixer::Audio, render::{Batch, Camera, Renderer, Scene, Layers}};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec4};
use thunder_brigade::{assets::{cach::Archive, scenario::{Page, Scenario}, source::Source, ui::Atlas}, input::PadState, sim::{DIFFICULTIES, Score, Standing}};
use sdl3::{event::{Event as Sdl, WindowEvent}, keyboard::Keycode, mouse::MouseButton};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::Instant};

const TEXT: Vec4 = vec4(0.80, 0.90, 1.0, 0.95);
const PICKED: Vec4 = vec4(1.0, 0.75, 0.05, 1.0);
const DIM: Vec4 = vec4(0.55, 0.68, 0.85, 0.6);
const PANEL: Vec4 = vec4(0.0, 0.03, 0.12, 0.62);

/// The pilot's record, kept between sessions.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Career { pub done: usize, pub ratings: Vec<f32>, pub rank: String, pub medals: Vec<String>, pub difficulty: Option<usize> }

impl Career {
    fn file() -> PathBuf { crate::data_dir().join("campaign.json") }
    /// A damaged file is reported, not silently replaced with a new career.
    pub fn load() -> Result<Self, String> {
        match fs::read(Self::file()) { Ok(d) => serde_json::from_slice(&d).map_err(|e| format!("Your campaign record ({}) can't be read: {e}", Self::file().display())), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()), Err(e) => Err(e.to_string()) }
    }
    pub fn save(&self) -> Result<(), String> {
        let (to, part) = (Self::file(), Self::file().with_extension("part"));
        fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::write(&part, serde_json::to_vec_pretty(self).unwrap())).and_then(|_| fs::rename(&part, &to)).map_err(|e| format!("couldn't save your campaign: {e}"))
    }
    pub fn standing(&self) -> Standing { Standing { rating: self.ratings.iter().fold(0.0, |a, b| a + b) / self.ratings.len().max(1) as f32, rank: self.rank_name().into() } }
    pub fn rank_name(&self) -> &str { if self.rank.is_empty() { "Recruit" } else { &self.rank } }
    /// Records a win. Replaying a mission only ever improves its rating.
    pub fn won(&mut self, mission: usize, s: &Score, awards: &[(String, String, String)]) {
        if mission < self.ratings.len() { self.ratings[mission] = self.ratings[mission].max(s.total); } else if mission == self.ratings.len() { self.ratings.push(s.total); }
        self.done = self.done.max(mission + 1);
        const ORDER: [&str; 8] = ["Recruit", "Private", "Corporal", "Sergeant", "Lieutenant", "Captain", "Major", "Colonel"];
        let at = |r: &str| ORDER.iter().position(|o| o.eq_ignore_ascii_case(r)).unwrap_or(0);
        for (rank, medal, _) in awards {
            if at(rank) > at(self.rank_name()) { self.rank = rank.clone(); }
            if !medal.is_empty() && !self.medals.contains(medal) { self.medals.push(medal.clone()); }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Single, Campaign(usize) }
pub enum Choice { Play { mission: String, kind: Kind, difficulty: usize }, Ended, Quit }

enum At { Main(usize), List { campaign: bool, pick: usize }, Pages { title: String, art: String, pages: Vec<Page>, page: usize, next: Option<(String, Kind)>, map: Option<map::Brief> } }

/// What to open the menus on.
pub enum Start { Main, Brief(String, usize), List(bool), Debrief { title: String, art: String, pages: Vec<Page>, /// After the campaign's final mission.
    last: bool } }

#[derive(Default)]
struct Nav { x: i32, y: i32, ok: bool, back: bool, mouse: Option<Vec2>, click: bool, wheel: i32 }

/// Drops the tags, keeping paragraph breaks.
fn plain(s: &str) -> String {
    let (mut out, mut tag) = (String::new(), None::<String>);
    for c in s.replace("\\n", "\n").replace("\\/", "/").replace("\\\"", "\"").chars() { match (&mut tag, c) {
        (None, '<') => tag = Some(String::new()),
        (Some(t), '>') => { if t.eq_ignore_ascii_case("br") { out.push('\n'); } tag = None; }
        (Some(t), c) => t.push(c),
        (None, c) => out.push(c),
    } }
    out.trim().into()
}

/// The mission's own name, from its path.
pub fn short(path: &str) -> String {
    let n = path.rsplit('/').next().unwrap();
    let mut up = true;
    n.chars().map(|c| { let r = if up { c.to_ascii_uppercase() } else { c }; up = !c.is_alphanumeric(); r }).collect()
}

pub fn briefing(src: &Source, mission: &str) -> Result<(Scenario, Vec<Page>), String> {
    let s = Scenario::parse(&src.read(&format!("{mission}.sce")).map_err(|e| e.to_string())?)?;
    let pages = if s.briefing.is_empty() { vec![Page { text: s.description.clone(), ..Default::default() }] } else { s.briefing.clone() };
    Ok((s, pages))
}

pub fn campaign(src: &Source) -> Vec<String> { src.read("campaign.ini").map(|d| String::from_utf8_lossy(&d).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).map(|l| format!("campaign scenarios/{}", l.to_ascii_lowercase())).collect()).unwrap_or_default() }

pub fn run(sh: &mut Shell, src: &Source, wrapper: &Archive, sound: &Audio, career: &mut Career, start: Start) -> Result<Choice, String> {
    let _gl = sh.context()?;
    let mut r = Renderer::new(sh.gl())?;
    let mut chart = map::Chart::new(&r)?;
    let high = |sh: &Shell| sh.window.size_in_pixels().1.div_ceil(480) as usize;
    let campaign = campaign(src);
    let last = matches!(start, Start::Debrief { last: true, .. });
    let single: Vec<String> = crate::missions(src).into_iter().filter(|m| m.starts_with("single player")).collect();
    let mut at = match start {
        Start::Main => At::Main(0),
        Start::List(c) => At::List { campaign: c, pick: if c { career.done.min(campaign.len().saturating_sub(1)) } else { 0 } },
        Start::Debrief { title, art, pages, .. } => At::Pages { title, art, pages, page: 0, next: None, map: None },
        Start::Brief(mission, n) => { let mut b = brief(src, &mission, Kind::Single)?; if let At::Pages { page, pages, .. } = &mut b { *page = n.min(pages.len() - 1); } b }
    };
    sound.engine(None);
    sound.pause(false);
    sound.music(crate::track(src, 2));
    sh.sdl.mouse().set_relative_mouse_mode(&sh.window, false);
    let mut loaded = (String::new(), 0);
    let mut atlas: Option<Atlas> = None;
    let mut was = sh.read_pad().unwrap_or_default();
    let (mut stick, mut said, mut pad_used, mut frame, mut held) = (0, None::<usize>, false, 0, Instant::now());
    let mut then = Instant::now();
    loop {
        let dt = then.elapsed().as_secs_f32().min(0.1);
        then = Instant::now();
        // One backdrop at a time keeps the picture memory small.
        let art = match &at { At::Main(_) => "MainScreenBackground".to_string(), At::List { .. } => "HoloScreen".into(), At::Pages { art, .. } => art.clone() };
        let s = high(sh);
        if loaded != (art.clone(), s) {
            let art = if wrapper.names.contains_key(&art) { art.clone() } else { "HoloScreen".into() };
            let a = Atlas::pictures(wrapper, &[&art, if matches!(at, At::Pages { .. }) { "MapBitmaps" } else { "MainScreenText" }], s)?;
            r.set_atlas(a.size, &a.rgba)?;
            atlas = Some(a);
            loaded = (match &at { At::Main(_) => "MainScreenBackground".into(), At::List { .. } => "HoloScreen".into(), At::Pages { art, .. } => art.clone() }, s);
        }
        let a = atlas.as_ref().unwrap();

        let size = sh.window.size_in_pixels();
        // Backdrops fill the screen; what falls outside is trimmed.
        let k = (size.0 as f32 / 640.0).max(size.1 as f32 / 480.0);
        let (dx, dy) = ((size.0 as f32 / k - 640.0) / 2.0, (size.1 as f32 / k - 480.0) / 2.0);
        let mut nav = Nav::default();
        for e in sh.events.poll_iter() {
            let to = |x: f32, y: f32| { let d = size.0 as f32 / sh.window.size().0.max(1) as f32; vec2(x * d / k - dx, y * d / k - dy) };
            match e {
                Sdl::Quit { .. } => return Ok(Choice::Quit),
                Sdl::KeyDown { keycode: Some(c), .. } => { pad_used = false; match c {
                    Keycode::Up | Keycode::W => nav.y = -1, Keycode::Down | Keycode::S => nav.y = 1,
                    Keycode::Left | Keycode::A => nav.x = -1, Keycode::Right | Keycode::D => nav.x = 1,
                    Keycode::Return | Keycode::KpEnter | Keycode::Space => nav.ok = true,
                    Keycode::Escape | Keycode::Backspace => nav.back = true, _ => {}
                } }
                Sdl::MouseMotion { x, y, .. } => nav.mouse = Some(to(x, y)),
                Sdl::MouseButtonDown { x, y, mouse_btn: MouseButton::Left, .. } => { nav.mouse = Some(to(x, y)); nav.click = true; pad_used = false; }
                Sdl::MouseButtonDown { mouse_btn: MouseButton::Right, .. } => nav.back = true,
                Sdl::MouseWheel { y, .. } => nav.wheel -= y.signum() as i32,
                Sdl::GamepadAdded { which, .. } if sh.pad.is_none() => sh.pad = sh.pads.open(which).ok(),
                Sdl::GamepadRemoved { which, .. } if sh.pad.as_ref().and_then(|p| p.id().ok()) == Some(which) => sh.pad = None,
                Sdl::Window { win_event: WindowEvent::FocusLost, .. } => {}
                _ => {}
            }
        }
        if let Some(now) = sh.read_pad() {
            if now != PadState::default() { pad_used = true; }
            let edge = |i: usize| (now.dpad[i] && !was.dpad[i]) as i32;
            nav.y += edge(2) - edge(0);
            nav.x += edge(1) - edge(3);
            // Holding the stick repeats, so long lists don't need many flicks.
            let dir = if now.left.y.abs() > 0.5 { -now.left.y.signum() as i32 } else { 0 };
            let side = if now.left.x.abs() > 0.6 && dir == 0 { now.left.x.signum() as i32 * 2 } else { dir };
            if side != 0 && (side != stick || held.elapsed().as_secs_f32() > 0.18) { if side.abs() == 2 { nav.x += side / 2 } else { nav.y += side } held = Instant::now() + std::time::Duration::from_millis(if side != stick { 220 } else { 0 }); }
            stick = side;
            nav.ok |= now.climb && !was.climb;
            nav.back |= now.descend && !was.descend;
            was = now;
        }
        let over = |x: f32, y: f32, w: f32, h: f32| nav.mouse.is_some_and(|m| m.x >= x && m.x < x + w && m.y >= y && m.y < y + h);

        let mut d = Pen { b: Batch::new(a.white), glass: Batch::new(a.white), a, s: k, dx, dy };
        d.frame(&loaded_name(wrapper, &art), 0, Vec2::ZERO, Vec4::ONE);
        // The part of the 640x480 screen that's always visible.
        let (top, bottom) = (-dy + 8.0, 480.0 + dy - 8.0);
        let mut go: Option<At> = None;
        // Where the original has the map, but no taller than the screen allows.
        let frame_at = { let y = (top + 32.0).max(57.0); [41.0, y, 310.0, (bottom - 62.0 - y).min(382.0)] };
        let difficulty = career.difficulty.unwrap_or(2).min(4);
        let click = |t: &str| sound.play(t, 0.6);
        match &mut at {
            At::Main(pick) => {
                // Rows of the original's lettering. Multiplayer isn't here yet.
                const ROWS: [(usize, f32); 5] = [(0, 293.0), (1, 293.0), (2, 293.0), (3, 293.0), (5, 60.0)];
                let old = *pick;
                *pick = (*pick as i32 + nav.y).rem_euclid(5) as usize;
                let mut hit = false;
                for (i, &(row, w)) in ROWS.iter().enumerate() {
                    let y = bottom - 176.0 + i as f32 * 34.0;
                    if over(330.0, y, 293.0, 34.0) { *pick = i; hit = true; }
                    let c = if i == *pick { PICKED } else { vec4(1.0, 1.0, 1.0, 0.85) };
                    d.part("MainScreenText", vec2(334.0, y) + 1.5, [0.0, row as f32 * 34.0, w, 34.0], vec4(0.0, 0.0, 0.0, 0.75));
                    d.part("MainScreenText", vec2(334.0, y), [0.0, row as f32 * 34.0, w, 34.0], c);
                }
                if old != *pick { click("WrapperMenuMove"); }
                if nav.ok || (nav.click && hit) {
                    click("WrapperMainSelect");
                    match *pick {
                        // Lessons start at once, without a briefing.
                        0 => return Ok(Choice::Play { mission: "training".into(), kind: Kind::Single, difficulty: 2 }),
                        1 => go = Some(brief(src, "single player scenarios/instant action", Kind::Single)?),
                        2 => go = Some(At::List { campaign: true, pick: career.done.min(campaign.len().saturating_sub(1)) }),
                        3 => go = Some(At::List { campaign: false, pick: 0 }),
                        _ => return Ok(Choice::Quit),
                    }
                }
            }
            At::List { campaign: camp, pick } => {
                let (camp, all) = (*camp, if *camp { &campaign } else { &single });
                let open = if camp { (career.done + 1).min(all.len()) } else { all.len() };
                if all.is_empty() { return Err("your copy has no missions of this kind".into()); }
                d.rect(150.0, top + 20.0, 340.0, bottom - top - 60.0, PANEL);
                d.aligned("BigHudFont", 320.0, top + 28.0, 0.5, if camp { "Campaign" } else { "Single Scenario" }, PICKED);
                let old = *pick;
                *pick = (*pick as i32 + nav.y + nav.wheel).clamp(0, open as i32 - 1) as usize;
                let head = if camp { 84.0 } else { 56.0 };
                if camp {
                    let st = career.standing();
                    d.aligned("SmallHudFont", 320.0, top + 50.0, 0.5, &format!("{}   rating {:.0}%   {} of {} missions   {} medals", career.rank_name(), st.rating, career.done.min(all.len()), all.len(), career.medals.len()), TEXT);
                }
                let rows = ((bottom - top - 50.0 - head) / 18.0) as usize;
                let first = (*pick + rows / 2 + 1).saturating_sub(rows).min(all.len().saturating_sub(rows));
                let mut hit = false;
                for (i, m) in all.iter().enumerate().skip(first).take(rows) {
                    let y = top + head + (i - first) as f32 * 18.0;
                    if i < open && over(160.0, y, 320.0, 18.0) { *pick = i; hit = true; }
                    let c = if i == *pick { PICKED } else if i < open { TEXT } else { DIM };
                    d.text("BigHudFont", 170.0, y, &if camp && i >= open { format!("{}.  Locked", i + 1) } else if camp { format!("{}.  {}", i + 1, short(m)) } else { short(m) }, c);
                    if camp && let Some(v) = career.ratings.get(i) { d.aligned("BigHudFont", 474.0, y, 1.0, &format!("{v:.0}%"), c); }
                }
                if old != *pick { click("WrapperMenuMove"); }
                if nav.back { click("WrapperMenuBack"); go = Some(At::Main(if camp { 2 } else { 3 })); }
                else if nav.ok || (nav.click && hit) { click("WrapperMenuSelect"); go = Some(brief(src, &all[*pick], if camp { Kind::Campaign(*pick) } else { Kind::Single })?); }
            }
            At::Pages { title, pages, page, next, map, .. } => {
                if said != Some(*page) { said = Some(*page); let v = &pages[*page].voice; sound.say(if v.is_empty() { None } else { src.read(&format!("voiceover/{v}")).ok() }); }
                let last = *page + 1 == pages.len();
                let lines: Vec<String> = plain(&pages[*page].text).split('\n').flat_map(|p| wrap(a, "BigHudFont", p, if map.is_some() { 228.0 } else { 500.0 })).collect();
                let row = if map.is_some() { 16.0 } else { 18.0 };
                let tall = lines.len() as f32 * row + 16.0;
                let y0 = (bottom - 62.0 - tall).max(top + 40.0);
                // Beside the map, or along the bottom without one.
                let (x0, y0, wide) = if map.is_some() { (360.0, frame_at[1], 248.0) } else { (60.0, y0, 520.0) };
                if map.is_some() { let [x, y, w, h] = frame_at; d.rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, vec4(0.4, 0.55, 0.85, 1.0)); d.rect(x, y, w, h, vec4(0.0, 0.0, 0.05, 1.0)); }
                d.rect(x0, y0, wide, tall, PANEL);
                for (i, l) in lines.iter().enumerate() { d.text("BigHudFont", x0 + 10.0, y0 + 8.0 + i as f32 * row, l, Vec4::ONE); }
                d.rect(60.0, top + 4.0, 520.0, 24.0, PANEL);
                d.text("BigHudFont", 70.0, top + 8.0, title, PICKED);
                if pages.len() > 1 { d.aligned("BigHudFont", 570.0, top + 8.0, 1.0, &format!("{} of {}", *page + 1, pages.len()), TEXT); }
                d.rect(60.0, bottom - 54.0, 520.0, 24.0, PANEL);
                if next.is_some() {
                    d.text("BigHudFont", 70.0, bottom - 50.0, &format!("Difficulty: {}", DIFFICULTIES[difficulty]), TEXT);
                    let step = nav.y + (nav.click && over(60.0, bottom - 54.0, 240.0, 24.0)) as i32;
                    if step != 0 { career.difficulty = Some((difficulty as i32 + step).rem_euclid(5) as usize); click("WrapperMenuMove"); }
                }
                let go_on = nav.ok || (nav.click && over(400.0, bottom - 54.0, 180.0, 24.0));
                d.aligned("BigHudFont", 570.0, bottom - 50.0, 1.0, if !last { "Next" } else if next.is_some() { "Start mission" } else { "Done" }, PICKED);
                if nav.x < 0 && *page > 0 { *page -= 1; click("WrapperMenuMove"); }
                else if (nav.x > 0 || go_on) && !last { *page += 1; click("WrapperMenuMove"); }
                else if go_on {
                    sound.say(None);
                    career.save()?;
                    match next.take() { Some((mission, kind)) => { click("WrapperMainSelect"); return Ok(Choice::Play { mission, kind, difficulty: career.difficulty.unwrap_or(2) }); } None => go = Some(At::List { campaign: true, pick: career.done.min(campaign.len().saturating_sub(1)) }) }
                }
                if nav.back { sound.say(None); click("WrapperMenuBack"); go = Some(match next { Some((_, Kind::Campaign(i))) => At::List { campaign: true, pick: *i }, Some((m, _)) if m.contains("instant") => At::Main(0), Some(_) => At::List { campaign: false, pick: 0 }, None => At::Main(0) }); }
            }
        }
        let hint = match (&at, pad_used) {
            (At::Pages { next: Some(_), .. }, true) => "A  continue     B  back     Left / right  pages     Up / down  difficulty",
            (At::Pages { next: Some(_), .. }, false) => "Enter  continue     Esc  back     Left / right  pages     Up / down  difficulty",
            (_, true) => "A  select     B  back", (_, false) => "Enter  select     Esc  back",
        };
        if !matches!(at, At::Main(_)) { d.rect(60.0, bottom - 24.0, 520.0, 20.0, PANEL); d.aligned("SmallHudFont", 320.0, bottom - 18.0, 0.5, hint, TEXT); }
        let cam = Camera { eye: Vec3::ZERO, view: Mat4::IDENTITY, proj: Mat4::IDENTITY };
        let done = d.b;
        let none = Batch::new(a.white);
        r.draw(size, &cam, &Scene { fog: Vec3::ZERO, fade: (0.0, 1.0), light: 1.0, time: 0.0, beam: false, lamps: vec![] }, None, &[], &Layers { fx: &none, glass: &none, hud: &done })?;
        let mut waiting = false;
        if let At::Pages { map: Some(m), page, .. } = &mut at { m.draw(&r, &mut chart, a, size, frame_at, (k, dx, dy), *page, dt)?; waiting = !m.ready(); }
        frame += 1;
        if let Some(f) = &sh.shot && frame >= 3 && !waiting { fs::write(f, r.capture(size)).map_err(|e| e.to_string())?; return Ok(Choice::Quit); }
        sh.window.gl_swap_window();
        if let Some(n) = go { if last && !nav.back { return Ok(Choice::Ended); } at = n; said = None; }
    }
}

fn loaded_name(w: &Archive, art: &str) -> String { if w.names.contains_key(art) { art.into() } else { "HoloScreen".into() } }

fn brief(src: &Source, mission: &str, kind: Kind) -> Result<At, String> {
    let (s, pages) = briefing(src, mission)?;
    let map = map::Brief::new(&s, &pages, src.read(&format!("planets/{}.lcs", s.terrain)).map_err(|e| e.to_string())?);
    Ok(At::Pages { title: short(mission), art: s.backdrop, pages, page: 0, next: Some((mission.into(), kind)), map })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_become_plain_text() { assert_eq!(plain("<link=Enora>Enora</l>, moon<br>of <usertext=0>it"), "Enora, moon\nof it"); assert_eq!(short("campaign scenarios/l-brus peace talks"), "L-Brus Peace Talks"); }
    #[test]
    fn careers_only_improve() {
        let mut c = Career::default();
        let s = |t| Score { total: t, ..Default::default() };
        c.won(0, &s(80.0), &[("Private".into(), "".into(), "".into())]);
        c.won(1, &s(120.0), &[("Captain".into(), "Wings".into(), "".into())]);
        c.won(0, &s(40.0), &[("Private".into(), "Wings".into(), "".into())]);
        assert_eq!((c.done, c.rank_name(), c.medals.len(), c.standing().rating), (2, "Captain", 1, 100.0));
    }
}
