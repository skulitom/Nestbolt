//! Nestbolt's stdio MCP server: seven tools over the shared native core.
//!
//! Every path is confined to the workspace (the server's working directory, or
//! `NESTBOLT_WORKSPACE`). Heavy geometry lives in files; replies stay small.
//! Outputs are written to new files only, never over existing ones, and a folder
//! of them is complete or not there. `nest` uses the repeatable work budget: the
//! same library, request, budget and seed give the same layout, and every result
//! passes the independent checker. Each run folder also holds `run.json`, its
//! library path and request, so the tools that work on a finished layout need only
//! its path. A nest works beside the connection, which answers other requests
//! meanwhile, and ends when its request is cancelled or the client leaves.
mod ask;
mod picture;

use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Poll, ready},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use ask::{Ask, SameAsk};
use nestbolt_core::{
    control::Stop,
    import::{OptionNames, with_option_names},
    project::{
        Draft, DrawingFile, Failed, Failure, FailureCode, LengthUnit, Library, ListOptions,
        ListRefused, ListText, Missing, MissingReason, NotAllPlaced, PaperOptions, Place, Request,
        TakenNames, decode_list, discard_drafts, is_list, name_files, outcome, papers_note,
        read_file, read_request, write_new,
    },
};
use nestbolt_validator::job::Layout;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ProgressNotificationParam,
        ServerCapabilities, ServerConfig,
    },
    schemars::{self, JsonSchema},
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, ReadBuf, Stdin},
    sync::watch,
};

/// Every tool's schema goes into the model's context, so it says nothing twice:
/// an optional parameter is one that is not required, and need not say that it may
/// be null too, nor how many bits its number has. What a parameter's description
/// says of its type and choices, their own need not repeat.
fn compact(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            map.remove("$schema");
            // A keyword here, but the name of a parameter under `properties`.
            for noise in ["format", "title"] {
                if map.get(noise).is_some_and(Value::is_string) {
                    map.remove(noise);
                }
            }
            // Left out is what these defaults mean.
            if matches!(map.get("default"), Some(Value::Null | Value::Object(_))) {
                map.remove("default");
            }
            if let Some(Value::Array(types)) = map.get_mut("type") {
                types.retain(|t| t != "null");
                if let [one] = &types[..] {
                    map["type"] = one.clone();
                }
            }
            if let Some(Value::Array(kinds)) = map.get_mut("anyOf") {
                kinds.retain(|k| *k != json!({"type": "null"}));
                if let [Value::Object(one)] = &kinds[..] {
                    let one = one.clone();
                    map.remove("anyOf");
                    map.extend(one);
                }
            }
            if let Some(Value::Array(choices)) = map.get("oneOf")
                && let Some(names) = (choices.iter().map(|c| c.get("const").cloned())).collect()
            {
                map.remove("oneOf");
                map.insert("enum".into(), Value::Array(names));
            }
            if let Some(Value::Object(types)) = map.get_mut("$defs") {
                for kind in types.values_mut().filter_map(Value::as_object_mut) {
                    kind.remove("description");
                }
            }
            map.values_mut().for_each(compact);
        }
        Value::Array(items) => items.iter_mut().for_each(compact),
        _ => {}
    }
}

/// The tools with their schemas made short.
fn tools() -> ToolRouter<Nestbolt> {
    let mut router = Nestbolt::tool_router();
    for route in router.map.values_mut() {
        let mut schema = Value::Object((*route.attr.input_schema).clone());
        compact(&mut schema);
        if let Value::Object(schema) = schema {
            route.attr.input_schema = Arc::new(schema);
        }
    }
    router
}

/// The parameters that messages of an import speak of.
const OPTIONS: OptionNames = OptionNames {
    svg_unit: "svg_user_unit_mm",
    dxf_unit: "dxf_unit_mm",
    layers: "layers",
    solid: "solid_parts",
};

/// Largest list returned inline; longer lists are summarised.
const LIST_LIMIT: usize = 200;

