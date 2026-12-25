//! The game's own page descriptions in `Wrapper.dat`: what stands where on its
//! briefings, reports and information pages, and what their buttons do.
use super::cach::Archive;

/// A run of page text, or an instruction between two runs.
#[derive(Clone, Debug, PartialEq)]
pub enum Bit {
    Text(String), Style(usize),
    /// Text that the program fills in, by number.
    Insert(i32),
    /// Starts a link, or ends one.
    Link(Option<i32>),
    Tab,
    /// What follows ends at the next tab stop, or stands halfway to it.
    Right, Middle, Line,
}

/// How a piece of text looks. Colours are ARGB with 0 for solid: as written,
/// links, and links under the pointer; `back` is for what is behind the text.
#[derive(Clone, Debug, Default)]
pub struct Style { pub name: String, pub font: String, pub middle: bool, pub gap: f32, pub tabs: Vec<f32>, pub ink: [u32; 3], pub back: u32 }

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Text(Vec<Bit>),
    /// A picture's name, and what choosing it does.
    Picture(String, Option<i32>),
    /// A turning model, by its place in the list of models.
    Model(usize),
    Fill(u32),
    /// Spaces for the program to fill: the briefing's map, medals and the row
    /// of buttons that turn pages.
    Map, Medals, Turn,
    /// Read aloud, by its place in the list of recordings.
    Voice(usize),
}

/// Something on a page. `near` has the elements that its width, height, left and
/// top count from; the last two with an edge: 1 is the first, 2 the middle and 4
/// the last.
#[derive(Clone, Debug)]
pub struct Element { pub what: What, pub at: [f32; 4], pub near: [Option<usize>; 4], pub edge: [i32; 2] }

#[derive(Clone, Debug)]
pub struct Page { pub name: String, pub elements: Vec<Element> }

#[derive(Default)]
pub struct Book { pub pages: Vec<Page>, pub styles: Vec<Style>, pub models: Vec<String>, pub voices: Vec<String> }

/// What links do, other than open a page or go back some pages.
pub const REPLAY: i32 = -1;
pub const EXIT: i32 = -2;
pub const NEXT: i32 = -3;
pub const SAVE: i32 = -4;
pub const LOAD: i32 = -5;
pub const VOICE: i32 = -1024;
/// Going back is this and the number of pages to skip.
pub const BACK: i32 = 0x10000;

fn int(d: &[u8], o: usize) -> Result<i32, String> { d.get(o..o + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| "page data ended early".into()) }
fn name(d: &[u8]) -> String { d.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect() }

/// Text as the archive keeps it, with codes for tabs, styles and links.
fn coded(d: &[u8]) -> Result<Vec<Bit>, String> {
    let (mut out, mut i) = (vec![], 0);
    while let Some(&b) = d.get(i).filter(|b| **b != 0) {
        i += 1;
        let mut number = || { i += 4; int(d, i - 4) };
        let bit = match b {
            3 => Bit::Insert(number()?),
            8 => { let n = number()?; Bit::Link((n != i32::MAX).then_some(n)) }
            12 => Bit::Style(number()? as usize),
            _ => { let mut v = written(&(b as char).to_string(), &|_| None); match (v.pop(), out.last_mut()) { (Some(Bit::Text(c)), Some(Bit::Text(t))) => { t.push_str(&c); continue } (Some(b), _) => b, _ => continue } }
        };
        out.push(bit);
    }
    Ok(out)
}

/// Text as mission files have it, with tags. `page` finds the number of a page.
pub fn written(s: &str, page: &dyn Fn(&str) -> Option<i32>) -> Vec<Bit> {
    let mut out: Vec<Bit> = vec![];
    let mut add = |b: Bit| match (&b, out.last_mut()) { (Bit::Text(c), Some(Bit::Text(t))) => t.push_str(c), _ => out.push(b) };
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '\t' => add(Bit::Tab), '\r' => add(Bit::Right), '\x07' => add(Bit::Middle), '\n' => add(Bit::Line),
            '\\' if rest.starts_with('n') => { add(Bit::Line); rest = &rest[1..]; }
            '\\' if rest.starts_with(['/', '"']) => { add(Bit::Text(rest[..1].into())); rest = &rest[1..]; }
            '<' if rest.contains('>') => {
                let (tag, after) = rest.split_once('>').unwrap();
                rest = after;
                let low = tag.to_ascii_lowercase();
                match low.split_once('=').unwrap_or((&low, "")) {
                    ("br", _) => add(Bit::Line), ("t", _) => add(Bit::Tab), ("r", _) => add(Bit::Right), ("c", _) => add(Bit::Middle),
                    ("/l", _) => add(Bit::Link(None)),
                    ("link", _) => add(Bit::Link(page(&tag[5..]))),
                    ("usertext", n) => add(Bit::Insert(n.parse().unwrap_or(-1))),
                    _ => {}
                }
            }
            c => add(Bit::Text(c.into())),
        }
    }
    out
}

