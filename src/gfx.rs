//! Drawing. Every pixel is one brightness byte; a table turns it into green at the end.
//!
//! Line rule: one weight everywhere. A straight stroke is 2 px. A 45-degree stroke is 3 px per
//! row (3 / sqrt 2 = 2.12 px across). Every stroke pixel has the full brightness: nothing is
//! anti-aliased, so slanted edges are never dimmer or thinner than straight ones.

use std::collections::HashMap;

pub const W: i32 = 320;
pub const H: i32 = 170;
/// Reserved brightness of a selected surface: `ink` text lands only on it.
pub const SEL: u8 = 214;
/// Marks a pixel that has a colour of its own.
const ART: u8 = 3;

pub struct Glyph { px: Vec<u8> }

pub struct Font { pub w: i32, pub h: i32, rows: Vec<u16>, map: HashMap<char, usize>, lit: Vec<Glyph> }

const GLOW: [(i32, i32, u8); 12] = [
    (1, 0, 70), (-1, 0, 70), (0, 1, 70), (0, -1, 70), (1, 1, 42), (-1, -1, 42), (1, -1, 42), (-1, 1, 42),
    (2, 0, 24), (-2, 0, 24), (0, 2, 24), (0, -2, 24),
];
const PAD: i32 = 2;

impl Font {
    fn parse(b: &[u8]) -> Font {
        let (n, h, w, off, table, two);
        if b[0] == 0x36 && b[1] == 4 {
            (n, h, w, off, two) = (if b[2] & 1 != 0 { 512 } else { 256 }, b[3] as usize, 8usize, 4usize, false);
            table = off + n * h;
        } else {
            let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
            (off, n, h, w, two) = (u(8), u(16), u(24), u(28), true);
            table = off + n * u(20);
        }
        let bw = w.div_ceil(8);
        let mut rows = Vec::with_capacity(n * h);
        for g in 0..n {
            for y in 0..h {
                let i = off + (g * h + y) * bw;
                let v = b[i..i + bw].iter().fold(0u16, |a, &x| a << 8 | x as u16);
                rows.push(v >> (bw * 8 - w));
            }
        }
        let mut map = HashMap::new();
        let (mut i, mut g) = (table, 0);
        while g < n && i < b.len() {
            if two {
                let e = i + b[i..].iter().position(|&x| x == 0xFF).unwrap_or(0);
                let s = b[i..e].split(|&x| x == 0xFE).next().unwrap_or(&[]);
                for c in String::from_utf8_lossy(s).chars() { map.entry(c).or_insert(g); }
                (i, g) = (e + 1, g + 1);
            } else {
                let v = u16::from_le_bytes([b[i], b[i + 1]]);
                i += 2;
                if v == 0xFFFF { g += 1 } else if let Some(c) = char::from_u32(v as u32) { map.entry(c).or_insert(g); }
            }
        }
        let (w, h) = (w as i32, h as i32);
        // each glyph with its glow, once: drawing text is then a plain copy
        let (gw, gh) = (w + 2 * PAD, h + 2 * PAD);
        let lit = (0..n).map(|g| {
            let mut px = vec![0u8; (gw * gh) as usize];
            for y in 0..h {
                for x in 0..w {
                    if rows[g * h as usize + y as usize] >> (w - 1 - x) & 1 == 0 { continue; }
                    let (cx, cy) = (x + PAD, y + PAD);
                    px[(cy * gw + cx) as usize] = 255;
                    for (dx, dy, v) in GLOW {
                        let p = &mut px[((cy + dy) * gw + cx + dx) as usize];
                        *p = (*p).max(v);
                    }
                }
            }
            Glyph { px }
        }).collect();
        Font { w, h, rows, map, lit }
    }
    fn at(&self, c: char) -> usize { self.map.get(&c).or_else(|| self.map.get(&'?')).copied().unwrap_or(0) }
    /// How many cells a character takes: Chinese, Japanese and Korean take two, marks none.
    pub fn cells(&self, c: char) -> i32 {
        match c as u32 { 0..0x300 => 1, 0x300..=0x36F | 0x200B..=0x200F | 0x2060 | 0xFE00..=0xFE0F => 0, _ if self.map.contains_key(&c) => 1, _ => if wide(c).is_some() { 2 } else { 1 } }
    }
    pub fn has(&self, c: char) -> bool { self.map.contains_key(&c) }
    pub fn width(&self, s: &str) -> i32 { s.chars().map(|c| self.cells(c)).sum::<i32>() * self.w }
}

