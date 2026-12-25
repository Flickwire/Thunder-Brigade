//! Reads the original 1998 CD: game files from its InstallShield 5 cabinet,
//! without running the installer, and music from its audio tracks.
use super::{film::Film, source::Source};
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use std::{fs::{self, File}, io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}, process::{Command, Stdio}};

const RAW: usize = 2352;
const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];
/// Sectors a second.
const RATE: u64 = 75;

type Res<T> = Result<T, String>;
fn u16s(d: &[u8], o: usize) -> Res<usize> { d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(|| "the disc's cabinet ended early".into()) }
fn u32s(d: &[u8], o: usize) -> Res<usize> { Ok(u16s(d, o)? | u16s(d, o + 2)? << 16) }

pub struct Entry { pub path: String, packed: bool, size: usize, stored: usize, at: usize }

/// What's in a cabinet. Records that point nowhere are leftovers; skip them.
pub fn cabinet(d: &[u8]) -> Res<Vec<Entry>> {
    if !d.starts_with(b"ISc(") || u32s(d, 4)? != 0x0100_0004 { return Err("this disc's installer isn't one I know".into()); }
    let c = u32s(d, 12)?;
    let (table, dirs, files) = (c + u32s(d, c + 12)?, u32s(d, c + 28)?, u32s(d, c + 40)?);
    if dirs > 1000 || files > 100_000 { return Err("implausible cabinet header".into()); }
    let t = d.get(table..).ok_or("the disc's cabinet ended early")?;
    let name = |o: usize| t.get(o..)?.split(|b| *b == 0).next().map(|s| String::from_utf8_lossy(s).into_owned());
    let mut out = vec![];
    for i in 0..files {
        let r = u32s(t, (dirs + i) * 4)?;
        let (dir, flags, at) = (u32s(t, r + 4)?, u16s(t, r + 8)?, u32s(t, r + 38)?);
        if flags & 8 != 0 || at == 0 || dir >= dirs { continue; }
        if flags & 3 != 0 { return Err("this disc's files are split or scrambled in a way I can't read".into()); }
        let (Some(dir), Some(file)) = (name(u32s(t, dir * 4)?), name(u32s(t, r)?)) else { continue };
        let path = format!("{dir}/{file}").replace('\\', "/").trim_start_matches('/').to_string();
        if path.split('/').any(|c| c.is_empty() || c == "." || c == ".." || c.contains([':', '\0'])) { continue; }
        out.push(Entry { path, packed: flags & 4 != 0, size: u32s(t, r + 10)?, stored: u32s(t, r + 14)?, at });
    }
    Ok(out)
}

/// Compressed files are runs of separately deflated chunks.
pub fn extract(d: &[u8], e: &Entry) -> Res<Vec<u8>> {
    let bad = || format!("couldn't unpack {} from the disc", e.path);
    if e.size > 256 << 20 { return Err(bad()); }
    let end = e.at.checked_add(e.stored).filter(|&n| n <= d.len()).ok_or_else(bad)?;
    let mut out = Vec::with_capacity(e.size);
    if e.packed {
        let mut o = e.at;
        while o < end {
            let n = u16s(d, o)?;
            let chunk = d.get(o + 2..o + 2 + n).ok_or_else(bad)?;
            out.extend(decompress_to_vec_with_limit(chunk, 1 << 20).map_err(|_| bad())?);
            if out.len() > e.size { return Err(bad()); }
            o += 2 + n;
        }
    } else { out.extend(&d[e.at..end]); }
    if out.len() == e.size { Ok(out) } else { Err(bad()) }
}

/// Longer than any CD, in sectors.
const MOST: u64 = 100 * 60 * RATE;

fn silent(sector: &[u8]) -> bool { sector.chunks_exact(2).all(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() <= 4) }

/// A stretch of raw audio sectors in a file. Laid end to end they make the disc.
#[derive(Clone)]
struct Part { path: PathBuf, at: u64, len: u64 }

/// What a cue sheet says: the image with the game's files, and where each audio
/// track starts, counting through the files that hold them.
pub struct Sheet { pub image: PathBuf, parts: Vec<Part>, audio: Vec<u64> }

