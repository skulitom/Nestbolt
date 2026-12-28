import { expect, test } from '@playwright/test';

// index.html carries plain text and links outside the app's mount element, for readers and
// crawlers that do not run the app. The app must still fill a wide window as before.

test.describe('without JavaScript', () => {
  test.use({ javaScriptEnabled: false });

  test('the home page has a heading, a description and working links to the site pages', async ({ page, request }) => {
    await page.goto('/');
    await expect(page.locator('h1')).toHaveCount(1);
    await expect(page.locator('h1')).toContainText('Nestbolt');
    // LightBurn project nesting is a preview feature wherever the text mentions it.
    await expect(page.locator('.about')).toContainText('LightBurn project nesting is a preview feature');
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

test.describe('without JavaScript, in a dark colour scheme', () => {
  test.use({ javaScriptEnabled: false, colorScheme: 'dark' });

  test('the page is dark too, so the light text stays readable', async ({ page }) => {
    await page.goto('/');
    expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).toBe('rgb(21, 24, 28)');
    expect(await page.evaluate(() => getComputedStyle(document.body).color)).toBe('rgb(230, 232, 235)');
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

test('sheet settings and the remnant picker fit a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 800 });
  await page.goto('/');
  const sheet = page.locator('.sheet-row').first();
  await sheet.locator('summary').click();
  const right = await sheet.getByLabel('Remnant outline for sheet size 1').evaluate(el => el.getBoundingClientRect().right);
  expect(right).toBeLessThanOrEqual(await sheet.evaluate(el => el.getBoundingClientRect().right));
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});

test('the offline download leaves an unsaved job open even if GitHub returns a page', async ({ page, context }) => {
  const url = 'https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html';
  const requests: string[] = [];
  await context.route(url, (route) => {
    requests.push(route.request().headers().referer ?? '');
    return route.fulfill({ status: 503, contentType: 'text/plain', body: 'Try again later' });
  });
  await page.goto('/');
  await page.getByLabel('Project name').fill('Friday brackets');
  const link = page.getByRole('link', { name: 'Download offline app (HTML)' });
  await expect(link).toBeInViewport();
  await expect(link).toHaveAttribute('href', url);
  expect(requests).toEqual([]);
  const [other] = await Promise.all([context.waitForEvent('page'), link.click()]);
  await expect(other.locator('body')).toContainText('Try again later');
  expect(requests).toEqual(['']);
  await expect(page.getByLabel('Project name')).toHaveValue('Friday brackets');
});
