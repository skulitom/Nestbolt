/** Package failure categories. Engine messages retain their original wording. */
export type ErrorCode = 'invalid_argument' | 'engine' | 'trap' | 'callback' | 'not_initialized' | 'init';

/** A named argument on a boundary error, or a null field on an engine or lifecycle error. */
export class NestboltError extends Error {
  readonly code: ErrorCode;
  readonly field: string | null;
  /** When `nest` has no place for every part: the best layout it found, with `missing` for what it lacks and why.
   * Newer than v0.5.0. */
  readonly result?: NestResult;
  constructor(code: ErrorCode, message: string, field?: string | null, options?: ErrorOptions);
}

/** Node also accepts filesystem paths. A byte view selects just its own byte range. */
export type InitSource = string | URL | Request | Response | Promise<Response> |
  ArrayBuffer | ArrayBufferView | WebAssembly.Module;

/** Load the paired engine once per module instance. A failed initialization can be retried. */
export function init(source?: InitSource): Promise<void>;

/** A parsed engine document or the same document as JSON text. */
type Document<T> = T | string;
export type Point = [number, number];
export type Units = 'mm' | 'inch' | 'unitless';
export type Mode = 'all' | 'fill_area' | 'fill_priority';
export interface Polygon { outer: Point[]; holes?: Point[][] }
export type Segment =
  | { kind: 'line'; to: Point }
  | { kind: 'arc'; center: Point; radii: Point; rotation: number; start: number; sweep: number }
  | { kind: 'quad'; control: Point; to: Point }
  | { kind: 'cubic'; controls: [Point, Point]; to: Point };
export interface Contour { start: Point; segments: Segment[] }

/** What a drawing is called among others: see `nameFiles`. */
export interface FileName {
  /** Its name in messages, sources and reports. */
  name: string;
  /** Its parts are called `<stem>-<n>`; the name without its ending by default. */
  stem?: string;
  /** The file's own name, if `name` has a number to tell it from another. */
  given_name?: string;
}
/** A drawing's file name and decoded contents. */
export interface DrawingFile extends FileName {
  text: string;
  /** A factor on its size, in place of `scale` in the options. */
  scale?: number;
  /** Its layers to cut, in place of `layers` in the options. */
  layers?: string[];
}
export interface ImportOptions {
  tolerance?: number;
  /** Millimetres per SVG unit or pixel when the page has no real size: 25.4 / 96 by default; Adobe Illustrator counts 25.4 / 72. */
  svg_user_unit?: number;
  dxf_unit?: number;
  /** A factor on top of the size that each drawing states or is given: 25.4 for inches read as mm. */
  scale?: number | null;
  close_gaps_mm?: number | null;
  layers?: string[] | null;
  colors?: string[] | null;
  sheet_layers?: string[] | null;
  /** Layers of lines and text to engrave, or colours such as "#0000ff", "text" for all text or "open" for open lines: never cut, and kept in SVG and DXF exports. */
  engrave_layers?: string[] | null;
  /** Keep engraved text as text; an SVG's then stays out of DXF exports. By default it is drawn as single lines, which every laser program reads alike. */
  live_text?: boolean;
  /** Part ids to add a mirror image of, as the part `<id>-mirrored`: the right side to a left one. */
  mirrored_copies?: string[] | null;
  /** Part ids to read as solid pieces: an outline drawn twice counts once, and a line further inside the edge is engraved, not cut. */
  solid_parts?: string[] | null;
}

