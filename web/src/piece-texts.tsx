import type { JSX } from 'preact';
import { useEffect, useMemo, useState } from 'preact/hooks';
import { placementKey } from './edit';
import { hasOwnName } from './names';
import { CAP, roomOf, textOn } from './piece-text';
import type { PieceText } from './piece-text';
import type { Layout, Library, PartLabel, PartName, Placement } from './types';

const widths = new Map<string, number>();
let pen: CanvasRenderingContext2D | null | undefined;
/** The width of a text in the page's font, per pixel of its size. */
function textWidth(text: string, bold: boolean): number {
  const key = `${bold ? 'b' : ' '}${text}`;
  let width = widths.get(key);
  if (width === undefined) {
    pen ??= document.createElement('canvas').getContext('2d');
    if (pen) pen.font = `${bold ? 700 : 500} 100px system-ui, sans-serif`;
    width = (pen?.measureText(text).width ?? 60 * text.length) / 100;
    widths.set(key, width);
  }
  return width;
}

/** The height at which strokes can be read as letters, in pixels. */
const READABLE = 8;

/** The feet of the lines, from the middle of all of them. */
function feet({ lines }: PieceText): number[] {
  const tall = lines.reduce((sum, l) => sum + CAP * l.size, 4 * (lines.length - 1));
  let at = -tall / 2;
  return lines.map((l) => { at += CAP * l.size; const foot = at; at += 4; return foot; });
}

/** To find the places takes a while on a job of a thousand pieces, so it is done a little at a time, and the page stays quick. */
const SLICE_MS = 20;
let slice = 0;
/** Whether there is time for one more now. All sheets of the page share it. */
function hasTime(): boolean {
  if (!slice) {
    slice = performance.now() + SLICE_MS;
    setTimeout(() => { slice = 0; });
  }
  return performance.now() < slice;
}

/** Numbers and names over the pieces of a sheet, in the page's own letters at a size that can be read. They are only for the eye:
 * each piece says its name itself, and the pointer goes through to it. */
export function PieceTexts({ library, layout, sheet, width, height, scale, names, labels, dragged }: {
  library: Library; layout: Layout; sheet: string;
  /** The sheet's picture, in millimetres with its rim, and the pixels that each has on the screen. */
  width: number; height: number; scale: number;
  names: ReadonlyMap<string, PartName>;
  /** What the files write on the parts, by their ids. */
  labels: ReadonlyMap<string, PartLabel>;
  /** The piece that moves, and how far it has come, in millimetres with Y up. */
  dragged?: { key: string; dx: number; dy: number } | null;
}) {
  const [round, setRound] = useState(0);
  /** Copies that lie the same way have their text in the same place. A piece that stays is not drawn again when another one moves. */
  const known = useMemo(() => ({ ways: new Map<string, PieceText | null>(), drawn: new Map<Placement, JSX.Element | null>(),
    parts: new Map(library.parts.map((p) => [p.id, p])) }), [library, height, scale, names, labels]);
  /** The text of a piece, and whether there was time to look for it. */
  function look(p: Placement): boolean {
    if (known.drawn.has(p)) return true;
    const [part, called, label] = [known.parts.get(p.part_id), names.get(p.part_id), labels.get(p.part_id)];
    const degrees = Math.round(((p.transform.rotation_radians * 180) / Math.PI) * 10) / 10;
    const way = `${p.part_id}/${p.transform.mirrored}/${degrees}`;
    // A label that can be read says as much.
    if (!part || !called || (label && label.height_mm * scale >= READABLE)) known.ways.set(way, null);
    else if (!known.ways.has(way)) {
      if (!hasTime()) return false;
      known.ways.set(way, textOn(roomOf(part, label), { degrees, mirrored: p.transform.mirrored }, scale,
        { number: called.number, name: hasOwnName(part, called.name) ? called.name : '' }, textWidth));
    }
    const text = known.ways.get(way);
    if (!text) { known.drawn.set(p, null); return true; }
    const [x, y] = [p.transform.translation[0] + text.at[0], p.transform.translation[1] + text.at[1]];
    const foot = feet(text);
    known.drawn.set(p, <g key={placementKey(p)} transform={`translate(${((x + 1) * scale).toFixed(1)} ${((height - 1 - y) * scale).toFixed(1)})${text.angle ? ` rotate(${-text.angle})` : ''}`}>
      {text.lines.map((l, i) => <text key={i} y={foot[i].toFixed(1)} font-size={l.size} class={l.bold ? 'number' : undefined}>{l.text}</text>)}</g>);
    return true;
  }
  const texts = useMemo(() => layout.placements.flatMap((p) => {
    const piece = p.sheet_id === sheet && look(p) ? known.drawn.get(p) : null;
    return piece ? [{ key: placementKey(p), piece }] : [];
  }), [layout, sheet, known, round]);
  useEffect(() => {
    // The rest comes at once when all is found: to paint a large sheet again and again takes longer than to look.
    const open = layout.placements.filter((p) => p.sheet_id === sheet && !known.drawn.has(p));
    if (!open.length) return;
    let next = setTimeout(function go() {
      while (open.length && look(open[open.length - 1])) open.pop();
      if (open.length) next = setTimeout(go);
      else setRound((n) => n + 1);
    });
    return () => clearTimeout(next);
  }, [layout, sheet, known]);
  return (
    <svg class="piece-texts" viewBox={`0 0 ${width * scale} ${height * scale}`} aria-hidden="true">
      {texts.map(({ key, piece }) => (key === dragged?.key
        ? <g key="dragged" transform={`translate(${dragged.dx * scale} ${-dragged.dy * scale})`}>{piece}</g> : piece))}
    </svg>
  );
}
