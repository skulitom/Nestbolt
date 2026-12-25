mod app;
mod browser;
#[cfg(windows)]
mod explorer;
mod hello;
mod interrupt;
#[cfg(debug_assertions)]
mod pack;
mod quick;
mod server;

use std::{
    ffi::OsString,
    fs,
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::{Context, Result, ensure};
use clap::{ArgGroup, CommandFactory, Parser, Subcommand, ValueEnum, ValueHint};
use nestbolt_core::{
    Units,
    control::{Stop, was_stopped},
    inspect_json,
    project::{
        Draft, Failed, Failure, FailureCode, NotAllPlaced, PaperOptions, Place, papers_note,
        read_file, write_new,
    },
};
use quick::{ImportArgs, OutDir, Papers, Run, Source, note};

/// Not every part has a place, in a layout that was written or without one.
const PARTS_MISSING: u8 = 3;
/// `nest` ended early by hand, with a layout.
const STOPPED: u8 = 4;

const EXIT_CODES: &str = "Exit codes:
  0    done
  1    something is wrong with the input or the settings, or a file cannot be read or written
  2    the command or an option is unknown or missing
  3    not every part has a place: nothing is written, or with --allow-missing the others
  4    `nest` was stopped with Ctrl+C, and its best layout so far is written
  130  stopped before there was a layout, or by a second Ctrl+C: nothing is written

With its output going to a file or a program, a command that prints JSON prints
{\"error\": {\"code\", \"message\", \"file\", \"part\", \"missing\"}} there when it fails.";

#[derive(Parser)]
#[command(
    name = "nestbolt",
    version,
    about = "Nestbolt fixed-sheet nesting",
    after_help = EXIT_CODES
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

// Parsed once per run, so its size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Subcommand)]
enum Command {
    /// Open the Nestbolt app in your browser: it is inside this program and needs no internet.
    ///
    /// Your browser gets it from this program at http://127.0.0.1:16378/, an address that only
    /// this computer can open. Saved projects stay in your browser. The app stops when this
    /// program ends: close its window, or press Ctrl+C.
    App(app::Options),
    /// Import SVG/DXF outlines or one editable LightBurn project into a library (mm).
    ///
    /// A parts list (.csv, .txt, .xlsx or .ods) beside the drawings, or alone, says how many of
    /// each part to cut and adds plain rectangles and discs: a row for each part's name and
    /// quantity, or name, length, width and quantity.
    Import {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[command(flatten)]
        options: ImportArgs,
    },
    /// Nest drawings on sheets, and write the layout, one SVG and DXF per sheet, and a job
    /// sheet to print that shows which piece is which.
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
  nestbolt nest bracket.dxf cut-list.xlsx --sheet 1220x2440 --material birch
  nestbolt nest --library library.json --request request.json --out-dir run

Ctrl+C ends the search early and writes the best layout found so far, with exit code 4;
a second Ctrl+C quits at once. `nestbolt --help` lists the exit codes.")]
    Nest {
        #[command(flatten)]
        source: Source,
        /// A new folder for the results [default: the drawing's name and -nested].
        #[arg(long, value_hint = ValueHint::DirPath)]
        out_dir: Option<PathBuf>,
        /// How long to search, at most 300.
        #[arg(long, default_value_t = 60.0)]
        seconds: f64,
        /// Searches to run at the same time, each on a processor thread with a seed of its
        /// own; the best layout is kept [default: half the threads, at most 4; 1 with
        /// --repeatable].
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=64))]
        threads: Option<u32>,
        #[arg(long, default_value_t = 0)]
        seed: u64,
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
        /// Keep the placements of this run, its folder or its layout.json, where they are
        /// and nest the remaining copies around them, on its sheets first.
        #[arg(long, conflicts_with = "anchor")]
        keep: Option<PathBuf>,
        /// Sheets of the --keep layout that are already cut, such as sheet-0. Only these stay
        /// as they are: nothing is added to them, and the other sheets are nested again.
        #[arg(long, value_delimiter = ',', requires = "keep")]
        cut_sheets: Vec<String>,
        /// Without a place for every part, write the best layout found and its cut files, and list
        /// what is missing in report.json, instead of writing nothing. Parts that fit no sheet are
        /// left out. The exit code is 3 all the same.
        #[arg(long)]
        allow_missing: bool,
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
        papers: Papers,
    },
    /// Write per-sheet SVG/DXF or preserving .lbrn2 files, a job sheet to print and a table of
    /// the parts for an existing layout.
    Export {
        #[command(flatten)]
        run: Run,
        #[arg(long, value_hint = ValueHint::DirPath)]
        out_dir: PathBuf,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        sheet_outline: Option<bool>,
        #[command(flatten)]
        papers: Papers,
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
    /// Check a finished run, a polygon job, or a library/request including cutting allowances.
    #[command(group = ArgGroup::new("checked").required(true).args(["run", "job", "library"]))]
    Validate {
        /// The folder `nest` wrote.
        #[arg(conflicts_with_all = ["request", "layout"])]
        run: Option<PathBuf>,
        #[arg(long, requires = "layout")]
        job: Option<PathBuf>,
        #[arg(long, requires_all = ["request", "layout"])]
        library: Option<PathBuf>,
        #[arg(long, requires = "library")]
        request: Option<PathBuf>,
        #[arg(long)]
        layout: Option<PathBuf>,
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

/// The names of the files that `exports` wrote.
struct Exported {
    cut_files: Vec<String>,
    job_sheet: String,
    parts_table: String,
}

/// Write the cut files, the job sheet and the table of parts.
fn exports(
    library: &nestbolt_core::project::Library,
    request: &nestbolt_core::project::Request,
    layout: &nestbolt_validator::job::Layout,
    out_dir: &Draft,
    sheet_outline: Option<bool>,
    papers: PaperOptions,
) -> Result<Exported> {
    let (cuts, papers) =
        library.export_with_papers(request, layout, None, sheet_outline, papers)?;
    for file in cuts.iter().chain(&papers) {
        out_dir.write(&file.name, file.text.as_bytes())?;
    }
    let [job_sheet, parts_table] = papers.map(|p| p.name);
    Ok(Exported {
        cut_files: cuts.into_iter().map(|f| f.name).collect(),
        job_sheet,
        parts_table,
    })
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

/// A search that was stopped with nothing to keep.
fn nothing_yet() -> anyhow::Error {
    let words = "Stopped before there was a complete layout: nothing was written.";
    Failure::new(FailureCode::Stopped, words).into()
}

/// A failure that the command's own JSON, already printed, describes better.
#[derive(Debug)]
struct SeeReport;

impl std::fmt::Display for SeeReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("layout failed independent validation; see the JSON report")
    }
}

impl std::error::Error for SeeReport {}

/// The commands whose answer is JSON, so that a program finds a failure there too. The
/// measuring commands print what they have even then.
const ANSWERS: [&str; 7] = [
    "import",
    "nest",
    "export",
    "offcut",
    "quote",
    "validate",
    "lightburn-send",
];

/// Say what went wrong: in words on standard error, and as JSON for a program.
fn failed(failure: &Failure, json: bool) {
    match failure.code {
        // Not an error, but what was asked for.
        FailureCode::Stopped => quick::say(&failure.message),
        _ => quick::say(&format!("Error: {}", failure.message)),
    }
    if json {
        let error = failure.clone();
        let _ = quick::print_json(&Failed { error });
    }
}

/// What clap makes of a command line it cannot use, and what it means here.
fn wrong_usage(args: &[OsString], error: &clap::Error, json: bool) -> ExitCode {
    let files = hello::files(args);
    if !error.use_stderr() {
        // --help and --version.
        let _ = error.print();
        return ExitCode::SUCCESS;
    }
    if args.len() < 2 {
        quick::say(&hello::hello());
    } else if files.is_empty() {
        let _ = error.print();
        if json {
            let text = error.render().to_string();
            // Without the usage and the advice for people after it.
            let words = text.split("\n\n").next().unwrap_or_default().trim();
            let words = words.strip_prefix("error: ").unwrap_or(words);
            let error = Failure::new(FailureCode::Usage, words);
            let _ = quick::print_json(&Failed { error });
        }
    } else if files.len() + 1 < args.len()
        || !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
    {
        quick::say(&hello::missing_command(args));
    } else {
        // Dropped on the program's icon, or typed without knowing more.
        match hello::ask(&files, std::io::stdin().lock(), std::io::stderr()) {
            Ok(Some(nest)) => return start(&nest),
            Ok(None) => {}
            Err(error) => {
                failed(&Failure::of(&error), json);
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    #[cfg(windows)]
    if explorer::started_it() {
        return explorer::main(&args);
    }
    // What a double-click runs in a terminal of a Mac, and "Run in terminal" on Linux: the
    // whole path and nothing else.
    if cfg!(unix)
        && args.len() == 1
        && Path::new(&args[0]).is_absolute()
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && app::inside().is_ok_and(|app| app.is_some())
    {
        return app::clicked();
    }
    start(&args)
}

fn start(args: &[OsString]) -> ExitCode {
    let json = args.get(1).is_some_and(|c| ANSWERS.iter().any(|a| c == a))
        && !std::io::stdout().is_terminal();
    let command = match Cli::try_parse_from(args) {
        Ok(cli) => cli.command,
        Err(error) => return wrong_usage(args, &error, json),
    };
    let json = json && !matches!(&command, Command::Quote { format, .. } if format != "json");
    match run(command) {
        Ok(code) => code,
        Err(error) => {
            let mut failure = Failure::of(&error);
            let unplaced = error.downcast_ref::<NotAllPlaced>();
            if let Some(step) = unplaced.and_then(|u| u.next_step("add --allow-missing")) {
                failure.message += &format!(". {step}");
            }
            failed(&failure, json && !error.is::<SeeReport>());
            ExitCode::from(match failure.code {
                FailureCode::Stopped => interrupt::QUIT,
                FailureCode::PartTooLarge
                | FailureCode::PartsMissing
                | FailureCode::NoLayoutInTime => PARTS_MISSING,
                _ => 1,
            })
        }
    }
}

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::App(options) => return app::run(&options),
        Command::Import {
            inputs,
            output,
            options,
        } => {
            let library = options.import(&inputs)?;
            write_new(&output, serde_json::to_string_pretty(&library)?.as_bytes())?;
            let summary: Vec<_> = library
                .parts
                .iter()
                .map(|p| {
                    serde_json::json!({"id": p.id, "source": p.source, "area_mm2": p.area_mm2,
                    "bounds_mm": p.bounds_mm, "holes": p.hole_count()})
                })
                .collect();
            quick::print_json(&serde_json::json!({"library": output, "parts": summary,
                    "warnings": quick::import_messages(&library),"imports":library.imports,
                    "lightburn": library.lightburn.as_ref().map(|p| p.summary()),
                    "sheet_outlines": library.sheet_outlines.iter().map(|s| serde_json::json!({
                        "id":s.id,"source":s.source,"width_mm":s.width_mm,"height_mm":s.height_mm,
                        "origin_mm":s.origin_mm,"tolerance_mm":s.tolerance_mm})).collect::<Vec<_>>()}))?;
        }
        Command::Nest {
            source,
            out_dir,
            seconds,
            threads,
            seed,
            sheet_outline,
            repeatable,
            quick_start,
            anchor,
            keep,
            cut_sheets,
            allow_missing,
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
            papers,
        } => {
            let library_path = source.library().map(PathBuf::from);
            let fills = source.fills();
            let paper_options = papers.options(source.inches());
            let (library, library_text, mut request, name) = source.open()?;
            papers.label(&mut request)?;
            library.labels(&request)?;
            request.quick_start |= quick_start;
            request.allow_missing |= allow_missing;
            if let Some(keep) = keep {
                ensure!(
                    request.keep.is_none(),
                    "--keep and the request's keep field both name placements to keep; use one"
                );
                let keep = match keep.is_dir() {
                    true => keep.join("layout.json"),
                    false => keep,
                };
                let layout = quick::load_json(&keep, "invalid --keep layout JSON")?;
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
            ensure!(
                kerf.is_none() || common_line || lead_in,
                "--kerf requires --common-line or --lead-in"
            );
            let prepared = request.prepare(&library)?;
            let job = &prepared.job;
            let folder = OutDir::new(out_dir, &name, library_path.as_deref())?;
            let searches = match threads {
                Some(n) => {
                    nestbolt_core::project::limit_threads(n as usize);
                    n as usize
                }
                None if repeatable => 1,
                None => prepared.default_searches(),
            };
            let stop = Stop::default();
            // Where the system cannot tell of it, Ctrl+C ends the program as ever.
            let hint = match interrupt::watch(&stop) {
                Ok(()) => " Ctrl+C ends it early and keeps the best layout so far.",
                Err(_) => "",
            };
            if std::io::stderr().is_terminal() {
                quick::say(&format!("Searching for {seconds} s.{hint}"));
            }
            // How much there is of the only roll.
            let rolled = match (&request.sheets[..], &job.stocks[..]) {
                ([sheet], [stock]) if sheet.roll => Some(stock.height),
                _ => None,
            };
            let started = std::time::Instant::now();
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
                        stop: Some(&stop),
                        ..Default::default()
                    },
                    searches,
                    |p| {
                        note(&serde_json::json!(p), || match rolled {
                            Some(length) => format!(
                                "{:6.1} s  {:.2} m of the roll",
                                p.elapsed_seconds,
                                p.material * length / 1000.0
                            ),
                            None => format!(
                                "{:6.1} s  {} sheet{}, {:.3} sheets of material",
                                p.elapsed_seconds,
                                p.sheets,
                                if p.sheets == 1 { "" } else { "s" },
                                p.material
                            ),
                        })
                    },
                )
                .map_err(|error| match was_stopped(&error) {
                    true => nothing_yet(),
                    false => error,
                })?;
            // Pressed from here on, it is too late to change anything.
            let stopped = stop.is_stopped();
            let searched = started.elapsed().as_secs_f64();
            if stopped && result.layout.placements.is_empty() {
                return Err(nothing_yet());
            }
            if fills && result.layout.placements.is_empty() {
                let id = &job.parts[0].id;
                let part = library.parts.iter().find(|p| p.id == *id);
                let [x0, y0, x1, y1] = part.context("the part to fill with")?.bounds_mm;
                let message = format!(
                    "not one copy of {id} fits on the sheet inside its margins; it is {:.1} × {:.1} mm",
                    x1 - x0,
                    y1 - y0
                );
                return Err(Failure::part(FailureCode::PartTooLarge, id, message).into());
            }
            cutting.cuttable()?;
            let job = prepared.job_for(&result.layout)?;
            let summary = nestbolt_core::project::outcome(&job, &result.layout, &result.validation)
                + &nestbolt_core::project::cut_off_note(&cutting.cut_off)
                + &request.cut_sheets_note();
            let out_dir = folder.place.draft()?;
            if !folder.has_library {
                out_dir.write("library.json", library_text.as_bytes())?;
            }
            out_dir.write("job.json", serde_json::to_string_pretty(&job)?.as_bytes())?;
            out_dir.write(
                "request.json",
                serde_json::to_string_pretty(&request)?.as_bytes(),
            )?;
            out_dir.write(
                "layout.json",
                serde_json::to_string_pretty(&result.layout)?.as_bytes(),
            )?;
            let written = exports(
                &library,
                &request,
                &result.layout,
                &out_dir,
                sheet_outline,
                paper_options,
            )?;
            let engraving = library.engraving(&request, &result.layout);
            let labels = library.label_report(&request, &result.layout)?;
            let apart = papers_note(&library, &request, &result.layout, labels.as_ref());
            let mut report =
                nestbolt_core::project::NestReport::new(result, seconds, written.cut_files);
            report.job_sheet = Some(written.job_sheet);
            report.parts_table = Some(written.parts_table);
            report.searches = searches as u32;
            report.common_line = cutting.common_line;
            report.lead_in = cutting.lead_in;
            report.placement_anchor = cutting.placement_anchor;
            report.cut_off = cutting.cut_off;
            report.missing = cutting.missing;
            report.left_out = cutting.left_out;
            report.guessed_sizes = library.guessed_sizes(&request);
            report.warnings = library.import_warnings(&quick::OPTIONS);
            report.stopped = stopped;
            let early = match stopped {
                true => format!("Stopped after {searched:.0} of {seconds} s. "),
                false => String::new(),
            };
            let summary = early
                + &summary
                + &report.missing_note()
                + &nestbolt_core::project::guessed_sizes_note(&report.guessed_sizes)
                + &engraving.as_ref().map(|e| e.note()).unwrap_or_default()
                + &apart;
            report.engraving = engraving;
            report.labels = labels;
            out_dir.write(
                "report.json",
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            let out_dir = folder.place.publish(out_dir)?;
            // The report is for programs; a person reads the summary.
            if !std::io::stdout().is_terminal() {
                quick::print_json(&report)?;
            }
            note(
                &serde_json::json!({"stage": "done", "out_dir": out_dir, "summary": summary}),
                || {
                    format!(
                        "{summary}\nIn {}: {}, job-sheet.html, parts.csv and report.json",
                        out_dir.display(),
                        report.files.join(", ")
                    )
                },
            );
            if report.missing.is_some() {
                return Ok(ExitCode::from(PARTS_MISSING));
            }
            if stopped {
                return Ok(ExitCode::from(STOPPED));
            }
        }
        Command::Export {
            run,
            out_dir,
            sheet_outline,
            papers,
        } => {
            let (library, mut request, layout) = run.open()?;
            papers.label(&mut request)?;
            let place = Place::at(out_dir);
            let draft = place.draft()?;
            let written = exports(
                &library,
                &request,
                &layout,
                &draft,
                sheet_outline,
                papers.options(false),
            )?;
            let labels = library.label_report(&request, &layout)?;
            let words = papers_note(&library, &request, &layout, labels.as_ref());
            let out_dir = place.publish(draft)?;
            let path = |name: &String| out_dir.join(name).display().to_string();
            let mut files = serde_json::json!({
                "files": quick::paths(&out_dir, &written.cut_files),
                "job_sheet": path(&written.job_sheet),
                "parts_table": path(&written.parts_table),
            });
            if let Some(labels) = labels {
                files["labels"] = serde_json::json!(labels);
            }
            quick::print_json(&files)?;
            let words = words.trim();
            note(
                &serde_json::json!({"stage": "done", "summary": words}),
                || words.to_owned(),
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
        } => {
            let (library, request, layout) = run.open()?;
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
            let place = Place::at(out_dir);
            let draft = place.draft()?;
            let mut files = Vec::new();
            for remnant in &report.remnants {
                if format == "both" || format == "svg" {
                    let name = format!("{}.svg", remnant.id);
                    draft.write(&name, remnant.to_svg()?.as_bytes())?;
                    files.push(name);
                }
                if format == "both" || format == "dxf" {
                    let name = format!("{}.dxf", remnant.id);
                    draft.write(&name, remnant.to_dxf()?.as_bytes())?;
                    files.push(name);
                }
            }
            draft.write(
                "offcut-report.json",
                serde_json::to_string_pretty(&report)?.as_bytes(),
            )?;
            let files = quick::paths(&place.publish(draft)?, &files);
            quick::print_json(&serde_json::json!({
                "report": report,
                "files": files,
            }))?;
        }
        Command::Quote {
            run,
            sheet_cost,
            stock_costs,
            material_cost_per_m2,
            credit_offcut,
            cut_speed,
            pierce_seconds,
            machine_rate,
            setup_cost,
            currency,
            format,
        } => {
            let (library, request, layout) = run.open()?;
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
            if machine_rate.is_some() && library.engraves(&layout) {
                note(
                    &serde_json::json!({"warning": "engraving time not included"}),
                    || "engraving is not timed or priced; add it with --setup-cost".into(),
                );
            }
            let pricing = nestbolt_core::quote::Pricing {
                sheet_cost,
                stock_costs: stock_costs.into_iter().collect(),
                material_cost_per_m2,
                credit_offcut,
                cut_speed_mm_per_min: cut_speed,
                pierce_seconds,
                machine_rate_per_hour: machine_rate,
                setup_cost,
                currency,
            };
            let quote = nestbolt_core::quote::for_request(&request, &library, &layout, &pricing)?;
            match format.as_str() {
                "csv" => quick::print(&quote.to_csv())?,
                "markdown" => quick::print(&quote.to_markdown())?,
                _ => quick::print_json(&quote)?,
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
                let bytes = read_file(&path, path.display())?;
                let send_mode = match mode {
                    CliLightburnMode::Upload => nestbolt_core::lightburn_api::SendMode::Upload,
                    CliLightburnMode::Open => nestbolt_core::lightburn_api::SendMode::Open,
                };
                nestbolt_core::lightburn_api::send_file(&options, &token, send_mode, name, &bytes)?
            };
            quick::print_json(&response)?;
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
            run,
            job,
            library,
            request,
            layout,
        } => {
            let valid = if let (Some(job), Some(layout)) = (&job, &layout) {
                let job = quick::load_json(job, "invalid benchmark job JSON")?;
                let layout = quick::load_json(layout, "invalid benchmark layout JSON")?;
                let report = nestbolt_validator::job::validate(&job, &layout)?;
                quick::print_json(&report)?;
                report.valid
            } else {
                let run = Run {
                    run,
                    library,
                    request,
                    layout,
                };
                let (library, request, layout) = run.open()?;
                let report = request.cutting_report(&library, &layout)?;
                quick::print_json(&report)?;
                report.validation.valid
            };
            if !valid {
                return Err(SeeReport.into());
            }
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
    Ok(ExitCode::SUCCESS)
}
