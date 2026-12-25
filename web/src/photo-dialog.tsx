import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { fittedCorners } from './photo-edge';
import { contains, distance, inOrder } from './photo-geometry';
import { flattened, openPhoto } from './photo-picture';
import type { Photo, Shown } from './photo-picture';
import { PhotoStage } from './photo-stage';
import type { Hand, StageLine } from './photo-stage';
import { CheckStep, EdgeStep, Ends, FITTED, Grid, gridStep, roundedUp, SizeStep, StartStep } from './photo-steps';
import type { Tool } from './photo-steps';
import { begin, groups, inGroup, isOpen, measureWith, offBy, onBed, pieceOf, toAsk } from './photo-work';
import type { Mark, Work } from './photo-work';
import type { Found } from './photo-worker';
import { nameOf } from './sheet-outline';
import { withShape } from './sheet-sizes';
import type { Point } from './types';
import { isBrowsers } from './typing';
import { sizeText, withUnit } from './units';
import { messageOf } from './use-app';
import type { AppState } from './use-app';
import { REDO_KEYS, UNDO_KEYS } from './use-job';

/** The button at a sheet size, and the window that it opens. */
export function OutlineFromPhoto({ app, sheet }: { app: AppState; sheet: number }) {
  const [open, setOpen] = useState(false);
  return <>
    <button type="button" disabled={!!app.busy} aria-label={`Outline from a photo for sheet size ${sheet + 1}`} onClick={() => setOpen(true)}>Outline from a photo…</button>
    {open ? <PhotoDialog app={app} sheet={sheet} onClose={() => setOpen(false)} /> : null}
  </>;
}

/** What is asked before the window closes with work in it. The keys go on from the answer that loses nothing. */
function Leaving({ onClose, onStay }: { onClose: () => void; onStay: () => void }) {
  const stay = useRef<HTMLButtonElement>(null);
  useEffect(() => stay.current!.focus(), []);
  return <div class="photo-ask" role="alert"><p>Close without this outline? The photo and its points are not kept.</p>
    <div class="choices"><button type="button" onClick={onClose}>Close without it</button><button ref={stay} type="button" onClick={onStay}>Go on</button></div></div>;
}

const STEPS = ['Photo', 'True size', 'Edge', 'Check'];
const [PHOTO, SIZE, EDGE, CHECK] = [0, 1, 2, 3];
/** What was said about the photo, and at which step. Changes in a row with the same `by` are taken back together. */
interface Said { work: Work; at: number; by?: unknown }

