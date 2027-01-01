//! Nestbolt's stdio MCP server: seven tools over the shared native core.
//!
//! Every path is confined to the workspace (the server's working directory, or
//! `NESTBOLT_WORKSPACE`). Heavy geometry lives in files; replies stay small.
//! Outputs are written to new files only, never over existing ones. `nest` uses
//! the repeatable work budget: the same library, request, budget and seed give
//! the same layout, and every result passes the independent checker. Each run
//! folder also holds `run.json`, its library path and request, so the tools
//! that work on a finished layout need only its path.
mod ask;
mod picture;

use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use ask::{Ask, SameAsk};
use nestbolt_core::project::{Library, Request, outcome_as_cut};
use nestbolt_validator::job::Layout;
use rmcp::{
    ErrorData, Peer, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ProgressNotificationParam, RequestMetaObject,
        ServerCapabilities, ServerConfig,
    },
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Largest list returned inline; longer lists are summarised.
const LIST_LIMIT: usize = 200;

#[derive(Clone)]
struct Nestbolt {
    root: PathBuf,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ImportParams {
    /// SVG/DXF files or one .lbrn/.lbrn2 project, inside the workspace.
    paths: Vec<String>,
    /// Where to write the part library JSON; a new file under `nestbolt/` by default.
    library_path: Option<String>,
    /// Maximum distance between exact curves and nesting polygons, in mm (default 0.005).
    tolerance_mm: Option<f64>,
    /// Millimetres per SVG user unit when a document has no size in mm or another real unit, only pixels or none
    /// (default 25.4/96; Adobe Illustrator counts 25.4/72 = 0.352778). A message then gives both sizes: check
    /// which is right, with the user if nothing in the job says so. Applies to every file of the call.
    svg_user_unit_mm: Option<f64>,
    /// Millimetres per DXF unit when `$INSUNITS` is missing (default 1).
    dxf_unit_mm: Option<f64>,
    /// Explicitly close gaps up to this many mm (off by default, maximum 1).
    close_gaps_mm: Option<f64>,
    /// Cut layer names; omit to prefer cut/outline/profile, then all closed contours.
    layers: Option<Vec<String>>,
    /// DXF ACI numbers as strings (e.g. "7") or RGB colours (e.g. "#000000").
    colors: Option<Vec<String>>,
    /// Stock-outline layers offered separately from parts (defaults to SHEET).
    sheet_layers: Option<Vec<String>>,
    /// What to engrave, pocket or drill instead of cut out: layer names, or colours such as "#0000ff" for an SVG
    /// without layers, "text" for all text, "open" for open lines lying on a part, even in the colour of
    /// the cuts, or "around-holes" for outlines in a DXF part with more shapes inside, which then are its holes. Its
    /// lines and text move with their part and get a layer and colour of their own in DXF exports. Anything
    /// on a part that isn't named here is missing from the DXF.
    engrave_layers: Option<Vec<String>>,
    /// Keep engraved text as text (an SVG's then stays out of DXF files) for the laser software's own font (default false:
    /// drawn as single lines, which every program reads alike).
    live_text: Option<bool>,
    /// Part ids to add a mirror image of, such as ["side-1"] when only the left side is drawn: adds
    /// "side-1-mirrored", with its engraving, pockets and holes. Import once first to see the ids.
    mirrored_copies: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NestParams {
    /// A library written by `import_parts`.
    library_path: String,
    request: Ask,
    /// Search budget in seconds, 1 to 300 (default 10).
    time_budget_s: Option<f64>,
    /// Real-time limit in seconds, up to 600, for a slower computer to finish the same work.
    time_limit_s: Option<f64>,
    /// Random seed (default 0).
    seed: Option<u64>,
    /// Searches run at the same time, each with its own seed; the best layout is kept
    /// (default: half the threads, at most 4; 1 gives the same layout on any computer).
    threads: Option<u32>,
    /// New output directory (default: a new one in `nestbolt/runs/`).
    out_dir: Option<String>,
    /// An earlier run's layout.json: its placements stay where they are and the
    /// request's other copies are nested around them, on the same sheets too. Quantities include the kept copies.
    keep_layout_path: Option<String>,
    /// Sheets of keep_layout_path that are already cut or must stay exactly as they are, such as ["sheet-0"]. Only these
    /// keep their layout and earlier cut files; copies on other sheets are nested again. A part replaced since then
    /// stays in the request, with the quantity already cut.
    cut_sheets: Option<Vec<String>>,
    /// Draw the sheet's edge on a SHEET layer of the cut files, not to be cut (default false for
    /// SVG/DXF). For software that places a file by its bounding box, which else shifts the parts.
    sheet_outline: Option<bool>,
    /// Also return a picture of the layout (default false).
    show_layout: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OffcutParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Its library, only for a layout that `nest` did not write.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// New output directory.
    out_dir: String,
    /// Only this sheet; omit for every sheet.
    sheet_id: Option<String>,
    /// Default rectangular.
    mode: Option<nestbolt_core::offcut::OffcutMode>,
    /// Least area in mm² (default 2500).
    min_area_mm2: Option<f64>,
    /// Least width and height in mm (default 25).
    min_dimension_mm: Option<f64>,
    /// As in export_layout.
    offcut_line: Option<OffcutLine>,
    skeleton_cuts: Option<SkeletonCuts>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct QuoteParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Its library, only for a layout that `nest` did not write.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// As in export_layout.
    offcut_line: Option<OffcutLine>,
    skeleton_cuts: Option<SkeletonCuts>,
    #[serde(default)]
    pricing: nestbolt_core::quote::Pricing,
    /// An earlier layout of this order, to also price the change since.
    since_layout_path: Option<String>,
    /// What its sheets cost, by its own stock ids.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    since_stock_costs: std::collections::BTreeMap<String, f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct LayoutParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Its library, only for a layout that `nest` did not write.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ExportParams {
    /// The run's `layout.json`, or its folder.
    layout_path: String,
    /// Its library, only for a layout that `nest` did not write.
    library_path: Option<String>,
    /// Only with library_path.
    request: Option<SameAsk>,
    /// New output directory.
    out_dir: String,
    /// svg, dxf or lbrn2 (default: SVG and DXF, or LBRN2 for LightBurn).
    format: Option<String>,
    /// As for nest; default true for LightBurn.
    sheet_outline: Option<bool>,
    /// As in a request, for this export.
    dxf_arcs: Option<bool>,
    /// The same.
    dxf_inches: Option<bool>,
    /// The same.
    offcut_line: Option<OffcutLine>,
    skeleton_cuts: Option<SkeletonCuts>,
}

/// As in a request, whose schema has its fields.
#[derive(Debug, Deserialize)]
struct OffcutLine(nestbolt_core::offcut_line::Options);

impl JsonSchema for OffcutLine {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "OffcutLine".into()
    }
    fn json_schema(_: &mut rmcp::schemars::SchemaGenerator) -> rmcp::schemars::Schema {
        rmcp::schemars::json_schema!({"type": "object"})
    }
}

/// As in a request, whose schema has its fields; those left out stay as the run has them.
#[derive(Debug, Deserialize)]
struct SkeletonCuts(nestbolt_core::skeleton_cuts::Change);

impl JsonSchema for SkeletonCuts {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SkeletonCuts".into()
    }
    fn json_schema(_: &mut rmcp::schemars::SchemaGenerator) -> rmcp::schemars::Schema {
        rmcp::schemars::json_schema!({"type": "object"})
    }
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

/// A finished layout with the library and request it answers.
struct Finished {
    library: Library,
    request: Request,
    layout: Layout,
}

/// A refusal is a tool result, not a protocol error, so that every client shows
/// the message to the model, which can then correct the call.
fn refused(error: anyhow::Error) -> Result<CallToolResult, ErrorData> {
    Ok(CallToolResult::error(vec![ContentBlock::text(format!(
        "{error:#}"
    ))]))
}

/// The import reports without what found nothing, and without `entries`: the
/// warnings say those in words, and the library file has them.
fn brief_imports(library: &Library) -> Result<Value> {
    let mut imports = serde_json::to_value(&library.imports)?;
    for import in imports.as_array_mut().into_iter().flatten() {
        if let Some(report) = import["report"].as_object_mut() {
            report.remove("entries");
            report.retain(|_, value| match value {
                Value::Null => false,
                Value::Array(list) => !list.is_empty(),
                Value::Object(counts) => counts.values().any(|count| *count != json!(0)),
                _ => true,
            });
        }
    }
    Ok(imports)
}

/// Thousandths of a millimetre: summaries do not need a float's last digits.
fn short(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

impl Nestbolt {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            tool_router: Self::tool_router(),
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
        let path = self.inside(path)?;
        serde_json::from_slice(
            &std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
        )
        .with_context(|| {
            format!(
                "{} is not a Nestbolt part library; create one with import_parts",
                path.display()
            )
        })
    }

    /// The layout at `path` (or in that folder) with its library and request:
    /// those given, or the ones `nest` saved beside it.
    fn finished(
        &self,
        path: &str,
        library: Option<&str>,
        request: Option<SameAsk>,
    ) -> Result<Finished> {
        let mut file = self.inside(path)?;
        if file.is_dir() {
            file = file.join("layout.json");
        }
        let layout = serde_json::from_slice(
            &std::fs::read(&file).with_context(|| format!("cannot read {}", file.display()))?,
        )
        .context("invalid layout JSON")?;
        let (library, request) = match (library, request) {
            (Some(library), Some(request)) => (library.to_owned(), request.0),
            (library, request) => {
                let saved = std::fs::read(file.with_file_name("run.json")).with_context(|| {
                    format!("{path} has no run.json beside it; give library_path and request")
                })?;
                let run: Run = serde_json::from_slice(&saved).context("invalid run.json")?;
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

    fn new_dir(&self, requested: Option<&str>, name: &str) -> Result<PathBuf> {
        let dir = match requested {
            Some(d) => self
                .inside(&format!("{}/x", d.trim_end_matches(['/', '\\'])))?
                .parent()
                .expect("joined")
                .to_path_buf(),
            None => {
                let runs = self.root.join("nestbolt").join("runs");
                std::iter::once(name.to_owned())
                    .chain((2..).map(|i| format!("{name}-{i}")))
                    .map(|n| runs.join(n))
                    .find(|d| !d.exists())
                    .expect("a free name")
            }
        };
        ensure!(
            !dir.exists() || std::fs::read_dir(&dir)?.next().is_none(),
            "{} already exists and is not empty; choose a new out_dir",
            dir.display()
        );
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn rel(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .display()
            .to_string()
            .replace('\\', "/")
    }

    fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .with_context(|| match path.exists() {
                true => format!("{} already exists", path.display()),
                false => format!("cannot create {}", path.display()),
            })?
            .write_all(bytes)?;
        Ok(())
    }

    fn summary(report: &nestbolt_validator::job::Report) -> Value {
        json!({
            "valid": report.valid,
            "violation_count": report.violation_count,
            "violations": report.violations.iter().take(20).collect::<Vec<_>>(),
            "metrics": report.metrics,
        })
    }

    fn write_files(
        &self,
        exports: Vec<nestbolt_core::project::ExportFile>,
        dir: &Path,
    ) -> Result<Vec<String>> {
        let mut files = vec![];
        for file in exports {
            let path = dir.join(file.name);
            Self::write_new(&path, file.text.as_bytes())?;
            files.push(self.rel(&path));
        }
        Ok(files)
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
        Writes the library to a file and returns part ids, areas, bounds, layer kerf and import warnings. \
        Use the ids in nest requests."
    )]
    async fn import_parts(
        &self,
        Parameters(p): Parameters<ImportParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            ensure!(!p.paths.is_empty(), "give an SVG, DXF or LightBurn path");
            let mut options = nestbolt_core::import::Options {
                close_gaps_mm: p.close_gaps_mm,
                layers: p.layers,
                colors: p.colors,
                sheet_layers: p.sheet_layers,
                engrave_layers: p.engrave_layers,
                live_text: p.live_text.unwrap_or(false),
                mirrored_copies: p.mirrored_copies,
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
            for path in &p.paths {
                let full = self.inside(path)?;
                let name = full
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("file name")?
                    .to_owned();
                ensure!(
                    full.is_file(),
                    "there is no file {path}; {}",
                    self.drawings_near(&full)
                );
                let bytes = std::fs::read(&full).with_context(|| format!("cannot read {path}"))?;
                let text = nestbolt_core::import::decode_drawing(&name, &bytes)
                    .with_context(|| format!("cannot decode {path}"))?;
                files.push((name, text));
            }
            let library = Library::import(&files, &options)?;
            let out = match &p.library_path {
                Some(l) => self.inside(l)?,
                None => {
                    let dir = self.root.join("nestbolt");
                    std::fs::create_dir_all(&dir)?;
                    let stem = files[0]
                        .0
                        .rsplit_once('.')
                        .map_or(files[0].0.as_str(), |(s, _)| s);
                    (1..)
                        .map(|i| dir.join(format!("{stem}-library-{i}.json")))
                        .find(|f| !f.exists())
                        .expect("a free name")
                }
            };
            if let Some(folder) = out.parent() {
                std::fs::create_dir_all(folder)?;
            }
            Self::write_new(&out, serde_json::to_string(&library)?.as_bytes())?;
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
                    if let Some(label) = &q.label {
                        part["label"] = json!(label);
                    }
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
                    part
                })
                .collect();
            Ok(CallToolResult::structured(json!({
                "library_path": self.rel(&out),
                "part_count": library.parts.len(),
                "parts": parts,
                "parts_truncated": library.parts.len() > part_limit,
                "warnings": library.warnings.iter().take(50)
                    .map(|w| nestbolt_core::import::with_unit_options(w, "svg_user_unit_mm", "dxf_unit_mm"))
                    .collect::<Vec<_>>(),
                "imports": brief_imports(&library)?,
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
        (LBRN2 for LightBurn), layout.json, preview.png and reports into a new folder, and returns a \
        summary, each sheet's part counts and the independently checked figures. In mode all, small \
        parts may go inside the holes of larger ones. The same inputs repeat the layout. \
        Part outlines in the cut files stay as drawn, without kerf compensation: unless the drawing \
        already includes the kerf, tell the user to set it in the laser software (COMMON lines of a \
        common_line job already have it). The first sheet is sheet-0: tell the user \
        which file is which. The other layout tools need only the returned layout_path."
    )]
    async fn nest(
        &self,
        meta: RequestMetaObject,
        client: Peer<RoleServer>,
        Parameters(p): Parameters<NestParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.nested(meta, client, p).await.or_else(refused)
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
            let mut reply = Self::summary(&report.as_cut());
            reply["common_line"] = serde_json::to_value(report.common_line)?;
            reply["lead_in"] = serde_json::to_value(report.lead_in)?;
            if let Some(lines) = report.offcut_lines {
                reply["offcut_lines"] = serde_json::to_value(lines)?;
            }
            if let Some(plan) = report.skeleton_cuts {
                reply["skeleton_cuts"] = plan.brief()?;
            }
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
        description = "Write per-sheet SVG/DXF or preserving LBRN2 for a valid layout. Arcs and splines stay curves."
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
            request.dxf_arcs = p.dxf_arcs.unwrap_or(request.dxf_arcs);
            request.dxf_inches = p.dxf_inches.unwrap_or(request.dxf_inches);
            request.offcut_line = p.offcut_line.map(|l| l.0).or(request.offcut_line);
            request.skeleton_cuts =
                (p.skeleton_cuts.map(|c| c.0.of(request.skeleton_cuts))).or(request.skeleton_cuts);
            let (job, _) = request.job(&library)?;
            let report = nestbolt_validator::job::validate(&job, &layout)?;
            ensure!(
                report.valid,
                "the layout does not satisfy the request; run validate_layout for details"
            );
            let dir = self.new_dir(Some(&p.out_dir), "export")?;
            let files =
                library.export_files(&request, &layout, p.format.as_deref(), p.sheet_outline)?;
            let files = self.write_files(files, &dir)?;
            let cutting = request.cutting_report(&library, &layout)?;
            let mut reply = json!({"files": files,
                "common_line": request.common_line_reports(&library, &layout)?,
                "lead_in": cutting.lead_in});
            if let Some(lines) = cutting.offcut_lines {
                reply["offcut_lines"] = json!(lines);
            }
            if let Some(plan) = cutting.skeleton_cuts {
                reply["skeleton_cuts"] = plan.brief()?;
                let told = nestbolt_core::skeleton_cuts::note(Some(&plan), &request.cut_sheets);
                reply["note"] = json!(told.trim());
            }
            Ok(CallToolResult::structured(reply))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(read_only_hint = true, open_world_hint = false),
        description = "A fast lower bound on sheets: net part area divided by usable sheet area. Real layouts \
        can need more. Also flags parts that fit no sheet in any allowed rotation."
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
        description = "Write a valid layout's rectangular or true-shape leftovers as SHEET-layer SVG/DXF files, \
        to import as sheets of later jobs. The cut that separates a leftover is in the sheet's cut file only with \
        offcut_line: otherwise tell the user where it goes."
    )]
    async fn export_offcut(
        &self,
        Parameters(p): Parameters<OffcutParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                mut request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            request.offcut_line = p.offcut_line.map(|l| l.0).or(request.offcut_line);
            request.skeleton_cuts =
                (p.skeleton_cuts.map(|c| c.0.of(request.skeleton_cuts))).or(request.skeleton_cuts);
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
            let dir = self.new_dir(Some(&p.out_dir), "offcut")?;
            let mut files = Vec::new();
            for remnant in &report.remnants {
                let svg_path = dir.join(format!("{}.svg", remnant.id));
                Self::write_new(&svg_path, remnant.to_svg()?.as_bytes())?;
                files.push(self.rel(&svg_path));
                let dxf_path = dir.join(format!("{}.dxf", remnant.id));
                let text = if request.dxf_inches {
                    remnant.to_dxf_inches()
                } else {
                    remnant.to_dxf()
                };
                Self::write_new(&dxf_path, text?.as_bytes())?;
                files.push(self.rel(&dxf_path));
            }
            let report_path = dir.join("offcut-report.json");
            Self::write_new(
                &report_path,
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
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
                "cut_up": report.cut_up,
                "report_path": self.rel(&report_path),
                "files": files,
            })))
        })()
        .or_else(refused)
    }

    #[tool(
        annotations(read_only_hint = true, open_world_hint = false),
        description = "Exact cut length (less verified common-line savings), pierces, material use, trailing offcut, \
        cut time and optional costs of a valid layout, and what is still to cut."
    )]
    async fn quote_layout(
        &self,
        Parameters(p): Parameters<QuoteParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let Finished {
                library,
                mut request,
                layout,
            } = self.finished(&p.layout_path, p.library_path.as_deref(), p.request)?;
            request.offcut_line = p.offcut_line.map(|l| l.0).or(request.offcut_line);
            request.skeleton_cuts =
                (p.skeleton_cuts.map(|c| c.0.of(request.skeleton_cuts)))
                    .or(request.skeleton_cuts);
            let mut quote =
                nestbolt_core::quote::for_request(&request, &library, &layout, &p.pricing)?;
            ensure!(
                p.since_layout_path.is_some() || p.since_stock_costs.is_empty(),
                "since_stock_costs are for the layout in since_layout_path"
            );
            if let Some(path) = &p.since_layout_path {
                let old = self.finished(path, None, None)?;
                let before = nestbolt_core::quote::for_earlier(
                    &old.request,
                    &old.library,
                    &old.layout,
                    (&request, &library),
                    &p.pricing,
                    &p.since_stock_costs,
                )
                .context("cannot quote the earlier layout")?;
                quote = quote.since(&before);
            }
            let markdown = quote.to_markdown();
            let mut reply = json!({"quote": quote, "markdown": markdown});
            if let Some(engraving) = library.engraving(&request, &layout)
                && !engraving.layers.is_empty()
            {
                reply["engraving"] = json!(engraving);
                if p.pricing.mark_speed_mm_per_min.is_none() {
                    reply["note"] = json!("engraving is not timed or priced: give mark_speed_mm_per_min, or use setup_cost");
                }
            }
            Ok(CallToolResult::structured(reply))
        })()
        .or_else(refused)
    }
}

