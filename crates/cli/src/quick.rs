//! One-step nesting: drawings in, a few flags instead of a request file, and a
//! run folder that later commands need nothing but.
use std::{
    fs,
    io::IsTerminal,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use nestbolt_core::project::{Library, LibraryPart, Request, read_request};
use nestbolt_validator::job::Layout;
use serde_json::{Value, json};

/// How drawings are read, for `import` and for `nest` with drawings.
#[derive(Args, Default)]
pub struct ImportArgs {
    /// Maximum distance between exact curves and nesting polygons, in mm [default: 0.005].
    #[arg(long)]
    tolerance: Option<f64>,
    /// Millimetres per SVG user unit when a document has no size in mm or another real unit
    /// [default: 0.264583, 96 to the inch; Adobe Illustrator counts 72: 0.352778].
    #[arg(long)]
    svg_user_unit_mm: Option<f64>,
    /// Millimetres per DXF unit when $INSUNITS is missing.
    #[arg(long)]
    dxf_unit_mm: Option<f64>,
    /// Close larger gaps up to this many mm (off by default, maximum 1).
    #[arg(long = "close-gaps")]
    close_gaps_mm: Option<f64>,
    /// Comma-separated cut layer names (otherwise prefer cut/outline/profile).
    #[arg(long, value_delimiter = ',')]
    layers: Option<Vec<String>>,
    /// Comma-separated DXF ACI numbers or RGB colours such as #000000.
    #[arg(long, value_delimiter = ',')]
    colors: Option<Vec<String>>,
    /// Stock-outline layers offered separately from parts (defaults to SHEET).
    /// Supply the flag without values to disable stock-outline discovery.
    #[arg(long, value_delimiter = ',', num_args = 0..)]
    sheet_layers: Option<Vec<String>>,
    /// Comma-separated layers of lines and text to engrave, or colours such as '#0000ff',
    /// `text` for all text, `open` for open lines or `around-holes` for closed outlines in a DXF
    /// part that have further ones inside, which then are holes of the part: never cut, moved
    /// with their part, and on a layer of their own in the DXF exports.
    #[arg(long, value_delimiter = ',')]
    engrave_layers: Option<Vec<String>>,
    /// Keep text on engraving layers as text, for laser software to set in its own font.
    /// Without it the text is drawn as single lines, which every program reads alike.
    #[arg(long, requires = "engrave_layers")]
    live_text: bool,
    /// Comma-separated part ids to add a mirror image of, as `<id>-mirrored`: the right side
    /// to a left one, with its engraving, pockets and holes.
    #[arg(long, value_delimiter = ',')]
    mirrored_copies: Option<Vec<String>>,
}

impl ImportArgs {
    fn is_empty(&self) -> bool {
        self.tolerance.is_none()
            && self.svg_user_unit_mm.is_none()
            && self.dxf_unit_mm.is_none()
            && self.close_gaps_mm.is_none()
            && self.layers.is_none()
            && self.colors.is_none()
            && self.sheet_layers.is_none()
            && self.engrave_layers.is_none()
            && !self.live_text
            && self.mirrored_copies.is_none()
    }

    pub fn import(self, inputs: &[PathBuf]) -> Result<Library> {
        let mut options = nestbolt_core::import::Options {
            close_gaps_mm: self.close_gaps_mm,
            layers: self.layers,
            colors: self.colors,
            sheet_layers: self.sheet_layers,
            engrave_layers: self.engrave_layers,
            live_text: self.live_text,
            mirrored_copies: self.mirrored_copies,
            ..Default::default()
        };
        if let Some(t) = self.tolerance {
            options.tolerance = t;
        }
        if let Some(u) = self.svg_user_unit_mm {
            options.svg_user_unit = u;
        }
        if let Some(u) = self.dxf_unit_mm {
            options.dxf_unit = u;
        }
        let files = inputs
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("input file name")?
                    .to_owned();
                let bytes = fs::read(p).with_context(|| format!("cannot read {}", p.display()))?;
                let text = nestbolt_core::import::decode_drawing(&name, &bytes)
                    .with_context(|| format!("cannot decode {}", p.display()))?;
                Ok((name, text))
            })
            .collect::<Result<Vec<_>>>()?;
        Library::import(&files, &options).map_err(|error| {
            // The message names the browser's setting; here it is an option.
            let text = format!("{error:#}");
            let gap = text
                .split("enable Close gaps up to ")
                .skip(1)
                .filter_map(|rest| rest.split(' ').next()?.parse().ok())
                .fold(0.0, f64::max);
            if gap > 0.0 {
                anyhow::anyhow!("{text}\nTo close them, add --close-gaps {gap}")
            } else {
                error
            }
        })
    }
}

