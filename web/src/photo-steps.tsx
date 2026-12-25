import type { ComponentChildren } from 'preact';
import { useLayoutEffect, useRef } from 'preact/hooks';
import { LengthInput, LIMITS } from './length-input';
import { bounds, through } from './photo-geometry';
import type { Measure } from './photo-geometry';
import type { Flat, Photo } from './photo-picture';
import { groups, inGroup, measuredLength, NO_EDGE, onBed, SIZES } from './photo-work';
import type { Known, Measured, Piece, Question, Work } from './photo-work';
import type { Point } from './types';
import { lengthText, sizeText, withUnit } from './units';
import type { Unit } from './units';

// What stands beside the photo in the window "Outline from a photo", step by step.

/** What a click on the photo does while the edge is drawn. */
export type Tool = 'find' | 'points' | 'spots';
type Change = (part: Partial<Work>, by?: unknown) => void;

/** Fingers are told to tap, and how to aim when they cover the place. */
const FINGERS = matchMedia('(pointer: coarse)').matches;
const CLICK = FINGERS ? 'Tap' : 'Click';
const AIM = FINGERS ? 'To aim, hold the finger down and slide it until the cross in the magnifier is on the place. Two fingers move and zoom the photo.'
  : 'The wheel zooms, and dragging moves the photo.';

const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;
/** Sizes from a photo are not known to more digits than these. */
const about = (width: number, height: number, unit: Unit) => `${lengthText(width, unit, 0)} × ${withUnit(height, unit, 0)}`;

/** The name of a step. It takes the focus when the step begins, so that the keys go on from there. */
function Title({ children }: { children: string }) {
  const title = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => title.current!.focus(), []);
  return <h3 ref={title} tabIndex={-1}>{children}</h3>;
}

/** Something to look at again. It is yellow, and red is for what has to be put right first. */
const Ask = ({ children, answers }: { children: ComponentChildren; answers?: ComponentChildren }) => (
  <div class="photo-ask" role="alert"><p>{children}</p>{answers ? <div class="choices">{answers}</div> : null}</div>);

/** The first step: a photo, and how to take one from which the size comes out right. */
export function StartStep({ open, opening, problem, photo }: { open: (files: FileList | null) => void; opening: string | null; problem: string | null; photo: Photo | null }) {
  return (
    <div class="photo-start">
      <label class="open-file photo-choose">{photo ? 'Choose another photo…' : FINGERS ? 'Take or choose a photo…' : 'Choose a photo…'}
        <input type="file" accept="image/*" autofocus disabled={!!opening} onClick={(e) => { e.currentTarget.value = ''; }} onChange={(e) => open(e.currentTarget.files)} /></label>
      {photo ? <p>{photo.name} is open. Another photo starts again from the beginning.</p> : FINGERS ? null : <p>Or drop one on this window, or paste it.</p>}
      {opening ? <p role="status">Opening {opening}…</p> : null}
      {problem ? <p class="error" role="alert">{problem}</p> : null}
      <p class="hint">The photo stays in your browser. It is sent nowhere, and it is gone when this window closes: only the outline is kept.</p>
      <h3>How to take the photo</h3>
      <ul>
        <li>Lay the piece flat, on a floor or a table of another colour.</li>
        <li>Lay a sheet of A4 or Letter paper flat on the piece, near its middle, or a bank card on a small piece. It gives the size. On a piece longer than about 1 m lay two sheets, far apart.</li>
        <li>Hold the camera straight above, as far away as the room allows, and zoom in until the piece fills the photo.</li>
      </ul>
      <p class="hint">A scan works too, and so does a photo of the piece on a machine's bed or a cutting mat whose size you know.</p>
    </div>
  );
}

// ---- The size of things ----

const ROUND_MM = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000];
const ROUND_IN = [0.1, 0.25, 0.5, 1, 2, 6, 12, 24, 48, 96].map((v) => v * 25.4);

/**
 * Lines a round length apart over the photo as seen from above: they show how large things are, and whether what is
 * square looks square. `at` leads from its pixels to the place on the screen, `scale` pixels there for each.
 */
