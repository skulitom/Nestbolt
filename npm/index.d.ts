/** Package failure categories. Engine messages retain their original wording. */
export type ErrorCode = 'invalid_argument' | 'engine' | 'trap' | 'callback' | 'not_initialized' | 'init';

/** A named argument on a boundary error, or a null field on an engine or lifecycle error. */
export class NestboltError extends Error {
  readonly code: ErrorCode;
  readonly field: string | null;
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

/** A drawing's file name and decoded contents. */
export interface DrawingFile { name: string; text: string }
export interface ImportOptions {
  tolerance?: number;
  /** Millimetres per SVG unit or pixel when the page has no real size: 25.4 / 96 by default; Adobe Illustrator counts 25.4 / 72. */
  svg_user_unit?: number;
  dxf_unit?: number;
  close_gaps_mm?: number | null;
  layers?: string[] | null;
  colors?: string[] | null;
  sheet_layers?: string[] | null;
  /** Layers of lines and text to engrave, or colours such as "#0000ff", "text" for all text, "open" for open lines or "around-holes" for closed outlines in a DXF part that have further ones inside: never cut, and kept in SVG and DXF exports. */
  engrave_layers?: string[] | null;
  /** Keep engraved text as text; an SVG's then stays out of DXF exports. By default it is drawn as single lines, which every laser program reads alike. */
  live_text?: boolean;
  /** Part ids to add a mirror image of, as the part `<id>-mirrored`: the right side to a left one. `importSheet` ignores it. */
  mirrored_copies?: string[] | null;
}

/** File-level importer details inside report are not promised. */
export interface FileReport { file: string; report: Record<string, unknown> }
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
  /** Preserved LightBurn project data. Its internal fields are not promised. */
  lightburn?: Record<string, unknown> | null;
}

/** Import part contours and their collision geometry in millimetres. */
export function importFiles(files: DrawingFile[], options?: Document<ImportOptions>): Library;
/** Inspect SVG or DXF channel selection and warnings for each file. */
export function inspectFiles(files: DrawingFile[], options?: Document<ImportOptions>): FileReport[];
/** Import stock outlines from decoded drawing text. */
export function importSheet(name: string, text: string, options?: Document<ImportOptions>): SheetImport;
/** Decode drawing bytes using the engine's DXF/XML encoding rules. */
export function decodeDrawing(name: string, bytes: Uint8Array | ArrayBuffer): string;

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
  quantity?: number;
  rotations?: Rotations;
  allow_mirror?: boolean;
  /** With `mode: 'fill_priority'`: every copy with a higher number goes before any with a lower one. 1 by default. */
  priority?: number;
}
export interface Margins { left: number; right: number; bottom: number; top: number }
export interface RequestSheet {
  id?: string | null;
  from_import?: string | null;
  width_mm?: number;
  height_mm?: number;
  count?: number | null;
  margins_mm?: Margins;
  defects_mm?: Polygon[];
  outline_mm?: Polygon[];
  /** Turns the drawn outline counterclockwise, for example to line up a leftover's grain. */
  turn_degrees?: 0 | 90 | 180 | 270;
  outline_tolerance_mm?: number;
  /** Fill these sheets before the others, such as a leftover; needs a count. */
  use_first?: boolean;
}
export interface LeadOptions {
  kerf_mm: number;
  length_mm?: number;
  style?: 'line' | 'arc';
  outer_angle_degrees?: number;
  hole_angle_degrees?: number;
}
/** Omit parts to select all imported parts with their default quantities. */
export interface NestRequest {
  sheets: RequestSheet[];
  parts?: RequestPart[];
  name?: string | null;
  spacing_mm?: number;
  edge_spacing_mm?: number;
  mode?: Mode;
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
  /** Splines and elliptical arcs in DXF files as circular arcs and lines, within 0.01 mm. */
  dxf_arcs?: boolean;
  /** DXF files in inches instead of millimetres. */
  dxf_inches?: boolean;
  /** Add a cut on layer OFFCUT that separates each sheet's unused part. */
  offcut_line?: OffcutLineOptions | null;
  /** Add cuts on layer SKELETON that break up the scrap between the parts for lifting it off. */
  skeleton_cuts?: SkeletonCutsOptions | null;
}
export interface OffcutLineOptions {
  /** One straight cut (default), or one that follows the parts in steps. */
  shape?: 'straight' | 'stepped';
  /** Distance from the parts, at least the part spacing (default 5). */
  gap_mm?: number;
}
/** The cut that separates one sheet's leftover, or why it has none. */
export interface OffcutLine {
  sheet_id: string;
  no_line?: 'too_small' | 'remnant';
  gap_mm: number;
  /** Corners in mm, Y up. */
  paths_mm: Point[][];
  length_mm: number;
  pieces: { width_mm: number; height_mm: number; area_mm2: number; outline_mm: Point[] }[];
}
export interface SkeletonCutsOptions {
  /** Of the cuts, on the sheet with its height upwards (default horizontal). */
  direction?: 'horizontal' | 'vertical';
  /** Pieces that they divide a sheet into, 2 to 50 (default 4). */
  pieces?: number;
  /** Width of the cut, 0.05 to 20: the cuts end three quarters of it before the parts. Leave it out with
   *  `lead_in` or `common_line`, whose kerf then counts; otherwise 0.3. */
  kerf_mm?: number | null;
}
/** The cuts that break up the scrap of a layout's sheets. */
export interface SkeletonCuts {
  direction: 'horizontal' | 'vertical';
  pieces: number;
  kerf_mm: number;
  /** The distance kept from parts and defects. */
  gap_mm: number;
  /** Right for a real cut this wide. A wider one goes into the parts, a narrower one can leave the scrap joined. */
  kerf_range_mm: [number, number];
  sheets: {
    sheet_id: string;
    no_cuts?: 'remnant' | 'no_scrap';
    piece_width_mm: number;
    piece_height_mm: number;
    count: number;
    /** Both ends of each cut in mm, Y up. */
    cuts_mm: [Point, Point][];
    length_mm: number;
    /** A defect stops a line: the scrap stays joined there. */
    defect_in_the_way?: boolean;
  }[];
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
  /** With `mode: 'fill_priority'`: the copies of each priority, the highest first. */
  placed_by_priority?: { priority: number; placed: number; requested: number }[];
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
  offcut_lines?: OffcutLine[];
  skeleton_cuts?: SkeletonCuts;
  /** With an offcut line or skeleton cuts: the metrics that count what is really left of the sheets. Compare layouts by the others. */
  metrics_as_cut?: Metrics;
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
  /** With repeatable: true, allow more real time for the same work. Defaults to seconds, maximum 3600. */
  timeLimitSeconds?: number;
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
  /** Present when the request asked for an offcut line. */
  offcut_lines?: OffcutLine[];
  skeleton_cuts?: SkeletonCuts;
  /** With an offcut line or skeleton cuts: the metrics that count what is really left of the sheets. Compare layouts by the others. */
  metrics_as_cut?: Metrics;
  /** Present when the request asked for a placement anchor, in layout sheet order. */
  placement_anchor?: AnchorMove[];
  /** The search that produced the layout, as `report.json` names it: `nestbolt-fill-count-v1` for "as many as fit". */
  algorithm: string;
  /** Present when a search did not run as asked, why, as `report.json` says it: the fixed-sheet search did not apply
   * (the general search ran instead), or the count search kept its last checked count. */
  unsupported?: string;
}
/** Nest synchronously. A positive preview interval permits layouts in progress events. */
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
/** Check the complete layout once and return each requested drawing in input order.
 * A failure rejects the whole batch. Uses the same format and outline defaults as exportSheet.
 */