#[derive(Clone)]
struct Nestbolt {
    root: PathBuf,
    tool_router: ToolRouter<Self>,
    /// Turns true when the client is gone.
    left: Arc<watch::Sender<bool>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ImportParams {
    /// SVG/DXF files or one LightBurn project, inside the workspace, and a parts list (.csv, .txt, .xlsx) if
    /// there is one: name and quantity for drawn parts (id, name in the drawing, or file for all its parts);
    /// name, length, width and quantity for rectangles.
    #[serde(default)]
    paths: Vec<String>,
    /// The list's rows in place of a file: "name,length,width,quantity", then "Shelf,600,300,6". Lengths are mm
    /// unless they say "24in".
    list_text: Option<String>,
    /// The sheet of a workbook to read (default: the one most like a parts list).
    list_sheet: Option<String>,
    /// Of a list with several materials, take the one with these words ("18 mm birch"). Each needs its own nest.
    material: Option<String>,
    /// Make the whole list this many times.
    sets: Option<u32>,
    /// Millimetres per unit of the list's sizes that name none (default 1).
    list_unit_mm: Option<f64>,
    /// Leave out the list's rows that cannot be used, and tell the user which (default false: refuse the list).
    skip_rows: Option<bool>,
    /// Where to write the part library JSON; a new file under `nestbolt/` by default.
    library_path: Option<String>,
    /// Maximum distance between exact curves and nesting polygons, in mm (default 0.005).
    tolerance_mm: Option<f64>,
    /// Millimetres per SVG user unit when a document has no real size, only pixels or none (default 25.4/96;
    /// Adobe Illustrator counts 25.4/72 = 0.352778, drawings by hand often 1). A message then gives the sizes:
    /// check which is right, with the user if nothing in the job says so.
    svg_user_unit_mm: Option<f64>,
    /// Millimetres per DXF unit when `$INSUNITS` is missing (default 1).
    dxf_unit_mm: Option<f64>,
    /// Factor on the size of every drawing in the call: 25.4 for inches read as mm.
    scale: Option<f64>,
    /// Close gaps up to this many mm (off by default, maximum 1).
    close_gaps_mm: Option<f64>,
    /// Cut layer names; omit to prefer cut/outline/profile, then all closed contours.
    layers: Option<Vec<String>>,
    /// DXF ACI numbers as strings (e.g. "7") or RGB colours (e.g. "#000000").
    colors: Option<Vec<String>>,
    /// Stock-outline layers offered separately from parts (defaults to SHEET).
    sheet_layers: Option<Vec<String>>,
    /// What to engrave, pocket or drill instead of cut out: layer names, or colours such as "#0000ff" for an SVG
    /// without layers, "text" for all text, or "open" for open lines lying on a part, even in the colour of
    /// the cuts. Its lines and text move with their part and get a layer and colour of
    /// their own in DXF exports. Anything on a part that isn't named here is missing from the DXF.
    engrave_layers: Option<Vec<String>>,
    /// Keep engraved text as text (an SVG's then stays out of DXF files) for the laser software's own font (default
    /// false: drawn as single lines).
    live_text: Option<bool>,
    /// Part ids to add a mirror image of, such as ["side-1"] when only the left side is drawn: adds
    /// "side-1-mirrored". Import once first to see the ids.
    mirrored_copies: Option<Vec<String>>,
    /// Ids of parts that a message calls rings, but that are solid: an outline drawn twice then counts once,
    /// and a line to stitch or fold is engraved.
    solid_parts: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NestParams {
    /// A library written by `import_parts`.
    library_path: String,
    request: Ask,
    /// Search budget in seconds, 1 to 300 (default 10).
    time_budget_s: Option<f64>,
    /// Real-time limit in seconds, from time_budget_s to 600, so a slower computer can
    /// finish the same repeatable work.
    time_limit_s: Option<f64>,
    /// Random seed (default 0). The same inputs, budget, seed and threads repeat exactly.
    seed: Option<u64>,
    /// Searches run at the same time, each with its own seed; the best layout is kept
    /// (default: half of the computer's threads, at most 4; 1 gives the same layout on
    /// computers with fewer).
    threads: Option<u32>,
    /// New output directory; by default `nestbolt/runs/` and the request's name, or the time without one.
    out_dir: Option<String>,
    /// An earlier run's layout.json: its placements stay where they are and the
    /// request's other copies are nested around them, on the same sheets too. Quantities include the kept copies.
    keep_layout_path: Option<String>,
    /// Sheets of keep_layout_path that are already cut or must stay exactly as they are, such as ["sheet-0"]. Only these
    /// stay as they are: nothing is added to them, they get no new cut files (their earlier files stay good), and the
    /// copies on the other sheets are nested again.
    cut_sheets: Option<Vec<String>>,
    /// Draw the sheet's edge on a SHEET layer of the cut files, not to be cut (default false for
    /// SVG/DXF). For laser software that places a file by its bounding box, which else shifts the
    /// parts on the sheet: it matters for a leftover or a second pass.
    sheet_outline: Option<bool>,
    /// Also return a picture of the layout (default false). `preview.png` is written either way.
    show_layout: Option<bool>,
    /// Job sheet in inches.
    inches: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OffcutParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Only for a layout that `nest` did not write: its library.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// New output directory for SHEET-layer remnant SVG/DXF files and `offcut-report.json`.
    out_dir: String,
    /// One sheet's id; omit for all.
    sheet_id: Option<String>,
    /// `rectangular` (default): the straight slab above the highest part; `exact`: the whole shape that the parts leave.
    mode: Option<nestbolt_core::offcut::OffcutMode>,
    /// Minimum remnant area in mm² (default 2500).
    min_area_mm2: Option<f64>,
    /// Minimum remnant bounding dimension in mm (default 25).
    min_dimension_mm: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct QuoteParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Only for a layout that `nest` did not write: its library.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// Prices and machine rates.
    #[serde(default)]
    pricing: nestbolt_core::quote::Pricing,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct LayoutParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Only for a layout that `nest` did not write: its library.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ExportParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Only for a layout that `nest` did not write: its library.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// New output directory.
    out_dir: String,
    /// svg, dxf or lbrn2; omit for the source's own.
    format: Option<String>,
    /// Draw sheet boundaries (default true for LightBurn, false for SVG/DXF).
    sheet_outline: Option<bool>,
    /// Other labels than the run's: "number", "name" or "none".
    labels: Option<String>,
    label_height_mm: Option<f64>,
    /// Job sheet in inches.
    inches: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EstimateParams {
    library_path: String,
    request: SameAsk,
}

/// What a run was made from, beside its layout as `run.json`.
#[derive(Serialize, Deserialize)]
struct Run {
    version: u32,
    library_path: String,
    request: Request,
}

/// The names of the files that `exports` wrote.
struct Exported {
    cut_files: Vec<String>,
    job_sheet: String,
    parts_table: String,
}

/// A finished layout with the library and request it answers.
struct Finished {
    library: Library,
    request: Request,
    layout: Layout,
}

/// A refusal is a tool result, not a protocol error, so that every client shows
/// the message to the model, which can then correct the call. Beside it, for
/// programs, stands what the command line prints: a code, and the file or part.
fn refused(error: anyhow::Error) -> Result<CallToolResult, ErrorData> {
    let mut failure = Failure::of(&error);
    if let Some(missing) = &mut failure.missing {
        missing.parts.truncate(LIST_LIMIT);
    }
    let mut reply = CallToolResult::error(vec![ContentBlock::text(failure.message.clone())]);
    reply.structured_content = Some(json!(Failed { error: failure }));
    Ok(reply)
}

/// What the next call can change when not every part has a place: only what this one
/// has not tried.
fn next_steps(unplaced: &NotAllPlaced, request: &Request, budget: f64) -> String {
    let mut next = vec![];
    if unplaced.missing.reason == MissingReason::NotFound {
        if budget < 300.0 {
            let more = (budget * 4.0).min(300.0);
            next.push(format!("\"time_budget_s\": {more:.0}"));
        }
        let late = unplaced.result.cut_short || unplaced.result.layout.placements.is_empty();
        if late && !request.quick_start {
            next.push("\"quick_start\": true in the request".into());
        }
    }
    let mut words = String::new();
    if !next.is_empty() {
        words += &format!(". For example: {}", next.join(", or "));
    }
    if let Some(step) = unplaced.next_step("add \"allow_missing\": true to the request") {
        words += &format!(". {step}");
    }
    words
}

/// What is missing, without the words that a reply gives already.
fn missing_data(missing: &Missing) -> Value {
    let mut missing = missing.clone();
    missing.message.clear();
    missing.parts.truncate(LIST_LIMIT);
    json!(missing)
}

/// Thousandths of a millimetre: summaries do not need a float's last digits.
fn short(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Standard input, which says when the client closes it.
struct Input {
    stdin: Stdin,
    left: Arc<watch::Sender<bool>>,
}

impl AsyncRead for Input {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let read = ready!(Pin::new(&mut self.stdin).poll_read(cx, buf));
        if read.is_err() || buf.filled().len() == before {
            self.left.send_replace(true);
        }
        Poll::Ready(read)
    }
}

impl Nestbolt {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            tool_router: tools(),
            left: Arc::new(watch::Sender::new(false)),
        }
    }

    /// Resolve a path inside the workspace; refuse anything outside it.
    fn inside(&self, path: &str) -> Result<PathBuf> {
        let joined = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.root.join(path)
        };
        let parent = joined.parent().context("path has no parent directory")?;
        let base = canonical(parent)
            .or_else(|_| {
                // Not-yet-created directories: check their nearest existing ancestor.
                let mut a = parent.to_path_buf();
                while !a.exists() {
                    a = a.parent().context("no existing ancestor")?.to_path_buf();
                }
                canonical(&a).map_err(anyhow::Error::from)
            })
            .with_context(|| format!("cannot resolve {path}"))?;
        ensure!(
            base.starts_with(&self.root),
            "{path} is outside the workspace {}; use a path inside it",
            self.root.display()
        );
        ensure!(
            !joined
                .components()
                .any(|c| c == std::path::Component::ParentDir),
            "{path} must not contain '..'"
        );
        Ok(joined)
    }

