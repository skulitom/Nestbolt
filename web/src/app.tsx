import { partGeometry } from './types';
import type { ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { fitting, keptLayout, keysOn, nextRotation, placementKey, problems, renamed, reoriented, usedSheets, violating, withTransform } from './edit';
import { forFiles, hasFreeCurves, takesOffcutLine } from './curves';
import { sameSheets } from './same-sheets';
import { changeText, enginePricing, oneBox, onlyPrice, pricesWithout, sheetPrice, sheetSizes, sizeKey, sizePrice } from './pricing';
import { exportFilename, exportOffcut, exportSheet, extractOffcuts, importFiles, importSheet, inspectFiles, mirroredId, mirrorPart, quoteLayout, readDrawingFile, validate, Portfolio } from './engine';
import { SheetCanvas } from './canvas';
import { ILLUSTRATOR_MM, PIXEL_MM, guessedSize, isUnitMessage, sizeQuestions, unitChosen, withSvgOrDxfUnit } from './drawing-size';
import { AROUND_HOLES, describe, engravedLines, isCovered, isEngravedLines, unengraved, isLeftLayer, inApp, isOtherHoles, isPartsInside, isSplitParts, leftLayers, missingFrom, otherHoles, outlinesTaken, partsInside, splitParts } from './engraving';
import { PALETTE, PartThumb, SheetPreview, sheetUsage, stockOf } from './preview';
import type { SheetEdit } from './preview';
import { answerTo, asksAbout, inPlace, isHoleNow, isRoutine, isVersion, partsInHoles, withOpened, type Drawing, type Question } from './questions';
import { createSheetViews, partScale, revealCopy } from './sheet-view';
import { SkeletonNote, SkeletonSettings } from './skeleton';
import { askedCuts, isKerf, isSkeletonCuts } from './skeleton-cuts';
import { language, NAME } from './language';
import { betterResult, missingCopies, replacesShown, withoutRoom } from './scoring';
import { boardStems, fileStem, isNested, UNTITLED } from './export-names';
import { faultIn, reportFault } from './fault';
import { fillCountBlocker, fillCountLine, fillQuantity, searchNote } from './fill-count';
import { fitsNoSheet, quarterTurn, turnedSheets, partSize } from './fit';
import { gapForAll, hasOpenLines, isLeftOut, leftOutPart, leftOutParts, leftOutText, plainReason, shortMessages } from './import-failures';
import { letterOf } from './keys';
import type { ImportFailure } from './import-failures';
import { allAsChosen, amended, applied, asChosen, carriedOver, engraveAlike, hasUnit, outsideNote, withoutCuts, withoutUnit } from './import-choices';
import { LengthInput } from './length-input';
import { keepOnWheel, NumberInput } from './number-input';
import { copiesByPart, MAX_COPIES, quantityIssue, quantityProblem } from './quantities';
import { ORDER_LIMIT, pastedOrder } from './order-csv';
import { designsFor, onBoards, projectBoards, quantitiesFor, reviewOrder, withOrder } from './order';
import type { OrderReview } from './order';
import { ImportOrder, OrderCheck, OrderDifferences } from './order-dialog';
import { countsCsv, cuttingCsv, cuttingFiles, cuttingList } from './cutting-list';
import { CuttingDialog, DrawingWarnings } from './cutting-dialog';
import { CheckDialog } from './check-dialog';
import { DownloadDialog, type ZipDownload } from './zip-progress';
import { drawingChecks } from './drawing-checks';
import { DrawingPicker } from './drawing-picker';
import { drawingName, layerOf } from './part-source';
import { PartTools } from './part-tools';
import { PartFinder, placedCopies } from './part-finder';
import type { ListView } from './cutting-dialog';
import type { CheckReport, OrderLine } from './types';
import { addSameOutside, alsoText, awaited, changedParts, changedSaid, changesText, cutAcrossLayers, cutLayers, earlierIds, fingerprint, freedText, goneSaid, heldOn, joinBoards, namedSizes, outdated, ownIds, partsFor, restocked, secondRows, splitBoards, stillChanged, stillDrawn, stillGone, stockId, strayText, withNewer, withoutAwaited, withSecondRows } from './boards';
import type { Said } from './boards';
import { deleteProject, listProjects, loadProject, loadSheetPresets, loadShopPricing, loadUnit, saveProject, saveSheetPresets, saveShopPricing, saveUnit } from './storage';
import { parseBedSize, pastedDrawings, samePaste, webToolHost } from './webtool';
import { canFinishOnPreview, defaultWorkers, workersFor } from './worker-policy';
import { TranslationNote } from './translation-note';
import type { Failed, Board, Example, ImportSelection, Layout, Library, LibraryPart, Metrics, Mode, NestRequest, NestResult, OffcutLine, OffcutLineOptions, OffcutMode, Placement, Project, QuoteResult, RequestPart, RequestSheet, Rotations, SheetOutline, SheetPreset, ShopPricing, SkeletonCuts, SkeletonCutsOptions, Transform } from './types';
import { areaText, cutLengthText, lengthText, nudgeStep, toMm, unitFromAddress, withUnit } from './units';
import type { LengthLimits, Unit } from './units';
import { checkedProject, readProjectZip, withCheck } from './project';

/** The names of files that can be imported. */
const DRAWING = /\.(svg|dxf|lbrn2?)$/i;
const firstLine = (unit: Unit): OffcutLineOptions => ({ shape: 'straight', gap_mm: unit === 'in' ? 5.08 : 5 });
const CUT_UP = 'With skeleton cuts, only what an offcut line cuts off counts as left over.';
/** What it costs to leave out drawings that Nest waits for. */
function leaveOutText(waits: ReturnType<typeof awaited>[]) {
  const files = [...new Set(waits.flatMap((w) => w.files))], copies = waits.reduce((n, w) => n + w.copies, 0);
  return `${copies} ${copies === 1 ? 'copy' : 'copies'} from ${files.join(', ')} ${copies === 1 ? 'is' : 'are'} locked or already cut. Leaving ${files.length > 1 ? 'them' : 'it'} out gives up ${copies === 1 ? 'that place' : 'those places'}.`;
}
const copyCount = (parts: RequestPart[]) => parts.reduce((sum, p) => sum + p.quantity, 0);

const ROTATIONS: { label: string; value: Rotations }[] = [
  { label: '0/90/180/270°', value: { kind: 'list', degrees: [0, 90, 180, 270] } },
  { label: '0/180° (grain)', value: { kind: 'list', degrees: [0, 180] } },
  { label: '90/270° (grain)', value: { kind: 'list', degrees: [90, 270] } },
  { label: 'Fixed 0°', value: { kind: 'list', degrees: [0] } },
  { label: 'Every 15°', value: { kind: 'step', degrees: 15 } },
  { label: 'Free', value: { kind: 'free' } },
];
const isGrain = (r: Rotations) => /grain/.test(rotationLabel(r));
const rotationLabel = (r: Rotations) =>
  ROTATIONS.find((o) => JSON.stringify(o.value) === JSON.stringify(r))?.label ?? 'Custom';

/** `name` starts the label in inches; presets saved in the browser have none. */
const SAME_SIZE = 'same';
const PRESETS: (SheetPreset & { name?: string })[] = [
  { label: 'Diode laser 300×200', name: 'Diode laser', w: 300, h: 200, margin: 5 },
  { label: 'Glowforge / 12×12 in (304.8×304.8)', name: 'Glowforge', w: 304.8, h: 304.8, margin: 5 },
  { label: 'CO2 bed 600×400', name: 'CO2 bed', w: 600, h: 400, margin: 5 },
  { label: 'Plywood 1220×2440', name: 'Plywood', w: 1220, h: 2440, margin: 5 },
  { label: 'Sheet metal 1250×2500', name: 'Sheet metal', w: 1250, h: 2500, margin: 5 },
  { label: 'Sheet metal 1500×3000', name: 'Sheet metal', w: 1500, h: 3000, margin: 5 },
  { label: 'Fabric roll 1500 × 10 m', name: 'Fabric roll', w: 1500, h: 10000, margin: 5 },
];

/** A preset's label in the shown unit. Its stored label, in millimetres, stays its name in the list and the browser. */
function presetText(preset: SheetPreset & { name?: string }, unit: Unit) {
  if (unit === 'mm') return preset.label;
  const size = `${lengthText(preset.w, unit)}×${lengthText(preset.h, unit)} in`;
  return preset.name ? `${preset.name} ${size}` : `Saved ${size} (m${lengthText(preset.margin, unit)})`;
}

/** Each length box's limits. The inch steps are round numbers near the millimetre ones. */
const LIMITS = {
  sheet: { mm: { min: 1 }, in: { min: 0.04, step: 0.01 } },
  margin: { mm: { min: 0 }, in: { min: 0, step: 0.01 } },
  spacing: { mm: { min: 0, step: 0.1 }, in: { min: 0, step: 0.005 } },
  kerf: { mm: { min: 0.05, step: 0.05 }, in: { min: 0.002, step: 0.001 } },
  leadKerf: { mm: { min: 0.001, max: 1000, step: 0.05 }, in: { min: 0.0001, max: 39.37, step: 0.001 } },
  leadLength: { mm: { min: 0.5, max: 50, step: 0.1 }, in: { min: 0.02, max: 1.968, step: 0.005 } },
  offcutGap: { mm: { min: 0.1, max: 1000, step: 1 }, in: { min: 0.004, max: 39.37, step: 0.05 } },
  gap: { mm: { min: 0, max: 1, step: 0.005 }, in: { min: 0, max: 0.0393, step: 0.0002 } },
  speed: { mm: { min: 1, step: 100 }, in: { min: 0.04, step: 5 } },
} satisfies Record<string, LengthLimits>;

const blankSheet = (w = 600, h = 400, m = 5): RequestSheet => ({
  width_mm: w, height_mm: h, count: null, margins_mm: { left: m, right: m, bottom: m, top: m }, defects_mm: [] });

const emptyRequest = (sheet = blankSheet()): NestRequest => ({ parts: [], sheets: [sheet], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' });

/** A board that is not on screen, with what a saved project does not keep. */
type OtherBoard = Board & { inventory?: NonNullable<Library['imports']> };
const NONE: Failed = { parts: [], asked: [] };

function saveFile(name: string, data: string | Uint8Array | Blob, type: string) {
  const url = URL.createObjectURL(data instanceof Blob ? data : new Blob([data as BlobPart], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/**
 * What can be engraved: layers, but not the ones Nestbolt writes cuts and sheets on, colours where a
 * drawing has several, and all text, all open lines and all outlines around holes if there are some.
 */
const engravable = (report: NonNullable<Library['imports']>[number]['report'], now: string[] = [], imported: string[] = []) => {
  const chosen = [...now, ...imported];
  const layers = (report.layers ?? [])
    .filter((l) => l.entities > 0 && !['CUT', 'COMMON', 'LEADIN', 'SKELETON', 'SHEET'].includes(l.name.toUpperCase())).map((l) => l.name);
  const colors = (report.colors ?? []).filter((c) => /^(#[0-9a-f]{6}|aci:\d+)$/.test(c.name)).map((c) => c.name);
  const text = chosen.includes('text') || (report.entries ?? []).some((e) => e.kind === 'svg_text'
    || (e.kind === 'skipped' && e.reason === 'not_cut_geometry' && ['text', 'TEXT', 'MTEXT'].includes(e.source.entity)));
  const open = (report.entries ?? []).some((e) => e.kind === 'open_artwork') || chosen.includes('open');
  return [
    ...layers.map((name) => ({ name, kind: 'layer' as const })),
    ...(colors.length > 1 ? colors.map((name) => ({ name, kind: 'colour' as const })) : []),
    ...(text && !layers.includes('text') ? [{ name: 'text', kind: 'text' as const }] : []),
    ...(open && !layers.includes('open') ? [{ name: 'open', kind: 'open' as const }] : []),
    ...(report.outlines_around_parts || chosen.includes(AROUND_HOLES) ? [{ name: AROUND_HOLES, kind: 'around' as const }] : []),
  ];
};
/** The words to show for an error that was caught. A fault of the app itself is reported as well. */
const messageOf = (e: unknown) => {
  reportFault(faultIn(e));
  return e instanceof Error ? e.message : String(e);
};
const fileType = (name: string) => /\.(dxf|svg|lbrn2?)$/i.exec(name)?.[1].toLowerCase() ?? 'other';
const num = (e: Event) => Number((e.target as HTMLInputElement).value);
const cores = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));
const host = webToolHost(navigator.userAgent);

type ImportStep = { stage: string; done: number; total: number };

// Update only this label as the worker finishes files. Rendering the whole
// existing parts table once per drawing would slow down large imports.
function BatchStatus({ step }: { step: { current: ImportStep | null } }) {
  const [shown, show] = useState(() => step.current && { ...step.current });
  useEffect(() => {
    const timer = setInterval(() => {
      const next = step.current;
      if (next) show(previous => previous?.stage === next.stage && previous.done === next.done ? previous : { ...next });
    }, 200);
    return () => clearInterval(timer);
  }, [step]);
  if (!shown) return null;
  return <div class="batch-status">
    <p class="hint">{shown.stage} · {shown.done} of {shown.total} files</p>
    <progress aria-label={shown.stage} value={shown.done} max={shown.total} />
  </div>;
}

// Keep time locally so ticking the bar or the wait message doesn't redraw
// every row of a large order. Both read the same start, including worker setup.
function SearchClock({ started, seconds, leads }: { started: number; seconds?: number; leads?: boolean }) {
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    const tick = setInterval(() => setElapsed((performance.now() - started) / 1000), 250);
    return () => clearInterval(tick);
  }, [started]);
  // In <>: the Chinese is looked up where an element is made, not in a string that a component returns.
  if (leads) return <>{`Checking the leads… ${elapsed.toFixed(0)} s`}</>;
  if (seconds !== undefined) return <progress max={seconds} value={elapsed} aria-label="Search progress" />;
  return <>{elapsed < 1 ? 'Starting the search…' : `Finding a first layout… ${elapsed.toFixed(0)} s`}</>;
}

/** Until the first layout arrives: the sheet's own shape, shimmering, and what is happening. */
function Pending(props: { sheet: RequestSheet; label: ComponentChildren; batch?: { current: ImportStep | null } }) {
  const { width_mm: w, height_mm: h } = props.sheet;
  return (
    <div class="pending" role="status">
      {props.batch ? <BatchStatus step={props.batch} /> : <p class="hint">{props.label}</p>}
      <div class="frame">
        <div class="skeleton sheet-skeleton" aria-hidden="true"
          style={{ aspectRatio: `${w} / ${h}`, width: `min(100%, calc(var(--fit-h) * ${w / h}))` }} />
      </div>
    </div>
  );
}

export type Step = 'drawing_opened' | 'drawing_unreadable' | 'example_opened' | 'nest_finished' | 'file_downloaded';

/** `onStep` hears that a step happened, never what was in it: of a drawing that did not open, its file type. Only the hosted app passes one (docs/PRIVACY.md). */
export function App({ offlineUrl, onStep }: { offlineUrl?: string; onStep?: (step: Step, fileType?: string) => void }) {
  const download = (...file: Parameters<typeof saveFile>) => { saveFile(...file); onStep?.('file_downloaded'); };
  const [name, setName] = useState(UNTITLED);
  const [library, setLibrary] = useState<Library | null>(null);
  const [request, setRequest] = useState<NestRequest>(() => {
    const bed = parseBedSize(location.search);
    return emptyRequest(blankSheet(bed?.width_mm, bed?.height_mm));
  });
  const [result, setResult] = useState<NestResult | null>(null);
  // The address's units (LightBurn's {units}) win at load; otherwise the switch's last choice, then millimetres.
  const [unit, setUnit] = useState<Unit>(() => unitFromAddress(location.search) ?? loadUnit() ?? 'mm');
  const chooseUnit = (next: Unit) => { setUnit(next); saveUnit(next); };
  const [seconds, setSeconds] = useState(30);
  const [searchClock, setSearchClock] = useState({ started: 0, seconds: 30 });
  /** Since when the search is over and the leads of its layout are checked. */
  const [leadsSince, setLeadsSince] = useState<number | null>(null);
  const [chosenWorkers, setWorkers] = useState<number>();
  const [seed, setSeed] = useState(0);
  const [repeatable, setRepeatable] = useState(false);
  const [waitLimit, setWaitLimit] = useState<number>();
  const [busy, showBusy] = useState<string | null>(null);
  // A paste can arrive in the same event turn as a file hand-over, before the busy UI renders.
  const busyNow = useRef(false);
  const importStep = useRef<ImportStep | null>(null);
  function trackFiles(stage: string, total: number) {
    const step = { stage, total, done: 0 };
    importStep.current = total > 1 ? step : null;
    return () => { step.done++; };
  }
  // Nests still running: an import dropped in during a nest clears busyNow when it ends, and can let a second
  // nest start before the first one's finally.
  const nestingNow = useRef(0);
  function setBusy(activity: string | null) {
    if (activity !== 'Importing…') importStep.current = null;
    busyNow.current = activity !== null;
    showBusy(activity);
  }
  const [error, setError] = useState<string | null>(null);
  /** Files that came while the app was at work. They are named apart from what that work says of itself, which neither hides
   * them nor is hidden by them, until they are added, the message is closed or another job is open. The newest come first. */
  const [passedOver, setPassedOver] = useState<File[]>([]);
  /** The files being read. Dropped once more meanwhile, they are not passed over. */
  const opening = useRef<File[]>([]);
  const [dropping, setDropping] = useState(false);
  const [lightburnOutline, setLightburnOutline] = useState(true);
  const [closeGaps, setCloseGaps] = useState(false);
  const [gapLimit, setGapLimit] = useState(0.05);
  /** Keep unreadable files in sight across batches until repaired or dismissed. */
  const [failures, setFailures] = useState<ImportFailure[]>([]);
  const unopened = useMemo(() => failures.map(f => f.file), [failures]);
  /** The drawings of each import, for as long as they are open. “Layers and colours” are those of the last one. */
  const [batches, setBatches] = useState<Drawing[][]>([]);
  const lastFiles = batches.at(-1) ?? [];
  const sources = useMemo(() => new Map(batches.flat().map((f) => [f.name, f])), [batches]);
  /** Questions that were answered with what the app had done already. */
  const [answered, setAnswered] = useState<string[]>([]);
  const withGaps = useMemo(() => failures.filter((f) => sources.has(f.file) && gapForAll([f])), [failures, sources]);
  const repairGap = gapForAll(withGaps);
  const [importChoices, setImportChoices] = useState<Record<string, ImportSelection>>({});
  const [sheetMarks, setSheetMarks] = useState(false);
  const [dxfArcs, setDxfArcs] = useState(false);
  const [dxfInches, setDxfInches] = useState(false);
  const [offcutLine, setOffcutLine] = useState<OffcutLineOptions>();
  const [skeletonCuts, setSkeletonCuts] = useState<SkeletonCutsOptions>();
  /** Skeleton cuts switched the offcut line on, so it goes with them again, unless somebody has set it since. */
  const lineWithCuts = useRef(false);
  const chooseLine = (next: OffcutLineOptions | undefined, withCuts = false) => { setOffcutLine(next); lineWithCuts.current = withCuts; };
  /** The typed width of the cut while they are off: it is the machine's, and the usual one could cut into the parts. */
  const typedKerf = useRef<number>();
  const [opened, setOpened] = useState(0);
  /** A job with parts for several boards shows one of them; the others wait here, with what is only in this tab. */
  const [board, setBoard] = useState<{ label: string; at: number } | null>(null);
  const [boards, setBoards] = useState<OtherBoard[]>([]);
  const [order, setOrder] = useState<OrderLine[]>();
  const [checkJob, setCheckJob] = useState<Project>();
  const [zipDownload, setZipDownload] = useState<ZipDownload>();
  const [pendingOrder, setPendingOrder] = useState<File | null>(null);
  const [orderView, setOrderView] = useState<'import' | 'check' | File | null>(null);
  const [partialFor, setPartialFor] = useState<OrderReview | null>(null);
  const [listView, setListView] = useState<ListView | null>(null);
  // The ZIP has the sheets of the other boards too.
  const curved = useMemo(() => [{ library, request }, ...boards.filter(isNested)]
    .some((b) => !!b.library && !b.library.lightburn && hasFreeCurves(b.library, b.request)), [library, request, boards]);
  const [importInventory, setImportInventory] = useState<NonNullable<Library['imports']>>([]);
  // A message with lengths is a function of the unit, so the switch changes it too.
  const [sheetMessages, setSheetMessages] = useState<(string | ((unit: Unit) => string))[]>([]);
  const [bestMaterial, setBestMaterial] = useState<number | null>(null);
  const [projects, setProjects] = useState<{ name: string; savedAt: string }[]>([]);
  const [examples, setExamples] = useState<Example[]>([]);
  const [customPresets, setCustomPresets] = useState<SheetPreset[]>(() => loadSheetPresets());
  const [pricing, setPricing] = useState<ShopPricing>(() => loadShopPricing());
  /** The quote on screen is for earlier figures; the new one is on its way. */
  const [quoting, setQuoting] = useState(false);
  const [quote, setQuote] = useState<QuoteResult | null>(null);
  const [live, setLive] = useState<{ layout: Layout; material: number; missing: number } | null>(null);
  const portfolio = useRef<Portfolio | null>(null);
  const sheetBox = useRef<HTMLElement>(null);
  /** Stop was pressed with a usable layout on screen: keep that layout. */
  const keepShown = useRef(false);
  const errorBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (error) errorBox.current?.scrollIntoView({ block: 'nearest' }); }, [error]);
  const passedBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (passedOver.length) passedBox.current?.scrollIntoView({ block: 'nearest' }); }, [passedOver[0]]);
  const failureBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failures.length) failureBox.current?.scrollIntoView({ block: 'nearest' }); }, [failures]);
  const zipInput = useRef<HTMLInputElement>(null);
  // Editing a nested layout. Locked parts stay where they are through the next
  // Nest; `kept` holds them while a changed request has no result yet.
  const [locked, setLocked] = useState<ReadonlySet<string>>(new Set());
  const [kept, setKept] = useState<Layout | null>(null);
  const [failed, setFailed] = useState<Failed>(NONE);
  /** What imports said of parts that are gone, changed or freed: for each board, by its text among the import messages. Two
   * boards can have one drawing, and say the same of parts with other quantities and settings. */
  const said = useRef(new Map<string, Map<string, Said>>());
  const saidHere = () => {
    const at = board?.label ?? '';
    if (!said.current.has(at)) said.current.set(at, new Map());
    return said.current.get(at)!;
  };
  /** Sheets marked as already cut. Their parts are always locked, and Nest adds nothing to them. */
  const [cut, setCut] = useState<ReadonlySet<string>>(new Set());
  /** The order when its first sheet was marked as cut: the quote says what changed since. */
  const [before, setBefore] = useState<Project['before']>();
  const priceChange = quote && changeText(quote.quote);
  const unpriced = quote?.quote.costs?.unpriced_sheets ?? [];
  const unpricedCount = unpriced.reduce((n, s) => n + s.sheets, 0);
  const same = useMemo(() => result ? sameSheets(result.layout, cut) : new Map<string, string[]>(), [result, cut]);
  const uncutSheets = (result?.layout.sheets.length ?? 0) - cut.size;
  const cutFiles = uncutSheets - [...same.values()].reduce((n, ids) => n + ids.length, 0);
  const [selected, setSelected] = useState<string | null>(null);
  const views = useMemo(createSheetViews, []);
  const sheets = useRef<HTMLDivElement>(null);
  /** The tools above the sheets, and where the sheets were when the layout was last edited: they stay there. */
  const tools = useRef<HTMLDivElement>(null);
  const editedAt = useRef<number | null>(null);
  const resultBox = useRef<HTMLElement>(null);
  /** For another layout, or when someone opens or closes something above the sheets. */
  function releaseSheets() {
    editedAt.current = null;
    tools.current?.style.removeProperty('margin-top');
    for (const held of ['--held-height', '--held-scroll', '--held-sheets', '--held-report']) resultBox.current?.style.removeProperty(held);
  }
  useEffect(() => {
    // Nothing is where it was in a window of another size: a report that a low window had squeezed away would stay hidden in
    // a taller one. On a small screen, where the page scrolls, the height changes with the address bar too.
    let width = innerWidth, height = innerHeight;
    const resized = () => {
      if (innerWidth !== width || (innerHeight !== height && matchMedia('(min-width: 861px)').matches)) releaseSheets();
      width = innerWidth; height = innerHeight;
    };
    addEventListener('resize', resized);
    return () => removeEventListener('resize', resized);
  }, []);
  /** The price details stay open over an edit, but not over another layout: they would push it out of view. */
  const [priceOpen, setPriceOpen] = useState(false);
  const problemsBox = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    // The list of problems lies over the tools: Escape or a press beside it closes it.
    const close = (e: Event) => {
      const box = problemsBox.current;
      if (box?.open && (e instanceof KeyboardEvent ? e.key === 'Escape' : !box.contains(e.target as Node))) box.open = false;
    };
    for (const kind of ['pointerdown', 'keydown']) document.addEventListener(kind, close, true);
    return () => { for (const kind of ['pointerdown', 'keydown']) document.removeEventListener(kind, close, true); };
  }, []);
  const [undo, setUndo] = useState<Layout[]>([]);
  const [checking, setChecking] = useState(false);
  const [draft, setDraft] = useState<{ key: string; ok: boolean } | null>(null);
  const [editNote, setEditNote] = useState<string | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  /** Undo can return to the very same layout object while an earlier check is in flight. */
  const checkNumber = useRef(0);
  /** Live checks of a dragged part run one at a time, always on its latest position. */
  const drafting = useRef<{ busy: boolean; next: { key: string; transform: Transform } | null; round: number }>({ busy: false, next: null, round: 0 });

  useEffect(() => { listProjects().then(setProjects).catch(() => setProjects([])); }, []);
  useEffect(() => {
    fetch('./examples/examples.json').then((r) => r.json()).then(setExamples).catch(() => setExamples([]));
  }, []);
  /** The offcut line while its distance is one that the engine takes. */
  const line = useMemo(() => (offcutLine && offcutLine.gap_mm >= 0.1 && offcutLine.gap_mm <= 1000 && takesOffcutLine(library, request) ? offcutLine : undefined),
    [offcutLine, library, request.lead_in]);
  /** The skeleton cuts while the engine takes their settings, with the typed width of the cut also where the job names its own. */
  const cuts = useMemo(() => {
    const asked = takesOffcutLine(library, request) ? askedCuts(request, skeletonCuts) : undefined;
    return asked && isSkeletonCuts(skeletonCuts) ? skeletonCuts : asked;
  }, [skeletonCuts, library, request.lead_in, request.common_line]);
  const withLine = (r: NestRequest) => forFiles(library, r, { offcutLine: line, skeletonCuts: cuts });
  const [offcutLines, setOffcutLines] = useState<OffcutLine[] | null>(null);
  /** The engine's last answer about these lines, and its layout: an edited one has the next answer once it is checked. */
  const [asCut, setAsCut] = useState<{ layout: Layout; plan?: SkeletonCuts; metrics?: Metrics | null } | null>(null);
  const plan = cuts && asCut?.plan;
  const isPlanned = !checking && !!result?.validation.valid && asCut?.layout === result.layout;
  /** Whether nothing is left of a sheet but what an offcut line cuts off. Until the engine has said so, it is taken to be. */
  const isCutUp = (sheet: string) => !!cuts && (plan?.sheets.find((s) => s.sheet_id === sheet)?.count ?? 1) > 0;
  useEffect(() => {
    if (!(line || cuts) || !result) setAsCut(null);
    if (!(line || cuts) || !library || !result?.validation.valid || checking) { setOffcutLines(null); return; }
    let cancelled = false;
    // The last distance typed, not each one on the way to it.
    const wait = setTimeout(() => {
      validate(library, withLine(request), result.layout).then((r) => {
        if (cancelled) return;
        setOffcutLines(r.offcut_lines ?? null);
        setAsCut({ layout: result.layout, plan: r.skeleton_cuts, metrics: r.metrics_as_cut });
      }).catch((e) => { if (!cancelled) { setOffcutLines(null); setAsCut(null); setError(messageOf(e)); } });
    }, 150);
    return () => { cancelled = true; clearTimeout(wait); };
  }, [line, cuts, library, request, result, checking]);
  useEffect(() => {
    if (!result?.validation.valid || !library || checking) { setQuote(null); return; }
    let cancelled = false;
    setQuoting(true);
    const prices = enginePricing(pricing, request);
    const alone = () => quoteLayout(library, withLine(request), result.layout, prices);
    // A design deleted since the first sheet was cut can't be priced any more: then without the comparison.
    (before && before.layout !== result.layout
      ? quoteLayout(library, withLine(request), result.layout, prices, { ...before, request: withLine(before.request), pricing: enginePricing(pricing, before.request, request) }).catch(alone)
      : alone())
      .then((q) => { if (!cancelled) { setQuote(q); setQuoting(false); } })
      .catch(() => { if (!cancelled) { setQuote(null); setQuoting(false); } });
    return () => { cancelled = true; };
  }, [library, request, result, pricing, checking, before, line, cuts]);

  const updatePricing = (patch: Partial<ShopPricing>) => {
    setPricing((current) => {
      const next = { ...current, ...patch };
      saveShopPricing(next);
      return next;
    });
  };

  /** A price box's number: empty, negative or not a number stores nothing. */
  const optNum = (text: string): number | undefined => {
    const raw = text.trim();
    if (!raw) return undefined;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 ? v : undefined;
  };

  const saveSheetAsPreset = (sheet: RequestSheet) => {
    const margin = sheet.margins_mm.left;
    const label = `Saved ${sheet.width_mm}×${sheet.height_mm} (m${margin})`;
    const next = [...customPresets.filter((p) => p.label !== label), { label, w: sheet.width_mm, h: sheet.height_mm, margin }];
    setCustomPresets(next);
    saveSheetPresets(next);
  };

  /** A download's name, with the project's name in front once it has one. */
  const named = (file: string) => {
    const stem = (board && boardStems(name, [board, ...boards].map((b) => b.label)).get(board.label)) ?? fileStem(name, '');
    return stem ? `${stem}-${file}` : file;
  };
  /** LightBurn's own names already start with its project file's. */
  const cutName = (sheet: string, format: 'svg' | 'dxf') => {
    const file = exportFilename(library!, sheet, format);
    return library!.lightburn ? file : named(file);
  };
  async function downloadOffcut(sheetId: string, mode: OffcutMode, format: 'svg' | 'dxf') {
    if (!library || !result) return;
    const report = await extractOffcuts(library, withLine(request), result.layout, sheetId, { mode });
    if (!report.remnants.length) {
      throw new Error(`No usable ${mode === 'exact' ? 'exact' : 'rectangular'} offcut left on ${sheetId} (minimum ${lengthText(50, unit)}×${withUnit(50, unit)} area and ${withUnit(25, unit)} width/height).`);
    }
    const primary = report.remnants.reduce((a, b) => (b.area_mm2 > a.area_mm2 ? b : a));
    const text = await exportOffcut(primary, format === 'dxf' && dxfInches ? 'dxf_inches' : format);
    download(named(`${primary.id}.${format}`), text, format === 'svg' ? 'image/svg+xml' : 'application/dxf');
  }

  const colors = useMemo(() => new Map((library?.parts ?? []).map((p, i) => [p.id, PALETTE[i % PALETTE.length]])), [library]);
  const sizeText = (p: LibraryPart) => partSize(p).map((v) => Number(lengthText(v, unit, 1))).join(' × ') + ` ${unit}`;
  const byId = useMemo(() => new Map(library?.parts.map((p) => [p.id, p])), [library]);
  const part = (id: string) => byId.get(id);
  /** The drawing's own element name ("front", "bracket") when it has one. */
  const label = (id: string) => {
    const design = part(id);
    if (design?.label) return `${design.label} (${id})`;
    const name = design && layerOf(design);
    return name && !/^(path|rect|circle|ellipse|polygon|g|use)-?\d*$/.test(name) ? `${name} (${id})` : id;
  };
  /** Drop the result of a request that changed. Locked parts stay, as the layout the next Nest builds on. */
  const setAside = () => {
    if (result && locked.size) setKept(keptLayout(result.layout, locked));
    releaseSheets(); setPriceOpen(false);
    setResult(null); setSelected(null); setUndo([]); setEditNote(null); setDraft(null);
  };
  /** Drop the result and every lock: another project, or another drawing in place of this one. */
  const forget = () => {
    views.fit();
    releaseSheets(); setPriceOpen(false);
    setResult(null); setKept(null); setFailed(NONE); setLocked(new Set()); setCut(new Set()); setBefore(undefined); setSelected(null); setUndo([]); setEditNote(null); setDraft(null); setAsCut(null);
  };
  const update = (change: Partial<NestRequest>) => { setRequest((r) => ({ ...r, ...change })); setAside(); };
  /** "As many as fit" for the one design on the one sheet size: Fill the sheets, Count 1, and a quantity above what
   * the sheet can hold, which is the count search's request (docs/SCORING.md). */
  const asManyAsFit = () => {
    const [p] = request.parts, [s] = request.sheets, lp = p && part(p.id);
    if (!lp || fillCountBlocker(request, keeping > 0)) return;
    // Common-line cutting replaces the part spacing; 0 keeps the bound safe there.
    const quantity = fillQuantity(lp, s, request.common_line ? 0 : request.spacing_mm);
    update({ mode: 'fill_area', parts: [{ ...p, quantity }], sheets: [{ ...s, count: 1 }] });
  };
  const updatePart = (i: number, change: Partial<RequestPart>) =>
    update({ parts: request.parts.map((p, j) => (j === i ? { ...p, ...change } : p)) });
  const updateSheet = (i: number, change: Partial<RequestSheet>) =>
    update({ sheets: request.sheets.map((s, j) => (j === i ? { ...s, ...change } : s)) });

  function discardFailedImport(files: { name: string }[]) {
    if (library?.lightburn) {
      if (files.some(f => f.name === library.lightburn!.file)) {
        setFailed({ parts: library.parts, asked: request.parts });
        setLibrary(null); update({ parts: [] });
      }
      return;
    }
    // Keep unrelated files, but never nest stale parts after a failed re-import.
    const dropped = new Set(files.map((f) => f.name));
    const retained = (library?.parts ?? []).filter((p) => !dropped.has(drawingName(p, library)));
    const ids = new Set(retained.map((p) => p.id));
    const lost = (library?.parts ?? []).filter((p) => !ids.has(p.id));
    const before = (library?.imports ?? []).filter((r) => dropped.has(r.file));
    if (lost.length || before.length) setFailed({ parts: [...failed.parts, ...lost], asked: [...failed.asked, ...request.parts.filter((p) => !ids.has(p.id))],
      imports: [...(failed.imports ?? []).filter((r) => !before.some((b) => b.file === r.file)), ...before] });
    if (library) setLibrary({ ...library, parts: retained,
      sheet_outlines: (library.sheet_outlines ?? []).filter((s) => !dropped.has(drawingName(s, library))),
      warnings: library.warnings.filter((w) => saidHere().has(w) || !files.some((f) => w.startsWith(`${f.name}:`))),
      imports: (library.imports ?? []).filter((r) => !dropped.has(r.file)) });
    // The layout stays when no part of it went. One that was taken off the list before is not in it.
    if (request.parts.some((p) => !ids.has(p.id))) update({ parts: request.parts.filter((p) => ids.has(p.id)) });
  }

  async function onFiles(list: FileList | File[] | null) {
    if (!list?.length) return;
    const batch = [...list];
    if (busyNow.current || nestingNow.current > 0) {
      const late = batch.filter((f) => !opening.current.some((g) => samePaste(f, g) || (g.name === f.name && g.size === f.size && g.lastModified === f.lastModified)));
      setPassedOver((files) => [...late, ...files.filter((f) => !late.some((g) => g.name === f.name))]);
      return;
    }
    if (batch.some((f) => /\.(xlsx?|xlsm|ods)$/i.test(f.name))) {
      setError('Copy the drawing names and quantities from your spreadsheet and paste them here, or save the order as CSV UTF-8.');
      return;
    }
    const orders = batch.filter((f) => /\.(csv|tsv)$/i.test(f.name));
    if (orders.length > 1) { setError('Choose one order at a time.'); return; }
    const sheet = orders[0] ?? pendingOrder;
    if (sheet && sheet.size > ORDER_LIMIT) { setError('Use an order of at most 2 MB.'); return; }
    const drawings = batch.filter((f) => f !== sheet);
    // Stop before clearing the layout, for the file picker as well as paste and drop.
    if (library?.lightburn && drawings.some((f) => !/\.lbrn2?$/i.test(f.name))) {
      setError('Choose New before importing SVG/DXF parts into a separate project.'); return;
    }
    // Two folders may contain a file of the same name. Importing both would reuse the same part ID.
    const names = new Set<string>();
    for (const { name } of drawings) {
      if (names.has(name)) { setError(`Two drawings are named ${name}. Give each a different filename and try again.`); return; }
      names.add(name);
    }
    setPassedOver((files) => files.filter((f) => !batch.some((g) => g.name === f.name || samePaste(f, g))));
    // A dropped spreadsheet opens a preview. In particular, dropping a revision alone leaves a good layout intact.
    if (drawings.length) {
      opening.current = batch;
      await readDrawings(drawings);
      opening.current = [];
    }
    if (sheet) {
      if (!drawings.length && !request.parts.length && !boards.some((b) => b.request.parts.length)) {
        setPendingOrder(sheet); setError(null); return;
      }
      setPendingOrder(null); setOrderView(sheet);
    }
  }

  /** What the version before held, also once a version that could not be read took it off the list. */
  const reportBefore = (file: string) => [...library?.imports ?? [], ...failed.imports ?? []].find((i) => i.file === file)?.report;

  async function readDrawings(list: File[]) {
    setError(null); setBusy('Importing…');
    // A drawing opened again starts with the choices that its parts were imported with, also after a version that failed.
    const choices: Record<string, ImportSelection> = {};
    for (const { file, options, chosen = options } of library?.imports ?? []) if (chosen) choices[file] = chosen;
    for (const [file, choice] of Object.entries(importChoices)) {
      const before = failed.imports?.find((i) => i.file === file);
      if (!before && !failed.parts.some((p) => drawingName(p) === file)) continue;
      const { layers, colors } = asChosen(choice);
      // Boxes that left nothing to cut were refused, so the last choice that let the drawing in holds. A saved project has no reasons.
      const nothing = layers?.length === 0 || colors?.length === 0 || failures.some((f) => f.file === file && /no cutting geometry selected/.test(f.message));
      const last = nothing ? before?.chosen ?? before?.options : asChosen(choice);
      if (last) choices[file] = last;
    }
    const notes: string[] = [];
    try {
      const files: { name: string; text: string }[] = [];
      const unread: ImportFailure[] = [];
      const read = trackFiles('Reading drawings', list.length);
      for (const file of list) {
        try { files.push(await readDrawingFile(file)); } catch (e) { unread.push({ file: file.name, message: messageOf(e) }); }
        read();
      }
      // Files of which none can be read leave the other drawings as they are, with their layers. The version before of one that
      // was open must not come back with the next change to the options.
      const readable = files.some((f) => DRAWING.test(f.name));
      const jobs = [{ library, failed }, ...boards];
      const isOpen = (file: string) => failures.some((f) => f.file === file) || jobs.some((b) => [...b.library?.imports ?? [], ...b.failed?.imports ?? []].some((i) => i.file === file));
      setBatches((now) => withOpened(now, list, readable ? files : null, isOpen));
      if (readable) { setImportChoices({ ...choices }); setImportInventory([]); }
      else {
        const other = (name: string) => !list.some((f) => f.name === name);
        setImportInventory((now) => now.filter((r) => other(r.file)));
        // Boxes that were ticked and not applied are forgotten, as when a version that can be read is refused.
        setImportChoices((now) => ({ ...Object.fromEntries(Object.entries(now).filter(([name]) => other(name))), ...Object.fromEntries(list.flatMap(({ name }) => choices[name] ? [[name, choices[name]]] : [])) }));
      }
      if (readable && !files.some(f => /\.lbrn2?$/i.test(f.name))) {
        // A file that cannot be listed cannot be imported either, which says why.
        const inspected = trackFiles('Checking layers', files.length);
        const listed = (await Promise.all(files.map((f) => inspectFiles([f]).catch(() => []).finally(inspected)))).flat();
        setImportInventory(listed);
        for (const { file, report } of listed) {
          if (!choices[file]) continue;
          const next = carriedOver(file, choices[file], report, reportBefore(file));
          choices[file] = next.choice;
          notes.push(...next.notes);
        }
        setImportChoices({ ...choices });
      }
      await importDrawings(files, choices, undefined, unread, notes);
    } catch (e) {
      discardFailedImport([...list]);
      setError(`${messageOf(e)}. No parts from this import were kept.`); setBusy(null);
    }
  }

  // The document listener stays mounted while the importer and its project state change.
  const pasteImport = useRef(onFiles);
  pasteImport.current = onFiles;
  // Accept a paste or a drop as soon as the controls are visible, even on the first frame.
  useLayoutEffect(() => {
    function paste(event: ClipboardEvent) {
      const target = event.target instanceof Element ? event.target : document.activeElement;
      if (!event.clipboardData || target?.closest('input:not([type=file]), textarea') || document.querySelector('dialog[open]')
        || (target instanceof HTMLElement && target.isContentEditable)) return;
      const files = pastedDrawings(event.clipboardData);
      const orders = Array.from(event.clipboardData.files).filter((file) => /\.(csv|tsv)$/i.test(file.name));
      if (!files.length && !orders.length) {
        const cells = pastedOrder(event.clipboardData.getData('text/plain'));
        if (!cells) return;
        orders.push(cells);
      }
      event.preventDefault();
      void pasteImport.current([...files, ...orders]);
    }
    document.addEventListener('paste', paste);
    return () => document.removeEventListener('paste', paste);
  }, []);

  // Anywhere on the page: a drawing dropped beside the box would otherwise replace the app in the tab.
  useLayoutEffect(() => {
    const holdsFiles = (event: DragEvent) => !!event.dataTransfer?.types.includes('Files')
      && !(event.target instanceof Element && event.target.closest('input[type=file]'));
    const over = (event: DragEvent) => {
      if (!holdsFiles(event)) return;
      event.preventDefault();
      if (!document.querySelector('dialog[open]')) setDropping(true);
    };
    const leave = (event: DragEvent) => { if (!event.relatedTarget) setDropping(false); };
    const drop = (event: DragEvent) => {
      setDropping(false);
      if (!holdsFiles(event)) return;
      event.preventDefault();
      if (document.querySelector('dialog[open]')) return;
      void pasteImport.current(event.dataTransfer!.files);
    };
    document.addEventListener('dragover', over);
    document.addEventListener('dragleave', leave);
    document.addEventListener('drop', drop);
    return () => {
      document.removeEventListener('dragover', over);
      document.removeEventListener('dragleave', leave);
      document.removeEventListener('drop', drop);
    };
  }, []);

  async function importDrawings(files: { name: string; text: string }[], choices = importChoices, gaps = closeGaps ? gapLimit : undefined,
    unread: ImportFailure[] = [],
    // For drawings that are opened, not for options that are applied: what is said of the choices carried over to them.
    notes?: string[], answers?: Question) {
    const named = [...files.map((f) => f.name), ...unread.map((f) => f.file)];
    const attempted = new Set(named);
    // Another batch or a change to import options is not a decision to leave out a failed drawing. A file that is none, tried
    // before anything was open, is forgotten.
    const started = !!library?.parts.length || !!failed.parts.length || !!failed.imports?.length || !!boards.length || !notes;
    const last = new Map(failures.map((f) => [f.file, f]));
    /** A drawing that fails once more is still what it was when it failed first. */
    const refusal = ({ file, message }: ImportFailure): ImportFailure => ({ file, message, beforeSplit: last.get(file)?.beforeSplit });
    const previous = failures.filter((f) => !attempted.has(f.file) && (started || DRAWING.test(f.file)));
    const imports = new Map((library?.imports ?? []).map((i) => [i.file, i]));
    /** The drawings of which the same version is read once more, with other choices. */
    const again = new Set(notes ? [] : files.filter((f) => isVersion(f, imports.get(f.name)?.drawing)).map((f) => f.name));
    /** An answer closes the gaps that were closed before, whatever is set by now for other drawings. */
    const gapOf = (file: string) => (answers && imports.has(file) ? imports.get(file)!.report.close_gaps_mm ?? undefined : gaps);
    setError(null); setFailures(previous);
    setBusy('Importing…');
    try {
      const known = [...(library?.parts ?? []), ...failed.parts];
      const asked = [...request.parts, ...failed.asked];
      // The same drawing again keeps what was typed for its parts; engraving cannot be mirrored.
      const typed = (parts: LibraryPart[], was: Map<string, string>, back?: Map<string, RequestPart>): RequestPart[] => parts.flatMap((p) => {
        const before = asked.find((q) => q.id === was.get(p.id)) ?? back?.get(p.id);
        // An answer is not about the list: what someone took off it stays off.
        if (!before && answers && was.has(p.id) && again.has(drawingName(p))) return [];
        return before ? { ...before, id: p.id, allow_mirror: before.allow_mirror && !p.artwork?.elements?.length }
          : { id: p.id, quantity: 1, rotations: ROTATIONS[0].value, allow_mirror: false, priority: 1 };
      });
      const held = result && locked.size ? keptLayout(result.layout, locked) : kept;
      const projectFiles = files.filter(f => /\.lbrn2?$/i.test(f.name));
      if (projectFiles.length) {
        if (files.length !== 1) throw new Error('Open one LightBurn project at a time.');
        const next = await importFiles(files).catch((e) => { if (notes) onStep?.('drawing_unreadable', fileType(files[0].name)); throw e; });
        const was = earlierIds(next.parts, known);
        const now = stillDrawn(next.parts, known, was);
        if (held) next.warnings.unshift(...freedText(known.filter((p) => drawingName(p) === files[0].name), held, now, cut));
        setBoard(null); setBoards([]);
        setLibrary(next); forgetPassedOver(); setImportInventory([]); setCloseGaps(false); setLightburnOutline(true);
        setName(files[0].name.replace(/\.lbrn2?$/i, '')); setFailures(unread);
        if (notes) onStep?.('drawing_opened');
        update({ parts: typed(next.parts, was) });
        follow(held, now); setFailed(NONE);
        return;
      }
      if (library?.lightburn && files.length) throw new Error('Choose New before importing SVG/DXF parts into a separate project.');
      // Part ids are `<file stem>-<n>`: importing a file again replaces its parts.
      const imported: Library[] = [];
      const refused = [...unread];
      const isNamed = (p: LibraryPart | SheetOutline) => attempted.has(drawingName(p));
      const news = saidHere();
      const saidOf = (w: string, among: Iterable<string>) => news.has(w) && [...among].some((f) => w.startsWith(`${f}: `));
      let present = known;
      const importedFile = trackFiles('Importing parts', files.length);
      for (const file of files) {
        const others = present.filter((p) => drawingName(p) !== file.name), gaps = gapOf(file.name);
        try {
          const next = ownIds(notes ? await importCarried(file, gaps, choices, [...known, ...boards.flatMap((b) => [...b.library?.parts ?? [], ...b.failed?.parts ?? []])], notes) : await importFiles([file], 0, gaps, choices[file.name]), others);
          imported.push(next); present = [...others, ...next.parts];
        } catch (e) { refused.push({ file: file.name, message: messageOf(e) }); }
        importedFile();
      }
      setFailures([...previous, ...refused.map(refusal)]);
      if (notes) for (const { file } of refused) onStep?.('drawing_unreadable', fileType(file));
      // The parts of a drawing that failed wait, off the list, until it is opened again.
      const rejected = new Set(refused.map(f => f.file));
      const waiting = [...known.filter(p => rejected.has(drawingName(p))), ...failed.parts.filter((p) => !isNamed(p))];
      if (!imported.length) { discardFailedImport(named.map((name) => ({ name }))); return; }
      const merged: Library = { version: 1, tolerance: imported[0].tolerance,
        sheet_outlines: imported.flatMap((r) => r.sheet_outlines ?? []),
        parts: imported.flatMap((r) => r.parts), warnings: imported.flatMap((r) => r.warnings), imports: imported.flatMap((r) => r.imports ?? [])
          .map((i) => ({ ...i, drawing: fingerprint(files.find((f) => f.name === i.file)!.text, choices[i.file]), ...applied(choices[i.file]) })) };
      /** Put a message about parts before the engine's. It is said again while options are applied to this version. */
      const say = (what: Said | null) => {
        if (!what || merged.warnings.includes(what.text)) return;
        news.set(what.text, what);
        merged.warnings.unshift(what.text);
      };
      if (notes) {
        merged.warnings.unshift(...notes.filter((n) => merged.imports!.some(({ file }) => n.startsWith(`${file}: `))));
        setImportChoices({ ...choices });
      }
      // The layers of a file that failed stay listed, since leaving one out may be the repair.
      setImportInventory((current) => (notes ? files : lastFiles).flatMap((f) => merged.imports!.find((r) => r.file === f.name) ?? current.find((r) => r.file === f.name) ?? []));
      const retained = (library?.parts ?? []).filter((p) => !isNamed(p));
      // The same drawing again brings back this board's parts only; the other boards say what it changes for them.
      if (board) {
        const shares = merged.imports!.map(({ file }) => ({ file,
          ...partsFor({ ...board, library, request, result, failed }, boards, file, merged.parts.filter((p) => drawingName(p) === file), last.get(file)?.beforeSplit) }));
        for (const { file, stray, also } of shares) {
          if (stray.length) merged.warnings.unshift(strayText(file, stray, board.label));
          if (also.parts.length) merged.warnings.unshift(alsoText(file, also.parts, also.boards));
        }
        const rest = shares.flatMap((s) => s.rest);
        // What a drawing changes for another board is read with the import options chosen there, but for its unit.
        const asThere = async (b: OtherBoard): Promise<Library> => ({ ...merged, parts: (await Promise.all(files.map(async (file) => {
          const here = merged.parts.filter((p) => drawingName(p) === file.name);
          const there = b.library?.imports?.find((i) => i.file === file.name);
          if (!there || there.drawing === fingerprint(file.text, choices[file.name])) return here;
          const chosen = choices[file.name] ?? {};
          // An answer about the size that this version did not confirm here holds for no board.
          const unconfirmed = !hasUnit(chosen) && hasUnit(library?.imports?.find((i) => i.file === file.name)?.options);
          const options = { ...there.options, dxfUnitMm: chosen.dxfUnitMm ?? (unconfirmed ? undefined : there.options?.dxfUnitMm), svgUnitMm: chosen.svgUnitMm ?? (unconfirmed ? undefined : there.options?.svgUnitMm) };
          const closed = there.report.close_gaps_mm ?? gaps;
          const key = (o: ImportSelection) => JSON.stringify([o.layers, o.colors, o.dxfUnitMm, o.svgUnitMm, o.sheetLayers, o.engraveLayers]);
          return closed === gaps && key(options) === key(chosen) ? here : importFiles([file], 0, closed, options).then((l) => ownIds(l, present.filter((p) => drawingName(p) !== file.name)).parts, () => here);
        }))).flat() });
        setBoards(await Promise.all(boards.map(async (b) => withNewer(b, await asThere(b), rest))));
        merged.parts = shares.flatMap((s) => s.taken);
      }
      const earlier = known.filter((p) => isNamed(p) && !waiting.includes(p));
      const engravedAlike = (file: string) => {
        const last = library?.imports?.find((i) => i.file === file);
        return !!last?.drawing && engraveAlike(last.chosen ?? last.options, choices[file] && asChosen(choices[file]));
      };
      const drawn = earlier.filter((p) => !p.id.endsWith('-mirrored'));
      const rows = secondRows(drawn);
      const was = earlierIds(merged.parts, drawn.filter((p) => !rows.has(p.id)), engravedAlike);
      addSameOutside(was, merged.parts, drawn.filter((p) => !rows.has(p.id) && again.has(drawingName(p))));
      merged.parts = withSecondRows(merged.parts, rows, was, retained);
      const found = new Set([...was.values()].flatMap((id) => [id, mirroredId(id)]));
      // An answer or an option imports the same version again: what was said of it holds, but for the parts that are back.
      const back = new Map<string, RequestPart>();
      for (const { file } of merged.imports!) {
        const told = notes ? [] : (library?.warnings ?? []).filter((w) => saidOf(w, [file])).map((w) => news.get(w)!);
        const silent = [...news.values()].filter((s) => s.fate === 'silent' && s.file === file);
        for (const { text } of silent) news.delete(text);
        // Also once a repair lets in the version that the parts of the one before waited for. Of the others, what was said holds.
        const since = notes || failed.parts.some((p) => drawingName(p) === file) ? changedSaid(file, merged.parts, changedParts(merged.parts, drawn, was))?.changed ?? [] : [];
        const still = stillChanged(told.flatMap(({ changed }) => changed ?? []), merged.parts, was);
        say(changedSaid(file, merged.parts, [...since, ...still.filter(({ id }) => !since.some((s) => s.id === id))]));
        const gone = earlier.filter((p) => drawingName(p) === file && !found.has(p.id))
          .flatMap((p) => asked.filter((q) => q.id === p.id).map((q) => ({ part: p, quantity: q.quantity, asked: q })));
        // The questions about marking tell that the shapes inside are parts. What was asked for one of them is never lost without a word.
        const isPlain = ({ id, quantity, rotations, allow_mirror, priority }: RequestPart) => quantity === 1 && priority === 1 && !allow_mirror
          && rotationLabel(rotations) === ROTATIONS[0].label && !id.endsWith('-mirrored');
        // One of several outlines can have been around real parts, so then all that went are named.
        const isMarking = answers === 'colours' || answers === 'around';
        const isTold = isMarking && outlinesTaken(library?.imports?.find((i) => i.file === file)?.report, choices[file]?.engraveLayers) < 2;
        const inside = new Set(isMarking ? partsInHoles(earlier.filter((p) => drawingName(p) === file)) : []);
        const fateOf = ({ part, asked }: (typeof gone)[number]) => {
          const fate = !answers || !again.has(file) ? undefined : isHoleNow(part, merged.parts) ? 'hole' : inside.has(part) ? 'marking' : undefined;
          return fate && isTold && isPlain(asked) ? 'silent' : fate;
        };
        for (const fate of ['hole', 'marking', undefined, 'silent'] as const) {
          const before = fate === 'silent' ? (notes ? [] : silent) : told.filter((s) => s.fate === fate);
          const what = goneSaid(file, [...gone.filter((g) => fateOf(g) === fate), ...stillGone(before.flatMap((s) => s.gone ?? []), merged.parts, earlier, was, back)], fate);
          if (fate !== 'silent') say(what); else if (what) news.set(what.text, what);
        }
        told.filter((s) => !s.gone && !s.changed).reverse().forEach(say);
      }
      // Mirror images were added in the app, so the drawing does not bring them back.
      for (const original of [...merged.parts]) {
        const copy = mirroredId(original.id);
        const before = was.get(original.id);
        if (!before || !asked.some((p) => p.id === mirroredId(before)) || merged.parts.some((p) => p.id === copy)) continue;
        was.set(copy, mirroredId(before));
        try { merged.parts.splice(merged.parts.indexOf(original) + 1, 0, await mirrorPart(original)); }
        catch (e) { merged.warnings.unshift(`${drawingName(original)}: ${messageOf(e)}`); }
      }
      const isReadAgain = (file: string) => attempted.has(file);
      const parts = notes ? [...retained, ...merged.parts] : inPlace(library?.parts ?? [], merged.parts, isReadAgain, (p) => drawingName(p));
      // Locks, cut sheets and the order they were cut for name parts by their ids too.
      const others = [...retained, ...waiting];
      const now = stillDrawn([...others, ...merged.parts], known, new Map([...others.map((p) => [p.id, p.id] as const), ...was]), engravedAlike);
      if (held) for (const text of freedText(known, held, now, cut)) say({ file: named.find((f) => text.startsWith(`${f}: `))!, text });
      const retainedIds = new Set(retained.map((p) => p.id));
      const next: Library = { version: 1, tolerance: merged.tolerance, parts,
        sheet_outlines: [...(library?.sheet_outlines ?? []).filter((s) => !isNamed(s)), ...(merged.sheet_outlines ?? [])],
        warnings: [...(library?.warnings ?? []).filter((w) => saidOf(w, rejected) || !named.some((f) => w.startsWith(`${f}:`))), ...merged.warnings],
        imports: inPlace(notes ? (library?.imports ?? []).filter((r) => !attempted.has(r.file)) : library?.imports ?? [], merged.imports ?? [], isReadAgain, (i) => i.file) };
      setLibrary(next);
      // Changing the options of a drawing that is already open does not open it again. A repair that lets one in does.
      const open = [...known, ...boards.flatMap((b) => [...b.library?.parts ?? [], ...b.failed?.parts ?? []])];
      if (notes || merged.imports!.some(({ file }) => !open.some((p) => drawingName(p) === file))) onStep?.('drawing_opened');
      const fileOf = new Map([...library?.parts ?? [], ...merged.parts].map((p) => [p.id, drawingName(p)]));
      update({ parts: inPlace(request.parts.filter((p) => (notes ? retainedIds : fileOf).has(p.id)), typed(merged.parts, was, back), isReadAgain, (p) => fileOf.get(p.id)!) });
      follow(held, now);
      setFailed({ parts: waiting, asked: asked.filter((q) => waiting.some((p) => p.id === q.id)),
        imports: [...(library?.imports ?? []).filter((r) => rejected.has(r.file)), ...(failed.imports ?? []).filter((r) => !merged.imports!.some((i) => i.file === r.file))] });
    } catch (e) {
      discardFailedImport(files);
      // A project that was named stays named when it fails in another way.
      setFailures([...previous, ...[...unread, ...files.filter((f) => last.has(f.name)).map((f) => ({ file: f.name, message: messageOf(e) }))].map(refusal)]);
      setError(`${messageOf(e)}. No parts from this import were kept. Correct the drawing or options and apply again.`);
    } finally {
      setBusy(null);
    }
  }

  /** Import a drawing with the choices carried over to it, and without those that it does not bear out: they are taken out of `choices`. */
  async function importCarried(file: { name: string; text: string }, gaps: number | undefined, choices: Record<string, ImportSelection>, known: LibraryPart[], notes: string[]) {
    const read = () => importFiles([file], 0, gaps, choices[file.name]);
    const carried = choices[file.name];
    if (!carried) return read();
    let next = await read().catch(async (e) => {
      const less = /no cutting geometry/.test(messageOf(e)) ? withoutCuts(file.name, carried) : null;
      if (!less) throw e;
      choices[file.name] = less.choice;
      const found = await read().catch(() => { choices[file.name] = carried; throw e; });
      // Nothing that is new was left out then.
      notes.splice(0, notes.length, ...notes.filter((n) => !(n.startsWith(`${file.name}: `) && / is new in the drawing and is not cut/.test(n))), less.note);
      return found;
    });
    // An answer about the size holds while a part has the size that it gave.
    const isSize = (p: LibraryPart, q: LibraryPart) => drawingName(q) === file.name && partSize(p).every((mm, i) => Math.abs(mm - partSize(q)[i]) < 0.01);
    if (hasUnit(choices[file.name]) && !next.parts.some((p) => known.some((q) => isSize(p, q)))) {
      choices[file.name] = withoutUnit(choices[file.name]);
      next = await read();
    }
    const outside = outsideNote(file.name, choices[file.name], next.imports![0].report, reportBefore(file.name));
    if (outside) notes.push(outside);
    return next;
  }

  /** Locks and cut sheets of parts that were imported again go with the parts. */
  function follow(held: Layout | null, now: ReturnType<typeof stillDrawn>) {
    if (held) {
      const next = renamed(held, now);
      setKept(next.placements.length ? next : null);
      setLocked(new Set(next.placements.map(placementKey)));
      setCut(new Set([...cut].filter((id) => next.sheets.some((s) => s.id === id))));
    }
    // The order can only be priced again while every part it had is drawn as it was.
    if (before) setBefore(before.layout.placements.every((p) => now.has(p.part_id)) ? { layout: renamed(before.layout, now),
      request: { ...before.request, parts: before.request.parts.flatMap((p) => { const to = now.get(p.id); return to ? [{ ...p, id: to.id }] : []; }) } } : undefined);
  }

  /** Add the right side to a left one, as many as there are of it. */
  async function addMirrored(id: string) {
    const original = part(id);
    if (!library || !original) return;
    setError(null); setAside(); setBusy('Mirroring…');
    try {
      const copy = await mirrorPart(original);
      setLibrary({ ...library, parts: library.parts.flatMap((p) => (p.id === id ? [p, copy] : p.id === copy.id ? [] : [p])) });
      update({ parts: request.parts.flatMap((p) => (p.id === id ? [p, { ...p, id: copy.id }] : [p])) });
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setBusy(null);
    }
  }

  function useSheetOutline(i: number, outline: SheetOutline) {
    updateSheet(i, { width_mm: outline.width_mm, height_mm: outline.height_mm,
      outline_mm: outline.outline_mm, outline_tolerance_mm: outline.tolerance_mm, from_import: undefined });
    setSheetMessages([(u) => `Sheet size ${i + 1}: ${outline.source}, ${lengthText(outline.width_mm, u)} × ${withUnit(outline.height_mm, u)}. Moved to the sheet origin.`]);
  }

  /** Prefer a drawing's SHEET boundary over the cuts placed inside it. */
  async function onRemnant(i: number, list: FileList | null) {
    if (!list?.length) return;
    setError(null); setAside(); setBusy('Importing sheet outline…');
    try {
      const result = await importSheet(await readDrawingFile(list[0]), closeGaps ? gapLimit : undefined,
        { dxfUnitMm: importChoices[list[0].name]?.dxfUnitMm, svgUnitMm: importChoices[list[0].name]?.svgUnitMm });
      if (result.outlines.length !== 1) throw new Error(`${list[0].name} contains ${result.outlines.length} separate sheet outlines. Import it as a drawing and choose its sheet outline by name, or save the desired outline in a separate file.`);
      useSheetOutline(i, result.outlines[0]);
      setSheetMessages([`Sheet size ${i + 1}: ${result.outlines[0].source}, moved to the sheet origin.`, ...result.warnings]);
    } catch (e) {
      setError(`${messageOf(e)}. Sheet size ${i + 1} was not changed.`);
    } finally { setBusy(null); }
  }

  async function run(lib: Library | null = library, req: NestRequest = request, budget = seconds, fresh = false) {
    if (!lib) return;
    // Locked parts stay where they are; the search places the other copies around them.
    const before = fresh ? null : result;
    const base = fresh ? null : before && locked.size ? keptLayout(before.layout, locked) : kept;
    const problem = quantityProblem(req.parts, copiesByPart(base));
    if (problem) { setError(problem); return; }
    const keep = base ? fitting(base, req) : null;
    const done = keep?.sheets.filter((s) => cut.has(s.id)).map((s) => s.id) ?? [];
    const asked: NestRequest = keep?.placements.length ? { ...req, keep, ...(done.length ? { cut_sheets: done } : {}) } : req;
    setError(null);
    setEditNote(null); setPriceOpen(false);
    setResult(null); setSelected(null); setUndo([]); setDraft(null);
    setKept(asked.keep ?? null);
    if (keep) setLocked(new Set(keep.placements.map(placementKey)));
    setBusy('Nesting…'); nestingNow.current += 1;
    const started = performance.now();
    let best: number | null = null;
    const search = new Portfolio();
    portfolio.current = search;
    const previewInterval = 0.5;
    const timed = canFinishOnPreview(asked, repeatable);
    let finishAt = Infinity;
    let lastCheck: Layout | null = null;
    let checkingPreview = false;
    let checked: NestResult | null = null;
    // Previews can precede the engine's final check. Verify the original
    // outlines and quantities in the utility worker before using one.
    const checkPreview = async (layout: Layout, worker: number): Promise<NestResult | null> => {
      const report = await validate(lib, asked, layout);
      if (!report.valid) return null;
      return { layout, validation: report, seed: seed + worker, seconds: (performance.now() - started) / 1000, repeatable: false,
        parts_in_holes: 0, common_line: report.common_line ?? null, lead_in: report.lead_in ?? null };
    };
    // The best layout any worker has shown so far, drawn at most four times a second.
    let shown: { layout: Layout; worker: number; material: number; missing: number } | null = null;
    const tick = setInterval(() => {
      setBestMaterial(best);
      setLive(shown);
      if (shown && !shown.missing && performance.now() >= finishAt && !checkingPreview && lastCheck !== shown.layout) {
        const candidate = shown;
        lastCheck = candidate.layout;
        checkingPreview = true;
        void checkPreview(candidate.layout, candidate.worker).then(result => {
          if (!result || portfolio.current !== search || shown !== candidate) return;
          checked = result;
          search.stop();
        }, () => { /* If the preview cannot be checked, let the search finish. */ })
          .finally(() => { checkingPreview = false; });
      }
    }, 250);
    const timeLimitSeconds = repeatable && waitLimit !== undefined ? Math.max(budget, waitLimit) : undefined;
    setSearchClock({ started, seconds: timeLimitSeconds ?? budget });
    setLeadsSince(null);
    setLive(null);
    keepShown.current = false;
    try {
      const finished = await search.run(lib, asked, { seconds: budget, seed, timeLimitSeconds,
        workers: workersFor(lib, req, chosenWorkers ?? defaultWorkers(req, cores)), repeatable, live: previewInterval },
        (worker, t, material, layout) => {
          // A fuller sheet uses more material, and a preview around locked parts or on a sheet to use first can lack
          // copies: there the figure is the shown layout's.
          const ofShown = asked.mode !== 'all' || !!asked.keep || asked.sheets.some((s) => s.use_first);
          if (!ofShown && (best === null || material < best)) best = material;
          if (layout && (!shown || replacesShown({ layout, material }, shown, lib, asked))) {
            shown = { layout, worker, material, missing: missingCopies(layout, asked) };
            // Use engine time, excluding setup. Allow a final progress interval
            // for normal completion before checking for a worker stuck in a long step.
            if (timed && !shown.missing && finishAt === Infinity)
              finishAt = performance.now() + 1000 * (Math.max(0, budget - t) + previewInterval);
            if (ofShown) best = material;
          }
        }, () => setLeadsSince(performance.now())).catch(async (e) => {
          if (checked) return checked;
          // Stopped for the layout on screen, or the search failed after showing one: keep it.
          if (!shown || (String(e).includes('cancelled') && !keepShown.current)) throw e;
          const saved = await checkPreview(shown.layout, shown.worker);
          if (!saved) throw e;
          return saved;
        });
      // Another worker may already have finished with a better checked layout.
      const r = checked && betterResult(checked, finished, asked.mode) ? checked : finished;
      if (r === checked) setEditNote('Time limit reached. The complete layout on screen passed the final check.');
      if (repeatable && !r.repeatable) {
        setEditNote(keepShown.current ? 'The layout passed its checks, but the repeatable search stopped early. Another run may differ.'
          : 'The layout passed its checks, but the repeatable search stopped early. Another run may differ. To allow more time for the same search, raise Wait up to in Advanced.');
      }
      // Locked placements stay the objects the app holds: reading numbers back
      // from the engine can change a coordinate in its last binary digit.
      const own = new Map((asked.keep?.placements ?? []).map((p) => [placementKey(p), p]));
      if (own.size) r.layout = { ...r.layout, placements: r.layout.placements.map((p) => own.get(placementKey(p)) ?? p) };
      // The layout before this run already holds the same parts around the same locks.
      if (asked.keep && before?.validation.valid && betterResult(before, r, req.mode)) {
        setResult(before);
        setEditNote('The search found no better layout around the locked parts, so the layout is unchanged.'
          + (r.unsupported ? ` ${searchNote(r.unsupported, r.algorithm)}` : ''));
      } else setResult(r);
      onStep?.('nest_finished');
      // What an import freed has its place in this layout. Its message goes with the next import, as it could be cut by then.
      const news = saidHere();
      for (const [text, { gone, changed }] of news) if (!gone && !changed) news.delete(text);
      setKept(null);
      setLocked(new Set((asked.keep?.placements ?? []).map(placementKey)));
      setCut(new Set(done));
      if (!done.length) setBefore(undefined);
    } catch (e) {
      if (String(e).includes('cancelled')) setError('Cancelled.');
      else {
        const refused = /keep is not a valid layout for this request \([^)]*\): (.*)/s.exec(messageOf(e));
        setError(refused ? `What is locked or already cut does not fit the settings any more: ${refused[1]}. Set the spacing, margins, sheet sizes and rotations as they were for it, or take its Already cut mark back and unlock it.` : messageOf(e));
      }
      // A layout with locks is not lost to a failed search.
      if (asked.keep && before) { setResult(before); setKept(null); }
    } finally {
      clearInterval(tick);
      portfolio.current = null;
      nestingNow.current -= 1;
      setBusy(null);
      setLive(null);
      setBestMaterial(null);
    }
  }

  // Around locked parts, or on a sheet to use first, a search can show a layout before every copy has a place; the
  // validator would refuse it.
  const usable = !!live && !live.missing;
  function stop() { keepShown.current = usable; portfolio.current?.stop(); }

  /** Once another job is open. `passedOver` is from before it was read, so files that came meanwhile stay named. */
  const forgetPassedOver = () => setPassedOver((files) => files.filter((f) => !passedOver.includes(f)));

  /** A bundled example drawing (web/public/examples, see its LICENSES.txt), nested at once. */
  async function tryExample(example: Example) {
    setError(null); setFailures([]);
    const [w, h] = example.sheet;
    const sheet = blankSheet(w, h);
    sheet.margins_mm = { left: example.margin, right: example.margin, bottom: example.margin, top: example.margin };
    // The example's sheet first, so the loading skeleton already has its shape.
    setRequest(emptyRequest(sheet));
    setBusy('Importing…');
    try {
      const text = await (await fetch(`./examples/${example.file}`)).text();
      const lib = await importFiles([{ name: example.file, text }]);
      const req: NestRequest = {
        ...emptyRequest(sheet),
        parts: lib.parts.map((p) => ({ id: p.id, quantity: example.quantities[layerOf(p)] ?? example.default_quantity ?? 1,
          rotations: example.overrides?.[layerOf(p)] ?? example.rotations, allow_mirror: false, priority: 1 })),
        spacing_mm: example.spacing, edge_spacing_mm: example.edge,
      };
      setName(`Example: ${example.title}`);
      setLibrary(lib); forgetPassedOver();
      onStep?.('example_opened');
      setRequest(req);
      forget(); setOrder(undefined); setOrderView(null); setPendingOrder(null);
      setBusy(null);
      setSeconds(example.seconds);
      await run(lib, req, example.seconds, true);
    } catch (e) {
      setError(messageOf(e));
      setBusy(null);
    }
  }

  const project = (): Project => ({ lightburnOutline, version: 1, name, library, request, result, ...(order ? { order } : {}), ...(!result && kept ? { kept } : {}), ...(failed.parts.length || failed.imports?.length ? { failed, choices: allAsChosen(importChoices) } : {}),
    ...(unopened.length ? { unopened } : {}),
    ...((result || kept) && locked.size ? { locked: [...locked] } : {}),
    ...((result || kept) && cut.size ? { cutSheets: [...cut], ...(before ? { before } : {}) } : {}), savedAt: new Date().toISOString(), ...(sheetMarks ? { sheetMarks } : {}), ...(dxfArcs ? { dxfArcs } : {}), ...(dxfInches ? { dxfInches } : {}), ...(line ? { offcutLine: line } : {}), ...(cuts ? { skeletonCuts: cuts } : {}), ...(answered.length ? { answered } : {}),
    ...(board ? { board: board.label, boards: boards.map(({ choices, inventory: _, ...b }) => (b.failed?.parts.length || b.failed?.imports?.length ? { ...b, choices: allAsChosen(choices ?? {}) } : b)) } : {}) });

  /** The board on screen, to put it with the others. */
  const thisBoard = (): OtherBoard => ({ ...board!, library, request, result, locked: [...locked], cutSheets: [...cut], before,
    choices: importChoices, inventory: importInventory, kept, failed });
  function showBoard(b: OtherBoard, others: OtherBoard[]) {
    setOpened((n) => n + 1);
    setBoard({ label: b.label, at: b.at }); setBoards(others);
    setImportChoices(b.choices ?? {}); setImportInventory(b.inventory ?? []);
    setSheetMessages([]); setError(null);
    setLibrary(b.library); setRequest(b.request);
    restore(b);
  }
  /** A job's result, or without one what stays in place, with its locks and cut sheets. */
  function restore(b: Pick<Board, 'result' | 'kept' | 'locked' | 'cutSheets' | 'before' | 'failed'>) {
    forget();
    setResult(b.result); setFailed(b.failed ?? NONE);
    const layout = b.result?.layout ?? b.kept;
    if (!layout) return;
    if (!b.result) setKept(layout);
    const done = new Set(b.cutSheets);
    setCut(done);
    setBefore(done.size ? b.before : undefined);
    setLocked(new Set([...b.locked ?? [], ...keysOn(layout, done)]));
  }
  function switchBoard(to: OtherBoard) {
    const first = request.sheets[0];
    // What was typed for the first board mostly holds for the next: its size, margin and spacing, but not its defects.
    const next = to.fresh ? { ...to, fresh: undefined, request: { ...request, parts: to.request.parts,
      sheets: first ? [blankSheet(first.width_mm, first.height_mm, first.margins_mm.left)] : to.request.sheets } } : to;
    showBoard(next, [...boards.filter((o) => o !== to), thisBoard()]);
  }
  function split() {
    const [first, ...others] = splitBoards(thisBoard())
      .map((b) => ({ ...b, choices: importChoices, inventory: importInventory }));
    if (order) setOrder(onBoards(order, [first, ...others]));
    setFailures((all) => all.map((f) => ({ ...f, beforeSplit: true })));
    const news = saidHere();
    said.current = new Map([first, ...others].map((b) => [b.label, new Map(news)]));
    showBoard(first, others);
  }
  function join() {
    const all = joinBoards(thisBoard(), boards);
    // A drawing that failed on another board is opened again with the choices made there.
    const choices: Record<string, ImportSelection> = Object.assign({}, ...boards.map((b) => b.choices), importChoices);
    for (const { file, options } of all.library.imports ?? []) if (options) choices[file] = options; else delete choices[file];
    setImportChoices(choices);
    if (order) setOrder(onBoards(order, [all]));
    said.current = new Map([['', new Map([...said.current.values()].flatMap((news) => [...news]))]]);
    setBoard(null); setBoards([]); setLibrary(all.library); setRequest(all.request); restore(all);
  }

  function open(p: Project) {
    said.current = new Map();
    setOrder(p.order); setOrderView(null); setPendingOrder(null);
    const others = p.boards ?? [];
    setBoards(others);
    setBoard(p.board !== undefined && others.length
      ? { label: p.board, at: [...others.keys(), others.length].find((at) => !others.some((b) => b.at === at)) ?? 0 } : null);
    // What was typed or picked for the last project, such as a file name, goes with it.
    setOpened((n) => n + 1);
    setLightburnOutline(p.lightburnOutline ?? true); setSheetMarks(p.sheetMarks ?? false); setDxfArcs(p.dxfArcs ?? false); setDxfInches(p.dxfInches ?? false); chooseLine(p.offcutLine); setSkeletonCuts(p.skeletonCuts); typedKerf.current = undefined;
    setBatches([]); setAnswered(p.answered ?? []); setFailures((p.unopened ?? []).map(file => ({ file, message: '' })));
    setImportChoices(p.choices ?? {}); setImportInventory([]);
    setSheetMessages([]);
    setCloseGaps(false);
    setGapLimit(0.05);
    setName(p.name);
    setLibrary(p.library);
    setRequest(p.request);
    restore(p);
    setError(null); forgetPassedOver();
  }

  /** Leave out the drawings that were not opened. Their parts give up the places that Nest would wait for, on every board. */
  function leaveOut() {
    setFailures([]);
    const here = { result, kept, locked: [...locked], cutSheets: [...cut], before, failed };
    const next = withoutAwaited(here);
    if (next !== here) { setKept(next.kept); setLocked(new Set(next.locked)); setCut(new Set(next.cutSheets)); setBefore(next.before); }
    setBoards((all) => all.map(withoutAwaited));
  }

  function applyOrder(lines: OrderLine[]) {
    const parts = quantitiesFor(request.parts, board?.label, lines);
    if (parts !== request.parts) update({ parts });
    setBoards((current) => current.map((b) => withOrder(b, lines)));
    setOrder(lines); setOrderView(null); setError(null);
  }

  /** An edit cannot inherit approval, metrics or lead paths from the previous layout. */
  async function check(layout: Layout) {
    if (!library || !result) return;
    const attempt = ++checkNumber.current;
    setChecking(true);
    const edited = { ...result, layout, repeatable: layout === result.layout && result.repeatable, placement_anchor: null };
    setResult(withCheck(edited, { valid: false, metrics: null, violation_count: 0, violations: [] }));
    let report: CheckReport;
    try {
      report = await validate(library, request, layout);
    } catch (e) {
      report = { valid: false, metrics: null, violation_count: 1,
        violations: [{ code: 'check_failed', message: messageOf(e) || 'The layout check did not finish.' }] };
    }
    if (attempt !== checkNumber.current) return;
    setChecking(false);
    setResult((r) => r?.layout === layout ? withCheck(r, report) : r);
  }

  function holdSheets() {
    editedAt.current = sheets.current?.offsetTop ?? null;
    // The panel, the list of sheets, or on a small screen the page, would scroll by itself while it is shorter: an edit
    // that is not checked yet has no price and no offcuts.
    const box = resultBox.current;
    box?.style.setProperty('--held-height', `${box.offsetHeight}px`);
    box?.style.setProperty('--held-scroll', `${box.scrollHeight}px`);
    if (sheets.current) box?.style.setProperty('--held-sheets', `${sheets.current.scrollHeight}px`);
    // A report that comes back before the price, or with more lines, takes no more room than it had.
    const report = box?.querySelector<HTMLElement>('.lead-report, .common-line-report');
    if (report) box!.style.setProperty('--held-report', `${report.offsetHeight}px`);
  }

  /** Replace the layout by an edited one, remembering the old one for Undo. */
  function edit(layout: Layout) {
    if (!result) return;
    holdSheets();
    drafting.current.next = null;
    drafting.current.round++;
    setDraft(null);
    setEditNote(null);
    setUndo((u) => [...u.slice(-49), result.layout]);
    void check(layout);
  }

  function undoEdit() {
    const last = undo[undo.length - 1];
    if (!last || !result) return;
    holdSheets();
    setUndo(undo.slice(0, -1));
    void check(last);
  }

  const undoKey = useRef(undoEdit);
  undoKey.current = undoEdit;
  const edits = useRef(undo);
  edits.current = undo;
  // Read on the whole page: a button may have the focus, or be gone once it is pressed.
  useLayoutEffect(() => {
    const typedOver = new WeakMap<EventTarget, Element | null>();
    const isField = (at: EventTarget | null) => at instanceof Element && at.matches('input:not([type=checkbox], [type=radio], [type=file]), textarea');
    /** The field typed in last, and the hand edits there were then. A number that is only stepped is nothing the browser takes back. */
    let typed: { field: Element; edits: Layout[] } | undefined;
    const changed = (e: Event) => {
      typedOver.set(e.target!, sheets.current);
      if (e instanceof InputEvent && e.inputType && isField(e.target)) typed = { field: e.target as Element, edits: edits.current };
    };
    const pressed = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || letterOf(e) !== 'z' || !sheets.current || isField(e.target)) return;
      // Typed after the last hand edit: the key is for the text, not for an edit that came before it. On the sheet it is for the sheet.
      if (typed?.field.isConnected && typed.edits === edits.current && !sheets.current.contains(e.target as Node)) return;
      e.preventDefault();
      // With Shift the key means redo, which there is not.
      if (!e.shiftKey && !document.querySelector('dialog[open]')) undoKey.current();
    };
    // Chromium keeps one list of undo steps for the whole page: its undo or redo would change a number typed before the nest,
    // in any box, and the layout would be gone. A field takes a step back if it was typed in since this layout is there;
    // the one with the focus always does, unless it holds a number.
    const stepped = (e: InputEvent) => {
      const field = e.target as Element;
      if (!/^history/.test(e.inputType) || !sheets.current || typedOver.get(field) === sheets.current) return;
      if (field !== document.activeElement || field.matches('[type=number]')) e.preventDefault();
    };
    const stop = new AbortController(), listening = { signal: stop.signal };
    document.addEventListener('input', changed, listening);
    document.addEventListener('keydown', pressed, listening);
    document.addEventListener('beforeinput', stepped, listening);
    return () => stop.abort();
  }, []);

  const placed = (key: string | null) => result?.layout.placements.find((p) => placementKey(p) === key);
  const wanted = (id: string) => request.parts.find((p) => p.id === id);
  function change(key: string, next: (p: Placement) => Transform | null) {
    const p = placed(key);
    if (!p || !result || locked.has(key)) return;
    const transform = next(p);
    if (transform) edit(withTransform(result.layout, key, transform));
  }
  const nudge = (key: string, dx: number, dy: number) => change(key, (p) => (
    { ...p.transform, translation: [p.transform.translation[0] + dx, p.transform.translation[1] + dy] }));
  const turn = (key: string, direction: 1 | -1, fine = false) => change(key, (p) => {
    const angle = nextRotation(wanted(p.part_id)?.rotations ?? { kind: 'list', degrees: [0] }, p.transform.rotation_radians, direction, fine);
    return library && angle !== p.transform.rotation_radians ? reoriented(library, p, angle, p.transform.mirrored) : null;
  });
  const flip = (key: string) => change(key, (p) => (
    library && wanted(p.part_id)?.allow_mirror ? reoriented(library, p, p.transform.rotation_radians, !p.transform.mirrored) : null));
  const isCut = (key: string | null) => cut.has(placed(key)?.sheet_id ?? '');
  const toggleLock = (key: string) => {
    if (isCut(key)) return;
    setLocked((s) => {
      const next = new Set(s);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  };
  /** Mark a sheet as cut, or take the mark back; its parts stay locked either way. */
  function toggleCut(sheet: string) {
    const layout = result?.layout ?? kept;
    if (!layout) return;
    const next = new Set(cut);
    if (!next.delete(sheet)) next.add(sheet);
    setCut(next);
    if (!next.size) setBefore(undefined);
    // Without a result, the order is not all placed and has no price.
    else if (!cut.size) setBefore(result ? { request, layout } : undefined);
    setLocked(new Set([...locked, ...keysOn(layout, next)]));
    // Undo could move a part that is cut by now.
    setUndo([]);
  }
  const moveToSheet = (key: string, sheet: string) => {
    if (!result || locked.has(key)) return;
    edit(usedSheets({ ...result.layout, placements: result.layout.placements.map((p) => (placementKey(p) === key ? { ...p, sheet_id: sheet } : p)) }));
  };

  function partKey(key: string, event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey) return;
    const step = nudgeStep(unit, event);
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const k = letterOf(event);
    if (moves[event.key]) nudge(key, ...moves[event.key]);
    else if (k === 'r') turn(key, event.shiftKey ? -1 : 1, event.altKey);
    else if (k === 'm') flip(key);
    else if (k === 'l') toggleLock(key);
    else if (k === 'escape') { setSelected(null); views.fit(); }
    else return;
    event.preventDefault();
  }

  /** The validator's answer for a part while it is dragged. */
  function checkDraft(key: string, transform: Transform) {
    const state = drafting.current;
    state.next = { key, transform };
    if (state.busy || !library || !result) return;
    const [lib, layout, round] = [library, result.layout, state.round];
    const pump = () => {
      const job = state.next;
      if (!job || state.round !== round) { state.busy = false; return; }
      state.next = null;
      state.busy = true;
      const moved = withTransform(layout, job.key, job.transform);
      validate(lib, request, moved)
        .then((report) => { if (state.round === round) setDraft({ key: job.key, ok: !violating(moved, report.violations).has(job.key) }); })
        .catch(() => undefined)
        .finally(pump);
    };
    pump();
  }

  function saveZip(includeProject: boolean) {
    const filename = includeProject ? `${fileStem(name, 'nestbolt')}.zip`
      : boards.some(isNested) ? `${fileStem(name, 'boards')}-sheets.zip` : named('sheets.zip');
    setZipDownload({ name: filename, job: project(), includeProject,
      allowPartial: !includeProject && !!partial && partialFor === review });
  }

  // Keep the current job intact until the replacement has finished loading.
  // A late ZIP or IndexedDB read must never replace a newer job.
  async function openProject(load: () => Promise<unknown>) {
    if (busyNow.current) return;
    setBusy('Opening project…');
    try {
      const next = await load();
      if (next === undefined) throw new Error('That saved project is no longer available.');
      open(await checkedProject(next, validate));
    } catch (e) {
      setError(messageOf(e));
    } finally { setBusy(null); }
  }

  const guarded = (work: () => Promise<void>) => () => { work().catch((e) => setError(messageOf(e))); };

  const metrics = result?.validation.metrics;
  const material = line || cuts ? (isPlanned ? asCut?.metrics : null) : metrics;
  const checkFailed = result?.validation.violations[0]?.code === 'check_failed';
  // Not while an edited layout is being checked: the line speaks for a checked layout only.
  const fillLine = result && !checking ? fillCountLine({ algorithm: result.algorithm, valid: result.validation.valid,
    placed: result.layout.placements.length, requested: metrics?.requested_parts ?? Infinity,
    sheets: metrics?.sheets_used ?? result.layout.sheets.length }) : null;
  const bad = useMemo(() => (result && !result.validation.valid ? violating(result.layout, result.validation.violations) : new Set<string>()), [result]);
  const chosen = placed(selected);
  useLayoutEffect(() => {
    if (chosen && chosen.sheet_id !== views.active) views.fit();
  }, [views, chosen?.sheet_id]);
  useEffect(() => {
    const fit = (e: KeyboardEvent) => {
      if (!views.active || e.key !== 'Escape' || e.defaultPrevented || document.querySelector('dialog[open]')) return;
      if (!(e.target instanceof Element && e.target.closest('input, select, textarea'))) views.fit();
    };
    document.addEventListener('keydown', fit);
    return () => document.removeEventListener('keydown', fit);
  }, [views]);
  // An edit takes the notes, the price and the reports above the sheets away, some of them until it is checked. Their room
  // stays, or the sheet moves under the pointer and a second press takes another part. Before the copy is revealed below,
  // which needs the window's final size.
  useLayoutEffect(() => {
    const bar = tools.current;
    if (!bar) releaseSheets();
    else if (editedAt.current !== null) {
      // Until it fits: where the panel is full, a report above gives way to a part of the room.
      for (let room = 0, short = 0, i = 0; i < 8; i++) {
        bar.style.marginTop = `${room = Math.max(0, room + short)}px`;
        short = editedAt.current - sheets.current!.offsetTop;
        if (Math.abs(short) < 1 || (!room && short < 0)) break;
      }
    }
  }, [result, checking, quote, quoting, editNote, showHelp]);
  // Validation and the cut summary can each resize the fitted drawing
  // after an edit. At high zoom even one row can move the copy out of view.
  // Selection and live drag checks must not shift it under the pointer.
  useLayoutEffect(() => {
    if (!views.active) return;
    const copy = sheets.current?.querySelector<SVGGElement>('.sheet-window.zoomed .grip[aria-pressed="true"]');
    if (copy) revealCopy(copy, 'nearest');
  }, [result?.layout, checking, !!quote]);
  const copies = useMemo(() => placedCopies(result?.layout.placements ?? []), [result?.layout.placements]);
  function showCopy(p: Placement, enlarge = !!views.active) {
    const key = placementKey(p);
    const target = sheets.current?.querySelector<SVGGElement>(`.grip[data-copy="${CSS.escape(key)}"]`);
    // The sheet can take focus once the modal closes. Don't jump to a replacement job.
    requestAnimationFrame(() => {
      if (!target?.isConnected) return;
      setSelected(key);
      target.focus({ preventScroll: true });
      if (enlarge) views.show(p.sheet_id, partScale(target));
      else views.fit();
      // Centre only on an explicit navigation. A pointer selection or drag
      // must never move the drawing under the operator's hand.
      requestAnimationFrame(() => {
        if (target.isConnected && target === document.activeElement) revealCopy(target, 'center');
      });
    });
  }
  const issues = useMemo(() => (result && !result.validation.valid ? problems(result.validation.violations, result.layout, label) : []), [result, library]);
  const problemList = <ul class="violations">
    {issues.slice(0, 8).map((text) => <li key={text}>{text}</li>)}
    {issues.length > 8 ? <li>and {issues.length - 8} more</li> : null}
  </ul>;
  const sheetEdit: SheetEdit | undefined = result ? { selected, views, locked, bad, draft, onSelect: setSelected,
    onZoom: (sheet, scale) => {
      if (chosen && sheet !== chosen.sheet_id) setSelected(null);
      views.show(sheet, scale);
    },
    onMove: (key, transform) => change(key, () => transform), onDraft: checkDraft, onKey: partKey } : undefined;
  const held = useMemo(() => heldOn({ result, locked: [...locked], kept }), [result, locked, kept]);
  const heldCounts = useMemo(() => copiesByPart(held), [held]);
  const waits = useMemo(() => awaited({ result, locked: [...locked], kept, failed }), [result, locked, kept, failed]);
  const waitsAnywhere = useMemo(() => [{ ...waits, on: board?.label }, ...boards.map((b) => ({ ...awaited(b), on: b.label }))].filter(({ copies }) => copies), [board, boards, waits]);
  // Nest waits for these too when no message names them any more: another import failed since, or a version before v0.6.3 saved the project.
  const notOpened: (ImportFailure & { on?: string })[] = [...failures, ...waitsAnywhere.flatMap(({ files, on }) =>
    files.filter((file) => !unopened.includes(file)).map((file) => ({ file, message: '', on })))];
  const quantityError = quantityProblem(request.parts, heldCounts, waits);
  // Joining carries the quantities of temporarily unreadable drawings too. Nest can use only the listed parts.
  const joinError = board && quantityProblem([...request.parts, ...failed.asked], heldCounts);
  const otherError = useMemo(() => boards.find((b) =>
    quantityProblem([...b.request.parts, ...b.failed?.asked ?? []], copiesByPart(heldOn(b)))), [boards]);
  const needDesigns = !!order || !!orderView;
  const designs = useMemo(() => needDesigns ? designsFor(projectBoards({
    library, request, result, locked: [...locked], kept, cutSheets: [...cut], board: board?.label, boards,
  })) : [], [needDesigns, library, request, result, locked, kept, cut, board, boards]);
  const review = useMemo(() => order ? reviewOrder(designs, order) : null, [designs, order]);
  useEffect(() => { setPartialFor(null); }, [review]);
  const differences = review?.issues.length ?? 0;
  const partial = review && !differences && review.unplaced > 0;
  /** A valid layout can still leave part of an order unplaced, for example when filling limited stock. */
  const blocked = checking || !result?.validation.valid || !!quantityError || !!differences || (!!partial && partialFor !== review);
  const saveCsv = (suffix: string, csv: string) => download(`${fileStem(name, 'nestbolt')}-${suffix}.csv`, csv, 'text/csv;charset=utf-8');
  const checks = useMemo(() => drawingChecks({ library, request, board: board?.label, boards, failed, unopened }),
    [library, request, board, boards, failed, unopened]);
  const saveCounts = (r: OrderReview) => saveCsv('order-check', countsCsv(name, r, checks));
  function showList() {
    const job = project();
    const counts = review ?? reviewOrder(designsFor(projectBoards(job)));
    try { setListView({ list: cuttingList(cuttingFiles(job), counts), review: counts }); }
    catch (e) { setError(messageOf(e)); }
  }
  /** The sheet sizes of what stays in place. */
  const inUse = useMemo(() => new Set(held?.sheets.map((s) => s.stock_id)), [held]);
  const keeping = result ? locked.size : kept?.placements.length ?? 0;
  const fillBlocker = fillCountBlocker(request, keeping > 0);
  /** The count search's request: it never reads Quick initial layout, so the app does not offer it. */
  const countSearch = request.mode === 'fill_area' && !fillBlocker && request.sheets[0]?.count === 1;
  const common = request.common_line;
  const toolPaths = !!common?.tool_paths;
  const kerf = common?.kerf_mm ?? 0;
  const commonValid = !common || (!library?.lightburn && (toolPaths
    ? common.kerf_mm === undefined || common.kerf_mm === 0
    : Number.isFinite(kerf) && kerf >= 0.05));
  const lead = request.lead_in;
  const leadValid = !lead || (Number.isFinite(lead.kerf_mm) && lead.kerf_mm > 0 && lead.kerf_mm <= 1000
    && lead.length_mm >= 0.5 && lead.length_mm <= 50
    && [lead.outer_angle_degrees, lead.hole_angle_degrees].every(a => Number.isFinite(a) && a >= 0 && a <= 90 && Math.abs(a * 100 - Math.round(a * 100)) <= 1e-9)
    && (!common || (!toolPaths && kerf === lead.kerf_mm)));
  /** What keeps Nest off in these two settings. Both start with a kerf of 0, which nests nothing. Tool paths have their own message. */
  const cutBlocker = common && library?.lightburn ? 'Turn off Common-line cutting to nest a LightBurn file.'
    : toolPaths ? null
    : !commonValid ? `Enter a Kerf of at least ${withUnit(0.05, unit)} to nest with common lines.`
    : lead && !(lead.kerf_mm > 0) ? 'Enter a Lead kerf to nest with lead-ins.'
    : !leadValid ? `Check the lead-in settings: Lead length ${withUnit(0.5, unit)} to ${withUnit(50, unit)}, angles 0 to 90° with at most two decimals, Lead kerf up to ${withUnit(1000, unit)}.`
    : null;
  // Every drawing that is open is asked about until someone answers, whatever is opened after it.
  const drawings = library?.lightburn ? [] : library?.imports ?? [];
  /** A saved project has the choices with its imports. */
  const choiceOf = ({ file, options }: Pick<(typeof drawings)[number], 'file' | 'options'>) => importChoices[file] ?? options;
  const choiceFor = (file: string) => choiceOf(drawings.find((i) => i.file === file) ?? { file });
  /** Whether an answer can import the drawing again: a saved project has only what was read of it. */
  const atHand = (file: string) => sources.has(file);
  const asks = useMemo(() => asksAbout(library, request.parts, boards), [library, request.parts, boards]);
  const isAnswered = (question: Question, of: (typeof drawings)[number]) => answered.includes(answerTo(question, of)) || (!!board && answered.includes(answerTo(question, of, board.label)));
  const settle = (question: Question, file: string) => setAnswered([...answered, answerTo(question, drawings.find((i) => i.file === file)!, board?.label)]);
  const marked = drawings.flatMap((i) => unengraved(i.file, i.report, choiceOf(i)?.engraveLayers) ?? []);
  const marks = marked.filter(({ file }) => asks(file));
  // More layers than this are hardly boards.
  const layers = board || cutLayers(library).length > 6 ? [] : cutLayers(library);
  const mixed = layers.length ? cutAcrossLayers(thisBoard()) : [];
  const oneWay = !!board && [thisBoard(), ...boards].some((b) => cutAcrossLayers(b).length);
  const leftOut = drawings.filter((i) => asks(i.file) && !isAnswered('layers', i)).flatMap((i) => leftLayers(i.file, i.report, choiceOf(i)) ?? []);
  const holed = drawings.filter((i) => asks(i.file) && !isAnswered('holes', i)).flatMap(({ file, report }) => otherHoles(file, report) ?? []);
  const broken = drawings.filter((i) => asks(i.file) && !isAnswered('colours', i)).flatMap(({ file, report }) => splitParts(file, report) ?? []);
  const around = drawings.filter((i) => asks(i.file) && !isAnswered('around', i)).flatMap(({ file, report }) => partsInside(file, report) ?? []);
  // Asked only where the answer can be applied: the drawing itself is at hand.
  const sizes = drawings.filter(({ file }) => asks(file)).flatMap((i) => guessedSize(i.file, i.report, choiceOf(i)) ?? []).filter(({ file }) => atHand(file));
  const unitSettled = drawings.filter((i) => sizes.some((s) => s.file === i.file) || unitChosen(i.file, choiceOf(i))).map(({ file }) => file);
  /** Messages about drawings that are not asked about here, or not any more, say nothing new: they are with all the others. */
  const quiet = drawings.filter((i) => !asks(i.file)), notNeeded = [...quiet, ...drawings.filter((i) => isAnswered('layers', i))].flatMap((i) => leftLayers(i.file, i.report, choiceOf(i)) ?? []);
  const holedElsewhere = quiet.flatMap(({ file, report }) => otherHoles(file, report) ?? []), brokenElsewhere = quiet.flatMap(({ file, report }) => splitParts(file, report) ?? []);
  const aroundElsewhere = quiet.flatMap(({ file, report }) => partsInside(file, report) ?? []);
  // Parts of a drawing that is on no board's list any more are not missed, and another board names its own.
  const isListed = (file: string) => [{ library, request }, ...boards].some((b) =>
    b.library?.parts.some((p) => drawingName(p) === file && b.request.parts.some(({ id }) => p.id === id)));
  const noRoom = result?.validation.valid ? withoutRoom(result.layout, request) : [];
  const lostParts = (library?.imports ?? []).flatMap(({ file, report }) => leftOutParts(file, report) ?? [])
    .map((lost) => ({ ...lost, parts: lost.parts.filter((p) => !boards.some((b) => b.label === p.layer)
      // A part on no board's layer goes to the board that the corrected drawing is opened on.
      && !(board && p.layer !== board.label && library!.imports!.some((i) => i.file === lost.file && i.newer))) }))
    .filter((lost) => lost.parts.length && isListed(lost.file));
  const libraries = useMemo(() => [library, ...boards.map((b) => b.library)], [library, boards]);
  const older = outdated(libraries);
  // "All sheets" are those of every board: beside the button stand the boards that are not in the ZIP, and what only the
  // tabs of the others say of their sheets.
  const inOrder = [...boards].sort((a, b) => a.at - b.at);
  const missing = inOrder.filter((b) => !isNested(b) && (b.request.parts.length || b.failed?.asked.length))
    .map((b) => `board ${b.label}, ${b.result ? 'whose layout is not valid' : b.request.parts.length ? 'which is not nested yet' : 'whose drawing could not be read'}`);
  const unread = (waiting?: Failed) => [...new Set((waiting?.parts ?? []).map((p) => drawingName(p)))].join(', ');
  const zipNotes = [...(missing.length ? [`Not in the ZIP: ${missing.join('; ')}.`] : []),
    ...(failed.asked.length ? [`Not in the ZIP: the parts of ${unread(failed)}, which could not be read.`] : []),
    ...inOrder.filter((b) => isNested(b) && b.result!.layout.sheets.some((s) => !b.cutSheets?.includes(s.id))).flatMap((b) => {
      const lead = b.result!.lead_in, flagged = lead?.flagged_contours;
      return [...(b.failed?.asked.length ? [`Board ${b.label} is in the ZIP without the parts of ${unread(b.failed)}, which could not be read.`] : []),
        ...(lead ? [`Board ${b.label} has lead allowances on the red review layer LEADIN${flagged ? `, and ${flagged} ${flagged === 1 ? 'contour needs' : 'contours need'} manual attention` : ''}: see its tab before cutting.`] : []),
        ...older.filter((n) => n.board === b.label).map((n) => (b.library!.parts.some((p) => drawingName(p) === n.file)
          ? `Board ${b.label} is in the ZIP as it was before ${n.file} changed.` : `Board ${b.label} is in the ZIP without its parts of ${n.file}.`))];
    })];
  const importMessages = (library?.warnings ?? []).filter((w) => !isCovered(w, marked) && !isLeftOut(w, lostParts) && !isLeftLayer(w, leftOut) && !isOtherHoles(w, holed) && !isSplitParts(w, broken) && !isPartsInside(w, around) && !unitSettled.some((file) => isUnitMessage(w, file)));
  const engraved = engravedLines(importMessages);
  const messages = shortMessages(importMessages.filter((w) => !isEngravedLines(w) && !isRoutine(w) && !isLeftLayer(w, notNeeded) && !isOtherHoles(w, holedElsewhere) && !isSplitParts(w, brokenElsewhere) && !isPartsInside(w, aroundElsewhere))).map(inApp);
  /** An answer imports its own drawings again. The others keep their parts, quantities and questions. */
  function answer(question: Question, files: string[], choices: typeof importChoices) {
    setImportChoices(choices);
    void importDrawings(files.flatMap((file) => sources.get(file) ?? []), choices, undefined, undefined, undefined, question);
  }
  function settleUnit(files: string[], mm: number, apply: boolean) {
    const choices = { ...importChoices };
    for (const file of files) choices[file] = amended(choiceFor(file), withSvgOrDxfUnit(file, undefined, mm));
    if (apply) { answer('sizes', files, choices); return; }
    // The size is right as it was read. The import has the answer, or it is asked again once another drawing is opened.
    setImportChoices(choices);
    setLibrary((now) => now && { ...now, imports: now.imports?.map((i) => (files.includes(i.file) ? { ...i, options: withSvgOrDxfUnit(i.file, i.options, mm),
      ...(i.chosen ? { chosen: withSvgOrDxfUnit(i.file, i.chosen, mm) } : {}) } : i)) });
  }
  /** Keep layers that are not cut, such as pockets and drilling, on their parts. */
  function keepLayers(question: Question, file: string, names: string[]) {
    const choice = choiceFor(file);
    answer(question, [file], { ...importChoices, [file]: amended(choice, { engraveLayers: [...new Set([...(choice?.engraveLayers ?? []), ...names])] }) });
  }
  const engravesOpen = (file: string) => !!importChoices[file]?.engraveLayers?.includes('open');
  const withOpenLines = failures.filter((f) => hasOpenLines(f) && !engravesOpen(f.file) && sources.has(f.file));
  function engraveOpenLines() {
    const choices = { ...importChoices };
    for (const { file } of withOpenLines) choices[file] = amended(choices[file], { engraveLayers: [...(choices[file]?.engraveLayers ?? []), 'open'] });
    answer('marks', withOpenLines.map(({ file }) => file), choices);
  }
  const marksAtHand = marks.filter(({ file }) => atHand(file));
  function engraveMarks() {
    const choices = { ...importChoices };
    for (const { file, texts, lines } of marksAtHand) {
      const choice = choiceFor(file);
      choices[file] = amended(choice, { engraveLayers: [...new Set([...(choice?.engraveLayers ?? []),
        ...(texts ? ['text'] : []), ...(lines ? ['open'] : [])])] });
    }
    answer('marks', marksAtHand.map(({ file }) => file), choices);
  }
  /** Only the drawings of the last import have their layers listed below. */
  const inside = useMemo(() => partsInHoles((library?.parts ?? []).filter((p) => holed.some(({ file }) => file === drawingName(p)))), [library, holed.length]);
  const isBelow = (file: string) => importInventory.some((i) => i.file === file) && atHand(file);
  const otherwise = () => <small class="hint">For other choices, now or later, open the drawing again and use Layers and colours.</small>;
  /** Open the layer choices only when a file needs one: no units in it, or nothing taken from it. */
  const needsChoices = (file: string, report: NonNullable<Library['imports']>[number]['report']) =>
    (!!report.units && !report.units.declared) || !library?.parts.some((p) => drawingName(p) === file);
  const canRun = !!library && request.parts.length > 0 && request.sheets.length > 0 && !busy && !checking && commonValid && leadValid && !quantityError && !differences;
  const searchTimedOut = error && /allow more time|within \d+/i.test(error);
  const only = request.sheets.length === 1 ? request.sheets[0] : null;
  // A remnant from a drawing in pixels has a size like 264.583333 mm.
  const sizeOf = (s: RequestSheet) => { const [w, h] = [s.width_mm, s.height_mm].map((mm) => Math.round(mm * 100) / 100); return `${lengthText(w, unit)} × ${withUnit(h, unit)}`; };
  const tooLarge = only ? `Larger than the ${sizeOf(only)} sheet` : 'Larger than every sheet';
  const turned = turnedSheets(request.parts, request.sheets);
  const workers = chosenWorkers ?? defaultWorkers(request, cores);
  const actualWorkers = library ? workersFor(library, request, workers) : workers;
  const totalCopies = copyCount(request.parts);
  // A smaller manual quantity must not let a larger linked order move onto one board.
  const otherCopies = useMemo(() => boards.reduce((sum, b) =>
    sum + copyCount(b.request.parts) + copyCount(b.failed?.asked ?? []), 0), [boards]);
  const tooManyToJoin = Math.max(totalCopies + copyCount(failed.asked) + otherCopies, review?.ordered ?? 0) > MAX_COPIES;
  const forSheets = !only ? `${request.sheets.length} sheet sizes` : only.count === 1 ? `one ${sizeOf(only)} sheet` : `${sizeOf(only)} sheets`;
  const allPresets = [...customPresets, ...PRESETS];
  /** In inch mode, a message from the engine that gives a length in millimetres. */
  const inMm = (text: string | null | undefined) => unit === 'in' && !!text && /\d\s*mm\b/.test(text);
  const engineNote = () => <p class="hint engine-units">Lengths in the engine’s messages are in millimetres (1 in = 25.4 mm).</p>;

  return (
    <div class="app">
      <header>
        <h1>Nestbolt</h1>
        <fieldset class="job-fields" aria-label="Project controls" disabled={!!busy || checking}>
        <input class="name" aria-label="Project name" value={name} onInput={(e) => setName((e.target as HTMLInputElement).value)} />
        <button onClick={guarded(async () => {
          await saveProject(project()).catch((e) => { throw new Error(`This browser could not save the project (${messageOf(e)}). Use Project ZIP to keep it.`); });
          setProjects(await listProjects());
        })}>Save</button>
        <select aria-label="Open saved project" value="" onChange={(e) => {
          const n = e.currentTarget.value;
          if (n) void openProject(() => loadProject(n));
        }}>
          <option value="">Open saved…</option>
          {projects.map((p) => <option key={p.name} value={p.name} {...NAME}>{p.name}</option>)}
        </select>
        <button onClick={guarded(async () => { await deleteProject(name); setProjects(await listProjects()); })} disabled={!projects.some((p) => p.name === name)}>Delete</button>
        <button disabled={!!zipDownload} onClick={() => saveZip(true)}>Project ZIP</button>
        <button onClick={() => zipInput.current?.click()}>Open ZIP</button>
        <input ref={zipInput} type="file" accept=".zip" hidden onChange={(e) => {
          const file = e.currentTarget.files?.[0];
          e.currentTarget.value = '';
          if (file) void openProject(() => readProjectZip(file));
        }} />
        <button onClick={() => open({ version: 1, name: UNTITLED, library: null, request: emptyRequest(), result: null, savedAt: '' })}>New</button>
        </fieldset>
      </header>
      <p class="privacy">
        {language === 'zh' ? <TranslationNote /> : null}
        <span>Free, open-source sheet nesting. Everything runs in this browser. Files are never uploaded.</span>
        <span class="links">
          <a href="https://github.com/skulitom/Nestbolt/blob/main/docs/PRIVACY.md" target="_blank" rel="noreferrer">Privacy</a>
          <a href="https://github.com/skulitom/Nestbolt" target="_blank" rel="noreferrer">Source code</a>
          {offlineUrl && !host ? <a href={offlineUrl} target="_blank" rel="noreferrer"
            title="Open the HTML file in Chrome, Edge or Firefox. To take this job too, save a Project ZIP and use Open ZIP in the offline app.">Download offline app (HTML)</a> : null}
        </span>
      </p>
      <main>
        <aside>
          <fieldset class="job-fields" aria-label="Job settings" disabled={!!busy}>
          <section aria-labelledby="parts-title">
            <h2 id="parts-title">Parts</h2>
            {host && !library?.lightburn ? <p class="hint">In {host.product}, use <strong>Send Design to Web Tool</strong> to put your selection in Parts.
              After nesting, use the sheet’s <strong>SVG</strong> button to return it to your open project (enable <strong>Keep the file's coordinates</strong> to keep the sheet positions).</p> : null}
            <DrawingPicker key={opened} dropping={dropping} busy={!!busy || checking} library={library} pending={pendingOrder} onFiles={onFiles} />
            {pendingOrder ? <div class="order-start" role="status">
              <strong {...NAME}>{pendingOrder.name}</strong>
              <span>Add the drawings to review this order.</span>
              <button type="button" class="link" onClick={() => setPendingOrder(null)}>Remove order</button>
            </div> : review ? <div class="order-start">
              <button type="button" disabled={!!busy || checking} onClick={() => setOrderView('check')}>Order check</button>
              <span class={differences ? 'error' : 'hint'}>{differences ? 'Order differs' : `${review.ordered} ordered · ${review.cut} cut · ${review.toCut} to cut`}</span>
              <button type="button" class="link" disabled={!!busy || checking} onClick={() => setOrderView('import')}>Revise order</button>
            </div> : request.parts.length ? <div class="order-start">
              <button type="button" disabled={!!busy || checking} onClick={() => setOrderView('import')}>Import order</button>
              <span class="hint">Drop a CSV or paste quantities from Excel.</span>
            </div> : null}
            {!library && examples.length ? (
              <div class="examples">
                <p>Or try an example:</p>
                {examples.map((e) => (
                  <button key={e.id} class="example" onClick={() => tryExample(e)} disabled={!!busy} title={e.summary}
                    aria-label={`Try an example: ${e.title}`}>
                    <strong>{e.title[0].toUpperCase() + e.title.slice(1)}</strong><small>{e.summary}</small>
                  </button>
                ))}
              </div>
            ) : null}
            {board ? <div class="boards" role="group" aria-label="Boards">
              {[{ ...board, result }, ...boards].sort((a, b) => a.at - b.at).map((b) => {
                const n = b.result?.validation.valid ? usedSheets(b.result.layout).sheets.length : 0;
                return <button key={b.label} type="button" {...NAME} aria-pressed={b.label === board.label} disabled={!!busy || checking}
                  onClick={() => { const next = boards.find((o) => o.label === b.label); if (next) switchBoard(next); }}>
                  {b.label}<small>{n ? `${n} ${n === 1 ? 'sheet' : 'sheets'}` : 'not nested yet'}</small></button>;
              })}
              <p class="hint">Each board has its own parts, sheets, settings and result. <button type="button" class="link" disabled={!!busy || checking || !!joinError || !!otherError || tooManyToJoin} onClick={join}>Put all parts together again</button>{oneWay ? ' Then they stay one job: a sheet is already cut with parts of several layers.' : ''}</p>
              {tooManyToJoin ? <p class="hint">Keep the boards separate. Together they exceed the limit of 10,000 copies per board.</p> : null}
              {otherError ? <p class="error">Check quantities on board {otherError.label} before putting the boards together.</p> : null}
            </div> : null}
            {library?.lightburn ? <details open class="import-channels">
              <summary>LightBurn layers — preserved</summary>
              <p class="hint">Groups stay together. Preview shows the space each unit occupies; exported projects retain editable artwork and settings.</p>
              <table class="lightburn-layers"><thead><tr><th>Layer</th><th>Mode</th><th>Output</th><th>Kerf ({unit})</th></tr></thead>
                <tbody>{library.lightburn.layers.map(l => <tr key={`${l.image}-${l.index}`}>
                  <td>{l.image ? 'Image' : 'Layer'} {l.index}{l.name ? `: ${l.name}` : ''}</td><td {...(l.mode ? NAME : {})}>{l.mode || (l.image ? 'Image' : '—')}</td><td>{l.output ? 'On' : 'Off'}</td><td>{lengthText(l.kerf_mm, unit)}</td>
                </tr>)}</tbody></table>
              <label><input type="checkbox" checked={lightburnOutline} onChange={e => setLightburnOutline((e.target as HTMLInputElement).checked)} />Include sheet outline on T1</label>
            </details> : null}
            {batches.flatMap((batch) => sizeQuestions(sizes.filter((s) => batch.some((f) => f.name === s.file)))).map(({ ask: s, files }) => <div key={s.file} class="guessed-size" role="group" aria-label={`Size of ${s.file}`}>
              <p>{files.length > 1 ? `${files.length} drawings do not say ${s.svg ? 'how big they are' : 'their units'}. ` : `${s.file} does not say ${s.svg ? 'how big it is' : 'its units'}. `}
                {s.svg && s.likely ? `${files.length > 1 ? 'They look' : 'It looks'} like ${files.length > 1 ? '' : 'an '}Adobe Illustrator drawing${files.length > 1 ? 's' : ''}, which most programs read too small. ` : ''}
                How long is the largest part{files.length > 1 ? ` in ${s.file}` : ''}?</p>
              <div class="choices">
                <button disabled={!!busy} onClick={() => settleUnit(files, s.unit, false)}>{withUnit(s.mm, unit, 1)}</button>
                <button disabled={!!busy} onClick={() => settleUnit(files, s.otherUnit, true)}>{withUnit(s.otherMm, unit, 1)}</button>
                <small class="hint">{s.svg ? `${withUnit(s.otherMm, unit, 1)} if it comes from Illustrator.` : `${withUnit(s.otherMm, unit, 1)} if it was drawn in inches.`}</small>
              </div>
            </div>)}
            {lostParts.map((lost) => <div key={lost.file} class="left-out" role="group" aria-label={`Parts left out of ${lost.file}`}>
              <p><strong>{leftOutText(lost)} {lost.parts.length === 1 ? 'was' : 'were'} left out.</strong> {lost.parts.length === 1 ? 'Its outline crosses or touches itself' : 'Their outlines cross or touch themselves'}. Correct {lost.parts.length === 1 ? 'it' : 'them'} in the drawing and open it again. The first place found{lost.parts.length === 1 ? '' : ' in each'}:</p>
              <ul>{lost.parts.slice(0, 8).map((p) => <li>{leftOutPart(lost.file, p, unit)}</li>)}</ul>
              {lost.parts.length > 8 ? <details><summary>And {lost.parts.length - 8} more</summary>
                <ul>{lost.parts.slice(8).map((p) => <li>{leftOutPart(lost.file, p, unit)}</li>)}</ul></details> : null}
            </div>)}
            {older.map((n) => <div key={`${n.file} ${n.board}`} class="left-out" role="group" aria-label={`Changes in ${n.file}`}>
              <p><strong>{!board ? `The parts of board ${n.board} do` : `${n.board === board.label ? 'This board' : `Board ${n.board}`} does`} not match {n.file} as imported last.</strong> In
                that drawing, {changesText(n, unit)}. {!board ? 'Open it once more to bring them up to date.' : `Open it ${n.board === board.label ? 'here' : 'there'} too.`}</p>
            </div>)}
            {holed.map(({ file, holes, layers, shared }) => {
              const one = holes === 1;
              const own = layers.filter((name) => !shared.includes(name));
              return <div key={file} class="engrave" role="group" aria-label={`Holes from other layers in ${file}`}>
                <p>{one ? 'One shape' : `${holes} shapes`} in {file} {one ? 'is' : 'are'} cut out of a part drawn on another layer, since no layer name settles what is cut. {one ? 'Is it a hole' : 'Are they holes'}, or engraving or a pocket to keep on the part?</p>
                <ul class="left-layers">{atHand(file) ? own.slice(0, 8).map((name) => <li key={name}>
                  <button disabled={!!busy} onClick={() => keepLayers('holes', file, [name])}>Keep {name} on the part</button></li>) : null}
                  <li><button disabled={!!busy} onClick={() => settle('holes', file)}>Cut {one ? 'it' : 'them'} out</button></li></ul>
                {shared.length ? <p class="hint">Parts are drawn on {shared.slice(0, 8).join(', ')}{shared.length > 8 ? ` and ${shared.length - 8} more` : ''} too. To keep engraving from there, give it a layer of its own in the drawing.</p> : null}
                {own.length && atHand(file) && inside.some((p) => drawingName(p) === file && request.parts.some((q) => q.id === p.id)) ? <p class="hint">A part on the list that lies inside such a shape becomes a hole when you keep the shape.</p> : null}
                {own.length > 8 && isBelow(file) ? <p class="hint">And {own.length - 8} more under Layers and colours, below.</p> : null}
                {isBelow(file) ? <small class="hint">If the parts are drawn inside a frame, choose the layers to cut under Layers and colours, below.</small> : otherwise()}
              </div>;
            })}
            {broken.map(({ file, colors, alone }) => {
              const outlines = colors.reduce((n, c) => n + c.outlines, 0), one = outlines === 1;
              const own = colors.filter((c) => !c.shared), shared = colors.filter((c) => c.shared);
              return <div key={file} class="engrave" role="group" aria-label={`Outlines in another colour in ${file}`}>
                <p>{one ? 'One outline' : `${outlines} outlines`} in {file} {one ? 'is' : 'are'} cut out of a part drawn in another colour, and the shapes inside became separate parts. {one ? 'Is it' : 'Are they'} marking or engraving to keep on the part?</p>
                <ul class="left-layers">{atHand(file) ? own.slice(0, 8).map((c) => <li key={c.color}>
                  <button disabled={!!busy} onClick={() => keepLayers('colours', file, [c.color])}><span class="swatch" style={{ background: c.rgb }} /> <span>Keep {c.color} on the part</span></button>
                  {c.holes ? <small class="hint"> {c.holes === 1 ? 'One other hole' : `${c.holes} other holes`} in this colour would not be cut either.</small> : null}</li>) : null}
                  {atHand(file) && alone && own.some((c) => c.holes) ? <li><button disabled={!!busy} onClick={() => keepLayers('colours', file, [AROUND_HOLES])}>Keep only {one ? 'the outline' : 'the outlines'} on the part</button></li> : null}
                  <li><button disabled={!!busy} onClick={() => settle('colours', file)}>Cut {one ? 'it' : 'them'} out</button></li></ul>
                {shared.length ? <p class="hint">Keeping all that is {shared.slice(0, 8).map((c) => c.color).join(', ')}{shared.length > 8 ? ` and ${shared.length - 8} more` : ''} could take a part or a piece of an outline along. To keep marking in that colour, give it a layer of its own in the drawing.</p> : null}
                {own.length > 8 && isBelow(file) ? <p class="hint">And {own.length - 8} more colour{own.length === 9 ? '' : 's'} under Layers and colours, below.</p> : null}
                {isBelow(file) ? <small class="hint">If the parts are drawn inside a frame, choose the colours to cut under Layers and colours, below.</small> : otherwise()}
              </div>;
            })}
            {/* After what a colour or layer settles, since keeping these outlines takes those too. */}
            {around.filter(({ file }) => ![...broken, ...holed].some((q) => q.file === file)).map(({ file, outlines, parts, taken }) => {
              const one = parts.length === 1, number = (id: string) => id.slice(id.lastIndexOf('-'));
              const meant = new Set(parts.map(number)), listed = new Set(request.parts.map((p) => p.id));
              const ids = (library?.parts ?? []).filter((p) => meant.has(number(p.id)) && listed.has(p.id) && drawingName(p) === file).map((p) => p.id);
              return <div key={file} class="engrave" role="group" aria-label={`Shapes inside other parts in ${file}`}>
                <p>{one ? 'One shape' : `${parts.length} shapes`} in {file} {one ? 'lies' : 'lie'} inside {outlines === 1 ? 'a hole of another part' : 'holes of other parts'}, so {one ? 'it is' : 'they are'} on the list as {one ? 'a part of its own' : 'parts of their own'}. {one ? 'Is it a part' : 'Are they parts'}, or {outlines === 1 ? 'is the outline' : `are the ${outlines} outlines`} around {one ? 'it' : 'them'} marking, engraving or a countersink?</p>
                {ids.length ? <p class="hint">On the list: {ids.slice(0, 8).join(', ')}{ids.length > 8 ? ` and ${ids.length - 8} more` : ''}.</p> : null}
                <ul class="left-layers">{atHand(file) ? <li><button disabled={!!busy} onClick={() => keepLayers('around', file, [AROUND_HOLES])}>{taken > 1 ? `Keep all ${taken} outlines on their parts` : 'Keep the outline on the part'}</button></li> : null}
                  <li><button disabled={!!busy} onClick={() => settle('around', file)}>{one ? 'It is a part' : 'They are parts'}</button></li></ul>
                {taken > 1 ? <p class="hint">The answer is for the whole drawing. If only some of the outlines are marking, give the marking a layer or colour of its own in the drawing.</p> : null}
                <small class="hint">An outline that you keep is engraved, and what lies inside is cut out as holes. </small>
                <small class="hint">If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut. </small>{isBelow(file) ? null : otherwise()}
              </div>;
            })}
            {leftOut.map(({ file, layers }) => <div key={file} class="engrave" role="group" aria-label={`Other layers in ${file}`}>
              <p>{layers.length === 1 ? 'One layer' : `${layers.length} layers`} in {file} {layers.length === 1 ? 'is' : 'are'} not cut, and will be missing from {missingFrom(file)}. Keep pockets, drilling and engraving:</p>
              <ul class="left-layers">{layers.slice(0, 8).map(({ name, count }) => <li key={name}>
                {atHand(file) ? <button disabled={!!busy} onClick={() => keepLayers('layers', file, [name])}>Keep {name}</button> : <span {...NAME}>{name}</span>} <small class="hint">{count} {count === 1 ? 'shape' : 'shapes'}</small></li>)}
                <li><button disabled={!!busy} onClick={() => settle('layers', file)}>Not needed</button></li></ul>
              {layers.length > 8 && isBelow(file) ? <p class="hint">And {layers.length - 8} more under Layers and colours, below.</p> : null}
              {atHand(file) ? <small class="hint">A kept layer moves with its part and stays a layer of its own. </small> : null}{isBelow(file) ? null : otherwise()}
            </div>)}
            {marks.length ? <div class="engrave" role="group" aria-label="Engraving">
              {marks.map((u) => <p key={u.file}>{describe(u)} in {u.file} {u.texts + u.lines === 1 ? 'is' : 'are'} not cut, and will be missing from {missingFrom(u.file)}.</p>)}
              {marksAtHand.length
                ? <><button disabled={!!busy} onClick={engraveMarks}>Engrave {marksAtHand.reduce((n, u) => n + u.texts + u.lines, 0) === 1 ? 'it' : 'them'}</button>
                  <small class="hint"> on layers of their own. Text becomes plain single lines. Text that Nestbolt cannot draw, such as Chinese, stays text. From an SVG drawing it is then missing in the DXF files: convert it to paths first.</small></>
                : <small class="hint">To engrave them, open the drawing again.</small>}
            </div> : null}
            {!board && layers.length ? <div class="split" role="group" aria-label="Boards">
              <p>The parts are drawn on {layers.length} layers: {layers.map((l) => `${l.layer} (${l.parts})`).join(', ')}. Are they different boards, such as 18 mm and 6 mm?</p>
              <button type="button" disabled={!!busy || mixed.length > 0} onClick={split}>Nest each layer on its own sheets</button>
              {mixed.length ? <small class="hint"> {mixed.join(', ')} {mixed.length === 1 ? 'is' : 'are'} already cut with parts of several layers, so they stay one job.</small> : null}
              {holed.length || broken.length || leftOut.length || marks.length ? <small class="hint"> Keep pockets and engraving first.</small> : null}
            </div> : null}
            {engraved || messages.length ? <ul class="warnings">{engraved ? <li>{engraved}</li> : null}{messages.slice(0, 5).map((w) => <li>{w}</li>)}</ul> : null}
            {library?.warnings.some((w) => inMm(w)) ? engineNote() : null}
            {importMessages.length > 5 || messages.length !== importMessages.length ? <details><summary>Show all import messages ({importMessages.length})</summary>
              <ul class="warnings">{importMessages.map((w) => <li>{inApp(w)}</li>)}</ul></details> : null}
            {request.parts.length ? <table class="parts">
              <thead><tr><th></th><th>Part</th><th>Qty</th><th>Rotation</th><th title="Lets the nest turn a part over. Only for parts whose two faces are alike; for a right side to a left one, use Add mirrored copy.">Mirror</th>{request.mode === 'fill_priority' ? <th>Priority</th> : null}<th></th></tr></thead>
              <tbody>
                {request.parts.map((p, i) => {
                  const lp = part(p.id);
                  const placed = copies.get(p.id);
                  const name = label(p.id);
                  return (
                    <tr key={p.id}>
                      <td>{lp ? <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} /> : null}</td>
                      <td title={lp?.source} {...NAME}>
                        {placed && !busy ? <button type="button" class="link show-part" aria-current={chosen?.part_id === p.id}
                          aria-label={`Show ${name} on sheet`} title={`Show ${name} on sheet`}
                          onClick={() => showCopy(placed.find((q) => !locked.has(placementKey(q))) ?? placed[0])}><span {...NAME}>{name}</span></button> : name}
                        <small>{lp ? `${sizeText(lp)} · ${areaText(lp.area_mm2, unit)}` : ''}</small>
                        {lp && !library?.lightburn && !p.id.endsWith('-mirrored') && !request.parts.some((q) => q.id === mirroredId(p.id))
                          ? <button class="link" disabled={!!busy} aria-label={`Add the mirror image of ${p.id}`}
                              title="Its mirror image becomes another part, such as the right side to a left one" onClick={() => addMirrored(p.id)}>Add mirrored copy</button> : null}
                        {lp && fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}</td>
                      <td><NumberInput min={1} max={MAX_COPIES} value={p.quantity} aria-label={`Quantity of ${p.id}`}
                        aria-invalid={!!quantityIssue(p.quantity, heldCounts.get(p.id))}
                        toValue={Number} onValue={(v) => updatePart(i, { quantity: v })} /></td>
                      <td><select aria-label={`Rotations of ${p.id}`} value={rotationLabel(p.rotations)}
                        onChange={(e) => updatePart(i, { rotations: ROTATIONS.find((o) => o.label === (e.target as HTMLSelectElement).value)!.value })}>
                        {/* The value stays when a browser translates the words. */}
                        {ROTATIONS.map((o) => <option key={o.label} value={o.label}>{o.label}</option>)}
                      </select></td>
                      <td><input type="checkbox" checked={p.allow_mirror} aria-label={`Allow mirroring ${p.id}`}
                        onChange={(e) => updatePart(i, { allow_mirror: (e.target as HTMLInputElement).checked })} /></td>
                      {request.mode === 'fill_priority' ? <td><NumberInput min={0} value={p.priority} aria-label={`Priority of ${p.id}`}
                        toValue={(t) => Number(t)} onValue={(v) => updatePart(i, { priority: v })} /></td> : null}
                      <td class="row-actions">
                        <button class="icon" aria-label={`Remove ${p.id}`} disabled={heldCounts.has(p.id)}
                          title={heldCounts.has(p.id) ? 'This part is locked or already cut.' : undefined}
                          onClick={() => update({ parts: request.parts.filter((_, j) => j !== i) })}>×</button></td>
                    </tr>
                  );
                })}
              </tbody>
            </table> : null}
            {request.parts.some((p) => isGrain(p.rotations)) ? <p class="hint">Grain: turn each part so that its grain runs the way it does on your sheets, as you enter them. 0/180° keeps a part as it is drawn; 90/270° turns it a quarter.</p> : null}
            {busy === 'Importing…' && !request.parts.length
              ? <div class="parts-loading" aria-hidden="true">{[0, 1, 2].map((k) => <div key={k} class="skeleton line" />)}</div>
              : null}
            {!library?.lightburn ? <div class="import-options">
              <label><input type="checkbox" checked={closeGaps} disabled={!!busy}
                onChange={(e) => setCloseGaps((e.target as HTMLInputElement).checked)} /> Close larger gaps</label>
              {closeGaps ? <label>Close gaps up to ({unit})<LengthInput limits={LIMITS.gap} unit={unit}
                mm={gapLimit} disabled={!!busy} onMm={setGapLimit} aria-describedby={unit === 'in' ? 'gap-limit-mm' : undefined} /></label> : null}
              {closeGaps && unit === 'in' ? <small class="hint" id="gap-limit-mm">= {withUnit(gapLimit, 'mm')}</small> : null}
              <p class="hint">Gaps up to {withUnit(0.005, unit)} join automatically. Larger repairs are listed with their positions.</p>
              {importInventory.map(({ file, report, options }) => <details open={needsChoices(file, report)} key={file} class="import-channels">
                <summary>Layers and colours — {file}{(report.layers?.length ?? 0) > 1 || (report.colors?.length ?? 0) > 1
                  ? ` (${report.layers?.length ?? 0} layer${report.layers?.length === 1 ? '' : 's'}, ${report.colors?.length ?? 0} colour${report.colors?.length === 1 ? '' : 's'})` : ''}</summary>
                {report.units && !report.units.declared && /\.svg$/i.test(file) ? <label>SVG units per inch — {file}
                  <select value={importChoices[file]?.svgUnitMm ?? PIXEL_MM} disabled={!!busy}
                    onChange={(e) => setImportChoices((current) => ({ ...current, [file]: amended(current[file], { svgUnitMm: num(e) }) }))}>
                    <option value={PIXEL_MM}>96 (most programs)</option><option value={ILLUSTRATOR_MM}>72 (Adobe Illustrator)</option><option value={1}>25.4 (1 unit = 1 mm)</option>
                  </select></label> : report.units && !report.units.declared ? <label>DXF units when missing — {file}
                  <select value={importChoices[file]?.dxfUnitMm ?? 1} disabled={!!busy}
                    onChange={(e) => setImportChoices((current) => ({ ...current, [file]: amended(current[file], { dxfUnitMm: num(e) }) }))}>
                    <option value={1}>Millimetres</option><option value={25.4}>Inches</option><option value={10}>Centimetres</option>
                  </select></label> : report.units ? <p class="hint">File units: {report.units.mm_per_unit} mm per drawing unit.</p> : null}
                {report.cleanup ? <p class="hint">Cleanup: {report.cleanup.duplicate_segments_removed} duplicate segments removed; {report.cleanup.zero_length_segments_removed} zero-length segments removed; {report.cleanup.overlapping_segments_merged} collinear overlaps merged.</p> : null}
                <p class="hint">Automatic selection prefers cut, outline and profile layers. Tick a choice to set a filter; layer and colour filters apply together. Counts include ignored entities.</p>
                {(['layers', 'colors'] as const).map((kind) => <fieldset>
                  <legend>{kind === 'layers' ? 'Cut layers' : 'Cut colours'}{importChoices[file]?.[kind] === undefined ? ' (automatic)' : ''}</legend>
                  {(report[kind] ?? []).map((entry) => <label key={entry.name} {...NAME}>
                    <input type="checkbox" disabled={!!busy} aria-label={`${kind === 'layers' ? 'Layer' : 'Colour'} ${entry.name} in ${file}`}
                      checked={importChoices[file]?.[kind]?.includes(entry.name) ?? entry.selected_entities > 0}
                      onChange={(e) => {
                        const checked = (e.target as HTMLInputElement).checked;
                        const before = importChoices[file]?.[kind] ?? (report[kind] ?? []).filter((c) => c.selected_entities > 0).map((c) => c.name);
                        const values = checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                        const engraveLayers = checked
                          ? importChoices[file]?.engraveLayers?.filter((v) => v !== entry.name) : importChoices[file]?.engraveLayers;
                        const others = (importChoices[file]?.layers ? importChoices[file].unticked ?? [] : []).filter((v) => v.toLowerCase() !== entry.name.toLowerCase());
                        setImportChoices((current) => ({ ...current, [file]: amended(current[file], { [kind]: values, engraveLayers,
                          ...(kind === 'layers' ? { unticked: checked ? others : [...others, entry.name] } : {}) }) }));
                      }} /> {entry.name} <small>{entry.entities} entities · {entry.selected_entities} selected outlines/paths</small>
                  </label>)}
                </fieldset>)}
                <fieldset>
                  <legend>Sheet outline layers{importChoices[file]?.sheetLayers === undefined ? ' (automatic SHEET)' : ''}</legend>
                  {(report.layers ?? []).filter((entry) => entry.geometry_entities > 0).map((entry) => <label key={entry.name} {...NAME}>
                    <input type="checkbox" disabled={!!busy} aria-label={`Sheet layer ${entry.name} in ${file}`}
                      checked={importChoices[file]?.sheetLayers?.includes(entry.name) ?? entry.name.toUpperCase() === 'SHEET'}
                      onChange={(e) => {
                        const before = importChoices[file]?.sheetLayers ?? (report.layers ?? []).filter((l) => l.name.toUpperCase() === 'SHEET').map((l) => l.name);
                        const values = (e.target as HTMLInputElement).checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                        setImportChoices((current) => ({ ...current, [file]: amended(current[file], { sheetLayers: values, engraveLayers: current[file]?.engraveLayers?.filter((v) => !values.includes(v)) }) }));
                      }} /> {entry.name}
                  </label>)}
                </fieldset>
                {engravable(report, importChoices[file]?.engraveLayers, options?.engraveLayers).length ? <fieldset>
                  <legend>Engraving, pockets and drilling</legend>
                  <p class="hint">Lines and text on a ticked layer or in a ticked colour are not cut. They move with their part and get a layer of their own in the DXF files. Text is drawn as single lines. Text that Nestbolt cannot draw, such as Chinese, stays text. From an SVG drawing it is then missing in the DXF files: convert it to paths first.</p>
                  {engravable(report, importChoices[file]?.engraveLayers, options?.engraveLayers).map(({ name, kind }) => <label key={`${kind} ${name}`} {...(kind === 'layer' || kind === 'colour' ? NAME : {})}>
                    <input type="checkbox" disabled={!!busy} aria-label={kind === 'text' ? `Engrave all text in ${file}` : kind === 'open' ? `Engrave open lines in ${file}` : kind === 'around' ? `Engrave outlines around holes in ${file}` : `Engraving ${kind} ${name} in ${file}`}
                      checked={importChoices[file]?.engraveLayers?.includes(name) ?? false}
                      onChange={(e) => {
                        const checked = (e.target as HTMLInputElement).checked;
                        setImportChoices((current) => {
                          const choice = current[file];
                          const others = (list?: string[]) => list?.filter((v) => v !== name);
                          return { ...current, [file]: amended(choice, {
                            engraveLayers: checked ? [...(others(choice?.engraveLayers) ?? []), name] : others(choice?.engraveLayers),
                            // One layer has one use.
                            ...(checked ? { layers: others(choice?.layers)?.length ? others(choice?.layers) : undefined, colors: others(choice?.colors)?.length ? others(choice?.colors) : undefined, sheetLayers: others(choice?.sheetLayers) } : {}) }) };
                        });
                      }} /> {kind === 'text' ? 'All text' : kind === 'open' ? 'Open lines on parts' : kind === 'around' ? 'Outlines around holes' : name}
                  </label>)}
                </fieldset> : null}
                <button disabled={!!busy} onClick={() => setImportChoices((current) => ({ ...current, [file]: { dxfUnitMm: current[file]?.dxfUnitMm, svgUnitMm: current[file]?.svgUnitMm } }))}>Use automatic selection for {file}</button>
              </details>)}
              {lastFiles.length ? <button disabled={!!busy} onClick={() => importDrawings(lastFiles)}>Apply import options</button> : null}
            </div> : null}
          </section>
          <section aria-labelledby="sheets-title" ref={sheetBox}>
            <div class="section-head">
              <h2 id="sheets-title">Sheets</h2>
              <div class="units" role="radiogroup" aria-label="Units" title="Lengths are shown and typed in this unit. Files, projects and exports stay in millimetres.">
                {(['mm', 'in'] as const).map((u) => <label key={u}>
                  <input type="radio" name="units" value={u} checked={unit === u} onChange={() => chooseUnit(u)} />{u}
                </label>)}
              </div>
            </div>
            {sheetMessages.length ? <ul class="sheet-messages">{sheetMessages.map((message) => <li>{typeof message === 'string' ? message : message(unit)}</li>)}</ul> : null}
            {sheetMessages.some((m) => typeof m === 'string' && inMm(m)) ? engineNote() : null}
            {request.sheets.map((s, i) => (
              <fieldset key={`${opened} ${i}`} class="sheet-row">
                <legend>Sheet size {i + 1}</legend>
                <label>Width <LengthInput limits={LIMITS.sheet} unit={unit} mm={s.width_mm} onMm={(v) => updateSheet(i, { width_mm: v })} /> {unit}</label>
                <label>Height <LengthInput limits={LIMITS.sheet} unit={unit} mm={s.height_mm} onMm={(v) => updateSheet(i, { height_mm: v })} /> {unit}</label>
                {turned.includes(i) ? <div class="turned-sheet" role="note">Another sheet {s.width_mm > s.height_mm ? 'stands upright and this one lies flat' : 'lies flat and this one stands upright'}. If the grain runs along the long side of both, parts would be cut across it here.{' '}
                  <button type="button" disabled={!!busy} onClick={() => updateSheet(i, quarterTurn(s))}>Turn it to {lengthText(s.height_mm, unit)} × {withUnit(s.width_mm, unit)}</button></div> : null}
                <label>Count <NumberInput min={1} placeholder="∞" value={s.count ?? null}
                  toValue={(t) => t ? Math.max(1, Number(t)) : null} onValue={(v) => updateSheet(i, { count: v, ...(v ? {} : { use_first: undefined }) })} /></label>
                {request.sheets.length > 1 || s.use_first ? <label title="Fill these sheets before the others, for example to use up a leftover. Without it, the search uses the least material overall.">
                  <input type="checkbox" checked={!!s.use_first} disabled={!!busy} aria-label={`Use sheet size ${i + 1} first`}
                    onChange={(e) => updateSheet(i, (e.target as HTMLInputElement).checked ? { use_first: true, count: s.count ?? 1 } : { use_first: undefined })} /> Use first</label> : null}
                <label>Margin <LengthInput limits={LIMITS.margin} unit={unit} mm={s.margins_mm.left}
                  onMm={(m) => updateSheet(i, { margins_mm: { left: m, right: m, top: m, bottom: m } })} /> {unit}</label>
                {!s.outline_mm?.length && s.margins_mm.left > 0 && request.edge_spacing_mm > 0
                  ? <span class="hint">Parts stay {withUnit(s.margins_mm.left + request.edge_spacing_mm, unit)} from the sheet edge: this margin plus Edge spacing.</span> : null}
                {s.outline_mm?.length && s.margins_mm.left > request.edge_spacing_mm
                  ? <span class="hint">Margin counts from the rectangle around this outline. Edge spacing keeps parts off the outline itself.</span> : null}
                {s.outline_mm?.length ? (
                  <span class="remnant">Remnant outline
                    <button class="icon" aria-label={`Use the full rectangle for sheet size ${i + 1}`}
                      onClick={() => updateSheet(i, { outline_mm: [], outline_tolerance_mm: 0, from_import: undefined })}>×</button></span>
                ) : (
                  <label class="remnant">Remnant outline <input type="file" accept=".svg,.dxf" aria-label={`Remnant outline for sheet size ${i + 1}`}
                    disabled={!!busy} onChange={(e) => onRemnant(i, (e.target as HTMLInputElement).files)} /></label>
                )}
                {library?.sheet_outlines?.length ? <label>Imported sheet outline
                  <select aria-label={`Imported sheet outline for sheet size ${i + 1}`} value="" disabled={!!busy}
                    onChange={(e) => {
                      const outline = library.sheet_outlines?.find((s) => s.id === (e.target as HTMLSelectElement).value);
                      if (outline) useSheetOutline(i, outline);
                    }}>
                    <option value="">Choose an outline…</option>
                    {library.sheet_outlines.map((o) => <option value={o.id}>{o.id} — {lengthText(o.width_mm, unit)} × {lengthText(o.height_mm, unit)} {unit}</option>)}
                  </select></label> : null}
                <details>
                  <summary>Defects ({s.defects_mm.length})</summary>
                  {s.defects_mm.map((d, k) => {
                    const xs = d.outer.map((p) => p[0]); const ys = d.outer.map((p) => p[1]);
                    const at = (mm: number) => lengthText(mm, unit);
                    return <div key={k} class="defect-row">{`${at(Math.min(...xs))}, ${at(Math.min(...ys))} → ${at(Math.max(...xs))}, ${at(Math.max(...ys))} ${unit}`}
                      <button class="icon" aria-label="Remove defect" onClick={() => updateSheet(i, { defects_mm: s.defects_mm.filter((_, j) => j !== k) })}>×</button></div>;
                  })}
                  <p class="hint">Parts keep off a defect. Measure it from the bottom left corner of the sheet, as the preview shows it.</p>
                  <form key={unit} class="defect-form" onSubmit={(e) => {
                    e.preventDefault();
                    const f = new FormData(e.target as HTMLFormElement);
                    const [x, y, w, h] = ['x', 'y', 'w', 'h'].map((k) => Number(f.get(k)));
                    // Each corner is converted from the typed unit, so 1 + 2 in is exactly 76.2 mm.
                    const c = (v: number) => toMm(v, unit);
                    if (w > 0 && h > 0) updateSheet(i, { defects_mm: [...s.defects_mm, { outer: [[c(x), c(y)], [c(x + w), c(y)], [c(x + w), c(y + h)], [c(x), c(y + h)]], holes: [] }] });
                  }}>
                    {([['x', 'x, from left', 'From left'], ['y', 'y, from bottom', 'From bottom'], ['w', 'w, wide', 'Wide'], ['h', 'h, high', 'High']] as const).map(([k, title, text]) => <label key={k}>
                      {text} <input name={k} type="number" step="any" onWheel={keepOnWheel} aria-label={`Defect ${title}`} /> {unit}</label>)}
                    <button type="submit">Add defect</button>
                  </form>
                </details>
                <button type="button" disabled={!!busy} onClick={() => saveSheetAsPreset(s)} title="Save this sheet size in your browser">Save preset</button>
                {request.sheets.length > 1 ? <button class="icon" aria-label={`Remove sheet size ${i + 1}`} disabled={inUse.has(stockId(request.sheets, i))}
                  title={inUse.has(stockId(request.sheets, i)) ? 'A sheet that is already cut, or has locked parts, is of this size' : undefined}
                  onClick={() => {
                    const left = [...request.sheets.keys()].filter((j) => j !== i), sheets = left.map((j) => request.sheets[j]);
                    updatePricing(pricesWithout(pricing, request, sheets)); update({ sheets });
                    setKept((k) => k && restocked(k, request.sheets, left));
                  }}>×</button> : null}
              </fieldset>
            ))}
            <select aria-label="Add a sheet size" value="" onChange={(e) => {
              const chosen = (e.target as HTMLSelectElement).value;
              const last = request.sheets[request.sheets.length - 1];
              if (chosen === SAME_SIZE && last) update({ sheets: [...request.sheets, blankSheet(last.width_mm, last.height_mm, last.margins_mm.left)] });
              const preset = allPresets.find((p) => p.label === chosen);
              // A saved sheet has a margin of its own; the others take the one in use.
              if (preset) update({ sheets: [...request.sheets, blankSheet(preset.w, preset.h, customPresets.includes(preset) ? preset.margin : last?.margins_mm.left ?? preset.margin)] });
            }}>
              <option value="">Add sheet size…</option>
              {request.sheets.length ? <option value={SAME_SIZE}>Same size again: {lengthText(request.sheets[request.sheets.length - 1].width_mm, unit)} × {withUnit(request.sheets[request.sheets.length - 1].height_mm, unit)}</option> : null}
              {allPresets.map((p) => <option key={p.label} value={p.label}>{presetText(p, unit)}</option>)}
            </select>
          </section>
          <section aria-labelledby="settings-title">
            <h2 id="settings-title">Settings</h2>
            <div class="grid">
              <label>Part spacing <LengthInput limits={LIMITS.spacing} unit={unit} disabled={!!common} mm={common ? kerf : request.spacing_mm} onMm={(v) => update({ spacing_mm: v })} /> {unit}</label>
              <label>Edge spacing <LengthInput limits={LIMITS.spacing} unit={unit} mm={request.edge_spacing_mm} onMm={(v) => update({ edge_spacing_mm: v })} /> {unit}</label>
              <label>Goal <select value={request.mode} onChange={(e) => update({ mode: (e.target as HTMLSelectElement).value as Mode })}>
                <option value="all">Place every part</option>
                <option value="fill_area">Fill the sheets (most area)</option>
                <option value="fill_priority">Fill by priority</option>
              </select></label>
              <label>Time <NumberInput min={1} max={300} value={seconds} toValue={(t) => Math.min(300, Math.max(1, Number(t)))} onValue={setSeconds} /> s</label>
            </div>
            {request.mode === 'fill_priority' ? <p class="hint">Parts with a higher number go first. The others fill the space that is left.{request.sheets.some((s) => s.count == null) ? ' Set Count under Sheets, or they go on more sheets too.' : ''}</p> : null}
            {!common && library && !library.lightburn ? <p class="hint">Beam or bit width: parts are cut as drawn. Without an offset for it in your laser or CAM program they come out a little smaller, so set that there, and keep the spacing wider than the cut.</p> : null}
            {request.parts.length === 1 ? <p class="fill-count-action">
              <button type="button" aria-describedby="fill-count-hint" disabled={!!busy || !!fillBlocker} onClick={asManyAsFit}>As many as fit</button>
              <span class="hint" id="fill-count-hint">{fillBlocker
                ?? 'Fills one sheet with copies of this design: sets Fill the sheets, Count 1 and a quantity above what the sheet can hold. Hundreds of copies need more Time.'}</span>
            </p> : null}
            <label class="check"><input type="checkbox" disabled={!!library?.lightburn && !request.common_line} checked={!!request.common_line} onChange={(e) => update({ common_line: (e.target as HTMLInputElement).checked ? { kerf_mm: request.lead_in?.kerf_mm ?? 0 } : undefined })} /> Common-line cutting</label>
            {common ? <>
              <label class="check"><input type="checkbox" checked={toolPaths} disabled={!!lead && !toolPaths}
                onChange={(e) => update({ common_line: e.currentTarget.checked
                  ? { ...common, tool_paths: true, kerf_mm: undefined }
                  : { ...common, tool_paths: undefined, kerf_mm: lead?.kerf_mm ?? 0 } })} /> Drawn lines are tool paths</label>
              {toolPaths ? <>
                <p class="hint">Use this when the drawing already includes the kerf. Parts may touch. Cut both CUT and COMMON without compensation. CUT omits the shared stretches.</p>
                <p class="hint">Only straight outer edges with at least {withUnit(10, unit)} of overlap can share a cut. Check shorter contacts, curves and hole edges for duplicate cuts.</p>
                {!commonValid && !library?.lightburn ? <p class="error">Turn tool paths off and on again to clear the kerf.</p> : null}
              </> : <>
                <label>Kerf <LengthInput limits={LIMITS.kerf} unit={unit} required mm={kerf}
                  onMm={(v) => update({ common_line: { ...common, kerf_mm: v }, ...(lead ? { lead_in: { ...lead, kerf_mm: v } } : {}) })} /> {unit}</label>
                <p class="hint">Part spacing uses the entered kerf (at least {withUnit(0.05, unit)}), including inside holes. Only straight outer edges can share a compensated cut on COMMON.</p>
                <p class="hint">CUT keeps the closed outlines. In CAM, replace their shared sections with COMMON and turn off kerf compensation for COMMON.</p>
              </>}
              <label class="check"><input type="checkbox" checked={!!common.search_bonus} onChange={(e) => update({ common_line: { ...common, search_bonus: e.currentTarget.checked } })} /> Search for more shared cuts</label>
              <p class="hint">Use part of the search time to align shared cuts. Compare cutting savings and material use before cutting.</p>
              <label class="check"><input type="checkbox" checked={!!common.allow_part_in_hole} onChange={(e) => update({ common_line: { ...common, allow_part_in_hole: e.currentTarget.checked } })} /> Nest parts inside holes</label>
              {toolPaths || lead ? <p class="hint">Lead-in allowances require finished outlines and cannot be used with drawn tool paths.</p> : null}
            </> : null}
            {library?.lightburn ? <p class="hint">For common-line cutting, export the cut outlines from LightBurn as SVG or DXF and import them here.</p> : null}
            <label class="check"><input type="checkbox" checked={!!lead} disabled={toolPaths && !lead} onChange={(e) => update({ lead_in: e.currentTarget.checked ? { kerf_mm: kerf, length_mm: 3, style: 'line', outer_angle_degrees: 45, hole_angle_degrees: 90 } : undefined })} /> Lead-in allowances</label>
            {lead ? <>
              <div class="grid">
                <label>Lead kerf <LengthInput limits={LIMITS.leadKerf} unit={unit} mm={lead.kerf_mm}
                  onMm={(v) => update({ lead_in: { ...lead, kerf_mm: v }, ...(request.common_line ? { common_line: { ...request.common_line, kerf_mm: v } } : {}) })} /> {unit}</label>
                <label>Lead length <LengthInput limits={LIMITS.leadLength} unit={unit} mm={lead.length_mm} onMm={(v) => update({ lead_in: { ...lead, length_mm: v } })} /> {unit}</label>
                <label>Lead style <select value={lead.style} onChange={(e) => update({ lead_in: { ...lead, style: (e.target as HTMLSelectElement).value as 'line' | 'arc' } })}><option value="line">Line</option><option value="arc">Arc</option></select></label>
                <label>Outer lead angle <NumberInput min={0} max={90} step={0.01} value={lead.outer_angle_degrees} toValue={(t) => Number(t)} onValue={(v) => update({ lead_in: { ...lead, outer_angle_degrees: v } })} /> °</label>
                <label>Hole lead angle <NumberInput min={0} max={90} step={0.01} value={lead.hole_angle_degrees} toValue={(t) => Number(t)} onValue={(v) => update({ lead_in: { ...lead, hole_angle_degrees: v } })} /> °</label>
              </div>
              <p class="hint">Enter the measured kerf. Length is the distance along the lead, including an arc. Space is reserved for both cutting directions. Small holes may need a shorter lead or a manual start.</p>
              <p class="hint">In LightBurn, turn off Choose best starting point and LEADIN layer output. Use the reported length and style; outer angles are positive, hole angles negative. Keep lead-out and overcut off.</p>
              {library?.lightburn ? <p class="hint">Download the cutting SVG or DXF for the new starts and lead review paths. The LightBurn file preserves the editable project with its original starts and settings. Cutting files contain cut paths only; keep the project for engraving and images. Open cuts need a manual start.</p> : null}
            </> : null}
            <details class="advanced">
              <summary>Advanced</summary>
              <label class="check"><input type="checkbox" checked={!!request.quick_start} onChange={(e) => update({ quick_start: (e.target as HTMLInputElement).checked || undefined })} /> Quick initial layout</label>
              <p class="hint">Start with a simple arrangement, then improve it. May use more material.</p>
              <div class="grid">
                <label title="Complex drawings and large quantities use fewer workers to limit memory">Workers <NumberInput min={1} max={cores} value={workers} toValue={(t) => Math.min(cores, Math.max(1, Number(t)))} onValue={setWorkers} /></label>
                <label>Seed <NumberInput min={0} value={seed} toValue={(t) => Math.max(0, Math.round(Number(t)))} onValue={setSeed} /></label>
                <label class="check"><input type="checkbox" checked={repeatable} onChange={(e) => setRepeatable((e.target as HTMLInputElement).checked)} /> Repeatable</label>
                {repeatable ? <label>Wait up to <NumberInput min={seconds} max={3600} placeholder={String(seconds)}
                  value={waitLimit === undefined ? undefined : Math.max(seconds, waitLimit)}
                  toValue={(t) => t === '' ? undefined : Math.min(3600, Math.max(seconds, Number(t)))}
                  onValue={setWaitLimit} /> s</label> : null}
              </div>
              {repeatable ? <p class="hint">Time sets the amount of work. A longer wait lets a slower computer finish the same search. Leave blank to use Time.</p> : null}
              {actualWorkers < workers ? <p class="hint">This drawing will use {actualWorkers} {actualWorkers === 1 ? 'worker' : 'workers'} to limit memory.</p> : null}
            </details>
          </section>
          {totalCopies >= 1000 && !request.quick_start && !countSearch ? (
            <p class="hint large-job-hint">
              Large job ({totalCopies.toLocaleString()} parts): enable Quick initial layout for a faster first layout.{' '}
              <button type="button" onClick={() => update({ quick_start: true })}>Enable Quick initial layout</button>
            </p>
          ) : null}
          </fieldset>
          <div class="run-bar">
            {notOpened.length ? <div class="error-box" role={error && !failures.length ? undefined : 'alert'} ref={failureBox}>
              {notOpened.map((f) => <div key={`${f.file} ${f.on}`} class="error"><strong>{f.file} was not opened{f.on ? ` on board ${f.on}` : ''}.</strong> {f.message ? <>
                {plainReason(f, unit, engravesOpen(f.file))} <details><summary>Details</summary>{f.message}{inMm(f.message) ? engineNote() : null}</details>
              </> : `Use Choose files to open it again${f.on ? ' there' : ''} and see what needs fixing.`}</div>)}
              {waitsAnywhere.length ? <p class="hint">{leaveOutText(waitsAnywhere)}</p> : null}
              <div class="choices">
                {repairGap ? <button type="button" disabled={!!busy} onClick={() => {
                  setCloseGaps(true); setGapLimit(repairGap);
                  void importDrawings(withGaps.flatMap((f) => sources.get(f.file) ?? []), importChoices, repairGap);
                }}>Close gaps up to {withUnit(repairGap, unit)} and import again</button> : null}
                {withOpenLines.length ? <button type="button" disabled={!!busy} onClick={engraveOpenLines}>Engrave open lines on parts instead of cutting them, and import again</button> : null}
                {request.parts.length || waitsAnywhere.length ? <button type="button" onClick={leaveOut}>Leave {notOpened.length > 1 ? 'them' : 'it'} out</button> : null}
              </div>
            </div> : null}
            {differences ? <div class="order-difference">
              <strong>{differences} {differences === 1 ? 'design differs' : 'designs differ'} from the order.</strong>{' '}
              <button type="button" class="link" disabled={!!busy || checking} onClick={() => setOrderView('check')}>Review differences</button>
            </div> : null}
            {request.parts.length && cutBlocker ? <p class="hint">{cutBlocker}</p> : null}
            {quantityError ? <p class="error" role={notOpened.length || error ? undefined : 'alert'}>
              {quantityError} {waits.copies ? '' : heldCounts.size ? 'Check the locks and cut sheets.' : 'Use × to remove a part.'}
            </p> : null}
            {error ? <div class="error-box" ref={errorBox}>
              <p class="error" role="alert">{error}</p>
              {inMm(error) ? engineNote() : null}
              {repeatable && searchTimedOut ? (
                <p class="hint">To give the same search longer, increase Wait up to in Advanced and press Nest again.</p>
              ) : null}
              {!request.quick_start && !countSearch && searchTimedOut ? (
                  <button type="button" disabled={!canRun} onClick={() => {
                  const next = { ...request, quick_start: true };
                  setRequest(next);
                  run(library, next, seconds);
                }}>Retry with Quick initial layout</button>
              ) : null}
            </div> : null}
            {passedOver.length ? <div class="error-box" ref={passedBox}>
              <p class="error passed-over" role="alert"><bdi {...NAME}>{passedOver.map((f) => f.name).join(', ')}</bdi> {passedOver.length === 1 ? 'was' : 'were'} not opened, because Nestbolt was busy. Add {passedOver.length === 1 ? 'it' : 'them'} again{busy ? ' once this has finished or been stopped' : ''}.</p>
              <div class="choices"><button type="button" onClick={() => setPassedOver([])}>Close</button></div>
            </div> : null}
            <div class="run">
              {busy === 'Nesting…' ? (
                <>
                  {leadsSince === null ? <SearchClock {...searchClock} /> : <progress aria-label="Search progress" />}
                  <span>{leadsSince !== null ? <SearchClock started={leadsSince} leads /> : bestMaterial !== null && !live?.missing ? `best ${bestMaterial.toFixed(3)} sheets` : 'searching…'}</span>
                  <button onClick={stop}>{usable ? 'Stop and use this layout' : 'Cancel'}</button>
                </>
              ) : <>
                <button class="primary" disabled={!canRun} onClick={() => run()}>Nest</button>
                {keeping ? <span class="hint keep-note">{keeping} locked part{keeping === 1 ? ' stays' : 's stay'} in place.</span> : null}
              </>}
            </div>
          </div>
        </aside>
        <section ref={resultBox} class="results" aria-labelledby="results-title">
          <div class="results-head">
            <h2 id="results-title">Result</h2>
            {!busy && result && library ? <div class="edit-actions" role="group" aria-label="Edit layout">
              <button type="button" disabled={locked.size === result.layout.placements.length} onClick={() => setLocked(new Set(result.layout.placements.map(placementKey)))}>Lock all</button>
              <button type="button" disabled={locked.size === keysOn(result.layout, cut).length} onClick={() => setLocked(new Set(keysOn(result.layout, cut)))}>Unlock all</button>
              <button type="button" aria-expanded={showHelp} aria-controls="edit-help" onClick={() => { releaseSheets(); setShowHelp(!showHelp); }}>Help</button>
              <span class={`edit-status${checking || result.validation.valid ? '' : checkFailed ? ' invalid' : ' invalid one-line'}`} role="status"
                title={!checking && !result.validation.valid && !checkFailed ? issues.slice(0, 8).join('\n') : undefined}>
                {checking ? 'Checking the edited layout…'
                  : checkFailed ? <>Could not check this edit. Cutting downloads are disabled.{' '}
                    <button type="button" onClick={() => void check(result.layout)}>Retry check</button></>
                  : !result.validation.valid ? `${issues.length} problem${issues.length === 1 ? '' : 's'}: ${issues[0] ?? 'the layout is not valid'}. Move the marked parts or press Undo; downloads wait for a valid layout.`
                  : undo.length ? 'Edited layout: valid.'
                  : locked.size ? `${locked.size} of ${result.layout.placements.length} parts locked.` : ''}
              </span>
              {!checking && !result.validation.valid && !checkFailed ? <details class="all-problems" ref={problemsBox}>
                <summary>{issues.length > 1 ? 'Show all' : 'Show'}</summary>
                <div>{problemList}<p>Move the marked parts or press Undo; downloads wait for a valid layout.</p></div>
              </details> : null}
            </div> : null}
          </div>
          {busy && !(busy === 'Nesting…' && live) ? (
            <Pending sheet={request.sheets[0]} batch={importStep.current ? importStep : undefined} label={busy !== 'Nesting…'
              ? (busy === 'Importing…' ? 'Reading the drawing…' : busy)
              : leadsSince === null ? <SearchClock started={searchClock.started} /> : <SearchClock started={leadsSince} leads />} />
          ) : null}
          {busy === 'Nesting…' && live && library ? (
            <div class="live" aria-live="off">
              <p class="hint">{live.missing ? `${live.layout.placements.length} of ${live.layout.placements.length + live.missing} parts placed so far. The layout can be used once every part has a place.`
                : `Best layout so far (${live.material.toFixed(3)} sheets), updated while the search runs.`}</p>
              <div class="sheets">
                {live.layout.sheets.map((s) => (
                  <figure key={s.id}><SheetCanvas library={library} request={request} layout={live.layout} sheet={s.id} /></figure>
                ))}
              </div>
            </div>
          ) : null}
          {!busy && differences && review && order ? <OrderDifferences review={review}
            onRestore={() => applyOrder(order)} onReview={() => setOrderView('check')} /> : null}
          {!result && !busy && !kept && !quantityError && !differences ? (library && request.parts.length ? (
            <div class="ready">
              <p>{totalCopies.toLocaleString()} part{totalCopies === 1 ? '' : 's'} ready for {forSheets}. Check {request.parts.length === 1 ? 'its size' : 'their sizes'} and the <button type="button" class="link" onClick={() => { const width = sheetBox.current?.querySelector<HTMLInputElement>('.sheet-row input'); width?.focus(); width?.select(); }}>{only ? 'sheet size' : 'sheet sizes'}</button>, then press <strong>Nest</strong>.</p>
              <ul>
                {request.parts.slice(0, 24).map((p) => {
                  const lp = part(p.id);
                  return lp ? <li key={p.id}>
                    <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} />
                    <small>{sizeText(lp)}{p.quantity > 1 ? ` · ${p.quantity}×` : ''}</small>
                    {fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}
                  </li> : null;
                })}
              </ul>
              {request.parts.length > 24 ? <p class="hint">and {request.parts.length - 24} more {request.parts.length === 25 ? 'design' : 'designs'}</p> : null}
            </div>
          ) : <p class="hint">Drop SVG, DXF or LightBurn files anywhere on this page, choose your sheet size and press Nest.</p>) : null}
          {!result && !busy && kept && library ? (
            <div class="kept">
              <p class="hint">{kept.placements.length} locked part{kept.placements.length === 1 ? ' is' : 's are'} kept in place.
                {!differences && !quantityError ? ` Press Nest to place the remaining parts around ${kept.placements.length === 1 ? 'it' : 'them'}.` : ''}</p>
              {kept.sheets.every((s) => cut.has(s.id)) ? null : <div class="edit-actions"><button type="button" onClick={() => {
                const done = keptLayout(kept, new Set(keysOn(kept, cut)));
                setKept(done.placements.length ? done : null); setLocked(new Set(keysOn(kept, cut)));
              }}>Unlock all</button></div>}
              <div class="sheets">
                {kept.sheets.map((s) => (
                  <figure key={s.id}>
                    <SheetPreview library={library} request={request} layout={kept} sheet={s.id} unit={unit} edit={{ selected: null, locked, bad: new Set() }} />
                    <figcaption>{s.id}{cut.has(s.id) ? ' · already cut' : ''}</figcaption>
                    <label class="check"><input type="checkbox" aria-label={`${s.id} is already cut`} checked={cut.has(s.id)} onChange={() => toggleCut(s.id)} /> Already cut</label>
                  </figure>
                ))}
              </div>
            </div>
          ) : null}
          {!busy && result && library ? (
            <>
              <dl class="summary">
                <div><dt>Sheets</dt><dd>{metrics ? metrics.sheets_used : result.layout.sheets.length}</dd></div>
                <div title={cuts ? CUT_UP : 'Material used, in whole sheets: 1.25 is one sheet and a quarter of another'}><dt>Material</dt><dd>{material ? material.normalized_material.toFixed(3) : '–'}</dd></div>
                <div title={cuts ? CUT_UP : 'The share of that material that the parts cover. What is left over of the last sheet is not in it.'}><dt>Utilisation</dt><dd>{material ? `${(material.utilization * 100).toFixed(1)}%` : '–'}</dd></div>
                <div><dt>Placed</dt><dd>{metrics ? `${metrics.placed_parts}/${metrics.requested_parts}` : result.layout.placements.length}</dd></div>
                <div class="check-figure"><dt>Check</dt><dd>{checking ? 'checking…' : checkFailed ? 'not checked' : result.validation.valid ? 'valid' : 'invalid'}</dd></div>
                {result.parts_in_holes ? <div><dt>In holes</dt><dd>{result.parts_in_holes}</dd></div> : null}
              </dl>
              {review && !differences && !checking && result.validation.valid ? <div class={partial ? 'order-difference' : 'order-status'}>
                {partial ? <>
                  <strong>Partial order. {review.unplaced} {review.unplaced === 1 ? 'copy needs' : 'copies need'} a sheet.</strong>
                  <label class="check"><input type="checkbox" checked={partialFor === review}
                    onChange={(e) => setPartialFor(e.currentTarget.checked ? review : null)} /> Allow partial cutting files</label>
                </> : review.toCut === 0 ? <strong>Order complete · All {review.cut} marked cut</strong>
                  : <strong>Order matches{checks.size ? ' (quantities only)' : ''} · {review.cut} cut · {review.toCut} to cut</strong>}
                <button class="link" onClick={() => setOrderView('check')}>Counts by design</button>
              </div> : null}
              {fillLine ? <p class="fill-count-result" role="status">{fillLine}</p> : null}
              {noRoom.length ? <p class="left-out" role="status"><strong>Found no room for {noRoom.map((p) => `${label(p.id)} × ${p.missing}`).join(', ')}.</strong> More Time or another sheet can help.{locked.size ? ' Locked parts keep their place.' : ''}</p> : null}
              <DrawingWarnings compact checks={checks} summary={lostParts.length ? `Not in this layout: ${lostParts.map(leftOutText).join(', ')}.` : undefined} />
              {older.map((n) => (n.added.length && (!board || n.board === board.label)
                ? <p class="left-out">Not in this layout: {namedSizes(n.added, unit)}, new in {n.file} as imported last.</p> : null))}
              {result.unsupported ? <p class="hint search-note" role="note">{searchNote(result.unsupported, result.algorithm)}</p> : null}
              {result.common_line?.length ? <div class="common-line-report">
                <h3>Common-line cuts</h3>
                {result.common_line.map((r) => <p key={r.sheet_id}>{r.sheet_id}: {lengthText(r.cut_length_without_common_mm, unit, 1)} → {lengthText(r.cut_length_with_common_mm, unit, 1)} {unit} of cutting; {withUnit(r.saved_length_mm, unit, 1)} saved ({(100 * r.saved_fraction).toFixed(1)}%). {r.contours_without_common} closed contours become {r.paths_with_common} cutting paths after replacing the shared sections.</p>)}
              </div> : null}
              {result.lead_in ? <div class="lead-report" tabIndex={0} role="region" aria-label="Lead allowance details">
                <h3>Lead allowances</h3>
                <p>{result.lead_in.reserved_contours}/{result.lead_in.expected_contours} contours have checked space. {result.lead_in.flagged_contours} need manual attention.</p>
                {result.lead_in.parts.some(p => p.flags.some(f => inMm(f.reason))) ? engineNote() : null}
                {result.lead_in.parts.flatMap(p => [
                  ...p.flags.map(f => <p class="error" key={`${p.part_id}-${p.copy_index}-f${f.contour_index}`}>{p.part_id} #{p.copy_index + 1}, contour {f.contour_index + 1}: {f.reason} Disable the native lead for this contour or change its start manually.</p>),
                  ...p.reservations.filter(r => r.shortened).map(r => <p key={`${p.part_id}-${p.copy_index}-s${r.contour_index}`}>{p.part_id} #{p.copy_index + 1}, contour {r.contour_index + 1}: use a {withUnit(r.length_mm, unit, 1)} lead.</p>),
                ])}
                <p class="hint">LEADIN is a red review layer. Assign separate cut settings to contours with different angles or shortened lengths before enabling LightBurn’s own leads.</p>
              </div> : null}
              <div class="result-bar">
                <button disabled={blocked || review?.planned === 0 || !!zipDownload} onClick={() => saveZip(false)}>
                  {cut.size || boards.some((b) => isNested(b) && b.cutSheets?.length) ? 'Download sheets not cut yet (ZIP)' : 'Download all sheets (ZIP)'}</button>
                <button disabled={blocked} onClick={showList}>Cutting list</button>
                <button disabled={blocked || review?.planned === 0} onClick={() => setCheckJob(project())}>Check sheet files</button>
                {zipNotes.map((note) => <p key={note} class="left-out">{note}</p>)}
                {quote ? <details class="quote-report" open={priceOpen} onToggle={(e) => setPriceOpen(e.currentTarget.open)}>
                  <summary onClick={releaseSheets}>
                    Cut summary &amp; quote — {cutLengthText(quote.quote.net_cut_length_mm, unit)} cut · {quote.quote.total_pierces} pierces
                    {quote.quote.estimated_cut_seconds ? ` · ${((quote.quote.estimated_cut_seconds + (quote.quote.estimated_mark_seconds ?? 0)) / 60).toFixed(1)} min` : ''}
                    {quote.quote.costs ? ` · ${quote.quote.costs.currency} ${quote.quote.costs.total_cost.toFixed(2)}` : ''}
                    {unpricedCount ? ` without ${unpricedCount} unpriced sheet${unpricedCount === 1 ? '' : 's'}` : ''}
                    {quote.quote.cut_uncounted ? ', without cutting time' : ''}
                  </summary>
                  <div class="grid quote-inputs">
                    {oneBox(request) ? <label>Sheet cost <NumberInput min={0} step={0.5} placeholder="0" aria-label="Sheet cost"
                      value={sheetPrice(pricing, request, request.sheets[0])} toValue={optNum} onValue={(v) => updatePricing(onlyPrice(pricing, request.sheets[0], v))} /></label>
                      : sheetSizes(request).map((s) => { const size = `${lengthText(s.width_mm, unit)} × ${lengthText(s.height_mm, unit)}`; const key = sizeKey(s);
                        return <label key={key}>{s.use_first ? 'Use-first sheet' : 'Sheet'} {size} <NumberInput min={0} step={0.5} placeholder="0" aria-label={`Cost of a ${size} sheet${s.use_first ? ' to use first' : ''}`}
                          value={sheetPrice(pricing, request, s)} toValue={optNum} onValue={(v) => updatePricing(sizePrice(pricing, s, v))} /></label>; })}
                    <label>Cut speed ({unit}/min) <LengthInput limits={LIMITS.speed} unit={unit} placeholder={unit === 'mm' ? '1200' : '47'} aria-label={`Cut speed ${unit} per min`}
                      mm={pricing.cut_speed_mm_per_min} onMm={(v, text) => updatePricing({ cut_speed_mm_per_min: text.trim() && Number.isFinite(v) && v > 0 ? v : undefined })} /></label>
                    <label>Passes <NumberInput min={1} step={1} placeholder="1" aria-label="Cutting passes"
                      value={pricing.passes} toValue={(t) => { const n = Math.round(Number(t)); return t.trim() && n >= 1 && n <= 1000 ? n : undefined; }} onValue={(v) => updatePricing({ passes: v })} /></label>
                    {quote.quote.mark_length_mm ? <label>Score/engrave ({unit}/min) <LengthInput limits={LIMITS.speed} unit={unit} placeholder="–" aria-label={`Engraving speed ${unit} per min`}
                      mm={pricing.mark_speed_mm_per_min} onMm={(v, text) => updatePricing({ mark_speed_mm_per_min: text.trim() && Number.isFinite(v) && v > 0 ? v : undefined })} /></label> : null}
                    <label>Pierce (s) <NumberInput min={0} step={0.1} placeholder="0" aria-label="Pierce seconds"
                      value={pricing.pierce_seconds} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ pierce_seconds: v })} /></label>
                    <label>Machine (/hr) <NumberInput min={0} step={5} placeholder="0" aria-label="Machine rate per hour"
                      value={pricing.machine_rate_per_hour} toValue={optNum} onValue={(v) => updatePricing({ machine_rate_per_hour: v })} /></label>
                    <label>Setup <NumberInput min={0} step={1} placeholder="0" aria-label="Setup cost"
                      value={pricing.setup_cost} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ setup_cost: v })} /></label>
                    <label>Currency <input type="text" maxLength={6} placeholder="USD" aria-label="Quote currency"
                      value={pricing.currency ?? ''} onInput={(e) => updatePricing({ currency: (e.target as HTMLInputElement).value.trim() || undefined })} /></label>
                  </div>
                  {sheetSizes(request).length > 1 ? <p class="hint">Each size has its own price. Enter 0 for a leftover that costs you nothing.</p> : null}
                  {pricing.cut_speed_mm_per_min ? <p class="hint">Cutting at {lengthText(pricing.cut_speed_mm_per_min / 60, unit)} {unit} per second{(pricing.passes ?? 1) > 1 ? `, ${pricing.passes} passes` : ''}{quote.quote.estimated_mark_seconds && pricing.mark_speed_mm_per_min ? `, score and engraving lines at ${lengthText(pricing.mark_speed_mm_per_min / 60, unit)}` : ''}.</p> : null}
                  {quote.quote.cut_uncounted ? <p class="price-gap">{cutLengthText(quote.quote.net_cut_length_mm, unit)} of cutting is not in the time{pricing.machine_rate_per_hour ? ' or this price' : ''}. Enter the Cut speed to add it.</p> : null}
                  {quote.quote.mark_length_mm ? quote.quote.estimated_mark_seconds
                    ? <p class="hint">Filled engraving takes longer than its lines: enter a lower speed for it, or add it to Setup.</p>
                    : <p class="price-gap">{cutLengthText(quote.quote.mark_length_mm, unit)} of score and engraving lines {quote.quote.costs ? 'are not in this price' : 'are not counted'}. Enter their speed to add them.</p> : null}
                  {quote.quote.skeleton_cuts?.cuts ? <p class="hint">{cutLengthText(quote.quote.skeleton_cuts.length_mm, unit)} of the cutting and {quote.quote.skeleton_cuts.cuts} of the pierces are skeleton cuts.</p> : null}
                  <label class="check"><input type="checkbox" checked={!!pricing.credit_offcut}
                    onChange={(e) => updatePricing({ credit_offcut: (e.target as HTMLInputElement).checked })} /> Credit reusable trailing offcut</label>
                  {cuts && pricing.credit_offcut ? <p class="hint">{CUT_UP}</p> : null}
                  {quote.quote.costs ? <p class="quote-totals">
                    Material {quote.quote.costs.currency} {quote.quote.costs.net_material_cost.toFixed(2)}
                    {quote.quote.costs.offcut_credit > 0 ? ` (offcut credit −${quote.quote.costs.offcut_credit.toFixed(2)})` : ''}
                    {' · '}Machine {quote.quote.costs.machine_cost.toFixed(2)}
                    {' · '}Setup {quote.quote.costs.setup_cost.toFixed(2)}
                    {' · '}<strong>Total {quote.quote.costs.currency} {quote.quote.costs.total_cost.toFixed(2)}</strong>
                    {quote.quote.costs.cost_per_part !== undefined ? ` (${quote.quote.costs.currency} ${quote.quote.costs.cost_per_part.toFixed(2)}/part${(quote.quote.costs.parts?.length ?? 0) > 1 ? ' on average' : ''})` : ''}
                  </p> : null}
                  {unpricedCount ? <p class="price-gap">These sheets have no price and are not in this total: {[...new Set(unpriced.map((s) =>
                    `${lengthText(s.width_mm, unit)} × ${lengthText(s.height_mm, unit)} ${unit}`))].join(', ')}. Enter their price, or 0 if they cost you nothing.</p> : null}
                  {priceChange ? <p class="quote-change">Since you marked the first sheet as cut: <strong>{priceChange}</strong></p> : null}
                  {priceChange && quote.quote.warnings?.some((w) => w.startsWith('Sheets of the earlier layout have no price'))
                    ? <p class="price-gap">Some sheets that the order needed then have no price, so the change in cost leaves them out.</p> : null}
                  {(quote.quote.costs?.parts?.length ?? 0) > 1 ? <table class="part-costs"><thead><tr><th>Part</th><th>Copies</th><th>Each ({quote.quote.costs!.currency})</th></tr></thead>
                    <tbody>{quote.quote.costs!.parts!.map((p) => <tr key={p.part_id}><td>{label(p.part_id)}</td><td>{p.copies}</td><td>{p.cost_each.toFixed(2)}</td></tr>)}</tbody></table> : null}
                  <div class="quote-actions">
                    <button type="button" disabled={quoting} onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.csv`, quote.csv, 'text/csv')}>Download quote CSV</button>
                    <button type="button" disabled={quoting} onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.md`, quote.markdown, 'text/markdown')}>Download quote Markdown</button>
                    {unit === 'in' ? <p class="hint">The quote CSV and Markdown stay metric (mm, m and cm²), as the engine writes them.</p> : null}
                  </div>
                </details> : null}
              </div>
              {!library?.lightburn ? <label class="check sheet-marks"><input type="checkbox" checked={sheetMarks} onChange={(e) => setSheetMarks((e.target as HTMLInputElement).checked)} />
                <span>Draw the sheet{request.sheets.some((s) => s.defects_mm.length) ? ' and its defects' : ''} in the files too <small class="hint">on layer{request.sheets.some((s) => s.defects_mm.length) ? 's SHEET and DEFECT' : ' SHEET'}, to line up by. Don’t cut {request.sheets.some((s) => s.defects_mm.length) ? 'them' : 'it'}.</small></span></label> : null}
              {takesOffcutLine(library, request) ? <>
                <label class="check sheet-marks"><input type="checkbox" checked={!!offcutLine} onChange={(e) => chooseLine((e.target as HTMLInputElement).checked ? firstLine(unit) : undefined)} />
                  <span>Offcut line <small class="hint">cuts off the unused part of each sheet, on layer OFFCUT. Cut it last.</small></span></label>
                {offcutLine ? <div class="offcut-line-options">
                  <label>Line shape <select value={offcutLine.shape} onChange={(e) => chooseLine({ ...offcutLine, shape: e.currentTarget.value as OffcutLineOptions['shape'] })}>
                    <option value="straight">Straight</option><option value="stepped">Stepped, along the parts</option></select></label>
                  <label>Distance from parts <LengthInput limits={LIMITS.offcutGap} unit={unit} required mm={offcutLine.gap_mm} onMm={(v) => chooseLine({ ...offcutLine, gap_mm: v })} /> {unit}</label>
                  {!line ? <p class="error">Enter a distance from {lengthText(0.1, unit)} to {withUnit(1000, unit)}.</p> : null}
                </div> : null}
                <SkeletonSettings cuts={skeletonCuts} plan={plan} isAllCut={!offcutLine} onCuts={(next) => {
                  // Only what lies between the parts is scrap. Whoever wants all of the sheet broken up takes the line off again.
                  if (next && !skeletonCuts && !offcutLine) chooseLine(firstLine(unit), true);
                  if (!next && lineWithCuts.current) chooseLine(undefined);
                  if (!next || !skeletonCuts) releaseSheets();
                  if (!next && isKerf(skeletonCuts?.kerf_mm)) typedKerf.current = skeletonCuts?.kerf_mm;
                  setSkeletonCuts(next && !skeletonCuts ? { ...next, kerf_mm: typedKerf.current } : next);
                }}
                  request={request} sheet={stockOf(request, result.layout, result.layout.sheets[0]?.id)} unit={unit} />
              </> : null}
              {unit === 'in' || dxfInches ? <label class="check sheet-marks"><input type="checkbox" checked={dxfInches} onChange={(e) => setDxfInches((e.target as HTMLInputElement).checked)} />
                <span>DXF files in inches <small class="hint">for software that takes their numbers as inches. Otherwise they are in millimetres, and say so.</small></span></label> : null}
              {curved ? <label class="check sheet-marks"><input type="checkbox" checked={dxfArcs} onChange={(e) => setDxfArcs((e.target as HTMLInputElement).checked)} />
                <span>Only lines and arcs in the DXF files <small class="hint">within 0.01 mm of the drawing, for software that can’t read splines or ellipses.</small></span></label> : null}
              {showHelp || editNote || (!checking && checkFailed) ? <div class="edit-bar">
                {showHelp ? <p class="hint" id="edit-help">Click a name in Parts or select a copy on the sheet.
                  {result.layout.placements.length > 1 ? <> Use <strong>Find part</strong> to look up a filename, copy number or sheet.</> : null}
                  {' '}Use the wheel or <strong>+</strong> to zoom, <strong>Pan</strong> to look around and <strong>Fit sheet</strong> to return.
                  {result.layout.sheets.length > 1 ? <>{' '}In a list that is scrolled down, the wheel first goes back up: press <strong>+</strong> to zoom there.</> : null}
                  {' '}<strong>Zoom to part</strong> centres a selected copy.
                  {' '}Drag or use the arrow keys to move, R to rotate and L to lock. Escape cancels a drag and clears the selection.
                  Locked parts stay in place when you press Nest again. To add parts, lock all, change the parts list and press Nest.
                  Mark finished sheets <strong>Already cut</strong> to keep new parts off them and leave them out of the cutting ZIP.</p> : null}
                {!checking && checkFailed ? problemList : null}
                {editNote ? <p class="hint" role="status">{editNote}</p> : null}
              </div> : null}
              {same.size ? <p class="hint same-sheets">
                {cutFiles === 1 ? 'One cut file covers' : `${cutFiles} different cut files cover`} these {uncutSheets} sheets.
                {' '}{[...same].slice(0, 6).map(([id, ids]) => `${id} × ${ids.length + 1}`).join(', ')}{same.size > 6 ? ' and others' : ''}.
              </p> : null}
              <PartTools box={tools} chosen={chosen} label={label} parts={request.parts} layout={result.layout} cut={cut} locked={locked}
                zoomToPart={() => { if (chosen) showCopy(chosen, true); }}
                turn={turn} flip={flip} toggleLock={toggleLock} moveToSheet={moveToSheet} canUndo={!!undo.length} undo={undoEdit}>
                {result.layout.placements.length > 1 ? <PartFinder library={library} copies={copies} chosen={chosen} label={label}
                  locked={locked} cut={cut} show={showCopy} /> : null}
              </PartTools>
              <div ref={sheets} class="sheets" onWheel={views.scrolled}>
                {result.layout.sheets.map((s) => (
                  <figure key={s.id}>
                    <SheetPreview library={library} request={request} layout={result.layout} sheet={s.id} unit={unit} leads={result.lead_in ?? undefined} line={offcutLines?.find((l) => l.sheet_id === s.id)}
                      cuts={isPlanned ? plan?.sheets.find((c) => c.sheet_id === s.id) : undefined} cutUp={isCutUp(s.id)} edit={sheetEdit} />
                    <figcaption>
                      {s.id} <span class="size">{sizeOf(stockOf(request, result.layout, s.id))}</span>
                      {same.has(s.id) ? <strong title={`Also for ${same.get(s.id)!.join(', ')}`}>file for {same.get(s.id)!.length + 1} sheets</strong> : null}
                      {[...same].filter(([, ids]) => ids.includes(s.id)).map(([first]) => <span class="usage">same as {first}</span>)}
                      <label class="check" title="Nest adds nothing to this sheet and leaves its parts where they are"><input type="checkbox" aria-label={`${s.id} is already cut`}
                        checked={cut.has(s.id)} disabled={blocked && !cut.has(s.id)} onChange={() => toggleCut(s.id)} /> Already cut</label>
                      <SkeletonNote plan={plan} sheet={s.id} isCurrent={isPlanned} unit={unit} />
                      {(() => {
                        const u = sheetUsage(library, request, result.layout, s.id, result.lead_in ?? undefined);
                        const cutOff = offcutLines?.find((l) => l.sheet_id === s.id);
                        const left = cutOff?.pieces.length ? cutOff.pieces.reduce((a, b) => (b.area_mm2 > a.area_mm2 ? b : a)) : null;
                        if (cutOff?.no_line) return <span class="usage">{cutOff.no_line === 'remnant' ? 'No offcut line: this sheet has an outline of its own.' : `No offcut line: no piece of at least ${withUnit(50, unit)} would come off.`}</span>;
                        return left || (!isCutUp(s.id) && u && u.offcut > 0.01 * u.height)
                          ? <>
                              {left && left.outline_mm.length > 4
                                ? <span class="usage" title="What the offcut line cuts off">offcut up to {lengthText(left.width_mm, unit, 0)} × {withUnit(left.height_mm, unit, 0)}</span>
                                : <span class="usage" title={left ? 'What the offcut line cuts off' : 'Clear material above the placed parts'}>offcut {lengthText(left?.width_mm ?? u!.width, unit, 0)} × {withUnit(left?.height_mm ?? u!.offcut, unit, 0)}</span>}
                              <button type="button" disabled={blocked} title="Download the offcut as a sheet for a later job, on layer SHEET" onClick={guarded(() => downloadOffcut(s.id, 'rectangular', 'svg'))}>Offcut SVG</button>
                              <button type="button" disabled={blocked} title="Download the offcut as a sheet for a later job, as DXF on layer SHEET" onClick={guarded(() => downloadOffcut(s.id, 'rectangular', 'dxf'))}>Offcut DXF</button>
                            </>
                          : null;
                      })()}
                      {isCutUp(s.id) || offcutLines?.find((l) => l.sheet_id === s.id)?.pieces.length ? null : <button type="button" disabled={blocked} title="Download exact true-shape leftover remnant on the SHEET layer" onClick={guarded(() => downloadOffcut(s.id, 'exact', 'svg'))}>Remnant SVG</button>}
                      {library.lightburn && !cut.has(s.id) ? <button disabled={blocked} onClick={guarded(async () => download(exportFilename(library, s.id, 'lbrn2'), await exportSheet(library, request, result.layout, s.id, 'lbrn2', lightburnOutline), 'application/xml'))}>LightBurn</button> : null}
                      {(!library.lightburn || lead) && !cut.has(s.id) ? <>
                        <button disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'svg'), await exportSheet(library, withLine(request), result.layout, s.id, 'svg', sheetMarks), 'image/svg+xml'))}>{library.lightburn ? 'Cutting SVG' : 'SVG'}</button>
                        <button disabled={blocked} onClick={guarded(async () => download(cutName(s.id, 'dxf'), await exportSheet(library, forFiles(library, request, { dxfArcs, dxfInches, offcutLine: line, skeletonCuts: cuts }), result.layout, s.id, 'dxf', sheetMarks), 'application/dxf'))}>{library.lightburn ? 'Cutting DXF' : 'DXF'}</button>
                      </> : null}
                    </figcaption>
                  </figure>
                ))}
              </div>
            </>
          ) : null}
        </section>
      </main>
      {zipDownload ? <DownloadDialog file={zipDownload} onClose={() => setZipDownload(undefined)}
        onReady={data => download(zipDownload.name, data, 'application/zip')} /> : null}
      {checkJob ? <CheckDialog job={checkJob} allowPartial={!!partial && partialFor === review} onClose={() => setCheckJob(undefined)} /> : null}
      {listView ? <CuttingDialog {...listView} checks={checks} name={name} linked={!!order} unit={unit} onClose={() => setListView(null)}
        onCounts={() => saveCounts(listView.review)}
        onCsv={() => saveCsv('cutting-list', cuttingCsv(name, listView.list, listView.review.unplaced > 0, checks))} /> : null}
      {orderView === 'check' && review && order ? <OrderCheck review={review} onClose={() => setOrderView(null)} onCounts={() => saveCounts(review)}
        onRestore={() => applyOrder(order)} onRevise={() => setOrderView('import')}
        onUnlink={() => { setOrder(undefined); setOrderView(null); }} /> : null}
      {orderView && orderView !== 'check' ? <ImportOrder file={orderView === 'import' ? undefined : orderView} previous={order}
        designs={designs} onClose={() => setOrderView(null)} onApply={applyOrder}
        template={(text) => saveCsv('order', text)} /> : null}
      <footer>
        Built on <a href="https://github.com/JeroenGar/jagua-rs">jagua-rs</a> and <a href="https://github.com/JeroenGar/sparrow">sparrow</a> by Jeroen Gardeyn et al. MIT licensed;{' '}
        <a href="./THIRD_PARTY_NOTICES.txt">third-party notices</a>. <a href="./results/">Benchmark results</a> against Deepnest, SVGnest and Sparrow.
      </footer>
    </div>
  );
}
