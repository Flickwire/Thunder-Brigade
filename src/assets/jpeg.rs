//! Sequential Huffman JPEG, 8- and 12-bit, 1 or 3 components.
//!
//! The game stores height as 12-bit greyscale, and textures as streams whose
//! tables live in a separate entry, so tables persist across `decode` calls.
type R<T> = Result<T, String>;

#[derive(Clone)]
struct Huff { max: [i32; 17], ptr: [i32; 17], vals: Vec<u8> }

#[derive(Clone, Default)]
pub struct Tables { q: [Option<[f32; 64]>; 4], dc: [Option<Huff>; 4], ac: [Option<Huff>; 4] }

pub struct Image {
    pub w: usize,
    pub h: usize,
    /// One full-resolution plane per component, in sample units.
    pub planes: Vec<Vec<i16>>,
}

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61,
    54, 47, 55, 62, 63,
];

struct Bits<'a> { d: &'a [u8], p: usize, acc: u32, n: u32 }
impl Bits<'_> {
    fn bit(&mut self) -> i32 {
        if self.n == 0 {
            // Past the end or at a marker, feed zeros as other decoders do.
            self.acc = match self.d.get(self.p) {
                Some(0xFF) if self.d.get(self.p + 1) == Some(&0) => { self.p += 2; 0xFF }
                Some(0xFF) | None => 0,
                Some(&b) => { self.p += 1; b as u32 }
            };
            self.n = 8;
        }
        self.n -= 1;
        (self.acc >> self.n & 1) as i32
    }
    fn value(&mut self, bits: u8) -> i32 {
        if bits == 0 { return 0; }
        let v = (0..bits).fold(0, |v, _| v << 1 | self.bit());
        if v < 1 << (bits - 1) { v - (1 << bits) + 1 } else { v }
    }
    fn symbol(&mut self, h: &Huff) -> R<u8> {
        let mut code = 0;
        for l in 1..=16 {
            code = code << 1 | self.bit();
            if code <= h.max[l] { return h.vals.get((h.ptr[l] + code) as usize).copied().ok_or_else(|| "bad huffman index".into()); }
        }
        Err("bad huffman code".into())
    }
}

struct Comp { id: u8, h: usize, v: usize, q: usize, dc: usize, ac: usize, pred: i32, stride: usize, data: Vec<i16> }

impl Tables {
    pub fn decode(&mut self, d: &[u8]) -> R<Option<Image>> {
        let be = |o: usize| -> R<usize> { Ok(((*d.get(o).ok_or("truncated")? as usize) << 8) | *d.get(o + 1).ok_or("truncated")? as usize) };
        if d.get(..2) != Some(&[0xFF, 0xD8]) { return Err("not a jpeg".into()); }
        let (mut p, mut restart) = (2, 0);
        let mut frame: Option<(usize, usize, u8, Vec<Comp>)> = None;
        loop {
            if d.get(p) != Some(&0xFF) { return Err(format!("expected a marker at {p}")); }
            let m = *d.get(p + 1).ok_or("truncated")?;
            if m == 0xD9 { return Ok(None); } // a tables-only stream
            let len = be(p + 2)?;
            let s = d.get(p + 4..p + 2 + len).ok_or("truncated segment")?;
            p += 2 + len;
            match m {
                0xDB => self.quant(s)?,
                0xC4 => self.huffman(s)?,
                0xDD if s.len() >= 2 => restart = (s[0] as usize) << 8 | s[1] as usize,
                0xC0 | 0xC1 => {
                    let n = *s.get(5).ok_or("short frame")? as usize;
                    if s.len() < 6 + 3 * n || !matches!(n, 1 | 3) || !matches!(s[0], 8 | 12) { return Err("unsupported frame".into()); }
                    let (h, w) = ((s[1] as usize) << 8 | s[2] as usize, (s[3] as usize) << 8 | s[4] as usize);
                    if w == 0 || h == 0 || w * h > 1 << 26 { return Err("bad dimensions".into()); }
                    let c = (0..n).map(|i| {
                        let c = &s[6 + 3 * i..];
                        let (ch, cv) = if n == 1 { (1, 1) } else { ((c[1] >> 4) as usize, (c[1] & 15) as usize) };
                        if !(1..=2).contains(&ch) || !(1..=2).contains(&cv) || c[2] > 3 { return Err("unsupported sampling".to_string()); }
                        Ok(Comp { id: c[0], h: ch, v: cv, q: c[2] as usize, dc: 0, ac: 0, pred: 0, stride: 0, data: vec![] })
                    }).collect::<R<Vec<_>>>()?;
                    frame = Some((w, h, s[0], c));
                }
                0xC2..=0xCF => return Err("unsupported jpeg type".into()),
                0xDA => {
                    let (w, h, bits, mut c) = frame.ok_or("scan before frame")?;
                    let n = *s.first().ok_or("short scan")? as usize;
                    if n != c.len() || s.len() < 1 + 2 * n { return Err("unsupported scan".into()); }
                    for i in 0..n {
                        if s[1 + 2 * i] != c[i].id { return Err("unexpected component order".into()); }
                        c[i].dc = (s[2 + 2 * i] >> 4) as usize & 3;
                        c[i].ac = s[2 + 2 * i] as usize & 3;
                    }
                    return self.scan(&d[p..], w, h, bits, c, restart).map(Some);
                }
                _ => {}
            }
        }
    }

