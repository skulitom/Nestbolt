//! A plain single-line alphabet for text on engraving layers. Laser programs
//! read live text differently: some leave it out, and others set it in a font of
//! their own. Lines come out the same everywhere, and CAD text is mostly drawn
//! with single-line fonts to begin with.
//!
//! The letters are drawn for Nestbolt, 10 units high with the baseline at 0 and
//! Y down. Strokes are SVG path data with absolute M, L, C and A commands only,
//! every token apart, so that a glyph moves by adding to its coordinates.

/// Capital height of the glyphs.
pub(crate) const CAPITAL: f64 = 10.0;
/// Room between two glyphs, and the width of a space.
const GAP: f64 = 2.2;
const SPACE: f64 = 5.0;

/// The strokes of one character and their width.
#[rustfmt::skip]
fn glyph(c: char) -> Option<(&'static str, f64)> {
    Some(match c {
        'A' => ("M 0 0 L 4 -10 L 8 0 M 1.4 -3.5 L 6.6 -3.5", 8.0),
        'B' => ("M 4 -5.2 L 0 -5.2 M 0 0 L 0 -10 L 4 -10 A 2.4 2.4 0 0 1 4 -5.2 A 2.6 2.6 0 0 1 4 0 L 0 0", 6.6),
        'C' => ("M 6.83 -8.54 A 4 5 0 1 0 6.83 -1.46", 6.8),
        'D' => ("M 0 0 L 0 -10 L 3 -10 A 4.5 5 0 0 1 3 0 L 0 0", 7.5),
        'E' => ("M 6 -10 L 0 -10 L 0 0 L 6 0 M 0 -5.2 L 5 -5.2", 6.0),
        'F' => ("M 6 -10 L 0 -10 L 0 0 M 0 -5.2 L 5 -5.2", 6.0),
        'G' => ("M 6.83 -8.54 A 4 5 0 1 0 6.83 -1.46 L 6.83 -4.5 L 4.5 -4.5", 6.8),
        'H' => ("M 0 0 L 0 -10 M 7 0 L 7 -10 M 0 -5.2 L 7 -5.2", 7.0),
        'I' => ("M 0 0 L 0 -10", 0.0),
        'J' => ("M 5 -10 L 5 -2.5 A 2.5 2.5 0 0 1 0 -2.5", 5.0),
        'K' => ("M 0 0 L 0 -10 M 7 -10 L 0 -3.5 M 2.5 -5.82 L 7 0", 7.0),
        'L' => ("M 0 -10 L 0 0 L 5.5 0", 5.5),
        'M' => ("M 0 0 L 0 -10 L 4 -2.5 L 8 -10 L 8 0", 8.0),
        'N' => ("M 0 0 L 0 -10 L 7 0 L 7 -10", 7.0),
        'O' => ("M 0 -5 A 4 5 0 0 1 8 -5 A 4 5 0 0 1 0 -5", 8.0),
        'P' => ("M 0 0 L 0 -10 L 4 -10 A 2.7 2.7 0 0 1 4 -4.6 L 0 -4.6", 6.7),
        'Q' => ("M 0 -5 A 4 5 0 0 1 8 -5 A 4 5 0 0 1 0 -5 M 5 -2.5 L 8 0.5", 8.0),
        'R' => ("M 0 0 L 0 -10 L 4 -10 A 2.7 2.7 0 0 1 4 -4.6 L 0 -4.6 M 3.5 -4.6 L 6.7 0", 6.7),
        'S' => ("M 6.3 -8.6 C 5.6 -9.6 4.5 -10 3.3 -10 C 1.5 -10 0.3 -9 0.3 -7.6 C 0.3 -4 6.5 -6 6.5 -2.6 C 6.5 -1 5.2 0 3.3 0 C 1.9 0 0.7 -0.5 0 -1.6", 6.5),
        'T' => ("M 0 -10 L 7 -10 M 3.5 -10 L 3.5 0", 7.0),
        'U' => ("M 0 -10 L 0 -3.5 A 3.5 3.5 0 0 0 7 -3.5 L 7 -10", 7.0),
        'V' => ("M 0 -10 L 4 0 L 8 -10", 8.0),
        'W' => ("M 0 -10 L 2.5 0 L 5 -10 L 7.5 0 L 10 -10", 10.0),
        'X' => ("M 0 0 L 7 -10 M 0 -10 L 7 0", 7.0),
        'Y' => ("M 0 -10 L 3.5 -5 L 7 -10 M 3.5 -5 L 3.5 0", 7.0),
        'Z' => ("M 0 -10 L 7 -10 L 0 0 L 7 0", 7.0),
        'a' => ("M 5.6 -7 L 5.6 0 M 5.6 -3.5 A 2.8 3.5 0 0 0 0 -3.5 A 2.8 3.5 0 0 0 5.6 -3.5", 5.6),
        'b' => ("M 0 -10 L 0 0 M 0 -3.5 A 2.8 3.5 0 0 1 5.6 -3.5 A 2.8 3.5 0 0 1 0 -3.5", 5.6),
        'c' => ("M 4.78 -5.97 A 2.8 3.5 0 1 0 4.78 -1.03", 4.8),
        'd' => ("M 5.6 -10 L 5.6 0 M 5.6 -3.5 A 2.8 3.5 0 0 0 0 -3.5 A 2.8 3.5 0 0 0 5.6 -3.5", 5.6),
        'e' => ("M 0 -3.5 L 5.6 -3.5 A 2.8 3.5 0 1 0 4.78 -1.03", 5.6),
        'f' => ("M 4 -10 L 3.5 -10 A 2 2 0 0 0 1.5 -8 L 1.5 0 M 0 -7 L 3.7 -7", 4.0),
        'g' => ("M 5.6 -7 L 5.6 0.2 A 2.8 2.8 0 0 1 0.6 1.93 M 5.6 -3.5 A 2.8 3.5 0 0 0 0 -3.5 A 2.8 3.5 0 0 0 5.6 -3.5", 5.6),
        'h' => ("M 0 -10 L 0 0 M 0 -4.2 A 2.6 2.8 0 0 1 5.2 -4.2 L 5.2 0", 5.2),
        'i' => ("M 0 -7 L 0 0 M 0 -10 L 0 -9", 0.0),
        'j' => ("M 1.8 -7 L 1.8 1.2 A 1.8 1.8 0 0 1 0 3 M 1.8 -10 L 1.8 -9", 1.8),
        'k' => ("M 0 -10 L 0 0 M 5 -7 L 0 -2.5 M 1.9 -4.21 L 5 0", 5.0),
        'l' => ("M 0 -10 L 0 -1.5 A 1.5 1.5 0 0 0 1.5 0", 1.5),
        'm' => ("M 0 -7 L 0 0 M 0 -4.6 A 2.2 2.4 0 0 1 4.4 -4.6 L 4.4 0 M 4.4 -4.6 A 2.2 2.4 0 0 1 8.8 -4.6 L 8.8 0", 8.8),
        'n' => ("M 0 -7 L 0 0 M 0 -4.2 A 2.6 2.8 0 0 1 5.2 -4.2 L 5.2 0", 5.2),
        'o' => ("M 0 -3.5 A 2.8 3.5 0 0 1 5.6 -3.5 A 2.8 3.5 0 0 1 0 -3.5", 5.6),
        'p' => ("M 0 -7 L 0 3 M 0 -3.5 A 2.8 3.5 0 0 1 5.6 -3.5 A 2.8 3.5 0 0 1 0 -3.5", 5.6),
        'q' => ("M 5.6 -7 L 5.6 3 M 5.6 -3.5 A 2.8 3.5 0 0 0 0 -3.5 A 2.8 3.5 0 0 0 5.6 -3.5", 5.6),
        'r' => ("M 0 -7 L 0 0 M 0 -4 A 3 3 0 0 1 3 -7 L 3.4 -7", 3.4),
        's' => ("M 4.5 -6 C 4 -6.7 3.2 -7 2.4 -7 C 1.1 -7 0.2 -6.3 0.2 -5.3 C 0.2 -2.8 4.7 -4.2 4.7 -1.8 C 4.7 -0.7 3.8 0 2.4 0 C 1.4 0 0.5 -0.4 0 -1.1", 4.7),
        't' => ("M 1.5 -9.5 L 1.5 -2 A 2 2 0 0 0 3.5 0 L 4 0 M 0 -7 L 3.8 -7", 4.0),
        'u' => ("M 0 -7 L 0 -2.8 A 2.6 2.8 0 0 0 5.2 -2.8 M 5.2 -7 L 5.2 0", 5.2),
        'v' => ("M 0 -7 L 2.8 0 L 5.6 -7", 5.6),
        'w' => ("M 0 -7 L 2 0 L 4 -7 L 6 0 L 8 -7", 8.0),
        'x' => ("M 0 0 L 5 -7 M 0 -7 L 5 0", 5.0),
        'y' => ("M 0 -7 L 2.8 0 M 5.6 -7 L 1.6 3", 5.6),
        'z' => ("M 0 -7 L 5 -7 L 0 0 L 5 0", 5.0),
        '0' => ("M 0 -5 A 3 5 0 0 1 6 -5 A 3 5 0 0 1 0 -5", 6.0),
        '1' => ("M 0 -8 L 2.5 -10 L 2.5 0", 2.5),
        '2' => ("M 0.2 -7.4 C 0.2 -9 1.4 -10 3 -10 C 4.7 -10 5.9 -9 5.9 -7.4 C 5.9 -5 2 -3 0 0 L 6 0", 6.0),
        '3' => ("M 0.2 -8.4 C 0.8 -9.5 1.8 -10 3 -10 C 4.6 -10 5.7 -9 5.7 -7.6 C 5.7 -6.2 4.6 -5.3 3 -5.3 L 2 -5.3 M 3 -5.3 C 4.8 -5.3 6 -4.3 6 -2.7 C 6 -1 4.7 0 3 0 C 1.6 0 0.6 -0.6 0 -1.8", 6.0),
        '4' => ("M 4.8 0 L 4.8 -10 L 0 -3 L 6.6 -3", 6.6),
        '5' => ("M 5.5 -10 L 0.9 -10 L 0.4 -5.6 C 1.1 -6.2 2 -6.5 3 -6.5 C 4.8 -6.5 6 -5.2 6 -3.3 C 6 -1.3 4.7 0 2.9 0 C 1.6 0 0.6 -0.6 0 -1.7", 6.0),
        '6' => ("M 5.4 -9 C 4.8 -9.6 4.1 -10 3.2 -10 C 1 -10 0 -7.6 0 -4 L 0 -3.2 A 3 3.2 0 0 0 6 -3.2 A 3 3.2 0 0 0 0 -3.2", 6.0),
        '7' => ("M 0 -10 L 6 -10 L 2 0", 6.0),
        '8' => ("M 0.5 -7.6 A 2.5 2.4 0 0 1 5.5 -7.6 A 2.5 2.4 0 0 1 0.5 -7.6 M 0 -2.6 A 3 2.6 0 0 1 6 -2.6 A 3 2.6 0 0 1 0 -2.6", 6.0),
        '9' => ("M 0.6 -1 C 1.2 -0.4 1.9 0 2.8 0 C 5 0 6 -2.4 6 -6 L 6 -6.8 A 3 3.2 0 0 0 0 -6.8 A 3 3.2 0 0 0 6 -6.8", 6.0),
        '!' => ("M 0 -10 L 0 -3 M 0 -1 L 0 0", 0.0),
        '"' | '“' | '”' | '„' => ("M 0 -10 L 0 -7.5 M 2 -10 L 2 -7.5", 2.0),
        '\'' | '‘' | '’' => ("M 0 -10 L 0 -7.5", 0.0),
        '#' => ("M 1.5 0 L 3 -10 M 5 0 L 6.5 -10 M 0 -3.3 L 7 -3.3 M 1 -6.7 L 8 -6.7", 8.0),
        '$' => ("M 6.3 -8.6 C 5.6 -9.6 4.5 -10 3.3 -10 C 1.5 -10 0.3 -9 0.3 -7.6 C 0.3 -4 6.5 -6 6.5 -2.6 C 6.5 -1 5.2 0 3.3 0 C 1.9 0 0.7 -0.5 0 -1.6 M 3.3 -11.3 L 3.3 1.3", 6.5),
        '%' => ("M 0 -7.8 A 1.8 2.2 0 0 1 3.6 -7.8 A 1.8 2.2 0 0 1 0 -7.8 M 5 -2.2 A 1.8 2.2 0 0 1 8.6 -2.2 A 1.8 2.2 0 0 1 5 -2.2 M 7.6 -10 L 1 0", 8.6),
        '&' => ("M 7.5 0 L 1.6 -6.4 C 0.2 -8 1.2 -10 3 -10 C 4.8 -10 5.6 -8 4 -6.7 L 1.4 -4.8 C -0.8 -3.2 0 0 3 0 C 5 0 6.5 -1.5 7 -4", 7.5),
        '(' => ("M 2 -11 C -0.7 -8 -0.7 -1 2 2", 2.0),
        ')' => ("M 0 -11 C 2.7 -8 2.7 -1 0 2", 2.0),
        '*' => ("M 2.5 -10 L 2.5 -5 M 0.3 -8.75 L 4.7 -6.25 M 4.7 -8.75 L 0.3 -6.25", 5.0),
        '+' => ("M 0 -4.5 L 6 -4.5 M 3 -7.5 L 3 -1.5", 6.0),
        ',' => ("M 0.8 -0.8 L 0.8 0.2 L 0 2", 0.8),
        '-' | '\u{2010}' | '\u{2011}' => ("M 0 -4.5 L 4 -4.5", 4.0),
        '–' | '−' => ("M 0 -4.5 L 6 -4.5", 6.0),
        '—' => ("M 0 -4.5 L 10 -4.5", 10.0),
        '.' => ("M 0 -1 L 0 0", 0.0),
        '/' => ("M 0 1 L 5 -11", 5.0),
        ':' => ("M 0 -6 L 0 -5 M 0 -1 L 0 0", 0.0),
        ';' => ("M 0.8 -6 L 0.8 -5 M 0.8 -0.8 L 0.8 0.2 L 0 2", 0.8),
        '<' => ("M 5.5 -7.5 L 0 -4.5 L 5.5 -1.5", 5.5),
        '=' => ("M 0 -6 L 6 -6 M 0 -3 L 6 -3", 6.0),
        '>' => ("M 0 -7.5 L 5.5 -4.5 L 0 -1.5", 5.5),
        '?' => ("M 0 -8 C 0.3 -9.3 1.4 -10 2.7 -10 C 4.4 -10 5.5 -9 5.5 -7.6 C 5.5 -5.3 2.7 -5.5 2.7 -3 M 2.7 -1 L 2.7 0", 5.5),
        '@' => ("M 6.8 -6.6 L 6.8 -3.6 C 6.8 -1.4 10 -1.6 10 -5 A 5 5 0 1 0 7.8 -0.86 M 6.8 -4.7 A 1.9 2.2 0 0 0 3 -4.7 A 1.9 2.2 0 0 0 6.8 -4.7", 10.0),
        '[' => ("M 2 -11 L 0 -11 L 0 2 L 2 2", 2.0),
        '\\' => ("M 0 -11 L 5 1", 5.0),
        ']' => ("M 0 -11 L 2 -11 L 2 2 L 0 2", 2.0),
        '^' => ("M 0 -7 L 2.5 -10 L 5 -7", 5.0),
        '_' => ("M 0 2 L 7 2", 7.0),
        '`' => ("M 0 -10 L 1.5 -8.5", 1.5),
        '{' => ("M 2.5 -11 C 0 -11 2.2 -4.5 0 -4.5 C 2.2 -4.5 0 2 2.5 2", 2.5),
        '|' => ("M 0 -11 L 0 2", 0.0),
        '}' => ("M 0 -11 C 2.5 -11 0.3 -4.5 2.5 -4.5 C 0.3 -4.5 2.5 2 0 2", 2.5),
        '~' => ("M 0 -4 C 1 -6 2.5 -5.5 3 -4.5 C 3.5 -3.5 5 -3 6 -5", 6.0),
        '°' => ("M 0 -8.4 A 1.6 1.6 0 0 1 3.2 -8.4 A 1.6 1.6 0 0 1 0 -8.4", 3.2),
        '±' => ("M 0 -5.5 L 6 -5.5 M 3 -8.5 L 3 -2.5 M 0 -0.5 L 6 -0.5", 6.0),
        '×' => ("M 0 -7 L 5 -2 M 0 -2 L 5 -7", 5.0),
        '⌀' | 'Ø' => ("M 0 -5 A 4 5 0 0 1 8 -5 A 4 5 0 0 1 0 -5 M 0.8 0.8 L 7.2 -10.8", 8.0),
        'ø' => ("M 0 -3.5 A 2.8 3.5 0 0 1 5.6 -3.5 A 2.8 3.5 0 0 1 0 -3.5 M 0 0.6 L 5.6 -7.6", 5.6),
        'µ' | 'μ' => ("M 0 -7 L 0 3 M 0 -2.8 A 2.6 2.8 0 0 0 5.2 -2.8 M 5.2 -7 L 5.2 0", 5.2),
        'ß' => ("M 0 0 L 0 -7.5 A 2.5 2.5 0 0 1 5 -7.5 C 5 -6 3.6 -5.6 3 -5.3 C 4.8 -5 5.8 -4 5.8 -2.5 C 5.8 -1 4.6 0 3 0 L 2 0", 5.8),
        '€' => ("M 7.6 -8.54 A 4 5 0 1 0 7.6 -1.46 M 0 -6 L 5.8 -6 M 0 -4 L 5.8 -4", 7.6),
        'Æ' => ("M 0 0 L 5 -10 L 10 -10 M 5 -10 L 5 0 L 10 0 M 5 -5.2 L 9 -5.2 M 1.75 -3.5 L 5 -3.5", 10.0),
        'æ' => ("M 5.6 -3.5 A 2.8 3.5 0 0 0 0 -3.5 A 2.8 3.5 0 0 0 5.6 -3.5 L 11.2 -3.5 A 2.8 3.5 0 1 0 10.38 -1.03", 11.2),
        'ł' => ("M 1.2 -10 L 1.2 -1.5 A 1.5 1.5 0 0 0 2.7 0 M 0 -4 L 2.6 -6", 2.7),
        'Ł' => ("M 0.8 -10 L 0.8 0 L 6.3 0 M 0 -3.8 L 3.2 -6.2", 6.3),
        'ı' => ("M 0 -7 L 0 0", 0.0),
        _ => return None,
    })
}

