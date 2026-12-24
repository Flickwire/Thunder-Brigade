//! Lists the interface pictures in an archive: `pictures <game folder> [name out.pam]`
use thunder_brigade::assets::{cach::Archive, image, source::Source};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = Archive::parse(Source::open(a[1].as_ref()).unwrap().read("wrapper.dat").unwrap()).unwrap();
    let mut n: Vec<_> = c.names.keys().cloned().collect(); n.sort();
    for n in n { if let Ok(f) = c.named(&n).map_err(|e| e.to_string()).and_then(|d| image::frames(d)) { if let Some(b) = f.first() { println!("{n}: {} at {},{} {}x{}", f.len(), b.x, b.y, b.w, b.h);
        if a.get(2) == Some(&n) { for (i, b) in f.iter().enumerate() { let mut o = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", b.w, b.h).into_bytes(); o.extend(&b.rgba); std::fs::write(format!("{}{i}.pam", a[3]), o).unwrap(); } } } } }
}