/// The drawings that were named. PowerShell and cmd leave `*` and `?` to the
/// program, where other shells fill in the names, so on Windows they are filled
/// in here: in a file's name, which cannot hold them, and in order of name.
pub fn named_files(given: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    let mut files = Vec::with_capacity(given.len());
    for path in given {
        let pattern = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !cfg!(windows) || !pattern.contains(['*', '?']) {
            files.push(path);
            continue;
        }
        let folder = path.parent().filter(|p| !p.as_os_str().is_empty());
        let listed = folder.unwrap_or(Path::new("."));
        let mut found = Vec::new();
        for entry in fs::read_dir(listed)
            .with_context(|| format!("cannot look for {pattern} in {}", listed.display()))?
        {
            let name = entry?.file_name();
            let wanted = (name.to_str()).is_some_and(|n| fits(pattern, n));
            // Not a folder, whatever it is called.
            if wanted && listed.join(&name).is_file() {
                found.push(folder.map_or_else(|| PathBuf::from(&name), |f| f.join(&name)));
            }
        }
        ensure!(!found.is_empty(), "no file matches {}", path.display());
        found.sort_by_key(|p: &PathBuf| p.to_string_lossy().to_lowercase());
        files.append(&mut found);
    }
    Ok(files)
}

/// Whether a file's name fits a pattern: `*` is any text and `?` one character.
/// Capitals and small letters are the same, as in Windows.
fn fits(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<_>, Vec<_>) = (pattern.chars().collect(), name.chars().collect());
    let (mut p, mut n, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p + 1, n));
                p += 1;
            }
            Some(c) if *c == '?' || c.to_lowercase().eq(name[n].to_lowercase()) => {
                p += 1;
                n += 1;
            }
            // Only the last star needs to take in more: any longer text of an earlier one leaves less to fit.
            _ => {
                let Some((after, taken)) = star else {
                    return false;
                };
                star = Some((after, taken + 1));
                (p, n) = (after, taken + 1);
            }
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// What to nest: drawings or a library, with flags or a request.
#[derive(Args)]
pub struct Source {
    /// SVG, DXF or LightBurn drawings to nest, such as parts.svg or *.dxf.
    #[arg(required_unless_present = "library", conflicts_with = "library")]
    drawings: Vec<PathBuf>,
    /// A library from `import`, or a LightBurn project, in place of drawings.
    #[arg(long)]
    library: Option<PathBuf>,
    /// Sheet size in mm, as 600x400, 24x12in, or 600x400x3 for three sheets
    /// (otherwise as many as needed). Repeat it for several sizes.
    #[arg(
        long = "sheet",
        value_name = "WxH",
        value_parser = sheet,
        required_unless_present = "request",
        conflicts_with = "request"
    )]
    sheets: Vec<SheetSize>,
    /// Border to keep clear on every side of each sheet [default: 5].
    #[arg(long, value_parser = length, conflicts_with = "request")]
    margin: Option<f64>,
    /// Smallest gap between parts; include the kerf [default: 1].
    #[arg(long, value_parser = length, conflicts_with = "request")]
    spacing: Option<f64>,
    /// Copies of every part, or of one as parts-1=4, by its name in the drawing
    /// as frame=4 or, for the only part of plate.dxf, as plate=4 (repeatable).
    /// Naming parts nests only those, unless a number for every part is given
    /// too [default: 1].
    #[arg(long, value_name = "N|ID=N", conflicts_with = "request")]
    quantity: Vec<String>,
    /// Allowed turns: free, none, or degrees such as 0,180 [default: 0,90,180,270].
    #[arg(long, allow_hyphen_values = true, conflicts_with = "request")]
    rotations: Option<String>,
    /// Fill the sheet with as many copies of one part as fit. Name the part as
    /// --fill=ID when the drawing has several.
    #[arg(
        long,
        value_name = "ID",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "",
        conflicts_with_all = ["request", "quantity"]
    )]
    fill: Option<String>,
    /// A request JSON file, for settings the flags do not cover.
    #[arg(long)]
    request: Option<PathBuf>,
    #[command(flatten)]
    import: ImportArgs,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SheetSize {
    width: f64,
    height: f64,
    count: Option<u32>,
}

