import { useState } from 'preact/hooks';
import type { JSX } from 'preact';

type Passed = Omit<JSX.InputHTMLAttributes<HTMLInputElement>, 'type' | 'value' | 'onInput' | 'onBlur'>;

/** For every number box: Chromium changes the number in a box that has the focus when the wheel turns over it. Read-only
 * for that moment, the box keeps its number and the focus, so the next digit lands in it, and the page scrolls. */
export function keepOnWheel(e: JSX.TargetedWheelEvent<HTMLInputElement>) {
  const box = e.currentTarget;
  box.readOnly = true;
  const free = () => {
    box.readOnly = false;
    removeEventListener('keydown', free, true);
  };
  addEventListener('keydown', free, true);
  setTimeout(free);
}

/**
 * A number box for a stored number (not a length: lengths use `LengthInput`).
 * While it has focus it keeps the text as typed: a box redrawn from the stored number on every key
 * turns "22." into "22" (or the empty box a clamp stores as 1 into "1") before the next key arrives.
 * The stored number is `toValue(text)` on every key; the box shows it again once it loses focus.
 */
export function NumberInput<T extends number | null | undefined>(props: Passed & {
  /** The stored number; undefined or null shows an empty box. */
  value: T;
  /** The stored number a box's text gives, clamps and rounding included (an empty box gives `Number('')`'s 0 unless it says otherwise). */
  toValue: (text: string) => T;
  /** Store the number `toValue` gave for the box's text. */
  onValue: (value: T) => void;
}) {
  const { value, toValue, onValue, ...passed } = props;
  const [typed, setTyped] = useState<string | null>(null);
  const shown = value === undefined || value === null || !Number.isFinite(value) ? '' : String(value);
  // The typed text stays only while it still gives the stored number (not after a reset or an opened project).
  const current = typed !== null && Object.is(toValue(typed), value);
  return (
    <input {...passed} type="number" value={current ? typed : shown}
      onInput={(e) => {
        const text = e.currentTarget.value;
        setTyped(text);
        onValue(toValue(text));
      }}
      onWheel={keepOnWheel} onBlur={() => setTyped(null)} />
  );
}