/// The name and type on a FILE line. Only the last part of a name is used, so
/// that a sheet can't reach outside its own folder.
fn named(rest: &str) -> Option<(&str, String)> {
    let (name, kind) = match rest.strip_prefix('"') {
        Some(q) => q.rsplit_once('"')?,
        None => rest.rsplit_once(char::is_whitespace).filter(|k| ["BINARY", "WAVE", "MOTOROLA", "AIFF", "MP3"].iter().any(|t| k.1.eq_ignore_ascii_case(t))).unwrap_or((rest, "")),
    };
    let name = name.trim_end().rsplit(['/', '\\']).next()?;
    Some((Path::new(name).file_name()?.to_str()?, kind.trim().to_ascii_uppercase()))
}

/// Where the samples are in a WAVE file of CD audio, as (first byte, length).
fn wave(f: &mut File, size: u64) -> Option<(u64, u64)> {
    let mut h = [0; 12];
    f.read_exact(&mut h).ok()?;
    if &h[..4] != b"RIFF" || &h[8..] != b"WAVE" { return None; }
    let (mut at, mut cd) = (12, false);
    for _ in 0..64 {
        let mut h = [0; 8];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut h).ok()?;
        let n = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
        at += 8;
        if &h[..4] == b"data" { return cd.then(|| (at, n.min(size.saturating_sub(at)))); }
        if &h[..4] == b"fmt " {
            let mut v = [0; 16];
            f.read_exact(&mut v).ok()?;
            cd = v[..8] == [1, 0, 2, 0, 0x44, 0xac, 0, 0] && v[14..] == [16, 0];
        }
        at += n + (n & 1);
    }
    None
}

impl Sheet {
    pub fn open(p: &Path) -> Res<Self> {
        let bad = || "couldn't read this cue sheet".to_string();
        let mut t = vec![];
        File::open(p).and_then(|f| f.take((1 << 20) + 1).read_to_end(&mut t)).map_err(|e| e.to_string())?;
        if t.len() > 1 << 20 { return Err(bad()); }
        // Tracks are (type, file and sector of INDEX 01).
        let (mut files, mut list): (Vec<(String, String)>, Vec<(String, Option<(usize, u64)>)>) = (vec![], vec![]);
        for line in String::from_utf8_lossy(&t).lines() {
            let line = line.trim_start_matches('\u{feff}').trim();
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let mut args = rest.split_whitespace();
            match word.to_ascii_uppercase().as_str() {
                "FILE" => files.extend(named(rest.trim()).map(|(n, k)| (n.to_string(), k))),
                "TRACK" => list.push((args.nth(1).unwrap_or("").to_ascii_uppercase(), None)),
                "INDEX" if args.next().and_then(|n| n.parse().ok()) == Some(1u32) => {
                    let time: Vec<u64> = args.next().unwrap_or("").split(':').filter_map(|v| v.parse::<u16>().ok().map(u64::from)).collect();
                    let (&[m, s, f], Some(track), Some(file)) = (&time[..], list.last_mut(), files.len().checked_sub(1)) else { return Err(bad()) };
                    track.1 = Some((file, (m * 60 + s) * RATE + f));
                }
                _ => {}
            }
            if files.len() > 100 || list.len() > 99 { return Err(bad()); }
        }
        let data = list.iter().find(|t| t.0.starts_with("MODE"));
        let main = data.and_then(|t| t.1).map_or(0, |t| t.0);
        // Audio can't be in the same file as data that isn't raw.
        let cooked = data.is_some_and(|t| t.0.ends_with("/2048"));
        let path = |i: usize| {
            let (name, _): &(String, String) = files.get(i).ok_or("this cue sheet doesn't name an image")?;
            let path = p.with_file_name(name);
            if path.is_file() { Ok(path) } else { Err(format!("{name}, named by the cue sheet, is missing")) }
        };
        let mut s = Self { image: path(main)?, parts: vec![], audio: vec![] };
        let (mut last, mut base, mut good) = (None, 0, true);
        for t in list.iter().filter(|t| t.0 == "AUDIO") {
            let (file, start) = t.1.ok_or_else(bad)?;
            if cooked && file == main { continue; }
            if last != Some(file) {
                base += s.parts.last().map_or(0, |p| p.len);
                let (path, (name, kind)) = (path(file)?, &files[file]);
                let mut f = File::open(&path).map_err(|e| e.to_string())?;
                let size = f.metadata().map_err(|e| e.to_string())?.len();
                let span = match kind.as_str() { "BINARY" | "" => Some((0, size)), "WAVE" => wave(&mut f, size), _ => None };
                let (at, len) = span.ok_or_else(|| format!("{name}: music must be BINARY, or WAVE as on a CD"))?;
                s.parts.push(Part { path, at, len: (len / RAW as u64).min(MOST) });
                last = Some(file);
            }
            good &= start < s.parts.last().map_or(0, |p| p.len) && s.audio.last().is_none_or(|&a| a < base + start);
            s.audio.push(base + start);
        }
        // A sheet that doesn't fit its one image can still have its music found.
        if !good && s.parts.iter().any(|p| p.path != s.image) { return Err(bad()); }
        if !good { (s.parts, s.audio) = (vec![], vec![]); }
        Ok(s)
    }

