import type { ComponentChildren } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';

/** Keep one close-up per job. Fitting a sheet or opening another only
 * updates the affected views, avoiding a redraw of thousands of copies. */
export function createSheetViews() {
  const frames = new Map<string, (scale: number) => void>();
  let active: string | null = null;
  let goingBack = false, turnedAt = -Infinity;
  function fit() {
    if (active !== null) frames.get(active)?.(1);
    active = null;
  }
  /** Whether this turn of the wheel goes back up the list and zooms nothing. It does so until the wheel rests, and does not
   * enlarge the first sheet on arriving there. A turn that began by zooming a sheet does not go back. */
  function goesBack(list: Element, e: WheelEvent, enlarged = false) {
    if (e.timeStamp - turnedAt > WHEEL_REST || (enlarged && e.deltaY > 0)) goingBack = !enlarged && sheetsAbove(list);
    turnedAt = e.timeStamp;
    return goingBack;
  }
  return {
    get active() { return active; },
    fit,
    show(sheet: string, scale: number) {
      const open = frames.get(sheet);
      if (!open) return;
      if (active !== sheet) fit();
      active = sheet;
      open(scale);
    },
    goesBack,
    /** The wheel over the list, where no sheet took it. Scrolling down ends a turn, so that the next one up goes back. */
    scrolled(e: WheelEvent) {
      if (e.defaultPrevented || !plainTurn(e)) return;
      if (e.deltaY > 0) turnedAt = -Infinity;
      else goesBack(e.currentTarget as Element, e);
    },
    register(sheet: string, open: (scale: number) => void) {
      frames.set(sheet, open);
      return () => {
        frames.delete(sheet);
        if (active === sheet) active = null;
      };
    },
  };
}

export type SheetViews = ReturnType<typeof createSheetViews>;

/** Browsers too take turns of the wheel that follow each other this closely (ms) for one scroll. */
const WHEEL_REST = 500;

/** Up or down, and without a key: the others are the browser's own zoom and scrolling sideways. */
const plainTurn = (e: WheelEvent) => !(e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) && !!e.deltaY &&
  Math.abs(e.deltaX) <= Math.abs(e.deltaY);

/** Whether the top of the first of several sheets is scrolled out of view, by the list, the panel or the page. The tools
 * before the list stay at the top of the view, and cover what goes past them. */
function sheetsAbove(list: Element) {
  return list.children.length > 1 && list.querySelector('.sheet-window')!.getBoundingClientRect().top
    < list.previousElementSibling!.getBoundingClientRect().bottom - 1;
}

// Neither wheel zoom nor a captured pan moves browser focus automatically.
// An arrow left in Width would resize the sheet and discard manual edits.
// Leave a focused part alone so its keyboard controls still work.
function finishFieldEdit() {
  document.activeElement?.closest<HTMLElement>('input, select, textarea')?.blur();
}

interface Props {
  sheet: string;
  aspect: number;
  /** One of several sheets, which can be a list to scroll. */
  several: boolean;
  views: SheetViews;
  onZoom: (sheet: string, scale: number) => void;
  children: ComponentChildren;
}

/** Magnification relative to fit. Leave neighbours visible even for tiny parts. */
export function partScale(copy: SVGGElement): number {
  const svg = copy.ownerSVGElement!;
  const frame = svg.parentElement!.getBoundingClientRect();
  const sheet = svg.viewBox.baseVal;
  const box = copy.getBBox();
  const fit = Math.min(frame.width / sheet.width, frame.height / sheet.height);
  const detail = 0.65 * Math.min(frame.width / box.width, frame.height / box.height);
  return Math.min(12, Math.max(2, detail / fit));
}

/** Firefox can scroll to the root SVG instead of the selected group. Pan
 * inside the close-up in screen pixels, then reveal the window itself. */
export function revealCopy(copy: SVGGElement, align: 'center' | 'nearest') {
  const frame = copy.ownerSVGElement!.parentElement!;
  if (!frame.classList.contains('zoomed')) {
    copy.scrollIntoView({ block: align, inline: align });
    return;
  }
  panToCopy(frame, copy, align);
  frame.scrollIntoView({ block: align, inline: 'nearest' });
}

function panToCopy(frame: HTMLElement, copy: SVGGElement, align: 'center' | 'nearest') {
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
}

const MAX_SCALE = 32;

function centre(view: HTMLElement, box = view.getBoundingClientRect()) {
  return new DOMPoint(box.left + view.clientWidth / 2, box.top + view.clientHeight / 2);
}

/** A resize changes the drawing's scale. Keep the same point in the
 * middle of the window, even when the browser clamps the scrollbars. */
function keepCentreOnResize(view: HTMLElement, matrix: () => DOMMatrix) {
  let box = view.getBoundingClientRect();
  let middle = centre(view, box).matrixTransform(matrix().inverse());
  const resized = (next: DOMRect) => next.width !== box.width || next.height !== box.height;
  function remember() {
    const next = view.getBoundingClientRect();
    // A scroll caused by the resize may arrive before the observer.
    if (!resized(next)) middle = centre(view, next).matrixTransform(matrix().inverse());
  }
  const observer = new ResizeObserver(() => {
    const next = view.getBoundingClientRect();
    if (!next.width || !next.height || !resized(next)) return;
    box = next;
    const after = middle.matrixTransform(matrix());
    const target = centre(view, next);
    view.scrollBy(after.x - target.x, after.y - target.y);
    // A keyboard edit can shift the part and resize the view in the
    // same frame. Keep it reachable without dragging the page along.
    const focused = view.querySelector<SVGGElement>('.grip[aria-pressed="true"]:focus');
    if (focused) panToCopy(view, focused, 'nearest');
    remember();
  });
  observer.observe(view, { box: 'border-box' });
  view.addEventListener('scroll', remember);
  return () => {
    observer.disconnect();
    view.removeEventListener('scroll', remember);
  };
}

