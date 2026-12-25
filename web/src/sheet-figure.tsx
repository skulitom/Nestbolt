import type { ComponentChildren } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { grainOf, kindOf, sheetNumber, stockOf } from './sheets';
import type { Layout, NestRequest } from './types';
import { sizeText } from './units';
import type { Unit } from './units';

/** How many times larger a sheet can be shown than it fits the page: a small part on a long roll needs the last. */
const SIZES = [1, 2, 4, 8];
/** How far a wheel is turned for the next size. A mouse tells this much at once, a touchpad in many small turns. */
const TURN = 50;

/** The least width of a column of sheets: two flat sheets or a few upright ones lie beside each other, whichever most of
 * them are, and each is as high as its proportions make it. On a wide screen they grow, and do not become more. */
export function columnWidth(request: NestRequest, layout: Layout): string {
  if (layout.sheets.length < 2) return '100%';
  const wide = layout.sheets.map((s) => { const { width_mm, height_mm } = stockOf(request, layout, s.id); return width_mm / height_mm; }).sort((a, b) => a - b);
  const ratio = wide[wide.length >> 1];
  const least = Math.round(ratio >= 1 ? Math.max(300, 200 * ratio) : Math.max(230, Math.min(300, 460 * ratio)));
  return `max(${least}px, ${ratio >= 1 ? 34 : 22}%)`;
}

/** One sheet of a layout: what it is, its picture as large as there is room for or larger, and what can be done with it. */
export function SheetFigure({ request, layout, sheet, unit, number = sheetNumber(layout, sheet), among, done, fixed, look, picture, children }: {
  request: NestRequest; layout: Layout; sheet: string; unit: Unit;
  number?: number;
  /** How many sheets there are, unless some are missing from the layout. */
  among?: number;
  /** It is already cut. */
  done?: boolean;
  /** It stays as large as it fits. */
  fixed?: boolean;
  /** Where to look when its size changes, from the left and the top as parts of its width and height; null for where one was looking,
   * which there is only while it is shown `larger`. */
  look?: (larger: boolean) => [number, number] | null;
  picture: ComponentChildren; children?: ComponentChildren;
}) {
  const [size, setSize] = useState(1);
  const figure = useRef<HTMLElement>(null);
  const view = useRef<HTMLDivElement>(null);
  const paper = useRef<HTMLDivElement>(null);
  /** The width at which the whole sheet fits. */
  const [fit, setFit] = useState(0);
  /** The place to look at in the next size, as parts of the sheet's width and height: in the middle, or under the pointer that chose it. */
  const aim = useRef<{ at: [number, number]; under?: MouseEvent } | null>(null);
  const turned = useRef(0);
  const stock = stockOf(request, layout, sheet);
  const pieces = layout.placements.filter((p) => p.sheet_id === sheet).length;
  const grain = grainOf(request, stock);
  const kind = kindOf(request, layout, sheet);

  function show(next: number, under?: MouseEvent) {
    if (next === size) return;
    const [box, drawn] = [view.current!, paper.current!];
    if (size === 1) setFit(drawn.clientWidth);
    const seen = drawn.getBoundingClientRect();
    aim.current = under ? { at: [(under.clientX - seen.left) / seen.width, (under.clientY - seen.top) / seen.height], under }
      : { at: look?.(size > 1) ?? (size === 1 ? [0.5, 0.5]
        : [(box.scrollLeft + box.clientWidth / 2) / drawn.clientWidth, (box.scrollTop + box.clientHeight / 2) / drawn.clientHeight]) };
    setSize(next);
  }
  useLayoutEffect(() => {
    const [box, drawn, to] = [view.current!, paper.current!, aim.current];
    if (!to) return;
    aim.current = null;
    figure.current!.scrollIntoView({ block: 'nearest' });
    const seen = box.getBoundingClientRect();
    const [x, y] = to.under ? [to.under.clientX - seen.left, to.under.clientY - seen.top] : [box.clientWidth / 2, box.clientHeight / 2];
    box.scrollLeft = to.at[0] * drawn.clientWidth - x;
    box.scrollTop = to.at[1] * drawn.clientHeight - y;
  }, [size]);
  // What people try on a picture that is too small: a double click, and the wheel with Ctrl, which two fingers on a touchpad are too.
  const gestures = fixed ? {} : {
    onDblClick: (event: MouseEvent) => show(SIZES[(SIZES.indexOf(size) + 1) % SIZES.length], event),
    onWheel: (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      // Otherwise the browser makes the whole page larger.
      event.preventDefault();
      turned.current -= event.deltaY * (event.deltaMode ? TURN : 1);
      if (Math.abs(turned.current) < TURN) return;
      show(SIZES[Math.min(SIZES.length - 1, Math.max(0, SIZES.indexOf(size) + Math.sign(turned.current)))], event);
      turned.current = 0;
    },
  };

  return (
    <figure ref={figure} class={`sheet-figure${size > 1 ? ' larger' : ''}${done ? ' done' : ''}`} style={{ '--ratio': stock.width_mm / stock.height_mm }}>
      <div class="sheet-head">
        <h3>Sheet {number}{among ? ` of ${among}` : ''}</h3>
        <p>{[sizeText(stock.width_mm, stock.height_mm, unit), `${pieces} piece${pieces === 1 ? '' : 's'}`, kind, done && 'already cut'].filter(Boolean).join(' · ')}</p>
        {fixed ? null : <div class="sheet-size" role="group" aria-label={`Size of sheet ${number} on the screen`} title="Or double-click the sheet, or turn the wheel with Ctrl">
          {SIZES.map((n) => <button key={n} type="button" aria-pressed={size === n} onClick={() => show(n)}>{n === 1 ? 'Fit' : `${n}×`}</button>)}
        </div>}
      </div>
      <div class={`sheet-body ${grain ?? ''}`}>
        <div ref={view} class="sheet-view" {...gestures} {...(size > 1 ? { tabIndex: 0, role: 'region', 'aria-label': `Sheet ${number}, ${size} times larger` } : {})}>
          <div ref={paper} class="sheet-paper" style={size > 1 ? { width: `${fit * size}px` } : undefined}>{picture}</div>
        </div>
        {grain ? <p class="grain" title="Which way the grain of the sheet runs, as this layout supposes">Grain</p> : null}
      </div>
      {children}
    </figure>
  );
}
