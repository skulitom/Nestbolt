//! WebAssembly entry points for the browser app. Call them from a Web Worker:
//! `nest` runs for its whole budget on the calling thread. Inputs and outputs
//! are JSON strings; errors are thrown as JavaScript strings that say what to fix.
use nestbolt_core::{
    Units,
    project::{CuttingReport, Library, Request},
    sheets::SheetResult,
};
use wasm_bindgen::prelude::*;

fn fail(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T, JsValue> {
    serde_json::from_str(json).map_err(|e| fail(format!("invalid {what}: {e}")))
}

/// Same geometry inspection as the native CLI; units are explicit.
#[wasm_bindgen]
pub fn inspect_job(json: &str, units: &str) -> Result<String, JsValue> {
    let units = match units {
        "mm" => Units::Mm,
        "inch" => Units::Inch,
        "unitless" => Units::Unitless,
        _ => return Err(fail("units must be mm, inch or unitless")),
    };
    let inspection =
        nestbolt_core::inspect_json(json, units).map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&inspection).map_err(fail)
}

/// Import files given as `[{"name": "a.svg", "text": "..."}]` into a library.
#[wasm_bindgen]
pub fn import_files(
    files_json: &str,
    tolerance_mm: f64,
    svg_user_unit_mm: f64,
) -> Result<String, JsValue> {
    let mut options = nestbolt_core::import::Options::default();
    if tolerance_mm > 0.0 {
        options.tolerance = tolerance_mm;
    }
    if svg_user_unit_mm > 0.0 {
        options.svg_user_unit = svg_user_unit_mm;
    }
    import_with_options(files_json, options)
}

/// Structured options shared with the native importer. The legacy entry point
/// remains available for existing integrations and published benchmark runners.
#[wasm_bindgen]
pub fn import_files_with_options(files_json: &str, options_json: &str) -> Result<String, JsValue> {
    import_with_options(files_json, parse(options_json, "import options")?)
}

/// Stock-outline import uses its own selection, preferring SHEET over CUT.
#[wasm_bindgen]
pub fn import_sheet(name: &str, text: &str, options_json: &str) -> Result<String, JsValue> {
    let options = parse(options_json, "sheet import options")?;
    let imported = nestbolt_core::project::SheetImport::read(name, text, &options)
        .map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&imported).map_err(fail)
}

/// The mirror image of one library part, as `mirrored_copies` adds on import.
#[wasm_bindgen]
pub fn mirror_part(part_json: &str) -> Result<String, JsValue> {
    let part: nestbolt_core::project::LibraryPart = parse(part_json, "part")?;
    let copy = part.mirrored().map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&copy).map_err(fail)
}

/// Decode file bytes using the same DXF/XML rules as the native tools.
#[wasm_bindgen]
pub fn decode_drawing(name: &str, bytes: &[u8]) -> Result<String, JsValue> {
    nestbolt_core::import::decode_drawing(name, bytes).map_err(|e| fail(format!("{name}: {e:#}")))
}

/// Show layer/colour choices even when a drawing has no closed selected outline.
#[wasm_bindgen]
pub fn inspect_files(files_json: &str, options_json: &str) -> Result<String, JsValue> {
    #[derive(serde::Deserialize)]
    struct File {
        name: String,
        text: String,
    }
    let files: Vec<File> = parse(files_json, "file list")?;
    let options = parse(options_json, "import options")?;
    let mut reports = vec![];
    for file in files {
        let lower = file.name.to_ascii_lowercase();
        let report = if lower.ends_with(".svg") {
            nestbolt_core::import::inspect_svg(&file.text, &options)
        } else if lower.ends_with(".dxf") {
            nestbolt_core::import::inspect_dxf(&file.text, &options)
        } else {
            return Err(fail("choose an SVG or DXF drawing"));
        }
        .map_err(|e| fail(format!("{}: {e:#}", file.name)))?;
        reports.push(nestbolt_core::project::FileImportReport {
            file: file.name,
            report,
        });
    }
    serde_json::to_string(&reports).map_err(fail)
}

fn import_with_options(
    files_json: &str,
    options: nestbolt_core::import::Options,
) -> Result<String, JsValue> {
    #[derive(serde::Deserialize)]
    struct File {
        name: String,
        text: String,
    }
    let files: Vec<File> = parse(files_json, "file list")?;
    let files: Vec<(String, String)> = files.into_iter().map(|f| (f.name, f.text)).collect();
    let library = Library::import(&files, &options).map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&library).map_err(fail)
}