/** File-level importer details inside report are not promised. */
export interface FileReport {
  file: string;
  /** What its part ids begin with, if that is not its name without the ending. */
  stem?: string;
  /** Its own name, if `file` has a number to tell it from another. */
  given_name?: string;
  report: Record<string, unknown>;
  /** How many of it the file's name seems to ask for, such as 4 for `bracket_x4.dxf`. Nothing uses it unasked. */
  quantity_in_name?: number;
}
export interface SheetOutline {
  id: string;
  source: string;
  width_mm: number;
  height_mm: number;
  origin_mm: Point;
  outline_mm: Polygon[];
  tolerance_mm: number;
}
export interface SheetImport { outlines: SheetOutline[]; warnings: string[]; imports: FileReport[] }
export interface LibraryPart {
  id: string;
  source: string;
  /** What the drawing calls it: an Inkscape label, an id that is a word, a block, a layer of its own or a text on it. */
  name?: string;
  outer: Contour;
  holes: Contour[];
  polygon: Polygon;
  components?: Polygon[];
  area_mm2: number;
  bounds_mm: [number, number, number, number];
  /** Colours of `outer` then each hole, and the kept SVG artwork (scores, engraves, text). */
  artwork?: PartArtwork | null;
}
export interface ArtworkElement {
  /** One sanitised SVG `path`, `text` or `image` element. */
  svg: string;
  /** SVG matrix `[a, b, c, d, e, f]` from the element to the part frame in millimetres. */
  transform: [number, number, number, number, number, number];
  /** Layer of the element in DXF exports, from `engrave_layers`. */
  layer?: string | null;
  /** Text drawn as lines. */
  lettering?: boolean;
}
export interface PartArtwork { contour_colors: string[]; elements?: ArtworkElement[] }
export interface Library {
  version: number;
  tolerance: number;
  parts: LibraryPart[];
  warnings: string[];
  imports?: FileReport[];
  sheet_outlines?: SheetOutline[];
  /** What a parts list asked for: a request without `parts` nests just this. */
  listed?: ListedPart[];
  /** Preserved LightBurn project data. Its internal fields are not promised. */
  lightburn?: Record<string, unknown> | null;
}

/**
 * Names for drawings, by their names or paths, so that each file and part id means one
 * of them: two called part.dxf are told apart by their folders, or else by a number.
 * `taken` has the files and ids of a library they are added to. Put the result into the
 * files of `importFiles`.
 */
export function nameFiles(paths: string[], taken?: { files?: string[]; ids?: string[] }): (FileName & { stem: string })[];
/** Import part contours and their collision geometry in millimetres. */
export function importFiles(files: DrawingFile[], options?: Document<ImportOptions>): Library;
/** Inspect SVG or DXF channel selection and warnings for each file. */
export function inspectFiles(files: DrawingFile[], options?: Document<ImportOptions>): FileReport[];
/** Import stock outlines from decoded drawing text. */
export function importSheet(name: string, text: string, options?: Document<ImportOptions>): SheetImport;
/** Decode drawing bytes using the engine's DXF/XML encoding rules. */
export function decodeDrawing(name: string, bytes: Uint8Array | ArrayBuffer): string;

/** The rows of a parts list's file as text. */
export interface ListText {
  text: string;
  /** Of a workbook: the sheet that was read, and the names of all that hold something. */
  sheet: string | null;
  sheets: string[];
  /** What to know about how the text was taken out of the file. */
  notes: string[];
}
export interface ListOptions {
  /** Millimetres per unit of the sizes that state none: 1 by default, 25.4 for inches. */
  unit_mm?: number;
  /** Take only the rows of this material, by some of its words. */
  material?: string | null;
  /** How many times to make everything on the list. */
  sets?: number;
}
export interface ListedPart {
  id: string;
  quantity: number;
  /** The side of the part that its grain runs along; absent when it may turn any way. */
  grain?: 'length' | 'width';
}
export interface ListReport {
  /** How the columns were read. */
  columns: string;
  /** The parts to nest and how many of each. */
  parts: ListedPart[];
  /** The parts by material when there are several: each needs sheets of its own. */
  boards: { label: string; parts: ListedPart[] }[];
  /** Ids of the rectangles and discs added to the library. */
  added: string[];
  /** Rows that could not be used: their parts would be missing. */
  problems: { line: number; row: string; reason: string }[];
  /** Imported parts among `parts` that a list of sizes alone does not name. */
  beside: string[];
  /** Imported parts that no row names, and that are not nested. */
  unlisted: string[];
  notes: string[];
}
/** Decode a CSV file, or a sheet of an Excel or LibreOffice workbook: the named one, else the one most like a parts list. */
export function decodeList(name: string, bytes: Uint8Array | ArrayBuffer, sheet?: string | null): ListText;
/**
 * Add what a parts list asks for: quantities for the library's parts, by id, name in the drawing or file, and
 * rectangles and discs for rows with a size. Check the report for rows that could not be used and for several materials.
 */
export function addList(library: Document<Library>, name: string, text: string, options?: Document<ListOptions>):
  { library: Library; report: ListReport };

