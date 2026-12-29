/** The Latin letter of a shortcut. A Latin layout keeps the letter printed on its key, wherever that is (AZERTY, Dvorak).
 * A layout with other letters or vowel signs, such as Russian, Greek or Hindi, gives none: there the key in the letter's
 * place on a US keyboard counts, and so it does for the sign that Option makes of a letter on a Mac. */
export function letterOf({ key, code, altKey }: { key: string; code: string; altKey: boolean }): string {
  // µ belongs to every script: AltGr+M types it on many Latin layouts.
  const other = /^[\p{L}\p{M}]$/u.test(key) && !/[\p{Script=Latin}\p{Script=Common}]/u.test(key);
  const option = altKey && /^[^\x00-\x7f]$/.test(key) && !/\p{Script=Latin}/u.test(key);
  return ((other || option) && /^Key([A-Z])$/.exec(code)?.[1] || key).toLowerCase();
}
