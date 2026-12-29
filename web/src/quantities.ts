import type { Layout, RequestPart } from './types.js';

/** The validator limits a job (one board) to this many copies in total. */
export const MAX_COPIES = 10_000;

export function copiesByPart(layout?: Layout | null, sheets?: ReadonlySet<string>): Map<string, number> {
  const counts = new Map<string, number>();
  for (const { part_id, sheet_id } of layout?.placements ?? []) {
    if (!sheets || sheets.has(sheet_id)) counts.set(part_id, (counts.get(part_id) ?? 0) + 1);
  }
  return counts;
}

export function quantityIssue(quantity: number, held = 0, id?: string): string | undefined {
  const part = id ? ` for ${id}` : '';
  if (!Number.isInteger(quantity) || quantity < 1 || quantity > MAX_COPIES) {
    return `Enter a whole number from 1 to 10,000${part}.`;
  }
  if (quantity < held) return `The total${part} must include the ${held} copies locked or already cut.`;
}

/** Prevent a smaller order or a missing drawing from silently dropping a part that stays in place. */
export function quantityProblem(parts: Pick<RequestPart, 'id' | 'quantity'>[], held: ReadonlyMap<string, number>,
  missing?: { files: string[]; copies: number }): string | undefined {
  let sum = 0;
  for (const { id, quantity } of parts) {
    const issue = quantityIssue(quantity, held.get(id), id);
    if (issue) return issue;
    sum += quantity;
  }
  if (sum > MAX_COPIES) return 'Reduce the quantities to at most 10,000 copies in total per board.';
  if (missing?.copies) {
    const [one, its] = missing.files.length === 1 ? ['it', 'its'] : ['them', 'their'];
    return `${missing.files.join(', ')} ${one === 'it' ? 'is' : 'are'} missing, and ${missing.copies} ${missing.copies === 1 ? 'copy' : 'copies'} of ${its} parts ${missing.copies === 1 ? 'is' : 'are'} locked or already cut. Open ${one} again before nesting, or leave ${one} out.`;
  }
  if (held.size) {
    const listed = new Set(parts.map((p) => p.id));
    for (const id of held.keys()) if (!listed.has(id)) return id + ' is locked or already cut. Open its drawing again before nesting.';
  }
}