/// Nest with a wall-clock (`repeatable = false`) or work budget. `progress` is
/// called with `(seconds, material)` whenever a better layout is checked, and
/// with that layout's JSON as a third argument at most once per
/// `live_interval_s` seconds when it is positive (for a live preview; the
/// search already pauses to check every improvement, so this costs one
/// serialisation per shown layout). The quick layouts before the first search
/// result do not start that interval, so the better one after them is shown.
/// `first_look` shows a quick layout before
/// parts are fitted into holes, at a small cost in search time.
/// After the search, `progress` gets a fourth argument, `"leads"`, while the
/// leads are checked.
/// For repeatable searches, `time_limit_s` allows up to 3600 real seconds
/// to finish the same work. It defaults to `seconds` and cannot be shorter.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn nest(
    library_json: &str,
    request_json: &str,
    seconds: f64,
    seed: u32,
    repeatable: bool,
    live_interval_s: f64,
    progress: &js_sys::Function,
    first_look: Option<bool>,
    time_limit_s: Option<f64>,
) -> Result<String, JsValue> {
    let library: Library = parse(library_json, "library")?;
    let request: Request = parse(request_json, "request")?;
    let prepared = request
        .prepare(&library)
        .map_err(|e| fail(format!("{e:#}")))?;
    let mut shown = f64::NEG_INFINITY;
    let (result, cutting) = prepared
        .optimize(
            nestbolt_core::sheets::Options {
                seconds,
                seed: u64::from(seed),
                timing: if repeatable {
                    nestbolt_core::clock::Timing::Work
                } else {
                    nestbolt_core::clock::Timing::Wall
                },
                first_look: first_look.unwrap_or(false),
                time_limit: time_limit_s,
                ..Default::default()
            },
            |p, layout| {
                let live = (live_interval_s > 0.0 && p.elapsed_seconds - shown >= live_interval_s)
                    .then(layout)
                    .flatten()
                    .and_then(|l| serde_json::to_string(&l).ok());
                let (t, m) = (
                    JsValue::from_f64(p.elapsed_seconds),
                    JsValue::from_f64(p.material),
                );
                let _ = match live {
                    _ if p.stage == nestbolt_core::sheets::LEADS_STAGE => {
                        let stage = JsValue::from_str(p.stage);
                        progress.call4(&JsValue::NULL, &t, &m, &JsValue::UNDEFINED, &stage)
                    }
                    Some(json) => {
                        if !nestbolt_core::sheets::QUICK_STAGES.contains(&p.stage) {
                            shown = p.elapsed_seconds;
                        }
                        progress.call3(&JsValue::NULL, &t, &m, &JsValue::from_str(&json))
                    }
                    None => progress.call2(&JsValue::NULL, &t, &m),
                };
            },
        )
        .map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&nest_reply(&result, cutting, seed, seconds)).map_err(fail)
}

fn nest_reply(
    result: &SheetResult,
    cutting: CuttingReport,
    seed: u32,
    seconds: f64,
) -> serde_json::Value {
    let mut reply = serde_json::json!({
        "layout": result.layout,
        "validation": result.validation,
        // Which search produced the layout, as `report.json` names it, so the
        // browser can say when the count search ("as many as fit") ran.
        "algorithm": result.algorithm,
        "seed": seed,
        "seconds": seconds,
        "repeatable": result.repeatable,
        "parts_in_holes": result.riders,
        "elapsed_seconds": result.elapsed_seconds,
        "common_line":cutting.common_line,
        "lead_in":cutting.lead_in,
    });
    if let Some(lines) = cutting.offcut_lines {
        reply["offcut_lines"] = serde_json::json!(lines);
    }
    if let Some(plan) = cutting.skeleton_cuts {
        reply["skeleton_cuts"] = serde_json::json!(plan);
    }
    if let Some(metrics) = cutting.metrics_as_cut {
        reply["metrics_as_cut"] = serde_json::json!(metrics);
    }
    if let Some(moves) = cutting.placement_anchor {
        reply["placement_anchor"] = serde_json::json!(moves);
    }
    // Why a search did not run as asked (the fixed-sheet search did not
    // apply, or the count search kept its last checked count), as
    // `report.json` and the MCP reply say it, so the browser can show it too.
    if let Some(reason) = &result.unsupported {
        reply["unsupported"] = serde_json::json!(reason);
    }
    reply
}

