import type { RequestPart, Rotations } from './types';

export const ROTATIONS: { label: string; value: Rotations }[] = [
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

/** How a part may be turned. */
export function RotationChoice({ p, name, onRotations }: { p: RequestPart; name: string; onRotations: (rotations: Rotations) => void }) {
  return (
    <select aria-label={`Rotations of ${name}`} value={rotationLabel(p.rotations)}
      onChange={(e) => onRotations(ROTATIONS.find((o) => o.label === (e.target as HTMLSelectElement).value)!.value)}>
      {ROTATIONS.map((o) => <option key={o.label}>{o.label}</option>)}
    </select>
  );
}

/** What the choices for grain mean, once one of them is taken. */
export function GrainNote({ parts }: { parts: RequestPart[] }) {
  if (!parts.some((p) => isGrain(p.rotations))) return null;
  return <p class="hint">Grain: turn each part so that its grain runs the way it does on your sheets, as you enter them. 0/180° keeps a part as it is drawn; 90/270° turns it a quarter.</p>;
}
