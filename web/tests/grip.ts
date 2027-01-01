import type { Locator } from '@playwright/test';

/**
 * A whole-pixel point well inside the drawn part: the middle of its box can be
 * a hole or lie outside a curved outline, and browsers round mouse positions.
 */
export async function grip(part: Locator): Promise<{ x: number; y: number }> {
  const point = await part.evaluate(async (element) => {
    // An arrow key scrolls a panel that is higher than its window, and glides: wait until the part stands still.
    const rest = async () => {
      for (let still = 0, last = ''; still < 6;) {
        await new Promise(requestAnimationFrame);
        const { x, y, width, height } = element.getBoundingClientRect(), now = [x, y, width, height].join();
        still = now === last ? still + 1 : 0;
        last = now;
      }
    };
    const on = (x: number, y: number) => element.contains(document.elementFromPoint(x, y));
    const find = () => {
      const box = element.getBoundingClientRect();
      for (let i = 1; i < 16; i++) for (let j = 1; j < 16; j++) {
        const [x, y] = [Math.round(box.left + box.width * i / 16), Math.round(box.top + box.height * j / 16)];
        if ([[0, 0], [-3, 0], [3, 0], [0, -3], [0, 3]].every(([dx, dy]) => on(x + dx, y + dy))) return { x, y };
      }
      return null;
    };
    await rest();
    const seen = find();
    if (seen) return seen;
    // With taller fonts the sheet can begin below the window's edge: scroll to the part, as a person would.
    element.scrollIntoView({ block: 'center', behavior: 'instant' });
    await rest();
    return find();
  });
  if (!point) throw new Error('no point well inside the part');
  return point;
}
