import { partGeometry } from './types';
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { fitting, keptLayout, keysOn, nextRotation, placementKey, problems, reoriented, usedSheets, violating, withTransform } from './edit';
import { exportArchive, exportFilename, exportOffcut, extractOffcuts, importFiles, importSheet, inspectFiles, mirroredId, mirrorPart, quoteLayout, readDrawingFile, validate, Portfolio } from './engine';
import { SheetCanvas } from './canvas';
import { download } from './download';
import { ILLUSTRATOR_MM, PIXEL_MM, guessedSize, isUnitMessage, sizeQuestions, unitChosen, withSvgOrDxfUnit } from './drawing-size';
import { describe, isCovered, unengraved, isLeftLayer, leftLayers } from './engraving';
import { PartsTable, ROTATIONS } from './parts-table';
import { PALETTE, PartThumb, SheetPreview } from './preview';
import type { SheetEdit } from './preview';
import { betterResult, missingCopies, replacesShown } from './scoring';
import { boardStem, fileStem } from './export-names';
import { fillCountBlocker, fillCountLine, fillQuantity, searchNote } from './fill-count';
import { fitsNoSheet, turnedSheets, partSize } from './fit';
import { gapForAll, plainReason } from './import-failures';
import type { ImportFailure } from './import-failures';
import { asksTheSame, blankSheet, emptyJob, emptyRequest, join, marksTakenBack, openJob, projectOf, same, split, switchBoard, withEdit } from './job';
import type { Job, SheetMessage } from './job';
import { LengthInput, LIMITS } from './length-input';
import { ListDialog } from './list-dialog';
import { NumberInput } from './number-input';
import { askedFor, everyPart, isListFile, listTitle, mostSets, quantitiesInNames, withSets } from './parts-list';
import { ResultSheets } from './result-sheets';
import { SheetSettings } from './sheet-settings';
import { cutLayers, layerOf } from './boards';
import { deleteProject, listProjects, loadProject, loadSheetPresets, loadShopPricing, loadUnit, saveProject, saveSheetPresets, saveShopPricing, saveUnit } from './storage';
import { parseBedSize, pastedDrawings, pastedRows, webToolHost } from './webtool';
import { workersFor } from './worker-policy';
import type { Example, Layout, Library, LibraryPart, Mode, NestRequest, NestResult, OffcutMode, Placement, Pricing, Project, QuoteResult, RequestPart, RequestSheet, SheetOutline, SheetPreset, Transform } from './types';
import { cutLengthText, lengthText, nudgeStep, sizeText, unitFromAddress, withUnit } from './units';
import type { Unit } from './units';
import { REDO_KEYS, UNDO_KEYS, useJob, useUndoKeys } from './use-job';
import { useLists } from './use-lists';
import { unzip } from './zip';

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

/**
 * What can be engraved: layers, but not the ones Nestbolt writes cuts and sheets on, colours where a
 * drawing has several, and all text and all open lines if there are some.
 */
