//! One-step nesting: drawings in, a few flags instead of a request file, and a
//! run folder that later commands need nothing but.
use std::{
    collections::HashMap,
    fs,
    io::{ErrorKind, IsTerminal, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use nestbolt_core::import::OptionNames;
use nestbolt_core::project::{
    DrawingFile, Failure, FailureCode, LengthUnit, Library, LibraryPart, ListOptions, ListRefused,
    PaperOptions, Place, Request, TakenNames, decode_list, is_list, name_files, quantity_in_name,
    read_file, read_request,
};
use nestbolt_validator::job::Layout;
use serde::{Serialize, de::DeserializeOwned};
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
    /// Multiply the size of the drawings, for one that is read at a wrong size: 25.4 for inches
    /// read as mm, 1/25.4 for the reverse. One number for all of them, or FILE=N for one
    /// (repeatable).
    #[arg(long, value_name = "N|FILE=N")]
    scale: Vec<String>,
    /// Close larger gaps up to this many mm (off by default, maximum 1).
    #[arg(long = "close-gaps")]
    close_gaps_mm: Option<f64>,
    /// Comma-separated cut layer names (otherwise prefer cut/outline/profile). For all drawings,
    /// or as FILE=A,B for one (repeatable).
    #[arg(long, value_name = "A,B|FILE=A,B")]
    layers: Vec<String>,
    /// Comma-separated DXF ACI numbers or RGB colours such as #000000.
    #[arg(long, value_delimiter = ',')]
    colors: Option<Vec<String>>,
    /// Stock-outline layers offered separately from parts (defaults to SHEET).
    /// Supply the flag without values to disable stock-outline discovery.
    #[arg(long, value_delimiter = ',', num_args = 0..)]
    sheet_layers: Option<Vec<String>>,
    /// Comma-separated layers of lines and text to engrave, or colours such as '#0000ff',
    /// `text` for all text or `open` for open lines: never cut, moved with their part, and
    /// on a layer of their own in the DXF exports.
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
    /// Comma-separated ids of parts that are solid pieces, though a line inside their edge makes
    /// rings of them: an outline drawn or traced twice counts once, and a line to stitch or fold
    /// is engraved, not cut. The import says which parts look like that.
    #[arg(long, value_name = "ID", value_delimiter = ',')]
    solid: Option<Vec<String>>,
    /// The sheet of a workbook that holds the parts list [default: the one that looks most
    /// like it].
    #[arg(long, value_name = "NAME")]
    list_sheet: Option<String>,
    /// Millimetres per unit of the sizes in a parts list that name none, such as 25.4 for
    /// inches [default: 1].
    #[arg(long)]
    list_unit_mm: Option<f64>,
    /// Take only the rows of this material from a parts list with several, by some of its
    /// words: 'birch', or '18 mm' for a thickness.
    #[arg(long)]
    material: Option<String>,
    /// Make everything on the parts list this many times.
    #[arg(long, value_name = "N")]
    sets: Option<u32>,
    /// Leave out rows of a parts list that cannot be used, and name them, instead of stopping.
    #[arg(long)]
    skip_rows: bool,
}

impl ImportArgs {
    fn is_empty(&self) -> bool {
        self.tolerance.is_none()
            && self.svg_user_unit_mm.is_none()
            && self.dxf_unit_mm.is_none()
            && self.scale.is_empty()
            && self.close_gaps_mm.is_none()
            && self.layers.is_empty()
            && self.colors.is_none()
            && self.sheet_layers.is_none()
            && self.engrave_layers.is_none()
            && !self.live_text
            && self.mirrored_copies.is_none()
            && self.solid.is_none()
            && !self.reads_list()
    }

    /// Whether any option for a parts list was given.
    fn reads_list(&self) -> bool {
        self.list_sheet.is_some()
            || self.list_unit_mm.is_some()
            || self.material.is_some()
            || self.sets.is_some()
            || self.skip_rows
    }

    pub fn import(self, inputs: &[PathBuf]) -> Result<Library> {
        let reads_list = self.reads_list();
        let mut options = nestbolt_core::import::Options {
            close_gaps_mm: self.close_gaps_mm,
            colors: self.colors,
            sheet_layers: self.sheet_layers,
            engrave_layers: self.engrave_layers,
            live_text: self.live_text,
            mirrored_copies: self.mirrored_copies,
            solid_parts: self.solid,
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
        let (lists, drawings): (Vec<_>, Vec<_>) = (inputs.iter())
            .partition(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_list));
        ensure!(
            lists.len() < 2,
            "give one parts list at a time: {} and {} are two",
            lists[0].display(),
            lists[1].display()
        );
        let list = lists.first();
        ensure!(
            list.is_some() || !reads_list,
            "--list-sheet, --list-unit-mm, --material, --sets and --skip-rows are for a parts list: add its .csv or .xlsx file"
        );
        let mut seen = HashMap::new();
        for path in &drawings {
            file_name(path)?;
            // One that is not there is reported when it is read.
            let place = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            if let Some(first) = seen.insert(place, path) {
                let also = match first == path {
                    true => String::new(),
                    false => format!(", also as {}", first.display()),
                };
                let message = format!(
                    "{} is given twice{also}: give each drawing once, and use --quantity for more copies of its parts",
                    path.display()
                );
                return Err(Failure::file(FailureCode::Refused, path.display(), message).into());
            }
        }
        let called = name_files(&drawings, &TakenNames::default());
        let names: Vec<_> = called.iter().map(|c| c.name.as_str()).collect();
        let own = std::iter::zip(
            scales(&self.scale, &drawings, &names)?,
            layers(&self.layers, &drawings, &names)?,
        );
        let files = (drawings.iter().zip(&called).zip(own))
            .map(|((path, called), (scale, layers))| {
                let text = nestbolt_core::import::decode_drawing(&called.name, &read(path)?)
                    .with_context(|| path.display().to_string())
                    .map_err(|error| refused(path, &error, ""))?;
                Ok(DrawingFile {
                    name: called.name.clone(),
                    text,
                    stem: Some(called.stem.clone()),
                    given_name: called.given_name.clone(),
                    scale,
                    layers,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut library = Library::import_files(&files, &options).map_err(|error| {
            let mut failure = Failure::of_import(error, &files);
            // As it was given: a script knows its files by their paths.
            let at = |name: &String| files.iter().position(|file| file.name == *name);
            if let Some(at) = failure.file.as_ref().and_then(at) {
                failure.file = Some(drawings[at].display().to_string());
            }
            // The message names the browser's settings; here they are options.
            failure.message = nestbolt_core::import::with_option_names(&failure.message, &OPTIONS);
            let gap = (failure.message.split("enable Close gaps up to "))
                .skip(1)
                .filter_map(|rest| rest.split(' ').next()?.parse().ok())
                .fold(0.0, f64::max);
            if gap > 0.0 {
                failure.message += &format!("\nTo close them, add --close-gaps {gap}");
            }
            if files.len() > 1 && failure.message.contains(": unknown layer ") {
                failure.message += "\nFor layers of one drawing, name it: --layers FILE=A,B";
            }
            failure
        })?;
        if let Some(path) = list {
            let name = file_name(path)?;
            let bytes = read(path)?;
            let options = ListOptions {
                unit_mm: self.list_unit_mm.unwrap_or(1.0),
                material: self.material,
                sets: self.sets.unwrap_or(1),
            };
            let text = decode_list(&bytes, self.list_sheet.as_deref())
                .with_context(|| format!("cannot read {name}"))
                .map_err(|error| refused(path, &error, ""))?;
            library
                .set_list(name, &text, &options, self.skip_rows)
                .map_err(|error| {
                    let next = match error.downcast_ref() {
                        Some(ListRefused::Rows(_)) => {
                            "\nTo nest the others without them, add --skip-rows"
                        }
                        Some(ListRefused::Materials(_)) => {
                            "\nNest one material at a time, chosen with --material"
                        }
                        _ => "",
                    };
                    refused(path, &error, next)
                })?;
        }
        Ok(library)
    }
}

/// A file as it was given.
fn read(path: &Path) -> Result<Vec<u8>> {
    read_file(path, path.display())
}

/// What `path` holds cannot be used: why, and what to do `next`.
fn refused(path: &Path, error: &anyhow::Error, next: &str) -> Failure {
    let message = format!("{error:#}{next}");
    Failure::file(FailureCode::FileRefused, path.display(), message)
}

/// The name of a file to nest. A folder in its place is a common mistake.
fn file_name(path: &Path) -> Result<&str> {
    let shown = path.display();
    let name = path.file_name().and_then(|n| n.to_str());
    let message = match name {
        _ if path.is_dir() => format!("{shown} is a folder: give the drawings in it instead"),
        Some(name) => return Ok(name),
        None => format!("cannot read the name of {shown}: rename the file"),
    };
    Err(Failure::file(FailureCode::CannotRead, shown, message).into())
}

/// Whether a file is a drawing to import, by its ending.
fn is_drawing(file: &str) -> bool {
    let ending = file.rsplit_once('.').map_or("", |(_, ending)| ending);
    ["svg", "dxf"]
        .iter()
        .any(|e| ending.eq_ignore_ascii_case(e))
}

/// The JSON file `path`; `wrong` is said of one that holds something else.
pub fn load_json<T: DeserializeOwned>(path: &Path, wrong: &str) -> Result<T> {
    serde_json::from_slice(&read(path)?)
        .with_context(|| Failure::file(FailureCode::FileRefused, path.display(), wrong))
}

/// Where the files of `folder` are, for a program.
pub fn paths(folder: &Path, names: &[String]) -> Vec<String> {
    let path = |name| folder.join(name).display().to_string();
    names.iter().map(path).collect()
}

/// A factor such as 25.4 or 1/25.4.
fn factor(text: &str) -> Result<f64> {
    let number = |text: &str| text.trim().parse::<f64>().ok();
    let value = match text.split_once('/') {
        Some((a, b)) => number(a).zip(number(b)).map(|(a, b)| a / b),
        None => number(text),
    };
    value
        .filter(|v| v.is_finite() && *v > 0.0)
        .with_context(|| {
            format!("--scale takes a number such as 25.4 or 1/25.4, or FILE=25.4, not {text:?}")
        })
}

/// The drawings that `file` can mean: by its path as typed or as messages show it,
/// or by the name alone.
fn meant(file: &str, paths: &[&PathBuf], names: &[&str]) -> Vec<usize> {
    let of = |is: &dyn Fn(usize) -> bool| (0..paths.len()).filter(|&i| is(i)).collect::<Vec<_>>();
    let exact = of(&|i| names[i] == file || paths[i].as_path() == Path::new(file));
    if !exact.is_empty() {
        return exact;
    }
    of(&|i| paths[i].file_name().and_then(|n| n.to_str()) == Some(file))
}

/// The one drawing that `option` names as `file`.
fn one(option: &str, file: &str, paths: &[&PathBuf], names: &[&str]) -> Result<usize> {
    let meant = meant(file, paths, names);
    match meant[..] {
        [i] => Ok(i),
        [] => bail!(
            "{option} names {file:?}, which is none of the drawings: {}",
            names.join(", ")
        ),
        _ => bail!(
            "{option} names {file:?}, and {} drawings are called that; write which one: {}",
            meant.len(),
            (meant.iter().map(|&i| names[i]).collect::<Vec<_>>()).join(", ")
        ),
    }
}

/// What `--layers` gives each drawing: a list of its own, or the one for all.
fn layers(
    given: &[String],
    paths: &[&PathBuf],
    names: &[&str],
) -> Result<Vec<Option<Vec<String>>>> {
    let mut own = vec![None::<Vec<String>>; paths.len()];
    let mut every = None::<Vec<String>>;
    for value in given {
        // A layer may have the sign in its name, and so may a drawing.
        let splits = || (value.match_indices('=')).map(|(i, _)| (&value[..i], &value[i + 1..]));
        let of_drawing = splits().find(|(file, _)| !meant(file, paths, names).is_empty());
        let of_other = || splits().find(|(file, _)| is_drawing(file));
        let (list, layers) = match of_drawing.or_else(of_other) {
            Some((file, layers)) => (&mut own[one("--layers", file, paths, names)?], layers),
            None => (&mut every, value.as_str()),
        };
        (list.get_or_insert_default()).extend(layers.split(',').map(str::to_owned));
    }
    Ok((own.into_iter())
        .map(|own| own.or_else(|| every.clone()))
        .collect())
}

/// What `--scale` gives each drawing: a number of its own, or the one for all.
fn scales(given: &[String], paths: &[&PathBuf], names: &[&str]) -> Result<Vec<Option<f64>>> {
    let mut own = vec![None; paths.len()];
    let mut every = None;
    for value in given {
        let Some((file, number)) = value.rsplit_once('=') else {
            ensure!(
                every.replace(factor(value)?).is_none(),
                "--scale has two values for every drawing; name one as --scale FILE={value}"
            );
            continue;
        };
        let number = factor(number)?;
        let own = &mut own[one("--scale", file, paths, names)?];
        ensure!(own.replace(number).is_none(), "--scale names {file} twice");
    }
    Ok(own.into_iter().map(|own| own.or(every)).collect())
}

/// What to nest: drawings or a library, with flags or a request.
#[derive(Args)]
pub struct Source {
    /// SVG, DXF or LightBurn drawings to nest, and a parts list if there is one: a CSV file or
    /// an Excel workbook with a row for each part's name and quantity, or for a rectangle's
    /// name, length, width and quantity.
    #[arg(required_unless_present = "library", conflicts_with = "library")]
    drawings: Vec<PathBuf>,
    /// A library from `import`, or a LightBurn project, in place of drawings.
    #[arg(long)]
    library: Option<PathBuf>,
    /// Sheet size in mm, as 600x400, 24x12in, or 600x400x3 for three sheets
    /// (otherwise as many as needed). 1500xroll is a roll that is 1500 mm wide
    /// and as long as needed. Repeat it for several sizes.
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
    /// Copies of every part, or of one as parts-1=4, by its name in the drawing as
    /// frame=4, or by its file as parts=4 for all of its parts (repeatable). Naming parts
    /// nests only those, unless a number for every part is given too, or a parts list, whose
    /// numbers they change. `names` takes the numbers in file names such as
    /// frame_x4.dxf [default: 1].
    #[arg(long, value_name = "N|ID=N|names", conflicts_with = "request")]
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

/// What tells the pieces apart after cutting, for `nest` and `export`.
#[derive(Args)]
pub struct Papers {
    /// Write each part's number or name on its pieces in single lines, on layer LABEL of the
    /// SVG and DXF files, to engrave or draw: `number` is the one on the job sheet, `none`
    /// leaves out labels that the request asks for.
    #[arg(long, value_parser = ["number", "name", "none"])]
    labels: Option<String>,
    /// Height of the labels [default: 5]. One shrinks to fit its part, down to 2 mm; a part
    /// without room for that gets none and is named.
    #[arg(long, value_parser = length)]
    label_height: Option<f64>,
    /// Unit of the sizes on the job sheet [default: mm, or in when `nest` has a --sheet in inches].
    #[arg(long, value_name = "UNIT", value_parser = ["mm", "in"])]
    job_sheet_unit: Option<String>,
    /// Write parts.csv for a spreadsheet of a country where 1.5 is written 1,5: with decimal
    /// commas, and semicolons between the columns.
    #[arg(long)]
    decimal_comma: bool,
}

impl Papers {
    /// Put the labels into the request, which the run folder keeps.
    pub fn label(&self, request: &mut Request) -> Result<()> {
        request.set_labels(self.labels.as_deref(), self.label_height)
    }

    /// `inches`: whether the sheets were given in inches.
    pub fn options(&self, inches: bool) -> PaperOptions {
        let inches = self.job_sheet_unit.as_deref().map_or(inches, |u| u == "in");
        PaperOptions {
            unit: if inches {
                LengthUnit::In
            } else {
                LengthUnit::Mm
            },
            decimal_comma: self.decimal_comma,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetSize {
    width: f64,
    height: f64,
    count: Option<u32>,
    /// Whether it was given in inches.
    inches: bool,
    /// As long as needed; the height is 0.
    roll: bool,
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

pub fn sheet(text: &str) -> Result<SheetSize, String> {
    let wrong = || {
        format!(
            "{text:?} is not a sheet size such as 600x400, 24x12in or 600x400x3, or 1500xroll for a roll"
        )
    };
    let lower = text.trim().to_ascii_lowercase().replace('×', "x");
    let fields: Vec<_> = lower.split('x').map(str::trim).collect();
    let (width, height, count) = match fields[..] {
        // A roll is as long as needed, on whichever side of the x it is named.
        ["roll", across] | [across, "roll"] => {
            let width = length(across).ok().filter(|w| *w > 0.0).ok_or_else(wrong)?;
            return Ok(SheetSize {
                width,
                height: 0.0,
                count: None,
                inches: lower.contains("in"),
                roll: true,
            });
        }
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
        inches: lower.contains("in"),
        roll: false,
    };
    (size.width > 0.0 && size.height > 0.0 && count != Some(0))
        .then_some(size)
        .ok_or_else(wrong)
}

impl Source {
    pub fn library(&self) -> Option<&Path> {
        self.library.as_deref()
    }

    /// Whether `--fill` was given.
    pub fn fills(&self) -> bool {
        self.fill.is_some()
    }

    /// Whether the sheets were given in inches.
    pub fn inches(&self) -> bool {
        self.sheets.iter().any(|s| s.inches)
    }

    /// The library, its JSON for the run folder, the request, and the folder's name.
    pub fn open(self) -> Result<(Library, String, Request, String)> {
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
            Some(path) => {
                let request = load_request(path)?;
                ensure!(
                    request.parts.is_empty() || library.listed.is_empty() || from_library,
                    "{} names its parts, and so does the parts list: leave out one of them",
                    path.display()
                );
                request
            }
            None => flags(
                &title(&self.drawings).unwrap_or_else(|| name.clone()),
                &library,
                &self.sheets,
                self.margin.unwrap_or(5.0),
                self.spacing.unwrap_or(1.0),
                &self.quantity,
                self.rotations.as_deref(),
                self.fill.as_deref(),
            )?,
        };
        if !from_library && !library.warnings.is_empty() {
            note(
                &json!({"stage": "import", "warnings": import_messages(&library)}),
                || import_messages(&library).join("\n"),
            );
        }
        Ok((library, text, request, name))
    }
}

/// What a person calls a job of several files: after its parts list, or its first
/// drawing and how many more there are.
fn title(files: &[PathBuf]) -> Option<String> {
    let stem = |file: &PathBuf| Some(file.file_stem()?.to_string_lossy().into_owned());
    let list = |file: &&PathBuf| file_name(file).is_ok_and(is_list);
    match files {
        [first, _, ..] => match files.iter().find(list) {
            Some(list) => stem(list),
            None => Some(format!("{} and {} more", stem(first)?, files.len() - 1)),
        },
        _ => None,
    }
}

/// The options that messages of an import speak of.
pub const OPTIONS: OptionNames = OptionNames {
    svg_unit: "--svg-user-unit-mm",
    dxf_unit: "--dxf-unit-mm",
    layers: "--layers",
    solid: "--solid ID",
};

/// The import messages, naming the options that settle them.
pub fn import_messages(library: &Library) -> Vec<String> {
    (library.warnings.iter())
        .map(|w| nestbolt_core::import::with_option_names(w, &OPTIONS))
        .collect()
}

/// A part's name in its drawing, when that differs from its id.
fn drawn_name(part: &LibraryPart) -> Option<&str> {
    let element = part.source.rsplit_once('#').map(|(_, name)| name);
    let name = part.name.as_deref().or(element)?;
    (!name.is_empty() && name != part.id).then_some(name)
}

/// The parts a message can list, with their names in the drawing.
fn names(library: &Library) -> String {
    let shown = library.parts.iter().take(20).map(|p| match drawn_name(p) {
        Some(name) => format!("{} ({name})", p.id),
        None => p.id.clone(),
    });
    let mut text = format!("the parts are {}", shown.collect::<Vec<_>>().join(", "));
    if library.parts.len() > 20 {
        text += &format!(" and {} more", library.parts.len() - 20);
    }
    text
}

/// A part by its id, or by a name that only one part has in the drawings.
fn find(library: &Library, id: &str) -> Result<usize> {
    if let Some(index) = library.parts.iter().position(|p| p.id == id) {
        return Ok(index);
    }
    let named: Vec<_> = (0..library.parts.len())
        .filter(|&i| drawn_name(&library.parts[i]) == Some(id))
        .collect();
    let message = match named[..] {
        [index] => return Ok(index),
        [] => match library.unclear(id) {
            Some(why) => why,
            None => format!("no part is called {id:?}; {}", names(library)),
        },
        _ => format!(
            "several parts are called {id:?}, so use an id; {}",
            names(library)
        ),
    };
    Err(Failure::part(FailureCode::Refused, id, message).into())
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
    // The parts and their numbers; those of a list keep its order and grain.
    let upright = sheets.first().is_some_and(|s| s.roll || s.height > s.width);
    let listed = &library.listed;
    let mut copies: Vec<(&str, u32)> = listed.iter().map(|p| (p.id.as_str(), p.quantity)).collect();
    let unlisted = library.parts.iter().map(|p| p.id.as_str());
    let unlisted = unlisted.filter(|id| !listed.iter().any(|l| l.id == *id));
    copies.extend(unlisted.map(|id| (id, u32::from(listed.is_empty()))));
    let (named, every): (Vec<_>, Vec<_>) = quantity.iter().partition(|q| q.contains('='));
    let number = |text: &str| {
        text.trim()
            .parse::<u32>()
            .ok()
            .with_context(|| format!("--quantity takes a number, ID=number or names, not {text:?}"))
    };
    ensure!(
        every.len() < 2,
        "--quantity has two values for every part: {} and {}",
        every[0],
        every[1]
    );
    if every.is_empty() && !named.is_empty() && listed.is_empty() {
        copies.iter_mut().for_each(|c| c.1 = 0);
    }
    if let Some(every) = every.first() {
        ensure!(
            listed.is_empty(),
            "the parts list says how many of each part; to change one, use --quantity ID={every}"
        );
        let file = |id: &str| {
            let part = library.parts.iter().find(|p| p.id == id);
            part.map_or("", |p| library.file_of(p))
        };
        let same = match every.as_str() {
            "names" => None,
            text => Some(number(text)?),
        };
        for c in &mut copies {
            c.1 = same.or(quantity_in_name(file(c.0))).unwrap_or(1);
        }
    }
    let mut set = std::collections::HashSet::new();
    for q in named {
        let (name, n) = q.rsplit_once('=').expect("contains =");
        let n = number(n)?;
        let mut parts: Vec<_> = library.named(name).iter().map(|p| p.id.as_str()).collect();
        if parts.is_empty() || library.parts.iter().any(|p| p.id == name) {
            parts = vec![library.parts[find(library, name)?].id.as_str()];
        }
        for id in parts {
            // Two orders for one part would leave the first out unnoticed.
            ensure!(
                set.insert(id),
                "--quantity names {id} twice; give the number of all its copies once"
            );
            copies.iter_mut().find(|c| c.0 == id).expect("a part").1 = n;
        }
    }
    if let Some(id) = fill.filter(|id| !id.is_empty()) {
        copies = vec![(library.parts[find(library, id)?].id.as_str(), 1)];
    }
    copies.retain(|c| c.1 > 0);
    ensure!(!copies.is_empty(), "--quantity leaves no parts to nest");
    if fill.is_some() {
        ensure!(sheets.len() == 1, "--fill takes one --sheet size");
        ensure!(
            !sheets[0].roll,
            "--fill needs a sheet with an end, such as --sheet 1500x3000: a roll is as long as needed"
        );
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
            // The grain in a list is stricter than what holds for every part.
            if let Some(grained) = listed.iter().find(|p| p.id == *id && p.grain.is_some()) {
                part["rotations"] = json!(grained.wanted(upright).rotations);
            } else if let Some(rotations) = &rotations {
                part["rotations"] = rotations.clone();
            }
            part
        })
        .collect();
    let sheets: Vec<_> = sheets
        .iter()
        .map(|s| {
            let count = s.count.or(fill.map(|_| 1));
            json!({"width_mm": s.width, "height_mm": s.height, "margins_mm": margin, "count": count, "roll": s.roll})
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
    pub run: Option<PathBuf>,
    #[arg(long, requires_all = ["request", "layout"])]
    pub library: Option<PathBuf>,
    #[arg(long, requires_all = ["library", "layout"])]
    pub request: Option<PathBuf>,
    #[arg(long, requires_all = ["library", "request"])]
    pub layout: Option<PathBuf>,
}

impl Run {
    pub fn folder(&self) -> Option<&Path> {
        self.run.as_deref()
    }

    pub fn open(&self) -> Result<(Library, Request, Layout)> {
        if let Some(run) = &self.run {
            for name in ["library.json", "request.json", "layout.json"] {
                if !run.join(name).is_file() {
                    let shown = run.display();
                    let message = format!(
                        "{shown} has no {name}: name a folder that `nestbolt nest` wrote, or give --library, --request and --layout"
                    );
                    return Err(Failure::file(FailureCode::CannotRead, shown, message).into());
                }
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
            load_json(&layout, &format!("{} is not a layout", layout.display()))?,
        ))
    }
}

fn load_library(path: &Path) -> Result<Library> {
    let name = file_name(path)?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".lbrn2") || lower.ends_with(".lbrn") {
        return nestbolt_core::import::decode_drawing(name, &read(path)?)
            .with_context(|| path.display().to_string())
            .and_then(|text| Library::import(&[(name.into(), text)], &Default::default()))
            .map_err(|error| refused(path, &error, "").into());
    }
    if is_drawing(name) {
        let message = format!(
            "{name} is a drawing, not a library: nest it directly with `nestbolt nest {name} --sheet 600x400`, or run `nestbolt import` first"
        );
        return Err(Failure::file(FailureCode::FileRefused, path.display(), message).into());
    }
    load_json(
        path,
        "invalid part library JSON; provide a library or LightBurn project",
    )
}

fn load_request(path: &Path) -> Result<Request> {
    let bytes = read_file(path, format!("the request {}", path.display())).map_err(|error| {
        let mut failure = Failure::of(&error);
        failure.file = Some(path.display().to_string());
        failure
    })?;
    serde_json::from_slice::<Value>(&bytes)
        .and_then(read_request)
        .with_context(|| {
            let wrong = "invalid nest request JSON";
            Failure::file(FailureCode::FileRefused, path.display(), wrong)
        })
}

/// Where a run goes. Files already there are found before the search, not after it.
pub struct OutDir {
    pub place: Place,
    /// A library already in the folder, when it is the one being nested.
    pub has_library: bool,
}

impl OutDir {
    pub fn new(given: Option<PathBuf>, name: &str, library: Option<&Path>) -> Result<Self> {
        let place = match given {
            Some(folder) => Place::at(folder),
            None => Place::new_at(format!("{name}-nested").into()),
        };
        let path = place.folder();
        let has_library = library
            .and_then(|l| {
                Some(l.canonicalize().ok()? == path.join("library.json").canonicalize().ok()?)
            })
            .unwrap_or(false);
        let taken = |file: &str, what: &str| {
            let message = format!(
                "{} already holds {what}, and files are never overwritten: choose another --out-dir",
                path.display()
            );
            Failure::file(
                FailureCode::AlreadyExists,
                path.join(file).display(),
                message,
            )
        };
        for file in [
            "job.json",
            "request.json",
            "layout.json",
            "report.json",
            "library.json",
            "job-sheet.html",
            "parts.csv",
        ] {
            if path.join(file).exists() && !(has_library && file == "library.json") {
                return Err(taken(file, &format!("a {file}")).into());
            }
        }
        // Also a sheet file, which `export` can leave without the rest.
        for entry in fs::read_dir(&path).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("sheet-") {
                return Err(taken(&name, &name).into());
            }
        }
        // Whether anything can be written there is better known now than after the search.
        place.draft()?;
        Ok(Self { place, has_library })
    }
}

/// Print the answer of a command. A reader that has gone is no failure of the work: Ctrl+C
/// ends every program of a pipe but this one.
pub fn print(answer: &str) -> Result<()> {
    let mut out = std::io::stdout();
    match out.write_all(answer.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => {
            Err(error).context("cannot write to standard output")
        }
        _ => Ok(()),
    }
}

/// The same with an answer in JSON.
pub fn print_json(answer: &impl Serialize) -> Result<()> {
    print(&(serde_json::to_string_pretty(answer)? + "\n"))
}

/// One line on standard error: words in a terminal, JSON for a program.
pub fn note(value: &Value, words: impl FnOnce() -> String) {
    say(&match std::io::stderr().is_terminal() {
        true => words(),
        false => value.to_string(),
    });
}

/// Words on standard error. Nobody may be there any more, which must not end the work.
pub fn say(words: &str) {
    let _ = writeln!(std::io::stderr(), "{words}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_of_several_files_is_not_called_after_one_of_them() {
        let of = |files: &[&str]| title(&files.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(of(&["a/lid.svg"]), None);
        assert_eq!(of(&["a/lid.svg", "b/tray.dxf"]).unwrap(), "lid and 1 more");
        assert_eq!(of(&["lid.svg", "order 12.csv"]).unwrap(), "order 12");
    }

    #[test]
    fn sheet_sizes_and_lengths() {
        let size = |w, h, count| SheetSize {
            width: w,
            height: h,
            count,
            inches: false,
            roll: false,
        };
        assert_eq!(sheet("600x400"), Ok(size(600.0, 400.0, None)));
        assert_eq!(sheet("600 × 400 X 3"), Ok(size(600.0, 400.0, Some(3))));
        let inches = sheet("24x12in").unwrap();
        assert!((inches.width - 609.6).abs() < 1e-9 && (inches.height - 304.8).abs() < 1e-9);
        assert_eq!(sheet("24inx12"), Ok(inches));
        assert!(inches.inches);
        assert_eq!(sheet("24inx300mm").unwrap().height, 300.0);
        let roll = SheetSize {
            roll: true,
            ..size(1500.0, 0.0, None)
        };
        for text in ["1500xroll", "roll x 1500", "1500mm × Roll"] {
            assert_eq!(sheet(text), Ok(roll), "{text}");
        }
        assert_eq!(sheet("60inxroll").unwrap().width, 1524.0);
        for bad in [
            "600",
            "600x",
            "0x400",
            "-6x4",
            "6x4x0",
            "6x4x1.5",
            "axb",
            "1x2x3x4",
            "infx3",
            "roll",
            "rollxroll",
            "0xroll",
            "1500xrollx2",
        ] {
            assert!(sheet(bad).is_err(), "{bad}");
        }
        assert_eq!(length("0.25in"), Ok(6.35));
        assert!(length("5cm").is_err() && length("").is_err() && length("NaN").is_err());
    }
}
