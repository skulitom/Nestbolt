//! Files that are no drawings, whatever their names say: a photo called
//! design.svg, a Word document, a web page saved in place of a download. Their
//! first bytes tell what they are.

const PICTURE: &str = "this is a picture, not a drawing: it has no lines to cut. Trace it to lines in a drawing program first, for example with Trace Bitmap in Inkscape, and save it as SVG";
const PHOTO: &str = "this is a photo, not a drawing: it has no lines to cut. Trace it to lines in a drawing program first, for example with Trace Bitmap in Inkscape, and save it as SVG";
const PDF: &str = "this is a PDF, which is not read here. Open it in the drawing program it came from, or in Inkscape, and save it as SVG with its page size in mm";
const ILLUSTRATOR: &str = "this is an Adobe Illustrator file, which is not read here. Open it in Illustrator or Inkscape, and save it as SVG with its page size in mm";
const POSTSCRIPT: &str = "this is an EPS or PostScript file, which is not read here. Open it in the drawing program it came from, or in Inkscape, and save it as SVG with its page size in mm";
const COREL: &str = "this is a CorelDRAW file, which is not read here. Open it in CorelDRAW or Inkscape, and save it as SVG with its page size in mm, or as DXF";
const DWG: &str = "this is an AutoCAD drawing (DWG), which is not read here. Open it in a CAD program and save it as DXF";
const MODEL: &str = "this is a 3D model, not a flat drawing. In the CAD program, export the flat face or sketch to cut as DXF";
const WORD: &str = "this is a Word document, not a drawing. If a drawing is in it, save that from the program it was made in, as SVG or DXF";
const SHEET: &str = "this is a workbook, not a drawing. A parts list is read from a file that ends in .xlsx, .ods or .csv";
const SLIDES: &str = "this is a PowerPoint file, not a drawing. If a drawing is in it, save that from the program it was made in, as SVG or DXF";
const OFFICE: &str = "this is an office document, not a drawing. If a drawing is in it, save that from the program it was made in, as SVG or DXF";
const ARCHIVE: &str = "this is a packed file (ZIP or alike), not a drawing. Unpack it, and choose the drawings that were in it";
const PACKED_SVG: &str = "this is a packed SVG (SVGZ), which is not read here. Open it in a drawing program and save it as plain SVG";
const WEB_PAGE: &str = "this is a web page, not a drawing: it was saved in place of the file it is about. Open the page and download the file itself";
const TEXT: &str = "this is a text document, not a drawing. If a drawing is in it, save that from the program it was made in, as SVG or DXF";
const EMPTY: &str =
    "this file is empty. Copy or download it again, or save it again from the drawing program";
const SVG_AS_DXF: &str =
    "this is an SVG drawing with the ending of a DXF. Rename it so that it ends in .svg";
const DXF_AS_SVG: &str =
    "this is a DXF drawing with the ending of an SVG. Rename it so that it ends in .dxf";
const UNKNOWN: &str = "this is no SVG or DXF drawing, but a file of another kind. Open it in the program it came from, and save it as SVG or DXF";

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// What a ZIP file holds, if that tells: many programs pack their documents as one.
fn packed(bytes: &[u8]) -> Option<&'static str> {
    // The names of its files stand between the files and again at its end.
    let ends = bytes.len().saturating_sub(64 * 1024);
    let has = |what: &str| {
        holds(&bytes[..bytes.len().min(64 * 1024)], what.as_bytes())
            || holds(&bytes[ends..], what.as_bytes())
    };
    Some(if has("word/document") || has("opendocument.text") {
        WORD
    } else if has("xl/workbook") || has("opendocument.spreadsheet") {
        SHEET
    } else if has("ppt/presentation") {
        SLIDES
    } else if has("opendocument") {
        OFFICE
    } else if has("content/riffData.cdr") || has("corel.draw") {
        COREL
    } else if has("3D/3dmodel.model") || has("Document.xml") && has("GuiDocument.xml") {
        MODEL
    } else {
        return None;
    })
}

