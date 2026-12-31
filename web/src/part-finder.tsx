import { useMemo, useRef, useState } from 'preact/hooks';
import { placementKey } from './edit';
import { ShopDialog } from './order-dialog';
import { drawingName } from './part-source';
import { PALETTE, PartThumb } from './preview';
import { partGeometry } from './types';
import type { Library, Placement } from './types';
import './part-finder.css';
import { NAME } from './language';

/** Copy numbers can have gaps. Navigate the placements that are actually on the board. */
export function placedCopies(placements: Placement[]) {
  const copies = new Map<string, Placement[]>();
  for (const p of placements) {
    const group = copies.get(p.part_id);
    if (group) group.push(p);
    else copies.set(p.part_id, [p]);
  }
  for (const group of copies.values()) group.sort((a, b) => a.copy_index - b.copy_index);
  return copies;
}

interface Props {
  library: Library;
  copies: ReturnType<typeof placedCopies>;
  chosen?: Placement;
  label: (id: string) => string;
  locked: ReadonlySet<string>;
  cut: ReadonlySet<string>;
  show: (p: Placement) => void;
}

const fold = (s: string) => s.normalize('NFC').toLowerCase();
const PAGE = 40;

function Search({ library, copies, chosen, label, locked, cut, show, close }: Props & { close: () => void }) {
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(PAGE);
  const list = useRef<HTMLDivElement>(null);
  const items = useMemo(() => library.parts.flatMap((part, i) => {
    const name = label(part.id);
    const file = drawingName(part, library);
    const text = fold(file + ' ' + name);
    return (copies.get(part.id) ?? []).map((p) => ({
      p, part, name, file, text, sheet: fold(p.sheet_id), color: PALETTE[i % PALETTE.length],
    }));
  }), [library, copies, label]);
  const search = fold(query.trim());
  // A trailing copy number is exact. In "support #100.dxf #1", #1 must not match the filename.
  const copy = /(?:^|\s)#(\d+)$/.exec(search);
  const words = search.slice(0, copy?.index).trim().split(/\s+/);
  const matches = items.filter(({ p, text, sheet }) => (!copy || p.copy_index + 1 === Number(copy[1]))
    && words.every((word) => text.includes(word) || (/^sheet-\d+$/.test(word) ? sheet === word : sheet.includes(word))));
  return <ShopDialog title="Find part" onClose={close}>
    <div class="find-query">
      <input type="search" autoFocus placeholder="Filename, part, #copy or sheet" aria-label="Find by filename, part, copy or sheet"
        value={query} onInput={(e) => {
          setQuery(e.currentTarget.value); setLimit(PAGE);
          if (list.current) list.current.scrollTop = 0;
        }} onKeyDown={(e) => {
          if (e.key === 'Enter' && !e.isComposing && matches.length === 1) {
            e.preventDefault(); show(matches[0].p);
          }
        }} />
      <span role="status">{matches.length} of {items.length} placed copies</span>
    </div>
    <div class="find-results" ref={list}>
      {!matches.length ? <p class="hint">No matches on this board. Try part of a filename or a copy number such as #2.</p> : null}
      {matches.slice(0, limit).map(({ p, part, name, file, color }) => {
        const key = placementKey(p);
        return <button key={key} type="button" class="find-copy" aria-current={chosen === p} onClick={() => show(p)}>
          <PartThumb part={part} polygons={partGeometry(part)} color={color} />
          <span><strong {...NAME}>{file || part.id}</strong><small {...NAME}>{name}</small></span>
          <strong>#{p.copy_index + 1}</strong>
          <span>{p.sheet_id}<small>{cut.has(p.sheet_id) ? 'Already cut' : locked.has(key) ? 'Locked' : ''}</small></span>
        </button>;
      })}
      {limit < matches.length ? <button type="button" onClick={() => setLimit(limit + PAGE)}>Show more copies ({matches.length - limit} left)</button> : null}
    </div>
  </ShopDialog>;
}

export function PartFinder(props: Props) {
  const [open, setOpen] = useState(false);
  const { copies, chosen, show } = props;
  const group = chosen && copies.get(chosen.part_id);
  const step = (direction: 1 | -1) => {
    if (chosen && group) show(group[(group.indexOf(chosen) + direction + group.length) % group.length]);
  };
  // Reserve the same space before selection, so clicking a part never shifts the drawing.
  const several = useMemo(() => [...copies.values()].some((group) => group.length > 1), [copies]);
  return <div class="find-part">
    <button type="button" aria-haspopup="dialog" onClick={() => setOpen(true)}>Find part</button>
    {several ? <>
      <button type="button" disabled={!group || group.length < 2} aria-label="Previous copy" title="Previous copy" onClick={() => step(-1)}>‹</button>
      <button type="button" disabled={!group || group.length < 2} aria-label="Next copy" title="Next copy" onClick={() => step(1)}>›</button>
    </> : null}
    {open ? <Search {...props} close={() => setOpen(false)} show={(p) => { setOpen(false); show(p); }} /> : null}
  </div>;
}
