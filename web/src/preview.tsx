import { useId, useRef, useState } from 'preact/hooks';
import { placementKey } from './edit';
import { engravedPaths } from './engraving';
import { layoutBounds, previewParts, svgMatrix } from './preview-geometry';
import { DRAG_PX, fitWidth, isZoomed } from './sheet-view';
import type { Layout, LeadReport, Library, LibraryPart, NestRequest, Placement, Point, Polygon, Transform } from './types';
import { lengthText, withUnit } from './units';
import type { Unit } from './units';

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

export function stockOf(request: NestRequest, layout: Layout, sheet: string) {
  const stockId = layout.sheets.find((s) => s.id === sheet)?.stock_id;
  const index = Number(stockId?.replace('sheet-type-', '')) - 1;
  return request.sheets[Number.isFinite(index) ? index : 0] ?? request.sheets[0];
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
  return { box: [x0, y0, x1, y1] as const, width: stock.width_mm, height: stock.height_mm,
    offcut: request.lead_in && !leads ? 0 : Math.max(0, stock.height_mm - y1) };
}

/**
 * Marks and handlers of an editable sheet. Keys are `part_id#copy_index`.
 * Without `onMove` the sheet only shows the marks.
 */
export interface SheetEdit {
  selected: string | null;
  /** The enlarged sheet and its drawing's width in CSS pixels. */
  zoom?: { sheet: string; width: number } | null;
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

/** Size the existing drawing in CSS pixels. Keep the viewBox in millimetres
 * for editing. Leave neighbours visible and bound the scale for tiny details. */
export function zoomWidth(copy: SVGGElement): number {
  const svg = copy.ownerSVGElement!;
  const frame = svg.parentElement!.getBoundingClientRect();
  const sheet = svg.viewBox.baseVal;
  const box = copy.getBBox();
  const fit = fitWidth(svg.parentElement!) / sheet.width;
  const detail = 0.65 * Math.min(frame.width / box.width, frame.height / box.height);
  return sheet.width * Math.min(12 * fit, Math.max(2 * fit, detail));
}

/** Firefox can scroll to the root SVG instead of the selected group. Pan
 * inside the close-up in screen pixels, then reveal the window itself. */
export function revealCopy(copy: SVGGElement, align: 'center' | 'nearest') {
  const frame = copy.ownerSVGElement!.parentElement!;
  if (!frame.classList.contains('zoomed')) {
    copy.scrollIntoView({ block: align, inline: align });
    return;
  }
  const view = frame.getBoundingClientRect();
  const box = copy.getBoundingClientRect();
  const pan = (start: number, size: number, space: number) => {
    if (align === 'center') return start + (size - space) / 2;
    // Leave room for the outline. If the part covers the whole window,
    // neither edge needs to move. Otherwise use the nearer edge.
    const near = start - 8, far = start + size + 8 - space;
    if (near < 0 && far < 0) return Math.max(near, far);
    if (near > 0 && far > 0) return Math.min(near, far);
    return 0;
  };
  frame.scrollBy(pan(box.left - view.left - frame.clientLeft, box.width, frame.clientWidth),
    pan(box.top - view.top - frame.clientTop, box.height, frame.clientHeight));
  frame.scrollIntoView({ block: align, inline: 'nearest' });
}

/** Geometry stays in millimetres; `unit` (default mm) is only for the tooltips. */
export function SheetPreview(props: { library: Library; request: NestRequest; layout: Layout; sheet: string; leads?: LeadReport; edit?: SheetEdit; unit?: Unit }) {
  const id = useId();
  const { library, request, layout, sheet, leads, edit, unit = 'mm' } = props;
  // A drag lives here until it ends, so only this sheet redraws while it moves.
  const [drag, setDrag] = useState<{ key: string; transform: Transform } | null>(null);
  const grip = useRef<{ key: string; pointer: number; at: Point; from: Point; origin: Point; moved: boolean } | null>(null);
  const pan = useRef<{ pointer: number; at: Point; last: Point; width: number; scroll: Point; clears: boolean; moved: boolean } | null>(null);
  const editable = !!edit?.onMove;
  const toSheet = (event: PointerEvent): Point | null => {
    const svg = (event.currentTarget as SVGGElement).ownerSVGElement;
    const matrix = svg?.getScreenCTM()?.inverse();
    if (!matrix) return null;
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix);
    return [p.x, p.y];
  };
  const shown = (p: Placement): Transform => (drag && drag.key === placementKey(p) ? drag.transform : p.transform);
  const cancelDrag = () => { grip.current = null; setDrag(null); };
  const handlers = (p: Placement) => {
    const key = placementKey(p);
    if (!editable) return {};
    return {
      // SVG attribute names are case-sensitive: Firefox ignores `tabIndex` here.
      tabindex: 0,
      role: 'button' as const,
      'data-copy': key,
      'aria-pressed': edit!.selected === key,
      'aria-label': `${p.part_id} #${p.copy_index + 1}${edit!.locked.has(key) ? ', locked' : ''}`,
      onFocus: () => { if (edit!.selected !== key) edit!.onSelect?.(key); },
      onKeyDown: (event: KeyboardEvent) => {
        if (event.ctrlKey || event.metaKey) return;
        // Escape leaves focus on this button. Require a fresh selection before editing again.
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          edit!.onSelect?.(key);
        } else if (edit!.selected === key) {
          if (event.key === 'Escape') cancelDrag();
          if (!grip.current) edit!.onKey?.(key, event);
        }
      },
      onPointerDown: (event: PointerEvent) => {
        if (event.button !== 0) return;
        // No text selection or native drag while a part is moved; focus is set by hand.
        event.preventDefault();
        // Focusing a partly visible neighbour must not scroll it out from
        // under the pointer before the first position is read.
        (event.currentTarget as SVGGElement).focus({ preventScroll: true });
        edit!.onSelect?.(key);
        // A part that cannot move is part of the sheet: dragging it moves the view.
        if (edit!.locked.has(key)) return;
        event.stopPropagation();
        const from = toSheet(event);
        if (!from) return;
        (event.currentTarget as Element).setPointerCapture?.(event.pointerId);
        grip.current = { key, pointer: event.pointerId, at: [event.clientX, event.clientY], from, origin: p.transform.translation, moved: false };
      },
      onPointerMove: (event: PointerEvent) => {
        const g = grip.current;
        const at = g && g.pointer === event.pointerId ? toSheet(event) : null;
        if (!g || !at) return;
        // Pixels, not millimetres: a hand that slips while clicking must not move a part on a large sheet.
        if (!g.moved && Math.hypot(event.clientX - g.at[0], event.clientY - g.at[1]) < DRAG_PX) return;
        g.moved = true;
        // Sheet Y grows upward; the drawing's Y grows downward.
        const [dx, dy] = [at[0] - g.from[0], g.from[1] - at[1]];
        const transform = { ...p.transform, translation: [g.origin[0] + dx, g.origin[1] + dy] as Point };
        setDrag({ key, transform });
        edit!.onDraft?.(key, transform);
      },
      onPointerUp: (event: PointerEvent) => {
        const g = grip.current;
        if (!g || g.pointer !== event.pointerId) return;
        grip.current = null;
        (event.currentTarget as Element).releasePointerCapture?.(event.pointerId);
        if (g.moved && drag?.key === key) edit!.onMove?.(key, drag.transform);
        setDrag(null);
      },
      onPointerCancel: cancelDrag,
    };
  };
  // Presses that no movable part has taken: empty sheet, a locked part, or the middle button anywhere.
  const view = {
    onPointerDown: (event: PointerEvent) => {
      const svg = event.currentTarget as SVGSVGElement;
      const frame = svg.parentElement!;
      if (event.button !== 0 && !(event.button === 1 && isZoomed(frame))) return;
      const clears = event.button === 0 && !(event.target as Element).closest('.grip');
      if (clears) event.preventDefault();
      // A press here ends typing elsewhere: an arrow key left in the Width field would drop the layout.
      // A selected part keeps its focus and its keys while the view is dragged; only a click takes them.
      if (!frame.contains(document.activeElement)) frame.focus({ preventScroll: true });
      svg.setPointerCapture?.(event.pointerId);
      const at: Point = [event.clientX, event.clientY];
      pan.current = { pointer: event.pointerId, at, last: at, width: svg.getBoundingClientRect().width, scroll: [frame.scrollLeft, frame.scrollTop], clears, moved: false };
    },
    // The middle button's own scrolling would fight with the drag.
    onMouseDown: (event: MouseEvent) => {
      if (event.button === 1 && isZoomed((event.currentTarget as Element).parentElement!)) event.preventDefault();
    },
    onPointerMove: (event: PointerEvent) => {
      const v = pan.current;
      const svg = event.currentTarget as SVGSVGElement;
      const frame = svg.parentElement!;
      if (!v || v.pointer !== event.pointerId || !isZoomed(frame)) return;
      // The wheel was turned during the drag, which is easy with the middle button: go on from the new view.
      const { width } = svg.getBoundingClientRect();
      if (width !== v.width) Object.assign(v, { width, at: v.last, scroll: [frame.scrollLeft, frame.scrollTop] });
      v.last = [event.clientX, event.clientY];
      const [dx, dy] = [v.last[0] - v.at[0], v.last[1] - v.at[1]];
      if (!v.moved && Math.hypot(dx, dy) < DRAG_PX) return;
      v.moved = true;
      // A finger scrolls the window natively.
      if (event.pointerType !== 'touch') frame.scrollTo(v.scroll[0] - dx, v.scroll[1] - dy);
    },
    onPointerUp: (event: PointerEvent) => {
      const v = pan.current;
      if (!v || v.pointer !== event.pointerId) return;
      pan.current = null;
      if (!v.clears || v.moved) return;
      (event.currentTarget as Element).parentElement!.focus({ preventScroll: true });
      edit!.onSelect?.(null);
    },
    onPointerCancel: () => { pan.current = null; },
  };
  const marks = (p: Placement) => {
    if (!edit) return 'part';
    const key = placementKey(p);
    const dragged = drag?.key === key && edit.draft?.key === key;
    return ['part', editable ? 'editable' : '', edit.locked.has(key) ? 'locked' : '', edit.selected === key ? 'selected' : '',
      (dragged ? !edit.draft!.ok : edit.bad.has(key)) ? 'bad' : '', dragged && edit.draft!.ok ? 'fits' : '',
      drag?.key === key ? 'dragging' : ''].filter(Boolean).join(' ');
  };
  const stock = stockOf(request, layout, sheet);
  const width = stock.width_mm;
  const height = stock.height_mm;
  const color = new Map(library.parts.map((p, i) => [p.id, PALETTE[i % PALETTE.length]]));
  const parts = previewParts(library);
  const ids = new Map(library.parts.map((p, i) => [p.id, `${id}-part-${i}`]));
  const engraved = new Map(library.parts.flatMap((p, i) => {
    const lines = engravedPaths(p);
    return lines.length ? [[p.id, { id: `${id}-engraving-${i}`, lines }] as const] : [];
  }));
  const m = stock.margins_mm;
  const usage = sheetUsage(library, request, layout, sheet, leads);
  const drawing = (
    <svg class="sheet" viewBox={`-1 -1 ${width + 2} ${height + 2}`} role="img" aria-label={`Layout of ${sheet}`} {...(editable ? view : {})}>
      <defs>{Array.from(parts, ([key, part]) => <path key={key} id={ids.get(key)} d={part.path} vector-effect="non-scaling-stroke" />)}
        {Array.from(engraved.values(), (e) => <g key={e.id} id={e.id}>{e.lines.map(({ d, matrix: [a, b, c, f, x, y] }, i) =>
          <path key={i} d={d} transform={`matrix(${a} ${-b} ${c} ${-f} ${x} ${-y})`} vector-effect="non-scaling-stroke" />)}</g>)}</defs>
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
      {layout.placements
        .filter((p) => p.sheet_id === sheet)
        .map((p) => {
          const drawn = (
            <use key={`${p.part_id}#${p.copy_index}`} href={`#${ids.get(p.part_id)}`} transform={`matrix(${svgMatrix(shown(p), height).join(' ')})`}
              fill={color.get(p.part_id)} fill-rule="evenodd" class={marks(p)}>
              <title>{`${p.part_id} #${p.copy_index + 1}${edit?.locked.has(placementKey(p)) ? ' (locked)' : ''}`}</title>
            </use>
          );
          if (!parts.has(p.part_id)) return null;
          const lines = engraved.get(p.part_id);
          const marked = lines ? <use key={`engraving-${p.part_id}#${p.copy_index}`} href={`#${lines.id}`} class="engraving" aria-hidden="true"
            transform={`matrix(${svgMatrix(shown(p), height).join(' ')})`} /> : null;
          // A group takes keyboard focus in every browser; a bare <use> does not.
          return editable ? <g key={`${p.part_id}#${p.copy_index}`} class="grip" {...handlers(p)}>{drawn}{marked}</g> : [drawn, marked];
        })}
      {/* Outlines on top of every part, so a mark is never hidden by a neighbour. */}
      {edit ? layout.placements
        .filter((p) => p.sheet_id === sheet && parts.has(p.part_id) && marks(p) !== 'part' && marks(p) !== 'part editable')
        .map((p) => (
          <use key={`mark-${p.part_id}#${p.copy_index}`} href={`#${ids.get(p.part_id)}`} transform={`matrix(${svgMatrix(shown(p), height).join(' ')})`}
            class={`mark ${marks(p).replace(/^part ?/, '')}`} aria-hidden="true" />
        )) : null}
      {leads?.parts.filter(p => p.sheet_id === sheet).flatMap(p => {
        const placed = layout.placements.find(q => q.part_id === p.part_id && q.copy_index === p.copy_index);
        if (!placed) return [];
        return p.reservations.map(r => {
          const path = r.paths[0];
          const points: Point[] = path.kind === 'line' ? [path.from_mm, path.to_mm] : Array.from({ length: 49 }, (_, i) => {
            const a = path.start_radians + path.sweep_radians * i / 48;
            return [path.center_mm[0] + path.radius_mm * Math.cos(a), path.center_mm[1] + path.radius_mm * Math.sin(a)];
          });
          return <polyline class="lead-preview" key={`${p.part_id}-${p.copy_index}-${r.contour_index}`} fill="none" stroke="#ff0000" stroke-width={0.3}
            points={points.map(point => { const [x, y] = apply(placed.transform, point); return `${x},${height - y}`; }).join(' ')}>
            <title>{`${p.part_id} #${p.copy_index + 1}, contour ${r.contour_index + 1}: ${withUnit(r.length_mm, unit, 1)} lead`}</title>
          </polyline>;
        });
      })}
      {usage ? (
        <rect x={usage.box[0]} y={height - usage.box[3]} width={usage.box[2] - usage.box[0]} height={usage.box[3] - usage.box[1]}
          class="extent"><title>Bounding box of the placed parts</title></rect>
      ) : null}
    </svg>
  );
  if (!editable) return drawing;
  const zoom = edit?.zoom?.sheet === sheet ? edit.zoom : null;
  // Clicking the sheet gives its window the focus, so the zoom keys work there; enlarged, the arrow keys scroll it.
  return <div class={zoom ? 'sheet-window zoomed' : 'sheet-window'} data-sheet={sheet}
    role="group" aria-label={`${zoom ? 'Close-up' : 'View'} of ${sheet}`} tabIndex={zoom ? 0 : -1}
    style={{ aspectRatio: `${width + 2} / ${height + 2}`, '--detail-width': zoom ? `${zoom.width}px` : undefined }}>
    {drawing}
  </div>;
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
      {props.part ? <g class="engraving">{engravedPaths(props.part).map(({ d, matrix: [a, b, c, f, x, y] }, i) =>
        <path key={i} d={d} transform={`matrix(${a} ${-b} ${c} ${-f} ${x - x0} ${h + y0 - y})`} vector-effect="non-scaling-stroke" />)}</g> : null}
    </svg>
  );
}

export { PALETTE };