/// Millimetres from `5`, `5mm` or `0.25in`.
fn length(text: &str) -> Result<f64, String> {
    let lower = text.trim().to_ascii_lowercase();
    let (number, unit) = match (lower.strip_suffix("in"), lower.strip_suffix("mm")) {
        (Some(n), _) => (n, 25.4),
        (_, Some(n)) => (n, 1.0),
        _ => (lower.as_str(), 1.0),
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v * unit)
        .ok_or_else(|| format!("{text:?} is not a length such as 5, 5mm or 0.25in"))
}

fn sheet(text: &str) -> Result<SheetSize, String> {
    let wrong = || format!("{text:?} is not a sheet size such as 600x400, 24x12in or 600x400x3");
    let lower = text.trim().to_ascii_lowercase().replace('×', "x");
    let fields: Vec<_> = lower.split('x').map(str::trim).collect();
    let (width, height, count) = match fields[..] {
        [w, h] => (w, h, None),
        [w, h, n] => (w, h, Some(n.parse().map_err(|_| wrong())?)),
        _ => return Err(wrong()),
    };
    // One unit is meant for both: 24x12in.
    let shared = |side: &str, other: &str| {
        if other.ends_with("in") && side.ends_with(|c: char| c.is_ascii_digit()) {
            length(&format!("{side}in"))
        } else {
            length(side)
        }
    };
    let size = SheetSize {
        width: shared(width, height).map_err(|_| wrong())?,
        height: shared(height, width).map_err(|_| wrong())?,
        count,
    };
    (size.width > 0.0 && size.height > 0.0 && count != Some(0))
        .then_some(size)
        .ok_or_else(wrong)
}

impl Source {
    pub fn library(&self) -> Option<&Path> {
        self.library.as_deref()
    }

    /// Whether flags say what to nest, not a request file.
    pub fn by_flags(&self) -> bool {
        self.request.is_none()
    }

    /// Whether `--fill` was given.
    pub fn fills(&self) -> bool {
        self.fill.is_some()
    }

    /// The library, its JSON for the run folder, the request, the folder's name, and
    /// the parts that nobody said a number for, which are not nested.
    pub fn open(mut self) -> Result<(Library, String, Request, String, Vec<String>)> {
        self.drawings = named_files(self.drawings)?;
        let first = self
            .library
            .as_deref()
            .or(self.drawings.first().map(PathBuf::as_path))
            .context("name a drawing or a library")?;
        let name = first
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("parts")
            .to_owned();
        let from_library = self.library.is_some();
        let library = match &self.library {
            Some(path) => {
                ensure!(
                    self.import.is_empty(),
                    "import options such as --layers belong to drawings; {} is already imported",
                    path.display()
                );
                load_library(path)?
            }
            None => self.import.import(&self.drawings)?,
        };
        // Reading a number back can change its last binary digit, and with it a
        // repeatable layout. So a drawing is nested as the run folder will read it.
        let text = serde_json::to_string(&library)?;
        let library = if from_library {
            library
        } else {
            serde_json::from_str(&text)?
        };
        let request = match &self.request {
            Some(path) => load_request(path)?,
            None => flags(
                &name,
                &library,
                &self.sheets,
                self.margin.unwrap_or(5.0),
                self.spacing.unwrap_or(1.0),
                &self.quantity,
                self.rotations.as_deref(),
                self.fill.as_deref(),
            )?,
        };
        // `--fill` is about one part, and a plain number or `=0` is an answer too.
        let mut left_out = library.left_out(&request);
        let named = self.quantity.iter().map(|q| q.rsplit_once('='));
        if self.fill.is_some() || named.clone().any(|q| q.is_none()) {
            left_out.clear();
        }
        for (id, _) in named.flatten() {
            let id = &library.parts[find(&library, id)?].id;
            left_out.retain(|p| p != id);
        }
        if !from_library && !library.warnings.is_empty() {
            note(
                &json!({"stage": "import", "warnings": import_messages(&library)}),
                || import_messages(&library).join("\n"),
            );
        }
        Ok((library, text, request, name, left_out))
    }
}

/// The import messages, naming the options that settle a guessed scale.
pub fn import_messages(library: &Library) -> Vec<String> {
    (library.warnings.iter())
        .map(|w| nestbolt_core::import::with_unit_options(w, "--svg-user-unit-mm", "--dxf-unit-mm"))
        .collect()
}

/// A part's name in its drawing, when that differs from its id.
fn drawn_name<'a>(library: &'a Library, part: &'a LibraryPart) -> Option<&'a str> {
    if part.label.is_some() {
        return part.label.as_deref();
    }
    let (_, name) = library.drawing_and_element(&part.source)?;
    (!name.is_empty() && name != part.id).then_some(name)
}

