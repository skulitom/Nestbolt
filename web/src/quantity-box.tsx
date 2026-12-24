import { NumberInput } from './number-input';
import type { RequestPart } from './types';

/** How many copies of a part to cut: 0 leaves it out. */
export function QuantityBox({ p, onQuantity }: { p: RequestPart; onQuantity: (quantity: number) => void }) {
  return (
    <>
      <NumberInput min={0} max={10000} value={p.quantity} aria-label={`Quantity of ${p.id}`}
        toValue={(t) => (t.trim() === '0' ? 0 : Math.max(1, Math.round(Number(t))))} onValue={onQuantity} />
      {p.quantity ? null : <small>not cut</small>}
    </>
  );
}