impl Nestbolt {
    async fn nested(
        &self,
        meta: RequestMetaObject,
        client: Peer<RoleServer>,
        p: NestParams,
    ) -> Result<CallToolResult> {
        let mut request = p.request.0;
        if let Some(path) = &p.keep_layout_path {
            ensure!(
                request.keep.is_none(),
                "keep_layout_path and request.keep both name placements to keep; use one"
            );
            let path = self.inside(path)?;
            let layout = serde_json::from_slice(
                &std::fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?,
            )
            .context("invalid keep layout JSON")?;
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
        let job = prepared.job.clone();
        let named = request.name.as_deref().and_then(run_name);
        let stamp = named.unwrap_or_else(|| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            format!("{now}-seed{seed}")
        });
        let dir = self.new_dir(p.out_dir.as_deref(), &stamp)?;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(f64, String)>();
        ensure!(
            p.threads.is_none_or(|n| (1..=64).contains(&n)),
            "threads must be between 1 and 64"
        );
        let searches = p
            .threads
            .map_or_else(|| prepared.default_searches(), |n| n as usize);
        let handle = tokio::task::spawn_blocking(move || {
            let began = std::time::Instant::now();
            let mut checking = None;
            let found = prepared.optimize_best(
                nestbolt_core::sheets::Options {
                    seconds: budget,
                    seed,
                    timing: nestbolt_core::clock::Timing::Work,
                    time_limit,
                    ..Default::default()
                },
                searches,
                |progress| {
                    // The search is over, so the leads come at the full time.
                    let leads = progress.stage == nestbolt_core::sheets::LEADS_STAGE;
                    let (at, said) = if leads {
                        checking = Some(std::time::Instant::now());
                        (budget, "checking the leads".into())
                    } else {
                        let material = format!("material {:.4} sheets", progress.material);
                        (progress.elapsed_seconds, material)
                    };
                    let _ = tx.send((at, said));
                },
            );
            let lead_time_note = nestbolt_core::project::lead_time_note(
                checking.map(|since| since.elapsed().as_secs_f64()),
                began.elapsed().as_secs_f64(),
                time_limit.unwrap_or(budget),
            );
            (prepared, found, lead_time_note)
        });
        let token = meta.get_progress_token();
        // Progress may not go back, and each of several searches has a clock of its own.
        let mut furthest = 0.0_f64;
        while let Some((at, said)) = rx.recv().await {
            furthest = furthest.max(at.min(budget));
            if let Some(token) = &token {
                let _ = client
                    .notify_progress(
                        ProgressNotificationParam::new(token.clone(), furthest)
                            .with_total(budget)
                            .with_message(said),
                    )
                    .await;
            }
        }
        let (prepared, searched, lead_time_note) = handle.await.context("search task failed")?;
        let (result, cutting) = match searched {
            Ok(found) => found,
            Err(error) => {
                // Leaves a folder that holds anything.
                let _ = std::fs::remove_dir(&dir);
                let mut message = format!("{error:#}");
                if message.contains("allow more time") {
                    // Only what this call has not tried.
                    let mut next = vec![];
                    if budget < 300.0 {
                        next.push(format!(
                            "\"time_budget_s\": {:.0}",
                            (budget * 4.0).min(300.0)
                        ));
                    }
                    if !request.quick_start {
                        next.push("\"quick_start\": true in the request".into());
                    }
                    if job.mode == nestbolt_validator::job::Mode::All {
                        next.push("\"mode\": \"fill_area\" to place as many copies as fit".into());
                    }
                    if !next.is_empty() {
                        message += &format!(". For example: {}", next.join(", or "));
                    }
                }
                anyhow::bail!(message);
            }
        };
        ensure!(
            result.validation.valid,
            "the result failed independent validation"
        );
        let layout = result.layout.clone();
        Self::write_new(
            &dir.join("job.json"),
            serde_json::to_string_pretty(&job)?.as_bytes(),
        )?;
        Self::write_new(
            &dir.join("layout.json"),
            serde_json::to_string_pretty(&layout)?.as_bytes(),
        )?;
        let found = (&prepared, &layout, &cutting);
        let files = library.export_nested(&request, found, None, p.sheet_outline)?;
        let files = self.write_files(files, &dir)?;
        let names = files
            .iter()
            .map(|f| f.rsplit('/').next().unwrap_or(f).to_owned())
            .collect();
        let repeatable = result.repeatable;
        let mut report = nestbolt_core::project::NestReport::new(result, budget, names);
        report.searches = searches as u32;
        let told = outcome_as_cut(&job, &layout, &cutting);
        report.validation.metrics = cutting.as_cut().metrics;
        report.common_line = cutting.common_line;
        report.lead_in = cutting.lead_in;
        report.offcut_lines = cutting.offcut_lines;
        report.skeleton_cuts = cutting.skeleton_cuts;
        report.placement_anchor = cutting.placement_anchor;
        report.engraving = library.engraving(&request, &layout);
        let engraving = report.engraving.as_ref().map(|e| e.note());
        report.guessed_sizes = library.guessed_sizes(&request);
        report.left_out = library.left_out(&request);
        let left_out = library.left_out_note(&report.left_out);
        report.skipped_at_import = library.skipped_at_import();
        report.undefined_blocks = library.undefined_blocks();
        Self::write_new(
            &dir.join("report.json"),
            serde_json::to_string_pretty(&report)?.as_bytes(),
        )?;
        let cut_note = nestbolt_core::project::same_sheets_note(&layout, &request.cut_sheets)
            + &request.cut_sheets_note();
        let cut_sheets = request.cut_sheets.clone();
        let unit = if request.dxf_inches { "inches" } else { "mm" };
        let curves = !request.dxf_arcs && library.has_free_curves(&request);
        let run = Run {
            version: 1,
            library_path: self.rel(&self.inside(&p.library_path)?),
            request,
        };
        Self::write_new(
            &dir.join("run.json"),
            serde_json::to_string_pretty(&run)?.as_bytes(),
        )?;
        let draw = |long_side| {
            let part = |id: &str| library.parts.iter().find(|p| p.id == id);
            let name = |id: &str| part(id).and_then(|p| p.label.clone());
            picture::png(
                &job,
                &layout,
                |id| library.engraved_lines(id),
                name,
                long_side,
            )
        };
        let picture_path = dir.join("preview.png");
        let shown = layout.sheets.len().clamp(1, picture::SHEETS) as f64;
        Self::write_new(&picture_path, &draw((1800.0 * shown).min(5400.0)))?;

        let mut reply = serde_json::to_value(&report)?;
        reply["summary"] = json!(
            told + &nestbolt_core::project::skipped_at_import_note(&report.skipped_at_import)
                + &nestbolt_core::project::undefined_blocks_note(&report.undefined_blocks)
                + &left_out
                + &nestbolt_core::project::guessed_sizes_note(&report.guessed_sizes)
                + &cut_note
                + &nestbolt_core::offcut_line::note(
                    report.offcut_lines.as_deref().unwrap_or_default(),
                    &cut_sheets,
                )
                + &nestbolt_core::skeleton_cuts::note(report.skeleton_cuts.as_ref(), &cut_sheets)
                + &engraving.unwrap_or_default()
                + &lead_time_note
        );
        if let Some(plan) = &report.skeleton_cuts {
            reply["skeleton_cuts"] = plan.brief()?;
        }
        // Which of the engine's searches ran means nothing to a caller; report.json has it.
        if let Some(reply) = reply.as_object_mut() {
            reply.remove("unsupported");
        }
        reply["sheets"] = json!(contents(&job, &layout, &cut_sheets));
        reply["validation"] = Self::summary(&report.validation);
        reply["out_dir"] = json!(self.rel(&dir));
        reply["layout_path"] = json!(self.rel(&dir.join("layout.json")));
        reply["preview_path"] = json!(self.rel(&picture_path));
        if files.iter().any(|f| f.ends_with(".dxf")) {
            let mut note = format!(
                "The DXF files are in {unit}, 0,0 is the sheet's lower left corner and the outlines are on layer CUT."
            );
            if p.sheet_outline != Some(true) {
                note += " Software that places a file by its bounding box would shift the parts: tell the user, or set \
                         sheet_outline.";
            }
            if curves {
                note += " They have splines or ellipses, as drawn. For software that cannot read those: export_layout \
                         with dxf_arcs.";
            }
            reply["files_note"] = json!(note);
        }
        reply["files"] = json!(files);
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
            result.content.push(ContentBlock::image(
                picture::base64(&draw(900.0)),
                "image/png",
            ));
        }
        Ok(result)
    }
}

/// How many copies of each part every sheet holds, and how full it is.
fn contents(job: &nestbolt_validator::job::Job, layout: &Layout, cut: &[String]) -> Vec<Value> {
    use nestbolt_core::curves::polygon_area;
    let same = nestbolt_core::project::same_sheets(layout, cut);
    let same_as = |id: &str| {
        let mut kinds = same.iter();
        kinds.find_map(|(first, others)| others.contains(&id).then_some(*first))
    };
    layout
        .sheets
        .iter()
        .take(LIST_LIMIT)
        .map(|sheet| {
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
            let mut held = json!({"id": sheet.id, "stock_id": sheet.stock_id, "parts": parts,
                "used_percent": (covered / area.max(1e-9) * 1000.0).round() / 10.0});
            if let Some(first) = same_as(&sheet.id) {
                held["same_as"] = json!(first);
            }
            held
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
                 the drawing. 2) nest, with the library_path and a request. 3) Give the user the summary and the cut files. \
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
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
    let service = Nestbolt::new(root).serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
