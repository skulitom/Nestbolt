import { useEffect, useId, useMemo, useRef, useState } from 'preact/hooks';
import { placementKey } from './edit';
import { artworkIn, artworkPaths } from './engraving';
import { inWords } from './names';
import { PieceTexts } from './piece-texts';
import { layoutBounds, previewParts, svgMatrix } from './preview-geometry';
import { stockOf } from './sheets';
import type { Layout, LeadReport, Library, LibraryPart, NestRequest, PartLabels, PartName, Placement, Point, Polygon, Transform } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';
import { useDrawn } from './use-drawn';

const PALETTE = ['#4e79a7', '#f28e2b', '#59a14f', '#e15759', '#76b7b2', '#edc948', '#b07aa1', '#ff9da7', '#9c755f', '#bab0ac'];

function apply(t: Transform, [x, y]: Point): Point {
  const px = t.mirrored ? -x : x;
  const c = Math.cos(t.rotation_radians);
  const s = Math.sin(t.rotation_radians);
  return [c * px - s * y + t.translation[0], s * px + c * y + t.translation[1]];
}

/** Path data in sheet coordinates (Y up), flipped to SVG's downward Y. */
export function pathData(polygon: Polygon, t: Transform | null, height: number): string {
  const ring = (points: Point[]) =>
    points
      .map((p, i) => {
        const [x, y] = t ? apply(t, p) : p;
        return `${i ? 'L' : 'M'}${x.toFixed(3)} ${(height - y).toFixed(3)}`;
      })
      .join(' ') + ' Z';
  return [polygon.outer, ...polygon.holes].map(ring).join(' ');
}

/** The box around a sheet's placed parts and the clear offcut above them, in mm. */
export function sheetUsage(library: Library, request: NestRequest, layout: Layout, sheet: string, leads?: LeadReport) {
  const stock = stockOf(request, layout, sheet);
  let [x0, y0, x1, y1] = layoutBounds(library, layout).get(sheet) ?? [Infinity, Infinity, -Infinity, -Infinity];
  for (const p of leads?.parts ?? []) {
    if (p.sheet_id !== sheet) continue;
    const b = p.bounds_mm;
    [x0, y0, x1, y1] = [Math.min(x0, b[0]), Math.min(y0, b[1]), Math.max(x1, b[2]), Math.max(y1, b[3])];
  }
  if (!Number.isFinite(x0)) return null;
  // What is above the parts on a roll stays on it.
  return { box: [x0, y0, x1, y1] as const, width: stock.width_mm, height: stock.height_mm,
    offcut: stock.roll || (request.lead_in && !leads) ? 0 : Math.max(0, stock.height_mm - y1) };
}

/**
 * Marks and handlers of an editable sheet. Keys are `part_id#copy_index`.
 * Without `onMove` the sheet only shows the marks.
 */
export interface SheetEdit {
  selected: string | null;
  locked: ReadonlySet<string>;
  /** Placements the validator names in a violation. */
  bad: ReadonlySet<string>;
  /** The validator's answer for the part being dragged, once it has one. */
  draft?: { key: string; ok: boolean } | null;
  onSelect?: (key: string | null) => void;
  /** A finished move by hand. */
  onMove?: (key: string, transform: Transform) => void;
  /** Each position while the part is dragged, for the live check. */
  onDraft?: (key: string, transform: Transform) => void;
  onKey?: (key: string, event: KeyboardEvent) => void;
}

/** The pixels that a millimetre has on the screen, for text of a size that can be read; 0 until it is known. */
function useScale(width: number) {
  const svg = useRef<SVGSVGElement>(null);
  const [scale, setScale] = useState(0);
  useEffect(() => {
    // It tells the width once the browser has laid out the page; to ask for it before would make it do that twice.
    const observer = new ResizeObserver(([paper]) => setScale(Number((paper.contentRect.width / width).toPrecision(4))));
    observer.observe(svg.current!.parentElement!);
    return () => observer.disconnect();
  }, [width]);
  return { svg, scale };
}

const pieceAt = (event: Event) => (event.target as Element).closest<SVGGElement>('.grip');

