import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { partNames } from './engine';
import type { Job } from './job';
import { inWords, withNames, withSizes } from './names';
import type { Library, LibraryPart, PartName, RequestPart } from './types';

/** The engine's answers, by the drawings and by what the request calls their parts: after Undo they are there at once. */
const answers = new WeakMap<Library, Map<string, PartName[]>>();
/** What the engine called a drawing last, until the engine has looked at the parts that came or went beside it. */
const lately = new WeakMap<LibraryPart, string>();
/** What the engine gave no answer for: these parts go by their ids. */
const refused = new WeakMap<Library, string>();

const keyOf = (parts: Pick<RequestPart, 'id' | 'name'>[]) => JSON.stringify(parts.map((p) => [p.id, p.name]));

function ask(library: Library, parts: Pick<RequestPart, 'id' | 'name'>[], key: string): Promise<void> {
  return partNames(library, parts).then((names) => {
    if (!answers.has(library)) answers.set(library, new Map());
    answers.get(library)!.set(key, names);
    const drawn = new Map(library.parts.map((p) => [p.id, p]));
    // A name that somebody typed is the request's.
    names.forEach(({ id, name }, i) => { if (!parts[i].name && drawn.has(id)) lately.set(drawn.get(id)!, name); });
  }, () => { refused.set(library, key); });
}

/** Learns what the parts of a drawing are called before the page has them, so that they come with their names. */
export const meetParts = (library: Library) => { const parts = library.parts.map(({ id }) => ({ id })); return ask(library, parts, keyOf(parts)); };

/** The number and the name of every part: what the page calls it everywhere. Its number is its place in the table. */
export function useNames(job: Job) {
  const { library, request: { parts, sheets }, boards } = job;
  const [answered, setAnswered] = useState(0);
  const key = useMemo(() => keyOf(parts), [parts]);
  /** The parts on the other tabs: a parts list names them too. */
  const others = useMemo(() => boards.flatMap((b) => (b.library ? [{ library: b.library, parts: b.request.parts, key: keyOf(b.request.parts) }] : [])), [boards]);
  useEffect(() => {
    let gone = false;
    const open = [...(library ? [{ library, parts, key }] : []), ...others].filter((t) => !answers.get(t.library)?.has(t.key));
    for (const t of open) void ask(t.library, t.parts, t.key).then(() => { if (!gone) setAnswered((n) => n + 1); });
    return () => { gone = true; };
  }, [library, key, others]);

  const found = library && answers.get(library)?.get(key);
  const without = library && refused.get(library) === key;
  const last = useRef<{ said: string; names: ReadonlyMap<string, PartName> } | null>(null);
  const names = useMemo((): ReadonlyMap<string, PartName> => {
    const drawn = new Map((library?.parts ?? []).map((p) => [p.id, p]));
    // Until the engine has named a part, its number stands alone: a name that changes at once would only flicker.
    const list = found ?? parts.map(({ id, name }, i) => {
      const part = drawn.get(id);
      return { id, number: i + 1, name: name || (part && lately.get(part)) || (without ? part?.name || id : '') };
    });
    // The engine mostly says what the page has supposed: then nothing is drawn again for it.
    const said = JSON.stringify(list.map((n) => [n.id, n.number, n.name]));
    if (last.current?.said !== said) last.current = { said, names: new Map(list.map((n) => [n.id, n])) };
    return last.current.names;
  }, [library, key, found, without]);
  const elsewhere = useMemo(() => new Map(others.flatMap((t) => answers.get(t.library)?.get(t.key) ?? []).map((n) => [n.id, n])), [others, answered]);

  /** Its name alone: for a control in a row that shows the number. No two parts have the same. */
  const nameOf = (id: string) => (names.get(id) ?? elsewhere.get(id))?.name || id;
  /** "3 Side panel": how every text of the page names a part. A part of another tab has its number there, and an id that is no part's comes back. */
  const label = (id: string) => { const n = names.get(id); return n ? inWords(n) : nameOf(id); };
  /** What the engine says, with these in place of the ids. */
  const named = (message: string) => withNames(withSizes(message, sheets), [...names.values()]);
  return { names, nameOf, label, named };
}