/** From a photo of a piece to its outline in true size. Nothing leaves the browser, and the photo is not kept. */
function PhotoDialog({ app, sheet, onClose }: { app: AppState; sheet: number; onClose: () => void }) {
  const { unit } = app;
  const dialog = useRef<HTMLDialogElement>(null);
  const [photo, setPhoto] = useState<Photo | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [leaving, setLeaving] = useState(false);
  const [tool, setTool] = useState<Tool>('find');
  /** Another sheet of paper is being marked. */
  const [adding, setAdding] = useState(false);
  const [above, setAbove] = useState(false);
  const [keepOff, setKeepOff] = useState(true);
  const [{ past, now: { work, at }, future }, setHistory] = useState<{ past: Said[]; now: Said; future: Said[] }>(
    () => ({ past: [], now: { work: begin(unit === 'in' ? 'letter' : 'a4'), at: PHOTO }, future: [] }));

  const change = (part: Partial<Work>, by?: unknown) => {
    setProblem(null);
    setHistory(({ past, now }) => ({ past: by !== undefined && by === now.by ? past : [...past, now], now: { work: { ...now.work, ...part }, at: now.at, by }, future: [] }));
  };
  const go = (step: number) => { setProblem(null); setLeaving(false); setHistory((h) => ({ ...h, now: { work: h.now.work, at: step } })); };
  const step = (back: boolean) => setHistory((h) => {
    const [last, next] = [h.past[h.past.length - 1], h.future[0]];
    if (back) return last ? { past: h.past.slice(0, -1), now: { work: last.work, at: last.at }, future: [h.now, ...h.future] } : h;
    return next ? { past: [...h.past, h.now], now: { work: next.work, at: next.at }, future: h.future.slice(1) } : h;
  });

  // ---- The photo ----

  async function open(files: FileList | File[] | null) {
    const [file] = files ?? [];
    if (!file || opening) return;
    // Where something would be lost by it, another photo is not opened by the way.
    if (at !== PHOTO) { setProblem(`${file.name} was not opened, because another photo starts again from the beginning. Open it at “1. Photo”.`); return; }
    setProblem(null); setLeaving(false); setOpening(file.name);
    try {
      setPhoto(await openPhoto(file));
      setTool('find'); setAbove(false); setAdding(false);
      setHistory(({ now: { work } }) => ({ past: [], now: { work: { ...begin(work.known), sides: work.sides, bed: work.bed }, at: SIZE }, future: [] }));
    } catch (e) {
      setProblem(`${file.name} was not opened. ${messageOf(e)}`);
    } finally { setOpening(null); }
  }
  /** Ctrl+Z and its opposite. While a window is open, the page behind it leaves them alone. */
  function press(e: KeyboardEvent) {
    if (e.altKey || !(e.ctrlKey || e.metaKey)) return;
    const key = /^[a-z]$/i.test(e.key) ? e.key.toLowerCase() : e.code === 'KeyZ' ? 'z' : e.code === 'KeyY' ? 'y' : '';
    const back = key === 'z' && !e.shiftKey;
    if (!(back || key === 'z' || (key === 'y' && !e.shiftKey)) || isBrowsers(e.target, back)) return;
    e.preventDefault();
    step(back);
  }
  const latest = useRef({ open, press });
  latest.current = { open, press };
  useEffect(() => {
    dialog.current!.showModal();
    // What is dropped or pasted while the window is open is for it, and not for the page behind it.
    const paste = (e: ClipboardEvent) => {
      if (e.clipboardData?.files.length) { e.preventDefault(); void latest.current.open([...e.clipboardData.files]); }
      e.stopPropagation();
    };
    const drag = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes('Files')) return;
      e.preventDefault(); e.stopPropagation();
      if (e.type === 'drop') void latest.current.open(e.dataTransfer.files);
    };
    // So are the keys, wherever the focus is: a button that is gone took it along.
    const keys = (e: KeyboardEvent) => latest.current.press(e);
    addEventListener('paste', paste, true);
    for (const kind of ['dragover', 'drop'] as const) addEventListener(kind, drag, true);
    addEventListener('keydown', keys);
    return () => {
      removeEventListener('paste', paste, true);
      for (const kind of ['dragover', 'drop'] as const) removeEventListener(kind, drag, true);
      removeEventListener('keydown', keys);
    };
  }, []);

  // The photo and its points are nowhere else, so the browser asks before it closes or reloads the page, from the first point on.
  const unused = !!(work.marks.length || work.outline.length);
  useLayoutEffect(() => {
    if (!unused) return;
    const ask = (e: BeforeUnloadEvent) => e.preventDefault();
    addEventListener('beforeunload', ask);
    return () => removeEventListener('beforeunload', ask);
  }, [unused]);

  // A button that is gone, or grey, took the focus with it. The keys go on from the photo.
  useEffect(() => {
    if (!document.activeElement?.closest('dialog') || document.activeElement.matches(':disabled')) {
      dialog.current!.querySelector<HTMLElement>('.photo-stage, .photo-choose input')?.focus({ preventScroll: true });
    }
  });

  // ---- What follows from what was said ----

  const picture = useMemo((): [number, number] => (photo ? [photo.pixels.width, photo.pixels.height] : [1, 1]), [photo]);
  const measured = useMemo(() => measureWith(work, picture), [picture, work.known, work.sides, work.length, work.marks, work.exchanged]);
  const measure = typeof measured === 'string' ? null : measured;
  const asked = useMemo(() => (measure ? toAsk(work, picture, measure) : null), [measure, work.sure]);
  const piece = useMemo(() => (measure ? pieceOf(work, measure) : null), [measure, work]);
  const ready = piece?.sheet.outline_mm.length && !piece.crossed.length ? piece : null;
  /** How far off it can be, and whether that comes from the points of the edge: with exact ones it would be much less. */
  const off = useMemo(() => {
    if (!ready || !measure || at !== CHECK) return null;
    const [mm, least] = [work.fuzz, work.fuzz.map(() => 1)].map((fuzz) => offBy({ ...work, fuzz }, measure, picture));
    return { mm, byPoints: least < 0.6 * mm };
  }, [ready, at === CHECK]);
  const last = !photo ? PHOTO : !measure || isOpen(asked) ? SIZE : !ready ? EDGE : CHECK;
  const small = useMemo(() => (photo && measure && at === SIZE ? flattened(photo, measure, 2e5) : null), [photo, measure, at === SIZE]);
  const fromAbove = at === CHECK || (above && at !== PHOTO);
  const flat = useMemo(() => (photo && measure && fromAbove ? flattened(photo, measure, 4e6) : null), [photo, measure, fromAbove]);
  const shown = useMemo((): Shown | null => flat ?? (photo && { canvas: photo.canvas, from: (p) => p, to: (p) => p }), [photo, flat]);
  const atBorder = useMemo(() => work.outline.some(([x, y]) => Math.min(x, y, picture[0] - x, picture[1] - y) < picture[0] / 200), [work.outline, picture]);

  // ---- Changes on the photo ----

  /** How far a hand is off, in pixels of the photo. */
  const error = (hand: Hand) => Math.max(0.7, (hand.with === 'touch' ? 1 : 0.6) * hand.coarse);
  /** Corners near those of the paper are put where its edges meet, if these can be seen. */
  function settled(marks: Mark[], hand: Hand): Mark[] {
    if (!photo || work.known === 'length') return marks;
    return groups({ ...work, marks }).flatMap((group) => {
      const ring = group.length === 4 ? inOrder(group.map((m) => m.at)) : 'small';
      if (typeof ring === 'string') return group;
      const shortest = Math.min(...ring.map((p, i) => distance(p, ring[(i + 1) % 4])));
      const { corners, exact } = fittedCorners(photo.pixels, ring, Math.min(shortest / 8, Math.max(6, 5 * hand.coarse)));
      return ring.map((p, i) => {
        const mark = group.find((m) => m.at === p)!;
        return exact[i] && !mark.kept ? { at: corners[i], error: FITTED } : mark;
      });
    });
  }
  const placing = at === SIZE ? !flat && (adding || !work.marks.length || work.marks.length % inGroup(work) > 0)
    : at === EDGE && (tool !== 'points' || !work.closed);

  function onPlace(p: Point, hand: Hand) {
    if (at === SIZE) {
      const marks = [...work.marks, { at: p, error: error(hand) }];
      change({ marks: marks.length % inGroup(work) ? marks : settled(marks, hand) });
      setAdding(false);
    } else if (tool === 'spots') change({ draft: [...work.draft, p] });
    else if (tool === 'points') change({ outline: [...work.outline, p], fuzz: [...work.fuzz, error(hand)] });
    else find(p);
  }
  function onPoints(key: string, points: Point[], { index, hand, drag, done }: { index: number; hand: Hand; drag: object; done: boolean }) {
    if (key === 'outline') {
      const fuzz = points.map((p) => work.fuzz[work.outline.indexOf(p)] ?? error(hand));
      change(points.length > 2 || !work.closed ? { outline: points, fuzz } : { outline: [], fuzz: [], closed: false }, drag);
      // The next click would look for the edge again, and lose what was put right by hand.
      setTool('points');
    } else if (key === 'draft') change({ draft: points }, drag);
    else if (key.startsWith('spot')) change({ spots: work.spots.flatMap((spot, i) => (key !== `spot ${i}` ? [spot] : points.length > 2 ? [points] : [])) }, drag);
    else {
      const from = Number(key.split(' ')[1]) * inGroup(work);
      // With the keys, or zoomed in, a hand is as exact as the app: then it has the last word.
      const kept = hand.with === 'keys' || error(hand) <= FITTED;
      const marks = work.marks.map((m, i) => (i === from + index ? { at: points[index], error: error(hand), kept } : m));
      change({ marks: done && hand.with !== 'keys' ? settled(marks, hand) : marks }, drag);
    }
  }
  /** The drag was the beginning of something else. */
  const onCancel = (drag: object) => setHistory((h) => (h.now.by === drag && h.past.length ? { ...h, past: h.past.slice(0, -1), now: h.past[h.past.length - 1] } : h));
  const onJoin = (key: string) => change(key === 'draft' ? { spots: [...work.spots, work.draft], draft: [] } : { closed: true });

  const worker = useRef<Worker | null>(null);
  const [looking, setLooking] = useState(false);
  const [nothing, setNothing] = useState(false);
  const stop = () => { worker.current?.terminate(); worker.current = null; setLooking(false); };
  useEffect(() => stop, []);
  // What was looked for with other corners, or before a step back, is not wanted any more.
  useEffect(() => { stop(); setNothing(false); }, [work, at]);
  /** Looks for the edge again with what is known since this click: it adds what is there, or takes it out when it is in the outline. */
  function find(p: Point) {
    if (!photo) return;
    const { piece, other } = work.found;
    const inside = work.closed && !!piece.length && contains(work.outline, p) && !work.spots.some((spot) => contains(spot, p));
    const hints = { piece: inside ? piece : [...piece, p], other: inside ? [...other, p] : other,
      papers: onBed(work) || work.known === 'length' ? [] : groups(work).map((group) => group.map((m) => m.at)) };
    stop();
    setNothing(false); setLooking(true);
    const next = worker.current = new Worker(new URL('./photo-worker.ts', import.meta.url), { type: 'module' });
    next.onmessage = ({ data }: MessageEvent<Found | null>) => {
      stop();
      if (!data) { setNothing(true); return; }
      // Bad spots that a hand drew, or changed, stay, and what is found at their places is not wanted.
      const own = work.spots.filter((spot) => !work.found.spots.includes(spot));
      const touch = (a: readonly Point[], b: readonly Point[]) => a.some((p) => contains(b, p)) || b.some((p) => contains(a, p));
      change({ outline: data.outline, closed: true, spots: [...data.spots.filter((spot) => !own.some((other) => touch(spot, other))), ...own],
        fuzz: data.outline.map(() => Math.max(1, Math.max(...picture) / 1440)), found: { ...data, piece: hints.piece, other: hints.other } });
    };
    next.onerror = () => { stop(); setNothing(true); };
    next.postMessage({ picture: photo.pixels, hints });
  }

  // ---- What the stage shows ----

  const lines: StageLine[] = groups(work).map((group, i) => ({ key: `paper ${i}`, kind: 'paper', points: group.map((m) => m.at), closed: group.length === 4,
    name: at === SIZE && !flat ? (work.known === 'length' ? 'Length' : i ? `Corners of sheet ${i + 1}` : 'Corners') : undefined }));
  if (at > SIZE) {
    lines.push({ key: 'outline', kind: 'edge', points: work.outline, closed: work.closed, free: true, faint: work.found.faint, name: at === EDGE && tool !== 'spots' ? 'Outline' : undefined });
    work.spots.forEach((spot, i) => lines.push({ key: `spot ${i}`, kind: 'spot', points: spot, closed: true, free: true, name: at === EDGE && tool === 'spots' ? `Bad spot ${i + 1}` : undefined }));
    if (at === EDGE && tool === 'spots') lines.push({ key: 'draft', kind: 'spot', points: work.draft, closed: false, free: true, name: 'New bad spot' });
  }

  // ---- The end ----

  function close() { dialog.current?.close(); onClose(); }
  const leave = () => (unused ? setLeaving(true) : close());
  function use() {
    if (!ready || !photo) return;
    const { width_mm, height_mm, outline_mm, defects_mm } = ready.sheet;
    const edge = keepOff && off ? roundedUp(off.mm, unit) : 0;
    const before = app.job.request.edge_spacing_mm;
    const spots = defects_mm.length ? `, ${defects_mm.length} bad spot${defects_mm.length > 1 ? 's' : ''}` : '';
    app.change((j) => {
      const { request, ...next } = withShape(j, j.request.sheets[sheet].id!, { name: nameOf(photo.name), width_mm, height_mm, outline_mm, defects_mm, outline_tolerance_mm: 0 }, { from: photo.name });
      return { ...next, sheetMessages: [`Sheet size ${sheet + 1}: outline from ${photo.name}, ${sizeText(width_mm, height_mm, unit)}${spots}.${edge > before ? ` Edge spacing is now ${withUnit(edge, unit)}.` : ''}`],
        request: { ...request, edge_spacing_mm: Math.max(before, edge) } };
    });
    close();
  }

  return (
    <dialog ref={dialog} class="photo-dialog" aria-labelledby="photo-title" onCancel={(e) => { e.preventDefault(); leave(); }}>
      <div class="photo-head">
        <h2 id="photo-title">Outline from a photo</h2>
        <ol>{STEPS.map((name, i) => <li key={name}><button type="button" aria-current={i === at ? 'step' : undefined} disabled={i > last} onClick={() => go(i)}>{i + 1}. {name}</button></li>)}</ol>
        <button type="button" class="icon" aria-label="Close" onClick={leave}>×</button>
      </div>
      {!photo || at === PHOTO ? <StartStep {...{ open, opening, problem, photo }} /> : <div class="photo-body">
        <div class="photo-view">
          <PhotoStage key={flat ? 'above' : 'photo'} shown={shown!} lines={lines} placing={placing} marks={at > SIZE ? piece?.crossed : undefined} onPlace={onPlace}
            onPoints={at === EDGE || (at === SIZE && !flat) ? onPoints : undefined} onCancel={onCancel} onJoin={onJoin}
            label="The photo. The arrow keys move a cross over it, and Enter does what a click does there. Page Down takes the next point: the arrow keys then move it, and Delete takes it out. Plus and minus zoom.">
            {(on, scale) => <>
              {flat ? <Grid {...{ flat, unit, scale }} at={on} /> : null}
              {flat ? <text x="12" y="24">Squares of {withUnit(gridStep(flat, unit, scale), unit)}</text> : null}
              {at === CHECK && piece ? <Ends ends={piece.ends.map((p) => on(shown!.from(p)))} /> : null}
            </>}
          </PhotoStage>
          {measure && at !== CHECK ? <div class="units photo-views" role="radiogroup" aria-label="View">{([[false, 'As taken'], [true, 'From above']] as const).map(([value, text]) => <label key={text}>
            <input type="radio" name="photo-view" checked={above === value} onChange={() => setAbove(value)} />{text}</label>)}</div> : null}
        </div>
        <div class="photo-panel">
          {problem ? <p class="error" role="alert">{problem}</p> : null}
          {at === SIZE ? <SizeStep key="size" {...{ work, change, unit, measured, asked, small, adding }} onAdd={() => setAdding(!adding)} />
            : at === EDGE ? <EdgeStep key="edge" {...{ work, change, unit, tool, setTool, piece, measure, looking, nothing, atBorder }} />
              : ready && off ? <CheckStep key="check" {...{ work, change, unit, keepOff, setKeepOff }} off={off.mm} byPoints={off.byPoints} piece={ready} edge={app.job.request.edge_spacing_mm} sheets={app.job.request.sheets.length} /> : null}
        </div>
      </div>}
      {photo || leaving ? <div class="photo-foot">
        {leaving ? <Leaving onClose={close} onStay={() => { setLeaving(false); dialog.current!.querySelector<HTMLElement>('.photo-panel h3, .photo-choose input')!.focus(); }} /> : null}
        <button type="button" disabled={!past.length} title={UNDO_KEYS} onClick={() => step(true)}>Undo</button>
        <button type="button" disabled={!future.length} title={REDO_KEYS} onClick={() => step(false)}>Redo</button>
        <span />
        {at === PHOTO ? null : <button type="button" onClick={() => go(at - 1)}>Back</button>}
        {at === CHECK ? <button type="button" class="primary" disabled={!ready || !!app.busy} onClick={use}>Use this outline</button>
          : <button type="button" class="primary" disabled={at >= last} onClick={() => go(at + 1)}>Next: {STEPS[at + 1]}</button>}
      </div> : null}
    </dialog>
  );
}