export function Grid({ flat, unit, at, scale }: { flat: Flat; unit: Unit; at: (p: Point) => Point; scale: number }) {
  const step = gridStep(flat, unit, scale);
  const [[x0, y1], [x1, y0]] = [[0, 0], [flat.canvas.width, flat.canvas.height]].map((p) => through(flat.toMm, p as Point));
  const between = (from: number, to: number) => Array.from({ length: Math.floor(to / step) - Math.ceil(from / step) + 1 }, (_, i) => (Math.ceil(from / step) + i) * step);
  const line = (...ends: Point[]) => ends.map((p, i) => `${i ? 'L' : 'M'}${at(through(flat.fromMm, p)).map((v) => v.toFixed(1)).join(' ')}`).join('');
  return <path class="photo-grid" d={[...between(x0, x1).map((x) => line([x, y0], [x, y1])), ...between(y0, y1).map((y) => line([x0, y], [x1, y]))].join('')} />;
}
/** The distance between the lines of the grid, which are never closer than a finger is wide. */
export const gridStep = (flat: Flat, unit: Unit, scale: number) => {
  const steps = unit === 'in' ? ROUND_IN : ROUND_MM;
  return steps.find((step) => step * flat.perMm * scale >= 32) ?? steps[steps.length - 1];
};

/** The length to measure on the real piece, from A to B on the screen. */
export function Ends({ ends: [[ax, ay], [bx, by]] }: { ends: Point[] }) {
  const length = Math.hypot(bx - ax, by - ay) || 1;
  const [dx, dy] = [16 * (bx - ax) / length, 16 * (by - ay) / length];
  return <g class="photo-ends">
    {['under', undefined].map((name) => <path key={name} class={name} d={`M${ax} ${ay}L${bx} ${by}`} />)}
    {([[ax, ay, -1, 'A'], [bx, by, 1, 'B']] as const).map(([x, y, way, name]) => <g key={name}><circle cx={x} cy={y} r="4" /><text x={x + way * dx} y={y + way * dy}>{name}</text></g>)}
  </g>;
}

/** The photo as seen from above, small and beside the photo, while the corners are put. */
function FromAbove({ flat, work, unit }: { flat: Flat; work: Work; unit: Unit }) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => host.current!.replaceChildren(flat.canvas), [flat]);
  const { width, height } = flat.canvas;
  // As wide as the panel, or as high as the styles let it be.
  const scale = Math.min(300 / width, 240 / height);
  return (
    <figure class="photo-small">
      <div class="photo-flat" style={{ aspectRatio: `${width} / ${height}`, width: `${Math.round(width * scale)}px` }}>
        <div ref={host} />
        <svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="The photo as seen from straight above">
          <Grid {...{ flat, unit, scale }} at={(p) => p} />
          {groups(work).map((group, i) => <path key={i} class="photo-marked" d={`M${group.map((m) => flat.from(m.at).join(' ')).join('L')}Z`} />)}
        </svg>
      </div>
      <figcaption>From straight above, in squares of {withUnit(gridStep(flat, unit, scale), unit)}. {work.known === 'length' ? 'Compare a length that you know.' : 'What is square must look square here. If it does not, a corner is not in its place.'}</figcaption>
    </figure>
  );
}