    fn library(&self, path: &str) -> Result<Library> {
        let full = self.inside(path)?;
        let shown = full.display();
        serde_json::from_slice(&read_file(&full, &shown)?).with_context(|| {
            let message =
                format!("{shown} is not a Nestbolt part library; create one with import_parts");
            Failure::file(FailureCode::FileRefused, path, message)
        })
    }

    /// The layout at `path`, or in that folder, and its file.
    fn layout(&self, path: &str) -> Result<(PathBuf, Layout)> {
        let mut file = self.inside(path)?;
        if file.is_dir() {
            file = file.join("layout.json");
        }
        let layout =
            serde_json::from_slice(&read_file(&file, file.display())?).with_context(|| {
                Failure::file(FailureCode::FileRefused, path, "invalid layout JSON")
            })?;
        Ok((file, layout))
    }

    /// What the layout in `file` was made from: `run.json` says it, or the copies that
    /// the command line keeps beside a layout.
    fn made_from(file: &Path, path: &str) -> Result<Run> {
        let beside = |name: &str| file.with_file_name(name);
        let invalid = |name: &str| {
            let message = format!("invalid {name} beside {path}");
            Failure::file(FailureCode::FileRefused, path, message)
        };
        let library = beside("library.json");
        if let Ok(saved) = std::fs::read(beside("run.json")) {
            serde_json::from_slice(&saved).with_context(|| invalid("run.json"))
        } else if let Ok(saved) = std::fs::read(beside("request.json"))
            && library.is_file()
        {
            let request = serde_json::from_slice(&saved).and_then(read_request);
            Ok(Run {
                version: 1,
                library_path: library.display().to_string(),
                request: request.with_context(|| invalid("request.json"))?,
            })
        } else {
            let message =
                format!("{path} has no run.json beside it; give library_path and request");
            Err(Failure::file(FailureCode::CannotRead, path, message).into())
        }
    }

    /// The layout at `path` (or in that folder) with its library and request:
    /// those given, or the ones `nest` saved beside it.
    fn finished(
        &self,
        path: &str,
        library: Option<&str>,
        request: Option<SameAsk>,
    ) -> Result<Finished> {
        let (file, layout) = self.layout(path)?;
        let (library, request) = match (library, request) {
            (Some(library), Some(request)) => (library.to_owned(), request.0),
            (library, request) => {
                let run = Self::made_from(&file, path)?;
                (
                    library.map_or(run.library_path, str::to_owned),
                    request.map_or(run.request, |r| r.0),
                )
            }
        };
        Ok(Finished {
            library: self.library(&library)?,
            request,
            layout,
        })
    }

