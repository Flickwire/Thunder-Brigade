//! Lays out and draws the game's own pages, as `Wrapper.dat` describes them, and
//! the windows that some of them stand in.
use crate::hud::Pen;
use glam::{Vec2, Vec4, vec2, vec4};
use std::collections::HashMap;
use thunder_brigade::assets::{page::{Bit, Book, Page, VOICE, What}, ui::Atlas};

/// Text for the program to fill in, by number.
pub type Inserts = HashMap<i32, Vec<Bit>>;
/// A plain piece of text, which may hold tabs and line ends.
pub fn plain(s: &str) -> Vec<Bit> { thunder_brigade::assets::page::written(&s.replace('<', "\u{1}"), &|_| None).into_iter().map(|b| match b { Bit::Text(t) => Bit::Text(t.replace('\u{1}', "<")), b => b }).collect() }

struct Run { at: Vec2, w: f32, text: String, style: usize, spot: Option<usize> }
/// Something to choose: where it is, what it does, and which group lights up with it.
pub struct Spot { pub r: [f32; 4], pub link: i32, group: usize, element: usize }
/// A page with everything in its place, from the page's top left.
#[derive(Default)]
pub struct Laid { rects: Vec<[f32; 4]>, runs: Vec<Vec<Run>>, pub spots: Vec<Spot>, pub size: Vec2 }

pub fn inside(r: [f32; 4], p: Vec2) -> bool { p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3] }

#[derive(Clone, Copy)]
struct Letter { c: char, style: usize, link: Option<(i32, usize)> }
enum Piece { Letter(Letter), Tab, Right, Middle }

/// Breaks text into lines, and gives its height.
fn flow(bits: &[Bit], wide: f32, book: &Book, a: &Atlas, fill: &Inserts, group: &mut usize) -> (Vec<(Run, Option<(i32, usize)>)>, f32) {
    fn unroll(bits: &[Bit], fill: &Inserts, now: &mut (usize, Option<(i32, usize)>), group: &mut usize, lines: &mut Vec<(usize, Vec<Piece>)>) {
        for b in bits {
            match b {
                Bit::Text(t) => { let (style, link) = *now; let l = lines.last_mut().unwrap(); l.0 = style; l.1.extend(t.chars().map(|c| Piece::Letter(Letter { c, style, link }))); }
                Bit::Style(s) => { now.0 = *s; let l = lines.last_mut().unwrap(); if l.1.is_empty() { l.0 = *s; } }
                Bit::Link(to) => { *group += 1; now.1 = to.map(|t| (t, *group)); }
                Bit::Tab => lines.last_mut().unwrap().1.push(Piece::Tab), Bit::Right => lines.last_mut().unwrap().1.push(Piece::Right), Bit::Middle => lines.last_mut().unwrap().1.push(Piece::Middle),
                Bit::Line => lines.push((now.0, vec![])),
                Bit::Insert(n) => if let Some(b) = fill.get(n) { unroll(b, fill, now, group, lines); },
            }
        }
    }
    let mut lines = vec![(0, vec![])];
    unroll(bits, fill, &mut (0, None), group, &mut lines);
    if lines.len() > 1 && lines.last().unwrap().1.is_empty() { lines.pop(); }
    let style = |i: usize| book.styles.get(i).or(book.styles.first());
    let tall = |i: usize| style(i).map_or(0.0, |s| a.frames(&s.font).first().map_or(0.0, |f| f.h).max(a.frames(&s.font).get(65).map_or(0.0, |f| f.h)));
    let width = |l: &Letter| style(l.style).and_then(|s| a.frames(&s.font).get(l.c as usize)).map_or(0.0, |g| g.w);
    let mut out: Vec<(Run, Option<(i32, usize)>)> = vec![];
    let mut y = 0.0;
    let mut place = |letters: &[Letter], mut x: f32, y: f32| for (i, l) in letters.iter().enumerate() {
        let w = width(l);
        match out.last_mut() {
            Some((r, link)) if i > 0 && *link == l.link && r.style == l.style => { r.text.push(l.c); r.w += w; }
            _ => out.push((Run { at: vec2(x, y), w, text: l.c.into(), style: l.style, spot: None }, l.link)),
        }
        x += w;
    };
    for (s, line) in lines {
        let gap = style(s).map_or(0.0, |s| s.gap);
        let step = tall(s) + gap;
        if line.iter().any(|p| !matches!(p, Piece::Letter(_))) {
            // Between tab stops, text starts at the first, ends at the second, or
            // stands halfway.
            let tabs = &style(s).unwrap().tabs;
            let cells: Vec<&[Piece]> = line.split(|p| matches!(p, Piece::Tab)).collect();
            for (i, cell) in cells.iter().enumerate() {
                let stop = |i: usize| tabs.get(i).copied().unwrap_or(wide);
                let (from, to) = (if i == 0 { 0.0 } else { stop(i - 1) }, if i + 1 < cells.len() { stop(i) } else { wide });
                let mut mode = 0;
                for part in cell.chunk_by(|_, b| matches!(b, Piece::Letter(_))) {
                    let letters: Vec<Letter> = part.iter().filter_map(|p| if let Piece::Letter(l) = p { Some(*l) } else { None }).collect();
                    match part[0] { Piece::Right => mode = 2, Piece::Middle => mode = 1, _ => {} }
                    let w: f32 = letters.iter().map(width).sum();
                    place(&letters, match mode { 2 => to - w, 1 => (from + to - w) / 2.0, _ => from }, y + gap / 2.0);
                }
            }
            y += step;
            continue;
        }
        let letters: Vec<Letter> = line.iter().filter_map(|p| if let Piece::Letter(l) = p { Some(*l) } else { None }).collect();
        let mut from = 0;
        loop {
            let (mut end, mut x) = (from, 0.0);
            while end < letters.len() && x + width(&letters[end]) <= wide { x += width(&letters[end]); end += 1; }
            let mut next = end;
            // Break at the last space that fits, if there is one after the indent.
            if end < letters.len() && letters[end].c != ' ' {
                if let Some(s) = letters[from..end].iter().rposition(|l| l.c == ' ').filter(|s| letters[from..from + s].iter().any(|l| l.c != ' ')) { end = from + s; next = end; } else if end == from { end += 1; next = end; }
            }
            while next < letters.len() && next > from && letters[next].c == ' ' { next += 1; }
            let row = &letters[from..end];
            let x = if style(s).is_some_and(|s| s.middle) { (wide - row.iter().map(width).sum::<f32>()) / 2.0 } else { 0.0 };
            place(row, x, y + gap / 2.0);
            y += step;
            if next >= letters.len() { break; }
            from = next;
        }
    }
    (out, y)
}

