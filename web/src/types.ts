export type Point = [number, number];
export interface Polygon { outer: Point[]; holes: Point[][] }

export interface LibraryPart {
  id: string;
  source: string;
  /** What the drawing calls it. The engine's `part_names` finds the name to show. */
  name?: string;
  polygon: Polygon;
  components?: Polygon[];
  area_mm2: number;
  bounds_mm: [number, number, number, number];
  holes: unknown[];
  /** SVG parts: contour colours and the elements that move with the part in SVG exports. */
  artwork?: { contour_colors: string[]; elements?: { svg: string; layer?: string; transform: [number, number, number, number, number, number] }[] };
}
export interface SheetOutline { id: string; source: string; width_mm: number; height_mm: number; origin_mm: Point; outline_mm: Polygon[]; tolerance_mm: number }
/** What a drawing is called among others, from `nameFiles`: parts are `<stem>-<n>`. */
export interface FileName { name: string; stem?: string; given_name?: string }
/** A drawing to import. `scale`, a factor on its size, and the `layers` to cut are its own, in place of those for all. */
export interface DrawingFile extends FileName { text: string; scale?: number; layers?: string[] }
/** `file` has folders or a number where another file has the same name; `given_name` is its own then. */
export interface FileImport { file: string; stem?: string; given_name?: string; report: ImportReport; quantity_in_name?: number }
export interface SheetImport { outlines: SheetOutline[]; warnings: string[]; imports: FileImport[] }
export interface LightBurnProject { file: string; xml: string; unit_ids: string[]; fixed_top_level: number; mirror_x: boolean; mirror_y: boolean; layers: { index: number; image: boolean; name: string; mode: string; output: boolean; hidden: boolean; cuts: boolean; kerf_mm: number }[] }
export const partGeometry = (part: LibraryPart): Polygon[] => part.components?.length ? part.components : [part.polygon];
export interface Library { lightburn?: LightBurnProject; version: number; tolerance: number; parts: LibraryPart[]; warnings: string[]; imports?: FileImport[]; sheet_outlines?: SheetOutline[] }
export interface ImportReport {
  /** In warning order for this file. Older saved projects can omit this field. */
  entries?: ImportEntry[];
  silent_join_mm: number;
  close_gaps_mm: number | null;
  closed_gaps: { source: string; from_mm: Point; to_mm: Point; size_mm: number }[];
  open_contours: { source: string; layer?: string; start_mm: Point; end_mm: Point; end_gap_mm: number; suggested_close_gaps_mm: number | null }[];
  layers?: ImportChannel[];
  colors?: ImportChannel[];
  selection_mode?: string;
  cleanup?: { duplicate_segments_removed: number; zero_length_segments_removed: number; overlapping_segments_merged: number; closed_path_overlaps_preserved?: number };
  /** The factor that was asked for on top of the drawing's own size; `units.mm_per_unit` has it. */
  scale?: number;
  units?: { declared: boolean; mm_per_unit: number; largest_dimension_in_drawing_units: number | null; possible_inches: boolean; likely_mm_per_unit?: number | null;
    /** Where the size is a guess: the other likely readings, the likeliest first. */
    other_mm_per_unit?: number[] } | null;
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
  | { kind: 'outline_crosses'; source: ImportSource }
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
  | { kind: 'artwork'; kept: number; parts: number; left_out: number }
  /** Layers named like cuts would have lost outlines on `layers`, so these are cut too. */
  | { kind: 'outlines_taken'; cut_layers: string[]; layers: string[]; outlines: number }
  | { kind: 'border_left_out'; layer: string; outlines: number }
  | { kind: 'left_out_of_sheet'; layers: string[]; lines: number }
  /** The file has no proper end; if not `shapes_complete`, some may be missing. */
  | { kind: 'end_missing'; shapes_complete: boolean }
  | { kind: 'scaled'; factor: number }
  /** A line follows the edge of each part all round: `solidParts` makes them solid. */
  | { kind: 'thin_rings'; parts: string[]; drawn_twice: boolean; narrowest_mm: number; widest_mm: number }
  | { kind: 'same_outline'; pairs: [string, string][]; apart_mm: number }
  | { kind: 'repeated_outlines'; sources: ImportSource[] }
  | { kind: 'fills_hole'; pairs: [string, string][]; apart_mm: number }
  | { kind: 'holes_twice'; parts: string[]; apart_mm: number }
  | { kind: 'made_solid'; parts: string[]; left_out: number; marks: number; absorbed?: string[]; unchanged?: string[] }
  | { kind: 'sheet_edge_twice'; apart_mm: number }
  | { kind: 'too_many_points'; source: ImportSource; points: number };
export interface ImportChannel { name: string; entities: number; geometry_entities: number; selected_entities: number }
export interface ImportSelection { layers?: string[]; colors?: string[]; dxfUnitMm?: number; svgUnitMm?: number; sheetLayers?: string[]; engraveLayers?: string[];
  /** A factor on the drawing's size, whatever unit it states. */
  scale?: number;
  /** Ids of parts that are one solid piece: inner lines are no holes. */
  solidParts?: string[];
  /** The quantity in the file's name is not one. */
  ignoreQuantity?: boolean }

export type Rotations =
  | { kind: 'free' }
  | { kind: 'list'; degrees: number[] }
  | { kind: 'step'; degrees: number };

export interface RequestPart {
  id: string;
  /** What to call it on the job sheet, on labels and in reports. */
  name?: string;
  quantity: number;
  rotations: Rotations;
  allow_mirror: boolean;
  priority: number;
}
export interface Margins { left: number; right: number; bottom: number; top: number }
export interface RequestSheet {
  id?: string;
  /** What it is called, such as what is written on a leftover. */
  name?: string;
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
  /** A roll (rolls.ts): the width goes across it, and the parts are packed from its end. */
  roll?: boolean;
}
/** A piece to cut off a roll: the sheet of the layout that it is. */
export interface CutOff { sheet_id: string; width_mm: number; length_mm: number }
/** What the app knows of a sheet size beside what the engine asks for. */
export interface SheetOrigin {
  /** What the job began with, while nobody chose or changed it: a sheet from the list takes its place. */
  start?: 'plain' | 'last' | 'example';
  /** Where a leftover is from: a drawing, or the job that left it. */
  from?: string;
  /** The sheet of the layout that it is the rest of. */
  rest?: string;
  /** Which leftover of the shelf it is (shelf.ts), and this taking of it: that one is used up when its sheets are cut. */
  leftover?: string;
  take?: string;
  /** Its drawing does not say how large it is. It is as long as it was read, or this many `times` as long. */
  guess?: { svg: boolean; times: number };
  /** Closed lines inside it, on these layers, that nobody has called bad spots yet. */
  marks?: { layers: string[]; spots: Polygon[] };
  /** The other outlines of its drawing, while it can be one of them. */
  others?: SheetOutline[];
  /** How much there is of a roll; without it, as much as the parts need. */
  length?: number;
  /** It is as long as a roll, but none. */
  flat?: boolean;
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
  /** The person agreed to a layout without some of the parts: it can be nested, exported, quoted and measured, and stays
   * invalid. Only in mode `all`. */
  allow_missing?: boolean;
  /** Placements that stay where they are; the remaining copies are nested around them. */
  keep?: Layout;
  /** Ids of sheets in `keep` that are already cut: nothing is added to them. */
  cut_sheets?: string[];
  /** Text on every piece, on layer LABEL of the SVG and DXF files. */
  labels?: Labels;
}
export interface Labels { text?: 'number' | 'name'; height_mm?: number }

/** The number and the name of a part, alike in labels, on the job sheet and in the table of parts (engine: `part_names`). */
export interface PartName { id: string; number: number; name: string }
/** A part's label in the part's own frame, in mm with Y up. */
export interface PartLabel {
  id: string;
  text: string;
  height_mm: number;
  center_mm: Point;
  angle_degrees: number;
  /** Its strokes as SVG path data, and those of a copy that is placed mirrored, on which they read the right way round. */
  path: string;
  mirrored_path: string;
}
/** What the files have on layer LABEL (engine: `part_labels`, null without `labels` or for a LightBurn project). */
export interface PartLabels {
  layer: string;
  color: string;
  labels: PartLabel[];
  /** Parts with their number in place of their name, and parts with no room for a label; `note` says it in words. */
  numbered: PartName[];
  without: PartName[];
  note: string;
}
/** For the engine's `job_sheet`: the unit of its sizes, and the cut files of each sheet by the sheet's id. */
export interface JobSheetOptions { unit?: 'mm' | 'in'; files?: Record<string, string[]> }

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
}
export interface Report { valid: boolean; violation_count: number; violations: { code: string; message: string; placements?: number[] }[]; metrics: Metrics | null;
  /** The layout was changed by hand and the validator has not answered yet. Only the app sets it, with `valid` false and the metrics of before. */
  pending?: boolean }
