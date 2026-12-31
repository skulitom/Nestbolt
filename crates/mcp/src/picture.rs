//! A small PNG of a layout, so an agent or a person without a CAD viewer can
//! look at it, and to sort the cut parts by. Sheets stand side by side; every part
//! id has its own colour and a number, which the list below the sheets explains.
use nestbolt_core::curves::Affine;
use nestbolt_validator::{
    Polygon,
    job::{Job, Layout, Placement},
};

/// Sheets drawn; a longer job shows its first ones.
pub const SHEETS: usize = 6;
/// Capitals in pixels, at least, and the part ids that the list below the sheets holds.
const LETTERS: f64 = 11.0;
const LISTED: usize = 60;
const GAP: usize = 8;

const PALETTE: [[u8; 3]; 14] = [
    [255, 255, 255], // paper
    [226, 222, 214], // sheet
    [40, 40, 40],    // outlines
    [72, 72, 72],    // defects, unlike any part
    [78, 121, 167],
    [242, 142, 43],
    [89, 161, 79],
    [225, 87, 89],
    [118, 183, 178],
    [237, 201, 72],
    [176, 122, 161],
    [156, 117, 95],
    [255, 157, 167],
    [133, 128, 125],
];
const PARTS: usize = 4;

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    /// Fill rings in pixel coordinates by the even-odd rule, then outline them.
    fn fill(&mut self, rings: &[Vec<[f64; 2]>], colour: u8, outline: bool) {
        let edges = || {
            rings
                .iter()
                .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
        };
        let ys = || rings.iter().flatten().map(|p| p[1]);
        let first = ys().fold(f64::INFINITY, f64::min).max(0.0) as usize;
        let last = (ys().fold(0.0, f64::max).ceil() as usize).min(self.height);
        for y in first..last {
            let at = y as f64 + 0.5;
            let mut crossings: Vec<f64> = edges()
                .filter(|(a, b)| (a[1] <= at) != (b[1] <= at))
                .map(|(a, b)| a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                .collect();
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                let column = |x: f64| (x + 0.5).clamp(0.0, self.width as f64) as usize;
                let (from, to) = (column(pair[0]), column(pair[1]));
                self.pixels[y * self.width + from..y * self.width + to].fill(colour);
            }
        }
        if outline {
            for (a, b) in edges().collect::<Vec<_>>() {
                self.line(a, b);
            }
        }
    }

    fn line(&mut self, a: [f64; 2], b: [f64; 2]) {
        let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0);
        for i in 0..=steps as usize {
            let t = i as f64 / steps;
            // A sheet's edge lies on a pixel's edge: keep it on one side.
            let x = a[0] + t * (b[0] - a[0]) + 1e-6;
            let y = a[1] + t * (b[1] - a[1]) + 1e-6;
            if x >= 0.0 && y >= 0.0 {
                let (x, y) = (x as usize, y as usize);
                if x < self.width && y < self.height {
                    self.pixels[y * self.width + x] = 2;
                }
            }
        }
    }

    /// Strokes with their left end at `at`, on a white strip so that they stay
    /// readable over engraving.
    fn write(&mut self, text: &Lettering, size: f64, at: [f64; 2], strip: bool) {
        let (lines, width) = text;
        if strip {
            let (x0, x1) = (at[0] - 3.0, at[0] + width * size + 3.0);
            let (y0, y1) = (at[1] - size - 3.0, at[1] + 0.3 * size + 2.0);
            self.fill(&[vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]], 0, false);
        }
        for line in lines {
            for ends in line.windows(2) {
                let [a, b] = [ends[0], ends[1]].map(|p| [at[0] + p[0] * size, at[1] - p[1] * size]);
                self.line(a, b);
                if size > 1.4 * LETTERS {
                    self.line([a[0] + 1.0, a[1]], [b[0] + 1.0, b[1]]);
                }
            }
        }
    }
}

type Lettering = (Vec<Vec<[f64; 2]>>, f64);