/// Letters with a mark, by mark: the marked letters, then their plain letters.
#[rustfmt::skip]
const MARKED: [(&str, &str, &str); 11] = [
    ("ÄËÏÖÜŸäëïöüÿ", "AEIOUYaeıouy", "M -1.4 -1 L -1.4 0 M 1.4 -1 L 1.4 0"),
    ("ÁÉÍÓÚÝĆŃŚŹáéíóúýćńśź", "AEIOUYCNSZaeıouycnsz", "M -0.7 0 L 0.9 -1.8"),
    ("ÀÈÌÒÙàèìòù", "AEIOUaeıou", "M 0.7 0 L -0.9 -1.8"),
    ("ÂÊÎÔÛâêîôû", "AEIOUaeıou", "M -1.5 0 L 0 -1.7 L 1.5 0"),
    ("ČĎĚŇŘŠŤŽčěňřšž", "CDENRSTZcenrsz", "M -1.5 -1.7 L 0 0 L 1.5 -1.7"),
    ("ÃÑÕãñõ", "ANOano", "M -1.7 -0.2 C -0.9 -1.6 0.7 0.4 1.7 -1.1"),
    ("ÅŮåů", "AUau", "M -1 -0.8 A 1 1 0 0 1 1 -0.8 A 1 1 0 0 1 -1 -0.8"),
    ("ŻİĖżė", "ZIEze", "M 0 -1 L 0 0"),
    ("ŐŰőű", "OUou", "M -1.6 0 L -0.4 -1.8 M 0.6 0 L 1.8 -1.8"),
    ("ĞğĂă", "GgAa", "M -1.4 -1.5 C -1 0.2 1 0.2 1.4 -1.5"),
    ("ÇŞçş", "CScs", ""),
];
const CEDILLA: &str = "M 0.3 0 L -0.2 1 C 1.5 0.9 1.3 2.8 -0.7 2.5";
/// Letters with a tail at the lower right.
const TAILED: (&str, &str, &str) = ("ĄĘąę", "AEae", "M 0 0 C -1.5 1 -1 2.6 0.6 2.2");