/** Why copies of a part have no place. `too_large` and `too_little_area` are certain; `not_found` is not. */
export type MissingReason = 'too_large' | 'too_little_area' | 'not_found';
export interface MissingPart { id: string; missing: number; requested: number; width_mm: number; height_mm: number; reason: MissingReason }
/** What a nest of every part has no place for. */
export interface Missing {
  reason: MissingReason;
  /** The same in words, with what helps. */
  message: string;
  /** False when the nest was refused at once, because it is certain to lack parts. `parts` then names only the ones that
   * are too large, and the layout holds at most the kept parts. */
  searched: boolean;
  parts: MissingPart[];
  /** Width and height of the largest sheet inside its margins and edge spacing. */
  largest_sheet_mm: [number, number];
  /** Only when the sheets are certainly too few. */
  area?: { parts_mm2: number; sheets_mm2: number; sheets: number; sheets_needed: number };
  /** The figures of what has a place; the check has none. */
  metrics: Metrics;
}
/** What `validate` returns: the check, with the cutting reports of a valid layout, or with what a layout lacks when nothing
 * else is wrong with it. */
export type CheckReport = Report & { common_line?: CommonLineReport[] | null; lead_in?: LeadReport | null; missing?: Missing; left_out?: MissingPart[]; cut_off?: CutOff[] };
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
  unsupported?: string | null;
  /** Present when not every part has a place, in mode `all`: the check then says that the layout is not valid. */
  missing?: Missing;
  /** Present when a fill mode with several parts left some out. */
  left_out?: MissingPart[];
  /** The time ended before every part had been tried, so more may fit. */
  cut_short?: boolean;
  /** The pieces to cut off the rolls. */
  cut_off?: CutOff[] }

