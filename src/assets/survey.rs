//! Describes every file in a copy so unknown formats are visible, not ignored.
use super::source::Source;

pub struct Finding { pub path: String, pub size: u64, pub kind: &'static str, pub known: bool, pub entropy: f32, pub note: String }

fn entropy(d: &[u8]) -> f32 {
    if d.is_empty() { return 0.0; }
    let mut c = [0u32; 256];
    d.iter().for_each(|&b| c[b as usize] += 1);
    -c.iter().filter(|&&n| n > 0).map(|&n| { let p = n as f32 / d.len() as f32; p * p.log2() }).sum::<f32>()
}

pub fn identify(d: &[u8]) -> (&'static str, bool) {
    let at = |o: usize, m: &[u8]| d.get(o..o + m.len()) == Some(m);
    if at(0, b"RIFF") && at(8, b"WAVE") { ("wav audio", true) }
    else if at(0, b"RIFF") && at(8, b"AVI ") { ("avi video", true) }
    else if at(0, b"BM") && d.len() > 54 { ("bmp image", true) }
    else if at(0, b"\x0a\x05\x01\x08") { ("pcx image", true) }
    else if at(0, b"MThd") { ("midi music", true) }
    else if at(0, b"MZ") { ("windows program", true) }
    else if at(0, b"ISc(") { ("installshield cabinet", true) }
    else if at(0, b"MSCF") { ("ms cabinet", true) }
    else if at(0, b"PK\x03\x04") { ("zip archive", true) }
    else if at(0, b"FORM") { ("iff container", false) }
    else if !d.is_empty() && d.iter().take(4096).all(|&b| b >= 32 || matches!(b, 9 | 10 | 13 | 26)) { ("text", true) }
    else { ("UNKNOWN", false) }
}

/// Square power-of-two grids this file could hold, allowing a short header.
fn grids(size: u64) -> String {
    let mut v = vec![];
    for shift in 6..=11 {
        let n = 1u64 << shift;
        for (bytes, name) in [(1, "u8"), (2, "u16"), (3, "rgb")] {
            let need = n * n * bytes;
            if size >= need && size - need <= 1078 { v.push(format!("{n}x{n} {name} +{}", size - need)); }
        }
    }
    v.join(", ")
}

pub fn run(s: &Source) -> Vec<Finding> {
    s.list().map(|(path, size)| match s.read(&path) {
        Ok(d) => {
            let (kind, known) = identify(&d);
            let head: String = d.iter().take(16).map(|b| format!("{b:02x}")).collect();
            let g = grids(size);
            let note = if known { String::new() } else if g.is_empty() { format!("head={head}") } else { format!("head={head} maybe-grid={g}") };
            Finding { path: path.into(), size, kind, known, entropy: entropy(&d), note }
        }
        Err(e) => Finding { path: path.into(), size, kind: "UNREADABLE", known: false, entropy: 0.0, note: e.to_string() },
    }).collect()
}

pub fn report(f: &[Finding]) -> String {
    let mut o = String::from("kind\tsize\tentropy\tpath\tnotes\n");
    for x in f {
        // Names come from the image; keep control characters out of the terminal.
        let path: String = x.path.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
        o += &format!("{}\t{}\t{:.2}\t{}\t{}\n", x.kind, x.size, x.entropy, path, x.note);
    }
    let known = f.iter().filter(|x| x.known).count();
    o += &format!("\n{} files: {known} identified, {} still to work out\n", f.len(), f.len() - known);
    if f.iter().any(|x| x.kind == "installshield cabinet") {
        o += "Data is packed in InstallShield cabinets: install the game once, then point this at the installed folder.\n";
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flags_unknowns_and_grid_candidates() {
        assert_eq!(identify(b"RIFF\0\0\0\0WAVEfmt "), ("wav audio", true));
        assert_eq!(identify(&[0, 1, 2, 200]), ("UNKNOWN", false));
        assert!(grids(256 * 256 + 16).contains("256x256 u8 +16"));
        assert!(grids(1000).is_empty());
    }
}