export function exportSheets(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  files: readonly (SheetExportOptions & { sheetId: string })[]): string[];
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
export interface OffcutReport extends Required<OffcutOptions> {
  remnants: Remnant[];
  total_area_mm2: number;
  /** Sheets of which nothing counts as left: skeleton cuts run across them, and no offcut line keeps a piece. */
  cut_up?: string[];
}
/** Find reusable stock. A null or omitted sheetId selects every used sheet. */
export function extractOffcuts(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  sheetId?: string | null, options?: Document<OffcutOptions>): OffcutReport;
/** Export one remnant on the SHEET layer. */
export function exportOffcut(remnant: Document<Remnant>, options?: { format?: 'svg' | 'dxf' | 'dxf_inches' }): string;

export interface Pricing {
  sheet_cost?: number | null;
  stock_costs?: Record<string, number>;
  material_cost_per_m2?: number | null;
  credit_offcut?: boolean;
  cut_speed_mm_per_min?: number | null;
  /** Along score and engraving lines; without it, their time is left out. */
  mark_speed_mm_per_min?: number | null;
  /** Passes along every cut, each with its own pierce; 1 by default. */
  passes?: number | null;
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
  mark_length_mm?: number;
  estimated_mark_seconds?: number | null;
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
  /** Each design's own price; copies times price add up to the total. */
  parts?: { part_id: string; label?: string; copies: number; cost_each: number }[];
  /** Sheets of the layout without a price: these costs leave them out. */
  unpriced_sheets?: { stock_id: string; width_mm: number; height_mm: number; sheets: number }[];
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
  /** With `since`: how much more, or less if negative, than the earlier layout. */
  change?: QuoteChange;
  /** A machine rate or a pierce time was given without a `cut_speed_mm_per_min`: `estimated_cut_seconds` and
   * `machine_cost` leave out the cut length. */
  cut_uncounted?: boolean;
  /** The offcut figures count what the offcut line cuts off the last sheet. */
  offcut_behind_line?: boolean;
  /** What skeleton cuts add to the cut length and the pierces. */
  skeleton_cuts?: { cuts: number; length_mm: number };
  /** What to know before the costs go to a customer, such as sheets without a price or cutting without a speed. */
  warnings?: string[];
  sheets: SheetQuote[];
}
export interface QuoteChange {
  sheets: number;
  placed_parts: number;
  net_cut_length_mm: number;
  estimated_seconds?: number;
  material_cost?: number;
  machine_cost?: number;
  total_cost?: number;
}
/** An order as it was. Its own `pricing` goes by its own stock ids; without it, its sheets cost what the same sheets of the new layout do. */
export interface EarlierLayout { request: NestRequest; layout: Layout; pricing?: Pricing }
export interface QuoteResult { quote: JobQuote; csv: string; markdown: string }
/** Measure cut lengths and pierces. Named pricing fields enable optional costs. `since` adds what changed since an earlier layout. */
export function quoteLayout(library: Document<Library>, request: Document<NestRequest>, layout: Document<Layout>,
  pricing?: Document<Pricing>, since?: Document<EarlierLayout> | null): QuoteResult;
/** Return the current reserved linear memory capacity of this instance, in bytes. */
export function memoryBytes(): number;