/** The count search for "as many as fit": one design, fill_area, one rectangular sheet with Count 1. */
export const FILL_COUNT = 'nestbolt-fill-count-v1';

/** A parts list's text from its file, and which sheet of a workbook it is. */
export interface ListText { text: string; sheet: string | null; sheets: string[]; notes: string[] }
export interface ListedPart { id: string; quantity: number; grain?: 'length' | 'width' }
/** How a parts list was read (crates/core/src/project/list.rs). */
export interface ListReport {
  columns: string;
  parts: ListedPart[];
  /** With parts of several materials: those of each. */
  boards: { label: string; parts: ListedPart[] }[];
  added: string[];
  problems: { line: number; row: string; reason: string }[];
  /** Drawings that the list does not speak of, because it has only sizes: they are parts of the job too. */
  beside: string[];
  /** Drawings that the list leaves out. */
  unlisted: string[];
  notes: string[];
}

/** A parts list of the job, as text: it can be changed and used again. */
export interface PartsList {
  /** Its file, or `TYPED`. The rectangles and discs it adds have `<name>#...` as their source. */
  name: string;
  text: string;
  /** Millimetres per unit of the sizes that state none. */
  unit_mm: number;
  /** What it asked for when it was last used, for one set, by board and part. A quantity changed in the parts table
   * since then stays, unless it was changed in the list too. */
  asked?: Record<string, number>;
  /** How many of its rows could not be used then. */
  unusable?: number;
}

/** What a saved project keeps of a board, or of a job without boards. */
export interface SavedBoard {
  library: Library | null;
  request: NestRequest;
  result: NestResult | null;
  /** Locked placements of the result, or of `kept`, as `part_id#copy_index`. */
  locked?: string[];
  /** Sheets that are already cut: their parts are locked, nothing is added, and the ZIP leaves them out. */
  cutSheets?: string[];
  /** Without a result: the locked parts of the layout before the last change, for the next nest to build on. */
  kept?: Layout;
  /** The result was changed by hand. */
  edited?: boolean;
  /** What was chosen for each drawing. */
  choices?: Record<string, ImportSelection>;
  /** The layers and colours of the drawings in `files`. */
  inventory?: NonNullable<Library['imports']>;
  /** What the app knows of the sheet sizes, by their ids. */
  origins?: Record<string, SheetOrigin>;
  /** What is said above the sheet sizes (`SheetMessage` in job.ts). */
  sheetMessages?: (string | { sheet: number; source: string; width_mm: number; height_mm: number })[];
}

export interface Project extends SavedBoard { lightburnOutline?: boolean;
  version: 1;
  name: string;
  savedAt: string;
  /** The drawings, to read them again with other choices. Absent in projects saved before the field existed, and when
   * they are too large to keep (`MOST_TEXT` in job.ts). */
  files?: { name: string; text: string }[];
  /** Drawings of the last import that were left out, with the engine's message. */
  failures?: { file: string; message: string }[];
  /** The gaps that were closed in the drawings, up to this many millimetres. */
  closeGaps?: boolean;
  gapLimit?: number;
  /** How many times to make everything: every quantity includes it. Absent for once. */
  sets?: number;
  lists?: PartsList[];
  /** With parts for several boards: the label of the one above, and the others. */
  board?: string;
  boards?: Board[];
}

/** The parts of a job that come from one board, with their own sheets, settings and result. */
export interface Board extends SavedBoard {
  label: string;
  /** Its place among the boards. */
  at: number;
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
  material_cost_per_m2?: number;
  credit_offcut?: boolean;
  cut_speed_mm_per_min?: number;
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
  costs?: CostBreakdown;
  sheets: SheetQuote[];
}
export interface QuoteResult { quote: JobQuote; csv: string; markdown: string }
export interface SheetPreset { label: string; w: number; h: number; margin: number; roll?: boolean }
