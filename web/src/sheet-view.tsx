import type { ComponentChildren } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';

export interface SheetZoom { sheet: string; scale: number }

interface Props {
  sheet: string;
  aspect: number;
  zoom: SheetZoom | null;
  onZoom: (zoom: SheetZoom | null) => void;
  children: ComponentChildren;
}

const MAX_SCALE = 32;

/** Keep wheel steps local to this view. Only changing sheets, finding a
 * copy or returning to fit needs to redraw the rest of a large job. */
export function SheetView({ sheet, aspect, zoom, onZoom, children }: Props) {
  const frame = useRef<HTMLDivElement>(null);
  const anchor = useRef<{ screen: DOMPoint; sheet: DOMPoint } | null>(null);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);
  const [manual, setManual] = useState<{ view: SheetZoom; scale: number }>();
  const [pan, setPan] = useState(false);
  const scale = zoom && manual?.view === zoom ? manual.scale : zoom?.scale ?? 1;
  const matrix = () => (frame.current!.firstElementChild as SVGSVGElement).getScreenCTM()!;

  function magnify(next: number, at?: WheelEvent) {
    const view = frame.current!;
    next = Math.max(1, Math.min(MAX_SCALE, next));
    if (next === scale || drag.current) return;
    if (next <= 1.001) return onZoom(null);
    const rect = view.getBoundingClientRect();
    const screen = at ? new DOMPoint(at.clientX, at.clientY)
      : new DOMPoint(rect.left + view.clientWidth / 2, rect.top + view.clientHeight / 2);
    anchor.current = { screen, sheet: screen.matrixTransform(matrix().inverse()) };
    if (zoom) setManual({ view: zoom, scale: next });
    else onZoom({ sheet, scale: next });
  }

  // The SVG viewBox stays in millimetres. Measure again after layout to
  // account for letterboxing and scrollbars appearing on either axis.
  useLayoutEffect(() => {
    const point = anchor.current;
    anchor.current = null;
    if (!zoom || !point) return;
    const after = point.sheet.matrixTransform(matrix());
    frame.current!.scrollBy(after.x - point.screen.x, after.y - point.screen.y);
  }, [scale, zoom]);
  useLayoutEffect(() => {
    setPan(false);
    drag.current = null;
  }, [zoom]);

  function wheel(e: WheelEvent) {
    // Preserve browser zoom, horizontal scrolling and scrolling down to
    // subsequent sheets. Never change the scale during a part move.
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey || !e.deltaY ||
        Math.abs(e.deltaX) > Math.abs(e.deltaY) || (!zoom && e.deltaY > 0)) return;
    e.preventDefault();
    if (e.buttons) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? frame.current!.clientHeight : 1;
    const steps = Math.max(-4, Math.min(4, -e.deltaY * unit / 100));
    magnify(scale * 1.25 ** steps, e);
  }

  function startPan(e: PointerEvent) {
    if (!zoom || !e.isPrimary || drag.current) return;
    const background = !(e.target as Element).closest('.grip');
    if (e.button !== 1 && !(e.button === 0 && (pan || (background && e.pointerType === 'mouse')))) return;
    // Capture before the part's handler so panning across a full sheet
    // cannot select, move or unlock any copy underneath the pointer.
    e.preventDefault();
    e.stopPropagation();
    const view = frame.current!;
    view.setPointerCapture(e.pointerId);
    drag.current = { pointer: e.pointerId, x: view.scrollLeft + e.clientX, y: view.scrollTop + e.clientY };
  }
  function movePan(e: PointerEvent) {
    const from = drag.current;
    if (from?.pointer === e.pointerId) frame.current!.scrollTo(from.x - e.clientX, from.y - e.clientY);
  }
  function endPan(e: PointerEvent) {
    if (drag.current?.pointer === e.pointerId) drag.current = null;
  }

  return <>
    <div class="sheet-tools" role="group" aria-label={`View ${sheet}`}>
      <button type="button" aria-label="Zoom out" title="Zoom out" disabled={!zoom} onClick={() => magnify(scale / 1.5)}>−</button>
      <span class="scale" title="Zoom relative to the whole sheet">{Math.round(scale * 100)}%</span>
      <button type="button" aria-label="Zoom in" title="Zoom in" disabled={scale >= MAX_SCALE} onClick={() => magnify(scale * 1.5)}>+</button>
      <button type="button" disabled={!zoom} aria-pressed={pan} onClick={() => setPan(!pan)}
        title="Drag anywhere to look around the sheet without moving parts">Pan</button>
      {zoom && <button type="button" onClick={() => onZoom(null)} title="Show the whole sheet (Esc)">Fit sheet</button>}
      <span class="view-hint">{pan ? 'Drag anywhere to pan' : zoom ? 'Wheel to zoom · Drag empty space to pan' : 'Wheel to zoom'}</span>
    </div>
    <div class="sheet-size" style={{ aspectRatio: String(aspect) }}>
      <div ref={frame} class={`sheet-window${zoom ? ' zoomed' : ''}${pan ? ' panning' : ''}`}
        style={{ '--fit-width': `min(100cqw, ${aspect} * 100cqh)`, '--scale': String(scale) }}
        onWheel={wheel} onPointerDownCapture={startPan} onPointerMove={movePan}
        onPointerUp={endPan} onPointerCancel={endPan} onLostPointerCapture={endPan}>
        {children}
      </div>
    </div>
  </>;
}
