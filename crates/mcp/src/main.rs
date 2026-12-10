//! Nestbolt's stdio MCP server: five tools over the shared native core.
//!
//! Every path is confined to the workspace (the server's working directory, or
//! `NESTBOLT_WORKSPACE`). Heavy geometry lives in files; replies stay small.
//! Outputs are written to new files only, never over existing ones. `nest` uses
//! the repeatable work budget: the same library, request, budget and seed give
//! the same layout, and every result passes the independent checker.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nestbolt_core::project::{Library, Request};
use rmcp::{
    ErrorData, Peer, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, Implementation, ProgressNotificationParam, RequestMetaObject,
        ServerCapabilities, ServerConfig,
    },
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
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
    /// Millimetres per SVG user unit when a document has no absolute size (default 25.4/96).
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
}

#[derive(Debug, Deserialize, JsonSchema)]
struct NestParams {
    /// A library written by `import_parts`.
    library_path: String,
    /// Parts (ids from `import_parts`, quantities, rotations), sheets and spacing, in mm.
    request: Request,
    /// Search budget in seconds, 1 to 300 (default 10).
    time_budget_s: Option<f64>,
    /// Optional real-time limit in seconds (`>= time_budget_s`, up to 600) so slower
    /// machines can still finish the same repeatable work budget.
    time_limit_s: Option<f64>,
    /// Random seed (default 0). The same inputs, budget and seed repeat exactly.
    seed: Option<u64>,
    /// New output directory; `nestbolt/runs/<name>` by default.
    out_dir: Option<String>,
    /// A layout JSON file, for example `layout.json` written by an earlier `nest`,
    /// whose placements stay where they are; the remaining copies of the
    /// request are nested around them, on its sheets first. To keep only some
    /// placements, put them in `request.keep` instead.
    keep_layout_path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct OffcutParams {
    library_path: String,
    request: Request,
    /// A valid layout JSON file, for example `layout.json` written by `nest`.
    layout_path: String,
    /// New output directory for SHEET-layer remnant SVG/DXF files and `offcut-report.json`.
    out_dir: String,
    /// Optional single sheet id; omit to inspect every sheet in the layout.
    sheet_id: Option<String>,
    /// `rectangular` (guillotine slab, default) or `exact` (true-shape subtraction).
    mode: Option<nestbolt_core::offcut::OffcutMode>,
    /// Minimum remnant area in mm² (default 2500).
    min_area_mm2: Option<f64>,
    /// Minimum remnant bounding dimension in mm (default 25).
    min_dimension_mm: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct QuoteParams {
    library_path: String,
    request: Request,
    /// A valid layout JSON file, for example `layout.json` written by `nest`.
    layout_path: String,
    /// Optional shop pricing and machine-rate parameters.
    #[serde(default)]
    pricing: nestbolt_core::quote::Pricing,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct LayoutParams {
    library_path: String,
    request: Request,
    /// A layout JSON file, for example `layout.json` written by `nest`.
    layout_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ExportParams {
    library_path: String,
    request: Request,
    layout_path: String,
    /// New output directory; preserving .lbrn2 for LightBurn, SVG/DXF otherwise.
    out_dir: String,
    /// Optional svg, dxf or lbrn2; omit to use the source format default.
    format: Option<String>,
    /// Draw sheet boundaries (default true for LightBurn, false for SVG/DXF).
    sheet_outline: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EstimateParams {
    library_path: String,
    request: Request,
}

fn tool_error(error: anyhow::Error) -> ErrorData {
    ErrorData::invalid_params(format!("{error:#}"), None)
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

    fn new_dir(&self, requested: Option<&str>, name: &str) -> Result<PathBuf> {
        let dir = match requested {
            Some(d) => self
                .inside(&format!("{}/x", d.trim_end_matches(['/', '\\'])))?
                .parent()
                .expect("joined")
                .to_path_buf(),
            None => self.root.join("nestbolt").join("runs").join(name),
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
            .with_context(|| format!("{} already exists", path.display()))?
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

    fn exports(
        &self,
        library: &Library,
        request: &Request,
        layout: &nestbolt_validator::job::Layout,
        dir: &Path,
        options: (Option<&str>, Option<bool>),
    ) -> Result<Vec<String>> {
        let exports = library.export_files(request, layout, options.0, options.1)?;
        let mut files = vec![];
        for file in exports {
            let path = dir.join(file.name);
            Self::write_new(&path, file.text.as_bytes())?;
            files.push(self.rel(&path));
        }
        Ok(files)
    }
}

#[tool_router]
impl Nestbolt {
    #[tool(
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
                    json!({"id": q.id, "source": q.source, "area_mm2": q.area_mm2,
                    "bounds_mm": q.bounds_mm, "holes": q.hole_count()})
                })
                .collect();
            Ok(CallToolResult::structured(json!({
                "library_path": self.rel(&out),
                "part_count": library.parts.len(),
                "parts": parts,
                "parts_truncated": library.parts.len() > part_limit,
                "warnings": library.warnings.iter().take(50).collect::<Vec<_>>(),
                "imports": library.imports,
                "lightburn": library.lightburn.as_ref().map(|p| p.summary()),
                "sheet_outlines": library.sheet_outlines.iter().take(sheet_limit).map(|s| json!({
                    "id":s.id,"source":s.source,"width_mm":s.width_mm,"height_mm":s.height_mm,
                    "origin_mm":s.origin_mm,"tolerance_mm":s.tolerance_mm})).collect::<Vec<_>>(),
                "sheet_outline_count": library.sheet_outlines.len(),
                "sheet_outlines_truncated": library.sheet_outlines.len() > sheet_limit,
            })))
        })()
        .map_err(tool_error)
    }

    #[tool(
        description = "Nest library parts on fixed sheets with a repeatable budget \
        (time_budget_s, at most 300). Writes job.json, layout.json, report.json and one SVG and \
        DXF per sheet (preserving LBRN2 for LightBurn); returns the independently checked metrics. Sends progress notifications. \
        To add parts to an earlier layout or nest again around parts that must not move, pass \
        keep_layout_path (or request.keep): those placements stay where they are."
    )]
    async fn nest(
        &self,
        meta: RequestMetaObject,
        client: Peer<RoleServer>,
        Parameters(mut p): Parameters<NestParams>,
    ) -> Result<CallToolResult, ErrorData> {
        if let Some(path) = &p.keep_layout_path {
            p.request.keep = Some(
                (|| -> Result<nestbolt_validator::job::Layout> {
                    ensure!(
                        p.request.keep.is_none(),
                        "keep_layout_path and request.keep both name placements to keep; use one"
                    );
                    let path = self.inside(path)?;
                    serde_json::from_slice(
                        &std::fs::read(&path)
                            .with_context(|| format!("cannot read {}", path.display()))?,
                    )
                    .context("invalid keep layout JSON")
                })()
                .map_err(tool_error)?,
            );
        }
        let budget = p.time_budget_s.unwrap_or(10.0);
        if !(1.0..=300.0).contains(&budget) {
            return Err(tool_error(anyhow::anyhow!(
                "time_budget_s must be between 1 and 300"
            )));
        }
        let time_limit = p.time_limit_s;
        if let Some(limit) = time_limit
            && (!(budget..=600.0).contains(&limit) || !limit.is_finite())
        {
            return Err(tool_error(anyhow::anyhow!(
                "time_limit_s must be between time_budget_s and 600"
            )));
        }
        let seed = p.seed.unwrap_or(0);
        let library = self.library(&p.library_path).map_err(tool_error)?;
        let prepared = p.request.prepare(&library).map_err(tool_error)?;
        let job = prepared.job.clone();
        let stamp = format!(
            "{}-seed{seed}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        );
        let dir = self
            .new_dir(p.out_dir.as_deref(), &stamp)
            .map_err(tool_error)?;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(f64, f64)>();
        let handle = tokio::task::spawn_blocking(move || {
            prepared.optimize(
                nestbolt_core::sheets::Options {
                    seconds: budget,
                    seed,
                    timing: nestbolt_core::clock::Timing::Work,
                    time_limit,
                    ..Default::default()
                },
                |progress, _| {
                    let _ = tx.send((progress.elapsed_seconds, progress.material));
                },
            )
        });
        let token = meta.get_progress_token();
        while let Some((at, material)) = rx.recv().await {
            if let Some(token) = &token {
                let _ = client
                    .notify_progress(
                        ProgressNotificationParam::new(token.clone(), at.min(budget))
                            .with_total(budget)
                            .with_message(format!("material {material:.4} sheets")),
                    )
                    .await;
            }
        }
        let (result, cutting) = handle
            .await
            .map_err(|e| tool_error(anyhow::anyhow!("search task failed: {e}")))?
            .map_err(tool_error)?;
        (|| -> Result<CallToolResult> {
            ensure!(
                result.validation.valid,
                "the result failed independent validation"
            );
            Self::write_new(
                &dir.join("job.json"),
                serde_json::to_string_pretty(&job)?.as_bytes(),
            )?;
            Self::write_new(
                &dir.join("layout.json"),
                serde_json::to_string_pretty(&result.layout)?.as_bytes(),
            )?;
            let files = self.exports(&library, &p.request, &result.layout, &dir, (None, None))?;
            let names = files
                .iter()
                .map(|f| f.rsplit('/').next().unwrap_or(f).to_owned())
                .collect();
            let repeatable = result.repeatable;
            let mut report = nestbolt_core::project::NestReport::new(result, budget, names);
            report.common_line = cutting.common_line;
            report.lead_in = cutting.lead_in;
            report.placement_anchor = cutting.placement_anchor;
            Self::write_new(
                &dir.join("report.json"),
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            let mut reply = serde_json::to_value(&report)?;
            reply["validation"] = Self::summary(&report.validation);
            reply["out_dir"] = json!(self.rel(&dir));
            reply["layout_path"] = json!(self.rel(&dir.join("layout.json")));
            reply["files"] = json!(files);
            if !repeatable {
                reply["note"] = json!(
                    "the real-time limit was reached before the work budget; a larger \
                    time_budget_s makes the result repeatable"
                );
            }
            Ok(CallToolResult::structured(reply))
        })()
        .map_err(tool_error)
    }

    #[tool(
        description = "Check a layout file against the library parts, sheets and spacing of a \
        request with the independent validator; returns validity, violations and material metrics."
    )]
    async fn validate_layout(
        &self,
        Parameters(p): Parameters<LayoutParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let path = self.inside(&p.layout_path)?;
            let layout: nestbolt_validator::job::Layout =
                serde_json::from_slice(&std::fs::read(&path)?).context("invalid layout JSON")?;
            let report = p.request.cutting_report(&library, &layout)?;
            let mut reply = Self::summary(&report.validation);
            reply["common_line"] = serde_json::to_value(report.common_line)?;
            reply["lead_in"] = serde_json::to_value(report.lead_in)?;
            Ok(CallToolResult::structured(reply))
        })()
        .map_err(tool_error)
    }

    #[tool(
        description = "Write per-sheet SVG/DXF or preserving LBRN2 for a valid layout, transforming \
        the original curves (arcs and splines stay curves). Refuses invalid layouts."
    )]
    async fn export_layout(
        &self,
        Parameters(p): Parameters<ExportParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let (job, _) = p.request.job(&library)?;
            let layout: nestbolt_validator::job::Layout =
                serde_json::from_slice(&std::fs::read(self.inside(&p.layout_path)?)?)
                    .context("invalid layout JSON")?;
            let report = nestbolt_validator::job::validate(&job, &layout)?;
            ensure!(
                report.valid,
                "the layout does not satisfy the request; run validate_layout for details"
            );
            let dir = self.new_dir(Some(&p.out_dir), "export")?;
            let files = self.exports(
                &library,
                &p.request,
                &layout,
                &dir,
                (p.format.as_deref(), p.sheet_outline),
            )?;
            Ok(CallToolResult::structured(json!({"files": files,
                "common_line":p.request.common_line_reports(&library,&layout)?,
                "lead_in":p.request.cutting_report(&library,&layout)?.lead_in})))
        })()
        .map_err(tool_error)
    }

    #[tool(
        description = "A fast lower bound on sheets for planning and quotes: net part area \
        divided by usable sheet area. Necessary, not sufficient: real layouts can need more \
        sheets. Also flags parts that fit no sheet in any allowed rotation."
    )]
    async fn estimate_sheets(
        &self,
        Parameters(p): Parameters<EstimateParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let (job, _) = p.request.job(&library)?;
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
        .map_err(tool_error)
    }

    #[tool(
        description = "Extract reusable rectangular (guillotine) or exact (true-shape) leftover \
        remnants from a valid layout and write SHEET-layer SVG/DXF files ready to re-import as \
        stock outlines in future jobs."
    )]
    async fn export_offcut(
        &self,
        Parameters(p): Parameters<OffcutParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let layout: nestbolt_validator::job::Layout =
                serde_json::from_slice(&std::fs::read(self.inside(&p.layout_path)?)?)
                    .context("invalid layout JSON")?;
            let defaults = nestbolt_core::offcut::Options::default();
            let options = nestbolt_core::offcut::Options {
                mode: p.mode.unwrap_or(defaults.mode),
                min_area_mm2: p.min_area_mm2.unwrap_or(defaults.min_area_mm2),
                min_dimension_mm: p.min_dimension_mm.unwrap_or(defaults.min_dimension_mm),
            };
            let report = nestbolt_core::offcut::for_request(
                &p.request,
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
                Self::write_new(&dxf_path, remnant.to_dxf()?.as_bytes())?;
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
                "report_path": self.rel(&report_path),
                "files": files,
            })))
        })()
        .map_err(tool_error)
    }

    #[tool(
        description = "Compute exact curve cut length (deducting verified common-line savings), \
        pierce count, material utilization, trailing offcut area, estimated cut time and optional \
        shop cost breakdown for a valid layout."
    )]
    async fn quote_layout(
        &self,
        Parameters(p): Parameters<QuoteParams>,
    ) -> Result<CallToolResult, ErrorData> {
        (|| -> Result<CallToolResult> {
            let library = self.library(&p.library_path)?;
            let layout: nestbolt_validator::job::Layout =
                serde_json::from_slice(&std::fs::read(self.inside(&p.layout_path)?)?)
                    .context("invalid layout JSON")?;
            let quote =
                nestbolt_core::quote::for_request(&p.request, &library, &layout, &p.pricing)?;
            let markdown = quote.to_markdown();
            Ok(CallToolResult::structured(json!({
                "quote": quote,
                "markdown": markdown,
            })))
        })()
        .map_err(tool_error)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Nestbolt {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("nestbolt", env!("CARGO_PKG_VERSION")))
            .with_instructions(format!(
                "Nestbolt nests parts on fixed sheets for laser, CNC and fabric cutting. Local, no account, no API key. \
                 1) import_parts with SVG/DXF or LightBurn paths inside the workspace ({}). \
                 2) nest with the library_path, a request (parts by id with quantities, sheets in mm, \
                 spacing_mm) and time_budget_s. 3) Use the returned SVG/DXF or preserving LBRN2 files, \
                 quote_layout for cut lengths/pierces/costing, or export_offcut to save leftover remnants \
                 on the SHEET layer for future jobs. To add parts to an earlier layout, call nest again with \
                 keep_layout_path set to its layout.json and quantities that include the kept copies. \
                 validate_layout and export_layout work on layout files; \
                 estimate_sheets gives a lower bound only. Lengths are millimetres. Results always pass an independent geometry check.",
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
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