    /// The files that it speaks for.
    pub fn files(&self) -> impl Iterator<Item = &Path> { std::iter::once(&self.image).chain(self.parts.iter().map(|p| &p.path)).map(PathBuf::as_path) }

    /// Each audio track as (first sector, length). Silence at the start is left
    /// out and at the end kept, so the result is the same as `tracks` gives.
    fn tracks(&self) -> std::io::Result<Vec<(u64, u64)>> {
        let total = self.parts.iter().map(|p| p.len).sum();
        let mut starts = vec![];
        for (i, &from) in self.audio.iter().enumerate() {
            let len = self.audio.get(i + 1).copied().unwrap_or(total) - from;
            let mut f = BufReader::with_capacity(RAW * 256, span(&self.parts, from, len)?);
            let (mut b, mut quiet) = ([0; RAW], 0);
            while quiet < len { f.read_exact(&mut b)?; if !silent(&b) { break; } quiet += 1; }
            starts.push(if quiet < len { from + quiet } else { from });
        }
        let ends: Vec<u64> = starts.iter().skip(1).copied().chain([total]).collect();
        Ok(starts.into_iter().zip(ends).map(|(a, b)| (a, b - a)).collect())
    }
}

/// Reads sectors that may run on from one file into the next.
fn span(parts: &[Part], start: u64, len: u64) -> std::io::Result<Box<dyn Read>> {
    let (mut r, mut base): (Box<dyn Read>, u64) = (Box::new(std::io::empty()), 0);
    for p in parts {
        let (a, b) = (start.max(base), (start + len).min(base.saturating_add(p.len)));
        if a < b {
            let mut f = File::open(&p.path)?;
            f.seek(SeekFrom::Start(p.at + (a - base) * RAW as u64))?;
            r = Box::new(r.chain(f.take((b - a) * RAW as u64)));
        }
        base = base.saturating_add(p.len);
    }
    Ok(r)
}

/// The music of an image, and the files to copy it from. A sheet for one image
/// is only followed if it lists a different number of tracks from those found.
fn music(image: &Path, sheet: Option<&Sheet>, progress: impl FnMut(f32) -> Res<()>) -> Res<(Vec<Part>, Vec<(u64, u64)>)> {
    let sheet = sheet.filter(|s| !s.audio.is_empty());
    let one = sheet.is_none_or(|s| s.parts.len() == 1 && s.parts[0].path == image);
    let found = if one && image.is_file() { tracks(image, progress)? } else { vec![] };
    match sheet {
        Some(s) if !one || found.len() != s.audio.len() => Ok((s.parts.clone(), s.tracks().map_err(|e| e.to_string())?)),
        _ => Ok((vec![Part { path: image.into(), at: 0, len: u64::MAX }], found)),
    }
}