    /// The drawings beside a file that does not exist, to correct a guess.
    fn drawings_near(&self, full: &Path) -> String {
        let folder = full
            .parent()
            .filter(|p| p.is_dir())
            .unwrap_or(self.root.as_path());
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    ["svg", "dxf", "lbrn", "lbrn2"].contains(&e.to_ascii_lowercase().as_str())
                })
            })
            .map(|p| self.rel(&p))
            .collect();
        names.sort();
        let folder = match self.rel(folder) {
            name if name.is_empty() => "the workspace folder".to_owned(),
            name => name,
        };
        if names.is_empty() {
            return format!("{folder} has no SVG, DXF or LightBurn files");
        }
        let more = names.len().saturating_sub(20);
        names.truncate(20);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        format!("{folder} has {}{more}", names.join(", "))
    }

    /// The folder for a tool's files, checked now and made when they are ready.
    fn place(&self, requested: Option<&str>, name: &str) -> Result<Place> {
        let place = match requested {
            Some(d) => {
                let inside = self.inside(&format!("{}/x", d.trim_end_matches(['/', '\\'])))?;
                let dir = inside.parent().expect("joined").to_path_buf();
                if std::fs::read_dir(&dir).is_ok_and(|mut files| files.next().is_some()) {
                    let message = format!(
                        "{} already exists and is not empty; choose a new out_dir",
                        dir.display()
                    );
                    return Err(Failure::file(FailureCode::AlreadyExists, d, message).into());
                }
                Place::at(dir)
            }
            None => {
                let runs = self.root.join("nestbolt").join("runs");
                std::fs::create_dir_all(&runs)?;
                Place::new_at(runs.join(name))
            }
        };
        // Better to know before a long search that nothing can be written there.
        drop(place.draft()?);
        Ok(place)
    }

    fn rel(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
            .replace('\\', "/")
    }

    fn summary(report: &nestbolt_validator::job::Report) -> Value {
        json!({
            "valid": report.valid,
            "violation_count": report.violation_count,
            "violations": report.violations.iter().take(20).collect::<Vec<_>>(),
            "metrics": report.metrics,
        })
    }

    /// Write the cut files, the job sheet and the table of parts.
    fn exports(
        library: &Library,
        request: &Request,
        layout: &nestbolt_validator::job::Layout,
        dir: &Draft,
        options: (Option<&str>, Option<bool>),
        inches: Option<bool>,
    ) -> Result<Exported> {
        let papers = PaperOptions {
            unit: match inches {
                Some(true) => LengthUnit::In,
                _ => LengthUnit::Mm,
            },
            ..Default::default()
        };
        let (cuts, papers) =
            library.export_with_papers(request, layout, options.0, options.1, papers)?;
        for file in cuts.iter().chain(&papers) {
            dir.write(&file.name, file.text.as_bytes())?;
        }
        let [job_sheet, parts_table] = papers.map(|p| p.name);
        Ok(Exported {
            cut_files: cuts.into_iter().map(|f| f.name).collect(),
            job_sheet,
            parts_table,
        })
    }

    /// The files of a folder as paths in the workspace.
    fn paths(&self, dir: &Path, names: &[String]) -> Vec<String> {
        names.iter().map(|n| self.rel(&dir.join(n))).collect()
    }
}

/// A request's name as a folder name, if anything is left of it.
fn run_name(name: &str) -> Option<String> {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let name: String = words.join("-").chars().take(60).collect();
    let name = name.trim_end_matches('-');
    // Windows keeps these for devices.
    let device = matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4 && (name.starts_with("com") || name.starts_with("lpt")));
    (!name.is_empty() && !device).then(|| name.to_owned())
}

