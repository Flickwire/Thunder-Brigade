//! Lists what's on a disc image or in a folder: `list <path>`
fn main() { let s = thunder_brigade::assets::source::Source::open(std::env::args().nth(1).unwrap().as_ref()).unwrap(); for (n, z) in s.list() { println!("{z:>10} {n}"); } }