pub fn lay(book: &Book, page: &Page, a: &Atlas, fill: &Inserts) -> Laid {
    let mut l = Laid::default();
    let mut group = 0;
    for (i, e) in page.elements.iter().enumerate() {
        let near = |k: usize| e.near[k].and_then(|n| l.rects.get(n)).copied();
        let size = [near(0).map_or(0.0, |r| r[2]), near(1).map_or(0.0, |r| r[3])];
        let edge = |k: usize| near(2 + k).map_or(0.0, |r| r[k] + match e.edge[k] { 2 => r[2 + k] / 2.0, 4 => r[2 + k], _ => 0.0 });
        let (x, y) = (e.at[0] + edge(0), e.at[1] + edge(1));
        let (mut w, mut h) = (e.at[2] + size[0], e.at[3] + size[1]);
        let mut runs = vec![];
        match &e.what {
            What::Text(bits) => {
                let (r, tall) = flow(bits, if w > 0.0 { w } else { 1e6 }, book, a, fill, &mut group);
                if w <= 0.0 { w = r.iter().map(|(r, _)| r.at.x + r.w).fold(0.0, f32::max); }
                // The height given is only the least there is.
                h = h.max(tall);
                for (mut r, link) in r {
                    r.at += vec2(x, y);
                    if let Some((to, group)) = link { r.spot = Some(l.spots.len()); l.spots.push(Spot { r: [r.at.x, r.at.y - 1.0, r.w, 16.0], link: to, group, element: i }); }
                    runs.push(r);
                }
            }
            What::Picture(n, to) => {
                if let Some(f) = a.frames(n).first() { (w, h) = (f.w, f.h); }
                if let Some(to) = to { group += 1; l.spots.push(Spot { r: [x, y, w, h], link: *to, group, element: i }); }
            }
            _ => {}
        }
        l.rects.push([x, y, w, h]);
        l.runs.push(runs);
        l.size = l.size.max(vec2(x + w, y + h));
    }
    l
}

/// The page data has 0 for solid and 255 for clear.
fn colour(c: u32) -> Vec4 { let v = |s: u32| (c >> s & 255) as f32 / 255.0; vec4(v(16), v(8), v(0), 1.0 - v(24)) }

