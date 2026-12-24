//! Writes one picture twice, as shipped and redrawn, for side-by-side checks:
//! `upscale <game folder> <archive> <name> <frame> <scale> <out prefix>`
use thunder_brigade::assets::{cach::Archive, image, source::Source, scale, ui};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let c = Archive::parse(Source::open(a[1].as_ref()).unwrap().read(&a[2]).unwrap()).unwrap();
    let d = c.named(&a[3]).unwrap();
    let f = if a[2].starts_with("sprites") { ui::sprite(d) } else if a[3].ends_with("Font") { ui::font(d) } else { image::frames(d) }.unwrap();
    let b = &f[a[4].parse::<usize>().unwrap()];
    let s = a[5].parse().unwrap();
    let save = |n: &str, b: &ui::Bitmap| { let mut o = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", b.w, b.h).into_bytes(); o.extend(&b.rgba); std::fs::write(format!("{}{n}.pam", a[6]), o).unwrap(); };
    save("-before", b);
    let e = scale::enlarge(&a[3], a[4].parse().unwrap(), b, s);
    std::fs::write(format!("{}-at", a[6]), format!("{} {}", e.x, e.y)).unwrap();
    save("-after", &scale::enlarge(&a[3], a[4].parse().unwrap(), b, s));
}