impl Book {
    pub fn parse(a: &Archive) -> Result<Self, String> {
        let list = |n: &str, size: usize| -> Result<Vec<Vec<u8>>, String> { Ok(a.named(n)?.chunks(size).map(<[u8]>::to_vec).collect()) };
        let styles = list("HyperTextStyle", 168)?.iter().filter(|d| d.len() == 168).map(|d| Ok(Style {
            name: name(&d[..32]), font: name(&d[32..64]), middle: int(d, 68)? == 2, gap: int(d, 72)? as f32,
            tabs: (0..16).map(|i| Ok(int(d, 80 + i * 4)? as f32)).collect::<Result<_, String>>()?,
            ink: [int(d, 144)? as u32, int(d, 148)? as u32, int(d, 152)? as u32], back: int(d, 156)? as u32,
        })).collect::<Result<_, String>>()?;
        let pictures: Vec<(String, Option<i32>)> = list("HyperTextImageIdx", 1088)?.iter().filter(|d| d.len() == 1088).map(|d| Ok((name(&d[..64]), if int(d, 84)? == 1 { Some(int(d, 64)?) } else { None }))).collect::<Result<_, String>>()?;
        let models = list("HyperTextModelIdx", 160)?.iter().map(|d| name(&d[..d.len().min(16)])).collect();
        let v = a.named("HyperTextVoiceIndex")?;
        let voices = v.get(4..).unwrap_or(&[]).chunks(68).map(name).collect();
        let d = a.named("HyperTextIndex")?;
        // Room for 1024 pages, then everything on them.
        let count = int(d, 0)? as usize;
        if count > 1024 { return Err("implausible page count".into()); }
        let mut pages = vec![];
        for p in 0..count {
            let at = 4 + p * 68;
            let (first, n) = (int(d, at + 60)? as usize, int(d, at + 64)? as usize);
            if n > 256 { return Err("implausible page".into()); }
            let elements = (first..first + n).map(|e| {
                let f = (0..16).map(|i| int(d, 4 + 1024 * 68 + e * 64 + i * 4)).collect::<Result<Vec<_>, _>>()?;
                let id = f[1] as usize;
                let what = match f[0] {
                    0 => What::Text(coded(a.named(&format!("HyperText{id}"))?)?),
                    1 => { let (n, to) = pictures.get(id).cloned().ok_or("page has an unknown picture")?; What::Picture(n, to) }
                    2 => What::Model(id), 3 => What::Voice(id), 4 => What::Fill(f[1] as u32), 5 => What::Map, 6 => What::Medals, _ => What::Turn,
                };
                let near = |i: usize| usize::try_from(f[i]).ok().filter(|k| *k < n);
                Ok(Element { what, at: [2, 3, 4, 5].map(|i| f[i] as f32), near: [near(6), near(7), near(8), near(10)], edge: [f[9], f[11]] })
            }).collect::<Result<_, String>>()?;
            pages.push(Page { name: name(&d[at..at + 60]), elements });
        }
        Ok(Book { pages, styles, models, voices })
    }
    pub fn find(&self, name: &str) -> Option<usize> { self.pages.iter().position(|p| p.name.eq_ignore_ascii_case(name)) }
    /// Mission text, with its links looked up.
    pub fn text(&self, s: &str) -> Vec<Bit> { written(s, &|n| self.find(n).map(|p| p as i32)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_and_codes_say_the_same() {
        let tags = written("a<br>b <link=Enora>Enora</l>\\/<usertext=0><r>c\\n", &|n| (n == "Enora").then_some(7));
        assert_eq!(tags, [Bit::Text("a".into()), Bit::Line, Bit::Text("b ".into()), Bit::Link(Some(7)), Bit::Text("Enora".into()), Bit::Link(None), Bit::Text("/".into()), Bit::Insert(0), Bit::Right, Bit::Text("c".into()), Bit::Line]);
        let mut d = b"a\nb \x08".to_vec();
        for (n, s) in [(7, "Enora\x08"), (i32::MAX, "/\x03"), (0, "\rc\n\0junk")] { d.extend(n.to_le_bytes()); d.extend(s.bytes()); }
        assert_eq!(coded(&d).unwrap(), tags);
        assert!(coded(b"\x03\x01").is_err());
    }
    #[test]
    fn stray_tags_are_harmless() { assert_eq!(written("1 < 2 <b>x", &|_| None), [Bit::Text("1 x".into())]); }
}