/** Upstream jagua-rs BPP input. Detailed upstream item and bin records are not promised. */
export interface InspectionJob {
  name: string;
  items: Record<string, unknown>[];
  bins: Record<string, unknown>[];
  min_item_separation?: number;
}
export interface JobInspection {
  name: string;
  engine: string;
  units: Units;
  part_types: number;
  total_parts: number;
  sheet_types: number;
  available_sheets: number;
  total_part_area: number;
  min_item_separation: number;
}
/** Inspect an upstream jagua-rs BPP job in the given units. */
export function inspectJob(job: Document<InspectionJob>, units: Units): JobInspection;

export type Rotations =
  | { kind: 'free' }
  | { kind: 'step'; degrees: number }
  | { kind: 'list'; degrees: number[] };
export interface RequestPart {
  id: string;
  /** What to call it on the job sheet, on labels and in reports, in place of the name that partNames finds. */
  name?: string | null;
  quantity?: number;
  rotations?: Rotations;
  allow_mirror?: boolean;
  /** For mode `fill_priority`: a higher number goes first. 1 by default. */
  priority?: number;
}
export interface Margins { left: number; right: number; bottom: number; top: number }
export interface RequestSheet {
  id?: string | null;
  /** What the job sheet calls it, such as what is written on a leftover. */
  name?: string | null;
  from_import?: string | null;
  width_mm?: number;
  height_mm?: number;
  count?: number | null;
  margins_mm?: Margins;
  defects_mm?: Polygon[];
  outline_mm?: Polygon[];
  outline_tolerance_mm?: number;
  /** Fill these sheets before the others, such as a leftover; needs a count. */
  use_first?: boolean;
  /**
   * A roll: `width_mm` goes across it, and the parts are packed from its end. `height_mm` is the
   * length there is of it; without one it is as long as needed. `cut_off` of the result says how much to cut off.
   */
  roll?: boolean;
}
/** A piece to cut off a roll. */
export interface CutOff {
  /** The sheet of the layout that it is. */
  sheet_id: string;
  /** The width of the roll. */
  width_mm: number;
  length_mm: number;
}
export interface LeadOptions {
  kerf_mm: number;
  length_mm?: number;
  style?: 'line' | 'arc';
  outer_angle_degrees?: number;
  hole_angle_degrees?: number;
}
/** Text on every piece in single lines, on layer LABEL of SVG and DXF exports, to engrave or draw. */
export interface Labels {
  /** The part's number, as on the job sheet, by default. */
  text?: 'number' | 'name';
  /** Height of the capitals, 1 to 100; 5 by default. A label shrinks to fit its part, down to 2 mm. */
  height_mm?: number;
}
/** Omit parts to select all imported parts with their default quantities. */
export interface NestRequest {
  sheets: RequestSheet[];
  parts?: RequestPart[];
  name?: string | null;
  spacing_mm?: number;
  edge_spacing_mm?: number;
  /** `all` (the default) places every part or fails. `fill_area` covers the most area and `fill_priority` takes the parts
   * with the highest priority number first; both leave out what does not fit. */
  mode?: Mode;
  /**
   * In mode `all`: without a place for every part, `nest` returns the best layout found, with `missing`, in place of
   * throwing, and that layout can be exported, quoted and measured. Its `validation.valid` stays false. Newer than v0.5.0.
   */
  allow_missing?: boolean;
  quick_start?: boolean;
  /** `kerf_mm` is required unless `tool_paths` is set; with it, leave it out or set it to 0. */
  common_line?: { kerf_mm?: number; search_bonus?: boolean; allow_part_in_hole?: boolean; tool_paths?: boolean } | null;
  lead_in?: LeadOptions | null;
  /** Move each finished sheet's parts into a corner of plain rectangular stock. */
  placement_anchor?: PlacementAnchor;
  /**
   * Placements that stay where they are: an earlier result's layout, or some of its
   * placements with their sheets. The remaining copies are nested around them, on
   * the kept sheets first. Not combined with `placement_anchor`.
   */
  keep?: Layout | null;
  /** Ids of sheets in `keep` that are already cut: nothing is added to them. */
  cut_sheets?: string[];
  labels?: Labels | null;
}
export type PlacementAnchor = 'none' | 'bottom-left' | 'bottom-right';
/** The translation applied to one layout sheet by a placement anchor, or why it stayed. */
export interface AnchorMove {
  sheet_id: string;
  moved: boolean;
  dx_mm: number;
  dy_mm: number;
  reason?: 'already_anchored' | 'not_plain_stock' | 'reverted_report' | 'reverted_material' | 'reverted_leads';
}
export interface SheetEstimate { net_part_area_mm2: number; sheets_lower_bound: number; kind: string }
/** Compute the rectangular area lower bound. */
export function estimateSheets(library: Document<Library>, request: Document<NestRequest>): SheetEstimate;

