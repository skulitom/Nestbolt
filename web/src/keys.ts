/** The Latin letter of a shortcut. A Latin layout keeps the letter printed on its key, wherever that is (AZERTY, Dvorak).
 * A layout with other letters, such as Russian or Greek, gives none: there the key in the letter's place on a US keyboard
 * counts, and so it does for the sign that Option makes of a letter on a Mac. */
export function letterOf({ key, code, altKey }: { key: string; code: string; altKey: boolean }): string {
  const other = /^\p{L}$/u.test(key) && !/\p{Script=Latin}/u.test(key);
  const option = altKey && /^[^\x00-\x7f]$/.test(key);
  return ((other || option) && /^Key([A-Z])$/.exec(code)?.[1] || key).toLowerCase();
}
