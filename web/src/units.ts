// Display units. Only what the app shows and takes changes: requests, nests,
// exports and saved projects always hold millimetres.

export type Unit = 'mm' | 'in';

export const MM_PER_INCH = 25.4;

/** The address's `units` value when it is exactly `mm` or `in`, as LightBurn fills `{units}`; anything else is ignored. */
export function unitFromAddress(search: string): Unit | null {
  const value = new URLSearchParams(search).get('units');
  return value === 'mm' || value === 'in' ? value : null;
}

/**
 * A typed length in millimetres. Inches are multiplied by 25.4 and rounded to 1e-6 mm:
 * 24 * 25.4 is 609.5999999999999 in JavaScript, and the request should say 609.6.
 */
export function toMm(value: number, unit: Unit): number {
  if (unit === 'mm' || !Number.isFinite(value)) return value;
  return Math.round(value * MM_PER_INCH * 1e6) / 1e6;
}

/**
 * A length for an input box. Millimetres stay as they are. Inches keep six decimals below 1 in, five
 * below 10 in and four above, so they fit the box and a value typed with that many decimals reads back
 * as typed (609.6 mm is 24, 600 mm is 23.622, and a 0.1 mm kerf is 0.003937).
 */
export function fromMm(mm: number, unit: Unit): number {
  if (unit === 'mm' || !Number.isFinite(mm)) return mm;
  const value = mm / MM_PER_INCH;
  return Number(value.toFixed(Math.abs(value) < 1 ? 6 : Math.abs(value) < 10 ? 5 : 4));
}

const trimmed = (text: string) => (text.includes('.') ? text.replace(/0+$/, '').replace(/\.$/, '') : text);

/** Inches to three significant digits below one inch (0.1 mm is 0.00394 in), three decimals above. */
function inches(mm: number): string {
  const value = mm / MM_PER_INCH;
  if (!Number.isFinite(value) || value === 0) return '0';
  const digits = Math.abs(value) >= 1 ? 3 : Math.min(10, 2 - Math.floor(Math.log10(Math.abs(value))));
  return trimmed(value.toFixed(digits));
}

/**
 * A length to read, without its unit. With `mmDigits` the millimetres are fixed to that many decimals as
 * before, and inches get two more (offcut 300 mm reads 11.81 in). Without it the millimetres are shown as
 * they are stored and inches to three significant digits (Kerf 0.1 mm reads 0.00394).
 */
export function lengthText(mm: number, unit: Unit, mmDigits?: number): string {
  if (unit === 'mm') return mmDigits === undefined ? String(mm) : mm.toFixed(mmDigits);
  if (mmDigits === undefined) return inches(mm);
  return trimmed((mm / MM_PER_INCH).toFixed(mmDigits + 2));
}

/** A length with its unit: "24 in", "609.6 mm". */
export const withUnit = (mm: number, unit: Unit, mmDigits?: number) => `${lengthText(mm, unit, mmDigits)} ${unit}`;

/** Width and height to read: "600 × 300 mm". */
export const sizeText = (width: number, height: number, unit: Unit) =>
  `${[width, height].map((mm) => trimmed(lengthText(mm, unit, 1))).join(' × ')} ${unit}`;

/** An area: cm² with one decimal, or in² with two. */
export const areaText = (mm2: number, unit: Unit) =>
  unit === 'mm' ? `${(mm2 / 100).toFixed(1)} cm²` : `${(mm2 / (MM_PER_INCH * MM_PER_INCH)).toFixed(2)} in²`;

/** A cut length for the quote's summary: metres, or feet in inch mode, with two decimals. */
export const cutLengthText = (mm: number, unit: Unit) =>
  unit === 'mm' ? `${(mm / 1000).toFixed(2)} m` : `${(mm / (12 * MM_PER_INCH)).toFixed(2)} ft`;

/** The arrow-key nudge in millimetres: 0.1, 1 or 10 mm, or 0.01, 0.1 or 1 in, with Alt, alone and with Shift. */
export function nudgeStep(unit: Unit, event: { altKey: boolean; shiftKey: boolean }): number {
  const step = event.altKey ? 0.1 : event.shiftKey ? 10 : 1;
  return unit === 'mm' ? step : toMm(step / 10, unit);
}

/** An input's limits in each unit. Inch steps are chosen to read well, not converted exactly. */
export interface LengthLimits {
  mm: { min?: number; max?: number; step?: number };
  in: { min?: number; max?: number; step?: number };
}
