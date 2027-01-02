export type Point = [number, number];
export interface Polygon { outer: Point[]; holes: Point[][] }

export interface LibraryPart {
  id: string;
  source: string;
  /** The text that names it in a DXF drawing: on it, or beside it. */
  label?: string;
  polygon: Polygon;
  components?: Polygon[];
  area_mm2: number;
  bounds_mm: [number, number, number, number];
  holes: unknown[];
  /** SVG parts: contour colours and the elements that move with the part in SVG exports. */
  artwork?: { contour_colors: string[]; elements?: { svg: string; layer?: string; lettering?: boolean; transform: [number, number, number, number, number, number] }[] };
}
export interface SheetOutline { id: string; source: string; width_mm: number; height_mm: number; origin_mm: Point; outline_mm: Polygon[]; tolerance_mm: number }
export interface SheetImport { outlines: SheetOutline[]; warnings: string[]; imports: { file: string; report: ImportReport }[] }
export interface LightBurnProject { file: string; xml: string; unit_ids: string[]; fixed_top_level: number; mirror_x: boolean; mirror_y: boolean; layers: { index: number; image: boolean; name: string; mode: string; output: boolean; hidden: boolean; cuts: boolean; kerf_mm: number }[] }
export const partGeometry = (part: LibraryPart): Polygon[] => part.components?.length ? part.components : [part.polygon];
/** An import's `options` were applied to it. `chosen` is the choice they come from, when this version of the drawing could not
 * follow all of it. */
export interface Library { lightburn?: LightBurnProject; version: number; tolerance: number; parts: LibraryPart[]; warnings: string[]; imports?: { file: string; report: ImportReport; drawing?: string; options?: ImportSelection; chosen?: ImportSelection; newer?: NewerDrawing[] }[]; sheet_outlines?: SheetOutline[] }
/** A drawing was imported on another board later: the parts in which it differs from what `board` has of it.
 * Without any, only the numbers in the part ids can differ. */
export interface NewerDrawing { board: string; added: NamedSize[]; gone: NamedSize[] }
export interface NamedSize { id: string; size_mm: [number, number] }
export interface ImportReport {
  /** In warning order for this file. Older saved projects can omit this field. */
  entries?: ImportEntry[];
  silent_join_mm: number;
  close_gaps_mm: number | null;
  closed_gaps: { source: string; from_mm: Point; to_mm: Point; size_mm: number }[];
  open_contours: { source: string; start_mm: Point; end_mm: Point; end_gap_mm: number; suggested_close_gaps_mm: number | null }[];
  layers?: ImportChannel[];
  colors?: ImportChannel[];
  selection_mode?: string;
  holes_from_other_layers?: { holes: number; layers: string[]; shared: string[] };
  splitting_colors?: { color: string; rgb: string; outlines: number; holes: number; shared: boolean }[];
  outlines_around_parts?: { outlines: number; parts: string[]; taken: number };
  guessed_name?: string;
  cleanup?: { duplicate_segments_removed: number; zero_length_segments_removed: number; overlapping_segments_merged: number; closed_path_overlaps_preserved?: number };
  units?: { declared: boolean; mm_per_unit: number; largest_dimension_in_drawing_units: number | null; possible_inches: boolean; likely_mm_per_unit?: number | null } | null;
}
export interface ImportSource { layer: string; entity: string; id?: string | null }
export type SkipReason =
  | 'unsupported' | 'rational_spline' | 'invalid_spline' | 'hidden'
  | 'not_cut_geometry' | 'paper_space' | 'no_stroke_or_fill' | 'ignored_layer' | 'fill_only';
export type ImportEntry =
  | { kind: 'skipped'; source: ImportSource; reason: SkipReason; count: number }
  | { kind: 'not_selected'; layer: string; color: string; count: number }
  | { kind: 'unknown_block'; source: ImportSource; block: string }
  | { kind: 'unresolved_use'; source: ImportSource; href: string }
  | { kind: 'fit_point_spline'; source: ImportSource }
  | { kind: 'rational_spline_approximated'; source: ImportSource; within_mm: number }
  | { kind: 'polyline_width'; source: ImportSource }
  | { kind: 'outline_touches'; source: ImportSource; closed_under_mm: number }
  | { kind: 'outline_crosses'; source: ImportSource; at_mm?: Point | null }
  | { kind: 'degenerate_contour'; source: ImportSource }
  | { kind: 'overlaps_kept'; sources: ImportSource[] }
  | { kind: 'cleanup' }
  | { kind: 'gap_closed'; gap: number }
  | { kind: 'open_contour'; contour: number }
  | { kind: 'duplicate_handle'; handle: string; count: number }
  | { kind: 'undefined_layer'; layer: string; count: number }
  | { kind: 'units_missing' }
  | { kind: 'possible_inches' }
  | { kind: 'page_size_missing' }
  | { kind: 'svg_slice_not_clipped' }
  | { kind: 'open_artwork'; sources: ImportSource[] }
  | { kind: 'text_kept'; layer: string; character: string; count: number }
  | { kind: 'svg_text'; count: number }
  | { kind: 'artwork'; kept: number; parts: number; left_out: number };
