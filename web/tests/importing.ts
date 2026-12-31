import { expect, type Page } from '@playwright/test';

/** Does something that makes the app read drawings or a project, and waits until it has begun and is done. The app passes over a file that comes while it works: then this fails. */
export async function importing(page: Page, act: () => Promise<unknown>) {
  const settings = page.locator('fieldset[aria-label="Job settings"]');
  const free = () => expect(settings).toHaveJSProperty('disabled', false, { timeout: 30_000 });
  await free();
  // Seen even if the work is over before the next look at the page.
  const work = await settings.evaluateHandle((fields) => {
    const seen = { began: false };
    new MutationObserver(() => { seen.began = true; }).observe(fields, { attributeFilter: ['disabled'] });
    return seen;
  });
  await act();
  await expect.poll(() => work.evaluate((seen) => seen.began), { message: 'the app begins to read', timeout: 30_000 }).toBe(true);
  await free();
}
