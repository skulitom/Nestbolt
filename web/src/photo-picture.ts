import { bounds, chained, distance, onMaterial, through } from './photo-geometry';
import type { Map3, Measure } from './photo-geometry';
import type { Point } from './types';

// The photo in the browser's memory: opened from a file, made smaller, and drawn as seen from straight above.

export interface Photo { name: string; canvas: HTMLCanvasElement; pixels: ImageData }

/** Phones cannot hold a larger canvas, and this many pixels show more than a hand can point at. */
const MOST_PIXELS = 12e6;
/** Fewer pixels than this along the longer side say nothing about lengths. */
const FEWEST = 200;

/** The photo in a file, turned the way the camera meant it. An error says in plain words what to do instead. */
export async function openPhoto(file: File): Promise<Photo> {
  const head = String.fromCharCode(...new Uint8Array(await file.slice(0, 64).arrayBuffer()));
  if (/\.(svg|dxf|lbrn2?|ai|eps|dwg)$/i.test(file.name) || /^\s*(<\?xml|<svg)/.test(head)) {
    throw new Error('It is a drawing, not a photo. If it holds the outline of the piece, close this window, and open it at the same sheet size, beside “Outline from a photo…”.');
  }
  if (head.startsWith('%PDF')) throw new Error('It is a PDF. Save the page as a JPEG or PNG picture, and open that.');
  const heic = /^....ftyp(hei|hev|mif|msf)/s.test(head);
  const url = URL.createObjectURL(file);
  const image = new Image();
  try {
    image.src = url;
    // Safari can open HEIC, so it is tried first.
    await image.decode().catch(() => { throw new Error(heic
      ? 'It is a HEIC photo, as iPhones save them, and this browser cannot read those. Save it as JPEG in the program where you see your photos, and open that. For the next ones, choose Settings, Camera, Formats, Most Compatible on the iPhone.'
      : 'This browser cannot read it as a picture. Use a JPEG or PNG file, and a smaller one if it is very large.'); });
    const [w, h] = [image.naturalWidth, image.naturalHeight];
    if (Math.max(w, h) < FEWEST) throw new Error(`It has only ${w} × ${h} pixels, too few to measure anything in it.`);
    const share = Math.min(1, Math.sqrt(MOST_PIXELS / (w * h)));
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [Math.round(w * share), Math.round(h * share)];
    const context = canvas.getContext('2d');
    if (!context) throw new Error('There is not enough memory for a picture of this size. Make it smaller, and open that.');
    context.fillStyle = '#fff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.imageSmoothingQuality = 'high';
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return { name: file.name, canvas, pixels: context.getImageData(0, 0, canvas.width, canvas.height) };
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** A picture to show, with the ways from the photo's pixels to its own and back. */
export interface Shown { canvas: HTMLCanvasElement; from: (p: Point) => Point; to: (p: Point) => Point }
/** The photo as seen from straight above: the way from its pixels to millimetres on the material and back, and its pixels in one. */
export interface Flat extends Shown { toMm: Map3; fromMm: Map3; perMm: number }

/** Fills `drawn` with what the map `m` finds for its pixels in the photo, as far as that goes. `sure` is one that lies in the photo. */
function drawThrough(m: Map3, sure: Point, { data, width, height }: Pick<ImageData, 'data' | 'width' | 'height'>, drawn: ImageData) {
  const to = drawn.data;
  const row = 4 * width;
  // On the other side of the horizon the depth changes its sign.
  const here = Math.sign(m[6] * sure[0] + m[7] * sure[1] + m[8]);
  // These are millions of pixels, so nothing is made for each but numbers.
  for (let i = 0, at = 0; i < drawn.height; i++) for (let j = 0; j < drawn.width; j++, at += 4) {
    const x = j + 0.5, y = i + 0.5;
    const depth = m[6] * x + m[7] * y + m[8];
    const u = (m[0] * x + m[1] * y + m[2]) / depth - 0.5, v = (m[3] * x + m[4] * y + m[5]) / depth - 0.5;
    if (!(depth * here > 0 && u >= 0 && v >= 0 && u < width - 1 && v < height - 1)) continue;
    const s = u % 1, t = v % 1;
    const k = 4 * (Math.floor(v) * width + Math.floor(u));
    for (let c = 0; c < 3; c++) to[at + c] = (1 - t) * ((1 - s) * data[k + c] + s * data[k + 4 + c]) + t * ((1 - s) * data[k + row + c] + s * data[k + row + 4 + c]);
    to[at + 3] = 255;
  }
}

/** The photo as seen from straight above, with at most `most` pixels, and no finer than the photo is. */
export function flattened({ pixels: { data, width: w, height: h } }: Photo, measure: Measure, most: number): Flat | null {
  /** How many pixels of the photo a millimetre has there, in the direction in which it has the fewest. */
  const fineness = (p: Point) => {
    const [at, right, below] = onMaterial(measure, [p, [p[0] + 1, p[1]], [p[0], p[1] + 1]]) ?? [];
    return at ? 1 / Math.max(distance(at, right), distance(at, below)) : 0;
  };
  const middle = [0, 1].map((k) => measure.marks.reduce((sum, p) => sum + p[k], 0) / measure.marks.length) as Point;
  const best = fineness(middle);
  // Seen from the side the material goes on to the horizon. Where it is four times coarser than at the paper, nothing can be made out.
  const seen: Point[] = [];
  for (let i = 0; i <= 24; i++) for (let j = 0; j <= 24; j++) {
    const p: Point = [w * i / 24, h * j / 24];
    if (fineness(p) > best / 4) seen.push(...onMaterial(measure, [p])!);
  }
  if (seen.length < 3) return null;
  const [x0, y0, x1, y1] = bounds(seen);
  const perMm = Math.min(best, Math.sqrt(most / ((x1 - x0) * (y1 - y0))));
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [Math.ceil((x1 - x0) * perMm), Math.ceil((y1 - y0) * perMm)];
  const context = canvas.getContext('2d');
  if (!context) return null;
  const toMm = [1 / perMm, 0, x0, 0, -1 / perMm, y1, 0, 0, 1];
  const fromMm = [perMm, 0, -x0 * perMm, 0, -perMm, y1 * perMm, 0, 0, 1];
  const [toPhoto, fromPhoto] = [chained(toMm, measure.toPicture), chained(measure.toMm, fromMm)];
  const drawn = context.createImageData(canvas.width, canvas.height);
  drawThrough(toPhoto, through(fromPhoto, middle), { data, width: w, height: h }, drawn);
  context.putImageData(drawn, 0, 0);
  return { canvas, toMm, fromMm, perMm, from: (p) => through(fromPhoto, p), to: (p) => through(toPhoto, p) };
}