export interface ImportChannel { name: string; entities: number; geometry_entities: number; selected_entities: number }
/** `unticked` are the cut layers that someone took out by hand since `layers` was first chosen. Others can be missing from
 * `layers` too, since the automatic choice had not ticked them. */
export interface ImportSelection { layers?: string[]; unticked?: string[]; colors?: string[]; dxfUnitMm?: number; svgUnitMm?: number; sheetLayers?: string[]; engraveLayers?: string[] }

export type Rotations =
  | { kind: 'free' }
  | { kind: 'list'; degrees: number[] }
  | { kind: 'step'; degrees: number };

export interface RequestPart { id: string; quantity: number; rotations: Rotations; allow_mirror: boolean; priority: number }
export interface Margins { left: number; right: number; bottom: number; top: number }
export interface RequestSheet {
  id?: string;
  from_import?: string;
  width_mm: number;
  height_mm: number;
  count?: number | null;
  margins_mm: Margins;
  defects_mm: Polygon[];
  /** A remnant's usable outline inside width x height; absent or empty is the full rectangle. */
  outline_mm?: Polygon[];
  outline_tolerance_mm?: number;
  /** Fill these sheets before the others; needs a count. */
  use_first?: boolean;
}
export type Mode = 'all' | 'fill_area' | 'fill_priority';
export interface NestRequest {
  name?: string;
  quick_start?: boolean;
  placement_anchor?: 'none' | 'bottom-left' | 'bottom-right';
  parts: RequestPart[];
  sheets: RequestSheet[];
  spacing_mm: number;
  common_line?: { kerf_mm?: number; tool_paths?: boolean; search_bonus?: boolean; allow_part_in_hole?: boolean };
  lead_in?: LeadOptions;
  edge_spacing_mm: number;
  mode: Mode;
  /** Splines and ellipses in DXF files as circular arcs, within 0.01 mm. Set for exports only. */
  dxf_arcs?: boolean;
  dxf_inches?: boolean;
  /** A cut on layer OFFCUT that separates each sheet's unused part. Set for files, prices and the view only. */
  offcut_line?: OffcutLineOptions;
  /** Cuts on layer SKELETON that break up the scrap between the parts. Set for files, prices and the view only. */
  skeleton_cuts?: SkeletonCutsOptions;
  /** Placements that stay where they are; the remaining copies are nested around them. */
  keep?: Layout;
  /** Ids of sheets in `keep` that are already cut: nothing is added to them. */
  cut_sheets?: string[];
}

export interface Transform { translation: Point; rotation_radians: number; mirrored: boolean }
export interface Placement { part_id: string; copy_index: number; sheet_id: string; transform: Transform }
export interface Layout { version: number; units: string; sheets: { id: string; stock_id: string }[]; placements: Placement[] }
export interface Metrics {
  sheets_used: number;
  placed_parts: number;
  requested_parts: number;
  normalized_material: number;
  utilization: number;
  material_area: number;
  placed_area: number;
  placed_priority: number;
  /** In a fill by priority: the copies of each priority, the highest first. */
  placed_by_priority?: { priority: number; placed: number; requested: number }[];
}
export interface Report { valid: boolean; violation_count: number; violations: { code: string; message: string; placements?: number[] }[]; metrics: Metrics | null }
export interface OffcutLineOptions { shape: 'straight' | 'stepped'; gap_mm: number }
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
/** `pieces` of each sheet, 2 to 50. The cuts end three quarters of the kerf before the parts: without `kerf_mm`, that of the
 * lead-ins or common lines, or 0.3. */
export interface SkeletonCutsOptions { direction: 'horizontal' | 'vertical'; pieces: number; kerf_mm?: number }
/** The cuts through one sheet's scrap, or why it has none. Without cuts and without `no_cuts`, a defect stops them all. */
export interface SkeletonSheet {
  sheet_id: string;
  no_cuts?: 'remnant' | 'no_scrap';
  /** The largest piece that the cuts leave. */
  piece_width_mm: number;
  piece_height_mm: number;
  count: number;
  /** Ends in mm, Y up. */
  cuts_mm: [Point, Point][];
  length_mm: number;
  /** A defect stops a cut: the scrap stays joined there. */
  defect_in_the_way?: true;
}
export interface SkeletonCuts {
  direction: SkeletonCutsOptions['direction'];
  pieces: number;
  kerf_mm: number;
  /** The distance from the parts. */
  gap_mm: number;
  /** The widths of cut that it is right for. */
  kerf_range_mm: [number, number];
  sheets: SkeletonSheet[];
}
/** What `validate` returns: the check, with the cutting reports of a valid layout. `metrics_as_cut`, with an offcut line or
 * skeleton cuts, are its figures with what is really left of the sheets: to show, never to compare results. */