/// Where a line of text fits inside rings in pixels: the left end of the widest
/// place, or None. Holes count as outside.
fn room(rings: &[Vec<[f64; 2]>], text: &Lettering, size: f64) -> Option<[f64; 2]> {
    let need = text.1 * size + 8.0;
    let ys = || rings.iter().flatten().map(|p| p[1]);
    let (top, bottom) = (ys().fold(f64::INFINITY, f64::min), ys().fold(0.0, f64::max));
    let inside = |y: f64| -> Vec<[f64; 2]> {
        let mut crossings: Vec<f64> = (rings.iter())
            .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
            .filter(|(a, b)| (a[1] <= y) != (b[1] <= y))
            .map(|(a, b)| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .collect();
        crossings.sort_by(f64::total_cmp);
        crossings.as_chunks::<2>().0.to_vec()
    };
    let mut best: Option<(f64, [f64; 2])> = None;
    for step in 1..24 {
        let base = top + (bottom - top) * f64::from(step) / 24.0;
        let mut free = inside(base - size - 4.0);
        for k in 0..5 {
            let row = inside(base + 5.0 - f64::from(k) * (size + 9.0) / 5.0);
            free = (free.iter())
                .flat_map(|a| row.iter().map(|b| [a[0].max(b[0]), a[1].min(b[1])]))
                .filter(|x| x[1] - x[0] >= need)
                .collect();
        }
        for [from, to] in free {
            if best.is_none_or(|(width, _)| to - from > width + 0.5) {
                best = Some((to - from, [(from + to - text.1 * size) / 2.0, base]));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// Text in strokes, with `?` for characters that have none.
fn letters(text: &str) -> Lettering {
    let strokes = nestbolt_core::project::lettering;
    let plain = |c: char| match strokes(&c.to_string()) {
        Some(_) => c,
        None => '?',
    };
    strokes(text)
        .or_else(|| strokes(&text.chars().map(plain).collect::<String>()))
        .unwrap_or_default()
}

/// `engraved` gives the engraved lines of a part in its own frame, and `name`
/// what the drawing calls it. `long_side` is the size of the sheets in pixels.
pub fn png(
    job: &Job,
    layout: &Layout,
    engraved: impl Fn(&str) -> Vec<Vec<[f64; 2]>>,
    name: impl Fn(&str) -> Option<String>,
    long_side: f64,
) -> Vec<u8> {
    let size = (long_side / 100.0).clamp(LETTERS, 2.0 * LETTERS);
    let engraved: Vec<_> = job.parts.iter().map(|p| engraved(&p.id)).collect();
    let sheets: Vec<_> = layout
        .sheets
        .iter()
        .filter_map(|s| {
            job.stocks
                .iter()
                .find(|k| k.id == s.stock_id)
                .map(|k| (s, k))
        })
        .take(SHEETS)
        .collect();
    let across: f64 = sheets.iter().map(|(_, k)| k.width).sum();
    let tall = sheets.iter().map(|(_, k)| k.height).fold(0.0, f64::max);
    let scale = long_side / across.max(tall).max(1e-9);
    let pixels = |mm: f64| ((mm * scale).round() as usize).max(1);
    let width = sheets.iter().map(|(_, k)| pixels(k.width)).sum::<usize>()
        + GAP * sheets.len().saturating_sub(1)
        + 1;
    // The list: a number, a name and how many the shown sheets hold.
    let on_shown = |id: &str| {
        let shown =
            |p: &&Placement| p.part_id == id && sheets.iter().any(|(s, _)| s.id == p.sheet_id);
        layout.placements.iter().filter(shown).count()
    };
    let mut listed: Vec<_> = (job.parts.iter().enumerate())
        .map(|(i, part)| (i, on_shown(&part.id)))
        .filter(|(_, count)| *count > 0)
        .collect();
    let numbers: Vec<_> = (listed.iter().enumerate())
        .map(|(n, (i, _))| (*i, letters(&(n + 1).to_string())))
        .collect();
    listed.truncate(LISTED);
    let lines: Vec<_> = (listed.iter().enumerate())
        .map(|(n, &(i, count))| {
            let id = &job.parts[i].id;
            let name = name(id).map_or_else(|| id.clone(), |name| format!("{name} ({id})"));
            let name: String = name.chars().take(48).collect();
            letters(&format!("{}  {name}  x{count}", n + 1))
        })
        .collect();
    let row = 2.0 * size;
    let column = lines.iter().map(|l| l.1 * size).fold(0.0, f64::max) + 3.5 * size;
    let columns = ((width as f64 / column) as usize).max(1);
    // A line under every sheet says which one it is.
    let caption = pixels(tall) as f64 + 1.0 + 1.5 * size;
    let sheets_height = pixels(tall) + 1 + (2.0 * size) as usize;
    let height = sheets_height + (lines.len().div_ceil(columns) as f64 * row + 6.0) as usize;
    // A long name on a narrow sheet still gets its room.
    let width = width.max(column.ceil() as usize);
    let mut canvas = Canvas {
        width,
        height,
        pixels: vec![0; width * height],
    };
    let mut left = 0;
    for (sheet, stock) in sheets {
        let dot = |p: [f64; 2]| [left as f64 + p[0] * scale, (tall - p[1]) * scale];
        let rings = |g: &Polygon, move_to: &dyn Fn([f64; 2]) -> [f64; 2]| -> Vec<Vec<[f64; 2]>> {
            std::iter::once(&g.outer)
                .chain(&g.holes)
                .map(|r| r.iter().map(|&p| dot(move_to(p))).collect())
                .collect()
        };
        if stock.outline.is_empty() {
            let (w, h) = (stock.width, stock.height);
            let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
            canvas.fill(&[corners.map(dot).to_vec()], 1, true);
        }
        for g in &stock.outline {
            canvas.fill(&rings(g, &|p| p), 1, true);
        }
        for g in &stock.defects {
            canvas.fill(&rings(g, &|p| p), 3, true);
        }
        for placed in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let Some(i) = job.parts.iter().position(|p| p.id == placed.part_id) else {
                continue;
            };
            let colour = (PARTS + i % (PALETTE.len() - PARTS)) as u8;
            let transform = Affine::placement(&placed.transform);
            for g in &job.parts[i].geometry {
                canvas.fill(&rings(g, &|p| transform.apply(p)), colour, true);
            }
            for line in &engraved[i] {
                let points: Vec<_> = line.iter().map(|&p| dot(transform.apply(p))).collect();
                for ends in points.windows(2) {
                    canvas.line(ends[0], ends[1]);
                }
            }
        }
        for placed in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let part = job.parts.iter().position(|p| p.id == placed.part_id);
            let Some((i, number)) = numbers.iter().find(|(i, _)| Some(*i) == part) else {
                continue;
            };
            let transform = Affine::placement(&placed.transform);
            let drawn = (job.parts[*i].geometry.iter()).map(|g| rings(g, &|p| transform.apply(p)));
            let place = |rings: Vec<_>| {
                let at = |size| room(&rings, number, size).map(|at| (at, size));
                at(size).or_else(|| at(LETTERS))
            };
            if let Some((at, size)) = drawn.filter_map(place).next() {
                canvas.write(number, size, at, true);
            }
        }
        let measure = format!("{}  {:.0} x {:.0} mm", sheet.id, stock.width, stock.height);
        let names = [measure.as_str(), &sheet.id].map(letters);
        let fits = |name: &&Lettering| name.1 * size <= pixels(stock.width) as f64;
        if let Some(name) = names.iter().find(fits) {
            canvas.write(name, size, [left as f64 + 2.0, caption], false);
        }
        left += pixels(stock.width) + GAP;
    }
    for (n, (line, (i, _))) in lines.iter().zip(&listed).enumerate() {
        let x = (n % columns) as f64 * column + 4.0;
        let y = sheets_height as f64 + (n / columns) as f64 * row + 6.0;
        let (side, colour) = (1.3 * size, (PARTS + i % (PALETTE.len() - PARTS)) as u8);
        let swatch = vec![[x, y], [x + side, y], [x + side, y + side], [x, y + side]];
        canvas.fill(&[swatch], colour, true);
        canvas.write(line, size, [x + 2.0 * size, y + 1.15 * size], false);
    }
    encode(&canvas)
}

/// An indexed PNG. Rows are stored as differences from the row above, which are
/// mostly zero, so runs of one byte are all the compression it needs.
fn encode(canvas: &Canvas) -> Vec<u8> {
    let mut raw = Vec::with_capacity((canvas.width + 1) * canvas.height);
    for y in 0..canvas.height {
        raw.push(2); // the "up" filter
        for x in 0..canvas.width {
            let at = y * canvas.width + x;
            let above = if y > 0 {
                canvas.pixels[at - canvas.width]
            } else {
                0
            };
            raw.push(canvas.pixels[at].wrapping_sub(above));
        }
    }
    let mut header = vec![];
    header.extend((canvas.width as u32).to_be_bytes());
    header.extend((canvas.height as u32).to_be_bytes());
    header.extend([8, 3, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"PLTE", PALETTE.as_flattened());
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = !out[start..].iter().fold(!0u32, |mut crc, &byte| {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
        crc
    });
    out.extend(crc.to_be_bytes());
}

/// One fixed-Huffman deflate block (RFC 1951) of literals and distance-1 runs.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let (mut held, mut count) = (0u32, 0u32);
    let mut bits = |out: &mut Vec<u8>, value: u32, n: u32| {
        held |= value << count;
        count += n;
        while count >= 8 {
            out.push(held as u8);
            held >>= 8;
            count -= 8;
        }
    };
    // Huffman codes go in from their highest bit.
    let code = |value: u32, n: u32| value.reverse_bits() >> (32 - n);
    let symbol = |s: u32| match s {
        0..=143 => (code(0x30 + s, 8), 8),
        144..=255 => (code(0x190 + s - 144, 9), 9),
        256..=279 => (code(s - 256, 7), 7),
        _ => (code(0xC0 + s - 280, 8), 8),
    };
    bits(&mut out, 0b011, 3);
    let mut i = 0;
    while i < data.len() {
        let (value, n) = symbol(u32::from(data[i]));
        bits(&mut out, value, n);
        i += 1;
        let mut run = data[i..].iter().take_while(|&&b| b == data[i - 1]).count();
        while run >= 3 {
            // Length 258 (symbol 285) or a short one of 3 to 10 (257 to 264).
            let length = if run >= 258 { 258 } else { run.min(10) };
            let (value, n) = symbol(if length == 258 {
                285
            } else {
                254 + length as u32
            });
            bits(&mut out, value, n);
            bits(&mut out, 0, 5); // distance 1
            i += length;
            run -= length;
        }
    }
    bits(&mut out, 0, 7); // end of block
    bits(&mut out, 0, 7); // flush
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    out.extend(((b << 16) | a).to_be_bytes());
    out
}

pub fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let n = three
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= three.len() {
                char::from(SET[(n >> (18 - 6 * i)) as usize & 63])
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_number_goes_where_the_part_has_room() {
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        let text = super::letters("12");
        let size = super::LETTERS;
        let plate = [square(0.0, 200.0), square(60.0, 140.0)];
        let [x, y] = super::room(&plate, &text, size).unwrap();
        let clear = |v: f64, from: f64, to: f64| v < from || v > to;
        let right = x + text.1 * size;
        assert!(x > 0.0 && right < 200.0 && y - size > 0.0 && y < 200.0);
        assert!(
            right < 60.0 || x > 140.0 || (clear(y, 60.0, 140.0) && clear(y - size, 60.0, 140.0))
        );
        // Too low for the digits.
        let strip = [vec![[0.0, 0.0], [200.0, 0.0], [200.0, 9.0], [0.0, 9.0]]];
        assert!(super::room(&strip, &text, size).is_none());
        // A name in letters without strokes still gets a line.
        assert_eq!(
            super::letters("板 1").0.len(),
            super::letters("? 1").0.len()
        );
    }

    #[test]
    fn base64_pads() {
        for (text, code) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
        ] {
            assert_eq!(super::base64(text.as_bytes()), code);
        }
    }
}