/// The 12x12 picture of a wide character, from Fusion Pixel: a count, the sorted codes, 18 bytes each.
fn wide(c: char) -> Option<[u16; 12]> {
    static B: &[u8] = include_bytes!("../assets/wide.bin");
    let c = u16::try_from(c as u32).ok()?;
    let n = u32::from_le_bytes([B[0], B[1], B[2], B[3]]) as usize;
    let code = |i: usize| u16::from_le_bytes([B[4 + i * 2], B[5 + i * 2]]);
    let (mut lo, mut hi) = (0, n);
    while lo < hi { let m = (lo + hi) / 2; if code(m) < c { lo = m + 1 } else { hi = m } }
    if lo == n || code(lo) != c { return None; }
    let g = &B[4 + n * 2 + lo * 18..][..18];
    Some(std::array::from_fn(|y| { let i = y * 3 / 2; if y % 2 == 0 { (g[i] as u16) << 4 | g[i + 1] as u16 >> 4 } else { (g[i] as u16 & 15) << 8 | g[i + 1] as u16 } }))
}

const PIC: usize = 36;
/// The colour picture of one of the 64 emoji used to check a device, by its name.
fn pic(name: &str) -> Option<&'static [u8]> {
    static B: &[u8] = include_bytes!("../assets/sas.bin");
    B.chunks_exact(12 + PIC * PIC * 2).find(|e| e[..12].split(|&c| c == 0).next() == Some(name.as_bytes())).map(|e| &e[12..])
}

pub struct Fonts { pub s: Font, pub m: Font, pub l: Font }
impl Fonts {
    pub fn load() -> Fonts {
        Fonts { s: Font::parse(include_bytes!("../assets/s.psf")), m: Font::parse(include_bytes!("../assets/m.psf")), l: Font::parse(include_bytes!("../assets/l.psf")) }
    }
}

/// Which corners are chipped, and by how much: top left, top right, bottom right, bottom left.
pub type Cut = [i32; 4];

#[derive(Clone)]
pub struct Canvas { pub px: Vec<u8>, col: Vec<u16>, tinted: bool, red: Vec<bool>, warn: bool, pub clip: (i32, i32) }

impl Default for Canvas { fn default() -> Self { Self::new() } }

/// How deep a pixel is inside a chipped box, in stroke steps: 0 and 1 are the stroke, negative is
/// outside. The slanted sides count 3 px a row as 2 steps, so stroke and glow are as wide there.
#[inline]
fn depth(x: i32, y: i32, w: i32, h: i32, cut: &Cut) -> i32 {
    let (r, b) = (w - 1 - x, h - 1 - y);
    let mut m = x.min(y).min(r).min(b);
    for (c, d) in [(cut[0], x + y), (cut[1], r + y), (cut[2], r + b), (cut[3], x + b)] {
        if c > 0 { m = m.min(((d - c) * 2).div_euclid(3)); }
    }
    m
}