/// The parts a message can list, with their names in the drawing.
fn names(library: &Library) -> String {
    format!("the parts are {}", listed(library, library.parts.iter()))
}

fn listed<'a>(
    library: &'a Library,
    parts: impl ExactSizeIterator<Item = &'a LibraryPart>,
) -> String {
    let more = parts.len().saturating_sub(20);
    let shown = parts.take(20).map(|p| match drawn_name(library, p) {
        Some(name) => format!("{} ({name})", p.id),
        None => p.id.clone(),
    });
    let mut text = shown.collect::<Vec<_>>().join(", ");
    if more > 0 {
        text += &format!(" and {more} more");
    }
    text
}

/// The parts drawn in the files with this name, given with or without its ending.
fn in_file(library: &Library, name: &str) -> Vec<usize> {
    let named =
        |file: &str| file == name || file.rsplit_once('.').is_some_and(|(stem, _)| stem == name);
    let drawn_in = |part: &LibraryPart| {
        (library.drawing_and_element(&part.source)).is_some_and(|(file, _)| named(file))
    };
    (0..library.parts.len())
        .filter(|&i| drawn_in(&library.parts[i]))
        .collect()
}

/// A part by its id, by a name that only one part has in the drawings, or by the
/// name of its file when that holds no other part. The label of an SVG part comes
/// last: it is newer than the others, and takes none of their meanings.
fn find(library: &Library, id: &str) -> Result<usize> {
    if let Some(index) = library.parts.iter().position(|p| p.id == id) {
        return Ok(index);
    }
    let svg_element = |part: &LibraryPart| {
        let (file, element) = library.drawing_and_element(&part.source)?;
        (file.to_lowercase().ends_with(".svg")).then(|| element.to_owned())
    };
    let called = |name: &dyn Fn(&LibraryPart) -> bool| -> Vec<usize> {
        (0..library.parts.len())
            .filter(|&i| name(&library.parts[i]))
            .collect()
    };
    let named = called(&|part| match svg_element(part) {
        Some(element) => element == id && !id.is_empty(),
        None => drawn_name(library, part) == Some(id),
    });
    let found = if named.is_empty() {
        match in_file(library, id)[..] {
            [index] => return Ok(index),
            [] => called(&|part| part.label.as_deref() == Some(id)),
            ref all => bail!(
                "{id:?} holds {} parts, so name one of them: {}",
                all.len(),
                listed(library, all.iter().map(|&i| &library.parts[i]))
            ),
        }
    } else {
        named
    };
    match found[..] {
        [index] => Ok(index),
        [] => bail!("no part is called {id:?}; {}", names(library)),
        _ => bail!(
            "several parts are called {id:?}, so use an id; {}",
            names(library)
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn flags(
    name: &str,
    library: &Library,
    sheets: &[SheetSize],
    margin: f64,
    spacing: f64,
    quantity: &[String],
    rotations: Option<&str>,
    fill: Option<&str>,
) -> Result<Request> {
    let rotations = match rotations {
        None => None,
        Some(word @ ("free" | "none")) => Some(json!(word)),
        Some(list) => Some(json!(
            list.split(',')
                .map(|d| d.trim().parse::<f64>())
                .collect::<Result<Vec<_>, _>>()
                .ok()
                .context("--rotations takes free, none or degrees such as 0,180")?
        )),
    };
    let mut copies: Vec<(&str, u32)> = library.parts.iter().map(|p| (p.id.as_str(), 1)).collect();
    let (named, every): (Vec<_>, Vec<_>) = quantity.iter().partition(|q| q.contains('='));
    let number = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .with_context(|| format!("--quantity takes a number or ID=number, not {text:?}"))
    };
    if every.is_empty() && !named.is_empty() {
        copies.iter_mut().for_each(|c| c.1 = 0);
    }
    for q in every {
        let n = number(q)?;
        copies.iter_mut().for_each(|c| c.1 = n);
    }
    for q in named {
        let (id, n) = q.rsplit_once('=').expect("contains =");
        let n = number(n)?;
        copies[find(library, id)?].1 = n;
    }
    if let Some(id) = fill.filter(|id| !id.is_empty()) {
        let one = find(library, id)?;
        copies = vec![copies[one]];
    }
    copies.retain(|c| c.1 > 0);
    ensure!(!copies.is_empty(), "--quantity leaves no parts to nest");
    if fill.is_some() {
        ensure!(sheets.len() == 1, "--fill takes one --sheet size");
        ensure!(
            copies.len() == 1,
            "--fill takes one part; name it as --fill={}: {}",
            copies[0].0,
            names(library)
        );
        let area = library.parts[find(library, copies[0].0)?].area_mm2;
        let count = sheets[0].count.unwrap_or(1);
        copies[0].1 = more_than_fit(area, sheets[0], margin, spacing, count);
    }
    let parts: Vec<_> = copies
        .iter()
        .map(|(id, n)| {
            let mut part = json!({"id": id, "quantity": n});
            if let Some(rotations) = &rotations {
                part["rotations"] = rotations.clone();
            }
            part
        })
        .collect();
    let sheets: Vec<_> = sheets
        .iter()
        .map(|s| {
            let count = s.count.or(fill.map(|_| 1));
            json!({"width_mm": s.width, "height_mm": s.height, "margins_mm": margin, "count": count})
        })
        .collect();
    Ok(read_request(json!({
        "name": name,
        "parts": parts, "sheets": sheets, "spacing_mm": spacing,
        "mode": if fill.is_some() { "fill_area" } else { "all" },
    }))?)
}

/// One copy more than can fit, so that the sheet sets the count: the browser's
/// **As many as fit** bound (`fillQuantity` in web/src/fill-count.ts).
fn more_than_fit(area: f64, sheet: SheetSize, margin: f64, spacing: f64, count: u32) -> u32 {
    let side = |v: f64| (v - 2.0 * margin).max(0.0) + spacing;
    let grown = (area.sqrt() + std::f64::consts::PI.sqrt() * spacing / 2.0).powi(2);
    let each = (side(sheet.width) * side(sheet.height) / grown * (1.0 + 1e-9)).floor();
    // Saturates at the request's largest quantity for a part without area.
    (f64::from(count) * each + 1.0).min(10_000.0) as u32
}

/// A finished run: its folder, or its library, request and layout one by one.
#[derive(Args)]
pub struct Run {
    /// The folder `nest` wrote.
    #[arg(
        required_unless_present_all = ["library", "request", "layout"],
        conflicts_with_all = ["library", "request", "layout"]
    )]
    run: Option<PathBuf>,
    #[arg(long, requires_all = ["request", "layout"])]
    library: Option<PathBuf>,
    #[arg(long, requires_all = ["library", "layout"])]
    request: Option<PathBuf>,
    #[arg(long, requires_all = ["library", "request"])]
    layout: Option<PathBuf>,
}