#[tool_router]
impl Nestbolt {
    #[tool(
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        ),
        description = "Import SVG/DXF outlines or one LightBurn lbrn2/lbrn project into a part library (mm). \
        LightBurn groups stay rigid and original artwork/settings are retained for lbrn2 export. \
        A parts list sets quantities and adds rectangles without a drawing. \
        Writes the library to a file and returns part ids, areas, bounds, layer kerf and import warnings. \
        Use the ids in nest requests."
    )]
    async fn import_parts(
        &self,
        Parameters(p): Parameters<ImportParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            ensure!(
                !p.paths.is_empty() || p.list_text.is_some(),
                "give an SVG, DXF or LightBurn path, a parts list, or list_text"
            );
            let mut options = nestbolt_core::import::Options {
                close_gaps_mm: p.close_gaps_mm,
                layers: p.layers,
                colors: p.colors,
                sheet_layers: p.sheet_layers,
                engrave_layers: p.engrave_layers,
                live_text: p.live_text.unwrap_or(false),
                mirrored_copies: p.mirrored_copies,
                solid_parts: p.solid_parts,
                scale: p.scale,
                ..Default::default()
            };
            if let Some(t) = p.tolerance_mm {
                ensure!(t > 0.0 && t <= 1.0, "tolerance_mm must be in (0, 1]");
                options.tolerance = t;
            }
            if let Some(u) = p.svg_user_unit_mm {
                options.svg_user_unit = u;
            }
            if let Some(u) = p.dxf_unit_mm {
                options.dxf_unit = u;
            }
            let mut files = vec![];
            let mut lists: Vec<_> =
                p.list_text.map(|t| ("list".to_owned(), ListText::from(t))).into_iter().collect();
            let mut drawings = vec![];
            for path in &p.paths {
                let full = self.inside(path)?;
                let name = full
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("file name")?
                    .to_owned();
                if !full.is_file() {
                    let near = self.drawings_near(&full);
                    let message = format!("there is no file {path}; {near}");
                    return Err(Failure::file(FailureCode::CannotRead, path, message).into());
                }
                let bytes = read_file(&full, path)?;
                let refused = |what| {
                    let message = format!("cannot {what} {path}");
                    Failure::file(FailureCode::FileRefused, path, message)
                };
                if is_list(&name) {
                    let text = decode_list(&bytes, p.list_sheet.as_deref())
                        .with_context(|| refused("read"))?;
                    lists.push((name, text));
                    continue;
                }
                let text = nestbolt_core::import::decode_drawing(&name, &bytes)
                    .with_context(|| Failure::file(FailureCode::FileRefused, path, path))?;
                let place = canonical(&full)?;
                if drawings.contains(&place) {
                    let message = format!(
                        "{path} is given twice: give each drawing once; quantities in the request make more copies"
                    );
                    return Err(Failure::file(FailureCode::Refused, path, message).into());
                }
                files.push((name, path.clone(), text));
                drawings.push(place);
            }
            ensure!(lists.len() < 2, "give one parts list for each import");
            // Two files of one name are told apart by their folders in the workspace.
            let inside: Vec<_> = drawings.iter().map(|d| self.rel(d)).collect();
            let called = name_files(&inside, &TakenNames::default());
            let named: Vec<_> = (std::iter::zip(called, &mut files))
                .map(|(called, (_, _, text))| DrawingFile {
                    name: called.name,
                    text: std::mem::take(text),
                    stem: Some(called.stem),
                    given_name: called.given_name,
                    ..Default::default()
                })
                .collect();
            let mut library = Library::import_files(&named, &options).map_err(|error| {
                let mut failure = Failure::of_import(error, &named);
                failure.message = with_option_names(&failure.message, &OPTIONS);
                // As it was given.
                let at = |name: &String| named.iter().position(|file| file.name == *name);
                if let Some(at) = failure.file.as_ref().and_then(at) {
                    failure.file = Some(files[at].1.clone());
                }
                failure
            })?;
            if let Some((name, text)) = lists.first() {
                let options = ListOptions {
                    unit_mm: p.list_unit_mm.unwrap_or(1.0),
                    material: p.material,
                    sets: p.sets.unwrap_or(1),
                };
                library
                    .set_list(name, text, &options, p.skip_rows.unwrap_or(false))
                    .map_err(|error| {
                        let next = match error.downcast_ref() {
                            Some(ListRefused::Rows(_)) => {
                                ". Correct them, or leave them out with skip_rows and tell the user"
                            }
                            Some(ListRefused::Materials(_)) => {
                                ". Import and nest one material at a time, chosen with material"
                            }
                            _ => "",
                        };
                        let message = format!("{error:#}{next}");
                        Failure::file(FailureCode::FileRefused, name, message)
                    })?;
            } else {
                ensure!(
                    p.material.is_none()
                        && p.list_sheet.is_none()
                        && p.sets.is_none()
                        && p.list_unit_mm.is_none()
                        && p.skip_rows.is_none(),
                    "material, list_sheet, sets, list_unit_mm and skip_rows are for a parts list: add its file to paths, or give list_text"
                );
            }
            let out = match &p.library_path {
                Some(l) => self.inside(l)?,
                None => {
                    let dir = self.root.join("nestbolt");
                    std::fs::create_dir_all(&dir)?;
                    let first = files.first().map(|f| &f.0).or(lists.first().map(|l| &l.0));
                    let first = first.expect("a file");
                    let stem = first.rsplit_once('.').map_or(first.as_str(), |(s, _)| s);
                    (1..)
                        .map(|i| dir.join(format!("{stem}-library-{i}.json")))
                        .find(|f| !f.exists())
                        .expect("a free name")
                }
            };
            if let Some(folder) = out.parent() {
                std::fs::create_dir_all(folder)?;
            }
            write_new(&out, serde_json::to_string(&library)?.as_bytes())?;
            // Keep the combined part/stock summary bounded; complete geometry
            // and ids remain in the library file.
            let sheet_limit = library.sheet_outlines.len().min(LIST_LIMIT / 2);
            let part_limit = LIST_LIMIT - sheet_limit;
            let parts: Vec<Value> = library
                .parts
                .iter()
                .take(part_limit)
                .map(|q| {
                    let b = q.bounds_mm;
                    let mut part = json!({"id": q.id, "source": q.source,
                    "width_mm": short(b[2] - b[0]), "height_mm": short(b[3] - b[1]),
                    "area_mm2": q.area_mm2, "bounds_mm": b, "holes": q.hole_count()});
                    let holes = q.hole_sizes_mm();
                    if !holes.is_empty() {
                        // Bolt holes and slots give a wrong scale away sooner than an outline.
                        part["hole_sizes_mm"] = json!((holes.iter().take(6))
                            .map(|(w, h, n)| json!({"width": short(*w), "height": short(*h), "count": n}))
                            .collect::<Vec<_>>());
                    }
                    if let Some(sheet) = library.same_as_sheet(q) {
                        part["same_as_sheet_outline"] = json!(sheet.id);
                    }
                    if let Some(listed) = library.listed.iter().find(|l| l.id == q.id) {
                        part["listed_quantity"] = json!(listed.quantity);
                    }
                    part
                })
                .collect();
            Ok(CallToolResult::structured(json!({
                "library_path": self.rel(&out),
                "part_count": library.parts.len(),
                "parts": parts,
                "parts_truncated": library.parts.len() > part_limit,
                "warnings": library.warnings.iter().take(50)
                    .map(|w| with_option_names(w, &OPTIONS))
                    .collect::<Vec<_>>(),
                "warnings_truncated": library.warnings.len() > 50,
                "imports": library.imports,
                "lightburn": library.lightburn.as_ref().map(|p| p.summary()),
                "sheet_outlines": library.sheet_outlines.iter().take(sheet_limit).map(|s| json!({
                    "id":s.id,"source":s.source,"width_mm":s.width_mm,"height_mm":s.height_mm,
                    "origin_mm":s.origin_mm,"tolerance_mm":s.tolerance_mm})).collect::<Vec<_>>(),
                "sheet_outline_count": library.sheet_outlines.len(),
                "sheet_outlines_truncated": library.sheet_outlines.len() > sheet_limit,
            })))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        ),
        description = "Nest library parts on fixed sheets. Writes one SVG and DXF cut file per sheet \
        (LBRN2 for LightBurn), job-sheet.html to print (each sheet with the number on every piece), \
        parts.csv, layout.json, preview.png and reports into a new folder, and returns a \
        summary, each sheet's part counts and the independently checked figures. In mode all, small \
        parts may go inside the holes of larger ones. \
        Part outlines in the cut files stay as drawn, without kerf compensation: unless the drawing \
        already includes the kerf, tell the user to set it in the laser software (COMMON lines of a \
        common_line job already have it). The first sheet is sheet-0: tell the user \
        which file is which. The other layout tools need only the returned layout_path."
    )]
    async fn nest(
        &self,
        context: RequestContext<RoleServer>,
        Parameters(p): Parameters<NestParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let budget = p.time_budget_s.unwrap_or(10.0);
        let (server, stop) = (self.clone(), Stop::default());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(f64, f64)>();
        let work = tokio::task::spawn_blocking({
            let stop = stop.clone();
            move || {
                server.nested(p, &stop, |at, material| {
                    let _ = tx.send((at, material));
                })
            }
        });
        let reply = async {
            let token = context.meta.get_progress_token();
            while let Some((at, material)) = rx.recv().await {
                if let Some(token) = &token {
                    let _ = context
                        .peer
                        .notify_progress(
                            ProgressNotificationParam::new(token.clone(), at.min(budget))
                                .with_total(budget)
                                .with_message(format!("material {material:.4} sheets")),
                        )
                        .await;
                }
            }
            work.await.context("search task failed")?
        };
        let mut left = self.left.subscribe();
        tokio::select! {
            reply = reply => return reply.or_else(refused),
            () = context.ct.cancelled() => {}
            _ = left.wait_for(|left| *left) => {}
        }
        // Nobody waits for the result. The search ends by itself a moment later.
        stop.stop();
        let message = "the nest was stopped, and nothing was written";
        refused(Failure::new(FailureCode::Stopped, message).into())
    }

    #[tool(
        annotations(read_only_hint = true, open_world_hint = false),
        description = "Check a layout file, for example after editing it, against its parts, sheets and spacing with the independent validator; returns validity, violations and material metrics."
    )]
    async fn validate_layout(
        &self,
        Parameters(p): Parameters<LayoutParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            let report = request.cutting_report(&library, &layout)?;
            let mut reply = Self::summary(&report.validation);
            if let Some(missing) = &report.missing {
                reply["missing"] = missing_data(missing);
            }
            reply["common_line"] = serde_json::to_value(report.common_line)?;
            reply["lead_in"] = serde_json::to_value(report.lead_in)?;
            Ok(CallToolResult::structured(reply))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        ),
        description = "Write per-sheet SVG/DXF or preserving LBRN2 for a valid layout, transforming \
        the original curves (arcs and splines stay curves), with a job sheet and parts.csv. Refuses invalid layouts."
    )]
    async fn export_layout(
        &self,
        Parameters(p): Parameters<ExportParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                mut request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            request.set_labels(p.labels.as_deref(), p.label_height_mm)?;
            let labels = library.label_report(&request, &layout)?;
            let report = request.cutting_report(&library, &layout)?;
            (report.cuttable()).with_context(|| {
                let message = "the layout does not satisfy the request";
                Failure::file(FailureCode::LayoutRefused, &p.layout_path, message)
            })?;
            let place = self.place(Some(&p.out_dir), "export")?;
            let dir = place.draft()?;
            let written = Self::exports(
                &library,
                &request,
                &layout,
                &dir,
                (p.format.as_deref(), p.sheet_outline),
                p.inches,
            )?;
            let dir = place.publish(dir)?;
            let path = |name: &String| self.rel(&dir.join(name));
            Ok(CallToolResult::structured(json!({
                "summary": papers_note(&library, &request, &layout, labels.as_ref()).trim(),
                "files": self.paths(&dir, &written.cut_files),
                "job_sheet": path(&written.job_sheet),
                "parts_table": path(&written.parts_table),
                "labels": labels,
                "common_line":request.common_line_reports(&library,&layout)?,
                "lead_in":report.lead_in})))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(read_only_hint = true, open_world_hint = false),
        description = "A quick lower bound on sheets for quotes: part area divided by usable sheet \
        area. Real layouts can need more. Also names parts that fit no sheet."
    )]
    async fn estimate_sheets(
        &self,
        Parameters(p): Parameters<EstimateParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let (job, _) = p.request.0.job(&library)?;
            let area: f64 = job
                .parts
                .iter()
                .map(|part| {
                    part.quantity as f64
                        * part
                            .geometry
                            .iter()
                            .map(nestbolt_core::curves::polygon_area)
                            .sum::<f64>()
                })
                .sum();
            let usable = |s: &nestbolt_validator::job::Stock| {
                (s.width - s.margins.left - s.margins.right).max(0.0)
                    * (s.height - s.margins.bottom - s.margins.top).max(0.0)
            };
            let largest = job.stocks.iter().map(usable).fold(0.0, f64::max);
            ensure!(largest > 0.0, "no sheet has usable area after margins");
            let oversized: Vec<&str> = job
                .parts
                .iter()
                .filter(|part| {
                    !job.stocks
                        .iter()
                        .any(|s| nestbolt_core::curves::fits_somehow(part, s))
                })
                .map(|part| part.id.as_str())
                .collect();
            Ok(CallToolResult::structured(json!({
                "net_part_area_mm2": area,
                "largest_usable_sheet_mm2": largest,
                "sheets_lower_bound": (area / largest - 1e-9).ceil().max(1.0),
                "kind": "necessary lower bound, not a layout or feasibility guarantee",
                "parts_fitting_no_sheet": oversized,
            })))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        ),
        description = "Extract reusable rectangular (guillotine) or exact (true-shape) leftover \
        remnants from a valid layout and write SHEET-layer SVG/DXF files ready to re-import as \
        stock outlines in future jobs. The cut that separates a leftover is not in the sheet's cut file: tell the user where it goes."
    )]
    async fn export_offcut(
        &self,
        Parameters(p): Parameters<OffcutParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            let defaults = nestbolt_core::offcut::Options::default();
            let options = nestbolt_core::offcut::Options {
                mode: p.mode.unwrap_or(defaults.mode),
                min_area_mm2: p.min_area_mm2.unwrap_or(defaults.min_area_mm2),
                min_dimension_mm: p.min_dimension_mm.unwrap_or(defaults.min_dimension_mm),
            };
            let report = nestbolt_core::offcut::for_request(
                &request,
                &library,
                &layout,
                p.sheet_id.as_deref(),
                options,
            )?;
            let place = self.place(Some(&p.out_dir), "offcut")?;
            let dir = place.draft()?;
            let mut names = Vec::new();
            for remnant in &report.remnants {
                for (kind, text) in [("svg", remnant.to_svg()?), ("dxf", remnant.to_dxf()?)] {
                    let name = format!("{}.{kind}", remnant.id);
                    dir.write(&name, text.as_bytes())?;
                    names.push(name);
                }
            }
            dir.write(
                "offcut-report.json",
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            let dir = place.publish(dir)?;
            let files = self.paths(&dir, &names);
            let summaries: Vec<Value> = report
                .remnants
                .iter()
                .take(LIST_LIMIT)
                .map(|r| {
                    json!({
                        "id": r.id,
                        "sheet_id": r.sheet_id,
                        "stock_id": r.stock_id,
                        "width_mm": r.width_mm,
                        "height_mm": r.height_mm,
                        "area_mm2": r.area_mm2,
                        "origin_mm": r.origin_mm,
                    })
                })
                .collect();
            Ok(CallToolResult::structured(json!({
                "mode": report.mode,
                "remnant_count": report.remnants.len(),
                "total_area_mm2": report.total_area_mm2,
                "remnants": summaries,
                "remnants_truncated": report.remnants.len() > LIST_LIMIT,
                "report_path": self.rel(&dir.join("offcut-report.json")),
                "files": files,
            })))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(read_only_hint = true, open_world_hint = false),
        description = "Compute exact curve cut length (deducting verified common-line savings), \
        pierce count, material utilization, trailing offcut area, estimated cut time and optional \
        shop cost breakdown for a valid layout."
    )]
    async fn quote_layout(
        &self,
        Parameters(p): Parameters<QuoteParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            let quote = nestbolt_core::quote::for_request(&request, &library, &layout, &p.pricing)?;
            let markdown = quote.to_markdown();
            let mut reply = json!({"quote": quote, "markdown": markdown});
            if let Some(engraving) = library.engraving(&request, &layout)
                && !engraving.layers.is_empty()
            {
                reply["engraving"] = json!(engraving);
                reply["note"] = json!("engraving is not timed or priced; setup_cost can hold it, from the length_mm under engraving");
            }
            Ok(CallToolResult::structured(reply))
        })()
        .or_else(refused)
    }
}

