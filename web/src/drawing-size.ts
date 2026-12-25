import type { ImportReport, ImportSelection, LibraryPart } from './types.js';

export const PIXEL_MM = 25.4 / 96;
export const ILLUSTRATOR_MM = 25.4 / 72;
const isSvg = (file: string) => /\.svg$/i.test(file);

/**
 * A drawing whose size is a guess: its largest part as read, and at the other likely scale.
 * `others` has every other likely scale: a drawing written by hand is often in mm.
 */
export interface GuessedSize {
  file: string; svg: boolean; likely: boolean; mm: number; otherMm: number; unit: number; otherUnit: number;
  others: { unit: number; mm: number }[];
}

/** Whether the unit of a file without one was chosen by hand. */
export const unitChosen = (file: string, choice?: ImportSelection) => (isSvg(file) ? choice?.svgUnitMm : choice?.dxfUnitMm) !== undefined;

export function guessedSize(file: string, report: ImportReport, choice?: ImportSelection): GuessedSize | null {
  const u = report.units;
  const units = u?.largest_dimension_in_drawing_units;
  // A factor on the size settles it as well.
  if (!u || u.declared || !units || report.scale || unitChosen(file, choice)) return null;
  const svg = isSvg(file);
  // A DXF without units is nearly always in mm; only a tiny one is worth a question.
  if (!svg && !u.possible_inches) return null;
  const otherUnit = svg ? ILLUSTRATOR_MM : 25.4;
  const others = (u.other_mm_per_unit ?? [otherUnit]).map((unit) => ({ unit, mm: units * unit }));
  return { file, svg, likely: !svg || !!u.likely_mm_per_unit, unit: u.mm_per_unit, otherUnit, mm: units * u.mm_per_unit, otherMm: units * otherUnit, others };
}

/** One question for all files that were probably made alike, about the one with the largest part. */
export function sizeQuestions(sizes: GuessedSize[]): { ask: GuessedSize; files: string[] }[] {
  const alike = new Map<string, GuessedSize[]>();
  for (const s of sizes) alike.set(`${s.svg}/${s.likely}`, [...(alike.get(`${s.svg}/${s.likely}`) ?? []), s]);
  return [...alike.values()].map((group) => ({ ask: group.reduce((a, b) => (b.mm > a.mm ? b : a)), files: group.map((s) => s.file) }));
}

export const withSvgOrDxfUnit = (file: string, choice: ImportSelection | undefined, mm: number): ImportSelection =>
  ({ ...choice, [isSvg(file) ? 'svgUnitMm' : 'dxfUnitMm']: mm });

/** The longest side of a drawing's parts, in mm. */
export const longestSide = (parts: Pick<LibraryPart, 'bounds_mm'>[]): number =>
  parts.reduce((longest, { bounds_mm: [x0, y0, x1, y1] }) => Math.max(longest, x1 - x0, y1 - y0), 0);

/** The `scale` that makes the longest side of a drawing's parts `mm` long; `report` has the one it is read with now. */
export function scaleTo(parts: Pick<LibraryPart, 'bounds_mm'>[], report: Pick<ImportReport, 'scale'>, mm: number): number | null {
  const now = longestSide(parts);
  return now > 0 && mm > 0 ? (mm / now) * (report.scale ?? 1) : null;
}

/** Messages about a unit that the question above asks, or that has been answered. */
export const isUnitMessage = (warning: string, file: string) => warning.startsWith(`${file}: `)
  && /^(no real size in the drawing; |no drawing units; |drawing units are missing and )/.test(warning.slice(file.length + 2));