/** The second step: what of known size is in the photo, and where. */
export function SizeStep({ work, change, unit, measured, asked, small, adding, onAdd }: { work: Work; change: Change; unit: Unit; measured: Measured; asked: Question | null;
  small: Flat | null; adding: boolean; onAdd: () => void }) {
  const { known, marks, bed } = work;
  const length = known === 'length';
  const paper = known === 'rectangle' ? 'rectangle' : known === 'card' ? 'card' : 'paper';
  const n = inGroup(work);
  const missing = adding || !marks.length ? n : (n - marks.length % n) % n;
  const measure = typeof measured === 'string' ? null : measured;
  const ask = missing ? null : asked;
  const wrong = { line: 'Three of the corners are on one line.', between: 'One corner is between the other three.', small: `The points are too close together to measure anything.` }[measured as string];
  const sheets = groups(work).length;
  const other = <button type="button" onClick={() => change({ exchanged: !work.exchanged, sure: true })}>The long side is the other one</button>;
  return <>
    <Title>True size</Title>
    <label class="photo-field">What in the photo has a size that you know?
      <select value={known} onChange={(e) => {
        const next = e.currentTarget.value as Known;
        // Corners stay when another paper is chosen for them.
        change({ known: next, exchanged: false, sure: false, ...(length || next === 'length' ? { marks: [] } : {}) });
      }}>
        <option value="a4">A4 paper, {sizeText(...SIZES.a4, unit)}</option>
        <option value="letter">Letter paper, {sizeText(...SIZES.letter, unit)}</option>
        <option value="card">Bank card, {sizeText(...SIZES.card, unit)}</option>
        <option value="rectangle">Another rectangle: a machine's bed, a mat…</option>
        <option value="length">Only the length between two points</option>
      </select></label>
    {known === 'rectangle' ? <>
      <div class="photo-field">Its sides
        <span>{[0, 1].map((i) => <LengthInput key={i} aria-label={i ? 'The other side of the rectangle' : 'One side of the rectangle'} limits={LIMITS.sheet} unit={unit} mm={work.sides[i] || undefined}
          onMm={(mm) => change({ sides: i ? [work.sides[0], mm] : [mm, work.sides[1]] }, `side ${i}`)} />)} {unit}</span></div>
      <label class="check"><input type="checkbox" checked={bed} onChange={(e) => change({ bed: e.currentTarget.checked })} /> The piece lies on it</label>
      {bed ? <p class="hint">The sheet is then the whole rectangle, and the piece keeps its place on it. On a machine, its front has to be at the bottom of the photo.</p> : null}
    </> : null}
    {length ? <>
      <label class="photo-field">The length <span><LengthInput limits={LIMITS.sheet} unit={unit} mm={work.length || undefined} onMm={(mm) => change({ length: mm }, 'length')} /> {unit}</span></label>
      <p class="hint">For a scan, or a photo from exactly straight above: a view from the side is not put right.</p>
    </> : null}
    {missing ? <>
      <p role="status"><strong>{missing < n ? `${missing} more ${length ? 'point' : missing > 1 ? 'corners' : 'corner'}.`
        : `${CLICK} ${length ? 'the two ends of the length' : `the four corners of the ${adding ? 'other ' : ''}${paper}`}, in any order.`}</strong></p>
      <p class="hint">{AIM}</p>
    </> : wrong ? <p class="error" role="alert">{wrong} Drag each point to its place.</p>
      : <p role="status">{measured === 'sizes' ? <strong>Type {length ? 'the length' : 'both sides'} above.</strong> : length ? 'The size is known. Drag a point to move it.'
        : marks.every((m) => m.kept) ? 'The corners are where you put them.'
          : marks.every((m) => m.kept || m.error === FITTED) ? `The ${marks.some((m) => m.kept) ? 'other ' : ''}corners are now exactly where the edges of the ${paper} meet. If one is not, zoom in and drag it there.`
            : `The edges of the ${paper} do not show clearly enough to put every corner exactly. Zoom in, and drag each one to its place.`}</p>}
    {ask === 'a4' || ask === 'letter' ? <Ask answers={([ask, known] as const).map((which) => <button key={which} type="button" onClick={() => change({ known: which, exchanged: false, sure: true })}>It is {NAMES[which]} paper</button>)}>
      These corners fit {NAMES[ask]} paper better than {NAMES[known]}. Which one is it?</Ask>
      : ask === 'way' ? <Ask answers={<><button type="button" onClick={() => change({ sure: true })}>It is right</button>{other}</>}>
        The {paper} could also lie the other way round in this photo. Is it right in the small picture below?</Ask>
        : ask === 'apart' ? <Ask>These {sheets} do not fit each other. Check the corners of each, and that all have the same size and lie flat.</Ask>
          : ask === 'strange' ? <Ask answers={sheets > 1 ? null : other}>
            {known === 'rectangle' ? `A rectangle of ${sizeText(...work.sides, unit)}` : `Such a ${paper === 'paper' ? 'sheet of paper' : paper}`} does not look like this in a photo. Check the corners{known === 'rectangle' ? ' and the sides' : ''}.</Ask> : null}
    {small && measure ? <FromAbove flat={small} work={work} unit={unit} /> : null}
    {measure && !missing && !length && !onBed(work) ? <p class="photo-more">
      <button type="button" class="link" onClick={onAdd}>Mark another {paper === 'paper' ? 'sheet of paper' : paper}</button>
      <span class="hint">On a piece longer than about 1 m a second one, far from the first, makes the size much more exact.</span></p> : null}
    {sheets > 1 || adding ? <button type="button" class="link" onClick={() => (adding ? onAdd() : change({ marks: marks.slice(0, n * (sheets - 1)) }))}>{adding ? 'Leave it at this' : 'Take the last one out'}</button> : null}
  </>;
}
const NAMES: Record<string, string> = { a4: 'A4', letter: 'Letter' };
/** How far a corner can be that was put where two edges meet, in pixels. */
export const FITTED = 1;

/** A piece goes over the border of its rectangle when it is more than this share of a side: less can be a corner that is a little off. */
const OVER = 0.01;

