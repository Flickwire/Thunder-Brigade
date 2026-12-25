//! Writes every HUD sprite frame as a PAM with its place on screen: `sprites <game folder> <out dir>`
use thunder_brigade::assets::{cach::Archive, source::Source, ui};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = Archive::parse(Source::open(a[1].as_ref()).unwrap().read("sprites.dat").unwrap()).unwrap();
    let mut n: Vec<_> = c.names.keys().filter(|n| *n != "Header Block").collect(); n.sort();
    for n in n { if let Ok(f) = ui::sprite(c.named(n).unwrap()) { println!("{n}: {}", f.iter().map(|b| format!("{},{} {}x{}", b.x, b.y, b.w, b.h)).collect::<Vec<_>>().join("  "));
        for (i, b) in f.iter().enumerate() { let mut o = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", b.w, b.h).into_bytes(); o.extend(&b.rgba); std::fs::write(format!("{}/{n}-{i:03}.pam", a[2]), o).unwrap(); } } }
}