impl Nestbolt {
    /// One nest from start to end. `progress` gets the seconds used and the
    /// material of each better layout. Once `stop` is raised nothing is written.
    fn nested(
        &self,
        p: NestParams,
        stop: &Stop,
        mut progress: impl FnMut(f64, f64),
    ) -> Result<CallToolResult> {
        let mut request = p.request.0;
        if let Some(path) = &p.keep_layout_path {
            ensure!(
                request.keep.is_none(),
                "keep_layout_path and request.keep both name placements to keep; use one"
            );
            let (_, layout) = self.layout(path)?;
            match p.cut_sheets {
                Some(cut) if !cut.is_empty() => request.keep_cut_sheets(layout, cut)?,
                _ => request.keep = Some(layout),
            }
        } else {
            ensure!(
                p.cut_sheets.is_none_or(|cut| cut.is_empty()),
                "cut_sheets needs keep_layout_path, the layout those sheets are in"
            );
        }
        let budget = p.time_budget_s.unwrap_or(10.0);
        ensure!(
            (1.0..=300.0).contains(&budget),
            "time_budget_s must be between 1 and 300"
        );
        ensure!(
            p.time_limit_s
                .is_none_or(|limit| (budget..=600.0).contains(&limit)),
            "time_limit_s must be between time_budget_s and 600"
        );
        let (time_limit, seed) = (p.time_limit_s, p.seed.unwrap_or(0));
        let library = self.library(&p.library_path)?;
        let prepared = request.prepare(&library)?;
        library.labels(&request)?;
        let job = prepared.job.clone();
        let named = request.name.as_deref().and_then(run_name);
        let stamp = named.unwrap_or_else(|| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            format!("{now}-seed{seed}")
        });
        let place = self.place(p.out_dir.as_deref(), &stamp)?;
        ensure!(
            p.threads.is_none_or(|n| (1..=64).contains(&n)),
            "threads must be between 1 and 64"
        );
        let searches = p
            .threads
            .map_or_else(|| prepared.default_searches(), |n| n as usize);
        let searched = prepared.optimize_best(
            nestbolt_core::sheets::Options {
                seconds: budget,
                seed,
                timing: nestbolt_core::clock::Timing::Work,
                time_limit,
                stop: Some(stop),
                ..Default::default()
            },
            searches,
            |p| progress(p.elapsed_seconds, p.material),
        );
        let (result, cutting) = match searched {
            Ok(found) => found,
            Err(error) => {
                let mut failure = Failure::of(&error);
                if let Some(unplaced) = error.downcast_ref::<NotAllPlaced>() {
                    failure.message += &next_steps(unplaced, &request, budget);
                }
                return Err(failure.into());
            }
        };
        cutting.cuttable()?;
        let wanted = || {
            ensure!(!stop.is_stopped(), "stopped, so nothing was written");
            Ok(())
        };
        wanted()?;
        let layout = result.layout.clone();
        let dir = place.draft()?;
        dir.write("job.json", serde_json::to_string_pretty(&job)?.as_bytes())?;
        dir.write(
            "layout.json",
            serde_json::to_string_pretty(&layout)?.as_bytes(),
        )?;
        let written = Self::exports(
            &library,
            &request,
            &layout,
            &dir,
            (None, p.sheet_outline),
            p.inches,
        )?;
        let repeatable = result.repeatable;
        let mut report = nestbolt_core::project::NestReport::new(result, budget, written.cut_files);
        report.job_sheet = Some(written.job_sheet);
        report.parts_table = Some(written.parts_table);
        report.searches = searches as u32;
        report.common_line = cutting.common_line;
        report.lead_in = cutting.lead_in;
        report.placement_anchor = cutting.placement_anchor;
        report.missing = cutting.missing;
        report.left_out = cutting.left_out;
        report.engraving = library.engraving(&request, &layout);
        let engraving = report.engraving.as_ref().map(|e| e.note());
        report.guessed_sizes = library.guessed_sizes(&request);
        report.labels = library.label_report(&request, &layout)?;
        let apart = papers_note(&library, &request, &layout, report.labels.as_ref());
        let names = library.names(&request);
        report.warnings = library.import_warnings(&OPTIONS);
        dir.write(
            "report.json",
            serde_json::to_string_pretty(&report)?.as_bytes(),
        )?;
        let cut_note = request.cut_sheets_note();
        let run = Run {
            version: 1,
            library_path: self.rel(&self.inside(&p.library_path)?),
            request,
        };
        dir.write("run.json", serde_json::to_string_pretty(&run)?.as_bytes())?;
        let picture = picture::png(&job, &layout, |id| library.engraved_lines(id));
        dir.write("preview.png", &picture)?;
        wanted()?;
        let dir = place.publish(dir)?;

