import { asSheet, chained, crossings, distance, doubt, farthest, inverse, measureBy, measureByLength, onMaterial, straightSide, through } from './photo-geometry.js';
import type { Measure, NoRectangle, PhotoSheet } from './photo-geometry.js';
import type { Point } from './types.js';

// What a person has said about a photo in the window "Outline from a photo", and what follows from it. Places are in
// pixels of the photo until the piece is worked out from them.

/** What of a known size can be seen in the photo. */
export type Known = 'a4' | 'letter' | 'card' | 'rectangle' | 'length';
export const SIZES = { a4: [297, 210], letter: [279.4, 215.9], card: [85.6, 53.98] } as const;

/** A corner of the paper, or an end of the known length, and how far from there it can be. One that is `kept` was moved there with care, and stays. */
export interface Mark { at: Point; error: number; kept?: boolean }

/** All that was said. It is replaced and never changed, so that every step can be taken back. */
export interface Work {
  known: Known;
  /** The typed sides of a rectangle and the typed length, in millimetres; 0 before they are typed. */
  sides: readonly [number, number]; length: number;
  /** The rectangle is what the piece lies on, a machine's bed or a mat: the piece stays where it is on it. */
  bed: boolean;
  /** Four for each sheet of paper, in any order, or the two ends of the length. Those of the last sheet may not all be there. */
  marks: readonly Mark[];
  /** The long side of the paper is where its short one was taken to be. */
  exchanged: boolean;
  /** What was asked about the paper is answered: which one it is, or which of its sides is the long one. */
  sure: boolean;
  /** The edge of the piece, and whether its last point is joined to the first. */
  outline: readonly Point[]; closed: boolean;
  /** How far each point of the outline can be from the edge. */
  fuzz: readonly number[];
  spots: readonly (readonly Point[])[];
  /** The bad spot that is being drawn. */
  draft: readonly Point[];
  /** The clicks from which the edge was found, as part of the piece and not, what was found, and the lines of it that nobody can be sure of. */
  found: { piece: readonly Point[]; other: readonly Point[]; outline: readonly Point[]; spots: readonly (readonly Point[])[]; faint: readonly (readonly [Point, Point])[] };
  /** Two points of the outline, and the length between them as it was measured on the real piece. */
  real: { ends: readonly [Point, Point]; mm: number } | null;
  /** What the sheet is straight to: the paper, or the longest straight side of the piece. null is as it suits the piece. */
  lying: 'paper' | 'side' | null;
}

/** Nothing is said of the edge. */
export const NO_EDGE = { outline: [], closed: false, fuzz: [], spots: [], draft: [], found: { piece: [], other: [], outline: [], spots: [], faint: [] } } satisfies Partial<Work>;
export const begin = (known: Known): Work => ({ known, sides: [0, 0], length: 0, bed: true, marks: [], exchanged: false, sure: false,
  ...NO_EDGE, real: null, lying: null });

/** So many marks belong together. */
export const inGroup = ({ known }: Work) => (known === 'length' ? 2 : 4);
export const groups = (work: Work): Mark[][] => {
  const n = inGroup(work);
  return Array.from({ length: Math.ceil(work.marks.length / n) }, (_, i) => work.marks.slice(n * i, n * (i + 1)));
};
/** The sheet is the rectangle, and the piece stays where it lies on it. */
export const onBed = ({ known, bed }: Work) => known === 'rectangle' && bed;

type Size = readonly [number, number];

/** How the photo is measured, or what is missing for that. */
export type Measured = Measure | NoRectangle | 'marks' | 'sizes';

export function measureWith(work: Work, picture: Size): Measured {
  const n = inGroup(work);
  const points = work.marks.map((m) => m.at);
  // A sheet of paper counts when its last corner is there.
  const whole = Array.from({ length: Math.floor(points.length / n) }, (_, i) => points.slice(n * i, n * (i + 1)));
  if (!whole.length) return 'marks';
  if (work.known === 'length') return work.length > 0 ? measureByLength(whole[0][0], whole[0][1], work.length) : 'sizes';
  const sides = work.known === 'rectangle' ? work.sides : SIZES[work.known];
  return sides[0] > 0 && sides[1] > 0 ? measureBy(whole, sides, picture, work.exchanged) : 'sizes';
}

/** How much strain the errors of the marks alone can make, in about 19 of 20 photos. */
function handStrain({ marks }: Work, { strain, again }: Measure): number {
  const points = marks.map((m) => m.at);
  return 2.5 * Math.hypot(...marks.flatMap(({ at: [x, y], error }, i) => ([[x + error, y], [x, y + error]] as Point[]).map((to) => (
    again(points.map((p, j) => (j === i ? to : p))).strain - strain))));
}

/** Whether no camera can have seen the paper like this. A little strain comes from lenses that bend. */
const isStrange = (work: Work, measure: Measure) => measure.strain > 0.02 + handStrain(work, measure);

/** Whether several sheets of paper are where their sizes put them, but for the errors of a hand and of a lens. */
const fitTogether = ({ marks }: Work, { off }: Measure) => off < 6 + 4 * Math.max(...marks.map((m) => m.error));