export function SheetView({ sheet, aspect, several, views, onZoom, children }: Props) {
  const frame = useRef<HTMLDivElement>(null);
  const anchor = useRef<{ screen: DOMPoint; sheet: DOMPoint } | null>(null);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);
  const [scale, setScale] = useState(1);
  const [pan, setPan] = useState(false);
  const zoomed = scale > 1;
  const matrix = () => (frame.current!.firstElementChild as SVGSVGElement).getScreenCTM()!;

  function magnify(next: number, at?: WheelEvent) {
    const view = frame.current!;
    next = Math.max(1, Math.min(MAX_SCALE, next));
    if (next === scale || drag.current) return;
    finishFieldEdit();
    if (next <= 1.001) return views.fit();
    const screen = at ? new DOMPoint(at.clientX, at.clientY) : centre(view);
    anchor.current = { screen, sheet: screen.matrixTransform(matrix().inverse()) };
    if (zoomed) setScale(next);
    else onZoom(sheet, next);
  }

  // The SVG viewBox stays in millimetres. Measure again after layout to
  // account for letterboxing and scrollbars appearing on either axis.
  useLayoutEffect(() => {
    const point = anchor.current;
    anchor.current = null;
    if (!zoomed) return;
    const view = frame.current!;
    if (point) {
      const after = point.sheet.matrixTransform(matrix());
      view.scrollBy(after.x - point.screen.x, after.y - point.screen.y);
    }
    return keepCentreOnResize(view, matrix);
  }, [scale]);
  useLayoutEffect(() => views.register(sheet, next => {
    setScale(next);
    setPan(false);
    drag.current = null;
  }), [views, sheet]);

  function wheel(e: WheelEvent) {
    // Preserve browser zoom, horizontal scrolling and scrolling to other
    // sheets, down and back up. Never change the scale during a part move.
    if (!plainTurn(e)) return;
    const view = frame.current!, list = view.closest('.sheets')!;
    // Browsers send a turn to the sheet where it began, also when another is under the pointer by now. That one zooms
    // instead, but a scroll that is under way stays the browser's.
    const under = document.elementFromPoint(e.clientX, e.clientY)?.closest('.sheet-window');
    if (under !== view) {
      if (under && e.deltaY < 0 && e.cancelable && !under.dispatchEvent(new WheelEvent('wheel', e))) e.preventDefault();
      return;
    }
    if (!zoomed && e.deltaY > 0) return;
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? view.clientHeight : 1;
    const back = !e.buttons && views.goesBack(list, e, zoomed);
    if (back && !zoomed) return;
    e.preventDefault();
    if (back) {
      // Left to the browser, the wheel would pan the close-up it meets on the way.
      let box: Element | null = list;
      while (box && box.scrollTop < 1) box = box.parentElement;
      box?.scrollBy(0, e.deltaY * unit);
      return;
    }
    if (e.buttons) return;
    const steps = Math.max(-4, Math.min(4, -e.deltaY * unit / 100));
    magnify(scale * 1.25 ** steps, e);
  }

  function startPan(e: PointerEvent) {
    if (!zoomed || !e.isPrimary || drag.current) return;
    const background = !(e.target as Element).closest('.grip');
    if (e.button !== 1 && !(e.button === 0 && (pan || (background && e.pointerType === 'mouse')))) return;
    // Capture before the part's handler so panning across a full sheet
    // cannot select, move or unlock any copy underneath the pointer.
    e.preventDefault();
    e.stopPropagation();
    const view = frame.current!;
    finishFieldEdit();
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
      <button type="button" aria-label="Zoom out" title="Zoom out" disabled={!zoomed} onClick={() => magnify(scale / 1.5)}>−</button>
      <span class="scale" title="Zoom relative to the whole sheet">{Math.round(scale * 100)}%</span>
      <button type="button" aria-label="Zoom in" title="Zoom in" disabled={scale >= MAX_SCALE} onClick={() => magnify(scale * 1.5)}>+</button>
      <button type="button" disabled={!zoomed} aria-pressed={pan} onClick={() => setPan(!pan)}
        title="Drag anywhere to look around the sheet without moving parts">Pan</button>
      {zoomed && <button type="button" onClick={views.fit} title="Show the whole sheet (Esc)">Fit sheet</button>}
      <span class="view-hint">{pan ? 'Drag anywhere to pan' : zoomed ? 'Wheel to zoom · Drag empty space to pan' : several ? '+ to zoom' : 'Wheel to zoom'}</span>
    </div>
    <div class="sheet-size" style={{ aspectRatio: String(aspect) }}>
      <div ref={frame} class={`sheet-window${zoomed ? ' zoomed' : ''}${pan ? ' panning' : ''}`}
        style={{ '--fit-width': `min(100cqw, ${aspect} * 100cqh)`, '--scale': String(scale) }}
        onWheel={wheel} onPointerDownCapture={startPan} onPointerMove={movePan}
        onPointerUp={endPan} onPointerCancel={endPan} onLostPointerCapture={endPan}>
        {children}
      </div>
    </div>
  </>;
}