/// Benchmark entry: the same search as `nestbolt sheets` on a polygon job
/// (validator job JSON), with default search options. Returns the full sheet
/// result, so browser and native runs are scored identically.
/// As in `nest`, the optional real-time limit affects repeatable searches only.
#[wasm_bindgen]
pub fn nest_job(
    job_json: &str,
    seconds: f64,
    seed: u32,
    repeatable: bool,
    progress: &js_sys::Function,
    time_limit_s: Option<f64>,
) -> Result<String, JsValue> {
    let job: nestbolt_validator::job::Job = parse(job_json, "job")?;
    let result = nestbolt_core::sheets::optimize(
        &job,
        nestbolt_core::sheets::Options {
            seconds,
            seed: u64::from(seed),
            time_limit: time_limit_s,
            timing: if repeatable {
                nestbolt_core::clock::Timing::Work
            } else {
                nestbolt_core::clock::Timing::Wall
            },
            ..Default::default()
        },
        |p, _| {
            let _ = progress.call2(
                &JsValue::NULL,
                &JsValue::from_f64(p.elapsed_seconds),
                &JsValue::from_f64(p.material),
            );
        },
    )
    .map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&result).map_err(fail)
}

/// Bytes of WebAssembly linear memory this engine instance has reserved.
#[wasm_bindgen]
pub fn memory_bytes() -> f64 {
    #[cfg(target_arch = "wasm32")]
    return (core::arch::wasm32::memory_size(0) * 65536) as f64;
    #[cfg(not(target_arch = "wasm32"))]
    0.0
}

/// Independent check of a layout against a request.
#[wasm_bindgen]
pub fn validate(
    library_json: &str,
    request_json: &str,
    layout_json: &str,
) -> Result<String, JsValue> {
    let library: Library = parse(library_json, "library")?;
    let request: Request = parse(request_json, "request")?;
    let layout: nestbolt_validator::job::Layout = parse(layout_json, "layout")?;
    let report = request
        .cutting_report(&library, &layout)
        .map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&report).map_err(fail)
}

/// One fixed, checked board. A worker can render its files one at a time
/// without re-parsing and checking the entire order for each file.
#[wasm_bindgen]
pub struct SheetExport(nestbolt_core::project::SheetExport<'static>);

#[wasm_bindgen]
impl SheetExport {
    #[wasm_bindgen(constructor)]
    pub fn new(library_json: &str, request_json: &str, layout_json: &str) -> Result<Self, JsValue> {
        let library: Library = parse(library_json, "library")?;
        let request: Request = parse(request_json, "request")?;
        let layout = parse(layout_json, "layout")?;
        library
            .into_sheet_export(&request, layout)
            .map(Self)
            .map_err(|e| fail(format!("{e:#}")))
    }

    pub fn sheet(
        &self,
        sheet_id: &str,
        format: &str,
        sheet_outline: bool,
    ) -> Result<String, JsValue> {
        self.0
            .sheet(sheet_id, format, Some(sheet_outline))
            .map_err(|e| fail(format!("{e:#}")))
    }
}

/// One sheet of a valid layout as `"svg"`, `"dxf"` or preserving `"lbrn2"` text.
#[wasm_bindgen]
pub fn export_sheet(
    library_json: &str,
    request_json: &str,
    layout_json: &str,
    sheet_id: &str,
    format: &str,
    sheet_outline: bool,
) -> Result<String, JsValue> {
    SheetExport::new(library_json, request_json, layout_json)?.sheet(
        sheet_id,
        format,
        sheet_outline,
    )
}

/// Net part area over usable sheet area: a necessary lower bound only.
#[wasm_bindgen]
pub fn estimate_sheets(library_json: &str, request_json: &str) -> Result<String, JsValue> {
    let library: Library = parse(library_json, "library")?;
    let request: Request = parse(request_json, "request")?;
    let (job, _) = request.job(&library).map_err(|e| fail(format!("{e:#}")))?;
    let area: f64 = job
        .parts
        .iter()
        .map(|p| {
            p.quantity as f64
                * p.geometry
                    .iter()
                    .map(nestbolt_core::curves::polygon_area)
                    .sum::<f64>()
        })
        .sum();
    let largest = job
        .stocks
        .iter()
        .map(|s| {
            (s.width - s.margins.left - s.margins.right).max(0.0)
                * (s.height - s.margins.bottom - s.margins.top).max(0.0)
        })
        .fold(0.0, f64::max);
    if largest <= 0.0 {
        return Err(fail("no sheet has usable area after margins"));
    }
    serde_json::to_string(&serde_json::json!({
        "net_part_area_mm2": area,
        "sheets_lower_bound": (area / largest - 1e-9).ceil().max(1.0),
        "kind": "necessary lower bound, not a layout",
    }))
    .map_err(fail)
}

/// Extract reusable rectangular or true-shape remnants from one sheet (or all sheets when `sheet_id` is empty).
#[wasm_bindgen]
pub fn extract_offcuts(
    library_json: &str,
    request_json: &str,
    layout_json: &str,
    sheet_id: &str,
    options_json: &str,
) -> Result<String, JsValue> {
    let library: Library = parse(library_json, "library")?;
    let request: Request = parse(request_json, "request")?;
    let layout: nestbolt_validator::job::Layout = parse(layout_json, "layout")?;
    let options: nestbolt_core::offcut::Options = if options_json.trim().is_empty() {
        Default::default()
    } else {
        parse(options_json, "offcut options")?
    };
    let sheet = (!sheet_id.trim().is_empty()).then_some(sheet_id);
    let report = nestbolt_core::offcut::for_request(&request, &library, &layout, sheet, options)
        .map_err(|e| fail(format!("{e:#}")))?;
    serde_json::to_string(&report).map_err(fail)
}

/// Export one extracted remnant as a SHEET-layer `"svg"` or `"dxf"` string.
#[wasm_bindgen]
pub fn export_offcut(remnant_json: &str, format: &str) -> Result<String, JsValue> {
    let remnant: nestbolt_core::offcut::Remnant = parse(remnant_json, "remnant")?;
    match format {
        "svg" => remnant.to_svg().map_err(|e| fail(format!("{e:#}"))),
        "dxf" => remnant.to_dxf().map_err(|e| fail(format!("{e:#}"))),
        "dxf_inches" => remnant.to_dxf_inches().map_err(|e| fail(format!("{e:#}"))),
        _ => Err(fail("offcut format must be svg, dxf or dxf_inches")),
    }
}

/// An order as it was, for what changed since. Its `pricing` goes by its own
/// stock ids; without it, its sheets cost what the same sheets of the new layout do.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Earlier {
    request: Request,
    layout: nestbolt_validator::job::Layout,
    pricing: Option<nestbolt_core::quote::Pricing>,
}