        let mut reply = serde_json::to_value(&report)?;
        reply["summary"] = json!(
            outcome(&job, &layout, &report.validation)
                + &report.missing_note()
                + &nestbolt_core::project::guessed_sizes_note(&report.guessed_sizes)
                + &cut_note
                + &engraving.unwrap_or_default()
                + &apart
        );
        // Which of the engine's searches ran means nothing to a caller; report.json has it.
        if let Some(reply) = reply.as_object_mut() {
            reply.remove("unsupported");
        }
        if report.warnings.len() > 20 {
            // `import_parts` said them already, and report.json has them all.
            reply["warnings"] = json!(report.warnings[..20]);
            reply["warnings_truncated"] = json!(true);
        }
        reply["part_names"] = json!(names[..names.len().min(LIST_LIMIT)]);
        if names.len() > LIST_LIMIT {
            // `parts.csv` has them all.
            reply["part_names_truncated"] = json!(true);
        }
        if let Some(missing) = &report.missing {
            reply["missing"] = missing_data(missing);
        }
        reply["sheets"] = json!(contents(&job, &layout));
        reply["validation"] = Self::summary(&report.validation);
        reply["out_dir"] = json!(self.rel(&dir));
        reply["layout_path"] = json!(self.rel(&dir.join("layout.json")));
        reply["preview_path"] = json!(self.rel(&dir.join("preview.png")));
        reply["files"] = json!(self.paths(&dir, &report.files));
        // They lie beside the others, wherever that is in the workspace.
        for (key, name) in [
            ("job_sheet", &report.job_sheet),
            ("parts_table", &report.parts_table),
        ] {
            reply[key] = json!(name.as_ref().map(|name| self.rel(&dir.join(name))));
        }
        if !repeatable {
            // The general search has no work budget to repeat.
            reply["note"] = json!(if report.unsupported.is_some() {
                "this job needed the general search, so another run can give a different layout"
            } else {
                "the real-time limit was reached before the work budget; a larger \
                time_budget_s makes the result repeatable"
            });
        }
        let mut result = CallToolResult::structured(reply);
        if p.show_layout.unwrap_or(false) {
            result
                .content
                .push(ContentBlock::image(picture::base64(&picture), "image/png"));
        }
        Ok(result)
    }
}