/** The other paper, when the corners fit that one, and the one that was chosen only with more error than a hand has. */
function betterPaper(work: Work, picture: Size): 'a4' | 'letter' | null {
  if (work.known !== 'a4' && work.known !== 'letter') return null;
  const known = work.known === 'a4' ? 'letter' : 'a4';
  const other = { ...work, known } as const;
  const [chosen, instead] = [work, other].map((w) => measureWith({ ...w, exchanged: false }, picture));
  if (typeof chosen === 'string' || typeof instead === 'string') return null;
  if (!fitTogether(work, instead)) return null;
  const hand = handStrain(other, instead);
  return !fitTogether(work, chosen) || (chosen.strain > 0.015 && chosen.strain ** 2 > instead.strain ** 2 + hand ** 2 && instead.strain < 0.02 + hand) ? known : null;
}

/** Whether a camera can have seen the paper with its long side where its short one was taken to be, just as well. */
function eitherWay(work: Work, picture: Size): boolean {
  if (work.marks.length !== 4) return false;
  const other = measureWith({ ...work, exchanged: !work.exchanged }, picture);
  // From farther to the side than this nobody takes such a photo.
  return typeof other !== 'string' && other.size![0] !== other.size![1] && other.tilt < 50 && !isStrange(work, other);
}

/**
 * What there is to ask about the paper: whether it is the one named here, or lies the other way round, or whether the
 * corners are right, because several sheets do not fit each other or because no camera sees one like this.
 */
export type Question = 'a4' | 'letter' | 'way' | 'apart' | 'strange';
/** Some questions have an answer that settles them, and the size is not known before it. */
export const isOpen = (ask: Question | null) => ask === 'a4' || ask === 'letter' || ask === 'way';

/** The first question that there is, or null. */
export function toAsk(work: Work, picture: Size, measure: Measure): Question | null {
  if (work.known === 'length') return null;
  const paper = work.sure ? null : betterPaper(work, picture);
  if (paper) return paper;
  if (!fitTogether(work, measure)) return 'apart';
  if (isStrange(work, measure)) return 'strange';
  return !work.sure && eitherWay(work, picture) ? 'way' : null;
}

/** The piece in true size. */
export interface Piece {
  sheet: PhotoSheet;
  /** Two points of the outline to be measured on the real piece, in the photo, and the length between them by the photo alone. */
  ends: readonly [Point, Point]; length: number;
  /** Where the outline or a bad spot crosses or touches itself, in the photo. */
  crossed: Point[];
  /** What the sheet is straight to. */
  lying: 'paper' | 'side';
  /** How far it goes over the border of the rectangle that it lies on, as a share of that; 0 when it lies on none. */
  over: number;
}

/** What was measured on the real piece counts as long as both its points are where they were. */
export const measuredLength = ({ real, outline }: Work) => (real?.ends.every((p) => outline.includes(p)) ? real : null);

/** The piece as far as it is drawn; null as long as something is missing, or when it goes on beyond the horizon. */
export function pieceOf(work: Work, measure: Measure): Piece | null {
  const { outline, spots } = work;
  const flat = onMaterial(measure, outline);
  const flatSpots = spots.map((spot) => onMaterial(measure, spot));
  if (!work.closed || !flat || flat.length < 3 || !flatSpots.every((spot) => spot !== null)) return null;
  const real = measuredLength(work);
  const [a, b] = real ? real.ends.map((p) => flat[outline.indexOf(p)]) : farthest(flat);
  const length = distance(a, b);
  const bed = onBed(work) ? measure.size : null;
  // A board is measured along its sides, and a hide has none.
  const side = straightSide(flat);
  const lying = work.lying ?? (side.length > 0.4 * distance(...farthest(flat)) ? 'side' : 'paper');
  const sheet = asSheet(flat, flatSpots, { scale: real ? real.mm / length : 1, radians: lying === 'side' && !bed ? side.radians : 0, bed });
  const toPhoto = chained(inverse(sheet.toSheet), measure.toPicture);
  const crossed = [...sheet.outline_mm, ...sheet.defects_mm].flatMap((ring) => crossings(ring.outer).map((p) => through(toPhoto, p)));
  const over = bed ? Math.max(0, ...flat.map((p) => through(sheet.toSheet, p)).flatMap((p) => p.map((v, k) => Math.abs(v / bed[k] - 0.5) - 0.5))) : 0;
  return { sheet, ends: [outline[flat.indexOf(a)], outline[flat.indexOf(b)]], length, crossed, lying, over };
}

/**
 * How far off the piece can be at its worst place, in millimetres. Corners that do not fit what was said of them are
 * farther off than a hand is: so far that it explains what does not fit.
 */
export function offBy(work: Work, measure: Measure, picture: Size): number {
  const more = work.known !== 'length' && isStrange(work, measure) ? 2.5 * measure.strain / handStrain(work, measure) : 1;
  const least = fitTogether(work, measure) ? 0 : measure.off;
  return doubt(measure, work.marks.map((m) => m.at), work.outline, picture,
    { marks: work.marks.map((m) => Math.max(more * m.error, least)), points: work.fuzz, scaled: !!measuredLength(work), fixed: onBed(work) });
}
