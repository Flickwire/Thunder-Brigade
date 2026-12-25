//! Writes down how long each part of every frame takes, for `--profile`. A battle
//! makes one file: a line for each frame, then a summary.
use glow::HasContext;
use std::{collections::VecDeque, fs, io::{BufWriter, Write}, path::{Path, PathBuf}, time::Instant};

/// What the time between two frames goes on, in the order it is done.
#[derive(Clone, Copy, PartialEq)]
pub enum Part { Input, Step, Events, Scene, Ground, Draw, Swap }
const PARTS: [&str; 7] = ["input", "step", "events", "scene", "ground", "draw", "swap"];
/// How many frames the graphics card may be behind.
const LATE: usize = 8;
const SLOWEST: usize = 10;

/// What was going on in a frame.
#[derive(Clone, Copy, Default)]
pub struct Facts { pub steps: u32, pub patches: u32, pub units: usize, pub shots: usize, pub at: [f32; 2], pub speed: f32, pub map: bool, pub paused: bool }

#[derive(Clone, Copy)]
struct Row { frame: usize, time: f32, ms: f32, parts: [f32; 7], gpu: Option<f32>, facts: Facts, memory: Option<f32> }

impl Row {
    fn line(&self) -> String {
        let f = &self.facts;
        let some = |v: Option<f32>| v.map_or(String::new(), |v| format!("{v:.3}"));
        let parts: Vec<String> = self.parts.iter().map(|p| format!("{p:.3}")).collect();
        format!("{},{:.3},{:.3},{},{},{},{},{},{},{:.0},{:.0},{:.1},{},{},{}", self.frame, self.time, self.ms, parts.join(","), some(self.gpu), f.steps, f.patches, f.units, f.shots, f.at[0], f.at[1], f.speed, f.map as u8, f.paused as u8, some(self.memory))
    }
}

pub struct Profile {
    file: BufWriter<fs::File>, path: PathBuf, begun: Instant, last: Instant, lap: Instant, frame: usize, parts: [f32; 7],
    /// Frames that the graphics card's time isn't known for yet.
    waiting: VecDeque<(Row, Option<glow::Query>)>, spare: Vec<glow::Query>, timing: Option<glow::Query>,
    /// For the summary: every frame's time, the slowest, and the most memory.
    all: Vec<f32>, slow: Vec<Row>, gpu: Vec<f32>, memory: f32, looked: Option<Instant>,
}

/// The program's own memory in MB, where the system tells.
fn memory() -> Option<f32> {
    let t = fs::read_to_string("/proc/self/status").ok()?;
    let kb = t.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?.parse::<f32>().ok()?;
    Some(kb / 1024.0)
}

/// The value that this share of the sorted values is no higher than.
fn share(v: &[f32], part: f32) -> f32 { v.get(((v.len() as f32 * part).ceil() as usize).clamp(1, v.len().max(1)) - 1).copied().unwrap_or(0.0) }

impl Profile {
    /// Starts a file of its own in `folder`. `about` is what to say of the system.
    pub fn new(folder: &Path, name: &str, about: &[(&str, String)]) -> Result<Self, String> {
        let err = |e: std::io::Error| format!("{}: {e}", folder.display());
        fs::create_dir_all(folder).map_err(err)?;
        let name = name.rsplit('/').next().unwrap_or(name);
        let path = (1..).map(|n| folder.join(format!("profile {n} {name}.csv"))).find(|p| !p.exists()).unwrap();
        let mut file = BufWriter::new(fs::File::create(&path).map_err(err)?);
        for (k, v) in about { writeln!(file, "# {k}: {}", v.replace('\n', " ")).map_err(err)?; }
        writeln!(file, "# times are in ms, speed in m/s, memory in MB; the wait for the screen is mostly in swap, but some drivers wait in draw").map_err(err)?;
        writeln!(file, "frame,time_s,frame_ms,{},gpu,steps,patches,units,shots,x,z,speed,map,paused,memory", PARTS.join(",")).map_err(err)?;
        let now = Instant::now();
        Ok(Self { file, path, begun: now, last: now, lap: now, frame: 0, parts: [0.0; 7], waiting: VecDeque::new(), spare: vec![], timing: None, all: vec![], slow: vec![], gpu: vec![], memory: 0.0, looked: None })
    }

    /// The time since the last call went on this.
    pub fn lap(&mut self, p: Part) {
        let now = Instant::now();
        self.parts[p as usize] += (now - self.lap).as_secs_f32() * 1000.0;
        self.lap = now;
    }
    /// Counts some of what was put down to one part as another's.
    pub fn shift(&mut self, from: Part, to: Part, ms: f32) { self.parts[from as usize] -= ms; self.parts[to as usize] += ms; }

    /// Has the graphics card time what it's given from here to `drawn`.
    pub fn draws(&mut self, gl: &glow::Context) {
        // SAFETY: the battle's context is current all through it.
        unsafe {
            self.timing = self.spare.pop().or_else(|| gl.create_query().ok());
            if let Some(q) = self.timing { gl.begin_query(glow::TIME_ELAPSED, q); }
        }
    }
    pub fn drawn(&mut self, gl: &glow::Context) { if self.timing.is_some() { unsafe { gl.end_query(glow::TIME_ELAPSED); } } }

