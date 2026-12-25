//! Reads the original 1998 CD: game files from its InstallShield 5 cabinet,
//! without running the installer, and music from its audio tracks.
use super::{film::Film, source::Source};
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use std::{fs::{self, File}, io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write}, path::Path, process::{Command, Stdio}};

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

/// Finds the music in a raw image, as (first sector, length). There is no
/// table of contents to go by, but each track starts straight after a gap of
/// around two seconds or more that is silent.
pub fn tracks(img: &Path, mut progress: impl FnMut(f32)) -> Res<Vec<(u64, u64)>> {
    let f = File::open(img).map_err(|e| e.to_string())?;
    let total = f.metadata().map_err(|e| e.to_string())?.len() / RAW as u64;
    let mut f = BufReader::with_capacity(RAW * 256, f);
    let (mut b, mut starts, mut quiet, mut audio) = ([0; RAW], vec![], 0, false);
    for n in 0..total {
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        if b[..12] == SYNC { (audio, quiet) = (false, 0); starts.clear(); continue; }
        if n == 0 { return Ok(vec![]); } // not a raw image
        let silent = b.chunks_exact(2).all(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() <= 4);
        if silent { quiet += 1; } else { if !audio || quiet >= RATE * 19 / 10 { starts.push(n); } quiet = 0; audio = true; }
        if n % 4096 == 0 { progress(n as f32 / total as f32); }
    }
    let ends: Vec<u64> = starts.iter().skip(1).copied().chain([total]).collect();
    // Anything this short would be a stray noise.
    Ok(starts.into_iter().zip(ends).map(|(a, b)| (a, b - a)).filter(|t| t.1 > 10 * RATE).collect())
}

fn save_track(img: &Path, (start, len): (u64, u64), to: &Path) -> std::io::Result<()> {
    let mut f = File::open(img)?;
    f.seek(SeekFrom::Start(start * RAW as u64))?;
    let mut o = BufWriter::new(File::create(to)?);
    let bytes = (len * RAW as u64) as u32;
    o.write_all(b"RIFF")?; o.write_all(&(bytes + 36).to_le_bytes())?; o.write_all(b"WAVEfmt ")?;
    for v in [16u32, 1 | 2 << 16, 44100, 176_400, 4 | 16 << 16] { o.write_all(&v.to_le_bytes())?; }
    o.write_all(b"data")?; o.write_all(&bytes.to_le_bytes())?;
    std::io::copy(&mut f.take(bytes as u64), &mut o)?;
    o.flush()
}

pub fn is_original(s: &Source) -> bool { s.list().any(|f| f.0 == "data1.cab") }

/// Unpacks the game into `out`; returns how many files and music tracks.
pub fn unpack(s: &Source, out: &Path, mut progress: impl FnMut(&str, f32)) -> Res<(usize, usize)> {
    let cab = s.read("data1.cab").map_err(|e| e.to_string())?;
    let all: Vec<Entry> = cabinet(&cab)?.into_iter().filter(|e| { let n = e.path.to_ascii_lowercase(); !n.ends_with(".exe") && !n.ends_with(".dll") }).collect();
    let text = |e: std::io::Error| e.to_string();
    for (i, e) in all.iter().enumerate() {
        let to = out.join(&e.path);
        let data = extract(&cab, e)?;
        fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::write(&to, data)).map_err(text)?;
        progress("Unpacking", (i + 1) as f32 / all.len() as f32);
    }
    let found = if s.root.is_file() { tracks(&s.root, |f| progress("Finding music", f))? } else { vec![] };
    fs::create_dir_all(out.join("Music")).map_err(text)?;
    // The data is track 1, so music starts at 2.
    for (i, t) in found.iter().enumerate() {
        save_track(&s.root, *t, &out.join(format!("Music/Track{:02}.wav", i + 2))).map_err(text)?;
        progress("Copying music", (i + 1) as f32 / found.len() as f32);
    }
    Ok((all.len(), found.len()))
}

/// What became of the disc's films.
#[derive(Debug, PartialEq)]
pub enum Films { None, Converted, NoConverter, Failed }

/// Converts the disc's films, which use codecs that I can't play, with the FFmpeg
/// program if there is one. They aren't essential, so nothing here stops an import.
pub fn films(s: &Source, out: &Path, ffmpeg: &str, mut progress: impl FnMut(&str, f32)) -> Films {
    let list: Vec<String> = s.list().map(|f| f.0.to_string()).filter(|f| f.starts_with("movies/") && f.ends_with(".avi")).collect();
    if list.is_empty() { return Films::None; }
    let quiet = |c: &mut Command| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !quiet(Command::new(ffmpeg).arg("-version")) { return Films::NoConverter; }
    let dir = out.join("Movies");
    let one = |f: &String| -> Option<()> {
        let (from, to) = (dir.join("converting"), dir.join(f.rsplit('/').next()?));
        fs::create_dir_all(&dir).ok()?;
        fs::write(&from, s.read(f).ok()?).ok()?;
        let mut c = Command::new(ffmpeg);
        c.args(["-nostdin", "-y", "-f", "avi", "-i"]).arg(&from).args(["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p", "-c:a", "copy", "-f", "avi"]).arg(&to);
        let done = quiet(&mut c) && fs::read(&to).ok().and_then(|d| Film::open(d).ok()?.frame(0).ok().map(|_| ())).is_some();
        let _ = fs::remove_file(&from);
        if !done { let _ = fs::remove_file(&to); }
        done.then_some(())
    };
    let mut good = true;
    for (i, f) in list.iter().enumerate() {
        good &= one(f).is_some();
        progress("Converting films", (i + 1) as f32 / list.len() as f32);
    }
    if good { Films::Converted } else { Films::Failed }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<u8> {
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
        let run = |p: &str| films(&Source::open(&disc).unwrap(), &out, p, |_, _| ());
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
        assert_eq!(tracks(&p, |_| ()).unwrap(), [(151, 1310), (1461, 900)]);
        fs::remove_file(p).unwrap();
    }
}
