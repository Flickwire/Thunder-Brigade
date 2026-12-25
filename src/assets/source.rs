//! A read-only view of an install folder or a disc image (ISO 9660).
//! Input is untrusted: every offset and length is bounds-checked.
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 256 << 20;
const MAX_ENTRIES: usize = 100_000;
/// Where scenarios are, among them the player's own.
pub const SINGLES: &str = "single player scenarios/";

#[derive(Clone)]
enum Loc { Path(PathBuf), Extent { lba: u64 } }
struct Entry { size: u64, loc: Loc }

pub struct Source {
    pub root: PathBuf,
    entries: BTreeMap<String, Entry>,
    /// (bytes per raw sector, offset of the 2048 data bytes in it)
    sector: (u64, u64),
    /// A folder of the player's own scenarios, which stand in front of the copy's.
    /// It is looked at each time, and nothing is ever written to the copy.
    pub own: Option<PathBuf>,
}

/// What no file name may have on Windows; a `%` spells them out.
const BARRED: &str = "<>:\"/\\|?*%";

/// The file for a scenario of this name, in the player's folder.
pub fn file_name(name: &str) -> String {
    let spell = |c: char| format!("%{:02X}", c as u32);
    let mut s: String = name.trim().chars().map(|c| if c.is_control() || BARRED.contains(c) { spell(c) } else { c.into() }).collect();
    // Windows keeps some names for its devices, whatever follows a dot.
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit());
    if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) { s = spell(s.remove(0) as char) + &s; }
    s + ".sce"
}

/// The name that a file name stands for, without its ending.
fn spelled(stem: &str) -> String {
    let (mut out, mut rest) = (String::new(), stem);
    while let Some(c) = rest.chars().next() {
        let code = rest.strip_prefix('%').and_then(|r| r.get(..2)).and_then(|h| u8::from_str_radix(h, 16).ok()).map(char::from)
            .filter(|&c| c.is_ascii_control() || BARRED.contains(c) || (out.is_empty() && c.is_ascii_alphabetic()));
        out.push(code.unwrap_or(c));
        rest = &rest[if code.is_some() { 3 } else { c.len_utf8() }..];
    }
    out
}

/// A file of the copy to be read later, perhaps on another thread.
pub struct Later { root: PathBuf, sector: (u64, u64), size: u64, loc: Loc }
impl Later {
    pub fn read(&self) -> io::Result<Vec<u8>> {
        match &self.loc {
            Loc::Path(_) if self.size > MAX_FILE => Err(bad("file too large")),
            Loc::Path(p) => fs::read(p),
            Loc::Extent { lba } => read_extent(&mut File::open(&self.root)?, self.sector, *lba, self.size),
        }
    }
    /// Just the first `n` bytes, or all if there are fewer.
    pub fn start(mut self, n: u64) -> io::Result<Vec<u8>> {
        if let Loc::Path(p) = &self.loc { let mut d = vec![]; File::open(p)?.take(n).read_to_end(&mut d)?; return Ok(d); }
        self.size = self.size.min(n);
        self.read()
    }
}

fn read_extent(f: &mut File, (raw, off): (u64, u64), lba: u64, size: u64) -> io::Result<Vec<u8>> {
    if size > MAX_FILE { return Err(bad("file too large")); }
    if (lba + size.div_ceil(2048)) * raw > f.metadata()?.len() + raw { return Err(bad("file runs past end of image")); }
    let mut out = vec![0; size as usize];
    for (i, chunk) in out.chunks_mut(2048).enumerate() {
        if i == 0 || raw != 2048 { f.seek(SeekFrom::Start((lba + i as u64) * raw + off))?; }
        f.read_exact(chunk)?;
    }
    Ok(out)
}

fn bad(m: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, m.into()) }

/// Case-insensitive with forward slashes, as the original ran on Windows.
fn key(p: &str) -> String { p.replace('\\', "/").to_ascii_lowercase() }