impl Laid {
    pub fn spot(&self, p: Vec2) -> Option<usize> { self.spots.iter().position(|s| inside(s.r, p)) }
    pub fn rect(&self, i: usize) -> Option<[f32; 4]> { self.rects.get(i).copied() }
    /// `hot` is the spot under the pointer, `down` whether it's being pressed.
    /// Only elements in `part` are drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, d: &mut Pen, book: &Book, page: &Page, part: std::ops::Range<usize>, at: Vec2, hot: Option<usize>, down: bool, voice: bool) {
        let lit = hot.and_then(|h| self.spots.get(h)).map(|s| s.group);
        for (i, e) in page.elements.iter().enumerate().take(part.end).skip(part.start) {
            let [x, y, w, h] = self.rects[i];
            match &e.what {
                What::Fill(c) => d.rect(at.x + x, at.y + y, w, h, colour(*c)),
                // Covers what is beneath it; the map itself goes on top.
                What::Map => d.rect(at.x + x, at.y + y, w, h, vec4(0.02, 0.04, 0.13, 1.0)),
                What::Picture(n, link) => {
                    let on = link.is_some() && self.spots.iter().any(|s| s.element == i && Some(s.group) == lit);
                    let frame = if *link == Some(VOICE) { voice as usize * 2 + on as usize } else { on as usize * (1 + down as usize) };
                    let frame = frame.min(d.a.frames(n).len().saturating_sub(1));
                    d.frame(n, frame, at + vec2(x, y), Vec4::ONE);
                }
                What::Text(bits) => {
                    let first = bits.iter().find_map(|b| if let Bit::Style(s) = b { book.styles.get(*s) } else { None });
                    if let Some(c) = first.map(|s| colour(s.back)).filter(|c| c.w > 0.0) { d.rect(at.x + x, at.y + y, w, h, c); }
                    for r in &self.runs[i] {
                    let Some(s) = book.styles.get(r.style) else { continue };
                    let ink = match r.spot { None => 0, Some(k) if Some(self.spots[k].group) == lit => 2, _ => 1 };
                    d.text(&s.font, at.x + r.at.x, at.y + r.at.y, &r.text, colour(s.ink[ink]));
                    }
                }
                _ => {}
            }
        }
    }
}

// ---- Windows over the battle ----------------------------------------------

const LIGHT: Vec4 = vec4(0.659, 0.690, 0.659, 1.0);
const SHINE: Vec4 = vec4(0.592, 0.600, 0.569, 1.0);
const SHADE: Vec4 = vec4(0.329, 0.322, 0.290, 1.0);
const DARK: Vec4 = vec4(0.125, 0.125, 0.094, 1.0);
const PANE: Vec4 = vec4(0.412, 0.412, 0.404, 0.68);
const HEAD: Vec4 = vec4(0.294, 0.286, 0.392, 0.6);
pub const TITLE: Vec4 = vec4(0.816, 0.831, 0.816, 1.0);
pub const INK: Vec4 = vec4(0.718, 0.718, 0.718, 1.0);

/// A see-through panel with the original's raised edge.
pub fn panel(d: &mut Pen, x: f32, y: f32, w: f32, h: f32) {
    d.rect(x + 1.0, y + 1.0, w - 3.0, h - 5.0, PANE);
    d.rect(x, y, w - 2.0, 1.0, LIGHT);
    d.rect(x, y + 1.0, 1.0, h - 3.0, LIGHT);
    base(d, x + 1.0, y + h - 4.0, w - 3.0);
    d.rect(x + w - 2.0, y + 1.0, 1.0, h - 2.0, SHADE);
    d.rect(x + w - 1.0, y + 1.0, 1.0, h - 1.0, DARK);
}
/// The lower edge alone, as the menu bar has it.
pub fn base(d: &mut Pen, x: f32, y: f32, w: f32) { for (i, c) in [SHINE, LIGHT, SHADE, DARK].into_iter().enumerate() { d.rect(x, y + i as f32, w, 1.0, c); } }
/// The bar across the top of the screen.
pub fn strip(d: &mut Pen, w: f32) { d.rect(0.0, 0.0, w, 16.0, PANE); base(d, 0.0, 16.0, w); }

/// Where the contents of a window in the middle of the screen start.
pub fn origin(wide: f32, size: Vec2) -> Vec2 { vec2(((wide - size.x - 20.0) / 2.0).floor() + 10.0, ((480.0 - size.y - 46.0) / 2.0).floor() + 36.0) }
/// Draws a titled window in the middle of the screen, and gives where its
/// contents start and where its closing cross is.
pub fn window(d: &mut Pen, wide: f32, size: Vec2, title: &str, cross: Option<bool>) -> (Vec2, [f32; 4]) {
    let o = origin(wide, size);
    let (x, y, w, h) = (o.x - 10.0, o.y - 36.0, size.x + 20.0, size.y + 46.0);
    panel(d, x, y, w, h);
    d.rect(x + 3.0, y + 3.0, w - 7.0, 22.0, HEAD);
    d.aligned("BigHudFont", x + w / 2.0, y + 8.0, 0.5, title, TITLE);
    let r = [x + w - 30.0, y + 4.0, 20.0, 20.0];
    if let Some(on) = cross { d.frame("GameCloseButton", on as usize, vec2(r[0], r[1]), Vec4::ONE); }
    (o, r)
}