    fn quant(&mut self, mut s: &[u8]) -> R<()> {
        while let Some(&t) = s.first() {
            let wide = (t >> 4) as usize;
            let need = 1 + 64 * (wide + 1);
            if wide > 1 || t & 15 > 3 || s.len() < need { return Err("bad quantisation table".into()); }
            let mut q = [0.0; 64];
            for (i, z) in ZIGZAG.iter().enumerate() {
                q[*z] = if wide == 1 { (s[1 + 2 * i] as f32) * 256.0 + s[2 + 2 * i] as f32 } else { s[1 + i] as f32 };
            }
            self.q[(t & 15) as usize] = Some(q);
            s = &s[need..];
        }
        Ok(())
    }

    fn huffman(&mut self, mut s: &[u8]) -> R<()> {
        while !s.is_empty() {
            if s.len() < 17 || s[0] & 15 > 3 || s[0] >> 4 > 1 { return Err("bad huffman table".into()); }
            let total: usize = s[1..17].iter().map(|&b| b as usize).sum();
            let vals = s.get(17..17 + total).ok_or("bad huffman table")?.to_vec();
            let mut h = Huff { max: [-1; 17], ptr: [0; 17], vals };
            let (mut code, mut k) = (0i32, 0i32);
            for l in 1..=16 {
                let c = s[l] as i32;
                h.ptr[l] = k - code;
                if c > 0 { h.max[l] = code + c - 1; }
                k += c;
                code = (code + c) << 1;
            }
            let slot = if s[0] >> 4 == 0 { &mut self.dc } else { &mut self.ac };
            slot[(s[0] & 15) as usize] = Some(h);
            s = &s[17 + total..];
        }
        Ok(())
    }

    fn scan(&self, d: &[u8], w: usize, h: usize, bits: u8, mut c: Vec<Comp>, restart: usize) -> R<Image> {
        let (hm, vm) = (c.iter().map(|c| c.h).max().unwrap(), c.iter().map(|c| c.v).max().unwrap());
        let (mw, mh) = (w.div_ceil(8 * hm), h.div_ceil(8 * vm));
        for c in &mut c { c.stride = mw * c.h * 8; c.data = vec![0; c.stride * mh * c.v * 8]; }
        let cos: [[f32; 8]; 8] = std::array::from_fn(|x| std::array::from_fn(|u| {
            let k = if u == 0 { (0.125f32).sqrt() } else { 0.5 };
            k * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        }));
        let (mid, top) = ((1 << (bits - 1)) as f32, ((1 << bits) - 1) as f32);
        let mut b = Bits { d, p: 0, acc: 0, n: 0 };
        for mcu in 0..mw * mh {
            if restart > 0 && mcu > 0 && mcu % restart == 0 {
                b.n = 0;
                while b.p + 1 < d.len() && !(d[b.p] == 0xFF && (0xD0..=0xD7).contains(&d[b.p + 1])) { b.p += 1; }
                b.p += 2;
                c.iter_mut().for_each(|c| c.pred = 0);
            }
            for c in &mut c {
                let (q, dc, ac) = (self.q[c.q].as_ref().ok_or("missing quantisation table")?, self.dc[c.dc].as_ref().ok_or("missing huffman table")?, self.ac[c.ac].as_ref().ok_or("missing huffman table")?);
                for (by, bx) in (0..c.v).flat_map(|y| (0..c.h).map(move |x| (y, x))) {
                    let mut f = [0f32; 64];
                    let t = b.symbol(dc)?;
                    if t > 16 { return Err("bad dc size".into()); }
                    c.pred = c.pred.wrapping_add(b.value(t));
                    f[0] = c.pred as f32 * q[0];
                    let mut k = 1;
                    while k < 64 {
                        let rs = b.symbol(ac)?;
                        let (r, s) = ((rs >> 4) as usize, rs & 15);
                        if s == 0 { if r < 15 { break; } k += 16; continue; }
                        k += r;
                        if k > 63 { return Err("coefficient overflow".into()); }
                        f[ZIGZAG[k]] = b.value(s) as f32 * q[ZIGZAG[k]];
                        k += 1;
                    }
                    let mut g = [0f32; 64];
                    for v in 0..8 { for x in 0..8 { g[v * 8 + x] = (0..8).map(|u| cos[x][u] * f[v * 8 + u]).sum(); } }
                    let at = ((mcu / mw) * c.v + by) * 8 * c.stride + ((mcu % mw) * c.h + bx) * 8;
                    for y in 0..8 { for x in 0..8 {
                        let s: f32 = (0..8).map(|v| cos[y][v] * g[v * 8 + x]).sum();
                        c.data[at + y * c.stride + x] = (s + mid).round().clamp(0.0, top) as i16;
                    } }
                }
            }
        }
        let planes = c.iter().map(|c| {
            let mut o = Vec::with_capacity(w * h);
            for y in 0..h { for x in 0..w { o.push(c.data[(y * c.v / vm) * c.stride + x * c.h / hm]); } }
            o
        }).collect();
        Ok(Image { w, h, planes })
    }
}

impl Image {
    /// Interleaved RGB for 8-bit images (greyscale is repeated).
    pub fn rgb(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.w * self.h * 3);
        for i in 0..self.w * self.h {
            let y = self.planes[0][i] as f32;
            let px = if self.planes.len() == 3 {
                let (cb, cr) = (self.planes[1][i] as f32 - 128.0, self.planes[2][i] as f32 - 128.0);
                [y + 1.402 * cr, y - 0.344_14 * cb - 0.714_14 * cr, y + 1.772 * cb]
            } else { [y; 3] };
            o.extend(px.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
        o
    }
}