export type CheckReport = Report & { common_line?: CommonLineReport[] | null; lead_in?: LeadReport | null; offcut_lines?: OffcutLine[]; skeleton_cuts?: SkeletonCuts; metrics_as_cut?: Metrics | null };
export interface CommonLineReport { sheet_id: string; kerf_mm: number; shared_length_mm: number; saved_length_mm: number; saved_fraction: number; cut_length_without_common_mm: number; cut_length_with_common_mm: number; contours_without_common: number; paths_with_common: number }
export interface LeadOptions { kerf_mm: number; length_mm: number; style: 'line' | 'arc'; outer_angle_degrees: number; hole_angle_degrees: number }
export type LeadPath = { kind: 'line'; from_mm: Point; to_mm: Point } | { kind: 'arc'; center_mm: Point; radius_mm: number; start_radians: number; sweep_radians: number };
export interface LeadReport {
  options: LeadOptions; expected_contours: number; reserved_contours: number; flagged_contours: number;
  validation: { valid: boolean; checked_contours: number; source_checked: boolean;
    coverage: { expected_contours: number; reserved_contours: number; flagged_contours: number } | null };
  parts: { part_id: string; copy_index: number; sheet_id: string; bounds_mm: [number, number, number, number];
    reservations: { contour_index: number; length_mm: number; shortened: boolean; paths: LeadPath[] }[];
    flags: { contour_index: number; reason: string }[] }[];
}
export interface AnchorMove {
  sheet_id: string;
  moved: boolean;
  dx_mm: number;
  dy_mm: number;
  reason?: 'already_anchored' | 'not_plain_stock' | 'reverted_report' | 'reverted_material' | 'reverted_leads';
}
export interface NestResult { layout: Layout; validation: Report; seed: number; seconds: number; repeatable: boolean; parts_in_holes: number; common_line?: CommonLineReport[] | null; lead_in?: LeadReport | null; placement_anchor?: AnchorMove[] | null;
  /** The search that produced the layout, as `report.json` names it. Absent in projects saved before the field existed. */
  algorithm?: string;
  /** Why a search did not run as asked: the fixed-sheet search did not apply (the general search ran instead), or the
   * count search could not add copies (it kept its last checked count). Absent when neither happened. */
  unsupported?: string | null }

/** The count search for "as many as fit": one design, fill_area, one rectangular sheet with Count 1. */
export const FILL_COUNT = 'nestbolt-fill-count-v1';

/** What failed imports took off the list, for when their drawings are opened again. `imports` say which layers were chosen for
 * the version before and what it held, also when no part of it was on this board. */
export interface Failed { parts: LibraryPart[]; asked: RequestPart[]; imports?: NonNullable<Library['imports']> }

/** The confirmed order, kept apart from the editable quantities and from the solver request. */
export interface OrderLine {
  board?: string;
  id: string;
  file: string;
  drawing: string;
  quantity: number;
}

export interface Project { lightburnOutline?: boolean;
  version: 1;
  name: string;
  order?: OrderLine[];
  /** Names from failed imports still awaiting a decision. No source data or error text. */
  unopened?: string[];
  library: Library | null;
  request: NestRequest;
  result: NestResult | null;
  /** Locked placements of the result, as `part_id#copy_index`. */
  locked?: string[];
  /** Sheets of the result that are already cut: their parts are locked, nothing is added, and the ZIP leaves them out. */
  cutSheets?: string[];
  /** The order when its first sheet was marked as cut, to price what changed since. */
  before?: { request: NestRequest; layout: Layout };
  /** Without a result: the locked placements that the next nest builds on. */
  kept?: Layout | null;
  failed?: Failed;
  /** The import choices of the drawings that failed; those of the others are with their imports. */
  choices?: Record<string, ImportSelection>;
  savedAt: string;
  /** Files show the sheet and its damaged areas, on layers SHEET and DEFECT. */
  sheetMarks?: boolean;
  /** DXF files have circular arcs in place of splines and ellipses. */
  dxfArcs?: boolean;
  /** DXF files are in inches, not mm. */
  dxfInches?: boolean;
  /** Cutting files separate each sheet's unused part. */
  offcutLine?: OffcutLineOptions;
  /** Cutting files break up the scrap between the parts. */
  skeletonCuts?: SkeletonCutsOptions;
  /** Questions about drawings that were answered without a change to their parts, as `answerTo` names them. */
  answered?: string[];
  /** With parts for several boards: the label of the one above, and the others. */
  board?: string;
  boards?: Board[];
}

