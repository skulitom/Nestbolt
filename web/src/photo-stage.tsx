import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { ComponentChildren } from 'preact';
import { distance, nearestOn } from './photo-geometry';
import type { Shown } from './photo-picture';
import type { Point } from './types';

/** A line over the picture, its points in the photo. */
export interface StageLine {
  key: string;
  /** What a person who hears the page is told: "Outline". Its points can be taken hold of when it has one. */
  name?: string;
  points: readonly Point[]; closed: boolean;
  kind: 'paper' | 'edge' | 'spot';
  /** Points can be put on it and taken from it. */
  free?: boolean;
  /** Its parts, from one point to the next, where the picture shows no edge. They are dashed. */
  faint?: readonly (readonly [Point, Point])[];
}

/** What a hand did: with what, and how many pixels of the photo one of the screen covers there. */
export interface Hand { with: 'mouse' | 'touch' | 'keys'; coarse: number }

/** The picture in the window: `scale` pixels of the screen for each of its own, and where its corner is. */
interface View { scale: number; x: number; y: number }

const LOUPE = 132;
/** Farther than this from where it went down, a press is a drag. */
const STILL = 4;

/** A picture that can be moved and zoomed, with lines over it whose points can be moved: with a mouse, a finger or the keys. */
export function PhotoStage(props: {
  shown: Shown; label: string; lines: StageLine[];
  /** A click on the picture means something, and is aimed at under the magnifier. */
  placing?: boolean;
  onPlace?: (p: Point, hand: Hand) => void;
  /** New points for a line. `drag` is the same object for all that belongs to one move; `done` is true at its end. */
  onPoints?: (key: string, points: Point[], change: { index: number; hand: Hand; drag: object; done: boolean }) => void;
  /** This move was none: all is as it was before. */
  onCancel?: (drag: object) => void;
  /** A click on the first point of an open line. */
  onJoin?: (key: string) => void;
  /** Places to be ringed: where lines cross. */
  marks?: readonly Point[];
  /** What else is drawn over the picture; `at` leads from its pixels to the screen's. */
  children?: (at: (p: Point) => Point, scale: number) => ComponentChildren;
}) {
  const { shown, label, lines, placing = false, onPlace, onPoints, onCancel, onJoin, marks = [], children } = props;
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const loupe = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<[number, number]>([0, 0]);
  /** null shows the whole picture, whatever the size of the stage. */
  const [moved, setMoved] = useState<View | null>(null);
  const [chosen, choose] = useState<{ key: string; index: number } | null>(null);
  /** Where a point would be put or is being moved, on the screen. */
  const [aim, setAim] = useState<{ at: Point; by: Hand['with'] } | null>(null);
  const [over, setOver] = useState<'point' | 'line' | null>(null);

  const [width, height] = [shown.canvas.width, shown.canvas.height];
  const fit = Math.max(0.001, Math.min((size[0] - 24) / width, (size[1] - 24) / height));
  const view = moved ?? { scale: fit, x: (size[0] - fit * width) / 2, y: (size[1] - fit * height) / 2 };
  const at = (p: Point): Point => [view.x + view.scale * p[0], view.y + view.scale * p[1]];
  const place = ([x, y]: Point): Point => shown.to([(x - view.x) / view.scale, (y - view.y) / view.scale]);
  const on = (p: Point) => at(shown.from(p));
  const coarse = (p: Point) => distance(place(p), place([p[0] + 1, p[1]]));
  const inside = (p: Point): Point => [Math.max(0, Math.min(width, (p[0] - view.x) / view.scale)), Math.max(0, Math.min(height, (p[1] - view.y) / view.scale))];
  /** The place in the photo under a place on the screen, and never beside the picture. */
  const placeIn = (p: Point): Point => shown.to(inside(p));

  /** Zoom by `by`, with what is at `around` staying there. */
  const zoom = (by: number, around: Point = [size[0] / 2, size[1] / 2], from: View = view) => {
    const scale = Math.max(fit, Math.min(12, from.scale * by));
    put({ scale, x: around[0] - (around[0] - from.x) * scale / from.scale, y: around[1] - (around[1] - from.y) * scale / from.scale });
  };
  /** The middle of the stage is always on the picture, so that it cannot be lost. */
  const put = ({ scale, x, y }: View) => setMoved(scale <= fit ? null : {
    scale, x: Math.max(size[0] / 2 - scale * width, Math.min(size[0] / 2, x)), y: Math.max(size[1] / 2 - scale * height, Math.min(size[1] / 2, y)) });

  useEffect(() => {
    const box = stage.current!;
    const measure = () => setSize([box.clientWidth, box.clientHeight]);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(box);
    return () => watch.disconnect();
  }, []);
  // Another picture, such as the view from above, is shown whole.
  useEffect(() => { setMoved(null); setAim(null); }, [width, height]);

  useLayoutEffect(() => {
    const [c, dots] = [canvas.current!, window.devicePixelRatio || 1];
    [c.width, c.height] = [Math.round(size[0] * dots), Math.round(size[1] * dots)];
    const context = c.getContext('2d');
    if (!context) return;
    context.setTransform(dots * view.scale, 0, 0, dots * view.scale, dots * view.x, dots * view.y);
    context.imageSmoothingQuality = 'high';
    context.imageSmoothingEnabled = view.scale * dots < 3;
    context.drawImage(shown.canvas, 0, 0);
  }, [shown, size, view.scale, view.x, view.y]);

  // ---- The magnifier ----

  const magnified = aim ? Math.min(8, Math.max(5 * view.scale, 0.75)) : 0;
  useLayoutEffect(() => {
    const c = loupe.current;
    const context = c?.getContext('2d');
    if (!c || !context || !aim) return;
    const dots = window.devicePixelRatio || 1;
    c.width = c.height = Math.round(LOUPE * dots);
    const [x, y] = [(aim.at[0] - view.x) / view.scale, (aim.at[1] - view.y) / view.scale];
    const k = dots * magnified;
    context.setTransform(k, 0, 0, k, dots * LOUPE / 2 - k * x, dots * LOUPE / 2 - k * y);
    context.imageSmoothingEnabled = k < 3;
    context.drawImage(shown.canvas, 0, 0);
    const colour = (name: string) => getComputedStyle(c).getPropertyValue(name);
    for (const line of lines) {
      if (line.points.length < 2) continue;
      const path = new Path2D();
      line.points.forEach((p, i) => { const q = shown.from(p); if (i) path.lineTo(...q); else path.moveTo(...q); });
      if (line.closed) path.closePath();
      context.lineWidth = 1.5 * dots / k;
      context.strokeStyle = colour(line.kind === 'spot' ? '--danger' : '--accent');
      context.stroke(path);
    }
  });

  // ---- Taking hold of points ----

  const held = lines.filter((line) => line.name);
  const lineOf = (key?: string) => held.find((line) => line.key === key);
  /** The point under a place on the screen, or the place on a line where one can be added. */
  const find = (p: Point, reach: number): { line: StageLine; index: number; add: boolean } | null => {
    let best: { line: StageLine; index: number; add: boolean; away: number } | null = null;
    for (const line of held) line.points.forEach((q, index) => {
      const away = distance(on(q), p);
      if (away <= (best?.away ?? reach)) best = { line, index, add: false, away };
    });
    if (best) return best;
    for (const line of held) if (line.free && line.closed) line.points.forEach((q, index) => {
      const away = distance(nearestOn(on(q), on(line.points[(index + 1) % line.points.length]), p), p);
      if (away <= (best?.away ?? reach * 0.7)) best = { line, index: index + 1, add: true, away };
    });
    return best;
  };
  const change = (line: StageLine, index: number, to: Point, drag: object, done: boolean, hand: Hand, add = false) => {
    const points = add ? [...line.points.slice(0, index), to, ...line.points.slice(index)] : line.points.map((p, i) => (i === index ? to : p));
    onPoints?.(line.key, points, { index, hand, drag, done });
  };

  function takeOut() {
    const line = lineOf(chosen?.key);
    if (line) onPoints?.(line.key, line.points.filter((_, i) => i !== chosen!.index), { index: -1, hand: { with: 'keys', coarse: 0 }, drag: {}, done: true });
    choose(null);
    stage.current!.focus();
  }

  interface Press { id: number; by: 'mouse' | 'touch'; from: Point; still: boolean; what: 'point' | 'aim' | 'move'; view: View;
    line?: string; index: number; off: Point; drag: object }
  const press = useRef<Press | null>(null);
  const fingers = useRef(new Map<number, Point>());
  const pinch = useRef<{ apart: number; middle: Point; view: View } | null>(null);
  const where = (e: PointerEvent | WheelEvent): Point => { const box = stage.current!.getBoundingClientRect(); return [e.clientX - box.left, e.clientY - box.top]; };
  const by = (e: PointerEvent): 'mouse' | 'touch' => (e.pointerType === 'mouse' ? 'mouse' : 'touch');
  function down(e: PointerEvent) {
    if (e.button > 0 || (e.target as Element).closest('button')) return;
    const p = where(e);
    stage.current!.setPointerCapture(e.pointerId);
    fingers.current.set(e.pointerId, p);
    if (fingers.current.size === 2) {
      // The second finger: it was no aiming and no moving of a point.
      const [a, b] = [...fingers.current.values()];
      if (press.current) onCancel?.(press.current.drag);
      press.current = null;
      setAim(null);
      pinch.current = { apart: distance(a, b), middle: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], view };
      return;
    }
    const hit = onPoints ? find(p, by(e) === 'mouse' ? 10 : 24) : null;
    const spot = hit && !hit.add ? on(hit.line.points[hit.index]) : p;
    press.current = { id: e.pointerId, by: by(e), from: p, still: true, view, index: hit?.index ?? -1, line: hit?.line.key, off: [spot[0] - p[0], spot[1] - p[1]], drag: {},
      what: hit ? 'point' : placing && by(e) === 'touch' ? 'aim' : 'move' };
    choose(hit && !hit.add ? { key: hit.line.key, index: hit.index } : null);
    if (hit || (placing && by(e) === 'touch')) setAim({ at: spot, by: by(e) });
    if (hit?.add) {
      change(hit.line, hit.index, placeIn(p), press.current.drag, false, { with: by(e), coarse: coarse(p) }, true);
      press.current.still = false;
      choose({ key: hit.line.key, index: hit.index });
    }
  }

  function move(e: PointerEvent) {
    const p = where(e);
    if (fingers.current.has(e.pointerId)) fingers.current.set(e.pointerId, p);
    if (pinch.current && fingers.current.size === 2) {
      const [a, b] = [...fingers.current.values()];
      const { apart, middle, view: from } = pinch.current;
      const now: Point = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
      zoom(distance(a, b) / apart, now, { ...from, x: from.x + now[0] - middle[0], y: from.y + now[1] - middle[1] });
      return;
    }
    const was = press.current;
    if (!was) {
      if (by(e) !== 'mouse') return;
      const hit = onPoints ? find(p, 10) : null;
      setOver(hit ? (hit.add ? 'line' : 'point') : null);
      setAim(placing && !hit && onPlace ? { at: p, by: 'mouse' } : null);
      return;
    }
    if (was.id !== e.pointerId) return;
    if (was.still && distance(p, was.from) <= STILL) return;
    was.still = false;
    if (was.what === 'move') {
      setAim(null);
      put({ ...was.view, x: was.view.x + p[0] - was.from[0], y: was.view.y + p[1] - was.from[1] });
      return;
    }
    const to: Point = [p[0] + was.off[0], p[1] + was.off[1]];
    setAim({ at: to, by: was.by });
    const line = lineOf(was.line);
    if (line) change(line, was.index, placeIn(to), was.drag, false, { with: was.by, coarse: coarse(to) });
  }

  function up(e: PointerEvent) {
    fingers.current.delete(e.pointerId);
    if (pinch.current) { if (!fingers.current.size) pinch.current = null; return; }
    const was = press.current;
    if (was?.id !== e.pointerId) return;
    press.current = null;
    const p = where(e);
    const line = lineOf(was.line);
    if (e.type === 'pointercancel') onCancel?.(was.drag);
    else if (line) {
      if (was.still) { if (was.index === 0 && !line.closed && line.points.length > 2) { choose(null); onJoin?.(line.key); } }
      else change(line, was.index, line.points[was.index], was.drag, true, { with: was.by, coarse: coarse(p) });
    } else if (placing && (was.still || was.what === 'aim')) {
      // A little beside the picture means its border. Farther away, or beside the stage, nothing is meant.
      const here = p.every((v, k) => v >= 0 && v <= size[k]) && distance(p, at(inside(p))) < 20;
      if (here) onPlace?.(placeIn(p), { with: was.by, coarse: coarse(p) });
    }
    setAim(null);
  }

  // ---- The keys ----

  function key(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.target !== stage.current) return;
    const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    const line = lineOf(chosen?.key);
    const point = chosen && line?.points[chosen.index];
    if (way && point && line && onPoints) {
      const step = e.altKey ? 0.1 : e.shiftKey ? 10 : 1;
      const from = on(point);
      const to: Point = [from[0] + step * way[0], from[1] + step * way[1]];
      // All moves of one point by the keys are one step.
      change(line, chosen.index, placeIn(to), chosen, true, { with: 'keys', coarse: coarse(to) });
      setAim({ at: to, by: 'keys' });
    } else if (way) {
      const step = e.altKey ? 1 : e.shiftKey ? 50 : 10;
      const from = aim?.at ?? [size[0] / 2, size[1] / 2];
      setAim({ at: [Math.max(0, Math.min(size[0], from[0] + step * way[0])), Math.max(0, Math.min(size[1], from[1] + step * way[1]))], by: 'keys' });
    } else if ((e.key === 'Enter' || e.key === ' ') && !chosen && placing && aim) {
      const hit = find(aim.at, 6);
      if (hit && !hit.add && hit.index === 0 && !hit.line.closed && hit.line.points.length > 2) onJoin?.(hit.line.key);
      else if (hit?.add) change(hit.line, hit.index, placeIn(aim.at), {}, true, { with: 'keys', coarse: coarse(aim.at) }, true);
      else onPlace?.(placeIn(aim.at), { with: 'keys', coarse: coarse(aim.at) });
    } else if (e.key === 'PageDown' || e.key === 'PageUp') {
      const all = held.flatMap((l) => l.points.map((_, index) => ({ key: l.key, index })));
      if (!all.length || !onPoints) return;
      const now = all.findIndex((h) => h.key === chosen?.key && h.index === chosen.index);
      const next = all[(now + (e.key === 'PageDown' ? 1 : now < 0 ? 0 : -1) + all.length) % all.length];
      choose(next);
      setAim({ at: on(lineOf(next.key)!.points[next.index]), by: 'keys' });
    } else if ((e.key === 'Delete' || e.key === 'Backspace') && line?.free) takeOut();
    else if (e.key === 'Escape' && chosen) choose(null);
    else if (e.key === '+' || e.key === '=') zoom(1.4, aim?.at);
    else if (e.key === '-') zoom(1 / 1.4, aim?.at);
    else if (e.key === '0') setMoved(null);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  const nth = chosen && lineOf(chosen.key)?.points[chosen.index] ? `${lineOf(chosen.key)!.name}, point ${chosen.index + 1} of ${lineOf(chosen.key)!.points.length}` : '';
  const isChosen = (line: StageLine, i: number) => chosen?.key === line.key && chosen.index === i;
  /** Points to draw. Where they crowd, some are left out until the picture is zoomed: they would cover the line. */
  const drawn = (line: StageLine) => {
    let last: Point | null = null;
    return line.points.flatMap((p, i) => {
      const at = on(p);
      if (last && distance(at, last) < 13 && !isChosen(line, i) && (line.closed || i < line.points.length - 1)) return [];
      last = at;
      return [{ at, i }];
    });
  };
  const path = (points: readonly Point[], closed: boolean) => points.map((p, i) => `${i ? 'L' : 'M'}${on(p).map((v) => v.toFixed(1)).join(' ')}`).join('') + (closed ? 'Z' : '');
  return (
    <div ref={stage} class="photo-stage" tabIndex={0} role="application" aria-label={label} data-over={over ?? (placing ? 'place' : 'move')}
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onPointerLeave={() => { if (!press.current && aim?.by === 'mouse') setAim(null); }}
      onWheel={(e) => { e.preventDefault(); zoom(Math.exp(-Math.max(-60, Math.min(60, e.deltaY)) / 200), where(e)); }}
      onFocus={(e) => { if (e.currentTarget.matches(':focus-visible') && !aim && !press.current) setAim({ at: [size[0] / 2, size[1] / 2], by: 'keys' }); }}
      onBlur={() => { if (aim?.by === 'keys') setAim(null); }} onKeyDown={key}>
      <canvas ref={canvas} aria-hidden="true" />
      <svg width={size[0]} height={size[1]} aria-hidden="true">
        {children?.(at, view.scale)}
        {lines.map((line) => <g key={line.key} class={`photo-line ${line.kind}`}>
          <path class="under" d={path(line.points, line.closed)} />
          <path d={path(line.points, line.closed)} />
          {line.faint?.map(([a, b], i) => (line.points.includes(a) && line.points[(line.points.indexOf(a) + 1) % line.points.length] === b ? <path key={i} class="faint" d={path([a, b], false)} /> : null))}
          {line.name ? drawn(line).map(({ at: [x, y], i }) => <circle key={i} cx={x} cy={y} r={isChosen(line, i) || (i === 0 && !line.closed && line.points.length > 2) ? 7 : 4}
            class={isChosen(line, i) ? 'chosen' : ''} />) : null}
        </g>)}
        {marks.map((p, i) => { const [x, y] = on(p); return <circle key={i} class="photo-cross" cx={x} cy={y} r="11" />; })}
        {aim?.by === 'keys' ? <path class="photo-aim" d={`M${aim.at[0] - 14} ${aim.at[1]}h28M${aim.at[0]} ${aim.at[1] - 14}v28`} /> : null}
      </svg>
      {aim ? <div class={`photo-loupe ${aim.at[0] < size[0] / 2 && aim.at[1] < LOUPE + 40 ? 'right' : ''}`} aria-hidden="true">
        <canvas ref={loupe} /><svg width={LOUPE} height={LOUPE}><path class="photo-aim" d={`M0 ${LOUPE / 2}h${LOUPE / 2 - 8}m16 0h${LOUPE / 2 - 8}M${LOUPE / 2} 0v${LOUPE / 2 - 8}m0 16v${LOUPE / 2 - 8}`} /></svg></div> : null}
      <div class="photo-zoom">
        {lineOf(chosen?.key)?.free ? <button type="button" onClick={takeOut}>Take this point out</button> : null}
        <button type="button" aria-label="Zoom out" disabled={!moved} onClick={() => zoom(1 / 1.6)}>−</button>
        <button type="button" aria-label="Zoom in" onClick={() => zoom(1.6)}>+</button>
        <button type="button" disabled={!moved} onClick={() => setMoved(null)}>Whole photo</button>
      </div>
      <span class="unseen" aria-live="polite">{nth}</span>
    </div>
  );
}
