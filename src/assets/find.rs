//! Looks through a folder, such as Downloads, for copies of the game to set up.
//! What's in there can be anything: only files that are likely by name and size are
//! opened, only their first parts are read, and what can't be read is passed over.
use super::{cd::{self, Sheet}, inno, source::Source};
use std::{collections::{HashSet, VecDeque}, fs, path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering::Relaxed}, time::SystemTime};

/// Folders this far in are looked at, and at most this much of what's there.
const DEEP: usize = 2;
const IN_ONE: usize = 20_000;
const IN_ALL: usize = 200_000;
const OPENED: usize = 200;
/// The smallest an installer or image could be, in bytes.
const LEAST: u64 = 16 << 20;

/// The best first: what has everything, then what may lack music.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind { Installer, Sheet, Raw, Folder, Plain }

#[derive(Clone, Debug, PartialEq)]
pub struct Found { pub kind: Kind, pub path: PathBuf, pub time: Option<SystemTime> }
impl Found {
    /// Puts it in its place in a list: the best first, and of the same kind the newest.
    pub fn insert(self, list: &mut Vec<Found>) {
        let i = list.partition_point(|f| f.kind.cmp(&self.kind).then(self.time.cmp(&f.time)).then_with(|| f.path.cmp(&self.path)).is_lt());
        list.insert(i, self);
    }
}

fn ending(p: &Path) -> String { p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default() }

/// Whether an installed game is in this folder itself.
pub fn installed(dir: &Path) -> bool {
    let list = |d: &Path| fs::read_dir(d).into_iter().flatten().take(IN_ONE).flatten();
    let is = |e: &fs::DirEntry, n: &str| e.file_name().eq_ignore_ascii_case(n);
    list(dir).any(|e| is(&e, "3dmodels.dat")) && list(dir).filter(|e| is(e, "planets")).any(|d| list(&d.path()).any(|e| ending(&e.path()) == "lcs"))
}

/// Tells `found` of each copy as it's found, until it's all done or `stop` is set.
pub fn look(root: &Path, stop: &AtomicBool, mut found: impl FnMut(Found)) {
    let (mut dirs, mut seen, mut left) = (VecDeque::from([(root.to_path_buf(), 0)]), HashSet::new(), IN_ALL);
    let mut files = vec![];
    while let Some((dir, depth)) = dirs.pop_front() {
        // Links can lead back to where we've been.
        if !fs::canonicalize(&dir).is_ok_and(|d| seen.insert(d)) { continue; }
        if installed(&dir) {
            found(Found { kind: Kind::Folder, time: fs::metadata(&dir).and_then(|m| m.modified()).ok(), path: dir });
            continue;
        }
        let Ok(list) = fs::read_dir(&dir) else { continue };
        for e in list.take(IN_ONE.min(left)) {
            if stop.load(Relaxed) { return; }
            left -= 1;
            let Ok(e) = e else { continue };
            let (path, Ok(ty)) = (e.path(), e.file_type()) else { continue };
            let least = match ending(&path).as_str() { "cue" => 1, "exe" | "bin" | "img" | "iso" => LEAST, _ => u64::MAX };
            if ty.is_dir() || ty.is_symlink() || least < u64::MAX {
                // Follows links. Pipes and devices are neither, and never opened.
                let Ok(m) = fs::metadata(&path) else { continue };
                if m.is_dir() { if depth < DEEP { dirs.push_back((path, depth + 1)); } }
                else if m.is_file() && m.len() >= least { files.push((path, m.modified().ok())); }
            }
        }
    }
    // Likely names come first, as there's a limit, and sheets before their images.
    let likely = |p: &Path| p.file_name().is_some_and(|n| { let n = n.to_string_lossy().to_ascii_lowercase(); n.contains("thunder") || n.contains("brigade") });
    files.sort_by_cached_key(|(p, _)| (!likely(p), ending(p) != "cue"));
    files.truncate(OPENED);
    files.sort_by_key(|(p, _)| ending(p) != "cue");
    let mut named = HashSet::new();
    for (path, time) in files {
        if stop.load(Relaxed) { return; }
        let Ok(real) = fs::canonicalize(&path) else { continue };
        let kind = match ending(&path).as_str() {
            "exe" => inno::is_ours(&path).then_some(Kind::Installer),
            "cue" => Sheet::open(&path).ok().and_then(|s| {
                if fs::canonicalize(&s.image).is_ok_and(|i| named.contains(&i)) { return None; }
                image(&s.image)?;
                named.extend(s.files().filter_map(|f| fs::canonicalize(f).ok()));
                Some(Kind::Sheet)
            }),
            _ if named.contains(&real) => None,
            _ => image(&path),
        };
        if let Some(kind) = kind && named.insert(real) { found(Found { kind, path, time }); }
    }
}

