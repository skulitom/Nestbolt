import { useState } from 'preact/hooks';
import type { JSX } from 'preact';
import { fromMm, toMm } from './units';
import type { LengthLimits, Unit } from './units';

/** Each length box's limits. The inch steps are round numbers near the millimetre ones. */
export const LIMITS = {
  sheet: { mm: { min: 1 }, in: { min: 0.04, step: 0.01 } },
  margin: { mm: { min: 0 }, in: { min: 0, step: 0.01 } },
  spacing: { mm: { min: 0, step: 0.1 }, in: { min: 0, step: 0.005 } },
  kerf: { mm: { min: 0.05, step: 0.05 }, in: { min: 0.002, step: 0.001 } },
  leadKerf: { mm: { min: 0.001, max: 1000, step: 0.05 }, in: { min: 0.0001, max: 39.37, step: 0.001 } },
  leadLength: { mm: { min: 0.5, max: 50, step: 0.1 }, in: { min: 0.02, max: 1.968, step: 0.005 } },
  gap: { mm: { min: 0, max: 1, step: 0.005 }, in: { min: 0, max: 0.0393, step: 0.0002 } },
  label: { mm: { min: 1, max: 100, step: 0.5 }, in: { min: 0.04, max: 3.937, step: 0.01 } },
  speed: { mm: { min: 1, step: 100 }, in: { min: 0.04, step: 5 } },
} satisfies Record<string, LengthLimits>;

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
  /** At most so many are shown of a length in mm that was not typed. */
  decimals?: number;
  /** The typed value in millimetres (an empty box gives 0, as `Number('')` does), and the box's text. */
  onMm: (mm: number, text: string) => void;
  /** Says of a length that cannot be why, else nothing; an empty box is NaN. Such a length is not stored: the box says
   * so when it is left, and shows the stored one again. */
  refuse?: (mm: number) => string | null;
}) {
  const { mm, unit, limits, decimals, onMm, refuse, ...passed } = props;
  const [typed, setTyped] = useState<string | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const cannotBe = (text: string) => refuse?.(text.trim() ? toMm(Number(text), unit) : NaN) ?? null;
  const problem = typed === null ? null : cannotBe(typed);
  const shown = mm === undefined || !Number.isFinite(mm) ? '' : String(fromMm(decimals === undefined ? mm : Number(mm.toFixed(decimals)), unit));
  // The typed text stays only while it still means the stored length (not after another unit or a reset).
  const current = typed !== null && (problem !== null || toMm(Number(typed), unit) === mm || (mm === undefined && !typed.trim()));
  return (
    <>
      <input {...passed} type="number" {...limits[unit]} value={current ? typed : shown} aria-invalid={problem ? true : undefined}
        onInput={(e) => {
          const text = e.currentTarget.value;
          setTyped(text);
          setRefused(null);
          if (cannotBe(text) === null) onMm(toMm(Number(text), unit), text);
        }}
        onBlur={() => { setRefused(problem); setTyped(null); }} />
      {refused ? <small class="error" role="alert">{refused}</small> : null}
    </>
  );
}