impl From<PathBuf> for Run {
    fn from(folder: PathBuf) -> Self {
        Self {
            run: Some(folder),
            library: None,
            request: None,
            layout: None,
        }
    }
}

impl Run {
    pub fn folder(&self) -> Option<&Path> {
        self.run.as_deref()
    }

    pub fn open(&self) -> Result<(Library, Request, Layout)> {
        if let Some(run) = &self.run {
            for name in ["library.json", "request.json", "layout.json"] {
                ensure!(
                    run.join(name).is_file(),
                    "{} has no {name}: name a folder that `nestbolt nest` wrote, or give --library, --request and --layout",
                    run.display()
                );
            }
        }
        let path = |given: &Option<PathBuf>, name: &str| match &self.run {
            Some(run) => Ok(run.join(name)),
            None => given.clone().context("give a run folder"),
        };
        let layout = path(&self.layout, "layout.json")?;
        Ok((
            load_library(&path(&self.library, "library.json")?)?,
            load_request(&path(&self.request, "request.json")?)?,
            serde_json::from_slice(
                &fs::read(&layout).with_context(|| format!("cannot read {}", layout.display()))?,
            )
            .with_context(|| format!("{} is not a layout", layout.display()))?,
        ))
    }
}

pub fn load_library(path: &Path) -> Result<Library> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("input file name")?;
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".lbrn2") || lower.ends_with(".lbrn") {
        let text = nestbolt_core::import::decode_drawing(name, &bytes)?;
        return Library::import(&[(name.into(), text)], &Default::default());
    }
    ensure!(
        !(lower.ends_with(".svg") || lower.ends_with(".dxf")),
        "{name} is a drawing, not a library: nest it directly with `nestbolt nest {name} --sheet 600x400`, or run `nestbolt import` first"
    );
    serde_json::from_slice(&bytes)
        .context("invalid part library JSON; provide a library or LightBurn project")
}

