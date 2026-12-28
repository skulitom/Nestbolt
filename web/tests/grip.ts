import type { Locator } from '@playwright/test';

/**
 * A whole-pixel point well inside the drawn part: the middle of its box can be
 * a hole or lie outside a curved outline, and browsers round mouse positions.
 */
export async function grip(part: Locator): Promise<{ x: number; y: number }> {
  const point = await part.evaluate((element) => {
    const box = element.getBoundingClientRect();
    const on = (x: number, y: number) => element.contains(document.elementFromPoint(x, y));
    for (let i = 1; i < 16; i++) for (let j = 1; j < 16; j++) {
      const [x, y] = [Math.round(box.left + box.width * i / 16), Math.round(box.top + box.height * j / 16)];
      if ([[0, 0], [-3, 0], [3, 0], [0, -3], [0, 3]].every(([dx, dy]) => on(x + dx, y + dy))) return { x, y };
    }
    return null;
  });
  if (!point) throw new Error('no point well inside the part');
  return point;
}