    /// Ends a frame, once it's on the screen.
    pub fn end(&mut self, gl: &glow::Context, facts: Facts) {
        self.lap(Part::Swap);
        let memory = if self.looked.is_none_or(|l| l.elapsed().as_secs_f32() >= 1.0) { self.looked = Some(Instant::now()); memory() } else { None };
        let row = Row { frame: self.frame, time: (self.lap - self.begun).as_secs_f32(), ms: (self.lap - self.last).as_secs_f32() * 1000.0, parts: std::mem::take(&mut self.parts), gpu: None, facts, memory };
        (self.last, self.frame) = (self.lap, self.frame + 1);
        self.waiting.push_back((row, self.timing.take()));
        while let Some((_, q)) = self.waiting.front() {
            // SAFETY: as above; asking whether it's ready doesn't wait.
            let ready = q.is_none_or(|q| unsafe { gl.get_query_parameter_u32(q, glow::QUERY_RESULT_AVAILABLE) != 0 });
            if !ready && self.waiting.len() <= LATE { break; }
            let (mut row, q) = self.waiting.pop_front().unwrap();
            if let Some(q) = q {
                // Some drivers give the highest number there is for the first.
                if ready { row.gpu = Some(unsafe { gl.get_query_parameter_u32(q, glow::QUERY_RESULT) }).filter(|&t| t < u32::MAX).map(|t| t as f32 / 1e6); }
                self.spare.push(q);
            }
            self.keep(row);
        }
        // What is measured mustn't include writing it down.
        self.lap = Instant::now();
    }

    fn keep(&mut self, r: Row) {
        let _ = writeln!(self.file, "{}", r.line());
        // Steam ends games without asking, so little may be left unwritten.
        if r.memory.is_some() { let _ = self.file.flush(); }
        self.memory = self.memory.max(r.memory.unwrap_or(0.0));
        if r.facts.paused { return; }
        self.all.push(r.ms);
        self.gpu.extend(r.gpu);
        let at = self.slow.iter().position(|s| s.ms < r.ms).unwrap_or(self.slow.len());
        self.slow.insert(at, r);
        self.slow.truncate(SLOWEST);
    }

    fn summary(&mut self) -> String {
        let (mut v, mut g) = (std::mem::take(&mut self.all), std::mem::take(&mut self.gpu));
        if v.is_empty() { return "no frames".into(); }
        v.sort_by(f32::total_cmp);
        g.sort_by(f32::total_cmp);
        let (mean, usual) = (v.iter().sum::<f32>() / v.len() as f32, share(&v, 0.5));
        let late = v.iter().filter(|&&m| m > usual * 1.5).count();
        let mut t = format!("{} frames, {:.1} a second on average; ms: usual {usual:.1}, 99% within {:.1}, longest {:.1}; {late} took over half as long again as usual", v.len(), 1000.0 / mean, share(&v, 0.99), share(&v, 1.0));
        if !g.is_empty() { t += &format!("\ngraphics card, ms: usual {:.1}, 99% within {:.1}, longest {:.1}", share(&g, 0.5), share(&g, 0.99), share(&g, 1.0)); }
        if self.memory > 0.0 { t += &format!("\nmost memory: {:.0} MB", self.memory); }
        t += "\nslowest frames:";
        for r in &self.slow {
            let mut p: Vec<(usize, f32)> = r.parts.iter().copied().enumerate().collect();
            p.sort_by(|a, b| b.1.total_cmp(&a.1));
            let most: Vec<String> = p[..3].iter().map(|(i, ms)| format!("{} {ms:.1}", PARTS[*i])).collect();
            t += &format!("\n  {:.1} ms at {:.1} s (frame {}): {}; graphics card {}; {} steps, {} patches of ground", r.ms, r.time, r.frame, most.join(", "), r.gpu.map_or("?".into(), |g| format!("{g:.1}")), r.facts.steps, r.facts.patches);
        }
        t
    }
}

/// However the battle ends, what's left is written, and then the summary.
impl Drop for Profile {
    fn drop(&mut self) {
        for (r, _) in std::mem::take(&mut self.waiting) { self.keep(r); }
        let t = self.summary();
        for l in t.lines() { let _ = writeln!(self.file, "# {l}"); }
        let _ = self.file.flush();
        eprintln!("Profile: {}\n{t}", self.path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_are_written_and_summed_up() {
        let dir = std::env::temp_dir().join(format!("thunder-brigade-profile-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for n in 1..3 {
            let mut p = Profile::new(&dir, "a/some mission", &[("version", "1\n2".into())]).unwrap();
            for i in 0..201 {
                let mut parts = [1.0; 7];
                if i == 40 { parts[Part::Ground as usize] = 9.0; }
                p.keep(Row { frame: i, time: i as f32, ms: if i == 40 { 16.0 } else { 8.0 }, parts, gpu: Some(2.0), facts: Facts { paused: i == 50, ..Default::default() }, memory: (i == 7).then_some(300.0) });
            }
            drop(p);
            let t = fs::read_to_string(dir.join(format!("profile {n} some mission.csv"))).unwrap();
            let rows: Vec<&str> = t.lines().filter(|l| !l.starts_with('#')).collect();
            assert!(rows.len() == 202 && rows.iter().all(|l| l.split(',').count() == rows[0].split(',').count()), "{t}");
            assert!(t.contains("# version: 1 2") && t.contains("200 frames") && t.contains("usual 8.0, 99% within 8.0, longest 16.0; 1 took") && t.contains("most memory: 300 MB") && t.contains("16.0 ms at 40.0 s (frame 40): ground 9.0"), "{t}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