/// How many copies of each part every sheet holds, and how full it is.
fn contents(job: &nestbolt_validator::job::Job, layout: &Layout) -> Vec<Value> {
    use nestbolt_core::curves::polygon_area;
    layout
        .sheets
        .iter()
        .take(LIST_LIMIT)
        .enumerate()
        .map(|(i, sheet)| {
            let mut covered = 0.0;
            let mut parts = std::collections::BTreeMap::<&str, u32>::new();
            for p in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
                *parts.entry(p.part_id.as_str()).or_default() += 1;
                let part = job.parts.iter().find(|part| part.id == p.part_id);
                covered += part.map_or(0.0, |part| part.geometry.iter().map(polygon_area).sum());
            }
            let stock = job.stocks.iter().find(|s| s.id == sheet.stock_id);
            let area = stock.map_or(0.0, |s| match s.outline.as_slice() {
                [] => s.width * s.height,
                outline => outline.iter().map(polygon_area).sum(),
            });
            json!({"id": sheet.id, "number": i + 1, "stock_id": sheet.stock_id, "parts": parts,
                "used_percent": (covered / area.max(1e-9) * 1000.0).round() / 10.0})
        })
        .collect()
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Nestbolt {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("nestbolt", env!("CARGO_PKG_VERSION")))
            .with_instructions(format!(
                "Nestbolt nests parts on fixed sheets for laser, CNC and fabric cutting, on this computer. Lengths are millimetres. \
                 Paths are inside the workspace, {}. 1) import_parts: check each part's width_mm and height_mm against \
                 the drawing. 2) nest, with the library_path and a request. 3) Give the user the summary, the cut files and the job sheet. \
                 With the returned layout_path alone: quote_layout (cut length, time, cost), export_offcut (save the \
                 leftover for a later job), export_layout, validate_layout. estimate_sheets is only a lower bound.",
                self.root.display()
            ))
    }
}

/// `fs::canonicalize` without Windows' verbatim prefix on drive paths, so joined
/// relative paths with `/` still resolve and messages stay readable.
fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let full = std::fs::canonicalize(path)?;
    let text = full.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => full.clone(),
    })
}

const HELP: &str = "\
Nestbolt's MCP server: sheet nesting tools for AI agents, over standard input and output.

An MCP client starts this program; it does nothing useful by itself in a terminal.
For Claude Code:  claude mcp add --scope user nestbolt -- /path/to/nestbolt-mcp
Other clients:    https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md
To nest drawings from a terminal, use the nestbolt command: nestbolt nest --help

It reads and writes only inside its workspace: the folder in NESTBOLT_WORKSPACE, or
else the folder it is started in.

Options:
  -h, --help     Print this help
  -V, --version  Print the version";

fn main() -> Result<()> {
    // Any other argument is ignored, as it always was: a client's setup may pass one.
    match std::env::args().nth(1).as_deref() {
        Some("-V" | "--version") => {
            println!("nestbolt-mcp {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("-h" | "--help") => {
            println!("{HELP}");
            return Ok(());
        }
        _ => {}
    }
    if std::io::stdin().is_terminal() {
        eprintln!("nestbolt-mcp is waiting for an MCP client. Ctrl+C stops it; --help says more.");
    }
    // stdout belongs exclusively to the MCP transport. Errors go to stderr.
    let root = match std::env::var_os("NESTBOLT_WORKSPACE") {
        Some(r) => PathBuf::from(r),
        None => std::env::current_dir()?,
    };
    let root = canonical(&root).context("workspace directory")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(async {
        let server = Nestbolt::new(root);
        let input = Input {
            stdin: tokio::io::stdin(),
            left: server.left.clone(),
        };
        let service = server.serve((input, tokio::io::stdout())).await?;
        service.waiting().await?;
        anyhow::Ok(())
    });
    // The client has gone, and a stopped nest ends in a moment. One on a very full
    // sheet can take a few seconds to notice, which nobody waits for.
    runtime.shutdown_timeout(Duration::from_secs(1));
    discard_drafts();
    served
}