/// A line of text with a button below; gives where the button and the cross are.
pub fn note(d: &mut Pen, wide: f32, title: &str, text: &str, at: Vec2, held: bool, cross: bool) -> [[f32; 4]; 2] {
    let w = d.a.width("BigHudFont", text).max(d.a.width("BigHudFont", title) + 50.0);
    let size = vec2(w, 38.0);
    let o = origin(wide, size);
    let r = [o.x + w - 20.0, o.y - 32.0, 20.0, 20.0];
    let (o, r) = window(d, wide, size, title, cross.then(|| inside(r, at)));
    d.aligned("BigHudFont", o.x + w / 2.0, o.y + 1.0, 0.5, text, INK);
    let b = [(o.x + w / 2.0 - 15.0).floor(), o.y + 25.0, 31.0, 13.0];
    d.frame("GameDoneButton", inside(b, at) as usize * (1 + held as usize), vec2(b[0], b[1]), Vec4::ONE);
    [b, r]
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunder_brigade::assets::{page::{Element, Style}, ui::Frame};
    /// Letters are 10 wide and 14 high.
    fn atlas() -> Atlas { Atlas::blank(vec![("F".into(), vec![Frame { w: 10.0, h: 14.0, ..Default::default() }; 256]), ("Ok".into(), vec![Frame { w: 30.0, h: 13.0, ..Default::default() }; 4])]) }
    fn book() -> Book { Book { styles: vec![Style { font: "F".into(), gap: 2.0, tabs: vec![50.0, 120.0, 200.0], ..Default::default() }], ..Default::default() } }
    fn put(what: What, at: [f32; 4], near: [Option<usize>; 4], edge: [i32; 2]) -> Element { Element { what, at, near, edge } }

    #[test]
    fn text_wraps_and_buttons_hang_below_it() {
        let page = Page { name: String::new(), elements: vec![
            put(What::Text(book().text("aaa bbb ccc<br>  dd<br>")), [5.0, 0.0, 80.0, 0.0], [None; 4], [0, 0]),
            put(What::Fill(0), [0.0, 2.0, 0.0, 2.0], [Some(0), None, Some(0), Some(0)], [1, 4]),
            put(What::Picture("Ok".into(), Some(-3)), [-10.0, 0.0, 0.0, 0.0], [None, None, Some(0), Some(1)], [2, 4]),
        ] };
        let l = lay(&book(), &page, &atlas(), &Inserts::new());
        assert_eq!(l.runs[0].iter().map(|r| (r.text.as_str(), r.at.y)).collect::<Vec<_>>(), [("aaa bbb", 1.0), ("ccc", 17.0), ("  dd", 33.0)]);
        assert_eq!((l.rects[0], l.rects[1], l.rects[2]), ([5.0, 0.0, 80.0, 48.0], [5.0, 50.0, 80.0, 2.0], [35.0, 52.0, 30.0, 13.0]));
        assert_eq!((l.spot(vec2(40.0, 60.0)), l.spot(vec2(4.0, 60.0)), l.size), (Some(0), None, vec2(85.0, 65.0)));
    }
    #[test]
    fn tabs_line_figures_up() {
        let page = Page { name: String::new(), elements: vec![put(What::Text(vec![Bit::Text("T".into()), Bit::Tab, Bit::Right, Bit::Insert(1), Bit::Tab, Bit::Right, Bit::Text("ab".into()), Bit::Line, Bit::Middle, Bit::Text("mm".into()), Bit::Line, Bit::Insert(9)]), [0.0, 0.0, 300.0, 0.0], [None; 4], [0, 0])] };
        let l = lay(&book(), &page, &atlas(), &Inserts::from([(1, plain("1 of <2"))]));
        // One line is always there, even with nothing in it.
        assert_eq!(l.runs[0].iter().map(|r| (r.text.as_str(), r.at.x)).collect::<Vec<_>>(), [("T", 0.0), ("1 of <2", 50.0), ("ab", 280.0), ("mm", 140.0)]);
        assert_eq!(l.rects[0][3], 32.0);
        let empty = Page { name: String::new(), elements: vec![put(What::Text(vec![Bit::Insert(9)]), [0.0, 0.0, 300.0, 0.0], [None; 4], [0, 0])] };
        assert_eq!(lay(&book(), &empty, &atlas(), &Inserts::new()).rects[0][3], 16.0);
    }
    #[test]
    fn links_light_up_as_one_over_two_lines() {
        let mut b = book();
        b.pages.push(Page { name: "Enora".into(), elements: vec![] });
        let page = Page { name: String::new(), elements: vec![put(What::Text(b.text("x <link=Enora>big moon</l> y")), [0.0, 0.0, 60.0, 0.0], [None; 4], [0, 0])] };
        let l = lay(&b, &page, &atlas(), &Inserts::new());
        assert_eq!(l.spots.iter().map(|s| (s.link, s.group)).collect::<Vec<_>>(), [(0, l.spots[0].group); 2]);
    }
}
