import type { JSX } from 'preact';
import { useRef } from 'preact/hooks';

interface Drawn { of: unknown[]; made: JSX.Element }

/** For lists of hundreds, all of them drawn in every round: an entry is made again only when something that it is made `of` has changed. */
export function useDrawn(): (key: string, of: unknown[], make: () => JSX.Element) => JSX.Element {
  const last = useRef(new Map<string, Drawn>());
  const before = last.current;
  const now = new Map<string, Drawn>();
  last.current = now;
  return (key, of, make) => {
    const known = before.get(key);
    const entry = known?.of.every((v, i) => v === of[i]) ? known : { of, made: make() };
    now.set(key, entry);
    return entry.made;
  };
}
