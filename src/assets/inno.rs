//! Reads the game's data straight out of an Inno Setup installer, without
//! running it. Every file is checked against the installer's own SHA-256.
use lzma_rust2::{Lzma2Reader, LzmaReader};
use sha2::{Digest, Sha256};
use std::{fs::{self, File}, io::{Read, Seek, SeekFrom, Take}, path::Path};

const MAGIC: &[u8; 12] = b"rDlPtS\xCD\xE6\xD7\x7B\x0B\x2A";
const LOCATION: usize = 89;

type Res<T> = Result<T, String>;
fn le<const N: usize>(d: &[u8], o: usize) -> Res<u64> { let mut b = [0; 8]; b[..N].copy_from_slice(d.get(o..o + N).ok_or("installer data ended early")?); Ok(u64::from_le_bytes(b)) }

fn crc32(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |mut c, &b| { c ^= b as u32; for _ in 0..8 { c = c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg()); } c })
}

fn read_at(f: &mut File, at: u64, n: usize) -> Res<Vec<u8>> {
    let mut v = vec![0; n];
    f.seek(SeekFrom::Start(at)).and_then(|_| f.read_exact(&mut v)).map_err(|e| format!("installer is incomplete: {e}"))?;
    Ok(v)
}

/// A checksummed, compressed block; returns its contents and where it ends.
fn block(f: &mut File, at: u64) -> Res<(Vec<u8>, u64)> {
    let h = read_at(f, at, 9)?;
    if crc32(&h[4..9]) as u64 != le::<4>(&h, 0)? { return Err("installer header is damaged".into()); }
    let (size, packed) = (le::<4>(&h, 4)?, h[8] == 1);
    if size > 64 << 20 { return Err("implausible installer header".into()); }
    let raw = read_at(f, at + 9, size as usize)?;
    let (mut o, mut data) = (0, Vec::with_capacity(raw.len()));
    while o < raw.len() {
        let chunk = raw.get(o + 4..(o + 4100).min(raw.len())).ok_or("installer header is damaged")?;
        if crc32(chunk) as u64 != le::<4>(&raw, o)? { return Err("installer header is damaged".into()); }
        data.extend(chunk);
        o += 4 + chunk.len();
    }
    if packed {
        let dict = le::<4>(&data, 1)? as u32;
        let mut out = vec![];
        let r = LzmaReader::new_with_props(&data[5..], u64::MAX, data[0], dict, None).map_err(|e| e.to_string())?;
        // There's no end marker, so running out of input is the normal finish.
        let _ = r.take(256 << 20).read_to_end(&mut out);
        data = out;
    }
    Ok((data, at + 9 + size))
}

pub fn is_installer(path: &Path) -> bool {
    let mut head = [0; 2];
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"MZ"
}

const OTHER: &str = "this isn't an Inno Setup installer";

/// Whether this is an installer of this game, going by the files it lists, so only
/// its start is read. One of a kind that can't be read goes by its name.
pub fn is_ours(path: &Path) -> bool {
    if !is_installer(path) { return false; }
    let list = File::open(path).map_err(|e| e.to_string()).and_then(|mut f| { let c = contents(&mut f)?; targets(&c.names, c.locs.len()) });
    match list {
        Ok(t) => t.iter().flatten().any(|n| n.eq_ignore_ascii_case("3dmodels.dat")),
        Err(e) => e != OTHER && path.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains("brigade")),
    }
}

struct Location { chunk: u64, offset: u64, size: u64, packed: u64, sha: [u8; 32] }

/// What the installer says of its files, and where their data starts.
struct Contents { names: Vec<u8>, locs: Vec<Location>, files: u64 }

fn contents(f: &mut File) -> Res<Contents> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let head = read_at(f, 0, len.min(4 << 20) as usize)?;
    let t = head.windows(12).position(|w| w == MAGIC).ok_or(OTHER)?;
    if le::<4>(&head, t + 12)? != 2 { return Err("this installer is an older kind; install the game and import that folder instead".into()); }
    let table = head.get(t..t + 64).ok_or("installer data ended early")?;
    let (setup, files) = (le::<8>(table, 40)?, le::<8>(table, 48)?);
    let id = read_at(f, setup, 64)?;
    if !id.starts_with(b"Inno Setup Setup Data (6.6") { return Err(format!("unsupported installer version ({}); install the game and import that folder instead", String::from_utf8_lossy(&id).trim_end_matches('\0'))); }
    // 53 bytes of encryption settings, unused here, come before the blocks.
    let (names, next) = block(f, setup + 64 + 53)?;
    let (locs, _) = block(f, next)?;
    let locs: Vec<Location> = locs.chunks_exact(LOCATION).map(|l| Ok(Location { chunk: le::<8>(l, 8)?, offset: le::<8>(l, 16)?, size: le::<8>(l, 24)?, packed: le::<8>(l, 32)?, sha: l[40..72].try_into().unwrap() })).collect::<Res<_>>()?;
    Ok(Contents { names, locs, files })
}

