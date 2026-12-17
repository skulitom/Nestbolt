import { expect, test } from '@playwright/test';

// index.html carries plain text and links outside the app's mount element, for readers and
// crawlers that do not run the app. The app must still fill a wide window as before.

test.describe('without JavaScript', () => {
  test.use({ javaScriptEnabled: false });

  test('the home page has a heading, a description and working links to the site pages', async ({ page, request }) => {
    await page.goto('/');
    await expect(page.locator('h1')).toHaveCount(1);
    await expect(page.locator('h1')).toContainText('Nestbolt');
    const words = (await page.locator('.about').innerText()).split(/\s+/).filter(Boolean).length;
    expect(words).toBeGreaterThanOrEqual(120);
    const hrefs = await page.locator('.about a').evaluateAll((links) => links.map((a) => a.getAttribute('href') ?? ''));
    const local = hrefs.filter((href) => href.startsWith('./'));
    expect(local.length).toBeGreaterThanOrEqual(5);
    for (const href of local) {
      const response = await request.get(href);
      expect(response.ok(), href).toBe(true);
      // The preview server answers unknown paths with the app itself, so check it is a different page.
      expect(await response.text(), href).not.toContain('<div id="app">');
    }
  });

  test('a wide window shows the text, not the loading skeleton, and scrolls to the links', async ({ page }) => {
    // Short enough that the last link starts below the window, wide enough for the app's scroll lock.
    await page.setViewportSize({ width: 1280, height: 360 });
    await page.goto('/');
    await expect(page.locator('.boot')).toBeHidden();
    await expect(page.locator('.about h1')).toBeInViewport();
    const last = page.locator('.about nav li').last();
    await expect(last).not.toBeInViewport();
    await page.mouse.move(640, 180);
    await page.mouse.wheel(0, 2000);
    await expect(last).toBeInViewport();
  });
});

test('the app still fills a wide window, with the text kept below it', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await expect(page.locator('.app header h1')).toHaveText('Nestbolt');
  await expect(page.locator('.about h1')).toHaveCount(1);
  expect((await page.locator('.app header').boundingBox())!.y).toBeLessThan(20);
  expect((await page.locator('.about').boundingBox())!.y).toBeGreaterThanOrEqual(800);
});