/// What kind of image of this game's disc this is, if it is one.
fn image(p: &Path) -> Option<Kind> {
    let s = Source::open(p).ok()?;
    let ours = cd::is_ours(&s) || (s.list().any(|f| f.0 == "3dmodels.dat") && s.list().any(|f| f.0.ends_with(".lcs")));
    ours.then_some(if s.raw() { Kind::Raw } else { Kind::Plain })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs::File;

    /// An installer that lists one file, as big as a real one but mostly a hole.
    pub fn installer(p: &Path, file: &str) {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let name = wide(&format!("{{app}}\\{file}"));
        let names = [&[0; 4][..], &(name.len() as u32).to_le_bytes(), &name, &[0; 200]].concat();
        fs::write(p, inno::tests::exe(&names, &[0; 89])).unwrap();
        File::options().write(true).open(p).unwrap().set_len(LEAST).unwrap();
    }
    /// An image of a disc with a cabinet that lists one planet, or with something else.
    pub fn disc(p: &Path, ours: bool, raw: bool) {
        let mut d = super::super::source::tests::iso(&if ours { cd::tests::sample() } else { b"other".to_vec() }, false);
        // The image's one folder becomes its root, and its one file the cabinet.
        d[16 * 2048 + 158] = 19;
        let at = 19 * 2048;
        d[at + 32..at + 33 + 11].copy_from_slice(b"\x0bDATA1.CAB;1");
        if raw { d = d.chunks(2048).flat_map(|c| [&[0; 16][..], c, &[0; 288]].concat()).collect(); }
        fs::write(p, d).unwrap();
        File::options().write(true).open(p).unwrap().set_len(LEAST / 2352 * 2352 + 2352).unwrap();
    }
    pub fn game(dir: &Path) {
        fs::create_dir_all(dir.join("Planets")).unwrap();
        for f in ["3dModels.dat", "sound.dat", "sprites.dat", "Wrapper.dat", "Planets/A.lcs", "a.sce"] { fs::write(dir.join(f), b"x").unwrap(); }
    }
    pub fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("thunder-brigade-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn all(root: &Path) -> Vec<(Kind, String)> {
        let mut l = vec![];
        look(root, &AtomicBool::new(false), |f| f.insert(&mut l));
        l.iter().map(|f| (f.kind, f.path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"))).collect()
    }

    #[test]
    fn copies_are_told_by_what_is_in_them_and_the_best_is_first() {
        let d = temp("find");
        assert_eq!(all(&d.join("none")), []);
        installer(&d.join("anything.exe"), "3dModels.dat");
        installer(&d.join("Thunder Brigade.exe"), "other.dat");
        fs::write(d.join("small.exe"), b"MZ").unwrap();
        disc(&d.join("plain.iso"), true, false);
        disc(&d.join("raw.img"), true, true);
        disc(&d.join("other game.bin"), false, true);
        File::create(d.join("music.bin")).unwrap().set_len(LEAST).unwrap();
        for g in ["one", "a/two", "a/b/too deep"] { game(&d.join(g)); }
        // A folder with only some of the game's files isn't one.
        fs::create_dir_all(d.join("part/planets")).unwrap();
        fs::write(d.join("part/3dmodels.dat"), b"x").unwrap();
        let mut got = all(&d);
        assert_eq!(got.iter().map(|f| f.0).collect::<Vec<_>>(), [Kind::Installer, Kind::Raw, Kind::Folder, Kind::Folder, Kind::Plain]);
        got.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(got.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["a/two", "anything.exe", "one", "plain.iso", "raw.img"]);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_sheet_stands_for_its_images() {
        let d = temp("sheets");
        disc(&d.join("track 1.bin"), true, true);
        fs::write(d.join("track 2.bin"), vec![1; 2352 * 10]).unwrap();
        let cue = "FILE \"track 1.bin\" BINARY\n TRACK 01 MODE1/2352\n  INDEX 01 00:00:00\nFILE \"track 2.bin\" BINARY\n TRACK 02 AUDIO\n  INDEX 01 00:00:00\n";
        fs::write(d.join("disc.cue"), cue).unwrap();
        assert_eq!(all(&d), [(Kind::Sheet, "disc.cue".into())]);
        // One that can't be followed leaves the image to be chosen.
        fs::write(d.join("disc.cue"), cue.replace("track 2", "track 3")).unwrap();
        assert_eq!(all(&d), [(Kind::Raw, "track 1.bin".into())]);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn the_newest_of_a_kind_is_first() {
        let at = |s| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let mut l = vec![];
        for (kind, name, t) in [(Kind::Plain, "p", at(9)), (Kind::Installer, "old", at(1)), (Kind::Installer, "new", at(5)), (Kind::Installer, "unknown", None), (Kind::Sheet, "s", at(9))] { Found { kind, path: name.into(), time: t }.insert(&mut l); }
        assert_eq!(l.iter().map(|f| f.path.to_str().unwrap()).collect::<Vec<_>>(), ["new", "old", "unknown", "s", "p"]);
    }
    #[cfg(unix)]
    #[test]
    fn links_in_circles_pipes_and_closed_folders_do_no_harm() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let d = temp("links");
        fs::create_dir_all(d.join("a")).unwrap();
        game(&d.join("game"));
        for (to, from) in [("..", "a/up"), (".", "self"), ("nowhere", "gone"), ("gone2.exe", "gone2.exe"), ("../game", "a/same")] { symlink(to, d.join(from)).unwrap(); }
        assert!(std::process::Command::new("mkfifo").arg(d.join("pipe.iso")).status().unwrap().success());
        fs::create_dir_all(d.join("closed")).unwrap();
        fs::set_permissions(d.join("closed"), fs::Permissions::from_mode(0)).unwrap();
        assert_eq!(all(&d), [(Kind::Folder, "game".into())]);
        // It can be called off.
        look(&d, &AtomicBool::new(true), |f| assert_eq!(f.kind, Kind::Folder));
        fs::set_permissions(d.join("closed"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(d).unwrap();
    }
}