/// The paths each location goes to, in the game's folder.
fn targets(names: &[u8], count: usize) -> Res<Vec<Vec<String>>> {
    // File records start with a destination like "{app}\sound.dat"; the
    // location number sits at a fixed distance after it.
    let app: Vec<u8> = "{app}\\".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut targets: Vec<Vec<String>> = vec![vec![]; count];
    let mut p = 4;
    while let Some(i) = names.get(p..).and_then(|d| d.windows(app.len()).position(|w| w == app)) {
        let at = p + i;
        p = at + app.len();
        let n = le::<4>(names, at - 4)? as usize;
        if n % 2 != 0 || !(app.len() + 2..600).contains(&n) { continue; }
        let (Some(s), Ok(k)) = (names.get(at..at + n), le::<4>(names, at + n + 109)) else { continue };
        // A real record has the type and count fields ahead of the number.
        if names.get(at + n + 80..at + n + 109).is_none() || k as usize >= count { continue; }
        let s = String::from_utf16_lossy(&s.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
        let rel = s[6..].replace('\\', "/");
        if rel.split('/').any(|c| c.is_empty() || c == "." || c == ".." || c.contains([':', '\0'])) { continue; }
        targets[k as usize].push(rel);
    }
    Ok(targets)
}

/// Unpacks everything but Windows programs into `out`; returns the file count.
/// An error from `progress` stops it.
pub fn unpack(path: &Path, out: &Path, mut progress: impl FnMut(f32) -> Res<()>) -> Res<usize> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let Contents { names, locs, files } = contents(&mut f)?;
    let targets = targets(&names, locs.len())?;
    let mut order: Vec<usize> = (0..locs.len()).filter(|&i| !targets[i].is_empty()).collect();
    order.sort_by_key(|&i| (locs[i].chunk, locs[i].offset));
    let total: u64 = order.iter().map(|&i| locs[i].size).sum::<u64>().max(1);
    let (mut done, mut count) = (0u64, 0);
    let mut stream: Option<(u64, u64, Lzma2Reader<Take<std::io::BufReader<File>>>)> = None;
    for i in order {
        let l = &locs[i];
        if stream.as_ref().is_none_or(|s| s.0 != l.chunk || s.1 > l.offset) {
            let at = files + l.chunk;
            let h = read_at(&mut f, at, 5)?;
            if &h[..4] != b"zlb\x1a" || l.packed < 1 || h[4] > 40 { return Err("unexpected compression in the installer".into()); }
            let dict = if h[4] == 40 { u32::MAX } else { (2 | (h[4] as u32 & 1)) << (h[4] / 2 + 11) };
            let src = std::io::BufReader::with_capacity(1 << 20, f.try_clone().map_err(|e| e.to_string())?).take(l.packed - 1);
            stream = Some((l.chunk, 0, Lzma2Reader::new(src, dict, None)));
        }
        let (_, pos, r) = stream.as_mut().unwrap();
        let bad = |e: std::io::Error| format!("couldn't unpack {}: {e}", targets[i][0]);
        std::io::copy(&mut r.by_ref().take(l.offset - *pos), &mut std::io::sink()).map_err(bad)?;
        if l.size > 512 << 20 { return Err("implausible file size in the installer".into()); }
        let mut d = Vec::with_capacity(l.size as usize);
        // In pieces, as a film is most of the work.
        while r.by_ref().take((l.size - d.len() as u64).min(4 << 20)).read_to_end(&mut d).map_err(bad)? > 0 { progress((done + d.len() as u64) as f32 / total as f32)?; }
        *pos = l.offset + l.size;
        done += l.size;
        let lower = targets[i][0].to_ascii_lowercase();
        // Programs go through another filter, and nothing here uses them.
        if lower.ends_with(".exe") || lower.ends_with(".dll") { continue; }
        if Sha256::digest(&d)[..] != l.sha { return Err(format!("{} doesn't match its checksum; download the installer again", targets[i][0])); }
        for t in &targets[i] {
            let to = out.join(t);
            fs::create_dir_all(to.parent().unwrap()).and_then(|_| fs::write(&to, &d)).map_err(|e| format!("couldn't write {}: {e}", to.display()))?;
            count += 1;
        }
    }
    if count == 0 { return Err("no game files found in this installer".into()); }
    Ok(count)
}

#[cfg(test)]
pub mod tests {
    /// An installer with these names and locations of files, and no files.
    pub fn exe(names: &[u8], locs: &[u8]) -> Vec<u8> {
        // A block is its own checksum, size and whether packed, then checksummed chunks.
        let block = |d: &[u8]| { let raw = d.chunks(4096).flat_map(|c| [&super::crc32(c).to_le_bytes()[..], c].concat()).collect::<Vec<_>>(); let h = [&(raw.len() as u32).to_le_bytes()[..], &[0]].concat(); [&super::crc32(&h).to_le_bytes()[..], &h, &raw].concat() };
        let mut exe = [b"MZ", &super::MAGIC[..], &2u32.to_le_bytes(), &[0; 48]].concat();
        exe[42..50].copy_from_slice(&66u64.to_le_bytes());
        let mut id = b"Inno Setup Setup Data (6.6.0)".to_vec();
        id.resize(64 + 53, 0);
        exe.extend([id, block(names), block(locs)].concat());
        exe
    }
    #[test]
    fn an_installer_with_next_to_no_names_is_an_error() {
        let dir = std::env::temp_dir().join(format!("thunder-brigade-inno-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("setup.exe"), exe(b"ab", b"")).unwrap();
        let r = super::unpack(&dir.join("setup.exe"), &dir, |_| Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(r.unwrap_err(), "no game files found in this installer");
    }
    #[test]
    fn crc_matches_the_standard_check_value() { assert_eq!(super::crc32(b"123456789"), 0xCBF4_3926); }
}