/** The third step: the edge of the piece and its bad spots. */
export function EdgeStep({ work, change, unit, tool, setTool, piece, measure, looking, nothing, atBorder }: { work: Work; change: Change; unit: Unit;
  tool: Tool; setTool: (tool: Tool) => void; piece: Piece | null; measure: Measure | null;
  looking: boolean; nothing: boolean; atBorder: boolean }) {
  const { outline, closed, spots, draft, found } = work;
  const drawing = tool === 'spots' ? draft : closed ? [] : outline;
  const unsure = found.faint.some(([a, b]) => outline.includes(a) && outline.includes(b));
  /** A click looks for the edge again, with what the clicks before it said. */
  const again = tool === 'find' && closed && found.piece.length > 0;
  return <>
    <Title>Edge</Title>
    <div class="units photo-tools" role="radiogroup" aria-label="What a click does">
      {([['find', 'Find the edge'], ['points', 'Points'], ['spots', 'Bad spots']] as const).map(([value, text]) => <label key={value}>
        <input type="radio" name="photo-tool" checked={tool === value} onChange={() => setTool(value)} />{text}</label>)}
    </div>
    <p role="status"><strong>{looking ? 'Looking for the edge…'
      : tool === 'spots' ? (draft.length ? 'Go on around it. The first point closes it.' : `${CLICK} around a hole, a scar or a burn, point by point.`)
        : tool === 'find' ? (again ? `${CLICK} what is missing, or what does not belong to the piece.` : `${CLICK} the piece${onBed(work) || work.known === 'length' ? '' : ', beside the paper'}.`)
          : closed ? 'Drag a point to move it.' : outline.length ? 'Go on around the piece. The first point closes the line.' : `${CLICK} around the piece, point by point.`}</strong></p>
    <p class="hint">{tool === 'find' && outline.length && outline !== found.outline ? 'The whole edge is then looked for, and the points that you put by hand are gone. Undo brings them back.'
      : tool === 'find' && !again ? 'The edge is looked for by colour. Correct it afterwards.' : tool === 'points' && closed
      ? `${CLICK} the line to add a point. To take one out, ${CLICK.toLowerCase()} it, and then “Take this point out”.` : tool === 'spots' ? 'Parts keep off it.' : AIM}</p>
    {drawing.length > 2 ? <button type="button" onClick={() => change(tool === 'spots' ? { spots: [...spots, draft], draft: [] } : { closed: true })}>Close the line</button> : null}
    {nothing ? <p class="error" role="alert">No edge was found there. {CLICK} another place in the piece, or choose Points and go around it yourself.</p> : null}
    {piece?.crossed.length ? <p class="error" role="alert">The line crosses or touches itself where the red {piece.crossed.length > 1 ? 'rings are' : 'ring is'}. Drag a point there until it does not.</p> : null}
    {closed && !piece ? <p class="error" role="alert">The outline goes on to where the photo shows no size. Check the corners of the paper, or keep nearer to it.</p> : null}
    {piece && !piece.crossed.length && piece.over > OVER ? <Ask answers={<button type="button" onClick={() => change({ bed: false })}>The rectangle lies on the piece</button>}>
      {piece.sheet.outline_mm.length ? 'The piece goes over the border of the rectangle. Only what lies on the rectangle is used.' : 'Nothing of the piece lies on the rectangle, so there is no sheet. Check its corners.'}</Ask> : null}
    {closed && unsure ? <Ask>Where the line is dashed, the piece looks like what it lies on. Check the line there.</Ask> : null}
    {closed && atBorder ? <Ask>The outline runs along the border of the photo. If the piece goes on there, take the photo from farther away.</Ask> : null}
    {spots.length ? <ul class="photo-spots">{spots.map((spot, i) => <li key={i}>Bad spot {i + 1}{measure ? `, ${spotSize(measure, spot, unit)}` : ''}
      <button type="button" class="icon" aria-label={`Take out bad spot ${i + 1}`} onClick={() => change({ spots: spots.filter((s) => s !== spot) })}>×</button></li>)}</ul> : null}
    {outline.length ? <button type="button" class="link" onClick={() => change(NO_EDGE)}>Take everything out and begin again</button> : null}
  </>;
}
function spotSize(measure: Measure, spot: readonly Point[], unit: Unit) {
  const flat = spot.map((p) => through(measure.toMm, p));
  const [x0, y0, x1, y1] = bounds(flat);
  return about(x1 - x0, y1 - y0, unit);
}

// ---- The last step ----