/// Path data moved by `x` and `y`.
fn moved(path: &str, x: f64, y: f64, out: &mut String) {
    let (mut command, mut at) = ("", 0);
    for token in path.split(' ') {
        let shift = if token.starts_with(|c: char| c.is_ascii_uppercase()) {
            (command, at) = (token, 0);
            None
        } else {
            // An arc has its radii, rotation and flags before its end point.
            let place = if command == "A" { at - 5 } else { at % 2 };
            at += 1;
            Some([x, y].get(place as usize).copied().unwrap_or(0.0))
        };
        if !out.is_empty() {
            out.push(' ');
        }
        match shift {
            None => out.push_str(token),
            Some(shift) => {
                let value: f64 = token.parse().expect("glyphs hold plain numbers");
                out.push_str(&crate::export::num(value + shift));
            }
        }
    }
}

/// Draw one character at `x`; returns its width.
fn draw(c: char, x: f64, out: &mut String) -> Option<f64> {
    if let Some((path, width)) = glyph(c) {
        moved(path, x, 0.0, out);
        return Some(width);
    }
    for (letters, plain, mark) in MARKED.into_iter().chain([TAILED]) {
        let Some(i) = letters.chars().position(|l| l == c) else {
            continue;
        };
        let base = plain.chars().nth(i)?;
        let (path, width) = glyph(base)?;
        moved(path, x, 0.0, out);
        let above = if base.is_uppercase() { -11.2 } else { -8.2 };
        let (mark, dx, dy) = match mark {
            "" => (CEDILLA, width / 2.0, 0.0),
            tail if tail == TAILED.2 => (tail, width - 0.6, 0.0),
            mark => (mark, width / 2.0, above),
        };
        moved(mark, x + dx, dy, out);
        return Some(width);
    }
    None
}