/// Whether this looks like the first of a set of one file for each track.
pub fn other_tracks(img: &Path) -> bool {
    let Some(name) = img.file_name().and_then(|n| n.to_str()) else { return false };
    let Some(word) = name.to_ascii_lowercase().rfind("track") else { return false };
    let Some(a) = name[word..].find(|c: char| c.is_ascii_digit()).map(|i| word + i) else { return false };
    let b = name[a..].find(|c: char| !c.is_ascii_digit()).map_or(name.len(), |i| a + i);
    name[a..b].parse::<u8>().is_ok_and(|n| img.with_file_name(format!("{}{:0w$}{}", &name[..a], n as u32 + 1, &name[b..], w = b - a)).is_file())
}

/// Finds the music in a raw image, as (first sector, length). There is no
/// table of contents to go by, but each track starts straight after a gap of
/// around two seconds or more that is silent.
pub fn tracks(img: &Path, mut progress: impl FnMut(f32) -> Res<()>) -> Res<Vec<(u64, u64)>> {
    let f = File::open(img).map_err(|e| e.to_string())?;
    let total = f.metadata().map_err(|e| e.to_string())?.len() / RAW as u64;
    let mut f = BufReader::with_capacity(RAW * 256, f);
    let (mut b, mut starts, mut quiet, mut audio) = ([0; RAW], vec![], 0, false);
    for n in 0..total {
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        if b[..12] == SYNC { (audio, quiet) = (false, 0); starts.clear(); continue; }
        if n == 0 { return Ok(vec![]); } // not a raw image
        if silent(&b) { quiet += 1; } else { if !audio || quiet >= RATE * 19 / 10 { starts.push(n); } quiet = 0; audio = true; }
        if n % 4096 == 0 { progress(n as f32 / total as f32)?; }
    }
    let ends: Vec<u64> = starts.iter().skip(1).copied().chain([total]).collect();
    // Anything this short would be a stray noise.
    Ok(starts.into_iter().zip(ends).map(|(a, b)| (a, b - a)).filter(|t| t.1 > 10 * RATE).collect())
}

fn save_track(parts: &[Part], (start, len): (u64, u64), to: &Path) -> std::io::Result<()> {
    let len = len.min(MOST);
    let f = span(parts, start, len)?;
    let mut o = BufWriter::new(File::create(to)?);
    let bytes = (len * RAW as u64) as u32;
    o.write_all(b"RIFF")?; o.write_all(&(bytes + 36).to_le_bytes())?; o.write_all(b"WAVEfmt ")?;
    for v in [16u32, 1 | 2 << 16, 44100, 176_400, 4 | 16 << 16] { o.write_all(&v.to_le_bytes())?; }
    o.write_all(b"data")?; o.write_all(&bytes.to_le_bytes())?;
    std::io::copy(&mut f.take(bytes as u64), &mut o)?;
    o.flush()
}

pub fn is_original(s: &Source) -> bool { s.list().any(|f| f.0 == "data1.cab") }

/// Whether an original disc is this game's, by the start of its cabinet.
pub fn is_ours(s: &Source) -> bool {
    s.later("data1.cab").and_then(|c| c.start(1 << 20)).is_ok_and(|d| cabinet(&d).is_ok_and(|l| l.iter().any(|e| e.path.to_ascii_lowercase().ends_with(".lcs"))))
}