/// The first element of an XML or HTML text in small letters, or what its
/// document type calls it. None if the text is neither.
fn first_element(mut text: &str) -> Option<&str> {
    loop {
        text = text.trim_start();
        let rest = text.strip_prefix('<')?;
        let end = if rest.starts_with("!--") {
            "-->"
        } else if rest.starts_with('?') {
            "?>"
        } else {
            let name = rest.strip_prefix("!doctype").unwrap_or(rest).trim_start();
            return name.split(|c: char| !c.is_ascii_alphanumeric()).next();
        };
        text = &text[text.find(end)? + end.len()..];
    }
}

/// What the content of a file shows it to be, if that is no drawing.
fn by_content(name: &str, bytes: &[u8]) -> Option<&'static str> {
    let starts = |with: &[u8]| bytes.starts_with(with);
    let ends = |with: &str| name.to_ascii_lowercase().ends_with(with);
    if starts(b"\xff\xd8\xff") {
        return Some(PHOTO);
    }
    if bytes.get(4..8) == Some(b"ftyp") {
        // HEIC and AVIF, the photos of phones; the same container holds films.
        let kind = bytes.get(8..12)?;
        let photo = [&b"hei"[..], b"hev", b"mif", b"msf", b"avi"].contains(&&kind[..3]);
        return Some(if photo { PHOTO } else { UNKNOWN });
    }
    let bitmap = starts(b"BM") && bytes.get(6..10) == Some(&[0; 4]);
    if bitmap
        || starts(b"\x89PNG\r\n")
        || starts(b"GIF8")
        || starts(b"II*\0")
        || starts(b"MM\0*")
        || starts(b"8BPS")
        || starts(b"gimp xcf")
        || starts(b"\0\0\x01\0")
        || starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
    {
        return Some(PICTURE);
    }
    if starts(b"%PDF-") {
        return Some(if ends(".ai") { ILLUSTRATOR } else { PDF });
    }
    if starts(b"%!PS") || starts(b"\xc5\xd0\xd3\xc6") {
        return Some(if ends(".ai") { ILLUSTRATOR } else { POSTSCRIPT });
    }
    if starts(b"RIFF") && bytes.get(8..11) == Some(b"CDR") {
        return Some(COREL);
    }
    let digits = |at: std::ops::Range<usize>| {
        (bytes.get(at)).is_some_and(|b| b.iter().all(u8::is_ascii_digit))
    };
    if starts(b"AC") && digits(2..6) || starts(b"AC1.") || starts(b"AC2.") {
        return Some(DWG);
    }
    if starts(b"PK\x03\x04") || starts(b"PK\x05\x06") {
        return packed(bytes).or(by_ending(name)).or(Some(ARCHIVE));
    }
    if starts(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        // Names inside it are in UTF-16.
        let has = |name: &str| {
            let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            holds(bytes, &wide)
        };
        return Some(if has("WordDocument") {
            WORD
        } else if has("Workbook") {
            SHEET
        } else if has("PowerPoint Document") {
            SLIDES
        } else if has("SwDocContentMgr") {
            MODEL
        } else {
            by_ending(name).unwrap_or(OFFICE)
        });
    }
    if starts(b"\x1f\x8b") {
        return Some(if ends(".svgz") || ends(".svg") {
            PACKED_SVG
        } else {
            ARCHIVE
        });
    }
    if starts(b"Rar!\x1a\x07") || starts(b"7z\xbc\xaf\x27\x1c") {
        return Some(ARCHIVE);
    }
    if starts(b"ISO-10303-21") {
        return Some(MODEL);
    }
    // A binary STL says how many triangles of 50 bytes follow its first 84.
    if let Some(count) = bytes.get(80..84) {
        let count = u32::from_le_bytes(count.try_into().expect("four bytes"));
        if count > 0 && bytes.len() as u64 == 84 + 50 * u64::from(count) {
            return Some(MODEL);
        }
    }
    let text = &bytes[..bytes.len().min(4096)];
    let text = String::from_utf8_lossy(text).to_ascii_lowercase();
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("{\\rtf") {
        return Some(TEXT);
    }
    if text.starts_with("solid") && text.contains("facet normal") {
        return Some(MODEL);
    }
    match first_element(text) {
        Some("html") => return Some(WEB_PAGE),
        Some("svg") if ends(".dxf") => return Some(SVG_AS_DXF),
        _ => {}
    }
    let mut lines = text.lines().map(str::trim);
    let dxf = starts(b"AutoCAD Binary DXF")
        || lines.next() == Some("0") && lines.next() == Some("section");
    if ends(".svg") && dxf {
        return Some(DXF_AS_SVG);
    }
    None
}