impl Canvas {
    pub fn new() -> Canvas { Canvas { px: vec![0; (W * H) as usize], col: vec![], tinted: false, red: vec![], warn: false, clip: (0, H) } }
    pub fn clear(&mut self) { self.px.fill(0); (self.tinted, self.warn) = (false, false); self.clip = (0, H); }
    #[inline]
    fn slot(&mut self, x: i32, y: i32) -> Option<&mut u8> {
        if x >= 0 && x < W && y >= self.clip.0 && y < self.clip.1 { Some(&mut self.px[(y * W + x) as usize]) } else { None }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, v: u8) {
        for j in y..y + h { for i in x..x + w { if let Some(p) = self.slot(i, j) { *p = v; } } }
    }
    /// A chipped box: `fill` inside (None leaves what is there), a 2 px stroke, a glow around both.
    pub fn chip(&mut self, x: i32, y: i32, w: i32, h: i32, cut: Cut, fill: Option<u8>, stroke: u8) {
        let g1 = (stroke as u32 * 70 / 255) as u8;
        let g2 = (stroke as u32 * 26 / 255) as u8;
        for j in -2..h + 2 {
            for i in -2..w + 2 {
                let d = depth(i, j, w, h, &cut);
                let v = match d {
                    0 | 1 => Some((stroke, true)),
                    -1 => Some((g1, false)),
                    -2 => Some((g2, false)),
                    2.. => match fill {
                        Some(f) => Some((if d == 2 { f.max(g1) } else if d == 3 { f.max(g2) } else { f }, true)),
                        None if d == 2 => Some((g1, false)),
                        None if d == 3 => Some((g2, false)),
                        None => None,
                    },
                    _ => None,
                };
                if let (Some((v, solid)), Some(p)) = (v, self.slot(x + i, y + j)) { *p = if solid { v } else { (*p).max(v) }; }
            }
        }
    }
    /// A chipped solid block in the selected brightness.
    pub fn block(&mut self, x: i32, y: i32, w: i32, h: i32, cut: Cut) { self.chip(x, y, w, h, cut, Some(SEL), SEL); }
    /// A solid block with a black outline that follows its shape. No glow: it lies over other things.
    pub fn plate(&mut self, x: i32, y: i32, w: i32, h: i32, cut: Cut) {
        for j in -2..h + 2 { for i in -2..w + 2 {
            let d = depth(i, j, w, h, &cut);
            if d >= -2 && let Some(p) = self.slot(x + i, y + j) { *p = if d >= 0 { SEL } else { 0 }; }
        } }
    }
    /// Slanted bars, `///`: each is one stroke wide.
    pub fn slashes(&mut self, x: i32, y: i32, h: i32, n: i32, v: u8) {
        for k in 0..n { for j in 0..h { for i in 0..3 { if let Some(p) = self.slot(x + k * 6 + h - 1 - j + i, y + j) { *p = v; } } } }
    }
    pub fn text(&mut self, f: &Font, s: &str, x: i32, y: i32, v: u8) -> i32 {
        let (gw, gh) = (f.w + 2 * PAD, f.h + 2 * PAD);
        let mut cx = x;
        for c in s.chars() {
            let n = f.cells(c);
            if n == 0 { continue; }
            if n == 2 {
                if cx < W && let Some(g) = wide(c) {
                    let (ox, oy) = (cx + (f.w * 2 - 12) / 2, y + (f.h - 12) / 2);
                    for (j, r) in g.iter().enumerate() { for i in 0..12 {
                        if r >> (11 - i) & 1 == 0 { continue; }
                        for (dx, dy, a) in GLOW.into_iter().chain([(0, 0, 255)]) {
                            if let Some(p) = self.slot(ox + i + dx, oy + j as i32 + dy) { *p = (*p).max((a as u32 * v as u32 / 255) as u8); }
                        }
                    } }
                }
                cx += 2 * f.w;
                continue;
            }
            if c != ' ' && cx > -gw && cx < W + PAD {
                let g = &f.lit[f.at(c)].px;
                for j in 0..gh {
                    let yy = y - PAD + j;
                    if yy < self.clip.0 || yy >= self.clip.1 { continue; }
                    for i in 0..gw {
                        let a = g[(j * gw + i) as usize];
                        let xx = cx - PAD + i;
                        if a == 0 || xx < 0 || xx >= W { continue; }
                        let p = &mut self.px[(yy * W + xx) as usize];
                        *p = (*p).max((a as u32 * v as u32 / 255) as u8);
                    }
                }
            }
            cx += f.w;
        }
        cx
    }
    /// Dark text, only where a selected block lies under it. A block may stop halfway through a row.
    pub fn ink(&mut self, f: &Font, s: &str, x: i32, y: i32) { self.ink_on(f, s, x, y, SEL) }
    pub fn ink_on(&mut self, f: &Font, s: &str, x: i32, y: i32, on: u8) {
        let mut cx = x;
        for c in s.chars() {
            let n = f.cells(c);
            if n == 0 { continue; }
            if n == 2 {
                let (ox, oy) = (cx + (f.w * 2 - 12) / 2, y + (f.h - 12) / 2);
                for (j, r) in wide(c).unwrap_or_default().iter().enumerate() { for i in 0..12 {
                    if r >> (11 - i) & 1 == 1 && let Some(p) = self.slot(ox + i, oy + j as i32) && *p == on { *p = 0; }
                } }
                cx += 2 * f.w;
                continue;
            }
            let g = f.at(c) * f.h as usize;
            for j in 0..f.h { for i in 0..f.w {
                if f.rows[g + j as usize] >> (f.w - 1 - i) & 1 == 1 && let Some(p) = self.slot(cx + i, y + j) && *p == on { *p = 0; }
            } }
            cx += f.w;
        }
    }
    /// An emoji in its own colours, 36x36: a security check must not depend on a green drawing.
    /// False: there is no picture of it.
    pub fn emoji(&mut self, name: &str, x: i32, y: i32) -> bool {
        let Some(g) = pic(name) else { return false };
        if !self.tinted { self.tinted = true; self.col.clear(); self.col.resize((W * H) as usize, 0); }
        for (n, c) in g.chunks_exact(2).enumerate() {
            let (c, i, j) = (u16::from_le_bytes([c[0], c[1]]), x + (n % PIC) as i32, y + (n / PIC) as i32);
            if c != 0 && let Some(p) = self.slot(i, j) { *p = ART; self.col[(j * W + i) as usize] = c; }
        }
        true
    }
    /// Turns a part of the picture red: for choices that say no or throw something away.
    pub fn redden(&mut self, x: i32, y: i32, w: i32, h: i32) {
        if !self.warn { self.warn = true; self.red.clear(); self.red.resize((W * H) as usize, false); }
        for j in y.max(self.clip.0)..(y + h).min(self.clip.1) { for i in x.max(0)..(x + w).min(W) { self.red[(j * W + i) as usize] = true; } }
    }
    /// Takes one pixel from the page before, for the wipe.
    #[inline]
    pub fn take(&mut self, old: &Canvas, i: usize) {
        self.px[i] = old.px[i];
        if self.warn { self.red[i] = old.warn && old.red[i]; }
    }
    /// The maker's eye, `w` wide: solid pixels only, like every other line here.
    pub fn eye(&mut self, x: i32, y: i32, w: i32, v: u8) {
        const P: [&[(f32, f32)]; 4] = [
            &[(7.5, 57.5), (35., 30.), (85., 30.), (112.5, 57.5), (102.5, 57.5), (82.5, 37.5), (37.5, 37.5), (17.5, 57.5)],
            &[(17.5, 62.5), (37.5, 82.5), (82.5, 82.5), (102.5, 62.5), (112.5, 62.5), (85., 90.), (35., 90.), (7.5, 62.5)],
            &[(40., 57.5), (60., 37.5), (80., 57.5), (67.5, 57.5), (60., 50.), (52.5, 57.5)],
            &[(52.5, 62.5), (60., 70.), (67.5, 62.5), (80., 62.5), (60., 82.5), (40., 62.5)],
        ];
        let k = 105.0 / w as f32;
        for j in 0..w * 4 / 7 { for i in 0..w {
            let (a, b) = (7.5 + (i as f32 + 0.5) * k, 30.0 + (j as f32 + 0.5) * k);
            let hit = P.iter().any(|p| (0..p.len()).filter(|&n| { let (q, r) = (p[n], p[(n + 1) % p.len()]); (q.1 > b) != (r.1 > b) && a < (r.0 - q.0) * (b - q.1) / (r.1 - q.1) + q.0 }).count() % 2 == 1);
            if hit && let Some(p) = self.slot(x + i, y + j) { *p = v; }
        } }
    }
    /// A QR code on a bright card with a hole in the middle for a mark. `n`: 0 GitHub, 1 Bitcoin.
    pub fn qr(&mut self, n: usize, x: i32, y: i32, w: i32) {
        static B: &[u8] = include_bytes!("../assets/credits.bin");
        let at = if n == 0 { 0 } else { 1 + B[0] as usize * 5 };
        let s = B[at] as i32;
        let (m, cut) = ((w - s * 3) / 2, if s <= 33 { 9 } else { 11 });
        let c = (s - cut) / 2;
        self.block(x, y, w, w, [6, 0, 6, 0]);
        for j in 0..s { for i in 0..s {
            let dark = B[at + 1 + (j * 5 + i / 8) as usize] >> (7 - i % 8) & 1 == 1;
            if dark && !((c..c + cut).contains(&i) && (c..c + cut).contains(&j)) { self.rect(x + m + i * 3, y + m + j * 3, 3, 3, 0); }
        } }
    }
    /// The finished colour of a pixel.
    #[inline]
    pub fn color(&self, i: usize, lut: &[u16; 512]) -> u16 {
        let v = self.px[i];
        if self.warn && self.red[i] { return lut[256 + v as usize]; }
        if v == ART && self.tinted && self.col[i] != 0 { self.col[i] } else { lut[v as usize] }
    }
    pub fn right(&mut self, f: &Font, s: &str, x: i32, y: i32, v: u8) { self.text(f, s, x - f.width(s), y, v); }
    pub fn mid(&mut self, f: &Font, s: &str, x: i32, y: i32, v: u8) { self.text(f, s, x - f.width(s) / 2, y, v); }
}

