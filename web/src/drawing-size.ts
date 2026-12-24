import type { ImportReport, ImportSelection } from './types';

export const PIXEL_MM = 25.4 / 96;
export const ILLUSTRATOR_MM = 25.4 / 72;
const isSvg = (file: string) => /\.svg$/i.test(file);

/** A drawing whose size is a guess: its largest part as read, and at the other likely scale. */
export interface GuessedSize { file: string; svg: boolean; likely: boolean; mm: number; otherMm: number; unit: number; otherUnit: number }

/** Whether the unit of a file without one was chosen by hand. */
export const unitChosen = (file: string, choice?: ImportSelection) => (isSvg(file) ? choice?.svgUnitMm : choice?.dxfUnitMm) !== undefined;

export function guessedSize(file: string, report: ImportReport, choice?: ImportSelection): GuessedSize | null {
  const u = report.units;
  const units = u?.largest_dimension_in_drawing_units;
  if (!u || u.declared || !units || unitChosen(file, choice)) return null;
  const svg = isSvg(file);
  // A DXF without units is nearly always in mm; only a tiny one is worth a question.
  if (!svg && !u.possible_inches) return null;
  const otherUnit = svg ? ILLUSTRATOR_MM : 25.4;
  return { file, svg, likely: !svg || !!u.likely_mm_per_unit, unit: u.mm_per_unit, otherUnit, mm: units * u.mm_per_unit, otherMm: units * otherUnit };
}

/** One question for all files that were probably made alike, about the one with the largest part. */
export function sizeQuestions(sizes: GuessedSize[]): { ask: GuessedSize; files: string[] }[] {
  const alike = new Map<string, GuessedSize[]>();
  for (const s of sizes) alike.set(`${s.svg}/${s.likely}`, [...(alike.get(`${s.svg}/${s.likely}`) ?? []), s]);
  return [...alike.values()].map((group) => ({ ask: group.reduce((a, b) => (b.mm > a.mm ? b : a)), files: group.map((s) => s.file) }));
}

export const withSvgOrDxfUnit = (file: string, choice: ImportSelection | undefined, mm: number): ImportSelection =>
  ({ ...choice, [isSvg(file) ? 'svgUnitMm' : 'dxfUnitMm']: mm });

/** Messages about a unit that the question above asks, or that has been answered. */
export const isUnitMessage = (warning: string, file: string) => warning.startsWith(`${file}: `)
  && /^(no real size in the drawing; |no drawing units; |drawing units are missing and )/.test(warning.slice(file.length + 2));
