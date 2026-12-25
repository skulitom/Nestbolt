// A row of the parts table and the pieces of its part mark each other while the pointer or the focus is on one of them.
// Not in the state of the app: to draw thousands of pieces again for each row that a pointer passes takes too long.

/** Marks everything on the page that belongs to this part (`data-part`), or nothing any more. What is marked already stays
 * as it is; pieces that were drawn since, for another layout, are not. */
export function pointAt(id: string | null) {
  for (const marked of document.querySelectorAll('[data-pointed]')) if (marked.getAttribute('data-part') !== id) marked.removeAttribute('data-pointed');
  if (id !== null) for (const own of document.querySelectorAll(`[data-part="${CSS.escape(id)}"]:not([data-pointed])`)) own.setAttribute('data-pointed', '');
}

/** For whatever holds rows or pieces. */
export const pointing = {
  onPointerOver: ({ target }: Event) => pointAt(partAt(target)),
  onPointerLeave: () => pointAt(null),
  onFocusCapture: ({ target }: Event) => pointAt(partAt(target)),
  onBlurCapture: () => pointAt(null),
};

const partAt = (target: EventTarget | null) => (
  target instanceof Element ? target.closest('[data-part]')?.getAttribute('data-part') ?? null : null);