/// Unpacks the game into `out`; returns how many files and music tracks. An error
/// from `progress` stops it.
pub fn unpack(s: &Source, sheet: Option<&Sheet>, out: &Path, mut progress: impl FnMut(&str, f32) -> Res<()>) -> Res<(usize, usize)> {
    let cab = s.read("data1.cab").map_err(|e| e.to_string())?;
    let all: Vec<Entry> = cabinet(&cab)?.into_iter().filter(|e| { let n = e.path.to_ascii_lowercase(); !n.ends_with(".exe") && !n.ends_with(".dll") }).collect();
    let text = |e: std::io::Error| e.to_string();
    for (i, e) in all.iter().enumerate() {
        let to = out.join(&e.path);
        let data = extract(&cab, e)?;
        fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::write(&to, data)).map_err(text)?;
        progress("Unpacking", (i + 1) as f32 / all.len() as f32)?;
    }
    let (parts, found) = music(&s.root, sheet, |f| progress("Finding music", f))?;
    fs::create_dir_all(out.join("Music")).map_err(text)?;
    // The data is track 1, so music starts at 2.
    for (i, t) in found.iter().enumerate() {
        save_track(&parts, *t, &out.join(format!("Music/Track{:02}.wav", i + 2))).map_err(text)?;
        progress("Copying music", (i + 1) as f32 / found.len() as f32)?;
    }
    Ok((all.len(), found.len()))
}

/// What became of the disc's films.
#[derive(Debug, PartialEq)]
pub enum Films { None, Converted, NoConverter, Failed }