impl Source {
    pub fn open(root: &Path) -> io::Result<Self> {
        if fs::metadata(root)?.is_dir() { Self::open_dir(root) } else { Self::open_iso(root) }
    }

    fn open_dir(root: &Path) -> io::Result<Self> {
        let mut entries = BTreeMap::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            // Whoever pointed at a whole drive can't read all of it.
            let list = match fs::read_dir(&dir) { Err(_) if dir != root => continue, l => l? };
            for e in list {
                let e = e?;
                let ty = e.file_type()?; // does not follow links, so we stay in root
                if ty.is_dir() {
                    stack.push(e.path());
                } else if ty.is_file() {
                    if entries.len() >= MAX_ENTRIES { return Err(bad("too many files; is this the game folder?")); }
                    let path = e.path();
                    let rel = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                    entries.insert(key(&rel), Entry { size: e.metadata()?.len(), loc: Loc::Path(path) });
                }
            }
        }
        Ok(Self { root: root.into(), entries, sector: (2048, 0), own: None })
    }

    fn open_iso(root: &Path) -> io::Result<Self> {
        let mut f = File::open(root)?;
        // Plain ISO, then raw 2352-byte dumps in mode 1 and mode 2.
        let sector = [(2048, 0), (2352, 16), (2352, 24)].into_iter()
            .find(|&(size, off)| {
                let mut id = [0u8; 6];
                f.seek(SeekFrom::Start(16 * size + off)).is_ok() && f.read_exact(&mut id).is_ok() && &id == b"\x01CD001"
            })
            .ok_or_else(|| bad("not a folder or an ISO 9660 disc image"))?;
        let mut s = Self { root: root.into(), entries: BTreeMap::new(), sector, own: None };
        let pvd = read_extent(&mut f, s.sector, 16, 2048)?;
        let le = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as u64;
        let mut stack = vec![(String::new(), le(&pvd, 158), le(&pvd, 166))];
        let mut seen = HashSet::new();
        while let Some((dir, lba, size)) = stack.pop() {
            if !seen.insert(lba) { continue; } // a crafted image can loop
            if size > 16 << 20 { return Err(bad("oversized directory in image")); }
            let data = read_extent(&mut f, s.sector, lba, size)?;
            let mut o = 0;
            while o < data.len() {
                let len = data[o] as usize;
                if len == 0 { o = (o / 2048 + 1) * 2048; continue; }
                if len < 34 || o + len > data.len() { return Err(bad("corrupt directory record")); }
                let r = &data[o..o + len];
                o += len;
                let nlen = r[32] as usize;
                if 33 + nlen > len { return Err(bad("corrupt file name")); }
                let name = &r[33..33 + nlen];
                if name == [0] || name == [1] { continue; }
                let name = String::from_utf8_lossy(name);
                let name = name.split(';').next().unwrap().trim_end_matches('.');
                let path = if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
                let (lba, size) = (le(r, 2), le(r, 10));
                if r[25] & 2 != 0 { stack.push((path, lba, size)); }
                else if s.entries.len() >= MAX_ENTRIES { return Err(bad("too many files in image")); }
                else { s.entries.insert(key(&path), Entry { size, loc: Loc::Extent { lba } }); }
            }
        }
        Ok(s)
    }

    /// Whether this is a raw image, which can hold a CD's music.
    pub fn raw(&self) -> bool { self.sector.0 != 2048 }

    /// Where the game itself is, which can be a folder further in than the one given.
    pub fn game_folder(&self) -> Option<PathBuf> {
        self.entries.iter().filter(|(k, _)| k.rsplit('/').next() == Some("3dmodels.dat")).min_by_key(|(k, _)| k.len())
            .and_then(|(_, e)| match &e.loc { Loc::Path(p) => p.parent().map(Path::to_path_buf), Loc::Extent { .. } => None })
    }

    /// The player's own scenarios: what each is called here, and its file.
    fn own_files(&self) -> impl Iterator<Item = (String, PathBuf)> {
        self.own.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten().map(|f| f.path()).filter(|p| p.is_file())
            .filter_map(|p| { let n = key(&format!("{SINGLES}{}", p.file_name()?.to_str()?)); n.ends_with(".sce").then_some((n, p)) })
    }
    /// The player's file of a scenario, if there is one.
    pub fn own_file(&self, path: &str) -> Option<PathBuf> {
        let want = key(path);
        if !want.starts_with(SINGLES) || !want.ends_with(".sce") { return None; }
        self.own_files().find(|f| f.0 == want).map(|f| f.1)
    }

    /// A scenario's name as its file has it, capitals and all. None if that isn't
    /// known, or is all in one case in the game copy.
    pub fn title(&self, path: &str) -> Option<String> {
        let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let Some(p) = self.own_file(path) { return stem(&p).map(|s| spelled(&s)); }
        match &self.entries.get(&key(path))?.loc {
            Loc::Path(p) => stem(p).filter(|s| s.chars().any(char::is_uppercase) && s.chars().any(char::is_lowercase)),
            Loc::Extent { .. } => None,
        }
    }

    pub fn list(&self) -> impl Iterator<Item = (Cow<'_, str>, u64)> {
        let mut all: BTreeMap<Cow<str>, u64> = self.entries.iter().map(|(k, e)| (k.as_str().into(), e.size)).collect();
        for (name, path) in self.own_files() { all.insert(name.into(), fs::metadata(path).map_or(0, |m| m.len())); }
        all.into_iter()
    }

    pub fn read(&self, path: &str) -> io::Result<Vec<u8>> { self.later(path)?.read() }
    /// Finds a file, but leaves reading it for when it's wanted.
    pub fn later(&self, path: &str) -> io::Result<Later> {
        if let Some(p) = self.own_file(path) { return Ok(Later { root: self.root.clone(), sector: self.sector, size: fs::metadata(&p)?.len(), loc: Loc::Path(p) }); }
        let e = self.entries.get(&key(path)).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{path} is not in your copy")))?;
        Ok(Later { root: self.root.clone(), sector: self.sector, size: e.size, loc: e.loc.clone() })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Minimal image: /DATA/LEVEL.RAW, optionally wrapped in raw sectors.
    pub fn iso(payload: &[u8], raw: bool) -> Vec<u8> {
        fn rec(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
            let len = (33 + name.len() + 1) & !1;
            let mut r = vec![0; len];
            r[0] = len as u8;
            r[2..6].copy_from_slice(&lba.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = if dir { 2 } else { 0 };
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        }
        let mut img = vec![0u8; 20 * 2048];
        img[16 * 2048..16 * 2048 + 6].copy_from_slice(b"\x01CD001");
        let r = rec(&[0], 18, 2048, true);
        img[16 * 2048 + 156..16 * 2048 + 156 + r.len()].copy_from_slice(&r);
        let r = rec(b"DATA", 19, 2048, true);
        img[18 * 2048..18 * 2048 + r.len()].copy_from_slice(&r);
        let r = rec(b"LEVEL.RAW;1", 20, payload.len() as u32, false);
        img[19 * 2048..19 * 2048 + r.len()].copy_from_slice(&r);
        img.extend_from_slice(payload);
        img.resize(img.len().div_ceil(2048) * 2048, 0);
        if !raw { return img; }
        img.chunks(2048).flat_map(|c| [&[0u8; 16][..], c, &[0u8; 288][..]].concat()).collect()
    }
    pub fn temp(name: &str, data: &[u8]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("thunder-brigade-{}-{name}", std::process::id()));
        fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn reads_plain_and_raw_images() {
        let payload: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
        for raw in [false, true] {
            let p = temp(&format!("a{raw}.iso"), &iso(&payload, raw));
            let s = Source::open(&p).unwrap();
            assert_eq!(s.list().map(|f| (f.0.into_owned(), f.1)).collect::<Vec<_>>(), [("data/level.raw".into(), 5000)]);
            assert_eq!(s.read("DATA\\Level.raw").unwrap(), payload);
            fs::remove_file(p).unwrap();
        }
    }
    #[test]
    fn finds_the_game_inside_a_folder() {
        let top = std::env::temp_dir().join(format!("thunder-brigade-{}-top", std::process::id()));
        let game = top.join("GOG Games").join("Thunder Brigade");
        fs::create_dir_all(game.join("Planets")).unwrap();
        fs::write(game.join("3dModels.DAT"), b"x").unwrap();
        fs::write(game.join("Planets").join("A.lcs"), b"y").unwrap();
        assert_eq!(Source::open(&top).unwrap().game_folder(), Some(game.clone()));
        assert_eq!(Source::open(&game).unwrap().read("planets\\a.LCS").unwrap(), b"y");
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn the_players_scenarios_stand_in_front() {
        let top = std::env::temp_dir().join(format!("thunder-brigade-{}-own", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let (game, own) = (top.join("game"), top.join("own"));
        fs::create_dir_all(game.join("Single Player Scenarios")).unwrap();
        fs::write(game.join("Single Player Scenarios").join("Yazz Offense.sce"), b"theirs").unwrap();
        let mut s = Source::open(&game).unwrap();
        s.own = Some(own.clone());
        let names = |s: &Source| s.list().map(|f| (f.0.into_owned(), f.1)).collect::<Vec<_>>();
        let yazz = "single player scenarios/yazz offense.sce";
        // No folder yet, then one made while the game runs.
        assert_eq!((names(&s), s.title(yazz).as_deref()), (vec![(yazz.into(), 6)], Some("Yazz Offense")));
        fs::create_dir_all(own.join("a folder.sce")).unwrap();
        fs::write(own.join("notes.txt"), b"x").unwrap();
        fs::write(own.join("YAZZ offense.SCE"), b"mine!").unwrap();
        fs::write(own.join("aaa.sce"), b"new").unwrap();
        assert_eq!(names(&s), [("single player scenarios/aaa.sce".into(), 3), (yazz.to_string(), 5)]);
        assert_eq!(s.read("Single Player Scenarios\\Yazz Offense.sce").unwrap(), b"mine!");
        assert_eq!((s.later(yazz).unwrap().read().unwrap(), s.title(yazz).as_deref()), (b"mine!".to_vec(), Some("YAZZ offense")));
        assert!(s.read("single player scenarios/../own/aaa.sce").is_err() && s.read("aaa.sce").is_err());
        assert_eq!(fs::read(game.join("Single Player Scenarios").join("Yazz Offense.sce")).unwrap(), b"theirs");
        fs::remove_dir_all(top).unwrap();
    }
    #[test]
    fn names_make_safe_files() {
        for (name, file) in [("My Map", "My Map.sce"), (" a/b\\c:?* ", "a%2Fb%5Cc%3A%3F%2A.sce"), ("con", "%63on.sce"), ("Lpt1.x", "%4Cpt1.x.sce"), ("Conway", "Conway.sce"), ("100%", "100%25.sce"), ("..", "...sce"), ("Été", "Été.sce")] {
            assert_eq!(file_name(name), file);
            assert_eq!(spelled(file.strip_suffix(".sce").unwrap()), name.trim());
        }
        // Files named by hand keep what stands for nothing.
        for s in ["50%", "a%41b", "%zz", "%é"] { assert_eq!(spelled(s), s); }
    }
    #[test]
    fn corrupt_images_error_instead_of_panicking() {
        let good = iso(&[1; 4096], false);
        for i in 0..4000usize {
            let mut b = good.clone();
            let at = 16 * 2048 + (i * 7919) % (4 * 2048);
            b[at] = (i * 31) as u8;
            b[18 * 2048 + i % 48] = (i * 13) as u8;
            let p = temp("fuzz.iso", &b);
            if let Ok(s) = Source::open(&p) {
                let names: Vec<String> = s.list().map(|e| e.0.to_string()).collect();
                for n in names { let _ = s.read(&n); }
            }
        }
        let _ = fs::remove_file(std::env::temp_dir().join(format!("thunder-brigade-{}-fuzz.iso", std::process::id())));
    }
}