/// A line of text as path data, with its left end at 0, and its width; or its
/// first character that the alphabet does not have.
pub(super) fn line(text: &str) -> Result<(String, f64), char> {
    let mut out = String::new();
    let (mut x, mut end) = (0.0, 0.0);
    for c in text.chars() {
        if c.is_whitespace() {
            x += SPACE;
            continue;
        }
        end = x + draw(c, x, &mut out).ok_or(c)?;
        x = end + GAP;
    }
    Ok((out, end))
}

/// Whether the alphabet can write this character.
#[cfg(feature = "search")]
pub(crate) fn has(c: char) -> bool {
    c.is_whitespace() || draw(c, 0.0, &mut String::new()).is_some()
}

/// A line of text as strokes, in the glyphs' units; or the character that is missing.
#[cfg(feature = "search")]
pub(crate) fn contours(text: &str) -> Result<Vec<crate::curves::Contour>, char> {
    let (path, _) = line(text)?;
    let source = super::Origin::dxf("", "path");
    let pieces = super::svg_path(&path, &source).unwrap_or_default();
    let contour = |p: super::Piece| crate::curves::Contour {
        start: p.start,
        segments: p.segments,
    };
    Ok(pieces.into_iter().map(contour).collect())
}

/// The same path data moved by `x` and `y`.
pub(super) fn shifted(path: &str, x: f64, y: f64) -> String {
    let mut out = String::new();
    if !path.is_empty() {
        moved(path, x, y, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_draws_inside_its_width() {
        let ascii = (33..127u8).map(char::from);
        let marked = MARKED
            .iter()
            .chain([&TAILED])
            .flat_map(|(marked, plain, _)| {
                assert_eq!(marked.chars().count(), plain.chars().count(), "{marked}");
                marked.chars()
            });
        for c in ascii.chain(marked).chain("°±×⌀Øøµßæ€–—“’".chars()) {
            let (path, width) = line(&c.to_string()).unwrap_or_else(|c| panic!("no {c}"));
            let source = super::super::Origin::dxf("MARK", "path");
            let pieces = super::super::svg_path(&path, &source).unwrap();
            for piece in pieces {
                let (mut points, mut from) = (vec![piece.start], piece.start);
                for segment in &piece.segments {
                    segment.flatten(from, 0.01, &mut points).unwrap();
                    from = segment.end();
                }
                let [x0, y0, x1, y1] = crate::curves::bounds(&points);
                let mark = if width < 3.0 { 2.0 } else { 0.05 };
                assert!(
                    x0 > -mark && x1 < width + mark,
                    "{c}: {x0} to {x1} of {width}"
                );
                assert!(y0 > -13.1 && y1 < 3.1, "{c}: {y0} to {y1}");
            }
        }
        assert_eq!(line("A 棚"), Err('棚'));
        assert_eq!(line("I I").unwrap().1, GAP + SPACE);
    }
}
