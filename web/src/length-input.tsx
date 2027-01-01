import { useState } from 'preact/hooks';
import type { JSX } from 'preact';
import { keepOnWheel } from './number-input';
import { fromMm, toMm } from './units';
import type { LengthLimits, Unit } from './units';

type Passed = Omit<JSX.InputHTMLAttributes<HTMLInputElement>, 'type' | 'value' | 'min' | 'max' | 'step' | 'onInput' | 'onBlur'>;

/**
 * A number box for a length held in millimetres, shown and typed in `unit`.
 * While it has focus it keeps the text as typed: a box redrawn from the stored number on every key
 * turns "0.0" into "0" before the 4 of "0.004" arrives.
 */
export function LengthInput(props: Passed & {
  /** The stored length; undefined shows an empty box. */
  mm: number | undefined;
  unit: Unit;
  limits: LengthLimits;
  /** The typed value in millimetres (an empty box gives 0, as `Number('')` does), and the box's text. */
  onMm: (mm: number, text: string) => void;
}) {
  const { mm, unit, limits, onMm, ...passed } = props;
  const [typed, setTyped] = useState<string | null>(null);
  const shown = mm === undefined || !Number.isFinite(mm) ? '' : String(fromMm(mm, unit));
  // The typed text stays only while it still means the stored length (not after another unit or a reset).
  const current = typed !== null && (toMm(Number(typed), unit) === mm || (mm === undefined && !typed.trim()));
  return (
    <input {...passed} type="number" {...limits[unit]} value={current ? typed : shown}
      onInput={(e) => {
        const text = e.currentTarget.value;
        setTyped(text);
        onMm(toMm(Number(text), unit), text);
      }}
      onWheel={keepOnWheel} onBlur={() => setTyped(null)} />
  );
}