export interface Placement {
  part_id: string;
  copy_index: number;
  sheet_id: string;
  transform: { translation: Point; rotation_radians: number; mirrored: boolean };
}
export interface Layout {
  version: number;
  units: Units;
  sheets: { id: string; stock_id: string }[];
  placements: Placement[];
}
export interface Metrics {
  sheets_used: number;
  requested_parts: number;
  placed_parts: number;
  placed_area: number;
  placed_priority: number;
  full_stock_area: number;
  material_area: number;
  normalized_material: number;
  utilization: number;
  trailing_offcut_area: number;
  last_sheet_id: string | null;
  last_sheet_used_height: number;
}
export interface ValidationReport {
  valid: boolean;
  backend: string;
  units: Units;
  maximum_overlap_ratio: number;
  maximum_total_overlap_ratio: number;
  maximum_outside_ratio: number;
  violation_count: number;
  /** `placements` indexes `layout.placements`; omitted for a violation of the whole job. */
  violations: { code: string; message: string; placements?: number[] }[];
  metrics: Metrics | null;
  /** Cutting reports can accompany an independent check with these features enabled. */
  common_line?: CommonLineReport[];
  lead_in?: LeadReport;
  /** From `validate`: what a layout for mode `all` lacks, when nothing else is wrong with it. Newer than v0.5.0. */
  missing?: Missing;
  /** From `validate`: the parts a fill mode left out, when the request has several. Newer than v0.5.0. */
  left_out?: MissingPart[];
  /** From `validate`: the pieces to cut off the rolls of the request. Newer than v0.5.0. */
  cut_off?: CutOff[];
}
/** Why copies of a part have no place. `too_large` and `too_little_area` are certain; `not_found` is not. */
export type MissingReason = 'too_large' | 'too_little_area' | 'not_found';
export interface MissingPart {
  id: string;
  /** Copies without a place, of the `requested` ones. */
  missing: number;
  requested: number;
  width_mm: number;
  height_mm: number;
  reason: MissingReason;
}
/** What a nest of every part has no place for. */
export interface Missing {
  reason: MissingReason;
  /** The same in words, with what helps. */
  message: string;
  /** False for a nest that was refused at once, because it is certain that it cannot hold every part. Its layout holds
   * only kept parts, if any, and `parts` names only the parts that are too large. */
  searched: boolean;
  parts: MissingPart[];
  /** Width and height of the largest sheet inside its margins and edge spacing. */
  largest_sheet_mm: [number, number];
  /** Only when the sheets are certainly too few. */
  area?: { parts_mm2: number; sheets_mm2: number; sheets: number; sheets_needed: number };
  /** The figures of what has a place; `validation.metrics` is null. */
  metrics: Metrics;
}
export interface CommonLineReport {
  sheet_id: string;
  kerf_mm: number;
  collinearity_tolerance_mm: number;
  minimum_shared_length_mm: number;
  shared_length_mm: number;
  saved_length_mm: number;
  saved_fraction: number;
  cut_length_without_common_mm: number;
  cut_length_with_common_mm: number;
  contours_without_common: number;
  paths_with_common: number;
  paths: Contour[];
  shared_edges: {
    from_mm: Point; to_mm: Point; maximum_offset_difference_mm: number;
    owners: { part_copy: string; from_mm: number; to_mm: number }[];
  }[];
}
export interface LeadReport {
  options: Required<LeadOptions>;
  expected_contours: number;
  reserved_contours: number;
  flagged_contours: number;
  /** Detailed per-part lead reservations and paths are not promised. */
  parts: Record<string, unknown>[];
  validation: {
    valid: boolean; checked_contours: number; source_checked: boolean;
    violation_count: number; violations: string[]; metrics: Metrics | null;
    coverage: { expected_contours: number; reserved_contours: number; flagged_contours: number } | null;
  };
}