/** The parts of a job that come from one board, with their own sheets, settings and result. */
export interface Board {
  label: string;
  /** Its place among the boards. */
  at: number;
  library: Library | null;
  request: NestRequest;
  result: NestResult | null;
  locked?: string[];
  cutSheets?: string[];
  /** The order when its first sheet was marked as cut, to price what changed since. */
  before?: { request: NestRequest; layout: Layout };
  /** Without a result: the locked placements that the next nest builds on. */
  kept?: Layout | null;
  failed?: Failed;
  choices?: Record<string, ImportSelection>;
  /** Not opened since the split: it takes over the sheet size and settings of the board before it. */
  fresh?: boolean;
}

/** A bundled example from web/public/examples/examples.json. */
export interface Example {
  id: string;
  title: string;
  summary: string;
  file: string;
  /** Copies by drawing element id; others get `default_quantity` or 1. */
  quantities: Record<string, number>;
  default_quantity?: number;
  rotations: Rotations;
  overrides?: Record<string, Rotations>;
  sheet: [number, number];
  margin: number;
  spacing: number;
  edge: number;
  seconds: number;
}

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
export interface OffcutReport {
  mode: OffcutMode;
  min_area_mm2: number;
  min_dimension_mm: number;
  total_area_mm2: number;
  remnants: Remnant[];
}

export interface Pricing {
  sheet_cost?: number;
  /** By stock id, for sizes with a price of their own. */
  stock_costs?: Record<string, number>;
  material_cost_per_m2?: number;
  credit_offcut?: boolean;
  cut_speed_mm_per_min?: number;
  /** Along score and engraving lines; without it, their time is left out. */
  mark_speed_mm_per_min?: number;
  passes?: number;
  pierce_seconds?: number;
  machine_rate_per_hour?: number;
  setup_cost?: number;
  currency?: string;
}
export interface SheetQuote {
  sheet_id: string;
  stock_id: string;
  width_mm: number;
  height_mm: number;
  placed_parts: number;
  outer_contours: number;
  hole_contours: number;
  open_contours: number;
  pierce_count: number;
  gross_cut_length_mm: number;
  common_line_saved_mm: number;
  net_cut_length_mm: number;
  placed_area_mm2: number;
  sheet_area_mm2: number;
  utilization: number;
  trailing_offcut_area_mm2: number;
  trailing_offcut_height_mm: number;
  estimated_cut_seconds?: number;
  gross_material_cost?: number;
  offcut_credit?: number;
  net_material_cost?: number;
  mark_length_mm?: number;
  estimated_mark_seconds?: number;
}
export interface CostBreakdown {
  currency: string;
  gross_material_cost: number;
  offcut_credit: number;
  net_material_cost: number;
  machine_cost: number;
  setup_cost: number;
  total_cost: number;
  cost_per_part?: number;
  /** Each design's own price; copies times price add up to the total. */
  parts?: { part_id: string; label?: string; copies: number; cost_each: number }[];
  /** Sheets of the layout without a price: these costs leave them out. */
  unpriced_sheets?: { stock_id: string; width_mm: number; height_mm: number; sheets: number }[];
}
export interface JobQuote {
  version: number;
  job_name: string;
  sheets_used: number;
  placed_parts: number;
  requested_parts: number;
  outer_contours: number;
  hole_contours: number;
  open_contours: number;
  total_pierces: number;
  gross_cut_length_mm: number;
  common_line_saved_mm: number;
  net_cut_length_mm: number;
  placed_area_mm2: number;
  full_stock_area_mm2: number;
  material_area_mm2: number;
  trailing_offcut_area_mm2: number;
  utilization: number;
  estimated_cut_seconds?: number;
  mark_length_mm?: number;
  estimated_mark_seconds?: number;
  costs?: CostBreakdown;
  /** Compared with the order when its first sheet was marked as cut. */
  change?: { sheets: number; placed_parts: number; estimated_seconds?: number; total_cost?: number };
  /** A machine rate or a pierce time without a cutting speed: the time and the machine cost leave out the cut length. */
  cut_uncounted?: boolean;
  /** The offcut figures are those of the piece behind the offcut line. */
  offcut_behind_line?: boolean;
  /** What skeleton cuts add to the cut length and the pierces above. */
  skeleton_cuts?: { cuts: number; length_mm: number };
  /** The engine's sentences about what the costs leave out. The app says the same in its own words. */
  warnings?: string[];
  sheets: SheetQuote[];
}
/** What this browser remembers: `sizes` has the price of sheet sizes, by `sizeKey`. One that was emptied is null: it has
 * no price, also not that of other sheets. */
export interface ShopPricing extends Omit<Pricing, 'stock_costs'> { sizes?: Record<string, number | null> }
export interface QuoteResult { quote: JobQuote; csv: string; markdown: string }
export interface SheetPreset { label: string; w: number; h: number; margin: number }