/** One sheet with its pieces, their numbers and their names. Geometry stays in millimetres; `unit` (default mm) is only for the tooltips. */
export function SheetPreview(props: { library: Library; request: NestRequest; layout: Layout; sheet: string;
  /** The sheet's number, for who cannot see it. */
  number: number;
  names: ReadonlyMap<string, PartName>; leads?: LeadReport; edit?: SheetEdit; unit?: Unit;
  /** What the cut files write on the pieces. */
  labels?: PartLabels | null }) {
  const id = useId();
  const { library, request, layout, sheet, number, names, leads, edit, unit = 'mm', labels } = props;
  // A drag lives here until it ends, so only this sheet redraws while it moves.
  const [drag, setDrag] = useState<{ key: string; transform: Transform } | null>(null);
  const grip = useRef<{ key: string; pointer: number; from: Point; origin: Transform; moved: boolean } | null>(null);
  const editable = !!edit?.onMove;
  const stock = stockOf(request, layout, sheet);
  const width = stock.width_mm;
  const height = stock.height_mm;
  const { svg, scale } = useScale(width + 2);

  // One handler for all pieces: a thousand of them have none of their own.
  const toSheet = (event: PointerEvent): Point | null => {
    const matrix = svg.current?.getScreenCTM()?.inverse();
    if (!matrix) return null;
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix);
    return [p.x, p.y];
  };
  const choose = (piece: SVGGElement | null) => {
    const key = piece?.dataset.key ?? null;
    piece?.focus({ preventScroll: true });
    if (edit!.selected !== key) edit!.onSelect?.(key);
    return key;
  };
  const handlers = !editable ? {} : {
    // A part that is reached with the Tab key is chosen.
    onFocusCapture: (event: FocusEvent) => { const key = pieceAt(event)?.dataset.key; if (key && edit!.selected !== key) edit!.onSelect?.(key); },
    onKeyDown: (event: KeyboardEvent) => { const key = pieceAt(event)?.dataset.key; if (key) edit!.onKey?.(key, event); },
    onPointerDown: (event: PointerEvent) => {
      if (event.button !== 0) return;
      const piece = pieceAt(event);
      // A finger that swipes over the pieces scrolls. It moves only the piece that a tap has chosen before.
      if (event.pointerType === 'touch' && (!piece || edit!.selected !== piece.dataset.key)) return;
      // No text selection or native drag while a part is moved; focus is set by hand.
      event.preventDefault();
      const key = choose(piece);
      const from = toSheet(event);
      const placed = layout.placements.find((p) => placementKey(p) === key);
      if (!piece || !key || !placed || !from || edit!.locked.has(key)) return;
      piece.setPointerCapture?.(event.pointerId);
      grip.current = { key, pointer: event.pointerId, from, origin: placed.transform, moved: false };
    },
    // Without this the browser takes the finger for a scroll in the middle of the move. (Chromium knows no `touch-action` inside a picture.)
    onTouchStart: (event: TouchEvent) => {
      const key = pieceAt(event)?.dataset.key;
      if (event.touches.length === 1 && key && edit!.selected === key && !edit!.locked.has(key)) event.preventDefault();
    },
    // The tap of a finger.
    onClick: (event: MouseEvent) => { const piece = pieceAt(event); if (edit!.selected !== (piece?.dataset.key ?? null)) choose(piece); },
    onPointerMove: (event: PointerEvent) => {
      const g = grip.current;
      const at = g && g.pointer === event.pointerId ? toSheet(event) : null;
      if (!g || !at) return;
      // Sheet Y grows upward; the drawing's Y grows downward.
      const [dx, dy] = [at[0] - g.from[0], g.from[1] - at[1]];
      if (!g.moved && Math.hypot(dx, dy) < 0.2) return;
      g.moved = true;
      const [x, y] = g.origin.translation;
      const transform = { ...g.origin, translation: [x + dx, y + dy] as Point };
      setDrag({ key: g.key, transform });
      edit!.onDraft?.(g.key, transform);
    },
    onPointerUp: (event: PointerEvent) => {
      const g = grip.current;
      if (!g || g.pointer !== event.pointerId) return;
      grip.current = null;
      pieceAt(event)?.releasePointerCapture?.(event.pointerId);
      if (g.moved && drag?.key === g.key) edit!.onMove?.(g.key, drag.transform);
      setDrag(null);
    },
    onPointerCancel: () => { grip.current = null; setDrag(null); },
  };
  const marks = (key: string) => {
    if (!edit) return 'part';
    const dragged = drag?.key === key && edit.draft?.key === key;
    return ['part', editable ? 'editable' : '', edit.locked.has(key) ? 'locked' : '', edit.selected === key ? 'selected' : '',
      (dragged ? !edit.draft!.ok : edit.bad.has(key)) ? 'bad' : '', dragged && edit.draft!.ok ? 'fits' : '',
      drag?.key === key ? 'dragging' : ''].filter(Boolean).join(' ');
  };
  const place = (t: Transform) => `matrix(${svgMatrix(t, height).join(' ')})`;

  /** What every part looks like, once for all its copies. */
  const artwork = useMemo(() => artworkIn(library, layout), [library, layout]);
  const drawings = useMemo(() => {
    const paths = previewParts(library);
    return new Map(library.parts.map((p, i) => [p.id, { href: `${id}-part-${i}`, path: paths.get(p.id)!.path, color: PALETTE[i % PALETTE.length],
      engraving: artwork(p), engraved: `${id}-engraving-${i}`, label: `${id}-label-${i}` }]));
  }, [library, id, artwork]);
  const definitions = useMemo(() => <defs>{Array.from(drawings.values(), (d) => <path key={d.href} id={d.href} d={d.path} vector-effect="non-scaling-stroke" />)}
    {Array.from(drawings.values(), (d) => (d.engraving.length ? <g key={d.engraved} id={d.engraved}>{d.engraving.map(({ d: line, matrix: [a, b, c, f, x, y], fill, rule }, i) =>
      <path key={i} d={line} transform={`matrix(${a} ${-b} ${c} ${-f} ${x} ${-y})`} vector-effect="non-scaling-stroke" {...(fill ? { fill, 'fill-rule': rule, stroke: 'none' } : {})} />)}</g> : null))}</defs>, [drawings]);

  // A piece is drawn again only when something about it has changed, and not when another one moves.
  const drawn = useDrawn();
  const draw = (p: Placement) => {
    const key = placementKey(p);
    const drawing = drawings.get(p.part_id)!;
    const transform = drag?.key === key ? drag.transform : p.transform;
    const name = names.get(p.part_id);
    const looks = marks(key);
    return drawn(key, [transform, height, looks, name, drawing, editable], () => {
      const [at, title] = [place(transform), `${name ? inWords(name) : p.part_id} #${p.copy_index + 1}`];
      const outline = <use href={`#${drawing.href}`} transform={at} fill={drawing.color} fill-rule="evenodd" class={looks} data-part={editable ? undefined : p.part_id}>
        <title>{`${title}${edit?.locked.has(key) ? ' (locked)' : ''}`}</title></use>;
      const engraved = drawing.engraving.length ? <use href={`#${drawing.engraved}`} class="engraving" aria-hidden="true" transform={at} /> : null;
      // A group takes keyboard focus in every browser; a bare <use> does not. SVG attribute names are case-sensitive: Firefox ignores `tabIndex`.
      return editable ? <g key={key} class="grip" data-key={key} data-part={p.part_id} tabindex={0} role="button" aria-pressed={edit!.selected === key}
        aria-label={`${title}${edit!.locked.has(key) ? ', locked' : ''}`}>{outline}{engraved}</g> : <g key={key}>{outline}{engraved}</g>;
    });
  };
  const placed = useMemo(() => layout.placements.filter((p) => p.sheet_id === sheet && drawings.has(p.part_id)), [layout, sheet, drawings]);

  // The strokes of the labels, where the files will have them.
  const written = useMemo(() => new Map((labels?.labels ?? []).map((l) => [l.id, l])), [labels]);
  const lettering = useMemo(() => (written.size ? <defs>{[...written.values()].map((l) => [l.path, l.mirrored_path].map((d, k) => (
    <path key={`${l.id} ${k}`} id={`${drawings.get(l.id)?.label}-${k}`} d={d} transform="scale(1 -1)" vector-effect="non-scaling-stroke" />)))}</defs> : null), [written, drawings]);

  const m = stock.margins_mm;
  const usage = sheetUsage(library, request, layout, sheet, leads);
  const moving = drag && placed.find((p) => placementKey(p) === drag.key);
  return (
    <>
      <svg ref={svg} class="sheet" viewBox={`-1 -1 ${width + 2} ${height + 2}`} role="img" aria-label={`Layout of sheet ${number}`} {...handlers}>
        {definitions}
        {lettering}
        {stock.outline_mm?.length
          ? stock.outline_mm.map((o, i) => <path key={`o${i}`} d={pathData(o, null, height)} class="stock" fill-rule="evenodd" />)
          : <rect x={0} y={0} width={width} height={height} class="stock" />}
        {(m.left || m.right || m.top || m.bottom) ? (
          <rect x={m.left} y={m.top} width={width - m.left - m.right} height={height - m.top - m.bottom} class="margin" />
        ) : null}
        {usage && usage.offcut > 0.01 * height ? (
          <rect x={0} y={0} width={width} height={usage.offcut} class="offcut"><title>{`Offcut ${lengthText(width, unit, 0)} × ${withUnit(usage.offcut, unit, 0)}`}</title></rect>
        ) : null}
        {stock.defects_mm.map((d, i) => <path key={`d${i}`} d={pathData(d, null, height)} class="defect" />)}
        {placed.map(draw)}
        {written.size ? <g class="labels" stroke={labels!.color} aria-hidden="true">{placed.filter((p) => written.has(p.part_id)).map((p) => (
          <use key={placementKey(p)} href={`#${drawings.get(p.part_id)!.label}-${p.transform.mirrored ? 1 : 0}`}
            // Small ones are drawn finer, or they would be a blot.
            stroke-width={Math.min(1.2, Math.max(0.5, (written.get(p.part_id)!.height_mm * scale) / 6)).toFixed(1)}
            transform={place(moving === p ? drag!.transform : p.transform)} />))}</g> : null}
        {/* Outlines on top of every part, so a mark is never hidden by a neighbour. */}
        {edit ? placed.map((p) => {
          const looks = marks(placementKey(p));
          return looks === 'part' || looks === 'part editable' ? null : (
            <use key={`mark-${placementKey(p)}`} href={`#${drawings.get(p.part_id)!.href}`} transform={place(moving === p ? drag!.transform : p.transform)}
              class={`mark ${looks.replace(/^part ?/, '')}`} aria-hidden="true" />);
        }) : null}
        {leads?.parts.filter(p => p.sheet_id === sheet).flatMap(p => {
          const placed = layout.placements.find(q => q.part_id === p.part_id && q.copy_index === p.copy_index);
          if (!placed) return [];
          return p.reservations.map(r => {
            const path = r.paths[0];
            const points: Point[] = path.kind === 'line' ? [path.from_mm, path.to_mm] : Array.from({ length: 49 }, (_, i) => {
              const a = path.start_radians + path.sweep_radians * i / 48;
              return [path.center_mm[0] + path.radius_mm * Math.cos(a), path.center_mm[1] + path.radius_mm * Math.sin(a)];
            });
            const name = names.get(p.part_id);
            return <polyline class="lead-preview" key={`${p.part_id}-${p.copy_index}-${r.contour_index}`} fill="none" stroke="#ff0000" stroke-width={0.3}
              points={points.map(point => { const [x, y] = apply(placed.transform, point); return `${x},${height - y}`; }).join(' ')}>
              <title>{`${name ? inWords(name) : p.part_id} #${p.copy_index + 1}, contour ${r.contour_index + 1}: ${withUnit(r.length_mm, unit, 1)} lead`}</title>
            </polyline>;
          });
        })}
        {usage ? (
          <rect x={usage.box[0]} y={height - usage.box[3]} width={usage.box[2] - usage.box[0]} height={usage.box[3] - usage.box[1]}
            class="extent"><title>Bounding box of the placed parts</title></rect>
        ) : null}
      </svg>
      {scale ? <PieceTexts library={library} layout={layout} sheet={sheet} width={width + 2} height={height + 2} scale={scale} names={names} labels={written}
        dragged={moving ? { key: drag!.key, dx: drag!.transform.translation[0] - moving.transform.translation[0], dy: drag!.transform.translation[1] - moving.transform.translation[1] } : null} /> : null}
    </>
  );
}

export function PartThumb(props: { polygons: Polygon[]; color: string; part?: LibraryPart }) {
  const xs = props.polygons.flatMap(p => p.outer).map((p) => p[0]);
  const ys = props.polygons.flatMap(p => p.outer).map((p) => p[1]);
  const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const w = Math.max(x1 - x0, 1e-6);
  const h = Math.max(y1 - y0, 1e-6);
  const t: Transform = { translation: [-x0, -y0], rotation_radians: 0, mirrored: false };
  return (
    <svg class="thumb" viewBox={`0 0 ${w} ${h}`} aria-hidden="true">
      <path d={props.polygons.map(p => pathData(p, t, h)).join(' ')} fill={props.color} fill-rule="evenodd" />
      {props.part ? <g class="engraving">{artworkPaths(props.part).map(({ d, matrix: [a, b, c, f, x, y], fill, rule }, i) =>
        <path key={i} d={d} transform={`matrix(${a} ${-b} ${c} ${-f} ${x - x0} ${h + y0 - y})`} vector-effect="non-scaling-stroke" {...(fill ? { fill, 'fill-rule': rule, stroke: 'none' } : {})} />)}</g> : null}
    </svg>
  );
}

export { PALETTE };
