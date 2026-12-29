/** The close-up of a sheet. Its viewBox stays in millimetres: only the drawing's width in
 * CSS pixels and the scroll position of the window around it change, never the layout. */

/** A press that moves less than this many CSS pixels is a click, on any sheet and at any zoom. */
export const DRAG_PX = 4;
/** One press of a zoom button or key. */
export const ZOOM_STEP = 1.5;
const MOST = 40;
/** Wheel events closer together than this belong to one gesture. */
const GESTURE_MS = 250;

const drawingOf = (frame: Element) => frame.firstElementChild as SVGSVGElement;
export const isZoomed = (frame: Element) => frame.classList.contains('zoomed');

/** The drawing's width when its window shows the whole sheet. */
export function fitWidth(frame: Element): number {
  const sheet = drawingOf(frame).viewBox.baseVal;
  const box = frame.getBoundingClientRect();
  return Math.min(box.width, box.height * sheet.width / sheet.height);
}

/** The drawing's width after zooming by a factor, or null once the whole sheet fits. */
export function widthAfter(frame: Element, factor: number): number | null {
  const fit = fitWidth(frame);
  // A window that has grown since can be larger than the close-up in it.
  const now = isZoomed(frame) ? Math.max(fit, drawingOf(frame).getBoundingClientRect().width) : fit;
  const width = Math.min(now * factor, MOST * fit);
  // Zooming in, even a slow pinch's smallest step counts. Zooming out, the last sliver does not.
  return factor > 1 || width > 1.01 * fit ? width : null;
}

let last: { frame: Element; x: number; y: number; point: DOMPoint; view: string } | null = null;

/** Note the sheet point at a screen position. The answer scrolls it back there after a resize.
 * While a side of the sheet still fits it stays centred, so the point drifts off: aim again at the
 * same point for as long as neither the pointer nor the view has moved. */
export function holdPoint(frame: Element, x: number, y: number): () => void {
  const svg = drawingOf(frame);
  const view = () => [svg.getBoundingClientRect().width, frame.scrollLeft, frame.scrollTop].join();
  const again = last?.frame === frame && last.x === x && last.y === y && last.view === view();
  const point = again ? last!.point : new DOMPoint(x, y).matrixTransform(svg.getScreenCTM()!.inverse());
  return () => {
    const now = point.matrixTransform(svg.getScreenCTM()!);
    frame.scrollBy(now.x - x, now.y - y);
    last = { frame, x, y, point, view: view() };
  };
}

/** The window a zoom button works on when no sheet is named: the one most in view. */
export function mostInView(list: Element): HTMLElement | undefined {
  const area = list.getBoundingClientRect();
  const [top, bottom] = [Math.max(0, area.top), Math.min(innerHeight, area.bottom)];
  const seen = (frame: Element) => {
    const box = frame.getBoundingClientRect();
    return Math.min(box.bottom, bottom) - Math.max(box.top, top);
  };
  return [...list.querySelectorAll<HTMLElement>('.sheet-window')]
    .reduce<HTMLElement | undefined>((best, f) => (best && seen(best) >= seen(f) ? best : f), undefined);
}

function scrolledDown(frame: Element): boolean {
  for (let e = frame.parentElement; e; e = e.parentElement) if (e.scrollTop > 0) return true;
  return false;
}

/**
 * Reads wheel events over the list of sheets: a zoom factor, or null to let the browser scroll.
 * A pinch arrives as Ctrl + wheel and always zooms. The plain wheel zooms an enlarged sheet, and
 * enlarges a whole one unless turning it up scrolls back through a long list or the page.
 * What a gesture began as, it stays: a scroll that meets a sheet does not turn into a zoom,
 * and zooming out does not run on into a scroll.
 */
export function wheelReader(): (event: WheelEvent) => { frame: HTMLElement; factor: number } | null {
  let last = { at: -Infinity, zooms: false };
  return (event) => {
    // Firefox counts in lines only if asked for the unit before the distance.
    const unit = [1, 33, 600][event.deltaMode];
    const frame = (event.target as Element).closest<HTMLElement>('.sheet-window');
    const pinch = event.ctrlKey || event.metaKey;
    const going = event.timeStamp - last.at < GESTURE_MS;
    // A finger that wavers for one event does not end a zoom. Shift is asked for, so it always scrolls sideways.
    const sideways = event.shiftKey || (!going && Math.abs(event.deltaX) > Math.abs(event.deltaY));
    const zooms = !!frame && event.cancelable
      && (pinch || (!sideways && (going ? last.zooms : isZoomed(frame) || (event.deltaY < 0 && !scrolledDown(frame)))));
    last = { at: event.timeStamp, zooms };
    if (!frame || !zooms) return null;
    // Shift turns a wheel's distance sideways, with Ctrl held too.
    const px = (event.shiftKey ? event.deltaY || event.deltaX : event.deltaY) * unit;
    // A pinch sends small steps, a wheel about 100 a notch. Neither may jump.
    const step = Math.max(-0.25, Math.min(0.25, -px * (pinch ? 0.01 : 0.002)));
    return { frame, factor: Math.exp(step) };
  };
}