/// Converts the disc's films, which use codecs that I can't play, with the FFmpeg
/// program if there is one. They aren't essential, so only an error from
/// `progress` stops an import here.
pub fn films(s: &Source, out: &Path, ffmpeg: &str, mut progress: impl FnMut(&str, f32) -> Res<()>) -> Res<Films> {
    let list: Vec<String> = s.list().map(|f| f.0.to_string()).filter(|f| f.starts_with("movies/") && f.ends_with(".avi")).collect();
    if list.is_empty() { return Ok(Films::None); }
    // Whether it ran and did well. It is asked over and over whether to go on.
    let quiet = |c: &mut Command, go: &mut dyn FnMut() -> Res<()>| -> Res<bool> {
        let Ok(mut p) = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return Ok(false) };
        loop {
            if let Err(e) = go() { let _ = p.kill(); let _ = p.wait(); return Err(e); }
            match p.try_wait() { Ok(Some(s)) => return Ok(s.success()), Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)), Err(_) => return Ok(false) }
        }
    };
    if !quiet(Command::new(ffmpeg).arg("-version"), &mut || Ok(()))? { return Ok(Films::NoConverter); }
    let dir = out.join("Movies");
    let one = |f: &String, go: &mut dyn FnMut() -> Res<()>| -> Res<bool> {
        let (from, to) = (dir.join("converting"), dir.join(f.rsplit('/').next().unwrap()));
        if !fs::create_dir_all(&dir).and_then(|_| fs::write(&from, s.read(f)?)).is_ok() { return Ok(false); }
        let mut c = Command::new(ffmpeg);
        c.args(["-nostdin", "-y", "-f", "avi", "-i"]).arg(&from).args(["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p", "-c:a", "copy", "-f", "avi"]).arg(&to);
        let done = quiet(&mut c, go)? && fs::read(&to).ok().and_then(|d| Film::open(d).ok()?.frame(0).ok().map(|_| ())).is_some();
        let _ = fs::remove_file(&from);
        if !done { let _ = fs::remove_file(&to); }
        Ok(done)
    };
    let mut good = true;
    for (i, f) in list.iter().enumerate() {
        let mut at = |n: usize| progress("Converting films", n as f32 / list.len() as f32);
        good &= one(f, &mut || at(i))?;
        at(i + 1)?;
    }
    Ok(if good { Films::Converted } else { Films::Failed })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn sample() -> Vec<u8> {
        let packed: Vec<u8> = [&b"hello "[..], b"disc"].iter().flat_map(|p| { let z = miniz_oxide::deflate::compress_to_vec(p, 6); [&(z.len() as u16).to_le_bytes()[..], &z].concat() }).collect();
        let mut d = vec![0; 400];
        let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        d[..4].copy_from_slice(b"ISc(");
        for (o, v) in [(4, 0x0100_0004), (12, 20), (32, 60), (48, 1), (60, 1)] { put(&mut d, o, v); }
        let t = 80;
        for (o, v) in [(0, 100), (4, 20), (20, 110), (24, 0), (30, 10), (34, packed.len() as u32), (58, 300)] { put(&mut d, t + o, v); }
        d[t + 28] = 4;
        d[t + 100..t + 107].copy_from_slice(b"Planets");
        d[t + 110..t + 115].copy_from_slice(b"a.lcs");
        d.truncate(300);
        d.extend(packed);
        d
    }
    #[test]
    fn unpacks_chunked_files_and_survives_damage() {
        let d = sample();
        let e = cabinet(&d).unwrap();
        assert_eq!((e.len(), e[0].path.as_str()), (1, "Planets/a.lcs"));
        assert_eq!(extract(&d, &e[0]).unwrap(), b"hello disc");
        for i in 0..d.len() { for v in [0, 0x7f, 0xff] { let mut b = d.clone(); b[i] = v; if let Ok(l) = cabinet(&b) { for e in &l { let _ = extract(&b, e); } } } }
    }
    #[test]
    fn films_are_optional() {
        let dir = std::env::temp_dir().join(format!("thunder-brigade-films-{}", std::process::id()));
        let (disc, out) = (dir.join("disc"), dir.join("out"));
        fs::create_dir_all(&disc).unwrap();
        fs::create_dir_all(&out).unwrap();
        let run = |p: &str| films(&Source::open(&disc).unwrap(), &out, p, |_, _| Ok(())).unwrap();
        assert_eq!(run("no such program"), Films::None);
        fs::create_dir_all(disc.join("Movies")).unwrap();
        fs::write(disc.join("Movies/Intro.avi"), b"not a film").unwrap();
        assert_eq!(run("no such program"), Films::NoConverter);
        // Whether or not FFmpeg is here, a broken film leaves nothing behind.
        assert!(matches!(run("ffmpeg"), Films::Failed | Films::NoConverter));
        assert!(fs::read_dir(out.join("Movies")).map_or(0, |d| d.count()) == 0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn music_starts_after_silence() {
        let loud = |n: usize| [100u8, 1].repeat(RAW / 2 * n);
        let mut d = SYNC.to_vec();
        d.resize(RAW, 1);
        // Two seconds quiet, a track with a short pause in it, then another.
        for part in [vec![0; RAW * 150], loud(800), vec![0; RAW * 60], loud(300), vec![0; RAW * 150], loud(900)] { d.extend(part); }
        let p = super::super::source::tests::temp("audio.img", &d);
        assert_eq!(tracks(&p, |_| Ok(())).unwrap(), [(151, 1310), (1461, 900)]);
        fs::remove_file(p).unwrap();
    }

    /// A raw data sector, then two tracks, each after a two second gap.
    fn disc() -> [Vec<u8>; 3] {
        let tone = |v: u8, n: usize| [v, 1].repeat(RAW / 2 * n);
        let mut data = SYNC.to_vec();
        data.resize(RAW, 1);
        // The first has a moment of silence after INDEX 01.
        [data, [vec![0; RAW * 160], tone(100, 800)].concat(), [vec![0; RAW * 150], tone(50, 900)].concat()]
    }
    fn folder(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("thunder-brigade-{}-{name}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        for (n, b) in files { fs::write(d.join(n), b).unwrap(); }
        d
    }
    fn saved(dir: &Path, cue: &str, image: &str) -> Vec<Vec<u8>> {
        fs::write(dir.join("a.cue"), cue).unwrap();
        let sheet = (!cue.is_empty()).then(|| Sheet::open(&dir.join("a.cue")).unwrap());
        let image = sheet.as_ref().map_or_else(|| dir.join(image), |s| s.image.clone());
        let (parts, found) = music(&image, sheet.as_ref(), |_| Ok(())).unwrap();
        found.iter().map(|t| { save_track(&parts, *t, &dir.join("t.wav")).unwrap(); fs::read(dir.join("t.wav")).unwrap() }).collect()
    }
    #[test]
    fn one_image_or_a_file_a_track_give_the_same_music() {
        let [data, a, b] = disc();
        let wav = |d: &[u8]| [&b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data"[..], &(d.len() as u32).to_le_bytes(), d].concat();
        let cooked = vec![0; 2048 * 20];
        let dir = folder("cue", &[("all.bin", &[&data[..], &a, &b].concat()), ("x (Track 1).bin", &data), ("x (Track 2).bin", &a), ("x (Track 3).bin", &b), ("2.wav", &wav(&a)), ("3.wav", &wav(&b)), ("d.iso", &cooked)]);
        let whole = saved(&dir, "", "all.bin");
        assert_eq!(whole.iter().map(|w| (w.len() - 44) / RAW).collect::<Vec<_>>(), [950, 900]);
        // A sheet for one image changes nothing, even if its positions are a little out.
        let one = "FILE all.bin binary\n TRACK 01 MODE1/2352\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n INDEX 00 00:00:01\n INDEX 01 00:02:01\n TRACK 03 AUDIO\n INDEX 01 00:14:61\n";
        assert!(saved(&dir, one, "") == whole);
        let each = |first: &str, kind: &str, [two, three]: [&str; 2]| {
            let audio = if two.ends_with("wav") { "WAVE" } else { "BINARY" };
            let gap = "INDEX 00 00:00:00\r\n    index 01 00:02:00";
            format!("\u{feff}FILE \"{first}\" BINARY\r\n  TRACK 01 {kind}\r\n    INDEX 01 00:00:00\r\nfile \"C:\\old\\{two}\" {audio}\r\n  track 02 audio\r\n    {gap}\r\nFILE ../{three} {audio}\r\n  TRACK 03 AUDIO\r\n    {gap}\r\n")
        };
        assert!(saved(&dir, &each("x (Track 1).bin", "MODE1/2352", ["x (Track 2).bin", "x (Track 3).bin"]), "") == whole);
        assert!(saved(&dir, &each("d.iso", "MODE1/2048", ["2.wav", "3.wav"]), "") == whole);
        assert!(other_tracks(&dir.join("x (Track 1).bin")) && !other_tracks(&dir.join("x (Track 3).bin")) && !other_tracks(&dir.join("all.bin")));
        // Tracks that run into each other can't be told apart without the sheet.
        fs::write(dir.join("gapless.bin"), [&data[..], &a, &b[RAW * 150..]].concat()).unwrap();
        let gapless = "FILE gapless.bin BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:00:01\nTRACK 03 AUDIO\nINDEX 01 00:12:61\n";
        assert_eq!((saved(&dir, "", "gapless.bin").len(), saved(&dir, gapless, "").len()), (1, 2));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn bad_sheets_are_errors() {
        let dir = folder("badcue", &[("d.bin", &[0; RAW]), ("a.bin", &[0; RAW * 3]), ("a.wav", b"RIFF\0\0\0\0WAVEdata\xff\xff\xff\xff")]);
        let open = |t: &str| { fs::write(dir.join("a.cue"), t).unwrap(); Sheet::open(&dir.join("a.cue")) };
        let audio = |file: &str, at: &str| format!("FILE d.bin BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\nFILE {file}\nTRACK 02 AUDIO\nINDEX 01 {at}\n");
        assert!(open(&audio("\"gone (Track 2).bin\" BINARY", "00:00:00")).err().unwrap().contains("gone (Track 2).bin"));
        for t in ["", "FILE", "FILE \"\"", "FILE .. BINARY", "FILE \"d.bin", &"x".repeat(2 << 20), &"TRACK 01 AUDIO\n".repeat(200), &audio("a.bin BINARY", "9:9"), &audio("a.bin BINARY", "99999:00:00"), &audio("a.bin BINARY", "00:00:09"), &audio("a.wav WAVE", "00:00:00"), &audio("a.bin MP3", "00:00:00")] {
            assert!(open(t).is_err(), "{:?}", &t[..t.len().min(80)]);
        }
        let good = audio("a.bin BINARY", "00:00:02");
        for i in 0..good.len() { for c in ["", "\"", "9", ":", "\n"] { if let Ok(s) = open(&format!("{}{c}{}", &good[..i], &good[i + 1..])) { let _ = music(&s.image, Some(&s), |_| Ok(())); } } }
        fs::remove_dir_all(dir).unwrap();
    }
}