/// What the ending of a file's name says it is, if that is a format that people
/// try and that is not read here.
fn by_ending(name: &str) -> Option<&'static str> {
    let (_, ending) = name.rsplit_once('.')?;
    Some(match ending.to_ascii_lowercase().as_str() {
        "pdf" => PDF,
        "ai" => ILLUSTRATOR,
        "eps" | "ps" => POSTSCRIPT,
        "cdr" => COREL,
        "dwg" => DWG,
        "stl" | "step" | "stp" | "3mf" | "obj" | "iges" | "igs" | "f3d" | "sldprt" | "ipt"
        | "fcstd" | "skp" => MODEL,
        "jpg" | "jpeg" | "heic" | "heif" | "avif" => PHOTO,
        "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "psd" | "xcf" => PICTURE,
        "doc" | "docx" | "odt" => WORD,
        "xls" => SHEET,
        "ppt" | "pptx" | "odp" => SLIDES,
        "rtf" => TEXT,
        "zip" | "rar" | "7z" | "gz" => ARCHIVE,
        "svgz" => PACKED_SVG,
        "htm" | "html" => WEB_PAGE,
        _ => return None,
    })
}

/// What a file is that cannot be read as a drawing, and what to do about it, in
/// words for the person who chose it. None for one that may be a drawing.
pub fn not_a_drawing(name: &str, bytes: &[u8]) -> Option<&'static str> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Some(EMPTY);
    }
    by_content(name, bytes).or_else(|| by_ending(name))
}