/// Brightness to green: dark green, then bright green, then towards white at the very top.
pub fn rgb(v: u8) -> (u8, u8, u8) {
    let t = v as f32 / 215.0;
    let g = t.min(1.0);
    let w = ((t - 1.0) / 0.186).clamp(0.0, 1.0);
    let c = |x: f32| (x * 255.0 + 0.5).min(255.0) as u8;
    (c(g * g * 0.13 + w * 0.62), c(g * 0.93 + 0.07 * w), c(g * g * 0.33 + w * 0.5))
}
/// The same steps in a bright red.
pub fn red(v: u8) -> (u8, u8, u8) {
    let t = (v as f32 / 200.0).min(1.0);
    let w = ((v as f32 - 215.0) / 40.0).clamp(0.0, 1.0);
    ((t * 255.0) as u8, (t * t * 38.0 + w * 60.0) as u8, (t * t * 48.0 + w * 60.0) as u8)
}
/// Every brightness as the screen wants it: green, then red.
pub fn lut565() -> [u16; 512] {
    std::array::from_fn(|v| { let (r, g, b) = if v < 256 { rgb(v as u8) } else { red((v - 256) as u8) }; (r as u16 >> 3) << 11 | (g as u16 >> 2) << 5 | b as u16 >> 3 })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The user's rule: slanted edges as bright and as thick as straight ones.
    #[test]
    fn strokes_are_uniform() {
        for c in [4, 5, 7, 8, 10, 12] {
            let mut cv = Canvas::new();
            let (x, y, w, h) = (20, 20, 90, 50);
            cv.chip(x, y, w, h, [c; 4], None, 200);
            let at = |i: i32, j: i32| cv.px[((y + j) * W + x + i) as usize];
            assert!(cv.px.iter().all(|&p| p == 200 || p <= 54), "a half-bright stroke pixel");
            // straight sides: exactly 2 px
            assert_eq!((0..10).filter(|&j| at(45, j) == 200).count(), 2);
            assert_eq!((0..10).filter(|&i| at(i, 25) == 200).count(), 2);
            // slanted sides: exactly 3 px in every row between the joints, at all four corners
            for j in 2..c - 1 {
                for (a, b) in [(true, true), (false, true), (true, false), (false, false)] {
                    let row = if b { j } else { h - 1 - j };
                    let n = (0..w / 2).filter(|&i| at(if a { i } else { w - 1 - i }, row) == 200).count();
                    assert_eq!(n, 3, "cut {c} row {j}");
                }
            }
            // the glow is mirrored too: all four corners are the same picture
            for j in 0..h / 2 { for i in 0..w / 2 { assert!(at(i, j) == at(w - 1 - i, j) && at(i, j) == at(i, h - 1 - j)); } }
        }
    }
}
