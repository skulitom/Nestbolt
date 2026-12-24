//! The browser app as this program carries it: the page, what it loads, its examples and
//! the notices, each compressed as a browser unpacks it. `build.rs` puts it into the
//! program; a debug build also reads it from a folder when it runs.
use std::{fs, io, path::Path};

/// `path` is what an address names after its first `/`, and `kind` the type of its content.
pub struct File {
    pub path: String,
    pub kind: &'static str,
    pub gzip: Vec<u8>,
}

/// The app in `folder`, which is the `web/dist` of a build, and the pages that stay on the
/// website, such as `results/`.
pub fn read(folder: &Path) -> io::Result<(Vec<File>, Vec<String>)> {
    let mut paths = vec![];
    list(folder, "", &mut paths)?;
    // The same program from the same app, whatever order the disk gives.
    paths.sort();
    let (mut files, mut elsewhere) = (vec![], vec![]);
    for path in paths {
        if path == "index.html"
            || path == "THIRD_PARTY_NOTICES.txt"
            || path.starts_with("assets/")
            || path.starts_with("examples/")
        {
            let mut content = fs::read(folder.join(&path))?;
            if path == "index.html" {
                // How the app knows that this program serves it, and not the website.
                let page = String::from_utf8(content).map_err(io::Error::other)?;
                content = page.replacen("<html", "<html data-program", 1).into();
            }
            let (kind, gzip) = (kind(&path), gzip(&content));
            files.push(File { path, kind, gzip });
        } else if let Some(page) = path.strip_suffix("index.html") {
            elsewhere.push(page.to_owned());
        }
    }
    Ok((files, elsewhere))
}

/// Every file in `folder` and below, named from `above`.
fn list(folder: &Path, above: &str, paths: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            list(&path, &format!("{above}{name}/"), paths)?;
        } else {
            paths.push(format!("{above}{name}"));
        }
    }
    Ok(())
}

fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "jpg" => "image/jpeg",
        "png" => "image/png",
        // The app does not ask for the type of what it fetches.
        _ => "application/octet-stream",
    }
}

/// As RFC 1952 has it, without a name and a time: ten bytes before the packed ones, and
/// a checksum and the length after them.
fn gzip(content: &[u8]) -> Vec<u8> {
    let mut packed = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    packed.extend(miniz_oxide::deflate::compress_to_vec(content, 9));
    let sum = !content.iter().fold(!0, |sum: u32, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| {
            sum >> 1 ^ if sum & 1 == 1 { 0xedb8_8320 } else { 0 }
        })
    });
    packed.extend(sum.to_le_bytes());
    packed.extend((content.len() as u32).to_le_bytes());
    packed
}
