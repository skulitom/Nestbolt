//! A small PNG of a layout, so an agent or a person without a CAD viewer can
//! look at it. Sheets stand side by side; every part id has its own colour.
use nestbolt_core::curves::Affine;
use nestbolt_validator::{
    Polygon,
    job::{Job, Layout},
};

/// Sheets drawn; a longer job shows its first ones.
pub const SHEETS: usize = 6;
const LONG_SIDE: f64 = 900.0;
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
        for y in 0..self.height {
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
}

/// `engraved` gives the engraved lines of a part in its own frame.
pub fn png(job: &Job, layout: &Layout, engraved: impl Fn(&str) -> Vec<Vec<[f64; 2]>>) -> Vec<u8> {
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
    let scale = LONG_SIDE / across.max(tall).max(1e-9);
    let pixels = |mm: f64| ((mm * scale).round() as usize).max(1);
    let width = sheets.iter().map(|(_, k)| pixels(k.width)).sum::<usize>()
        + GAP * sheets.len().saturating_sub(1)
        + 1;
    let height = pixels(tall) + 1;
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
        left += pixels(stock.width) + GAP;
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