/** Search-clock seconds and material in sheet equivalents at a checked improvement. */
export interface Progress { elapsedSeconds: number; material: number; layout?: Layout }
export interface SearchOptions {
  seconds: number;
  seed?: number;
  repeatable?: boolean;
  onProgress?: (event: Progress) => void;
}
export interface NestOptions extends SearchOptions { liveIntervalSeconds?: number }
/** A checked layout with the actual elapsed time and completion flag. */
export interface NestResult {
  layout: Layout;
  validation: ValidationReport;
  seed: number;
  seconds: number;
  repeatable: boolean;
  elapsed_seconds: number;
  parts_in_holes: number;
  common_line: CommonLineReport[] | null;
  lead_in: LeadReport | null;
  /** Present when the request asked for a placement anchor, in layout sheet order. */
  placement_anchor?: AnchorMove[];
  /** The pieces to cut off the rolls of the request. Newer than v0.5.0. */
  cut_off?: CutOff[];
  /** The search that produced the layout, as `report.json` names it: `nestbolt-fill-count-v1` for "as many as fit". */
  algorithm: string;
  /** Present when a search did not run as asked, why, as `report.json` says it: the fixed-sheet search did not apply
   * (the general search ran instead), or the count search kept its last checked count. */
  unsupported?: string;
  /** Present when not every part has a place, in mode `all`. Newer than v0.5.0. */
  missing?: Missing;
  /** Present when a fill mode with several parts left some out. Newer than v0.5.0. */
  left_out?: MissingPart[];
  /** True when the time ended before every part had been tried, so that more may fit. Newer than v0.5.0. */
  cut_short?: boolean;
}
/** Nest synchronously. A positive preview interval permits layouts in progress events. Without a place for every part it
 * throws, with the best layout found as the error's `result`, unless the request sets `allow_missing`. */
export function nest(library: Document<Library>, request: Document<NestRequest>, options: NestOptions): NestResult;

/** Polygon job accepted by the independent validator and the sheet search. */
export interface PolygonJob {
  version: number;
  name: string;
  units: Units;
  mode: Mode;
  clearance: number;
  edge_clearance: number;
  parts: (Required<RequestPart> & { geometry: Polygon[] })[];
  stocks: {
    id: string; width: number; height: number; count?: number | null;
    margins: Margins; outline: Polygon[]; defects: Polygon[];
  }[];
}
export interface NestJobResult {
  algorithm: string;
  layout: Layout;
  validation: ValidationReport;
  warm_start: Metrics;
  unsupported: string | null;
  seed: number;
  seconds: number;
  repeatable: boolean;
  elapsed_seconds: number;
  accepted_at_seconds: number;
  riders: number;
  work: number;
  /** Detailed solver counters are not promised. */
  counts: Record<string, unknown>;
  /** Detailed solver statistics are not promised. */
  stats: Record<string, unknown>;
  /** Individual solver history records are not promised. */
  history: Record<string, unknown>[];
}
/** Nest a polygon job. Its progress events contain elapsedSeconds and material. */
export function nestJob(job: Document<PolygonJob>, options: SearchOptions): NestJobResult;
/** Check a layout independently. Inspect valid and violations for geometry failures. */
export function validate(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>): ValidationReport;

export interface SheetExportOptions { format?: 'svg' | 'dxf' | 'lbrn2'; sheetOutline?: boolean }
/**
 * Export one used sheet. The format defaults to 'svg'. The outline (the stock bounding rectangle) defaults to off
 * for 'svg' and 'dxf' and on for 'lbrn2', as in the engine; sheetOutline true or false overrides it.
 */
