#[cfg(windows)]
mod explorer;
mod quick;

use std::{
    fs,
    io::{IsTerminal, Write},
    path::PathBuf,
};

use anyhow::{Context, Result, ensure};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum, ValueHint};
use nestbolt_core::{Units, inspect_json};
use quick::{ImportArgs, OutDir, Run, Source, load_library, load_request, note};

#[derive(Parser)]
#[command(name = "nestbolt", version, about = "Nestbolt fixed-sheet nesting")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

// Parsed once per run, so its size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum Command {
    /// Import SVG/DXF outlines or one editable LightBurn project into a library (mm).
    Import {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[command(flatten)]
        options: ImportArgs,
    },
    /// Nest drawings on sheets, and write the layout and one SVG and DXF per sheet.
    ///
    /// The run folder also holds the library, request and report, so `quote` and
    /// `offcut` need only its name, and `export` that and a new --out-dir.
    ///
    /// When every part is to be placed (the default), small parts may go inside the
    /// holes of larger ones that they may turn with: under a larger part with free
    /// rotation, only small parts with free rotation. The search puts none in holes with
    /// --fill or another fill mode, none in kept parts, and none with --common-line
    /// unless --common-line-part-in-hole is given. See `parts_in_holes` in report.json.
    #[command(after_help = "Examples:
  nestbolt nest parts.svg --sheet 600x400
  nestbolt nest lid.dxf base.dxf --sheet 24x12in --spacing 2 --quantity 4 --seconds 30
  nestbolt nest tag.svg --sheet 300x300 --fill
  nestbolt nest --library library.json --request request.json --out-dir run")]
    Nest {
        #[command(flatten)]
        source: Source,
        /// A new folder for the results [default: the drawing's name and -nested].
        #[arg(long, value_hint = ValueHint::DirPath)]
        out_dir: Option<PathBuf>,
        /// How long to search.
        #[arg(long, default_value_t = 60.0)]
        seconds: f64,
        /// Searches to run at the same time, each on a processor thread with a seed of its
        /// own; the best layout is kept [default: half the threads, at most 4; 1 with
        /// --repeatable].
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=64))]
        threads: Option<u32>,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Write splines and ellipses in the DXF files as circular arcs and lines, within
        /// 0.01 mm, for software that cannot read them.
        #[arg(long)]
        dxf_arcs: bool,
        /// Write the DXF files in inches, for software that does not read their unit.
        #[arg(long)]
        dxf_inches: bool,
        /// Draw sheet boundaries in exports (in their own group/layer).
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        sheet_outline: Option<bool>,
        /// Use a repeatable work budget instead of wall-clock time: the same
        /// inputs, budget and seed give the same layout.
        #[arg(long)]
        repeatable: bool,
        /// Try a quick conservative initial layout, then improve it; off by default.
        #[arg(long)]
        quick_start: bool,
        /// Move each plain sheet's layout toward the chosen bottom corner after nesting.
        #[arg(long, value_parser = ["none", "bottom-left", "bottom-right"])]
        anchor: Option<String>,
        /// Keep the placements of this layout JSON where they are and nest the
        /// remaining copies around them, on its sheets first.
        #[arg(long, conflicts_with = "anchor")]
        keep: Option<PathBuf>,
        /// Sheets of the --keep layout that are already cut, such as sheet-0. Only these stay
        /// as they are: nothing is added to them, and the other sheets are nested again.
        #[arg(long, value_delimiter = ',', requires = "keep")]
        cut_sheets: Vec<String>,
        /// Real-time limit for a repeatable budget (default: --seconds). On a
        /// machine slower than the reference PC, allow more so the work finishes.
        #[arg(long, requires = "repeatable")]
        time_limit: Option<f64>,
        /// Add shared straight toolpaths on COMMON; spacing = kerf (0 with --tool-paths).
        #[arg(long)]
        common_line: bool,
        /// Reward shared cutting length during placement; off by default.
        #[arg(long, requires = "common_line")]
        common_line_bonus: bool,
        /// With --common-line, let parts go inside holes as they may without it, with kerf
        /// clearance. Only outer edges can share cuts.
        #[arg(long, requires = "common_line")]
        common_line_part_in_hole: bool,
        /// The drawn lines are already the tool paths (kerf built in): parts may
        /// touch, shared edges are cut once on the drawn line and left out of CUT.
        #[arg(long, requires = "common_line", conflicts_with = "kerf")]
        tool_paths: bool,
        /// Physical kerf in mm; common-line needs at least 0.05, leads need > 0.
        #[arg(long)]
        kerf: Option<f64>,
        /// Reserve leads and export contour starts plus a LEADIN review layer.
        #[arg(long, requires = "kerf")]
        lead_in: bool,
        #[arg(long, requires = "lead_in", default_value_t = 3.0)]
        lead_length: f64,
        #[arg(long, requires = "lead_in", default_value = "line", value_parser = ["line", "arc"])]
        lead_style: String,
        #[arg(long, requires = "lead_in", default_value_t = 45.0)]
        lead_outer_angle: f64,
        #[arg(long, requires = "lead_in", default_value_t = 90.0)]
        lead_hole_angle: f64,
        #[command(flatten)]
        offcut_line: OffcutLine,
        #[command(flatten)]
        skeleton_cuts: SkeletonCuts,
    },
    /// Write per-sheet SVG/DXF or preserving .lbrn2 files for an existing layout.
    Export {
        #[command(flatten)]
        run: Run,
        /// Write splines and ellipses in the DXF files as circular arcs and lines, within
        /// 0.01 mm, for software that cannot read them.
        #[arg(long)]
        dxf_arcs: bool,
        /// Write the DXF files in inches, for software that does not read their unit.
        #[arg(long)]
        dxf_inches: bool,
        #[arg(long, value_hint = ValueHint::DirPath)]
        out_dir: PathBuf,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        sheet_outline: Option<bool>,
        #[command(flatten)]
        offcut_line: OffcutLine,
        #[command(flatten)]
        skeleton_cuts: SkeletonCuts,
    },
    /// Extract reusable rectangular or true-shape offcut remnants on the SHEET layer.
    Offcut {
        #[command(flatten)]
        run: Run,
        /// Where to write them [default: offcuts, inside the run folder].
        #[arg(long, value_hint = ValueHint::DirPath)]
        out_dir: Option<PathBuf>,
        /// Extract only this sheet id; omit to check every sheet in the layout.
        #[arg(long)]
        sheet: Option<String>,
        /// Straight guillotine slab (`rectangular`) or true-shape subtraction (`exact`).
        #[arg(long, value_enum, default_value_t = CliOffcutMode::Rectangular)]
        mode: CliOffcutMode,
        /// Discard fragments smaller than this area in mm².
        #[arg(long, default_value_t = 2500.0)]
        min_area: f64,
        /// Discard thin slivers whose bounding-box width or height is below this limit in mm.
        #[arg(long, default_value_t = 25.0)]
        min_dimension: f64,
        /// Export format: both SVG and DXF, or one of them.
        #[arg(long, default_value = "both", value_parser = ["both", "svg", "dxf"])]
        format: String,
        #[command(flatten)]
        offcut_line: OffcutLine,
        #[command(flatten)]
        skeleton_cuts: SkeletonCuts,
    },
    /// Compute exact curve cut lengths, pierces, offcut area and optional shop job quote.
    Quote {
        #[command(flatten)]
        run: Run,
        /// Default cost per full sheet.
        #[arg(long)]
        sheet_cost: Option<f64>,
        /// Cost of one stock instead, by its id in the request (repeatable): a leftover that is
        /// already paid for is leftover=0 when the request's sheet has "id": "leftover".
        #[arg(long = "stock-cost", value_name = "ID=COST", value_parser = stock_cost)]
        stock_costs: Vec<(String, f64)>,
        /// Alternative material cost per square metre of full sheet area.
        #[arg(long)]
        material_cost_per_m2: Option<f64>,
        /// Credit reusable trailing offcut area proportionally against material cost.
        #[arg(long)]
        credit_offcut: bool,
        /// Cutting speed in mm/min (for example 1200 for laser plywood).
        #[arg(long)]
        cut_speed: Option<f64>,
        /// Speed along score and engraving lines in mm/min; without it, their time is left out.
        #[arg(long)]
        mark_speed: Option<f64>,
        /// Passes along every cut, each with its own pierce [default: 1].
        #[arg(long)]
        passes: Option<u32>,
        /// Dwell / pierce seconds per closed contour.
        #[arg(long, default_value_t = 0.0)]
        pierce_seconds: f64,
        /// Hourly machine and operator rate.
        #[arg(long)]
        machine_rate: Option<f64>,
        /// Fixed setup fee per job.
        #[arg(long, default_value_t = 0.0)]
        setup_cost: f64,
        /// Currency code or symbol (default USD).
        #[arg(long)]
        currency: Option<String>,
        /// The run folder of an earlier layout of this order: also give what changed since, at the
        /// same prices.
        #[arg(long, value_name = "RUN", value_hint = ValueHint::DirPath)]
        since: Option<PathBuf>,
        /// What one sheet of that earlier layout cost, by its id there (repeatable), when the
        /// prices of this one do not say.
        #[arg(long = "since-stock-cost", value_name = "ID=COST", value_parser = stock_cost, requires = "since")]
        since_stock_costs: Vec<(String, f64)>,
        #[command(flatten)]
        offcut_line: OffcutLine,
        #[command(flatten)]
        skeleton_cuts: SkeletonCuts,
        /// Output format: json, csv or markdown.
        #[arg(long, default_value = "json", value_parser = ["json", "csv", "markdown"])]
        format: String,
    },
    /// Send an exported .lbrn2, .svg or .dxf sheet to a local LightBurn 2.2+ REST API.
    LightburnSend {
        /// File to send (.lbrn2, .svg or .dxf); omit when using --status.
        #[arg(long, required_unless_present = "status")]
        file: Option<PathBuf>,
        /// Merge into the open project (`upload`) or replace it (`open`).
        #[arg(long, value_enum, default_value_t = CliLightburnMode::Upload)]
        mode: CliLightburnMode,
        /// Host running LightBurn's REST API (loopback only unless --allow-lan is set).
        #[arg(long, default_value = nestbolt_core::lightburn_api::DEFAULT_HOST)]
        host: String,
        #[arg(long, default_value_t = nestbolt_core::lightburn_api::DEFAULT_PORT)]
        port: u16,
        /// Allow connecting to a non-loopback LAN host.
        #[arg(long)]
        allow_lan: bool,
        /// Only check GET /api/status without sending a file.
        #[arg(long)]
        status: bool,
    },
    /// Native strip-parity diagnostic using pinned Sparrow, timed rather than fixed-work.
    Strip {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=300))]
        seconds: u64,
    },
    /// Timed fixed-sheet search: repacking warm start, then Sparrow-style sheet
    /// removal and last-sheet compression. Wall-clock, not repeatable.
    Sheets {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, default_value_t = 60.0)]
        seconds: f64,
        #[arg(long, default_value_t = 0.1)]
        warm_fraction: f64,
        #[arg(long, default_value_t = 0.25)]
        compress_fraction: f64,
        #[arg(long, default_value_t = 12)]
        window: usize,
        /// Use a repeatable work budget instead of wall-clock time.
        #[arg(long)]
        repeatable: bool,
        /// Try a quick conservative initial layout before improving it.
        #[arg(long)]
        quick_start: bool,
        /// Real-time limit for a repeatable budget (default: --seconds).
        #[arg(long, requires = "repeatable")]
        time_limit: Option<f64>,
    },
    /// Compact an existing valid layout with bounded translation sweeps.
    Compact {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        layout: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 2)]
        sweeps: u32,
        #[arg(long)]
        max_checks: Option<u64>,
        #[arg(long)]
        relocate: bool,
    },
    /// Improve a polygon job using an explicit deterministic number of repacking passes.
    Improve {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, default_value_t = 4)]
        passes: u32,
        #[arg(long, default_value_t = 64)]
        samples: u32,
        #[arg(long, default_value_t = 4)]
        free_rotations: u32,
        /// Deterministic collision-query limit shared by all search passes.
        #[arg(long)]
        max_checks: Option<u64>,
        /// Cooperative safety deadline; returns the last completed valid layout.
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..=300_000))]
        timeout_ms: Option<u64>,
    },
    /// Build a first conservative sheet layout, optionally refining each placement.
    Construct {
        #[arg(long)]
        job: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        seed: u64,
        #[arg(long, default_value_t = 64)]
        samples: u32,
        #[arg(long, default_value_t = 4)]
        free_rotations: u32,
        #[arg(long)]
        refine: bool,
        #[arg(long, requires = "refine")]
        contacts: bool,
    },
    /// Check a polygon job, or a library/request including cutting allowances.
    Validate {
        #[arg(long, required_unless_present = "library", conflicts_with = "library")]
        job: Option<PathBuf>,
        #[arg(long, requires = "request", conflicts_with = "job")]
        library: Option<PathBuf>,
        #[arg(long, requires = "library", conflicts_with = "job")]
        request: Option<PathBuf>,
        #[arg(long)]
        layout: PathBuf,
    },
    /// Independently check a Sparrow strip layout against its original input.
    ValidateSparrow {
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        layout: PathBuf,
        #[arg(long, value_enum)]
        units: InputUnits,
    },
    /// Inspect an upstream jagua-rs BPP JSON job (does not solve it).
    Inspect {
        #[arg(short, long)]
        input: PathBuf,
        /// Explicit coordinate units; the input format does not specify them.
        #[arg(long, value_enum)]
        units: InputUnits,
    },
    /// Print a shell completion script on standard output.
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum InputUnits {
    Mm,
    Inch,
    Unitless,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliOffcutMode {
    Rectangular,
    Exact,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliLightburnMode {
    Upload,
    Open,
}

impl From<InputUnits> for Units {
    fn from(value: InputUnits) -> Self {
        match value {
            InputUnits::Mm => Self::Mm,
            InputUnits::Inch => Self::Inch,
            InputUnits::Unitless => Self::Unitless,
        }
    }
}

/// Create a new file; never overwrite a user's existing output.
fn write_new(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("cannot create {} (it may already exist)", path.display()))?;
    file.write_all(bytes)?;
    Ok(())
}

/// The cut that separates a sheet's leftover, for `nest` and for what follows it.
#[derive(clap::Args)]
struct OffcutLine {
    /// Add a cut on layer OFFCUT that separates the unused part of each sheet: one straight
    /// cut, or one that follows the parts in steps. After a nest, for a line other than the
    /// run's own; `offcut` and `quote` then go by that line.
    #[arg(long, value_name = "SHAPE", value_parser = ["straight", "stepped"])]
    offcut_line: Option<String>,
    /// Distance of that cut from the parts in mm, at least the part spacing and the kerf
    /// [default: 5].
    #[arg(long, value_name = "MM", requires = "offcut_line")]
    offcut_gap: Option<f64>,
}

impl OffcutLine {
    fn apply(self, request: &mut nestbolt_core::project::Request) {
        use nestbolt_core::offcut_line::{Options, Shape};
        let Some(shape) = self.offcut_line else {
            return;
        };
        request.offcut_line = Some(Options {
            shape: if shape == "stepped" {
                Shape::Stepped
            } else {
                Shape::Straight
            },
            gap_mm: self.offcut_gap.unwrap_or(Options::default().gap_mm),
        });
    }
}

/// Cuts that break up the scrap between the parts, for `nest` and for what follows it.
#[derive(clap::Args)]
struct SkeletonCuts {
    /// Add straight cuts on layer SKELETON that divide the scrap of each sheet into this many
    /// pieces, 2 to 50, so that it can be lifted off. After a nest, for cuts other than the
    /// run's own; `offcut` and `quote` then go by those.
    #[arg(long, value_name = "PIECES")]
    skeleton_cuts: Option<u32>,
    /// Direction of those cuts on the sheet, which has its height upwards [default: as the run
    /// has it, or horizontal].
    #[arg(long, value_name = "DIRECTION", value_parser = ["horizontal", "vertical"])]
    skeleton_direction: Option<String>,
    /// Width of your cut (kerf) in mm, 0.05 to 20: those cuts end three quarters of it before the
    /// parts. A real cut more than 1.5 times as wide goes into the parts, a much narrower one
    /// leaves the scrap in one piece [default: as the run has it, or the kerf of its leads or
    /// common lines, or 0.3].
    #[arg(long, value_name = "MM")]
    skeleton_kerf: Option<f64>,
}

impl SkeletonCuts {
    fn apply(self, request: &mut nestbolt_core::project::Request) -> Result<()> {
        use nestbolt_core::skeleton_cuts::{Change, Direction};
        if self.skeleton_cuts.is_none() {
            if self.skeleton_direction.is_none() && self.skeleton_kerf.is_none() {
                return Ok(());
            }
            ensure!(
                request.skeleton_cuts.is_some(),
                "--skeleton-direction and --skeleton-kerf change cuts that are there; add --skeleton-cuts with the number of pieces"
            );
        }
        let change = Change {
            direction: self.skeleton_direction.map(|d| match d.as_str() {
                "vertical" => Direction::Vertical,
                _ => Direction::Horizontal,
            }),
            pieces: self.skeleton_cuts,
            kerf_mm: self.skeleton_kerf,
        };
        request.skeleton_cuts = Some(change.of(request.skeleton_cuts));
        Ok(())
    }
}

fn write_files(
    exports: Vec<nestbolt_core::project::ExportFile>,
    out_dir: &std::path::Path,
) -> Result<Vec<String>> {
    let mut written = vec![];
    for file in exports {
        let path = out_dir.join(file.name);
        write_new(&path, file.text.as_bytes())?;
        written.push(path.display().to_string());
    }
    Ok(written)
}

/// Marks every path argument of `cmd` and its subcommands as a file path. The bash script
/// that clap_complete generates splits other path completions at spaces.
fn hint_paths_as_files(cmd: clap::Command) -> clap::Command {
    cmd.mut_args(|arg| {
        if arg.get_value_hint() == ValueHint::AnyPath {
            arg.value_hint(ValueHint::FilePath)
        } else {
            arg
        }
    })
    .mut_subcommands(hint_paths_as_files)
}

/// One `--stock-cost ID=COST`. The core checks that the cost is not negative.
fn stock_cost(text: &str) -> Result<(String, f64), String> {
    text.rsplit_once('=')
        .and_then(|(id, cost)| Some((id.to_owned(), cost.parse().ok()?)))
        .filter(|(id, _)| !id.is_empty())
        .ok_or_else(|| "give a stock id and its cost, like leftover=0".into())
}

/// Windows gives the first thread 1 MB, which an unoptimised build fills with the
/// options alone.
fn main() -> Result<()> {
    let command = std::thread::Builder::new().stack_size(8 << 20).spawn(run)?;
    command
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn run() -> Result<()> {
    #[cfg(windows)]
    if explorer::started_it() && Cli::try_parse().is_err() {
        explorer::explain();
        return Ok(());
    }
    let Cli { command } = Cli::parse();
    match command {
        Command::Import {
            inputs,
            output,
            options,
        } => {
            let library = options.import(&quick::named_files(inputs)?)?;
            write_new(&output, serde_json::to_string_pretty(&library)?.as_bytes())?;
            let summary: Vec<_> = library
                .parts
                .iter()
                .map(|p| {
                    serde_json::json!({"id": p.id, "label": p.label, "source": p.source, "area_mm2": p.area_mm2,
                    "bounds_mm": p.bounds_mm, "holes": p.hole_count()})
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"library": output, "parts": summary,
                    "warnings": quick::import_messages(&library),"imports":library.imports,
                    "lightburn": library.lightburn.as_ref().map(|p| p.summary()),
                    "sheet_outlines": library.sheet_outlines.iter().map(|s| serde_json::json!({
                        "id":s.id,"source":s.source,"width_mm":s.width_mm,"height_mm":s.height_mm,
                        "origin_mm":s.origin_mm,"tolerance_mm":s.tolerance_mm})).collect::<Vec<_>>()})
                )?
            );
        }
        Command::Nest {
            source,
            out_dir,
            seconds,
            threads,
            seed,
            dxf_arcs,
            dxf_inches,
            sheet_outline,
            repeatable,
            quick_start,
            anchor,
            keep,
            cut_sheets,
            time_limit,
            common_line,
            common_line_bonus,
            common_line_part_in_hole,
            tool_paths,
            kerf,
            lead_in,
            lead_length,
            lead_style,
            lead_outer_angle,
            lead_hole_angle,
            offcut_line,
            skeleton_cuts,
        } => {
            let library_path = source.library().map(PathBuf::from);
            let fills = source.fills();
            let by_flags = source.by_flags();
            let (library, library_text, mut request, name, left_out) = source.open()?;
            request.quick_start |= quick_start;
            request.dxf_arcs |= dxf_arcs;
            request.dxf_inches |= dxf_inches;
            offcut_line.apply(&mut request);
            skeleton_cuts.apply(&mut request)?;
            if let Some(keep) = keep {
                ensure!(
                    request.keep.is_none(),
                    "--keep and the request's keep field both name placements to keep; use one"
                );
                let layout = serde_json::from_slice(
                    &fs::read(&keep).with_context(|| format!("cannot read {}", keep.display()))?,
                )
                .context("invalid --keep layout JSON")?;
                if cut_sheets.is_empty() {
                    request.keep = Some(layout);
                } else {
                    request.keep_cut_sheets(layout, cut_sheets)?;
                }
            }
            if let Some(anchor) = anchor {
                request.placement_anchor =
                    serde_json::from_value(serde_json::Value::String(anchor))?;
            }
            if common_line {
                request.common_line = Some(nestbolt_core::common_line::Options {
                    kerf_mm: if tool_paths {
                        0.0
                    } else {
                        kerf.context("--common-line requires --kerf, or --tool-paths")?
                    },
                    search_bonus: common_line_bonus,
                    allow_part_in_hole: common_line_part_in_hole,
                    tool_paths,
                });
            }
            if lead_in {
                request.lead_in = Some(nestbolt_core::lead_in::Options {
                    kerf_mm: kerf.context("--lead-in requires --kerf")?,
                    length_mm: lead_length,
                    style: if lead_style == "arc" {
                        nestbolt_core::lead_in::Style::Arc
                    } else {
                        nestbolt_core::lead_in::Style::Line
                    },
                    outer_angle_degrees: lead_outer_angle,
                    hole_angle_degrees: lead_hole_angle,
                });
            }
            if let (Some(cuts), Some(kerf), false) =
                (&mut request.skeleton_cuts, kerf, common_line || lead_in)
            {
                let own = *cuts.kerf_mm.get_or_insert(kerf);
                ensure!(
                    (own - kerf).abs() < 1e-9,
                    "--kerf and the kerf of the skeleton cuts ({own}) must be the same width of cut"
                );
            }
            ensure!(
                kerf.is_none() || common_line || lead_in || request.skeleton_cuts.is_some(),
                "--kerf requires --common-line, --lead-in or --skeleton-cuts"
            );
            let prepared = request.prepare(&library)?;
            let job = &prepared.job;
            let folder = OutDir::new(out_dir, &name, library_path.as_deref())?;
            let out_dir = &folder.path;
            let searches = match threads {
                Some(n) => {
                    nestbolt_core::project::limit_threads(n as usize);
                    n as usize
                }
                None if repeatable => 1,
                None => prepared.default_searches(),
            };
            let began = std::time::Instant::now();
            let mut checking = None;
            let (result, cutting) = prepared
                .optimize_best(
                    nestbolt_core::sheets::Options {
                        seconds,
                        seed,
                        timing: if repeatable {
                            nestbolt_core::clock::Timing::Work
                        } else {
                            nestbolt_core::clock::Timing::Wall
                        },
                        time_limit,
                        ..Default::default()
                    },
                    searches,
                    |p| {
                        let leads = p.stage == nestbolt_core::sheets::LEADS_STAGE;
                        if leads {
                            checking = Some(std::time::Instant::now());
                        }
                        note(&serde_json::json!(p), || {
                            if leads {
                                return format!("{:6.1} s  checking the leads", p.elapsed_seconds);
                            }
                            format!(
                                "{:6.1} s  {} sheet{}, {:.3} sheets of material",
                                p.elapsed_seconds,
                                p.sheets,
                                if p.sheets == 1 { "" } else { "s" },
                                p.material
                            )
                        })
                    },
                )
                .inspect_err(|_| folder.abandon())?;
            let lead_time_note = nestbolt_core::project::lead_time_note(
                checking.map(|since| since.elapsed().as_secs_f64()),
                began.elapsed().as_secs_f64(),
                time_limit.unwrap_or(seconds),
            );
            if fills && result.layout.placements.is_empty() {
                folder.abandon();
                let id = &job.parts[0].id;
                let part = library.parts.iter().find(|p| p.id == *id);
                let [x0, y0, x1, y1] = part.context("the part to fill with")?.bounds_mm;
                anyhow::bail!(
                    "not one copy of {id} fits on the sheet inside its margins; it is {:.1} × {:.1} mm",
                    x1 - x0,
                    y1 - y0
                );
            }
            ensure!(
                result.validation.valid,
                "result failed independent validation"
            );
            let mut left_out_note = library.left_out_note(&left_out);
            if by_flags && !left_out.is_empty() {
                left_out_note += " For one of each, add --quantity 1.";
            }
            let skipped = library.skipped_at_import();
            let undefined = library.undefined_blocks();
            let summary = nestbolt_core::project::outcome_as_cut(job, &result.layout, &cutting)
                + &nestbolt_core::project::skipped_at_import_note(&skipped)
                + &nestbolt_core::project::undefined_blocks_note(&undefined)
                + &left_out_note
                + &nestbolt_core::project::same_sheets_note(&result.layout, &request.cut_sheets)
                + &request.cut_sheets_note();
            if !folder.has_library {
                write_new(&out_dir.join("library.json"), library_text.as_bytes())?;
            }
            write_new(
                &out_dir.join("job.json"),
                serde_json::to_string_pretty(&job)?.as_bytes(),
            )?;
            write_new(
                &out_dir.join("request.json"),
                serde_json::to_string_pretty(&request)?.as_bytes(),
            )?;
            write_new(
                &out_dir.join("layout.json"),
                serde_json::to_string_pretty(&result.layout)?.as_bytes(),
            )?;
            let found = (&prepared, &result.layout, &cutting);
            let files = library.export_nested(&request, found, None, sheet_outline)?;
            let files = write_files(files, out_dir)?;
            let names = files
                .iter()
                .filter_map(|f| std::path::Path::new(f).file_name())
                .map(|f| f.to_string_lossy().into_owned())
                .collect();
            let engraving = library.engraving(&request, &result.layout);
            let mut report = nestbolt_core::project::NestReport::new(result, seconds, names);
            report.searches = searches as u32;
            report.validation.metrics = cutting.as_cut().metrics;
            report.common_line = cutting.common_line;
            report.lead_in = cutting.lead_in;
            report.offcut_lines = cutting.offcut_lines;
            report.skeleton_cuts = cutting.skeleton_cuts;
            report.placement_anchor = cutting.placement_anchor;
            report.guessed_sizes = library.guessed_sizes(&request);
            report.left_out = left_out;
            report.skipped_at_import = skipped;
            report.undefined_blocks = undefined;
            let summary = summary
                + &nestbolt_core::offcut_line::note(
                    report.offcut_lines.as_deref().unwrap_or_default(),
                    &request.cut_sheets,
                )
                + &nestbolt_core::skeleton_cuts::note(
                    report.skeleton_cuts.as_ref(),
                    &request.cut_sheets,
                )
                + &nestbolt_core::project::guessed_sizes_note(&report.guessed_sizes)
                + &engraving.as_ref().map(|e| e.note()).unwrap_or_default()
                + &lead_time_note;
            report.engraving = engraving;
            write_new(
                &out_dir.join("report.json"),
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            // The report is for programs; a person reads the summary.
            if !std::io::stdout().is_terminal() {
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
            note(
                &serde_json::json!({"stage": "done", "out_dir": out_dir, "summary": summary}),
                || {
                    format!(
                        "{summary}\nIn {}: {} and report.json",
                        out_dir.display(),
                        report.files.join(", ")
                    )
                },
            );
        }
        Command::Export {
            run,
            out_dir,
            dxf_arcs,
            dxf_inches,
            sheet_outline,
            offcut_line,
            skeleton_cuts,
        } => {
            let (library, mut request, layout) = run.open()?;
            request.dxf_arcs |= dxf_arcs;
            request.dxf_inches |= dxf_inches;
            offcut_line.apply(&mut request);
            skeleton_cuts.apply(&mut request)?;
            let (job, _) = request.job(&library)?;
            let report = nestbolt_validator::job::validate(&job, &layout)?;
            ensure!(
                report.valid,
                "the layout does not satisfy the request: {:?}",
                report.violations
            );
            fs::create_dir_all(&out_dir)?;
            let files = library.export_files(&request, &layout, None, sheet_outline)?;
            let files = write_files(files, &out_dir)?;
            let cutting = request.cutting_report(&library, &layout)?;
            if let Some(lines) = cutting.offcut_lines {
                let told = nestbolt_core::offcut_line::note(&lines, &request.cut_sheets);
                note(
                    &serde_json::json!({"offcut_lines": lines, "summary": told.trim()}),
                    || told.trim().to_owned(),
                );
            }
            if let Some(plan) = cutting.skeleton_cuts {
                let told = nestbolt_core::skeleton_cuts::note(Some(&plan), &request.cut_sheets);
                note(
                    &serde_json::json!({"skeleton_cuts": plan, "summary": told.trim()}),
                    || told.trim().to_owned(),
                );
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({"files": files}))?
            );
        }
        Command::Offcut {
            run,
            out_dir,
            sheet,
            mode,
            min_area,
            min_dimension,
            format,
            offcut_line,
            skeleton_cuts,
        } => {
            let (library, mut request, layout) = run.open()?;
            offcut_line.apply(&mut request);
            skeleton_cuts.apply(&mut request)?;
            let report = nestbolt_core::offcut::for_request(
                &request,
                &library,
                &layout,
                sheet.as_deref(),
                nestbolt_core::offcut::Options {
                    mode: match mode {
                        CliOffcutMode::Rectangular => {
                            nestbolt_core::offcut::OffcutMode::Rectangular
                        }
                        CliOffcutMode::Exact => nestbolt_core::offcut::OffcutMode::Exact,
                    },
                    min_area_mm2: min_area,
                    min_dimension_mm: min_dimension,
                },
            )?;
            let out_dir = match (out_dir, run.folder()) {
                (Some(given), _) => given,
                (None, Some(run)) => run.join("offcuts"),
                (None, None) => anyhow::bail!("--out-dir is needed without a run folder"),
            };
            fs::create_dir_all(&out_dir)?;
            let mut files = Vec::new();
            for remnant in &report.remnants {
                if format == "both" || format == "svg" {
                    let path = out_dir.join(format!("{}.svg", remnant.id));
                    write_new(&path, remnant.to_svg()?.as_bytes())?;
                    files.push(path.display().to_string());
                }
                if format == "both" || format == "dxf" {
                    let path = out_dir.join(format!("{}.dxf", remnant.id));
                    let text = if request.dxf_inches {
                        remnant.to_dxf_inches()
                    } else {
                        remnant.to_dxf()
                    };
                    write_new(&path, text?.as_bytes())?;
                    files.push(path.display().to_string());
                }
            }
            write_new(
                &out_dir.join("offcut-report.json"),
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "report": report,
                    "files": files,
                }))?
            );
        }
        Command::Quote {
            run,
            sheet_cost,
            stock_costs,
            material_cost_per_m2,
            credit_offcut,
            cut_speed,
            mark_speed,
            passes,
            pierce_seconds,
            machine_rate,
            setup_cost,
            currency,
            since,
            since_stock_costs,
            offcut_line,
            skeleton_cuts,
            format,
        } => {
            let (library, mut request, layout) = run.open()?;
            offcut_line.apply(&mut request);
            skeleton_cuts.apply(&mut request)?;
            let (job, _) = request.job(&library)?;
            for (id, _) in &stock_costs {
                ensure!(
                    job.stocks.iter().any(|s| s.id == *id),
                    "--stock-cost names unknown stock {id}; this job has {}",
                    job.stocks
                        .iter()
                        .map(|s| s.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            // A remnant is rarely worth a full sheet's price, and the total does not show it.
            if sheet_cost.is_some_and(|cost| cost > 0.0) {
                for stock in job.stocks.iter().filter(|s| {
                    !s.outline.is_empty()
                        && !stock_costs.iter().any(|(id, _)| *id == s.id)
                        && layout.sheets.iter().any(|sheet| sheet.stock_id == s.id)
                }) {
                    let id = &stock.id;
                    note(
                        &serde_json::json!({"warning": "remnant charged as a full sheet", "stock_id": id,
                            "change_with": format!("--stock-cost {id}=0")}),
                        || {
                            format!(
                                "{id} is a remnant and is charged as a full sheet; --stock-cost {id}=0 makes it free"
                            )
                        },
                    );
                }
            }
            if machine_rate.is_some() && mark_speed.is_none() && library.engraves(&layout) {
                note(
                    &serde_json::json!({"warning": "engraving time not included"}),
                    || {
                        "engraving is not timed or priced; give its speed with --mark-speed, or add it with --setup-cost".into()
                    },
                );
            }
            let pricing = nestbolt_core::quote::Pricing {
                sheet_cost,
                stock_costs: stock_costs.into_iter().collect(),
                material_cost_per_m2,
                credit_offcut,
                cut_speed_mm_per_min: cut_speed,
                mark_speed_mm_per_min: mark_speed,
                passes,
                pierce_seconds,
                machine_rate_per_hour: machine_rate,
                setup_cost,
                currency,
            };
            let mut quote =
                nestbolt_core::quote::for_request(&request, &library, &layout, &pricing)?;
            if let Some(folder) = since {
                let (old_library, old_request, old_layout) = Run::from(folder).open()?;
                let before = nestbolt_core::quote::for_earlier(
                    &old_request,
                    &old_library,
                    &old_layout,
                    (&request, &library),
                    &pricing,
                    &since_stock_costs.into_iter().collect(),
                )
                .context("cannot quote the earlier layout")?;
                quote = quote.since(&before);
            }
            for warning in &quote.warnings {
                // The core's sentence can't name an option of this program.
                if quote.cut_uncounted && warning.starts_with("The cut length") {
                    note(
                        &serde_json::json!({"warning": warning, "change_with": "--cut-speed MM_PER_MIN"}),
                        || format!("{warning} (--cut-speed)"),
                    );
                } else {
                    note(&serde_json::json!({"warning": warning}), || warning.clone());
                }
            }
            match format.as_str() {
                "csv" => print!("{}", quote.to_csv()),
                "markdown" => print!("{}", quote.to_markdown()),
                _ => println!("{}", serde_json::to_string_pretty(&quote)?),
            }
        }
        Command::LightburnSend {
            file,
            mode,
            host,
            port,
            allow_lan,
            status,
        } => {
            let options = nestbolt_core::lightburn_api::ClientOptions {
                host,
                port,
                allow_lan,
                ..Default::default()
            };
            let token = std::env::var("LIGHTBURN_API_TOKEN")
                .context("set LIGHTBURN_API_TOKEN to a current paired token (see docs/LBRN2.md)")?;
            let response = if status {
                nestbolt_core::lightburn_api::status(&options, &token)?
            } else {
                let path = file.context("--file is required unless --status is set")?;
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .context("invalid file name")?;
                let bytes =
                    fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
                let send_mode = match mode {
                    CliLightburnMode::Upload => nestbolt_core::lightburn_api::SendMode::Upload,
                    CliLightburnMode::Open => nestbolt_core::lightburn_api::SendMode::Open,
                };
                nestbolt_core::lightburn_api::send_file(&options, &token, send_mode, name, &bytes)?
            };
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::Strip {
            job,
            output,
            seed,
            seconds,
        } => {
            let job = serde_json::from_slice(&fs::read(job)?)?;
            let result = nestbolt_core::strip::optimize(
                &job,
                nestbolt_core::strip::Options { seconds, seed },
                |p| {
                    eprintln!(
                        "{}",
                        serde_json::to_string(p).expect("finite strip progress")
                    )
                },
            )?;
            ensure!(
                result.validation.valid,
                "strip result failed independent validation"
            );
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?;
            file.write_all(serde_json::to_string_pretty(&result.layout)?.as_bytes())?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::Sheets {
            job,
            output,
            seed,
            seconds,
            warm_fraction,
            compress_fraction,
            window,
            repeatable,
            quick_start,
            time_limit,
        } => {
            let job = serde_json::from_slice(&fs::read(&job)?)?;
            let result = nestbolt_core::sheets::optimize(
                &job,
                nestbolt_core::sheets::Options {
                    seconds,
                    seed,
                    quick_start,
                    warm_fraction,
                    compress_fraction,
                    window,
                    timing: if repeatable {
                        nestbolt_core::clock::Timing::Work
                    } else {
                        nestbolt_core::clock::Timing::Wall
                    },
                    time_limit,
                    ..Default::default()
                },
                |p, _| {
                    eprintln!(
                        "{}",
                        serde_json::to_string(p).expect("finite sheet progress")
                    )
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            ensure!(
                result.validation.valid,
                "sheet result failed independent validation"
            );
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)?;
            file.write_all(serde_json::to_string_pretty(&result.layout)?.as_bytes())?;
        }
        Command::Compact {
            job,
            layout,
            output,
            sweeps,
            max_checks,
            relocate,
        } => {
            let job = serde_json::from_slice(&fs::read(job)?)?;
            let source = serde_json::from_slice(&fs::read(layout)?)?;
            let prepared = nestbolt_core::construct::PreparedJob::new(&job)?;
            let mut control = nestbolt_core::control::Control::new(max_checks, None);
            let construction = if relocate {
                prepared.compact_with_relocation(
                    &source,
                    sweeps,
                    nestbolt_core::construct::Options::default(),
                    &mut control,
                )?
            } else {
                prepared.compact_controlled(&source, sweeps, &mut control)?
            };
            let validation = nestbolt_validator::job::validate(&job, &construction.layout)?;
            ensure!(
                validation.valid,
                "compacted layout failed independent validation"
            );
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"construction": construction, "validation": validation})
                )?
            );
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?;
            file.write_all(serde_json::to_string_pretty(&construction.layout)?.as_bytes())?;
        }
        Command::Improve {
            job,
            output,
            seed,
            passes,
            samples,
            free_rotations,
            max_checks,
            timeout_ms,
        } => {
            let job = serde_json::from_slice(&fs::read(&job)?)?;
            use nestbolt_core::control::{Control, StopReason};
            let started = std::time::Instant::now();
            let mut deadline = || {
                timeout_ms
                    .filter(|&limit| started.elapsed().as_millis() >= u128::from(limit))
                    .map(|_| StopReason::Deadline)
            };
            let mut control = Control::new(
                max_checks,
                if timeout_ms.is_some() {
                    Some(&mut deadline)
                } else {
                    None
                },
            );
            let construct = nestbolt_core::construct::Options {
                seed,
                random_samples: samples,
                free_rotations,
            };
            let result = nestbolt_core::optimize::optimize_controlled(
                &job,
                nestbolt_core::optimize::Options { construct, passes },
                &mut control,
                |progress| {
                    eprintln!(
                        "{}",
                        serde_json::to_string(progress).expect("finite search progress")
                    )
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            if !result.best.complete && result.stopped.is_none() {
                let prepared =
                    nestbolt_core::construct::PreparedJob::new_controlled(&job, &mut control)?;
                prepared.ensure_parts_fit_controlled(construct, &mut control)?;
            }
            ensure!(
                result.best.complete && result.validation.valid,
                "no complete validated layout found in the requested passes"
            );
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)?;
            file.write_all(serde_json::to_string_pretty(&result.best.layout)?.as_bytes())?;
        }
        Command::Construct {
            job,
            output,
            seed,
            samples,
            free_rotations,
            refine,
            contacts,
        } => {
            let job = serde_json::from_slice(
                &fs::read(&job).with_context(|| format!("cannot read {}", job.display()))?,
            )?;
            let options = nestbolt_core::construct::Options {
                seed,
                random_samples: samples,
                free_rotations,
            };
            let prepared = nestbolt_core::construct::PreparedJob::new(&job)?;
            let result = if contacts {
                prepared.construct_with_contacts(options)?
            } else if refine {
                prepared.construct_refined(options)?
            } else {
                prepared.construct(options)?
            };
            let report = nestbolt_validator::job::validate(&job, &result.layout)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"construction":result,"validation":report})
                )?
            );
            if !result.complete {
                prepared.ensure_parts_fit(options)?;
            }
            ensure!(
                result.complete && report.valid,
                "construction incomplete: {} copies unplaced; this does not prove infeasibility",
                result.unplaced
            );
            // Never overwrite a user's existing layout or write an invalid one.
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .with_context(|| format!("cannot create {}", output.display()))?;
            file.write_all(serde_json::to_string_pretty(&result.layout)?.as_bytes())?;
        }
        Command::Validate {
            job,
            library,
            request,
            layout,
        } => {
            if let Some(library) = library {
                let library = load_library(&library)?;
                let request = load_request(&request.context("--library requires --request")?)?;
                let layout = serde_json::from_slice(&fs::read(layout)?)?;
                let report = request.cutting_report(&library, &layout)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                ensure!(
                    report.validation.valid,
                    "layout failed independent validation; see the JSON report"
                );
                return Ok(());
            }
            let job = job.context("provide --job or --library and --request")?;
            let source = fs::read_to_string(&job)
                .with_context(|| format!("cannot read {}", job.display()))?;
            let result = fs::read_to_string(&layout)
                .with_context(|| format!("cannot read {}", layout.display()))?;
            let job = serde_json::from_str::<nestbolt_validator::job::Job>(&source)
                .context("invalid benchmark job JSON")?;
            let layout = serde_json::from_str::<nestbolt_validator::job::Layout>(&result)
                .context("invalid benchmark layout JSON")?;
            let report = nestbolt_validator::job::validate(&job, &layout)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            ensure!(
                report.valid,
                "layout failed independent validation; see the JSON report"
            );
        }
        Command::ValidateSparrow {
            input,
            layout,
            units,
        } => {
            let input_json = fs::read_to_string(&input)
                .with_context(|| format!("cannot read {}", input.display()))?;
            let layout_json = fs::read_to_string(&layout)
                .with_context(|| format!("cannot read {}", layout.display()))?;
            let units = match units {
                InputUnits::Mm => nestbolt_validator::Units::Mm,
                InputUnits::Inch => nestbolt_validator::Units::Inch,
                InputUnits::Unitless => nestbolt_validator::Units::Unitless,
            };
            let report = nestbolt_validator::sparrow::validate(&input_json, &layout_json, units)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            ensure!(
                report.valid,
                "layout failed independent validation; see the JSON report"
            );
        }
        Command::Inspect { input, units } => {
            let json = fs::read_to_string(&input)
                .with_context(|| format!("cannot read {}", input.display()))?;
            let result = inspect_json(&json, units.into())?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::Completions { shell } => {
            let mut cli = hint_paths_as_files(Cli::command());
            let name = cli.get_name().to_owned();
            let mut script = Vec::new();
            clap_complete::generate(shell, &mut cli, name, &mut script);
            std::io::stdout()
                .write_all(&script)
                .context("cannot write the completion script")?;
        }
    }
    Ok(())
}