/** Rounded up to what is worth saying: half a millimetre, or a fiftieth of an inch. */
export const roundedUp = (mm: number, unit: Unit) => {
  const step = unit === 'in' ? 0.508 : mm < 10 ? 0.5 : 1;
  return Math.round(Math.ceil(mm / step - 1e-9) * step * 1e6) / 1e6;
};

/** The last step: is it as large as the real piece, how far off can it be, and how does it get under the cutter. */
export function CheckStep({ work, change, unit, piece, off, byPoints, keepOff, setKeepOff, edge, sheets }: { work: Work; change: Change; unit: Unit; piece: Piece;
  off: number; byPoints: boolean; keepOff: boolean; setKeepOff: (keep: boolean) => void; edge: number; sheets: number }) {
  const { sheet: { width_mm, height_mm, outline_mm, defects_mm }, ends, length, lying } = piece;
  const real = measuredLength(work);
  const bed = onBed(work);
  const [x0, y0, x1, y1] = bounds(outline_mm.flatMap(({ outer }) => outer));
  const by = real ? real.mm / length - 1 : 0;
  const far = roundedUp(off, unit);
  return <>
    <Title>Check</Title>
    <p><strong class="photo-size">{about(x1 - x0, y1 - y0, unit)}</strong>{piece.over > OVER ? ' of it' : ''}{defects_mm.length ? `, ${count(defects_mm.length, 'bad spot')}` : ''}{bed ? `, on a sheet of ${sizeText(width_mm, height_mm, unit)}` : ''}</p>
    <label class="photo-field">From A to B it is {withUnit(length, unit, 0)}. Measure that on the real piece, and type it here if it differs:
      <span><LengthInput limits={LIMITS.sheet} unit={unit} mm={real?.mm} placeholder={lengthText(length, unit, 0)} onMm={(mm) => change({ real: mm > 0 ? { ends, mm } : null }, 'real')} /> {unit}</span></label>
    {Math.abs(by) > 0.05 ? <Ask>That is {Math.abs(by * 100).toFixed(0)} % {by > 0 ? 'more' : 'less'} than the photo says. Check the number, and at True size what was chosen and where its corners are.</Ask>
      : by ? <p role="status">The whole outline is now {Math.abs(by * 100).toFixed(1)} % {by > 0 ? 'larger' : 'smaller'} than in the photo.</p> : null}
    <p>Even where the line looks right, the outline can be <strong>up to about {withUnit(far, unit)}</strong> off at its worst place. That holds for a piece that lies flat{work.known === 'length' ? ', scanned or seen from exactly straight above' : ''}.</p>
    {far > 0.02 * length ? <Ask>That is much. {byPoints ? 'At Edge, zoom in and put every point exactly on the edge.'
      : `At True size, zoom in and put the ${work.known === 'length' ? 'points' : 'corners'} exactly${bed || work.known === 'length' ? '' : `, or take the photo again with ${groups(work).length > 1 ? 'the' : 'two'} sheets of paper${groups(work).length > 1 ? ' farther' : ', far'} apart`}.`}</Ask> : null}
    {edge >= far ? <p class="hint">Edge spacing is {withUnit(edge, unit)}, so parts keep far enough from the edge.</p>
      : <label class="check"><input type="checkbox" checked={keepOff} onChange={(e) => setKeepOff(e.currentTarget.checked)} />
        <span>Keep parts {withUnit(far, unit)} from the edge{defects_mm.length ? ' and from bad spots' : ''}{sheets > 1 ? ', on every sheet' : ''}</span></label>}
    {bed ? null : <fieldset class="photo-lying"><legend>On the sheet it lies</legend>
      {([['side', 'with its longest side straight'], ['paper', work.known === 'length' ? 'as in the photo' : 'the way the paper lies']] as const).map(([value, text]) => <label key={value} class="check">
        <input type="radio" name="photo-lying" checked={lying === value} onChange={() => change({ lying: value })} />{text}</label>)}</fieldset>}
    <h4>So that the cuts land where the screen shows them</h4>
    <p>{bed ? 'Leave the piece where it lies: the sheet is the whole rectangle. Its bottom left corner is the zero point of the DXF file, and the page of the SVG file is as large as the rectangle.'
      : 'The cut files hold this outline too, on a layer called SHEET. In your cutting program, move everything together until that outline lies on the piece.'}</p>
    <p class="hint">Set the layer SHEET not to be cut. LightBurn never cuts it if “Allow Importing to Tool Layers”, in Settings, Import / Export, is on before you open the file.</p>
    <p class="hint">Before you cut, move the laser or the tool, switched off, to two places of the outline that are far apart. Both must be on the edge.</p>
  </>;
}