export function exportSheet(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  sheetId: string, options?: SheetExportOptions): string;
/** The number and the name of a part, alike in labels, on the job sheet and in the table of parts. */
export interface PartName { id: string; number: number; name: string }
/** Number and name every part of a request, or all that the library gives if the request has no parts. */
export function partNames(library: Document<Library>, request: Document<NestRequest>): PartName[];
/** A part's label in the part's own frame: millimetres, Y up. */
export interface PartLabel {
  id: string;
  text: string;
  height_mm: number;
  center_mm: Point;
  /** The direction it is written in, counter-clockwise. */
  angle_degrees: number;
  /** Its strokes as SVG path data: open lines, without a fill. */
  path: string;
  /** The same for a copy placed with `mirrored`, so that it reads the right way round there. */
  mirrored_path: string;
}
export interface PartLabels {
  layer: string;
  /** Its colour, `#rrggbb`: unlike those of the cuts and engravings. */
  color: string;
  labels: PartLabel[];
  /** Parts with their number instead of their name: there is no room for it, or labels lack its letters. */
  numbered: PartName[];
  /** Parts with no room for a label. */
  without: PartName[];
  /** The last two in words; empty if every part has the label that was asked for. */
  note: string;
}
/** The labels that `request.labels` asks for; null without it, or for a LightBurn project, which is exported as it was drawn. */
export function partLabels(library: Document<Library>, request: Document<NestRequest>): PartLabels | null;
export interface JobSheetOptions {
  /** The unit of all sizes; 'mm' by default. */
  unit?: 'mm' | 'in';
  /** The names of each sheet's cut files, by the sheet's id in the layout. */
  files?: Record<string, string[]>;
}
/** A job sheet to print, as one HTML file without scripts or links: what to fetch, all parts, and every sheet with the number on each piece. */
export function jobSheet(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  options?: Document<JobSheetOptions>): string;
/** Which parts are on which sheet, how many and how large, as CSV for a spreadsheet: with decimalComma for a country where 1.5 is written 1,5. */
export function partsCsv(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  options?: { decimalComma?: boolean }): string;
export type OffcutMode = 'rectangular' | 'exact';
export interface OffcutOptions { mode?: OffcutMode; min_area_mm2?: number; min_dimension_mm?: number }
export interface Remnant {
  id: string;
  sheet_id: string;
  stock_id: string;
  mode: OffcutMode;
  width_mm: number;
  height_mm: number;
  area_mm2: number;
  origin_mm: Point;
  outline_mm: Polygon[];
}
export interface OffcutReport extends Required<OffcutOptions> { remnants: Remnant[]; total_area_mm2: number }
/** Find reusable stock. A null or omitted sheetId selects every used sheet. */
export function extractOffcuts(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  sheetId?: string | null, options?: Document<OffcutOptions>): OffcutReport;
/** Export one remnant on the SHEET layer. */
export function exportOffcut(remnant: Document<Remnant>, options?: { format?: 'svg' | 'dxf' }): string;

export interface Pricing {
  sheet_cost?: number | null;
  stock_costs?: Record<string, number>;
  material_cost_per_m2?: number | null;
  credit_offcut?: boolean;
  cut_speed_mm_per_min?: number | null;
  pierce_seconds?: number;
  machine_rate_per_hour?: number | null;
  setup_cost?: number;
  currency?: string | null;
}
interface CutTotals {
  placed_parts: number;
  outer_contours: number;
  hole_contours: number;
  open_contours: number;
  gross_cut_length_mm: number;
  common_line_saved_mm: number;
  net_cut_length_mm: number;
  placed_area_mm2: number;
  trailing_offcut_area_mm2: number;
  utilization: number;
  estimated_cut_seconds?: number | null;
}
export interface SheetQuote extends CutTotals {
  sheet_id: string;
  stock_id: string;
  width_mm: number;
  height_mm: number;
  pierce_count: number;
  sheet_area_mm2: number;
  trailing_offcut_height_mm: number;
  gross_material_cost?: number | null;
  offcut_credit?: number | null;
  net_material_cost?: number | null;
}
export interface CostBreakdown {
  currency: string;
  gross_material_cost: number;
  offcut_credit: number;
  net_material_cost: number;
  machine_cost: number;
  setup_cost: number;
  total_cost: number;
  cost_per_part?: number | null;
}
export interface JobQuote extends CutTotals {
  version: number;
  job_name: string;
  sheets_used: number;
  requested_parts: number;
  total_pierces: number;
  full_stock_area_mm2: number;
  material_area_mm2: number;
  costs?: CostBreakdown | null;
  sheets: SheetQuote[];
}
export interface QuoteResult { quote: JobQuote; csv: string; markdown: string }
/** Measure cut lengths and pierces. Named pricing fields enable optional costs. */
export function quoteLayout(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  pricing?: Document<Pricing>): QuoteResult;
/** Return the current reserved linear memory capacity of this instance, in bytes. */
export function memoryBytes(): number;