const engravable = (report: NonNullable<Library['imports']>[number]['report'], chosen: string[] = []) => {
  const layers = (report.layers ?? [])
    .filter((l) => l.entities > 0 && !['CUT', 'COMMON', 'LEADIN', 'SHEET'].includes(l.name.toUpperCase())).map((l) => l.name);
  const colors = (report.colors ?? []).filter((c) => /^(#[0-9a-f]{6}|aci:\d+)$/.test(c.name)).map((c) => c.name);
  const text = chosen.includes('text') || (report.entries ?? []).some((e) => e.kind === 'svg_text'
    || (e.kind === 'skipped' && e.reason === 'not_cut_geometry' && ['text', 'TEXT', 'MTEXT'].includes(e.source.entity)));
  const open = (report.entries ?? []).some((e) => e.kind === 'open_artwork') || chosen.includes('open');
  return [
    ...layers.map((name) => ({ name, kind: 'layer' as const })),
    ...(colors.length > 1 ? colors.map((name) => ({ name, kind: 'colour' as const })) : []),
    ...(text && !layers.includes('text') ? [{ name: 'text', kind: 'text' as const }] : []),
    ...(open && !layers.includes('open') ? [{ name: 'open', kind: 'open' as const }] : []),
  ];
};
const messageOf = (e: unknown) => (e instanceof Error ? e.message : String(e));
/** A message that another sentence can follow. */
const sentence = (e: unknown) => messageOf(e).replace(/([^.!?])$/, '$1.');
const num = (e: Event) => Number((e.target as HTMLInputElement).value);
/** A browser says nothing when the file picked is the one that a box already names. */
const emptyBox = (e: Event) => { (e.target as HTMLInputElement).value = ''; };
const cores = Math.max(1, Math.min(8, (navigator.hardwareConcurrency || 2) - 1));
const host = webToolHost(navigator.userAgent);

/** Until the first layout arrives: the sheet's own shape, shimmering, and what is happening. */
function Pending(props: { sheet: RequestSheet; label: string }) {
  const { width_mm: w, height_mm: h } = props.sheet;
  return (
    <div class="pending" role="status">
      <p class="hint">{props.label}</p>
      <div class="frame">
        <div class="skeleton sheet-skeleton" aria-hidden="true"
          style={{ aspectRatio: `${w} / ${h}`, width: `min(100%, calc(var(--fit-h) * ${w / h}))` }} />
      </div>
    </div>
  );
}

/** The job without what these files gave it: parts of a drawing that no longer opens must not be nested. */
function withoutFiles(job: Job, names: string[]): Job {
  const { library, request } = job;
  if (!library) return job;
  if (library.lightburn) return names.includes(library.lightburn.file) ? { ...job, library: null, request: { ...request, parts: [] } } : job;
  const theirs = (source: string) => names.some((name) => source.startsWith(`${name}#`));
  const parts = library.parts.filter((p) => !theirs(p.source));
  const ids = new Set(parts.map((p) => p.id));
  return { ...job, request: { ...request, parts: request.parts.filter((p) => ids.has(p.id)) },
    library: { ...library, parts, sheet_outlines: (library.sheet_outlines ?? []).filter((s) => !theirs(s.source)),
      warnings: library.warnings.filter((w) => !names.some((name) => w.startsWith(`${name}:`))),
      imports: (library.imports ?? []).filter((r) => !names.includes(r.file)) } };
}

export function App() {
  const { job, now, change: record, close, settle, file, canUndo, canRedo, go } = useJob(() => {
    const bed = parseBedSize(location.search);
    return { ...emptyJob(), request: emptyRequest(blankSheet(bed?.width_mm, bed?.height_mm)), workers: Math.min(4, cores) };
  });
  const { name, library, request, locked, cut, choices: importChoices, inventory: importInventory, sheetMessages, board, boards,
    files: lastFiles, closeGaps, gapLimit, failures, sets, lightburnOutline, seconds, workers, seed, repeatable } = job;

  // From here to the job's changes: what is only on screen, and no part of the job.
  // The address's units (LightBurn's {units}) win at load; otherwise the switch's last choice, then millimetres.
  const [unit, setUnit] = useState<Unit>(() => unitFromAddress(location.search) ?? loadUnit() ?? 'mm');
  const chooseUnit = (next: Unit) => { setUnit(next); saveUnit(next); };
  const [runSeconds, setRunSeconds] = useState(30);
  const [busy, showBusy] = useState<string | null>(null);
  // A paste can arrive in the same event turn as a file hand-over, before the busy UI renders.
  const busyNow = useRef(false);
  function setBusy(activity: string | null) {
    busyNow.current = activity !== null;
    showBusy(activity);
  }
  /** What went wrong last. `left` is the layout that a search without a result left as it was. */
  const [problem, setProblem] = useState<{ text: string; left?: NestResult | null } | null>(null);
  const setError = (text: string | null) => setProblem(text ? { text } : null);
  const error = problem && (problem.left && problem.left === job.result ? `${problem.text} Your layout is as it was before.` : problem.text);
  const [dropping, setDropping] = useState(false);
  /** Goes up when Undo or Redo changes the drawings at hand: the file box would still name the others. */
  const [emptied, setEmptied] = useState(0);
  /** The sheet of an example that is still loading, so that the skeleton already has its shape. */
  const [coming, setComing] = useState<RequestSheet | null>(null);
  const [progress, setProgress] = useState<{ elapsed: number; best: number | null }>({ elapsed: 0, best: null });
  const [projects, setProjects] = useState<{ name: string; savedAt: string }[]>([]);
  const [examples, setExamples] = useState<Example[]>([]);
  const [customPresets, setCustomPresets] = useState<SheetPreset[]>(() => loadSheetPresets());
  const [pricing, setPricing] = useState<Pricing>(() => loadShopPricing());
  const [quote, setQuote] = useState<QuoteResult | null>(null);
  const [live, setLive] = useState<{ layout: Layout; material: number; missing: number } | null>(null);
  const portfolio = useRef<Portfolio | null>(null);
  /** Stop was pressed with a usable layout on screen: keep that layout. */
  const keepShown = useRef(false);
  const errorBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (problem) errorBox.current?.scrollIntoView({ block: 'nearest' }); }, [problem]);
  const failureBox = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failures.length) failureBox.current?.scrollIntoView({ block: 'nearest' }); }, [failures]);
  const zipInput = useRef<HTMLInputElement>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [draft, setDraft] = useState<{ key: string; ok: boolean } | null>(null);
  const [editNote, setEditNote] = useState<string | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  /** Live checks of a dragged part run one at a time, always on its latest position. */
  const drafting = useRef<{ busy: boolean; next: { key: string; transform: Transform } | null; round: number }>({ busy: false, next: null, round: 0 });

  /** The layout on screen. A search or an import leaves the job alone until it has something, so its layout is only out of sight. */
  const result = busy ? null : job.result;
  /** Locked parts of a layout that was set aside, as far as the parts list still asks for them. */
  const kept = useMemo(() => {
    const fits = job.kept && fitting(job.kept, request);
    return fits?.placements.length ? fits : null;
  }, [job.kept, request]);

  useEffect(() => { listProjects().then(setProjects).catch(() => setProjects([])); }, []);
  useEffect(() => {
    fetch('./examples/examples.json').then((r) => r.json()).then(setExamples).catch(() => setExamples([]));
  }, []);
  useEffect(() => {
    if (!result?.validation.valid || !library) { setQuote(null); return; }
    let cancelled = false;
    quoteLayout(library, request, result.layout, pricing)
      .then((q) => { if (!cancelled) setQuote(q); })
      .catch(() => { if (!cancelled) setQuote(null); });
    return () => { cancelled = true; };
  }, [library, request, result, pricing]);

  const updatePricing = (patch: Partial<Pricing>) => {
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
  const named = (file: string) => { const stem = boardStem(name, board?.label); return stem ? `${stem}-${file}` : file; };
  /** LightBurn's own names already start with its project file's. */
  const cutName = (sheet: string, format: 'svg' | 'dxf') => {
    const file = exportFilename(library!, result!.layout, sheet, format);
    return library!.lightburn ? file : named(file);
  };
  async function downloadOffcut(sheetId: string, mode: OffcutMode, format: 'svg' | 'dxf') {
    if (!library || !result) return;
    const report = await extractOffcuts(library, request, result.layout, sheetId, { mode });
    if (!report.remnants.length) {
      throw new Error(`No usable ${mode} offcut left on ${sheetId} (minimum ${lengthText(50, unit)}×${withUnit(50, unit)} area and ${withUnit(25, unit)} width/height).`);
    }
    const primary = report.remnants.reduce((a, b) => (b.area_mm2 > a.area_mm2 ? b : a));
    const text = await exportOffcut(primary, format);
    download(named(`${primary.id}.${format}`), text, format === 'svg' ? 'image/svg+xml' : 'application/dxf');
  }

  const colors = useMemo(() => new Map((library?.parts ?? []).map((p, i) => [p.id, PALETTE[i % PALETTE.length]])), [library]);
  const partText = (p: LibraryPart) => sizeText(...partSize(p), unit);
  const part = (id: string) => library?.parts.find((p) => p.id === id);
  /** The drawing's own element name ("front", "bracket") when it has one. */
  const label = (id: string) => {
    const name = part(id)?.source.split('#')[1]?.split(':')[0];
    return name && !/^(path|rect|circle|ellipse|polygon|g|use)-?\d*$/.test(name) ? `${name} (${id})` : id;
  };

  // ---- Changes to the job: each is one step that Undo takes back ----

  /** Every change goes through here. `by` joins several into one step; typing in a box needs none (history.ts). */
  function change(to: (job: Job) => Job, by?: object) {
    // It spoke of the layout as it was.
    setEditNote(null);
    record(to, by);
  }
  const set = (part: Partial<Job>) => change((j) => ({ ...j, ...part }));
  const setImportChoices = (to: (current: Job['choices']) => Job['choices']) => change((j) => ({ ...j, choices: to(j.choices) }));
  const lists = useLists({ job, now, change, unit,
    fail: (file, message) => change((j) => ({ ...j, failures: [...j.failures.filter((f) => f.file !== file), { file, message }] })) });
  const drawings = useMemo(() => everyPart(job), [job.library, job.boards]);

  /** Whether New or Open has not put another job in place of the one of now: work that takes a while is not for that one. */
  const stay = () => { const { id } = now(); return () => now().id === id; };

  function dropDraft() {
    drafting.current.next = null;
    drafting.current.round++;
    setDraft(null);
  }

  /** Undo, when `back`, or Redo. */
  function travel(back: boolean) {
    // A search or an import that is running is the step to come: it can be stopped, not undone.
    if (busyNow.current) return;
    const from = go(back);
    if (!from) return;
    dropDraft();
    setError(null);
    setEditNote(marksTakenBack(from, now()));
    if (from.files !== now().files) setEmptied((n) => n + 1);
  }
  useUndoKeys(travel);
  // After the last step its button is disabled. If it kept the focus, some browsers would send no keys to the page.
  useEffect(() => {
    const at = document.activeElement;
    if (at instanceof HTMLButtonElement && at.disabled) at.blur();
  }, [canUndo, canRedo]);

  /** Another job in place of this one: a saved project, or an empty one. A search for this one ends with it. */
  function open(project?: Project) {
    keepShown.current = false;
    portfolio.current?.stop();
    setError(null); setSelected(null); dropDraft();
    change((j) => openJob(j, project));
  }

  const update = (part: Partial<NestRequest>) => change((j) => ({ ...j, request: { ...j.request, ...part } }));
  /** "As many as fit" for the one design on the one sheet size: Fill the sheets, Count 1, and a quantity above what
   * the sheet can hold, which is the count search's request (docs/SCORING.md). */
  const asManyAsFit = () => {
    const [p] = request.parts, [s] = request.sheets, lp = p && part(p.id);
    if (!lp || fillCountBlocker(request, keeping > 0)) return;
    // Common-line cutting replaces the part spacing; 0 keeps the bound safe there.
    const quantity = fillQuantity(lp, s, request.common_line ? 0 : request.spacing_mm);
    change((j) => ({ ...j, sets: 1, request: { ...j.request, mode: 'fill_area', parts: [{ ...p, quantity }], sheets: [{ ...s, count: 1 }] } }));
  };
  const updatePart = (i: number, part: Partial<RequestPart>) => change((j) => (
    { ...j, request: { ...j.request, parts: j.request.parts.map((p, k) => (k === i ? { ...p, ...part } : p)) } }));
  const updateSheet = (i: number, sheet: Partial<RequestSheet>) => change((j) => (
    { ...j, request: { ...j.request, sheets: j.request.sheets.map((s, k) => (k === i ? { ...s, ...sheet } : s)) } }));

  /** Drawings and parts lists that were chosen, dropped or pasted. */
  async function onFiles(files: FileList | File[] | null) {
    const drawings = [...files ?? []].filter((f) => !isListFile(f.name));
    if (drawings.length) await openDrawings(drawings);
    // After the drawings, whose names its rows may have.
    const tables = [...files ?? []].filter((f) => isListFile(f.name));
    if (busyNow.current) return;
    if (tables.length) await lists.openFiles(tables);
    else if (drawings.length) await lists.recheck();
  }

  async function openDrawings(list: File[]) {
    if (busyNow.current) { setError('Wait for this to finish, or stop it, before opening another drawing.'); return; }
    const isLightburn = (file: { name: string }) => /\.lbrn2?$/i.test(file.name);
    if (now().library?.lightburn && ![...list].some(isLightburn)) {
      setError('Choose New before importing SVG/DXF parts into a separate project.');
      return;
    }
    const here = stay();
    setError(null); setBusy('Importing…');
    const files: { name: string; text: string }[] = [];
    const unread: ImportFailure[] = [];
    for (const file of [...list]) {
      try { files.push(await readDrawingFile(file)); } catch (e) { unread.push({ file: file.name, message: messageOf(e) }); }
    }
    // A file that cannot be listed cannot be imported either, which says why.
    const inventory = files.some(isLightburn) ? []
      : (await Promise.all(files.map((f) => inspectFiles([f]).catch(() => [])))).flat();
    if (here()) await importDrawings({ files, choices: {}, inventory }, unread);
    else setBusy(null);
  }

  // The document listener stays mounted while the importer and its project state change.
  const pasteImport = useRef(onFiles);
  pasteImport.current = onFiles;
  const pasteList = useRef(lists.openText);
  pasteList.current = lists.openText;
  useEffect(() => {
    function paste(event: ClipboardEvent) {
      const target = event.target instanceof Element ? event.target : document.activeElement;
      if (busyNow.current || !event.clipboardData || target?.closest('input, textarea')
        || (target instanceof HTMLElement && target.isContentEditable)) return;
      const files = pastedDrawings(event.clipboardData);
      const rows = pastedRows(event.clipboardData);
      if (!files.length && !rows) return;
      event.preventDefault();
      void (files.length ? pasteImport.current(files) : pasteList.current(rows));
    }
    document.addEventListener('paste', paste);
    return () => document.removeEventListener('paste', paste);
  }, []);

  // Anywhere on the page: a drawing dropped beside the box would otherwise replace the app in the tab.
  useEffect(() => {
    const holdsFiles = (event: DragEvent) => !!event.dataTransfer?.types.includes('Files')
      && !(event.target instanceof Element && event.target.closest('input[type=file]'));
    const over = (event: DragEvent) => { if (holdsFiles(event)) { event.preventDefault(); setDropping(true); } };
    const leave = (event: DragEvent) => { if (!event.relatedTarget) setDropping(false); };
    const drop = (event: DragEvent) => {
      setDropping(false);
      if (!holdsFiles(event)) return;
      event.preventDefault();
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

  /** Import the drawings at hand, as one step with `along`: what changes with them. `unreadable` are files that gave no text. */
  async function importDrawings(along: Partial<Pick<Job, 'files' | 'choices' | 'inventory' | 'closeGaps' | 'gapLimit'>> = {}, unreadable?: ImportFailure[]) {
    const { files, choices, closeGaps, gapLimit, failures, library, board } = { ...now(), ...along };
    // Files that could not even be read stay listed when the others are imported again.
    const unread = unreadable ?? failures.filter((f) => !files.some((g) => g.name === f.file));
    const here = stay();
    const finish = (to: (job: Job) => Job) => { if (here()) change((j) => to({ ...j, ...along, failures: [] })); };
    setError(null);
    setBusy('Importing…');
    try {
      const projectFiles = files.filter(f => /\.lbrn2?$/i.test(f.name));
      if (projectFiles.length) {
        if (files.length !== 1) throw new Error('Open one LightBurn project at a time.');
        const next = await importFiles(files);
        finish((j) => ({ ...j, board: null, boards: [], library: next, inventory: [], closeGaps: false, lightburnOutline: true,
          name: files[0].name.replace(/\.lbrn2?$/i, ''),
          request: { ...j.request, parts: next.parts.map(p => ({ id: p.id, quantity: 1, rotations: ROTATIONS[0].value, allow_mirror: false, priority: 1 })) } }));
        return;
      }
      // Part ids are `<file stem>-<n>`: importing a file again replaces its parts.
      const imported: Library[] = [];
      const failed = [...unread];
      for (const file of files) {
        try { imported.push(await importFiles([file], 0, closeGaps ? gapLimit : undefined, choices[file.name])); } catch (e) { failed.push({ file: file.name, message: messageOf(e) }); }
      }
      const named = [...files.map((f) => f.name), ...unread.map((f) => f.file)];
      if (!imported.length) { finish((j) => ({ ...withoutFiles(j, named), failures: failed })); return; }
      const merged: Library = { version: 1, tolerance: imported[0].tolerance,
        sheet_outlines: imported.flatMap((r) => r.sheet_outlines ?? []),
        parts: imported.flatMap((r) => r.parts), warnings: imported.flatMap((r) => r.warnings), imports: imported.flatMap((r) => r.imports ?? []) };
      // The same drawing again brings back this board's parts only.
      if (board) {
        const again = (p: LibraryPart) => !library?.imports?.some(({ file }) => p.source.startsWith(`${file}#`)) || layerOf(p) === board.label;
        if (merged.parts.some(again)) merged.parts = merged.parts.filter(again);
      }
      // Mirror images were added in the app, so the drawing does not bring them back.
      for (const original of [...merged.parts]) {
        const copy = mirroredId(original.id);
        if (!now().request.parts.some((p) => p.id === copy) || merged.parts.some((p) => p.id === copy)) continue;
        try { merged.parts.splice(merged.parts.indexOf(original) + 1, 0, await mirrorPart(original)); }
        catch (e) { merged.warnings.unshift(`${original.source.split('#')[0]}: ${messageOf(e)}`); }
      }
      finish((j) => {
        const { library: others, request: rest } = withoutFiles(j, named);
        return { ...j, failures: failed,
          // The layers of a file that failed stay listed, since leaving one out may be the repair.
          inventory: files.flatMap((f) => merged.imports!.find((r) => r.file === f.name) ?? j.inventory.find((r) => r.file === f.name) ?? []),
          library: { version: 1, tolerance: merged.tolerance, parts: [...(others?.parts ?? []), ...merged.parts],
            sheet_outlines: [...(others?.sheet_outlines ?? []), ...(merged.sheet_outlines ?? [])],
            warnings: [...(others?.warnings ?? []), ...merged.warnings], imports: [...(others?.imports ?? []), ...(merged.imports ?? [])] },
          // The same drawing again keeps what was typed for its parts; engraving cannot be mirrored.
          request: { ...rest, parts: [...rest.parts, ...merged.parts.map((p) => {
            const known = j.request.parts.find((q) => q.id === p.id);
            return known ? { ...known, allow_mirror: known.allow_mirror && !p.artwork?.elements?.length }
              : { id: p.id, quantity: j.sets, rotations: ROTATIONS[0].value, allow_mirror: false, priority: 1 };
          })] } };
      });
    } catch (e) {
      finish((j) => withoutFiles(j, files.map((f) => f.name)));
      if (here()) setError(`${sentence(e)} No parts from this import were kept. Correct the drawing or options and apply again.`);
    } finally {
      setBusy(null);
    }
  }

  /** Add the right side to a left one, as many as there are of it. */
  async function addMirrored(id: string) {
    const original = part(id);
    if (!original) return;
    const here = stay();
    setError(null); setBusy('Mirroring…');
    try {
      const copy = await mirrorPart(original);
      if (here()) change((j) => (j.library ? { ...j,
        library: { ...j.library, parts: j.library.parts.flatMap((p) => (p.id === id ? [p, copy] : p.id === copy.id ? [] : [p])) },
        request: { ...j.request, parts: j.request.parts.flatMap((p) => (p.id === id ? [p, { ...p, id: copy.id }] : [p])) } } : j));
    } catch (e) {
      if (here()) setError(messageOf(e));
    } finally {
      setBusy(null);
    }
  }

  function useSheetOutline(i: number, outline: SheetOutline, sheetMessages: SheetMessage[] = [
    { sheet: i + 1, source: outline.source, width_mm: outline.width_mm, height_mm: outline.height_mm }]) {
    change((j) => ({ ...j, sheetMessages, request: { ...j.request, sheets: j.request.sheets.map((s, k) => (k === i ? { ...s,
      width_mm: outline.width_mm, height_mm: outline.height_mm, outline_mm: outline.outline_mm, outline_tolerance_mm: outline.tolerance_mm,
      from_import: undefined } : s)) } }));
  }

  /** Prefer a drawing's SHEET boundary over the cuts placed inside it. */
  async function onRemnant(i: number, list: FileList | null) {
    if (!list?.length) return;
    const [file] = list;
    const here = stay();
    setError(null); setBusy('Importing sheet outline…');
    try {
      const result = await importSheet(await readDrawingFile(file), closeGaps ? gapLimit : undefined,
        { dxfUnitMm: importChoices[file.name]?.dxfUnitMm, svgUnitMm: importChoices[file.name]?.svgUnitMm });
      if (result.outlines.length !== 1) throw new Error(`${file.name} contains ${result.outlines.length} separate sheet outlines. Import it as a drawing and choose its sheet outline by name, or save the desired outline in a separate file.`);
      const [outline] = result.outlines;
      if (here()) useSheetOutline(i, outline, [`Sheet size ${i + 1}: ${outline.source}, moved to the sheet origin.`, ...result.warnings]);
    } catch (e) {
      if (here()) setError(`${sentence(e)} Sheet size ${i + 1} was not changed.`);
    } finally { setBusy(null); }
  }

  /** Search for a layout. The job stays as it is until there is one, which is one step; or a part of the step `by` made. */
  async function run(by?: object) {
    const asked = now();
    const { library: lib, request: req, seconds: budget, workers, seed, repeatable } = asked;
    if (!lib) return;
    const here = stay();
    if (!by) close();
    // Locked parts stay where they are; the search places the other copies around them.
    const base = asked.result && asked.locked.size ? keptLayout(asked.result.layout, asked.locked) : asked.kept;
    const keep = base ? fitting(base, req) : null;
    const done = keep?.sheets.filter((s) => asked.cut.has(s.id)).map((s) => s.id) ?? [];
    const task: NestRequest = keep?.placements.length ? { ...req, keep, ...(done.length ? { cut_sheets: done } : {}) } : req;
    setError(null); setEditNote(null); setSelected(null); dropDraft();
    setBusy('Nesting…');
    const started = performance.now();
    let best: number | null = null;
    // The best layout any worker has shown so far, drawn at most four times a second.
    let shown: { layout: Layout; material: number; missing: number } | null = null;
    const tick = setInterval(() => {
      setProgress({ elapsed: (performance.now() - started) / 1000, best });
      setLive(shown);
    }, 250);
    setRunSeconds(budget);
    setLive(null);
    portfolio.current = new Portfolio();
    keepShown.current = false;
    try {
      const r: NestResult = await portfolio.current.run(lib, task, { seconds: budget, seed, workers: workersFor(lib, req, workers), repeatable, live: 0.5 },
        (_w, _t, material, layout) => {
          // A fuller sheet uses more material, and a preview around locked parts or on a sheet to use first can lack
          // copies: there the figure is the shown layout's.
          const ofShown = task.mode !== 'all' || !!task.keep || task.sheets.some((s) => s.use_first);
          if (!ofShown && (best === null || material < best)) best = material;
          if (layout && (!shown || replacesShown({ layout, material }, shown, lib, task))) {
            shown = { layout, material, missing: missingCopies(layout, task) };
            if (ofShown) best = material;
          }
        }).catch(async (e) => {
          // Stopped for the layout on screen, or the search failed after showing one: keep it.
          if (!shown || (String(e).includes('cancelled') && !keepShown.current)) throw e;
          // Drawn before the search's own final check, so the validator reads it first, as for an edited layout.
          const report = await validate(lib, task, shown.layout);
          if (!report.valid) throw e;
          return { layout: shown.layout, validation: report, seed, seconds: (performance.now() - started) / 1000, repeatable: false,
            parts_in_holes: 0, common_line: report.common_line ?? null, lead_in: report.lead_in ?? null };
        });
      if (!here()) return;
      // Locked placements stay the objects the app holds: reading numbers back
      // from the engine can change a coordinate in its last binary digit.
      const own = new Map((task.keep?.placements ?? []).map((p) => [placementKey(p), p]));
      if (own.size) r.layout = { ...r.layout, placements: r.layout.placements.map((p) => own.get(placementKey(p)) ?? p) };
      const nested = (j: Job): Job => ({ ...j, result: r, edited: false, kept: null, locked: new Set(own.keys()), cut: new Set(done) });
      const before = now();
      if (!asksTheSame(before, asked)) {
        file(asked, nested);
        setError('The parts or settings changed during the search. Undo leads back to the layout it found; Nest searches for the job as it is now.');
      } else if (task.keep && before.result?.validation.valid && betterResult(before.result, r, req.mode)) {
        // The layout before this run already holds the same parts around the same locks.
        setEditNote('The search found no better layout around the locked parts, so the layout is unchanged.'
          + (r.unsupported ? ` ${searchNote(r.unsupported, r.algorithm)}` : ''));
      } else change(nested, by);
    } catch (e) {
      if (!here()) return;
      setProblem({ text: String(e).includes('cancelled') ? 'Cancelled.' : sentence(e), left: now().result });
    } finally {
      clearInterval(tick);
      portfolio.current = null;
      setBusy(null);
      setLive(null);
      setProgress({ elapsed: 0, best: null });
    }
  }

  // Around locked parts, or on a sheet to use first, a search can show a layout before every copy has a place; the
  // validator would refuse it.
  const usable = !!live && !live.missing;
  function stop() { keepShown.current = usable; portfolio.current?.stop(); }

  /** A bundled example drawing (web/public/examples, see its LICENSES.txt), nested at once. Both are one step. */
  async function tryExample(example: Example) {
    const [w, h] = example.sheet;
    const sheet = blankSheet(w, h);
    sheet.margins_mm = { left: example.margin, right: example.margin, bottom: example.margin, top: example.margin };
    const here = stay();
    const by = {};
    setError(null); setComing(sheet);
    setBusy('Importing…');
    try {
      const text = await (await fetch(`./examples/${example.file}`)).text();
      const lib = await importFiles([{ name: example.file, text }]);
      const element = (p: LibraryPart) => p.source.split('#')[1]?.split(':')[0] ?? '';
      if (!here()) return;
      setSelected(null);
      change((j) => ({ ...openJob(j), name: `Example: ${example.title}`, library: lib, seconds: example.seconds,
        request: { ...emptyRequest(sheet), spacing_mm: example.spacing, edge_spacing_mm: example.edge,
          parts: lib.parts.map((p) => ({ id: p.id, quantity: example.quantities[element(p)] ?? example.default_quantity ?? 1,
            rotations: example.overrides?.[element(p)] ?? example.rotations, allow_mirror: false, priority: 1 })) } }), by);
      await run(by);
    } catch (e) {
      if (here()) setError(messageOf(e));
    } finally {
      setComing(null);
      setBusy(null);
    }
  }

  // ---- An edited layout is checked by the validator before it can be downloaded ----

  const pending = !!result?.validation.pending;
  /** The layout for which no answer came. */
  const [unanswered, setUnanswered] = useState<Layout | null>(null);
  const checking = pending && unanswered !== result?.layout;
  const inCheck = useRef(false);
  /** One check at a time, always of the layout on screen. Its answer goes to every step that has this layout. */
  function check() {
    const { library, request, result } = now();
    if (inCheck.current || !library || !result?.validation.pending) return;
    const { layout } = result;
    const ask = () => validate(library, request, layout);
    inCheck.current = true;
    setUnanswered(null);
    // An engine that stopped is replaced, so the second try is worth it.
    ask().catch(ask).then((report) => settle(layout, report), (e) => { setUnanswered(layout); setError(messageOf(e)); }).finally(() => {
      inCheck.current = false;
      if (now().result?.layout !== layout) check();
    });
  }
  useEffect(check, [job.result]);

  // ---- Changes by hand ----

  const placed = (key: string | null) => result?.layout.placements.find((p) => placementKey(p) === key);
  const wanted = (id: string) => request.parts.find((p) => p.id === id);
  function edit(layout: Layout, by?: object) {
    dropDraft();
    change((j) => withEdit(j, layout), by);
  }
  function move(key: string, next: (p: Placement) => Transform | null, by?: object) {
    const p = placed(key);
    if (!p || !result || locked.has(key)) return;
    const transform = next(p);
    if (transform && !same(transform, p.transform)) edit(withTransform(result.layout, key, transform), by);
  }
  const nudge = (key: string, dx: number, dy: number, by?: object) => move(key, (p) => (
    { ...p.transform, translation: [p.transform.translation[0] + dx, p.transform.translation[1] + dy] }), by);
  const turn = (key: string, direction: 1 | -1, fine = false, by?: object) => move(key, (p) => {
    const angle = nextRotation(wanted(p.part_id)?.rotations ?? { kind: 'list', degrees: [0] }, p.transform.rotation_radians, direction, fine);
    return library && angle !== p.transform.rotation_radians ? reoriented(library, p, angle, p.transform.mirrored) : null;
  }, by);
  const flip = (key: string) => move(key, (p) => (
    library && wanted(p.part_id)?.allow_mirror ? reoriented(library, p, p.transform.rotation_radians, !p.transform.mirrored) : null));
  const isCut = (key: string | null) => cut.has(placed(key)?.sheet_id ?? '');
  const toggleLock = (key: string) => {
    if (isCut(key)) return;
    const next = new Set(locked);
    if (!next.delete(key)) next.add(key);
    set({ locked: next });
  };
  /** Mark a sheet as cut, or take the mark back; its parts stay locked either way. */
  function toggleCut(sheet: string) {
    if (!result) return;
    const next = new Set(cut);
    if (!next.delete(sheet)) next.add(sheet);
    set({ cut: next, locked: new Set([...locked, ...keysOn(result.layout, next)]) });
  }
  const moveToSheet = (key: string, sheet: string) => {
    if (!result || locked.has(key)) return;
    edit(usedSheets({ ...result.layout, placements: result.layout.placements.map((p) => (placementKey(p) === key ? { ...p, sheet_id: sheet } : p)) }));
  };

  /** What a held key does is one step: every key press that is not a repeat begins another. */
  const held = useRef<object>({});
  function partKey(key: string, event: KeyboardEvent) {
    if (event.ctrlKey || event.metaKey) return;
    if (!event.repeat) held.current = {};
    const by = held.current;
    const step = nudgeStep(unit, event);
    const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    const k = event.key.toLowerCase();
    if (moves[event.key]) nudge(key, ...moves[event.key], by);
    else if (k === 'r') turn(key, event.shiftKey ? -1 : 1, event.altKey, by);
    else if (k === 'm') flip(key);
    else if (k === 'l') toggleLock(key);
    else if (k === 'escape') setSelected(null);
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

  async function saveZip() {
    download(`${fileStem(name, 'nestbolt')}.zip`, await exportArchive(projectOf(job), true), 'application/zip');
  }

  async function openZip(list: FileList | null) {
    if (!list?.length) return;
    try {
      const entries = unzip(new Uint8Array(await list[0].arrayBuffer()));
      const json = entries.get('project.json');
      if (!json) throw new Error('this ZIP has no project.json');
      open(JSON.parse(new TextDecoder().decode(json)));
    } catch (e) {
      setError(messageOf(e));
    }
  }

  const guarded = (work: () => Promise<void>) => () => { work().catch((e) => setError(messageOf(e))); };

  const metrics = result?.validation.metrics;
  // Not while an edited layout is being checked: the line speaks for a checked layout only.
  const fillLine = result && !pending ? fillCountLine({ algorithm: result.algorithm, valid: result.validation.valid,
    placed: result.layout.placements.length, requested: metrics?.requested_parts ?? Infinity,
    sheets: metrics?.sheets_used ?? result.layout.sheets.length }) : null;
  const bad = useMemo(() => (result && !result.validation.valid ? violating(result.layout, result.validation.violations) : new Set<string>()), [result]);
  const chosen = placed(selected);
  const issues = useMemo(() => (result && !result.validation.valid ? problems(result.validation.violations, result.layout, label) : []), [result, library]);
  const sheetEdit: SheetEdit | undefined = result ? { selected, locked, bad, draft, onSelect: setSelected,
    onMove: (key, transform) => move(key, () => transform), onDraft: checkDraft, onKey: partKey } : undefined;
  /** Exports wait for a layout that the validator has passed. */
  const blocked = !result?.validation.valid;
  const keeping = job.result ? locked.size : kept?.placements.length ?? 0;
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
  const marks = library?.lightburn ? [] : (library?.imports ?? [])
    .flatMap(({ file, report }) => unengraved(file, report, importChoices[file]?.engraveLayers) ?? []);
  // More layers than this are hardly boards.
  const layers = board || cutLayers(library).length > 6 ? [] : cutLayers(library);
  const leftOut = library?.lightburn ? [] : (library?.imports ?? []).filter(({ file }) => lastFiles.some((f) => f.name === file))
    .flatMap(({ file, report }) => leftLayers(file, report, importChoices[file]) ?? []);
  // Asked only where the answer can be applied: the drawing itself is at hand.
  const sizes = library?.lightburn ? [] : (library?.imports ?? []).filter(({ file }) => lastFiles.some((f) => f.name === file))
    .flatMap(({ file, report }) => guessedSize(file, report, importChoices[file]) ?? []);
  const unitSettled = (library?.imports ?? []).map(({ file }) => file)
    .filter((file) => sizes.some((s) => s.file === file) || unitChosen(file, importChoices[file]));
  const importMessages = (library?.warnings ?? []).filter((w) => !isCovered(w, marks) && !isLeftLayer(w, leftOut) && !unitSettled.some((file) => isUnitMessage(w, file)));
  function settleUnit(files: string[], mm: number, apply: boolean) {
    const choices = { ...importChoices };
    for (const file of files) choices[file] = withSvgOrDxfUnit(file, choices[file], mm);
    if (apply) void importDrawings({ choices });
    else set({ choices });
  }
  /** Keep layers that are not cut, such as pockets and drilling, on their parts. */
  function keepLayers(file: string, names: string[]) {
    const choices = { ...importChoices, [file]: { ...importChoices[file],
      engraveLayers: [...new Set([...(importChoices[file]?.engraveLayers ?? []), ...names])] } };
    void importDrawings({ choices });
  }
  function engraveMarks() {
    const choices = { ...importChoices };
    for (const { file, texts, lines } of marks) {
      choices[file] = { ...choices[file], engraveLayers: [...new Set([...(choices[file]?.engraveLayers ?? []),
        ...(texts ? ['text'] : []), ...(lines ? ['open'] : [])])] };
    }
    void importDrawings({ choices });
  }
  /** Open the layer choices only when a file needs one: no units in it, or nothing taken from it. */
  const needsChoices = (file: string, report: NonNullable<Library['imports']>[number]['report']) =>
    (!!report.units && !report.units.declared) || !library?.parts.some((p) => p.source.startsWith(`${file}#`));
  const inNames = library?.lightburn ? [] : quantitiesInNames(job);
  const canRun = !!library && request.parts.some((p) => p.quantity > 0) && request.sheets.length > 0 && !busy && commonValid && leadValid;
  const only = request.sheets.length === 1 ? request.sheets[0] : null;
  const tooLarge = only ? `Larger than the ${lengthText(only.width_mm, unit)} × ${withUnit(only.height_mm, unit)} sheet` : 'Larger than every sheet';
  const turned = turnedSheets(request.parts, request.sheets);
  const actualWorkers = library ? workersFor(library, request, workers) : workers;
  const totalCopies = request.parts.reduce((sum, p) => sum + p.quantity, 0);
  const allPresets = [...customPresets, ...PRESETS];
  /** In inch mode, a message from the engine that gives a length in millimetres. */
  const inMm = (text: string | null | undefined) => unit === 'in' && !!text && /\d\s*mm\b/.test(text);
  /** Boxes that keep what was typed or picked by themselves, such as a file's name, belong to one job and board. */
  const opened = `${job.id} ${board?.label ?? ''}`;
  const engineNote = () => <p class="hint engine-units">Lengths in the engine’s messages are in millimetres (1 in = 25.4 mm).</p>;

  return (
    <div class="app">
      <header>
        <h1>Nestbolt</h1>
        <input class="name" aria-label="Project name" value={name} onInput={(e) => set({ name: (e.target as HTMLInputElement).value })} />
        <div class="steps" role="group" aria-label="Undo and redo">
          <button type="button" disabled={!!busy || !canUndo} title={`Take back the last change (${UNDO_KEYS})`} onClick={() => travel(true)}>Undo</button>
          <button type="button" disabled={!!busy || !canRedo} title={`Put back what Undo took away (${REDO_KEYS})`} onClick={() => travel(false)}>Redo</button>
        </div>
        <button onClick={guarded(async () => {
          await saveProject(projectOf(job)).catch((e) => { throw new Error(`This browser could not save the project (${messageOf(e)}). Use Project ZIP to keep it.`); });
          setProjects(await listProjects());
        })}>Save</button>
        <select aria-label="Open saved project" value="" onChange={async (e) => {
          const n = (e.target as HTMLSelectElement).value;
          const p = n && (await loadProject(n));
          if (p) open(p);
        }}>
          <option value="">Open saved…</option>
          {projects.map((p) => <option key={p.name} value={p.name}>{p.name}</option>)}
        </select>
        <button onClick={guarded(async () => { await deleteProject(name); setProjects(await listProjects()); })} disabled={!projects.some((p) => p.name === name)}>Delete</button>
        <button onClick={guarded(saveZip)}>Project ZIP</button>
        <button onClick={() => zipInput.current?.click()}>Open ZIP</button>
        <input ref={zipInput} type="file" accept=".zip" hidden onClick={emptyBox} onChange={(e) => openZip((e.target as HTMLInputElement).files)} />
        <button onClick={() => open()}>New</button>
      </header>
      <p class="privacy">Free, open-source nesting for laser, CNC and other sheet cutting. Everything runs in this browser; files are never uploaded.</p>
      <main>
        <aside>
          <section aria-labelledby="parts-title">
            <h2 id="parts-title">Parts</h2>
            {host && !library?.lightburn ? <p class="hint">In {host.product}, use <strong>Send Design to Web Tool</strong> to put your selection in Parts.
              After nesting, use the sheet’s <strong>SVG</strong> button to return it to your open project (enable <strong>Keep the file's coordinates</strong> to keep the sheet positions).</p> : null}
            <label class={`drop${dropping ? ' dropping' : ''}`}>
              <input key={`${opened} ${emptied}`} type="file" accept=".svg,.dxf,.lbrn,.lbrn2,.csv,.tsv,.txt,.xlsx,.xlsm,.xls,.ods" multiple onClick={emptyBox} onChange={(e) => onFiles((e.target as HTMLInputElement).files)} />
              <span>Import SVG, DXF or LightBurn, or a parts list (CSV, Excel). Or drop files anywhere.</span>
            </label>
            <div class="lists">
              <button type="button" onClick={() => lists.open()}>Type sizes or paste a list…</button>
              {job.lists.map((l) => <p key={l.name}>{listTitle(l.name)}: {askedFor(l).size} {askedFor(l).size === 1 ? 'part' : 'parts'}{l.unusable
                ? <strong class="error">, {l.unusable} {l.unusable === 1 ? 'row' : 'rows'} not used</strong> : null}{lists.waiting.includes(l.name) ? ', changed since' : ''}
                {' '}<button type="button" class="link" aria-label={`Change ${listTitle(l.name)}`} onClick={() => lists.open(l.name)}>Change</button></p>)}
              {lists.waiting.filter((name) => !job.lists.some((l) => l.name === name)).map((name) => <p key={name}>{listTitle(name)}: not used yet
                {' '}<button type="button" class="link" aria-label={`Open ${listTitle(name)}`} onClick={() => lists.open(name)}>Open</button></p>)}
            </div>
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
              {[{ ...board, result: job.result }, ...boards].sort((a, b) => a.at - b.at).map((b) => {
                const n = b.result?.validation.valid ? usedSheets(b.result.layout).sheets.length : 0;
                return <button key={b.label} type="button" aria-pressed={b.label === board.label} disabled={!!busy || checking}
                  onClick={() => { const next = boards.find((o) => o.label === b.label); if (next) { setError(null); change((j) => switchBoard(j, next)); } }}>
                  {b.label}<small>{n ? `${n} ${n === 1 ? 'sheet' : 'sheets'}` : 'not nested yet'}</small></button>;
              })}
              <p class="hint">Each board has its own parts, sheets, settings and result. <button type="button" class="link" disabled={!!busy || checking} onClick={() => { setError(null); change(join); }}>Put all parts together again</button></p>
            </div> : null}
            {library?.lightburn ? <details open class="import-channels">
              <summary>LightBurn layers — preserved</summary>
              <p class="hint">Groups stay together. Preview shows the space each unit occupies; exported projects retain editable artwork and settings.</p>
              <table class="lightburn-layers"><thead><tr><th>Layer</th><th>Mode</th><th>Output</th><th>Kerf ({unit})</th></tr></thead>
                <tbody>{library.lightburn.layers.map(l => <tr key={`${l.image}-${l.index}`}>
                  <td>{l.image ? 'Image' : 'Layer'} {l.index}{l.name ? `: ${l.name}` : ''}</td><td>{l.mode || (l.image ? 'Image' : '—')}</td><td>{l.output ? 'On' : 'Off'}</td><td>{lengthText(l.kerf_mm, unit)}</td>
                </tr>)}</tbody></table>
              <label><input type="checkbox" checked={lightburnOutline} onChange={e => set({ lightburnOutline: (e.target as HTMLInputElement).checked })} />Include sheet outline on T1</label>
            </details> : null}
            {sizeQuestions(sizes).map(({ ask: s, files }) => <div key={s.file} class="guessed-size" role="group" aria-label={`Size of ${s.file}`}>
              <p>{files.length > 1 ? `${files.length} drawings do not say ${s.svg ? 'how big they are' : 'their units'}. ` : `${s.file} does not say ${s.svg ? 'how big it is' : 'its units'}. `}
                {s.svg && s.likely ? `${files.length > 1 ? 'They look' : 'It looks'} like ${files.length > 1 ? '' : 'an '}Adobe Illustrator drawing${files.length > 1 ? 's' : ''}, which most programs read too small. ` : ''}
                How long is the largest part{files.length > 1 ? ` in ${s.file}` : ''}?</p>
              <div class="choices">
                <button disabled={!!busy} onClick={() => settleUnit(files, s.unit, false)}>{withUnit(s.mm, unit, 1)}</button>
                <button disabled={!!busy} onClick={() => settleUnit(files, s.otherUnit, true)}>{withUnit(s.otherMm, unit, 1)}</button>
                <small class="hint">{s.svg ? `${withUnit(s.otherMm, unit, 1)} if it comes from Illustrator.` : `${withUnit(s.otherMm, unit, 1)} if it was drawn in inches.`}</small>
              </div>
            </div>)}
            {leftOut.map(({ file, layers }) => <div key={file} class="engrave" role="group" aria-label={`Other layers in ${file}`}>
              <p>{layers.length === 1 ? 'One layer' : `${layers.length} layers`} in {file} {layers.length === 1 ? 'is' : 'are'} not cut, and will be missing from the DXF files. Keep pockets, drilling and engraving:</p>
              <ul class="left-layers">{layers.slice(0, 8).map(({ name, count }) => <li key={name}>
                <button disabled={!!busy} onClick={() => keepLayers(file, [name])}>Keep {name}</button> <small class="hint">{count} {count === 1 ? 'shape' : 'shapes'}</small></li>)}</ul>
              {layers.length > 8 ? <p class="hint">And {layers.length - 8} more under Layers and colours, below.</p> : null}
              <small class="hint">A kept layer moves with its part and stays a layer of its own.</small>
            </div>)}
            {marks.length ? <div class="engrave" role="group" aria-label="Engraving">
              {marks.map((u) => <p key={u.file}>{describe(u)} in {u.file} {u.texts + u.lines === 1 ? 'is' : 'are'} not cut, and will be missing from the DXF files.</p>)}
              {marks.some((u) => lastFiles.some((f) => f.name === u.file))
                ? <><button disabled={!!busy} onClick={engraveMarks}>Engrave {marks.reduce((n, u) => n + u.texts + u.lines, 0) === 1 ? 'it' : 'them'}</button>
                  <small class="hint"> on layers of their own. Text becomes plain single lines.</small></>
                : <small class="hint">To engrave them, open the drawing again.</small>}
            </div> : null}
            {!board && layers.length ? <div class="split" role="group" aria-label="Boards">
              <p>The parts are drawn on {layers.length} layers: {layers.map((l) => `${l.layer} (${l.parts})`).join(', ')}. Are they different boards, such as 18 mm and 6 mm?</p>
              <button type="button" disabled={!!busy} onClick={() => { setError(null); change(split); }}>Nest each layer on its own sheets</button>
              {leftOut.length || marks.length ? <small class="hint"> Keep pockets and engraving first.</small> : null}
            </div> : null}
            {inNames.length ? <div class="engrave" role="group" aria-label="Quantities in file names">
              <p>{inNames.length === 1 ? `The name of ${inNames[0].file} asks for ${inNames[0].quantity} pieces.`
                : `The names of ${inNames.length} files say how many to cut: ${inNames.slice(0, 6).map((n) => `${n.file} (${n.quantity})`).join(', ')}${inNames.length > 6 ? ' and more' : ''}.`}</p>
              <button type="button" disabled={!!busy} onClick={() => change((j) => {
                const of = new Map(quantitiesInNames(j).flatMap((n) => n.ids.map((id) => [id, n.quantity * j.sets] as const)));
                return { ...j, request: { ...j.request, parts: j.request.parts.map((p) => ({ ...p, quantity: of.get(p.id) ?? p.quantity })) } };
              })}>Cut that many</button>{' '}
              <button type="button" class="link" disabled={!!busy} onClick={() => setImportChoices((current) => ({ ...current,
                ...Object.fromEntries(inNames.map(({ file }) => [file, { ...current[file], ignoreQuantity: true }])) }))}>No, one of each</button>
            </div> : null}
            {importMessages.length ? <ul class="warnings">{importMessages.slice(0, 5).map((w) => <li>{w}</li>)}</ul> : null}
            {library?.warnings.some((w) => inMm(w)) ? engineNote() : null}
            {importMessages.length > 5 ? <details><summary>Show all import messages ({importMessages.length})</summary>
              <ul class="warnings">{importMessages.map((w) => <li>{w}</li>)}</ul></details> : null}
            <PartsTable request={request} library={library} unit={unit} busy={busy} colors={colors} tooLarge={tooLarge} part={part} label={label} sizeText={partText}
              update={update} updatePart={updatePart} addMirrored={addMirrored} sets={sets} mostSets={mostSets(job)} onSets={(n) => change((j) => withSets(j, n))} />
            {busy === 'Importing…' && !request.parts.length
              ? <div class="parts-loading" aria-hidden="true">{[0, 1, 2].map((k) => <div key={k} class="skeleton line" />)}</div>
              : null}
            {!library?.lightburn ? <div class="import-options">
              <label><input type="checkbox" checked={closeGaps} disabled={!!busy}
                onChange={(e) => set({ closeGaps: (e.target as HTMLInputElement).checked })} /> Close larger gaps</label>
              {closeGaps ? <label>Close gaps up to ({unit})<LengthInput limits={LIMITS.gap} unit={unit}
                mm={gapLimit} disabled={!!busy} onMm={(v) => set({ gapLimit: v })} aria-describedby={unit === 'in' ? 'gap-limit-mm' : undefined} /></label> : null}
              {closeGaps && unit === 'in' ? <small class="hint" id="gap-limit-mm">= {withUnit(gapLimit, 'mm')}</small> : null}
              <p class="hint">Gaps up to {withUnit(0.005, unit)} join automatically. Larger repairs are listed with their positions.</p>
              {importInventory.map(({ file, report }) => <details open={needsChoices(file, report)} key={file} class="import-channels">
                <summary>Layers and colours — {file}{(report.layers?.length ?? 0) > 1 || (report.colors?.length ?? 0) > 1
                  ? ` (${report.layers?.length ?? 0} layer${report.layers?.length === 1 ? '' : 's'}, ${report.colors?.length ?? 0} colour${report.colors?.length === 1 ? '' : 's'})` : ''}</summary>
                {report.units && !report.units.declared && /\.svg$/i.test(file) ? <label>SVG units per inch — {file}
                  <select value={importChoices[file]?.svgUnitMm ?? PIXEL_MM} disabled={!!busy}
                    onChange={(e) => setImportChoices((current) => ({ ...current, [file]: { ...current[file], svgUnitMm: num(e) } }))}>
                    <option value={PIXEL_MM}>96 (most programs)</option><option value={ILLUSTRATOR_MM}>72 (Adobe Illustrator)</option><option value={1}>25.4 (1 unit = 1 mm)</option>
                  </select></label> : report.units && !report.units.declared ? <label>DXF units when missing — {file}
                  <select value={importChoices[file]?.dxfUnitMm ?? 1} disabled={!!busy}
                    onChange={(e) => setImportChoices((current) => ({ ...current, [file]: { ...current[file], dxfUnitMm: num(e) } }))}>
                    <option value={1}>Millimetres</option><option value={25.4}>Inches</option><option value={10}>Centimetres</option>
                  </select></label> : report.units ? <p class="hint">File units: {report.units.mm_per_unit} mm per drawing unit.</p> : null}
                {report.cleanup ? <p class="hint">Cleanup: {report.cleanup.duplicate_segments_removed} duplicate segments removed; {report.cleanup.zero_length_segments_removed} zero-length segments removed; {report.cleanup.overlapping_segments_merged} collinear overlaps merged.</p> : null}
                <p class="hint">Automatic selection prefers cut, outline and profile layers. Tick a choice to set a filter; layer and colour filters apply together. Counts include ignored entities.</p>
                {(['layers', 'colors'] as const).map((kind) => <fieldset>
                  <legend>{kind === 'layers' ? 'Cut layers' : 'Cut colours'}{importChoices[file]?.[kind] === undefined ? ' (automatic)' : ''}</legend>
                  {(report[kind] ?? []).map((entry) => <label key={entry.name}>
                    <input type="checkbox" disabled={!!busy} aria-label={`${kind === 'layers' ? 'Layer' : 'Colour'} ${entry.name} in ${file}`}
                      checked={importChoices[file]?.[kind]?.includes(entry.name) ?? entry.selected_entities > 0}
                      onChange={(e) => {
                        const checked = (e.target as HTMLInputElement).checked;
                        const before = importChoices[file]?.[kind] ?? (report[kind] ?? []).filter((c) => c.selected_entities > 0).map((c) => c.name);
                        const values = checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                        const engraveLayers = checked
                          ? importChoices[file]?.engraveLayers?.filter((v) => v !== entry.name) : importChoices[file]?.engraveLayers;
                        setImportChoices((current) => ({ ...current, [file]: { ...current[file], [kind]: values, engraveLayers } }));
                      }} /> {entry.name} <small>{entry.entities} entities · {entry.selected_entities} selected outlines/paths</small>
                  </label>)}
                </fieldset>)}
                <fieldset>
                  <legend>Sheet outline layers{importChoices[file]?.sheetLayers === undefined ? ' (automatic SHEET)' : ''}</legend>
                  {(report.layers ?? []).filter((entry) => entry.geometry_entities > 0).map((entry) => <label key={entry.name}>
                    <input type="checkbox" disabled={!!busy} aria-label={`Sheet layer ${entry.name} in ${file}`}
                      checked={importChoices[file]?.sheetLayers?.includes(entry.name) ?? entry.name.toUpperCase() === 'SHEET'}
                      onChange={(e) => {
                        const before = importChoices[file]?.sheetLayers ?? (report.layers ?? []).filter((l) => l.name.toUpperCase() === 'SHEET').map((l) => l.name);
                        const values = (e.target as HTMLInputElement).checked ? [...new Set([...before, entry.name])] : before.filter((v) => v !== entry.name);
                        setImportChoices((current) => ({ ...current, [file]: { ...current[file], sheetLayers: values, engraveLayers: current[file]?.engraveLayers?.filter((v) => !values.includes(v)) } }));
                      }} /> {entry.name}
                  </label>)}
                </fieldset>
                {engravable(report, importChoices[file]?.engraveLayers).length ? <fieldset>
                  <legend>Engraving, pockets and drilling</legend>
                  <p class="hint">Lines and text on a ticked layer or in a ticked colour are not cut. They move with their part and get a layer of their own in the DXF files. Text is drawn as single lines.</p>
                  {engravable(report, importChoices[file]?.engraveLayers).map(({ name, kind }) => <label key={`${kind} ${name}`}>
                    <input type="checkbox" disabled={!!busy} aria-label={kind === 'text' ? `Engrave all text in ${file}` : kind === 'open' ? `Engrave open lines in ${file}` : `Engraving ${kind} ${name} in ${file}`}
                      checked={importChoices[file]?.engraveLayers?.includes(name) ?? false}
                      onChange={(e) => {
                        const checked = (e.target as HTMLInputElement).checked;
                        setImportChoices((current) => {
                          const choice = current[file];
                          const others = (list?: string[]) => list?.filter((v) => v !== name);
                          return { ...current, [file]: { ...choice,
                            engraveLayers: checked ? [...(others(choice?.engraveLayers) ?? []), name] : others(choice?.engraveLayers),
                            // One layer has one use.
                            ...(checked ? { layers: others(choice?.layers)?.length ? others(choice?.layers) : undefined, colors: others(choice?.colors)?.length ? others(choice?.colors) : undefined, sheetLayers: others(choice?.sheetLayers) } : {}) } };
                        });
                      }} /> {kind === 'text' ? 'All text' : kind === 'open' ? 'Open lines on parts' : name}
                  </label>)}
                </fieldset> : null}
                <button disabled={!!busy} onClick={() => setImportChoices((current) => ({ ...current, [file]: { dxfUnitMm: current[file]?.dxfUnitMm, svgUnitMm: current[file]?.svgUnitMm } }))}>Use automatic selection for {file}</button>
              </details>)}
              {lastFiles.length ? <button disabled={!!busy} onClick={() => importDrawings()}>Apply import options</button> : null}
            </div> : null}
          </section>
          <section aria-labelledby="sheets-title">
            <div class="section-head">
              <h2 id="sheets-title">Sheets</h2>
              <div class="units" role="radiogroup" aria-label="Units" title="Lengths are shown and typed in this unit. Files, projects and exports stay in millimetres.">
                {(['mm', 'in'] as const).map((u) => <label key={u}>
                  <input type="radio" name="units" value={u} checked={unit === u} onChange={() => chooseUnit(u)} />{u}
                </label>)}
              </div>
            </div>
            {sheetMessages.length ? <ul class="sheet-messages">{sheetMessages.map((m) => <li>{typeof m === 'string' ? m
              : `Sheet size ${m.sheet}: ${m.source}, ${lengthText(m.width_mm, unit)} × ${withUnit(m.height_mm, unit)}. Moved to the sheet origin.`}</li>)}</ul> : null}
            {sheetMessages.some((m) => typeof m === 'string' && inMm(m)) ? engineNote() : null}
            {request.sheets.map((s, i) => (
              <SheetSettings key={`${opened} ${i}`} s={s} i={i} request={request} library={library} unit={unit} busy={busy} turned={turned}
                update={update} updateSheet={updateSheet} useSheetOutline={useSheetOutline} onRemnant={onRemnant} saveSheetAsPreset={saveSheetAsPreset} />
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
              <label>Time <NumberInput min={1} max={300} value={seconds} toValue={(t) => Math.min(300, Math.max(1, Number(t)))} onValue={(v) => set({ seconds: v })} /> s</label>
            </div>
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
                <label title="Complex drawings and large quantities use fewer workers to limit memory">Workers <NumberInput min={1} max={cores} value={workers} toValue={(t) => Math.min(cores, Math.max(1, Number(t)))} onValue={(v) => set({ workers: v })} /></label>
                <label>Seed <NumberInput min={0} value={seed} toValue={(t) => Math.max(0, Math.round(Number(t)))} onValue={(v) => set({ seed: v })} /></label>
                <label class="check"><input type="checkbox" checked={repeatable} onChange={(e) => set({ repeatable: (e.target as HTMLInputElement).checked })} /> Repeatable</label>
              </div>
              {actualWorkers < workers ? <p class="hint">This drawing will use {actualWorkers} {actualWorkers === 1 ? 'worker' : 'workers'} to limit memory.</p> : null}
            </details>
          </section>
          {totalCopies >= 1000 && !request.quick_start && !countSearch ? (
            <p class="hint large-job-hint">
              Large job ({totalCopies.toLocaleString()} parts): enable Quick initial layout for a faster first layout.{' '}
              <button type="button" onClick={() => update({ quick_start: true })}>Enable Quick initial layout</button>
            </p>
          ) : null}
          <div class="run-bar">
            {failures.length ? <div class="error-box" role="alert" ref={failureBox}>
              {failures.map((f) => <div key={f.file} class="error"><strong>{f.file} was not opened.</strong> {plainReason(f, unit)}
                <details><summary>Details</summary>{f.message}{inMm(f.message) ? engineNote() : null}</details></div>)}
              <div class="choices">
                {gapForAll(failures) && lastFiles.length ? <button type="button" disabled={!!busy}
                  onClick={() => importDrawings({ closeGaps: true, gapLimit: gapForAll(failures)! })}>Close gaps up to {withUnit(gapForAll(failures)!, unit)} and import again</button> : null}
                {request.parts.length ? <button type="button" onClick={() => set({ failures: [] })}>Leave {failures.length > 1 ? 'them' : 'it'} out</button> : null}
              </div>
            </div> : null}
            {error ? <div class="error-box" ref={errorBox}>
              <p class="error" role="alert">{error}</p>
              {inMm(error) ? engineNote() : null}
              {!request.quick_start && !countSearch && /allow more time|within \d+/i.test(error) ? (
                <button type="button" disabled={!!busy} onClick={() => {
                  const by = {};
                  change((j) => ({ ...j, request: { ...j.request, quick_start: true } }), by);
                  void run(by);
                }}>Retry with Quick initial layout</button>
              ) : null}
            </div> : null}
            <div class="run">
              {busy === 'Nesting…' ? (
                <>
                  <progress max={runSeconds} value={progress.elapsed} aria-label="Search progress" />
                  <span>{progress.best !== null && !live?.missing ? `best ${progress.best.toFixed(3)} sheets` : 'searching…'}</span>
                  <button onClick={stop}>{usable ? 'Stop and use this layout' : 'Cancel'}</button>
                </>
              ) : <>
                <button class="primary" disabled={!canRun} onClick={() => run()}>Nest</button>
                {keeping ? <span class="hint keep-note">{keeping} locked part{keeping === 1 ? ' stays' : 's stay'} in place.</span> : null}
              </>}
            </div>
          </div>
        </aside>
        <section class="results" aria-labelledby="results-title">
          <div class="results-head">
            <h2 id="results-title">Result</h2>
            {result && library ? <div class="edit-actions" role="group" aria-label="Edit layout">
              <button type="button" disabled={locked.size === result.layout.placements.length} onClick={() => set({ locked: new Set(result.layout.placements.map(placementKey)) })}>Lock all</button>
              <button type="button" disabled={locked.size === keysOn(result.layout, cut).length} onClick={() => set({ locked: new Set(keysOn(result.layout, cut)) })}>Unlock all</button>
              {chosen && selected ? <>
                <span class="selected-name">{label(chosen.part_id)} #{chosen.copy_index + 1}</span>
                <button type="button" aria-pressed={locked.has(selected)} disabled={isCut(selected)} onClick={() => toggleLock(selected)}>{locked.has(selected) ? 'Unlock' : 'Lock'}</button>
                <button type="button" disabled={locked.has(selected)} onClick={() => turn(selected, 1)}>Rotate left</button>
                <button type="button" disabled={locked.has(selected)} onClick={() => turn(selected, -1)}>Rotate right</button>
                {wanted(chosen.part_id)?.allow_mirror ? <button type="button" disabled={locked.has(selected)} onClick={() => flip(selected)}>Mirror</button> : null}
                {result.layout.sheets.length > 1 ? <label>Sheet <select aria-label="Sheet of the selected part" disabled={locked.has(selected)} value={chosen.sheet_id}
                  onChange={(e) => moveToSheet(selected, (e.target as HTMLSelectElement).value)}>
                  {result.layout.sheets.map((s) => <option key={s.id} value={s.id} disabled={cut.has(s.id)}>{s.id}{cut.has(s.id) ? ' (cut)' : ''}</option>)}
                </select></label> : null}
              </> : null}
              <button type="button" aria-expanded={showHelp} aria-controls="edit-help" onClick={() => setShowHelp(!showHelp)}>Help</button>
              <span class={`edit-status${!checking && !result.validation.valid ? ' invalid' : ''}`} role="status">
                {checking ? 'Checking the edited layout…'
                  : pending ? 'This layout could not be checked, so it cannot be downloaded. Move a part to check it again, or press Undo.'
                  : !result.validation.valid ? `This layout has ${issues.length} problem${issues.length === 1 ? '' : 's'}. Move the marked parts or press Undo; downloads wait for a valid layout.`
                  : job.edited ? 'Edited layout: valid.'
                  : locked.size ? `${locked.size} of ${result.layout.placements.length} parts locked.` : ''}
              </span>
            </div> : null}
          </div>
          {busy && !(busy === 'Nesting…' && live) ? (
            <Pending sheet={coming ?? request.sheets[0]} label={busy !== 'Nesting…'
              ? (busy === 'Importing…' ? 'Reading the drawing…' : busy)
              : progress.elapsed < 1 ? 'Starting the search…' : `Finding a first layout… ${progress.elapsed.toFixed(0)} s`} />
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
          {!result && !busy && !kept ? (library && request.parts.length ? (
            <div class="ready">
              <p>{totalCopies.toLocaleString()} part{totalCopies === 1 ? '' : 's'} ready. Check {request.parts.length === 1 ? 'its size' : 'their sizes'}, then press <strong>Nest</strong>.</p>
              <ul>
                {request.parts.slice(0, 24).map((p) => {
                  const lp = part(p.id);
                  return lp ? <li key={p.id}>
                    <PartThumb polygons={partGeometry(lp)} color={colors.get(p.id) ?? '#888'} part={lp} />
                    <small>{partText(lp)}{p.quantity > 1 ? ` · ${p.quantity}×` : ''}</small>
                    {fitsNoSheet(lp, p, request.sheets) ? <small class="too-large">{tooLarge}</small> : null}
                  </li> : null;
                })}
              </ul>
              {request.parts.length > 24 ? <p class="hint">and {request.parts.length - 24} more designs</p> : null}
            </div>
          ) : <p class="hint">Drop SVG, DXF or LightBurn files anywhere on this page, choose your sheet size and press Nest.</p>) : null}
          {!result && !busy && kept && library ? (
            <div class="kept">
              <p class="hint">{kept.placements.length} locked part{kept.placements.length === 1 ? ' is' : 's are'} kept in place. Press Nest to place the remaining parts around {kept.placements.length === 1 ? 'it' : 'them'}.</p>
              {kept.sheets.every((s) => cut.has(s.id)) ? null : <div class="edit-actions"><button type="button" onClick={() => {
                const done = keptLayout(kept, new Set(keysOn(kept, cut)));
                set({ kept: done.placements.length ? done : null, locked: new Set(keysOn(kept, cut)) });
              }}>Unlock all</button></div>}
              <div class="sheets">
                {kept.sheets.map((s) => (
                  <figure key={s.id}>
                    <SheetPreview library={library} request={request} layout={kept} sheet={s.id} unit={unit} edit={{ selected: null, locked, bad: new Set() }} />
                    <figcaption>{s.id}{cut.has(s.id) ? ' · already cut' : ''}</figcaption>
                  </figure>
                ))}
              </div>
            </div>
          ) : null}
          {result && library ? (
            <>
              <dl class="summary">
                <div><dt>Sheets</dt><dd>{metrics ? metrics.sheets_used : result.layout.sheets.length}</dd></div>
                <div title="Material used, in whole sheets: 1.25 is one sheet and a quarter of another"><dt>Material</dt><dd>{metrics ? metrics.normalized_material.toFixed(3) : '–'}</dd></div>
                <div><dt>Utilisation</dt><dd>{metrics ? `${(metrics.utilization * 100).toFixed(1)}%` : '–'}</dd></div>
                <div><dt>Placed</dt><dd>{metrics ? `${metrics.placed_parts}/${metrics.requested_parts}` : result.layout.placements.length}</dd></div>
                <div><dt>Check</dt><dd>{checking ? 'checking…' : pending ? 'not checked' : result.validation.valid ? 'valid' : 'invalid'}</dd></div>
                {result.parts_in_holes ? <div><dt>In holes</dt><dd>{result.parts_in_holes}</dd></div> : null}
              </dl>
              {fillLine ? <p class="fill-count-result" role="status">{fillLine}</p> : null}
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
                <button disabled={blocked} onClick={guarded(async () => download(named('sheets.zip'), await exportArchive(projectOf(job), false), 'application/zip'))}>{cut.size ? 'Download sheets not cut yet (ZIP)' : 'Download all sheets (ZIP)'}</button>
                {quote ? <details class="quote-report">
                  <summary>
                    Cut summary &amp; quote — {cutLengthText(quote.quote.net_cut_length_mm, unit)} cut · {quote.quote.total_pierces} pierces
                    {quote.quote.estimated_cut_seconds ? ` · ${(quote.quote.estimated_cut_seconds / 60).toFixed(1)} min` : ''}
                    {quote.quote.costs ? ` · ${quote.quote.costs.currency} ${quote.quote.costs.total_cost.toFixed(2)}` : ''}
                  </summary>
                  <div class="grid quote-inputs">
                    <label>Sheet cost <NumberInput min={0} step={0.5} placeholder="0" aria-label="Sheet cost"
                      value={pricing.sheet_cost} toValue={optNum} onValue={(v) => updatePricing({ sheet_cost: v })} /></label>
                    <label>Cut speed ({unit}/min) <LengthInput limits={LIMITS.speed} unit={unit} placeholder={unit === 'mm' ? '1200' : '47'} aria-label={`Cut speed ${unit} per min`}
                      mm={pricing.cut_speed_mm_per_min} onMm={(v, text) => updatePricing({ cut_speed_mm_per_min: text.trim() && Number.isFinite(v) && v > 0 ? v : undefined })} /></label>
                    <label>Pierce (s) <NumberInput min={0} step={0.1} placeholder="0" aria-label="Pierce seconds"
                      value={pricing.pierce_seconds} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ pierce_seconds: v })} /></label>
                    <label>Machine (/hr) <NumberInput min={0} step={5} placeholder="0" aria-label="Machine rate per hour"
                      value={pricing.machine_rate_per_hour} toValue={optNum} onValue={(v) => updatePricing({ machine_rate_per_hour: v })} /></label>
                    <label>Setup <NumberInput min={0} step={1} placeholder="0" aria-label="Setup cost"
                      value={pricing.setup_cost} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ setup_cost: v })} /></label>
                    <label>Currency <input type="text" maxLength={6} placeholder="USD" aria-label="Quote currency"
                      value={pricing.currency ?? ''} onInput={(e) => updatePricing({ currency: (e.target as HTMLInputElement).value.trim() || undefined })} /></label>
                  </div>
                  <label class="check"><input type="checkbox" checked={!!pricing.credit_offcut}
                    onChange={(e) => updatePricing({ credit_offcut: (e.target as HTMLInputElement).checked })} /> Credit reusable trailing offcut</label>
                  {quote.quote.costs ? <p class="quote-totals">
                    Material {quote.quote.costs.currency} {quote.quote.costs.net_material_cost.toFixed(2)}
                    {quote.quote.costs.offcut_credit > 0 ? ` (offcut credit −${quote.quote.costs.offcut_credit.toFixed(2)})` : ''}
                    {' · '}Machine {quote.quote.costs.machine_cost.toFixed(2)}
                    {' · '}Setup {quote.quote.costs.setup_cost.toFixed(2)}
                    {' · '}<strong>Total {quote.quote.costs.currency} {quote.quote.costs.total_cost.toFixed(2)}</strong>
                    {quote.quote.costs.cost_per_part !== undefined ? ` (${quote.quote.costs.currency} ${quote.quote.costs.cost_per_part.toFixed(2)}/part)` : ''}
                  </p> : null}
                  <div class="quote-actions">
                    <button type="button" onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.csv`, quote.csv, 'text/csv')}>Download quote CSV</button>
                    <button type="button" onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.md`, quote.markdown, 'text/markdown')}>Download quote Markdown</button>
                    {unit === 'in' ? <p class="hint">The quote CSV and Markdown stay metric (mm, m and cm²), as the engine writes them.</p> : null}
                  </div>
                </details> : null}
              </div>
              {showHelp || editNote || (!checking && !result.validation.valid) ? <div class="edit-bar">
                {showHelp ? <p class="hint" id="edit-help">Click a part to select it, then drag it or use the arrow keys to move it, R to rotate and L to lock. Locked parts stay where they are when you press Nest again. To add parts to this layout, lock all, change the parts list and press Nest. If a sheet is already cut, tick <strong>Already cut</strong> under it: nothing is added to it, and the ZIP leaves it out. Undo takes back any change to the job, not only to this layout, and Redo puts it back.</p> : null}
                {!checking && !result.validation.valid ? <ul class="violations">
                  {issues.slice(0, 5).map((text) => <li key={text}>{text}</li>)}
                  {issues.length > 5 ? <li>and {issues.length - 5} more</li> : null}
                </ul> : null}
                {editNote ? <p class="hint" role="status">{editNote}</p> : null}
              </div> : null}
              <ResultSheets library={library} request={request} result={result} unit={unit} sheetEdit={sheetEdit} cut={cut} blocked={blocked}
                lightburnOutline={lightburnOutline} guarded={guarded} cutName={cutName} downloadOffcut={downloadOffcut} toggleCut={toggleCut} />
            </>
          ) : null}
        </section>
      </main>
      {lists.draft ? <ListDialog key={lists.draft.list.name} list={lists.draft.list} book={lists.draft.book} drawings={drawings} failures={failures} sets={sets} unit={unit} busy={!!busy}
        used={lists.used} label={label} onChange={lists.edit} onSheet={lists.readSheet} onFiles={onFiles} onUse={lists.use} onRemove={lists.remove} onClose={lists.close} /> : null}
      <footer>
        Built on <a href="https://github.com/JeroenGar/jagua-rs">jagua-rs</a> and <a href="https://github.com/JeroenGar/sparrow">sparrow</a> by Jeroen Gardeyn et al. MIT licensed;{' '}
        <a href="./THIRD_PARTY_NOTICES.txt">third-party notices</a>. <a href="./results/">Benchmark results</a> against Deepnest, SVGnest and Sparrow.
      </footer>
    </div>
  );
}