/// Compute exact curve cut lengths, pierces, material utilization and optional cost breakdown,
/// and with `since_json` what changed since an earlier layout.
#[wasm_bindgen]
pub fn quote_layout(
    library_json: &str,
    request_json: &str,
    layout_json: &str,
    pricing_json: &str,
    since_json: Option<String>,
) -> Result<String, JsValue> {
    let library: Library = parse(library_json, "library")?;
    let request: Request = parse(request_json, "request")?;
    let layout: nestbolt_validator::job::Layout = parse(layout_json, "layout")?;
    let pricing: nestbolt_core::quote::Pricing = if pricing_json.trim().is_empty() {
        Default::default()
    } else {
        parse(pricing_json, "pricing")?
    };
    let mut quote = nestbolt_core::quote::for_request(&request, &library, &layout, &pricing)
        .map_err(|e| fail(format!("{e:#}")))?;
    if let Some(json) = since_json {
        let old: Earlier = parse(&json, "since")?;
        let before = match &old.pricing {
            Some(own) => {
                nestbolt_core::quote::for_request(&old.request, &library, &old.layout, own)
            }
            None => nestbolt_core::quote::for_earlier(
                &old.request,
                &library,
                &old.layout,
                (&request, &library),
                &pricing,
                &Default::default(),
            ),
        }
        .map_err(|e| fail(format!("cannot quote the earlier layout: {e:#}")))?;
        quote = quote.since(&before);
    }
    let csv = quote.to_csv();
    let markdown = quote.to_markdown();
    serde_json::to_string(&serde_json::json!({
        "quote": quote,
        "csv": csv,
        "markdown": markdown,
    }))
    .map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestbolt_core::{clock::Timing, project::PlacementAnchor, sheets::Options};
    use serde_json::{json, to_value};
    use std::collections::BTreeSet;

    #[test]
    fn nest_reply_includes_sheet_moves_only_when_requested() {
        let seed = 1;
        let seconds = 0.5;
        for (shape, leads) in [
            (r#"<rect width="10" height="10"/>"#, None),
            (
                r#"<circle cx="15" cy="15" r="9"/>"#,
                Some(json!({"kerf_mm":0.15})),
            ),
        ] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="30mm" height="30mm" viewBox="0 0 30 30">{shape}</svg>"#
            );
            let lib = Library::import(&[("part.svg".into(), svg)], &Default::default()).unwrap();
            let mut req: Request = serde_json::from_value(json!({
                "sheets":[{"width_mm":30,"height_mm":30}], "spacing_mm":0.5, "edge_spacing_mm":0.5, "lead_in":leads
            })).unwrap();
            for anchor in [PlacementAnchor::None, PlacementAnchor::BottomRight] {
                // The first request exercises the default from an absent field.
                if anchor == PlacementAnchor::BottomRight {
                    req.placement_anchor = anchor;
                }
                let (result, cutting) = req
                    .prepare(&lib)
                    .unwrap()
                    .optimize(
                        Options {
                            timing: Timing::Work,
                            seconds,
                            seed: u64::from(seed),
                            // A slow debug runner must not hit the real-time limit.
                            time_limit: Some(30.0),
                            ..Default::default()
                        },
                        |_, _| {},
                    )
                    .unwrap();
                assert!(result.repeatable && cutting.validation.valid);
                assert_eq!(result.layout.sheets.len(), 1);
                let expected_moves = to_value(&cutting.placement_anchor).unwrap();
                let reply = nest_reply(&result, cutting, seed, seconds);
                let mut keys = BTreeSet::from([
                    "layout",
                    "validation",
                    "algorithm",
                    "seed",
                    "seconds",
                    "repeatable",
                    "parts_in_holes",
                    "elapsed_seconds",
                    "common_line",
                    "lead_in",
                ]);
                if anchor == PlacementAnchor::BottomRight {
                    keys.insert("placement_anchor");
                    assert_eq!(reply["placement_anchor"], expected_moves);
                    let moves = reply["placement_anchor"].as_array().unwrap();
                    assert_eq!(moves.len(), result.layout.sheets.len());
                    for (m, sheet) in moves.iter().zip(&result.layout.sheets) {
                        assert_eq!(m["sheet_id"], sheet.id);
                        assert_eq!(m["moved"], true, "{shape}: {m}");
                    }
                }
                assert_eq!(
                    reply
                        .as_object()
                        .unwrap()
                        .keys()
                        .map(String::as_str)
                        .collect::<BTreeSet<_>>(),
                    keys
                );
            }
        }
    }
    #[test]
    fn nest_reply_says_why_the_sheet_search_did_not_apply() {
        // A sheet with a defect whose edge spacing is larger than the kerf:
        // the sheet search refuses it and the general search runs instead
        // (docs/COMMON_LINES.md). report.json and the MCP reply say why; the
        // browser's reply must too.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="10mm" viewBox="0 0 20 10"><rect width="20" height="10"/></svg>"#;
        let lib = Library::import(&[("part.svg".into(), svg.into())], &Default::default()).unwrap();
        let defect = json!({"width_mm": 100, "height_mm": 50,
            "defects_mm": [{"outer": [[45, 20], [55, 20], [55, 30], [45, 30]]}]});
        let reply_for = |sheet: &serde_json::Value| {
            let req: Request = serde_json::from_value(json!({
                "parts": [{"id": "part-1", "quantity": 4}],
                "sheets": [sheet],
                "edge_spacing_mm": 1,
                "common_line": {"kerf_mm": 0.2}
            }))
            .unwrap();
            let (result, cutting) = req
                .prepare(&lib)
                .unwrap()
                .optimize(
                    Options {
                        timing: Timing::Work,
                        seconds: 0.5,
                        seed: 1,
                        // A slow debug runner must not hit the real-time limit.
                        time_limit: Some(30.0),
                        ..Default::default()
                    },
                    |_, _| {},
                )
                .unwrap();
            assert!(cutting.validation.valid);
            let unsupported = result.unsupported.clone();
            (nest_reply(&result, cutting, 1, 0.5), unsupported)
        };
        let (reply, unsupported) = reply_for(&defect);
        let reason = unsupported.expect("the sheet search refuses this sheet");
        assert!(reason.contains("defect clearance"), "{reason}");
        assert_eq!(reply["unsupported"], json!(reason));
        // Without the defect the sheet search runs and the field is left out.
        let (reply, unsupported) = reply_for(&json!({"width_mm": 100, "height_mm": 50}));
        assert_eq!(unsupported, None);
        assert!(reply.get("unsupported").is_none(), "{reply}");
    }
}