/// The same for a file that turned out not to be text at all.
pub(super) fn unreadable(bytes: &[u8]) -> Option<&'static str> {
    // Text of one byte a character has no zeros; UTF-16 has been read by then.
    (bytes.iter().take(4096).any(|b| *b == 0)).then_some(UNKNOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with(names: &[&str]) -> Vec<u8> {
        let mut bytes = vec![];
        for name in names {
            bytes.extend(b"PK\x03\x04\x14\0\0\0\0\0");
            bytes.extend(name.as_bytes());
        }
        bytes
    }

    #[test]
    fn files_of_other_programs_are_known_by_their_first_bytes() {
        let ole = |name: &str| {
            let mut bytes = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1\0\0\0\0".to_vec();
            bytes.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
            bytes
        };
        let mut stl = vec![b' '; 80];
        stl.extend(2u32.to_le_bytes());
        stl.extend([0; 100]);
        // Whatever the name says.
        for (bytes, what) in [
            (b"\xff\xd8\xff\xe0\0\x10JFIF".to_vec(), "photo"),
            (b"\0\0\0\x18ftypheic\0\0\0\0".to_vec(), "photo"),
            (b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec(), "picture"),
            (b"GIF89a\x01\0".to_vec(), "picture"),
            (b"BM6\0\x0c\0\0\0\0\x006\0\0\0".to_vec(), "picture"),
            (b"RIFF\x10\0\0\0WEBPVP8 ".to_vec(), "picture"),
            (b"%PDF-1.7\n".to_vec(), "PDF"),
            (b"%!PS-Adobe-3.0 EPSF-3.0\n".to_vec(), "PostScript"),
            (b"RIFF\x10\0\0\0CDRDvrsn".to_vec(), "CorelDRAW"),
            (b"AC1032\0\0\0\0".to_vec(), "DWG"),
            (
                zip_with(&["[Content_Types].xml", "word/document.xml"]),
                "Word",
            ),
            (
                zip_with(&["[Content_Types].xml", "xl/workbook.xml"]),
                "workbook",
            ),
            (zip_with(&["ppt/presentation.xml"]), "PowerPoint"),
            (zip_with(&["3D/3dmodel.model"]), "3D model"),
            (zip_with(&["Class/Untitled.svg"]), "Unpack it"),
            (ole("WordDocument"), "Word"),
            (ole("Workbook"), "workbook"),
            (ole("Something"), "office"),
            (b"\x1f\x8b\x08\0\0".to_vec(), "SVGZ"),
            (b"Rar!\x1a\x07\x01\0".to_vec(), "Unpack it"),
            (b"ISO-10303-21;\nHEADER;".to_vec(), "3D model"),
            (stl, "3D model"),
            (b"solid part\nfacet normal 0 0 1\n".to_vec(), "3D model"),
            (
                b"\n<!DOCTYPE html>\n<html lang=\"en\">".to_vec(),
                "web page",
            ),
            (b"{\\rtf1\\ansi".to_vec(), "text document"),
            (b" \r\n".to_vec(), "empty"),
            (vec![], "empty"),
            (b"0\nSECTION\n2\nHEADER\n".to_vec(), "ends in .dxf"),
        ] {
            let said = not_a_drawing("design.svg", &bytes);
            assert!(said.is_some_and(|s| s.contains(what)), "{what}: {said:?}");
        }
        let svg = b"<?xml version=\"1.0\"?>\n<svg width=\"9mm\"/>";
        let said = not_a_drawing("design.DXF", svg);
        assert!(said.is_some_and(|s| s.contains("ends in .svg")), "{said:?}");
    }

    #[test]
    fn a_drawing_is_never_taken_for_something_else() {
        for (name, bytes) in [
            ("a.svg", &b"<svg/>"[..]),
            ("a.svg", b"\xef\xbb\xbf<?xml version=\"1.0\"?><svg/>"),
            // A web page inside a drawing, and words about one.
            (
                "a.svg",
                b"<svg><foreignObject><html/></foreignObject></svg>",
            ),
            ("a.svg", b"<!-- see <html> --><svg/>"),
            ("a.dxf", b"0\nSECTION\n2\nHEADER\n"),
            ("a.dxf", b"999\nmade by solid tools\n  0\nSECTION\n"),
            ("a.dxf", b"AutoCAD Binary DXF\r\n\x1a\0"),
            ("a.lbrn2", b"<?xml version=\"1.0\"?><LightBurnProject/>"),
            ("a.dxf", b"0\r\nSECTION\r\n"),
        ] {
            assert_eq!(not_a_drawing(name, bytes), None, "{name}");
        }
    }

    #[test]
    fn endings_speak_where_the_bytes_say_nothing() {
        for (name, what) in [
            ("part.obj", "flat face"),
            ("part.PDF", "SVG"),
            ("part.igs", "3D model"),
            ("old.xls", "workbook"),
        ] {
            let said = not_a_drawing(name, b"v 0 0 0\n");
            assert!(said.is_some_and(|s| s.contains(what)), "{name}: {said:?}");
        }
        // A packed file whose content tells nothing.
        for (name, what) in [
            ("My keyring.docx", "Word"),
            ("Keyring v3.f3d", "3D model"),
            ("class.svg", "Unpack it"),
        ] {
            let said = not_a_drawing(name, &zip_with(&["something"]));
            assert!(said.is_some_and(|s| s.contains(what)), "{name}: {said:?}");
        }
        assert_eq!(not_a_drawing("no ending", b"v 0 0 0\n"), None);
    }
}