pub fn load_request(path: &Path) -> Result<Request> {
    let bytes =
        fs::read(path).with_context(|| format!("cannot read the request {}", path.display()))?;
    serde_json::from_slice::<Value>(&bytes)
        .and_then(read_request)
        .context("invalid nest request JSON")
}

/// Where a run goes. Files already there are found before the search, not after it.
pub struct OutDir {
    pub path: PathBuf,
    /// A library already in the folder, when it is the one being nested.
    pub has_library: bool,
    created: bool,
}

impl OutDir {
    pub fn new(given: Option<PathBuf>, name: &str, library: Option<&Path>) -> Result<Self> {
        let path = given.unwrap_or_else(|| {
            (1..)
                .map(|n| match n {
                    1 => PathBuf::from(format!("{name}-nested")),
                    n => PathBuf::from(format!("{name}-nested-{n}")),
                })
                .find(|p| !p.exists())
                .expect("an unused name")
        });
        let has_library = library
            .and_then(|l| {
                Some(l.canonicalize().ok()? == path.join("library.json").canonicalize().ok()?)
            })
            .unwrap_or(false);
        for file in [
            "job.json",
            "request.json",
            "layout.json",
            "report.json",
            "library.json",
        ] {
            ensure!(
                !path.join(file).exists() || (has_library && file == "library.json"),
                "{} already holds a {file}, and files are never overwritten: choose another --out-dir",
                path.display()
            );
        }
        let created = !path.exists();
        // Also a sheet file, which `export` can leave without the rest.
        for entry in fs::read_dir(&path).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            ensure!(
                !name.starts_with("sheet-"),
                "{} already holds {name}, and files are never overwritten: choose another --out-dir",
                path.display()
            );
        }
        fs::create_dir_all(&path)
            .with_context(|| format!("cannot create the folder {}", path.display()))?;
        Ok(Self {
            path,
            has_library,
            created,
        })
    }

    /// Leave nothing behind after a search without a result.
    pub fn abandon(&self) {
        if self.created {
            // Removes an empty folder only.
            let _ = fs::remove_dir(&self.path);
        }
    }
}

/// One line on standard error: words in a terminal, JSON for a program.
pub fn note(value: &Value, words: impl FnOnce() -> String) {
    if std::io::stderr().is_terminal() {
        eprintln!("{}", words());
    } else {
        eprintln!("{value}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_sizes_and_lengths() {
        let size = |w, h, count| SheetSize {
            width: w,
            height: h,
            count,
        };
        assert_eq!(sheet("600x400"), Ok(size(600.0, 400.0, None)));
        assert_eq!(sheet("600 × 400 X 3"), Ok(size(600.0, 400.0, Some(3))));
        let inches = sheet("24x12in").unwrap();
        assert!((inches.width - 609.6).abs() < 1e-9 && (inches.height - 304.8).abs() < 1e-9);
        assert_eq!(sheet("24inx12"), Ok(inches));
        assert_eq!(sheet("24inx300mm").unwrap().height, 300.0);
        for bad in [
            "600", "600x", "0x400", "-6x4", "6x4x0", "6x4x1.5", "axb", "1x2x3x4", "infx3",
        ] {
            assert!(sheet(bad).is_err(), "{bad}");
        }
        assert_eq!(length("0.25in"), Ok(6.35));
        assert!(length("5cm").is_err() && length("").is_err() && length("NaN").is_err());
    }

    #[test]
    fn a_pattern_fits_whole_names_in_any_case() {
        for (pattern, name) in [
            ("*.dxf", "plate.dxf"),
            ("*.dxf", "Side Left.DXF"),
            ("*.dxf", ".dxf"),
            ("p*e.*f", "plate.v2.dxf"),
            ("part-?.svg", "part-é.svg"),
            ("part-?.svg", "part-İ.svg"),
            ("ΟΣ*.svg", "ΟΣΑ.svg"),
            ("*", "plate"),
            ("**a*", "aa"),
            ("*ab*c", "aab-abc"),
        ] {
            assert!(fits(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("*.dxf", "plate.dxf.bak"),
            ("*.dxf", "plate.svg"),
            ("part-?.svg", "part-.svg"),
            ("part-?.svg", "part-10.svg"),
            ("a*b*c", "acb"),
            // Tried every way, this would take years.
            (
                "*?*?*?*?*?*?*?*?*?*?*?*.dxf",
                "a drawing with a rather long name, as they are.svg",
            ),
        ] {
            assert!(!fits(pattern, name), "{pattern} {name}");
        }
    }
}
